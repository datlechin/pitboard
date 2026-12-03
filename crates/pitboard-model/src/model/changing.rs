//! Enrolling the login signed in now, renaming and forgetting, as the Swift model did them:
//! its tests on those, each under its own name in snake case, driven through `State::apply`
//! by hand. Each closes only its own sheet, says what went wrong where it was asked, and
//! reads the accounts afterwards. The login signed in now is added at once and named after.
//!
//! Writing the account in use into Claude Code's config, which the Swift model never did, is
//! tested here too: a change with no sheet, which says what went wrong in an alert and reads
//! the accounts afterwards, as a rename does.

use super::advice::Told;
use super::signing::quits_failed;
use super::state::{After, Answer, Job};
use super::stowing::{left, parked_now};
use super::switching::{a_read_that_started_before, switch};
use super::testing::machine::{
    Hand, Stub, a_look, a_look_or_a_read, a_switch, any_read, desktop_machine, offline_read,
};
use super::testing::platform::StandInApps;
use super::testing::records::{
    CLAUDE, claude, codex_account, enrolled_as, refusal, status, still_running, switched, warned,
    warning,
};
use super::{Cause, Doing, Intent, Sheet};
use crate::present::testing::account;
use crate::present::words;
use crate::{Account, EnrolledAs};

use crate::AccountKey;
use crate::Tool;
use pitboard_core::provider::ProviderId;
use pitboard_core::state::Key;
use pitboard_core::switch::Foreseen;
use std::time::Duration;

fn enrol(tool: Tool) -> Intent {
    Intent::Enrol { tool }
}

fn rename(tool: Tool, label: &str, to: &str) -> Intent {
    Intent::Rename {
        account: AccountKey::new(tool, label),
        to: to.into(),
    }
}

fn forget(tool: Tool, label: &str) -> Intent {
    Intent::Forget {
        account: AccountKey::new(tool, label),
    }
}

fn update_config(tool: Tool, label: &str) -> Intent {
    Intent::UpdateConfig {
        account: AccountKey::new(tool, label),
    }
}

fn naming(tool: Tool, label: &str) -> Sheet {
    Sheet::Name {
        account: AccountKey::new(tool, label),
        email: "w@example.com".into(),
    }
}

fn renaming(tool: Tool, label: &str) -> Sheet {
    Sheet::Rename {
        account: AccountKey::new(tool, label),
    }
}

/// Puts `sheet` up and answers what that asks.
fn put_up(model: &mut Hand, machine: &mut Stub, sheet: Sheet) {
    model.send(Intent::PresentSheet { sheet });
    model.run(machine);
}

fn tos(model: &Hand) -> Vec<String> {
    model
        .state
        .last_switches
        .iter()
        .map(|last| last.to.typed())
        .collect()
}

/// The account signed in but not enrolled is the one the app can record by itself: no
/// browser, no terminal. It is added at once under the name the core picks, which the sheet
/// that follows starts on, and what stops it is said in the window with what it warned of.
#[test]
fn the_login_in_use_is_added_at_once_and_named_after() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        account(None).signed_in().uuid("a").build(),
    ])));
    model.refresh(&mut machine);

    machine.enrolling_current = Err(refusal(
        "identity_unverifiable",
        "Anthropic couldn’t be reached.",
        vec![warning("auth_overridden", "ANTHROPIC_API_KEY is set")],
    ));
    model.send(enrol(Tool::Claude));
    model.run(&mut machine);
    let refused = model.state.presented.clone().expect("said in the window");
    assert_eq!(refused.doing, Doing::SignIn { again: None });
    assert_eq!(
        refused.cause,
        Cause::Refused {
            message: "Anthropic couldn’t be reached.".into()
        }
    );
    assert_eq!(refused.warnings.len(), 1, "with what it warned of");
    assert_eq!(model.shown().sheet, None);

    machine.enrolling_current = enrolled_as("acme", EnrolledAs::Current, Vec::new());
    model.send(enrol(Tool::Claude));
    model.run(&mut machine);
    assert_eq!(machine.enrolled, ["claude/", "claude/"]);
    assert_eq!(model.shown().sheet, Some(naming(Tool::Claude, "acme")));
}

// There is nothing to add without a browser.
#[test]
fn a_tool_with_no_login_offers_its_sign_in_in_place_of_adding_it() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 0.0)])));
    model.refresh(&mut machine);
    machine.enrolling_current = Err(refusal(
        "live_credential_absent",
        "Codex isn’t signed in.",
        Vec::new(),
    ));
    model.send(enrol(Tool::Codex));
    model.run(&mut machine);
    assert_eq!(
        model.shown().sheet,
        Some(Sheet::Add {
            tool: Some(Tool::Codex)
        })
    );
    assert_eq!(model.state.presented, None, "nothing went wrong");
}

#[test]
fn an_account_enrolled_already_is_not_named_again() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 0.0)])));
    model.refresh(&mut machine);
    machine.enrolling_current = Ok(crate::Enrolled {
        added: false,
        ..enrolled_as("work", EnrolledAs::Current, Vec::new()).expect("enrolled")
    });
    model.send(enrol(Tool::Claude));
    model.run(&mut machine);
    assert_eq!(model.shown().sheet, None);
}

