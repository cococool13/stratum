# Stratum `v0.1.0` Bare-Metal Benchmarks & Competitive Analysis (`COHENPC`)

All figures below were measured directly on bare-metal **COHENPC** (`Intel Core i9-13900K` 8P+16E / 32T, `64 GiB DDR5-6400`, `ASUS ROG MAXIMUS Z790 DARK HERO` AMI BIOS `2202`, `NVIDIA GeForce RTX 4060 Ti` ReBAR 8,192 MiB BAR1, `Intel I226-V`, `Razer Viper V3 Pro`, `Windows 11 Pro 26H2 build 26300.9974`) running native `x86_64-pc-windows-msvc` binaries (`v0.1.0`, `13` Rust crates). Active gaming OS settings on `COHENPC` were never altered during benchmarking; all live Windows E2E tests ran on isolated temporary keys/tasks/child processes and verified clean teardown.

---

## 1. Binary Footprint & Supply-Chain Surface (REA `6.10.1` + Native MSVC Measured)

| Product | Binary Size | Ratio vs. Stratum CLI | Runtime / Engine | PE Imports (Normal + Delay) | Native ETW + PresentMon | Hardware Topology Solver | Atomic Double-Entry Rollback |
|---|---:|---:|---|---:|---|---|---|
| **Stratum CLI + TUI (`stratum.exe` v0.1.0)** | **2.27 MiB** (`2,378,240 B`) | **1.0×** | Pure Rust + `ratatui` | **131** (0 delay, CLI base) | **Yes** (`wpr` + `xperf` + PresentMon) | **Yes** (`GetSystemCpuSetInformation`) | **Yes** (per-action JSON ledger) |
| **Stratum GUI (`stratum-gui.exe` v0.1.0)** | **4.85 MiB** (`5,089,280 B`) | **2.1×** | Pure Rust `eframe`/`egui` + embedded Gabarito/JetBrains Mono | **275** (0 delay, GUI base) | **Yes** (live non-blocking 10 s ETW probe) | **Yes** | **Yes** (1-click reverse rollback) |
| **Stratum Portable Zip (`v0.1.0`)** | **3.40 MiB** (`3,560,549 B`) | **1.5×** | Both CLI + GUI binaries combined | — | **Yes** | **Yes** | **Yes** |
| **AtlasManager v0.6.2 (`AtlasManager.exe`)** | **27.20 MiB** (`28,520,448 B`) | **12.0×** | Rust GPUI + AME Wizard playbook | ~370 (33 DLLs) | **No** (`0` ETW imports) | **No** (`0` CPU Sets / SetupAPI imports) | **No** (no per-rule reversible ledger) |
| **Avallon Tweaking Utility v2.4.1** | **212.61 MiB** (`222,936,992 B`) | **93.7×** | Electron + Chromium + Firestore/Cloud Functions bridge | **1,269** (536 + 733 delay) | **No** | **No** | **Partial** (restore points / script toggles) |
| **CTT WinUtil** | PowerShell + WPF script | — | Remote `iwr \| iex` PowerShell + WPF | Runtime script | **No** | **No** | **Partial** (manual undo checkboxes) |
| **ReviOS (AME Playbook)** | Playbook + AME Wizard | — | Offline/in-place script bundle | — | **No** | **No** | **No** (reinstall required for stripped components) |

- **Native MSVC Verification on `COHENPC` (`v0.1.0`):**
  - `cargo test --workspace`: **82 passed, 0 failed, 0 ignored** (including 3 live Windows kernel/OS E2E tests: isolated HKCU Registry atomic apply+rollback, isolated Task Scheduler atomic apply+rollback, and live `SetProcessDefaultCpuSets` / `GetProcessDefaultCpuSets` P-core pinning).
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - `stratum-gui.exe --capture`: **24 / 24** valid `1280×820` screenshots (8 views × 3 themes) natively on Windows 11 26H2.
  - Zero-resident EventID 19 Drift Task XML: validated live via `schtasks /Create` (`exit 0`, `Status: Ready`) and deleted cleanly.
  - REA Evidence IDs (`COHENPC` MSVC binaries): `ev_b515b875...` (`stratum.exe` hardening), `ev_05bad010...` (`stratum.exe` imports), `ev_b2ffb6c3...` (`stratum-gui.exe` hardening), `ev_320e0850...` (`stratum-gui.exe` imports).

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

What Avallon Tweaks (already active on `COHENPC`!) missed completely — and what Stratum's closed-loop PGOS caught in 10 seconds:

| Type | Module | Events (10 s) | Rate (/s) | Total CPU Time (ms) | Core Burn (%) | Max Bucket (µs) |
|---|---|---:|---:|---:|---:|---:|
| **DPC** | `Wdf01000.sys` | **112,022** | **11,202** | **267.263** | **2.67%** | 64.0 |
| **DPC** | `nvlddmkm.sys` | 256 | 26 | 2.606 | 0.03% | 64.0 |
| **DPC** | `ntoskrnl.exe` | 246 | 25 | 1.950 | 0.02% | 128.0 |
| **DPC** | `dxgkrnl.sys` | 69 | 7 | 0.690 | 0.01% | 64.0 |
| **ISR** | `Wdf01000.sys` | **56,076** | **5,608** | **9.477** | 0.09% | 64.0 |
| **ISR** | `dxgkrnl.sys` | 160 | 16 | 4.083 | 0.04% | 128.0 |
| **ISR** | `storport.sys` | 277 | 28 | 0.108 | <0.01% | 2.0 |

