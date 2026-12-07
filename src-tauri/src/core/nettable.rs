//! Native IPv4 network tables via iphlpapi. This is the driver-free
//! replacement for spawning `netstat -ano` / `netstat -e` on a timer: one FFI
//! call per refresh instead of a process launch, and the TCP table already
//! carries the owning PID for every row.

use std::net::Ipv4Addr;

#[derive(Debug, Clone)]
pub struct TcpRow {
    pub local: String,
    pub remote: String,
    pub state: String,
    pub pid: u32,
}

#[derive(Debug, Clone)]
pub struct UdpRow {
    pub local: String,
    pub local_port: u16,
    pub pid: u32,
}

#[derive(Debug, Clone)]
pub struct ArpRow {
    pub ip: String,
    pub mac: String,
    /// "dynamic" | "static" | "other"
    pub kind: &'static str,
}

/// dotted-quad decode: dwLocalAddr stores the first octet in the low byte.
fn ip(be_dword: u32) -> String {
    Ipv4Addr::from(be_dword.to_le_bytes()).to_string()
}

/// port decode: the u32 field holds the 16-bit port in network byte order.
fn port(dw: u32) -> u16 {
    u16::from_be((dw & 0xFFFF) as u16)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::NetworkManagement::IpHelper::*;

    fn state_name(s: u32) -> &'static str {
        match s as i32 {
            MIB_TCP_STATE_CLOSED => "CLOSED",
            MIB_TCP_STATE_LISTEN => "LISTENING",
            MIB_TCP_STATE_SYN_SENT => "SYN_SENT",
            MIB_TCP_STATE_SYN_RCVD => "SYN_RCVD",
            MIB_TCP_STATE_ESTAB => "ESTABLISHED",
            MIB_TCP_STATE_FIN_WAIT1 => "FIN_WAIT1",
            MIB_TCP_STATE_FIN_WAIT2 => "FIN_WAIT2",
            MIB_TCP_STATE_CLOSE_WAIT => "CLOSE_WAIT",
            MIB_TCP_STATE_CLOSING => "CLOSING",
            MIB_TCP_STATE_LAST_ACK => "LAST_ACK",
            MIB_TCP_STATE_TIME_WAIT => "TIME_WAIT",
            MIB_TCP_STATE_DELETE_TCB => "DELETE_TCB",
            _ => "UNKNOWN",
        }
    }

    pub fn tcp_rows() -> Vec<TcpRow> {
        unsafe {
            let mut size: u32 = 0;
            GetExtendedTcpTable(
                std::ptr::null_mut(),
                &mut size,
                0,
                2, // AF_INET
                TCP_TABLE_OWNER_PID_ALL,
                0,
            );
            if size == 0 {
                return Vec::new();
            }
            let mut buf = vec![0u8; size as usize];
            if GetExtendedTcpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                2,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            ) != 0
            {
                return Vec::new();
            }
            let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
            let rows = std::slice::from_raw_parts(
                table.table.as_ptr(),
                table.dwNumEntries as usize,
            );
            rows.iter()
                .map(|r| TcpRow {
                    local: format!("{}:{}", ip(r.dwLocalAddr), port(r.dwLocalPort)),
                    remote: format!("{}:{}", ip(r.dwRemoteAddr), port(r.dwRemotePort)),
                    state: state_name(r.dwState).to_string(),
                    pid: r.dwOwningPid,
                })
                .collect()
        }
    }

    pub fn udp_rows() -> Vec<UdpRow> {
        unsafe {
            let mut size: u32 = 0;
            GetExtendedUdpTable(
                std::ptr::null_mut(),
                &mut size,
                0,
                2,
                UDP_TABLE_OWNER_PID,
                0,
            );
            if size == 0 {
                return Vec::new();
            }
            let mut buf = vec![0u8; size as usize];
            if GetExtendedUdpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                2,
                UDP_TABLE_OWNER_PID,
                0,
            ) != 0
            {
                return Vec::new();
            }
            let table = &*(buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID);
            let rows = std::slice::from_raw_parts(
                table.table.as_ptr(),
                table.dwNumEntries as usize,
            );
            rows.iter()
                .map(|r| UdpRow {
                    local: format!("{}:{}", ip(r.dwLocalAddr), port(r.dwLocalPort)),
                    local_port: port(r.dwLocalPort),
                    pid: r.dwOwningPid,
                })
                .collect()
        }
    }

    /// ARP/neighbor table — the LAN devices this host has talked to.
    /// `arp -a` without spawning a process.
    pub fn arp_rows() -> Vec<ArpRow> {
        unsafe {
            let mut size: u32 = 0;
            GetIpNetTable(std::ptr::null_mut(), &mut size, 0);
            if size == 0 {
                return Vec::new();
            }
            let mut buf = vec![0u8; size as usize];
            if GetIpNetTable(buf.as_mut_ptr() as *mut MIB_IPNETTABLE, &mut size, 0) != 0 {
                return Vec::new();
            }
            let t = &*(buf.as_ptr() as *const MIB_IPNETTABLE);
            let rows = std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize);
            rows.iter()
                .filter(|r| r.dwPhysAddrLen > 0 && r.dwPhysAddrLen <= 8)
                .filter(|r| r.Anonymous.dwType == 3 || r.Anonymous.dwType == 4)
                .map(|r| {
                    let mac = r.bPhysAddr[..r.dwPhysAddrLen as usize]
                        .iter()
                        .map(|b| format!("{:02X}", b))
                        .collect::<Vec<_>>()
                        .join(":");
                    ArpRow {
                        ip: ip(r.dwAddr),
                        mac,
                        kind: if r.Anonymous.dwType == 4 {
                            "static"
                        } else {
                            "dynamic"
                        },
                    }
                })
                .collect()
        }
    }

    /// Sum of received/transmitted bytes across all physical interfaces
    /// (loopback excluded) — same numbers `netstat -e` reports.
    pub fn if_counters() -> Option<(u64, u64)> {
        unsafe {
            let mut size: u32 = 0;
            GetIfTable(std::ptr::null_mut(), &mut size, 0);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            if GetIfTable(buf.as_mut_ptr() as *mut MIB_IFTABLE, &mut size, 0) != 0 {
                return None;
            }
            let t = &*(buf.as_ptr() as *const MIB_IFTABLE);
            let rows =
                std::slice::from_raw_parts(t.table.as_ptr(), t.dwNumEntries as usize);
            let mut rx = 0u64;
            let mut tx = 0u64;
            for r in rows {
                if r.dwType == MIB_IF_TYPE_LOOPBACK {
                    continue;
                }
                rx += r.dwInOctets as u64;
                tx += r.dwOutOctets as u64;
            }
            Some((rx, tx))
        }
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod stub {
    use super::*;

    pub fn tcp_rows() -> Vec<TcpRow> {
        Vec::new()
    }
    pub fn udp_rows() -> Vec<UdpRow> {
        Vec::new()
    }
    pub fn arp_rows() -> Vec<ArpRow> {
        Vec::new()
    }
    pub fn if_counters() -> Option<(u64, u64)> {
        None
    }
}

#[cfg(not(windows))]
pub use stub::*;
