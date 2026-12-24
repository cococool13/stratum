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
  ["hero-fg", "hero-deep", 4.5, "hero headline"],
  ["hero-fg-2", "hero-deep", 4.5, "hero body"],
  ["paper-fg", "paper-bg", 4.5, "paper body"],
  ["paper-fg-2", "paper-bg", 4.5, "paper secondary"],
  ["paper-fg-3", "paper-bg", 4.5, "search placeholder"],
  ["paper-line", "paper-bg", 1.6, "paper hairline (decorative)"],
  ["paper-accent", "paper-bg", 4.5, "paper accent text"],
  ["deep-fg", "deep-bg", 4.5, "deep body"],
  ["deep-fg-2", "deep-bg", 4.5, "deep secondary"],
  ["deep-accent", "deep-bg", 4.5, "deep accent text"],
  ["screen-fg", "screen-bg", 4.5, "command text"],
  ["deep-fg", "screen-bg", 4.5, "copy button on the command bar"],
  ["cta-fg", "cta-bg", 4.5, "skip link"],
  ["selection-fg", "selection-bg", 4.5, "::selection"],
  ["focus-deep", "deep-bg", 3, "focus ring on deep"],
  ["focus-hero", "hero-deep", 3, "focus ring on hero"],
  ["focus-paper", "paper-bg", 3, "focus ring on paper"],
];

let fail = 0;
for (const [key, d] of Object.entries(dirs)) {
  const t = d.tokens;
  console.log(`\n${d.label}`);
  for (const [fg, bg, min, what] of PAIRS) {
    const r = ratio(t[fg], t[bg]);
    const ok = r >= min;
    if (!ok) fail++;
    console.log(`  ${ok ? "pass" : "FAIL"}  ${r.toFixed(2).padStart(5)}:1  >= ${min}  ${what} (${fg} ${t[fg]} on ${bg} ${t[bg]})`);
  }
  void key;
}
console.log(fail ? `\n${fail} pair(s) below WCAG AA` : "\nall pairs pass WCAG AA");
process.exit(fail ? 1 : 0);
