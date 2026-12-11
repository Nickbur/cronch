//! System-tray icon and context menu.

use anyhow::Result;
use std::cell::Cell;
use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

pub struct Tray {
    tray: TrayIcon,
    item_toggle: MenuItem,
    pub id_add: MenuId,
    pub id_open: MenuId,
    pub id_toggle: MenuId,
    pub id_quit: MenuId,
    /// Last applied paused state and failing-rule count, so the icon, menu and
    /// tooltip only change when one of them does.
    paused: Cell<bool>,
    failing: Cell<usize>,
}

impl Tray {
    pub fn build() -> Result<Tray> {
        let add = MenuItem::new("Add rule...", true, None);
        let open = MenuItem::new("Open Cronch", true, None);
        let toggle = MenuItem::new("Pause all", true, None);
        let quit = MenuItem::new("Quit", true, None);

        let menu = Menu::new();
        menu.append(&add)?;
        menu.append(&open)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&toggle)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit)?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(tooltip(false, 0))
            .with_icon(crate::icon::make_icon(true, false))
            .with_menu_on_left_click(false)
            .build()?;

        Ok(Tray {
            id_add: add.id().clone(),
            id_open: open.id().clone(),
            id_toggle: toggle.id().clone(),
            id_quit: quit.id().clone(),
            item_toggle: toggle,
            paused: Cell::new(false),
            failing: Cell::new(0),
            tray,
        })
    }

    /// Reflect the paused state and the failing rules on the tray icon, its
    /// tooltip and the menu label. No-op unless something changed (the icon is
    /// expensive to rebuild).
    pub fn set_state(&self, paused: bool, failing: usize) {
        if self.paused.get() == paused && self.failing.get() == failing {
            return;
        }
        if self.paused.get() != paused {
            self.item_toggle
                .set_text(if paused { "Resume all" } else { "Pause all" });
        }
        if self.paused.get() != paused || (self.failing.get() > 0) != (failing > 0) {
            let _ = self
                .tray
                .set_icon(Some(crate::icon::make_icon(!paused, failing > 0)));
        }
        self.paused.set(paused);
        self.failing.set(failing);
        let _ = self.tray.set_tooltip(Some(tooltip(paused, failing)));
    }
}

/// "Cronch", then what needs attention: everything paused, failing rules.
fn tooltip(paused: bool, failing: usize) -> String {
    let mut parts = Vec::new();
    if paused {
        parts.push("paused".to_string());
    }
    if failing > 0 {
        parts.push(format!(
            "{} failing",
            crate::ui::format::counted(failing, "rule", "rules")
        ));
    }
    if parts.is_empty() {
        "Cronch".into()
    } else {
        format!("Cronch: {}", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::tooltip;

    #[test]
    fn the_tooltip_names_what_needs_attention() {
        assert_eq!(tooltip(false, 0), "Cronch");
        assert_eq!(tooltip(true, 0), "Cronch: paused");
        assert_eq!(tooltip(false, 1), "Cronch: 1 rule failing");
        assert_eq!(tooltip(true, 3), "Cronch: paused, 3 rules failing");
    }
}
