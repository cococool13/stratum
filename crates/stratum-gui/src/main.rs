#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui;
use stratum_types::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Overview,
    Rules,
    Myths,
    Uefi,
    Gpu,
    IsoVhdx,
    Session,
}

struct StratumApp {
    tab: NavTab,
    path_mode: OptimizationPath,
    max_tier: RiskTier,
    ack_tier3: bool,
    tier4_confirm: String,
    allow_cbs_breaking: bool,
    allow_ac_conflicts: bool,
    fingerprint: HardwareFingerprint,
    fingerprint_source: String,
    catalog: Vec<RuleSpec>,
    myths: Vec<MythEntry>,
    selected_rules: BTreeSet<String>,
    category_filter: Option<RuleCategory>,
    iso_edition: WindowsEdition,
    iso_profile: IsoProfile,
    iso_account: String,
    iso_allow_cbs_break: bool,
    gpu_vendor: GpuVendor,
    status_log: String,
    last_plan: Option<ResolvedPlan>,
}

impl StratumApp {
    fn new() -> Self {
        let catalog = stratum_catalog::all_rules();
        let myths = stratum_catalog::all_myths();

        let (fingerprint, source) = match stratum_probe::collect_live_fingerprint() {
            Ok(fp) => (fp, "Live Windows bare-metal probe".to_string()),
            Err(_) => (default_sample_fingerprint(), "Captured COHENPC reference profile (run on Windows for live probe)".to_string()),
        };

        let mut selected_rules = BTreeSet::new();
        for r in &catalog {
            if r.tier == RiskTier::Tier1ProvenSafe {
                selected_rules.insert(r.id.clone());
            }
        }

        let gpu_vendor = fingerprint
            .gpus
            .first()
            .map(|g| g.vendor)
            .unwrap_or(GpuVendor::Nvidia);

        let mut app = Self {
            tab: NavTab::Overview,
            path_mode: OptimizationPath::NewPgos,
            max_tier: RiskTier::Tier2FeatureTradeoff,
            ack_tier3: false,
            tier4_confirm: String::new(),
            allow_cbs_breaking: false,
            allow_ac_conflicts: false,
            fingerprint,
            fingerprint_source: source,
            catalog,
            myths,
            selected_rules,
            category_filter: None,
            iso_edition: WindowsEdition::Win11IoTEnterpriseLtsc2024,
            iso_profile: IsoProfile::StandardServicingSafe,
            iso_account: "Player".into(),
            iso_allow_cbs_break: false,
            gpu_vendor,
            status_log: "Ready. Zero-resident default active.".into(),
            last_plan: None,
        };
        app.recompute_plan();
        app
    }

    fn recompute_plan(&mut self) {
        let selected = match self.path_mode {
            OptimizationPath::NewPgos => Vec::new(),
            OptimizationPath::OgClassic => self.selected_rules.iter().cloned().collect(),
        };
        let req = PlanRequest {
            path: self.path_mode,
            max_tier: self.max_tier,
            selected_rule_ids: selected,
            acknowledged_tier3_security: self.ack_tier3,
            acknowledged_tier4_typed_confirm: (!self.tier4_confirm.trim().is_empty())
                .then(|| self.tier4_confirm.trim().to_string()),
            allow_cbs_breaking: self.allow_cbs_breaking,
            allow_anti_cheat_conflicts: self.allow_ac_conflicts,
        };
        self.last_plan = Some(stratum_solver::solve_plan(
            &self.fingerprint,
            None,
            &req,
            &self.catalog,
        ));
    }

    fn run_apply(&mut self, dry_run: bool) {
        let Some(plan) = &self.last_plan else {
            return;
        };
        let ledger_path = PathBuf::from("stratum-ledger.json");
        match stratum_executor::execute_plan(plan, &self.catalog, &ledger_path, dry_run) {
            Ok(report) => {
                self.status_log = format!(
                    "{}: {} rules, {} actions.",
                    if dry_run { "Dry-run verified" } else { "Applied" },
                    report.rules_processed,
                    report.actions_recorded
                );
            }
            Err(e) => {
                self.status_log = format!("Execution note: {e}");
            }
        }
    }
}

