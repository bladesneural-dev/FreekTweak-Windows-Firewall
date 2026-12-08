//! FreekTweak for macOS — Tauri entry point. Commands mirror the Windows
//! build where the feature exists on macOS; Windows-only commands (registry
//! cleaner, Defender, Windows Update, DPI bypass, packet debugger) are absent
//! and the mac frontend never calls them.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;

// ---------- Privacy tweaks ----------

#[tauri::command]
fn privacy_list() -> Vec<core::privacy::Tweak> {
    core::privacy::list()
}

#[tauri::command]
fn privacy_set(id: String, on: bool) -> Result<(), String> {
    core::privacy::set(&id, on)
}

#[tauri::command]
fn privacy_recommended() -> Result<(), String> {
    core::privacy::recommended()
}

// ---------- Firewall: pf endpoint rules + Application Firewall ----------

#[derive(serde::Serialize)]
struct FwState {
    appfw: String,
    stealth: bool,
}

#[tauri::command]
fn firewall_state() -> FwState {
    FwState {
        appfw: core::pfctl::appfw_state(),
        stealth: core::pfctl::stealth_state(),
    }
}

#[tauri::command]
fn firewall_appfw_set(on: bool) -> Result<(), String> {
    core::pfctl::appfw_set(on)
}

#[tauri::command]
fn firewall_stealth_set(on: bool) -> Result<(), String> {
    core::pfctl::stealth_set(on)
}

#[tauri::command]
fn firewall_list() -> Vec<core::pfctl::PfRule> {
    core::pfctl::list()
}

/// Compatibility shim for the Connection Web: per-endpoint blocking is the
/// pf table. Whole-app blocking is not implementable in user space on macOS
/// (needs a Network Extension) and returns an explanatory error.
#[tauri::command]
fn firewall_block(
    path: String,
    direction: String,
    remote: Option<String>,
) -> Result<(), String> {
    let _ = direction;
    match remote {
        Some(ip) => {
            let note = if path.is_empty() { "manual" } else { path.as_str() };
            core::pfctl::block_ip(&ip, note)
        }
        None => Err("per-app blocking requires a Network Extension on macOS; block specific endpoints instead".into()),
    }
}

#[tauri::command]
fn firewall_unblock(
    _path: String,
    _direction: String,
    remote: Option<String>,
) -> Result<(), String> {
    match remote {
        Some(ip) => core::pfctl::unblock_ip(&ip),
        None => Ok(()),
    }
}

#[tauri::command]
fn firewall_clear() -> Result<(), String> {
    core::pfctl::clear_all()
}

#[tauri::command]
fn firewall_add_ip(ip: String, note: Option<String>) -> Result<(), String> {
    core::pfctl::block_ip(&ip, note.as_deref().unwrap_or("manual"))
}

// ---------- Connection monitor ----------

#[tauri::command]
fn net_counters() -> core::stats::Counters {
    core::stats::counters()
}

/// Flat live-connection snapshot (dashboard counters).
#[tauri::command]
fn monitor_snapshot() -> Vec<core::stats::Connection> {
    core::stats::connections()
}

#[tauri::command]
fn app_stats() -> Vec<core::stats::AppStat> {
    core::stats::app_stats()
}

#[tauri::command]
fn net_events() -> Vec<core::stats::NetEvent> {
    core::stats::drain_events()
}

#[tauri::command]
fn conn_detail() -> Vec<core::stats::ProcGroup> {
    core::stats::conn_detail()
}

/// System notification fallback — works even from an unpackaged binary,
/// unlike UNUserNotificationCenter which needs a signed .app bundle.
#[tauri::command]
fn os_notify(title: String, body: String) -> Result<(), String> {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!(
        "display notification \"{}\" with title \"{}\"",
        esc(&body), esc(&title)
    );
    let out = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).to_string()) }
}

#[tauri::command]
fn proc_web(pid: Option<u32>, name: Option<String>, path: Option<String>) -> core::stats::WebDetail {
    core::stats::proc_web(pid, name, path)
}

