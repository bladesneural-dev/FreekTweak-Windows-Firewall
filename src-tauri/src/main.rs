// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use freektweak_core as core;
use freektweak_core::popup;

use core::firewall::{AppRule, Direction};
use core::hosts::Categories;
use core::monitor::Connection;
use core::{Tweak, TweakState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use tauri::Emitter;

// ---------- Privacy / telemetry ----------

#[tauri::command]
fn privacy_list() -> Vec<Tweak> {
    core::privacy::list()
}

#[tauri::command]
fn privacy_set(id: String, on: bool) -> Result<(), String> {
    core::privacy::set(&id, on).map_err(Into::into)
}

#[tauri::command]
fn privacy_recommended() -> Vec<(String, bool)> {
    core::privacy::apply_recommended()
}

// ---------- Windows Update blocker ----------

#[tauri::command]
fn updates_status() -> TweakState {
    core::updates::status()
}

#[tauri::command]
fn updates_block() -> Result<(), String> {
    core::updates::block().map_err(Into::into)
}

#[tauri::command]
fn updates_unblock() -> Result<(), String> {
    core::updates::unblock().map_err(Into::into)
}

// ---------- Windows Defender ----------

#[tauri::command]
fn defender_status() -> TweakState {
    core::defender::status()
}

/// Rich status for the Defender page — includes the Tamper Protection probe
/// and a live realtime-monitoring query (spawns PowerShell, hence async).
#[tauri::command]
async fn defender_details() -> Result<core::defender::DefenderDetails, String> {
    tauri::async_runtime::spawn_blocking(core::defender::details)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn defender_set(disabled: bool) -> Result<(), String> {
    if disabled {
        core::defender::disable().map_err(Into::into)
    } else {
        core::defender::enable().map_err(Into::into)
    }
}

/// Open the Windows Security app (for manual Tamper Protection toggle).
#[tauri::command]
fn defender_open_security() {
    use std::process::Command;
    let mut c = Command::new("cmd");
    c.args(["/c", "start", "", "windowsdefender:"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let _ = c.spawn();
}

// ---------- Firewall ----------

#[tauri::command]
fn firewall_enabled() -> TweakState {
    core::firewall::firewall_enabled()
}

#[tauri::command]
fn firewall_set(enabled: bool) -> Result<(), String> {
    core::firewall::set_firewall(enabled).map_err(Into::into)
}

#[tauri::command]
fn firewall_list() -> Result<Vec<AppRule>, String> {
    core::firewall::list_rules().map_err(Into::into)
}

#[tauri::command]
fn firewall_block(
    path: String,
    direction: Direction,
    remote: Option<String>,
) -> Result<(), String> {
    match remote {
        Some(ip) => core::firewall::block_endpoint(&path, &ip).map_err(Into::into),
        None => core::firewall::block_app(&path, direction).map_err(Into::into),
    }
}

#[tauri::command]
fn firewall_unblock(
    path: String,
    direction: Direction,
    remote: Option<String>,
) -> Result<(), String> {
    match remote {
        Some(ip) => core::firewall::unblock_endpoint(&path, &ip).map_err(Into::into),
        None => core::firewall::unblock_app(&path, direction).map_err(Into::into),
    }
}

#[tauri::command]
fn firewall_clear() -> Result<(), String> {
    core::firewall::clear_all_rules().map_err(Into::into)
}

// ---------- Connection monitor ----------

#[tauri::command]
fn monitor_snapshot() -> Result<Vec<Connection>, String> {
    core::monitor::snapshot().map_err(Into::into)
}

#[tauri::command]
fn net_counters() -> core::monitor::NetCounters {
    core::monitor::net_counters()
}

#[tauri::command]
fn app_stats() -> Vec<core::stats::AppStat> {
    core::stats::app_stats()
}

#[tauri::command]
fn app_history() -> Vec<core::stats::AppHistoryEntry> {
    core::stats::app_history()
}

#[tauri::command]
fn net_events() -> Vec<core::stats::NetEvent> {
    core::stats::drain_events()
}

/// Process-grouped live connections for the GlassWire-style monitor view.
#[tauri::command]
fn conn_detail() -> Vec<core::stats::ProcGroup> {
    core::stats::conn_detail()
}

/// Curated telemetry-relevant Windows processes with their live/block state —
/// the feed for the one-click anti-telemetry panel in the hosts view.
#[tauri::command]
fn telemetry_procs() -> Vec<core::telemetry::TelemetryProc> {
    core::telemetry::proc_status()
}

// ---------- Notification policy engine (quiet mode, digest, batching) ----------

/// Display-ready popup descriptor produced by the shared core engine.
/// `kind` is "single" | "batch" | "digest"; digest fields are zero/empty
/// for event popups and `events` is empty for digests.
#[derive(serde::Serialize)]
struct NotifOut {
    kind: &'static str,
    events: Vec<core::stats::NetEvent>,
    total: u32,
    apps: Vec<(String, u32)>,
    system: u32,
    quiet_secs: u64,
}

/// One notification tick: drains pending events, runs them through the shared
/// policy engine (mute, alert toggles, quiet mode, fullscreen suppression,
/// batching, "while you were away" digest) and returns what to display.
#[tauri::command]
fn notif_poll() -> Vec<NotifOut> {
    let events = core::stats::drain_events();
    let settings = core::settings::load();
    core::notify::tick(&events, &settings)
        .into_iter()
        .map(|p| match p {
            core::notify::Popup::Single(ev) => NotifOut {
                kind: "single",
                events: vec![ev],
                total: 0,
                apps: Vec::new(),
                system: 0,
                quiet_secs: 0,
            },
            core::notify::Popup::Batch(evs) => NotifOut {
                kind: "batch",
                events: evs,
                total: 0,
                apps: Vec::new(),
                system: 0,
                quiet_secs: 0,
            },
            core::notify::Popup::Digest(d) => NotifOut {
                kind: "digest",
                events: Vec::new(),
                total: d.total,
                apps: d.apps,
                system: d.system,
                quiet_secs: d.quiet_secs,
            },
        })
        .collect()
}

#[tauri::command]
async fn os_notify(
    app: tauri::AppHandle,
    title: String,
    body: String,
    theme: Option<String>,
    path: Option<String>,
    mute_label: Option<String>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let on_mute: popup::MuteCallback = Box::new(move |path| {
            // Persist in the shared store first, then let the UI refresh.
            core::settings::mute_add(&path);
            let _ = app.emit("notification-muted", path);
        });
        popup::show_interactive(
            title,
            body,
            theme.unwrap_or_default(),
            path,
            mute_label.unwrap_or_default(),
            on_mute,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Rich per-program topology (live + historical endpoints, SNI, rules, metadata).
#[tauri::command]
fn proc_web(

    pid: Option<u32>,
    name: Option<String>,
    path: Option<String>,
) -> core::stats::WebDetail {
    core::stats::proc_web(pid, name, path)
}

/// PNG data URL of an executable's icon (cached, lazy-loaded by the UI).
#[tauri::command]
fn proc_icon(path: String) -> Option<String> {
    core::icons::icon_b64(&path)
}

// ---------- Settings / autostart ----------

#[tauri::command]
fn settings_get() -> core::settings::Settings {
    core::settings::load()
}

// ---------- Per-app notification mute (shared store) ----------

#[tauri::command]
fn muted_apps_list() -> Vec<String> {
    core::settings::muted_list()
}

#[tauri::command]
fn mute_app(entry: String) -> bool {
    core::settings::mute_add(&entry)
}

#[tauri::command]
fn unmute_app(entry: String) -> bool {
    core::settings::mute_remove(&entry)
}

/// Import legacy entries (Tauri builds stored the mute list in localStorage).
#[tauri::command]
fn mute_import(entries: Vec<String>) -> usize {
    core::settings::mute_import(&entries)
}

#[tauri::command]
fn settings_set(settings: core::settings::Settings) -> Result<(), String> {
    core::settings::set_autostart(settings.autostart)?;
    core::settings::save(&settings);
    sync_tray_quiet();
    Ok(())
}

// ---------- Packet debugger ----------

#[tauri::command]
fn debugger_available() -> bool {
    core::debugger::available()
}

#[tauri::command]
fn debugger_engine() -> String {
    core::debugger::engine_name().to_string()
}

#[tauri::command]
fn debugger_running() -> bool {
    core::debugger::is_running()
}

#[tauri::command]
fn debugger_start(pid: u32) -> Result<(), String> {
    core::debugger::start(pid)
}

#[tauri::command]
fn debugger_stop() {
    core::debugger::stop();
}

#[tauri::command]
fn debugger_clear() {
    core::debugger::clear();
}

#[tauri::command]
fn debugger_packets() -> Vec<core::debugger::Packet> {
    core::debugger::packets()
}

// ---------- DPI bypass (zapret / ByeDPI) ----------

#[tauri::command]
fn bypass_status() -> core::bypass::BypassStatus {
    core::bypass::status()
}

#[tauri::command]
fn bypass_install() -> Result<String, String> {
    core::bypass::install()
}

#[tauri::command]
fn bypass_open_dir() {
    core::bypass::open_dir();
}

#[tauri::command]
fn bypass_start_zapret(bat: String) -> Result<(), String> {
    core::bypass::start_zapret(&bat)
}

#[tauri::command]
fn bypass_start_byedpi(args: String) -> Result<(), String> {
    core::bypass::start_byedpi(&args)
}

#[tauri::command]
fn bypass_stop() {
    core::bypass::stop();
}

#[tauri::command]
fn bypass_set_proxy(on: bool, addr: String) -> Result<(), String> {
    core::bypass::set_proxy(on, &addr)
}

// ---------- Registry cleaner ----------

#[tauri::command]
fn cleaner_scan() -> Vec<core::cleaner::Finding> {
    core::cleaner::scan_findings()
}

#[tauri::command]
fn cleaner_fix(ids: Vec<String>) -> Result<core::cleaner::FixReport, String> {
    core::cleaner::fix(&ids).map_err(Into::into)
}

#[tauri::command]
fn cleaner_backups() -> Vec<core::cleaner::Backup> {
    core::cleaner::backups()
}

#[tauri::command]
fn cleaner_restore(name: String) -> Result<u32, String> {
    core::cleaner::restore(&name).map_err(Into::into)
}

// ---------- Hosts blocker ----------

#[tauri::command]
fn hosts_status() -> TweakState {
    core::hosts::status()
}

#[tauri::command]
fn hosts_count(telemetry: bool, ads: bool, trackers: bool, aggressive: bool) -> usize {
    core::hosts::count(Categories {
        telemetry,
        ads,
        trackers,
        aggressive,
    })
}

#[tauri::command]
fn hosts_apply(telemetry: bool, ads: bool, trackers: bool, aggressive: bool) -> Result<(), String> {
    core::hosts::apply(Categories {
        telemetry,
        ads,
        trackers,
        aggressive,
    })
    .map_err(Into::into)
}

#[tauri::command]
fn hosts_restore() -> Result<(), String> {
    core::hosts::restore().map_err(Into::into)
}

// ---------- Autoruns (startup entries) ----------

#[tauri::command]
fn autorun_list() -> Vec<core::autorun::AutorunItem> {
    core::autorun::list()
}

#[tauri::command]
fn autorun_set(id: String, on: bool) -> Result<(), String> {
    core::autorun::set_enabled(&id, on).map_err(Into::into)
}

#[tauri::command]
fn autorun_delete(id: String) -> Result<(), String> {
    core::autorun::delete(&id).map_err(Into::into)
}

// ---------- System watcher / LAN devices ----------

#[tauri::command]
fn lan_devices() -> Vec<core::watch::Device> {
    core::watch::lan_devices()
}

/// ip → country-flag emoji for a batch of addresses (offline table, plus an
/// opt-in online lookup when enabled in Settings).
#[tauri::command]
fn ip_flags(ips: Vec<String>) -> std::collections::HashMap<String, String> {
    core::geoip::resolve(&ips)
}

// ---------- Self-update from GitHub releases ----------

#[tauri::command]
fn update_check_now() -> Result<core::updater::UpdateInfo, String> {
    core::updater::check()
}

/// Download + launch the installer, then quit so it can replace files.
#[tauri::command]
fn update_install(app: tauri::AppHandle) -> Result<String, String> {
    let ver = core::updater::install()?;
    app.exit(0);
    Ok(ver)
}

// ---------- Safety: system restore point ----------

#[tauri::command]
fn create_restore_point(description: String) -> Result<(), String> {
    core::create_restore_point(&description).map_err(Into::into)
}

// ---------- Event journal ----------

#[tauri::command]
fn events_list(limit: usize) -> Vec<core::events::Event> {
    core::events::list(limit.min(1000))
}

#[tauri::command]
fn events_clear() {
    core::events::clear();
}

#[tauri::command]
fn events_count() -> usize {
    core::events::count()
}

/// App version + build timestamp — shown in Settings so it's obvious which
/// binary is running (guards against launching a stale installed copy).
#[tauri::command]
fn app_info() -> (String, u64) {
    (
        env!("CARGO_PKG_VERSION").to_string(),
        option_env!("WG_BUILD_TS").map(|s| s.parse().unwrap_or(0)).unwrap_or(0),
    )
}

/// Set when the user chose "Quit" — the close request must then go through
/// even if "minimize to tray" is enabled.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Handle to the tray quiet-mode checkbox — the Settings page flips it too,
/// so both directions stay in sync no matter where the toggle happened.
static QUIET_ITEM: OnceLock<tauri::menu::CheckMenuItem<tauri::Wry>> = OnceLock::new();

fn sync_tray_quiet() {
    if let Some(item) = QUIET_ITEM.get() {
        let _ = item.set_checked(core::settings::load().quiet_mode);
    }
}

fn main() {
    // Hidden SYSTEM-helper mode (scheduled-task writes) — must run before the
    // single-instance lock, since it is a separate short-lived process.
    if core::cli::maybe_run() {
        return;
    }

    // Only one instance may run; a second launch focuses the first and exits.
    if !core::single::acquire() {
        return;
    }

    // Upgrade legacy HKCU-Run autostart to the UAC-free scheduled task.
    core::settings::migrate_autostart_once();

    // Kick off the background stats sampler and the system watcher early.
    core::stats::ensure_started();
    core::watch::ensure_started();

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            use tauri::menu::{CheckMenuItem, Menu, MenuItem};
            use tauri::tray::TrayIconBuilder;
            use tauri::Manager;

            let show = MenuItem::with_id(app, "show", "Открыть FreekTweak", true, None::<&str>)?;
            let quiet = CheckMenuItem::with_id(
                app,
                "quiet",
                "Режим тишины",
                true,
                core::settings::load().quiet_mode,
                None::<&str>,
            )?;
            let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quiet, &quit])?;
            let quiet_item = quiet.clone();
            let _ = QUIET_ITEM.set(quiet);

            let _tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("FreekTweak")
                .menu(&menu)
                // Left click opens the app; the menu stays on right click.
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "quiet" => {
                        let mut st = core::settings::load();
                        st.quiet_mode = !st.quiet_mode;
                        core::settings::save(&st);
                        let _ = quiet_item.set_checked(st.quiet_mode);
                    }
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => {
                        QUITTING.store(true, Ordering::Relaxed);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
                    // Only the LEFT button restores the window — previously any
                    // click (including right) did, which swallowed the menu.
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            if let Some(w) = app.get_webview_window("main") {
                if start_minimized {
                    let _ = w.hide();
                }
                // Closing the window hides it to tray instead of quitting,
                // when the user keeps "minimize to tray" enabled.
                let wc = w.clone();
                w.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        if QUITTING.load(Ordering::Relaxed) {
                            return; // real exit requested from the tray
                        }
                        let to_tray = core::settings::load().minimize_to_tray;
                        if to_tray {
                            api.prevent_close();
                            let _ = wc.hide();
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            privacy_list,
            privacy_set,
            privacy_recommended,
            updates_status,
            updates_block,
            updates_unblock,
            defender_status,
            defender_details,
            defender_open_security,
            defender_set,
            firewall_enabled,
            firewall_set,
            firewall_list,
            firewall_block,
            firewall_unblock,
            firewall_clear,
            monitor_snapshot,
            net_counters,
            app_stats,
            app_history,
            net_events,
            notif_poll,
            conn_detail,
            os_notify,
            proc_web,
            proc_icon,
            settings_get,
            muted_apps_list,
            mute_app,
            unmute_app,
            mute_import,
            settings_set,
            debugger_available,
            debugger_engine,
            debugger_running,
            debugger_start,
            debugger_stop,
            debugger_clear,
            debugger_packets,
            bypass_status,
            bypass_install,
            bypass_open_dir,
            bypass_start_zapret,
            bypass_start_byedpi,
            bypass_stop,
            bypass_set_proxy,
            cleaner_scan,
            cleaner_fix,
            cleaner_backups,
            cleaner_restore,
            hosts_status,
            hosts_count,
            hosts_apply,
            telemetry_procs,
            hosts_restore,
            autorun_list,
            autorun_set,
            autorun_delete,
            lan_devices,
            ip_flags,
            update_check_now,
            update_install,
            create_restore_point,
            events_list,
            events_clear,
            events_count,
            app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FreekTweak");
}
