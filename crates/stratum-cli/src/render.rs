//! Guided output: a plan table with a risk word per row, quiet progress, a bar chart, a sign-off.

use std::path::Path;

use stratum_executor::{ApplyReport, RevertReport};
use stratum_gpu::{ShaderCachePaths, StrippedDriverPlan};
use stratum_iso::{CompiledIsoPlan, VhdxCommandSequence};
use stratum_probe::BenchmarkReport;
use stratum_session::SessionIsolationPlan;
use stratum_theme::labels::{
    action_summary, block_reason_text, category_label, evidence_label, group_thousands,
    myth_verdict_label, short_cpu, short_gpu, tier_color, tier_word, topology_label,
};
use stratum_theme::{ThemeConfig, ThemePalette};
use stratum_types::*;
use stratum_uefi::{ScewinPatchPlan, UefiAuditItem};

use crate::style::{Cell, Ink, Page, bar_chart, col, col_right, table, truncate, width_of};

/// `1016.8` as `1,016.8`.
pub fn num(v: f64, decimals: usize) -> String {
    let fixed = format!("{v:.decimals$}");
    let (sign, body) = match fixed.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", fixed.as_str()),
    };
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let grouped = group_thousands(int.parse::<u64>().unwrap_or(0));
    match frac {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && width_of(&current) + 1 + width_of(word) > width {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub fn host_context(fp: &HardwareFingerprint) -> String {
    let mut parts = vec![fp.hostname.clone(), short_cpu(&fp.cpu.brand)];
    if let Some(gpu) = fp.gpus.first() {
        parts.push(short_gpu(&gpu.name));
    }
    parts.join(" · ")
}

fn rule_cols() -> [crate::style::Col; 5] {
    [
        col("Rule"),
        col("Category"),
        col("Risk"),
        col("Evidence"),
        col("Action"),
    ]
}

fn rule_row(p: &ThemePalette, rule: &RuleSpec) -> Vec<Cell> {
    vec![
        Cell::plain(rule.id.clone()),
        Cell::colored(category_label(rule.category), p.ink_secondary),
        Cell::colored(tier_word(rule.tier), tier_color(p, rule.tier)),
        Cell::colored(evidence_label(rule.evidence_status), p.ink_secondary),
        Cell::colored(truncate(&action_summary(rule), 18), p.ink_secondary),
    ]
}

fn kv(page: &mut Page<'_>, rows: &[(&str, String)]) {
    let label_w = rows.iter().map(|r| width_of(r.0)).max().unwrap_or(0);
    for (label, value) in rows {
        let line = format!(
            "{}  {value}",
            page.ink.muted(&crate::style::pad(label, label_w, false))
        );
        page.line(&line);
    }
}

fn on_off(v: bool) -> &'static str {
    if v { "on" } else { "off" }
}

pub fn fingerprint(ink: &Ink, fp: &HardwareFingerprint, saved: Option<&Path>) -> String {
    let mut page = Page::new(ink);
    page.header("fingerprint", false, &host_context(fp));
    let mut rows = vec![
        (
            "OS",
            format!(
                "{} (build {}.{})",
                fp.os.edition, fp.os.build_number, fp.os.ubr
            ),
        ),
        (
            "CPU",
            format!(
                "{} · {} cores, {} threads · {}",
                fp.cpu.brand,
                fp.cpu.physical_cores,
                fp.cpu.logical_processors,
                topology_label(fp.cpu.topology_class)
            ),
        ),
    ];
    for gpu in &fp.gpus {
        rows.push((
            "GPU",
            format!(
                "{} · {} MiB · MSI {} · ReBAR {}",
                gpu.name,
                group_thousands(gpu.vram_mb),
                on_off(gpu.msi_enabled),
                gpu.rebar_enabled.map_or("unknown", on_off)
            ),
        ));
    }
    for usb in &fp.usb_controllers {
        rows.push((
            "USB",
            format!(
                "{} · {:?}{}",
                usb.name,
                usb.root_origin,
                if usb.attached_high_polling_hid {
                    " · high-polling HID attached"
                } else {
                    ""
                }
            ),
        ));
    }
    for nic in &fp.network_adapters {
        rows.push((
            "NIC",
            format!(
                "{} · interrupt moderation {}",
                nic.name,
                nic.interrupt_moderation.as_deref().unwrap_or("unknown")
            ),
        ));
    }
    rows.push((
        "Board",
        format!(
            "{} {} · {:?} {}",
            fp.uefi.motherboard_vendor,
            fp.uefi.motherboard_model,
            fp.uefi.bios_vendor,
            fp.uefi.bios_version
        ),
    ));
    rows.push((
        "Security",
        format!(
            "Secure Boot {} · TPM 2.0 {} · VBS {} · HVCI {}",
            on_off(fp.uefi.secure_boot_enabled),
            on_off(fp.uefi.tpm_2_0_present),
            on_off(fp.uefi.vbs_running),
            on_off(fp.uefi.hvci_running)
        ),
    ));
    let installed: Vec<String> = fp
        .anti_cheats
        .iter()
        .filter(|a| a.installed)
        .map(|a| format!("{:?}", a.kind))
        .collect();
    rows.push((
        "Anti-cheat",
        if installed.is_empty() {
            "none installed".into()
        } else {
            installed.join(", ")
        },
    ));
    kv(&mut page, &rows);
    let tail = match saved {
        Some(p) => format!("Fingerprint saved to {}. Nothing was changed.", p.display()),
        None => "Fingerprint read. Nothing was changed.".into(),
    };
    page.sign_off(&tail);
    page.finish()
}

pub fn catalog(ink: &Ink, rules: &[RuleSpec], total: usize, max_tier: RiskTier) -> String {
    let mut page = Page::new(ink);
    page.header(
        "catalog",
        false,
        &format!(
            "{} of {total} rules · up to tier {}",
            rules.len(),
            max_tier.code()
        ),
    );
    let rows: Vec<Vec<Cell>> = rules.iter().map(|r| rule_row(&ink.p, r)).collect();
    table(&mut page, &rule_cols(), &rows, 0);
    let count = |t: RiskTier| rules.iter().filter(|r| r.tier == t).count();
    page.sign_off(&format!(
        "{} rules: {} safe, {} trade-off, {} security, {} extreme.",
        rules.len(),
        count(RiskTier::Tier1ProvenSafe),
        count(RiskTier::Tier2FeatureTradeoff),
        count(RiskTier::Tier3SecurityAntiCheatTradeoff),
        count(RiskTier::Tier4ExtremeRed)
    ));
    page.finish()
}

pub fn myths(ink: &Ink, myths: &[MythEntry]) -> String {
    let mut page = Page::new(ink);
    page.header(
        "myths",
        false,
        &format!("{} tweaks Stratum refuses to ship", myths.len()),
    );
    let text_w = ink.width.saturating_sub(13).max(30);
    for myth in myths {
        let verdict = myth_verdict_label(myth.verdict);
        let color = match myth.verdict {
            MythVerdict::ActivelyHarmful | MythVerdict::ContextuallyDestructive => ink.p.danger,
            MythVerdict::PurePlacebo | MythVerdict::MeasurementNoise => ink.p.caution,
        };
        for (i, line) in wrap(&myth.popular_claim, text_w).iter().enumerate() {
            let lead = if i == 0 { verdict } else { "" };
            page.line(&format!(
                "{}  {line}",
                ink.fg(color, &crate::style::pad(lead, 11, false))
            ));
        }
        for line in wrap(&myth.kernel_truth, text_w) {
            page.line(&format!("{}  {}", " ".repeat(11), ink.secondary(&line)));
        }
        page.blank();
    }
    page.line(&format!(
        "{} myths on file. Nothing was changed.",
        myths.len()
    ));
    page.blank();
    page.finish()
}

fn rate_per_s(count: u64, duration_s: u32) -> u64 {
    if duration_s == 0 {
        count
    } else {
        (count as f64 / f64::from(duration_s)).round() as u64
    }
}

fn driver_bars(page: &mut Page<'_>, report: &ProbeReport) {
    let mut rows = Vec::new();
    for (kind, stats) in [("DPC", &report.dpc_stats), ("ISR", &report.isr_stats)] {
        for stat in stats.iter().take(5) {
            rows.push((
                format!("{kind}  {}", stat.module_name),
                stat.total_ms,
                format!(
                    "{}/s  {} ms",
                    group_thousands(rate_per_s(stat.count, report.duration_seconds)),
                    num(stat.total_ms, 2)
                ),
            ));
        }
    }
    if rows.is_empty() {
        return;
    }
    page.label(&format!(
        "Kernel time by module over {} s",
        report.duration_seconds
    ));
    bar_chart(page, &rows);
}

fn findings(page: &mut Page<'_>, findings: &[DiagnosticFinding]) {
    let ink = page.ink;
    let text_w = ink.width.saturating_sub(10).max(30);
    for f in findings {
        let (word, color) = match f.severity {
            FindingSeverity::Critical => ("CRITICAL", ink.p.danger),
            FindingSeverity::Warning => ("WARNING", ink.p.warning),
            FindingSeverity::Info => ("INFO", ink.p.ink_secondary),
        };
        for (i, line) in wrap(&f.title, text_w).iter().enumerate() {
            let lead = if i == 0 { word } else { "" };
            page.line(&format!(
                "{}  {line}",
                ink.fg(color, &crate::style::pad(lead, 8, false))
            ));
        }
        if let Some(action) = &f.manual_action {
            for line in wrap(action, text_w) {
                page.line(&format!("{}  {}", " ".repeat(8), ink.secondary(&line)));
            }
        }
    }
}

pub struct PlanView<'a> {
    pub plan: &'a ResolvedPlan,
    pub catalog: &'a [RuleSpec],
    pub fp: &'a HardwareFingerprint,
    pub probe: Option<&'a ProbeReport>,
    pub max_tier: RiskTier,
    pub saved: Option<&'a Path>,
}

