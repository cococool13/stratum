//! Everything slow happens here, on one thread that owns the connection to Windows. The page
//! sends jobs and hears back, so it never freezes and two changes never overlap.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};
use stratum_core::engine::Outcome;
use stratum_core::image::{Image, Second, pick};
use stratum_core::trial::{self, Answer};
use stratum_core::{
    Change, Engine, Host, Pc, REAL, bench, bios, catalog, drivers, focus, gpu, ledger, local_host, plan_one, plan_some,
    presentmon,
};

use crate::view::{Look, look};

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Job {
    /// The page is ready to show something.
    Hello,
    /// Switch these rules on and off, in this order.
    Change {
        on: Vec<String>,
        off: Vec<String>,
    },
    Test {
        rule: String,
    },
    Stop,
    /// Listen for slow drivers for this many seconds.
    Listen {
        seconds: u16,
    },
    GpuFind,
    GpuInstall {
        package: PathBuf,
        extras: bool,
    },
    GpuUndo,
    BiosRead {
        tool: Option<PathBuf>,
    },
    BiosChange {
        tool: Option<PathBuf>,
        edits: Vec<bios::Edit>,
    },
    BiosUndo {
        tool: Option<PathBuf>,
    },
    Pick {
        what: String,
        kind: String,
    },
    Image {
        image: Image,
    },
    SecondStart,
    SecondReset,
    SecondRemove,
    Focus {
        on: bool,
    },
    Restart {
        bios: bool,
    },
    /// The window wants to close.
    Close,
}

#[derive(Debug, Serialize)]
#[serde(tag = "news", rename_all = "snake_case")]
pub enum News {
    Look {
        look: Box<RawValue>,
    },
    /// What a job is doing now, and how far along it is from 0 to 1 when that is known.
    Step {
        job: &'static str,
        text: String,
        at: Option<f64>,
    },
    /// One rule was switched. `why` says what went wrong.
    Switched {
        rule: String,
        on: bool,
        why: Option<String>,
    },
    /// A job's answer.
    Done {
        job: &'static str,
        answer: Box<RawValue>,
    },
    Failed {
        job: &'static str,
        why: String,
    },
    #[serde(skip)]
    Bye,
}

type Tell = Arc<dyn Fn(News) + Send + Sync>;

struct Worker {
    pc: Pc,
    host: Box<dyn Host>,
    path: PathBuf,
    tell: Tell,
    stop: Arc<AtomicBool>,
}

/// Starts the worker. Dropping every sender ends it.
pub fn start(tell: impl Fn(News) + Send + Sync + 'static) -> Sender<Job> {
    let (jobs, inbox) = channel::<Job>();
    let (forward, queue) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    // A job can take minutes, so a request to stop has to get past the queue.
    thread::spawn(move || {
        for job in inbox {
            if matches!(job, Job::Stop | Job::Close) {
                flag.store(true, Ordering::Relaxed);
            }
            if !matches!(job, Job::Stop) && forward.send(job).is_err() {
                break;
            }
        }
    });
    let tell: Tell = Arc::new(tell);
    thread::spawn(move || {
        // Wait for the first job before probing Windows so WebView2 startup has no COM/Win32 contention
        // and an early Close exits immediately.
        let first = match queue.recv() {
            Ok(Job::Close) | Err(_) => return tell(News::Bye),
            Ok(job) => job,
        };
        let pc = Pc::read();
        let host = local_host();
        let path = if REAL { ledger::default_path() } else { example_ledger() };
        let mut worker = match pc {
            Ok(pc) => Worker { pc, host, path, tell: tell.clone(), stop },
            Err(why) => {
                tell(News::Failed { job: "look", why: why.clone() });
                for job in queue {
                    if matches!(job, Job::Close) {
                        break;
                    }
                    tell(News::Failed { job: "look", why: why.clone() });
                }
                return tell(News::Bye);
            }
        };
        let mut focused = matches!(first, Job::Focus { on: true });
        worker.stop.store(false, Ordering::Relaxed);
        worker.run(first);
        loop {
            // Programs that start while focus is on have to be moved too.
            let job = match queue.recv_timeout(Duration::from_secs(if focused { 15 } else { 86_400 })) {
                Ok(Job::Close) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if !focused => continue,
                Err(RecvTimeoutError::Timeout) => Job::Focus { on: true },
                Ok(job) => job,
            };
            if let Job::Focus { on } = job {
                focused = on;
            }
            worker.stop.store(false, Ordering::Relaxed);
            worker.run(job);
        }
        if focused {
            let _ = focus::set(&worker.pc, false);
        }
        tell(News::Bye);
    });
    jobs
}

