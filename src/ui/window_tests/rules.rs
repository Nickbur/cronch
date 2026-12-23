//! The Rules view: the list, the inspector's tabs, the editor form, deleting
//! and the run history of one rule.

use super::{ECHO, FAIL, LONG, Window, rule};
use crate::model::{EnvVar, LastStatus, NotifyPolicy, OverlapPolicy, Rule, Schedule, ShellKind};
use crate::ui::editor::{IntervalUnit, ONCE_FORMAT, ScheduleMode, ShellChoice};
use crate::ui::state::{InspectorTab, View, filter_rules};
use chrono::{DateTime, Local, Utc};
use gpui_kit::{px, size};

macro_rules! fill {
    ($window:expr, $field:ident, $value:expr) => {
        $window.update(|this, window, cx| {
            this.$field
                .update(cx, |state, cx| state.set_value($value, window, cx))
        })
    };
}

const DOCUMENTS: &str = if cfg!(windows) {
    r"C:\Users\olena\Documents"
} else {
    "/Users/olena/Documents"
};

const SYSTEM_SHELL: &str = if cfg!(windows) {
    r"C:\Windows\System32\cmd.exe"
} else {
    "/bin/sh"
};

const SYSTEM_SHELL_ARGS: &str = if cfg!(windows) {
    "/C {cmd}"
} else {
    "-c {cmd}"
};

/// Element ids are looked up by static text.
fn id(prefix: &str, ix: usize) -> &'static str {
    Box::leak(format!("{prefix}-{ix}").into_boxed_str())
}

/// The form is taller than the window, and a click only lands on what is in
/// view.
fn tall(window: &mut Window) {
    window.cx.simulate_resize(size(px(1180.), px(1900.)));
    window.settle();
}

fn open_form(window: &mut Window, button: &'static str) {
    tall(window);
    window.click(button);
    assert!(window.read(|this| this.draft.is_some()));
}

/// A tall window with the form for a new rule, its name and command typed.
fn new_rule_form(name: &str) -> Window {
    let mut window = Window::open(&[]);
    open_form(&mut window, "empty-add");
    fill!(window, name, name.to_string());
    fill!(window, command, ECHO);
    window
}

fn saved_rules(window: &Window) -> Vec<Rule> {
    window.store.list_rules().unwrap()
}

fn only_saved_rule(window: &Window) -> Rule {
    let mut rules = saved_rules(window);
    assert_eq!(rules.len(), 1);
    rules.remove(0)
}

fn shell_count(window: &mut Window) -> usize {
    window.read(|this| this.catalog.shells.len())
}

fn listed(window: &mut Window) -> Vec<String> {
    window.update(|this, _, cx| {
        let query = this.search.read(cx).value().to_string();
        filter_rules(&this.rules, &query)
            .iter()
            .map(|rule| rule.name.clone())
            .collect()
    })
}

fn search_for(window: &mut Window, text: &str) {
    window.keys("ctrl-f");
    window.type_in(text);
}

