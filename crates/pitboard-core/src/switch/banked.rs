//! Spending one of a Codex account's banked resets, which resets its limits now, under the lock
//! every change takes. Each spend is asked under a key of its own, which OpenAI answers once
//! (`codex_banked_reset_spend`), and the account's reading is asked again after it, so what it
//! holds is what OpenAI says and not a count kept here.

use super::{Result, Settled, identify, renew};
use crate::error::{Cause, Error};
use crate::park;
use crate::provider::codex::api::Spend;
use crate::provider::codex::engine;
use crate::provider::{self, ProviderError, ProviderId};
use crate::state::Key;
use crate::status::{self, Login};

/// How long ahead of its expiry a parked access token is renewed before it is sent.
const AHEAD_SECONDS: i64 = 60;

/// A banked reset spent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    /// The account, as it is typed.
    pub account: String,
    /// How many of its limits the reset reset, as OpenAI said.
    pub limits: u32,
    /// The banked resets it holds now, where a reading taken after it said.
    pub left: Option<u32>,
}

/// Spends one of the banked resets of the account `key` names.
pub(crate) fn spend(settled: Settled, key: &Key) -> Result<Spent> {
    let Settled {
        _exclusive,
        mut state,
        ctx,
        permit,
    } = settled;
    let ctx = &ctx;
    let label = state.typed(key);
    let account = state
        .get(key)
        .cloned()
        .ok_or_else(|| Error::AccountUnknown {
            label: label.clone(),
            enrolled: state.labels(key.provider),
        })?;
    if key.provider != ProviderId::Codex {
        return Err(Error::BankedResetUnsupported {
            tool: key.provider,
            label,
        });
    }
    let tool = provider::codex();
    let (login, which) = match account.parked.clone() {
        Some(mut held) => {
            if held
                .access_expires_at
                .is_some_and(|at| at <= ctx.now() + AHEAD_SECONDS)
            {
                held = renew::renew_one(ctx, permit, &mut state, tool, key, &held)?.ok_or_else(
                    || Error::BankedResetFailed {
                        label: label.clone(),
                        cause: Some(Cause::Unreachable),
                        detail: "OpenAI could not be reached to renew its parked login".into(),
                    },
                )?;
            }
            (park::load(ctx, tool, key, &held)?, Login::Parked)
        }
        None => match identify::now(ctx, permit, &mut state, tool)? {
            identify::Live::Login(login) if account.owned_by(&login.owner) => {
                (login.document, Login::Live)
            }
            _ => {
                return Err(Error::NothingParked {
                    tool: key.provider,
                    label,
                });
            }
        },
    };
    let spent = engine::spend_reset(ctx, permit, &login, &request_key()).map_err(|error| {
        Error::BankedResetFailed {
            label: label.clone(),
            cause: match error {
                ProviderError::ShapeUnexpected { .. } => None,
                ref error => Some(Cause::of_provider(error)),
            },
            detail: error.to_string(),
        }
    })?;
    // Whatever it came to, so a count that was out of date is not offered again.
    let reading = status::ask_one(ctx, permit, tool, &account.id, &login, which);
    match spent {
        Spend::Reset { limits } => Ok(Spent {
            account: label,
            limits,
            left: reading.and_then(|reading| reading.banked_resets),
        }),
        Spend::NothingToReset => Err(Error::BankedResetNothingToReset { label }),
        Spend::NoneHeld => Err(Error::BankedResetNoneHeld { label }),
    }
}

