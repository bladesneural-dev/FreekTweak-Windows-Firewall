#![windows_subsystem = "windows"]

#[allow(dead_code)]
#[path = "../../src-tauri/src/core/mod.rs"]
mod core;

#[allow(dead_code)]
#[path = "../../src-tauri/src/popup.rs"]
mod popup;

use core::events::Event;
use core::firewall::AppRule;
use core::monitor::{Connection, NetCounters};
use iced::widget::{button, column, container, row, scrollable, text, text_input, Column, Space};
use iced::{border, Background, Color, Element, Length, Task};

#[derive(Clone, Debug, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Connections,
    Rules,
    Events,
}

#[derive(Clone, Debug)]
enum Msg {
    Tick,
    Navigate(Page),
    Search(String),
    Refresh,
    Rules(Result<Vec<core::firewall::AppRule>, String>),
    Events(Vec<core::events::Event>),
}

struct App {
    page: Page,
    search: String,
    connections: Vec<Connection>,
    counters: NetCounters,
    connections_error: Option<String>,
    rules: Vec<AppRule>,
    rules_error: Option<String>,
    rules_loading: bool,
    events: Vec<Event>,
    events_error: Option<String>,
    events_loading: bool,
}

impl App {
    fn new() -> (Self, Task<Msg>) {
        core::stats::ensure_started();
        (
            Self {
                page: Page::Overview,
                search: String::new(),
                connections: Vec::new(),
                counters: NetCounters::default(),
                connections_error: None,
                rules: Vec::new(),
                rules_error: None,
                rules_loading: true,
                events: Vec::new(),
                events_error: None,
                events_loading: true,
            },
            refresh_data(),
        )
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Tick => {
                match core::monitor::snapshot() {
                    Ok(connections) => {
                        self.connections_error = None;
                        self.connections = connections;
                    }
                    Err(e) => self.connections_error = Some(e.to_string()),
                }
                self.counters = core::monitor::net_counters();
                notification_task()
            }
            Msg::Navigate(page) => {
                self.page = page;
                match page {
                    Page::Rules | Page::Events => refresh_data(),
                    _ => Task::none(),
                }
            }
            Msg::Search(value) => {
                self.search = value;
                Task::none()
            }
            Msg::Refresh => {
                self.rules_loading = true;
                self.events_loading = true;
                refresh_data()
            }
            Msg::Rules(result) => {
                self.rules_loading = false;
                match result {
                    Ok(rules) => {
                        self.rules_error = None;
                        self.rules = rules;
                    }
                    Err(e) => self.rules_error = Some(e),
                }
                Task::none()
            }
            Msg::Events(events) => {
                self.events_loading = false;
                self.events_error = None;
                self.events = events;
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let sidebar = container(
            column![
                text("FreekTweak").size(25).color(MINT),
                text("Сетевой монитор").size(13).color(MUTED),
                Space::new(1, 18),
                nav_button("Обзор", Page::Overview, self.page),
                nav_button("Соединения", Page::Connections, self.page),
                nav_button("Правила", Page::Rules, self.page),
                nav_button("Журнал", Page::Events, self.page),
            ]
            .spacing(8)
            .padding(18),
        )
        .width(225)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(NAVY)),
            ..container::Style::default()
        });

        let content = container(
            column![
                row![
                    text(page_title(self.page)).size(28),
                    Space::new(Length::Fill, 1),
                    button(text("Тест уведомления")).on_press_with(show_test_notification),
                    button(text("Обновить")).on_press(Msg::Refresh),
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
                match self.page {
                    Page::Overview => overview(self),
                    Page::Connections => connections_page(self),
                    Page::Rules => rules_page(self),
                    Page::Events => events_page(self),
                },
            ]
            .spacing(18)
            .padding(24),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(BG)),
            ..container::Style::default()
        });

        row![sidebar, content].into()
    }
}

