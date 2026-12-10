import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import directions from "../data/directions.json";

export type DirectionId = keyof typeof directions;
export type Direction = (typeof directions)[DirectionId];
export const DIRECTION_IDS = Object.keys(directions) as DirectionId[];
export const DIRECTIONS = directions;

const KEY = "stratum.direction";

export function readStoredDirection(): DirectionId {
  try {
    const v = localStorage.getItem(KEY);
    if (v && v in directions) return v as DirectionId;
  } catch {
    /* storage blocked */
  }
  return "oxide";
}

/** Writes a direction's tokens onto :root as --{token} custom properties. */
export function applyDirection(id: DirectionId) {
  const d = directions[id];
  const root = document.documentElement;
  for (const [k, v] of Object.entries(d.tokens)) root.style.setProperty(`--${k}`, v);
  root.dataset.direction = id;
  root.style.colorScheme = d.scheme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", d.tokens["hero-deep"]);
}

type Ctx = { id: DirectionId; direction: Direction; set: (id: DirectionId) => void };
const DirectionContext = createContext<Ctx | null>(null);

export function DirectionProvider({ children }: { children: ReactNode }) {
  const [id, setId] = useState<DirectionId>(() => readStoredDirection());
  useEffect(() => {
    applyDirection(id);
    try {
      localStorage.setItem(KEY, id);
    } catch {
      /* storage blocked */
    }
  }, [id]);
  const set = useCallback((next: DirectionId) => setId(next), []);
  const value = useMemo(() => ({ id, direction: directions[id], set }), [id, set]);
  return <DirectionContext.Provider value={value}>{children}</DirectionContext.Provider>;
}

export function useDirection() {
  const v = useContext(DirectionContext);
  if (!v) throw new Error("useDirection outside DirectionProvider");
  return v;
}

export const hexToVec3 = (h: string): [number, number, number] => {
  const s = h.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(s.slice(i, i + 2), 16) / 255) as [number, number, number];
};
