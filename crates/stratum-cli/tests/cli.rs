//! Behavioural tests against the real `stratum` binary: JSON stays pure for scripts,
//! `--pretty` renders the guided output, and `watch --render-once` never blocks.

#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};

use stratum_executor::ApplyReport;
use stratum_probe::BenchmarkReport;
use stratum_types::{MythEntry, ResolvedPlan, RuleSpec};

const FINGERPRINT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/cohenpc-fingerprint.json"
);
const CAPTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/data/cohenpc-capture-10s.json");

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A private scratch directory, so tests never read or write the user's real skin file.
fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "stratum-cli-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn stratum_in(dir: &PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_stratum"))
        .args(args)
        .current_dir(dir)
        .env("STRATUM_THEME_FILE", dir.join("stratum-theme.toml"))
        .env_remove("STRATUM_THEME")
        .env_remove("NO_COLOR")
        .output()
        .expect("stratum runs")
}

fn stratum(args: &[&str]) -> Output {
    stratum_in(&scratch(), args)
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "exit {:?}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).expect("utf-8 stdout")
}

#[test]
fn every_original_subcommand_is_still_listed() {
    let help = stdout(&stratum(&["--help"]));
    for name in [
        "fingerprint",
        "catalog",
        "myths",
        "plan",
        "apply",
        "revert",
        "probe",
        "bench",
        "uefi",
        "gpu",
        "iso",
        "vhdx",
        "session",
        "drift-task",
        "watch",
        "theme",
    ] {
        assert!(help.contains(name), "help is missing subcommand {name}");
    }
}

#[test]
fn piped_catalog_and_myths_are_pure_json() {
    let text = stdout(&stratum(&["catalog"]));
    assert!(
        !text.contains('\x1b'),
        "piped output must carry no escape codes"
    );
    let rules: Vec<RuleSpec> = serde_json::from_str(&text).expect("catalog is JSON");
    assert_eq!(rules.len(), 93);

    let tier1: Vec<RuleSpec> =
        serde_json::from_str(&stdout(&stratum(&["catalog", "--max-tier", "1"]))).expect("JSON");
    assert_eq!(tier1.len(), 59);

    let myths: Vec<MythEntry> =
        serde_json::from_str(&stdout(&stratum(&["--json", "myths"]))).expect("myths is JSON");
    assert_eq!(myths.len(), 11);
}

#[test]
fn piped_plan_is_json_and_out_writes_the_same_plan() {
    let dir = scratch();
    let text = stdout(&stratum_in(
        &dir,
        &[
            "plan",
            "--fingerprint",
            FINGERPRINT,
            "--probe",
            CAPTURE,
            "--max-tier",
            "2",
            "--out",
            "plan.json",
        ],
    ));
    let plan: ResolvedPlan = serde_json::from_str(&text).expect("plan is JSON");
    assert_eq!(plan.fingerprint_hostname, "COHENPC");
    assert!(plan.findings.iter().any(|f| f.code == "DIAG_DPC_STORM"
        && f.title.contains("11202 DPC/s")
        && f.title.contains("2.67%")));
    let saved: ResolvedPlan =
        serde_json::from_str(&std::fs::read_to_string(dir.join("plan.json")).expect("plan file"))
            .expect("saved plan is JSON");
    assert_eq!(saved, plan);
}

#[test]
fn pretty_plan_is_a_hairline_table_with_risk_words_and_the_mode_in_the_header() {
    let text = stdout(&stratum(&[
        "--pretty",
        "plan",
        "--fingerprint",
        FINGERPRINT,
        "--probe",
        CAPTURE,
        "--max-tier",
        "2",
    ]));
    assert!(text.contains("\x1b[38;2;"), "pretty output is truecolor");
    let plain = strip_ansi(&text);
    let header = plain
        .lines()
        .find(|l| l.contains("STRATUM"))
        .expect("header line");
    assert!(header.contains("plan") && header.contains("[DRY-RUN]") && header.contains("COHENPC"));
    for column in ["Rule", "Category", "Risk", "Evidence", "Action"] {
        assert!(plain.contains(column), "missing column {column}");
    }
    assert!(plain.contains("─────"), "table uses a hairline rule");
    assert!(plain.contains("SAFE") && plain.contains("TRADE-OFF"));
    for boxy in ['│', '┌', '+', '|'] {
        assert!(
            !plain.lines().any(|l| l.trim_start().starts_with(boxy)),
            "no boxed table borders"
        );
    }
    assert!(
        plain.contains("Wdf01000.sys") && plain.contains("11,202/s") && plain.contains("267.26 ms")
    );
    assert!(plain.contains("Plan compiled. Nothing was changed."));
}