/// Enrolling a Codex login enrols it as Codex's. A bare name means Claude Code to the core,
/// and would have enrolled nothing or the wrong tool's login.
#[test]
fn a_codex_login_is_enrolled_as_codexs() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        claude("work", true, 0.0),
        account(None)
            .of(ProviderId::Codex)
            .signed_in()
            .uuid("c")
            .build(),
    ])));
    model.refresh(&mut machine);
    model.send(enrol(Tool::Codex));
    model.run(&mut machine);
    assert_eq!(machine.enrolled, ["codex/"]);
}

/// Forgetting is destructive, so what the model does with a refusal matters. The refusal is
/// said to whoever asked, in the core's own words, and one that went through says nothing.
#[test]
fn a_refused_forget_is_reported() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    model.send(forget(Tool::Claude, "alpha"));
    model.run(&mut machine);
    assert_eq!(model.state.presented, None);

    machine.forgetting = Err(refusal(
        "cannot_forget_active_account",
        "beta is the account in use, so it cannot be forgotten.",
        vec![warning("auth_overridden", "ANTHROPIC_API_KEY is set")],
    ));
    model.send(forget(Tool::Claude, "beta"));
    model.run(&mut machine);
    assert_eq!(machine.forgot, ["claude/alpha", "claude/beta"]);
    let refused = model.state.presented.clone().expect("said");
    assert_eq!(
        refused.doing,
        Doing::Remove {
            account: Key::new(ProviderId::Claude, "beta")
        }
    );
    assert_eq!(
        refused.cause,
        Cause::Refused {
            message: "beta is the account in use, so it cannot be forgotten.".into()
        }
    );
    assert_eq!(
        refused.code.as_deref(),
        Some("cannot_forget_active_account")
    );
    let codes: Vec<&str> = refused.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["auth_overridden"]);
    assert_eq!(model.state.failure, None, "a refusal is not a failed read");
    assert!(
        model.state.warnings.is_empty(),
        "its warnings are said with it, not in the panel"
    );
}

/// Spending a banked reset names the account and the kind it was asked for, reads the accounts
/// after it, and says what refused it in an alert titled for it.
#[test]
fn a_banked_reset_is_spent_for_its_account_and_a_refusal_is_said() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    model.send(Intent::SpendReset {
        account: AccountKey::from(Key::new(ProviderId::Claude, "work")),
        kind: crate::ResetKind::Session,
    });
    model.run(&mut machine);
    assert_eq!(
        machine.spent_reset,
        [("claude/work".to_owned(), crate::ResetKind::Session)]
    );
    assert_eq!(model.state.presented, None);

    machine.spending_reset = Err(refusal(
        "banked_reset_none_held",
        "OpenAI says `codex/work` holds no banked reset.",
        Vec::new(),
    ));
    model.send(Intent::SpendReset {
        account: AccountKey::from(Key::new(ProviderId::Codex, "work")),
        kind: crate::ResetKind::Full,
    });
    model.run(&mut machine);
    let refused = model.state.presented.clone().expect("said");
    assert_eq!(
        refused.doing,
        Doing::SpendReset {
            account: Key::new(ProviderId::Codex, "work")
        }
    );
    assert_eq!(refused.code.as_deref(), Some("banked_reset_none_held"));
    assert_eq!(
        words::could_not(&refused.doing),
        "Couldn’t spend a banked reset of work"
    );
}

/// Two tools can each have a `work`. Every call names the one meant, with its tool, and the
/// rows are told apart by their id rather than by a label they share.
///
/// The switch is switching.rs's.
#[test]
fn two_tools_work_accounts_are_forgotten_by_their_own_name() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        account(Some("work")).signed_in().uuid("same").build(),
        account(Some("personal")).build(),
        account(Some("work"))
            .of(ProviderId::Codex)
            .uuid("same")
            .build(),
        account(Some("spare"))
            .of(ProviderId::Codex)
            .signed_in()
            .build(),
    ])));
    model.refresh(&mut machine);
    let rows: Vec<crate::AccountItem> = model
        .shown()
        .sections
        .into_iter()
        .flat_map(|section| section.accounts)
        .collect();
    let ids: std::collections::BTreeSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids.len(), rows.len(), "one uuid, two tools, two rows");
    let codex_work = rows
        .iter()
        .find(|row| row.qualified.as_deref() == Some("codex/work"))
        .expect("Codex's work");
    let claude_work = rows
        .iter()
        .find(|row| row.qualified.as_deref() == Some("claude/work"))
        .expect("Claude Code's work");
    assert_ne!(codex_work.id, claude_work.id);

    for row in [codex_work, claude_work] {
        let remove = (row.actions.iter())
            .find(|action| action.kind == crate::ActionKind::Remove)
            .and_then(|action| action.intent.clone())
            .expect("enrolled");
        model.send(remove);
        model.run(&mut machine);
    }
    assert_eq!(machine.forgot, ["codex/work", "claude/work"]);
    assert_eq!(
        codex_work.spoken,
        words::row_spoken(&words::named_with_tool("work", "Codex"), None, false, None)
    );
}

