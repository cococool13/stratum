//! Measures a running game with PresentMon, Intel's open-source frame timer.

use std::time::Duration;
#[cfg(windows)]
use std::{fs, io, path::PathBuf, process::Command};

use crate::bench::percentile;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Frames {
    pub count: usize,
    pub fps: f64,
    /// 99 of 100 frames are at least this fast, in milliseconds.
    pub p99_ms: f64,
}

const VERSION: &str = "2.6.1";
#[cfg(windows)]
const SHA256: &str = "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";

/// The game that is open now: a program from one of the game folders that isn't a helper.
#[cfg(windows)]
pub fn open_game(pc: &crate::Pc) -> Option<String> {
    let folders: Vec<String> = pc.game_folders.iter().map(|f| f.to_ascii_lowercase()).collect();
    crate::win::programs().ok()?.into_iter().find_map(|(id, name)| {
        let path = crate::win::program_path(id)?.to_ascii_lowercase();
        let helper = ["crash", "launcher", "anticheat", "eac", "beservice", "helper", "overlay", "redist", "webview"];
        let game = folders.iter().any(|f| path.starts_with(f.as_str())) && !helper.iter().any(|h| path.contains(h));
        game.then_some(name)
    })
}

#[cfg(not(windows))]
pub fn open_game(_: &crate::Pc) -> Option<String> {
    None
}

/// Records the game called `exe` for `length`.
#[cfg(windows)]
pub fn record(exe: &str, length: Duration) -> io::Result<Frames> {
    let tool = tool()?;
    let csv = tool.with_file_name("frames.csv");
    let _ = fs::remove_file(&csv);
    let done = Command::new(&tool)
        .args(["--process_name", exe, "--output_file"])
        .arg(&csv)
        .args(["--timed", &length.as_secs().max(1).to_string(), "--terminate_after_timed"])
        .args(["--stop_existing_session", "--no_console_stats"])
        .output()?;
    let text = fs::read_to_string(&csv).unwrap_or_default();
    let _ = fs::remove_file(&csv);
    parse(&text).ok_or_else(|| {
        let said = String::from_utf8_lossy(&done.stderr);
        io::Error::other(format!("No frames from {exe}. Is the game running and on screen? {}", said.trim()))
    })
}

#[cfg(not(windows))]
pub fn record(exe: &str, _length: Duration) -> std::io::Result<Frames> {
    Err(std::io::Error::other(format!("Measuring {exe} needs Windows (PresentMon {VERSION})")))
}

/// Downloads PresentMon once. It runs with administrator rights, so it lives where only
/// administrators can write, and its checksum is checked every time.
#[cfg(windows)]
fn tool() -> io::Result<PathBuf> {
    use sha2::{Digest, Sha256};
    let dir = crate::ledger::default_path().with_file_name("tools");
    let path = dir.join(format!("PresentMon-{VERSION}.exe"));
    let good = |bytes: &[u8]| crate::slot::hex(&Sha256::digest(bytes)) == SHA256;
    if fs::read(&path).is_ok_and(|b| good(&b)) {
        return Ok(path);
    }
    fs::create_dir_all(&dir)?;
    let url =
        format!("https://github.com/GameTechDev/PresentMon/releases/download/v{VERSION}/PresentMon-{VERSION}-x64.exe");
    let curl = crate::win::system32("curl.exe");
    let got = Command::new(curl).args(["-fsSL", "--proto", "=https", "-o"]).arg(&path).arg(&url).status()?;
    if got.success() && fs::read(&path).is_ok_and(|b| good(&b)) {
        return Ok(path);
    }
    let _ = fs::remove_file(&path);
    Err(io::Error::other("Couldn't download PresentMon, or the file wasn't the one expected"))
}

pub fn parse(csv: &str) -> Option<Frames> {
    let mut lines = csv.lines();
    let head = lines.next()?.trim_start_matches('\u{feff}');
    let at = head.split(',').position(|h| {
        ["MsBetweenPresents", "FrameTime", "MsBetweenAppStart"].iter().any(|n| h.trim().eq_ignore_ascii_case(n))
    })?;
    let mut times: Vec<f64> = lines
        .filter_map(|l| l.split(',').nth(at)?.trim().parse::<f64>().ok())
        .filter(|ms| *ms > 0.0 && ms.is_finite())
        .collect();
    if times.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let fps = 1000.0 * times.len() as f64 / times.iter().sum::<f64>();
    Some(Frames { count: times.len(), fps, p99_ms: percentile(&mut times, 0.99) })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_frame_times_and_skips_gaps() {
        let f =
            parse("Application,ProcessID,MsBetweenPresents\ng.exe,1,10\ng.exe,1,NA\ng.exe,1,5\ng.exe,1,5\n").unwrap();
        assert_eq!(f.count, 3);
        assert!((f.fps - 150.0).abs() < 1e-9 && (f.p99_ms - 10.0).abs() < 1e-9);
        assert_eq!(parse("Application,ProcessID\n"), None);
        assert_eq!(parse(""), None);
    }
}
