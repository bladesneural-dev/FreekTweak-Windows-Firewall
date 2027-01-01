use crate::{AppWindow, ConnRow, EventRow, FirewallRow};
use chrono::{Local, TimeZone};
use freektweak_core as core;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub enum PendingAction {
    AutorunDelete(String),
    BlockApp(String),
    CleanerFix,
    ClearEvents,
    ClearRules,
    DefenderApply(bool),
    HostsApply(bool, bool, bool, bool),
    ToggleFirewall,
    UpdateInstall,
    UpdatesApply(bool),
}

fn norm_path(path: &str) -> String {
    path.replace('/', "\\").trim().to_lowercase()
}

fn fw_target_path(name: &str, path: &str, pid: u32) -> String {
    if path.trim().is_empty() && pid == 4 && name.eq_ignore_ascii_case("system") {
        "System".to_string()
    } else {
        path.trim().to_string()
    }
}

fn fmt_time(ts: u64) -> String {
    match Local.timestamp_opt(ts as i64, 0).single() {
        Some(dt) => dt.format("%H:%M:%S").to_string(),
        None => "—".to_string(),
    }
}

fn fmt_last(ts: u64) -> String {
    if ts == 0 {
        return "нет данных".to_string();
    }
    match Local.timestamp_opt(ts as i64, 0).single() {
        Some(dt) => {
            let today = Local::now().date_naive();
            if dt.date_naive() == today {
                format!("в {}", dt.format("%H:%M"))
            } else {
                dt.format("%d.%m в %H:%M").to_string()
            }
        }
        None => "нет данных".to_string(),
    }
}

struct SettingsCache {
    settings: Option<core::settings::Settings>,
    loaded_at: Instant,
}

fn settings_cache() -> &'static Mutex<SettingsCache> {
    static CACHE: OnceLock<Mutex<SettingsCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(SettingsCache {
            settings: None,
            loaded_at: Instant::now() - Duration::from_secs(60),
        })
    })
}

pub fn invalidate_settings() {
    if let Ok(mut cache) = settings_cache().lock() {
        cache.settings = None;
    }
}

pub fn cached_settings() -> core::settings::Settings {
    let mut cache = settings_cache().lock().unwrap();
    let stale = cache.settings.is_none() || cache.loaded_at.elapsed() > Duration::from_secs(2);
    if stale {
        cache.settings = Some(core::settings::load());
        cache.loaded_at = Instant::now();
    }
    cache.settings.clone().unwrap_or_default()
}

// tray-icon menu items are Rc-based and thread-bound, so the handle lives in
// a thread-local. Registration happens on the UI thread at startup and the
// settings callbacks run on the same thread; from any other thread the slot
// is simply empty and the sync degrades to a no-op.
thread_local! {
    static TRAY_QUIET: std::cell::RefCell<Option<tray_icon::menu::CheckMenuItem>> =
        const { std::cell::RefCell::new(None) };
}

pub fn register_tray_quiet(item: tray_icon::menu::CheckMenuItem) {
    TRAY_QUIET.with(|slot| *slot.borrow_mut() = Some(item));
}

pub fn sync_tray_quiet() {
    TRAY_QUIET.with(|slot| {
        if let Some(item) = slot.borrow().as_ref() {
            item.set_checked(core::settings::load().quiet_mode);
        }
    });
}

fn save_settings(settings: &core::settings::Settings) {
    core::settings::save(settings);
    invalidate_settings();
}

// Canonical mute keys live in the core so every client agrees on them
// (including the "System" pseudo-path collapsing to proc:system).
fn normalize_mute_entry(value: &str) -> String {
    core::settings::normalize_mute_entry(value)
}

fn mute_keys(process: &str, path: &str) -> Vec<String> {
    let mut keys = Vec::new();
    if !path.trim().is_empty() {
        keys.push(norm_path(path));
    }
    if !process.trim().is_empty() {
        keys.push(format!("proc:{}", process.trim().to_lowercase()));
    }
    keys
}

fn is_muted(settings: &core::settings::Settings, process: &str, path: &str) -> bool {
    let keys = mute_keys(process, path);
    !keys.is_empty()
        && settings
            .muted_apps
            .iter()
            .any(|entry| keys.contains(&normalize_mute_entry(entry)))
}

pub fn toggle_mute(process: String, path: String) {
    let keys = mute_keys(&process, &path);
    if keys.is_empty() {
        return;
    }
    let mut settings = core::settings::load();
    let before = settings.muted_apps.len();
    settings
        .muted_apps
        .retain(|entry| !keys.contains(&normalize_mute_entry(entry)));
    if settings.muted_apps.len() == before {
        let target = if !path.trim().is_empty() {
            path.trim().to_string()
        } else {
            format!("proc:{}", process.trim())
        };
        if !normalize_mute_entry(&target).is_empty() {
            settings.muted_apps.push(target);
        }
    }
    save_settings(&settings);
}

fn endpoint_ip(remote: &str) -> String {
    remote
        .rsplit_once(':')
        .map(|(ip, _)| ip.trim().to_string())
        .unwrap_or_else(|| remote.trim().to_string())
}

fn conn_group_matches(filter: &str, name: &str, path: &str) -> bool {
    filter.is_empty()
        || name.to_lowercase().contains(filter)
        || path.to_lowercase().contains(filter)
}

fn conn_child_matches(filter: &str, c: &core::stats::ConnRow) -> bool {
    filter.is_empty()
        || c.local.to_lowercase().contains(filter)
        || c.remote.to_lowercase().contains(filter)
        || c.host.to_lowercase().contains(filter)
        || c.service.to_lowercase().contains(filter)
        || c.state.to_lowercase().contains(filter)
        || c.cc.to_lowercase().contains(filter)
}

pub fn connection_rows(filter_text: &str, expanded: &HashSet<String>) -> Vec<ConnRow> {
    let filter = filter_text.trim().to_lowercase();
    let mut out = Vec::new();

    for group in core::stats::conn_detail() {
        let target_path = fw_target_path(&group.name, &group.path, group.pid);
        let group_key = format!("{}:{}", group.pid, group.name.to_lowercase());
        let group_matches = conn_group_matches(&filter, &group.name, &target_path);
        let children: Vec<&core::stats::ConnRow> = group
            .conns
            .iter()
            .filter(|c| group_matches || conn_child_matches(&filter, c))
            .collect();
        if !filter.is_empty() && !group_matches && children.is_empty() {
            continue;
        }

        let is_expanded = expanded.contains(&group_key);
        out.push(ConnRow {
            key: group_key.clone().into(),
            pid: group.pid as i32,
            name: group.name.clone().into(),
            path: target_path.clone().into(),
            local: "".into(),
            remote: "".into(),
            host: "".into(),
            service: "".into(),
            cc: "".into(),
            state: "".into(),
            direction: "".into(),
            proto: "".into(),
            group: true,
            expanded: is_expanded,
            established: group.established as i32,
            listening: group.listening as i32,
            blocked: group.block_out || group.block_in,
            can_block: !target_path.is_empty(),
            cls: "".into(),
            kind: group.kind.clone().into(),
            tel: group.tel as i32,
        });

        if is_expanded {
            for c in children {
                out.push(ConnRow {
                    key: format!("{group_key}:{}:{}:{}", c.proto, c.local, c.remote).into(),
                    pid: group.pid as i32,
                    name: group.name.clone().into(),
                    path: target_path.clone().into(),
                    local: c.local.clone().into(),
                    remote: c.remote.clone().into(),
                    host: c.host.clone().into(),
                    service: c.service.clone().into(),
                    cc: c.cc.clone().into(),
                    state: c.state.clone().into(),
                    direction: c.direction.clone().into(),
                    proto: c.proto.clone().into(),
                    group: false,
                    expanded: false,
                    established: 0,
                    listening: 0,
                    blocked: false,
                    can_block: !target_path.is_empty(),
                    cls: c.cls.clone().into(),
                    kind: "".into(),
                    tel: 0,
                });
            }
        }
    }
    out
}

