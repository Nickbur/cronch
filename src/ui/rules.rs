//! The Rules view: a dense list on the left, the selected rule's inspector on
//! the right, and the same inspector turning into the editor when asked.

use super::Workbench;
use super::editor::{self, IntervalUnit, ScheduleMode, ShellChoice};
use super::format::{
    fmt_datetime, fmt_duration, fmt_short, fmt_stamp, fmt_until, run_status, shortcut, status_word,
    tray_area,
};
use super::platform;
use super::state::{
    InspectorTab, Notice, View, filter_rules, rule_status_word, run_now_notice, shell_missing,
};
use super::theme::{RADIUS_CONTROL, tabular_numbers};
use super::widgets::{
    button, code_input, divider, empty, field, field_hint, segment, setting_row, status_color,
    status_dot, status_label, switch, tab,
};
use crate::model::{NotifyPolicy, OverlapPolicy, Rule, ShellKind};
use chrono::Utc;
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::{Icon, Sizable, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use uuid::Uuid;

/// Every overlap policy, in the order the editor shows them.
const OVERLAP_POLICIES: [OverlapPolicy; 3] = [
    OverlapPolicy::Skip,
    OverlapPolicy::Queue,
    OverlapPolicy::Parallel,
];

/// How a per-rule timeout reads in the inspector.
pub(crate) fn fmt_timeout(secs: i64) -> String {
    if secs <= 0 {
        "No limit".into()
    } else if secs % 86_400 == 0 {
        let days = secs / 86_400;
        format!("{days} day{}", if days == 1 { "" } else { "s" })
    } else if secs % 3600 == 0 {
        format!("{} h", secs / 3600)
    } else if secs % 60 == 0 {
        format!("{} min", secs / 60)
    } else {
        format!("{secs} s")
    }
}

fn overlap_hint(policy: OverlapPolicy) -> &'static str {
    match policy {
        OverlapPolicy::Skip => "If the previous run is still going when the next is due, skip it.",
        OverlapPolicy::Queue => {
            "If the previous run is still going, run once more as soon as it finishes."
        }
        OverlapPolicy::Parallel => "Start every run, even when an earlier one is still going.",
    }
}

/// Every notify setting, in the order the editor shows them.
const NOTIFY_POLICIES: [NotifyPolicy; 3] = [
    NotifyPolicy::OnFailure,
    NotifyPolicy::EveryRun,
    NotifyPolicy::Off,
];

/// The recipes page of the user guide: commands to start a rule from.
const RECIPES_URL: &str = "https://docs.burakov.net/cronch/recipes";

fn notify_label(policy: NotifyPolicy) -> &'static str {
    match policy {
        NotifyPolicy::OnFailure => "On failure",
        NotifyPolicy::EveryRun => "Every run",
        NotifyPolicy::Off => "Off",
    }
}

fn notify_hint(policy: NotifyPolicy) -> String {
    match policy {
        NotifyPolicy::OnFailure => {
            "When a run fails or times out, and when the rule works again. Failures in a row notify once."
                .into()
        }
        NotifyPolicy::EveryRun => "After every run, with how it went.".into(),
        NotifyPolicy::Off => format!(
            "Never. A failing rule still marks the {} icon.",
            tray_area()
        ),
    }
}

fn schedule_mode_id(mode: ScheduleMode) -> (&'static str, usize) {
    let ix = match mode {
        ScheduleMode::Interval => 0,
        ScheduleMode::Cron => 1,
        ScheduleMode::Once => 2,
    };
    ("schedule-mode", ix)
}

impl Workbench {
    pub(crate) fn selected_rule(&self) -> Option<&Rule> {
        let id = self.selected?;
        self.rules.iter().find(|r| r.id == id)
    }

    /// The shell a rule runs in, by the name the editor shows for it.
    fn shell_label(&self, shell: &ShellKind) -> String {
        match shell {
            ShellKind::Detected { key } => self
                .catalog
                .get(key)
                .map(|info| info.label.clone())
                .unwrap_or_else(|| format!("{key} (not found on this machine)")),
            ShellKind::Custom { .. } => "Custom shell".into(),
            ShellKind::Direct => "Direct (no shell)".into(),
        }
    }

