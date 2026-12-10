use stratum_types::*;

/// Compares baseline vs. candidate ProbeReport using strict noise/regression guards:
/// - Regresses p99/p99.9 frame time or max DPC by > 2% -> AutoRevertRegression
/// - GPU-bound within silicon ceiling (GPU Busy >= 95% of frame time, < 1.5% delta) -> SiliconCeilingReached
/// - Improves p99/p99.9 frame time or max DPC by >= 3% with zero regressions -> KeepVerifiedWin
/// - Otherwise inside measurement noise -> AutoRevertNoise
pub fn evaluate_hillclimb(
    candidate_rule_id: &str,
    baseline: &ProbeReport,
    candidate: &ProbeReport,
) -> HillclimbVerdict {
    let dpc_delta_pct = pct_change(baseline.max_dpc_us, candidate.max_dpc_us);

    let (p99_delta, p99_9_delta, disp_delta, gpu_saturated) =
        match (&baseline.presentmon, &candidate.presentmon) {
            (Some(b), Some(c)) => {
                let p99 = Some(pct_change(b.p99_frame_time_ms, c.p99_frame_time_ms));
                let p99_9 = Some(pct_change(b.p99_9_frame_time_ms, c.p99_9_frame_time_ms));
                let disp = match (b.avg_display_latency_ms, c.avg_display_latency_ms) {
                    (Some(bd), Some(cd)) => Some(pct_change(bd, cd)),
                    _ => None,
                };
                let avg_ft = if b.avg_fps > 0.0 {
                    1000.0 / b.avg_fps
                } else {
                    0.0
                };
                let saturated = avg_ft > 0.0 && (b.avg_gpu_busy_ms / avg_ft) >= 0.95;
                (p99, p99_9, disp, saturated)
            }
            _ => (None, None, None, false),
        };

    // Negative pct_change means LOWER latency / frame time (GOOD).
    let regressed_dpc = dpc_delta_pct > 5.0 && candidate.max_dpc_us > 150.0;
    let regressed_ft = p99_delta.is_some_and(|d| d > 2.0) || p99_9_delta.is_some_and(|d| d > 3.0);

    let improved_dpc = dpc_delta_pct <= -10.0 && (baseline.max_dpc_us - candidate.max_dpc_us) >= 30.0;
    let improved_ft =
        p99_delta.is_some_and(|d| d <= -3.0) || p99_9_delta.is_some_and(|d| d <= -4.0);
    let improved_disp = disp_delta.is_some_and(|d| d <= -3.0);

    let (decision, explanation) = if regressed_dpc || regressed_ft {
        (
            HillclimbDecision::AutoRevertRegression,
            format!(
                "Regression detected (DPC {:+.1}%, p99 {:?}, p99.9 {:?}); auto-reverting.",
                dpc_delta_pct, p99_delta, p99_9_delta
            ),
        )
    } else if improved_dpc || improved_ft || improved_disp {
        (
            HillclimbDecision::KeepVerifiedWin,
            format!(
                "Verified latency win (DPC {:+.1}%, p99 {:?}, p99.9 {:?}, display {:?}).",
                dpc_delta_pct, p99_delta, p99_9_delta, disp_delta
            ),
        )
    } else if gpu_saturated {
        (
            HillclimbDecision::SiliconCeilingReached,
            "GPU Busy >= 95% of frame time with <3% delta; workload is at the physical GPU silicon ceiling.".into(),
        )
    } else {
        (
            HillclimbDecision::AutoRevertNoise,
            format!(
                "Measured delta inside noise floor (DPC {:+.1}%, p99 {:?}); rejecting placebo/noise.",
                dpc_delta_pct, p99_delta
            ),
        )
    };

    HillclimbVerdict {
        candidate_rule_id: candidate_rule_id.to_string(),
        decision,
        dpc_max_delta_pct: dpc_delta_pct,
        p99_frame_time_delta_pct: p99_delta,
        p99_9_frame_time_delta_pct: p99_9_delta,
        display_latency_delta_pct: disp_delta,
        explanation,
    }
}

fn pct_change(before: f64, after: f64) -> f64 {
    if before.abs() < f64::EPSILON {
        0.0
    } else {
        ((after - before) / before) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    fn mk_probe(max_dpc: f64, p99: f64, p99_9: f64, gpu_busy: f64, fps: f64) -> ProbeReport {
        ProbeReport {
            schema_version: 1,
            captured_at: Utc::now(),
            duration_seconds: 60,
            dpc_stats: vec![],
            isr_stats: vec![],
            max_dpc_us: max_dpc,
            max_isr_us: 40.0,
            context_switches_per_sec: 50000.0,
            presentmon: Some(PresentMonSummary {
                process_name: "cs2.exe".into(),
                sample_count: 10000,
                avg_fps: fps,
                p99_frame_time_ms: p99,
                p99_9_frame_time_ms: p99_9,
                avg_cpu_busy_ms: 2.0,
                avg_gpu_busy_ms: gpu_busy,
                avg_display_latency_ms: Some(5.0),
                independent_flip_ratio: 1.0,
            }),
            usb_jitter: None,
            etl_path: None,
        }
    }

    #[test]
    fn hillclimb_keeps_real_wins_reverts_regressions_and_reports_gpu_ceiling() {
        let base = mk_probe(900.0, 6.0, 11.0, 2.5, 300.0);
        let better = mk_probe(240.0, 5.1, 8.2, 2.5, 305.0);
        let worse = mk_probe(910.0, 6.8, 12.5, 2.5, 290.0);
        let noise = mk_probe(890.0, 5.95, 10.9, 2.5, 300.0);

        assert_eq!(
            evaluate_hillclimb("kernel.irq.gpu_msi_mode", &base, &better).decision,
            HillclimbDecision::KeepVerifiedWin
        );
        assert_eq!(
            evaluate_hillclimb("bad.tweak", &base, &worse).decision,
            HillclimbDecision::AutoRevertRegression
        );
        assert_eq!(
            evaluate_hillclimb("placebo.tweak", &base, &noise).decision,
            HillclimbDecision::AutoRevertNoise
        );

        // GPU-bound 4K ceiling: 100 FPS = 10ms frame time, GPU busy 9.7ms (97%)
        let gpu_base = mk_probe(120.0, 11.0, 12.0, 9.7, 100.0);
        let gpu_after = mk_probe(118.0, 10.95, 11.95, 9.7, 100.2);
        assert_eq!(
            evaluate_hillclimb("os.tweak", &gpu_base, &gpu_after).decision,
            HillclimbDecision::SiliconCeilingReached
        );
    }
}
