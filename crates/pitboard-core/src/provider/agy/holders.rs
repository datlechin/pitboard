//! What holds Antigravity's login while it runs (`agy_holders`): the App, whose language
//! server keeps the session in memory, the IDE with the agy hub it starts, and every other agy.
//! Each renews the login from memory and writes it back, over a switch.

use crate::holder::{AppId, Holder, Location, Noun, Remedy};
use crate::host::{Listed, Os};
use std::path::Component;

/// What holds it, by kind, most particular first: the App and the IDE, which Pitboard can ask
/// to quit on macOS (bundles `com.google.antigravity` and `com.google.antigravity-ide`, App
/// 2.36.0's and IDE 2.8.0's `Info.plist`), and every other program of Antigravity's, agy among
/// them, which the person closes. The agy hub the IDE starts from `~/.gemini/bin`, outside its
/// bundle, is the IDE's by its parent, its plugin helper (`holder::classify_listed`).
pub(crate) const HOLDERS: &[Holder] = &[
    Holder {
        kind: "antigravity_app",
        noun: Noun::One("the Antigravity app"),
        location: Location::Within("Antigravity.app"),
        remedy: Remedy::ReopenApp {
            app: AppId::MacBundle("com.google.antigravity"),
            name: "Antigravity",
        },
    },
    Holder {
        kind: "antigravity_ide",
        noun: Noun::One("the Antigravity IDE"),
        location: Location::Within("Antigravity IDE.app"),
        remedy: Remedy::ReopenApp {
            app: AppId::MacBundle("com.google.antigravity-ide"),
            name: "Antigravity IDE",
        },
    },
    Holder {
        kind: "antigravity_program",
        noun: Noun::Counted {
            one: "other Antigravity program, such as `agy`",
            many: "other Antigravity programs, such as `agy`",
        },
        location: Location::Anywhere,
        remedy: Remedy::Restart,
    },
];

// The programs by their file names: agy as its installer names it and as its archive does, the
// language server the App runs, and the IDE's own program (IDE 2.8.0's `applicationName`).
const PROGRAMS: [&str; 4] = ["agy", "antigravity", "language_server", "antigravity-ide"];

// The bundles whose every program counts, on macOS: the App's and the IDE's.
const BUNDLES: [&str; 2] = ["Antigravity.app", "Antigravity IDE.app"];

/// Whether `one` holds Antigravity's login on `os`. Read broadly on purpose: a process counted
/// that holds nothing costs a person a quit, one missed costs them the switch.
pub(crate) fn holds(os: Os, one: &Listed) -> bool {
    let named = |name: &str| match os {
        Os::Windows => {
            let name = name.to_ascii_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name).to_owned();
            PROGRAMS.contains(&name.as_str())
        }
        Os::MacOs | Os::Linux => PROGRAMS.contains(&name),
    };
    let in_a_bundle = os == Os::MacOs
        && one.path.components().any(|part| match part {
            Component::Normal(name) => BUNDLES.iter().any(|bundle| name == *bundle),
            _ => false,
        });
    in_a_bundle
        || one
            .path
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(named)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn at(path: &str) -> Listed {
        Listed {
            pid: 812,
            parent: 1,
            path: PathBuf::from(path),
            package: None,
            placed: true,
        }
    }

    #[test]
    fn every_part_of_antigravity_holds_its_login_and_nothing_else_does() {
        for path in [
            "/Users/a/.local/bin/agy",
            "/Applications/Antigravity.app/Contents/Resources/bin/language_server",
            "/Applications/Antigravity.app/Contents/MacOS/Antigravity",
            "/Applications/Antigravity IDE.app/Contents/Frameworks/Code Helper.app/x",
        ] {
            assert!(holds(Os::MacOs, &at(path)), "{path}");
        }
        assert!(holds(Os::Linux, &at("/home/a/.local/bin/agy")));
        assert!(holds(
            Os::Linux,
            &at("/opt/antigravity-ide/antigravity-ide")
        ));
        assert!(
            holds(Os::Windows, &at("AGY.EXE")),
            "Windows names a program in any case"
        );
        assert!(holds(Os::Windows, &at("language_server.exe")));
        for path in [
            "/usr/bin/claude",
            "/Applications/Claude.app/Contents/MacOS/Claude",
            "/home/a/agy-notes/vim",
            "/usr/bin/agyx",
        ] {
            assert!(!holds(Os::MacOs, &at(path)), "{path}");
            assert!(!holds(Os::Linux, &at(path)), "{path}");
        }
    }
}

#[cfg(test)]
mod refusing {
    use crate::context::ScratchMachine;
    use crate::error::Error;
    use crate::provider::agy::engine::Agy;

    // A switch is refused while any of it runs, and while whether any does cannot be told.
    #[test]
    fn antigravitys_login_moves_only_while_nothing_holds_it() {
        let home = tempfile::tempdir().unwrap();
        let m = ScratchMachine::at(home.path(), |ctx| ctx);
        assert!(crate::switch::unheld(&m.ctx, &Agy).is_ok());

        m.host.runs_at("agy", &["/Users/a/.local/bin/agy"]);
        m.host.runs_at(
            "language_server",
            &["/Applications/Antigravity.app/Contents/Resources/bin/language_server"],
        );
        match crate::switch::unheld(&m.ctx, &Agy) {
            Err(Error::LoginHeld { holding, .. }) => {
                assert_eq!(
                    holding,
                    [
                        "the Antigravity app (pid 1001)",
                        "1 other Antigravity program, such as `agy` (pid 1000)",
                    ]
                );
                let said = Error::LoginHeld {
                    tool: crate::provider::ProviderId::Agy,
                    holding,
                }
                .to_string();
                assert!(said.contains("Antigravity's login is in use by"), "{said}");
                assert!(said.ends_with("Nothing has changed."), "{said}");
            }
            other => panic!("{other:?}"),
        }

        m.host.without_a_process_list();
        assert!(matches!(
            crate::switch::unheld(&m.ctx, &Agy),
            Err(Error::AppStateUnknown {
                app: "Antigravity",
                ..
            })
        ));
    }

