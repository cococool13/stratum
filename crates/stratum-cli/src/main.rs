//! `stratum`, the command line. Reading is open to anyone. Changing Windows needs an administrator.

mod args;
mod ink;
mod tools;

use std::collections::BTreeSet;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;
use std::time::Duration;

use args::{Args, Command, Parsed};
use ink::Ink;
use serde_json::json;
use stratum_core::catalog::{self, Goal, Risk, Takes, Verdict};
use stratum_core::engine::Outcome;
use stratum_core::host::ReadCache;
use stratum_core::trial::{self, Answer};
use stratum_core::{
    Change, Engine, Host, Item, Pc, Plan, REAL, State, bench, checks, drivers, is_admin, ledger, local_host, plan,
    plan_one, plan_some, presentmon,
};

fn main() -> ExitCode {
    let ink = Ink::detect();
    let args = match args::parse_env() {
        Ok(Parsed::Run(a)) => a,
        Ok(Parsed::Print(text)) => {
            println!("{text}");
            return ExitCode::SUCCESS;
        }
        Err(why) => {
            eprintln!("{} {why}", ink.bad("Error:"));
            return ExitCode::from(2);
        }
    };
    match run(args, &ink) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("{} {why}", ink.bad("Error:"));
            ExitCode::FAILURE
        }
    }
}

type Answered = Result<bool, String>;

fn run(args: Args, ink: &Ink) -> Answered {
    let json = args.json;
    match args.command.unwrap_or(Command::Plan) {
        Command::Plan => show_plan(ink, json),
        Command::Apply { rules, file, changed_back } => {
            let rules = match file {
                Some(file) => lines(&file)?,
                None => rules,
            };
            apply(ink, &rules, changed_back, json)
        }
        Command::Undo { rules } => undo(ink, &rules, json),
        Command::Status => status(ink, json),
        Command::Rules { rule } => show_rules(ink, rule.as_deref(), json),
        Command::Myths => show_myths(ink, json),
        Command::Test { rule, game } => test(ink, &rule, game.as_deref(), json),
        Command::Drivers { live: true, .. } => watch_drivers(ink),
        Command::Drivers { seconds, .. } => show_drivers(ink, seconds, json),
        Command::Pc => tools::pc(ink, json),
        Command::Bench => tools::bench(ink, json),
        Command::Gpu { what } => tools::gpu(ink, what, json),
        Command::Bios { tool, what } => tools::bios(ink, tool.as_deref(), what, json),
        Command::Focus => tools::focus(ink),
        Command::Image { out, old_pc, image } => tools::image(ink, image, Some(out), old_pc),
        Command::Second { what } => tools::second(ink, what),
    }
}

/// Rule names from a file, one per line. A line can be empty.
fn lines(file: &std::path::Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let names: Vec<String> = text.split_whitespace().map(Into::into).collect();
    if names.is_empty() { Err(format!("{} names no rules", file.display())) } else { Ok(names) }
}

fn print_json(value: &impl serde::Serialize) -> Answered {
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    serde_json::to_writer_pretty(&mut out, value).map_err(|e| e.to_string())?;
    out.write_all(b"\n").map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    Ok(true)
}

fn look() -> Result<(Pc, Box<dyn Host>, Plan), String> {
    let pc = Pc::read()?;
    let host = local_host();
    let led = ledger::load(&ledger::default_path()).map_err(|e| e.to_string())?;
    let plan = plan(&pc, host.as_ref(), &led);
    if !REAL {
        eprintln!("This isn't Windows, so here is an example PC.\n");
    }
    Ok((pc, host, plan))
}

fn need_windows_fast() -> Result<(), String> {
    if !REAL {
        return Err("Changing settings needs Windows".into());
    }
    if !is_admin() {
        return Err("Changing Windows needs administrator rights. Right-click Terminal, choose Run as administrator, and run this again".into());
    }
    Ok(())
}

