//! Service control. The start type is read from and written to the registry
//! (`HKLM\SYSTEM\CurrentControlSet\Services\<name>\Start`), which is exactly
//! what the Service Control Manager persists and what survives a reboot.
//! An immediate stop is attempted via `sc.exe` as a best effort.

use super::{CoreError, CoreResult, TweakState};
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

pub const SERVICE_AUTO: u32 = 2;
pub const SERVICE_DEMAND: u32 = 3;
pub const SERVICE_DISABLED: u32 = 4;

fn svc_key(name: &str) -> String {
    format!(r"SYSTEM\CurrentControlSet\Services\{name}")
}

fn read_start(name: &str) -> Option<u32> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    hklm.open_subkey(svc_key(name))
        .ok()
        .and_then(|k| k.get_value::<u32, _>("Start").ok())
}

fn write_start(name: &str, start: u32) -> CoreResult<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm
        .open_subkey_with_flags(svc_key(name), KEY_SET_VALUE)
        .map_err(|e| {
            if e.raw_os_error() == Some(5) {
                CoreError::AccessDenied
            } else {
                CoreError::Io(e)
            }
        })?;
    key.set_value("Start", &start).map_err(|e| {
        if e.raw_os_error() == Some(5) {
            CoreError::AccessDenied
        } else {
            CoreError::Io(e)
        }
    })
}

/// Best-effort immediate stop. Failures are ignored: many of these services
/// refuse to stop while in use, and the disabled start type is what matters.
fn try_stop(name: &str) {
    let mut c = Command::new("sc");
    c.args(["stop", name]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = c.output();
}

/// A service tweak: "disabled" is the hardened state, `default_start` is what
/// revert restores (varies per service, so we store it explicitly).
pub struct ServiceTweak {
    pub name: &'static str,
    pub default_start: u32,
}

impl ServiceTweak {
    pub fn read_state(&self) -> TweakState {
        match read_start(self.name) {
            Some(SERVICE_DISABLED) => TweakState::On,
            Some(_) => TweakState::Off,
            None => TweakState::Unknown,
        }
    }

    pub fn apply(&self, on: bool) -> CoreResult<()> {
        if on {
            write_start(self.name, SERVICE_DISABLED)?;
            try_stop(self.name);
        } else {
            write_start(self.name, self.default_start)?;
        }
        Ok(())
    }
}
