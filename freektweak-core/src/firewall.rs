//! Firewall rule management. Rules are applied through the Windows Filtering
//! Platform via the built-in Windows Firewall engine (the supported user-mode
//! path — no kernel driver, no signing requirement). Every rule FreekTweak
//! creates is tagged so we can list and remove exactly our own rules without
//! touching the user's existing ones.

use super::{CoreError, CoreResult, TweakState};
use serde::{Deserialize, Serialize};
use std::process::Command;

/// Prefix stamped on every rule name we own.
const TAG: &str = "FreekTweak";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppRule {
    /// Full path to the executable the rule applies to.
    pub path: String,
    /// Friendly display name (file name).
    pub name: String,
    pub block_out: bool,
    pub block_in: bool,
    /// When set, the rule only blocks traffic to this remote address
    /// (per-endpoint block from the connection web view).
    #[serde(default)]
    pub remote_ip: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    In,
    Out,
}

fn netsh(args: &[&str]) -> CoreResult<std::process::Output> {
    let mut c = Command::new("netsh");
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = c.output()?;
    if out.status.success() {
        Ok(out)
    } else {
        // netsh reports failures (no admin rights, bad args) as localized
        // text on stdout, usually with stderr empty — check both.
        let msg = [out.stderr.as_slice(), out.stdout.as_slice()]
            .iter()
            .map(|b| String::from_utf8_lossy(b).trim().to_string())
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| format!("netsh exited with {}", out.status));
        Err(CoreError::Other(msg))
    }
}

// ---- Fast rule store -------------------------------------------------------
// We keep our own list of the rules FreekTweak created in a small JSON file, so
// listing is instant instead of parsing the machine's entire firewall table.

fn store_path() -> std::path::PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    std::path::PathBuf::from(base).join("FreekTweak").join("rules.json")
}

fn load_store() -> Vec<AppRule> {
    match std::fs::read_to_string(store_path()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn save_store(rules: &[AppRule]) {
    let p = store_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(rules) {
        let _ = std::fs::write(p, s);
    }
}

fn store_set(path: &str, dir: Direction, remote: Option<&str>, on: bool) {
    let mut rules = load_store();
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    let idx = rules.iter().position(|r| {
        r.path.eq_ignore_ascii_case(path) && r.remote_ip.as_deref() == remote
    });
    let entry = match idx {
        Some(i) => &mut rules[i],
        None => {
            rules.push(AppRule {
                path: path.to_string(),
                name,
                block_out: false,
                block_in: false,
                remote_ip: remote.map(|s| s.to_string()),
            });
            rules.last_mut().unwrap()
        }
    };
    match dir {
        Direction::Out => entry.block_out = on,
        Direction::In => entry.block_in = on,
    }
    rules.retain(|r| r.block_out || r.block_in);
    save_store(&rules);
}

fn rule_name(path: &str, dir: Direction, remote: Option<&str>) -> String {
    let base = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    let d = match dir {
        Direction::In => "In",
        Direction::Out => "Out",
    };
    match remote {
        Some(ip) => format!("{TAG} Block {d} - {base} @{ip}"),
        None => format!("{TAG} Block {d} - {base}"),
    }
}

/// Sanity-check a remote address before it goes on the netsh command line.
fn valid_remote(ip: &str) -> bool {
    (ip.parse::<std::net::IpAddr>().is_ok())
        && ip.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == ':' || c == '-')
}

fn block(path: &str, dir: Direction, remote: Option<&str>) -> CoreResult<()> {
    if let Some(ip) = remote {
        if !valid_remote(ip) {
            return Err(CoreError::Other(format!("bad remote address: {ip}")));
        }
    }
    // netsh happily creates duplicate same-name rules — don't stack them.
    if load_store().iter().any(|r| {
        r.path.eq_ignore_ascii_case(path)
            && r.remote_ip.as_deref() == remote
            && match dir {
                Direction::Out => r.block_out,
                Direction::In => r.block_in,
            }
    }) {
        return Ok(());
    }
    let name = rule_name(path, dir, remote);
    let dir_arg = match dir {
        Direction::In => "dir=in",
        Direction::Out => "dir=out",
    };
    let prog = format!("program={path}");
    let name_arg = format!("name={name}");
    let rip = remote.map(|ip| format!("remoteip={ip}"));
    let mut args = vec![
        "advfirewall",
        "firewall",
        "add",
        "rule",
        &name_arg,
        dir_arg,
        "action=block",
        &prog,
        "enable=yes",
        "profile=any",
    ];
    if let Some(r) = &rip {
        args.push(r);
    }
    netsh(&args)?;
    store_set(path, dir, remote, true);
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    let detail = match (dir, remote) {
        (Direction::In, _) => "inbound blocked".to_string(),
        (Direction::Out, Some(ip)) => format!("outbound to {ip} blocked"),
        (Direction::Out, None) => "outbound blocked".to_string(),
    };
    super::events::log("block", &name, 0, path, remote.unwrap_or(""), &detail);
    Ok(())
}

/// Add a block rule for one program in the given direction.
pub fn block_app(path: &str, dir: Direction) -> CoreResult<()> {
    block(path, dir, None)
}

/// Block one program from talking to a single remote address.
pub fn block_endpoint(path: &str, ip: &str) -> CoreResult<()> {
    block(path, Direction::Out, Some(ip))
}

fn unblock(path: &str, dir: Direction, remote: Option<&str>) -> CoreResult<()> {
    let name = rule_name(path, dir, remote);
    netsh(&[
        "advfirewall",
        "firewall",
        "delete",
        "rule",
        &format!("name={name}"),
    ])?;
    store_set(path, dir, remote, false);
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    super::events::log("unblock", &name, 0, path, remote.unwrap_or(""), "rule removed");
    Ok(())
}

/// Remove the block rule(s) we created for one program/direction.
pub fn unblock_app(path: &str, dir: Direction) -> CoreResult<()> {
    unblock(path, dir, None)
}

/// Remove a per-endpoint outbound block.
pub fn unblock_endpoint(path: &str, ip: &str) -> CoreResult<()> {
    unblock(path, Direction::Out, Some(ip))
}

/// Remove every rule FreekTweak ever created (used by "reset firewall").
pub fn clear_all_rules() -> CoreResult<()> {
    for r in load_store() {
        if r.block_out {
            let _ = unblock(&r.path, Direction::Out, r.remote_ip.as_deref());
        }
        if r.block_in {
            let _ = unblock(&r.path, Direction::In, r.remote_ip.as_deref());
        }
    }
    save_store(&[]);
    Ok(())
}

/// List the block rules FreekTweak owns — read instantly from our own store.
pub fn list_rules() -> CoreResult<Vec<AppRule>> {
    Ok(load_store())
}

/// Whether the firewall is enabled on the standard (private) profile.
pub fn firewall_enabled() -> TweakState {
    use winreg::enums::*;
    use winreg::RegKey;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let path = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\StandardProfile";
    match hklm.open_subkey(path) {
        Ok(k) => match k.get_value::<u32, _>("EnableFirewall") {
            Ok(1) => TweakState::On,
            Ok(_) => TweakState::Off,
            Err(_) => TweakState::On, // absent defaults to enabled
        },
        Err(_) => TweakState::Unknown,
    }
}

/// Enable or disable the firewall across all profiles.
pub fn set_firewall(enabled: bool) -> CoreResult<()> {
    let state = if enabled { "on" } else { "off" };
    netsh(&[
        "advfirewall",
        "set",
        "allprofiles",
        "state",
        state,
    ])?;
    super::watch::note_internal_change();
    Ok(())
}
