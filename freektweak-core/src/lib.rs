//! Core logic for FreekTweak: privacy tweaks, firewall, update blocking,
//! hosts management and a live connection monitor.
//!
//! Every mutating action is designed to be reversible. Tweaks report a
//! tri-state (`On` / `Off` / `Unknown`) so the UI can reflect the real
//! system state instead of a value we merely wrote earlier.

pub mod autorun;
pub mod bypass;
pub mod cleaner;
pub mod cli;
pub mod debugger;
pub mod defender;
pub mod dnscache;
pub mod events;
pub mod fileinfo;
pub mod firewall;
pub mod geoip;
pub mod hosts;
pub mod icons;
pub mod monitor;
pub mod nettable;
pub mod notify;
pub mod popup;
pub mod privacy;
pub mod quiet;
pub mod proclist;
pub mod rdns;
pub mod regutil;
pub mod settings;
pub mod single;
pub mod stats;
pub mod svcutil;
pub mod telemetry;
pub mod updates;
pub mod updater;
pub mod watch;

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("access denied — run FreekTweak as administrator")]
    AccessDenied,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("windows api error: {0}")]
    Win(String),
    #[error("{0}")]
    Other(String),
}

pub type CoreResult<T> = Result<T, CoreError>;

/// Shared scheduled-task helpers (used by both `privacy` and `updates`).
pub mod schtask {
    use super::{CoreResult, TweakState};
    use std::process::Command;

    fn run(args: &[&str]) -> CoreResult<std::process::Output> {
        let mut c = Command::new("schtasks");
        c.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        Ok(c.output()?)
    }

    pub fn state(path: &str) -> TweakState {
        match run(&["/Query", "/TN", path, "/FO", "LIST"]) {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
                if s.contains("disabled") {
                    TweakState::On
                } else {
                    TweakState::Off
                }
            }
            _ => TweakState::Unknown,
        }
    }

    pub fn apply(path: &str, on: bool) -> CoreResult<()> {
        let verb = if on { "/Disable" } else { "/Enable" };
        run(&["/Change", "/TN", path, verb])?;
        Ok(())
    }
}

/// Convenience re-export used by the updates module.
pub fn privacy_task_apply(path: &str, on: bool) -> CoreResult<()> {
    schtask::apply(path, on)
}

/// Create a System Restore point before applying tweaks. Best-effort: restore
/// points can be rate-limited by Windows, so a failure here is surfaced but not
/// fatal to the rest of the app.
pub fn create_restore_point(description: &str) -> CoreResult<()> {
    use std::process::Command;
    let script = format!(
        "Enable-ComputerRestore -Drive \"$env:SystemDrive\\\"; \
         Checkpoint-Computer -Description \"{}\" -RestorePointType MODIFY_SETTINGS",
        description.replace('"', "'")
    );
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(CoreError::Other(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ))
    }
}

impl From<CoreError> for String {
    fn from(e: CoreError) -> Self {
        e.to_string()
    }
}

/// Tri-state applied status of a single tweak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TweakState {
    /// Hardened / applied (telemetry blocked, update disabled, …).
    On,
    /// Default / not applied.
    Off,
    /// Could not be determined.
    Unknown,
}

/// Descriptor shown in the UI for one toggle.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tweak {
    pub id: String,
    pub category: String,
    pub title_key: String,
    pub desc_key: String,
    pub state: TweakState,
    /// Some tweaks are flagged risky (may break a Windows feature).
    pub risky: bool,
}
