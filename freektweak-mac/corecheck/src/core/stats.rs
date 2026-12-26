//! Session statistics and connection aggregation — the monitoring core.
//! A background thread refreshes lsof/netstat data every second; everything
//! the UI polls reads from the cache and never blocks. First scan is a
//! baseline: existing connections are recorded silently so launching the
//! app does not flood the user with "new" alerts for ancient sockets.

use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Counters {
    pub rx: u64,
    pub tx: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Connection {
    pub pid: u32,
    pub process: String,
    pub path: String,
    pub local: String,
    pub remote: String,
    pub state: String,
    pub proto: String,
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
    pub kind: String,
    pub pid: u32,
    pub process: String,
    pub path: String,
    pub remote: String,
    /// Human-readable detail for non-network kinds.
    pub detail: String,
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

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_pids() -> HashMap<u32, (String, String)> {
    super::netmon::proc_paths()
        .into_iter()
        .map(|(pid, path)| {
            let name = std::path::Path::new(&path)
                .file_stem()
                .and_then(|s| s.to_str())
                .or_else(|| std::path::Path::new(&path).file_name().and_then(|s| s.to_str()))
                .unwrap_or(&path)
                .to_string();
            (pid, (name, path))
        })
        .collect()
}

fn read_conns(pids: &HashMap<u32, (String, String)>) -> Vec<Connection> {
    super::netmon::sockets()
        .into_iter()
        .map(|s| {
            let (process, path) = pids.get(&s.pid).cloned().unwrap_or_else(|| {
                let n = if s.cmd.is_empty() {
                    format!("PID {}", s.pid)
                } else {
                    s.cmd.clone()
                };
                (n, String::new())
            });
            Connection {
                pid: s.pid,
                process,
                path,
                local: s.local,
                remote: s.remote,
                state: s.state,
                proto: s.proto,
            }
        })
        .collect()
}

fn aggregate(conns: &[Connection], first_seen: &mut HashMap<String, u64>) -> Vec<AppStat> {
    let mut by: HashMap<String, AppStat> = HashMap::new();
    for c in conns {
        let key = if c.process.is_empty() {
            format!("PID {}", c.pid)
        } else {
            c.process.clone()
        };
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
            c.seen_conns.insert(format!("{}|{}", conn.process, conn.remote));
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
            super::events::log("conn", &conn.process, conn.pid, &conn.path, &conn.remote, "");
        }
        c.seen_conns.insert(conn_key);
    }
    while c.events.len() > 200 {
        c.events.pop_front();
    }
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
            let c = super::netmon::counters();
            cache().lock().unwrap().counters = Counters { rx: c.rx, tx: c.tx };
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
    pub state: String,      // ESTABLISHED / LISTEN / … / "BOUND" (UDP)
    pub local: String,
    pub remote: String,     // "ip:port" or "" for bound UDP sockets
    pub host: String,       // reverse-DNS name of remote IP, when resolved
    pub service: String,    // well-known service name for the remote port
    pub cc: String,         // ISO-3166 alpha-2 country code or "LAN"
    pub flags: Vec<String>, // "lan" | "loopback" | "dns" | "bcast"
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcGroup {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub established: u32,
    pub listening: u32,
    pub block_out: bool, // always false on macOS — pf is endpoint-scoped
    pub block_in: bool,
    pub conns: Vec<ConnRow>,
}

pub fn split_ep(ep: &str) -> (String, u16) {
    match ep.rsplit_once(':') {
        Some((ip, p)) => (ip.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(0)),
        None => (ep.to_string(), 0),
    }
}

fn is_lan(ip: &str) -> bool {
    super::geoip::cc_for(ip) == Some("LAN")
}

pub fn service_name(port: u16) -> &'static str {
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
        5060 | 5061 => "SIP",
        6660..=6669 => "IRC",
        25565 => "Minecraft",
        _ => "",
    }
}

/// Guess who opened a TCP connection: a bound listener, an ephemeral local
/// port talking to a fixed service port → outbound; the mirror → inbound.
fn direction_of(state: &str, lport: u16, rport: u16) -> &'static str {
    if state == "LISTEN" || state == "LISTENING" {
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
                "out"
            }
        }
    }
}

