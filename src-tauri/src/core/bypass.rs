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

/// Lift the real `winws` invocation out of a strategy .bat so we can spawn it
/// ourselves. The stock scripts launch winws through `start "title" /min`,
/// which always creates a minimized conhost window parked in the taskbar —
/// the window cannot be hidden or sent to tray. Spawning winws directly with
/// CREATE_NO_WINDOW+DETACHED gets rid of that window entirely *and* gives us
/// the true PID for reliable stopping.
///
/// Returns the expanded argument tail of every launch line, or None when the
/// script is too clever to parse (caller then falls back to running the bat).
#[cfg(windows)]
fn winws_args_from_bat(bat: &Path) -> Option<Vec<String>> {
    use std::collections::HashMap;
    let raw = std::fs::read(bat).ok()?;
    let text = String::from_utf8_lossy(&raw);

    // cmd line continuations: a trailing `^` glues the next line on.
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for l in text.lines() {
        let t = l.trim_end();
        if t.ends_with('^') {
            cur.push_str(&t[..t.len() - 1]);
            cur.push(' ');
        } else {
            cur.push_str(t);
            lines.push(std::mem::take(&mut cur));
        }
    }
    if !cur.trim().is_empty() {
        lines.push(cur);
    }

    // Variables: `set "VAR=value"` / `set VAR=value`, plus cmd's own %~dp0/%~n0
    // which zapret's BIN/LISTS vars are built on. cmd vars are case-insensitive.
    let mut vars: HashMap<String, String> = HashMap::new();
    let dir = bat.parent()?;
    let dir_s = format!("{}\\", dir.to_string_lossy().trim_end_matches('\\'));
    vars.insert("~dp0".into(), dir_s.clone());
    vars.insert("bin".into(), format!("{dir_s}bin\\"));
    vars.insert("lists".into(), format!("{dir_s}lists\\"));
    vars.insert("~n0".into(), bat.file_stem()?.to_string_lossy().to_string());
    for l in &lines {
        let t = l.trim_start();
        if !t.to_ascii_lowercase().starts_with("set ") {
            continue;
        }
        let body = &t[4..];
        let pair = if body.trim_start().starts_with('"') {
            body.trim_start()[1..].split('"').next().unwrap_or("")
        } else {
            body.split('&').next().unwrap_or("").trim_end()
        };
        if let Some((k, v)) = pair.split_once('=') {
            vars.insert(k.trim().to_lowercase(), v.to_string());
        }
    }

    let expand = |s: &str| -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(i) = rest.find('%') {
            out.push_str(&rest[..i]);
            match rest[i + 1..].find('%') {
                Some(j) => {
                    let name = rest[i + 1..i + 1 + j].to_lowercase();
                    match vars.get(&name) {
                        Some(v) => out.push_str(v),
                        None => out.push_str(&rest[i..i + 2 + j]), // keep literal
                    }
                    rest = &rest[i + 2 + j..];
                }
                None => {
                    out.push_str(&rest[i..]);
                    rest = "";
                }
            }
        }
        out.push_str(rest);
        out
    };

    let mut launches = Vec::new();
    for l in &lines {
        let lt = l.trim_start().to_ascii_lowercase();
        // skip assignments, comments, echoes and control lines
        if lt.starts_with("set ")
            || lt.starts_with("rem ")
            || lt.starts_with("::")
            || lt.starts_with("echo ")
            || lt.starts_with('@')
            || lt.starts_with("if ")
            || lt.starts_with("sc ")
            || lt.starts_with("tasklist")
        {
            continue;
        }
        let ex = expand(l);
        let low = ex.to_ascii_lowercase();
        let Some(ws) = low.find("winws") else { continue };
        let Some(eoff) = low[ws..].find(".exe") else { continue };
        let mut we = ws + eoff + 4;
        // a quoted exe path leaves a closing `"` right after .exe — drop it
        if ex.as_bytes().get(we) == Some(&b'"') {
            we += 1;
        }

        // the winws token must be the *command* — at line start, after
        // `start ...` options, or after `&`/`&&` command separators
        let bytes = ex.as_bytes();
        let mut ts = ws;
        while ts > 0 && !matches!(bytes[ts - 1], b' ' | b'&' | b'|') {
            ts -= 1;
        }
        let prefix = ex[..ts].trim().to_ascii_lowercase();
        let ok = prefix.is_empty() || prefix.starts_with("start") || prefix.ends_with('&');
        if !ok {
            continue;
        }

        let args = ex[we..].split('&').next().unwrap_or("").trim().to_string();
        if args.is_empty() {
            continue;
        }
        if args.contains('%') {
            return None; // unresolved variables — safer to run the bat
        }
        launches.push(args);
    }
    if launches.is_empty() {
        None
    } else {
        Some(launches)
    }
}

/// Spawn `winws*.exe` fully hidden: no console, new process group, detached.
/// We keep the child's real PID so Stop kills exactly what we started.
#[cfg(windows)]
fn spawn_winws_hidden(exe: &Path, args: &str, dir: &Path) -> Result<std::process::Child, String> {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new(exe);
    c.current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // raw_arg passes the bat's argument tail verbatim — cmd-style quotes
        // inside it stay intact instead of being re-tokenized by std.
        .raw_arg(args)
        // CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        .creation_flags(0x0800_0000 | 0x0000_0008 | 0x0000_0200);
    c.spawn().map_err(|e| e.to_string())
}

pub fn start_zapret(bat: &str) -> Result<(), String> {
    let p = bat_path(bat).ok_or_else(|| format!("strategy not found: {bat}"))?;
    let exe = find_any(&WINWS_IMAGES)
        .ok_or_else(|| "winws*.exe not found — install tools first".to_string())?;
    stop_internal();
    let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();

    #[cfg(windows)]
    if let Some(launches) = winws_args_from_bat(&p) {
        let mut first_pid = 0u32;
        let mut spawned = 0u32;
        for args in &launches {
            match spawn_winws_hidden(&exe, args, &dir) {
                Ok(child) => {
                    spawned += 1;
                    if first_pid == 0 {
                        first_pid = child.id();
                    }
                }
                Err(e) if spawned == 0 => return Err(e),
                Err(_) => break,
            }
        }
        if spawned > 0 {
            save_state(&State {
                engine: "zapret".into(),
                pid: first_pid,
                detail: bat.to_string(),
                proxy: false,
            });
            super::events::log(
                "engine",
                "winws",
                first_pid,
                "",
                "",
                &format!("zapret started (hidden): {bat}"),
            );
            return Ok(());
        }
    }

    // Fallback for unparseable scripts: feed `call "<bat>"` to a hidden cmd
    // via stdin (cmd parses its own quoting — a `/c` tail with a quoted path
    // gets split into garbage). The bat itself does `start /min`, so a
    // minimized console window remains in the taskbar — that is exactly the
    // cosmetic wart the direct path above avoids.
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
    super::watch::note_internal_change();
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
