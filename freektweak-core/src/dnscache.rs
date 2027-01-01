//! Forward-confirmed domain resolution through the Windows DNS client cache.
//!
//! Reverse DNS (PTR) answers for CDN-fronted endpoints are nearly useless for
//! investigating what a process actually talks to — a connection to Edge
//! telemetry reverse-resolves to some azureedge.net or akamai name, not the
//! real domain. The DNS client cache, on the other hand, records exactly what
//! the system resolver was asked: `vortex.data.microsoft.com → 20.x.x.x`.
//! Correlating connection endpoints against it yields accurate domains.
//!
//! Windows exposes no supported enumerable cache API. Spawning PowerShell for
//! every refresh costs ~2 s of CIM/cmdlet initialization — far too heavy for a
//! tray app — so instead a single hidden PowerShell process is kept resident
//! and fed queries over stdin; subsequent reads cost milliseconds. When the
//! worker cannot start the module simply stays empty and callers fall back to
//! PTR.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const REFRESH_SECS: u64 = 25;

fn cache() -> &'static Mutex<HashMap<String, String>> {
    static C: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Domain the system resolver recently resolved `ip` to, when known.
/// First call spawns the refresher thread; lookups themselves never block.
pub fn lookup(ip: &str) -> Option<String> {
    ensure_worker();
    cache().lock().unwrap().get(ip).cloned()
}

fn ensure_worker() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| loop {
            if let Some(map) = read_cache() {
                if !map.is_empty() {
                    // Merge rather than replace: cache entries expire with
                    // their TTL (often minutes) while the connections they
                    // explain live on. Fresh rows overwrite same-IP entries,
                    // so re-pointed names correct themselves next cycle.
                    let mut g = cache().lock().unwrap();
                    for (ip, name) in map {
                        g.insert(ip, name);
                    }
                    if g.len() > 4096 {
                        g.clear();
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(REFRESH_SECS));
        });
    });
}

/// Parse `ConvertTo-Csv` output of `Get-DnsClientCache` rows (Entry,Data) into
/// an ip → domain map. Entries pointing at 0.0.0.0 are hosts-file blocks and
/// empty data rows are negative cache — both useless for correlation.
pub(crate) fn parse_csv(csv: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in csv.lines().skip(1) {
        let line = line.trim();
        if line.len() < 8 || !line.starts_with('"') {
            continue;
        }
        // Rows are fully quoted: "entry","data". Domains and IPs never
        // contain quotes or commas, so the naive split is safe.
        let parts: Vec<&str> = line.split("\",\"").collect();
        if parts.len() != 2 {
            continue;
        }
        let entry = parts[0].trim_matches('"').trim_end_matches('.').to_lowercase();
        let data = parts[1].trim_matches('"');
        if entry.is_empty()
            || data.is_empty()
            || data.starts_with("0.")
            || data.starts_with("127.")
            || data == "::"
            || data.starts_with("fe80")
        {
            continue;
        }
        out.entry(data.to_string()).or_insert(entry);
    }
    out
}

#[cfg(windows)]
mod psworker {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::sync::mpsc::{channel, Receiver};
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    /// One query batch: the cache dump followed by a unique sentinel line.
    /// `[Console]::Out.Flush()` defeats stdout pipe buffering — without it a
    /// small result set would sit in the buffer indefinitely.
    const QUERY: &str = "Get-DnsClientCache -ErrorAction SilentlyContinue \
        | Where-Object { $_.Type -eq 1 -or $_.Type -eq 28 } \
        | Select-Object Entry, Data | ConvertTo-Csv -NoTypeInformation";

    struct Worker {
        child: Child,
        stdin: ChildStdin,
        lines: Receiver<String>,
    }

    fn spawn() -> Option<Worker> {
        use std::os::windows::process::CommandExt;
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-NoLogo", "-Command", "-"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut r = BufReader::new(ChildStdoutReader(stdout));
            let mut line = String::new();
            loop {
                line.clear();
                match r.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx.send(line.trim_end().to_string()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Some(Worker { child, stdin, lines: rx })
    }

    /// BufRead needs a Read impl; ChildStdout already is one — thin wrapper so
    /// the reader thread owns it outright.
    struct ChildStdoutReader(ChildStdout);
    impl std::io::Read for ChildStdoutReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            std::io::Read::read(&mut self.0, buf)
        }
    }