    pub(crate) fn rules_view(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        div()
            .h_full()
            .h_flex()
            .child(self.rules_column(cx, theme))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .child(self.inspector(cx, theme)),
            )
            .into_any_element()
    }

    fn rules_column(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let query = self.search.read(cx).value().to_string();
        let filtered = filter_rules(&self.rules, &query);
        let count = self.rules.len();

        let mut col = div()
            .w(px(340.))
            .h_full()
            .v_flex()
            .bg(theme.secondary)
            .border_r_1()
            .border_color(theme.border);

        col = col.child(
            div()
                .h(px(52.))
                .px_4()
                .h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .h_flex()
                        .items_baseline()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Rules"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted_foreground)
                                .child(count.to_string()),
                        ),
                )
                .child(
                    button("add-rule")
                        .label("New")
                        .icon(IconName::Plus)
                        .ghost()
                        .compact()
                        .tooltip(format!("New rule ({})", shortcut("N")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_new_rule(window, cx);
                        })),
                ),
        );

        col = col.child(
            div().px_4().pb_3().child(
                Input::new(&self.search)
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(px(13.))
                            .text_color(theme.muted_foreground),
                    )
                    .cleanable(true),
            ),
        );

        if self.first_run {
            col = col.child(
                div()
                    .px_4()
                    .py_3()
                    .v_flex()
                    .gap_1()
                    .bg(theme.background)
                    .border_y_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Cronch now starts at login"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(
                                "Rules run only while Cronch is running. Turn this off in Settings.",
                            ),
                    )
                    .child(
                        div()
                            .pt_1()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                button("first-run-settings")
                                    .label("Settings")
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_view(View::Settings, window, cx);
                                    })),
                            )
                            .child(
                                button("first-run-dismiss")
                                    .label("Dismiss")
                                    .small()
                                    .ghost()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = this.store.setting_set("first_run_seen", "1");
                                        this.first_run = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }

        if let Some(at) = self.crash {
            let message = crate::notify::crash_message(&fmt_datetime(at));
            col = col.child(
                div()
                    .px_4()
                    .py_3()
                    .v_flex()
                    .gap_1()
                    .bg(theme.background)
                    .border_y_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.danger)
                            .child(message.title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(message.body),
                    )
                    .child(
                        div().pt_1().h_flex().items_center().gap_2().child(
                            button("crash-dismiss")
                                .label("Dismiss")
                                .small()
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.crash = None;
                                    cx.notify();
                                })),
                        ),
                    ),
            );
        }

        let mut list = div()
            .id("rules-list")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .v_flex();

        if filtered.is_empty() {
            list = list.child(if self.rules.is_empty() {
                div()
                    .p_6()
                    .v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("No rules yet"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child("Create a rule to run a command on a schedule."),
                    )
                    .child(
                        div().pt_2().h_flex().child(
                            button("empty-add")
                                .label("New rule")
                                .icon(IconName::Plus)
                                .primary()
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.start_new_rule(window, cx);
                                })),
                        ),
                    )
                    .into_any_element()
            } else {
                div()
                    .p_6()
                    .v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Nothing matches"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(format!("No rule matches \"{query}\".")),
                    )
                    .child(
                        div().pt_2().h_flex().child(
                            button("clear-search")
                                .label("Clear search")
                                .small()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search
                                        .update(cx, |state, cx| state.set_value("", window, cx));
                                    cx.notify();
                                })),
                        ),
                    )
                    .into_any_element()
            });
        } else {
            list = list.children(
                filtered
                    .iter()
                    .enumerate()
                    .map(|(ix, rule)| self.rule_row(ix, rule, cx, theme)),
            );
        }

        col.child(list).into_any_element()
    }

    fn rule_row(
        &self,
        ix: usize,
        rule: &Rule,
        cx: &mut Context<Self>,
        theme: &Theme,
    ) -> AnyElement {
        let selected = self.selected == Some(rule.id);
        let color = if rule.enabled {
            status_color(theme, rule.last_status)
        } else {
            theme.muted_foreground.opacity(0.5)
        };
        let word_color = if rule.enabled {
            status_color(theme, rule.last_status)
        } else {
            theme.muted_foreground
        };
        let next = if rule.enabled {
            fmt_until(rule.next_run, Utc::now())
        } else {
            String::new()
        };
        let id = rule.id;
        let border = theme.border.opacity(0.7);
        let hover = theme.list_hover;
        div()
            .debug_selector(move || format!("rule-row-{ix}"))
            .id(("rule-row", ix))
            .w_full()
            .h(px(58.))
            .px_3()
            .h_flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(border)
            .cursor_pointer()
            .when(selected, |el| el.bg(theme.list_active))
            .when(!selected, |el| el.hover(move |el| el.bg(hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_rule(id, cx)))
            .child(status_dot(color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(rule.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(rule.schedule.describe()),
                    ),
            )
            .child(
                div()
                    .v_flex()
                    .items_end()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(word_color)
                            .child(rule_status_word(rule)),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .font_features(tabular_numbers())
                            .child(next),
                    ),
            )
            .into_any_element()
    }

    fn inspector(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        if self.draft.is_some() {
            return self.editor_view(cx, theme);
        }
        let Some(rule) = self.selected_rule() else {
            let (title, body) = if self.rules.is_empty() {
                (
                    "No rules yet",
                    format!(
                        "Create a rule to run a command on a schedule. It keeps running in the {}.",
                        tray_area()
                    ),
                )
            } else {
                (
                    "Nothing selected",
                    "Pick a rule on the left to inspect it, or create a new one.".to_string(),
                )
            };
            return empty(
                IconName::SquareTerminal,
                title,
                body,
                Some(
                    button("no-selection-add")
                        .label("New rule")
                        .icon(IconName::Plus)
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_new_rule(window, cx);
                        }))
                        .into_any_element(),
                ),
                theme,
            )
            .into_any_element();
        };

        let missing = shell_missing(rule, &self.catalog);
        let enabled = rule.enabled;

        let mut col = div().h_full().v_flex();

        col = col.child(
            div()
                .px_5()
                .pt_4()
                .pb_3()
                .h_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(rule.name.clone()),
                        )
                        .child(
                            div()
                                .h_flex()
                                .gap_3()
                                .text_size(px(11.))
                                .text_color(theme.muted_foreground)
                                .child(div().truncate().child(rule.schedule.describe()))
                                .child(div().flex_shrink_0().child(self.shell_label(&rule.shell))),
                        ),
                )
                .child(
                    button("run-now")
                        .label("Run now")
                        .icon(IconName::Play)
                        .primary()
                        .compact()
                        .tooltip(format!("Run once now ({})", shortcut("Enter")))
                        .on_click(cx.listener(|this, _, _, cx| this.run_now(cx))),
                )
                .child(
                    button("edit-rule")
                        .icon(IconName::Pencil)
                        .ghost()
                        .tooltip("Edit rule")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_edit(window, cx);
                        })),
                )
                .child(
                    button("delete-rule")
                        .icon(IconName::Trash)
                        .ghost()
                        .tooltip("Delete rule")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_delete(cx);
                        })),
                ),
        );

        if self.confirm_delete {
            col = col.child(self.delete_strip(rule, cx, theme));
        }

        col = col.child(
            div()
                .px_5()
                .h_flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(theme.border)
                .child(div().h_flex().items_center().children(
                    InspectorTab::ALL.iter().enumerate().map(|(ix, tab_kind)| {
                        let tab_kind = *tab_kind;
                        tab(
                            ("inspector-tab", ix),
                            tab_kind.label(),
                            self.tab == tab_kind,
                            cx.listener(move |this, _, _, cx| this.set_tab(tab_kind, cx)),
                            theme,
                        )
                    }),
                ))
                .child(
                    switch("rule-enabled")
                        .checked(enabled)
                        .label("Enabled")
                        .small()
                        .on_change(cx.listener(|this, on, _, cx| this.set_enabled(*on, cx))),
                ),
        );

        if self.tab == InspectorTab::Runs {
            return col.child(self.runs_tab(cx, theme)).into_any_element();
        }

        let body = match self.tab {
            InspectorTab::Advanced => self.advanced_tab(rule, missing, cx, theme),
            _ => self.setup_tab(rule, missing, cx, theme),
        };

        col.child(
            div()
                .id("inspector-body")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .child(div().px_5().py_4().child(body)),
        )
        .into_any_element()
    }

    fn setup_tab(
        &self,
        rule: &Rule,
        missing: bool,
        cx: &mut Context<Self>,
        theme: &Theme,
    ) -> AnyElement {
        let mono = theme.mono_font_family.clone();
        let command = rule.command.clone();
        let mut col = div().v_flex().gap_5();

        col = col.child(
            div()
                .v_flex()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .child(label("Command", theme))
                        .child(
                            button("copy-command")
                                .icon(IconName::Copy)
                                .ghost()
                                .small()
                                .tooltip("Copy command")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.copy(command.clone(), "Command", cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .p_3()
                        .rounded(RADIUS_CONTROL)
                        .bg(theme.muted)
                        .border_1()
                        .border_color(theme.border)
                        .font_family(mono)
                        .text_size(px(12.))
                        .child(rule.command.clone()),
                ),
        );

        if missing {
            col = col.child(warning_box(
                IconName::TriangleAlert,
                theme.warning,
                "Shell not found on this machine",
                "Runs will fail until this shell is installed or the rule uses another one.",
                theme,
            ));
        }

        col = col
            .child(divider(theme))
            .child(detail_row(
                "Schedule",
                label(rule.schedule.describe(), theme),
                theme,
            ))
            .child(detail_row(
                "Next run",
                label(
                    match (rule.enabled, rule.next_run) {
                        (false, _) => "Paused".to_string(),
                        (true, Some(at)) => {
                            format!("{} ({})", fmt_until(Some(at), Utc::now()), fmt_datetime(at))
                        }
                        (true, None) => fmt_until(None, Utc::now()),
                    },
                    theme,
                ),
                theme,
            ))
            .child(detail_row(
                "Last run",
                div()
                    .h_flex()
                    .items_center()
                    .gap_2()
                    .child(status_label(rule.last_status, theme))
                    .when_some(rule.last_run, |el, at| {
                        el.child(label(fmt_short(at), theme).font_features(tabular_numbers()))
                    })
                    .when_some(rule.last_exit_code, |el, code| {
                        el.child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted_foreground)
                                .child(format!("exit {code}")),
                        )
                    })
                    .into_any_element(),
                theme,
            ));

        col.into_any_element()
    }

    fn advanced_tab(
        &self,
        rule: &Rule,
        missing: bool,
        cx: &mut Context<Self>,
        theme: &Theme,
    ) -> AnyElement {
        let mono = theme.mono_font_family.clone();
        let mut col = div().v_flex().gap_1();

        col = col
            .child(detail_row(
                "Shell",
                match &rule.shell {
                    ShellKind::Custom { path, arg_template } => {
                        mono_value(format!("{path} {arg_template}"), false, theme)
                    }
                    shell => label(self.shell_label(shell), theme)
                        .when(missing, |el| el.text_color(theme.warning))
                        .into_any_element(),
                },
                theme,
            ))
            .child(detail_row(
                "Working directory",
                match &rule.working_dir {
                    Some(dir) => mono_value(dir.clone(), false, theme),
                    None => label("Home folder", theme).into_any_element(),
                },
                theme,
            ))
            .child(detail_row(
                "Timeout",
                label(fmt_timeout(rule.timeout_secs), theme),
                theme,
            ))
            .child(detail_row(
                "Catch up",
                label(
                    if rule.catch_up {
                        "On: a missed time is made up with one run"
                    } else {
                        "Off: missed times are skipped"
                    },
                    theme,
                ),
                theme,
            ))
            .child(detail_row(
                "Overlap",
                div()
                    .v_flex()
                    .gap_1()
                    .child(label(rule.overlap.as_str(), theme))
                    .child(hint(overlap_hint(rule.overlap), theme))
                    .into_any_element(),
                theme,
            ))
            .child(detail_row(
                "Notifications",
                div()
                    .v_flex()
                    .gap_1()
                    .child(label(notify_label(rule.notify), theme))
                    .child(hint(self.notify_hint_text(rule.notify), theme))
                    .into_any_element(),
                theme,
            ));

        col = col.child(detail_row(
            "Environment",
            if rule.env.is_empty() {
                label("None", theme).into_any_element()
            } else {
                div()
                    .p_3()
                    .rounded(RADIUS_CONTROL)
                    .bg(theme.muted)
                    .border_1()
                    .border_color(theme.border)
                    .v_flex()
                    .font_family(mono)
                    .text_size(px(12.))
                    .children(
                        rule.env
                            .iter()
                            .map(|e| div().child(format!("{}={}", e.key, e.value))),
                    )
                    .into_any_element()
            },
            theme,
        ));

        col.child(
            div()
                .pt_4()
                .h_flex()
                .child(
                    button("edit-rule-bottom")
                        .label("Edit rule")
                        .icon(IconName::Pencil)
                        .on_click(cx.listener(|this, _, window, cx| this.start_edit(window, cx))),
                )
                .into_any_element(),
        )
        .into_any_element()
    }

    fn delete_strip(&self, rule: &Rule, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        div()
            .px_5()
            .py_3()
            .h_flex()
            .items_center()
            .gap_3()
            .bg(theme.danger.opacity(0.08))
            .border_b_1()
            .border_color(theme.danger.opacity(0.3))
            .child(
                Icon::new(IconName::CircleAlert)
                    .size(px(15.))
                    .text_color(theme.danger),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(12.))
                    .child(format!(
                        "Delete \"{}\" and its run history? This can't be undone.",
                        rule.name
                    )),
            )
            .child(
                button("cancel-delete")
                    .label("Cancel")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_delete(cx))),
            )
            .child(
                button("confirm-delete")
                    .label("Delete")
                    .danger()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))),
            )
            .into_any_element()
    }

    fn run_row(
        &self,
        ix: usize,
        run: &crate::model::RunRecord,
        cx: &mut Context<Self>,
        theme: &Theme,
    ) -> AnyElement {
        let status = run_status(run);
        let selected = self.selected_run == Some(run.id);
        let id = run.id;
        let color = status_color(theme, status);
        let duration = fmt_duration(run);
        let exit = run
            .exit_code
            .map(|c| format!("exit {c}"))
            .unwrap_or_default();
        let hover = theme.list_hover;
        div()
            .debug_selector(move || format!("run-row-{ix}"))
            .id(("run-row", ix))
            .h(px(34.))
            .px_5()
            .h_flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .when(selected, |el| el.bg(theme.list_active))
            .when(!selected, |el| el.hover(move |el| el.bg(hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_run(id, cx)))
            .child(status_dot(color))
            .child(
                div()
                    .w(px(110.))
                    .text_size(px(11.))
                    .font_features(tabular_numbers())
                    .child(fmt_stamp(run.started_at)),
            )
            .child(
                div()
                    .w(px(58.))
                    .text_size(px(11.))
                    .text_color(theme.muted_foreground)
                    .font_features(tabular_numbers())
                    .child(duration),
            )
            .child(
                div()
                    .w(px(56.))
                    .text_size(px(11.))
                    .text_color(theme.muted_foreground)
                    .child(exit),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(11.))
                    .text_color(color)
                    .child(status_word(status)),
            )
            .into_any_element()
    }

    fn runs_tab(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let mut col = div().flex_1().min_h(px(0.)).v_flex();

        if self.runs.is_empty() {
            return col
                .child(
                    div()
                        .p_5()
                        .v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child("No runs yet"),
                        )
                        .child(hint(
                            "Press Run now, or wait for the schedule to fire.",
                            theme,
                        ))
                        .child(
                            div().pt_2().h_flex().child(
                                button("run-from-empty")
                                    .label("Run now")
                                    .icon(IconName::Play)
                                    .small()
                                    .on_click(cx.listener(|this, _, _, cx| this.run_now(cx))),
                            ),
                        ),
                )
                .into_any_element();
        }

        col = col.child(
            div()
                .px_5()
                .py_3()
                .h_flex()
                .items_center()
                .gap_2()
                .child(label("Runs", theme))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.muted_foreground)
                        .child(self.runs.len().to_string()),
                ),
        );

        col = col.child(
            div()
                .id("run-list")
                .h(px(186.))
                .flex_shrink_0()
                .overflow_y_scroll()
                .v_flex()
                .children(
                    self.runs
                        .iter()
                        .enumerate()
                        .map(|(ix, run)| self.run_row(ix, run, cx, theme)),
                ),
        );

        col = col.child(divider(theme));

        match &self.selected_run_full {
            Some(run) => {
                let status = run_status(run);
                let duration = fmt_duration(run);
                let output = run.clone();
                let has_output = !run.stdout.is_empty() || !run.stderr.is_empty();
                col = col
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(status_label(status, theme))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .font_features(tabular_numbers())
                                    .child(fmt_stamp(run.started_at)),
                            )
                            .when(!duration.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.muted_foreground)
                                        .child(duration),
                                )
                            })
                            .when_some(run.exit_code, |el, code| {
                                el.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.muted_foreground)
                                        .child(format!("exit {code}")),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child(format!("Triggered by {}", run.trigger)),
                            )
                            .child(div().flex_1())
                            // Nothing to copy until the run printed something.
                            .when(has_output, |el| {
                                el.child(
                                    button("copy-output")
                                        .icon(IconName::Copy)
                                        .ghost()
                                        .small()
                                        .tooltip("Copy stdout and stderr")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let text = format!(
                                                "{}{}{}",
                                                output.stdout,
                                                if output.stdout.is_empty() { "" } else { "\n" },
                                                output.stderr
                                            );
                                            this.copy(text, "Output", cx);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("run-output")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .px_5()
                                    .pb_5()
                                    .child(super::widgets::run_output(run, theme)),
                            ),
                    );
            }
            None => {
                col = col.child(
                    div()
                        .px_5()
                        .py_6()
                        .child(hint("Select a run to see its output.", theme)),
                );
            }
        }

        col.into_any_element()
    }

    fn editor_view(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let Some(draft) = self.draft.as_ref() else {
            return div().into_any_element();
        };
        let editing = draft.id.is_some();
        let error = self.edit_error.clone();

        let mut col = div().h_full().v_flex().child(
            div()
                .px_5()
                .pt_4()
                .pb_3()
                .h_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if editing { "Edit rule" } else { "New rule" }),
                        )
                        .child(hint("Changes apply when you save.", theme)),
                )
                .child(
                    button("cancel-edit")
                        .label("Cancel")
                        .tooltip("Discard changes (Esc)")
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_edit(cx))),
                )
                .child(
                    button("save-edit")
                        .label(if editing { "Save" } else { "Create" })
                        .primary()
                        .tooltip(format!("Save ({})", shortcut("Enter")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_editor(window, cx);
                        })),
                ),
        );

        if let Some(error) = error {
            col = col.child(div().px_5().pb_3().child(warning_box(
                IconName::CircleAlert,
                theme.danger,
                "Can't save yet",
                &error,
                theme,
            )));
        }

        col.child(
            div()
                .id("editor-form")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .child(
                    div()
                        .px_5()
                        .py_4()
                        .max_w(px(680.))
                        .v_flex()
                        .gap_5()
                        .child(field("Name", Input::new(&self.name), theme))
                        .child(
                            div()
                                .v_flex()
                                .gap_1()
                                .child(field(
                                    "Command",
                                    code_input(Textarea::new(&self.command).h(px(96.)), theme),
                                    theme,
                                ))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("Commands for backups, cleanup and checks:")
                                        .child(
                                            button("open-recipes")
                                                .label("Recipes")
                                                .link()
                                                .small()
                                                .on_click(|_, _, _| {
                                                    platform::open_url(RECIPES_URL)
                                                }),
                                        ),
                                ),
                        )
                        .child(setting_row(
                            "Enabled",
                            "Runs on its schedule.",
                            switch("draft-enabled")
                                .checked(draft.enabled)
                                .small()
                                .on_change(cx.listener(|this, on, _, cx| {
                                    if let Some(d) = &mut this.draft {
                                        d.enabled = *on;
                                        cx.notify();
                                    }
                                })),
                            theme,
                        ))
                        .child(self.schedule_form(cx, theme))
                        .child(self.shell_form(cx, theme))
                        .child(self.advanced_form(cx, theme)),
                ),
        )
        .into_any_element()
    }

    fn schedule_form(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let Some(draft) = self.draft.as_ref() else {
            return div().into_any_element();
        };
        let mode = draft.schedule.mode;

        let mut sec = div()
            .v_flex()
            .gap_3()
            .child(label("Schedule", theme))
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .children(ScheduleMode::ALL.iter().map(|m| {
                        let m = *m;
                        segment(
                            schedule_mode_id(m),
                            m.label(),
                            mode == m,
                            cx.listener(move |this, _, _, cx| this.set_schedule_mode(m, cx)),
                            theme,
                        )
                    })),
            );

        sec = sec.child(match mode {
            ScheduleMode::Interval => div()
                .h_flex()
                .items_end()
                .gap_4()
                .flex_wrap()
                .child(
                    div()
                        .w(px(120.))
                        .child(field("Every", Input::new(&self.interval), theme)),
                )
                .child(
                    div().v_flex().gap_2().child(label("Unit", theme)).child(
                        div()
                            .h_flex()
                            .gap_2()
                            .children(IntervalUnit::ALL.iter().map(|unit| {
                                let unit = *unit;
                                segment(
                                    ("interval-unit", unit.multiplier() as usize),
                                    unit.label(),
                                    draft.schedule.interval_unit == unit,
                                    cx.listener(move |this, _, _, cx| {
                                        this.set_interval_unit(unit, cx)
                                    }),
                                    theme,
                                )
                            })),
                    ),
                )
                .into_any_element(),
            ScheduleMode::Cron => field_hint(
                "Cron expression",
                "5 fields, or 6 with a leading seconds field. Example: 0 9 * * 1-5",
                code_input(Input::new(&self.cron), theme),
                theme,
            )
            .into_any_element(),
            ScheduleMode::Once => field_hint(
                "Run once at",
                "Local time as YYYY-MM-DD HH:MM.",
                Input::new(&self.once),
                theme,
            )
            .into_any_element(),
        });

        sec.into_any_element()
    }

    fn shell_form(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let Some(draft) = self.draft.as_ref() else {
            return div().into_any_element();
        };
        let missing = match &draft.shell {
            ShellChoice::Detected(key) if self.catalog.get(key).is_none() => Some(key.as_str()),
            _ => None,
        };
        let options = editor::shell_options(&self.catalog, missing);
        let custom = draft.shell.is_custom();

        let mut sec = div().v_flex().gap_3().child(label("Shell", theme)).child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .children(options.iter().enumerate().map(|(ix, option)| {
                    let choice = option.choice.clone();
                    segment(
                        ("shell-option", ix),
                        option.label.clone(),
                        draft.shell == option.choice,
                        cx.listener(move |this, _, window, cx| {
                            this.choose_shell(choice.clone(), window, cx)
                        }),
                        theme,
                    )
                })),
        );

        if custom {
            sec = sec
                .child(field(
                    "Shell path",
                    code_input(Input::new(&self.shell_path), theme),
                    theme,
                ))
                .child(field_hint(
                    "Arguments",
                    "{cmd} is replaced by the rule's command.",
                    code_input(Input::new(&self.shell_args), theme),
                    theme,
                ));
        }

        sec.into_any_element()
    }

    fn advanced_form(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let Some(draft) = self.draft.as_ref() else {
            return div().into_any_element();
        };
        let overlap = draft.overlap;
        let notify = draft.notify;

        div()
            .v_flex()
            .gap_4()
            .child(label("Advanced", theme))
            .child(
                div()
                    .h_flex()
                    .gap_4()
                    .flex_wrap()
                    .child(div().w(px(150.)).child(field_hint(
                        "Timeout",
                        "Seconds, 0 for no limit",
                        Input::new(&self.timeout),
                        theme,
                    )))
                    .child(div().flex_1().min_w(px(220.)).child(field_hint(
                        "Working directory",
                        "Leave empty for your home folder",
                        code_input(Input::new(&self.working_dir), theme),
                        theme,
                    ))),
            )
            .child(field_hint(
                "Environment",
                "One KEY=VALUE per line, applied to this rule's process.",
                code_input(Textarea::new(&self.env).h(px(84.)), theme),
                theme,
            ))
            .child(setting_row(
                "Catch up missed runs",
                "If a scheduled time passes while the computer sleeps or Cronch is closed, run once when it's back.",
                switch("draft-catch-up")
                    .checked(draft.catch_up)
                    .small()
                    .on_change(cx.listener(|this, on, _, cx| {
                        if let Some(d) = &mut this.draft {
                            d.catch_up = *on;
                            cx.notify();
                        }
                    })),
                theme,
            ))
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .child(label("When a run is still going", theme))
                    .child(div().h_flex().gap_2().children(
                        OVERLAP_POLICIES.iter().enumerate().map(|(ix, policy)| {
                            let policy = *policy;
                            segment(
                                ("overlap-policy", ix),
                                policy.as_str(),
                                overlap == policy,
                                cx.listener(move |this, _, _, cx| this.set_overlap(policy, cx)),
                                theme,
                            )
                        }),
                    ))
                    .child(hint(overlap_hint(overlap), theme)),
            )
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .child(label("Notifications", theme))
                    .child(div().h_flex().gap_2().children(
                        NOTIFY_POLICIES.iter().enumerate().map(|(ix, policy)| {
                            let policy = *policy;
                            segment(
                                ("notify-policy", ix),
                                notify_label(policy),
                                notify == policy,
                                cx.listener(move |this, _, _, cx| this.set_notify(policy, cx)),
                                theme,
                            )
                        }),
                    ))
                    .child(hint(self.notify_hint_text(notify), theme)),
            )
            .into_any_element()
    }

    /// What a notify setting does, or that the Settings switch silences it.
    fn notify_hint_text(&self, policy: NotifyPolicy) -> String {
        if self.notifications || policy == NotifyPolicy::Off {
            notify_hint(policy)
        } else {
            "Notifications are off for every rule in Settings.".into()
        }
    }

    // --- Transitions -------------------------------------------------------

    pub(crate) fn start_new_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = View::Rules;
        self.confirm_delete = false;
        self.tab = InspectorTab::Setup;
        self.draft = Some(editor::EditorDraft::new(&self.catalog));
        self.edit_error = None;
        self.fill_editor(window, cx);
        // The name is the first thing to type; focus it so Ctrl+N lands ready.
        self.name.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        let Some(rule) = self.selected_rule().cloned() else {
            return;
        };
        self.draft = Some(editor::EditorDraft::from_rule(&rule, &self.catalog));
        self.edit_error = None;
        self.fill_editor(window, cx);
        self.name.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        self.draft = None;
        self.edit_error = None;
        cx.notify();
    }

    /// Copy the draft into the form fields. The fields are the source of truth
    /// while editing; the draft is only read back when it is saved.
    fn fill_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        self.name.update(cx, |state, cx| {
            state.set_value(draft.name.clone(), window, cx)
        });
        self.command.update(cx, |state, cx| {
            state.set_value(draft.command.clone(), window, cx)
        });
        self.interval.update(cx, |state, cx| {
            state.set_value(draft.schedule.interval_value.clone(), window, cx)
        });
        self.cron.update(cx, |state, cx| {
            state.set_value(draft.schedule.cron.clone(), window, cx)
        });
        self.once.update(cx, |state, cx| {
            state.set_value(draft.schedule.once.clone(), window, cx)
        });
        self.working_dir.update(cx, |state, cx| {
            state.set_value(draft.working_dir.clone(), window, cx)
        });
        self.timeout.update(cx, |state, cx| {
            state.set_value(draft.timeout.clone(), window, cx)
        });
        self.env.update(cx, |state, cx| {
            state.set_value(draft.env.clone(), window, cx)
        });
        if let ShellChoice::Custom { path, arg_template } = &draft.shell {
            self.shell_path
                .update(cx, |state, cx| state.set_value(path.clone(), window, cx));
            self.shell_args.update(cx, |state, cx| {
                state.set_value(arg_template.clone(), window, cx)
            });
        }
    }

    pub(crate) fn save_editor(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut draft) = self.draft.clone() else {
            return;
        };
        draft.name = self.name.read(cx).value().to_string();
        draft.command = self.command.read(cx).value().to_string();
        draft.schedule.interval_value = self.interval.read(cx).value().to_string();
        draft.schedule.cron = self.cron.read(cx).value().to_string();
        draft.schedule.once = self.once.read(cx).value().to_string();
        draft.working_dir = self.working_dir.read(cx).value().to_string();
        draft.timeout = self.timeout.read(cx).value().to_string();
        draft.env = self.env.read(cx).value().to_string();
        if matches!(draft.shell, ShellChoice::Custom { .. }) {
            draft.shell = ShellChoice::Custom {
                path: self.shell_path.read(cx).value().to_string(),
                arg_template: self.shell_args.read(cx).value().to_string(),
            };
        }

        let existing = draft
            .id
            .and_then(|id| self.store.get_rule(id).ok().flatten());
        match draft.to_rule(existing.as_ref(), Utc::now()) {
            Ok(rule) => {
                if let Err(e) = self.store.upsert_rule(&rule) {
                    self.edit_error = Some(format!("Couldn't save the rule: {e}"));
                    cx.notify();
                    return;
                }
                self.engine.reload_rule(rule.id);
                self.selected = Some(rule.id);
                self.draft = None;
                self.edit_error = None;
                self.tab = InspectorTab::Setup;
                self.notice = Some(Notice::new(if existing.is_some() {
                    "Rule saved"
                } else {
                    "Rule created"
                }));
                self.rules = self.store.list_rules().unwrap_or_default();
                self.rules_sig = super::state::rules_sig(&self.rules);
                self.load_runs();
                cx.notify();
            }
            Err(e) => {
                self.edit_error = Some(e);
                cx.notify();
            }
        }
    }

    /// Ask before deleting: the confirmation is a strip in the inspector, not a
    /// native modal. A OS dialog would pump the message loop from inside a
    /// GPUI event and re-enter its borrowed window state.
    pub(crate) fn request_delete(&mut self, cx: &mut Context<Self>) {
        if self.selected_rule().is_none() {
            return;
        }
        self.confirm_delete = true;
        cx.notify();
    }

    pub(crate) fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        cx.notify();
    }

    pub(crate) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        let Some(rule) = self.selected_rule().cloned() else {
            return;
        };
        let _ = self.store.delete_rule(rule.id);
        self.engine.remove_rule(rule.id);
        self.draft = None;
        self.edit_error = None;
        self.selected = None;
        self.notice = Some(Notice::new("Rule deleted"));
        self.rules = self.store.list_rules().unwrap_or_default();
        self.rules_sig = super::state::rules_sig(&self.rules);
        self.selected = self.rules.first().map(|r| r.id);
        self.load_runs();
        cx.notify();
    }

    /// Run the selected rule. The engine answers within milliseconds with
    /// what became of it (started, queued, skipped, off), and the notice says
    /// that rather than guess it from the rule's last status.
    pub(crate) fn run_now(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected_rule().map(|rule| rule.id) else {
            return;
        };
        let answer = self.engine.run_now(id);
        self.tab = InspectorTab::Runs;
        self.load_runs();
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let fired = answer.await.ok();
            this.update(cx, |this, cx| {
                this.notice = Some(Notice::new(run_now_notice(fired)));
                if this.selected == Some(id) {
                    this.load_runs();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        let _ = self.store.set_enabled(id, enabled);
        self.engine.reload_rule(id);
        self.rules = self.store.list_rules().unwrap_or_default();
        self.rules_sig = super::state::rules_sig(&self.rules);
        self.notice = Some(Notice::new(if enabled {
            "Rule enabled"
        } else {
            "Rule paused"
        }));
        cx.notify();
    }

    pub(crate) fn select_rule(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.selected == Some(id) {
            return;
        }
        // Switching rules would throw away the form; leave the editor first.
        if self.draft.is_some() {
            return;
        }
        self.confirm_delete = false;
        self.selected = Some(id);
        self.tab = InspectorTab::Setup;
        self.draft = None;
        self.edit_error = None;
        self.load_runs();
        cx.notify();
    }

    pub(crate) fn select_run(&mut self, id: i64, cx: &mut Context<Self>) {
        self.selected_run = Some(id);
        self.load_run_body();
        cx.notify();
    }

    /// A click on a rule's notification: its Runs tab, unless the editor is
    /// open, where moving away would throw the user's changes out.
    pub(crate) fn show_rule_runs(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            return;
        }
        self.open_rule(id, cx);
        if self.selected == Some(id) {
            self.set_tab(InspectorTab::Runs, cx);
        }
    }

    pub(crate) fn set_tab(&mut self, tab: InspectorTab, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        self.tab = tab;
        if tab == InspectorTab::Runs {
            self.load_runs();
        }
        cx.notify();
    }

    pub(crate) fn set_schedule_mode(&mut self, mode: ScheduleMode, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.draft {
            draft.schedule.mode = mode;
        }
        cx.notify();
    }

    pub(crate) fn set_interval_unit(&mut self, unit: IntervalUnit, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.draft {
            draft.schedule.interval_unit = unit;
        }
        cx.notify();
    }

    pub(crate) fn set_notify(&mut self, notify: NotifyPolicy, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.draft {
            draft.notify = notify;
        }
        cx.notify();
    }

    pub(crate) fn set_overlap(&mut self, overlap: OverlapPolicy, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.draft {
            draft.overlap = overlap;
        }
        cx.notify();
    }

    pub(crate) fn choose_shell(
        &mut self,
        choice: ShellChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Leaving Custom keeps what was typed, so coming back restores it.
        let previous = self.draft.as_ref().map(|d| d.shell.clone());
        if let Some(ShellChoice::Custom { .. }) = previous {
            let path = self.shell_path.read(cx).value().to_string();
            let arg_template = self.shell_args.read(cx).value().to_string();
            if let Some(draft) = &mut self.draft {
                draft.shell = ShellChoice::Custom { path, arg_template };
            }
        }
        if let ShellChoice::Custom { path, arg_template } = &choice {
            self.shell_path
                .update(cx, |state, cx| state.set_value(path.clone(), window, cx));
            self.shell_args.update(cx, |state, cx| {
                state.set_value(arg_template.clone(), window, cx)
            });
        }
        if let Some(draft) = &mut self.draft {
            draft.shell = choice;
        }
        cx.notify();
    }

    // --- Data refresh ------------------------------------------------------

    /// Re-read the rule list. Returns whether anything visible changed.
    pub(crate) fn refresh_rules(&mut self) -> bool {
        let rules = self.store.list_rules().unwrap_or_default();
        let sig = super::state::rules_sig(&rules);
        if sig == self.rules_sig {
            return false;
        }
        self.rules_sig = sig;
        self.rules = rules;
        if self
            .selected
            .is_none_or(|id| !self.rules.iter().any(|r| r.id == id))
        {
            self.confirm_delete = false;
            self.selected = self.rules.first().map(|r| r.id);
            self.tab = InspectorTab::Setup;
            self.load_runs();
        } else if self.selected.is_none() {
            self.selected = self.rules.first().map(|r| r.id);
            self.load_runs();
        }
        true
    }

    pub(crate) fn refresh_runs(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let runs = self.store.list_runs(id, 200).unwrap_or_default();
        let sig = super::state::runs_sig(&runs);
        if sig == self.runs_sig {
            return false;
        }
        self.runs = runs;
        self.runs_sig = sig;
        if !self.runs.iter().any(|r| Some(r.id) == self.selected_run) {
            self.selected_run = self.runs.first().map(|r| r.id);
        }
        self.load_run_body();
        true
    }

    pub(crate) fn load_runs(&mut self) {
        let Some(id) = self.selected else {
            self.runs.clear();
            self.runs_sig = super::state::runs_sig(&self.runs);
            self.selected_run = None;
            self.selected_run_full = None;
            return;
        };
        self.runs = self.store.list_runs(id, 200).unwrap_or_default();
        self.runs_sig = super::state::runs_sig(&self.runs);
        if !self.runs.iter().any(|r| Some(r.id) == self.selected_run) {
            self.selected_run = self.runs.first().map(|r| r.id);
        }
        self.load_run_body();
    }

    fn load_run_body(&mut self) {
        self.selected_run_full = self
            .selected_run
            .and_then(|id| self.store.get_run(id).ok().flatten());
    }
}

fn label(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .text_sm()
        .child(text.into())
        .text_color(theme.foreground)
}

fn hint(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .text_size(px(11.))
        .text_color(theme.muted_foreground)
        .child(text.into())
}

fn mono_value(text: String, warning: bool, theme: &Theme) -> AnyElement {
    div()
        .font_family(theme.mono_font_family.clone())
        .text_size(px(12.))
        .text_color(if warning {
            theme.warning
        } else {
            theme.foreground
        })
        .child(text)
        .into_any_element()
}

fn detail_row(label_text: &'static str, value: impl IntoElement, theme: &Theme) -> AnyElement {
    div()
        .py_2()
        .h_flex()
        .items_start()
        .gap_4()
        .child(
            div()
                .w(px(132.))
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(theme.muted_foreground)
                .child(label_text),
        )
        .child(div().flex_1().min_w(px(0.)).child(value))
        .into_any_element()
}

fn warning_box(icon: IconName, color: Hsla, title: &str, body: &str, theme: &Theme) -> AnyElement {
    div()
        .v_flex()
        .gap_1()
        .p_3()
        .rounded(RADIUS_CONTROL)
        .bg(color.opacity(0.08))
        .border_1()
        .border_color(color.opacity(0.3))
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_2()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(Icon::new(icon).size(px(14.)))
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.muted_foreground)
                .child(body.to_string()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{OVERLAP_POLICIES, fmt_timeout, notify_hint, overlap_hint};
    use crate::model::{LastStatus, NotifyPolicy, OverlapPolicy};
    use crate::ui::format::{Tone, status_tone};

    #[test]
    fn timeout_uses_the_largest_whole_unit() {
        assert_eq!(fmt_timeout(0), "No limit");
        assert_eq!(fmt_timeout(-5), "No limit");
        assert_eq!(fmt_timeout(45), "45 s");
        assert_eq!(fmt_timeout(300), "5 min");
        assert_eq!(fmt_timeout(7200), "2 h");
        assert_eq!(fmt_timeout(86_400), "1 day");
        assert_eq!(fmt_timeout(172_800), "2 days");
        assert_eq!(
            fmt_timeout(crate::model::MAX_TIMEOUT_SECS),
            "7 days",
            "the editor's maximum reads naturally"
        );
    }

    #[test]
    fn the_off_hint_names_the_platforms_place_for_the_icon() {
        let hint = notify_hint(NotifyPolicy::Off);
        assert_eq!(hint.contains("menu bar"), cfg!(target_os = "macos"));
        assert_eq!(hint.contains("tray"), !cfg!(target_os = "macos"));
    }

    #[test]
    fn every_overlap_policy_explains_itself() {
        for policy in OVERLAP_POLICIES {
            assert!(!overlap_hint(policy).is_empty());
        }
        assert!(overlap_hint(OverlapPolicy::Queue).contains("finishes"));
        assert!(overlap_hint(OverlapPolicy::Skip).contains("skip"));
    }

    #[test]
    fn failures_and_success_never_share_a_tone() {
        assert_eq!(status_tone(LastStatus::Success), Tone::Success);
        assert_eq!(status_tone(LastStatus::Failed), Tone::Danger);
        assert_eq!(status_tone(LastStatus::Running), Tone::Accent);
    }
}
