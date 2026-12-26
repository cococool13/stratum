//! Regression-gated benchmark suite for `stratum-core`.
//!
//! Run `cargo bench -p stratum-core --bench perf` to inspect latencies and allocations.
//! Set `STRATUM_BENCH_CHECK=1` to fail with exit code 1 if any benchmark exceeds its regression budget.
#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use stratum_core::bios;
use stratum_core::catalog::{self, rules};
use stratum_core::host::{ReadCache, SimHost};
use stratum_core::ledger::{self, Entry, Ledger, Stage};
use stratum_core::plan::{Change, plan, plan_one};
use stratum_core::sha256;
use stratum_core::slot::{Hive, Slot, Value};
use stratum_core::time::Timestamp;
use stratum_core::{Engine, Pc, bench, checks, drivers, focus, image, presentmon};

struct CountingAlloc;
static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(new_size as u64, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn start_count() {
    ALLOC_COUNT.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
    COUNTING.store(true, Ordering::Release);
    std::sync::atomic::fence(Ordering::SeqCst);
}

fn stop_count() -> (u64, u64) {
    std::sync::atomic::fence(Ordering::SeqCst);
    COUNTING.store(false, Ordering::Release);
    (ALLOC_COUNT.load(Ordering::Relaxed), ALLOC_BYTES.load(Ordering::Relaxed))
}

struct ResultRow {
    name: &'static str,
    median_us: f64,
    allocs: u64,
    budget_us: f64,
    budget_allocs: Option<u64>,
    hw_bound: bool,
}

/// Benchmarks `f(&mut s)` with untimed `setup()` AND untimed drop of both `s` and the return
/// value `R`, separating wall-clock timing runs from the single allocation-counting pass.
#[allow(clippy::too_many_arguments)]
fn bench_setup<S, R, Setup: FnMut() -> S, F: FnMut(&mut S) -> R>(
    results: &mut Vec<ResultRow>,
    name: &'static str,
    warmup: usize,
    runs: usize,
    budget_us: f64,
    budget_allocs: Option<u64>,
    hw_bound: bool,
    mut setup: Setup,
    mut f: F,
) {
    for _ in 0..warmup {
        let mut s = setup();
        black_box(f(&mut s));
    }
    // Wall-clock timing pass (allocation counting OFF; setup & drop strictly OUTSIDE clock).
    let mut times = Vec::with_capacity(runs);
    for _ in 0..runs {
        let mut s = setup();
        let t0 = Instant::now();
        let out = f(&mut s);
        let dt = t0.elapsed().as_nanos() as f64;
        black_box(out);
        drop(s);
        times.push(dt);
    }
    // Separate single allocation-counting pass (skipped when unbudgeted to avoid wasted fsync/DRAM runs).
    let allocs = if budget_allocs.is_some() {
        let mut s = setup();
        start_count();
        let out = f(&mut s);
        let a = stop_count();
        black_box(out);
        drop(s);
        a
    } else {
        (0, 0)
    };

    times.sort_by(f64::total_cmp);
    let median_us = times[times.len() / 2] / 1000.0;
    let min_us = times[0] / 1000.0;
    let p95_us = times[(times.len() * 95) / 100] / 1000.0;
    println!(
        "{name:32} median={median_us:10.2} us  min={min_us:10.2} us  p95={p95_us:10.2} us  allocs={:7}  bytes={:9}",
        allocs.0, allocs.1
    );
    let _ = std::io::stdout().flush();
    results.push(ResultRow { name, median_us, allocs: allocs.0, budget_us, budget_allocs, hw_bound });
}

fn bench_fn<R, F: FnMut() -> R>(
    results: &mut Vec<ResultRow>,
    name: &'static str,
    warmup: usize,
    runs: usize,
    budget_us: f64,
    budget_allocs: Option<u64>,
    mut f: F,
) {
    bench_setup(results, name, warmup, runs, budget_us, budget_allocs, false, || (), |()| f());
}

fn make_nvram_1000() -> String {
    let mut s = String::with_capacity(300_000);
    s.push_str("// Script File Name : nvram.txt\nHIICrc32= 1D2C3B4A\n\n");
    s.push_str(
        "Setup Question\t= Above 4G Decoding\nHelp String\t= Enable 64-bit MMIO.\nToken\t=5F\nOffset\t=1A\nBIOS Default\t=[01]Enabled\nOptions\t=*[00]Disabled\n         [01]Enabled\n\n",
    );
    s.push_str(
        "Setup Question\t= Re-Size BAR Support\nHelp String\t= Enable ReBAR.\nToken\t=60\nOffset\t=1B\nBIOS Default\t=[01]Enabled\nOptions\t=*[00]Disabled\n         [01]Enabled\n\n",
    );
    s.push_str(
        "Setup Question\t= Global C-state Control\nHelp String\t= Controls C-states.\nToken\t=012A\nOffset\t=9F\nBIOS Default\t=[03]Auto\nOptions\t=[00]Disabled\n         [01]Enabled\n         *[03]Auto\n\n",
    );
    for i in 0..997u32 {
        let _ = std::fmt::Write::write_fmt(
            &mut s,
            format_args!(
                "Setup Question\t= PCIe Slot {i} Option\nHelp String\t= Configures slot {i} behavior.\nToken\t={i:04X}\nOffset\t={:02X}\nBIOS Default\t=[01]Auto\nOptions\t=[00]Disabled\n         *[01]Auto\n         [02]Enabled\n\n",
                i & 0xff
            ),
        );
    }
    s
}

fn main() {
    let mut results = Vec::new();

    // 1. Catalog access (10,000x static access to verify 0-cost compile-time tables & 0 allocs)
    bench_fn(&mut results, "catalog_access_10000", 20, 100, 10.0, Some(0), || {
        let mut acc = 0usize;
        for _ in 0..10_000 {
            acc += black_box(catalog::rules()).len() + black_box(catalog::myths()).len();
        }
        acc
    });

    // 2. Rule lookup (all 84 rules + 16 missing)
    let mut ids: Vec<String> = rules().iter().map(|r| r.id.into()).collect();
    for i in 0..16 {
        ids.push(format!("missing-rule-{i}"));
    }
    bench_fn(&mut results, "catalog_rule_lookup_100", 50, 200, 2.0, Some(0), || {
        let mut hits = 0usize;
        for id in &ids {
            if catalog::rule(black_box(id)).is_some() {
                hits += 1;
            }
        }
        hits
    });

    // 3. Plan with empty ledger
    let pc = Pc::example();
    let host = SimHost::example();
    let empty_led = Ledger::default();
    bench_fn(&mut results, "plan_empty_ledger", 20, 100, 25.0, Some(220), || {
        plan(black_box(&pc), black_box(&host), black_box(&empty_led))
    });

    // 4. Plan with active ledger
    let mut led100 = Ledger::default();
    let p0 = plan(&pc, &host, &empty_led);
    for item in &p0.items {
        for c in item.changes() {
            led100.entries.push(Entry {
                rule: item.rule.id.into(),
                at: Timestamp::now(),
                user: None,
                slot: c.slot.clone(),
                before: c.now.clone(),
                after: c.want.clone(),
                new_key: None,
                stage: Stage::Done,
            });
        }
    }
    bench_fn(&mut results, "plan_active_ledger", 20, 100, 35.0, Some(220), || {
        plan(black_box(&pc), black_box(&host), black_box(&led100))
    });

    // 5. Single-rule plan_one on active ledger (no HashMap/HashSet index!)
    let gm_rule = catalog::rule("game-mode").unwrap();
    bench_fn(&mut results, "plan_one_active", 20, 200, 5.0, Some(10), || {
        plan_one(gm_rule, black_box(&pc), black_box(&host), black_box(&led100))
    });

    // 6. ReadCache drift + plan pass (GUI refresh pattern)
    bench_fn(&mut results, "readcache_drift_and_plan", 10, 100, 60.0, Some(450), || {
        let mut cached = ReadCache::new(&host);
        let p = plan(black_box(&pc), &cached, black_box(&led100));
        let e = Engine::new(&mut cached, PathBuf::from("unused"));
        let d = e.drift(black_box(&led100));
        (p.items.len(), d.len())
    });

    // 7. Engine drift with 200 active entries (run all pure-CPU benches before fsync-sleeping I/O
    //    benches so Apple Silicon QoS doesn't demote the thread onto an E-core mid-suite!)
    let tmp = std::env::temp_dir().join(format!("stratum-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let ledger_path = tmp.join("ledger.json");
    let mut led200 = Ledger::default();
    let mut host200 = SimHost::default();
    for i in 0..200u32 {
        let slot = Slot::Registry { hive: Hive::Hklm, key: format!(r"SOFTWARE\Bench\K{i}").into(), name: "Val".into() };
        host200.set(slot.clone(), Value::dword(i));
        led200.entries.push(Entry {
            rule: format!("rule-{}", i % 50),
            at: Timestamp::now(),
            user: None,
            slot,
            before: Value::Absent,
            after: Value::dword(if i % 10 == 0 { i + 1 } else { i }),
            new_key: None,
            stage: Stage::Done,
        });
    }
    let drift_engine = Engine::new(&mut host200, ledger_path.clone());
    bench_fn(&mut results, "engine_drift_200", 10, 50, 45.0, Some(80), || {
        drift_engine.drift(black_box(&led200))
    });

    // 8. PresentMon CSV parse (30,000 frames)
    let mut csv = String::with_capacity(2_500_000);
    csv.push_str("Application,ProcessID,SwapChainAddress,Runtime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,Dropped,TimeInSeconds,MsBetweenPresents,MsBetweenDisplayChange,MsInPresentAPI,MsUntilRenderComplete,MsUntilDisplayed\n");
    let mut seed = 123456789u64;
    for i in 0..30_000u32 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let ms = 1.5 + ((seed >> 32) % 1000) as f64 / 200.0;
        let _ = std::fmt::Write::write_fmt(
            &mut csv,
            format_args!(
                "cs2.exe,4120,0x000001A2,DXGI,0,0,1,Hardware: Independent Flip,0,{:.4},{:.4},{:.4},0.12,1.10,2.30\n",
                i as f64 * 0.002, ms, ms
            ),
        );
    }
    let check_pm = presentmon::parse(&csv).unwrap();
    assert_eq!(check_pm.count, 30_000);
    bench_fn(&mut results, "presentmon_parse_30k", 5, 30, 750.0, Some(2), || {
        presentmon::parse(black_box(&csv))
    });

    // 9. Percentile on 30,000 floats (cloning AND dropping strictly untimed!)
    let mut base_vals: Vec<f64> = Vec::with_capacity(30_000);
    for _ in 0..30_000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        base_vals.push(((seed >> 32) % 100_000) as f64 / 1000.0);
    }
    bench_setup(
        &mut results,
        "bench_percentile_30k",
        5,
        30,
        50.0,
        Some(0),
        false,
        || base_vals.clone(),
        |v| bench::percentile(black_box(v), 0.99),
    );

    // 10. Drivers merge (10 rounds x 200 drivers, cloning & dropping untimed!)
    let rounds: Vec<Vec<drivers::Driver>> = (0..10)
        .map(|r| {
            (0..200)
                .map(|i| drivers::Driver {
                    name: format!("drv_{i:03}.sys"),
                    worst_us: ((i * 17 + r * 31) % 1500) as f64,
                    total_ms: 1.5,
                    runs: 100,
                })
                .collect()
        })
        .collect();
    bench_setup(
        &mut results,
        "drivers_merge_10x200",
        10,
        50,
        80.0,
        Some(25),
        false,
        || rounds.clone(),
        |batches| {
            let mut all = Vec::new();
            for batch in batches.drain(..) {
                drivers::merge(&mut all, batch);
            }
            all
        },
    );

    // 11. Slot / Value operations (1000x covering inline DWORD + short string + heap string + hex)
    let reg_slot = Slot::Registry {
        hive: Hive::Hklm,
        key: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced".into(),
        name: "HideFileExt".into(),
    };
    bench_fn(&mut results, "slot_value_ops_1000", 10, 50, 200.0, Some(5100), || {
        let mut acc = 0usize;
        for i in 0..1000u32 {
            let d = Value::dword(i);
            let s_short = Value::string("1");
            let s_long = Value::string("SwapEffectUpgradeEnable=1;VRROptimizeEnable=0;");
            acc += d.as_dword().unwrap() as usize;
            acc += s_short.as_text().unwrap().len();
            acc += s_long.as_text().unwrap().len();
            acc += reg_slot.describe(&s_long).len();
            acc += stratum_core::slot::hex(&i.to_le_bytes()).len();
        }
        acc
    });

    // 12. Checks + Focus + Image
    let img = image::Image {
        iso: PathBuf::from("win.iso"),
        out: Some(PathBuf::from("out.iso")),
        edition: "Windows 11 Pro".into(),
        account: "Player&1".into(),
        drivers: true,
        lean: true,
        old_pc: true,
        rules: rules().iter().map(|r| r.id.into()).collect(),
    };
    bench_fn(&mut results, "checks_focus_image_100", 10, 100, 200.0, Some(2200), || {
        let mut n = 0usize;
        for _ in 0..100 {
            n += checks::checks(&pc).len();
            n += focus::spare(&pc).unwrap().len();
            n += img.answers().len();
            n += img.apps().len();
        }
        n
    });

    // 13. BIOS 1,000-question NVRAM parse + advise + script
    let nvram = make_nvram_1000();
    bench_fn(&mut results, "bios_parse_advise_script_1000", 3, 20, 600.0, Some(12000), || {
        let qs = bios::parse(black_box(&nvram));
        let adv = bios::advise(&qs);
        let edits: Vec<bios::Edit> = adv.into_iter().flat_map(|a| a.edits).collect();
        bios::script(&nvram, &qs, &edits).unwrap()
    });

    // 14. Zero-dep SHA-256 (1 MiB) and Timestamp RFC-3339 roundtrips (1,000x)
    let blob_1mb = vec![0x5au8; 1024 * 1024];
    bench_fn(&mut results, "sha256_1mb", 2, 15, 4000.0, Some(0), || {
        sha256::digest(black_box(&blob_1mb))
    });
    let ts_now = Timestamp::now();
    bench_fn(&mut results, "timestamp_rfc3339_1000", 10, 50, 200.0, Some(1000), || {
        let mut acc = 0usize;
        for _ in 0..1000 {
            let s = ts_now.to_rfc3339();
            let parsed = Timestamp::parse_rfc3339(&s).unwrap();
            acc += usize::from(parsed == ts_now);
        }
        acc
    });

    // 15. Ledger snapshot load + WAL replay load (prepared once before fsync loops)
    let todo_all = plan(&pc, &host, &empty_led);
    let batch_all: Vec<(&str, &[Change])> =
        todo_all.items.iter().filter(|i| i.ready()).map(|i| (i.rule.id, i.changes())).collect();
    ledger::save(&ledger_path, &mut led200).unwrap();
    bench_fn(&mut results, "ledger_load_200", 5, 30, 220.0, Some(1100), || {
        ledger::load(black_box(&ledger_path)).unwrap()
    });
    {
        let _ = std::fs::remove_dir_all(&tmp);
        let mut h = host.clone();
        Engine::new(&mut h, ledger_path.clone()).apply_batch(&batch_all, |_, _| {}).unwrap();
        bench_fn(&mut results, "ledger_load_wal_replay", 5, 30, 320.0, Some(1200), || {
            ledger::load(black_box(&ledger_path)).unwrap()
        });
    }

    // 16. Ledger save (fsync-bound)
    // Windows `std::fs` allocates UTF-16 path buffers + FILE_RENAME_INFO on every syscall (~10-14 allocs).
    let save_alloc_budget = if cfg!(windows) { Some(25) } else { Some(8) };
    bench_setup(&mut results, "ledger_save_200", 2, 10, 12_000.0, save_alloc_budget, true, || (), |()| {
        ledger::save(black_box(&ledger_path), black_box(&mut led200)).unwrap();
    });

    // 17. Engine apply_batch all ready rules (real file + real sync_all WAL)
    bench_setup(
        &mut results,
        "engine_apply_all_ready",
        1,
        5,
        25_000.0,
        Some(2600),
        true,
        || {
            let _ = std::fs::remove_dir_all(&tmp);
            host.clone()
        },
        |h| {
            let mut engine = Engine::new(h, ledger_path.clone());
            engine.apply_batch(&batch_all, |_, o| { black_box(o); }).unwrap();
        },
    );

    // 18. Engine undo(None) all ready rules (real file + real sync_all UndoIntent + snapshot)
    bench_setup(
        &mut results,
        "engine_undo_all_only",
        1,
        5,
        20_000.0,
        Some(2300),
        true,
        || {
            let _ = std::fs::remove_dir_all(&tmp);
            let mut h = host.clone();
            let mut engine = Engine::new(&mut h, ledger_path.clone());
            engine.apply_batch(&batch_all, |_, _| {}).unwrap();
            h
        },
        |h| {
            let mut engine = Engine::new(h, ledger_path.clone());
            engine.undo(None).unwrap()
        },
    );

    // 19. Engine single-rule apply_batch + undo_batch on active ledger (now WAL-only, no snapshot!)
    let single_slot = Slot::Registry { hive: Hive::Hklm, key: r"SOFTWARE\BenchSingle".into(), name: "V".into() };
    let single_change = [Change { slot: single_slot, now: Value::Absent, want: Value::dword(42) }];
    bench_setup(
        &mut results,
        "engine_single_apply_undo",
        1,
        5,
        20_000.0,
        Some(2450),
        true,
        || {
            let _ = std::fs::remove_dir_all(&tmp);
            let mut h = host.clone();
            let mut engine = Engine::new(&mut h, ledger_path.clone());
            engine.apply_batch(&batch_all, |_, _| {}).unwrap();
            h
        },
        |h| {
            let mut engine = Engine::new(h, ledger_path.clone());
            engine.apply_batch(&[("bench-one", single_change.as_slice())], |_, o| { black_box(o); }).unwrap();
            engine.undo_batch(&["bench-one"]).unwrap()
        },
    );

    // 20. Engine 100 sequential single-change applies (WAL O(1) scaling vs baseline 214,382 allocs!)
    bench_setup(
        &mut results,
        "engine_seq_apply_100",
        1,
        3,
        700_000.0,
        Some(48_000),
        true,
        || {
            let _ = std::fs::remove_dir_all(&tmp);
            SimHost::default()
        },
        |h| {
            let mut e = Engine::new(h, ledger_path.clone());
            for i in 0..100u32 {
                let slot = Slot::Registry {
                    hive: Hive::Hklm,
                    key: format!(r"SOFTWARE\Seq\K{i}").into(),
                    name: "V".into(),
                };
                let c = Change { slot, now: Value::Absent, want: Value::dword(i + 1) };
                black_box(e.apply(&format!("r{i}"), &[c]).unwrap());
            }
        },
    );

    // 21. memory_ns() wall time (full honest 5,000,000 dependent DRAM pointer chases!)
    bench_setup(&mut results, "bench_memory_ns_1x", 1, 3, 650_000.0, None, true, || (), |()| {
        bench::memory_ns()
    });

    let _ = std::fs::remove_dir_all(&tmp);

    if std::env::var_os("STRATUM_BENCH_CHECK").is_some() {
        // Pure-CPU CI gate allows 2.0x on Unix and 3.0x on Windows (HeapAlloc + Xeon VM vs Apple Silicon);
        // hardware-floor fsync/DRAM benches allow 4.5x on virtualized CI storage/EPT. Allocation counts stay strictly 1.0x.
        let is_ci = std::env::var_os("CI").is_some();
        let mut failed = 0usize;
        for row in &results {
            let scale = if !is_ci {
                1.0
            } else if row.hw_bound {
                4.5
            } else if cfg!(windows) {
                3.0
            } else {
                2.0
            };
            let max_us = row.budget_us * scale;
            if row.median_us > max_us {
                eprintln!(
                    "REGRESSION: {} median {:.2} us > budget {:.2} us",
                    row.name, row.median_us, max_us
                );
                failed += 1;
            }
            if let Some(max_allocs) = row.budget_allocs
                && row.allocs > max_allocs
            {
                eprintln!("REGRESSION: {} allocs {} > budget {}", row.name, row.allocs, max_allocs);
                failed += 1;
            }
        }
        if failed > 0 {
            std::process::exit(1);
        }
        println!("All {} benchmarks within regression budgets.", results.len());
    }
}
