//! What Stratum needs to know about one PC, and nothing that identifies it.

use serde::{Deserialize, Serialize};

use crate::catalog::{AntiCheat, Target};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    /// The path under `HKLM\SYSTEM\CurrentControlSet\Enum`.
    pub path: String,
    /// The driver version, for graphics cards.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub driver: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub maker: String,
    pub model: String,
    pub bios_maker: String,
    pub bios: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub gb: u32,
    pub sticks: u32,
    pub speed: u32,
    pub rated: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    pub name: String,
    /// Windows' own name for it, such as `\\.\DISPLAY1`.
    pub device: String,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    /// The fastest rate at the current resolution.
    pub max_hz: u32,
}

/// One hardware thread, as Windows' CPU Sets describe it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: u32,
    pub logical: u8,
    pub core: u8,
    /// Higher is faster.
    pub class: u8,
    /// Which last-level cache it sits on, and that cache's size.
    pub cache: u8,
    pub cache_mb: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pc {
    pub windows: String,
    pub build: u32,
    pub cpu: String,
    #[serde(default)]
    pub threads: Vec<Thread>,
    pub gpus: Vec<Device>,
    pub ethernet: Vec<Device>,
    /// NVMe drives.
    pub storage: Vec<Device>,
    /// The USB controllers that mice are plugged into.
    pub mouse_usb: Vec<String>,
    #[serde(default)]
    pub displays: Vec<Display>,
    pub memory: Memory,
    pub board: Board,
    /// Where Steam, Epic and Riot keep their games.
    pub game_folders: Vec<String>,
    pub laptop: bool,
    pub admin: bool,
    /// Set when Stratum runs as a different account than the one signed in.
    pub running_as: Option<String>,
    pub rebar: Option<bool>,
    pub secure_boot: bool,
    /// The Windows drive is encrypted, so BIOS changes can ask for the recovery key.
    pub bitlocker: bool,
    pub tamper_protection: bool,
    pub game_bar: bool,
    pub vcache_driver: bool,
    pub anti_cheats: Vec<AntiCheat>,
}

impl Pc {
    #[cfg(windows)]
    pub fn read() -> Result<Self, String> {
        Ok(crate::win::read_pc())
    }

    #[cfg(not(windows))]
    pub fn read() -> Result<Self, String> {
        Ok(Self::example())
    }

    /// Reads only the hardware/OS facts needed to evaluate `selected` rules.
    #[cfg(windows)]
    pub fn read_for_rules(selected: &[&crate::catalog::Rule]) -> Result<Self, String> {
        Ok(crate::win::read_pc_for_rules(selected))
    }

    #[cfg(not(windows))]
    pub fn read_for_rules(_selected: &[&crate::catalog::Rule]) -> Result<Self, String> {
        Ok(Self::example())
    }

    /// True when some cores are faster than others.
    pub fn hybrid(&self) -> bool {
        self.threads.iter().any(|t| t.class != self.threads[0].class)
    }

    /// True for Ryzen parts where only one of two core groups has 3D V-Cache.
    pub fn split_cache(&self) -> bool {
        !self.hybrid()
            && self.cpu.contains("X3D")
            && self.threads.iter().any(|t| t.cache_mb != self.threads[0].cache_mb)
    }

    /// The threads a game should live on, when they are not all alike.
    pub fn best_threads(&self) -> Vec<&Thread> {
        let class = self.threads.iter().map(|t| t.class).max().unwrap_or(0);
        let fast = || self.threads.iter().filter(|t| t.class == class);
        let cache = fast().map(|t| t.cache_mb).max().unwrap_or(0);
        fast().filter(|t| t.cache_mb == cache).collect()
    }

    /// One thread on each good core after the first, for work that should stay out of the way.
    pub fn spare_cores(&self) -> impl Iterator<Item = u8> {
        let mut last = self.threads.first().map(|t| t.core);
        self.best_threads()
            .into_iter()
            .filter(move |t| {
                let fresh = last != Some(t.core) && t.core != 0;
                last = Some(t.core);
                fresh
            })
            .map(|t| t.logical)
            .filter(|n| *n < 64)
            .collect::<Vec<_>>()
            .into_iter()
    }

