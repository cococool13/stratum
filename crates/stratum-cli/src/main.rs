use std::fs;
use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use stratum_types::*;

#[derive(Parser)]
#[command(
    name = "stratum",
    version,
    about = "Stratum — Profile-Guided Windows 11 OS Compiler & Closed-Loop Performance Engine"
)]
struct Cli {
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
        #[arg(long)]
        fingerprint: PathBuf,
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
    },
    /// Execute a resolved plan (or dry-run) with atomic double-entry ledger capture.
    Apply {
        #[arg(long)]
        plan: PathBuf,
        #[arg(long, default_value = "stratum-ledger.json")]
        ledger: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Roll back applied transactions in strict reverse ledger order.
    Revert {
        #[arg(long, default_value = "stratum-ledger.json")]
        ledger: PathBuf,
        #[arg(long)]
        dry_run: bool,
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
        #[arg(long)]
        fingerprint: PathBuf,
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
    /// Compile a deterministic Official-ISO build plan & autounattend.xml (Servicing-Safe or OG Deep-Strip).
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
    /// Compute opt-in <5MB Session Isolation CPU Sets plan (zero-resident by default).
    Session {
        #[arg(long)]
        fingerprint: PathBuf,
    },
    /// Emit zero-resident post-Windows-Update drift reconciliation Scheduled Task XML.
    DriftTask {
        #[arg(long, default_value = r"C:\Program Files\Stratum\stratum.exe")]
        exe_path: String,
        #[arg(long)]
        auto_reconcile: bool,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Fingerprint { out } => {
            let fp = stratum_probe::collect_live_fingerprint()?;
            let json = serde_json::to_string_pretty(&fp)?;
            if let Some(p) = out {
                fs::write(p, &json)?;
            }
            println!("{json}");
        }
        Commands::Catalog { max_tier } => {
            let tier = tier_from_u8(max_tier);
            let rules = stratum_catalog::rules_up_to_tier(tier);
            println!("{}", serde_json::to_string_pretty(&rules)?);
        }
        Commands::Myths => {
            println!("{}", serde_json::to_string_pretty(&stratum_catalog::all_myths())?);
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
        } => {
            let fp: HardwareFingerprint = serde_json::from_str(&fs::read_to_string(fingerprint)?)?;
            let probe_report: Option<ProbeReport> = match probe {
                Some(p) => Some(serde_json::from_str(&fs::read_to_string(p)?)?),
                None => None,
            };
            let req = PlanRequest {
                path: match path {
                    CliPath::New => OptimizationPath::NewPgos,
                    CliPath::Og => OptimizationPath::OgClassic,
                },
                max_tier: tier_from_u8(max_tier),
                selected_rule_ids: rules,
                acknowledged_tier3_security: ack_tier3,
                acknowledged_tier4_typed_confirm: confirm_tier4,
                allow_cbs_breaking,
                allow_anti_cheat_conflicts,
            };
            let plan = stratum_solver::solve_plan(
                &fp,
                probe_report.as_ref(),
                &req,
                &stratum_catalog::all_rules(),
            );
            println!("{}", serde_json::to_string_pretty(&plan)?);
        }
        Commands::Apply {
            plan,
            ledger,
            dry_run,
        } => {
            let resolved: ResolvedPlan = serde_json::from_str(&fs::read_to_string(plan)?)?;
            let report = stratum_executor::execute_plan(
                &resolved,
                &stratum_catalog::all_rules(),
                &ledger,
                dry_run,
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Revert { ledger, dry_run } => {
            let report = stratum_executor::revert_all(&ledger, dry_run)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Probe {
            emit_wprp,
            live,
            duration,
            work_dir,
            out,
            baseline,
            candidate,
            rule_id,
        } => {
            if live {
                let report = stratum_probe::run_live_etw_probe(duration, &work_dir)?;
                let json = serde_json::to_string_pretty(&report)?;
                if let Some(p) = out {
                    fs::write(p, &json)?;
                }
                println!("{json}");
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
                println!("{}", serde_json::to_string_pretty(&verdict)?);
            } else {
                println!("{}", stratum_probe::generate_wpr_profile_xml());
            }
        }
        Commands::Bench { quick, out } => {
            let report = stratum_probe::run_full_benchmark(quick);
            let json = serde_json::to_string_pretty(&report)?;
            if let Some(p) = out {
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
            let fp: HardwareFingerprint = serde_json::from_str(&fs::read_to_string(fingerprint)?)?;
            if let (Some(nvram_path), Some(q), Some(opt)) = (nvram_in, question, option) {
                stratum_uefi::verify_scewin_preflight(&fp, false)?;
                let raw = fs::read_to_string(nvram_path)?;
                let patch = stratum_uefi::build_scewin_patch_plan(&raw, &[(&q, &opt)])?;
                println!("{}", serde_json::to_string_pretty(&patch)?);
            } else {
                let items = stratum_uefi::audit_uefi_readonly(&fp);
                println!("{}", serde_json::to_string_pretty(&items)?);
            }
        }
        Commands::Gpu { vendor } => {
            let v = match vendor.to_ascii_lowercase().as_str() {
                "nvidia" => GpuVendor::Nvidia,
                "amd" => GpuVendor::Amd,
                "intel" => GpuVendor::Intel,
                _ => GpuVendor::Unknown,
            };
            let out = serde_json::json!({
                "driver_plan": stratum_gpu::build_stripped_driver_plan(v, false, true),
                "shader_caches": stratum_gpu::shader_cache_cleanup_paths(v),
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        Commands::Iso {
            edition,
            profile,
            account,
            allow_cbs_breaking,
            emit_unattend,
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
            if let Some(p) = emit_unattend {
                fs::write(&p, &compiled.autounattend_xml)?;
            }
            println!("{}", serde_json::to_string_pretty(&compiled)?);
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
            println!("{}", serde_json::to_string_pretty(&seq)?);
        }
        Commands::Session { fingerprint } => {
            let fp: HardwareFingerprint = serde_json::from_str(&fs::read_to_string(fingerprint)?)?;
            let plan = stratum_session::build_session_isolation_plan(&fp);
            println!("{}", serde_json::to_string_pretty(&plan)?);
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
    }
    Ok(())
}

fn tier_from_u8(v: u8) -> RiskTier {
    match v {
        1 => RiskTier::Tier1ProvenSafe,
        2 => RiskTier::Tier2FeatureTradeoff,
        3 => RiskTier::Tier3SecurityAntiCheatTradeoff,
        _ => RiskTier::Tier4ExtremeRed,
    }
}