const NAVY: Color = Color::from_rgb(0.025, 0.055, 0.105);
const BG: Color = Color::from_rgb(0.045, 0.065, 0.105);
const CARD: Color = Color::from_rgb(0.075, 0.105, 0.16);
const CARD_BORDER: Color = Color::from_rgb(0.14, 0.20, 0.29);
const MINT: Color = Color::from_rgb(0.36, 0.91, 0.72);
const TEXT: Color = Color::from_rgb(0.90, 0.94, 0.97);
const MUTED: Color = Color::from_rgb(0.56, 0.66, 0.76);
const ERROR: Color = Color::from_rgb(1.0, 0.42, 0.42);

fn main() -> iced::Result {
    iced::application("FreekTweak", App::update, App::view)
        .subscription(|_| {
            iced::time::every(std::time::Duration::from_secs(2)).map(|_| Msg::Tick)
        })
        .theme(|_| iced::Theme::Dark)
        .default_font(iced::Font::with_name("Segoe UI"))
        .window_size((1120., 740.))
        .run_with(App::new)
}

fn refresh_data() -> Task<Msg> {
    let rules = Task::perform(
        async {
            match tokio::task::spawn_blocking(|| {
                core::firewall::list_rules().map_err(|e| e.to_string())
            })
            .await
            {
                Ok(result) => result,
                Err(e) => Err(format!("rules worker failed: {e}")),
            }
        },
        Msg::Rules,
    );
    let events = Task::perform(
        async {
            tokio::task::spawn_blocking(|| core::events::list(150))
                .await
                .unwrap_or_default()
        },
        Msg::Events,
    );
    Task::batch([rules, events])
}

fn show_test_notification() -> Msg {
    let title = "FreekTweak".to_string();
    let body = "Тестовое уведомление FreekTweak".to_string();
    std::thread::spawn(move || {
        if let Err(e) = popup::show(title, body) {
            eprintln!("popup test failed: {e}");
        }
    });
    Msg::Tick
}

fn notification_task() -> Task<Msg> {
    let settings = core::settings::load();
    let events = core::stats::drain_events();
    if !settings.notifications || events.is_empty() {
        return Task::none();
    }
    let shown: Vec<_> = events
        .into_iter()
        .filter(|e| settings.alerts.get(&e.kind).copied().unwrap_or(false))
        .collect();
    if shown.is_empty() {
        return Task::none();
    }

    let (title, body) = if shown.len() == 1 {
        let e = &shown[0];
        (
            event_title(&e.kind).to_string(),
            event_body(e.process.clone(), e.remote.clone(), e.detail.clone()),
        )
    } else {
        let lines = shown
            .iter()
            .take(4)
            .map(|e| format!("{}: {}", event_title(&e.kind), event_body(e.process.clone(), e.remote.clone(), e.detail.clone())))
            .collect::<Vec<_>>();
        let rest = shown.len().saturating_sub(4);
        (
            format!("Новые события ({})", shown.len()),
            lines.join("\n") + if rest > 0 { format!("\n… ещё {rest}") } else { String::new() }.as_str(),
        )
    };

    Task::perform(
        async move {
            let _ = tokio::task::spawn_blocking(move || popup::show(title, body)).await;
        },
        |_| (),
    )
    .discard()
}

fn event_title(kind: &str) -> &'static str {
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
        _ => "Событие",
    }
}

fn event_body(process: String, remote: String, detail: String) -> String {
    if !detail.is_empty() {
        detail
    } else if !remote.is_empty() {
        format!("{process} → {remote}")
    } else {
        process
    }
}

fn page_title(page: Page) -> &'static str {
    match page {
        Page::Overview => "Обзор",
        Page::Connections => "Соединения",
        Page::Rules => "Правила",
        Page::Events => "Журнал",
    }
}