### Real Hardware Findings Stratum Diagnosed on `COHENPC`
1. **`DIAG_DPC_STORM` (`Wdf01000.sys`):** `11,202 DPC/s` (`267.26 ms` / `2.67%` of a full CPU core burned at idle) plus `5,608 ISR/s`.
2. **`DIAG_USB_HIGH_POLL_CONTENTION`:** `Razer Viper V3 Pro`, `MonsGeek Keyboard`, and `Xbox 360 Controller` all share the Z790 PCH chipset xHCI (`PCI\VEN_8086&DEV_7A60`) while the second xHCI controller (`PCI\VEN_8086&DEV_1138`) sits completely idle — correlated directly with the `Wdf01000.sys` interrupt storm.
3. **Avallon Power Plan Audit (`22222222-...`):** Active `IDLEDISABLE=1` (forcing idle disabled across all cores) and `PERFCHECK=5000 ms` (slowing P-state response from 30 ms to 5 s) while leaving `Intel I226-V` (`e2fn.sys`) without RSS.
4. **Exact Hybrid P+E Topology Partition:** `P-cores` (OS CPU Sets `256–271` / logical `0–15`) isolated for active games, `E-cores` (`272–287` / logical `16–31`) isolated for background apps via `SetProcessDefaultCpuSets`.
5. **Zero False Positives:** Correctly detected RTX 4060 Ti Resizable BAR ON (`8,192 MiB BAR1`), `is_vcache_ccd = false` on Intel E-cores, clean `DISM /CheckHealth`, and active `EasyAntiCheat_EOS` + `BEService` anti-cheat posture.

---

## 4. Why Stratum Beats Avallon, AtlasOS, CTT WinUtil, and ReviOS

| Capability | Stratum `v0.1.0` | Avallon v2.4.1 | AtlasOS 0.6.2 | CTT WinUtil | ReviOS |
|---|---|---|---|---|---|
| **Price & Open Source** | **100% Free & Open Source (Apache-2.0)** | Paid / Closed-source Electron | Free (Playbook + Manager) | Free (MIT PowerShell) | Free (Playbook) |
| **Closed-Loop ETW + PresentMon Measurement** | **Yes** (`wpr` + `xperf` + PresentMon + hillclimb A/B) | No | No | No | No |
| **Hardware-Aware Constraint Solver** | **Yes** (Dual-CCD X3D protection, Intel P+E, USB topology, ReBAR, laptop thermal guards) | Static checklist | Static playbook | Static checkboxes | Static playbook |
| **Anti-Cheat Pre-Flight Conflict Locks** | **Yes** (Vanguard, FACEIT, EA Javelin, EAC, BattlEye) | Manual warnings | Manual docs | Manual warnings | Manual docs |
| **Dual Path (Auto PGOS + OG ISO/Matrix)** | **Yes** (Both paths on one Rust engine) | Manual toggles only | Playbook only | Manual + ISO creator | Playbook only |
| **Official-ISO Compiler + VHDX A/B Lab** | **Yes** (`Servicing-Safe` + Tier 4 `OG Deep-Strip` + `Compile-StratumISO.ps1` + Native Boot VHDX) | No | Post-install playbook | MicroWin ISO only | Post-install playbook |
| **3-Layer UEFI/BIOS Engine (Read-Only + Guarded SCEWIN + Pre-Boot)** | **Yes** (SHA-256 backup + anti-cheat lock + `amifldrv64.sys` unload) | Bundles raw `SCEWIN` | No | No | No |
| **Atomic Double-Entry Rollback Ledger** | **Yes** (exact prior-state capture for Reg, PowerCfg, Services, Tasks, BCD, IRQ) | Restore points only | Partial / reinstall | Manual undo | Reinstall |
| **Zero-Resident Drift Reconciliation** | **Yes** (EventID 19 Scheduled Task, `0 MB` RAM while gaming) | Background Electron / updater | Manual re-run | Manual re-run | Manual re-run |
| **Opt-In `<5 MB` CPU Sets Session Isolation** | **Yes** (`SetProcessDefaultCpuSets`, zero hard-affinity conflicts) | No | No | No | No |
| **Myth-Busting Guardrails** | **93 classified rules + 11 explicitly debunked myths** | Ships folklore power/reg tweaks | Cleans several myths | Ships mixed tweaks | Cleans several myths |
| **UI & Binary Craft** | **2.27 MiB CLI+TUI / 4.85 MiB native Rust GUI**, 3 shared themes, `Ctrl+K` palette | 212.61 MiB Electron app (35-card toggle wall) | 27.20 MiB GPUI manager | PowerShell WPF checkbox grid | AME Wizard GUI |
