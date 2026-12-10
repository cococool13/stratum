use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskTier {
    Tier1ProvenSafe,
    Tier2FeatureTradeoff,
    Tier3SecurityAntiCheatTradeoff,
    Tier4ExtremeRed,
}

impl RiskTier {
    pub const fn code(self) -> u8 {
        match self {
            Self::Tier1ProvenSafe => 1,
            Self::Tier2FeatureTradeoff => 2,
            Self::Tier3SecurityAntiCheatTradeoff => 3,
            Self::Tier4ExtremeRed => 4,
        }
    }

    pub const fn requires_explicit_ack(self) -> bool {
        matches!(
            self,
            Self::Tier3SecurityAntiCheatTradeoff | Self::Tier4ExtremeRed
        )
    }

    pub const fn requires_mandatory_backup(self) -> bool {
        matches!(self, Self::Tier4ExtremeRed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    BinaryAndTraceVerified,
    HardwareConditional,
    CustomizationOrDebloat,
    DebunkedPlacebo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRef {
    pub kind: EvidenceSourceKind,
    pub reference: String,
    pub sha256: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSourceKind {
    ReaBinaryInspection,
    MicrosoftDocumentation,
    EtwWpaTrace,
    PresentMonBenchmark,
    OpenSourceAudit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptimizationPath {
    NewPgos,
    OgClassic,
}
