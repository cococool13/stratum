use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriverLatencyStat {
    pub module_name: String,
    pub count: u64,
    pub mean_us: f64,
    pub p99_us: f64,
    pub max_us: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentMonSummary {
    pub process_name: String,
    pub sample_count: u64,
    pub avg_fps: f64,
    pub p99_frame_time_ms: f64,
    pub p99_9_frame_time_ms: f64,
    pub avg_cpu_busy_ms: f64,
    pub avg_gpu_busy_ms: f64,
    pub avg_display_latency_ms: Option<f64>,
    pub independent_flip_ratio: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsbJitterSummary {
    pub measured_polling_hz: f64,
    pub p99_interval_jitter_us: f64,
    pub max_stall_us: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeReport {
    pub schema_version: u32,
    pub captured_at: DateTime<Utc>,
    pub duration_seconds: u32,
    pub dpc_stats: Vec<DriverLatencyStat>,
    pub isr_stats: Vec<DriverLatencyStat>,
    pub max_dpc_us: f64,
    pub max_isr_us: f64,
    pub context_switches_per_sec: f64,
    pub presentmon: Option<PresentMonSummary>,
    pub usb_jitter: Option<UsbJitterSummary>,
    pub etl_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HillclimbDecision {
    KeepVerifiedWin,
    AutoRevertRegression,
    AutoRevertNoise,
    SiliconCeilingReached,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HillclimbVerdict {
    pub candidate_rule_id: String,
    pub decision: HillclimbDecision,
    pub dpc_max_delta_pct: f64,
    pub p99_frame_time_delta_pct: Option<f64>,
    pub p99_9_frame_time_delta_pct: Option<f64>,
    pub display_latency_delta_pct: Option<f64>,
    pub explanation: String,
}
