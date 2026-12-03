//! Switching Claude Code by itself, before the account in use runs out.
//!
//! An agent working through a task stops when its account reaches a limit, while another of
//! the same person's accounts may sit there with room. So, where somebody asks for it,
//! Pitboard switches Claude Code to another of their accounts once any limit of the one in
//! use reaches its chosen share, 95% unless they chose otherwise. Five-hour and weekly
//! shares can differ, and the weekly trigger can be off. Before the limit and not
//! at it: a session already running follows a switch within about half a minute
//! ([`crate::switch::ADOPTION_CEILING_SECONDS`]), and one that has reached its limit has
//! already stopped. While a file sits behind the keychain, a running session follows only
//! at its login's next renewal, and a switch is still made, for every session started after
//! it and for each running one then; the switch says so.
//!
//! Asked for, and never by default: the menu bar app's setting, or `pitboard watch` running
//! in a terminal. This is the one part of Pitboard that picks an account without anybody
//! choosing it, so it is something a person turns on knowing what it is.
//!
//! Claude Code only. A running `codex` never follows a switch, so switching it would leave
//! the agent it was meant to keep going on the account that ran out.
//!
//! It decides from what Pitboard already knows, the readings every front end and every
//! status line record, and asks nobody about usage to decide. It judges only a reading
//! Anthropic gave. The account it watches is the one whose login Claude Code has stored, as
//! Anthropic last said. Where the files leave that in doubt, it is asked under the lock, as a
//! switch asks it, before anything is decided; where it cannot be told, nothing is decided
//! until it can. Every limit at the share is judged, and each reason it does not switch away
//! from one is said and recorded once for that limit and its reset. What it never does:
//!
//! - switch to an account at any enabled share, or with any limit used up;
//! - switch back by itself. The next time the account in use reaches the share, the best
//!   account there is is chosen again, which may be the one it left;
//! - switch away from one limit of an account twice before that limit resets, where a person
//!   put it back in use. They meant to. An account Pitboard put back is left again;
//! - move before the share away from an account a person put in use;
//! - switch away from an account within `SETTLING_SECONDS` of its being put in use, by
//!   anyone. An account Pitboard put in use is left as soon as Anthropic has answered about it
//!   since;
//! - try more than `ATTEMPTS` times for one limit before it resets, counting only the
//!   attempts that failed for a reason trying again will not mend. One that might, such as
//!   Anthropic out of reach, is tried again later each time, up to
//!   `cadence::RETRY_MOST_SECONDS`.

use crate::context::Context;
use crate::duty::cadence::retry_after;
use crate::duty::ledger::{self, Tries};
use crate::permit::Permit;
use crate::provider::Owner;
use crate::provider::ProviderId;
use crate::state::{Account, Key, State};
use crate::status::Row;
use crate::switch::Holder;
use crate::usage::budget;
use crate::usage::{self, Order, Snapshot, Week, Window, same_reset};
use crate::{home, in_use};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The share of a limit at which Pitboard switches, as a whole percentage.
///
/// Never 100: an account at its limit has already stopped whatever was working in it, and
/// the app already says so then. Never below 50, where half of every account would be left
/// unused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Threshold(u8);

impl Threshold {
    pub const LOWEST: u8 = 50;
    pub const HIGHEST: u8 = 99;
    pub const DEFAULT: Threshold = Threshold(95);

    /// `None` outside [`Threshold::LOWEST`] to [`Threshold::HIGHEST`].
    pub fn new(percent: u8) -> Option<Threshold> {
        (Threshold::LOWEST..=Threshold::HIGHEST)
            .contains(&percent)
            .then_some(Threshold(percent))
    }

    /// The nearest share there can be, for one kept by an earlier or a later version.
    pub fn clamped(percent: i64) -> Threshold {
        let lowest = i64::from(Threshold::LOWEST);
        let highest = i64::from(Threshold::HIGHEST);
        Threshold(u8::try_from(percent.clamp(lowest, highest)).unwrap_or(Threshold::DEFAULT.0))
    }

    pub const fn percent(self) -> u8 {
        self.0
    }
}

impl Default for Threshold {
    fn default() -> Threshold {
        Threshold::DEFAULT
    }
}

/// How Pitboard switches by itself: at what share, and to which account first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// The share for five-hour and unclassified limits.
    pub threshold: Threshold,
    /// No weekly trigger when absent; exhausted weekly limits still exclude a destination.
    pub weekly: Option<Threshold>,
    pub order: Order,
}

impl Default for Policy {
    fn default() -> Self {
        Threshold::DEFAULT.into()
    }
}

impl From<Threshold> for Policy {
    fn from(threshold: Threshold) -> Self {
        Self {
            threshold,
            weekly: Some(threshold),
            order: Order::default(),
        }
    }
}

impl Policy {
    pub fn shares(self) -> usage::Shares {
        usage::Shares {
            at: self.threshold.percent(),
            weekly: self.weekly.map(Threshold::percent),
        }
    }
}

/// Why Pitboard switches by itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// This limit of the account in use reached the share, as last read, of the window the
    /// record of what was tried keeps it under.
    Limit(Window),
    /// Under [`Order::ResetsSoonest`], before any limit of the account in use reached the share,
    /// the account switched to comes first by when what it has left is lost: `to` is its week,
    /// and `from` the week of the account it left.
    ResetsFirst { to: Week, from: Week },
}

impl Why {
    /// The limit that reached the share, where one did.
    pub fn limit(&self) -> Option<&Window> {
        match self {
            Why::Limit(limit) => Some(limit),
            Why::ResetsFirst { .. } => None,
        }
    }
}

/// How long an account put in use is left alone, by anyone's switch: as long as the app
/// waits between reads of every account, so the account switched to has been asked about
/// once before anything could switch away from it again. A switch that turned out to land
/// on an account fuller than its last reading said is then corrected, and two switches are
/// never made from one look at the numbers.
pub(crate) const SETTLING_SECONDS: i64 = 300;

/// What Pitboard switches by itself, as it decided from what it knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    /// The account in use, and its id, under which what was tried for its limits is kept.
    pub(crate) from: Key,
    pub(crate) from_id: String,
    /// The account to switch to, and its id.
    pub(crate) to: Key,
    pub(crate) to_id: String,
    pub(crate) why: Why,
}

/// A limit of the account in use at the share that Pitboard does not switch away from, and
/// why.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hold {
    /// The account in use, and its id, under which what was said of its limits is kept.
    pub(crate) from: Key,
    pub(crate) from_id: String,
    /// The limit, as last read, of the window the ledger keeps it under.
    pub(crate) limit: Window,
    pub(crate) why: Skip,
}

impl Hold {
    /// As a front end is told it.
    pub(crate) fn skipped(self, state: &State) -> Auto {
        Auto::Skipped {
            from: state.typed(&self.from),
            limit: self.limit,
            why: self.why,
        }
    }
}

/// What Pitboard would do about the Claude Code account in use, from what it knows now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Decision {
    /// No limit has reached the share. `nearest` is the fullest of those still running, in
    /// the reading taken at `as_of`.
    Below {
        nearest: Option<Window>,
        as_of: Option<i64>,
    },
    /// Anthropic gave no reading of the account in use, so nothing says what it has used.
    NoReading,
    /// An attempt at switching away from a limit at the share came to nothing a moment ago,
    /// and the next, at `limit`, is not made before `until`.
    Waiting {
        limit: Window,
        until: i64,
    },
    Hold(Hold),
    Switch(Plan),
}

/// What switching by itself came to, for a front end to say.
#[derive(Debug)]
pub enum Auto {
    /// Nothing to do: no limit of `account`, the account in use as it is typed, has reached
    /// the share. `nearest` is its fullest limit still running, in the reading taken at
    /// `as_of`. Where Anthropic is not asked about it again before a time, `held_until` is
    /// that time, in epoch seconds, and the reading is no newer until then.
    Watching {
        account: String,
        nearest: Option<Window>,
        as_of: Option<i64>,
        held_until: Option<i64>,
    },
    /// `limit` of `from` reached the share, and the next attempt at switching away from it is
    /// not made before `until`, in epoch seconds: one at a limit of `from` came to nothing a
    /// moment ago.
    Waiting {
        from: String,
        limit: Window,
        until: i64,
    },
    /// Claude Code switched from `from` to `to`, as each is typed, for `why`.
    Switched {
        from: String,
        to: String,
        why: Why,
        adoption: crate::provider::Adoption,
    },
    /// `limit` of `from` reached the share, and Pitboard will not switch, for `why`.
    Skipped {
        from: String,
        limit: Window,
        why: Skip,
    },
    /// Pitboard cannot judge whether to switch, whatever the numbers say, for `why`.
    NotWatching { why: Blind },
}

impl Auto {
    /// What tells this apart from another, for every front end that says each once: a reason
    /// not to switch away from a limit by [`Skip::told_apart`], a reason nothing can be judged
    /// by [`Blind::told_apart`]. A wait is told apart by the account and when it ends, which
    /// each failed attempt moves, and not by the limit it names: the wait is the moment's, and
    /// that limit may be one nothing was recorded for, whose reset each answer can give a
    /// second apart. Nothing tells a switch apart, nor watching, whose numbers move with every
    /// reading: a front end paces those as it will.
    pub fn told_apart(&self) -> Option<String> {
        match self {
            Auto::Watching { .. } | Auto::Switched { .. } => None,
            Auto::Waiting {
                from,
                limit: _,
                until,
            } => Some(format!("waiting/{from}/{until}")),
            Auto::Skipped { from, limit, why } => Some(why.told_apart(from, limit)),
            Auto::NotWatching { why } => Some(why.told_apart()),
        }
    }
}

/// Why Pitboard does not switch away from a limit at the share.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Skip {
    /// No other account has room below the share in every limit it has. `unread` are those
    /// it could switch to that Anthropic gave no reading of, as each is typed.
    NoRoom { unread: Vec<String> },
    /// Pitboard switched away from this limit once already before it resets, and the account
    /// was put back in use since.
    AlreadyLeft,
    /// `ATTEMPTS` attempts at switching away from this limit came to nothing for a reason
    /// trying again will not mend, and none is made again before it resets.
    GaveUp,
    /// The account was put in use less than `SETTLING_SECONDS` ago, and is not switched
    /// away from before `until`, in epoch seconds.
    Settling { until: i64 },
    /// Claude Code authenticates some other way, set by these, so a switch would change
    /// nothing its sessions use.
    Overridden(Vec<String>),
}

impl Skip {
    /// A stable code, for `--json` and for telling one apart from another.
    pub fn code(&self) -> &'static str {
        match self {
            Skip::NoRoom { .. } => "no_room",
            Skip::AlreadyLeft => "already_switched",
            Skip::GaveUp => "attempts_spent",
            Skip::Settling { .. } => "settling",
            Skip::Overridden(_) => "auth_overridden",
        }
    }

    /// What tells this reason not to switch away from `limit` of `from`, as `from` is typed,
    /// apart from another: the account, the limit, the reset the ledger recorded it under and
    /// its code, as the ledger records it once. Not what else it names, such as when settling
    /// ends.
    pub fn told_apart(&self, from: &str, limit: &Window) -> String {
        format!(
            "skipped/{from}/{}/{}/{}/{}",
            limit.kind,
            limit.scope.as_deref().unwrap_or_default(),
            limit.resets_at.unwrap_or_default(),
            self.code()
        )
    }
}

/// Why Pitboard cannot judge whether to switch Claude Code at all.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Blind {
    /// A switch was interrupted, and the change that finishes it is somebody's to make.
    SwitchInterrupted,
    /// Claude Code keeps its login under another name, which Pitboard does not act on.
    CustomOauth,
    /// Claude Code has no login stored.
    NothingSignedIn,
    /// The login Claude Code has stored is of an account nobody enrolled, which has `email`.
    NotEnrolled { email: String },
    /// Whose login Claude Code has stored could not be told, for `detail`, and is not asked
    /// again before `until`, in epoch seconds.
    Unidentified { detail: String, until: i64 },
    /// Anthropic gave no reading of `account`, the account in use as it is typed: none was
    /// taken yet, or the one Pitboard holds was written by an older Pitboard.
    NoReading { account: String },
}

