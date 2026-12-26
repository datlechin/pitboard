import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import {
  ADOPTION_CEILING_SECONDS,
  DECIDE_EVERY_SECONDS,
  FRESH,
  FULL,
  HIGHEST,
  LOWEST,
  PERIOD,
  READ_EVERY_SECONDS,
  SAME_RESET,
  SETTLING_SECONDS,
  SIGN_IN_LASTS,
  START_STEP,
  SIGN_IN_MS,
  TAKES_MS,
  add,
  advance,
  cancelSignIn,
  clamped,
  closeAppWindow,
  comesBefore,
  countdown,
  decide,
  declineSecond,
  dismissNotice,
  forget,
  model,
  nameProblem,
  named,
  nextWarmUp,
  preferred,
  quit,
  refresh,
  refreshFromApp,
  rename,
  reset,
  resetsFirst,
  room,
  setChoice,
  setOrder,
  setShare,
  setWeeklyLimit,
  weeklyShare,
  weeklyThreshold,
  installWatch,
  settle,
  showAppWindow,
  signInAgain,
  signInFromApp,
  start,
  suggest,
  surfaces,
  switchBackFromApp,
  switchFromApp,
  use,
  warmNote,
  warmStanding,
  warmUp,
  weekOf,
  type AtLimit,
  type Decision,
  type Skip,
  type State,
  type WarmStanding,
} from "./model.ts";
import {
  afterSwitch,
  appWarmSaid,
  fiveHoursUsed,
  resetsFirstSaid,
  atLimitNote,
  autoStandingSaid,
  notSwitching,
  shareOfLimit,
  warmSaid,
  capitalised,
  limitRow,
  menuBarTitle,
  menuLine,
  rowLines,
  statusLine,
  statusLines,
  barTip,
  whereItLives,
  hm,
} from "./words.ts";
import { plainText } from "./changelog.ts";
import {
  DAY,
  HOUR,
  MINUTE,
  WEEK,
  clock,
  type Account,
  type Limit,
  type Tool,
} from "../data/world.ts";
import { SITE_BANNED, bannedFromDocs, wordPattern } from "../../scripts/guard.mjs";
import { frontOf, systems } from "./platform.ts";

const repo = (path: string) => readFileSync(new URL(`../../../${path}`, import.meta.url), "utf8");
const core = (path: string) => repo(`crates/pitboard-core/src/${path}`);
const ffi = (path: string) => repo(`crates/pitboard-model/src/${path}`);
// present/words/, a file for each surface that says the words, read as one
const catalogue = readdirSync(
  new URL("../../../crates/pitboard-model/src/present/words/", import.meta.url),
)
  .sort()
  .map((file) => repo(`crates/pitboard-model/src/present/words/${file}`))
  .join("\n");
const autoswitch = core("duty/autoswitch.rs");
const advising = ffi("model/advising.rs");

// A Rust test the port answers to, which has to still be there.
const answersTo = (source: string, name: string) =>
  assert.ok(source.includes(`fn ${name}() {`), `the Rust test ${name} is still there`);

test("the model's constants are the core's", () => {
  assert.ok(autoswitch.includes(`pub const LOWEST: u8 = ${LOWEST};`));
  assert.ok(autoswitch.includes(`pub const HIGHEST: u8 = ${HIGHEST};`));
  assert.ok(autoswitch.includes("pub const DEFAULT: Threshold = Threshold(95);"));
  assert.equal(start().preferences.share, 95);
  assert.ok(autoswitch.includes(`pub(crate) const SETTLING_SECONDS: i64 = ${SETTLING_SECONDS};`));
  assert.ok(
    core("switch/mod.rs").includes(
      `pub const ADOPTION_CEILING_SECONDS: u32 = ${ADOPTION_CEILING_SECONDS};`,
    ),
  );
  assert.ok(ffi("model/advice.rs").includes(`const FULL: u8 = ${FULL};`));
  assert.ok(core("usage/mod.rs").includes(`const SAME_RESET: u64 = ${SAME_RESET};`));
  const cadence = core("duty/cadence.rs");
  assert.ok(cadence.includes(`pub const READ_EVERY_SECONDS: i64 = ${READ_EVERY_SECONDS};`));
  assert.ok(cadence.includes(`pub const DECIDE_EVERY_SECONDS: i64 = ${DECIDE_EVERY_SECONDS};`));
  const warm = core("duty/warm/decide.rs");
  assert.ok(warm.includes("const PERIOD: i64 = 5 * 3_600;"));
  assert.equal(PERIOD, 5 * HOUR);
  assert.ok(warm.includes(`const START_STEP: i64 = ${START_STEP};`));
  assert.ok(
    core("provider/claude/assumptions.rs").includes("`refresh_token_expires_in`, or 30 days on"),
  );
  assert.equal(SIGN_IN_LASTS, 30 * DAY);
  assert.ok(core("duty/warm/mod.rs").includes("from: 6 * 60,\n        to: 22 * 60,"));
});

test("the page starts on the hero's first frame, with the app's default choice made", () => {
  const s = start();
  assert.equal(s.now, clock.menuBar);
  assert.equal(s.readAt, clock.read);
  assert.deepEqual(s.inUse, { claude: "personal", codex: "main", desktop: "home" });
  assert.deepEqual(s.preferences, {
    atLimit: "notify",
    chosen: true,
    share: 95,
    order: "most-left",
  });
  const preferences = ffi("model/preferences.rs");
  assert.ok(
    preferences.includes(
      "_ if self.auto_switch => AtLimit::Switch,\n            _ => AtLimit::Notify,",
    ),
  );
  // none written reads as Most Left
  assert.ok(preferences.includes(".and_then(Order::from_code)\n            .unwrap_or_default()"));
  assert.ok(!s.log.some((e) => e.at === clock.switched), "the demo makes the switch to work");
  assert.deepEqual([s.warm.from, s.warm.to], [7 * 60, 23 * 60]);
  assert.equal(menuBarTitle(s), "personal 73%");
});

const NOW = clock.menuBar;
const session = (percent: number, resetsAt: number | null = NOW + 2 * HOUR): Limit => ({
  percent,
  resetsAt,
  lengthSeconds: 5 * HOUR,
});
const weekly = (percent: number): Limit => ({
  percent,
  resetsAt: NOW + 3 * DAY,
  lengthSeconds: WEEK,
});
const scoped = (scope: string, percent: number): Limit => ({ ...weekly(percent), scope });
const row = (label: string, limits: Limit[]): Account => ({
  id: label,
  tool: "claude",
  label,
  email: `${label}@example.com`,
  plan: "Ultra",
  limits,
});
const workAt = (percent: number) => row("work", [session(percent), weekly(20)]);
const spare = () => row("spare", [session(10), weekly(30)]);

// autoswitch.rs's tests' world: work in use, read now, among `rows`.
function rows(...claude: Account[]): State {
  const s = start();
  s.readAt = NOW;
  s.accounts = [...claude, ...s.accounts.filter((a) => a.tool !== "claude")];
  s.inUse.claude = "work";
  return s;
}
const to = (d: Decision) => (d.decided === "switch" ? d.to.label : null);

test("independent weekly thresholds leave 93% alone and accept a weekly alternative below 99%", () => {
  const current = row("work", [session(20), weekly(93)]);
  assert.equal(decide(rows(current, spare()), 93, "most-left", 99).decided, "below");
  const alternative = row("spare", [session(10), weekly(97)]);
  assert.equal(to(decide(rows(workAt(93), alternative), 93, "most-left", 99)), "spare");
  assert.equal(
    to(decide(rows(row("work", [session(20), weekly(98.5)]), spare()), 93, "most-left", 99)),
    "spare",
  );
});

test("weekly off suppresses weekly triggers but excludes an actually exhausted replacement", () => {
  assert.equal(
    decide(rows(row("work", [session(20), weekly(100)]), spare()), 93, "most-left", null).decided,
    "below",
  );
  assert.equal(
    to(decide(rows(workAt(93), row("spare", [session(10), weekly(99.9)])), 93, "most-left", null)),
    "spare",
  );
  assert.equal(
    decide(rows(workAt(93), row("spare", [session(10), weekly(100)])), 93, "most-left", null)
      .decided,
    "hold",
  );
});

test("a_limit_below_the_share_is_left_alone_and_one_at_it_switches", () => {
  answersTo(autoswitch, "a_limit_below_the_share_is_left_alone_and_one_at_it_switches");
  const below = decide(rows(workAt(94.4), spare()), 95);
  assert.equal(below.decided, "below");
  assert.equal(below.decided === "below" && below.nearest?.percent, 94.4);
  const at = decide(rows(workAt(95), spare()), 95);
  assert.equal(to(at), "spare");
  assert.equal(at.decided === "switch" && at.limit?.lengthSeconds, 5 * HOUR);
  assert.equal(to(decide(rows(workAt(94.5), spare()), 95)), "spare", "drawn at 95%");
});

