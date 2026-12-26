//! Windows Defender control, modelled on defender-control /
//! windows-defender-remover: group-policy keys, service start types,
//! scheduled tasks and the SecurityHealth autorun entry. Nothing is deleted
//! from disk — every change is a registry/service value we can put back, so
//! "Restore" fully re-enables Defender.
//!
//! Honest caveat (also shown in the UI): while Tamper Protection is enabled
//! Windows may refuse or roll back some of these writes. The user should turn
//! Tamper Protection off manually (Windows Security → Virus & threat
//! protection → Manage settings) and reboot for the change to take full
//! effect — that part cannot be automated by design.

use super::{CoreError, CoreResult, TweakState};
use winreg::enums::*;
use winreg::RegKey;

const POLICY_ROOT: &str = r"SOFTWARE\Policies\Microsoft\Windows Defender";
const RUN_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";

/// (policy subkey, value name) — all DWORD, all set to `1` unless noted.
const POLICIES: &[(&str, &str, u32)] = &[
    (POLICY_ROOT, "DisableAntiSpyware", 1),
    (POLICY_ROOT, "DisableAntiVirus", 1),
    (POLICY_ROOT, "DisableRoutinelyTakingAction", 1),
    (POLICY_ROOT, "DisableSpecialRunningModes", 1),
    (POLICY_ROOT, "ServiceKeepAlive", 0),
    (POLICY_ROOT, "AllowFastServiceStartup", 0),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection", "DisableRealtimeMonitoring", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection", "DisableBehaviorMonitoring", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection", "DisableOnAccessProtection", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection", "DisableScanOnRealtimeEnable", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection", "DisableIOAVProtection", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection", "DisableRawWriteNotification", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Spynet", "SpynetReporting", 0),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\Spynet", "SubmitSamplesConsent", 2),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender\UX Configuration", "Notification_Suppress", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender Security Center\Notifications", "DisableNotifications", 1),
    (r"SOFTWARE\Policies\Microsoft\Windows Defender Security Center\Notifications", "DisableEnhancedNotifications", 1),
];

/// Defender services/drivers and their default `Start` values (what we
/// restore on re-enable). `4` = disabled.
const SERVICES: &[(&str, u32)] = &[
    ("WinDefend", 3),              // Microsoft Defender Antivirus Service
    ("WdNisSvc", 3),               // network inspection service
    ("WdNisDrv", 3),               // network inspection driver
    ("WdFilter", 0),               // realtime FS mini-filter (boot start)
    ("WdBoot", 0),                 // ELAM boot driver
    ("Sense", 3),                  // Defender for Endpoint sensor
    ("MDCoreSvc", 3),              // Defender Core service
    ("SecurityHealthService", 3),  // Windows Security service
    ("webthreatdefsvc", 3),        // web threat defence
    ("MsSecFlt", 3),               // security events mini-filter
];

const TASKS: &[&str] = &[
    r"\Microsoft\Windows\Windows Defender\Windows Defender Cache Maintenance",
    r"\Microsoft\Windows\Windows Defender\Windows Defender Cleanup",
    r"\Microsoft\Windows\Windows Defender\Windows Defender Scheduled Scan",
    r"\Microsoft\Windows\Windows Defender\Windows Defender Verification",
];

fn svc_path(name: &str) -> String {
    format!(r"SYSTEM\CurrentControlSet\Services\{name}")
}

fn read_svc_start(name: &str) -> Option<u32> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(svc_path(name))
        .ok()
        .and_then(|k| k.get_value::<u32, _>("Start").ok())
}

/// The main Defender engine binary. Absent when the component has been
/// stripped from the image entirely (defender-remover style tools).
fn msmpeng_exists() -> bool {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    std::path::Path::new(&format!(r"{pf}\Windows Defender\MsMpEng.exe")).exists()
}

/// True when Defender is present at all: either its core service key exists
/// or at least the engine binary is still on disk. When neither is true there
/// is nothing left to disable or re-enable — the UI should say so honestly
/// instead of calling the state "partial".
pub fn installed() -> bool {
    read_svc_start("WinDefend").is_some() || msmpeng_exists()
}