impl eframe::App for StratumApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = egui::Color32::from_rgb(14, 17, 22);
        style.visuals.window_fill = egui::Color32::from_rgb(19, 23, 30);
        ctx.set_style(style);

        egui::TopBottomPanel::top("stratum_top").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(
                    egui::RichText::new("STRATUM")
                        .strong()
                        .color(egui::Color32::from_rgb(235, 240, 248)),
                );
                ui.label(
                    egui::RichText::new("v0.1 · Placeholder Native UI (Zero Electron / Zero WebView2)")
                        .weak()
                        .small(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let prev = self.path_mode;
                    ui.selectable_value(
                        &mut self.path_mode,
                        OptimizationPath::OgClassic,
                        "OG (Manual + Static ISO)",
                    );
                    ui.selectable_value(
                        &mut self.path_mode,
                        OptimizationPath::NewPgos,
                        "New (PGOS Auto-Profile)",
                    );
                    if prev != self.path_mode {
                        self.recompute_plan();
                    }
                });
            });
            ui.add_space(6.0);
        });

        egui::SidePanel::left("stratum_nav")
            .resizable(false)
            .default_width(190.0)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                for (tab, label) in [
                    (NavTab::Overview, "Overview & Probe"),
                    (NavTab::Rules, "Rules & Solver"),
                    (NavTab::Myths, "Debunked Myths"),
                    (NavTab::Uefi, "UEFI / BIOS"),
                    (NavTab::Gpu, "GPU & Display"),
                    (NavTab::IsoVhdx, "Custom ISO & VHDX"),
                    (NavTab::Session, "Session Isolation"),
                ] {
                    ui.selectable_value(&mut self.tab, tab, label);
                }
                ui.separator();
                ui.label(egui::RichText::new("HOST").small().weak());
                ui.monospace(&self.fingerprint.hostname);
                ui.label(egui::RichText::new(format!("{:?}", self.fingerprint.cpu.topology_class)).small());
                ui.label(
                    egui::RichText::new(format!(
                        "Rules: {} · Myths: {}",
                        self.catalog.len(),
                        self.myths.len()
                    ))
                    .small()
                    .weak(),
                );
            });

        egui::TopBottomPanel::bottom("stratum_status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&self.status_log).small().monospace());
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                NavTab::Overview => self.render_overview(ui),
                NavTab::Rules => self.render_rules(ui),
                NavTab::Myths => self.render_myths(ui),
                NavTab::Uefi => self.render_uefi(ui),
                NavTab::Gpu => self.render_gpu(ui),
                NavTab::IsoVhdx => self.render_iso(ui),
                NavTab::Session => self.render_session(ui),
            });
        });
    }
}