impl Blind {
    /// A stable code, for `--json` and for telling one apart from another.
    pub fn code(&self) -> &'static str {
        match self {
            Blind::SwitchInterrupted => "switch_interrupted",
            Blind::CustomOauth => "custom_oauth_endpoint",
            Blind::NothingSignedIn => "nothing_signed_in",
            Blind::NotEnrolled { .. } => "not_enrolled",
            Blind::Unidentified { .. } => "not_identified",
            Blind::NoReading { .. } => "no_reading",
        }
    }

    /// What tells this reason apart from another: its code, and the email, the cause or the
    /// account it names. Not when it asks again, so a cause that stands is said once however
    /// often it is asked about.
    pub fn told_apart(&self) -> String {
        let named = match self {
            Blind::SwitchInterrupted | Blind::CustomOauth | Blind::NothingSignedIn => None,
            Blind::NotEnrolled { email } => Some(email),
            Blind::Unidentified { detail, until: _ } => Some(detail),
            Blind::NoReading { account } => Some(account),
        };
        match named {
            Some(named) => format!("not-watching/{}/{named}", self.code()),
            None => format!("not-watching/{}", self.code()),
        }
    }
}

/// What a look at the files alone came to: `Act` where a switch may be due, or whose login
/// Claude Code has stored is in doubt, which only a decision under the lock can say
/// ([`crate::service::Pitboard::auto_switch`]).
pub type Look = crate::duty::Look<Auto>;

/// The fuller of two limits first, then the one resetting sooner.
fn fuller(a: &Window, b: &Window, now: i64) -> Ordering {
    b.used(now)
        .total_cmp(&a.used(now))
        .then_with(|| sooner(a.resets_at, b.resets_at))
}

/// A known reset before an unknown one.
fn sooner(a: Option<i64>, b: Option<i64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// A reading Anthropic gave.
fn answered(row: &Row) -> Option<&Snapshot> {
    row.usage.as_ref().filter(|reading| reading.answered())
}

/// What Pitboard would do about `current`, the Claude Code account in use, from `rows`, as
/// `state` and `ledger` stand at `now`, under `policy`.
///
/// Every limit at its share is judged, the fullest first. One already switched away
/// from, or tried for as often as it is tried, leaves the next to be judged on its own: where
/// none is left, it is said why of the furthest at once, since nothing will be tried. Only one
/// left to try is held back, by the account settling or by a failed attempt's wait, and either
/// is said of it. That wait is of the last attempt at any limit, since what failed was the
/// moment and not the limit.
///
/// A limit is given with the reset the ledger keeps its window under, where it keeps one:
/// answers can give one window's reset a second apart, and the front ends tell one window
/// from the next by it, so they say once what was recorded once.
///
/// Where no limit is at the share, [`Order::ResetsSoonest`] moves to an account that comes
/// first by its week, as [`early`] says.
pub(crate) fn decide(
    state: &State,
    current: &Key,
    rows: &[Row],
    ledger: &Ledger,
    policy: Policy,
    now: i64,
) -> Decision {
    let Some((row, reading)) = rows
        .iter()
        .find(|row| row.key().as_ref() == Some(current))
        .and_then(|row| Some((row, answered(row)?)))
    else {
        return Decision::NoReading;
    };
    let shares = policy.shares();
    let mut reached: Vec<&Window> = reading
        .windows
        .iter()
        .filter(|window| shares.reached(window, now))
        .collect();
    reached.sort_by(|a, b| fuller(a, b, now));
    let Some(&furthest) = reached.first() else {
        return early(state, row, rows, ledger, policy, now).map_or_else(
            || Decision::Below {
                nearest: nearest(reading, now),
                as_of: reading.observed_at,
            },
            Decision::Switch,
        );
    };
    let tried = |limit: &Window| ledger.tried(&row.id, limit);
    let as_kept =
        |limit: &Window| tried(limit).map_or_else(|| limit.clone(), |tried| tried.window(limit));
    let hold = |limit: &Window, why| {
        Decision::Hold(Hold {
            from: current.clone(),
            from_id: row.id.clone(),
            limit: as_kept(limit),
            why,
        })
    };
    let open = reached
        .iter()
        .copied()
        .find(|&limit| tried(limit).is_none_or(Tried::open));
    let Some(limit) = open else {
        let left = tried(furthest).is_some_and(|tried| tried.switched);
        return hold(
            furthest,
            if left {
                Skip::AlreadyLeft
            } else {
                Skip::GaveUp
            },
        );
    };
    let put_in_use = put_in_use(state, current);
    let landed = ledger.brought(&row.id, put_in_use)
        && reading
            .answered_at
            .zip(put_in_use)
            .is_some_and(|(read, put)| read > put);
    if !landed && let Some(until) = settling(state, current, now) {
        return hold(limit, Skip::Settling { until });
    }
    let waiting = reached
        .iter()
        .filter_map(|&window| tried(window).filter(|tried| !tried.switched))
        .map(|tried| tried.tries.waits_until())
        .max()
        .filter(|&until| now < until);
    if let Some(until) = waiting {
        return Decision::Waiting {
            limit: as_kept(limit),
            until,
        };
    }
    let passed_over: Vec<&str> = reading
        .windows
        .iter()
        .filter_map(tried)
        .flat_map(|tried| tried.passed_over.iter().map(String::as_str))
        .collect();
    let candidates =
        || goes(rows, current, now).filter(|row| !passed_over.contains(&row.id.as_str()));
    let best = usage::preferred(
        policy.order,
        candidates().filter_map(|row| {
            let theirs = answered(row)?;
            let room = usage::room(theirs, &reading.windows, limit, shares, now)?;
            Some((row, room))
        }),
    );
    match best.and_then(|(to, _)| Some((to, to.key()?))) {
        Some((to_row, to)) => Decision::Switch(Plan {
            from: current.clone(),
            from_id: row.id.clone(),
            to,
            to_id: to_row.id.clone(),
            why: Why::Limit(as_kept(limit)),
        }),
        None => hold(
            limit,
            Skip::NoRoom {
                unread: candidates()
                    .filter(|row| answered(row).is_none())
                    .filter_map(Row::key)
                    .map(|key| state.typed(&key))
                    .collect(),
            },
        ),
    }
}

// Held back without a word, since nothing ran out: the account in use goes on being watched.
fn early(
    state: &State,
    row: &Row,
    rows: &[Row],
    ledger: &Ledger,
    policy: Policy,
    now: i64,
) -> Option<Plan> {
    let current = row.key()?;
    let reading = answered(row)?;
    if policy.order != Order::ResetsSoonest
        || !ledger.brought(&row.id, put_in_use(state, &current))
        || settling(state, &current, now).is_some()
        || ledger.early_waits(now)
    {
        return None;
    }
    let shares = policy.shares();
    let (to_row, room) = usage::preferred(
        Order::ResetsSoonest,
        goes(rows, &current, now).filter_map(|row| {
            let room = usage::resets_first(answered(row)?, reading, shares, now)?;
            ledger.open_early(&row.id, room.week).then_some((row, room))
        }),
    )?;
    Some(Plan {
        to: to_row.key()?,
        to_id: to_row.id.clone(),
        from: current,
        from_id: row.id.clone(),
        why: Why::ResetsFirst {
            to: room.week,
            from: Week::of(reading, now),
        },
    })
}

/// The other Claude Code accounts that can be switched to at `now`.
fn goes<'a>(rows: &'a [Row], current: &'a Key, now: i64) -> impl Iterator<Item = &'a Row> {
    rows.iter().filter(move |row| {
        row.provider == ProviderId::Claude
            && row.key().is_some_and(|key| key != *current)
            && row.switchable(now)
    })
}

fn put_in_use(state: &State, current: &Key) -> Option<i64> {
    state.get(current).and_then(|account| account.last_used_at)
}

fn settling(state: &State, current: &Key, now: i64) -> Option<i64> {
    put_in_use(state, current)
        .filter(|at| (0..SETTLING_SECONDS).contains(&(now - at)))
        .map(|at| at + SETTLING_SECONDS)
}

/// The fullest of `reading`'s limits still running.
fn nearest(reading: &Snapshot, now: i64) -> Option<Window> {
    reading
        .windows
        .iter()
        .filter(|window| window.resets_at.is_none_or(|at| at > now))
        .min_by(|a, b| fuller(a, b, now))
        .cloned()
}

/// What Pitboard has tried and said for each limit of each account that reached the share,
/// kept as [`crate::duty::ledger`] keeps what every duty tried, with the last time whose login
/// Claude Code has stored could not be told. Nothing here is secret: account ids, names of
/// limits, times, counts, codes and why a login could not be told whose it is.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Ledger {
    limits: BTreeMap<String, Tried>,
    // By the account moved to, each kept to that account's week, or 0 for one without a week.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    early: BTreeMap<String, Tried>,
    #[serde(skip_serializing_if = "Option::is_none")]
    asked: Option<Asked>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arrived: Option<Arrived>,
}

// The account the automatic switch last put in use, and when that switch was done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Arrived {
    id: String,
    at: i64,
}

/// Whose login Claude Code has stored, asked under the lock and not told, since it was last
/// told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Asked {
    /// When it was last asked, in epoch seconds.
    at: i64,
    /// Times in a row it was not told, which each make the wait before the next longer.
    failures: u32,
    /// Why it was not told the last time, in a few words.
    detail: String,
}

/// One limit of one account, in the window that reset at `resets_at`: the switches away from
/// it begun in this window, and the reasons Pitboard did not switch away from it that were
/// said and recorded, by [`Skip::code`].
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Tried {
    /// When the limit resets, in epoch seconds, or 0 where that is not known.
    resets_at: i64,
    #[serde(flatten)]
    tries: Tries,
    /// Whether one of them switched.
    #[serde(default)]
    switched: bool,
    /// Accounts, by id, a switch to was refused for a reason of their own, such as a parked
    /// login that no longer works, so the next attempt goes elsewhere.
    #[serde(default)]
    passed_over: Vec<String>,
}

impl Tried {
    /// Whether it is still kept at `now`: while a reading of its window may still run, since a
    /// later answer can give that window's reset up to a minute after the one it was kept
    /// under; or, where no reset is known, for a week after anything was last kept of it.
    fn kept(&self, now: i64) -> bool {
        usage::may_still_run(self.resets_at, now)
            || (self.resets_at == 0 && now - self.tries.last() < 7 * 86_400)
    }

    // Neither switched yet nor tried as often as it is tried.
    fn open(&self) -> bool {
        !self.switched && !self.tries.spent()
    }

    // Begun afresh where what is kept is of an earlier window.
    fn of(kept: &mut BTreeMap<String, Tried>, key: String, resets_at: Option<i64>) -> &mut Tried {
        let resets_at = resets_at.unwrap_or(0);
        let tried = kept.entry(key).or_default();
        if !same_reset(tried.resets_at, resets_at) {
            *tried = Tried {
                resets_at,
                ..Tried::default()
            };
        }
        tried
    }

    /// `limit` with the reset this window of it was first kept under.
    fn window(&self, limit: &Window) -> Window {
        Window {
            resets_at: limit.resets_at.map(|_| self.resets_at),
            ..limit.clone()
        }
    }
}

fn path(ctx: &Context) -> PathBuf {
    home::dir(ctx).join("autoswitch.json")
}

fn entry(id: &str, limit: &Window) -> String {
    [
        id,
        limit.kind.as_str(),
        limit.scope.as_deref().unwrap_or_default(),
    ]
    .join("/")
}

