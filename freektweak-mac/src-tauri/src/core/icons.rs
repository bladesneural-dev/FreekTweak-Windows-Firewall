//! App icons and bundle metadata on macOS.
//!
//! `icon(path)` — for executables inside a `.app` bundle: reads Info.plist,
//! finds the icon `.icns`, converts to PNG with `sips` (built into macOS)
//! and caches the result as a base64 data URL in the icon cache dir.
//! Plain CLI binaries return None — the UI falls back to a monogram.
//!
//! `bundle_info(path)` — (description, publisher-ish) pair: bundle display
//! name + bundle identifier/version, used by the Connection Web header.

use std::path::{Path, PathBuf};

fn cache_dir() -> PathBuf {
    super::settings::data_dir().join("icon-cache")
}

/// Walk up from an executable path to the enclosing `.app` bundle, if any.
fn bundle_of(path: &str) -> Option<PathBuf> {
    let mut p = Path::new(path);
    loop {
        if p.extension().and_then(|e| e.to_str()) == Some("app") {
            return Some(p.to_path_buf());
        }
        p = p.parent()?;
    }
}

fn plist_value(plist_path: &Path, key: &str) -> Option<String> {
    let out = super::admin::output(
        "defaults",
        &["read", &plist_path.to_string_lossy(), key],
    );
    let v = out.trim();
    if v.is_empty() || v.contains("does not exist") {
        None
    } else {
        Some(v.to_string())
    }
}

/// (display_name_or_description, publisher-or-version-string)
pub fn bundle_info(path: &str) -> Option<(String, String)> {
    if path.is_empty() {
        return None;
    }
    let bundle = bundle_of(path)?;
    let plist = bundle.join("Contents/Info.plist");
    if !plist.exists() {
        return None;
    }
    let name = plist_value(&plist, "CFBundleDisplayName")
        .or_else(|| plist_value(&plist, "CFBundleName"))
        .unwrap_or_default();
    let version = plist_value(&plist, "CFBundleShortVersionString").unwrap_or_default();
    let ident = plist_value(&plist, "CFBundleIdentifier").unwrap_or_default();
    let publisher = if !ident.is_empty() && !version.is_empty() {
        format!("{ident} · {version}")
    } else {
        ident
    };
    Some((name, publisher))
}

pub fn icon(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let bundle = bundle_of(path)?;
    let plist = bundle.join("Contents/Info.plist");
    if !plist.exists() {
        return None;
    }
    // cache key: path hash + bundle mtime
    let key = {
        let mut h: u64 = 1469598103934665603;
        for b in bundle.to_string_lossy().as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(1099511628211);
        }
        if let Ok(m) = std::fs::metadata(&bundle).and_then(|m| m.modified()) {
            if let Ok(d) = m.duration_since(std::time::UNIX_EPOCH) {
                h ^= d.as_secs();
                h = h.wrapping_mul(1099511628211);
            }
        }
        format!("{:016x}", h)
    };
    let png = cache_dir().join(format!("{key}.png"));
    if png.exists() {
        return std::fs::read(&png)
            .ok()
            .map(|b| format!("data:image/png;base64,{}", b64(&b)));
    }

    let mut icon_file = plist_value(&plist, "CFBundleIconFile").unwrap_or_default();
    if icon_file.is_empty() {
        return None;
    }
    if !icon_file.ends_with(".icns") {
        icon_file.push_str(".icns");
    }
    let icns = bundle.join("Contents/Resources").join(&icon_file);
    if !icns.exists() {
        return None;
    }
    let _ = std::fs::create_dir_all(cache_dir());
    // sips converts icns → png; -z height width keeps it small (64px)
    let st = std::process::Command::new("sips")
        .args(["-s", "format", "png", "-z", "64", "64"])
        .arg(&icns)
        .arg("--out")
        .arg(&png)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    if !st.success() {
        return None;
    }
    std::fs::read(&png)
        .ok()
        .map(|b| format!("data:image/png;base64,{}", b64(&b)))
}

fn b64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}