fn need_windows(pc: &Pc) -> Result<(), String> {
    if !REAL {
        return Err("Changing settings needs Windows".into());
    }
    if !pc.admin {
        return Err("Changing Windows needs administrator rights. Right-click Terminal, choose Run as administrator, and run this again".into());
    }
    Ok(())
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn show_plan(ink: &Ink, json: bool) -> Answered {
    let (pc, _, plan) = look()?;
    let advice = checks::checks(&pc);
    if json {
        return print_json(&json!({ "pc": pc, "rules": plan.items, "checks": advice }));
    }
    let gpu = pc.gpus.first().map_or("no graphics card found", |g| g.name.as_str());
    println!("{}", ink.bold(&format!("{}, {gpu}", pc.cpu)));
    println!("{}\n", ink.dim(&format!("{} build {}, {} GB memory", pc.windows, pc.build, pc.memory.gb)));
    let todo: Vec<_> = plan.recommended().collect();
    if todo.is_empty() {
        println!("Every recommended setting is already in place.");
    } else {
        println!("{} recommended:", ink.bold(&count(todo.len(), "change")));
        for goal in Goal::ALL {
            let here: Vec<_> = todo.iter().filter(|i| i.rule.goal == goal).collect();
            if !here.is_empty() {
                println!("\n  {}", ink.dim(goal.title()));
            }
            for i in here {
                println!("  {} {}", ink.good("+"), i.rule.title);
            }
        }
    }
    if !advice.is_empty() {
        println!("\n{}", ink.bold("Only you can fix these:"));
        for c in advice {
            println!("\n  {} {}", ink.warn("!"), c.title);
            println!("{}", ink.dim(&ink.wrap(&c.fix, 4)));
        }
    }
    let more = plan.items.iter().filter(|i| i.ready() && !i.rule.recommended).count();
    println!();
    if !todo.is_empty() {
        println!("  stratum apply         {}", ink.dim("make these changes"));
    }
    println!("  stratum rules         {}", ink.dim(&format!("see {more} more you can choose")));
    Ok(true)
}

fn apply(ink: &Ink, names: &[String], changed_back: bool, json: bool) -> Answered {
    let mut selected_rules = Vec::with_capacity(names.len());
    let mut seen_names = std::collections::HashSet::with_capacity(names.len());
    for n in names {
        match catalog::rule(n) {
            Some(r) => {
                if seen_names.insert(r.id) {
                    selected_rules.push(r);
                }
            }
            None => return Err(format!("There is no rule called {n}. Run `stratum rules` to see them all")),
        }
    }
    need_windows_fast()?;
    let mut host = local_host();
    let led_path = ledger::default_path();
    let led = ledger::load(&led_path).map_err(|e| e.to_string())?;

    let items: Vec<Item> = if !selected_rules.is_empty() {
        // Fast path: probe only what these rules actually need, and evaluate only them.
        let pc = Pc::read_for_rules(&selected_rules)?;
        plan_some(&selected_rules, &pc, host.as_ref(), &led).items
    } else if changed_back {
        let engine = Engine::new(host.as_mut(), led_path.clone());
        let drifted: BTreeSet<String> = engine.drift(&led).into_iter().map(|d| d.rule).collect();
        let drifted_rules: Vec<_> = catalog::rules().iter().filter(|r| drifted.contains(r.id)).collect();
        if drifted_rules.is_empty() {
            Vec::new()
        } else {
            let pc = Pc::read_for_rules(&drifted_rules)?;
            plan_some(&drifted_rules, &pc, host.as_ref(), &led).items
        }
    } else {
        let pc = Pc::read()?;
        let mut cached = ReadCache::new(host.as_ref());
        let full = plan(&pc, &cached, &led);
        let engine = Engine::new(&mut cached, led_path.clone());
        let drifted: BTreeSet<String> = engine.drift(&led).into_iter().map(|d| d.rule).collect();
        full.items
            .into_iter()
            .filter(|i| {
                (i.rule.recommended && i.ready() && i.instead.is_none()) || (i.ready() && drifted.contains(i.rule.id))
            })
            .collect()
    };

    // Stream output live in exact input/catalog order while batching all Ready items in one WAL pass.
    let mut ready_batch: Vec<(&str, &[Change])> = Vec::new();
    for item in &items {
        if let State::Ready { changes } = &item.state {
            ready_batch.push((item.rule.id, changes.as_slice()));
        }
    }
    let mut rows = Vec::with_capacity(items.len());
    let (mut good, mut takes) = (true, None::<Takes>);
    let mut cursor = 0usize;
    let flush_non_ready = |cursor: &mut usize, rows: &mut Vec<serde_json::Value>| {
        while *cursor < items.len() {
            let r = items[*cursor].rule;
            match &items[*cursor].state {
                State::Ready { .. } => break,
                State::Set => {
                    let outcome = Outcome::Already;
                    if !json {
                        tell(ink, r.title, &outcome);
                    }
                    rows.push(json!({ "rule": r.id, "outcome": outcome }));
                }
                State::No { why } => {
                    if !json {
                        println!("{} {}  {}", ink.dim("-"), r.title, ink.dim(why));
                    }
                    rows.push(json!({ "rule": r.id, "result": "skipped", "why": why }));
                }
            }
            *cursor += 1;
        }
    };
    if !ready_batch.is_empty() {
        let mut engine = Engine::new(host.as_mut(), led_path);
        engine
            .apply_batch(&ready_batch, |_id, outcome| {
                flush_non_ready(&mut cursor, &mut rows);
                if cursor < items.len() {
                    let r = items[cursor].rule;
                    cursor += 1;
                    if !json {
                        tell(ink, r.title, outcome);
                    }
                    good &= !matches!(outcome, Outcome::Failed { .. });
                    if matches!(outcome, Outcome::Changed { .. }) {
                        takes = takes.max(Some(r.takes));
                    }
                    rows.push(json!({ "rule": r.id, "outcome": outcome }));
                }
            })
            .map_err(|e| e.to_string())?;
    }
    flush_non_ready(&mut cursor, &mut rows);

    if json {
        print_json(&json!({ "rules": rows, "takes": takes }))?;
        return Ok(good);
    }
    match takes {
        None => println!("Nothing needed changing."),
        Some(t) => {
            println!("\n{}. `stratum undo` puts everything back.", ink.bold(when(t)));
        }
    }
    Ok(good)
}

fn when(takes: Takes) -> &'static str {
    match takes {
        Takes::Restart => "Restart to finish",
        Takes::SignIn => "Sign out and back in to finish",
        Takes::Relaunch => "Reopen your games to finish",
        Takes::Now => "Done",
    }
}

