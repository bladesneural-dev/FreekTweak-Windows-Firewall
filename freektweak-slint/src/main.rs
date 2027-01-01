#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;

use bridge::PendingAction;
use freektweak_core as core;
use slint::{Timer, TimerMode};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

fn format_bytes_rate(bytes_per_sec: u64) -> String {
    const UNITS: &[&str] = &["Б", "КБ", "МБ", "ГБ"];
    let mut value = bytes_per_sec as f64;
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

fn show_confirm(
    ui: &AppWindow,
    pending: &Rc<RefCell<Option<PendingAction>>>,
    action: PendingAction,
    title: &str,
    message: &str,
    button: &str,
) {
    *pending.borrow_mut() = Some(action);
    ui.set_confirm_title(title.into());
    ui.set_confirm_message(message.into());
    ui.set_confirm_button(button.into());
    ui.set_confirm_visible(true);
}

fn load_tray_icon() -> Option<tray_icon::Icon> {
    let bytes = include_bytes!("../ui/icon.png");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    tray_icon::Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

fn setup_tray(ui: &AppWindow) -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    use tray_icon::menu::CheckMenuItem;

    let menu = Menu::new();
    let open_item = MenuItem::new("Открыть FreekTweak", true, None);
    let quiet_item = CheckMenuItem::new(
        "Режим тишины",
        true,
        core::settings::load().quiet_mode,
        None,
    );
    let quit_item = MenuItem::new("Выход", true, None);
    let open_id = open_item.id().clone();
    let quiet_id = quiet_item.id().clone();
    let quit_id = quit_item.id().clone();
    menu.append(&open_item).ok()?;
    menu.append(&quiet_item).ok()?;
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    menu.append(&quit_item).ok()?;
    crate::bridge::register_tray_quiet(quiet_item);

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("FreekTweak — мониторинг сети")
        .with_icon(load_tray_icon()?)
        .build()
        .ok()?;

    let weak = ui.as_weak();
    MenuEvent::set_event_handler(Some(Box::new(move |event: MenuEvent| {
        if *event.id() == open_id {
            let weak = weak.clone();
            let _ = weak.upgrade_in_event_loop(|ui| {
                let _ = ui.window().show();
            });
        } else if *event.id() == quiet_id {
            let mut st = core::settings::load();
            st.quiet_mode = !st.quiet_mode;
            core::settings::save(&st);
            crate::bridge::sync_tray_quiet();
        } else if *event.id() == quit_id {
            let _ = slint::quit_event_loop();
        }
    })));

    let weak = ui.as_weak();
    TrayIconEvent::set_event_handler(Some(Box::new(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let weak = weak.clone();
            let _ = weak.upgrade_in_event_loop(|ui| {
                let _ = ui.window().show();
            });
        }
    })));

    Some(tray)
}

