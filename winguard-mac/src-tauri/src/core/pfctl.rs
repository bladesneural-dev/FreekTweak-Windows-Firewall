//! Firewall on macOS — honest scope. Per-application outbound blocking is
//! impossible from user space without a Network Extension (that is what
//! Little Snitch/LuLu ship), so FreekTweak implements what IS solid:
//!
//!   1. Endpoint blocking — any IPv4/IPv6 host dropped in both directions
//!      system-wide through a dedicated `pf` anchor ("freektweak"). This is
//!      what the Connection Web's "block this address" uses.
//!   2. The built-in Application Firewall toggle + stealth mode (incoming
//!      connection policy managed by macOS itself).
//!
//! Rules persist in `pf-rules.json` and are re-applied whenever they change;
//! pf survives reboots because the anchor lives in /etc/pf.anchors and
//! /etc/pf.conf references it (original backed up once).

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

const ANCHOR: &str = "freektweak";
const ANCHOR_FILE: &str = "/etc/pf.anchors/freektweak";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PfRule {
    pub ip: String,
    pub note: String,
    pub ts: u64,
}

fn store_path() -> std::path::PathBuf {
    super::settings::data_dir().join("pf-rules.json")
}

fn lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_rules() -> Vec<PfRule> {
    std::fs::read_to_string(store_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_rules(rules: &[PfRule]) {
    let p = store_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&p, serde_json::to_string_pretty(rules).unwrap_or_default());
}

pub fn blocked_ips() -> Vec<String> {
    load_rules().into_iter().map(|r| r.ip).collect()
}

pub fn list() -> Vec<PfRule> {
    load_rules()
}

fn valid_ip(ip: &str) -> bool {
    super::geoip::ip_u32(ip).is_some() || (ip.contains(':') && ip.len() >= 2 && ip.len() <= 45)
}

/// Write the anchor file + make sure pf.conf loads it + reload. Needs admin;
/// everything goes through one elevated script.
fn apply(rules: &[PfRule]) -> Result<(), String> {
    let mut body = String::new();
    for r in rules {
        if valid_ip(&r.ip) {
            body.push_str(&format!("block drop out quick from any to {}\n", r.ip));
            body.push_str(&format!("block drop in quick from {} to any\n", r.ip));
        }
    }
    // base64 the anchor body into the script so quoting can never break
    let b64 = base64(body.as_bytes());
    let script = format!(
        "set -e\n\
         mkdir -p /etc/pf.anchors\n\
         echo '{b64}' | base64 -D > {ANCHOR_FILE}\n\
         chmod 644 {ANCHOR_FILE}\n\
         if ! grep -q 'freektweak' /etc/pf.conf 2>/dev/null; then\n\
           cp -n /etc/pf.conf /etc/pf.conf.freektweak-backup 2>/dev/null || true\n\
           printf '\\nanchor \"{ANCHOR}\"\\nload anchor \"{ANCHOR}\" from \"/etc/pf.anchors/freektweak\"\\n' >> /etc/pf.conf\n\
         fi\n\
         pfctl -E 2>/dev/null || true\n\
         pfctl -a {ANCHOR} -f {ANCHOR_FILE} 2>&1 || pfctl -f /etc/pf.conf 2>&1 || true\n\
         echo ok"
    );
    super::admin::run_admin(&script)?;
    Ok(())
}

/// Block one endpoint IP system-wide (both directions).
pub fn block_ip(ip: &str, note: &str) -> Result<(), String> {
    let ip = ip.trim();
    if !valid_ip(ip) {
        return Err("invalid ip".into());
    }
    let _g = lock().lock().unwrap();
    let mut rules = load_rules();
    if rules.iter().any(|r| r.ip == ip) {
        return Ok(());
    }
    rules.push(PfRule {
        ip: ip.to_string(),
        note: note.to_string(),
        ts: now_secs(),
    });
    apply(&rules)?;
    save_rules(&rules);
    super::events::log("block", note, 0, "", ip, "pf endpoint block");
    Ok(())
}

pub fn unblock_ip(ip: &str) -> Result<(), String> {
    let _g = lock().lock().unwrap();
    let mut rules = load_rules();
    rules.retain(|r| r.ip != ip);
    apply(&rules)?;
    save_rules(&rules);
    super::events::log("unblock", "", 0, "", ip, "pf endpoint unblock");
    Ok(())
}

pub fn clear_all() -> Result<(), String> {
    let _g = lock().lock().unwrap();
    apply(&[])?;
    save_rules(&[]);
    Ok(())
}

// ---------- built-in Application Firewall ----------

pub fn appfw_state() -> String {
    let out = super::admin::output(
        "/usr/libexec/ApplicationFirewall/socketfilterfw",
        &["--getglobalstate"],
    );
    if out.contains("enabled") {
        "on".into()
    } else if out.contains("disabled") {
        "off".into()
    } else {
        "unknown".into()
    }
}

pub fn stealth_state() -> bool {
    super::admin::output(
        "/usr/libexec/ApplicationFirewall/socketfilterfw",
        &["--getstealthmode"],
    )
    .contains("enabled")
}

pub fn appfw_set(on: bool) -> Result<(), String> {
    let v = if on { "on" } else { "off" };
    super::admin::run_admin(&format!(
        "/usr/libexec/ApplicationFirewall/socketfilterfw --setglobalstate {v}"
    ))?;
    Ok(())
}

pub fn stealth_set(on: bool) -> Result<(), String> {
    let v = if on { "on" } else { "off" };
    super::admin::run_admin(&format!(
        "/usr/libexec/ApplicationFirewall/socketfilterfw --setstealthmode {v}"
    ))?;
    Ok(())
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}
