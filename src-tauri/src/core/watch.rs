//! Background system watcher — the GlassWire-style "things changed" sensor.
//!
//! One thread probes cheap signals every ~5s (hosts file, DNS/proxy/firewall
//! settings, autoruns, watched registry values) and heavier ones on slower
//! cadences (LAN devices ~30s, scheduled tasks ~90s, release check ~1h).
//! Diffs become `NetEvent`s in the shared notification queue — the frontend
//! turns them into toasts/OS notifications gated by the per-kind alert
//! toggles — and are written to the persistent event journal.
//!
//! Mutations the app performs itself would look identical to outside tampering,
//! so every internal mutation calls `note_internal_change()` — it simply
//! refreshes the baseline, keeping the watcher quiet about our own edits.

use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub ip: String,
    pub mac: String,
    pub kind: String,
}

/// Security-relevant registry values worth watching (hive, path, value, label).
#[cfg(windows)]
const WATCHED_VALUES: &[(&str, &str, &str, &str)] = &[
    (r"SOFTWARE\Microsoft\Windows Defender", "DisableAntiSpyware", "Defender", "windef"),
    (r"SOFTWARE\Microsoft\Windows Defender\Features", "TamperProtection", "Tamper Protection", "tamper"),
    (r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", "EnableLUA", "UAC", "uac"),
    (r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU", "NoAutoUpdate", "Windows Update policy", "wupol"),
    (r"SYSTEM\CurrentControlSet\Services\WinDefend", "Start", "Defender service", "svc_windef"),
    (r"SYSTEM\CurrentControlSet\Services\wuauserv", "Start", "Windows Update service", "svc_wu"),
    (r"SYSTEM\CurrentControlSet\Services\MpsSvc", "Start", "Firewall service", "svc_mpssvc"),
    (r"SYSTEM\CurrentControlSet\Services\WinDefend\WdNisSvc", "Start", "Defender network inspection", "svc_nis"),
];

struct State {
    started: bool,
    // baselines — Option so the first successful probe only seeds, no alert
    hosts: Option<u64>,
    dns: Option<u64>,
    proxy: Option<u64>,
    firewall: Option<u64>,
    registry: BTreeMap<&'static str, u64>,
    autorun: Option<BTreeMap<String, String>>,
    tasks: Option<BTreeMap<String, String>>,
    devices: Option<BTreeMap<String, String>>,
    /// Latest release version we already reported (dedup across ticks).
    update_seen: String,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State {
            started: false,
            hosts: None,
            dns: None,
            proxy: None,
            firewall: None,
            registry: BTreeMap::new(),
            autorun: None,
            tasks: None,
            devices: None,
            update_seen: String::new(),
        })
    })
}

fn hash_of(parts: &[&str]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
    }
    h.finish()
}

// ---------- probes ----------------------------------------------------------

fn hosts_sig() -> Option<u64> {
    let p = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
        + r"\System32\drivers\etc\hosts";
    std::fs::read(p).ok().map(|b| {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        b.hash(&mut h);
        h.finish()
    })
}

#[cfg(windows)]
fn dns_sig() -> Option<u64> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let root = hklm
        .open_subkey(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces")
        .ok()?;
    let mut parts = Vec::new();
    for name in root.enum_keys().flatten() {
        if let Ok(k) = root.open_subkey(&name) {
            for v in ["NameServer", "DhcpNameServer", "ProfileNameServer"] {
                if let Ok(s) = k.get_value::<String, _>(v) {
                    parts.push(format!("{name}/{v}={s}"));
                }
            }
        }
    }
    // global fallback too
    if let Ok(k) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters") {
        if let Ok(s) = k.get_value::<String, _>("NameServer") {
            parts.push(format!("global={s}"));
        }
    }
    parts.sort();
    Some(hash_of(&parts.iter().map(|s| s.as_str()).collect::<Vec<_>>()))
}

#[cfg(not(windows))]
fn dns_sig() -> Option<u64> {
    None
}

#[cfg(windows)]
fn proxy_sig() -> Option<u64> {
    use winreg::enums::*;
    use winreg::RegKey;
    let k = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let en = k.get_value::<u32, _>("ProxyEnable").unwrap_or(0);
    let srv = k.get_value::<String, _>("ProxyServer").unwrap_or_default();
    let ovr = k.get_value::<String, _>("ProxyOverride").unwrap_or_default();
    Some(hash_of(&[&en.to_string(), &srv, &ovr]))
}

