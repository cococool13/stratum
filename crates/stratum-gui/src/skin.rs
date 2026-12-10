//! The shared skin, applied to egui: visuals, the atmospheric canvas, film grain, CRT scanlines.

use eframe::egui::{
    self, Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontId, Mesh, Painter, Pos2,
    Rect, Shape, Stroke, TextStyle, TextureHandle, TextureOptions, TextureWrapMode, Visuals,
};
use std::sync::Arc;
use stratum_theme::{Rgb, ThemePalette};

const GABARITO_REGULAR: &[u8] = include_bytes!("../assets/fonts/Gabarito-Regular.ttf");
const GABARITO_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Gabarito-SemiBold.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");

pub fn c(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

/// `rgb` at `alpha`, premultiplied in gamma space. egui 0.31 blends in gamma space but its own
/// `from_rgba_unmultiplied` premultiplies in linear space, which turns a 5% white into a 35% one.
pub fn ca(rgb: Rgb, alpha: f32) -> Color32 {
    let a = alpha.clamp(0.0, 1.0);
    let m = |v: u8| (f32::from(v) * a).round() as u8;
    Color32::from_rgba_premultiplied(m(rgb.0), m(rgb.1), m(rgb.2), (a * 255.0).round() as u8)
}

/// A stroke with an explicit `f32` width.
pub const fn line(width: f32, color: Color32) -> Stroke {
    Stroke { width, color }
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "gabarito-regular".into(),
        Arc::new(FontData::from_static(GABARITO_REGULAR)),
    );
    fonts.font_data.insert(
        "gabarito-semibold".into(),
        Arc::new(FontData::from_static(GABARITO_SEMIBOLD)),
    );
    fonts.font_data.insert(
        "jetbrains-mono".into(),
        Arc::new(FontData::from_static(JETBRAINS_MONO)),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "gabarito-regular".into());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "jetbrains-mono".into());
    let mut display_chain = vec!["gabarito-semibold".into(), "gabarito-regular".into()];
    if let Some(prop) = fonts.families.get(&FontFamily::Proportional) {
        for f in prop {
            if f != "gabarito-regular" {
                display_chain.push(f.clone());
            }
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("display".into()), display_chain);
    ctx.set_fonts(fonts);
}

const GRAIN_TILE: usize = 128;
/// One RGB phosphor triad is this many pixels wide; a scanline gap closes every `TRIAD_ROWS`.
const TRIAD_ROWS: usize = 6;

#[derive(Clone)]
pub struct Skin {
    pub p: ThemePalette,
    grain: TextureHandle,
    triad: TextureHandle,
    triad_px: u16,
}