    pub fn targets(&self, target: Target) -> Box<dyn Iterator<Item = &str> + '_> {
        match target {
            Target::Gpu => Box::new(self.gpus.iter().map(|d| d.path.as_str())),
            Target::Ethernet => Box::new(self.ethernet.iter().map(|d| d.path.as_str())),
            Target::Storage => Box::new(self.storage.iter().map(|d| d.path.as_str())),
            Target::MouseUsb => Box::new(self.mouse_usb.iter().map(String::as_str)),
        }
    }

    /// A made-up gaming PC, used in tests and wherever Stratum runs outside Windows.
    pub fn example() -> Self {
        let device = |name: &str, id: &str| Device {
            name: name.into(),
            path: format!(r"PCI\{id}\EXAMPLE"),
            driver: String::new(),
        };
        let threads = (0..16)
            .map(|n| Thread { id: 256 + u32::from(n), logical: n, core: n & !1, class: 0, cache: 0, cache_mb: 96 })
            .collect();
        Self {
            windows: "Windows 11 Pro".into(),
            build: 26200,
            cpu: "AMD Ryzen 7 9800X3D".into(),
            threads,
            gpus: vec![Device {
                driver: "32.0.16.1062".into(),
                ..device("NVIDIA GeForce RTX 5080", "VEN_10DE&DEV_2C02")
            }],
            ethernet: vec![device("Realtek Gaming 2.5GbE", "VEN_10EC&DEV_8125")],
            storage: vec![device("Samsung SSD 990 PRO 2TB", "VEN_144D&DEV_A80C")],
            mouse_usb: vec![r"PCI\VEN_1022&DEV_15B6\EXAMPLE".into()],
            displays: vec![Display {
                name: "Main display".into(),
                device: r"\\.\DISPLAY1".into(),
                width: 2560,
                height: 1440,
                hz: 60,
                max_hz: 240,
            }],
            memory: Memory { gb: 32, sticks: 2, speed: 4800, rated: 6000 },
            board: Board {
                maker: "Micro-Star International Co., Ltd.".into(),
                model: "MAG X870 TOMAHAWK WIFI".into(),
                bios_maker: "American Megatrends International, LLC.".into(),
                bios: "1.A40".into(),
            },
            game_folders: vec![r"D:\SteamLibrary\steamapps\common".into()],
            laptop: false,
            admin: true,
            running_as: None,
            rebar: Some(false),
            secure_boot: true,
            bitlocker: false,
            tamper_protection: true,
            game_bar: true,
            vcache_driver: true,
            anti_cheats: vec![],
        }
    }
}

