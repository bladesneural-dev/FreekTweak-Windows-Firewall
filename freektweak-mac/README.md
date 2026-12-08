# FreekTweak для macOS

Монитор сетевых подключений и приватности для macOS 12+. Порт Windows-версии: общий интерфейс (GlassWire-style график, «Паутина соединений», GeoIP с флагами стран), но под честную модель безопасности macOS — без системных расширений ядра.

## Что внутри

| Функция | Реализация |
|---|---|
| График трафика и счётчики | `netstat -ib` опросом каждую секунду |
| Монитор процессов и соединений | парсинг `lsof -i`, группировка по процессам, пути из `ps` |
| Паутина соединений | агрегатор живых сокетов + журнал событий, SVG-граф с зумом, блокировка адреса в один клик |
| Блокировка адресов | `pf` — выделенный anchor `freektweak` в `/etc/pf.anchors/`, системно, в обе стороны, переживает перезагрузку |
| Application Firewall | тумблеры `socketfilterfw` (вкл/выкл + режим невидимости) |
| GeoIP | встроенная офлайн-база `geoip4.bin` (IPv4→страна, бинарный поиск), опциональное онлайн-уточнение ip-api.com — выключено по умолчанию |
| Блокировка телеметрии/рекламы | `/etc/hosts` со списками, бэкап оригинала, сброс DNS-кэша |
| Приватность | твики через `defaults` (реклама Apple, автоотправка отчётов, Spotlight, автообновления) — обратимые |
| Автозапуск | LaunchAgents / LaunchDaemons, отключение = парковка plist (обратимо), удаление — в карантин |
| Вотчер | фоновые проверки hosts / DNS / прокси / файрвола / автозапуска / ARP-соседей, уведомления |
| Самообновление | проверка релизов GitHub раз в день (опционально), скачивание и открытие dmg |
| События | журнал `events.jsonl` в `~/Library/Application Support/FreekTweak/` |

## Чего нет и почему

Windows-функции, не имеющие аналога на macOS, **удалены**, а не замаскированы: реестр-чистилка, Defender, блокировка Windows Update, DPI bypass (zapret/ByeDPI — Windows-бинарники), пакетный дебаггер (WinDivert).

**Поприложная блокировка трафика** невозможна из пользовательского пространства без Network Extension (подписанного Apple сертификата и entitlement) — это путь Little Snitch/LuLu. Поэтому файрвол здесь честный: блокировка конкретных адресов через pf + штатный Application Firewall для входящих.

## Привилегии

Запросы админ-доступа точечные, через `osascript … with administrator privileges` (системный диалог пароля): запись pf anchor, правка `/etc/hosts`, твики в `/Library`, перемещение системных plist. Само приложение работает от пользователя.

## Сборка

```bash
./build.sh
```

Нужны macOS 12+ и Xcode Command Line Tools. Если Cargo/rustup отсутствует, build.sh установит его автоматически. Результат — `.app` и `.dmg` в `src-tauri/target/release/bundle/`. Проверка типов бэкенда без Mac: `cargo check --target x86_64-apple-darwin` в `corecheck/` (чисто-растовые core-модули, на любой ОС).

## Телеметрия

Её нет. Исходящие вызовы ровно три и все под контролем пользователя: проверка релизов GitHub (раз в день, отключается), GeoIP-уточнение (выключено по умолчанию), скачивание обновления по кнопке.

## Структура

```
freektweak-mac/
├── build.sh              — сборка на Mac
├── src/                  — фронтенд (адаптирован из Windows-версии)
├── src-tauri/
│   ├── src/main.rs       — команды Tauri, трей
│   ├── src/core/
│   │   ├── netmon.rs     — lsof/netstat/ps/arp опрос
│   │   ├── stats.rs      — агрегаторы conn_detail/proc_web
│   │   ├── pfctl.rs      — pf anchor + Application Firewall
│   │   ├── hosts.rs      — /etc/hosts со списками блокировки
│   │   ├── privacy.rs    — defaults-твики
│   │   ├── autorun.rs    — LaunchAgents/LaunchDaemons
│   │   ├── watch.rs      — фоновый вотчер системных изменений
│   │   ├── updater.rs    — самообновление через GitHub releases
│   │   ├── geoip.rs      — офлайн GeoIP + онлайн-уточнение
│   │   ├── icons.rs      — иконки .app через sips, метаданные Info.plist
│   │   ├── events.rs     — журнал events.jsonl
│   │   ├── settings.rs   — настройки, ~/Library/Application Support
│   │   └── admin.rs      — osascript elevation helper
│   └── lists/            — geoip4.bin, списки hosts
└── corecheck/            — стенд типчека core-модулей без зависимостей Tauri
```
