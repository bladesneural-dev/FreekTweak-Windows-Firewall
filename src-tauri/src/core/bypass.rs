//! DPI-bypass engines: **zapret** (`winws.exe`, WinDivert-based) and
//! **ByeDPI** (`ciadpi.exe`, driver-free local proxy). This module only
//! manages them — the binaries themselves live under `<exe>\tools\` either
//! because the user put them there or because they were fetched once from
//! the projects' GitHub release pages (the only network access the app does,
//! and only on explicit user request).
//!
//! zapret: we enumerate the `*.bat` strategy scripts shipped in the
//! zapret-discord-youtube release and run the one the user picks — the
//! strategies change between releases, so shipping the stock scripts is more
//! reliable than hard-coding `winws` arguments.
//!
//! ByeDPI: we spawn `ciadpi.exe` with editable args (default = the widely
//! used RU preset). It listens as a SOCKS/HTTP proxy on 127.0.0.1:1080 and
//! needs no driver; optionally we flip the system proxy keys so apps pick it
//! up automatically.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

const STATE_NAME: &str = "bypass.json";
const ZAPRET_REPO: &str = "Flowseal/zapret-discord-youtube";
const BYEDPI_REPO: &str = "hufrea/byedpi";

/// zapret binary renamed across releases (1.x = winws.exe / winws1.exe,
/// 2.x = winws2.exe). Treat any of them as "zapret".
const WINWS_IMAGES: [&str; 3] = ["winws.exe", "winws1.exe", "winws2.exe"];
/// ByeDPI executable names seen in releases.
const BYEDPI_IMAGES: [&str; 2] = ["ciadpi.exe", "byedpi.exe"];

#[derive(Debug, Clone, Serialize)]
pub struct BypassStatus {
    pub tools_dir: String,
    pub zapret: bool,
    pub byedpi: bool,
    /// zapret strategy scripts found under tools\ (file names only).
    pub strategies: Vec<String>,
    /// "none" | "zapret" | "byedpi"
    pub engine: String,
    /// bat name or args of what is currently running.
    pub detail: String,
    pub proxy: bool,
    /// True when WinDivert.dll is reachable (needed by zapret only).
    pub windivert: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct State {
    engine: String,
    pid: u32,
    detail: String,
    proxy: bool,
}

fn state_path() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join("FreekTweak").join(STATE_NAME)
}

fn load_state() -> State {
    std::fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(s: &State) {
    let p = state_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(p, j);
    }
}

pub fn tools_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            return d.join("tools");
        }
    }
    PathBuf::from("tools")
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

/// Depth-limited recursive search for a file name inside `dir`.
fn find_named(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    if depth == 0 || !dir.is_dir() {
        return None;
    }
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_file() && p.file_name().map(|f| f.eq_ignore_ascii_case(name)).unwrap_or(false) {
            return Some(p);
        }
    }
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_named(&p, name, depth - 1) {
                return Some(f);
            }
        }
    }
    None
}

fn find_tool(name: &str) -> Option<PathBuf> {
    // exe dir first, then tools\
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            let direct = d.join(name);
            if direct.exists() {
                return Some(direct);
            }
        }
    }
    find_named(&tools_dir(), name, 4)
}

/// First existing file among `names` in exe dir / tools tree.
fn find_any(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|n| find_tool(n))
}

fn image_running_any(names: &[&str]) -> bool {
    names.iter().any(|n| image_running(n))
}

fn image_running(image: &str) -> bool {
    let mut c = Command::new("tasklist");
    c.args(["/FI", &format!("IMAGENAME eq {image}"), "/NH"]);
    no_window(&mut c);
    c.output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&image.to_lowercase()))
        .unwrap_or(false)
}

fn kill_pid_tree(pid: u32) {
    if pid == 0 {
        return;
    }
    let mut c = Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T", "/F"]);
    no_window(&mut c);
    let _ = c.output();
}

fn kill_image(image: &str) {
    let mut c = Command::new("taskkill");
    c.args(["/IM", image, "/F"]);
    no_window(&mut c);
    let _ = c.output();
}

/// zapret strategy scripts (*.bat) live next to service.bat in the release
/// root — the folder that contains `bin\winws*.exe`. service.bat itself is a
/// menu/util script, never a strategy (it is excluded by the project too).
fn zapret_root() -> Option<PathBuf> {
    let exe = find_any(&WINWS_IMAGES)?;
    let dir = exe.parent()?;
    // bin\winws2.exe -> release root; flat layouts use the dir itself.
    if dir.file_name().map(|n| n.eq_ignore_ascii_case("bin")).unwrap_or(false) {
        dir.parent().map(|p| p.to_path_buf())
    } else {
        Some(dir.to_path_buf())
    }
}

fn is_strategy_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".bat")
        && !name.to_ascii_lowercase().starts_with("service")
}

