//! The words both front ends use for tiers, categories, evidence and actions.

use std::collections::BTreeMap;

use stratum_types::{
    ActionSpec, BlockReason, CpuTopologyClass, EvidenceStatus, MythVerdict, RiskTier, RuleCategory,
    RuleSpec,
};

use crate::{Rgb, ThemePalette};

/// The risk word for a tier: a colour word, never a badge.
pub const fn tier_word(tier: RiskTier) -> &'static str {
    match tier {
        RiskTier::Tier1ProvenSafe => "SAFE",
        RiskTier::Tier2FeatureTradeoff => "TRADE-OFF",
        RiskTier::Tier3SecurityAntiCheatTradeoff => "SECURITY",
        RiskTier::Tier4ExtremeRed => "EXTREME",
    }
}

pub const fn tier_color(palette: &ThemePalette, tier: RiskTier) -> Rgb {
    palette.tier_color(tier.code())
}

pub const fn category_label(category: RuleCategory) -> &'static str {
    match category {
        RuleCategory::KernelScheduler => "Kernel",
        RuleCategory::PowerManagement => "Power",
        RuleCategory::GpuDisplay => "GPU",
        RuleCategory::UsbInput => "USB input",
        RuleCategory::Network => "Network",
        RuleCategory::Storage => "Storage",
        RuleCategory::DebloatAiTelemetry => "Debloat",
        RuleCategory::ServicesTasks => "Services",
        RuleCategory::ShellCustomization => "Shell",
        RuleCategory::SecurityTradeoff => "Security",
        RuleCategory::UefiBios => "UEFI",
        RuleCategory::IsoImage => "ISO",
    }
}

pub const ALL_CATEGORIES: [RuleCategory; 12] = [
    RuleCategory::KernelScheduler,
    RuleCategory::PowerManagement,
    RuleCategory::GpuDisplay,
    RuleCategory::UsbInput,
    RuleCategory::Network,
    RuleCategory::Storage,
    RuleCategory::DebloatAiTelemetry,
    RuleCategory::ServicesTasks,
    RuleCategory::ShellCustomization,
    RuleCategory::SecurityTradeoff,
    RuleCategory::UefiBios,
    RuleCategory::IsoImage,
];

pub const fn evidence_label(status: EvidenceStatus) -> &'static str {
    match status {
        EvidenceStatus::BinaryAndTraceVerified => "Trace-verified",
        EvidenceStatus::HardwareConditional => "Hardware-gated",
        EvidenceStatus::CustomizationOrDebloat => "Preference",
        EvidenceStatus::DebunkedPlacebo => "Debunked",
    }
}

pub const fn myth_verdict_label(verdict: MythVerdict) -> &'static str {
    match verdict {
        MythVerdict::ActivelyHarmful => "HARMFUL",
        MythVerdict::PurePlacebo => "PLACEBO",
        MythVerdict::MeasurementNoise => "NOISE",
        MythVerdict::ContextuallyDestructive => "DESTRUCTIVE",
    }
}

pub const fn topology_label(class: CpuTopologyClass) -> &'static str {
    match class {
        CpuTopologyClass::IntelHybridPE => "Intel hybrid P+E",
        CpuTopologyClass::DualCcdX3d => "dual-CCD X3D",
        CpuTopologyClass::SingleCcdX3d => "single-CCD X3D",
        CpuTopologyClass::UniformSmp => "uniform SMP",
    }
}

pub const fn action_kind(action: &ActionSpec) -> &'static str {
    match action {
        ActionSpec::RegistrySet { .. } => "registry",
        ActionSpec::ServiceStart { .. } => "service",
        ActionSpec::PowerCfgValue { .. } => "powercfg",
        ActionSpec::ScheduledTaskState { .. } => "task",
        ActionSpec::AppxRemove { .. } => "appx",
        ActionSpec::BcdEdit { .. } => "bcdedit",
        ActionSpec::DeviceMsiMode { .. } => "msi mode",
        ActionSpec::InterruptAffinity { .. } => "irq affinity",
        ActionSpec::GpuDriverStrip { .. } => "driver strip",
        ActionSpec::UefiScewinVariable { .. } => "uefi nvram",
        ActionSpec::WimOfflineStrip { .. } => "wim strip",
    }
}

