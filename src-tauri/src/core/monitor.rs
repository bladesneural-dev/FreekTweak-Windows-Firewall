//! Live connection monitor. Enumerates active TCP connections with their
//! owning PID (the user-mode, driver-free equivalent of what GlassWire shows)
//! and resolves each PID to a process name. Built on the connection table that
//! Windows already exposes through `netstat`, with a single `Win32_Process`
//! query to map PIDs to image names and paths.

use super::CoreResult;
use serde::Serialize;

/// Cumulative network byte counters. Served from the background cache so the
/// UI never blocks on a process launch.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct NetCounters {
    pub rx: u64,
    pub tx: u64,
}

pub fn net_counters() -> NetCounters {
    let c = super::stats::counters();
    NetCounters { rx: c.rx, tx: c.tx }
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

pub fn snapshot() -> CoreResult<Vec<Connection>> {
    // Connections are enumerated by the background sampler; read the cache.
    Ok(super::stats::connections())
}