#[derive(Clone)]
struct FwEntry {
    name: String,
    path: String,
    pid: u32,
    blocked_out: bool,
    blocked_in: bool,
    active: bool,
    established: u32,
    endpoints: Vec<String>,
    last_seen: u64,
    source: &'static str,
}

impl FwEntry {
    fn new(name: &str, path: &str, pid: u32) -> Self {
        Self {
            name: if name.trim().is_empty() {
                std::path::Path::new(path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("—")
                    .to_string()
            } else {
                name.to_string()
            },
            path: fw_target_path(name, path, pid),
            pid,
            blocked_out: false,
            blocked_in: false,
            active: false,
            established: 0,
            endpoints: Vec::new(),
            last_seen: 0,
            source: "history",
        }
    }

    fn blocked(&self) -> bool {
        self.blocked_out || self.blocked_in || !self.endpoints.is_empty()
    }
}

fn fw_key(name: &str, path: &str, pid: u32) -> String {
    let target = fw_target_path(name, path, pid);
    if target.is_empty() {
        format!("n:{}", name.to_lowercase())
    } else {
        format!("p:{}", norm_path(&target))
    }
}

fn fw_entry<'a>(
    map: &'a mut HashMap<String, FwEntry>,
    name: &str,
    path: &str,
    pid: u32,
) -> &'a mut FwEntry {
    let key = fw_key(name, path, pid);
    map.entry(key)
        .or_insert_with(|| FwEntry::new(name, path, pid))
}

pub fn firewall_rows(filter_text: &str) -> Vec<FirewallRow> {
    let mut map: HashMap<String, FwEntry> = HashMap::new();

    if let Ok(rules) = core::firewall::list_rules() {
        for rule in rules {
            let entry = fw_entry(&mut map, &rule.name, &rule.path, 0);
            entry.source = "rules";
            if let Some(ip) = rule.remote_ip {
                if !entry.endpoints.contains(&ip) {
                    entry.endpoints.push(ip);
                }
            } else {
                entry.blocked_out |= rule.block_out;
                entry.blocked_in |= rule.block_in;
            }
            if !rule.name.is_empty() {
                entry.name = rule.name;
            }
        }
    }

    for hist in core::stats::app_history() {
        let entry = fw_entry(&mut map, &hist.process, &hist.path, hist.pid);
        entry.last_seen = entry.last_seen.max(hist.last_seen);
        if entry.pid == 0 {
            entry.pid = hist.pid;
        }
        if entry.path.is_empty() && !hist.path.is_empty() {
            entry.path = fw_target_path(&hist.process, &hist.path, hist.pid);
        }
        if (entry.name == "—" || entry.name.is_empty()) && !hist.process.is_empty() {
            entry.name = hist.process.clone();
        }
    }

    for app in core::stats::app_stats() {
        let entry = fw_entry(&mut map, &app.process, &app.path, app.pid);
        entry.active |= app.active;
        entry.established = entry.established.max(app.established);
        entry.pid = app.pid.max(entry.pid);
        if !app.process.is_empty() {
            entry.name = app.process.clone();
        }
        let target = fw_target_path(&app.process, &app.path, app.pid);
        if !target.is_empty() {
            entry.path = target;
        }
        entry.source = "live";
    }

    let orphan_keys: Vec<String> = map
        .iter()
        .filter(|(_, e)| e.path.is_empty())
        .map(|(k, _)| k.clone())
        .collect();
    for key in orphan_keys {
        let Some((target_key, _)) = map
            .iter()
            .find(|(k, candidate)| {
                **k != key
                    && !candidate.path.is_empty()
                    && candidate.name.eq_ignore_ascii_case(&map[&key].name)
            })
            .map(|(k, e)| (k.clone(), e.clone()))
        else {
            continue;
        };
        if let Some(orphan) = map.remove(&key) {
            if let Some(target) = map.get_mut(&target_key) {
                target.blocked_out |= orphan.blocked_out;
                target.blocked_in |= orphan.blocked_in;
                target.active |= orphan.active;
                target.established = target.established.max(orphan.established);
                target.pid = target.pid.max(orphan.pid);
                target.last_seen = target.last_seen.max(orphan.last_seen);
                for ip in orphan.endpoints {
                    if !target.endpoints.contains(&ip) {
                        target.endpoints.push(ip);
                    }
                }
            }
        }
    }

    let filter = filter_text.trim().to_lowercase();
    let mut entries: Vec<FwEntry> = map.into_values().collect();
    entries.sort_by(|a, b| {
        b.blocked()
            .cmp(&a.blocked())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    entries
        .into_iter()
        .filter(|entry| {
            filter.is_empty()
                || entry.name.to_lowercase().contains(&filter)
                || entry.path.to_lowercase().contains(&filter)
                || entry.endpoints.iter().any(|ip| ip.contains(&filter))
                || (norm_path(&entry.path) == "system" && "system".contains(&filter))
        })
        .map(|entry| {
            let blocked = entry.blocked();
            let status = if !entry.endpoints.is_empty() {
                format!("Блокировка адресов · {}", entry.endpoints.len())
            } else if blocked {
                "Заблокирована".to_string()
            } else if entry.active {
                format!("Активна · {} соед.", entry.established)
            } else {
                "Была в сети".to_string()
            };
            let is_system = norm_path(&entry.path) == "system";
            FirewallRow {
                key: fw_key(&entry.name, &entry.path, entry.pid).into(),
                name: if is_system { "System".into() } else { entry.name.into() },
                path: entry.path.clone().into(),
                status: status.into(),
                last: fmt_last(entry.last_seen).into(),
                active: entry.active,
                established: entry.established as i32,
                blocked_out: blocked,
                blocked_in: entry.blocked_in,
                can_block: !entry.path.is_empty(),
                system: is_system,
                source: entry.source.into(),
            }
        })
        .collect()
}

fn event_kind_label(kind: &str) -> String {
    match kind {
        "new_app" | "app" => "app",
        "new_connection" | "conn" => "conn",
        other => other,
    }
    .to_string()
}

pub fn event_rows(filter_text: &str) -> Vec<EventRow> {
    let settings = cached_settings();
    let filter = filter_text.trim().to_lowercase();
    core::events::list(700)
        .into_iter()
        .filter(|ev| {
            filter.is_empty()
                || ev.process.to_lowercase().contains(&filter)
                || ev.path.to_lowercase().contains(&filter)
                || ev.remote.to_lowercase().contains(&filter)
                || ev.host.to_lowercase().contains(&filter)
                || ev.detail.to_lowercase().contains(&filter)
                || ev.kind.to_lowercase().contains(&filter)
        })
        .map(|ev| {
            let target = if !ev.path.is_empty() {
                ev.path.clone()
            } else {
                format!("proc:{}", ev.process)
            };
            EventRow {
                key: target.into(),
                kind: event_kind_label(&ev.kind).into(),
                process: ev.process.clone().into(),
                path: ev.path.clone().into(),
                remote: ev.remote.clone().into(),
                host: ev.host.clone().into(),
                detail: ev.detail.clone().into(),
                time: fmt_time(ev.ts).into(),
                muted: is_muted(&settings, &ev.process, &ev.path),
                can_mute: !ev.process.trim().is_empty() || !ev.path.trim().is_empty(),
            }
        })
        .collect()
}

pub fn perform_block(path: String) {
    if path.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(err) = core::firewall::block_app(&path, core::firewall::Direction::Out) {
            eprintln!("firewall block failed: {err}");
        }
    });
}

