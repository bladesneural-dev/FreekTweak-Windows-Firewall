//! Persistent event journal — "what connected where, when, and what was
//! blocked". One JSON object per line in `ProgramData\FreekTweak\events.jsonl`
//! (append-only, rotated when it grows past the cap). The Events tab reads
//! the tail; the file survives restarts so history is real history.
//!
//! Kinds: "conn" (new app/connection seen), "block"/"unblock" (firewall
//! actions), "engine" (bypass start/stop), plus system changes ("defender",
//! "updates", "hosts", "proxy", "start", "stop").

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

const LOG_NAME: &str = "events.jsonl";
const MAX_BYTES: u64 = 512 * 1024; // rotate past ~0.5 MB
const KEEP_TAIL: usize = 1500; // lines kept after rotation

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub ts: u64,
    pub kind: String,
    pub process: String,
    pub pid: u32,
    pub path: String,
    pub remote: String,
    pub host: String,
    pub detail: String,
}

fn log_path() -> std::path::PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    std::path::PathBuf::from(base).join("FreekTweak").join(LOG_NAME)
}

fn file_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Append one event. Cheap enough to call per new connection.
pub fn log(kind: &str, process: &str, pid: u32, path: &str, remote: &str, detail: &str) {
    let ev = Event {
        ts: now_secs(),
        kind: kind.to_string(),
        process: process.to_string(),
        pid,
        path: path.to_string(),
        remote: remote.to_string(),
        host: if remote.is_empty() {
            String::new()
        } else {
            remote
                .rsplit_once(':')
                .and_then(|(ip, _)| super::rdns::lookup(ip))
                .unwrap_or_default()
        },
        detail: detail.to_string(),
    };
    let _g = file_lock().lock().unwrap();
    let p = log_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        if let Ok(line) = serde_json::to_string(&ev) {
            let _ = writeln!(f, "{line}");
        }
    }
    rotate_if_needed(&p);
}

fn rotate_if_needed(p: &std::path::Path) {
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    if size < MAX_BYTES {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(p) {
        let lines: Vec<&str> = text.lines().collect();
        let tail = &lines[lines.len().saturating_sub(KEEP_TAIL)..];
        let _ = std::fs::write(p, tail.join("\n") + "\n");
    }
}

/// Last `limit` events, newest first.
pub fn list(limit: usize) -> Vec<Event> {
    let _g = file_lock().lock().unwrap();
    let text = std::fs::read_to_string(log_path()).unwrap_or_default();
    let mut out: Vec<Event> = text
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str(l).ok())
        .take(limit)
        .collect();
    // back-fill host names that resolved after the event was logged
    for e in &mut out {
        if e.host.is_empty() {
            if let Some((ip, _)) = e.remote.rsplit_once(':') {
                if let Some(h) = super::rdns::lookup(ip) {
                    e.host = h;
                }
            }
        }
    }
    out
}

pub fn clear() {
    let _g = file_lock().lock().unwrap();
    let _ = std::fs::write(log_path(), "");
}

pub fn count() -> usize {
    let _g = file_lock().lock().unwrap();
    std::fs::read_to_string(log_path())
        .map(|t| t.lines().count())
        .unwrap_or(0)
}
