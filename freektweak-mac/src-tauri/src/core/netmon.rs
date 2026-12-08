//! Live network data plane for macOS — no kernel extensions, no helpers.
//!
//! Connections come from `lsof -i -nP -F pcn` (preinstalled, machine-readable
//! output, per-PID network endpoints for every user process). Traffic
//! counters from `netstat -ibn`. Process paths from `ps`. LAN neighbours from
//! the system ARP cache (`arp -a`). All of these work without root for
//! reading; blocking is pfctl's job.

use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Sock {
    pub pid: u32,
    pub cmd: String,   // process command name (basename-ish)
    pub proto: String, // "TCP" | "UDP"
    pub local: String, // "ip:port" ("*:port" for listeners)
    pub remote: String, // "ip:port" or ""
    pub state: String, // ESTABLISHED | LISTEN | CONNECTED | "" …
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Counters {
    pub rx: u64,
    pub tx: u64,
}

/// Parse `lsof` machine output. `lsof` exits non-zero whenever any single
/// process vanishes mid-scan — that still yields perfectly good partial data,
/// so we never treat its exit code as fatal.
pub fn sockets() -> Vec<Sock> {
    let text = super::admin::output(
        "lsof",
        &["-n", "-P", "+c", "0", "-i", "TCP", "-i", "UDP", "-F", "pcn"],
    );
    parse_lsof(&text)
}

fn parse_lsof(text: &str) -> Vec<Sock> {
    let mut out = Vec::new();
    let mut pid: u32 = 0;
    let mut cmd = String::new();
    for line in text.lines() {
        if line.len() < 2 {
            continue;
        }
        let (tag, val) = line.split_at(1);
        match tag {
            "p" => {
                pid = val.parse().unwrap_or(0);
                cmd.clear();
            }
            "c" => {
                if cmd.is_empty() {
                    cmd = val.trim().to_string();
                }
            }
            "n" => {
                if pid == 0 {
                    continue;
                }
                if let Some(s) = parse_net_line(val, pid, &cmd) {
                    out.push(s);
                }
            }
            _ => {}
        }
    }
    out
}

/// One network record: `1.2.3.4:5000->5.6.7.8:443 (ESTABLISHED)` or
/// `*:80 (LISTEN)` or `192.168.1.2:123` (UDP, no state).
fn parse_net_line(raw: &str, pid: u32, cmd: &str) -> Option<Sock> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let (eps, state) = match raw.find('(') {
        Some(i) => (
            raw[..i].trim(),
            raw[i..].trim_matches(['(', ')']).trim().to_string(),
        ),
        None => (raw, String::new()),
    };
    let (local, remote) = match eps.split_once("->") {
        Some((l, r)) => (norm_ep(l), norm_ep(r)),
        None => (norm_ep(eps), String::new()),
    };
    if local.is_empty() {
        return None;
    }
    // lsof does not print the protocol in -F mode; infer from state and
    // typical shapes: TCP shows states (LISTEN/ESTABLISHED/…), UDP is bare.
    let proto = if state.is_empty() { "UDP" } else { "TCP" }.to_string();
    Some(Sock {
        pid,
        cmd: cmd.to_string(),
        proto,
        local,
        remote,
        state,
    })
}

fn norm_ep(ep: &str) -> String {
    let ep = ep.trim();
    if ep.is_empty() {
        return String::new();
    }
    // lsof renders "host:port"; IPv6 arrives as [::1]:80 or addr%en0 — keep it
    // simple, IPv4 is what we display deeply.
    ep.to_string()
}

/// Per-process executable paths: `ps -eo pid=,comm=`. On macOS `comm` is the
/// full path to the binary for most processes.
pub fn proc_paths() -> HashMap<u32, String> {
    let text = super::admin::output("ps", &["-eo", "pid=,comm="]);
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let pid: u32 = match parts.next().and_then(|p| p.trim().parse().ok()) {
            Some(p) => p,
            None => continue,
        };
        if let Some(path) = parts.next() {
            let path = path.trim();
            if !path.is_empty() {
                map.insert(pid, path.to_string());
            }
        }
    }
    map
}

/// Total bytes in/out across physical interfaces since boot.
pub fn counters() -> Counters {
    let text = super::admin::output("netstat", &["-ibn"]);
    let mut c = Counters::default();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        // Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll
        if cols.len() < 10 {
            continue;
        }
        let name = cols[0];
        if !name.starts_with("en") && !name.starts_with("utun") {
            continue;
        }
        // count each interface once — the <Link#> row is the physical one
        if !cols[2].starts_with("<Link") {
            continue;
        }
        c.rx += cols[6].parse::<u64>().unwrap_or(0);
        c.tx += cols[9].parse::<u64>().unwrap_or(0);
    }
    c
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ArpRow {
    pub ip: String,
    pub mac: String,
    pub kind: String, // "static" | "dynamic"
}

/// LAN neighbours from the system ARP cache.
pub fn arp_rows() -> Vec<ArpRow> {
    let text = super::admin::output("arp", &["-a"]);
    let mut out = Vec::new();
    for line in text.lines() {
        // "? (192.168.1.1) at 0:11:22:33:44:55 on en0 ifscope [ethernet]"
        let ip = match (line.find('('), line.find(')')) {
            (Some(a), Some(b)) if b > a => line[a + 1..b].to_string(),
            _ => continue,
        };
        let mac = line
            .split(" at ")
            .nth(1)
            .and_then(|t| t.split_whitespace().next())
            .unwrap_or("");
        if mac == "(incomplete)" || mac.is_empty() || mac == "ff:ff:ff:ff:ff:ff" {
            continue;
        }
        out.push(ArpRow {
            ip,
            mac: mac.to_string(),
            kind: if line.contains("permanent") { "static" } else { "dynamic" }.to_string(),
        });
    }
    out
}