fn tell(ink: &Ink, title: &str, outcome: &Outcome) {
    match outcome {
        Outcome::Changed { .. } => println!("{} {title}", ink.good("✓")),
        Outcome::Already => println!("{} {title}  {}", ink.good("✓"), ink.dim("already set")),
        Outcome::Failed { why } => println!("{} {title}\n{}", ink.bad("✗"), ink.wrap(why, 4)),
    }
}

fn title(id: &str) -> &str {
    catalog::rule(id).map_or(id, |r| r.title)
}

fn undo(ink: &Ink, names: &[String], json: bool) -> Answered {
    // Fast path: undo needs neither Pc::read() nor plan().
    need_windows_fast()?;
    let mut host = local_host();
    let mut engine = Engine::new(host.as_mut(), ledger::default_path());
    let rows = if names.is_empty() {
        engine.undo(None).map_err(|e| e.to_string())?
    } else {
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        engine.undo_batch(&refs).map_err(|e| e.to_string())?
    };
    let good = rows.iter().all(|r| !matches!(r.outcome, Outcome::Failed { .. }));
    if json {
        print_json(&rows)?;
        return Ok(good);
    }
    for r in &rows {
        tell(ink, &format!("Put back: {}", title(&r.rule)), &r.outcome);
    }
    match rows.iter().filter_map(|r| catalog::rule(&r.rule)).map(|r| r.takes).max() {
        _ if rows.is_empty() => println!("There is nothing to undo."),
        Some(t) => println!("\n{}.", ink.bold(when(t))),
        None => {}
    }
    Ok(good)
}

