import { Check } from "@phosphor-icons/react";
import { useEffect, useRef, useState } from "react";
import { copyText } from "../lib/copy";

/**
 * Construct `hold-to-confirm`, used for the only commands that cannot be undone by the ledger.
 * Hold to fill from the left; let go early and it drains twice as fast; when full it becomes a tick.
 * Keyboard: hold Space or Enter.
 */
export function HoldToCopy({ text, label, ms = 1400 }: { text: string; label: string; ms?: number }) {
  const [p, setP] = useState(0);
  const [done, setDone] = useState(false);
  const raf = useRef(0);
  const holding = useRef(false);
  const last = useRef(0);
  const pRef = useRef(0);

  const tick = (now: number) => {
    const dt = now - last.current;
    last.current = now;
    const next = Math.min(1, Math.max(0, pRef.current + (holding.current ? dt / ms : (-dt * 2) / ms)));
    pRef.current = next;
    setP(next);
    if (next >= 1 && holding.current) {
      holding.current = false;
      setDone(true);
      copyText(text, "Tier 4 command");
      window.setTimeout(() => {
        setDone(false);
        pRef.current = 0;
        setP(0);
      }, 2200);
      return;
    }
    if (next > 0 || holding.current) raf.current = requestAnimationFrame(tick);
  };
  const start = () => {
    if (done) return;
    holding.current = true;
    last.current = performance.now();
    cancelAnimationFrame(raf.current);
    raf.current = requestAnimationFrame(tick);
  };
  const stop = () => {
    if (!holding.current) return;
    holding.current = false;
    last.current = performance.now();
    cancelAnimationFrame(raf.current);
    raf.current = requestAnimationFrame(tick);
  };
  useEffect(() => () => cancelAnimationFrame(raf.current), []);

  return (
    <button
      type="button"
      className={`hold ${done ? "is-done" : ""}`}
      style={{ ["--p" as string]: p }}
      onPointerDown={start}
      onPointerUp={stop}
      onPointerLeave={stop}
      onPointerCancel={stop}
      onKeyDown={(e) => {
        if ((e.key === " " || e.key === "Enter") && !e.repeat) {
          e.preventDefault();
          start();
        }
      }}
      onKeyUp={(e) => {
        if (e.key === " " || e.key === "Enter") stop();
      }}
      onContextMenu={(e) => e.preventDefault()}
      aria-label={`${label}. Hold to copy.`}
    >
      <span className="hold-fill" aria-hidden />
      <span className="hold-label">{done ? <Check size={18} weight="bold" aria-hidden /> : label}</span>
    </button>
  );
}
