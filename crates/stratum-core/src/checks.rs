//! What to fix outside Windows: BIOS settings and memory sticks. These are often worth more than
//! every rule put together.

use serde::Serialize;

use crate::bios::Place;
use crate::pc::Pc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub title: String,
    pub fix: String,
    /// Set when it lives in the BIOS, so Stratum can take you there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bios: Option<Place>,
}

pub fn checks(pc: &Pc) -> Vec<Check> {
    let mut out = Vec::new();
    let maker = pc.board.maker.as_str();
    let mut add = |title: String, fix: &str, bios: Option<Place>| {
        let fix = bios.map_or(fix.into(), |place| format!("{fix} {}", place.path(maker)));
        out.push(Check { title, fix, bios });
    };
    // Boards round speeds, so leave a little room before calling memory slow.
    if pc.memory.speed > 0 && pc.memory.speed * 20 < pc.memory.rated * 19 {
        add(
            format!("Memory runs at {} MT/s but is rated for {}", pc.memory.speed, pc.memory.rated),
            "Turn on XMP or EXPO. It's one setting, and it often helps games more than any Windows change.",
            Some(Place::MemoryProfile),
        );
    }
    if pc.memory.sticks == 1 && !pc.laptop {
        add(
            "Only one memory stick is installed".into(),
            "A second matching stick doubles memory bandwidth. Processors without a large cache gain the most.",
            None,
        );
    }
    if pc.rebar == Some(false) {
        add(
            "Resizable BAR is off".into(),
            "Turn on Above 4G Decoding and Resizable BAR. Many games gain a few percent.",
            Some(Place::Rebar),
        );
    }
    if pc.split_cache() && (!pc.game_bar || !pc.vcache_driver) {
        add(
            "Windows can't tell which cores have the 3D V-Cache".into(),
            "Install AMD's chipset driver and keep Game Bar. Without both, games can run on the slower half of the processor.",
            None,
        );
    }
    if let Some(ac) = pc.anti_cheats.first()
        && !pc.secure_boot
    {
        add(
            format!("Secure Boot is off, and {} can refuse to start without it", ac.name()),
            "Turn on Secure Boot.",
            Some(Place::SecureBoot),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_healthy_pc_gets_no_advice() {
        let mut pc = Pc::example();
        pc.memory.speed = pc.memory.rated;
        pc.rebar = Some(true);
        assert_eq!(checks(&pc), vec![]);
        pc.memory.speed = pc.memory.rated - 2;
        assert_eq!(checks(&pc), vec![], "rounding is not a problem");
        pc.memory.sticks = 1;
        pc.secure_boot = false;
        pc.anti_cheats = vec![crate::catalog::AntiCheat::Vanguard];
        assert_eq!(checks(&pc).len(), 2);
    }
}