test("an_account_with_any_limit_at_the_share_is_no_place_to_go", () => {
  answersTo(autoswitch, "an_account_with_any_limit_at_the_share_is_no_place_to_go");
  const full = () => row("spare", [session(0), weekly(95)]);
  const none = decide(rows(workAt(96), full()), 95);
  assert.equal(none.decided === "hold" && none.why.code, "no_room");
  const roomy = row("roomy", [session(60), weekly(10)]);
  assert.equal(to(decide(rows(workAt(96), full(), roomy), 95)), "roomy");
});

test("the_account_with_most_room_in_that_limit_is_chosen_then_the_least_full", () => {
  answersTo(autoswitch, "the_account_with_most_room_in_that_limit_is_chosen_then_the_least_full");
  const less = () => row("less", [session(50), weekly(10)]);
  const more = row("more", [session(20), weekly(80)]);
  assert.equal(to(decide(rows(workAt(96), less(), more), 95)), "more");
  const tie = row("tie", [session(50), weekly(5)]);
  assert.equal(to(decide(rows(workAt(96), less(), tie), 95)), "tie");
  const same = row("same", [session(50), weekly(10)]);
  assert.equal(to(decide(rows(workAt(96), less(), same), 95)), "less", "the first of two alike");
});

test("an_account_without_a_weekly_limit_for_all_models_is_chosen_first", () => {
  answersTo(autoswitch, "an_account_without_a_weekly_limit_for_all_models_is_chosen_first");
  const seat = (label: string, used: number) => row(label, [session(used), scoped("Fable", 0)]);
  const max = () => row("max", [session(0), weekly(10)]);
  assert.equal(to(decide(rows(workAt(96), max(), seat("seat", 90)), 95)), "seat");
  assert.equal(
    to(decide(rows(workAt(96), max(), seat("seat", 90), seat("fresher", 40)), 95)),
    "fresher",
  );
});

test("an_account_just_put_in_use_is_left_to_settle", () => {
  answersTo(autoswitch, "an_account_just_put_in_use_is_left_to_settle");
  const s = rows(workAt(96), spare());
  s.lastUsedAt.work = NOW - SETTLING_SECONDS + 1;
  const held = decide(s, 95);
  assert.deepEqual(held.decided === "hold" && held.why, { code: "settling", until: NOW + 1 });
  s.lastUsedAt.work = NOW - SETTLING_SECONDS;
  assert.equal(to(decide(s, 95)), "spare");
});

test("a_limit_switched_away_from_is_switched_away_from_again_in_its_next_window", () => {
  answersTo(
    autoswitch,
    "a_limit_switched_away_from_is_switched_away_from_again_in_its_next_window",
  );
  const s = rows(workAt(96), spare());
  s.ledger["claude/work/session/"] = NOW + 2 * HOUR;
  const again = decide(s, 95);
  assert.equal(again.decided === "hold" && again.why.code, "already_switched");
  s.accounts[0].limits[0].resetsAt = NOW + 3 * HOUR;
  assert.equal(to(decide(s, 95)), "spare");
});

const order = core("usage/order.rs");
// a week `percent` used resetting `days` from now, and an account with its five hours at `session`
const week = (percent: number, days: number): Limit => ({
  percent,
  resetsAt: NOW + days * DAY,
  lengthSeconds: WEEK,
});
const weeks = (label: string, used: number, days: number) =>
  row(label, [session(used), week(40, days)]);
const seat = (label: string, used: number) => row(label, [session(used), scoped("Fable", 0)]);
const fresh = (theirs: Account, mine: Account, now = NOW, readAt = NOW) =>
  resetsFirst(theirs.limits, mine.limits, true, 95, now, readAt);

test("a_week_that_resets_a_minute_sooner_comes_first_and_59_seconds_do_not", () => {
  answersTo(order, "a_week_that_resets_a_minute_sooner_comes_first_and_59_seconds_do_not");
  const later = NOW + DAY;
  assert.ok(comesBefore(later - 60, later));
  assert.ok(!comesBefore(later - 59, later));
  assert.ok(comesBefore("free", later) && comesBefore("free", "unknown"));
  assert.ok(!comesBefore("free", "free"), "two seats lose alike");
  assert.ok(!comesBefore(NOW, "unknown") && !comesBefore("unknown", later));
  assert.ok(!comesBefore(later, "free"));
  assert.equal(weekOf([session(0), week(40, -1)], true, NOW), "unknown", "a reset gone by");
  assert.equal(weekOf([session(0)], false, NOW), "unknown", "it may have one");
  assert.equal(weekOf([scoped("Fable", 10)], true, NOW), "free");
});

test("most_left_keeps_the_most_room_and_resets_soonest_the_sooner_week", () => {
  answersTo(order, "most_left_keeps_the_most_room_and_resets_soonest_the_sooner_week");
  answersTo(order, "a_seat_comes_first_in_either_order_and_an_unknown_week_last");
  const limit = session(96, NOW + HOUR);
  const roomOf = (a: Account) => room(a.limits, true, [limit], limit, 95, NOW)!;
  const candidates = (...accounts: Account[]): [string, ReturnType<typeof roomOf>][] =>
    accounts.map((a) => [a.label, roomOf(a)]);
  const two = candidates(weeks("soon", 60, 1), weeks("roomy", 10, 5));
  assert.equal(preferred("most-left", two)![0], "roomy");
  assert.equal(preferred("resets-soonest", two)![0], "soon");
  const unread = row("unread", [session(0), { ...week(40, 1), resetsAt: null }]);
  const all = candidates(unread, weeks("soon", 50, 1), seat("seat", 80));
  for (const by of ["most-left", "resets-soonest"] as const)
    assert.equal(preferred(by, all)![0], "seat");
  assert.equal(preferred("resets-soonest", all.slice(0, 2))![0], "soon");
  assert.equal(preferred("most-left", all.slice(0, 2))![0], "unread", "room alone");
});

test("resets_first_needs_a_sooner_week_room_and_as_much_five_hour_room", () => {
  answersTo(order, "resets_first_needs_a_sooner_week_room_and_as_much_five_hour_room");
  answersTo(order, "a_seat_resets_first_from_a_week_and_never_from_another_seat");
  answersTo(order, "resets_first_wants_a_reading_anthropic_gave_lately");
  answersTo(order, "an_account_read_less_often_is_as_fresh_as_its_own_wait_between_reads");
  assert.ok(order.includes("const FRESH: i64 = budget::UNREACHABLE_MOST;"));
  assert.ok(core("usage/budget.rs").includes(`pub(super) const UNREACHABLE_MOST: i64 = ${FRESH};`));
  const mine = weeks("work", 30, 5);
  assert.ok(fresh(weeks("soon", 30, 1), mine));
  assert.equal(fresh(weeks("soon", 31, 1), mine), null, "less five-hour room");
  assert.equal(fresh(weeks("soon", 0, 5), mine), null, "the same week");
  assert.equal(fresh(row("full", [session(0), week(95, 1)]), mine), null, "no room");
  assert.ok(fresh(seat("seat", 10), weeks("work", 30, 1)));
  assert.equal(fresh(seat("seat", 0), seat("work", 30)), null);
  assert.equal(fresh(weeks("soon", 0, 1), seat("work", 30)), null);
  const reset = row("soon", [session(80, NOW - 60), week(40, 1)]);
  assert.ok(fresh(reset, mine), "a five-hour limit that reset counts as unused");
  const most = 180 + FRESH;
  assert.equal(fresh(weeks("soon", 0, 1), mine, NOW, NOW - most - 1), null);
  assert.ok(fresh(weeks("soon", 0, 1), mine, NOW, NOW - most));
  const ultra = row("ultra", [week(40, 1)]);
  assert.ok(fresh(ultra, mine, NOW, NOW - 6048 - FRESH), "its own wait between reads");
  assert.equal(fresh(ultra, mine, NOW, NOW - 6048 - FRESH - 1), null);
});

const early = (d: Decision) => (d.decided === "switch" && d.limit === null ? d : null);

// autoswitch.rs `Ledger::brought`: only an account Pitboard put in use is moved away from early
const byPitboard = (s: State, id = "work", at = NOW - 3 * HOUR) => {
  s.lastUsedAt[id] = at;
  s.arrived = { id, at };
  return s;
};

test("no_early_move_leaves_an_account_a_person_put_in_use", () => {
  answersTo(autoswitch, "no_early_move_leaves_an_account_a_person_put_in_use");
  answersTo(core("switch/auto.rs"), "a_person_who_picks_an_account_is_not_moved_before_the_share");
  const s = rows(weeks("work", 30, 5), weeks("soon", 0, 1));
  s.lastUsedAt.work = NOW - 3 * HOUR;
  assert.equal(decide(s, 95, "resets-soonest").decided, "below");
  byPitboard(s);
  assert.equal(to(decide(s, 95, "resets-soonest")), "soon");
  s.lastUsedAt.work = NOW - 2 * HOUR;
  assert.equal(decide(s, 95, "resets-soonest").decided, "below", "a person's pick since");
});

