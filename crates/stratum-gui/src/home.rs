//! Home: one headline, one finding, one choice, one action. The plan preview is its drill-in.

use eframe::egui::{self, Align2, Id, Pos2, RichText, Sense, Ui, Vec2};
use stratum_theme::labels::{
    action_summary, block_reason_text, category_label, evidence_label, short_cpu, short_gpu,
    tier_color, tier_word, topology_label,
};
use stratum_types::{FindingSeverity, OptimizationPath};

use crate::app::App;
use crate::skin::{Skin, c, mono, sans};
use crate::widgets;

/// A ruled key/value row. Rows are separated by hairlines only, never boxed.
pub fn kv_row(ui: &mut Ui, skin: &Skin, key: &str, value: &str, value_mono: bool) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        key,
        sans(14.5),
        skin.ink2(),
    );
    let font = if value_mono { mono(13.5) } else { sans(14.5) };
    painter
        .with_clip_rect(rect.with_min_x(rect.left() + width * 0.3))
        .text(
            Pos2::new(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            value,
            font,
            skin.ink(),
        );
    widgets::rule_under(ui, skin, rect);
}

pub fn heading(ui: &mut Ui, skin: &Skin, text: &str) {
    ui.label(
        RichText::new(text)
            .font(sans(17.0))
            .strong()
            .color(skin.ink()),
    );
}

pub fn note(ui: &mut Ui, skin: &Skin, text: &str) {
    ui.label(RichText::new(text).font(sans(14.0)).color(skin.ink2()));
}

