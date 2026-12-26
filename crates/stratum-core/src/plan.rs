//! Works out what each rule would do on one PC. Reads only.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::catalog::{Action, Goal, Need, Rule, Target, rules};
use crate::host::{Host, HostError};
use crate::ledger::Ledger;
use crate::pc::Pc;
use crate::slot::{FastBuildHasher, Hive, REG_BINARY, RawBytes, Slot, Value};

type FastMap<K, V> = HashMap<K, V, FastBuildHasher>;
type FastSet<T> = HashSet<T, FastBuildHasher>;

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

/// Per-plan cached host lookups so power plan, boot entry, and device driver keys are queried at
/// most once per plan.
struct Cache<'a> {
    host: &'a dyn Host,
    power_plan: Option<Result<String, HostError>>,
    boot_entry: Option<Result<String, HostError>>,
    driver_keys: FastMap<&'a str, Result<Option<String>, HostError>>,
}

impl<'a> Cache<'a> {
    fn new(host: &'a dyn Host) -> Self {
        Self { host, power_plan: None, boot_entry: None, driver_keys: FastMap::default() }
    }

    fn active_power_plan(&mut self) -> Result<&str, HostError> {
        let cached = self.power_plan.get_or_insert_with(|| self.host.active_power_plan());
        match cached {
            Ok(s) => Ok(s.as_str()),
            Err(e) => Err(e.clone()),
        }
    }

    fn boot_entry(&mut self) -> Result<&str, HostError> {
        let cached = self.boot_entry.get_or_insert_with(|| self.host.boot_entry());
        match cached {
            Ok(s) => Ok(s.as_str()),
            Err(e) => Err(e.clone()),
        }
    }

    fn driver_key(&mut self, device: &'a str) -> Result<Option<&str>, HostError> {
        let res = self.driver_keys.entry(device).or_insert_with(|| {
            let slot = Slot::Registry {
                hive: Hive::Hklm,
                key: format!(r"SYSTEM\CurrentControlSet\Enum\{device}").into(),
                name: "Driver".into(),
            };
            Ok(self.host.read(&slot)?.as_text().map(|class| format!(r"SYSTEM\CurrentControlSet\Control\Class\{class}")))
        });
        match res {
            Ok(opt) => Ok(opt.as_deref()),
            Err(e) => Err(e.clone()),
        }
    }
}

pub fn plan(pc: &Pc, host: &dyn Host, ledger: &Ledger) -> Plan {
    plan_rules(rules(), pc, host, ledger)
}

/// Evaluates only a specific subset of rules without touching the rest of the catalog.
pub fn plan_some(selected: &[&'static Rule], pc: &Pc, host: &dyn Host, ledger: &Ledger) -> Plan {
    let mut cache = Cache::new(host);
    let (deciding, active_rules) = ledger_index(ledger);
    let items = selected.iter().map(|&r| build_item(r, pc, &mut cache, &deciding, &active_rules)).collect();
    Plan { items }
}

/// Evaluates a single rule with zero ledger index heap allocation.
pub fn plan_one(rule: &'static Rule, pc: &Pc, host: &dyn Host, ledger: &Ledger) -> Item {
    let mut cache = Cache::new(host);
    let st = state(rule, pc, &mut cache);
    let mut on = false;
    let mut instead = None;
    if !ledger.entries.is_empty() {
        // Check if `rule` is the deciding rule for at least one slot without allocating a HashMap.
        let mut seen_rule_slots = false;
        for (i, e) in ledger.active().rev() {
            if e.rule == rule.id && ledger.is_on_top(i) {
                seen_rule_slots = true;
                break;
            }
        }
        on = seen_rule_slots;
        if let State::Ready { changes } = &st {
            for c in changes {
                if let Some((_, top)) = ledger.active().rfind(|(_, e)| e.slot == c.slot)
                    && top.rule != rule.id
                {
                    instead = crate::catalog::rule(&top.rule).map(|r| r.title);
                    break;
                }
            }
        }
    }
    Item { rule, state: st, on, instead }
}

fn plan_rules(all: &'static [Rule], pc: &Pc, host: &dyn Host, ledger: &Ledger) -> Plan {
    let mut cache = Cache::new(host);
    let (deciding, active_rules) = ledger_index(ledger);
    let mut items = Vec::with_capacity(all.len());
    for rule in all {
        items.push(build_item(rule, pc, &mut cache, &deciding, &active_rules));
    }
    Plan { items }
}

fn ledger_index(ledger: &Ledger) -> (FastMap<&Slot, &str>, FastSet<&str>) {
    if ledger.entries.is_empty() {
        return (FastMap::default(), FastSet::default());
    }
    // The last change to a setting is the one that decides it.
    let mut deciding = FastMap::with_capacity_and_hasher(ledger.entries.len(), FastBuildHasher);
    for (_, e) in ledger.active() {
        deciding.insert(&e.slot, e.rule.as_str());
    }
    let mut active_rules = FastSet::with_capacity_and_hasher(deciding.len(), FastBuildHasher);
    for &id in deciding.values() {
        active_rules.insert(id);
    }
    (deciding, active_rules)
}

fn build_item<'a>(
    rule: &'static Rule,
    pc: &'a Pc,
    cache: &mut Cache<'a>,
    deciding: &FastMap<&Slot, &str>,
    active_rules: &FastSet<&str>,
) -> Item {
    let state = state(rule, pc, cache);
    let instead = if deciding.is_empty() {
        None
    } else if let State::Ready { changes } = &state {
        changes
            .iter()
            .filter_map(|c| deciding.get(&c.slot))
            .find(|id| **id != rule.id)
            .and_then(|id| crate::catalog::rule(id))
            .map(|r| r.title)
    } else {
        None
    };
    Item { rule, state, on: active_rules.contains(rule.id), instead }
}

