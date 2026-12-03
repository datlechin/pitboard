//! Advice about which account to switch to, and telling each run-out once, driven through
//! `State::apply` by hand. Telling is a notification posted through the app's system, which a
//! test's machine keeps, and the record of what was told, which it keeps too.

use super::advice::{Advice, Told};
use super::switching::switch;
use super::testing::machine::{Hand, Stub};
use super::testing::records::{already_active, refusal, status, switched, warned, warning};
use super::{
    AtLimit, Intent, Notice, NoticeButton, NoticeButtonKind, Place, SettingsSection, Sheet,
    SwitchOrder, WindowRequest,
};
use crate::Account;
use crate::AccountKey;
use crate::Front;
use crate::Tool;
use crate::present::testing::{LimitExt, account, window};
use crate::present::words;
use pitboard_core::provider::ProviderId;
use pitboard_core::status::Standing;

/// `work`, in use, its five-hour limit `percent` used until `resets`.
fn work(percent: f64, resets: i64) -> Account {
    account(Some("work"))
        .signed_in()
        .limits(vec![window("session", percent).resets(Some(resets))])
        .build()
}

/// `personal`, to switch to, with room.
fn personal() -> Account {
    account(Some("personal"))
        .limits(vec![window("session", 10.0).resets(Some(9_000))])
        .build()
}

fn switches_to(model: &Hand) -> Vec<String> {
    model
        .state
        .advice
        .iter()
        .map(|advice| advice.switch_to.qualified())
        .collect()
}

fn told_work() -> String {
    Advice::key(ProviderId::Claude, "work", &window("session", 100.0))
}

/// A session's status line records that the account in use has run out, and the menu bar
/// shows it within seconds. The advice to switch, and its notification, came only with the
/// app's next read of its own, minutes later.
#[test]
fn numbers_that_run_an_account_out_advise_at_once_and_tell_it_once() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(90.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert!(model.state.advice.is_empty());

    machine.offline = Ok(status(vec![work(100.0, 7_200), personal()]));
    machine.readings += 1;
    model.notice(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal"]);
    assert_eq!(model.state.told, Told::from([(told_work(), 7_200)]));
    assert_eq!(machine.posted.len(), 1);

    // The same window again, as another source rounds its reset. Numbers move with every
    // session's response, and advice put away seconds after it was told would be gone
    // before anybody opened the panel.
    machine.offline = Ok(status(vec![work(100.0, 7_201), personal()]));
    machine.readings += 1;
    model.notice(&mut machine);
    assert_eq!(
        switches_to(&model),
        ["claude/personal"],
        "still true, so still said"
    );
    assert_eq!(
        model.state.told,
        Told::from([(told_work(), 7_200)]),
        "and told once"
    );
    assert_eq!(machine.posted.len(), 1);
}

/// Advice says the account in use has none of a limit left. Once what is recorded shows the
/// window after it, with room, that is no longer true.
#[test]
fn advice_the_numbers_no_longer_bear_out_is_put_away() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert_eq!(model.state.advice.len(), 1);

    machine.offline = Ok(status(vec![work(3.0, 25_200), personal()]));
    machine.readings += 1;
    model.notice(&mut machine);
    assert!(model.state.advice.is_empty());
}

/// Advice told when what sessions recorded ran the account out stays while the numbers bear
/// it out, whatever read comes next. The app's own read worked advice out afresh, leaving out
/// what had been told, so opening the panel put it away with the account still at 100%.
#[test]
fn advice_told_from_what_sessions_recorded_outlasts_the_apps_next_read() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(90.0, 7_200), personal()])));
    model.refresh(&mut machine);
    machine.offline = Ok(status(vec![work(100.0, 7_200), personal()]));
    machine.readings += 1;
    model.notice(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal"]);

    machine.answer = Ok(status(vec![work(100.0, 7_200), personal()]));
    model.refresh(&mut machine);
    assert_eq!(model.status_item().name_and_usage, "work 100%");
    assert_eq!(switches_to(&model), ["claude/personal"]);
}

/// The same for advice a read told: the next read found the window already told about and
/// left it out, so it was gone a minute later, or at once if the panel was opened again.
#[test]
fn advice_told_by_a_read_outlasts_the_next_read_and_is_told_once() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert_eq!(model.state.advice.len(), 1);

    model.refresh(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal"]);
    assert_eq!(model.state.told, Told::from([(told_work(), 7_200)]));
    assert_eq!(machine.posted.len(), 1);
    assert_eq!(
        machine.kept,
        [Told::from([(told_work(), 7_200)])],
        "kept once"
    );
}

