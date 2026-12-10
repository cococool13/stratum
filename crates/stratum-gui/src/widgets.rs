//! Custom-painted instruments and controls. Everything here draws with `egui::Painter` on the
//! canvas ground: no cards, one light per control.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Mesh, Pos2, Rect, Response, Sense, Shape, StrokeKind,
    Ui, Vec2,
};
use stratum_theme::Rgb;

use crate::skin::{Skin, c, ca, line, mono, sans};

/// Seconds a hold-to-confirm control must be held.
pub const HOLD_SECONDS: f32 = 1.2;

// ---------------------------------------------------------------------------------------------
// 5x7 dot-matrix readout
// ---------------------------------------------------------------------------------------------

/// Rows top to bottom; the lowest `width` bits of each row are the columns, left to right.
struct Glyph {
    width: u8,
    rows: [u8; 7],
}

const fn glyph(ch: char) -> Glyph {
    let (width, rows) = match ch {
        '0' => (
            5,
            [
                0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
            ],
        ),
        '1' => (
            5,
            [
                0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
            ],
        ),
        '2' => (
            5,
            [
                0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
            ],
        ),
        '3' => (
            5,
            [
                0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110,
            ],
        ),
        '4' => (
            5,
            [
                0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
            ],
        ),
        '5' => (
            5,
            [
                0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
            ],
        ),
        '6' => (
            5,
            [
                0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
            ],
        ),
        '7' => (
            5,
            [
                0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
            ],
        ),
        '8' => (
            5,
            [
                0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
            ],
        ),
        '9' => (
            5,
            [
                0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
            ],
        ),
        '-' => (5, [0, 0, 0, 0b11111, 0, 0, 0]),
        '.' => (1, [0, 0, 0, 0, 0, 0, 1]),
        ',' => (2, [0, 0, 0, 0, 0, 0b01, 0b10]),
        _ => (5, [0; 7]),
    };
    Glyph { width, rows }
}

/// True for every character the readout can light.
pub const fn glyph_is_drawable(ch: char) -> bool {
    matches!(ch, '0'..='9' | '-' | '.' | ',' | ' ')
}

/// `value` with `decimals` places and grouped thousands: `11202.4` at 0 places is `11,202`.
pub fn format_reading(value: f64, decimals: usize) -> String {
    let fixed = format!("{:.*}", decimals, value.abs());
    let (whole, frac) = fixed.split_once('.').unwrap_or((&fixed, ""));
    let grouped = stratum_theme::labels::group_thousands(whole.parse().unwrap_or(0));
    let sign = if value < 0.0 { "-" } else { "" };
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{frac}")
    }
}

/// A 5x7 dot-matrix figure in a field `field_columns` dots wide. Glyphs sit in at least `slots`
/// fixed slots, right-aligned in the field, so the figure never shifts as digits change;
/// unlit dots stay faintly visible, which is what makes it read as an object.
pub fn dot_readout(
    ui: &mut Ui,
    text: &str,
    slots: usize,
    field_columns: usize,
    pitch: f32,
    lit: Color32,
    unlit: Color32,
) {
    let chars: Vec<char> = text.chars().filter(|ch| glyph_is_drawable(*ch)).collect();
    let padded: Vec<char> = std::iter::repeat_n(' ', slots.saturating_sub(chars.len()))
        .chain(chars.iter().copied())
        .collect();
    let used: usize = padded
        .iter()
        .map(|ch| usize::from(glyph(*ch).width) + 1)
        .sum::<usize>()
        .saturating_sub(1);
    let field = field_columns.max(used);
    let size = Vec2::new(field as f32 * pitch, 7.0 * pitch);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    let radius = pitch * 0.36;
    let mut col = field - used;
    for ch in padded {
        let g = glyph(ch);
        for (row, bits) in g.rows.iter().enumerate() {
            for x in 0..g.width {
                let on = bits >> (g.width - 1 - x) & 1 == 1;
                let center = Pos2::new(
                    rect.left() + (col as f32 + f32::from(x) + 0.5) * pitch,
                    rect.top() + (row as f32 + 0.5) * pitch,
                );
                painter.circle_filled(center, radius, if on { lit } else { unlit });
            }
        }
        col += usize::from(g.width) + 1;
    }
}

