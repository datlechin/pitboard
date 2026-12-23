//! Antigravity's login where agy keeps it: in the slot agy reads (`agy_two_slots`), its keyring
//! item and its two token files, read and written as one login (`agy_split_login`), so a switch
//! never leaves part of the outgoing account behind for agy to merge into the incoming one.

use super::document;
use super::paths::{self, Slot};
use crate::context::Context;
use crate::host::Os;
use crate::permit::Permit;
use crate::store::{Backend, Error, RawStore};
use document::Part;
use std::path::{Path, PathBuf};

/// One slot's places, in the order agy reads them: the keyring item, unless agy keeps files
/// alone here, then the CLI's token file and the language server's.
struct Kept {
    item: Option<Box<dyn RawStore>>,
    files: Vec<Box<dyn RawStore>>,
    os: Os,
    // Whether agy found its keyring wanting here before, and keeps a login it writes in files.
    marked: bool,
}

/// Both slots, and the file that says which of them agy reads.
pub(crate) struct AgyLogin {
    legacy: Kept,
    unified: Kept,
    home: PathBuf,
}

impl AgyLogin {
    pub(crate) fn of(ctx: &Context) -> AgyLogin {
        AgyLogin {
            legacy: Kept::of(ctx, Slot::Legacy),
            unified: Kept::of(ctx, Slot::Unified),
            home: ctx.home.clone(),
        }
    }

    /// The files a sign-in into `home` left, with no keyring: agy signs in there with
    /// `AGY_CLI_FORCE_FILE_TOKEN_STORAGE`.
    pub(crate) fn files_in(ctx: &Context, home: &Path) -> AgyLogin {
        let mut private = ctx.clone();
        private.home = home.to_path_buf();
        private.agy_files_only = true;
        AgyLogin::of(&private)
    }

    fn kept(&self, slot: Slot) -> &Kept {
        match slot {
            Slot::Legacy => &self.legacy,
            Slot::Unified => &self.unified,
        }
    }

    fn active(&self) -> Result<Slot, Error> {
        Slot::active(&self.home).map_err(|e| {
            Error::Unreadable(format!(
                "which login Antigravity reads could not be told ({e})"
            ))
        })
    }

    fn mark_unified(&self, permit: Permit) -> std::io::Result<()> {
        let flag = paths::session_flag(&self.home);
        if let Some(dir) = flag.parent().filter(|dir| !dir.is_dir()) {
            crate::host::fs::create_private_dir(permit, dir)?;
        }
        crate::atomic::write(permit, &flag, b"", crate::atomic::Perms::Secret)
    }

