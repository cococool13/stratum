//! Works out what each rule would do on one PC. Reads only.

use std::collections::HashMap;

use serde::Serialize;

use crate::catalog::{Action, Goal, Need, Rule, Target, rules};
use crate::host::{Host, HostError};
use crate::ledger::Ledger;
use crate::pc::Pc;
use crate::slot::{Hive, REG_BINARY, Slot, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub slot: Slot,
    pub now: Value,
    pub want: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    Ready {
        changes: Vec<Change>,
    },
    /// The PC already works this way.
    Set,
    /// Does not fit this PC.
    No {
        why: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub rule: &'static Rule,
    #[serde(flatten)]
    pub state: State,
    /// Stratum made this change, and it still decides the setting.
    pub on: bool,
    /// Another rule you turned on decides this setting. Its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instead: Option<&'static str>,
}

impl Item {
    pub fn changes(&self) -> &[Change] {
        match &self.state {
            State::Ready { changes } => changes,
            _ => &[],
        }
    }

    pub fn ready(&self) -> bool {
        matches!(self.state, State::Ready { .. })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub items: Vec<Item>,
}

impl Plan {
    pub fn get(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.rule.id == id)
    }

    pub fn goal(&self, goal: Goal) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |i| i.rule.goal == goal)
    }

    /// What Stratum would change if you asked for nothing in particular.
    pub fn recommended(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.rule.recommended && i.ready() && i.instead.is_none())
    }
}

pub fn plan(pc: &Pc, host: &dyn Host, ledger: &Ledger) -> Plan {
    // The last change to a setting is the one that decides it.
    let deciding: HashMap<&Slot, &str> = ledger.active().map(|(_, e)| (&e.slot, e.rule.as_str())).collect();
    let items = rules()
        .iter()
        .map(|rule| {
            let state = state(rule, pc, host);
            let instead = match &state {
                State::Ready { changes } => changes
                    .iter()
                    .filter_map(|c| deciding.get(&c.slot))
                    .find(|id| **id != rule.id)
                    .and_then(|id| crate::catalog::rule(id))
                    .map(|r| r.title.as_str()),
                _ => None,
            };
            Item { rule, state, on: deciding.values().any(|id| *id == rule.id), instead }
        })
        .collect();
    Plan { items }
}

fn state(rule: &Rule, pc: &Pc, host: &dyn Host) -> State {
    if let Some(why) = rule.needs.iter().find_map(|n| unmet(*n, pc)) {
        return State::No { why };
    }
    if let Some(ac) = rule.blocked_by.iter().find(|a| pc.anti_cheats.contains(a)) {
        return State::No { why: format!("{} needs this protection", ac.name()) };
    }
    if let Some(user) = &pc.running_as
        && rule.actions.iter().any(per_user)
    {
        return State::No { why: format!("Stratum is running as {user}, so this would change the wrong account") };
    }
    let mut changes = Vec::new();
    let mut found = false;
    for action in &rule.actions {
        match lower(action, pc, host) {
            Ok(here) => {
                found |= !here.is_empty();
                changes.extend(here.into_iter().filter(|c| c.now != c.want));
            }
            Err(HostError::Missing) => {}
            Err(e) => {
                return State::No { why: format!("Couldn't read this setting: {e}") };
            }
        }
    }
    match (found, changes.is_empty()) {
        (false, _) => State::No { why: "This PC doesn't have it".into() },
        (true, true) => State::Set,
        (true, false) => State::Ready { changes },
    }
}

fn per_user(a: &Action) -> bool {
    matches!(
        a,
        Action::RemoveApp { .. }
            | Action::KeepAfterUpdates
            | Action::Registry { hive: Hive::Hkcu, .. }
            | Action::ListItem { hive: Hive::Hkcu, .. }
            | Action::Clear { hive: Hive::Hkcu, .. }
    )
}

fn unmet(need: Need, pc: &Pc) -> Option<String> {
    let why = match need {
        Need::Desktop if pc.laptop => "Would drain a laptop's battery and add heat".into(),
        Need::Hybrid if !pc.hybrid() => "Only for processors with fast and efficient cores".into(),
        Need::NotSplitCache if pc.split_cache() => {
            "This processor needs parking to keep games on its 3D V-Cache cores".into()
        }
        Need::SplitCache if !pc.split_cache() => "Only for Ryzen processors with 3D V-Cache on half their cores".into(),
        Need::Has(ac) if !pc.anti_cheats.contains(&ac) => format!("{} isn't installed", ac.name()),
        Need::TamperOff if pc.tamper_protection => {
            "Tamper Protection blocks this. Turn it off in Windows Security first".into()
        }
        Need::Build(n) if pc.build < n => format!("Needs Windows build {n} or newer"),
        Need::Threads(n) if pc.threads.len() < n => "This processor has too few cores to spare".into(),
        _ => return None,
    };
    Some(why)
}