/// What a rule does, in a few words: `registry x3, service`.
pub fn action_summary(rule: &RuleSpec) -> String {
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut order = Vec::new();
    for action in &rule.actions {
        let kind = action_kind(action);
        if !counts.contains_key(kind) {
            order.push(kind);
        }
        *counts.entry(kind).or_default() += 1;
    }
    order
        .into_iter()
        .map(|kind| match counts.get(kind) {
            Some(n) if *n > 1 => format!("{kind} x{n}"),
            _ => kind.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Why the solver refused a rule, as one short clause.
pub fn block_reason_text(reason: &BlockReason) -> String {
    match reason {
        BlockReason::ExceedsMaxTier {
            rule_tier,
            allowed_max,
        } => format!(
            "tier {} is above the allowed tier {}",
            rule_tier.code(),
            allowed_max.code()
        ),
        BlockReason::MissingTier3Acknowledgement => "needs the Tier 3 acknowledgement".into(),
        BlockReason::MissingTier4TypedConfirmation => "needs the typed CONFIRM-TIER4".into(),
        BlockReason::PreconditionFailed(msg) => msg.clone(),
        BlockReason::AntiCheatConflict { reason, .. } => format!("anti-cheat conflict: {reason}"),
        BlockReason::CbsServicingInvariant => "would break Windows servicing (CBS)".into(),
        BlockReason::MutuallyExclusiveWith(id) => format!("conflicts with {id}"),
        BlockReason::MissingDependency(id) => format!("missing dependency {id}"),
        BlockReason::DebunkedPlaceboRejected => "debunked placebo".into(),
    }
}

/// `112022` as `112,022`.
pub fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `13th Gen Intel(R) Core(TM) i9-13900K` as `i9-13900K`.
pub fn short_cpu(brand: &str) -> String {
    let cleaned = brand
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace(" CPU", "");
    let mut words: Vec<&str> = cleaned.split_whitespace().collect();
    if words.len() > 2 && words[1] == "Gen" {
        words.drain(..2);
    }
    if let Some(at) = words.iter().position(|w| *w == "@") {
        words.truncate(at);
    }
    if let Some(at) = words.iter().position(|w| w.ends_with("-Core")) {
        words.truncate(at);
    }
    let lead = match words.as_slice() {
        ["Intel", "Core", ..] => 2,
        ["AMD", ..] | ["Intel", ..] => 1,
        _ => 0,
    };
    let short = words[lead..].join(" ");
    if short.is_empty() {
        brand.trim().to_string()
    } else {
        short
    }
}

/// `NVIDIA GeForce RTX 4060 Ti` as `RTX 4060 Ti`.
pub fn short_gpu(name: &str) -> String {
    let cleaned = name.replace("(R)", "").replace("(TM)", "");
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let lead = match words.as_slice() {
        ["NVIDIA", "GeForce", ..] => 2,
        ["NVIDIA", ..] | ["AMD", ..] | ["Intel", ..] => 1,
        _ => 0,
    };
    words[lead..].join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(11_202), "11,202");
        assert_eq!(group_thousands(1_636_352), "1,636,352");
    }

    #[test]
    fn hardware_names_are_shortened() {
        assert_eq!(
            short_cpu("13th Gen Intel(R) Core(TM) i9-13900K"),
            "i9-13900K"
        );
        assert_eq!(
            short_cpu("AMD Ryzen 7 9800X3D 8-Core Processor"),
            "Ryzen 7 9800X3D"
        );
        assert_eq!(short_cpu("Unknown"), "Unknown");
        assert_eq!(short_gpu("NVIDIA GeForce RTX 4060 Ti"), "RTX 4060 Ti");
        assert_eq!(short_gpu("AMD Radeon RX 7900 XTX"), "Radeon RX 7900 XTX");
    }

    #[test]
    fn tier_words_are_the_four_risk_words() {
        assert_eq!(tier_word(RiskTier::Tier1ProvenSafe), "SAFE");
        assert_eq!(tier_word(RiskTier::Tier2FeatureTradeoff), "TRADE-OFF");
        assert_eq!(
            tier_word(RiskTier::Tier3SecurityAntiCheatTradeoff),
            "SECURITY"
        );
        assert_eq!(tier_word(RiskTier::Tier4ExtremeRed), "EXTREME");
    }
}
