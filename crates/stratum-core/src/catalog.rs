//! The rules, as data. `rules.json` and `myths.json` are the only copies: the app, the command
//! line and the website all read them.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::slot::{Hive, REG_QWORD, Value};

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Data {
    Dword { dword: u32 },
    Qword { qword: u64 },
    Text { text: String },
}

impl Data {
    pub fn value(&self) -> Value {
        match self {
            Self::Dword { dword } => Value::dword(*dword),
            Self::Qword { qword } => Value::Raw { ty: REG_QWORD, bytes: qword.to_le_bytes().to_vec() },
            Self::Text { text } => Value::string(text),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    Registry {
        hive: Hive,
        key: String,
        name: String,
        #[serde(flatten)]
        data: Data,
        /// Other numbers that mean the same, so they are left alone.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        same: Vec<u32>,
    },
    /// One `item=value;` inside a string that holds several.
    ListItem {
        hive: Hive,
        key: String,
        name: String,
        item: String,
        value: String,
    },
    /// Deletes a value. With `when`, only if it holds one of these numbers.
    Clear {
        hive: Hive,
        key: String,
        name: String,
        #[serde(default)]
        when: Vec<u32>,
    },
    Service {
        name: String,
        start: u32,
    },
    /// Plugged-in value in the active plan. With `above`, only lowers a value higher than that.
    Power {
        subgroup: String,
        setting: String,
        value: u32,
        #[serde(default)]
        above: Option<u32>,
    },
    Task {
        path: String,
        enabled: bool,
    },
    /// Removes an override from the boot entry, so Windows decides again.
    BootDefault {
        element: String,
    },
    RemoveApp {
        name: String,
    },
    /// A value under a device's own `Device Parameters`.
    Device {
        target: Target,
        key: String,
        name: String,
        dword: u32,
    },
    /// A driver option. Skipped when the driver does not offer it.
    Driver {
        target: Target,
        name: String,
        text: String,
    },
    /// A number in the graphics driver's own settings, for cards from one maker.
    GpuDriver {
        vendor: String,
        name: String,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub goal: Goal,
    pub title: String,
    pub why: String,
    /// What you give up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    pub recommended: bool,
    pub risk: Risk,
    pub takes: Takes,
    pub basis: Basis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_by: Vec<AntiCheat>,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Harmful,
    NoEffect,
    Depends,
}

/// Advice Stratum looked into and left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Myth {
    pub id: String,
    pub claim: String,
    pub verdict: Verdict,
    pub truth: String,
    pub seen_as: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

fn parse<T: for<'de> Deserialize<'de>>(name: &str, json: &str) -> T {
    // Both files are built in and covered by tests.
    serde_json::from_str(json).unwrap_or_else(|e| panic!("{name}: {e}"))
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| parse("rules.json", include_str!("rules.json")));
static MYTHS: LazyLock<Vec<Myth>> = LazyLock::new(|| parse("myths.json", include_str!("myths.json")));

pub fn rules() -> &'static [Rule] {
    &RULES
}

pub fn myths() -> &'static [Myth] {
    &MYTHS
}

pub fn rule(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_rule_keeps_its_promises() {
        let mut ids = BTreeSet::new();
        for r in rules() {
            assert!(ids.insert(&r.id), "{} appears twice", r.id);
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
        for m in myths() {
            assert!(ids.insert(&m.id), "{} appears twice", m.id);
        }
        for url in
            rules().iter().filter_map(|r| r.source.as_ref()).chain(myths().iter().filter_map(|m| m.source.as_ref()))
        {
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
}
