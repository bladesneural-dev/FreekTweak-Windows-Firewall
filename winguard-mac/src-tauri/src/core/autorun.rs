//! Startup items on macOS — LaunchAgents (per-user + shared) and
//! LaunchDaemons. Each entry is a plist; we scan them with `plutil -convert
//! json` (no XML parsing by hand), expose program/args/label/run-at-load,
//! and make disable/delete reversible by parking plists in
//! `~/Library/Application Support/FreekTweak/autorun-trash/`.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct AutorunItem {
    pub id: String, // hash of source+label — stable across rescans
    pub name: String,
    pub source: String, // "agent_user" | "agent_shared" | "daemon"
    pub command: String,
    pub program: String,
    pub run_at_load: bool,
    pub enabled: bool,
    pub plist_path: String,
}

fn dirs() -> [(PathBuf, &'static str); 3] {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    [
        (PathBuf::from(home).join("Library/LaunchAgents"), "agent_user"),
        (PathBuf::from("/Library/LaunchAgents"), "agent_shared"),
        (PathBuf::from("/Library/LaunchDaemons"), "daemon"),
    ]
}

fn trash_dir() -> PathBuf {
    super::settings::data_dir().join("autorun-trash")
}

fn plist_json(path: &Path) -> Option<serde_json::Value> {
    let out = std::process::Command::new("plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

pub fn list() -> Vec<AutorunItem> {
    let mut out = Vec::new();
    for (dir, source) in dirs() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("plist") {
                continue;
            }
            let pj = match plist_json(&p) {
                Some(v) => v,
                None => continue,
            };
            let label = pj
                .get("Label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let program = pj
                .get("Program")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    pj.get("ProgramArguments")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default();
            let args: Vec<String> = pj
                .get("ProgramArguments")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let command = if args.is_empty() {
                program.clone()
            } else {
                args.join(" ")
            };
            if program.is_empty() && command.is_empty() {
                continue;
            }
            let run_at_load = pj
                .get("RunAtLoad")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let name = if label.is_empty() {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("item")
                    .to_string()
            } else {
                label.clone()
            };
            let id = format!("{}:{}", source, if label.is_empty() { name.clone() } else { label });
            out.push(AutorunItem {
                id,
                name,
                source: source.to_string(),
                command,
                program,
                run_at_load,
                enabled: true,
                plist_path: p.to_string_lossy().to_string(),
            });
        }
    }
    // parked (disabled) entries — files sitting in our trash with metadata
    let tp = trash_dir();
    if let Ok(rd) = std::fs::read_dir(&tp) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("plist") {
                continue;
            }
            if let Some(pj) = plist_json(&p) {
                let label = pj
                    .get("Label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                // stem format: <source>__<originalname>
                let (source, _) = stem.split_once("__").unwrap_or(("agent_user", stem));
                let program = pj
                    .get("Program")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| {
                        pj.get("ProgramArguments")
                            .and_then(|v| v.as_array())
                            .and_then(|a| a.first())
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                    })
                    .unwrap_or_default();
                let args: Vec<String> = pj
                    .get("ProgramArguments")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect())
                    .unwrap_or_default();
                out.push(AutorunItem {
                    id: format!("{}:{}", source, if label.is_empty() { stem.to_string() } else { label.clone() }),
                    name: if label.is_empty() { stem.to_string() } else { label },
                    source: source.to_string(),
                    command: if args.is_empty() { program.clone() } else { args.join(" ") },
                    program,
                    run_at_load: pj.get("RunAtLoad").and_then(|v| v.as_bool()).unwrap_or(false),
                    enabled: false,
                    plist_path: p.to_string_lossy().to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn find(id: &str) -> Option<AutorunItem> {
    list().into_iter().find(|i| i.id == id)
}

fn source_dir(source: &str) -> PathBuf {
    match source {
        "daemon" => PathBuf::from("/Library/LaunchDaemons"),
        "agent_shared" => PathBuf::from("/Library/LaunchAgents"),
        _ => PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
            .join("Library/LaunchAgents"),
    }
}

/// Disable = move the plist into our trash dir (load is fully undone on next
/// login / immediately with bootout). User-level agents don't need admin;
/// shared/daemon files go through the elevation prompt.
pub fn set_enabled(id: &str, on: bool) -> Result<(), String> {
    let item = find(id).ok_or_else(|| "item not found".to_string())?;
    let src = PathBuf::from(&item.plist_path);
    if on && !item.enabled {
        // restore from trash back to its source dir
        let file_name = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("item.plist");
        let orig = file_name.split_once("__").map(|(_, n)| n).unwrap_or(file_name);
        let dst = source_dir(&item.source).join(orig);
        return move_plist(&src, &dst, &item.source, true);
    }
    if !on && item.enabled {
        let file_name = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("item.plist");
        let dst = trash_dir().join(format!("{}__{}", item.source, file_name));
        return move_plist(&src, &dst, &item.source, false);
    }
    Ok(())
}

fn move_plist(src: &Path, dst: &Path, source: &str, enabling: bool) -> Result<(), String> {
    let _ = std::fs::create_dir_all(trash_dir());
    let user_level = source == "agent_user";
    if user_level {
        std::fs::rename(src, dst).or_else(|_| {
            std::fs::copy(src, dst).and_then(|_| std::fs::remove_file(src))
        })
        .map_err(|e| e.to_string())?;
    } else {
        let s = src.to_string_lossy().replace('\'', "'\\''");
        let d = dst.to_string_lossy().replace('\'', "'\\''");
        super::admin::run_admin(&format!("mv '{s}' '{d}'"))?;
    }
    // kick launchd so the change applies now, not only after relogin
    if !enabling {
        if let Some(label) = plist_json(dst).and_then(|v| v.get("Label").and_then(|x| x.as_str()).map(|s| s.to_string())) {
            let uid = super::admin::output("id", &["-u"]);
            let _ = super::admin::run_sh(&format!(
                "launchctl bootout gui/{}/{} 2>/dev/null; launchctl bootout system/{} 2>/dev/null; true",
                uid.trim(),
                label,
                label
            ));
        }
    }
    super::watch::note_internal_change();
    Ok(())
}

/// Permanent delete — moves the file to the trash folder with a `.del`
/// suffix so a manual restore is still possible.
pub fn delete(id: &str) -> Result<(), String> {
    let item = find(id).ok_or_else(|| "item not found".to_string())?;
    let src = PathBuf::from(&item.plist_path);
    let file_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("item.plist");
    let dst = trash_dir().join(format!("{}__{}.del", item.source, file_name));
    let _ = std::fs::create_dir_all(trash_dir());
    if item.source == "agent_user" || !item.enabled {
        if src.exists() {
            std::fs::rename(&src, &dst).or_else(|_| {
                std::fs::copy(&src, &dst).and_then(|_| std::fs::remove_file(&src))
            })
            .map_err(|e| e.to_string())?;
        }
    } else {
        let s = src.to_string_lossy().replace('\'', "'\\''");
        let d = dst.to_string_lossy().replace('\'', "'\\''");
        super::admin::run_admin(&format!("mv '{s}' '{d}'"))?;
    }
    super::watch::note_internal_change();
    super::events::log("autorun", &item.name, 0, "", "", "startup item removed");
    Ok(())
}

/// Snapshot string for the watcher — names + enabled state of every item.
pub fn snapshot() -> String {
    list()
        .iter()
        .map(|i| format!("{}|{}", i.id, i.enabled))
        .collect::<Vec<_>>()
        .join("\n")
}