fn clipboard(window: &mut Window) -> String {
    window
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

fn wait_for_finished_run(window: &mut Window) {
    window.wait_for("the run to finish", |window| {
        window.read(|this| {
            this.runs
                .first()
                .is_some_and(|run| run.finished_at.is_some())
        })
    });
}

fn once_rule(name: &str, at: DateTime<Utc>) -> Rule {
    let mut once = rule(name, ECHO);
    once.schedule = Schedule::Once { at };
    once
}

fn visit_every_tab(window: &mut Window) {
    assert!(window.is_drawn("copy-command"));
    window.click("inspector-tab-1");
    assert_eq!(window.read(|this| this.tab), InspectorTab::Advanced);
    assert!(window.is_drawn("edit-rule-bottom"));
    assert!(!window.is_drawn("copy-command"));
    window.click("inspector-tab-2");
    assert_eq!(window.read(|this| this.tab), InspectorTab::Runs);
    window.click("inspector-tab-0");
    assert_eq!(window.read(|this| this.tab), InspectorTab::Setup);
    assert!(window.is_drawn("copy-command"));
}

#[test]
fn an_empty_list_offers_to_create_the_first_rule() {
    let mut window = Window::open(&[]);
    assert!(window.is_drawn("no-selection-add"));
    assert!(!window.is_drawn("rule-row-0"));
    window.click("empty-add");
    assert!(window.read(|this| this.draft.is_some()));
    assert!(window.is_drawn("save-edit"));
}

#[test]
fn the_empty_inspector_and_the_new_button_open_the_form() {
    let mut window = Window::open(&[]);
    window.click("no-selection-add");
    assert!(window.read(|this| this.draft.is_some()));
    window.click("cancel-edit");
    window.click("add-rule");
    assert!(window.read(|this| this.draft.is_some()));
}

#[test]
fn search_narrows_the_list_by_name_command_and_status() {
    let backup = rule("Back up notes", ECHO);
    let mut rotate = rule("Rotate logs", "logrotate --force nginx.conf");
    rotate.last_status = LastStatus::Failed;
    let mut mirror = rule("Mirror photos", ECHO);
    mirror.enabled = false;
    let mut window = Window::open(&[backup, rotate, mirror]);

    search_for(&mut window, "notes");
    assert_eq!(listed(&mut window), ["Back up notes"]);
    assert!(!window.is_drawn("rule-row-1"));

    fill!(window, search, "nginx");
    assert_eq!(listed(&mut window), ["Rotate logs"]);
    fill!(window, search, "failed");
    assert_eq!(listed(&mut window), ["Rotate logs"]);
    fill!(window, search, "paused");
    assert_eq!(listed(&mut window), ["Mirror photos"]);
    assert!(window.is_drawn("rule-row-0"));
    assert!(!window.is_drawn("rule-row-1"));
}

#[test]
fn a_search_without_matches_can_be_cleared() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    search_for(&mut window, "invoices");
    assert!(!window.is_drawn("rule-row-0"));
    window.click("clear-search");
    assert!(window.read(|this| this.draft.is_none()));
    assert_eq!(listed(&mut window), ["Back up notes"]);
    assert!(window.is_drawn("rule-row-0"));
}

#[test]
fn clicking_a_row_selects_that_rule_on_its_setup_tab() {
    let first = rule("Back up notes", ECHO);
    let second = rule("Rotate logs", ECHO);
    let mut window = Window::open(&[first, second.clone()]);
    window.click("inspector-tab-1");
    window.click("delete-rule");
    window.click("rule-row-1");
    assert_eq!(window.read(|this| this.selected), Some(second.id));
    assert_eq!(window.read(|this| this.tab), InspectorTab::Setup);
    assert!(!window.read(|this| this.confirm_delete));
}

#[test]
fn an_interval_rule_shows_every_tab() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    visit_every_tab(&mut window);
}

#[test]
fn a_cron_rule_with_every_advanced_setting_shows_every_tab() {
    let mut nightly = rule("Rotate logs", ECHO);
    nightly.schedule = Schedule::Cron {
        expr: "0 2 * * *".into(),
    };
    nightly.shell = ShellKind::Custom {
        path: SYSTEM_SHELL.into(),
        arg_template: SYSTEM_SHELL_ARGS.into(),
    };
    nightly.working_dir = Some(DOCUMENTS.into());
    nightly.env = vec![EnvVar {
        key: "BACKUP_TARGET".into(),
        value: DOCUMENTS.into(),
    }];
    nightly.timeout_secs = 0;
    nightly.catch_up = false;
    nightly.overlap = OverlapPolicy::Queue;
    nightly.notify = NotifyPolicy::EveryRun;
    nightly.last_run = Some(Utc::now() - chrono::Duration::hours(3));
    nightly.last_exit_code = Some(0);
    nightly.last_status = LastStatus::Success;
    let mut window = Window::open(&[nightly]);
    visit_every_tab(&mut window);
}

