//! Reverse-DNS names for remote IPs with a negative/positive cache.
//! Uses `dig -x` (preinstalled on macOS) with a short timeout so a dead
//! resolver can never stall the UI thread — misses cache as empty and
//! retried lookups are cheap.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn cache() -> &'static Mutex<HashMap<String, String>> {
    static C: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reverse-DNS for `ip`, or None when unknown. Cached — repeated calls free.
pub fn lookup(ip: &str) -> Option<String> {
    if ip.is_empty() || ip.starts_with("127.") || ip == "::1" {
        return None;
    }
    // private addresses rarely have PTRs — short-circuit
    if super::geoip::cc_for(ip) == Some("LAN") {
        return None;
    }
    {
        let c = cache().lock().unwrap();
        if let Some(v) = c.get(ip) {
            return if v.is_empty() { None } else { Some(v.clone()) };
        }
    }
    let out = std::process::Command::new("dig")
        .args(["+short", "+time=1", "+tries=1", "-x", ip])
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches('.')
        .to_string();
    let mut c = cache().lock().unwrap();
    if c.len() > 4096 {
        c.clear();
    }
    if name.is_empty() {
        c.insert(ip.to_string(), String::new());
        None
    } else {
        c.insert(ip.to_string(), name.clone());
        Some(name)
    }
}
