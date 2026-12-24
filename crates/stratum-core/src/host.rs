//! The seam between Stratum and Windows. The engine only ever talks to a [`Host`].

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use crate::catalog::{Action, rules};
use crate::pc::Pc;
use crate::slot::{Hive, Slot, Value};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HostError {
    /// The service, task, app or power setting does not exist on this PC.
    #[error("not on this PC")]
    Missing,
    #[error("needs administrator rights")]
    Denied,
    #[error("{0}")]
    Failed(String),
}

pub trait Host {
    fn read(&self, slot: &Slot) -> Result<Value, HostError>;
    fn write(&mut self, slot: &Slot, value: &Value) -> Result<(), HostError>;
    /// The highest registry key above `slot` that does not exist yet.
    fn missing_key(&self, slot: &Slot) -> Option<String>;
    /// Removes `key` and its parents up to and including `top`, stopping at the first one that
    /// holds anything.
    fn prune(&mut self, hive: Hive, key: &str, top: &str) -> Result<(), HostError>;
    fn active_power_plan(&self) -> Result<String, HostError>;
    fn boot_entry(&self) -> Result<String, HostError>;
    /// Whether Windows keeps a copy of this app that it can be reinstalled from.
    fn app_can_return(&self, name: &str) -> bool;
}

/// `key` and every parent below the root, longest first.
pub fn ancestors(key: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(key), |k| k.rsplit_once('\\').map(|(parent, _)| parent))
}

/// True when `key` is `top` or sits under it. Registry paths ignore case.
pub fn is_within(key: &str, top: &str) -> bool {
    let (key, top) = (key.to_ascii_lowercase(), top.to_ascii_lowercase());
    key == top || key.strip_prefix(&top).is_some_and(|rest| rest.starts_with('\\'))
}

/// Windows in memory. It behaves like the real one where it matters for undo: writing a value
/// creates its parent keys, and deleting the value leaves them behind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimHost {
    keys: BTreeSet<(Hive, String)>,
    slots: BTreeMap<Slot, Value>,
    /// Steps left before the process dies. It panics, so nothing after that point gets to run.
    pub crash_in: Option<usize>,
    /// Slots that refuse to be written.
    pub refuse: BTreeSet<Slot>,
}

impl SimHost {
    pub fn set(&mut self, slot: Slot, value: Value) {
        self.make_keys(&slot);
        self.slots.insert(Self::norm(&slot), value);
    }

    fn make_keys(&mut self, slot: &Slot) {
        if let Slot::Registry { hive, key, .. } = slot {
            self.keys.extend(ancestors(key).map(|k| (*hive, k.to_ascii_lowercase())));
        }
    }

    fn norm(slot: &Slot) -> Slot {
        match slot {
            Slot::Registry { hive, key, name } => {
                Slot::Registry { hive: *hive, key: key.to_ascii_lowercase(), name: name.to_ascii_lowercase() }
            }
            other => other.clone(),
        }
    }

    /// A moment at which the process could die.
    fn step(&mut self) {
        match &mut self.crash_in {
            Some(0) => panic!("simulated crash"),
            Some(n) => *n -= 1,
            None => {}
        }
    }

    /// The example PC used off Windows: it holds the settings a fresh Windows 11 would.
    pub fn example() -> Self {
        let mut host = Self::default();
        for action in rules().iter().flat_map(|r| &r.actions) {
            match action {
                Action::Service { name, .. } => {
                    host.set(Slot::Service { name: name.clone() }, Value::number(2));
                }
                Action::Task { path, .. } => {
                    host.set(Slot::Task { path: path.clone() }, Value::Bool { on: true });
                }
                Action::RemoveApp { name } => {
                    let text = format!("{name}_8wekyb3d8bbwe");
                    host.set(Slot::App { name: name.clone() }, Value::Text { text });
                }
                Action::Power { subgroup, setting, value, above } => {
                    let slot = Slot::Power {
                        scheme: EXAMPLE_PLAN.into(),
                        subgroup: subgroup.clone(),
                        setting: setting.clone(),
                    };
                    // The example came with someone's "ultimate gaming" power plan.
                    host.set(slot, Value::number(if above.is_some() { 5000 } else { value ^ 1 }));
                }
                _ => {}
            }
        }
        let pc = Pc::example();
        for d in &pc.displays {
            host.set(Slot::Refresh { display: d.device.clone() }, Value::number(d.hz));
        }
        let reg = |key: String, name: &str| Slot::Registry { hive: Hive::Hklm, key, name: name.into() };
        for (class, card) in [
            ("{4d36e972-e325-11ce-bfc1-08002be10318}", &pc.ethernet[0]),
            ("{4d36e968-e325-11ce-bfc1-08002be10318}", &pc.gpus[0]),
        ] {
            let class = format!(r"{class}\0000");
            host.set(reg(format!(r"SYSTEM\CurrentControlSet\Enum\{}", card.path), "Driver"), Value::string(&class));
            host.set(reg(format!(r"SYSTEM\CurrentControlSet\Control\Class\{class}"), "*EEE"), Value::string("1"));
        }
        host
    }
}

const EXAMPLE_PLAN: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

impl Host for SimHost {
    fn read(&self, slot: &Slot) -> Result<Value, HostError> {
        match self.slots.get(&Self::norm(slot)) {
            Some(v) => Ok(v.clone()),
            None => match slot {
                Slot::Registry { .. } | Slot::Boot { .. } | Slot::App { .. } | Slot::ScanSkip { .. } | Slot::Keeper => {
                    Ok(Value::Absent)
                }
                _ => Err(HostError::Missing),
            },
        }
    }

    fn write(&mut self, slot: &Slot, value: &Value) -> Result<(), HostError> {
        self.step();
        if self.refuse.contains(slot) {
            return Err(HostError::Denied);
        }
        if *value == Value::Absent {
            self.slots.remove(&Self::norm(slot));
        } else {
            self.make_keys(slot);
            self.step();
            self.slots.insert(Self::norm(slot), value.clone());
        }
        self.step();
        Ok(())
    }

    fn missing_key(&self, slot: &Slot) -> Option<String> {
        let Slot::Registry { hive, key, .. } = slot else {
            return None;
        };
        ancestors(key).take_while(|k| !self.keys.contains(&(*hive, k.to_ascii_lowercase()))).last().map(str::to_string)
    }

    fn prune(&mut self, hive: Hive, key: &str, top: &str) -> Result<(), HostError> {
        for k in ancestors(key).take_while(|k| is_within(k, top)) {
            let k = k.to_ascii_lowercase();
            let holds_key = self.keys.iter().any(|(h, o)| *h == hive && *o != k && is_within(o, &k));
            let holds_value =
                self.slots.keys().any(|s| matches!(s, Slot::Registry { hive: h, key, .. } if *h == hive && *key == k));
            if holds_key || holds_value {
                break;
            }
            self.step();
            self.keys.remove(&(hive, k));
        }
        Ok(())
    }

    fn active_power_plan(&self) -> Result<String, HostError> {
        Ok(EXAMPLE_PLAN.into())
    }

    fn boot_entry(&self) -> Result<String, HostError> {
        Ok("{b2721d73-1db4-4c62-bf78-c548a880142d}".into())
    }

    fn app_can_return(&self, _name: &str) -> bool {
        true
    }
}
