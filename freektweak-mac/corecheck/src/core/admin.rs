//! Privileged execution on macOS. Unlike Windows there is no "run the whole
//! GUI app elevated" culture — macOS apps run as the user and elevate per
//! operation. We write the commands to a temp shell script and run it through
//! `osascript … with administrator privileges`, which shows the native
//! password/Touch ID prompt. When the app itself runs as root (sudo launch)
//! commands execute directly without prompting.

use std::io::Write;

pub fn is_root() -> bool {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
        .unwrap_or(false)
}

/// Run a shell script with root rights. Returns stdout on success.
/// `script` should be POSIX sh; it runs non-interactively.
pub fn run_admin(script: &str) -> Result<String, String> {
    if is_root() {
        return run_sh(script);
    }
    // Write to a private temp file, then elevate it in one osascript call.
    let mut path = std::env::temp_dir();
    path.push(format!("freektweak-{}.sh", std::process::id()));
    {
        let mut f = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        f.write_all(b"#!/bin/sh\n").map_err(|e| e.to_string())?;
        f.write_all(script.as_bytes()).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
    }
    let p = path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let osa = format!(
        "do shell script \"\\\"{p}\\\"\" with administrator privileges"
    );
    let out = std::process::Command::new("osascript")
        .args(["-e", &osa])
        .output()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&path);
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("cancel") || err.contains("(-128)") || err.contains("User canceled") {
            Err("cancelled".into())
        } else {
            Err(format!(
                "admin operation failed: {}",
                err.lines().next().unwrap_or("unknown error")
            ))
        }
    }
}

/// Unprivileged shell helper for reads (scutil, networksetup, lsof…).
pub fn run_sh(script: &str) -> Result<String, String> {
    let out = std::process::Command::new("sh")
        .args(["-c", script])
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        // many macOS tools (lsof!) write partial data then exit non-zero —
        // keep the output, callers decide whether it is usable
        if !stdout.trim().is_empty() {
            Ok(stdout)
        } else {
            Err(String::from_utf8_lossy(&out.stderr).to_string())
        }
    }
}

/// Convenience: run a plain command, capturing stdout even on non-zero exit.
pub fn output(cmd: &str, args: &[&str]) -> String {
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}
