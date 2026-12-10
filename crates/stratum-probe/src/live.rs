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

/// Parses `xperf -a dpcisr -summary` (WPT 10.x real format) or CSV DPC/ISR tables
/// into structured DPC & ISR DriverLatencyStat vectors.
pub fn parse_xperf_dpcisr_summary(text: &str) -> (Vec<DriverLatencyStat>, Vec<DriverLatencyStat>) {
    use std::collections::HashMap;

    #[derive(Default)]
    struct Acc {
        count: u64,
        total_us: f64,
        max_us: f64,
    }

    let mut dpc_map: HashMap<String, Acc> = HashMap::new();
    let mut isr_map: HashMap<String, Acc> = HashMap::new();
    let mut section = "";
    let mut active_hist_module: Option<String> = None;

    for raw in text.lines() {
        let line = raw.trim();
        let lower = line.to_ascii_lowercase();

        if lower == "dpc info"
            || lower.contains("dpc summary")
            || lower.starts_with("dpc ")
            || lower.contains("dpc usage by module")
            || lower.contains("total dpc")
        {
            section = "dpc";
            active_hist_module = None;
            continue;
        }
        if lower == "isr info"
            || lower == "interrupt info"
            || lower.contains("isr summary")
            || lower.starts_with("isr ")
            || lower.starts_with("interrupt ")
            || lower.contains("isr usage by module")
            || lower.contains("total isr")
        {
            section = "isr";
            active_hist_module = None;
            continue;
        }
        if section.is_empty() || line.is_empty() || line.starts_with('-') || line.starts_with('=') {
            continue;
        }

        let target = if section == "dpc" {
            &mut dpc_map
        } else {
            &mut isr_map
        };

        // WPT 10.x real `xperf -a dpcisr -summary` histogram header:
        // `Total = 165705 for module Wdf01000.sys`
        if let Some(rest) = line.strip_prefix("Total =") {
            let rest = rest.trim();
            if let Some((cnt_str, mod_str)) = rest.split_once("for module") {
                if let Ok(cnt) = cnt_str.trim().replace(',', "").parse::<u64>() {
                    let module = mod_str.trim().trim_matches('"').to_string();
                    if !module.is_empty() {
                        target.entry(module.clone()).or_default().count = cnt;
                        active_hist_module = Some(module);
                    }
                }
            } else {
                active_hist_module = None;
            }
            continue;
        }

        // Track bucket upper bound under an active `Total = N for module M` histogram block.
        // Handles `0 .. 1: 120`, `[32, 64): 5`, or `32, 64, 5` forms.
        if let Some(mod_name) = &active_hist_module {
            let nums: Vec<f64> = line
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f64>().ok())
                .collect();
            if nums.len() >= 3 && nums[2] > 0.0 {
                let entry = target.entry(mod_name.clone()).or_default();
                if nums[1] > entry.max_us {
                    entry.max_us = nums[1];
                }
                continue;
            }
        }

        // Format A: Real WPT 10.x `CPU Usage Summing By Module For the Whole Trace`:
        // `<cpu0_usec> <pct>%, <cpu1_usec> <pct>%, ..., <ModuleName>`
        if line.contains(',') {
            let cols: Vec<&str> = line.split(',').map(str::trim).collect();
            if cols.len() >= 2
                && let Some(last) = cols.last()
            {
                let last_clean = last.trim_matches('"');
                let looks_like_module = last_clean.to_ascii_lowercase().ends_with(".sys")
                    || last_clean.to_ascii_lowercase().ends_with(".exe")
                    || last_clean.to_ascii_lowercase().ends_with(".dll");
                if looks_like_module && cols.len() >= 3 {
                    let mut sum_us = 0.0_f64;
                    let mut parsed_cells = 0usize;
                    for cell in &cols[..cols.len() - 1] {
                        if let Some(first_tok) = cell.split_whitespace().next()
                            && let Ok(v) = first_tok.replace(',', "").parse::<f64>()
                        {
                            sum_us += v;
                            parsed_cells += 1;
                        }
                    }
                    if parsed_cells >= 2 {
                        target.entry(last_clean.to_string()).or_default().total_us = sum_us;
                        continue;
                    }
                }
            }

            // Format B: Standard 4-column CSV `Module,Count,TotalUs,MaxUs`
            if cols.len() >= 4 {
                let module = cols[0].trim_matches('"');
                if !module.is_empty()
                    && !module.eq_ignore_ascii_case("module")
                    && let (Ok(count), Ok(total_us)) = (cols[1].parse::<u64>(), cols[2].parse::<f64>())
                {
                    let max_us = cols[3].parse::<f64>().unwrap_or(0.0);
                    let entry = target.entry(module.to_string()).or_default();
                    entry.count = count;
                    entry.total_us = total_us;
                    entry.max_us = max_us;
                    continue;
                }
            }
        }

        // Format C: Whitespace-separated `Module Count TotalUs MaxUs`
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() >= 3
            && (tokens[0].to_ascii_lowercase().ends_with(".sys")
                || tokens[0].to_ascii_lowercase().ends_with(".exe")
                || tokens[0].to_ascii_lowercase().ends_with(".dll"))
            && let (Ok(count), Ok(val_time)) = (
                tokens[1].replace(',', "").parse::<u64>(),
                tokens[2].replace(',', "").parse::<f64>(),
            )
        {
            let total_us = if tokens[2].contains('.') {
                val_time * 1000.0
            } else {
                val_time
            };
            let max_us = tokens
                .get(3)
                .and_then(|s| s.replace(',', "").parse::<f64>().ok())
                .unwrap_or_else(|| if count > 0 { total_us / (count as f64) } else { 0.0 });
            let entry = target.entry(tokens[0].to_string()).or_default();
            entry.count = count;
            entry.total_us = total_us;
            entry.max_us = max_us;
        }
    }

    let finalize = |map: HashMap<String, Acc>| -> Vec<DriverLatencyStat> {
        let mut out: Vec<DriverLatencyStat> = map
            .into_iter()
            .filter(|(_, a)| a.count > 0 || a.total_us > 0.0)
            .map(|(module_name, a)| {
                let mean_us = if a.count > 0 {
                    a.total_us / (a.count as f64)
                } else {
                    0.0
                };
                let max_us = if a.max_us > 0.0 { a.max_us } else { mean_us };
                DriverLatencyStat {
                    module_name,
                    count: a.count,
                    mean_us,
                    p99_us: max_us,
                    max_us,
                    total_ms: a.total_us / 1000.0,
                }
            })
            .collect();
        out.sort_by(|a, b| b.total_ms.total_cmp(&a.total_ms).then_with(|| b.count.cmp(&a.count)));
        out
    };

    (finalize(dpc_map), finalize(isr_map))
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

        let wpt10_sample = "\
DPC Info
CPU Usage Summing By Module For the Whole Trace
  250000 2.50, 143922 1.44, Wdf01000.sys
    3645 0.04,      0 0.00, nvlddmkm.sys
Total = 113239
Total = 112964 for module Wdf01000.sys
  [32, 64): 12
Total = 275 for module nvlddmkm.sys
Interrupt Info
CPU Usage Summing By Module For the Whole Trace
    9500 0.09,   4585 0.05, Wdf01000.sys
    6737 0.07,      0 0.00, dxgkrnl.sys
Total = 56823
Total = 56562 for module Wdf01000.sys
Total = 261 for module dxgkrnl.sys
";
        let (d3, i3) = parse_xperf_dpcisr_summary(wpt10_sample);
        assert_eq!(d3.len(), 2);
        assert_eq!(d3[0].module_name, "Wdf01000.sys");
        assert_eq!(d3[0].count, 112_964);
        assert!((d3[0].total_ms - 393.922).abs() < 0.01);
        assert_eq!(d3[0].max_us, 64.0);
        assert_eq!(i3.len(), 2);
        assert_eq!(i3[0].module_name, "Wdf01000.sys");
        assert_eq!(i3[0].count, 56_562);
        assert!((i3[0].total_ms - 14.085).abs() < 0.01);
    }
}
