//! Background statistics sampler — the single place that talks to the OS on a
//! timer, so the UI only ever reads caches and never blocks on a process.
//!
//! Every second the worker:
//!   * reads cumulative byte counters (`GetIfTable` over iphlpapi),
//!   * enumerates TCP connections (`GetExtendedTcpTable` — same data
//!     `netstat -ano` prints, but with the owning PID and without spawning a
//!     process), joined with a Toolhelp32 PID→(name,path) map refreshed every
//!     few seconds,
//!   * aggregates per-application stats for the Statistics tab,
//!   * diffs connections against the previous tick to raise "new app" and
//!     "new connection" events for notifications.

use super::monitor::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default)]
pub struct Counters {
    pub rx: u64,
    pub tx: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppStat {
    pub pid: u32,
    pub process: String,
    pub path: String,
    pub established: u32,
    pub total: u32,
    pub remotes: Vec<String>,
    pub first_seen: u64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetEvent {
    /// "new_app" | "new_connection" | any watcher alert id
    /// (hosts_change, autorun_change, net_device, update_available, …)
    pub kind: String,
    pub pid: u32,
    pub process: String,
    pub path: String,
    pub remote: String,
    /// Human-readable detail for non-network kinds.
    pub detail: String,
    pub ts: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppHistoryEntry {
    pub process: String,
    pub path: String,
    pub pid: u32,
    pub first_seen: u64,
    pub last_seen: u64,
}

struct Cache {
    counters: Counters,
    pids: HashMap<u32, (String, String)>,
    conns: Vec<Connection>,
    apps: Vec<AppStat>,
    seen_apps: HashSet<String>,
    seen_conns: HashSet<String>,
    first_seen: HashMap<String, u64>,
    events: VecDeque<NetEvent>,
    /// First conn scan only seeds the seen-sets — whatever was already online
    /// at app start is baseline, not a "new" event worth alerting about.
    baseline_done: bool,
    started: bool,
}

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| {
        Mutex::new(Cache {
            counters: Counters::default(),
            pids: HashMap::new(),
            conns: Vec::new(),
            apps: Vec::new(),
            seen_apps: HashSet::new(),
            seen_conns: HashSet::new(),
            first_seen: HashMap::new(),
            events: VecDeque::new(),
            baseline_done: false,
            started: false,
        })
    })
}

const HISTORY_MAX: usize = 2000;
const HISTORY_FLUSH_SECS: u64 = 300;

struct ConnHistory {
    entries: HashMap<String, AppHistoryEntry>,
    dirty: bool,
    new_since_flush: bool,
    last_flush: u64,
}

fn history_path() -> std::path::PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    std::path::PathBuf::from(base).join("FreekTweak").join("apps.json")
}

fn normalize_hist_path(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn history_key(process: &str, path: &str) -> String {
    if path.is_empty() {
        format!("proc:{}", process.to_lowercase())
    } else {
        format!("path:{}", normalize_hist_path(path))
    }
}

fn canonical_history_path(pid: u32, process: &str, path: &str) -> String {
    if pid == 4 && process.eq_ignore_ascii_case("system") {
        "System".to_string()
    } else {
        path.to_string()
    }
}

fn upsert_history(
    entries: &mut HashMap<String, AppHistoryEntry>,
    process: &str,
    pid: u32,
    path: &str,
    ts: u64,
) {
    let process = process.trim();
    if process.is_empty() {
        return;
    }
    let path = canonical_history_path(pid, process, path);
    let key = history_key(process, &path);
    let e = entries.entry(key).or_insert_with(|| AppHistoryEntry {
        process: process.to_string(),
        path: path.clone(),
        pid,
        first_seen: ts,
        last_seen: ts,
    });
    e.first_seen = e.first_seen.min(ts);
    if ts >= e.last_seen {
        e.last_seen = ts;
        e.pid = pid;
        e.process = process.to_string();
    }
    if e.path.is_empty() && !path.is_empty() {
        e.path = path;
    }
}

fn load_conn_history() -> ConnHistory {
    let mut entries = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(history_path()) {
        if let Ok(saved) = serde_json::from_str::<Vec<AppHistoryEntry>>(&text) {
            for e in saved {
                upsert_history(&mut entries, &e.process, e.pid, &e.path, e.last_seen);
                if let Some(cur) = entries.get_mut(&history_key(
                    &e.process,
                    &canonical_history_path(e.pid, &e.process, &e.path),
                )) {
                    cur.first_seen = cur.first_seen.min(e.first_seen);
                }
            }
        }
    }
    for ev in super::events::list(1500) {
        if matches!(ev.kind.as_str(), "app" | "conn" | "new_app" | "new_connection")
            && !ev.remote.is_empty()
        {
            upsert_history(&mut entries, &ev.process, ev.pid, &ev.path, ev.ts);
        }
    }
    ConnHistory {
        entries,
        dirty: false,
        new_since_flush: false,
        last_flush: 0,
    }
}

fn conn_history() -> &'static Mutex<ConnHistory> {
    static H: OnceLock<Mutex<ConnHistory>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(load_conn_history()))
}