#[tauri::command]
fn proc_icon(path: String) -> Option<String> {
    core::icons::icon(&path)
}

// ---------- Settings / autostart ----------

#[tauri::command]
fn settings_get() -> core::settings::Settings {
    core::settings::load()
}

#[tauri::command]
fn settings_set(settings: core::settings::Settings) -> Result<(), String> {
    core::settings::set_autostart(settings.autostart)?;
    core::settings::save(&settings)
}

// ---------- Hosts blocking ----------

#[derive(serde::Serialize)]
struct HostsState {
    applied: bool,
}

#[tauri::command]
fn hosts_status() -> HostsState {
    HostsState {
        applied: core::hosts::applied(),
    }
}

#[tauri::command]
fn hosts_count(telemetry: bool, ads: bool, trackers: bool) -> usize {
    core::hosts::count(telemetry, ads, trackers)
}

#[tauri::command]
fn hosts_apply(telemetry: bool, ads: bool, trackers: bool) -> Result<usize, String> {
    core::hosts::apply(telemetry, ads, trackers)
}

#[tauri::command]
fn hosts_restore() -> Result<(), String> {
    core::hosts::restore()
}

// ---------- Startup items ----------

#[tauri::command]
fn autorun_list() -> Vec<core::autorun::AutorunItem> {
    core::autorun::list()
}

#[tauri::command]
fn autorun_set(id: String, on: bool) -> Result<(), String> {
    core::autorun::set_enabled(&id, on)
}

#[tauri::command]
fn autorun_delete(id: String) -> Result<(), String> {
    core::autorun::delete(&id)
}

// ---------- LAN devices / GeoIP ----------

#[tauri::command]
fn lan_devices() -> Vec<core::netmon::ArpRow> {
    core::netmon::arp_rows()
}

#[tauri::command]
fn ip_flags(ips: Vec<String>) -> std::collections::HashMap<String, String> {
    core::geoip::resolve(&ips)
}

// ---------- Self-update ----------

#[tauri::command]
fn update_check_now() -> Result<core::updater::UpdateInfo, String> {
    core::updater::check()
}

#[tauri::command]
fn update_install() -> Result<String, String> {
    core::updater::install()
}

// ---------- Event journal ----------

#[tauri::command]
fn events_list(limit: Option<usize>) -> Vec<core::events::Event> {
    core::events::list(limit.unwrap_or(300))
}

#[tauri::command]
fn events_clear() {
    core::events::clear()
}

#[tauri::command]
fn events_count() -> usize {
    core::events::count()
}

#[derive(serde::Serialize)]
struct AppInfo {
    version: String,
    data_dir: String,
    is_root: bool,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: core::settings::data_dir().to_string_lossy().to_string(),
        is_root: core::admin::is_root(),
    }
}

// ---------- App wiring ----------

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            core::stats::ensure_started();
            core::watch::ensure_started();

            let show = MenuItem::with_id(app, "show", "Open FreekTweak", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let _tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().cloned().unwrap_or_else(|| {
                    tauri::image::Image::new(&[], 0, 0)
                }))
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if core::settings::load().minimize_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            privacy_list,
            privacy_set,
            privacy_recommended,
            firewall_state,
            firewall_appfw_set,
            firewall_stealth_set,
            firewall_list,
            firewall_block,
            firewall_unblock,
            firewall_clear,
            firewall_add_ip,
            net_counters,
            monitor_snapshot,
            app_stats,
            net_events,
            conn_detail,
            os_notify,
            proc_web,
            proc_icon,
            settings_get,
            settings_set,
            hosts_status,
            hosts_count,
            hosts_apply,
            hosts_restore,
            autorun_list,
            autorun_set,
            autorun_delete,
            lan_devices,
            ip_flags,
            update_check_now,
            update_install,
            events_list,
            events_clear,
            events_count,
            app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FreekTweak");
}
