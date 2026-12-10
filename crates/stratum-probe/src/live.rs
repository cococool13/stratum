use std::path::Path;

#[cfg(windows)]
use chrono::Utc;
use stratum_types::*;
use thiserror::Error;

#[cfg(windows)]
use crate::etw::generate_wpr_profile_xml;

#[derive(Debug, Error)]
pub enum LiveProbeError {
    #[error("live ETW probe requires Windows (current host: {0})")]
    UnsupportedOs(&'static str),
    #[error("ETW command failed: {0}")]
    CommandFailed(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Parses `xperf -a dpcisr -summary` or CSV DPC/ISR tables into structured DriverLatencyStat vectors.
pub fn parse_xperf_dpcisr_summary(text: &str) -> (Vec<DriverLatencyStat>, Vec<DriverLatencyStat>) {
    let mut dpcs = Vec::new();
    let mut isrs = Vec::new();
    let mut section = "";

    for raw in text.lines() {
        let line = raw.trim();
        let lower = line.to_ascii_lowercase();
        if lower.contains("dpc summary")
            || lower.starts_with("dpc ")
            || lower.contains("dpc usage by module")
            || lower.contains("total dpc")
        {
            section = "dpc";
            continue;
        }
        if lower.contains("isr summary")
            || lower.starts_with("isr ")
            || lower.contains("isr usage by module")
            || lower.contains("total isr")
        {
            section = "isr";
            continue;
        }
        if section.is_empty() || line.is_empty() || line.starts_with('-') || line.starts_with('=') {
            continue;
        }

        // Format A: comma-separated `Module,Count,TotalUs,MaxUs`
        if line.contains(',') {
            let cols: Vec<&str> = line.split(',').map(str::trim).collect();
            if cols.len() >= 4 {
                let module = cols[0].trim_matches('"');
                if !module.is_empty()
                    && !module.eq_ignore_ascii_case("module")
                    && let (Ok(count), Ok(total_us)) = (cols[1].parse::<u64>(), cols[2].parse::<f64>())
                {
                    let max_us = cols[3].parse::<f64>().unwrap_or(0.0);
                    let stat = DriverLatencyStat {
                        module_name: module.to_string(),
                        count,
                        mean_us: if count > 0 { total_us / (count as f64) } else { 0.0 },
                        p99_us: max_us,
                        max_us,
                        total_ms: total_us / 1000.0,
                    };
                    if section == "dpc" {
                        dpcs.push(stat);
                    } else {
                        isrs.push(stat);
                    }
                    continue;
                }
            }
        }

        // Format B: whitespace-separated xperf `-a dpcisr -summary` rows
        // e.g., `Wdf01000.sys    165705    393922    ...` or `Wdf01000.sys  165705  393.922`
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() >= 3
            && (tokens[0].ends_with(".sys")
                || tokens[0].ends_with(".SYS")
                || tokens[0].ends_with(".exe")
                || tokens[0].ends_with(".dll"))
            && let (Ok(count), Ok(val_time)) = (
                tokens[1].replace(',', "").parse::<u64>(),
                tokens[2].replace(',', "").parse::<f64>(),
            )
        {
            // xperf `-summary` reports total time in microseconds (integer) or milliseconds (decimal).
            let total_us = if tokens[2].contains('.') {
                val_time * 1000.0
            } else {
                val_time
            };
            let max_us = tokens
                .get(3)
                .and_then(|s| s.replace(',', "").parse::<f64>().ok())
                .unwrap_or_else(|| if count > 0 { total_us / (count as f64) } else { 0.0 });
            let stat = DriverLatencyStat {
                module_name: tokens[0].to_string(),
                count,
                mean_us: if count > 0 { total_us / (count as f64) } else { 0.0 },
                p99_us: max_us,
                max_us,
                total_ms: total_us / 1000.0,
            };
            if section == "dpc" {
                dpcs.push(stat);
            } else {
                isrs.push(stat);
            }
        }
    }

    dpcs.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    isrs.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms));
    (dpcs, isrs)
}

#[cfg(not(windows))]
pub fn run_live_etw_probe(
    _duration_seconds: u32,
    _work_dir: &Path,
) -> Result<ProbeReport, LiveProbeError> {
    Err(LiveProbeError::UnsupportedOs(std::env::consts::OS))
}

#[cfg(windows)]
pub fn run_live_etw_probe(
    duration_seconds: u32,
    work_dir: &Path,
) -> Result<ProbeReport, LiveProbeError> {
    use std::fs;
    use std::process::Command;
    use std::thread;
    use std::time::Duration;

    fs::create_dir_all(work_dir)?;
    let wprp_path = work_dir.join("stratum-live.wprp");
    let etl_path = work_dir.join("stratum-live.etl");
    let xperf_txt = work_dir.join("stratum-dpcisr.txt");
    fs::write(&wprp_path, generate_wpr_profile_xml())?;

    let wprp_arg = format!("{}!StratumLatencyProbe", wprp_path.display());
    let start_out = Command::new("wpr.exe")
        .args(["-start", &wprp_arg, "-filemode"])
        .output()?;
    if !start_out.status.success() {
        return Err(LiveProbeError::CommandFailed(
            String::from_utf8_lossy(&start_out.stderr).into_owned(),
        ));
    }

    thread::sleep(Duration::from_secs(u64::from(duration_seconds.max(3))));

    let stop_out = Command::new("wpr.exe")
        .args(["-stop", &etl_path.to_string_lossy()])
        .output()?;
    if !stop_out.status.success() {
        return Err(LiveProbeError::CommandFailed(
            String::from_utf8_lossy(&stop_out.stderr).into_owned(),
        ));
    }

    // Attempt xperf DPC/ISR extraction if WPT is installed in standard ADK path or PATH.
    let xperf_candidates = [
        "xperf.exe",
        r"C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit\xperf.exe",
    ];
    let mut dpcs = Vec::new();
    let mut isrs = Vec::new();
    for bin in xperf_candidates {
        if let Ok(out) = Command::new(bin)
            .args([
                "-i",
                &etl_path.to_string_lossy(),
                "-o",
                &xperf_txt.to_string_lossy(),
                "-a",
                "dpcisr",
                "-summary",
            ])
            .output()
            && out.status.success()
            && let Ok(text) = fs::read_to_string(&xperf_txt)
        {
            let (d, i) = parse_xperf_dpcisr_summary(&text);
            dpcs = d;
            isrs = i;
            break;
        }
    }

    let max_dpc_us = dpcs.iter().map(|d| d.max_us).fold(0.0_f64, f64::max);
    let max_isr_us = isrs.iter().map(|i| i.max_us).fold(0.0_f64, f64::max);

    Ok(ProbeReport {
        schema_version: 1,
        captured_at: Utc::now(),
        duration_seconds,
        dpc_stats: dpcs,
        isr_stats: isrs,
        max_dpc_us,
        max_isr_us,
        context_switches_per_sec: 0.0,
        presentmon: None,
        usb_jitter: None,
        etl_path: Some(etl_path.to_string_lossy().into_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xperf_dpcisr_summary_tables() {
        let sample = "\
DPC Summary
Module,Count,TotalUs,MaxUs
Wdf01000.sys,160684,381195.5,46.3
nvlddmkm.sys,399,3822.9,57.4
ISR Summary
Module,Count,TotalUs,MaxUs
dxgkrnl.sys,246,6345.3,82.6
";
        let (d, i) = parse_xperf_dpcisr_summary(sample);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].module_name, "Wdf01000.sys");
        assert_eq!(i.len(), 1);
        assert_eq!(i[0].module_name, "dxgkrnl.sys");

        let ws_sample = "\
DPC Usage by Module
Wdf01000.sys    165705    393922    45
nvlddmkm.sys       408      3645    35
ISR Usage by Module
dxgkrnl.sys        261      6737    86
";
        let (d2, i2) = parse_xperf_dpcisr_summary(ws_sample);
        assert_eq!(d2.len(), 2);
        assert_eq!(d2[0].count, 165_705);
        assert_eq!(i2.len(), 1);
        assert_eq!(i2[0].module_name, "dxgkrnl.sys");
    }
}
