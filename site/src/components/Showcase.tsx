import { Tabs } from "@base-ui/react/tabs";
import { useState } from "react";
import { DotReadout } from "./DotReadout";
import { BINARIES, DIAGNOSIS, DRAM_NS, MACHINE, SLEEP_1MS, TIMER_RES_US, WAKEUP } from "../lib/bench";
import { COUNTS } from "../lib/data";

type Line = [string, string];
const CLI: Record<string, { cmd: string; lines: Line[] }> = {
  plan: {
    cmd: "stratum plan --probe probe.json --path new --max-tier 2",
    lines: [
      ["fingerprint", `${MACHINE.cpu}  ${MACHINE.cores}  ${MACHINE.gpu}  ${MACHINE.rebar}`],
      ["probe", "12 DPC modules  3 ISR modules  10 s  exit 0"],
      ["diagnosis", `${DIAGNOSIS.code}  ${DIAGNOSIS.module}  ${DIAGNOSIS.perSecond} DPC/s  ${DIAGNOSIS.burn}% of a core`],
      ["session", `P-cores ${DIAGNOSIS.pCores} game  E-cores ${DIAGNOSIS.eCores} background`],
      ["rebar", "enabled, 8,192 MiB BAR1. No alert."],
      ["catalog", `${COUNTS.rules} rules  T1 ${COUNTS.byTier[0]}  T2 ${COUNTS.byTier[1]}  T3 ${COUNTS.byTier[2]}  T4 ${COUNTS.byTier[3]}  ${COUNTS.myths} myths refused`],
      ["solver", "max tier 2. Anti-cheat locks and dependency order checked."],
    ],
  },
  watch: {
    cmd: "stratum watch --render-once",
    lines: [
      ["mode", "[DRY-RUN]  COHENPC  i9-13900K  RTX 4060 Ti  theme oxide-haze"],
      ["[1] topo", "P-cores 0-15 game  E-cores 16-31 background  ReBAR 8,192 MiB"],
      ["[2] dpc/isr", "Wdf01000.sys  11,202/s  267.26 ms  (2.67% core burn)"],
      ["[3] catalog", `${COUNTS.rules} rules loaded  59 accepted in New PGOS tier 2  0 blocked`],
      ["[4] ledger", "Ledger empty: no live apply recorded. Press : for commands, t for theme."],
    ],
  },
  bench: {
    cmd: "stratum bench",
    lines: [
      ["timer", `NtQueryTimerResolution  ${TIMER_RES_US.toFixed(1)} µs`],
      ["sleep(1ms)", `p50 ${SLEEP_1MS.p50}  mean ${SLEEP_1MS.mean}  p99 ${SLEEP_1MS.p99}  max ${SLEEP_1MS.max} µs`],
      ["overshoot", `+${SLEEP_1MS.overshoot} µs mean`],
      ["wakeup", `p50 ${WAKEUP.p50}  p99 ${WAKEUP.p99}  p99.9 ${WAKEUP.p999.toFixed(2)}  max ${WAKEUP.max} µs`],
      ["dram", `64 MiB pointer chase  ${DRAM_NS} ns / hop`],
    ],
  },
  probe: {
    cmd: "stratum probe --live --duration 10",
    lines: [
      ["DPC", "Wdf01000.sys   112,022   11,202/s   267.263 ms   2.67%"],
      ["DPC", "nvlddmkm.sys       256       26/s     2.606 ms   0.03%"],
      ["DPC", "ntoskrnl.exe       246       25/s     1.950 ms   0.02%"],
      ["ISR", "Wdf01000.sys    56,076    5,608/s     9.477 ms   0.09%"],
      ["ISR", "dxgkrnl.sys        160       16/s     4.083 ms   0.04%"],
      ["flag", `${DIAGNOSIS.code}`],
    ],
  },
  theme: {
    cmd: "stratum theme show",
    lines: [
      ["active", "oxide-haze  (saved in stratum-theme.toml, shared with stratum-gui)"],
      ["palette", "#232836 bg  #E2D8C7 ink  #7C2D32 accent  #C57B71 hot"],
      ["surface", "5% film grain  18 px CRT triad inside telemetry cells"],
      ["contrast", "19 of 19 WCAG AA pairs pass (10.42:1 primary ink on canvas)"],
    ],
  },
};

