//! The Stratum app: one window, no web view, nothing left running after it closes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod drivers;
mod history;
mod image;
mod skin;
mod tune;
mod widgets;
mod worker;

use std::path::PathBuf;

use eframe::egui;

/// `--capture <folder>` saves a picture of every screen, for checking the design.
fn capture_dir(mut args: impl Iterator<Item = String>) -> Result<Option<PathBuf>, String> {
    match (args.next().as_deref(), args.next()) {
        (None, _) => Ok(None),
        (Some("--capture"), Some(dir)) => Ok(Some(dir.into())),
        _ => Err("usage: stratum-gui [--capture <folder>]".into()),
    }
}

fn main() -> eframe::Result<()> {
    let capture = capture_dir(std::env::args().skip(1)).unwrap_or_else(|usage| {
        eprintln!("{usage}");
        std::process::exit(2);
    });
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Stratum")
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([940.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("Stratum", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, capture)))))
}
