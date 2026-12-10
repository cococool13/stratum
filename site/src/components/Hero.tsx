// Ported from Construct Design · canopy (https://www.tobiadonadon.com/projects/construct/design?block=canopy).
// Geometry, layer depths, curves and the autoplay script are Canopy's; the product, data and palette are Stratum's.
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { HazeShader } from "./HazeShader";
import { InstallLine } from "./InstallLine";
import { DotReadout } from "./DotReadout";
import { ruleById } from "../lib/data";
import { DIAGNOSIS, MACHINE } from "../lib/bench";
import { useDirection } from "../lib/direction";

type Col = 0 | 1 | 2 | 3;
type Card = { id: string; title: string; tier: 1 | 2; area: string; col: Col; spec?: boolean };
const COLS = ["Diagnosed", "Planned", "Applied", "Verified"];
// Real rule ids from the catalog; titles shortened to fit a card.
const START: Card[] = [
  { id: "usb.xhci.msi_mode", title: "MSI-X on the mouse xHCI controller", tier: 1, area: "USB", col: 0, spec: true },
  { id: "power.usb.disable_usb3_link_pm", title: "USB 3.0 link power management off on AC", tier: 1, area: "Power", col: 0 },
  { id: "kernel.irq.isolate_gpu_nic_usb_affinity", title: "GPU, NIC and xHCI interrupts off core 0", tier: 2, area: "Kernel", col: 1, spec: true },
  { id: "kernel.bcd.clean_timer_defaults", title: "Restore invariant TSC timer defaults", tier: 1, area: "Kernel", col: 1 },
  { id: "network.nic.msi_mode", title: "MSI-X on the primary network adapter", tier: 1, area: "Network", col: 2, spec: true },
  { id: "network.nic.disable_eee_power_saving", title: "Energy-Efficient Ethernet off", tier: 1, area: "Network", col: 2 },
  { id: "debloat.telemetry.policies_and_tasks", title: "Telemetry policies and DiagTrack off", tier: 1, area: "Debloat", col: 3 },
];
const SCRIPT: [string, Col, "solver" | "ledger"][] = [
  ["network.nic.msi_mode", 3, "solver"],
  ["kernel.irq.isolate_gpu_nic_usb_affinity", 2, "ledger"],
  ["usb.xhci.msi_mode", 1, "solver"],
  ["kernel.irq.isolate_gpu_nic_usb_affinity", 3, "ledger"],
];

const STAGE_W = 1180;
const STAGE_H = 700;
const SIDE = 196;
const COL_W = 226;
const GAP = 12;
const CARD_H = 92;
const colX = (c: number) => SIDE + 24 + c * (COL_W + GAP);
const slotY = (i: number) => 118 + i * (CARD_H + 10);

let audio: AudioContext | null = null;
function pop(up: boolean) {
  try {
    const AC = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AC) return;
    audio = audio || new AC();
    const t = audio.currentTime;
    const o = audio.createOscillator();
    const g = audio.createGain();
    o.type = "sine";
    o.frequency.setValueAtTime(up ? 520 : 760, t);
    o.frequency.exponentialRampToValueAtTime(up ? 880 : 460, t + 0.05);
    g.gain.setValueAtTime(0.0001, t);
    g.gain.exponentialRampToValueAtTime(0.05, t + 0.006);
    g.gain.exponentialRampToValueAtTime(0.0001, t + 0.06);
    o.connect(g).connect(audio.destination);
    o.start(t);
    o.stop(t + 0.08);
  } catch {
    /* no audio */
  }
}

