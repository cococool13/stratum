//! Reads and changes BIOS settings from Windows, and points to the right menu when that isn't
//! possible.
//!
//! Boards with an AMI BIOS can be changed with AMI's own tool, SCEWIN. It isn't ours to share, but
//! MSI Center installs it. It writes every setting to a text file and reads changes back from one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ledger::home;
use crate::pc::Pc;
use crate::time::Timestamp;

/// A setting people have to look for themselves, and where board makers put it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    MemoryProfile,
    Rebar,
    SecureBoot,
}

impl Place {
    /// A sentence saying where it is on this board.
    pub fn path(self, maker: &str) -> String {
        let maker = maker.to_ascii_lowercase();
        let is = |name: &str| maker.contains(name);
        let (board, path) = match self {
            _ if is("asus") => (
                "an ASUS",
                match self {
                    Self::MemoryProfile => "Ai Tweaker > Ai Overclock Tuner",
                    Self::Rebar => "the ReSize BAR button at the top of Advanced Mode",
                    Self::SecureBoot => "Boot > Secure Boot > OS Type, set to Windows UEFI Mode",
                },
            ),
            _ if is("micro-star") || is("msi") => (
                "an MSI",
                match self {
                    Self::MemoryProfile => "the XMP or EXPO switch at the top of the first screen",
                    Self::Rebar => "Settings > Advanced > PCI Subsystem Settings",
                    Self::SecureBoot => "Settings > Security > Secure Boot",
                },
            ),
            _ if is("gigabyte") => (
                "a Gigabyte",
                match self {
                    Self::MemoryProfile => "Tweaker > XMP/EXPO Profile",
                    Self::Rebar => "Settings > IO Ports",
                    Self::SecureBoot => "Boot > Secure Boot",
                },
            ),
            _ if is("asrock") => (
                "an ASRock",
                match self {
                    Self::MemoryProfile => "OC Tweaker > DRAM Profile Configuration",
                    Self::Rebar => "Advanced > PCI Configuration",
                    Self::SecureBoot => "Security > Secure Boot",
                },
            ),
            _ => return "The menu's name depends on the maker of your PC.".into(),
        };
        format!("On {board} board it's usually under {path}.")
    }
}

/// Restarts straight into the BIOS menu.
pub fn restart_into() -> Result<(), String> {
    #[cfg(windows)]
    return crate::win::output("shutdown.exe", &["/r", "/fw", "/t", "0"]).map(|_| ()).map_err(|e| {
        format!("This PC can't restart into its BIOS by itself ({e}). Press Delete or F2 while it starts")
    });
    #[cfg(not(windows))]
    Err("Restarting into the BIOS needs Windows".into())
}

/// One setting from the BIOS menus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Question {
    /// Name, token and offset together. The name alone can appear several times.
    pub key: String,
    pub name: String,
    pub help: String,
    pub options: Vec<Choice>,
    /// The chosen option's code.
    pub now: String,
    #[serde(skip)]
    span: std::ops::Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub code: String,
    pub label: String,
}

impl Question {
    fn label<'a>(&'a self, code: &'a str) -> &'a str {
        self.options.iter().find(|o| o.code == code).map_or(code, |o| &o.label)
    }
}

/// `[01]Enabled` with an optional star in front: whether it's chosen, the code and the label.
#[inline]
fn option(line: &str) -> Option<(bool, &str, &str)> {
    let body = line.trim_start();
    let body = match body.strip_prefix("Options") {
        Some(rest) => rest.split_once('=')?.1.trim_start(),
        None => body,
    };
    let (star, body) = body.strip_prefix('*').map_or((false, body), |b| (true, b));
    let (code, label) = body.strip_prefix('[')?.split_once(']')?;
    let label = match label.find("//") {
        Some(pos) => label[..pos].trim(),
        None => label.trim(),
    };
    Some((star, code, label))
}

#[inline]
fn field_val(line: &str) -> Option<&str> {
    let (_, rhs) = line.split_once('=')?;
    let rhs = match rhs.find("//") {
        Some(pos) => &rhs[..pos],
        None => rhs,
    };
    Some(rhs.trim())
}

