//! Autorun manager — list, disable, re-enable and delete startup entries.
//!
//! Sources covered (same scope as Autoruns/CCleaner "Startup"):
//!   * `HKCU\...\Run` and `RunOnce`
//!   * `HKLM\...\Run` and `RunOnce` (native 64-bit + the Wow6432 32-bit view)
//!   * per-user and common `Startup` shell folders
//!
//! Disabling never loses data: registry values are moved into a shadow store
//! (`autorun-disabled.json`) and startup files are renamed `*.disabled` —
//! "Enable" puts everything back exactly. "Delete" removes for real, but a
//! tombstone with the original command is kept in `autorun-trash.json` and the
//! file itself is moved into `autorun-trash\` instead of being erased, so the
//! action is still recoverable by hand.
//!
//! `snapshot()` exposes a flat `source|name -> command` map used by the
//! background watcher to diff autoruns between ticks.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUNONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const DISABLED_NAME: &str = "autorun-disabled.json";
const TRASH_NAME: &str = "autorun-trash.json";

#[derive(Debug, Clone, Serialize)]
pub struct AutorunItem {
    /// Stable id: hash of source + name (survives app restarts).
    pub id: String,
    pub name: String,
    pub command: String,
    /// "hkcu_run" | "hkcu_runonce" | "hklm_run" | "hklm_runonce" |
    /// "hklm_run32" | "hklm_runonce32" | "startup_user" | "startup_common" |
    /// "disabled"
    pub source: String,
    pub enabled: bool,
    /// Executable path resolved out of `command` (icon + version info).
    pub exe: String,
    /// FileDescription from the exe's version resource, when present.
    pub desc: String,
    /// CompanyName / publisher from the version resource.
    pub publisher: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ShadowReg {
    hive: String, // "HKCU" | "HKLM"
    key: String,
    name: String,
    command: String,
    wow64: bool,
    source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ShadowFile {
    path: PathBuf,
    disabled_path: PathBuf,
    source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Shadow {
    regs: Vec<ShadowReg>,
    files: Vec<ShadowFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tombstone {
    name: String,
    command: String,
    source: String,
    ts: u64,
}

fn data_dir() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join("FreekTweak")
}

fn shadow_path() -> PathBuf {
    data_dir().join(DISABLED_NAME)
}

fn trash_path() -> PathBuf {
    data_dir().join(TRASH_NAME)
}

fn trash_dir() -> PathBuf {
    data_dir().join("autorun-trash")
}

fn load_shadow() -> Shadow {
    std::fs::read_to_string(shadow_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_shadow(s: &Shadow) {
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(shadow_path(), j);
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fill exe/description/publisher fields from a raw command string.
fn enrich(mut item: AutorunItem) -> AutorunItem {
    if let Some(exe) = super::fileinfo::exe_from_command(&item.command) {
        if let Some((d, c)) = super::fileinfo::describe(&exe) {
            item.desc = d;
            item.publisher = c;
        }
        item.exe = exe;
    }
    item
}

fn id_of(source: &str, name: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{}|{}", source, name.to_lowercase()).hash(&mut h);
    format!("{:x}", h.finish())
}

fn startup_dirs() -> Vec<(PathBuf, &'static str)> {
    let mut v = Vec::new();
    if let Ok(roaming) = std::env::var("APPDATA") {
        v.push((
            PathBuf::from(roaming).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
            "startup_user",
        ));
    }
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    v.push((
        PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs\StartUp"),
        "startup_common",
    ));
    v
}

#[cfg(windows)]
mod reg {
    use super::*;
    use winreg::enums::*;
    use winreg::RegKey;

    /// (hive, subkey, wow64-flag, source tag) — all registry autorun points.
    fn spots() -> Vec<(winreg::HKEY, &'static str, bool, &'static str)> {
        let mut v = vec![
            (HKEY_CURRENT_USER, RUN, false, "hkcu_run"),
            (HKEY_CURRENT_USER, RUNONCE, false, "hkcu_runonce"),
            (HKEY_LOCAL_MACHINE, RUN, false, "hklm_run"),
            (HKEY_LOCAL_MACHINE, RUNONCE, false, "hklm_runonce"),
        ];
        // 32-bit views only exist on 64-bit Windows.
        if std::env::consts::ARCH == "x86_64" {
            v.push((HKEY_LOCAL_MACHINE, RUN, true, "hklm_run32"));
            v.push((HKEY_LOCAL_MACHINE, RUNONCE, true, "hklm_runonce32"));
        }
        v
    }

    fn open(hive: winreg::HKEY, key: &str, wow64: bool) -> Option<RegKey> {
        let flags = if wow64 {
            KEY_READ | KEY_WOW64_32KEY
        } else {
            KEY_READ
        };
        RegKey::predef(hive).open_subkey_with_flags(key, flags).ok()
    }

    fn open_write(hive: winreg::HKEY, key: &str, wow64: bool) -> Option<RegKey> {
        let flags = if wow64 {
            KEY_SET_VALUE | KEY_WOW64_32KEY
        } else {
            KEY_SET_VALUE
        };
        RegKey::predef(hive).open_subkey_with_flags(key, flags).ok()
    }

    pub fn entries() -> Vec<AutorunItem> {
        let mut out = Vec::new();
        for (hive, key, wow64, source) in spots() {
            let Some(k) = open(hive, key, wow64) else { continue };
            for (name, val) in k.enum_values().flatten() {
                let command = match val {
                    winreg::RegValue { vtype: REG_SZ, bytes } => reg_string(&bytes),
                    winreg::RegValue { vtype: REG_EXPAND_SZ, bytes } => reg_string(&bytes),
                    v => format!("{v:?}"),
                };
                out.push(AutorunItem {
                    id: id_of(source, &name),
                    name,
                    command,
                    source: source.to_string(),
                    enabled: true,
                    exe: String::new(),
                    desc: String::new(),
                    publisher: String::new(),
                });
            }
        }
        out
    }

    /// UTF-16-LE bytes → String (reg values are wide).
    fn reg_string(bytes: &[u8]) -> String {
        let wide: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&wide)
            .trim_end_matches('\0')
            .to_string()
    }

    pub fn read_value(hive_s: &str, key: &str, wow64: bool, name: &str) -> Option<String> {
        let hive = hive(hive_s)?;
        open(hive, key, wow64)?
            .get_raw_value(name)
            .ok()
            .map(|v| match v {
                winreg::RegValue { vtype: REG_SZ | REG_EXPAND_SZ, bytes } => reg_string(&bytes),
                v => format!("{v:?}"),
            })
    }

    fn hive(s: &str) -> Option<winreg::HKEY> {
        match s {
            "HKCU" => Some(HKEY_CURRENT_USER),
            "HKLM" => Some(HKEY_LOCAL_MACHINE),
            _ => None,
        }
    }

    pub fn delete_value(e: &ShadowReg) -> std::io::Result<()> {
        let hive = hive(&e.hive).ok_or_else(|| std::io::Error::other("bad hive"))?;
        let k = open_write(hive, &e.key, e.wow64)
            .ok_or_else(|| std::io::Error::other("key not writable"))?;
        k.delete_value(&e.name)
    }

    pub fn write_value(e: &ShadowReg) -> std::io::Result<()> {
        let hive = hive(&e.hive).ok_or_else(|| std::io::Error::other("bad hive"))?;
        if let Some(k) = open_write(hive, &e.key, e.wow64) {
            return k.set_value(&e.name, &e.command);
        }
        // Key itself was removed while the entry was disabled — recreate it.
        let (k, _) = RegKey::predef(hive).create_subkey(&e.key)?;
        k.set_value(&e.name, &e.command)
    }

    /// (hive, key, wow64, source-tag) that produced an item id, if it is a
    /// registry-backed source.
    pub fn locate(source: &str, name: &str) -> Option<(String, String, bool, String)> {
        for (hive, key, wow64, tag) in spots() {
            if tag != source {
                continue;
            }
            if let Some(k) = open(hive, key, wow64) {
                if k.get_raw_value(name).is_ok() {
                    let h = if hive == HKEY_LOCAL_MACHINE { "HKLM" } else { "HKCU" };
                    return Some((h.into(), key.into(), wow64, tag.into()));
                }
            }
        }
        None
    }
}

fn file_entries() -> Vec<AutorunItem> {
    let mut out = Vec::new();
    for (dir, source) in startup_dirs() {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                let name = match p.file_name().and_then(|s| s.to_str()) {
                    Some(n) => n.to_string(),
                    None => continue,
                };
                if name.ends_with(".disabled") || name.starts_with("desktop.ini") {
                    continue;
                }
                out.push(AutorunItem {
                    id: id_of(source, &name),
                    name: name.clone(),
                    command: p.to_string_lossy().to_string(),
                    source: source.to_string(),
                    enabled: true,
                    exe: String::new(),
                    desc: String::new(),
                    publisher: String::new(),
                });
            }
        }
    }
    out
}

/// All autorun entries: enabled ones from the system plus our shadowed
/// (disabled) records, so the UI can show and restore them.
pub fn list() -> Vec<AutorunItem> {
    #[cfg(windows)]
    let mut out = reg::entries();
    #[cfg(not(windows))]
    let mut out: Vec<AutorunItem> = Vec::new();
    out.extend(file_entries());

    let sh = load_shadow();
    for r in &sh.regs {
        out.push(AutorunItem {
            id: id_of("disabled", &format!("{}\\{}|{}", r.hive, r.key, r.name)),
            name: r.name.clone(),
            command: r.command.clone(),
            source: "disabled".into(),
            enabled: false,
            exe: String::new(),
            desc: String::new(),
            publisher: String::new(),
        });
    }
    for f in &sh.files {
        let name = f
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        out.push(AutorunItem {
            id: id_of("disabled", &format!("file|{}", f.path.display())),
            name,
            command: f.path.to_string_lossy().to_string(),
            source: "disabled".into(),
            enabled: false,
            exe: String::new(),
            desc: String::new(),
            publisher: String::new(),
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.into_iter().map(enrich).collect()
}

/// Enable / disable an entry by id.
pub fn set_enabled(id: &str, on: bool) -> super::CoreResult<()> {
    let item = list()
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| super::CoreError::Other("entry not found".into()))?;
    let mut sh = load_shadow();

    if on {
        // Re-enable: find the matching shadow record and restore it.
        // Registry shadows.
        if let Some(pos) = sh
            .regs
            .iter()
            .position(|r| id_of("disabled", &format!("{}\\{}|{}", r.hive, r.key, r.name)) == id)
        {
            let rec = sh.regs.remove(pos);
            #[cfg(windows)]
            reg::write_value(&rec)?;
            save_shadow(&sh);
            super::watch::note_internal_change();
            super::events::log("autorun", &rec.name, 0, "", "", "enabled");
            return Ok(());
        }
        if let Some(pos) = sh
            .files
            .iter()
            .position(|f| id_of("disabled", &format!("file|{}", f.path.display())) == id)
        {
            let rec = sh.files.remove(pos);
            std::fs::rename(&rec.disabled_path, &rec.path)?;
            save_shadow(&sh);
            super::watch::note_internal_change();
            super::events::log("autorun", &item.name, 0, "", "", "enabled");
            return Ok(());
        }
        return Err(super::CoreError::Other("entry already enabled".into()));
    }

    // Disable: move registry value into the shadow store / rename the file.
    #[cfg(windows)]
    if let Some((hive, key, wow64, src)) = reg::locate(&item.source, &item.name) {
        let command = reg::read_value(&hive, &key, wow64, &item.name)
            .unwrap_or_else(|| item.command.clone());
        let rec = ShadowReg {
            hive,
            key,
            name: item.name.clone(),
            command,
            wow64,
            source: src,
        };
        reg::delete_value(&rec)?;
        sh.regs.push(rec);
        save_shadow(&sh);
        super::watch::note_internal_change();
        super::events::log("autorun", &item.name, 0, "", "", "disabled");
        return Ok(());
    }

    if item.source.starts_with("startup_") {
        let path = PathBuf::from(&item.command);
        let disabled = path.with_file_name(format!(
            "{}.disabled",
            path.file_name().and_then(|s| s.to_str()).unwrap_or("x")
        ));
        std::fs::rename(&path, &disabled)?;
        sh.files.push(ShadowFile {
            path: path.clone(),
            disabled_path: disabled,
            source: item.source.clone(),
        });
        save_shadow(&sh);
        super::watch::note_internal_change();
        super::events::log("autorun", &item.name, 0, "", "", "disabled");
        return Ok(());
    }
    Err(super::CoreError::Other("unsupported source".into()))
}

/// Permanently remove an entry. Registry values are deleted; startup files go
/// to `autorun-trash\` (recoverable by hand). A tombstone records what ran.
pub fn delete(id: &str) -> super::CoreResult<()> {
    let item = list()
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| super::CoreError::Other("entry not found".into()))?;

    let mut sh = load_shadow();

    #[cfg(windows)]
    {
        // enabled registry entry → delete the value
        if let Some((hive, key, wow64, _)) = reg::locate(&item.source, &item.name) {
            let rec = ShadowReg {
                hive,
                key,
                name: item.name.clone(),
                command: item.command.clone(),
                wow64,
                source: item.source.clone(),
            };
            reg::delete_value(&rec)?;
            tombstone(&item);
            super::watch::note_internal_change();
            super::events::log("autorun", &item.name, 0, "", "", "deleted");
            return Ok(());
        }
        // disabled registry shadow → drop the record entirely
        if let Some(pos) = sh
            .regs
            .iter()
            .position(|r| id_of("disabled", &format!("{}\\{}|{}", r.hive, r.key, r.name)) == id)
        {
            let rec = sh.regs.remove(pos);
            save_shadow(&sh);
            tombstone_named(&rec.name, &rec.command, &rec.source);
            super::watch::note_internal_change();
            super::events::log("autorun", &rec.name, 0, "", "", "deleted");
            return Ok(());
        }
    }

    if item.source.starts_with("startup_") {
        // Move the file into the trash dir rather than unlinking it.
        let path = PathBuf::from(&item.command);
        let _ = std::fs::create_dir_all(trash_dir());
        let dest = trash_dir().join(
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("startup-item"),
        );
        std::fs::rename(&path, &dest).or_else(|_| {
            std::fs::copy(&path, &dest).and_then(|_| std::fs::remove_file(&path))
        })?;
        tombstone(&item);
        super::watch::note_internal_change();
        super::events::log("autorun", &item.name, 0, "", "", "deleted");
        return Ok(());
    }
    if item.source == "disabled" {
        // disabled file shadow → delete the parked file + record
        if let Some(pos) = sh
            .files
            .iter()
            .position(|f| id_of("disabled", &format!("file|{}", f.path.display())) == id)
        {
            let rec = sh.files.remove(pos);
            let _ = std::fs::remove_file(&rec.disabled_path);
            save_shadow(&sh);
            tombstone(&item);
            super::watch::note_internal_change();
            super::events::log("autorun", &item.name, 0, "", "", "deleted");
            return Ok(());
        }
    }
    Err(super::CoreError::Other("unsupported source".into()))
}

fn tombstone(item: &AutorunItem) {
    tombstone_named(&item.name, &item.command, &item.source);
}

fn tombstone_named(name: &str, command: &str, source: &str) {
    let p = trash_path();
    let mut list: Vec<Tombstone> = std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.push(Tombstone {
        name: name.into(),
        command: command.into(),
        source: source.into(),
        ts: now_secs(),
    });
    if let Ok(j) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(p, j);
    }
}

/// Flat `source|name -> command` map for change detection — only *active*
/// entries count (disabled ones are already neutralized).
pub fn snapshot() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for i in list() {
        if i.enabled {
            m.insert(format!("{}|{}", i.source, i.name), i.command);
        }
    }
    m
}
