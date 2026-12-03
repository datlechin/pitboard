//! Spending one of an account's banked resets ([`crate::banked`]), which refills the limits of
//! its kind now, under the lock every change takes. As each tool's own client does, it lists
//! the banked resets the account holds, then spends one by its id under a key of its own,
//! which the service answers once. Of the kind asked for, Pitboard spends the one that lapses
//! first, so none lapses unspent while another is spent. Whatever comes of it, the account's
//! reading is asked again, so what it holds is what its service says and not a count kept here.

use super::{Result, Settled, identify, renew};
use crate::banked::{self, Grant, ResetKind, Spend};
use crate::error::{Cause, Error};
use crate::park;
use crate::provider::{self, ProviderError, ProviderId};
use crate::state::Key;
use crate::status::{self, Login};
use crate::words;

/// How long ahead of its expiry a parked access token is renewed before it is sent.
const AHEAD_SECONDS: i64 = 60;

/// A banked reset spent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    /// The account, as it is typed.
    pub account: String,
    pub tool: ProviderId,
    pub kind: ResetKind,
    /// The banked resets of its kind it holds now, where a reading taken after it said.
    pub left: Option<u32>,
}

/// Spends a banked reset of `key`'s account: of `kind`, else of the one kind it can spend.
pub(crate) fn spend(settled: Settled, key: &Key, kind: Option<ResetKind>) -> Result<Spent> {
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
    let Some((tool, bank)) = provider::banks(key.provider) else {
        return Err(Error::BankedResetUnsupported {
            tool: key.provider,
            label,
        });
    };
    let service = key.provider.service();
    // The account's own login: its parked one, renewed first where it would lapse, or the one
    // its tool has stored. That one is never renewed here: the tool keeps its refresh token and
    // would be signed out by a renewal it did not make.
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
                        detail: format!(
                            "its parked login needs renewing, and {service} did not renew it now"
                        ),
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

    let grants = bank
        .grants(ctx, &login)
        .map_err(|error| failed(error, true))?;
    let kind = match kind {
        Some(kind) => kind,
        None => only_kind(&grants, key.provider, &label)?,
    };
    let Some(grant) = banked::lapses_first(&grants, kind, ctx.now()) else {
        read_again();
        return Err(none_now(&grants, key.provider, kind, label));
    };
    let request = uuid::Uuid::new_v4().to_string();
    let spent = bank.spend(ctx, permit, &account, &login, &grant.id, &request);
    let reading = read_again();
    match spent {
        Ok(Spend::Reset) => Ok(Spent {
            account: label,
            tool: key.provider,
            kind,
            left: reading
                .and_then(|reading| reading.banked_resets)
                .map(|held| banked::count(&held, kind)),
        }),
        Ok(Spend::AlreadySpent) => Err(Error::BankedResetRefused {
            label,
            cause: None,
            detail: format!("{service} said the one Pitboard picked had been spent already"),
        }),
        Ok(Spend::NothingToReset) => Err(Error::BankedResetNothingToReset { label }),
        Ok(Spend::NoneHeld) => Err(Error::BankedResetNoneHeld {
            label,
            what: words::reset_kind(key.provider, kind).into(),
        }),
        Ok(Spend::Declined(detail)) => Err(Error::BankedResetRefused {
            label,
            cause: None,
            detail,
        }),
        Ok(Spend::Unconfirmed(detail)) => Err(Error::BankedResetUnconfirmed {
            label,
            cause: None,
            detail,
        }),
        Err(error) => {
            let spent_none = spent_none(&error);
            Err(failed(error, spent_none))
        }
    }
}

