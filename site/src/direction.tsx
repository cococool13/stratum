import { useLayoutEffect, useRef, useState } from "preact/hooks";
import directions from "./directions.json";

export type DirectionId = keyof typeof directions;
export const DIRECTIONS = directions;
const IDS = Object.keys(directions) as DirectionId[];
const KEY = "stratum.direction";

/** Tear-free synchronous store subscription (uses useLayoutEffect + live read so Preact's deferred useEffect never stalls startup). */
export function useStore<T>(subscribe: (f: () => void) => () => void, getSnapshot: () => T): T {
  const [, bump] = useState(0);
  const current = getSnapshot();
  const snapRef = useRef(current);
  snapRef.current = current;

  useLayoutEffect(() => {
    const sync = () => {
      const next = getSnapshot();
      if (!Object.is(snapRef.current, next)) {
        snapRef.current = next;
        bump((n) => n + 1);
      }
    };
    sync();
    return subscribe(sync);
  }, [subscribe, getSnapshot]);

  return current;
}

/** Selector-based store subscription: re-renders only when `select(getSnapshot())` changes by `Object.is`. */
export function useStoreSelected<T, S>(
  subscribe: (f: () => void) => () => void,
  getSnapshot: () => T,
  select: (state: T) => S,
): S {
  const [, bump] = useState(0);
  const selectRef = useRef(select);
  selectRef.current = select;
  const current = select(getSnapshot());
  const snapRef = useRef(current);
  snapRef.current = current;

  useLayoutEffect(() => {
    const sync = () => {
      const next = selectRef.current(getSnapshot());
      if (!Object.is(snapRef.current, next)) {
        snapRef.current = next;
        bump((n) => n + 1);
      }
    };
    sync();
    return subscribe(sync);
  }, [subscribe, getSnapshot]);

  return current;
}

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
  return () => {
    heard.delete(f);
  };
};
export const direction = () => directions[now];
export const useDirection = () => useStore(watchDirection, direction);