/// Parses SMBIOS Type 0 (BIOS), Type 2 (Baseboard), Type 3 (Chassis), and Type 17 (Memory Device)
/// directly from a raw `GetSystemFirmwareTable('RSMB')` buffer.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn parse_smbios(raw: &[u8]) -> (Board, Memory, bool) {
    let mut board = Board::default();
    let mut laptop = false;
    let mut total_mb: u64 = 0;
    let mut sticks: u32 = 0;
    let mut min_speed: u32 = 0;
    let mut min_rated: u32 = 0;

    if raw.len() <= 8 {
        return (board, Memory::default(), false);
    }
    let table_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let data = &raw[8..raw.len().min(8 + table_len)];
    let mut i = 0usize;

    while i + 4 <= data.len() {
        let kind = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        let body = &data[i..i + len];
        // Collect string table following the formatted area (terminated by `\0\0`).
        let mut s_pos = i + len;
        let mut strings: Vec<std::borrow::Cow<'_, str>> = Vec::new();
        if s_pos + 1 < data.len() && data[s_pos] == 0 && data[s_pos + 1] == 0 {
            s_pos += 2;
        } else {
            while s_pos < data.len() {
                if data[s_pos] == 0 {
                    s_pos += 1;
                    break;
                }
                let start = s_pos;
                while s_pos < data.len() && data[s_pos] != 0 {
                    s_pos += 1;
                }
                let lossy = String::from_utf8_lossy(&data[start..s_pos]);
                strings.push(match lossy {
                    std::borrow::Cow::Borrowed(s) => std::borrow::Cow::Borrowed(s.trim()),
                    std::borrow::Cow::Owned(s) => std::borrow::Cow::Owned(s.trim().to_owned()),
                });
                if s_pos < data.len() {
                    s_pos += 1;
                }
            }
        }
        let str_at = |offset: usize| -> String {
            let idx = body.get(offset).copied().unwrap_or(0) as usize;
            idx.checked_sub(1).and_then(|k| strings.get(k)).map(|s| s.as_ref().to_owned()).unwrap_or_default()
        };

        match kind {
            // Type 0: BIOS Information
            0 => {
                if board.bios_maker.is_empty() {
                    board.bios_maker = str_at(0x04);
                }
                if board.bios.is_empty() {
                    board.bios = str_at(0x05);
                }
            }
            // Type 2: Baseboard Information
            2 => {
                if board.maker.is_empty() {
                    board.maker = str_at(0x04);
                }
                if board.model.is_empty() {
                    board.model = str_at(0x05);
                }
            }
            // Type 3: System Enclosure / Chassis
            3 if body.len() > 0x05 => {
                // Bit 7 is chassis lock; bits 6:0 are chassis type (8..=11, 14, 30..=32 = portable/laptop).
                let chassis = body[0x05] & 0x7f;
                if matches!(chassis, 8 | 9 | 10 | 11 | 14 | 30 | 31 | 32) {
                    laptop = true;
                }
            }
            // Type 17: Memory Device (DSP0134 section 7.18)
            17 if body.len() >= 0x0e => {
                let raw_size = u16::from_le_bytes([body[0x0c], body[0x0d]]);
                if raw_size != 0 && raw_size != 0xffff {
                    let mb = if raw_size == 0x7fff && body.len() >= 0x20 {
                        u64::from(u32::from_le_bytes([body[0x1c], body[0x1d], body[0x1e], body[0x1f]]) & 0x7fff_ffff)
                    } else if raw_size & 0x8000 != 0 {
                        u64::from(raw_size & 0x7fff) / 1024
                    } else {
                        u64::from(raw_size)
                    };
                    if mb > 0 {
                        total_mb += mb;
                        sticks += 1;
                        if body.len() >= 0x17 {
                            let rated = u32::from(u16::from_le_bytes([body[0x15], body[0x16]]));
                            if rated > 0 && rated != 0xffff {
                                min_rated = if min_rated == 0 { rated } else { min_rated.min(rated) };
                            }
                        }
                        if body.len() >= 0x22 {
                            let cfg = u32::from(u16::from_le_bytes([body[0x20], body[0x21]]));
                            if cfg > 0 && cfg != 0xffff {
                                min_speed = if min_speed == 0 { cfg } else { min_speed.min(cfg) };
                            }
                        }
                    }
                }
            }
            // Type 127: End-of-table
            127 => break,
            _ => {}
        }
        i = s_pos;
    }

    let gb = ((total_mb + 512) / 1024) as u32;
    (board, Memory { gb, sticks, speed: min_speed, rated: min_rated }, laptop)
}