    fn unmark_unified(&self, permit: Permit) -> Result<(), Error> {
        match crate::host::fs::remove_file(permit, &paths::session_flag(&self.home)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::Write(format!(
                "Antigravity's unified session file could not be removed ({e})"
            ))),
            _ => Ok(()),
        }
    }

    fn unread(&self) -> Result<&Kept, Error> {
        Ok(match self.active()? {
            Slot::Legacy => &self.unified,
            Slot::Unified => &self.legacy,
        })
    }

    /// The accounts, each as [`account`] spells it, of the logins in the slot agy does not read,
    /// but for the account signed in. A login agy would read as signed out is nobody's loss.
    pub(crate) fn left_behind(&self, service: &str) -> Result<Vec<String>, Error> {
        let here = self
            .read(service)
            .ok()
            .flatten()
            .and_then(|login| account(&login));
        let mut left: Vec<String> = self
            .unread()?
            .parts_unread(service)?
            .iter()
            .filter_map(|part| match part {
                Part::Whole(login) if !document::unfinished(login) => {
                    Some(account_of(login).unwrap_or_else(|| "an account it does not name".into()))
                }
                _ => None,
            })
            .filter(|who| Some(who) != here.as_ref())
            .collect();
        left.dedup();
        Ok(left)
    }

    /// [`AgyLogin::left_behind`], where writing `incoming` would write over them.
    pub(crate) fn written_over(
        &self,
        service: &str,
        incoming: &serde_json::Value,
    ) -> Result<Vec<String>, Error> {
        if document::slot(incoming) == self.active()? {
            return Ok(Vec::new());
        }
        self.left_behind(service)
    }

    /// Clears the slot agy does not read where every login in it is one of `accounts`'.
    pub(crate) fn clear_unread(
        &self,
        permit: Permit,
        service: &str,
        accounts: &[String],
    ) -> Result<(), Error> {
        let unread = self.unread()?;
        let parts = unread.parts_unread(service)?;
        let mut logins = parts
            .iter()
            .filter_map(|part| match part {
                Part::Whole(login) => Some(account_of(login)),
                _ => None,
            })
            .peekable();
        if logins.peek().is_some()
            && logins.all(|who| who.is_some_and(|who| accounts.contains(&who)))
        {
            unread.delete(permit, service)?;
        }
        Ok(())
    }

    // Written, then marked, as agy does; an interruption between leaves agy on the outgoing
    // login, which is still whole.
    fn write_unified(&self, permit: Permit, service: &str, contents: &str) -> Result<(), Error> {
        if self.active()? == Slot::Legacy {
            let marked = self
                .unified
                .write(permit, service, contents, false)
                .and_then(|()| {
                    crate::fault::point("agy.unified_written");
                    self.mark_unified(permit).map_err(|e| {
                        Error::Write(format!(
                            "Antigravity's unified session file could not be written ({e})"
                        ))
                    })
                });
            if let Err(e) = marked {
                let _ = self.unified.delete(permit, service);
                return Err(e);
            }
            crate::fault::point("agy.marked");
            return self.legacy.delete(permit, service);
        }
        let outgoing = self
            .unified
            .read(service)?
            .and_then(|login| account(&login));
        self.unified.write(permit, service, contents, true)?;
        // What agy left behind goes only with its own account: another's may be its only copy.
        if outgoing != account(contents) {
            let outgoing: Vec<String> = outgoing.into_iter().collect();
            self.clear_unread(permit, service, &outgoing)?;
        }
        Ok(())
    }

    // Written, then unmarked, then the unified login cleared: agy's own order.
    fn write_legacy(&self, permit: Permit, service: &str, contents: &str) -> Result<(), Error> {
        if self.active()? == Slot::Legacy {
            return self.legacy.write(permit, service, contents, true);
        }
        let held = self.legacy.read(service).ok().flatten();
        let unmarked = self
            .legacy
            .write(permit, service, contents, false)
            .and_then(|()| {
                crate::fault::point("agy.legacy_written");
                self.unmark_unified(permit)
            });
        if let Err(e) = unmarked {
            let _ = match held {
                Some(held) => self.legacy.write(permit, service, &held, false),
                None => self.legacy.delete(permit, service),
            };
            return Err(e);
        }
        crate::fault::point("agy.unmarked");
        self.unified.delete(permit, service)
    }
}

// Whose a stored login is, as one spelling of an email.
fn account(login: &str) -> Option<String> {
    account_of(&serde_json::from_str(login).ok()?)
}

// Spelled as `engine::Agy::identify` spells an account's id.
fn account_of(login: &serde_json::Value) -> Option<String> {
    document::email(login).map(str::to_lowercase)
}

impl RawStore for AgyLogin {
    fn kind(&self) -> Backend {
        self.legacy.kind()
    }

    fn contains(&self, service: &str) -> Result<bool, Error> {
        let kept = self.kept(self.active()?);
        Ok(document::merged(&kept.parts(service)?)?.is_some())
    }

    fn read(&self, service: &str) -> Result<Option<String>, Error> {
        self.kept(self.active()?).read(service)
    }

    fn write(&self, permit: Permit, service: &str, contents: &str) -> Result<(), Error> {
        let Part::Whole(incoming) = Part::of(Some(contents))? else {
            return Err(Error::Write("an Antigravity login with no tokens".into()));
        };
        match document::slot(&incoming) {
            Slot::Legacy => self.write_legacy(permit, service, contents),
            Slot::Unified => self.write_unified(permit, service, contents),
        }
    }

