import { Tabs } from "@base-ui/react/tabs";
import NumberFlow from "@number-flow/react";
import { Bar, BarChart, Cell, LabelList, ReferenceLine, ResponsiveContainer, Scatter, ScatterChart, XAxis, YAxis, ZAxis } from "recharts";
import { useState } from "react";
import { BINARIES, BUILD, DIAGNOSIS, DRAM_NS, ETW, MACHINE, SLEEP_1MS, TIMER_RES_US, WAKEUP } from "../lib/bench";
import { useDirection } from "../lib/direction";

const HEADLINE = {
  footprint: { value: 93.7, decimals: 1, suffix: "x", caption: "smaller than Avallon v2.4.1, even with full ratatui TUI compiled in" },
  etw: { value: DIAGNOSIS.perSecond, decimals: 0, suffix: " DPC/s", caption: "from Wdf01000.sys at idle, caught in a 10 s capture" },
  latency: { value: DRAM_NS, decimals: 2, suffix: " ns", caption: "per hop through 64 MiB of DDR5-6400" },
} as const;
type Tab = keyof typeof HEADLINE;

const nf = (n: number, d = 0) => n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });

export function Benchmarks() {
  const [tab, setTab] = useState<Tab>("footprint");
  const { direction } = useDirection();
  const t = direction.tokens;
  const h = HEADLINE[tab];

  return (
    <section id="benchmarks" className="sec g-deep" aria-labelledby="bench-h">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="bench-h" className="h2">
            Measured on one real machine. <span className="dim">Nothing estimated.</span>
          </h2>
          <dl className="spec-list mono">
            <div>
              <dt className="sr-only">Host</dt>
              <dd>{MACHINE.name}</dd>
            </div>
            <div>
              <dt className="sr-only">CPU</dt>
              <dd>{MACHINE.cpu} {MACHINE.cores}</dd>
            </div>
            <div>
              <dt className="sr-only">Memory</dt>
              <dd>{MACHINE.ram}</dd>
            </div>
            <div>
              <dt className="sr-only">GPU</dt>
              <dd>{MACHINE.gpu}</dd>
            </div>
            <div>
              <dt className="sr-only">Board</dt>
              <dd>{MACHINE.board}</dd>
            </div>
            <div>
              <dt className="sr-only">OS</dt>
              <dd>{MACHINE.os}</dd>
            </div>
            <div>
              <dt className="sr-only">Commit</dt>
              <dd>commit {MACHINE.commit}</dd>
            </div>
          </dl>
        </div>

        <div className="bench-hero">
          <p className="bench-big tnum" aria-live="polite">
            <NumberFlow value={h.value} format={{ minimumFractionDigits: h.decimals, maximumFractionDigits: h.decimals }} suffix={h.suffix} />
          </p>
          <p className="bench-cap">{h.caption}</p>
        </div>

        <Tabs.Root value={tab} onValueChange={(v) => setTab(v as Tab)} className="btabs">
          <Tabs.List className="btabs-list" aria-label="Benchmark">
            <Tabs.Tab value="footprint" className="btab">
              Binary footprint
            </Tabs.Tab>
            <Tabs.Tab value="etw" className="btab">
              ETW capture
            </Tabs.Tab>
            <Tabs.Tab value="latency" className="btab">
              Latency
            </Tabs.Tab>
            <Tabs.Indicator className="btabs-ind" />
          </Tabs.List>

          <Tabs.Panel value="footprint" className="bpanel">
            <div className="chart-box" role="img" aria-label="Binary size in MiB: Stratum CLI + TUI 2.27, Stratum GUI 4.85, AtlasManager 27.20, Avallon 212.61">
              <ResponsiveContainer width="100%" height={232}>
                <BarChart data={BINARIES} layout="vertical" margin={{ top: 4, right: 96, bottom: 4, left: 0 }} barCategoryGap={14}>
                  <XAxis type="number" hide domain={[0, 220]} />
                  <YAxis type="category" dataKey="name" width={168} tickLine={false} axisLine={false} tick={{ fill: t["deep-fg-2"], fontSize: 14 }} />
                  <Bar dataKey="mib" radius={[0, 3, 3, 0]} isAnimationActive animationDuration={900} animationEasing="ease-out">
                    {BINARIES.map((b) => (
                      <Cell key={b.name} fill={b.ours ? t["signal-text-deep"] : t["deep-fg-3"]} />
                    ))}
                    <LabelList dataKey="mib" position="right" formatter={(v: unknown) => `${nf(Number(v), 2)} MiB`} style={{ fill: t["deep-fg"], fontSize: 14, fontVariantNumeric: "tabular-nums" }} />
                  </Bar>
                </BarChart>
              </ResponsiveContainer>
            </div>
            <div className="table-scroll">
              <table className="rtable">
                <caption>REA 6.10.1 forensic teardown of each shipped binary.</caption>
                <thead>
                  <tr>
                    <th scope="col">Binary</th>
                    <th scope="col" className="num">Size</th>
                    <th scope="col" className="num">vs CLI</th>
                    <th scope="col" className="num">DLLs</th>
                    <th scope="col" className="num">PE imports</th>
                    <th scope="col">Runtime</th>
                    <th scope="col">Native ETW</th>
                    <th scope="col">Topology solver</th>
                  </tr>
                </thead>
                <tbody>
                  {BINARIES.map((b) => (
                    <tr key={b.name} className={b.ours ? "is-ours" : undefined}>
                      <th scope="row">
                        {b.name}
                        <small className="mono">{b.file}</small>
                      </th>
                      <td className="num">
                        {nf(b.mib, 2)} MiB<small className="mono">{b.bytes}</small>
                      </td>
                      <td className="num">{nf(b.ratio, 1)}x</td>
                      <td className="num">{b.dlls}</td>
                      <td className="num">{b.imports}</td>
                      <td>{b.runtime}</td>
                      <td>{b.etw}</td>
                      <td>{b.solver}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p className="footnote">
              Build on {MACHINE.name}: cargo test, {BUILD.tests} passed and {BUILD.failed} failed in {BUILD.testSeconds} s. Clippy with -D warnings, 0 warnings in {BUILD.clippySeconds} s. The GUI holds a{" "}
              {BUILD.guiWorkingSetMiB} MiB working set with its OpenGL context.
            </p>
          </Tabs.Panel>

          <Tabs.Panel value="etw" className="bpanel">
            <div className="table-scroll telemetry">
              <table className="rtable etw">
                <caption>stratum probe --live --duration 10. Parsed end to end: 12 DPC modules, 3 ISR modules, exit 0.</caption>
                <thead>
                  <tr>
                    <th scope="col">Type</th>
                    <th scope="col">Module</th>
                    <th scope="col" className="num">Events</th>
                    <th scope="col" className="num">Per second</th>
                    <th scope="col" className="num">CPU ms</th>
                    <th scope="col" className="num">Core burn</th>
                    <th scope="col" className="bar-col">Share of CPU time</th>
                  </tr>
                </thead>
                <tbody>
                  {ETW.map((r) => (
                    <tr key={r.type + r.module} className={r.module === "Wdf01000.sys" && r.type === "DPC" ? "is-hot" : undefined}>
                      <td className="mono">{r.type}</td>
                      <th scope="row" className="mono">
                        {r.module}
                      </th>
                      <td className="num">{nf(r.events)}</td>
                      <td className="num">{nf(r.rate)}</td>
                      <td className="num">{nf(r.ms, 3)}</td>
                      <td className="num">{r.burn}</td>
                      <td className="bar-col">
                        <span className="hbar" style={{ ["--w" as string]: `${Math.max(0.4, (r.ms / 267.263) * 100)}%` }} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="diag">
              <p className="diag-code mono">{DIAGNOSIS.code}</p>
              <p>
                Sustained DPC storm in Wdf01000.sys: {nf(DIAGNOSIS.perSecond)} DPC/s, {DIAGNOSIS.burn}% of a CPU core. It traces to the shared Z790 PCH xHCI controller carrying the mouse, keyboard and an
                Xbox 360 controller, and to an unmoderated Intel I226-V (ITR=0, no RSS exposed). The solver then split the hybrid CPU: P-cores {DIAGNOSIS.pCores} for the game, E-cores {DIAGNOSIS.eCores} for
                everything else.
              </p>
            </div>
          </Tabs.Panel>

          <Tabs.Panel value="latency" className="bpanel">
            <div className="chart-box telemetry" role="img" aria-label="Sleep 1 ms, n 150: p50 1,016.8, mean 1,251.4, p99 1,505.4, max 1,505.5 microseconds">
              <p className="chart-title">Sleep(1 ms), n = {SLEEP_1MS.n}. Where each percentile actually woke up.</p>
              <ResponsiveContainer width="100%" height={150}>
                <ScatterChart margin={{ top: 28, right: 40, bottom: 8, left: 40 }}>
                  <XAxis type="number" dataKey="us" domain={[950, 1560]} ticks={[1000, 1250, 1500]} tickFormatter={(v: number) => `${nf(v)} µs`} tickLine={false} axisLine={{ stroke: t["deep-line"] }} tick={{ fill: t["deep-fg-2"], fontSize: 13 }} />
                  <YAxis type="number" dataKey="y" hide domain={[0, 2]} />
                  <ZAxis range={[90, 90]} />
                  <ReferenceLine x={1000} stroke={t["deep-fg-3"]} strokeDasharray="2 4" label={{ value: "requested 1,000 µs", position: "top", fill: t["deep-fg-2"], fontSize: 12 }} />
                  <Scatter
                    data={[
                      { us: SLEEP_1MS.p50, y: 1, l: "p50" },
                      { us: SLEEP_1MS.mean, y: 1, l: "mean" },
                      { us: SLEEP_1MS.p99, y: 1, l: "p99 / max" },
                    ]}
                    fill={t["signal-text-deep"]}
                    isAnimationActive={false}
                  >
                    <LabelList dataKey="l" position="bottom" offset={12} style={{ fill: t["deep-fg"], fontSize: 13 }} />
                  </Scatter>
                </ScatterChart>
              </ResponsiveContainer>
            </div>
            <div className="table-scroll">
              <table className="rtable">
                <caption>stratum bench on {MACHINE.name}.</caption>
                <thead>
                  <tr>
                    <th scope="col">Subsystem</th>
                    <th scope="col">Metric</th>
                    <th scope="col" className="num">Measured</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <th scope="row">Kernel timer (NtQueryTimerResolution)</th>
                    <td>Active resolution</td>
                    <td className="num">{nf(TIMER_RES_US, 1)} µs</td>
                  </tr>
                  <tr>
                    <th scope="row">Sleep(1 ms), n = {SLEEP_1MS.n}</th>
                    <td>p50 / mean / p99 / max</td>
                    <td className="num">
                      {nf(SLEEP_1MS.p50, 1)} / {nf(SLEEP_1MS.mean, 1)} / {nf(SLEEP_1MS.p99, 1)} / {nf(SLEEP_1MS.max, 1)} µs
                    </td>
                  </tr>
                  <tr>
                    <th scope="row">Timer overshoot</th>
                    <td>Mean above 1,000 µs</td>
                    <td className="num">+{nf(SLEEP_1MS.overshoot, 1)} µs</td>
                  </tr>
                  <tr>
                    <th scope="row">Thread wakeup, n = {nf(WAKEUP.n)}</th>
                    <td>p50 / mean / p99 / p99.9 / max</td>
                    <td className="num">
                      {WAKEUP.p50} / {WAKEUP.mean} / {WAKEUP.p99} / {WAKEUP.p999.toFixed(2)} / {WAKEUP.max} µs
                    </td>
                  </tr>
                  <tr>
                    <th scope="row">DRAM pointer chase, 64 MiB, 2,000,000 hops</th>
                    <td>Random access latency</td>
                    <td className="num">{DRAM_NS} ns / hop</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </Tabs.Panel>
        </Tabs.Root>
      </div>
    </section>
  );
}
