//! Makes changes and puts them back.
//!
//! Order matters: record the old value, reach the disk, write, read back, mark done. Whatever the
//! moment of a crash, the ledger already knows how to return.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Serialize;

use crate::host::{Host, HostError, is_within};
use crate::ledger::{self, Entry, Ledger, Stage, Wal};
use crate::plan::Change;
use crate::slot::{FastBuildHasher, Hive, Slot, Value};
use crate::time::Timestamp;

type FastSet<T> = HashSet<T, FastBuildHasher>;
type FastMap<K, V> = HashMap<K, V, FastBuildHasher>;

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

/// Compact WAL into `ledger.json` once the journal grows past this threshold.
const WAL_COMPACT_BYTES: u64 = 64 * 1024;

pub struct Engine<'a> {
    pub host: &'a mut dyn Host,
    path: PathBuf,
    sync_disk: bool,
}

/// Record of one applied change in sequential mode so rollback restores Reapply vs New accurately.
struct AppliedOne {
    idx: usize,
    is_new: bool,
    prev_before: Value,
    prev_new_key: Option<String>,
}
enum Prep {
    /// Already active under this rule (Windows drifted it back): rewrite without new entry.
    Reapply {
        idx: usize,
        slot: Slot,
        want: Value,
        prev_before: Value,
        prev_new_key: Option<String>,
        new_key_changed: bool,
    },
    /// Brand-new entry to append as `Started`.
    New {
        idx: usize,
        slot: Slot,
        want: Value,
    },
}

impl<'a> Engine<'a> {
    pub fn new(host: &'a mut dyn Host, ledger: PathBuf) -> Self {
        Self { host, path: ledger, sync_disk: true }
    }

    #[cfg(test)]
    fn without_fsync(mut self) -> Self {
        self.sync_disk = false;
        self
    }

    #[inline]
    fn save_ledger(&self, led: &mut Ledger) -> io::Result<()> {
        ledger::save_inner(&self.path, led, self.sync_disk)
    }

    #[inline]
    fn flush_wal(&self, wal: &mut Wal, durable: bool) -> io::Result<()> {
        wal.flush(durable && self.sync_disk)
    }

    /// Opens the ledger for changes and settles anything a crash left half done (both half-applied
    /// `Started` entries and half-undone `pending_undo` entries).
    fn open(&mut self) -> io::Result<(std::fs::File, Ledger)> {
        let lock = ledger::lock(&self.path)?;
        let mut led = ledger::load(&self.path)?;
        let mut settled = false;

        // 1. Settle any `Started` entries left by a crash mid-apply.
        for i in 0..led.entries.len() {
            if led.entries[i].stage != Stage::Started {
                continue;
            }
            let e = &led.entries[i];
            match self.host.read(&e.slot) {
                Ok(now) if now == e.before => {
                    self.tidy(&led, i).map_err(io::Error::other)?;
                    led.close(i);
                }
                Err(HostError::Missing) => {
                    led.close(i);
                }
                Ok(_) => {
                    led.entries[i].stage = Stage::Done;
                }
                Err(err) => return Err(io::Error::other(err)),
            }
            settled = true;
        }

        // 2. Finish any interrupted undo intent (`X` WAL record) newest-first so partially undone
        //    entries can never be mistaken for drift or leave stacked `before` chains inconsistent.
        if !led.pending_undo.is_empty() {
            let mut pending = std::mem::take(&mut led.pending_undo);
            pending.sort_unstable();
            pending.dedup();
            for i in pending.into_iter().rev() {
                if i < led.entries.len() && led.entries[i].active() {
                    match self.restore(&mut led, i, None) {
                        Ok(()) => {}
                        Err(Error::OtherUser(_)) => {
                            // Another user's per-user entry could not be touched; leave active.
                        }
                        Err(e) => {
                            // Transient/permission error: leave the WAL uncompacted and fail open()
                            // so Keeper never resurrects partially undone rules.
                            return Err(io::Error::other(e));
                        }
                    }
                }
            }
            settled = true;
        }

        if settled {
            self.save_ledger(&mut led)?;
        }
        Ok((lock, led))
    }

    pub fn apply(&mut self, rule: &str, changes: &[Change]) -> io::Result<Outcome> {
        if changes.is_empty() {
            return Ok(Outcome::Already);
        }
        let (_lock, mut led) = self.open()?;
        let mut wal: Option<Wal> = None;
        let outcome = self.apply_in(&mut led, &mut wal, rule, changes)?;
        if wal.as_ref().is_some_and(|w| w.len() >= WAL_COMPACT_BYTES) {
            drop(wal);
            self.save_ledger(&mut led)?;
        }
        Ok(outcome)
    }

