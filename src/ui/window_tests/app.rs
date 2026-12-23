//! The window as a whole: the rail, the status bar, the keys and Run now.

use super::{ECHO, LONG, Window, rule};
use crate::model::{LastStatus, OverlapPolicy};
use crate::notify::Opens;
use crate::ui::app::ShowRequest;
use crate::ui::state::{InspectorTab, View};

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

#[test]
fn add_rule_from_the_tray_waits_while_the_window_is_held() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.click("rail-history");
    let mut asked = ShowRequest::default();
    asked.add_rule();
    assert!(!window.look_while_held(&mut asked));
    assert!(!window.look_while_held(&mut asked));
    assert!(asked.is_pending());
    assert_eq!(window.read(|this| this.view), View::History);
    assert!(window.read(|this| this.draft.is_none()));

    assert!(window.look(&mut asked));
    assert!(!asked.is_pending());
    assert_eq!(window.read(|this| this.view), View::Rules);
    assert!(window.read(|this| this.draft.is_some()));
}

#[test]
fn a_notification_click_on_a_held_window_opens_its_rule_later() {
    let notes = rule("Back up notes", ECHO);
    let photos = rule("Sync photos", ECHO);
    let mut window = Window::open(&[notes.clone(), photos.clone()]);
    assert_eq!(window.read(|this| this.selected), Some(notes.id));
    let mut asked = ShowRequest::default();
    asked.open(Opens::Rule(photos.id));
    assert!(!window.look_while_held(&mut asked));
    // A click on one of Cronch's own notices meanwhile keeps the rule.
    asked.open(Opens::Window);

    assert!(window.look(&mut asked));
    assert_eq!(window.read(|this| this.selected), Some(photos.id));
    assert_eq!(window.read(|this| this.tab), InspectorTab::Runs);
}

#[test]
fn the_newest_place_a_click_asked_for_wins() {
    let notes = rule("Back up notes", ECHO);
    let mut window = Window::open(std::slice::from_ref(&notes));
    let mut asked = ShowRequest::default();
    asked.open(Opens::Rule(notes.id));
    assert!(!window.look_while_held(&mut asked));
    asked.open(Opens::Settings);

    assert!(window.look(&mut asked));
    assert_eq!(window.read(|this| this.view), View::Settings);
    assert_eq!(window.read(|this| this.tab), InspectorTab::Setup);
}

#[test]
fn a_second_launch_brings_the_window_back_as_it_was() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.click("rail-history");
    let mut asked = ShowRequest::default();
    asked.show();
    assert!(window.look(&mut asked));
    assert!(!asked.is_pending());
    assert_eq!(window.read(|this| this.view), View::History);
}
