//! The first screen. Six goals and one button; everything else opens from there.

use eframe::egui::{self, Align2, Id, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType};
use stratum_core::catalog::{Goal, Risk, Takes};
use stratum_core::trial::Answer;
use stratum_core::{Item, State, checks};

use crate::app::{App, View};
use crate::skin::{c, ca, display, mono, sans};
use crate::widgets::{
    SWITCH, body, headline, link, note, paragraph, primary_button, progress, quiet_button, rule_line, scroll_room,
    switch, title,
};
use crate::worker::Job;

pub fn show(app: &mut App, ui: &mut Ui) {
    let all = ui.available_rect_before_wrap();
    let split = all.left() + (all.width() * 0.57).round();
    let left = Rect::from_min_max(all.min, egui::pos2(split - 28.0, all.bottom()));
    let right = Rect::from_min_max(egui::pos2(split + 28.0, all.top()), all.max);
    let column = |ui: &mut Ui, rect: Rect, name: &str| ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));

    let mut ui_left = column(ui, left, "left");
    top(app, &mut ui_left);
    ui_left.add_space(18.0);
    let list = ui_left.available_rect_before_wrap();
    let mut ui_left = column(ui, scroll_room(list), "list");
    ScrollArea::vertical().id_salt("goals").auto_shrink(false).show(&mut ui_left, |ui| {
        ui.set_max_width(list.width());
        for goal in Goal::ALL {
            goal_row(app, ui, goal);
        }
        ui.add_space(32.0);
    });

    let mut ui_right = column(ui, scroll_room(right), "right");
    ScrollArea::vertical().id_salt("detail").auto_shrink(false).show(&mut ui_right, |ui| {
        ui.set_max_width(right.width());
        match app.picked.clone() {
            Some(id) => detail(app, ui, &id),
            None => advice(app, ui),
        }
        ui.add_space(32.0);
    });
}

fn top(app: &mut App, ui: &mut Ui) {
    let (on, off) = app.pending();
    let n = on.len() + off.len();
    let changes = if n == 1 { "1 change".to_string() } else { format!("{n} changes") };
    let text = match (n, &app.notice) {
        (0, _) => "Your PC is tuned".into(),
        (_, None) if app.owned().is_empty() => format!("{changes} could help this PC"),
        _ => format!("{changes} ready"),
    };
    headline(ui, &app.skin, &text);
    if let Some(look) = &app.look {
        let pc = &look.pc;
        let gpu = pc.gpus.first().map_or("", |g| g.name.trim_start_matches("NVIDIA ").trim_start_matches("AMD "));
        let cpu = pc.cpu.trim_start_matches("AMD ").trim_start_matches("Intel ");
        note(ui, &app.skin, [cpu, gpu, &pc.windows].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ").as_str());
    }
    ui.add_space(14.0);
    if let Some(busy) = app.busy.as_ref().filter(|b| b.view == View::Tune && b.rule.is_none()) {
        let (done, text) = (busy.done, busy.text.clone());
        ui.allocate_ui(Vec2::new(ui.available_width(), 44.0), |ui| {
            ui.set_min_height(44.0);
            note(ui, &app.skin, &text);
            progress(ui, &app.skin, done);
        });
        return;
    }
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        if n > 0 && ui.add_enabled_ui(app.busy.is_none(), |ui| primary_button(ui, &app.skin, &format!("Apply {changes}"))).inner.clicked() {
            app.send(Job::Change { on, off });
        }
        if app.notice.is_some() {
            app.show_notice(ui);
        } else if n > 0 {
            note(ui, &app.skin, "You can undo all of it.");
        }
    });
}