impl Ledger {
    /// What is kept, without the windows that have reset since it was written, as the next
    /// write would leave them out.
    pub(crate) fn load(ctx: &Context) -> Ledger {
        let mut ledger: Ledger = ledger::load(&path(ctx));
        ledger.drop_reset(ctx.now());
        ledger
    }

    /// Kept whole, without the windows that have reset.
    pub(crate) fn save(&mut self, ctx: &Context, permit: Permit) -> crate::error::Result<()> {
        self.drop_reset(ctx.now());
        ledger::save(permit, &path(ctx), self)
    }

    fn drop_reset(&mut self, now: i64) {
        self.limits.retain(|_, tried| tried.kept(now));
        self.early.retain(|_, tried| tried.kept(now));
    }

    /// What was tried for this window of `limit`, where anything was.
    fn tried(&self, id: &str, limit: &Window) -> Option<&Tried> {
        self.limits
            .get(&entry(id, limit))
            .filter(|tried| same_reset(tried.resets_at, limit.resets_at.unwrap_or(0)))
    }

    /// What is kept of this window of `limit`, begun afresh where what is kept is of an
    /// earlier one.
    fn trying(&mut self, id: &str, limit: &Window) -> &mut Tried {
        Tried::of(&mut self.limits, entry(id, limit), limit.resets_at)
    }

    fn trying_for(&mut self, plan: &Plan) -> &mut Tried {
        match &plan.why {
            Why::Limit(limit) => self.trying(&plan.from_id, limit),
            Why::ResetsFirst { to, .. } => {
                Tried::of(&mut self.early, plan.to_id.clone(), to.resets_at())
            }
        }
    }

    // An entry of an earlier week of the account is no longer its own.
    pub(crate) fn open_early(&self, id: &str, week: Week) -> bool {
        self.early
            .get(id)
            .filter(|tried| same_reset(tried.resets_at, week.resets_at().unwrap_or(0)))
            .is_none_or(Tried::open)
    }

    pub(crate) fn early_waits(&self, now: i64) -> bool {
        self.early
            .values()
            .filter(|tried| tried.open())
            .any(|tried| now < tried.tries.waits_until())
    }

    // Whether that changed what is kept.
    pub(crate) fn met_a_limit(&mut self, id: &str) -> bool {
        self.early.remove(id).is_some()
    }

    /// A switch for `plan` begins at `now`.
    pub(crate) fn attempt(&mut self, plan: &Plan, now: i64) {
        self.trying_for(plan).tries.attempt(now);
    }

    /// The switch for `plan` failed for a reason trying again may mend: not one of the
    /// attempts, and the next waits longer.
    pub(crate) fn waited(&mut self, plan: &Plan) {
        self.trying_for(plan).tries.waited();
    }

    /// The switch for `plan` was made.
    pub(crate) fn switched(&mut self, plan: &Plan) {
        self.trying_for(plan).switched = true;
    }

    // What was kept of the account's limits is of before Pitboard brought it back.
    pub(crate) fn arrived(&mut self, plan: &Plan, at: i64) {
        let theirs = format!("{}/", plan.to_id);
        self.limits.retain(|key, _| !key.starts_with(&theirs));
        self.arrived = Some(Arrived {
            id: plan.to_id.clone(),
            at,
        });
    }

    // Anyone who put the account in use after the automatic switch did has the last word.
    fn brought(&self, id: &str, put_in_use: Option<i64>) -> bool {
        self.arrived.as_ref().is_some_and(|arrived| {
            arrived.id == id && put_in_use.is_some_and(|at| at <= arrived.at)
        })
    }

    /// The switch for `plan` was refused over the account it would have switched to, and
    /// the next goes to another: one away from a limit passes it over until the limit resets,
    /// and one before the share is not tried to it again.
    pub(crate) fn pass_over(&mut self, plan: &Plan) {
        let tried = self.trying_for(plan);
        tried.tries.waits = 0;
        match plan.why {
            Why::Limit(_) => {
                if !tried.passed_over.contains(&plan.to_id) {
                    tried.passed_over.push(plan.to_id.clone());
                }
            }
            Why::ResetsFirst { .. } => tried.tries.spend(),
        }
    }

    /// Whether why Pitboard does not switch away from `hold`'s limit was said in this window
    /// of it already.
    pub(crate) fn said(&self, hold: &Hold) -> bool {
        self.tried(&hold.from_id, &hold.limit)
            .is_some_and(|tried| tried.tries.said(hold.why.code()))
    }

    /// Why Pitboard does not switch away from `hold`'s limit is said at `now`. Whether it was
    /// not said in this window of it before, and so is to be recorded.
    pub(crate) fn say(&mut self, hold: &Hold, now: i64) -> bool {
        self.trying(&hold.from_id, &hold.limit)
            .tries
            .say(hold.why.code(), now)
    }

    /// The times in a row whose login Claude Code has stored was not told, unless a record of
    /// whose it is, made at `known_at` by anyone who could ask, has come since and ended them.
    fn not_told_in_a_row(&self, known_at: Option<i64>) -> Option<&Asked> {
        self.asked
            .as_ref()
            .filter(|asked| !known_at.is_some_and(|known_at| known_at > asked.at))
    }

    /// Why whose login Claude Code has stored is not asked again at `now`: it was not told
    /// the last time, and the wait after that runs.
    pub(crate) fn unidentified(&self, known_at: Option<i64>, now: i64) -> Option<Blind> {
        let asked = self.not_told_in_a_row(known_at)?;
        let until = asked.at + retry_after(asked.failures);
        (now < until).then(|| Blind::Unidentified {
            detail: asked.detail.clone(),
            until,
        })
    }

    /// Whose login Claude Code has stored was asked at `now` and not told, for `detail`, with
    /// the record of whose it was last made at `known_at`: why nothing is judged, and until
    /// when.
    pub(crate) fn not_told(&mut self, detail: String, known_at: Option<i64>, now: i64) -> Blind {
        let failures = self
            .not_told_in_a_row(known_at)
            .map_or(0, |asked| asked.failures)
            + 1;
        self.asked = Some(Asked {
            at: now,
            failures,
            detail: detail.clone(),
        });
        Blind::Unidentified {
            detail,
            until: now + retry_after(failures),
        }
    }

    /// Whose login Claude Code has stored was told. Whether that changed what is kept.
    pub(crate) fn told(&mut self) -> bool {
        self.asked.take().is_some()
    }
}

// From files alone, waiting on no lock: what only a decision under the lock can say is `Act`.
pub(crate) fn look(ctx: &Context, state: &State, policy: Policy) -> Look {
    let unfinished = crate::switch::unfinished(ctx);
    if let Some(why) = blind(ctx, unfinished) {
        return Look::Stands(Box::new(Auto::NotWatching { why }));
    }
    if unfinished.is_some() {
        return Look::Act;
    }
    let now = ctx.now();
    // A decision records its attempt before its switch leaves a record.
    let others = crate::switch::holder(ctx);
    let ledger = Ledger::load(ctx);
    let known = in_use::known(ctx, state, ProviderId::Claude);
    let known_at = known.last.as_ref().map(|last| last.known_at);
    if let Some(why) = ledger.unidentified(known_at, now) {
        return Look::Stands(Box::new(Auto::NotWatching { why }));
    }
    if known.doubt.is_some() {
        return Look::Act;
    }
    let account = match watched(state, known.owner()) {
        Ok(account) => account,
        Err(why) => return Look::Stands(Box::new(Auto::NotWatching { why })),
    };
    match judge(ctx, state, account, &ledger, policy, now) {
        Judged::Hold(hold) if ledger.said(&hold) => Look::Stands(Box::new(hold.skipped(state))),
        Judged::Switch(_) | Judged::Hold(_) => Look::Act,
        Judged::Stands(Auto::Waiting { .. }) if matches!(others, Holder::Another) => Look::Act,
        Judged::Stands(stands) => Look::Stands(Box::new(stands)),
    }
}

/// Why nothing of Claude Code's may be judged here, whatever its numbers: a switch waits to be
/// finished, which is a change for somebody to make, or Claude Code keeps its login where
/// Pitboard does not act. Asked before anything else, so the automatic switch never settles
/// either on its own. A switch another run is making waits on nobody, and is not one.
fn blind(ctx: &Context, unfinished: Option<crate::switch::Unfinished>) -> Option<Blind> {
    if unfinished == Some(crate::switch::Unfinished::Interrupted) {
        Some(Blind::SwitchInterrupted)
    } else if crate::settings::custom_oauth(ctx) {
        Some(Blind::CustomOauth)
    } else {
        None
    }
}

/// The account whose login Claude Code has stored, `owner`'s, or why it cannot be watched:
/// there is none, or nobody enrolled it.
pub(crate) fn watched<'a>(state: &'a State, owner: Option<&Owner>) -> Result<&'a Account, Blind> {
    let owner = owner.ok_or(Blind::NothingSignedIn)?;
    state
        .account_of(ProviderId::Claude, owner)
        .ok_or_else(|| Blind::NotEnrolled {
            email: owner.email.clone(),
        })
}

/// What a decision comes to for a front end.
#[derive(Debug)]
pub(crate) enum Judged {
    Switch(Plan),
    /// A reason not to switch away from a limit at the share, said and recorded once for
    /// that limit and its reset.
    Hold(Hold),
    /// Nothing to do, or nothing that can be done now.
    Stands(Auto),
}

