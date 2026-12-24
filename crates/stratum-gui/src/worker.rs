//! Everything slow happens here, on one thread that owns the connection to Windows. The window
//! sends jobs and hears back, so it never freezes and two changes never overlap.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use eframe::egui::Context;
use stratum_core::drivers::Driver;
use stratum_core::engine::{Drift, Outcome};
use stratum_core::image::{Image, pick_iso};
use stratum_core::ledger::Ledger;
use stratum_core::trial::{self, Trial};
use stratum_core::{Engine, Host, Pc, Plan, REAL, bench, drivers, ledger, local_host, plan, presentmon};

pub enum Job {
    /// Switch these rules on and off, in this order.
    Change { on: Vec<String>, off: Vec<String> },
    Test { rule: String, game: Option<String> },
    Drivers,
    PickIso,
    Image(Box<Image>),
}

pub struct Look {
    pub pc: Pc,
    pub plan: Plan,
    pub ledger: Ledger,
    pub drift: Vec<Drift>,
}

pub enum News {
    Look(Box<Look>),
    /// How far along the current job is, from 0 to 1, and what it is doing.
    Step(f32, String),
    Changed { failed: Vec<(String, String)> },
    Tested(Result<Trial, String>),
    Drivers(Result<Vec<Driver>, String>),
    Iso(Option<PathBuf>),
    Image(Result<(), String>),
    Broken(String),
    Idle,
}

pub fn start(ctx: Context) -> (Sender<Job>, Receiver<News>) {
    let (jobs, inbox) = channel();
    let (outbox, news) = channel();
    thread::spawn(move || {
        let tell = |n: News| {
            let sent = outbox.send(n).is_ok();
            ctx.request_repaint();
            sent
        };
        let path = if REAL { ledger::default_path() } else { example_ledger() };
        let mut host = local_host();
        let pc = match Pc::read() {
            Ok(pc) => pc,
            Err(e) => {
                tell(News::Broken(e));
                return;
            }
        };
        refresh(&pc, host.as_mut(), &path, &tell);
        tell(News::Idle);
        while let Ok(job) = inbox.recv() {
            let changes = matches!(job, Job::Change { .. } | Job::Test { .. });
            run(job, &pc, host.as_mut(), &path, &tell);
            if changes {
                refresh(&pc, host.as_mut(), &path, &tell);
            }
            if !tell(News::Idle) {
                break;
            }
        }
    });
    (jobs, news)
}

/// Outside Windows the changes live in memory, so their record starts empty every time too.
fn example_ledger() -> PathBuf {
    let dir = std::env::temp_dir().join("stratum-example");
    let _ = std::fs::remove_dir_all(&dir);
    dir.join(format!("{}.json", std::process::id()))
}

fn refresh(pc: &Pc, host: &mut dyn Host, path: &std::path::Path, tell: &dyn Fn(News) -> bool) {
    let plan = plan(pc, host);
    let engine = Engine::new(host, path.into());
    tell(match engine.ledger() {
        Ok(ledger) => {
            let drift = engine.drift(&ledger);
            News::Look(Box::new(Look { pc: pc.clone(), plan, ledger, drift }))
        }
        Err(e) => News::Broken(format!("Couldn't read the undo record: {e}")),
    });
}