pub fn perform_unblock(path: String) {
    if path.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let wanted = norm_path(&path);
        let rules = core::firewall::list_rules().unwrap_or_default();
        for rule in rules
            .into_iter()
            .filter(|rule| norm_path(&rule.path) == wanted)
        {
            let result = if let Some(ip) = rule.remote_ip.as_deref() {
                core::firewall::unblock_endpoint(&rule.path, ip)
            } else if rule.block_out {
                core::firewall::unblock_app(&rule.path, core::firewall::Direction::Out)
            } else if rule.block_in {
                core::firewall::unblock_app(&rule.path, core::firewall::Direction::In)
            } else {
                Ok(())
            };
            if let Err(err) = result {
                eprintln!("firewall unblock failed: {err}");
            }
        }
    });
}

pub fn perform_block_endpoint(path: String, remote: String) {
    let ip = endpoint_ip(&remote);
    if path.trim().is_empty() || ip.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(err) = core::firewall::block_endpoint(&path, &ip) {
            eprintln!("endpoint block failed: {err}");
        }
    });
}

pub fn perform_toggle_firewall() {
    std::thread::spawn(move || {
        let enable = !matches!(
            core::firewall::firewall_enabled(),
            core::TweakState::On
        );
        if let Err(err) = core::firewall::set_firewall(enable) {
            eprintln!("firewall toggle failed: {err}");
        }
    });
}

pub fn perform_clear_rules() {
    std::thread::spawn(move || {
        if let Err(err) = core::firewall::clear_all_rules() {
            eprintln!("clear firewall rules failed: {err}");
        }
    });
}

pub fn perform_clear_events() {
    core::events::clear();
}

pub fn perform_pending(action: PendingAction) {
    match action {
        PendingAction::AutorunDelete(id) => perform_autorun_delete(id),
        PendingAction::BlockApp(path) => perform_block(path),
        PendingAction::CleanerFix => perform_cleaner_fix(),
        PendingAction::ClearEvents => perform_clear_events(),
        PendingAction::ClearRules => perform_clear_rules(),
        PendingAction::DefenderApply(disable) => perform_defender(disable),
        PendingAction::HostsApply(t, a, tr, ag) => perform_hosts_apply(t, a, tr, ag),
        PendingAction::ToggleFirewall => perform_toggle_firewall(),
        PendingAction::UpdateInstall => perform_update_install(),
        PendingAction::UpdatesApply(block) => perform_updates(block),
    }
}

fn notify_title(kind: &str) -> &'static str {
    match kind {
        "new_app" => "Новое приложение в сети",
        "new_connection" => "Новое соединение",
        "firewall_change" => "Брандмауэр изменён",
        "dns_change" => "DNS изменён",
        "proxy_change" => "Прокси изменён",
        "hosts_change" => "Файл hosts изменён",
        "autorun_change" => "Автозапуск изменён",
        "task_change" => "Планировщик изменён",
        "registry_change" => "Реестр изменён",
        "net_device" => "Устройство в сети",
        "update_available" => "Доступно обновление",
        _ => "Событие FreekTweak",
    }
}

fn add_mute_from_popup(path: String) {
    let key = normalize_mute_entry(&path);
    if key.is_empty() {
        return;
    }
    let mut settings = core::settings::load();
    if !settings
        .muted_apps
        .iter()
        .any(|entry| normalize_mute_entry(entry) == key)
    {
        settings.muted_apps.push(path);
        save_settings(&settings);
    }
}

fn show_popup(title: String, body: String, theme: String, path: Option<String>) {
    std::thread::spawn(move || {
        let on_mute: core::popup::MuteCallback = Box::new(move |path| add_mute_from_popup(path));
        if let Err(err) = core::popup::show_interactive(
            title,
            body,
            theme,
            path,
            "Отключить уведомления".to_string(),
            on_mute,
        ) {
            eprintln!("popup failed: {err}");
        }
    });
}

fn event_body(event: &core::stats::NetEvent) -> String {
    if !event.detail.is_empty() {
        event.detail.clone()
    } else if !event.remote.is_empty() {
        format!("{} → {}", event.process, event.remote)
    } else {
        event.process.clone()
    }
}