/// What Pitboard would do about `account`, the Claude Code account in use, from the readings
/// it holds, as `state` and `ledger` stand at `now`, under `policy`. Where Claude Code signs in
/// another way, a switch would change nothing its sessions use: that is said of a limit at the
/// share, and a move before the share is not made.
pub(crate) fn judge(
    ctx: &Context,
    state: &State,
    account: &Account,
    ledger: &Ledger,
    policy: Policy,
    now: i64,
) -> Judged {
    let rows = crate::status::gather_offline(ctx, state).rows;
    let key = account.key();
    let typed = state.typed(&key);
    let watching = |nearest, as_of| {
        Judged::Stands(Auto::Watching {
            account: typed.clone(),
            nearest,
            as_of,
            held_until: budget::held_until(ctx, &account.id),
        })
    };
    let plan = match decide(state, &key, &rows, ledger, policy, now) {
        Decision::Below { nearest, as_of } => return watching(nearest, as_of),
        Decision::NoReading => {
            return Judged::Stands(Auto::NotWatching {
                why: Blind::NoReading { account: typed },
            });
        }
        Decision::Waiting { limit, until } => {
            return Judged::Stands(Auto::Waiting {
                from: typed,
                limit,
                until,
            });
        }
        Decision::Hold(hold) => return Judged::Hold(hold),
        Decision::Switch(plan) => plan,
    };
    let overridden = crate::provider::claude_code().overridden_by(ctx);
    if overridden.is_empty() {
        return Judged::Switch(plan);
    }
    match plan.why {
        Why::Limit(limit) => Judged::Hold(Hold {
            from: plan.from,
            from_id: plan.from_id,
            limit,
            why: Skip::Overridden(overridden),
        }),
        Why::ResetsFirst { .. } => {
            let reading = rows
                .iter()
                .find(|row| row.key().as_ref() == Some(&key))
                .and_then(answered);
            watching(
                reading.and_then(|reading| nearest(reading, now)),
                reading.and_then(|reading| reading.observed_at),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duty::cadence::{ATTEMPTS, RETRY_SECONDS};
    use crate::state::Park;
    use crate::switch::harness::{NOW, account, window};
    use crate::usage::{LimitKind, Source};

    fn scoped(kind: &str, model: &str, percent: f64) -> Window {
        Window {
            scope: Some(model.into()),
            ..window(kind, percent)
        }
    }

    fn row(label: &str, signed_in: bool, windows: Vec<Window>) -> Row {
        Row {
            provider: ProviderId::Claude,
            spelling: crate::words::Spelling::Bare,
            label: Some(label.into()),
            email: format!("{label}@example.com"),
            id: label.into(),
            account_uuid: label.into(),
            organization_uuid: Some("org".into()),
            signed_in,
            parked: (!signed_in).then(|| Park {
                service: format!("pitboard-park-{label}-1"),
                parked_at: NOW,
                kind: crate::state::ParkKind::Vault,
                login: label.into(),
                access_expires_at: Some(NOW + 3600),
                refresh_expires_at: Some(NOW + 30 * 86_400),
                session_expires_at: None,
            }),
            usage: Some(Snapshot {
                windows,
                observed_at: Some(NOW),
                answered_at: Some(NOW),
                lists_every_limit: true,
                source: Source::Remembered,
                banked_resets: None,
            }),
            stale: None,
            plan: None,
            read_at: None,
            reason: None,
        }
    }

    fn state_of(rows: &[Row]) -> State {
        let mut state = State::default();
        for row in rows {
            state.accounts.push(account(
                row.label.as_deref().unwrap(),
                &row.account_uuid,
                row.parked.clone(),
            ));
        }
        state
    }

    impl Plan {
        fn limit(&self) -> &Window {
            self.why.limit().expect("a switch away from a limit")
        }
    }

    /// What is decided about the account `rows` have in use.
    fn decided_with(
        state: &State,
        rows: &[Row],
        ledger: &Ledger,
        threshold: Threshold,
        now: i64,
    ) -> Decision {
        decided_by(
            state,
            rows,
            ledger,
            Policy {
                threshold,
                weekly: Some(threshold),
                order: Order::MostLeft,
            },
            now,
        )
    }

    /// What is decided about the account `rows` have in use, under `policy`.
    fn decided_by(
        state: &State,
        rows: &[Row],
        ledger: &Ledger,
        policy: Policy,
        now: i64,
    ) -> Decision {
        let current = rows
            .iter()
            .find(|row| row.signed_in)
            .and_then(Row::key)
            .expect("an account in use");
        decide(state, &current, rows, ledger, policy, now)
    }

    fn decided(rows: &[Row]) -> Decision {
        decided_with(
            &state_of(rows),
            rows,
            &Ledger::default(),
            Threshold::DEFAULT,
            NOW,
        )
    }

    /// `work` was put in use at `at`.
    fn put_in_use(state: &mut State, at: i64) {
        let work = state.accounts.iter_mut().find(|a| a.label == "work");
        work.expect("enrolled").last_used_at = Some(at);
    }

    /// `work`, in use, not switched away from at `limit`, for `why`.
    fn held(limit: &Window, why: Skip) -> Decision {
        Decision::Hold(Hold {
            from: Key::new(ProviderId::Claude, "work"),
            from_id: "work".into(),
            limit: limit.clone(),
            why,
        })
    }

    /// Whether `decision` is that no other account has room.
    fn no_room(decision: &Decision) -> bool {
        matches!(
            decision,
            Decision::Hold(Hold {
                why: Skip::NoRoom { .. },
                ..
            })
        )
    }

    fn to(decision: &Decision) -> Option<&str> {
        match decision {
            Decision::Switch(plan) => Some(plan.to.label.as_str()),
            _ => None,
        }
    }

    fn work_at(percent: f64) -> Row {
        row(
            "work",
            true,
            vec![window("session", percent), window("weekly_all", 20.0)],
        )
    }

    fn spare() -> Row {
        row(
            "spare",
            false,
            vec![window("session", 10.0), window("weekly_all", 30.0)],
        )
    }

    /// Room too, but less of it than `spare` has.
    fn other() -> Row {
        row(
            "other",
            false,
            vec![window("session", 30.0), window("weekly_all", 30.0)],
        )
    }

    /// `work`, in use, with its five-hour limit at 96% and its weekly limit further past the
    /// share, at 98%.
    fn work_at_both() -> Row {
        row(
            "work",
            true,
            vec![window("session", 96.0), window("weekly_all", 98.0)],
        )
    }

    /// A record written before the attempts moved into the shared ledger reads the same, and is
    /// written back with the same keys.
    #[test]
    fn a_record_an_earlier_pitboard_wrote_reads_and_writes_the_same() {
        let earlier = r#"{"limits":{"work/session":{"resets_at":1800000000,"attempts":2,"waits":1,"at":1799990000,"switched":false,"passed_over":["spare"],"said":{"no_room":1799990100}}}}"#;
        let ledger: Ledger = serde_json::from_str(earlier).expect("reads");
        let tried = ledger.limits.values().next().expect("a limit");
        assert_eq!(
            (tried.tries.attempts, tried.tries.waits, tried.tries.at),
            (2, 1, 1_799_990_000)
        );
        assert!(tried.tries.said("no_room"));
        assert_eq!(tried.passed_over, ["spare"]);
        let written = serde_json::to_value(&ledger).expect("writes");
        let earlier: serde_json::Value = serde_json::from_str(earlier).expect("JSON");
        assert_eq!(written, earlier);
    }

    #[test]
    fn a_limit_below_the_share_is_left_alone_and_one_at_it_switches() {
        assert_eq!(
            decided(&[work_at(94.4), spare()]),
            Decision::Below {
                nearest: Some(window("session", 94.4)),
                as_of: Some(NOW)
            }
        );
        let decision = decided(&[work_at(95.0), spare()]);
        assert_eq!(to(&decision), Some("spare"));
        let Decision::Switch(plan) = decision else {
            unreachable!()
        };
        assert_eq!(
            (plan.from.label.as_str(), plan.from_id.as_str()),
            ("work", "work")
        );
        assert_eq!(plan.limit().kind, LimitKind::Session);
    }

    /// The share is judged as the app, `pitboard status` and the status line show it: a
    /// limit at 94.5 is drawn at 95%, and is at a share of 95%.
    #[test]
    fn a_limit_shown_at_the_share_is_at_the_share() {
        assert_eq!(to(&decided(&[work_at(94.5), spare()])), Some("spare"));
    }

    fn split(weekly: Option<u8>) -> Policy {
        Policy {
            threshold: Threshold::new(93).unwrap(),
            weekly: weekly.map(|at| Threshold::new(at).unwrap()),
            order: Order::MostLeft,
        }
    }

    fn at_policy(rows: &[Row], policy: Policy) -> Decision {
        decided_by(&state_of(rows), rows, &Ledger::default(), policy, NOW)
    }

    #[test]
    fn each_period_reaches_its_own_share_as_drawn() {
        for (session, weekly, reached) in [
            (92.4, 93.0, None),
            (92.4, 98.4, None),
            (92.5, 98.4, Some(LimitKind::Session)),
            (10.0, 98.5, Some(LimitKind::WeeklyAll)),
            (93.0, 99.0, Some(LimitKind::WeeklyAll)),
        ] {
            let work = row(
                "work",
                true,
                vec![window("session", session), window("weekly_all", weekly)],
            );
            let decision = at_policy(&[work, spare()], split(Some(99)));
            match reached {
                Some(kind) => {
                    let Decision::Switch(plan) = decision else {
                        panic!("expected a switch at {session}/{weekly}: {decision:?}")
                    };
                    assert_eq!(plan.limit().kind, kind);
                    assert_eq!(plan.to.label, "spare");
                }
                None => assert!(matches!(decision, Decision::Below { .. }), "{decision:?}"),
            }
        }
    }

    #[test]
    fn weekly_off_ignores_weekly_limits_without_disabling_the_five_hour_trigger() {
        for weekly in [
            window("weekly_all", 100.0),
            scoped("weekly_scoped", "Opus", 100.0),
            window("weekly_future", 100.0),
        ] {
            let work = row("work", true, vec![window("session", 10.0), weekly]);
            let mut rows = [work, spare()];
            assert!(matches!(
                at_policy(&rows, split(None)),
                Decision::Below { .. }
            ));
            rows[0].usage.as_mut().unwrap().windows[0].percent = 92.5;
            assert_eq!(to(&at_policy(&rows, split(None))), Some("spare"));
        }
    }

    #[test]
    fn scoped_and_named_weekly_limits_follow_the_weekly_share() {
        for kind in ["weekly_all", "weekly_scoped", "weekly_future", "seven_day"] {
            let work = |percent| {
                row(
                    "work",
                    true,
                    vec![window("session", 10.0), scoped(kind, "Opus", percent)],
                )
            };
            assert!(matches!(
                at_policy(&[work(98.4), spare()], split(Some(99))),
                Decision::Below { .. }
            ));
            assert_eq!(
                to(&at_policy(&[work(98.5), spare()], split(Some(99)))),
                Some("spare")
            );
        }
        let unknown = row("work", true, vec![window("new_limit", 92.5)]);
        assert_eq!(
            to(&at_policy(&[unknown, spare()], split(None))),
            Some("spare")
        );
    }

    #[test]
    fn destinations_have_room_under_each_periods_own_share() {
        for (session, weekly, accepted) in [
            (10.0, 96.0, true),
            (10.0, 98.4, true),
            (10.0, 98.5, false),
            (92.5, 10.0, false),
        ] {
            let candidate = row(
                "spare",
                false,
                vec![window("session", session), window("weekly_all", weekly)],
            );
            let decision = at_policy(&[work_at(93.0), candidate], split(Some(99)));
            assert_eq!(
                to(&decision).is_some(),
                accepted,
                "{session}/{weekly}: {decision:?}"
            );
        }
    }

    #[test]
    fn disabling_weekly_still_refuses_a_destination_whose_week_is_used_up() {
        for kind in ["weekly_all", "weekly_scoped", "weekly_future"] {
            for (percent, reset, accepted) in [
                (99.9, NOW + 3600, true),
                (100.0, NOW + 3600, false),
                (101.0, NOW + 3600, false),
                (100.0, NOW, true),
            ] {
                let week = Window {
                    resets_at: Some(reset),
                    ..scoped(kind, "Opus", percent)
                };
                let candidate = row("spare", false, vec![window("session", 10.0), week]);
                let decision = at_policy(&[work_at(93.0), candidate], split(None));
                assert_eq!(
                    to(&decision).is_some(),
                    accepted,
                    "{kind}/{percent}: {decision:?}"
                );
            }
        }
        let mut unread = spare();
        let reading = unread.usage.as_mut().unwrap();
        reading.lists_every_limit = false;
        reading
            .windows
            .retain(|window| window.kind == LimitKind::Session);
        assert!(no_room(&at_policy(&[work_at(93.0), unread], split(None))));
    }

    #[test]
    fn changing_the_weekly_share_keeps_the_same_windows_attempts_and_switch() {
        let rows = [
            row(
                "work",
                true,
                vec![window("session", 10.0), window("weekly_all", 99.0)],
            ),
            spare(),
        ];
        let state = state_of(&rows);
        let plan = plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW);
        assert!(matches!(
            decided_by(&state, &rows, &ledger, split(Some(99)), NOW),
            Decision::Waiting { .. }
        ));
        ledger.switched(&plan);
        let saved = serde_json::to_value(&ledger).unwrap();
        for policy in [split(None), split(Some(99)), split(Some(93))] {
            let decision = decided_by(&state, &rows, &ledger, policy, NOW);
            if policy.weekly.is_none() {
                assert!(matches!(decision, Decision::Below { .. }));
            } else {
                assert!(matches!(
                    decision,
                    Decision::Hold(Hold {
                        why: Skip::AlreadyLeft,
                        ..
                    })
                ));
            }
            assert_eq!(serde_json::to_value(&ledger).unwrap(), saved);
        }
    }

    #[test]
    fn every_limit_the_account_reports_can_reach_the_share() {
        let weekly = row(
            "work",
            true,
            vec![window("session", 10.0), window("weekly_all", 97.0)],
        );
        let opus = row(
            "work",
            true,
            vec![
                window("session", 10.0),
                window("weekly_all", 10.0),
                scoped("weekly_scoped", "Opus", 96.0),
            ],
        );
        let named_as_a_session_names_them = row(
            "work",
            true,
            vec![window("five_hour", 99.0), window("seven_day", 10.0)],
        );
        for (case, work) in [
            ("weekly", weekly),
            ("opus", opus),
            ("five_hour", named_as_a_session_names_them),
        ] {
            let spare = row(
                "spare",
                false,
                vec![
                    window("session", 0.0),
                    window("weekly_all", 0.0),
                    scoped("weekly_scoped", "Opus", 0.0),
                ],
            );
            assert_eq!(to(&decided(&[work, spare])), Some("spare"), "{case}");
        }
    }

    #[test]
    fn the_limit_furthest_past_the_share_is_the_one_acted_on() {
        let Decision::Switch(plan) = decided(&[work_at_both(), spare()]) else {
            panic!("a switch")
        };
        assert_eq!(plan.limit().kind, LimitKind::WeeklyAll);
    }

    /// A limit whose reset has passed counts as reset, and is not the one nearest the share.
    #[test]
    fn a_limit_whose_reset_has_passed_counts_as_reset() {
        let mut work = work_at(100.0);
        work.usage.as_mut().unwrap().windows[0].resets_at = Some(NOW);
        assert_eq!(
            decided(&[work, spare()]),
            Decision::Below {
                nearest: Some(window("weekly_all", 20.0)),
                as_of: Some(NOW)
            }
        );
    }

    #[test]
    fn an_account_in_use_with_no_reading_is_never_switched_from() {
        let mut work = work_at(99.0);
        work.usage = None;
        assert_eq!(decided(&[work, spare()]), Decision::NoReading);
    }

    /// A running `codex` never follows a switch, so Codex is never switched by itself, and
    /// never switched to: only Claude Code's account in use is judged, against Claude Code's
    /// accounts.
    #[test]
    fn codex_is_never_switched() {
        let codex = |mut row: Row| {
            row.provider = ProviderId::Codex;
            row
        };
        let home = row("home", true, vec![window("session", 10.0)]);
        let rows = [codex(work_at(99.0)), codex(spare()), home];
        let decision = decide(
            &state_of(&rows),
            &Key::new(ProviderId::Claude, "home"),
            &rows,
            &Ledger::default(),
            Policy::default(),
            NOW,
        );
        assert!(matches!(decision, Decision::Below { .. }), "{decision:?}");
        assert_eq!(
            decided(&[work_at(99.0), codex(spare())]),
            held(&window("session", 99.0), Skip::NoRoom { unread: vec![] })
        );
    }

    #[test]
    fn an_account_with_any_limit_at_the_share_is_no_place_to_go() {
        let full_weekly = || {
            row(
                "spare",
                false,
                vec![window("session", 0.0), window("weekly_all", 95.0)],
            )
        };
        assert!(no_room(&decided(&[work_at(96.0), full_weekly()])));
        let roomy = row(
            "roomy",
            false,
            vec![window("session", 60.0), window("weekly_all", 10.0)],
        );
        assert_eq!(
            to(&decided(&[work_at(96.0), full_weekly(), roomy])),
            Some("roomy")
        );
    }

    /// An account to go to is judged as the one in use is: a limit drawn at 95% leaves it no
    /// room.
    #[test]
    fn an_account_with_a_limit_shown_at_the_share_is_no_place_to_go() {
        let spare_at = |weekly: f64| {
            row(
                "spare",
                false,
                vec![window("session", 0.0), window("weekly_all", weekly)],
            )
        };
        assert!(no_room(&decided(&[work_at(96.0), spare_at(94.5)])));
        assert_eq!(
            to(&decided(&[work_at(96.0), spare_at(94.4)])),
            Some("spare")
        );
    }

    #[test]
    fn an_account_that_cannot_be_switched_to_is_passed_over() {
        let mut expired = spare();
        expired.parked.as_mut().unwrap().refresh_expires_at = Some(NOW);
        assert!(no_room(&decided(&[work_at(96.0), expired])));
    }

    #[test]
    fn an_account_on_a_plan_without_that_limit_is_a_place_to_go() {
        let work = row(
            "work",
            true,
            vec![window("session", 20.0), window("weekly_all", 96.0)],
        );
        let seat = row(
            "seat",
            false,
            vec![
                window("session", 10.0),
                scoped("weekly_scoped", "Fable", 0.0),
            ],
        );
        assert_eq!(to(&decided(&[work, seat])), Some("seat"));
    }

    #[test]
    fn a_limit_the_other_account_does_not_report_is_one_it_does_not_have() {
        let no_weekly = row("spare", false, vec![window("session", 0.0)]);
        assert_eq!(to(&decided(&[work_at(96.0), no_weekly])), Some("spare"));
        let mut unread = spare();
        unread.usage = None;
        assert!(no_room(&decided(&[work_at(96.0), unread])));
    }

    /// Only an answer read whole says which limits an account has. One in the older shape,
    /// or with a row Pitboard could not read, says nothing of a limit it leaves out, which
    /// may be at 100%. The older shape names no model's limit, so it is judged by the
    /// five-hour and weekly limits, unless a model's limit is the one at the share.
    #[test]
    fn a_limit_left_out_of_a_reading_that_may_leave_limits_out_is_not_known_whichever_it_is() {
        let older = |windows| {
            let mut older = row("spare", false, windows);
            older.usage.as_mut().unwrap().lists_every_limit = false;
            older
        };
        assert!(
            no_room(&decided(&[
                work_at(96.0),
                older(vec![window("seven_day", 10.0)])
            ])),
            "the limit at the share"
        );
        assert!(
            no_room(&decided(&[
                work_at(96.0),
                older(vec![window("five_hour", 30.0)])
            ])),
            "another limit"
        );
        let mut weekly_unread = row("spare", false, Vec::new());
        weekly_unread.usage = Some(usage::from_usage_object(
            &serde_json::json!({"limits": [
                {"kind": "session", "percent": 10.0, "scope": null},
                {"kind": "weekly_all", "percent": null, "scope": null},
            ]}),
            NOW,
        ));
        assert!(
            no_room(&decided(&[work_at(96.0), weekly_unread])),
            "a limit whose row was not read"
        );

        let both = || older(vec![window("five_hour", 30.0), window("seven_day", 10.0)]);
        assert_eq!(to(&decided(&[work_at(96.0), both()])), Some("spare"));
        let with_opus = |session: f64, opus: f64| {
            row(
                "work",
                true,
                vec![
                    window("session", session),
                    window("weekly_all", 20.0),
                    scoped("weekly_scoped", "Opus", opus),
                ],
            )
        };
        assert_eq!(
            to(&decided(&[with_opus(96.0, 40.0), both()])),
            Some("spare")
        );
        assert!(
            no_room(&decided(&[with_opus(10.0, 97.0), both()])),
            "a model's limit at the share"
        );
    }

    /// Plans limit different models apart, so an account on another plan has no limit for a
    /// model the account in use has one for, and is one to go to whichever limit ran out.
    #[test]
    fn a_limit_for_a_model_the_other_plan_does_not_have_is_not_counted_against_it() {
        let work = row(
            "work",
            true,
            vec![
                window("session", 97.0),
                window("weekly_all", 20.0),
                scoped("weekly_scoped", "Opus", 40.0),
            ],
        );
        assert_eq!(to(&decided(&[work, spare()])), Some("spare"));

        let opus_ran_out = row(
            "work",
            true,
            vec![
                window("session", 10.0),
                window("weekly_all", 20.0),
                scoped("weekly_scoped", "Opus", 97.0),
            ],
        );
        assert_eq!(to(&decided(&[opus_ran_out, spare()])), Some("spare"));

        let session_only = row("spare", false, vec![window("session", 10.0)]);
        let work = row(
            "work",
            true,
            vec![
                window("session", 97.0),
                scoped("weekly_scoped", "Opus", 40.0),
            ],
        );
        assert_eq!(to(&decided(&[work, session_only])), Some("spare"));
    }

    #[test]
    fn the_account_with_most_room_in_that_limit_is_chosen_then_the_least_full() {
        let less = || {
            row(
                "less",
                false,
                vec![window("session", 50.0), window("weekly_all", 10.0)],
            )
        };
        let more = row(
            "more",
            false,
            vec![window("session", 20.0), window("weekly_all", 80.0)],
        );
        assert_eq!(to(&decided(&[work_at(96.0), less(), more])), Some("more"));
        let tie = row(
            "tie",
            false,
            vec![window("session", 50.0), window("weekly_all", 5.0)],
        );
        assert_eq!(to(&decided(&[work_at(96.0), less(), tie])), Some("tie"));
        let same = row(
            "same",
            false,
            vec![window("session", 50.0), window("weekly_all", 10.0)],
        );
        assert_eq!(
            to(&decided(&[work_at(96.0), less(), same])),
            Some("less"),
            "the first of two alike"
        );
    }

    /// A Team seat loses what it leaves unused at each five-hour reset.
    #[test]
    fn an_account_without_a_weekly_limit_for_all_models_is_chosen_first() {
        let seat = |label: &str, session: f64| {
            row(
                label,
                false,
                vec![
                    window("session", session),
                    scoped("weekly_scoped", "Fable", 0.0),
                ],
            )
        };
        let max = || {
            row(
                "max",
                false,
                vec![window("session", 0.0), window("weekly_all", 10.0)],
            )
        };
        assert_eq!(
            to(&decided(&[work_at(96.0), max(), seat("seat", 90.0)])),
            Some("seat")
        );
        assert_eq!(
            to(&decided(&[
                work_at(96.0),
                max(),
                seat("seat", 90.0),
                seat("fresher", 40.0)
            ])),
            Some("fresher"),
            "the most room among them"
        );
    }

    /// A reading with a row Pitboard could not read may have left a weekly limit for all
    /// models out, so it is not taken for one without.
    #[test]
    fn a_reading_that_may_leave_the_weekly_limit_out_is_not_taken_for_one_without() {
        let seat = |label: &str, signed_in: bool, session: f64| {
            row(
                label,
                signed_in,
                vec![
                    window("session", session),
                    scoped("weekly_scoped", "Fable", 0.0),
                ],
            )
        };
        let unread = || {
            let mut unread = row("unread", false, Vec::new());
            unread.usage = Some(usage::from_usage_object(
                &serde_json::json!({"limits": [
                    {"kind": "session", "percent": 10.0, "scope": null},
                    {"kind": "weekly_scoped", "percent": 0.0,
                     "scope": {"model": {"display_name": "Fable"}}},
                    {"kind": "weekly_all", "percent": null, "scope": null},
                ]}),
                NOW,
            ));
            unread
        };
        assert_eq!(
            to(&decided(&[seat("work", true, 96.0), unread()])),
            Some("unread"),
            "a place to go"
        );
        assert_eq!(
            to(&decided(&[
                seat("work", true, 96.0),
                unread(),
                seat("seat", false, 50.0)
            ])),
            Some("seat")
        );
    }

    #[test]
    fn an_account_just_put_in_use_is_left_to_settle() {
        let rows = [work_at(96.0), spare()];
        let mut state = state_of(&rows);
        put_in_use(&mut state, NOW - SETTLING_SECONDS + 1);
        let ledger = Ledger::default();
        assert_eq!(
            decided_with(&state, &rows, &ledger, Threshold::DEFAULT, NOW),
            held(&window("session", 96.0), Skip::Settling { until: NOW + 1 })
        );
        put_in_use(&mut state, NOW - SETTLING_SECONDS);
        assert_eq!(
            to(&decided_with(
                &state,
                &rows,
                &ledger,
                Threshold::DEFAULT,
                NOW
            )),
            Some("spare")
        );
    }

    fn plan(rows: &[Row]) -> Plan {
        match decided(rows) {
            Decision::Switch(plan) => plan,
            other => panic!("a switch, not {other:?}"),
        }
    }

    #[test]
    fn a_limit_switched_away_from_is_switched_away_from_again_in_its_next_window() {
        let rows = [work_at(96.0), spare()];
        let state = state_of(&rows);
        let mut ledger = Ledger::default();
        let plan = plan(&rows);
        ledger.attempt(&plan, NOW - 3600);
        ledger.switched(&plan);

        let mut next_window = work_at(96.0);
        next_window.usage.as_mut().unwrap().windows[0].resets_at = Some(NOW + 3 * 3600);
        let rows = [next_window, spare()];
        assert_eq!(
            to(&decided_with(
                &state,
                &rows,
                &ledger,
                Threshold::DEFAULT,
                NOW
            )),
            Some("spare")
        );
    }

    #[test]
    fn a_failed_attempt_is_tried_again_after_a_minute() {
        let rows = [work_at(96.0), spare()];
        let state = state_of(&rows);
        let mut ledger = Ledger::default();
        let plan = plan(&rows);
        ledger.attempt(&plan, NOW);
        let at = |now| decided_with(&state, &rows, &ledger, Threshold::DEFAULT, now);
        let waiting = Decision::Waiting {
            limit: plan.limit().clone(),
            until: NOW + RETRY_SECONDS,
        };
        assert_eq!(at(NOW + RETRY_SECONDS - 1), waiting);
        assert_eq!(to(&at(NOW + RETRY_SECONDS)), Some("spare"));
        assert_eq!(at(NOW - 1), waiting, "a clock gone backwards waits");
    }

    /// A failure trying again may mend, such as Anthropic out of reach while the switch
    /// asks whose a login is, is not one of the three: an outage of a few minutes must not
    /// leave the account in use to run out. It waits longer after each, up to a quarter of an
    /// hour, so an outage of hours is not asked about every minute.
    #[test]
    fn a_failure_trying_again_may_mend_waits_longer_each_time_and_is_not_counted() {
        let rows = [work_at(96.0), spare()];
        let state = state_of(&rows);
        let mut ledger = Ledger::default();
        let plan = plan(&rows);
        let mut at = NOW;
        for wait in [60, 120, 240, 480, 900, 900] {
            ledger.attempt(&plan, at);
            ledger.waited(&plan);
            let decided = |now| decided_with(&state, &rows, &ledger, Threshold::DEFAULT, now);
            assert_eq!(
                decided(at + wait - 1),
                Decision::Waiting {
                    limit: plan.limit().clone(),
                    until: at + wait
                },
                "within {wait} s"
            );
            assert_eq!(to(&decided(at + wait)), Some("spare"), "after {wait} s");
            at += wait;
        }
    }

    #[test]
    fn an_account_a_switch_was_refused_over_is_passed_over_for_the_next() {
        let rows = [work_at(96.0), spare(), other()];
        let state = state_of(&rows);
        let mut ledger = Ledger::default();
        let plan = plan(&rows);
        assert_eq!(plan.to.label, "spare");
        ledger.attempt(&plan, NOW);
        ledger.pass_over(&plan);
        assert_eq!(
            to(&decided_with(
                &state,
                &rows,
                &ledger,
                Threshold::DEFAULT,
                NOW + RETRY_SECONDS
            )),
            Some("other")
        );
    }

    /// A login refused is refused whichever limit the switch was for, so the account is passed
    /// over for every limit of the account in use until the one it was refused for resets.
    #[test]
    fn an_account_refused_over_one_limit_is_passed_over_for_every_limit() {
        let rows = [work_at_both(), spare(), other()];
        let state = state_of(&rows);
        let weekly = plan(&rows);
        assert_eq!(
            (weekly.limit().kind.as_str(), weekly.to.label.as_str()),
            ("weekly_all", "spare")
        );
        let mut ledger = Ledger::default();
        ledger.attempt(&weekly, NOW);
        ledger.pass_over(&weekly);
        let after = NOW + RETRY_SECONDS;
        let next = |ledger: &Ledger| match decided_with(
            &state,
            &rows,
            ledger,
            Threshold::DEFAULT,
            after,
        ) {
            Decision::Switch(plan) => plan,
            other => panic!("a switch, not {other:?}"),
        };
        let again = next(&ledger);
        assert_eq!(
            (again.limit().kind.as_str(), again.to.label.as_str()),
            ("weekly_all", "other")
        );
        ledger.attempt(&again, after);
        ledger.switched(&again);
        let session = next(&ledger);
        assert_eq!(
            (session.limit().kind.as_str(), session.to.label.as_str()),
            ("session", "other"),
            "the account put back in use, its five-hour limit is not switched to spare either"
        );
    }

    /// A failed attempt holds back every limit at the share until its wait is over, since what
    /// failed was the moment, and the wait names the limit tried at its end: the five-hour
    /// limit waits on the weekly limit's last attempt, and no attempt is made at the weekly
    /// limit again. Named as the weekly limit, the wait promised a try at it that never came.
    #[test]
    fn a_failed_attempt_at_one_limit_holds_back_another() {
        let rows = [work_at_both(), spare()];
        let state = state_of(&rows);
        let weekly = plan(&rows);
        let session = Plan {
            why: Why::Limit(window("session", 96.0)),
            ..weekly.clone()
        };
        let mut ledger = Ledger::default();
        for _ in 0..ATTEMPTS {
            ledger.attempt(&weekly, NOW);
        }
        let waiting = Decision::Waiting {
            limit: session.limit().clone(),
            until: NOW + RETRY_SECONDS,
        };
        let at =
            |ledger: &Ledger, now| decided_with(&state, &rows, ledger, Threshold::DEFAULT, now);
        assert_eq!(at(&ledger, NOW + RETRY_SECONDS - 1), waiting);
        let decision = at(&ledger, NOW + RETRY_SECONDS);
        assert!(
            matches!(&decision, Decision::Switch(plan) if plan.limit().kind == LimitKind::Session),
            "{decision:?}"
        );

        ledger.attempt(&session, NOW - RETRY_SECONDS / 2);
        assert_eq!(
            at(&ledger, NOW + RETRY_SECONDS - 1),
            waiting,
            "the five-hour limit's own wait over first"
        );
    }

    /// A wait names its limit with the reset the ledger keeps that window under, as every limit
    /// a decision gives does: a later reading of the same window may give it a second off.
    #[test]
    fn a_wait_is_told_of_the_window_its_attempt_was_kept_under() {
        let rows = [work_at(96.0), spare()];
        let state = state_of(&rows);
        let plan = plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW);
        let mut later = work_at(96.0);
        later.usage.as_mut().unwrap().windows[0].resets_at = Some(NOW + 3599);
        assert_eq!(
            decided_with(
                &state,
                &[later, spare()],
                &ledger,
                Threshold::DEFAULT,
                NOW + 1
            ),
            Decision::Waiting {
                limit: plan.limit().clone(),
                until: NOW + RETRY_SECONDS
            }
        );
    }

    /// A limit switched away from once is done with until it resets, and another limit of the
    /// same account at the share is judged on its own. Only the fullest was looked at, so a
    /// five-hour limit at the share went unswitched while the weekly limit already left stood.
    #[test]
    fn a_limit_already_left_does_not_hide_another_at_the_share() {
        let rows = [work_at_both(), spare()];
        let state = state_of(&rows);
        let weekly = plan(&rows);
        assert_eq!(weekly.limit().kind, LimitKind::WeeklyAll);
        let mut ledger = Ledger::default();
        ledger.attempt(&weekly, NOW - 3600);
        ledger.switched(&weekly);
        let decision = decided_with(&state, &rows, &ledger, Threshold::DEFAULT, NOW);
        assert!(
            matches!(&decision, Decision::Switch(plan) if plan.limit().kind == LimitKind::Session),
            "{decision:?}"
        );
    }

    /// A limit put back in use at the share after it was switched away from is not switched
    /// away from again before it resets, and that is said at once. Nothing is tried once the
    /// account has settled, so it was said to be settling first, and five minutes later as
    /// left.
    #[test]
    fn a_limit_put_back_at_the_share_is_said() {
        let rows = [work_at(96.0), spare()];
        let mut state = state_of(&rows);
        let plan = plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW - 3600);
        ledger.switched(&plan);
        put_in_use(&mut state, NOW - 10);
        assert_eq!(
            decided_with(&state, &rows, &ledger, Threshold::DEFAULT, NOW),
            held(plan.limit(), Skip::AlreadyLeft)
        );
    }

    /// The third failed attempt is said at once, however long the wait after it would be:
    /// nothing is tried again before the limit resets. Said as a wait, it promised a try that
    /// never came, and held the reason back for up to a quarter of an hour.
    #[test]
    fn three_failed_attempts_are_said() {
        let rows = [work_at(96.0), spare()];
        let state = state_of(&rows);
        let plan = plan(&rows);
        let at =
            |ledger: &Ledger, now| decided_with(&state, &rows, ledger, Threshold::DEFAULT, now);
        let mut ledger = Ledger::default();
        for _ in 0..ATTEMPTS {
            ledger.attempt(&plan, NOW);
        }
        assert_eq!(
            at(&ledger, NOW + RETRY_SECONDS / 2),
            held(plan.limit(), Skip::GaveUp)
        );

        let mut ledger = Ledger::default();
        for _ in 0..4 {
            ledger.attempt(&plan, NOW - 3600);
            ledger.waited(&plan);
        }
        for _ in 0..ATTEMPTS {
            ledger.attempt(&plan, NOW);
        }
        assert_eq!(
            at(&ledger, NOW + 300),
            held(plan.limit(), Skip::GaveUp),
            "after failures that waiting may mend"
        );
    }

    /// Settling is said of the limit that would be tried once the account has settled, not of
    /// one already switched away from.
    #[test]
    fn an_account_put_in_use_at_the_share_is_said_to_be_settling() {
        let settling = |limit: Window| {
            held(
                &limit,
                Skip::Settling {
                    until: NOW - 10 + SETTLING_SECONDS,
                },
            )
        };
        let rows = [work_at(96.0), spare()];
        let mut state = state_of(&rows);
        put_in_use(&mut state, NOW - 10);
        assert_eq!(
            decided_with(&state, &rows, &Ledger::default(), Threshold::DEFAULT, NOW),
            settling(window("session", 96.0))
        );

        let rows = [work_at_both(), spare()];
        let weekly = plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&weekly, NOW - 3600);
        ledger.switched(&weekly);
        assert_eq!(
            decided_with(&state, &rows, &ledger, Threshold::DEFAULT, NOW),
            settling(window("session", 96.0)),
            "the weekly limit already left"
        );
    }

    /// Only Anthropic's answer says which account numbers are of. A reading without one, as
    /// an older Pitboard wrote, is not judged, of the account in use or of one to go to.
    #[test]
    fn a_reading_anthropic_did_not_give_is_not_acted_on() {
        let unanswered = |mut row: Row| {
            row.usage.as_mut().expect("a reading").answered_at = None;
            row
        };
        assert_eq!(
            decided(&[unanswered(work_at(99.0)), spare()]),
            Decision::NoReading
        );
        assert_eq!(
            decided(&[work_at(99.0), unanswered(spare())]),
            held(
                &window("session", 99.0),
                Skip::NoRoom {
                    unread: vec!["spare".into()]
                }
            )
        );
    }

    #[test]
    fn no_room_names_the_accounts_not_asked_yet() {
        let mut unread = row("unread", false, Vec::new());
        unread.usage = None;
        let full = row(
            "full",
            false,
            vec![window("session", 96.0), window("weekly_all", 10.0)],
        );
        assert_eq!(
            decided(&[work_at(97.0), full, unread]),
            held(
                &window("session", 97.0),
                Skip::NoRoom {
                    unread: vec!["unread".into()]
                }
            )
        );
    }

    /// A reason not to switch away from a limit is said once for that limit and its reset, as
    /// the ledger records it: the limit's next window, another limit and another reason are
    /// each another.
    #[test]
    fn a_reason_not_to_switch_is_told_apart_by_its_limit_its_reset_and_its_code() {
        let limit = |kind: &str, scope: Option<&str>, resets_at: i64| Window {
            kind: kind.into(),
            scope: scope.map(str::to_owned),
            percent: 97.0,
            resets_at: Some(resets_at),
            is_active: true,
            severity: None,
            length_seconds: None,
        };
        let session = limit("session", None, 9_000);
        assert_eq!(
            Skip::GaveUp.told_apart("work", &session),
            "skipped/work/session//9000/attempts_spent"
        );
        let keys = [
            Skip::GaveUp.told_apart("work", &session),
            Skip::GaveUp.told_apart("work", &limit("session", None, 27_000)),
            Skip::GaveUp.told_apart("work", &limit("weekly_scoped", Some("Opus"), 9_000)),
            Skip::AlreadyLeft.told_apart("work", &session),
            Skip::GaveUp.told_apart("home", &session),
        ];
        let told_apart: std::collections::BTreeSet<&String> = keys.iter().collect();
        assert_eq!(told_apart.len(), keys.len(), "{keys:?}");
    }

    /// A reason nothing can be judged is told apart by its code and what it names, and not by
    /// when it asks again.
    #[test]
    fn a_reason_nothing_can_be_judged_is_told_apart_by_what_it_names() {
        let unidentified = |until| Blind::Unidentified {
            detail: "could not reach Anthropic".into(),
            until,
        };
        assert_eq!(
            unidentified(60).told_apart(),
            "not-watching/not_identified/could not reach Anthropic"
        );
        assert_eq!(
            unidentified(60).told_apart(),
            unidentified(180).told_apart()
        );
        assert_eq!(
            Blind::SwitchInterrupted.told_apart(),
            "not-watching/switch_interrupted"
        );
        let not_enrolled = |email: &str| Blind::NotEnrolled {
            email: email.into(),
        };
        assert_ne!(
            not_enrolled("me@example.com").told_apart(),
            not_enrolled("you@example.com").told_apart()
        );
    }

    /// A reason is recorded once for each window of a limit, and kept with the attempts until
    /// that window resets: the limit's next window at the share is said again.
    #[test]
    fn a_reason_is_said_once_for_each_window_of_a_limit() {
        let Decision::Hold(mut hold) = held(&window("session", 96.0), Skip::GaveUp) else {
            unreachable!()
        };
        let mut ledger = Ledger::default();
        assert!(!ledger.said(&hold));
        assert!(ledger.say(&hold, NOW));
        assert!(ledger.said(&hold));
        assert!(!ledger.say(&hold, NOW + 60), "said already");
        let no_room = Hold {
            why: Skip::NoRoom { unread: Vec::new() },
            ..hold.clone()
        };
        assert!(!ledger.said(&no_room), "another reason");

        hold.limit.resets_at = Some(NOW + 5 * 3600);
        assert!(!ledger.said(&hold), "the next window");
        assert!(ledger.say(&hold, NOW + 3600));
    }

    /// A reset under a minute off is the same window, and what is said of it is said with the
    /// reset it was kept under.
    #[test]
    fn a_reset_a_second_off_is_the_same_window_and_a_minute_off_is_not() {
        let rows = [work_at(96.0), spare()];
        let mut ledger = Ledger::default();
        let mut plan = plan(&rows);
        let limit = plan.limit().clone();
        let resets = limit.resets_at.unwrap();
        let moved = |by| {
            Why::Limit(Window {
                resets_at: Some(resets + by),
                ..limit.clone()
            })
        };
        plan.why = moved(59);
        ledger.attempt(&plan, NOW - 3600);
        ledger.switched(&plan);
        let state = state_of(&rows);
        assert_eq!(
            decided_with(&state, &rows, &ledger, Threshold::DEFAULT, NOW),
            held(plan.limit(), Skip::AlreadyLeft)
        );
        plan.why = moved(61);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW - 3600);
        ledger.switched(&plan);
        assert_eq!(
            to(&decided_with(
                &state,
                &rows,
                &ledger,
                Threshold::DEFAULT,
                NOW
            )),
            Some("spare")
        );
    }

    /// A window is kept until no reading of it can still run, a minute past the reset it was
    /// kept under, since a later answer can give that reset up to a minute later. Forgotten at
    /// its own reset, a limit already left was switched away from again when an answer gave
    /// it a second later.
    #[test]
    fn a_window_is_kept_while_a_reading_of_it_may_still_run() {
        let rows = [work_at(96.0), spare()];
        let state = state_of(&rows);
        let plan = plan(&rows);
        let kept = plan.limit().resets_at.expect("a reset");
        let mut m = crate::switch::harness::machine("autoswitch-kept-past-reset");
        let clock = std::sync::Arc::new(crate::time::FixedClock::at(NOW));
        m.ctx = m.ctx.clone().with_clock(clock.clone());
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW);
        ledger.switched(&plan);
        ledger.save(&m.ctx, Permit::for_a_test()).expect("saved");

        let mut a_second_later = work_at(96.0);
        a_second_later.usage.as_mut().unwrap().windows[0].resets_at = Some(kept + 1);
        let rows = [a_second_later, spare()];
        clock.advance(kept - NOW);
        assert_eq!(
            decided_with(
                &state,
                &rows,
                &Ledger::load(&m.ctx),
                Threshold::DEFAULT,
                kept
            ),
            held(plan.limit(), Skip::AlreadyLeft)
        );
        clock.advance(59);
        assert_eq!(
            Ledger::load(&m.ctx),
            ledger,
            "a reading of it may still run"
        );
        clock.advance(1);
        assert_eq!(Ledger::load(&m.ctx), Ledger::default(), "none can");
    }

    #[test]
    fn a_share_is_between_fifty_and_ninety_nine() {
        assert_eq!(Policy::default(), Policy::from(Threshold::DEFAULT));
        assert_eq!(Policy::default().weekly, Some(Threshold::DEFAULT));
        assert_eq!(Threshold::new(49), None);
        assert_eq!(Threshold::new(100), None);
        assert_eq!(Threshold::new(50).map(Threshold::percent), Some(50));
        assert_eq!(Threshold::clamped(120).percent(), 99);
        assert_eq!(Threshold::clamped(-3).percent(), 50);
        assert_eq!(Threshold::default().percent(), 95);
        let lower = Threshold::new(80).unwrap();
        let rows = [work_at(85.0), spare()];
        assert!(matches!(decided(&rows), Decision::Below { .. }));
        assert_eq!(
            to(&decided_with(
                &state_of(&rows),
                &rows,
                &Ledger::default(),
                lower,
                NOW
            )),
            Some("spare")
        );
    }

    const SOONEST: Policy = Policy {
        threshold: Threshold::DEFAULT,
        weekly: Some(Threshold::DEFAULT),
        order: Order::ResetsSoonest,
    };

    /// A limit of every model's week, `percent` used, resetting `days` from now.
    fn week(percent: f64, days: i64) -> Window {
        Window {
            resets_at: Some(NOW + days * crate::time::DAY),
            ..window("weekly_all", percent)
        }
    }

    /// `label`, parked or in use, with its five-hour limit at `session` and its week resetting
    /// in `days`.
    fn weekly(label: &str, signed_in: bool, session: f64, days: i64) -> Row {
        row(
            label,
            signed_in,
            vec![window("session", session), week(40.0, days)],
        )
    }

    fn seat(label: &str, signed_in: bool, session: f64) -> Row {
        row(
            label,
            signed_in,
            vec![
                window("session", session),
                scoped("weekly_scoped", "Fable", 0.0),
            ],
        )
    }

    // Only an account Pitboard put in use is moved away from before the share.
    fn by_pitboard(rows: &[Row], ledger: &Ledger) -> (State, Ledger) {
        let mut state = state_of(rows);
        let mut ledger = ledger.clone();
        let label = rows
            .iter()
            .find(|row| row.signed_in)
            .expect("in use")
            .id
            .as_str();
        account_put_in_use(&mut state, label, NOW - THREE_HOURS);
        ledger.arrived = Some(Arrived {
            id: label.to_owned(),
            at: NOW - THREE_HOURS,
        });
        (state, ledger)
    }

    fn soonest(rows: &[Row], ledger: &Ledger, now: i64) -> Decision {
        let (state, ledger) = by_pitboard(rows, ledger);
        decided_by(&state, rows, &ledger, SOONEST, now)
    }

    fn early_plan(rows: &[Row]) -> Plan {
        match soonest(rows, &Ledger::default(), NOW) {
            Decision::Switch(plan) => plan,
            other => panic!("a move before the share, not {other:?}"),
        }
    }

    #[test]
    fn an_early_move_uses_both_shares_and_refuses_an_exhausted_disabled_week() {
        for (weekly_at, used, accepted) in [
            (Some(99), 96.0, true),
            (Some(99), 98.5, false),
            (None, 99.9, true),
            (None, 100.0, false),
        ] {
            let policy = Policy {
                order: Order::ResetsSoonest,
                ..split(weekly_at)
            };
            let mut candidate = weekly("spare", false, 10.0, 1);
            candidate.usage.as_mut().unwrap().windows[1].percent = used;
            let rows = [weekly("work", true, 30.0, 5), candidate];
            let (state, ledger) = by_pitboard(&rows, &Ledger::default());
            let decision = decided_by(&state, &rows, &ledger, policy, NOW);
            assert_eq!(
                to(&decision).is_some(),
                accepted,
                "{weekly_at:?}/{used}: {decision:?}"
            );
            if let Decision::Switch(plan) = decision {
                assert!(matches!(plan.why, Why::ResetsFirst { .. }));
            }
        }
    }

    #[test]
    fn under_resets_soonest_an_account_whose_week_resets_sooner_is_moved_to_below_the_share() {
        let rows = [
            weekly("work", true, 30.0, 5),
            weekly("later", false, 0.0, 3),
            weekly("soon", false, 10.0, 1),
        ];
        let plan = early_plan(&rows);
        assert_eq!(
            (plan.to.label.as_str(), plan.to_id.as_str(), &plan.why),
            (
                "soon",
                "soon",
                &Why::ResetsFirst {
                    to: Week::Resets(NOW + crate::time::DAY),
                    from: Week::Resets(NOW + 5 * crate::time::DAY),
                }
            )
        );
        assert!(
            matches!(decided(&rows), Decision::Below { .. }),
            "most left waits for the share"
        );
    }

    #[test]
    fn an_account_with_less_five_hour_room_is_passed_for_the_next_that_resets_first() {
        let rows = [
            weekly("work", true, 30.0, 5),
            weekly("soon", false, 50.0, 1),
            weekly("next", false, 0.0, 3),
        ];
        assert_eq!(early_plan(&rows).to.label, "next");
        let only = [
            weekly("work", true, 30.0, 5),
            weekly("soon", false, 50.0, 1),
        ];
        assert!(matches!(
            soonest(&only, &Ledger::default(), NOW),
            Decision::Below { .. }
        ));
    }

    #[test]
    fn a_team_seat_is_moved_to_early_from_a_weekly_account_and_never_from_another_seat() {
        let rows = [
            weekly("work", true, 30.0, 1),
            weekly("soon", false, 0.0, 0),
            seat("seat", false, 20.0),
        ];
        let plan = early_plan(&rows);
        assert_eq!(
            (plan.to.label.as_str(), &plan.why),
            (
                "seat",
                &Why::ResetsFirst {
                    to: Week::Free,
                    from: Week::Resets(NOW + crate::time::DAY),
                }
            )
        );
        let seats = [seat("work", true, 30.0), seat("other", false, 0.0)];
        assert!(matches!(
            soonest(&seats, &Ledger::default(), NOW),
            Decision::Below { .. }
        ));
    }

    #[test]
    fn at_the_share_resets_soonest_chooses_the_week_that_resets_first() {
        let rows = [
            row("work", true, vec![window("session", 96.0), week(20.0, 5)]),
            weekly("roomy", false, 0.0, 6),
            weekly("soon", false, 60.0, 2),
        ];
        assert_eq!(to(&decided(&rows)), Some("roomy"));
        let decision = soonest(&rows, &Ledger::default(), NOW);
        assert!(
            matches!(&decision, Decision::Switch(plan) if plan.to.label == "soon" && plan.why.limit().is_some()),
            "{decision:?}"
        );
    }

    // In your order, the first listed with room, however much more another has left, and never
    // a move before the share.
    #[test]
    fn in_your_order_the_first_listed_with_room_is_switched_to() {
        const YOURS: Policy = Policy {
            order: Order::InYourOrder,
            ..SOONEST
        };
        let rows = [
            row("work", true, vec![window("session", 96.0), week(20.0, 5)]),
            weekly("full", false, 97.0, 1),
            weekly("busy", false, 80.0, 6),
            weekly("roomy", false, 0.0, 1),
        ];
        let (state, ledger) = by_pitboard(&rows, &Ledger::default());
        let decision = decided_by(&state, &rows, &ledger, YOURS, NOW);
        assert!(
            matches!(&decision, Decision::Switch(plan) if plan.to.label == "busy"),
            "{decision:?}"
        );

        let below = [weekly("work", true, 30.0, 5), weekly("soon", false, 0.0, 1)];
        let (state, ledger) = by_pitboard(&below, &Ledger::default());
        let decision = decided_by(&state, &below, &ledger, YOURS, NOW);
        assert!(matches!(decision, Decision::Below { .. }), "{decision:?}");
    }

    #[test]
    fn a_limit_at_the_share_held_back_is_no_move_before_it() {
        let rows = [
            row("work", true, vec![window("session", 96.0), week(20.0, 5)]),
            weekly("soon", false, 0.0, 1),
        ];
        let state = state_of(&rows);
        let Decision::Switch(plan) = decided(&rows) else {
            panic!("a switch at the share");
        };
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW - 600);
        ledger.switched(&plan);
        assert_eq!(
            decided_by(&state, &rows, &ledger, SOONEST, NOW),
            held(plan.limit(), Skip::AlreadyLeft)
        );
    }

    #[test]
    fn an_early_move_waits_while_the_account_in_use_settles() {
        let rows = [weekly("work", true, 30.0, 5), weekly("soon", false, 0.0, 1)];
        let mut state = state_of(&rows);
        let mut ledger = Ledger::default();
        brought(&mut state, &mut ledger, "work", NOW - 60);
        let decision = decided_by(&state, &rows, &ledger, SOONEST, NOW);
        assert!(matches!(decision, Decision::Below { .. }), "{decision:?}");
        let later = decided_by(&state, &rows, &ledger, SOONEST, NOW + 240);
        assert!(matches!(later, Decision::Switch(_)), "{later:?}");
    }

    #[test]
    fn codex_is_never_moved_to_early() {
        let mut codex = weekly("codex", false, 0.0, 1);
        codex.provider = ProviderId::Codex;
        let rows = [weekly("work", true, 30.0, 5), codex];
        assert!(matches!(
            soonest(&rows, &Ledger::default(), NOW),
            Decision::Below { .. }
        ));
    }

    /// Once moved to, an account is not moved to again before the share until it has met a
    /// limit at the share, as Pitboard leaves it, or its week has reset: somebody who put the
    /// account it left back in use meant to.
    #[test]
    fn an_account_moved_to_early_is_not_again_until_it_meets_a_limit_or_its_week_resets() {
        let rows = [weekly("work", true, 30.0, 5), weekly("soon", false, 0.0, 1)];
        let plan = early_plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW - 600);
        ledger.switched(&plan);
        assert!(matches!(
            soonest(&rows, &ledger, NOW),
            Decision::Below { .. }
        ));
        let mut met = ledger.clone();
        assert!(met.met_a_limit("soon"));
        assert!(!met.met_a_limit("soon"), "once");
        assert!(matches!(soonest(&rows, &met, NOW), Decision::Switch(_)));
        let last_week = Plan {
            why: Why::ResetsFirst {
                to: Week::Resets(NOW - 6 * crate::time::DAY),
                from: Week::Resets(NOW),
            },
            ..plan
        };
        let mut before = Ledger::default();
        before.attempt(&last_week, NOW - 7 * crate::time::DAY);
        before.switched(&last_week);
        assert!(matches!(soonest(&rows, &before, NOW), Decision::Switch(_)));
    }

    #[test]
    fn an_early_move_that_came_to_nothing_waits_and_is_tried_as_often_as_any() {
        let rows = [weekly("work", true, 30.0, 5), weekly("soon", false, 0.0, 1)];
        let plan = early_plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW);
        ledger.waited(&plan);
        assert!(matches!(
            soonest(&rows, &ledger, NOW + RETRY_SECONDS - 1),
            Decision::Below { .. }
        ));
        assert!(matches!(
            soonest(&rows, &ledger, NOW + RETRY_SECONDS),
            Decision::Switch(_)
        ));
        let mut spent = Ledger::default();
        for at in 0..i64::from(ATTEMPTS) {
            spent.attempt(&plan, NOW - 3600 + at);
        }
        assert!(matches!(
            soonest(&rows, &spent, NOW),
            Decision::Below { .. }
        ));
    }

    #[test]
    fn an_early_move_refused_over_the_account_goes_to_the_next() {
        let rows = [
            weekly("work", true, 30.0, 5),
            weekly("soon", false, 0.0, 1),
            weekly("next", false, 0.0, 3),
        ];
        let plan = early_plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW);
        ledger.pass_over(&plan);
        assert_eq!(to(&soonest(&rows, &ledger, NOW)), Some("next"));
    }

    #[test]
    fn a_record_of_early_moves_reads_back_and_is_kept_until_the_week_resets() {
        let mut m = crate::switch::harness::machine("autoswitch-early-kept");
        let clock = std::sync::Arc::new(crate::time::FixedClock::at(NOW));
        m.ctx = m.ctx.clone().with_clock(clock.clone());
        let ctx = m.ctx.clone();
        let rows = [weekly("work", true, 30.0, 5), weekly("soon", false, 0.0, 1)];
        let plan = early_plan(&rows);
        let mut ledger = Ledger::default();
        ledger.attempt(&plan, NOW);
        ledger.switched(&plan);
        ledger.save(&ctx, Permit::for_a_test()).expect("saved");
        assert_eq!(Ledger::load(&ctx), ledger);
        let written = std::fs::read_to_string(path(&ctx)).expect("written");
        assert!(written.contains(r#""early":{"soon":"#), "{written}");
        clock.advance(crate::time::DAY + 61);
        assert_eq!(Ledger::load(&ctx), Ledger::default());
    }

    const THREE_HOURS: i64 = 3 * 3600;

    fn account_put_in_use(state: &mut State, label: &str, at: i64) {
        let account = state.accounts.iter_mut().find(|a| a.label == label);
        account.expect("enrolled").last_used_at = Some(at);
    }

    fn brought(state: &mut State, ledger: &mut Ledger, label: &str, at: i64) {
        account_put_in_use(state, label, at);
        let plan = Plan {
            from: Key::new(ProviderId::Claude, "elsewhere"),
            from_id: "elsewhere".into(),
            to: Key::new(ProviderId::Claude, label),
            to_id: label.into(),
            why: Why::Limit(window("session", 96.0)),
        };
        ledger.arrived(&plan, at);
    }

    fn left_at(ledger: &mut Ledger, label: &str, limit: &Window, at: i64) {
        let plan = Plan {
            from: Key::new(ProviderId::Claude, label),
            from_id: label.into(),
            to: Key::new(ProviderId::Claude, "elsewhere"),
            to_id: "elsewhere".into(),
            why: Why::Limit(limit.clone()),
        };
        ledger.attempt(&plan, at);
        ledger.switched(&plan);
    }

    #[test]
    fn an_account_pitboard_put_back_is_left_again_at_the_share() {
        let limit = week(99.0, 1);
        let rows = [
            row("seat", true, vec![window("session", 10.0), limit.clone()]),
            row("ultra", false, vec![week(8.0, 4)]),
        ];
        let mut state = state_of(&rows);
        let mut ledger = Ledger::default();
        left_at(&mut ledger, "seat", &limit, NOW - 2 * crate::time::DAY);
        brought(&mut state, &mut ledger, "seat", NOW - THREE_HOURS);
        let decision = decided_by(&state, &rows, &ledger, Policy::default(), NOW);
        assert_eq!(to(&decision), Some("ultra"), "{decision:?}");
    }

    #[test]
    fn a_limit_left_stands_where_a_person_put_the_account_back_after_pitboard_did() {
        let limit = week(99.0, 1);
        let rows = [
            row("seat", true, vec![window("session", 10.0), limit.clone()]),
            row("ultra", false, vec![week(8.0, 4)]),
        ];
        let mut state = state_of(&rows);
        let mut ledger = Ledger::default();
        brought(&mut state, &mut ledger, "seat", NOW - THREE_HOURS);
        left_at(&mut ledger, "seat", &limit, NOW - 2 * 3600);
        account_put_in_use(&mut state, "seat", NOW - 3600);
        let decision = decided_by(&state, &rows, &ledger, Policy::default(), NOW);
        assert!(
            matches!(
                decision,
                Decision::Hold(Hold {
                    why: Skip::AlreadyLeft,
                    ..
                })
            ),
            "{decision:?}"
        );
    }

    #[test]
    fn no_early_move_leaves_an_account_a_person_put_in_use() {
        let rows = [weekly("ultra", true, 0.0, 4), weekly("seat", false, 0.0, 1)];
        let mut state = state_of(&rows);
        account_put_in_use(&mut state, "ultra", NOW - THREE_HOURS);
        let ledger = Ledger::default();
        let decision = decided_by(&state, &rows, &ledger, SOONEST, NOW);
        assert!(matches!(decision, Decision::Below { .. }), "{decision:?}");

        let mut ledger = Ledger::default();
        brought(&mut state, &mut ledger, "ultra", NOW - THREE_HOURS);
        let decision = decided_by(&state, &rows, &ledger, SOONEST, NOW);
        assert_eq!(to(&decision), Some("seat"), "{decision:?}");

        account_put_in_use(&mut state, "ultra", NOW - 2 * 3600);
        let decision = decided_by(&state, &rows, &ledger, SOONEST, NOW);
        assert!(
            matches!(decision, Decision::Below { .. }),
            "a person's pick after Pitboard's: {decision:?}"
        );
    }

    #[test]
    fn an_account_pitboard_put_in_use_settles_until_anthropic_answers_about_it() {
        let put = NOW - 60;
        let rows = |read: i64| {
            let mut seat = row("seat", true, vec![week(100.0, 1)]);
            seat.usage.as_mut().unwrap().answered_at = Some(read);
            [seat, row("ultra", false, vec![week(0.0, 5)])]
        };
        let mut state = state_of(&rows(put));
        let mut ledger = Ledger::default();
        brought(&mut state, &mut ledger, "seat", put);
        let settling = |decision: Decision| {
            matches!(
                decision,
                Decision::Hold(Hold {
                    why: Skip::Settling { .. },
                    ..
                })
            )
        };
        let policy = Policy::default();
        assert!(settling(decided_by(
            &state,
            &rows(put),
            &ledger,
            policy,
            NOW
        )));
        let read = rows(put + 1);
        assert_eq!(
            to(&decided_by(&state, &read, &ledger, policy, NOW)),
            Some("ultra")
        );
        assert!(
            settling(decided_by(&state, &read, &Ledger::default(), policy, NOW)),
            "a person's pick settles for the whole five minutes"
        );
    }
}
