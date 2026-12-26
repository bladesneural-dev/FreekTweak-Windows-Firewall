//! Thin helpers over the registry. A tweak is expressed as "write value X to
//! harden, delete the value (or write Y) to revert", which keeps every change
//! auditable and undoable.

use super::{CoreError, CoreResult, TweakState};
use winreg::enums::*;
use winreg::RegKey;

/// Which root hive a policy lives under.
#[derive(Clone, Copy)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

impl Hive {
    fn open(self) -> RegKey {
        match self {
            Hive::LocalMachine => RegKey::predef(HKEY_LOCAL_MACHINE),
            Hive::CurrentUser => RegKey::predef(HKEY_CURRENT_USER),
        }
    }
}

fn map_err(e: std::io::Error) -> CoreError {
    if e.raw_os_error() == Some(5) {
        CoreError::AccessDenied
    } else {
        CoreError::Io(e)
    }
}

/// A DWORD-valued registry tweak.
pub struct DwordTweak {
    pub hive: Hive,
    pub path: &'static str,
    pub name: &'static str,
    /// Value that represents the hardened state.
    pub on_value: u32,
    /// Value for default state; `None` means "delete the value to revert".
    pub off_value: Option<u32>,
}

impl DwordTweak {
    pub fn read_state(&self) -> TweakState {
        let root = self.hive.open();
        match root.open_subkey(self.path) {
            Ok(k) => match k.get_value::<u32, _>(self.name) {
                Ok(v) if v == self.on_value => TweakState::On,
                Ok(_) => TweakState::Off,
                Err(_) => match self.off_value {
                    // Missing value counts as "default/off" when revert = delete.
                    None => TweakState::Off,
                    Some(_) => TweakState::Off,
                },
            },
            Err(_) => TweakState::Off,
        }
    }

    pub fn apply(&self, on: bool) -> CoreResult<()> {
        let root = self.hive.open();
        if on {
            let (key, _) = root.create_subkey(self.path).map_err(map_err)?;
            key.set_value(self.name, &self.on_value).map_err(map_err)?;
        } else {
            match self.off_value {
                Some(v) => {
                    let (key, _) = root.create_subkey(self.path).map_err(map_err)?;
                    key.set_value(self.name, &v).map_err(map_err)?;
                }
                None => {
                    if let Ok(key) = root.open_subkey_with_flags(self.path, KEY_ALL_ACCESS) {
                        // Ignore "not found".
                        let _ = key.delete_value(self.name);
                    }
                }
            }
        }
        Ok(())
    }
}
