//! The Settings view: appearance, startup, notifications, history retention,
//! rules I/O, about.

use super::Workbench;
use super::format::{counted, parse_count};
use super::platform;
use super::state::{AppearanceMode, Notice, StatusLine};
use super::theme::{self, RADIUS_CONTROL};
use super::widgets::{divider, section_title, segment, setting_row};
use crate::autostart;
use crate::model::{LastStatus, Rule};
use crate::notify;
use crate::scheduler::EngineHandle;
use crate::storage::Store;
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable, Theme};
use gpui_kit::*;
use std::path::Path;

/// Cronch's user guide.
const DOCS_URL: &str = "https://docs.burakov.net/cronch";

impl Workbench {
    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = super::state::View::Settings;
        self.autostart = autostart::is_enabled();
        let days = self
            .store
            .setting_get("history_retention_days")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(30);
        self.retention.update(cx, |state, cx| {
            state.set_value(days.to_string(), window, cx)
        });
        self.settings_status = None;
        cx.notify();
    }

    pub(crate) fn settings_view(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let mono = theme.mono_font_family.clone();
        let data_dir = self.data_dir.display().to_string();

        let mut body = div()
            .px_6()
            .pt_5()
            .pb_8()
            .w_full()
            .max_w(px(760.))
            .v_flex()
            .child(
                div()
                    .pb_4()
                    .v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(
                                "Cronch keeps running in the tray; closing this window only hides it.",
                            ),
                    ),
            );

        if let Some(status) = &self.settings_status {
            body = body.child(
                div()
                    .mb_2()
                    .p_3()
                    .rounded(RADIUS_CONTROL)
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(if status.error {
                        theme.danger
                    } else {
                        theme.border
                    })
                    .text_size(px(12.))
                    .text_color(if status.error {
                        theme.danger
                    } else {
                        theme.foreground
                    })
                    .child(status.text.clone()),
            );
        }

        body = body
            .child(section_title("Appearance", theme))
            .child(setting_row(
                "Theme",
                "System follows your operating system setting.",
                div()
                    .h_flex()
                    .gap_2()
                    .children(AppearanceMode::ALL.iter().enumerate().map(|(ix, mode)| {
                        let mode = *mode;
                        segment(
                            ("appearance", ix),
                            mode.label(),
                            self.appearance == mode,
                            cx.listener(move |this, _, _, cx| this.set_appearance(mode, cx)),
                            theme,
                        )
                    })),
                theme,
            ))
            .child(divider(theme))
            .child(section_title("Startup", theme))
            .child(setting_row(
                "Launch at login",
                "Start Cronch hidden in the tray when you sign in, so schedules keep running.",
                Switch::new("autostart")
                    .checked(self.autostart)
                    .small()
                    .on_change(cx.listener(|this, on, _, cx| this.set_autostart(*on, cx))),
                theme,
            ))
            .child(divider(theme))
            .child(section_title("Notifications", theme))
            .child(setting_row(
                "Show notifications",
                "Each rule picks when it notifies you, under Advanced in the editor. Off silences every rule.",
                Switch::new("notifications")
                    .checked(self.notifications)
                    .small()
                    .on_change(cx.listener(|this, on, _, cx| this.set_notifications(*on, cx))),
                theme,
            ))
            .child(setting_row(
                "Test",
                "Shows a notification now, so you can see whether your system lets Cronch's notifications through.",
                Button::new("test-notification")
                    .label("Send a test notification")
                    .icon(IconName::Bell)
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.send_test_notification(cx))),
                theme,
            ))
            .child(divider(theme))
            .child(section_title("History", theme))
            .child(setting_row(
                "Keep run history",
                "Runs older than this are deleted. 0 keeps every run.",
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(72.))
                            .child(Input::new(&self.retention).small()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child("days"),
                    )
                    .child(
                        Button::new("apply-retention")
                            .label("Apply")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.apply_retention(cx))),
                    ),
                theme,
            ))
            .child(divider(theme))
            .child(section_title("Rules", theme))
            .child(setting_row(
                "Export and import",
                "A JSON file with every rule. Importing never overwrites a rule: one that already exists is added as a copy.",
                div()
                    .h_flex()
                    .gap_2()
                    .child(
                        Button::new("export-rules")
                            .label("Export")
                            .icon(IconName::ArrowUpFromLine)
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.export_rules(window, cx)
                            })),
                    )
                    .child(
                        Button::new("import-rules")
                            .label("Import")
                            .icon(IconName::ArrowDownToLine)
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_rules(window, cx)
                            })),
                    ),
                theme,
            ))
            .child(divider(theme))
            .child(section_title("About", theme))
            .child(
                div()
                    .py_3()
                    .h_flex()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .flex_1()
                            .v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("Cronch {}", env!("CARGO_PKG_VERSION"))),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child("Runs scheduled commands in the background and keeps their history."),
                            ),
                    )
                    .child(
                        Button::new("open-docs")
                            .label("User guide")
                            .icon(IconName::BookOpen)
                            .small()
                            .on_click(|_, _, _| platform::open_url(DOCS_URL)),
                    )
                    .child(
                        Button::new("quit-app")
                            .label("Quit Cronch")
                            .small()
                            .ghost()
                            .on_click(|_, _, cx| cx.quit()),
                    ),
            )
            .child(
                div()
                    .py_3()
                    .v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child("Data folder"),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .font_family(mono)
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(data_dir.clone()),
                            )
                            .child(
                                Button::new("copy-data-dir")
                                    .icon(IconName::Copy)
                                    .ghost()
                                    .small()
                                    .tooltip("Copy the data folder path")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.copy(data_dir.clone(), "Data folder", cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .pt_2()
                    .h_flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(11.))
                    .text_color(theme.muted_foreground)
                    .child("Made by burakov")
                    .child(
                        Button::new("open-burakov")
                            .label("burakov.net")
                            .link()
                            .small()
                            .on_click(|_, _, _| platform::open_url("https://burakov.net")),
                    ),
            );

        div()
            .h_full()
            .v_flex()
            .child(
                div()
                    .id("settings-form")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(div().w_full().h_flex().justify_center().child(body)),
            )
            .into_any_element()
    }

    fn set_appearance(&mut self, mode: AppearanceMode, cx: &mut Context<Self>) {
        self.appearance = mode;
        let _ = self.store.setting_set("appearance", mode.as_str());
        let dark = mode.is_dark(theme::is_dark(cx.window_appearance()));
        theme::apply(cx, dark);
        self.dark = dark;
        cx.notify();
    }

    fn set_autostart(&mut self, on: bool, cx: &mut Context<Self>) {
        let status = if on {
            match autostart::enable() {
                Ok(()) => StatusLine::info("Launch at login is on."),
                Err(e) => {
                    log::warn!("cannot enable autostart: {e}");
                    StatusLine::error(format!("Couldn't turn on launch at login: {e}"))
                }
            }
        } else {
            match autostart::disable() {
                Ok(()) => StatusLine::info("Launch at login is off."),
                Err(e) => {
                    log::warn!("cannot disable autostart: {e}");
                    StatusLine::error(format!("Couldn't turn off launch at login: {e}"))
                }
            }
        };
        // The OS login item is the single source of truth; no DB mirror.
        self.autostart = autostart::is_enabled();
        self.notice = Some(Notice::new(status.text.trim_end_matches('.')));
        self.settings_status = Some(status);
        cx.notify();
    }

    fn set_notifications(&mut self, on: bool, cx: &mut Context<Self>) {
        let status = match self
            .store
            .setting_set(notify::ENABLED_SETTING, if on { "1" } else { "0" })
        {
            Ok(()) => {
                self.notifications = on;
                StatusLine::info(if on {
                    "Notifications are on."
                } else {
                    "Notifications are off for every rule."
                })
            }
            Err(e) => {
                log::warn!("cannot save the notifications setting: {e}");
                StatusLine::error(format!("Couldn't save the setting: {e}"))
            }
        };
        self.notice = Some(Notice::new(status.text.trim_end_matches('.')));
        self.settings_status = Some(status);
        cx.notify();
    }

    fn send_test_notification(&mut self, cx: &mut Context<Self>) {
        self.notifier.show(&test_message(), None);
        self.settings_status = Some(StatusLine::info(
            "Test notification sent. If it didn't appear, check the notification settings of your system.",
        ));
        cx.notify();
    }

    fn apply_retention(&mut self, cx: &mut Context<Self>) {
        let raw = self.retention.read(cx).value().to_string();
        let days = match parse_count(&raw, "History retention") {
            Ok(days) if days >= 0 => days,
            Ok(_) => {
                self.settings_status = Some(StatusLine::error(
                    "History retention can't be negative. Enter 0 or more days.",
                ));
                cx.notify();
                return;
            }
            Err(e) => {
                self.settings_status = Some(StatusLine::error(format!("{e}.")));
                cx.notify();
                return;
            }
        };
        let _ = self
            .store
            .setting_set("history_retention_days", &days.to_string());
        let pruned = self.store.prune_history(days).unwrap_or(0);
        let kept = counted(days as usize, "day", "days");
        self.settings_status = Some(StatusLine::info(if days == 0 {
            "Keeping all run history.".to_string()
        } else if pruned > 0 {
            format!(
                "Keeping {kept}. Removed {}.",
                counted(pruned, "older run", "older runs")
            )
        } else {
            format!("Keeping {kept}.")
        }));
        self.load_history();
        self.notice = Some(Notice::new("History retention saved"));
        cx.notify();
    }

    fn export_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The file dialog runs off the GPUI thread (rfd's async API): a native
        // modal on this thread would pump messages and re-enter the window.
        let dialog = rfd::AsyncFileDialog::new()
            .set_file_name("cronch-rules.json")
            .add_filter("JSON", &["json"])
            .set_parent(&*window);
        let store = self.store.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let Some(file) = dialog.save_file().await else {
                return;
            };
            let status = write_rules_file(&store, file.path());
            this.update(cx, |this, cx| {
                this.notice = Some(Notice::new(status.text.clone()));
                this.settings_status = Some(status);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn import_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("JSON", &["json"])
            .set_parent(&*window);
        let store = self.store.clone();
        let engine = self.engine.clone();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let Some(file) = dialog.pick_file().await else {
                return;
            };
            let status = import_rules_file(&store, &engine, file.path());
            this.update(cx, |this, cx| {
                this.rules = this.store.list_rules().unwrap_or_default();
                this.rules_sig = super::state::rules_sig(&this.rules);
                if this
                    .selected
                    .is_none_or(|id| !this.rules.iter().any(|r| r.id == id))
                {
                    this.selected = this.rules.first().map(|r| r.id);
                    this.load_runs();
                }
                this.notice = Some(Notice::new(status.text.clone()));
                this.settings_status = Some(status);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Write every rule to `path`, returning the status line for the UI.
/// What Settings' test button shows: the shape of a rule's notification.
fn test_message() -> notify::Message {
    notify::Message {
        title: "Cronch test notification".into(),
        body: "A rule's notification looks like this: its name and how the run went.".into(),
    }
}

fn write_rules_file(store: &Store, path: &Path) -> StatusLine {
    let written = store
        .list_rules()
        .map_err(|e| e.to_string())
        .and_then(|rules| {
            let bytes = serde_json::to_vec_pretty(&rules).map_err(|e| e.to_string())?;
            std::fs::write(path, bytes).map_err(|e| e.to_string())?;
            Ok(rules.len())
        });
    match written {
        Ok(n) => StatusLine::info(format!("Exported {}.", counted(n, "rule", "rules"))),
        Err(e) => StatusLine::error(format!(
            "Couldn't export: {e}. Pick another folder and try again."
        )),
    }
}

/// Read rules from `path` into the store, returning the status line for the UI.
fn import_rules_file(store: &Store, engine: &EngineHandle, path: &Path) -> StatusLine {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return StatusLine::error(format!("Couldn't read the file: {e}.")),
    };
    let rules = match serde_json::from_slice::<Vec<Rule>>(&bytes) {
        Ok(rules) => rules,
        Err(e) => {
            return StatusLine::error(format!(
                "Couldn't import: this is not a rules file exported from Cronch ({e})."
            ));
        }
    };

    let mut imported = 0usize;
    let mut copies = 0usize;
    let mut skipped = 0usize;
    for mut rule in rules {
        if let Err(e) = rule.validate() {
            skipped += 1;
            log::warn!("import skipped invalid rule '{}': {e}", rule.name);
            continue;
        }
        // Imported rules start fresh: how they ran on another machine (or
        // before a backup) does not apply here.
        rule.last_run = None;
        rule.next_run = None;
        rule.last_exit_code = None;
        rule.last_status = LastStatus::Never;
        // Never overwrite an existing rule: one with the same id is added as a
        // copy. If the lookup fails, copying is the safe choice.
        let exists = store.get_rule(rule.id).map(|o| o.is_some()).unwrap_or(true);
        if exists {
            rule.id = uuid::Uuid::new_v4();
            rule.name = format!("{} (copy)", rule.name);
        }
        if store.upsert_rule(&rule).is_ok() {
            imported += 1;
            if exists {
                copies += 1;
            }
        } else {
            skipped += 1;
        }
    }
    engine.reload_all();
    StatusLine::info(import_summary(imported, copies, skipped))
}

/// "Imported 3 rules (1 added as a copy, 2 skipped)." Skipped rules failed
/// validation or could not be stored; the log names each one.
fn import_summary(imported: usize, copies: usize, skipped: usize) -> String {
    let mut notes = Vec::new();
    if copies > 0 {
        notes.push(format!(
            "{copies} added as {}",
            if copies == 1 { "a copy" } else { "copies" }
        ));
    }
    if skipped > 0 {
        notes.push(format!("{skipped} skipped"));
    }
    let rules = counted(imported, "rule", "rules");
    if notes.is_empty() {
        format!("Imported {rules}.")
    } else {
        format!("Imported {rules} ({}).", notes.join(", "))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn docs_url_is_the_project_guide() {
        assert_eq!(super::DOCS_URL, "https://docs.burakov.net/cronch");
    }

    #[test]
    fn import_summary_counts_copies_and_skips() {
        use super::import_summary;
        assert_eq!(import_summary(1, 0, 0), "Imported 1 rule.");
        assert_eq!(import_summary(3, 0, 0), "Imported 3 rules.");
        assert_eq!(
            import_summary(3, 1, 2),
            "Imported 3 rules (1 added as a copy, 2 skipped)."
        );
        assert_eq!(
            import_summary(2, 2, 0),
            "Imported 2 rules (2 added as copies)."
        );
        assert_eq!(import_summary(0, 0, 1), "Imported 0 rules (1 skipped).");
    }
}