    // A sign-in leaves the login in use alone, so another account is added while Antigravity
    // runs. Only putting a new login in place of the one in use waits for it to close.
    #[test]
    fn another_account_signs_in_while_antigravity_runs() {
        let home = tempfile::tempdir().unwrap();
        let program = super::super::program_for_a_test(home.path());
        let m = ScratchMachine::at(home.path(), |ctx| ctx.with_agy_program(program));
        // agy, which holds the login on every system, where the IDE's own bundle counts only on
        // macOS.
        m.host.runs_at("agy", &["/Users/a/.gemini/bin/agy"]);
        assert!(crate::switch::unheld(&m.ctx, &Agy).is_err());
        assert!(crate::switch::ready_to_sign_in(&m.ctx, &Agy).is_ok());
    }

    #[test]
    fn claude_code_and_codex_switch_whatever_runs() {
        let home = tempfile::tempdir().unwrap();
        let m = ScratchMachine::at(home.path(), |ctx| ctx);
        m.host.without_a_process_list();
        for tool in [
            crate::provider::documents()
                .find(|tool| tool.id() == crate::provider::ProviderId::Claude)
                .unwrap(),
            crate::provider::documents()
                .find(|tool| tool.id() == crate::provider::ProviderId::Codex)
                .unwrap(),
        ] {
            assert!(crate::switch::unheld(&m.ctx, tool).is_ok());
        }
    }
}

#[cfg(test)]
mod saying {
    use crate::context::ScratchMachine;
    use crate::provider::ProviderId;
    use crate::switch::{StillHolding, still_holding};

    // What holds the sign-in is said by kind, the App first, so the apps can quit it.
    #[test]
    fn what_holds_antigravitys_login_is_said_by_kind() {
        let home = tempfile::tempdir().unwrap();
        let m = ScratchMachine::at(home.path(), |ctx| ctx);
        assert!(matches!(
            still_holding(&m.ctx, ProviderId::Agy),
            StillHolding::Nothing
        ));
        m.host.runs_at(
            "language_server",
            &["/Applications/Antigravity.app/Contents/Resources/bin/language_server"],
        );
        m.host.runs_at("agy", &["agy", "/Users/a/.local/bin/agy"]);
        let StillHolding::These(holding) = still_holding(&m.ctx, ProviderId::Agy) else {
            panic!("held");
        };
        let kinds: Vec<&str> = holding.iter().map(|held| held.holder.kind).collect();
        assert_eq!(kinds, ["antigravity_app", "antigravity_program"]);
        assert_eq!(holding[1].pids.len(), 2);
        assert!(ProviderId::Agy.waits_for_holders());
        assert!(!ProviderId::Codex.waits_for_holders());
    }

    // IDE 2.8.0 on macOS starts the agy hub from `~/.gemini/bin` as a child of its plugin
    // helper (pull request #458). The hub quits with the IDE, so it is the IDE's; an agy started
    // from a shell in the IDE's terminal is a session of its own. Only on macOS does the IDE's
    // bundle make its helpers the IDE's.
    // windows: the Antigravity IDE's bundle is macOS's own
    #[cfg(target_os = "macos")]
    #[test]
    fn the_agy_the_ide_starts_is_the_ides_and_one_typed_in_its_terminal_is_not() {
        let home = tempfile::tempdir().unwrap();
        let m = ScratchMachine::at(home.path(), |ctx| ctx);
        let ide = "/Applications/Antigravity IDE.app/Contents/Frameworks";
        let plugin = format!(
            "{ide}/Antigravity IDE Helper (Plugin).app/Contents/MacOS/Antigravity IDE Helper (Plugin)"
        );
        let pty = format!("{ide}/Antigravity IDE Helper.app/Contents/MacOS/Antigravity IDE Helper");
        let (hub, shell, typed) = (
            "/Users/a/.gemini/bin/agy",
            "/bin/zsh",
            "/Users/a/.local/bin/agy",
        );
        m.host
            .runs_at("Antigravity IDE Helper (Plugin)", &[&plugin]);
        m.host.runs_at("Antigravity IDE Helper", &[&pty]);
        m.host.runs_at("zsh", &[shell]);
        m.host.child_of(hub, &plugin);
        m.host.child_of(shell, &pty);
        m.host.child_of(typed, shell);

        m.host.runs_at("agy", &[hub]);
        let StillHolding::These(holding) = still_holding(&m.ctx, ProviderId::Agy) else {
            panic!("held");
        };
        assert_eq!(kinds(&holding), [("antigravity_ide", 3)]);

        m.host.runs_at("agy", &[hub, typed]);
        let StillHolding::These(holding) = still_holding(&m.ctx, ProviderId::Agy) else {
            panic!("held");
        };
        assert_eq!(
            kinds(&holding),
            [("antigravity_ide", 3), ("antigravity_program", 1)]
        );
    }

    #[cfg(target_os = "macos")]
    fn kinds(holding: &[crate::holder::Holding]) -> Vec<(&'static str, usize)> {
        holding
            .iter()
            .map(|held| (held.holder.kind, held.pids.len()))
            .collect()
    }
}
