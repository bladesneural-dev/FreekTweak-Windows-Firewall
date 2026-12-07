//! Windows Update blocker, modelled on Windows Update Blocker (WUB):
//! flip the update-related services to disabled, set the update policy keys,
//! and disable the update scheduled tasks. One click to block, one to restore.

use super::regutil::{DwordTweak, Hive};
use super::svcutil::{ServiceTweak, SERVICE_AUTO, SERVICE_DEMAND};
use super::{CoreResult, TweakState};

struct UpdSvc {
    name: &'static str,
    default_start: u32,
}

const SERVICES: &[UpdSvc] = &[
    UpdSvc { name: "wuauserv", default_start: SERVICE_DEMAND },
    UpdSvc { name: "UsoSvc", default_start: SERVICE_AUTO },
    UpdSvc { name: "WaaSMedicSvc", default_start: SERVICE_DEMAND },
    UpdSvc { name: "bits", default_start: SERVICE_DEMAND },
];

const TASKS: &[&str] = &[
    r"\Microsoft\Windows\WindowsUpdate\Scheduled Start",
    r"\Microsoft\Windows\UpdateOrchestrator\Schedule Scan",
    r"\Microsoft\Windows\UpdateOrchestrator\Schedule Scan Static Task",
    r"\Microsoft\Windows\WaaSMedic\PerformRemediation",
];

fn policy_tweak() -> DwordTweak {
    DwordTweak {
        hive: Hive::LocalMachine,
        path: r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU",
        name: "NoAutoUpdate",
        on_value: 1,
        off_value: Some(0),
    }
}

fn set_service(s: &UpdSvc, block: bool) {
    let tw = ServiceTweak { name: s.name, default_start: s.default_start };
    // Writes the service Start value in the registry directly.
    let _ = tw.apply(block);
}

/// True once updates are considered blocked (policy set AND wuauserv disabled).
pub fn status() -> TweakState {
    let policy = policy_tweak().read_state();
    let wu = ServiceTweak { name: "wuauserv", default_start: SERVICE_DEMAND }.read_state();
    match (policy, wu) {
        (TweakState::On, TweakState::On) => TweakState::On,
        (TweakState::Unknown, _) | (_, TweakState::Unknown) => TweakState::Unknown,
        _ => TweakState::Off,
    }
}

pub fn block() -> CoreResult<()> {
    policy_tweak().apply(true)?;
    for s in SERVICES {
        set_service(s, true);
    }
    for t in TASKS {
        let _ = super::privacy_task_apply(t, true);
    }
    super::watch::note_internal_change();
    super::events::log("updates", "Windows Update", 0, "", "", "blocked");
    Ok(())
}

pub fn unblock() -> CoreResult<()> {
    policy_tweak().apply(false)?;
    for s in SERVICES {
        set_service(s, false);
    }
    for t in TASKS {
        let _ = super::privacy_task_apply(t, false);
    }
    super::watch::note_internal_change();
    super::events::log("updates", "Windows Update", 0, "", "", "unblocked");
    Ok(())
}
