//! The window shell: rail navigation, status bar, refresh loop and hotkeys.

use super::Workbench;
use super::format::{command_example, counted, shell_path_example};
use super::platform;
use super::state::{AppearanceMode, InspectorTab, Notice, UpdateStatus, View};
use super::theme::{self, RADIUS_CONTROL};
use crate::notify::{self, Notifier};
use crate::scheduler::EngineHandle;
use crate::shell::ShellCatalog;
use crate::storage::Store;
use crate::update;
use crate::window_frame::Frame;
use chrono::{DateTime, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::{ActiveTheme, Icon, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

actions!(cronch, [NewRule, FocusSearch, CancelOrClear, SaveOrRun]);

// The macOS menu bar's commands, see `install_menus`.
#[cfg(target_os = "macos")]
actions!(
    cronch,
    [
        Quit,
        HideApp,
        HideOtherApps,
        ShowAllApps,
        CloseWindow,
        MinimizeWindow
    ]
);

/// The app icon shown at the top of the rail. Decoded once: GPUI caches the
/// image by its id, which hashes the bytes.
static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../assets/icon.png").to_vec(),
    ))
});

/// Install the window's keyboard shortcuts. `secondary` is Ctrl on Windows
/// and Linux, Cmd on macOS, so both spellings are registered explicitly.
pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let keys = [
        KeyBinding::new("cmd-n", NewRule, None),
        KeyBinding::new("cmd-f", FocusSearch, None),
        KeyBinding::new("escape", CancelOrClear, None),
        KeyBinding::new("cmd-enter", SaveOrRun, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", HideApp, None),
        KeyBinding::new("alt-cmd-h", HideOtherApps, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
    ];
    #[cfg(not(target_os = "macos"))]
    let keys = [
        KeyBinding::new("ctrl-n", NewRule, None),
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("escape", CancelOrClear, None),
        KeyBinding::new("ctrl-enter", SaveOrRun, None),
    ];
    cx.bind_keys(keys);
}

/// The menu bar every Mac app has, so Cmd+Q, Cmd+H and Cmd+W work and the
/// app menu isn't empty. Quit stops the schedules, like Quit in the menu-bar
/// icon's menu.
#[cfg(target_os = "macos")]
pub fn install_menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &HideOtherApps, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAllApps, cx| cx.unhide_other_apps());
    cx.set_menus(menus());
}

/// The app, Edit and Window menus. Edit's items act on the focused text field.
#[cfg(target_os = "macos")]
fn menus() -> Vec<Menu> {
    use gpui_kit::base::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    let app = crate::config::APP_NAME;
    vec![
        Menu::new(app).items([
            MenuItem::action(format!("Hide {app}"), HideApp),
            MenuItem::action("Hide Others", HideOtherApps),
            MenuItem::action("Show All", ShowAllApps),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {app}"), Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", MinimizeWindow),
            MenuItem::action("Close", CloseWindow),
        ]),
    ]
}

/// Where the window was, in the settings table.
const WINDOW_SETTING: &str = "window";

pub fn kept_window(store: &Store) -> Option<Frame> {
    let text = store.setting_get(WINDOW_SETTING).ok().flatten()?;
    serde_json::from_str(&text).ok()
}

fn keep_window(store: &Store, frame: Frame) -> anyhow::Result<()> {
    store.setting_set(WINDOW_SETTING, &serde_json::to_string(&frame)?)
}

/// What the tray, a second launch and a click on a notification ask of the
/// window, gathered between two looks of `main`'s loop. One the window can't
/// take waits for the next look instead of being dropped: a menu of the system
/// holds the window (Alt+Space, or a frame being dragged or sized on Windows),
/// or the window is still opening. The window is never gone while Cronch runs:
/// closing it hides it, and without a tray closing quits.
pub struct ShowRequest {
    show: bool,
    /// The tray's Add rule.
    add: bool,
    /// Where a notification click leads; the newest one wins.
    opens: notify::Opens,
    /// The log says once that a request waits, not on every look.
    waiting: bool,
}