/// Outside Windows the changes live in memory, so their record starts empty every time too.
fn example_ledger() -> PathBuf {
    let dir = std::env::temp_dir().join("stratum-example");
    let _ = std::fs::remove_dir_all(&dir);
    dir.join(format!("{}.json", std::process::id()))
}

fn answer(value: impl Serialize) -> Result<Box<RawValue>, String> {
    to_raw_value(&value).map_err(|e| e.to_string())
}

fn null_raw() -> Box<RawValue> {
    // SAFETY: `"null"` is always valid JSON; `RawValue::from_string` cannot fail here.
    RawValue::from_string("null".into()).unwrap_or_else(|_| unreachable!())
}

#[derive(Serialize)]
struct PickAnswer<'a> {
    kind: &'a str,
    path: Option<PathBuf>,
}

#[derive(Serialize)]
struct ImageAnswer<'a> {
    out: &'a Option<PathBuf>,
}

#[derive(Serialize)]
struct FocusAnswer {
    on: bool,
    moved: Vec<&'static str>,
}

#[derive(Serialize)]
struct ChangeAnswer {
    failed: usize,
}

#[derive(Serialize)]
struct TestAnswer<'a> {
    rule: &'a str,
    says: &'static str,
    off: f64,
    on: f64,
    unit: &'static str,
    luck: f64,
    game: Option<String>,
}

#[derive(Serialize)]
struct DriverRow<'a> {
    name: &'a str,
    about: &'static str,
    worst: f64,
    slow: bool,
}

#[derive(Serialize)]
struct ListenAnswer<'a> {
    drivers: Vec<DriverRow<'a>>,
    left: u16,
}

impl Worker {
    fn look(&mut self) -> Result<Look, String> {
        self.host.refresh();
        look(&self.pc, self.host.as_mut(), &self.path)
    }

    fn refresh(&mut self) {
        let news = match self.look().and_then(answer) {
            Ok(look) => News::Look { look },
            Err(why) => News::Failed { job: "look", why },
        };
        (self.tell)(news);
    }

    fn run(&mut self, job: Job) {
        let name = match &job {
            Job::Hello => return self.refresh(),
            Job::Listen { seconds } => return self.listen(*seconds),
            Job::Stop | Job::Close => return,
            Job::Change { .. } => "change",
            Job::Test { .. } => "test",
            Job::GpuFind => "gpu_find",
            Job::GpuInstall { .. } | Job::GpuUndo => "gpu",
            Job::BiosRead { .. } | Job::BiosChange { .. } | Job::BiosUndo { .. } => "bios",
            Job::Pick { .. } => "pick",
            Job::Image { .. } | Job::SecondReset | Job::SecondRemove => "image",
            Job::SecondStart | Job::Restart { .. } => "restart",
            Job::Focus { .. } => "focus",
        };
        let look_after = matches!(name, "change" | "test" | "bios" | "image");
        let result = self.work(job, name);
        if name == "gpu" && result.is_ok() {
            // The new driver can bring new settings and a new version number.
            if let Ok(pc) = Pc::read() {
                self.pc = pc;
            }
            self.refresh();
        }
        if look_after {
            self.refresh();
        }
        (self.tell)(match result {
            Ok(answer) => News::Done { job: name, answer },
            Err(why) => News::Failed { job: name, why },
        });
    }

