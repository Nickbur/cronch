//! The window off screen: GPUI's test platform opens the real workbench over a
//! database of its own, with the scheduler running on its own thread as in the
//! app, and the tests press its buttons where they are drawn and read what the
//! window holds and what the database recorded. The system's file dialogs,
//! the tray and the update feed have no place here: notifications are
//! recorded, and no test opens a dialog or asks GitHub.

use super::Workbench;
use super::app::ShowRequest;
use crate::envres::BaseEnv;
use crate::model::{Rule, Schedule, ShellKind};
use crate::notify::{Message, Notifier};
use crate::scheduler::EngineThread;
use crate::shell::ShellCatalog;
use crate::storage::Store;
use gpui_kit::base::Root;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Context, Entity, Modifiers, Pixels, TestAppContext,
    VisualTestContext, px, size,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

mod app;
mod history;
mod rules;
mod settings;

/// The login environment, read once for every window: the jobs run with it.
static BASE_ENV: LazyLock<Arc<BaseEnv>> = LazyLock::new(|| Arc::new(BaseEnv::resolve()));

/// Every window gets a data folder of its own.
static WINDOWS: AtomicUsize = AtomicUsize::new(0);

/// A command that prints `hello` and succeeds.
const ECHO: &str = if cfg!(windows) {
    "cmd /C echo hello"
} else {
    "echo hello"
};

/// A command that fails with exit code 3.
const FAIL: &str = if cfg!(windows) {
    "cmd /C exit 3"
} else {
    "sh -c 'exit 3'"
};

/// A command that runs for a minute unless it is stopped.
const LONG: &str = if cfg!(windows) {
    "cmd /C \"ping -n 60 127.0.0.1 >NUL\""
} else {
    "sh -c 'sleep 60'"
};

/// A rule run directly, once an hour, so nothing fires on its own during a
/// test unless it says so.
fn rule(name: &str, command: &str) -> Rule {
    Rule::new(
        name.into(),
        command.into(),
        ShellKind::Direct,
        Schedule::Interval { seconds: 3600 },
    )
}

struct Window {
    workbench: Entity<Workbench>,
    /// What `main` updates the window through.
    handle: AnyWindowHandle,
    cx: VisualTestContext,
    app: TestAppContext,
    store: Store,
    engine: EngineThread,
    /// The notifications the app showed.
    shown: Arc<Mutex<Vec<Message>>>,
    data: PathBuf,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.engine.stop();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

impl Window {
    /// The window over a new database holding `rules`.
    fn open(rules: &[Rule]) -> Window {
        Window::open_with(rules, |_| {})
    }

    /// The same, after `seed` filled the database in further (runs,
    /// settings) before the app starts.
    fn open_with(rules: &[Rule], seed: impl FnOnce(&Store)) -> Window {
        let data = std::env::temp_dir().join(format!(
            "cronch-window-{}-{}",
            std::process::id(),
            WINDOWS.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let store = Store::open(&crate::config::db_path(&data)).unwrap();
        for rule in rules {
            store.upsert_rule(rule).unwrap();
        }
        seed(&store);

        let env = BASE_ENV.clone();
        let catalog = Arc::new(ShellCatalog::detect(&env));
        let (notifier, shown) = Notifier::recording();
        let engine = EngineThread::spawn(store.clone(), catalog.clone(), env, notifier.clone())
            .expect("the scheduler starts");
        engine.handle.startup_load();

        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_kit::init(cx);
            super::app::bind_keys(cx);
            super::theme::apply(cx, false);
        });
        let built = std::rc::Rc::new(std::cell::RefCell::new(None));
        let slot = built.clone();
        let (window_store, handle, dir) = (store.clone(), engine.handle.clone(), data.clone());
        let window = app.add_window(move |window, cx| {
            let workbench = cx.new(|cx| {
                Workbench::new(
                    window,
                    cx,
                    window_store,
                    handle,
                    catalog,
                    dir,
                    Arc::new(AtomicBool::new(true)),
                    false,
                    notifier,
                    None,
                )
            });
            *slot.borrow_mut() = Some(workbench.clone());
            Root::new(workbench, window, cx)
        });
        let cx = VisualTestContext::from_window(*window, &app);
        cx.simulate_resize(size(px(1180.), px(780.)));
        let workbench = built.borrow_mut().take().unwrap();
        let mut window = Window {
            workbench,
            handle: *window,
            cx,
            app,
            store,
            engine,
            shown,
            data,
        };
        window.settle();
        window
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.workbench.update(&mut self.cx, |_, cx| cx.notify());
        self.cx.run_until_parked();
    }

