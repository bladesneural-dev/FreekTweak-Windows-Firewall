//! Self-update from GitHub releases — same approach as `bypass::install`:
//! one PowerShell call talks to the GitHub API (the app's only outbound
//! traffic, and only on request / the hourly background check).
//!
//! Flow: `check()` resolves `releases/latest` → tag + assets. `install()`
//! re-checks, downloads the `*-setup.exe` asset to %TEMP%, launches it and
//! lets the caller exit the app so the installer can replace files.

use serde::Serialize;
use std::process::Command;

/// GitHub "owner/repo" the app updates itself from — baked in, not user
/// editable.
pub const UPDATE_REPO: &str = "bladesneural-dev/FreekTweak-Windows-Firewall";

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub ok: bool,
    pub current: String,
    pub latest: String,
    /// True when `latest` is newer than the running version.
    pub newer: bool,
    /// Download URL of the picked installer asset (empty when none fits).
    pub url: String,
    pub asset: String,
    /// Release notes excerpt for the UI (trimmed).
    pub notes: String,
    pub error: String,
}

fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    {
        let _ = c;
    }
}

fn ps(script: &str) -> Result<String, String> {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    no_window(&mut c);
    let out = c.output().map_err(|e| e.to_string())?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(text)
}

fn parse_version(s: &str) -> Vec<u64> {
    s.trim_start_matches(['v', 'V'])
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .take(4)
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let l = parse_version(latest);
    let c = parse_version(current);
    for i in 0..l.len().max(c.len()) {
        let a = *l.get(i).unwrap_or(&0);
        let b = *c.get(i).unwrap_or(&0);
        if a != b {
            return a > b;
        }
    }
    false
}

/// Query `repos/{UPDATE_REPO}/releases/latest`.
pub fn check() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let repo = UPDATE_REPO;
    if !repo.contains('/') || repo == "owner/repo" {
        return Err("update repository is not configured in this build".into());
    }
    let safe = repo.replace(['\'', '"', ';', ' '], "");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $h=@{{'User-Agent'='FreekTweak'}}; \
         $r=Invoke-RestMethod \"https://api.github.com/repos/{safe}/releases/latest\" -Headers $h; \
         $a=$r.assets | Where-Object {{ $_.name -match 'setup\\.exe$' }} | Select-Object -First 1; \
         if ($null -eq $a) {{ $a=$r.assets | Where-Object {{ $_.name -match '\\.exe$' }} | Select-Object -First 1 }}; \
         if ($null -eq $a) {{ $a=$r.assets | Select-Object -First 1 }}; \
         [Console]::OutputEncoding=[Text.Encoding]::UTF8; \
         Write-Output $r.tag_name; \
         Write-Output ($a.browser_download_url); \
         Write-Output ($a.name); \
         Write-Output '--NOTES--'; \
         Write-Output ($r.body)"
    );
    let text = ps(&script)?;
    let (head, notes) = text
        .split_once("--NOTES--")
        .map(|(a, b)| (a, b.trim().to_string()))
        .unwrap_or((&text, String::new()));
    let mut lines = head.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
    let latest = lines
        .next()
        .filter(|l| l.starts_with(['v', 'V']) || l.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
        .ok_or_else(|| format!("unexpected response: {}", head.lines().next().unwrap_or("")))?
        .to_string();
    let url = lines.next().unwrap_or("").to_string();
    let asset = lines.next().unwrap_or("").to_string();
    Ok(UpdateInfo {
        ok: true,
        newer: is_newer(&latest, &current),
        current,
        latest,
        url,
        asset,
        notes: notes.chars().take(4000).collect(),
        error: String::new(),
    })
}

/// Download the installer asset and launch it. The caller exits the app
/// right after, so the setup can overwrite files.
pub fn install() -> Result<String, String> {
    let info = check()?;
    if info.url.is_empty() {
        return Err("no downloadable asset in the latest release".into());
    }
    if !info.newer {
        return Err("already up to date".into());
    }
    let dst = std::env::temp_dir().join(&info.asset);
    let dst_s = dst.to_string_lossy().replace('\'', "''");
    let url_s = info.url.replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $h=@{{'User-Agent'='FreekTweak'}}; \
         Invoke-WebRequest '{url_s}' -OutFile '{dst_s}' -Headers $h; \
         Write-Output 'ok'"
    );
    let out = ps(&script)?;
    if !dst.exists() {
        return Err(format!("download failed: {out}"));
    }
    let mut c = Command::new(&dst);
    no_window(&mut c);
    c.spawn().map_err(|e| e.to_string())?;
    // Let the installer fully launch before the app exits.
    std::thread::sleep(std::time::Duration::from_millis(400));
    Ok(info.latest)
}
