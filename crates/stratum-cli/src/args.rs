//! Zero-dependency command-line parser (replaces `clap` + 16 subcrates + proc-macro derive).
//! Walks tokens in strict grammar order so option values are never eaten by global flags,
//! boolean flags reject `=value`, duplicates fail cleanly, and nested subcommand `--help` works.

use std::path::PathBuf;

use crate::tools;

pub const VERSION: &str = concat!("stratum ", env!("CARGO_PKG_VERSION"));

pub struct Args {
    pub command: Option<Command>,
    pub json: bool,
}

pub enum Command {
    Plan,
    Apply { rules: Vec<String>, file: Option<PathBuf>, changed_back: bool },
    Undo { rules: Vec<String> },
    Status,
    Rules { rule: Option<String> },
    Myths,
    Test { rule: String, game: Option<String> },
    Drivers { seconds: u64, live: bool },
    Pc,
    Bench,
    Gpu { what: Option<tools::Gpu> },
    Bios { tool: Option<PathBuf>, what: Option<tools::Bios> },
    Focus,
    Image { out: PathBuf, old_pc: bool, image: tools::Custom },
    Second { what: tools::Second },
}

pub enum Parsed {
    Run(Args),
    Print(String),
}

const ROOT_HELP: &str = "\
Tune Windows for games, and undo any of it exactly.

Usage: stratum [OPTIONS] [COMMAND]

Commands:
  plan     Show what Stratum would change on this PC (the default)
  apply    Make the recommended changes, or only the rules you name
  undo     Put everything back, or only the rules you name
  status   Show what Stratum has changed, and what Windows changed back
  rules    List every rule, or explain one
  myths    Popular tweaks that do nothing or make things worse
  test     Find out whether a rule helps on this PC, and keep it only if it does
  drivers  Find drivers that cause stutter or crackling sound
  pc       Show what Stratum found out about this PC
  bench    Measure how quickly Windows and memory respond (takes about 10 seconds)
  gpu      Install a graphics driver without the software that comes with it
  bios     Read and change BIOS settings from Windows
  focus    Keep background apps off your game's cores until you press Enter
  image    Build a Windows installer with your choices already in it
  second   Put a second, custom Windows next to this one, without changing any partition

Options:
      --json     Print JSON instead of text
  -h, --help     Print help
  -V, --version  Print version

Run it with no command to see what it would change. Nothing changes until you run `stratum apply`.";

