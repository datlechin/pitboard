//! Signing in, and the sheet a sign-in is started from, as the Swift model did them: its tests
//! on those, each under its own name in snake case, driven through `State::apply` by hand.
//! A sign-in's thread answers once its tool has started, then with each piece of what the
//! tool says, then once it has stopped saying anything, and a test hands those answers on in
//! whatever order the Swift tests reached with gates. Where a Swift test also checked what the
//! window says of it, which comes with the model's wording, the rest of it is kept here.

use super::changing::a_look_landing_after;
use super::lanes::Lane;
use super::state::{After, Answer, Job};
use super::switching::a_read_that_started_before;
use super::testing::machine::{
    Hand, Stub, a_look_or_a_read, any_read, desktop_machine, installed_ask,
};
use super::testing::platform::StandInApps;
use super::testing::records::{
    CLAUDE, awaiting, claude, claude_code, claude_desktop, codex, codex_account, desktop_account,
    desktop_warning, enrolled_as, mac_app, refusal, status, still_running, switched, warning,
};
use super::{
    Cause, Doing, Intent, Place, QuitQuestion, RestartNeeded, RunningSignIn, Sheet, SignedIn,
    WindowRequest,
};
use crate::AccountKey;
use crate::EnrolledAs;
use crate::Front;
use crate::Tool;
use crate::present::words;
use pitboard_core::provider::ProviderId;
use pitboard_core::state::Key;
use pitboard_core::switch::WaitStep;

// `claude auth login`'s prompt for a code (`sign_in_output`).
const PROMPT: &str = "Paste code here if prompted > ";

// `claude auth login`'s refusal of a code typed back (`sign_in_takes_another_code`).
const REFUSED: &str =
    "That doesn't look like the full code. Copy all of it, including the # in the middle.\n";

/// An address Codex prints for a person to open.
const CODEX_ADDRESS: &str = "https://auth.openai.com/oauth/authorize?state=x\n";

// A sign-in of `tool`, again to the account `again` names or to a new one.
fn sign_in(tool: Tool, again: Option<&str>) -> Intent {
    Intent::SignIn {
        tool,
        again: again.map(str::to_owned),
    }
}

fn paste(code: &str) -> Intent {
    Intent::PasteCode { code: code.into() }
}

fn present(sheet: Sheet) -> Intent {
    Intent::PresentSheet { sheet }
}

pub(super) fn add(tool: Option<Tool>) -> Sheet {
    Sheet::Add { tool }
}

/// Puts `sheet` up and answers what that asks.
fn put_up(model: &mut Hand, machine: &mut Stub, sheet: Sheet) {
    model.send(present(sheet));
    model.run(machine);
}

/// Asks for a sign-in of `provider`'s tool, again for `again`, and answers its start: the id
/// it was given.
fn starts(model: &mut Hand, machine: &mut Stub, tool: Tool, again: Option<&str>) -> u64 {
    let jobs = model.send(sign_in(tool, again));
    let [Job::SignIn { id, .. }] = &jobs[..] else {
        panic!("one sign-in asked for: {jobs:?}");
    };
    model.run(machine);
    *id
}

/// The sign-in under way, as the snapshot shows it.
fn running(model: &Hand) -> RunningSignIn {
    model.shown().signing_in.expect("a sign-in under way")
}

fn code_refused(model: &Hand) -> bool {
    model.state.signing().is_some_and(|s| s.code_refused())
}

/// The tool of the sign-in `id` says `text`, as its thread hands it on.
fn says(model: &mut Hand, id: u64, text: &str) {
    model.give(Answer::SignInSaid {
        id,
        text: text.into(),
        step: None,
    });
}

/// The tool of the sign-in `id` has stopped saying anything, and everything that leads to.
fn ends(model: &mut Hand, machine: &mut Stub, id: u64) {
    model.give(Answer::SignInQuiet { id });
    model.run(machine);
}

/// A sign-in from start to finish, its tool saying `said` on the way, as the Swift tests
/// awaited `signIn`.
pub(super) fn signs_in(
    model: &mut Hand,
    machine: &mut Stub,
    tool: Tool,
    again: Option<&str>,
    said: &[&str],
) {
    let id = starts(model, machine, tool, again);
    for text in said {
        says(model, id, text);
    }
    ends(model, machine, id);
}

fn sign_in_over(job: &Job) -> bool {
    matches!(job, Job::SignInOver { .. })
}

/// What a sign-in to `label` again by the tool, not in its app, kept of it.
fn signed_in_again(label: &str) -> SignedIn {
    SignedIn {
        label: label.into(),
        again: true,
        in_its_app: false,
    }
}

/// A sign-in that cannot start says why in the sheet that started it, which stays up to say it,
/// and leaves nothing half-shown.
#[test]
fn a_sign_in_that_cannot_start_is_reported() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.starting = Err(refusal(
        "sign_in_not_isolated",
        "a sign-in here would write over the login in use",
        Vec::new(),
    ));
    put_up(&mut model, &mut machine, add(None));
    starts(&mut model, &mut machine, Tool::Claude, None);

    let shown = model.shown();
    assert_eq!(machine.signed_in, ["claude/"]);
    assert_eq!(shown.signing_in, None);
    assert_eq!(shown.sheet, Some(add(None)));
    let failure = shown.sheet_failure.expect("said in the sheet");
    assert_eq!(
        failure.title,
        words::could_not(&Doing::SignIn { again: None })
    );
    assert_eq!(
        failure.message,
        "a sign-in here would write over the login in use"
    );
    assert_eq!(model.sheet_failure_code(), Some("sign_in_not_isolated"));
    assert_eq!(model.state.presented, None, "not in an alert over it");
    assert_eq!(model.state.failure, None);
}

// The core found no program where the last look did: the sheet says so under the tool, as it
// would have before Sign In, and Pitboard looks again.
#[test]
fn a_sign_in_whose_program_has_gone_says_so_under_its_tool() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.found = vec![claude_code(), codex()];
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    let recovered = warning(
        "interrupted_switch_undone",
        "an earlier switch was interrupted",
    );
    machine.starting = Err(refusal(
        "codex_program_missing",
        "`codex` is not on this machine",
        vec![recovered.clone()],
    ));
    machine.found = vec![claude_code()];
    let asked = model.count(installed_ask);
    starts(&mut model, &mut machine, Tool::Codex, None);

    let shown = model.shown();
    assert_eq!(shown.sheet_failure, None, "said under the tool instead");
    assert_eq!(
        model.state.warnings,
        [recovered],
        "and what it found on the way"
    );
    let sheet = shown.sheet_text.expect("the sheet");
    let tool = sheet
        .tools
        .iter()
        .find(|t| t.code == "codex")
        .expect("codex");
    assert!(tool.missing.is_some(), "{tool:?}");
    assert_eq!(model.count(installed_ask), asked + 1, "and looks again");
}

// A look under way when the core says a program has gone was asked before it went: its answer
// leaves the tool missing, and Pitboard looks once more.
#[test]
fn a_look_under_way_when_a_program_goes_leaves_it_missing() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.found = vec![claude_code(), codex()];
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    model.send(Intent::LookForTools);
    let look = model.take(installed_ask);
    let before = machine.answer(look);
    machine.starting = Err(refusal(
        "codex_program_missing",
        "`codex` is not on this machine",
        Vec::new(),
    ));
    machine.found = vec![claude_code()];
    model.send(sign_in(Tool::Codex, None));
    model.run_but(&mut machine, installed_ask);

    model.give(before);
    let codex_missing = |model: &Hand| {
        model
            .shown()
            .sheet_text
            .and_then(|text| text.tools.into_iter().find(|tool| tool.code == "codex"))
            .is_some_and(|tool| tool.missing.is_some())
    };
    assert!(
        codex_missing(&model),
        "not brought back by an answer from before"
    );
    let again = model.take(installed_ask);
    model.give(machine.answer(again));
    assert!(codex_missing(&model));
}

// A failure is about what was asked, so it goes once the name or the tool changes.
#[test]
fn a_failure_goes_once_the_form_changes() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.starting = Err(refusal("sign_in_not_isolated", "not here", Vec::new()));
    put_up(&mut model, &mut machine, add(None));
    starts(&mut model, &mut machine, Tool::Claude, None);
    assert!(model.shown().sheet_failure.is_some());

    model.send(Intent::DismissSheetFailure);
    assert_eq!(model.shown().sheet_failure, None);
    assert_eq!(model.shown().sheet, Some(add(None)), "the sheet stays");
}

// Someone told a tool is missing installs it elsewhere and comes back: the sheet looks again,
// and only a sheet that signs in does.
#[test]
fn a_sheet_that_signs_in_looks_for_tools_again_when_asked() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.found = vec![claude_code()];
    model.refresh(&mut machine);
    assert_eq!(model.send(Intent::LookForTools), [], "no sheet");

    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    machine.found = vec![claude_code(), codex()];
    assert_eq!(model.send(Intent::LookForTools), [Job::AskInstalled]);
    model.run(&mut machine);
    assert_eq!(model.state.installed, Some(vec![claude_code(), codex()]));

    model.send(Intent::CloseSheet);
    put_up(
        &mut model,
        &mut machine,
        Sheet::Rename {
            account: AccountKey::new(Tool::Claude, "work"),
        },
    );
    assert_eq!(
        model.send(Intent::LookForTools),
        [],
        "a rename signs nothing in"
    );
}

/// Codex's sign-in prints an address and reads nothing, so the tool is named to the core, and
/// the sign-in finishes and enrols.
#[test]
fn a_codex_sign_in_is_for_codex() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    signs_in(
        &mut model,
        &mut machine,
        Tool::Codex,
        None,
        &[CODEX_ADDRESS],
    );
    assert_eq!(machine.signed_in, ["codex/"]);
    assert_eq!(machine.over, [(1, true)], "finished and enrolled");
    assert_eq!(model.shown().signing_in, None);
}

// The sheet's button starts it with the tool alone.
#[test]
fn adding_starts_a_sign_in_before_any_name() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    let start = crate::present::check_name(add(Some(Tool::Codex)), Tool::Codex, String::new())
        .intent
        .expect("Sign In");
    assert_eq!(
        model.send(start),
        [Job::SignIn {
            id: 1,
            tool: ProviderId::Codex,
            again: None,
        }]
    );
}

#[test]
fn once_enrolled_the_name_sheet_starts_on_the_name_the_core_picked() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    machine.enrolling = enrolled_as("acme", EnrolledAs::SignedIn, Vec::new());
    signs_in(
        &mut model,
        &mut machine,
        Tool::Codex,
        None,
        &[CODEX_ADDRESS],
    );
    let shown = model.shown();
    assert_eq!(
        shown.sheet,
        Some(Sheet::Name {
            account: AccountKey::new(Tool::Codex, "acme"),
            email: "w@example.com".into()
        })
    );
    let text = shown.sheet_text.expect("the name");
    assert_eq!(text.name, "acme");
    assert_eq!(text.message, words::naming("w@example.com", "Codex"));
}

// An add that met an account enrolled already signed that account in again.
#[test]
fn a_sign_in_to_an_account_enrolled_already_asks_for_no_name() {
    for (again, sheet) in [
        (
            Some("work"),
            Sheet::SignInAgain {
                account: AccountKey::new(Tool::Codex, "work"),
            },
        ),
        (None, add(Some(Tool::Codex))),
    ] {
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(vec![codex_account("work", false)])));
        put_up(&mut model, &mut machine, sheet);
        machine.enrolling = enrolled_as("work", EnrolledAs::Renewed, Vec::new());
        signs_in(
            &mut model,
            &mut machine,
            Tool::Codex,
            again,
            &[CODEX_ADDRESS],
        );
        assert_eq!(model.shown().sheet, None, "{again:?}");
    }
}

