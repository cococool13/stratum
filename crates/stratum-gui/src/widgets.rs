//! The few controls the app draws itself. Each one can be reached with the keyboard and tells
//! screen readers what it is.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Label, Rect, Response, RichText, Sense, StrokeKind, Ui, Vec2, WidgetInfo,
    WidgetType,
};

use crate::skin::{Skin, c, ca, display, line, sans};

fn focus_ring(ui: &Ui, skin: &Skin, rect: Rect, radius: f32) {
    ui.painter().rect_stroke(rect.expand(3.0), radius + 3.0, line(1.5, skin.hot()), StrokeKind::Outside);
}

fn named(response: &Response, ui: &Ui, kind: WidgetType, label: &str) {
    let on = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(kind, on, label));
}

/// The one main action on a screen.
pub fn primary_button(ui: &mut Ui, skin: &Skin, label: &str) -> Response {
    let ink = c(skin.p.background);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sans(16.0), ink);
    let size = Vec2::new(galley.size().x + 44.0, 44.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    named(&response, ui, WidgetType::Button, label);
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    let fade = if ui.is_enabled() { 1.0 } else { 0.35 };
    let fill = skin.p.ink_primary.mix(skin.p.accent_hot, 0.22 * hover);
    ui.painter().rect_filled(rect, 22.0, ca(fill, fade));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    if response.has_focus() {
        focus_ring(ui, skin, rect, 22.0);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn quiet_button(ui: &mut Ui, skin: &Skin, label: &str) -> Response {
    let ink = if ui.is_enabled() { skin.ink() } else { c(skin.p.ink_muted) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sans(14.5), ink);
    let size = Vec2::new(galley.size().x + 30.0, 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    named(&response, ui, WidgetType::Button, label);
    let hover = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    ui.painter().rect_filled(rect, 18.0, ca(skin.p.elevated, 0.6 * hover));
    let edge = line(1.0, c(skin.p.hairline.mix(skin.p.ink_secondary, hover)));
    ui.painter().rect_stroke(rect, 18.0, edge, StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    if response.has_focus() {
        focus_ring(ui, skin, rect, 18.0);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A destination in the top bar.
pub fn tab(ui: &mut Ui, skin: &Skin, label: &str, here: bool) -> Response {
    let ink = if here { skin.ink() } else { skin.ink2() };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), sans(15.0), ink);
    let size = Vec2::new(galley.size().x + 24.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, here, label));
    let fill = if here { 1.0 } else { 0.5 * ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12) };
    ui.painter().rect_filled(rect, 17.0, ca(skin.p.elevated, fill));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    if response.has_focus() {
        focus_ring(ui, skin, rect, 17.0);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub const SWITCH: Vec2 = Vec2::new(42.0, 24.0);

/// An on/off switch drawn in `rect`. Returns its response, which is `clicked` when flipped.
pub fn switch(ui: &mut Ui, skin: &Skin, rect: Rect, id: egui::Id, on: bool, label: &str) -> Response {
    let response = ui.interact(rect.expand(6.0), id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    let t = ui.ctx().animate_bool_with_time(id, on, 0.14);
    let track = skin.p.hairline.mix(skin.p.accent, t);
    let radius = rect.height() / 2.0;
    ui.painter().rect_filled(rect, radius, c(track));
    let x = egui::lerp(rect.left() + radius..=rect.right() - radius, t);
    let knob = skin.p.ink_secondary.mix(skin.p.on_accent, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), radius - 4.0, c(knob));
    if response.has_focus() {
        focus_ring(ui, skin, rect, radius);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A labelled switch on a line of its own.
pub fn switch_row(ui: &mut Ui, skin: &Skin, label: &str, on: &mut bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    let spot = Rect::from_center_size(egui::pos2(rect.left() + SWITCH.x / 2.0, rect.center().y), SWITCH);
    if switch(ui, skin, spot, ui.id().with(label), *on, label).clicked() {
        *on = !*on;
    }
    let at = egui::pos2(spot.right() + 12.0, rect.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, label, sans(15.0), skin.ink());
}

/// A thin bar from 0 to 1.
pub fn progress(ui: &mut Ui, skin: &Skin, done: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(420.0), 4.0), Sense::hover());
    let done = ui.ctx().animate_value_with_time(ui.id().with("progress"), done.clamp(0.0, 1.0), 0.25);
    ui.painter().rect_filled(rect, 2.0, c(skin.p.hairline));
    let mut fill = rect;
    fill.set_width(rect.width() * done);
    ui.painter().rect_filled(fill, 2.0, skin.hot());
}

pub fn headline(ui: &mut Ui, skin: &Skin, text: &str) {
    ui.add(Label::new(RichText::new(text).font(display(34.0)).color(skin.ink())).wrap());
}

pub fn title(ui: &mut Ui, skin: &Skin, text: &str) {
    ui.add(Label::new(RichText::new(text).font(display(20.0)).color(skin.ink())).wrap());
}

pub fn body(ui: &mut Ui, skin: &Skin, text: &str) {
    paragraph(ui, text, skin.ink());
}

pub fn note(ui: &mut Ui, skin: &Skin, text: &str) {
    paragraph(ui, text, skin.ink2());
}

pub fn paragraph(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(Label::new(RichText::new(text).font(sans(15.0)).color(color)).wrap());
}

pub fn link(ui: &mut Ui, skin: &Skin, label: &str, url: &str) {
    let text = RichText::new(label).font(sans(15.0)).color(skin.hot()).underline();
    let response = ui.add(Label::new(text).sense(Sense::click())).on_hover_text(url);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, label));
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

pub fn rule_line(ui: &mut Ui, skin: &Skin) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, skin.hairline());
}

/// `rect` with space to its right, so a scroll bar never covers what is being scrolled.
pub fn scroll_room(mut rect: Rect) -> Rect {
    rect.max.x += 22.0;
    rect
}