    // The login agy reads. The mark stays while another login is left behind, which agy would
    // otherwise sign in with.
    fn delete(&self, permit: Permit, service: &str) -> Result<(), Error> {
        let active = self.active()?;
        self.kept(active).delete(permit, service)?;
        if active == Slot::Unified
            && self
                .legacy
                .parts_unread(service)?
                .iter()
                .all(|p| *p == Part::Nothing)
        {
            self.unmark_unified(permit)?;
        }
        Ok(())
    }
}

impl Kept {
    fn of(ctx: &Context, slot: Slot) -> Kept {
        let host = ctx.host();
        Kept {
            item: (!ctx.agy_files_only)
                .then(|| host.go_keyring(ctx, slot.user()))
                .flatten(),
            files: [
                paths::cli_file(&ctx.home, slot),
                paths::server_file(&ctx.home, slot),
            ]
            .into_iter()
            .map(|path| host.file(path))
            .collect(),
            os: ctx.os,
            marked: paths::markers(ctx).iter().any(|marker| marker.exists()),
        }
    }

    fn places(&self) -> impl Iterator<Item = &dyn RawStore> {
        self.item.iter().chain(&self.files).map(AsRef::as_ref)
    }

    fn is_item(&self, place: &dyn RawStore) -> bool {
        self.item
            .as_deref()
            .is_some_and(|item| std::ptr::addr_eq(item, place))
    }

    fn part(&self, place: &dyn RawStore, service: &str) -> Result<Part, Error> {
        let read = place.read(service)?;
        let text = match read {
            Some(stored) if self.is_item(place) => Some(document::opened(&stored)?),
            other => other,
        };
        Part::of(text.as_deref())
    }

    fn parts(&self, service: &str) -> Result<Vec<Part>, Error> {
        self.places()
            .map(|place| self.part(place, service))
            .collect()
    }

    // The parts of the slot agy does not read, where a damaged one is only something to clear.
    fn parts_unread(&self, service: &str) -> Result<Vec<Part>, Error> {
        self.places()
            .map(|place| match self.part(place, service) {
                Err(Error::Malformed(_)) => Ok(Part::Tokenless(serde_json::json!({}))),
                part => part,
            })
            .collect()
    }

    // Whether the item can hold `login` as go-keyring keeps it: past its ceiling, agy keeps the
    // whole login in its file and clears the item (`agy_split_login`).
    fn fits(&self, item: &dyn RawStore, service: &str, login: &str) -> bool {
        item.cost(service, &document::sealed(login, self.os))
            .is_none_or(|cost| !cost.over())
    }

    fn kind(&self) -> Backend {
        self.item.as_ref().map_or(Backend::File, |item| item.kind())
    }

    // One place's login as it is, where only that place holds any; else the merged one.
    fn read(&self, service: &str) -> Result<Option<String>, Error> {
        let parts = self.parts(service)?;
        let held: Vec<&Part> = parts.iter().filter(|p| **p != Part::Nothing).collect();
        if let [Part::Whole(_)] = held.as_slice() {
            let (place, _) = self
                .places()
                .zip(&parts)
                .find(|(_, part)| matches!(part, Part::Whole(_)))
                .expect("the place that holds it");
            let read = place.read(service)?.expect("held a moment ago");
            return if self.is_item(place) {
                document::opened(&read).map(Some)
            } else {
                Ok(Some(read))
            };
        }
        document::merged(&parts)?
            .map(|login| serde_json::to_string(&login).map_err(|e| Error::Malformed(e.to_string())))
            .transpose()
    }