fn sub_help(cmd: &str, sub: Option<&str>) -> Option<&'static str> {
    Some(match (cmd, sub) {
        ("plan", None) => "Show what Stratum would change on this PC (the default)\n\nUsage: stratum plan [--json]",
        ("apply", None) => {
            "Make the recommended changes, or only the rules you name\n\nUsage: stratum apply [--file <FILE> | --changed-back | <RULES>...]"
        }
        ("undo", None) => "Put everything back, or only the rules you name\n\nUsage: stratum undo [RULES]...",
        ("status", None) => "Show what Stratum has changed, and what Windows changed back\n\nUsage: stratum status [--json]",
        ("rules", None) => "List every rule, or explain one\n\nUsage: stratum rules [RULE]",
        ("myths", None) => "Popular tweaks that do nothing or make things worse\n\nUsage: stratum myths [--json]",
        ("test", None) => {
            "Find out whether a rule helps on this PC, and keep it only if it does\n\nUsage: stratum test [--game <EXE>] <RULE>"
        }
        ("drivers", None) => {
            "Find drivers that cause stutter or crackling sound\n\nUsage: stratum drivers [--seconds <1..=600> | --live]"
        }
        ("pc", None) => "Show what Stratum found out about this PC\n\nUsage: stratum pc [--json]",
        ("bench", None) => {
            "Measure how quickly Windows and memory respond (takes about 10 seconds)\n\nUsage: stratum bench [--json]"
        }
        ("gpu", None) => {
            "Install a graphics driver without the software that comes with it\n\nUsage: stratum gpu [install [--keep-extras] [FILE] | undo]"
        }
        ("gpu", Some("install")) => {
            "Install the driver from this file, or the newest one in Downloads\n\nUsage: stratum gpu install [--keep-extras] [FILE]"
        }
        ("gpu", Some("undo")) => "Go back to the driver from before\n\nUsage: stratum gpu undo",
        ("bios", None) => {
            "Read and change BIOS settings from Windows\n\nUsage: stratum bios [--tool <PATH>] [list [TEXT] | set <SETTING> [OPTION] | undo | open]"
        }
        ("bios", Some("list")) => {
            "List settings, or only those with this text in the name\n\nUsage: stratum bios list [--tool <PATH>] [TEXT]"
        }
        ("bios", Some("set")) => {
            "Change a setting, or make one of the suggested changes by its name\n\nUsage: stratum bios set [--tool <PATH>] <SETTING> [OPTION]"
        }
        ("bios", Some("undo")) => "Put back every BIOS setting Stratum changed\n\nUsage: stratum bios undo [--tool <PATH>]",
        ("bios", Some("open")) => "Restart straight into the BIOS menu\n\nUsage: stratum bios open",
        ("focus", None) => {
            "Keep background apps off your game's cores until you press Enter\n\nUsage: stratum focus"
        }
        ("image", None) => {
            "Build a Windows installer with your choices already in it\n\nUsage: stratum image --out <PATH> [--iso <PATH>] [--edition <NAME>] [--account <NAME>] [--no-drivers] [--lean] [--old-pc] [RULES]..."
        }
        ("second", None) => {
            "Put a second, custom Windows next to this one, without changing any partition\n\nUsage: stratum second <make | start | reset | remove>"
        }
        ("second", Some("make")) => {
            "Make it from Microsoft's ISO\n\nUsage: stratum second make [--iso <PATH>] [--edition <NAME>] [--account <NAME>] [--no-drivers] [--lean] [RULES]..."
        }
        ("second", Some("start")) => "Restart into it once\n\nUsage: stratum second start",
        ("second", Some("reset")) => {
            "Throw away everything done in it and go back to the clean copy\n\nUsage: stratum second reset"
        }
        ("second", Some("remove")) => "Delete it\n\nUsage: stratum second remove",
        _ => return None,
    })
}

pub fn parse_env() -> Result<Parsed, String> {
    parse_from(std::env::args())
}

