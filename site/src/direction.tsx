import { useEffect, useState } from "react";
import directions from "./directions.json";

export type DirectionId = keyof typeof directions;
export type Direction = (typeof directions)[DirectionId];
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
  return "oxide";
}

function paint(id: DirectionId) {
  const d = directions[id];
  const root = document.documentElement;
  for (const [k, v] of Object.entries(d.tokens)) root.style.setProperty(`--${k}`, v);
  root.dataset.direction = id;
  root.style.colorScheme = d.scheme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", d.tokens["hero-deep"]);
}

// Runs on import, so the first frame already has its colors.
paint(stored());

export function useDirection() {
  const [id, set] = useState(stored);
  useEffect(() => {
    paint(id);
    try {
      localStorage.setItem(KEY, id);
    } catch {
      /* storage blocked */
    }
  }, [id]);
  return { id, next: () => set(IDS[(IDS.indexOf(id) + 1) % IDS.length]) };
}
