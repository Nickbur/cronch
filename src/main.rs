#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod envres;
mod executor;
mod icon;
mod model;
mod notify;
mod reopen;
mod scheduler;
mod shell;
mod storage;
mod tray;
mod ui;
mod update;
mod window_frame;

use anyhow::Result;
use gpui_kit::assets::AllAssets;
use gpui_kit::*;
use std::cell::RefCell;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tray_icon::TrayIconEvent;
use tray_icon::menu::MenuEvent;
use ui::state::AppearanceMode;
use ui::{Workbench, app, platform, theme};
use window_frame::Opening;

/// The log file is rotated (one previous file kept) once it passes this size.
const LOG_ROTATE_BYTES: u64 = 1024 * 1024;

/// How often the tray re-reads how many rules are failing, the same cadence
/// as the window's refresh.
const FAILING_REFRESH: Duration = Duration::from_secs(1);

/// Asks a running Cronch to quit and waits for it to exit: the installer and
/// the uninstaller run it before they replace or remove the executable.
const QUIT_ARG: &str = "--quit";

/// How long `--quit` waits. Quitting stops the jobs still running and closes
/// their history rows, which can take a few seconds.
const QUIT_WAIT: Duration = Duration::from_secs(20);

/// The opened window and its workbench view, shared with the tray task so a
/// tray click or a second launch can bring the window back.
type WindowSlot = Rc<RefCell<Option<(AnyWindowHandle, Entity<Workbench>)>>>;

/// Append-only log file that rotates itself to `<name>.1` once it passes
/// [`LOG_ROTATE_BYTES`], so even a long-running instance stays bounded.
struct RotatingLog {
    path: PathBuf,
    file: Option<File>,
    written: u64,
}

impl RotatingLog {
    fn open(path: PathBuf) -> std::io::Result<RotatingLog> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata()?.len();
        Ok(RotatingLog {
            path,
            file: Some(file),
            written,
        })
    }

    fn rotate(&mut self) {
        // Close first: Windows cannot rename a file that is still open.
        self.file = None;
        let _ = std::fs::rename(&self.path, self.path.with_extension("log.1"));
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.written = self
            .file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
    }
}

impl Write for RotatingLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.written >= LOG_ROTATE_BYTES {
            self.rotate();
        }
        match &mut self.file {
            Some(f) => {
                let n = f.write(buf)?;
                self.written += n as u64;
                Ok(n)
            }
            // Logging must never take the app down: drop the line instead.
            None => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.file {
            Some(f) => f.flush(),
            None => Ok(()),
        }
    }
}

/// Debug builds log to the console. Release builds have no console (Windows)
/// or a detached one (started at login), so they log to `cronch.log` in the
/// data folder, keeping the previous file as `cronch.log.1`.
fn init_logging(data_dir: &Path) {
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    if !cfg!(debug_assertions) {
        let path = config::log_path(data_dir);
        match RotatingLog::open(path.clone()) {
            Ok(log) => {
                builder.target(env_logger::Target::Pipe(Box::new(log)));
            }
            Err(e) => eprintln!("cronch: cannot open log file {}: {e}", path.display()),
        }
    }
    builder.init();
    // Release builds abort on panic; record why before the process dies, and
    // leave the marker the next start reports the crash from. A debug build
    // can survive a panic on another thread, so it leaves no marker.
    let marker = config::crash_marker_path(data_dir);
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        if cfg!(panic = "abort") {
            notify::mark_crash(&marker);
        }
        default_hook(info);
    }));
}