    /// Applies many rules under one lock, one ledger load, and minimal durable WAL waves.
    /// Rules with distinct slots are grouped into maximal waves so each wave pays only ONE
    /// durable `sync_all` barrier before mutating Windows, while calling `on_done` in exact order.
    pub fn apply_batch<F>(&mut self, batch: &[(&str, &[Change])], mut on_done: F) -> io::Result<()>
    where
        F: FnMut(&str, &Outcome),
    {
        if batch.is_empty() {
            return Ok(());
        }
        let (_lock, mut led) = self.open()?;
        let mut wal: Option<Wal> = None;

        let mut pos = 0usize;
        'outer: while pos < batch.len() {
            let wave_start = pos;
            let mut wave_slots: FastSet<&Slot> = FastSet::default();
            while pos < batch.len() {
                let (_, changes) = batch[pos];
                let mut collides = false;
                for c in changes {
                    if wave_slots.contains(&c.slot) {
                        collides = true;
                        break;
                    }
                }
                if collides {
                    break;
                }
                let mut rule_ok = true;
                for c in changes {
                    if !wave_slots.insert(&c.slot) {
                        rule_ok = false;
                        break;
                    }
                }
                if !rule_ok {
                    if pos == wave_start {
                        // Rule has duplicate slots within itself; execute sequentially and skip
                        // wave execution so this rule is never executed twice.
                        let (rule, changes) = batch[pos];
                        let outcome = self.apply_in(&mut led, &mut wal, rule, changes)?;
                        on_done(rule, &outcome);
                        pos += 1;
                        continue 'outer;
                    }
                    break;
                }
                pos += 1;
            }
            if pos == wave_start {
                continue;
            }
            let wave = &batch[wave_start..pos];
            let now_at = Timestamp::now();
            let mut plans: Vec<Result<Vec<Prep>, String>> = Vec::with_capacity(wave.len());
            let mut created_keys: Vec<(Hive, String)> = Vec::new();
            let mut any_wal = false;
            for &(rule, changes) in wave {
                match self.prepare_rule(&mut led, &mut wal, rule, changes, now_at, &mut created_keys) {
                    Ok(preps) => {
                        any_wal |= !preps.is_empty();
                        plans.push(Ok(preps));
                    }
                    Err(why) => plans.push(Err(why)),
                }
            }
            // Single durable disk barrier for the entire wave BEFORE any Windows setting is touched.
            if any_wal
                && let Some(w) = wal.as_mut()
            {
                self.flush_wal(w, true)?;
            }
            for (&(rule, _), prep) in wave.iter().zip(plans) {
                let outcome = match prep {
                    Err(why) => Outcome::Failed { why },
                    Ok(preps) if preps.is_empty() => Outcome::Already,
                    Ok(preps) => {
                        let w = match wal.as_mut() {
                            Some(w) => w,
                            None => wal.insert(Wal::open(&self.path, &mut led)?),
                        };
                        self.commit_preps(&mut led, w, preps)?
                    }
                };
                on_done(rule, &outcome);
            }
        }

