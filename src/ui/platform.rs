//! Platform window handling: hide to the tray, bring the window back, and open
//! external links.

use gpui_kit::{App, Window};

/// Hide the window without closing it. The tray icon is the way back.
pub fn hide_window(window: &mut Window, cx: &mut App) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

        let _ = cx;
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            let hwnd = h.hwnd.get() as *mut core::ffi::c_void;
            // SAFETY: SW_HIDE only toggles visibility of our own window.
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = window;
        // AppKit has no per-window hide that keeps the app in the menu bar;
        // hiding the app leaves the status item clickable.
        cx.hide();
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = cx;
        window.minimize_window();
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = (window, cx);
    }
}

/// Bring the window back, restoring it if it was hidden or minimized.
pub fn show_window(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.activate(true);

    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SW_RESTORE, SetForegroundWindow, ShowWindow,
        };

        let _ = cx;
        window.activate_window();
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            let hwnd = h.hwnd.get() as *mut core::ffi::c_void;
            // SAFETY: SW_RESTORE and SetForegroundWindow only affect our own
            // window. A window hidden with SW_HIDE is not restored by
            // `activate_window` alone.
            unsafe {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = cx;
        window.activate_window();
    }
}

/// Open a URL in the system's default browser. A failure is logged, never fatal.
pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW so opening the browser never flashes a console window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = result {
        log::error!("cannot open {url}: {e}");
    }
}