#[test]
fn a_one_time_rule_that_already_passed_shows_every_tab() {
    let mut once = once_rule(
        "Archive 2025 invoices",
        Utc::now() - chrono::Duration::days(2),
    );
    once.notify = NotifyPolicy::Off;
    once.overlap = OverlapPolicy::Parallel;
    once.timeout_secs = 90;
    let mut window = Window::open(&[once]);
    visit_every_tab(&mut window);
}

#[test]
fn a_paused_rule_with_notifications_switched_off_shows_every_tab() {
    let mut paused = rule("Mirror photos", ECHO);
    paused.enabled = false;
    let mut window = Window::open(&[paused]);
    window.update(|this, _, cx| {
        this.notifications = false;
        cx.notify();
    });
    visit_every_tab(&mut window);
}

#[test]
fn a_rule_with_a_detected_shell_shows_every_tab() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    let key = window.read(|this| this.catalog.shells.first().map(|s| s.key.clone()));
    let key = key.expect("Windows and macOS always have a shell");
    let mut detected = only_saved_rule(&window);
    detected.shell = ShellKind::Detected { key };
    window.store.upsert_rule(&detected).unwrap();
    window.tick();
    visit_every_tab(&mut window);
}

#[test]
fn a_shell_missing_on_this_machine_stays_selectable_in_the_form() {
    let mut foreign = rule("Back up notes", ECHO);
    foreign.shell = ShellKind::Detected {
        key: "nushell-portable".into(),
    };
    let mut window = Window::open(&[foreign.clone()]);
    visit_every_tab(&mut window);
    open_form(&mut window, "edit-rule");
    let shells = shell_count(&mut window);
    assert!(window.is_drawn(id("shell-option", shells + 2)));
    window.click("save-edit");
    assert_eq!(only_saved_rule(&window).shell, foreign.shell);
}

#[test]
fn a_new_rule_is_saved_and_selected() {
    let mut window = new_rule_form("Back up notes");
    window.click("save-edit");
    let saved = only_saved_rule(&window);
    assert_eq!(saved.name, "Back up notes");
    assert_eq!(saved.command, ECHO);
    assert_eq!(saved.schedule, Schedule::Interval { seconds: 300 });
    assert_eq!(window.notice(), "Rule created");
    assert_eq!(window.read(|this| this.selected), Some(saved.id));
    assert!(window.read(|this| this.draft.is_none()));
    assert!(window.is_drawn("rule-row-0"));
}

#[test]
fn every_interval_unit_multiplies_the_typed_number() {
    for unit in IntervalUnit::ALL {
        let mut window = new_rule_form("Sync photos");
        fill!(window, interval, "2");
        window.click(id("interval-unit", unit.multiplier() as usize));
        window.click("save-edit");
        assert_eq!(
            only_saved_rule(&window).schedule,
            Schedule::Interval {
                seconds: 2 * unit.multiplier()
            },
            "{}",
            unit.label()
        );
    }
}

#[test]
fn a_cron_rule_is_created_from_the_form() {
    let mut window = new_rule_form("Rotate logs");
    window.click("schedule-mode-1");
    fill!(window, cron, "30 6 * * 1-5");
    window.click("save-edit");
    assert_eq!(
        only_saved_rule(&window).schedule,
        Schedule::Cron {
            expr: "30 6 * * 1-5".into()
        }
    );
}

#[test]
fn a_one_time_rule_is_created_from_the_form() {
    let mut window = new_rule_form("Archive invoices");
    window.click("schedule-mode-2");
    assert_eq!(
        window.read(|this| this.draft.as_ref().map(|d| d.schedule.mode)),
        Some(ScheduleMode::Once)
    );
    let typed = (Local::now() + chrono::Duration::days(3))
        .format(ONCE_FORMAT)
        .to_string();
    fill!(window, once, typed.clone());
    window.click("save-edit");
    let Schedule::Once { at } = only_saved_rule(&window).schedule else {
        panic!("a one-time schedule was not saved");
    };
    assert_eq!(
        at.with_timezone(&Local).format(ONCE_FORMAT).to_string(),
        typed
    );
}