test("an_account_pitboard_put_back_is_left_again_at_the_share", () => {
  answersTo(autoswitch, "an_account_pitboard_put_back_is_left_again_at_the_share");
  answersTo(
    autoswitch,
    "a_limit_left_stands_where_a_person_put_the_account_back_after_pitboard_did",
  );
  answersTo(
    core("switch/auto.rs"),
    "an_account_pitboard_brought_back_is_left_again_through_the_switch",
  );
  reset();
  setChoice("switch");
  reading({ "claude/personal": [session(96, NOW + HOUR), weekly(40)] });
  refresh();
  assert.equal(model.get().inUse.claude, "work");
  advance(model.get().now + SETTLING_SECONDS);
  reading({
    "claude/personal": [session(10, NOW + HOUR), weekly(40)],
    "claude/work": [session(96, NOW + HOUR), weekly(40)],
  });
  refresh();
  assert.equal(model.get().inUse.claude, "personal", "brought back");
  advance(model.get().now + SETTLING_SECONDS);
  reading({
    "claude/personal": [session(96, NOW + HOUR), weekly(40)],
    "claude/work": [session(10, NOW + HOUR), weekly(40)],
  });
  refresh();
  assert.equal(model.get().inUse.claude, "work", "left again");
});

test("an_account_pitboard_put_in_use_settles_until_anthropic_answers_about_it", () => {
  answersTo(autoswitch, "an_account_pitboard_put_in_use_settles_until_anthropic_answers_about_it");
  const s = byPitboard(rows(workAt(100), spare()), "work", NOW - 60);
  s.readAt = NOW - 60;
  assert.equal(decide(s, 95).decided, "hold");
  s.readAt = NOW - 59;
  assert.equal(to(decide(s, 95)), "spare");
  s.arrived = null;
  assert.equal(decide(s, 95).decided, "hold", "a person's pick settles for the five minutes");
});

test("under_resets_soonest_an_account_whose_week_resets_sooner_is_moved_to_below_the_share", () => {
  answersTo(
    autoswitch,
    "under_resets_soonest_an_account_whose_week_resets_sooner_is_moved_to_below_the_share",
  );
  const s = byPitboard(rows(weeks("work", 30, 5), weeks("later", 0, 3), weeks("soon", 10, 1)));
  const moved = early(decide(s, 95, "resets-soonest"));
  assert.equal(moved?.to.label, "soon");
  assert.deepEqual(moved?.first, { to: NOW + DAY, from: NOW + 5 * DAY });
  assert.equal(decide(s, 95).decided, "below", "most left waits for the share");
});

test("an_account_with_less_five_hour_room_is_passed_for_the_next_that_resets_first", () => {
  answersTo(
    autoswitch,
    "an_account_with_less_five_hour_room_is_passed_for_the_next_that_resets_first",
  );
  const s = byPitboard(rows(weeks("work", 30, 5), weeks("soon", 50, 1), weeks("next", 0, 3)));
  assert.equal(to(decide(s, 95, "resets-soonest")), "next");
  const only = byPitboard(rows(weeks("work", 30, 5), weeks("soon", 50, 1)));
  assert.equal(decide(only, 95, "resets-soonest").decided, "below");
});

test("a_team_seat_is_moved_to_early_from_a_weekly_account_and_never_from_another_seat", () => {
  answersTo(
    autoswitch,
    "a_team_seat_is_moved_to_early_from_a_weekly_account_and_never_from_another_seat",
  );
  const s = byPitboard(rows(weeks("work", 30, 1), weeks("soon", 0, 0), seat("seat", 20)));
  const moved = early(decide(s, 95, "resets-soonest"));
  assert.equal(moved?.to.label, "seat");
  assert.deepEqual(moved?.first, { to: "free", from: NOW + DAY });
  const seats = byPitboard(rows(seat("work", 30), seat("other", 0)));
  assert.equal(decide(seats, 95, "resets-soonest").decided, "below");
});

test("at_the_share_resets_soonest_chooses_the_week_that_resets_first", () => {
  answersTo(autoswitch, "at_the_share_resets_soonest_chooses_the_week_that_resets_first");
  const s = rows(
    row("work", [session(96), week(20, 5)]),
    weeks("roomy", 0, 6),
    weeks("soon", 60, 2),
  );
  assert.equal(to(decide(s, 95)), "roomy");
  const at = decide(s, 95, "resets-soonest");
  assert.equal(to(at), "soon");
  assert.ok(at.decided === "switch" && at.limit, "away from the limit");
});

test("an_early_move_waits_while_the_account_in_use_settles", () => {
  answersTo(autoswitch, "an_early_move_waits_while_the_account_in_use_settles");
  answersTo(autoswitch, "codex_is_never_moved_to_early");
  const s = byPitboard(rows(weeks("work", 30, 5), weeks("soon", 0, 1)), "work", NOW - 60);
  assert.equal(decide(s, 95, "resets-soonest").decided, "below");
  s.now = NOW + 240;
  assert.equal(to(decide(s, 95, "resets-soonest")), "soon");
});

test("an_account_moved_to_early_is_not_again_until_it_meets_a_limit_or_its_week_resets", () => {
  answersTo(
    autoswitch,
    "an_account_moved_to_early_is_not_again_until_it_meets_a_limit_or_its_week_resets",
  );
  assert.ok(core("switch/auto.rs").includes("let met = at_a_limit && ledger.met_a_limit(&id);"));
  const s = byPitboard(rows(weeks("work", 30, 5), weeks("soon", 0, 1)));
  s.early.soon = { week: NOW + DAY, at: NOW - 600 };
  assert.equal(decide(s, 95, "resets-soonest").decided, "below");
  s.early.soon = { week: NOW - 6 * DAY, at: NOW - 7 * DAY };
  assert.equal(to(decide(s, 95, "resets-soonest")), "soon", "an earlier week's");
  delete s.early.soon;
  assert.equal(to(decide(s, 95, "resets-soonest")), "soon", "once it met a limit");
});

// The page's own state, with the limits of the Claude Code accounts set.
function reading(limits: Record<string, Limit[]>) {
  const s = model.get();
  model.set({
    ...s,
    accounts: s.accounts.map((a) =>
      a.tool !== "desktop" && limits[`${a.tool}/${a.label}`]
        ? { ...a, limits: limits[`${a.tool}/${a.label}`] }
        : a,
    ),
  });
}
// personal, in use on the page, as the automatic switch put it there
function personalByPitboard() {
  const s = model.get();
  const id = s.accounts.find((a) => a.tool === "claude" && a.label === "personal")!.id;
  model.set(byPitboard(structuredClone(s), id, s.now - 3 * HOUR));
}
// each notification as macOS titles it, and the account its button switches to
const posted = () =>
  model.get().posted.map((p) => [p.title.macos, p.subtitle, p.body, p.button?.label ?? null]);

test("a_limit_at_the_share_is_notified_once_before_it_runs_out", () => {
  answersTo(advising, "a_limit_at_the_share_is_notified_once_before_it_runs_out");
  reset();
  reading({ "claude/personal": [session(94), weekly(20)] });
  refresh();
  assert.deepEqual(posted(), [], "below the share");
  reading({ "claude/personal": [session(96), weekly(20)] });
  refresh();
  const once = [
    [
      "5-Hour Limit Almost Reached",
      "Claude Code",
      "personal has used 96%. work has used 12%.",
      "work",
    ],
  ];
  assert.deepEqual(posted(), once);
  const [heads] = model.get().posted;
  assert.equal(heads.title.windows, "5-hour limit almost reached");
  assert.deepEqual(heads.button?.title, {
    macos: "Switch",
    windows: "Switch to work",
    gnome: "Switch to work",
  });
  assert.deepEqual(model.get().advice, [], "the window offers it at 100%");
  reading({ "claude/personal": [session(100), weekly(20)] });
  refresh();
  assert.deepEqual(posted(), once, "one limit, one notification");
  assert.deepEqual(
    model.get().advice.map((a) => a.instead),
    ["work"],
  );
});

test("a_limit_at_the_share_with_nowhere_to_go_says_when_it_resets", () => {
  answersTo(advising, "a_limit_at_the_share_with_nowhere_to_go_says_when_it_resets");
  reset();
  assert.equal(forget("claude", "work"), "ok");
  reading({ "claude/personal": [session(97, NOW + HOUR + 5 * MINUTE)] });
  refresh();
  assert.deepEqual(posted(), [
    [
      "5-Hour Limit Almost Reached",
      "Claude Code",
      "personal has used 97%. Resets in 1h 05m.",
      null,
    ],
  ]);
});

test("an_account_past_the_share_is_not_offered_at_the_share", () => {
  answersTo(advising, "an_account_past_the_share_is_not_offered_at_the_share");
  reset();
  reading({
    "claude/personal": [session(96, NOW + HOUR + 5 * MINUTE)],
    "claude/work": [session(98, NOW + 2 * HOUR + 30 * MINUTE)],
  });
  refresh();
  assert.deepEqual(posted(), [
    [
      "5-Hour Limit Almost Reached",
      "Claude Code",
      "personal has used 96%. Resets in 1h 05m.",
      null,
    ],
  ]);
});

