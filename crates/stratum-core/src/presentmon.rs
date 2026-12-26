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
    let dir = crate::ledger::default_path().with_file_name("tools");
    let path = dir.join(format!("PresentMon-{VERSION}.exe"));
    let good = |bytes: &[u8]| crate::slot::hex(&crate::sha256::digest(bytes)) == SHA256;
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

const POW10: [f64; 10] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];

/// Fast parser for positive decimal frame times (e.g. `4.1234`), falling back to `str::parse`
/// for exponents or long mantissas.
#[inline]
fn parse_positive_f64(raw: &[u8]) -> Option<f64> {
    let mut s = raw;
    while let Some(&b) = s.first() {
        if b.is_ascii_whitespace() { s = &s[1..]; } else { break; }
    }
    while let Some(&b) = s.last() {
        if b.is_ascii_whitespace() { s = &s[..s.len() - 1]; } else { break; }
    }
    if s.is_empty() || !s[0].is_ascii_digit() {
        return std::str::from_utf8(s).ok()?.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite());
    }
    let mut mantissa = 0u64;
    let mut frac_digits = 0usize;
    let mut seen_dot = false;
    let mut total_digits = 0usize;
    for &b in s {
        match b {
            b'0'..=b'9' => {
                total_digits += 1;
                if total_digits > 15 {
                    return std::str::from_utf8(s).ok()?.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite());
                }
                mantissa = mantissa * 10 + u64::from(b - b'0');
                if seen_dot {
                    frac_digits += 1;
                }
            }
            b'.' if !seen_dot => seen_dot = true,
            _ => return std::str::from_utf8(s).ok()?.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite()),
        }
    }
    if mantissa == 0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let val = if frac_digits < POW10.len() {
        mantissa as f64 / POW10[frac_digits]
    } else {
        return std::str::from_utf8(s).ok()?.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite());
    };
    Some(val)
}

/// SWAR bitmask: sets bit 7 of every byte in `word` equal to `byte`.
#[inline(always)]
fn eq_mask(word: u64, byte: u8) -> u64 {
    let x = word ^ (0x0101_0101_0101_0101_u64 * u64::from(byte));
    x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080
}

/// Scans forward for `\n` using 8-byte SWAR loads (~8 GB/s).
#[inline(always)]
fn find_nl(bytes: &[u8], mut i: usize) -> usize {
    let len = bytes.len();
    while i + 8 <= len {
        let w = u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap_or([0; 8]));
        let m = eq_mask(w, b'\n');
        if m != 0 {
            return i + (m.trailing_zeros() as usize >> 3);
        }
        i += 8;
    }
    while i < len && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

pub fn parse(csv: &str) -> Option<Frames> {
    let bytes = csv.strip_prefix('\u{feff}').unwrap_or(csv).as_bytes();
    let nl = find_nl(bytes, 0);
    let head = std::str::from_utf8(&bytes[..nl]).ok()?;
    let at = head.split(',').position(|h| {
        ["MsBetweenPresents", "FrameTime", "MsBetweenAppStart"].iter().any(|n| h.trim().eq_ignore_ascii_case(n))
    })?;
    if nl >= bytes.len() {
        return None;
    }
    let rest = &bytes[nl + 1..];
    // Estimate capacity generously from the first data line's length so `times` never reallocates.
    let first_nl = find_nl(rest, 0).max(16);
    let est = (rest.len() / first_nl) + 64;
    let mut times: Vec<f64> = Vec::with_capacity(est);
    let mut sum = 0.0_f64;
    let mut pos = 0usize;
    let len = rest.len();
    while pos < len {
        // 8-byte SWAR column skip: counts commas across whole 8-byte words without looping byte-by-byte.
        let mut col = 0usize;
        let mut i = pos;
        let mut hit_nl = false;
        while col < at && i + 8 <= len {
            let w = u64::from_le_bytes(rest[i..i + 8].try_into().unwrap_or([0; 8]));
            let cm = eq_mask(w, b',');
            let nm = eq_mask(w, b'\n');
            if nm == 0 {
                let c = cm.count_ones() as usize;
                if col + c < at {
                    col += c;
                    i += 8;
                    continue;
                }
                // Target comma is inside this 8-byte word.
                let mut m = cm;
                let mut need = at - col;
                while need > 1 {
                    m &= m - 1;
                    need -= 1;
                }
                i += (m.trailing_zeros() as usize >> 3) + 1;
                col = at;
                break;
            }
            // Newline inside this 8-byte word: only count commas BEFORE the first newline.
            #[allow(clippy::manual_isolate_lowest_one)]
            let nl_bit = nm & nm.wrapping_neg();
            let before_nl = cm & (nl_bit - 1);
            let c = before_nl.count_ones() as usize;
            if col + c >= at {
                let mut m = before_nl;
                let mut need = at - col;
                while need > 1 {
                    m &= m - 1;
                    need -= 1;
                }
                i += (m.trailing_zeros() as usize >> 3) + 1;
                col = at;
                break;
            }
            i += (nl_bit.trailing_zeros() as usize >> 3) + 1;
            hit_nl = true;
            break;
        }
        if hit_nl {
            pos = i;
            continue;
        }
        while col < at && i < len {
            let b = rest[i];
            i += 1;
            if b == b',' {
                col += 1;
            } else if b == b'\n' {
                hit_nl = true;
                break;
            }
        }
        if hit_nl {
            pos = i;
            continue;
        }
        if col == at && i < len {
            let cell_start = i;
            while i < len {
                let b = rest[i];
                if b == b',' || b == b'\n' {
                    break;
                }
                i += 1;
            }
            if let Some(ms) = parse_positive_f64(&rest[cell_start..i]) {
                sum += ms;
                times.push(ms);
            }
            if i < len && rest[i] == b',' {
                i = find_nl(rest, i + 1);
            }
        }
        pos = if i < len { i + 1 } else { len };
    }
    if times.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let fps = 1000.0 * times.len() as f64 / sum;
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

    #[test]
    fn handles_bom_crlf_scientific_and_edge_values() {
        let csv = "\u{feff}App,MsBetweenPresents,Extra\r\ng.exe, 1.25e1 ,0\r\ng.exe,-3,0\r\ng.exe,0,0\r\ng.exe,NaN,0\r\ng.exe,7.5,0";
        let f = parse(csv).unwrap();
        assert_eq!(f.count, 2);
        assert!((f.fps - 100.0).abs() < 1e-9 && (f.p99_ms - 12.5).abs() < 1e-9);
    }
}
