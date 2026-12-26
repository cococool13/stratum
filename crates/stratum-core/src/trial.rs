//! Finds out whether a rule helps on this PC. It switches the rule on and off in random order,
//! measures both ways each time, and asks how often luck alone would give the same answer.

use std::hash::{BuildHasher, RandomState};
use std::io;

use serde::Serialize;

use crate::engine::{Engine, Outcome};
use crate::plan::Item;

/// With eight pairs, luck alone gives a clear answer about once in 128 tries at best.
pub const PAIRS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Better,
    Worse,
    NoDifference,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trial {
    pub rule: String,
    /// One (off, on) measurement per pair. Lower is better.
    pub pairs: Vec<(f64, f64)>,
    /// The chance of a gap at least this large if the rule did nothing.
    pub p: f64,
    pub answer: Answer,
}

impl Trial {
    pub fn off(&self) -> f64 {
        mean(self.pairs.iter().map(|p| p.0))
    }

    pub fn on(&self) -> f64 {
        mean(self.pairs.iter().map(|p| p.1))
    }
}

#[allow(clippy::cast_precision_loss)]
fn mean(v: impl ExactSizeIterator<Item = f64>) -> f64 {
    let n = v.len().max(1) as f64;
    v.sum::<f64>() / n
}

/// Runs the trial and keeps the rule on only if it clearly helped. `measure` returns a number
/// where lower is better, and `step` hears how many of the `PAIRS * 2` runs are done.
pub fn run(
    engine: &mut Engine,
    item: &Item,
    measure: &mut dyn FnMut() -> io::Result<f64>,
    step: &mut dyn FnMut(usize),
) -> io::Result<Trial> {
    let rule = item.rule.id;
    let coins = RandomState::new().hash_one(rule);
    let mut pairs = Vec::with_capacity(PAIRS);
    for n in 0..PAIRS {
        let on_first = coins >> n & 1 == 1;
        let (mut off, mut on) = (0.0, 0.0);
        for (half, want_on) in [on_first, !on_first].into_iter().enumerate() {
            switch(engine, item, want_on)?;
            let result = measure();
            if result.is_err() {
                switch(engine, item, false)?;
            }
            *(if want_on { &mut on } else { &mut off }) = result?;
            step(n * 2 + half + 1);
        }
        pairs.push((off, on));
    }
    let diffs: Vec<f64> = pairs.iter().map(|(off, on)| on - off).collect();
    let p = sign_flip(&diffs);
    let mut trial = Trial { rule: rule.into(), pairs, p, answer: Answer::NoDifference };
    if p <= 0.05 {
        trial.answer = if trial.on() < trial.off() { Answer::Better } else { Answer::Worse };
    }
    switch(engine, item, trial.answer == Answer::Better)?;
    Ok(trial)
}

fn switch(engine: &mut Engine, item: &Item, on: bool) -> io::Result<()> {
    let outcomes = if on {
        vec![engine.apply(item.rule.id, item.changes())?]
    } else {
        engine.undo(Some(item.rule.id))?.into_iter().map(|r| r.outcome).collect()
    };
    match outcomes.into_iter().find_map(|o| if let Outcome::Failed { why } = o { Some(why) } else { None }) {
        Some(why) => Err(io::Error::other(why)),
        None => Ok(()),
    }
}

/// Exact two-sided sign-flip test. Fixes the last sign by symmetry (halving the search space)
/// while computing each pattern's exact sum freshly to eliminate cumulative floating-point drift.
fn sign_flip(differences: &[f64]) -> f64 {
    if differences.is_empty() {
        return 1.0;
    }
    let seen = differences.iter().sum::<f64>().abs();
    let threshold = seen - seen * 1e-12;
    let n = differences.len();
    let half = 1u64 << (n - 1);
    let mut extreme = 0u64;
    for signs in 0..half {
        let mut sum = 0.0_f64;
        for (i, &d) in differences.iter().enumerate() {
            sum += if (signs >> i) & 1 == 1 { -d } else { d };
        }
        if sum.abs() >= threshold {
            extreme += 1;
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let p = (extreme * 2) as f64 / (1u64 << n) as f64;
    p
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::host::{Host, SimHost};
    use crate::pc::Pc;
    use crate::plan::plan;
    use std::cell::Cell;

    fn brute_sign_flip(differences: &[f64]) -> f64 {
        let seen = differences.iter().sum::<f64>().abs();
        let all = 1u32 << differences.len();
        let slack = seen * 1e-12;
        let extreme = (0..all)
            .filter(|signs| {
                let sum: f64 =
                    differences.iter().enumerate().map(|(i, d)| if signs >> i & 1 == 1 { -d } else { *d }).sum();
                sum.abs() >= seen - slack
            })
            .count();
        #[allow(clippy::cast_precision_loss)]
        {
            extreme as f64 / f64::from(all)
        }
    }

    #[test]
    fn the_test_is_exact() {
        // Eight differences the same way: only two of the 256 sign patterns are as extreme.
        assert!((sign_flip(&[1.0; 8]) - 2.0 / 256.0).abs() < 1e-12);
        assert!((sign_flip(&[0.0; 8]) - 1.0).abs() < 1e-12);
        assert!(sign_flip(&[1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0]) > 0.9);
        // Verify Gray-code fast path matches brute-force exactly across random inputs.
        let mut seed = 42u64;
        for _ in 0..200 {
            let d = std::array::from_fn::<f64, 8, _>(|_| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                ((seed >> 32) as i32 as f64) / 1e6
            });
            assert!((sign_flip(&d) - brute_sign_flip(&d)).abs() < 1e-12);
        }
    }

    /// With pure noise the test may cry wolf at most one time in twenty.
    #[test]
    fn noise_rarely_passes_for_a_result() {
        let mut seed = 7u64;
        let mut noise = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            f64::from(u32::try_from(seed >> 32).unwrap()) / f64::from(u32::MAX) - 0.5
        };
        let wolves = (0..4000).filter(|_| sign_flip(&std::array::from_fn::<f64, 8, _>(|_| noise())) <= 0.05).count();
        assert!((100..=230).contains(&wolves), "{wolves} of 4000");
    }

    #[test]
    fn only_a_rule_that_helps_stays_on() {
        for (effect, answer) in [(-2.0, Answer::Better), (2.0, Answer::Worse), (0.0, Answer::NoDifference)] {
            let dir = std::env::temp_dir().join(format!("stratum-trial-{}-{answer:?}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let mut host = SimHost::example();
            let start = host.clone();
            let p = plan(&Pc::example(), &host, &crate::ledger::Ledger::default());
            let item = p.get("pcie-awake").unwrap();
            let runs = Cell::new(0.0);
            // The engine holds the host, so ask the ledger whether the rule is on.
            let ledger = dir.join("ledger.json");
            let mut measure = || {
                runs.set(runs.get() + 1.0);
                let on = crate::ledger::load(&ledger).unwrap().active().count() > 0;
                let wobble = if runs.get() % 2.0 == 0.0 { 0.1 } else { -0.1 };
                Ok(10.0 + wobble + if on { effect } else { 0.0 })
            };
            let mut engine = Engine::new(&mut host, ledger.clone());
            let trial = run(&mut engine, item, &mut measure, &mut |_| {}).unwrap();
            // Wobble follows run order, and run order is random, so a zero effect stays unclear
            // unless every coin lands the same way.
            if effect != 0.0 {
                assert_eq!(trial.answer, answer);
            }
            let slot = &item.changes()[0].slot;
            assert_eq!(host.read(slot).unwrap() == start.read(slot).unwrap(), trial.answer != Answer::Better);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