/// A change to the account index can leave the account in use run out, and the poll that
/// notices it reads who is signed in and the numbers again. What they show is advised then,
/// not at the app's next read of its own.
#[test]
fn the_account_index_changing_elsewhere_is_advised_on_at_once() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(20.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert!(model.state.advice.is_empty());

    machine.offline = Ok(status(vec![work(100.0, 7_200), personal()]));
    machine.changed += 1;
    model.notice(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal"]);
}

/// Advice offers the account of the same tool with the most left, and stays while the
/// account in use is still out. What it offers is worked out again from every read: the
/// account offered may have been forgotten, may need signing in again or may have run out
/// itself since, and choosing it then failed. What it says is left follows the numbers, and
/// with nothing left to offer the advice goes.
#[test]
fn advice_offers_what_can_still_be_used_after_every_read() {
    let spent = || work(100.0, 7_200);
    let other = |label: &str, percent: f64, switchable: bool| {
        account(Some(label))
            .standing(if switchable {
                Standing::Ready
            } else {
                Standing::LoginExpired
            })
            .limits(vec![window("session", percent).resets(Some(9_000))])
            .build()
    };
    fn offered(model: &Hand) -> Vec<(String, Option<i64>)> {
        model
            .state
            .advice
            .iter()
            .map(|advice| (advice.switch_to.qualified(), advice.left))
            .collect()
    }
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        spent(),
        other("personal", 10.0, true),
        other("side", 40.0, true),
        other("extra", 50.0, true),
    ])));
    model.refresh(&mut machine);
    assert_eq!(offered(&model), [("claude/personal".into(), Some(90))]);

    machine.answer = Ok(status(vec![
        spent(),
        other("personal", 30.0, true),
        other("side", 40.0, true),
        other("extra", 50.0, true),
    ]));
    model.refresh(&mut machine);
    assert_eq!(
        offered(&model),
        [("claude/personal".into(), Some(70))],
        "what is left follows the numbers"
    );

    machine.answer = Ok(status(vec![
        spent(),
        other("side", 40.0, true),
        other("extra", 50.0, true),
    ]));
    model.refresh(&mut machine);
    assert_eq!(
        offered(&model),
        [("claude/side".into(), Some(60))],
        "personal was forgotten"
    );

    machine.answer = Ok(status(vec![
        spent(),
        other("side", 40.0, false),
        other("extra", 50.0, true),
    ]));
    model.refresh(&mut machine);
    assert_eq!(
        offered(&model),
        [("claude/extra".into(), Some(50))],
        "side needs signing in again"
    );

    machine.answer = Ok(status(vec![
        spent(),
        other("side", 40.0, false),
        other("extra", 100.0, true),
    ]));
    model.refresh(&mut machine);
    assert!(model.state.advice.is_empty(), "extra has run out too");
    let posted: Vec<&str> = machine
        .posted
        .iter()
        .map(|notice| notice.id.as_str())
        .collect();
    assert_eq!(
        posted,
        ["claude/work/session/-7200", "unusable/claude:side"],
        "told once, when work ran out, and once that side needs signing in again"
    );
}

/// A switch puts away the advice about its own tool, which is about the account it has just
/// left, and leaves another tool's: as true as it was, and never told again.
///
/// What its notices say is presenting's.
#[test]
fn a_switch_puts_away_the_advice_about_its_own_tool() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        work(100.0, 7_200),
        personal(),
        account(Some("side"))
            .of(ProviderId::Codex)
            .signed_in()
            .limits(vec![window("five_hour", 100.0).resets(Some(7_200))])
            .build(),
        account(Some("job"))
            .of(ProviderId::Codex)
            .limits(vec![window("five_hour", 10.0).resets(Some(7_200))])
            .build(),
    ])));
    model.refresh(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal", "codex/job"]);

    // The read after the switch fails, so what is said is what the switch left.
    machine.answer = Err(refusal("unreachable", "could not be reached", Vec::new()));
    machine.switched = switched(ProviderId::Codex, "codex/side", "codex/job", Vec::new());
    switch(&mut model, &mut machine, Tool::Codex, "job");
    assert_eq!(switches_to(&model), ["claude/personal"]);
}

/// The notification that an account ran out says what the window's notice says, in the
/// same words, and switches to the account offered: worked once for both, where the Swift
/// worded the panel's, the notification's and a sentence only its tests spoke each their own
/// way. Beside another tool's accounts it names the tool beneath its title.
#[test]
fn a_run_out_is_notified_in_the_words_the_window_says_it() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert_eq!(
        machine.posted,
        [Notice {
            id: "claude/work/session/-7200".into(),
            title: words::limit_notification(Front::MacMenuBar, "5-hour", None, true),
            subtitle: Some("Claude Code".into()),
            body: format!(
                "{} {}",
                words::has_used_share("work", "100%"),
                words::other_used("personal", Some(90))
            ),
            clicked: "accounts".into(),
            button: Some(NoticeButton {
                kind: NoticeButtonKind::SwitchTo,
                title: words::switch_button(Front::MacMenuBar, "personal"),
                clicked: "switch/claude/personal".into(),
            }),
        }]
    );
    let notice = model.shown().notices.remove(0);
    assert_eq!(notice.title, words::ran_out("work", "5-hour"));
    assert_eq!(notice.lines, [words::other_used("personal", Some(90))]);

    let mut both = Hand::new();
    let mut beside = Stub::reading(Ok(status(vec![
        work(100.0, 7_200),
        personal(),
        account(Some("job"))
            .of(ProviderId::Codex)
            .signed_in()
            .build(),
    ])));
    both.refresh(&mut beside);
    assert_eq!(beside.posted[0].subtitle.as_deref(), Some("Claude Code"));
    assert_eq!(
        beside.posted[0].title,
        words::limit_notification(Front::MacMenuBar, "5-hour", None, true)
    );
    assert_eq!(
        both.shown().notices[0].title,
        words::of_tool(Some("Claude Code"), &words::ran_out("work", "5-hour"))
    );
}

// What the Swift model did not do.

/// A run-out notified before the app was quit is not notified again once it is opened, at
/// the same reset, by the core's rule for one: the record of what was told is kept in
/// Pitboard's directory, the owner's decision. The window still says it, as the Swift did
/// after a relaunch, and a reset after it is told. The Swift kept the record in memory, and
/// told the same run-out again after every relaunch.
///
/// Reaches people in PR 10.
#[test]
fn a_run_out_notified_before_a_relaunch_is_not_notified_again() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_201), personal()])));
    machine.told_before = Told::from([(told_work(), 7_200)]);
    model.send(Intent::Start);
    model.run(&mut machine);
    assert!(machine.posted.is_empty(), "notified before the relaunch");
    assert!(machine.kept.is_empty(), "nothing new to keep");
    assert_eq!(
        switches_to(&model),
        ["claude/personal"],
        "the window says it"
    );
    assert_eq!(model.shown().notices[0].id, "advice/claude/work/session/");

    machine.answer = Ok(status(vec![work(100.0, 25_200), personal()]));
    model.refresh(&mut machine);
    assert_eq!(
        machine.posted.len(),
        1,
        "a reset after it is a run-out of its own"
    );
    assert_eq!(
        machine.kept,
        [Told::from([(told_work(), 25_200)])],
        "and what was told of it is kept"
    );
}

