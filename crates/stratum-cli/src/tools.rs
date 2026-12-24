//! The commands beyond plain settings: graphics drivers, the BIOS, custom Windows and game focus.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

use clap::{Args, Subcommand};
use serde_json::json;
use stratum_core::bios::{self, Edit, Question};
use stratum_core::image::{self, DOWNLOAD, Image};
use stratum_core::{Pc, bench as measure, catalog, focus as cores, gpu as driver};

use crate::ink::Ink;
use crate::{Answered, need_windows, print_json};

#[derive(Subcommand)]
pub enum Gpu {
    /// Install the driver from this file, or the newest one in Downloads
    Install {
        file: Option<PathBuf>,
        /// Leave the maker's add-ons that are already installed
        #[arg(long)]
        keep_extras: bool,
    },
    /// Go back to the driver from before
    Undo,
}

#[derive(Subcommand)]
pub enum Bios {
    /// List settings, or only those with this text in the name
    List { text: Option<String> },
    /// Change a setting, or make one of the suggested changes by its name
    Set { setting: String, option: Option<String> },
    /// Put back every BIOS setting Stratum changed
    Undo,
    /// Restart straight into the BIOS menu
    Open,
}

#[derive(Args)]
pub struct Custom {
    /// The Windows ISO you downloaded from Microsoft [default: the newest one in Downloads]
    #[arg(long)]
    iso: Option<PathBuf>,
    #[arg(long, default_value = "Windows 11 Pro")]
    edition: String,
    /// Name for the local account
    #[arg(long, default_value = "Player")]
    account: String,
    /// Leave out this PC's drivers
    #[arg(long)]
    no_drivers: bool,
    /// Also leave out OneDrive, old tools and leftover update files
    #[arg(long)]
    lean: bool,
    /// Rules to include instead of the recommended ones
    rules: Vec<String>,
}

#[derive(Subcommand)]
pub enum Second {
    /// Make it from Microsoft's ISO
    Make(Custom),
    /// Restart into it once
    Start,
    /// Throw away everything done in it and go back to the clean copy
    Reset,
    /// Delete it
    Remove,
}

fn steps(ink: &Ink) -> impl FnMut(&str) {
    let dot = ink.dim("·");
    move |step| println!("{dot} {step}")
}

pub fn pc(ink: &Ink, json: bool) -> Answered {
    let pc = Pc::read()?;
    if json {
        return print_json(&pc);
    }
    let yes = |b: bool| if b { "On" } else { "Off" }.to_string();
    let mut rows = vec![
        ("Windows", format!("{} build {}", pc.windows, pc.build)),
        ("Processor", format!("{}, {} threads", pc.cpu, pc.threads.len())),
        (
            "Memory",
            match pc.memory.speed {
                0 => format!("{} GB", pc.memory.gb),
                speed => format!(
                    "{} GB, {} sticks at {speed} MT/s (rated {})",
                    pc.memory.gb, pc.memory.sticks, pc.memory.rated
                ),
            },
        ),
    ];
    rows.extend(pc.gpus.iter().map(|g| ("Graphics", format!("{} {}", g.name, g.driver))));
    rows.extend(
        pc.displays
            .iter()
            .map(|d| ("Screen", format!("{}, {} × {} at {} Hz (up to {})", d.name, d.width, d.height, d.hz, d.max_hz))),
    );
    rows.extend(pc.storage.iter().map(|d| ("SSD", d.name.clone())));
    rows.extend(pc.ethernet.iter().map(|d| ("Network", d.name.clone())));
    rows.push((
        "Board",
        format!("{} {}, BIOS {} by {}", pc.board.maker, pc.board.model, pc.board.bios, pc.board.bios_maker),
    ));
    rows.push(("Resizable BAR", pc.rebar.map_or("Unknown".into(), yes)));
    rows.push(("Secure Boot", yes(pc.secure_boot)));
    if !pc.anti_cheats.is_empty() {
        rows.push(("Anti-cheat", pc.anti_cheats.iter().map(|a| a.name()).collect::<Vec<_>>().join(", ")));
    }
    for (name, value) in rows {
        println!("{:<14} {value}", ink.dim(&format!("{name:<14}")));
    }
    Ok(true)
}

