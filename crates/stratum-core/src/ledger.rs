//! The record of every change, written before the change is made.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::host::is_within;
use crate::slot::{Slot, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Recorded, and maybe written. A crash can leave an entry here.
    Started,
    Done,
    Undone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub rule: String,
    pub at: DateTime<Utc>,
    /// The Windows account that made a per-user change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    pub slot: Slot,
    pub before: Value,
    pub after: Value,
    /// The highest registry key this change had to create, removed again on undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_key: Option<String>,
    pub stage: Stage,
}

impl Entry {
    pub fn active(&self) -> bool {
        self.stage != Stage::Undone
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub schema_version: u32,
    pub entries: Vec<Entry>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self { schema_version: 2, entries: Vec::new() }
    }
}

impl Ledger {
    /// True when no later change sits on the same setting, so undoing entry `i` has to write.
    pub fn is_on_top(&self, i: usize) -> bool {
        !self.entries[i + 1..].iter().any(|e| e.active() && e.slot == self.entries[i].slot)
    }

    /// Takes entry `i` out of the chain. A later change on the same setting inherits the older
    /// value to go back to.
    pub fn close(&mut self, i: usize) {
        let gone = self.entries[i].clone();
        self.entries[i].stage = Stage::Undone;
        if let Some(above) = self.entries[i + 1..].iter_mut().find(|e| e.active() && e.slot == gone.slot) {
            above.before = gone.before;
        }
        // Another change may still live in a key this one created. It now owns the cleanup.
        let (Some(top), Slot::Registry { hive, .. }) = (&gone.new_key, &gone.slot) else {
            return;
        };
        for other in self.entries.iter_mut().filter(|e| e.active()) {
            if let Slot::Registry { hive: h, key, .. } = &other.slot
                && h == hive
                && is_within(key, top)
                && other.new_key.as_ref().is_none_or(|k| k.len() > top.len())
            {
                other.new_key = Some(top.clone());
            }
        }
    }

    pub fn active(&self) -> impl DoubleEndedIterator<Item = (usize, &Entry)> {
        self.entries.iter().enumerate().filter(|(_, e)| e.active())
    }
}

/// Where the ledger lives. Program Files can only be written by administrators, so nothing without
/// those rights can plant an entry for a later undo to write back.
pub fn default_path() -> PathBuf {
    home().join("ledger.json")
}

/// The folder for everything Stratum has to be able to trust later.
pub fn home() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("ProgramFiles").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")));
    base.unwrap_or_else(std::env::temp_dir).join("Stratum")
}

pub fn load(path: &Path) -> io::Result<Ledger> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Ledger::default()),
        Err(e) => return Err(e),
    };
    let json: serde_json::Value = serde_json::from_str(&raw)?;
    match json["schema_version"].as_u64() {
        Some(2) => Ok(serde_json::from_value(json)?),
        Some(1) => Ok(v1::import(&json)),
        _ => Err(io::Error::other("this ledger was written by a newer version of Stratum")),
    }
}

/// Replaces the ledger in one step, after the new copy has reached the disk.
pub fn save(path: &Path, ledger: &Ledger) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(serde_json::to_string_pretty(ledger)?.as_bytes())?;
    if !cfg!(test) {
        file.sync_all()?;
    }
    drop(file);
    fs::rename(&tmp, path)
}

/// Held while changes are being made, so the app and the command line cannot interleave.
pub fn lock(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path.with_extension("lock"))?;
    file.try_lock().map_err(|_| io::Error::other("another Stratum window is making changes right now"))?;
    Ok(file)
}

/// Ledgers from 0.1. Device, affinity and app entries never recorded what was there before, so
/// they cannot be put back and are left out.
mod v1 {
    use super::{Entry, Ledger, Stage};
    use crate::slot::{Hive, REG_EXPAND_SZ, REG_QWORD, Slot, Value};
    use serde_json::Value as Json;

    pub fn import(json: &Json) -> Ledger {
        let entries = json["entries"].as_array().into_iter().flatten().filter_map(entry).collect();
        Ledger { entries, ..Ledger::default() }
    }

    fn text(j: &Json) -> Option<String> {
        j.as_str().map(str::to_string)
    }

    fn number(j: &Json) -> Option<Value> {
        Some(Value::number(u32::try_from(j.as_u64()?).ok()?))
    }

    fn reg(v: &Json) -> Option<Value> {
        let inner = &v["value"];
        Some(match v["type"].as_str()? {
            "dword" => Value::dword(u32::try_from(inner.as_u64()?).ok()?),
            "qword" => Value::Raw { ty: REG_QWORD, bytes: inner.as_u64()?.to_le_bytes().to_vec() },
            "string" => Value::string(inner.as_str()?),
            "expand_string" => match Value::string(inner.as_str()?) {
                Value::Raw { bytes, .. } => Value::Raw { ty: REG_EXPAND_SZ, bytes },
                other => other,
            },
            "binary" => Value::Raw { ty: 3, bytes: serde_json::from_value(inner.clone()).ok()? },
            "delete" => Value::Absent,
            _ => return None,
        })
    }

    fn start(mode: &Json) -> Option<Value> {
        let modes = ["boot", "system", "automatic", "manual", "disabled"];
        Some(Value::number(u32::try_from(modes.iter().position(|m| *m == mode)?).ok()?))
    }

    fn boot(v: &Json) -> Value {
        v.as_str().map_or(Value::Absent, |s| {
            let text = match s.to_ascii_lowercase().as_str() {
                "yes" | "true" | "on" | "1" => "yes".into(),
                "no" | "false" | "off" | "0" => "no".into(),
                other => other.into(),
            };
            Value::Text { text }
        })
    }

    fn entry(e: &Json) -> Option<Entry> {
        let (action, before) = (&e["action"], &e["before"]);
        if !e["rolled_back_at"].is_null() || e["applied_ok"] != true {
            return None;
        }
        let (slot, before, after) = match action["kind"].as_str()? {
            "registry_set" => {
                let hive = if action["hive"] == "hklm" { Hive::Hklm } else { Hive::Hkcu };
                let slot = Slot::Registry { hive, key: text(&action["subkey"])?, name: text(&action["value_name"])? };
                let old = match before["kind"].as_str()? {
                    "registry_present" => reg(&before["value"])?,
                    _ => Value::Absent,
                };
                (slot, old, reg(&action["value"])?)
            }
            "service_start" => (
                Slot::Service { name: text(&action["service_name"])? },
                start(&before["mode"])?,
                start(&action["start_mode"])?,
            ),
            // 0.1 always wrote to whichever plan was active and did not say which one that was.
            "power_cfg_value" => (
                Slot::Power {
                    scheme: String::new(),
                    subgroup: text(&action["subgroup_guid"])?,
                    setting: text(&action["setting_guid"])?,
                },
                number(&before["ac"])?,
                number(&action["ac_value"])?,
            ),
            "scheduled_task_state" => (
                Slot::Task { path: text(&action["task_path"])? },
                Value::Bool { on: before["enabled"].as_bool()? },
                Value::Bool { on: action["enabled"].as_bool()? },
            ),
            "bcd_edit" => (
                Slot::Boot { entry: "{current}".into(), element: text(&action["element"])? },
                boot(&before["value"]),
                boot(&action["value"]),
            ),
            _ => return None,
        };
        Some(Entry {
            rule: text(&e["rule_id"])?,
            at: serde_json::from_value(e["applied_at"].clone()).ok()?,
            user: None,
            slot,
            before,
            after,
            new_key: None,
            stage: Stage::Done,
        })
    }
}
