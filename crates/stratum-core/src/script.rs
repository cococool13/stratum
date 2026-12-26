//! Runs a built-in PowerShell script and passes its steps on as they happen.
//!
//! A script prints one line per step. A line starting with `FAILED ` says why it stopped, and one
//! starting with `RESULT ` carries its answer.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Error};
use std::process::Stdio;

use crate::ledger::home;
use crate::win::{POWERSHELL, command};

pub fn run(name: &str, text: &str, args: &[OsString], step: &mut dyn FnMut(&str)) -> Result<String, String> {
    let say = |e: Error| e.to_string();
    let work = home().join("work");
    std::fs::create_dir_all(&work).map_err(say)?;
    let file = work.join(name);
    // The byte order mark tells Windows PowerShell that the file is UTF-8.
    std::fs::write(&file, format!("\u{feff}{text}")).map_err(say)?;
    let mut run = command(POWERSHELL);
    run.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]).arg(&file).args(args);
    let mut child = run.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(say)?;
    let (mut why, mut result) = (None, String::new());
    for line in child.stdout.take().into_iter().flat_map(|out| BufReader::new(out).lines()) {
        let line = line.map_err(say)?;
        if let Some(text) = line.strip_prefix("FAILED ") {
            why = Some(text.to_string());
        } else if let Some(text) = line.strip_prefix("RESULT ") {
            result = text.to_string();
        } else if !line.trim().is_empty() {
            step(&line);
        }
    }
    let good = child.wait().map_err(say)?.success();
    let _ = std::fs::remove_file(file);
    match why {
        None if good => Ok(result),
        why => Err(why.unwrap_or_else(|| "It stopped without saying why".into())),
    }
}
