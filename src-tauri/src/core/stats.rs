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
use serde::Serialize;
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
    pub kind: String, // "new_app" | "new_connection"
    pub process: String,
    pub path: String,
    pub remote: String,
    pub ts: u64,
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
            started: false,
        })
    })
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
                let n = match r.pid {
                    0 => "System Idle".to_string(),
                    4 => "System".to_string(),
                    _ => format!("PID {}", r.pid),
                };
                (n, String::new())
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
            process: key.clone(),
            path: c.path.clone(),
            established: 0,
            total: 0,
            remotes: Vec::new(),
            first_seen: fs,
            active: false,
        });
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
                process: conn.process.clone(),
                path: conn.path.clone(),
                remote: conn.remote.clone(),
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
                process: conn.process.clone(),
                path: conn.path.clone(),
                remote: conn.remote.clone(),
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
    pub flags: Vec<String>, // "lan" | "loopback" | "dns" | "bcast" | "port"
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
            let (bo, bi) = rules
                .iter()
                .find(|r| !path.is_empty() && r.path.eq_ignore_ascii_case(&path))
                .map(|r| (r.block_out, r.block_in))
                .unwrap_or((false, false));
            ProcGroup {
                pid,
                name,
                path,
                established: 0,
                listening: 0,
                block_out: bo,
                block_in: bi,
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
            super::rdns::lookup(&rip)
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
            host: host.unwrap_or_default(),
            service: service_name(rport).to_string(),
            flags,
        });
    }

    // UDP sockets have no remote — they appear as bound ports.
    for u in udps {
        let (process, path) = pids.get(&u.pid).cloned().unwrap_or_else(|| {
            let n = match u.pid {
                0 => "System Idle".to_string(),
                4 => "System".to_string(),
                _ => format!("PID {}", u.pid),
            };
            (n, String::new())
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
            flags,
        });
        g.listening += 1;
    }

    let mut v: Vec<ProcGroup> = groups.into_values().collect();
    for g in &mut v {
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