fn state<'a>(rule: &Rule, pc: &'a Pc, cache: &mut Cache<'a>) -> State {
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
    for action in rule.actions {
        match lower(action, pc, cache, &mut changes) {
            Ok(hit) => found |= hit,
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

/// Pushes only differing changes into `out`, returning whether at least one matching setting exists.
fn lower<'a>(action: &Action, pc: &'a Pc, cache: &mut Cache<'a>, out: &mut Vec<Change>) -> Result<bool, HostError> {
    let reg_s = |hive: Hive, key: &'static str, name: &'static str| Slot::Registry {
        hive,
        key: key.into(),
        name: name.into(),
    };
    let mut push = |slot: Slot, now: Value, want: Value| {
        if now != want {
            out.push(Change { slot, now, want });
        }
    };
    match *action {
        Action::Registry { hive, key, name, data, same } => {
            let slot = reg_s(hive, key, name);
            let now = cache.host.read(&slot)?;
            if !now.as_dword().is_some_and(|n| same.contains(&n)) {
                push(slot, now, data.value());
            }
            Ok(true)
        }
        Action::ListItem { hive, key, name, item, value } => {
            let slot = reg_s(hive, key, name);
            let now = cache.host.read(&slot)?;
            let want = Value::string(&merge(&now.as_text().unwrap_or_default(), item, value));
            push(slot, now, want);
            Ok(true)
        }
        Action::Clear { hive, key, name, when } => {
            let slot = reg_s(hive, key, name);
            let now = cache.host.read(&slot)?;
            if when.is_empty() || now.as_dword().is_some_and(|n| when.contains(&n)) {
                push(slot, now, Value::Absent);
            }
            Ok(true)
        }
        Action::Service { name, start } => {
            let slot = Slot::Service { name: name.into() };
            let now = cache.host.read(&slot)?;
            push(slot, now, Value::number(start));
            Ok(true)
        }
        Action::Power { subgroup, setting, value, above } => {
            let scheme = cache.active_power_plan()?.to_owned().into();
            let slot = Slot::Power { scheme, subgroup: subgroup.into(), setting: setting.into() };
            let now = cache.host.read(&slot)?;
            if !above.is_some_and(|limit| now.as_dword().is_none_or(|n| n <= limit)) {
                push(slot, now, Value::number(value));
            }
            Ok(true)
        }
        Action::Task { path, enabled } => {
            let slot = Slot::Task { path: path.into() };
            let now = cache.host.read(&slot)?;
            push(slot, now, Value::Bool { on: enabled });
            Ok(true)
        }
        Action::BootDefault { element } => {
            let entry = cache.boot_entry()?.to_owned().into();
            let slot = Slot::Boot { entry, element: element.into() };
            let now = cache.host.read(&slot)?;
            push(slot, now, Value::Absent);
            Ok(true)
        }
        Action::RemoveApp { name } => {
            let slot = Slot::App { name: name.into() };
            let now = cache.host.read(&slot)?;
            if now != Value::Absent && !cache.host.app_can_return(name) {
                return Err(HostError::Missing);
            }
            push(slot, now, Value::Absent);
            Ok(true)
        }
        Action::Device { target, key, name, dword } => {
            let mut found = false;
            for path in pc.targets(target) {
                found = true;
                let slot = parameters(path, key, name);
                let now = cache.host.read(&slot)?;
                push(slot, now, Value::dword(dword));
            }
            Ok(found)
        }
        Action::Driver { target, name, text } => {
            let mut found = false;
            for path in pc.targets(target) {
                let Some(key) = cache.driver_key(path)? else {
                    continue;
                };
                let slot = Slot::Registry { hive: Hive::Hklm, key: key.to_owned().into(), name: name.into() };
                let now = cache.host.read(&slot)?;
                if now != Value::Absent {
                    found = true;
                    push(slot, now, Value::string(text));
                }
            }
            Ok(found)
        }
        Action::GpuDriver { vendor, name, dword } => {
            let mut found = false;
            for path in pc.targets(Target::Gpu).filter(|p| p.contains(vendor)) {
                let Some(key) = cache.driver_key(path)? else {
                    continue;
                };
                found = true;
                let slot = Slot::Registry { hive: Hive::Hklm, key: key.to_owned().into(), name: name.into() };
                let now = cache.host.read(&slot)?;
                push(slot, now, Value::dword(dword));
            }
            Ok(found)
        }
        Action::TopRefresh => {
            let mut found = false;
            for d in &pc.displays {
                found = true;
                let slot = Slot::Refresh { display: d.device.clone().into() };
                let now = cache.host.read(&slot)?;
                // Drivers report 59 and 60 for what is really the same rate.
                if !now.as_dword().is_none_or(|hz| hz + 1 >= d.max_hz) {
                    push(slot, now, Value::number(d.max_hz));
                }
            }
            Ok(found)
        }
        Action::SkipGameScans => {
            let mut found = false;
            for path in &pc.game_folders {
                found = true;
                let slot = Slot::ScanSkip { path: path.clone().into() };
                let now = cache.host.read(&slot)?;
                push(slot, now, Value::Bool { on: true });
            }
            Ok(found)
        }
        Action::KeepAfterUpdates => {
            let now = cache.host.read(&Slot::Keeper)?;
            push(Slot::Keeper, now, Value::Bool { on: true });
            Ok(true)
        }
        Action::InterruptCore { target } => {
            let turn = usize::from(target == Target::MouseUsb);
            let Some(cpu) = pc.spare_cores().nth(turn) else {
                return Err(HostError::Missing);
            };
            let mask = Value::Raw { ty: REG_BINARY, bytes: RawBytes::from_slice(&(1u64 << cpu).to_le_bytes()) };
            let key = r"Interrupt Management\Affinity Policy";
            let mut found = false;
            for path in pc.targets(target) {
                found = true;
                // 4 is IrqPolicySpecifiedProcessors.
                let policy_slot = parameters(path, key, "DevicePolicy");
                let now = cache.host.read(&policy_slot)?;
                push(policy_slot, now, Value::dword(4));
                let mask_slot = parameters(path, key, "AssignmentSetOverride");
                let now = cache.host.read(&mask_slot)?;
                push(mask_slot, now, mask.clone());
            }
            Ok(found)
        }
    }
}

fn parameters(device: &str, key: &str, name: &'static str) -> Slot {
    Slot::Registry {
        hive: Hive::Hklm,
        key: format!(r"SYSTEM\CurrentControlSet\Enum\{device}\Device Parameters\{key}").into(),
        name: name.into(),
    }
}

/// Sets `item` in an `a=1;b=2;` list and leaves the rest alone.
fn merge(list: &str, item: &str, value: &str) -> String {
    let mut out = String::with_capacity(list.len() + item.len() + value.len() + 2);
    let mut placed = false;
    for part in list.split(';').filter(|p| !p.trim().is_empty()) {
        let same = part.split('=').next().is_some_and(|n| n.trim().eq_ignore_ascii_case(item));
        if same && placed {
            continue;
        }
        placed |= same;
        if same {
            out.push_str(item);
            out.push('=');
            out.push_str(value);
        } else {
            out.push_str(part);
        }
        out.push(';');
    }
    if !placed {
        out.push_str(item);
        out.push('=');
        out.push_str(value);
        out.push(';');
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
        assert!(!masks.contains(&Value::Raw { ty: REG_BINARY, bytes: RawBytes::from_slice(&[1, 0, 0, 0, 0, 0, 0, 0]) }));
    }
}
