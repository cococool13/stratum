# Stratum Bare-Metal Benchmarks & Competitive Stats (`COHENPC`)

All numbers below were measured directly on bare-metal **COHENPC** (`Intel Core i9-13900K` 8P+16E / 32T, `64 GiB DDR5-6400`, `ASUS ROG MAXIMUS Z790 DARK HERO` AMI BIOS `2202`, `NVIDIA GeForce RTX 4060 Ti` ReBAR 8,192 MiB BAR1, `Intel I226-V`, `Razer Viper V3 Pro`, `Windows 11 Pro 26H2 build 26300.9974`) running native `x86_64-pc-windows-msvc` binaries at commit `f91ce6e`. Zero gaming OS settings were modified during benchmarking (`--dry-run` enforced for `apply`).

---

## 1. Binary Footprint & Supply-Chain Surface (REA `6.10.1` Measured)

| Product | Binary Size | Ratio vs. Stratum CLI | DLLs | PE Imports (Normal + Delay) | WebView2 / Electron | Native ETW + PresentMon | Hardware Topology Solver |
|---|---:|---:|---:|---:|---|---|---|
| **Stratum CLI (`stratum.exe`)** | **1.56 MiB** (`1,636,352 B`) | **1.0x** | 11 | **131** (131 + 0) | None | Yes (`wpr` + `xperf` + PresentMon) | Yes (`GetSystemCpuSetInformation`) |
| **Stratum GUI (`stratum-gui.exe`)** | **3.96 MiB** (`4,156,928 B`) | **2.5x** | 21 | **275** (275 + 0) | None (pure Rust `eframe`/`egui`) | Yes | Yes |
| **AtlasManager v0.6.2 (`AtlasManager.exe`)** | 27.20 MiB (`28,520,448 B`) | 17.4x | 33 | ~370 | None (GPUI) | No (0 ETW imports) | No (0 CPU Sets / SetupAPI imports) |
| **Avallon Tweaking Utility v2.4.1** | 212.61 MiB (`222,936,992 B`) | **136.2x** | Electron | **1,269** (536 + 733) | Electron + Chromium | No | No |

- **Native MSVC Build & Test Speed on `COHENPC`:**
  - `cargo test --workspace`: **20 passed, 0 failed** in **0.96 s**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings** in **4.65 s**
  - `stratum-gui.exe` live smoke test: started cleanly (`HasExited == false` at 2.59 s), `WorkingSet64 = 117.32 MiB` (OpenGL context), clean exit.
- **REA Evidence IDs (`COHENPC` native MSVC binaries):**
  - `stratum.exe` hardening: `ev_b515b875426e030afc55689d7dc88e53c9d4260d25ec41a685e8ee081b66ddf0`
  - `stratum.exe` imports: `ev_05bad010ba3176f72316c009dc3d78a9cbb1fad410f3bb92fff1e453477017eb` (`GetSystemCpuSetInformation` in `kernel32.dll`, `NtQueryTimerResolution` in `ntdll.dll`)
  - `stratum-gui.exe` hardening: `ev_b2ffb6c3689d5108022a6074d745486ffb44fcab6d47040410017129cc840ef5`
  - `stratum-gui.exe` imports: `ev_320e085075c13d84fda13d4d9ec12d3abc007b24bcf712b76e573058a285e7cc`

---

## 2. Live Bare-Metal Latency Micro-Benchmarks (`stratum bench` on `COHENPC`)

| Subsystem | Metric | Measured Value |
|---|---|---:|
| **Windows Kernel Timer (`NtQueryTimerResolution`)** | Active OS Timer Resolution | **500.0 µs** (0.500 ms) |
| **Timer Precision (`Sleep(1ms)`, n=150)** | p50 / Mean / p99 / Max | **1,016.8** / **1,251.4** / **1,505.4** / **1,505.5 µs** |
| **Timer Overshoot** | Mean Overshoot above 1,000 µs | **+251.4 µs** |
| **Scheduler Thread Wakeup (n=2,000)** | p50 / Mean / p99 / p99.9 / Max | **0.15** / **0.18** / **0.25** / **0.30** / **17.15 µs** |
| **64 MiB DRAM Pointer-Chase (2,000,000 hops, >36 MiB L3)** | Random DRAM Access Latency | **31.67 ns / hop** |

---

## 3. Live 10-Second Native ETW Kernel Capture (`stratum probe --live --duration 10` on `COHENPC`)

Parsed natively end-to-end by Stratum (`dpc_stats.len() = 12`, `isr_stats.len() = 3`, exit code `0`, zero manual workarounds):

| Type | Module | Events (10 s) | Rate (/s) | Total CPU Time (ms) | Core Burn (%) | Max Bucket (µs) |
|---|---|---:|---:|---:|---:|---:|
| **DPC** | `Wdf01000.sys` | **112,022** | **11,202** | **267.263** | **2.67%** | 64.0 |
| **DPC** | `nvlddmkm.sys` | 256 | 26 | 2.606 | 0.03% | 64.0 |
| **DPC** | `ntoskrnl.exe` | 246 | 25 | 1.950 | 0.02% | 128.0 |
| **DPC** | `dxgkrnl.sys` | 69 | 7 | 0.690 | 0.01% | 64.0 |
| **ISR** | `Wdf01000.sys` | **56,076** | **5,608** | **9.477** | 0.09% | 64.0 |
| **ISR** | `dxgkrnl.sys` | 160 | 16 | 4.083 | 0.04% | 128.0 |
| **ISR** | `storport.sys` | 277 | 28 | 0.108 | <0.01% | 2.0 |

**Automated PGOS Diagnosis (`stratum plan --path new --max-tier 2`):**
- Flagged **`DIAG_DPC_STORM`**: `Sustained DPC interrupt storm in Wdf01000.sys: 11202 DPC/s (2.67% of a CPU core)` — directly correlating with shared Z790 PCH chipset xHCI (`Razer Viper V3 Pro` + `MonsGeek Keyboard` + `Xbox 360 Controller` on `PCI\VEN_8086&DEV_7A60`) and unmoderated `Intel I226-V` (`ITR=0`, no RSS exposed by `e2fn.sys`).
- Computed exact Intel hybrid CPU Sets partition (`stratum session`): **P-cores `256–271`** for active games, **E-cores `272–287`** for background apps.
- Verified **0 false-positive ReBAR alerts** (`rebar_enabled = true`, 8,192 MiB BAR1), **0 CBS corruption** (`DISM /CheckHealth` clean), **93 classified rules** across Tiers 1–4, and **11 documented myths**.