    fn work(&mut self, job: Job, name: &'static str) -> Result<Box<RawValue>, String> {
        let tell = self.tell.clone();
        let mut step = |text: &str| tell(News::Step { job: name, text: text.into(), at: None });
        let pc = &self.pc;
        match job {
            Job::Change { on, off } => self.change(&on, &off),
            Job::Test { rule } => self.test(&rule),
            Job::GpuFind => answer(gpu::find(pc)?),
            Job::GpuInstall { package, extras } => answer(gpu::install(pc, &package, extras, &mut step)?),
            Job::GpuUndo => answer(gpu::undo(pc, &mut step)?),
            Job::BiosRead { tool } => answer(bios::read(pc, tool.as_deref(), &mut step)?),
            Job::BiosChange { tool, edits } => answer(bios::change(pc, tool.as_deref(), &edits, &mut step)?),
            Job::BiosUndo { tool } => answer(bios::undo(pc, tool.as_deref(), &mut step)?),
            Job::Pick { what, kind } => answer(PickAnswer { kind: &kind, path: pick(&what, &kind) }),
            Job::Image { image } => image.build(&mut step).and_then(|()| answer(ImageAnswer { out: &image.out })),
            Job::SecondStart => second()?.start().map(|()| null_raw()),
            Job::SecondReset => second()?.reset(&mut step).map(|()| null_raw()),
            Job::SecondRemove => second()?.remove(&mut step).map(|()| null_raw()),
            Job::Focus { on } => answer(FocusAnswer { on, moved: focus::set(pc, on)? }),
            Job::Restart { bios: true } => bios::restart_into().map(|()| null_raw()),
            Job::Restart { bios: false } => restart().map(|()| null_raw()),
            Job::Hello | Job::Stop | Job::Close | Job::Listen { .. } => Ok(null_raw()),
        }
    }

    fn change(&mut self, on: &[String], off: &[String]) -> Result<Box<RawValue>, String> {
        let say = |e: std::io::Error| e.to_string();
        let mut failed = 0usize;
        if !off.is_empty() {
            let mut engine = Engine::new(self.host.as_mut(), self.path.clone());
            let led = engine.ledger().map_err(say)?;
            let active_rules: std::collections::HashSet<&str> = led.active().map(|(_, e)| e.rule.as_str()).collect();
            let all_active = !active_rules.is_empty() && active_rules.iter().all(|id| off.iter().any(|r| r == id));
            let tell = self.tell.clone();
            let mut emitted: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(off.len());
            let off_refs: Vec<&str> = off.iter().map(String::as_str).collect();
            let selected = if all_active { None } else { Some(off_refs.as_slice()) };
            engine
                .undo_with(selected, |row| {
                    let why = if let Outcome::Failed { why } = &row.outcome { Some(why.clone()) } else { None };
                    failed += usize::from(why.is_some());
                    emitted.insert(row.rule.clone());
                    tell(News::Switched { rule: row.rule.clone(), on: false, why });
                })
                .map_err(say)?;
            // Emit Switched for any requested off-rule that was already inactive.
            for rule in off {
                if !emitted.contains(rule) {
                    (self.tell)(News::Switched { rule: rule.clone(), on: false, why: None });
                }
            }
        }
        if !on.is_empty() {
            let led = ledger::load(&self.path).map_err(say)?;
            let mut selected = Vec::with_capacity(on.len());
            for id in on {
                if let Some(r) = catalog::rule(id) {
                    selected.push(r);
                } else {
                    failed += 1;
                    (self.tell)(News::Switched {
                        rule: id.clone(),
                        on: true,
                        why: Some("There is no rule by that name".into()),
                    });
                }
            }
            if !selected.is_empty() {
                let todo = plan_some(&selected, &self.pc, self.host.as_ref(), &led);
                let mut batch: Vec<(&str, &[Change])> = Vec::with_capacity(todo.items.len());
                for item in &todo.items {
                    batch.push((item.rule.id, item.changes()));
                }
                let mut engine = Engine::new(self.host.as_mut(), self.path.clone());
                let tell = self.tell.clone();
                engine
                    .apply_batch(&batch, |rule, outcome| {
                        let why = if let Outcome::Failed { why } = outcome { Some(why.clone()) } else { None };
                        failed += usize::from(why.is_some());
                        tell(News::Switched { rule: rule.into(), on: true, why });
                    })
                    .map_err(say)?;
            }
        }
        answer(ChangeAnswer { failed })
    }