/// Deterministic noise, so the grain never shimmers between frames or runs.
fn xorshift(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

fn grain_image() -> ColorImage {
    let mut seed = 0x9E37_79B9_u32;
    let pixels = (0..GRAIN_TILE * GRAIN_TILE)
        .map(|_| {
            let r = xorshift(&mut seed);
            let tone = if r & 1 == 0 {
                Rgb(255, 255, 255)
            } else {
                Rgb(0, 0, 0)
            };
            ca(tone, ((r >> 8) & 0xFF) as f32 / 255.0)
        })
        .collect();
    ColorImage {
        size: [GRAIN_TILE, GRAIN_TILE],
        pixels,
    }
}

/// One tile of a slot-mask CRT: three phosphor stripes (R, G, B) with a dark gutter after each,
/// and a dark scanline closing every tile row.
fn triad_image(triad_px: usize) -> ColorImage {
    let stripe = (triad_px / 3).max(1);
    let lit = (stripe * 2 / 3).max(1);
    let phosphors = [Rgb(255, 70, 60), Rgb(110, 255, 120), Rgb(90, 130, 255)];
    let mut pixels = Vec::with_capacity(triad_px * TRIAD_ROWS);
    for y in 0..TRIAD_ROWS {
        for x in 0..triad_px {
            let in_stripe = x % stripe < lit;
            pixels.push(if y == TRIAD_ROWS - 1 || !in_stripe {
                ca(Rgb(0, 0, 0), 0.55)
            } else {
                ca(phosphors[(x / stripe).min(2)], 0.16)
            });
        }
    }
    ColorImage {
        size: [triad_px, TRIAD_ROWS],
        pixels,
    }
}

fn tiled() -> TextureOptions {
    TextureOptions {
        wrap_mode: TextureWrapMode::Repeat,
        ..TextureOptions::NEAREST
    }
}

impl Skin {
    pub fn new(ctx: &egui::Context, p: ThemePalette) -> Self {
        install_fonts(ctx);
        let triad_px = p.scanline_triad_px.max(18);
        let skin = Self {
            p,
            grain: ctx.load_texture("stratum-grain", grain_image(), tiled()),
            triad: ctx.load_texture("stratum-triad", triad_image(usize::from(triad_px)), tiled()),
            triad_px,
        };
        skin.apply(ctx);
        skin
    }

    pub fn set(&mut self, ctx: &egui::Context, p: ThemePalette) {
        if p.scanline_triad_px != 0 && p.scanline_triad_px != self.triad_px {
            self.triad_px = p.scanline_triad_px;
            self.triad = ctx.load_texture(
                "stratum-triad",
                triad_image(usize::from(self.triad_px)),
                tiled(),
            );
        }
        self.p = p;
        self.apply(ctx);
    }

    pub fn ink(&self) -> Color32 {
        c(self.p.ink_primary)
    }

    pub fn ink2(&self) -> Color32 {
        c(self.p.ink_secondary)
    }

    pub fn hot(&self) -> Color32 {
        c(self.p.accent_hot)
    }

    pub fn hairline(&self) -> Stroke {
        line(1.0, c(self.p.hairline))
    }

    fn apply(&self, ctx: &egui::Context) {
        let p = &self.p;
        let mut visuals = if p.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.override_text_color = Some(c(p.ink_primary));
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = c(p.elevated);
        visuals.window_stroke = line(1.0, c(p.hairline));
        visuals.extreme_bg_color = c(p.surface);
        visuals.faint_bg_color = c(p.surface);
        visuals.hyperlink_color = c(p.accent_hot);
        visuals.selection.bg_fill = c(p.accent);
        visuals.selection.stroke = line(1.0, c(p.on_accent));
        visuals.widgets.noninteractive.bg_fill = c(p.surface);
        visuals.widgets.noninteractive.bg_stroke = line(1.0, c(p.hairline));
        visuals.widgets.noninteractive.fg_stroke = line(1.0, c(p.ink_secondary));
        for (state, fill, stroke) in [
            (&mut visuals.widgets.inactive, p.surface, p.hairline),
            (&mut visuals.widgets.hovered, p.elevated, p.ink_muted),
            (&mut visuals.widgets.active, p.elevated, p.accent_hot),
            (&mut visuals.widgets.open, p.elevated, p.ink_muted),
        ] {
            state.bg_fill = c(fill);
            state.weak_bg_fill = c(fill);
            state.bg_stroke = line(1.0, c(stroke));
            state.fg_stroke = line(1.0, c(p.ink_primary));
            state.corner_radius = egui::CornerRadius::same(6);
            state.expansion = 0.0;
        }
        ctx.set_visuals(visuals);
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(14.0, 7.0);
            style.spacing.interact_size.y = 32.0;
            style.text_styles = [
                (TextStyle::Heading, display(30.0)),
                (TextStyle::Body, sans(15.0)),
                (TextStyle::Button, sans(15.0)),
                (TextStyle::Monospace, mono(13.5)),
                (TextStyle::Small, sans(12.5)),
            ]
            .into();
        });
    }

    /// Full-bleed canvas: a haze gradient that ends in one edge of light whose colour is the
    /// system state, then grain or scanlines on top.
    pub fn paint_canvas(&self, ctx: &egui::Context, state: Rgb) {
        let p = &self.p;
        let rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let stops: [(f32, Rgb); 3] = match (p.dark, p.scanline_triad_px > 0 && p.grain_alpha == 0.0)
        {
            // Obsidian: the light rises from the bottom edge, as in the Shrine gate ladder.
            (true, true) => [
                (0.0, p.background),
                (0.62, p.background.mix(p.elevated, 0.7)),
                (1.0, p.elevated.mix(state, 0.5)),
            ],
            (true, false) => [
                (0.0, p.surface),
                (0.55, p.background),
                (1.0, p.background.mix(state, 0.22)),
            ],
            (false, _) => [
                (0.0, p.background),
                (0.45, p.surface),
                (1.0, p.background.mix(p.hairline, 0.25)),
            ],
        };
        let mut mesh = Mesh::default();
        for (i, (t, color)) in stops.iter().enumerate() {
            let y = rect.top() + rect.height() * t;
            mesh.colored_vertex(Pos2::new(rect.left(), y), c(*color));
            mesh.colored_vertex(Pos2::new(rect.right(), y), c(*color));
            if i > 0 {
                let base = (i as u32 - 1) * 2;
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 1, base + 2, base + 3);
            }
        }
        painter.add(Shape::mesh(mesh));

        if p.grain_alpha > 0.0 {
            // Texel alpha is uniform in 0..1, so twice the target gives the stated mean strength.
            let strength = ((p.grain_alpha * 2.0).min(1.0) * 255.0) as u8;
            self.tile(
                &painter,
                &self.grain,
                rect,
                GRAIN_TILE as f32,
                GRAIN_TILE as f32,
                strength,
            );
        } else if p.scanline_triad_px > 0 {
            self.paint_scanlines(&painter, rect, 0.55);
        }
    }

    /// CRT phosphor triads over `rect`. Used canvas-wide in Shrine Gate and inside telemetry
    /// cells elsewhere.
    pub fn paint_scanlines(&self, painter: &Painter, rect: Rect, strength: f32) {
        if self.p.scanline_triad_px == 0 {
            return;
        }
        let alpha = (strength.clamp(0.0, 1.0) * 255.0) as u8;
        self.tile(
            painter,
            &self.triad,
            rect,
            f32::from(self.triad_px),
            TRIAD_ROWS as f32,
            alpha,
        );
    }

    /// Tiles a texture at one texel per physical pixel.
    fn tile(
        &self,
        painter: &Painter,
        tex: &TextureHandle,
        rect: Rect,
        tw: f32,
        th: f32,
        alpha: u8,
    ) {
        let ppp = painter.ctx().pixels_per_point();
        let uv = Rect::from_min_max(
            Pos2::ZERO,
            Pos2::new(rect.width() * ppp / tw, rect.height() * ppp / th),
        );
        painter.image(
            tex.id(),
            rect,
            uv,
            Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triad_tile_is_three_phosphor_stripes_closed_by_a_scanline() {
        let img = triad_image(18);
        assert_eq!(img.size, [18, TRIAD_ROWS]);
        let px = |x: usize, y: usize| img.pixels[y * 18 + x];
        // Lit stripes lead with red, green, blue; each is followed by a dark gutter.
        assert!(px(0, 0).r() > px(0, 0).g() && px(0, 0).r() > px(0, 0).b());
        assert!(px(6, 0).g() > px(6, 0).r() && px(6, 0).g() > px(6, 0).b());
        assert!(px(12, 0).b() > px(12, 0).r() && px(12, 0).b() > px(12, 0).g());
        assert_eq!((px(5, 0).r(), px(5, 0).g(), px(5, 0).b()), (0, 0, 0));
        // The last row of the tile is the scanline gap.
        assert!((0..18).all(|x| px(x, TRIAD_ROWS - 1).r() == 0));
    }

    #[test]
    fn grain_is_deterministic_and_two_toned() {
        let (a, b) = (grain_image(), grain_image());
        assert_eq!(a.pixels, b.pixels);
        assert!(a.pixels.iter().any(|p| p.a() > 200));
        assert!(a.pixels.iter().any(|p| p.a() < 50));
    }
}