fn goal_row(app: &mut App, ui: &mut Ui, goal: Goal) {
    let Some(look) = &app.look else { return };
    let items: Vec<Item> = look.plan.goal(goal).cloned().collect();
    let owned: std::collections::BTreeSet<String> = app.owned().into_iter().map(String::from).collect();
    let owned: std::collections::BTreeSet<&str> = owned.iter().map(String::as_str).collect();
    let (fits, unfit): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|i| !matches!(i.state, State::No { .. }));
    let on = fits.iter().filter(|i| app.wants(i, &owned)).count();
    let advised: Vec<&&Item> = fits.iter().filter(|i| i.rule.recommended && movable(i, &owned)).collect();
    let open = app.open == Some(goal);

    rule_line(ui, &app.skin);
    let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
    row.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, open, goal.title()));
    let mid = rect.center().y;
    let paint = ui.painter();
    if row.hovered() || row.has_focus() {
        paint.rect_filled(rect.expand2(Vec2::new(12.0, 0.0)), 10.0, ca(app.skin.p.elevated, 0.35));
    }
    paint.text(egui::pos2(rect.left(), mid - 11.0), Align2::LEFT_CENTER, goal.title(), display(18.0), app.skin.ink());
    paint.text(egui::pos2(rect.left(), mid + 12.0), Align2::LEFT_CENTER, goal.about(), sans(14.0), app.skin.ink2());
    let spot = Rect::from_center_size(egui::pos2(rect.right() - SWITCH.x / 2.0, mid), SWITCH);
    let count = format!("{on} of {} on", fits.len());
    let count_x = spot.left() - 18.0;
    paint.text(egui::pos2(count_x, mid), Align2::RIGHT_CENTER, count, sans(14.0), app.skin.ink2());
    if advised.is_empty() && fits.iter().any(|i| movable(i, &owned)) {
        paint.text(egui::pos2(rect.right(), mid), Align2::RIGHT_CENTER, "Choose", sans(14.0), app.skin.hot());
    } else if !advised.is_empty() {
        let any = advised.iter().any(|i| app.wants(i, &owned));
        let label = format!("{}, recommended changes", goal.title());
        if switch(ui, &app.skin, spot, Id::new(("goal", goal)), any, &label).clicked() {
            for i in &advised {
                app.choice.insert(i.rule.id.clone(), !any);
            }
        }
    }
    if row.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.open = if open { None } else { Some(goal) };
        app.picked = None;
    }
    if !open {
        return;
    }
    for item in &fits {
        rule_row(app, ui, item, &owned);
    }
    if !unfit.is_empty() {
        ui.add_space(8.0);
        note(ui, &app.skin, if unfit.len() == 1 { "Doesn't fit this PC" } else { "Don't fit this PC" });
        for item in &unfit {
            rule_row(app, ui, item, &owned);
        }
    }
    ui.add_space(16.0);
}

/// Whether the switch can do anything: turn the rule on, or undo it.
fn movable(item: &Item, owned: &std::collections::BTreeSet<&str>) -> bool {
    item.ready() || owned.contains(item.rule.id.as_str())
}

fn rule_row(app: &mut App, ui: &mut Ui, item: &Item, owned: &std::collections::BTreeSet<&str>) {
    let r = item.rule;
    let picked = app.picked.as_deref() == Some(&r.id);
    let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
    row.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, picked, &r.title));
    let fill = if picked { 0.9 } else if row.hovered() || row.has_focus() { 0.35 } else { 0.0 };
    ui.painter().rect_filled(rect.expand2(Vec2::new(12.0, 0.0)), 10.0, ca(app.skin.p.elevated, fill));
    let mid = rect.center().y;
    let fits = !matches!(item.state, State::No { .. });
    let ink = if fits { app.skin.ink() } else { app.skin.ink2() };
    ui.painter().text(egui::pos2(rect.left(), mid), Align2::LEFT_CENTER, &r.title, sans(15.0), ink);
    let spot = Rect::from_center_size(egui::pos2(rect.right() - SWITCH.x / 2.0, mid), SWITCH);
    if movable(item, owned) {
        let on = app.wants(item, owned);
        if r.risk != Risk::Safe {
            let (word, color) = match r.risk {
                Risk::Security => ("Less secure", app.skin.p.danger),
                _ => ("Trade-off", app.skin.p.caution),
            };
            let at = egui::pos2(spot.left() - 18.0, mid);
            ui.painter().text(at, Align2::RIGHT_CENTER, word, sans(13.5), c(color));
        }
        if switch(ui, &app.skin, spot, Id::new(("rule", &r.id)), on, &r.title).clicked() {
            app.choice.insert(r.id.clone(), !on);
            app.picked = Some(r.id.clone());
        }
    } else if fits {
        let at = egui::pos2(rect.right(), mid);
        ui.painter().text(at, Align2::RIGHT_CENTER, "Already set", sans(13.5), c(app.skin.p.safe));
    }
    if row.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        app.picked = if picked { None } else { Some(r.id.clone()) };
    }
}

/// With nothing picked, the space shows what no program can fix.
fn advice(app: &App, ui: &mut Ui) {
    let Some(look) = &app.look else { return };
    let found = checks::checks(&look.pc);
    ui.add_space(8.0);
    if found.is_empty() {
        return;
    }
    title(ui, &app.skin, "Only you can fix these");
    ui.add_space(10.0);
    for check in found {
        paragraph(ui, &check.title, c(app.skin.p.caution));
        note(ui, &app.skin, &check.fix);
        ui.add_space(16.0);
    }
}

fn detail(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(item) = app.look.as_ref().and_then(|l| l.plan.get(id)).cloned() else { return };
    let r = item.rule;
    let skin = app.skin.clone();
    ui.add_space(8.0);
    title(ui, &skin, &r.title);
    ui.add_space(6.0);
    body(ui, &skin, &r.why);
    if let Some(cost) = &r.cost {
        ui.add_space(8.0);
        paragraph(ui, cost, c(if r.risk == Risk::Security { skin.p.danger } else { skin.p.caution }));
    }
    ui.add_space(8.0);
    if let State::No { why } = &item.state {
        note(ui, &skin, &format!("{why}."));
    } else {
        note(ui, &skin, &format!("{}.", r.takes.label()));
    }
    match &r.source {
        Some(url) => link(ui, &skin, r.basis.label(), url),
        None => note(ui, &skin, &format!("{}.", r.basis.label())),
    }
    if r.takes == Takes::Now && !matches!(item.state, State::No { .. }) && r.goal == Goal::Games {
        test(app, ui, &item);
    }
    ui.add_space(20.0);
    settings(app, ui, &item);
}