/// Strategy scripts: *.bat in the zapret root (excluding service*.bat),
/// falling back to a recursive tools\ scan minus service scripts.
fn strategies() -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |p: &Path| {
        if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
            if is_strategy_name(n) {
                out.push(n.to_string());
            }
        }
    };
    if let Some(root) = zapret_root() {
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                if e.path().is_file() {
                    push(&e.path());
                }
            }
        }
    } else {
        fn walk(dir: &Path, depth: u32, out: &mut Vec<String>) {
            if depth == 0 || !dir.is_dir() {
                return;
            }
            if let Ok(rd) = std::fs::read_dir(dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        walk(&p, depth - 1, out);
                    } else if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                        if is_strategy_name(n) {
                            out.push(n.to_string());
                        }
                    }
                }
            }
        }
        walk(&tools_dir(), 4, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn bat_path(name: &str) -> Option<PathBuf> {
    // name only — no separators or traversal, must be a .bat
    if name.is_empty()
        || name.contains(['\\', '/'])
        || name.contains("..")
        || !name.to_ascii_lowercase().ends_with(".bat")
    {
        return None;
    }
    // Prefer the zapret root; fall back to anywhere under tools\.
    if let Some(root) = zapret_root() {
        let direct = root.join(name);
        if direct.is_file() {
            return Some(direct);
        }
    }
    find_named(&tools_dir(), name, 4)
}

pub fn status() -> BypassStatus {
    let st = load_state();
    let (zapret_run, byedpi_run) = (
        image_running_any(&WINWS_IMAGES),
        image_running_any(&BYEDPI_IMAGES),
    );
    let engine = if zapret_run {
        "zapret"
    } else if byedpi_run {
        "byedpi"
    } else {
        "none"
    };
    BypassStatus {
        tools_dir: tools_dir().to_string_lossy().to_string(),
        zapret: find_any(&WINWS_IMAGES).is_some(),
        byedpi: find_any(&BYEDPI_IMAGES).is_some(),
        strategies: strategies(),
        engine: engine.to_string(),
        detail: if engine == "none" { String::new() } else { st.detail },
        proxy: proxy_enabled(),
        windivert: find_tool("WinDivert.dll").is_some()
            || find_tool("WinDivert64.sys").is_some(),
    }
}

// ---------- install (downloads release zips from GitHub) --------------------

pub fn install() -> Result<String, String> {
    let dir = tools_dir();
    let _ = std::fs::create_dir_all(&dir);
    let dir_s = dir.to_string_lossy().replace('\'', "''");

    // Resolve latest release assets via the GitHub API, download and unpack.
    // Older zapret-* dirs are removed first so versions never mix.
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $tools='{}'; \
         New-Item -ItemType Directory -Force -Path $tools | Out-Null; \
         $h=@{{'User-Agent'='FreekTweak'}}; \
         function Get-Zip($repo,$pat,$pat2) {{ \
           $r=Invoke-RestMethod \"https://api.github.com/repos/$repo/releases/latest\" -Headers $h; \
           $z=$r.assets | Where-Object {{ $_.name -match '\\.zip$' }}; \
           $pick=$z | Where-Object {{ $_.name -match $pat }} | Select-Object -First 1; \
           if ($null -eq $pick -and $pat2) {{ $pick=$z | Where-Object {{ $_.name -match $pat2 }} | Select-Object -First 1 }}; \
           if ($null -eq $pick) {{ $pick=$z | Select-Object -First 1 }}; \
           $pick }}; \
         $log=@(); \
         try {{ \
           $a=Get-Zip '{}' 'zapret' $null; \
           if ($null -eq $a) {{ throw 'zapret asset not found' }}; \
           Get-ChildItem $tools -Directory -Filter 'zapret*' | Remove-Item -Recurse -Force; \
           Invoke-WebRequest $a.browser_download_url -OutFile \"$tools\\zapret.zip\" -Headers $h; \
           Expand-Archive \"$tools\\zapret.zip\" -DestinationPath $tools -Force; \
           Remove-Item \"$tools\\zapret.zip\" -Force; \
           $log+='zapret: ' + $a.name; \
         }} catch {{ $log+='zapret FAILED: ' + $_.Exception.Message }}; \
         try {{ \
           $a=Get-Zip '{}' 'x86_64|amd64|win64|windows' 'win'; \
           if ($null -eq $a) {{ throw 'byedpi asset not found' }}; \
           Remove-Item \"$tools\\byedpi\" -Recurse -Force -ErrorAction SilentlyContinue; \
           Invoke-WebRequest $a.browser_download_url -OutFile \"$tools\\byedpi.zip\" -Headers $h; \
           Expand-Archive \"$tools\\byedpi.zip\" -DestinationPath \"$tools\\byedpi\" -Force; \
           Remove-Item \"$tools\\byedpi.zip\" -Force; \
           $log+='byedpi: ' + $a.name; \
         }} catch {{ $log+='byedpi FAILED: ' + $_.Exception.Message }}; \
         $log -join \"`n\"",
        dir_s, ZAPRET_REPO, BYEDPI_REPO
    );

    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script]);
    no_window(&mut c);
    let out = c.output().map_err(|e| e.to_string())?;
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if find_any(&WINWS_IMAGES).is_some() || find_any(&BYEDPI_IMAGES).is_some() {
        Ok(log)
    } else {
        Err(format!("tools not found after download\n{log}"))
    }
}

