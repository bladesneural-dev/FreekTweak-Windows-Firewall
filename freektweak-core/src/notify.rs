//! Shared notification policy engine used by both desktop clients (Tauri and
//! Slint). One tick in — display-ready popups out — so quiet mode, fullscreen
//! suppression, batching, mute filtering and the "while you were away" digest
//! behave identically no matter which client is running.
//!
//! The engine never touches the journal: events still land in `events.jsonl`
//! regardless of what popups decide. It only governs what flies onto screen.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::quiet;
use crate::settings::{normalize_mute_entry, Settings};
use crate::stats::NetEvent;

/// Quiet periods shorter than this never produce a digest — the handful of
/// suppressed events stays readable in the journal and that is enough.
const MIN_QUIET_FOR_DIGEST: Duration = Duration::from_secs(60);

/// How many apps are listed in the digest body at most.
const DIGEST_TOP_APPS: usize = 5;

/// Aggregated "while you were away" summary of everything suppressed during
/// one quiet period.
#[derive(Debug, Clone, PartialEq)]
pub struct DigestInfo {
    /// Total number of suppressed popup-worthy events.
    pub total: u32,
    /// Top applications by suppressed event count, descending.
    pub apps: Vec<(String, u32)>,
    /// Suppressed system/watch events (firewall, dns, autorun, …).
    pub system: u32,
    /// How long the quiet period lasted, seconds.
    pub quiet_secs: u64,
}

/// One popup the client should display right now.
#[derive(Debug, Clone)]
pub enum Popup {
    /// A single event — render with its own per-kind title.
    Single(NetEvent),
    /// Several events at once — render as one batch popup.
    Batch(Vec<NetEvent>),
    /// The quiet period has just ended — render the digest popup.
    Digest(DigestInfo),
}

#[derive(Default)]
pub struct NotifyEngine {
    suppressed_apps: HashMap<String, u32>,
    suppressed_system: u32,
    quiet_start: Option<Instant>,
}

fn is_network_kind(kind: &str) -> bool {
    matches!(kind, "new_app" | "new_connection")
}

/// Mute-test one event against the shared mute list, mirroring the keys the
/// clients use: the executable path and/or the `proc:<name>` pseudo-key.
fn event_muted(settings: &Settings, ev: &NetEvent) -> bool {
    let mut keys: Vec<String> = Vec::new();
    if !ev.path.trim().is_empty() {
        keys.push(ev.path.replace('/', "\\").to_lowercase());
    }
    if !ev.process.trim().is_empty() {
        keys.push(format!("proc:{}", ev.process.trim().to_lowercase()));
    }
    if keys.is_empty() {
        return false;
    }
    // Compare against the already loaded settings snapshot — cheaper than
    // re-reading the file per event and consistent within one tick.
    let norm: Vec<String> = keys
        .iter()
        .map(|k| normalize_mute_entry(k))
        .filter(|k| !k.is_empty())
        .collect();
    !norm.is_empty()
        && settings
            .muted_apps
            .iter()
            .any(|entry| norm.contains(&normalize_mute_entry(entry)))
}

/// Events worth a popup under the current settings, before suppression:
/// alert-kind enabled, not muted, and not the cryptic `PID 1234` noise.
fn popup_worthy(events: &[NetEvent], settings: &Settings) -> Vec<NetEvent> {
    events
        .iter()
        .filter(|ev| settings.alerts.get(&ev.kind).copied().unwrap_or(true))
        .filter(|ev| !event_muted(settings, ev))
        .filter(|ev| {
            !(is_network_kind(&ev.kind) && quiet::is_unresolved_pid_name(&ev.process))
        })
        .cloned()
        .collect()
}