/// Signing in again to the account in use puts its new login in use at once. It says so, and
/// what the core warned about sessions still on the old login stays beside it until the tool
/// has another account in use, the way a switch's warning does, rather than among the read's
/// warnings, which the next read replaces. The notice comes with what the window says.
#[test]
fn a_sign_in_to_the_account_in_use_says_its_new_login_is_in_use() {
    let old_login = warning(
        "sessions_keep_old_login",
        "2 `codex` sessions started before this sign-in are still running and still using \
         `codex/work`'s old login.",
    );
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![codex_account("work", true)])));
    machine.enrolling = enrolled_as(
        "work",
        EnrolledAs::InUse { again: true },
        vec![old_login.clone()],
    );
    signs_in(
        &mut model,
        &mut machine,
        Tool::Codex,
        Some("work"),
        &[CODEX_ADDRESS],
    );

    let [last] = &model.state.last_switches[..] else {
        panic!("what the sign-in said: {:#?}", model.state.last_switches);
    };
    assert_eq!(
        (last.provider, &last.to),
        (ProviderId::Codex, &Key::new(ProviderId::Codex, "work"))
    );
    assert_eq!(last.said, Some(signed_in_again("work")));
    assert_eq!(last.restart, None, "nothing switched away from anything");
    assert_eq!(last.follows_at, None);
    assert_eq!(last.warnings, std::slice::from_ref(&old_login));
    assert!(
        !model.state.warnings.contains(&old_login),
        "said once, with the sign-in"
    );
}

/// A browser often signs in to the session it already has, so the account signed in now can be
/// enrolled by a sign-in under a new name. It says it was enrolled, not signed in to again.
#[test]
fn a_first_sign_in_to_the_account_in_use_says_it_was_enrolled() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![codex_account("work", true)])));
    machine.enrolling = enrolled_as("work", EnrolledAs::InUse { again: false }, Vec::new());
    signs_in(&mut model, &mut machine, Tool::Codex, None, &[]);
    assert_eq!(
        model.state.last_switches[0].said,
        Some(SignedIn {
            label: "work".into(),
            again: false,
            in_its_app: false,
        })
    );
}

/// The tool did not switch, so what its last switch said about sessions still using the account
/// it left is still true, and stays: the restart it asked for, and the warning not to sign out
/// inside one. The sign-in's own count of the same sessions, naming this account's old login,
/// would contradict it and is not added.
#[test]
fn a_sign_in_to_the_account_in_use_keeps_what_the_last_switch_said() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        codex_account("work", true),
        claude("personal", false, 0.0),
    ])));
    machine.switched = switched(
        ProviderId::Codex,
        "codex/personal",
        "codex/work",
        vec![still_running()],
    );
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Codex, "work"),
    });
    model.run(&mut machine);

    let old_login = warning("sessions_keep_old_login", "2 sessions");
    let parked = warning("written_on_the_command_line", "on the argument line");
    machine.enrolling = enrolled_as(
        "work",
        EnrolledAs::InUse { again: true },
        vec![old_login, parked.clone()],
    );
    signs_in(&mut model, &mut machine, Tool::Codex, Some("work"), &[]);

    let [last] = &model.state.last_switches[..] else {
        panic!("one tool's: {:#?}", model.state.last_switches);
    };
    assert_eq!(
        last.restart,
        Some(RestartNeeded {
            program: "codex".into(),
            from: "personal".into(),
        })
    );
    assert_eq!(last.said, Some(signed_in_again("work")));
    assert_eq!(last.warnings, [still_running(), parked]);
}

/// Where Codex has a `work` too, the core says Claude Code's switch was to `claude/work`
/// (`switch/journal.rs` types it with `State::typed`). A sign-in to that account is to the one
/// the switch put in use, so it keeps what the switch said: when sessions follow, and what it
/// warned about.
#[test]
fn a_sign_in_keeps_what_the_last_switch_said_where_another_tool_has_an_account_of_its_name() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        claude("work", true, 0.0),
        claude("personal", false, 0.0),
        codex_account("work", false),
    ])));
    let parked = warning("written_on_the_command_line", "on the argument line");
    machine.switched = switched(
        ProviderId::Claude,
        "personal",
        "claude/work",
        vec![parked.clone()],
    );
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Claude, "work"),
    });
    model.run(&mut machine);
    let follows_at = model.state.last_switches[0].follows_at;
    assert!(follows_at.is_some(), "Claude Code's sessions follow");

    machine.enrolling = enrolled_as("work", EnrolledAs::InUse { again: true }, Vec::new());
    signs_in(&mut model, &mut machine, Tool::Claude, Some("work"), &[]);

    let [last] = &model.state.last_switches[..] else {
        panic!("one tool's: {:#?}", model.state.last_switches);
    };
    assert_eq!(last.follows_at, follows_at);
    assert_eq!(last.said, Some(signed_in_again("work")));
    assert_eq!(last.warnings, [parked]);
}

/// A sign-in to the account in use that could not tell what still runs Codex says so beside
/// the sign-in, as a count of sessions is said. Where Codex's last switch could not tell
/// either, the sign-in says nothing more: the switch's warning is about the same sessions,
/// and keeps what not to do in them, so the notice says it once.
#[test]
fn a_sign_in_that_could_not_tell_what_runs_says_it_once() {
    let switch_untold = warning(
        "sessions_unknown",
        "Pitboard could not tell whether Codex sessions started before this switch are \
         still running.",
    );
    let sign_in_untold = warning(
        "sessions_unknown",
        "Pitboard could not tell whether Codex sessions started before this sign-in are \
         still running.",
    );

    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![codex_account("work", true)])));
    machine.enrolling = enrolled_as(
        "work",
        EnrolledAs::InUse { again: true },
        vec![sign_in_untold.clone()],
    );
    signs_in(&mut model, &mut machine, Tool::Codex, Some("work"), &[]);
    let [last] = &model.state.last_switches[..] else {
        panic!("what the sign-in said: {:#?}", model.state.last_switches);
    };
    assert_eq!(last.warnings, std::slice::from_ref(&sign_in_untold));

    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        codex_account("work", true),
        claude("personal", false, 0.0),
    ])));
    machine.switched = switched(
        ProviderId::Codex,
        "codex/personal",
        "codex/work",
        vec![switch_untold.clone()],
    );
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Codex, "work"),
    });
    model.run(&mut machine);
    machine.enrolling = enrolled_as(
        "work",
        EnrolledAs::InUse { again: true },
        vec![sign_in_untold],
    );
    signs_in(&mut model, &mut machine, Tool::Codex, Some("work"), &[]);

    let shown = model.shown();
    let [last] = &model.state.last_switches[..] else {
        panic!("one tool's: {:#?}", model.state.last_switches);
    };
    assert_eq!(last.warnings, std::slice::from_ref(&switch_untold));
    let notice = shown
        .notices
        .iter()
        .find(|notice| notice.id == "switch/codex")
        .unwrap_or_else(|| panic!("the switch's notice: {:#?}", shown.notices));
    assert_eq!(
        notice.lines,
        [
            words::signed_in_now("work", true, None),
            words::restart_notice("codex", "personal"),
            switch_untold.message,
        ]
    );
}

/// A sign-in that parked its login rather than put it in use says why, after the read that
/// follows it, which would otherwise put the warning away.
#[test]
fn a_sign_in_that_was_parked_says_what_it_warned_about() {
    let untold = warning(
        "sign_in_parked_not_in_use",
        "Codex goes on with the login it has",
    );
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![codex_account("work", true)])));
    machine.enrolling = enrolled_as("work", EnrolledAs::Renewed, vec![untold.clone()]);
    let id = starts(&mut model, &mut machine, Tool::Codex, Some("work"));
    model.give(Answer::SignInQuiet { id });
    model.run_but(&mut machine, any_read);
    assert!(model.state.warnings.is_empty(), "not before the read lands");
    let read = model.take(any_read);
    model.give(machine.answer(read));

    assert_eq!(model.state.warnings, [untold]);
    assert!(model.state.last_switches.is_empty());
}

/// From the sheet a sign-in is started from, a sign-in refused before it started says what that
/// refusal found on the way, such as a switch interrupted earlier and finished now, not only
/// why it was refused. The panel says it too, since what was found is about the machine and
/// outlives the sheet.
#[test]
fn a_refused_sign_in_says_what_it_found_on_the_way() {
    let recovered = warning(
        "interrupted_switch_undone",
        "an earlier switch was interrupted",
    );
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.starting = Err(refusal(
        "sign_in_not_isolated",
        "a sign-in here would write over the login in use",
        vec![recovered.clone()],
    ));
    put_up(&mut model, &mut machine, add(None));
    starts(&mut model, &mut machine, Tool::Claude, None);

    let shown = model.shown();
    let failure = shown.sheet_failure.expect("said in the sheet");
    assert_eq!(
        failure.message,
        "a sign-in here would write over the login in use"
    );
    assert_eq!(failure.warnings, std::slice::from_ref(&recovered.message));
    assert_eq!(model.state.warnings, [recovered]);
}

/// A sign-in of another account adds a row and says nothing more.
#[test]
fn a_sign_in_of_another_account_says_nothing_more() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![codex_account("work", true)])));
    signs_in(
        &mut model,
        &mut machine,
        Tool::Codex,
        None,
        &[CODEX_ADDRESS],
    );
    let shown = model.shown();
    assert!(model.state.last_switches.is_empty());
    assert!(model.state.warnings.is_empty());
    assert_eq!((&model.state.presented, shown.sheet_failure), (&None, None));
}

/// Whether a code is asked for is the core's to read, in each tool's own words, and its cases
/// are the core's tests. The sheet asks it about the tool being signed in to, and a code typed
/// back is not asked for again. What is typed goes to the tool on the lane of sign-in calls,
/// apart from the actor and from the sign-in's own thread, which waits on the browser.
#[test]
fn a_code_is_asked_for_only_where_the_tool_takes_one() {
    for (tool, takes) in [(Tool::Claude, true), (Tool::Codex, false)] {
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(Vec::new())));
        let id = starts(&mut model, &mut machine, tool, None);
        says(&mut model, id, PROMPT);
        assert_eq!(running(&model).wants_code, takes, "{tool:?}");

        let typed = model.send(paste("abc"));
        if takes {
            assert_eq!(
                typed,
                [Job::PasteCode {
                    id,
                    code: "abc".into()
                }]
            );
            assert_eq!(typed[0].lane(), Lane::SignInCalls);
            assert!(!running(&model).wants_code, "asked once");
        } else {
            assert_eq!(typed, [], "nothing is typed to a tool that reads nothing");
        }
        ends(&mut model, &mut machine, id);
        assert_eq!(model.shown().signing_in, None);
    }
}

/// Cancel stops the tool on the lane of sign-in calls: stopping waits for the tool, and a Codex
/// sign-in waiting on the browser held the whole app while it did. What the stopped tool leaves
/// behind is not a failure to report, and nothing is enrolled.
#[test]
fn a_cancelled_sign_in_stops_the_tool_and_reports_nothing() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let id = starts(&mut model, &mut machine, Tool::Codex, None);
    says(&mut model, id, CODEX_ADDRESS);
    assert!(running(&model).url.is_some());

    let stop = model.send(Intent::CancelSignIn);
    assert_eq!(stop, [Job::StopSignIn { id }]);
    assert_eq!(stop[0].lane(), Lane::SignInCalls);
    assert_eq!(model.shown().signing_in, None);
    model.run(&mut machine);
    ends(&mut model, &mut machine, id);

    assert_eq!(machine.stopped, [id], "the tool is stopped");
    assert_eq!(machine.over, [(id, false)], "and nothing is enrolled");
    let shown = model.shown();
    assert!(model.state.warnings.is_empty());
    assert_eq!((&model.state.presented, shown.sheet_failure), (&None, None));
    assert_eq!(
        model.count(any_read),
        0,
        "nothing changed, so nothing is read"
    );
}

