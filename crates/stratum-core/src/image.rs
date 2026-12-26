//! Makes a custom Windows with your choices already in it, as an installer or as a second Windows on
//! this PC. The starting point is always an ISO from Microsoft, and only steps Microsoft supports are
//! used, so updates keep working.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::{Action, rule};

/// Where Microsoft offers the ISO.
pub const DOWNLOAD: &str = "https://www.microsoft.com/software-download/windows11";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub iso: PathBuf,
    /// The installer to write. Left out, it becomes a second Windows on this PC.
    pub out: Option<PathBuf>,
    /// As Windows names it, such as "Windows 11 Pro".
    pub edition: String,
    /// The local account Setup creates. It has no password until you set one.
    pub account: String,
    /// Copy this PC's drivers in, so the network works on the first start.
    pub drivers: bool,
    /// Also leave out OneDrive, old media and document tools, and leftover update files.
    pub lean: bool,
    /// Let Setup run on a PC without TPM 2.0 or Secure Boot.
    pub old_pc: bool,
    pub rules: Vec<String>,
}

impl Image {
    pub fn problem(&self) -> Option<String> {
        let name = self.account.trim();
        if name.is_empty() || name.chars().count() > 20 {
            return Some("The account name must be 1 to 20 characters".into());
        }
        let odd = |c: char| c.is_control() || r#""/\[]:;|=,+*?<>@"#.contains(c);
        if name.contains(odd) || name.ends_with('.') {
            return Some("Windows doesn't allow that account name".into());
        }
        let taken = ["administrator", "guest", "defaultaccount", "system", "wdagutilityaccount"];
        if taken.iter().any(|t| name.eq_ignore_ascii_case(t)) {
            return Some("Windows already uses that account name".into());
        }
        if let Some(id) = self.rules.iter().find(|id| rule(id).is_none()) {
            return Some(format!("There is no rule called {id}"));
        }
        let iso = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso"));
        if !iso(&self.iso) || !self.iso.is_file() {
            return Some("Choose the Windows ISO you downloaded from Microsoft".into());
        }
        if self.out.as_ref().is_some_and(|out| !iso(out) || *out == self.iso) {
            return Some("Choose a new .iso file to save to".into());
        }
        None
    }

    /// The answer file that finishes Setup and applies the chosen rules at the first sign-in.
    pub fn answers(&self) -> String {
        let tmpl = include_str!("unattend.xml");
        let old = if self.old_pc && self.out.is_some() { include_str!("oldpc.xml") } else { "" };
        let acct = escape(self.account.trim());
        let mut out = String::with_capacity(tmpl.len() + old.len() + acct.len());
        if let Some((a, rest)) = tmpl.split_once("{oldpc}") {
            out.push_str(a);
            out.push_str(old);
            if let Some((b, c)) = rest.split_once("{account}") {
                out.push_str(b);
                out.push_str(&acct);
                out.push_str(c);
                return out;
            }
            out.push_str(rest);
            return out;
        }
        tmpl.replace("{oldpc}", old).replace("{account}", &acct)
    }

    /// Apps the chosen rules remove. In an image they are left out altogether.
    pub fn apps(&self) -> Vec<&'static str> {
        let mut out = Vec::with_capacity(16);
        for id in &self.rules {
            if let Some(r) = rule(id) {
                for a in r.actions {
                    if let Action::RemoveApp { name } = *a {
                        out.push(name);
                    }
                }
            }
        }
        out
    }

    /// Makes the ISO or the second Windows, and reports each step as it starts.
    #[cfg(windows)]
    pub fn build(&self, step: &mut dyn FnMut(&str)) -> Result<(), String> {
        if let Some(why) = self.problem() {
            return Err(why);
        }
        let say = |e: std::io::Error| e.to_string();
        let work = crate::ledger::home().join("work");
        std::fs::create_dir_all(&work).map_err(say)?;
        std::fs::write(work.join("autounattend.xml"), self.answers()).map_err(say)?;
        std::fs::write(work.join("choices.txt"), self.rules.join("\r\n")).map_err(say)?;
        let stratum = std::env::current_exe().map_err(say)?.with_file_name("stratum.exe");
        if !stratum.is_file() {
            return Err("stratum.exe has to sit next to this program".into());
        }
        let mut args: Vec<std::ffi::OsString> = vec!["-Edition".into(), (&self.edition).into()];
        args.extend(["-Apps".into(), self.apps().join(",").into()]);
        args.extend(["-Iso".into(), (&self.iso).into(), "-Stratum".into(), stratum.into()]);
        if let Some(out) = &self.out {
            args.extend(["-Out".into(), out.into()]);
        }
        let quiet = self.rules.iter().any(|r| r == "no-suggested-apps");
        for (on, name) in [(self.drivers, "-Drivers"), (quiet, "-Quiet"), (self.lean, "-Lean")] {
            if on {
                args.push(name.into());
            }
        }
        script(if self.out.is_some() { "iso" } else { "second" }, args, step)
    }

    #[cfg(not(windows))]
    pub fn build(&self, _step: &mut dyn FnMut(&str)) -> Result<(), String> {
        Err(self.problem().unwrap_or_else(|| "Making a custom Windows needs Windows".into()))
    }
}