/// What was told before the model started is in before anything is advised on, so a read
/// that lands first is never notified because the record came second: advice waits for the
/// record, and is worked out from what was read once it is in.
#[test]
fn nothing_is_told_before_what_was_told_is_in() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    machine.told_before = Told::from([(told_work(), 7_200)]);
    model.send(Intent::Start);
    model.run_but(&mut machine, |job| {
        matches!(job, super::state::Job::LoadKept)
    });
    assert_eq!(
        model.count(super::testing::machine::any_read),
        1,
        "the read goes ahead"
    );
    assert!(model.state.advice.is_empty(), "and is not advised on yet");
    model.run(&mut machine);
    assert_eq!(
        switches_to(&model),
        ["claude/personal"],
        "once the record is in"
    );
    assert!(machine.posted.is_empty(), "notified before");
}

/// A record of what was told that came to nothing is taken as nothing told, and what was
/// read meanwhile is advised on.
#[test]
fn a_record_that_came_to_nothing_is_nothing_told() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.send(Intent::Start);
    let kept = model.take(|job| matches!(job, super::state::Job::LoadKept));
    model.run(&mut machine);
    assert!(machine.posted.is_empty());
    model.give(super::state::Answer::Lost(kept));
    assert_eq!(switches_to(&model), ["claude/personal"]);
    model.run(&mut machine);
    assert_eq!(machine.posted.len(), 1);
}

/// What stands in for a read that failed before anything was shown, the last numbers
/// measured, is never advised on, as AppModel.swift's fallback was not: an app opened on a
/// machine that cannot reach a service does not notify a run-out from numbers no read has
/// borne out, even once the record of what was told is in. Newer numbers recorded since are
/// advised on, as the Swift advised on them.
#[test]
fn what_stands_in_for_a_failed_read_is_not_advised_on() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Err(refusal(
        "unreachable",
        "could not be reached",
        Vec::new(),
    )));
    machine.offline = Ok(status(vec![work(100.0, 7_200), personal()]));
    model.send(Intent::Start);
    let kept = model.take(|job| matches!(job, super::state::Job::LoadKept));
    model.run(&mut machine);
    assert!(
        model.state.status.is_some(),
        "the last numbers measured are shown"
    );
    let answer = machine.answer(kept);
    model.give(answer);
    model.run(&mut machine);
    assert!(model.state.advice.is_empty(), "nothing advised");
    assert!(machine.posted.is_empty(), "nothing notified");

    machine.readings += 1;
    model.notice(&mut machine);
    assert_eq!(
        switches_to(&model),
        ["claude/personal"],
        "numbers recorded since"
    );
    assert_eq!(machine.posted.len(), 1);
}

/// Advice goes once the account in use is back under the limit, at the same reset too: the
/// service's own answer can say less than a session recorded.
#[test]
fn advice_goes_once_the_account_is_back_under_its_limit() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert_eq!(model.state.advice.len(), 1);
    machine.answer = Ok(status(vec![work(97.0, 7_200), personal()]));
    model.refresh(&mut machine);
    assert!(model.state.advice.is_empty());
}

/// A change noticed elsewhere while what was told is still being read is shown, and advised
/// on once the record is in: a run-out the record has is not told again because the look
/// came first.
#[test]
fn a_change_noticed_before_what_was_told_is_in_is_advised_on_after() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    machine.told_before = Told::from([(told_work(), 7_200)]);
    model.send(Intent::Start);
    let kept = model.take(|job| matches!(job, super::state::Job::LoadKept));
    model.run(&mut machine);
    machine.offline = Ok(status(vec![work(100.0, 7_200), personal()]));
    machine.changed += 1;
    model.notice(&mut machine);
    assert!(model.state.status.is_some(), "the change is shown");
    assert!(model.state.advice.is_empty(), "and not advised on yet");

    let answer = machine.answer(kept);
    model.give(answer);
    model.run(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal"]);
    assert!(machine.posted.is_empty(), "told before");
}

/// A switch to the account already in use, as a notification pressed after a switch made
/// elsewhere asks for, moves nothing, so advice that it has run out stands until a read no
/// longer bears it out: it is still in use and still out, and the advice is not told again.
#[test]
fn a_switch_to_the_account_in_use_keeps_the_advice_about_it() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert_eq!(switches_to(&model), ["claude/personal"]);

    machine.switched = already_active("work", Vec::new());
    switch(&mut model, &mut machine, Tool::Claude, "work");
    assert_eq!(switches_to(&model), ["claude/personal"]);
}

/// Writing the account in use into Claude Code's config moves nothing either, so advice that
/// it has run out stands. The account in use can be out of a limit while the config names
/// another account, as on the machine of 8 October, and advice put away then is not given
/// again until that limit resets.
#[test]
fn updating_the_config_keeps_the_advice_about_the_account_in_use() {
    let names_another = warning(
        "config_names_another",
        "Claude Code’s config names `personal`, and the login Claude Code has stored is \
         `work`’s.",
    );
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(warned(
        vec![work(100.0, 7_200), personal()],
        vec![names_another],
    )));
    model.refresh(&mut machine);
    let update = model
        .shown()
        .notices
        .into_iter()
        .flat_map(|notice| notice.actions)
        .find(|action| matches!(action.intent, Intent::UpdateConfig { .. }))
        .expect("offered");

    machine.answer = Ok(status(vec![work(100.0, 7_200), personal()]));
    model.send(update.intent);
    model.run(&mut machine);
    assert_eq!(machine.configs_updated, ["claude/work"]);
    assert_eq!(switches_to(&model), ["claude/personal"]);
    assert_eq!(machine.posted.len(), 1, "told once");
}

