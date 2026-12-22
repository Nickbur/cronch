//! The Settings view. The login item, the file dialogs, the update feed, the
//! links and Quit reach the real system, so their buttons are never pressed.

use super::{ECHO, Window, rule};
use crate::model::LastStatus;
use crate::storage::Store;
use crate::ui::state::{AppearanceMode, UpdateStatus, View};
use crate::update::Install;
use chrono::Utc;
use gpui_kit::{px, size};

/// The column is taller than the window, and a click only lands on what is in
/// view.
fn in_settings(seed: impl FnOnce(&Store)) -> Window {
    let mut window = Window::open_with(&[], seed);
    window.cx.simulate_resize(size(px(1180.), px(1900.)));
    window.click("rail-settings");
    assert_eq!(window.read(|this| this.view), View::Settings);
    window
}

fn setting(window: &Window, key: &str) -> Option<String> {
    window.store.setting_get(key).unwrap()
}

fn status(window: &mut Window) -> Option<(String, bool)> {
    window.read(|this| {
        this.settings_status
            .as_ref()
            .map(|status| (status.text.clone(), status.error))
    })
}

fn apply_retention(window: &mut Window, typed: &str) {
    window.update(|this, window, cx| {
        this.retention.update(cx, |state, cx| {
            state.set_value(typed.to_string(), window, cx)
        })
    });
    window.click("apply-retention");
}