#[cfg(not(windows))]
fn proxy_sig() -> Option<u64> {
    None
}

#[cfg(windows)]
fn firewall_sig() -> Option<u64> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let base = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";
    let mut parts = Vec::new();
    for prof in ["StandardProfile", "PublicProfile", "DomainProfile"] {
        let v = hklm
            .open_subkey(format!(r"{base}\{prof}"))
            .and_then(|k| k.get_value::<u32, _>("EnableFirewall"))
            .unwrap_or(u32::MAX);
        parts.push(format!("{prof}={v}"));
    }
    Some(hash_of(&parts.iter().map(|s| s.as_str()).collect::<Vec<_>>()))
}

#[cfg(not(windows))]
fn firewall_sig() -> Option<u64> {
    None
}

#[cfg(windows)]
fn registry_sig() -> BTreeMap<&'static str, u64> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut m = BTreeMap::new();
    for (path, value, _label, tag) in WATCHED_VALUES {
        let sig = hklm
            .open_subkey(path)
            .and_then(|k| k.get_raw_value(value))
            .map(|v| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                format!("{:?}", v).hash(&mut h);
                h.finish()
            })
            .unwrap_or(0); // absent key/value — a distinct state, not "unknown"
        m.insert(*tag, sig);
    }
    m
}

#[cfg(not(windows))]
fn registry_sig() -> BTreeMap<&'static str, u64> {
    BTreeMap::new()
}

#[cfg(windows)]
fn watched_label(tag: &str) -> &'static str {
    WATCHED_VALUES
        .iter()
        .find(|w| w.3 == tag)
        .map(|w| w.2)
        .unwrap_or("registry value")
}

#[cfg(not(windows))]
fn watched_label(_tag: &str) -> &'static str {
    "registry value"
}

