use std::collections::{HashMap, HashSet};

use stratum_types::*;

pub const TIER4_CONFIRM_TOKEN: &str = "CONFIRM-TIER4";

pub fn diagnose(
    fp: &HardwareFingerprint,
    probe: Option<&ProbeReport>,
) -> Vec<DiagnosticFinding> {
    let mut findings = Vec::new();

    for gpu in &fp.gpus {
        if !gpu.msi_enabled {
            findings.push(DiagnosticFinding {
                code: "DIAG_GPU_MSI_OFF".into(),
                severity: FindingSeverity::Critical,
                title: format!("GPU '{}' is not using MSI/MSI-X", gpu.name),
                detail: "Line-based shared interrupts increase GPU ISR/DPC wait latency.".into(),
                recommended_rule_ids: vec!["kernel.irq.gpu_msi_mode".into()],
                manual_action: None,
            });
        }
        if gpu.rebar_enabled == Some(false) {
            findings.push(DiagnosticFinding {
                code: "DIAG_REBAR_OFF".into(),
                severity: FindingSeverity::Warning,
                title: format!("Resizable BAR is OFF on '{}'", gpu.name),
                detail: "CPU is restricted to a 256 MB VRAM aperture window instead of full VRAM.".into(),
                recommended_rule_ids: if fp.uefi.bios_vendor == BiosVendor::AmiAptio {
                    vec!["uefi.ami.enable_rebar_above4g".into()]
                } else {
                    vec![]
                },
                manual_action: Some(
                    "Enable Above 4G Decoding and Re-Size BAR Support in UEFI BIOS.".into(),
                ),
            });
        }
    }

    for usb in &fp.usb_controllers {
        if usb.attached_high_polling_hid
            && (usb.root_origin == UsbRootOrigin::Chipset || usb.shared_with_bandwidth_devices)
        {
            findings.push(DiagnosticFinding {
                code: "DIAG_USB_HIGH_POLL_CONTENTION".into(),
                severity: FindingSeverity::Critical,
                title: format!("High-polling mouse shares chipset/busy xHCI '{}'", usb.name),
                detail: "4K/8K mice sharing chipset lanes or webcam/DAC hubs trigger camera-pan micro-stutters.".into(),
                recommended_rule_ids: vec![
                    "usb.xhci.msi_mode".into(),
                    "kernel.irq.isolate_gpu_nic_usb_affinity".into(),
                ],
                manual_action: Some(
                    "Move your mouse dongle/cable to a rear motherboard USB port routed directly to the CPU.".into(),
                ),
            });
        }
    }

    if fp.cpu.topology_class == CpuTopologyClass::DualCcdX3d {
        findings.push(DiagnosticFinding {
            code: "DIAG_DUAL_CCD_X3D_INVARIANT".into(),
            severity: FindingSeverity::Info,
            title: "Dual-CCD AMD X3D detected — enforcing V-Cache CCD0 parking invariant".into(),
            detail: "Core parking unpark-all and Game Bar removal are automatically blocked to prevent cross-CCD Infinity Fabric hops.".into(),
            recommended_rule_ids: vec!["power.x3d.preserve_balanced_parking".into()],
            manual_action: Some(
                "Consider enabling the opt-in <5 MB Stratum Session Isolation Engine for strict CCD0 CPU Sets pinning.".into(),
            ),
        });
    }

    if let (Some(actual), Some(rated)) = (fp.uefi.memory_speed_mhz, fp.uefi.memory_rated_xmp_mhz)
        && actual + 200 < rated
    {
        findings.push(DiagnosticFinding {
            code: "DIAG_RAM_BELOW_XMP_EXPO".into(),
            severity: FindingSeverity::Critical,
            title: format!("RAM running at {actual} MT/s (rated XMP/EXPO: {rated} MT/s)"),
            detail: "Memory is running at JEDEC fallback speed, severely penalizing 1% and 0.1% lows.".into(),
            recommended_rule_ids: vec![],
            manual_action: Some("Enable XMP/EXPO/DOCP profile in UEFI BIOS.".into()),
        });
    }

    if let Some(p) = probe {
        if p.max_dpc_us > 500.0 {
            let culprit = p
                .dpc_stats
                .iter()
                .max_by(|a, b| a.max_us.total_cmp(&b.max_us))
                .map(|d| format!("{} ({:.0} us max)", d.module_name, d.max_us))
                .unwrap_or_else(|| "unknown driver".into());
            findings.push(DiagnosticFinding {
                code: "DIAG_DPC_SPIKE".into(),
                severity: FindingSeverity::Critical,
                title: format!("High kernel DPC spike detected: {culprit}"),
                detail: format!(
                    "Observed max DPC {:.1} us exceeds 500 us real-time pacing budget.",
                    p.max_dpc_us
                ),
                recommended_rule_ids: vec![
                    "kernel.irq.gpu_msi_mode".into(),
                    "kernel.irq.isolate_gpu_nic_usb_affinity".into(),
                    "network.nic.disable_eee_power_saving".into(),
                ],
                manual_action: Some(format!("Inspect or update offending driver module: {culprit}")),
            });
        }
        if p.duration_seconds > 0 {
            let dur_s = f64::from(p.duration_seconds);
            let dur_ms = dur_s * 1000.0;
            for drv in &p.dpc_stats {
                let dpc_per_sec = (drv.count as f64) / dur_s;
                let core_share_pct = (drv.total_ms / dur_ms) * 100.0;
                if dpc_per_sec > 5000.0 || core_share_pct > 1.5 {
                    findings.push(DiagnosticFinding {
                        code: "DIAG_DPC_STORM".into(),
                        severity: FindingSeverity::Warning,
                        title: format!(
                            "Sustained DPC interrupt storm in {}: {:.0} DPC/s ({:.2}% of a CPU core)",
                            drv.module_name, dpc_per_sec, core_share_pct
                        ),
                        detail: format!(
                            "Even with low single-DPC max ({:.1} us), {} executed {} DPCs totaling {:.1} ms over {}s. Common causes: shared high-polling USB xHCI hubs or unmoderated NICs.",
                            drv.max_us, drv.module_name, drv.count, drv.total_ms, p.duration_seconds
                        ),
                        recommended_rule_ids: vec![
                            "usb.xhci.msi_mode".into(),
                            "kernel.irq.isolate_gpu_nic_usb_affinity".into(),
                        ],
                        manual_action: Some(format!(
                            "Audit devices backed by {} (move 4K/8K mouse to dedicated xHCI controller; verify NIC Interrupt Moderation & RSS).",
                            drv.module_name
                        )),
                    });
                }
            }
        }
        if let Some(pm) = &p.presentmon
            && pm.independent_flip_ratio < 0.90
        {
            findings.push(DiagnosticFinding {
                code: "DIAG_DWM_COMPOSED_PRESENT".into(),
                severity: FindingSeverity::Warning,
                title: format!(
                    "Low Independent Flip ratio ({:.0}%) on {}",
                    pm.independent_flip_ratio * 100.0,
                    pm.process_name
                ),
                detail: "Frames are falling back through DWM composition instead of DirectFlip/Independent Flip.".into(),
                recommended_rule_ids: vec!["gpu.win11.optimizations_windowed_games".into()],
                manual_action: Some(
                    "Check conflicting overlays or A/B test MPO override if multi-monitor stutter persists.".into(),
                ),
            });
        }
    }

    findings
}