/// An account whose parked login can no longer be used is signed in to again through the
/// sign-in a new account gets, so the address Codex prints shows the same way. The sheet has
/// the label alone, and the core is given it with its tool once, as for a new account. The
/// row's action comes with what the window says.
#[test]
fn an_account_that_cannot_be_switched_to_is_signed_in_to_again() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![
        codex_account("personal", true),
        codex_account("work", false),
        claude("spare", false, 0.0),
    ])));
    model.refresh(&mut machine);
    let again = Sheet::SignInAgain {
        account: AccountKey::new(Tool::Codex, "work"),
    };
    put_up(&mut model, &mut machine, again);
    machine.enrolling = enrolled_as("work", EnrolledAs::Renewed, Vec::new());
    let id = starts(&mut model, &mut machine, Tool::Codex, Some("work"));
    says(&mut model, id, CODEX_ADDRESS);
    let shown = running(&model);
    assert_eq!(machine.signed_in, ["codex/work"]);
    let signing = model.state.signing().expect("a sign-in");
    assert_eq!(
        (signing.tool, signing.again.as_deref()),
        (ProviderId::Codex, Some("work"))
    );
    assert!(shown.url.is_some());
    ends(&mut model, &mut machine, id);
    assert_eq!(machine.over, [(id, true)]);
    assert_eq!(model.shown().signing_in, None);
    assert_eq!(model.shown().sheet, None);

    let spare = Sheet::SignInAgain {
        account: AccountKey::new(Tool::Claude, "spare"),
    };
    put_up(&mut model, &mut machine, spare);
    signs_in(&mut model, &mut machine, Tool::Claude, Some("spare"), &[]);
    assert_eq!(machine.signed_in, ["codex/work", "claude/spare"]);
}

/// One sign-in at a time. A second asked for while one runs would take the place of the one on
/// screen and leave the first tool waiting on a browser with nothing to stop it.
#[test]
fn a_second_sign_in_while_one_runs_starts_nothing() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let first = starts(&mut model, &mut machine, Tool::Codex, None);
    says(&mut model, first, CODEX_ADDRESS);

    assert_eq!(model.send(sign_in(Tool::Codex, Some("home"))), []);
    let shown = running(&model);
    assert_eq!(
        (shown.id, model.state.signing().map(|s| s.again.as_deref())),
        (first, Some(None))
    );
    ends(&mut model, &mut machine, first);
    assert_eq!(machine.signed_in, ["codex/"]);
    assert_eq!(model.shown().signing_in, None);
}

/// Cancel can be pressed before the tool has started. What then starts is stopped rather than
/// watched, and nothing is enrolled or said.
#[test]
fn a_sign_in_cancelled_while_it_starts_stops_what_started() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    model.send(sign_in(Tool::Codex, None));
    let start = model.next();
    let Job::SignIn { id, .. } = start else {
        panic!("the sign-in asked for: {start:?}");
    };
    assert!(model.shown().signing_in.is_some());

    assert_eq!(model.send(Intent::CancelSignIn), [], "nothing has started");
    assert_eq!(model.shown().signing_in, None);
    let stop = model.give(machine.answer(start));
    assert_eq!(stop, [Job::StopSignIn { id }], "what started is stopped");
    model.run(&mut machine);
    says(&mut model, id, CODEX_ADDRESS);
    ends(&mut model, &mut machine, id);

    assert_eq!(machine.over, [(id, false)]);
    let shown = model.shown();
    assert_eq!(shown.signing_in, None);
    assert!(model.state.warnings.is_empty());
    assert!(model.state.last_switches.is_empty());
    assert_eq!((&model.state.presented, shown.sheet_failure), (&None, None));
}

fn a_sign_in(job: &Job) -> bool {
    matches!(job, Job::SignIn { .. })
}

/// Cancel and then Sign In at once, as a person can press one after the other. The sign-in
/// cancelled holds the core's one sign-in at a time until its tool has stopped, so the new one
/// is shown as starting meanwhile, in the sheet it was started from, and asked for only once
/// the cancelled one has let go: as the stop on the lane of sign-in calls answers, where it
/// stopped the tool, or else once its own thread has answered last. Asked for at once, it
/// started on a thread of its own before the stop had run, and was refused as a sign-in
/// already waiting. Asked for only once that thread had answered, it waited as long as a
/// program the tool started held the tool's output open, as `codex login` does once Codex's
/// npm launcher is killed.
#[test]
fn a_sign_in_asked_for_after_a_cancel_starts_once_the_cancelled_one_has_stopped() {
    for stops_its_tool in [true, false] {
        let case = if stops_its_tool {
            "the stop stopped its tool"
        } else {
            "it had gone quiet before the stop"
        };
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(Vec::new())));
        put_up(&mut model, &mut machine, add(None));
        let first = starts(&mut model, &mut machine, Tool::Claude, None);
        says(&mut model, first, PROMPT);

        assert_eq!(
            model.send(Intent::CancelSignIn),
            [Job::StopSignIn { id: first }],
            "{case}"
        );
        assert_eq!(
            model.send(sign_in(Tool::Claude, None)),
            [],
            "{case}: nothing asked for while the first is stopping"
        );
        let waiting = running(&model);
        assert_ne!(waiting.id, first);
        assert_eq!(
            (waiting.url, waiting.wants_code),
            (None, false),
            "{case}: shown as starting"
        );
        assert_eq!(model.shown().sheet, Some(add(None)), "{case}");
        assert_eq!(
            model.send(paste("early#code")),
            [],
            "{case}: nothing to type to yet"
        );

        let stop = model.next();
        assert_eq!(stop, Job::StopSignIn { id: first }, "{case}");
        let asked_for = Job::SignIn {
            id: waiting.id,
            tool: ProviderId::Claude,
            again: None,
        };
        if stops_its_tool {
            // As the lane answers once it has stopped the tool and waited for it. The
            // thread may go on reading what the tool said for as long as its output is open.
            assert_eq!(
                model.give(Answer::SignInStopped { id: first }),
                [asked_for],
                "{case}: asked for as the stop answers"
            );
            model.run(&mut machine);
            says(&mut model, waiting.id, PROMPT);
            assert!(running(&model).wants_code, "{case}");
            assert_eq!(
                model.give(Answer::SignInQuiet { id: first }),
                [Job::SignInOver {
                    id: first,
                    enrol: false
                }],
                "{case}"
            );
            model.run(&mut machine);
            assert_eq!(model.count(a_sign_in), 2, "{case}: nothing asked for again");
            assert_eq!(running(&model).id, waiting.id, "{case}");
            assert!(
                running(&model).wants_code,
                "{case}: the new one left as it was"
            );
        } else {
            // As the lane answers where the tool had stopped saying anything first: the
            // thread sees to the tool, and its last answer is what lets the next start.
            assert_eq!(
                model.give(machine.answer(stop)),
                [],
                "{case}: a stop that stopped nothing is not over"
            );
            assert_eq!(
                model.give(Answer::SignInQuiet { id: first }),
                [Job::SignInOver {
                    id: first,
                    enrol: false
                }],
                "{case}"
            );
            let over = model.next();
            assert_eq!(
                model.give(machine.answer(over)),
                [asked_for],
                "{case}: asked for once the first's thread is over"
            );
            model.run(&mut machine);
            says(&mut model, waiting.id, PROMPT);
            assert!(running(&model).wants_code, "{case}");
        }
        assert_eq!(machine.signed_in, ["claude/", "claude/"], "{case}");
        assert_eq!(machine.over, [(first, false)], "{case}");
        let shown = model.shown();
        assert_eq!(
            (model.state.presented, shown.sheet_failure),
            (None, None),
            "{case}"
        );
    }
}

/// However a sign-in cancelled before it lets go of the core's one sign-in at a time, that is
/// what lets the one asked for since start: its tool failing to start, or starting and then
/// being stopped as it starts, said by the stop where it stopped the tool and by its thread
/// otherwise, or its start or its finish lost to a panic, or what it signed in to enrolled
/// too late to stop. Its thread answering last after the stop said so asks for nothing more.
/// A sign-in cancelled while it waits is never asked for, and once nothing is left of the one
/// before it the next starts at once.
#[test]
fn a_sign_in_waiting_on_a_cancelled_one_starts_once_that_one_has_let_go() {
    type Ends = fn(&mut Hand, &mut Stub, u64);
    let cases: [(&str, Ends); 6] = [
        ("could not start", |model, _, id| {
            model.give(Answer::SignInStarted {
                id,
                started: Err(refusal("sign_in_incomplete", "no", Vec::new()).error()),
                put_back: None,
            });
        }),
        (
            "stopped as it started, by its thread",
            |model, machine, id| {
                model.give(Answer::SignInStarted {
                    id,
                    started: Ok(()),
                    put_back: None,
                });
                model.run(machine);
                assert_eq!(machine.stopped, [id]);
                model.give(Answer::SignInQuiet { id });
                model.run(machine);
            },
        ),
        (
            "stopped as it started, by the stop",
            |model, machine, id| {
                model.give(Answer::SignInStarted {
                    id,
                    started: Ok(()),
                    put_back: None,
                });
                assert_eq!(
                    model.take(|job| matches!(job, Job::StopSignIn { .. })),
                    Job::StopSignIn { id }
                );
                model.give(Answer::SignInStopped { id });
                model.run_but(machine, a_sign_in);
                model.give(Answer::SignInQuiet { id });
                model.run_but(machine, a_sign_in);
            },
        ),
        ("its start lost", |model, _, id| {
            model.give(Answer::Lost(Job::SignIn {
                id,
                tool: ProviderId::Claude,
                again: None,
            }));
        }),
        ("its finish lost", |model, _, id| {
            model.give(Answer::SignInStarted {
                id,
                started: Ok(()),
                put_back: None,
            });
            model.give(Answer::Lost(Job::SignInOver { id, enrol: true }));
        }),
        ("enrolled too late to stop", |model, machine, id| {
            model.give(Answer::SignInStarted {
                id,
                started: Ok(()),
                put_back: None,
            });
            model.give(Answer::SignInFinished {
                id,
                done: machine.enrolling.clone().map_err(|refused| refused.error()),
            });
            model.run_but(machine, a_sign_in);
        }),
    ];
    for (case, ends) in cases {
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(Vec::new())));
        model.send(sign_in(Tool::Claude, None));
        let Job::SignIn { id: first, .. } = model.next() else {
            panic!("{case}: the first sign-in asked for");
        };
        model.send(Intent::CancelSignIn);
        assert_eq!(model.send(sign_in(Tool::Claude, None)), [], "{case}");
        let second = running(&model).id;
        ends(&mut model, &mut machine, first);
        let asked: Vec<&Job> = model.asked.iter().filter(|job| a_sign_in(job)).collect();
        assert_eq!(
            asked,
            [
                &Job::SignIn {
                    id: first,
                    tool: ProviderId::Claude,
                    again: None,
                },
                &Job::SignIn {
                    id: second,
                    tool: ProviderId::Claude,
                    again: None,
                }
            ],
            "{case}"
        );
        assert_eq!(running(&model).id, second, "{case}");
        assert_eq!(
            model.state.presented, None,
            "{case}: nothing said of the first"
        );
    }

    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let first = starts(&mut model, &mut machine, Tool::Claude, None);
    model.send(Intent::CancelSignIn);
    model.send(sign_in(Tool::Claude, None));
    model.send(Intent::CancelSignIn);
    assert_eq!(model.shown().signing_in, None);
    model.run(&mut machine);
    ends(&mut model, &mut machine, first);
    assert_eq!(model.count(a_sign_in), 1, "the second was never asked for");
    assert_eq!(model.send(sign_in(Tool::Claude, None)).len(), 1, "at once");
}

