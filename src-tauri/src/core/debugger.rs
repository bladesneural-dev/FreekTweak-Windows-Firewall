//! Packet debugger with two interchangeable capture engines:
//!
//! * **WinDivert** (preferred when its DLL is found — either next to the exe
//!   or under `tools\`, e.g. after the zapret download): true packet sniff at
//!   the network layer, both directions, per-packet metadata.
//! * **Raw socket** (`SIO_RCVALL`, built into Windows): zero external files,
//!   works out of the box with the admin rights we already require. Sees the
//!   traffic of the primary interface; on current Windows builds it captures
//!   both directions.
//!
//! Both engines observe only — nothing is dropped or delayed, so capture can
//! never break connectivity. For plain HTTP the request line and Host header
//! are parsed; for HTTPS the ClientHello SNI is extracted (payload itself is
//! encrypted); UDP:53 decodes the DNS query name. Every packet is matched to
//! a PID through the live connection tables.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
pub struct Packet {
    pub ts: u64,
    pub direction: String, // "out" | "in"
    pub src: String,
    pub dst: String,
    pub proto: String, // "HTTP" | "HTTPS" | "DNS" | "TCP" | "UDP" | "ERR"
    pub pid: u32,
    pub process: String,
    pub path: String,
    pub info: String, // parsed request line / Host / SNI / DNS name, or ""
    pub size: u32,
}

struct State {
    running: Arc<AtomicBool>,
    packets: Arc<Mutex<VecDeque<Packet>>>,
}

fn state() -> &'static State {
    static S: OnceLock<State> = OnceLock::new();
    S.get_or_init(|| State {
        running: Arc::new(AtomicBool::new(false)),
        packets: Arc::new(Mutex::new(VecDeque::new())),
    })
}

/// Where we look for the WinDivert library.
#[cfg(windows)]
fn dll_candidates() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("WinDivert.dll"));
        }
    }
    // zapret ships WinDivert under tools\<release>\bin\
    let tools = super::bypass::tools_dir();
    if let Some(inner) = find_dll(&tools, 3) {
        v.push(inner);
    }
    v.push(tools.join("WinDivert.dll"));
    v.push(std::path::PathBuf::from("WinDivert.dll")); // PATH / system
    v
}

#[cfg(windows)]
fn find_dll(dir: &std::path::Path, depth: u32) -> Option<std::path::PathBuf> {
    if depth == 0 || !dir.is_dir() {
        return None;
    }
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_file()
            && p.file_name()
                .map(|f| f.eq_ignore_ascii_case("WinDivert.dll"))
                .unwrap_or(false)
        {
            return Some(p);
        }
    }
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_dll(&p, depth - 1) {
                return Some(f);
            }
        }
    }
    None
}

/// Capture is always possible on Windows (raw socket fallback); the flag only
/// says whether the richer WinDivert engine is usable right now.
pub fn available() -> bool {
    cfg!(windows)
}

/// Which engine would be used if capture started now (for the UI hint).
pub fn engine_name() -> &'static str {
    #[cfg(windows)]
    {
        if imp::load_lib().is_some() {
            "windivert"
        } else {
            "rawsock"
        }
    }
    #[cfg(not(windows))]
    {
        "none"
    }
}

pub fn is_running() -> bool {
    state().running.load(Ordering::Relaxed)
}

pub fn packets() -> Vec<Packet> {
    let pids = super::stats::pid_map();
    let mut list: Vec<Packet> = state().packets.lock().unwrap().iter().cloned().collect();
    for pkt in &mut list {
        if pkt.path.is_empty() && pkt.pid > 0 {
            if let Some((_, path)) = pids.get(&pkt.pid) {
                pkt.path = path.clone();
            }
        }
    }
    list
}

pub fn clear() {
    state().packets.lock().unwrap().clear();
}

