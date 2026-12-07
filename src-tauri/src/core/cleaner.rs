//! Registry cleaner in the spirit of Wise Registry Cleaner / CCleaner.
//!
//! The scan looks for *dead references* — entries that point at files which
//! no longer exist — plus a few history buckets (MRU lists) that are safe to
//! wipe. Only verifiable broken references are reported; anything ambiguous
//! (bare exe names resolved through PATH, MSI product codes, …) is skipped.
//!
//! Before anything is deleted, every touched registry key is exported to a
//! `.reg` file under `%ProgramData%\FreekTweak\regbackup\<stamp>\` — the same
//! approach CCleaner uses — so a restore is a `reg import` away.

use super::regutil::Hive;
use super::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use winreg::enums::*;
use winreg::RegKey;

// ---------- public API types -------------------------------------------------

/// One problem found by the scan. `id` is a stable content hash — `fix()`
/// re-scans and matches by id, so we never delete based on stale UI data.
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub id: String,
    pub category: String, // startup | apppaths | shareddll | uninstall | muicache | fonts | soundevents | help | history
    /// Display location, e.g. `HKLM\SOFTWARE\...\Run`.
    pub location: String,
    /// Value name or subkey name being flagged.
    pub name: String,
    /// Missing target path — or a record count for the history category.
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FixReport {
    pub fixed: u32,
    pub failed: u32,
    /// Backup folder name under `regbackup\` ("" when nothing was exported).
    pub backup: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Backup {
    pub name: String,
    pub ts: u64,
    pub files: u32,
    pub removed: u32,
    pub keys: Vec<String>,
}

// ---------- internal target model --------------------------------------------

enum TargetKind {
    /// Delete one value inside `path`.
    Value { name: String },
    /// Delete the whole subkey `path` (with values and children).
    Key,
}

struct Target {
    hive: Hive,
    path: String,
    kind: TargetKind,
}

fn open(hive: Hive) -> RegKey {
    match hive {
        Hive::LocalMachine => RegKey::predef(HKEY_LOCAL_MACHINE),
        Hive::CurrentUser => RegKey::predef(HKEY_CURRENT_USER),
    }
}

fn hive_tag(hive: Hive) -> &'static str {
    match hive {
        Hive::LocalMachine => "HKLM",
        Hive::CurrentUser => "HKCU",
    }
}

// ---------- path extraction ----------------------------------------------------

/// Extensions that terminate a file reference inside a command line.
const EXTS: &[&str] = &[
    ".exe", ".dll", ".ocx", ".sys", ".drv", ".cpl", ".scr", ".com", ".msi", ".bat", ".cmd", ".pif",
    ".vbs", ".ps1", ".fon", ".ttf", ".ttc", ".otf", ".ico", ".wav", ".mp3", ".chm", ".hlp", ".mui",
];

fn is_absolute(p: &str) -> bool {
    p.starts_with('\\') || (p.len() >= 2 && p.as_bytes()[1] == b':')
}

/// `%VAR%` expansion without pulling a crate — Windows-style syntax.
fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.find('%') {
            Some(j) => {
                let var = &tail[..j];
                if var.is_empty() {
                    out.push('%');
                } else {
                    match std::env::var(var) {
                        Ok(v) => out.push_str(&v),
                        Err(_) => {
                            out.push('%');
                            out.push_str(var);
                            out.push('%');
                        }
                    }
                }
                rest = &tail[j + 1..];
            }
            None => {
                out.push('%');
                out.push_str(tail);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Extract the target path out of a command-line-ish registry string.
/// Returns `(path, ambiguous)` — `ambiguous` is set when the path boundary
/// was guessed (no quotes, no extension match, contains spaces) and the
/// existence check should try trimmed prefixes before flagging.
fn extract_target(raw: &str) -> Option<(String, bool)> {
    let expanded = expand_env(raw.trim());
    let s = expanded.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let p = rest[..end].trim();
            return if p.is_empty() { None } else { Some((p.to_string(), false)) };
        }
    }
    let lower = s.to_lowercase();
    let mut cut = usize::MAX;
    for e in EXTS {
        if let Some(i) = lower.find(e) {
            cut = cut.min(i + e.len());
        }
    }
    if cut != usize::MAX {
        let p = s[..cut].trim();
        return if p.is_empty() { None } else { Some((p.to_string(), false)) };
    }
    if !s.contains([' ', '\t']) {
        Some((s.to_string(), false))
    } else if is_absolute(s) {
        Some((s.to_string(), true))
    } else {
        None
    }
}

