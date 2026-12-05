<div align="center">

<img src="src-tauri/icons/icon.png" width="128" height="128" alt="FreekTweak logo">

# FreekTweak

**Firewall · Privacy · DPI-bypass — all in one Windows app**

Файрвол, монитор соединений, твикер приватности, блокировщик обновлений и обход DPI
в одном лёгком приложении для Windows 10/11.

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-22d3ee)
![Stack](https://img.shields.io/badge/stack-Tauri%202%20%2B%20Rust-9a6bff)
![Release](https://img.shields.io/badge/release-v1.0.0-41e0a0)
![UI](https://img.shields.io/badge/UI-RU%20%2F%20EN%20%C2%B7%203%20themes-5b8cff)

Русский и английский интерфейс · три темы оформления · работает без драйвера ядра

</div>

---

## ✨ Возможности

| Модуль | Что делает |
|---|---|
| **📊 График** | Живой график трафика в стиле GlassWire: загрузка/выгрузка в реальном времени, окна просмотра 1 м – 24 ч, навигационный миниграфик, статистика и соединения по приложениям. |
| **🛡️ Брандмауэр** | Блокировка программ в обе стороны через движок Windows Firewall (WFP). Иконки exe, один клик — и приложение офлайн. Свои правила помечены и снимаются одной кнопкой. |
| **👁 Монитор** | Все соединения каждого процесса — карточки с настоящими иконками exe, направление ↑↓, TCP/UDP, состояние, reverse-DNS имена хостов, метки Blocked / Listener / LAN / DNS. Поиск и «Блок» прямо из списка. |
| **🔒 Защита** | ~16 твиков приватности: телеметрия, рекламный ID, Copilot/Recall, поиск с рекламой, «карандаш» ввода. Каждый переключатель читает **реальное** состояние системы и откатывается. |
| **⏸ Обновления** | Блокировка Windows Update (службы + политики + задачи) в духе Windows Update Blocker. Полностью обратимо. |
| **🛡️ Defender** | Отключение Windows Defender (политики + службы + драйверы + задачи), как в defender-control / windows-defender-remover. Обратимо; Tamper Protection выключается вручную. |
| **🌐 Обход DPI** | zapret (все стратегии zapret-discord-youtube, включая `winws2.exe` из v2.x) и ByeDPI (прокси на 127.0.0.1:1080). Скачивание одной кнопкой в `tools\`. |
| **⤓ Дебаггер** | Перехват пакетов: WinDivert, если есть (приходит с zapret), иначе встроенный raw-сокет `SIO_RCVALL`. Host/SNI/DNS-парсинг, привязка пакетов к PID. |
| **🧾 События** | Журнал «что, куда, когда»: новые соединения, блокировки, изменения системы. Хранится в файле между запусками, с поиском и фильтрами. |
| **🎨 Темы** | Obsidian · Neon · Glacier — переключение на лету, запоминается. |
| **⚙️ Прочее** | Трей (ПКМ = меню, ЛКМ = окно), единственный экземпляр, автозапуск, сворачивание в трей, точка восстановления одной кнопкой. |

---

## 📦 Установка

Скачайте **`FreekTweak_1.0.0_x64-setup.exe`** из раздела [Releases](../../releases) и установите — WebView2 встроен в установщик, интернет не нужен.

Приложение запрашивает **права администратора** (UAC) — без них файрвол, службы и политики не работают.

> Всё остальное — из коробки Windows: файрвол через WFP, службы, задачи, hosts, реестр. Для обхода DPI нужны бинарники zapret/ByeDPI — кнопка «Скачать» на вкладке «Обход» (интернет один раз) или вручную в `tools\`.

---

## 🔧 Как это устроено

- **Ядро**: Rust + Tauri 2, user-mode только — никакого драйвера ядра и его подписи.
- **Файрвол**: `netsh advfirewall` поверх WFP; свои правила хранятся в `rules.json`.
- **Сеть**: нативные `iphlpapi` (`GetExtendedTcpTable/UdpTable`, `GetIfTable`) + Toolhelp32 — без `netstat`/PowerShell в цикле.
- **Иконки процессов**: `SHGetFileInfoW` → DIB → собственный PNG-кодировщик → data-URL с кэшем.
- **Журнал**: JSONL в `%ProgramData%\FreekTweak\events.jsonl`, ротация, обратный DNS с кэшем.
- **Фронтенд**: статический HTML/CSS/JS — **без Node**, строгий CSP (`default-src 'self'`).
- **Откат**: каждое изменение обратимо; кнопка точки восстановления в шапке.

---

## 🏗 Сборка

Нужен только **[Rust](https://rustup.rs)** — Node не требуется.

```bat
build.bat
```

Результат:
- `src-tauri\target\release\FreekTweak.exe` — портабельный exe
- `src-tauri\target\release\bundle\nsis\FreekTweak_1.0.0_x64-setup.exe` — установщик

### Структура

```
src/                    фронтенд (index.html, app.js, style.css, локали ru/en)
src-tauri/
  src/main.rs           ~35 Tauri-команд, трей, single-instance
  src/core/             firewall, monitor, privacy, defender, bypass,
                        debugger, events, stats, icons, rdns, settings…
  icons/                иконка приложения (ico + png)
  tauri.conf.json       конфиг (productName, identifier, бандл)
tools/                  бинарники zapret/ByeDPI (скачиваются из приложения)
```

---

## ⚠️ Замечания

- Windows 10/11, x64. Требуется запуск от администратора.
- zapret не работает из путей с кириллицей — держите `tools\` в пути латиницей.
- Отключение Defender временное до перезагрузки при включённой Tamper Protection — выключите её вручную для постоянного эффекта.
- Журнал событий очищается кнопкой или авто-ротацией (~1500 последних записей).