    // Where the login is now, or where agy would put one; then every other part cleared, so no
    // field of the account switched away from is merged into this one. Written first, cleared
    // after, so an interruption leaves a spare copy and never none. `read_by_agy` says whether
    // this slot is the one agy reads: two logins left in the other are nobody's to keep apart.
    fn write(
        &self,
        permit: Permit,
        service: &str,
        contents: &str,
        read_by_agy: bool,
    ) -> Result<(), Error> {
        let incoming = Part::of(Some(contents))?;
        if !matches!(incoming, Part::Whole(_)) {
            return Err(Error::Write("an Antigravity login with no tokens".into()));
        }
        let parts = if read_by_agy {
            self.parts(service)?
        } else {
            self.parts_unread(service)?
        };
        // Two logins in two places are none Pitboard can tell is agy's, so neither is written over.
        if read_by_agy {
            document::merged(&parts)?;
        }
        let holds = |at: usize| matches!(parts[at], Part::Whole(_));
        let item_fits = self
            .item
            .as_deref()
            .is_some_and(|item| self.fits(item, service, contents));
        // The item is the first place where there is one; the two files follow it.
        let files: Vec<usize> = (usize::from(self.item.is_some())..parts.len()).collect();
        let mut targets: Vec<usize> = (0..parts.len()).filter(|&at| holds(at)).collect();
        if self.item.is_some() && !item_fits && targets.contains(&0) {
            targets.retain(|&at| at != 0);
            if targets.is_empty() {
                targets.clone_from(&files);
            }
        }
        if targets.is_empty() {
            targets = if self.item.is_some() && item_fits && !self.marked {
                vec![0]
            } else {
                files
            };
        }
        let places: Vec<&dyn RawStore> = self.places().collect();
        for &at in &targets {
            let place = places[at];
            let stored = if self.is_item(place) {
                document::sealed(contents, self.os)
            } else {
                contents.to_owned()
            };
            place.write(permit, service, &stored)?;
        }
        crate::fault::point("agy.written");
        for (at, place) in places.iter().enumerate() {
            if !targets.contains(&at) && parts[at] != Part::Nothing {
                place.delete(permit, service)?;
            }
        }
        let back = document::merged(&self.parts(service)?)?;
        let Part::Whole(wanted) = incoming else {
            unreachable!("checked above")
        };
        if back.as_ref() == Some(&wanted) {
            Ok(())
        } else {
            Err(Error::NotDurable(
                "Antigravity's keyring item and token files do not hold what was written".into(),
            ))
        }
    }

    fn delete(&self, permit: Permit, service: &str) -> Result<(), Error> {
        for place in self.places() {
            place.delete(permit, service)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "a test plants agy's marker in its own scratch home, as agy writes one"
)]
mod tests {
    use super::*;
    use crate::context::ScratchMachine;
    use crate::provider::agy::login_for_a_test;
    use serde_json::{Value, json};

    const SERVICE: &str = "pitboard-citest-agy";

    fn machine(home: &Path) -> ScratchMachine {
        ScratchMachine::at(home, |ctx| ctx.with_agy_service(SERVICE))
    }

    fn text(login: &Value) -> String {
        login.to_string()
    }

    // What the item holds, opened as agy opens it.
    fn item(m: &ScratchMachine) -> Option<Value> {
        m.host
            .live()
            .peek(SERVICE)
            .map(|held| serde_json::from_str(&document::opened(&held).unwrap()).unwrap())
    }

    fn file(m: &ScratchMachine, path: PathBuf) -> Option<Value> {
        m.host
            .file_at(path)
            .peek(SERVICE)
            .map(|held| serde_json::from_str(&held).unwrap())
    }

    #[test]
    fn a_login_with_no_place_yet_goes_to_the_item_and_reads_back() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let store = AgyLogin::of(&m.ctx);
        let login = login_for_a_test("a@example.com", "access", "refresh");
        assert!(!store.contains(SERVICE).unwrap());
        store
            .write(Permit::for_a_test(), SERVICE, &text(&login))
            .unwrap();
        assert_eq!(item(&m), Some(login.clone()));
        assert_eq!(file(&m, paths::cli_file(&m.ctx.home, Slot::Legacy)), None);
        assert_eq!(
            file(&m, paths::server_file(&m.ctx.home, Slot::Legacy)),
            None
        );
        let read: Value = serde_json::from_str(&store.read(SERVICE).unwrap().unwrap()).unwrap();
        assert_eq!(read, login);
    }