/// Cleans a CPU brand string the same way `pc.ps1` did: strips `(R)` / `(TM)` and collapses spaces.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn clean_cpu_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"(R)") {
            i += 3;
            continue;
        }
        if bytes[i..].starts_with(b"(TM)") {
            i += 4;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Extracts `"path" "<dir>"` values from Steam's `libraryfolders.vdf` without regex.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn parse_steam_vdf(vdf: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("\"path\"") else { continue };
        let Some((_, after_q)) = rest.split_once('"') else { continue };
        let Some((val, _)) = after_q.split_once('"') else { continue };
        if !val.is_empty() {
            out.push(val.replace("\\\\", "\\"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu(name: &str, layout: &[(u8, u8, u32, usize)]) -> Pc {
        let mut pc = Pc { cpu: name.into(), threads: vec![], ..Pc::example() };
        for &(class, cache, cache_mb, count) in layout {
            for _ in 0..count {
                let n = u8::try_from(pc.threads.len()).unwrap_or(u8::MAX);
                pc.threads.push(Thread { id: 256 + u32::from(n), logical: n, core: n & !1, class, cache, cache_mb });
            }
        }
        pc
    }

    #[test]
    fn processors_are_told_apart_by_layout() {
        let split = cpu("AMD Ryzen 9 9950X3D", &[(0, 0, 96, 16), (0, 1, 32, 16)]);
        assert!(split.split_cache() && !split.hybrid());
        assert_eq!(split.best_threads().len(), 16);
        // Both halves have the extra cache, so there is nothing to steer.
        let both = cpu("AMD Ryzen 9 9950X3D2", &[(0, 0, 96, 16), (0, 1, 96, 16)]);
        assert!(!both.split_cache());
        let intel = cpu("Intel Core Ultra 9 285K", &[(1, 0, 36, 8), (0, 0, 36, 16)]);
        assert!(intel.hybrid() && !intel.split_cache());
        assert_eq!(intel.best_threads().len(), 8);
        assert_eq!(intel.spare_cores().collect::<Vec<_>>(), [2, 4, 6]);
        assert_eq!(cpu("none", &[]).spare_cores().count(), 0);
    }

    #[test]
    fn smbios_and_steam_parsers_handle_real_layouts() {
        // Build a synthetic RawSMBIOSData buffer with Type 0, Type 2, Type 3 (desktop), and two Type 17 DIMMs.
        let mut tbl = Vec::new();
        // Type 0 (len 6): vendor=1, version=2
        tbl.extend_from_slice(&[0, 6, 0, 0, 1, 2]);
        tbl.extend_from_slice(b"American Megatrends\x001.A40\x00\x00");
        // Type 2 (len 6): maker=1, product=2
        tbl.extend_from_slice(&[2, 6, 1, 0, 1, 2]);
        tbl.extend_from_slice(b"MSI\0MAG X870\0\0");
        // Type 3 (len 6): chassis=3 (desktop)
        tbl.extend_from_slice(&[3, 6, 2, 0, 0, 3, 0, 0]);
        // Type 17 x2 (len 0x22): 16384 MB each, rated 6000, configured 4800
        for _ in 0..2 {
            let mut m = [0u8; 0x22];
            m[0] = 17;
            m[1] = 0x22;
            m[0x0c..0x0e].copy_from_slice(&16384u16.to_le_bytes());
            m[0x15..0x17].copy_from_slice(&6000u16.to_le_bytes());
            m[0x20..0x22].copy_from_slice(&4800u16.to_le_bytes());
            tbl.extend_from_slice(&m);
            tbl.extend_from_slice(&[0, 0]);
        }
        let mut raw = vec![0, 3, 4, 0];
        raw.extend_from_slice(&(tbl.len() as u32).to_le_bytes());
        raw.extend_from_slice(&tbl);

        let (board, mem, laptop) = parse_smbios(&raw);
        assert_eq!(board.bios_maker, "American Megatrends");
        assert_eq!(board.bios, "1.A40");
        assert_eq!(board.maker, "MSI");
        assert_eq!(board.model, "MAG X870");
        assert_eq!(mem, Memory { gb: 32, sticks: 2, speed: 4800, rated: 6000 });
        assert!(!laptop);

        assert_eq!(clean_cpu_name("Intel(R) Core(TM)  Ultra 9   285K "), "Intel Core Ultra 9 285K");
        assert_eq!(
            parse_steam_vdf("{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}"),
            vec![r"D:\SteamLibrary"]
        );
    }
}