fn status(ink: &Ink, json: bool) -> Answered {
    let mut host = local_host();
    let engine = Engine::new(host.as_mut(), ledger::default_path());
    let led = engine.ledger().map_err(|e| e.to_string())?;
    let drift = engine.drift(&led);
    let active: Vec<_> = led.active().map(|(_, e)| e).collect();
    if json {
        return print_json(&json!({ "active": active, "changed_back": drift }));
    }
    if active.is_empty() {
        println!("Stratum hasn't changed anything on this PC.");
        return Ok(true);
    }
    let mut last = "";
    for e in &active {
        if e.rule != last {
            let day = e.at.local_date();
            println!("\n{}  {}", ink.bold(title(&e.rule)), ink.dim(&format!("{}, {day}", e.rule)));
            last = &e.rule;
        }
        println!("  {}", ink.dim(&e.slot.to_string()));
        println!("    {} → {}", e.slot.describe(&e.before), e.slot.describe(&e.after));
        if let Some(d) = drift.iter().find(|d| d.slot == e.slot) {
            println!("    {}", ink.warn(&format!("now {}", d.slot.describe(&d.found))));
        }
    }
    if !drift.is_empty() {
        let s = count(drift.len(), "setting");
        println!(
            "\n{} changed since. `stratum apply` sets {} again.",
            ink.warn(&s),
            if drift.len() == 1 { "it" } else { "them" }
        );
    }
    Ok(true)
}

fn show_rules(ink: &Ink, id: Option<&str>, json: bool) -> Answered {
    let Some(id) = id else {
        let (_, _, plan) = look()?;
        if json {
            return print_json(&plan.items);
        }
        for goal in Goal::ALL {
            println!("\n{}  {}", ink.bold(goal.title()), ink.dim(goal.about()));
            for i in plan.goal(goal) {
                let (mark, note) = match &i.state {
                    State::Set => (ink.good("✓"), String::new()),
                    State::Ready { .. } if i.rule.recommended => (ink.good("+"), String::new()),
                    State::Ready { .. } => (" ".into(), String::new()),
                    State::No { why } => (ink.dim("-"), why.clone()),
                };
                println!("  {mark} {:<22} {}  {}", i.rule.id, i.rule.title, ink.dim(&note));
            }
        }
        println!("\n{}", ink.dim("✓ already set   + recommended   - doesn't fit this PC"));
        println!("{}", ink.dim("stratum rules <name> explains one"));
        return Ok(true);
    };
    let rule = catalog::rule(id).ok_or_else(|| format!("There is no rule called {id}"))?;
    let pc = Pc::read_for_rules(&[rule])?;
    let host = local_host();
    let led = ledger::load(&ledger::default_path()).map_err(|e| e.to_string())?;
    let item = plan_one(rule, &pc, host.as_ref(), &led);
    if !REAL {
        eprintln!("This isn't Windows, so here is an example PC.\n");
    }
    if json {
        return print_json(&item);
    }
    let r = item.rule;
    println!("{}\n\n{}\n", ink.bold(r.title), ink.wrap(r.why, 0));
    if let Some(cost) = r.cost {
        let label = if r.risk == Risk::Security { ink.bad("Risk:") } else { ink.warn("Cost:") };
        println!("{label} {cost}\n");
    }
    println!("{}. {}.", r.takes.label(), r.basis.label());
    if let Some(url) = r.source {
        println!("{}", ink.dim(url));
    }
    println!();
    match &item.state {
        State::Set => println!("Already set on this PC."),
        State::No { why } => println!("{}", ink.wrap(why, 0)),
        State::Ready { changes } => {
            for c in changes {
                println!(
                    "{}\n  {} → {}",
                    ink.dim(&c.slot.to_string()),
                    c.slot.describe(&c.now),
                    c.slot.describe(&c.want)
                );
            }
            println!("\n  stratum apply {id}");
            if r.takes == Takes::Now {
                println!("  stratum test {id}   {}", ink.dim("find out whether it helps on this PC"));
            }
        }
    }
    Ok(true)
}

fn show_myths(ink: &Ink, json: bool) -> Answered {
    if json {
        return print_json(&catalog::myths());
    }
    for m in catalog::myths() {
        let verdict = match m.verdict {
            Verdict::Harmful => ink.bad("Makes things worse"),
            Verdict::NoEffect => ink.warn("Does nothing"),
            Verdict::Depends => ink.warn("Depends on the PC"),
        };
        println!("{}\n{verdict}\n{}\n", ink.bold(m.claim), ink.wrap(m.truth, 0));
    }
    Ok(true)
}

