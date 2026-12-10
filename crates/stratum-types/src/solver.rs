use serde::{Deserialize, Serialize};

use crate::{AntiCheatKind, OptimizationPath, RiskTier};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRequest {
    pub path: OptimizationPath,
    pub max_tier: RiskTier,
    pub selected_rule_ids: Vec<String>,
    pub acknowledged_tier3_security: bool,
    pub acknowledged_tier4_typed_confirm: Option<String>,
    pub allow_cbs_breaking: bool,
    pub allow_anti_cheat_conflicts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum BlockReason {
    ExceedsMaxTier {
        rule_tier: RiskTier,
        allowed_max: RiskTier,
    },
    MissingTier3Acknowledgement,
    MissingTier4TypedConfirmation,
    PreconditionFailed(String),
    AntiCheatConflict {
        anti_cheats: Vec<AntiCheatKind>,
        reason: String,
    },
    CbsServicingInvariant,
    MutuallyExclusiveWith(String),
    MissingDependency(String),
    DebunkedPlaceboRejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedRule {
    pub rule_id: String,
    pub reasons: Vec<BlockReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticFinding {
    pub code: String,
    pub severity: FindingSeverity,
    pub title: String,
    pub detail: String,
    pub recommended_rule_ids: Vec<String>,
    pub manual_action: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedPlan {
    pub path: OptimizationPath,
    pub fingerprint_hostname: String,
    pub ordered_rule_ids: Vec<String>,
    pub blocked_rules: Vec<BlockedRule>,
    pub findings: Vec<DiagnosticFinding>,
    pub requires_reboot: bool,
    pub cbs_servicing_intact: bool,
    pub mandatory_backups_required: Vec<String>,
}