test("do_nothing_notifies_nothing", () => {
  answersTo(advising, "do_nothing_notifies_nothing");
  reset();
  setChoice("nothing");
  reading({ "claude/personal": [session(100), weekly(20)] });
  refresh();
  assert.deepEqual(posted(), []);
  assert.deepEqual(
    model.get().advice.map((a) => a.instead),
    ["work"],
  );
});

test("switch_notifies_of_codex_alone, and Codex Plus has no room against Pro's weekly limit", () => {
  answersTo(advising, "switch_notifies_of_codex_alone");
  assert.ok(core("provider/codex/api.rs").includes("lists_every_limit: false,"));
  assert.ok(core("usage/order.rs").includes("if !theirs.lists_every_limit {"));
  reset();
  setChoice("switch");
  reading({
    "claude/personal": [session(97), weekly(20)],
    "codex/main": [{ ...weekly(97), resetsAt: NOW + 5 * DAY + 18 * HOUR }],
  });
  refresh();
  const atLimit = model.get().posted.filter((p) => p.subtitle === "Codex");
  assert.deepEqual(
    atLimit.map((p) => [p.title.macos, p.subtitle, p.body, p.button]),
    [["Weekly Limit Almost Reached", "Codex", "main has used 97%. Resets in 5d 18h.", null]],
  );
  assert.equal(model.get().inUse.claude, "work", "Claude Code was switched instead");
  assert.ok(model.get().posted.some((p) => p.title.macos === "Switched to work"));
});

// The page's world under Resets Soonest: personal in use, its week resetting after work's.
const worldWeeks = () => {
  const s = start();
  const [personal, work] = ["personal", "work"].map(
    (label) => s.accounts.find((a) => a.label === label)!.limits[1].resetsAt!,
  );
  return { personal, work };
};

test("an_account_whose_week_resets_first_is_told_of_once_for_that_week", () => {
  answersTo(advising, "an_account_whose_week_resets_first_is_told_of_once_for_that_week");
  const { work } = worldWeeks();
  reset();
  setOrder("resets-soonest");
  const told = [
    [
      "Another Account Resets First",
      "Claude Code",
      "work’s week resets before personal’s. It has used 12% of its 5-hour limit.",
      "work",
    ],
  ];
  assert.deepEqual(posted(), told);
  const [notice] = model.get().posted;
  assert.equal(notice.id, `claude/work/first/-${work}`);
  assert.equal(notice.title.windows, "Another account resets first");
  assert.equal(notice.opens, "accounts");
  assert.ok(ffi("present/notices.rs").includes('format!("{}-{}", first.key_of(), first.week),'));
  refresh();
  assert.deepEqual(posted(), told, "once for that week");
  assert.deepEqual(model.get().advice, [], "nothing ran out");
  // at another reset of its week it is told of again
  reading({ "claude/work": [session(12), { ...weekly(40), resetsAt: work - DAY }] });
  refresh();
  assert.equal(posted().length, 2);
  for (const [choice, by] of [
    ["notify", "most-left"],
    ["nothing", "resets-soonest"],
  ] as const) {
    reset();
    setChoice(choice);
    setOrder(by);
    refresh();
    assert.deepEqual(posted(), [], `${choice} ${by}`);
  }
});

test("a_seat_is_told_of_as_losing_what_it_leaves_unused", () => {
  answersTo(advising, "a_seat_is_told_of_as_losing_what_it_leaves_unused");
  answersTo(advising, "a_seat_is_not_told_of_while_no_week_is_known");
  const { personal } = worldWeeks();
  reset();
  reading({ "claude/work": [session(10), scoped("Fable", 0)] });
  setOrder("resets-soonest");
  assert.deepEqual(posted(), [
    [
      "Another Account Resets First",
      "Claude Code",
      "work has no weekly limit, so what it leaves unused is lost at each 5-hour reset. It has used 10% of its 5-hour limit.",
      "work",
    ],
  ]);
  assert.equal(model.get().posted[0].id, `claude/work/first/-${personal}`, "the week in use");
  reset();
  reading({
    "claude/personal": [session(30), { ...weekly(40), resetsAt: null }],
    "claude/work": [session(10)],
  });
  setOrder("resets-soonest");
  assert.deepEqual(posted(), [], "no week known");
});

test("under_switch_only_codex_is_told_its_week_resets_first", () => {
  answersTo(advising, "under_switch_only_codex_is_told_its_week_resets_first");
  reset();
  reading({ "codex/spare": [{ ...weekly(10), resetsAt: NOW + DAY }] });
  setChoice("switch");
  setOrder("resets-soonest");
  const codex = model.get().posted.filter((p) => p.subtitle === "Codex");
  assert.deepEqual(
    codex.map((p) => [p.title.windows, p.body]),
    [
      [
        "Another account resets first",
        "spare’s week resets before main’s. It has used 0% of its 5-hour limit.",
      ],
    ],
  );
  assert.ok(
    !model
      .get()
      .posted.some(
        (p) => p.title.macos === "Another Account Resets First" && p.subtitle === "Claude Code",
      ),
  );
});

test("resets_soonest_offers_the_account_whose_week_resets_first", () => {
  answersTo(advising, "resets_soonest_offers_the_account_whose_week_resets_first");
  for (const [by, offered] of [
    ["most-left", "roomy"],
    ["resets-soonest", "soon"],
  ] as const) {
    reset();
    setChoice("nothing");
    setOrder(by);
    add("claude");
    add("claude");
    refresh();
    const [, , roomy, soon] = model.get().accounts.filter((a) => a.tool === "claude");
    rename("claude", roomy.label, "roomy");
    rename("claude", soon.label, "soon");
    reading({
      "claude/personal": [session(100), { ...weekly(20), resetsAt: NOW + 5 * DAY }],
      "claude/work": [session(0), { ...weekly(40), resetsAt: NOW + 6 * DAY }],
      "claude/roomy": [session(0), { ...weekly(10), resetsAt: NOW + 4 * DAY }],
      "claude/soon": [session(50), { ...weekly(40), resetsAt: NOW + DAY }],
    });
    refresh();
    assert.deepEqual(
      model.get().advice.map((a) => a.instead),
      [offered],
      by,
    );
  }
});

test("an_early_switch_is_asked_for_in_the_order_and_said_by_the_week_that_resets_first", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  answersTo(
    ffi("model/automatic.rs"),
    "an_early_switch_is_asked_for_in_the_order_and_said_by_the_week_that_resets_first",
  );
  answersTo(core("switch/auto.rs"), "a_person_who_switches_back_after_an_early_move_is_left_there");
  const { work, personal } = worldWeeks();
  reset();
  setOrder("resets-soonest");
  personalByPitboard();
  setChoice("switch");
  const s = model.get();
  assert.equal(s.inUse.claude, "work", "moved before the share");
  assert.deepEqual(posted().at(-1), [
    "Switched to work",
    "Claude Code",
    "work’s week resets before personal’s. Sessions already running follow within 33 seconds.",
    "personal",
  ]);
  assert.equal(
    autoStandingSaid(s.autoStanding!, s.now),
    "Switched Claude Code from personal to work: work’s week resets at Fri 01:00, before personal’s at Mon 14:50.",
  );
  assert.deepEqual(s.lastSwitch.claude?.back, { resetsAt: null }, "no limit to reset");
  assert.deepEqual(s.early, { work: { week: work, at: NOW } });
  assert.ok(personal > work);
  assert.equal(s.log.at(-1)?.verb, "auto-switch");
  // put back, personal stays: work was moved to once this week
  advance(NOW + SETTLING_SECONDS);
  switchBackFromApp("macos");
  t.mock.timers.tick(TAKES_MS.switch.macos);
  assert.equal(model.get().inUse.claude, "personal");
  advance(model.get().now + 2 * SETTLING_SECONDS);
  assert.equal(model.get().inUse.claude, "personal");
  assert.equal(model.get().autoStanding?.came, "watching");
});

test("an_account_left_at_a_limit_is_moved_back_to_before_the_share_once_it_resets", () => {
  answersTo(
    core("switch/auto.rs"),
    "an_account_left_at_a_limit_is_moved_back_to_before_the_share_once_it_resets",
  );
  reset();
  setOrder("resets-soonest");
  personalByPitboard();
  setChoice("switch");
  assert.equal(model.get().inUse.claude, "work");
  advance(NOW + SETTLING_SECONDS);
  // work at its five-hour limit is left, and that reopens it to a move before the share
  reading({ "claude/work": [session(96, NOW + HOUR), weekly(40)] });
  refresh();
  assert.equal(model.get().inUse.claude, "personal");
  assert.deepEqual(model.get().early, {});
  advance(model.get().now + SETTLING_SECONDS);
  reading({ "claude/work": [session(0, NOW + 3 * HOUR), weekly(40)] });
  refresh();
  assert.equal(model.get().inUse.claude, "work", "moved back to");
});