/// Scheduled tasks as `name -> status`. schtasks CSV on RU systems comes out
/// in the OEM codepage — lossy decode still diffs correctly.
fn tasks_map() -> Option<BTreeMap<String, String>> {
    let mut c = std::process::Command::new("schtasks");
    c.args(["/query", "/fo", "csv", "/nh"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut m = BTreeMap::new();
    for line in text.lines() {
        // "TaskName","Next Run Time","Status"[,...]
        let cols: Vec<&str> = line.split("\",\"").collect();
        if cols.len() < 3 {
            continue;
        }
        let name = cols[0].trim_matches('"').to_string();
        let status = cols[2].trim_matches('"').to_string();
        m.insert(name, status);
    }
    if m.is_empty() {
        None
    } else {
        Some(m)
    }
}

fn devices_map() -> BTreeMap<String, String> {
    super::nettable::arp_rows()
        .into_iter()
        .filter(|r| {
            !r.ip.starts_with("224.") && !r.ip.starts_with("239.") && !r.ip.ends_with(".255")
        })
        .map(|r| (r.ip, r.mac))
        .collect()
}

/// Current LAN devices for the UI.
pub fn lan_devices() -> Vec<Device> {
    super::nettable::arp_rows()
        .into_iter()
        .map(|r| Device {
            ip: r.ip,
            mac: r.mac,
            kind: r.kind.to_string(),
        })
        .collect()
}

// ---------- event plumbing --------------------------------------------------

fn emit(kind: &str, subject: &str, detail: &str) {
    super::stats::push_event(kind, subject, "", detail);
    super::events::log(kind, subject, 0, "", "", detail);
}

/// Re-read all cheap baselines — call right after WE mutate the system so the
/// watcher does not flag our own edits as outside tampering.
pub fn note_internal_change() {
    let mut g = state().lock().unwrap();
    if !g.started {
        return; // baseline will be seeded on first tick anyway
    }
    g.hosts = hosts_sig();
    g.dns = dns_sig();
    g.proxy = proxy_sig();
    g.firewall = firewall_sig();
    g.registry = registry_sig();
    g.autorun = Some(super::autorun::snapshot());
}

// ---------- diffing ---------------------------------------------------------

/// Diff two name→value maps; emits one event per change, collapsing floods.
fn diff_map(kind: &str, noun: &str, prev: &BTreeMap<String, String>, cur: &BTreeMap<String, String>) {
    let mut changes = Vec::new();
    for (k, v) in cur {
        match prev.get(k) {
            None => changes.push(format!("{k} (+)")),
            Some(old) if old != v => changes.push(format!("{k} (~)")),
            _ => {}
        }
    }
    for k in prev.keys() {
        if !cur.contains_key(k) {
            changes.push(format!("{k} (-)"));
        }
    }
    if changes.is_empty() {
        return;
    }
    if changes.len() <= 5 {
        for c in changes {
            let (what, how) = c.rsplit_once(' ').unwrap_or((&c, ""));
            emit(kind, what, &format!("{noun} {how}"));
        }
    } else {
        emit(
            kind,
            noun,
            &format!("{} changes: {}", changes.len(), changes[..5].join("; ")),
        );
    }
}

// ---------- thread ----------------------------------------------------------

pub fn ensure_started() {
    {
        let mut g = state().lock().unwrap();
        if g.started {
            return;
        }
        g.started = true;
    }
    std::thread::spawn(|| {
        let mut tick: u64 = 0;
        // Seed baselines before the loop body alerts — first contact only.
        {
            let mut g = state().lock().unwrap();
            g.hosts = hosts_sig();
            g.dns = dns_sig();
            g.proxy = proxy_sig();
            g.firewall = firewall_sig();
            g.registry = registry_sig();
            g.autorun = Some(super::autorun::snapshot());
            g.tasks = tasks_map();
            g.devices = Some(devices_map());
        }
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            tick = tick.wrapping_add(1);

            // --- cheap scalar probes every tick ---
            let mut g = state().lock().unwrap();
            if let Some(h) = hosts_sig() {
                if g.hosts.replace(h) != Some(h) {
                    emit("hosts_change", "hosts", "hosts file modified outside FreekTweak");
                }
            }
            if let Some(s) = dns_sig() {
                if g.dns.replace(s) != Some(s) {
                    emit("dns_change", "DNS", "DNS servers changed");
                }
            }
            if let Some(s) = proxy_sig() {
                if g.proxy.replace(s) != Some(s) {
                    emit("proxy_change", "proxy", "system proxy settings changed");
                }
            }
            if let Some(s) = firewall_sig() {
                if g.firewall.replace(s) != Some(s) {
                    emit("firewall_change", "firewall", "firewall state changed on a profile");
                }
            }
            let reg = registry_sig();
            for (tag, sig) in reg {
                let prev = g.registry.insert(tag, sig);
                if let Some(p) = prev {
                    if p != sig {
                        emit("registry_change", watched_label(tag), "watched registry value changed");
                    }
                }
            }
            let cur_ar = super::autorun::snapshot();
            if let Some(prev) = g.autorun.replace(cur_ar.clone()) {
                diff_map("autorun_change", "autorun", &prev, &cur_ar);
            }
            drop(g);

            // --- LAN devices ~every 30s ---
            if tick % 6 == 0 {
                let cur = devices_map();
                let mut g = state().lock().unwrap();
                if let Some(prev) = g.devices.replace(cur.clone()) {
                    for (ip, mac) in &cur {
                        match prev.get(ip) {
                            None => emit("net_device", ip, &format!("device appeared — {mac}")),
                            Some(old) if old != mac => {
                                emit("net_device", ip, &format!("MAC changed {old} → {mac}"))
                            }
                            _ => {}
                        }
                    }
                    for ip in prev.keys() {
                        if !cur.contains_key(ip) {
                            emit("net_device", ip, "device left the network");
                        }
                    }
                }
            }

            // --- scheduled tasks ~every 90s ---
            if tick % 18 == 0 {
                if let Some(cur) = tasks_map() {
                    let mut g = state().lock().unwrap();
                    if let Some(prev) = g.tasks.replace(cur.clone()) {
                        diff_map("task_change", "task", &prev, &cur);
                    }
                }
            }

            // --- release check ~daily (and once shortly after boot) ---
            // tick period = 5s → 17280 ticks = 24h
            if tick == 6 || tick % 17280 == 0 {
                if super::settings::load().update_check {
                    if let Ok(info) = super::updater::check() {
                        let mut g = state().lock().unwrap();
                        if info.newer && info.latest != g.update_seen {
                            g.update_seen = info.latest.clone();
                            emit(
                                "update_available",
                                &info.latest,
                                &format!("FreekTweak {} → {}", info.current, info.latest),
                            );
                        }
                    }
                }
            }
        }
    });
}
