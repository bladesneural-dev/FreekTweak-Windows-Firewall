//! Hidden CLI helper modes.
//!
//! Some system writes (notably the Windows Defender service start types) are
//! ACL-protected even against administrators — only SYSTEM may write them.
//! The standard, legitimate way to act as SYSTEM without a driver or token
//! tricks is a one-off scheduled task. The main app creates that task running
//! its own executable with a hidden argument; `maybe_run()` detects the
//! argument before any GUI or single-instance logic, does the tiny job and
//! the process exits immediately.

use std::process::Command;

fn schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut c = Command::new("schtasks");
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.output()
}

/// Arguments understood in helper mode.
pub const HELPER_PREFIX: &str = "--system-helper";

/// Returns true when the process was started as a helper and has finished
/// its work — the caller must exit without touching the GUI, single-instance
/// lock or tray.
pub fn maybe_run() -> bool {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 || args[1] != HELPER_PREFIX {
        return false;
    }
    match args[2].as_str() {
        "defender-services-off" => {
            super::defender::write_service_start_values(true);
        }
        "defender-services-on" => {
            super::defender::write_service_start_values(false);
        }
        _ => {}
    }
    true
}

/// Run this very executable as SYSTEM via a throwaway scheduled task.
/// `helper_args` are appended after the exe path. Returns when the task has
/// been launched (the work itself finishes a moment later).
pub fn run_self_as_system(helper_args: &str) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .to_string();
    let task = format!("FreekTweakHelper{}", std::process::id());
    let tr = format!("\"{exe}\" {HELPER_PREFIX} {helper_args}");

    let out = schtasks(&[
        "/create", "/tn", &task, "/ru", "SYSTEM", "/sc", "once", "/st", "00:00", "/tr", &tr, "/f",
    ])
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "schtasks create: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let run_out = schtasks(&["/run", "/tn", &task]);
    // Give the helper a moment to do its registry writes before cleanup.
    std::thread::sleep(std::time::Duration::from_millis(2500));
    let _ = schtasks(&["/delete", "/tn", &task, "/f"]);
    match run_out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!(
            "schtasks run: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(e.to_string()),
    }
}
