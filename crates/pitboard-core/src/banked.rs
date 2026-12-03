//! Banked resets, held by kind as their service last said: OpenAI's for Codex
//! (`codex_usage_endpoint`, `codex_banked_reset_spend`), each a full reset, and Anthropic's
//! grants for Claude Code (`banked_resets`).

use crate::usage::LimitKind;

/// Which limits a banked reset refills, named everywhere as `--kind` takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetKind {
    #[serde(rename = "5-hour")]
    Session,
    Weekly,
    Full,
    Fable,
}

impl ResetKind {
    pub const ALL: [ResetKind; 4] = [
        ResetKind::Session,
        ResetKind::Weekly,
        ResetKind::Full,
        ResetKind::Fable,
    ];

    pub fn code(self) -> &'static str {
        match self {
            ResetKind::Session => "5-hour",
            ResetKind::Weekly => "weekly",
            ResetKind::Full => "full",
            ResetKind::Fable => "fable",
        }
    }

    pub fn parse(code: &str) -> Option<ResetKind> {
        ResetKind::ALL.into_iter().find(|kind| kind.code() == code)
    }

    pub fn refills(self, limit: &LimitKind) -> bool {
        match self {
            ResetKind::Weekly => *limit != LimitKind::Session,
            ResetKind::Full => true,
            // A Fable reset also gives back to the weekly limit what Fable used of it, which
            // refills that limit only in part (`banked_resets`).
            ResetKind::Session | ResetKind::Fable => *limit == LimitKind::Session,
        }
    }
}

/// Banked resets of one kind an account holds.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Held {
    pub kind: ResetKind,
    pub left: u32,
    /// When the first of them lapses, in epoch seconds.
    pub use_by: Option<i64>,
    /// Whether one can be spent now, where some are spent only at a limit.
    pub usable: bool,
}

impl Held {
    fn spendable(&self) -> bool {
        self.usable && self.left > 0
    }
}

pub fn total(held: &[Held]) -> u32 {
    held.iter().map(|held| held.left).sum()
}

/// How many of `kind` these are.
pub fn count(held: &[Held], kind: ResetKind) -> u32 {
    of_kind(held, kind).map(|held| held.left).sum()
}

/// One [`Held`] to each kind held, in [`ResetKind::ALL`]'s order.
pub fn by_kind(held: &[Held]) -> Vec<Held> {
    ResetKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let left = count(held, kind);
            (left > 0).then(|| Held {
                kind,
                left,
                use_by: of_kind(held, kind).filter_map(|held| held.use_by).min(),
                usable: of_kind(held, kind).any(|held| held.usable),
            })
        })
        .collect()
}

/// The kinds of which one can be spent now, in [`ResetKind::ALL`]'s order.
pub(crate) fn spendable_kinds(grants: &[Grant]) -> Vec<ResetKind> {
    ResetKind::ALL
        .into_iter()
        .filter(|&kind| {
            grants
                .iter()
                .any(|grant| grant.held.kind == kind && grant.held.spendable())
        })
        .collect()
}

fn of_kind(held: &[Held], kind: ResetKind) -> impl Iterator<Item = &Held> {
    held.iter().filter(move |held| held.kind == kind)
}

/// One banked reset, or several under one id, as a spend names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Grant {
    pub(crate) id: String,
    pub(crate) held: Held,
}

/// What spending a banked reset came to, as its service said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Spend {
    /// It was spent, and refilled the limits of its kind.
    Reset,
    /// It had been spent already by another request than this one, so this one spent none.
    AlreadySpent,
    /// None of the limits it refills had anything to reset, so it was not spent.
    NothingToReset,
    /// The account no longer holds it.
    NoneHeld,
    /// The service took none now, and says so: why, in Pitboard's words.
    Declined(String),
    /// The service could not say whether it was spent: why, in Pitboard's words.
    Unconfirmed(String),
}

/// Of the grants of `kind` that can be spent at `now`, the one that lapses first.
pub(crate) fn lapses_first(grants: &[Grant], kind: ResetKind, now: i64) -> Option<&Grant> {
    grants
        .iter()
        .filter(|grant| {
            grant.held.kind == kind
                && grant.held.spendable()
                && grant.held.use_by.is_none_or(|at| at > now)
        })
        .min_by_key(|grant| grant.held.use_by.unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Several grants of one kind are said as one: their counts together, the first to
    /// lapse, and usable where any is. A kind held none of is not said.
    #[test]
    fn what_an_account_holds_is_said_by_kind() {
        let held = [
            held(ResetKind::Weekly, 1, Some(300), false),
            held(ResetKind::Session, 1, Some(200), false),
            held(ResetKind::Session, 2, Some(100), true),
            held(ResetKind::Full, 0, Some(50), true),
        ];
        assert_eq!(
            by_kind(&held),
            [
                self::held(ResetKind::Session, 3, Some(100), true),
                self::held(ResetKind::Weekly, 1, Some(300), false),
            ]
        );
        assert_eq!(total(&held), 4);
    }

    /// Of a kind, the one spent is one that can be spent now and lapses first; one lapsed,
    /// paused or empty is not.
    #[test]
    fn the_one_spent_lapses_first_of_those_that_can_be_spent() {
        let grants = [
            grant("never", held(ResetKind::Session, 1, None, true)),
            grant("lapsed", held(ResetKind::Session, 1, Some(90), true)),
            grant("unusable", held(ResetKind::Session, 1, Some(110), false)),
            grant("empty", held(ResetKind::Session, 0, Some(110), true)),
            grant("later", held(ResetKind::Session, 1, Some(300), true)),
            grant("sooner", held(ResetKind::Session, 1, Some(200), true)),
            grant("weekly", held(ResetKind::Weekly, 1, Some(120), true)),
        ];
        let id = |kind| lapses_first(&grants, kind, 100).map(|grant| grant.id.as_str());
        assert_eq!(id(ResetKind::Session), Some("sooner"));
        assert_eq!(id(ResetKind::Weekly), Some("weekly"));
        assert_eq!(id(ResetKind::Full), None);
    }

    /// A kind is named in JSON as `--kind` takes it.
    #[test]
    fn a_kind_is_named_as_it_is_typed() {
        for kind in ResetKind::ALL {
            assert_eq!(ResetKind::parse(kind.code()), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.code());
            assert_eq!(
                serde_json::from_value::<ResetKind>(kind.code().into()).unwrap(),
                kind
            );
        }
    }

    /// A kind refills the limits Claude Code says it does: a 5-hour reset the five-hour limit,
    /// a weekly reset the weekly ones, and a full reset every one.
    #[test]
    fn a_kind_refills_its_limits() {
        let weekly = LimitKind::WeeklyAll;
        assert!(ResetKind::Session.refills(&LimitKind::Session));
        assert!(!ResetKind::Session.refills(&weekly));
        assert!(ResetKind::Weekly.refills(&weekly));
        assert!(!ResetKind::Weekly.refills(&LimitKind::Session));
        assert!(ResetKind::Full.refills(&LimitKind::Session) && ResetKind::Full.refills(&weekly));
        assert!(
            ResetKind::Fable.refills(&LimitKind::Session) && !ResetKind::Fable.refills(&weekly)
        );
    }
}