pub fn solve_plan(
    fp: &HardwareFingerprint,
    probe: Option<&ProbeReport>,
    request: &PlanRequest,
    catalog: &[RuleSpec],
) -> ResolvedPlan {
    let findings = diagnose(fp, probe);
    let by_id: HashMap<&str, &RuleSpec> = catalog.iter().map(|r| (r.id.as_str(), r)).collect();

    let candidate_ids: Vec<String> = if request.selected_rule_ids.is_empty() {
        match request.path {
            OptimizationPath::NewPgos => select_pgos_candidates(fp, &findings, request, catalog),
            OptimizationPath::OgClassic => catalog
                .iter()
                .filter(|r| r.tier <= request.max_tier)
                .map(|r| r.id.clone())
                .collect(),
        }
    } else {
        request.selected_rule_ids.clone()
    };

    let mut blocked = Vec::new();
    let mut accepted: Vec<&RuleSpec> = Vec::new();
    let mut accepted_ids: HashSet<String> = HashSet::new();

    for id in &candidate_ids {
        let Some(rule) = by_id.get(id.as_str()).copied() else {
            blocked.push(BlockedRule {
                rule_id: id.clone(),
                reasons: vec![BlockReason::MissingDependency(format!("unknown rule '{id}'"))],
            });
            continue;
        };

        let mut reasons = Vec::new();

        if rule.evidence_status == EvidenceStatus::DebunkedPlacebo {
            reasons.push(BlockReason::DebunkedPlaceboRejected);
        }
        if rule.tier > request.max_tier {
            reasons.push(BlockReason::ExceedsMaxTier {
                rule_tier: rule.tier,
                allowed_max: request.max_tier,
            });
        }
        if rule.tier == RiskTier::Tier3SecurityAntiCheatTradeoff
            && !request.acknowledged_tier3_security
        {
            reasons.push(BlockReason::MissingTier3Acknowledgement);
        }
        if rule.tier == RiskTier::Tier4ExtremeRed
            && request.acknowledged_tier4_typed_confirm.as_deref() != Some(TIER4_CONFIRM_TOKEN)
        {
            reasons.push(BlockReason::MissingTier4TypedConfirmation);
        }
        if !rule.cbs_servicing_safe && !request.allow_cbs_breaking {
            reasons.push(BlockReason::CbsServicingInvariant);
        }

        for pre in &rule.preconditions {
            if let Some(msg) = check_precondition(pre, fp) {
                reasons.push(BlockReason::PreconditionFailed(msg));
            }
        }

        if let Some(ac_conflict) = check_anti_cheat_conflict(rule, fp, request) {
            reasons.push(ac_conflict);
        }

        for conflict_id in &rule.conflicts_with {
            if accepted_ids.contains(conflict_id) {
                reasons.push(BlockReason::MutuallyExclusiveWith(conflict_id.clone()));
            }
        }

        if reasons.is_empty() {
            accepted_ids.insert(rule.id.clone());
            accepted.push(rule);
        } else {
            blocked.push(BlockedRule {
                rule_id: rule.id.clone(),
                reasons,
            });
        }
    }

    // Topological ordering for dependencies (drop any rule whose dependency was blocked).
    let mut ordered = Vec::new();
    let mut visited = HashSet::new();
    let accepted_map: HashMap<&str, &RuleSpec> =
        accepted.iter().map(|r| (r.id.as_str(), *r)).collect();

    for rule in &accepted {
        let missing_dep = rule
            .depends_on
            .iter()
            .find(|dep| !accepted_map.contains_key(dep.as_str()));
        if let Some(dep) = missing_dep {
            blocked.push(BlockedRule {
                rule_id: rule.id.clone(),
                reasons: vec![BlockReason::MissingDependency(dep.clone())],
            });
            continue;
        }
        visit_topo(rule.id.as_str(), &accepted_map, &mut visited, &mut ordered);
    }

    let ordered_rules: Vec<&RuleSpec> = ordered
        .iter()
        .filter_map(|id| accepted_map.get(id.as_str()).copied())
        .collect();

    let requires_reboot = ordered_rules.iter().any(|r| r.requires_reboot);
    let cbs_servicing_intact = ordered_rules.iter().all(|r| r.cbs_servicing_safe);

    let mut mandatory_backups = vec!["stratum-ledger-prestate".into()];
    if ordered_rules
        .iter()
        .any(|r| r.category == RuleCategory::UefiBios)
    {
        mandatory_backups.push("uefi-full-nvram-backup".into());
    }
    if !cbs_servicing_intact {
        mandatory_backups.push("official-iso-recovery-media".into());
    }

    ResolvedPlan {
        path: request.path,
        fingerprint_hostname: fp.hostname.clone(),
        ordered_rule_ids: ordered,
        blocked_rules: blocked,
        findings,
        requires_reboot,
        cbs_servicing_intact,
        mandatory_backups_required: mandatory_backups,
    }
}