/// A sign-in that finishes closes the sheet it was started from. A sheet up by then would be
/// somebody else's, such as a name half typed, and closing it threw that away. Here no other
/// sheet can be up while a sign-in runs, since it keeps its own and nothing puts one up any
/// other way, as the Swift test's direct assignment did: so one closed meanwhile stays closed,
/// and the next is put up once the sign-in is over.
#[test]
fn a_finished_sign_in_closes_only_the_sheet_it_started_from() {
    let rename = Sheet::Rename {
        account: AccountKey::new(Tool::Claude, "home"),
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    let id = starts(&mut model, &mut machine, Tool::Codex, None);
    says(&mut model, id, CODEX_ADDRESS);

    put_up(&mut model, &mut machine, rename.clone());
    assert_eq!(model.shown().sheet, Some(add(Some(Tool::Codex))));
    model.send(Intent::CloseSheet);
    put_up(&mut model, &mut machine, rename.clone());
    assert_eq!(model.shown().sheet, None);

    ends(&mut model, &mut machine, id);
    assert_eq!(machine.over, [(id, true)]);
    assert_eq!(model.shown().signing_in, None);
    assert_eq!(model.shown().sheet, None);
    put_up(&mut model, &mut machine, rename.clone());
    assert_eq!(model.shown().sheet, Some(rename));
}

/// Cancel pressed while what the tool signed in to is being enrolled comes too late to stop it.
/// It is enrolled all the same, so the accounts are read again, and nothing else is touched:
/// the sign-in and the sheet on screen by then are somebody else's, a sign-in started since
/// among them. Where the cancel reached the tool first and finishing fails as stopped, that was
/// somebody's answer and says nothing.
#[test]
fn a_sign_in_cancelled_while_it_finishes_leaves_what_came_after_it() {
    for stopped_first in [false, true] {
        let travel = codex_account("travel", false);
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(vec![codex_account("work", true)])));
        put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
        let late = starts(&mut model, &mut machine, Tool::Codex, None);
        model.give(Answer::SignInQuiet { id: late });
        let finishing = model.take(sign_in_over);
        assert_eq!(
            finishing,
            Job::SignInOver {
                id: late,
                enrol: true
            }
        );
        assert_eq!(
            model.send(Intent::CancelSignIn),
            [Job::StopSignIn { id: late }]
        );
        model.run(&mut machine);

        put_up(&mut model, &mut machine, add(Some(Tool::Claude)));
        assert_eq!(
            model.send(sign_in(Tool::Claude, None)),
            [],
            "not while the one finishing holds the core's one sign-in at a time"
        );
        let next = running(&model).id;
        let reads = model.count(any_read);
        machine.answer = Ok(status(vec![codex_account("work", true), travel.clone()]));
        let done = if stopped_first {
            Err(refusal(
                "sign_in_gone",
                "The sign-in is no longer running.",
                vec![warning("interrupted_switch_undone", "A switch was undone.")],
            ))
        } else {
            enrolled_as("travel", EnrolledAs::SignedIn, Vec::new())
        };
        model.give(Answer::SignInFinished {
            id: late,
            done: done.map_err(|refused| refused.error()),
        });
        model.run(&mut machine);
        assert_eq!(
            machine.signed_in,
            ["codex/", "claude/"],
            "asked for once the one finishing is over"
        );

        let shown = model.shown();
        assert_eq!(running(&model).id, next, "the sign-in started since");
        assert_eq!(
            shown.sheet,
            Some(add(Some(Tool::Claude))),
            "{stopped_first}"
        );
        assert!(model.state.warnings.is_empty(), "{stopped_first}");
        assert_eq!((&model.state.presented, shown.sheet_failure), (&None, None));
        if stopped_first {
            assert_eq!(
                model.count(any_read),
                reads,
                "nothing was enrolled, so nothing is read"
            );
        } else {
            assert_eq!(model.count(any_read), reads + 1);
            assert!(
                model
                    .state
                    .status
                    .clone()
                    .expect("accounts")
                    .accounts
                    .contains(&travel),
                "enrolled all the same"
            );
        }
    }
}

/// A read that started before this app's sign-in finished lands after it with who was signed in
/// before, and is dropped, as `switching.rs` has it for the other changes.
#[test]
fn a_read_that_started_before_a_sign_in_is_dropped_when_it_lands() {
    a_read_that_started_before(|model, machine| {
        signs_in(model, machine, Tool::Codex, None, &[]);
        assert_eq!(machine.signed_in, ["codex/"]);
    });
}

/// `changing.rs`'s look landing after a change, for what a sign-in enrols: the look finds the
/// account index as the enrolment wrote it, and lands after the sign-in has finished and
/// before the read after it, which it dropped. The Codex half of the fixture's
/// `accounts_are_added_through_each_tools_sign_in` met it, cancelling nothing.
#[test]
fn a_look_landing_after_a_sign_in_enrols_leaves_the_read_after_it() {
    let after = vec![
        codex_account("personal", true),
        codex_account("spare", false),
        codex_account("travel", false),
    ];
    a_look_landing_after(after, |model, machine| {
        model.send(sign_in(Tool::Codex, None));
        model.run_but(machine, a_look_or_a_read);
        let id = running(model).id;
        says(model, id, CODEX_ADDRESS);
        model.give(Answer::SignInQuiet { id });
        model.run_but(machine, a_look_or_a_read);
        assert_eq!(machine.over, [(id, true)]);
        assert_eq!(model.shown().signing_in, None, "finished");
    });
}

/// The menu stays usable while the window has a sheet up, and its Add Account… or an item that
/// names an account puts up a sheet. Over a running sign-in that replaced the sheet that could
/// finish or stop it, and left the tool waiting on a browser with nothing on screen. The
/// sign-in keeps its sheet, and the window is still brought forward on the accounts pane.
#[test]
fn a_running_sign_in_keeps_its_sheet() {
    let rename = Sheet::Rename {
        account: AccountKey::new(Tool::Claude, "personal"),
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 0.0)])));
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(None));
    let id = starts(&mut model, &mut machine, Tool::Claude, None);
    says(&mut model, id, PROMPT);
    assert!(running(&model).wants_code);

    let requests = model.shown().window_request.serial;
    put_up(
        &mut model,
        &mut machine,
        Sheet::SignInAgain {
            account: AccountKey::new(Tool::Codex, "someone"),
        },
    );
    put_up(&mut model, &mut machine, rename.clone());
    let shown = model.shown();
    assert_eq!(shown.sheet, Some(add(None)));
    assert_eq!(
        shown.window_request,
        WindowRequest {
            serial: requests + 2,
            place: Some(Place::Accounts),
        }
    );

    model.send(Intent::CancelSignIn);
    model.run(&mut machine);
    ends(&mut model, &mut machine, id);
    put_up(&mut model, &mut machine, rename.clone());
    assert_eq!(model.shown().sheet, Some(rename), "once it is over");
}

/// The sheet over the window, the tool's sign-in with the code it asks for typed back, and the
/// new account parked beside the one in use, named next, on the model's own state.
/// `threaded.rs` adds one through the real core and a stand-in for `claude`, and the tool the
/// sheet starts on comes with what the window says.
#[test]
fn an_account_is_added_through_the_sheet_from_start_to_finish() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 0.0)])));
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(None));
    assert_eq!(model.shown().window_request.serial, 1);

    let id = starts(&mut model, &mut machine, Tool::Claude, None);
    says(
        &mut model,
        id,
        "Opening browser to sign in\u{2026}\nIf the browser didn't open, visit:\n\
         https://claude.ai/oauth/authorize?fixture=1\n",
    );
    says(&mut model, id, PROMPT);
    let shown = running(&model);
    assert!(shown.wants_code);
    assert_eq!(
        shown.url.as_deref(),
        Some("https://claude.ai/oauth/authorize?fixture=1")
    );
    assert_eq!(model.shown().sheet, Some(add(None)));

    model.send(paste("fixture-code"));
    machine.answer = Ok(status(vec![
        claude("work", true, 0.0),
        claude("travel", false, 0.0),
    ]));
    model.run(&mut machine);
    ends(&mut model, &mut machine, id);

    assert_eq!(machine.pasted, [(id, "fixture-code".to_owned())]);
    let shown = model.shown();
    assert_eq!(shown.signing_in, None);
    assert!(
        matches!(&shown.sheet, Some(Sheet::Name { account, .. }) if account.label == "travel"),
        "{:?}",
        shown.sheet
    );
    let accounts = model.state.status.clone().expect("accounts").accounts;
    let travel = accounts
        .iter()
        .find(|account| account.key == Some(Key::new(ProviderId::Claude, "travel")))
        .expect("travel enrolled");
    assert!(!travel.signed_in);
    assert!(travel.standing.switchable());
    assert!(model.state.warnings.is_empty());
}

/// Signing in again to the account in use, from its row, keeps it the account in use and says
/// its new login is the one in use now, as a sign-in through the core does.
#[test]
fn signing_in_again_to_the_account_in_use_says_it_has_a_new_login() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 0.0)])));
    model.refresh(&mut machine);
    let again = Sheet::SignInAgain {
        account: AccountKey::new(Tool::Claude, "work"),
    };
    put_up(&mut model, &mut machine, again);
    machine.enrolling = enrolled_as("work", EnrolledAs::InUse { again: true }, Vec::new());
    let id = starts(&mut model, &mut machine, Tool::Claude, Some("work"));
    says(&mut model, id, PROMPT);
    model.send(paste("fixture-code"));
    model.run(&mut machine);
    ends(&mut model, &mut machine, id);

    let shown = model.shown();
    assert_eq!(shown.sheet, None);
    let last = model
        .state
        .last_switches
        .first()
        .expect("what the sign-in said");
    assert_eq!(
        (last.provider, &last.to),
        (ProviderId::Claude, &Key::new(ProviderId::Claude, "work"))
    );
    assert_eq!(last.said, Some(signed_in_again("work")));
    let work = &model.state.status.clone().expect("accounts").accounts[0];
    assert!(work.signed_in);
    assert!(!work.standing.switchable());
}

/// Opening the form for another account asks again what is installed: the first answer may have
/// come while the person's login shell was too slow to say, and the core asks it once more when
/// that was so. Naming the account in use asks nothing, nor does a read once something is
/// found. What the sheet offers comes with what the window says.
#[test]
fn what_is_installed_is_asked_again_when_the_form_for_another_account_opens() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.found = vec![claude_code()];
    model.refresh(&mut machine);
    assert_eq!(model.state.installed, Some(vec![claude_code()]));

    machine.found = vec![claude_code(), codex()];
    assert_eq!(model.send(present(add(None))), [Job::AskInstalled]);
    model.run(&mut machine);
    assert_eq!(model.state.installed, Some(vec![claude_code(), codex()]));
    assert_eq!(model.count(installed_ask), 2);
    assert_eq!(
        model.send(present(add(Some(Tool::Codex)))),
        [],
        "not for one put up in its place"
    );

    model.send(Intent::CloseSheet);
    put_up(
        &mut model,
        &mut machine,
        Sheet::Name {
            account: AccountKey::new(Tool::Claude, "acme"),
            email: "a@example.com".into(),
        },
    );
    model.refresh(&mut machine);
    assert_eq!(
        model.count(installed_ask),
        2,
        "not for naming the account in use, nor for a read"
    );

    model.send(Intent::CloseSheet);
    let again = Sheet::SignInAgain {
        account: AccountKey::new(Tool::Codex, "work"),
    };
    assert_eq!(
        model.send(present(again)),
        [Job::AskInstalled],
        "signing in again needs the tool as much"
    );
}

