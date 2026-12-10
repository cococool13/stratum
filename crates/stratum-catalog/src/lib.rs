mod debloat;
mod extended;
mod gpu_display;
mod kernel;
mod myths;
mod network;
mod power;
mod security;
mod storage;
mod uefi;
mod usb_input;

use std::collections::{HashMap, HashSet};

use stratum_types::{MythEntry, RiskTier, RuleCategory, RuleSpec};

pub fn all_rules() -> Vec<RuleSpec> {
    let mut rules = Vec::new();
    rules.extend(kernel::rules());
    rules.extend(power::rules());
    rules.extend(gpu_display::rules());
    rules.extend(usb_input::rules());
    rules.extend(network::rules());
    rules.extend(storage::rules());
    rules.extend(debloat::rules());
    rules.extend(security::rules());
    rules.extend(uefi::rules());
    rules.extend(extended::rules());
    rules
}

pub fn all_myths() -> Vec<MythEntry> {
    myths::entries()
}

pub fn rule_by_id(id: &str) -> Option<RuleSpec> {
    all_rules().into_iter().find(|r| r.id == id)
}

pub fn rules_by_category(category: RuleCategory) -> Vec<RuleSpec> {
    all_rules()
        .into_iter()
        .filter(|r| r.category == category)
        .collect()
}

pub fn rules_up_to_tier(max_tier: RiskTier) -> Vec<RuleSpec> {
    all_rules()
        .into_iter()
        .filter(|r| r.tier <= max_tier)
        .collect()
}

pub fn validate_catalog_invariants() -> Result<(), Vec<String>> {
    let rules = all_rules();
    let mut errors = Vec::new();
    let mut ids = HashSet::new();
    let mut by_id = HashMap::new();

    for rule in &rules {
        if !ids.insert(rule.id.clone()) {
            errors.push(format!("duplicate rule id: {}", rule.id));
        }
        if rule.actions.is_empty() {
            errors.push(format!("rule {} has zero actions", rule.id));
        }
        if rule.evidence.is_empty() {
            errors.push(format!("rule {} lacks primary evidence", rule.id));
        }
        if rule.rollback_description.trim().is_empty() {
            errors.push(format!("rule {} lacks rollback description", rule.id));
        }
        if rule.tier == RiskTier::Tier1ProvenSafe && !rule.cbs_servicing_safe {
            errors.push(format!("Tier 1 rule {} breaks CBS servicing", rule.id));
        }
        if rule.tier == RiskTier::Tier1ProvenSafe && !rule.reversible {
            errors.push(format!("Tier 1 rule {} is not reversible", rule.id));
        }
        by_id.insert(rule.id.as_str(), rule);
    }

    for rule in &rules {
        for dep in &rule.depends_on {
            if !by_id.contains_key(dep.as_str()) {
                errors.push(format!("rule {} depends on unknown rule {dep}", rule.id));
            }
        }
        for conflict in &rule.conflicts_with {
            if !by_id.contains_key(conflict.as_str()) {
                errors.push(format!(
                    "rule {} conflicts with unknown rule {conflict}",
                    rule.id
                ));
            }
        }
    }

    let mut myth_ids = HashSet::new();
    for myth in all_myths() {
        if !myth_ids.insert(myth.id.clone()) {
            errors.push(format!("duplicate myth id: {}", myth.id));
        }
        if myth.evidence.is_empty() {
            errors.push(format!("myth {} lacks evidence", myth.id));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn catalog_satisfies_all_structural_invariants() {
        if let Err(errors) = validate_catalog_invariants() {
            panic!("catalog invariant failures:\n{}", errors.join("\n"));
        }
    }

    #[test]
    fn catalog_covers_all_four_risk_tiers_and_myths() {
        let rules = all_rules();
        assert!(rules.iter().any(|r| r.tier == RiskTier::Tier1ProvenSafe));
        assert!(rules.iter().any(|r| r.tier == RiskTier::Tier2FeatureTradeoff));
        assert!(rules
            .iter()
            .any(|r| r.tier == RiskTier::Tier3SecurityAntiCheatTradeoff));
        assert!(rules.iter().any(|r| r.tier == RiskTier::Tier4ExtremeRed));
        assert!(all_myths().len() >= 6);
    }

    #[test]
    fn all_rules_and_myths_roundtrip_serialize_json() {
        let rules = all_rules();
        let json = serde_json::to_string(&rules).expect("serialize all rules");
        let back: Vec<RuleSpec> = serde_json::from_str(&json).expect("deserialize all rules");
        assert_eq!(rules, back);

        let myths = all_myths();
        let mjson = serde_json::to_string(&myths).expect("serialize all myths");
        let mback: Vec<MythEntry> = serde_json::from_str(&mjson).expect("deserialize all myths");
        assert_eq!(myths, mback);
    }
}