fn select_pgos_candidates(
    fp: &HardwareFingerprint,
    findings: &[DiagnosticFinding],
    request: &PlanRequest,
    catalog: &[RuleSpec],
) -> Vec<String> {
    let mut set = HashSet::new();
    let mut ids = Vec::new();

    for f in findings {
        for rec in &f.recommended_rule_ids {
            if set.insert(rec.clone()) {
                ids.push(rec.clone());
            }
        }
    }

    for rule in catalog {
        if rule.tier == RiskTier::Tier1ProvenSafe
            && rule.tier <= request.max_tier
            && rule
                .preconditions
                .iter()
                .all(|p| check_precondition(p, fp).is_none())
            && set.insert(rule.id.clone())
        {
            ids.push(rule.id.clone());
        }
    }
    ids
}

fn check_precondition(pre: &Precondition, fp: &HardwareFingerprint) -> Option<String> {
    match pre {
        Precondition::RequiresDesktop | Precondition::RequiresNotLaptop => {
            if fp.uefi.is_laptop_or_oem_battery {
                Some("laptop/battery platform detected; desktop-only rule skipped".into())
            } else {
                None
            }
        }
        Precondition::MinBuild(min) => {
            if fp.os.build_number < *min {
                Some(format!(
                    "requires Windows build >= {min}, observed {}",
                    fp.os.build_number
                ))
            } else {
                None
            }
        }
        Precondition::CpuTopologyIn(allowed) => {
            if allowed.contains(&fp.cpu.topology_class) {
                None
            } else {
                Some(format!(
                    "CPU topology {:?} not in required set {:?}",
                    fp.cpu.topology_class, allowed
                ))
            }
        }
        Precondition::CpuTopologyNotIn(banned) => {
            if banned.contains(&fp.cpu.topology_class) {
                Some(format!(
                    "unsafe for CPU topology {:?}",
                    fp.cpu.topology_class
                ))
            } else {
                None
            }
        }
        Precondition::RequiresAmiBios => {
            if fp.uefi.bios_vendor == BiosVendor::AmiAptio {
                None
            } else {
                Some(format!(
                    "requires AMI Aptio BIOS, observed {:?}",
                    fp.uefi.bios_vendor
                ))
            }
        }
        Precondition::RequiresNvidiaGpu => {
            if fp.gpus.iter().any(|g| g.vendor == GpuVendor::Nvidia) {
                None
            } else {
                Some("no NVIDIA GPU detected".into())
            }
        }
        Precondition::RequiresAmdGpu => {
            if fp.gpus.iter().any(|g| g.vendor == GpuVendor::Amd) {
                None
            } else {
                Some("no AMD GPU detected".into())
            }
        }
        Precondition::RequiresDiagnosticTrigger(_) => None,
    }
}