pub fn parse_from<I, S>(iter: I) -> Result<Parsed, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let tokens: Vec<String> = iter.into_iter().skip(1).map(Into::into).collect();
    let mut json = false;
    let mut i = 0;

    // Parse root-level options before any subcommand.
    while i < tokens.len() {
        match tokens[i].as_str() {
            "--json" => {
                json = true;
                i += 1;
            }
            "-h" | "--help" => return Ok(Parsed::Print(ROOT_HELP.into())),
            "-V" | "--version" => return Ok(Parsed::Print(VERSION.into())),
            "--" => {
                i += 1;
                if let Some(extra) = tokens.get(i) {
                    return Err(format!("unexpected argument '{extra}'"));
                }
                return Ok(Parsed::Run(Args { command: None, json }));
            }
            other if other.starts_with('-') => return Err(format!("unexpected option '{other}'")),
            _ => break,
        }
    }

    if i >= tokens.len() {
        return Ok(Parsed::Run(Args { command: None, json }));
    }

    let cmd = tokens[i].as_str();
    let rest = &tokens[i + 1..];

    if cmd == "help" {
        return match rest {
            [] => Ok(Parsed::Print(ROOT_HELP.into())),
            [c] => sub_help(c, None)
                .map(|s| Parsed::Print(s.into()))
                .ok_or_else(|| format!("unrecognized subcommand '{c}'")),
            [c, s] => sub_help(c, Some(s))
                .map(|h| Parsed::Print(h.into()))
                .ok_or_else(|| format!("unrecognized subcommand '{c} {s}'")),
            _ => Err(format!("unexpected argument '{}'", rest[2])),
        };
    }

    let out = match cmd {
        "plan" => parse_empty("plan", rest, &mut json, Command::Plan)?,
        "status" => parse_empty("status", rest, &mut json, Command::Status)?,
        "myths" => parse_empty("myths", rest, &mut json, Command::Myths)?,
        "pc" => parse_empty("pc", rest, &mut json, Command::Pc)?,
        "bench" => parse_empty("bench", rest, &mut json, Command::Bench)?,
        "focus" => parse_empty("focus", rest, &mut json, Command::Focus)?,
        "apply" => parse_apply(rest, &mut json)?,
        "undo" => match parse_positionals("undo", None, rest, &mut json)? {
            Step::Help(h) => return Ok(Parsed::Print(h.into())),
            Step::Val(rules) => Step::Val(Command::Undo { rules }),
        },
        "rules" => match parse_positionals("rules", None, rest, &mut json)? {
            Step::Help(h) => return Ok(Parsed::Print(h.into())),
            Step::Val(mut pos) => {
                if pos.len() > 1 {
                    return Err(format!("unexpected argument '{}'", pos[1]));
                }
                Step::Val(Command::Rules { rule: pos.pop() })
            }
        },
        "test" => parse_test(rest, &mut json)?,
        "drivers" => parse_drivers(rest, &mut json)?,
        "gpu" => parse_gpu(rest, &mut json)?,
        "bios" => parse_bios(rest, &mut json)?,
        "image" => parse_image(rest, &mut json)?,
        "second" => parse_second(rest, &mut json)?,
        other => return Err(format!("unrecognized subcommand '{other}'. Run `stratum --help` to see all commands")),
    };

    match out {
        Step::Help(h) => Ok(Parsed::Print(h.into())),
        Step::Val(command) => Ok(Parsed::Run(Args { command: Some(command), json })),
    }
}

enum Step<T> {
    Val(T),
    Help(&'static str),
}

fn help_of(cmd: &str, sub: Option<&str>) -> &'static str {
    sub_help(cmd, sub).unwrap_or(ROOT_HELP)
}

/// Reads a value for `--flag` (supports `--flag=val` and `--flag val`). Rejects empty values,
/// duplicate occurrences, and option-looking next tokens like `--out --lean`.
fn take_val(rest: &[String], i: &mut usize, flag: &str, already_set: bool) -> Result<String, String> {
    if already_set {
        return Err(format!("the option '{flag}' cannot be used multiple times"));
    }
    if let Some((_, val)) = rest[*i].split_once('=') {
        if val.is_empty() {
            return Err(format!("a value is required for '{flag}'"));
        }
        return Ok(val.to_owned());
    }
    *i += 1;
    let Some(val) = rest.get(*i) else {
        return Err(format!("a value is required for '{flag}'"));
    };
    if val == "--" || val.starts_with('-') {
        return Err(format!("a value is required for '{flag}'"));
    }
    Ok(val.clone())
}

fn flag_name(tok: &str) -> &str {
    tok.split_once('=').map_or(tok, |(k, _)| k)
}

fn parse_empty(cmd: &str, rest: &[String], json: &mut bool, val: Command) -> Result<Step<Command>, String> {
    let mut dd = false;
    for tok in rest {
        if !dd && tok == "--" {
            dd = true;
            continue;
        }
        if !dd {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of(cmd, None))),
                "--json" => {
                    *json = true;
                    continue;
                }
                other if other.starts_with('-') => return Err(format!("unexpected option '{other}' for '{cmd}'")),
                _ => {}
            }
        }
        return Err(format!("unexpected argument '{tok}' for '{cmd}'"));
    }
    Ok(Step::Val(val))
}