impl StratumApp {
    fn render_overview(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Hardware Fingerprint & PGOS Diagnostics");
            if ui.button("Re-run Live Probe").clicked() {
                match stratum_probe::collect_live_fingerprint() {
                    Ok(fp) => {
                        self.fingerprint = fp;
                        self.fingerprint_source = "Live Windows bare-metal probe".into();
                        self.status_log = "Live fingerprint refreshed.".into();
                        self.recompute_plan();
                    }
                    Err(e) => {
                        self.status_log = format!("Live probe skipped: {e}");
                    }
                }
            }
        });
        ui.label(egui::RichText::new(&self.fingerprint_source).small().weak());
        ui.separator();

        egui::Grid::new("hw_grid").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
            ui.label("OS");
            ui.monospace(format!(
                "{} (Build {}.{})",
                self.fingerprint.os.edition,
                self.fingerprint.os.build_number,
                self.fingerprint.os.ubr
            ));
            ui.end_row();

            ui.label("CPU");
            ui.monospace(format!(
                "{} ({}C / {}T · {:?})",
                self.fingerprint.cpu.brand,
                self.fingerprint.cpu.physical_cores,
                self.fingerprint.cpu.logical_processors,
                self.fingerprint.cpu.topology_class
            ));
            ui.end_row();

            ui.label("Board / BIOS");
            ui.monospace(format!(
                "{} {} ({:?} {})",
                self.fingerprint.uefi.motherboard_vendor,
                self.fingerprint.uefi.motherboard_model,
                self.fingerprint.uefi.bios_vendor,
                self.fingerprint.uefi.bios_version
            ));
            ui.end_row();

            ui.label("Security / Anti-Cheat");
            ui.monospace(format!(
                "SecureBoot={} TPM2={} VBS={} HVCI={} AntiCheats={}",
                self.fingerprint.uefi.secure_boot_enabled,
                self.fingerprint.uefi.tpm_2_0_present,
                self.fingerprint.uefi.vbs_running,
                self.fingerprint.uefi.hvci_running,
                self.fingerprint
                    .anti_cheats
                    .iter()
                    .filter(|a| a.installed)
                    .count()
            ));
            ui.end_row();
        });

        ui.add_space(12.0);
        ui.heading("Diagnosed Bottlenecks");
        if let Some(plan) = &self.last_plan {
            if plan.findings.is_empty() {
                ui.label("No hardware or configuration bottlenecks detected.");
            } else {
                for f in &plan.findings {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        let color = match f.severity {
                            FindingSeverity::Critical => egui::Color32::from_rgb(245, 108, 108),
                            FindingSeverity::Warning => egui::Color32::from_rgb(240, 190, 80),
                            FindingSeverity::Info => egui::Color32::from_rgb(120, 185, 255),
                        };
                        ui.label(
                            egui::RichText::new(format!("[{}] {}", f.code, f.title))
                                .strong()
                                .color(color),
                        );
                        ui.label(&f.detail);
                        if let Some(act) = &f.manual_action {
                            ui.label(egui::RichText::new(format!("Action: {act}")).small());
                        }
                    });
                }
            }
        }
    }

    fn render_rules(&mut self, ui: &mut egui::Ui) {
        ui.heading("4-Tier Rule Matrix & Constraint Solver");

        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Max Tier:");
            for (tier, label) in [
                (RiskTier::Tier1ProvenSafe, "Tier 1 Safe"),
                (RiskTier::Tier2FeatureTradeoff, "Tier 2 Trade-off"),
                (RiskTier::Tier3SecurityAntiCheatTradeoff, "Tier 3 Security"),
                (RiskTier::Tier4ExtremeRed, "Tier 4 Extreme Red"),
            ] {
                if ui.selectable_value(&mut self.max_tier, tier, label).changed() {
                    dirty = true;
                }
            }
        });

        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut self.ack_tier3, "Acknowledge Tier 3 security/anti-cheat tradeoffs")
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(&mut self.allow_cbs_breaking, "Allow CBS-breaking OG strip")
                .changed()
            {
                dirty = true;
            }
            ui.label("Tier 4 confirm (CONFIRM-TIER4):");
            if ui.text_edit_singleline(&mut self.tier4_confirm).changed() {
                dirty = true;
            }
        });

        ui.horizontal(|ui| {
            if ui.button("Dry-Run Plan").clicked() {
                self.run_apply(true);
            }
            if ui.button("Apply Plan (Windows)").clicked() {
                self.run_apply(false);
            }
        });

        if dirty {
            self.recompute_plan();
        }

        ui.separator();
        if let Some(plan) = &self.last_plan {
            ui.label(
                egui::RichText::new(format!(
                    "Solved Plan ({:?}): {} accepted · {} blocked · CBS intact={} · Reboot={}",
                    plan.path,
                    plan.ordered_rule_ids.len(),
                    plan.blocked_rules.len(),
                    plan.cbs_servicing_intact,
                    plan.requires_reboot
                ))
                .monospace(),
            );
        }

        ui.separator();
        let mut selection_changed = false;
        for rule in &self.catalog {
            if let Some(cat) = self.category_filter
                && rule.category != cat
            {
                continue;
            }
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.path_mode == OptimizationPath::OgClassic {
                        let mut checked = self.selected_rules.contains(&rule.id);
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                self.selected_rules.insert(rule.id.clone());
                            } else {
                                self.selected_rules.remove(&rule.id);
                            }
                            selection_changed = true;
                        }
                    }
                    let tier_color = match rule.tier {
                        RiskTier::Tier1ProvenSafe => egui::Color32::from_rgb(95, 210, 145),
                        RiskTier::Tier2FeatureTradeoff => egui::Color32::from_rgb(240, 195, 90),
                        RiskTier::Tier3SecurityAntiCheatTradeoff => {
                            egui::Color32::from_rgb(245, 130, 80)
                        }
                        RiskTier::Tier4ExtremeRed => egui::Color32::from_rgb(245, 85, 85),
                    };
                    ui.label(
                        egui::RichText::new(format!("[T{}]", rule.tier.code()))
                            .strong()
                            .color(tier_color),
                    );
                    ui.label(egui::RichText::new(&rule.title).strong());
                    ui.label(egui::RichText::new(&rule.id).small().monospace().weak());
                });
                ui.label(&rule.summary);
                if let Some(warn) = &rule.tradeoff_warning {
                    ui.label(
                        egui::RichText::new(format!("Warning: {warn}"))
                            .small()
                            .color(egui::Color32::from_rgb(240, 185, 95)),
                    );
                }
            });
        }
        if selection_changed {
            self.recompute_plan();
        }
    }

    fn render_myths(&self, ui: &mut egui::Ui) {
        ui.heading("Debunked Folklore & Competitor Hazards");
        ui.label("Rules Stratum refuses to ship, backed by kernel documentation and Phase 0 clean-room forensics.");
        ui.separator();
        for myth in &self.myths {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("[{:?}] {}", myth.verdict, myth.popular_claim))
                        .strong()
                        .color(egui::Color32::from_rgb(245, 115, 115)),
                );
                ui.label(&myth.kernel_truth);
                ui.label(
                    egui::RichText::new(format!("Observed in: {}", myth.found_in_tools.join(", ")))
                        .small()
                        .weak(),
                );
            });
        }
    }

    fn render_uefi(&self, ui: &mut egui::Ui) {
        ui.heading("3-Layer UEFI / BIOS Engine");
        let items = stratum_uefi::audit_uefi_readonly(&self.fingerprint);
        let preflight = stratum_uefi::verify_scewin_preflight(&self.fingerprint, false);
        ui.label(format!("Layer 2 AMI SCEWIN pre-flight: {preflight:?}"));
        ui.separator();
        if items.is_empty() {
            ui.label("No UEFI misconfigurations flagged on current fingerprint.");
        } else {
            for item in items {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(egui::RichText::new(&item.area).strong());
                    ui.monospace(format!(
                        "Observed: {} -> Recommended: {}",
                        item.observed, item.recommended
                    ));
                    ui.label(format!(
                        "Direct AMI SCEWIN supported: {} · Manual path: {}",
                        item.direct_scewin_supported, item.manual_bios_path
                    ));
                });
            }
        }
    }

    fn render_gpu(&mut self, ui: &mut egui::Ui) {
        ui.heading("GPU Driver Stripper & Shader Cache Hygiene");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.gpu_vendor, GpuVendor::Nvidia, "NVIDIA");
            ui.selectable_value(&mut self.gpu_vendor, GpuVendor::Amd, "AMD");
        });
        let plan = stratum_gpu::build_stripped_driver_plan(self.gpu_vendor, false, true);
        let shaders = stratum_gpu::shader_cache_cleanup_paths(self.gpu_vendor);
        ui.separator();
        ui.label(egui::RichText::new("Kept components:").strong());
        ui.monospace(plan.keep_components.join(", "));
        ui.label(egui::RichText::new("Stripped telemetry & overlay bloat:").strong());
        ui.monospace(plan.excluded_bloat_components.join(", "));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Shader cache cleanup targets:").strong());
        for p in &shaders.paths {
            ui.monospace(p);
        }
        ui.label(egui::RichText::new(&shaders.advisory).small().weak());
    }

    fn render_iso(&mut self, ui: &mut egui::Ui) {
        ui.heading("Official-ISO Compiler & Bare-Metal Native Boot VHDX Lab");
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.iso_edition,
                WindowsEdition::Win11IoTEnterpriseLtsc2024,
                "Win11 IoT LTSC 2024",
            );
            ui.selectable_value(&mut self.iso_edition, WindowsEdition::Win11Pro, "Win11 Pro");
            ui.selectable_value(&mut self.iso_edition, WindowsEdition::Win11Home, "Win11 Home");
        });
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.iso_profile,
                IsoProfile::StandardServicingSafe,
                "Standard (Servicing-Safe)",
            );
            ui.selectable_value(
                &mut self.iso_profile,
                IsoProfile::OgDeepStrip,
                "OG Deep-Strip (Tier 4)",
            );
            ui.checkbox(&mut self.iso_allow_cbs_break, "Allow CBS-breaking OG strip");
        });
        let recipe = IsoRecipe {
            schema_version: 1,
            name: "stratum-custom".into(),
            edition: self.iso_edition,
            profile: self.iso_profile,
            source_iso_sha256: None,
            bypass_tpm_ram_requirements: false,
            offline_local_account_name: self.iso_account.clone(),
            remove_ai_copilot_recall: true,
            remove_consumer_appx: true,
            remove_edge_and_webview2: self.iso_profile == IsoProfile::OgDeepStrip,
            disable_defender_offline: false,
            inject_driver_paths: vec![],
            post_oobe_rule_ids: vec![],
            enable_post_update_drift_task: true,
        };
        match stratum_iso::compile_iso_plan(&recipe, self.iso_allow_cbs_break) {
            Ok(plan) => {
                ui.monospace(format!(
                    "Recipe SHA-256: {} · CBS Intact: {}",
                    plan.recipe_sha256, plan.cbs_servicing_intact
                ));
                for step in &plan.dism_steps {
                    ui.label(format!("• {step}"));
                }
            }
            Err(e) => {
                ui.label(
                    egui::RichText::new(format!("Blocked: {e}"))
                        .color(egui::Color32::from_rgb(245, 115, 115)),
                );
            }
        }
        ui.separator();
        ui.heading("Bare-Metal Native Boot VHDX A/B Lab");
        let vhdx = VhdxLabPlan {
            parent_vhdx_path: r"C:\StratumLab\Stock-Win11-Parent.vhdx".into(),
            child_diff_vhdx_path: r"C:\StratumLab\Stratum-Child-Diff.vhdx".into(),
            size_gb: 80,
            boot_entry_label: "Stratum Bare-Metal A/B Lab".into(),
            anti_cheat_verified_gate: false,
        };
        match stratum_iso::build_vhdx_ab_lab(&vhdx, self.iso_edition) {
            Ok(seq) => {
                for cmd in &seq.setup_commands {
                    ui.monospace(cmd);
                }
                ui.label(egui::RichText::new(&seq.anti_cheat_advisory).small().weak());
            }
            Err(e) => {
                ui.label(format!("VHDX Lab unavailable: {e}"));
            }
        }
    }

    fn render_session(&self, ui: &mut egui::Ui) {
        ui.heading("Opt-In <5 MB Session Isolation Engine (Zero-Resident Default)");
        let plan = stratum_session::build_session_isolation_plan(&self.fingerprint);
        ui.label(format!(
            "Recommended for this CPU: {}",
            plan.recommended_for_hardware
        ));
        ui.label(&plan.reason);
        ui.monospace(format!("Game CPU Sets: {:?}", plan.game_cpu_set_ids));
        ui.monospace(format!("Background Quarantine Sets: {:?}", plan.background_cpu_set_ids));
        ui.monospace(format!(
            "Quarantined Processes: {}",
            plan.default_quarantine_processes.join(", ")
        ));
    }
}

