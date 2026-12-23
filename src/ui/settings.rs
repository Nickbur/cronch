//! The Settings view: appearance, startup, notifications, updates, history
//! retention, rules I/O, about.

use super::Workbench;
use super::format::{counted, parse_count, tray_area};
use super::platform;
use super::state::{AppearanceMode, Notice, StatusLine, UpdateStatus, update_line};
use super::theme::{self, RADIUS_CONTROL};
use super::widgets::{button, button_when, divider, section_title, segment, setting_row, switch};
use crate::autostart;
use crate::model::{LastStatus, Rule};
use crate::notify;
use crate::scheduler::EngineHandle;
use crate::storage::Store;
use crate::update::{self, Install};
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Theme};
use gpui_kit::*;
use std::path::Path;

/// Cronch's user guide.
const DOCS_URL: &str = "https://docs.burakov.net/cronch";

/// The third-party notices of this exact version: the file ships with every
/// package too, but a link works for the portable and development builds alike.
pub(crate) fn notices_url() -> String {
    format!(
        "{}/blob/v{}/THIRD-PARTY-NOTICES",
        env!("CARGO_PKG_REPOSITORY"),
        env!("CARGO_PKG_VERSION")
    )
}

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
        self.update_found = self
            .store
            .setting_get(update::AVAILABLE_SETTING)
            .ok()
            .flatten()
            .filter(|version| !version.is_empty());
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
                            .child(format!(
                                "Cronch keeps running in the {}; closing this window only hides it.",
                                tray_area()
                            )),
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
                format!(
                    "Start Cronch hidden in the {} when you sign in, so schedules keep running.",
                    tray_area()
                ),
                switch("autostart")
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
                switch("notifications")
                    .checked(self.notifications)
                    .small()
                    .on_change(cx.listener(|this, on, _, cx| this.set_notifications(*on, cx))),
                theme,
            ))
            .child(setting_row(
                "Test",
                "Shows a notification now, so you can see whether your system lets Cronch's notifications through.",
                button("test-notification")
                    .label("Send a test notification")
                    .icon(IconName::Bell)
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.send_test_notification(cx))),
                theme,
            ))
            .child(divider(theme))
            .child(section_title("Updates", theme))
            .child(setting_row(
                "Check for updates automatically",
                "Once a day, Cronch asks GitHub whether a newer version is out. With this off, Cronch never goes online by itself.",
                switch("update-check")
                    .checked(self.update_auto)
                    .small()
                    .on_change(cx.listener(|this, on, _, cx| this.set_update_auto(*on, cx))),
                theme,
            ))
            .child(setting_row(
                format!("Cronch {}", env!("CARGO_PKG_VERSION")),
                update_line(&self.update_status, self.update_found.as_deref()),
                self.update_controls(cx),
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
                        button("apply-retention")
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
                        button("export-rules")
                            .label("Export")
                            .icon(IconName::ArrowUpFromLine)
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.export_rules(window, cx)
                            })),
                    )
                    .child(
                        button("import-rules")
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
                        button("open-docs")
                            .label("User guide")
                            .icon(IconName::BookOpen)
                            .small()
                            .on_click(|_, _, _| platform::open_url(DOCS_URL)),
                    )
                    .child(
                        button("open-notices")
                            .label("Open-source licenses")
                            .small()
                            .ghost()
                            .on_click(|_, _, _| platform::open_url(&notices_url())),
                    )
                    .child(
                        button("quit-app")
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
                                button("copy-data-dir")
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
                        button("open-burakov")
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
        theme::set_chrome(cx, mode);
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

    pub(crate) fn set_notifications(&mut self, on: bool, cx: &mut Context<Self>) {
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

    /// A click on the new-version notification: Settings, unless the editor
    /// is open, where moving away would throw the user's changes out.
    pub(crate) fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_none() {
            self.open_settings(window, cx);
        }
    }

    /// The buttons next to the version: Check now, or what to do with a
    /// version that is out.
    fn update_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading(_)
        );
        let mut row = div().h_flex().gap_2();
        if let UpdateStatus::Available(available) = &self.update_status {
            let page = update::release_page(&available.version);
            row = row.child(
                button("update-notes")
                    .label("What's new")
                    .small()
                    .ghost()
                    .on_click(move |_, _, _| platform::open_url(&page)),
            );
            row =
                row.child(if self.install == Install::Installer {
                    let available = available.as_ref().clone();
                    button("update-install")
                        .label("Install and restart")
                        .icon(IconName::ArrowDownToLine)
                        .small()
                        .primary()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.install_update(available.clone(), cx)
                        }))
                } else {
                    // A portable copy or a package manager's folder updates the
                    // way it was installed; the release page has every download.
                    let page = update::release_page(&available.version);
                    button("update-download")
                        .label("Download")
                        .icon(IconName::ArrowDownToLine)
                        .small()
                        .on_click(move |_, _, _| platform::open_url(&page))
                });
        } else {
            row = row.child(
                button_when(!busy, "update-check-now")
                    .label("Check now")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.check_for_update(cx))),
            );
        }
        row.into_any_element()
    }

    pub(crate) fn set_update_auto(&mut self, on: bool, cx: &mut Context<Self>) {
        let status = match self
            .store
            .setting_set(update::AUTO_CHECK_SETTING, if on { "1" } else { "0" })
        {
            Ok(()) => {
                self.update_auto = on;
                StatusLine::info(if on {
                    "Cronch checks for updates once a day."
                } else {
                    "Cronch doesn't check for updates by itself."
                })
            }
            Err(e) => {
                log::warn!("cannot save the update check setting: {e}");
                StatusLine::error(format!("Couldn't save the setting: {e}"))
            }
        };
        self.settings_status = Some(status);
        cx.notify();
    }

    /// Check now: ask the release feed off the UI thread.
    fn check_for_update(&mut self, cx: &mut Context<Self>) {
        self.update_status = UpdateStatus::Checking;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async { update::check(&update::Feed::official(), env!("CARGO_PKG_VERSION")) });
        cx.spawn(
            async move |this: WeakEntity<Workbench>, cx: &mut AsyncApp| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.update_status = match result {
                        Ok(Some(available)) => {
                            this.update_found = Some(available.version.clone());
                            UpdateStatus::Available(Box::new(available))
                        }
                        Ok(None) => {
                            this.update_found = None;
                            UpdateStatus::UpToDate
                        }
                        Err(e) => {
                            log::warn!("update check failed: {e}");
                            UpdateStatus::Failed(format!(
                                "Couldn't check for updates: {e}. Try again later."
                            ))
                        }
                    };
                    cx.notify();
                });
            },
        )
        .detach();
    }

    /// Download and verify the update, start its installer, then quit the
    /// normal way so running jobs stop cleanly before the files are replaced.
    fn install_update(&mut self, available: update::Available, cx: &mut Context<Self>) {
        self.update_status = UpdateStatus::Downloading(available.version.clone());
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let bytes = update::download(&available)?;
            update::start_install(&available, bytes)
        });
        cx.spawn(
            async move |this: WeakEntity<Workbench>, cx: &mut AsyncApp| match task.await {
                Ok(()) => {
                    log::info!("update installer started; quitting");
                    cx.update(|cx| cx.quit());
                }
                Err(e) => {
                    log::warn!("update install failed: {e}");
                    let _ = this.update(cx, |this, cx| {
                        this.update_status = UpdateStatus::Failed(format!(
                            "Couldn't install the update: {e}. Try again later."
                        ));
                        cx.notify();
                    });
                }
            },
        )
        .detach();
    }

    fn send_test_notification(&mut self, cx: &mut Context<Self>) {
        self.notifier.show(&test_message(), notify::Opens::Window);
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
    use super::{StatusLine, import_rules_file, write_rules_file};
    use crate::envres::BaseEnv;
    use crate::model::{LastStatus, Rule, Schedule, ShellKind};
    use crate::notify::Notifier;
    use crate::scheduler::EngineHandle;
    use crate::shell::ShellCatalog;
    use crate::storage::Store;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[test]
    fn docs_url_is_the_project_guide() {
        assert_eq!(super::DOCS_URL, "https://docs.burakov.net/cronch");
    }

    #[test]
    fn notices_url_points_at_this_versions_file() {
        assert_eq!(
            super::notices_url(),
            format!(
                "https://github.com/Nickbur/cronch/blob/v{}/THIRD-PARTY-NOTICES",
                env!("CARGO_PKG_VERSION")
            )
        );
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

    fn backup_rule() -> Rule {
        Rule::new(
            "Back up notes".into(),
            "echo saved".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 3600 },
        )
    }

    fn scratch_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("cronch-{}-{name}", std::process::id()))
    }

    /// A scheduler for imports to reload, and the task it runs on.
    fn start(store: &Store) -> (EngineHandle, tokio::task::JoinHandle<()>) {
        let env = BaseEnv::resolve();
        let (notifier, _) = Notifier::recording();
        let (engine, run) = crate::scheduler::create(
            store.clone(),
            Arc::new(ShellCatalog::detect(&env)),
            Arc::new(env),
            notifier,
        );
        (engine, tokio::spawn(run))
    }

    async fn stop(engine: EngineHandle, task: tokio::task::JoinHandle<()>) {
        engine.shutdown();
        task.await.unwrap();
    }

    #[tokio::test]
    async fn exported_rules_come_back_as_copies_that_never_ran() {
        let store = Store::open_in_memory().unwrap();
        let mut original = backup_rule();
        original.last_status = LastStatus::Failed;
        original.last_exit_code = Some(3);
        store.upsert_rule(&original).unwrap();
        let path = scratch_file("round-trip.json");
        assert_eq!(
            write_rules_file(&store, &path),
            StatusLine::info("Exported 1 rule.")
        );

        let (engine, task) = start(&store);
        assert_eq!(
            import_rules_file(&store, &engine, &path),
            StatusLine::info("Imported 1 rule (1 added as a copy).")
        );
        stop(engine, task).await;
        std::fs::remove_file(&path).unwrap();

        let rules = store.list_rules().unwrap();
        assert_eq!(rules.len(), 2);
        let copy = rules.iter().find(|rule| rule.id != original.id).unwrap();
        assert_eq!(copy.name, "Back up notes (copy)");
        assert_eq!(copy.command, original.command);
        assert_eq!(copy.last_status, LastStatus::Never);
        assert_eq!(copy.last_exit_code, None);
    }

    #[tokio::test]
    async fn an_invalid_rule_in_a_file_is_skipped_and_the_rest_keep_their_ids() {
        let store = Store::open_in_memory().unwrap();
        let good = backup_rule();
        let mut nameless = backup_rule();
        nameless.name.clear();
        let path = scratch_file("one-invalid.json");
        std::fs::write(&path, serde_json::to_vec(&[&good, &nameless]).unwrap()).unwrap();

        let (engine, task) = start(&store);
        assert_eq!(
            import_rules_file(&store, &engine, &path),
            StatusLine::info("Imported 1 rule (1 skipped).")
        );
        stop(engine, task).await;
        std::fs::remove_file(&path).unwrap();

        let rules = store.list_rules().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].id, good.id);
        assert_eq!(rules[0].name, "Back up notes");
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_as_rules_imports_nothing() {
        let store = Store::open_in_memory().unwrap();
        let (engine, task) = start(&store);

        let missing = import_rules_file(&store, &engine, &scratch_file("missing.json"));
        assert!(missing.error);
        assert!(missing.text.starts_with("Couldn't read the file: "));

        let path = scratch_file("notes.json");
        std::fs::write(&path, "Buy stamps on Friday").unwrap();
        let not_rules = import_rules_file(&store, &engine, &path);
        std::fs::remove_file(&path).unwrap();
        assert!(not_rules.error);
        assert!(
            not_rules
                .text
                .starts_with("Couldn't import: this is not a rules file")
        );

        stop(engine, task).await;
        assert!(store.list_rules().unwrap().is_empty());
    }

    #[test]
    fn an_export_into_a_missing_folder_says_what_to_do() {
        let store = Store::open_in_memory().unwrap();
        let path = scratch_file("no-such-folder").join("rules.json");
        let status = write_rules_file(&store, &path);
        assert!(status.error);
        assert!(status.text.ends_with("Pick another folder and try again."));
    }
}
