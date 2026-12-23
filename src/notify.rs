//! Desktop notifications: a rule's runs, as its notify setting asks, and
//! Cronch's own notice after a crash. A click on a rule's notification brings
//! the window back on that rule.

use crate::executor::Outcome;
use crate::model::{LastStatus, NotifyPolicy, Rule};
use crate::storage::Store;
use chrono::{DateTime, Utc};
use std::path::Path;
use std::sync::mpsc::Sender;
use uuid::Uuid;

/// Settings key of the switch that silences every rule: "0" is off, and a
/// missing value is on.
pub const ENABLED_SETTING: &str = "notifications";

/// Longest stretch of a job's output a notification quotes. Windows cuts a
/// toast's text at about two lines anyway.
const QUOTE_CHARS: usize = 140;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub body: String,
}

/// Whether the Settings switch lets notifications through.
pub fn enabled(store: &Store) -> bool {
    store.setting_get(ENABLED_SETTING).ok().flatten().as_deref() != Some("0")
}

/// What a finished run tells the user, if anything. `failed_before` is the
/// outcome of the rule's previous finished run, `None` when it has none.
/// Skipped and cancelled runs never notify: nothing ran, or the user stopped it.
pub fn run_message(
    rule: &Rule,
    failed_before: Option<bool>,
    status: LastStatus,
    outcome: &Outcome,
) -> Option<Message> {
    let failed = match status {
        LastStatus::Success => false,
        LastStatus::Failed | LastStatus::TimedOut => true,
        _ => return None,
    };
    let after_failure = failed_before == Some(true);
    let tell = match rule.notify {
        NotifyPolicy::Off => false,
        NotifyPolicy::EveryRun => true,
        // Only a change: the first failure, then the first success after it.
        NotifyPolicy::OnFailure => failed != after_failure,
    };
    if !tell {
        return None;
    }
    let name = &rule.name;
    Some(match status {
        LastStatus::TimedOut => Message {
            title: format!("{name} timed out"),
            body: "Cronch stopped it when its timeout ran out.".into(),
        },
        LastStatus::Failed => Message {
            title: format!("{name} failed"),
            body: failure_body(outcome),
        },
        _ if after_failure => Message {
            title: format!("{name} works again"),
            body: "The last run finished with exit code 0.".into(),
        },
        _ => Message {
            title: format!("{name} finished"),
            body: last_line(&outcome.stdout).unwrap_or_else(|| "Exit code 0.".into()),
        },
    })
}

/// The exit code and the last line the job printed, which is where most tools
/// put the error.
fn failure_body(outcome: &Outcome) -> String {
    let line = last_line(&outcome.stderr).or_else(|| last_line(&outcome.stdout));
    match (outcome.exit_code, line) {
        (Some(code), Some(line)) => format!("Exit code {code}: {line}"),
        (Some(code), None) => format!("Exit code {code}."),
        (None, Some(line)) => line,
        (None, None) => "It ended without an exit code.".into(),
    }
}

/// The last non-blank line of `text`, cut to [`QUOTE_CHARS`].
fn last_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    if line.chars().count() <= QUOTE_CHARS {
        return Some(line.to_string());
    }
    let cut: String = line.chars().take(QUOTE_CHARS).collect();
    Some(format!("{}...", cut.trim_end()))
}

/// The notice after a crash, for the notification and the window alike.
/// `stopped` is the crash time as the window formats times.
pub fn crash_message(stopped: &str) -> Message {
    Message {
        title: "Cronch quit unexpectedly".into(),
        body: format!(
            "It stopped at {stopped}, and rules didn't run until it started again. cronch.log in the data folder has the details."
        ),
    }
}

/// Remember when Cronch went down. Called from the panic hook, right before
/// the process ends.
pub fn mark_crash(marker: &Path) {
    let _ = std::fs::write(marker, Utc::now().to_rfc3339());
}

/// The crash the previous session left a marker for, if any. The marker is
/// removed, so the notice shows once. Quitting, signing out and shutting the
/// computer down leave no marker.
pub fn take_crash(marker: &Path) -> Option<DateTime<Utc>> {
    let text = std::fs::read_to_string(marker).ok()?;
    if let Err(e) = std::fs::remove_file(marker) {
        log::warn!("cannot remove {}: {e}", marker.display());
    }
    DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Make the system show Cronch's name and icon on its notifications.
pub fn register(data_dir: &Path) {
    if let Err(e) = platform::register(data_dir) {
        log::warn!("cannot register for notifications: {e}");
    }
}

/// What a click on a notification opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The window as it was: Cronch's own notices.
    Window,
    /// That rule's Runs tab.
    Rule(Uuid),
    /// Settings, where an update is installed.
    Settings,
}

