//! COHENPC reference data, shown when this machine has no live capture yet.
//! Transcribed from `docs/benchmarks.md`; see `data/README.md`.

use stratum_probe::BenchmarkReport;
use stratum_types::{HardwareFingerprint, ProbeReport};

pub fn fingerprint() -> Option<HardwareFingerprint> {
    serde_json::from_str(include_str!("../../../docs/cohenpc-fingerprint.json")).ok()
}

pub fn capture() -> Option<ProbeReport> {
    serde_json::from_str(include_str!("../data/cohenpc-capture-10s.json")).ok()
}

pub fn bench() -> Option<BenchmarkReport> {
    serde_json::from_str(include_str!("../data/cohenpc-bench.json")).ok()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn reference_files_parse_and_match_the_benchmark_report() {
        let fp = fingerprint().expect("fingerprint parses");
        assert_eq!(fp.hostname, "COHENPC");

        let cap = capture().expect("capture parses");
        let wdf = &cap.dpc_stats[0];
        assert_eq!(wdf.module_name, "Wdf01000.sys");
        assert_eq!(wdf.count / u64::from(cap.duration_seconds), 11_202);
        assert!((wdf.total_ms - 267.263).abs() < 1e-9);

        let bench = bench().expect("bench parses");
        assert_eq!(bench.timer_jitter.os_timer_resolution_us, Some(500.0));
        assert!((bench.scheduler_wakeup.p50_us - 0.15).abs() < 1e-9);
        assert!((bench.memory_latency.ns_per_hop - 31.67).abs() < 1e-9);
    }
}