export function Hero() {
  const { direction } = useDirection();
  const root = useRef<HTMLDivElement>(null);
  const motes = useRef<HTMLCanvasElement>(null);
  const ptr = useRef({ x: 0, y: 0 });
  const [cards, setCards] = useState<Card[]>(START);
  const [lifted, setLifted] = useState<string | null>(null);
  const [cursor, setCursor] = useState<Record<"solver" | "ledger", { x: number; y: number; grab: boolean }>>({
    solver: { x: 980, y: 640, grab: false },
    ledger: { x: 300, y: 560, grab: false },
  });
  const [built, setBuilt] = useState(false);
  const [settled, setSettled] = useState(false);
  const [synced, setSynced] = useState<string | null>(null);
  const touched = useRef(0);
  const cardsRef = useRef(cards);
  cardsRef.current = cards;
  const lit = direction.tokens["hero-lit"];

  useEffect(() => {
    const t = window.setTimeout(() => setBuilt(true), 120);
    const u = window.setTimeout(() => setSettled(true), 2700);
    return () => {
      window.clearTimeout(t);
      window.clearTimeout(u);
    };
  }, []);

  useEffect(() => {
    const el = root.current;
    if (!el || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let tx = 0, ty = 0, tl = 0, x = 0, y = 0, l = 0, raf = 0;
    const step = () => {
      x += (tx - x) * 0.07;
      y += (ty - y) * 0.07;
      l += (tl - l) * 0.06;
      ptr.current.x = x;
      ptr.current.y = y;
      el.style.setProperty("--cn-px", x.toFixed(3));
      el.style.setProperty("--cn-py", y.toFixed(3));
      el.style.setProperty("--cn-lift", l.toFixed(3));
      raf = Math.abs(tx - x) + Math.abs(ty - y) + Math.abs(tl - l) > 0.002 ? requestAnimationFrame(step) : 0;
    };
    const move = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      tx = ((e.clientX - r.left) / r.width - 0.5) * 2;
      ty = ((e.clientY - r.top) / r.height - 0.5) * 2;
      tl = (e.clientY - r.top) / r.height > 0.42 ? 1 : 0.25;
      if (!raf) raf = requestAnimationFrame(step);
    };
    const leave = () => {
      tx = 0;
      ty = 0;
      tl = 0;
      if (!raf) raf = requestAnimationFrame(step);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerleave", leave);
    return () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerleave", leave);
      cancelAnimationFrame(raf);
    };
  }, []);

  // Dust in the light, as in Canopy: motes only shine while they cross a band of light.
  useEffect(() => {
    const el = root.current;
    const cv = motes.current;
    const ctx = cv?.getContext("2d");
    if (!el || !cv || !ctx) return;
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let seed = 11;
    const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const P = Array.from({ length: 84 }, () => ({ x: rnd(), y: rnd(), z: 0.2 + rnd() * 0.8, p: rnd() * 6.283, s: 0.35 + rnd() * 0.65 }));
    let w = 0, h = 0, raf = 0, visible = true;
    const size = () => {
      const d = Math.min(window.devicePixelRatio || 1, 2);
      w = el.clientWidth;
      h = el.clientHeight;
      cv.width = Math.round(w * d);
      cv.height = Math.round(h * d);
      ctx.setTransform(d, 0, 0, d, 0, 0);
    };
    const draw = (now: number) => {
      const t = now / 1000;
      ctx.clearRect(0, 0, w, h);
      ctx.fillStyle = lit;
      for (const m of P) {
        const x = ((((m.x + t * 0.006 * m.s + Math.sin(t * 0.21 * m.s + m.p) * 0.012) % 1) + 1) % 1) * (w + 80) - 40 + ptr.current.x * m.z * 26;
        const y = ((((m.y - t * 0.004 * m.s + Math.cos(t * 0.17 * m.s + m.p) * 0.015) % 1) + 1) % 1) * (h + 80) - 40 + ptr.current.y * m.z * 18;
        const band = 0.5 + 0.5 * Math.sin((x * 0.79 + y * 0.62) / (w * 0.085) + t * 0.05);
        const litv = band * band * band * (0.55 + 0.45 * Math.sin(t * 0.9 * m.s + m.p * 3));
        const fall = Math.min(1, Math.max(0, (x / w) * 0.7 + 0.45 - (y / h) * 0.25));
        const a = litv * fall * (0.2 + m.z * 0.5);
        if (a < 0.02) continue;
        const r = 0.6 + m.z * m.z * 3.4;
        ctx.globalAlpha = a * (m.z > 0.7 ? 0.32 : 0.9);
        ctx.beginPath();
        ctx.arc(x, y, r, 0, 6.283);
        ctx.fill();
        if (m.z > 0.7) {
          ctx.globalAlpha = a * 0.12;
          ctx.beginPath();
          ctx.arc(x, y, r * 2.1, 0, 6.283);
          ctx.fill();
        }
      }
      ctx.globalAlpha = 1;
      if (visible && !still) raf = requestAnimationFrame(draw);
    };
    size();
    raf = requestAnimationFrame(draw);
    const ro = new ResizeObserver(() => {
      size();
      if (still || !visible) draw(performance.now());
    });
    ro.observe(el);
    const io = new IntersectionObserver(([e]) => {
      const was = visible;
      visible = e.isIntersecting;
      if (visible && !was && !still) raf = requestAnimationFrame(draw);
    });
    io.observe(el);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      io.disconnect();
    };
  }, [lit]);

  const slotOf = (list: Card[], id: string) => {
    const c = list.find((k) => k.id === id);
    if (!c) return { x: 0, y: 0 };
    const i = list.filter((k) => k.col === c.col).findIndex((k) => k.id === id);
    return { x: colX(c.col), y: slotY(i) };
  };

  const moveCard = (id: string, to: Col) => {
    setCards((list) => {
      const c = list.find((k) => k.id === id);
      if (!c || c.col === to) return list;
      const rest = list.filter((k) => k.id !== id);
      const firstInCol = rest.findIndex((k) => k.col === to);
      const moved = { ...c, col: to };
      const at = firstInCol === -1 ? rest.length : firstInCol;
      return [...rest.slice(0, at), moved, ...rest.slice(at)];
    });
    if (cardsRef.current.find((k) => k.id === id)?.spec) {
      setSynced(id);
      window.setTimeout(() => setSynced((s) => (s === id ? null : s)), 1400);
    }
  };

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const el = root.current;
    let alive = true;
    let visible = true;
    const io = el ? new IntersectionObserver(([e]) => (visible = e.isIntersecting)) : null;
    if (el && io) io.observe(el);
    const timers: number[] = [];
    const later = (ms: number, f: () => void) => timers.push(window.setTimeout(() => alive && f(), ms));
    let k = 0;
    const run = () => {
      if (!alive) return;
      if (!visible || Date.now() - touched.current < 6000) {
        later(1500, run);
        return;
      }
      if (k >= SCRIPT.length) {
        k = 0;
        setCards(START);
        later(2600, run);
        return;
      }
      const [id, to, who] = SCRIPT[k++];
      const from = slotOf(cardsRef.current, id);
      setCursor((c) => ({ ...c, [who]: { x: from.x + COL_W * 0.62, y: from.y + CARD_H * 0.55, grab: false } }));
      later(950, () => {
        setCursor((c) => ({ ...c, [who]: { ...c[who], grab: true } }));
        setLifted(id);
      });
      later(1250, () => {
        moveCard(id, to);
        setCursor((c) => ({ ...c, [who]: { x: colX(to) + COL_W * 0.62, y: slotY(0) + CARD_H * 0.55, grab: true } }));
      });
      later(2250, () => {
        setLifted(null);
        setCursor((c) => ({ ...c, [who]: { ...c[who], grab: false } }));
      });
      later(2700, () => setCursor((c) => ({ ...c, [who]: { x: c[who].x + 40, y: c[who].y + 90, grab: false } })));
      later(3900, run);
    };
    later(2600, run);
    return () => {
      alive = false;
      timers.forEach((t) => window.clearTimeout(t));
      io?.disconnect();
    };
  }, []);

  const userMove = (id: string, to: Col) => {
    touched.current = Date.now();
    pop(to === 3);
    setLifted(id);
    moveCard(id, to);
    window.setTimeout(() => setLifted((l) => (l === id ? null : l)), 700);
  };

  const spec = cards.filter((c) => c.spec);

  return (
    <section ref={root} id="top" className={`cn-root ${built ? "is-built" : ""} ${settled ? "is-live" : ""}`} aria-labelledby="hero-title">
      <div className="cn-ground" aria-hidden>
        <div className="cn-far">
          <HazeShader className="cn-shader" />
        </div>
        <div className="cn-rays">
          <i />
          <i />
          <i />
          <i />
          <i />
        </div>
        <canvas ref={motes} className="cn-motes" />
      </div>

      <div className="cn-head">
        <h1 className="cn-title" id="hero-title">
          <span>Windows, compiled</span>
          <span>for the machine it runs on.</span>
        </h1>
        <div className="cn-aside">
          <p>
            Stratum traces what actually stalls your PC and applies only the rules that fix it. Every change is logged, and reverts itself if the next
            trace is worse.
          </p>
          <div className="cn-actions">
            <a className="cn-btn" href="#install">
              Install Stratum
            </a>
            <a className="cn-quiet" href="#docs">
              Read the docs
            </a>
          </div>
          <InstallLine compact />
        </div>
      </div>

      <div className="cn-scene">
        <div className="cn-stage" style={{ width: STAGE_W, height: STAGE_H }}>
          <div className="cn-layer cn-l0" aria-hidden>
            <div className="cn-cast" />
            <div className="cn-bounce" />
            <div className="cn-window">
              <div className="cn-side">
                <div className="cn-ws">
                  <span className="cn-ws-mark">S</span>
                  {MACHINE.name}
                </div>
                <p className="cn-side-h">Views</p>
                <span className="cn-page">Overview &amp; Probe</span>
                <span className="cn-page is-on">Rules &amp; Solver</span>
                <span className="cn-page">Custom ISO &amp; VHDX</span>
                <span className="cn-page">GPU &amp; Display</span>
                <span className="cn-page">Session Isolation</span>
                <span className="cn-page">Debunked Myths</span>
                <p className="cn-side-h">Hardware</p>
                <span className="cn-page">i9-13900K</span>
                <span className="cn-page">RTX 4060 Ti</span>
                <span className="cn-page">Z790 Dark Hero</span>
                <span className="cn-page">DDR5-6400 64 GiB</span>
              </div>
              <div className="cn-top">
                <strong>Rules &amp; Solver</strong>
                <span className="cn-top-meta">
                  <span>New (PGOS)</span>
                  <span>max tier 2</span>
                  <span>93 rules</span>
                  <span>3 linked to {DIAGNOSIS.code}</span>
                </span>
              </div>
              {COLS.map((c, i) => (
                <div key={c} className="cn-col" style={{ left: colX(i) - 8, width: COL_W + 16 }}>
                  <span className="cn-col-h">
                    <i className={`cn-dot cn-dot-${i}`} />
                    {c}
                    <b>{cards.filter((k) => k.col === i).length}</b>
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="cn-layer cn-l1">
            {cards.map((c) => {
              const i = cards.filter((k) => k.col === c.col).findIndex((k) => k.id === c.id);
              const startIdx = START.findIndex((k) => k.id === c.id);
              const rule = ruleById(c.id);
              const next = c.col === 3 ? 1 : ((c.col + 1) as Col);
              return (
                <button
                  key={c.id}
                  type="button"
                  className={`cn-card ${lifted === c.id ? "is-lifted" : ""} ${c.col === 3 ? "is-done" : ""}`}
                  style={{ "--x": `${colX(c.col)}px`, "--y": `${slotY(i)}px`, "--d": `${0.55 + startIdx * 0.06}s`, width: COL_W, height: CARD_H, zIndex: lifted === c.id ? 5 : 1 } as CSSProperties}
                  onClick={() => userMove(c.id, next)}
                  aria-label={`${c.title}, ${COLS[c.col]}. Move to ${COLS[next]}`}
                >
                  <span className="cn-card-title">{c.title}</span>
                  <span className="cn-card-meta">
                    <span className={`tier-chip tier-${c.tier}`}>Tier {c.tier}</span>
                    <span className="cn-who">{c.area}</span>
                    <span className="cn-due">{c.col === 3 ? "Verified" : rule?.requires_reboot ? "Reboot" : "Live"}</span>
                  </span>
                  {c.spec ? (
                    <svg className="cn-link-ico" viewBox="0 0 16 16" aria-hidden>
                      <path d="M6.5 9.5l3-3M7 4.8l1-1a2.6 2.6 0 0 1 3.7 3.7l-1 1M9 11.2l-1 1A2.6 2.6 0 0 1 4.3 8.5l1-1" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
                    </svg>
                  ) : null}
                </button>
              );
            })}
          </div>

          <div className="cn-layer cn-l2">
            <div className="cn-doc">
              <p className="cn-doc-crumb">
                <span>Live ETW capture</span>
                <span>{DIAGNOSIS.seconds} s</span>
                <span>exit 0</span>
              </p>
              <h2 className="cn-doc-h">{DIAGNOSIS.code}</h2>
              <div className="cn-doc-read telemetry">
                <DotReadout value={DIAGNOSIS.perSecond} size={5} />
                <span className="cn-doc-label">
                  <b>DPC/s in {DIAGNOSIS.module}</b>
                  {DIAGNOSIS.burn}% of a core at idle
                </span>
              </div>
              <p className="cn-doc-sub">Interventions on the board</p>
              <ul className="cn-check">
                {spec.map((c) => (
                  <li key={c.id}>
                    <button
                      type="button"
                      className={`cn-row ${c.col === 3 ? "is-done" : ""} ${synced === c.id ? "is-synced" : ""}`}
                      aria-pressed={c.col === 3}
                      onClick={() => userMove(c.id, c.col === 3 ? 1 : 3)}
                    >
                      <span className="cn-box" aria-hidden>
                        <svg viewBox="0 0 16 16">
                          <path d="M3.5 8.5l3 3 6-7" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                        </svg>
                      </span>
                      <span className="cn-row-t">{c.title}</span>
                      <span className={`cn-state cn-state-${c.col}`}>{COLS[c.col]}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          </div>

          <div className="cn-layer cn-l3" aria-hidden>
            {(["solver", "ledger"] as const).map((who) => (
              <span key={who} className={`cn-cursor cn-cursor-${who} ${cursor[who].grab ? "is-grab" : ""}`} style={{ "--x": `${cursor[who].x}px`, "--y": `${cursor[who].y}px` } as CSSProperties}>
                <svg viewBox="0 0 20 20">
                  <path d="M3 2.5l13 6.2-5.6 1.6L8 16z" fill="currentColor" stroke="var(--cursor-edge)" strokeWidth="1.4" strokeLinejoin="round" />
                </svg>
                <span>{who}</span>
              </span>
            ))}
          </div>
        </div>
      </div>

      <div className="cn-near" aria-hidden>
        <div className="cn-veil" />
      </div>
    </section>
  );
}
