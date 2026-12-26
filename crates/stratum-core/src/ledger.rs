//! The record of every change, written before the change is made.
//!
//! Uses an atomic snapshot (`ledger.json`) plus an epoch-linked, CRC32-framed append-only
//! write-ahead journal (`ledger.wal`) so individual changes are O(1) disk writes instead of O(N)
//! full-file rewrites, while remaining 100% crash-safe across power loss, torn writes, and stale
//! WAL leftovers, and backward-compatible with v1 and v2 ledgers.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::host::is_within;
use crate::slot::{Slot, Value};
use crate::time::Timestamp;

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
    pub at: Timestamp,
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
    #[inline]
    pub fn active(&self) -> bool {
        self.stage != Stage::Undone
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub schema_version: u32,
    /// Monotonically incremented on every snapshot compaction so a stale `ledger.wal` left behind
    /// after a crash between `rename` and `remove_file` is never replayed on top of a newer
    /// snapshot.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub epoch: u64,
    pub entries: Vec<Entry>,
    /// Entry indices recorded as intending to be undone in the WAL (`X` record) that have not yet
    /// been closed (`C`) or aborted (`F`). Never serialized to `ledger.json`.
    #[serde(skip)]
    pub(crate) pending_undo: Vec<usize>,
    /// Valid byte length of the active `ledger.wal` matching `self.epoch` (used by `Wal::open`
    /// to truncate any torn tail before appending).
    #[serde(skip)]
    pub(crate) wal_valid_len: u64,
    /// Whether `ledger.wal` on disk currently matches `self.epoch`.
    #[serde(skip)]
    pub(crate) wal_matches_epoch: bool,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            schema_version: 2,
            epoch: 0,
            entries: Vec::new(),
            pending_undo: Vec::new(),
            wal_valid_len: 0,
            wal_matches_epoch: false,
        }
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
        self.entries[i].stage = Stage::Undone;
        let mut found_above = None;
        for j in (i + 1)..self.entries.len() {
            if self.entries[j].active() && self.entries[j].slot == self.entries[i].slot {
                found_above = Some(j);
                break;
            }
        }
        if let Some(above) = found_above {
            self.entries[above].before = self.entries[i].before.clone();
        }
        // Another change may still live in a key this one created. It now owns the cleanup.
        let (hive, top) = match (&self.entries[i].slot, &self.entries[i].new_key) {
            (Slot::Registry { hive, .. }, Some(top)) => (*hive, top.clone()),
            _ => return,
        };
        for other in self.entries.iter_mut().filter(|e| e.active()) {
            if let Slot::Registry { hive: h, key, .. } = &other.slot
                && *h == hive
                && is_within(key, &top)
                && other.new_key.as_ref().is_none_or(|k| k.len() > top.len())
            {
                other.new_key = Some(top.clone());
            }
        }
    }

    /// Records the shallower `new_key` if `key` is an ancestor of (or replaces `None` on) entry `i`.
    #[inline]
    pub(crate) fn set_shallower_new_key(&mut self, i: usize, key: String) -> bool {
        if let Some(e) = self.entries.get_mut(i)
            && e.new_key.as_ref().is_none_or(|old| key.len() < old.len())
        {
            e.new_key = Some(key);
            return true;
        }
        false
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

pub(crate) fn wal_path(path: &Path) -> PathBuf {
    path.with_extension("wal")
}

/// Standard IEEE CRC32 for WAL line integrity (zero external dependencies).
const fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC32_TABLE: [u32; 256] = crc32_table();

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xffff_ffff_u32;
    for &b in bytes {
        c = CRC32_TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// Append-only writer for `ledger.wal`.
/// Every WAL starts with `E<crc> <epoch>\n`, followed by framed records `<tag><8-hex-crc> <payload>\n`.
pub(crate) struct Wal {
    file: File,
    buf: Vec<u8>,
    written: u64,
}

impl Wal {
    /// Opens the WAL for `ledger`, excising any torn tail or stale-epoch file before appending.
    pub fn open(path: &Path, ledger: &mut Ledger) -> io::Result<Self> {
        let wp = wal_path(path);
        if let Some(dir) = wp.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut file = OpenOptions::new().create(true).write(true).truncate(false).open(&wp)?;
        let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let mut buf = Vec::with_capacity(512);
        let written = if ledger.wal_matches_epoch {
            if file_len != ledger.wal_valid_len {
                // Excises any torn tail left by a crash so future appends land on a clean boundary.
                file.set_len(ledger.wal_valid_len)?;
                file.sync_all()?;
            }
            file.seek(SeekFrom::End(0))?;
            ledger.wal_valid_len
        } else {
            // Fresh WAL (or stale WAL from a previous snapshot epoch): reset and write epoch header.
            if file_len > 0 {
                file.set_len(0)?;
            }
            file.seek(SeekFrom::Start(0))?;
            let mut tmp = [0u8; 24];
            let ep = fmt_u64(ledger.epoch, &mut tmp);
            frame_into(&mut buf, b'E', ep);
            ledger.wal_matches_epoch = true;
            ledger.wal_valid_len = 0;
            0
        };
        Ok(Self { file, buf, written })
    }

    pub fn push_started(&mut self, entry: &Entry) -> io::Result<()> {
        let payload = serde_json::to_vec(entry)?;
        frame_into(&mut self.buf, b'S', &payload);
        Ok(())
    }

    pub fn push_new_key(&mut self, idx: usize, key: Option<&str>) -> io::Result<()> {
        let mut payload = Vec::with_capacity(key.map_or(8, str::len) + 24);
        write!(payload, "{idx} ")?;
        serde_json::to_writer(&mut payload, &key)?;
        frame_into(&mut self.buf, b'K', &payload);
        Ok(())
    }

    pub fn push_done(&mut self, idx: usize) {
        let mut tmp = [0u8; 24];
        let payload = fmt_u64(idx as u64, &mut tmp);
        frame_into(&mut self.buf, b'D', payload);
    }

    pub fn push_close(&mut self, idx: usize) {
        let mut tmp = [0u8; 24];
        let payload = fmt_u64(idx as u64, &mut tmp);
        frame_into(&mut self.buf, b'C', payload);
    }

    /// Durable intent record written BEFORE restoring entries during `undo`, so a crash halfway
    /// through an undo can never be mistaken for drift and resurrected by `Keeper`.
    pub fn push_undo_intent(&mut self, indices: &[usize]) {
        let mut payload = Vec::with_capacity(indices.len() * 6);
        let mut tmp = [0u8; 24];
        for (pos, &idx) in indices.iter().enumerate() {
            if pos > 0 {
                payload.push(b' ');
            }
            payload.extend_from_slice(fmt_u64(idx as u64, &mut tmp));
        }
        frame_into(&mut self.buf, b'X', &payload);
    }

    /// Clears a single index from pending undo intent when restoring it failed (e.g., `OtherUser`).
    pub fn push_undo_abort(&mut self, idx: usize) {
        let mut tmp = [0u8; 24];
        let payload = fmt_u64(idx as u64, &mut tmp);
        frame_into(&mut self.buf, b'F', payload);
    }

    pub fn flush(&mut self, sync: bool) -> io::Result<()> {
        if !self.buf.is_empty() {
            self.file.write_all(&self.buf)?;
            self.written += self.buf.len() as u64;
            self.buf.clear();
        }
        if sync {
            self.file.sync_all()?;
        }
        Ok(())
    }

    pub fn checkpoint(&self) -> usize {
        self.buf.len()
    }

    pub fn rewind(&mut self, len: usize) {
        self.buf.truncate(len);
    }

    pub fn len(&self) -> u64 {
        self.written + self.buf.len() as u64
    }
}

fn frame_into(buf: &mut Vec<u8>, tag: u8, payload: &[u8]) {
    let sum = crc32(payload);
    buf.push(tag);
    let _ = write!(buf, "{sum:08x} ");
    buf.extend_from_slice(payload);
    buf.push(b'\n');
}

fn fmt_u64(mut n: u64, buf: &mut [u8; 24]) -> &[u8] {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    &buf[i..]
}

#[derive(Deserialize)]
struct VersionOnly {
    schema_version: Option<u64>,
}

/// True when `raw` starts with `{"schema_version":2` followed by a JSON delimiter (not `20`/`200`).
fn is_v2_fast(raw: &[u8]) -> bool {
    const PREFIX: &[u8] = b"{\"schema_version\":2";
    let mut s = raw;
    while let Some(&b) = s.first() {
        if matches!(b, b' ' | b'\n' | b'\r' | b'\t') { s = &s[1..]; } else { break; }
    }
    s.len() > PREFIX.len()
        && &s[..PREFIX.len()] == PREFIX
        && matches!(s[PREFIX.len()], b',' | b'}' | b' ' | b'\n' | b'\r' | b'\t')
}

pub fn load(path: &Path) -> io::Result<Ledger> {
    let mut ledger = match fs::read(path) {
        Ok(raw) => {
            if is_v2_fast(&raw) {
                serde_json::from_slice::<Ledger>(&raw)?
            } else {
                let ver: VersionOnly = serde_json::from_slice(&raw)?;
                match ver.schema_version {
                    Some(2) => serde_json::from_slice::<Ledger>(&raw)?,
                    Some(1) => {
                        let json: serde_json::Value = serde_json::from_slice(&raw)?;
                        v1::import(&json)
                    }
                    _ => return Err(io::Error::other("this ledger was written by a newer version of Stratum")),
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ledger::default(),
        Err(e) => return Err(e),
    };
    replay_wal(path, &mut ledger)?;
    Ok(ledger)
}

fn replay_wal(path: &Path, ledger: &mut Ledger) -> io::Result<()> {
    let file = match File::open(wal_path(path)) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    let mut valid_len = 0u64;
    let mut first = true;

    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        // A valid record must end with `\n` (a missing newline indicates a torn write).
        if !line.ends_with(b"\n") {
            break;
        }
        let mut trimmed = &line[..line.len() - 1];
        if trimmed.ends_with(b"\r") {
            trimmed = &trimmed[..trimmed.len() - 1];
        }
        // Format: <tag:1><crc:8> <payload>
        if trimmed.len() < 11 || trimmed[9] != b' ' {
            break;
        }
        let tag = trimmed[0];
        let Ok(crc_str) = std::str::from_utf8(&trimmed[1..9]) else { break };
        let Ok(want_crc) = u32::from_str_radix(crc_str, 16) else { break };
        let payload = &trimmed[10..];
        if crc32(payload) != want_crc {
            break;
        }

        if first {
            first = false;
            if tag == b'E' {
                let Ok(wal_epoch) = std::str::from_utf8(payload).ok().and_then(|s| s.parse::<u64>().ok()).ok_or(())
                else {
                    break;
                };
                if wal_epoch != ledger.epoch {
                    // Stale WAL from an older snapshot epoch (e.g. crash between rename & unlink).
                    return Ok(());
                }
                ledger.wal_matches_epoch = true;
                valid_len += n as u64;
                continue;
            }
            // Legacy un-epoched WAL only valid against epoch 0.
            if ledger.epoch != 0 {
                return Ok(());
            }
            ledger.wal_matches_epoch = true;
        }

        match tag {
            b'S' => {
                if let Ok(entry) = serde_json::from_slice::<Entry>(payload) {
                    ledger.entries.push(entry);
                } else {
                    break;
                }
            }
            b'K' => {
                let Ok(text) = std::str::from_utf8(payload) else { break };
                let Some((idx_s, key_json)) = text.split_once(' ') else { break };
                let Ok(idx) = idx_s.parse::<usize>() else { break };
                if let Ok(key_opt) = serde_json::from_str::<Option<String>>(key_json) {
                    if let Some(e) = ledger.entries.get_mut(idx) {
                        // Unconditionally assign so Reapply rollbacks restore the exact prior `new_key`.
                        e.new_key = key_opt;
                    }
                } else {
                    break;
                }
            }
            b'D' => {
                let Ok(idx) = std::str::from_utf8(payload).ok().and_then(|s| s.parse::<usize>().ok()).ok_or(()) else {
                    break;
                };
                if let Some(e) = ledger.entries.get_mut(idx)
                    && e.stage == Stage::Started
                {
                    e.stage = Stage::Done;
                }
            }
            b'C' => {
                let Ok(idx) = std::str::from_utf8(payload).ok().and_then(|s| s.parse::<usize>().ok()).ok_or(()) else {
                    break;
                };
                if idx < ledger.entries.len() && ledger.entries[idx].active() {
                    ledger.close(idx);
                }
                ledger.pending_undo.retain(|&x| x != idx);
            }
            b'X' => {
                let Ok(text) = std::str::from_utf8(payload) else { break };
                let mut parsed = Vec::new();
                let mut ok = true;
                for tok in text.split_ascii_whitespace() {
                    match tok.parse::<usize>() {
                        Ok(idx) => parsed.push(idx),
                        Err(_) => {
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok {
                    break;
                }
                for idx in parsed {
                    if idx < ledger.entries.len()
                        && ledger.entries[idx].active()
                        && !ledger.pending_undo.contains(&idx)
                    {
                        ledger.pending_undo.push(idx);
                    }
                }
            }
            b'F' => {
                let Ok(idx) = std::str::from_utf8(payload).ok().and_then(|s| s.parse::<usize>().ok()).ok_or(()) else {
                    break;
                };
                ledger.pending_undo.retain(|&x| x != idx);
            }
            _ => break,
        }
        valid_len += n as u64;
    }
    ledger.wal_valid_len = valid_len;
    Ok(())
}

/// Replaces the ledger in one atomic step, bumping its epoch so any stale WAL left behind on a
/// crash between `rename` and `remove_file` can never be replayed.
pub fn save(path: &Path, ledger: &mut Ledger) -> io::Result<()> {
    save_inner(path, ledger, true)
}

pub(crate) fn save_inner(path: &Path, ledger: &mut Ledger, sync: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let prev_epoch = ledger.epoch;
    let next_epoch = prev_epoch.wrapping_add(1).max(1);
    ledger.epoch = next_epoch;
    let tmp = path.with_extension("tmp");
    let write_res = (|| -> io::Result<()> {
        let file = File::create(&tmp)?;
        let mut writer = BufWriter::with_capacity(16 * 1024, file);
        serde_json::to_writer(&mut writer, &*ledger)?;
        let file = writer.into_inner().map_err(io::IntoInnerError::into_error)?;
        if sync {
            file.sync_all()?;
        }
        fs::rename(&tmp, path)
    })();
    if let Err(e) = write_res {
        ledger.epoch = prev_epoch;
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    ledger.wal_matches_epoch = false;
    ledger.wal_valid_len = 0;
    let _ = fs::remove_file(wal_path(path));
    Ok(())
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
    use crate::slot::{Hive, REG_EXPAND_SZ, Slot, Value};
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
            "qword" => Value::qword(inner.as_u64()?),
            "string" => Value::string(inner.as_str()?),
            "expand_string" => match Value::string(inner.as_str()?) {
                Value::Raw { bytes, .. } => Value::Raw { ty: REG_EXPAND_SZ, bytes },
                other => other,
            },
            "binary" => Value::Raw { ty: 3, bytes: serde_json::from_value::<Vec<u8>>(inner.clone()).ok()?.into() },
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
                let slot = Slot::Registry {
                    hive,
                    key: text(&action["subkey"])?.into(),
                    name: text(&action["value_name"])?.into(),
                };
                let old = match before["kind"].as_str()? {
                    "registry_present" => reg(&before["value"])?,
                    _ => Value::Absent,
                };
                (slot, old, reg(&action["value"])?)
            }
            "service_start" => (
                Slot::Service { name: text(&action["service_name"])?.into() },
                start(&before["mode"])?,
                start(&action["start_mode"])?,
            ),
            // 0.1 always wrote to whichever plan was active and did not say which one that was.
            "power_cfg_value" => (
                Slot::Power {
                    scheme: "".into(),
                    subgroup: text(&action["subgroup_guid"])?.into(),
                    setting: text(&action["setting_guid"])?.into(),
                },
                number(&before["ac"])?,
                number(&action["ac_value"])?,
            ),
            "scheduled_task_state" => (
                Slot::Task { path: text(&action["task_path"])?.into() },
                Value::Bool { on: before["enabled"].as_bool()? },
                Value::Bool { on: action["enabled"].as_bool()? },
            ),
            "bcd_edit" => (
                Slot::Boot { entry: "{current}".into(), element: text(&action["element"])?.into() },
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn fast_v2_check_rejects_v20_and_v200() {
        assert!(is_v2_fast(br#"{"schema_version":2,"entries":[]}"#));
        assert!(is_v2_fast(br#"{"schema_version":2 }"#));
        assert!(!is_v2_fast(br#"{"schema_version":20,"entries":[]}"#));
        assert!(!is_v2_fast(br#"{"schema_version":200,"entries":[]}"#));
        assert!(!is_v2_fast(br#"{"schema_version":1,"entries":[]}"#));
    }
}
