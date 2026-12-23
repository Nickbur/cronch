//! Small reusable pieces of the workbench: fields, segmented controls, status
//! dots and labels, empty states and the run output viewer.

use crate::model::{LastStatus, RunRecord};
use crate::ui::format::{Tone, display_output, status_tone, status_word};
use crate::ui::theme::RADIUS_CONTROL;
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// The name the window tests find an element by: its id. GPUI records it in
/// debug builds only.
pub fn selector(id: &ElementId) -> impl FnOnce() -> String + use<> {
    let id = id.clone();
    move || id.to_string()
}

/// A button with the hand that everything to be pressed has here. The
/// component library gives it to links only.
pub fn button(id: impl Into<ElementId>) -> Button {
    let id = id.into();
    Button::new(id.clone())
        .cursor_pointer()
        .debug_selector(selector(&id))
}

/// The same for one that can't be pressed all the time: grey then, with the
/// arrow.
pub fn button_when(able: bool, id: impl Into<ElementId>) -> Button {
    let id = id.into();
    if able {
        button(id)
    } else {
        Button::new(id.clone())
            .disabled(true)
            .debug_selector(selector(&id))
    }
}

pub fn switch(id: impl Into<ElementId>) -> Switch {
    Switch::new(id).cursor_pointer()
}

/// A small muted caption above a field.
pub fn field(
    label: impl Into<SharedString>,
    control: impl IntoElement,
    theme: &Theme,
) -> impl IntoElement {
    div()
        .v_flex()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label.into()),
        )
        .child(control)
}

/// A field with an explanatory line below it.
pub fn field_hint(
    label: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    control: impl IntoElement,
    theme: &Theme,
) -> impl IntoElement {
    div()
        .v_flex()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label.into()),
        )
        .child(control)
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(hint.into()),
        )
}

/// A section heading inside a form or the settings page.
pub fn section_title(title: impl Into<SharedString>, theme: &Theme) -> impl IntoElement {
    div()
        .pt_4()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted_foreground)
        .child(title.into())
}

pub fn divider(theme: &Theme) -> impl IntoElement {
    div().h(px(1.)).w_full().bg(theme.border)
}

/// A compact segmented-control button.
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    theme: &Theme,
) -> impl IntoElement {
    let accent = theme.primary;
    let muted = theme.muted_foreground;
    let hover = theme.list_hover;
    let line = theme.border;
    let id = id.into();

    div()
        .debug_selector(selector(&id))
        .id(id)
        .h(px(28.))
        .px_3()
        .h_flex()
        .items_center()
        .rounded(RADIUS_CONTROL)
        .border_1()
        .border_color(if active { accent } else { line })
        .text_xs()
        .when(active, |el| el.bg(accent.opacity(0.12)).text_color(accent))
        .when(!active, |el| {
            el.text_color(muted).hover(move |el| el.bg(hover))
        })
        .cursor_pointer()
        .on_click(on_click)
        .child(label.into())
}

/// An inspector tab with an underline for the active one.
pub fn tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    theme: &Theme,
) -> impl IntoElement {
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let hover = theme.list_hover;
    let id = id.into();

    div()
        .debug_selector(selector(&id))
        .id(id)
        .h(px(38.))
        .px_4()
        .h_flex()
        .items_center()
        .cursor_pointer()
        .border_b_2()
        .border_color(if active {
            theme.primary
        } else {
            theme.border.opacity(0.0)
        })
        .text_color(if active { fg } else { muted })
        .when(!active, |el| {
            el.hover(move |el| el.bg(hover).text_color(fg))
        })
        .on_click(on_click)
        .child(label.into())
}

pub fn status_dot(color: Hsla) -> impl IntoElement {
    div().size(px(7.)).rounded_full().bg(color)
}

pub fn tone_color(theme: &Theme, tone: Tone) -> Hsla {
    match tone {
        Tone::Neutral => theme.muted_foreground,
        Tone::Accent => theme.primary,
        Tone::Success => theme.success,
        Tone::Warning => theme.warning,
        Tone::Danger => theme.danger,
    }
}

pub fn status_color(theme: &Theme, status: LastStatus) -> Hsla {
    tone_color(theme, status_tone(status))
}