fn test(ink: &Ink, id: &str, game: Option<&str>, json: bool) -> Answered {
    let rule = catalog::rule(id).ok_or_else(|| format!("There is no rule called {id}"))?;
    if rule.takes != Takes::Now {
        return Err("Only rules that work right away can be tested, because a test switches them on and off".into());
    }
    let pc = Pc::read_for_rules(&[rule])?;
    let mut host = local_host();
    let led = ledger::load(&ledger::default_path()).map_err(|e| e.to_string())?;
    let item = plan_one(rule, &pc, host.as_ref(), &led);
    match &item.state {
        State::Set => return Err("It's already on. Undo it first, then test it".into()),
        State::No { why } => return Err(why.clone()),
        State::Ready { .. } => {}
    }
    need_windows(&pc)?;
    let length = Duration::from_secs(if game.is_some() { 30 } else { 5 });
    let mut measure = || match game {
        Some(exe) => presentmon::record(exe, length).map(|f| f.p99_ms),
        None => Ok(bench::wakeup_p99(length)),
    };
    let runs = trial::PAIRS * 2;
    let mut step = |done: usize| {
        if !json {
            eprint!("\r{done} of {runs} runs ");
            let _ = io::stderr().flush();
        }
    };
    step(0);
    let mut engine = Engine::new(host.as_mut(), ledger::default_path());
    let t = trial::run(&mut engine, &item, &mut measure, &mut step).map_err(|e| e.to_string())?;
    if json {
        return print_json(&t);
    }
    let what = if game.is_some() { "ms, slowest 1% of frames" } else { "µs, slowest 1% of thread wake-ups" };
    println!("\r{}\n", ink.bold(item.rule.title));
    println!("  off  {:.2} {}\n  on   {:.2} {}\n", t.off(), ink.dim(what), t.on(), ink.dim(what));
    println!("{}", verdict(t.answer));
    println!("{}", ink.dim(&format!("If it did nothing, you'd see a gap this big {:.0}% of the time.", t.p * 100.0)));
    Ok(true)
}

fn verdict(answer: Answer) -> &'static str {
    match answer {
        Answer::Better => "It helps on this PC, so it stays on.",
        Answer::Worse => "It makes this PC slower, so it's off again.",
        Answer::NoDifference => "No clear difference, so it's off again.",
    }
}

fn driver_table(ink: &Ink, found: &[drivers::Driver]) -> String {
    let mut out = ink.dim("  Longest hold-up    Total  Driver") + "\n";
    for d in found.iter().take(12) {
        let worst = format!("{:>12.0} µs", d.worst_us);
        let worst = if d.slow() { ink.bad(&worst) } else { worst };
        out += &format!("  {worst}  {:>6.1} ms  {}  {}\n", d.total_ms, d.name, ink.dim(d.about()));
    }
    out
}

/// The worst seen so far, until Ctrl+C.
fn watch_drivers(ink: &Ink) -> Answered {
    let mut all: Vec<drivers::Driver> = Vec::new();
    loop {
        drivers::merge(&mut all, drivers::listen(Duration::from_secs(2))?);
        // Clears the screen and starts at the top.
        print!("\x1b[2J\x1b[H{}\nPress Ctrl+C to stop.\n", driver_table(ink, &all));
        let _ = io::stdout().flush();
    }
}

fn show_drivers(ink: &Ink, seconds: u64, json: bool) -> Answered {
    if !json {
        eprintln!("Listening for {seconds} seconds. Play a game or some music now, so there's something to catch.");
    }
    let found = drivers::listen(Duration::from_secs(seconds))?;
    if json {
        return print_json(&found);
    }
    println!("\n{}", driver_table(ink, &found));
    match found.iter().find(|d| d.slow()) {
        Some(d) => println!(
            "{} held up the processor for {:.1} ms. That can cause stutter. Update that driver, or the device's firmware.",
            d.name,
            d.worst_us / 1000.0
        ),
        None => println!("Nothing here is slow enough to cause stutter."),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_well_formed() {
        assert!(args::parse_from(["stratum", "apply", "game-mode", "dark-mode"]).is_ok());
        assert!(args::parse_from(["stratum", "drivers", "--seconds", "0"]).is_err());
    }

    #[test]
    fn a_misspelled_rule_changes_nothing() {
        let ink = Ink::plain();
        assert!(apply(&ink, &["game-mod".into()], false, false).is_err_and(|e| e.contains("game-mod")));
    }
}