fn write_svc_start(name: &str, start: u32) -> Result<(), std::io::Error> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(svc_path(name), KEY_SET_VALUE)?;
    key.set_value("Start", &start)
}

fn policy_on() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(POLICY_ROOT)
        .ok()
        .and_then(|k| k.get_value::<u32, _>("DisableAntiSpyware").ok())
        .map(|v| v == 1)
        .unwrap_or(false)
}

fn map_err(e: std::io::Error) -> CoreError {
    if e.raw_os_error() == Some(5) {
        CoreError::AccessDenied
    } else {
        CoreError::Io(e)
    }
}

/// Tri-state status: On = policies + WinDefend disabled, Off = defaults,
/// Unknown = partial state (e.g. Tamper Protection rolled back only a part).
pub fn status() -> TweakState {
    let pol = policy_on();
    // No Defender services registered at all: the component is either fully
    // stripped or dead beyond what policies control — either way it is not
    // protecting anything, which is the "disabled" end state, not a partial one.
    if services_disabled_count() == 0
        && SERVICES.iter().all(|(n, _)| read_svc_start(n).is_none())
    {
        return TweakState::On;
    }
    match read_svc_start("WinDefend") {
        Some(4) if pol => TweakState::On,
        Some(4) => TweakState::Unknown,   // service off but no policies
        None if pol => TweakState::On,    // service key already gone
        Some(_) if pol => TweakState::Unknown,
        Some(_) => TweakState::Off,
        None => TweakState::Unknown,
    }
}

/// Direct service `Start` writes — used both by the apply path and by the
/// SYSTEM helper process (see `cli.rs`). Returns how many writes succeeded.
pub fn write_service_start_values(off: bool) -> usize {
    let mut ok = 0usize;
    for (name, default) in SERVICES {
        if read_svc_start(name).is_some() {
            let target = if off { 4 } else { *default };
            if write_svc_start(name, target).is_ok() {
                ok += 1;
            }
        }
    }
    ok
}

/// How many of the known services are currently set to `Start=4` (disabled).
fn services_disabled_count() -> usize {
    SERVICES
        .iter()
        .filter(|(n, _)| read_svc_start(n) == Some(4))
        .count()
}

/// Write service start types, escalating through the SYSTEM helper for the
/// ones the administrator account cannot touch.
fn apply_service_values(off: bool) {
    write_service_start_values(off);
    let want = SERVICES.iter().filter(|(n, _)| read_svc_start(n).is_some()).count();
    let have = if off {
        services_disabled_count()
    } else {
        SERVICES
            .iter()
            .filter(|(n, d)| read_svc_start(n) == Some(*d))
            .count()
    };
    if have < want {
        // ACL on the service keys usually grants write only to SYSTEM —
        // re-run ourselves as SYSTEM through a throwaway scheduled task.
        let mode = if off { "defender-services-off" } else { "defender-services-on" };
        let _ = super::cli::run_self_as_system(mode);
    }
}

fn powershell_mp(script: &str) {
    use std::process::Command;
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let _ = c.output();
}

pub fn disable() -> CoreResult<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut wrote = 0usize;
    let mut first_err: Option<CoreError> = None;

    for (path, name, val) in POLICIES {
        match hklm.create_subkey(path) {
            Ok((k, _)) => {
                if k.set_value(*name, val).is_ok() {
                    wrote += 1;
                } else if first_err.is_none() {
                    first_err = Some(CoreError::AccessDenied);
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(map_err(e));
                }
            }
        }
    }

    apply_service_values(true);
    for t in TASKS {
        let _ = super::schtask::apply(t, true);
    }

    // Remove the Windows Security tray icon autorun.
    if let Ok(k) = hklm.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
        let _ = k.delete_value("SecurityHealth");
    }

    // Best-effort live effects; refused while Tamper Protection is on.
    powershell_mp("Set-MpPreference -DisableRealtimeMonitoring $true -ErrorAction SilentlyContinue");
    let _ = sc_stop("WinDefend");
    let _ = sc_stop("WdNisSvc");

    super::watch::note_internal_change();
    super::events::log("defender", "Windows Defender", 0, "", "", "disabled");
    if wrote == 0 {
        Err(first_err.unwrap_or(CoreError::Other(
            "no policy could be written".into(),
        )))
    } else {
        Ok(())
    }
}

