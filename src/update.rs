//! Updates, only when the user allows them. Cronch asks the latest GitHub
//! release for its `latest.json`, downloads the installer it names, checks the
//! download against the signing key built into Cronch and only then starts
//! it. This is the only code that goes online, and it runs only after Check
//! now in Settings or with the daily check switched on.

use crate::notify::{self, Message, Notifier, Opens};
use crate::storage::Store;
use cargo_packager_updater::semver::Version;
use cargo_packager_updater::url::Url;
use cargo_packager_updater::{Config, Update, UpdaterBuilder};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::path::Path;
use std::time::Duration;

/// Settings key of the daily check: "1" is on. Off until the user turns it on.
pub const AUTO_CHECK_SETTING: &str = "update_check";
/// When the daily check last ran (RFC 3339), so a restart doesn't repeat it.
const LAST_CHECK_SETTING: &str = "update_last_check";
/// The newer version the daily check found, shown in Settings.
pub const AVAILABLE_SETTING: &str = "update_available";
/// The version the user was last told about, so each release notifies once.
const NOTIFIED_SETTING: &str = "update_notified";

/// The manifest the release workflow attaches to every published release.
const ENDPOINT: &str = "https://github.com/Nickbur/cronch/releases/latest/download/latest.json";
const RELEASES_URL: &str = "https://github.com/Nickbur/cronch/releases";

/// The public half of the key the release workflow signs installers with
/// (`cargo packager signer`). A download that doesn't match it is rejected.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEIzM0NCQTY0MjAzNDU3Q0QKUldUTlZ6UWdaTG84c3pVRkxKODR2MHl4bkZtUldHYUk2QzF5c1o4VUx0RzlldU5SRWt1ZzRlWk4K";

/// Long enough for an installer of a few megabytes on a slow line.
const TIMEOUT: Duration = Duration::from_secs(120);

/// How often the daily check runs, and how often its thread looks at the time.
const AUTO_CHECK_EVERY: ChronoDuration = ChronoDuration::hours(24);
const AUTO_CHECK_POLL: Duration = Duration::from_secs(10 * 60);

/// Where updates come from: the release feed, or a test server in tests.
pub struct Feed {
    endpoint: Url,
    public_key: String,
}

impl Feed {
    pub fn official() -> Feed {
        Feed {
            endpoint: ENDPOINT.parse().expect("valid update endpoint"),
            public_key: PUBLIC_KEY.into(),
        }
    }
}

/// A newer version, ready to download.
#[derive(Clone, Debug)]
pub struct Available {
    pub version: String,
    update: Update,
}

/// The GitHub release page of `version`, with its notes and downloads.
pub fn release_page(version: &str) -> String {
    format!("{RELEASES_URL}/tag/v{version}")
}

/// Ask the feed whether a version newer than `current` is out.
pub fn check(feed: &Feed, current: &str) -> Result<Option<Available>, String> {
    let version: Version = current
        .parse()
        .map_err(|e| format!("invalid version {current}: {e}"))?;
    let config = Config {
        endpoints: vec![feed.endpoint.clone()],
        pubkey: feed.public_key.clone(),
        windows: None,
    };
    let updater = UpdaterBuilder::new(version, config)
        .header("User-Agent", format!("Cronch/{current}"))
        .map_err(|e| e.to_string())?
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?;
    let update = updater.check().map_err(|e| describe(&e))?;
    Ok(update.map(|update| Available {
        version: update.version.clone(),
        update,
    }))
}

/// Download the installer. The bytes come back only when their signature
/// matches the built-in key.
pub fn download(available: &Available) -> Result<Vec<u8>, String> {
    available.update.download().map_err(|e| describe(&e))
}

/// The library's error in words for the Settings line: the cases people
/// meet get plain text, anything else keeps the library's message.
fn describe(error: &cargo_packager_updater::Error) -> String {
    use cargo_packager_updater::Error;
    match error {
        Error::ReleaseNotFound => "GitHub has no release of Cronch to compare with".into(),
        Error::Reqwest(e) if e.is_timeout() => "GitHub took too long to answer".into(),
        Error::Reqwest(e) if e.is_connect() => "no connection to GitHub".into(),
        Error::Minisign(_) => {
            "the download doesn't match Cronch's signing key, so it was not installed".into()
        }
        other => other.to_string(),
    }
}