fn parse_empty_sub(cmd: &str, sub: &str, rest: &[String], json: &mut bool) -> Result<Step<()>, String> {
    let mut dd = false;
    for tok in rest {
        if !dd && tok == "--" {
            dd = true;
            continue;
        }
        if !dd {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of(cmd, Some(sub)))),
                "--json" => {
                    *json = true;
                    continue;
                }
                other if other.starts_with('-') => return Err(format!("unexpected option '{other}' for '{cmd} {sub}'")),
                _ => {}
            }
        }
        return Err(format!("unexpected argument '{tok}' for '{cmd} {sub}'"));
    }
    Ok(Step::Val(()))
}

fn parse_positionals(
    cmd: &str,
    sub: Option<&str>,
    rest: &[String],
    json: &mut bool,
) -> Result<Step<Vec<String>>, String> {
    let mut out = Vec::with_capacity(rest.len());
    let mut dd = false;
    for tok in rest {
        if !dd && tok == "--" {
            dd = true;
            continue;
        }
        if !dd && tok.starts_with('-') {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of(cmd, sub))),
                "--json" => *json = true,
                other => return Err(format!("unexpected option '{other}' for '{cmd}'")),
            }
        } else {
            out.push(tok.clone());
        }
    }
    Ok(Step::Val(out))
}

fn parse_apply(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    let mut rules = Vec::new();
    let mut file: Option<PathBuf> = None;
    let mut changed_back = false;
    let mut dd = false;
    let mut i = 0;
    while i < rest.len() {
        let tok = &rest[i];
        if !dd && tok == "--" {
            dd = true;
            i += 1;
            continue;
        }
        if !dd && tok.starts_with('-') {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of("apply", None))),
                "--json" => *json = true,
                "--changed-back" => changed_back = true,
                _ if flag_name(tok) == "--file" => {
                    file = Some(PathBuf::from(take_val(rest, &mut i, "--file", file.is_some())?));
                }
                other => return Err(format!("unexpected option '{other}' for 'apply'")),
            }
        } else {
            rules.push(tok.clone());
        }
        i += 1;
    }
    if file.is_some() && (!rules.is_empty() || changed_back) {
        return Err("'--file' cannot be used with rule names or '--changed-back'".into());
    }
    if changed_back && !rules.is_empty() {
        return Err("'--changed-back' cannot be used with rule names".into());
    }
    Ok(Step::Val(Command::Apply { rules, file, changed_back }))
}

fn parse_test(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    let mut rule: Option<String> = None;
    let mut game: Option<String> = None;
    let mut dd = false;
    let mut i = 0;
    while i < rest.len() {
        let tok = &rest[i];
        if !dd && tok == "--" {
            dd = true;
            i += 1;
            continue;
        }
        if !dd && tok.starts_with('-') {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of("test", None))),
                "--json" => *json = true,
                _ if flag_name(tok) == "--game" => {
                    game = Some(take_val(rest, &mut i, "--game", game.is_some())?);
                }
                other => return Err(format!("unexpected option '{other}' for 'test'")),
            }
        } else if rule.is_none() {
            rule = Some(tok.clone());
        } else {
            return Err(format!("unexpected argument '{tok}' for 'test'"));
        }
        i += 1;
    }
    let rule = rule.ok_or("missing required argument '<RULE>' for 'test'")?;
    Ok(Step::Val(Command::Test { rule, game }))
}

