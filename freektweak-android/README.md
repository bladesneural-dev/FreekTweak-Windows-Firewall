# FreekTweak Android

Нативное Android-приложение FreekTweak: локальный VPN-файрвол без внешнего
VPN-сервера.

Стек: **Kotlin** (UI и сервисы, программная вёрстка без XML), native-туннель
hev-socks5-tunnel на C через NDK, прокси-движок Xray (Go, libXray.aar).
Сборка Kotlin — через встроенную поддержку AGP 9 (built-in Kotlin), отдельный
kotlin-android плагин не используется и не нужен.

## Возможности

- per-app firewall: полная блокировка, только Wi-Fi или только мобильная сеть;
- Android 10+ UID attribution через `ConnectivityManager.getConnectionOwnerUid`;
- локальный DNS mapped-DNS фильтр рекламы, трекеров и мобильной телеметрии;
- TCP и UDP forwarding через пользовательский `VpnService` + native lwIP tun2socks;
- optional Xray upstream: VLESS/Reality, VMess, Trojan, Shadowsocks, SOCKS и полные Xray JSON configs в одном VPN-слоте;
- живой журнал соединений (сниффер на уровне соединений): приложение, протокол, цель, действие — всё локально внутри VPN-интерфейса;
- аудит без root: источник установки каждого приложения (магазин / стороннее / системное), заявленные и фактически выданные опасные разрешения, особые доступы — спецвозможности, чтение уведомлений, администраторы устройства, доступ к статистике использования, overlay, установка приложений, фоновая геолокация, обход оптимизации батареи;
- рекомендации по приватности: приоритизированный список находок с пояснениями и переходом в настройки виновного приложения;
- lockdown-режим и опциональная блокировка неопознанных UID;
- ABI: `arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64`.

По умолчанию трафик не отправляется на сторонний VPN-сервер: SOCKS relay работает на
`127.0.0.1` внутри приложения, а исходящие sockets проходят через `VpnService.protect()`.
Если включён Xray upstream, разрешённый трафик уже осознанно направляется пользователем
в выбранный Xray/VLESS/другой outbound; при ошибке запуска Xray используется fail-closed
режим, а не скрытый fallback в direct.

## Требования

- Android 10+ (minSdk 29), потому что именно с API 29 доступен надёжный unrooted
  `getConnectionOwnerUid`;
- Android SDK, NDK, JDK 17+ (подходит JBR из Android Studio);
- Windows/macOS/Linux host для Gradle build.

## Сборка

Из корня репозитория на Windows:

```bat
build.bat android 1.1.0
```

или интерактивно:

```bat
build.bat
```

Результат: `freektweak-android/dist/`. Release использует локально сгенерированный
`.keystore/local-release.jks`. Для публикации замените его собственным keystore и не
коммитьте секреты.

При первой сборке `tools/build-android.ps1` скачивает официальный `libXray.aar` из
XTLS/libXray release `v26.11.9` и проверяет SHA256 архива. Бинарный AAR не коммитится;
licenses/source links находятся в `XRAY_NOTICES.md`.

## Примечания/ограничения

- Приложения со встроенным DoH/DoT могут обходить доменную фильтрацию. Без root нельзя
  гарантированно перехватывать их зашифрованный DNS, но per-app firewall продолжает работать.
- Блокировка применяется к новым соединениям; уже установленные потоки могут завершаться
  самостоятельно. Для немедленного применения можно перезапустить защиту.
- Код `hev-socks5-tunnel` vendored под MIT license. Локальный формат attribution описан в
  `SOCKS5_ATTRIBUTION.md`.
