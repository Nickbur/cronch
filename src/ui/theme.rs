//! Cronch's visual theme: a graphite workbench with a yellow accent.
//!
//! The palette is applied on top of the component library's default theme so
//! every control (buttons, inputs, switches, scrollbars) picks it up. Mode and
//! colours are set in two separate updates: changing the mode reloads that
//! mode's registered theme, which would overwrite colours edited in the same
//! closure.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, WindowAppearance, px, rgb};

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
    success: u32,
    danger: u32,
    warning: u32,
    /// Foreground on a solid success/danger/warning surface.
    success_fg: u32,
    danger_fg: u32,
    warning_fg: u32,
}

const DARK: Palette = Palette {
    bg: 0x14161A,
    panel: 0x1A1D22,
    rail: 0x0F1114,
    line: 0x282D34,
    text: 0xE8EAED,
    muted: 0x98A0AA,
    accent: 0xE9B949,
    accent_hover: 0xF2C75F,
    accent_active: 0xD4A435,
    accent_fg: 0x1A1405,
    hover: 0x21252B,
    active: 0x2B2415,
    input: 0x343B45,
    success: 0x43C06A,
    danger: 0xE05A4A,
    warning: 0xE58339,
    success_fg: 0x06110F,
    danger_fg: 0xFFF5F3,
    warning_fg: 0x1A0E03,
};

const LIGHT: Palette = Palette {
    bg: 0xF5F6F8,
    panel: 0xFFFFFF,
    rail: 0xECEEF1,
    line: 0xDCE0E5,
    text: 0x1B1E23,
    muted: 0x667085,
    accent: 0xB8860B,
    accent_hover: 0xC9971A,
    accent_active: 0x9C6B00,
    accent_fg: 0x231A02,
    hover: 0xF0F2F5,
    active: 0xFAF0D7,
    input: 0xC8CFD9,
    success: 0x1E9E4A,
    danger: 0xC43D2E,
    warning: 0xC2410C,
    success_fg: 0xFFFFFF,
    danger_fg: 0xFFFFFF,
    warning_fg: 0xFFFFFF,
};

/// Whether a platform appearance is one of the dark variants.
pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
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
        theme.colors.switch = c(p.line);
        theme.colors.switch_thumb = c(p.text);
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
        theme.radius = px(6.);
        theme.radius_lg = px(10.);
    });
}
