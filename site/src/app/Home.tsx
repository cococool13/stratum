import type { ComponentChildren } from "preact";
import { useRef, useState } from "preact/hooks";
import { useStore } from "../direction";
import { Strata } from "../Strata";
import { ask, make, useStratum, type Look, type Row, type State } from "./link";
import type { Tool } from "./Tools";
import { Button, count, Explain, Fold, Lines, short, Tick, Wrong } from "./ui";

/** Uneven on purpose, but the same every time. */
const roughness = (i: number) => 0.55 + 0.45 * Math.abs(Math.sin(i * 12.9));

type Go = { changes: (group: string) => void; tool: (tool: Tool) => void };

function HomeStrata({
  rough,
  subscribe,
  getPick,
}: {
  rough: number[];
  subscribe: (f: () => void) => () => void;
  getPick: () => number;
}) {
  const pick = useStore(subscribe, getPick);
  return <Strata className="strata" rough={rough} pick={pick} />;
}

export function Home({ go }: { go: Go }) {
  const s = useStratum();
  const [skip, setSkip] = useState<ReadonlySet<string>>(new Set());
  // Isolate hover highlight outside Home's React/Preact state so hovering rules never re-renders Found.
  const pickStore = useRef<{
    val: number;
    subs: Set<() => void>;
    subscribe: (f: () => void) => () => void;
    get: () => number;
    set: (v: number) => void;
  } | null>(null);
  if (!pickStore.current) {
    const subs = new Set<() => void>();
    const store = {
      val: -1,
      subs,
      subscribe: (f: () => void) => {
        subs.add(f);
        return () => {
          subs.delete(f);
        };
      },
      get: () => store.val,
      set: (v: number) => {
        if (store.val === v) return;
        store.val = v;
        subs.forEach((f) => f());
      },
    };
    pickStore.current = store;
  }
  const rows = s.look?.rows ?? [];
  const layers = rows.filter((r) => r.recommended && r.state !== "no");
  const right = (r: Row) => {
    const done = s.run?.done[r.id];
    if (done !== undefined) return done === null ? s.run!.on : !s.run!.on;
    return r.state !== "off" && !r.back;
  };
  const rough = s.look ? layers.map((r, i) => (right(r) ? 0 : roughness(i))) : Array.from({ length: 24 }, (_, i) => roughness(i));
  return (
    <div className="home">
      <div className="words">
        <section key={s.look ? (s.busy.change && s.run ? "run" : "idle") : "wait"}>
            {!s.look ? <Reading why={s.wrong.look} /> : s.busy.change && s.run ? <Running s={s} /> : <Found s={s} look={s.look} skip={skip} setSkip={setSkip} setPick={(id) => pickStore.current!.set(layers.findIndex((r) => r.id === id))} go={go} />}
        </section>
      </div>
      <HomeStrata rough={rough} subscribe={pickStore.current.subscribe} getPick={pickStore.current.get} />
    </div>
  );
}

function Reading({ why }: { why?: string }) {
  return why ? (
    <>
      <h1>Stratum can't read this PC</h1>
      <Wrong>{why}</Wrong>
    </>
  ) : (
    <>
      <h1>Looking at your PC</h1>
      <p className="lede" role="status">Reading the hardware and every setting Stratum knows. Nothing changes yet.</p>
    </>
  );
}

function Running({ s }: { s: State }) {
  const run = s.run!;
  const done = Object.keys(run.done).length;
  const row = run.rules[Math.min(done, run.rules.length - 1)];
  const past = run.rules.slice(Math.max(0, done - 5), done).reverse();
  return (
    <>
      <h1>
        {run.on ? "Making change" : "Putting back"} {Math.min(done + 1, run.rules.length)} of {run.rules.length}
      </h1>
      <div className="now">
        <p className="lede">{row.title}</p>
        <Lines lines={row.lines.slice(0, 3).map(([a, b, c]) => (run.on ? [a, b, c] : [a, c, b]))} />
      </div>
      <ol className="past">
        {past.map((r) => (
          <li key={r.id}>
            {run.done[r.id] === null ? <Tick /> : <span className="cross">×</span>}
            {r.title}
          </li>
        ))}
      </ol>
    </>
  );
}

type FoundProps = { s: State; look: Look; skip: ReadonlySet<string>; setSkip: (s: ReadonlySet<string>) => void; setPick: (id: string) => void; go: Go };