/// Naming or renaming closes its own sheet once it is done, and only that. The name is saved
/// even when somebody has since put up another sheet, and closing that one threw away
/// whatever was in it.
#[test]
fn naming_and_renaming_close_only_their_own_sheet() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        account(None).signed_in().uuid("a").build(),
        account(Some("personal")).build(),
    ])));
    model.refresh(&mut machine);

    let others = [
        Sheet::Add { tool: None },
        naming(Tool::Codex, "job"),
        renaming(Tool::Claude, "other"),
    ];
    for other in &others {
        put_up(&mut model, &mut machine, other.clone());
        model.send(enrol(Tool::Claude));
        model.run(&mut machine);
        let shown = model.shown();
        assert_eq!(shown.sheet_failure, None);
        assert_eq!(shown.sheet.as_ref(), Some(other));
    }
    model.send(Intent::CloseSheet);
    model.send(enrol(Tool::Claude));
    model.run(&mut machine);
    assert_eq!(model.shown().sheet, Some(naming(Tool::Claude, "work")));

    for other in others.iter().chain([&renaming(Tool::Codex, "personal")]) {
        put_up(&mut model, &mut machine, other.clone());
        model.send(rename(Tool::Claude, "personal", "home"));
        model.run(&mut machine);
        assert_eq!(model.shown().sheet.as_ref(), Some(other));
    }
    put_up(&mut model, &mut machine, renaming(Tool::Claude, "personal"));
    model.send(rename(Tool::Claude, "personal", "home"));
    model.run(&mut machine);
    assert_eq!(model.shown().sheet, None);
    assert_eq!(
        machine.renamed.last(),
        Some(&("claude/personal".to_owned(), "home".to_owned()))
    );
}

/// A read that started before an enrolment is dropped when it lands, as for every change.
#[test]
fn a_read_that_started_before_naming_an_account_is_dropped_when_it_lands() {
    a_read_that_started_before(|model, machine| {
        model.send(enrol(Tool::Codex));
        model.run(machine);
    });
}

/// The same for a rename.
#[test]
fn a_read_that_started_before_a_rename_is_dropped_when_it_lands() {
    a_read_that_started_before(|model, machine| {
        model.send(rename(Tool::Codex, "spare", "home"));
        model.run(machine);
    });
}

/// The same for forgetting.
#[test]
fn a_read_that_started_before_forgetting_is_dropped_when_it_lands() {
    a_read_that_started_before(|model, machine| {
        model.send(forget(Tool::Codex, "spare"));
        model.run(machine);
    });
}

/// What `change` does while a look for changes made elsewhere is under way: the look finds
/// the account index as the change wrote it, and lands once the change has answered, before
/// the read the change asked for. `change` makes the change and answers it, leaving every
/// look and read waiting; the accounts are `after` once it has.
///
/// The look cannot tell this app's change from one made elsewhere, and took it for one. The
/// read after the change was then dropped as a read that started before a change, and what
/// the change did was shown only from what is already known, with no time it was read,
/// until something asked for another: the menu opening, the accounts pane shown, or the
/// timer's read minutes later. The fixture's sign-in of a Codex account met it in 2 of 140
/// runs of the whole suite. The poll leaves the account index alone until the read after the
/// change has landed, as it does while a switch runs, and a change made elsewhere after that
/// is noticed as before.
pub(super) fn a_look_landing_after(after: Vec<Account>, change: impl FnOnce(&mut Hand, &mut Stub)) {
    let after = status(after);
    let elsewhere = status(vec![codex_account("personal", false)]);
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        codex_account("personal", true),
        codex_account("spare", false),
    ])));
    model.refresh(&mut machine);
    model.notice(&mut machine);
    let read_at = model.state.updated_ms;

    model.later(Duration::from_secs(3));
    model.look();
    machine.changed += 1;
    machine.answer = Ok(after.clone());
    machine.offline = Ok(after.clone());
    let (reads, known) = (model.count(any_read), model.count(offline_read));
    change(&mut model, &mut machine);
    assert_eq!(
        model.count(any_read),
        reads + 1,
        "the read after the change"
    );
    let look = model.take(a_look);
    model.give(machine.answer(look));
    model.run(&mut machine);

    let shown = model.shown();
    assert_eq!(model.state.status, Some(after));
    assert_ne!(model.state.updated_ms, read_at);
    assert_eq!(
        model.state.updated_ms,
        Some(model.now.epoch_ms),
        "the read after the change shown"
    );
    assert!(!shown.reading);
    assert_eq!(
        model.count(offline_read),
        known,
        "the change taken for its own"
    );

    model.later(Duration::from_secs(3));
    machine.changed += 1;
    machine.offline = Ok(elsewhere.clone());
    model.notice(&mut machine);
    assert_eq!(
        model.state.status,
        Some(elsewhere),
        "a change made elsewhere since is noticed"
    );
}

#[test]
fn a_look_landing_after_naming_an_account_leaves_the_read_after_it() {
    let after = vec![
        codex_account("personal", true),
        codex_account("spare", false),
        codex_account("job", false),
    ];
    a_look_landing_after(after, |model, machine| {
        model.send(enrol(Tool::Codex));
        model.run_but(machine, a_look_or_a_read);
    });
}

