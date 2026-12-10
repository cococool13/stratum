import { useEffect, useRef, useState, type CSSProperties } from "react";

// 5x7 dot-matrix glyphs, one string of 7 rows of 5 bits per character.
const GLYPHS: Record<string, string[]> = {
  "0": ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
  "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
  "2": ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
  "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
  "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
  "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
  "6": ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
  "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
  "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
  "9": ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
  ".": ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
  " ": ["00000", "00000", "00000", "00000", "00000", "00000", "00000"],
};

const noise = (i: number) => ((Math.sin(i * 12.9898) * 43758.5453) % 1 + 1) % 1;

/**
 * A reading set in dots (Construct `dot-readout`): fixed right-aligned slots, so the same dots
 * flip instead of new ones appearing. A change counts through the values in between.
 */
export function DotReadout({ value, decimals = 0, size = 4, slots, label }: { value: number; decimals?: number; size?: number; slots?: number; label?: string }) {
  const [shown, setShown] = useState(value);
  const from = useRef(value);
  useEffect(() => {
    const start = from.current;
    if (start === value || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setShown(value);
      from.current = value;
      return;
    }
    const steps = 7;
    let k = 0;
    const id = window.setInterval(() => {
      k++;
      const e = 1 - Math.pow(1 - k / steps, 3);
      setShown(k >= steps ? value : start + (value - start) * e);
      if (k >= steps) {
        window.clearInterval(id);
        from.current = value;
      }
    }, 150);
    return () => window.clearInterval(id);
  }, [value]);

  const text = shown.toFixed(decimals);
  const width = slots ?? Math.max(text.length, value.toFixed(decimals).length);
  const padded = text.padStart(width, " ");
  return (
    <span className="dots" style={{ "--dot": `${size}px` } as CSSProperties} role="img" aria-label={label ?? value.toFixed(decimals)}>
      {padded.split("").map((ch, s) => (
        <span className="dots-glyph" key={s}>
          {(GLYPHS[ch] ?? GLYPHS[" "]).flatMap((row, y) =>
            row.split("").map((b, x) => (
              <i key={`${y}-${x}`} className={b === "1" ? "on" : undefined} style={{ transitionDelay: `${(x * 14 + y * 9 + noise(s * 35 + y * 5 + x) * 40) | 0}ms` }} />
            )),
          )}
        </span>
      ))}
    </span>
  );
}