// These older scenarios set one policy for both periods before a single decision pass.
function uniformShare(share: number) {
  const s = model.get();
  model.set({ ...s, preferences: { ...s.preferences, weeklyShare: share } });
  setShare(share);
}

test("one limit of each tool is notified a pass, the 5-hour first, the weekly at the next read", () => {
  reset();
  uniformShare(50);
  assert.deepEqual(posted(), [
    [
      "5-Hour Limit Almost Reached",
      "Claude Code",
      "personal has used 59%. work has used 12%.",
      "work",
    ],
  ]);
  advance(model.get().readAt + READ_EVERY_SECONDS);
  assert.deepEqual(posted().at(-1), [
    "Weekly Limit Almost Reached",
    "Claude Code",
    "personal has used 73%. work has used 40%.",
    "work",
  ]);
  advance(model.get().readAt + READ_EVERY_SECONDS);
  assert.equal(posted().length, 2);
});

test("Pitboard switches by itself only once the account has settled, then never back", () => {
  reset();
  assert.equal(use("claude", "work"), "ok");
  advance(NOW + 2);
  assert.equal(use("claude", "personal"), "ok");
  const putBack = model.get().now;
  setChoice("switch");
  uniformShare(50);
  const s = model.get();
  assert.equal(s.inUse.claude, "personal");
  assert.deepEqual(posted().at(-1), [
    "Automatic Switch Skipped",
    "Claude Code",
    "personal has used 73% of its weekly limit. The account was put in use less than 5 minutes ago.",
    null,
  ]);
  assert.equal(
    autoStandingSaid(s.autoStanding!, s.now),
    `personal has used 73% of its weekly limit. Pitboard is not switching: the account was put in use less than 5 minutes ago. It decides again at ${hm(putBack + SETTLING_SECONDS)}.`,
  );
  const told = model.get().posted.length;
  advance(putBack + SETTLING_SECONDS - 1);
  assert.equal(model.get().inUse.claude, "personal");
  assert.equal(model.get().posted.length, told, "said once");
  advance(putBack + SETTLING_SECONDS + DECIDE_EVERY_SECONDS);
  const after = model.get();
  assert.equal(after.inUse.claude, "work");
  assert.deepEqual(posted().at(-1), [
    "Switched to work",
    "Claude Code",
    "personal has used 73% of its weekly limit. Sessions already running follow within 33 seconds.",
    "personal",
  ]);
  assert.deepEqual(after.posted.at(-1)?.button?.title, {
    macos: "Switch Back",
    windows: "Switch back",
    gnome: "Switch Back",
  });
  assert.deepEqual(
    after.log.slice(-1).map((e) => [e.caller, e.verb, e.subject, e.outcome]),
    [["app", "auto-switch", "work", "ok"]],
  );
  advance(after.now + DECIDE_EVERY_SECONDS);
  assert.equal(
    autoStandingSaid(model.get().autoStanding!, model.get().now),
    `Watching work: 40% of its weekly limit, as of ${hm(model.get().readAt)}.`,
  );
});

test("Switch Back goes back to the account a switch by itself left, and nothing says Claude Code was not switched for that limit until it resets", (t) => {
  const automatic = ffi("model/automatic.rs");
  answersTo(automatic, "switch_back_switches_to_the_account_left");
  answersTo(
    automatic,
    "after_switch_back_nothing_says_claude_code_was_not_switched_until_the_limit_resets",
  );
  t.mock.timers.enable({ apis: ["setTimeout"] });
  reset();
  assert.equal(use("claude", "work"), "ok");
  advance(NOW + 2);
  assert.equal(use("claude", "personal"), "ok");
  setChoice("switch");
  uniformShare(50);
  advance(model.get().now + SETTLING_SECONDS + DECIDE_EVERY_SECONDS);
  assert.equal(model.get().inUse.claude, "work", "switched for personal's weekly limit");
  const weeklyResets = model.get().accounts.find((a) => a.label === "personal")!.limits[1].resetsAt;
  assert.deepEqual(model.get().lastSwitch.claude?.back, { resetsAt: weeklyResets });
  const told = model.get().posted.length;
  switchBackFromApp("macos");
  t.mock.timers.tick(TAKES_MS.switch.macos);
  assert.equal(model.get().inUse.claude, "personal");
  assert.deepEqual(model.get().switchedBack, { from: "personal", until: weeklyResets });
  assert.equal(model.get().lastSwitch.claude?.back, undefined, "a switch asked for offers none");
  // the account just put back in use settles, said under the setting alone
  advance(model.get().now + DECIDE_EVERY_SECONDS);
  assert.match(
    autoStandingSaid(model.get().autoStanding!, model.get().now),
    /less than 5 minutes ago/,
  );
  // and the weekly limit it was switched away from
  uniformShare(70);
  assert.match(
    autoStandingSaid(model.get().autoStanding!, model.get().now),
    /switched away from once already/,
  );
  assert.equal(model.get().posted.length, told);
  assert.equal(model.get().inUse.claude, "personal");
});

test("a switch is the app's change: the notice counts down, the log and every figure follow", () => {
  reset();
  use("claude", "work");
  const s = model.get();
  assert.deepEqual(s.lastSwitch.claude, {
    from: "personal",
    to: "work",
    at: NOW,
    followsAt: NOW + ADOPTION_CEILING_SECONDS,
  });
  assert.equal(countdown(s.lastSwitch.claude!.followsAt!, s.now), "0:33");
  assert.equal(countdown(NOW + 2 * HOUR + 5, NOW), "2:00:05");
  assert.equal(countdown(NOW - 5, NOW), "0:00");
  assert.deepEqual(
    s.log.slice(-1).map((e) => [e.caller, e.verb, e.subject, e.outcome]),
    [["app", "use", "work", "ok"]],
  );
  assert.equal(menuBarTitle(s), "work 40%");
  assert.equal(use("claude", "work", "cli"), "already_active");
  assert.equal(use("codex", "nobody", "cli"), "account_unknown");
  assert.deepEqual(
    model
      .get()
      .log.slice(-2)
      .map((e) => [e.caller, e.subject, e.outcome]),
    [
      ["cli", "work", "already_active"],
      ["cli", "codex/nobody", "account_unknown"],
    ],
  );
});

test("a name is one word without a slash, and a tool's two accounts never share one", () => {
  const label = core("label.rs");
  assert.ok(label.includes("if name.is_empty() {"));
  assert.ok(label.includes("name.chars().any(|c| c.is_whitespace() || c.is_control())"));
  assert.ok(label.includes("} else if name.contains(SEPARATOR) {"));
  assert.deepEqual(["", "a b", "tab\there", "a/b", "<b>x&y"].map(nameProblem), [
    "empty",
    "not_one_word",
    "not_one_word",
    "separator",
    null,
  ]);
  reset();
  assert.equal(rename("claude", "work", "personal"), "label_taken");
  assert.equal(rename("claude", "work", "a b"), "invalid_label");
  assert.equal(rename("claude", "personal", "<b>x&y"), "ok");
  const s = model.get();
  assert.equal(s.inUse.claude, "<b>x&y", "the account in use keeps being in use under its name");
  assert.ok(plainText(statusLine(s)).startsWith("<b>x&y "));
  assert.equal(rename("codex", "main", "work"), "ok", "another tool's name is free");
});

test("forgetting is refused for the account in use, and takes the rest out of every list", () => {
  reset();
  assert.equal(forget("claude", "personal"), "cannot_forget_active_account");
  assert.equal(forget("claude", "work"), "ok");
  const s = model.get();
  assert.ok(!s.accounts.some((a) => a.label === "work" && a.tool === "claude"));
  assert.deepEqual(s.windowsOpen, []);
  assert.deepEqual(
    s.log.slice(-2).map((e) => [e.verb, e.subject, e.outcome]),
    [
      ["forget", "personal", "cannot_forget_active_account"],
      ["forget", "work", "ok"],
    ],
  );
});

test("a simulated add signs in first, under a name from the email, and reads nothing until the next read, which finds nothing used", () => {
  reset();
  assert.equal(add("claude", "app"), "travel");
  let travel = model.get().accounts.find((a) => a.label === "travel")!;
  assert.equal(travel.email, "dana@travel.example");
  assert.equal(travel.plan, "Ultra");
  assert.deepEqual(model.get().naming, {
    tool: "claude",
    label: "travel",
    email: "dana@travel.example",
  });
  named();
  assert.equal(model.get().naming, null, "Done or Cancel keeps the name");
  assert.equal(menuLine(travel, model.get()), "dana@travel.example");
  advance(model.get().readAt + READ_EVERY_SECONDS);
  travel = model.get().accounts.find((a) => a.label === "travel")!;
  assert.deepEqual(
    travel.limits.map((l) => limitRow(l, model.get())).map((r) => [r.short, r.figure, r.resets]),
    [
      ["5-hour", "0%", ""],
      ["Weekly", "0%", "Resets Tue 20:55"],
    ],
  );
  assert.equal(add("desktop"), "desktop");
  assert.equal(model.get().inUse.desktop, "desktop", "Claude quits signed in to it");
  assert.equal(add("claude"), "dana2", "the next somebody's company name is taken");
});

