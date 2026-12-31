//! Quiet-mode support: fullscreen/game detection via the same shell API
//! Windows itself uses for Focus Assist (`SHQueryUserNotificationState`),
//! plus the suppression decision shared by both desktop clients.

use crate::settings::Settings;

// QUERY_USER_NOTIFICATION_STATE values (shellapi.h)
const QUNS_BUSY: i32 = 2; // a fullscreen app is running (not necessarily 3D)
const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3; // a Direct3D fullscreen app (game)
const QUNS_PRESENTATION_MODE: i32 = 4; // presentation mode is on
const QUNS_QUIET_TIME: i32 = 6; // Windows own quiet hours / focus assist

/// True when the user is most likely in a game, video, presentation or the
/// Windows quiet hours — any moment a popup flying over the screen is hostile.
#[cfg(windows)]
pub fn fullscreen_active() -> bool {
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
}