fn missing_extracted(p: String, ambiguous: bool) -> Option<String> {
    if !is_absolute(&p) {
        return None; // bare names go through PATH — can't verify reliably
    }
    if Path::new(&p).exists() {
        return None;
    }
    if ambiguous {
        // Maybe we swallowed trailing arguments — if a word-boundary prefix
        // exists on disk the entry is fine and the tail was arguments.
        let mut q: &str = &p;
        while let Some(i) = q.rfind(' ') {
            q = q[..i].trim_end();
            if q.len() < 3 {
                break;
            }
            if Path::new(q).exists() {
                return None;
            }
        }
    }
    Some(p)
}

/// Missing-file check for command-line-ish strings (Run, UninstallString, …).
fn missing_cmd(raw: &str) -> Option<String> {
    let (p, ambiguous) = extract_target(raw)?;
    missing_extracted(p, ambiguous)
}

/// Missing-file check for values that are plain paths (dirs/files, no args).
fn missing_plain(raw: &str) -> Option<String> {
    let p = expand_env(raw.trim());
    let p = p.trim().trim_end_matches(['"', '\'']);
    if p.is_empty() {
        return None;
    }
    missing_extracted(p.to_string(), false)
}

/// Font files may be bare names resolved against `%SystemRoot%\Fonts`.
fn missing_font(raw: &str) -> Option<String> {
    let p = expand_env(raw.trim());
    let p = p.trim().trim_matches('"');
    if p.is_empty() {
        return None;
    }
    let full = if is_absolute(p) {
        p.to_string()
    } else {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        format!(r"{root}\Fonts\{p}")
    };
    if Path::new(&full).exists() {
        None
    } else {
        Some(full)
    }
}

// ---------- registry helpers ---------------------------------------------------

use winreg::types::FromRegValue;