        // Compact only when the WAL exceeds `WAL_COMPACT_BYTES`, so small 1-rule CLI/GUI applies
        // pay ONE WAL sync instead of an extra full-file snapshot rewrite + fsync.
        if wal.as_ref().is_some_and(|w| w.len() >= WAL_COMPACT_BYTES) {
            drop(wal);
            self.save_ledger(&mut led)?;
        }
        Ok(())
    }

    fn apply_in(&mut self, led: &mut Ledger, wal: &mut Option<Wal>, rule: &str, changes: &[Change]) -> io::Result<Outcome> {
        if changes.is_empty() {
            return Ok(Outcome::Already);
        }
        // If all slots in the rule are distinct, pre-log all Started records in ONE WAL flush+sync.
        if changes.len() > 1 && unique_slots(changes) {
            let mut created_keys = Vec::new();
            let preps = match self.prepare_rule(led, wal, rule, changes, Timestamp::now(), &mut created_keys) {
                Ok(p) => p,
                Err(why) => return Ok(Outcome::Failed { why }),
            };
            if preps.is_empty() {
                return Ok(Outcome::Already);
            }
            let w = match wal.as_mut() {
                Some(w) => w,
                None => wal.insert(Wal::open(&self.path, led)?),
            };
            self.flush_wal(w, true)?;
            return self.commit_preps(led, w, preps);
        }

        // Sequential fallback for single-change rules or duplicate slots within one rule.
        let mut mine: Vec<AppliedOne> = Vec::new();
        for change in changes {
            match self.change_one(led, wal, rule, change) {
                Ok(Some(rec)) => mine.push(rec),
                Ok(None) => {}
                Err(why) => {
                    let mut why = format!("{}: {why}", change.slot);
                    for rec in mine.into_iter().rev() {
                        if rec.is_new {
                            match self.restore(led, rec.idx, None) {
                                Ok(()) => {
                                    if let Some(w) = wal.as_mut() {
                                        w.push_close(rec.idx);
                                    }
                                }
                                Err(e) => why = format!("{why}. Could not put back {}: {e}", led.entries[rec.idx].slot),
                            }
                        } else {
                            let slot = led.entries[rec.idx].slot.clone();
                            if let Err(e) = self.put(&slot, &rec.prev_before) {
                                why = format!("{why}. Could not put back {slot}: {e}");
                            }
                            if led.entries[rec.idx].new_key != rec.prev_new_key {
                                let _ = self.tidy(led, rec.idx);
                                led.entries[rec.idx].new_key = rec.prev_new_key.clone();
                                if let Some(w) = wal.as_mut() {
                                    let _ = w.push_new_key(rec.idx, rec.prev_new_key.as_deref());
                                }
                            }
                        }
                    }
                    if let Some(w) = wal.as_mut() {
                        w.flush(false)?;
                    }
                    return Ok(Outcome::Failed { why });
                }
            }
        }
        if let Some(w) = wal.as_mut() {
            w.flush(false)?;
        }
        Ok(if mine.is_empty() { Outcome::Already } else { Outcome::Changed { settings: mine.len() } })
    }

    /// Computes `missing_key` accounting for keys already scheduled for creation earlier in this wave.
    fn wave_missing_key(&self, slot: &Slot, created: &mut Vec<(Hive, String)>) -> Option<String> {
        let Slot::Registry { hive, key, .. } = slot else {
            return None;
        };
        let top = self.host.missing_key(slot)?;
        let covered = |candidate: &str| {
            created.iter().any(|(h, full)| *h == *hive && is_within(full, candidate))
        };
        let mut highest: Option<&str> = None;
        for anc in crate::host::ancestors(key) {
            if !is_within(anc, &top) {
                break;
            }
            if !covered(anc) {
                highest = Some(anc);
            }
        }
        if let Some(h) = highest {
            created.push((*hive, key.as_ref().to_owned()));
            Some(h.to_owned())
        } else {
            None
        }
    }

    fn prepare_rule(
        &self,
        led: &mut Ledger,
        wal: &mut Option<Wal>,
        rule: &str,
        changes: &[Change],
        at: Timestamp,
        created_keys: &mut Vec<(Hive, String)>,
    ) -> Result<Vec<Prep>, String> {
        let mut preps = Vec::with_capacity(changes.len());
        let start_len = led.entries.len();
        let wal_mark = wal.as_ref().map(Wal::checkpoint).unwrap_or(0);
        let keys_mark = created_keys.len();
        let mut mutated_reapply_keys: Vec<(usize, Option<String>)> = Vec::new();
        let undo_prep = |led: &mut Ledger,
                         wal: &mut Option<Wal>,
                         created_keys: &mut Vec<(Hive, String)>,
                         mutated: Vec<(usize, Option<String>)>| {
            led.entries.truncate(start_len);
            if let Some(w) = wal.as_mut() {
                w.rewind(wal_mark);
            }
            created_keys.truncate(keys_mark);
            for (idx, prev) in mutated.into_iter().rev() {
                led.entries[idx].new_key = prev;
            }
        };

        for c in changes {
            let before = match self.host.read(&c.slot) {
                Ok(v) => v,
                Err(e) => {
                    undo_prep(led, wal, created_keys, mutated_reapply_keys);
                    return Err(format!("{}: {e}", c.slot));
                }
            };
            if before == c.want {
                continue;
            }
            let ours = |i: &usize| led.entries[*i].rule == rule && led.entries[*i].after == c.want;
            let top = led.active().rfind(|(_, e)| e.slot == c.slot).map(|(i, _)| i);
            if let Some(idx) = top.filter(ours) {
                let prev_new_key = led.entries[idx].new_key.clone();
                let mut new_key_changed = false;
                // Do not register Reapply's missing key in `created_keys` so another rule in the
                // same wave can never omit its own `new_key` if this Reapply rolls back.
                if c.want != Value::Absent
                    && let Some(key) = self.host.missing_key(&c.slot)
                    && led.set_shallower_new_key(idx, key.clone())
                {
                    mutated_reapply_keys.push((idx, prev_new_key.clone()));
                    new_key_changed = true;
                    let w = match wal.as_mut() {
                        Some(w) => w,
                        None => match Wal::open(&self.path, led) {
                            Ok(w) => wal.insert(w),
                            Err(e) => {
                                undo_prep(led, wal, created_keys, mutated_reapply_keys);
                                return Err(format!("{}: {e}", c.slot));
                            }
                        },
                    };
                    if let Err(e) = w.push_new_key(idx, Some(&key)) {
                        undo_prep(led, wal, created_keys, mutated_reapply_keys);
                        return Err(format!("{}: {e}", c.slot));
                    }
                }
                preps.push(Prep::Reapply {
                    idx,
                    slot: c.slot.clone(),
                    want: c.want.clone(),
                    prev_before: before,
                    prev_new_key,
                    new_key_changed,
                });
            } else {
                let idx = led.entries.len();
                let new_key = if c.want == Value::Absent {
                    None
                } else {
                    self.wave_missing_key(&c.slot, created_keys)
                };
                let entry = Entry {
                    rule: rule.into(),
                    at,
                    user: per_user(&c.slot).then(|| whoami().to_owned()),
                    slot: c.slot.clone(),
                    before,
                    after: c.want.clone(),
                    new_key,
                    stage: Stage::Started,
                };
                let w = match wal.as_mut() {
                    Some(w) => w,
                    None => match Wal::open(&self.path, led) {
                        Ok(w) => wal.insert(w),
                        Err(e) => {
                            undo_prep(led, wal, created_keys, mutated_reapply_keys);
                            return Err(format!("{}: {e}", c.slot));
                        }
                    },
                };
                if let Err(e) = w.push_started(&entry) {
                    undo_prep(led, wal, created_keys, mutated_reapply_keys);
                    return Err(format!("{}: {e}", c.slot));
                }
                led.entries.push(entry);
                preps.push(Prep::New { idx, slot: c.slot.clone(), want: c.want.clone() });
            }
        }
        Ok(preps)
    }

    fn commit_preps(&mut self, led: &mut Ledger, wal: &mut Wal, preps: Vec<Prep>) -> io::Result<Outcome> {
        let mut applied_count = 0usize;
        for (pos, p) in preps.iter().enumerate() {
            let (idx, slot, want, is_new) = match p {
                Prep::Reapply { idx, slot, want, .. } => (*idx, slot, want, false),
                Prep::New { idx, slot, want } => (*idx, slot, want, true),
            };
            if let Err(e) = self.put(slot, want) {
                let mut why = format!("{slot}: {e}");
                // Roll back the failed entry (in case write landed partially) and all earlier entries.
                match p {
                    Prep::New { idx, .. } => {
                        if let Err(re) = self.restore(led, *idx, None) {
                            why = format!("{why}. Could not put back {}: {re}", led.entries[*idx].slot);
                        } else {
                            wal.push_close(*idx);
                        }
                    }
                    Prep::Reapply { idx, slot, prev_before, prev_new_key, new_key_changed, .. } => {
                        if let Err(re) = self.put(slot, prev_before) {
                            why = format!("{why}. Could not put back {slot}: {re}");
                        }
                        if *new_key_changed {
                            let _ = self.tidy(led, *idx);
                            led.entries[*idx].new_key = prev_new_key.clone();
                            let _ = wal.push_new_key(*idx, prev_new_key.as_deref());
                        }
                    }
                }
                for prev in preps[..pos].iter().rev() {
                    match prev {
                        Prep::New { idx, .. } => {
                            if let Err(re) = self.restore(led, *idx, None) {
                                why = format!("{why}. Could not put back {}: {re}", led.entries[*idx].slot);
                            } else {
                                wal.push_close(*idx);
                            }
                        }
                        Prep::Reapply { idx, slot, prev_before, prev_new_key, new_key_changed, .. } => {
                            if let Err(re) = self.put(slot, prev_before) {
                                why = format!("{why}. Could not put back {slot}: {re}");
                            }
                            if *new_key_changed {
                                let _ = self.tidy(led, *idx);
                                led.entries[*idx].new_key = prev_new_key.clone();
                                let _ = wal.push_new_key(*idx, prev_new_key.as_deref());
                            }
                        }
                    }
                }
                // Close any never-started trailing New entries and revert trailing Reapply new_keys.
                for later in &preps[pos + 1..] {
                    match later {
                        Prep::New { idx: later_idx, .. } => {
                            led.close(*later_idx);
                            wal.push_close(*later_idx);
                        }
                        Prep::Reapply { idx: later_idx, prev_new_key, new_key_changed, .. } if *new_key_changed => {
                            led.entries[*later_idx].new_key = prev_new_key.clone();
                            let _ = wal.push_new_key(*later_idx, prev_new_key.as_deref());
                        }
                        Prep::Reapply { .. } => {}
                    }
                }
                wal.flush(false)?;
                return Ok(Outcome::Failed { why });
            }
            applied_count += 1;
            if is_new {
                led.entries[idx].stage = Stage::Done;
                wal.push_done(idx);
            }
        }
        // Done markers don't need fsync: Started is already durable and open() settles Started->Done.
        wal.flush(false)?;
        Ok(Outcome::Changed { settings: applied_count })
    }

    fn change_one(
        &mut self,
        led: &mut Ledger,
        wal: &mut Option<Wal>,
        rule: &str,
        c: &Change,
    ) -> Result<Option<AppliedOne>, Error> {
        let before = self.host.read(&c.slot)?;
        if before == c.want {
            return Ok(None);
        }
        // Windows undid this rule's own change. Make it again, and keep the original to go back to.
        let ours = |i: &usize| led.entries[*i].rule == rule && led.entries[*i].after == c.want;
        let top = led.active().rfind(|(_, e)| e.slot == c.slot).map(|(i, _)| i);
        if let Some(i) = top.filter(ours) {
            let prev_new_key = led.entries[i].new_key.clone();
            let mut key_changed = false;
            if c.want != Value::Absent
                && let Some(key) = self.host.missing_key(&c.slot)
                && led.set_shallower_new_key(i, key.clone())
            {
                key_changed = true;
                let w = match wal.as_mut() {
                    Some(w) => w,
                    None => wal.insert(Wal::open(&self.path, led)?),
                };
                w.push_new_key(i, Some(&key))?;
                self.flush_wal(w, true)?;
            }
            if let Err(e) = self.put(&c.slot, &c.want) {
                let _ = self.put(&c.slot, &before);
                if key_changed {
                    let _ = self.tidy(led, i);
                    led.entries[i].new_key = prev_new_key.clone();
                    if let Some(w) = wal.as_mut() {
                        let _ = w.push_new_key(i, prev_new_key.as_deref());
                        let _ = w.flush(false);
                    }
                }
                return Err(e);
            }
            return Ok(Some(AppliedOne { idx: i, is_new: false, prev_before: before, prev_new_key }));
        }
        let i = led.entries.len();
        let entry = Entry {
            rule: rule.into(),
            at: Timestamp::now(),
            user: per_user(&c.slot).then(|| whoami().to_owned()),
            slot: c.slot.clone(),
            before: before.clone(),
            after: c.want.clone(),
            new_key: if c.want == Value::Absent { None } else { self.host.missing_key(&c.slot) },
            stage: Stage::Started,
        };
        let w = match wal.as_mut() {
            Some(w) => w,
            None => wal.insert(Wal::open(&self.path, led)?),
        };
        w.push_started(&entry)?;
        self.flush_wal(w, true)?;
        led.entries.push(entry);
        if let Err(e) = self.put(&c.slot, &c.want) {
            // The write may have landed in part, so go back before giving up.
            self.restore(led, i, Some(true))?;
            if let Some(w) = wal.as_mut() {
                w.push_close(i);
                w.flush(false)?;
            }
            return Err(e);
        }
        led.entries[i].stage = Stage::Done;
        // Done doesn't need fsync because Started is already durable.
        if let Some(w) = wal.as_mut() {
            w.push_done(i);
        }
        Ok(Some(AppliedOne { idx: i, is_new: true, prev_before: before, prev_new_key: None }))
    }

    /// Writes a value and makes sure it stuck.
    fn put(&mut self, slot: &Slot, value: &Value) -> Result<(), Error> {
        self.host.write(slot, value)?;
        match self.host.read(slot)? {
            now if now == *value => Ok(()),
            now => Err(Error::Refused(slot.describe(&now))),
        }
    }

    /// Puts entry `i` back and closes it in memory. The caller persists the close.
    fn restore(&mut self, led: &mut Ledger, i: usize, known_on_top: Option<bool>) -> Result<(), Error> {
        let e = &led.entries[i];
        if let Some(user) = &e.user
            && user != whoami()
        {
            return Err(Error::OtherUser(user.clone()));
        }
        let on_top = known_on_top.unwrap_or_else(|| led.is_on_top(i));
        if on_top {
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
        match rule {
            None => self.undo_selected(None, |_| {}),
            Some(r) => self.undo_selected(Some(&[r]), |_| {}),
        }
    }

    /// Undoes multiple named rules in one lock, one ledger load, and one durable undo intent.
    pub fn undo_batch(&mut self, rules: &[&str]) -> io::Result<Vec<Row>> {
        if rules.is_empty() {
            return Ok(Vec::new());
        }
        self.undo_selected(Some(rules), |_| {})
    }

    /// Undoes multiple named rules (or all rules when `rules` is `None`), calling `on_rule_done`
    /// live as soon as the last active entry of each rule finishes.
    pub fn undo_with<F>(&mut self, rules: Option<&[&str]>, on_rule_done: F) -> io::Result<Vec<Row>>
    where
        F: FnMut(&Row),
    {
        if rules.is_some_and(<[&str]>::is_empty) {
            return Ok(Vec::new());
        }
        self.undo_selected(rules, on_rule_done)
    }

    fn undo_selected<F>(&mut self, rules: Option<&[&str]>, mut on_rule_done: F) -> io::Result<Vec<Row>>
    where
        F: FnMut(&Row),
    {
        let (_lock, mut led) = self.open()?;
        let filter_set: Option<FastSet<&str>> = rules.map(|rs| rs.iter().copied().collect());
        let picked: Vec<usize> = led
            .active()
            .filter(|(_, e)| filter_set.as_ref().is_none_or(|set| set.contains(e.rule.as_str())))
            .map(|(i, _)| i)
            .collect();
        if picked.is_empty() {
            return Ok(Vec::new());
        }

        // Mark the earliest picked entry per rule (which is the LAST one visited in reverse order)
        // using borrowed `&str` keys so we stream `on_rule_done` with zero extra String clones.
        let mut last_for_rule = vec![false; led.entries.len()];
        {
            let mut seen_rule: FastSet<&str> = FastSet::with_capacity_and_hasher(picked.len(), FastBuildHasher);
            for &i in &picked {
                if seen_rule.insert(led.entries[i].rule.as_str()) {
                    last_for_rule[i] = true;
                }
            }
        }

        // Record durable UndoIntent (`X`) BEFORE mutating Windows so a crash mid-undo is never
        // mistaken for drift by `Keeper` and finishes cleanly on next open.
        let mut wal = Wal::open(&self.path, &mut led)?;
        wal.push_undo_intent(&picked);
        self.flush_wal(&mut wal, true)?;

        // Precompute `is_on_top` for every entry in O(N) instead of O(N²).
        let mut seen: FastSet<&Slot> = FastSet::with_capacity_and_hasher(led.entries.len(), FastBuildHasher);
        let mut on_top = vec![false; led.entries.len()];
        for (i, e) in led.entries.iter().enumerate().rev() {
            if e.active() {
                on_top[i] = seen.insert(&e.slot);
            }
        }
        drop(seen);

        let undoing_all = rules.is_none();
        let mut any_failed = false;
        let mut rows: Vec<Row> = Vec::new();
        let mut row_idx: FastMap<String, usize> = FastMap::default();

        for i in picked.into_iter().rev() {
            let name = led.entries[i].rule.clone();
            let is_top = if undoing_all && !any_failed { true } else { on_top[i] || led.is_on_top(i) };
            let failed = match self.restore(&mut led, i, Some(is_top)) {
                Ok(()) => {
                    wal.push_close(i);
                    None
                }
                Err(e) => {
                    any_failed = true;
                    wal.push_undo_abort(i);
                    Some(format!("{}: {e}", led.entries[i].slot))
                }
            };
            let idx = record_row(&mut rows, &mut row_idx, name, failed);
            if last_for_rule[i] {
                on_rule_done(&rows[idx]);
            }
        }

        if undoing_all || wal.len() >= WAL_COMPACT_BYTES || led.active().next().is_none() {
            drop(wal);
            self.save_ledger(&mut led)?;
        } else {
            // Sync `C` / `F` records so `X` intent is cleared durably on disk.
            self.flush_wal(&mut wal, true)?;
        }
        Ok(rows)
    }

    /// Settings that something else, usually a Windows update, has changed since.
    pub fn drift(&self, led: &Ledger) -> Vec<Drift> {
        let me = whoami();
        let has_pending = !led.pending_undo.is_empty();
        let mut seen: FastSet<&Slot> = FastSet::with_capacity_and_hasher(led.entries.len(), FastBuildHasher);
        let mut out = Vec::new();
        for (i, e) in led.active().rev() {
            if !seen.insert(&e.slot) {
                continue;
            }
            // Only settled `Done` entries that are NOT mid-undo can have drifted.
            if e.stage != Stage::Done || (has_pending && led.pending_undo.contains(&i)) {
                continue;
            }
            if e.user.as_ref().is_some_and(|u| u != me) {
                continue;
            }
            if let Ok(found) = self.host.read(&e.slot)
                && found != e.after
            {
                out.push(Drift { rule: e.rule.clone(), slot: e.slot.clone(), wanted: e.after.clone(), found });
            }
        }
        out.reverse();
        out
    }

    pub fn ledger(&self) -> io::Result<Ledger> {
        ledger::load(&self.path)
    }
}