#[test]
fn a_look_landing_after_a_rename_leaves_the_read_after_it() {
    let after = vec![
        codex_account("personal", true),
        codex_account("home", false),
    ];
    a_look_landing_after(after, |model, machine| {
        model.send(rename(Tool::Codex, "spare", "home"));
        model.run_but(machine, a_look_or_a_read);
    });
}

#[test]
fn a_look_landing_after_forgetting_leaves_the_read_after_it() {
    a_look_landing_after(vec![codex_account("personal", true)], |model, machine| {
        model.send(forget(Tool::Codex, "spare"));
        model.run_but(machine, a_look_or_a_read);
    });
}

#[test]
fn a_look_landing_after_updating_the_config_leaves_the_read_after_it() {
    let after = vec![
        codex_account("personal", true),
        codex_account("spare", false),
    ];
    a_look_landing_after(after, |model, machine| {
        model.send(update_config(Tool::Claude, "work"));
        model.run_but(machine, a_look_or_a_read);
    });
}

/// However a change of this app's own ends, it gives the account index back to the poll, and
/// a change made elsewhere after it is noticed: one that is refused or comes to nothing reads
/// nothing after it, a read after one can fail, or be dropped behind a second change, and a
/// sign-in's enrolment can fail. A change still holding the index once it was over would have
/// left the menu bar blind to every switch typed in a terminal until the app quit.
#[test]
fn however_a_change_ends_it_gives_the_index_back_to_the_poll() {
    type Ending = Box<dyn Fn(&mut Hand, &mut Stub)>;
    let refused = || Err(refusal("refused", "it was refused", Vec::new()));
    let cases: Vec<(&str, Ending)> = vec![
        (
            "a refused rename",
            Box::new(move |model, machine| {
                machine.renaming = refused();
                model.send(rename(Tool::Codex, "spare", "home"));
                model.run(machine);
            }),
        ),
        (
            "a forget that came to nothing",
            Box::new(|model, _| {
                model.send(forget(Tool::Codex, "spare"));
                let forgetting = model.next();
                model.give(Answer::Lost(forgetting));
            }),
        ),
        (
            "a refused config update",
            Box::new(move |model, machine| {
                machine.updating_config = Err(refusal("refused", "it was refused", Vec::new()));
                model.send(update_config(Tool::Claude, "work"));
                model.run(machine);
            }),
        ),
        (
            "a config update that came to nothing",
            Box::new(|model, _| {
                model.send(update_config(Tool::Claude, "work"));
                let updating = model.next();
                model.give(Answer::Lost(updating));
            }),
        ),
        (
            "a refused name",
            Box::new(move |model, machine| {
                machine.enrolling_current = Err(refusal("refused", "refused", Vec::new()));
                model.send(enrol(Tool::Codex));
                model.run(machine);
            }),
        ),
        (
            "a refused put away",
            Box::new(move |model, machine| {
                machine.leftover = Ok(Some(left(Foreseen::Kept(parked_now("work")))));
                machine.stowing = Err(refusal("refused", "refused", Vec::new()));
                model.send(Intent::PresentSheet { sheet: Sheet::Stow });
                model.run(machine);
                model.send(Intent::Stow);
                model.run(machine);
            }),
        ),
        (
            "a put away that came to nothing",
            Box::new(|model, machine| {
                machine.leftover = Ok(Some(left(Foreseen::Kept(parked_now("work")))));
                model.send(Intent::PresentSheet { sheet: Sheet::Stow });
                model.run(machine);
                model.send(Intent::Stow);
                let stowing = model.next();
                model.give(Answer::Lost(stowing));
                // The sheet looks at the file again.
                model.run(machine);
            }),
        ),
        (
            "giving up refused",
            Box::new(move |model, machine| {
                machine.abandoned = Err(refusal("refused", "refused", Vec::new()));
                model.send(Intent::AbandonStuckSwitch);
                model.run(machine);
            }),
        ),
        (
            "a rename whose read fails",
            Box::new(move |model, machine| {
                machine.answer = Err(refusal("unreachable", "could not be reached", Vec::new()));
                model.send(rename(Tool::Codex, "spare", "home"));
                model.run(machine);
            }),
        ),
        (
            "two changes, the first one's read dropped",
            Box::new(|model, machine| {
                model.send(rename(Tool::Codex, "spare", "home"));
                model.send(forget(Tool::Codex, "home"));
                model.run(machine);
            }),
        ),
        (
            "a sign-in whose enrolment fails",
            Box::new(move |model, machine| {
                machine.enrolling = Err(refusal("refused", "refused", Vec::new()));
                model.send(Intent::SignIn {
                    tool: Tool::Codex,
                    again: None,
                });
                model.run(machine);
                let id = model.shown().signing_in.expect("a sign-in").id;
                model.give(Answer::SignInQuiet { id });
                model.run(machine);
            }),
        ),
        (
            "a sign-in whose enrolment came to nothing",
            Box::new(|model, machine| {
                model.send(Intent::SignIn {
                    tool: Tool::Codex,
                    again: None,
                });
                model.run(machine);
                let id = model.shown().signing_in.expect("a sign-in").id;
                model.give(Answer::SignInQuiet { id });
                let over = model.next();
                model.give(Answer::Lost(over));
            }),
        ),
    ];
    for (case, change) in cases {
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(vec![
            codex_account("personal", true),
            codex_account("spare", false),
        ])));
        model.refresh(&mut machine);
        model.notice(&mut machine);
        change(&mut model, &mut machine);
        assert_eq!(model.pending(), 0, "{case}: over");

        let elsewhere = status(vec![codex_account("personal", false)]);
        machine.changed += 1;
        machine.offline = Ok(elsewhere.clone());
        model.notice(&mut machine);
        assert_eq!(model.state.status, Some(elsewhere), "{case}");
    }
}