impl NotifyEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick(&mut self, events: &[NetEvent], settings: &Settings) -> Vec<Popup> {
        self.tick_at(events, settings, Instant::now())
    }

    /// Time-injectable core of `tick` — tests drive it with synthetic instants.
    pub fn tick_at(
        &mut self,
        events: &[NetEvent],
        settings: &Settings,
        now: Instant,
    ) -> Vec<Popup> {
        if !settings.notifications {
            self.reset();
            return Vec::new();
        }
        let shown = popup_worthy(events, settings);

        if quiet::suppression_active(settings) {
            if !shown.is_empty() {
                self.quiet_start.get_or_insert(now);
                for ev in &shown {
                    if is_network_kind(&ev.kind) {
                        let name = if ev.process.trim().is_empty() {
                            ev.remote.clone()
                        } else {
                            ev.process.clone()
                        };
                        *self.suppressed_apps.entry(name).or_insert(0) += 1;
                    } else {
                        self.suppressed_system += 1;
                    }
                }
            }
            return Vec::new();
        }

        // Suppression is off. Close the quiet period if there was one.
        let mut out: Vec<Popup> = Vec::new();
        if let Some(digest) = self.finish_digest(now) {
            out.push(Popup::Digest(digest));
        }

        if shown.len() <= 2 {
            out.extend(shown.into_iter().map(Popup::Single));
        } else {
            out.push(Popup::Batch(shown));
        }
        out
    }

    /// Build the digest when the quiet period justifies it, then reset state.
    fn finish_digest(&mut self, now: Instant) -> Option<DigestInfo> {
        let start = self.quiet_start.take()?;
        let quiet_secs = now.saturating_duration_since(start).as_secs();
        let total: u32 = self.suppressed_apps.values().sum::<u32>() + self.suppressed_system;
        let mut apps: Vec<(String, u32)> = self.suppressed_apps.drain().collect();
        apps.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        apps.truncate(DIGEST_TOP_APPS);
        let system = self.suppressed_system;
        self.suppressed_system = 0;
        if total == 0 || quiet_secs < MIN_QUIET_FOR_DIGEST.as_secs() {
            return None;
        }
        Some(DigestInfo {
            total,
            apps,
            system,
            quiet_secs,
        })
    }

    fn reset(&mut self) {
        self.suppressed_apps.clear();
        self.suppressed_system = 0;
        self.quiet_start = None;
    }
}

fn engine() -> &'static Mutex<NotifyEngine> {
    static E: std::sync::OnceLock<Mutex<NotifyEngine>> = std::sync::OnceLock::new();
    E.get_or_init(|| Mutex::new(NotifyEngine::new()))
}

