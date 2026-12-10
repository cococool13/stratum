//! What the app shows: this machine when it can be read, else the COHENPC reference capture.
//! Nothing here writes to the host.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use stratum_probe::BenchmarkReport;
use stratum_types::{HardwareFingerprint, ProbeReport};

/// One live scheduler-wakeup reading from this machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub wake_p50_us: f64,
    pub wake_p99_us: f64,
}

pub struct Data {
    pub fp: HardwareFingerprint,
    /// True when `fp` was read from this machine instead of the reference file.
    pub fp_is_live: bool,
    /// The 10 s COHENPC DPC/ISR capture from `docs/benchmarks.md`.
    pub capture: ProbeReport,
    pub reference_bench: BenchmarkReport,
}

impl Data {
    /// Reference data is compiled in; a live fingerprint replaces it where the OS allows.
    pub fn load() -> Option<Self> {
        let reference_fp: HardwareFingerprint =
            serde_json::from_str(include_str!("../../../docs/cohenpc-fingerprint.json")).ok()?;
        let capture = serde_json::from_str(include_str!(
            "../../stratum-cli/data/cohenpc-capture-10s.json"
        ))
        .ok()?;
        let reference_bench =
            serde_json::from_str(include_str!("../../stratum-cli/data/cohenpc-bench.json")).ok()?;
        let live = stratum_probe::collect_live_fingerprint().ok();
        Some(Self {
            fp_is_live: live.is_some(),
            fp: live.unwrap_or(reference_fp),
            capture,
            reference_bench,
        })
    }

    /// Hostname the reference capture and benchmark were taken on.
    pub fn capture_host(&self) -> &'static str {
        "COHENPC"
    }

    /// The capture only describes the reference machine, so the solver sees it only there.
    pub fn probe_for_plan(&self) -> Option<&ProbeReport> {
        (!self.fp_is_live).then_some(&self.capture)
    }
}

/// Samples scheduler wakeup latency in the background, only while `active` is set.
pub struct Sampler {
    pub active: Arc<AtomicBool>,
    pub rx: Receiver<Sample>,
}

impl Sampler {
    pub fn spawn(ctx: eframe::egui::Context) -> Self {
        let active = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let flag = Arc::clone(&active);
        thread::spawn(move || {
            loop {
                if flag.load(Ordering::Relaxed) {
                    let wake = stratum_probe::run_scheduler_wakeup_bench(120);
                    let sample = Sample {
                        wake_p50_us: wake.p50_us,
                        wake_p99_us: wake.p99_us,
                    };
                    if tx.send(sample).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                thread::sleep(Duration::from_millis(600));
            }
        });
        Self { active, rx }
    }
}

/// Runs the quick benchmark once, off the UI thread.
pub fn spawn_benchmark(ctx: eframe::egui::Context) -> Receiver<BenchmarkReport> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(stratum_probe::run_full_benchmark(true));
        ctx.request_repaint();
    });
    rx
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn reference_data_carries_the_published_cohenpc_numbers() {
        let data = Data::load().expect("reference data parses");
        let wdf = &data.capture.dpc_stats[0];
        assert_eq!(wdf.module_name, "Wdf01000.sys");
        assert_eq!(wdf.count / u64::from(data.capture.duration_seconds), 11_202);
        assert!((wdf.total_ms - 267.263).abs() < 1e-9);
        assert_eq!(
            data.reference_bench.timer_jitter.os_timer_resolution_us,
            Some(500.0)
        );
        assert!((data.reference_bench.scheduler_wakeup.p50_us - 0.15).abs() < 1e-9);
        assert!((data.reference_bench.memory_latency.ns_per_hop - 31.67).abs() < 1e-9);
    }
}