impl Default for ShowRequest {
    fn default() -> Self {
        Self {
            show: false,
            add: false,
            opens: notify::Opens::Window,
            waiting: false,
        }
    }
}

impl ShowRequest {
    pub fn show(&mut self) {
        self.show = true;
    }

    pub fn add_rule(&mut self) {
        self.add = true;
    }

    /// A click on a notification. One that only brings the window back keeps
    /// the place an earlier click asked for.
    pub fn open(&mut self, target: notify::Opens) {
        self.show = true;
        if target != notify::Opens::Window {
            self.opens = target;
        }
    }

    pub fn is_pending(&self) -> bool {
        self.show || self.add
    }

    /// Show the window and do what was asked. Add rule goes before a
    /// notification's place. Once the window took it the request is cleared
    /// and the [`platform::Native`] window comes back for
    /// [`platform::restore`]; `None` keeps it for the next look.
    pub fn deliver(
        &mut self,
        handle: AnyWindowHandle,
        workbench: &Entity<Workbench>,
        cx: &mut impl AppContext,
    ) -> Option<platform::Native> {
        let (add, opens) = (self.add, self.opens);
        let taken = handle.update(cx, |_, window, cx| {
            platform::show_window(window, cx);
            workbench.update(cx, |workbench, cx| {
                if add {
                    workbench.start_new_rule(window, cx);
                } else {
                    match opens {
                        notify::Opens::Window => {}
                        notify::Opens::Rule(id) => workbench.show_rule_runs(id, cx),
                        notify::Opens::Settings => workbench.show_settings(window, cx),
                    }
                }
            });
            platform::native(window)
        });
        match taken {
            Ok(native) => {
                *self = Self::default();
                Some(native)
            }
            Err(e) => {
                if !self.waiting {
                    log::info!("the window is busy, so it shows once it is free: {e}");
                    self.waiting = true;
                }
                None
            }
        }
    }
}