fn record_row(rows: &mut Vec<Row>, row_idx: &mut FastMap<String, usize>, name: String, failed: Option<String>) -> usize {
    let at = match row_idx.get(&name) {
        Some(&idx) => idx,
        None => {
            let idx = rows.len();
            row_idx.insert(name.clone(), idx);
            rows.push(Row { rule: name, outcome: Outcome::Changed { settings: 0 } });
            idx
        }
    };
    match (&mut rows[at].outcome, failed) {
        (Outcome::Changed { settings }, None) => *settings += 1,
        (Outcome::Failed { why }, Some(e)) => *why = format!("{why}. {e}"),
        (slot, Some(why)) => *slot = Outcome::Failed { why },
        _ => {}
    }
    at
}

fn unique_slots(changes: &[Change]) -> bool {
    let mut slots: FastSet<&Slot> = FastSet::with_capacity_and_hasher(changes.len(), FastBuildHasher);
    changes.iter().all(|c| slots.insert(&c.slot))
}

#[derive(Debug)]
enum Error {
    Host(HostError),
    Io(io::Error),
    Refused(String),
    OtherUser(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host(e) => fmt::Display::fmt(e, f),
            Self::Io(e) => write!(f, "could not save the undo record: {e}"),
            Self::Refused(s) => write!(f, "Windows kept it at {s}"),
            Self::OtherUser(u) => write!(f, "sign in as {u} to undo this"),
        }
    }
}

