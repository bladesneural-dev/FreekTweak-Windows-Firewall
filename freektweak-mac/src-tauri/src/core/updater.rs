//! Self-update from GitHub releases — same logic as the Windows build but
//! through `curl` (present on every macOS) instead of PowerShell, and
//! installing means downloading the `.dmg`/`.zip`/`.tar.gz` asset and opening
//! it for the user (macOS apps can't overwrite themselves while running;
//! opening the DMG is the standard update flow).

use serde::Serialize;

/// GitHub repository in `owner/repo` form — the ONLY place it is defined.
pub const UPDATE_REPO: &str = "bladesneural-dev/FreekTweak";

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current: String,
    pub tag: String,
    pub newer: bool,
    pub notes: String,
    pub url: String,
    pub asset: String,
}

fn curl(url: &str, extra: &[&str]) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "15", "-H", "User-Agent: FreekTweak"])
        .args(extra)
        .arg(url)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl {}", out.status));
    }
    Ok(out.stdout)
}

fn is_newer(tag: &str, cur: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split('.')
            .filter_map(|p| p.trim_start_matches(|c: char| !c.is_ascii_digit()).split('-').next()?.parse().ok())
            .collect()
    };
    let t = parse(tag);
    let c = parse(cur);
    if t.is_empty() || c.is_empty() {
        return false;
    }
    for i in 0..t.len().max(c.len()) {
        let tv = t.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if tv != cv {
            return tv > cv;
        }
    }
    false
}

pub fn check() -> Result<UpdateInfo, String> {
    if UPDATE_REPO == "owner/repo" {
        return Err("update repository is not configured".into());
    }
    let current = env!("CARGO_PKG_VERSION").to_string();
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        UPDATE_REPO
    );
    let body = curl(&url, &[])?;
    let v: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("json: {e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if tag.is_empty() {
        return Err("no release tag".into());
    }
    let notes = v
        .get("body")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let html = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    // prefer dmg → zip → tar.gz → anything downloadable
    let assets = v
        .get("assets")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let pick = |ext: &str| -> Option<String> {
        assets.iter().find_map(|a| {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            if name.ends_with(ext) {
                a.get("browser_download_url")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
    };
    // macOS assets only — never grab a Windows installer by accident.
    let mac_pick = |exts: &[&str]| -> Option<String> {
        assets.iter().find_map(|a| {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            let low = name.to_lowercase();
            let mac_named = low.contains("mac") || low.contains("darwin") || low.ends_with(".dmg") || low.ends_with(".pkg");
            if mac_named && exts.iter().any(|e| low.ends_with(e)) {
                a.get("browser_download_url").and_then(|x| x.as_str()).map(|s| s.to_string())
            } else { None }
        })
    };
    let asset = mac_pick(&[".dmg"])
        .or_else(|| mac_pick(&[".pkg"]))
        .or_else(|| mac_pick(&[".zip", ".tar.gz"]))
        .unwrap_or_default();
    Ok(UpdateInfo {
        newer: is_newer(&tag, &current),
        current,
        tag,
        notes,
        url: html,
        asset,
    })
}

/// Download the release asset into /tmp and open it — the user finishes the
/// drag-install themselves (standard macOS flow), then we exit.
pub fn install() -> Result<String, String> {
    let info = check()?;
    if info.asset.is_empty() {
        return Err("release has no downloadable asset".into());
    }
    let name = info
        .asset
        .rsplit('/')
        .next()
        .unwrap_or("freektweak-update")
        .to_string();
    let dst = format!("/tmp/{name}");
    let data = curl(&info.asset, &[])?;
    std::fs::write(&dst, &data).map_err(|e| e.to_string())?;
    super::admin::run_sh(&format!("open '{}'", dst.replace('\'', "'\\''")))?;
    Ok(dst)
}
