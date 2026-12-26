//! Persistent settings in `~/Library/Application Support/FreekTweak/settings.json`.
//! Autostart is a LaunchAgent in `~/Library/LaunchAgents` — user-level,
//! no admin rights needed, and the modern replacement for login-item hacks.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub autostart: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default = "dtrue")]
    pub minimize_to_tray: bool,
    #[serde(default = "dtrue")]
    pub notifications: bool,
    #[serde(default = "dtrue")]
    pub update_check: bool,
    /// Send unknown remote IPs to ip-api.com for country flags. Off by
    /// default — it is a third party seeing every address you talk to.
    #[serde(default)]
    pub geoip_online: bool,
    /// Alert toggles keyed by id (GlassWire-style "things to monitor").
    pub alerts: std::collections::BTreeMap<String, bool>,
}

fn dtrue() -> bool {
    true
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
    "firewall_change",  // application firewall turned off / state change
    "dns_change",       // DNS settings changed
    "proxy_change",     // proxy settings changed
    "hosts_change",     // hosts file changed outside FreekTweak
    "autorun_change",   // launch agents/daemons added/removed/modified
    "net_device",       // device appeared/left on the LAN
    "update_available", // newer GitHub release found
];

pub fn data_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("FreekTweak")
}

fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

fn launchagent_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join("app.freektweak.desktop.plist")
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn expected_launchagent_plist() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\"><dict>\n",
            "<key>Label</key><string>app.freektweak.desktop</string>\n",
            "<key>ProgramArguments</key><array><string>{}</string></array>\n",
            "<key>RunAtLoad</key><true/>\n",
            "</dict></plist>\n"
        ),
        escape_xml(&exe.to_string_lossy())
    ))
}

/// Write/remove the per-user LaunchAgent that starts FreekTweak at login.
pub fn set_autostart(on: bool) -> Result<(), String> {
    let p = launchagent_path();
    if on {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, expected_launchagent_plist()?).map_err(|e| e.to_string())?;
    } else if let Err(e) = std::fs::remove_file(&p) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.to_string());
        }
    }
    Ok(())
}

pub fn autostart_enabled() -> bool {
    let expected = match expected_launchagent_plist() {
        Ok(p) => p,
        Err(_) => return false,
    };
    std::fs::read_to_string(launchagent_path())
        .map(|actual| actual == expected)
        .unwrap_or(false)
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

pub fn save(s: &Settings) -> Result<(), String> {
    let p = settings_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(
        &p,
        serde_json::to_string_pretty(s).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