pub fn drain_notifications() {
    let events = core::stats::drain_events();
    let settings = cached_settings();
    for popup in core::notify::tick(&events, &settings) {
        match popup {
            core::notify::Popup::Single(event) => {
                show_popup(
                    notify_title(&event.kind).to_string(),
                    event_body(&event),
                    settings.theme.clone(),
                    if event.path.is_empty() { None } else { Some(event.path) },
                );
            }
            core::notify::Popup::Batch(shown) => {
                let first = &shown[0];
                let mut body = event_body(first);
                body.push_str(&format!("
… +{}", shown.len() - 1));
                let first_path = norm_path(&first.path);
                let shared_path = if !first.path.is_empty()
                    && shown.iter().all(|event| norm_path(&event.path) == first_path)
                {
                    Some(first.path.clone())
                } else {
                    None
                };
                show_popup(
                    "Новые события".to_string(),
                    body,
                    settings.theme.clone(),
                    shared_path,
                );
            }
            core::notify::Popup::Digest(d) => {
                let mut lines: Vec<String> = d
                    .apps
                    .iter()
                    .map(|(name, count)| format!("{name} ×{count}"))
                    .collect();
                if d.system > 0 {
                    lines.push(format!("Системные события ×{}", d.system));
                }
                let body = if lines.is_empty() {
                    format!("Событий: {}", d.total)
                } else {
                    lines.join("
")
                };
                show_popup(
                    "Пока вас не было".to_string(),
                    body,
                    settings.theme.clone(),
                    None,
                );
            }
        }
    }
}

pub fn test_notification() {
    let settings = cached_settings();
    show_popup(
        "FreekTweak".to_string(),
        "Тестовое уведомление".to_string(),
        settings.theme,
        std::env::current_exe()
            .ok()
            .and_then(|p| p.to_str().map(|s| s.to_string())),
    );
}

// ============ protect / debugger / settings bridge ============

use crate::{AutorunRow, CleanerRow, MutedRow, PacketRow, TelProcRow, TopAppRow, TweakRow};

fn tweak_state_int(state: core::TweakState) -> i32 {
    match state {
        core::TweakState::Unknown => 0,
        core::TweakState::Off => 1,
        core::TweakState::On => 2,
    }
}

fn privacy_label(id: &str) -> (&'static str, &'static str) {
    match id {
        "allow_telemetry" => ("Телеметрия (политика)", "Задаёт AllowTelemetry=0 — минимальный уровень диагностических данных."),
        "diagtrack" => ("Служба DiagTrack", "Connected User Experiences and Telemetry — основная служба отправки телеметрии."),
        "dmwappushservice" => ("Служба dmwappushservice", "WAP Push — маршрутизация сообщений, используется для телеметрии."),
        "ceip_consolidator" => ("Задача Consolidator", "Собирает и отправляет данные программы улучшения качества (CEIP)."),
        "ceip_usbceip" => ("Задача UsbCeip", "Отправляет данные об использовании USB в рамках CEIP."),
        "compat_appraiser" => ("Задача Compatibility Appraiser", "Оценщик совместимости — собирает данные об установленных приложениях."),
        "advertising_id" => ("Рекламный идентификатор", "Отключает Advertising ID персонализированной рекламы."),
        "tailored_experiences" => ("Индивидуальные предложения", "Отключает использование диагностических данных для подсказок и рекламы."),
        "consumer_features" => ("Потребительские функции", "Отключает автоустановку рекламных приложений Microsoft."),
        "start_track_progs" => ("Отслеживание запусков", "Windows перестаёт отслеживать запуск приложений для меню «Пуск»."),
        "allow_cortana" => ("Cortana", "Отключает голосовой помощник Cortana через политику."),
        "search_use_location" => ("Геолокация в поиске", "Запрещает поиску и Cortana использовать данные о местоположении."),
        "input_personalization" => ("Сбор рукописного/наборного ввода", "Отключает сбор данных ввода для персонализации."),
        "error_reporting" => ("Отчёты об ошибках Windows", "Отключает отправку отчётов об ошибках в Microsoft."),
        "activity_feed" => ("Лента активности", "Отключает Timeline и загрузку действий в облако."),
        "clipboard_history" => ("История буфера обмена", "Отключает историю и облачную синхронизацию буфера. Может мешать некоторым сценариям."),
        _ => ("Настройка приватности", ""),
    }
}

fn alert_label(id: &str) -> (&'static str, &'static str) {
    match id {
        "new_app" => ("Первая сетевая активность приложения", "Уведомлять, когда новое приложение впервые выходит в сеть."),
        "new_connection" => ("Новое соединение", "Уведомлять о новом удалённом адресе у известного приложения."),
        "firewall_change" => ("Контроль брандмауэра", "Следить за отключением брандмауэра и сменой профиля."),
        "dns_change" => ("Контроль настроек DNS", "Следить за изменением DNS-серверов."),
        "proxy_change" => ("Контроль настроек прокси", "Следить за изменением системного прокси."),
        "hosts_change" => ("Контроль файла hosts", "Следить за изменением hosts вне FreekTweak."),
        "autorun_change" => ("Контроль автозапуска", "Следить за новыми, удалёнными и изменёнными записями автозапуска."),
        "task_change" => ("Контроль планировщика задач", "Следить за созданием, удалением и сменой состояния задач."),
        "registry_change" => ("Контроль реестра", "Следить за ключевыми значениями безопасности (Defender, UAC, службы, политики)."),
        "net_device" => ("Устройства в сети", "Сообщать о появлении и уходе устройств в локальной сети (ARP)."),
        "update_available" => ("Новая версия FreekTweak", "Уведомлять, когда на GitHub выходит новый релиз."),
        _ => ("Оповещение", ""),
    }
}

// ---------- privacy ----------

pub fn privacy_rows() -> Vec<TweakRow> {
    core::privacy::list()
        .into_iter()
        .map(|t| {
            let (title, desc) = privacy_label(&t.id);
            TweakRow {
                id: t.id.into(),
                title: title.into(),
                desc: desc.into(),
                category: t.category.into(),
                state: tweak_state_int(t.state),
                risky: t.risky,
            }
        })
        .collect()
}

pub fn perform_privacy_toggle(id: String, on: bool) {
    std::thread::spawn(move || {
        if let Err(err) = core::privacy::set(&id, on) {
            eprintln!("privacy tweak failed: {err}");
        }
    });
}

pub fn perform_privacy_apply_all() {
    std::thread::spawn(move || {
        core::privacy::apply_recommended();
    });
}

// ---------- cleaner ----------

fn cleaner_store() -> &'static Mutex<(Vec<CleanerRow>, String)> {
    static STORE: OnceLock<Mutex<(Vec<CleanerRow>, String)>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new((Vec::new(), String::new())))
}

fn cleaner_rows_cached() -> Vec<CleanerRow> {
    cleaner_store().lock().unwrap().0.clone()
}

fn cleaner_status_text() -> String {
    cleaner_store().lock().unwrap().1.clone()
}

fn set_cleaner_status(text: String) {
    cleaner_store().lock().unwrap().1 = text;
}

pub fn perform_cleaner_scan() {
    set_cleaner_status("Сканирование реестра…".to_string());
    std::thread::spawn(move || {
        let findings = core::cleaner::scan_findings();
        let rows: Vec<CleanerRow> = findings
            .into_iter()
            .map(|f| CleanerRow {
                id: f.id.into(),
                title: f.name.into(),
                desc: f.location.into(),
                category: f.category.into(),
                detail: f.detail.into(),
            })
            .collect();
        let n = rows.len();
        let mut store = cleaner_store().lock().unwrap();
        store.0 = rows;
        store.1 = if n == 0 {
            "Проблем не найдено — реестр чист".to_string()
        } else {
            format!("Найдено записей: {n}. Перед исправлением будет создана резервная копия.")
        };
    });
}

pub fn perform_cleaner_fix() {
    let ids: Vec<String> = cleaner_rows_cached()
        .into_iter()
        .map(|r| r.id.to_string())
        .collect();
    if ids.is_empty() {
        return;
    }
    set_cleaner_status("Исправление…".to_string());
    std::thread::spawn(move || {
        match core::cleaner::fix(&ids) {
            Ok(report) => {
                let mut store = cleaner_store().lock().unwrap();
                store.0.clear();
                store.1 = format!(
                    "Исправлено: {} · ошибок: {} · копия: {}",
                    report.fixed,
                    report.failed,
                    if report.backup.is_empty() { "нет" } else { &report.backup }
                );
            }
            Err(err) => set_cleaner_status(format!("Ошибка исправления: {err}")),
        }
    });
}

// ---------- autorun ----------

fn autorun_cache() -> &'static Mutex<(Instant, Vec<AutorunRow>)> {
    static CACHE: OnceLock<Mutex<(Instant, Vec<AutorunRow>)>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((Instant::now() - Duration::from_secs(60), Vec::new())))
}

fn invalidate_autorun() {
    if let Ok(mut cache) = autorun_cache().lock() {
        cache.0 = Instant::now() - Duration::from_secs(60);
    }
}

fn autorun_rows_cached() -> Vec<AutorunRow> {
    {
        let cache = autorun_cache().lock().unwrap();
        if cache.0.elapsed() < Duration::from_secs(5) {
            return cache.1.clone();
        }
    }
    let rows: Vec<AutorunRow> = core::autorun::list()
        .into_iter()
        .map(|item| AutorunRow {
            id: item.id.into(),
            name: item.name.into(),
            command: item.command.into(),
            source: autorun_source_label(&item.source).into(),
            enabled: item.enabled,
            exe: item.exe.into(),
            desc: item.desc.into(),
            publisher: item.publisher.into(),
        })
        .collect();
    let mut cache = autorun_cache().lock().unwrap();
    cache.0 = Instant::now();
    cache.1 = rows.clone();
    rows
}

fn autorun_source_label(source: &str) -> &'static str {
    match source {
        "hkcu_run" => "HKCU · Run",
        "hkcu_runonce" => "HKCU · RunOnce",
        "hklm_run" => "HKLM · Run",
        "hklm_runonce" => "HKLM · RunOnce",
        "hklm_run32" => "HKLM · Run (32-bit)",
        "hklm_runonce32" => "HKLM · RunOnce (32-bit)",
        "startup_user" => "Папка автозагрузки",
        "startup_common" => "Общая автозагрузка",
        "disabled" => "Отключено",
        _ => "Автозапуск",
    }
}

