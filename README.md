# Stratum

Profile-Guided Windows 11 OS Compiler, Custom ISO Builder, and Closed-Loop Performance Engine.

Zero Electron. Zero WebView2. Zero unverified folklore. Every rule is classified across 4 explicit risk tiers, grounded in primary binary/documentation/trace evidence, checked by a hardware and anti-cheat constraint solver, and backed by an atomic double-entry rollback ledger.

## Two Paths on One Engine

- **New (PGOS):** Fingerprints CPU topology (single/dual-CCD AMD X3D, Intel hybrid P+E), GPU/MSI/ReBAR, USB xHCI wiring, UEFI posture, and installed anti-cheats. Diagnoses real ETW DPC/ISR and PresentMon 2.x bottlenecks, compiles only valid interventions, verifies before/after deltas, and auto-reverts regressions or measurement noise.
- **OG (Classic):** Deterministic 1-click Official-ISO Compiler (`StandardServicingSafe` and Tier 4 `OgDeepStrip`) plus an expansive categorized tweak matrix with honest tier labels, anti-cheat impact warnings, and full rollback tracking.

## Workspace Layout

- `stratum-types` — Pure zero-IO domain types, risk tiers, hardware topology, ledger, telemetry, and ISO schemas.
- `stratum-catalog` — 4-tier verified rule graph + debunked folklore myth registry with compile/test invariant checks.
- `stratum-solver` — Formal constraint solver (X3D parking invariants, Vanguard/FACEIT/Javelin locks, laptop guards, topological dependency ordering).
- `stratum-ledger` — Atomic double-entry rollback ledger and zero-resident post-Windows-Update EventID 19 drift reconciliation task generator.
- `stratum-probe` — Native Windows hardware fingerprinter (`GetSystemCpuSetInformation`), WPR `.wprp` profile generator, WPA DPC/ISR CSV parser, PresentMon 2.x analyzer, and statistical hillclimb evaluator.
- `stratum-uefi` — 3-layer UEFI/BIOS module (read-only auditor, guarded AMI `SCEWIN` NVRAM patcher with SHA-256 backup and `amifldrv64.sys` cleanup, and pre-boot UEFI fallback guide).
- `stratum-gpu` — Stripped NVIDIA/AMD driver packaging plans and shader-cache cleanup paths.
- `stratum-iso` — Declarative `autounattend.xml` generator (Win11 Pro/Home & IoT Enterprise LTSC 2024), deterministic ISO build planner, and bare-metal Native Boot VHDX A/B lab generator.
- `stratum-session` — Opt-in `<5 MB` Rust Session Isolation Engine (`SetProcessDefaultCpuSets` for dual-CCD X3D & Intel P+E); zero-resident by default.
- `stratum-executor` — Live Windows atomic executor with pre-write state capture and reverse-order rollback.
- `stratum-cli` — Headless CLI and JSON/IPC interface (`stratum --help`).

## Verification

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo check --workspace --target x86_64-pc-windows-msvc
```

License: Apache-2.0.
