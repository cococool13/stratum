import { RadioGroup } from "@base-ui/react/radio-group";
import { Radio } from "@base-ui/react/radio";
import { MagnifyingGlass } from "@phosphor-icons/react";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { DIRECTIONS, DIRECTION_IDS, useDirection, type DirectionId } from "../lib/direction";

export const SECTIONS = [
  { id: "paths", label: "Paths" },
  { id: "benchmarks", label: "Benchmarks" },
  { id: "preview", label: "Preview" },
  { id: "rules", label: "Rules" },
  { id: "myths", label: "Myths" },
  { id: "docs", label: "Docs" },
];

export function Mark() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className="mark">
      <path d="M12 3.2 21 7.6 12 12 3 7.6Z" fill="currentColor" />
      <path d="M4.6 11.6 12 15.2l7.4-3.6" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" opacity=".62" />
      <path d="M4.6 15.8 12 19.4l7.4-3.6" fill="none" stroke="var(--signal-text-deep)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

export function DirectionSwitcher() {
  const { id, set } = useDirection();
  return (
    <RadioGroup className="dir" value={id} onValueChange={(v) => set(v as DirectionId)} aria-label="Visual direction">
      {DIRECTION_IDS.map((d) => (
        <Radio.Root key={d} value={d} className="dir-opt">
          {id === d && <motion.span layoutId="dir-pill" className="dir-pill" transition={{ type: "spring", stiffness: 520, damping: 38 }} />}
          <span className="dir-label">
            <span className="dir-long">{DIRECTIONS[d].label}</span>
            <span className="dir-short">{DIRECTIONS[d].short}</span>
          </span>
        </Radio.Root>
      ))}
    </RadioGroup>
  );
}

export function Nav({ onSearch }: { onSearch: () => void }) {
  const [scrolled, setScrolled] = useState(false);
  useEffect(() => {
    const on = () => setScrolled(window.scrollY > window.innerHeight * 0.82);
    on();
    window.addEventListener("scroll", on, { passive: true });
    return () => window.removeEventListener("scroll", on);
  }, []);
  return (
    <header className={`nav ${scrolled ? "is-scrolled" : ""}`}>
      <a className="nav-brand" href="#top" aria-label="Stratum, back to top">
        <Mark />
        Stratum
      </a>
      <nav className="nav-links" aria-label="Sections">
        {SECTIONS.map((s) => (
          <a key={s.id} href={`#${s.id}`}>
            {s.label}
          </a>
        ))}
      </nav>
      <div className="nav-end">
        <DirectionSwitcher />
        <button type="button" className="nav-search" onClick={onSearch} aria-label="Search rules, myths and docs">
          <MagnifyingGlass size={16} />
          <kbd>⌘K</kbd>
        </button>
      </div>
    </header>
  );
}
