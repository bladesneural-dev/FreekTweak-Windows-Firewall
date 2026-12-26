//! Telemetry / privacy tweaks in the spirit of WPD and DWS.
//! Each entry maps a human toggle to a concrete, reversible system change.

use super::regutil::{DwordTweak, Hive};
use super::svcutil::{ServiceTweak, SERVICE_AUTO, SERVICE_DEMAND};
use super::{CoreResult, Tweak, TweakState};

/// What a tweak actually touches under the hood.
enum Backing {
    Reg(DwordTweak),
    Service(ServiceTweak),
    /// A scheduled task, disabled via `schtasks`.
    Task(&'static str),
}

struct Entry {
    id: &'static str,
    category: &'static str,
    risky: bool,
    backing: Backing,
}

use super::schtask as task;

fn reg_lm(path: &'static str, name: &'static str, on: u32) -> Backing {
    Backing::Reg(DwordTweak {
        hive: Hive::LocalMachine,
        path,
        name,
        on_value: on,
        off_value: None,
    })
}

/// The full catalogue. Title/desc are i18n keys resolved in the frontend.
fn catalogue() -> Vec<Entry> {
    vec![
        // ---- Telemetry core ----
        Entry {
            id: "allow_telemetry",
            category: "telemetry",
            risky: false,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
                "AllowTelemetry",
                0,
            ),
        },
        Entry {
            id: "diagtrack",
            category: "telemetry",
            risky: false,
            backing: Backing::Service(ServiceTweak {
                name: "DiagTrack",
                default_start: SERVICE_AUTO,
            }),
        },
        Entry {
            id: "dmwappushservice",
            category: "telemetry",
            risky: false,
            backing: Backing::Service(ServiceTweak {
                name: "dmwappushservice",
                default_start: SERVICE_DEMAND,
            }),
        },
        Entry {
            id: "ceip_consolidator",
            category: "telemetry",
            risky: false,
            backing: Backing::Task(r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator"),
        },
        Entry {
            id: "ceip_usbceip",
            category: "telemetry",
            risky: false,
            backing: Backing::Task(r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip"),
        },
        Entry {
            id: "compat_appraiser",
            category: "telemetry",
            risky: false,
            backing: Backing::Task(r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser"),
        },
        // ---- Advertising / personalization ----
        Entry {
            id: "advertising_id",
            category: "ads",
            risky: false,
            backing: Backing::Reg(DwordTweak {
                hive: Hive::CurrentUser,
                path: r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
                name: "Enabled",
                on_value: 0,
                off_value: Some(1),
            }),
        },
        Entry {
            id: "tailored_experiences",
            category: "ads",
            risky: false,
            backing: Backing::Reg(DwordTweak {
                hive: Hive::CurrentUser,
                path: r"Software\Microsoft\Windows\CurrentVersion\Privacy",
                name: "TailoredExperiencesWithDiagnosticDataEnabled",
                on_value: 0,
                off_value: Some(1),
            }),
        },
        Entry {
            id: "consumer_features",
            category: "ads",
            risky: false,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
                "DisableWindowsConsumerFeatures",
                1,
            ),
        },
        Entry {
            id: "start_track_progs",
            category: "ads",
            risky: false,
            backing: Backing::Reg(DwordTweak {
                hive: Hive::CurrentUser,
                path: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                name: "Start_TrackProgs",
                on_value: 0,
                off_value: Some(1),
            }),
        },
        // ---- Cortana / search ----
        Entry {
            id: "allow_cortana",
            category: "search",
            risky: false,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
                "AllowCortana",
                0,
            ),
        },
        Entry {
            id: "search_use_location",
            category: "search",
            risky: false,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
                "AllowSearchToUseLocation",
                0,
            ),
        },
        // ---- Input / handwriting ----
        Entry {
            id: "input_personalization",
            category: "input",
            risky: false,
            backing: Backing::Reg(DwordTweak {
                hive: Hive::CurrentUser,
                path: r"Software\Microsoft\InputPersonalization",
                name: "RestrictImplicitTextCollection",
                on_value: 1,
                off_value: Some(0),
            }),
        },
        Entry {
            id: "error_reporting",
            category: "input",
            risky: false,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting",
                "Disabled",
                1,
            ),
        },
        // ---- Activity / clipboard sync ----
        Entry {
            id: "activity_feed",
            category: "sync",
            risky: false,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                "EnableActivityFeed",
                0,
            ),
        },
        Entry {
            id: "clipboard_history",
            category: "sync",
            risky: true,
            backing: reg_lm(
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                "AllowClipboardHistory",
                0,
            ),
        },
    ]
}

impl Entry {
    fn read_state(&self) -> TweakState {
        match &self.backing {
            Backing::Reg(t) => t.read_state(),
            Backing::Service(t) => t.read_state(),
            Backing::Task(p) => task::state(p),
        }
    }
    fn apply(&self, on: bool) -> CoreResult<()> {
        match &self.backing {
            Backing::Reg(t) => t.apply(on),
            Backing::Service(t) => t.apply(on),
            Backing::Task(p) => task::apply(p, on),
        }
    }
}

/// List every tweak with its current live state.
pub fn list() -> Vec<Tweak> {
    catalogue()
        .into_iter()
        .map(|e| Tweak {
            id: e.id.to_string(),
            category: e.category.to_string(),
            title_key: format!("tweak.{}.title", e.id),
            desc_key: format!("tweak.{}.desc", e.id),
            state: e.read_state(),
            risky: e.risky,
        })
        .collect()
}

/// Apply or revert a single tweak by id.
pub fn set(id: &str, on: bool) -> CoreResult<()> {
    for e in catalogue() {
        if e.id == id {
            let r = e.apply(on);
            if r.is_ok() {
                super::watch::note_internal_change();
            }
            return r;
        }
    }
    Err(super::CoreError::Other(format!("unknown tweak: {id}")))
}

/// Apply the "recommended" privacy baseline (non-risky entries only).
pub fn apply_recommended() -> Vec<(String, bool)> {
    let mut results = Vec::new();
    for e in catalogue() {
        if e.risky {
            continue;
        }
        let ok = e.apply(true).is_ok();
        results.push((e.id.to_string(), ok));
    }
    if results.iter().any(|(_, ok)| *ok) {
        super::watch::note_internal_change();
    }
    results
}