test("a name is suggested as label.rs's a_suggested_name_is_one_word_free_in_its_tool_and_never_empty says", () => {
  const label = core("label.rs");
  const body = label
    .slice(label.indexOf("fn a_suggested_name_is_one_word_free_in_its_tool_and_never_empty()"))
    .split("#[test]")[0]
    .replace(/\s+/g, " ");
  reset();
  const s = model.get();
  const own = (tool: Tool, labels: string[]) => ({
    ...s,
    accounts: labels.map((label, i) => ({ ...s.accounts[0], id: `x${i}`, tool, label })),
  });
  const none = own("claude", []);
  for (const [tool, email, said] of [
    ["claude", "dana@acme.io", "acme"],
    ["claude", "dana@eng.acme.io", "eng"],
    ["codex", "Dana.Lee+pitboard@Gmail.com", "dana.lee"],
    ["claude", "dana@icloud.com", "dana"],
    ["claude", "dana@yahoo.co.uk", "dana"],
    ["claude", "dana@web.de", "dana"],
    ["desktop", "", "desktop"],
    ["claude", "not an address", "claude"],
  ] as const) {
    assert.ok(body.includes(`"${email}"`) && body.includes(`"${said}"`), email);
    assert.equal(suggest(none, tool, email), said, email);
  }
  for (const [labels, said] of [
    [["acme"], "dana"],
    [["acme", "dana"], "acme-2"],
    [["acme", "dana", "acme-2"], "acme-3"],
  ] as const) {
    assert.ok(body.includes(`, "${said}");`), said);
    assert.equal(suggest(own("claude", [...labels]), "claude", "dana@acme.io"), said);
  }
  assert.equal(suggest(own("codex", ["acme"]), "claude", "dana@acme.io"), "acme");
  assert.equal(suggest(own("desktop", ["desktop"]), "desktop", ""), "desktop-2");
});

test("an added Codex account says no lifetime for its parked login, as the core gives it none", () => {
  reset();
  assert.ok(
    core("provider/codex/engine.rs").includes(
      'access_token"]\n                .as_str()\n                .and_then(jwt::expires_at),\n            refresh_expires_at: None,',
    ),
  );
  assert.equal(add("codex"), "travel");
  const extra = model.get().accounts.find((a) => a.tool === "codex" && a.label === "travel")!;
  assert.equal(extra.refreshExpiresAt, undefined);
  assert.deepEqual(rowLines(extra, model.get(), null), []);
  assert.equal(add("claude"), "travel");
  const side = model.get().accounts.find((a) => a.tool === "claude" && a.label === "travel")!;
  assert.equal(side.refreshExpiresAt, model.get().now + SIGN_IN_LASTS);
});

test("signing in again gives a saved sign-in another 30 days, said only within its last three", () => {
  reset();
  signInAgain("claude", "work");
  const signedIn = model.get().now;
  advance(signedIn + 1);
  let s = model.get();
  const work = () => s.accounts.find((a) => a.label === "work")!;
  assert.equal(work().refreshExpiresAt, signedIn + SIGN_IN_LASTS);
  assert.deepEqual(rowLines(work(), s, null), []);
  s = { ...s, now: signedIn + SIGN_IN_LASTS - 2 * DAY - MINUTE };
  assert.deepEqual(rowLines(work(), s, null), ["Sign-in expires in 2 days"]);
  signInAgain("claude", "personal");
  assert.equal(model.get().newLogin.claude?.label, "personal");
});

test("warm-ups start a period as the last one resets, within the hours set", () => {
  const decided = core("duty/warm/decide.rs");
  assert.ok(decided.includes("if range.holds(until, zone) {\n            Some(until)"));
  assert.ok(decided.includes("if asked == Asked::Now {\n        return Standing::Due;"));
  reset();
  const s = model.get();
  const personal = s.accounts.find((a) => a.label === "personal")!;
  assert.equal(warmNote(s, personal), "Warms up again at 22:00");
  assert.equal(nextWarmUp(s), "Next warm-up: personal at 22:00.");
  assert.equal(warmUp("personal"), false, "Warm Up Now waits while a period runs");
  advance(clock.warmsAgain + DECIDE_EVERY_SECONDS);
  const after = model.get();
  assert.deepEqual(
    after.log.filter((e) => e.verb === "warm-up").map((e) => [hm(e.at), e.caller, e.subject]),
    [
      ["17:00", "app", "personal"],
      ["22:00", "app", "personal"],
    ],
  );
  const now = after.accounts.find((a) => a.label === "personal")!;
  assert.deepEqual(warmStanding(after, now, "by-itself"), {
    stands: "running",
    until: clock.warmsAgain + PERIOD,
    next: clock.warmsAgain + 9 * HOUR,
  });
  assert.equal(
    warmNote(after, now),
    "Has its 5-hour period running until 03:00, and warms up again at 07:00",
  );
});

test("a share is clamped to 50 to 99, and every change of it is a choice made", () => {
  assert.deepEqual([0, 49.4, 50, 77.6, 99, 120].map(clamped), [50, 50, 50, 78, 99, 99]);
  const words = catalogue.replace(/\\\n\s*/g, "");
  assert.ok(
    words.includes("Pitboard notifies you once {}, while the app is open.") &&
      words.includes("a limit of the account in use reaches {at}%"),
  );
  assert.ok(ffi("present/machine.rs").includes("let note = words::at_limit_note("));
  assert.equal(
    atLimitNote({ atLimit: "notify", share: 90, order: "most-left" }),
    "Pitboard notifies you once a limit of the account in use reaches 90%, while the app is open.",
  );
  assert.equal(atLimitNote({ atLimit: "nothing", share: 90, order: "most-left" }), null);
});

test("Use first is kept at once and says under Resets Soonest what Pitboard does before the share", () => {
  reset();
  const words = catalogue.replace(/\\\n\s*/g, "");
  const notify =
    "It also tells you when another account’s week resets sooner and that account has room.";
  const switching =
    "Before then, it switches to an account whose week resets sooner, if that account has room and as much of its 5-hour limit left.";
  for (const said of [notify, switching]) assert.ok(words.includes(said), said);
  assert.ok(words.includes('Some(first) => format!("{note} {first}"),'));
  assert.ok(words.includes("(SwitchOrder::MostLeft, _) | (_, AtLimit::Nothing) => None,"));
  const note = (atLimit: AtLimit) => atLimitNote({ ...model.get().preferences, atLimit });
  assert.ok(!note("notify")!.includes(notify));
  setOrder("resets-soonest");
  const s = model.get();
  assert.equal(s.preferences.order, "resets-soonest");
  assert.equal(s.changed, true);
  assert.equal(
    note("notify"),
    `Pitboard notifies you once a limit of the account in use reaches 95%, while the app is open. ${notify}`,
  );
  assert.equal(
    note("switch"),
    `Pitboard switches Claude Code at 95%, and its running sessions follow within about 33 seconds. ${switching}`,
  );
  assert.equal(note("nothing"), null);
  // state.rs `order_set` keeps it without making a choice of When a limit reaches
  assert.ok(ffi("model/state.rs").includes("self.preferences.set_order(order);"));
  assert.equal(s.preferences.atLimit, "notify");
  reset();
  assert.equal(model.get().preferences.order, "most-left");
});

test("Quit stops the app's reads and notifications, and Reset brings every figure back", () => {
  reset();
  quit();
  setShare(50);
  advance(NOW + HOUR);
  assert.deepEqual(model.get().posted, []);
  assert.equal(model.get().readAt, clock.read);
  reset();
  assert.deepEqual(model.get(), start());
});

test("the Linux window closes where a tray keeps Pitboard running, and Open Pitboard shows it", () => {
  reset();
  assert.equal(model.get().windowShown, true);
  closeAppWindow();
  assert.equal(model.get().windowShown, false);
  assert.equal(model.get().running, true);
  assert.equal(model.get().changed, true);
  showAppWindow();
  assert.equal(model.get().windowShown, true);
  closeAppWindow();
  reset();
  assert.equal(model.get().windowShown, true);
  assert.deepEqual(surfaces("gnome"), { statusItem: false });
  assert.deepEqual(surfaces("kde"), { statusItem: true });
});

test("a view hears each action once", () => {
  reset();
  let heard = 0;
  const stop = model.listen(() => heard++);
  use("claude", "work");
  setChoice("switch");
  stop();
  assert.equal(heard, 2);
});