pub fn plan(ink: &Ink, v: &PlanView<'_>) -> String {
    let mut page = Page::new(ink);
    let path = match v.plan.path {
        OptimizationPath::NewPgos => "New PGOS",
        OptimizationPath::OgClassic => "OG Classic",
    };
    page.header(
        "plan",
        false,
        &format!(
            "{} · {path} · up to tier {}",
            host_context(v.fp),
            v.max_tier.code()
        ),
    );
    if !v.plan.findings.is_empty() {
        findings(&mut page, &v.plan.findings);
        page.blank();
    }

    let accepted: Vec<&RuleSpec> = v
        .plan
        .ordered_rule_ids
        .iter()
        .filter_map(|id| v.catalog.iter().find(|r| &r.id == id))
        .collect();
    if accepted.is_empty() {
        page.line("No rule qualifies for this machine at this tier.");
    } else {
        let rows: Vec<Vec<Cell>> = accepted.iter().map(|r| rule_row(&ink.p, r)).collect();
        table(&mut page, &rule_cols(), &rows, 0);
    }
    page.blank();
    page.line(&format!(
        "{} accepted, {} blocked. {} {}",
        v.plan.ordered_rule_ids.len(),
        v.plan.blocked_rules.len(),
        if v.plan.requires_reboot {
            "Reboot required."
        } else {
            "No reboot needed."
        },
        if v.plan.cbs_servicing_intact {
            "Windows servicing stays intact."
        } else {
            "Windows servicing will break."
        }
    ));

    if !v.plan.blocked_rules.is_empty() {
        page.blank();
        page.label("Blocked");
        const SHOWN: usize = 6;
        let rows: Vec<Vec<Cell>> = v
            .plan
            .blocked_rules
            .iter()
            .take(SHOWN)
            .map(|b| {
                let why = b.reasons.first().map(block_reason_text).unwrap_or_default();
                vec![
                    Cell::plain(b.rule_id.clone()),
                    Cell::colored(why, ink.p.ink_secondary),
                ]
            })
            .collect();
        table(&mut page, &[col("Rule"), col("Reason")], &rows, 1);
        if v.plan.blocked_rules.len() > SHOWN {
            let more = format!("and {} more", v.plan.blocked_rules.len() - SHOWN);
            page.line(&ink.muted(&more));
        }
    }

    if let Some(probe) = v.probe {
        page.blank();
        driver_bars(&mut page, probe);
    }

    let next = match v.saved {
        Some(p) => format!("stratum apply --plan {} --dry-run", p.display()),
        None => "stratum plan ... --out plan.json".into(),
    };
    page.blank();
    page.line("Plan compiled. Nothing was changed.");
    page.line(&format!("{}  {}", ink.muted("Next"), ink.hot(&next)));
    page.blank();
    page.finish()
}