fn nav_button<'a>(label: &'static str, page: Page, current: Page) -> button::Button<'a, Msg> {
    let selected = page == current;
    button(text(label).color(if selected { NAVY } else { TEXT }))
        .width(Length::Fill)
        .padding([10, 12])
        .on_press(Msg::Navigate(page))
        .style(move |_, status| {
            let bg = if selected {
                MINT
            } else {
                match status {
                    button::Status::Hovered => Color::from_rgb(0.08, 0.13, 0.21),
                    _ => Color::from_rgba(0.0, 0.0, 0.0, 0.0),
                }
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: if selected { NAVY } else { TEXT },
                border: border::rounded(8),
                ..button::Style::default()
            }
        })
}

fn card<'a>(title: &'static str, value: String, note: &'static str) -> container::Container<'a, Msg> {
    container(
        column![
            text(title).size(14).color(MUTED),
            text(value).size(29).color(TEXT),
            text(note).size(12).color(MUTED),
        ]
        .spacing(8),
    )
    .width(Length::FillPortion(1))
    .padding(18)
    .style(|_| container::Style {
        background: Some(Background::Color(CARD)),
        border: border::rounded(12).color(CARD_BORDER).width(1),
        ..container::Style::default()
    })
}

fn panel<'a>(content: impl Into<Element<'a, Msg>>) -> container::Container<'a, Msg> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(16)
        .style(|_| container::Style {
            background: Some(Background::Color(CARD)),
            border: border::rounded(12).color(CARD_BORDER).width(1),
            ..container::Style::default()
        })
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} Б")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} КБ", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} МБ", bytes as f64 / 1024.0 / 1024.0)
    } else {
        format!("{:.2} ГБ", bytes as f64 / 1024.0 / 1024.0 / 1024.0)
    }
}

fn overview(app: &App) -> Element<'_, Msg> {
    let cards = row![
        card(
            "Активные соединения",
            app.connections.len().to_string(),
            "текущий снимок TCP",
        ),
        card(
            "Получено всего",
            fmt_bytes(app.counters.rx),
            "накопительный счётчик интерфейсов",
        ),
        card(
            "Отправлено всего",
            fmt_bytes(app.counters.tx),
            "накопительный счётчик интерфейсов",
        ),
    ]
    .spacing(14);

    let latest: Column<'_, Msg> = if let Some(e) = &app.connections_error {
        column![text(format!("Ошибка чтения соединений: {e}")).color(ERROR)]
    } else if app.connections.is_empty() {
        column![text("Активных соединений нет").color(MUTED)]
    } else {
        app.connections.iter().take(8).fold(
            column![text("Последние соединения").size(18)].spacing(8),
            |col, c| {
                col.push(
                    row![
                        text(c.process.clone()).width(Length::FillPortion(2)),
                        text(c.remote.clone()).width(Length::FillPortion(3)).color(MUTED),
                        text(c.state.clone()).width(Length::FillPortion(1)).color(MUTED),
                    ]
                    .spacing(10),
                )
            },
        )
    };

    column![cards, panel(scrollable(latest).height(Length::Fill))]
        .spacing(16)
        .into()
}

fn table_header<'a>(widths: &[(&'static str, u16)]) -> Element<'a, Msg> {
    let mut r = row![].spacing(10);
    for (label, portion) in widths {
        r = r.push(
            text(*label)
                .size(12)
                .color(MUTED)
                .width(Length::FillPortion(*portion)),
        );
    }
    r.into()
}

