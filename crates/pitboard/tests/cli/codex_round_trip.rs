//! Drives the real binary through Codex enrolments and switches, against a synthetic Codex
//! home of the test's own and a stand-in for OpenAI.
//!
//! No real `codex` runs: a sign-in runs a stand-in that writes the login it was given into
//! the private home it is handed, which is all `codex login` leaves behind.

use crate::common;
use crate::common::{Env, codex_login, envelope};

/// The identity a Codex login's own claims give the account `account`: the ChatGPT account
/// with the person inside it, as the harness's logins carry both.
fn codex_id(account: &str) -> String {
    format!("{account}_user-{account}")
}

fn account(env: &Env, provider: &str, label: &str) -> serde_json::Value {
    env.state()["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["provider"] == provider && a["label"] == label)
        .cloned()
        .unwrap_or_else(|| panic!("{provider}/{label} is not enrolled"))
}

/// `work` signed in to Codex and enrolled, `personal` enrolled by signing in privately.
fn two_codex_accounts(name: &str) -> Env {
    let mut env = Env::new(name);
    env.codex_usage(10.0, 20.0);
    env.sign_in_codex(&env.uuid('w'), "w@example.com", "codex-refresh-w");
    let (_, err, code) = env.run(&["enroll", "codex/work"]);
    assert_eq!(code, 0, "enroll codex/work: {err}");
    env.install_fake_codex_login(&codex_login(
        &env.uuid('p'),
        "p@example.com",
        "codex-refresh-p",
    ));
    let (_, err, code) = env.run(&["enroll", "codex/personal", "--sign-in"]);
    assert_eq!(code, 0, "enroll codex/personal --sign-in: {err}");
    env
}

/// The Codex account signed in now is enrolled from its own login: its ID token names the
/// account, so nobody is asked, and nothing is parked while it stays signed in.
#[test]
fn the_codex_account_in_use_is_enrolled_from_its_own_login() {
    let env = Env::new("codex-current");
    env.sign_in_codex(&env.uuid('w'), "w@example.com", "codex-refresh-w");

    let (out, err, code) = env.run(&["--json", "enroll", "codex/work"]);
    assert_eq!(code, 0, "{err}");
    let data = &envelope(&out)["data"];
    assert_eq!(data["provider"], "codex");
    assert_eq!(data["enrolled"], "current");

    let work = account(&env, "codex", "work");
    assert_eq!(work["account_uuid"], codex_id(&env.uuid('w')));
    assert!(
        work["parked"].is_null(),
        "a copy of a login still in use would be a twin"
    );
    assert_eq!(env.in_use("codex").as_deref(), Some("work"));
}

/// A second account signs in through Codex's own login, pointed at a private home, so the
/// account in use is never signed out and never revoked. What it signed in to is parked as
/// a Codex account, and the private home is gone afterwards.
#[test]
fn a_second_codex_account_signs_in_privately_and_the_one_in_use_stays() {
    let env = two_codex_accounts("codex-sign-in");

    assert_eq!(
        env.codex_live()["tokens"]["refresh_token"],
        "codex-refresh-w",
        "the login in use is untouched"
    );
    let personal = account(&env, "codex", "personal");
    assert_eq!(personal["account_uuid"], codex_id(&env.uuid('p')));
    let parked = personal["parked"]["service"]
        .as_str()
        .expect("the new login is parked");
    assert!(env.is_parked(parked));
    assert!(
        !env.root.join("pitboard/signin").exists(),
        "the private home a sign-in used is taken away"
    );
}

/// A Codex switch moves one login in and the other out, and says to restart `codex`
/// rather than counting down seconds nothing will ever follow.
#[test]
fn a_codex_switch_moves_the_login_and_says_to_restart_codex() {
    let env = two_codex_accounts("codex-switch");
    let personal_park = account(&env, "codex", "personal")["parked"]["service"]
        .as_str()
        .unwrap()
        .to_string();

    let (out, err, code) = env.run(&["use", "codex/personal"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("Restart any running `codex`"), "{out}");

    assert_eq!(
        env.codex_live()["tokens"]["refresh_token"],
        "codex-refresh-p"
    );
    assert_eq!(env.in_use("codex").as_deref(), Some("personal"));
    assert!(account(&env, "codex", "personal")["parked"].is_null());
    let work_park = account(&env, "codex", "work")["parked"]["service"]
        .as_str()
        .expect("the outgoing login is parked")
        .to_string();
    assert!(env.is_parked(&work_park));
    assert!(
        !env.is_parked(&personal_park),
        "the incoming login's park is gone once it is live: a copy of it would be a twin"
    );

    let (out, err, code) = env.run(&["--json", "use", "codex/work"]);
    assert_eq!(code, 0, "{err}");
    let data = &envelope(&out)["data"];
    assert_eq!(data["provider"], "codex");
    assert_eq!(data["adoption"]["follows"], "restart");
    assert_eq!(data["adoption"]["program"], "codex");
    assert!(
        data["adoption_ceiling_seconds"].is_null(),
        "no number of seconds for a tool that never follows: {data}"
    );
    assert_eq!(
        env.codex_live()["tokens"]["refresh_token"],
        "codex-refresh-w"
    );
}

/// Signing in again to the Codex account in use writes the new login into `auth.json`, the
/// way `codex login` would, and parks nothing. Parked beside the old login, the new one was
/// thrown away by the next switch away, which parked the old one over it.
#[test]
fn signing_in_again_to_the_codex_account_in_use_puts_the_new_login_in_use() {
    let env = two_codex_accounts("codex-again");
    env.install_fake_codex_login(&codex_login(
        &env.uuid('w'),
        "w@example.com",
        "codex-refresh-w2",
    ));

    let (out, err, code) = env.run(&["--json", "enroll", "codex/work", "--sign-in"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(envelope(&out)["data"]["enrolled"], "in_use", "{out}");
    assert_eq!(
        env.codex_live()["tokens"]["refresh_token"],
        "codex-refresh-w2"
    );
    assert!(
        account(&env, "codex", "work")["parked"].is_null(),
        "nothing is parked beside the login in use"
    );

    let (_, err, code) = env.run(&["use", "codex/personal"]);
    assert_eq!(code, 0, "{err}");
    let (_, err, code) = env.run(&["use", "codex/work"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        env.codex_live()["tokens"]["refresh_token"],
        "codex-refresh-w2",
        "the switch away parked the new login, and the switch back put it in use"
    );
}

/// Two tools can each have a `work`. A bare `work` then names two accounts and is refused
/// with both listed; a prefix names exactly one.
#[test]
fn the_same_label_on_both_tools_is_two_accounts() {
    let mut env = Env::new("codex-same-label");
    env.codex_usage(10.0, 20.0);
    let (a, o) = (env.uuid('a'), env.uuid('o'));
    env.sign_in(&a, "a@example.com", &o, "refresh-a");
    let (_, err, code) = env.run(&["enroll", "work"]);
    assert_eq!(code, 0, "enroll work: {err}");
    env.sign_in_codex(&env.uuid('w'), "w@example.com", "codex-refresh-w");
    let (_, err, code) = env.run(&["enroll", "codex/work"]);
    assert_eq!(code, 0, "enroll codex/work: {err}");

    assert_eq!(account(&env, "claude", "work")["account_uuid"], a);
    assert_eq!(
        account(&env, "codex", "work")["account_uuid"],
        codex_id(&env.uuid('w'))
    );

    let (out, _, code) = env.run(&["--json", "use", "work"]);
    assert_ne!(code, 0);
    let error = &envelope(&out)["error"];
    assert_eq!(error["code"], "label_ambiguous", "{error}");
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("claude/work") && message.contains("codex/work"),
        "{message}"
    );

    let (out, err, code) = env.run(&["use", "codex/work"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("already signed in"), "{out}");
}

/// A sign-in for a tool that is not installed is refused before any browser opens, naming
/// the program it looked for.
///
/// `PATH` holds nothing but an empty directory, so no `codex` can be found, whatever this
/// machine has installed: the real one must never run under a test.
#[test]
fn a_codex_sign_in_without_codex_says_so_first() {
    let env = Env::new("codex-missing");
    let empty = env.root.join("nothing-on-path");
    std::fs::create_dir_all(&empty).unwrap();
    let out = env
        .command(&["--json", "enroll", "codex/personal", "--sign-in"])
        .env("PATH", &empty)
        .output()
        .expect("Pitboard runs");
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!said.contains("Opening Codex's sign-in"), "{said}");
    let error = &envelope(&String::from_utf8_lossy(&out.stdout))["error"];
    assert_eq!(error["code"], "codex_program_missing", "{error}");
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Codex"),
        "{error}"
    );
    assert!(
        !env.root.join("pitboard/signin").exists(),
        "nothing was started, so there is nothing to clean up"
    );
}

/// A Codex installed with npm is a script that starts through `env`, which finds its
/// interpreter on `PATH`, and npm puts that interpreter beside the program under a prefix an
/// app opened from Finder does not have on its `PATH`. Named by the path it was found at,
/// with a search path lacking its directory, the sign-in still starts and hands back the
/// login it stored.
///
/// Driven through the library, the way the app drives it: the command line looks for a
/// program on its own `PATH`, where its directory always is.
#[test]
fn an_npm_installed_codex_signs_in_from_a_path_without_its_directory() {
    let env = Env::new("codex-npm");
    let program = env.install_fake_npm_codex_login(&codex_login(
        &env.uuid('p'),
        "p@example.com",
        "codex-refresh-p",
    ));
    let search = std::env::join_paths(common::os::system_folders()).expect("a search path");
    let alone = std::process::Command::new(&program)
        .arg("login")
        .env_clear()
        .env("PATH", &search)
        .output()
        .expect("the program starts");
    assert!(
        common::os::found_no_interpreter(alone.status),
        "the stand-in cannot start from that PATH on its own, so the test would prove \
         nothing: {alone:?}"
    );
    let search = search.into_string().expect("a search path in Unicode");

    let ctx = pitboard_core::context::Context::new(env.root.clone())
        .with_pitboard_home(env.root.join("pitboard"))
        .with_claude_config_dir(env.root.to_string_lossy().into_owned())
        .with_codex_home(env.codex_home().to_string_lossy().into_owned())
        .with_codex_program(program)
        .with_search_path(search);
    let pitboard = pitboard_core::service::Pitboard::new(ctx);
    let signing_in = pitboard
        .sign_in_watched("codex/personal")
        .unwrap_or_else(|failed| panic!("the sign-in did not start: {}", failed.error));
    let said = signing_in.said();
    let login = signing_in
        .finish()
        .unwrap_or_else(|e| panic!("the sign-in did not finish: {e}"));
    assert_eq!(login.provider(), pitboard_core::provider::ProviderId::Codex);
    let heard: String = std::iter::from_fn(|| said.next()).collect();
    assert!(heard.contains("Successfully logged in"), "{heard}");
    assert!(
        !env.codex_home().join("auth.json").exists(),
        "it signed in to the private home and nowhere else"
    );
}

// Codex 0.164.0's usage answer names the login it is for, and gives a model's own limits under
// its `limit_name` (`codex_model_limits`).
#[test]
fn a_codex_answer_gives_a_models_limits_and_nothing_of_another_account() {
    let weekly = serde_json::json!({
        "used_percent": 40, "limit_window_seconds": 604_800, "reset_at": 1_790_500_000i64
    });
    let read = |name: &str, answered_as: &str| {
        let mut env = Env::new(name);
        let work = env.uuid('w');
        env.codex_usage_answer(&serde_json::json!({
            "plan_type": "pro",
            "account_id": if answered_as == "work" { work.clone() } else { answered_as.into() },
            "user_id": format!("user-{work}"),
            "rate_limit": {"primary_window": null, "secondary_window": weekly},
            "additional_rate_limits": [{
                "limit_name": "codex_other",
                "metered_feature": "codex_other",
                "rate_limit": {"primary_window": weekly, "secondary_window": null}
            }],
        }));
        env.sign_in_codex(&work, "w@example.com", "codex-refresh-w");
        let (_, err, code) = env.run(&["enroll", "codex/work"]);
        assert_eq!(code, 0, "enroll codex/work: {err}");
        let (out, err, code) = env.run(&["--json", "status", "--fresh"]);
        assert_eq!(code, 0, "{err}");
        envelope(&out)["data"]["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["provider"] == "codex")
            .cloned()
            .expect("codex/work")
    };

    let work = read("codex-model-limits", "work");
    let windows: Vec<(String, serde_json::Value)> = work["usage"]["windows"]
        .as_array()
        .expect("windows")
        .iter()
        .map(|w| (w["kind"].as_str().unwrap().to_owned(), w["scope"].clone()))
        .collect();
    assert_eq!(
        windows,
        [
            ("weekly_all".to_owned(), serde_json::Value::Null),
            ("weekly_scoped".to_owned(), serde_json::json!("codex_other")),
        ]
    );

    let another = read("codex-another-account", "someone-else");
    assert!(another["usage"].is_null(), "{another}");
    assert_eq!(another["stale"], "answer_not_understood");
}

/// A banked reset is spent only once asked for with `--yes`, and the account's limits and what
/// it holds after are said as OpenAI says them.
#[test]
fn a_banked_reset_is_spent_only_with_yes() {
    let mut env = two_codex_accounts("codex-spend-reset");
    let spend = env.codex_spends(
        &serde_json::json!({"code": "reset", "credit": {}, "windows_reset": 2}),
        1,
    );

    let (out, _, code) = env.run(&["--json", "spend-reset", "codex/personal"]);
    assert_eq!(code, 2, "{out}");
    assert_eq!(envelope(&out)["error"]["code"], "confirmation_needed");

    let (out, err, code) = env.run(&["--json", "spend-reset", "codex/personal", "--yes"]);
    assert_eq!(code, 0, "{err}");
    let data = &envelope(&out)["data"];
    assert_eq!(data["label"], "codex/personal");
    assert_eq!(data["limits"], 2);
    spend.assert();
}

/// An account holding none spends nothing, and says so in its own code.
#[test]
fn an_account_holding_no_banked_reset_is_refused() {
    let mut env = two_codex_accounts("codex-spend-none");
    let _spend = env.codex_spends(
        &serde_json::json!({"code": "no_credit", "credit": null, "windows_reset": 0}),
        1,
    );

    let (out, _, code) = env.run(&["--json", "spend-reset", "codex/work", "--yes"]);
    assert_eq!(code, 1, "{out}");
    assert_eq!(envelope(&out)["error"]["code"], "banked_reset_none_held");
}

/// A label that names no account is said to be one, with nobody to ask and no `--yes` too,
/// as `forget` says it, and not a confirmation it cannot be given.
#[test]
fn spending_one_of_an_unknown_account_says_it_is_unknown() {
    let env = two_codex_accounts("codex-spend-unknown");

    let (out, _, code) = env.run(&["--json", "spend-reset", "codex/wrok"]);
    assert_eq!(code, 1, "{out}");
    assert_eq!(envelope(&out)["error"]["code"], "account_unknown");
}

/// OpenAI's usage answer says how many banked resets the account holds
/// (`codex_usage_endpoint`). `status` says so under its limits, and the reading keeps it, so
/// `--offline` says it too.
#[test]
fn the_banked_resets_a_codex_account_holds_are_said_and_kept() {
    let mut env = Env::new("codex-banked-resets");
    env.codex_usage(10.0, 20.0);
    env.sign_in_codex(&env.uuid('w'), "w@example.com", "codex-refresh-w");
    let (_, err, code) = env.run(&["enroll", "codex/work"]);
    assert_eq!(code, 0, "enroll codex/work: {err}");

    for args in [&["status", "--fresh"][..], &["status", "--offline"]] {
        let (out, err, code) = env.run(args);
        assert_eq!(code, 0, "{args:?}: {err}");
        assert!(out.contains("2 banked resets"), "{args:?}: {out}");
    }
}