// What a click on a notification asks for.

/// A run-out's Switch button switches as the window's notice does, and a click on the
/// notification itself opens the accounts, where that notice is.
#[test]
fn a_run_outs_button_switches_and_a_click_on_it_opens_the_accounts() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    model.refresh(&mut machine);
    let posted = machine.posted[0].clone();

    model.send(Intent::NotificationClicked {
        argument: posted.clicked,
    });
    assert_eq!(
        model.shown().window_request,
        WindowRequest {
            serial: 1,
            place: Some(Place::Accounts),
        }
    );

    let button = posted.button.expect("a Switch button");
    assert_eq!(
        button.title,
        words::switch_button(Front::MacMenuBar, "personal")
    );
    // macOS draws the button from the category registered under its title; a toast takes any.
    assert!(
        crate::notice_buttons(Front::MacMenuBar)
            .iter()
            .any(|offer| offer.kind == button.kind
                && offer.title == button.title
                && !offer.opens_window),
        "a switch needs no window"
    );
    machine.switched = switched(ProviderId::Claude, "work", "personal", Vec::new());
    model.send(Intent::NotificationClicked {
        argument: button.clicked,
    });
    model.run(&mut machine);
    assert_eq!(machine.switched_to, ["claude/personal"]);
}

/// A login replaced outside Pitboard is signed in to again from its notification's button,
/// which puts that account's sheet up over the accounts.
#[test]
fn a_sign_in_again_button_puts_up_the_accounts_sheet() {
    model_clicked("sign-in-again/codex/work", |model| {
        assert_eq!(
            model.state.sheet,
            Some(Sheet::SignInAgain {
                account: AccountKey::new(Tool::Codex, "work")
            })
        );
        assert_eq!(model.shown().window_request.place, Some(Place::Accounts));
    });
}

/// What switching or warming up by itself came to is said under its setting, so a click on
/// its notification opens the settings there.
#[test]
fn a_click_on_what_came_of_switching_or_warming_up_by_itself_opens_the_limits() {
    for notice in [
        crate::present::auto_refused_notice(Front::MacMenuBar, "refused", "It was refused."),
        crate::present::warm_failed_notice(
            Front::MacMenuBar,
            "warm_up_not_started",
            "It came to nothing.",
        ),
    ] {
        model_clicked(&notice.clicked, |model| {
            assert_eq!(
                model.shown().window_request,
                WindowRequest {
                    serial: 1,
                    place: Some(Place::Settings {
                        section: SettingsSection::Limits,
                    }),
                }
            );
        });
    }
}

/// Anything that starts the app can hand it any text: what no notification asks for opens
/// the accounts, and does nothing else.
#[test]
fn a_click_that_asks_for_nothing_a_notification_asks_for_opens_the_accounts() {
    for argument in ["", "accounts", "forget/claude/work", "switch/", "settings"] {
        let mut model = Hand::new();
        let jobs = model.send(Intent::NotificationClicked {
            argument: argument.into(),
        });
        assert!(jobs.is_empty(), "{argument}");
        assert_eq!(
            model.shown().window_request,
            WindowRequest {
                serial: 1,
                place: Some(Place::Accounts),
            },
            "{argument}"
        );
    }
}

fn model_clicked(argument: &str, then: impl FnOnce(&Hand)) {
    let mut model = Hand::new();
    model.send(Intent::NotificationClicked {
        argument: argument.into(),
    });
    then(&model);
}

// What happens once a limit reaches the share chosen.

/// The app's preferences read from their file, with `choice` made at the default share.
fn chose(model: &mut Hand, machine: &mut Stub, choice: AtLimit) {
    let mut preferences = super::preferences::Preferences::default();
    preferences.choose(choice);
    model.give(super::state::Answer::Kept {
        told: Told::new(),
        preferences: Some((preferences, true)),
        windows: None,
    });
    model.run(machine);
}

/// A fresh install notifies once a limit of the account in use reaches 95%, before it runs
/// out, with the account to switch to, and once only for that limit and reset, whatever it
/// reaches after.
#[test]
fn a_limit_at_the_share_is_notified_once_before_it_runs_out() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(94.0, 7_200), personal()])));
    model.refresh(&mut machine);
    assert!(machine.posted.is_empty(), "below the share");

    machine.answer = Ok(status(vec![work(96.0, 7_200), personal()]));
    model.refresh(&mut machine);
    assert_eq!(
        machine.posted,
        [Notice {
            id: "claude/work/session/-7200".into(),
            title: words::limit_notification(Front::MacMenuBar, "5-hour", None, false),
            subtitle: Some("Claude Code".into()),
            body: format!(
                "{} {}",
                words::has_used_share("work", "96%"),
                words::other_used("personal", Some(90))
            ),
            clicked: "accounts".into(),
            button: Some(NoticeButton {
                kind: NoticeButtonKind::SwitchTo,
                title: words::switch_button(Front::MacMenuBar, "personal"),
                clicked: "switch/claude/personal".into(),
            }),
        }]
    );
    assert!(
        model.state.advice.is_empty(),
        "the window offers it at 100%"
    );

    machine.answer = Ok(status(vec![work(100.0, 7_200), personal()]));
    model.refresh(&mut machine);
    assert_eq!(machine.posted.len(), 1, "one limit, one notification");
    assert_eq!(switches_to(&model), ["claude/personal"]);
}

