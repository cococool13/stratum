use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimerJitterStats {
    pub samples: usize,
    pub target_sleep_us: f64,
    pub os_timer_resolution_us: Option<f64>,
    pub mean_us: f64,
    pub p50_us: f64,
    pub p99_us: f64,
    pub max_us: f64,
    pub mean_overshoot_us: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchedulerWakeupStats {
    pub samples: usize,
    pub mean_us: f64,
    pub p50_us: f64,
    pub p99_us: f64,
    pub p99_9_us: f64,
    pub max_us: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryLatencyStats {
    pub working_set_mb: usize,
    pub hops: usize,
    pub ns_per_hop: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkReport {
    pub schema_version: u32,
    pub captured_at: DateTime<Utc>,
    pub os_arch: String,
    pub timer_jitter: TimerJitterStats,
    pub scheduler_wakeup: SchedulerWakeupStats,
    pub memory_latency: MemoryLatencyStats,
}

/// Measures actual OS sleep(1ms) precision and overshoot in microseconds.
pub fn run_timer_jitter_bench(samples: usize) -> TimerJitterStats {
    let n = samples.max(10);
    let mut durations_us = Vec::with_capacity(n);
    let target = Duration::from_millis(1);

    for _ in 0..n {
        let start = Instant::now();
        thread::sleep(target);
        durations_us.push(start.elapsed().as_secs_f64() * 1_000_000.0);
    }

    durations_us.sort_by(f64::total_cmp);
    let mean = durations_us.iter().sum::<f64>() / (n as f64);
    let p50 = pct(&durations_us, 0.50);
    let p99 = pct(&durations_us, 0.99);
    let max = durations_us.last().copied().unwrap_or(0.0);

    TimerJitterStats {
        samples: n,
        target_sleep_us: 1000.0,
        os_timer_resolution_us: query_windows_timer_resolution_us(),
        mean_us: mean,
        p50_us: p50,
        p99_us: p99,
        max_us: max,
        mean_overshoot_us: (mean - 1000.0).max(0.0),
    }
}

/// Measures cross-thread scheduler wakeup round-trip latency (microseconds).
pub fn run_scheduler_wakeup_bench(samples: usize) -> SchedulerWakeupStats {
    let n = samples.max(50);
    let pair = Arc::new((Mutex::new((false, false)), Condvar::new()));
    let worker_pair = Arc::clone(&pair);

    let handle = thread::spawn(move || {
        let (lock, cvar) = &*worker_pair;
        for _ in 0..n {
            let Ok(mut state) = lock.lock() else {
                return;
            };
            while !state.0 {
                let Ok(guard) = cvar.wait(state) else {
                    return;
                };
                state = guard;
            }
            state.0 = false;
            state.1 = true;
            cvar.notify_one();
        }
    });

    let mut rtt_us = Vec::with_capacity(n);
    let (lock, cvar) = &*pair;
    for _ in 0..n {
        let start = Instant::now();
        if let Ok(mut state) = lock.lock() {
            state.0 = true;
            cvar.notify_one();
            loop {
                if state.1 {
                    state.1 = false;
                    break;
                }
                match cvar.wait(state) {
                    Ok(g) => state = g,
                    Err(_) => break,
                }
            }
        }
        rtt_us.push((start.elapsed().as_secs_f64() * 1_000_000.0) / 2.0);
    }
    let _ = handle.join();

    rtt_us.sort_by(f64::total_cmp);
    let mean = rtt_us.iter().sum::<f64>() / (rtt_us.len().max(1) as f64);

    SchedulerWakeupStats {
        samples: rtt_us.len(),
        mean_us: mean,
        p50_us: pct(&rtt_us, 0.50),
        p99_us: pct(&rtt_us, 0.99),
        p99_9_us: pct(&rtt_us, 0.999),
        max_us: rtt_us.last().copied().unwrap_or(0.0),
    }
}

/// Measures random pointer-chasing memory latency across a buffer exceeding L3 cache.
/// Exposes JEDEC vs XMP/EXPO DRAM latency and VBS/EPT hypervisor TLB tax.
pub fn run_memory_latency_bench(working_set_mb: usize, hops: usize) -> MemoryLatencyStats {
    let mb = working_set_mb.clamp(4, 128);
    let elem_count = (mb * 1024 * 1024) / std::mem::size_of::<usize>();
    // Strided coprime permutation over cache-line-aligned slots (64 B = 8 usizes).
    let stride_elems = 8usize;
    let slots = (elem_count / stride_elems).max(1024);
    let mut ring = vec![0usize; slots * stride_elems];

    // Linear congruential permutation with prime step for deterministic random-access chain.
    let step = 7919usize;
    let mut cur = 0usize;
    let mut visited = vec![false; slots];
    for _ in 0..slots {
        visited[cur] = true;
        let mut next = (cur + step) % slots;
        while visited[next] && next != cur {
            next = (next + 1) % slots;
        }
        ring[cur * stride_elems] = next * stride_elems;
        cur = next;
    }

    let mut idx = 0usize;
    let start = Instant::now();
    for _ in 0..hops {
        idx = ring[idx];
    }
    let elapsed_ns = start.elapsed().as_secs_f64() * 1_000_000_000.0;
    std::hint::black_box(idx);

    MemoryLatencyStats {
        working_set_mb: mb,
        hops,
        ns_per_hop: elapsed_ns / (hops.max(1) as f64),
    }
}

pub fn run_full_benchmark(quick: bool) -> BenchmarkReport {
    let (timer_n, sched_n, mem_mb, mem_hops) = if quick {
        (40, 200, 16, 200_000)
    } else {
        (150, 2_000, 64, 2_000_000)
    };
    BenchmarkReport {
        schema_version: 1,
        captured_at: Utc::now(),
        os_arch: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
        timer_jitter: run_timer_jitter_bench(timer_n),
        scheduler_wakeup: run_scheduler_wakeup_bench(sched_n),
        memory_latency: run_memory_latency_bench(mem_mb, mem_hops),
    }
}

fn pct(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(not(windows))]
fn query_windows_timer_resolution_us() -> Option<f64> {
    None
}

#[cfg(windows)]
fn query_windows_timer_resolution_us() -> Option<f64> {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryTimerResolution(
            minimum_resolution: *mut u32,
            maximum_resolution: *mut u32,
            current_resolution: *mut u32,
        ) -> i32;
    }
    let mut min_res = 0u32;
    let mut max_res = 0u32;
    let mut cur_res = 0u32;
    let status = unsafe { NtQueryTimerResolution(&mut min_res, &mut max_res, &mut cur_res) };
    if status == 0 {
        // Units are 100-nanosecond intervals (0.1 us).
        Some(f64::from(cur_res) / 10.0)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_quick_benchmark_produces_valid_positive_metrics() {
        let report = run_full_benchmark(true);
        assert!(report.timer_jitter.mean_us > 0.0);
        assert!(report.scheduler_wakeup.p99_us >= report.scheduler_wakeup.p50_us);
        assert!(report.memory_latency.ns_per_hop > 0.0);
    }
}