// ---------------------------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------------------------

/// A pill whose fill runs from `left` to `right`: the one light under a row of choices.
pub fn gradient_pill(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    left: Color32,
    right: Color32,
) {
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let lerp = |x: f32| {
        let t = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        Color32::from_rgba_premultiplied(
            (f32::from(left.r()) + (f32::from(right.r()) - f32::from(left.r())) * t) as u8,
            (f32::from(left.g()) + (f32::from(right.g()) - f32::from(left.g())) * t) as u8,
            (f32::from(left.b()) + (f32::from(right.b()) - f32::from(left.b())) * t) as u8,
            (f32::from(left.a()) + (f32::from(right.a()) - f32::from(left.a())) * t) as u8,
        )
    };
    // Corner centres, clockwise from top-left, with the angle each arc starts at.
    let corners = [
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            1.5 * std::f32::consts::PI,
        ),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            0.5 * std::f32::consts::PI,
        ),
    ];
    const SEGMENTS: usize = 10;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), lerp(rect.center().x));
    for (center, start) in corners {
        for i in 0..=SEGMENTS {
            let a = start + (i as f32 / SEGMENTS as f32) * std::f32::consts::FRAC_PI_2;
            let p = Pos2::new(center.x + r * a.cos(), center.y + r * a.sin());
            mesh.colored_vertex(p, lerp(p.x));
        }
    }
    let n = mesh.vertices.len() as u32 - 1;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
}

/// A hairline under `rect`: the only separator rows get.
pub fn rule_under(ui: &Ui, skin: &Skin, rect: Rect) {
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), skin.hairline());
}

fn focus_ring(ui: &Ui, skin: &Skin, rect: Rect, radius: f32) {
    ui.painter().rect_stroke(
        rect.expand(3.0),
        radius + 3.0,
        line(1.5, skin.hot()),
        StrokeKind::Outside,
    );
}

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

