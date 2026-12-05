//! Persistent application settings + native autostart.
//!
//! Settings live in a small JSON file under ProgramData so they survive updates
//! and are shared machine-wide (the app is per-machine/admin). Autostart is a
//! plain `HKCU\...\Run` registry value — no extra dependency, fully reversible.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use winreg::enums::*;
use winreg::RegKey;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "FreekTweak";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub autostart: bool,
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    pub notifications: bool,
    /// Alert toggles keyed by id (GlassWire-style "things to monitor").
    pub alerts: std::collections::BTreeMap<String, bool>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut alerts = std::collections::BTreeMap::new();
        for id in ALERT_IDS {
            alerts.insert(id.to_string(), true);
        }
        Settings {
            autostart: false,
            start_minimized: false,
            minimize_to_tray: true,
            notifications: true,
            alerts,
        }
    }
}

/// Ids of the alert toggles shown in Settings.
pub const ALERT_IDS: &[&str] = &[
    "new_app",          // first network activity of an app
    "new_connection",   // new remote endpoint
    "firewall_change",  // firewall turned off / profile change
    "dns_change",       // DNS settings changed
    "proxy_change",     // proxy settings changed
    "hosts_change",     // hosts file changed outside FreekTweak
];

fn settings_path() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    PathBuf::from(base).join("FreekTweak").join("settings.json")
}

pub fn load() -> Settings {
    match std::fs::read_to_string(settings_path()) {
        Ok(s) => {
            let mut parsed: Settings = serde_json::from_str(&s).unwrap_or_default();
            // make sure newly added alert ids appear
            for id in ALERT_IDS {
                parsed.alerts.entry(id.to_string()).or_insert(true);
            }
            // reflect the real autostart state from the registry
            parsed.autostart = autostart_enabled();
            parsed
        }
        Err(_) => {
            let mut d = Settings::default();
            d.autostart = autostart_enabled();
            d
        }
    }
}

pub fn save(s: &Settings) {
    let p = settings_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(p, j);
    }
}

// ---- Autostart (HKCU Run) --------------------------------------------------

fn exe_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

pub fn autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_KEY)
        .ok()
        .and_then(|k| k.get_value::<String, _>(RUN_NAME).ok())
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(RUN_KEY)
        .map_err(|e| e.to_string())?;
    if enabled {
        let cmd = format!("\"{}\" --minimized", exe_path());
        key.set_value(RUN_NAME, &cmd).map_err(|e| e.to_string())?;
    } else {
        let _ = key.delete_value(RUN_NAME);
    }
    Ok(())
}