pub fn perform_autorun_set(id: String, on: bool) {
    std::thread::spawn(move || {
        if let Err(err) = core::autorun::set_enabled(&id, on) {
            eprintln!("autorun toggle failed: {err}");
        }
        invalidate_autorun();
    });
}

pub fn perform_autorun_delete(id: String) {
    std::thread::spawn(move || {
        if let Err(err) = core::autorun::delete(&id) {
            eprintln!("autorun delete failed: {err}");
        }
        invalidate_autorun();
    });
}

// ---------- system tweaks (updates / defender / hosts) ----------

pub fn perform_updates(block: bool) {
    std::thread::spawn(move || {
        let result = if block {
            core::updates::block()
        } else {
            core::updates::unblock()
        };
        if let Err(err) = result {
            eprintln!("windows update tweak failed: {err}");
        }
    });
}

pub fn perform_defender(disable: bool) {
    std::thread::spawn(move || {
        let result = if disable {
            core::defender::disable()
        } else {
            core::defender::enable()
        };
        if let Err(err) = result {
            eprintln!("defender tweak failed: {err}");
        }
    });
}

pub fn perform_hosts_apply(telemetry: bool, ads: bool, trackers: bool, aggressive: bool) {
    std::thread::spawn(move || {
        let cats = core::hosts::Categories {
            telemetry,
            ads,
            trackers,
            aggressive,
        };
        if let Err(err) = core::hosts::apply(cats) {
            eprintln!("hosts apply failed: {err}");
        }
    });
}

pub fn perform_hosts_restore() {
    std::thread::spawn(move || {
        if let Err(err) = core::hosts::restore() {
            eprintln!("hosts restore failed: {err}");
        }
    });
}

pub fn hosts_count(telemetry: bool, ads: bool, trackers: bool, aggressive: bool) -> i32 {
    core::hosts::count(core::hosts::Categories {
        telemetry,
        ads,
        trackers,
        aggressive,
    }) as i32
}

// ---------- bypass ----------

pub fn perform_bypass_install(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let _ = core::bypass::install();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                refresh_protect_async(ui.as_weak());
            }
        });
    });
}

pub fn perform_bypass_open_dir() {
    core::bypass::open_dir();
}

pub fn perform_bypass_stop() {
    std::thread::spawn(move || {
        core::bypass::stop();
        let _ = core::bypass::set_proxy(false, "127.0.0.1:1080");
    });
}

pub fn perform_bypass_zapret(bat: String) {
    if bat.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(err) = core::bypass::start_zapret(&bat) {
            eprintln!("zapret start failed: {err}");
        }
    });
}

pub fn perform_bypass_byedpi(args: String) {
    std::thread::spawn(move || {
        if let Err(err) = core::bypass::start_byedpi(&args) {
            eprintln!("byedpi start failed: {err}");
        }
    });
}

pub fn perform_bypass_proxy(on: bool) {
    std::thread::spawn(move || {
        if let Err(err) = core::bypass::set_proxy(on, "127.0.0.1:1080") {
            eprintln!("proxy toggle failed: {err}");
        }
    });
}

// ---------- debugger ----------

fn dbg_pids() -> &'static Mutex<Vec<u32>> {
    static PIDS: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();
    PIDS.get_or_init(|| Mutex::new(Vec::new()))
}

fn dbg_process_options() -> Vec<String> {
    let mut seen: Vec<(u32, String)> = Vec::new();
    for conn in core::stats::connections() {
        if conn.pid > 0 && !seen.iter().any(|(pid, _)| *pid == conn.pid) {
            seen.push((conn.pid, conn.process.clone()));
        }
    }
    seen.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    let mut options = vec!["Все процессы".to_string()];
    let mut pids = vec![0u32];
    for (pid, name) in seen {
        options.push(format!("{name} · {pid}"));
        pids.push(pid);
    }
    *dbg_pids().lock().unwrap() = pids;
    options
}

pub fn dbg_pid_at(index: i32) -> u32 {
    let pids = dbg_pids().lock().unwrap();
    if index < 0 {
        return 0;
    }
    pids.get(index as usize).copied().unwrap_or(0)
}

fn packet_rows() -> Vec<PacketRow> {
    core::debugger::packets()
        .into_iter()
        .rev()
        .take(300)
        .map(|p| PacketRow {
            time: fmt_time(p.ts).into(),
            direction: p.direction.into(),
            src: p.src.into(),
            dst: p.dst.into(),
            proto: p.proto.into(),
            pid: p.pid as i32,
            process: p.process.into(),
            path: p.path.into(),
            info: p.info.into(),
            size: if p.size > 0 {
                format_bytes_short(p.size as u64).into()
            } else {
                "—".into()
            },
        })
        .collect()
}