/// The one primary action of a view: an ink-filled pill with ground-coloured text.
pub fn primary_button(ui: &mut Ui, skin: &Skin, label: &str) -> Response {
    let font = sans(16.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, c(skin.p.background));
    let size = Vec2::new(galley.size().x + 44.0, 44.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    // Hover is light, never lift: the fill warms toward the accent light.
    let fill = skin.p.ink_primary.mix(skin.p.accent_hot, 0.22 * hover);
    let painter = ui.painter();
    painter.rect_filled(rect, rect.height() / 2.0, c(fill));
    painter.galley(
        rect.center() - galley.size() / 2.0,
        galley,
        c(skin.p.background),
    );
    if response.has_focus() {
        focus_ring(ui, skin, rect, rect.height() / 2.0);
    }
    response
}

/// A secondary action: hairline outline, ink text.
pub fn quiet_button(ui: &mut Ui, skin: &Skin, label: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sans(14.0), skin.ink());
    let size = Vec2::new(galley.size().x + 28.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    let painter = ui.painter();
    painter.rect_filled(rect, 17.0, ca(skin.p.elevated, 0.55 * hover));
    painter.rect_stroke(
        rect,
        17.0,
        line(1.0, c(skin.p.hairline.mix(skin.p.ink_secondary, hover))),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, skin.ink());
    if response.has_focus() {
        focus_ring(ui, skin, rect, 17.0);
    }
    response
}

/// A filter chip: text only until chosen, then an ink underline.
pub fn chip(ui: &mut Ui, skin: &Skin, label: &str, selected: bool) -> Response {
    let color = if selected { skin.ink() } else { skin.ink2() };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sans(13.5), color);
    let size = Vec2::new(galley.size().x + 16.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    if response.hovered() && !selected {
        painter.rect_filled(rect, 6.0, ca(skin.p.elevated, 0.6));
    }
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    if selected {
        painter.hline(
            rect.shrink2(Vec2::new(8.0, 0.0)).x_range(),
            rect.bottom() - 2.0,
            line(2.0, skin.hot()),
        );
    }
    if response.has_focus() {
        focus_ring(ui, skin, rect, 6.0);
    }
    response
}

/// A segmented switch with one light gliding under the chosen segment.
pub fn segmented(ui: &mut Ui, skin: &Skin, id: Id, labels: &[&str], selected: &mut usize) -> bool {
    let font = sans(13.5);
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font.clone(), skin.ink())
                .size()
                .x
                + 26.0
        })
        .collect();
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total + 6.0, 32.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 16.0, ca(skin.p.surface, 0.9));
    painter.rect_stroke(rect, 16.0, skin.hairline(), StrokeKind::Inside);

    let mut lefts = Vec::with_capacity(labels.len());
    let mut x = rect.left() + 3.0;
    for w in &widths {
        lefts.push(x);
        x += w;
    }
    let pick = (*selected).min(labels.len().saturating_sub(1));
    let glide_x = ui
        .ctx()
        .animate_value_with_time(id.with("x"), lefts[pick], 0.16);
    let glide_w = ui
        .ctx()
        .animate_value_with_time(id.with("w"), widths[pick], 0.16);
    let light = Rect::from_min_size(
        Pos2::new(glide_x, rect.top() + 3.0),
        Vec2::new(glide_w, rect.height() - 6.0),
    );
    painter.rect_filled(light, 13.0, c(skin.p.accent));

    let mut changed = false;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(lefts[i], rect.top()),
            Vec2::new(widths[i], rect.height()),
        );
        let response = ui.interact(seg, id.with(i), Sense::click());
        let color = if i == pick {
            c(skin.p.on_accent)
        } else if response.hovered() {
            skin.ink()
        } else {
            skin.ink2()
        };
        painter.text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
            color,
        );
        if response.has_focus() {
            focus_ring(ui, skin, seg.shrink(3.0), 13.0);
        }
        if response.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
    }
    changed
}

// ---------------------------------------------------------------------------------------------
// Rule picker
// ---------------------------------------------------------------------------------------------

/// Rows of choices with one shared gradient pill that glides to the chosen row. The pill runs
/// from near-black at the radio well to the accent at the far edge.
pub fn rule_picker(
    ui: &mut Ui,
    skin: &Skin,
    id: Id,
    options: &[(&str, &str)],
    selected: &mut usize,
) -> bool {
    const ROW: f32 = 62.0;
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, ROW * options.len() as f32), Sense::hover());
    let painter = ui.painter().clone();
    let pick = (*selected).min(options.len().saturating_sub(1));
    let glide = ui
        .ctx()
        .animate_value_with_time(id.with("y"), rect.top() + ROW * pick as f32, 0.2);
    let pill = Rect::from_min_size(
        Pos2::new(rect.left(), glide + 3.0),
        Vec2::new(width, ROW - 6.0),
    );
    let well_end = skin.p.accent.mix(Rgb(0, 0, 0), 0.72);
    gradient_pill(&painter, pill, 18.0, c(well_end), c(skin.p.accent));

    let mut changed = false;
    for (i, (title, detail)) in options.iter().enumerate() {
        let row = Rect::from_min_size(
            Pos2::new(rect.left(), rect.top() + ROW * i as f32),
            Vec2::new(width, ROW),
        );
        let response = ui.interact(row, id.with(i), Sense::click());
        let on = i == pick;
        // Text follows the pill: only the row under the light is set in on-accent ink.
        let over_pill = (row.center().y - pill.center().y).abs() < ROW * 0.5;
        let (ink, ink2) = if over_pill {
            (c(skin.p.on_accent), c(skin.p.on_accent))
        } else {
            (skin.ink(), skin.ink2())
        };
        let well = Pos2::new(row.left() + 28.0, row.center().y);
        painter.circle_stroke(well, 8.0, line(1.5, ink2));
        if on {
            painter.circle_filled(well, 4.0, c(skin.p.on_accent));
        } else if response.hovered() {
            painter.circle_filled(well, 3.0, ca(skin.p.ink_primary, 0.5));
        }
        painter.text(
            Pos2::new(row.left() + 52.0, row.center().y - 10.0),
            Align2::LEFT_CENTER,
            title,
            sans(17.0),
            ink,
        );
        painter.text(
            Pos2::new(row.left() + 52.0, row.center().y + 11.0),
            Align2::LEFT_CENTER,
            detail,
            sans(13.5),
            ink2,
        );
        if response.has_focus() {
            focus_ring(ui, skin, row.shrink(3.0), 18.0);
        }
        if response.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
    }
    changed
}