/// The exact settings behind a rule, for anyone who wants to check.
fn settings(app: &App, ui: &mut Ui, item: &Item) {
    let mine = app.look.iter().flat_map(|l| l.ledger.active()).filter(|(_, e)| e.rule == item.rule.id);
    let mut lines: Vec<(String, String)> =
        mine.map(|(_, e)| (e.slot.to_string(), format!("{} → {}", e.slot.describe(&e.before), e.slot.describe(&e.after)))).collect();
    if lines.is_empty() {
        let changes = item.changes().iter();
        lines = changes.map(|c| (c.slot.to_string(), format!("{} → {}", c.slot.describe(&c.now), c.slot.describe(&c.want)))).collect();
    }
    if lines.is_empty() {
        return;
    }
    let name = if lines.len() == 1 { "Show the setting".into() } else { format!("Show the {} settings", lines.len()) };
    let head = egui::RichText::new(name).font(sans(15.0)).color(app.skin.ink2());
    egui::CollapsingHeader::new(head).id_salt(&item.rule.id).show(ui, |ui| {
        for (place, change) in lines {
            let text = |s: &str, color| egui::RichText::new(s).font(mono(12.0)).color(color);
            ui.add(egui::Label::new(text(&place, app.skin.ink2())).wrap());
            ui.add(egui::Label::new(text(&change, app.skin.ink())).wrap());
            ui.add_space(4.0);
        }
    });
}

fn test(app: &mut App, ui: &mut Ui, item: &Item) {
    let id = &item.rule.id;
    let skin = app.skin.clone();
    ui.add_space(20.0);
    rule_line(ui, &skin);
    ui.add_space(14.0);
    if let Some(busy) = app.busy.as_ref().filter(|b| b.rule.as_ref() == Some(id)) {
        title(ui, &skin, "Testing");
        note(ui, &skin, &format!("{}. Keep playing, or leave the PC alone.", busy.text));
        ui.add_space(6.0);
        progress(ui, &skin, busy.done);
        return;
    }
    match app.tests.get(id) {
        Some(Ok(t)) => {
            let (head, color) = match t.answer {
                Answer::Better => ("It helps on this PC, so it stays on", skin.p.safe),
                Answer::Worse => ("It makes this PC slower, so it's off again", skin.p.danger),
                Answer::NoDifference => ("No clear difference, so it's off again", skin.p.ink_primary),
            };
            ui.label(egui::RichText::new(head).font(display(18.0)).color(c(color)));
            let max = t.off().max(t.on()).max(f64::EPSILON);
            for (name, value) in [("Off", t.off()), ("On", t.on())] {
                #[allow(clippy::cast_possible_truncation)]
                bar(ui, app, name, (value / max) as f32, &format!("{value:.2}"));
            }
            note(ui, &skin, "The slowest 1%, so shorter is better.");
        }
        Some(Err(why)) => {
            paragraph(ui, &format!("The test stopped. {why}."), c(skin.p.danger));
        }
        None => {
            title(ui, &skin, "Does it help on this PC?");
            note(ui, &skin, "Stratum switches it on and off 16 times in random order, measures each time, and keeps it only if it clearly helps.");
        }
    }
    if !item.ready() {
        note(ui, &skin, "Switch it off and apply that first to test it.");
        return;
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let hint = egui::RichText::new("Game, such as cs2.exe").color(c(skin.p.ink_muted));
        let field = egui::TextEdit::singleline(&mut app.game).hint_text(hint).desired_width(190.0).margin(Vec2::new(12.0, 9.0));
        ui.add(field).widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Game to measure, optional"));
        let label = if app.game.trim().is_empty() { "Quick test" } else { "Test in game" };
        if ui.add_enabled_ui(app.busy.is_none(), |ui| quiet_button(ui, &skin, label)).inner.clicked() {
            let game = Some(app.game.trim().to_string()).filter(|g| !g.is_empty());
            app.send(Job::Test { rule: id.clone(), game });
        }
    });
    let time = if app.game.trim().is_empty() { "About 90 seconds." } else { "About 8 minutes. Start the game first." };
    note(ui, &skin, time);
}

fn bar(ui: &mut Ui, app: &App, name: &str, part: f32, value: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let mid = rect.center().y;
    let (from, to) = (rect.left() + 40.0, rect.right() - 60.0);
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, name, sans(14.5), app.skin.ink2());
    let fill = Rect::from_min_max(egui::pos2(from, mid - 4.0), egui::pos2(from + (to - from) * part, mid + 4.0));
    ui.painter().rect_filled(fill, 4.0, app.skin.hot());
    ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, value, mono(13.0), app.skin.ink());
}
