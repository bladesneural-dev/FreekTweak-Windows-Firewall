# WinGuard Android

Нативное Android-приложение FreekTweak/WinGuard: локальный VPN-файрвол без внешнего
VPN-сервера.

## Возможности

- per-app firewall: полная блокировка, только Wi-Fi или только мобильная сеть;
- Android 10+ UID attribution через `ConnectivityManager.getConnectionOwnerUid`;
- локальный DNS mapped-DNS фильтр рекламы, трекеров и мобильной телеметрии;
- TCP и UDP forwarding через пользовательский `VpnService` + native lwIP tun2socks;
- живой журнал соединений, счётчики трафика, аудит разрешений приложений;
- lockdown-режим и опциональная блокировка неопознанных UID;
- ABI: `arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64`.

Трафик не отправляется на сторонний VPN-сервер: SOCKS relay работает на `127.0.0.1`
внутри приложения, а исходящие sockets проходят через `VpnService.protect()`.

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

Результат: `winguard-android/dist/`. Release использует локально сгенерированный
`.keystore/local-release.jks`. Для публикации замените его собственным keystore и не
коммитьте секреты.

## Примечания/ограничения

- Приложения со встроенным DoH/DoT могут обходить доменную фильтрацию. Без root нельзя
  гарантированно перехватывать их зашифрованный DNS, но per-app firewall продолжает работать.
- Блокировка применяется к новым соединениям; уже установленные потоки могут завершаться
  самостоятельно. Для немедленного применения можно перезапустить защиту.
- Код `hev-socks5-tunnel` vendored под MIT license. Локальный формат attribution описан в
  `SOCKS5_ATTRIBUTION.md`.