pub fn apply_header(ink: &Ink, dry_run: bool, host: &str, rules: usize) -> String {
    let mut page = Page::new(ink);
    page.header("apply", !dry_run, &format!("{host} · {rules} rules"));
    page.finish()
}

pub fn apply_done(ink: &Ink, report: &ApplyReport, ledger: &Path) -> String {
    let mut page = Page::new(ink);
    let text = if report.dry_run {
        format!(
            "Dry-run verified {} rules, {} actions. Nothing was changed.",
            report.rules_processed, report.actions_recorded
        )
    } else {
        format!(
            "Applied {} rules, {} actions. Ledger at {}. Undo with: stratum revert",
            report.rules_processed,
            report.actions_recorded,
            ledger.display()
        )
    };
    page.sign_off(&text);
    page.finish()
}

pub fn revert(ink: &Ink, report: &RevertReport, ledger: &Path) -> String {
    let mut page = Page::new(ink);
    page.header("revert", !report.dry_run, &format!("{}", ledger.display()));
    if report.entries_reverted == 0 {
        page.line("The ledger has nothing to roll back.");
    }
    let text = if report.dry_run {
        format!(
            "Dry-run walked {} ledger entries in reverse. Nothing was changed.",
            report.entries_reverted
        )
    } else {
        format!("Rolled back {} ledger entries.", report.entries_reverted)
    };
    page.sign_off(&text);
    page.finish()
}

