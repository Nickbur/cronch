//! The Settings view: appearance, startup, history retention, rules I/O, about.

use super::Workbench;
use super::format::parse_count;
use super::platform;
use super::state::{AppearanceMode, Notice};
use super::theme;
use super::widgets::{divider, section_title, segment, setting_row};
use crate::autostart;
use crate::model::{LastStatus, Rule};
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
                    .rounded(px(6.))
                    .bg(theme.primary.opacity(0.08))
                    .border_1()
                    .border_color(theme.primary.opacity(0.25))
                    .text_size(px(11.))
                    .text_color(theme.primary)
                    .child(status.clone()),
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
            .child(section_title("History", theme))
            .child(setting_row(
                "Keep run history",
                "Days to keep. 0 keeps every run.",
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
                "A JSON file with every rule. Importing never overwrites: a duplicate id is added as a copy.",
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
        let (status, notice) = if on {
            match autostart::enable() {
                Ok(()) => (
                    "Launch at login is on.",
                    "Launch at login is on".to_string(),
                ),
                Err(e) => {
                    log::warn!("cannot enable autostart: {e}");
                    (
                        "Could not enable launch at login.",
                        "Could not enable launch at login".to_string(),
                    )
                }
            }
        } else {
            if let Err(e) = autostart::disable() {
                log::warn!("cannot disable autostart: {e}");
            }
            (
                "Launch at login is off.",
                "Launch at login is off".to_string(),
            )
        };
        // The OS login item is the single source of truth; no DB mirror.
        self.autostart = autostart::is_enabled();
        self.settings_status = Some(status.to_string());
        self.notice = Some(Notice::new(notice));
        cx.notify();
    }

    fn apply_retention(&mut self, cx: &mut Context<Self>) {
        let raw = self.retention.read(cx).value().to_string();
        let days = match parse_count(&raw, "History retention") {
            Ok(days) if days >= 0 => days,
            Ok(_) => {
                self.settings_status = Some("Retention cannot be negative.".into());
                cx.notify();
                return;
            }
            Err(e) => {
                self.settings_status = Some(e);
                cx.notify();
                return;
            }
        };
        let _ = self
            .store
            .setting_set("history_retention_days", &days.to_string());
        let pruned = self.store.prune_history(days).unwrap_or(0);
        self.settings_status = Some(if days == 0 {
            "Keeping all run history.".to_string()
        } else if pruned > 0 {
            format!("Keeping {days} days; removed {pruned} older runs.")
        } else {
            format!("Keeping {days} days.")
        });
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
            let message = write_rules_file(&store, file.path());
            this.update(cx, |this, cx| {
                this.settings_status = Some(message.clone());
                this.notice = Some(Notice::new(message));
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
            let message = import_rules_file(&store, &engine, file.path());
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
                this.settings_status = Some(message.clone());
                this.notice = Some(Notice::new(message));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Write every rule to `path`, returning the status line for the UI.
fn write_rules_file(store: &Store, path: &Path) -> String {
    match store.list_rules() {
        Ok(rules) => match serde_json::to_vec_pretty(&rules) {
            Ok(bytes) => match std::fs::write(path, bytes) {
                Ok(()) => format!("Exported {} rules.", rules.len()),
                Err(e) => format!("Export failed: {e}"),
            },
            Err(e) => format!("Export failed: {e}"),
        },
        Err(e) => format!("Export failed: {e}"),
    }
}

/// Read rules from `path` into the store, returning the status line for the UI.
fn import_rules_file(store: &Store, engine: &EngineHandle, path: &Path) -> String {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return format!("Import failed: {e}"),
    };
    let rules = match serde_json::from_slice::<Vec<Rule>>(&bytes) {
        Ok(rules) => rules,
        Err(e) => return format!("Import failed: {e}"),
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

    let mut notes = Vec::new();
    if copies > 0 {
        notes.push(format!("{copies} already existed, added as copies"));
    }
    if skipped > 0 {
        notes.push(format!("{skipped} invalid skipped"));
    }
    if notes.is_empty() {
        format!("Imported {imported} rules.")
    } else {
        format!("Imported {imported} rules ({}).", notes.join("; "))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn docs_url_is_the_project_guide() {
        assert_eq!(super::DOCS_URL, "https://docs.burakov.net/cronch");
    }
}
