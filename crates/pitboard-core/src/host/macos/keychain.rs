//! The macOS backend: every call runs `/usr/bin/security`, the one program the item trusts,
//! and never the Security framework in process (docs/facts/macos.md).

use crate::context::Context;
use crate::host::{Input, SECURITY, SecretStore};
use crate::permit::Permit;
use crate::store::{Backend, Cost, Error, RawStore};
use std::process::{Command, Output};
use std::time::Duration;

/// Claude Code's own ceiling on an interactive `security` command line. Past it Claude
/// Code passes the credential as an argument instead, where `ps` can read it; Pitboard
/// refuses rather than do that, so this is a real ceiling here and not a transport choice.
const MAX_COMMAND_BYTES: usize = 4032;

/// `security` exits with the low byte of the `OSStatus`: `errSecItemNotFound`.
const ITEM_NOT_FOUND: i32 = 44;
/// `errSecInteractionNotAllowed`: the keychain is locked and may not prompt.
const INTERACTION_NOT_ALLOWED: i32 = 36;

/// Claude Code reads an empty answer from its own slot as "absent". Nothing else is: a
/// locked keychain says nothing about what it holds, and reading it as empty would fall
/// through to a stale plaintext file and park or overwrite the wrong login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    ClaudeCode,
    // An item go-keyring keeps for another program, which never writes an empty one.
    GoKeyring,
    Pitboard,
}

pub(super) struct Keychain {
    owner: Owner,
    /// The keychain account every item is stored under, as Claude Code names it.
    account: String,
    /// Whether a login past the stdin limit may go on the argument line instead.
    argv_fallback: bool,
}

impl Keychain {
    /// Items some other program owns, stored under `account`.
    ///
    /// Which items, and under what account, is that program's business: this takes the
    /// name rather than deriving it, because deriving it was how Claude Code's own slot
    /// hashing came to live inside what claimed to be an operating-system abstraction.
    pub(super) fn foreign(ctx: &Context, account: String) -> Keychain {
        Keychain {
            owner: Owner::ClaudeCode,
            account,
            argv_fallback: ctx.argv_fallback(),
        }
    }

    /// The item go-keyring keeps for another program under `user`, by the service the program
    /// gives it. Never written on the argument line: go-keyring keeps a login past the stdin
    /// limit in its program's own file, which is the program's choice to make, not Pitboard's.
    pub(super) fn go_keyring(user: String) -> Keychain {
        Keychain {
            owner: Owner::GoKeyring,
            account: user,
            argv_fallback: false,
        }
    }

    /// Where Pitboard parks credentials of its own.
    pub(super) fn vault(ctx: &Context) -> Keychain {
        Keychain {
            owner: Owner::Pitboard,
            account: super::vault_account(ctx),
            argv_fallback: ctx.argv_fallback(),
        }
    }
}

enum Presence {
    Present(String),
    Absent,
    Locked,
    Failed(String),
}

fn classify(owner: Owner, code: Option<i32>, stdout: &str, stderr: &str) -> Presence {
    match code {
        Some(0) if !stdout.trim().is_empty() => Presence::Present(stdout.trim_end().to_string()),
        Some(0) if owner == Owner::ClaudeCode => Presence::Absent,
        Some(ITEM_NOT_FOUND) => Presence::Absent,
        Some(INTERACTION_NOT_ALLOWED) => Presence::Locked,
        other => Presence::Failed(format!(
            "security exited {}: {}",
            other.map_or_else(|| "on a signal".into(), |c| c.to_string()),
            stderr.trim()
        )),
    }
}

/// `security` answers in milliseconds, unless the keychain is locked and it waits on an
/// unlock prompt. This leaves a person time to answer one and stops a wait no one sees.
const SECURITY_TIMEOUT: Duration = Duration::from_secs(60);

fn security(args: &[&str], input: &str) -> std::io::Result<Output> {
    let mut command = Command::new(SECURITY);
    command.args(args);
    super::proc::run_within(command, Input::Stdin(input.as_bytes()), SECURITY_TIMEOUT)
}