fn subkey_names(root: &RegKey, path: &str) -> Vec<String> {
    root.open_subkey(path)
        .map(|k| k.enum_keys().filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
}

/// (name, string-data) for SZ/EXPAND_SZ values of a key.
fn string_values(root: &RegKey, path: &str) -> Vec<(String, String)> {
    root.open_subkey(path)
        .map(|k| {
            k.enum_values()
                .filter_map(|r| r.ok())
                .filter_map(|(n, v)| String::from_reg_value(&v).ok().map(|s| (n, s)))
                .collect()
        })
        .unwrap_or_default()
}

/// All value names of a key (any type) — for keys where the *name* is the path.
fn value_names(root: &RegKey, path: &str) -> Vec<String> {
    root.open_subkey(path)
        .map(|k| k.enum_values().filter_map(|r| r.ok()).map(|(n, _)| n).collect())
        .unwrap_or_default()
}

fn get_str(key: &RegKey, name: &str) -> Option<String> {
    key.get_value::<String, _>(name).ok()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn make_id(cat: &str, hive: Hive, path: &str, name: &str) -> String {
    // FNV-1a over the identity tuple — deterministic between scan and fix.
    let s = format!("{}\\{}\\{}", hive_tag(hive), path, name);
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{cat}.{h:016x}")
}

fn push(
    out: &mut Vec<(Target, Finding)>,
    cat: &str,
    hive: Hive,
    path: &str,
    kind: TargetKind,
    label: &str,
    detail: String,
) {
    out.push((
        Target {
            hive,
            path: path.to_string(),
            kind,
        },
        Finding {
            id: make_id(cat, hive, path, label),
            category: cat.to_string(),
            location: format!(r"{}\{}", hive_tag(hive), path),
            name: label.to_string(),
            detail,
        },
    ));
}

// ---------- category scanners --------------------------------------------------

/// Autostart entries pointing at deleted executables.
const RUN_KEYS: &[(Hive, &str)] = &[
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Run"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\RunOnce"),
    (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
    (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce"),
    (Hive::LocalMachine, r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Run"),
    (Hive::LocalMachine, r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\RunOnce"),
];

fn scan_run(out: &mut Vec<(Target, Finding)>) {
    for (hive, path) in RUN_KEYS {
        let root = open(*hive);
        for (name, data) in string_values(&root, path) {
            if name.eq_ignore_ascii_case("FreekTweak") {
                continue; // our own autostart value
            }
            if let Some(miss) = missing_cmd(&data) {
                push(out, "startup", *hive, path, TargetKind::Value { name: name.clone() }, &name, miss);
            }
        }
    }
}

/// `App Paths\<app>.exe` — default value is the exe, `Path` the search dir.
const APP_PATHS: &[(Hive, &str)] = &[
    (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
    (Hive::LocalMachine, r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\App Paths"),
];

fn scan_app_paths(out: &mut Vec<(Target, Finding)>) {
    for (hive, base) in APP_PATHS {
        let root = open(*hive);
        for sub in subkey_names(&root, base) {
            let p = format!(r"{base}\{sub}");
            let Ok(k) = root.open_subkey(&p) else { continue };
            let raw = get_str(&k, "").or_else(|| get_str(&k, "Path"));
            if let Some(raw) = raw {
                if let Some(miss) = missing_cmd(&raw) {
                    push(out, "apppaths", *hive, &p, TargetKind::Key, &sub, miss);
                }
            }
        }
    }
}

/// `SharedDLLs` — value *name* is the dll path, data is a refcount.
const SHARED_DLLS: &[(Hive, &str)] = &[
    (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs"),
    (Hive::LocalMachine, r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\SharedDLLs"),
];

fn scan_shared_dlls(out: &mut Vec<(Target, Finding)>) {
    for (hive, path) in SHARED_DLLS {
        let root = open(*hive);
        for name in value_names(&root, path) {
            if let Some(miss) = missing_plain(&name) {
                push(out, "shareddll", *hive, path, TargetKind::Value { name: name.clone() }, &name, miss);
            }
        }
    }
}

/// Uninstall records whose uninstaller/icon/location is gone.
const UNINSTALL: &[(Hive, &str)] = &[
    (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Hive::LocalMachine, r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

fn scan_uninstall(out: &mut Vec<(Target, Finding)>) {
    for (hive, base) in UNINSTALL {
        let root = open(*hive);
        for sub in subkey_names(&root, base) {
            let p = format!(r"{base}\{sub}");
            let Ok(k) = root.open_subkey(&p) else { continue };
            if let Some(raw) = get_str(&k, "UninstallString") {
                // MSI products (msiexec /X{GUID}) can't be file-checked —
                // skip rather than risk flagging a working uninstaller.
                if raw.to_lowercase().contains("msiexec") {
                    continue;
                }
                if let Some(miss) = missing_cmd(&raw) {
                    push(out, "uninstall", *hive, &p, TargetKind::Key, &sub, miss);
                }
                continue;
            }
            // No usable UninstallString — a dead icon/location means the
            // record was abandoned by a partially removed app.
            let mut dead = None;
            for name in ["DisplayIcon", "InstallLocation"] {
                if let Some(raw) = get_str(&k, name) {
                    if let Some(miss) = missing_plain(&raw) {
                        dead = Some(miss);
                        break;
                    }
                }
            }
            if let Some(miss) = dead {
                push(out, "uninstall", *hive, &p, TargetKind::Key, &sub, miss);
            }
        }
    }
}

/// `MuiCache` value names look like `C:\path\app.exe.FriendlyAppName`.
const MUICACHE: &[(Hive, &str)] = &[(
    Hive::CurrentUser,
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
)];

fn scan_muicache(out: &mut Vec<(Target, Finding)>) {
    for (hive, path) in MUICACHE {
        let root = open(*hive);
        for name in value_names(&root, path) {
            if let Some(miss) = missing_cmd(&name) {
                push(out, "muicache", *hive, path, TargetKind::Value { name: name.clone() }, &name, miss);
            }
        }
    }
}

/// Font registrations pointing at removed font files.
fn scan_fonts(out: &mut Vec<(Target, Finding)>) {
    let path = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
    let root = open(Hive::LocalMachine);
    for (name, data) in string_values(&root, path) {
        if let Some(miss) = missing_font(&data) {
            push(out, "fonts", Hive::LocalMachine, path, TargetKind::Value { name: name.clone() }, &name, miss);
        }
    }
}

/// `.Current` overrides of sound events pointing at removed .wav files.
fn scan_sound_events(out: &mut Vec<(Target, Finding)>) {
    let base = r"AppEvents\Schemes\Apps\.Default";
    let root = open(Hive::CurrentUser);
    for event in subkey_names(&root, base) {
        let cur = format!(r"{base}\{event}\.Current");
        let Ok(k) = root.open_subkey(&cur) else { continue };
        let Some(raw) = get_str(&k, "") else { continue };
        if let Some(miss) = missing_plain(&raw) {
            let label = format!("{event} (.Current)");
            push(out, "soundevents", Hive::CurrentUser, &cur, TargetKind::Key, &label, miss);
        }
    }
}

/// `HKLM\SOFTWARE\Microsoft\Windows\Help` — help dirs/files registered per app.
fn scan_help(out: &mut Vec<(Target, Finding)>) {
    let path = r"SOFTWARE\Microsoft\Windows\Help";
    let root = open(Hive::LocalMachine);
    for (name, data) in string_values(&root, path) {
        if let Some(miss) = missing_plain(&data) {
            push(out, "help", Hive::LocalMachine, path, TargetKind::Value { name: name.clone() }, &name, miss);
        }
    }
}

/// History/MRU buckets — not "errors" but safe to wipe entirely (Windows
/// recreates the keys). Reported once per key with a record count.
const HISTORY_KEYS: &[(Hive, &str)] = &[
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Explorer\TypedPaths"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Explorer\RecentDocs"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Explorer\WordWheelQuery"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\OpenSavePidlMRU"),
    (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\LastVisitedPidlMRU"),
];

fn scan_history(out: &mut Vec<(Target, Finding)>) {
    for (hive, path) in HISTORY_KEYS {
        let root = open(*hive);
        let Ok(k) = root.open_subkey(path) else { continue };
        let nv = k.enum_values().count();
        let nk = k.enum_keys().count();
        let n = nv + nk;
        if n == 0 {
            continue;
        }
        let label = path.rsplit('\\').next().unwrap_or(path);
        push(out, "history", *hive, path, TargetKind::Key, label, n.to_string());
    }
}

/// Full scan — everything, grouped by category in a stable order.
fn scan() -> Vec<(Target, Finding)> {
    let mut out = Vec::new();
    scan_run(&mut out);
    scan_shared_dlls(&mut out);
    scan_app_paths(&mut out);
    scan_uninstall(&mut out);
    scan_muicache(&mut out);
    scan_fonts(&mut out);
    scan_sound_events(&mut out);
    scan_help(&mut out);
    scan_history(&mut out);
    out
}

/// Findings for the UI.
pub fn scan_findings() -> Vec<Finding> {
    scan().into_iter().map(|(_, f)| f).collect()
}

// ---------- backup / restore -----------------------------------------------------

fn backup_root() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join("FreekTweak").join("regbackup")
}

fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    {
        let _ = c;
    }
}

fn reg_export(reg_path: &str, file: &Path) -> bool {
    let mut c = Command::new("reg");
    c.args(["export", reg_path, &file.to_string_lossy(), "/y"]);
    no_window(&mut c);
    c.output().map(|o| o.status.success()).unwrap_or(false)
}

fn reg_import(file: &Path) -> bool {
    let mut c = Command::new("reg");
    c.args(["import", &file.to_string_lossy()]);
    no_window(&mut c);
    c.output().map(|o| o.status.success()).unwrap_or(false)
}

/// `YYYYMMDD-HHMMSS` (UTC) — stable, sortable, filesystem-safe.
fn stamp_name() -> String {
    let secs = now_secs();
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (h, mi, s) = ((rem / 3600) as u32, ((rem % 3600) / 60) as u32, (rem % 60) as u32);
    // civil_from_days (Howard Hinnant)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}{m:02}{d:02}-{h:02}{mi:02}{s:02}")
}

fn apply_target(t: &Target) -> bool {
    let root = open(t.hive);
    match &t.kind {
        TargetKind::Value { name } => root
            .open_subkey_with_flags(&t.path, KEY_SET_VALUE)
            .and_then(|k| k.delete_value(name))
            .is_ok(),
        TargetKind::Key => root.delete_subkey_all(&t.path).is_ok(),
    }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    ts: u64,
    removed: u32,
    keys: Vec<String>,
}

/// Re-scan, pick findings by id, export backups, then delete.
/// Re-scanning guarantees the dead reference is still dead — we never act on
/// a list that might be minutes old.
pub fn fix(ids: &[String]) -> CoreResult<FixReport> {
    let sel: Vec<(Target, Finding)> = scan()
        .into_iter()
        .filter(|(_, f)| ids.iter().any(|i| *i == f.id))
        .collect();
    if sel.is_empty() {
        return Err(CoreError::Other(
            "no matching entries — rescan first".into(),
        ));
    }

    // Export each distinct touched key once, in order.
    let mut keys: Vec<String> = Vec::new();
    for (t, _) in &sel {
        let reg = format!(r"{}\{}", hive_tag(t.hive), t.path);
        if !keys.iter().any(|k| *k == reg) {
            keys.push(reg);
        }
    }

    let stamp = stamp_name();
    let dir = backup_root().join(&stamp);
    std::fs::create_dir_all(&dir)?;
    let mut files = 0u32;
    for (i, reg) in keys.iter().enumerate() {
        if reg_export(reg, &dir.join(format!("{i:03}.reg"))) {
            files += 1;
        }
    }

    let mut fixed = 0u32;
    let mut failed = 0u32;
    for (t, _) in &sel {
        if apply_target(t) {
            fixed += 1;
        } else {
            failed += 1;
        }
    }

    let manifest = Manifest {
        ts: now_secs(),
        removed: fixed,
        keys,
    };
    if let Ok(j) = serde_json::to_string_pretty(&manifest) {
        let _ = std::fs::write(dir.join("manifest.json"), j);
    }
    // An empty backup dir is noise — drop it when every export failed.
    if files == 0 {
        let _ = std::fs::remove_dir_all(&dir);
    }

    super::events::log(
        "cleaner",
        "registry",
        0,
        "",
        "",
        &format!("{fixed} entries removed ({failed} failed), backup {stamp}"),
    );
    Ok(FixReport {
        fixed,
        failed,
        backup: if files > 0 { stamp } else { String::new() },
    })
}

/// Backups, newest first.
pub fn backups() -> Vec<Backup> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(backup_root()) {
        for e in rd.flatten() {
            let dir = e.path();
            if !dir.is_dir() {
                continue;
            }
            let mut files = 0u32;
            let mut ts = 0u64;
            let mut removed = 0u32;
            let mut keys = Vec::new();
            for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if f.path().extension().map(|x| x == "reg").unwrap_or(false) {
                    files += 1;
                }
            }
            if let Ok(m) = std::fs::read_to_string(dir.join("manifest.json")) {
                if let Ok(mf) = serde_json::from_str::<Manifest>(&m) {
                    ts = mf.ts;
                    removed = mf.removed;
                    keys = mf.keys;
                }
            }
            if ts == 0 {
                ts = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
            }
            out.push(Backup {
                name: e.file_name().to_string_lossy().to_string(),
                ts,
                files,
                removed,
                keys,
            });
        }
    }
    out.sort_by(|a, b| b.ts.cmp(&a.ts));
    out
}

/// Re-import every .reg file from one backup folder. Values/keys added after
/// the backup are left alone — import is a merge, matching CCleaner semantics.
pub fn restore(name: &str) -> CoreResult<u32> {
    // Backup names are generated by us (YYYYMMDD-HHMMSS) — reject anything
    // else so this can never wander outside regbackup\.
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(CoreError::Other("invalid backup name".into()));
    }
    let dir = backup_root().join(name);
    if !dir.is_dir() {
        return Err(CoreError::Other("backup not found".into()));
    }
    let mut ok = 0u32;
    for e in std::fs::read_dir(&dir)?.flatten() {
        let p = e.path();
        if p.extension().map(|x| x == "reg").unwrap_or(false) && reg_import(&p) {
            ok += 1;
        }
    }
    if ok == 0 {
        return Err(CoreError::Other("nothing to import".into()));
    }
    super::events::log("cleaner", "registry", 0, "", "", &format!("backup {name} restored"));
    Ok(ok)
}