/// A sheet is over the main window, so putting one up opens the window too, on the accounts the
/// sheet is about. Opening the window by itself comes with what the window says.
#[test]
fn a_sheet_is_put_up_over_the_window() {
    let rename = Sheet::Rename {
        account: AccountKey::new(Tool::Claude, "personal"),
    };
    let mut model = Hand::new();
    assert_eq!(model.shown().window_request.serial, 0);
    model.send(present(rename.clone()));
    let shown = model.shown();
    assert_eq!(shown.sheet, Some(rename));
    assert_eq!(
        shown.window_request,
        WindowRequest {
            serial: 1,
            place: Some(Place::Accounts),
        }
    );
}

// What the Swift model did not do.

// The owner's decision. Claude Code refuses a line that is not the whole code and reads on in
// the same sign-in (`sign_in_takes_another_code`), where the Swift model took any code as the one.
#[test]
fn a_code_claude_code_refused_may_be_pasted_again() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let id = starts(&mut model, &mut machine, Tool::Claude, None);
    says(&mut model, id, PROMPT);
    assert_eq!(
        model.send(paste("half")),
        [Job::PasteCode {
            id,
            code: "half".into()
        }]
    );
    let shown = running(&model);
    assert!(!shown.wants_code && !code_refused(&model));

    says(&mut model, id, REFUSED);
    let shown = running(&model);
    assert!(shown.wants_code, "asked again");
    assert!(code_refused(&model));

    let typed = model.send(paste("the-code#the-state"));
    assert_eq!(
        typed,
        [Job::PasteCode {
            id,
            code: "the-code#the-state".into()
        }],
        "to the same sign-in"
    );
    let shown = running(&model);
    assert!(
        !shown.wants_code && !code_refused(&model),
        "nothing said of it yet"
    );
    model.run(&mut machine);
    ends(&mut model, &mut machine, id);
    assert_eq!(machine.signed_in, ["claude/"], "one sign-in throughout");
    assert_eq!(machine.over, [(id, true)]);
    assert_eq!(model.shown().signing_in, None);
}

/// What the tool said before a code was typed back says nothing of that code: a refusal of
/// the one before is not a refusal of the next.
#[test]
fn only_what_the_tool_says_after_a_code_refuses_it() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let id = starts(&mut model, &mut machine, Tool::Claude, None);
    says(&mut model, id, PROMPT);
    model.send(paste("one"));
    says(&mut model, id, "Invalid ");
    assert!(
        !running(&model).wants_code,
        "not until the whole of it has come"
    );
    says(&mut model, id, REFUSED.trim_start_matches("Invalid "));
    model.send(paste("two"));
    says(&mut model, id, "Login successful.\n");
    let shown = running(&model);
    assert!(!shown.wants_code && !code_refused(&model));
}

// As the Swift sheets trimmed it, with Foundation's `whitespacesAndNewlines`, which holds
// U+200B ZERO WIDTH SPACE as well as Unicode's White_Space (docs/facts/foundation-urls.md).
#[test]
fn a_code_is_trimmed_as_the_sheet_trimmed_it() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    assert_eq!(
        model.send(sign_in(Tool::Claude, None)),
        [Job::SignIn {
            id: 1,
            tool: ProviderId::Claude,
            again: None,
        }]
    );
    model.run(&mut machine);
    says(&mut model, 1, PROMPT);
    assert_eq!(model.send(paste(" \t\u{200b}")), []);
    assert_eq!(
        model.send(paste("\u{200b}abc#def\n")),
        [Job::PasteCode {
            id: 1,
            code: "abc#def".into()
        }]
    );
}

/// A code is typed only to a tool that has started and asks for one: before then there is
/// nothing to type to, and a code typed again before the tool has said anything of the last
/// one is the same code twice, which the sheet's field, gone once it is typed, never sent.
#[test]
fn a_code_is_typed_only_where_the_tool_asks_for_one() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    model.send(sign_in(Tool::Claude, None));
    assert_eq!(model.send(paste("early")), [], "not started");
    model.run(&mut machine);
    assert_eq!(model.send(paste("early")), [], "not asked for yet");
    says(&mut model, 1, PROMPT);
    assert_eq!(model.send(paste("abc")).len(), 1);
    assert_eq!(model.send(paste("abc")), [], "typed once");
    model.run(&mut machine);
    assert_eq!(machine.pasted, [(1, "abc".to_owned())]);
}

/// A sign-in that fails once the sheet it was started from has gone, or one started where no
/// sheet was up, says so in the window, which is opened for it: something asked for that did
/// not happen is said somewhere. The Swift model handed it back to the sheet, which had gone,
/// so it was said nowhere.
#[test]
fn a_sign_in_that_fails_once_its_sheet_has_gone_says_so_in_the_window() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    let id = starts(&mut model, &mut machine, Tool::Codex, None);
    says(&mut model, id, CODEX_ADDRESS);
    model.send(Intent::CloseSheet);
    machine.enrolling = Err(refusal(
        "sign_in_incomplete",
        "The sign-in did not finish.",
        Vec::new(),
    ));
    let requests = model.shown().window_request.serial;
    ends(&mut model, &mut machine, id);

    let shown = model.shown();
    let failure = model.state.presented.clone().expect("said in the window");
    assert_eq!(failure.doing, Doing::SignIn { again: None });
    assert_eq!(
        failure.cause,
        Cause::Refused {
            message: "The sign-in did not finish.".into()
        }
    );
    assert_eq!(
        shown.window_request,
        WindowRequest {
            serial: requests + 1,
            place: None,
        }
    );
    assert_eq!((shown.sheet, shown.sheet_failure), (None, None));

    machine.starting = Err(refusal("claude_program_missing", "no claude", Vec::new()));
    starts(&mut model, &mut machine, Tool::Claude, None);
    let failure = model.state.presented.clone().expect("said in the window");
    assert_eq!(
        (failure.id, failure.doing, failure.cause),
        (
            2,
            Doing::SignIn { again: None },
            Cause::ProgramMissing {
                tool: ProviderId::Claude
            }
        )
    );
}

/// A sign-in whose tool stopped before it finished says so in the sheet it was started
/// from, with the name still in it, and the panel says what it warned of. Nothing was
/// enrolled, so nothing is read.
#[test]
fn a_sign_in_that_does_not_finish_says_so_in_its_sheet() {
    let undone = warning("interrupted_switch_undone", "A switch was undone.");
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.enrolling = Err(refusal(
        "sign_in_incomplete",
        "The sign-in did not finish.",
        vec![undone.clone()],
    ));
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    signs_in(
        &mut model,
        &mut machine,
        Tool::Codex,
        None,
        &[CODEX_ADDRESS],
    );

    let shown = model.shown();
    assert_eq!(shown.signing_in, None);
    assert_eq!(shown.sheet, Some(add(Some(Tool::Codex))));
    let failure = shown.sheet_failure.expect("said in the sheet");
    assert_eq!(failure.message, "The sign-in did not finish.");
    assert_eq!(model.state.warnings, [undone]);
    assert_eq!(model.state.presented, None);
    assert_eq!(model.count(any_read), 0);
}

/// What went wrong in a sheet goes with it: closed, replaced by another, or signed in from
/// again. It is numbered with what is said in the window, so an app tells each failure from
/// one it has shown.
#[test]
fn what_went_wrong_in_a_sheet_goes_with_it() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.switched = Err(refusal("nothing_parked", "nothing parked", Vec::new()));
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Claude, "spare"),
    });
    model.run(&mut machine);
    assert_eq!(model.state.presented.clone().map(|f| f.id), Some(1));

    machine.starting = Err(refusal("sign_in_not_isolated", "not here", Vec::new()));
    put_up(&mut model, &mut machine, add(None));
    starts(&mut model, &mut machine, Tool::Claude, None);
    assert_eq!(model.shown().sheet_failure.map(|f| f.id), Some(2));
    put_up(&mut model, &mut machine, add(None));
    assert!(model.shown().sheet_failure.is_some(), "the same sheet");

    starts(&mut model, &mut machine, Tool::Claude, None);
    assert_eq!(model.shown().sheet_failure.map(|f| f.id), Some(3));
    machine.starting = Ok(());
    model.send(sign_in(Tool::Claude, None));
    assert_eq!(model.shown().sheet_failure, None, "signed in from again");
    model.run(&mut machine);
    let id = running(&model).id;
    model.send(Intent::CancelSignIn);
    model.run(&mut machine);
    ends(&mut model, &mut machine, id);

    machine.starting = Err(refusal("sign_in_not_isolated", "not here", Vec::new()));
    starts(&mut model, &mut machine, Tool::Claude, None);
    put_up(&mut model, &mut machine, add(Some(Tool::Codex)));
    assert_eq!(model.shown().sheet_failure, None, "another sheet");
    starts(&mut model, &mut machine, Tool::Codex, None);
    model.send(Intent::CloseSheet);
    let shown = model.shown();
    assert_eq!((shown.sheet, shown.sheet_failure), (None, None));
}

/// A sign-in whose start or finish stopped with a panic is over, said as a failure of its
/// own in its sheet, since what its tool did is not known.
#[test]
fn a_sign_in_lost_to_a_panic_is_said_and_over() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    put_up(&mut model, &mut machine, add(None));
    model.send(sign_in(Tool::Claude, None));
    let start = model.next();
    assert_eq!(model.give(Answer::Lost(start)), []);
    let shown = model.shown();
    assert_eq!(shown.signing_in, None);
    let failure = shown.sheet_failure.expect("said in the sheet");
    assert_eq!(
        failure.title,
        words::could_not(&Doing::SignIn { again: None })
    );
    assert_eq!(model.sheet_failure_code(), None);

    let id = starts(&mut model, &mut machine, Tool::Claude, None);
    model.give(Answer::SignInQuiet { id });
    let over = model.take(sign_in_over);
    assert_eq!(model.give(Answer::Lost(over)), []);
    let shown = model.shown();
    assert_eq!(shown.signing_in, None);
    assert_eq!(shown.sheet_failure.map(|f| f.id), Some(2));
}

/// Every sign-in's thread is told once whether to enrol, once its tool has stopped saying
/// anything, and only the sign-in still under way is: one cancelled, or that has already
/// failed to start, is never enrolled.
#[test]
fn each_sign_in_is_told_once_whether_to_enrol() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let first = starts(&mut model, &mut machine, Tool::Claude, None);
    ends(&mut model, &mut machine, first);
    let second = starts(&mut model, &mut machine, Tool::Claude, None);
    model.send(Intent::CancelSignIn);
    model.run(&mut machine);
    ends(&mut model, &mut machine, second);
    assert_eq!(machine.over, [(first, true), (second, false)]);
    assert_eq!(
        model.give(Answer::SignInSaid {
            id: second,
            text: PROMPT.into(),
            step: None,
        }),
        [],
        "a sign-in no longer under way says nothing more"
    );
}

// Signing in inside an app: Claude Desktop's.

pub(super) fn adding_in_claude(open: bool) -> (Hand, Stub) {
    let mut model = Hand::new();
    let mut machine = desktop_machine(open);
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(Some(Tool::Desktop)));
    (model, machine)
}

// An add of an account of Claude Desktop's, which signs in inside Claude.
pub(super) fn sign_in_to_claude() -> Intent {
    sign_in(Tool::Desktop, None)
}

fn a_quit(job: &Job) -> bool {
    matches!(job, Job::Quit { .. })
}

// The quit question asked for an add, answered as its confirm button answers it.
fn quit_for_it(model: &mut Hand, machine: &mut Stub) {
    model.send(sign_in_to_claude());
    model.run(machine);
    let question = model.shown().quit_question.expect("asked first");
    model.send(question.confirmed);
    model.run(machine);
}

