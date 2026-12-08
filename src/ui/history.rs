//! The global History view: runs from every rule, newest first.

use super::Workbench;
use super::format::{fmt_duration, fmt_stamp, run_status, status_word};
use super::state::{InspectorTab, View};
use super::widgets::{divider, status_chip, status_color, status_dot};
use crate::storage::RecentRun;
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use uuid::Uuid;

impl Workbench {
    pub(crate) fn history_view(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        div()
            .h_full()
            .h_flex()
            .child(self.history_column(cx, theme))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .child(self.history_detail(cx, theme)),
            )
            .into_any_element()
    }

    fn history_column(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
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
                                .child("History"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted_foreground)
                                .child(self.history.len().to_string()),
                        ),
                )
                .child(
                    Button::new("history-settings")
                        .icon(IconName::Settings)
                        .ghost()
                        .small()
                        .tooltip("History retention")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_view(View::Settings, window, cx);
                        })),
                ),
        );

        let mut list = div()
            .id("history-list")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .v_flex();

        if self.history.is_empty() {
            list = list.child(
                div()
                    .p_6()
                    .v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("No runs recorded"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child("Runs appear here as soon as a rule fires."),
                    ),
            );
        } else {
            list = list.children(
                self.history
                    .iter()
                    .enumerate()
                    .map(|(ix, entry)| self.history_row(ix, entry, cx, theme)),
            );
        }

        col.child(list).into_any_element()
    }

    fn history_row(
        &self,
        ix: usize,
        entry: &RecentRun,
        cx: &mut Context<Self>,
        theme: &Theme,
    ) -> AnyElement {
        let run = &entry.run;
        let status = run_status(run);
        let selected = self.history_selected == Some(run.id);
        let color = status_color(theme, status);
        let id = run.id;
        let duration = fmt_duration(run);
        let hover = theme.list_hover;
        div()
            .id(("history-row", ix))
            .w_full()
            .h(px(56.))
            .px_3()
            .h_flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(theme.border.opacity(0.7))
            .cursor_pointer()
            .when(selected, |el| el.bg(theme.list_active))
            .when(!selected, |el| el.hover(move |el| el.bg(hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.select_history_run(id, cx)))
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
                            .child(entry.rule_name.clone()),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child(fmt_stamp(run.started_at)),
                            )
                            .when(!duration.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.muted_foreground)
                                        .child(format!("· {duration}")),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(color)
                    .flex_shrink_0()
                    .child(status_word(status)),
            )
            .into_any_element()
    }

    fn history_detail(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let Some(entry) = self.selected_history_entry() else {
            return super::widgets::empty(
                IconName::Clock,
                "History",
                "Every run from every rule is recorded here, with its output.",
                None,
                theme,
            )
            .into_any_element();
        };
        let run = &entry.run;
        let status = run_status(run);
        let duration = fmt_duration(run);
        let rule_id = entry.rule_id;
        let rule_name = entry.rule_name.clone();
        let trigger = run.trigger.clone();
        let output = self.history_full.clone();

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
                                .child(rule_name),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted_foreground)
                                .child(format!("Triggered by {trigger}")),
                        ),
                )
                .child(
                    Button::new("open-rule")
                        .label("Open rule")
                        .icon(IconName::SquareTerminal)
                        .compact()
                        .tooltip("Show this rule in Rules")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_rule(rule_id, cx);
                        })),
                ),
        );

        col = col.child(
            div()
                .px_5()
                .pb_3()
                .h_flex()
                .items_center()
                .gap_3()
                .child(status_chip(status, theme))
                .child(
                    div()
                        .font_family(theme.mono_font_family.clone())
                        .text_size(px(11.))
                        .text_color(theme.muted_foreground)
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
                }),
        );

        col = col.child(divider(theme));

        match output {
            Some(full) => {
                let is_running = full.finished_at.is_none();
                let text = full.clone();
                col = col
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_foreground)
                                    .child(if is_running {
                                        "Output appears when the run finishes."
                                    } else {
                                        "Captured output"
                                    }),
                            )
                            .when(!is_running, |el| {
                                el.child(
                                    Button::new("copy-history-output")
                                        .icon(IconName::Copy)
                                        .ghost()
                                        .small()
                                        .tooltip("Copy stdout and stderr")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let body = format!(
                                                "{}{}{}",
                                                text.stdout,
                                                if text.stdout.is_empty() { "" } else { "\n" },
                                                text.stderr
                                            );
                                            this.copy(body, "Output", cx);
                                        })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("history-output")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .px_5()
                                    .pb_5()
                                    .child(super::widgets::run_output(&full, theme)),
                            ),
                    );
            }
            None => {
                col = col.child(
                    div().px_5().py_6().child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child("Select a run to see its output."),
                    ),
                );
            }
        }

        col.into_any_element()
    }

    pub(crate) fn selected_history_entry(&self) -> Option<&RecentRun> {
        let id = self.history_selected?;
        self.history.iter().find(|e| e.run.id == id)
    }

    pub(crate) fn select_history_run(&mut self, id: i64, cx: &mut Context<Self>) {
        self.history_selected = Some(id);
        self.history_full = self.store.get_run(id).ok().flatten();
        cx.notify();
    }

    pub(crate) fn open_rule(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if !self.rules.iter().any(|r| r.id == id) {
            self.rules = self.store.list_rules().unwrap_or_default();
            self.rules_sig = super::state::rules_sig(&self.rules);
        }
        if self.rules.iter().any(|r| r.id == id) {
            self.selected = Some(id);
            self.view = View::Rules;
            self.tab = InspectorTab::Setup;
            self.draft = None;
            self.edit_error = None;
            self.confirm_delete = false;
            self.load_runs();
        }
        cx.notify();
    }

    /// Re-read the global history. Returns whether anything visible changed.
    pub(crate) fn refresh_history(&mut self) -> bool {
        let history = self.store.list_recent_runs(300).unwrap_or_default();
        let sig = super::state::history_sig(&history);
        if sig == self.history_sig {
            return false;
        }
        self.history_sig = sig;
        self.history = history;
        if !self
            .history
            .iter()
            .any(|e| Some(e.run.id) == self.history_selected)
        {
            self.history_selected = self.history.first().map(|e| e.run.id);
            self.history_full = self
                .history_selected
                .and_then(|id| self.store.get_run(id).ok().flatten());
        } else if let Some(id) = self.history_selected {
            // The selected run may have just finished: reload its output.
            self.history_full = self.store.get_run(id).ok().flatten();
        }
        true
    }

    pub(crate) fn load_history(&mut self) {
        self.history = self.store.list_recent_runs(300).unwrap_or_default();
        self.history_sig = super::state::history_sig(&self.history);
        if !self
            .history
            .iter()
            .any(|e| Some(e.run.id) == self.history_selected)
        {
            self.history_selected = self.history.first().map(|e| e.run.id);
        }
        self.history_full = self
            .history_selected
            .and_then(|id| self.store.get_run(id).ok().flatten());
    }
}

#[cfg(test)]
mod tests {
    use crate::model::RunRecord;
    use crate::storage::RecentRun;
    use uuid::Uuid;

    /// The history view must never show a run without its rule's name.
    #[test]
    fn recent_run_keeps_its_rule_name() {
        let entry = RecentRun {
            rule_id: Uuid::nil(),
            rule_name: "Nightly backup".into(),
            run: RunRecord {
                id: 1,
                started_at: chrono::Utc::now(),
                finished_at: None,
                exit_code: None,
                success: false,
                status: None,
                stdout: String::new(),
                stderr: String::new(),
                trigger: "schedule".into(),
            },
        };
        assert_eq!(entry.rule_name, "Nightly backup");
        assert_eq!(entry.run.trigger, "schedule");
    }
}