/// All live connections grouped by owning process — the feed for the
/// monitor's per-app view. Reads only caches; never blocks.
pub fn conn_detail() -> Vec<ProcGroup> {
    ensure_started();
    let conns = cache().lock().unwrap().conns.clone();

    let mut groups: HashMap<String, ProcGroup> = HashMap::new();

    fn group_for<'a>(
        groups: &'a mut HashMap<String, ProcGroup>,
        pid: u32,
        name: String,
        path: String,
    ) -> &'a mut ProcGroup {
        let key = format!("{}|{}", pid, name);
        groups.entry(key).or_insert_with(|| ProcGroup {
            pid,
            name,
            path,
            established: 0,
            listening: 0,
            block_out: false,
            block_in: false,
            conns: Vec::new(),
        })
    }

    for c in &conns {
        let (lip, lport) = split_ep(&c.local);
        let (rip, rport) = split_ep(&c.remote);
        let mut state = c.state.clone();
        if state.is_empty() && c.proto == "UDP" {
            state = "BOUND".into();
        }
        let direction = if c.remote.is_empty() { "listen" } else { direction_of(&state, lport, rport) };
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
        let host = if rip.is_empty() || flags.contains(&"loopback".to_string()) || is_lan(&rip) {
            None
        } else {
            super::rdns::lookup(&rip)
        };
        let g = group_for(
            &mut groups,
            c.pid,
            if c.process.is_empty() { format!("PID {}", c.pid) } else { c.process.clone() },
            c.path.clone(),
        );
        if state == "ESTABLISHED" {
            g.established += 1;
        }
        if direction == "listen" {
            g.listening += 1;
        }
        g.conns.push(ConnRow {
            proto: c.proto.clone(),
            direction: direction.to_string(),
            state,
            local: c.local.clone(),
            remote: if rip == "0.0.0.0" || rip.is_empty() || rip == "*" {
                String::new()
            } else {
                c.remote.clone()
            },
            host: host.unwrap_or_default(),
            service: service_name(rport).to_string(),
            cc: String::new(),
            flags,
        });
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
        g.conns.sort_by(|a, b| {
            let rank = |r: &ConnRow| match (r.state.as_str(), r.direction.as_str()) {
                ("ESTABLISHED", _) => 0,
                (_, "out") | (_, "in") => 1,
                ("LISTEN", _) | ("LISTENING", _) | ("BOUND", _) => 2,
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

/// Comprehensive topology snapshot for a program/process: merges live sockets
/// across all matching PIDs, session `app_stats`, the persistent `events`
/// journal, bundle metadata, and active pf endpoint rules.
pub fn proc_web(pid: Option<u32>, name: Option<String>, path: Option<String>) -> WebDetail {
    let q_pid = pid.unwrap_or(0);
    let mut q_name = name.unwrap_or_default().trim().to_string();
    let mut q_path = path.unwrap_or_default().trim().to_string();

    let groups = conn_detail();
    let stats = app_stats();

    // Resolve missing name/path from live groups or session stats first.
    if q_path.is_empty() {
        if let Some(g) = groups.iter().find(|g| {
            (q_pid != 0 && g.pid == q_pid)
                || (!q_name.is_empty() && g.name.eq_ignore_ascii_case(&q_name))
        }) {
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

    // pf rules are endpoint-scoped and global — any blocked IP is blocked for
    // every process, so the web simply reflects the shared table.
    let blocked_ips: HashSet<String> = super::pfctl::blocked_ips().into_iter().collect();

    let mut nodes_map: HashMap<String, WebNode> = HashMap::new();
    let mut listeners: Vec<ListenerPort> = Vec::new();
    let mut established = 0u32;
    let mut total_live = 0u32;
    let now = now_secs();

    fn upsert<'a>(
        map: &'a mut HashMap<String, WebNode>,
        ip: &str,
        blocked_set: &HashSet<String>,
    ) -> Option<&'a mut WebNode> {
        if ip.is_empty() || ip == "0.0.0.0" || ip == "*" || ip.starts_with("127.") || ip == "::" || ip == "::1" {
            return None;
        }
        if !map.contains_key(ip) {
            map.insert(
                ip.to_string(),
                WebNode {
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
                },
            );
        }
        map.get_mut(ip)
    }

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
            if c.direction == "listen" || c.state == "LISTEN" || c.state == "LISTENING" || c.state == "BOUND" {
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
            let node = match upsert(&mut nodes_map, &rip, &blocked_ips) {
                Some(n) => n,
                None => continue,
            };
            total_live += 1;
            if c.state == "ESTABLISHED" {
                established += 1;
            }
            node.live_count += 1;
            node.last_ts = now;
            if rport > 0 {
                push_uniq(&mut node.ports, rport, 12);
            }
            push_uniq(&mut node.protos, c.proto.clone(), 4);
            if !c.service.is_empty() {
                push_uniq(&mut node.services, c.service.clone(), 6);
            }
            if node.host.is_empty() && !c.host.is_empty() {
                node.host = c.host.clone();
            }
            if c.state == "ESTABLISHED" {
                node.state = "ESTABLISHED".to_string();
            } else if node.state != "ESTABLISHED" {
                node.state = c.state.clone();
            }
            let d = if c.direction == "in" { "in" } else { "out" };
            if node.direction.is_empty() {
                node.direction = d.to_string();
            } else if node.direction != d {
                node.direction = "both".to_string();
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
            let node = match upsert(&mut nodes_map, &rip, &blocked_ips) {
                Some(n) => n,
                None => continue,
            };
            if node.live_count == 0 {
                node.hist_count = node.hist_count.max(1);
            }
            if rport > 0 {
                push_uniq(&mut node.ports, rport, 12);
            }
            let svc = service_name(rport);
            if !svc.is_empty() {
                push_uniq(&mut node.services, svc.to_string(), 6);
            }
            if node.host.is_empty() {
                if let Some(h) = super::rdns::lookup(&rip) {
                    node.host = h;
                }
            }
            if node.direction.is_empty() {
                node.direction = "out".to_string();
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
        let node = match upsert(&mut nodes_map, &rip, &blocked_ips) {
            Some(n) => n,
            None => continue,
        };
        node.hist_count += 1;
        node.last_ts = node.last_ts.max(ev.ts);
        if rport > 0 {
            push_uniq(&mut node.ports, rport, 12);
        }
        let svc = service_name(rport);
        if !svc.is_empty() {
            push_uniq(&mut node.services, svc.to_string(), 6);
        }
        if node.host.is_empty() && !ev.host.is_empty() {
            node.host = ev.host.clone();
        }
        if node.direction.is_empty() {
            node.direction = "out".to_string();
        }
    }

    // Bundle metadata (description / publisher-ish from Info.plist)
    let (desc, publisher) = super::icons::bundle_info(&q_path).unwrap_or_default();

    // Country codes in one batch
    let ips: Vec<String> = nodes_map.keys().cloned().collect();
    let cc_map = super::geoip::resolve(&ips);
    for (ip, n) in nodes_map.iter_mut() {
        if let Some(cc) = cc_map.get(ip) {
            n.cc = cc.clone();
        }
        if n.blocked {
            n.state = "BLOCKED".to_string();
        }
    }

    let mut nodes: Vec<WebNode> = nodes_map.into_values().collect();
    nodes.sort_by(|a, b| {
        b.live_count
            .cmp(&a.live_count)
            .then(b.last_ts.cmp(&a.last_ts))
            .then(a.ip.cmp(&b.ip))
    });

    WebDetail {
        name: if q_name.is_empty() { "Unknown".into() } else { q_name },
        path: q_path,
        desc,
        publisher,
        running: !pids.is_empty(),
        pids,
        established,
        total_live,
        block_out: false, // per-app blocking needs Network Extension — see README
        block_in: false,
        listeners,
        nodes,
    }
}