pub fn stop() {
    state().running.store(false, Ordering::Relaxed);
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn push_err(e: String) {
    let mut q = state().packets.lock().unwrap();
    q.push_back(Packet {
        ts: now_secs(),
        direction: "in".into(),
        src: String::new(),
        dst: String::new(),
        proto: "ERR".into(),
        pid: 0,
        process: "FreekTweak".into(),
        path: String::new(),
        info: e,
        size: 0,
    });
}

fn push_packet(pkt: Packet) {
    let mut q = state().packets.lock().unwrap();
    q.push_back(pkt);
    while q.len() > 500 {
        q.pop_front();
    }
}

/// Diagnostic row so the user can see the capture engine is actually alive —
/// without it a working-but-quiet capture looks identical to a broken one.
fn push_sys(msg: String) {
    push_packet(Packet {
        ts: now_secs(),
        direction: "in".into(),
        src: String::new(),
        dst: String::new(),
        proto: "SYS".into(),
        pid: 0,
        process: "FreekTweak".into(),
        path: String::new(),
        info: msg,
        size: 0,
    });
}

fn u16be(b: &[u8], i: usize) -> u16 {
    ((b[i] as u16) << 8) | b[i + 1] as u16
}

/// Map a local port to its owning PID/process via the live connection cache
/// (TCP) and the iphlpapi UDP table (UDP sockets don't appear in the TCP
/// list).
fn pid_for_port(port: u16, udp: bool) -> (u32, String) {
    let needle = format!(":{port}");
    for c in super::stats::connections() {
        if c.local.ends_with(&needle) {
            return (c.pid, c.process);
        }
    }
    if udp {
        for r in super::nettable::udp_rows() {
            if r.local_port == port {
                let name = super::stats::pid_map()
                    .get(&r.pid)
                    .map(|(n, _)| n.clone())
                    .unwrap_or_default();
                return (r.pid, name);
            }
        }
    }
    (0, String::new())
}

/// Minimal IPv4 parse shared by both engines. `local` is our interface IPv4
/// in host order for direction detection (0 = unknown → treat non-loopback
/// source as outbound).
fn parse_ipv4(p: &[u8], local: u32, want_pid: u32) -> Option<Packet> {
    if p.len() < 20 || (p[0] >> 4) != 4 {
        return None;
    }
    let ihl = ((p[0] & 0x0f) as usize) * 4;
    if p.len() < ihl + 8 {
        return None;
    }
    let src_u32 = u32::from_be_bytes([p[12], p[13], p[14], p[15]]);
    let dst_u32 = u32::from_be_bytes([p[16], p[17], p[18], p[19]]);
    let src_ip = format!("{}.{}.{}.{}", p[12], p[13], p[14], p[15]);
    let dst_ip = format!("{}.{}.{}.{}", p[16], p[17], p[18], p[19]);
    let proto_num = p[9];
    let seg = &p[ihl..];

    let outbound = if local == 0 {
        src_u32 != dst_u32 && !dst_ip.starts_with("127.")
    } else {
        src_u32 == local
    };
    if local != 0 && src_u32 != local && dst_u32 != local {
        return None; // not ours (promiscuous noise)
    }

    let (sport, dport, payload, is_udp) = if proto_num == 6 {
        if seg.len() < 20 {
            return None;
        }
        let data_off = ((seg[12] >> 4) as usize) * 4;
        let pl = if seg.len() > data_off { &seg[data_off..] } else { &[][..] };
        // Pure ACKs with no payload carry no signal — dropping them here
        // keeps the packet list readable on busy connections.
        let flags = seg[13];
        if pl.is_empty() && (flags & 0x07) == 0 {
            return None;
        }
        (u16be(seg, 0), u16be(seg, 2), pl, false)
    } else if proto_num == 17 {
        if seg.len() < 8 {
            return None;
        }
        let pl = if seg.len() > 8 { &seg[8..] } else { &[][..] };
        (u16be(seg, 0), u16be(seg, 2), pl, true)
    } else {
        return None;
    };

    let local_port = if outbound { sport } else { dport };
    let (pid, process) = pid_for_port(local_port, is_udp);
    if want_pid != 0 && pid != want_pid {
        return None;
    }

    let mut proto = if is_udp { "UDP" } else { "TCP" }.to_string();
    let mut info = String::new();
    let ports = (sport, dport);

    if !is_udp && (ports.0 == 80 || ports.1 == 80) {
        proto = "HTTP".into();
        if !payload.is_empty() {
            if let Ok(txt) = std::str::from_utf8(&payload[..payload.len().min(400)]) {
                if let Some(line) = txt.lines().next() {
                    if line.starts_with("GET ")
                        || line.starts_with("POST ")
                        || line.starts_with("PUT ")
                        || line.starts_with("HEAD ")
                        || line.starts_with("DELETE ")
                        || line.starts_with("HTTP/")
                    {
                        info = line.trim().to_string();
                    }
                }
                for l in txt.lines() {
                    if let Some(h) = l.strip_prefix("Host:") {
                        if info.is_empty() {
                            info = format!("Host: {}", h.trim());
                        } else {
                            info = format!("{}  ({})", info, h.trim());
                        }
                        break;
                    }
                }
            }
        }
    } else if !is_udp && (ports.0 == 443 || ports.1 == 443) {
        proto = "HTTPS".into();
        if let Some(sni) = tls_sni(payload) {
            info = format!("TLS → {sni}");
        }
    } else if is_udp && (ports.0 == 53 || ports.1 == 53) {
        proto = "DNS".into();
        if let Some(name) = dns_name(payload) {
            info = format!("query → {name}");
        }
    }

    Some(Packet {
        ts: now_secs(),
        direction: if outbound { "out" } else { "in" }.into(),
        src: format!("{src_ip}:{sport}"),
        dst: format!("{dst_ip}:{dport}"),
        proto,
        pid,
        process,
        path: String::new(),
        info,
        size: p.len() as u32,
    })
}

/// Extract the SNI host from a TLS ClientHello, if this payload is one.
fn tls_sni(p: &[u8]) -> Option<String> {
    // TLS record: type(22=handshake) ver(2) len(2); handshake: type(1=ClientHello)...
    if p.len() < 45 || p[0] != 0x16 || p[5] != 0x01 {
        return None;
    }
    let mut i = 43; // skip to session id length (record 5 + handshake 4 + ver 2 + random 32)
    if i >= p.len() {
        return None;
    }
    let sid = p[i] as usize;
    i += 1 + sid;
    if i + 2 > p.len() {
        return None;
    }
    let cs = ((p[i] as usize) << 8) | p[i + 1] as usize;
    i += 2 + cs;
    if i + 1 > p.len() {
        return None;
    }
    let cm = p[i] as usize;
    i += 1 + cm;
    if i + 2 > p.len() {
        return None;
    }
    i += 2; // skip ext total length
    while i + 4 <= p.len() {
        let etype = ((p[i] as usize) << 8) | p[i + 1] as usize;
        let elen = ((p[i + 2] as usize) << 8) | p[i + 3] as usize;
        i += 4;
        if etype == 0 {
            // server_name extension
            if i + 5 > p.len() {
                return None;
            }
            let name_len = ((p[i + 3] as usize) << 8) | p[i + 4] as usize;
            let start = i + 5;
            if start + name_len <= p.len() {
                return std::str::from_utf8(&p[start..start + name_len])
                    .ok()
                    .map(|s| s.to_string());
            }
            return None;
        }
        i += elen;
    }
    None
}

/// First query name from a DNS payload.
fn dns_name(p: &[u8]) -> Option<String> {
    if p.len() < 13 {
        return None;
    }
    let mut out = String::new();
    let mut i = 12; // header
    while i < p.len() {
        let n = p[i] as usize;
        if n == 0 {
            break;
        }
        if n > 63 || i + 1 + n > p.len() {
            return None;
        }
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(&String::from_utf8_lossy(&p[i + 1..i + 1 + n]));
        i += 1 + n;
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Windows engines
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::*;
    use libloading::{Library, Symbol};

    type OpenFn = unsafe extern "system" fn(*const i8, i32, i16, u64) -> isize;
    type RecvFn = unsafe extern "system" fn(isize, *mut u8, u32, *mut u32, *mut u8) -> i32;
    type CloseFn = unsafe extern "system" fn(isize) -> i32;

    const LAYER_NETWORK: i32 = 0;
    const FLAG_SNIFF: u64 = 0x0001;
    const FLAG_RECV_ONLY: u64 = 0x0008;
    const INVALID: isize = -1;

    pub fn load_lib() -> Option<&'static Library> {
        // Load once and keep it — repeated LoadLibrary/FreeLibrary on every
        // status poll is wasted work, and the handle must outlive the thread.
        static LIB: OnceLock<Option<Library>> = OnceLock::new();
        LIB.get_or_init(|| {
            for p in dll_candidates() {
                if p.is_absolute() && !p.exists() {
                    continue;
                }
                unsafe {
                    if let Ok(l) = Library::new(&p) {
                        return Some(l);
                    }
                }
            }
            None
        })
        .as_ref()
    }

    /// Start capture for the given PID (0 = all). Prefers WinDivert when the
    /// DLL is present; otherwise falls back to the raw-socket engine.
    pub fn start(pid: u32) -> Result<(), String> {
        let running = state().running.clone();
        if running.load(Ordering::Relaxed) {
            return Ok(());
        }
        running.store(true, Ordering::Relaxed);
        let engine = if load_lib().is_some() { "WinDivert" } else { "raw socket" };
        crate::core::events::log("engine", "FreekTweak debugger", 0, "", "",
            &format!("capture started ({engine})"));
        if let Some(lib) = load_lib() {
            std::thread::spawn(move || {
                let res = divert_loop(lib, pid);
                state().running.store(false, Ordering::Relaxed);
                if let Err(e) = res {
                    push_err(e);
                }
            });
        } else {
            std::thread::spawn(move || {
                let res = rawsock_loop(pid);
                state().running.store(false, Ordering::Relaxed);
                if let Err(e) = res {
                    push_err(e);
                }
            });
        }
        Ok(())
    }

    /// The default WinDivert filter. Must be broad: most modern traffic is
    /// QUIC (udp/443), and narrowing to tcp 80/443 + dns made the debugger
    /// look dead on a typical machine. Payload-less ACKs are dropped later
    /// in parse_ipv4, so noise stays low.
    const DIVERT_FILTER: &[u8] = b"tcp or udp\0";

    fn divert_loop(lib: &'static Library, want_pid: u32) -> Result<(), String> {
        unsafe {
            let open: Symbol<OpenFn> = lib.get(b"WinDivertOpen").map_err(|e| e.to_string())?;
            let recv: Symbol<RecvFn> = lib.get(b"WinDivertRecv").map_err(|e| e.to_string())?;
            let close: Symbol<CloseFn> = lib.get(b"WinDivertClose").map_err(|e| e.to_string())?;

            let handle = open(
                DIVERT_FILTER.as_ptr() as *const i8,
                LAYER_NETWORK,
                0,
                FLAG_SNIFF | FLAG_RECV_ONLY,
            );
            if handle == INVALID {
                // Driver load failed (no admin or policy) — degrade to the
                // raw-socket engine instead of showing an error.
                return rawsock_loop(want_pid);
            }
            push_sys(format!("WinDivert capturing (filter: tcp or udp){}", pid_note(want_pid)));

            let mut buf = vec![0u8; 65535];
            // WINDIVERT_ADDRESS v2: Timestamp(8) + fields(4) + Reserved2(4)
            // + union(64) = 80 bytes. Short buffers get overrun.
            let mut addr = [0u8; 80];
            while state().running.load(Ordering::Relaxed) {
                let mut recv_len: u32 = 0;
                let ok = recv(
                    handle,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut recv_len,
                    addr.as_mut_ptr(),
                );
                if ok == 0 || recv_len == 0 {
                    continue;
                }
                // v2 layout: Timestamp@0-7, then a UINT32 bitfield at 8-11
                // (Layer=8-15, Event=16-23, Sniffed=24, Outbound=25…).
                // Outbound = byte 10, bit 1. Both old guesses were wrong.
                let outbound = (addr[10] & 0x02) != 0;
                if let Some(pkt) = parse_ipv4_divert(&buf[..recv_len as usize], outbound, want_pid) {
                    push_packet(pkt);
                }
            }
            close(handle);
        }
        Ok(())
    }

    /// Thin adapter: WinDivert gives us the direction bit directly.
    fn parse_ipv4_divert(p: &[u8], outbound: bool, want_pid: u32) -> Option<Packet> {
        if p.len() < 20 || (p[0] >> 4) != 4 {
            return None;
        }
        let src_u32 = u32::from_be_bytes([p[12], p[13], p[14], p[15]]);
        let dst_u32 = u32::from_be_bytes([p[16], p[17], p[18], p[19]]);
        // Feed a synthetic "local" so parse_ipv4's direction logic matches:
        // outbound → pretend src is local; inbound → pretend dst is local.
        let local = if outbound { src_u32 } else { dst_u32 };
        parse_ipv4(p, local, want_pid)
    }

    // ----- raw socket engine (no external files needed) ---------------------

    fn rawsock_loop(want_pid: u32) -> Result<(), String> {
        use windows_sys::Win32::Networking::WinSock::*;

        unsafe {
            let mut wsa: WSADATA = std::mem::zeroed();
            if WSAStartup(0x0202, &mut wsa) != 0 {
                return Err("WSAStartup failed".into());
            }
            let res = rawsock_inner(want_pid);
            let _ = WSACleanup();
            res
        }
    }

    fn rawsock_inner(want_pid: u32) -> Result<(), String> {
        use windows_sys::Win32::Networking::WinSock::*;

        unsafe {
            {
                let local = local_ipv4().ok_or_else(|| {
                    "could not determine a local IPv4 address".to_string()
                })?;

                let s = socket(AF_INET as i32, SOCK_RAW, IPPROTO_IP);
                if s == INVALID_SOCKET {
                    return Err(format!("raw socket failed: {}", WSAGetLastError()));
                }

                // 400 ms recv timeout so stop() is responsive.
                let tv: i32 = 400;
                setsockopt(
                    s,
                    SOL_SOCKET,
                    SO_RCVTIMEO,
                    &tv as *const i32 as *const u8,
                    4,
                );

                let mut sa: SOCKADDR_IN = std::mem::zeroed();
                sa.sin_family = AF_INET;
                // sockaddr needs network byte order: local.to_be() stores the
                // octets [a,b,c,d] in memory in that order (same as inet_addr).
                sa.sin_addr.S_un.S_addr = local.to_be();
                if bind(
                    s,
                    &sa as *const _ as *const SOCKADDR,
                    std::mem::size_of::<SOCKADDR_IN>() as i32,
                ) != 0
                {
                    closesocket(s);
                    return Err(format!("bind failed: {}", WSAGetLastError()));
                }

                let mode: u32 = 1;
                let mut ret: u32 = 0;
                if WSAIoctl(
                    s,
                    SIO_RCVALL,
                    &mode as *const u32 as *const _,
                    4,
                    std::ptr::null_mut(),
                    0,
                    &mut ret,
                    std::ptr::null_mut(),
                    None,
                ) != 0
                {
                    closesocket(s);
                    return Err(format!(
                        "SIO_RCVALL failed: {} (needs admin)",
                        WSAGetLastError()
                    ));
                }

                push_sys(format!(
                    "raw socket on {}.{}.{}.{} — SIO_RCVALL{}",
                    (local >> 24) & 0xff,
                    (local >> 16) & 0xff,
                    (local >> 8) & 0xff,
                    local & 0xff,
                    pid_note(want_pid)
                ));

                let mut buf = vec![0u8; 65536];
                while state().running.load(Ordering::Relaxed) {
                    let n = recv(s, buf.as_mut_ptr() as *mut u8, buf.len() as i32, 0);
                    if n <= 0 {
                        continue; // timeout or error — re-check the flag
                    }
                    if let Some(pkt) = parse_ipv4(&buf[..n as usize], local, want_pid) {
                        push_packet(pkt);
                    }
                }
                closesocket(s);
                Ok(())
            }
        }
    }

    fn pid_note(want_pid: u32) -> String {
        if want_pid == 0 {
            String::new()
        } else {
            format!(", pid {want_pid}")
        }
    }

    /// IPv4 of the interface that carries default-route traffic, as a
    /// host-order u32 (same domain as src/dst u32s in parse_ipv4).
    ///
    /// Old code used gethostname→gethostbyname which returns the *first*
    /// non-loopback address — on machines with Hyper-V/WSL/VPN adapters that
    /// is usually a dead virtual NIC, so the raw socket bound to it and saw
    /// nothing. The connect() trick picks the interface of the default
    /// route instead (UDP connect sends no packets).
    fn local_ipv4() -> Option<u32> {
        use windows_sys::Win32::Networking::WinSock::*;
        unsafe {
            let s = socket(AF_INET as i32, SOCK_DGRAM, IPPROTO_UDP);
            if s == INVALID_SOCKET {
                return None;
            }
            let mut sa: SOCKADDR_IN = std::mem::zeroed();
            sa.sin_family = AF_INET;
            sa.sin_port = 80u16.to_be();
            sa.sin_addr.S_un.S_addr = u32::from_le_bytes([8, 8, 8, 8]);
            let rc = connect(s, &sa as *const _ as *const SOCKADDR,
                std::mem::size_of::<SOCKADDR_IN>() as i32);
            if rc != 0 {
                closesocket(s);
                return local_ipv4_fallback();
            }
            let mut name: SOCKADDR_IN = std::mem::zeroed();
            let mut nlen = std::mem::size_of::<SOCKADDR_IN>() as i32;
            let ok = getsockname(s, &mut name as *mut _ as *mut SOCKADDR, &mut nlen);
            closesocket(s);
            if ok != 0 {
                return local_ipv4_fallback();
            }
            let a = name.sin_addr.S_un.S_addr.to_le_bytes(); // [a,b,c,d]
            Some(u32::from_be_bytes(a))
        }
    }

    /// gethostname fallback when the route trick fails (offline machine).
    fn local_ipv4_fallback() -> Option<u32> {
        use windows_sys::Win32::Networking::WinSock::*;
        unsafe {
            let mut name = [0i8; 256];
            if gethostname(name.as_mut_ptr() as *mut u8, 256) != 0 {
                return None;
            }
            let he = gethostbyname(name.as_ptr() as *const u8);
            if he.is_null() {
                return None;
            }
            let mut list = (*he).h_addr_list;
            while !(*list).is_null() {
                let b = *(*list as *const [u8; 4]);
                list = list.add(1);
                if b[0] == 127 {
                    continue;
                }
                return Some(u32::from_be_bytes(b));
            }
            None
        }
    }
}

#[cfg(windows)]
pub fn start(pid: u32) -> Result<(), String> {
    imp::start(pid)
}
#[cfg(not(windows))]
pub fn start(_pid: u32) -> Result<(), String> {
    Err("Windows only".into())
}