fn default_sample_fingerprint() -> HardwareFingerprint {
    let raw = include_str!("../../../docs/cohenpc-fingerprint.json");
    serde_json::from_str(raw).unwrap_or_else(|_| HardwareFingerprint {
        schema_version: 1,
        hostname: "LOCAL".into(),
        os: OsInfo {
            edition: "Windows 11 Pro".into(),
            build_number: 26100,
            ubr: 0,
            is_ltsc: false,
            is_admin: false,
            active_power_scheme_guid: None,
            game_bar_installed: true,
            amd_3d_vcache_service_present: false,
        },
        cpu: CpuInfo {
            vendor: CpuVendor::Unknown,
            brand: "Unknown".into(),
            physical_cores: 8,
            logical_processors: 16,
            topology_class: CpuTopologyClass::UniformSmp,
            cpu_set_groups: vec![],
            virtualization_enabled: false,
        },
        gpus: vec![],
        usb_controllers: vec![],
        network_adapters: vec![],
        uefi: UefiPosture {
            motherboard_vendor: String::new(),
            motherboard_model: String::new(),
            bios_vendor: BiosVendor::Unknown,
            bios_version: String::new(),
            secure_boot_enabled: false,
            tpm_2_0_present: false,
            vbs_running: false,
            hvci_running: false,
            memory_speed_mhz: None,
            memory_rated_xmp_mhz: None,
            is_laptop_or_oem_battery: false,
        },
        anti_cheats: vec![],
    })
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([840.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Stratum",
        options,
        Box::new(|_cc| Ok(Box::new(StratumApp::new()))),
    )
}
