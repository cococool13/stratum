// Every figure here is copied from docs/benchmarks.md (COHENPC, v0.1.0 MSVC x64, REA 6.10.1).
// Nothing is rounded beyond what that file prints.

export const MACHINE = {
  name: "COHENPC",
  cpu: "Intel Core i9-13900K",
  cores: "8P + 16E / 32T",
  ram: "64 GiB DDR5-6400",
  board: "ASUS ROG MAXIMUS Z790 DARK HERO",
  bios: "AMI 2202",
  gpu: "NVIDIA GeForce RTX 4060 Ti",
  rebar: "ReBAR 8,192 MiB BAR1",
  nic: "Intel I226-V",
  os: "Windows 11 Pro 26H2 build 26300.9974",
  commit: "v0.1.0",
};

export type Binary = {
  name: string;
  file: string;
  mib: number;
  bytes: string;
  ratio: number;
  dlls: string;
  imports: string;
  runtime: string;
  etw: string;
  solver: string;
  ours: boolean;
};

export const BINARIES: Binary[] = [
  { name: "Stratum CLI + TUI", file: "stratum.exe", mib: 2.27, bytes: "2,378,240 B", ratio: 1.0, dlls: "11", imports: "131 (131 + 0)", runtime: "None (Pure Rust + ratatui)", etw: "Yes", solver: "Yes", ours: true },
  { name: "Stratum GUI", file: "stratum-gui.exe", mib: 4.85, bytes: "5,089,280 B", ratio: 2.1, dlls: "21", imports: "275 (275 + 0)", runtime: "None (Rust eframe / egui + fonts)", etw: "Yes", solver: "Yes", ours: true },
  { name: "AtlasManager v0.6.2", file: "AtlasManager.exe", mib: 27.2, bytes: "28,520,448 B", ratio: 12.0, dlls: "33", imports: "~370", runtime: "None (GPUI)", etw: "No", solver: "No", ours: false },
  { name: "Avallon v2.4.1", file: "Avallon Tweaking Utility", mib: 212.61, bytes: "222,936,992 B", ratio: 93.7, dlls: "Electron", imports: "1,269 (536 + 733)", runtime: "Electron + Chromium", etw: "No", solver: "No", ours: false },
];

export type EtwRow = { type: "DPC" | "ISR"; module: string; events: number; rate: number; ms: number; burn: string; bucket: number };
export const ETW: EtwRow[] = [
  { type: "DPC", module: "Wdf01000.sys", events: 112022, rate: 11202, ms: 267.263, burn: "2.67%", bucket: 64.0 },
  { type: "DPC", module: "nvlddmkm.sys", events: 256, rate: 26, ms: 2.606, burn: "0.03%", bucket: 64.0 },
  { type: "DPC", module: "ntoskrnl.exe", events: 246, rate: 25, ms: 1.95, burn: "0.02%", bucket: 128.0 },
  { type: "DPC", module: "dxgkrnl.sys", events: 69, rate: 7, ms: 0.69, burn: "0.01%", bucket: 64.0 },
  { type: "ISR", module: "Wdf01000.sys", events: 56076, rate: 5608, ms: 9.477, burn: "0.09%", bucket: 64.0 },
  { type: "ISR", module: "dxgkrnl.sys", events: 160, rate: 16, ms: 4.083, burn: "0.04%", bucket: 128.0 },
  { type: "ISR", module: "storport.sys", events: 277, rate: 28, ms: 0.108, burn: "<0.01%", bucket: 2.0 },
];

export const SLEEP_1MS = { n: 150, p50: 1016.8, mean: 1251.4, p99: 1505.4, max: 1505.5, overshoot: 251.4 };
export const WAKEUP = { n: 2000, p50: 0.15, mean: 0.18, p99: 0.25, p999: 0.3, max: 17.15 };
export const TIMER_RES_US = 500.0;
export const DRAM_NS = 31.67;

export const BUILD = { tests: 82, failed: 0, testSeconds: 23.08, clippySeconds: 3.75, guiWorkingSetMiB: 117.32, guiStartSeconds: 2.59 };

export const DIAGNOSIS = {
  code: "DIAG_DPC_STORM",
  module: "Wdf01000.sys",
  dpcs: 112022,
  perSecond: 11202,
  cpuMs: 267.26,
  burn: 2.67,
  isrs: 56076,
  seconds: 10,
  pCores: "256–271",
  eCores: "272–287",
};
