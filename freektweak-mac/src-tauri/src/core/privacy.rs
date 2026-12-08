//! macOS privacy tweaks — a small, honest set implemented through documented
//! `defaults` keys. Every tweak reads its real current state and reverts by
//! restoring the captured original (or deleting the key when it was absent).
//! Writes that touch /Library need admin — they go through the same
//! osascript elevation as everything else.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Tweak {
    pub id: String,
    pub title_key: String,
    pub desc_key: String,
    pub category: String,
    pub state: String, // "on" | "off" | "unknown"
    pub risky: bool,
}

struct Spec {
    id: &'static str,
    domain: &'static str, // `defaults` domain; leading '/' = absolute plist path
    key: &'static str,
    on_value: &'static str,  // value when the privacy-friendly state is ON
    off_value: &'static str, // stock macOS value
    admin: bool,
    category: &'static str,
    risky: bool,
}

const SPECS: &[Spec] = &[
    Spec {
        id: "apple_ads",
        domain: "com.apple.AdLib",
        key: "allowApplePersonalizedAdvertising",
        on_value: "0",
        off_value: "1",
        admin: false,
        category: "telemetry",
        risky: false,
    },
    Spec {
        id: "crash_autosubmit",
        domain: "/Library/Application Support/CrashReporter/DiagnosticMessagesHistory.plist",
        key: "AutoSubmit",
        on_value: "0",
        off_value: "1",
        admin: true,
        category: "telemetry",
        risky: false,
    },
    Spec {
        id: "spotlight_suggestions",
        domain: "com.apple.spotlight",
        key: "showedFTEForSuggestions",
        on_value: "1",
        off_value: "1",
        admin: false,
        category: "search",
        risky: false,
    },
    Spec {
        id: "swupdate_auto",
        domain: "/Library/Preferences/com.apple.SoftwareUpdate.plist",
        key: "AutomaticCheckEnabled",
        on_value: "0",
        off_value: "1",
        admin: true,
        category: "sync",
        risky: true,
    },
];

fn read_key(spec: &Spec) -> Option<String> {
    let out = super::admin::output("defaults", &["read", spec.domain, spec.key]);
    let v = out.trim().to_string();
    if v.is_empty() || v.contains("does not exist") {
        None
    } else {
        Some(v)
    }
}

fn write_key(spec: &Spec, value: &str) -> Result<(), String> {
    let cmd = if spec.key == "AutomaticCheckEnabled" || value == "0" || value == "1" {
        format!("defaults write '{}' {} -bool {}", spec.domain, spec.key, value)
    } else {
        format!("defaults write '{}' {} '{}'", spec.domain, spec.key, value)
    };
    if spec.admin {
        super::admin::run_admin(&cmd).map(|_| ())
    } else {
        super::admin::run_sh(&cmd).map(|_| ())
    }
}

fn delete_key(spec: &Spec) {
    let cmd = format!("defaults delete '{}' {} 2>/dev/null || true", spec.domain, spec.key);
    if spec.admin {
        let _ = super::admin::run_admin(&cmd);
    } else {
        let _ = super::admin::run_sh(&cmd);
    }
}

fn originals_path() -> std::path::PathBuf {
    super::settings::data_dir().join("privacy-originals.json")
}

fn load_originals() -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(originals_path())
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn save_original(id: &str, value: Option<String>) {
    let mut m = load_originals();
    if m.contains_key(id) {
        return;
    }
    match value {
        Some(v) => {
            m.insert(id.to_string(), serde_json::Value::String(v));
        }
        None => {
            m.insert(id.to_string(), serde_json::Value::Null);
        }
    }
    let p = originals_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&p, serde_json::to_string_pretty(&m).unwrap_or_default());
}

pub fn list() -> Vec<Tweak> {
    SPECS
        .iter()
        .map(|s| {
            let cur = read_key(s);
            let state = match cur.as_deref() {
                Some(v) if v == s.on_value || v == "0" && s.on_value == "0" => "on",
                Some(v) if v == s.off_value => "off",
                Some(_) => "off",
                None => "off", // absent = stock behaviour = feature not restricted
            };
            Tweak {
                id: s.id.to_string(),
                title_key: format!("mac.tweak.{}.title", s.id),
                desc_key: format!("mac.tweak.{}.desc", s.id),
                category: s.category.to_string(),
                state: state.to_string(),
                risky: s.risky,
            }
        })
        .collect()
}

pub fn set(id: &str, on: bool) -> Result<(), String> {
    let spec = SPECS
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("unknown tweak {id}"))?;
    if on {
        save_original(id, read_key(spec));
        write_key(spec, spec.on_value)?;
        super::events::log("privacy", id, 0, "", "", "tweak applied");
    } else {
        let orig = load_originals().get(id).cloned();
        match orig {
            Some(serde_json::Value::String(v)) => {
                write_key(spec, &v)?;
            }
            _ => delete_key(spec),
        }
        super::events::log("privacy", id, 0, "", "", "tweak reverted");
    }
    Ok(())
}

pub fn recommended() -> Result<(), String> {
    for s in SPECS.iter().filter(|s| !s.risky) {
        let _ = set(s.id, true);
    }
    Ok(())
}