/// Every setting an action covers on this PC, whether or not it needs changing.
fn lower(action: &Action, pc: &Pc, host: &dyn Host) -> Result<Vec<Change>, HostError> {
    let to = |slot: Slot, want: Value| Ok(vec![Change { now: host.read(&slot)?, slot, want }]);
    let reg = |hive: &Hive, key: &str, name: &str| Slot::Registry { hive: *hive, key: key.into(), name: name.into() };
    match action {
        Action::Registry { hive, key, name, data, same } => {
            let slot = reg(hive, key, name);
            let now = host.read(&slot)?;
            let fine = now.as_dword().is_some_and(|n| same.contains(&n));
            let want = if fine { now.clone() } else { data.value() };
            Ok(vec![Change { slot, now, want }])
        }
        Action::ListItem { hive, key, name, item, value } => {
            let slot = reg(hive, key, name);
            let now = host.read(&slot)?;
            let want = Value::string(&merge(&now.as_text().unwrap_or_default(), item, value));
            Ok(vec![Change { slot, now, want }])
        }
        Action::Clear { hive, key, name, when } => {
            let slot = reg(hive, key, name);
            let now = host.read(&slot)?;
            let hit = when.is_empty() || now.as_dword().is_some_and(|n| when.contains(&n));
            let want = if hit { Value::Absent } else { now.clone() };
            Ok(vec![Change { slot, now, want }])
        }
        Action::Service { name, start } => to(Slot::Service { name: name.clone() }, Value::number(*start)),
        Action::Power { subgroup, setting, value, above } => {
            let slot =
                Slot::Power { scheme: host.active_power_plan()?, subgroup: subgroup.clone(), setting: setting.clone() };
            let now = host.read(&slot)?;
            let fine = above.is_some_and(|limit| now.as_dword().is_none_or(|n| n <= limit));
            let want = if fine { now.clone() } else { Value::number(*value) };
            Ok(vec![Change { slot, now, want }])
        }
        Action::Task { path, enabled } => to(Slot::Task { path: path.clone() }, Value::Bool { on: *enabled }),
        Action::BootDefault { element } => {
            to(Slot::Boot { entry: host.boot_entry()?, element: element.clone() }, Value::Absent)
        }
        Action::RemoveApp { name } => {
            let slot = Slot::App { name: name.clone() };
            let now = host.read(&slot)?;
            if now != Value::Absent && !host.app_can_return(name) {
                return Err(HostError::Missing);
            }
            Ok(vec![Change { slot, now, want: Value::Absent }])
        }
        Action::Device { target, key, name, dword } => pc
            .targets(*target)
            .map(|path| {
                let slot = parameters(path, key, name);
                Ok(Change { now: host.read(&slot)?, slot, want: Value::dword(*dword) })
            })
            .collect(),
        Action::Driver { target, name, text } => {
            let mut out = Vec::new();
            for path in pc.targets(*target) {
                let Some(key) = driver_key(host, path)? else {
                    continue;
                };
                let slot = reg(&Hive::Hklm, &key, name);
                let now = host.read(&slot)?;
                if now != Value::Absent {
                    out.push(Change { slot, now, want: Value::string(text) });
                }
            }
            Ok(out)
        }
        Action::GpuDriver { vendor, name, dword } => {
            let mut out = Vec::new();
            for path in pc.targets(Target::Gpu).filter(|p| p.contains(vendor)) {
                let Some(key) = driver_key(host, path)? else {
                    continue;
                };
                let slot = reg(&Hive::Hklm, &key, name);
                out.push(Change { now: host.read(&slot)?, slot, want: Value::dword(*dword) });
            }
            Ok(out)
        }
        Action::TopRefresh => pc
            .displays
            .iter()
            .map(|d| {
                let slot = Slot::Refresh { display: d.device.clone() };
                let now = host.read(&slot)?;
                // Drivers report 59 and 60 for what is really the same rate.
                let fine = now.as_dword().is_none_or(|hz| hz + 1 >= d.max_hz);
                let want = if fine { now.clone() } else { Value::number(d.max_hz) };
                Ok(Change { slot, now, want })
            })
            .collect(),
        Action::SkipGameScans => pc
            .game_folders
            .iter()
            .map(|path| {
                let slot = Slot::ScanSkip { path: path.clone() };
                Ok(Change { now: host.read(&slot)?, slot, want: Value::Bool { on: true } })
            })
            .collect(),
        Action::KeepAfterUpdates => to(Slot::Keeper, Value::Bool { on: true }),
        Action::InterruptCore { target } => {
            let turn = usize::from(*target == Target::MouseUsb);
            let Some(cpu) = pc.spare_cores().nth(turn) else {
                return Err(HostError::Missing);
            };
            let mask = Value::Raw { ty: REG_BINARY, bytes: (1u64 << cpu).to_le_bytes().to_vec() };
            let key = r"Interrupt Management\Affinity Policy";
            let mut out = Vec::new();
            for path in pc.targets(*target) {
                // 4 is IrqPolicySpecifiedProcessors.
                for (name, want) in [("DevicePolicy", Value::dword(4)), ("AssignmentSetOverride", mask.clone())] {
                    let slot = parameters(path, key, name);
                    out.push(Change { now: host.read(&slot)?, slot, want });
                }
            }
            Ok(out)
        }
    }
}

