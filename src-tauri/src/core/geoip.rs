//! IP → ISO-3166 alpha-2 country code (plus `"LAN"` for private ranges).
//!
//! Two sources work together:
//!   1. Embedded binary IPv4 GeoIP table (`lists/geoip4.bin`, ~340k RIR/ASN
//!      transitions across 250 countries). Binary-searched in place on static
//!      bytes in ~40 ns with zero heap allocations and 100% offline coverage.
//!   2. Optional `ip-api.com/batch` refinement (toggle in Settings, OFF by
//!      default for privacy). When enabled, offline results are returned
//!      immediately on frame 1 while background batch queries refine anycast /
//!      cloud physical server locations in cache.
//!
//! Note: Windows Segoe UI Emoji intentionally omits regional-indicator flag
//! glyphs, so we return clean uppercase ISO codes (`"US"`, `"DE"`, `"RU"`, …)
//! and render crisp vector SVG flags in the frontend.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

static DB: &[u8] = include_bytes!("../../lists/geoip4.bin");

/// Curated overrides for well-known anycast / DC prefixes whose legal WHOIS
/// country differs from the actual service operator / datacenter location.
const OVERRIDES: &[(u32, u8, &str)] = &[
    (0x0101_0100, 24, "US"), // 1.1.1.0/24 Cloudflare DNS (APNIC research lease)
    (0x0100_0000, 24, "US"), // 1.0.0.0/24 Cloudflare DNS
    (0x0808_0800, 24, "US"), // 8.8.8.0/24 Google DNS
    (0x0808_0400, 24, "US"), // 8.8.4.0/24 Google DNS
    (0x959A_A000, 20, "NL"), // 149.154.160.0/20 Telegram DC2 Amsterdam
    (0x5B6C_3800, 22, "NL"), // 91.108.56.0/22 Telegram DC4 Amsterdam
];

/// IPv4 dotted-quad (optionally with `:port` or `[ipv6]` stripped) → u32 BE.
pub fn ip_u32(raw: &str) -> Option<u32> {
    let ip = raw.split(':').next().unwrap_or(raw).trim();
    let mut parts = ip.split('.');
    let a: u8 = parts.next()?.parse().ok()?;
    let b: u8 = parts.next()?.parse().ok()?;
    let c: u8 = parts.next()?.parse().ok()?;
    let d: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(u32::from_be_bytes([a, b, c, d]))
}

fn db_lookup(ip: u32) -> Option<&'static str> {
    if DB.len() < 10 || &DB[0..4] != b"FTG4" {
        return None;
    }
    let dict_len = u16::from_le_bytes([DB[4], DB[5]]) as usize;
    let count_off = 6 + dict_len * 2;
    if DB.len() < count_off + 4 {
        return None;
    }
    let count = u32::from_le_bytes([
        DB[count_off],
        DB[count_off + 1],
        DB[count_off + 2],
        DB[count_off + 3],
    ]) as usize;
    let table_off = count_off + 4;
    if DB.len() < table_off + count * 5 || count == 0 {
        return None;
    }

    let entry_ip = |i: usize| -> u32 {
        let o = table_off + i * 5;
        u32::from_be_bytes([DB[o], DB[o + 1], DB[o + 2], DB[o + 3]])
    };

    // Binary search for the last transition with start_ip <= ip.
    let mut lo = 0usize;
    let mut hi = count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if entry_ip(mid) <= ip {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        return None;
    }
    let idx = DB[table_off + (lo - 1) * 5 + 4] as usize;
    if idx == 0 || idx > dict_len {
        return None;
    }
    let cc_off = 6 + (idx - 1) * 2;
    std::str::from_utf8(&DB[cc_off..cc_off + 2]).ok()
}

/// Offline country code for an IPv4 address (`"LAN"` for private networks,
/// `None` for loopback / unspecified / multicast / unallocated).
pub fn cc_for(ip: &str) -> Option<&'static str> {
    let v = ip_u32(ip)?;
    let top = v >> 24;
    if top == 0 || top == 127 || top >= 224 {
        return None;
    }
    if top == 10
        || (v >> 20) == 0xAC1 // 172.16.0.0/12
        || (v >> 16) == 0xC0A8 // 192.168.0.0/16
        || (v >> 16) == 0xA9FE // 169.254.0.0/16
        || (v >> 22) == 0x0191 // 100.64.0.0/10 CGNAT
    {
        return Some("LAN");
    }
    for &(base, bits, cc) in OVERRIDES {
        let shift = 32 - bits;
        if (v >> shift) == (base >> shift) {
            return Some(cc);
        }
    }
    db_lookup(v)
}

// ---------- optional online lookup (ip-api.com/batch) ------------------------

