# FreekTweak Iced

Independent Windows desktop client prototype built with Iced. It reuses the read-only FreekTweak core for live connection statistics, firewall-rule listing, and the event journal. It does not mutate system settings, does not use Tauri/WebView, and does not require an elevated manifest.

Build:

```bat
cargo build --manifest-path freektweak-iced/Cargo.toml
```