#[test]
fn no_color_keeps_the_layout_and_drops_the_escapes() {
    let dir = scratch();
    let out = Command::new(env!("CARGO_BIN_EXE_stratum"))
        .args(["--pretty", "catalog", "--max-tier", "1"])
        .current_dir(&dir)
        .env("STRATUM_THEME_FILE", dir.join("stratum-theme.toml"))
        .env("NO_COLOR", "1")
        .output()
        .expect("stratum runs");
    let text = stdout(&out);
    assert!(!text.contains('\x1b'));
    assert!(text.contains("STRATUM  catalog  [DRY-RUN]"));
    assert!(text.contains("59 rules: 59 safe"));
}

#[test]
fn apply_dry_run_is_json_when_piped_and_guided_with_pretty() {
    let dir = scratch();
    stdout(&stratum_in(
        &dir,
        &[
            "plan",
            "--fingerprint",
            FINGERPRINT,
            "--max-tier",
            "1",
            "--out",
            "plan.json",
        ],
    ));

    let json = stdout(&stratum_in(
        &dir,
        &["apply", "--plan", "plan.json", "--dry-run"],
    ));
    let report: ApplyReport = serde_json::from_str(&json).expect("apply report is JSON");
    assert!(report.dry_run);
    assert!(report.rules_processed > 0 && report.actions_recorded >= report.rules_processed);

    let pretty = strip_ansi(&stdout(&stratum_in(
        &dir,
        &["apply", "--plan", "plan.json", "--dry-run", "--pretty"],
    )));
    assert!(pretty.contains("STRATUM  apply  [DRY-RUN]"));
    assert!(pretty.contains(&format!(
        "{}/{}",
        report.rules_processed, report.rules_processed
    )));
    assert!(pretty.contains(&format!(
        "Dry-run verified {} rules, {} actions. Nothing was changed.",
        report.rules_processed, report.actions_recorded
    )));
    assert!(
        !dir.join("stratum-ledger.json").exists(),
        "a dry run must not write a ledger"
    );
}

#[test]
fn live_apply_header_says_live_and_is_refused_off_windows() {
    if cfg!(windows) {
        return;
    }
    let dir = scratch();
    stdout(&stratum_in(
        &dir,
        &[
            "plan",
            "--fingerprint",
            FINGERPRINT,
            "--max-tier",
            "1",
            "--out",
            "plan.json",
        ],
    ));
    let out = stratum_in(&dir, &["apply", "--plan", "plan.json", "--pretty"]);
    assert!(!out.status.success(), "live apply must fail off Windows");
    let text = strip_ansi(&String::from_utf8_lossy(&out.stdout));
    assert!(text.contains("STRATUM  apply  [LIVE]"));
    assert!(!dir.join("stratum-ledger.json").exists());
}

#[test]
fn bench_quick_is_json_when_piped_and_charts_with_pretty() {
    let json = stdout(&stratum(&["bench", "--quick"]));
    let report: BenchmarkReport = serde_json::from_str(&json).expect("bench report is JSON");
    assert!(report.scheduler_wakeup.p99_us >= report.scheduler_wakeup.p50_us);

    let pretty = strip_ansi(&stdout(&stratum(&["bench", "--quick", "--pretty"])));
    assert!(pretty.contains("STRATUM  bench  [DRY-RUN]"));
    assert!(pretty.contains("3/3"));
    assert!(pretty.contains("Scheduler wakeup") && pretty.contains('█'));
    assert!(pretty.contains("Benchmark complete in"));
}