impl Workbench {
    #[expect(
        clippy::too_many_arguments,
        reason = "the window owns every long-lived handle; main builds them once and hands them over"
    )]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Store,
        engine: EngineHandle,
        catalog: Arc<ShellCatalog>,
        data_dir: PathBuf,
        tray_ready: Arc<AtomicBool>,
        first_run: bool,
        notifier: Notifier,
        crash: Option<DateTime<Utc>>,
    ) -> Self {
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder("Search by name, command or status"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Rule name"));
        let command = cx.new(|cx| TextareaState::new(window, cx).placeholder(command_example()));
        let cron = cx.new(|cx| InputState::new(window, cx).placeholder("0 9 * * 1-5"));
        let interval = cx.new(|cx| InputState::new(window, cx).placeholder("5"));
        let once = cx.new(|cx| InputState::new(window, cx).placeholder("2030-01-01 09:00"));
        let shell_path = cx.new(|cx| InputState::new(window, cx).placeholder(shell_path_example()));
        let shell_args = cx.new(|cx| InputState::new(window, cx).placeholder("-c {cmd}"));
        let working_dir = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Leave empty to use your home folder")
        });
        let timeout = cx.new(|cx| InputState::new(window, cx).placeholder("300"));
        let env = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("KEY=VALUE\nHTTP_PROXY=http://proxy:3128")
        });
        let retention = cx.new(|cx| InputState::new(window, cx).placeholder("30"));

        // The search box filters the list live; every other field is read when
        // the form is saved, so it needs no subscription.
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();

        let rules = store.list_rules().unwrap_or_default();
        let selected = rules.first().map(|r| r.id);
        let runs = selected
            .and_then(|id| store.list_runs(id, 200).ok())
            .unwrap_or_default();
        let selected_run = runs.first().map(|r| r.id);
        let selected_run_full = selected_run.and_then(|id| store.get_run(id).ok().flatten());
        let history = store.list_recent_runs(300).unwrap_or_default();
        let history_selected = history.first().map(|r| r.run.id);
        let history_full = history_selected.and_then(|id| store.get_run(id).ok().flatten());

        let appearance = AppearanceMode::from_str_lossy(
            &store
                .setting_get("appearance")
                .ok()
                .flatten()
                .unwrap_or_default(),
        );
        let dark = appearance.is_dark(theme::is_dark(cx.window_appearance()));

        let tray = tray_ready;
        window.on_window_should_close(cx, move |window, cx| {
            if tray.load(Ordering::Relaxed) {
                platform::hide_window(window, cx);
                false
            } else {
                // No tray icon would mean no way back to a hidden window. The
                // quit stops the scheduler like every other way out (`main`).
                cx.quit();
                true
            }
        });

        cx.observe_window_bounds(window, |this, window, cx| this.window_moved(window, cx))
            .detach();
        cx.observe_window_display(window, |this, window, cx| this.window_moved(window, cx))
            .detach();

        let notifications = notify::enabled(&store);
        let update_auto = update::auto_check_enabled(&store);
        let mut this = Self {
            store,
            engine,
            catalog,
            data_dir,
            view: View::Rules,
            tab: InspectorTab::Setup,
            rules_sig: super::state::rules_sig(&rules),
            rules,
            selected,
            runs_sig: super::state::runs_sig(&runs),
            runs,
            selected_run,
            selected_run_full,
            history_sig: super::state::history_sig(&history),
            history,
            history_selected,
            history_full,
            draft: None,
            edit_error: None,
            confirm_delete: false,
            search,
            name,
            command,
            cron,
            interval,
            once,
            shell_path,
            shell_args,
            working_dir,
            timeout,
            env,
            retention,
            focus_handle: cx.focus_handle(),
            notice: None,
            paused: false,
            appearance,
            dark,
            autostart: crate::autostart::is_enabled(),
            first_run,
            settings_status: None,
            notifications,
            notifier,
            crash,
            update_auto,
            install: update::install_kind(),
            update_found: None,
            update_status: UpdateStatus::Idle,
            frame: None,
            moved: false,
        };
        this.paused = this.engine.is_paused();

        window.focus(&this.focus_handle, cx);

        // One-second refresh: live statuses, run history, notices and the
        // system theme. The window redraws only when something really changed.
        cx.spawn(
            async move |this: WeakEntity<Workbench>, cx: &mut AsyncApp| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1000))
                    .await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            },
        )
        .detach();

        this
    }

    fn window_moved(&mut self, window: &Window, cx: &App) {
        let frame = Frame::of(window, cx).or(self.frame);
        self.moved |= frame != self.frame;
        self.frame = frame;
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.moved)
            && let Some(frame) = self.frame
            && let Err(e) = keep_window(&self.store, frame)
        {
            log::warn!("the place of the window can't be kept: {e}");
        }
        let mut changed = false;

        if self
            .notice
            .as_ref()
            .is_some_and(|n| n.expired(Instant::now()))
        {
            self.notice = None;
            changed = true;
        }

        let paused = self.engine.is_paused();
        if paused != self.paused {
            self.paused = paused;
            changed = true;
        }

        let dark = self
            .appearance
            .is_dark(theme::is_dark(cx.window_appearance()));
        if dark != self.dark {
            theme::apply(cx, dark);
            self.dark = dark;
            changed = true;
        }

        changed |= self.refresh_rules();
        if self.view == View::Rules && self.tab == InspectorTab::Runs && self.draft.is_none() {
            changed |= self.refresh_runs();
        }
        if self.view == View::History {
            changed |= self.refresh_history();
        }

        if changed {
            cx.notify();
        }
    }

    /// Copy text to the clipboard and confirm it in the status bar.
    pub(crate) fn copy(&mut self, text: impl Into<String>, what: &str, cx: &mut Context<Self>) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.notice = Some(Notice::new(format!("{what} copied")));
        cx.notify();
    }

    pub(crate) fn open_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_delete = false;
        match view {
            View::Rules => self.view = View::Rules,
            View::History => {
                self.view = View::History;
                self.load_history();
            }
            View::Settings => {
                self.open_settings(window, cx);
                return;
            }
        }
        cx.notify();
    }

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = View::Rules;
        self.search.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn cancel_or_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_delete {
            self.cancel_delete(cx);
            return;
        }
        let value = self.search.read(cx).value().to_string();
        let search_focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        // Esc means "get me out of what I am in": the search box first, the
        // form second. Clearing a filled search that does not have focus is
        // still useful, so it takes precedence over an open form.
        if search_focused || (!value.is_empty() && self.draft.is_none()) {
            if !value.is_empty() {
                self.search
                    .update(cx, |state, cx| state.set_value("", window, cx));
                cx.notify();
            }
            return;
        }
        if self.draft.is_some() {
            self.cancel_edit(cx);
        }
    }

    fn save_or_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_some() {
            self.save_editor(window, cx);
        } else {
            self.run_now(cx);
        }
    }

    fn rail(&self, cx: &mut Context<Self>, theme: &Theme) -> AnyElement {
        let mut col = div()
            .w(px(60.))
            .h_full()
            .v_flex()
            .items_center()
            .pt_4()
            .pb_3()
            .gap_1()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border);

        col = col.child(img(LOGO.clone()).size(px(32.)));
        col = col.child(div().h(px(12.)));

        for (view, icon, label, id) in [
            (View::Rules, IconName::SquareTerminal, "Rules", "rail-rules"),
            (View::History, IconName::Clock, "History", "rail-history"),
            (
                View::Settings,
                IconName::Settings,
                "Settings",
                "rail-settings",
            ),
        ] {
            col = col.child(self.rail_item(
                id,
                icon,
                label,
                self.view == view,
                cx.listener(move |this, _, window, cx| this.open_view(view, window, cx)),
                theme,
            ));
        }

        col = col.child(div().flex_1());

        let paused = self.paused;
        col = col.child(self.rail_item(
            "rail-pause",
            if paused {
                IconName::Play
            } else {
                IconName::Pause
            },
            if paused { "Resume" } else { "Pause" },
            paused,
            cx.listener(|this, _, _, cx| {
                // The engine applies pause/resume on its own thread; record the
                // intended state now so the icon and the notice agree at once.
                let paused = !this.engine.is_paused();
                if paused {
                    this.engine.pause_all();
                } else {
                    this.engine.resume_all();
                }
                this.paused = paused;
                this.notice = Some(Notice::new(if paused {
                    "Schedules paused"
                } else {
                    "Schedules resumed"
                }));
                cx.notify();
            }),
            theme,
        ));

        col.into_any_element()
    }

    fn rail_item(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        active: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        theme: &Theme,
    ) -> AnyElement {
        let fg = if active {
            theme.primary
        } else {
            theme.muted_foreground
        };
        let hover = theme.list_hover;
        div()
            .debug_selector(move || id.into())
            .id(id)
            .w(px(44.))
            .h(px(46.))
            .v_flex()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .when(active, |el| el.bg(theme.primary.opacity(0.12)))
            .when(!active, |el| el.hover(move |el| el.bg(hover)))
            .on_click(on_click)
            .child(Icon::new(icon).size(px(17.)).text_color(fg))
            .child(
                div()
                    .text_size(px(10.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(label),
            )
            .into_any_element()
    }

    fn status_bar(&self, theme: &Theme) -> AnyElement {
        let notice = self
            .notice
            .as_ref()
            .filter(|n| !n.expired(Instant::now()))
            .map(|n| n.text.clone());
        let enabled = self.rules.iter().filter(|r| r.enabled).count();
        let left = notice.unwrap_or_else(|| {
            if self.rules.is_empty() {
                "No rules yet".to_string()
            } else {
                format!(
                    "{enabled} of {} active",
                    counted(self.rules.len(), "rule", "rules")
                )
            }
        });
        let hot = self.notice.is_some();

        div()
            .h(px(26.))
            .px_3()
            .h_flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .text_size(px(11.))
            .child(
                div()
                    .text_color(if hot {
                        theme.primary
                    } else {
                        theme.muted_foreground
                    })
                    .child(left),
            )
            .when(self.paused, |el| {
                el.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap_2()
                        .text_color(theme.warning)
                        .child(super::widgets::status_dot(theme.warning))
                        .child("Schedules paused"),
                )
            })
            .into_any_element()
    }
}

