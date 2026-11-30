//! Antigravity's section: whether agy is there, where its one login is kept and whose it is,
//! what holds it now, and Google's terms. Read without running agy and asking nobody.

use super::{Check, ok, warn};
use crate::context::Context;
use crate::holder::Holding;
use crate::provider::ProviderId;
use crate::provider::agy::{document, live::AgyLogin, paths};
use crate::state::State;
use crate::store::{Backend, RawStore};
use std::path::PathBuf;

pub(crate) struct AgyFacts {
    pub(crate) program: Option<PathBuf>,
    pub(crate) enrolled: usize,
    // Whose login is stored and where, `Ok(None)` for none, and why it did not read.
    pub(crate) login: Result<Option<(String, Backend)>, String>,
    // Each kind of holder keeping the login in memory; `None` where nobody can tell.
    pub(crate) holding: Option<Vec<Holding>>,
    pub(crate) terms_read: bool,
}

impl AgyFacts {
    // Installed or enrolled: a machine with neither is not judged on Antigravity.
    pub(crate) fn here(&self) -> bool {
        self.program.is_some() || self.enrolled > 0
    }
}

pub(super) fn agy_facts(ctx: &Context, state: Option<&State>) -> AgyFacts {
    let mut facts = AgyFacts {
        program: crate::provider::program_of(ctx, ProviderId::Agy),
        enrolled: state.map_or(0, |state| {
            state
                .accounts
                .iter()
                .filter(|account| account.provider() == ProviderId::Agy)
                .count()
        }),
        login: Ok(None),
        holding: Some(Vec::new()),
        terms_read: state.is_some_and(|state| state.terms_read.contains_key("agy")),
    };
    // A machine without Antigravity is read nothing of: neither its store nor what runs.
    if !facts.here() {
        return facts;
    }
    let store = AgyLogin::of(ctx);
    facts.login = store
        .read(&paths::service(ctx))
        .map_err(|e| e.to_string())
        .map(|found| {
            let found: serde_json::Value = serde_json::from_str(&found?).ok()?;
            Some((document::email(&found)?.to_owned(), store.kind()))
        });
    facts.holding = match crate::switch::still_holding(ctx, ProviderId::Agy) {
        crate::switch::StillHolding::Nothing => Some(Vec::new()),
        crate::switch::StillHolding::These(holding) => Some(holding),
        crate::switch::StillHolding::Unknown => None,
    };
    facts
}

pub(super) fn judge_agy(facts: &AgyFacts) -> Vec<Check> {
    let mut checks = Vec::new();
    checks.push(match &facts.program {
        Some(program) => ok("agy_program", "agy", program.display().to_string()),
        None => warn(
            "agy_program",
            "agy",
            "not found",
            "Adding an Antigravity account runs agy's own sign-in. Install agy from \
             https://antigravity.google/docs/getting-started/, or set PITBOARD_AGY to its path.",
        ),
    });
    checks.push(match &facts.login {
        Ok(Some((email, kept))) => ok(
            "agy_login",
            "Antigravity login",
            format!(
                "{email}'s, kept {}",
                match kept {
                    Backend::File => "in agy's token files",
                    _ => "in this computer's credential store",
                }
            ),
        ),
        Ok(None) => ok("agy_login", "Antigravity login", "nothing is signed in"),
        Err(why) => warn(
            "agy_login",
            "Antigravity login",
            why.clone(),
            "Pitboard switches Antigravity only once its login reads. Unlock the store it is \
             kept in, or sign in to Antigravity again.",
        ),
    });
    checks.push(match &facts.holding {
        Some(holding) if holding.is_empty() => ok(
            "agy_holding",
            "what holds it",
            "nothing of Antigravity runs",
        ),
        Some(holding) => warn(
            "agy_holding",
            "what holds it",
            format!(
                "{} {}",
                crate::holder::described_with_pids(holding),
                if crate::holder::plural(holding) {
                    "run"
                } else {
                    "runs"
                }
            ),
            "A switch waits until each is closed: quit Antigravity and its IDE, and every agy.",
        ),
        None => warn(
            "agy_holding",
            "what holds it",
            "the list of processes could not be read",
            "A switch is refused until it can tell that nothing of Antigravity runs.",
        ),
    });
    checks.push(ok(
        "agy_terms",
        "Google's terms",
        format!(
            "{}: {} and {}",
            if facts.terms_read || facts.enrolled > 0 {
                "read before the first account"
            } else {
                "shown before the first account"
            },
            crate::words::ANTIGRAVITY_TERMS_URL,
            crate::words::ANTIGRAVITY_FAQ_URL
        ),
    ));
    checks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::Level;

    fn facts() -> AgyFacts {
        AgyFacts {
            program: Some(PathBuf::from("/home/x/.local/bin/agy")),
            enrolled: 1,
            login: Ok(Some(("work@example.com".into(), Backend::Keychain))),
            holding: Some(Vec::new()),
            terms_read: true,
        }
    }

    #[test]
    fn a_healthy_antigravity_says_its_program_login_holders_and_terms() {
        let checks = judge_agy(&facts());
        let codes: Vec<&str> = checks.iter().map(|c| c.code).collect();
        assert_eq!(
            codes,
            ["agy_program", "agy_login", "agy_holding", "agy_terms"]
        );
        assert!(checks.iter().all(|c| c.level == Level::Ok));
        assert!(checks[1].detail.contains("work@example.com"));
        assert!(
            checks[3]
                .detail
                .contains("https://antigravity.google/terms")
        );
    }

    #[test]
    fn what_holds_it_and_a_missing_agy_are_warned_of() {
        let holding = vec![Holding {
            holder: crate::provider::agy::holders::HOLDERS[2],
            pids: vec![812],
            program: "agy",
        }];
        let checks = judge_agy(&AgyFacts {
            program: None,
            holding: Some(holding),
            ..facts()
        });
        assert_eq!(checks[0].level, Level::Warn);
        assert_eq!(checks[2].level, Level::Warn);
        assert!(checks[2].detail.contains("pid 812"), "{}", checks[2].detail);
        let ide = vec![Holding {
            holder: crate::provider::agy::holders::HOLDERS[1],
            pids: vec![10, 11, 12, 13, 14],
            program: "agy",
        }];
        let ide_checks = judge_agy(&AgyFacts {
            holding: Some(ide),
            ..facts()
        });
        assert_eq!(
            ide_checks[2].detail,
            "the Antigravity IDE (pid 10, 11, 12 and 2 more) runs"
        );
        let unknown = judge_agy(&AgyFacts {
            holding: None,
            ..facts()
        });
        assert_eq!(unknown[2].level, Level::Warn);
    }

    #[test]
    fn a_machine_without_antigravity_is_not_judged_on_it() {
        let none = AgyFacts {
            program: None,
            enrolled: 0,
            ..facts()
        };
        assert!(!none.here());
        assert!(facts().here());
    }
}