/// A look that lands while a rename is being made finds the account under its new name before
/// the rename has answered. Taken for a rename made elsewhere, it put away what the switch to
/// that account had said, since no account of the old name was in use, and told again that
/// the account had run out, as advice about an account it had not told of. The rename then
/// carried nothing. The poll leaves the account index alone from the moment a change is asked
/// for, as it does for a switch.
#[test]
fn a_look_while_a_rename_is_made_leaves_what_was_said_about_the_account() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        claude("work", true, 100.0),
        claude("personal", false, 10.0),
    ])));
    machine.switched = switched(
        ProviderId::Claude,
        "personal",
        "work",
        vec![still_running()],
    );
    switch(&mut model, &mut machine, Tool::Claude, "work");
    model.notice(&mut machine);
    assert_eq!(tos(&model), ["work"]);
    assert_eq!(machine.posted.len(), 1, "told that work ran out");

    let renamed = status(vec![
        claude("office", true, 100.0),
        claude("personal", false, 10.0),
    ]);
    model.send(rename(Tool::Claude, "work", "office"));
    let renaming = model.take(|job| matches!(job, Job::Rename { .. }));
    machine.changed += 1;
    machine.answer = Ok(renamed.clone());
    machine.offline = Ok(renamed.clone());
    model.notice(&mut machine);
    model.give(machine.answer(renaming));
    model.run(&mut machine);

    assert_eq!(model.state.status, Some(renamed));
    assert_eq!(
        tos(&model),
        ["office"],
        "what the switch said, under the new name"
    );
    assert_eq!(model.state.last_switches[0].warnings, [still_running()]);
    assert_eq!(machine.posted.len(), 1, "and not told again");
    assert_eq!(
        model.state.told,
        Told::from([("claude/office/session/".to_owned(), 100)])
    );
}

/// A rename changes what an account is called and nothing else about it. What its tool's
/// last switch said is still true of it, and so is advice about it running out, so both are
/// said under the new name, and one tool's rename says nothing about another tool's accounts.
/// Keyed by the old name, the read after a rename took the switch for undone and the advice
/// for new, and told it again.
#[test]
fn a_rename_carries_what_was_said_about_the_account() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        claude("work", true, 100.0),
        claude("personal", false, 10.0),
        codex_account("work", true),
        codex_account("personal", false),
    ])));
    machine.switched = switched(ProviderId::Claude, "personal", "work", Vec::new());
    switch(&mut model, &mut machine, Tool::Claude, "work");
    machine.switched = switched(
        ProviderId::Codex,
        "codex/personal",
        "codex/work",
        Vec::new(),
    );
    switch(&mut model, &mut machine, Tool::Codex, "work");
    assert_eq!(tos(&model), ["work", "codex/work"]);
    let from = |model: &Hand| {
        model.state.last_switches[1]
            .restart
            .as_ref()
            .map(|restart| restart.from.clone())
    };
    let advice = |model: &Hand| model.state.advice.first().cloned().expect("advice");
    assert_eq!(from(&model).as_deref(), Some("personal"));
    assert_eq!(
        advice(&model).switch_to,
        Key::new(ProviderId::Claude, "personal")
    );

    // Each read after a rename fails here, so what is said is what the rename carried.
    machine.answer = Err(refusal("unreachable", "could not be reached", Vec::new()));

    model.send(rename(Tool::Claude, "personal", "spare"));
    model.run(&mut machine);
    assert_eq!(
        (advice(&model).instead, advice(&model).switch_to),
        ("spare".into(), Key::new(ProviderId::Claude, "spare"))
    );
    assert_eq!(
        from(&model).as_deref(),
        Some("personal"),
        "Codex's is another account"
    );
    model.send(rename(Tool::Codex, "personal", "home"));
    model.run(&mut machine);
    assert_eq!(from(&model).as_deref(), Some("home"));
    assert_eq!(
        advice(&model).instead,
        "spare",
        "Claude Code's is another account"
    );
    model.send(rename(Tool::Codex, "work", "job"));
    model.run(&mut machine);
    assert_eq!(tos(&model), ["work", "codex/job"]);
    assert_eq!(advice(&model).ran, "work");
    model.send(rename(Tool::Claude, "work", "office"));
    model.run(&mut machine);
    assert_eq!(tos(&model), ["office", "codex/job"]);
    assert_eq!(advice(&model).ran, "office");
    let told = Told::from([("claude/office/session/".to_owned(), 100)]);
    assert_eq!(model.state.told_this_launch, told);
    assert_eq!(model.state.told, told);
    assert_eq!(machine.kept.last(), Some(&told), "and kept so");

    machine.answer = Ok(status(vec![
        claude("office", true, 100.0),
        claude("spare", false, 10.0),
        codex_account("job", true),
        codex_account("home", false),
    ]));
    model.refresh(&mut machine);
    assert_eq!(tos(&model), ["office", "codex/job"], "still in use");
    let notice = model
        .shown()
        .notices
        .into_iter()
        .find(|notice| notice.id == "switch/codex")
        .expect("Codex's switch");
    assert!(
        notice
            .lines
            .iter()
            .any(|line| line.contains("keeps using home")),
        "{notice:?}"
    );
    let offered: Vec<String> = model
        .state
        .advice
        .iter()
        .map(|advice| advice.switch_to.qualified())
        .collect();
    assert_eq!(offered, ["claude/spare"]);
    assert_eq!(model.state.told, told, "and not told again");
    assert_eq!(machine.posted.len(), 1);
}