    /// Measures the game that is open, or Windows itself when there is none.
    fn test(&mut self, rule: &str) -> Result<Box<RawValue>, String> {
        let game = presentmon::open_game(&self.pc);
        let length = Duration::from_secs(if game.is_some() { 30 } else { 5 });
        let stop = self.stop.clone();
        let mut measure = || {
            if stop.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("Stopped. The change is off again"));
            }
            match &game {
                Some(exe) => presentmon::record(exe, length).map(|f| f.p99_ms),
                None => Ok(bench::wakeup_p99(length)),
            }
        };
        let what = game.as_deref().unwrap_or("Windows");
        let runs = trial::PAIRS * 2;
        let tell = self.tell.clone();
        #[allow(clippy::cast_precision_loss)]
        let mut step = |n: usize| {
            let text = format!("Measuring {what}, run {} of {runs}", (n + 1).min(runs));
            tell(News::Step { job: "test", text, at: Some(n as f64 / runs as f64) });
        };
        step(0);
        let led = ledger::load(&self.path).map_err(|e| e.to_string())?;
        let rule_def = catalog::rule(rule).ok_or("There is no rule by that name")?;
        let item = plan_one(rule_def, &self.pc, self.host.as_ref(), &led);
        if !item.ready() {
            return Err("It's already on. Switch it off first, then test it".into());
        }
        let mut engine = Engine::new(self.host.as_mut(), self.path.clone());
        let t = trial::run(&mut engine, &item, &mut measure, &mut step).map_err(|e| e.to_string())?;
        let says = match t.answer {
            Answer::Better => "It helps on this PC, so it stays on.",
            Answer::Worse => "It makes this PC slower, so it's off again.",
            Answer::NoDifference => "No clear difference, so it's off again.",
        };
        let unit = if game.is_some() { "ms per frame, slowest 1%" } else { "µs to respond, slowest 1%" };
        answer(TestAnswer { rule, says, off: t.off(), on: t.on(), unit, luck: t.p, game })
    }

    /// Listens on its own thread, because nothing else has to wait for it.
    fn listen(&self, seconds: u16) {
        let tell = self.tell.clone();
        thread::spawn(move || {
            let slice = 2;
            let mut all = Vec::new();
            for at in (0..seconds.max(slice)).step_by(slice.into()) {
                match drivers::listen(Duration::from_secs(slice.into())) {
                    Ok(more) => drivers::merge(&mut all, more),
                    Err(why) => return tell(News::Failed { job: "listen", why }),
                }
                let rows: Vec<_> = all
                    .iter()
                    .take(12)
                    .map(|d| DriverRow { name: &d.name, about: d.about(), worst: d.worst_us, slow: d.slow() })
                    .collect();
                let left = seconds.saturating_sub(at + slice);
                if let Ok(ans) = answer(ListenAnswer { drivers: rows, left }) {
                    tell(News::Done { job: "listen", answer: ans });
                }
            }
        });
    }
}

fn second() -> Result<Second, String> {
    Second::find().ok_or_else(|| "There is no second Windows on this PC".into())
}

fn restart() -> Result<(), String> {
    if !REAL {
        return Err("Restarting needs Windows".into());
    }
    let done = std::process::Command::new("shutdown.exe").args(["/r", "/t", "0"]).status();
    match done {
        Ok(s) if s.success() => Ok(()),
        _ => Err("Windows wouldn't restart. Do it from the Start menu".into()),
    }
}