pub fn bench(ink: &Ink, json: bool) -> Answered {
    let mut trips = measure::wakeups(Duration::from_secs(8));
    let typical = measure::percentile(&mut trips, 0.5);
    let slowest = measure::percentile(&mut trips, 0.99);
    let memory = measure::memory_ns();
    if json {
        return print_json(
            &json!({ "wakeup_us": { "typical": typical, "slowest_1_percent": slowest }, "memory_ns": memory }),
        );
    }
    println!("{typical:>8.1} µs  {}", ink.dim("to wake a waiting thread, typical"));
    println!("{slowest:>8.1} µs  {}", ink.dim("the slowest 1% of wake-ups"));
    println!("{memory:>8.1} ns  {}", ink.dim("for one read from memory"));
    println!(
        "\n{}",
        ink.wrap("Lower is better. These move a little every time, so use `stratum test` to compare two settings.", 0)
    );
    Ok(true)
}

pub fn gpu(ink: &Ink, what: Option<Gpu>, json: bool) -> Answered {
    let pc = Pc::read()?;
    let done = match what {
        None => {
            let found = driver::find(&pc)?;
            if json {
                return print_json(&found);
            }
            for g in &pc.gpus {
                println!("{}  {}", ink.bold(&g.name), ink.dim(&g.driver));
            }
            if !found.extras.is_empty() {
                println!("Installed next to it: {}", found.extras.join(", "));
            }
            if found.package.is_empty() {
                println!(
                    "\nThere is no driver in Downloads yet. Get one from {}",
                    driver::download(&pc).unwrap_or("the maker")
                );
            } else {
                println!("\n  stratum gpu install  {}", ink.dim(&format!("only the driver from {}", found.package)));
            }
            if found.undo {
                println!("  stratum gpu undo     {}", ink.dim("go back to the driver from before"));
            }
            return Ok(true);
        }
        Some(Gpu::Install { file, keep_extras }) => {
            need_windows(&pc)?;
            let file = match file {
                Some(file) => std::path::absolute(&file).unwrap_or(file),
                None => driver::find(&pc)?.package.into(),
            };
            if !file.is_file() {
                return Err(format!(
                    "There is no driver to install. Download one from {}",
                    driver::download(&pc).unwrap_or("the maker")
                ));
            }
            driver::install(&pc, &file, !keep_extras, &mut steps(ink))?
        }
        Some(Gpu::Undo) => {
            need_windows(&pc)?;
            driver::undo(&pc, &mut steps(ink))?
        }
    };
    if json {
        return print_json(&done);
    }
    println!("\n{} → {}", done.old, ink.bold(&done.new));
    if done.restart {
        println!("Restart to finish.");
    }
    Ok(true)
}

/// The setting and option a person meant.
fn choose(q: &[Question], name: &str, option: &str) -> Result<Edit, String> {
    let same: Vec<_> = q.iter().filter(|q| q.key == name || q.name.eq_ignore_ascii_case(name)).collect();
    let [one] = same[..] else {
        return Err(match same.len() {
            0 => format!("There is no BIOS setting called {name}. Run `stratum bios list` to see them"),
            _ => format!(
                "{name} is there more than once. Use one of these full names instead:\n{}",
                same.iter().map(|q| q.key.as_str()).collect::<Vec<_>>().join("\n")
            ),
        });
    };
    let picked = one.options.iter().find(|o| o.label.eq_ignore_ascii_case(option)).ok_or_else(|| {
        let all: Vec<_> = one.options.iter().map(|o| o.label.as_str()).collect();
        format!("{name} can be: {}", all.join(", "))
    })?;
    Ok(Edit { key: one.key.clone(), code: picked.code.clone() })
}

