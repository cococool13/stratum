//! Keeps chat, browsers and launchers off the cores a game wants. The game itself is never touched.

use crate::pc::Pc;

/// Programs that keep working behind a game. Nothing outside this list is moved.
#[cfg_attr(not(windows), allow(dead_code))]
const BACKGROUND: [(&str, &str); 18] = [
    ("chrome.exe", "Chrome"),
    ("msedge.exe", "Edge"),
    ("msedgewebview2.exe", "Web parts of other apps"),
    ("firefox.exe", "Firefox"),
    ("brave.exe", "Brave"),
    ("opera.exe", "Opera"),
    ("discord.exe", "Discord"),
    ("slack.exe", "Slack"),
    ("ms-teams.exe", "Teams"),
    ("spotify.exe", "Spotify"),
    ("steamwebhelper.exe", "Steam's window"),
    ("epicgameslauncher.exe", "Epic Games"),
    ("epicwebhelper.exe", "Epic Games"),
    ("eadesktop.exe", "EA app"),
    ("battle.net.exe", "Battle.net"),
    ("galaxyclient.exe", "GOG Galaxy"),
    ("onedrive.exe", "OneDrive"),
    ("searchindexer.exe", "Windows search"),
];

/// The CPU set ids background programs may keep, or why this PC gains nothing.
pub fn spare(pc: &Pc) -> Result<Vec<u32>, String> {
    let class = pc.threads.iter().map(|t| t.class).max().unwrap_or(0);
    let cache = pc.threads.iter().filter(|t| t.class == class).map(|t| t.cache_mb).max().unwrap_or(0);
    let mut rest = Vec::with_capacity(pc.threads.len());
    for t in &pc.threads {
        if t.class != class || t.cache_mb != cache {
            rest.push(t.id);
        }
    }
    if !rest.is_empty() {
        return Ok(rest);
    }
    // Every core is alike, so give up the last quarter of them.
    if pc.threads.len() < 12 {
        return Err("This processor has too few cores to set some aside".into());
    }
    let keep = pc.threads.len() / 4;
    Ok(pc.threads[pc.threads.len() - keep..].iter().map(|t| t.id).collect())
}

/// Moves every running background program, or lets them all go again. Returns their names.
/// Programs that start later need another call.
#[cfg(windows)]
pub fn set(pc: &Pc, on: bool) -> Result<Vec<&'static str>, String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_LIMITED_INFORMATION, SetProcessDefaultCpuSets,
    };
    let ids = if on { spare(pc)? } else { Vec::new() };
    let mut moved = Vec::new();
    for (id, name) in crate::win::programs()? {
        let Some((_, title)) = BACKGROUND.iter().find(|(exe, _)| name.eq_ignore_ascii_case(exe)) else { continue };
        // SAFETY: the id comes from the list of running programs, and the handle is closed once.
        unsafe {
            let process = OpenProcess(PROCESS_SET_LIMITED_INFORMATION, 0, id);
            if !process.is_null() {
                let ptr = if ids.is_empty() { std::ptr::null() } else { ids.as_ptr() };
                if SetProcessDefaultCpuSets(process, ptr, ids.len() as u32) != 0 && !moved.contains(title) {
                    moved.push(*title);
                }
                CloseHandle(process);
            }
        }
    }
    Ok(moved)
}

#[cfg(not(windows))]
pub fn set(pc: &Pc, on: bool) -> Result<Vec<&'static str>, String> {
    spare(pc)?;
    Ok(if on { vec!["Chrome", "Discord", "Spotify", "Steam's window"] } else { vec![] })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::pc::Thread;

    #[test]
    fn background_work_gets_the_cores_a_game_wants_least() {
        let mut pc = Pc::example();
        assert_eq!(spare(&pc).unwrap(), [268, 269, 270, 271], "the last two of eight equal cores");
        for t in &mut pc.threads[8..] {
            *t = Thread { cache_mb: 32, cache: 1, ..*t };
        }
        assert_eq!(spare(&pc).unwrap().len(), 8, "the half without the extra cache");
        pc.threads.truncate(8);
        assert!(spare(&pc).is_err());
    }
}