fn page(model: &Hand) -> crate::present::SigningInText {
    model.on_a_mac().signing_in_text.expect("the waiting page")
}

#[test]
fn an_add_for_a_tool_that_signs_in_inside_its_app_asks_before_it_quits_the_app() {
    let (mut model, mut machine) = adding_in_claude(true);
    let jobs = model.send(sign_in_to_claude());
    assert_eq!(
        jobs,
        [Job::Holding {
            account: Key::new(ProviderId::Desktop, ""),
            then: After::SignIn {
                tool: ProviderId::Desktop,
                again: None,
                from: Some(add(Some(Tool::Desktop))),
            },
        }]
    );
    assert!(model.on_a_mac().sheet_text.expect("the form").saving);
    model.run(&mut machine);
    assert_eq!(
        model.state.asking(),
        Some(&QuitQuestion {
            account: Key::new(ProviderId::Desktop, ""),
            app: mac_app(CLAUDE),
            name: "Claude".into(),
        })
    );
    let shown = model.on_a_mac();
    assert_eq!(
        shown.quit_question.expect("asked").question.title,
        words::quit_to_sign_in("Claude", None)
    );
    assert_eq!(shown.signing_in, None, "nothing parked before the answer");
    assert!(!model.state.switch_under_way());
    assert!(machine.signed_in.is_empty());
    assert!(machine.apps.asked().is_empty());
}

#[test]
fn the_app_is_opened_in_front_once_the_account_in_use_is_parked() {
    let (mut model, mut machine) = adding_in_claude(true);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    quit_for_it(&mut model, &mut machine);
    assert_eq!(machine.signed_in, ["desktop/"]);
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}"), format!("open-front {CLAUDE}")]
    );
    assert!(model.asked.iter().any(|job| *job
        == Job::Open {
            location: StandInApps::copy_of(CLAUDE),
            tool: ProviderId::Desktop,
            front: true,
        }));
    let page = page(&model);
    assert_eq!(page.waiting, words::waiting_to_quit("Claude"));
    assert!(!page.offers_link, "Claude has no page to offer");
    assert_eq!(page.message, words::in_app_note("Claude", None));
    assert_eq!(page.steps, words::in_app_steps("Claude", None, true));
}

#[test]
fn a_park_refused_opens_the_app_again_behind() {
    let (mut model, mut machine) = adding_in_claude(true);
    machine.starting = Err(refusal(
        "login_in_doubt",
        "Pitboard recorded this Claude login as work’s, and Claude names an account you haven’t \
         added for it.",
        Vec::new(),
    ));
    quit_for_it(&mut model, &mut machine);
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}"), format!("open {CLAUDE}")]
    );
    let shown = model.on_a_mac();
    assert_eq!(shown.signing_in, None);
    assert_eq!(
        shown.sheet_failure.expect("said in the sheet").title,
        words::could_not(&Doing::SignIn { again: None })
    );
    assert_eq!(
        shown.sheet_text.expect("the form").confirm,
        words::add_account_shown(Front::MacMenuBar, "Claude", false)
    );
    machine.changed += 1;
    model.notice(&mut machine);
    assert_eq!(
        model.count(super::testing::machine::offline_read),
        1,
        "a refused park lets the index go"
    );
}

#[test]
fn cancelling_while_parking_stops_what_started_and_opens_claude_behind() {
    let (mut model, mut machine) = adding_in_claude(true);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let question = model.shown().quit_question.expect("asked");
    model.send(question.confirmed);
    let quit = model.next();
    let answer = machine.answer(quit);
    model.give(answer);
    let Job::SignIn { id, .. } = model.take(|job| matches!(job, Job::SignIn { .. })) else {
        unreachable!("taken as a sign-in");
    };
    model.send(Intent::CancelSignIn);
    let jobs = model.give(Answer::SignInStarted {
        id,
        started: Ok(()),
        put_back: Some(Key::new(ProviderId::Desktop, "work")),
    });
    assert!(jobs.contains(&Job::StopSignIn { id }), "{jobs:?}");
    assert!(
        jobs.iter().any(|job| matches!(
            job,
            Job::Open { tool, front: false, .. } if *tool == ProviderId::Desktop
        )),
        "{jobs:?}"
    );
    assert_eq!(model.shown().signing_in, None);
    model.run(&mut machine);
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}"), format!("open {CLAUDE}")]
    );
    machine.changed += 1;
    model.notice(&mut machine);
    assert_eq!(model.count(super::testing::machine::offline_read), 1);
}

#[test]
fn an_add_cancelled_before_its_park_starts_lets_the_index_go_and_opens_claude_behind() {
    let (mut model, mut machine) = adding_in_claude(true);
    let first = starts(&mut model, &mut machine, Tool::Claude, None);
    model.send(Intent::CancelSignIn);
    // Its stop unanswered, it holds the core's one sign-in at a time.
    model.take(|job| matches!(job, Job::StopSignIn { .. }));
    quit_for_it(&mut model, &mut machine);
    model.send(Intent::CancelSignIn);
    model.run(&mut machine);
    model.give(Answer::SignInStopped { id: first });
    model.run(&mut machine);
    assert_eq!(
        machine.signed_in,
        ["claude/"],
        "the add's park never started"
    );
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}"), format!("open {CLAUDE}")]
    );
    machine.changed += 1;
    model.notice(&mut machine);
    assert_eq!(model.count(super::testing::machine::offline_read), 1);
}

#[test]
fn a_park_cancelled_in_flight_and_asked_again_keeps_each_hold_its_own() {
    for open in [false, true] {
        let (mut model, mut machine) = adding_in_claude(open);
        machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
        model.send(sign_in_to_claude());
        if open {
            model.run(&mut machine);
            let question = model.shown().quit_question.expect("asked");
            model.send(question.confirmed);
        }
        let held = model.next();
        let answer = machine.answer(held);
        model.give(answer);
        let first = model.take(|job| matches!(job, Job::SignIn { .. }));
        let Job::SignIn { id, .. } = first.clone() else {
            unreachable!("taken as a sign-in");
        };
        model.send(Intent::CancelSignIn);
        model.send(sign_in_to_claude());
        model.run(&mut machine);
        let started = machine.answer(first);
        model.give(started);
        model.run(&mut machine);
        model.give(Answer::SignInQuiet { id });
        model.run(&mut machine);
        assert_eq!(machine.signed_in, ["desktop/", "desktop/"], "{open}");
        assert_eq!(running(&model).id, id + 1, "{open}: the second started");
        let quit_and_opened: &[String] = if open {
            &[format!("quit {CLAUDE}"), format!("open-front {CLAUDE}")]
        } else {
            &[]
        };
        assert_eq!(
            machine.apps.asked(),
            quit_and_opened,
            "{open}: opened once the second has parked"
        );
        machine.changed += 1;
        model.notice(&mut machine);
        assert_eq!(
            model.count(super::testing::machine::offline_read),
            1,
            "{open}"
        );
    }
}

// Claude's quit failing each way: (quits, lingers, lost, what is said, what the apps were asked).
pub(super) fn quits_failed() -> [(bool, bool, bool, String, Vec<String>); 3] {
    let still_open = words::still_open("Claude", "try again");
    let lingering = words::part_still_running(Front::MacMenuBar, "Claude", "try again");
    let (quit, open) = (format!("quit {CLAUDE}"), format!("open {CLAUDE}"));
    [
        (false, false, false, still_open.clone(), vec![quit.clone()]),
        (true, true, false, lingering, vec![quit, open]),
        (true, false, true, still_open, Vec::new()),
    ]
}

#[test]
fn an_add_whose_app_does_not_quit_parks_nothing_and_lets_its_sheet_go() {
    for (quits, lingers, lost, message, asked) in quits_failed() {
        let (mut model, mut machine) = adding_in_claude(true);
        machine.apps = StandInApps::new(&[CLAUDE], quits);
        machine.lingers = lingers;
        machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
        model.send(sign_in_to_claude());
        model.run(&mut machine);
        let question = model.shown().quit_question.expect("asked");
        model.send(question.confirmed);
        if lost {
            let quit = model.take(a_quit);
            model.give(Answer::Lost(quit));
        }
        model.run(&mut machine);
        assert!(machine.signed_in.is_empty(), "{message}");
        let shown = model.on_a_mac();
        assert_eq!(shown.signing_in, None);
        assert_eq!(shown.sheet, Some(add(Some(Tool::Desktop))));
        let failure = shown.sheet_failure.expect("said in the sheet");
        assert_eq!(
            failure.title,
            words::could_not(&Doing::SignIn { again: None })
        );
        assert_eq!(failure.message, message);
        assert!(!shown.sheet_text.expect("the form").saving, "{message}");
        assert_eq!(machine.apps.asked(), asked);
        machine.changed += 1;
        model.notice(&mut machine);
        assert_eq!(
            model.count(super::testing::machine::offline_read),
            1,
            "the index is not held"
        );
        model.send(Intent::CloseSheet);
        assert_eq!(model.shown().sheet, None, "{message}");
    }
}

#[test]
fn no_park_starts_beside_a_switch_of_its_tool() {
    let (mut model, mut machine) = adding_in_claude(true);
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Desktop, "home"),
    });
    assert_eq!(
        model.send(sign_in_to_claude()),
        [],
        "asked while the switch runs"
    );
    model.run(&mut machine);
    assert!(machine.signed_in.is_empty());

    let (mut model, mut machine) = adding_in_claude(false);
    model.send(sign_in_to_claude());
    model.send(Intent::SwitchTo {
        account: AccountKey::new(Tool::Desktop, "home"),
    });
    model.run(&mut machine);
    assert!(
        machine.signed_in.is_empty(),
        "asked before the switch, it would park once the switch is claimed"
    );
    assert_eq!(machine.switched_to, ["desktop/home"]);
    assert!(!model.on_a_mac().sheet_text.expect("the form").saving);
}

#[test]
fn keeping_the_app_open_starts_no_sign_in_and_lets_the_sheet_go() {
    let (mut model, mut machine) = adding_in_claude(true);
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    assert!(model.on_a_mac().sheet_text.expect("the form").saving);
    assert_eq!(model.send(Intent::KeepAppOpen), []);
    let shown = model.on_a_mac();
    assert_eq!(shown.quit_question, None);
    assert_eq!(shown.signing_in, None);
    assert!(!shown.sheet_text.expect("the form").saving);
    assert_eq!(model.count(a_quit), 0);
    assert!(machine.apps.asked().is_empty());
}

#[test]
fn a_first_account_of_such_a_tool_is_recorded_as_the_one_signed_in() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 10.0)])));
    machine.found = vec![claude_code(), claude_desktop()];
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(Some(Tool::Desktop)));
    assert_eq!(
        model.on_a_mac().sheet_text.expect("the form").confirm,
        words::add_account(Front::MacMenuBar, false)
    );
    let jobs = model.send(sign_in(Tool::Desktop, None));
    assert_eq!(
        jobs,
        [Job::Holding {
            account: Key::new(ProviderId::Desktop, ""),
            then: After::Enrol {
                tool: ProviderId::Desktop,
                again: None,
                from: Some(add(Some(Tool::Desktop))),
            },
        }]
    );
    model.run(&mut machine);
    assert_eq!(machine.enrolled, ["desktop/"]);
    assert!(machine.signed_in.is_empty());
    assert_eq!(
        model.shown().sheet,
        Some(Sheet::Name {
            account: AccountKey::new(Tool::Desktop, "work"),
            email: "w@example.com".into()
        }),
        "its sheet gives way to the name the core picked"
    );
}

