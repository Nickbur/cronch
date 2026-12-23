//! Platform window handling: hide to the tray, bring the window back, and open
//! external links.

use gpui_kit::{App, Window};

/// Set while the window is hidden to the tray. One that starts there was never
/// shown: GPUI puts it in its place when it shows it for the first time.
#[cfg(windows)]
static HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hide the window without closing it. The tray icon is the way back.
pub fn hide_window(window: &mut Window, cx: &mut App) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

        let _ = cx;
        if let Some(hwnd) = native(window).hwnd {
            // SAFETY: SW_HIDE only toggles visibility of our own window.
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            HIDDEN.store(true, std::sync::atomic::Ordering::Relaxed);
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

/// The OS window behind a GPUI window, for the calls that have to wait until
/// no GPUI update holds the app: the Win32 handle on Windows, nothing elsewhere.
#[derive(Clone, Copy)]
pub struct Native {
    #[cfg(windows)]
    hwnd: Option<windows_sys::Win32::Foundation::HWND>,
}

/// See [`Native`].
pub fn native(window: &Window) -> Native {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        // The trait's method, not `Window::window_handle`, which names the
        // window to GPUI.
        let hwnd = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => {
                Some(h.hwnd.get() as windows_sys::Win32::Foundation::HWND)
            }
            _ => None,
        };
        Native { hwnd }
    }

    #[cfg(not(windows))]
    {
        let _ = window;
        Native {}
    }
}

/// Bring the window back, restoring it if it was hidden or minimized. On
/// Windows the window comes back in [`restore`], which the caller runs with the
/// [`native`] window once the GPUI update that called this has returned.
pub fn show_window(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.activate(true);

    #[cfg(not(target_os = "macos"))]
    let _ = cx;

    window.activate_window();
}

/// The Windows half of [`show_window`]. `ShowWindow` and `SetForegroundWindow`
/// make Windows send the window its messages before they return, and GPUI can
/// only handle them while no update holds the app: called inside one, it drops
/// a frame and an input event. A window hidden with `SW_HIDE` is not restored
/// by `activate_window` alone.
pub fn restore(native: Native) {
    #[cfg(windows)]
    if let Some(hwnd) = native.hwnd {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
        };

        let was_hidden = HIDDEN.swap(false, std::sync::atomic::Ordering::Relaxed);
        // SAFETY: all of these only ask about or affect our own window.
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else if was_hidden {
                // SW_RESTORE would take a maximized window back to its size.
                ShowWindow(hwnd, SW_SHOW);
            }
            SetForegroundWindow(hwnd);
        }
    }

    #[cfg(not(windows))]
    let _ = native;
}

/// Paint the Windows title bar dark or light. GPUI paints it in the system
/// theme, so a Cronch pinned to the other theme repaints it in its own
/// ([`super::theme::title_bar_change`]). Like [`restore`], it runs outside a
/// GPUI update: the frame repaints before the call returns.
#[cfg(windows)]
pub fn set_title_bar_dark(native: Native, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

    let Some(hwnd) = native.hwnd else { return };
    let value: windows_sys::core::BOOL = dark.into();
    // SAFETY: the attribute is a BOOL read from `value` for the length given.
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const value).cast(),
            size_of_val(&value) as u32,
        )
    };
    if result != 0 {
        log::warn!("cannot paint the title bar: HRESULT {result:#x}");
    }
}

/// The pages the tests opened: a test build never starts a browser.
#[cfg(test)]
pub static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Whether a test opened `url`.
#[cfg(test)]
pub fn was_opened(url: &str) -> bool {
    OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|opened| opened == url)
}

#[cfg(test)]
pub fn open_url(url: &str) {
    OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(url.to_string());
}

/// Open a URL in the system's default browser. A failure is logged, never fatal.
#[cfg(not(test))]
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
