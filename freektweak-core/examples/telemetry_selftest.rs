//! Live smoke test of the telemetry pipeline on this machine:
//! 1. which curated telemetry-relevant processes exist here (proc_status)
//! 2. whether the DNS cache correlates real connection endpoints to domains
//! 3. whether any live connection classifies as telemetry/ads/trackers
//!
//! Run: cargo run --example telemetry_selftest

fn main() {
    println!("== telemetry-relevant processes on this machine ==");
    let procs = freektweak_core::telemetry::proc_status();
    if procs.is_empty() {
        println!("  (none found)");
    }
    for p in &procs {
        println!(
            "  {:<32} {:<5} {:<9} block_out={} {}",
            p.name,
            p.kind,
            if p.running { format!("run x{}", p.instances) } else { "stopped".to_string() },
            p.block_out,
            p.path,
        );
    }

    println!("\n== live connections, domain resolution + classification ==");
    // warm the connection sampler + give the dns cache worker a refresh cycle
    let mut groups = freektweak_core::stats::conn_detail();
    for _ in 0..10 {
        if groups.iter().any(|g| g.conns.iter().any(|c| !c.remote.is_empty())) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1500));
        groups = freektweak_core::stats::conn_detail();
    }
    std::thread::sleep(std::time::Duration::from_millis(2500));
    let groups = freektweak_core::stats::conn_detail();
    let mut resolved = 0u32;
    let mut unresolved = 0u32;
    let mut classified = 0u32;
    let mut samples: Vec<String> = Vec::new();
    for g in &groups {
        for c in &g.conns {
            if c.remote.is_empty() {
                continue;
            }
            if c.host.is_empty() {
                unresolved += 1;
            } else {
                resolved += 1;
                if !c.cls.is_empty() {
                    classified += 1;
                    if samples.len() < 6 {
                        samples.push(format!("  {} → {} [{}] ({})", g.name, c.host, c.cls, c.remote));
                    }
                }
            }
        }
    }
    println!("  endpoints resolved to domains: {resolved}, unresolved: {unresolved}");
    println!("  telemetry/ads/tracker connections live now: {classified}");
    for s in samples {
        println!("{s}");
    }

    println!("\n== groups carrying telemetry classification ==");
    for g in groups.iter().filter(|g| !g.kind.is_empty() || g.tel > 0) {
        println!(
            "  {:<32} kind={:<6} tel_hits={}",
            g.name,
            if g.kind.is_empty() { "-" } else { &g.kind },
            g.tel
        );
    }
    println!("\nSELFTEST DONE");
}
