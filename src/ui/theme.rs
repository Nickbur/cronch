//! Cronch's visual theme: graphite surfaces and a single accent, the teal of
//! the logo's loop. Text uses the system font; the monospace family is kept
//! for what is code (commands, cron expressions, paths, captured output).
//!
//! The palette is applied on top of the component library's default theme so
//! every control (buttons, inputs, switches, scrollbars) picks it up. Mode and
//! colours are set in two separate updates: changing the mode reloads that
//! mode's registered theme, which would overwrite colours edited in the same
//! closure.

use super::state::AppearanceMode;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, FontFeatures, Hsla, Pixels, WindowAppearance, px, rgb};
use std::sync::{Arc, LazyLock};

/// Corner radius of controls: buttons, inputs, segments, code blocks. The
/// passport takes it from the rounded corners of the logo's loop.
pub const RADIUS_CONTROL: Pixels = px(6.);

/// Corner radius of larger surfaces: rail items, notices, the logo tile.
pub const RADIUS_PANEL: Pixels = px(10.);

/// Digits of equal width in the UI font, so times and durations line up in a
/// column without switching to the monospace family (which is kept for code).
pub fn tabular_numbers() -> FontFeatures {
    static TNUM: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    TNUM.clone()
}

/// Convert a `0xRRGGBB` literal to the renderer's colour type.
fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

struct Palette {
    bg: u32,
    panel: u32,
    rail: u32,
    line: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_hover: u32,
    accent_active: u32,
    accent_fg: u32,
    hover: u32,
    active: u32,
    input: u32,
    /// Track of a switch that is off: at least 3:1 against the surfaces, so
    /// "off" still reads as a control and not as a gap.
    switch_off: u32,
    /// Thumb of a switch, light in both modes like a physical toggle.
    switch_thumb: u32,
    success: u32,
    danger: u32,
    warning: u32,
    /// Foreground on a solid success/danger/warning surface.
    success_fg: u32,
    danger_fg: u32,
    warning_fg: u32,
}

// Every text colour, status colours and the accent included, keeps at least
// 4.5:1 against the background, panel, rail, hover and selection fills of its
// mode. Status colours mark a status only, never decoration.
const DARK: Palette = Palette {
    bg: 0x15191B,
    panel: 0x1B2023,
    rail: 0x101315,
    line: 0x293034,
    text: 0xE6EBEC,
    muted: 0x9AA5A9,
    accent: 0x33C3A0,
    accent_hover: 0x4BD1B0,
    accent_active: 0x26A887,
    accent_fg: 0x04211A,
    hover: 0x222829,
    active: 0x183530,
    input: 0x3A4347,
    switch_off: 0x62707A,
    switch_thumb: 0xE6EBEC,
    success: 0x5CC16E,
    danger: 0xEB776A,
    warning: 0xE39A3B,
    success_fg: 0x06170B,
    danger_fg: 0x240806,
    warning_fg: 0x241503,
};

const LIGHT: Palette = Palette {
    bg: 0xEFF3F2,
    panel: 0xF8FAF9,
    rail: 0xE5EBE9,
    line: 0xD2DBD8,
    text: 0x152320,
    muted: 0x56645F,
    accent: 0x08705C,
    accent_hover: 0x0A8069,
    accent_active: 0x065E4D,
    accent_fg: 0xF4FBF8,
    hover: 0xE6ECEA,
    active: 0xD6EBE5,
    input: 0xB9C5C1,
    switch_off: 0x7E8C87,
    switch_thumb: 0xF8FAF9,
    success: 0x18743A,
    danger: 0xB4382B,
    warning: 0x8F5305,
    success_fg: 0xF8FAF9,
    danger_fg: 0xF8FAF9,
    warning_fg: 0xF8FAF9,
};

/// The failure dot on the tray icon, as `0xRRGGBB`: the dark palette's
/// danger, because Windows taskbars and macOS menu bars are dark by default.
pub const TRAY_DANGER: u32 = DARK.danger;

/// Whether a platform appearance is one of the dark variants.
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Give the native window chrome (the macOS title bar and window edges) the
/// theme picked in Settings, or let it follow the system again. Without it a
/// dark Cronch keeps a light title bar while macOS is in light mode. Call it
/// before reading `cx.window_appearance()`, which reports the override.
pub fn set_chrome(cx: &App, mode: AppearanceMode) {
    cx.set_window_appearance(mode.forced_dark().map(|dark| {
        if dark {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        }
    }));
}

/// Whether the Windows title bar has to be painted again, and how: dark when
/// Cronch shows its dark theme. GPUI paints the title bar in the system theme
/// when the window opens and again each time the system theme changes, so it is
/// repainted whenever Cronch's theme (`dark`) or the system's (`system_dark`)
/// differs from the pair it was last painted for (`painted_for`).
#[cfg(any(windows, test))]
pub fn title_bar_change(
    dark: bool,
    system_dark: bool,
    painted_for: Option<(bool, bool)>,
) -> Option<bool> {
    (painted_for != Some((dark, system_dark))).then_some(dark)
}