    /// Let the window's clock go on: its one-second refresh runs.
    fn wait(&mut self, milliseconds: u64) {
        self.cx
            .executor()
            .advance_clock(Duration::from_millis(milliseconds));
        self.settle();
    }

    /// One refresh of the window, as every second in the app.
    fn tick(&mut self) {
        self.wait(1000);
    }

    /// Wait (real time, up to 10 s) until `done` holds: the scheduler works on
    /// its own thread. The window refreshes on every look.
    fn wait_for(&mut self, what: &str, mut done: impl FnMut(&mut Window) -> bool) {
        let started = Instant::now();
        loop {
            self.tick();
            if done(self) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "waited too long for {what}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&Workbench) -> R) -> R {
        self.workbench.read_with(&self.cx, |this, _| read(this))
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workbench, &mut gpui_kit::Window, &mut Context<Workbench>) -> R,
    ) -> R {
        let result = self.workbench.update_in(&mut self.cx, update);
        self.settle();
        result
    }

    /// One look of `main`'s loop: what the tray, a second launch or a
    /// notification asked goes to the window. `false` when it couldn't take it.
    fn look(&mut self, asked: &mut ShowRequest) -> bool {
        let workbench = self.workbench.clone();
        let taken = asked
            .deliver(self.handle, &workbench, &mut self.cx)
            .is_some();
        self.settle();
        taken
    }

    /// The same look while something holds the window, as a menu of the
    /// system does: it runs inside the window's own update, so the window
    /// can't be updated.
    fn look_while_held(&mut self, asked: &mut ShowRequest) -> bool {
        let (handle, workbench) = (self.handle, self.workbench.clone());
        self.update(|_, _, cx| asked.deliver(handle, &workbench, cx).is_some())
    }

    /// Where an element with this id is drawn.
    fn place(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    }

    fn is_drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    /// What the pointer looks like over an element: an arrow when nobody says.
    fn pointer(&mut self, selector: &'static str) -> String {
        let at = self.place(selector).center();
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.settle();
        let state = self.app.read(gpui_kit::App::debug_state);
        state["windows"][0]["cursor_style"]
            .as_str()
            .unwrap_or("Arrow")
            .to_string()
    }

    fn click(&mut self, selector: &'static str) {
        let at = self.place(selector).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    /// Press keys, written as on Windows (`ctrl-n`, `escape`): Ctrl is Cmd on
    /// macOS.
    fn keys(&mut self, keys: &str) {
        let keys = if cfg!(target_os = "macos") {
            keys.replace("ctrl-", "cmd-")
        } else {
            keys.to_string()
        };
        self.cx.simulate_keystrokes(&keys);
        self.settle();
    }

    fn type_in(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.settle();
    }

    /// The status bar's passing message, empty when there is none.
    fn notice(&mut self) -> String {
        self.read(|this| {
            this.notice
                .as_ref()
                .map(|notice| notice.text.clone())
                .unwrap_or_default()
        })
    }

    /// The titles of the notifications shown so far.
    fn notifications(&self) -> Vec<String> {
        self.shown
            .lock()
            .unwrap()
            .iter()
            .map(|message| message.title.clone())
            .collect()
    }
}