impl Focusable for Workbench {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let body = match self.view {
            View::Rules => self.rules_view(cx, &theme),
            View::History => self.history_view(cx, &theme),
            View::Settings => self.settings_view(cx, &theme),
        };

        // Actions are registered on the element tree, so they are re-attached
        // every frame; each handler reaches the view through a weak handle.
        let new_rule = cx.entity().downgrade();
        let focus_search = cx.entity().downgrade();
        let cancel_or_clear = cx.entity().downgrade();
        let save_or_run = cx.entity().downgrade();

        let root = div()
            .size_full()
            .v_flex()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .font_family(theme.font_family.clone())
            .track_focus(&self.focus_handle)
            .on_action(move |_: &NewRule, window, cx| {
                new_rule
                    .update(cx, |this, cx| this.start_new_rule(window, cx))
                    .ok();
            })
            .on_action(move |_: &FocusSearch, window, cx| {
                focus_search
                    .update(cx, |this, cx| this.focus_search(window, cx))
                    .ok();
            })
            .on_action(move |_: &CancelOrClear, window, cx| {
                cancel_or_clear
                    .update(cx, |this, cx| this.cancel_or_clear(window, cx))
                    .ok();
            })
            .on_action(move |_: &SaveOrRun, window, cx| {
                save_or_run
                    .update(cx, |this, cx| this.save_or_run(window, cx))
                    .ok();
            });
        // Cmd+W hides like the close button. On macOS the Dock icon brings the
        // window back even when the menu-bar icon is missing.
        #[cfg(target_os = "macos")]
        let root = root
            .on_action(|_: &CloseWindow, window, cx| platform::hide_window(window, cx))
            .on_action(|_: &MinimizeWindow, window, _| window.minimize_window());
        root.child(
            div()
                .flex_1()
                .min_h(px(0.))
                .h_flex()
                .child(self.rail(cx, &theme))
                .child(div().flex_1().min_w(px(0.)).h_full().child(body)),
        )
        .child(self.status_bar(&theme))
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::{CloseWindow, HideApp, Quit, menus};
    use gpui_kit::{Action as _, Menu, MenuItem};

