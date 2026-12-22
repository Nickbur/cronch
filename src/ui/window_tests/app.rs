//! The window as a whole: the rail, the status bar, the keys and Run now.

use super::{ECHO, LONG, Window, rule};
use crate::model::{LastStatus, OverlapPolicy};
use crate::ui::state::View;

#[test]
fn the_window_opens_on_the_first_rule() {
    let first = rule("Back up notes", ECHO);
    let second = rule("Clear downloads", ECHO);
    let mut window = Window::open(&[first.clone(), second]);
    assert_eq!(window.read(|this| this.selected), Some(first.id));
    assert_eq!(window.read(|this| this.view), View::Rules);
    assert!(window.is_drawn("run-now"));
    assert!(window.is_drawn("rail-rules"));
}

#[test]
fn the_rail_opens_every_view_and_pauses_everything() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.click("rail-history");
    assert_eq!(window.read(|this| this.view), View::History);
    window.click("rail-settings");
    assert_eq!(window.read(|this| this.view), View::Settings);
    window.click("rail-rules");
    assert_eq!(window.read(|this| this.view), View::Rules);

    window.click("rail-pause");
    assert!(window.read(|this| this.paused));
    assert_eq!(window.notice(), "Schedules paused");
    window.wait_for("the scheduler to pause", |window| {
        window.engine.handle.is_paused()
    });
    window.click("rail-pause");
    assert!(!window.read(|this| this.paused));
    assert_eq!(window.notice(), "Schedules resumed");
}

#[test]
fn run_now_says_what_the_scheduler_did() {
    let echo = rule("Say hello", ECHO);
    let mut window = Window::open(std::slice::from_ref(&echo));
    window.click("run-now");
    window.wait_for("the answer", |window| window.notice() == "Run started");
    window.wait_for("the run to finish", |window| {
        window.read(|this| {
            this.runs
                .first()
                .is_some_and(|run| run.finished_at.is_some() && run.success)
        })
    });
    assert_eq!(
        window.store.get_rule(echo.id).unwrap().unwrap().last_status,
        LastStatus::Success
    );
}

#[test]
fn run_now_on_a_busy_rule_says_it_was_skipped() {
    let mut long = rule("Sync photos", LONG);
    long.timeout_secs = 0;
    long.overlap = OverlapPolicy::Skip;
    let mut window = Window::open(&[long]);
    window.click("run-now");
    window.wait_for("the first run", |window| window.notice() == "Run started");
    window.click("run-now");
    window.wait_for("the answer", |window| {
        window.notice() == "Still running, so this run was skipped"
    });
}

#[test]
fn keys_open_the_form_and_leave_it() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.keys("ctrl-n");
    assert!(window.read(|this| this.draft.is_some()));
    window.keys("escape");
    assert!(window.read(|this| this.draft.is_none()));
}

#[test]
fn the_pointer_is_a_hand_over_everything_that_can_be_pressed() {
    let mut window = Window::open(&[rule("Back up notes", ECHO), rule("Rotate logs", ECHO)]);
    for place in [
        "rail-history",
        "rail-pause",
        "add-rule",
        "run-now",
        "inspector-tab-1",
        "rule-row-1",
    ] {
        assert_eq!(window.pointer(place), "PointingHand", "{place}");
    }
}