#[test]
fn notifications_use_each_periods_share_and_weekly_off_preserves_exhaustion_advice() {
    for choice in [AtLimit::Notify, AtLimit::Switch] {
        let mut model = Hand::new();
        let mut preferences = super::preferences::Preferences {
            auto_switch_at: Some(93),
            auto_switch_weekly_at: Some(99),
            has_been_seen: true,
            ..Default::default()
        };
        preferences.choose(choice);
        model.give(super::state::Answer::Kept {
            told: Told::new(),
            preferences: Some((preferences, true)),
            windows: None,
        });
        let read = |session, weekly| {
            status(
                [ProviderId::Claude, ProviderId::Codex]
                    .into_iter()
                    .flat_map(|tool| {
                        [
                            account(Some("work"))
                                .of(tool)
                                .signed_in()
                                .limits(vec![
                                    window("session", session).resets(Some(7_200)),
                                    window("weekly_all", weekly).resets(Some(90_000)),
                                ])
                                .build(),
                            account(Some("spare"))
                                .of(tool)
                                .limits(vec![
                                    window("session", 10.0).resets(Some(9_000)),
                                    window("weekly_all", 97.0).resets(Some(90_000)),
                                ])
                                .build(),
                        ]
                    })
                    .collect(),
            )
        };
        let mut machine = Stub::reading(Ok(read(20.0, 97.0)));
        model.refresh(&mut machine);
        assert!(
            machine.posted.is_empty(),
            "weekly usage below its own share"
        );
        machine.answer = Ok(read(93.0, 97.0));
        model.refresh(&mut machine);
        let count = if choice == AtLimit::Notify { 2 } else { 1 };
        assert_eq!(machine.posted.len(), count);
        assert!(
            machine.posted.iter().all(|notice| notice
                .button
                .as_ref()
                .is_some_and(|button| button.clicked.ends_with("/spare"))),
            "a spare at 97% weekly is eligible under the 99% weekly share"
        );
        model.send(Intent::SetWeeklyLimit { on: false, at: 99 });
        machine.answer = Ok(read(20.0, 100.0));
        model.refresh(&mut machine);
        assert_eq!(
            machine.posted.len(),
            count,
            "weekly off emits no threshold notice"
        );
        assert_eq!(
            model.state.advice.len(),
            2,
            "real exhaustion still offers a manual switch"
        );
        machine.answer = Ok(read(20.0, 99.0));
        model.refresh(&mut machine);
        model.send(Intent::SetWeeklyLimit { on: true, at: 99 });
        model.run(&mut machine);
        assert_eq!(
            machine.posted.len(),
            2 * count,
            "weekly has its own deduplication key"
        );
        model.refresh(&mut machine);
        assert_eq!(
            machine.posted.len(),
            2 * count,
            "the same weekly reset is told only once"
        );
    }
}

// Back as the core judges it, before a reading says so.
#[test]
fn a_limit_past_its_reset_is_neither_notified_nor_advised_on() {
    for percent in [96.0, 100.0] {
        let mut model = Hand::new();
        let mut read = status(vec![work(percent, 1_800_000_000), personal()]);
        read.now = 1_800_000_000;
        let mut machine = Stub::reading(Ok(read));
        model.refresh(&mut machine);
        assert!(machine.posted.is_empty(), "{percent}");
        assert!(switches_to(&model).is_empty(), "{percent}");
    }
}

/// What the notification says of a limit read at 1_800_000_000 that resets 65 minutes later.
fn resets_in_65_minutes() -> String {
    words::sentence(&pitboard_core::words::resets(1_800_003_900, 1_800_000_000))
}

/// With no other account to switch to, it says when the limit resets.
#[test]
fn a_limit_at_the_share_with_nowhere_to_go_says_when_it_resets() {
    let mut model = Hand::new();
    let mut read = status(vec![work(97.0, 1_800_003_900)]);
    read.now = 1_800_000_000;
    let mut machine = Stub::reading(Ok(read));
    model.refresh(&mut machine);
    let notice = machine.posted.first().expect("posted");
    assert_eq!(
        notice.title,
        words::limit_notification(Front::MacMenuBar, "5-hour", None, false)
    );
    assert_eq!(
        notice.body,
        format!(
            "{} {}",
            words::has_used_share("work", "97%"),
            resets_in_65_minutes()
        )
    );
    assert_eq!(notice.button, None);
}

/// An account past the share has no room by the rule the automatic switch keeps, though it is
/// under 100%.
#[test]
fn an_account_past_the_share_is_not_offered_at_the_share() {
    let mut model = Hand::new();
    let past = account(Some("personal"))
        .limits(vec![window("session", 98.0).resets(Some(1_800_009_000))])
        .build();
    let mut read = status(vec![work(96.0, 1_800_003_900), past]);
    read.now = 1_800_000_000;
    let mut machine = Stub::reading(Ok(read));
    model.refresh(&mut machine);
    let notice = machine.posted.first().expect("posted");
    assert_eq!(
        notice.body,
        format!(
            "{} {}",
            words::has_used_share("work", "96%"),
            resets_in_65_minutes()
        )
    );
    assert_eq!(notice.button, None);
}

/// Do Nothing posts nothing, and the window still offers a switch once the account runs out.
#[test]
fn do_nothing_notifies_nothing() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(100.0, 7_200), personal()])));
    chose(&mut model, &mut machine, AtLimit::Nothing);
    model.refresh(&mut machine);
    assert!(machine.posted.is_empty());
    assert_eq!(switches_to(&model), ["claude/personal"]);
}

