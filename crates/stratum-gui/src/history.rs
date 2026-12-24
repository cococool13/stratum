//! Everything Stratum has changed, newest first, each with its own undo.

use eframe::egui::{self, Align, Layout, ScrollArea, Ui, Vec2};

use crate::app::{App, View};
use crate::skin::c;
use crate::widgets::{body, headline, note, paragraph, progress, quiet_button, rule_line, scroll_room};
use crate::worker::Job;

struct Row {
    rule: String,
    title: String,
    detail: String,
    changed_back: bool,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let rows = rows(app);
    if rows.is_empty() {
        headline(ui, &skin, "Nothing to undo");
        note(ui, &skin, "Stratum hasn't changed anything on this PC. When it does, it shows up here.");
        return app.show_notice(ui);
    }
    headline(ui, &skin, &format!("{} change{} made", rows.len(), if rows.len() == 1 { "" } else { "s" }));
    let back: Vec<String> = rows.iter().filter(|r| r.changed_back).map(|r| r.rule.clone()).collect();
    note(ui, &skin, "Undo puts the exact old value back, in any order.");
    ui.add_space(12.0);
    if let Some(busy) = app.busy.as_ref().filter(|b| b.view == View::History) {
        note(ui, &skin, &busy.text);
        progress(ui, &skin, busy.done);
    } else {
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            if !back.is_empty() && quiet_button(ui, &skin, "Set changed ones again").clicked() {
                app.send(Job::Change { on: back.clone(), off: Vec::new() });
            }
            if quiet_button(ui, &skin, "Undo everything").clicked() {
                app.send(Job::Change { on: Vec::new(), off: rows.iter().map(|r| r.rule.clone()).collect() });
            }
            app.show_notice(ui);
        });
    }
    ui.add_space(12.0);
    let list = ui.available_rect_before_wrap();
    let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(scroll_room(list)));
    ScrollArea::vertical().auto_shrink(false).show(&mut wide, |ui| {
        ui.set_max_width(list.width());
        for row in &rows {
            rule_line(ui, &skin);
            ui.allocate_ui(Vec2::new(ui.available_width(), 58.0), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let undo = ui.add_enabled_ui(app.busy.is_none(), |ui| quiet_button(ui, &skin, "Undo")).inner;
                    if undo.on_hover_text(format!("Undo “{}”", row.title)).clicked() {
                        app.send(Job::Change { on: Vec::new(), off: vec![row.rule.clone()] });
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.add_space(8.0);
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 2.0);
                        body(ui, &skin, &row.title);
                        if row.changed_back {
                            paragraph(ui, "Something changed it back, often a Windows update", c(skin.p.caution));
                        } else {
                            note(ui, &skin, &row.detail);
                        }
                    });
                });
            });
        }
        ui.add_space(32.0);
    });
}

fn rows(app: &App) -> Vec<Row> {
    let Some(look) = &app.look else { return Vec::new() };
    let mut out: Vec<(Row, usize)> = Vec::new();
    for (_, e) in look.ledger.active().rev() {
        if let Some((_, n)) = out.iter_mut().find(|(r, _)| r.rule == e.rule) {
            *n += 1;
            continue;
        }
        let row = Row {
            title: stratum_core::catalog::rule(&e.rule).map_or(e.rule.clone(), |r| r.title.clone()),
            rule: e.rule.clone(),
            detail: e.at.with_timezone(&chrono::Local).format("%B %-d, %Y").to_string(),
            changed_back: look.drift.iter().any(|d| d.rule == e.rule),
        };
        out.push((row, 1));
    }
    out.into_iter()
        .map(|(mut row, n)| {
            row.detail += &if n == 1 { "  ·  1 setting".to_string() } else { format!("  ·  {n} settings") };
            row
        })
        .collect()
}