fn format_bytes_short(bytes: u64) -> String {
    const UNITS: &[&str] = &["Б", "КБ", "МБ", "ГБ"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 || unit == 0 {
        format!("{} {}", value.round() as u64, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

pub fn perform_dbg_start(pid: u32) {
    std::thread::spawn(move || {
        if let Err(err) = core::debugger::start(pid) {
            eprintln!("debugger start failed: {err}");
        }
    });
}

pub fn perform_dbg_stop() {
    core::debugger::stop();
}

pub fn perform_dbg_clear() {
    core::debugger::clear();
}

// ---------- settings ----------

pub fn alert_rows() -> Vec<TweakRow> {
    let settings = cached_settings();
    core::settings::ALERT_IDS
        .iter()
        .map(|id| {
            let (title, desc) = alert_label(id);
            let on = settings.alerts.get(*id).copied().unwrap_or(true);
            TweakRow {
                id: (*id).into(),
                title: title.into(),
                desc: desc.into(),
                category: "alerts".into(),
                state: if on { 2 } else { 1 },
                risky: false,
            }
        })
        .collect()
}

pub fn muted_rows() -> Vec<MutedRow> {
    cached_settings()
        .muted_apps
        .iter()
        .map(|entry| {
            let label = if entry.to_lowercase().starts_with("proc:") {
                format!("{} (процесс)", &entry[5..])
            } else {
                entry.clone()
            };
            MutedRow {
                key: entry.clone().into(),
                label: label.into(),
            }
        })
        .collect()
}

pub fn perform_set_option(key: String, value: bool) {
    let mut settings = core::settings::load();
    match key.as_str() {
        "autostart" => {
            if let Err(err) = core::settings::set_autostart(value) {
                eprintln!("autostart failed: {err}");
                return;
            }
            settings.autostart = value;
        }
        "start_minimized" => settings.start_minimized = value,
        "minimize_to_tray" => settings.minimize_to_tray = value,
        "notifications" => settings.notifications = value,
        "quiet_mode" => settings.quiet_mode = value,
        "quiet_fullscreen" => settings.quiet_fullscreen = value,
        "update_check" => settings.update_check = value,
        "geoip_online" => settings.geoip_online = value,
        "theme:obsidian" => settings.theme = "obsidian".to_string(),
        "theme:neon" => settings.theme = "neon".to_string(),
        "theme:glacier" => settings.theme = "glacier".to_string(),
        _ => return,
    }
    save_settings(&settings);
    sync_tray_quiet();
}

pub fn perform_alert_toggle(id: String, on: bool) {
    let mut settings = core::settings::load();
    settings.alerts.insert(id, on);
    save_settings(&settings);
}

pub fn perform_unmute(key: String) {
    let target = normalize_mute_entry(&key);
    let mut settings = core::settings::load();
    settings
        .muted_apps
        .retain(|entry| normalize_mute_entry(entry) != target);
    save_settings(&settings);
}

pub fn perform_add_muted(path: String) {
    let key = normalize_mute_entry(&path);
    if key.is_empty() {
        return;
    }
    let mut settings = core::settings::load();
    if !settings
        .muted_apps
        .iter()
        .any(|entry| normalize_mute_entry(entry) == key)
    {
        settings.muted_apps.push(path);
        save_settings(&settings);
    }
}

pub fn perform_update_check(weak: slint::Weak<AppWindow>) {
    if let Some(ui) = weak.upgrade() {
        ui.set_update_status("Проверка…".into());
        ui.set_update_available(false);
    }
    std::thread::spawn(move || {
        let result = core::updater::check();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                match result {
                    Ok(info) => {
                        let text = if info.newer {
                            format!("Доступна версия {} (у вас {})", info.latest, info.current)
                        } else {
                            format!("У вас последняя версия {}", info.current)
                        };
                        ui.set_update_status(text.into());
                        ui.set_update_available(info.newer && !info.url.is_empty());
                    }
                    Err(err) => {
                        ui.set_update_status(format!("Ошибка проверки: {err}").into());
                        ui.set_update_available(false);
                    }
                }
            }
        });
    });
}

pub fn perform_update_install() {
    std::thread::spawn(move || {
        if let Err(err) = core::updater::install() {
            eprintln!("update install failed: {err}");
        }
    });
}

pub fn perform_restore_point() {
    std::thread::spawn(move || {
        if let Err(err) = core::create_restore_point("FreekTweak — перед изменением настроек") {
            eprintln!("restore point failed: {err}");
        }
    });
}

// ---------- page refresh ----------

// ---------- theme ----------

pub fn apply_theme(ui: &AppWindow, name: &str) {
    ui.set_light_theme(name == "glacier");
    let theme = ui.global::<crate::Theme>();
    fn hex(v: u32) -> slint::Color {
        slint::Color::from_rgb_u8(
            ((v >> 16) & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            (v & 0xff) as u8,
        )
    }
    let (bg, bg_elev, card, card2, border, border_soft, text, text_dim, text_mut,
         accent, accent_soft, accent_dim, ok, warn, danger, up) = match name {
        "neon" => (
            0x070a12, 0x0b101c, 0x0c1220, 0x111a2c, 0x1b263d, 0x131d30,
            0xe8fbff, 0x8fa8c4, 0x5c6f8c, 0x22d3ee, 0x67e8f9, 0x0e7490,
            0x34d399, 0xfbbf24, 0xfb6d84, 0xf471b5,
        ),
        "glacier" => (
            0xeef2f8, 0xf7f9fd, 0xffffff, 0xf1f5fb, 0xd4dceb, 0xe2e8f4,
            0x16203a, 0x495778, 0x7482a2, 0x3b6fe0, 0x2e5fd1, 0x2a55b8,
            0x0d9f6e, 0xd97706, 0xdc3c52, 0xd63384,
        ),
        _ => (
            0x0c101b, 0x131929, 0x151c2c, 0x1c2538, 0x263149, 0x1d263a,
            0xeef3fb, 0x9aa7c2, 0x6c7a96, 0x5b8cff, 0x749fff, 0x2b4c9e,
            0x3de0a1, 0xffb545, 0xff5d6c, 0xe65fa8,
        ),
    };
    theme.set_bg(hex(bg).into());
    theme.set_bg_elev(hex(bg_elev).into());
    theme.set_card(hex(card).into());
    theme.set_card2(hex(card2).into());
    theme.set_border(hex(border).into());
    theme.set_border_soft(hex(border_soft).into());
    theme.set_text(hex(text).into());
    theme.set_text_dim(hex(text_dim).into());
    theme.set_text_mut(hex(text_mut).into());
    theme.set_accent(hex(accent).into());
    theme.set_accent_soft(hex(accent_soft).into());
    theme.set_accent_dim(hex(accent_dim).into());
    theme.set_ok(hex(ok).into());
    theme.set_warn(hex(warn).into());
    theme.set_danger(hex(danger).into());
    theme.set_up(hex(up).into());
}

// ---------- async refresh (data gathering off the UI thread) ----------

pub fn refresh_ui_async(
    weak: slint::Weak<AppWindow>,
    conn_filter: String,
    fw_filter: String,
    event_filter: String,
    expanded: HashSet<String>,
) {
    std::thread::spawn(move || {
        let conns = connection_rows(&conn_filter, &expanded);
        let fws = firewall_rows(&fw_filter);
        let events = event_rows(&event_filter);
        let fw_on = matches!(
            core::firewall::firewall_enabled(),
            core::TweakState::On
        );
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_conn_rows(ModelRc::new(VecModel::from(conns)));
                ui.set_fw_rows(ModelRc::new(VecModel::from(fws)));
                ui.set_event_rows(ModelRc::new(VecModel::from(events)));
                ui.set_firewall_on(fw_on);
            }
        });
    });
}

/// Telemetry-relevant Windows processes for the one-click panel — mirrors
/// the Tauri hosts view section.
fn telproc_rows() -> Vec<TelProcRow> {
    core::telemetry::proc_status()
        .iter()
        .map(|p| TelProcRow {
            name: p.name.clone().into(),
            path: p.path.clone().into(),
            kind: p.kind.clone().into(),
            running: p.running,
            instances: p.instances as i32,
            blocked: p.block_out,
        })
        .collect()
}

/// One-click anti-telemetry: outbound-block every pure-telemetry process
/// found on the machine. Mixed components are left to the user — blocking
/// them trades real functionality.
pub fn perform_telproc_block_all(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        for p in core::telemetry::proc_status() {
            if p.kind == "pure" && !p.block_out && !p.path.is_empty() {
                let _ = core::firewall::block_app(&p.path, core::firewall::Direction::Out);
            }
        }
        refresh_protect_async(weak);
    });
}

pub fn refresh_protect_async(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let privacy = privacy_rows();
        let telprocs = telproc_rows();
        let cleaner = cleaner_rows_cached();
        let cleaner_status = cleaner_status_text();
        let autorun = autorun_rows_cached();
        let updates = tweak_state_int(core::updates::status());
        let defender = tweak_state_int(core::defender::status());
        let hosts = tweak_state_int(core::hosts::status());
        let bypass = core::bypass::status();
        let strategies: Vec<slint::SharedString> =
            bypass.strategies.iter().map(|s| s.clone().into()).collect();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_privacy_rows(ModelRc::new(VecModel::from(privacy)));
                ui.set_telproc_rows(ModelRc::new(VecModel::from(telprocs)));
                ui.set_cleaner_rows(ModelRc::new(VecModel::from(cleaner)));
                ui.set_cleaner_status(cleaner_status.into());
                ui.set_autorun_rows(ModelRc::new(VecModel::from(autorun)));
                ui.set_updates_state(updates);
                ui.set_defender_state(defender);
                ui.set_defender_installed(core::defender::installed());
                ui.set_hosts_state(hosts);
                ui.set_hosts_count(hosts_count(
                    ui.get_hosts_telemetry(),
                    ui.get_hosts_ads(),
                    ui.get_hosts_trackers(),
                    ui.get_hosts_aggressive(),
                ));
                ui.set_bypass_engine(bypass.engine.clone().into());
                ui.set_bypass_detail(bypass.detail.clone().into());
                ui.set_bypass_zapret(bypass.zapret);
                ui.set_bypass_byedpi(bypass.byedpi);
                ui.set_bypass_proxy(bypass.proxy);
                ui.set_bypass_running(bypass.engine != "none");
                ui.set_bypass_strategies(ModelRc::new(VecModel::from(strategies)));
            }
        });
    });
}