#[test]
fn every_advanced_field_of_the_form_is_saved() {
    let mut window = new_rule_form("Back up notes");
    let direct = shell_count(&mut window) + 1;
    window.click(id("shell-option", direct));
    fill!(window, timeout, "120");
    fill!(window, working_dir, DOCUMENTS);
    fill!(window, env, "BACKUP_MODE=full\nRETENTION_DAYS=14");
    window.click("overlap-policy-2");
    window.click("notify-policy-1");
    window.update(|this, _, cx| {
        let draft = this.draft.as_mut().unwrap();
        draft.enabled = false;
        draft.catch_up = false;
        cx.notify();
    });
    window.click("save-edit");

    let saved = only_saved_rule(&window);
    assert_eq!(saved.shell, ShellKind::Direct);
    assert_eq!(saved.timeout_secs, 120);
    assert_eq!(saved.working_dir.as_deref(), Some(DOCUMENTS));
    let env: Vec<_> = saved
        .env
        .iter()
        .map(|e| (e.key.as_str(), e.value.as_str()))
        .collect();
    assert_eq!(env, [("BACKUP_MODE", "full"), ("RETENTION_DAYS", "14")]);
    assert_eq!(saved.overlap, OverlapPolicy::Parallel);
    assert_eq!(saved.notify, NotifyPolicy::EveryRun);
    assert!(!saved.enabled);
    assert!(!saved.catch_up);
}

#[test]
fn the_segments_of_the_form_change_the_draft() {
    let mut window = new_rule_form("Back up notes");
    window.click("overlap-policy-1");
    window.click("notify-policy-2");
    assert_eq!(
        window.read(|this| this.draft.as_ref().map(|d| (d.overlap, d.notify))),
        Some((OverlapPolicy::Queue, NotifyPolicy::Off))
    );
    window.click("overlap-policy-0");
    window.click("notify-policy-0");
    assert_eq!(
        window.read(|this| this.draft.as_ref().map(|d| (d.overlap, d.notify))),
        Some((OverlapPolicy::Skip, NotifyPolicy::OnFailure))
    );
    window.click("schedule-mode-1");
    window.click("schedule-mode-0");
    assert_eq!(
        window.read(|this| this.draft.as_ref().map(|d| d.schedule.mode)),
        Some(ScheduleMode::Interval)
    );
    window.click("open-recipes");
    assert!(crate::ui::platform::was_opened(
        "https://docs.burakov.net/cronch/recipes"
    ));
    assert!(window.read(|this| this.draft.is_some()));
}

#[test]
fn a_detected_shell_picked_in_the_form_is_saved() {
    let mut window = new_rule_form("Back up notes");
    let key = window.read(|this| this.catalog.shells.first().map(|s| s.key.clone()));
    let key = key.expect("Windows and macOS always have a shell");
    window.click(id("shell-option", 0));
    window.click("save-edit");
    assert_eq!(only_saved_rule(&window).shell, ShellKind::Detected { key });
}

#[test]
fn a_custom_shell_keeps_what_was_typed_and_is_saved() {
    let mut window = new_rule_form("Back up notes");
    let custom = shell_count(&mut window);
    window.click(id("shell-option", custom));
    fill!(window, shell_path, SYSTEM_SHELL);
    fill!(window, shell_args, SYSTEM_SHELL_ARGS);
    window.click(id("shell-option", custom + 1));
    assert_eq!(
        window.read(|this| this.draft.as_ref().map(|d| d.shell.clone())),
        Some(ShellChoice::Direct)
    );
    window.click(id("shell-option", custom));
    fill!(window, shell_path, SYSTEM_SHELL);
    fill!(window, shell_args, SYSTEM_SHELL_ARGS);
    window.click("save-edit");
    assert_eq!(
        only_saved_rule(&window).shell,
        ShellKind::Custom {
            path: SYSTEM_SHELL.into(),
            arg_template: SYSTEM_SHELL_ARGS.into(),
        }
    );
}

