//! Filesystem locations and app identity.
//!
//! Debug builds run as a separate "Cronch-Dev" app, with their own data folder,
//! database, log, login item and single-instance lock, so developing never
//! touches an installed Cronch.

use anyhow::{Context, Result};
use directories::{BaseDirs, ProjectDirs};
use std::path::{Path, PathBuf};

#[cfg(not(debug_assertions))]
pub const APP_NAME: &str = "Cronch";
#[cfg(debug_assertions)]
pub const APP_NAME: &str = "Cronch-Dev";

pub const QUALIFIER: &str = "net";
pub const ORGANIZATION: &str = "burakov";

/// Stable id used for the single-instance guard (see [`single_instance_id`]).
#[cfg(not(debug_assertions))]
const SINGLE_INSTANCE_ID: &str = "net.burakov.cronch.instance";
#[cfg(debug_assertions)]
const SINGLE_INSTANCE_ID: &str = "net.burakov.cronch-dev.instance";

/// The app bundle's id on macOS (`identifier` in `Cargo.toml`).
pub const BUNDLE_ID: &str = "net.burakov.Cronch";

/// The Windows AppUserModelID that names and brands a toast. It matches the
/// bundle id in `Cargo.toml`, which does the same on macOS.
#[cfg(all(windows, not(debug_assertions)))]
pub const NOTIFICATION_APP_ID: &str = "net.burakov.Cronch";
#[cfg(all(windows, debug_assertions))]
pub const NOTIFICATION_APP_ID: &str = "net.burakov.Cronch-Dev";

/// Whether the first run turns on launch-at-login. Release builds only: a dev
/// build must never register itself as a login item on its own.
pub const AUTOSTART_ON_FIRST_RUN: bool = !cfg!(debug_assertions);

pub fn project_dirs() -> Result<ProjectDirs> {
    ProjectDirs::from(QUALIFIER, ORGANIZATION, APP_NAME)
        .context("cannot resolve platform project directories")
}

/// The per-user data folder (database, log), created if missing.
pub fn data_dir(dirs: &ProjectDirs) -> Result<PathBuf> {
    let dir = dirs.data_dir();
    std::fs::create_dir_all(dir)
        .with_context(|| format!("cannot create data dir {}", dir.display()))?;
    Ok(dir.to_path_buf())
}

/// The single-instance guard's name. On macOS the guard locks a *file* at this
/// path, so it must be absolute: a bare name would land in the current
/// directory, which is the read-only `/` when Cronch is started at login or
/// from Finder. Elsewhere it names a mutex (Windows) or an abstract socket
/// (Linux), where a plain id is required.
pub fn single_instance_id(data_dir: &Path) -> String {
    if cfg!(target_os = "macos") {
        data_dir
            .join("cronch.instance")
            .to_string_lossy()
            .into_owned()
    } else {
        SINGLE_INSTANCE_ID.to_string()
    }
}

pub fn db_path(data_dir: &Path) -> PathBuf {
    data_dir.join("cronch.db")
}

/// Log file written by release builds (debug builds log to the console).
pub fn log_path(data_dir: &Path) -> PathBuf {
    data_dir.join("cronch.log")
}

/// Flag file a second launch creates to ask the running instance to show its
/// window.
pub fn show_request_path(data_dir: &Path) -> PathBuf {
    data_dir.join("show-window.request")
}

/// Flag file `cronch --quit` creates to ask the running instance to quit, so
/// an installer or uninstaller can replace or remove the executable.
pub fn quit_request_path(data_dir: &Path) -> PathBuf {
    data_dir.join("quit.request")
}

/// Left by the panic hook just before a crash ends the process; the next start
/// reads it to tell the user Cronch stopped and when.
pub fn crash_marker_path(data_dir: &Path) -> PathBuf {
    data_dir.join("crash.marker")
}

/// The icon Windows shows on Cronch's toasts. Its registration has to point at
/// a file, so the embedded icon is written out here.
#[cfg(windows)]
pub fn notification_icon_path(data_dir: &Path) -> PathBuf {
    data_dir.join("notification-icon.png")
}

/// The current user's home directory. Falls back to `USERPROFILE`, then `HOME`,
/// then `.` when the platform lookup fails.
pub fn home_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.home_dir().to_path_buf();
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_of_cronch_lives_in_its_data_folder() {
        let dirs = project_dirs().unwrap();
        assert!(dirs.data_dir().ends_with(if cfg!(windows) {
            Path::new(APP_NAME).join("data")
        } else {
            PathBuf::from(format!("{QUALIFIER}.{ORGANIZATION}.{APP_NAME}"))
        }));
        let data = std::env::temp_dir().join(format!("cronch-config-{}", std::process::id()));
        for file in [
            db_path(&data),
            log_path(&data),
            show_request_path(&data),
            quit_request_path(&data),
            crash_marker_path(&data),
        ] {
            assert_eq!(file.parent(), Some(data.as_path()), "{}", file.display());
        }
        assert!(home_dir().is_absolute());
    }

    #[test]
    fn the_data_folder_is_made_when_missing() {
        let dirs = ProjectDirs::from_path(
            std::env::temp_dir().join(format!("cronch-config-made-{}", std::process::id())),
        )
        .unwrap();
        let made = data_dir(&dirs).unwrap();
        assert!(made.is_dir());
        let _ = std::fs::remove_dir_all(dirs.data_dir());
    }

    #[test]
    fn single_instance_id_never_depends_on_the_working_directory() {
        let data_dir = std::env::temp_dir().join("cronch-test-data");
        let id = single_instance_id(&data_dir);
        if cfg!(target_os = "macos") {
            assert!(
                Path::new(&id).is_absolute(),
                "the lock file must not land in the current directory: {id}"
            );
        } else {
            assert!(
                !id.contains(['/', '\\']),
                "mutex/socket names must be plain ids: {id}"
            );
        }
    }
}