fn save_conn_history(hist: &ConnHistory) {
    let p = history_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut entries: Vec<AppHistoryEntry> = hist.entries.values().cloned().collect();
    entries.sort_by(|a, b| {
        a.process
            .to_lowercase()
            .cmp(&b.process.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    if let Ok(text) = serde_json::to_string_pretty(&entries) {
        let _ = std::fs::write(p, text);
    }
}

fn prune_history(entries: &mut HashMap<String, AppHistoryEntry>) {
    let excess = entries.len().saturating_sub(HISTORY_MAX);
    if excess == 0 {
        return;
    }
    let mut oldest: Vec<(String, u64)> = entries
        .iter()
        .map(|(k, e)| (k.clone(), e.last_seen))
        .collect();
    oldest.sort_by_key(|(_, ts)| *ts);
    for (key, _) in oldest.into_iter().take(excess) {
        entries.remove(&key);
    }
}

fn history_worthy_conn(c: &Connection) -> bool {
    matches!(
        c.state.as_str(),
        "ESTABLISHED" | "SYN_SENT" | "SYN_RCVD" | "FIN_WAIT1" | "FIN_WAIT2" | "CLOSE_WAIT" | "CLOSING" | "LAST_ACK"
    ) && !c.remote.is_empty()
        && !c.remote.starts_with("127.")
        && !c.remote.starts_with("0.0.0.0")
}

pub fn record_conn_history(conns: &[Connection]) {
    let now = now_secs();
    let mut hist = conn_history().lock().unwrap();
    for c in conns {
        if !history_worthy_conn(c) {
            continue;
        }
        let process = if c.process.trim().is_empty() {
            format!("PID {}", c.pid)
        } else {
            c.process.clone()
        };
        let path = canonical_history_path(c.pid, &process, &c.path);
        let key = history_key(&process, &path);
        let is_new = !hist.entries.contains_key(&key);
        upsert_history(&mut hist.entries, &process, c.pid, &path, now);
        hist.dirty = true;
        hist.new_since_flush |= is_new;
    }
    prune_history(&mut hist.entries);
    if hist.dirty
        && (hist.new_since_flush || now.saturating_sub(hist.last_flush) >= HISTORY_FLUSH_SECS)
    {
        save_conn_history(&hist);
        hist.dirty = false;
        hist.new_since_flush = false;
        hist.last_flush = now;
    }
}

pub fn app_history() -> Vec<AppHistoryEntry> {
    ensure_started();
    let hist = conn_history().lock().unwrap();
    let mut out: Vec<AppHistoryEntry> = hist.entries.values().cloned().collect();
    out.sort_by(|a, b| {
        b.last_seen
            .cmp(&a.last_seen)
            .then_with(|| a.process.to_lowercase().cmp(&b.process.to_lowercase()))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_pid_uses_firewall_keyword() {
        assert_eq!(canonical_history_path(4, "System", ""), "System");
        assert_eq!(canonical_history_path(4, "system", ""), "System");
        assert_eq!(canonical_history_path(1234, "System", ""), "");
        assert_eq!(
            canonical_history_path(1234, "app.exe", r"C:\Apps\app.exe"),
            r"C:\Apps\app.exe"
        );
    }

    #[test]
    fn history_upsert_merges_timestamps() {
        let mut entries = HashMap::new();
        upsert_history(&mut entries, "app.exe", 10, r"C:\Apps\app.exe", 100);
        upsert_history(&mut entries, "app.exe", 20, r"C:\Apps\app.exe", 150);
        upsert_history(&mut entries, "app.exe", 21, r"C:\Apps\app.exe", 90);
        let e = entries
            .get(&history_key("app.exe", r"C:\Apps\app.exe"))
            .unwrap();
        assert_eq!(e.first_seen, 90);
        assert_eq!(e.last_seen, 150);
        assert_eq!(e.pid, 20);
    }

    #[test]
    fn history_accepts_active_and_closing_connections() {
        let conn = |state: &str, remote: &str| Connection {
            pid: 1,
            process: "app.exe".into(),
            path: String::new(),
            local: "192.168.1.2:5000".into(),
            remote: remote.into(),
            state: state.into(),
            proto: "TCP".into(),
        };
        assert!(history_worthy_conn(&conn("ESTABLISHED", "8.8.8.8:443")));
        assert!(history_worthy_conn(&conn("FIN_WAIT1", "8.8.8.8:443")));
        assert!(!history_worthy_conn(&conn("LISTENING", "0.0.0.0:0")));
        assert!(!history_worthy_conn(&conn("TIME_WAIT", "8.8.8.8:443")));
        assert!(!history_worthy_conn(&conn("ESTABLISHED", "127.0.0.1:443")));
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn read_counters() -> Option<Counters> {
    super::nettable::if_counters().map(|(rx, tx)| Counters { rx, tx })
}

fn read_pids() -> HashMap<u32, (String, String)> {
    super::proclist::pid_map()
}

fn read_conns(pids: &HashMap<u32, (String, String)>) -> Vec<Connection> {
    super::nettable::tcp_rows()
        .into_iter()
        .map(|r| {
            let (process, path) = pids.get(&r.pid).cloned().unwrap_or_else(|| {
                match r.pid {
                    0 => ("System Idle".to_string(), String::new()),
                    4 => ("System".to_string(), String::new()),
                    // Snapshot misses processes started mid-refresh — ask the
                    // process directly before giving up to the PID-label.
                    _ => super::proclist::resolve_pid(r.pid)
                        .unwrap_or_else(|| (format!("PID {}", r.pid), String::new())),
                }
            });
            Connection {
                pid: r.pid,
                process,
                path,
                local: r.local,
                remote: r.remote,
                state: r.state,
                proto: "TCP".to_string(),
            }
        })
        .collect()
}

fn aggregate(conns: &[Connection], first_seen: &mut HashMap<String, u64>) -> Vec<AppStat> {
    let mut by: HashMap<String, AppStat> = HashMap::new();
    for c in conns {
        let key = if c.process.is_empty() { format!("PID {}", c.pid) } else { c.process.clone() };
        let fs = *first_seen.entry(key.clone()).or_insert_with(now_secs);
        let e = by.entry(key.clone()).or_insert_with(|| AppStat {
            pid: c.pid,
            process: key.clone(),
            path: c.path.clone(),
            established: 0,
            total: 0,
            remotes: Vec::new(),
            first_seen: fs,
            active: false,
        });
        if e.pid == 0 && c.pid != 0 {
            e.pid = c.pid;
        }
        e.total += 1;
        if c.state == "ESTABLISHED" {
            e.established += 1;
            e.active = true;
            let r = c.remote.clone();
            if !r.starts_with("0.0.0.0") && !r.starts_with("127.") && !e.remotes.contains(&r) {
                if e.remotes.len() < 40 {
                    e.remotes.push(r);
                }
            }
        }
        if e.path.is_empty() && !c.path.is_empty() {
            e.path = c.path.clone();
        }
    }
    let mut v: Vec<AppStat> = by.into_values().collect();
    v.sort_by(|a, b| b.established.cmp(&a.established).then(b.total.cmp(&a.total)));
    v
}

fn detect_events(conns: &[Connection], c: &mut Cache) {
    // First scan: record what is already connected without raising events —
    // otherwise every launch would flood the user with "new app" alerts for
    // connections that existed long before the app started.
    if !c.baseline_done {
        for conn in conns {
            if conn.state != "ESTABLISHED" {
                continue;
            }
            if conn.remote.starts_with("127.") || conn.remote.starts_with("0.0.0.0") {
                continue;
            }
            c.seen_apps.insert(conn.process.clone());
            c.seen_conns
                .insert(format!("{}|{}", conn.process, conn.remote));
        }
        c.baseline_done = true;
        return;
    }
    for conn in conns {
        if conn.state != "ESTABLISHED" {
            continue;
        }
        if conn.remote.starts_with("127.") || conn.remote.starts_with("0.0.0.0") {
            continue;
        }
        let app_key = conn.process.clone();
        let conn_key = format!("{}|{}", conn.process, conn.remote);
        let new_app = !c.seen_apps.contains(&app_key);
        let new_conn = !c.seen_conns.contains(&conn_key);
        if new_app {
            c.seen_apps.insert(app_key.clone());
            c.events.push_back(NetEvent {
                kind: "new_app".to_string(),
                pid: conn.pid,
                process: conn.process.clone(),
                path: conn.path.clone(),
                remote: conn.remote.clone(),
                detail: String::new(),
                ts: now_secs(),
            });
            super::events::log(
                "app",
                &conn.process,
                conn.pid,
                &conn.path,
                &conn.remote,
                "first seen online",
            );
        } else if new_conn {
            c.events.push_back(NetEvent {
                kind: "new_connection".to_string(),
                pid: conn.pid,
                process: conn.process.clone(),
                path: conn.path.clone(),
                remote: conn.remote.clone(),
                detail: String::new(),
                ts: now_secs(),
            });
            super::events::log(
                "conn",
                &conn.process,
                conn.pid,
                &conn.path,
                &conn.remote,
                "",
            );
        }
        c.seen_conns.insert(conn_key);
    }
    // keep the event queue bounded
    while c.events.len() > 200 {
        c.events.pop_front();
    }
    // keep seen_conns from growing without bound
    if c.seen_conns.len() > 4000 {
        c.seen_conns.clear();
    }
}

pub fn ensure_started() {
    {
        let mut g = cache().lock().unwrap();
        if g.started {
            return;
        }
        g.started = true;
    }
    std::thread::spawn(|| {
        let mut i: u64 = 0;
        loop {
            if let Some(c) = read_counters() {
                cache().lock().unwrap().counters = c;
            }
            if i % 5 == 0 {
                let pids = read_pids();
                if !pids.is_empty() {
                    cache().lock().unwrap().pids = pids;
                }
            }
            let pids = cache().lock().unwrap().pids.clone();
            let conns = read_conns(&pids);
            record_conn_history(&conns);
            {
                let mut g = cache().lock().unwrap();
                let apps = aggregate(&conns, &mut g.first_seen);
                detect_events(&conns, &mut g);
                g.conns = conns;
                g.apps = apps;
            }
            i = i.wrapping_add(1);
            std::thread::sleep(std::time::Duration::from_millis(1000));
        }
    });
}

pub fn counters() -> Counters {
    ensure_started();
    cache().lock().unwrap().counters
}

pub fn pid_map() -> HashMap<u32, (String, String)> {
    ensure_started();
    cache().lock().unwrap().pids.clone()
}

pub fn connections() -> Vec<Connection> {
    ensure_started();
    cache().lock().unwrap().conns.clone()
}

pub fn app_stats() -> Vec<AppStat> {
    ensure_started();
    cache().lock().unwrap().apps.clone()
}

/// Remove and return pending events (consumed by the UI for notifications).
pub fn drain_events() -> Vec<NetEvent> {
    ensure_started();
    let mut g = cache().lock().unwrap();
    g.events.drain(..).collect()
}

/// Inject an event into the notification queue — used by the background
/// watcher for system changes (hosts, autoruns, devices, updates, …).
pub fn push_event(kind: &str, subject: &str, remote: &str, detail: &str) {
    ensure_started();
    let mut g = cache().lock().unwrap();
    g.events.push_back(NetEvent {
        kind: kind.to_string(),
        pid: 0,
        process: subject.to_string(),
        path: String::new(),
        remote: remote.to_string(),
        detail: detail.to_string(),
        ts: now_secs(),
    });
    while g.events.len() > 200 {
        g.events.pop_front();
    }
}

// ---------- Process-grouped connection detail (GlassWire-style) --------------

#[derive(Debug, Clone, Serialize)]
pub struct ConnRow {
    pub proto: String,      // "TCP" | "UDP"
    pub direction: String,  // "out" | "in" | "listen" | ""
    pub state: String,      // ESTABLISHED / LISTENING / … / "BOUND" (UDP)
    pub local: String,
    pub remote: String,     // "ip:port" or "" for bound UDP sockets
    pub host: String,       // reverse-DNS name of remote IP, when resolved
    pub service: String,    // well-known service name for the remote port
    pub cc: String,         // ISO-3166 alpha-2 country code or "LAN"
    pub flags: Vec<String>, // "lan" | "loopback" | "dns" | "bcast" | "port"
    /// Domain blocklist category of the remote host: "telemetry" | "ads" |
    /// "trackers" | "aggressive", or "" when clean/unknown.
    pub cls: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcGroup {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub established: u32,
    pub listening: u32,
    pub block_out: bool, // FreekTweak outbound block on this exe
    pub block_in: bool,
    /// Telemetry classification of the process itself: "pure" | "mixed" | "".
    pub kind: String,
    /// Live connections to telemetry/ads/tracker endpoints.
    pub tel: u32,
    pub conns: Vec<ConnRow>,
}

fn split_ep(ep: &str) -> (String, u16) {
    match ep.rsplit_once(':') {
        Some((ip, p)) => (ip.to_string(), p.parse().unwrap_or(0)),
        None => (ep.to_string(), 0),
    }
}

fn is_lan(ip: &str) -> bool {
    let b: Vec<u8> = ip.split('.').filter_map(|s| s.parse().ok()).collect();
    b.len() == 4
        && (b[0] == 10
            || (b[0] == 172 && (16..=31).contains(&b[1]))
            || (b[0] == 192 && b[1] == 168)
            || (b[0] == 169 && b[1] == 254))
}

fn service_name(port: u16) -> &'static str {
    match port {
        53 => "DNS",
        80 => "HTTP",
        123 => "NTP",
        443 => "HTTPS",
        465 | 587 => "SMTPS",
        993 => "IMAPS",
        995 => "POP3S",
        1433 => "MSSQL",
        3306 => "MySQL",
        3389 => "RDP",
        3478 | 5349 => "STUN/TURN",
        5222 | 5223 => "XMPP",
        5353 => "mDNS",
        8080 | 8443 => "Web-alt",
        27015..=27050 => "Steam/Valve",
        3074 => "Xbox",
        5060 | 5061 => "SIP",
        6660..=6669 => "IRC",
        25565 => "Minecraft",
        _ => "",
    }
}

/// Guess who opened a TCP connection: a bound listener, an ephemeral local
/// port talking to a fixed service port → outbound; the mirror → inbound.
fn direction_of(state: &str, lport: u16, rport: u16) -> &'static str {
    if state == "LISTENING" {
        return "listen";
    }
    let leph = lport >= 49152 || lport == 0 && rport != 0;
    let reph = rport >= 49152;
    match (leph, reph) {
        (true, false) => "out",
        (false, true) => "in",
        _ => {
            if rport > 0 && rport < 1024 && lport >= 1024 {
                "out"
            } else if lport > 0 && lport < 1024 && rport >= 1024 {
                "in"
            } else {
                "out" // Windows clients almost always use high ports
            }
        }
    }
}

/// All live connections grouped by owning process — the feed for the
/// monitor's per-app view. Reads only caches; never blocks.
pub fn conn_detail() -> Vec<ProcGroup> {
    ensure_started();
    let conns = cache().lock().unwrap().conns.clone();
    let pids = pid_map();
    let udps = super::nettable::udp_rows();
    let rules = super::firewall::list_rules().unwrap_or_default();

    let mut groups: HashMap<String, ProcGroup> = HashMap::new();

    fn group_for<'a>(
        groups: &'a mut HashMap<String, ProcGroup>,
        rules: &[super::firewall::AppRule],
        pid: u32,
        name: String,
        path: String,
    ) -> &'a mut ProcGroup {
        let key = format!("{}|{}", pid, name);
        groups.entry(key).or_insert_with(|| {
            // Only whole-app rules count — a per-endpoint rule does not make
            // the app itself "blocked".
            let (bo, bi) = rules
                .iter()
                .find(|r| {
                    !path.is_empty()
                        && r.remote_ip.is_none()
                        && r.path.eq_ignore_ascii_case(&path)
                })
                .map(|r| (r.block_out, r.block_in))
                .unwrap_or((false, false));
            let kind = super::telemetry::proc_kind(&name)
                .map(|k| match k {
                    super::telemetry::ProcKind::Pure => "pure",
                    super::telemetry::ProcKind::Mixed => "mixed",
                })
                .unwrap_or("")
                .to_string();
            ProcGroup {
                pid,
                name,
                path,
                established: 0,
                listening: 0,
                block_out: bo,
                block_in: bi,
                kind,
                tel: 0,
                conns: Vec::new(),
            }
        })
    }

    for c in &conns {
        let (lip, lport) = split_ep(&c.local);
        let (rip, rport) = split_ep(&c.remote);
        let direction = direction_of(&c.state, lport, rport);
        let mut flags = Vec::new();
        if rip.starts_with("127.") || lip.starts_with("127.") {
            flags.push("loopback".into());
        } else if is_lan(&rip) {
            flags.push("lan".into());
        } else if rip == "255.255.255.255" || rip.ends_with(".255") {
            flags.push("bcast".into());
        }
        if rport == 53 || lport == 53 {
            flags.push("dns".into());
        }
        let host = if rip.is_empty() || flags.contains(&"loopback".to_string()) {
            None
        } else {
            // Forward-confirmed name from the DNS client cache beats PTR:
            // CDN endpoints reverse-resolve to CDN names, not the real one.
            // The PTR lookup still runs — it populates the fallback cache.
            let ptr = super::rdns::lookup(&rip);
            super::dnscache::lookup(&rip).or(ptr)
        };
        let state = c.state.clone();
        let g = group_for(
            &mut groups,
            &rules,
            c.pid,
            if c.process.is_empty() { format!("PID {}", c.pid) } else { c.process.clone() },
            c.path.clone(),
        );
        if state == "ESTABLISHED" {
            g.established += 1;
        }
        if state == "LISTENING" {
            g.listening += 1;
        }
        let host = host.unwrap_or_default();
        let cls = super::telemetry::domain_class(&host).unwrap_or("").to_string();
        if !cls.is_empty() {
            g.tel += 1;
        }
        g.conns.push(ConnRow {
            proto: c.proto.clone(),
            direction: direction.to_string(),
            state,
            local: c.local.clone(),
            remote: if rip == "0.0.0.0" || rip.is_empty() {
                String::new()
            } else {
                c.remote.clone()
            },
            host,
            service: service_name(rport).to_string(),
            cc: String::new(),
            flags,
            cls,
        });
    }

    // UDP sockets have no remote — they appear as bound ports.
    for u in udps {
        let (process, path) = pids.get(&u.pid).cloned().unwrap_or_else(|| {
            match u.pid {
                0 => ("System Idle".to_string(), String::new()),
                4 => ("System".to_string(), String::new()),
                _ => super::proclist::resolve_pid(u.pid)
                    .unwrap_or_else(|| (format!("PID {}", u.pid), String::new())),
            }
        });
        let g = group_for(&mut groups, &rules, u.pid, process, path);
        let mut flags = Vec::new();
        if u.local_port == 53 {
            flags.push("dns".into());
        }
        g.conns.push(ConnRow {
            proto: "UDP".into(),
            direction: "listen".into(),
            state: "BOUND".into(),
            local: u.local.clone(),
            remote: String::new(),
            host: String::new(),
            service: service_name(u.local_port).to_string(),
            cc: String::new(),
            flags,
            cls: String::new(),
        });
        g.listening += 1;
    }

    let mut v: Vec<ProcGroup> = groups.into_values().collect();
    let mut remote_ips: Vec<String> = Vec::new();
    for g in &v {
        for r in &g.conns {
            if !r.remote.is_empty() {
                let (ip, _) = split_ep(&r.remote);
                if !ip.is_empty() {
                    remote_ips.push(ip);
                }
            }
        }
    }
    remote_ips.sort();
    remote_ips.dedup();
    let cc_map = super::geoip::resolve(&remote_ips);

    for g in &mut v {
        for r in &mut g.conns {
            if !r.remote.is_empty() {
                let (ip, _) = split_ep(&r.remote);
                if let Some(cc) = cc_map.get(&ip) {
                    r.cc = cc.clone();
                }
            }
        }
        // Most informative rows first inside each process.
        g.conns.sort_by(|a, b| {
            let rank = |r: &ConnRow| match (r.state.as_str(), r.direction.as_str()) {
                ("ESTABLISHED", _) => 0,
                (_, "out") | (_, "in") => 1,
                ("LISTENING", _) | ("BOUND", _) => 2,
                _ => 3,
            };
            rank(a).cmp(&rank(b)).then(a.remote.cmp(&b.remote))
        });
    }
    v.sort_by(|a, b| {
        b.established
            .cmp(&a.established)
            .then(b.conns.len().cmp(&a.conns.len()))
            .then(a.name.cmp(&b.name))
    });
    v
}

// ---------- Connection Web ("Паутина") per-program aggregator ----------------

#[derive(Debug, Clone, Serialize)]
pub struct WebNode {
    pub ip: String,
    pub ports: Vec<u16>,
    pub protos: Vec<String>,
    pub services: Vec<String>,
    pub host: String,
    pub sni: Vec<String>,
    pub cc: String,
    pub state: String,     // "ESTABLISHED" | "ACTIVE" | "HISTORY" | "BLOCKED"
    pub direction: String, // "out" | "in" | "both"
    pub live_count: u32,
    pub hist_count: u32,
    pub bytes: u64,
    pub last_ts: u64,
    pub blocked: bool,
    /// Domain blocklist category: "telemetry" | "ads" | "trackers" | "" .
    pub cls: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListenerPort {
    pub proto: String,
    pub local: String,
    pub service: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WebDetail {
    pub name: String,
    pub path: String,
    pub desc: String,
    pub publisher: String,
    pub pids: Vec<u32>,
    pub running: bool,
    pub established: u32,
    pub total_live: u32,
    pub block_out: bool,
    pub block_in: bool,
    pub listeners: Vec<ListenerPort>,
    pub nodes: Vec<WebNode>,
}

fn push_uniq<T: PartialEq>(v: &mut Vec<T>, item: T, cap: usize) {
    if v.len() < cap && !v.contains(&item) {
        v.push(item);
    }
}

/// Comprehensive topology snapshot for a program/process: merges live TCP/UDP
/// sockets across all matching PIDs, session `app_stats`, persistent `events`,
/// captured `debugger` SNI/HTTP/DNS metadata, `fileinfo` description/publisher,
/// and active `firewall` rules (whole-app + per-endpoint).
pub fn proc_web(pid: Option<u32>, name: Option<String>, path: Option<String>) -> WebDetail {
    let q_pid = pid.unwrap_or(0);
    let mut q_name = name.unwrap_or_default().trim().to_string();
    let mut q_path = path.unwrap_or_default().trim().to_string();

    let groups = conn_detail();
    let stats = app_stats();

    // Resolve missing name/path from live groups or session stats first.
    if q_path.is_empty() {
        if let Some(g) = groups
            .iter()
            .find(|g| (q_pid != 0 && g.pid == q_pid) || (!q_name.is_empty() && g.name.eq_ignore_ascii_case(&q_name)))
        {
            if !g.path.is_empty() {
                q_path = g.path.clone();
            }
            if q_name.is_empty() {
                q_name = g.name.clone();
            }
        } else if let Some(s) = stats
            .iter()
            .find(|s| !q_name.is_empty() && s.process.eq_ignore_ascii_case(&q_name))
        {
            if !s.path.is_empty() {
                q_path = s.path.clone();
            }
        }
    }
    if q_name.is_empty() && !q_path.is_empty() {
        q_name = std::path::Path::new(&q_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&q_path)
            .to_string();
    }

    fn matches_proc(
        q_pid: u32,
        q_name: &str,
        q_path: &str,
        p_pid: u32,
        p_name: &str,
        p_path: &str,
    ) -> bool {
        if !q_path.is_empty() && !p_path.is_empty() {
            return p_path.eq_ignore_ascii_case(q_path);
        }
        if !q_name.is_empty() && !p_name.is_empty() && p_name.eq_ignore_ascii_case(q_name) {
            return true;
        }
        q_pid != 0 && p_pid == q_pid
    }

    // Check pid_map in case the process is running without open sockets.
    let pids_map = pid_map();
    let mut pids: Vec<u32> = Vec::new();
    for (&kpid, (pname, ppath)) in &pids_map {
        if matches_proc(q_pid, &q_name, &q_path, kpid, pname, ppath) {
            if q_path.is_empty() && !ppath.is_empty() {
                q_path = ppath.clone();
            }
            if q_name.is_empty() && !pname.is_empty() {
                q_name = pname.clone();
            }
            push_uniq(&mut pids, kpid, 32);
        }
    }

    let rules = super::firewall::list_rules().unwrap_or_default();
    let mut block_out = false;
    let mut block_in = false;
    let mut blocked_ips: HashSet<String> = HashSet::new();
    if !q_path.is_empty() {
        for r in &rules {
            if r.path.eq_ignore_ascii_case(&q_path) {
                if let Some(ip) = &r.remote_ip {
                    if r.block_out || r.block_in {
                        blocked_ips.insert(ip.clone());
                    }
                } else {
                    block_out |= r.block_out;
                    block_in |= r.block_in;
                }
            }
        }
    }

    let mut nodes_map: HashMap<String, WebNode> = HashMap::new();
    let mut listeners: Vec<ListenerPort> = Vec::new();
    let mut established = 0u32;
    let mut total_live = 0u32;
    let now = now_secs();

    let upsert = |map: &mut HashMap<String, WebNode>, ip: &str, blocked_set: &HashSet<String>| -> Option<()> {
        if ip.is_empty() || ip == "0.0.0.0" || ip.starts_with("127.") || ip == "::" || ip == "::1" {
            return None;
        }
        map.entry(ip.to_string()).or_insert_with(|| WebNode {
            ip: ip.to_string(),
            ports: Vec::new(),
            protos: Vec::new(),
            services: Vec::new(),
            host: String::new(),
            sni: Vec::new(),
            cc: String::new(),
            state: "HISTORY".to_string(),
            direction: String::new(),
            live_count: 0,
            hist_count: 0,
            bytes: 0,
            last_ts: 0,
            blocked: blocked_set.contains(ip),
            cls: String::new(),
        });
        Some(())
    };

    // 1. Live connections
    for g in &groups {
        if !matches_proc(q_pid, &q_name, &q_path, g.pid, &g.name, &g.path) {
            continue;
        }
        push_uniq(&mut pids, g.pid, 32);
        if q_path.is_empty() && !g.path.is_empty() {
            q_path = g.path.clone();
        }
        if q_name.is_empty() && !g.name.is_empty() {
            q_name = g.name.clone();
        }
        for c in &g.conns {
            if c.direction == "listen" || c.state == "LISTENING" || c.state == "BOUND" {
                if listeners.len() < 24 && !listeners.iter().any(|l| l.proto == c.proto && l.local == c.local) {
                    listeners.push(ListenerPort {
                        proto: c.proto.clone(),
                        local: c.local.clone(),
                        service: c.service.clone(),
                    });
                }
                continue;
            }
            let (rip, rport) = split_ep(&c.remote);
            if upsert(&mut nodes_map, &rip, &blocked_ips).is_none() {
                continue;
            }
            total_live += 1;
            if c.state == "ESTABLISHED" {
                established += 1;
            }
            let n = nodes_map.get_mut(&rip).unwrap();
            n.live_count += 1;
            n.last_ts = now;
            if rport > 0 {
                push_uniq(&mut n.ports, rport, 12);
            }
            push_uniq(&mut n.protos, c.proto.clone(), 4);
            if !c.service.is_empty() {
                push_uniq(&mut n.services, c.service.clone(), 6);
            }
            if n.host.is_empty() && !c.host.is_empty() {
                n.host = c.host.clone();
            }
            if c.state == "ESTABLISHED" {
                n.state = "ESTABLISHED".to_string();
            } else if n.state != "ESTABLISHED" {
                n.state = c.state.clone();
            }
            let d = if c.direction == "in" { "in" } else { "out" };
            if n.direction.is_empty() {
                n.direction = d.to_string();
            } else if n.direction != d {
                n.direction = "both".to_string();
            }
        }
    }

    // 2. Session app_stats remotes (catches recently closed sockets)
    for s in &stats {
        if !matches_proc(q_pid, &q_name, &q_path, s.pid, &s.process, &s.path) {
            continue;
        }
        for r in &s.remotes {
            let (rip, rport) = split_ep(r);
            if upsert(&mut nodes_map, &rip, &blocked_ips).is_none() {
                continue;
            }
            let n = nodes_map.get_mut(&rip).unwrap();
            if n.live_count == 0 {
                n.hist_count = n.hist_count.max(1);
            }
            if rport > 0 {
                push_uniq(&mut n.ports, rport, 12);
            }
            let svc = service_name(rport);
            if !svc.is_empty() {
                push_uniq(&mut n.services, svc.to_string(), 6);
            }
            if n.host.is_empty() {
                let ptr = super::rdns::lookup(&rip);
                if let Some(h) = super::dnscache::lookup(&rip).or(ptr) {
                    n.host = h;
                }
            }
            if n.direction.is_empty() {
                n.direction = "out".to_string();
            }
        }
    }

    // 3. Persistent event journal (survives process exit & app restarts)
    for ev in super::events::list(600) {
        if !matches_proc(q_pid, &q_name, &q_path, ev.pid, &ev.process, &ev.path) {
            continue;
        }
        if q_path.is_empty() && !ev.path.is_empty() {
            q_path = ev.path.clone();
        }
        if q_name.is_empty() && !ev.process.is_empty() {
            q_name = ev.process.clone();
        }
        if ev.remote.is_empty() {
            continue;
        }
        let (rip, rport) = split_ep(&ev.remote);
        if upsert(&mut nodes_map, &rip, &blocked_ips).is_none() {
            continue;
        }
        let n = nodes_map.get_mut(&rip).unwrap();
        n.hist_count += 1;
        n.last_ts = n.last_ts.max(ev.ts);
        if rport > 0 {
            push_uniq(&mut n.ports, rport, 12);
        }
        let svc = service_name(rport);
        if !svc.is_empty() {
            push_uniq(&mut n.services, svc.to_string(), 6);
        }
        if n.host.is_empty() && !ev.host.is_empty() {
            n.host = ev.host;
        }
        if n.direction.is_empty() {
            n.direction = "out".to_string();
        }
    }

    // 4. Packet debugger enrichment (SNI, HTTP Host, DNS, byte counts)
    for pkt in super::debugger::packets() {
        if pkt.proto == "ERR" || pkt.proto == "SYS" {
            continue;
        }
        if !matches_proc(q_pid, &q_name, &q_path, pkt.pid, &pkt.process, &pkt.path) {
            continue;
        }
        let remote_ep = if pkt.direction == "out" { &pkt.dst } else { &pkt.src };
        let (rip, rport) = split_ep(remote_ep);
        if upsert(&mut nodes_map, &rip, &blocked_ips).is_none() {
            continue;
        }
        let n = nodes_map.get_mut(&rip).unwrap();
        n.bytes += pkt.size as u64;
        n.hist_count += 1;
        n.last_ts = n.last_ts.max(pkt.ts);
        if rport > 0 {
            push_uniq(&mut n.ports, rport, 12);
        }
        push_uniq(&mut n.protos, pkt.proto.clone(), 4);
        if !pkt.info.is_empty() {
            let clean = pkt
                .info
                .strip_prefix("TLS → ")
                .or_else(|| pkt.info.strip_prefix("query → "))
                .unwrap_or(&pkt.info)
                .to_string();
            push_uniq(&mut n.sni, clean.clone(), 5);
            if n.host.is_empty() && !clean.contains(' ') {
                n.host = clean;
            }
        }
        let d = if pkt.direction == "in" { "in" } else { "out" };
        if n.direction.is_empty() {
            n.direction = d.to_string();
        } else if n.direction != d {
            n.direction = "both".to_string();
        }
    }

    // 5. Explicit per-endpoint firewall rules (so blocked IPs remain visible & unblockable)
    for bip in &blocked_ips {
        if upsert(&mut nodes_map, bip, &blocked_ips).is_some() {
            let n = nodes_map.get_mut(bip).unwrap();
            n.blocked = true;
            if n.live_count == 0 && n.state == "HISTORY" {
                n.state = "BLOCKED".to_string();
            }
            if n.host.is_empty() {
                let ptr = super::rdns::lookup(bip);
                if let Some(h) = super::dnscache::lookup(bip).or(ptr) {
                    n.host = h;
                }
            }
        }
    }

    // Re-check firewall rules if q_path was discovered from events/stats above.
    if !q_path.is_empty() && blocked_ips.is_empty() && !block_out && !block_in {
        for r in &rules {
            if r.path.eq_ignore_ascii_case(&q_path) {
                if let Some(ip) = &r.remote_ip {
                    if r.block_out || r.block_in {
                        blocked_ips.insert(ip.clone());
                        if let Some(n) = nodes_map.get_mut(ip) {
                            n.blocked = true;
                        }
                    }
                } else {
                    block_out |= r.block_out;
                    block_in |= r.block_in;
                }
            }
        }
    }

    // Resolve GeoIP for all node IPs in one batch
    let all_ips: Vec<String> = nodes_map.keys().cloned().collect();
    let cc_map = super::geoip::resolve(&all_ips);

    let mut nodes: Vec<WebNode> = nodes_map
        .into_values()
        .map(|mut n| {
            n.ports.sort_unstable();
            if let Some(cc) = cc_map.get(&n.ip) {
                n.cc = cc.clone();
            }
            if n.host.is_empty() {
                let ptr = super::rdns::lookup(&n.ip);
                if let Some(h) = super::dnscache::lookup(&n.ip).or(ptr) {
                    n.host = h;
                }
            }
            if n.direction.is_empty() {
                n.direction = "out".to_string();
            }
            n
        })
        .collect();

    for n in &mut nodes {
        let probe = if !n.host.is_empty() {
            n.host.clone()
        } else {
            n.sni.first().cloned().unwrap_or_default()
        };
        n.cls = super::telemetry::domain_class(&probe).unwrap_or("").to_string();
    }

    nodes.sort_by(|a, b| {
        let rank = |n: &WebNode| {
            if n.state == "ESTABLISHED" {
                0
            } else if n.live_count > 0 {
                1
            } else if n.blocked {
                2
            } else {
                3
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then(b.live_count.cmp(&a.live_count))
            .then(b.last_ts.cmp(&a.last_ts))
            .then(b.hist_count.cmp(&a.hist_count))
            .then(a.ip.cmp(&b.ip))
    });

    pids.sort_unstable();
    let (desc, publisher) = if !q_path.is_empty() {
        super::fileinfo::describe(&q_path).unwrap_or_default()
    } else {
        (String::new(), String::new())
    };

    WebDetail {
        name: if q_name.is_empty() { format!("PID {q_pid}") } else { q_name },
        path: q_path,
        desc,
        publisher,
        running: !pids.is_empty(),
        pids,
        established,
        total_live,
        block_out,
        block_in,
        listeners,
        nodes,
    }
}