pub fn probe_report(ink: &Ink, report: &ProbeReport, saved: Option<&Path>) -> String {
    let mut page = Page::new(ink);
    page.header(
        "probe",
        false,
        &format!("live ETW capture · {} s", report.duration_seconds),
    );
    kv(
        &mut page,
        &[
            ("Max DPC", format!("{} µs", num(report.max_dpc_us, 1))),
            ("Max ISR", format!("{} µs", num(report.max_isr_us, 1))),
            (
                "Modules",
                format!(
                    "{} DPC, {} ISR",
                    report.dpc_stats.len(),
                    report.isr_stats.len()
                ),
            ),
        ],
    );
    page.blank();
    driver_bars(&mut page, report);
    let tail = match saved {
        Some(p) => format!("Capture saved to {}. Nothing was changed.", p.display()),
        None => "Capture complete. Nothing was changed.".into(),
    };
    page.sign_off(&tail);
    page.finish()
}

pub fn hillclimb(ink: &Ink, verdict: &HillclimbVerdict) -> String {
    let mut page = Page::new(ink);
    page.header(
        "probe",
        false,
        &format!("A/B verdict · {}", verdict.candidate_rule_id),
    );
    let (word, color) = match verdict.decision {
        HillclimbDecision::KeepVerifiedWin => ("KEEP", ink.p.safe),
        HillclimbDecision::AutoRevertRegression => ("REVERT, REGRESSION", ink.p.danger),
        HillclimbDecision::AutoRevertNoise => ("REVERT, NOISE", ink.p.caution),
        HillclimbDecision::SiliconCeilingReached => ("SILICON CEILING", ink.p.ink_secondary),
    };
    let pct = |v: Option<f64>| v.map_or("not measured".to_string(), |d| format!("{d:+.1}%"));
    kv(
        &mut page,
        &[
            ("Verdict", ink.fg(color, word)),
            ("Max DPC", format!("{:+.1}%", verdict.dpc_max_delta_pct)),
            ("p99 frame time", pct(verdict.p99_frame_time_delta_pct)),
            ("p99.9 frame time", pct(verdict.p99_9_frame_time_delta_pct)),
            ("Display latency", pct(verdict.display_latency_delta_pct)),
        ],
    );
    page.blank();
    for line in wrap(&verdict.explanation, ink.width) {
        page.line(&ink.secondary(&line));
    }
    page.blank();
    page.finish()
}

pub fn bench_header(ink: &Ink, quick: bool) -> String {
    let mut page = Page::new(ink);
    page.header(
        "bench",
        false,
        &format!(
            "{}-{} · {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            if quick { "quick run" } else { "full run" }
        ),
    );
    page.finish()
}