function Found({ s, look, skip, setSkip, setPick, go }: FoundProps) {
  const back = look.rows.filter((r) => r.back);
  const fresh = look.rows.filter((r) => r.recommended && r.state === "off");
  const todo = [...fresh, ...back];
  const chosen = todo.filter((r) => !skip.has(r.id));
  const mine = look.rows.filter((r) => r.state === "on");
  const failed = look.rows.filter((r) => s.failed[r.id]);
  const waiting = Object.values(s.waiting);
  const restart = waiting.includes("restart");
  const { cpu, gpus } = look.pc;
  const parts = [cpu, gpus[0]?.name].filter(Boolean).map(short).join(" and ");
  const groups = look.groups.map((g) => ({ ...g, rows: todo.filter((r) => r.goal === g.id) })).filter((g) => g.rows.length);
  return (
    <>
      {todo.length > 0 ? (
        <>
          <h1>
            {fresh.length === 0 ? (
              <>Windows changed {count(back.length, "setting")} back</>
            ) : (
              <>{count(todo.length, "change")} will help this PC</>
            )}
          </h1>
          <p className="lede">Stratum picked them for your {parts}. You can undo any of them, exactly.</p>
          <div className="actions">
            <Button disabled={!chosen.length || !look.admin} onClick={() => make(chosen, true)}>
              {chosen.length === todo.length ? "Make " : "Make these "}
              {count(chosen.length, "change")}
            </Button>
            {mine.length > 0 && <UndoAll mine={mine} />}
          </div>
          <Fold head="See what changes">
            {groups.map((g) => (
              <div key={g.id} className="group">
                <h3>{g.title}</h3>
                {g.rows.map((r) => (
                  <div key={r.id} onPointerEnter={() => setPick(r.id)} onPointerLeave={() => setPick("")}>
                    <Fold head={<span className={skip.has(r.id) ? "out" : ""}>{r.title}</span>}>
                      <Explain row={r} />
                      <Button
                        kind="plain"
                        onClick={() => {
                          const next = new Set(skip);
                          if (!next.delete(r.id)) next.add(r.id);
                          setSkip(next);
                        }}
                      >
                        {skip.has(r.id) ? "Include it again" : "Leave this out"}
                      </Button>
                    </Fold>
                  </div>
                ))}
              </div>
            ))}
          </Fold>
        </>
      ) : (
        <>
          <h1>{mine.length ? `${count(mine.length, "change")} in place` : "This PC is set up well"}</h1>
          <p className="lede">
            {waiting.length
              ? `${restart ? "Restart the PC" : "Sign out and back in"} to finish ${waiting.length === 1 ? "one of them" : `${waiting.length} of them`}. Your games and files stay as they are.`
              : "Stratum has nothing left to suggest."}
          </p>
          <div className="actions">
            {restart && <Button disabled={!!s.busy.restart} onClick={() => ask({ do: "restart", bios: false })}>Restart now</Button>}
            {mine.length > 0 && <UndoAll mine={mine} />}
            {mine.length > 0 && <Button kind="text" onClick={() => go.changes("mine")}>See them</Button>}
          </div>
        </>
      )}
      <Wrong>{s.wrong.change ?? s.wrong.restart ?? (look.admin ? undefined : "Stratum needs administrator rights. Close it and choose Run as administrator")}</Wrong>
      {failed.map((r) => (
        <Wrong key={r.id}>{`${r.title}: ${s.failed[r.id]}`}</Wrong>
      ))}
      <Checkup s={s} look={look} go={go} />
    </>
  );
}

const UndoAll = ({ mine }: { mine: Row[] }) => (
  <Button kind="plain" onClick={() => make(mine, false)}>
    Undo {mine.length === 1 ? "it" : `all ${mine.length}`}
  </Button>
);

/** What lies outside Windows' settings: the BIOS, drivers and the hardware itself. */
function Checkup({ s, look, go }: { s: State; look: Look; go: Go }) {
  const { listen, gpu_find: gpu } = s.got;
  const slow = listen?.drivers.find((d) => d.slow);
  const listening = !!s.busy.listen;
  const bios = look.checks.filter((c) => c.bios);
  return (
    <section className="checkup" aria-label="Beyond Windows settings">
      <h2>Beyond Windows settings</h2>
      {bios.length > 0 && (
        <Check title={bios.length === 1 ? bios[0].title : `${count(bios.length, "BIOS setting")} slow this PC down`} text={bios.length === 1 ? bios[0].fix : `${bios.map((c) => c.title).join(". ")}.`} action={<Button kind="plain" onClick={() => go.tool("bios")}>Fix in BIOS</Button>} />
      )}
      {look.checks.map((c) => !c.bios && <Check key={c.title} title={c.title} text={c.fix} />)}
      {gpu && gpu.extras.length > 0 && (
        <Check title={`${gpu.extras.join(" and ")} came with your graphics driver`} text="Games don't need them. Stratum can put in the driver alone." action={<Button kind="plain" onClick={() => go.tool("gpu")}>Clean it up</Button>} />
      )}
      {slow ? (
        <Check title={`${slow.about || slow.name} holds up the processor`} text={`For ${(slow.worst / 1000).toFixed(1)} ms at a time, which can cause stutter. A newer driver for it usually helps.`} action={<Button kind="plain" onClick={() => go.tool("stutter")}>See more</Button>} />
      ) : (
        !s.wrong.listen && <Check good={!listening && !!listen} title={listening || !listen ? "Listening for drivers that cause stutter" : "No driver is causing stutter"} />
      )}
    </section>
  );
}

function Check({ title, text, action, good }: { title: string; text?: string; action?: ComponentChildren; good?: boolean }) {
  return (
    <div className="check">
      <div>
        <h3>
          {good && <Tick />}
          {title}
        </h3>
        {text && <p>{text}</p>}
      </div>
      {action}
    </div>
  );
}