/// Single-pass parser for every setting with a list of options. Numbers and text fields are left alone.
/// Records exact byte spans in `script` so [`script()`] never has to rescan or collect all lines.
pub fn parse(script: &str) -> Vec<Question> {
    let mut out = Vec::with_capacity(script.len() / 256);
    let mut in_block = false;
    let mut start = 0usize;
    let mut name: Option<&str> = None;
    let mut help: &str = "";
    let mut token: &str = "";
    let mut offset: &str = "";
    let mut options: Vec<Choice> = Vec::new();
    let mut now: Option<String> = None;

    let flush = |out: &mut Vec<Question>,
                 name: &mut Option<&str>,
                 help: &mut &str,
                 token: &mut &str,
                 offset: &mut &str,
                 options: &mut Vec<Choice>,
                 now: &mut Option<String>,
                 start: usize,
                 end: usize| {
        if let (Some(n), Some(cur)) = (name.take(), now.take()) {
            let mut key = String::with_capacity(n.len() + token.len() + offset.len() + 2);
            key.push_str(n);
            key.push('|');
            key.push_str(token);
            key.push('|');
            key.push_str(offset);
            out.push(Question {
                key,
                name: n.into(),
                help: (*help).into(),
                options: std::mem::take(options),
                now: cur,
                span: start..end,
            });
        } else {
            options.clear();
        }
        *help = "";
        *token = "";
        *offset = "";
    };

    let bytes = script.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let line_start = pos;
        let nl = bytes[pos..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |d| pos + d);
        let line_end = if nl > pos && bytes[nl - 1] == b'\r' { nl - 1 } else { nl };
        let line = &script[line_start..line_end];
        let next_pos = if nl < bytes.len() { nl + 1 } else { bytes.len() };

        if line.starts_with("Setup Question") {
            if in_block {
                flush(&mut out, &mut name, &mut help, &mut token, &mut offset, &mut options, &mut now, start, line_start);
            }
            in_block = true;
            start = line_start;
            name = field_val(line);
        } else if in_block {
            if line.starts_with("Help String") {
                if help.is_empty()
                    && let Some(v) = field_val(line)
                {
                    help = v;
                }
            } else if line.starts_with("Token") {
                if token.is_empty()
                    && let Some(v) = field_val(line)
                {
                    token = v;
                }
            } else if line.starts_with("Offset") {
                if offset.is_empty()
                    && let Some(v) = field_val(line)
                {
                    offset = v;
                }
            } else if !line.starts_with("BIOS Default")
                && let Some((star, code, label)) = option(line)
            {
                options.push(Choice { code: code.into(), label: label.into() });
                if star {
                    now = Some(code.into());
                }
            }
        }
        pos = next_pos;
    }
    if in_block {
        flush(&mut out, &mut name, &mut help, &mut token, &mut offset, &mut options, &mut now, start, bytes.len());
    }
    out
}

/// One setting to change, by [`Question::key`] and option code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub key: String,
    pub code: String,
}

/// Byte offset of the first line starting with `"Setup Question"` (never copies skipped numeric/text
/// `Setup Question` blocks into the header of a change script).
fn first_question_offset(all: &str) -> usize {
    let bytes = all.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        if all[pos..].starts_with("Setup Question") {
            return pos;
        }
        match bytes[pos..].iter().position(|&b| b == b'\n') {
            Some(d) => pos += d + 1,
            None => break,
        }
    }
    0
}