fn connections_page(app: &App) -> Element<'_, Msg> {
    let query = app.search.to_lowercase();
    let filtered: Vec<&Connection> = app
        .connections
        .iter()
        .filter(|c| {
            query.is_empty()
                || c.process.to_lowercase().contains(&query)
                || c.local.to_lowercase().contains(&query)
                || c.remote.to_lowercase().contains(&query)
                || c.state.to_lowercase().contains(&query)
                || c.pid.to_string().contains(&query)
        })
        .collect();

    let widths = [( "Процесс", 2), ("PID", 1), ("Локальный", 2), ("Удалённый", 3), ("Состояние", 1)];
    let mut list = column![table_header(&widths)].spacing(7);
    if let Some(e) = &app.connections_error {
        list = list.push(text(format!("Ошибка загрузки: {e}")).color(ERROR));
    } else if filtered.is_empty() {
        list = list.push(text(if app.connections.is_empty() {
            "Соединений нет"
        } else {
            "Ничего не найдено"
        })
        .color(MUTED));
    } else {
        for c in filtered {
            list = list.push(
                row![
                    text(c.process.clone()).width(Length::FillPortion(2)),
                    text(c.pid.to_string()).width(Length::FillPortion(1)).color(MUTED),
                    text(c.local.clone()).width(Length::FillPortion(2)).color(MUTED),
                    text(c.remote.clone()).width(Length::FillPortion(3)),
                    text(c.state.clone()).width(Length::FillPortion(1)).color(MUTED),
                ]
                .spacing(10),
            );
        }
    }

    column![
        text_input("Поиск по процессу, PID или адресу…", &app.search)
            .on_input(Msg::Search)
            .padding(10),
        panel(scrollable(list).height(Length::Fill)),
    ]
    .spacing(14)
    .into()
}

fn rule_direction(rule: &AppRule) -> String {
    match (rule.block_out, rule.block_in) {
        (true, true) => "входящие + исходящие".to_string(),
        (true, false) => "исходящие".to_string(),
        (false, true) => "входящие".to_string(),
        (false, false) => "нет".to_string(),
    }
}

fn rules_page(app: &App) -> Element<'_, Msg> {
    let widths = [( "Имя", 3), ("Направление", 2), ("Удалённый адрес", 2)];
    let mut list = column![table_header(&widths)].spacing(8);
    if app.rules_loading {
        list = list.push(text("Загрузка правил…").color(MUTED));
    } else if let Some(e) = &app.rules_error {
        list = list.push(text(format!("Ошибка загрузки правил: {e}")).color(ERROR));
    } else if app.rules.is_empty() {
        list = list.push(text("Правил FreekTweak нет").color(MUTED));
    } else {
        for rule in &app.rules {
            list = list.push(
                row![
                    column![
                        text(rule.name.clone()),
                        text(rule.path.clone()).size(12).color(MUTED),
                    ]
                    .width(Length::FillPortion(3)),
                    text(rule_direction(rule)).width(Length::FillPortion(2)),
                    text(rule.remote_ip.clone().unwrap_or_else(|| "любой".to_string()))
                        .width(Length::FillPortion(2))
                        .color(MUTED),
                ]
                .spacing(10),
            );
        }
    }
    panel(scrollable(list).height(Length::Fill)).into()
}

fn format_ts(ts: u64) -> String {
    // Compact UTC timestamp without pulling in a date dependency.
    let secs = ts % 86_400;
    format!(
        "{:02}:{:02}:{:02} UTC",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

fn events_page(app: &App) -> Element<'_, Msg> {
    let widths = [( "Время", 1), ("Процесс", 2), ("Тип", 2), ("Детали", 4)];
    let mut list = column![table_header(&widths)].spacing(8);
    if app.events_loading {
        list = list.push(text("Загрузка журнала…").color(MUTED));
    } else if let Some(e) = &app.events_error {
        list = list.push(text(format!("Ошибка журнала: {e}")).color(ERROR));
    } else if app.events.is_empty() {
        list = list.push(text("Журнал пуст").color(MUTED));
    } else {
        for event in app.events.iter().take(150) {
            let detail = if !event.detail.is_empty() {
                event.detail.clone()
            } else if !event.remote.is_empty() {
                event.remote.clone()
            } else {
                "—".to_string()
            };
            list = list.push(
                row![
                    text(format_ts(event.ts)).width(Length::FillPortion(1)).color(MUTED),
                    text(if event.process.is_empty() { "—" } else { &event.process })
                        .width(Length::FillPortion(2)),
                    text(event_title(&event.kind)).width(Length::FillPortion(2)).color(MUTED),
                    text(detail).width(Length::FillPortion(4)),
                ]
                .spacing(10),
            );
        }
    }
    panel(scrollable(list).height(Length::Fill)).into()
}