#[test]
fn a_first_account_refused_as_signed_out_offers_the_sign_in_next() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(vec![claude("work", true, 10.0)])));
    machine.found = vec![claude_code(), claude_desktop()];
    machine.enrolling_current = Err(refusal(
        "live_credential_absent",
        "Claude isn’t signed in.",
        Vec::new(),
    ));
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(Some(Tool::Desktop)));
    model.send(sign_in(Tool::Desktop, None));
    model.run(&mut machine);
    let shown = model.on_a_mac();
    assert_eq!(
        shown.sheet_failure.expect("said in the sheet").title,
        words::could_not(&Doing::SignIn { again: None })
    );
    assert_eq!(shown.sheet_text.expect("the form").confirm, words::CONTINUE);
    let jobs = model.send(sign_in(Tool::Desktop, None));
    assert!(
        matches!(
            &jobs[..],
            [Job::Holding {
                then: After::SignIn { .. },
                ..
            }]
        ),
        "{jobs:?}"
    );
}

#[test]
fn an_add_that_met_a_login_pitboard_cannot_place_records_the_account_claude_shows() {
    let (mut model, mut machine) = adding_in_claude(false);
    machine.starting = Err(refusal("login_in_doubt", "in doubt", Vec::new()));
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    assert_eq!(machine.signed_in, ["desktop/"]);
    assert_eq!(
        model.on_a_mac().sheet_text.expect("the form").confirm,
        words::add_account_shown(Front::MacMenuBar, "Claude", false)
    );
    let jobs = model.send(sign_in_to_claude());
    assert!(
        matches!(
            &jobs[..],
            [Job::Holding {
                then: After::Enrol { .. },
                ..
            }]
        ),
        "{jobs:?}"
    );
}

#[test]
fn the_wait_says_each_step_it_meets() {
    let (mut model, mut machine) = adding_in_claude(false);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let id = running(&model).id;
    let step = |model: &mut Hand, text: &str, step| {
        model.give(Answer::SignInSaid {
            id,
            text: text.into(),
            step: Some(step),
        });
        page(model)
    };
    let said = |step| words::in_app_note("Claude", Some(step));
    let open = step(&mut model, "Claude is open.\n", WaitStep::Open);
    assert_eq!(
        open.message,
        said(WaitStep::Open),
        "Pitboard did not open it"
    );
    assert_eq!(open.waiting, words::waiting_to_quit("Claude"));
    assert_eq!(open.announce, None);
    let nobody = step(
        &mut model,
        "Claude quit with nobody signed in. Still waiting.\n",
        WaitStep::QuitSignedOut,
    );
    assert_eq!(nobody.message, said(WaitStep::QuitSignedOut));
    assert_eq!(
        nobody.announce.as_ref(),
        Some(&nobody.message),
        "asks again"
    );
    let unfinished = step(
        &mut model,
        "Claude quit before it finished signing in.\n",
        WaitStep::QuitUnfinished,
    );
    assert_eq!(unfinished.message, said(WaitStep::QuitUnfinished));
    assert_eq!(unfinished.announce.as_ref(), Some(&unfinished.message));
}

#[test]
fn later_stops_the_wait_and_reads_again() {
    let (mut model, mut machine) = adding_in_claude(false);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let id = running(&model).id;
    assert_eq!(page(&model).cancel.title, words::LATER);
    let reads = model.count(any_read);
    let jobs = model.send(Intent::CancelSignIn);
    assert!(jobs.contains(&Job::StopSignIn { id }), "{jobs:?}");
    model.run(&mut machine);
    assert!(
        model.count(any_read) > reads,
        "the notice of an add left halfway is read"
    );
    assert_eq!(model.shown().signing_in, None);
}

#[test]
fn cancelling_while_claude_quits_parks_nothing_and_opens_it_again() {
    let (mut model, mut machine) = adding_in_claude(true);
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let question = model.shown().quit_question.expect("asked");
    model.send(question.confirmed);
    assert!(!page(&model).cancel.enabled, "held back while Claude quits");
    assert_eq!(model.send(Intent::CancelSignIn), []);
    model.run(&mut machine);
    assert!(machine.signed_in.is_empty(), "nothing parked");
    assert_eq!(
        machine.apps.asked(),
        [format!("quit {CLAUDE}"), format!("open {CLAUDE}")]
    );
}

#[test]
fn a_sheet_that_is_saving_does_not_close() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    let name = Sheet::Name {
        account: AccountKey::new(Tool::Claude, "acme"),
        email: "a@example.com".into(),
    };
    put_up(&mut model, &mut machine, name.clone());
    model.send(Intent::Rename {
        account: AccountKey::new(Tool::Claude, "acme"),
        to: "work".into(),
    });
    model.send(Intent::CloseSheet);
    assert_eq!(
        model.shown().sheet,
        Some(name),
        "a save cannot be withdrawn"
    );
    model.run(&mut machine);
    assert_eq!(model.shown().sheet, None, "closed once renamed");

    let (mut model, mut machine) = adding_in_claude(true);
    model.send(sign_in_to_claude());
    model.send(Intent::CloseSheet);
    assert_eq!(model.shown().sheet, Some(add(Some(Tool::Desktop))));
    model.run(&mut machine);
    model.send(Intent::KeepAppOpen);
    model.send(Intent::CloseSheet);
    assert_eq!(model.shown().sheet, None);
}

#[test]
fn a_sheet_held_for_the_quit_question_stays_up_until_it_is_answered() {
    let name = Sheet::Rename {
        account: AccountKey::new(Tool::Claude, "acme"),
    };
    let held = [
        (add(Some(Tool::Desktop)), sign_in_to_claude()),
        (
            Sheet::SignInAgain {
                account: AccountKey::new(Tool::Desktop, "work"),
            },
            sign_in(Tool::Desktop, Some("work")),
        ),
    ];
    let up = |sheet: &Sheet, starts_it: &Intent| {
        let mut model = Hand::new();
        let mut machine = desktop_machine(true);
        model.refresh(&mut machine);
        put_up(&mut model, &mut machine, sheet.clone());
        model.send(starts_it.clone());
        (model, machine)
    };
    for (sheet, starts_it) in &held {
        // Put up while Pitboard asks whether Claude runs, and while the question is asked.
        for asked in [false, true] {
            let (mut model, mut machine) = up(sheet, starts_it);
            if asked {
                model.run(&mut machine);
                assert!(model.shown().quit_question.is_some(), "{sheet:?}");
            }
            model.send(present(name.clone()));
            assert_eq!(model.shown().sheet.as_ref(), Some(sheet), "{asked}");
            model.run(&mut machine);
            let question = model.shown().quit_question.expect("asked");
            model.send(question.confirmed);
            model.send(present(name.clone()));
            assert_eq!(
                model.shown().sheet.as_ref(),
                Some(sheet),
                "{asked}: while Claude quits"
            );
        }
        let (mut model, mut machine) = up(sheet, starts_it);
        model.run(&mut machine);
        model.send(Intent::KeepAppOpen);
        model.send(present(name.clone()));
        assert_eq!(
            model.shown().sheet.as_ref(),
            Some(&name),
            "{sheet:?}: let go once the question is closed"
        );
    }
    let (mut model, mut machine) = adding_in_claude(true);
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let question = model.shown().quit_question.expect("asked");
    model.send(question.confirmed);
    model.run(&mut machine);
    let shown = model.on_a_mac();
    assert_eq!(shown.sheet, Some(add(Some(Tool::Desktop))));
    assert!(shown.signing_in_text.is_some(), "the wait is on screen");
}

#[test]
fn a_late_answer_beside_another_sign_in_quits_nothing() {
    let (mut model, mut machine) = adding_in_claude(true);
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let question = model.shown().quit_question.expect("asked");
    // Closed before the app sends its answer, which lets the sheet be replaced meanwhile.
    model.send(Intent::KeepAppOpen);
    put_up(&mut model, &mut machine, add(None));
    starts(&mut model, &mut machine, Tool::Claude, None);
    model.send(question.confirmed);
    model.send(Intent::CancelSignIn);
    model.run(&mut machine);
    assert_eq!(model.count(a_quit), 0);
    put_up(&mut model, &mut machine, add(Some(Tool::Desktop)));
    assert!(!model.on_a_mac().sheet_text.expect("the form").saving);
    model.send(Intent::CloseSheet);
    assert_eq!(model.shown().sheet, None);
}

#[test]
fn parking_for_a_sign_in_holds_the_index_until_its_read_is_over() {
    let (mut model, mut machine) = adding_in_claude(false);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    model.send(sign_in_to_claude());
    let held = model.next();
    let answer = machine.answer(held);
    model.give(answer);
    let sign_in = model.take(|job| matches!(job, Job::SignIn { .. }));
    machine.changed += 1;
    model.notice(&mut machine);
    assert_eq!(
        model.count(super::testing::machine::offline_read),
        0,
        "the park is this app's own change"
    );
    let started = machine.answer(sign_in);
    model.give(started);
    model.run(&mut machine);
    machine.changed += 1;
    model.notice(&mut machine);
    assert_eq!(
        model.count(super::testing::machine::offline_read),
        1,
        "let go once the read after it is over"
    );
}

#[test]
fn a_sign_in_again_of_the_account_in_use_is_said_as_a_new_login() {
    let mut model = Hand::new();
    let mut machine = desktop_machine(false);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    machine.enrolling = enrolled_as("work", EnrolledAs::InUse { again: true }, Vec::new());
    model.refresh(&mut machine);
    put_up(
        &mut model,
        &mut machine,
        Sheet::SignInAgain {
            account: AccountKey::new(Tool::Desktop, "work"),
        },
    );
    assert_eq!(
        model.on_a_mac().sheet_text.expect("the form").confirm,
        words::CONTINUE
    );
    model.send(sign_in(Tool::Desktop, Some("work")));
    model.run(&mut machine);
    let id = running(&model).id;
    ends(&mut model, &mut machine, id);
    let notice = model
        .on_a_mac()
        .notices
        .into_iter()
        .find(|notice| notice.id == "switch/desktop")
        .expect("what the sign-in did");
    assert_eq!(notice.title, words::signed_in_to(None, "work"));
    assert_eq!(
        notice.lines,
        [words::signed_in_now("work", true, Some("Claude"))]
    );
}

#[test]
fn a_resumed_add_offers_to_put_its_account_back() {
    let mut model = Hand::new();
    let read = crate::Status {
        awaiting: vec![awaiting("travel", "work", false)],
        ..status(vec![
            desktop_account("work", false),
            desktop_account("home", false),
        ])
    };
    let mut machine = desktop_machine(false);
    machine.answer = Ok(read);
    machine.enrolling_current = Err(refusal(
        "live_credential_absent",
        "Claude isn’t signed in.",
        Vec::new(),
    ));
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(Some(Tool::Desktop)));
    assert_eq!(
        model.on_a_mac().sheet_text.expect("the form").confirm,
        words::add_account_shown(Front::MacMenuBar, "Claude", false)
    );
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    assert_eq!(
        model.on_a_mac().sheet_text.expect("the form").confirm,
        words::CONTINUE
    );
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    let page = page(&model);
    assert_eq!(
        page.undo.map(|undo| (undo.title, undo.intent)),
        Some((
            words::switch_back_to(Front::MacMenuBar, "work"),
            Intent::SwitchTo {
                account: AccountKey::new(Tool::Desktop, "work")
            }
        ))
    );
    assert_eq!(page.cancel.title, words::LATER);
    assert!(!page.escape_cancels);
}

#[test]
fn nothing_parked_from_a_logged_out_claude_offers_no_put_back() {
    let mut model = Hand::new();
    let mut machine = desktop_machine(false);
    machine.answer = Ok(super::testing::records::warned(
        vec![
            desktop_account("work", true),
            desktop_account("home", false),
        ],
        vec![desktop_warning(
            "looks_signed_out",
            "Claude looks signed out since Pitboard last read work in use.",
        )],
    ));
    model.refresh(&mut machine);
    put_up(&mut model, &mut machine, add(Some(Tool::Desktop)));
    assert_eq!(
        model.on_a_mac().sheet_text.expect("the form").confirm,
        words::CONTINUE
    );
    model.send(sign_in_to_claude());
    model.run(&mut machine);
    assert_eq!(machine.signed_in, ["desktop/"]);
    let page = page(&model);
    assert_eq!(page.cancel.title, words::CANCEL);
    assert!(page.escape_cancels);
    assert_eq!(page.undo, None);
}