pub fn refresh_debugger_async(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let packets = packet_rows();
        let running = core::debugger::is_running();
        let engine = core::debugger::engine_name();
        let options: Vec<slint::SharedString> =
            dbg_process_options().into_iter().map(|s| s.into()).collect();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_packet_rows(ModelRc::new(VecModel::from(packets)));
                ui.set_dbg_running(running);
                ui.set_dbg_engine(engine.into());
                ui.set_dbg_processes(ModelRc::new(VecModel::from(options)));
            }
        });
    });
}

pub fn refresh_settings_async(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let settings = cached_settings();
        let alerts = alert_rows();
        let muted = muted_rows();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_opt_autostart(settings.autostart);
                ui.set_opt_start_minimized(settings.start_minimized);
                ui.set_opt_minimize_to_tray(settings.minimize_to_tray);
                ui.set_opt_notifications(settings.notifications);
                ui.set_opt_quiet_mode(settings.quiet_mode);
                ui.set_opt_quiet_fullscreen(settings.quiet_fullscreen);
                ui.set_opt_update_check(settings.update_check);
                ui.set_opt_geoip_online(settings.geoip_online);
                ui.set_theme_index(match settings.theme.as_str() {
                    "neon" => 1,
                    "glacier" => 2,
                    _ => 0,
                });
                ui.set_alert_rows(ModelRc::new(VecModel::from(alerts)));
                ui.set_muted_rows(ModelRc::new(VecModel::from(muted)));
                ui.set_version_line(
                    format!("FreekTweak v{} · нативный интерфейс Slint", env!("CARGO_PKG_VERSION"))
                        .into(),
                );
            }
        });
    });
}

// ---------- connection web (Паутина соединений) ----------

#[derive(Clone, Default)]
struct WebTarget {
    pid: Option<u32>,
    name: Option<String>,
    path: Option<String>,
}

static WEB_TARGET: OnceLock<Mutex<WebTarget>> = OnceLock::new();
static WEB_LAST: OnceLock<Mutex<Option<core::stats::WebDetail>>> = OnceLock::new();

fn web_target_store() -> &'static Mutex<WebTarget> {
    WEB_TARGET.get_or_init(|| Mutex::new(WebTarget::default()))
}

fn web_last_store() -> &'static Mutex<Option<core::stats::WebDetail>> {
    WEB_LAST.get_or_init(|| Mutex::new(None))
}

fn short_host(host: &str, ip: &str) -> String {
    let s = host.trim().trim_start_matches("www.");
    if s.is_empty() {
        return ip.to_string();
    }
    if s.chars().count() <= 20 {
        return s.to_string();
    }
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() >= 3 {
        let tail = parts[parts.len() - 2..].join(".");
        if tail.chars().count() <= 19 {
            return format!("…{tail}");
        }
    }
    let cut: String = s.chars().take(19).collect();
    format!("{cut}…")
}

fn fmt_bytes_compact(b: u64) -> String {
    if b == 0 {
        return String::new();
    }
    if b < 1024 {
        format!("{b} Б")
    } else if b < 1024 * 1024 {
        format!("{:.1} КБ", b as f64 / 1024.0)
    } else {
        format!("{:.1} МБ", b as f64 / (1024.0 * 1024.0))
    }
}

fn apply_web_detail(ui: &AppWindow, detail: &core::stats::WebDetail, filter: &str, selected_ip: &str) {
    ui.set_web_app_name(detail.name.clone().into());
    ui.set_web_app_path(detail.path.clone().into());
    ui.set_web_app_desc(detail.desc.clone().into());
    ui.set_web_app_publisher(detail.publisher.clone().into());
    ui.set_web_app_running(detail.running);
    ui.set_web_app_blocked(detail.block_out || detail.block_in);
    ui.set_web_app_established(detail.established as i32);
    ui.set_web_app_total_live(detail.total_live as i32);

    let filtered: Vec<&core::stats::WebNode> = detail
        .nodes
        .iter()
        .filter(|n| match filter {
            "live" => n.state == "ESTABLISHED" || n.state == "ACTIVE" || n.live_count > 0,
            "hist" => n.state == "HISTORY" || (n.hist_count > 0 && n.live_count == 0),
            "blk" => n.blocked,
            _ => true,
        })
        .collect();

    let orbit_cap = filtered.len().min(12);
    let mut items = Vec::with_capacity(filtered.len());
    for (idx, n) in filtered.iter().enumerate() {
        let in_orbit = idx < orbit_cap;
        let (nx, ny) = if in_orbit {
            let angle = (idx as f32 / orbit_cap.max(1) as f32) * std::f32::consts::TAU
                - std::f32::consts::FRAC_PI_2;
            let ring = if idx % 2 == 0 { 0.37f32 } else { 0.27f32 };
            (0.5 + angle.cos() * ring, 0.5 + angle.sin() * (ring + 0.03))
        } else {
            (0.5, 0.5)
        };
        let ports = n
            .ports
            .iter()
            .take(4)
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let sni = n.sni.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
        items.push(crate::WebNodeItem {
            ip: n.ip.clone().into(),
            label: short_host(&n.host, &n.ip).into(),
            host: n.host.clone().into(),
            sni: sni.into(),
            ports: ports.into(),
            cc: n.cc.clone().into(),
            state: n.state.clone().into(),
            direction: n.direction.clone().into(),
            live_count: n.live_count as i32,
            hist_count: n.hist_count as i32,
            bytes_text: fmt_bytes_compact(n.bytes).into(),
            blocked: n.blocked,
            nx,
            ny,
            in_orbit,
        });
    }

    let sel = filtered
        .iter()
        .find(|n| n.ip == selected_ip)
        .or_else(|| filtered.first())
        .copied();
    if let Some(n) = sel {
        ui.set_web_selected_ip(n.ip.clone().into());
        ui.set_web_sel_ip(n.ip.clone().into());
        ui.set_web_sel_host(n.host.clone().into());
        ui.set_web_sel_sni(n.sni.join(", ").into());
        ui.set_web_sel_ports(
            n.ports
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
        );
        ui.set_web_sel_cc(n.cc.clone().into());
        ui.set_web_sel_state(n.state.clone().into());
        ui.set_web_sel_counts(format!("Live: {} · История: {}", n.live_count, n.hist_count).into());
        ui.set_web_sel_bytes(fmt_bytes_compact(n.bytes).into());
        ui.set_web_sel_blocked(n.blocked);
    } else {
        ui.set_web_selected_ip("".into());
        ui.set_web_sel_ip("".into());
        ui.set_web_sel_host("".into());
        ui.set_web_sel_sni("".into());
        ui.set_web_sel_ports("".into());
        ui.set_web_sel_cc("".into());
        ui.set_web_sel_state("".into());
        ui.set_web_sel_counts("".into());
        ui.set_web_sel_bytes("".into());
        ui.set_web_sel_blocked(false);
    }
    ui.set_web_nodes(ModelRc::new(VecModel::from(items)));
}

