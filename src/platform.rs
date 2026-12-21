//! OS-specific window handling.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The native window handle (HWND on Windows), if there is one.
pub fn native_handle(frame: &eframe::Frame) -> Option<isize> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Brings our window to the front after a game exits.
///
/// Windows doesn't let a background process take the foreground, so a plain
/// focus request usually just flashes the taskbar and leaves Cade hidden
/// behind Explorer or whatever had focus before the game. Attaching to the
/// foreground thread's input queue and sending a key tap lifts that lock.
#[cfg(windows)]
pub fn force_foreground(hwnd: isize) {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    // SAFETY: plain Win32 calls on a window handle owned by this process.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let fg_thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && {
            windows_sys::Win32::System::Threading::AttachThreadInput(me, fg_thread, 1) != 0
        };
        keybd_event(VK_MENU as u8, 0, 0, 0);
        keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attached {
            windows_sys::Win32::System::Threading::AttachThreadInput(me, fg_thread, 0);
        }
    }
}

#[cfg(not(windows))]
pub fn force_foreground(_hwnd: isize) {}

/// Whether our window currently has the foreground. Always true where we can't tell.
#[cfg(windows)]
pub fn is_foreground(hwnd: isize) -> bool {
    // SAFETY: read-only Win32 query.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow()
            == hwnd as windows_sys::Win32::Foundation::HWND
    }
}

#[cfg(not(windows))]
pub fn is_foreground(_hwnd: isize) -> bool {
    true
}
