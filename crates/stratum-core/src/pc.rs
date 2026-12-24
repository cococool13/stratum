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
        let json = crate::win::powershell(include_str!("pc.ps1"))?;
        let mut pc: Self = serde_json::from_str(json.trim_start_matches('\u{feff}').trim())
            .map_err(|e| format!("Windows gave an unexpected answer about this PC: {e}"))?;
        pc.threads = crate::win::threads();
        pc.displays = crate::win::displays();
        Ok(pc)
    }

    #[cfg(not(windows))]
    pub fn read() -> Result<Self, String> {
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
}
