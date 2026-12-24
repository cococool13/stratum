//! Builds a Windows installer with your choices already in it. The starting point is always an ISO
//! from Microsoft, and only steps Microsoft supports are used, so updates keep working.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::{Action, rule};

/// Where Microsoft offers the ISO.
pub const DOWNLOAD: &str = "https://www.microsoft.com/software-download/windows11";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub iso: PathBuf,
    pub out: PathBuf,
    /// As Windows names it, such as "Windows 11 Pro".
    pub edition: String,
    /// The local account Setup creates. It has no password until you set one.
    pub account: String,
    /// Copy this PC's drivers in, so the network works on the first start.
    pub drivers: bool,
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
        if taken.contains(&name.to_ascii_lowercase().as_str()) {
            return Some("Windows already uses that account name".into());
        }
        if let Some(id) = self.rules.iter().find(|id| rule(id).is_none()) {
            return Some(format!("There is no rule called {id}"));
        }
        let iso = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso"));
        if !iso(&self.iso) || !self.iso.is_file() {
            return Some("Choose the Windows ISO you downloaded from Microsoft".into());
        }
        if !iso(&self.out) || self.out == self.iso {
            return Some("Choose a new .iso file to save to".into());
        }
        None
    }

    /// The answer file that finishes Setup and applies the chosen rules at the first sign-in.
    pub fn answers(&self) -> String {
        let command = format!(r#""C:\Program Files\Stratum\stratum.exe" apply {}"#, self.rules.join(" "));
        include_str!("unattend.xml")
            .replace("{account}", &escape(self.account.trim()))
            .replace("{command}", &escape(command.trim_end()))
    }

    /// Apps the chosen rules remove. In an image they are left out altogether.
    pub fn apps(&self) -> Vec<&'static str> {
        self.rules
            .iter()
            .filter_map(|id| rule(id))
            .flat_map(|r| &r.actions)
            .filter_map(|a| if let Action::RemoveApp { name } = a { Some(name.as_str()) } else { None })
            .collect()
    }

    /// Builds the ISO and reports each step as it starts.
    #[cfg(windows)]
    pub fn build(&self, step: &mut dyn FnMut(&str)) -> Result<(), String> {
        use std::io::{BufRead, BufReader};
        use std::process::Stdio;
        if let Some(why) = self.problem() {
            return Err(why);
        }
        let say = |e: std::io::Error| e.to_string();
        let work = crate::ledger::default_path().with_file_name("image");
        std::fs::create_dir_all(&work).map_err(say)?;
        let script = work.join("image.ps1");
        // The byte order mark tells Windows PowerShell that the file is UTF-8.
        std::fs::write(&script, format!("\u{feff}{}", include_str!("image.ps1"))).map_err(say)?;
        std::fs::write(work.join("autounattend.xml"), self.answers()).map_err(say)?;
        let stratum = std::env::current_exe().map_err(say)?.with_file_name("stratum.exe");
        if !stratum.is_file() {
            return Err("stratum.exe has to sit next to this program".into());
        }
        let mut run = crate::win::command(r"WindowsPowerShell\v1.0\powershell.exe");
        run.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script);
        run.arg("-Iso").arg(&self.iso).arg("-Out").arg(&self.out).arg("-Work").arg(&work);
        run.arg("-Stratum").arg(&stratum).args(["-Edition", &self.edition, "-Apps", &self.apps().join(",")]);
        if self.drivers {
            run.arg("-Drivers");
        }
        if self.rules.iter().any(|r| r == "no-suggested-apps") {
            run.arg("-Quiet");
        }
        let mut child = run.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(say)?;
        let mut why = None;
        for line in child.stdout.take().into_iter().flat_map(|out| BufReader::new(out).lines()) {
            let line = line.map_err(say)?;
            match line.strip_prefix("FAILED ") {
                Some(text) => why = Some(text.to_string()),
                None => step(&line),
            }
        }
        match child.wait().map_err(say)?.success() {
            true => Ok(()),
            false => Err(why.unwrap_or_else(|| "The build stopped without saying why".into())),
        }
    }

    #[cfg(not(windows))]
    pub fn build(&self, _step: &mut dyn FnMut(&str)) -> Result<(), String> {
        Err(self.problem().unwrap_or_else(|| "Building an image needs Windows".into()))
    }
}

/// Asks for an ISO with the usual Windows file dialog.
#[cfg(windows)]
pub fn pick_iso() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    let filter = crate::win::wide("Windows ISO (*.iso)\0*.iso\0");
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

#[cfg(not(windows))]
pub fn pick_iso() -> Option<PathBuf> {
    None
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::catalog::rules;

    fn image() -> Image {
        Image {
            iso: "missing.iso".into(),
            out: "out.iso".into(),
            edition: "Windows 11 Pro".into(),
            account: "Player".into(),
            drivers: true,
            rules: rules().iter().map(|r| r.id.clone()).collect(),
        }
    }

    #[test]
    fn the_answer_file_never_touches_a_disk_and_fits_windows_limits() {
        let xml = Image { account: "R&D <1>".into(), ..image() }.answers();
        assert!(xml.contains("<Name>R&amp;D &lt;1&gt;</Name>"));
        assert!(!xml.contains("DiskConfiguration") && !xml.contains('{'));
        let command = xml.split("<CommandLine>").nth(1).unwrap().split("</CommandLine>").next().unwrap();
        // Windows cuts first sign-in commands off at 1024 characters.
        assert!(command.replace("&quot;", "\"").len() <= 1024, "{}", command.len());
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