fn assert_refused(window: &mut Window, reason: &str) {
    window.click("save-edit");
    let error = window
        .read(|this| this.edit_error.clone())
        .unwrap_or_default();
    assert!(error.contains(reason), "unexpected message: {error}");
    assert!(window.read(|this| this.draft.is_some()));
    assert!(saved_rules(window).is_empty());
}

#[test]
fn an_empty_name_or_command_is_refused() {
    let mut window = new_rule_form("");
    assert_refused(&mut window, "Name must not be empty");
    fill!(window, name, "Back up notes");
    fill!(window, command, "   ");
    assert_refused(&mut window, "Command must not be empty");
}

#[test]
fn a_bad_cron_expression_is_refused() {
    let mut window = new_rule_form("Rotate logs");
    window.click("schedule-mode-1");
    fill!(window, cron, "every morning");
    assert_refused(&mut window, "Invalid cron expression");
}

#[test]
fn a_one_time_in_the_past_or_in_another_shape_is_refused() {
    let mut window = new_rule_form("Archive invoices");
    window.click("schedule-mode-2");
    fill!(window, once, "2020-03-01 09:00");
    assert_refused(&mut window, "Once time must be in the future");
    fill!(window, once, "next Friday");
    assert_refused(&mut window, "YYYY-MM-DD HH:MM");
}

#[test]
fn a_bad_interval_or_timeout_is_refused() {
    let mut window = new_rule_form("Sync photos");
    fill!(window, interval, "0");
    assert_refused(&mut window, "Interval must be at least 1 second");
    fill!(window, interval, "5");
    fill!(window, timeout, "soon");
    assert_refused(&mut window, "Timeout must be a whole number");
    fill!(window, timeout, "604801");
    assert_refused(&mut window, "at most 7 days");
}

#[test]
fn a_custom_shell_needs_a_path_and_the_command_placeholder() {
    let mut window = new_rule_form("Back up notes");
    let custom = shell_count(&mut window);
    window.click(id("shell-option", custom));
    assert_refused(&mut window, "Custom shell path must not be empty");
    fill!(window, shell_path, SYSTEM_SHELL);
    fill!(window, shell_args, "-c");
    assert_refused(&mut window, "must contain {cmd}");
}

#[test]
fn editing_a_rule_saves_the_change_under_the_same_id() {
    let mut nightly = rule("Back up notes", ECHO);
    nightly.shell = ShellKind::Custom {
        path: SYSTEM_SHELL.into(),
        arg_template: SYSTEM_SHELL_ARGS.into(),
    };
    let mut window = Window::open(&[nightly.clone()]);
    open_form(&mut window, "edit-rule");
    fill!(window, name, "Back up journal");
    window.click("save-edit");
    let saved = only_saved_rule(&window);
    assert_eq!(saved.id, nightly.id);
    assert_eq!(saved.name, "Back up journal");
    assert_eq!(saved.shell, nightly.shell);
    assert_eq!(window.notice(), "Rule saved");
    assert_eq!(window.read(|this| this.tab), InspectorTab::Setup);
}

#[test]
fn a_one_time_rule_that_already_ran_can_be_renamed() {
    let once = once_rule("Archive invoices", Utc::now() - chrono::Duration::days(2));
    let mut window = Window::open(std::slice::from_ref(&once));
    open_form(&mut window, "edit-rule");
    fill!(window, name, "Archive 2025 invoices");
    window.click("save-edit");
    assert_eq!(window.notice(), "Rule saved");
    assert_eq!(only_saved_rule(&window).name, "Archive 2025 invoices");
}

#[test]
fn cancelling_an_edit_leaves_the_rule_as_it_was() {
    let notes = rule("Back up notes", ECHO);
    let mut window = Window::open(&[notes]);
    window.click("inspector-tab-1");
    open_form(&mut window, "edit-rule-bottom");
    fill!(window, name, "Back up journal");
    window.click("cancel-edit");
    assert!(window.read(|this| this.draft.is_none()));
    assert_eq!(only_saved_rule(&window).name, "Back up notes");
}