#[test]
fn no_undo_is_offered_before_the_core_says_what_it_parked() {
    let (mut model, mut machine) = adding_in_claude(false);
    machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
    model.send(sign_in_to_claude());
    let held = model.next();
    let answer = machine.answer(held);
    model.give(answer);
    let page = page(&model);
    assert_eq!(page.undo, None);
    assert!(!page.escape_cancels);
    assert_eq!(page.cancel.title, words::CANCEL);
    assert_eq!(page.waiting, words::signing_out("work").1);
}

#[test]
fn the_page_says_pitboard_opened_claude_only_where_it_did() {
    for moving in [true, false] {
        let (mut model, mut machine) = adding_in_claude(true);
        machine.put_back = Some(Key::new(ProviderId::Desktop, "work"));
        machine.moving = moving;
        quit_for_it(&mut model, &mut machine);
        assert_eq!(
            page(&model).steps,
            words::in_app_steps("Claude", None, !moving),
            "{moving}"
        );
    }
}

// An account due a sign-in, its parked login ending at `ends` where it has one.
fn due(
    label: &str,
    standing: pitboard_core::status::Standing,
    ends: Option<i64>,
) -> crate::Account {
    let mut account = claude(label, false, 0.0);
    account.standing = standing;
    account.parked = Some(crate::Parked {
        refresh_expires_at: ends,
        session_expires_at: None,
    });
    account
}

fn again(label: &str) -> Sheet {
    Sheet::SignInAgain {
        account: AccountKey::new(Tool::Claude, label),
    }
}

fn due_now(signed_in: &[&str]) -> Vec<crate::Account> {
    use pitboard_core::status::Standing;
    let mut accounts = vec![claude("work", true, 0.0)];
    for (label, standing, ends) in [
        ("soon", Standing::Expiring, Some(6 * 86_400)),
        ("gone", Standing::NothingParked, None),
    ] {
        accounts.push(match signed_in.contains(&label) {
            true => claude(label, false, 0.0),
            false => due(label, standing, ends),
        });
    }
    accounts
}

// What an app shows: the tool's own words, which say the same as the sheet's.
fn sheet_message(model: &Hand) -> String {
    let text = model.shown().sheet_text.expect("a sheet's words");
    assert_eq!(text.tools[0].message, text.message);
    text.message
}

#[test]
fn sign_in_to_all_puts_up_each_accounts_sheet_once_the_last_signed_in() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(due_now(&[]))));
    model.refresh(&mut machine);

    model.send(Intent::SignInToAll);
    model.run(&mut machine);
    assert_eq!(
        model.state.sheet,
        Some(again("gone")),
        "the one that no longer works first"
    );
    assert!(
        sheet_message(&model).ends_with("Account 1 of 2, then soon."),
        "{}",
        sheet_message(&model)
    );

    machine.enrolling = enrolled_as("gone", EnrolledAs::Renewed, Vec::new());
    machine.answer = Ok(status(due_now(&["gone"])));
    signs_in(&mut model, &mut machine, Tool::Claude, Some("gone"), &[]);
    assert_eq!(model.state.sheet, Some(again("soon")));
    assert!(sheet_message(&model).ends_with("Account 2 of 2, the last."));

    machine.enrolling = enrolled_as("soon", EnrolledAs::Renewed, Vec::new());
    machine.answer = Ok(status(due_now(&["gone", "soon"])));
    signs_in(&mut model, &mut machine, Tool::Claude, Some("soon"), &[]);
    assert_eq!(model.state.sheet, None);
    assert_eq!(model.state.sign_in_all, None);
}

#[test]
fn sign_in_to_all_stops_where_a_sheet_is_closed_before_its_account_signed_in() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(due_now(&[]))));
    model.refresh(&mut machine);
    model.send(Intent::SignInToAll);
    model.run(&mut machine);

    model.send(Intent::CloseSheet);
    model.refresh(&mut machine);

    assert_eq!(model.state.sheet, None);
    assert_eq!(model.state.sign_in_all, None);
}

#[test]
fn accounts_due_together_are_offered_as_one_in_the_window_and_the_menu() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(due_now(&[]))));
    model.refresh(&mut machine);

    let shown = model.shown();
    let notice = shown
        .notices
        .iter()
        .find(|notice| notice.id == "sign-ins-due")
        .expect("one notice for both");
    assert_eq!(notice.title, "2 accounts need a sign-in");
    assert_eq!(
        notice.lines,
        ["Sign in to gone and soon again, one after the other."]
    );
    assert_eq!(notice.actions[0].intent, Intent::SignInToAll);
    assert_eq!(notice.actions[0].title, "Sign In to All 2 Accounts…");
    let first = &shown.menu_notices.sign_ins[0];
    assert_eq!(
        (first.title.as_str(), &first.intent),
        ("Sign In to All 2 Accounts…", &Some(Intent::SignInToAll))
    );

    machine.answer = Ok(status(due_now(&["gone"])));
    model.refresh(&mut machine);
    let shown = model.shown();
    assert!(
        shown
            .notices
            .iter()
            .all(|notice| notice.id != "sign-ins-due")
    );
    assert!(
        (shown.menu_notices.sign_ins.iter()).all(|entry| entry.intent != Some(Intent::SignInToAll))
    );
}

#[test]
fn sign_in_to_all_counts_only_the_accounts_still_due() {
    use pitboard_core::status::Standing;
    let three = |signed_in: &[&str]| {
        let mut accounts = due_now(signed_in);
        if !signed_in.contains(&"late") {
            accounts.push(due("late", Standing::Expiring, Some(5 * 86_400)));
        }
        accounts
    };
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(three(&[]))));
    model.refresh(&mut machine);
    model.send(Intent::SignInToAll);
    model.run(&mut machine);
    assert!(sheet_message(&model).ends_with("Account 1 of 3, then late."));

    machine.enrolling = enrolled_as("gone", EnrolledAs::Renewed, Vec::new());
    // late was signed in to elsewhere meanwhile.
    machine.answer = Ok(status(three(&["gone", "late"])));
    signs_in(&mut model, &mut machine, Tool::Claude, Some("gone"), &[]);

    assert_eq!(model.state.sheet, Some(again("soon")));
    assert!(
        sheet_message(&model).ends_with("Account 2 of 2, the last."),
        "{}",
        sheet_message(&model)
    );
}

#[test]
fn a_cancel_stops_sign_in_to_all_even_once_its_sign_in_has_finished() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(due_now(&[]))));
    model.refresh(&mut machine);
    model.send(Intent::SignInToAll);
    model.run(&mut machine);
    machine.enrolling = enrolled_as("gone", EnrolledAs::Renewed, Vec::new());
    machine.answer = Ok(status(due_now(&["gone"])));
    let id = starts(&mut model, &mut machine, Tool::Claude, Some("gone"));
    model.give(Answer::SignInQuiet { id });

    // The close a person pressed as it finished reaches the model after it.
    model.send(Intent::CancelSignIn);
    model.send(Intent::CloseSheet);
    model.run(&mut machine);

    assert_eq!(model.state.sheet, None);
    assert_eq!(model.state.sign_in_all, None);
}

// Google's terms come before a first Antigravity account: nothing signs in to a new one or adds
// the one signed in until Continue, which keeps them for the whole home and goes on with what
// waited for them.
#[test]
fn nothing_adds_an_antigravity_account_before_its_terms_are_read() {
    use super::state::AfterTerms;
    for (asked, then) in [
        (sign_in(Tool::Agy, None), AfterTerms::SignIn),
        (Intent::Enrol { tool: Tool::Agy }, AfterTerms::Enrol),
    ] {
        let mut model = Hand::new();
        let mut machine = Stub::reading(Ok(status(Vec::new())));
        machine.found = vec![claude_code(), ProviderId::Agy];
        machine.terms_due = vec![ProviderId::Agy];
        put_up(&mut model, &mut machine, add(None));
        assert!(model.state.terms_due.contains(&ProviderId::Agy));

        let jobs = model.send(asked.clone());
        assert!(jobs.is_empty(), "{asked:?} waits for the terms: {jobs:?}");
        assert_eq!(model.state.sheet, Some(add(Some(Tool::Agy))));
        assert!(machine.signed_in.is_empty() && machine.enrolled.is_empty());

        let jobs = model.send(Intent::ReadTerms { tool: Tool::Agy });
        assert!(
            matches!(&jobs[..], [Job::ReadTerms { tool: ProviderId::Agy, then: t }] if *t == then),
            "{jobs:?}"
        );
        model.run(&mut machine);
        assert_eq!(machine.terms_read, [ProviderId::Agy]);
        assert!(!model.state.terms_due.contains(&ProviderId::Agy));
        match then {
            AfterTerms::SignIn => assert_eq!(machine.signed_in, ["agy/"]),
            AfterTerms::Enrol => assert_eq!(machine.enrolled.len(), 1, "{asked:?}"),
        }
    }
}

// Once read, or for any other tool, nothing waits.
#[test]
fn terms_read_once_or_none_to_read_hold_nothing_up() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.found = vec![claude_code(), ProviderId::Agy];
    put_up(&mut model, &mut machine, add(None));
    let jobs = model.send(sign_in(Tool::Agy, None));
    assert!(matches!(&jobs[..], [Job::SignIn { .. }]), "{jobs:?}");
    let jobs = model.send(Intent::ReadTerms { tool: Tool::Agy });
    assert!(jobs.is_empty(), "nothing due, nothing kept: {jobs:?}");
}

// The Add sheet shows Google's terms for Antigravity while they are unread, with a link to each
// of Google's pages, and its button continues, sending what reads them.
#[test]
fn the_add_sheet_shows_googles_terms_until_they_are_read() {
    let mut model = Hand::new();
    let mut machine = Stub::reading(Ok(status(Vec::new())));
    machine.found = vec![claude_code(), ProviderId::Agy];
    machine.terms_due = vec![ProviderId::Agy];
    put_up(&mut model, &mut machine, add(Some(Tool::Agy)));
    let text = model.shown().sheet_text.expect("the Add sheet");
    let agy = text
        .tools
        .iter()
        .find(|offered| offered.tool == Tool::Agy)
        .expect("Antigravity is offered");
    let terms = agy.terms.as_ref().expect("its terms are shown");
    assert_eq!(agy.confirm, words::CONTINUE);
    assert_eq!(terms.accept.intent, Intent::ReadTerms { tool: Tool::Agy });
    let links: Vec<&str> = terms.links.iter().map(|l| l.link.as_str()).collect();
    assert_eq!(
        links,
        [
            pitboard_core::words::ANTIGRAVITY_TERMS_URL,
            pitboard_core::words::ANTIGRAVITY_FAQ_URL
        ]
    );
    assert!(
        terms.message.contains("sends Google nothing itself"),
        "{}",
        terms.message
    );
    let claude = text
        .tools
        .iter()
        .find(|offered| offered.tool == Tool::Claude);
    assert!(claude.is_some_and(|claude| claude.terms.is_none()));

    model.send(Intent::ReadTerms { tool: Tool::Agy });
    model.run(&mut machine);
    let text = model.shown().sheet_text;
    let agy = text.and_then(|t| t.tools.into_iter().find(|o| o.tool == Tool::Agy));
    assert!(agy.is_none_or(|agy| agy.terms.is_none()), "read, so gone");
}
