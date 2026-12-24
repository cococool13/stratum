//! How quickly Windows wakes a waiting thread. Games lean on this many times per frame.

use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::{Duration, Instant};

/// Bounces a message between two threads for `length` and returns the 99th percentile one-way
/// delay in microseconds. Short pauses between rounds give cores the chance to fall asleep, the
/// way they do between frames.
pub fn wakeup_p99(length: Duration) -> f64 {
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
    percentile(&mut trips, 0.99)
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
        assert!((percentile(&mut [3.0, 1.0, 2.0], 0.5) - 2.0).abs() < f64::EPSILON);
        assert!(percentile(&mut [], 0.5).abs() < f64::EPSILON);
    }
}