/// A script with only the settings that change, so nothing else can be written by accident.
/// Slices `all` directly via each [`Question`]'s byte span with zero full-file line collection.
pub fn script(all: &str, questions: &[Question], edits: &[Edit]) -> Result<String, String> {
    let header_end = first_question_offset(all);
    // Avoid allocating a 1,000-entry HashMap for typical 1–8 BIOS edits; preserve first-match order.
    let by_key: Option<HashMap<&str, &Question>> = if edits.len() > 8 {
        let mut m = HashMap::with_capacity(questions.len());
        for q in questions {
            m.entry(q.key.as_str()).or_insert(q);
        }
        Some(m)
    } else {
        None
    };
    let mut out = String::with_capacity(header_end + 64 + edits.len() * 320);
    for l in all[..header_end].lines() {
        out.push_str(l);
        out.push_str("\r\n");
    }
    for e in edits {
        let found = match &by_key {
            Some(m) => m.get(e.key.as_str()).copied(),
            None => questions.iter().find(|q| q.key == e.key),
        };
        let q = found
            .filter(|q| q.options.iter().any(|o| o.code == e.code))
            .ok_or("This BIOS no longer offers that option")?;
        for line in all[q.span.clone()].lines() {
            match option(line) {
                Some((_, code, _)) if !line.starts_with("BIOS Default") => {
                    if let Some(pos) = line.find("*[") {
                        if code == e.code {
                            out.push_str(line);
                        } else {
                            out.push_str(&line[..pos]);
                            out.push_str(&line[pos + 1..]);
                        }
                    } else if code == e.code
                        && let Some(pos) = line.find('[')
                    {
                        out.push_str(&line[..pos]);
                        out.push('*');
                        out.push_str(&line[pos..]);
                    } else {
                        out.push_str(line);
                    }
                }
                _ => out.push_str(line),
            }
            out.push_str("\r\n");
        }
    }
    Ok(out)
}