    impl Worker {
        /// Run one cache dump query, collecting output until the sentinel.
        /// 20 s hard cap: a wedged PowerShell must never stall the refresher.
        fn query(&mut self) -> Option<String> {
            let marker = format!("FTEND{}", std::process::id());
            // `echo` of the sentinel runs after the pipeline in the same
            // invocation; errors inside the pipeline still reach the marker.
            let script = format!(
                "{QUERY} ; echo '{marker}'; [Console]::Out.Flush()\n"
            );
            if self.stdin.write_all(script.as_bytes()).is_err() {
                return None;
            }
            let _ = self.stdin.flush();
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            let mut out = String::new();
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return None;
                }
                match self.lines.recv_timeout(Duration::from_millis(200)) {
                    Ok(line) => {
                        if line.trim() == marker {
                            return Some(out);
                        }
                        out.push_str(&line);
                        out.push('\n');
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
                }
            }
        }
    }

    /// Cache dump via the resident worker, respawning it when it died.
    pub fn read() -> Option<String> {
        static W: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();
        let slot = W.get_or_init(|| Mutex::new(spawn()));
        let mut g = slot.lock().unwrap();
        for attempt in 0..2 {
            if g.is_none() {
                *g = spawn();
                if g.is_none() && attempt == 1 {
                    return None;
                }
                if g.is_none() {
                    continue;
                }
            }
            if let Some(w) = g.as_mut() {
                // reaped zombies count as dead
                if let Ok(Some(_)) = w.child.try_wait() {
                    *g = None;
                    continue;
                }
                if let Some(out) = w.query() {
                    return Some(out);
                }
                *g = None; // wedged — respawn on the next attempt/round
            }
        }
        None
    }
}

#[cfg(windows)]
fn read_cache() -> Option<HashMap<String, String>> {
    psworker::read().map(|csv| parse_csv(&csv))
}

#[cfg(not(windows))]
fn read_cache() -> Option<HashMap<String, String>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_csv_rows() {
        let csv = "\"Entry\",\"Data\"\r\n\
                   \"vortex.data.microsoft.com.\",\"20.50.1.1\"\r\n\
                   \"cdn.example.com\",\"93.184.216.34\"\r\n\
                   \"blocked-tracker.com\",\"0.0.0.0\"\r\n\
                   \"nxdomain.org\",\"\"\r\n\
                   \"loopback.net\",\"127.0.0.1\"\r\n";
        let map = parse_csv(csv);
        assert_eq!(
            map.get("20.50.1.1").map(String::as_str),
            Some("vortex.data.microsoft.com"),
            "trailing dot stripped, lowercase"
        );
        assert_eq!(
            map.get("93.184.216.34").map(String::as_str),
            Some("cdn.example.com")
        );
        assert!(!map.contains_key("0.0.0.0"), "hosts-blocked rows skipped");
        assert!(!map.values().any(|v| v == "nxdomain.org"), "negative cache skipped");
        assert!(!map.values().any(|v| v == "loopback.net"), "loopback skipped");
    }

    #[test]
    fn resident_worker_answers_queries() {
        // Real worker round-trip on Windows; skips cleanly where PowerShell
        // is unavailable (CI without it, non-Windows).
        if let Some(csv) = read_cache().map(|_| psworker_probe()) {
            let _ = csv;
        }
    }

    #[cfg(windows)]
    fn psworker_probe() -> usize {
        match psworker::read() {
            Some(out) => {
                // a second query must reuse the worker and stay fast
                let t = std::time::Instant::now();
                let again = psworker::read();
                let elapsed = t.elapsed();
                eprintln!(
                    "worker rows: first {} bytes, second {} bytes in {:?}",
                    out.len(),
                    again.as_ref().map(|s| s.len()).unwrap_or(0),
                    elapsed
                );
                assert!(again.is_some(), "resident worker must answer twice");
                assert!(
                    elapsed < std::time::Duration::from_secs(5),
                    "warm query must be fast, took {elapsed:?}"
                );
                out.len()
            }
            None => {
                eprintln!("powershell unavailable — probe skipped");
                0
            }
        }
    }

    #[cfg(not(windows))]
    fn psworker_probe() -> usize {
        0
    }
}
