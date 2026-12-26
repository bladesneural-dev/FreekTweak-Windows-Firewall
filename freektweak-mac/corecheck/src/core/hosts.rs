//! Telemetry/ads/trackers blocking through `/etc/hosts` — same idea as the
//! Windows build: a marked block appended to the file, lists compiled in from
//! `lists/*.txt` (`#` comments and inline comments supported). Writes need
//! admin (one password prompt per apply/revert); the DNS cache is flushed
//! right after so changes take effect immediately.

const HOSTS: &str = "/etc/hosts";
const MARK_START: &str = "# --- FreekTweak start ---";
const MARK_END: &str = "# --- FreekTweak end ---";

const TELEMETRY: &str = include_str!("../../lists/telemetry.txt");
const ADS: &str = include_str!("../../lists/ads.txt");
const TRACKERS: &str = include_str!("../../lists/trackers.txt");

fn domains_of(list: &str) -> Vec<String> {
    list.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn count(telemetry: bool, ads: bool, trackers: bool) -> usize {
    let mut n = 0;
    if telemetry {
        n += domains_of(TELEMETRY).len();
    }
    if ads {
        n += domains_of(ADS).len();
    }
    if trackers {
        n += domains_of(TRACKERS).len();
    }
    n
}

pub fn applied() -> bool {
    std::fs::read_to_string(HOSTS)
        .map(|t| t.contains(MARK_START))
        .unwrap_or(false)
}

fn build_block(telemetry: bool, ads: bool, trackers: bool) -> String {
    let mut out = String::new();
    for (on, list, title) in [
        (telemetry, TELEMETRY, "telemetry"),
        (ads, ADS, "ads"),
        (trackers, TRACKERS, "trackers"),
    ] {
        if !on {
            continue;
        }
        out.push_str(&format!("# {title}\n"));
        for d in domains_of(list) {
            out.push_str(&format!("0.0.0.0 {d}\n::0 {d}\n"));
        }
    }
    out
}

fn strip_marked(content: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for line in content.lines() {
        if line.trim() == MARK_START {
            skip = true;
            continue;
        }
        if line.trim() == MARK_END {
            skip = false;
            continue;
        }
        if !skip {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim_end().to_string() + "\n"
}

fn write_hosts(content: &str) -> Result<(), String> {
    let b64 = base64(content.as_bytes());
    let script = format!(
        "set -e\n\
         cp -n /etc/hosts /etc/hosts.freektweak-backup 2>/dev/null || true\n\
         echo '{b64}' | base64 -D > /etc/hosts\n\
         dscacheutil -flushcache 2>/dev/null || true\n\
         killall -HUP mDNSResponder 2>/dev/null || true\n\
         echo ok"
    );
    super::admin::run_admin(&script)?;
    Ok(())
}

pub fn apply(telemetry: bool, ads: bool, trackers: bool) -> Result<usize, String> {
    let original = std::fs::read_to_string(HOSTS).unwrap_or_default();
    let clean = strip_marked(&original);
    let block = build_block(telemetry, ads, trackers);
    let n = block.lines().filter(|l| !l.starts_with('#')).count() / 2;
    let merged = if block.trim().is_empty() {
        clean
    } else {
        format!("{}\n{}\n{}{}\n", clean.trim_end(), MARK_START, block, MARK_END)
    };
    write_hosts(&merged)?;
    super::watch::note_internal_change();
    super::events::log("hosts", "", 0, "", "", &format!("applied {n} blocked domains"));
    Ok(n)
}

pub fn restore() -> Result<(), String> {
    let original = std::fs::read_to_string(HOSTS).unwrap_or_default();
    write_hosts(&strip_marked(&original))?;
    super::watch::note_internal_change();
    super::events::log("hosts", "", 0, "", "", "block removed");
    Ok(())
}

/// Raw hash input for the watcher — the file content with our own managed
/// block removed, so the watcher only fires on FOREIGN edits.
pub fn foreign_content() -> String {
    std::fs::read_to_string(HOSTS)
        .map(|t| strip_marked(&t))
        .unwrap_or_default()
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
