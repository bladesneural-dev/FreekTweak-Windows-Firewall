//! Telemetry classification of domains and processes.
//!
//! Domains are matched against the same curated lists the hosts-file blocker
//! ships (`lists/*.txt`) — a connection to a telemetry endpoint gets flagged
//! no matter whether the user applied the hosts block. Processes are matched
//! against a small curated table of Windows components whose network activity
//! is predominantly or partially diagnostic/telemetry, so the monitor can
//! surface what phones home and offer one-click blocking.

/// Domain categories — string values are serialized into ConnRow.cls and
/// matched by the clients, do not rename.
pub const TELEMETRY: &str = "telemetry";
pub const ADS: &str = "ads";
pub const TRACKERS: &str = "trackers";
pub const AGGRESSIVE: &str = "aggressive";

const L_TELEMETRY: &str = include_str!("../lists/telemetry.txt");
const L_ADS: &str = include_str!("../lists/ads.txt");
const L_TRACKERS: &str = include_str!("../lists/trackers.txt");
const L_AGGRESSIVE: &str = include_str!("../lists/aggressive.txt");

fn entries(raw: &str) -> Vec<String> {
    raw.lines()
        .filter_map(|l| l.split('#').next())
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect()
}

fn lists() -> &'static [(Vec<String>, &'static str)] {
    static L: std::sync::OnceLock<Vec<(Vec<String>, &'static str)>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        vec![
            (entries(L_TELEMETRY), TELEMETRY),
            (entries(L_ADS), ADS),
            (entries(L_TRACKERS), TRACKERS),
            (entries(L_AGGRESSIVE), AGGRESSIVE),
        ]
    })
    .as_slice()
}

/// Classification of a domain/hostname, or None when not in any list.
/// Matches exact names and parent suffixes: a list entry `data.microsoft.com`
/// flags `vortex.data.microsoft.com` too.
pub fn domain_class(host: &str) -> Option<&'static str> {
    let h = host.trim().trim_end_matches('.').to_lowercase();
    if h.is_empty() {
        return None;
    }
    for (entries, class) in lists() {
        for e in entries {
            if h == *e || h.ends_with(e) && h.as_bytes()[h.len() - e.len() - 1] == b'.' {
                return Some(class);
            }
        }
    }
    None
}

/// How much of a process's network activity is telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcKind {
    /// Exists only or predominantly to collect diagnostics/telemetry —
    /// blocking its network activity loses nothing.
    Pure,
    /// A useful component that also phones home (WebView2, search, widgets) —
    /// blocking trades functionality for privacy, user's call.
    Mixed,
}

/// Curated Windows components known for telemetry traffic.
/// Keyed by lowercase image name.
const PROCS: &[(&str, ProcKind)] = &[
    // --- telemetry-only machinery ------------------------------------------
    ("compattelrunner.exe", ProcKind::Pure),   // compatibility telemetry runner
    ("devicecensus.exe", ProcKind::Pure),      // device census upload
    ("wsqmcons.exe", ProcKind::Pure),          // CEIP customer experience improvement
    ("dmclient.exe", ProcKind::Pure),          // feedback/diagnostics uploader
    ("diagtrack.dll", ProcKind::Pure),         // (runs inside svchost — table completeness)
    ("musnotification.exe", ProcKind::Pure),   // update notification probes
    ("microsoftedgeupdate.exe", ProcKind::Pure), // edge updater + usage reports
    // --- useful components that also phone home ----------------------------
    ("msedgewebview2.exe", ProcKind::Mixed),   // WebView2 runtime (widgets, teams, office)
    ("msedge.exe", ProcKind::Mixed),           // Edge browser
    ("searchhost.exe", ProcKind::Mixed),       // Win11 search, Bing integration
    ("searchapp.exe", ProcKind::Mixed),        // Win10 search
    ("startmenuexperiencehost.exe", ProcKind::Mixed), // start menu cloud content
    ("smartscreen.exe", ProcKind::Mixed),      // SmartScreen reputation checks
    ("widgetservice.exe", ProcKind::Mixed),    // widgets board backend
    ("widgets.exe", ProcKind::Mixed),          // widgets UI
    ("gamebar.exe", ProcKind::Mixed),          // Xbox Game Bar
    ("gamebarftserver.exe", ProcKind::Mixed),  // Game Bar capture server
    ("yourphone.exe", ProcKind::Mixed),        // Phone Link
    ("phoneexperiencehost.exe", ProcKind::Mixed), // Phone Link host
    ("onedrive.exe", ProcKind::Mixed),         // OneDrive sync + telemetry
    ("textinputhost.exe", ProcKind::Mixed),    // input personalization
    ("sihclient.exe", ProcKind::Mixed),        // update orchestrator probes
];