/// Under Switch, Claude Code's own notices say what switching came to, and Codex, which is
/// never switched by itself, is notified as under Notify.
#[test]
fn switch_notifies_of_codex_alone() {
    let codex = |label: &str, percent: f64, signed_in: bool| {
        let made = account(Some(label)).of(ProviderId::Codex).limits(vec![
            window("five_hour", percent)
                .length(18_000)
                .resets(Some(7_200)),
        ]);
        if signed_in { made.signed_in() } else { made }.build()
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        work(97.0, 7_200),
        personal(),
        codex("job", 97.0, true),
        codex("side", 10.0, false),
    ])));
    machine.look = Ok(crate::AutoLooked::Stands(Box::new(
        super::testing::records::watching("work"),
    )));
    chose(&mut model, &mut machine, AtLimit::Switch);
    model.refresh(&mut machine);
    let posted: Vec<(&str, Option<&str>)> = machine
        .posted
        .iter()
        .map(|notice| (notice.title.as_str(), notice.subtitle.as_deref()))
        .collect();
    assert_eq!(
        posted,
        [(
            words::limit_notification(Front::MacMenuBar, "5-hour", None, false).as_str(),
            Some("Codex")
        )]
    );
}

/// The settings offer the three choices in the system's own case, and the link to the terms
/// beside them, whichever is chosen.
#[test]
fn the_settings_offer_three_choices_and_the_terms_beside_them() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![work(10.0, 7_200), personal()])));
    chose(&mut model, &mut machine, AtLimit::Notify);
    let shown = model.on_a_mac().machine;
    let titles: Vec<String> = shown
        .at_limit
        .choices
        .iter()
        .map(|choice| choice.title.clone())
        .collect();
    assert_eq!(
        titles,
        [AtLimit::Nothing, AtLimit::Notify, AtLimit::Switch]
            .map(|choice| words::at_limit_choice(Front::MacMenuBar, choice))
    );
    assert_eq!(
        model.on_windows().machine.at_limit.choices[1].title,
        words::at_limit_choice(Front::WindowsNotificationArea, AtLimit::Notify)
    );
    assert_eq!(shown.at_limit.title, words::BEFORE_RUNNING_OUT);
    assert_eq!(shown.warm.title, words::warm_up(Front::MacMenuBar));
    // The field beside the heading shows the share, and the choice is named with it.
    assert_eq!(shown.at_limit.heading, words::AT_LIMIT);
    assert_eq!(shown.at_limit.at_label, words::at_limit_label(95));
    assert_eq!(
        shown.at_limit.note,
        words::at_limit_note(
            Front::MacMenuBar,
            AtLimit::Notify,
            pitboard_core::duty::autoswitch::Policy::default(),
            SwitchOrder::MostLeft,
            false,
            33
        )
    );
    assert!(shown.at_limit.share_enabled);
    assert_eq!(
        shown.at_limit.share_range,
        words::share_range(shown.at_limit.lowest, shown.at_limit.highest)
    );
    let terms = shown.at_limit.terms;
    assert_eq!(
        terms.sentence,
        words::sentence(pitboard_core::words::TERMS_MAY_COVER_THIS)
    );
    assert_eq!(terms.link_title, words::IS_THIS_ALLOWED);
    assert_eq!(
        terms.link,
        "https://docs.usepitboard.com/concepts/limits#is-this-allowed"
    );

    model.send(Intent::SetAtLimit {
        choice: AtLimit::Switch,
        at: 95,
    });
    assert_eq!(model.shown().machine.at_limit.terms, terms);

    model.send(Intent::SetAtLimit {
        choice: AtLimit::Nothing,
        at: 95,
    });
    let shown = model.shown().machine.at_limit;
    assert!(!shown.share_enabled, "nothing happens at the share");
    assert_eq!((shown.note, shown.terms), (None, terms));
}

fn ordered(model: &mut Hand, machine: &mut Stub, choice: AtLimit, order: SwitchOrder) {
    let mut preferences = super::preferences::Preferences::default();
    preferences.choose(choice);
    preferences.set_order(order);
    model.give(super::state::Answer::Kept {
        told: Told::new(),
        preferences: Some((preferences, true)),
        windows: None,
    });
    model.run(machine);
}

/// `label`, its five-hour limit `session` used, and its week resetting at `week`.
fn weekly(label: &str, signed_in: bool, session: f64, week: i64) -> Account {
    let made = account(Some(label)).limits(vec![
        window("session", session).resets(Some(7_200)),
        window("weekly_all", 40.0).resets(Some(week)),
    ]);
    if signed_in { made.signed_in() } else { made }.build()
}

/// Once the account in use runs out, the offer under Resets Soonest is the account whose week
/// resets first, where Most Left offers the one with the most room.
#[test]
fn resets_soonest_offers_the_account_whose_week_resets_first() {
    let read = || {
        status(vec![
            weekly("work", true, 100.0, 500_000),
            weekly("roomy", false, 0.0, 400_000),
            weekly("soon", false, 50.0, 100_000),
        ])
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(read()));
    model.refresh(&mut machine);
    assert_eq!(switches_to(&model), ["claude/roomy"]);

    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(read()));
    ordered(
        &mut model,
        &mut machine,
        AtLimit::Nothing,
        SwitchOrder::ResetsSoonest,
    );
    model.refresh(&mut machine);
    assert_eq!(switches_to(&model), ["claude/soon"]);
}

