//! Switches of Antigravity's login between the two slots agy keeps one in (`agy_two_slots`).

use super::enroll::{enroll, planted};
use super::harness::NOW;
use super::*;
use crate::context::ScratchMachine;
use crate::fault;
use crate::provider::agy::live::AgyLogin;
use crate::provider::agy::{login_for_a_test, paths};
use crate::store::RawStore;
use crate::time::{Clock, FixedClock};
use serde_json::json;
use std::sync::Arc;

const SERVICE: &str = "pitboard-citest-agy-slots";
const UNIFIED: &str = "pitboard-citest-agy-slots/antigravity-unified";

struct Rig {
    m: ScratchMachine,
    root: tempfile::TempDir,
}

fn login(who: &str, unified: bool) -> Value {
    let mut login = login_for_a_test(
        &format!("{who}@example.com"),
        who,
        &format!("{who}-refresh"),
    );
    login["unified"] = json!(unified);
    login
}

fn key(label: &str) -> Key {
    Key::new(ProviderId::Agy, label)
}

impl Rig {
    // `here` signed in and `there` parked.
    fn new(here: &Value, there: &Value) -> Rig {
        let root = tempfile::tempdir().expect("a scratch home");
        let m = ScratchMachine::at(root.path(), |ctx| {
            ctx.with_agy_service(SERVICE)
                .with_clock(Arc::new(FixedClock::at(NOW)) as Arc<dyn Clock>)
        });
        let rig = Rig { m, root };
        AgyLogin::of(&rig.m.ctx)
            .write(Permit::for_a_test(), SERVICE, &here.to_string())
            .expect("signed in");
        enroll(rig.settled(), &key("here"), None).expect("enrolled");
        rig.adds("there", there).expect("parked");
        rig
    }

    fn settled(&self) -> Settled {
        settle(&self.m.ctx, Permit::for_a_test(), None)
            .expect("settled")
            .0
    }

    fn adds(&self, label: &str, login: &Value) -> Result<()> {
        let tool = provider::document(ProviderId::Agy);
        let signed_in = planted(&self.m.ctx, Permit::for_a_test(), tool, login.clone())?;
        enroll(self.settled(), &key(label), Some(signed_in)).map(|_| ())
    }

    fn switches(&self, label: &str) -> Result<()> {
        switch(self.settled(), &key(label)).map(|_| ())
    }

    fn live(&self) -> Option<Value> {
        AgyLogin::of(&self.m.ctx)
            .read(SERVICE)
            .expect("read")
            .map(|login| serde_json::from_str(&login).expect("JSON"))
    }

    fn holds(&self, item: &str) -> bool {
        self.m.host.live().peek(item).is_some()
    }

    fn legacy_file(&self) -> PathBuf {
        paths::server_file(&self.m.ctx.home, paths::Slot::Legacy)
    }

    // What agy left in the older slot.
    fn left(&self, login: &str) {
        self.m
            .host
            .file_at(self.legacy_file())
            .plant(SERVICE, login);
    }

    fn parked(&self, label: &str) -> Option<Value> {
        let state = state::load(&self.m.ctx).expect("state");
        let park = state.get(&key(label))?.parked.clone()?;
        let raw = store::vault_read(&self.m.ctx, &park.service).expect("read")?;
        serde_json::from_str(&raw).ok()
    }
}

#[test]
fn a_switch_moves_a_login_from_either_slot_to_the_other() {
    for unified in [true, false] {
        let rig = Rig::new(&login("here", !unified), &login("there", unified));
        rig.switches("there").expect("switched");
        assert_eq!(rig.live(), Some(login("there", unified)));
        assert_eq!(rig.parked("here"), Some(login("here", !unified)));
        assert_ne!(rig.holds(SERVICE), rig.holds(UNIFIED), "one copy");
        rig.switches("here").expect("and back");
        assert_eq!(rig.live(), Some(login("here", !unified)));
    }
}

#[test]
fn a_switch_that_would_write_over_a_login_nobody_parked_is_refused() {
    let rig = Rig::new(&login("here", true), &login("there", false));
    let left = login("stranger", false);
    rig.left(&left.to_string());
    let refused = rig.switches("there").expect_err("refused");
    assert_eq!(refused.code(), "unread_login_not_parked", "{refused}");
    assert!(
        refused.to_string().contains("stranger@example.com"),
        "{refused}"
    );
    assert_eq!(rig.live(), Some(login("here", true)));
    assert!(
        rig.m
            .host
            .file_at(rig.legacy_file())
            .peek(SERVICE)
            .is_some()
    );

    rig.adds("stranger", &login("stranger", true))
        .expect("added");
    rig.switches("there").expect("its account is parked now");
    assert_eq!(rig.live(), Some(login("there", false)));
}