// Everything the model puts into words, across every change a visitor can make: what the app
// says, and what a terminal prints, which is set in the monospaced face alone.
function everything(): { said: string[]; printed: string[] } {
  const said = new Set<string>();
  const printed = new Set<string>();
  const hear = (s: State) => {
    for (const p of s.posted)
      [...Object.values(p.title), p.subtitle ?? "", p.body]
        .concat(Object.values(p.button?.title ?? {}))
        .forEach((t) => said.add(t));
    if (s.autoStanding) said.add(autoStandingSaid(s.autoStanding, s.now));
    const note = atLimitNote(s.preferences);
    if (note) said.add(note);
    const next = nextWarmUp(s);
    if (next) said.add(next);
    said.add(menuBarTitle(s));
    barTip(s, "windows")
      .split("\n")
      .forEach((t) => said.add(t));
    for (const a of s.accounts) {
      said.add(menuLine(a, s));
      said.add(menuLine(a, s, "windows"));
      rowLines(a, s, warmNote(s, a)).forEach((n) => said.add(n));
      for (const l of a.limits) {
        const r = limitRow(l, s);
        [r.short, r.figure, r.resets, r.spoken].forEach((t) => said.add(t));
      }
    }
    for (const tool of ["claude", "codex", "desktop"] as const)
      statusLines(s, tool).forEach((l) => printed.add(plainText(l)));
    printed.add(plainText(statusLine(s)));
    for (const e of s.log) [e.verb, e.subject, e.outcome].forEach((t) => printed.add(t));
  };
  const scenes: (() => void)[] = [
    () => advance(clock.warmsAgain + DAY),
    () => {
      setChoice("switch");
      advance(NOW + 2 * HOUR);
    },
    () => {
      use("claude", "work");
      use("claude", "personal");
      setChoice("switch");
      setShare(50);
      advance(NOW + 10 * MINUTE);
    },
    () => {
      add("claude");
      use("claude", "travel");
      setChoice("switch");
      advance(NOW + 6 * MINUTE);
    },
    () => {
      setChoice("switch");
      reading({ "claude/work": [session(96), weekly(96)] });
      setShare(60);
    },
    () => {
      reading({ "claude/personal": [session(100), weekly(20)] });
      refresh();
    },
    () => {
      reading({ "codex/main": [weekly(97)] });
      refresh();
      use("codex", "spare");
    },
    () => {
      rename("claude", "work", "job");
      forget("codex", "spare");
      add("codex");
      add("desktop");
      signInAgain("desktop", "office");
      signInAgain("claude", "personal");
      warmUp("job");
      setChoice("nothing");
      setShare(99);
    },
  ];
  for (const scene of scenes) {
    reset();
    scene();
    hear(model.get());
  }
  // and each of the word functions in every variant, whether a scene reaches it or not
  const limit = session(97, NOW + HOUR);
  const standings: WarmStanding[] = [
    { stands: "due" },
    { stands: "running", until: NOW + HOUR, next: NOW + HOUR },
    { stands: "running", until: NOW + HOUR, next: null },
    { stands: "running", until: NOW + HOUR, next: NOW + 9 * HOUR },
    { stands: "resting", at: NOW + 10 * HOUR },
    { stands: "held", why: "no_reading" },
    { stands: "held", why: "nothing_to_start" },
    { stands: "held", why: "parked_login_expired" },
    { stands: "held", why: "limit_used_up", limit },
    { stands: "held", why: "limit_used_up", limit: { ...limit, resetsAt: null } },
  ];
  standings.forEach((w) => said.add(capitalised(warmSaid(w))));
  standings.forEach((w) => said.add(capitalised(appWarmSaid(w))));
  const skips: Skip[] = [
    { code: "no_room", unread: [] },
    { code: "no_room", unread: ["side", "codex/extra"] },
    { code: "already_switched" },
    { code: "settling", until: NOW + MINUTE },
  ];
  for (const why of skips) {
    const used = shareOfLimit(limit);
    said.add(
      autoStandingSaid(
        {
          came: "skipped",
          from: "personal",
          used,
          why: notSwitching(why, 95),
          until: why.code === "settling" ? why.until : null,
        },
        NOW,
      ),
    );
  }
  said.add(autoStandingSaid({ came: "watching", account: "work", used: null, asOf: null }, NOW));
  said.add(
    autoStandingSaid(
      {
        came: "not-watching",
        why: "there is no reading of side from Anthropic yet",
      },
      NOW,
    ),
  );
  // each reason a switch before the share is said by
  for (const because of [
    { to: NOW + DAY, from: NOW + 5 * DAY },
    { to: NOW + DAY, from: null },
    { to: null, from: NOW + DAY },
  ])
    said.add(autoStandingSaid({ came: "switched", from: "personal", to: "work", because }, NOW));
  said.add(`${resetsFirstSaid("work", "personal", true)} ${fiveHoursUsed("20%")}`);
  said.add(resetsFirstSaid("seat", "personal", false));
  for (const atLimit of ["nothing", "notify", "switch"] as const)
    for (const order of ["most-left", "resets-soonest"] as const)
      said.add(atLimitNote({ atLimit, share: 95, order }) ?? "");
  for (const tool of ["claude", "codex", "desktop"] as const)
    said.add(afterSwitch(tool, "Claude Code sessions"));
  [0, 33, HOUR + 5].forEach((left) => said.add(countdown(NOW + left, NOW)));
  said.delete("");
  printed.delete("");
  return { said: [...said], printed: [...printed] };
}

test("everything the model says keeps the site's rules: no dash, a committed face, no banned word", () => {
  const face = (name: string) =>
    new Set<number>(
      JSON.parse(
        readFileSync(new URL(`../assets/fonts/${name}.codepoints.json`, import.meta.url), "utf8"),
      ),
    );
  const text = face("Inter-4.1-opsz-wght");
  const mono = face("JetBrainsMono-2.304-wght");
  const banned = wordPattern([...bannedFromDocs(repo("docs/AGENTS.md")), ...SITE_BANNED]);
  const source = [core("words.rs"), catalogue].join("\n");
  const { said, printed } = everything();
  assert.ok(said.length > 100, `${said.length} strings`);
  for (const [t, faces] of [
    ...said.map((t): [string, Set<number>[]] => [t, [text, mono]]),
    ...printed.map((t): [string, Set<number>[]] => [t, [mono]]),
  ]) {
    assert.doesNotMatch(t, /[–—]/, t);
    // the guard keeps a program's own words, so a banned word is only ever one the core says
    for (const m of t.matchAll(banned)) {
      const phrase = `${t.slice(0, m.index).trim().split(/\s+/).at(-1)} ${m[0]}`;
      assert.ok(source.includes(phrase), `"${m[0]}" in "${t}"`);
    }
    for (const ch of t) {
      const cp = ch.codePointAt(0)!;
      if (cp >= 0x20 && ch !== " ")
        assert.ok(
          faces.every((f) => f.has(cp)),
          `U+${cp.toString(16)} "${ch}" in "${t}"`,
        );
    }
  }
});

test("anything done on the page marks it changed until Reset, and time passing does not", () => {
  reset();
  advance(NOW + READ_EVERY_SECONDS + DECIDE_EVERY_SECONDS);
  assert.equal(model.get().changed, false, "a read and a look are the app's own");
  setShare(90);
  assert.equal(model.get().changed, true);
  reset();
  assert.equal(model.get().changed, false);
});

test("the app's switch says Switching… while it runs, the others not in use dimmed by it", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  reset();
  switchFromApp("claude", "work", "macos");
  const work = model.get().accounts.find((a) => a.label === "work")!;
  assert.deepEqual(model.get().switching, { id: work.id, token: model.get().switching!.token });
  assert.equal(model.get().inUse.claude, "personal");
  // a second choice while one runs is not taken
  switchFromApp("codex", "spare", "macos");
  t.mock.timers.tick(TAKES_MS.switch.macos);
  assert.equal(model.get().switching, null);
  assert.deepEqual(model.get().inUse, { claude: "work", codex: "main", desktop: "home" });
  assert.equal(model.get().log.at(-1)?.subject, "work");
  // renamed while it runs, the account is still the one put in use
  switchFromApp("claude", "personal", "macos");
  rename("claude", "personal", "home2");
  t.mock.timers.tick(TAKES_MS.switch.macos);
  assert.equal(model.get().inUse.claude, "home2");
  // Reset while it runs drops it
  switchFromApp("claude", "work", "macos");
  reset();
  t.mock.timers.tick(TAKES_MS.switch.macos);
  assert.equal(model.get().inUse.claude, "personal");
});

test("the app's Refresh says Reading… while the read runs, then the read's time", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  reset();
  advance(NOW + 3 * MINUTE);
  refreshFromApp("macos");
  assert.notEqual(model.get().reading, null);
  assert.equal(model.get().readAt, clock.read);
  t.mock.timers.tick(TAKES_MS.read.macos);
  assert.equal(model.get().reading, null);
  assert.equal(model.get().readAt, NOW + 3 * MINUTE);
  quit();
  refreshFromApp("macos");
  assert.equal(model.get().reading, null, "a Pitboard that has quit reads nothing");
  reset();
});