#[test]
fn watch_render_once_prints_one_frame_and_exits() {
    let out = stratum(&["watch", "--render-once"]);
    let text = stdout(&out);
    for title in [
        "[1] Topology & CPU Sets",
        "[2] DPC/ISR & Latency",
        "[3] Catalog (93 Rules)",
        "[4] Ledger & Stream",
    ] {
        assert!(text.contains(title), "frame is missing {title}");
    }
    assert!(text.contains("[DRY-RUN]"));
    assert!(
        text.contains("Wdf01000.sys") && text.contains("11,202/s") && text.contains("267.26 ms")
    );
    assert!(text.contains("500.0 µs") && text.contains("31.67 ns/hop"));
    assert!(text.contains("wakeup p99"));
    assert!(
        text.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c)),
        "latency graph is drawn in braille dots"
    );
    assert_eq!(text.lines().count(), 40);
    assert!(text.lines().all(|l| l.chars().count() <= 120));
}

#[test]
fn watch_render_once_honours_size_theme_and_pretty() {
    let small = stdout(&stratum(&[
        "watch",
        "--render-once",
        "--width",
        "90",
        "--height",
        "28",
    ]));
    assert_eq!(small.lines().count(), 28);
    assert!(small.contains("[3] Catalog (93 Rules)"));

    let shrine = stdout(&stratum(&[
        "--pretty",
        "--theme",
        "shrine-gate",
        "watch",
        "--render-once",
    ]));
    assert!(
        shrine.contains("\x1b[48;2;16;18;30m"),
        "frame is painted on the Shrine Gate canvas"
    );
    assert!(strip_ansi(&shrine).contains("theme shrine-gate"));
}

#[test]
fn watch_without_a_terminal_explains_itself() {
    let out = stratum(&["watch"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--render-once"));
}

#[test]
fn theme_set_persists_for_later_runs_and_the_flag_overrides_it() {
    let dir = scratch();
    let show = |args: &[&str]| -> serde_json::Value {
        serde_json::from_str(&stdout(&stratum_in(&dir, args))).expect("theme JSON")
    };

    let initial = show(&["theme", "show"]);
    assert_eq!(initial["theme"], "oxide-haze");
    assert_eq!(initial["palette"]["background"], "#232836");
    assert_eq!(initial["palette"]["accent"], "#7C2D32");
    assert_eq!(
        initial["grain_alpha"].as_f64().map(|v| (v * 100.0).round()),
        Some(5.0)
    );

    let set = show(&["theme", "set", "shrine-gate"]);
    assert_eq!(set["theme"], "shrine-gate");
    let file = std::fs::read_to_string(dir.join("stratum-theme.toml")).expect("skin file written");
    assert!(file.contains("theme = \"shrine-gate\""));

    let after = show(&["theme"]);
    assert_eq!(after["theme"], "shrine-gate");
    assert_eq!(after["palette"]["background"], "#10121E");
    assert_eq!(after["scanline_triad_px"], 18);
    assert!(
        after["contrast"]
            .as_array()
            .expect("contrast audit")
            .iter()
            .all(|c| c["pass"] == true)
    );

    let flagged = show(&["--theme", "moon-haze", "theme", "show"]);
    assert_eq!(flagged["theme"], "moon-haze");
    assert_eq!(flagged["saved_theme"], "shrine-gate");
    assert_eq!(flagged["palette"]["background"], "#E2D8C7");

    let bad = stratum_in(&dir, &["theme", "set", "dracula"]);
    assert!(!bad.status.success());
}

#[test]
fn pretty_output_is_painted_with_the_active_theme() {
    let moon = stdout(&stratum(&["--pretty", "--theme", "moon-haze", "myths"]));
    assert!(
        moon.contains("\x1b[48;2;226;216;199m"),
        "Moon Haze canvas #E2D8C7"
    );
    assert!(
        moon.contains("\x1b[38;2;35;40;54m"),
        "Moon Haze ink #232836"
    );
    let oxide = stdout(&stratum(&["--pretty", "--theme", "oxide-haze", "myths"]));
    assert!(
        oxide.contains("\x1b[48;2;35;40;54m"),
        "Oxide Haze canvas #232836"
    );
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}