#[test]
fn a_reopened_form_forgets_the_old_error() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    open_form(&mut window, "edit-rule");
    fill!(window, name, "");
    window.click("save-edit");
    assert!(window.read(|this| this.edit_error.is_some()));
    window.click("cancel-edit");
    open_form(&mut window, "edit-rule");
    assert!(window.read(|this| this.edit_error.is_none()));
}

#[test]
fn the_open_form_keeps_its_rule_when_something_else_asks_for_another() {
    let first = rule("Back up notes", ECHO);
    let second = rule("Rotate logs", ECHO);
    let mut window = Window::open(&[first.clone(), second.clone()]);
    open_form(&mut window, "edit-rule");
    window.click("rule-row-1");
    window.update(|this, _, cx| this.show_rule_runs(second.id, cx));
    assert_eq!(window.read(|this| this.selected), Some(first.id));
    assert!(window.read(|this| this.draft.is_some()));
}

#[test]
fn a_notification_click_opens_the_runs_of_its_rule() {
    let first = rule("Back up notes", ECHO);
    let second = rule("Rotate logs", ECHO);
    let mut window = Window::open(&[first, second.clone()]);
    window.click("rail-settings");
    window.update(|this, _, cx| this.show_rule_runs(second.id, cx));
    assert_eq!(window.read(|this| this.view), View::Rules);
    assert_eq!(window.read(|this| this.selected), Some(second.id));
    assert_eq!(window.read(|this| this.tab), InspectorTab::Runs);
    assert!(window.is_drawn("run-from-empty"));
}

#[test]
fn switching_a_rule_off_and_on_says_so() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.update(|this, _, cx| this.set_enabled(false, cx));
    assert_eq!(window.notice(), "Rule paused");
    assert!(!only_saved_rule(&window).enabled);
    window.update(|this, _, cx| this.set_enabled(true, cx));
    assert_eq!(window.notice(), "Rule enabled");
    assert!(only_saved_rule(&window).enabled);
}

#[test]
fn run_now_on_a_switched_off_rule_says_how_to_run_it() {
    let mut paused = rule("Back up notes", ECHO);
    paused.enabled = false;
    let mut window = Window::open(&[paused]);
    window.click("run-now");
    window.wait_for("the answer", |window| {
        window.notice() == "This rule is paused: switch Enabled on to run it"
    });
}

#[test]
fn deleting_asks_first_and_cancel_keeps_the_rule() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.click("delete-rule");
    assert!(window.is_drawn("confirm-delete"));
    window.click("cancel-delete");
    assert!(!window.is_drawn("confirm-delete"));
    assert_eq!(saved_rules(&window).len(), 1);
}

#[test]
fn a_confirmed_delete_removes_the_rule_and_selects_the_next() {
    let first = rule("Back up notes", ECHO);
    let second = rule("Rotate logs", ECHO);
    let mut window = Window::open(&[first, second.clone()]);
    window.click("delete-rule");
    window.click("confirm-delete");
    assert_eq!(window.notice(), "Rule deleted");
    assert_eq!(only_saved_rule(&window).id, second.id);
    assert_eq!(window.read(|this| this.selected), Some(second.id));

    window.click("delete-rule");
    window.click("confirm-delete");
    assert!(saved_rules(&window).is_empty());
    assert_eq!(window.read(|this| this.selected), None);
    assert!(window.is_drawn("empty-add"));
}

#[test]
fn a_finished_run_is_listed_and_its_output_can_be_copied() {
    let mut window = Window::open(&[rule("Say hello", ECHO)]);
    window.click("inspector-tab-2");
    window.click("run-from-empty");
    wait_for_finished_run(&mut window);
    window.click("run-row-0");
    assert!(window.read(|this| this.selected_run_full.as_ref().is_some_and(|r| r.success)));
    window.click("copy-output");
    assert_eq!(window.notice(), "Output copied");
    assert!(clipboard(&mut window).contains("hello"));
}