pub fn bios(ink: &Ink, tool: Option<&Path>, what: Option<Bios>, json: bool) -> Answered {
    if let Some(Bios::Open) = what {
        need_windows(&Pc::read()?)?;
        return bios::restart_into().map(|()| true);
    }
    let pc = Pc::read()?;
    let mut quiet = |_: &str| {};
    let now = match what {
        None | Some(Bios::List { .. } | Bios::Open) => bios::read(&pc, tool, &mut quiet)?,
        Some(Bios::Undo) => {
            need_windows(&pc)?;
            bios::undo(&pc, tool, &mut steps(ink))?
        }
        Some(Bios::Set { ref setting, ref option }) => {
            let now = bios::read(&pc, tool, &mut quiet)?;
            let edits = match (option, now.advice.iter().find(|a| a.id == setting)) {
                (None, Some(a)) => a.edits.clone(),
                (None, None) => {
                    return Err(format!(
                        "Say what {setting} should be, or use one of the suggestions from `stratum bios`"
                    ));
                }
                (Some(option), _) => vec![choose(&now.questions, setting, option)?],
            };
            need_windows(&pc)?;
            bios::change(&pc, tool, &edits, &mut steps(ink))?
        }
    };
    if json {
        return print_json(&now);
    }
    if let Some(Bios::List { text }) = &what {
        let text = text.as_deref().unwrap_or_default().to_ascii_lowercase();
        for q in now.questions.iter().filter(|q| q.name.to_ascii_lowercase().contains(&text)) {
            let options =
                q.options.iter().map(|o| if o.code == q.now { ink.bold(&o.label) } else { ink.dim(&o.label) });
            println!("{}  {}", q.name, options.collect::<Vec<_>>().join(&ink.dim(" / ")));
        }
        return Ok(true);
    }
    for a in &now.advice {
        let (mark, note) = match (a.edits.is_empty(), a.recommended) {
            (true, _) => (ink.good("✓"), "already set"),
            (_, true) => (ink.good("+"), "recommended"),
            _ => (" ".into(), ""),
        };
        println!("{mark} {:<14} {}  {}", a.id, a.title, ink.dim(note));
        println!("{}", ink.dim(&ink.wrap(a.cost.unwrap_or(a.why), 17)));
    }
    if !now.changed.is_empty() {
        println!("\n{}", ink.bold("Changed by Stratum:"));
        for c in &now.changed {
            println!("  {}  {} → {}", c.name, c.before, c.after);
        }
        println!("Changes take effect at the next start. `stratum bios undo` puts them back.");
    }
    Ok(true)
}

/// Programs that start later are picked up every 15 seconds.
pub fn focus(ink: &Ink) -> Answered {
    let pc = Pc::read()?;
    cores::spare(&pc)?;
    need_windows(&pc)?;
    let (stop, stopped) = channel();
    std::thread::spawn(move || {
        let _ = io::stdin().read_line(&mut String::new());
        let _ = stop.send(());
    });
    let mut last = Vec::new();
    println!("Background apps now stay off your game's cores. Press Enter to stop.");
    loop {
        let moved = cores::set(&pc, true)?;
        if moved != last {
            println!("{} {}", ink.dim("·"), moved.join(", "));
            last = moved;
        }
        if !matches!(stopped.recv_timeout(Duration::from_secs(15)), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
            break;
        }
    }
    cores::set(&pc, false)?;
    println!("Everything can use every core again.");
    Ok(true)
}

pub fn image(ink: &Ink, custom: Custom, out: Option<PathBuf>, old_pc: bool) -> Answered {
    let Custom { iso, edition, account, no_drivers, lean, rules } = custom;
    let full = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
    let iso = iso.or_else(image::newest_iso).ok_or(format!("Download the Windows ISO from {DOWNLOAD} first"))?;
    let iso = full(iso);
    if !iso.is_file() {
        return Err(format!("There is no file at {}. Download Windows from {DOWNLOAD}", iso.display()));
    }
    let rules = if rules.is_empty() {
        catalog::rules().iter().filter(|r| r.recommended).map(|r| r.id.clone()).collect()
    } else {
        rules
    };
    let second = out.is_none();
    let image = Image { iso, out: out.map(full), edition, account, drivers: !no_drivers, lean, old_pc, rules };
    if let Some(why) = image.problem() {
        return Err(why);
    }
    need_windows(&Pc::read()?)?;
    image.build(&mut steps(ink))?;
    if second {
        println!("\n{}", ink.bold("Your second Windows is ready."));
        println!("`stratum second start` restarts into it once. The start menu at power-on lists both.");
    } else {
        println!("\n{}", ink.bold("Your Windows installer is ready."));
        println!("Write it to a USB stick with Rufus, and start the PC from it. Setup asks which disk to use.");
    }
    Ok(true)
}

pub fn second(ink: &Ink, what: Second) -> Answered {
    if let Second::Make(custom) = what {
        return image(ink, custom, None, false);
    }
    need_windows(&Pc::read()?)?;
    let found = image::Second::find().ok_or("There is no second Windows on this PC")?;
    match what {
        Second::Start => found.start()?,
        Second::Reset => found.reset(&mut steps(ink))?,
        Second::Remove => found.remove(&mut steps(ink))?,
        Second::Make(_) => {}
    }
    Ok(true)
}
