/** The line between this page and the program behind it. The website puts an example there instead. */
import { direction, useStore, useStoreSelected, watchDirection } from "../direction";

export type Line = [setting: string, from: string, to: string];
export type Row = {
  id: string;
  goal: string;
  title: string;
  why: string;
  cost?: string;
  recommended: boolean;
  risk: "safe" | "trade_off" | "security";
  takes: "now" | "relaunch" | "sign_in" | "restart";
  notes: [string, string];
  source?: string;
  state: "on" | "off" | "already" | "no";
  blocked?: string;
  lines: Line[];
  at?: string;
  back: boolean;
};
export type Edit = { key: string; code: string };
export type BiosChanged = { at: string; name: string; before: string; after: string; back: Edit };
export type Question = { key: string; name: string; help: string; now: string; options: { code: string; label: string }[] };
export type Advice = { id: string; title: string; why: string; cost?: string; recommended: boolean; edits: Edit[] };
export type Look = {
  real: boolean;
  admin: boolean;
  pc: {
    windows: string;
    build: number;
    cpu: string;
    gpus: { name: string; driver?: string }[];
    memory: { gb: number };
    board: { maker: string; model: string; bios: string };
  };
  groups: { id: string; title: string; about: string }[];
  rows: Row[];
  checks: { title: string; fix: string; bios?: "memory_profile" | "rebar" | "secure_boot" }[];
  myths: { claim: string; verdict: string; truth: string; source?: string }[];
  bios_blocked?: string;
  bios_changed: BiosChanged[];
  focus_blocked?: string;
  gpu_page?: string;
  iso_page: string;
  iso?: string;
  second?: { folder: string; gb: number };
};
type Image = { iso: string; out: string | null; edition: string; account: string; drivers: boolean; lean: boolean; old_pc: boolean; rules: string[] };
type Tool = { tool: string | null };
export type Job =
  | { do: "hello" | "stop" | "gpu_find" | "gpu_undo" | "second_start" | "second_reset" | "second_remove" }
  | { do: "change"; on: string[]; off: string[] }
  | { do: "test"; rule: string }
  | { do: "listen"; seconds: number }
  | { do: "gpu_install"; package: string; extras: boolean }
  | ({ do: "bios_read" | "bios_undo" } & Tool)
  | ({ do: "bios_change"; edits: Edit[] } & Tool)
  | { do: "pick"; what: string; kind: "iso" | "exe" }
  | { do: "image"; image: Image }
  | { do: "focus"; on: boolean }
  | { do: "restart"; bios: boolean }
  | { do: "open"; url: string }
  | { do: "colors"; back: number; text: number };

export type Heard = { name: string; about: string; worst: number; slow: boolean };
export type Answers = {
  change: { failed: number };
  test: { rule: string; says: string; off: number; on: number; unit: string; luck: number; game?: string };
  listen: { drivers: Heard[]; left: number };
  gpu_find: { package: string; extras: string[]; undo: boolean };
  gpu: { old: string; new: string; restart: boolean; removed: string[] };
  bios: { advice: Advice[]; questions: Question[]; changed: BiosChanged[] };
  pick: { kind: string; path: string | null };
  image: { out?: string | null } | null;
  focus: { on: boolean; moved: string[] };
  restart: null;
};
type Name = keyof Answers;
export type News =
  | { news: "look"; look: Look }
  | { news: "step"; job: Name; text: string; at: number | null }
  | { news: "switched"; rule: string; on: boolean; why: string | null }
  | { [K in Name]: { news: "done"; job: K; answer: Answers[K] } }[Name]
  | { news: "failed"; job: Name | "look"; why: string }
  | { news: "closing" };

/** A run through several changes, for showing each one as it lands. */
export type Run = { on: boolean; rules: Row[]; done: Record<string, string | null> };
export type State = {
  look?: Look;
  busy: Partial<Record<Name, { text: string; at: number | null }>>;
  got: Partial<Answers>;
  wrong: Partial<Record<Name | "look", string>>;
  run?: Run;
  /** What went wrong with a change, by rule. */
  failed: Record<string, string>;
  /** The rule being tested. */
  testing?: string;
  /** Changes made since this window opened that are waiting for a restart or a new sign-in. */
  waiting: Record<string, Row["takes"]>;
  closing: boolean;
};