impl std::error::Error for Error {}

impl From<HostError> for Error {
    fn from(e: HostError) -> Self {
        Self::Host(e)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

fn per_user(slot: &Slot) -> bool {
    matches!(slot, Slot::App { .. } | Slot::Keeper | Slot::Refresh { .. } | Slot::Registry { hive: Hive::Hkcu, .. })
}

fn whoami() -> &'static str {
    static ME: OnceLock<String> = OnceLock::new();
    ME.get_or_init(|| {
        std::env::var("USERNAME")
            .ok()
            .or_else(|| std::env::var("USER").ok())
            .unwrap_or_else(|| "this user".into())
    })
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
        Slot::Registry { hive: Hive::Hklm, key: format!(r"SOFTWARE\A\{name}").into(), name: "V".into() }
    }

    fn change(host: &SimHost, slot: Slot, want: Value) -> Change {
        Change { now: host.read(&slot).unwrap(), slot, want }
    }

    fn apply_all(host: &mut SimHost, ledger: &Path) {
        let todo = plan(&Pc::example(), host, &Ledger::default());
        let batch: Vec<(&str, &[Change])> =
            todo.items.iter().filter(|i| i.ready()).map(|i| (i.rule.id, i.changes())).collect();
        let mut engine = Engine::new(host, ledger.into());
        engine
            .apply_batch(&batch, |id, got| {
                assert!(matches!(got, Outcome::Changed { .. }), "{id}: {got:?}");
            })
            .unwrap();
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
                    Engine::new(&mut host, tmp.ledger()).without_fsync().undo(Some(&rule)).unwrap();
                    continue;
                }
                let slot = slots[usize::try_from(roll(4)).unwrap()].clone();
                let want = match roll(4) {
                    0 => Value::Absent,
                    n => Value::dword(u32::try_from(n).unwrap()),
                };
                let c = change(&host, slot, want);
                Engine::new(&mut host, tmp.ledger()).without_fsync().apply(&rule, &[c]).unwrap();
            }
            Engine::new(&mut host, tmp.ledger()).without_fsync().undo(None).unwrap();
            assert_eq!(host, start, "round {round}");
        }
    }

    /// The process dies at every possible moment, during apply, apply_batch and undo. The next run
    /// must still be able to put everything back, AND drift() must never resurrect partially undone
    /// settings after a crash mid-undo.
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
        // Exhaustively crash-test disjoint apply_batch + undo(None) and verify drift() after crash.
        let batch_steps = |host: &mut SimHost, ledger: &Path| {
            let c1 = [change(host, key("X1"), Value::dword(1))];
            let c2 = [change(host, key("X2"), Value::dword(2))];
            let c3 = [change(host, key("Old"), Value::dword(3))];
            let mut e = Engine::new(host, ledger.into());
            e.apply_batch(&[("r1", &c1), ("r2", &c2), ("r3", &c3)], |_, _| {}).unwrap();
            e.undo(None).unwrap();
        };
        let mut batch_crashes = 0;
        for at in 0.. {
            let tmp = Temp::new(&format!("crash-batch-{at}"));
            let mut host = start.clone();
            host.crash_in = Some(at);
            let died = catch_unwind(AssertUnwindSafe(|| batch_steps(&mut host, &tmp.ledger()))).is_err();
            host.crash_in = None;
            // Verify Keeper (`drift()`) never flags partially undone rules for resurrection!
            let led = ledger::load(&tmp.ledger()).unwrap();
            let drift = Engine::new(&mut host, tmp.ledger()).drift(&led);
            assert!(
                drift.is_empty(),
                "batch crash at {at} produced spurious drift (Keeper resurrection hazard): {drift:?}"
            );
            for row in Engine::new(&mut host, tmp.ledger()).undo(None).unwrap() {
                assert!(matches!(row.outcome, Outcome::Changed { .. }), "batch crash at {at}: {row:?}");
            }
            assert_eq!(host, start, "batch crash at step {at}");
            if !died {
                break;
            }
            batch_crashes += 1;
        }
        let _ = std::panic::take_hook();
        assert!(crashes > 12, "only {crashes} crash points were tried");
        assert!(batch_crashes > 12, "only {batch_crashes} batch crash points were tried");
    }

    #[test]
    fn torn_wal_tail_is_truncated_so_future_appends_survive() {
        let tmp = Temp::new("torn-wal");
        let mut host = SimHost::default();
        let c1 = change(&host, key("A"), Value::dword(7));
        Engine::new(&mut host, tmp.ledger()).apply("r1", &[c1]).unwrap();
        // Simulate a power cut leaving a truncated line without newline at the end of ledger.wal.
        let mut f = std::fs::OpenOptions::new().append(true).open(ledger::wal_path(&tmp.ledger())).unwrap();
        std::io::Write::write_all(&mut f, b"Sdeadbeef {\"rule\":\"partial").unwrap();
        drop(f);
        // Applying a SECOND rule after the torn tail must truncate the garbage and persist cleanly!
        let c2 = change(&host, key("B"), Value::dword(9));
        Engine::new(&mut host, tmp.ledger()).apply("r2", &[c2]).unwrap();
        let led = ledger::load(&tmp.ledger()).unwrap();
        assert_eq!(led.active().count(), 2, "second apply after torn WAL must be readable");
        Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert_eq!(host.read(&key("A")).unwrap(), Value::Absent);
        assert_eq!(host.read(&key("B")).unwrap(), Value::Absent);
    }

    #[test]
    fn stale_wal_after_snapshot_is_never_replayed() {
        let tmp = Temp::new("stale-wal");
        let mut host = SimHost::default();
        let c1 = change(&host, key("A"), Value::dword(1));
        Engine::new(&mut host, tmp.ledger()).apply("r1", &[c1]).unwrap();
        // Save a copy of the WAL before compaction (simulating crash between rename & unlink).
        let stale_wal = std::fs::read(ledger::wal_path(&tmp.ledger())).unwrap();
        let mut led = ledger::load(&tmp.ledger()).unwrap();
        ledger::save(&tmp.ledger(), &mut led).unwrap();
        // Put the stale WAL back on disk!
        std::fs::write(ledger::wal_path(&tmp.ledger()), &stale_wal).unwrap();
        let reloaded = ledger::load(&tmp.ledger()).unwrap();
        assert_eq!(reloaded.entries.len(), 1, "stale WAL must NOT duplicate compacted entries");
    }

    #[test]
    fn apply_batch_handles_duplicate_slots_within_one_rule_once() {
        let tmp = Temp::new("dup-slot-batch");
        let mut host = SimHost::default();
        let c = [
            Change { slot: key("D"), now: Value::Absent, want: Value::dword(1) },
            Change { slot: key("D"), now: Value::dword(1), want: Value::dword(2) },
        ];
        let mut calls = 0usize;
        Engine::new(&mut host, tmp.ledger())
            .apply_batch(&[("dup", &c)], |id, o| {
                assert_eq!(id, "dup");
                assert!(matches!(o, Outcome::Changed { settings: 2 }), "{o:?}");
                calls += 1;
            })
            .unwrap();
        assert_eq!(calls, 1, "rule with duplicate slots must only execute once");
        assert_eq!(host.read(&key("D")).unwrap(), Value::dword(2));
        Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert_eq!(host.read(&key("D")).unwrap(), Value::Absent);
    }

    #[test]
    fn reapply_rollback_preserves_existing_ledger_entry() {
        let tmp = Temp::new("reapply-rollback");
        let mut host = SimHost::default();
        host.set(key("First"), Value::dword(10));
        let c_ok = [change(&host, key("First"), Value::dword(20))];
        Engine::new(&mut host, tmp.ledger()).apply("multi", &c_ok).unwrap();
        // Windows drifts `First` to 99, while `Second` refuses writes.
        host.set(key("First"), Value::dword(99));
        host.refuse.insert(key("Second"));
        let todo = [
            change(&host, key("First"), Value::dword(20)),
            change(&host, key("Second"), Value::dword(30)),
        ];
        let out = Engine::new(&mut host, tmp.ledger()).apply("multi", &todo).unwrap();
        assert!(matches!(out, Outcome::Failed { .. }));
        // The earlier active entry for `First` must still be active with original before=10!
        let led = ledger::load(&tmp.ledger()).unwrap();
        assert_eq!(led.active().count(), 1);
        assert_eq!(led.entries[0].before, Value::dword(10));
        assert_eq!(host.read(&key("First")).unwrap(), Value::dword(99));
        Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert_eq!(host.read(&key("First")).unwrap(), Value::dword(10));
    }

    #[test]
    fn reapply_rollback_restores_original_new_key_across_wal_reload() {
        let tmp = Temp::new("reapply-newkey-rollback");
        let mut host = SimHost::default();
        let deep = Slot::Registry { hive: Hive::Hklm, key: r"SOFTWARE\Outer\Inner".into(), name: "V".into() };
        // First apply creates `SOFTWARE\Outer\Inner` when `SOFTWARE\Outer` already exists (new_key = Inner).
        host.set(Slot::Registry { hive: Hive::Hklm, key: r"SOFTWARE\Outer".into(), name: "Keep".into() }, Value::dword(1));
        let c1 = [change(&host, deep.clone(), Value::dword(10))];
        Engine::new(&mut host, tmp.ledger()).apply("multi", &c1).unwrap();
        // Now delete both `SOFTWARE\Outer\Inner` and `SOFTWARE\Outer` externally (simulating cleanup),
        // then fail the second slot of a multi-slot reapply so rollback must undo shallower `new_key`.
        host.write(&deep, &Value::Absent).unwrap();
        host.write(
            &Slot::Registry { hive: Hive::Hklm, key: r"SOFTWARE\Outer".into(), name: "Keep".into() },
            &Value::Absent,
        )
        .unwrap();
        host.prune(Hive::Hklm, r"SOFTWARE\Outer\Inner", r"SOFTWARE\Outer").unwrap();
        host.refuse.insert(key("Locked"));
        let c2 = [change(&host, deep.clone(), Value::dword(10)), change(&host, key("Locked"), Value::dword(2))];
        let out = Engine::new(&mut host, tmp.ledger()).apply("multi", &c2).unwrap();
        assert!(matches!(out, Outcome::Failed { .. }));
        // Reloading WAL must preserve the original `new_key` (Inner, NOT Outer) and prune the recreated Outer!
        let led = ledger::load(&tmp.ledger()).unwrap();
        assert_eq!(led.entries[0].new_key.as_deref(), Some(r"SOFTWARE\Outer\Inner"));
        assert!(host.missing_key(&deep).as_deref() == Some(r"SOFTWARE\Outer"));
    }

    #[test]
    fn a_rule_that_fails_halfway_leaves_nothing_behind() {
        let tmp = Temp::new("half");
        let mut host = SimHost::default();
        host.refuse.insert(key("Locked"));
        let start = host.clone();
        let todo = [change(&host, key("Good"), Value::dword(1)), change(&host, key("Locked"), Value::dword(2))];
        let got = Engine::new(&mut host, tmp.ledger()).apply("broken", &todo).unwrap();
        assert!(matches!(got, Outcome::Failed { .. }));
        assert_eq!(host, start);
        assert_eq!(ledger::load(&tmp.ledger()).unwrap().active().count(), 0);
    }

    #[test]
    fn drift_is_seen_and_reapplying_keeps_the_original_undo() {
        let tmp = Temp::new("drift");
        let mut host = SimHost::default();
        host.set(key("Keep"), Value::dword(10));
        let start = host.clone();
        let want = |h: &SimHost| vec![change(h, key("Keep"), Value::dword(20))];
        let w1 = want(&host);
        Engine::new(&mut host, tmp.ledger()).apply("r", &w1).unwrap();
        // Windows update puts a third value in.
        host.set(key("Keep"), Value::dword(30));
        let led = ledger::load(&tmp.ledger()).unwrap();
        assert_eq!(Engine::new(&mut host, tmp.ledger()).drift(&led).len(), 1);
        let w2 = want(&host);
        Engine::new(&mut host, tmp.ledger()).apply("r", &w2).unwrap();
        Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert_eq!(host, start, "undo goes back to 10, not to Windows' 30");
    }

    #[test]
    fn v1_ledgers_still_undo_cleanly() {
        let tmp = Temp::new("v1");
        std::fs::create_dir_all(&tmp.0).unwrap();
        std::fs::write(
            tmp.ledger(),
            r#"{
              "schema_version": 1,
              "entries": [{
                "rule_id": "game-mode",
                "applied_at": "2026-01-01T00:00:00Z",
                "applied_ok": true,
                "rolled_back_at": null,
                "action": {"kind": "registry_set", "hive": "hkcu", "subkey": "Software\\Microsoft\\GameBar", "value_name": "AutoGameModeEnabled", "value": {"type": "dword", "value": 1}},
                "before": {"kind": "registry_present", "value": {"type": "dword", "value": 0}}
              }]
            }"#,
        )
        .unwrap();
        let slot = Slot::Registry {
            hive: Hive::Hkcu,
            key: r"Software\Microsoft\GameBar".into(),
            name: "AutoGameModeEnabled".into(),
        };
        let mut host = SimHost::default();
        host.set(slot.clone(), Value::dword(1));
        Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert_eq!(host.read(&slot).unwrap(), Value::dword(0));
    }

    #[test]
    fn a_second_process_sees_the_lock() {
        let tmp = Temp::new("lock");
        let _held = ledger::lock(&tmp.ledger()).unwrap();
        assert!(ledger::lock(&tmp.ledger()).is_err());
    }

    #[test]
    fn another_users_per_user_change_cannot_be_undone() {
        let tmp = Temp::new("user");
        let slot = Slot::Registry { hive: Hive::Hkcu, key: r"Software\Test".into(), name: "V".into() };
        let mut host = SimHost::default();
        host.set(slot.clone(), Value::dword(1));
        let mut led = Ledger {
            entries: vec![Entry {
                rule: "r".into(),
                at: Timestamp::now(),
                user: Some("someone-else".into()),
                slot: slot.clone(),
                before: Value::dword(0),
                after: Value::dword(1),
                new_key: None,
                stage: Stage::Done,
            }],
            ..Ledger::default()
        };
        ledger::save(&tmp.ledger(), &mut led).unwrap();
        let rows = Engine::new(&mut host, tmp.ledger()).undo(None).unwrap();
        assert!(matches!(&rows[0].outcome, Outcome::Failed { why } if why.contains("someone-else")));
        assert_eq!(host.read(&slot).unwrap(), Value::dword(1));
        // Failed undo must NOT stay stuck in pending_undo or get retried/cleared silently.
        assert_eq!(ledger::load(&tmp.ledger()).unwrap().active().count(), 1);
    }
}