fn run(job: Job, pc: &Pc, host: &mut dyn Host, path: &std::path::Path, tell: &dyn Fn(News) -> bool) {
    match job {
        Job::Change { on, off } => {
            let todo = plan(pc, host);
            let mut engine = Engine::new(host, path.into());
            #[allow(clippy::cast_precision_loss)]
            let total = (on.len() + off.len()).max(1) as f32;
            let mut failed = Vec::new();
            let all = off.iter().map(|r| (r, false)).chain(on.iter().map(|r| (r, true)));
            for (n, (rule, want)) in all.enumerate() {
                let item = todo.get(rule);
                #[allow(clippy::cast_precision_loss)]
                tell(News::Step(n as f32 / total, item.map_or(rule.clone(), |i| i.rule.title.clone())));
                let result = match item {
                    Some(i) if want => engine.apply(rule, i.changes()).map(|o| vec![o]),
                    _ => engine.undo(Some(rule)).map(|rows| rows.into_iter().map(|r| r.outcome).collect()),
                };
                match result {
                    Ok(outcomes) => failed.extend(outcomes.into_iter().filter_map(|o| match o {
                        Outcome::Failed { why } => Some((rule.clone(), why)),
                        _ => None,
                    })),
                    Err(e) => failed.push((rule.clone(), e.to_string())),
                }
            }
            tell(News::Changed { failed });
        }
        Job::Test { rule, game } => {
            let length = Duration::from_secs(if game.is_some() { 30 } else { 5 });
            let mut measure = || match &game {
                Some(exe) => presentmon::record(exe, length).map(|f| f.p99_ms),
                None => Ok(bench::wakeup_p99(length)),
            };
            let todo = plan(pc, host);
            let runs = trial::PAIRS * 2;
            #[allow(clippy::cast_precision_loss)]
            let mut step = |n: usize| {
                tell(News::Step(n as f32 / runs as f32, format!("Run {} of {runs}", (n + 1).min(runs))));
            };
            step(0);
            let result = match todo.get(&rule) {
                Some(item) => trial::run(&mut Engine::new(host, path.into()), item, &mut measure, &mut step)
                    .map_err(|e| e.to_string()),
                None => Err("That rule is gone".into()),
            };
            tell(News::Tested(result));
        }
        Job::Drivers => {
            let length: u16 = 20;
            thread::scope(|s| {
                let found = s.spawn(|| drivers::listen(Duration::from_secs(length.into())));
                for tenth in 0..length * 10 {
                    if found.is_finished() {
                        break;
                    }
                    let left = length - tenth / 10;
                    tell(News::Step(f32::from(tenth) / f32::from(length * 10), format!("{left} seconds left")));
                    thread::sleep(Duration::from_millis(100));
                }
                let result = found.join().unwrap_or_else(|_| Err("The driver check stopped early".into()));
                tell(News::Drivers(result));
            });
        }
        Job::PickIso => {
            tell(News::Iso(pick_iso()));
        }
        Job::Image(image) => {
            let mut n = 0.0_f32;
            let result = image.build(&mut |step| {
                n += 1.0;
                // The number of steps isn't known up front, so the bar slows as it nears the end.
                tell(News::Step(n / (n + 6.0), step.into()));
            });
            tell(News::Image(result));
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    /// Collects news until the worker is idle again.
    fn wait(news: &Receiver<News>) -> (Option<Box<Look>>, Vec<News>) {
        let (mut look, mut rest) = (None, Vec::new());
        loop {
            match news.recv_timeout(Duration::from_secs(10)) {
                Ok(News::Look(l)) => look = Some(l),
                Ok(News::Idle) => return (look, rest),
                Ok(other) => rest.push(other),
                Err(e) => panic!("the worker went quiet: {e}"),
            }
        }
    }

    #[test]
    fn apply_then_undo_through_the_worker() {
        let (jobs, news) = start(Context::default());
        let ready = |l: &Look| l.plan.items.iter().filter(|i| i.ready()).map(|i| i.rule.id.clone()).collect::<Vec<_>>();
        let all = wait(&news).0.map(|l| ready(&l)).unwrap_or_default();
        assert!(all.len() > 20);
        for (on, off, left) in [(all.clone(), vec![], 0), (vec![], all.clone(), all.len())] {
            assert!(jobs.send(Job::Change { on, off }).is_ok());
            let (look, rest) = wait(&news);
            assert!(rest.iter().any(|n| matches!(n, News::Changed { failed } if failed.is_empty())));
            assert_eq!(look.map(|l| ready(&l).len()), Some(left));
        }
    }
}
