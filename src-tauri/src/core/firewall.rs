//! Firewall rule management. Rules are applied through the Windows Filtering
//! Platform via the built-in Windows Firewall engine (the supported user-mode
//! path — no kernel driver, no signing requirement). Every rule FreekTweak
//! creates is tagged so we can list and remove exactly our own rules without
//! touching the user's existing ones.

use super::{CoreResult, TweakState};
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
    Ok(c.output()?)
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

fn store_set(path: &str, dir: Direction, on: bool) {
    let mut rules = load_store();
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    let idx = rules.iter().position(|r| r.path.eq_ignore_ascii_case(path));
    let entry = match idx {
        Some(i) => &mut rules[i],
        None => {
            rules.push(AppRule {
                path: path.to_string(),
                name,
                block_out: false,
                block_in: false,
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

fn rule_name(path: &str, dir: Direction) -> String {
    let base = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    let d = match dir {
        Direction::In => "In",
        Direction::Out => "Out",
    };
    format!("{TAG} Block {d} - {base}")
}

/// Add a block rule for one program in the given direction.
pub fn block_app(path: &str, dir: Direction) -> CoreResult<()> {
    let name = rule_name(path, dir);
    let dir_arg = match dir {
        Direction::In => "dir=in",
        Direction::Out => "dir=out",
    };
    let prog = format!("program={path}");
    netsh(&[
        "advfirewall",
        "firewall",
        "add",
        "rule",
        &format!("name={name}"),
        dir_arg,
        "action=block",
        &prog,
        "enable=yes",
        "profile=any",
    ])?;
    store_set(path, dir, true);
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    super::events::log(
        "block",
        &name,
        0,
        path,
        "",
        match dir {
            Direction::In => "inbound blocked",
            Direction::Out => "outbound blocked",
        },
    );
    Ok(())
}

/// Remove the block rule(s) we created for one program/direction.
pub fn unblock_app(path: &str, dir: Direction) -> CoreResult<()> {
    let name = rule_name(path, dir);
    netsh(&[
        "advfirewall",
        "firewall",
        "delete",
        "rule",
        &format!("name={name}"),
    ])?;
    store_set(path, dir, false);
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    super::events::log("unblock", &name, 0, path, "", "rule removed");
    Ok(())
}

/// Remove every rule FreekTweak ever created (used by "reset firewall").
pub fn clear_all_rules() -> CoreResult<()> {
    for r in load_store() {
        let _ = unblock_app(&r.path, Direction::Out);
        let _ = unblock_app(&r.path, Direction::In);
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
    Ok(())
}