fn parse_drivers(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    let mut seconds: Option<u64> = None;
    let mut live = false;
    let mut dd = false;
    let mut i = 0;
    while i < rest.len() {
        let tok = &rest[i];
        if !dd && tok == "--" {
            dd = true;
            i += 1;
            continue;
        }
        if !dd {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of("drivers", None))),
                "--json" => {
                    *json = true;
                    i += 1;
                    continue;
                }
                "--live" => {
                    live = true;
                    i += 1;
                    continue;
                }
                _ if flag_name(tok) == "--seconds" => {
                    let raw = take_val(rest, &mut i, "--seconds", seconds.is_some())?;
                    let n: u64 = raw.parse().map_err(|_| format!("invalid value '{raw}' for '--seconds'"))?;
                    if !(1..=600).contains(&n) {
                        return Err(format!("'{n}' is not in 1..=600 for '--seconds'"));
                    }
                    seconds = Some(n);
                    i += 1;
                    continue;
                }
                other => return Err(format!("unexpected argument '{other}' for 'drivers'")),
            }
        }
        return Err(format!("unexpected argument '{tok}' for 'drivers'"));
    }
    if live && (seconds.is_some() || *json) {
        return Err("'--live' cannot be used with '--seconds' or '--json'".into());
    }
    Ok(Step::Val(Command::Drivers { seconds: seconds.unwrap_or(20), live }))
}

fn parse_gpu(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "-h" | "--help" => return Ok(Step::Help(help_of("gpu", None))),
            "--json" => {
                *json = true;
                i += 1;
            }
            "--" => {
                if let Some(extra) = rest.get(i + 1) {
                    return Err(format!("unexpected argument '{extra}' for 'gpu'"));
                }
                return Ok(Step::Val(Command::Gpu { what: None }));
            }
            other if other.starts_with('-') => return Err(format!("unexpected option '{other}' for 'gpu'")),
            _ => break,
        }
    }
    if i >= rest.len() {
        return Ok(Step::Val(Command::Gpu { what: None }));
    }
    let sub = rest[i].as_str();
    let tail = &rest[i + 1..];
    match sub {
        "help" => match tail {
            [] => Ok(Step::Help(help_of("gpu", None))),
            [s] => sub_help("gpu", Some(s))
                .map(Step::Help)
                .ok_or_else(|| format!("unrecognized subcommand '{s}' for 'gpu'")),
            _ => Err(format!("unexpected argument '{}'", tail[1])),
        },
        "undo" => match parse_empty_sub("gpu", "undo", tail, json)? {
            Step::Help(h) => Ok(Step::Help(h)),
            Step::Val(()) => Ok(Step::Val(Command::Gpu { what: Some(tools::Gpu::Undo) })),
        },
        "install" => {
            let mut file: Option<PathBuf> = None;
            let mut keep_extras = false;
            let mut dd = false;
            for tok in tail {
                if !dd && tok == "--" {
                    dd = true;
                    continue;
                }
                if !dd && tok.starts_with('-') {
                    match tok.as_str() {
                        "-h" | "--help" => return Ok(Step::Help(help_of("gpu", Some("install")))),
                        "--json" => *json = true,
                        "--keep-extras" => keep_extras = true,
                        other => return Err(format!("unexpected option '{other}' for 'gpu install'")),
                    }
                } else if file.is_none() {
                    file = Some(PathBuf::from(tok));
                } else {
                    return Err(format!("unexpected argument '{tok}' for 'gpu install'"));
                }
            }
            Ok(Step::Val(Command::Gpu { what: Some(tools::Gpu::Install { file, keep_extras }) }))
        }
        other => Err(format!("unrecognized subcommand '{other}' for 'gpu'")),
    }
}