#[test]
fn a_login_left_unfinished_is_no_reason_to_refuse() {
    let rig = Rig::new(&login("here", true), &login("there", false));
    let mut left = login("stranger", false);
    left["auth_method"] = json!("gcp");
    left["project_id"] = json!("");
    left["user_tier"] = json!("");
    rig.left(&left.to_string());
    rig.switches("there").expect("switched");
    assert_eq!(rig.live(), Some(login("there", false)));
}

#[test]
fn a_damaged_file_agy_does_not_read_stops_no_switch() {
    let rig = Rig::new(&login("here", true), &login("there", false));
    rig.left("{");
    rig.switches("there").expect("switched");
    assert_eq!(rig.live(), Some(login("there", false)));
}

#[test]
fn a_switch_between_slots_killed_at_any_step_leaves_one_copy_of_each_login() {
    for (unified, points) in [
        (true, ["agy.unified_written", "agy.marked"]),
        (false, ["agy.legacy_written", "agy.unmarked"]),
    ] {
        for point in points {
            let rig = Rig::new(&login("here", !unified), &login("there", unified));
            let settled = rig.settled();
            let died = fault::killing(point, || switch(settled, &key("there")));
            assert_eq!(died.unwrap_err(), point);
            for _ in 0..2 {
                drop(rig.settled());
                let live = rig.live().expect("signed in");
                assert_ne!(rig.holds(SERVICE), rig.holds(UNIFIED), "{point}: one copy");
                let parked = if live == login("there", unified) {
                    assert_eq!(rig.parked("there"), None, "{point}");
                    rig.parked("here") == Some(login("here", !unified))
                } else {
                    assert_eq!(rig.parked("here"), None, "{point}");
                    rig.parked("there") == Some(login("there", unified))
                };
                assert!(parked, "{point}: the other account keeps its login");
            }
        }
    }
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test spoils its own scratch home"
)]
fn a_switch_whose_mark_will_not_go_leaves_the_older_slot_as_it_was() {
    let rig = Rig::new(&login("here", true), &login("there", false));
    let flag = paths::session_flag(rig.root.path());
    std::fs::remove_file(&flag).expect("removed");
    std::fs::create_dir_all(flag.join("full")).expect("a folder nothing removes as a file");
    rig.switches("there").expect_err("the mark stays");
    assert_eq!(rig.live(), Some(login("here", true)));
    assert!(!rig.holds(SERVICE), "no second copy of the login going in");
    assert_eq!(rig.parked("there"), Some(login("there", false)));
}

#[test]
fn a_sign_in_left_unfinished_never_takes_a_working_parks_place() {
    let rig = Rig::new(&login("here", true), &login("there", true));
    let mut unfinished = login("there", true);
    unfinished["auth_method"] = json!("gcp");
    unfinished["project_id"] = json!("");
    unfinished["user_tier"] = json!("");
    let refused = rig.adds("there", &unfinished).expect_err("refused");
    assert_eq!(refused.code(), "login_restricted", "{refused}");
    assert_eq!(rig.parked("there"), Some(login("there", true)));
}

#[test]
fn a_login_agy_reads_as_signed_out_is_not_enrolled() {
    let rig = Rig::new(&login("here", true), &login("there", true));
    let mut unfinished = login("stranger", true);
    unfinished["auth_method"] = json!("");
    AgyLogin::of(&rig.m.ctx)
        .write(Permit::for_a_test(), SERVICE, &unfinished.to_string())
        .expect("signed in");
    let refused = enroll(rig.settled(), &key("stranger"), None).expect_err("refused");
    assert_eq!(refused.code(), "login_restricted", "{refused}");
}

#[test]
fn signing_in_again_never_writes_over_a_login_nobody_parked() {
    let rig = Rig::new(&login("here", true), &login("there", true));
    rig.left(&login("stranger", false).to_string());
    let refused = rig
        .adds("here", &login("here", false))
        .expect_err("refused");
    assert_eq!(refused.code(), "unread_login_not_parked", "{refused}");
    assert_eq!(rig.live(), Some(login("here", true)));
}

#[test]
fn a_login_left_unfinished_is_never_parked_over_a_working_one() {
    let rig = Rig::new(&login("here", true), &login("there", true));
    let mut unfinished = login("there", true);
    unfinished["auth_method"] = json!("");
    unfinished["token"]["refresh_token"] = json!("unfinished-refresh");
    AgyLogin::of(&rig.m.ctx)
        .write(Permit::for_a_test(), SERVICE, &unfinished.to_string())
        .expect("signed in outside Pitboard");
    rig.adds("here", &login("here", true)).expect("parked");
    let refused = rig.switches("here").expect_err("refused");
    assert_eq!(refused.code(), "login_restricted", "{refused}");
    assert_eq!(rig.parked("there"), Some(login("there", true)));
}