fn check_anti_cheat_conflict(
    rule: &RuleSpec,
    fp: &HardwareFingerprint,
    request: &PlanRequest,
) -> Option<BlockReason> {
    match rule.anti_cheat_impact.severity {
        AntiCheatSeverity::Safe => None,
        AntiCheatSeverity::BlocksLaunchIfInstalled => {
            if request.allow_anti_cheat_conflicts {
                return None;
            }
            let conflicts: Vec<AntiCheatKind> = fp
                .anti_cheats
                .iter()
                .filter(|ac| ac.installed && rule.anti_cheat_impact.affected.contains(&ac.kind))
                .map(|ac| ac.kind)
                .collect();
            if conflicts.is_empty() {
                None
            } else {
                Some(BlockReason::AntiCheatConflict {
                    anti_cheats: conflicts,
                    reason: rule.anti_cheat_impact.reason.clone(),
                })
            }
        }
        AntiCheatSeverity::DriverConflictWhileRunning => {
            // Even with overrides, NEVER allow loading SCEWIN while an anti-cheat service is actively running!
            let running: Vec<AntiCheatKind> = fp
                .anti_cheats
                .iter()
                .filter(|ac| ac.service_running && rule.anti_cheat_impact.affected.contains(&ac.kind))
                .map(|ac| ac.kind)
                .collect();
            if running.is_empty() {
                None
            } else {
                Some(BlockReason::AntiCheatConflict {
                    anti_cheats: running,
                    reason: format!(
                        "ACTIVE anti-cheat kernel driver running: {}. Stop/reboot out of anti-cheat or use Pre-Boot UEFI fallback.",
                        rule.anti_cheat_impact.reason
                    ),
                })
            }
        }
    }
}