fn sc_stop(name: &str) -> std::io::Result<()> {
    use std::process::Command;
    let mut c = Command::new("sc");
    c.args(["stop", name]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.output().map(|_| ())
}

pub fn enable() -> CoreResult<()> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    // Delete every policy value we own (leaves the user's other values alone).
    for (path, name, _) in POLICIES {
        if let Ok(k) = hklm.open_subkey_with_flags(path, KEY_SET_VALUE) {
            let _ = k.delete_value(*name);
        }
    }

    apply_service_values(false);
    for t in TASKS {
        let _ = super::schtask::apply(t, false);
    }

    // Restore the SecurityHealth tray autorun.
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let health = format!(r"{root}\system32\SecurityHealthSystray.exe");
    if let Ok((k, _)) = hklm.create_subkey(RUN_KEY) {
        let _ = k.set_value("SecurityHealth", &health);
    }

    // Restore realtime monitoring and kick the service back up; a reboot may
    // still be needed if drivers were disabled.
    powershell_mp("Set-MpPreference -DisableRealtimeMonitoring $false -ErrorAction SilentlyContinue");
    let _ = sc_start("WinDefend");

    super::watch::note_internal_change();
    super::events::log("defender", "Windows Defender", 0, "", "", "enabled");
    Ok(())
}

fn sc_start(name: &str) -> std::io::Result<()> {
    use std::process::Command;
    let mut c = Command::new("sc");
    c.args(["start", name]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.output().map(|_| ())
}

// ---- Honest status reporting ------------------------------------------------

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct DefenderDetails {
    /// Tri-state overall verdict (same as `status()`).
    pub state: TweakState,
    /// False when Defender has been stripped from the system entirely —
    /// nothing left to toggle, and "partial" must not be reported.
    pub installed: bool,
    /// Tamper Protection — `true` means Windows will roll back or ignore most
    /// changes until the user turns it off manually in Windows Security.
    /// `None` = could not determine.
    pub tamper_protection: Option<bool>,
    /// Realtime monitoring currently active (best-effort live query).
    pub realtime_active: Option<bool>,
    /// How many of the tracked services are set to disabled.
    pub services_disabled: usize,
    /// How many tracked services exist on this machine.
    pub services_present: usize,
    /// How many of our policy values are in the "disabled" position.
    pub policies_applied: usize,
    pub policies_total: usize,
}

const FEATURES_KEY: &str = r"SOFTWARE\Microsoft\Windows Defender\Features";

/// Tamper Protection state. The value is documented by observation:
/// 5 = on, 0/4 = off; missing key = unknown.
pub fn tamper_protection() -> Option<bool> {
    let v = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(FEATURES_KEY)
        .ok()
        .and_then(|k| k.get_value::<u32, _>("TamperProtection").ok())?;
    Some(v == 5)
}

/// Live realtime-protection query — relatively slow (spawns PowerShell), so
/// callers should only use it for the dedicated Defender page.
pub fn realtime_active() -> Option<bool> {
    use std::process::Command;
    let mut c = Command::new("powershell");
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "(Get-MpComputerStatus).RealTimeProtectionEnabled",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_lowercase();
    Some(s.starts_with("true"))
}

fn policies_applied_count() -> usize {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut n = 0;
    for (path, name, val) in POLICIES {
        let cur = hklm
            .open_subkey(path)
            .ok()
            .and_then(|k| k.get_value::<u32, _>(*name).ok());
        if cur == Some(*val) {
            n += 1;
        }
    }
    n
}

pub fn details() -> DefenderDetails {
    let present = SERVICES
        .iter()
        .filter(|(n, _)| read_svc_start(n).is_some())
        .count();
    DefenderDetails {
        state: status(),
        installed: installed(),
        tamper_protection: tamper_protection(),
        realtime_active: realtime_active(),
        services_disabled: services_disabled_count(),
        services_present: present,
        policies_applied: policies_applied_count(),
        policies_total: POLICIES.len(),
    }
}