fn clipboard(window: &mut Window) -> String {
    window
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

/// Two runs from 40 days ago and one from yesterday, kept at startup because
/// retention is off.
fn seed_old_runs(store: &Store) {
    let backup = rule("Back up notes", ECHO);
    store.upsert_rule(&backup).unwrap();
    store.setting_set("history_retention_days", "0").unwrap();
    for days_ago in [40, 40, 1] {
        let at = Utc::now() - chrono::Duration::days(days_ago);
        let run = store.begin_run(backup.id, at, "schedule").unwrap();
        store
            .finish_run(run, at, Some(0), LastStatus::Success, "Copied 3 files", "")
            .unwrap();
    }
}

fn recorded_runs(window: &Window) -> usize {
    window.store.list_recent_runs(10).unwrap().len()
}

#[test]
fn each_theme_segment_applies_and_is_remembered() {
    let mut window = in_settings(|_| {});
    for (segment, mode) in [
        ("appearance-1", AppearanceMode::Light),
        ("appearance-2", AppearanceMode::Dark),
        ("appearance-0", AppearanceMode::System),
    ] {
        window.click(segment);
        assert_eq!(window.read(|this| this.appearance), mode);
        assert_eq!(
            setting(&window, "appearance").as_deref(),
            Some(mode.as_str())
        );
        if let Some(dark) = mode.forced_dark() {
            assert_eq!(window.read(|this| this.dark), dark);
        }
        assert!(window.is_drawn("appearance-0"));
    }
}

#[test]
fn notifications_can_be_switched_off_and_on_for_every_rule() {
    let mut window = in_settings(|_| {});

    window.update(|this, _, cx| this.set_notifications(false, cx));
    assert!(!window.read(|this| this.notifications));
    assert_eq!(setting(&window, "notifications").as_deref(), Some("0"));
    assert_eq!(
        status(&mut window),
        Some(("Notifications are off for every rule.".into(), false))
    );
    assert_eq!(window.notice(), "Notifications are off for every rule");

    window.update(|this, _, cx| this.set_notifications(true, cx));
    assert!(window.read(|this| this.notifications));
    assert_eq!(setting(&window, "notifications").as_deref(), Some("1"));
    assert_eq!(
        status(&mut window),
        Some(("Notifications are on.".into(), false))
    );
}

#[test]
fn the_test_notification_is_shown_even_with_notifications_off() {
    let mut window = in_settings(|_| {});
    window.update(|this, _, cx| this.set_notifications(false, cx));
    window.click("test-notification");
    assert_eq!(window.notifications(), ["Cronch test notification"]);
    let (text, error) = status(&mut window).unwrap();
    assert!(text.starts_with("Test notification sent."));
    assert!(!error);
}

#[test]
fn a_shorter_retention_is_stored_and_prunes_older_runs() {
    let mut window = in_settings(seed_old_runs);
    assert_eq!(recorded_runs(&window), 3);
    apply_retention(&mut window, "30");
    assert_eq!(
        setting(&window, "history_retention_days").as_deref(),
        Some("30")
    );
    assert_eq!(recorded_runs(&window), 1);
    assert_eq!(window.read(|this| this.history.len()), 1);
    assert_eq!(
        status(&mut window),
        Some(("Keeping 30 days. Removed 2 older runs.".into(), false))
    );
    assert_eq!(window.notice(), "History retention saved");
}

#[test]
fn a_retention_of_zero_keeps_every_run() {
    let mut window = in_settings(seed_old_runs);
    apply_retention(&mut window, "0");
    assert_eq!(
        setting(&window, "history_retention_days").as_deref(),
        Some("0")
    );
    assert_eq!(recorded_runs(&window), 3);
    assert_eq!(
        status(&mut window),
        Some(("Keeping all run history.".into(), false))
    );
}

#[test]
fn a_negative_or_non_numeric_retention_is_refused() {
    let mut window = in_settings(seed_old_runs);
    for (typed, reason) in [
        ("-5", "can't be negative"),
        ("a month", "must be a whole number"),
        ("", "must not be empty"),
    ] {
        apply_retention(&mut window, typed);
        let (text, error) = status(&mut window).unwrap();
        assert!(error && text.contains(reason), "{typed:?}: {text}");
    }
    assert_eq!(
        setting(&window, "history_retention_days").as_deref(),
        Some("0")
    );
    assert_eq!(recorded_runs(&window), 3);
}

#[test]
fn the_data_folder_path_can_be_copied() {
    let mut window = in_settings(|_| {});
    window.click("copy-data-dir");
    assert_eq!(clipboard(&mut window), window.data.display().to_string());
    assert_eq!(window.notice(), "Data folder copied");
}

#[test]
fn the_daily_update_check_is_remembered() {
    let mut window = in_settings(|_| {});

    window.update(|this, _, cx| this.set_update_auto(true, cx));
    assert!(window.read(|this| this.update_auto));
    assert_eq!(setting(&window, "update_check").as_deref(), Some("1"));
    assert_eq!(
        status(&mut window),
        Some(("Cronch checks for updates once a day.".into(), false))
    );

    window.update(|this, _, cx| this.set_update_auto(false, cx));
    assert!(!window.read(|this| this.update_auto));
    assert_eq!(setting(&window, "update_check").as_deref(), Some("0"));
    assert_eq!(
        status(&mut window),
        Some(("Cronch doesn't check for updates by itself.".into(), false))
    );
}

// An available version can only come from the update feed, so its buttons are
// out of reach here.
#[test]
fn every_update_state_without_a_download_offers_check_now() {
    let mut window = in_settings(|_| {});
    for install in [Install::Installer, Install::Elsewhere] {
        for state in [
            UpdateStatus::Idle,
            UpdateStatus::Checking,
            UpdateStatus::UpToDate,
            UpdateStatus::Downloading("9.9.0".into()),
            UpdateStatus::Failed("Couldn't check for updates: offline.".into()),
        ] {
            window.update(|this, _, cx| {
                this.install = install;
                this.update_status = state.clone();
                cx.notify();
            });
            assert!(window.is_drawn("update-check-now"), "{install:?} {state:?}");
            for absent in ["update-notes", "update-install", "update-download"] {
                assert!(!window.is_drawn(absent), "{install:?} {state:?} {absent}");
            }
        }
    }
}

#[test]
fn what_the_daily_check_found_is_shown_on_opening_settings() {
    let mut window = in_settings(|store| {
        store.setting_set("update_available", "9.9.0").unwrap();
    });
    assert_eq!(
        window.read(|this| this.update_found.clone()).as_deref(),
        Some("9.9.0")
    );

    // The check stores an empty value once this copy is up to date.
    window.store.setting_set("update_available", "").unwrap();
    window.click("rail-rules");
    window.click("rail-settings");
    assert_eq!(window.read(|this| this.update_found.clone()), None);
}

#[test]
fn a_new_version_notification_opens_settings_unless_a_rule_is_being_edited() {
    let mut window = Window::open(&[rule("Back up notes", ECHO)]);
    window.keys("ctrl-n");
    window.update(|this, window, cx| this.show_settings(window, cx));
    assert_eq!(window.read(|this| this.view), View::Rules);
    assert!(window.read(|this| this.draft.is_some()));

    window.keys("escape");
    window.update(|this, window, cx| this.show_settings(window, cx));
    assert_eq!(window.read(|this| this.view), View::Settings);
}

#[test]
fn the_about_section_offers_the_guide_the_licenses_and_the_author() {
    let mut window = in_settings(|_| {});
    for link in ["open-docs", "open-notices", "open-burakov"] {
        window.click(link);
    }
    for page in [
        "https://docs.burakov.net/cronch".to_string(),
        crate::ui::settings::notices_url(),
        "https://burakov.net".to_string(),
    ] {
        assert!(crate::ui::platform::was_opened(&page), "{page}");
    }
}
