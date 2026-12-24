//! Makes changes and puts them back.
//!
//! Order matters: record the old value, reach the disk, write, read back, mark done. Whatever the
//! moment of a crash, the ledger already knows how to return.

use std::io;
use std::path::PathBuf;

use chrono::Utc;
use serde::Serialize;

use crate::host::{Host, HostError};
use crate::ledger::{self, Entry, Ledger, Stage};
use crate::plan::Change;
use crate::slot::{Hive, Slot, Value};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Outcome {
    Changed {
        settings: usize,
    },
    /// Nothing needed changing.
    Already,
    /// It did not work. Anything this rule had already changed was put back.
    Failed {
        why: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub rule: String,
    #[serde(flatten)]
    pub outcome: Outcome,
}

/// A setting Stratum changed that no longer holds the value Stratum gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Drift {
    pub rule: String,
    pub slot: Slot,
    pub wanted: Value,
    pub found: Value,
}

pub struct Engine<'a> {
    pub host: &'a mut dyn Host,
    path: PathBuf,
}

impl<'a> Engine<'a> {
    pub fn new(host: &'a mut dyn Host, ledger: PathBuf) -> Self {
        Self { host, path: ledger }
    }

    /// Opens the ledger for changes and settles anything a crash left half done.
    fn open(&mut self) -> io::Result<(std::fs::File, Ledger)> {
        let lock = ledger::lock(&self.path)?;
        let mut led = ledger::load(&self.path)?;
        let mut settled = false;
        for i in 0..led.entries.len() {
            if led.entries[i].stage != Stage::Started {
                continue;
            }
            let e = &led.entries[i];
            if self.host.read(&e.slot).is_ok_and(|now| now == e.before) {
                self.tidy(&led, i).map_err(io::Error::other)?;
                led.close(i);
            } else {
                led.entries[i].stage = Stage::Done;
            }
            settled = true;
        }
        if settled {
            ledger::save(&self.path, &led)?;
        }
        Ok((lock, led))
    }

    pub fn apply(&mut self, rule: &str, changes: &[Change]) -> io::Result<Outcome> {
        let (_lock, mut led) = self.open()?;
        let mut mine = Vec::new();
        for change in changes {
            match self.change(&mut led, rule, change) {
                Ok(Some(i)) => mine.push(i),
                Ok(None) => {}
                Err(why) => {
                    let mut why = format!("{}: {why}", change.slot);
                    for i in mine.into_iter().rev() {
                        if let Err(e) = self.restore(&mut led, i) {
                            why = format!("{why}. Could not put back {}: {e}", led.entries[i].slot);
                        }
                    }
                    ledger::save(&self.path, &led)?;
                    return Ok(Outcome::Failed { why });
                }
            }
        }
        Ok(if mine.is_empty() { Outcome::Already } else { Outcome::Changed { settings: mine.len() } })
    }

    fn change(&mut self, led: &mut Ledger, rule: &str, c: &Change) -> Result<Option<usize>, Error> {
        let before = self.host.read(&c.slot)?;
        if before == c.want {
            return Ok(None);
        }
        // Windows undid this rule's own change. Make it again, and keep the original to go back to.
        let ours = |i: &usize| led.entries[*i].rule == rule && led.entries[*i].after == c.want;
        let top = led.active().rfind(|(_, e)| e.slot == c.slot).map(|(i, _)| i);
        if let Some(i) = top.filter(ours) {
            if let Some(key) = self.host.missing_key(&c.slot) {
                led.entries[i].new_key.get_or_insert(key);
                ledger::save(&self.path, led)?;
            }
            self.put(&c.slot, &c.want)?;
            return Ok(Some(i));
        }
        let i = led.entries.len();
        led.entries.push(Entry {
            rule: rule.into(),
            at: Utc::now(),
            user: per_user(&c.slot).then(whoami),
            slot: c.slot.clone(),
            before,
            after: c.want.clone(),
            new_key: self.host.missing_key(&c.slot),
            stage: Stage::Started,
        });
        ledger::save(&self.path, led)?;
        if let Err(e) = self.put(&c.slot, &c.want) {
            // The write may have landed in part, so go back before giving up.
            self.restore(led, i)?;
            ledger::save(&self.path, led)?;
            return Err(e);
        }
        led.entries[i].stage = Stage::Done;
        ledger::save(&self.path, led)?;
        Ok(Some(i))
    }

