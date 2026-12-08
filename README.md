<div align="center">

<img src="src-tauri/icons/icon.png" width="128" height="128" alt="FreekTweak logo">

# FreekTweak

**Firewall · Privacy · DPI-bypass — Windows, macOS and Android**

Кроссплатформенный набор FreekTweak: полноценный desktop-клиент для Windows,
порт для macOS и отдельное нативное Android-приложение с локальным VPN-файрволом.

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20%C2%B7%20macOS%20%C2%B7%20Android%2010%2B-22d3ee)
![Stack](https://img.shields.io/badge/stack-Tauri%202%20%2B%20Rust%20%2B%20Android%20NDK-9a6bff)
![Release](https://img.shields.io/badge/release-v1.0.1-41e0a0)
![UI](https://img.shields.io/badge/UI-RU%20%2F%20EN%20%C2%B7%203%20themes-5b8cff)

Windows-версия работает без драйвера ядра · Android-версия не отправляет трафик на внешний VPN-сервер

</div>

---

## 🧩 Платформы

| Каталог | Платформа | Что внутри |
|---|---|---|
| `src/` + `src-tauri/` | Windows 10/11 | Полная desktop-версия: firewall, монитор, privacy-твики, hosts, DPI bypass, журнал, GeoIP, паутина соединений. |
| `freektweak-mac/` | macOS | Отдельный Tauri-порт desktop-версии. Собирается на macOS через `freektweak-mac/build.sh`. |
| `freektweak-android/` | Android 10+ | Нативное приложение FreekTweak: локальный VPN-файрвол, per-app правила, DNS-фильтры, аудит разрешений и журнал трафика. |

Ниже описан полный функционал Windows-версии. Android-версия намеренно отличается: вместо Windows/macOS-системных твиков она использует мобильную модель `VpnService` и локальную атрибуцию трафика по приложениям.

## ✨ Возможности Windows-версии

| Модуль | Что делает |
|---|---|
| **📊 График** | Живой график трафика в стиле GlassWire: загрузка/выгрузка в реальном времени, окна просмотра 1 м – 24 ч, навигационный миниграфик, статистика и соединения по приложениям. |
| **🛡️ Брандмауэр** | Блокировка программ в обе стороны через движок Windows Firewall (WFP). Иконки exe, один клик — и приложение офлайн. Свои правила помечены и снимаются одной кнопкой. |
| **👁 Монитор** | Все соединения каждого процесса — карточки с настоящими иконками exe, направление ↑↓, TCP/UDP, состояние, reverse-DNS имена хостов, флаги стран (офлайн GeoIP + опциональный онлайн-lookup), метки Blocked / Listener / LAN / DNS. Поиск и «Блок» прямо из списка. |
| **🕸 Паутина** | Клик по уведомлению/событию/процессу открывает интерактивный орбитальный граф «приложение ↔ удалённые адреса»: зум/пан, анимированные потоки, фильтры по статусу и странам, SNI/DNS-хосты, панель деталей и инстант-блок всего приложения или одного адреса (`remoteip`-правило файрвола). Доступна из монитора, статистики, брандмауэра, журнала и дебаггера. |
| **🔒 Защита** | ~16 твиков приватности: телеметрия, рекламный ID, Copilot/Recall, поиск с рекламой, «карандаш» ввода. Каждый переключатель читает **реальное** состояние системы и откатывается. |
| **🧹 Чистка** | Очистка реестра в духе Wise Registry Cleaner / CCleaner: поиск «мёртвых» записей по 9 категориям, .reg-бэкап перед исправлением, откат импортом бэкапа. |
| **⇥ Автозапуск** | Все точки старта (Run/RunOnce в HKCU+HKLM включая 32-битный вид, обе папки «Автозагрузка») — с иконками exe, описанием и издателем из версии файла. Отключение паркует запись в хранилище — включение возвращает её назад; удаление оставляет «надгробие» в autorun-trash. |
| **🚩 GeoIP** | Локальная база IPv4→страна (`geoip4.bin`, ~1.7 МБ, бинарный поиск за O(log N)) — векторные SVG-флаги с локализованными названиями стран во всех списках. Опциональный онлайн-lookup `ip-api.com` для неизвестных адресов — тумблером в настройках (выкл по умолчанию). |
| **👁 Наблюдение** | Фоновый вотчер: изменения hosts, DNS/прокси/файрвола, автозапуска, планировщика задач, ключевых значений реестра и устройств в LAN (ARP). Свои же правки отфильтровываются — ловится только чужая активность. |
| **🔔 Уведомления** | GlassWire-стиль тосты + нативные уведомления Windows: новое приложение в сети, новое соединение, изменение системы, новое устройство, новый релиз. Каждый тип отключается в настройках. |
| **⬆ Автообновление** | Проверка релизов GitHub (раз в час или кнопкой) → уведомление → скачивание и запуск установщика прямо из приложения. Репозиторий вшит в сборку (`UPDATE_REPO` в `core/updater.rs`). |
| **🚫 Hosts** | Блокировка телеметрии/рекламы/трекеров через hosts (списки вкомпилированы, ~590 доменов). Отдельная «агрессивная» кнопка с предупреждением — логин Microsoft, NCSI, WNS, Xbox, лицензии. |
| **⏸ Обновления** | Блокировка Windows Update (службы + политики + задачи) в духе Windows Update Blocker. Полностью обратимо. |
| **🛡️ Defender** | Отключение Windows Defender (политики + службы + драйверы + задачи), как в defender-control / windows-defender-remover. Обратимо; Tamper Protection выключается вручную. |
| **🌐 Обход DPI** | zapret (все стратегии zapret-discord-youtube, включая `winws2.exe` из v2.x) и ByeDPI (прокси на 127.0.0.1:1080). Скачивание одной кнопкой в `tools\`. |
| **⤓ Дебаггер** | Перехват пакетов: WinDivert, если есть (приходит с zapret), иначе встроенный raw-сокет `SIO_RCVALL`. Host/SNI/DNS-парсинг, привязка пакетов к PID. |
| **🧾 События** | Журнал «что, куда, когда»: новые соединения, блокировки, изменения системы. Хранится в файле между запусками, с поиском и фильтрами. |
| **🎨 Темы** | Obsidian · Neon · Glacier — переключение на лету, запоминается. |
| **⚙️ Прочее** | Трей (ПКМ = меню, ЛКМ = окно), единственный экземпляр, автозапуск, сворачивание в трей, точка восстановления одной кнопкой. |

---

## 🆕 Что нового в 1.0.1

- **Интерактивная «Паутина соединений»** — орбитальный граф по каждой программе: зум/пан, анимированные потоки, фильтры по статусу и странам, панель деталей с SNI/портами и мгновенной блокировкой всего приложения или одного адреса. Открывается из монитора, статистики, брандмауэра, журнала и дебаггера.
- **Локальная GeoIP-база** — вшитая `geoip4.bin` (~1.7 МБ): страна по IPv4 без сети, SVG-флаги с локализованными названиями во всех списках. Онлайн-уточнение через ip-api.com — только по тумблеру.
- **Векторный UI** — все иконки интерфейса переведены на единый SVG-набор, три темы (Obsidian / Neon / Glacier) доведены до всех компонентов, адаптивная вёрстка до 740px.
- **Самообновление** — проверка GitHub-релизов раз в день + уведомление (выключаемое по умолчанию) + установка из приложения.
- **Наблюдение и автозапуск** — вотчер системных изменений, редактор автозапуска с описанием/издателем, вкладка устройств LAN.
- **Чистка реестра**, расширенные hosts-списки и «агрессивный» режим блокировки с предупреждением.

---

## 📦 Установка

### Windows

Скачайте **`FreekTweak_1.0.1_x64-setup.exe`** из раздела [Releases](../../releases) и установите — WebView2 встроен в установщик, интернет не нужен.

Приложение запрашивает **права администратора** (UAC) — без них файрвол, службы и политики не работают.

> Всё остальное — из коробки Windows: файрвол через WFP, службы, задачи, hosts, реестр. Для обхода DPI нужны бинарники zapret/ByeDPI — кнопка «Скачать» на вкладке «Обход» (интернет один раз) или вручную в `tools\`.

### Android

Установите universal или ABI-specific APK из релиза/каталога `freektweak-android/dist/`:

- `app-universal-release.apk` — один APK для всех поддерживаемых архитектур;
- `app-arm64-v8a-release.apk` — большинство современных телефонов;
- `app-armeabi-v7a-release.apk`, `app-x86-release.apk`, `app-x86_64-release.apk` — старые ARM и x86 устройства/эмуляторы.

При первом запуске Android покажет системный запрос на разрешение VPN. Трафик не уходит на внешний сервер: локальный SOCKS relay работает внутри приложения на `127.0.0.1`, а исходящие сокеты проходят через `VpnService.protect()`.

### macOS

macOS-версия собирается только на macOS:

```sh
cd freektweak-mac
./build.sh
```

---

## 🔧 Как это устроено

- **Ядро**: Rust + Tauri 2, user-mode только — никакого драйвера ядра и его подписи.
- **Файрвол**: `netsh advfirewall` поверх WFP; свои правила хранятся в `rules.json`.
- **Сеть**: нативные `iphlpapi` (`GetExtendedTcpTable/UdpTable`, `GetIfTable`) + Toolhelp32 — без `netstat`/PowerShell в цикле.
- **Иконки процессов**: `SHGetFileInfoW` → DIB → собственный PNG-кодировщик → data-URL с кэшем.
- **Журнал**: JSONL в `%ProgramData%\FreekTweak\events.jsonl`, ротация, обратный DNS с кэшем.
- **GeoIP**: `include_bytes!` — компактная база делегирований RIR/провайдеров (start_ip,end_ip,cc), поиск бинарный; страны рисуются SVG-флагами без сетевых запросов.
- **Фронтенд**: статический HTML/CSS/JS (ES-модули `app.js` + `web.js` + `icons.js`) — **без Node**, строгий CSP (`default-src 'self'`).
- **Без телеметрии**: приложение ничего не отправляет разработчику — вообще нет аналитики, метрик или отчётов об ошибках. Внешние запросы всего два и оба под контролем пользователя: проверка релиза на GitHub (авто-раз в день, отключается тумблером) и опциональный GeoIP-lookup ip-api.com (выключен по умолчанию).
- **Откат**: каждое изменение обратимо; кнопка точки восстановления в шапке.

---

## 🏗 Сборка

На Windows используется единый интерактивный launcher:

```bat
build.bat
```

Можно выбрать цель без меню и сразу указать версию:

```bat
build.bat windows 1.1.0
build.bat android 1.1.0
build.bat macos 1.1.0
build.bat all 1.1.0
```

Если версию не указывать, используется текущая версия из конфигов. При указании `X.Y.Z` она синхронно записывается в Windows/macOS Tauri-конфиги и Android `versionName`. Android `versionCode` вычисляется детерминированно:

```text
major * 10000 + minor * 100 + patch
```

Ограничения целей:

- Windows build использует Rust/cargo и Tauri CLI; если Rust отсутствует, build.bat автоматически скачивает и устанавливает rustup. Node не нужен;
- Android build требует Android SDK + NDK + JDK (подходит JBR из Android Studio);
- macOS `.app/.dmg` нельзя собрать на Windows — на Windows цель пропускается с пояснением, а на Mac нужно запустить `freektweak-mac/build.sh`.

Результаты:

- Windows: `src-tauri\target\release\bundle\nsis\`;
- Android: `freektweak-android\dist\` — universal APK и отдельные APK для `arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64`;
- macOS: output создаётся сборочным скриптом `freektweak-mac` на macOS.

### Структура

```
src/                    фронтенд Windows-версии (HTML/CSS/JS, локали ru/en)
src-tauri/              Rust + Tauri core Windows-версии
  src/core/             firewall, monitor, privacy, defender, bypass,
                        cleaner, autorun, watch, updater, hosts, debugger,
                        events, stats, icons, rdns, geoip, fileinfo, settings…
  lists/                hosts-списки + geoip4.bin
freektweak-mac/           отдельный macOS-порт
freektweak-android/       нативное Android-приложение, Gradle/NDK проект
  app/src/main/jni/     vendored hev-socks5-tunnel + attribution patch
  app/src/main/java/    VpnService, локальный relay, firewall UI
tools/                  build/version scripts; сюда также могут скачиваться
                        внешние zapret/ByeDPI binaries (они не коммитятся)
build.bat               единый выбор цели и версии сборки
```

---

## ⚠️ Замечания

- Windows 10/11, x64. Требуется запуск от администратора.
- zapret не работает из путей с кириллицей — держите `tools\` в пути латиницей.
- Отключение Defender временное до перезагрузки при включённой Tamper Protection — выключите её вручную для постоянного эффекта.
- Журнал событий очищается кнопкой или авто-ротацией (~1500 последних записей).

---

## 📱 Android-архитектура

Android build — это не заворачивание desktop UI в WebView, а отдельное нативное приложение:

```text
Android apps
  → VpnService TUN interface
  → native hev-socks5-tunnel / lwIP
  → authenticated loopback SOCKS relay внутри приложения
  → getConnectionOwnerUid(protocol, source, originalDestination)
  → per-app firewall + domain blocklists
  → upstream direct socket или Xray outbound через VpnService.protect()
```

Почему minSdk 29: до Android 10 unrooted-приложение не может надёжно сопоставить VPN-поток
с UID исходного приложения. Начиная с API 29 система предоставляет
`ConnectivityManager.getConnectionOwnerUid`.

Особенности и ограничения:

- relay слушает только `127.0.0.1`, использует случайный порт и случайные per-session credentials;
- UDP поддерживается через hev UDP-in-TCP режим;
- DNS-запросы проходят через mapped-DNS, поэтому фильтр видит домены даже когда приложение затем подключается по IP;
- приложения со своим DoH/DoT могут обходить доменную фильтрацию, но per-app правила продолжают действовать;
- blocking применяется к новым соединениям; для немедленного сброса старых потоков перезапустите защиту;
- optional Xray upstream поддерживает share-links/subscription text/full Xray JSON и позволяет использовать VLESS/Reality, VMess, Trojan, Shadowsocks и другие Xray outbound внутри того же VPN-слота;
- Xray outbound sockets защищаются через `VpnService.protect()`, поэтому не создают VPN-loop; если Xray не запускается, защита завершается fail-closed;
- локальный формат атрибуции описан в `freektweak-android/SOCKS5_ATTRIBUTION.md`, а лицензии/источник Xray — в `freektweak-android/XRAY_NOTICES.md`.

Release APK подписывается локальным ключом `freektweak-android/.keystore/local-release.jks`,
который генерируется на машине сборки и не должен попадать в репозиторий. Для публикации
замените его своим production keystore или задайте переменные `FREEKTWEAK_STORE_PASSWORD`,
`FREEKTWEAK_KEY_PASSWORD`, `FREEKTWEAK_KEY_ALIAS`.

Проверено сборкой `assembleRelease`, `validateSigningRelease`, `apksigner verify` и smoke-тестом
на эмуляторе Android API 37 x86_64: VPN interface поднимается, native library загружается,
TCP/UDP трафик проходит и атрибутируется к реальным приложениям.