/// The same where Codex has a `work` too, for which the core says Claude Code's switch was to
/// `claude/work` (`switch/journal.rs` types it with `State::typed`): the rename carries what the
/// switch said, and the read after it, which finds the account in use under its new name,
/// keeps it.
#[test]
fn a_rename_carries_what_the_switch_said_where_another_tool_has_an_account_of_its_name() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        claude("work", true, 10.0),
        claude("personal", false, 10.0),
        codex_account("work", false),
    ])));
    let parked = warning("written_on_the_command_line", "on the argument line");
    machine.switched = switched(
        ProviderId::Claude,
        "personal",
        "claude/work",
        vec![parked.clone()],
    );
    switch(&mut model, &mut machine, Tool::Claude, "work");
    assert_eq!(tos(&model), ["work"]);

    machine.answer = Ok(status(vec![
        claude("office", true, 10.0),
        claude("personal", false, 10.0),
        codex_account("work", false),
    ]));
    model.send(rename(Tool::Claude, "work", "office"));
    model.run(&mut machine);
    assert_eq!(tos(&model), ["office"], "still in use, under its new name");
    assert_eq!(model.state.last_switches[0].warnings, [parked]);
}

// What the Swift model did not do.

/// A name is saved without the white space around it, as the sheet's Save offers it, and a
/// name with nothing in it, or a rename to the name an account has, saves nothing. Enrolling
/// takes no name at all.
#[test]
fn a_name_is_saved_as_its_sheet_offers_it() {
    let mut model = Hand::new();
    assert_eq!(model.send(rename(Tool::Claude, "work", " \n")), []);
    assert_eq!(model.send(rename(Tool::Claude, "work", " work ")), []);
    assert_eq!(
        model.send(enrol(Tool::Codex)),
        [Job::Enrol {
            tool: ProviderId::Codex,
            again: None,
            from: None,
            reopen: None,
        }]
    );
    assert_eq!(
        model.send(rename(Tool::Claude, "work", " office ")),
        [Job::Rename {
            account: Key::new(ProviderId::Claude, "work"),
            to: "office".into(),
            from: None,
        }]
    );
}

/// A name being saved cannot be withdrawn, so its sheet says it is saving, which holds its
/// buttons back, and a second Save from it saves nothing until the first has answered, as
/// NameSheets.swift's `saving` held them back.
#[test]
fn a_sheet_saving_a_name_holds_back_until_it_answers() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, naming(Tool::Claude, "acme"));
    let jobs = model.send(rename(Tool::Claude, "acme", "work"));
    assert_eq!(jobs.len(), 1);
    assert!(model.shown().sheet_text.expect("the sheet").saving);
    assert_eq!(model.send(rename(Tool::Claude, "acme", "work")), [], "once");

    machine.renaming = Err(refusal("label_taken", "Taken.", Vec::new()));
    let job = model.next();
    let answer = machine.answer(job);
    model.give(answer);
    let shown = model.shown();
    assert!(!shown.sheet_text.expect("the sheet").saving);
    assert!(shown.sheet_failure.is_some());
    assert_eq!(
        model.send(rename(Tool::Claude, "acme", "work")).len(),
        1,
        "and again"
    );
}

#[test]
fn a_new_name_for_the_account_just_added_is_a_rename() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, naming(Tool::Claude, "acme"));
    let to = crate::present::check_name(naming(Tool::Claude, "acme"), Tool::Claude, "work".into())
        .intent
        .expect("a rename");
    model.send(to);
    model.run(&mut machine);
    assert_eq!(
        machine.renamed,
        [("claude/acme".to_owned(), "work".to_owned())]
    );
    assert_eq!(model.shown().sheet, None);
}

#[test]
fn saving_the_name_unchanged_renames_nothing() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, naming(Tool::Claude, "acme"));
    let unchanged =
        crate::present::check_name(naming(Tool::Claude, "acme"), Tool::Claude, " acme".into())
            .intent
            .expect("the sheet's button");
    assert_eq!(model.send(unchanged), []);
    assert!(machine.renamed.is_empty());
    assert_eq!(model.shown().sheet, None);
}