/// What a read makes of an answer.
fn answered(presence: Presence) -> Result<Option<String>, Error> {
    match presence {
        Presence::Present(found) => Ok(Some(found)),
        Presence::Absent => Ok(None),
        Presence::Locked => Err(Error::Locked),
        Presence::Failed(why) => Err(Error::Unreadable(why)),
    }
}

fn run(args: &[&str], owner: Owner) -> Presence {
    match security(args, "") {
        Err(e) => Presence::Failed(format!("{SECURITY} did not answer: {e}")),
        Ok(out) => classify(
            owner,
            out.status.code(),
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
        ),
    }
}

/// One line of `dump-keychain` output, as the service name it names.
///
/// The shape is `    "svce"<blob>="pitboard-park-<uuid>-<millis>"`. A name Pitboard made
/// contains no quote and no backslash, so a plain read to the closing quote is exact for
/// every name this is asked about, and anything stranger simply does not match.
fn service_of(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("\"svce\"<blob>=\"")?;
    let name = rest.strip_suffix('"')?;
    (!name.contains('\\') && !name.contains('"')).then(|| name.to_string())
}

/// The command `write` will send, so its length can be checked before anything changes.
fn command_for(account: &str, service: &str, secret: &str) -> String {
    format!(
        "add-generic-password -U -a \"{account}\" -s \"{service}\" -X {}\n",
        hex::encode(secret.as_bytes())
    )
}

impl Keychain {
    /// What the command that writes this would cost against what `security -i` reads.
    fn price(&self, service: &str, contents: &str) -> Cost {
        Cost {
            needs: command_for(&self.account, service, contents).len(),
            limit: MAX_COMMAND_BYTES,
            second_route: self.argv_fallback,
            store: SecretStore::Keychain,
        }
    }

    // A build for tests addresses no item another program keeps a real login under (AGENTS.md).
    fn allowed(&self, service: &str) -> Result<(), Error> {
        #[cfg(any(test, feature = "test-support"))]
        if self.owner == Owner::GoKeyring
            && let Some(why) = crate::provider::names::refusal(service, &[])
        {
            return Err(Error::Unreadable(why));
        }
        let _ = service;
        Ok(())
    }

    fn find(&self, service: &str, with_data: bool) -> Presence {
        let account = self.account.as_str();
        let mut args = vec!["find-generic-password", "-a", account, "-s", service];
        if with_data {
            args.push("-w");
        }
        run(&args, self.owner)
    }
}

impl RawStore for Keychain {
    fn kind(&self) -> Backend {
        Backend::Keychain
    }

    fn contains(&self, service: &str) -> Result<bool, Error> {
        self.allowed(service)?;
        answered(self.find(service, false)).map(|found| found.is_some())
    }

    fn read(&self, service: &str) -> Result<Option<String>, Error> {
        self.allowed(service)?;
        answered(self.find(service, true))
    }

