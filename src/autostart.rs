//! Login autostart via the OS mechanism (Run registry key on Windows,
//! LaunchAgent on macOS).

use anyhow::{Context, Result, bail};
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};
use std::path::Path;

/// Passed when Cronch is launched at login so it starts hidden in the tray.
pub const MINIMIZED_ARG: &str = "--minimized";

/// Where Windows keeps each login item's on/off switch (the one Task Manager
/// and Settings show), under `HKEY_CURRENT_USER`. auto-launch writes this
/// item's value there when it turns the item on and leaves it when it turns
/// it off, so `disable` takes it away too.
#[cfg(any(windows, test))]
const STARTUP_APPROVED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn builder() -> Result<AutoLaunch> {
    let exe = std::env::current_exe().context("resolve current exe path")?;
    let exe = exe.to_string_lossy().to_string();
    // The Run value is a whole command line (path, then arguments): quote the
    // path so one with spaces, like under Program Files, still launches.
    #[cfg(windows)]
    let exe = format!("\"{exe}\"");
    let mut b = AutoLaunchBuilder::new();
    b.set_app_name(crate::config::APP_NAME);
    b.set_app_path(&exe);
    b.set_args(&[MINIMIZED_ARG]);
    // Always this user's own Run key: the default would register for every
    // user of the machine (HKLM) whenever Cronch happens to run elevated.
    b.set_windows_enable_mode(WindowsEnableMode::CurrentUser);
    #[cfg(target_os = "macos")]
    {
        b.set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent);
        // Names Cronch.app as the agent's owner, so Login Items and the
        // background-activity notice show Cronch rather than the developer.
        b.set_bundle_identifiers(&[crate::config::BUNDLE_ID]);
    }
    b.build().context("build auto-launch config")
}

/// Whether this copy can't be a login item because it runs from a read-only
/// place that is gone by the next login: on macOS, a downloaded app opened
/// from its disk image runs from that image, or from a temporary copy macOS
/// makes of it (App Translocation).
pub fn runs_from_read_only_place() -> bool {
    std::env::current_exe().is_ok_and(|exe| is_translocated(&exe) || on_read_only_volume(&exe))
}

fn is_translocated(exe: &Path) -> bool {
    cfg!(target_os = "macos")
        && exe
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
}

/// Whether `path` is on a volume mounted read-only, such as a disk image.
#[cfg(unix)]
fn on_read_only_volume(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is NUL-terminated, and `stat` is read only after
    // statvfs succeeded, which means it filled it in.
    unsafe {
        libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) == 0
            && stat.assume_init().f_flag & libc::ST_RDONLY != 0
    }
}

#[cfg(not(unix))]
fn on_read_only_volume(_path: &Path) -> bool {
    false
}

pub fn enable() -> Result<()> {
    if runs_from_read_only_place() {
        bail!(
            "Cronch runs from its disk image or from a temporary copy macOS made of it, and neither is there at the next login. Move Cronch to Applications, open it from there and try again."
        );
    }
    builder()?.enable().context("enable login autostart")
}

pub fn disable() -> Result<()> {
    let item = builder()?;
    item.disable().context("disable login autostart")?;
    #[cfg(windows)]
    forget_approval(approval_value(&item)).context("remove the login item's switch")?;
    Ok(())
}

/// The name of this item's value under [`STARTUP_APPROVED`]: auto-launch
/// names it like the Run value.
#[cfg(any(windows, test))]
fn approval_value(item: &AutoLaunch) -> &str {
    item.get_app_name()
}

/// Take `name` out of [`STARTUP_APPROVED`]; a key or value that isn't there
/// is fine.
#[cfg(windows)]
fn forget_approval(name: &str) -> std::io::Result<()> {
    use std::io::ErrorKind;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    let key = match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(STARTUP_APPROVED, KEY_SET_VALUE)
    {
        Ok(key) => key,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    match key.delete_value(name) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        outcome => outcome,
    }
}

pub fn is_enabled() -> bool {
    builder()
        .and_then(|a| a.is_enabled().map_err(Into::into))
        .unwrap_or(false)
}

/// Point a login item that is on at this copy when it names another one:
/// Cronch was moved (a portable folder, the app dragged elsewhere) or an
/// older version wrote it differently, and the next login would start
/// nothing. Returns whether it was written again. A login item that already
/// matches is left alone: macOS tells the user about every one written.
pub fn refresh() -> Result<bool> {
    if runs_from_read_only_place() || !is_enabled() {
        return Ok(false);
    }
    let exe = std::env::current_exe().context("resolve current exe path")?;
    let exe = exe.to_string_lossy();
    if registered_entry().is_some_and(|entry| !is_stale(&entry, &exe)) {
        return Ok(false);
    }
    builder()?.enable().context("write the login item again")?;
    Ok(true)
}

