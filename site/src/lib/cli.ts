// Mirrors crates/stratum-cli/src/main.rs (clap). Purposes are the doc comments, flags are the real ones.
export type CliCommand = { name: string; purpose: string; example: string; flags: string };

export const CLI_COMMANDS: CliCommand[] = [
  { name: "fingerprint", purpose: "Fingerprint hardware topology: CPU, X3D or P+E, GPU MSI and ReBAR, USB xHCI, UEFI, anti-cheats.", example: "stratum fingerprint --out fp.json", flags: "--out" },
  { name: "probe", purpose: "Emit a WPR .wprp profile, run a live ETW capture, or judge a hillclimb A/B verdict.", example: "stratum probe --live --duration 10 --out probe.json", flags: "--live --duration (15) --emit-wprp --work-dir --out --baseline --candidate --rule-id" },
  { name: "bench", purpose: "Bare-metal micro-benchmarks: timer jitter, scheduler wakeup, DRAM latency.", example: "stratum bench --out bench.json", flags: "--quick --out" },
  { name: "plan", purpose: "Solve a hardware- and anti-cheat-safe plan on the New or OG path.", example: "stratum plan --fingerprint fp.json --probe probe.json --path new --max-tier 2", flags: "--fingerprint --probe --path new|og --max-tier (1) --rules --ack-tier3 --confirm-tier4 --allow-cbs-breaking --allow-anti-cheat-conflicts" },
  { name: "apply", purpose: "Execute a resolved plan, or dry-run it, with atomic double-entry ledger capture.", example: "stratum apply --plan plan.json --dry-run", flags: "--plan --ledger (stratum-ledger.json) --dry-run" },
  { name: "revert", purpose: "Roll back applied transactions in strict reverse ledger order.", example: "stratum revert --ledger stratum-ledger.json", flags: "--ledger --dry-run" },
  { name: "catalog", purpose: "Print the 4-tier rule catalog as JSON.", example: "stratum catalog --max-tier 4", flags: "--max-tier (4)" },
  { name: "myths", purpose: "Print the debunked folklore and placebo tweaks Stratum rejects.", example: "stratum myths", flags: "" },
  { name: "session", purpose: "Compute the opt-in, under 5 MB Session Isolation CPU Sets plan. Zero-resident by default.", example: "stratum session --fingerprint fp.json", flags: "--fingerprint" },
  { name: "gpu", purpose: "Emit a stripped GPU driver plan and shader cache cleanup paths.", example: "stratum gpu --vendor nvidia", flags: "--vendor (nvidia)" },
  { name: "drift-task", purpose: "Emit the zero-resident Scheduled Task that reconciles drift after Windows Update.", example: "stratum drift-task --auto-reconcile", flags: "--exe-path --auto-reconcile" },
];

export const ISO_SAFE = "stratum iso --edition ltsc2024 --profile servicing-safe --emit-unattend autounattend.xml";
export const ISO_DEEP = "stratum iso --edition ltsc2024 --profile og-deep-strip --allow-cbs-breaking --emit-unattend autounattend.xml";
export const VHDX = "stratum vhdx --parent D:\\StratumLab\\Stock-Parent.vhdx --child D:\\StratumLab\\Stratum-Child.vhdx --size-gb 80 --edition pro";
export const UEFI_AUDIT = "stratum uefi --fingerprint fp.json";
export const UEFI_PATCH = 'stratum uefi --fingerprint fp.json --nvram-in nvram.txt --question "Global C-state Control" --option Disabled';
export const TIER4_PLAN = "stratum plan --fingerprint fp.json --path og --max-tier 4 --confirm-tier4 CONFIRM-TIER4";