fn main() -> Result<(), slint::PlatformError> {
    // Hidden SYSTEM-helper mode — separate short-lived process, must run
    // before the single-instance lock.
    if core::cli::maybe_run() {
        return Ok(());
    }
    if !core::single::acquire() {
        return Ok(());
    }
    core::settings::migrate_autostart_once();
    core::stats::ensure_started();
    core::watch::ensure_started();

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let ui = AppWindow::new()?;
    ui.window().set_size(slint::LogicalSize::new(780.0, 540.0));
    let expanded = Rc::new(RefCell::new(HashSet::<String>::new()));
    let pending = Rc::new(RefCell::new(None::<PendingAction>));

    bridge::apply_theme(&ui, &core::settings::load().theme);

    if let Ok(page) = std::env::var("FT_START_PAGE") {
        if let Ok(n) = page.parse::<i32>() {
            ui.set_page(n);
        }
    }
    if let Ok(sub) = std::env::var("FT_DASH_SUB") {
        if let Ok(n) = sub.parse::<i32>() {
            ui.set_graph_sub(n);
        }
    }

    if std::env::var("FT_TEST_CONFIRM").is_ok() {
        ui.set_confirm_title("Очистить журнал событий?".into());
        ui.set_confirm_message(
            "Все записи журнала будут удалены. История программ в разделе файрвола сохранится.".into(),
        );
        ui.set_confirm_button("Очистить".into());
        ui.set_confirm_visible(true);
    }

    {
        let weak = ui.as_weak();
        ui.on_navigate(move |page| {
            if let Some(ui) = weak.upgrade() {
                ui.set_page(page);
                match page {
                    3 => bridge::refresh_protect_async(ui.as_weak()),
                    4 => bridge::refresh_debugger_async(ui.as_weak()),
                    6 => bridge::refresh_settings_async(ui.as_weak()),
                    _ => {}
                }
            }
        });
    }

    {
        let weak = ui.as_weak();
        let expanded = expanded.clone();
        ui.on_toggle_conn(move |key| {
            let key = key.to_string();
            {
                let mut set = expanded.borrow_mut();
                if !set.remove(&key) {
                    set.insert(key);
                }
            }
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_ui_async(
                    ui.as_weak(),
                    ui.get_conn_filter().to_string(),
                    ui.get_fw_filter().to_string(),
                    ui.get_event_filter().to_string(),
                    expanded.borrow().clone(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_block_app(move |path| {
            let path = path.to_string();
            if let Some(ui) = weak.upgrade() {
                if path.replace('/', "\\").eq_ignore_ascii_case("system") {
                    show_confirm(
                        &ui,
                        &pending,
                        PendingAction::BlockApp(path),
                        "Заблокировать System?",
                        "System — это ключевой системный процесс Windows. Блокировка может нарушить сетевые службы, обновления и работу локальной сети.",
                        "Заблокировать",
                    );
                } else {
                    bridge::perform_block(path);
                }
            }
        });
    }

    ui.on_unblock_app(move |path| {
        bridge::perform_unblock(path.to_string());
    });

    ui.on_block_endpoint(move |path, remote| {
        bridge::perform_block_endpoint(path.to_string(), remote.to_string());
    });

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_toggle_firewall(move || {
            if let Some(ui) = weak.upgrade() {
                show_confirm(
                    &ui,
                    &pending,
                    PendingAction::ToggleFirewall,
                    "Изменить состояние брандмауэра?",
                    "Брандмауэр Windows будет включён или выключен для текущих сетевых профилей.",
                    "Применить",
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_clear_rules(move || {
            if let Some(ui) = weak.upgrade() {
                show_confirm(
                    &ui,
                    &pending,
                    PendingAction::ClearRules,
                    "Удалить все правила FreekTweak?",
                    "Будут удалены только правила, созданные FreekTweak. Системные и пользовательские правила Windows не изменятся.",
                    "Удалить правила",
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_clear_events(move || {
            if let Some(ui) = weak.upgrade() {
                show_confirm(
                    &ui,
                    &pending,
                    PendingAction::ClearEvents,
                    "Очистить журнал событий?",
                    "Все записи журнала будут удалены. История программ в разделе файрвола сохранится.",
                    "Очистить",
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_confirm_accept(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_confirm_visible(false);
            }
            if let Some(action) = pending.borrow_mut().take() {
                bridge::perform_pending(action);
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_confirm_cancel(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_confirm_visible(false);
            }
            pending.borrow_mut().take();
        });
    }

    {
        let weak = ui.as_weak();
        let expanded = expanded.clone();
        ui.on_toggle_mute(move |path, process| {
            bridge::toggle_mute(process.to_string(), path.to_string());
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_ui_async(
                    ui.as_weak(),
                    ui.get_conn_filter().to_string(),
                    ui.get_fw_filter().to_string(),
                    ui.get_event_filter().to_string(),
                    expanded.borrow().clone(),
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let expanded = expanded.clone();
        ui.on_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_ui_async(
                    ui.as_weak(),
                    ui.get_conn_filter().to_string(),
                    ui.get_fw_filter().to_string(),
                    ui.get_event_filter().to_string(),
                    expanded.borrow().clone(),
                );
            }
        });
    }

    // ---------- debugger ----------

    ui.on_dbg_start(move |index| {
        bridge::perform_dbg_start(bridge::dbg_pid_at(index));
    });

    ui.on_dbg_stop(move || {
        bridge::perform_dbg_stop();
    });

    ui.on_dbg_clear(move || {
        bridge::perform_dbg_clear();
    });

    // ---------- protect ----------

    ui.on_privacy_toggle(move |id, on| {
        bridge::perform_privacy_toggle(id.to_string(), on);
    });

    ui.on_privacy_apply_all(move || {
        bridge::perform_privacy_apply_all();
    });

    ui.on_cleaner_scan(move || {
        bridge::perform_cleaner_scan();
    });

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_cleaner_fix(move || {
            if let Some(ui) = weak.upgrade() {
                show_confirm(
                    &ui,
                    &pending,
                    PendingAction::CleanerFix,
                    "Исправить все найденные записи?",
                    "Из реестра будут удалены битые записи. Перед этим создаётся резервная копия, но рекомендуется также точка восстановления системы.",
                    "Исправить",
                );
            }
        });
    }

    ui.on_autorun_set(move |id, on| {
        bridge::perform_autorun_set(id.to_string(), on);
    });

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_autorun_delete(move |id| {
            let id = id.to_string();
            if let Some(ui) = weak.upgrade() {
                show_confirm(
                    &ui,
                    &pending,
                    PendingAction::AutorunDelete(id),
                    "Удалить запись автозапуска?",
                    "Запись будет удалена. Копия команды сохраняется в autorun-trash и может быть восстановлена вручную.",
                    "Удалить",
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_updates_apply(move |block| {
            if let Some(ui) = weak.upgrade() {
                let (title, message) = if block {
                    (
                        "Заблокировать обновления Windows?",
                        "Службы и задачи Windows Update будут отключены. Система перестанет получать обновления, включая обновления безопасности. Действие обратимо.",
                    )
                } else {
                    (
                        "Разблокировать обновления Windows?",
                        "Службы и задачи Windows Update будут возвращены в состояние по умолчанию.",
                    )
                };
                show_confirm(&ui, &pending, PendingAction::UpdatesApply(block), title, message, "Применить");
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_defender_apply(move |disable| {
            if let Some(ui) = weak.upgrade() {
                let (title, message) = if disable {
                    (
                        "Отключить Windows Defender?",
                        "Встроенный антивирус будет отключён через политики и службы. Система останется без защиты в реальном времени. Требуется перезагрузка. Действие обратимо.",
                    )
                } else {
                    (
                        "Включить Windows Defender?",
                        "Политики отключения будут удалены, службы антивируса возвращены. Требуется перезагрузка.",
                    )
                };
                show_confirm(&ui, &pending, PendingAction::DefenderApply(disable), title, message, "Применить");
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_hosts_apply(move || {
            if let Some(ui) = weak.upgrade() {
                let cats = (
                    ui.get_hosts_telemetry(),
                    ui.get_hosts_ads(),
                    ui.get_hosts_trackers(),
                    ui.get_hosts_aggressive(),
                );
                if cats.3 {
                    show_confirm(
                        &ui,
                        &pending,
                        PendingAction::HostsApply(cats.0, cats.1, cats.2, cats.3),
                        "Применить агрессивный список?",
                        "Агрессивный список блокирует домены, нужные для входа в аккаунт Microsoft, Xbox и некоторых служб Windows. Применять только осознанно.",
                        "Применить",
                    );
                } else {
                    bridge::perform_hosts_apply(cats.0, cats.1, cats.2, cats.3);
                }
            }
        });
    }

    ui.on_hosts_restore(move || {
        bridge::perform_hosts_restore();
    });

    {
        let weak = ui.as_weak();
        ui.on_telproc_block_all(move || {
            if let Some(ui) = weak.upgrade() {
                bridge::perform_telproc_block_all(ui.as_weak());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_bypass_install(move || {
            if let Some(ui) = weak.upgrade() {
                bridge::perform_bypass_install(ui.as_weak());
            }
        });
    }

    ui.on_bypass_open_dir(move || {
        bridge::perform_bypass_open_dir();
    });

    ui.on_bypass_stop(move || {
        bridge::perform_bypass_stop();
    });

    ui.on_bypass_zapret_start(move |bat| {
        bridge::perform_bypass_zapret(bat.to_string());
    });

    ui.on_bypass_byedpi_start(move |args| {
        bridge::perform_bypass_byedpi(args.to_string());
    });

    ui.on_bypass_proxy_set(move |on| {
        bridge::perform_bypass_proxy(on);
    });

    {
        let weak = ui.as_weak();
        ui.on_protect_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_protect_async(ui.as_weak());
            }
        });
    }

    // ---------- settings ----------

    {
        let weak = ui.as_weak();
        ui.on_set_option(move |key, value| {
            let key = key.to_string();
            bridge::perform_set_option(key.clone(), value);
            if let Some(ui) = weak.upgrade() {
                if let Some(theme) = key.strip_prefix("theme:") {
                    bridge::apply_theme(&ui, theme);
                }
                bridge::refresh_settings_async(ui.as_weak());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_alert_toggle(move |id, on| {
            bridge::perform_alert_toggle(id.to_string(), on);
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_settings_async(ui.as_weak());
            }
        });
    }

    ui.on_test_notification(move || {
        bridge::test_notification();
    });

    {
        let weak = ui.as_weak();
        ui.on_unmute(move |key| {
            bridge::perform_unmute(key.to_string());
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_settings_async(ui.as_weak());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_add_muted(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("Исполняемые файлы", &["exe"])
                .pick_file();
            if let Some(path) = picked {
                if let Some(s) = path.to_str() {
                    bridge::perform_add_muted(s.to_string());
                }
            }
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_settings_async(ui.as_weak());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_update_check_now(move || {
            if let Some(ui) = weak.upgrade() {
                bridge::perform_update_check(ui.as_weak());
            }
        });
    }

    {
        let weak = ui.as_weak();
        let pending = pending.clone();
        ui.on_update_install(move || {
            if let Some(ui) = weak.upgrade() {
                show_confirm(
                    &ui,
                    &pending,
                    PendingAction::UpdateInstall,
                    "Установить обновление?",
                    "Будет скачан и запущен установщик новой версии FreekTweak. Текущее окно может закрыться.",
                    "Установить",
                );
            }
        });
    }

    ui.on_create_restore_point(move || {
        bridge::perform_restore_point();
    });

    // ---------- connection web (Паутина) ----------

    {
        let weak = ui.as_weak();
        ui.on_open_web(move |pid, name, path| {
            bridge::open_web_async(weak.clone(), pid, name.to_string(), path.to_string());
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_web_close(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_web_visible(false);
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_web_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                bridge::refresh_web_async(
                    weak.clone(),
                    ui.get_web_filter().to_string(),
                    ui.get_web_selected_ip().to_string(),
                    false,
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_web_set_filter(move |filter| {
            if let Some(ui) = weak.upgrade() {
                let f = filter.to_string();
                ui.set_web_filter(filter);
                bridge::web_apply_cached(&ui, &f, &ui.get_web_selected_ip().to_string());
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_web_select_node(move |ip| {
            if let Some(ui) = weak.upgrade() {
                let ip_s = ip.to_string();
                bridge::web_apply_cached(&ui, &ui.get_web_filter().to_string(), &ip_s);
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_web_toggle_app_block(move || {
            if let Some(ui) = weak.upgrade() {
                let path = ui.get_web_app_path().to_string();
                let blocked = ui.get_web_app_blocked();
                if blocked {
                    bridge::perform_unblock(path);
                } else {
                    bridge::perform_block(path);
                }
                bridge::refresh_web_async(
                    weak.clone(),
                    ui.get_web_filter().to_string(),
                    ui.get_web_selected_ip().to_string(),
                    false,
                );
            }
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_web_toggle_node_block(move |ip| {
            bridge::perform_web_toggle_node(weak.clone(), ip.to_string());
        });
    }

    if std::env::var("FT_TEST_WEB").is_ok() {
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            let conns = core::stats::connections();
            if let Some(c) = conns.into_iter().find(|c| !c.process.is_empty()) {
                bridge::open_web_async(weak, c.pid as i32, c.process, c.path);
            }
        });
    }

    // ---------- close / tray ----------

    let tray = setup_tray(&ui);
    let tray_present = tray.is_some();

    {
        ui.window().on_close_requested(move || {
            if tray_present && core::settings::load().minimize_to_tray {
                slint::CloseRequestResponse::HideWindow
            } else {
                let _ = slint::quit_event_loop();
                slint::CloseRequestResponse::HideWindow
            }
        });
    }

    // ---------- initial data ----------

    bridge::refresh_ui_async(
        ui.as_weak(),
        String::new(),
        String::new(),
        String::new(),
        expanded.borrow().clone(),
    );
    bridge::refresh_protect_async(ui.as_weak());
    bridge::refresh_debugger_async(ui.as_weak());
    bridge::refresh_settings_async(ui.as_weak());

    let timer = Timer::default();
    {
        let weak = ui.as_weak();
        let expanded = expanded.clone();
        let mut last: Option<core::stats::Counters> = None;
        let mut samples: VecDeque<(f32, f32)> = VecDeque::with_capacity(300);
        timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(ui) = weak.upgrade() else { return };

            let counters = core::stats::counters();
            let prev = last.unwrap_or(counters);
            let rx = counters.rx.saturating_sub(prev.rx);
            let tx = counters.tx.saturating_sub(prev.tx);
            last = Some(counters);

            if samples.len() >= 300 {
                samples.pop_front();
            }
            samples.push_back((rx as f32, tx as f32));

            let window = match ui.get_graph_range() {
                0 => 300usize,
                1 => 60,
                _ => 10,
            };
            let skip = samples.len().saturating_sub(window);
            let slice: Vec<(f32, f32)> = samples.iter().skip(skip).cloned().collect();
            let mut max = 1024f64;
            for &(d, u) in &slice {
                max = max.max(d as f64).max(u as f64);
            }
            max *= 1.15;
            ui.set_rx_rate(format_bytes_rate(rx).into());
            ui.set_tx_rate(format_bytes_rate(tx).into());
            ui.set_graph_scale(format!("≈ {}", format_bytes_rate((max / 1.15) as u64)).into());
            bridge::refresh_dashboard_stats_async(weak.clone(), slice, max);

            bridge::refresh_ui_async(
                ui.as_weak(),
                ui.get_conn_filter().to_string(),
                ui.get_fw_filter().to_string(),
                ui.get_event_filter().to_string(),
                expanded.borrow().clone(),
            );
            match ui.get_page() {
                3 => bridge::refresh_protect_async(ui.as_weak()),
                4 => bridge::refresh_debugger_async(ui.as_weak()),
                6 => bridge::refresh_settings_async(ui.as_weak()),
                _ => {}
            }
            bridge::drain_notifications();
        });
    }

    if !start_minimized || !tray_present {
        ui.show()?;
    }
    let result = slint::run_event_loop_until_quit();
    drop(tray);
    result
}
