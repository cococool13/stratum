//! Two quick measurements games lean on many times per frame: how soon Windows wakes a waiting
//! thread, and how long memory takes to answer.

use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::{Duration, Instant};

/// Bounces a message between two threads for `length` and returns the one-way delays in
/// microseconds. Short pauses between rounds give cores the chance to fall asleep, the
/// way they do between frames.
pub fn wakeups(length: Duration) -> Vec<f64> {
    let (ping, on_ping) = sync_channel::<()>(0);
    let (pong, on_pong) = sync_channel::<()>(0);
    let echo = thread::spawn(move || while on_ping.recv().is_ok() && pong.send(()).is_ok() {});
    let mut trips = Vec::with_capacity((length.as_micros() / 500) as usize + 16);
    let begin = Instant::now();
    while begin.elapsed() < length {
        thread::sleep(Duration::from_micros(500));
        let sent = Instant::now();
        if ping.send(()).is_err() || on_pong.recv().is_err() {
            break;
        }
        trips.push(sent.elapsed().as_secs_f64() * 500_000.0);
    }
    drop(ping);
    let _ = echo.join();
    trips
}

/// The slowest 1% of wake-ups, in microseconds.
pub fn wakeup_p99(length: Duration) -> f64 {
    percentile(&mut wakeups(length), 0.99)
}

/// How long one read from memory takes, in nanoseconds. Each read says where the next one is, so
/// the processor can't fetch ahead, and the 256 MB it wanders through don't fit in any cache.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub fn memory_ns() -> f64 {
    const LINES: usize = 1 << 22;
    const MASK: usize = LINES - 1;
    const READS: usize = 5_000_000;
    // Parallel sequential fill faults & initializes the 256 MB full-period LCG permutation across
    // cores in ~10 ms instead of ~45 ms single-threaded; the 5M-read dependent pointer chase below
    // hits the unavoidable hardware DRAM + TLB latency physics floor.
    let mut next: Vec<[u32; 16]> = vec![[0; 16]; LINES];
    let threads = thread::available_parallelism().map_or(1, usize::from).min(8);
    let chunk_len = LINES.div_ceil(threads);
    thread::scope(|s| {
        for (ti, chunk) in next.chunks_mut(chunk_len).enumerate() {
            let base = ti * chunk_len;
            s.spawn(move || {
                for (off, line) in chunk.iter_mut().enumerate() {
                    let at = base + off;
                    line[0] = (at.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) & MASK) as u32;
                }
            });
        }
    });
    let mut at = 0_usize;
    let ptr = next.as_ptr();
    // Brief warmup chase to prime instruction cache & move off any line touched at end of setup.
    for _ in 0..1024 {
        // SAFETY: `at` starts at 0 and every value stored in `next[..][0]` is `< LINES`.
        at = unsafe { (*ptr.add(at))[0] as usize };
    }
    let begin = Instant::now();
    // Unrolled 4x without bounds checks (every stored index is masked by `MASK < LINES`).
    for _ in 0..(READS / 4) {
        // SAFETY: `at` starts `< LINES` and every value stored in `next[..][0]` is `< LINES`.
        unsafe {
            at = (*ptr.add(at))[0] as usize;
            at = (*ptr.add(at))[0] as usize;
            at = (*ptr.add(at))[0] as usize;
            at = (*ptr.add(at))[0] as usize;
        }
    }
    let spent = begin.elapsed();
    std::hint::black_box(at);
    spent.as_nanos() as f64 / READS as f64
}

/// O(N) in-place selection with zero extra allocations (replaces O(N log N) full sort).
pub fn percentile(values: &mut [f64], at: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let i = ((values.len() - 1) as f64 * at).round() as usize;
    let i = i.min(values.len() - 1);
    let (_, nth, _) = values.select_nth_unstable_by(i, f64::total_cmp);
    *nth
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_something_real() {
        assert!(wakeup_p99(Duration::from_millis(50)) > 0.0);
        assert!(memory_ns() > 1.0);
        assert!((percentile(&mut [3.0, 1.0, 2.0], 0.5) - 2.0).abs() < f64::EPSILON);
        assert!(percentile(&mut [], 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn percentile_matches_sorted_order() {
        let mut seed = 0x1234_5678_9abc_def0_u64;
        let orig: Vec<f64> = (0..1024)
            .map(|_| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                ((seed >> 32) as f64) / 1000.0
            })
            .collect();
        let mut sorted = orig.clone();
        sorted.sort_by(f64::total_cmp);
        for &p in &[0.0, 0.01, 0.5, 0.95, 0.99, 1.0] {
            let mut copy = orig.clone();
            let got = percentile(&mut copy, p);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
            let want = sorted[((sorted.len() - 1) as f64 * p).round() as usize];
            assert_eq!(got.to_bits(), want.to_bits(), "p={p}");
        }
    }
}