fn parse_bios(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    let mut tool: Option<PathBuf> = None;
    let mut i = 0;
    while i < rest.len() {
        let tok = &rest[i];
        match tok.as_str() {
            "-h" | "--help" => return Ok(Step::Help(help_of("bios", None))),
            "--json" => {
                *json = true;
                i += 1;
            }
            "--" => {
                if let Some(extra) = rest.get(i + 1) {
                    return Err(format!("unexpected argument '{extra}' for 'bios'"));
                }
                return Ok(Step::Val(Command::Bios { tool, what: None }));
            }
            _ if flag_name(tok) == "--tool" => {
                tool = Some(PathBuf::from(take_val(rest, &mut i, "--tool", tool.is_some())?));
                i += 1;
            }
            other if other.starts_with('-') => return Err(format!("unexpected option '{other}' for 'bios'")),
            _ => break,
        }
    }
    if i >= rest.len() {
        return Ok(Step::Val(Command::Bios { tool, what: None }));
    }
    let sub = rest[i].as_str();
    let tail = &rest[i + 1..];
    if sub == "help" {
        return match tail {
            [] => Ok(Step::Help(help_of("bios", None))),
            [s] => sub_help("bios", Some(s))
                .map(Step::Help)
                .ok_or_else(|| format!("unrecognized subcommand '{s}' for 'bios'")),
            _ => Err(format!("unexpected argument '{}'", tail[1])),
        };
    }

    // Parse subcommand tokens while allowing global `--tool` and `--json` before `--`.
    let mut pos: Vec<String> = Vec::new();
    let mut dd = false;
    let mut j = 0;
    while j < tail.len() {
        let tok = &tail[j];
        if !dd && tok == "--" {
            dd = true;
            j += 1;
            continue;
        }
        if !dd && tok.starts_with('-') {
            match tok.as_str() {
                "-h" | "--help" => {
                    return sub_help("bios", Some(sub))
                        .map(Step::Help)
                        .ok_or_else(|| format!("unrecognized subcommand '{sub}' for 'bios'"));
                }
                "--json" => *json = true,
                _ if flag_name(tok) == "--tool" => {
                    tool = Some(PathBuf::from(take_val(tail, &mut j, "--tool", tool.is_some())?));
                }
                other => return Err(format!("unexpected option '{other}' for 'bios {sub}'")),
            }
        } else {
            pos.push(tok.clone());
        }
        j += 1;
    }

    let what = match sub {
        "list" => {
            if pos.len() > 1 {
                return Err(format!("unexpected argument '{}' for 'bios list'", pos[1]));
            }
            Some(tools::Bios::List { text: pos.pop() })
        }
        "set" => match pos.len() {
            0 => return Err("missing required argument '<SETTING>' for 'bios set'".into()),
            1 => Some(tools::Bios::Set { setting: pos[0].clone(), option: None }),
            2 => Some(tools::Bios::Set { setting: pos[0].clone(), option: Some(pos[1].clone()) }),
            _ => return Err(format!("unexpected argument '{}' for 'bios set'", pos[2])),
        },
        "undo" => {
            if let Some(extra) = pos.first() {
                return Err(format!("unexpected argument '{extra}' for 'bios undo'"));
            }
            Some(tools::Bios::Undo)
        }
        "open" => {
            if let Some(extra) = pos.first() {
                return Err(format!("unexpected argument '{extra}' for 'bios open'"));
            }
            Some(tools::Bios::Open)
        }
        other => return Err(format!("unrecognized subcommand '{other}' for 'bios'")),
    };
    Ok(Step::Val(Command::Bios { tool, what }))
}