let state: State = { busy: {}, got: {}, wrong: {}, failed: {}, waiting: {}, closing: false };
let rowById = new Map<string, Row>();
const heard = new Set<() => void>();
let post: (job: Job) => void = () => {};

function set(next: Partial<State>) {
  state = { ...state, ...next };
  heard.forEach((f) => f());
}
const subscribe = (f: () => void) => {
  heard.add(f);
  return () => {
    heard.delete(f);
  };
};
const snapshot = () => state;
export function useStratum(): State;
export function useStratum<S>(select: (s: State) => S): S;
export function useStratum<S>(select?: (s: State) => S) {
  return select ? useStoreSelected(subscribe, snapshot, select) : useStore(subscribe, snapshot);
}

const NAMES: Partial<Record<Job["do"], Name>> = {
  change: "change", test: "test", listen: "listen", gpu_find: "gpu_find", gpu_install: "gpu", gpu_undo: "gpu",
  bios_read: "bios", bios_change: "bios", bios_undo: "bios", pick: "pick", image: "image", second_reset: "image",
  second_remove: "image", second_start: "restart", restart: "restart", focus: "focus",
};

const without = <T extends object>(from: T, key: PropertyKey) => {
  if (!(key in from)) return from;
  const { [key as keyof T]: _, ...rest } = from;
  return rest as T;
};

export function ask(job: Job) {
  const name = NAMES[job.do];
  if (name) set({ busy: { ...state.busy, [name]: { text: "", at: null } }, wrong: without(state.wrong, name) });
  if (job.do === "test") set({ testing: job.rule });
  post(job);
}

/** Makes several changes and keeps score. */
export function make(rows: Row[], on: boolean) {
  const ids = rows.map((r) => r.id);
  set({ run: rows.length > 1 ? { on, rules: rows, done: {} } : undefined });
  ask({ do: "change", on: on ? ids : [], off: on ? [] : ids });
}

function take(n: News) {
  switch (n.news) {
    case "look":
      rowById = new Map(n.look.rows.map((r) => [r.id, r]));
      return set({ look: n.look, wrong: without(state.wrong, "look") });
    case "step":
      return set({ busy: { ...state.busy, [n.job]: { text: n.text, at: n.at } } });
    case "switched": {
      const row = rowById.get(n.rule);
      const waiting = { ...state.waiting };
      // Switching the same thing twice before a restart leaves nothing to restart for.
      if (row && !n.why && (row.takes === "restart" || row.takes === "sign_in")) {
        if (waiting[n.rule]) delete waiting[n.rule];
        else waiting[n.rule] = row.takes;
      }
      const run = state.run && { ...state.run, done: { ...state.run.done, [n.rule]: n.why } };
      const failed = n.why ? { ...state.failed, [n.rule]: n.why } : without(state.failed, n.rule);
      return set({ run, waiting, failed });
    }
    case "done": {
      const more = n.job === "listen" && n.answer.left > 0;
      return set({ got: { ...state.got, [n.job]: n.answer }, busy: more ? state.busy : without(state.busy, n.job) });
    }
    case "failed":
      return set({ wrong: { ...state.wrong, [n.job]: n.why }, busy: without(state.busy, n.job) });
    case "closing":
      return set({ closing: true });
  }
}

// Changes can land faster than anyone can read, so each one gets a moment on screen.
const queue: News[] = [];
let qHead = 0;
let ticking = false;
function tick() {
  if (qHead >= queue.length) {
    queue.length = 0;
    qHead = 0;
    ticking = false;
    return;
  }
  const next = queue[qHead++];
  take(next);
  if (next.news === "switched" && state.run) setTimeout(tick, 120);
  else tick();
}
export function hear(news: News) {
  queue.push(news);
  if (!ticking) {
    ticking = true;
    tick();
  }
}

let unwatchColors: (() => void) | undefined;

/** Connects the page. `send` gets every job from here on. */
export function connect(send: (job: Job) => void) {
  unwatchColors?.();
  post = send;
  const colors = () => {
    const [back, text] = [direction().tokens.bg, direction().tokens.fg].map((c) => parseInt(c.slice(1), 16));
    post({ do: "colors", back, text });
  };
  colors();
  unwatchColors = watchDirection(colors);
  post({ do: "hello" });
}