pub fn bench(ink: &Ink, report: &BenchmarkReport, elapsed_s: f64, saved: Option<&Path>) -> String {
    let mut page = Page::new(ink);
    let t = &report.timer_jitter;
    let s = &report.scheduler_wakeup;
    let m = &report.memory_latency;
    page.blank();
    let rows = vec![
        vec![
            Cell::plain(format!("Sleep(1 ms) precision, n={}", t.samples)),
            Cell::plain(num(t.p50_us, 1)),
            Cell::plain(num(t.mean_us, 1)),
            Cell::plain(num(t.p99_us, 1)),
            Cell::plain(num(t.max_us, 1)),
            Cell::colored("µs", ink.p.ink_muted),
        ],
        vec![
            Cell::plain(format!(
                "Scheduler wakeup, n={}",
                group_thousands(s.samples as u64)
            )),
            Cell::plain(num(s.p50_us, 2)),
            Cell::plain(num(s.mean_us, 2)),
            Cell::plain(num(s.p99_us, 2)),
            Cell::plain(num(s.max_us, 2)),
            Cell::colored("µs", ink.p.ink_muted),
        ],
    ];
    table(
        &mut page,
        &[
            col("Metric"),
            col_right("p50"),
            col_right("Mean"),
            col_right("p99"),
            col_right("Max"),
            col(""),
        ],
        &rows,
        0,
    );
    page.blank();
    kv(
        &mut page,
        &[
            (
                "Kernel timer resolution",
                t.os_timer_resolution_us
                    .map_or("not exposed on this OS".into(), |v| {
                        format!("{} µs", num(v, 1))
                    }),
            ),
            (
                "Timer overshoot",
                format!(
                    "+{} µs above the 1,000 µs target",
                    num(t.mean_overshoot_us, 1)
                ),
            ),
            (
                "DRAM random access",
                format!(
                    "{} ns/hop over {} MiB, {} hops",
                    num(m.ns_per_hop, 2),
                    m.working_set_mb,
                    group_thousands(m.hops as u64)
                ),
            ),
        ],
    );
    page.blank();
    page.label("Sleep(1 ms) precision");
    bar_chart(
        &mut page,
        &[
            ("p50".into(), t.p50_us, format!("{} µs", num(t.p50_us, 1))),
            (
                "mean".into(),
                t.mean_us,
                format!("{} µs", num(t.mean_us, 1)),
            ),
            ("p99".into(), t.p99_us, format!("{} µs", num(t.p99_us, 1))),
            ("max".into(), t.max_us, format!("{} µs", num(t.max_us, 1))),
        ],
    );
    page.blank();
    page.label("Scheduler wakeup");
    bar_chart(
        &mut page,
        &[
            ("p50".into(), s.p50_us, format!("{} µs", num(s.p50_us, 2))),
            (
                "mean".into(),
                s.mean_us,
                format!("{} µs", num(s.mean_us, 2)),
            ),
            ("p99".into(), s.p99_us, format!("{} µs", num(s.p99_us, 2))),
            (
                "p99.9".into(),
                s.p99_9_us,
                format!("{} µs", num(s.p99_9_us, 2)),
            ),
        ],
    );
    let tail = match saved {
        Some(p) => format!(
            "Benchmark complete in {elapsed_s:.1} s, saved to {}. Nothing was changed.",
            p.display()
        ),
        None => format!("Benchmark complete in {elapsed_s:.1} s. Nothing was changed."),
    };
    page.sign_off(&tail);
    page.finish()
}

pub fn uefi_audit(ink: &Ink, fp: &HardwareFingerprint, items: &[UefiAuditItem]) -> String {
    let mut page = Page::new(ink);
    page.header(
        "uefi",
        false,
        &format!("{} · read-only audit", host_context(fp)),
    );
    if items.is_empty() {
        page.line("No UEFI misconfiguration flagged on this fingerprint.");
    } else {
        let rows: Vec<Vec<Cell>> = items
            .iter()
            .map(|i| {
                vec![
                    Cell::plain(i.area.clone()),
                    Cell::colored(i.observed.clone(), ink.p.warning),
                    Cell::colored(i.recommended.clone(), ink.p.safe),
                    Cell::colored(
                        if i.direct_scewin_supported {
                            "SCEWIN"
                        } else {
                            "manual"
                        },
                        ink.p.ink_secondary,
                    ),
                ]
            })
            .collect();
        table(
            &mut page,
            &[
                col("Area"),
                col("Observed"),
                col("Recommended"),
                col("Path"),
            ],
            &rows,
            2,
        );
    }
    page.sign_off(&format!(
        "{} items audited. Nothing was changed.",
        items.len()
    ));
    page.finish()
}