impl App {
    pub(crate) fn view_home(&mut self, ui: &mut Ui) {
        if self.preview_open {
            self.view_preview(ui);
            return;
        }
        let skin = self.skin.clone();
        ui.set_max_width(ui.available_width().min(720.0));

        let fp = &self.data.fp;
        let gpu = fp
            .gpus
            .first()
            .map(|g| short_gpu(&g.name))
            .unwrap_or_default();
        ui.label(
            RichText::new(format!("{}  \u{00B7}  {gpu}", short_cpu(&fp.cpu.brand)))
                .font(sans(40.0))
                .color(skin.ink()),
        );
        ui.label(
            RichText::new(format!(
                "{}, {}, {} logical processors, Windows build {}",
                fp.hostname,
                topology_label(fp.cpu.topology_class),
                fp.cpu.logical_processors,
                fp.os.build_number
            ))
            .font(sans(15.0))
            .color(skin.ink2()),
        );
        ui.add_space(22.0);

        // The active finding: what the trace measured leads, then severity. Said once.
        let mut findings: Vec<_> = self.plan.findings.iter().collect();
        findings.sort_by_key(|f| (!f.code.contains("DPC"), std::cmp::Reverse(f.severity)));
        if let Some(finding) = findings.first() {
            let light = match finding.severity {
                FindingSeverity::Critical => skin.p.danger,
                FindingSeverity::Warning => skin.p.warning,
                FindingSeverity::Info => skin.p.safe,
            };
            ui.horizontal_top(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::new(14.0, 24.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 5.0, c(light));
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(&finding.title)
                            .font(sans(18.0))
                            .color(skin.ink()),
                    );
                    if findings.len() > 1 {
                        let more = findings.len() - 1;
                        let noun = if more == 1 { "finding" } else { "findings" };
                        ui.label(
                            RichText::new(format!("{more} more {noun} in Telemetry."))
                                .font(sans(14.0))
                                .color(skin.ink2()),
                        );
                    }
                });
            });
        } else {
            ui.label(
                RichText::new("No findings. This machine has no trace to diagnose yet.")
                    .font(sans(18.0))
                    .color(skin.ink()),
            );
        }
        ui.add_space(26.0);

        let mut pick = usize::from(self.path == OptimizationPath::OgClassic);
        let options = [
            (
                "New PGOS",
                "Stratum picks only the rules this hardware and trace justify.",
            ),
            ("OG Classic", "You pick every rule by hand in the Matrix."),
        ];
        if widgets::rule_picker(ui, &skin, Id::new("path"), &options, &mut pick) {
            self.path = if pick == 0 {
                OptimizationPath::NewPgos
            } else {
                OptimizationPath::OgClassic
            };
            self.resolve();
        }
        ui.add_space(18.0);

        let count = self.plan.ordered_rule_ids.len();
        let categories: std::collections::BTreeSet<&str> = self
            .plan
            .ordered_rule_ids
            .iter()
            .filter_map(|id| self.rule(id))
            .map(|r| category_label(r.category))
            .collect();
        let rules = if count == 0 && self.path == OptimizationPath::OgClassic {
            "None picked yet".to_string()
        } else {
            format!("{count} across {} categories", categories.len())
        };
        kv_row(ui, &skin, "Rules in this plan", &rules, false);
        kv_row(
            ui,
            &skin,
            "Restart",
            if self.plan.requires_reboot {
                "Needed after apply"
            } else {
                "Not needed"
            },
            false,
        );
        kv_row(
            ui,
            &skin,
            "Windows servicing",
            if self.plan.cbs_servicing_intact {
                "Stays intact"
            } else {
                "Broken by this plan"
            },
            false,
        );
        ui.add_space(26.0);

        ui.horizontal(|ui| {
            let button = widgets::primary_button(ui, &skin, "Compile & Preview Plan");
            let enter = !ui.ctx().wants_keyboard_input()
                && !self.pal.open
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if button.clicked() || enter {
                self.resolve();
                self.preview_open = true;
            }
            ui.add_space(10.0);
            ui.label(
                RichText::new("Dry run. Nothing on this machine changes.")
                    .font(sans(14.0))
                    .color(skin.ink2()),
            );
        });
    }

    fn view_preview(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let ctx = ui.ctx().clone();
        let count = self.plan.ordered_rule_ids.len();
        let blocked = self.plan.blocked_rules.len();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Plan preview")
                    .font(sans(32.0))
                    .color(skin.ink()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::quiet_button(ui, &skin, "Back").clicked() {
                    self.preview_open = false;
                }
            });
        });
        let path = if self.path == OptimizationPath::NewPgos {
            "New PGOS"
        } else {
            "OG Classic"
        };
        note(
            ui,
            &skin,
            &format!(
                "{count} accepted, {blocked} blocked. {path}, ceiling {}. Restart {}.",
                tier_word(self.max_tier),
                if self.plan.requires_reboot {
                    "needed"
                } else {
                    "not needed"
                }
            ),
        );
        ui.add_space(18.0);

        // Column edges as fractions of the row width.
        let cols = [0.0, 0.44, 0.56, 0.68, 0.84];
        let names = ["Rule", "Category", "Risk", "Evidence", "Action"];
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
        for (x, name) in cols.iter().zip(names) {
            ui.painter().text(
                Pos2::new(head.left() + width * x, head.center().y),
                Align2::LEFT_CENTER,
                name,
                sans(13.0),
                skin.ink2(),
            );
        }
        widgets::rule_under(ui, &skin, head);

        let list_height = (ui.ctx().screen_rect().height() - 430.0).max(160.0);
        egui::ScrollArea::vertical()
            .id_salt("plan-rows")
            .max_height(list_height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if count == 0 {
                    ui.add_space(14.0);
                    note(
                        ui,
                        &skin,
                        "No rules in this plan. Pick rules in the Matrix, or switch to New PGOS.",
                    );
                    ui.add_space(14.0);
                }
                for id in &self.plan.ordered_rule_ids {
                    let Some(rule) = self.catalog.iter().find(|r| &r.id == id) else {
                        continue;
                    };
                    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let cells = [
                        (rule.id.clone(), mono(13.0), skin.ink()),
                        (
                            category_label(rule.category).to_string(),
                            sans(13.5),
                            skin.ink2(),
                        ),
                        (
                            tier_word(rule.tier).to_string(),
                            mono(12.5),
                            c(tier_color(&skin.p, rule.tier)),
                        ),
                        (
                            evidence_label(rule.evidence_status).to_string(),
                            sans(13.5),
                            skin.ink2(),
                        ),
                        (action_summary(rule), mono(12.5), skin.ink2()),
                    ];
                    for (i, (text, font, color)) in cells.into_iter().enumerate() {
                        let left = row.left() + width * cols[i];
                        let right = cols
                            .get(i + 1)
                            .map_or(row.right(), |x| row.left() + width * x - 10.0);
                        ui.painter()
                            .with_clip_rect(row.with_min_x(left).with_max_x(right))
                            .text(
                                Pos2::new(left, row.center().y),
                                Align2::LEFT_CENTER,
                                text,
                                font,
                                color,
                            );
                    }
                    widgets::rule_under(ui, &skin, row);
                }
            });

        if blocked > 0 {
            ui.add_space(14.0);
            heading(ui, &skin, "Blocked");
            for rule in self.plan.blocked_rules.iter().take(6) {
                let why: Vec<String> = rule.reasons.iter().map(block_reason_text).collect();
                ui.label(
                    RichText::new(format!("{}  {}", rule.rule_id, why.join("; ")))
                        .font(mono(12.5))
                        .color(skin.ink2()),
                );
            }
            if blocked > 6 {
                note(ui, &skin, &format!("{} more in the Matrix.", blocked - 6));
            }
        }
        ui.add_space(20.0);

        let mut run = false;
        let mut arm = false;
        let mut disarm = false;
        ui.horizontal(|ui| {
            if self.live_armed {
                let label = format!("Hold to apply {count} rules");
                run = widgets::hold_to_confirm(ui, &skin, Id::new("apply-live"), &label, count > 0);
                ui.add_space(8.0);
                disarm = widgets::quiet_button(ui, &skin, "Back to dry run").clicked();
            } else {
                let enter = !ui.ctx().wants_keyboard_input()
                    && !self.pal.open
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                run = widgets::primary_button(ui, &skin, "Verify Dry-Run").clicked() || enter;
                ui.add_space(10.0);
                match &self.outcome {
                    Some(Ok(report)) => {
                        ui.label(
                            RichText::new(format!(
                                "Verified: {} rules, {} actions, nothing written.",
                                report.rules_processed, report.actions_recorded
                            ))
                            .font(sans(14.5))
                            .color(c(skin.p.safe)),
                        );
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).font(sans(14.5)).color(c(skin.p.danger)));
                    }
                    None => note(ui, &skin, "Walks every action and records nothing."),
                }
            }
        });
        if self.live_armed
            && let Some(Err(e)) = &self.outcome
        {
            ui.label(RichText::new(e).font(sans(14.5)).color(c(skin.p.danger)));
        }
        ui.add_space(18.0);
        if !self.live_armed {
            if cfg!(windows) {
                ui.horizontal(|ui| {
                    arm = widgets::hold_to_confirm(
                        ui,
                        &skin,
                        Id::new("arm-live"),
                        "Hold to arm LIVE",
                        count > 0,
                    );
                    ui.add_space(10.0);
                    note(
                        ui,
                        &skin,
                        "LIVE writes to this machine and records every change in the ledger.",
                    );
                });
            } else {
                note(
                    ui,
                    &skin,
                    "LIVE apply needs Windows. On this machine Stratum stays in dry run.",
                );
            }
        }
        if arm {
            self.live_armed = true;
            self.outcome = None;
        }
        if disarm {
            self.live_armed = false;
        }
        if run {
            self.run_plan(&ctx);
        }
    }
}