// ---------------------------------------------------------------------------------------------
// Scrub bars
// ---------------------------------------------------------------------------------------------

/// A bar timeline you scrub by hovering (mouse) or dragging (touch). Bars up to the handle are
/// lit on a heat ramp, bars after it are dark, and the chosen column is ink with a knob.
pub fn scrub_bars(
    ui: &mut Ui,
    skin: &Skin,
    values: &[f32],
    selected: &mut usize,
    height: f32,
) -> Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    if values.is_empty() {
        return response;
    }
    let n = values.len();
    let step = rect.width() / n as f32;
    if let Some(pos) = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos())
    {
        let idx =
            (((pos.x - rect.left()) / step).floor() as isize).clamp(0, n as isize - 1) as usize;
        *selected = idx;
    }
    if response.has_focus() {
        let (left, right) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        if left {
            *selected = selected.saturating_sub(1);
        }
        if right {
            *selected = (*selected + 1).min(n - 1);
        }
    }
    let pick = (*selected).min(n - 1);
    let max = values.iter().copied().fold(f32::MIN_POSITIVE, f32::max);
    let painter = ui.painter();
    let bar_w = (step * 0.62).clamp(1.5, 14.0);
    let top_pad = 14.0;
    for (i, value) in values.iter().enumerate() {
        let frac = (value / max).clamp(0.04, 1.0);
        let x = rect.left() + step * (i as f32 + 0.5);
        let h = (rect.height() - top_pad) * frac;
        let bar = Rect::from_min_max(
            Pos2::new(x - bar_w / 2.0, rect.bottom() - h),
            Pos2::new(x + bar_w / 2.0, rect.bottom()),
        );
        let top = if i == pick {
            skin.p.ink_primary
        } else if i < pick {
            // Heat ramp: cooler far from the handle, hottest right behind it.
            let heat = 1.0 - ((pick - i) as f32 / n as f32).min(1.0);
            skin.p.accent.mix(skin.p.accent_hot, heat)
        } else {
            skin.p.hairline
        };
        // Bars run to the bottom edge and fade into the ground.
        let mut mesh = Mesh::default();
        mesh.colored_vertex(bar.left_top(), c(top));
        mesh.colored_vertex(bar.right_top(), c(top));
        mesh.colored_vertex(bar.left_bottom(), ca(top, 0.18));
        mesh.colored_vertex(bar.right_bottom(), ca(top, 0.18));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        painter.add(Shape::mesh(mesh));
        if i == pick {
            painter.circle_filled(Pos2::new(x, bar.top() - 6.0), 4.0, skin.ink());
        }
    }
    if response.has_focus() {
        focus_ring(ui, skin, rect, 6.0);
    }
    response
}

// ---------------------------------------------------------------------------------------------
// Hold to confirm
// ---------------------------------------------------------------------------------------------

