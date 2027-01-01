//! Quiet-mode support: fullscreen/game detection plus the suppression
//! decision shared by both desktop clients.
//!
//! Detection combines two signals:
//! 1. `SHQueryUserNotificationState` — the shell API behind Focus Assist.
//!    Reliable for exclusive-fullscreen games, presentations and the Windows
//!    quiet hours, but blind to borderless-windowed games (the majority of
//!    modern titles): to the shell those look like ordinary windows.
//! 2. Foreground-window-covers-the-whole-monitor — the classic heuristic that
//!    catches borderless games: a maximized window only spans the *work area*
//!    (screen minus taskbar), while a fullscreen/borderless game covers the
//!    entire monitor including the taskbar strip.

use crate::settings::Settings;

// QUERY_USER_NOTIFICATION_STATE values (shellapi.h)
const QUNS_BUSY: i32 = 2; // a fullscreen app is running (not necessarily 3D)
const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3; // a Direct3D fullscreen app (game)
const QUNS_PRESENTATION_MODE: i32 = 4; // presentation mode is on
const QUNS_QUIET_TIME: i32 = 6; // Windows own quiet hours / focus assist

/// Pure geometry: true when window rect (wl,wt,wr,wb) covers the whole
/// monitor rect (ml,mt,mr,mb). Extracted for testability.
fn covers(wl: i32, wt: i32, wr: i32, wb: i32, ml: i32, mt: i32, mr: i32, mb: i32) -> bool {
    wl <= ml && wt <= mt && wr >= mr && wb >= mb
}

#[cfg(windows)]
fn shell_says_busy() -> bool {
    use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
    unsafe {
        let mut state: i32 = 0;
        if SHQueryUserNotificationState(&mut state) != 0 {
            matches!(
                state,
                QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_QUIET_TIME
            )
        } else {
            false
        }
    }
}

/// True when the foreground window covers its monitor entirely — the sign of
/// a fullscreen or borderless-fullscreen app (game, video player) that the
/// shell API fails to report. Desktop shell windows (Progman/WorkerW/taskbar)
/// also span the screen, so they are explicitly excluded.
#[cfg(windows)]
fn foreground_covers_monitor() -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowRect, GA_ROOT,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        // The desktop shell spans the whole monitor but is not a game —
        // without this exclusion suppression would stick on an empty desktop.
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32);
        if n > 0 {
            let name = String::from_utf16_lossy(&cls[..n as usize]);
            if matches!(
                name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }
        let root = GetAncestor(hwnd, GA_ROOT);
        let root = if root.is_null() { hwnd } else { root };
        let mut rc = RECT::default();
        if GetWindowRect(root, &mut rc) == 0 {
            return false;
        }
        let mon = MonitorFromWindow(root, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        covers(rc.left, rc.top, rc.right, rc.bottom, m.left, m.top, m.right, m.bottom)
    }
}

/// True when the user is most likely in a game, video, presentation or the
/// Windows quiet hours — any moment a popup flying over the screen is hostile.
#[cfg(windows)]
pub fn fullscreen_active() -> bool {
    shell_says_busy() || foreground_covers_monitor()
}

#[cfg(not(windows))]
pub fn fullscreen_active() -> bool {
    false
}

/// Whether popups must be held back right now: either the manual quiet mode
/// is on, or auto-quiet applies because something fullscreen owns the screen.
pub fn suppression_active(settings: &Settings) -> bool {
    if settings.quiet_mode {
        return true;
    }
    settings.quiet_fullscreen && fullscreen_active()
}

/// True for the synthetic `PID 1234` process names that appear when the
/// owning process can not be resolved (short-lived or protected processes).
/// Notifying about those is noise — the user can not tell what they are.
pub fn is_unresolved_pid_name(name: &str) -> bool {
    let rest = match name.strip_prefix("PID ") {
        Some(r) => r,
        None => return false,
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_pid_names() {
        assert!(is_unresolved_pid_name("PID 1234"));
        assert!(is_unresolved_pid_name("PID 4"));
        assert!(!is_unresolved_pid_name("PID "));
        assert!(!is_unresolved_pid_name("pid 1234")); // case differs — real names only
        assert!(!is_unresolved_pid_name("chrome.exe"));
        assert!(!is_unresolved_pid_name("System"));
        assert!(!is_unresolved_pid_name(""));
    }

    #[test]
    fn cover_geometry() {
        let (ml, mt, mr, mb) = (0, 0, 1920, 1080);
        // Borderless/exclusive fullscreen game: exactly the monitor.
        assert!(covers(0, 0, 1920, 1080, ml, mt, mr, mb));
        // Oversized slightly (some games overflow by a pixel or two).
        assert!(covers(-1, 0, 1921, 1080, ml, mt, mr, mb));
        // Maximized window with a visible taskbar: bottom ends at the work
        // area edge, far above the monitor bottom — not fullscreen.
        assert!(!covers(-8, -8, 1928, 1048, ml, mt, mr, mb));
        // Regular windowed game/browser.
        assert!(!covers(100, 100, 1500, 900, ml, mt, mr, mb));
        // Window hanging off the left edge but not covering vertically.
        assert!(!covers(-300, 100, 1620, 1080, ml, mt, mr, mb));
    }

    #[cfg(windows)]
    #[test]
    fn detection_smoke() {
        // The result depends on whatever is on the test machine's screen, so
        // this only exercises the API wiring (no panics, valid parameters).
        let _ = shell_says_busy();
        let _ = foreground_covers_monitor();
        let _ = fullscreen_active();
    }
}