/// A centered empty state with an optional action button.
pub fn empty(
    icon: IconName,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    action: Option<AnyElement>,
    theme: &Theme,
) -> impl IntoElement {
    div()
        .size_full()
        .v_flex()
        .items_center()
        .justify_center()
        .gap_3()
        .p_8()
        .child(
            Icon::new(icon)
                .size(px(28.))
                .text_color(theme.muted_foreground),
        )
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .text_center()
                .max_w(px(360.))
                .child(body.into()),
        )
        .when_some(action, |el, action| el.child(action))
}

/// One row of the settings page: title, description, and a control on the right.
pub fn setting_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    theme: &Theme,
) -> impl IntoElement {
    div()
        .py_4()
        .h_flex()
        .items_center()
        .gap_6()
        .child(
            // `min_w(0)` lets a long description wrap instead of pushing the
            // control past the edge of the page.
            div()
                .flex_1()
                .min_w(px(0.))
                .v_flex()
                .gap_1()
                .child(div().font_weight(FontWeight::MEDIUM).child(title.into()))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(description.into()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
}

/// A form control that takes code (a command, a cron expression, a path), set
/// in the monospace family like the code blocks that show it later.
pub fn code_input(control: impl IntoElement, theme: &Theme) -> impl IntoElement {
    div()
        .font_family(theme.mono_font_family.clone())
        .child(control)
}

/// The captured stdout and stderr of a run.
pub fn run_output(run: &RunRecord, theme: &Theme) -> impl IntoElement {
    let mono = theme.mono_font_family.clone();
    let stdout = display_output(&run.stdout);
    let stderr = display_output(&run.stderr);
    div()
        .v_flex()
        .gap_5()
        .child(output_block("stdout", &stdout, mono.clone(), theme))
        .child(output_block("stderr", &stderr, mono, theme))
}

fn output_block(
    label: &'static str,
    text: &str,
    mono: SharedString,
    theme: &Theme,
) -> impl IntoElement {
    let empty = text.is_empty();
    div()
        .v_flex()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .p_3()
                .rounded(RADIUS_CONTROL)
                .bg(theme.muted)
                .border_1()
                .border_color(theme.border)
                .font_family(mono)
                .text_xs()
                .text_color(if empty {
                    theme.muted_foreground
                } else {
                    theme.foreground
                })
                .child(if empty {
                    "(no output)".to_string()
                } else {
                    text.to_string()
                }),
        )
}

/// A run's outcome as a dot and a word in the status colour. No filled badge:
/// the colour marks the status, the word carries it for anyone who cannot
/// tell the colours apart.
pub fn status_label(status: LastStatus, theme: &Theme) -> impl IntoElement {
    let color = status_color(theme, status);
    div()
        .h_flex()
        .items_center()
        .gap_2()
        .text_xs()
        .text_color(color)
        .child(status_dot(color))
        .child(status_word(status))
}

#[cfg(test)]
mod tests {
    use super::{button, button_when, segment, switch};
    use gpui_kit::component::{ActiveTheme as _, Sizable as _};
    use gpui_kit::*;
    // The glob of GPUI brings a `test` of its own along.
    use std::prelude::v1::test;

    /// One of each thing to press, a row of 40 pixels for each.
    struct Rows;

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = cx.theme();
            let rows = [
                button("new").label("New rule").into_any_element(),
                button_when(true, "check")
                    .label("Check now")
                    .into_any_element(),
                switch("enabled")
                    .label("Enabled")
                    .small()
                    .into_any_element(),
                segment("daily", "Daily", false, |_, _, _| {}, theme).into_any_element(),
                button_when(false, "wait")
                    .label("Check now")
                    .into_any_element(),
                div().child("Rules").into_any_element(),
            ];
            let row = |content| div().h(px(40.)).flex().items_start().child(content);
            div().size_full().children(rows.map(row))
        }
    }

    #[test]
    fn the_pointer_is_a_hand_over_what_can_be_pressed() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.add_window(|_, _| Rows);
        let mut cx = VisualTestContext::from_window(*window, &app);
        cx.run_until_parked();
        let mut pointer = |row: usize| {
            let at = point(px(12.), px(40. * row as f32 + 8.));
            cx.simulate_mouse_move(at, None, Modifiers::none());
            cx.run_until_parked();
            let state = app.read(App::debug_state);
            let style = state["windows"][0]["cursor_style"].as_str();
            style.unwrap_or("Arrow").to_string()
        };
        for row in 0..4 {
            assert_eq!(pointer(row), "PointingHand", "row {row}");
        }
        assert_eq!(pointer(4), "Arrow", "a button that waits");
        assert_eq!(pointer(5), "Arrow", "words");
    }
}