/// Progress of a hold-to-confirm control: fills over `HOLD_SECONDS`, drains at twice that speed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HoldState {
    pub progress: f32,
    /// Set once the hold completes; cleared when released, so one hold fires once.
    pub fired: bool,
}

impl HoldState {
    /// Advances by `dt` seconds. Returns true on the frame the hold completes.
    pub fn advance(&mut self, held: bool, dt: f32) -> bool {
        if !held {
            self.fired = false;
            self.progress = (self.progress - dt * 2.0 / HOLD_SECONDS).max(0.0);
            return false;
        }
        if self.fired {
            return false;
        }
        self.progress = (self.progress + dt / HOLD_SECONDS).min(1.0);
        if self.progress >= 1.0 {
            self.fired = true;
            self.progress = 0.0;
            return true;
        }
        false
    }
}

/// A destructive control that only fires after a full hold. Works with the pointer, or with
/// Space or Enter held while focused. Returns true once per completed hold.
pub fn hold_to_confirm(ui: &mut Ui, skin: &Skin, id: Id, label: &str, enabled: bool) -> bool {
    let tone = skin.p.danger;
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), sans(15.0), c(tone));
    let size = Vec2::new(galley.size().x + 44.0, 44.0);
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let key_held = response.has_focus()
        && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter));
    let held = enabled && (response.is_pointer_button_down_on() || key_held);
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    let mut state: HoldState = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let fired = state.advance(held, dt);
    ui.data_mut(|d| d.insert_temp(id, state));
    if state.progress > 0.0 || held {
        ui.ctx().request_repaint();
    }

    let radius = CornerRadius::same(22);
    let painter = ui.painter();
    let outline = if enabled { tone } else { skin.p.hairline };
    painter.rect_filled(rect, radius, ca(tone, if enabled { 0.10 } else { 0.0 }));
    if state.progress > 0.0 {
        let fill = Rect::from_min_max(
            rect.min,
            Pos2::new(rect.left() + rect.width() * state.progress, rect.bottom()),
        );
        painter
            .with_clip_rect(fill)
            .rect_filled(rect, radius, ca(tone, 0.45));
    }
    painter.rect_stroke(rect, radius, line(1.5, c(outline)), StrokeKind::Inside);
    let text = if enabled { skin.ink() } else { skin.ink2() };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        sans(15.0),
        text,
    );
    if response.has_focus() {
        focus_ring(ui, skin, rect, 22.0);
    }
    fired
}

// ---------------------------------------------------------------------------------------------
// Charts
// ---------------------------------------------------------------------------------------------

/// One row of a horizontal bar chart: label, bar on a hairline track, right-aligned figure.
pub fn bar_row(ui: &mut Ui, skin: &Skin, label: &str, figure: &str, fraction: f32, color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
    let painter = ui.painter();
    let label_w = (width * 0.30).clamp(110.0, 170.0);
    let figure_w = 120.0;
    painter.text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        mono(13.0),
        skin.ink(),
    );
    painter.text(
        Pos2::new(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        figure,
        mono(13.0),
        skin.ink2(),
    );
    let track = Rect::from_min_max(
        Pos2::new(rect.left() + label_w, rect.center().y - 3.0),
        Pos2::new(rect.right() - figure_w, rect.center().y + 3.0),
    );
    painter.rect_filled(track, 3.0, ca(skin.p.hairline, 0.45));
    let lit = Rect::from_min_size(
        track.min,
        Vec2::new(
            (track.width() * fraction.clamp(0.0, 1.0)).max(3.0),
            track.height(),
        ),
    );
    painter.rect_filled(lit, 3.0, color);
}