    /// Writes a value and makes sure it stuck.
    fn put(&mut self, slot: &Slot, value: &Value) -> Result<(), Error> {
        self.host.write(slot, value)?;
        match self.host.read(slot)? {
            now if now == *value => Ok(()),
            now => Err(Error::Refused(slot.describe(&now))),
        }
    }

    /// Puts entry `i` back and closes it in memory. The caller saves.
    fn restore(&mut self, led: &mut Ledger, i: usize) -> Result<(), Error> {
        let e = &led.entries[i];
        if let Some(user) = &e.user
            && *user != whoami()
        {
            return Err(Error::OtherUser(user.clone()));
        }
        if led.is_on_top(i) {
            let (slot, before) = (e.slot.clone(), e.before.clone());
            match self.host.read(&slot) {
                // The service, task or power plan is gone, and its setting went with it.
                Err(HostError::Missing) => {}
                now => {
                    if now? != before {
                        self.put(&slot, &before)?;
                    }
                }
            }
            self.tidy(led, i)?;
        }
        led.close(i);
        Ok(())
    }

    /// Removes the registry keys entry `i` created, as far as nothing else uses them.
    fn tidy(&mut self, led: &Ledger, i: usize) -> Result<(), HostError> {
        let e = &led.entries[i];
        match (&e.slot, &e.new_key) {
            (Slot::Registry { hive, key, .. }, Some(top)) => self.host.prune(*hive, key, top),
            _ => Ok(()),
        }
    }

    /// Undoes one rule, or everything when `rule` is `None`, newest first.
    pub fn undo(&mut self, rule: Option<&str>) -> io::Result<Vec<Row>> {
        let (_lock, mut led) = self.open()?;
        let picked: Vec<usize> =
            led.active().filter(|(_, e)| rule.is_none_or(|r| r == e.rule)).map(|(i, _)| i).collect();
        let mut rows: Vec<Row> = Vec::new();
        for i in picked.into_iter().rev() {
            let name = led.entries[i].rule.clone();
            let failed = match self.restore(&mut led, i) {
                Ok(()) => None,
                Err(e) => Some(format!("{}: {e}", led.entries[i].slot)),
            };
            ledger::save(&self.path, &led)?;
            let at = rows.iter().position(|r| r.rule == name).unwrap_or_else(|| {
                rows.push(Row { rule: name, outcome: Outcome::Changed { settings: 0 } });
                rows.len() - 1
            });
            match (&mut rows[at].outcome, failed) {
                (Outcome::Changed { settings }, None) => *settings += 1,
                (Outcome::Failed { why }, Some(e)) => *why = format!("{why}. {e}"),
                (slot, Some(why)) => *slot = Outcome::Failed { why },
                _ => {}
            }
        }
        Ok(rows)
    }

    /// Settings that something else, usually a Windows update, has changed since.
    pub fn drift(&self, led: &Ledger) -> Vec<Drift> {
        led.active()
            .filter(|(i, e)| led.is_on_top(*i) && e.user.as_ref().is_none_or(|u| *u == whoami()))
            .filter_map(|(_, e)| {
                let found = self.host.read(&e.slot).ok().filter(|now| *now != e.after)?;
                Some(Drift { rule: e.rule.clone(), slot: e.slot.clone(), wanted: e.after.clone(), found })
            })
            .collect()
    }