/// Classification of a process by image name (with or without path).
pub fn proc_kind(name: &str) -> Option<ProcKind> {
    let base = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_lowercase();
    PROCS.iter()
        .find(|(n, _)| *n == base)
        .map(|(_, k)| *k)
}

/// One curated telemetry-relevant process with its live state — the feed
/// for the one-click anti-telemetry panel.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TelemetryProc {
    /// image name, e.g. "msedgewebview2.exe"
    pub name: String,
    /// resolved executable path ("" when not found — nothing to block)
    pub path: String,
    /// "pure" | "mixed"
    pub kind: String,
    pub running: bool,
    pub block_out: bool,
    /// how many separate copies (PIDs) are running right now
    pub instances: u32,
}

/// Status of every curated telemetry-relevant process on this machine.
/// Paths come from running processes; for the System32 residents we also
/// probe the standard location so they can be blocked pre-emptively, before
/// their next scheduled run (CompatTelRunner runs on a schedule, not always).
pub fn proc_status() -> Vec<TelemetryProc> {
    let running = super::proclist::pid_map();
    let rules = super::firewall::list_rules().unwrap_or_default();
    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());

    let mut out = Vec::new();
    for (name, kind) in PROCS {
        if name.ends_with(".dll") {
            continue; // runs inside svchost — not independently blockable
        }
        let mut path = String::new();
        let mut instances = 0u32;
        for (_, (pname, ppath)) in &running {
            if pname.eq_ignore_ascii_case(name) {
                instances += 1;
                if path.is_empty() && !ppath.is_empty() {
                    path = ppath.clone();
                }
            }
        }
        if path.is_empty() {
            // System32 residents are predictable; versioned apps (WebView2)
            // are not — those need a running instance to be blockable.
            for cand in [
                format!("{sysroot}\\System32\\{name}"),
                format!("{sysroot}\\SysWOW64\\{name}"),
            ] {
                if std::path::Path::new(&cand).exists() {
                    path = cand;
                    break;
                }
            }
        }
        if path.is_empty() {
            continue; // component absent from this machine — nothing to show
        }
        let block_out = rules.iter().any(|r| {
            r.remote_ip.is_none() && r.path.eq_ignore_ascii_case(&path) && r.block_out
        });
        out.push(TelemetryProc {
            name: name.to_string(),
            path,
            kind: match kind {
                ProcKind::Pure => "pure".to_string(),
                ProcKind::Mixed => "mixed".to_string(),
            },
            running: instances > 0,
            block_out,
            instances,
        });
    }
    // pure first, then blocked last within each class
    out.sort_by(|a, b| {
        (a.kind != "pure")
            .cmp(&(b.kind != "pure"))
            .then(a.block_out.cmp(&b.block_out))
            .then(a.name.cmp(&b.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_suffix_domain_matching() {
        assert_eq!(domain_class("vortex.data.microsoft.com"), Some(TELEMETRY));
        // suffix of a list entry must match
        let h = format!("prefix.{}", "vortex.data.microsoft.com");
        assert_eq!(domain_class(&h), Some(TELEMETRY));
        // trailing dot and case tolerated
        assert_eq!(domain_class("Vortex.Data.Microsoft.Com."), Some(TELEMETRY));
    }

    #[test]
    fn no_false_suffix_positives() {
        // "evilwatson.microsoft.com" ENDS WITH "watson.microsoft.com" but the
        // boundary check requires a dot before the suffix — no match.
        assert_eq!(domain_class("evilwatson.microsoft.com"), None);
        assert_eq!(domain_class("microsoft.com.evil.example"), None);
        assert_eq!(domain_class("example.com"), None);
        assert_eq!(domain_class(""), None);
    }

    #[test]
    fn process_classification() {
        assert_eq!(proc_kind("CompatTelRunner.exe"), Some(ProcKind::Pure));
        assert_eq!(proc_kind("msedgewebview2.exe"), Some(ProcKind::Mixed));
        assert_eq!(
            proc_kind(r"C:\Windows\System32\DeviceCensus.exe"),
            Some(ProcKind::Pure),
            "paths reduced to image name"
        );
        assert_eq!(proc_kind("chrome.exe"), None);
    }
}