/// Whether the login item `entry` (the Run value on Windows, the LaunchAgent
/// on macOS, as auto-launch writes them) doesn't start `exe` hidden, or on
/// macOS doesn't name Cronch as its owner.
fn is_stale(entry: &str, exe: &str) -> bool {
    if cfg!(windows) {
        entry != format!("\"{exe}\" {MINIMIZED_ARG}")
    } else {
        !entry.contains(&format!(
            "<string>{exe}</string><string>{MINIMIZED_ARG}</string>"
        )) || !entry.contains(&format!("<string>{}</string>", crate::config::BUNDLE_ID))
    }
}

/// This login item as the system holds it; `None` when there is none.
#[cfg(windows)]
fn registered_entry() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|key| key.get_value(crate::config::APP_NAME))
        .ok()
}

#[cfg(not(windows))]
fn registered_entry() -> Option<String> {
    launch_agent_in(&crate::config::home_dir())
}

/// The text of this app's LaunchAgent under the home folder `home`.
#[cfg(not(windows))]
fn launch_agent_in(home: &Path) -> Option<String> {
    let file = home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{}.plist", crate::config::APP_NAME));
    std::fs::read_to_string(file).ok()
}

#[cfg(test)]
mod tests {
    use super::{builder, is_translocated, on_read_only_volume};
    use std::path::Path;

    #[test]
    fn turning_off_clears_the_switch_auto_launch_wrote_for_this_item() {
        // The key auto-launch writes the switch under, and the name it gives
        // the value: the Run value's.
        assert!(super::STARTUP_APPROVED.eq_ignore_ascii_case(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
        ));
        let item = builder().unwrap();
        assert_eq!(super::approval_value(&item), crate::config::APP_NAME);
    }

    #[test]
    fn a_translocated_copy_is_recognised_on_macos_only() {
        let translocated = Path::new(
            "/private/var/folders/f3/xyz/T/AppTranslocation/899FDDC2-8A26/d/Cronch.app/Contents/MacOS/cronch",
        );
        assert_eq!(is_translocated(translocated), cfg!(target_os = "macos"));
        assert!(!is_translocated(Path::new(
            "/Applications/Cronch.app/Contents/MacOS/cronch"
        )));
        assert!(!is_translocated(Path::new(
            "/Users/olena/AppTranslocationNotes/cronch"
        )));
    }

    #[test]
    fn a_login_item_naming_another_copy_is_stale() {
        let exe = if cfg!(windows) {
            r"C:\Users\olena\AppData\Local\Programs\Cronch\cronch.exe"
        } else {
            "/Applications/Cronch.app/Contents/MacOS/cronch"
        };
        let moved = if cfg!(windows) {
            r"D:\Tools\Cronch\cronch.exe"
        } else {
            "/Users/olena/Downloads/Cronch.app/Contents/MacOS/cronch"
        };
        let entry = |exe: &str| {
            if cfg!(windows) {
                format!("\"{exe}\" --minimized")
            } else {
                format!(
                    "<array><string>{exe}</string><string>--minimized</string></array>\
                     <key>AssociatedBundleIdentifiers</key><array><string>{}</string></array>",
                    crate::config::BUNDLE_ID
                )
            }
        };
        assert!(!super::is_stale(&entry(exe), exe));
        assert!(super::is_stale(&entry(moved), exe));
        // Written by an older Cronch: an unquoted path, or no owner named.
        let old = if cfg!(windows) {
            format!("{exe} --minimized")
        } else {
            format!("<array><string>{exe}</string><string>--minimized</string></array>")
        };
        assert!(super::is_stale(&old, exe));
    }

    #[cfg(not(windows))]
    #[test]
    fn the_launch_agent_is_read_from_the_home_folder() {
        let home = std::env::temp_dir().join(format!("cronch-agent-{}", std::process::id()));
        assert_eq!(super::launch_agent_in(&home), None);
        let agents = home.join("Library").join("LaunchAgents");
        std::fs::create_dir_all(&agents).unwrap();
        let file = agents.join(format!("{}.plist", crate::config::APP_NAME));
        std::fs::write(&file, "<plist/>").unwrap();
        let read = super::launch_agent_in(&home);
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(read.as_deref(), Some("<plist/>"));
    }

    #[test]
    fn a_writable_folder_is_not_a_read_only_place() {
        assert!(!on_read_only_volume(&std::env::temp_dir()));
        assert!(!on_read_only_volume(Path::new("/no/such/place")));
    }

    /// The macOS system volume is sealed read-only, like a mounted disk image.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_sealed_system_volume_is_read_only() {
        assert!(on_read_only_volume(Path::new("/usr/bin/true")));
    }
}
