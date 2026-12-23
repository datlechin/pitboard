//! Where Antigravity keeps its login (`agy_login_item`, `agy_token_files`, `agy_two_slots`).

use crate::context::{Context, Environment};
use crate::host::Os;
use std::io;
use std::path::{Path, PathBuf};

/// go-keyring's user for Antigravity's first login, under [`service`].
pub(crate) const USER: &str = "antigravity";

/// The two places agy keeps a login of its own in, of which it reads one (`agy_two_slots`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    Legacy,
    /// A login of Google's unified sign-in.
    Unified,
}

impl Slot {
    /// go-keyring's user for the login kept here.
    pub(crate) fn user(self) -> &'static str {
        match self {
            Slot::Legacy => USER,
            Slot::Unified => "antigravity-unified",
        }
    }

    fn file(self, legacy: &str) -> String {
        match self {
            Slot::Legacy => legacy.to_owned(),
            Slot::Unified => format!("{legacy}-unified"),
        }
    }

    /// The one agy reads in `home`: a link is followed and anything but absence refused, as its
    /// own `os.Stat` does.
    pub(crate) fn active(home: &Path) -> io::Result<Slot> {
        match std::fs::metadata(session_flag(home)) {
            Ok(_) => Ok(Slot::Unified),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Slot::Legacy),
            Err(e) => Err(e),
        }
    }
}

/// The empty file that says agy's login is the unified one, for every surface.
pub(crate) fn session_flag(home: &Path) -> PathBuf {
    home.join(".gemini").join("antigravity-unified-session")
}

/// The service agy keeps its login under. A test's own, where it named one.
pub(crate) fn service(ctx: &Context) -> String {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(service) = &ctx.agy_service {
        return service.clone();
    }
    let _ = ctx;
    "gemini".to_owned()
}

/// `.gemini` in the home, where every surface keeps its files: `HOME`, or `USERPROFILE` on
/// Windows, as Go's `os.UserHomeDir` reads them.
pub(crate) fn gemini_dir(ctx: &Context) -> PathBuf {
    ctx.home.join(".gemini")
}

/// The CLI's own token file, with its default `--gemini_dir` and `--app_data_dir`.
pub(crate) fn cli_file(home: &Path, slot: Slot) -> PathBuf {
    home.join(".gemini")
        .join("antigravity-cli")
        .join(slot.file("antigravity-oauth-token"))
}

/// The language server's, which the App, `agy --hub` and the server inside the CLI read.
pub(crate) fn server_file(home: &Path, slot: Slot) -> PathBuf {
    home.join(".gemini")
        .join(slot.file("jetski-standalone-oauth-token"))
}

/// The files that say agy found its keyring wanting and keeps its login in its token files.
pub(crate) fn markers(ctx: &Context) -> [PathBuf; 2] {
    let marker = "antigravity-keyring-unavailable";
    [
        gemini_dir(ctx)
            .join("antigravity-cli")
            .join("cache")
            .join(marker),
        gemini_dir(ctx).join("cache").join(marker),
    ]
}

/// Whether agy, started with `env`, keeps its login in files alone whatever its keyring holds
/// (`agy_files_only`): `AGY_CLI_FORCE_FILE_TOKEN_STORAGE` true, and on Linux no session bus,
/// a sign-in over SSH, or WSL.
pub(crate) fn files_only(env: &Environment) -> bool {
    let forced = env
        .text("AGY_CLI_FORCE_FILE_TOKEN_STORAGE")
        .is_some_and(|value| matches!(value, "1" | "t" | "T" | "true" | "TRUE" | "True"));
    let linux_without = env.os() == Os::Linux
        && (env
            .text("DBUS_SESSION_BUS_ADDRESS")
            .is_none_or(str::is_empty)
            || ["SSH_TTY", "SSH_CLIENT", "SSH_CONNECTION"]
                .into_iter()
                .any(|name| env.set(name))
            || ["WSL_DISTRO_NAME", "WSL_INTEROP"]
                .into_iter()
                .any(|name| env.set(name)));
    forced || linux_without
}

/// Where agy's installer puts it (getting-started page, read on 28 November 2026), and on
/// macOS where the Antigravity app and IDE put the agy they run, `~/.gemini/bin`, for somebody
/// who never ran the installer (seen with App 2.36.0 and IDE 2.8.0, pull request #458).
pub(crate) fn install_places(env: &Environment) -> Vec<PathBuf> {
    let home = env.home();
    let own: Vec<PathBuf> = match env.os() {
        Os::MacOs => vec![
            home.join(".local").join("bin"),
            home.join(".gemini").join("bin"),
        ],
        Os::Linux => vec![home.join(".local").join("bin")],
        Os::Windows => env
            .named_folder("LOCALAPPDATA")
            .map(|mut dir| {
                dir.extend(["agy", "bin"]);
                dir
            })
            .into_iter()
            .collect(),
    };
    own.into_iter().chain(env.os().package_bins(env)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agy_keeps_files_alone_where_its_environment_says() {
        let on = |os, vars: &[(&str, &str)]| files_only(&Environment::on(os, vars.to_vec()));
        let bus = ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus");
        assert!(!on(Os::MacOs, &[]));
        assert!(!on(Os::Linux, &[bus]));
        assert!(on(Os::Linux, &[]), "no session bus");
        assert!(on(Os::Linux, &[bus, ("SSH_CONNECTION", "a b c d")]));
        assert!(on(Os::Linux, &[bus, ("WSL_DISTRO_NAME", "Ubuntu")]));
        assert!(on(
            Os::MacOs,
            &[("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "true")]
        ));
        assert!(!on(
            Os::Windows,
            &[("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "no")]
        ));
        assert!(
            !on(Os::MacOs, &[("SSH_CONNECTION", "a b c d")]),
            "Linux's rule only"
        );
    }

    #[test]
    fn agy_is_looked_for_where_its_installer_and_on_a_mac_its_apps_put_it() {
        let places =
            |os, vars: &[(&str, &str)]| install_places(&Environment::on(os, vars.to_vec()));
        assert_eq!(
            places(Os::MacOs, &[("HOME", "/Users/a")])[..2],
            [
                PathBuf::from("/Users/a/.local/bin"),
                PathBuf::from("/Users/a/.gemini/bin"),
            ],
            "the installer's place first"
        );
        assert!(
            !places(Os::Linux, &[("HOME", "/home/a")])
                .contains(&PathBuf::from("/home/a/.gemini/bin")),
            "where the apps put agy is seen on a Mac alone"
        );
    }
}
