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
    /// Master quiet mode: no popup notifications at all while enabled.
    /// Suppressed events are aggregated into a "while you were away" digest.
    #[serde(default)]
    pub quiet_mode: bool,
    /// Auto-quiet while a fullscreen app (game, video, presentation) or the
    /// Windows own quiet hours are active.
    #[serde(default = "default_true")]
    pub quiet_fullscreen: bool,
    /// Visual theme used by native desktop clients.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// UI language used by native desktop clients.
    #[serde(default = "default_language")]
    pub language: String,
    /// Applications whose popup notifications are muted. Entries are either
    /// executable paths or `proc:<process-name>` for pathless processes.
    #[serde(default)]
    pub muted_apps: Vec<String>,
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
            quiet_mode: false,
            quiet_fullscreen: true,
            theme: default_theme(),
            language: default_language(),
            muted_apps: Vec::new(),
            alerts,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_theme() -> String {
    "obsidian".to_string()
}

fn default_language() -> String {
    "ru".to_string()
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

// ---- Autostart (Task Scheduler, no UAC at logon) ---------------------------
//
// Historically autostart was a HKCU Run value launching
// `powershell Start-Process -Verb RunAs` — which produced a UAC prompt at
// every sign-in. The correct Windows mechanism for "start elevated without
// asking" is a scheduled task with `RunLevel=HighestAvailable` triggered on
// the user's logon: creating it needs admin rights once (which FreekTweak
// already has), after which the Task Scheduler service launches the app
// elevated silently. The legacy Run value is migrated and removed.

const TASK_NAME: &str = "FreekTweak";

fn exe_path() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

fn schtasks(args: &[&str]) -> Result<std::process::Output, String> {
    use std::process::Command;
    let mut c = Command::new("schtasks");
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.output().map_err(|e| e.to_string())
}

/// Cheap existence probe: tasks in the root folder materialise as files under
/// `System32\Tasks` — no need to spawn schtasks for a simple check.
fn task_file_exists() -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    PathBuf::from(root)
        .join(r"System32\Tasks")
        .join(TASK_NAME)
        .exists()
}

/// True when the registered task still points at this very executable.
/// After an update/relocation the exe path changes, and the task must be
/// re-created even though it technically exists. The task file is the XML
/// we registered (UTF-16), so a substring probe is enough.
fn task_matches_exe() -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let file = PathBuf::from(root)
        .join(r"System32\Tasks")
        .join(TASK_NAME);
    let Ok(bytes) = std::fs::read(&file) else {
        return false;
    };
    let exe = exe_path().to_lowercase().replace('/', "\\");
    if exe.is_empty() {
        return false;
    }
    let wide: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&wide).to_lowercase().contains(&exe)
}

fn current_user_principal() -> String {
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let name = std::env::var("USERNAME").unwrap_or_default();
    if name.is_empty() {
        return String::new();
    }
    if domain.is_empty() {
        name
    } else {
        format!("{domain}\\{name}")
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Build the task XML and register it via `schtasks /create /xml`. The XML
/// route is deterministic: `InteractiveToken` + `HighestAvailable` means "run
/// elevated in the user's session, no password stored, no prompts ever" —
/// exactly what autostart needs. The plain `/tr` CLI form can interactively
/// ask for a password in some configurations, which would hang a spawned
/// process, so it is not used.
fn create_logon_task() -> Result<(), String> {
    let exe = exe_path();
    if exe.is_empty() {
        return Err("executable path is empty".to_string());
    }
    let user = current_user_principal();
    if user.is_empty() {
        return Err("cannot determine current user".to_string());
    }
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>FreekTweak autostart — elevated, no UAC prompt</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--minimized</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        user = xml_escape(&user),
        exe = xml_escape(&exe),
    );

    // schtasks wants UTF-16 (LE, with BOM) task XML.
    let mut bytes = vec![0xFFu8, 0xFEu8];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let dir = std::env::temp_dir();
    let file = dir.join(format!("ft-task-{}.xml", std::process::id()));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let file_arg = file.to_string_lossy().to_string();
    let out = schtasks(&["/create", "/tn", TASK_NAME, "/xml", &file_arg, "/f"]);
    let _ = std::fs::remove_file(&file);
    let out = out?;

    if out.status.success() || task_file_exists() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err.trim().to_string()
        };
        Err(format!("schtasks: {msg}"))
    }
}

fn delete_logon_task() {
    let _ = schtasks(&["/delete", "/tn", TASK_NAME, "/f"]);
}

// Legacy HKCU Run key (pre-task-scheduler versions) --------------------------

fn legacy_run_present() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .ok()
        .and_then(|k| k.get_value::<String, _>(RUN_NAME).ok())
        .is_some()
}

fn legacy_run_remove() {
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
    {
        let _ = k.delete_value(RUN_NAME);
    }
}

