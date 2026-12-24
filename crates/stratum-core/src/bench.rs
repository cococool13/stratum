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
    let mut trips = Vec::new();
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
    const READS: usize = 5_000_000;
    let mut next: Vec<[u32; 16]> = vec![[0; 16]; LINES];
    // A full-period generator visits every line once in a scattered order.
    let mut at = 0_usize;
    for _ in 0..LINES {
        let to = (at.wrapping_mul(1_664_525) + 1_013_904_223) % LINES;
        next[at][0] = to as u32;
        at = to;
    }
    let begin = Instant::now();
    for _ in 0..READS {
        at = next[at][0] as usize;
    }
    let spent = begin.elapsed();
    std::hint::black_box(at);
    spent.as_nanos() as f64 / READS as f64
}

pub fn percentile(values: &mut [f64], at: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let i = (values.len().saturating_sub(1) as f64 * at).round() as usize;
    values.get(i).copied().unwrap_or(0.0)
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
}
