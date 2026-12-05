//! Single-instance guard. The first instance holds a named mutex for its
//! whole lifetime; a second launch sees `ERROR_ALREADY_EXISTS`, brings the
//! existing window to the front and exits immediately.

/// Window title used to locate the running instance. Keep in sync with
/// `tauri.conf.json` → `app.windows[].title`.
const WINDOW_TITLE: &str = "FreekTweak";

#[cfg(windows)]
pub fn acquire() -> bool {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static MUTEX: AtomicIsize = AtomicIsize::new(0);
    static FOUND: std::sync::atomic::AtomicIsize = AtomicIsize::new(0);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn enum_cb(
        hwnd: HWND,
        _lparam: LPARAM,
    ) -> windows_sys::core::BOOL {
        // SAFETY: only called from EnumWindows below.
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n > 0 {
            let title = String::from_utf16_lossy(&buf[..n as usize]);
            if title.starts_with(WINDOW_TITLE) {
                FOUND.store(hwnd as isize, std::sync::atomic::Ordering::Relaxed);
                return 0; // stop enumerating
            }
        }
        1
    }

    unsafe {
        // Mutex name follows the exe file name, so a renamed binary gets its
        // own guard and different products never collide.
        let stem = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_else(|| "FreekTweak".into());
        let h = CreateMutexW(
            std::ptr::null(),
            1,
            wide(&format!("{stem}.SingleInstanceMutex")).as_ptr(),
        );
        if h.is_null() {
            return true; // cannot decide — don't block startup
        }
        if GetLastError() != ERROR_ALREADY_EXISTS {
            MUTEX.store(h as isize, Ordering::Relaxed); // keep alive till exit
            return true;
        }
        CloseHandle(h);

        // Second launch: focus the existing window and bail out.
        let mut hwnd = FindWindowW(std::ptr::null(), wide(WINDOW_TITLE).as_ptr());
        if hwnd.is_null() {
            // Title may have a suffix (document name, etc.) — prefix search.
            EnumWindows(Some(enum_cb), 0);
            hwnd = FOUND.load(Ordering::Relaxed) as HWND;
        }
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
        false
    }
}

#[cfg(not(windows))]
pub fn acquire() -> bool {
    true
}