fn parse_custom(
    cmd: &str,
    sub: Option<&str>,
    rest: &[String],
    json: &mut bool,
    allow_image_flags: bool,
) -> Result<Step<(tools::Custom, Option<PathBuf>, bool)>, String> {
    let mut iso: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut edition: Option<String> = None;
    let mut account: Option<String> = None;
    let mut no_drivers = false;
    let mut lean = false;
    let mut old_pc = false;
    let mut rules = Vec::new();
    let mut dd = false;
    let mut i = 0;
    while i < rest.len() {
        let tok = &rest[i];
        if !dd && tok == "--" {
            dd = true;
            i += 1;
            continue;
        }
        if !dd && tok.starts_with('-') {
            match tok.as_str() {
                "-h" | "--help" => return Ok(Step::Help(help_of(cmd, sub))),
                "--json" => *json = true,
                "--no-drivers" => no_drivers = true,
                "--lean" => lean = true,
                "--old-pc" if allow_image_flags => old_pc = true,
                _ if flag_name(tok) == "--iso" => {
                    iso = Some(PathBuf::from(take_val(rest, &mut i, "--iso", iso.is_some())?));
                }
                _ if flag_name(tok) == "--edition" => {
                    edition = Some(take_val(rest, &mut i, "--edition", edition.is_some())?);
                }
                _ if flag_name(tok) == "--account" => {
                    account = Some(take_val(rest, &mut i, "--account", account.is_some())?);
                }
                _ if allow_image_flags && flag_name(tok) == "--out" => {
                    out = Some(PathBuf::from(take_val(rest, &mut i, "--out", out.is_some())?));
                }
                other => return Err(format!("unexpected option '{other}' for '{cmd}'")),
            }
        } else {
            rules.push(tok.clone());
        }
        i += 1;
    }
    let custom = tools::Custom {
        iso,
        edition: edition.unwrap_or_else(|| "Windows 11 Pro".to_owned()),
        account: account.unwrap_or_else(|| "Player".to_owned()),
        no_drivers,
        lean,
        rules,
    };
    Ok(Step::Val((custom, out, old_pc)))
}

fn parse_image(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    match parse_custom("image", None, rest, json, true)? {
        Step::Help(h) => Ok(Step::Help(h)),
        Step::Val((image, out, old_pc)) => {
            let out = out.ok_or("missing required option '--out <PATH>' for 'image'")?;
            Ok(Step::Val(Command::Image { out, old_pc, image }))
        }
    }
}

