// WCAG contrast gate for every direction's token pairs. Exit 1 on any failure.
// Run: npm run contrast
import { readFileSync } from "node:fs";

const dirs = JSON.parse(readFileSync(new URL("../src/directions.json", import.meta.url), "utf8"));

const hex = (h) => {
  const s = h.replace("#", "").slice(0, 6);
  return [0, 2, 4].map((i) => parseInt(s.slice(i, i + 2), 16) / 255);
};
const lum = (h) => {
  const [r, g, b] = hex(h).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
};

// [foreground, background, minimum, what]
const PAIRS = [
  ["fg", "bg", 4.5, "text"],
  ["fg", "alt", 4.5, "text on the second ground"],
  ["fg-2", "bg", 4.5, "secondary text"],
  ["fg-2", "alt", 4.5, "secondary text on the second ground"],
  ["accent", "bg", 4.5, "accent text and focus ring"],
  ["accent", "alt", 4.5, "accent text on the second ground"],
  ["cta-fg", "cta-bg", 4.5, "main button"],
  ["cta-bg", "bg", 3, "main button against the page"],
  ["selection-fg", "selection-bg", 4.5, "::selection"],
];

let fail = 0;
for (const d of Object.values(dirs)) {
  const t = d.tokens;
  console.log(`\n${d.label}`);
  for (const [fg, bg, min, what] of PAIRS) {
    const r = ratio(t[fg], t[bg]);
    const ok = r >= min;
    if (!ok) fail++;
    console.log(`  ${ok ? "pass" : "FAIL"}  ${r.toFixed(2).padStart(5)}:1  >= ${min}  ${what} (${fg} ${t[fg]} on ${bg} ${t[bg]})`);
  }
}
console.log(fail ? `\n${fail} pair(s) below WCAG AA` : "\nall pairs pass WCAG AA");
process.exit(fail ? 1 : 0);