/// One CPU Sets lane: a labelled row of logical-processor cells.
pub fn cpu_lane(ui: &mut Ui, skin: &Skin, label: &str, detail: &str, count: usize, color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        rect.left_top(),
        Align2::LEFT_TOP,
        label,
        sans(14.0),
        skin.ink(),
    );
    painter.text(
        rect.right_top(),
        Align2::RIGHT_TOP,
        detail,
        mono(12.5),
        skin.ink2(),
    );
    if count == 0 {
        return;
    }
    let gap = 3.0;
    let cell = ((width - gap * (count as f32 - 1.0)) / count as f32).clamp(4.0, 22.0);
    for i in 0..count {
        let x = rect.left() + (cell + gap) * i as f32;
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 24.0), Vec2::new(cell, 16.0));
        painter.rect_filled(r, 2.0, color);
    }
}

/// A status word with a 1 px outline: `DRY-RUN`, `LIVE`.
pub fn state_word(ui: &mut Ui, text: &str, ink: Color32, fill: Color32, outline: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), mono(12.5), ink);
    let size = Vec2::new(galley.size().x + 20.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 12.0, fill);
    painter.rect_stroke(rect, 12.0, line(1.0, outline), StrokeKind::Inside);
    painter.galley(rect.center() - galley.size() / 2.0, galley, ink);
}

/// Runs `left` then `right` side by side when there is room, stacked when there is not.
/// Returns the two column rects so each side can be laid out in turn.
pub fn column_rects(ui: &Ui, left_fraction: f32, gap: f32, min_width: f32) -> Option<(Rect, Rect)> {
    let area = ui.available_rect_before_wrap();
    if area.width() < min_width {
        return None;
    }
    let left_w = (area.width() - gap) * left_fraction;
    let left = Rect::from_min_size(area.min, Vec2::new(left_w, area.height()));
    let right = Rect::from_min_max(Pos2::new(left.right() + gap, area.top()), area.max);
    Some((left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_fires_once_after_the_full_duration_and_drains_twice_as_fast() {
        let mut hold = HoldState::default();
        let dt = 0.1;
        let mut frames = 0;
        while !hold.advance(true, dt) {
            frames += 1;
            assert!(frames < 100, "hold never completed");
        }
        // 1.2 s at 0.1 s per frame.
        assert!((11..=12).contains(&frames), "took {frames} frames");
        // Still held: it must not fire again until released.
        assert!((0..30).all(|_| !hold.advance(true, dt)));
        assert!(!hold.advance(false, dt));

        // A half hold drains in half the time it took to fill.
        let mut hold = HoldState::default();
        for _ in 0..6 {
            hold.advance(true, dt);
        }
        let filled = hold.progress;
        for _ in 0..3 {
            hold.advance(false, dt);
        }
        assert!(hold.progress.abs() < 1e-4, "left {}", hold.progress);
        assert!(filled > 0.45);
    }

    #[test]
    fn a_released_hold_never_fires() {
        let mut hold = HoldState::default();
        for _ in 0..200 {
            assert!(!hold.advance(true, 0.05));
            assert!(!hold.advance(false, 0.05));
        }
    }

    #[test]
    fn every_reading_character_has_a_glyph() {
        for reading in ["500.0", "11,202", "31.67", "0.15", "-1,234.5"] {
            for ch in reading.chars() {
                assert!(glyph_is_drawable(ch), "{ch:?}");
                let lit: u32 = glyph(ch).rows.iter().map(|r| r.count_ones()).sum();
                assert!(lit > 0, "{ch:?} lights no dots");
            }
        }
        // Digits are distinct bitmaps on a 5x7 grid.
        let digits: Vec<[u8; 7]> = ('0'..='9').map(|d| glyph(d).rows).collect();
        for (i, a) in digits.iter().enumerate() {
            assert!(a.iter().all(|row| *row < 32));
            assert!(digits.iter().skip(i + 1).all(|b| a != b));
        }
    }

    #[test]
    fn readings_are_grouped_and_fixed() {
        assert_eq!(format_reading(11_202.4, 0), "11,202");
        assert_eq!(format_reading(500.0, 1), "500.0");
        assert_eq!(format_reading(31.674, 2), "31.67");
        assert_eq!(format_reading(0.15, 2), "0.15");
    }
}