#[cfg(any(target_os = "macos", test))]
const TAG_WINDOW: &str = "cronch-window";
#[cfg(any(target_os = "macos", test))]
const TAG_SETTINGS: &str = "cronch-settings";
#[cfg(any(target_os = "macos", test))]
const TAG_RULE: &str = "cronch-rule-";

/// The tag a notification is posted under, which tells what a click on it
/// opens. A newer notification with the same tag replaces the older one, so
/// each rule keeps one notification in Notification Center.
#[cfg(any(target_os = "macos", test))]
pub fn tag(opens: Opens) -> String {
    match opens {
        Opens::Window => TAG_WINDOW.into(),
        Opens::Settings => TAG_SETTINGS.into(),
        Opens::Rule(id) => format!("{TAG_RULE}{id}"),
    }
}

/// What a click on the notification with `tag` opens; `None` for a tag
/// Cronch didn't post.
#[cfg(any(target_os = "macos", test))]
pub fn opens_from_tag(tag: &str) -> Option<Opens> {
    match tag {
        TAG_WINDOW => Some(Opens::Window),
        TAG_SETTINGS => Some(Opens::Settings),
        _ => Uuid::parse_str(tag.strip_prefix(TAG_RULE)?)
            .ok()
            .map(Opens::Rule),
    }
}

/// Where notifications go. Tests record them instead of showing them.
#[derive(Clone)]
enum Sink {
    /// A click on a notification is sent with what it opens, for the window.
    System(Sender<Opens>),
    #[cfg(test)]
    Recorder(std::sync::Arc<std::sync::Mutex<Vec<Message>>>),
}

#[derive(Clone)]
pub struct Notifier {
    sink: Sink,
}

impl Notifier {
    pub fn new(clicks: Sender<Opens>) -> Self {
        Notifier {
            sink: Sink::System(clicks),
        }
    }

    #[cfg(test)]
    pub fn recording() -> (Self, std::sync::Arc<std::sync::Mutex<Vec<Message>>>) {
        let shown = std::sync::Arc::default();
        let notifier = Notifier {
            sink: Sink::Recorder(std::sync::Arc::clone(&shown)),
        };
        (notifier, shown)
    }

    /// Show `message` without blocking the caller: the first toast of a
    /// session can take a moment, and the engine must keep its timing.
    pub fn show(&self, message: &Message, opens: Opens) {
        log::info!("notification: {}", message.title);
        match &self.sink {
            Sink::System(clicks) => {
                let message = message.clone();
                let clicks = clicks.clone();
                std::thread::spawn(move || {
                    if let Err(e) = platform::show(&message, opens, clicks) {
                        log::warn!("cannot show a notification: {e}");
                    }
                });
            }
            #[cfg(test)]
            Sink::Recorder(shown) => shown.lock().unwrap().push(message.clone()),
        }
    }
}

/// Windows: toasts under Cronch's own AppUserModelID. An unpackaged app gets a
/// name and an icon on its toasts by registering that id under HKCU.
#[cfg(windows)]
mod platform {
    use super::{Message, Opens};
    use crate::config;
    use std::path::Path;
    use std::sync::mpsc::Sender;
    use tauri_winrt_notification::Toast;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    pub fn register(data_dir: &Path) -> Result<(), String> {
        let icon = config::notification_icon_path(data_dir);
        std::fs::write(&icon, include_bytes!("../assets/icon.png")).map_err(|e| e.to_string())?;
        let path = format!(
            r"Software\Classes\AppUserModelId\{}",
            config::NOTIFICATION_APP_ID
        );
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(&path)
            .map_err(|e| e.to_string())?;
        key.set_value("DisplayName", &config::APP_NAME)
            .map_err(|e| e.to_string())?;
        key.set_value("IconUri", &icon.to_string_lossy().as_ref())
            .map_err(|e| e.to_string())
    }

    pub fn show(message: &Message, opens: Opens, clicks: Sender<Opens>) -> Result<(), String> {
        Toast::new(config::NOTIFICATION_APP_ID)
            .title(&message.title)
            .text1(&message.body)
            .on_activated(move |_| {
                let _ = clicks.send(opens);
                Ok(())
            })
            .show()
            .map_err(|e| e.to_string())
    }
}

/// macOS: UserNotifications through GPUI, which asks for permission with the
/// first notification and shows the bundle's name and icon. GPUI posts from
/// the main thread, so `show` queues the notification for the main loop
/// ([`take_pending`]); a click comes back as the notification's tag
/// ([`opens_from_tag`]). A plain binary has no bundle, and GPUI shows nothing
/// there. The older NSUserNotification API is refused by macOS 27.
#[cfg(target_os = "macos")]
mod platform {
    use super::{Message, Opens};
    use std::path::Path;
    use std::sync::mpsc::Sender;
    use std::sync::{Mutex, PoisonError};

    static PENDING: Mutex<Vec<(Message, Opens)>> = Mutex::new(Vec::new());