fn parse_second(rest: &[String], json: &mut bool) -> Result<Step<Command>, String> {
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "-h" | "--help" => return Ok(Step::Help(help_of("second", None))),
            "--json" => {
                *json = true;
                i += 1;
            }
            other if other.starts_with('-') => return Err(format!("unexpected option '{other}' for 'second'")),
            _ => break,
        }
    }
    let Some(sub) = rest.get(i).map(String::as_str) else {
        return Err("missing subcommand for 'second' (make, start, reset, remove)".into());
    };
    let tail = &rest[i + 1..];
    match sub {
        "help" => match tail {
            [] => Ok(Step::Help(help_of("second", None))),
            [s] => sub_help("second", Some(s))
                .map(Step::Help)
                .ok_or_else(|| format!("unrecognized subcommand '{s}' for 'second'")),
            _ => Err(format!("unexpected argument '{}'", tail[1])),
        },
        "make" => match parse_custom("second", Some("make"), tail, json, false)? {
            Step::Help(h) => Ok(Step::Help(h)),
            Step::Val((custom, _, _)) => Ok(Step::Val(Command::Second { what: tools::Second::Make(custom) })),
        },
        "start" => match parse_empty_sub("second", "start", tail, json)? {
            Step::Help(h) => Ok(Step::Help(h)),
            Step::Val(()) => Ok(Step::Val(Command::Second { what: tools::Second::Start })),
        },
        "reset" => match parse_empty_sub("second", "reset", tail, json)? {
            Step::Help(h) => Ok(Step::Help(h)),
            Step::Val(()) => Ok(Step::Val(Command::Second { what: tools::Second::Reset })),
        },
        "remove" => match parse_empty_sub("second", "remove", tail, json)? {
            Step::Help(h) => Ok(Step::Help(h)),
            Step::Val(()) => Ok(Step::Val(Command::Second { what: tools::Second::Remove })),
        },
        other => Err(format!("unrecognized subcommand '{other}' for 'second'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(args: &[&str]) -> Args {
        match parse_from(args.iter().copied()) {
            Ok(Parsed::Run(a)) => a,
            Ok(Parsed::Print(s)) => panic!("expected Run, got Print: {s}"),
            Err(e) => panic!("expected Ok for {args:?}, got Err: {e}"),
        }
    }

    #[test]
    fn parses_all_commands_flags_and_conflicts() {
        assert!(ok(&["stratum"]).command.is_none());
        assert!(ok(&["stratum", "--json", "plan"]).json);
        assert!(ok(&["stratum", "rules", "game-mode", "--json"]).json);
        assert!(matches!(
            ok(&["stratum", "apply", "game-mode", "dark-mode"]).command,
            Some(Command::Apply { ref rules, file: None, changed_back: false }) if rules == &["game-mode", "dark-mode"]
        ));
        assert!(parse_from(["stratum", "drivers", "--seconds", "0"]).is_err());
        assert!(parse_from(["stratum", "drivers", "--seconds", "601"]).is_err());
        assert!(parse_from(["stratum", "drivers", "--live", "--seconds", "5"]).is_err());
        assert!(parse_from(["stratum", "drivers", "--live", "--json"]).is_err());
        assert!(parse_from(["stratum", "apply", "--file", "a.txt", "game-mode"]).is_err());
        assert!(parse_from(["stratum", "apply", "--changed-back", "game-mode"]).is_err());
        assert!(matches!(
            ok(&["stratum", "bios", "list", "c-state", "--tool", "/tmp/scewin.exe"]).command,
            Some(Command::Bios { tool: Some(_), what: Some(tools::Bios::List { text: Some(_) }) })
        ));
        assert!(matches!(
            ok(&["stratum", "image", "--out=out.iso", "--iso", "in.iso", "--old-pc", "--lean", "game-mode"]).command,
            Some(Command::Image { old_pc: true, .. })
        ));
        assert!(parse_from(["stratum", "image", "--iso", "in.iso"]).is_err());
        assert!(matches!(parse_from(["stratum", "--version"]), Ok(Parsed::Print(s)) if s.starts_with("stratum ")));
        assert!(matches!(parse_from(["stratum", "--help"]), Ok(Parsed::Print(_))));
    }

    #[test]
    fn strict_edge_cases_match_clap_semantics() {
        // Boolean flags reject `=false` / `=true` instead of silently turning on.
        assert!(parse_from(["stratum", "image", "--out", "x.iso", "--lean=false"]).is_err());
        assert!(parse_from(["stratum", "apply", "--changed-back=false"]).is_err());
        assert!(parse_from(["stratum", "drivers", "--live=false"]).is_err());
        // Value flags never consume the next flag or empty string.
        assert!(parse_from(["stratum", "image", "--out", "--lean"]).is_err());
        assert!(parse_from(["stratum", "image", "--out="]).is_err());
        assert!(parse_from(["stratum", "apply", "--file", "--changed-back"]).is_err());
        // Duplicate non-repeating value flags fail cleanly.
        assert!(parse_from(["stratum", "drivers", "--seconds", "5", "--seconds", "10"]).is_err());
        assert!(parse_from(["stratum", "image", "--out", "a.iso", "--out", "b.iso"]).is_err());
        // Unknown command with --help or `help bogus` fails instead of printing root help.
        assert!(parse_from(["stratum", "bogus", "--help"]).is_err());
        assert!(parse_from(["stratum", "help", "bogus"]).is_err());
        // Nested subcommand help prints subcommand-specific flags.
        assert!(matches!(
            parse_from(["stratum", "second", "make", "--help"]),
            Ok(Parsed::Print(s)) if s.contains("--iso") && s.contains("--lean")
        ));
        assert!(matches!(
            parse_from(["stratum", "second", "help", "make"]),
            Ok(Parsed::Print(s)) if s.contains("--iso")
        ));
        // `--` terminator works cleanly across commands.
        assert!(ok(&["stratum", "plan", "--"]).command.is_some());
        assert!(ok(&["stratum", "drivers", "--"]).command.is_some());
        assert!(ok(&["stratum", "gpu", "--"]).command.is_some());
    }
}
