//! `--capture <dir>`: a smoke run that walks every view in every theme, saves a screenshot of
//! each, and exits. It never saves the theme and never leaves dry run.

use std::path::PathBuf;

use eframe::egui::{self, ColorImage, Context};
use stratum_theme::ThemeId;

use crate::app::{App, View};

const SCENES: [&str; 8] = [
    "home",
    "preview",
    "telemetry",
    "matrix",
    "tier4",
    "ledger",
    "system",
    "palette",
];

pub struct Capture {
    dir: PathBuf,
    step: usize,
    scene_started: Option<f64>,
    requested: bool,
    pub saved: Vec<PathBuf>,
}

/// Uncompressed 24-bit BMP, written by hand so the binary carries no image encoder.
pub fn bmp_bytes(image: &ColorImage) -> Vec<u8> {
    let [w, h] = image.size;
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&((row * h) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for y in (0..h).rev() {
        for x in 0..w {
            let px = image.pixels[y * w + x];
            out.extend_from_slice(&[px.b(), px.g(), px.r()]);
        }
        out.resize(out.len() + row - w * 3, 0);
    }
    out
}

impl Capture {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            step: 0,
            scene_started: None,
            requested: false,
            saved: Vec::new(),
        }
    }

    fn stage(app: &mut App, ctx: &Context, theme: ThemeId, scene: &str) {
        app.set_theme(ctx, theme);
        app.pal.open = false;
        app.preview_open = false;
        match scene {
            "home" => app.view = View::Home,
            "preview" => {
                app.view = View::Home;
                app.preview_open = true;
                app.run_plan(ctx);
            }
            "telemetry" => app.view = View::Telemetry,
            "matrix" => {
                app.view = View::Matrix;
                app.max_tier = stratum_types::RiskTier::Tier2FeatureTradeoff;
                app.resolve();
            }
            "tier4" => {
                app.view = View::Matrix;
                app.max_tier = stratum_types::RiskTier::Tier4ExtremeRed;
                app.tier_filter = 4;
                app.resolve();
            }
            "ledger" => {
                app.view = View::Ledger;
                app.tier_filter = 0;
                app.max_tier = stratum_types::RiskTier::Tier2FeatureTradeoff;
                app.resolve();
                app.ledger_scrub = 21;
            }
            "system" => {
                app.view = View::System;
                app.section = 1;
            }
            _ => {
                app.view = View::Home;
                app.pal.open = true;
                app.pal.query = "@usb".into();
                app.pal.cursor = 0;
                app.pal.focus_pending = true;
            }
        }
    }

    pub fn drive(&mut self, app: &mut App, ctx: &Context) {
        ctx.request_repaint();
        let total = ThemeId::ALL.len() * SCENES.len();
        if self.step >= total {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let theme = ThemeId::ALL[self.step / SCENES.len()];
        let scene = SCENES[self.step % SCENES.len()];
        let now = ctx.input(|i| i.time);
        let Some(started) = self.scene_started else {
            Self::stage(app, ctx, theme, scene);
            self.scene_started = Some(now);
            return;
        };
        // Let glides settle; telemetry also waits for a few live samples.
        let settle = if scene == "telemetry" { 4.0 } else { 0.9 };
        if now - started < settle {
            return;
        }
        if !self.requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.requested = true;
            return;
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            let path = self.dir.join(format!("{}-{scene}.bmp", theme.slug()));
            match std::fs::create_dir_all(&self.dir)
                .and_then(|()| std::fs::write(&path, bmp_bytes(&image)))
            {
                Ok(()) => self.saved.push(path),
                Err(e) => eprintln!("stratum-gui: could not write {}: {e}", path.display()),
            }
            self.step += 1;
            self.scene_started = None;
            self.requested = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    #[test]
    fn bmp_is_bottom_up_bgr_with_padded_rows() {
        let image = ColorImage {
            size: [3, 2],
            pixels: vec![
                Color32::from_rgb(1, 2, 3),
                Color32::from_rgb(4, 5, 6),
                Color32::from_rgb(7, 8, 9),
                Color32::from_rgb(10, 11, 12),
                Color32::from_rgb(13, 14, 15),
                Color32::from_rgb(16, 17, 18),
            ],
        };
        let bmp = bmp_bytes(&image);
        // 3 px rows pad from 9 to 12 bytes.
        assert_eq!(bmp.len(), 54 + 12 * 2);
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(
            u32::from_le_bytes([bmp[2], bmp[3], bmp[4], bmp[5]]) as usize,
            bmp.len()
        );
        // First stored row is the bottom image row, as B, G, R.
        assert_eq!(&bmp[54..57], &[12, 11, 10]);
        assert_eq!(&bmp[54 + 12..54 + 15], &[3, 2, 1]);
    }
}