    fn action_names(menu: &Menu) -> Vec<&'static str> {
        menu.items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { action, .. } => Some(action.name()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_mac_menus_quit_hide_and_close() {
        let menus = menus();
        let titles: Vec<_> = menus.iter().map(|m| m.name.to_string()).collect();
        assert_eq!(titles, [crate::config::APP_NAME, "Edit", "Window"]);
        for action in [Quit.name(), HideApp.name()] {
            assert!(action_names(&menus[0]).contains(&action), "{action}");
        }
        assert!(action_names(&menus[2]).contains(&CloseWindow.name()));
    }
}

#[cfg(test)]
mod window_place_tests {
    use super::{Frame, Store, WINDOW_SETTING, keep_window, kept_window};
    use crate::window_frame::Fills;

    #[test]
    fn the_place_of_the_window_is_kept_for_the_next_start() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(kept_window(&store), None, "the first start");
        let frame = Frame {
            x: -1720.5,
            y: 40.,
            width: 1180.,
            height: 780.,
            fills: Fills::Desktop,
            monitor: Some(u64::MAX),
        };
        keep_window(&store, frame).unwrap();
        assert_eq!(kept_window(&store), Some(frame));
        store.setting_set(WINDOW_SETTING, "{ damaged").unwrap();
        assert_eq!(kept_window(&store), None);
    }
}
