//! The rules, as data. `rules.json` and `myths.json` are the only copies, compiled into static
//! tables at build time so startup pays zero parsing and zero heap allocations.

use serde::{Deserialize, Serialize};

use crate::slot::{Hive, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    Repair,
    Games,
    Privacy,
    Cleanup,
    Look,
    Experiments,
    Security,
}

impl Goal {
    pub const ALL: [Self; 7] =
        [Self::Repair, Self::Games, Self::Privacy, Self::Cleanup, Self::Look, Self::Experiments, Self::Security];

    pub fn title(self) -> &'static str {
        match self {
            Self::Repair => "Repair",
            Self::Games => "Games",
            Self::Privacy => "Privacy",
            Self::Cleanup => "Cleanup",
            Self::Look => "Look and feel",
            Self::Experiments => "Experiments",
            Self::Security => "Security trade-offs",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Repair => "Undo damage from old tweak guides",
            Self::Games => "Less delay and steadier frames",
            Self::Privacy => "Send less to Microsoft",
            Self::Cleanup => "Remove ads, widgets and unused apps",
            Self::Look => "Menus, File Explorer and the taskbar",
            Self::Experiments => "Unproven tweaks. Test one before you keep it",
            Self::Security => "A little more speed, a lot less protection",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Safe,
    /// Something you might miss.
    TradeOff,
    /// Makes the PC easier to attack.
    Security,
}

/// What it takes for a change to be felt, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    Now,
    Relaunch,
    SignIn,
    Restart,
}

impl Takes {
    pub fn label(self) -> &'static str {
        match self {
            Self::Now => "Works right away",
            Self::Relaunch => "Works after you reopen the game or app",
            Self::SignIn => "Works after you sign in again",
            Self::Restart => "Works after a restart",
        }
    }
}

/// Who says this works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// Microsoft documents the setting.
    Microsoft,
    /// The hardware maker documents it.
    Vendor,
    /// Widely used, but no official page describes it.
    Community,
    /// A matter of taste.
    Preference,
}