/// Polls the single-instance lock until the running Cronch has released it,
/// that is, until the process has exited. False when `timeout` runs out first.
fn wait_for_exit(instance_id: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(probe) = single_instance::SingleInstance::new(instance_id)
            && probe.is_single()
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() -> Result<()> {
    let dirs = config::project_dirs()?;
    let data_dir = config::data_dir(&dirs)?;
    let minimized = std::env::args().any(|a| a == autostart::MINIMIZED_ARG);
    let quit = std::env::args().any(|a| a == QUIT_ARG);
    let show_request = config::show_request_path(&data_dir);
    let quit_request = config::quit_request_path(&data_dir);

    // Only one Cronch at a time. A second launch by the user asks the running
    // instance to show its window (a duplicate login launch stays silent);
    // `--quit` asks it to quit and waits until it has.
    let instance_id = config::single_instance_id(&data_dir);
    let instance = single_instance::SingleInstance::new(&instance_id)?;
    if !instance.is_single() {
        if quit {
            std::fs::write(&quit_request, b"")?;
            drop(instance);
            if !wait_for_exit(&instance_id, QUIT_WAIT) {
                anyhow::bail!("Cronch did not quit within {}s", QUIT_WAIT.as_secs());
            }
        } else if !minimized {
            let _ = std::fs::write(&show_request, b"");
        }
        return Ok(());
    }
    if quit {
        // Nothing is running, so there is nothing to quit.
        return Ok(());
    }
    // Requests left from before this instance started are stale.
    let _ = std::fs::remove_file(&show_request);
    let _ = std::fs::remove_file(&quit_request);

    init_logging(&data_dir);
    let crashed = notify::take_crash(&config::crash_marker_path(&data_dir));
    if let Some(at) = crashed {
        log::warn!("the previous session crashed at {at}");
    }

    let store = storage::Store::open(&config::db_path(&data_dir))?;
    // A previous quit/crash may have left runs open and rules stuck as
    // "Running"; nothing is running at startup, so close those out.
    if let Ok(n) = store.reconcile_orphaned_runs()
        && n > 0
    {
        log::info!("reconciled {n} orphaned run records");
    }
    let base_env = Arc::new(envres::BaseEnv::resolve());
    let catalog = Arc::new(shell::ShellCatalog::detect(&base_env));
    log::info!(
        "detected shells: {:?}",
        catalog.shells.iter().map(|s| &s.key).collect::<Vec<_>>()
    );

    // First run: enable login autostart by default (disclosed in the UI banner).
    // Mark the setup as done immediately so a later launch never re-enables
    // autostart against the user's wishes (e.g. after they turned it off).
    // A copy opened from its disk image can't be a login item, so the first
    // run waits for a start from where the app is installed.
    let read_only = autostart::runs_from_read_only_place();
    if read_only {
        log::info!(
            "running from a disk image or a temporary copy; the first-run setup waits for a start from Applications"
        );
    }
    let first_run = store.setting_get("first_run_seen")?.is_none() && !read_only;
    if first_run {
        if config::AUTOSTART_ON_FIRST_RUN {
            if let Err(e) = autostart::enable() {
                log::warn!("could not enable autostart on first run: {e}");
            }
        } else {
            log::info!("dev build: launch at login is not turned on automatically");
        }
        let _ = store.setting_set("first_run_seen", "1");
        let _ = store.setting_set("history_retention_days", "30");
    }
    let show_banner = first_run && config::AUTOSTART_ON_FIRST_RUN;

    // A click on a notification arrives here with what it opens.
    notify::register(&data_dir);
    let (clicks_tx, clicks) = std::sync::mpsc::channel();
    #[cfg(target_os = "macos")]
    let response_clicks = clicks_tx.clone();
    let notifier = notify::Notifier::new(clicks_tx);
    if let Some(at) = crashed
        && notify::enabled(&store)
    {
        notifier.show(
            &notify::crash_message(&ui::format::fmt_datetime(at)),
            notify::Opens::Window,
        );
    }

    // The daily update check. It asks GitHub only while its switch in
    // Settings is on, which is off until the user turns it on.
    {
        let store = store.clone();
        let notifier = notifier.clone();
        std::thread::Builder::new()
            .name("cronch-updates".into())
            .spawn(move || update::run_auto_checks(store, notifier))?;
    }

    // Scheduler engine on its own thread with a tokio runtime.
    let (handle_tx, handle_rx) = std::sync::mpsc::channel();
    let engine_thread = {
        let store = store.clone();
        let catalog = catalog.clone();
        let base_env = base_env.clone();
        let notifier = notifier.clone();
        std::thread::Builder::new()
            .name("cronch-engine".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("build tokio runtime");
                rt.block_on(async move {
                    let (handle, fut) = scheduler::create(store, catalog, base_env, notifier);
                    let _ = handle_tx.send(handle);
                    fut.await;
                });
                // Bounded, unlike dropping the runtime: on Windows a pipe still
                // held by a job's background process keeps a blocking read
                // thread busy, and an unbounded wait would hang quitting.
                rt.shutdown_timeout(Duration::from_secs(2));
            })?
    };
    let engine = handle_rx.recv().expect("receive engine handle");
    engine.startup_load();

    let appearance = AppearanceMode::from_str_lossy(
        &store
            .setting_get("appearance")
            .ok()
            .flatten()
            .unwrap_or_default(),
    );

    let window = app::kept_window(&store);
    let ui_store = store.clone();
    let ui_engine = engine.clone();
    let ui_catalog = catalog.clone();
    let ui_dir = data_dir.clone();
    let tray_engine = engine.clone();
    let tray_store = store.clone();
    let ui_request = show_request.clone();
    let ui_quit_request = quit_request.clone();

    gpui_kit::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.set_quit_mode(QuitMode::Explicit);
            // GPUI keeps one handler for clicks on notifications, and the
            // component library installs its own in `init`. Cronch posts none
            // of the library's notifications, so it takes the handler over.
            #[cfg(target_os = "macos")]
            cx.on_system_notification_response(move |response, _| {
                if let Some(opens) = notify::opens_from_tag(&response.tag) {
                    let _ = response_clicks.send(opens);
                }
            });
            app::bind_keys(cx);
            #[cfg(target_os = "macos")]
            app::install_menus(cx);
            theme::set_chrome(cx, appearance);
            theme::apply(
                cx,
                appearance.is_dark(theme::is_dark(cx.window_appearance())),
            );

            // The tray icon owns the main-thread message loop, so it is created
            // here, once the application event loop is running.
            let tray_ready = Arc::new(AtomicBool::new(false));
            let tray = match tray::Tray::build() {
                Ok(tray) => {
                    tray_ready.store(true, Ordering::Relaxed);
                    Some(tray)
                }
                Err(e) => {
                    log::error!("cannot create the tray icon: {e}");
                    None
                }
            };

            let window_handle: WindowSlot = Rc::new(RefCell::new(None));
            let opening = Opening::new(window, size(px(1180.), px(780.)), cx);
            let options = WindowOptions {
                window_bounds: Some(opening.bounds),
                display_id: opening.display,
                window_min_size: Some(size(px(940.), px(600.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(config::APP_NAME.into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                // Started at login: stay hidden in the tray. The first run
                // shows the window so the autostart banner gets read, and
                // without a tray the window is the only way in.
                show: !minimized || show_banner || tray.is_none(),
                ..Default::default()
            };

            let handle_slot = window_handle.clone();
            let task = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| {
                    Workbench::new(
                        window,
                        cx,
                        ui_store,
                        ui_engine,
                        ui_catalog,
                        ui_dir,
                        tray_ready,
                        show_banner,
                        notifier,
                        crashed,
                    )
                })
            });
            cx.spawn(async move |cx: &mut AsyncApp| match task.await {
                Ok((handle, view)) => *handle_slot.borrow_mut() = Some((handle, view)),
                Err(e) => {
                    log::error!("cannot open the window: {e}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();

            // Tray menu, tray clicks, a second launch asking for the window,
            // `cronch --quit`, a click on a notification, and on macOS the
            // "reopen" Apple event and the notifications waiting to be posted,
            // all polled on the main thread. The icon and its tooltip are
            // only touched when the paused state or the failing count changes.
            let handle_slot = window_handle.clone();
            let request = ui_request;
            let quit_request = ui_quit_request;
            cx.spawn(async move |cx: &mut AsyncApp| {
                let mut started = false;
                let mut failing = 0;
                #[cfg(windows)]
                let mut title_bar = None;
                let mut failing_read = Instant::now() - FAILING_REFRESH;
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    if !started {
                        // AppKit registers its default reopen handler while
                        // launching; ours has to replace it once the loop runs.
                        started = true;
                        reopen::install();
                    }

                    #[cfg(target_os = "macos")]
                    for (message, opens) in notify::take_pending() {
                        cx.update(|cx| {
                            cx.show_system_notification(SystemNotification {
                                tag: notify::tag(opens).into(),
                                title: message.title.into(),
                                body: message.body.into(),
                                actions: Vec::new(),
                            })
                        });
                    }

                    let mut show = std::fs::remove_file(&request).is_ok();
                    if reopen::take_request() {
                        log::info!("Cronch was opened again; showing the window");
                        show = true;
                    }
                    let mut opens = notify::Opens::Window;
                    while let Ok(target) = clicks.try_recv() {
                        show = true;
                        if target != notify::Opens::Window {
                            opens = target;
                        }
                    }
                    let mut add = false;
                    let mut toggle = false;
                    let mut quit = std::fs::remove_file(&quit_request).is_ok();
                    if quit {
                        log::info!("asked to quit by `cronch --quit`");
                    }
                    if let Some(tray) = &tray {
                        while let Ok(event) = MenuEvent::receiver().try_recv() {
                            let id = event.id();
                            if id == &tray.id_add {
                                add = true;
                            } else if id == &tray.id_open {
                                show = true;
                            } else if id == &tray.id_toggle {
                                toggle = true;
                            } else if id == &tray.id_quit {
                                quit = true;
                            }
                        }
                        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                            // Only left-clicks; right-click opens the menu.
                            if let TrayIconEvent::Click { button, .. } = event
                                && button == tray_icon::MouseButton::Left
                            {
                                show = true;
                            }
                        }
                    }

                    if toggle {
                        if tray_engine.is_paused() {
                            tray_engine.resume_all();
                        } else {
                            tray_engine.pause_all();
                        }
                    }

                    if (show || add)
                        && let Some((handle, workbench)) = handle_slot.borrow().clone()
                    {
                        let result = handle.update(cx, |_, window, cx| {
                            platform::show_window(window, cx);
                            if add {
                                workbench.update(cx, |workbench, cx| {
                                    workbench.start_new_rule(window, cx)
                                });
                            } else {
                                match opens {
                                    notify::Opens::Window => {}
                                    notify::Opens::Rule(id) => workbench
                                        .update(cx, |workbench, cx| {
                                            workbench.show_rule_runs(id, cx)
                                        }),
                                    notify::Opens::Settings => workbench
                                        .update(cx, |workbench, cx| {
                                            workbench.show_settings(window, cx)
                                        }),
                                }
                            }
                            platform::native(window)
                        });
                        match result {
                            Ok(native) => platform::restore(native),
                            Err(e) => log::warn!("cannot show the window: {e}"),
                        }
                    }

                    // GPUI paints the Windows title bar in the system theme;
                    // a Cronch pinned to the other theme repaints it in its own.
                    #[cfg(windows)]
                    if let Some((handle, workbench)) = handle_slot.borrow().clone()
                        && let Ok((native, dark, system_dark)) =
                            handle.update(cx, |_, window, cx| {
                                (
                                    platform::native(window),
                                    workbench.read(cx).dark,
                                    theme::is_dark(cx.window_appearance()),
                                )
                            })
                        && let Some(paint_dark) =
                            theme::title_bar_change(dark, system_dark, title_bar)
                    {
                        platform::set_title_bar_dark(native, paint_dark);
                        title_bar = Some((dark, system_dark));
                    }

                    if let Some(tray) = &tray {
                        if failing_read.elapsed() >= FAILING_REFRESH {
                            failing_read = Instant::now();
                            match tray_store.failing_rule_count() {
                                Ok(n) => failing = n,
                                Err(e) => log::warn!("cannot count failing rules: {e}"),
                            }
                        }
                        tray.set_state(tray_engine.is_paused(), failing);
                    }
                    if quit {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                }
            })
            .detach();
        });

    // Stop the engine and wait for it: it broadcasts a shutdown to in-flight
    // jobs (killing their process groups) and closes their run rows before the
    // process exits, so quitting leaves nothing running behind.
    engine.shutdown();
    let _ = engine_thread.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{LOG_ROTATE_BYTES, RotatingLog, wait_for_exit};
    use std::io::Write;
    use std::time::Duration;

    /// A lock id of its own per test, so tests never meet a real Cronch.
    fn test_instance_id(name: &str) -> String {
        let id = format!("net.burakov.cronch-test-{name}-{}", std::process::id());
        if cfg!(target_os = "macos") {
            std::env::temp_dir().join(id).to_string_lossy().into_owned()
        } else {
            id
        }
    }

    #[test]
    fn quit_waits_until_the_running_instance_lets_go() {
        let id = test_instance_id("exit");
        let running = single_instance::SingleInstance::new(&id).unwrap();
        assert!(running.is_single());
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(running);
        });
        assert!(wait_for_exit(&id, Duration::from_secs(5)));
        releaser.join().unwrap();
    }

    #[test]
    fn quit_gives_up_on_an_instance_that_stays() {
        let id = test_instance_id("stays");
        let running = single_instance::SingleInstance::new(&id).unwrap();
        assert!(running.is_single());
        assert!(!wait_for_exit(&id, Duration::from_millis(300)));
        drop(running);
    }

    #[test]
    fn log_file_rotates_while_running() {
        let dir = std::env::temp_dir().join(format!("cronch-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cronch.log");
        let mut log = RotatingLog::open(path.clone()).unwrap();
        let line = [b'x'; 1024];
        for _ in 0..(LOG_ROTATE_BYTES / 1024 + 10) {
            log.write_all(&line).unwrap();
        }
        log.flush().unwrap();
        let rotated = std::fs::metadata(path.with_extension("log.1"))
            .unwrap()
            .len();
        let current = std::fs::metadata(&path).unwrap().len();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(rotated >= LOG_ROTATE_BYTES, "the full file moved aside");
        assert!(
            current < LOG_ROTATE_BYTES,
            "writing continues in a fresh file"
        );
    }
}
