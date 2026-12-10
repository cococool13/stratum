use stratum_types::PresentMonSummary;

/// Parses PresentMon 2.x CSV output into exact FPS, p99/p99.9 frame times,
/// CPU/GPU Busy, display latency, and Independent Flip ratio.
pub fn parse_presentmon_csv(csv_text: &str) -> Option<PresentMonSummary> {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines.next()?;
    let headers: Vec<String> = header_line
        .split(',')
        .map(|h| h.trim().trim_matches('"').to_ascii_lowercase())
        .collect();

    let col = |names: &[&str]| -> Option<usize> {
        headers
            .iter()
            .position(|h| names.iter().any(|n| h == &n.to_ascii_lowercase()))
    };

    let idx_app = col(&["Application", "ProcessName"])?;
    let idx_ft = col(&["FrameTime", "MsBetweenPresents"])?;
    let idx_cpu_busy = col(&["CPUBusy", "MsCPUBusy"]);
    let idx_gpu_busy = col(&["GPUBusy", "MsGPUBusy"]);
    let idx_disp_lat = col(&["DisplayLatency", "MsUntilDisplayed"]);
    let idx_present_mode = col(&["PresentMode"]);

    let mut app_name = String::new();
    let mut frame_times = Vec::new();
    let mut cpu_busy_sum = 0.0;
    let mut cpu_busy_n = 0u64;
    let mut gpu_busy_sum = 0.0;
    let mut gpu_busy_n = 0u64;
    let mut disp_lat_sum = 0.0;
    let mut disp_lat_n = 0u64;
    let mut independent_flip_count = 0u64;
    let mut present_mode_count = 0u64;

    for line in lines {
        let cols: Vec<&str> = line.split(',').map(|c| c.trim().trim_matches('"')).collect();
        let Some(ft) = cols.get(idx_ft).and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        if ft <= 0.0 {
            continue;
        }
        if app_name.is_empty()
            && let Some(a) = cols.get(idx_app)
        {
            app_name = (*a).to_string();
        }
        frame_times.push(ft);

        if let Some(i) = idx_cpu_busy
            && let Some(v) = cols.get(i).and_then(|s| s.parse::<f64>().ok())
        {
            cpu_busy_sum += v;
            cpu_busy_n += 1;
        }
        if let Some(i) = idx_gpu_busy
            && let Some(v) = cols.get(i).and_then(|s| s.parse::<f64>().ok())
        {
            gpu_busy_sum += v;
            gpu_busy_n += 1;
        }
        if let Some(i) = idx_disp_lat
            && let Some(v) = cols.get(i).and_then(|s| s.parse::<f64>().ok())
        {
            disp_lat_sum += v;
            disp_lat_n += 1;
        }
        if let Some(i) = idx_present_mode
            && let Some(mode) = cols.get(i)
        {
            present_mode_count += 1;
            let lower = mode.to_ascii_lowercase();
            if lower.contains("independent flip") || lower.contains("hardware: legacy flip") {
                independent_flip_count += 1;
            }
        }
    }

    if frame_times.is_empty() {
        return None;
    }

    let n = frame_times.len() as u64;
    let avg_ft: f64 = frame_times.iter().sum::<f64>() / (n as f64);
    frame_times.sort_by(f64::total_cmp);

    let p99 = percentile_sorted(&frame_times, 0.99);
    let p99_9 = percentile_sorted(&frame_times, 0.999);

    Some(PresentMonSummary {
        process_name: app_name,
        sample_count: n,
        avg_fps: if avg_ft > 0.0 { 1000.0 / avg_ft } else { 0.0 },
        p99_frame_time_ms: p99,
        p99_9_frame_time_ms: p99_9,
        avg_cpu_busy_ms: if cpu_busy_n > 0 {
            cpu_busy_sum / (cpu_busy_n as f64)
        } else {
            0.0
        },
        avg_gpu_busy_ms: if gpu_busy_n > 0 {
            gpu_busy_sum / (gpu_busy_n as f64)
        } else {
            0.0
        },
        avg_display_latency_ms: (disp_lat_n > 0).then(|| disp_lat_sum / (disp_lat_n as f64)),
        independent_flip_ratio: if present_mode_count > 0 {
            (independent_flip_count as f64) / (present_mode_count as f64)
        } else {
            1.0
        },
    })
}

fn percentile_sorted(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_presentmon_v2_csv_metrics() {
        let csv = "\
Application,PresentMode,FrameTime,CPUBusy,GPUBusy,DisplayLatency
cs2.exe,Hardware: Independent Flip,2.50,1.40,2.10,4.20
cs2.exe,Hardware: Independent Flip,2.60,1.45,2.20,4.30
cs2.exe,Composed: Flip,8.40,3.20,2.30,12.10
";
        let summary = parse_presentmon_csv(csv).expect("parse presentmon csv");
        assert_eq!(summary.process_name, "cs2.exe");
        assert_eq!(summary.sample_count, 3);
        assert!(summary.p99_frame_time_ms >= 8.0);
        assert!((summary.independent_flip_ratio - (2.0 / 3.0)).abs() < 0.01);
        assert!(summary.avg_display_latency_ms.is_some());
    }
}
