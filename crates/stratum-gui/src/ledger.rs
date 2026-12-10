//! Ledger: a scrubbable timeline of what was applied, and the way back.

use eframe::egui::{Id, RichText, Ui};
use stratum_theme::labels::{action_kind, tier_color, tier_word};

use crate::app::App;
use crate::home::{heading, kv_row, note};
use crate::skin::{c, mono, sans};
use crate::widgets;

impl App {
    pub(crate) fn view_ledger(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let ctx = ui.ctx().clone();
        ui.set_max_width(ui.available_width().min(900.0));
        ui.label(RichText::new("Ledger").font(sans(32.0)).color(skin.ink()));

        let entries = self.journal.as_ref().map_or(0, |j| j.entries.len());
        let active = self.journal.as_ref().map_or(0, |j| {
            j.entries
                .iter()
                .filter(|e| e.applied_ok && e.rolled_back_at.is_none())
                .count()
        });
        if entries > 0 {
            note(
                ui,
                &skin,
                &format!(
                    "{entries} entries in {}, {active} still applied.",
                    self.ledger_path.display()
                ),
            );
            ui.add_space(18.0);
            self.ledger_timeline(ui);
        } else {
            note(
                ui,
                &skin,
                &format!(
                    "No ledger at {} yet. Dry runs never write one.",
                    self.ledger_path.display()
                ),
            );
            ui.add_space(18.0);
            self.ledger_forecast(ui);
        }
        ui.add_space(26.0);

        heading(ui, &skin, "Rollback");
        ui.add_space(6.0);
        let mut preview = false;
        let mut live = false;
        ui.horizontal(|ui| {
            preview = widgets::quiet_button(ui, &skin, "Preview Rollback").clicked();
            if self.live_armed {
                ui.add_space(8.0);
                let label = format!("Hold to roll back {active} entries");
                live =
                    widgets::hold_to_confirm(ui, &skin, Id::new("revert-live"), &label, active > 0);
            }
        });
        if preview {
            self.run_revert(&ctx, true);
        }
        if live {
            self.run_revert(&ctx, false);
        }
        ui.add_space(8.0);
        match &self.revert {
            Some(Ok(report)) => {
                let verb = if report.dry_run {
                    "would be reverted"
                } else {
                    "reverted"
                };
                ui.label(
                    RichText::new(format!(
                        "{} entries {verb}, newest first.",
                        report.entries_reverted
                    ))
                    .font(sans(14.5))
                    .color(c(skin.p.safe)),
                );
                for line in report.notes.iter().take(8) {
                    ui.label(RichText::new(line).font(mono(12.5)).color(skin.ink2()));
                }
                if report.notes.len() > 8 {
                    note(
                        ui,
                        &skin,
                        &format!("{} more lines.", report.notes.len() - 8),
                    );
                }
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).font(sans(14.5)).color(c(skin.p.danger)));
            }
            None => note(
                ui,
                &skin,
                "Rollback walks the ledger in strict reverse order. Preview shows the steps and changes nothing.",
            ),
        }
    }

    fn ledger_timeline(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let Some(journal) = &self.journal else {
            return;
        };
        let values: Vec<f32> = journal
            .entries
            .iter()
            .map(|e| f32::from(e.tier.code()))
            .collect();
        widgets::scrub_bars(ui, &skin, &values, &mut self.ledger_scrub, 110.0);
        let Some(entry) = journal
            .entries
            .get(self.ledger_scrub.min(values.len().saturating_sub(1)))
        else {
            return;
        };
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&entry.rule_id)
                    .font(mono(14.0))
                    .color(skin.ink()),
            );
            ui.label(
                RichText::new(tier_word(entry.tier))
                    .font(mono(12.5))
                    .color(c(tier_color(&skin.p, entry.tier))),
            );
        });
        kv_row(
            ui,
            &skin,
            "Applied",
            &entry.applied_at.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
            true,
        );
        kv_row(ui, &skin, "Change", action_kind(&entry.action), true);
        let state = match (entry.applied_ok, entry.rolled_back_at) {
            (_, Some(at)) => format!("Rolled back {}", at.format("%Y-%m-%d %H:%M UTC")),
            (true, None) => "Applied".to_string(),
            (false, None) => "Failed, nothing to undo".to_string(),
        };
        kv_row(ui, &skin, "State", &state, false);
    }

    /// With no ledger yet, the timeline shows what the current plan would record.
    fn ledger_forecast(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let rules: Vec<_> = self
            .plan
            .ordered_rule_ids
            .iter()
            .filter_map(|id| self.rule(id))
            .collect();
        if rules.is_empty() {
            note(
                ui,
                &skin,
                "The current plan is empty, so there is nothing to forecast.",
            );
            return;
        }
        heading(ui, &skin, "What this plan would record");
        ui.add_space(6.0);
        let values: Vec<f32> = rules.iter().map(|r| r.actions.len() as f32).collect();
        let mut scrub = self.ledger_scrub.min(values.len() - 1);
        widgets::scrub_bars(ui, &skin, &values, &mut scrub, 110.0);
        let rule = rules[scrub];
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&rule.id).font(mono(14.0)).color(skin.ink()));
            ui.label(
                RichText::new(tier_word(rule.tier))
                    .font(mono(12.5))
                    .color(c(tier_color(&skin.p, rule.tier))),
            );
        });
        kv_row(
            ui,
            &skin,
            "Position",
            &format!("{} of {}", scrub + 1, rules.len()),
            true,
        );
        kv_row(
            ui,
            &skin,
            "Entries",
            &stratum_theme::labels::action_summary(rule),
            true,
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(&rule.rollback_description)
                .font(sans(14.5))
                .color(skin.ink2()),
        );
        self.ledger_scrub = scrub;
    }
}