/// A change worth making, whatever the board calls it.
struct Knob {
    id: &'static str,
    title: &'static str,
    why: &'static str,
    cost: Option<&'static str>,
    recommended: bool,
    /// Names a board may use for each setting, and the options that count, best first.
    sets: &'static [(&'static [&'static str], &'static [&'static str])],
}

const ON: &[&str] = &["Enabled", "Auto"];
const OFF: &[&str] = &["Disabled"];

const KNOBS: &[Knob] = &[
    Knob {
        id: "rebar",
        title: "Let the processor use all graphics memory",
        why: "Turns on Above 4G Decoding and Resizable BAR. Many games gain a few percent.",
        cost: None,
        recommended: true,
        sets: &[
            (&["Above 4G Decoding", "Above 4G memory/Crypto Currency mining", "Above 4G Memory"], ON),
            (&["Re-Size BAR Support", "Resizable BAR Support", "Resizable BAR", "Re-Size BAR"], ON),
        ],
    },
    Knob {
        id: "usb-handoff",
        title: "Hand USB over to Windows",
        why: "Windows drives the USB ports itself, without the BIOS stepping in between.",
        cost: None,
        recommended: true,
        sets: &[(&["XHCI Hand-off"], ON)],
    },
    Knob {
        id: "pcie-awake",
        title: "Keep PCI Express links awake",
        why: "Stops the links to the graphics card and SSD from sleeping, below Windows.",
        cost: Some("Uses a little more power at idle. Stratum's Windows setting for this is enough for most PCs."),
        recommended: false,
        sets: &[(&["Native ASPM", "PCIE Native Power Management", "PCI Express Native Power Management"], OFF)],
    },
    Knob {
        id: "memory-awake",
        title: "Keep memory awake",
        why: "Memory stops napping between uses, which shaves a little off each wait.",
        cost: Some("Memory runs warmer. If it was only just stable, it can start to crash."),
        recommended: false,
        sets: &[(&["Power Down Enable", "Memory Power Down", "Power Down Mode"], OFF)],
    },
    Knob {
        id: "cores-awake",
        title: "Never let processor cores sleep",
        why: "Turns off C-states, so no core has to wake up first.",
        cost: Some("Much more heat and power at idle, and usually a lower top speed."),
        recommended: false,
        sets: &[(&["Global C-state Control", "CPU C-states", "CPU C-State", "Intel C-State"], OFF)],
    },
];

/// A [`Knob`] on this board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Advice {
    pub id: &'static str,
    pub title: &'static str,
    pub why: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<&'static str>,
    pub recommended: bool,
    /// What would change. Empty when the board already works this way.
    pub edits: Vec<Edit>,
}

/// O(Q) single-pass advice builder across all knobs, preserving exact `KNOBS -> sets` ordering
/// (so e.g. `Above 4G Decoding` always precedes `Re-Size BAR Support` regardless of BIOS file order).
pub fn advise(questions: &[Question]) -> Vec<Advice> {
    // Bitmask of valid ASCII first-byte lowercase letters across all KNOBS names for O(1) rejection
    // of 90%+ unrelated BIOS settings without scanning all knob name lists.
    // Letters: a(Above), r(Re-Size/Resizable), x(XHCI), n(Native), p(PCI/Power), m(Memory), g(Global), c(CPU), i(Intel).
    const FIRST_MASK: u32 = 1u32
        | (1 << (b'r' - b'a'))
        | (1 << (b'x' - b'a'))
        | (1 << (b'n' - b'a'))
        | (1 << (b'p' - b'a'))
        | (1 << (b'm' - b'a'))
        | (1 << (b'g' - b'a'))
        | (1 << (b'c' - b'a'))
        | (1 << (b'i' - b'a'));

    let mut found = [false; KNOBS.len()];
    let mut set_edits: [Vec<Vec<Edit>>; KNOBS.len()] =
        std::array::from_fn(|ki| vec![Vec::new(); KNOBS[ki].sets.len()]);

    for q in questions {
        let Some(&b0) = q.name.as_bytes().first() else { continue };
        let lc = b0.to_ascii_lowercase();
        if !lc.is_ascii_lowercase() || (FIRST_MASK & (1u32 << (lc - b'a'))) == 0 {
            continue;
        }
        for (ki, k) in KNOBS.iter().enumerate() {
            for (si, (names, wants)) in k.sets.iter().enumerate() {
                if !names.iter().any(|n| q.name.eq_ignore_ascii_case(n)) {
                    continue;
                }
                let mut best: Option<&str> = None;
                let mut already = false;
                for w in *wants {
                    if let Some(opt) = q.options.iter().find(|o| o.label.eq_ignore_ascii_case(w)) {
                        if best.is_none() {
                            best = Some(opt.code.as_str());
                        }
                        if opt.code == q.now {
                            already = true;
                        }
                    }
                }
                if let Some(code) = best {
                    found[ki] = true;
                    if !already {
                        set_edits[ki][si].push(Edit { key: q.key.clone(), code: code.into() });
                    }
                }
            }
        }
    }

    let mut out = Vec::with_capacity(KNOBS.len());
    for (ki, k) in KNOBS.iter().enumerate() {
        if found[ki] {
            let Knob { id, title, why, cost, recommended, .. } = *k;
            let edits = set_edits[ki].iter_mut().flat_map(std::mem::take).collect();
            out.push(Advice { id, title, why, cost, recommended, edits });
        }
    }
    out
}

/// A setting Stratum changed, and the option to go back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub at: Timestamp,
    pub name: String,
    pub before: String,
    pub after: String,
    pub back: Edit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bios {
    pub advice: Vec<Advice>,
    pub questions: Vec<Question>,
    pub changed: Vec<Changed>,
}

fn record() -> PathBuf {
    if crate::REAL { home() } else { std::env::temp_dir().join("stratum-example") }.join("bios.json")
}

pub fn changed() -> Vec<Changed> {
    std::fs::read(record()).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}

/// AMI's tool, or a stand-in for tests.
trait Tool {
    fn export(&mut self) -> Result<String, String>;
    fn import(&mut self, script: &str) -> Result<(), String>;
}

fn look(tool: &mut dyn Tool) -> Result<(String, Vec<Question>), String> {
    let all = tool.export()?;
    let questions = parse(&all);
    if questions.is_empty() {
        return Err(
            "The BIOS didn't share its settings. On ASUS boards, turn on Tool > Publish HII Resources first".into()
        );
    }
    Ok((all, questions))
}

/// Writes the edits, reads the BIOS again and reports what really changed.
fn write(tool: &mut dyn Tool, edits: &[Edit], step: &mut dyn FnMut(&str)) -> Result<Vec<Changed>, String> {
    step("Reading the BIOS");
    let (all, before) = look(tool)?;
    // Preserve first-match precedence consistently with `script()`.
    let mut before_map: HashMap<&str, &Question> = HashMap::with_capacity(before.len());
    for q in &before {
        before_map.entry(q.key.as_str()).or_insert(q);
    }
    let edits: Vec<Edit> = edits
        .iter()
        .filter(|e| !before_map.get(e.key.as_str()).is_some_and(|q| q.now == e.code))
        .cloned()
        .collect();
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    let script = script(&all, &before, &edits)?;
    step("Saving a full copy of the settings");
    let copies = record().with_file_name("bios");
    std::fs::create_dir_all(&copies).map_err(|e| e.to_string())?;
    let name = format!("{}.txt", Timestamp::now().format_file_stamp());
    std::fs::write(copies.join(name), &all).map_err(|e| e.to_string())?;
    step("Writing to the BIOS");
    let said = tool.import(&script);
    step("Reading it back");
    let (_, after) = look(tool)?;
    let mut after_map: HashMap<&str, &Question> = HashMap::with_capacity(after.len());
    for q in &after {
        after_map.entry(q.key.as_str()).or_insert(q);
    }
    let mut done = Vec::new();
    for e in &edits {
        let (Some(old), Some(new)) = (before_map.get(e.key.as_str()), after_map.get(e.key.as_str())) else {
            continue;
        };
        if new.now == e.code {
            done.push(Changed {
                at: Timestamp::now(),
                name: old.name.clone(),
                before: old.label(&old.now).into(),
                after: new.label(&new.now).into(),
                back: Edit { key: e.key.clone(), code: old.now.clone() },
            });
        }
    }
    if done.is_empty() {
        said?;
        return Err("The board refused the change, so nothing is different. Newer ASUS and ASRock boards block this until you turn off Password protection of Runtime Variables in the BIOS".into());
    }
    Ok(done)
}

fn save(all: &[Changed]) -> Result<(), String> {
    let path = record();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_vec(all).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

fn report(tool: &mut dyn Tool) -> Result<Bios, String> {
    let (_, questions) = look(tool)?;
    Ok(Bios { advice: advise(&questions), questions, changed: changed() })
}

/// Reads every setting.
pub fn read(pc: &Pc, picked: Option<&Path>, step: &mut dyn FnMut(&str)) -> Result<Bios, String> {
    let mut tool = real::open(pc, picked)?;
    step("Reading the BIOS");
    report(tool.as_mut())
}

/// Changes settings. They take effect at the next start.
pub fn change(pc: &Pc, picked: Option<&Path>, edits: &[Edit], step: &mut dyn FnMut(&str)) -> Result<Bios, String> {
    let mut tool = real::open(pc, picked)?;
    real::pause_bitlocker(pc)?;
    let done = write(tool.as_mut(), edits, step)?;
    let mut all = changed();
    for c in done {
        // Keep the oldest value, and forget a setting that is back where it started.
        let first = all.iter().position(|a| a.back.key == c.back.key).map(|i| all.remove(i));
        let (before, back) = first.map_or((c.before, c.back), |f| (f.before, f.back));
        if !edits.contains(&back) {
            all.push(Changed { before, back, ..c });
        }
    }
    save(&all)?;
    report(tool.as_mut())
}

/// Puts back everything Stratum changed in the BIOS.
pub fn undo(pc: &Pc, picked: Option<&Path>, step: &mut dyn FnMut(&str)) -> Result<Bios, String> {
    let back: Vec<Edit> = changed().into_iter().map(|c| c.back).collect();
    change(pc, picked, &back, step)
}

/// Why this PC's BIOS can't be changed from Windows, if it can't.
pub fn blocked(pc: &Pc) -> Option<String> {
    let maker = pc.board.bios_maker.to_ascii_lowercase();
    if !maker.contains("american megatrends") && maker != "ami" {
        return Some("This board's BIOS can't be changed from Windows".into());
    }
    if pc.laptop {
        return Some("A laptop has no easy way to reset its BIOS if a setting goes wrong".into());
    }
    None
}

#[cfg(windows)]
mod real {
    use super::{Path, PathBuf, Pc, Tool, blocked, home};
    use crate::win::{output, powershell_with, service_running, stop_and_delete_service};

    const DRIVERS: [&str; 2] = ["amifldrv64", "amigendrv64"];

    struct Scewin {
        exe: PathBuf,
    }

    /// Where MSI Center puts it, newest layout first.
    fn installed() -> Option<PathBuf> {
        let base = PathBuf::from(std::env::var_os("ProgramFiles(x86)")?).join(r"MSI\MSI Center");
        let mut look = vec![base];
        let mut depth = 0;
        while depth < 5 && !look.is_empty() {
            let mut next = Vec::new();
            for dir in look {
                if dir.join("SCEWIN_64.exe").is_file() {
                    return Some(dir.join("SCEWIN_64.exe"));
                }
                next.extend(
                    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()),
                );
            }
            look = next;
            depth += 1;
        }
        None
    }

    pub fn open(pc: &Pc, picked: Option<&Path>) -> Result<Box<dyn Tool>, String> {
        if let Some(why) = blocked(pc) {
            return Err(why);
        }
        if !pc.admin {
            return Err("Reading the BIOS needs administrator rights".into());
        }
        for (service, name) in [("vgk", "Valorant's anti-cheat"), ("FACEIT", "FACEIT's anti-cheat")] {
            if service_running(service) {
                return Err(format!(
                    "{name} is running and treats BIOS tools as cheats. Close it first, then restart before you play"
                ));
            }
        }
        let from = picked.map(Path::to_path_buf).or_else(installed).ok_or(
            "AMI's BIOS tool isn't on this PC. Install MSI Center, which includes it, or pick SCEWIN_64.exe yourself",
        )?;
        // Work from a copy that only administrators can touch.
        let dir = home().join("scewin");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let exe = dir.join("SCEWIN_64.exe");
        std::fs::copy(&from, &exe).map_err(|e| format!("{}: {e}", from.display()))?;
        let mut paths = Vec::with_capacity(DRIVERS.len());
        for d in DRIVERS {
            let name = format!("{d}.sys");
            let to = dir.join(&name);
            if std::fs::copy(from.with_file_name(&name), &to).is_err() {
                return Err(format!("{name} has to be in the same folder as SCEWIN_64.exe"));
            }
            paths.push((name, to.display().to_string()));
        }
        // Check both driver signatures in a single PowerShell call instead of spawning two.
        let check = "foreach ($p in $env:STRATUM_P0, $env:STRATUM_P1) { $s = Get-AuthenticodeSignature -LiteralPath $p; \"$($s.Status) $($s.SignerCertificate.Subject)\" }";
        let said = powershell_with(check, &[("STRATUM_P0", &paths[0].1), ("STRATUM_P1", &paths[1].1)])?;
        for ((name, _), line) in paths.iter().zip(said.lines().chain(std::iter::repeat(""))) {
            if !line.starts_with("Valid ")
                || !(line.contains("American Megatrends") || line.contains("Microsoft Windows"))
            {
                return Err(format!("{name} isn't signed by AMI, so Stratum won't load it"));
            }
        }
        Ok(Box::new(Scewin { exe }))
    }

    pub fn pause_bitlocker(pc: &Pc) -> Result<(), String> {
        if !pc.bitlocker {
            return Ok(());
        }
        // Otherwise the changed BIOS would make the next start ask for the recovery key.
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        output("manage-bde.exe", &["-protectors", "-disable", &drive, "-RebootCount", "1"])
            .map(|_| ())
            .map_err(|e| format!("Couldn't pause BitLocker for the next start: {e}"))
    }

    impl Scewin {
        fn run(&self, args: [&str; 3]) -> Result<(), String> {
            use std::os::windows::process::CommandExt;
            let dir = self.exe.parent().unwrap_or(Path::new("."));
            let out = std::process::Command::new(&self.exe)
                .args(args)
                .current_dir(dir)
                .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                .output()
                .map_err(|e| e.to_string())?;
            let said = [out.stdout, out.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            if said.contains("Unable to load") || said.contains("LoadDeviceDriver") {
                return Err("Windows blocked AMI's driver, most likely with its list of vulnerable drivers. Change this in the BIOS menu instead".into());
            }
            if out.status.success() {
                return Ok(());
            }
            let line = said.lines().map(str::trim).find(|l| l.to_ascii_lowercase().contains("error"));
            Err(format!("AMI's BIOS tool failed: {}", line.unwrap_or("it didn't say why")))
        }
    }

    // The file is in the board's own code page. One byte per character keeps it exact.
    fn from_bytes(b: &[u8]) -> String {
        b.iter().map(|b| char::from(*b)).collect()
    }

    fn to_bytes(s: &str) -> Vec<u8> {
        s.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect()
    }

    impl Tool for Scewin {
        fn export(&mut self) -> Result<String, String> {
            let file = self.exe.with_file_name("nvram.txt");
            let _ = std::fs::remove_file(&file);
            let ran = self.run(["/o", "/s", "nvram.txt"]);
            // It can warn about one odd setting and still write a good file.
            match std::fs::read(&file) {
                Ok(raw) => Ok(from_bytes(&raw)),
                Err(e) => Err(ran.err().unwrap_or_else(|| e.to_string())),
            }
        }

        fn import(&mut self, script: &str) -> Result<(), String> {
            std::fs::write(self.exe.with_file_name("change.txt"), to_bytes(script)).map_err(|e| e.to_string())?;
            self.run(["/i", "/s", "change.txt"])
        }
    }

    impl Drop for Scewin {
        /// Anti-cheats refuse to start while these drivers are around.
        fn drop(&mut self) {
            for d in DRIVERS {
                stop_and_delete_service(d);
            }
            if let Some(dir) = self.exe.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }
}

/// Outside Windows, a made-up BIOS in memory.
#[cfg(not(windows))]
mod real {
    use super::{Path, Pc, Tool, blocked, fake};
    use std::sync::Mutex;

    static EXAMPLE: Mutex<Option<fake::Board>> = Mutex::new(None);

    struct Shared;

    impl Tool for Shared {
        fn export(&mut self) -> Result<String, String> {
            EXAMPLE.lock().map_err(|e| e.to_string())?.get_or_insert_default().export()
        }

        fn import(&mut self, script: &str) -> Result<(), String> {
            EXAMPLE.lock().map_err(|e| e.to_string())?.get_or_insert_default().import(script)
        }
    }

    pub fn open(pc: &Pc, _: Option<&Path>) -> Result<Box<dyn Tool>, String> {
        blocked(pc).map_or_else(|| Ok(Box::new(Shared) as Box<dyn Tool>), Err)
    }

    pub fn pause_bitlocker(_: &Pc) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(any(test, not(windows)))]
mod fake {
    use super::{Edit, Tool, parse, script};

    /// Holds settings the way a board does: importing a script changes only what it names.
    pub struct Board {
        pub nvram: String,
        #[cfg_attr(not(test), allow(dead_code))]
        pub locked: bool,
    }

    impl Default for Board {
        fn default() -> Self {
            Self { nvram: include_str!("bios.sample.txt").into(), locked: false }
        }
    }

    impl Tool for Board {
        fn export(&mut self) -> Result<String, String> {
            Ok(self.nvram.clone())
        }

        fn import(&mut self, change: &str) -> Result<(), String> {
            if self.locked {
                return Ok(());
            }
            for q in parse(change) {
                let now = parse(&self.nvram);
                let old = now.iter().find(|o| o.key == q.key).ok_or("unmatched question")?;
                let block = script(&self.nvram, &now, &[Edit { key: q.key, code: q.now }])?;
                let header = block.find("Setup Question").unwrap_or(0);
                let replaced: String = block[header..].lines().map(|l| format!("{l}\n")).collect();
                let mut next = String::with_capacity(self.nvram.len() + 32);
                next.push_str(&self.nvram[..old.span.start]);
                next.push_str(&replaced);
                next.push_str(&self.nvram[old.span.end..]);
                self.nvram = next;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::fake::Board;
    use super::*;

    fn now(b: &Board, name: &str) -> String {
        parse(&b.nvram).into_iter().find(|q| q.name == name).map(|q| q.label(&q.now).to_string()).unwrap()
    }

    #[test]
    fn only_the_named_settings_change_and_they_go_back() {
        let mut b = Board::default();
        let start = parse(&b.nvram);
        assert_eq!(start.len(), 6, "the fan temperature is a number, so it is left alone");
        let rebar = advise(&start).into_iter().find(|a| a.id == "rebar").unwrap();
        assert_eq!(rebar.edits.len(), 2);
        let done = write(&mut b, &rebar.edits, &mut |_| {}).unwrap();
        assert_eq!(
            (now(&b, "Above 4G Decoding").as_str(), now(&b, "Re-Size BAR Support").as_str()),
            ("Enabled", "Enabled")
        );
        assert_eq!((done[0].before.as_str(), done[0].after.as_str()), ("Disabled", "Enabled"));
        assert!(advise(&parse(&b.nvram))[0].edits.is_empty());
        let back: Vec<Edit> = done.into_iter().map(|c| c.back).collect();
        write(&mut b, &back, &mut |_| {}).unwrap();
        assert_eq!(b.nvram.trim(), Board::default().nvram.trim());
    }

    #[test]
    fn the_script_holds_nothing_but_the_change() {
        let b = Board::default();
        let q = parse(&b.nvram);
        let c = q.iter().find(|q| q.name == "Global C-state Control").unwrap();
        let text = script(&b.nvram, &q, &[Edit { key: c.key.clone(), code: "00".into() }]).unwrap();
        assert!(text.contains("HIICrc32= 1D2C3B4A"));
        assert!(text.contains("Options\t=*[00]Disabled\t//") && text.contains("         [03]Auto"));
        assert_eq!((text.matches("Setup Question").count(), text.matches("*[").count()), (1, 1));
        assert!(text.contains("BIOS Default\t=[03]Auto"));
        assert!(script(&b.nvram, &q, &[Edit { key: c.key.clone(), code: "77".into() }]).is_err());
    }

    #[test]
    fn a_board_that_ignores_the_change_is_noticed() {
        let mut b = Board { locked: true, ..Board::default() };
        let edits = advise(&parse(&b.nvram)).remove(0).edits;
        assert!(write(&mut b, &edits, &mut |_| {}).unwrap_err().contains("refused"));
    }

    #[test]
    fn only_desktop_boards_with_an_ami_bios_qualify() {
        let mut pc = Pc::example();
        assert_eq!(blocked(&pc), None);
        pc.laptop = true;
        assert!(blocked(&pc).is_some());
        pc.laptop = false;
        pc.board.bios_maker = "Dell Inc.".into();
        assert!(blocked(&pc).is_some());
        assert!(Place::Rebar.path("ASUSTeK COMPUTER INC.").contains("ReSize BAR"));
        assert!(!Place::Rebar.path("Dell Inc.").contains("board"));
    }

    #[test]
    fn script_never_copies_skipped_numeric_setup_questions_before_first_option() {
        let nvram = concat!(
            "// Script File Name : nvram.txt\n",
            "HIICrc32= 1D2C3B4A\n\n",
            "Setup Question\t= Fan Temp Threshold\n",
            "Token\t=01\n",
            "Offset\t=05\n",
            "Value\t=<45>\n\n",
            "Setup Question\t= Above 4G Decoding\n",
            "Token\t=5F\n",
            "Offset\t=1A\n",
            "BIOS Default\t=[01]Enabled\n",
            "Options\t=*[00]Disabled\n",
            "         [01]Enabled\n",
        );
        let qs = parse(nvram);
        assert_eq!(qs.len(), 1);
        let out = script(nvram, &qs, &[Edit { key: qs[0].key.clone(), code: "01".into() }]).unwrap();
        assert!(out.contains("HIICrc32= 1D2C3B4A"));
        assert!(!out.contains("Fan Temp Threshold"), "skipped numeric question leaked into BIOS script: {out}");
        assert_eq!(out.matches("Setup Question").count(), 1);
    }
}
