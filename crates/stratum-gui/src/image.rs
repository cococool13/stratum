//! Builds a Windows installer with the choices from Tune already in it.

use std::path::Path;

use eframe::egui::{self, ScrollArea, Ui, Vec2, WidgetInfo, WidgetType};
use stratum_core::image::{DOWNLOAD, Image};

use crate::app::{App, View};
use crate::skin::{Skin, c};
use crate::widgets::{body, headline, link, note, paragraph, primary_button, progress, quiet_button, switch_row};
use crate::worker::Job;

const EDITIONS: [&str; 4] =
    ["Windows 11 Pro", "Windows 11 Home", "Windows 11 Education", "Windows 11 IoT Enterprise LTSC 2024"];

pub struct Form {
    pub iso: String,
    pub edition: String,
    pub account: String,
    pub drivers: bool,
    pub result: Option<Result<(), String>>,
}

impl Default for Form {
    fn default() -> Self {
        Self { iso: String::new(), edition: EDITIONS[0].into(), account: "Player".into(), drivers: true, result: None }
    }
}

/// `Win11.iso` becomes `Win11 Stratum.iso`, next to the original.
fn out(iso: &Path) -> std::path::PathBuf {
    let stem = iso.file_stem().unwrap_or_default().to_string_lossy();
    iso.with_file_name(format!("{stem} Stratum.iso"))
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width(620.0);
        form(app, ui);
        ui.add_space(32.0);
    });
}

fn form(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let rules = app.chosen();
    headline(ui, &skin, "Install Windows your way");
    let what = format!("Stratum takes Microsoft's own installer, leaves out the apps you don't want, and applies the {} settings switched on in Tune the first time you sign in.", rules.len());
    note(ui, &skin, &what);
    ui.add_space(20.0);

    body(ui, &skin, "Windows ISO");
    ui.horizontal(|ui| {
        field(ui, &skin, &mut app.form.iso, 400.0, "Windows ISO", "Where you saved Win11.iso");
        if ui.add_enabled_ui(app.busy.is_none(), |ui| quiet_button(ui, &skin, "Choose…")).inner.clicked() {
            app.send(Job::PickIso);
        }
    });
    link(ui, &skin, "Download it from Microsoft", DOWNLOAD);
    ui.add_space(16.0);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            body(ui, &skin, "Edition");
            ui.spacing_mut().interact_size.y = 36.0;
            egui::ComboBox::from_id_salt("edition").width(290.0).selected_text(&app.form.edition).show_ui(ui, |ui| {
                for e in EDITIONS {
                    ui.selectable_value(&mut app.form.edition, e.into(), e);
                }
            });
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            body(ui, &skin, "Account name");
            field(ui, &skin, &mut app.form.account, 180.0, "Account name", "Player");
        });
    });
    note(ui, &skin, "It's a local account with no password. Set one in Settings afterwards.");
    ui.add_space(12.0);
    switch_row(ui, &skin, "Include this PC's drivers", &mut app.form.drivers);
    note(ui, &skin, "Leave this on if you'll reinstall this same PC, so the network works right away.");
    ui.add_space(24.0);

    if let Some(busy) = app.busy.as_ref().filter(|b| b.view == View::Image && !b.text.is_empty()) {
        note(ui, &skin, &format!("{}…", busy.text));
        progress(ui, &skin, busy.done);
        return;
    }
    let iso = Path::new(app.form.iso.trim().trim_matches('"')).to_path_buf();
    let image = Image {
        out: out(&iso),
        iso,
        edition: app.form.edition.clone(),
        account: app.form.account.clone(),
        drivers: app.form.drivers,
        rules,
    };
    let problem = image.problem();
    let saved = image.out.display().to_string();
    let ready = problem.is_none() && app.busy.is_none();
    if ui.add_enabled_ui(ready, |ui| primary_button(ui, &skin, "Build installer")).inner.clicked() {
        app.form.result = None;
        app.send(Job::Image(Box::new(image)));
    }
    ui.add_space(4.0);
    match (&app.form.result, problem) {
        (Some(Ok(())), _) => {
            paragraph(ui, &format!("Ready: {saved}"), c(skin.p.safe));
            note(ui, &skin, "Write it to a USB stick with Rufus and start the PC from it. Setup asks which disk to use.");
        }
        (Some(Err(why)), _) => paragraph(ui, &format!("It didn't work. {why}"), c(skin.p.danger)),
        (None, Some(why)) if !app.form.iso.is_empty() => note(ui, &skin, &format!("{why}.")),
        _ => note(ui, &skin, "Takes 20 to 40 minutes and needs 25 GB free. The ISO you picked isn't changed."),
    }
}

fn field(ui: &mut Ui, skin: &Skin, text: &mut String, width: f32, label: &str, hint: &str) {
    let edit = egui::TextEdit::singleline(text).hint_text(egui::RichText::new(hint).color(c(skin.p.ink_muted))).desired_width(width).margin(Vec2::new(12.0, 9.0));
    ui.add(edit).widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_iso_sits_next_to_the_old_one() {
        assert_eq!(out(Path::new("dir/Win11_25H2.iso")), Path::new("dir/Win11_25H2 Stratum.iso"));
    }
}