    // The outgoing account's project, left in a file beside its tokens in the item, would be
    // merged into the incoming login by agy.
    #[test]
    fn a_switch_writes_where_the_login_is_and_clears_every_other_part() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let outgoing = login_for_a_test("a@example.com", "a", "ra");
        m.host
            .live()
            .plant(SERVICE, &document::sealed(&text(&outgoing), m.ctx.os));
        m.host
            .file_at(paths::cli_file(&m.ctx.home, Slot::Legacy))
            .plant(SERVICE, &json!({"project_id": "a-project"}).to_string());
        let store = AgyLogin::of(&m.ctx);
        let mut incoming = login_for_a_test("b@example.com", "b", "rb");
        incoming["project_id"] = json!("b-project");
        store
            .write(Permit::for_a_test(), SERVICE, &text(&incoming))
            .unwrap();
        assert_eq!(item(&m), Some(incoming.clone()));
        assert_eq!(file(&m, paths::cli_file(&m.ctx.home, Slot::Legacy)), None);
        let read: Value = serde_json::from_str(&store.read(SERVICE).unwrap().unwrap()).unwrap();
        assert_eq!(read, incoming);
    }

    #[test]
    fn a_login_past_the_items_ceiling_goes_whole_to_the_files_and_the_item_is_cleared() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let outgoing = login_for_a_test("a@example.com", "a", "ra");
        m.host
            .live()
            .plant(SERVICE, &document::sealed(&text(&outgoing), m.ctx.os));
        m.host.live().takes_on_stdin(4032);
        // Past `security`'s stdin and Credential Manager's 2560 bytes alike.
        let mut incoming = login_for_a_test("b@example.com", "b", "rb");
        incoming["project_id"] = json!("p".repeat(5_000));
        AgyLogin::of(&m.ctx)
            .write(Permit::for_a_test(), SERVICE, &text(&incoming))
            .unwrap();
        assert_eq!(item(&m), None);
        assert_eq!(
            file(&m, paths::cli_file(&m.ctx.home, Slot::Legacy)),
            Some(incoming.clone())
        );
        assert_eq!(
            file(&m, paths::server_file(&m.ctx.home, Slot::Legacy)),
            Some(incoming)
        );
    }

    #[test]
    fn where_agy_marked_its_keyring_wanting_a_new_login_goes_to_the_files() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let marker = &paths::markers(&m.ctx)[1];
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(marker, "2026-11-28T12:00:00Z").unwrap();
        let login = login_for_a_test("a@example.com", "a", "ra");
        AgyLogin::of(&m.ctx)
            .write(Permit::for_a_test(), SERVICE, &text(&login))
            .unwrap();
        assert_eq!(item(&m), None);
        assert_eq!(
            file(&m, paths::server_file(&m.ctx.home, Slot::Legacy)),
            Some(login)
        );
    }

    #[test]
    fn where_agy_keeps_files_alone_its_item_is_never_read() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let mut ctx = m.ctx.clone();
        ctx.agy_files_only = true;
        let in_item = login_for_a_test("a@example.com", "a", "ra");
        m.host
            .live()
            .plant(SERVICE, &document::sealed(&text(&in_item), ctx.os));
        let store = AgyLogin::of(&ctx);
        assert!(!store.contains(SERVICE).unwrap());
        let login = login_for_a_test("b@example.com", "b", "rb");
        store
            .write(Permit::for_a_test(), SERVICE, &text(&login))
            .unwrap();
        assert_eq!(item(&m), Some(in_item), "left as it was");
        assert_eq!(
            file(&m, paths::cli_file(&ctx.home, Slot::Legacy)),
            Some(login)
        );
    }

    #[test]
    fn two_logins_in_two_places_are_refused_rather_than_guessed_at() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let (a, b) = (
            login_for_a_test("a@example.com", "a", "ra"),
            login_for_a_test("b@example.com", "b", "rb"),
        );
        m.host
            .live()
            .plant(SERVICE, &document::sealed(&text(&a), m.ctx.os));
        m.host
            .file_at(paths::server_file(&m.ctx.home, Slot::Legacy))
            .plant(SERVICE, &text(&b));
        let store = AgyLogin::of(&m.ctx);
        assert!(matches!(store.read(SERVICE), Err(Error::Unreadable(_))));
        assert!(
            store
                .write(Permit::for_a_test(), SERVICE, &text(&a))
                .is_err()
        );
        assert_eq!(
            file(&m, paths::server_file(&m.ctx.home, Slot::Legacy)),
            Some(b),
            "nothing changed"
        );
    }

    fn unified(email: &str, refresh: &str) -> Value {
        let mut login = login_for_a_test(email, "access", refresh);
        login["unified"] = json!(true);
        login
    }

    fn unified_item(m: &ScratchMachine) -> Option<Value> {
        m.host
            .live()
            .peek(&format!("{SERVICE}/antigravity-unified"))
            .map(|held| serde_json::from_str(&document::opened(&held).unwrap()).unwrap())
    }

    // A login agy moved to the unified slot, over one it left in the legacy slot.
    fn moved(m: &ScratchMachine, left: &Value, now: &Value) {
        m.host
            .live()
            .plant(SERVICE, &document::sealed(&text(left), m.ctx.os));
        m.host.live().plant(
            &format!("{SERVICE}/antigravity-unified"),
            &document::sealed(&text(now), m.ctx.os),
        );
        let flag = paths::session_flag(&m.ctx.home);
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        std::fs::write(flag, "").unwrap();
    }

    fn read(m: &ScratchMachine) -> Option<Value> {
        AgyLogin::of(&m.ctx)
            .read(SERVICE)
            .unwrap()
            .map(|login| serde_json::from_str(&login).unwrap())
    }

    fn write(m: &ScratchMachine, login: &Value) {
        AgyLogin::of(&m.ctx)
            .write(Permit::for_a_test(), SERVICE, &text(login))
            .unwrap();
    }

    #[test]
    fn where_agy_moved_to_the_unified_login_the_one_it_left_is_not_read() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let left = login_for_a_test("a@example.com", "a", "ra");
        let now = unified("b@example.com", "rb");
        moved(&m, &left, &now);
        assert_eq!(read(&m), Some(now));
        assert_eq!(
            AgyLogin::of(&m.ctx).left_behind(SERVICE).unwrap(),
            ["a@example.com"]
        );
    }

    #[test]
    fn a_unified_login_goes_where_agy_reads_one_and_the_outgoing_login_goes() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        write(&m, &login_for_a_test("a@example.com", "a", "ra"));
        let incoming = unified("b@example.com", "rb");
        write(&m, &incoming);
        assert_eq!(unified_item(&m), Some(incoming.clone()));
        assert_eq!(item(&m), None);
        assert!(paths::session_flag(&m.ctx.home).is_file());
        assert_eq!(read(&m), Some(incoming));
    }

    #[test]
    fn an_older_login_takes_the_unified_one_and_its_mark_away() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        write(&m, &unified("a@example.com", "ra"));
        let incoming = login_for_a_test("b@example.com", "b", "rb");
        write(&m, &incoming);
        assert_eq!(item(&m), Some(incoming.clone()));
        assert_eq!(unified_item(&m), None);
        assert!(!paths::session_flag(&m.ctx.home).exists());
        assert_eq!(read(&m), Some(incoming));
    }

    #[test]
    fn what_agy_left_behind_goes_with_its_own_account_and_no_other() {
        let left = login_for_a_test("A@example.com", "a", "ra");
        for (outgoing, incoming, stays) in [
            ("a@example.com", "b@example.com", false),
            ("c@example.com", "b@example.com", true),
            ("a@example.com", "a@example.com", true),
        ] {
            let home = tempfile::tempdir().unwrap();
            let m = machine(home.path());
            moved(&m, &left, &unified(outgoing, "ro"));
            write(&m, &unified(incoming, "ri"));
            assert_eq!(item(&m).is_some(), stays, "{outgoing} to {incoming}");
        }
    }

    #[test]
    fn taking_the_unified_login_away_never_signs_agy_in_with_the_one_left_behind() {
        let home = tempfile::tempdir().unwrap();
        let m = machine(home.path());
        let left = login_for_a_test("a@example.com", "a", "ra");
        moved(&m, &left, &unified("b@example.com", "rb"));
        AgyLogin::of(&m.ctx)
            .delete(Permit::for_a_test(), SERVICE)
            .unwrap();
        assert_eq!(read(&m), None);
        assert_eq!(item(&m), Some(left), "another account's, left as it was");
    }
}