impl Basis {
    pub fn label(self) -> &'static str {
        match self {
            Self::Microsoft => "Documented by Microsoft",
            Self::Vendor => "Documented by the hardware maker",
            Self::Community => "Widely used, not officially documented",
            Self::Preference => "Personal preference",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Desktop,
    Hybrid,
    SplitCache,
    NotSplitCache,
    /// This anti-cheat is installed.
    Has(AntiCheat),
    /// Windows' own lock on Defender settings is off.
    TamperOff,
    Build(u32),
    Threads(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiCheat {
    Vanguard,
    Faceit,
    Javelin,
    Ricochet,
}

impl AntiCheat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vanguard => "Valorant's anti-cheat",
            Self::Faceit => "FACEIT's anti-cheat",
            Self::Javelin => "EA's anti-cheat",
            Self::Ricochet => "Call of Duty's anti-cheat",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Gpu,
    MouseUsb,
    Ethernet,
    Storage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Data {
    Dword { dword: u32 },
    Qword { qword: u64 },
    Text { text: &'static str },
}

impl Data {
    pub fn value(&self) -> Value {
        match *self {
            Self::Dword { dword } => Value::dword(dword),
            Self::Qword { qword } => Value::qword(qword),
            Self::Text { text } => Value::string(text),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    Registry {
        hive: Hive,
        key: &'static str,
        name: &'static str,
        #[serde(flatten)]
        data: Data,
        /// Other numbers that mean the same, so they are left alone.
        #[serde(skip_serializing_if = "<[u32]>::is_empty")]
        same: &'static [u32],
    },
    /// One `item=value;` inside a string that holds several.
    ListItem {
        hive: Hive,
        key: &'static str,
        name: &'static str,
        item: &'static str,
        value: &'static str,
    },
    /// Deletes a value. With `when`, only if it holds one of these numbers.
    Clear {
        hive: Hive,
        key: &'static str,
        name: &'static str,
        when: &'static [u32],
    },
    Service {
        name: &'static str,
        start: u32,
    },
    /// Plugged-in value in the active plan. With `above`, only lowers a value higher than that.
    Power {
        subgroup: &'static str,
        setting: &'static str,
        value: u32,
        above: Option<u32>,
    },
    Task {
        path: &'static str,
        enabled: bool,
    },
    /// Removes an override from the boot entry, so Windows decides again.
    BootDefault {
        element: &'static str,
    },
    RemoveApp {
        name: &'static str,
    },
    /// A value under a device's own `Device Parameters`.
    Device {
        target: Target,
        key: &'static str,
        name: &'static str,
        dword: u32,
    },
    /// A driver option. Skipped when the driver does not offer it.
    Driver {
        target: Target,
        name: &'static str,
        text: &'static str,
    },
    /// A number in the graphics driver's own settings, for cards from one maker.
    GpuDriver {
        vendor: &'static str,
        name: &'static str,
        dword: u32,
    },
    /// Every display at the fastest rate it offers for its resolution.
    TopRefresh,
    /// Leaves game libraries out of Defender's real-time scan.
    SkipGameScans,
    /// Sets everything again after a Windows update changed it.
    KeepAfterUpdates,
    /// Sends a device's interrupts to a fast core that is not the first one.
    InterruptCore {
        target: Target,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub id: &'static str,
    pub goal: Goal,
    pub title: &'static str,
    pub why: &'static str,
    /// What you give up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<&'static str>,
    pub recommended: bool,
    pub risk: Risk,
    pub takes: Takes,
    pub basis: Basis,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'static str>,
    #[serde(skip_serializing_if = "<[Need]>::is_empty")]
    pub needs: &'static [Need],
    #[serde(skip_serializing_if = "<[AntiCheat]>::is_empty")]
    pub blocked_by: &'static [AntiCheat],
    pub actions: &'static [Action],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Harmful,
    NoEffect,
    Depends,
}

/// Advice Stratum looked into and left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Myth {
    pub id: &'static str,
    pub claim: &'static str,
    pub verdict: Verdict,
    pub truth: &'static str,
    pub seen_as: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'static str>,
}

include!(concat!(env!("OUT_DIR"), "/catalog_gen.rs"));

#[inline]
pub fn rules() -> &'static [Rule] {
    &RULES
}

#[inline]
pub fn myths() -> &'static [Myth] {
    &MYTHS
}

/// O(1) lookup backed by a build-time collision-free hash table.
#[inline]
pub fn rule(id: &str) -> Option<&'static Rule> {
    let slot = RULE_TABLE[(hash_id(id.as_bytes(), RULE_HASH_SEED) as usize) & RULE_HASH_MASK] as usize;
    RULES.get(slot).filter(|r| r.id == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_rule_keeps_its_promises() {
        let mut ids = BTreeSet::new();
        for r in rules() {
            assert!(ids.insert(r.id), "{} appears twice", r.id);
            assert_eq!(rule(r.id).map(|x| x.id), Some(r.id), "lookup failed for {}", r.id);
            assert!(r.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{}", r.id);
            assert!(!r.actions.is_empty(), "{} does nothing", r.id);
            assert!(r.title.len() <= 60, "{}: title too long", r.id);
            assert!(!r.recommended || r.risk == Risk::Safe, "{}: only safe rules are recommended", r.id);
            assert!(r.risk == Risk::Safe || r.cost.is_some(), "{}: says it has a cost but not which", r.id);
            assert!((r.goal == Goal::Security) == (r.risk == Risk::Security), "{}", r.id);
            assert!(r.goal != Goal::Experiments || !r.recommended, "{}: unproven, so never a default", r.id);
            let documented = matches!(r.basis, Basis::Microsoft | Basis::Vendor);
            assert!(!documented || r.source.is_some(), "{}: claims documentation, links none", r.id);
        }
        assert!(rule("does-not-exist").is_none());
        for m in myths() {
            assert!(ids.insert(m.id), "{} appears twice", m.id);
        }
        for url in rules().iter().filter_map(|r| r.source).chain(myths().iter().filter_map(|m| m.source)) {
            assert!(url.starts_with("https://"), "{url}");
        }
    }

    /// Rules may compete for one setting, as long as only one of them is on by default.
    #[test]
    fn no_two_defaults_touch_the_same_setting() {
        let mut seen = BTreeSet::new();
        for (r, a) in rules().iter().filter(|r| r.recommended).flat_map(|r| r.actions.iter().map(move |a| (r, a))) {
            let place = match a {
                Action::Registry { hive, key, name, .. }
                | Action::ListItem { hive, key, name, .. }
                | Action::Clear { hive, key, name, .. } => format!("{hive:?} {key} {name}"),
                Action::Power { setting, .. } => format!("power {setting}"),
                other => format!("{other:?}"),
            };
            assert!(seen.insert(place.to_ascii_lowercase()), "{}: {place} is taken", r.id);
        }
    }

    /// Verify build-time generated data serializes identically to the JSON sources.
    #[test]
    fn generated_catalog_matches_json_sources() {
        let mut src_rules: serde_json::Value = serde_json::from_str(include_str!("rules.json")).unwrap();
        // Original `Action::Power { above: Option<u32> }` serialized `None` as `"above": null`.
        if let Some(arr) = src_rules.as_array_mut() {
            for r in arr {
                if let Some(actions) = r.get_mut("actions").and_then(|v| v.as_array_mut()) {
                    for a in actions {
                        if let Some(obj) = a.as_object_mut()
                            && obj.get("do").and_then(|v| v.as_str()) == Some("power")
                            && !obj.contains_key("above")
                        {
                            obj.insert("above".into(), serde_json::Value::Null);
                        }
                    }
                }
            }
        }
        let gen_rules = serde_json::to_value(rules()).unwrap();
        assert_eq!(gen_rules, src_rules);
        let src_myths: serde_json::Value = serde_json::from_str(include_str!("myths.json")).unwrap();
        let gen_myths = serde_json::to_value(myths()).unwrap();
        assert_eq!(gen_myths, src_myths);
    }
}