/// Open the tools folder in Explorer (created if missing).
pub fn open_dir() {
    let dir = tools_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut c = Command::new("explorer");
    c.arg(&dir);
    no_window(&mut c);
    let _ = c.spawn();
}

// ---------- start / stop ----------------------------------------------------

pub fn start_zapret(bat: &str) -> Result<(), String> {
    let p = bat_path(bat).ok_or_else(|| format!("strategy not found: {bat}"))?;
    if find_any(&WINWS_IMAGES).is_none() {
        return Err("winws*.exe not found — install tools first".into());
    }
    stop_internal();
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    // cmd parses its `/c` tail from the *raw* command line, where the
    // C-runtime quoting (\") stays literal — a quoted bat path never survives
    // that path (verified: `"general (ALT).bat"` is split into garbage).
    // Instead we feed `call "<bat>"` to a hidden cmd via stdin, where cmd
    // does its own parsing. The script cd's to %~dp0 and launches winws
    // through `start /min` itself.
    let mut c = Command::new("cmd");
    c.args(["/q", "/d"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    no_window(&mut c);
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if let Some(mut si) = child.stdin.take() {
        use std::io::Write;
        let _ = writeln!(si, "call \"{}\"", p.display());
        let _ = writeln!(si, "exit");
        // si dropped here → EOF → cmd exits after `call` returns.
    }
    save_state(&State {
        engine: "zapret".into(),
        pid: child.id(),
        detail: bat.to_string(),
        proxy: false,
    });
    // The bat launches winws detached via `start`; give it a moment and
    // confirm the image actually appeared — otherwise report the failure.
    for _ in 0..32 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if image_running_any(&WINWS_IMAGES) {
            super::events::log("engine", "winws", child.id(), "", "", &format!("zapret started: {bat}"));
            return Ok(());
        }
    }
    let _ = child.kill(); // a hung helper script would keep cmd alive
    Err("winws did not start — the strategy may have failed (try another .bat, or check for a Cyrillic path)".into())
}

pub fn start_byedpi(args: &str) -> Result<(), String> {
    let exe = find_any(&BYEDPI_IMAGES)
        .ok_or_else(|| "ciadpi.exe not found — install tools first".to_string())?;
    stop_internal();
    let dir = exe.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let mut c = Command::new(&exe);
    c.args(args.split_whitespace()).current_dir(&dir);
    no_window(&mut c);
    let child = c.spawn().map_err(|e| e.to_string())?;
    save_state(&State {
        engine: "byedpi".into(),
        pid: child.id(),
        detail: args.to_string(),
        proxy: load_state().proxy,
    });
    super::events::log("engine", "ciadpi", child.id(), "", "", "ByeDPI started");
    Ok(())
}

fn stop_internal() {
    let st = load_state();
    kill_pid_tree(st.pid);
    for img in WINWS_IMAGES.iter().chain(BYEDPI_IMAGES.iter()) {
        kill_image(img);
    }
}

pub fn stop() {
    let prev = load_state().engine;
    stop_internal();
    let mut st = load_state();
    st.engine = "none".into();
    st.pid = 0;
    st.detail.clear();
    save_state(&st);
    if !prev.is_empty() && prev != "none" {
        super::events::log("engine", &prev, 0, "", "", "stopped");
    }
}

// ---------- system proxy (for ByeDPI) --------------------------------------

fn proxy_enabled() -> bool {
    use winreg::enums::*;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("ProxyEnable").ok())
        .map(|v| v == 1)
        .unwrap_or(false)
}

pub fn set_proxy(on: bool, addr: &str) -> Result<(), String> {
    use winreg::enums::*;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (k, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .map_err(|e| e.to_string())?;
    if on {
        k.set_value("ProxyEnable", &1u32).map_err(|e| e.to_string())?;
        k.set_value("ProxyServer", &addr.to_string())
            .map_err(|e| e.to_string())?;
        k.set_value("ProxyOverride", &"<local>".to_string())
            .map_err(|e| e.to_string())?;
    } else {
        k.set_value("ProxyEnable", &0u32).map_err(|e| e.to_string())?;
    }
    let mut st = load_state();
    st.proxy = on;
    save_state(&st);
    notify_proxy_change();
    Ok(())
}

/// Tell running apps the proxy settings changed (no re-login needed).
#[cfg(windows)]
fn notify_proxy_change() {
    use windows_sys::Win32::Networking::WinInet::*;
    unsafe {
        InternetSetOptionW(
            std::ptr::null(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            std::ptr::null(),
            0,
        );
        InternetSetOptionW(std::ptr::null(), INTERNET_OPTION_REFRESH, std::ptr::null(), 0);
    }
}
#[cfg(not(windows))]
fn notify_proxy_change() {}