#[test]
fn the_command_of_a_rule_can_be_copied() {
    let mut window = Window::open(&[rule("Say hello", ECHO)]);
    window.click("copy-command");
    assert_eq!(window.notice(), "Command copied");
    assert_eq!(clipboard(&mut window), ECHO);
}

#[test]
fn a_failing_run_shows_its_exit_code() {
    let mut window = Window::open(&[rule("Check disk space", FAIL)]);
    window.click("run-now");
    wait_for_finished_run(&mut window);
    window.click("run-row-0");
    assert_eq!(
        window.read(|this| this
            .selected_run_full
            .as_ref()
            .map(|r| (r.success, r.exit_code))),
        Some((false, Some(3)))
    );
    assert!(
        !window.is_drawn("copy-output"),
        "a run that printed nothing has nothing to copy"
    );
}

#[test]
fn a_running_run_is_listed_before_it_finishes() {
    let mut long = rule("Sync photos", LONG);
    long.timeout_secs = 0;
    let mut window = Window::open(&[long]);
    window.click("run-now");
    window.wait_for("the run to appear", |window| {
        window.read(|this| this.selected_run_full.is_some())
    });
    assert!(window.read(|this| this.runs[0].finished_at.is_none()));
    assert!(window.is_drawn("run-row-0"));
}

#[test]
fn the_newest_run_is_selected_until_another_is_clicked() {
    let echo = rule("Say hello", ECHO);
    let mut window = Window::open_with(std::slice::from_ref(&echo), |store| {
        for hours_ago in [2, 1] {
            let at = Utc::now() - chrono::Duration::hours(hours_ago);
            store
                .record_skipped(echo.id, at, "schedule", "The previous run was still going")
                .unwrap();
        }
    });
    window.click("inspector-tab-2");
    let newest = window.read(|this| this.runs[0].id);
    let older = window.read(|this| this.runs[1].id);
    assert_eq!(window.read(|this| this.selected_run), Some(newest));
    window.click("run-row-1");
    assert_eq!(window.read(|this| this.selected_run), Some(older));
    window.tick();
    assert_eq!(window.read(|this| this.selected_run), Some(older));
}

#[test]
fn the_first_run_notice_can_be_dismissed_for_good() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.update(|this, _, cx| {
        this.first_run = true;
        cx.notify();
    });
    window.click("first-run-dismiss");
    assert!(!window.is_drawn("first-run-dismiss"));
    assert_eq!(
        window
            .store
            .setting_get("first_run_seen")
            .unwrap()
            .as_deref(),
        Some("1")
    );
}

#[test]
fn the_first_run_notice_leads_to_settings() {
    let mut window = Window::open(&[]);
    window.update(|this, _, cx| {
        this.first_run = true;
        cx.notify();
    });
    window.click("first-run-settings");
    assert_eq!(window.read(|this| this.view), View::Settings);
}

#[test]
fn the_crash_notice_can_be_dismissed() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.update(|this, _, cx| {
        this.crash = Some(Utc::now());
        cx.notify();
    });
    window.click("crash-dismiss");
    assert!(window.read(|this| this.crash.is_none()));
    assert!(!window.is_drawn("crash-dismiss"));
}

#[test]
fn the_list_follows_changes_made_behind_the_window() {
    let first = rule("Back up notes", ECHO);
    let mut window = Window::open(std::slice::from_ref(&first));
    let second = rule("Rotate logs", ECHO);
    window.store.upsert_rule(&second).unwrap();
    window.tick();
    assert!(window.is_drawn("rule-row-1"));

    window.click("delete-rule");
    window.store.delete_rule(first.id).unwrap();
    window.tick();
    assert_eq!(window.read(|this| this.selected), Some(second.id));
    assert!(!window.read(|this| this.confirm_delete));
    assert!(!window.is_drawn("rule-row-1"));
}