/// Under Notify and Resets Soonest, an account whose week resets before the one in use's, with
/// room, is told of once for that week, with a button that switches to it.
#[test]
fn an_account_whose_week_resets_first_is_told_of_once_for_that_week() {
    let read = || {
        status(vec![
            weekly("work", true, 30.0, 500_000),
            weekly("soon", false, 20.0, 100_000),
        ])
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(read()));
    ordered(
        &mut model,
        &mut machine,
        AtLimit::Notify,
        SwitchOrder::ResetsSoonest,
    );
    model.refresh(&mut machine);
    assert_eq!(
        machine.posted,
        [Notice {
            id: "claude/soon/first/-100000".into(),
            title: words::resets_first_title(Front::MacMenuBar),
            subtitle: Some("Claude Code".into()),
            body: format!(
                "{} {}",
                words::resets_first("soon", "work", true),
                words::five_hours_used("20%")
            ),
            clicked: "accounts".into(),
            button: Some(NoticeButton {
                kind: NoticeButtonKind::SwitchTo,
                title: words::switch_button(Front::MacMenuBar, "soon"),
                clicked: "switch/claude/soon".into(),
            }),
        }]
    );
    assert_eq!(
        machine.posted[0].body,
        "soon’s week resets before work’s. It has used 20% of its 5-hour limit."
    );
    model.refresh(&mut machine);
    assert_eq!(machine.posted.len(), 1, "once for that week");
    assert!(model.state.advice.is_empty(), "nothing ran out");

    for (choice, order) in [
        (AtLimit::Notify, SwitchOrder::MostLeft),
        (AtLimit::Nothing, SwitchOrder::ResetsSoonest),
    ] {
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(read()));
        ordered(&mut model, &mut machine, choice, order);
        model.refresh(&mut machine);
        assert!(machine.posted.is_empty(), "{choice:?} {order:?}");
    }
}

/// An account without a weekly limit, such as a Team seat, comes first: the notice says why.
#[test]
fn a_seat_is_told_of_as_losing_what_it_leaves_unused() {
    let seat = account(Some("seat"))
        .limits(vec![
            window("session", 10.0).resets(Some(7_200)),
            window("weekly_scoped", 0.0).scope("Fable"),
        ])
        .build();
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![weekly("work", true, 30.0, 500_000), seat])));
    ordered(
        &mut model,
        &mut machine,
        AtLimit::Notify,
        SwitchOrder::ResetsSoonest,
    );
    model.refresh(&mut machine);
    let notice = machine.posted.first().expect("posted");
    assert_eq!(
        notice.id, "claude/seat/first/-500000",
        "told for the week in use"
    );
    assert_eq!(
        notice.body,
        "seat has no weekly limit, so what it leaves unused is lost at each 5-hour reset. It \
         has used 10% of its 5-hour limit."
    );
}

/// Told once for a week, a seat is not told of while the account in use has no known week: kept
/// under none, it would never be told of again.
#[test]
fn a_seat_is_not_told_of_while_no_week_is_known() {
    let seat = account(Some("seat"))
        .limits(vec![window("session", 10.0).resets(Some(7_200))])
        .build();
    let unknown = account(Some("work"))
        .signed_in()
        .limits(vec![
            window("session", 30.0).resets(Some(7_200)),
            window("weekly_all", 40.0).resets(None),
        ])
        .build();
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![unknown, seat])));
    ordered(
        &mut model,
        &mut machine,
        AtLimit::Notify,
        SwitchOrder::ResetsSoonest,
    );
    model.refresh(&mut machine);
    assert!(machine.posted.is_empty(), "{:?}", machine.posted);
}

/// Under Switch the core moves Claude Code itself, so only Codex, which it never switches, is
/// told of.
#[test]
fn under_switch_only_codex_is_told_its_week_resets_first() {
    let codex = |label: &str, week: i64, signed_in: bool| {
        let made = account(Some(label)).of(ProviderId::Codex).limits(vec![
            window("five_hour", 10.0).length(18_000).resets(Some(7_200)),
            window("seven_day", 30.0).length(604_800).resets(Some(week)),
        ]);
        if signed_in { made.signed_in() } else { made }.build()
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        weekly("work", true, 30.0, 500_000),
        weekly("soon", false, 0.0, 100_000),
        codex("job", 500_000, true),
        codex("side", 100_000, false),
    ])));
    machine.look = Ok(crate::AutoLooked::Stands(Box::new(
        super::testing::records::watching("work"),
    )));
    ordered(
        &mut model,
        &mut machine,
        AtLimit::Switch,
        SwitchOrder::ResetsSoonest,
    );
    model.refresh(&mut machine);
    let posted: Vec<(&str, Option<&str>)> = machine
        .posted
        .iter()
        .map(|notice| (notice.id.as_str(), notice.subtitle.as_deref()))
        .collect();
    assert_eq!(posted, [("codex/side/first/-100000", Some("Codex"))]);
}

/// In Your Order lists each tool's accounts in their order under the choice, each with the move
/// that puts it a place up or down, and a move asks the core to put that tool's accounts in
/// their new order.
#[test]
fn in_your_order_lists_the_accounts_to_put_in_order() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        weekly("work", true, 10.0, 500_000),
        weekly("roomy", false, 0.0, 400_000),
        weekly("soon", false, 0.0, 100_000),
    ])));
    chose(&mut model, &mut machine, AtLimit::Switch);
    model.refresh(&mut machine);
    assert!(
        model.on_a_mac().machine.at_limit.listed.is_empty(),
        "only In Your Order lists them"
    );

    model.send(Intent::SetOrder {
        order: SwitchOrder::InYourOrder,
    });
    let shown = model.on_a_mac().machine.at_limit;
    assert_eq!(
        shown.orders.last().map(|order| order.title.as_str()),
        Some("In Your Order")
    );
    let [group] = &shown.listed[..] else {
        panic!("one tool: {:?}", shown.listed);
    };
    assert_eq!(group.heading, None);
    let titles: Vec<&str> = group.accounts.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["work", "roomy", "soon"]);
    assert_eq!(group.accounts[2].up_label, "Move soon up");
    assert!(group.accounts[0].up.is_none() && group.accounts[2].down.is_none());

    let up = group.accounts[2].up.clone().expect("soon moves up");
    let jobs = model.send(up);
    let [super::state::Job::PutInOrder { accounts }] = &jobs[..] else {
        panic!("{jobs:?}");
    };
    let labels: Vec<&str> = accounts.iter().map(|key| key.label.as_str()).collect();
    assert_eq!(labels, ["work", "soon", "roomy"]);

    // the accounts are read again, in the order the core now keeps
    machine.answer = Ok(status(vec![
        weekly("work", true, 10.0, 500_000),
        weekly("soon", false, 0.0, 100_000),
        weekly("roomy", false, 0.0, 400_000),
    ]));
    model.run(&mut machine);
    assert_eq!(machine.put_in_order.len(), 1);
    let shown = model.on_a_mac().machine.at_limit;
    let titles: Vec<&str> = shown.listed[0]
        .accounts
        .iter()
        .map(|a| a.title.as_str())
        .collect();
    assert_eq!(titles, ["work", "soon", "roomy"]);
}

