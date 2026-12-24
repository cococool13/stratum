//! Reads and changes BIOS settings from Windows, and points to the right menu when that isn't
//! possible.
//!
//! Boards with an AMI BIOS can be changed with AMI's own tool, SCEWIN. It isn't ours to share, but
//! MSI Center installs it. It writes every setting to a text file and reads changes back from one.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ledger::home;
use crate::pc::Pc;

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
    lines: std::ops::Range<usize>,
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
fn option(line: &str) -> Option<(bool, &str, &str)> {
    let body = line.trim_start();
    let body = match body.strip_prefix("Options") {
        Some(rest) => rest.split_once('=')?.1.trim_start(),
        None => body,
    };
    let (star, body) = body.strip_prefix('*').map_or((false, body), |b| (true, b));
    let (code, label) = body.strip_prefix('[')?.split_once(']')?;
    Some((star, code, label.split("//").next().unwrap_or_default().trim()))
}

/// Every setting with a list of options. Numbers and text fields are left alone.
fn parse(script: &str) -> Vec<Question> {
    let lines: Vec<&str> = script.lines().collect();
    let starts: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].starts_with("Setup Question")).collect();
    let mut out = Vec::new();
    for (n, &start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(lines.len());
        let block = &lines[start..end];
        let field = |name: &str| {
            let line = block.iter().find(|l| l.starts_with(name))?;
            Some(line.split_once('=')?.1.split("//").next()?.trim())
        };
        let mut options = Vec::new();
        let mut now = None;
        for (star, code, label) in block.iter().filter(|l| !l.starts_with("BIOS Default")).filter_map(|l| option(l)) {
            options.push(Choice { code: code.into(), label: label.into() });
            if star {
                now = Some(code.to_string());
            }
        }
        let (Some(name), Some(now)) = (field("Setup Question"), now) else {
            continue;
        };
        let key = format!("{name}|{}|{}", field("Token").unwrap_or_default(), field("Offset").unwrap_or_default());
        let help = field("Help String").unwrap_or_default();
        out.push(Question { key, name: name.into(), help: help.into(), options, now, lines: start..end });
    }
    out
}

/// One setting to change, by [`Question::key`] and option code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub key: String,
    pub code: String,
}

/// A script with only the settings that change, so nothing else can be written by accident.
fn script(all: &str, questions: &[Question], edits: &[Edit]) -> Result<String, String> {
    let lines: Vec<&str> = all.lines().collect();
    let first = lines.iter().position(|l| l.starts_with("Setup Question")).unwrap_or(0);
    let mut out: Vec<String> = lines[..first].iter().map(|l| (*l).to_string()).collect();
    for e in edits {
        let q = questions
            .iter()
            .find(|q| q.key == e.key && q.options.iter().any(|o| o.code == e.code))
            .ok_or("This BIOS no longer offers that option")?;
        for line in &lines[q.lines.clone()] {
            out.push(match option(line) {
                Some((_, code, _)) if !line.starts_with("BIOS Default") => {
                    let plain = line.replacen("*[", "[", 1);
                    if code == e.code { plain.replacen('[', "*[", 1) } else { plain }
                }
                _ => (*line).to_string(),
            });
        }
    }
    Ok(out.join("\r\n") + "\r\n")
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

fn advise(questions: &[Question]) -> Vec<Advice> {
    let mut out = Vec::new();
    for k in KNOBS {
        let mut found = false;
        let mut edits = Vec::new();
        for (names, wants) in k.sets {
            for q in questions.iter().filter(|q| names.iter().any(|n| q.name.eq_ignore_ascii_case(n))) {
                let codes: Vec<&str> = wants
                    .iter()
                    .filter_map(|w| q.options.iter().find(|o| o.label.eq_ignore_ascii_case(w)))
                    .map(|o| o.code.as_str())
                    .collect();
                let Some(best) = codes.first() else { continue };
                found = true;
                if !codes.contains(&q.now.as_str()) {
                    edits.push(Edit { key: q.key.clone(), code: (*best).into() });
                }
            }
        }
        if found {
            let Knob { id, title, why, cost, recommended, .. } = *k;
            out.push(Advice { id, title, why, cost, recommended, edits });
        }
    }
    out
}

/// A setting Stratum changed, and the option to go back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub at: DateTime<Utc>,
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
    let edits: Vec<Edit> =
        edits.iter().filter(|e| !before.iter().any(|q| q.key == e.key && q.now == e.code)).cloned().collect();
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    let script = script(&all, &before, &edits)?;
    step("Saving a full copy of the settings");
    let copies = record().with_file_name("bios");
    std::fs::create_dir_all(&copies).map_err(|e| e.to_string())?;
    let name = format!("{}.txt", Utc::now().format("%Y-%m-%d-%H%M%S"));
    std::fs::write(copies.join(name), &all).map_err(|e| e.to_string())?;
    step("Writing to the BIOS");
    let said = tool.import(&script);
    step("Reading it back");
    let (_, after) = look(tool)?;
    let mut done = Vec::new();
    for e in &edits {
        let find = |all: &[Question]| all.iter().find(|q| q.key == e.key).cloned();
        let (Some(old), Some(new)) = (find(&before), find(&after)) else {
            continue;
        };
        if new.now == e.code {
            done.push(Changed {
                at: Utc::now(),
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
    let text = serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?;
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
    use crate::win::{command, output, powershell_with};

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
            if output("sc.exe", &["query", service]).is_ok_and(|t| t.contains("RUNNING")) {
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
        for d in DRIVERS {
            let name = format!("{d}.sys");
            let to = dir.join(&name);
            if std::fs::copy(from.with_file_name(&name), &to).is_err() {
                return Err(format!("{name} has to be in the same folder as SCEWIN_64.exe"));
            }
            let check = "$s = Get-AuthenticodeSignature -LiteralPath $env:STRATUM_PATH; \"$($s.Status) $($s.SignerCertificate.Subject)\"";
            let said = powershell_with(check, &[("STRATUM_PATH", &to.display().to_string())])?;
            if !said.starts_with("Valid ")
                || !(said.contains("American Megatrends") || said.contains("Microsoft Windows"))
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
                for verb in ["stop", "delete"] {
                    let _ = command("sc.exe").args([verb, d]).output();
                }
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
                let lines: Vec<&str> = self.nvram.lines().collect();
                let block = script(&self.nvram, &now, &[Edit { key: q.key, code: q.now }])?;
                let header = lines.iter().position(|l| l.starts_with("Setup Question")).unwrap_or(0);
                let block: Vec<&str> = block.lines().skip(header).collect();
                self.nvram = [&lines[..old.lines.start], &block[..], &lines[old.lines.end..]].concat().join("\n");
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
}