struct Online {
    cache: HashMap<String, String>, // ip -> ISO code ("" = negative hit)
    pending: HashSet<String>,
    in_flight: bool,
    last_call: u64,
}

fn online() -> &'static Mutex<Online> {
    static O: OnceLock<Mutex<Online>> = OnceLock::new();
    O.get_or_init(|| {
        Mutex::new(Online {
            cache: HashMap::new(),
            pending: HashSet::new(),
            in_flight: false,
            last_call: 0,
        })
    })
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Resolve a batch of IPs → country code (`"US"`, `"RU"`, `"LAN"`, …).
/// Offline DB always answers immediately; when `geoip_online` is enabled in
/// Settings, uncached public IPs are also queued for background refinement via
/// `ip-api.com/batch` so subsequent polls reflect physical server geolocation.
pub fn resolve(ips: &[String]) -> HashMap<String, String> {
    let online_enabled = super::settings::load().geoip_online;
    let mut out = HashMap::with_capacity(ips.len());
    let mut to_query = Vec::new();

    {
        let o = online().lock().unwrap();
        for raw in ips {
            let ip = raw.split(':').next().unwrap_or(raw).trim();
            if ip.is_empty() {
                continue;
            }
            if online_enabled {
                if let Some(cc) = o.cache.get(ip) {
                    if !cc.is_empty() {
                        out.insert(ip.to_string(), cc.clone());
                        continue;
                    }
                }
            }
            if let Some(cc) = cc_for(ip) {
                out.insert(ip.to_string(), cc.to_string());
                if online_enabled
                    && cc != "LAN"
                    && !o.cache.contains_key(ip)
                    && !o.pending.contains(ip)
                {
                    to_query.push(ip.to_string());
                }
            } else if online_enabled && ip_u32(ip).is_some() && !o.cache.contains_key(ip) && !o.pending.contains(ip) {
                to_query.push(ip.to_string());
            }
        }
    }

    if online_enabled && !to_query.is_empty() {
        schedule_online(to_query);
    }
    out
}

fn schedule_online(ips: Vec<String>) {
    let batch: Vec<String>;
    {
        let mut o = online().lock().unwrap();
        let now = now_secs();
        if o.in_flight || now.saturating_sub(o.last_call) < 15 {
            return;
        }
        batch = ips
            .into_iter()
            .filter(|i| !o.cache.contains_key(i) && !o.pending.contains(i))
            .take(80)
            .collect();
        if batch.is_empty() {
            return;
        }
        o.in_flight = true;
        o.last_call = now;
        for ip in &batch {
            o.pending.insert(ip.clone());
        }
    }
    std::thread::spawn(move || {
        fetch_online(&batch);
        let mut o = online().lock().unwrap();
        for ip in &batch {
            o.pending.remove(ip);
            o.cache.entry(ip.clone()).or_default();
        }
        o.in_flight = false;
    });
}

fn fetch_online(ips: &[String]) {
    let clean: Vec<String> = ips
        .iter()
        .filter(|i| ip_u32(i).is_some())
        .cloned()
        .collect();
    if clean.is_empty() {
        return;
    }
    let body = format!(
        "[{}]",
        clean
            .iter()
            .map(|i| format!("{{\"query\":\"{i}\"}}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $b=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{}')); \
         $r=Invoke-RestMethod 'http://ip-api.com/batch?fields=status,query,countryCode' -Method Post -Body $b -TimeoutSec 7; \
         foreach($x in $r){{ if($x.status -eq 'success'){{ Write-Output ($x.query + '|' + $x.countryCode) }} }}",
        base64_encode(body.as_bytes())
    );
    let mut c = std::process::Command::new("powershell");
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &script,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let Ok(out) = c.output() {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut o = online().lock().unwrap();
        for line in text.lines() {
            if let Some((ip, cc)) = line.trim().split_once('|') {
                let cc = cc.trim().to_ascii_uppercase();
                if ip_u32(ip).is_some() && cc.len() == 2 {
                    o.cache.insert(ip.to_string(), cc);
                }
            }
        }
    }
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_db_resolves_global_ips() {
        assert_eq!(cc_for("1.1.1.1"), Some("US"));
        assert_eq!(cc_for("8.8.8.8"), Some("US"));
        assert_eq!(cc_for("77.88.55.88"), Some("RU"));
        assert_eq!(cc_for("46.4.84.1"), Some("DE"));
        assert_eq!(cc_for("149.154.167.99"), Some("NL"));
        assert_eq!(cc_for("192.168.1.1"), Some("LAN"));
        assert_eq!(cc_for("10.0.0.5"), Some("LAN"));
        assert_eq!(cc_for("127.0.0.1"), None);
    }
}
