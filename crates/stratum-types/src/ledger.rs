use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ActionSpec, RegistryValue, RiskTier, ServiceStartMode};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CapturedBeforeState {
    RegistryAbsent,
    RegistryPresent { value: RegistryValue },
    ServiceMode { mode: ServiceStartMode },
    PowerCfgAcDc { ac: u32, dc: Option<u32> },
    ScheduledTaskEnabled { enabled: bool },
    AppxInstalled { full_name: String },
    BcdValue { value: Option<String> },
    UefiNvramBackup { backup_path: String, sha256: String },
    OpaqueSnapshot { note: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionEntry {
    pub entry_id: String,
    pub rule_id: String,
    pub tier: RiskTier,
    pub applied_at: DateTime<Utc>,
    pub action: ActionSpec,
    pub before: CapturedBeforeState,
    pub applied_ok: bool,
    pub rolled_back_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerJournal {
    pub schema_version: u32,
    pub machine_hostname: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub entries: Vec<TransactionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftItem {
    pub rule_id: String,
    pub target: String,
    pub expected: String,
    pub observed: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriftReport {
    pub checked_at: DateTime<Utc>,
    pub total_tracked: usize,
    pub drifted: Vec<DriftItem>,
}
