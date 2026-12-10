use stratum_types::*;

pub fn rules() -> Vec<RuleSpec> {
    vec![
        RuleSpec {
            id: "storage.ntfs.disable_last_access_and_8dot3".into(),
            title: "Disable NTFS Last-Access Timestamp & Legacy 8.3 Name Creation".into(),
            category: RuleCategory::Storage,
            tier: RiskTier::Tier1ProvenSafe,
            evidence_status: EvidenceStatus::BinaryAndTraceVerified,
            summary: "Eliminates redundant NTFS metadata writes on every file read and disables DOS 8.3 short-name generation.".into(),
            rationale: "Reduces unnecessary NVMe write amplification and metadata lock contention during asset-heavy game loads.".into(),
            tradeoff_warning: None,
            requires_reboot: true,
            cbs_servicing_safe: true,
            reversible: true,
            rollback_description: "Restores NtfsDisableLastAccessUpdate and NtfsDisable8dot3NameCreation.".into(),
            preconditions: vec![],
            conflicts_with: vec![],
            depends_on: vec![],
            anti_cheat_impact: AntiCheatImpact {
                affected: vec![],
                severity: AntiCheatSeverity::Safe,
                reason: "Standard fsutil / NTFS filesystem tuning parameters.".into(),
            },
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "fsutil behavior set disablelastaccess / disable8dot3".into(),
                sha256: None,
                summary: "Official NTFS performance guidance for high-IOPS volumes.".into(),
            }],
            actions: vec![
                ActionSpec::RegistrySet {
                    hive: RegistryHive::Hklm,
                    subkey: r"SYSTEM\CurrentControlSet\Control\FileSystem".into(),
                    value_name: "NtfsDisable8dot3NameCreation".into(),
                    value: RegistryValue::Dword(1),
                    requires_trusted_installer: false,
                },
                ActionSpec::RegistrySet {
                    hive: RegistryHive::Hklm,
                    subkey: r"SYSTEM\CurrentControlSet\Control\FileSystem".into(),
                    value_name: "NtfsDisableLastAccessUpdate".into(),
                    value: RegistryValue::Dword(0x8000_0001),
                    requires_trusted_installer: false,
                },
            ],
        },
        RuleSpec {
            id: "storage.nvme.msi_mode".into(),
            title: "Ensure MSI/MSI-X Enabled on Primary NVMe Controller".into(),
            category: RuleCategory::Storage,
            tier: RiskTier::Tier1ProvenSafe,
            evidence_status: EvidenceStatus::BinaryAndTraceVerified,
            summary: "Ensures stornvme.sys / NVMe controllers use MSI-X queues instead of shared legacy IRQs.".into(),
            rationale: "Prevents storport.sys DPC spikes during DirectStorage / open-world texture streaming.".into(),
            tradeoff_warning: None,
            requires_reboot: true,
            cbs_servicing_safe: true,
            reversible: true,
            rollback_description: "Restores original NVMe controller MSISupported value.".into(),
            preconditions: vec![],
            conflicts_with: vec![],
            depends_on: vec![],
            anti_cheat_impact: AntiCheatImpact {
                affected: vec![],
                severity: AntiCheatSeverity::Safe,
                reason: "Standard NVMe PCIe interrupt configuration.".into(),
            },
            evidence: vec![EvidenceRef {
                kind: EvidenceSourceKind::MicrosoftDocumentation,
                reference: "NVMe Storport MSI-X multi-queue architecture".into(),
                sha256: None,
                summary: "NVMe requires MSI-X for per-core submission/completion queues.".into(),
            }],
            actions: vec![ActionSpec::DeviceMsiMode {
                device_class: DeviceClassTarget::NvmeController,
                enable_msi: true,
                message_limit: None,
            }],
        },
    ]
}