pub fn uefi_patch(ink: &Ink, fp: &HardwareFingerprint, patch: &ScewinPatchPlan) -> String {
    let mut page = Page::new(ink);
    page.header(
        "uefi",
        false,
        &format!("{} · SCEWIN patch plan", host_context(fp)),
    );
    kv(
        &mut page,
        &[("Backup SHA-256", patch.backup_sha256.clone())],
    );
    page.blank();
    let rows: Vec<Vec<Cell>> = patch
        .changes
        .iter()
        .map(|c| {
            vec![
                Cell::plain(c.setup_question.clone()),
                Cell::colored(c.from_option.clone(), ink.p.ink_secondary),
                Cell::colored(c.to_option.clone(), ink.p.danger),
            ]
        })
        .collect();
    table(
        &mut page,
        &[col("Setup question"), col("From"), col("To")],
        &rows,
        0,
    );
    page.blank();
    page.label("After writing");
    for step in &patch.post_write_cleanup_steps {
        for line in wrap(step, ink.width) {
            page.line(&ink.secondary(&line));
        }
    }
    page.sign_off(
        "Patch plan built. Nothing was written to NVRAM. Use --json for the patched nvram text.",
    );
    page.finish()
}

pub fn gpu(ink: &Ink, plan: &StrippedDriverPlan, shaders: &ShaderCachePaths) -> String {
    let mut page = Page::new(ink);
    page.header("gpu", false, &format!("{:?} driver plan", plan.vendor));
    kv(
        &mut page,
        &[
            ("Keep", plan.keep_components.join(", ")),
            ("Strip", plan.excluded_bloat_components.join(", ")),
            ("Tasks off", plan.disable_telemetry_tasks.join(", ")),
        ],
    );
    page.blank();
    page.label("Shader caches to clear");
    for path in &shaders.paths {
        page.line(path);
    }
    for line in wrap(&shaders.advisory, ink.width) {
        page.line(&ink.secondary(&line));
    }
    page.sign_off("Driver plan built. Nothing was changed.");
    page.finish()
}

pub fn iso(ink: &Ink, compiled: &CompiledIsoPlan, unattend: Option<&Path>) -> String {
    let mut page = Page::new(ink);
    page.header("iso", false, "official-ISO build plan");
    kv(
        &mut page,
        &[
            ("Recipe SHA-256", compiled.recipe_sha256.clone()),
            (
                "Servicing",
                if compiled.cbs_servicing_intact {
                    "Windows servicing stays intact".into()
                } else {
                    ink.fg(ink.p.danger, "Windows servicing will break")
                },
            ),
        ],
    );
    page.blank();
    page.label("DISM steps");
    for (i, step) in compiled.dism_steps.iter().enumerate() {
        for (j, line) in wrap(step, ink.width.saturating_sub(4)).iter().enumerate() {
            let lead = if j == 0 {
                format!("{:>2}", i + 1)
            } else {
                "  ".into()
            };
            page.line(&format!("{}  {line}", ink.muted(&lead)));
        }
    }
    for warning in &compiled.warnings {
        for line in wrap(warning, ink.width) {
            page.line(&ink.fg(ink.p.warning, &line));
        }
    }
    let tail = match unattend {
        Some(p) => format!(
            "Plan compiled, autounattend.xml written to {}. No image was built.",
            p.display()
        ),
        None => "Plan compiled. No image was built. Use --json for autounattend.xml.".into(),
    };
    page.sign_off(&tail);
    page.finish()
}

pub fn vhdx(ink: &Ink, seq: &VhdxCommandSequence) -> String {
    let mut page = Page::new(ink);
    page.header("vhdx", false, "native-boot A/B lab");
    page.label("Setup");
    for cmd in &seq.setup_commands {
        page.line(cmd);
    }
    page.blank();
    page.label("Instant rollback");
    for cmd in &seq.instant_rollback_commands {
        page.line(cmd);
    }
    page.blank();
    for line in wrap(&seq.anti_cheat_advisory, ink.width) {
        page.line(&ink.secondary(&line));
    }
    page.sign_off("Commands generated. Nothing was run.");
    page.finish()
}

