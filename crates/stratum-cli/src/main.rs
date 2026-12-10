mod braille;
mod reference;
mod render;
mod style;
mod watch;

use std::fs;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, Subcommand, ValueEnum};
use stratum_theme::{ThemeConfig, ThemeId};
use stratum_types::*;

use crate::style::Ink;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(
    name = "stratum",
    version,
    about = "Stratum: profile-guided Windows 11 OS compiler and closed-loop performance engine",
    after_help = "Output: guided and coloured on a terminal, JSON when piped. --json and --pretty force either."
)]
struct Cli {
    /// Print machine-readable JSON (already the default when stdout is not a terminal).
    #[arg(long, global = true, conflicts_with = "pretty")]
    json: bool,
    /// Print the guided output even when stdout is piped.
    #[arg(long, global = true)]
    pretty: bool,
    /// Skin for this run: oxide-haze, moon-haze or shrine-gate. Overrides the saved theme.
    #[arg(long, global = true, value_name = "NAME")]
    theme: Option<String>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliPath {
    New,
    Og,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliEdition {
    Pro,
    Home,
    Ltsc2024,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliIsoProfile {
    ServicingSafe,
    OgDeepStrip,
}

#[derive(Subcommand)]
enum Commands {
    /// Fingerprint hardware topology (CPU/X3D/P+E, GPU/MSI/ReBAR, USB xHCI, UEFI, Anti-Cheats).
    Fingerprint {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Inspect the complete 4-tier REA-verified rule catalog.
    Catalog {
        #[arg(long, default_value_t = 4)]
        max_tier: u8,
    },
    /// Display debunked folklore & placebo tweaks Stratum rejects.
    Myths,
    /// Solve a hardware- and anti-cheat-safe optimization plan (New PGOS or OG Classic).
    Plan {
        /// Optional fingerprint JSON; if omitted, fingerprints this machine live.
        #[arg(long)]
        fingerprint: Option<PathBuf>,
        #[arg(long)]
        probe: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = CliPath::New)]
        path: CliPath,
        #[arg(long, default_value_t = 1)]
        max_tier: u8,
        #[arg(long)]
        rules: Vec<String>,
        #[arg(long)]
        ack_tier3: bool,
        #[arg(long)]
        confirm_tier4: Option<String>,
        #[arg(long)]
        allow_cbs_breaking: bool,
        #[arg(long)]
        allow_anti_cheat_conflicts: bool,
        /// Also write the plan JSON here, ready for `apply --plan`.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Execute a resolved plan (or dry-run) with atomic double-entry ledger capture.
    Apply {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long, default_value = "stratum-ledger.json")]
        ledger: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Skip the confirmation a live run asks for on a terminal.
        #[arg(long)]
        yes: bool,
    },
    /// Roll back applied transactions in strict reverse ledger order.
    Revert {
        #[arg(long, default_value = "stratum-ledger.json")]
        ledger: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Skip the confirmation a live run asks for on a terminal.
        #[arg(long)]
        yes: bool,
    },
    /// Emit WPR `.wprp` trace profile, run a live Windows ETW capture, or evaluate a hillclimb A/B verdict.
    Probe {
        #[arg(long)]
        emit_wprp: Option<PathBuf>,
        #[arg(long)]
        live: bool,
        #[arg(long, default_value_t = 15)]
        duration: u32,
        #[arg(long, default_value = "stratum-probe-out")]
        work_dir: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        baseline: Option<PathBuf>,
        #[arg(long)]
        candidate: Option<PathBuf>,
        #[arg(long)]
        rule_id: Option<String>,
    },
    /// Run native bare-metal latency micro-benchmarks (QPC timer jitter, scheduler wakeup, DRAM latency).
    Bench {
        #[arg(long)]
        quick: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run 3-layer UEFI/BIOS audit or generate an AMI SCEWIN patch plan with backup hash.
    Uefi {
        /// Optional fingerprint JSON; if omitted, fingerprints this machine live.
        #[arg(long)]
        fingerprint: Option<PathBuf>,
        #[arg(long)]
        nvram_in: Option<PathBuf>,
        #[arg(long)]
        question: Option<String>,
        #[arg(long)]
        option: Option<String>,
    },
    /// Emit stripped GPU driver plan and shader cache cleanup paths.
    Gpu {
        #[arg(long, default_value = "nvidia")]
        vendor: String,
    },
    /// Compile a deterministic Official-ISO build plan, autounattend.xml, and runnable compiler script.
    Iso {
        #[arg(long, value_enum, default_value_t = CliEdition::Ltsc2024)]
        edition: CliEdition,
        #[arg(long, value_enum, default_value_t = CliIsoProfile::ServicingSafe)]
        profile: CliIsoProfile,
        #[arg(long, default_value = "Player")]
        account: String,
        #[arg(long)]
        allow_cbs_breaking: bool,
        #[arg(long)]
        emit_unattend: Option<PathBuf>,
        /// Also write an executable PowerShell ISO compiler script (Compile-StratumISO.ps1).
        #[arg(long)]
        emit_script: Option<PathBuf>,
    },
    /// Generate bare-metal Native Boot VHDX A/B lab commands (zero hypervisor, 2s rollback).
    Vhdx {
        #[arg(long, default_value = r"D:\StratumLab\Stock-Parent.vhdx")]
        parent: String,
        #[arg(long, default_value = r"D:\StratumLab\Stratum-Child.vhdx")]
        child: String,
        #[arg(long, default_value_t = 80)]
        size_gb: u32,
        #[arg(long, value_enum, default_value_t = CliEdition::Pro)]
        edition: CliEdition,
    },
    /// Compute or apply opt-in <5MB Session Isolation CPU Sets (zero-resident by default).
    Session {
        /// Optional fingerprint JSON; if omitted, fingerprints this machine live.
        #[arg(long)]
        fingerprint: Option<PathBuf>,
        /// Pin this running Windows PID to computed game CPU Sets (P-cores / V-Cache CCD0).
        #[arg(long)]
        pin_game_pid: Option<u32>,
        /// Quarantine this running Windows PID to background CPU Sets (E-cores / CCD1).
        #[arg(long)]
        quarantine_pid: Option<u32>,
        /// Clear any Stratum CPU Set pin on this running Windows PID.
        #[arg(long)]
        clear_pid: Option<u32>,
    },
    /// Emit zero-resident post-Windows-Update drift reconciliation Scheduled Task XML.
    DriftTask {
        #[arg(long, default_value = r"C:\Program Files\Stratum\stratum.exe")]
        exe_path: String,
        #[arg(long)]
        auto_reconcile: bool,
    },
    /// Full-screen live monitor: topology, DPC/ISR and latency, catalog, ledger. Read-only.
    Watch {
        /// Print one rendered frame and exit (for CI and smoke tests).
        #[arg(long)]
        render_once: bool,
        /// Frame width for --render-once.
        #[arg(long, default_value_t = 120)]
        width: u16,
        /// Frame height for --render-once.
        #[arg(long, default_value_t = 40)]
        height: u16,
        /// Fingerprint JSON to show instead of a live probe.
        #[arg(long)]
        fingerprint: Option<PathBuf>,
        /// Probe report JSON (from `probe --live --out`) for the DPC/ISR panel.
        #[arg(long)]
        probe: Option<PathBuf>,
        #[arg(long, default_value = "stratum-ledger.json")]
        ledger: PathBuf,
    },
    /// Show or set the skin shared by the CLI, the watch TUI and stratum-gui.
    Theme {
        #[command(subcommand)]
        action: Option<ThemeAction>,
    },
}

#[derive(Subcommand)]
enum ThemeAction {
    /// Print the active palette, effects and contrast audit.
    Show,
    /// Save a theme to stratum-theme.toml.
    Set {
        /// oxide-haze, moon-haze or shrine-gate
        name: String,
    },
}

/// How this run talks: guided on a terminal, JSON for pipes and scripts.
struct Out {
    pretty: bool,
    tty: bool,
    theme: Option<String>,
}

impl Out {
    fn ink(&self) -> AnyResult<Ink> {
        let width = if self.tty {
            ratatui::crossterm::terminal::size().map_or(100, |(w, _)| usize::from(w))
        } else {
            100
        };
        Ok(Ink {
            p: stratum_theme::resolve(self.theme.as_deref())?,
            color: std::env::var_os("NO_COLOR").is_none(),
            width: width.clamp(60, 132) - 2,
        })
    }

    /// Redraws one progress line in place on a terminal; prints only the final state otherwise.
    fn progress(&self, ink: &Ink, done: usize, total: usize, label: &str) {
        let content = format!(
            "{}  {done}/{total}  {}",
            style::progress(ink, done, total, 28),
            ink.secondary(label)
        );
        let line = ink.line(&content);
        let last = done >= total;
        if self.tty {
            print!("\r{}", line.trim_end_matches('\n'));
            if last {
                println!();
            }
            let _ = std::io::stdout().flush();
        } else if last {
            print!("{line}");
        }
    }

    /// Asks once before a live run on a terminal. Anything but `y` cancels.
    fn confirm(&self, ink: &Ink, question: &str) -> bool {
        print!(
            "{}",
            ink.line(&format!("{question} {}", ink.muted("[y/N]")))
                .trim_end_matches('\n')
        );
        print!(" ");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        let ok = std::io::stdin().read_line(&mut answer).is_ok()
            && matches!(answer.trim(), "y" | "Y" | "yes");
        if !ok {
            print!("{}", ink.line("Cancelled. Nothing was changed."));
        }
        ok
    }
}

fn main() -> AnyResult<()> {
    let cli = Cli::parse();
    let tty = std::io::stdout().is_terminal();
    let out = Out {
        pretty: !cli.json && (cli.pretty || tty),
        tty,
        theme: cli.theme,
    };
    match cli.command {
        Commands::Fingerprint { out: path } => {
            let fp = stratum_probe::collect_live_fingerprint()?;
            let json = serde_json::to_string_pretty(&fp)?;
            if let Some(p) = &path {
                fs::write(p, &json)?;
            }
            if out.pretty {
                print!("{}", render::fingerprint(&out.ink()?, &fp, path.as_deref()));
            } else {
                println!("{json}");
            }
        }
        Commands::Catalog { max_tier } => {
            let tier = tier_from_u8(max_tier);
            let rules = stratum_catalog::rules_up_to_tier(tier);
            if out.pretty {
                let total = stratum_catalog::all_rules().len();
                print!("{}", render::catalog(&out.ink()?, &rules, total, tier));
            } else {
                println!("{}", serde_json::to_string_pretty(&rules)?);
            }
        }
        Commands::Myths => {
            let myths = stratum_catalog::all_myths();
            if out.pretty {
                print!("{}", render::myths(&out.ink()?, &myths));
            } else {
                println!("{}", serde_json::to_string_pretty(&myths)?);
            }
        }
        Commands::Plan {
            fingerprint,
            probe,
            path,
            max_tier,
            rules,
            ack_tier3,
            confirm_tier4,
            allow_cbs_breaking,
            allow_anti_cheat_conflicts,
            out: plan_out,
        } => {
            let fp = load_or_live_fingerprint(fingerprint)?;
            let probe_report: Option<ProbeReport> = match probe {
                Some(p) => Some(serde_json::from_str(&fs::read_to_string(p)?)?),
                None => None,
            };
            let max_tier = tier_from_u8(max_tier);
            let req = PlanRequest {
                path: match path {
                    CliPath::New => OptimizationPath::NewPgos,
                    CliPath::Og => OptimizationPath::OgClassic,
                },
                max_tier,
                selected_rule_ids: rules,
                acknowledged_tier3_security: ack_tier3,
                acknowledged_tier4_typed_confirm: confirm_tier4,
                allow_cbs_breaking,
                allow_anti_cheat_conflicts,
            };
            let catalog = stratum_catalog::all_rules();
            let plan = stratum_solver::solve_plan(&fp, probe_report.as_ref(), &req, &catalog);
            let json = serde_json::to_string_pretty(&plan)?;
            if let Some(p) = &plan_out {
                fs::write(p, &json)?;
            }
            if out.pretty {
                let view = render::PlanView {
                    plan: &plan,
                    catalog: &catalog,
                    fp: &fp,
                    probe: probe_report.as_ref(),
                    max_tier,
                    saved: plan_out.as_deref(),
                };
                print!("{}", render::plan(&out.ink()?, &view));
            } else {
                println!("{json}");
            }
        }
        Commands::Apply {
            plan,
            ledger,
            dry_run,
            yes,
        } => {
            let resolved: ResolvedPlan = serde_json::from_str(&fs::read_to_string(plan)?)?;
            let catalog = stratum_catalog::all_rules();
            if out.pretty {
                let ink = out.ink()?;
                let total = resolved.ordered_rule_ids.len();
                print!(
                    "{}",
                    render::apply_header(&ink, dry_run, &resolved.fingerprint_hostname, total)
                );
                if !dry_run
                    && out.tty
                    && !yes
                    && !out.confirm(&ink, &format!("Apply {total} rules to this machine?"))
                {
                    return Ok(());
                }
                // One rule per call, so the bar tracks real work. The ledger is written per
                // action either way, so the result matches a single call.
                let mut report = stratum_executor::ApplyReport {
                    dry_run,
                    rules_processed: total,
                    actions_recorded: 0,
                    notes: Vec::new(),
                };
                out.progress(&ink, 0, total.max(1), "starting");
                for (i, rule_id) in resolved.ordered_rule_ids.iter().enumerate() {
                    let step = ResolvedPlan {
                        ordered_rule_ids: vec![rule_id.clone()],
                        ..resolved.clone()
                    };
                    let part = stratum_executor::execute_plan(&step, &catalog, &ledger, dry_run)?;
                    report.actions_recorded += part.actions_recorded;
                    report.notes.extend(part.notes);
                    out.progress(&ink, i + 1, total, rule_id);
                }
                if total == 0 {
                    out.progress(&ink, 1, 1, "no rules in this plan");
                }
                print!("{}", render::apply_done(&ink, &report, &ledger));
            } else {
                let report = stratum_executor::execute_plan(&resolved, &catalog, &ledger, dry_run)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
        }
        Commands::Revert {
            ledger,
            dry_run,
            yes,
        } => {
            if out.pretty {
                let ink = out.ink()?;
                if !dry_run
                    && out.tty
                    && !yes
                    && !out.confirm(&ink, "Roll back every active ledger entry on this machine?")
                {
                    return Ok(());
                }
                let report = stratum_executor::revert_all(&ledger, dry_run)?;
                print!("{}", render::revert(&ink, &report, &ledger));
            } else {
                let report = stratum_executor::revert_all(&ledger, dry_run)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
        }
        Commands::Probe {
            emit_wprp,
            live,
            duration,
            work_dir,
            out: path,
            baseline,
            candidate,
            rule_id,
        } => {
            if live {
                let report = stratum_probe::run_live_etw_probe(duration, &work_dir)?;
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(p) = &path {
                    fs::write(p, &json)?;
                }
                if out.pretty {
                    print!(
                        "{}",
                        render::probe_report(&out.ink()?, &report, path.as_deref())
                    );
                } else {
                    println!("{json}");
                }
            } else if let Some(p) = emit_wprp {
                fs::write(&p, stratum_probe::generate_wpr_profile_xml())?;
                println!("Wrote WPR profile to {}", p.display());
            } else if let (Some(b), Some(c)) = (baseline, candidate) {
                let base: ProbeReport = serde_json::from_str(&fs::read_to_string(b)?)?;
                let cand: ProbeReport = serde_json::from_str(&fs::read_to_string(c)?)?;
                let verdict = stratum_probe::evaluate_hillclimb(
                    rule_id.as_deref().unwrap_or("candidate.rule"),
                    &base,
                    &cand,
                );
                if out.pretty {
                    print!("{}", render::hillclimb(&out.ink()?, &verdict));
                } else {
                    println!("{}", serde_json::to_string_pretty(&verdict)?);
                }
            } else {
                println!("{}", stratum_probe::generate_wpr_profile_xml());
            }
        }
        Commands::Bench { quick, out: path } => {
            let report = if out.pretty {
                let ink = out.ink()?;
                print!("{}", render::bench_header(&ink, quick));
                let started = Instant::now();
                let report = run_benchmark_with_progress(&out, &ink, quick);
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(p) = &path {
                    fs::write(p, &json)?;
                }
                print!(
                    "{}",
                    render::bench(
                        &ink,
                        &report,
                        started.elapsed().as_secs_f64(),
                        path.as_deref()
                    )
                );
                return Ok(());
            } else {
                stratum_probe::run_full_benchmark(quick)
            };
            let json = serde_json::to_string_pretty(&report)?;
            if let Some(p) = path {
                fs::write(p, &json)?;
            }
            println!("{json}");
        }
        Commands::Uefi {
            fingerprint,
            nvram_in,
            question,
            option,
        } => {
            let fp = load_or_live_fingerprint(fingerprint)?;
            if let (Some(nvram_path), Some(q), Some(opt)) = (nvram_in, question, option) {
                stratum_uefi::verify_scewin_preflight(&fp, false)?;
                let raw = fs::read_to_string(nvram_path)?;
                let patch = stratum_uefi::build_scewin_patch_plan(&raw, &[(&q, &opt)])?;
                if out.pretty {
                    print!("{}", render::uefi_patch(&out.ink()?, &fp, &patch));
                } else {
                    println!("{}", serde_json::to_string_pretty(&patch)?);
                }
            } else {
                let items = stratum_uefi::audit_uefi_readonly(&fp);
                if out.pretty {
                    print!("{}", render::uefi_audit(&out.ink()?, &fp, &items));
                } else {
                    println!("{}", serde_json::to_string_pretty(&items)?);
                }
            }
        }
        Commands::Gpu { vendor } => {
            let v = match vendor.to_ascii_lowercase().as_str() {
                "nvidia" => GpuVendor::Nvidia,
                "amd" => GpuVendor::Amd,
                "intel" => GpuVendor::Intel,
                _ => GpuVendor::Unknown,
            };
            let driver_plan = stratum_gpu::build_stripped_driver_plan(v, false, true);
            let shader_caches = stratum_gpu::shader_cache_cleanup_paths(v);
            if out.pretty {
                print!("{}", render::gpu(&out.ink()?, &driver_plan, &shader_caches));
            } else {
                let json = serde_json::json!({
                    "driver_plan": driver_plan,
                    "shader_caches": shader_caches,
                });
                println!("{}", serde_json::to_string_pretty(&json)?);
            }
        }
        Commands::Iso {
            edition,
            profile,
            account,
            allow_cbs_breaking,
            emit_unattend,
            emit_script,
        } => {
            let recipe = IsoRecipe {
                schema_version: 1,
                name: "stratum-custom-win11".into(),
                edition: match edition {
                    CliEdition::Pro => WindowsEdition::Win11Pro,
                    CliEdition::Home => WindowsEdition::Win11Home,
                    CliEdition::Ltsc2024 => WindowsEdition::Win11IoTEnterpriseLtsc2024,
                },
                profile: match profile {
                    CliIsoProfile::ServicingSafe => IsoProfile::StandardServicingSafe,
                    CliIsoProfile::OgDeepStrip => IsoProfile::OgDeepStrip,
                },
                source_iso_sha256: None,
                bypass_tpm_ram_requirements: false,
                offline_local_account_name: account,
                remove_ai_copilot_recall: true,
                remove_consumer_appx: true,
                remove_edge_and_webview2: matches!(profile, CliIsoProfile::OgDeepStrip),
                disable_defender_offline: false,
                inject_driver_paths: vec![],
                post_oobe_rule_ids: vec![],
                enable_post_update_drift_task: true,
            };
            let compiled = stratum_iso::compile_iso_plan(&recipe, allow_cbs_breaking)?;
            if let Some(p) = &emit_unattend {
                fs::write(p, &compiled.autounattend_xml)?;
            }
            if let Some(p) = &emit_script {
                fs::write(p, &compiled.compiler_script_ps1)?;
            }
            if out.pretty {
                print!(
                    "{}",
                    render::iso(&out.ink()?, &compiled, emit_unattend.as_deref())
                );
            } else {
                println!("{}", serde_json::to_string_pretty(&compiled)?);
            }
        }
        Commands::Vhdx {
            parent,
            child,
            size_gb,
            edition,
        } => {
            let plan = VhdxLabPlan {
                parent_vhdx_path: parent,
                child_diff_vhdx_path: child,
                size_gb,
                boot_entry_label: "Stratum Bare-Metal A/B Lab".into(),
                anti_cheat_verified_gate: false,
            };
            let ed = match edition {
                CliEdition::Pro => WindowsEdition::Win11Pro,
                CliEdition::Home => WindowsEdition::Win11Home,
                CliEdition::Ltsc2024 => WindowsEdition::Win11IoTEnterpriseLtsc2024,
            };
            let seq = stratum_iso::build_vhdx_ab_lab(&plan, ed)?;
            if out.pretty {
                print!("{}", render::vhdx(&out.ink()?, &seq));
            } else {
                println!("{}", serde_json::to_string_pretty(&seq)?);
            }
        }
        Commands::Session {
            fingerprint,
            pin_game_pid,
            quarantine_pid,
            clear_pid,
        } => {
            let fp = load_or_live_fingerprint(fingerprint)?;
            let plan = stratum_session::build_session_isolation_plan(&fp);
            if let Some(pid) = pin_game_pid {
                apply_session_pid(pid, &plan.game_cpu_set_ids)?;
            }
            if let Some(pid) = quarantine_pid {
                apply_session_pid(pid, &plan.background_cpu_set_ids)?;
            }
            if let Some(pid) = clear_pid {
                apply_session_pid(pid, &[])?;
            }
            if out.pretty {
                print!("{}", render::session(&out.ink()?, &fp, &plan));
            } else {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            }
        }
        Commands::DriftTask {
            exe_path,
            auto_reconcile,
        } => {
            println!(
                "{}",
                stratum_ledger::generate_post_update_drift_task_xml(&exe_path, auto_reconcile)
            );
        }
        Commands::Watch {
            render_once,
            width,
            height,
            fingerprint,
            probe,
            ledger,
        } => {
            if !render_once && !out.tty {
                return Err("watch needs a terminal; add --render-once to print one frame".into());
            }
            let args = watch::WatchArgs {
                render_once,
                width,
                height,
                fingerprint,
                probe,
                ledger,
            };
            let palette = stratum_theme::resolve(out.theme.as_deref())?;
            let ansi = out.pretty && std::env::var_os("NO_COLOR").is_none();
            watch::run(&args, palette, ansi)?;
        }
        Commands::Theme { action } => match action.unwrap_or(ThemeAction::Show) {
            ThemeAction::Show => {
                let config = stratum_theme::load()?;
                let path = stratum_theme::config_path();
                if out.pretty {
                    print!(
                        "{}",
                        render::theme_show(&out.ink()?, &config, path.as_deref())
                    );
                } else {
                    let palette = stratum_theme::resolve(out.theme.as_deref())?;
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&theme_json(&palette, &config, path))?
                    );
                }
            }
            ThemeAction::Set { name } => {
                let id: ThemeId = name.parse()?;
                let path = stratum_theme::set_theme(id)?;
                if out.pretty {
                    let ink = Ink {
                        p: id.palette(),
                        ..out.ink()?
                    };
                    print!("{}", ink.line(""));
                    print!(
                        "{}",
                        ink.line(&format!(
                            "{}  {}  saved to {}",
                            ink.bold("STRATUM"),
                            ink.hot(id.label()),
                            ink.secondary(&path.display().to_string())
                        ))
                    );
                    print!(
                        "{}",
                        ink.line("The CLI, the watch TUI and stratum-gui now share this skin.")
                    );
                    print!("{}", ink.line(""));
                } else {
                    let json = serde_json::json!({ "theme": id.slug(), "path": path });
                    println!("{}", serde_json::to_string_pretty(&json)?);
                }
            }
        },
    }
    Ok(())
}

/// The three stages of `run_full_benchmark`, with a progress line between them.
/// Sample sizes mirror `stratum_probe::run_full_benchmark`.
fn run_benchmark_with_progress(
    out: &Out,
    ink: &Ink,
    quick: bool,
) -> stratum_probe::BenchmarkReport {
    let (timer_n, sched_n, mem_mb, mem_hops) = if quick {
        (40, 200, 16, 200_000)
    } else {
        (150, 2_000, 64, 2_000_000)
    };
    out.progress(ink, 0, 3, "timer precision");
    let timer_jitter = stratum_probe::run_timer_jitter_bench(timer_n);
    out.progress(ink, 1, 3, "scheduler wakeup");
    let scheduler_wakeup = stratum_probe::run_scheduler_wakeup_bench(sched_n);
    out.progress(ink, 2, 3, "DRAM pointer chase");
    let memory_latency = stratum_probe::run_memory_latency_bench(mem_mb, mem_hops);
    out.progress(ink, 3, 3, "done");
    stratum_probe::BenchmarkReport {
        schema_version: 1,
        captured_at: chrono::Utc::now(),
        os_arch: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        timer_jitter,
        scheduler_wakeup,
        memory_latency,
    }
}

fn theme_json(
    palette: &stratum_theme::ThemePalette,
    config: &ThemeConfig,
    path: Option<PathBuf>,
) -> serde_json::Value {
    let tokens: serde_json::Map<String, serde_json::Value> = palette
        .tokens()
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_hex().into()))
        .collect();
    let contrast: Vec<serde_json::Value> = palette
        .contrast_checks()
        .iter()
        .map(|c| {
            serde_json::json!({
                "ink": c.ink,
                "ground": c.ground,
                "ratio": (c.ratio * 100.0).round() / 100.0,
                "floor": c.floor,
                "pass": c.passes(),
            })
        })
        .collect();
    serde_json::json!({
        "theme": palette.id.slug(),
        "saved_theme": config.theme.slug(),
        "path": path,
        "overrides": config.overrides.iter().map(|(k, v)| (k.clone(), v.to_hex())).collect::<std::collections::BTreeMap<_, _>>(),
        "palette": tokens,
        "grain_alpha": palette.grain_alpha,
        "scanline_triad_px": palette.scanline_triad_px,
        "contrast": contrast,
    })
}

#[cfg(windows)]
fn apply_session_pid(pid: u32, cpu_set_ids: &[u32]) -> AnyResult<()> {
    stratum_session::apply_process_cpu_sets(pid, cpu_set_ids).map_err(Into::into)
}

#[cfg(not(windows))]
fn apply_session_pid(_pid: u32, _cpu_set_ids: &[u32]) -> AnyResult<()> {
    Err("Session CPU Set pinning requires Windows".into())
}

fn load_or_live_fingerprint(path: Option<PathBuf>) -> AnyResult<HardwareFingerprint> {
    match path {
        Some(p) => Ok(serde_json::from_str(&fs::read_to_string(p)?)?),
        None => Ok(stratum_probe::collect_live_fingerprint()?),
    }
}

fn tier_from_u8(v: u8) -> RiskTier {
    match v {
        1 => RiskTier::Tier1ProvenSafe,
        2 => RiskTier::Tier2FeatureTradeoff,
        3 => RiskTier::Tier3SecurityAntiCheatTradeoff,
        _ => RiskTier::Tier4ExtremeRed,
    }
}
