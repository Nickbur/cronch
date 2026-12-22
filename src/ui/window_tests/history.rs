//! The History view: the runs of every rule, the selected run's output and the
//! way back to its rule.

use super::{ECHO, LONG, Window, rule};
use crate::model::{LastStatus, Rule};
use crate::storage::Store;
use crate::ui::format::run_status;
use crate::ui::state::{InspectorTab, View};
use chrono::Utc;

fn record(store: &Store, rule: &Rule, minutes_ago: i64, stdout: &str, stderr: &str) -> i64 {
    let at = Utc::now() - chrono::Duration::minutes(minutes_ago);
    let run = store.begin_run(rule.id, at, "schedule").unwrap();
    store
        .finish_run(run, at, Some(0), LastStatus::Success, stdout, stderr)
        .unwrap();
    run
}

fn open_history(window: &mut Window) {
    window.click("rail-history");
    assert_eq!(window.read(|this| this.view), View::History);
}

/// Two rules with one run each, the backup's the newer one.
fn backup_and_rotation() -> (Window, Rule, Rule) {
    let backup = rule("Back up notes", ECHO);
    let rotate = rule("Rotate logs", ECHO);
    let mut window = Window::open_with(&[backup.clone(), rotate.clone()], |store| {
        record(store, &rotate, 30, "Rotated nginx.log", "");
        record(store, &backup, 5, "Copied 3 files", "");
    });
    open_history(&mut window);
    (window, backup, rotate)
}

fn listed(window: &mut Window) -> Vec<String> {
    window.read(|this| {
        this.history
            .iter()
            .map(|entry| entry.rule_name.clone())
            .collect()
    })
}

fn shown_output(window: &mut Window) -> Option<(String, String)> {
    window.read(|this| {
        this.history_full
            .as_ref()
            .map(|run| (run.stdout.clone(), run.stderr.clone()))
    })
}

fn clipboard(window: &mut Window) -> String {
    window
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

#[test]
fn a_history_without_runs_shows_its_empty_state() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    open_history(&mut window);
    assert_eq!(window.read(|this| this.history.len()), 0);
    assert_eq!(window.read(|this| this.history_selected), None);
    assert!(!window.is_drawn("history-row-0"));
    assert!(!window.is_drawn("open-rule"));
    assert!(!window.is_drawn("copy-history-output"));
    assert!(window.is_drawn("history-settings"));
}

#[test]
fn runs_of_every_rule_are_listed_newest_first() {
    let backup = rule("Back up notes", ECHO);
    let rotate = rule("Rotate logs", ECHO);
    let mut window = Window::open_with(&[backup.clone(), rotate.clone()], |store| {
        record(store, &backup, 90, "Copied 8 files", "");
        record(store, &backup, 5, "Copied 3 files", "");
        record(store, &rotate, 30, "Rotated nginx.log", "");
    });
    open_history(&mut window);
    assert_eq!(
        listed(&mut window),
        ["Back up notes", "Rotate logs", "Back up notes"]
    );
    assert!(window.is_drawn("history-row-2"));
    assert_eq!(
        shown_output(&mut window),
        Some(("Copied 3 files".into(), String::new()))
    );
}

#[test]
fn clicking_a_row_shows_that_run_and_its_output() {
    let (mut window, _, _) = backup_and_rotation();
    window.click("history-row-1");
    let older = window.read(|this| this.history[1].run.id);
    assert_eq!(window.read(|this| this.history_selected), Some(older));
    assert_eq!(
        shown_output(&mut window),
        Some(("Rotated nginx.log".into(), String::new()))
    );
    window.tick();
    assert_eq!(window.read(|this| this.history_selected), Some(older));
}

#[test]
fn copying_takes_both_output_streams() {
    let backup = rule("Back up notes", ECHO);
    let mut window = Window::open_with(std::slice::from_ref(&backup), |store| {
        record(store, &backup, 30, "", "notes.db is locked");
        record(
            store,
            &backup,
            5,
            "Copied 3 files",
            "warning: skipped 1 file",
        );
    });
    open_history(&mut window);
    window.click("copy-history-output");
    assert_eq!(
        clipboard(&mut window),
        "Copied 3 files\nwarning: skipped 1 file"
    );
    assert_eq!(window.notice(), "Output copied");

    window.click("history-row-1");
    window.click("copy-history-output");
    assert_eq!(clipboard(&mut window), "notes.db is locked");
}