/// With accounts of more than one tool, each tool's are listed under its name, and a tool with
/// one account has nothing to put in order.
#[test]
fn in_your_order_lists_each_tool_under_its_name() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        weekly("work", true, 10.0, 500_000),
        weekly("roomy", false, 0.0, 400_000),
        account(Some("main"))
            .of(ProviderId::Codex)
            .signed_in()
            .build(),
        account(Some("side")).of(ProviderId::Codex).build(),
        account(Some("desk")).of(ProviderId::Desktop).build(),
    ])));
    chose(&mut model, &mut machine, AtLimit::Switch);
    model.refresh(&mut machine);
    model.send(Intent::SetOrder {
        order: SwitchOrder::InYourOrder,
    });
    let listed = model.on_a_mac().machine.at_limit.listed;
    let headings: Vec<Option<&str>> = listed.iter().map(|g| g.heading.as_deref()).collect();
    assert_eq!(headings, [Some("Claude Code"), Some("Codex")]);
}

/// A change to the order the core refuses is said, and the order stays as read.
#[test]
fn an_order_the_core_refuses_is_said() {
    let mut model = Hand::new();
    model.give(super::state::Answer::PutInOrder {
        done: Err(refusal("account_unknown", "`gone` is not enrolled.", Vec::new()).error()),
    });
    let failure = model.state.presented.clone().expect("refused");
    assert_eq!(failure.doing, super::Doing::ChangeOrder);
    assert_eq!(failure.code.as_deref(), Some("account_unknown"));
}

/// The order is shown under the share in the system's own case, hidden with it under Do
/// Nothing, and taken only once the preferences are read.
#[test]
fn the_settings_offer_the_order_under_the_share() {
    let mut model = Hand::new();
    assert!(
        model
            .send(Intent::SetOrder {
                order: SwitchOrder::ResetsSoonest
            })
            .is_empty(),
        "not before the preferences are read"
    );
    let mut machine = Stub::reading(Ok(status(vec![work(10.0, 7_200), personal()])));
    chose(&mut model, &mut machine, AtLimit::Notify);
    let shown = model.on_a_mac().machine.at_limit;
    assert_eq!(shown.order, SwitchOrder::MostLeft);
    assert_eq!(shown.order_label, words::USE_FIRST);
    let titles: Vec<String> = shown.orders.iter().map(|o| o.title.clone()).collect();
    assert_eq!(titles, ["Most Left", "Resets Soonest", "In Your Order"]);
    assert_eq!(
        model.on_windows().machine.at_limit.orders[1].title,
        "Resets soonest"
    );

    let jobs = model.send(Intent::SetOrder {
        order: SwitchOrder::ResetsSoonest,
    });
    assert!(
        matches!(&jobs[..], [super::state::Job::KeepPreferences { preferences }, ..]
            if preferences.order.as_deref() == Some("resets-soonest")),
        "{jobs:?}"
    );
    let shown = model.on_a_mac().machine.at_limit;
    assert_eq!(shown.order, SwitchOrder::ResetsSoonest);
    assert_eq!(
        shown.note.as_deref(),
        Some(
            "Pitboard notifies you once a limit of the account in use reaches 95%, while the app \
             is open. It also tells you when another account’s week resets sooner and that \
             account has room."
        )
    );
    assert!(
        model
            .send(Intent::SetOrder {
                order: SwitchOrder::ResetsSoonest
            })
            .is_empty(),
        "unchanged"
    );

    chose(&mut model, &mut machine, AtLimit::Nothing);
    assert!(!model.on_a_mac().machine.at_limit.share_enabled);
}

#[test]
fn accounts_newly_due_a_sign_in_are_told_in_one_notification_that_offers_them_all() {
    let due = |label: &str, standing: Standing| {
        let mut account = account(Some(label)).build();
        account.standing = standing;
        account
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        account(Some("work")).signed_in().build(),
        due("soon", Standing::Expiring),
        due("gone", Standing::LoginExpired),
    ])));
    model.refresh(&mut machine);

    let posted: Vec<(&str, &str)> = (machine.posted.iter())
        .map(|notice| (notice.id.as_str(), notice.clicked.as_str()))
        .collect();
    assert_eq!(posted, [("sign-ins-due", "sign-in-to-all")]);
    assert_eq!(machine.posted[0].title, "2 Accounts Need a Sign-In");
    model.refresh(&mut machine);
    assert_eq!(machine.posted.len(), 1, "told once");

    model.send(Intent::NotificationClicked {
        argument: "sign-in-to-all".into(),
    });
    assert_eq!(
        model.state.sheet,
        Some(Sheet::SignInAgain {
            account: AccountKey::new(Tool::Claude, "gone")
        })
    );
}

#[test]
fn one_account_whose_sign_in_ends_soon_is_told_on_its_own() {
    let mut soon = account(Some("soon")).build();
    soon.standing = Standing::Expiring;
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        account(Some("work")).signed_in().build(),
        soon,
    ])));
    model.refresh(&mut machine);

    assert_eq!(machine.posted.len(), 1);
    assert_eq!(machine.posted[0].title, "Sign-In Ends Soon");
    assert_eq!(
        machine.posted[0].button.as_ref().map(|button| button.kind),
        Some(NoticeButtonKind::SignInAgain)
    );
}
