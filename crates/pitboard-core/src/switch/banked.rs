//! Spending one of a Codex account's banked resets, which resets its limits now, under the lock
//! every change takes. As Codex's own client does (`codex_banked_reset_spend`), it lists the
//! banked resets the account holds, then spends one by its id under a key of its own, which
//! OpenAI answers once. Pitboard picks the one that lapses first, so none it could have spent
//! lapses unspent. Whatever comes of it, the account's reading is asked again, so what it holds
//! is what OpenAI says and not a count kept here.

use super::{Result, Settled, identify, renew};
use crate::error::{Cause, Error};
use crate::park;
use crate::provider::codex::api::{Credit, Spend};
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
    // The account's own login: its parked one, renewed first where it would lapse, or the one
    // Codex has stored. That one is never renewed here: a running Codex keeps its refresh token
    // and would be signed out by a renewal it did not make (`codex_never_follows_a_switch`).
    let (login, which) = match account.parked.clone() {
        Some(mut held) => {
            if held
                .access_expires_at
                .is_some_and(|at| at <= ctx.now() + AHEAD_SECONDS)
            {
                held = renew::renew_one(ctx, permit, &mut state, tool, key, &held)?.ok_or_else(
                    || Error::BankedResetRefused {
                        label: label.clone(),
                        cause: Some(Cause::Unreachable),
                        detail: "its parked login needs renewing, and OpenAI did not renew it now"
                            .into(),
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
    let read_again = || status::ask_one(ctx, permit, tool, &account.id, &login, which);
    let failed = |error: ProviderError, spent_none: bool| {
        let (cause, detail) = (cause_of(&error), error.to_string());
        let label = label.clone();
        if spent_none {
            Error::BankedResetRefused {
                label,
                cause,
                detail,
            }
        } else {
            Error::BankedResetUnconfirmed {
                label,
                cause,
                detail,
            }
        }
    };

    let credits = engine::reset_credits(ctx, &login).map_err(|error| failed(error, true))?;
    let Some(credit) = lapses_first(&credits, ctx.now()) else {
        read_again();
        return Err(Error::BankedResetNoneHeld { label });
    };
    let key = uuid::Uuid::new_v4().to_string();
    let spent = engine::spend_reset(ctx, permit, &login, &credit.id, &key);
    let reading = read_again();
    match spent {
        Ok(Spend::Reset { limits }) => Ok(Spent {
            account: label,
            limits,
            left: reading.and_then(|reading| reading.banked_resets),
        }),
        Ok(Spend::AlreadySpent) => Err(Error::BankedResetRefused {
            label,
            cause: None,
            detail: "OpenAI said the one Pitboard picked had been spent already".into(),
        }),
        Ok(Spend::NothingToReset) => Err(Error::BankedResetNothingToReset { label }),
        Ok(Spend::NoneHeld) => Err(Error::BankedResetNoneHeld { label }),
        Err(error) => {
            let spent_none = spent_none(&error);
            Err(failed(error, spent_none))
        }
    }
}

// The banked reset to spend: of those that have not lapsed by `now`, the one that lapses
// first, and one with no end last.
fn lapses_first(credits: &[Credit], now: i64) -> Option<&Credit> {
    credits
        .iter()
        .filter(|credit| credit.expires_at.is_none_or(|at| at > now))
        .min_by_key(|credit| credit.expires_at.unwrap_or(i64::MAX))
}

// Whether OpenAI answered a spend and spent nothing: it refused the login, turned the request
// away, or asked for it later. With no answer, or one Pitboard cannot read, one may have been
// spent.
fn spent_none(error: &ProviderError) -> bool {
    matches!(
        error,
        ProviderError::Unauthorized
            | ProviderError::RateLimited { .. }
            | ProviderError::Refused { .. }
    )
}

fn cause_of(error: &ProviderError) -> Option<Cause> {
    match error {
        ProviderError::ShapeUnexpected { .. } => None,
        error => Some(Cause::of_provider(error)),
    }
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

    fn credit(id: &str, expires_at: Option<i64>) -> Credit {
        Credit {
            id: id.into(),
            expires_at,
        }
    }

    // Each spend asked for: the banked reset it named, and its key.
    fn spends(asked: &[Asked]) -> Vec<(String, String)> {
        asked
            .iter()
            .filter_map(|asked| match asked {
                Asked::SpendReset { credit, key, .. } => Some((credit.clone(), key.clone())),
                _ => None,
            })
            .collect()
    }

    /// A parked account lists its banked resets with its own login and spends the one that
    /// lapses first of those that have not lapsed already, under a key of its own each time, then says how many it holds after, as
    /// OpenAI then says.
    #[test]
    fn a_parked_account_spends_the_banked_reset_that_lapses_first() {
        let m = codex_machine("banked-parked");
        let access = codex_access("there-refresh");
        m.api
            .using(&access, holding(3))
            .holds_resets(
                &access,
                Answer::Give(vec![
                    credit("lasts", None),
                    credit("lapsed", Some(NOW - 60)),
                    credit("later", Some(NOW + 20 * 86_400)),
                    credit("sooner", Some(NOW + 86_400)),
                ]),
            )
            .spends_reset(
                &access,
                Answer::Give(Spend::Reset { limits: 2 }),
                Some(Snapshot {
                    windows: vec![window("five_hour", 0.0)],
                    ..holding(2)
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
                left: Some(2),
            }
        );
        pitboard
            .spend_banked_reset("codex/there")
            .expect("spent again");
        let spends = spends(&m.api.asked());
        assert_eq!(spends.len(), 2, "{spends:?}");
        assert!(spends.iter().all(|(credit, _)| credit == "sooner"));
        assert_ne!(
            spends[0].1, spends[1].1,
            "each spend is asked under its own key"
        );
        assert!(
            uuid::Uuid::parse_str(&spends[0].1).is_ok_and(|key| key.get_version_num() == 4),
            "{spends:?}"
        );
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
        m.api
            .using(&access, holding(1))
            .holds_resets(&access, Answer::Give(vec![credit("only", None)]))
            .spends_reset(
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

    /// An account whose list holds none spends nothing and asks nothing to be spent, and its
    /// reading is asked again, so the count out of date is not offered again.
    #[test]
    fn an_account_whose_list_holds_none_asks_nothing_to_be_spent() {
        let m = codex_machine("banked-none-listed");
        let access = codex_access("there-refresh");
        m.api
            .using(&access, holding(1))
            .holds_resets(&access, Answer::Give(Vec::new()));

        let refused = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/there")
            .expect_err("none held");
        assert_eq!(refused.error.code(), "banked_reset_none_held");
        let asked = m.api.asked();
        assert!(spends(&asked).is_empty(), "{asked:?}");
        assert!(
            asked
                .iter()
                .any(|asked| matches!(asked, Asked::Usage(token) if *token == access)),
            "the reading is asked again"
        );
    }

    /// What OpenAI says spent nothing is a refusal, in its own code, and the reading is asked
    /// again all the same. One another request spent first is not taken for this one's.
    #[test]
    fn what_spent_nothing_is_refused_in_its_own_code() {
        for (answer, code) in [
            (Spend::NoneHeld, "banked_reset_none_held"),
            (Spend::NothingToReset, "banked_reset_nothing_to_reset"),
            (Spend::AlreadySpent, "banked_reset_refused"),
        ] {
            let m = codex_machine(code);
            let access = codex_access("there-refresh");
            m.api
                .using(&access, holding(1))
                .holds_resets(&access, Answer::Give(vec![credit("only", None)]))
                .spends_reset(&access, Answer::Give(answer), Some(holding(0)));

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

    /// A spend OpenAI turned away spent none, and says so. One whose answer never came may
    /// have spent one, says so, and its reading is asked again all the same, so `status` shows
    /// what it holds.
    #[test]
    fn a_spend_turned_away_spent_none_and_one_unanswered_may_have() {
        for (trouble, code, cause) in [
            (
                Trouble::RateLimited,
                "banked_reset_refused",
                Cause::RateLimited,
            ),
            (
                Trouble::Offline,
                "banked_reset_unconfirmed",
                Cause::Unreachable,
            ),
        ] {
            let m = codex_machine(code);
            let access = codex_access("there-refresh");
            m.api
                .using(&access, holding(1))
                .holds_resets(&access, Answer::Give(vec![credit("only", None)]))
                .spends_reset(&access, Answer::Fail(trouble), None);

            let refused = Pitboard::new(m.ctx.clone())
                .spend_banked_reset("codex/there")
                .expect_err("not answered with a spend");
            assert_eq!(refused.error.code(), code);
            assert_eq!(refused.error.cause(), Some(cause));
            let said = refused.error.to_string();
            match code {
                "banked_reset_refused" => assert!(said.contains("was spent"), "{said}"),
                _ => assert!(said.contains("may have been spent"), "{said}"),
            }
            assert!(
                m.api
                    .asked()
                    .iter()
                    .filter(|asked| matches!(asked, Asked::Usage(token) if *token == access))
                    .count()
                    >= 1,
                "the reading is asked again"
            );
        }
    }

    /// A list that cannot be had spends nothing, and says none was spent.
    #[test]
    fn a_list_that_cannot_be_had_spends_nothing() {
        let m = codex_machine("banked-unlisted");
        let access = codex_access("there-refresh");
        m.api
            .using(&access, holding(1))
            .holds_resets(&access, Answer::Fail(Trouble::Offline));

        let refused = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/there")
            .expect_err("no list");
        assert_eq!(refused.error.code(), "banked_reset_refused");
        assert!(spends(&m.api.asked()).is_empty());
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
        assert!(spends(&m.api.asked()).is_empty());
    }
}