    /// Update in place, secret on stdin.
    ///
    /// `-X` takes hex so the value survives any byte; `-i` keeps it out of argv, where `ps`
    /// would expose it. Both names are quoted because `security -i` splits on whitespace
    /// and every real service name contains a space.
    fn write(&self, _: Permit, service: &str, contents: &str) -> Result<(), Error> {
        self.allowed(service)?;
        let account = self.account.as_str();
        if account.contains('"') || service.contains('"') {
            return Err(Error::Write(
                "account or service name contains a quote".into(),
            ));
        }
        let price = self.price(service, contents);
        if price.refused() {
            return Err(Error::Write(format!(
                "this credential is {} bytes, past the {MAX_COMMAND_BYTES}-byte command limit",
                price.needs
            )));
        }

        // Past what `security -i` reads (docs/facts/macos.md) the argument line is the one route,
        // as it is Claude Code's (`keychain_write_route`).
        let hex = hex::encode(contents.as_bytes());
        let out = if price.over() {
            let args = [
                "add-generic-password",
                "-U",
                "-a",
                account,
                "-s",
                service,
                "-X",
                &hex,
            ];
            security(&args, "")
                .map_err(|e| Error::Write(format!("{SECURITY} did not answer: {e}")))?
        } else {
            security(&["-i"], &command_for(account, service, contents))
                .map_err(|e| Error::Write(format!("{SECURITY} did not answer: {e}")))?
        };
        if out.status.code() != Some(0) {
            return Err(Error::Write(format!(
                "security exited {}: {}",
                out.status
                    .code()
                    .map_or_else(|| "on a signal".into(), |c| c.to_string()),
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }

        match self.read(service)? {
            Some(back) if back == contents => Ok(()),
            Some(_) => Err(Error::NotDurable(format!(
                "{service} holds different bytes"
            ))),
            None => Err(Error::NotDurable(format!("{service} reads back empty"))),
        }
    }

    fn delete(&self, _: Permit, service: &str) -> Result<(), Error> {
        self.allowed(service)?;
        let account = self.account.as_str();
        match run(
            &["delete-generic-password", "-a", account, "-s", service],
            self.owner,
        ) {
            Presence::Present(_) | Presence::Absent => Ok(()),
            Presence::Locked => Err(Error::Write(crate::store::LOCKED.into())),
            Presence::Failed(m) => Err(Error::Write(m)),
        }
    }

    // `dump-keychain` without `-d` prompts for nothing and shows no secret (docs/facts/macos.md).
    // Only the vault's own names come back: Claude Code's items are none of Pitboard's.
    fn list(&self) -> Result<Option<Vec<String>>, Error> {
        if self.owner != Owner::Pitboard {
            return Ok(None);
        }
        let out = security(&["dump-keychain"], "")
            .map_err(|e| Error::Unreadable(format!("{SECURITY} did not answer: {e}")))?;
        if out.status.code() != Some(0) {
            return Err(Error::Unreadable(format!(
                "security dump-keychain exited {}",
                out.status
                    .code()
                    .map_or_else(|| "on a signal".into(), |c| c.to_string())
            )));
        }
        let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(service_of)
            .filter(|name| crate::park::is_park_name(name))
            .collect();
        names.sort();
        names.dedup();
        Ok(Some(names))
    }

    fn cost(&self, service: &str, contents: &str) -> Option<Cost> {
        Some(self.price(service, contents))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_codes_absent_codes_are_absent_and_the_rest_abort() {
        for code in [0, ITEM_NOT_FOUND] {
            assert!(matches!(
                classify(Owner::ClaudeCode, Some(code), "", ""),
                Presence::Absent
            ));
        }
        for code in [1, 37, 50, 128] {
            assert!(matches!(
                classify(Owner::ClaudeCode, Some(code), "", ""),
                Presence::Failed(_)
            ));
        }
    }

    #[test]
    fn our_own_items_only_accept_item_not_found_as_absent() {
        assert!(matches!(
            classify(Owner::Pitboard, Some(ITEM_NOT_FOUND), "", ""),
            Presence::Absent
        ));
        for code in [0, 37, 50] {
            assert!(matches!(
                classify(Owner::Pitboard, Some(code), "", ""),
                Presence::Failed(_)
            ));
        }
    }

    /// A locked keychain is neither absent nor broken: it says nothing of what it holds, and
    /// what to do about it is to unlock it, which no other failure calls for.
    #[test]
    fn a_locked_keychain_is_locked_whoever_owns_the_item() {
        for owner in [Owner::ClaudeCode, Owner::GoKeyring, Owner::Pitboard] {
            assert!(matches!(
                classify(
                    owner,
                    Some(INTERACTION_NOT_ALLOWED),
                    "",
                    "User interaction is not allowed."
                ),
                Presence::Locked
            ));
        }
        assert!(matches!(answered(Presence::Locked), Err(Error::Locked)));
    }

    #[test]
    fn a_build_for_tests_reaches_no_real_antigravity_item() {
        let item = Keychain::go_keyring("antigravity".into());
        assert!(matches!(item.read("gemini"), Err(Error::Unreadable(_))));
        assert!(matches!(item.contains("GEMINI"), Err(Error::Unreadable(_))));
    }

    // go-keyring writes no empty item, so one that answers empty is not read as no login.
    #[test]
    fn an_empty_go_keyring_item_is_a_failure_not_an_absence() {
        assert!(matches!(
            classify(Owner::GoKeyring, Some(0), "\n", ""),
            Presence::Failed(_)
        ));
        assert!(matches!(
            classify(Owner::GoKeyring, Some(ITEM_NOT_FOUND), "", ""),
            Presence::Absent
        ));
        assert!(!Keychain::go_keyring("antigravity".into()).argv_fallback);
    }

    #[test]
    fn a_signal_is_a_failure_not_an_absence() {
        assert!(matches!(
            classify(Owner::ClaudeCode, None, "", ""),
            Presence::Failed(_)
        ));
    }

    #[test]
    fn the_command_quotes_both_names_and_hexes_the_secret() {
        let c = command_for("me", "Claude Code-credentials", "{\"a\":1}");
        assert!(
            c.starts_with("add-generic-password -U -a \"me\" -s \"Claude Code-credentials\" -X ")
        );
        assert!(c.ends_with("7b2261223a317d\n"));
        assert!(
            !c.contains("{\"a\":1}"),
            "the secret must not appear as plain text"
        );
    }

    /// Measured on macOS 26: `security -i` reads 4097 bytes of a command and treats the
    /// rest as another command, so a hex-encoded secret of about two kilobytes is the most
    /// that route carries. Past it the argument line is the only way, which is what Claude
    /// Code uses for the same login.
    /// One line of `dump-keychain`, as the name it carries. Measured against real output.
    #[test]
    fn a_dumped_line_gives_up_the_service_it_names() {
        assert_eq!(
            service_of(r#"    "svce"<blob>="pitboard-park-acc-1790000000000""#).as_deref(),
            Some("pitboard-park-acc-1790000000000")
        );
        assert_eq!(
            service_of(r#"    "svce"<blob>="Claude Code-credentials""#).as_deref(),
            Some("Claude Code-credentials"),
            "parsing is not filtering; the caller decides what it wants"
        );
        // Everything else in a dump, and anything that would need unescaping.
        assert_eq!(service_of(r#"    "acct"<blob>="ngoquocdat""#), None);
        assert_eq!(
            service_of("keychain: \"/Users/x/Library/Keychains/login\""),
            None
        );
        assert_eq!(service_of(r#"    "svce"<blob>=0x00"#), None);
        assert_eq!(service_of(r#"    "svce"<blob>="has\\backslash""#), None);
        assert_eq!(service_of(""), None);
    }

    #[test]
    fn the_stdin_route_stops_at_about_two_kilobytes() {
        let ctx = Context::for_unit_test();
        let live = Keychain::foreign(&ctx, "someone".into());
        assert!(live.price("svc", &"x".repeat(2100)).over());
        assert!(!live.price("svc", &"x".repeat(1900)).over());
    }

    /// The refusal is available to whoever wants it, and is not the default: there is no
    /// third way to write a login this size.
    #[test]
    fn only_a_refusing_context_refuses_a_login_this_size() {
        let ctx = Context::for_unit_test();
        let big = "x".repeat(2100);
        let allowed = Keychain::foreign(&ctx, "someone".into()).price("svc", &big);
        assert!(allowed.on_the_second_route());
        assert!(!allowed.refused());

        let refusing =
            Keychain::foreign(&ctx.with_argv_fallback(false), "someone".into()).price("svc", &big);
        assert!(refusing.refused());
        assert!(!refusing.on_the_second_route());
    }
}
