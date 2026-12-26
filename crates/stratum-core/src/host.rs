//! The seam between Stratum and Windows. The engine only ever talks to a [`Host`].

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use crate::catalog::{Action, rules};
use crate::pc::Pc;
use crate::slot::{FastBuildHasher, Hive, Slot, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    /// The service, task, app or power setting does not exist on this PC.
    Missing,
    Denied,
    Failed(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("not on this PC"),
            Self::Denied => f.write_str("needs administrator rights"),
            Self::Failed(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for HostError {}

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
    /// Clears any short-lived per-pass caches so long-lived callers (such as the GUI) pick up
    /// external changes to power plans, installed apps, or boot entries.
    fn refresh(&mut self) {}
}

/// Short-lived read-only cache wrapping any [`Host`] during a single read pass (e.g. `drift` +
/// `plan` in GUI refresh), guaranteeing no slot, power plan, or boot entry is read twice.
pub struct ReadCache<'a> {
    inner: &'a dyn Host,
    reads: RefCell<HashMap<Slot, Result<Value, HostError>, FastBuildHasher>>,
    power_plan: RefCell<Option<Result<String, HostError>>>,
    boot_entry: RefCell<Option<Result<String, HostError>>>,
}

impl<'a> ReadCache<'a> {
    pub fn new(inner: &'a dyn Host) -> Self {
        Self {
            inner,
            reads: RefCell::new(HashMap::with_capacity_and_hasher(128, FastBuildHasher)),
            power_plan: RefCell::new(None),
            boot_entry: RefCell::new(None),
        }
    }
}

impl Host for ReadCache<'_> {
    fn read(&self, slot: &Slot) -> Result<Value, HostError> {
        if let Some(hit) = self.reads.borrow().get(slot) {
            return hit.clone();
        }
        let val = self.inner.read(slot);
        self.reads.borrow_mut().insert(slot.clone(), val.clone());
        val
    }

    fn write(&mut self, _slot: &Slot, _value: &Value) -> Result<(), HostError> {
        Err(HostError::Failed("ReadCache does not support writes".into()))
    }

    fn missing_key(&self, slot: &Slot) -> Option<String> {
        self.inner.missing_key(slot)
    }

    fn prune(&mut self, _hive: Hive, _key: &str, _top: &str) -> Result<(), HostError> {
        Err(HostError::Failed("ReadCache does not support prune".into()))
    }

    fn active_power_plan(&self) -> Result<String, HostError> {
        self.power_plan.borrow_mut().get_or_insert_with(|| self.inner.active_power_plan()).clone()
    }

    fn boot_entry(&self) -> Result<String, HostError> {
        self.boot_entry.borrow_mut().get_or_insert_with(|| self.inner.boot_entry()).clone()
    }

    fn app_can_return(&self, name: &str) -> bool {
        self.inner.app_can_return(name)
    }
}

/// `key` and every parent below the root, longest first.
pub fn ancestors(key: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(key), |k| k.rsplit_once('\\').map(|(parent, _)| parent))
}

/// True when `key` is `top` or sits under it. Registry paths ignore ASCII case. Zero allocations.
#[inline]
pub fn is_within(key: &str, top: &str) -> bool {
    let (kb, tb) = (key.as_bytes(), top.as_bytes());
    kb.len() >= tb.len()
        && kb[..tb.len()].eq_ignore_ascii_case(tb)
        && (kb.len() == tb.len() || kb[tb.len()] == b'\\')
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
        self.slots.insert(slot, value);
    }

    fn make_keys(&mut self, slot: &Slot) {
        if let Slot::Registry { hive, key, .. } = slot {
            self.keys.extend(ancestors(key).map(|k| (*hive, k.to_ascii_lowercase())));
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
        for action in rules().iter().flat_map(|r| r.actions) {
            match action {
                Action::Service { name, .. } => {
                    host.set(Slot::Service { name: (*name).into() }, Value::number(2));
                }
                Action::Task { path, .. } => {
                    host.set(Slot::Task { path: (*path).into() }, Value::Bool { on: true });
                }
                Action::RemoveApp { name } => {
                    let text = format!("{name}_8wekyb3d8bbwe");
                    host.set(Slot::App { name: (*name).into() }, Value::Text { text });
                }
                Action::Power { subgroup, setting, value, above } => {
                    let slot = Slot::Power {
                        scheme: EXAMPLE_PLAN.into(),
                        subgroup: (*subgroup).into(),
                        setting: (*setting).into(),
                    };
                    // The example came with someone's "ultimate gaming" power plan.
                    host.set(slot, Value::number(if above.is_some() { 5000 } else { value ^ 1 }));
                }
                _ => {}
            }
        }
        let pc = Pc::example();
        for d in &pc.displays {
            host.set(Slot::Refresh { display: d.device.clone().into() }, Value::number(d.hz));
        }
        let reg = |key: String, name: &'static str| Slot::Registry { hive: Hive::Hklm, key: key.into(), name: name.into() };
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
        // `Slot::Registry` is already ASCII case-insensitive in `Ord`/`Eq`, so zero allocations!
        match self.slots.get(slot) {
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
            self.slots.remove(slot);
        } else {
            self.make_keys(slot);
            self.step();
            self.slots.insert(slot.clone(), value.clone());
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
            let k_low = k.to_ascii_lowercase();
            let holds_key = self.keys.iter().any(|(h, o)| *h == hive && *o != k_low && is_within(o, &k_low));
            let holds_value = self.slots.keys().any(
                |s| matches!(s, Slot::Registry { hive: h, key: sk, .. } if *h == hive && sk.eq_ignore_ascii_case(&k_low)),
            );
            if holds_key || holds_value {
                break;
            }
            self.step();
            self.keys.remove(&(hive, k_low));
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