export function Showcase() {
  const [surface, setSurface] = useState("cli");
  const [cli, setCli] = useState<keyof typeof CLI>("plan");
  const run = CLI[cli];
  return (
    <section id="preview" className="sec g-paper" aria-labelledby="preview-h">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="preview-h" className="h2">
            A {BINARIES[0].mib} MiB CLI. <span className="dim">A native GUI on the same engine.</span>
          </h2>
          <p className="lede">Script it headless with JSON output, or open the Rust GUI. Neither ships a browser engine. Switch the direction above and both follow.</p>
        </div>

        <Tabs.Root value={surface} onValueChange={(v) => setSurface(String(v))} className="show">
          <Tabs.List className="seg" aria-label="Surface">
            <Tabs.Tab value="cli" className="seg-opt">
              Guided CLI
            </Tabs.Tab>
            <Tabs.Tab value="gui" className="seg-opt">
              Native GUI
            </Tabs.Tab>
            <Tabs.Indicator className="seg-ind" />
          </Tabs.List>

          <Tabs.Panel value="cli" className="show-panel">
            <div className="term telemetry">
              <div className="term-bar">
                <span className="mono">stratum.exe</span>
                <div className="term-runs" role="group" aria-label="Command">
                  {(Object.keys(CLI) as (keyof typeof CLI)[]).map((k) => (
                    <button key={k} type="button" className={`term-run ${cli === k ? "is-on" : ""}`} aria-pressed={cli === k} onClick={() => setCli(k)}>
                      {k}
                    </button>
                  ))}
                </div>
              </div>
              <pre className="term-body" aria-live="polite">
                <span className="term-cmd">
                  <span className="term-prompt">PS C:\&gt; </span>
                  {run.cmd}
                </span>
                {"\n"}
                {run.lines.map(([k, v], i) => (
                  <span key={cli + i} className={`term-line ${k === "flag" || k === "diagnosis" || v.startsWith("Wdf01000.sys   112") ? "is-hot" : ""}`} style={{ ["--i" as string]: i }}>
                    {k.padEnd(12, " ")}
                    {v}
                    {"\n"}
                  </span>
                ))}
              </pre>
            </div>
            <p className="footnote">Output shortened and restyled for this page. Every figure comes from the {MACHINE.name} run at commit {MACHINE.commit}.</p>
          </Tabs.Panel>

          <Tabs.Panel value="gui" className="show-panel">
            <div className="gui">
              <aside className="gui-side">
                <p className="gui-brand">STRATUM</p>
                {["1 Home", "2 Telemetry", "3 Matrix", "4 Ledger", "5 System"].map((v, i) => (
                  <span key={v} className={`gui-nav ${i === 1 ? "is-on" : ""}`}>
                    {v}
                  </span>
                ))}
              </aside>
              <div className="gui-main">
                <p className="gui-h">Telemetry &amp; Live Instrument</p>
                <div className="gui-read telemetry">
                  <DotReadout value={DIAGNOSIS.perSecond} size={7} label={`${DIAGNOSIS.perSecond} DPC per second`} />
                  <div className="gui-read-label">
                    <b>DPC/s, {DIAGNOSIS.module}</b>
                    <span>
                      {DIAGNOSIS.burn}% of a core at idle, {DIAGNOSIS.isrs.toLocaleString("en-US")} ISRs in 10 s
                    </span>
                  </div>
                </div>
                <dl className="gui-facts">
                  <div>
                    <dt>Board / BIOS</dt>
                    <dd>
                      {MACHINE.board}, {MACHINE.bios}
                    </dd>
                  </div>
                  <div>
                    <dt>Game CPU Sets</dt>
                    <dd className="tnum">{DIAGNOSIS.pCores}</dd>
                  </div>
                  <div>
                    <dt>Background Sets</dt>
                    <dd className="tnum">{DIAGNOSIS.eCores}</dd>
                  </div>
                </dl>
                <div className="gui-foot">
                  <span className="gui-status">DRY-RUN active. Press Ctrl+K for command palette, F2 for theme.</span>
                  <span className="gui-btn">Run Live ETW Probe</span>
                </div>
              </div>
            </div>
            <p className="footnote">Ships as a standalone pure-Rust native binary (stratum-gui.exe, eframe / egui) with embedded Gabarito and JetBrains Mono fonts, shared stratum-theme.toml skins, and zero WebView2.</p>
          </Tabs.Panel>
        </Tabs.Root>
      </div>
    </section>
  );
}
