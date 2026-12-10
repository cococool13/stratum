use serde::{Deserialize, Serialize};
use stratum_types::*;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum VhdxError {
    #[error("Native Boot VHDX requires Windows Pro, Enterprise, or IoT LTSC (not Home)")]
    HomeEditionUnsupported,
    #[error("VHDX size must be >= 40 GB (requested {0} GB)")]
    SizeTooSmall(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VhdxCommandSequence {
    pub setup_commands: Vec<String>,
    pub instant_rollback_commands: Vec<String>,
    pub anti_cheat_advisory: String,
}

/// Generates exact bare-metal Native Boot VHDX parent/differencing disk & BCD commands
/// for zero-hypervisor 2-second rollback and true Stock-vs-Stratum A/B benchmarking
/// without ever modifying the user's primary C: Windows installation.
pub fn build_vhdx_ab_lab(
    plan: &VhdxLabPlan,
    edition: WindowsEdition,
) -> Result<VhdxCommandSequence, VhdxError> {
    if edition == WindowsEdition::Win11Home {
        return Err(VhdxError::HomeEditionUnsupported);
    }
    if plan.size_gb < 40 {
        return Err(VhdxError::SizeTooSmall(plan.size_gb));
    }

    let size_mb = u64::from(plan.size_gb) * 1024;
    let setup_commands = vec![
        format!(
            "diskpart: create vdisk file=\"{}\" maximum={size_mb} type=fixed",
            plan.parent_vhdx_path
        ),
        "DISM /Apply-Image /ImageFile:<official_install.wim> /Index:1 /ApplyDir:<mounted_parent>:\\".to_string(),
        format!(
            "diskpart: create vdisk file=\"{}\" parent=\"{}\"",
            plan.child_diff_vhdx_path, plan.parent_vhdx_path
        ),
        format!(
            "bcdboot <mounted_child>:\\Windows /d /addlast && bcdedit /set {{new_guid}} description \"{}\"",
            plan.boot_entry_label
        ),
    ];

    let instant_rollback_commands = vec![
        "Boot back into your untouched primary Windows installation".into(),
        format!("del /f /q \"{}\"", plan.child_diff_vhdx_path),
        format!(
            "diskpart: create vdisk file=\"{}\" parent=\"{}\"",
            plan.child_diff_vhdx_path, plan.parent_vhdx_path
        ),
    ];

    let anti_cheat_advisory = if plan.anti_cheat_verified_gate {
        "Anti-cheat gate verified for this host.".into()
    } else {
        "UNVERIFIED GATE: Native Boot VHDX runs bare-metal (zero hypervisor), but Riot Vanguard / FACEIT / EA Javelin must be empirically smoke-tested on this host before relying on VHDX for ranked play.".into()
    };

    Ok(VhdxCommandSequence {
        setup_commands,
        instant_rollback_commands,
        anti_cheat_advisory,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn vhdx_lab_rejects_home_edition_and_generates_instant_rollback() {
        let plan = VhdxLabPlan {
            parent_vhdx_path: r"D:\StratumLab\Stock-Win11-Parent.vhdx".into(),
            child_diff_vhdx_path: r"D:\StratumLab\Stratum-Child-Diff.vhdx".into(),
            size_gb: 80,
            boot_entry_label: "Stratum Bare-Metal A/B Lab".into(),
            anti_cheat_verified_gate: false,
        };
        assert!(matches!(
            build_vhdx_ab_lab(&plan, WindowsEdition::Win11Home),
            Err(VhdxError::HomeEditionUnsupported)
        ));
        let seq = build_vhdx_ab_lab(&plan, WindowsEdition::Win11Pro).expect("vhdx lab seq");
        assert_eq!(seq.setup_commands.len(), 4);
        assert_eq!(seq.instant_rollback_commands.len(), 3);
    }
}
