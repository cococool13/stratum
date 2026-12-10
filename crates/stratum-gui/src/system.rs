//! System: the reference sections behind the plan. Hardware, myths, UEFI, GPU, images, session.

use eframe::egui::{self, Align2, Id, Pos2, RichText, Sense, Ui, UiBuilder, Vec2};
use stratum_theme::labels::{myth_verdict_label, short_cpu, topology_label};
use stratum_types::{GpuVendor, IsoProfile, IsoRecipe, MythVerdict, VhdxLabPlan, WindowsEdition};

use crate::app::App;
use crate::home::{heading, kv_row, note};
use crate::skin::{Skin, c, ca, display, mono, sans};
use crate::widgets;

const SECTIONS: [&str; 6] = [
    "Hardware",
    "Myths",
    "UEFI",
    "GPU",
    "ISO and VHDX",
    "Session",
];

fn yes_no(value: bool) -> &'static str {
    if value { "Yes" } else { "No" }
}

fn known(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "On",
        Some(false) => "Off",
        None => "Unknown",
    }
}

fn mono_lines(ui: &mut Ui, skin: &Skin, lines: &[String]) {
    for line in lines {
        ui.label(RichText::new(line).font(mono(12.5)).color(skin.ink2()));
    }
}

impl App {
    pub(crate) fn view_system(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        ui.label(RichText::new("System").font(display(34.0)).color(skin.ink()));
        ui.add_space(16.0);
        match widgets::column_rects(ui, 0.2, 40.0, 760.0) {
            Some((left, right)) => {
                let a = ui
                    .scope_builder(UiBuilder::new().max_rect(left), |ui| {
                        self.system_sections(ui)
                    })
                    .response
                    .rect;
                let b = ui
                    .scope_builder(UiBuilder::new().max_rect(right), |ui| self.system_body(ui))
                    .response
                    .rect;
                ui.advance_cursor_after_rect(a.union(b));
            }
            None => {
                let mut pick = self.section;
                ui.horizontal_wrapped(|ui| {
                    for (i, name) in SECTIONS.into_iter().enumerate() {
                        if widgets::chip(ui, &skin, name, i == pick).clicked() {
                            pick = i;
                        }
                    }
                });
                self.section = pick;
                ui.add_space(14.0);
                self.system_body(ui);
            }
        }
    }