test("the switch the hero's demo makes is where the page rests, and Reset comes back to it", () => {
  reset();
  use("claude", "work");
  settle();
  assert.equal(model.get().changed, false);
  const rest = structuredClone(model.get());
  setShare(90);
  forget("claude", "personal");
  assert.equal(model.get().changed, true);
  reset();
  assert.deepEqual(model.get(), rest);
  settle(null);
  reset();
  assert.deepEqual(model.get(), start());
});

test("a switch the hero's demo makes is never the visitor's to undo, not even while it is made", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  for (const make of [
    () => use("claude", "work", "app", false),
    () => switchFromApp("claude", "work", "gnome", false),
  ]) {
    reset();
    const seen: boolean[] = [];
    const stop = model.subscribe((s) => seen.push(s.changed));
    make();
    t.mock.timers.tick(TAKES_MS.switch.gnome);
    stop();
    assert.equal(model.get().inUse.claude, "work");
    assert.ok(seen.length > 1);
    assert.ok(!seen.includes(true), "a figure would offer Reset, and the page would move");
  }
  // what the visitor changes while it runs is theirs still
  reset();
  switchFromApp("claude", "work", "gnome", false);
  setShare(90);
  t.mock.timers.tick(TAKES_MS.switch.gnome);
  assert.equal(model.get().changed, true);
  reset();
});

test("a simulated sign-in waits its 3 seconds, Claude Desktop's saving the account in use first, and can be cancelled", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  reset();
  signInFromApp("claude", null);
  assert.deepEqual(
    { ...model.get().signing!, token: 0 },
    { tool: "claude", label: null, again: false, phase: "waiting", token: 0 },
  );
  // one at a time
  signInFromApp("codex", null);
  t.mock.timers.tick(SIGN_IN_MS);
  assert.equal(model.get().signing, null);
  assert.ok(model.get().accounts.some((a) => a.label === "travel" && a.tool === "claude"));
  assert.ok(!model.get().accounts.some((a) => a.tool === "codex" && a.label === "travel"));
  assert.equal(model.get().naming?.label, "travel");

  signInFromApp("desktop", null);
  assert.equal(model.get().signing?.phase, "saving");
  t.mock.timers.tick(TAKES_MS.switch.macos);
  assert.equal(model.get().signing?.phase, "waiting");
  t.mock.timers.tick(SIGN_IN_MS - TAKES_MS.switch.macos);
  assert.equal(model.get().inUse.desktop, "desktop");
  assert.deepEqual(model.get().newLogin.desktop, {
    label: "desktop",
    at: model.get().now,
    added: true,
    opens: true,
  });

  signInFromApp("claude", "work");
  cancelSignIn();
  t.mock.timers.tick(SIGN_IN_MS);
  assert.equal(model.get().log.at(-1)?.subject, "desktop/desktop", "nothing more was signed in");
  reset();
});

test("a notice is put away by its close button, and the second-account step by Not Now", () => {
  reset();
  use("codex", "spare");
  assert.ok(model.get().lastSwitch.codex);
  dismissNotice("codex");
  assert.equal(model.get().lastSwitch.codex, undefined);
  declineSecond("desktop");
  declineSecond("desktop");
  assert.deepEqual(model.get().declinedSecond, ["desktop"]);
  reset();
  assert.deepEqual(model.get().declinedSecond, []);
});

test("a tray keeps Pitboard on every system but stock GNOME, whose window says closing it quits", () => {
  assert.deepEqual(
    systems.map((s) => surfaces(s).statusItem),
    [true, true, false, true],
  );
  const front = repo("crates/pitboard-model/src/front.rs");
  assert.ok(front.includes("Front::Gnome => Surfaces { status_item: false },"));
  assert.ok(
    repo("apps/linux/src/preferences/general.rs").includes(
      ".then(|| pitboard_model::gnome_words().close_note);",
    ),
  );
  assert.match(
    whereItLives(frontOf("gnome"), surfaces("gnome").statusItem),
    /^Pitboard quits once/,
  );
  assert.match(whereItLives(frontOf("kde"), surfaces("kde").statusItem), /icon stays/);
});

test("a switch on Linux takes as long as the tray's took through KDE Plasma, its read as long as Windows'", () => {
  assert.ok(repo("docs/facts/linux-session.md").includes("in 1.06 s through Plasma"));
  for (const desktop of ["gnome", "kde"] as const) {
    assert.equal(TAKES_MS.switch[desktop], 1060);
    assert.equal(TAKES_MS.read[desktop], TAKES_MS.read.windows);
  }
});

test("editing either threshold preserves the other and weekly off remembers its value", () => {
  const s = rows(workAt(20), spare());
  s.preferences = { atLimit: "nothing", chosen: true, share: 93, order: "most-left" };
  model.set(s);
  assert.equal(weeklyThreshold(model.get().preferences), 93);
  setShare(90);
  assert.equal(weeklyThreshold(model.get().preferences), 93);
  setWeeklyLimit(true, 99);
  assert.equal(model.get().preferences.share, 90);
  setWeeklyLimit(false, 99);
  assert.equal(weeklyThreshold(model.get().preferences), null);
  setChoice("notify");
  assert.equal(weeklyShare(model.get().preferences), 99);
  setWeeklyLimit(true, weeklyShare(model.get().preferences));
  assert.equal(weeklyThreshold(model.get().preferences), 99);
  reset();
});

test("weekly notification policy applies to both providers and keeps manual exhaustion advice", () => {
  const s = rows(row("work", [session(20), weekly(100)]), spare());
  s.accounts = s.accounts.map((a) =>
    a.tool === "codex" ? { ...a, limits: [session(20), weekly(100)] } : a,
  );
  s.preferences = {
    atLimit: "nothing",
    chosen: true,
    share: 93,
    weeklyShare: 99,
    weeklyOff: true,
    order: "most-left",
  };
  model.set(s);
  setChoice("notify");
  assert.equal(model.get().posted.length, 0);
  assert.ok(model.get().advice.some((a) => a.tool === "claude"));
  setWeeklyLimit(true, 99);
  assert.ok(model.get().posted.some((p) => p.subtitle === "Claude Code"));
  assert.ok(model.get().posted.some((p) => p.subtitle === "Codex"));
  const count = model.get().posted.length;
  setWeeklyLimit(false, 99);
  setWeeklyLimit(true, 99);
  assert.equal(model.get().posted.length, count, "changing policy does not forget notified limits");
  reset();
});

test("GNOME installed watching follows independent settings and keeps weekly off after the app closes", () => {
  const s = rows(row("work", [session(20), weekly(100)]), spare());
  s.preferences = { atLimit: "nothing", chosen: true, share: 93, order: "most-left" };
  model.set(s);
  installWatch(93, "app");
  setWeeklyLimit(false, 99, "gnome");
  setChoice("switch", "gnome");
  assert.deepEqual(model.get().watchService, {
    at: 93,
    weekly: null,
    order: "most-left",
    switching: true,
  });
  quit();
  advance(NOW + DECIDE_EVERY_SECONDS);
  assert.equal(model.get().inUse.claude, "work");
  reset();
});

test("only a frontend without a status item keeps an installed watch service in step with settings", () => {
  for (const system of systems) {
    reset();
    installWatch(80, "cli");
    const installed = model.get().watchService;
    const check = () => {
      const p = model.get().preferences;
      assert.deepEqual(
        model.get().watchService,
        surfaces(system).statusItem
          ? installed
          : {
              at: p.share,
              weekly: weeklyThreshold(p),
              order: p.order,
              switching: p.atLimit === "switch",
            },
        system,
      );
    };
    setWeeklyLimit(true, 99, system);
    check();
    setShare(90, system);
    check();
    setOrder("resets-soonest", system);
    check();
    setChoice("switch", system);
    check();
    setWeeklyLimit(false, 99, system);
    check();
    setChoice("notify", system);
    check();
  }
  reset();
});

test("weekly policy includes scoped limits, leaves other limits watched, and keeps early rotation", () => {
  const atScoped = row("work", [session(20), weekly(20), scoped("Opus", 98.5)]);
  assert.equal(to(decide(rows(atScoped, spare()), 93, "most-left", 99)), "spare");
  assert.equal(decide(rows(atScoped, spare()), 93, "most-left", null).decided, "below");
  const other = row("work", [
    session(20),
    weekly(20),
    { percent: 93, resetsAt: NOW + DAY, lengthSeconds: DAY, kind: "daily" },
  ]);
  assert.equal(to(decide(rows(other, spare()), 93, "most-left", null)), "spare");
  const sooner = row("spare", [session(10), { ...weekly(99.9), resetsAt: NOW + DAY }]);
  assert.equal(
    to(
      decide(
        byPitboard(rows(row("work", [session(20), weekly(30)]), sooner)),
        93,
        "resets-soonest",
        null,
      ),
    ),
    "spare",
  );
});