/// The registry key where a device's driver keeps its settings.
fn driver_key(host: &dyn Host, device: &str) -> Result<Option<String>, HostError> {
    let slot = Slot::Registry {
        hive: Hive::Hklm,
        key: format!(r"SYSTEM\CurrentControlSet\Enum\{device}"),
        name: "Driver".into(),
    };
    Ok(host.read(&slot)?.as_text().map(|class| format!(r"SYSTEM\CurrentControlSet\Control\Class\{class}")))
}

fn parameters(device: &str, key: &str, name: &str) -> Slot {
    Slot::Registry {
        hive: Hive::Hklm,
        key: format!(r"SYSTEM\CurrentControlSet\Enum\{device}\Device Parameters\{key}"),
        name: name.into(),
    }
}

/// Sets `item` in an `a=1;b=2;` list and leaves the rest alone.
fn merge(list: &str, item: &str, value: &str) -> String {
    let mut out = String::new();
    let mut placed = false;
    for part in list.split(';').filter(|p| !p.trim().is_empty()) {
        let same = part.split('=').next().is_some_and(|n| n.trim().eq_ignore_ascii_case(item));
        if same && placed {
            continue;
        }
        placed |= same;
        out += &if same { format!("{item}={value};") } else { format!("{part};") };
    }
    if !placed {
        out += &format!("{item}={value};");
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::catalog::{AntiCheat, Risk};
    use crate::host::SimHost;

    #[test]
    fn list_items_merge_without_losing_neighbours() {
        assert_eq!(merge("", "A", "1"), "A=1;");
        assert_eq!(merge("VRROptimizeEnable=0;A=0;", "A", "1"), "VRROptimizeEnable=0;A=1;");
        assert_eq!(merge("B=2", "A", "1"), "B=2;A=1;");
        assert_eq!(merge(&merge("X=1;a=0;A=3;", "A", "1"), "A", "1"), "X=1;A=1;");
    }

    #[test]
    fn rules_that_do_not_fit_say_why() {
        let host = SimHost::example();
        let mut pc = Pc::example();
        pc.laptop = true;
        pc.build = 19045;
        pc.anti_cheats = vec![AntiCheat::Vanguard];
        let p = plan(&pc, &host, &Ledger::default());
        for id in ["cpu-prefers-speed", "windowed-games", "no-memory-integrity"] {
            assert!(matches!(p.get(id).unwrap().state, State::No { .. }), "{id}");
        }
        // Someone else's administrator account must never receive per-user settings.
        pc.running_as = Some("admin".into());
        for item in plan(&pc, &host, &Ledger::default()).items.iter().filter(|i| i.ready()) {
            assert!(!item.rule.actions.iter().any(per_user), "{}", item.rule.id);
        }
    }

    #[test]
    fn repairs_only_touch_what_a_tweak_pack_broke() {
        let pc = Pc::example();
        let ipv6 = Slot::Registry {
            hive: Hive::Hklm,
            key: r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters".into(),
            name: "DisabledComponents".into(),
        };
        // 0x20 prefers IPv4. That is a documented choice, not damage.
        for (value, broken) in [(0x20, false), (0xFF, true), (0xFFFF_FFFF, true)] {
            let mut host = SimHost::example();
            host.set(ipv6.clone(), Value::dword(value));
            assert_eq!(plan(&pc, &host, &Ledger::default()).get("ipv6-default").unwrap().ready(), broken, "{value:#x}");
        }
    }

    #[test]
    fn the_default_plan_is_only_safe_rules() {
        let p = plan(&Pc::example(), &SimHost::example(), &Ledger::default());
        assert!(p.recommended().count() >= 12);
        assert!(p.recommended().all(|i| i.rule.risk == Risk::Safe));
    }

    #[test]
    fn graphics_and_mouse_get_different_cores() {
        let p = plan(&Pc::example(), &SimHost::example(), &Ledger::default());
        let mut masks: Vec<_> = p
            .get("quiet-first-core")
            .unwrap()
            .changes()
            .iter()
            .filter(|c| matches!(&c.slot, Slot::Registry { name, .. } if name == "AssignmentSetOverride"))
            .map(|c| c.want.clone())
            .collect();
        masks.dedup();
        assert_eq!(masks.len(), 2);
        assert!(!masks.contains(&Value::Raw { ty: REG_BINARY, bytes: vec![1, 0, 0, 0, 0, 0, 0, 0] }));
    }
}