fn id_span(ids: &[u32]) -> String {
    match (ids.first(), ids.last()) {
        (Some(a), Some(b)) if a != b => format!("{a}-{b}"),
        (Some(a), _) => a.to_string(),
        _ => "none".into(),
    }
}

pub fn session(ink: &Ink, fp: &HardwareFingerprint, plan: &SessionIsolationPlan) -> String {
    let mut page = Page::new(ink);
    page.header(
        "session",
        false,
        &format!("{} · CPU Sets isolation", host_context(fp)),
    );
    let lane = |ids: &[u32]| "■".repeat(ids.len().min(48));
    page.line(&format!(
        "{}  {}  {}",
        ink.muted("Game      "),
        ink.hot(&lane(&plan.game_cpu_set_ids)),
        id_span(&plan.game_cpu_set_ids)
    ));
    page.line(&format!(
        "{}  {}  {}",
        ink.muted("Background"),
        ink.secondary(&lane(&plan.background_cpu_set_ids)),
        id_span(&plan.background_cpu_set_ids)
    ));
    page.blank();
    for line in wrap(&plan.reason, ink.width) {
        page.line(&ink.secondary(&line));
    }
    page.blank();
    kv(
        &mut page,
        &[("Quarantined", plan.default_quarantine_processes.join(", "))],
    );
    page.sign_off(if plan.recommended_for_hardware {
        "Isolation is recommended for this CPU. Nothing was changed."
    } else {
        "Isolation is optional for this CPU. Nothing was changed."
    });
    page.finish()
}

pub fn theme_show(ink: &Ink, config: &ThemeConfig, path: Option<&Path>) -> String {
    let mut page = Page::new(ink);
    let p = &ink.p;
    page.header(
        "theme",
        false,
        &format!(
            "{}{}",
            p.id.label(),
            if config.overrides.is_empty() {
                ""
            } else {
                " · with overrides"
            }
        ),
    );
    for (name, value) in p.tokens() {
        let line = format!(
            "{}  {}  {}",
            ink.swatch(value, 4),
            crate::style::pad(name, 13, false),
            ink.secondary(&value.to_hex())
        );
        page.line(&line);
    }
    page.blank();
    kv(
        &mut page,
        &[
            (
                "Film grain",
                format!("{:.0}% lightness", p.grain_alpha * 100.0),
            ),
            (
                "Scanlines",
                if p.scanline_triad_px == 0 {
                    "off".into()
                } else {
                    format!("{} px RGB triad", p.scanline_triad_px)
                },
            ),
            (
                "Skin file",
                path.map_or("no config directory".into(), |p| p.display().to_string()),
            ),
        ],
    );
    page.blank();
    let checks = p.contrast_checks();
    let failing: Vec<_> = checks.iter().filter(|c| !c.passes()).collect();
    if failing.is_empty() {
        page.line(&format!(
            "{} All {} audited ink pairs meet WCAG AA.",
            ink.fg(p.safe, "PASS"),
            checks.len()
        ));
    } else {
        for c in failing {
            page.line(&format!(
                "{} {} on {} is {:.2}:1, below {:.1}:1",
                ink.fg(p.danger, "FAIL"),
                c.ink,
                c.ground,
                c.ratio,
                c.floor
            ));
        }
    }
    page.line(&format!(
        "{}  {}",
        ink.muted("Switch"),
        ink.hot("stratum theme set <oxide-haze|moon-haze|shrine-gate>")
    ));
    page.blank();
    page.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_thousands_and_keep_decimals() {
        assert_eq!(num(1016.8, 1), "1,016.8");
        assert_eq!(num(0.15, 2), "0.15");
        assert_eq!(num(267.263, 2), "267.26");
        assert_eq!(num(11202.0, 0), "11,202");
    }

    #[test]
    fn wrapping_respects_width() {
        let lines = wrap("one two three four five six", 9);
        assert!(lines.iter().all(|l| width_of(l) <= 9));
        assert_eq!(lines.join(" "), "one two three four five six");
    }
}