    /// Nothing to register: the app bundle carries the name and the icon.
    pub fn register(_data_dir: &Path) -> Result<(), String> {
        Ok(())
    }

    pub fn show(message: &Message, opens: Opens, _clicks: Sender<Opens>) -> Result<(), String> {
        PENDING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((message.clone(), opens));
        Ok(())
    }

    /// The notifications waiting for the main loop to post them, oldest first.
    pub fn take_pending() -> Vec<(Message, Opens)> {
        std::mem::take(&mut *PENDING.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(target_os = "macos")]
pub use platform::take_pending;

/// Cronch is built for Windows and macOS only; elsewhere a notification is a
/// log line.
#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::{Message, Opens};
    use std::path::Path;
    use std::sync::mpsc::Sender;

    pub fn register(_data_dir: &Path) -> Result<(), String> {
        Ok(())
    }

    pub fn show(_message: &Message, _opens: Opens, _clicks: Sender<Opens>) -> Result<(), String> {
        Err("this system has no notification support in Cronch".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Schedule, ShellKind};

    fn rule(notify: NotifyPolicy) -> Rule {
        let mut rule = Rule::new(
            "Back up photos".into(),
            "robocopy C:\\Photos D:\\Photos /MIR".into(),
            ShellKind::Direct,
            Schedule::Interval { seconds: 3600 },
        );
        rule.notify = notify;
        rule
    }

    fn outcome(exit_code: Option<i32>, stdout: &str, stderr: &str) -> Outcome {
        Outcome {
            exit_code,
            success: exit_code == Some(0),
            stdout: stdout.into(),
            stderr: stderr.into(),
            timed_out: false,
            cancelled: false,
        }
    }

    fn title(
        notify: NotifyPolicy,
        failed_before: Option<bool>,
        status: LastStatus,
    ) -> Option<String> {
        run_message(
            &rule(notify),
            failed_before,
            status,
            &outcome(Some(1), "", ""),
        )
        .map(|m| m.title)
    }

    #[test]
    fn on_failure_speaks_only_when_the_outcome_changes() {
        let failed = Some("Back up photos failed".to_string());
        let again = Some("Back up photos works again".to_string());
        let on_failure = NotifyPolicy::OnFailure;
        assert_eq!(title(on_failure, None, LastStatus::Failed), failed);
        assert_eq!(title(on_failure, Some(false), LastStatus::Failed), failed);
        assert_eq!(title(on_failure, Some(true), LastStatus::Failed), None);
        assert_eq!(title(on_failure, Some(true), LastStatus::Success), again);
        assert_eq!(title(on_failure, Some(false), LastStatus::Success), None);
        assert_eq!(title(on_failure, None, LastStatus::Success), None);
        assert_eq!(
            title(on_failure, Some(false), LastStatus::TimedOut),
            Some("Back up photos timed out".to_string())
        );
        assert_eq!(
            title(on_failure, Some(true), LastStatus::TimedOut),
            None,
            "a timeout after a failure is still failing"
        );
    }

    #[test]
    fn every_run_speaks_after_each_finished_run() {
        let every = NotifyPolicy::EveryRun;
        assert_eq!(
            title(every, Some(false), LastStatus::Success),
            Some("Back up photos finished".to_string())
        );
        assert_eq!(
            title(every, Some(true), LastStatus::Success),
            Some("Back up photos works again".to_string())
        );
        assert_eq!(
            title(every, Some(true), LastStatus::Failed),
            Some("Back up photos failed".to_string())
        );
    }

    #[test]
    fn off_and_runs_that_never_finished_stay_quiet() {
        assert_eq!(title(NotifyPolicy::Off, None, LastStatus::Failed), None);
        for status in [
            LastStatus::Skipped,
            LastStatus::Cancelled,
            LastStatus::Running,
            LastStatus::Expired,
            LastStatus::Never,
        ] {
            assert_eq!(title(NotifyPolicy::EveryRun, None, status), None);
        }
    }

    #[test]
    fn a_failure_quotes_the_exit_code_and_the_last_error_line() {
        let body = |o: Outcome| {
            run_message(&rule(NotifyPolicy::OnFailure), None, LastStatus::Failed, &o)
                .unwrap()
                .body
        };
        assert_eq!(
            body(outcome(
                Some(16),
                "copied 12 files",
                "\nERROR 112: not enough space\n\n"
            )),
            "Exit code 16: ERROR 112: not enough space"
        );
        assert_eq!(
            body(outcome(Some(2), "usage: backup <dir>", "")),
            "Exit code 2: usage: backup <dir>"
        );
        assert_eq!(body(outcome(Some(1), "", "")), "Exit code 1.");
        assert_eq!(
            body(outcome(
                None,
                "",
                "cronch: shell 'fish' not found on this machine"
            )),
            "cronch: shell 'fish' not found on this machine"
        );
        assert_eq!(
            body(outcome(None, "", "")),
            "It ended without an exit code."
        );
    }

    #[test]
    fn a_success_quotes_the_last_output_line() {
        let body = |stdout: &str| {
            run_message(
                &rule(NotifyPolicy::EveryRun),
                None,
                LastStatus::Success,
                &outcome(Some(0), stdout, ""),
            )
            .unwrap()
            .body
        };
        assert_eq!(
            body("Dumped 4 tables\nwrote db-2026-12-11.sql\n"),
            "wrote db-2026-12-11.sql"
        );
        assert_eq!(body(""), "Exit code 0.");
    }

    #[test]
    fn long_output_lines_are_cut() {
        let long = "x".repeat(QUOTE_CHARS + 30);
        let line = last_line(&long).unwrap();
        assert_eq!(line.chars().count(), QUOTE_CHARS + 3);
        assert!(line.ends_with("..."));
        assert_eq!(last_line("  \n\t\n"), None);
    }

    #[test]
    fn the_settings_switch_defaults_to_on() {
        let store = Store::open_in_memory().unwrap();
        assert!(enabled(&store));
        store.setting_set(ENABLED_SETTING, "0").unwrap();
        assert!(!enabled(&store));
        store.setting_set(ENABLED_SETTING, "1").unwrap();
        assert!(enabled(&store));
    }

    #[test]
    fn a_crash_marker_is_read_once() {
        let dir = std::env::temp_dir().join(format!("cronch-crash-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("crash.marker");
        assert_eq!(take_crash(&marker), None, "no marker, no crash");

        let before = Utc::now();
        mark_crash(&marker);
        let at = take_crash(&marker).expect("the marker holds the time");
        assert!(at >= before - chrono::Duration::seconds(1) && at <= Utc::now());
        assert!(!marker.exists(), "the notice shows once");

        std::fs::write(&marker, "not a time").unwrap();
        assert_eq!(take_crash(&marker), None);
        assert!(!marker.exists(), "a damaged marker is cleared too");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_crash_notice_says_when_and_where_to_look() {
        let m = crash_message("2026-12-11 03:12");
        assert_eq!(m.title, "Cronch quit unexpectedly");
        assert!(m.body.contains("2026-12-11 03:12"));
        assert!(m.body.contains("cronch.log"));
    }

    #[test]
    fn the_recorder_keeps_what_was_shown() {
        let (notifier, shown) = Notifier::recording();
        let m = crash_message("2026-12-11 03:12");
        notifier.show(&m, Opens::Window);
        assert_eq!(*shown.lock().unwrap(), vec![m]);
    }

    #[test]
    fn a_tag_tells_what_a_click_opens() {
        let rule = Uuid::new_v4();
        for opens in [Opens::Window, Opens::Settings, Opens::Rule(rule)] {
            assert_eq!(opens_from_tag(&tag(opens)), Some(opens));
        }
        for foreign in ["", "gpui-component/notification/1", "cronch-rule-not-an-id"] {
            assert_eq!(opens_from_tag(foreign), None, "{foreign}");
        }
    }

    /// GPUI opens UserNotifications only when the main bundle has an id, and
    /// that aborts a plain binary such as this test or `cargo run`. Queuing a
    /// notification must not give the bundle one.
    #[cfg(target_os = "macos")]
    #[test]
    fn notifications_wait_for_the_main_loop_in_order() {
        let (clicks, _) = std::sync::mpsc::channel();
        let first = crash_message("01:00");
        let second = crash_message("02:00");
        platform::register(Path::new(".")).unwrap();
        platform::show(&first, Opens::Window, clicks.clone()).unwrap();
        platform::show(&second, Opens::Settings, clicks).unwrap();
        assert_eq!(
            take_pending(),
            vec![(first, Opens::Window), (second, Opens::Settings)]
        );
        assert!(
            take_pending().is_empty(),
            "each notification is posted once"
        );

        // Shown the way the engine shows it: from a thread of its own.
        register(Path::new("."));
        let (clicks, _) = std::sync::mpsc::channel();
        let third = crash_message("03:00");
        Notifier::new(clicks).show(&third, Opens::Window);
        let started = std::time::Instant::now();
        let mut taken = take_pending();
        while taken.is_empty() {
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
            std::thread::sleep(std::time::Duration::from_millis(10));
            taken = take_pending();
        }
        assert_eq!(taken, vec![(third, Opens::Window)]);

        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        // SAFETY: two Foundation getters without arguments; the result is only
        // compared with null.
        let id: *const AnyObject = unsafe {
            let bundle: *const AnyObject = msg_send![class!(NSBundle), mainBundle];
            msg_send![bundle, bundleIdentifier]
        };
        assert!(id.is_null());
    }
}
