//! OG Manual Matrix: every rule on hairline-ruled rows, filtered by tier and category, with a
//! detail pane and the Tier 3 and Tier 4 gates.

use eframe::egui::{
    self, Align, Align2, Id, Key, Pos2, Rect, RichText, Sense, StrokeKind, Ui, UiBuilder, Vec2,
};
use stratum_theme::labels::{
    ALL_CATEGORIES, action_summary, block_reason_text, category_label, evidence_label, tier_color,
    tier_word,
};
use stratum_types::{OptimizationPath, RiskTier, RuleSpec};

use crate::app::{App, TIERS};
use crate::home::{heading, kv_row, note};
use crate::skin::{c, ca, line, mono, sans};
use crate::widgets;

impl App {
    fn filtered_rules(&self) -> Vec<usize> {
        self.catalog
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                self.tier_filter == 0 || usize::from(r.tier.code()) == self.tier_filter
            })
            .filter(|(_, r)| self.category.is_none_or(|cat| r.category == cat))
            .map(|(i, _)| i)
            .collect()
    }

    fn toggle_rule(&mut self, id: &str) {
        if self.path != OptimizationPath::OgClassic {
            return;
        }
        if !self.chosen.remove(id) {
            self.chosen.insert(id.to_string());
        }
        self.resolve();
    }

    pub(crate) fn view_matrix(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let og = self.path == OptimizationPath::OgClassic;

        ui.horizontal(|ui| {
            ui.label(RichText::new("Matrix").font(sans(32.0)).color(skin.ink()));
            ui.add_space(12.0);
            let planned = self.plan.ordered_rule_ids.len();
            let text = if og {
                format!("OG Classic. {planned} of {} rules picked.", self.catalog.len())
            } else {
                format!("New PGOS picked {planned} of {} rules. Switch to OG Classic on Home to pick by hand.", self.catalog.len())
            };
            note(ui, &skin, &text);
        });
        ui.add_space(14.0);

        ui.horizontal_wrapped(|ui| {
            let tiers = ["All", "Tier 1", "Tier 2", "Tier 3", "Tier 4"];
            widgets::segmented(
                ui,
                &skin,
                Id::new("tier-filter"),
                &tiers,
                &mut self.tier_filter,
            );
            ui.add_space(8.0);
            egui::ComboBox::from_id_salt("category")
                .width(170.0)
                .selected_text(self.category.map_or("All categories", category_label))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.category, None, "All categories");
                    for cat in ALL_CATEGORIES {
                        ui.selectable_value(&mut self.category, Some(cat), category_label(cat));
                    }
                });
            ui.add_space(8.0);
            let before = self.max_tier;
            egui::ComboBox::from_id_salt("ceiling")
                .width(190.0)
                .selected_text(format!("Ceiling: {}", tier_word(self.max_tier)))
                .show_ui(ui, |ui| {
                    for tier in TIERS {
                        ui.selectable_value(
                            &mut self.max_tier,
                            tier,
                            format!("Tier {}  {}", tier.code(), tier_word(tier)),
                        );
                    }
                });
            if before != self.max_tier {
                self.resolve();
            }
        });
        self.tier_gates(ui);
        ui.add_space(14.0);

        let rows = self.filtered_rules();
        if self
            .cursor_rule
            .as_ref()
            .is_none_or(|id| !rows.iter().any(|i| &self.catalog[*i].id == id))
        {
            self.cursor_rule = rows.first().map(|i| self.catalog[*i].id.clone());
        }
        self.matrix_keys(ui, &rows);

        match widgets::column_rects(ui, 0.56, 36.0, 860.0) {
            Some((left, right)) => {
                let a = ui
                    .scope_builder(UiBuilder::new().max_rect(left), |ui| {
                        self.matrix_rows(ui, &rows)
                    })
                    .response
                    .rect;
                // One vertical hairline separates list and detail; neither is boxed.
                ui.painter().vline(
                    left.right() + 18.0,
                    a.y_range(),
                    line(1.0, c(skin.p.hairline)),
                );
                let b = ui
                    .scope_builder(UiBuilder::new().max_rect(right), |ui| {
                        self.matrix_detail(ui)
                    })
                    .response
                    .rect;
                ui.advance_cursor_after_rect(a.union(b));
            }
            None => {
                self.matrix_rows(ui, &rows);
                ui.add_space(20.0);
                self.matrix_detail(ui);
            }
        }
    }

    fn matrix_keys(&mut self, ui: &Ui, rows: &[usize]) {
        if self.pal.open || ui.ctx().wants_keyboard_input() || rows.is_empty() {
            return;
        }
        let (up, down, space) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::K),
                i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::J),
                i.key_pressed(Key::Space) || i.key_pressed(Key::Enter),
            )
        });
        let at = self
            .cursor_rule
            .as_ref()
            .and_then(|id| rows.iter().position(|i| &self.catalog[*i].id == id))
            .unwrap_or(0);
        let next = if up {
            at.saturating_sub(1)
        } else if down {
            (at + 1).min(rows.len() - 1)
        } else {
            at
        };
        if next != at {
            self.cursor_rule = Some(self.catalog[rows[next]].id.clone());
            self.scroll_to_cursor = true;
        }
        if space && let Some(id) = self.cursor_rule.clone() {
            self.toggle_rule(&id);
        }
    }

    /// The acknowledgements the ceiling demands. Tier 3 is a checkbox; Tier 4 is the typed
    /// token and a full hold, both.
    fn tier_gates(&mut self, ui: &mut Ui) {
        if self.max_tier < RiskTier::Tier3SecurityAntiCheatTradeoff {
            return;
        }
        let skin = self.skin.clone();
        ui.add_space(12.0);
        let before = self.tier3_ack;
        ui.checkbox(
            &mut self.tier3_ack,
            RichText::new("I accept the security and anti-cheat trade-offs of Tier 3 rules.")
                .font(sans(14.5))
                .color(skin.ink()),
        );
        if before != self.tier3_ack {
            self.resolve();
        }
        if self.max_tier < RiskTier::Tier4ExtremeRed {
            return;
        }
        ui.add_space(6.0);
        let mut changed = false;
        ui.horizontal(|ui| {
            if self.tier4_unlocked {
                ui.label(
                    RichText::new("Tier 4 unlocked until you lock it or close Stratum.")
                        .font(sans(14.5))
                        .color(c(skin.p.danger)),
                );
                if widgets::quiet_button(ui, &skin, "Lock Tier 4").clicked() {
                    self.tier4_unlocked = false;
                    self.tier4_typed.clear();
                    changed = true;
                }
            } else {
                ui.add(
                    egui::TextEdit::singleline(&mut self.tier4_typed)
                        .hint_text(
                            RichText::new(format!("Type {}", stratum_solver::TIER4_CONFIRM_TOKEN))
                                .color(skin.ink2()),
                        )
                        .font(mono(14.0))
                        .margin(egui::Margin::symmetric(10, 9))
                        .desired_width(190.0),
                );
                let typed = self.tier4_typed.trim() == stratum_solver::TIER4_CONFIRM_TOKEN;
                if widgets::hold_to_confirm(
                    ui,
                    &skin,
                    Id::new("unlock-t4"),
                    "Hold to unlock Tier 4",
                    typed,
                ) {
                    self.tier4_unlocked = true;
                    changed = true;
                }
                if !typed {
                    note(
                        ui,
                        &skin,
                        "Tier 4 can break boot or anti-cheat. Type the token, then hold.",
                    );
                }
            }
        });
        if changed {
            self.resolve();
        }
    }

    fn matrix_rows(&mut self, ui: &mut Ui, rows: &[usize]) {
        let skin = self.skin.clone();
        let og = self.path == OptimizationPath::OgClassic;
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.text(
            Pos2::new(head.left() + 34.0, head.center().y),
            Align2::LEFT_CENTER,
            format!("{} rules", rows.len()),
            sans(13.0),
            skin.ink2(),
        );
        painter.text(
            Pos2::new(head.right() - 4.0, head.center().y),
            Align2::RIGHT_CENTER,
            "Risk",
            sans(13.0),
            skin.ink2(),
        );
        widgets::rule_under(ui, &skin, head);

        let height = (ui.ctx().screen_rect().height() - 330.0).max(220.0);
        let mut toggle: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("matrix-rows")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if rows.is_empty() {
                    ui.add_space(14.0);
                    note(ui, &skin, "No rules match this tier and category.");
                }
                for index in rows {
                    let rule = &self.catalog[*index];
                    let (row, response) =
                        ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
                    let selected = self.cursor_rule.as_deref() == Some(rule.id.as_str());
                    if selected && self.scroll_to_cursor {
                        response.scroll_to_me(Some(Align::Center));
                    }
                    if response.clicked() {
                        self.cursor_rule = Some(rule.id.clone());
                        let on_mark = response
                            .interact_pointer_pos()
                            .is_some_and(|p| p.x < row.left() + 30.0);
                        if on_mark || response.double_clicked() {
                            toggle = Some(rule.id.clone());
                        }
                    }
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let painter = ui.painter();
                    if selected {
                        painter.rect_filled(row, 6.0, c(skin.p.elevated));
                    } else if response.hovered() {
                        painter.rect_filled(row, 6.0, ca(skin.p.elevated, 0.45));
                    }
                    let in_plan = self.plan.ordered_rule_ids.contains(&rule.id);
                    let blocked = self.plan.blocked_rules.iter().any(|b| b.rule_id == rule.id);
                    let mark = Pos2::new(row.left() + 16.0, row.center().y);
                    if og {
                        let well = Rect::from_center_size(mark, Vec2::splat(16.0));
                        painter.rect_stroke(well, 4.0, line(1.5, skin.ink2()), StrokeKind::Inside);
                        if self.chosen.contains(&rule.id) {
                            let fill = if blocked {
                                skin.p.danger
                            } else {
                                skin.p.ink_primary
                            };
                            painter.rect_filled(well.shrink(4.0), 2.0, c(fill));
                        }
                    } else if in_plan {
                        painter.circle_filled(mark, 4.0, skin.ink());
                    } else if blocked {
                        painter.circle_stroke(mark, 4.0, line(1.5, c(skin.p.danger)));
                    }
                    // Rows on `elevated` use primary ink only.
                    let ink2 = if selected { skin.ink() } else { skin.ink2() };
                    let risk_w = 92.0;
                    let cat_w = 96.0;
                    let title_clip = row
                        .with_min_x(row.left() + 34.0)
                        .with_max_x(row.right() - risk_w - cat_w - 12.0);
                    painter.with_clip_rect(title_clip).text(
                        Pos2::new(title_clip.left(), row.center().y),
                        Align2::LEFT_CENTER,
                        &rule.title,
                        sans(14.5),
                        skin.ink(),
                    );
                    painter.text(
                        Pos2::new(row.right() - risk_w - cat_w, row.center().y),
                        Align2::LEFT_CENTER,
                        category_label(rule.category),
                        sans(13.5),
                        ink2,
                    );
                    painter.text(
                        Pos2::new(row.right() - 4.0, row.center().y),
                        Align2::RIGHT_CENTER,
                        tier_word(rule.tier),
                        mono(12.5),
                        c(tier_color(&skin.p, rule.tier)),
                    );
                    if !selected {
                        widgets::rule_under(ui, &skin, row);
                    }
                }
            });
        self.scroll_to_cursor = false;
        if let Some(id) = toggle {
            self.toggle_rule(&id);
        }
    }

    fn matrix_detail(&mut self, ui: &mut Ui) {
        let skin = self.skin.clone();
        let Some(rule) = self
            .cursor_rule
            .as_deref()
            .and_then(|id| self.rule(id))
            .cloned()
        else {
            note(
                ui,
                &skin,
                "Pick a rule to read what it changes and how to undo it.",
            );
            return;
        };
        self.rule_detail(ui, &rule);
    }

    fn rule_detail(&mut self, ui: &mut Ui, rule: &RuleSpec) {
        let skin = self.skin.clone();
        let og = self.path == OptimizationPath::OgClassic;
        ui.label(
            RichText::new(&rule.title)
                .font(sans(23.0))
                .color(skin.ink()),
        );
        ui.label(RichText::new(&rule.id).font(mono(13.0)).color(skin.ink2()));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tier_word(rule.tier))
                    .font(mono(13.0))
                    .color(c(tier_color(&skin.p, rule.tier))),
            );
            ui.label(
                RichText::new(format!(
                    "Tier {}, {}, {}",
                    rule.tier.code(),
                    category_label(rule.category),
                    evidence_label(rule.evidence_status)
                ))
                .font(sans(14.0))
                .color(skin.ink2()),
            );
        });
        ui.add_space(12.0);
        ui.label(
            RichText::new(&rule.summary)
                .font(sans(15.5))
                .color(skin.ink()),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(&rule.rationale)
                .font(sans(14.5))
                .color(skin.ink2()),
        );
        if let Some(warning) = &rule.tradeoff_warning {
            ui.add_space(8.0);
            ui.label(
                RichText::new(warning)
                    .font(sans(14.5))
                    .color(c(skin.p.caution)),
            );
        }
        if !rule.anti_cheat_impact.affected.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Anti-cheat: {}", rule.anti_cheat_impact.reason))
                    .font(sans(14.5))
                    .color(c(skin.p.warning)),
            );
        }
        ui.add_space(12.0);

        let status = if self.plan.ordered_rule_ids.contains(&rule.id) {
            "In this plan".to_string()
        } else if let Some(blocked) = self
            .plan
            .blocked_rules
            .iter()
            .find(|b| b.rule_id == rule.id)
        {
            let why: Vec<String> = blocked.reasons.iter().map(block_reason_text).collect();
            format!("Blocked: {}", why.join("; "))
        } else if rule.tier > self.max_tier {
            format!("Above the {} ceiling", tier_word(self.max_tier))
        } else {
            "Not in this plan".to_string()
        };
        kv_row(ui, &skin, "Plan", &status, false);
        kv_row(ui, &skin, "Changes", &action_summary(rule), true);
        kv_row(
            ui,
            &skin,
            "Restart",
            if rule.requires_reboot {
                "Needed"
            } else {
                "Not needed"
            },
            false,
        );
        kv_row(
            ui,
            &skin,
            "Windows servicing",
            if rule.cbs_servicing_safe {
                "Safe"
            } else {
                "Breaks servicing"
            },
            false,
        );
        kv_row(
            ui,
            &skin,
            "Reversible",
            if rule.reversible { "Yes" } else { "No" },
            false,
        );
        ui.add_space(10.0);
        heading(ui, &skin, "Rollback");
        ui.label(
            RichText::new(&rule.rollback_description)
                .font(sans(14.5))
                .color(skin.ink2()),
        );

        if og {
            ui.add_space(16.0);
            let picked = self.chosen.contains(&rule.id);
            let label = if picked {
                "Remove from plan"
            } else {
                "Add to plan"
            };
            if widgets::quiet_button(ui, &skin, label).clicked() {
                self.toggle_rule(&rule.id);
            }
        }
    }
}