#[test]
fn a_name_that_cannot_be_saved_once_its_sheet_has_gone_is_said_in_the_window() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.renaming = Err(refusal("label_taken", "Taken too.", Vec::new()));

    put_up(&mut model, &mut machine, renaming(Tool::Claude, "work"));
    model.send(rename(Tool::Claude, "work", "office"));
    put_up(&mut model, &mut machine, Sheet::Add { tool: None });
    let shown = model.shown();
    assert_eq!(shown.sheet_failure, None, "not in another sheet");
    assert_eq!(
        model.state.presented.clone().map(|failure| failure.doing),
        Some(Doing::Rename {
            account: Key::new(ProviderId::Claude, "work")
        })
    );
}

/// A save whose job came to nothing is said as a failure of its own, where it was asked.
#[test]
fn a_save_that_came_to_nothing_says_so() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, renaming(Tool::Claude, "work"));
    let jobs = model.send(rename(Tool::Claude, "work", "office"));
    let job = jobs.into_iter().next().expect("the rename");
    model.give(Answer::Lost(job));
    let shown = model.shown();
    let failure = shown.sheet_failure.expect("said in the sheet");
    assert_eq!(
        failure.title,
        words::could_not(&Doing::Rename {
            account: Key::new(ProviderId::Claude, "work")
        })
    );
    assert_eq!(failure.message, words::NOT_KNOWN_HOW_IT_WENT);
    assert!(!shown.sheet_text.expect("the sheet").saving);
}

/// `work` in use and `spare` beside it, as the reads in the config update's tests have them.
fn work_in_use() -> Vec<Account> {
    vec![
        account(Some("work")).signed_in().build(),
        account(Some("spare")).build(),
    ]
}

fn names_another() -> crate::Warning {
    warning(
        "config_names_another",
        "Claude Code’s config names `spare`, and the login Claude Code has stored is `work`’s.",
    )
}

/// The button on the notice that says Claude Code's config names another account.
fn the_update(model: &Hand) -> Intent {
    model
        .shown()
        .notices
        .into_iter()
        .flat_map(|notice| notice.actions)
        .find(|action| matches!(action.intent, Intent::UpdateConfig { .. }))
        .expect("offered")
        .intent
}

fn titles(model: &Hand) -> Vec<String> {
    model
        .shown()
        .notices
        .into_iter()
        .map(|notice| notice.title)
        .collect()
}

/// Writing the account in use into Claude Code's config moves no login, so it is no switch:
/// the row of the account in use never reads as switching while it runs, no account is
/// switched to, and no notice says "Switched to work". What it warned of that the read after
/// it says as well, such as a file behind the keychain, which every change and read carries,
/// is said once.
#[test]
fn updating_claude_codes_config_is_no_switch() {
    let behind = warning(
        "fallback_login",
        "/Users/you/.claude/.credentials.json holds another Claude Code login.",
    );
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(warned(
        work_in_use(),
        vec![names_another(), behind.clone()],
    )));
    model.refresh(&mut machine);

    model.send(the_update(&model));
    let shown = model.shown();
    assert!(!model.state.switch_under_way());
    let rows: Vec<(String, bool)> = shown
        .sections
        .into_iter()
        .flat_map(|section| section.accounts)
        .map(|row| (row.summary.clone(), row.switching()))
        .collect();
    assert!(
        rows.iter()
            .all(|(summary, switching)| summary != words::SWITCHING_NOW && !switching),
        "{rows:?}"
    );

    let behind_again = behind.clone();
    machine.updating_config = Ok(vec![behind.clone()]);
    machine.answer = Ok(warned(work_in_use(), vec![behind]));
    model.run(&mut machine);
    assert_eq!(machine.configs_updated, ["claude/work"]);
    assert!(machine.switched_to.is_empty());
    assert!(model.state.last_switches.is_empty());
    let titles: Vec<String> = model
        .on_a_mac()
        .notices
        .into_iter()
        .map(|notice| notice.title)
        .collect();
    assert_eq!(titles, [words::warning_heading(&behind_again)]);
}

/// A config that could not be written is said beside the read after the update, which still
/// says the config names another account, under a title of its own and never as a switch,
/// until the next read.
#[test]
fn a_config_that_could_not_be_updated_is_said_beside_the_read_after() {
    let not_written = warning(
        "config_write_failed",
        "Claude Code's config at /Users/you/.claude.json could not be updated (disk full).",
    );
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(warned(work_in_use(), vec![names_another()])));
    model.refresh(&mut machine);

    machine.updating_config = Ok(vec![not_written.clone()]);
    model.send(the_update(&model));
    model.run(&mut machine);
    let names_another_heading = words::warning_heading(&names_another());
    assert_eq!(
        titles(&model),
        [names_another_heading, words::warning_heading(&not_written)]
    );
    assert_eq!(model.shown().notices[1].lines, [not_written.message]);
    assert!(model.state.last_switches.is_empty());

    model.refresh(&mut machine);
    assert_eq!(titles(&model), [names_another_heading]);
}

/// Pressed once another account is in use, as after a switch that landed before the press,
/// the update writes nothing and says so in the window, as a refused change is said.
#[test]
fn a_config_update_refused_is_said_in_the_window() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(warned(work_in_use(), vec![names_another()])));
    model.refresh(&mut machine);

    machine.updating_config = Err(refusal(
        "account_not_in_use",
        "`work` is not signed in now, so Pitboard left Claude Code's config as it is.",
        Vec::new(),
    ));
    model.send(update_config(Tool::Claude, "work"));
    model.run(&mut machine);
    let refused = model.state.presented.clone().expect("said");
    assert_eq!(refused.doing, Doing::UpdateConfig);
    assert_eq!(refused.code.as_deref(), Some("account_not_in_use"));
    assert!(model.state.last_switches.is_empty());
    assert!(machine.switched_to.is_empty());
}