fn visit_topo<'a>(
    id: &'a str,
    map: &HashMap<&'a str, &'a RuleSpec>,
    visited: &mut HashSet<&'a str>,
    out: &mut Vec<String>,
) {
    if !visited.insert(id) {
        return;
    }
    if let Some(rule) = map.get(id) {
        for dep in &rule.depends_on {
            visit_topo(dep.as_str(), map, visited, out);
        }
        out.push(rule.id.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_x3d_vanguard_pc() -> HardwareFingerprint {
        HardwareFingerprint {
            schema_version: 1,
            hostname: "TEST-X3D-RIG".into(),
            os: OsInfo {
                edition: "Windows 11 Pro".into(),
                build_number: 26100,
                ubr: 3476,
                is_ltsc: false,
                is_admin: true,
                active_power_scheme_guid: Some("381b4222-f694-41f0-9685-ff5bb260df2e".into()),
                game_bar_installed: true,
                amd_3d_vcache_service_present: true,
            },
            cpu: CpuInfo {
                vendor: CpuVendor::Amd,
                brand: "AMD Ryzen 9 9950X3D".into(),
                physical_cores: 16,
                logical_processors: 32,
                topology_class: CpuTopologyClass::DualCcdX3d,
                cpu_set_groups: vec![],
                virtualization_enabled: true,
            },
            gpus: vec![GpuDevice {
                vendor: GpuVendor::Nvidia,
                name: "NVIDIA GeForce RTX 5090".into(),
                pnp_device_id: r"PCI\VEN_10DE&DEV_2B85".into(),
                driver_version: "572.60".into(),
                msi_enabled: false,
                msi_limit: None,
                interrupt_affinity_mask: None,
                rebar_enabled: Some(false),
                hags_enabled: Some(true),
                vram_mb: 32768,
            }],
            usb_controllers: vec![UsbControllerInfo {
                name: "AMD USB 3.10 eXtensible Host Controller".into(),
                pnp_device_id: r"PCI\VEN_1022&DEV_15B6".into(),
                root_origin: UsbRootOrigin::Chipset,
                msi_enabled: true,
                interrupt_affinity_mask: None,
                attached_high_polling_hid: true,
                shared_with_bandwidth_devices: true,
            }],
            network_adapters: vec![],
            uefi: UefiPosture {
                motherboard_vendor: "ASUS".into(),
                motherboard_model: "ROG CROSSHAIR X870E".into(),
                bios_vendor: BiosVendor::AmiAptio,
                bios_version: "1203".into(),
                secure_boot_enabled: true,
                tpm_2_0_present: true,
                vbs_running: true,
                hvci_running: true,
                memory_speed_mhz: Some(4800),
                memory_rated_xmp_mhz: Some(6000),
                is_laptop_or_oem_battery: false,
            },
            anti_cheats: vec![AntiCheatStatus {
                kind: AntiCheatKind::RiotVanguard,
                installed: true,
                service_running: true,
            }],
        }
    }

    #[test]
    fn dual_ccd_x3d_blocks_core_parking_disable_and_gamebar_removal() {
        let fp = sample_x3d_vanguard_pc();
        let catalog = stratum_catalog::all_rules();
        let req = PlanRequest {
            path: OptimizationPath::OgClassic,
            max_tier: RiskTier::Tier2FeatureTradeoff,
            selected_rule_ids: vec![
                "power.cpu.disable_core_parking_non_dual_ccd".into(),
                "debloat.remove_xbox_game_bar".into(),
                "power.x3d.preserve_balanced_parking".into(),
            ],
            acknowledged_tier3_security: false,
            acknowledged_tier4_typed_confirm: None,
            allow_cbs_breaking: false,
            allow_anti_cheat_conflicts: false,
        };
        let plan = solve_plan(&fp, None, &req, &catalog);
        assert!(plan
            .ordered_rule_ids
            .contains(&"power.x3d.preserve_balanced_parking".to_string()));
        assert!(!plan
            .ordered_rule_ids
            .contains(&"power.cpu.disable_core_parking_non_dual_ccd".to_string()));
        assert!(!plan
            .ordered_rule_ids
            .contains(&"debloat.remove_xbox_game_bar".to_string()));
        assert_eq!(plan.blocked_rules.len(), 2);
    }

    #[test]
    fn vanguard_blocks_vbs_disable_and_active_scewin_driver() {
        let fp = sample_x3d_vanguard_pc();
        let catalog = stratum_catalog::all_rules();
        let req = PlanRequest {
            path: OptimizationPath::OgClassic,
            max_tier: RiskTier::Tier4ExtremeRed,
            selected_rule_ids: vec![
                "security.vbs_hvci.disable".into(),
                "uefi.ami.disable_cpu_cstates".into(),
            ],
            acknowledged_tier3_security: true,
            acknowledged_tier4_typed_confirm: Some(TIER4_CONFIRM_TOKEN.into()),
            allow_cbs_breaking: false,
            allow_anti_cheat_conflicts: false,
        };
        let plan = solve_plan(&fp, None, &req, &catalog);
        assert!(plan.ordered_rule_ids.is_empty());
        assert_eq!(plan.blocked_rules.len(), 2);
    }

    #[test]
    fn pgos_diagnoses_msi_rebar_usb_and_xmp_bottlenecks() {
        let fp = sample_x3d_vanguard_pc();
        let findings = diagnose(&fp, None);
        let codes: Vec<&str> = findings.iter().map(|f| f.code.as_str()).collect();
        assert!(codes.contains(&"DIAG_GPU_MSI_OFF"));
        assert!(codes.contains(&"DIAG_REBAR_OFF"));
        assert!(codes.contains(&"DIAG_USB_HIGH_POLL_CONTENTION"));
        assert!(codes.contains(&"DIAG_RAM_BELOW_XMP_EXPO"));
    }

    #[test]
    fn pgos_detects_cohenpc_wdf_dpc_interrupt_storm_despite_low_max_dpc() {
        let fp = sample_x3d_vanguard_pc();
        let probe = ProbeReport {
            schema_version: 1,
            captured_at: chrono::Utc::now(),
            duration_seconds: 15,
            dpc_stats: vec![DriverLatencyStat {
                module_name: "Wdf01000.sys".into(),
                count: 160_684,
                mean_us: 2.37,
                p99_us: 12.0,
                max_us: 46.3,
                total_ms: 381.2,
            }],
            isr_stats: vec![],
            max_dpc_us: 69.6,
            max_isr_us: 82.6,
            context_switches_per_sec: 12000.0,
            presentmon: None,
            usb_jitter: None,
            etl_path: None,
        };
        let findings = diagnose(&fp, Some(&probe));
        assert!(findings.iter().any(|f| f.code == "DIAG_DPC_STORM"));
        assert!(!findings.iter().any(|f| f.code == "DIAG_DPC_SPIKE"));
    }
}