/// How this copy of Cronch was installed decides whether it can update itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// By Cronch's installer on Windows, or as `Cronch.app` on macOS: an
    /// update replaces it in place.
    Installer,
    /// A portable copy, a package manager's folder or a build from source:
    /// it updates the way it was installed.
    Elsewhere,
}

/// Whether `exe` sits directly in `dir`. Windows paths compare without case.
#[cfg(any(windows, test))]
fn exe_in_dir(exe: &Path, dir: &Path) -> bool {
    let Some(parent) = exe.parent() else {
        return false;
    };
    let normalize = |p: &Path| {
        let text = p.to_string_lossy().replace('\\', "/");
        let text = text.trim_end_matches('/').to_string();
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    normalize(parent) == normalize(dir)
}

/// Whether `exe` is the binary inside an `.app` bundle.
#[cfg(any(target_os = "macos", test))]
fn exe_in_app_bundle(exe: &Path) -> bool {
    exe.to_string_lossy()
        .replace('\\', "/")
        .contains(".app/Contents/MacOS/")
}

/// How the running copy was installed. A debug build never updates itself.
pub fn install_kind() -> Install {
    if cfg!(debug_assertions) {
        return Install::Elsewhere;
    }
    let Ok(exe) = std::env::current_exe() else {
        return Install::Elsewhere;
    };
    if platform::installed_by_installer(&exe) {
        Install::Installer
    } else {
        Install::Elsewhere
    }
}

/// Start the verified installer; the caller then quits Cronch the normal way.
///
/// Windows: the installer runs in passive mode (`/P`) and starts Cronch again
/// when it's done (`/R`). Before it copies anything it runs `cronch --quit`,
/// which waits for this copy to finish quitting.
/// macOS: the new `Cronch.app` replaces this one right away, and a helper
/// opens it as soon as this process has exited.
pub fn start_install(available: &Available, bytes: Vec<u8>) -> Result<(), String> {
    platform::start_install(available, bytes)
}

/// Whether the daily check is on.
pub fn auto_check_enabled(store: &Store) -> bool {
    store
        .setting_get(AUTO_CHECK_SETTING)
        .ok()
        .flatten()
        .as_deref()
        == Some("1")
}

/// Whether the daily check is due: it never ran, ran a day ago or more, or
/// the clock went back past it.
fn auto_check_due(last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    match last {
        None => true,
        Some(last) => now - last >= AUTO_CHECK_EVERY || last > now,
    }
}

fn last_check(store: &Store) -> Option<DateTime<Utc>> {
    let text = store.setting_get(LAST_CHECK_SETTING).ok().flatten()?;
    DateTime::parse_from_rfc3339(&text)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// The notification about a new version. A click opens Settings.
pub fn available_message(version: &str) -> Message {
    Message {
        title: format!("Cronch {version} is out"),
        body: "Open Settings to install it.".into(),
    }
}

/// One run of the daily check: ask the feed, remember what it said, and
/// notify once per new version.
fn auto_check(store: &Store, notifier: &Notifier, feed: &Feed, current: &str, now: DateTime<Utc>) {
    if !auto_check_enabled(store) || !auto_check_due(last_check(store), now) {
        return;
    }
    let _ = store.setting_set(LAST_CHECK_SETTING, &now.to_rfc3339());
    match check(feed, current) {
        Ok(Some(available)) => {
            let _ = store.setting_set(AVAILABLE_SETTING, &available.version);
            let notified = store.setting_get(NOTIFIED_SETTING).ok().flatten();
            if notify::enabled(store) && notified.as_deref() != Some(available.version.as_str()) {
                notifier.show(&available_message(&available.version), Opens::Settings);
                let _ = store.setting_set(NOTIFIED_SETTING, &available.version);
            }
        }
        Ok(None) => {
            let _ = store.setting_set(AVAILABLE_SETTING, "");
        }
        Err(e) => log::warn!("update check failed: {e}"),
    }
}

/// The daily check, for a thread of its own: it looks at the time every few
/// minutes and asks the feed once a day while the switch is on.
pub fn run_auto_checks(store: Store, notifier: Notifier) {
    let feed = Feed::official();
    loop {
        std::thread::sleep(AUTO_CHECK_POLL);
        auto_check(
            &store,
            &notifier,
            &feed,
            env!("CARGO_PKG_VERSION"),
            Utc::now(),
        );
    }
}

#[cfg(windows)]
mod platform {
    use super::{Available, exe_in_dir};
    use std::path::Path;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    /// The installer records where it put Cronch as the default value of
    /// this key; a copy running from anywhere else wasn't installed by it.
    const INSTALL_KEY: &str = r"Software\burakov\Cronch";

    pub fn installed_by_installer(exe: &Path) -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(INSTALL_KEY)
            .and_then(|key| key.get_value::<String, _>(""))
            .is_ok_and(|dir| exe_in_dir(exe, Path::new(&dir)))
    }

    pub fn start_install(available: &Available, bytes: Vec<u8>) -> Result<(), String> {
        let path = std::env::temp_dir().join(format!("Cronch-{}-setup.exe", available.version));
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        std::process::Command::new(&path)
            .args(["/P", "/R"])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Available, exe_in_app_bundle};
    use std::path::Path;

    pub fn installed_by_installer(exe: &Path) -> bool {
        exe_in_app_bundle(exe)
    }

    pub fn start_install(available: &Available, bytes: Vec<u8>) -> Result<(), String> {
        available.update.install(bytes).map_err(|e| e.to_string())?;
        // `$0` is the bundle path, passed as an argument so no quoting can break it.
        let script = format!(
            "while kill -0 {} 2>/dev/null; do sleep 0.2; done; open \"$0\"",
            std::process::id()
        );
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .arg(&available.update.extract_path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Cronch is built for Windows and macOS only; elsewhere it doesn't update.
#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::Available;
    use std::path::Path;

    pub fn installed_by_installer(_exe: &Path) -> bool {
        false
    }

    pub fn start_install(_available: &Available, _bytes: Vec<u8>) -> Result<(), String> {
        Err("Cronch can't update itself on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn a_development_build_never_replaces_itself() {
        let expected = if cfg!(debug_assertions) {
            Install::Elsewhere
        } else {
            let exe = std::env::current_exe().unwrap();
            if platform::installed_by_installer(&exe) {
                Install::Installer
            } else {
                Install::Elsewhere
            }
        };
        assert_eq!(install_kind(), expected);
    }

    /// A key made for these tests only (`cargo packager signer generate`, no
    /// password), the signature of [`SAMPLE`] made with it, and the sample.
    const TEST_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDg0M0I3RUE3ODlFNjkwMjcKUldRbmtPYUpwMzQ3aEJZTlhvQmlURWI0TkhXTWFBbi84RXNkdDRHUWdtdjNPeWpFU01zZndIaVIK";
    const TEST_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIGNhcmdvLXBhY2thZ2VyIHNlY3JldCBrZXkKUlVRbmtPYUpwMzQ3aExOdUJhVHRvSnJzUW4weURnOCtscU9xWURsQk4zTmxUQThTR04yQTVVNDhTaHBKZXExRlJEMWJrbUpnWFRkdXhhczg1QnRXbGhKU3U3eUZwdFg1aFFzPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk3MDE5NzEzCWZpbGU6c2FtcGxlLmJpbgpRMkR1b2MveHhjOTZrRCt1a3JsUjdVMnp0QUdBamZYdkRWZ0hpcURlbW1NMGxxVm5yZ1E1NGNsbHhhWk1SOTlZTnJxTm1jc3pFL256S0N4MDdUWk9DQT09Cg==";
    const SAMPLE: &[u8] = b"Cronch test installer 1.2.0";

    /// Serve `latest.json` for version 1.2.0 and `installer` as its download,
    /// for as many requests as the test makes. Returns the feed.
    fn serve(installer: &'static [u8]) -> Feed {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let target = cargo_packager_updater::target().unwrap();
        let manifest = format!(
            r#"{{"version":"1.2.0","notes":"Faster catch-up","pub_date":"2026-12-11T00:00:00Z","platforms":{{"{target}":{{"url":"{base}/Cronch-setup.exe","signature":"{TEST_SIGNATURE}","format":"nsis"}}}}}}"#
        );
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut request_line = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                reader.read_line(&mut request_line).unwrap();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() <= 2 {
                        break;
                    }
                }
                let body: &[u8] = if request_line.contains("latest.json") {
                    manifest.as_bytes()
                } else {
                    installer
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });
        Feed {
            endpoint: format!("{base}/latest.json").parse().unwrap(),
            public_key: TEST_PUBLIC_KEY.into(),
        }
    }

    #[test]
    fn a_newer_release_is_found_and_its_download_verified() {
        let feed = serve(SAMPLE);
        let available = check(&feed, "1.0.0").unwrap().expect("1.2.0 is newer");
        assert_eq!(available.version, "1.2.0");
        assert_eq!(download(&available).unwrap(), SAMPLE);
    }

    #[test]
    fn the_same_version_is_not_an_update() {
        let feed = serve(SAMPLE);
        assert!(check(&feed, "1.2.0").unwrap().is_none());
        assert!(
            check(&feed, "1.3.0").unwrap().is_none(),
            "never a downgrade"
        );
    }

    #[test]
    fn a_tampered_download_is_rejected() {
        let feed = serve(b"Cronch test installer 1.2.0, with something added");
        let available = check(&feed, "1.0.0").unwrap().unwrap();
        assert_eq!(
            download(&available).unwrap_err(),
            "the download doesn't match Cronch's signing key, so it was not installed"
        );
    }

    #[test]
    fn a_feed_without_a_release_says_so() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut line = String::new();
                let _ = BufReader::new(stream.try_clone().unwrap()).read_line(&mut line);
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let feed = Feed {
            endpoint: format!("{base}/latest.json").parse().unwrap(),
            public_key: TEST_PUBLIC_KEY.into(),
        };
        assert_eq!(
            check(&feed, "1.0.0").unwrap_err(),
            "GitHub has no release of Cronch to compare with"
        );
    }

    #[test]
    fn an_unreachable_feed_is_an_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let feed = Feed {
            endpoint: format!("http://{address}/latest.json").parse().unwrap(),
            public_key: TEST_PUBLIC_KEY.into(),
        };
        assert_eq!(
            check(&feed, "1.0.0").unwrap_err(),
            "no connection to GitHub"
        );
        assert!(check(&feed, "not a version").is_err());
    }

    #[test]
    fn the_official_feed_and_release_pages_point_at_github() {
        let feed = Feed::official();
        assert!(
            feed.endpoint
                .as_str()
                .ends_with("/releases/latest/download/latest.json")
        );
        assert_eq!(
            release_page("1.2.0"),
            "https://github.com/Nickbur/cronch/releases/tag/v1.2.0"
        );
    }

    #[test]
    fn an_installed_copy_is_recognised_by_its_folder() {
        if cfg!(windows) {
            let exe = Path::new(r"C:\Users\olena\AppData\Local\Programs\Cronch\cronch.exe");
            assert!(exe_in_dir(
                exe,
                Path::new(r"c:\users\olena\appdata\local\programs\cronch\")
            ));
            assert!(!exe_in_dir(
                exe,
                Path::new(r"C:\Users\olena\scoop\apps\cronch\current")
            ));
        } else {
            let exe = Path::new("/Users/olena/bin/cronch");
            assert!(exe_in_dir(exe, Path::new("/Users/olena/bin/")));
            assert!(!exe_in_dir(exe, Path::new("/Users/olena/Bin")));
        }
        assert!(!exe_in_dir(Path::new(""), Path::new("/")));
        assert!(exe_in_app_bundle(Path::new(
            "/Applications/Cronch.app/Contents/MacOS/cronch"
        )));
        assert!(!exe_in_app_bundle(Path::new("/usr/local/bin/cronch")));
        assert_eq!(
            install_kind(),
            Install::Elsewhere,
            "a test build never updates itself"
        );
    }

    #[test]
    fn the_daily_check_runs_once_a_day() {
        let now = Utc::now();
        assert!(auto_check_due(None, now));
        assert!(!auto_check_due(Some(now - ChronoDuration::hours(23)), now));
        assert!(auto_check_due(Some(now - ChronoDuration::hours(24)), now));
        assert!(
            auto_check_due(Some(now + ChronoDuration::hours(1)), now),
            "clock went back"
        );
    }

    #[test]
    fn the_daily_check_is_off_until_switched_on() {
        let store = Store::open_in_memory().unwrap();
        let (notifier, shown) = Notifier::recording();
        let feed = serve(SAMPLE);
        auto_check(&store, &notifier, &feed, "1.0.0", Utc::now());
        assert!(shown.lock().unwrap().is_empty());
        assert_eq!(last_check(&store), None, "nothing asked the feed");
    }

    #[test]
    fn the_daily_check_notifies_once_per_version() {
        let store = Store::open_in_memory().unwrap();
        store.setting_set(AUTO_CHECK_SETTING, "1").unwrap();
        let (notifier, shown) = Notifier::recording();
        let feed = serve(SAMPLE);
        let now = Utc::now();
        auto_check(&store, &notifier, &feed, "1.0.0", now);
        assert_eq!(
            store.setting_get(AVAILABLE_SETTING).unwrap().as_deref(),
            Some("1.2.0")
        );
        assert_eq!(*shown.lock().unwrap(), vec![available_message("1.2.0")]);

        auto_check(
            &store,
            &notifier,
            &feed,
            "1.0.0",
            now + ChronoDuration::hours(1),
        );
        assert_eq!(shown.lock().unwrap().len(), 1, "not due yet");
        auto_check(
            &store,
            &notifier,
            &feed,
            "1.0.0",
            now + ChronoDuration::days(2),
        );
        assert_eq!(shown.lock().unwrap().len(), 1, "already told about 1.2.0");

        auto_check(
            &store,
            &notifier,
            &feed,
            "1.2.0",
            now + ChronoDuration::days(4),
        );
        assert_eq!(
            store.setting_get(AVAILABLE_SETTING).unwrap().as_deref(),
            Some(""),
            "up to date clears the stored version"
        );
    }

    #[test]
    fn the_daily_check_respects_the_notifications_switch() {
        let store = Store::open_in_memory().unwrap();
        store.setting_set(AUTO_CHECK_SETTING, "1").unwrap();
        store.setting_set(notify::ENABLED_SETTING, "0").unwrap();
        let (notifier, shown) = Notifier::recording();
        auto_check(&store, &notifier, &serve(SAMPLE), "1.0.0", Utc::now());
        assert!(shown.lock().unwrap().is_empty());
        assert_eq!(
            store.setting_get(AVAILABLE_SETTING).unwrap().as_deref(),
            Some("1.2.0"),
            "Settings still shows the new version"
        );
    }

    #[test]
    fn a_failed_daily_check_changes_nothing_but_the_time() {
        let store = Store::open_in_memory().unwrap();
        store.setting_set(AUTO_CHECK_SETTING, "1").unwrap();
        let (notifier, shown) = Notifier::recording();
        let feed = Feed {
            endpoint: "http://127.0.0.1:9/latest.json".parse().unwrap(),
            public_key: TEST_PUBLIC_KEY.into(),
        };
        auto_check(&store, &notifier, &feed, "1.0.0", Utc::now());
        assert!(shown.lock().unwrap().is_empty());
        assert!(last_check(&store).is_some());
        assert_eq!(store.setting_get(AVAILABLE_SETTING).unwrap(), None);
    }
}