// Recording the account an app shows, which reads its data folder only while it is closed.
fn recording(model: &mut Hand, machine: &mut Stub) {
    model.refresh(machine);
    model.send(enrol(Tool::Desktop));
    model.run(machine);
    let question = model.shown().quit_question.expect("asked first");
    model.send(question.confirmed);
    model.run(machine);
}

#[test]
fn recording_the_account_an_app_shows_asks_before_it_quits_the_app() {
    let mut model = Hand::new();
    let mut machine = desktop_machine(true);
    model.refresh(&mut machine);
    let jobs = model.send(enrol(Tool::Desktop));
    assert_eq!(
        jobs,
        [Job::Holding {
            account: Key::new(ProviderId::Desktop, ""),
            then: After::Enrol {
                tool: ProviderId::Desktop,
                again: None,
                from: None,
            },
        }]
    );
    model.run(&mut machine);
    assert!(
        machine.enrolled.is_empty(),
        "nothing read before the answer"
    );
    assert_eq!(
        model
            .on_a_mac()
            .quit_question
            .expect("asked first")
            .question
            .title,
        words::quit_to_sign_in("Claude", None)
    );
    let mut model = Hand::new();
    recording(&mut model, &mut machine);
    assert_eq!(machine.enrolled, ["desktop/"]);
    assert!(model.asked.contains(&Job::Enrol {
        tool: ProviderId::Desktop,
        again: None,
        from: None,
        reopen: Some(StandInApps::copy_of(CLAUDE)),
    }));
}

#[test]
fn a_recording_whose_app_does_not_quit_reads_nothing_and_lets_its_sheet_go() {
    let adding = Sheet::Add {
        tool: Some(Tool::Desktop),
    };
    for (quits, lingers, lost, message, asked) in quits_failed() {
        let mut model = Hand::new();
        let mut machine = desktop_machine(true);
        machine.answer = Ok(status(vec![claude("work", true, 10.0)]));
        machine.apps = StandInApps::new(&[CLAUDE], quits);
        machine.lingers = lingers;
        model.refresh(&mut machine);
        put_up(&mut model, &mut machine, adding.clone());
        model.send(Intent::SignIn {
            tool: Tool::Desktop,
            again: None,
        });
        model.run(&mut machine);
        let question = model.shown().quit_question.expect("asked");
        model.send(question.confirmed);
        if lost {
            let quit = model.take(|job| matches!(job, Job::Quit { .. }));
            model.give(Answer::Lost(quit));
        }
        model.run(&mut machine);
        assert!(machine.enrolled.is_empty(), "{message}");
        let shown = model.on_a_mac();
        assert_eq!(shown.sheet, Some(adding.clone()));
        let failure = shown.sheet_failure.expect("said in the sheet");
        assert_eq!(
            failure.title,
            words::could_not(&Doing::SignIn { again: None })
        );
        assert_eq!(failure.message, message);
        let form = shown.sheet_text.expect("the form");
        assert!(!form.saving, "{message}");
        assert_eq!(form.progress, None);
        assert_eq!(machine.apps.asked(), asked);
        machine.changed += 1;
        model.notice(&mut machine);
        assert_eq!(model.count(offline_read), 1, "the index is not held");
        model.send(Intent::CloseSheet);
        assert_eq!(model.shown().sheet, None, "{message}");
    }
}

#[test]
fn the_app_quit_to_record_an_account_is_opened_only_after_a_switch_asked_meanwhile() {
    let mut model = Hand::new();
    let mut machine = desktop_machine(true);
    machine.switched = switched(
        ProviderId::Desktop,
        "desktop/work",
        "desktop/home",
        Vec::new(),
    );
    model.refresh(&mut machine);
    model.send(enrol(Tool::Desktop));
    model.run(&mut machine);
    let question = model.shown().quit_question.expect("asked first");
    model.send(question.confirmed);
    let quit = model.next();
    let answer = machine.answer(quit);
    model.give(answer);
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Desktop, "home"),
    });
    model.run_but(&mut machine, a_switch);
    assert_eq!(machine.enrolled, ["desktop/"]);
    let switch = model.take(a_switch);
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}")],
        "nothing opens Claude while the switch runs"
    );
    let answer = machine.answer(switch);
    model.give(answer);
    model.run(&mut machine);
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}"), format!("open {CLAUDE}")]
    );
}

#[test]
fn the_app_quit_to_record_an_account_is_opened_again_behind() {
    for enrolling in [
        enrolled_as("desktop", EnrolledAs::Current, Vec::new()),
        Err(refusal("login_in_doubt", "in doubt", Vec::new())),
    ] {
        let mut model = Hand::new();
        let mut machine = desktop_machine(true);
        machine.enrolling_current = enrolling;
        recording(&mut model, &mut machine);
        assert_eq!(
            machine.apps.asked(),
            [format!("quit {CLAUDE}"), format!("open {CLAUDE}")]
        );
    }
}
