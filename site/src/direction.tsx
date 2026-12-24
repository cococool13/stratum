import { useSyncExternalStore } from "react";
import directions from "./directions.json";

export type DirectionId = keyof typeof directions;
export const DIRECTIONS = directions;
const IDS = Object.keys(directions) as DirectionId[];
const KEY = "stratum.direction";

function stored(): DirectionId {
  try {
    const v = localStorage.getItem(KEY);
    if (v && Object.hasOwn(directions, v)) return v as DirectionId;
  } catch {
    /* storage blocked */
  }
  return matchMedia("(prefers-color-scheme: light)").matches ? "moon" : "oxide";
}

const heard = new Set<() => void>();
let now = stored();

function paint() {
  const d = directions[now];
  const root = document.documentElement;
  for (const [k, v] of Object.entries(d.tokens)) root.style.setProperty(`--${k}`, v);
  root.style.colorScheme = d.scheme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", d.tokens.bg);
  heard.forEach((f) => f());
}

// Runs on import, so the first frame already has its colors.
paint();

export function nextDirection() {
  now = IDS[(IDS.indexOf(now) + 1) % IDS.length];
  try {
    localStorage.setItem(KEY, now);
  } catch {
    /* storage blocked */
  }
  paint();
}

export const watchDirection = (f: () => void) => {
  heard.add(f);
  return () => heard.delete(f);
};
export const direction = () => directions[now];
export const useDirection = () => useSyncExternalStore(watchDirection, direction);
