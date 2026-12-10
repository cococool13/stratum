//! Stratum's native shell: pure Rust on eframe/egui, no web view.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod data;
mod home;
mod ledger;
mod matrix;
mod palette;
mod skin;
mod system;
mod telemetry;
mod widgets;

use std::path::PathBuf;

use eframe::egui;

const USAGE: &str = "\
stratum-gui: Stratum's native shell. Opens in dry run; nothing changes until LIVE is armed.

  --theme <oxide-haze|moon-haze|shrine-gate>   Use this theme for one run
  --ledger <path>                              Ledger file to read (default stratum-ledger.json)
  --capture <dir>                              Save a screenshot of every view and theme, then exit
  --help";

fn parse_args(args: impl Iterator<Item = String>) -> Result<app::Options, String> {
    let mut options = app::Options::default();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--theme" => {
                let name = value("--theme")?;
                name.parse::<stratum_theme::ThemeId>()
                    .map_err(|e| e.to_string())?;
                options.theme = Some(name);
            }
            "--ledger" => options.ledger = Some(PathBuf::from(value("--ledger")?)),
            "--capture" => options.capture = Some(PathBuf::from(value("--capture")?)),
            // LIVE is only ever armed by hand inside the app, so this flag is accepted and inert.
            "--dry-run" => {}
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument '{other}'\n\n{USAGE}")),
        }
    }
    Ok(options)
}

fn main() -> eframe::Result<()> {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(if message == USAGE { 0 } else { 2 });
        }
    };
    let Some(data) = data::Data::load() else {
        eprintln!("stratum-gui: built-in reference data is not valid");
        std::process::exit(1);
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Stratum")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Stratum",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, options, data)))),
    )
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<app::Options, String> {
        parse_args(list.iter().map(|s| (*s).to_string()))
    }

    #[test]
    fn arguments_parse_and_bad_ones_are_refused() {
        let options = args(&["--theme", "moon", "--ledger", "x.json", "--dry-run"]).expect("valid");
        assert_eq!(options.theme.as_deref(), Some("moon"));
        assert_eq!(options.ledger, Some(PathBuf::from("x.json")));
        assert!(options.capture.is_none());
        assert!(args(&["--theme", "dracula"]).is_err());
        assert!(args(&["--theme"]).is_err());
        assert!(
            args(&["--live"]).is_err(),
            "there is no flag that starts in LIVE"
        );
    }
}
