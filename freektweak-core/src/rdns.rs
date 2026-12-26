//! Background reverse-DNS resolver. The monitor shows remote hostnames
//! (GlassWire-style) without ever blocking the UI: `lookup()` answers from a
//! cache instantly and queues misses for a worker thread; the next refresh
//! picks up the name once the PTR answer arrives.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Condvar, Mutex, OnceLock};

struct R {
    done: HashMap<String, Option<String>>,
    queue: VecDeque<String>,
    queued: HashSet<String>,
}

fn shared() -> &'static (Mutex<R>, Condvar) {
    static S: OnceLock<(Mutex<R>, Condvar)> = OnceLock::new();
    S.get_or_init(|| {
        (
            Mutex::new(R {
                done: HashMap::new(),
                queue: VecDeque::new(),
                queued: HashSet::new(),
            }),
            Condvar::new(),
        )
    })
}

/// Skip PTR lookups that can never be useful (also dodges slow NetBIOS
/// resolution timeouts for LAN/broadcast addresses).
fn lookupable(ip: &str) -> bool {
    let b: Vec<u8> = ip.split('.').filter_map(|s| s.parse().ok()).collect();
    if b.len() != 4 {
        return false;
    }
    !(b[0] == 0
        || b[0] == 10
        || b[0] == 127
        || (b[0] == 172 && (16..=31).contains(&b[1]))
        || (b[0] == 192 && b[1] == 168)
        || (b[0] == 169 && b[1] == 254)
        || b[0] >= 224) // multicast / reserved / broadcast
}

/// Cached hostname for `ip`, or None while unresolved/unresolvable.
pub fn lookup(ip: &str) -> Option<String> {
    if !lookupable(ip) {
        return None;
    }
    let (m, cv) = shared();
    {
        let mut g = m.lock().unwrap();
        if let Some(v) = g.done.get(ip) {
            return v.clone();
        }
        if g.queued.insert(ip.to_string()) {
            g.queue.push_back(ip.to_string());
        }
    }
    cv.notify_one();
    // A worker may not exist yet on the first call.
    ensure_worker();
    None
}

fn ensure_worker() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(worker);
    });
}

fn worker() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Networking::WinSock::{WSAStartup, WSADATA};
        let mut wsa: WSADATA = std::mem::zeroed();
        WSAStartup(0x0202, &mut wsa);
    }
    loop {
        let (m, cv) = shared();
        let ip = {
            let mut g = m.lock().unwrap();
            loop {
                if let Some(ip) = g.queue.pop_front() {
                    g.queued.remove(&ip);
                    break ip;
                }
                g = cv.wait(g).unwrap();
            }
        };
        let name = resolve(&ip);
        m.lock().unwrap().done.insert(ip, name);
    }
}

#[cfg(windows)]
fn resolve(ip: &str) -> Option<String> {
    use windows_sys::Win32::Networking::WinSock::*;
    let parts: Vec<u8> = ip.split('.').filter_map(|s| s.parse().ok()).collect();
    if parts.len() != 4 {
        return None;
    }
    unsafe {
        let mut sa: SOCKADDR_IN = std::mem::zeroed();
        sa.sin_family = AF_INET;
        // Network byte order in memory: [a,b,c,d] little-endian value.
        sa.sin_addr.S_un.S_addr =
            u32::from_le_bytes([parts[0], parts[1], parts[2], parts[3]]);
        let mut buf = [0u16; 256];
        let rc = GetNameInfoW(
            &sa as *const _ as *const SOCKADDR,
            std::mem::size_of::<SOCKADDR_IN>() as i32,
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null_mut(),
            0,
            NI_NAMEREQD as i32,
        );
        if rc != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if s.is_empty() || s == ip {
            None
        } else {
            Some(s)
        }
    }
}

#[cfg(not(windows))]
fn resolve(_ip: &str) -> Option<String> {
    None
}