#[cfg(all(test, windows))]
#[allow(clippy::unwrap_used)]
mod win_tests {
    use super::*;

    #[test]
    fn hello_and_close_on_windows() {
        let (tell, news) = channel();
        let jobs = start(move |n| drop(tell.send(n)));
        jobs.send(Job::Hello).unwrap();
        let first = news.recv_timeout(Duration::from_secs(15)).unwrap();
        assert!(matches!(first, News::Look { .. }), "expected Look, got {first:?}");
        let json = serde_json::to_string(&first).unwrap();
        assert!(json.starts_with("{\"news\":\"look\",\"look\":"), "unexpected json prefix");
        jobs.send(Job::Close).unwrap();
        let bye = news.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(bye, News::Bye), "expected Bye, got {bye:?}");
    }
}

#[cfg(all(test, not(windows)))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::mpsc::Receiver;

    fn begin() -> (Sender<Job>, Receiver<News>) {
        let (tell, news) = channel();
        (start(move |n| drop(tell.send(n))), news)
    }

    fn until(news: &Receiver<News>, done: impl Fn(&News) -> bool) -> Vec<News> {
        let mut all = Vec::new();
        loop {
            all.push(news.recv_timeout(Duration::from_secs(20)).unwrap());
            if done(all.last().unwrap()) {
                return all;
            }
        }
    }

    fn state(all: &[News], want: &str) -> Vec<String> {
        let look = all.iter().rev().find_map(|n| if let News::Look { look } = n { Some(look) } else { None }).unwrap();
        let val: serde_json::Value = serde_json::from_str(look.get()).unwrap();
        let rows = val["rows"].as_array().unwrap();
        rows.iter().filter(|r| r["state"] == want).map(|r| r["id"].as_str().unwrap().into()).collect()
    }

    fn done(name: &'static str) -> impl Fn(&News) -> bool {
        move |n| matches!(n, News::Done { job, .. } | News::Failed { job, .. } if *job == name)
    }

    #[test]
    fn apply_then_undo_through_the_worker() {
        let (jobs, news) = begin();
        jobs.send(Job::Hello).unwrap();
        let first = until(&news, |n| matches!(n, News::Look { .. }));
        let all = state(&first, "off");
        assert!(all.len() > 30 && state(&first, "on").is_empty());
        jobs.send(Job::Change { on: vec!["game-mode".into(), all[0].clone()], off: vec![] }).unwrap();
        let after = until(&news, done("change"));
        assert!(after.iter().all(|n| !matches!(n, News::Switched { why: Some(_), .. } | News::Failed { .. })));
        let on = state(&after, "on");
        assert!(on.contains(&all[0]));
        jobs.send(Job::Change { on: vec![], off: on }).unwrap();
        assert_eq!(state(&until(&news, done("change")), "off"), all);
        jobs.send(Job::Close).unwrap();
        until(&news, |n| matches!(n, News::Bye));
    }

    /// The website runs the real interface on this file. Run with `UPDATE=1` to write it again.
    #[test]
    fn the_websites_example_matches_the_app() {
        let (jobs, news) = begin();
        for job in [Job::Hello, Job::GpuFind, Job::BiosRead { tool: None }, Job::Listen { seconds: 2 }] {
            jobs.send(job).unwrap();
        }
        let mut out = serde_json::Map::new();
        for n in until(&news, done("listen")) {
            match n {
                News::Look { look } => drop(out.insert("look".into(), serde_json::from_str(look.get()).unwrap())),
                News::Done { job, answer } => drop(out.insert(job.into(), serde_json::from_str(answer.get()).unwrap())),
                _ => {}
            }
        }
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/src/app/demo.json");
        let now = serde_json::to_string(&serde_json::Value::Object(out)).unwrap() + "\n";
        if std::env::var_os("UPDATE").is_some() {
            std::fs::write(&file, &now).unwrap();
        }
        assert!(std::fs::read_to_string(&file).unwrap_or_default() == now, "run UPDATE=1 cargo test -p stratum-gui");
    }
}