#[test]
fn a_run_that_printed_nothing_offers_nothing_to_copy() {
    let backup = rule("Back up notes", ECHO);
    let mut window = Window::open_with(std::slice::from_ref(&backup), |store| {
        record(store, &backup, 5, "", "");
    });
    open_history(&mut window);
    assert!(window.is_drawn("open-rule"));
    assert!(!window.is_drawn("copy-history-output"));
}

#[test]
fn open_rule_leads_to_the_rule_of_the_selected_run() {
    let (mut window, _, rotate) = backup_and_rotation();
    window.click("history-row-1");
    window.click("open-rule");
    assert_eq!(window.read(|this| this.view), View::Rules);
    assert_eq!(window.read(|this| this.selected), Some(rotate.id));
    assert_eq!(window.read(|this| this.tab), InspectorTab::Setup);
    assert_eq!(window.read(|this| this.runs.len()), 1);
    assert!(window.is_drawn("run-now"));
}

// The database deletes a rule's runs with it.
#[test]
fn the_runs_of_a_deleted_rule_leave_history() {
    let (mut window, backup, _) = backup_and_rotation();
    window.store.delete_rule(backup.id).unwrap();
    window.tick();
    assert_eq!(listed(&mut window), ["Rotate logs"]);
    assert!(!window.is_drawn("history-row-1"));
    assert_eq!(
        shown_output(&mut window),
        Some(("Rotated nginx.log".into(), String::new()))
    );
}

#[test]
fn the_settings_button_of_history_opens_settings() {
    let mut window = Window::open(&[]);
    open_history(&mut window);
    window.click("history-settings");
    assert_eq!(window.read(|this| this.view), View::Settings);
}

#[test]
fn new_runs_appear_on_refresh_and_the_selection_stays() {
    let (mut window, _, rotate) = backup_and_rotation();
    let selected = window.read(|this| this.history_selected);
    record(&window.store, &rotate, 0, "Rotated error.log", "");
    window.tick();
    assert_eq!(
        listed(&mut window),
        ["Rotate logs", "Back up notes", "Rotate logs"]
    );
    assert!(window.is_drawn("history-row-2"));
    assert_eq!(window.read(|this| this.history_selected), selected);
}

#[test]
fn the_selected_run_gets_its_output_once_it_finishes() {
    let backup = rule("Back up notes", ECHO);
    let mut window = Window::open(std::slice::from_ref(&backup));
    open_history(&mut window);
    let run = window
        .store
        .begin_run(backup.id, Utc::now(), "schedule")
        .unwrap();
    window.tick();
    assert_eq!(window.read(|this| this.history_selected), Some(run));
    assert!(!window.is_drawn("copy-history-output"));

    window
        .store
        .finish_run(
            run,
            Utc::now(),
            Some(0),
            LastStatus::Success,
            "Copied 3 files",
            "",
        )
        .unwrap();
    window.tick();
    assert_eq!(
        shown_output(&mut window),
        Some(("Copied 3 files".into(), String::new()))
    );
    assert!(window.is_drawn("copy-history-output"));
}

#[test]
fn a_run_started_with_run_now_reaches_history_with_its_output() {
    let mut window = Window::open(&[rule("Say hello", ECHO)]);
    window.click("run-now");
    open_history(&mut window);
    window.wait_for("the run in History", |window| {
        window.read(|this| {
            this.history_full
                .as_ref()
                .is_some_and(|run| run.finished_at.is_some() && run.stdout.contains("hello"))
        })
    });
    assert_eq!(listed(&mut window), ["Say hello"]);
}

#[test]
fn a_run_still_going_is_listed_as_running() {
    let mut long = rule("Sync photos", LONG);
    long.timeout_secs = 0;
    let mut window = Window::open(&[long]);
    window.click("run-now");
    open_history(&mut window);
    window.wait_for("the run to be listed", |window| {
        window.read(|this| this.history_full.is_some())
    });
    assert_eq!(
        window.read(|this| run_status(&this.history[0].run)),
        LastStatus::Running
    );
    assert!(window.is_drawn("history-row-0"));
    assert!(!window.is_drawn("copy-history-output"));
}
