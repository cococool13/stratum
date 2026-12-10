use serde::{Deserialize, Serialize};

use crate::{AntiCheatKind, CpuTopologyClass, EvidenceRef, EvidenceStatus, RiskTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleCategory {
    KernelScheduler,
    PowerManagement,
    GpuDisplay,
    UsbInput,
    Network,
    Storage,
    DebloatAiTelemetry,
    ServicesTasks,
    ShellCustomization,
    SecurityTradeoff,
    UefiBios,
    IsoImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistryHive {
    Hklm,
    Hkcu,
    HkuDefault,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum RegistryValue {
    Dword(u32),
    Qword(u64),
    String(String),
    ExpandString(String),
    Binary(Vec<u8>),
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStartMode {
    Boot,
    System,
    Automatic,
    Manual,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionSpec {
    RegistrySet {
        hive: RegistryHive,
        subkey: String,
        value_name: String,
        value: RegistryValue,
        requires_trusted_installer: bool,
    },
    ServiceStart {
        service_name: String,
        start_mode: ServiceStartMode,
    },
    PowerCfgValue {
        subgroup_guid: String,
        setting_guid: String,
        ac_value: u32,
        dc_value: Option<u32>,
    },
    ScheduledTaskState {
        task_path: String,
        enabled: bool,
    },
    AppxRemove {
        package_pattern: String,
        remove_provisioned: bool,
    },
    BcdEdit {
        identifier: String,
        element: String,
        value: Option<String>,
    },
    DeviceMsiMode {
        device_class: DeviceClassTarget,
        enable_msi: bool,
        message_limit: Option<u32>,
    },
    InterruptAffinity {
        device_class: DeviceClassTarget,
        policy: InterruptAffinityStrategy,
    },
    GpuDriverStrip {
        strip_telemetry: bool,
        strip_overlays: bool,
    },
    UefiScewinVariable {
        setup_question: String,
        desired_option: String,
        preboot_fallback_note: String,
    },
    WimOfflineStrip {
        component_group: String,
        breaks_cbs_servicing: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceClassTarget {
    PrimaryGpu,
    PrimaryNic,
    MouseUsbXhci,
    NvmeController,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterruptAffinityStrategy {
    AvoidCore0AndGameCores,
    DedicatedNonGameCore,
    SpreadAcrossNonGameCores,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Precondition {
    RequiresDesktop,
    MinBuild(u32),
    CpuTopologyIn(Vec<CpuTopologyClass>),
    CpuTopologyNotIn(Vec<CpuTopologyClass>),
    RequiresAmiBios,
    RequiresNotLaptop,
    RequiresNvidiaGpu,
    RequiresAmdGpu,
    RequiresDiagnosticTrigger(DiagnosticTriggerKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticTriggerKind {
    HighDpcLatency,
    GpuMissingMsi,
    UsbHighPollingSharedHub,
    MpoFlipStutterObserved,
    DualCcdCrossDieContention,
    NicEeeLatencySpike,
    VbsOverheadDetected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiCheatImpact {
    pub affected: Vec<AntiCheatKind>,
    pub severity: AntiCheatSeverity,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiCheatSeverity {
    Safe,
    BlocksLaunchIfInstalled,
    DriverConflictWhileRunning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSpec {
    pub id: String,
    pub title: String,
    pub category: RuleCategory,
    pub tier: RiskTier,
    pub evidence_status: EvidenceStatus,
    pub summary: String,
    pub rationale: String,
    pub tradeoff_warning: Option<String>,
    pub requires_reboot: bool,
    pub cbs_servicing_safe: bool,
    pub reversible: bool,
    pub rollback_description: String,
    pub preconditions: Vec<Precondition>,
    pub conflicts_with: Vec<String>,
    pub depends_on: Vec<String>,
    pub anti_cheat_impact: AntiCheatImpact,
    pub evidence: Vec<EvidenceRef>,
    pub actions: Vec<ActionSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MythEntry {
    pub id: String,
    pub popular_claim: String,
    pub common_commands_or_keys: Vec<String>,
    pub verdict: MythVerdict,
    pub kernel_truth: String,
    pub found_in_tools: Vec<String>,
    pub evidence: Vec<EvidenceRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MythVerdict {
    ActivelyHarmful,
    PurePlacebo,
    MeasurementNoise,
    ContextuallyDestructive,
}
