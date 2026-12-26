//! Installs a graphics driver without the software that comes with it, and can go back.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::pc::Pc;

/// What is there to work with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    /// The newest driver in Downloads, or empty.
    pub package: String,
    /// The maker's add-ons that are installed now.
    pub extras: Vec<String>,
    /// There is an earlier driver to go back to.
    pub undo: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {
    pub old: String,
    pub new: String,
    pub restart: bool,
    pub removed: Vec<String>,
}

/// The maker's download page for this PC's card.
pub fn download(pc: &Pc) -> Option<&'static str> {
    let has = |vendor: &str| pc.gpus.iter().any(|g| g.path.contains(vendor));
    if has("VEN_10DE") {
        Some("https://www.nvidia.com/en-us/drivers/")
    } else if has("VEN_1002") {
        Some("https://www.amd.com/en/support/download/drivers.html")
    } else {
        None
    }
}

/// The card this works on: the first one from NVIDIA or AMD.
#[cfg_attr(not(windows), allow(dead_code))]
fn card(pc: &Pc) -> Result<&str, String> {
    let known = |g: &&crate::pc::Device| ["VEN_10DE", "VEN_1002"].iter().any(|v| g.path.contains(v));
    let card = pc.gpus.iter().find(known).ok_or("This works with NVIDIA and AMD graphics cards")?;
    Ok(&card.path)
}

#[cfg(windows)]
fn run<T: for<'de> Deserialize<'de>>(
    pc: &Pc,
    job: &str,
    more: &[&std::ffi::OsStr],
    step: &mut dyn FnMut(&str),
) -> Result<T, String> {
    let work = crate::ledger::home().join("work");
    let mut args: Vec<std::ffi::OsString> =
        ["-Do", job, "-Device", card(pc)?, "-Work"].into_iter().map(Into::into).collect();
    args.push(work.into());
    args.extend(more.iter().map(|a| (*a).to_owned()));
    let json = crate::script::run("gpu.ps1", include_str!("gpu.ps1"), &args, step)?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// Native Rust discovery (~0.5 ms vs ~800 ms PowerShell spawn).
#[cfg(windows)]
pub fn find(pc: &Pc) -> Result<Package, String> {
    crate::win::gpu_find(card(pc)?)
}

/// Installs only the driver from `package`. With `extras`, also removes the maker's add-ons.
#[cfg(windows)]
pub fn install(pc: &Pc, package: &Path, extras: bool, step: &mut dyn FnMut(&str)) -> Result<Done, String> {
    let mut more = vec!["-Package".as_ref(), package.as_os_str()];
    if extras {
        more.push("-Extras".as_ref());
    }
    run(pc, "install", &more, step)
}

#[cfg(windows)]
pub fn undo(pc: &Pc, step: &mut dyn FnMut(&str)) -> Result<Done, String> {
    run(pc, "undo", &[], step)
}

#[cfg(not(windows))]
pub fn find(_: &Pc) -> Result<Package, String> {
    Ok(Package {
        package: r"C:\Users\You\Downloads\621.47-desktop-win10-win11-64bit-international-dch-whql.exe".into(),
        extras: vec!["NVIDIA App".into(), "NVIDIA FrameView SDK".into()],
        undo: false,
    })
}

#[cfg(not(windows))]
pub fn install(_: &Pc, _: &Path, _: bool, _: &mut dyn FnMut(&str)) -> Result<Done, String> {
    Err("Installing a driver needs Windows".into())
}

#[cfg(not(windows))]
pub fn undo(_: &Pc, _: &mut dyn FnMut(&str)) -> Result<Done, String> {
    Err("Going back to a driver needs Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_with_a_known_maker_is_picked() {
        let mut pc = Pc::example();
        let ours = pc.gpus[0].path.clone();
        pc.gpus.insert(0, crate::pc::Device { path: r"PCI\VEN_8086&DEV_A780\X".into(), ..pc.gpus[0].clone() });
        assert_eq!(card(&pc), Ok(ours.as_str()));
        assert!(download(&pc).is_some_and(|u| u.contains("nvidia")));
        pc.gpus.truncate(1);
        assert!(card(&pc).is_err() && download(&pc).is_none());
    }
}
