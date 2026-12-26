//! Background system watcher — the macOS analogue of the Windows watchdog.
//! One thread, cheap checks every 5 s, heavy ones less often. Anything that
//! changed WITHOUT FreekTweak doing it (see `note_internal_change`) becomes
//! an alert event consumed by the notification layer.
//!
//! Watched: /etc/hosts, DNS configuration, system proxy, Application
//! Firewall state, startup items, ARP neighbours, plus daily update checks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

fn hash(s: &str) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn dns_config() -> String {
    super::admin::output("scutil", &["--dns"])
        .lines()
        .filter(|l| l.contains("nameserver["))
        .map(|l| l.trim().to_string())
        .collect::<Vec<_>>()
        .join(";")
}

fn proxy_config() -> String {
    let mut out = String::new();
    for svc in ["Wi-Fi", "Ethernet"] {
        for kind in ["webproxy", "securewebproxy", "socksfirewallproxy"] {
            let o = super::admin::output("networksetup", &[&format!("-get{}", kind), svc]);
            out.push_str(&format!("{svc}/{kind}:{o};"));
        }
    }
    out
}

fn arp_snapshot() -> String {
    let out = super::admin::output("arp", &["-a"]);
    let mut v: Vec<String> = out
        .lines()
        .filter_map(|l| {
            // "? (192.168.1.1) at aa:bb:cc:dd:ee:ff on en0 ..."
            let ip = l.split('(').nth(1)?.split(')').next()?.to_string();
            let mac = l.split(" at ").nth(1)?.split(' ').next()?.to_string();
            if mac == "(incomplete)" || mac.contains("ff:ff:ff:ff") {
                return None;
            }
            Some(format!("{ip}={mac}"))
        })
        .collect();
    v.sort();
    v.join(";")
}

struct State {
    hosts: u64,
    dns: u64,
    proxy: u64,
    fw: u64,
    autorun: u64,
    arp: u64,
}

fn state() -> &'static Mutex<Option<State>> {
    static S: OnceLock<Mutex<Option<State>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// Refresh baselines silently — called after WE mutate the system ourselves
/// so the watcher does not report our own edits as intrusions.
pub fn note_internal_change() {
    if let Some(s) = state().lock().unwrap().as_mut() {
        s.hosts = hash(&super::hosts::foreign_content());
        s.dns = hash(&dns_config());
        s.proxy = hash(&proxy_config());
        s.autorun = hash(&super::autorun::snapshot());
    }
}

static STARTED: AtomicBool = AtomicBool::new(false);

pub fn ensure_started() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // initial baselines — never alert on what existed before launch
        {
            let mut g = state().lock().unwrap();
            *g = Some(State {
                hosts: hash(&super::hosts::foreign_content()),
                dns: hash(&dns_config()),
                proxy: hash(&proxy_config()),
                fw: hash(&format!(
                    "{}{}",
                    super::pfctl::appfw_state(),
                    super::pfctl::stealth_state()
                )),
                autorun: hash(&super::autorun::snapshot()),
                arp: hash(&arp_snapshot()),
            });
        }
        let mut tick: u64 = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            tick += 1;

            // every 5 s: hosts (cheap file read)
            let h = hash(&super::hosts::foreign_content());
            let changed = {
                let mut g = state().lock().unwrap();
                if let Some(s) = g.as_mut() {
                    if s.hosts != h {
                        s.hosts = h;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if changed {
                super::stats::push_event("hosts_change", "/etc/hosts", "", "hosts file modified");
                super::events::log("system", "", 0, "", "", "hosts file modified externally");
            }

            // every 30 s: dns + proxy + firewall state
            if tick % 6 == 0 {
                let d = hash(&dns_config());
                let p = hash(&proxy_config());
                let f = hash(&format!(
                    "{}{}",
                    super::pfctl::appfw_state(),
                    super::pfctl::stealth_state()
                ));
                let mut g = state().lock().unwrap();
                if let Some(s) = g.as_mut() {
                    if s.dns != d {
                        s.dns = d;
                        super::stats::push_event("dns_change", "DNS", "", "DNS configuration changed");
                        super::events::log("system", "", 0, "", "", "DNS configuration changed");
                    }
                    if s.proxy != p {
                        s.proxy = p;
                        super::stats::push_event("proxy_change", "proxy", "", "system proxy settings changed");
                        super::events::log("system", "", 0, "", "", "system proxy settings changed");
                    }
                    if s.fw != f {
                        s.fw = f;
                        super::stats::push_event("firewall_change", "firewall", "", "Application Firewall state changed");
                        super::events::log("system", "", 0, "", "", "Application Firewall state changed");
                    }
                }
            }

            // every 60 s: autoruns
            if tick % 12 == 0 {
                let a = hash(&super::autorun::snapshot());
                let mut g = state().lock().unwrap();
                if let Some(s) = g.as_mut() {
                    if s.autorun != a {
                        s.autorun = a;
                        drop(g);
                        super::stats::push_event("autorun_change", "startup", "", "startup items changed");
                        super::events::log("system", "", 0, "", "", "startup items changed");
                    }
                }
            }

            // every 30 s: LAN devices via arp
            if tick % 6 == 3 {
                let snap = arp_snapshot();
                let cur = hash(&snap);
                let mut g = state().lock().unwrap();
                if let Some(s) = g.as_mut() {
                    if s.arp != cur {
                        // report which IPs appeared
                        let old = s.arp;
                        s.arp = cur;
                        drop(g);
                        let _ = old;
                        super::stats::push_event("net_device", "LAN", "", "network device list changed");
                        super::events::log("system", "", 0, "", "", "network device list changed");
                    }
                }
            }

            // startup + daily update check (tick 6 ≈ 30 s after launch)
            let settings = super::settings::load();
            if settings.update_check && (tick == 6 || tick % 17280 == 0) {
                if let Ok(info) = super::updater::check() {
                    if info.newer {
                        super::stats::push_event(
                            "update_available",
                            "FreekTweak",
                            "",
                            &format!("{} → {}", info.current, info.tag),
                        );
                        super::events::log(
                            "update",
                            "FreekTweak",
                            0,
                            "",
                            "",
                            &format!("new version {}", info.tag),
                        );
                    }
                }
            }
        }
    });
}
