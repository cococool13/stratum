import { RadioGroup } from "@base-ui/react/radio-group";
import { Radio } from "@base-ui/react/radio";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { COUNTS } from "../lib/data";

type Stage = { name: string; cmd: string; work: string };
const PATHS: Record<"new" | "og", { name: string; long: string; line: string; stages: Stage[] }> = {
  new: {
    name: "New",
    long: "Profile-guided OS compiler",
    line: "Measures this machine, changes only what the trace blames, and keeps a change only if the next trace agrees.",
    stages: [
      { name: "Fingerprint", cmd: "stratum fingerprint --out fp.json", work: "CPU Sets topology (8P + 16E), GPU MSI and ReBAR, xHCI wiring, UEFI posture, installed anti-cheats." },
      { name: "Probe", cmd: "stratum probe --live --duration 10", work: "WPR and xperf DPC/ISR capture plus PresentMon 2.x. Flags DIAG_DPC_STORM in Wdf01000.sys." },
      { name: "Solve", cmd: "stratum plan --fingerprint fp.json --path new --max-tier 2", work: "Constraint solver: X3D parking, Vanguard, FACEIT and Javelin locks, laptop guards, dependency order." },
      { name: "Apply", cmd: "stratum apply --plan plan.json --dry-run", work: "Captures every prior value first, then writes it into an atomic double-entry ledger." },
      { name: "Verify", cmd: "stratum probe --baseline a.json --candidate b.json", work: "Hillclimb A/B verdict. A regression or plain noise reverts in reverse ledger order." },
    ],
  },
  og: {
    name: "OG",
    long: "Official-ISO compiler and manual matrix",
    line: "You pick. Stratum builds a deterministic image, labels every rule honestly, and still records how to undo it.",
    stages: [
      { name: "Official ISO", cmd: "stratum iso --edition ltsc2024 --profile servicing-safe", work: "Deterministic build plan and autounattend.xml for Win11 Pro, Home or IoT Enterprise LTSC 2024." },
      { name: "Deep-Strip", cmd: "stratum iso --profile og-deep-strip --allow-cbs-breaking", work: "Tier 4. Offline WIM pruning that breaks CBS servicing: no cumulative updates afterwards." },
      { name: "Rule matrix", cmd: "stratum catalog --max-tier 4", work: `${COUNTS.rules} rules in 12 categories, each with its tier, evidence and anti-cheat impact.` },
      { name: "UEFI", cmd: "stratum uefi --fingerprint fp.json --question \"Global C-state Control\" --option Disabled", work: "AMI SCEWIN NVRAM edit with a SHA-256 backup and amifldrv64.sys cleanup." },
      { name: "Rollback", cmd: "stratum revert --ledger stratum-ledger.json", work: "Every applied transaction, undone in strict reverse order." },
    ],
  },
};

export function Paths() {
  const [path, setPath] = useState<"new" | "og">("new");
  const p = PATHS[path];
  return (
    <section id="paths" className="sec g-paper" aria-labelledby="paths-h">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="paths-h" className="h2">
            Two paths. <span className="dim">One engine underneath.</span>
          </h2>
          <p className="lede">Both paths share the catalog, the solver and the ledger. They differ in who decides what to change: the trace, or you.</p>
        </div>

        <RadioGroup className="picker" value={path} onValueChange={(v) => setPath(v as "new" | "og")} aria-label="Path">
          {(["new", "og"] as const).map((k) => (
            <Radio.Root key={k} value={k} className="picker-opt">
              {path === k && <motion.span layoutId="picker-light" className="picker-light" transition={{ type: "spring", stiffness: 420, damping: 36 }} />}
              <span className="picker-well" aria-hidden>
                <Radio.Indicator className="picker-dot" />
              </span>
              <span className="picker-text">
                <b>{PATHS[k].name}</b>
                <span>{PATHS[k].long}</span>
              </span>
            </Radio.Root>
          ))}
        </RadioGroup>

        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={path}
            className="route"
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0, transition: { duration: 0.42, ease: [0.16, 1, 0.3, 1] } }}
            exit={{ opacity: 0, y: -6, transition: { duration: 0.28, ease: [0.4, 0, 1, 1] } }}
          >
            <p className="route-line">{p.line}</p>
            <ol className="route-stages">
              {p.stages.map((s, i) => (
                <li key={s.name} className="route-stage" style={{ ["--i" as string]: i }}>
                  <span className="route-pill">{s.name}</span>
                  <code className="route-cmd">{s.cmd}</code>
                  <p className="route-work">{s.work}</p>
                </li>
              ))}
            </ol>
          </motion.div>
        </AnimatePresence>
      </div>
    </section>
  );
}