    pub fn ledger(&self) -> io::Result<Ledger> {
        ledger::load(&self.path)
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Host(#[from] HostError),
    #[error("could not save the undo record: {0}")]
    Io(#[from] io::Error),
    #[error("Windows kept it at {0}")]
    Refused(String),
    #[error("sign in as {0} to undo this")]
    OtherUser(String),
}

fn per_user(slot: &Slot) -> bool {
    matches!(slot, Slot::App { .. } | Slot::Keeper | Slot::Refresh { .. } | Slot::Registry { hive: Hive::Hkcu, .. })
}

fn whoami() -> String {
    let var = |k| std::env::var(k).ok();
    var("USERNAME").or_else(|| var("USER")).unwrap_or_else(|| "this user".into())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::host::SimHost;
    use crate::pc::Pc;
    use crate::plan::plan;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::Path;

    /// A ledger path of its own for each test, removed again afterwards.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("stratum-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn ledger(&self) -> PathBuf {
            self.0.join("ledger.json")
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn key(name: &str) -> Slot {
        Slot::Registry { hive: Hive::Hklm, key: format!(r"SOFTWARE\A\{name}"), name: "V".into() }
    }

    fn change(host: &SimHost, slot: Slot, want: Value) -> Change {
        Change { now: host.read(&slot).unwrap(), slot, want }
    }

    fn apply_all(host: &mut SimHost, ledger: &Path) {
        let todo = plan(&Pc::example(), host, &Ledger::default());
        let mut engine = Engine::new(host, ledger.into());
        for item in todo.items.iter().filter(|i| i.ready()) {
            let got = engine.apply(&item.rule.id, item.changes()).unwrap();
            assert!(matches!(got, Outcome::Changed { .. }), "{}: {got:?}", item.rule.id);
        }
    }

    #[test]
    fn every_rule_applies_and_undoes_exactly() {
        let tmp = Temp::new("all");
        let mut host = SimHost::example();
        let start = host.clone();
        apply_all(&mut host, &tmp.ledger());
        assert_ne!(host, start);
        let led = ledger::load(&tmp.ledger()).unwrap();
        let after = plan(&Pc::example(), &host, &led);
        for i in after.items.iter().filter(|i| i.ready()) {
            assert!(i.instead.is_some(), "{} is still left to do", i.rule.id);
        }
        assert_eq!(after.recommended().count(), 0);
        for row in Engine::new(&mut host, tmp.ledger()).undo(None).unwrap() {
            assert!(matches!(row.outcome, Outcome::Changed { .. }), "{row:?}");
        }
        assert_eq!(host, start);
    }

    /// Rules undone in any order, with rules sharing keys and settings, always lead back home.
    #[test]
    fn any_order_of_apply_and_undo_returns_to_the_start() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut roll = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let slots = [key("B"), key(r"B\C"), key(r"B\C\D"), key("E")];
        for round in 0..300 {
            let tmp = Temp::new(&format!("order-{round}"));
            let mut host = SimHost::default();
            if roll(2) == 0 {
                host.set(slots[usize::try_from(roll(4)).unwrap()].clone(), Value::string("original"));
            }
            let start = host.clone();
            for _ in 0..12 {
                let rule = format!("r{}", roll(3));
                if roll(3) == 0 {
                    Engine::new(&mut host, tmp.ledger()).undo(Some(&rule)).unwrap();
                    continue;
                }
                let slot = slots[usize::try_from(roll(4)).unwrap()].clone();
                let want = match roll(4) {
                    0 => Value::Absent,
                    n => Value::dword(u32::try_from(n).unwrap()),
                };
                let c = change(&host, slot, want);
                Engine::new(&mut host, tmp.ledger()).apply(&rule, &[c]).unwrap();
            }
            Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
            assert_eq!(host, start, "round {round}");
        }
    }

    /// The process dies at every possible moment, during apply and during undo. The next run must
    /// still be able to put everything back.
    #[test]
    fn a_crash_at_any_moment_can_be_undone() {
        std::panic::set_hook(Box::new(|_| {}));
        let mut start = SimHost::default();
        start.set(key("Old"), Value::string("mine"));
        let steps = |host: &mut SimHost, ledger: &Path| {
            let todo = [
                change(host, key(r"New\Deep"), Value::dword(1)),
                change(host, key("Old"), Value::dword(2)),
                change(host, key("New"), Value::dword(3)),
            ];
            let mut e = Engine::new(host, ledger.into());
            e.apply("one", &todo[..2]).unwrap();
            e.apply("two", &todo[2..]).unwrap();
            e.undo(Some("one")).unwrap();
        };
        let mut crashes = 0;
        for at in 0.. {
            let tmp = Temp::new(&format!("crash-{at}"));
            let mut host = start.clone();
            host.crash_in = Some(at);
            let died = catch_unwind(AssertUnwindSafe(|| steps(&mut host, &tmp.ledger()))).is_err();
            host.crash_in = None;
            for row in Engine::new(&mut host, tmp.ledger()).undo(None).unwrap() {
                assert!(matches!(row.outcome, Outcome::Changed { .. }), "crash at {at}: {row:?}");
            }
            assert_eq!(host, start, "crash at step {at}");
            if !died {
                break;
            }
            crashes += 1;
        }
        let _ = std::panic::take_hook();
        assert!(crashes > 12, "only {crashes} crash points were tried");
    }

    #[test]
    fn a_rule_that_fails_halfway_leaves_nothing_behind() {
        let tmp = Temp::new("half");
        let mut host = SimHost::default();
        host.refuse.insert(key("Locked"));
        let start = host.clone();
        let todo = [change(&host, key(r"Fine\Deep"), Value::dword(1)), change(&host, key("Locked"), Value::dword(1))];
        let mut e = Engine::new(&mut host, tmp.ledger());
        let got = e.apply("r", &todo).unwrap();
        assert!(matches!(got, Outcome::Failed { .. }), "{got:?}");
        assert_eq!(e.ledger().unwrap().active().count(), 0);
        assert_eq!(host, start);
    }

    #[test]
    fn a_setting_windows_changed_back_is_noticed_and_fixed_without_losing_the_original() {
        let tmp = Temp::new("drift");
        let mut host = SimHost::default();
        host.set(key("A"), Value::dword(1));
        let start = host.clone();
        let c = change(&host, key("A"), Value::dword(2));
        Engine::new(&mut host, tmp.ledger()).apply("r", std::slice::from_ref(&c)).unwrap();
        host.set(key("A"), Value::dword(9));
        let mut e = Engine::new(&mut host, tmp.ledger());
        let led = e.ledger().unwrap();
        assert_eq!(e.drift(&led)[0].found, Value::dword(9));
        e.apply("r", &[c]).unwrap();
        let led = e.ledger().unwrap();
        assert_eq!((e.drift(&led).len(), led.entries.len()), (0, 1));
        e.undo(None).unwrap();
        assert_eq!(host, start);
    }

    #[test]
    fn a_ledger_from_the_first_version_still_undoes() {
        let tmp = Temp::new("v1");
        std::fs::create_dir_all(&tmp.0).unwrap();
        let old = r#"{"schema_version":1,"entries":[
          {"rule_id":"old.rule","applied_at":"2026-01-02T03:04:05Z","applied_ok":true,"rolled_back_at":null,
           "action":{"kind":"registry_set","hive":"hklm","subkey":"SOFTWARE\\A\\X","value_name":"V","value":{"type":"dword","value":1}},
           "before":{"kind":"registry_present","value":{"type":"string","value":"before"}}},
          {"rule_id":"gone","applied_at":"2026-01-02T03:04:05Z","applied_ok":true,"rolled_back_at":null,
           "action":{"kind":"msi_mode"},"before":{"kind":"not_captured"}}]}"#;
        std::fs::write(tmp.ledger(), old).unwrap();
        let mut host = SimHost::default();
        host.set(key("X"), Value::dword(1));
        let rows = Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(host.read(&key("X")).unwrap(), Value::string("before"));
    }
}
