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
    /// Periodically check for a newer release and raise an alert.
    #[serde(default)]
    pub update_check: bool,
    /// Send unknown remote IPs to ip-api.com for country flags. Off by
    /// default — it is a third party seeing every address you talk to.
    #[serde(default)]
    pub geoip_online: bool,
    /// Alert toggles keyed by id (GlassWire-style "things to monitor").
    pub alerts: std::collections::BTreeMap<String, bool>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut alerts = std::collections::BTreeMap::new();
        for id in ALERT_IDS {
            // update_available stays silent until the user opts in —
            // the manual "Check" button works either way.
            alerts.insert(id.to_string(), *id != "update_available");
        }
        Settings {
            autostart: false,
            start_minimized: false,
            minimize_to_tray: true,
            notifications: true,
            update_check: true,
            geoip_online: false,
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
    "autorun_change",   // startup entries added/removed/modified
    "task_change",      // scheduled tasks added/removed/modified
    "registry_change",  // watched security-critical registry values changed
    "net_device",       // device appeared/left on the LAN
    "update_available", // newer GitHub release found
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
                parsed
                    .alerts
                    .entry(id.to_string())
                    .or_insert(*id != "update_available");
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

fn autostart_command() -> Result<String, String> {
    let exe = exe_path();
    if exe.is_empty() {
        return Err("executable path is empty".to_string());
    }
    let cmd = format!(
        r#"powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command "Start-Process -Verb RunAs -FilePath '{}' -ArgumentList '--minimized'""#,
        exe.replace('\'', "''")
    );
    if cmd.encode_utf16().count() > 260 {
        return Err("Autostart command exceeds 260 characters; move FreekTweak to a shorter path".into());
    }
    Ok(cmd)
}

pub fn autostart_enabled() -> bool {
    let expected = match autostart_command() {
        Ok(c) => c,
        Err(_) => return false,
    };
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    hkcu.open_subkey(RUN_KEY)
        .ok()
        .and_then(|k| k.get_value::<String, _>(RUN_NAME).ok())
        .map(|v| v == expected)
        .unwrap_or(false)
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(RUN_KEY)
        .map_err(|e| e.to_string())?;
    if enabled {
        let cmd = autostart_command()?;
        key.set_value(RUN_NAME, &cmd).map_err(|e| e.to_string())?;
    } else if let Err(e) = key.delete_value(RUN_NAME) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.to_string());
        }
    }
    Ok(())
}
