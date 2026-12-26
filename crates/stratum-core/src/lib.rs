//! Everything Stratum knows and does. The CLI and the app are two faces on this crate.
//!
//! A rule from [`catalog`] is lowered by [`plan`] into plain changes: one [`slot::Slot`] and the
//! value it should hold. [`engine`] writes those changes through a [`host::Host`] and records the
//! old value in the [`ledger`] before it touches anything, so every change can be put back.

pub mod bench;
pub mod bios;
pub mod catalog;
pub mod checks;
pub mod drivers;
pub mod engine;
pub mod focus;
pub mod gpu;
pub mod host;
pub mod image;
pub mod ledger;
pub mod pc;
pub mod plan;
pub mod presentmon;
#[cfg(windows)]
mod script;
pub mod sha256;
pub mod slot;
pub mod time;
pub mod trial;
#[cfg(windows)]
mod win;

pub use catalog::{Goal, Risk, Rule, Takes, rules};
pub use engine::Engine;
pub use host::{Host, HostError};
pub use pc::Pc;
pub use plan::{Change, Item, Plan, State, plan, plan_one, plan_some};
pub use slot::{Hive, Slot, Value};

/// The host for the machine this runs on. Off Windows it is a simulated example PC, so the whole
/// app can be used and tested without touching anything.
#[cfg(windows)]
pub fn local_host() -> Box<dyn Host> {
    Box::new(win::WinHost::new())
}

#[cfg(not(windows))]
pub fn local_host() -> Box<dyn Host> {
    Box::new(host::SimHost::example())
}

/// Fast administrator check (~5 µs on Windows) without probing hardware or spawning PowerShell.
#[cfg(windows)]
pub fn is_admin() -> bool {
    win::is_admin()
}

#[cfg(not(windows))]
pub fn is_admin() -> bool {
    true
}

/// True when changes made here reach a real Windows install.
pub const REAL: bool = cfg!(windows);
