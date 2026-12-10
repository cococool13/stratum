use stratum_types::*;

pub fn rules() -> Vec<RuleSpec> {
    vec![
        RuleSpec {
            id: "uefi.ami.disable_cpu_cstates".into(),
            title: "AMI UEFI Direct Edit: Disable Deep CPU C-States (SCEWIN / Pre-Boot)".into(),
            category: RuleCategory::UefiBios,
            tier: RiskTier::Tier4ExtremeRed,
            evidence_status: EvidenceStatus::HardwareConditional,
            summary: "Modifies AMI BIOS NVRAM CPU C-States setting directly with mandatory full NVRAM backup, anti-cheat pre-check, and driver cleanup.".into(),
            rationale: "Eliminates deep hardware C6/C10 core wake latency spikes when OS-level power tweaks are insufficient.".into(),
            tradeoff_warning: Some("TIER 4 RED RISK: Writes motherboard UEFI NVRAM. Can require Clear CMOS if unstable; refuses to execute while Vanguard/FACEIT/Javelin/EAC is active and unloads amifldrv64.sys immediately after write.".into()),
            requires_reboot: true,
            cbs_servicing_safe: true,
            reversible: true,
            rollback_description: "Imports SHA-256 verified pre-write nvram.txt backup or resets BIOS via Clear CMOS.".into(),
            preconditions: vec![Precondition::RequiresDesktop, Precondition::RequiresAmiBios],
            conflicts_with: vec![],
            depends_on: vec![],
            anti_cheat_impact: AntiCheatImpact {
                affected: vec![
                    AntiCheatKind::RiotVanguard,
                    AntiCheatKind::FaceitAc,
                    AntiCheatKind::EaJavelin,
                    AntiCheatKind::EasyAntiCheat,
                ],
                severity: AntiCheatSeverity::DriverConflictWhileRunning,
                reason: "AMI SCEWIN loads amifldrv64.sys; Stratum blocks execution if any anti-cheat service is active and deletes the driver before next boot (or exports pre-boot UEFI script).".into(),
            },
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::OpenSourceAudit,
                reference: "AMI Aptio V SCEWIN NVRAM variable interface + Pre-Boot UEFI setup_var".into(),
                sha256: None,
                summary: "Direct AMI NVRAM editing with mandatory backup, diffing, and driver cleanup.".into(),
            }],
            actions: vec![ActionSpec::UefiScewinVariable {
                setup_question: "Global C-state Control".into(),
                desired_option: "Disabled".into(),
                preboot_fallback_note: "For AMD CBS / HVCI-locked boards, export Pre-Boot UEFI script or toggle AMD CBS -> CPU Common Options -> Global C-state Control = Disabled.".into(),
            }],
        },
        RuleSpec {
            id: "uefi.ami.enable_rebar_above4g".into(),
            title: "AMI UEFI Direct Edit: Enable Above 4G Decoding & Resizable BAR".into(),
            category: RuleCategory::UefiBios,
            tier: RiskTier::Tier4ExtremeRed,
            evidence_status: EvidenceStatus::BinaryAndTraceVerified,
            summary: "Enables Above 4G Decoding and Re-Size BAR Support in AMI UEFI NVRAM when read-only auditor detects ReBAR is OFF.".into(),
            rationale: "Unlocks full CPU-to-VRAM aperture mapping for modern DX12/Vulkan games, eliminating 256 MB BAR staging bottlenecks.".into(),
            tradeoff_warning: Some("TIER 4 RED RISK: Writes motherboard UEFI NVRAM; requires UEFI boot mode (CSM disabled). Mandatory NVRAM backup enforced.".into()),
            requires_reboot: true,
            cbs_servicing_safe: true,
            reversible: true,
            rollback_description: "Restores pre-write nvram.txt backup or disables ReBAR in BIOS.".into(),
            preconditions: vec![Precondition::RequiresDesktop, Precondition::RequiresAmiBios],
            conflicts_with: vec![],
            depends_on: vec![],
            anti_cheat_impact: AntiCheatImpact {
                affected: vec![
                    AntiCheatKind::RiotVanguard,
                    AntiCheatKind::FaceitAc,
                    AntiCheatKind::EaJavelin,
                    AntiCheatKind::EasyAntiCheat,
                ],
                severity: AntiCheatSeverity::DriverConflictWhileRunning,
                reason: "SCEWIN driver must never be loaded while kernel anti-cheats are running; use Pre-Boot UEFI fallback if HVCI or anti-cheat blocks SCEWIN.".into(),
            },
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "PCIe Resizable BAR Capability & WDDM Large BAR Support".into(),
                sha256: None,
                summary: "Eliminates 256 MB CPU-visible VRAM window bottleneck.".into(),
            }],
            actions: vec![
                ActionSpec::UefiScewinVariable {
                    setup_question: "Above 4G Decoding".into(),
                    desired_option: "Enabled".into(),
                    preboot_fallback_note: "BIOS -> PCI Subsystem Settings -> Above 4G Decoding = Enabled.".into(),
                },
                ActionSpec::UefiScewinVariable {
                    setup_question: "Re-Size BAR Support".into(),
                    desired_option: "Auto".into(),
                    preboot_fallback_note: "BIOS -> PCI Subsystem Settings -> Re-Size BAR Support = Auto/Enabled.".into(),
                },
            ],
        },
    ]
}
