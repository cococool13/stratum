use stratum_types::*;

/// Emits a zero-bloat WPR `.wprp` profile capturing exact kernel Interrupt, DPC,
/// Dispatcher, CSwitch, ReadyThread, and CPUConfig events for Stratum's 60s probe.
pub fn generate_wpr_profile_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="utf-8"?>
<WindowsPerformanceRecorder Version="1.0">
  <Profiles>
    <SystemCollector Id="StratumSystemCollector" Name="NT Kernel Logger">
      <BufferSize Value="1024"/>
      <Buffers Value="64"/>
    </SystemCollector>
    <SystemProvider Id="StratumSystemProvider">
      <Keywords>
        <Keyword Value="CpuConfig"/>
        <Keyword Value="Loader"/>
        <Keyword Value="ProcessThread"/>
        <Keyword Value="Interrupt"/>
        <Keyword Value="DPC"/>
        <Keyword Value="CSwitch"/>
        <Keyword Value="ReadyThread"/>
      </Keywords>
    </SystemProvider>
    <Profile Id="StratumLatencyProbe.Verbose.File" Name="StratumLatencyProbe" Description="Stratum DPC, ISR, and Scheduler Latency Probe" LoggingMode="File" DetailLevel="Verbose">
      <Collectors>
        <SystemCollectorId Value="StratumSystemCollector">
          <SystemProviderId Value="StratumSystemProvider"/>
        </SystemCollectorId>
      </Collectors>
    </Profile>
  </Profiles>
</WindowsPerformanceRecorder>
"#
}

/// Parses CSV rows exported by `wpaexporter.exe` for DPC/ISR execution duration by module.
/// Expected columns: `Module,Count,MeanUs,P99Us,MaxUs,TotalMs`.
pub fn parse_wpa_driver_latency_csv(csv_text: &str) -> Vec<DriverLatencyStat> {
    let mut stats = Vec::new();
    for (idx, line) in csv_text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (idx == 0 && trimmed.to_ascii_lowercase().contains("module")) {
            continue;
        }
        let cols: Vec<&str> = trimmed.split(',').map(str::trim).collect();
        if cols.len() < 6 {
            continue;
        }
        let Ok(count) = cols[1].parse::<u64>() else {
            continue;
        };
        let Ok(mean_us) = cols[2].parse::<f64>() else {
            continue;
        };
        let Ok(p99_us) = cols[3].parse::<f64>() else {
            continue;
        };
        let Ok(max_us) = cols[4].parse::<f64>() else {
            continue;
        };
        let Ok(total_ms) = cols[5].parse::<f64>() else {
            continue;
        };
        stats.push(DriverLatencyStat {
            module_name: cols[0].trim_matches('"').to_string(),
            count,
            mean_us,
            p99_us,
            max_us,
            total_ms,
        });
    }
    stats.sort_by(|a, b| b.max_us.total_cmp(&a.max_us));
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_sorts_wpa_dpc_stats_descending_by_max_us() {
        let csv = "\
Module,Count,MeanUs,P99Us,MaxUs,TotalMs
ndis.sys,4200,18.2,110.5,842.0,76.4
nvlddmkm.sys,9100,24.1,165.0,1240.5,219.3
USBXHCI.SYS,32000,6.4,28.0,95.2,204.8
";
        let parsed = parse_wpa_driver_latency_csv(csv);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].module_name, "nvlddmkm.sys");
        assert!((parsed[0].max_us - 1240.5).abs() < 0.01);
        assert_eq!(parsed[1].module_name, "ndis.sys");
    }
}
