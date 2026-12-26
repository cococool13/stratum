//! What the page gets to see: everything already worked out and put into words.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::Serialize;
use stratum_core::catalog::{self, Myth, Verdict};
use stratum_core::checks::{Check, checks};
use stratum_core::host::ReadCache;
use stratum_core::image::Second;
use stratum_core::time::Timestamp;
use stratum_core::{Engine, Goal, Host, Pc, REAL, Risk, State, Takes, bios, focus, gpu, image, plan};

/// One setting: its exact name, and what it goes from and to.
type Line = (String, String, String);

#[derive(Serialize)]
pub struct Row {
    id: &'static str,
    goal: Goal,
    title: &'static str,
    why: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cost: Option<&'static str>,
    recommended: bool,
    risk: Risk,
    takes: Takes,
    /// When it works, and who says so.
    notes: [&'static str; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
    /// `on`, `off`, `already` for a PC that came this way, or `no` when it doesn't fit.
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked: Option<String>,
    lines: Vec<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<Timestamp>,
    /// Windows or another program changed it back.
    back: bool,
}

#[derive(Serialize)]
struct Group {
    id: Goal,
    title: &'static str,
    about: &'static str,
}

#[derive(Serialize)]
struct Wrong {
    claim: &'static str,
    verdict: &'static str,
    truth: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Look {
    /// False for the example PC.
    real: bool,
    admin: bool,
    pc: Pc,
    groups: Vec<Group>,
    rows: Vec<Row>,
    checks: Vec<Check>,
    myths: Vec<Wrong>,
    /// Why the BIOS can't be changed from here.
    #[serde(skip_serializing_if = "Option::is_none")]
    bios_blocked: Option<String>,
    bios_changed: Vec<bios::Changed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    focus_blocked: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu_page: Option<&'static str>,
    iso_page: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    iso: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    second: Option<Second>,
}

pub fn look(pc: &Pc, host: &mut dyn Host, path: &Path) -> Result<Look, String> {
    let mut cached = ReadCache::new(host);
    let engine = Engine::new(&mut cached, path.into());
    let led = engine.ledger().map_err(|e| format!("Couldn't read the undo record: {e}"))?;
    let drift: BTreeSet<String> = engine.drift(&led).into_iter().map(|d| d.rule).collect();
    // Single O(N) pass indexing active entries by rule instead of scanning the full ledger per rule.
    let mut by_rule: HashMap<&str, Vec<&stratum_core::ledger::Entry>> = HashMap::new();
    for (_, e) in led.active() {
        by_rule.entry(e.rule.as_str()).or_default().push(e);
    }
    let rows = plan(pc, &cached, &led)
        .items
        .into_iter()
        .map(|item| {
            let r = item.rule;
            let mine = by_rule.get(r.id).map(Vec::as_slice).unwrap_or(&[]);
            let back = drift.contains(r.id);
            let (state, blocked) = match (&item.state, item.instead) {
                _ if item.on => ("on", None),
                (State::Set, _) => ("already", None),
                (State::No { why }, _) => ("no", Some(why.clone())),
                (_, Some(other)) => ("no", Some(format!("“{other}” decides this setting. Switch that off first"))),
                _ => ("off", None),
            };
            let lines = if mine.is_empty() {
                let show =
                    |c: &stratum_core::Change| (c.slot.to_string(), c.slot.describe(&c.now), c.slot.describe(&c.want));
                item.changes().iter().map(show).collect()
            } else {
                mine.iter()
                    .map(|e| (e.slot.to_string(), e.slot.describe(&e.before), e.slot.describe(&e.after)))
                    .collect()
            };
            Row {
                id: r.id,
                goal: r.goal,
                title: r.title,
                why: r.why,
                cost: r.cost,
                recommended: r.recommended,
                risk: r.risk,
                takes: r.takes,
                notes: [r.takes.label(), r.basis.label()],
                source: r.source,
                state,
                blocked,
                lines,
                at: mine.first().map(|e| e.at),
                back,
            }
        })
        .collect();
    Ok(Look {
        real: REAL,
        admin: pc.admin,
        pc: pc.clone(),
        groups: Goal::ALL.map(|id| Group { id, title: id.title(), about: id.about() }).into(),
        rows,
        checks: checks(pc),
        myths: catalog::myths().iter().map(wrong).collect(),
        bios_blocked: bios::blocked(pc),
        bios_changed: bios::changed(),
        focus_blocked: focus::spare(pc).err(),
        gpu_page: gpu::download(pc),
        iso_page: image::DOWNLOAD,
        iso: if REAL { image::newest_iso() } else { image::pick("", "iso") },
        second: if REAL { Second::find() } else { None },
    })
}

fn wrong(m: &'static Myth) -> Wrong {
    let verdict = match m.verdict {
        Verdict::Harmful => "Makes things worse",
        Verdict::NoEffect => "Does nothing",
        Verdict::Depends => "Depends on the PC",
    };
    Wrong { claim: m.claim, verdict, truth: m.truth, source: m.source }
}