// A version 4 UUID, from the random keys the system seeds each new hasher with: a key no other
// spend asks under, which is all it has to be.
fn request_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let half = |salt: u64| {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(salt);
        hasher.write_u32(std::process::id());
        hasher.finish()
    };
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let high = half(at as u64);
    let low = half((at >> 64) as u64 ^ high);
    let high = (high & !0xF000) | 0x4000;
    let low = (low & !(0b11 << 62)) | (0b10 << 62);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        high >> 32,
        (high >> 16) & 0xFFFF,
        high & 0xFFFF,
        low >> 48,
        low & 0xFFFF_FFFF_FFFF
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::scripted::{Answer, Asked, Trouble};
    use crate::service::Pitboard;
    use crate::switch::harness::{NOW, audit_lines, codex_access, codex_machine, machine, window};
    use crate::usage::{Snapshot, Source};

    fn holding(count: u32) -> Snapshot {
        Snapshot {
            windows: vec![window("five_hour", 100.0)],
            observed_at: Some(NOW),
            answered_at: Some(NOW),
            lists_every_limit: false,
            source: Source::Live,
            banked_resets: Some(count),
        }
    }

    fn keys(asked: &[Asked]) -> Vec<String> {
        asked
            .iter()
            .filter_map(|asked| match asked {
                Asked::SpendReset { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect()
    }

    /// A parked account spends one with its own login, under a key of its own each time, and
    /// says how many it holds after, as OpenAI then says.
    #[test]
    fn a_parked_account_spends_one_and_says_how_many_it_holds_after() {
        let m = codex_machine("banked-parked");
        let access = codex_access("there-refresh");
        m.api.using(&access, holding(2)).spends_reset(
            &access,
            Answer::Give(Spend::Reset { limits: 2 }),
            Some(Snapshot {
                windows: vec![window("five_hour", 0.0)],
                ..holding(1)
            }),
        );
        let pitboard = Pitboard::new(m.ctx.clone());

        let spent = pitboard
            .spend_banked_reset("codex/there")
            .expect("spent")
            .value;
        assert_eq!(
            spent,
            Spent {
                account: "codex/there".into(),
                limits: 2,
                left: Some(1),
            }
        );
        pitboard
            .spend_banked_reset("codex/there")
            .expect("spent again");
        let keys = keys(&m.api.asked());
        assert_eq!(keys.len(), 2, "{keys:?}");
        assert_ne!(keys[0], keys[1], "each spend is asked under its own key");
        assert_eq!(
            audit_lines(&m, "spend-reset"),
            [
                ("codex/there".to_owned(), "ok".to_owned()),
                ("codex/there".to_owned(), "ok".to_owned())
            ]
        );
    }

    /// The account in use spends one with the login Codex has stored.
    #[test]
    fn the_account_in_use_spends_one_with_the_login_codex_has_stored() {
        let m = codex_machine("banked-in-use");
        let access = codex_access("here-refresh");
        m.api.using(&access, holding(1)).spends_reset(
            &access,
            Answer::Give(Spend::Reset { limits: 1 }),
            Some(holding(0)),
        );

        let spent = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/here")
            .expect("spent")
            .value;
        assert_eq!(spent.left, Some(0));
        assert!(
            m.api.asked().iter().any(
                |asked| matches!(asked, Asked::SpendReset { access_token, .. } if *access_token == access)
            ),
            "asked with its own login"
        );
    }

    /// What OpenAI says spent nothing is a refusal, in its own code, and the reading is asked
    /// again all the same, so a count out of date is not offered again.
    #[test]
    fn what_spent_nothing_is_refused_in_its_own_code() {
        for (answer, code) in [
            (Spend::NoneHeld, "banked_reset_none_held"),
            (Spend::NothingToReset, "banked_reset_nothing_to_reset"),
        ] {
            let m = codex_machine(code);
            let access = codex_access("there-refresh");
            m.api.using(&access, holding(1)).spends_reset(
                &access,
                Answer::Give(answer),
                Some(holding(0)),
            );

            let refused = Pitboard::new(m.ctx.clone())
                .spend_banked_reset("codex/there")
                .expect_err("nothing spent");
            assert_eq!(refused.error.code(), code);
            assert_eq!(
                audit_lines(&m, "spend-reset"),
                [("codex/there".to_owned(), code.to_owned())]
            );
            assert!(
                m.api
                    .asked()
                    .iter()
                    .any(|asked| matches!(asked, Asked::Usage(token) if *token == access)),
                "the reading is asked again"
            );
        }
    }

    /// A spend whose answer never came may have spent one, which is what it says.
    #[test]
    fn a_spend_whose_answer_never_came_says_it_may_have_spent_one() {
        let m = codex_machine("banked-offline");
        let access = codex_access("there-refresh");
        m.api
            .spends_reset(&access, Answer::Fail(Trouble::Offline), None);

        let refused = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/there")
            .expect_err("no answer");
        assert_eq!(refused.error.code(), "banked_reset_failed");
        assert_eq!(refused.error.cause(), Some(Cause::Unreachable));
        assert!(
            refused
                .error
                .to_string()
                .contains("may not have been spent"),
            "{}",
            refused.error
        );
    }

    /// Only a Codex account holds banked resets Pitboard can spend, and nothing is asked for
    /// another.
    #[test]
    fn only_a_codex_account_spends_one() {
        let m = machine("banked-claude");
        let refused = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("there")
            .expect_err("a Claude Code account");
        assert_eq!(refused.error.code(), "banked_reset_unsupported");
        assert!(keys(&m.api.asked()).is_empty());
    }

    #[test]
    fn a_request_key_is_a_version_4_uuid_and_new_each_time() {
        let key = request_key();
        let parts: Vec<&str> = key.split('-').collect();
        assert_eq!(
            parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12],
            "{key}"
        );
        assert!(key.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert!(parts[2].starts_with('4'), "{key}");
        assert!(matches!(&parts[3][..1], "8" | "9" | "a" | "b"), "{key}");
        assert_ne!(request_key(), request_key());
    }
}