/// Legacy fallback used only when the task cannot be created at all.
fn autostart_command_legacy() -> Result<String, String> {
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
    task_file_exists() || legacy_run_present()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    // Nothing to do when the system already reflects the desired state —
    // `settings_set` calls this on every save, so avoid pointlessly
    // re-creating the task (spawning schtasks) each time. A task pointing at
    // a stale exe path (after an update) does not count as satisfied.
    if enabled && task_file_exists() && task_matches_exe() {
        return Ok(());
    }
    if !enabled && !autostart_enabled() {
        return Ok(());
    }
    if enabled {
        // Preferred: elevated logon task — no UAC prompt at sign-in.
        match create_logon_task() {
            Ok(()) => {
                legacy_run_remove();
                return Ok(());
            }
            Err(e) => {
                // Fallback: legacy Run key (shows UAC at logon, but still works).
                let cmd = autostart_command_legacy()?;
                let hkcu = RegKey::predef(HKEY_CURRENT_USER);
                let (key, _) = hkcu.create_subkey(RUN_KEY).map_err(|e2| e2.to_string())?;
                key.set_value(RUN_NAME, &cmd)
                    .map_err(|e2| format!("{e}; fallback failed: {e2}"))?;
                return Ok(());
            }
        }
    }
    delete_logon_task();
    legacy_run_remove();
    Ok(())
}

/// One-time migration for users of pre-task-scheduler builds: if the legacy
/// Run key is present but the task is missing, convert it. Idempotent and
/// guarded to run at most once per process — call it at app startup.
pub fn migrate_autostart_once() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if legacy_run_present() && !task_file_exists() && create_logon_task().is_ok() {
        legacy_run_remove();
    }
    // The task exists but points at an older exe location (the app was
    // updated or moved) — re-register it with the current path.
    if task_file_exists() && !task_matches_exe() {
        let _ = create_logon_task();
    }
}

// ---- Per-app notification mute (shared by all clients) ---------------------
//
// Entries are either executable paths or `proc:<name>` for pathless
// processes (System, Store apps suspended at capture time, …). The canonical
// form mirrors what the UI uses for comparison: lowercase, backslashes.

/// Canonical comparison key for a mute entry.
pub fn normalize_mute_entry(value: &str) -> String {
    let raw = value.trim();
    if raw.len() >= 5 && raw[..5].eq_ignore_ascii_case("proc:") {
        let proc = raw[5..].trim().to_lowercase();
        return if proc.is_empty() {
            String::new()
        } else {
            format!("proc:{proc}")
        };
    }
    // "System" is a pseudo-path used for the kernel process, never a real
    // file — canonicalise it to the proc: form so every caller agrees.
    if raw.eq_ignore_ascii_case("system") {
        return "proc:system".to_string();
    }
    raw.replace('/', "\\").to_lowercase()
}

pub fn muted_list() -> Vec<String> {
    load().muted_apps
}

/// Add an entry to the mute list. Returns false when already present/invalid.
pub fn mute_add(entry: &str) -> bool {
    let key = normalize_mute_entry(entry);
    if key.is_empty() {
        return false;
    }
    let mut s = load();
    if s.muted_apps
        .iter()
        .any(|p| normalize_mute_entry(p) == key)
    {
        return false;
    }
    s.muted_apps.push(entry.trim().to_string());
    save(&s);
    true
}

/// Remove every entry matching `entry` (compared by canonical key).
pub fn mute_remove(entry: &str) -> bool {
    let key = normalize_mute_entry(entry);
    if key.is_empty() {
        return false;
    }
    let mut s = load();
    let before = s.muted_apps.len();
    s.muted_apps.retain(|p| normalize_mute_entry(p) != key);
    if s.muted_apps.len() != before {
        save(&s);
        true
    } else {
        false
    }
}

/// True when any of `keys` (candidates for one app: its path and/or
/// `proc:name`) is present in the mute list.
pub fn is_muted_keys(keys: &[String]) -> bool {
    let norm: Vec<String> = keys
        .iter()
        .map(|k| normalize_mute_entry(k))
        .filter(|k| !k.is_empty())
        .collect();
    if norm.is_empty() {
        return false;
    }
    load()
        .muted_apps
        .iter()
        .any(|p| norm.contains(&normalize_mute_entry(p)))
}

/// Import entries (e.g. migrated from the Tauri client's localStorage),
/// skipping duplicates. Returns how many were added.
pub fn mute_import(entries: &[String]) -> usize {
    let mut s = load();
    let mut added = 0;
    for e in entries {
        let key = normalize_mute_entry(e);
        if key.is_empty() {
            continue;
        }
        if s.muted_apps
            .iter()
            .any(|p| normalize_mute_entry(p) == key)
        {
            continue;
        }
        s.muted_apps.push(e.trim().to_string());
        added += 1;
    }
    if added > 0 {
        save(&s);
    }
    added
}

#[cfg(test)]
mod tests {
    use super::normalize_mute_entry as n;

    #[test]
    fn mute_normalize_paths() {
        assert_eq!(n("C:/Apps/Tool.EXE"), "c:\\apps\\tool.exe");
        assert_eq!(n("C:\\Apps\\Tool.exe"), "c:\\apps\\tool.exe");
    }

    #[test]
    fn mute_normalize_proc() {
        assert_eq!(n("proc:System"), "proc:system");
        assert_eq!(n("PROC:svchost.exe"), "proc:svchost.exe");
        assert_eq!(n("proc:"), "");
        assert_eq!(n(""), "");
    }

    #[test]
    fn mute_normalize_system_pseudo_path() {
        // The kernel process has no file; the firewall UI passes the literal
        // pseudo-path "System" — it must collapse to the same key.
        assert_eq!(n("System"), "proc:system");
        assert_eq!(n("system"), "proc:system");
        assert_eq!(n("SYSTEM"), "proc:system");
        // …but a real file CALLED system.exe somewhere is a path, not the kernel.
        assert_eq!(n("C:\\Windows\\system.exe"), "c:\\windows\\system.exe");
    }
}
