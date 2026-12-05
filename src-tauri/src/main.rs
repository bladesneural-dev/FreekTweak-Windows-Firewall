// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;

use core::firewall::{AppRule, Direction};
use core::hosts::Categories;
use core::monitor::Connection;
use core::{Tweak, TweakState};
use std::sync::atomic::{AtomicBool, Ordering};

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

#[tauri::command]
fn defender_set(disabled: bool) -> Result<(), String> {
    if disabled {
        core::defender::disable().map_err(Into::into)
    } else {
        core::defender::enable().map_err(Into::into)
    }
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
fn firewall_block(path: String, direction: Direction) -> Result<(), String> {
    core::firewall::block_app(&path, direction).map_err(Into::into)
}

#[tauri::command]
fn firewall_unblock(path: String, direction: Direction) -> Result<(), String> {
    core::firewall::unblock_app(&path, direction).map_err(Into::into)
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
fn net_events() -> Vec<core::stats::NetEvent> {
    core::stats::drain_events()
}

/// Process-grouped live connections for the GlassWire-style monitor view.
#[tauri::command]
fn conn_detail() -> Vec<core::stats::ProcGroup> {
    core::stats::conn_detail()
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

#[tauri::command]
fn settings_set(settings: core::settings::Settings) -> Result<(), String> {
    core::settings::set_autostart(settings.autostart)?;
    core::settings::save(&settings);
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

// ---------- Hosts blocker ----------

#[tauri::command]
fn hosts_status() -> TweakState {
    core::hosts::status()
}

#[tauri::command]
fn hosts_count(telemetry: bool, ads: bool, trackers: bool) -> usize {
    core::hosts::count(Categories { telemetry, ads, trackers })
}

#[tauri::command]
fn hosts_apply(telemetry: bool, ads: bool, trackers: bool) -> Result<(), String> {
    core::hosts::apply(Categories { telemetry, ads, trackers }).map_err(Into::into)
}

#[tauri::command]
fn hosts_restore() -> Result<(), String> {
    core::hosts::restore().map_err(Into::into)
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

fn main() {
    // Only one instance may run; a second launch focuses the first and exits.
    if !core::single::acquire() {
        return;
    }

    // Kick off the background stats sampler as early as possible.
    core::stats::ensure_started();

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            use tauri::menu::{Menu, MenuItem};
            use tauri::tray::TrayIconBuilder;
            use tauri::Manager;

            let show = MenuItem::with_id(app, "show", "Открыть FreekTweak", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;

            let _tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("FreekTweak")
                .menu(&menu)
                // Left click opens the app; the menu stays on right click.
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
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
            net_events,
            conn_detail,
            proc_icon,
            settings_get,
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
            hosts_status,
            hosts_count,
            hosts_apply,
            hosts_restore,
            create_restore_point,
            events_list,
            events_clear,
            events_count,
            app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FreekTweak");
}