pub fn open_web_async(weak: slint::Weak<AppWindow>, pid: i32, name: String, path: String) {
    let target = WebTarget {
        pid: if pid > 0 { Some(pid as u32) } else { None },
        name: if name.trim().is_empty() { None } else { Some(name) },
        path: if path.trim().is_empty() { None } else { Some(path) },
    };
    if let Ok(mut g) = web_target_store().lock() {
        *g = target.clone();
    }
    refresh_web_async(weak, "all".to_string(), String::new(), true);
}

pub fn refresh_web_async(
    weak: slint::Weak<AppWindow>,
    filter: String,
    selected_ip: String,
    show: bool,
) {
    let target = web_target_store()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    std::thread::spawn(move || {
        let detail = core::stats::proc_web(target.pid, target.name, target.path);
        if let Ok(mut g) = web_last_store().lock() {
            *g = Some(detail.clone());
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                if show {
                    ui.set_web_filter(filter.clone().into());
                    ui.set_web_visible(true);
                }
                apply_web_detail(&ui, &detail, &filter, &selected_ip);
            }
        });
    });
}

pub fn web_apply_cached(ui: &AppWindow, filter: &str, selected_ip: &str) {
    if let Ok(g) = web_last_store().lock() {
        if let Some(detail) = g.as_ref() {
            apply_web_detail(ui, detail, filter, selected_ip);
        }
    }
}

pub fn perform_web_toggle_node(weak: slint::Weak<AppWindow>, ip: String) {
    let (path, blocked, filter) = {
        let g = web_last_store().lock().ok();
        let d = g.as_ref().and_then(|o| o.as_ref());
        let path = d.map(|x| x.path.clone()).unwrap_or_default();
        let blocked = d
            .and_then(|x| x.nodes.iter().find(|n| n.ip == ip))
            .map(|n| n.blocked)
            .unwrap_or(false);
        (path, blocked, "all".to_string())
    };
    if path.trim().is_empty() || ip.trim().is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let res = if blocked {
            core::firewall::unblock_endpoint(&path, &ip)
        } else {
            core::firewall::block_endpoint(&path, &ip)
        };
        if let Err(err) = res {
            eprintln!("web endpoint toggle failed: {err}");
        }
        refresh_web_async(weak, filter, ip, false);
    });
}

// ---------- dashboard stats (off the UI thread) ----------

pub fn refresh_dashboard_stats_async(
    weak: slint::Weak<AppWindow>,
    slice: Vec<(f32, f32)>,
    max: f64,
) {
    std::thread::spawn(move || {
        let apps = core::stats::app_stats();
        let conns = core::stats::connections();
        let counters = core::stats::counters();
        let established = conns.iter().filter(|c| c.state == "ESTABLISHED").count();
        let mut top: Vec<core::stats::AppStat> = apps
            .iter()
            .filter(|a| a.established > 0)
            .cloned()
            .collect();
        top.sort_by(|a, b| b.established.cmp(&a.established));
        top.truncate(8);
        let top_rows: Vec<TopAppRow> = top
            .iter()
            .map(|a| TopAppRow {
                pid: a.pid as i32,
                name: a.process.clone().into(),
                path: a.path.clone().into(),
                established: a.established as i32,
                hosts: a.remotes.len() as i32,
            })
            .collect();
        let apps = apps.len();
        let conns_len = conns.len();
        let rx_total = fmt_bytes_compact(counters.rx);
        let tx_total = fmt_bytes_compact(counters.tx);
        let state = match core::firewall::firewall_enabled() {
            core::TweakState::On => "Брандмауэр Windows включён".to_string(),
            core::TweakState::Off => "Брандмауэр Windows выключен".to_string(),
            core::TweakState::Unknown => "Состояние брандмауэра неизвестно".to_string(),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_active_apps(apps.to_string().into());
                ui.set_conn_count(conns_len.to_string().into());
                ui.set_established(established.to_string().into());
                ui.set_rx_total(if rx_total.is_empty() { "0 Б".into() } else { rx_total.into() });
                ui.set_tx_total(if tx_total.is_empty() { "0 Б".into() } else { tx_total.into() });
                ui.set_top_apps(ModelRc::new(VecModel::from(top_rows)));
                ui.set_firewall_state(state.into());
                ui.set_graph_image(render_graph(&slice, max));
            }
        });
    });
}

// ---------- GlassWire-style graph rasterizer ----------

fn graph_theme_colors() -> ([u8; 3], [u8; 3]) {
    match core::settings::load().theme.as_str() {
        "neon" => ([0, 229, 255], [255, 79, 163]),
        "glacier" => ([59, 130, 246], [214, 51, 132]),
        _ => ([91, 140, 255], [230, 95, 168]),
    }
}

fn blend_px(buf: &mut [u8], w: usize, x: usize, y: usize, c: [u8; 3], a: f64) {
    if a <= 0.0 {
        return;
    }
    let i = (y * w + x) * 4;
    if i + 3 >= buf.len() {
        return;
    }
    let sa = a.clamp(0.0, 1.0);
    let da = buf[i + 3] as f64 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return;
    }
    for ch in 0..3 {
        let sc = c[ch] as f64 * sa;
        let dc = buf[i + ch] as f64 * da * (1.0 - sa);
        buf[i + ch] = ((sc + dc) / out_a).min(255.0) as u8;
    }
    buf[i + 3] = (out_a * 255.0) as u8;
}

fn render_graph(slice: &[(f32, f32)], max: f64) -> slint::Image {
    let w: usize = 1200;
    let h: usize = 380;
    let mut px = vec![0u8; w * h * 4];
    let (down_c, up_c) = graph_theme_colors();
    let n = slice.len();
    if n < 2 || max <= 0.0 {
        return slint::Image::default();
    }

    let y_at = |t: f64, which: usize| -> f64 {
        let f = t * (n - 1) as f64;
        let i = f.floor() as usize;
        let frac = f - i as f64;
        let get = |k: usize| -> f64 {
            let s = slice[k.min(n - 1)];
            (if which == 0 { s.0 } else { s.1 }) as f64
        };
        let p0 = get(i.saturating_sub(1));
        let p1 = get(i);
        let p2 = get(i + 1);
        let p3 = get((i + 2).min(n - 1));
        let v = 0.5
            * ((2.0 * p1)
                + (-p0 + p2) * frac
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * frac * frac
                + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * frac * frac * frac);
        let yn = (v / max).clamp(0.0, 1.0);
        24.0 + (1.0 - yn) * (h as f64 - 30.0)
    };

    for (which, color) in [(0usize, down_c), (1usize, up_c)] {
        for x in 0..w {
            let t = x as f64 / (w - 1) as f64;
            let yy = y_at(t, which);
            let mut y = yy.ceil() as usize;
            while y < h {
                let f = 1.0 - (y as f64 - yy) / (h as f64 - yy).max(1.0);
                blend_px(&mut px, w, x, y, color, 0.28 * f * f + 0.015);
                y += 1;
            }
            let yi = yy.round() as i64;
            for dy in -1..=1i64 {
                let yy2 = yi + dy;
                if yy2 >= 0 && (yy2 as usize) < h {
                    blend_px(&mut px, w, x, yy2 as usize, color, if dy == 0 { 0.98 } else { 0.6 });
                }
            }
        }
    }

    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
        &px,
        w as u32,
        h as u32,
    ))
}