#[cfg(windows)]
fn script(make: &str, more: Vec<std::ffi::OsString>, step: &mut dyn FnMut(&str)) -> Result<(), String> {
    let work = crate::ledger::home().join("work");
    let args = ["-Make".into(), make.into(), "-Work".into(), work.into()].into_iter().chain(more).collect::<Vec<_>>();
    crate::script::run("windows.ps1", include_str!("windows.ps1"), &args, step).map(|_| ())
}

/// The second Windows on this PC, which starts from a virtual disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Second {
    /// Its start entry.
    pub entry: String,
    pub folder: PathBuf,
    pub gb: u32,
}

impl Second {
    pub fn find() -> Option<Self> {
        let raw = std::fs::read(crate::ledger::home().join("second.json")).ok()?;
        serde_json::from_slice(&raw).ok()
    }

    /// Restarts into it once. The start after that is the usual Windows again.
    pub fn start(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            crate::win::output("bcdedit.exe", &["/bootsequence", &self.entry])?;
            crate::win::output("shutdown.exe", &["/r", "/t", "0"]).map(|_| ())
        }
        #[cfg(not(windows))]
        Err("Restarting needs Windows".into())
    }

    /// Throws away everything done in it and starts over from the clean copy.
    pub fn reset(&self, _step: &mut dyn FnMut(&str)) -> Result<(), String> {
        #[cfg(windows)]
        return script("reset", Vec::new(), _step);
        #[cfg(not(windows))]
        Err("This needs Windows".into())
    }

    pub fn remove(&self, _step: &mut dyn FnMut(&str)) -> Result<(), String> {
        #[cfg(windows)]
        return script("remove", Vec::new(), _step);
        #[cfg(not(windows))]
        Err("This needs Windows".into())
    }
}

/// Asks for a file with the usual Windows dialog. `kind` is an extension, such as `iso`.
#[cfg(windows)]
pub fn pick(what: &str, kind: &str) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    let filter = crate::win::wide(&format!("{what} (*.{kind})\0*.{kind}\0"));
    let mut path = [0u16; 1024];
    // SAFETY: plain data, for which all zeroes is valid.
    let mut ask: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ask.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ask.lpstrFilter = filter.as_ptr();
    ask.lpstrFile = path.as_mut_ptr();
    ask.nMaxFile = 1024;
    ask.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
    // SAFETY: both buffers outlive the call, and the size given is the buffer's own.
    let picked = unsafe { GetOpenFileNameW(&mut ask) } != 0;
    picked.then(|| String::from_utf16_lossy(&path).trim_end_matches('\0').into())
}

/// Outside Windows, an example path to fill the screen with.
#[cfg(not(windows))]
pub fn pick(_what: &str, kind: &str) -> Option<PathBuf> {
    let name = if kind == "iso" { "Win11_25H2_English_x64" } else { "example" };
    Some(format!(r"C:\Users\You\Downloads\{name}.{kind}").into())
}

/// The newest Windows ISO in Downloads.
pub fn newest_iso() -> Option<PathBuf> {
    #[cfg(windows)]
    let dir = crate::win::downloads_dir()?;
    #[cfg(not(windows))]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Downloads");
    let files = std::fs::read_dir(dir).ok()?.flatten();
    files
        .filter(|f| {
            let name = f.file_name().to_string_lossy().to_ascii_lowercase();
            let windows = name.starts_with("win") || name.contains("windows") || name.contains("cliententerprise");
            name.ends_with(".iso") && windows
        })
        .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
        .map(|f| f.path())
}

pub fn escape(text: &str) -> Cow<'_, str> {
    if !text.as_bytes().iter().any(|&b| matches!(b, b'&' | b'<' | b'>' | b'"')) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::catalog::rules;

    fn image() -> Image {
        Image {
            iso: "missing.iso".into(),
            out: Some("out.iso".into()),
            edition: "Windows 11 Pro".into(),
            account: "Player".into(),
            drivers: true,
            lean: true,
            old_pc: true,
            rules: rules().iter().map(|r| r.id.into()).collect(),
        }
    }

    #[test]
    fn the_answer_file_never_touches_a_disk_and_fits_windows_limits() {
        let xml = Image { account: "R&D <1>".into(), ..image() }.answers();
        assert!(xml.contains("<Name>R&amp;D &lt;1&gt;</Name>"));
        assert!(!xml.contains("DiskConfiguration") && !xml.contains('{'));
        assert!(xml.contains("BypassTPMCheck"));
        // A second Windows is unpacked, not set up, so there is no check to skip.
        let second = Image { out: None, ..image() }.answers();
        assert!(!second.contains("Bypass") && !second.contains('{'));
    }

    #[test]
    fn bad_input_is_caught_before_anything_runs() {
        for bad in ["", "a\"b", "Guest", "ends.", "123456789012345678901"] {
            assert!(Image { account: bad.into(), ..image() }.problem().is_some(), "{bad}");
        }
        assert!(Image { rules: vec!["x; calc".into()], ..image() }.problem().unwrap().contains("no rule"));
        assert!(image().problem().unwrap().contains("Choose the Windows ISO"));
        assert!(image().apps().contains(&"Microsoft.BingNews"));
    }
}