/// Switch to `dark` (or light) mode and install Cronch's palette.
pub fn apply(cx: &mut App, dark: bool) {
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );

    let p = if dark { &DARK } else { &LIGHT };
    let selection = c(p.accent).opacity(0.22);
    let scrollbar = c(p.muted).opacity(0.45);

    Theme::update(cx, |theme| {
        theme.colors.background = c(p.bg);
        theme.colors.foreground = c(p.text);
        theme.colors.muted = c(p.hover);
        theme.colors.muted_foreground = c(p.muted);
        theme.colors.border = c(p.line);
        theme.colors.input = c(p.input);
        theme.colors.primary = c(p.accent);
        theme.colors.primary_hover = c(p.accent_hover);
        theme.colors.primary_active = c(p.accent_active);
        theme.colors.primary_foreground = c(p.accent_fg);
        theme.colors.secondary = c(p.panel);
        theme.colors.secondary_hover = c(p.hover);
        theme.colors.secondary_active = c(p.active);
        theme.colors.secondary_foreground = c(p.text);
        theme.colors.accent = c(p.accent);
        theme.colors.accent_foreground = c(p.accent_fg);
        theme.colors.sidebar = c(p.rail);
        theme.colors.sidebar_border = c(p.line);
        theme.colors.sidebar_foreground = c(p.text);
        theme.colors.sidebar_accent = c(p.accent);
        theme.colors.sidebar_accent_foreground = c(p.accent_fg);
        theme.colors.list = c(p.panel);
        theme.colors.list_hover = c(p.hover);
        theme.colors.list_active = c(p.active);
        theme.colors.list_active_border = c(p.accent);
        theme.colors.list_even = c(p.panel);
        theme.colors.list_head = c(p.panel);
        theme.colors.popover = c(p.panel);
        theme.colors.popover_foreground = c(p.text);
        theme.colors.title_bar = c(p.rail);
        theme.colors.title_bar_border = c(p.line);
        theme.colors.tab = c(p.panel);
        theme.colors.tab_active = c(p.accent);
        theme.colors.tab_active_foreground = c(p.accent_fg);
        theme.colors.tab_bar = c(p.panel);
        theme.colors.tab_bar_segmented = c(p.input);
        theme.colors.tab_foreground = c(p.muted);
        theme.colors.switch = c(p.switch_off);
        theme.colors.switch_thumb = c(p.switch_thumb);
        theme.colors.caret = c(p.accent);
        theme.colors.selection = selection;
        theme.colors.success = c(p.success);
        theme.colors.success_hover = c(p.success);
        theme.colors.success_active = c(p.success);
        theme.colors.success_foreground = c(p.success_fg);
        theme.colors.danger = c(p.danger);
        theme.colors.danger_hover = c(p.danger);
        theme.colors.danger_active = c(p.danger);
        theme.colors.danger_foreground = c(p.danger_fg);
        theme.colors.warning = c(p.warning);
        theme.colors.warning_hover = c(p.warning);
        theme.colors.warning_active = c(p.warning);
        theme.colors.warning_foreground = c(p.warning_fg);
        theme.colors.info = c(p.accent);
        theme.colors.info_foreground = c(p.accent_fg);
        theme.colors.ring = c(p.accent);
        theme.colors.link = c(p.accent);
        theme.colors.link_hover = c(p.accent_hover);
        theme.colors.scrollbar = c(p.line);
        theme.colors.scrollbar_thumb = scrollbar;
        theme.colors.scrollbar_thumb_hover = c(p.muted);
        theme.colors.button = c(p.panel);
        theme.colors.button_hover = c(p.hover);
        theme.colors.button_active = c(p.active);
        theme.colors.button_foreground = c(p.text);
        theme.colors.button_primary = c(p.accent);
        theme.colors.button_primary_hover = c(p.accent_hover);
        theme.colors.button_primary_active = c(p.accent_active);
        theme.colors.button_primary_foreground = c(p.accent_fg);
        theme.colors.button_secondary = c(p.panel);
        theme.colors.button_secondary_hover = c(p.hover);
        theme.colors.button_secondary_active = c(p.active);
        theme.colors.button_secondary_foreground = c(p.text);
        theme.colors.button_danger = c(p.danger);
        theme.colors.button_danger_hover = c(p.danger);
        theme.colors.button_danger_active = c(p.danger);
        theme.colors.button_danger_foreground = c(p.danger_fg);
        theme.colors.button_success = c(p.success);
        theme.colors.button_success_foreground = c(p.success_fg);
        theme.colors.button_warning = c(p.warning);
        theme.colors.button_warning_foreground = c(p.warning_fg);
        theme.colors.button_info = c(p.accent);
        theme.colors.button_info_foreground = c(p.accent_fg);
        theme.colors.group_box = c(p.panel);
        theme.colors.description_list_label = c(p.muted);
        theme.radius = RADIUS_CONTROL;
        theme.radius_lg = RADIUS_PANEL;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_bar_is_painted_once_the_window_exists() {
        assert_eq!(title_bar_change(false, true, None), Some(false));
        assert_eq!(title_bar_change(true, true, None), Some(true));
    }

    #[test]
    fn the_title_bar_follows_a_theme_picked_in_settings() {
        assert_eq!(
            title_bar_change(false, true, Some((true, true))),
            Some(false)
        );
        assert_eq!(
            title_bar_change(true, true, Some((false, true))),
            Some(true)
        );
    }

    #[test]
    fn a_system_theme_change_repaints_a_pinned_title_bar() {
        // GPUI painted it in the new system theme; Cronch stays light.
        assert_eq!(
            title_bar_change(false, true, Some((false, false))),
            Some(false)
        );
    }

    #[test]
    fn nothing_changed_nothing_is_painted() {
        assert_eq!(title_bar_change(false, true, Some((false, true))), None);
        assert_eq!(title_bar_change(true, false, Some((true, false))), None);
    }
}