/// One notification tick for the whole client: pass freshly drained events,
/// receive the popups to display. Global engine — one per client process.
pub fn tick(events: &[NetEvent], settings: &Settings) -> Vec<Popup> {
    engine().lock().unwrap().tick(events, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::default()
    }

    fn ev(kind: &str, process: &str, path: &str, remote: &str) -> NetEvent {
        NetEvent {
            kind: kind.to_string(),
            pid: 100,
            process: process.to_string(),
            path: path.to_string(),
            remote: remote.to_string(),
            detail: String::new(),
            ts: 0,
        }
    }

    fn conn(proc: &str) -> NetEvent {
        ev("new_connection", proc, "", "1.2.3.4:443")
    }

    // The engine consults quiet::suppression_active(), which depends on the
    // real screen state. Tests therefore exercise the manual quiet_mode flag,
    // which forces suppression regardless of fullscreen detection, and disable
    // quiet_fullscreen when simulating "quiet off".

    #[test]
    fn passes_events_through_when_not_quiet() {
        let mut e = NotifyEngine::new();
        let mut s = settings();
        s.quiet_fullscreen = false;
        let t0 = Instant::now();
        let out = e.tick_at(&[conn("chrome.exe")], &s, t0);
        assert_eq!(out.len(), 1);
        assert!(matches!(out[0], Popup::Single(_)));
    }

    #[test]
    fn batches_three_plus_events() {
        let mut e = NotifyEngine::new();
        let mut s = settings();
        s.quiet_fullscreen = false;
        let t0 = Instant::now();
        let evs = vec![conn("a.exe"), conn("b.exe"), conn("c.exe")];
        let out = e.tick_at(&evs, &s, t0);
        assert_eq!(out.len(), 1);
        match &out[0] {
            Popup::Batch(v) => assert_eq!(v.len(), 3),
            other => panic!("expected batch, got {other:?}"),
        }
    }

    #[test]
    fn quiet_mode_holds_everything_back() {
        let mut e = NotifyEngine::new();
        let mut s = settings();
        s.quiet_mode = true;
        let t0 = Instant::now();
        let out = e.tick_at(&[conn("chrome.exe")], &s, t0);
        assert!(out.is_empty());
    }

    #[test]
    fn digest_after_long_quiet_period() {
        let mut e = NotifyEngine::new();
        let mut q = settings();
        q.quiet_mode = true;
        let t0 = Instant::now();
        e.tick_at(
            &[conn("chrome.exe"), conn("chrome.exe"), conn("steam.exe")],
            &q,
            t0,
        );
        e.tick_at(&[ev("firewall_change", "", "", "")], &q, t0);

        // quiet ends 5 minutes later, no new events
        let mut s = settings();
        s.quiet_fullscreen = false;
        let out = e.tick_at(&[], &s, t0 + Duration::from_secs(300));
        assert_eq!(out.len(), 1);
        match &out[0] {
            Popup::Digest(d) => {
                assert_eq!(d.total, 4);
                assert_eq!(d.system, 1);
                assert_eq!(d.apps[0], ("chrome.exe".to_string(), 2));
                assert_eq!(d.apps[1], ("steam.exe".to_string(), 1));
                assert_eq!(d.quiet_secs, 300);
            }
            other => panic!("expected digest, got {other:?}"),
        }
        // …and the digest is emitted exactly once.
        assert!(e
            .tick_at(&[], &s, t0 + Duration::from_secs(304))
            .is_empty());
    }

    #[test]
    fn short_quiet_period_produces_no_digest() {
        let mut e = NotifyEngine::new();
        let mut q = settings();
        q.quiet_mode = true;
        let t0 = Instant::now();
        e.tick_at(&[conn("chrome.exe")], &q, t0);
        let mut s = settings();
        s.quiet_fullscreen = false;
        let out = e.tick_at(&[], &s, t0 + Duration::from_secs(30));
        assert!(out.is_empty());
    }

    #[test]
    fn events_after_quiet_flow_normally_again() {
        let mut e = NotifyEngine::new();
        let mut q = settings();
        q.quiet_mode = true;
        let t0 = Instant::now();
        e.tick_at(&[conn("chrome.exe")], &q, t0);
        let mut s = settings();
        s.quiet_fullscreen = false;
        let out = e.tick_at(&[conn("firefox.exe")], &s, t0 + Duration::from_secs(300));
        // digest first, then the fresh event
        assert_eq!(out.len(), 2);
        assert!(matches!(out[0], Popup::Digest(_)));
        assert!(matches!(out[1], Popup::Single(_)));
    }

    #[test]
    fn unresolved_pid_noise_is_dropped() {
        let mut e = NotifyEngine::new();
        let mut s = settings();
        s.quiet_fullscreen = false;
        let t0 = Instant::now();
        let noise = conn("PID 4321");
        assert!(e.tick_at(&[noise], &s, t0).is_empty());
        // …but a resolvable name still passes
        assert_eq!(e.tick_at(&[conn("svchost.exe")], &s, t0).len(), 1);
    }

    #[test]
    fn muted_apps_are_dropped() {
        let mut e = NotifyEngine::new();
        let mut s = settings();
        s.quiet_fullscreen = false;
        s.muted_apps.push("proc:chrome.exe".to_string());
        let t0 = Instant::now();
        assert!(e.tick_at(&[conn("chrome.exe")], &s, t0).is_empty());
        assert_eq!(e.tick_at(&[conn("firefox.exe")], &s, t0).len(), 1);
    }

    #[test]
    fn disabled_alert_kind_is_dropped() {
        let mut e = NotifyEngine::new();
        let mut s = settings();
        s.quiet_fullscreen = false;
        s.alerts.insert("new_connection".to_string(), false);
        let t0 = Instant::now();
        assert!(e.tick_at(&[conn("chrome.exe")], &s, t0).is_empty());
        // new_app is still enabled though
        let app_ev = ev("new_app", "chrome.exe", "", "1.2.3.4:443");
        assert_eq!(e.tick_at(&[app_ev], &s, t0).len(), 1);
    }

    #[test]
    fn notifications_off_drops_and_resets() {
        let mut e = NotifyEngine::new();
        let mut q = settings();
        q.quiet_mode = true;
        let t0 = Instant::now();
        e.tick_at(&[conn("chrome.exe")], &q, t0);
        // user turns notifications off entirely mid-quiet — state resets,
        // no digest ever comes back
        let mut off = settings();
        off.notifications = false;
        assert!(e.tick_at(&[], &off, t0).is_empty());
        let mut s = settings();
        s.quiet_fullscreen = false;
        assert!(e
            .tick_at(&[], &s, t0 + Duration::from_secs(300))
            .is_empty());
    }

    #[test]
    fn quiet_without_events_produces_no_digest() {
        let mut e = NotifyEngine::new();
        let mut q = settings();
        q.quiet_mode = true;
        let t0 = Instant::now();
        // quiet active but nothing happens at all
        e.tick_at(&[], &q, t0);
        e.tick_at(&[], &q, t0 + Duration::from_secs(100));
        let mut s = settings();
        s.quiet_fullscreen = false;
        assert!(e
            .tick_at(&[], &s, t0 + Duration::from_secs(300))
            .is_empty());
    }
}
