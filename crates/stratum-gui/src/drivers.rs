//! Finds the driver behind stutter or crackling sound.

use eframe::egui::{self, Align2, ScrollArea, Sense, Ui, Vec2};

use crate::app::{App, View};
use crate::skin::{c, mono, sans};
use crate::widgets::{headline, note, paragraph, primary_button, progress, rule_line, scroll_room};
use crate::worker::Job;

pub fn show(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let slow = match &app.found {
        Some(Ok(found)) => found.iter().find(|d| d.slow()).map(|d| d.name.clone()),
        _ => None,
    };
    let head = match (&app.found, &slow) {
        (Some(Ok(_)), Some(name)) => format!("{name} is holding up your PC"),
        (Some(Ok(_)), None) => "Your drivers are fine".into(),
        _ => "Find what causes stutter".into(),
    };
    headline(ui, &skin, &head);
    note(ui, &skin, match (&app.found, &slow) {
        (Some(Ok(_)), Some(_)) => "It blocked the processor for more than a millisecond. Update that driver first, or the device's firmware.",
        (Some(Ok(_)), None) => "None of them blocked the processor long enough to feel.",
        _ => "While a driver runs, nothing else can use that core. One slow driver is enough to cause stutter or crackling sound.",
    });
    ui.add_space(16.0);
    if let Some(busy) = app.busy.as_ref().filter(|b| b.view == View::Drivers) {
        note(ui, &skin, &format!("{}. Play a game or some music now.", busy.text));
        progress(ui, &skin, busy.done);
    } else {
        let label = if app.found.is_some() { "Listen again" } else { "Listen for 20 seconds" };
        if ui.add_enabled_ui(app.busy.is_none(), |ui| primary_button(ui, &skin, label)).inner.clicked() {
            app.send(Job::Drivers);
        }
    }
    ui.add_space(24.0);
    let found = match &app.found {
        Some(Ok(found)) => found,
        Some(Err(why)) => return paragraph(ui, &format!("{why}."), c(skin.p.danger)),
        None => return,
    };
    note(ui, &skin, "Longest hold-up");
    let max = found.first().map_or(1.0, |d| d.worst_us.max(1000.0));
    let list = ui.available_rect_before_wrap();
    let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(scroll_room(list)));
    ScrollArea::vertical().auto_shrink(false).show(&mut wide, |ui| {
        ui.set_max_width(list.width());
        for d in found.iter().take(15) {
            rule_line(ui, &skin);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::hover());
            let mid = rect.center().y;
            let paint = ui.painter();
            let (name, about) = (d.name.as_str(), d.about());
            if about.is_empty() {
                paint.text(rect.left_center(), Align2::LEFT_CENTER, name, sans(15.0), skin.ink());
            } else {
                paint.text(egui::pos2(rect.left(), mid - 9.0), Align2::LEFT_CENTER, about, sans(15.0), skin.ink());
                paint.text(egui::pos2(rect.left(), mid + 10.0), Align2::LEFT_CENTER, name, mono(12.0), skin.ink2());
            }
            let color = if d.slow() { c(skin.p.danger) } else { skin.hot() };
            let (from, to) = (rect.left() + 330.0, rect.right() - 90.0);
            #[allow(clippy::cast_possible_truncation)]
            let end = from + (to - from) * (d.worst_us / max) as f32;
            let fill = egui::Rect::from_min_max(egui::pos2(from, mid - 4.0), egui::pos2(end.max(from + 3.0), mid + 4.0));
            paint.rect_filled(fill, 4.0, color);
            let value = if d.worst_us >= 1000.0 { format!("{:.1} ms", d.worst_us / 1000.0) } else { format!("{:.0} µs", d.worst_us) };
            paint.text(rect.right_center(), Align2::RIGHT_CENTER, value, mono(13.5), skin.ink());
        }
        ui.add_space(32.0);
    });
}