    fn system_sections(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        for (i, name) in SECTIONS.into_iter().enumerate() {
            let (row, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
            let on = i == self.section;
            let painter = ui.painter();
            if on {
                painter.rect_filled(row, 8.0, c(skin.p.elevated));
            } else if response.hovered() {
                painter.rect_filled(row, 8.0, ca(skin.p.elevated, 0.45));
            }
            painter.text(
                Pos2::new(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                name,
                sans(15.0),
                if on || response.hovered() {
                    skin.ink()
                } else {
                    skin.ink2()
                },
            );
            if response.clicked() {
                self.section = i;
            }
        }
    }

    fn system_body(&mut self, ui: &mut Ui) {
        match self.section {
            0 => self.system_hardware(ui),
            1 => self.system_myths(ui),
            2 => self.system_uefi(ui),
            3 => self.system_gpu(ui),
            4 => self.system_images(ui),
            _ => self.system_session(ui),
        }
    }

    fn system_hardware(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let fp = &self.data.fp;
        let source = if self.data.fp_is_live {
            "Read from this machine."
        } else {
            "Reference fingerprint. Stratum reads the real one on Windows."
        };
        note(ui, &skin, source);
        ui.add_space(6.0);
        kv_row(ui, &skin, "Host", &fp.hostname, true);
        kv_row(
            ui,
            &skin,
            "Windows",
            &format!(
                "{} build {}.{}",
                fp.os.edition, fp.os.build_number, fp.os.ubr
            ),
            false,
        );
        kv_row(ui, &skin, "CPU", &short_cpu(&fp.cpu.brand), false);
        kv_row(
            ui,
            &skin,
            "Topology",
            &format!(
                "{}, {} cores, {} threads",
                topology_label(fp.cpu.topology_class),
                fp.cpu.physical_cores,
                fp.cpu.logical_processors
            ),
            false,
        );
        for gpu in &fp.gpus {
            kv_row(
                ui,
                &skin,
                "GPU",
                &format!("{}, driver {}", gpu.name, gpu.driver_version),
                false,
            );
            kv_row(
                ui,
                &skin,
                "GPU interrupts",
                &format!(
                    "MSI {}, Resizable BAR {}, HAGS {}",
                    if gpu.msi_enabled { "on" } else { "off" },
                    known(gpu.rebar_enabled).to_lowercase(),
                    known(gpu.hags_enabled).to_lowercase()
                ),
                false,
            );
        }
        kv_row(
            ui,
            &skin,
            "USB controllers",
            &format!(
                "{}, {} with a high-polling device",
                fp.usb_controllers.len(),
                fp.usb_controllers
                    .iter()
                    .filter(|u| u.attached_high_polling_hid)
                    .count()
            ),
            false,
        );
        kv_row(
            ui,
            &skin,
            "Network adapters",
            &fp.network_adapters.len().to_string(),
            true,
        );
        kv_row(
            ui,
            &skin,
            "Board",
            &format!(
                "{} {}",
                fp.uefi.motherboard_vendor, fp.uefi.motherboard_model
            ),
            false,
        );
        kv_row(
            ui,
            &skin,
            "Secure Boot",
            yes_no(fp.uefi.secure_boot_enabled),
            false,
        );
        kv_row(ui, &skin, "TPM 2.0", yes_no(fp.uefi.tpm_2_0_present), false);
        kv_row(
            ui,
            &skin,
            "VBS and HVCI",
            &format!(
                "VBS {}, HVCI {}",
                if fp.uefi.vbs_running {
                    "running"
                } else {
                    "off"
                },
                if fp.uefi.hvci_running {
                    "running"
                } else {
                    "off"
                }
            ),
            false,
        );
        let anti_cheats: Vec<String> = fp
            .anti_cheats
            .iter()
            .filter(|a| a.installed)
            .map(|a| format!("{:?}", a.kind))
            .collect();
        kv_row(
            ui,
            &skin,
            "Anti-cheat installed",
            &if anti_cheats.is_empty() {
                "None".to_string()
            } else {
                anti_cheats.join(", ")
            },
            false,
        );
    }

    fn system_myths(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        note(
            ui,
            &skin,
            &format!(
                "{} popular tweaks Stratum refuses to ship, and what the kernel does instead.",
                self.myths.len()
            ),
        );
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let mut open = self.myth_open.clone();
        for myth in &self.myths {
            let (row, response) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::click());
            let is_open = open.as_deref() == Some(myth.id.as_str());
            let color = match myth.verdict {
                MythVerdict::ActivelyHarmful | MythVerdict::ContextuallyDestructive => {
                    skin.p.danger
                }
                MythVerdict::PurePlacebo => skin.p.caution,
                MythVerdict::MeasurementNoise => skin.p.ink_secondary,
            };
            let painter = ui.painter();
            if response.hovered() {
                painter.rect_filled(row, 6.0, ca(skin.p.elevated, 0.45));
            }
            painter.text(
                Pos2::new(row.left() + 4.0, row.center().y),
                Align2::LEFT_CENTER,
                myth_verdict_label(myth.verdict),
                mono(12.5),
                c(color),
            );
            painter
                .with_clip_rect(row.with_min_x(row.left() + 118.0))
                .text(
                    Pos2::new(row.left() + 118.0, row.center().y),
                    Align2::LEFT_CENTER,
                    &myth.popular_claim,
                    sans(14.5),
                    skin.ink(),
                );
            if response.clicked() {
                open = if is_open { None } else { Some(myth.id.clone()) };
            }
            if is_open {
                ui.add_space(6.0);
                ui.indent(Id::new(("myth", &myth.id)), |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new(&myth.kernel_truth)
                            .font(sans(14.5))
                            .color(skin.ink()),
                    );
                    mono_lines(ui, &skin, &myth.common_commands_or_keys);
                    if !myth.found_in_tools.is_empty() {
                        note(
                            ui,
                            &skin,
                            &format!("Seen in {}.", myth.found_in_tools.join(", ")),
                        );
                    }
                });
                ui.add_space(10.0);
            }
            let line = ui.cursor().top();
            ui.painter().hline(row.x_range(), line, skin.hairline());
        }
        self.myth_open = open;
    }

    fn system_uefi(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let items = stratum_uefi::audit_uefi_readonly(&self.data.fp);
        note(
            ui,
            &skin,
            "Read-only audit. Stratum never writes firmware from this screen.",
        );
        ui.add_space(8.0);
        if items.is_empty() {
            note(
                ui,
                &skin,
                "Nothing to change in firmware for this hardware.",
            );
        }
        for item in &items {
            ui.label(RichText::new(&item.area).font(sans(15.5)).color(skin.ink()));
            kv_row(ui, &skin, "Now", &item.observed, false);
            kv_row(ui, &skin, "Recommended", &item.recommended, false);
            ui.label(
                RichText::new(&item.manual_bios_path)
                    .font(mono(12.5))
                    .color(skin.ink2()),
            );
            ui.add_space(12.0);
        }
        ui.add_space(8.0);
        heading(ui, &skin, "SCEWIN patch plan");
        let preflight = stratum_uefi::verify_scewin_preflight(&self.data.fp, false);
        match &preflight {
            Ok(()) => note(
                ui,
                &skin,
                "Preflight passed: AMI Aptio, desktop board, no blocking anti-cheat running.",
            ),
            Err(e) => {
                ui.label(
                    RichText::new(e.to_string())
                        .font(sans(14.5))
                        .color(c(skin.p.warning)),
                );
            }
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            let field = |ui: &mut Ui, value: &mut String, hint: &str, width: f32| {
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(RichText::new(hint).color(skin.ink2()))
                        .font(mono(13.5))
                        .margin(egui::Margin::symmetric(10, 9))
                        .desired_width(width),
                );
            };
            field(
                ui,
                &mut self.scewin.nvram_path,
                "Path to exported nvram.txt",
                240.0,
            );
            field(ui, &mut self.scewin.question, "Setup question", 170.0);
            field(ui, &mut self.scewin.option, "Option", 120.0);
        });
        ui.add_space(8.0);
        let mut compile = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.scewin.typed)
                    .hint_text(
                        RichText::new(format!("Type {}", stratum_solver::TIER4_CONFIRM_TOKEN))
                            .color(skin.ink2()),
                    )
                    .font(mono(13.5))
                    .margin(egui::Margin::symmetric(10, 9))
                    .desired_width(190.0),
            );
            let ready = preflight.is_ok()
                && self.scewin.typed.trim() == stratum_solver::TIER4_CONFIRM_TOKEN
                && !self.scewin.nvram_path.trim().is_empty()
                && !self.scewin.question.trim().is_empty();
            compile = widgets::hold_to_confirm(
                ui,
                &skin,
                Id::new("scewin"),
                "Hold to compile patch plan",
                ready,
            );
        });
        if compile {
            self.scewin.result = Some(
                std::fs::read_to_string(self.scewin.nvram_path.trim())
                    .map_err(|e| e.to_string())
                    .and_then(|raw| {
                        stratum_uefi::build_scewin_patch_plan(
                            &raw,
                            &[(self.scewin.question.trim(), self.scewin.option.trim())],
                        )
                        .map_err(|e| e.to_string())
                    }),
            );
        }
        ui.add_space(8.0);
        match &self.scewin.result {
            Some(Ok(plan)) => {
                kv_row(ui, &skin, "Backup SHA-256", &plan.backup_sha256, true);
                for change in &plan.changes {
                    kv_row(
                        ui,
                        &skin,
                        &change.setup_question,
                        &format!("{} to {}", change.from_option, change.to_option),
                        false,
                    );
                }
                mono_lines(ui, &skin, &plan.post_write_cleanup_steps);
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).font(sans(14.5)).color(c(skin.p.danger)));
            }
            None => note(
                ui,
                &skin,
                "Compiling reads the export and shows the diff. Writing NVRAM stays a separate SCEWIN step you run yourself.",
            ),
        }
    }

    fn system_gpu(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let vendor = self
            .data
            .fp
            .gpus
            .first()
            .map_or(GpuVendor::Unknown, |g| g.vendor);
        let plan = stratum_gpu::build_stripped_driver_plan(vendor, false, true);
        let caches = stratum_gpu::shader_cache_cleanup_paths(vendor);
        heading(ui, &skin, "Stripped driver install");
        kv_row(ui, &skin, "Keep", &plan.keep_components.join(", "), true);
        kv_row(
            ui,
            &skin,
            "Clean install",
            yes_no(plan.clean_install_recommended),
            false,
        );
        ui.add_space(10.0);
        note(
            ui,
            &skin,
            &format!(
                "{} components left out:",
                plan.excluded_bloat_components.len()
            ),
        );
        mono_lines(ui, &skin, &plan.excluded_bloat_components);
        if !plan.disable_telemetry_tasks.is_empty() {
            ui.add_space(10.0);
            note(ui, &skin, "Telemetry tasks disabled:");
            mono_lines(ui, &skin, &plan.disable_telemetry_tasks);
        }
        ui.add_space(18.0);
        heading(ui, &skin, "Shader caches");
        note(ui, &skin, &caches.advisory);
        mono_lines(ui, &skin, &caches.paths);
    }

    fn system_images(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let recipe = IsoRecipe {
            schema_version: 1,
            name: "stratum-custom-win11".into(),
            edition: WindowsEdition::Win11Pro,
            profile: IsoProfile::StandardServicingSafe,
            source_iso_sha256: None,
            bypass_tpm_ram_requirements: false,
            offline_local_account_name: "User".into(),
            remove_ai_copilot_recall: true,
            remove_consumer_appx: true,
            remove_edge_and_webview2: false,
            disable_defender_offline: false,
            inject_driver_paths: Vec::new(),
            post_oobe_rule_ids: Vec::new(),
            enable_post_update_drift_task: true,
        };
        heading(ui, &skin, "Windows 11 Pro image, servicing-safe");
        match stratum_iso::compile_iso_plan(&recipe, false) {
            Ok(compiled) => {
                kv_row(ui, &skin, "Recipe SHA-256", &compiled.recipe_sha256, true);
                kv_row(
                    ui,
                    &skin,
                    "Windows servicing",
                    if compiled.cbs_servicing_intact {
                        "Stays intact"
                    } else {
                        "Broken"
                    },
                    false,
                );
                kv_row(
                    ui,
                    &skin,
                    "DISM steps",
                    &compiled.dism_steps.len().to_string(),
                    true,
                );
                ui.add_space(6.0);
                mono_lines(ui, &skin, &compiled.dism_steps);
                for warning in &compiled.warnings {
                    ui.label(
                        RichText::new(warning)
                            .font(sans(14.0))
                            .color(c(skin.p.caution)),
                    );
                }
            }
            Err(e) => {
                ui.label(
                    RichText::new(e.to_string())
                        .font(sans(14.5))
                        .color(c(skin.p.danger)),
                );
            }
        }
        ui.add_space(18.0);
        heading(ui, &skin, "Native-boot VHDX A/B lab");
        let lab = VhdxLabPlan {
            parent_vhdx_path: "C:\\Stratum\\parent.vhdx".into(),
            child_diff_vhdx_path: "C:\\Stratum\\child.vhdx".into(),
            size_gb: 64,
            boot_entry_label: "Stratum Bare-Metal A/B Lab".into(),
            anti_cheat_verified_gate: false,
        };
        match stratum_iso::build_vhdx_ab_lab(&lab, WindowsEdition::Win11Pro) {
            Ok(sequence) => {
                note(ui, &skin, &sequence.anti_cheat_advisory);
                ui.add_space(6.0);
                mono_lines(ui, &skin, &sequence.setup_commands);
                ui.add_space(6.0);
                note(ui, &skin, "Instant rollback:");
                mono_lines(ui, &skin, &sequence.instant_rollback_commands);
            }
            Err(e) => {
                ui.label(
                    RichText::new(e.to_string())
                        .font(sans(14.5))
                        .color(c(skin.p.danger)),
                );
            }
        }
        note(
            ui,
            &skin,
            "Commands are shown, never run. `stratum iso` and `stratum vhdx` emit the same plans.",
        );
    }

    fn system_session(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let plan = stratum_session::build_session_isolation_plan(&self.data.fp);
        ui.label(
            RichText::new(&plan.reason)
                .font(sans(15.5))
                .color(skin.ink()),
        );
        ui.add_space(8.0);
        kv_row(
            ui,
            &skin,
            "Recommended here",
            yes_no(plan.recommended_for_hardware),
            false,
        );
        kv_row(
            ui,
            &skin,
            "Game CPU Sets",
            &plan.game_cpu_set_ids.len().to_string(),
            true,
        );
        kv_row(
            ui,
            &skin,
            "Background CPU Sets",
            &plan.background_cpu_set_ids.len().to_string(),
            true,
        );
        kv_row(
            ui,
            &skin,
            "EPP in session",
            &plan.active_session_epp.to_string(),
            true,
        );
        kv_row(
            ui,
            &skin,
            "EPP on desktop",
            &plan.restore_desktop_epp.to_string(),
            true,
        );
        ui.add_space(10.0);
        note(ui, &skin, "Moved to the background lane while a game runs:");
        mono_lines(ui, &skin, &plan.default_quarantine_processes);
    }
}