// The kind to spend where none was named: the one kind of those held that can be spent now.
fn only_kind(grants: &[Grant], tool: ProviderId, label: &str) -> Result<ResetKind> {
    let usable = banked::spendable_kinds(grants);
    match usable[..] {
        [kind] => Ok(kind),
        [] => Err(Error::BankedResetNoneHeld {
            label: label.into(),
            what: words::reset_kind(tool, ResetKind::Full).into(),
        }),
        _ => Err(Error::BankedResetKindNeeded {
            label: label.into(),
            kinds: usable
                .iter()
                .map(|&kind| {
                    format!(
                        "{} (`--kind {}`)",
                        words::reset_kind(tool, kind),
                        kind.code()
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
        }),
    }
}

// Why none of `kind` can be spent: it holds none, or holds some it cannot spend now.
fn none_now(grants: &[Grant], tool: ProviderId, kind: ResetKind, label: String) -> Error {
    let what = words::reset_kind(tool, kind);
    if grants
        .iter()
        .any(|grant| grant.held.kind == kind && grant.held.left > 0)
    {
        Error::BankedResetRefused {
            label,
            cause: None,
            detail: format!(
                "{} says none of its {what}s can be spent now; some are spent only at a limit \
                 they refill",
                tool.service()
            ),
        }
    } else {
        Error::BankedResetNoneHeld {
            label,
            what: what.into(),
        }
    }
}

// Whether the service answered a spend and spent nothing: it refused the login, turned the
// request away, or asked for it later. With no answer, or one Pitboard cannot read, one may
// have been spent.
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
    use crate::banked::Held;
    use crate::service::Pitboard;
    use crate::switch::harness::{NOW, audit_lines, codex_access, codex_machine, machine, window};
    use crate::usage::{Snapshot, Source};

    fn reading(held: Vec<Held>) -> Snapshot {
        Snapshot {
            windows: vec![window("five_hour", 100.0)],
            observed_at: Some(NOW),
            answered_at: Some(NOW),
            lists_every_limit: false,
            source: Source::Live,
            banked_resets: Some(held),
        }
    }

    fn held(kind: ResetKind, left: u32, use_by: Option<i64>, usable: bool) -> Held {
        Held {
            kind,
            left,
            use_by,
            usable,
        }
    }

    fn grant(id: &str, held: Held) -> Grant {
        Grant {
            id: id.into(),
            held,
        }
    }

    fn full(id: &str, use_by: Option<i64>) -> Grant {
        grant(id, held(ResetKind::Full, 1, use_by, true))
    }

    // Each spend asked for: the banked reset it named, and its key.
    fn spends(asked: &[Asked]) -> Vec<(String, String)> {
        asked
            .iter()
            .filter_map(|asked| match asked {
                Asked::SpendReset { grant, key, .. } => Some((grant.clone(), key.clone())),
                _ => None,
            })
            .collect()
    }

    fn read_again(asked: &[Asked], access: &str) -> bool {
        asked
            .iter()
            .any(|asked| matches!(asked, Asked::Usage(token) if token == access))
    }

    /// A parked Codex account lists its banked resets with its own login and spends the one
    /// that lapses first of those that have not lapsed, under a key of its own each time,
    /// then says how many it holds after, as OpenAI then says.
    #[test]
    fn a_parked_account_spends_the_banked_reset_that_lapses_first() {
        let m = codex_machine("banked-parked");
        let access = codex_access("there-refresh");
        m.api
            .using(&access, reading(vec![held(ResetKind::Full, 3, None, true)]))
            .holds_resets(
                &access,
                Answer::Give(vec![
                    full("lasts", None),
                    full("lapsed", Some(NOW - 60)),
                    full("later", Some(NOW + 20 * 86_400)),
                    full("sooner", Some(NOW + 86_400)),
                ]),
            )
            .spends_reset(
                &access,
                Answer::Give(Spend::Reset),
                Some(reading(vec![held(ResetKind::Full, 2, None, true)])),
            );
        let pitboard = Pitboard::new(m.ctx.clone());

        let spent = pitboard
            .spend_banked_reset("codex/there", None)
            .expect("spent")
            .value;
        assert_eq!(
            spent,
            Spent {
                account: "codex/there".into(),
                tool: ProviderId::Codex,
                kind: ResetKind::Full,
                left: Some(2),
            }
        );
        pitboard
            .spend_banked_reset("codex/there", None)
            .expect("spent again");
        let spends = spends(&m.api.asked());
        assert_eq!(spends.len(), 2, "{spends:?}");
        assert!(spends.iter().all(|(grant, _)| grant == "sooner"));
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

    /// The Codex account in use spends one with the login Codex has stored.
    #[test]
    fn the_account_in_use_spends_one_with_the_login_its_tool_has_stored() {
        let m = codex_machine("banked-in-use");
        let access = codex_access("here-refresh");
        m.api
            .using(&access, reading(vec![held(ResetKind::Full, 1, None, true)]))
            .holds_resets(&access, Answer::Give(vec![full("only", None)]))
            .spends_reset(
                &access,
                Answer::Give(Spend::Reset),
                Some(reading(Vec::new())),
            );

        let spent = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/here", None)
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
            .using(&access, reading(vec![held(ResetKind::Full, 1, None, true)]))
            .holds_resets(&access, Answer::Give(Vec::new()));

        let refused = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/there", Some(ResetKind::Full))
            .expect_err("none held");
        assert_eq!(refused.error.code(), "banked_reset_none_held");
        let asked = m.api.asked();
        assert!(spends(&asked).is_empty(), "{asked:?}");
        assert!(read_again(&asked, &access), "the reading is asked again");
    }

    /// What the service says spent nothing is a refusal, in its own code, and the reading is
    /// asked again all the same. One another request spent first is not taken for this one's,
    /// and one the service could not confirm may have been spent.
    #[test]
    fn what_spent_nothing_is_refused_in_its_own_code() {
        for (answer, code) in [
            (Spend::NoneHeld, "banked_reset_none_held"),
            (Spend::NothingToReset, "banked_reset_nothing_to_reset"),
            (Spend::AlreadySpent, "banked_reset_refused"),
            (Spend::Declined("not now".into()), "banked_reset_refused"),
            (
                Spend::Unconfirmed("unsure".into()),
                "banked_reset_unconfirmed",
            ),
        ] {
            let m = codex_machine(code);
            let access = codex_access("there-refresh");
            m.api
                .using(&access, reading(vec![held(ResetKind::Full, 1, None, true)]))
                .holds_resets(&access, Answer::Give(vec![full("only", None)]))
                .spends_reset(&access, Answer::Give(answer), Some(reading(Vec::new())));

            let refused = Pitboard::new(m.ctx.clone())
                .spend_banked_reset("codex/there", None)
                .expect_err("nothing spent");
            assert_eq!(refused.error.code(), code);
            assert_eq!(
                audit_lines(&m, "spend-reset"),
                [("codex/there".to_owned(), code.to_owned())]
            );
            assert!(
                read_again(&m.api.asked(), &access),
                "the reading is asked again"
            );
        }
    }

    /// A spend turned away spent none, and says so. One whose answer never came may have
    /// spent one, says so, and its reading is asked again all the same.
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
                .using(&access, reading(vec![held(ResetKind::Full, 1, None, true)]))
                .holds_resets(&access, Answer::Give(vec![full("only", None)]))
                .spends_reset(&access, Answer::Fail(trouble), None);

            let refused = Pitboard::new(m.ctx.clone())
                .spend_banked_reset("codex/there", None)
                .expect_err("not answered with a spend");
            assert_eq!(refused.error.code(), code);
            assert_eq!(refused.error.cause(), Some(cause));
            assert!(
                read_again(&m.api.asked(), &access),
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
            .using(&access, reading(vec![held(ResetKind::Full, 1, None, true)]))
            .holds_resets(&access, Answer::Fail(Trouble::Offline));

        let refused = Pitboard::new(m.ctx.clone())
            .spend_banked_reset("codex/there", None)
            .expect_err("no list");
        assert_eq!(refused.error.code(), "banked_reset_refused");
        assert!(spends(&m.api.asked()).is_empty());
    }

    /// A Claude Code account holding more than one kind it can spend is asked which, and
    /// spends nothing until it is told; told, it spends the one of that kind that lapses
    /// first, and says how many of it are left.
    #[test]
    fn a_claude_code_account_spends_the_kind_it_is_told() {
        let m = machine("banked-claude-kinds");
        let access = "access-there-refresh";
        let session = |id: &str, use_by| grant(id, held(ResetKind::Session, 1, use_by, true));
        m.api
            .using(
                access,
                reading(vec![held(ResetKind::Session, 2, None, true)]),
            )
            .holds_resets(
                access,
                Answer::Give(vec![
                    session("session-later", Some(NOW + 9 * 86_400)),
                    session("session-sooner", Some(NOW + 86_400)),
                    grant("weekly", held(ResetKind::Weekly, 1, None, true)),
                    grant("full-at-a-limit", held(ResetKind::Full, 1, None, false)),
                ]),
            )
            .spends_reset(
                access,
                Answer::Give(Spend::Reset),
                Some(reading(vec![held(ResetKind::Session, 1, None, true)])),
            );
        let pitboard = Pitboard::new(m.ctx.clone());

        let asked = pitboard
            .spend_banked_reset("there", None)
            .expect_err("two kinds held");
        assert_eq!(asked.error.code(), "banked_reset_kind_needed");
        let said = asked.error.to_string();
        assert!(
            said.contains("--kind 5-hour") && said.contains("--kind weekly"),
            "{said}"
        );
        assert!(
            !said.contains("--kind full"),
            "one it cannot spend now: {said}"
        );
        assert!(spends(&m.api.asked()).is_empty());

        let spent = pitboard
            .spend_banked_reset("there", Some(ResetKind::Session))
            .expect("spent")
            .value;
        assert_eq!(
            spent,
            Spent {
                account: "there".into(),
                tool: ProviderId::Claude,
                kind: ResetKind::Session,
                left: Some(1),
            }
        );
        assert_eq!(
            spends(&m.api.asked())
                .into_iter()
                .map(|(grant, _)| grant)
                .collect::<Vec<_>>(),
            ["session-sooner"]
        );
    }

    /// A kind held only of resets that cannot be spent now asks nothing to be spent, and says
    /// why: none was spent.
    #[test]
    fn a_kind_that_cannot_be_spent_now_asks_nothing() {
        let m = machine("banked-claude-unusable");
        let access = "access-there-refresh";
        m.api
            .using(access, reading(vec![held(ResetKind::Full, 1, None, false)]))
            .holds_resets(
                access,
                Answer::Give(vec![grant(
                    "at-a-limit",
                    held(ResetKind::Full, 1, None, false),
                )]),
            );

        let pitboard = Pitboard::new(m.ctx.clone());
        let refused = pitboard
            .spend_banked_reset("there", Some(ResetKind::Full))
            .expect_err("cannot be spent now");
        assert_eq!(refused.error.code(), "banked_reset_refused");
        let none = pitboard
            .spend_banked_reset("there", None)
            .expect_err("nothing it can spend now");
        assert_eq!(none.error.code(), "banked_reset_none_held");
        assert!(spends(&m.api.asked()).is_empty());
    }

    /// Only a tool Pitboard spends banked resets of spends one: Claude Code's and Codex's.
    #[test]
    fn only_claude_code_and_codex_bank_resets() {
        for tool in ProviderId::ALL {
            assert_eq!(
                provider::banks(*tool).is_some(),
                matches!(tool, ProviderId::Claude | ProviderId::Codex),
                "{tool}"
            );
        }
    }
}
