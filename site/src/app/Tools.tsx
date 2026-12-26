import type { ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";
import { ask, useStratum, type Edit, type Look } from "./link";
import { Button, count, Fold, Out, Pick, Progress, short, Switch, Wrong } from "./ui";

export type Tool = "stutter" | "gpu" | "bios" | "windows" | "focus";
const TOOLS: Record<Tool, [title: string, about: string, view: (p: { look: Look }) => ComponentChildren]> = {
  stutter: ["Stutter finder", "Names the driver that holds up your processor. That's what causes most stutter and crackling sound.", Stutter],
  gpu: ["Graphics driver", "Puts in the driver alone, without the apps and tracking that come with it.", Gpu],
  bios: ["BIOS", "Changes the settings below Windows without leaving Windows.", Bios],
  windows: ["Custom Windows", "Makes a Windows from Microsoft's own files with your changes already in it.", Custom],
  focus: ["Game focus", "Keeps browsers, chat and launchers off the processor cores your game wants.", Focus],
};

export function Tools({ look, tool, setTool }: { look: Look; tool: Tool; setTool: (t: Tool) => void }) {
  const [title, about, View] = TOOLS[tool];
  return (
    <div className="pair">
      <nav className="side" aria-label="Tools">
        {(Object.keys(TOOLS) as Tool[]).map((t) => (
          <button key={t} type="button" aria-current={t === tool ? "true" : undefined} onClick={() => setTool(t)}>
            {TOOLS[t][0]}
          </button>
        ))}
      </nav>
      <div className="stage" key={tool}>
        <header>
          <h1>{title}</h1>
          <p className="lede">{about}</p>
        </header>
        <View look={look} />
      </div>
    </div>
  );
}

const file = (path: string) => path.split(/[\\/]/).pop() ?? path;

function Stutter() {
  const s = useStratum();
  const heard = s.got.listen;
  const busy = s.busy.listen;
  const slow = heard?.drivers.find((d) => d.slow);
  // One millisecond is a quarter of a frame at 240 Hz.
  const most = Math.max(1000, ...(heard?.drivers.map((d) => d.worst) ?? []));
  return (
    <>
      {heard && (
        <>
          <h2 aria-live="polite" aria-atomic="true">
            {slow ? `${slow.about || slow.name} held up the processor for ${(slow.worst / 1000).toFixed(1)} ms` : busy ? "Nothing slow so far" : "Nothing here causes stutter"}
          </h2>
          {slow && <p>Get a newer driver for it from your board or device maker. If it's already new, try the one before it.</p>}
          <ol className="bars">
            {heard.drivers.map((d) => (
              <li key={d.name} data-slow={d.slow || undefined}>
                <span>{d.about || d.name}</span>
                <code>{d.name}</code>
                <i style={{ transform: `scaleX(${d.worst / most})` }} />
                <b>{d.worst >= 1000 ? `${(d.worst / 1000).toFixed(1)} ms` : `${Math.round(d.worst)} µs`}</b>
              </li>
            ))}
          </ol>
          <p className="soft">Each bar is the longest single hold-up. From 1 ms on, you can notice it.</p>
        </>
      )}
      {busy ? (
        <Progress text={heard?.left ? `Listening for ${heard.left} more seconds. Play a game or some music now` : "Listening"} at={null} />
      ) : (
        <Button kind={heard ? "plain" : "main"} onClick={() => ask({ do: "listen", seconds: 30 })}>{heard ? "Listen again while you play" : "Listen for 30 seconds"}</Button>
      )}
      <Wrong>{s.wrong.listen}</Wrong>
    </>
  );
}

function Gpu({ look }: { look: Look }) {
  const s = useStratum();
  const found = s.got.gpu_find;
  const done = s.got.gpu;
  const card = look.pc.gpus[0];
  const picked = s.got.pick?.kind === "exe" && s.got.pick.path;
  const file_ = picked || found?.package;
  // A download that finished in the browser shows up as soon as this window is back in front.
  useEffect(() => {
    const look = () => ask({ do: "gpu_find" });
    look();
    addEventListener("focus", look);
    return () => removeEventListener("focus", look);
  }, []);
  if (!look.gpu_page) return <p>This works with NVIDIA and AMD graphics cards.</p>;
  const busy = s.busy.gpu;
  return (
    <>
      <dl className="facts">
        <div><dt>Card</dt><dd>{card && short(card.name)}</dd></div>
        <div><dt>Driver now</dt><dd>{done?.new ?? card?.driver}</dd></div>
        {found && <div><dt>Extra apps</dt><dd>{found.extras.join(", ") || "None"}</dd></div>}
        {file_ && <div><dt>New driver</dt><dd>{file(file_)}</dd></div>}
      </dl>
      {busy ? (
        <Progress {...busy} />
      ) : (
        <>
          {done && (
            <p className="result" role="status">
              <b>Done.</b> The driver went from {done.old} to {done.new}.{done.removed.length > 0 && ` Removed ${done.removed.join(" and ")}.`}
              {done.restart && " Restart to finish."}
            </p>
          )}
          <div className="actions">
            {file_ ? (
              <Button onClick={() => ask({ do: "gpu_install", package: file_, extras: true })}>Install only the driver</Button>
            ) : (
              <Button onClick={() => ask({ do: "open", url: look.gpu_page! })}>Get the newest driver</Button>
            )}
            {found?.undo && <Button kind="plain" onClick={() => ask({ do: "gpu_undo" })}>Go back to the old driver</Button>}
            <Button kind="text" onClick={() => ask({ do: "pick", what: "Graphics driver", kind: "exe" })}>Choose another file</Button>
          </div>
          <p className="soft">
            {file_ ? "Stratum checks the maker's signature first. The screen goes black for a moment while the driver changes." : "Download it in your browser and come back. Stratum finds the file by itself."}
          </p>
        </>
      )}
      <Wrong>{s.wrong.gpu ?? s.wrong.gpu_find}</Wrong>
    </>
  );
}

function Bios({ look }: { look: Look }) {
  const s = useStratum();
  const [query, setQuery] = useState("");
  const bios = s.got.bios;
  const busy = s.busy.bios;
  // Until you choose something yourself, the recommended changes are ready to write.
  const [own, setEdits] = useState<Edit[]>();
  const edits = own ?? bios?.advice.filter((a) => a.recommended).flatMap((a) => a.edits) ?? [];
  const tool = (s.got.pick?.kind === "exe" && s.got.pick.path) || null;
  const menu = <Button kind="plain" disabled={!!s.busy.restart} onClick={() => ask({ do: "restart", bios: true })}>Restart into the BIOS menu</Button>;
  // What the suggestions below already cover doesn't need doing by hand.
  const byHand = look.checks.filter((c) => c.bios && !bios?.advice.some((a) => a.id === c.bios));
  const hand = byHand.length > 0 && (
    <>
      <h2>{bios ? "Left to do in the BIOS menu" : "What to change by hand"}</h2>
      {byHand.map((c) => <div key={c.title} className="check"><div><h3>{c.title}</h3><p>{c.fix}</p></div></div>)}
    </>
  );
  const changed = bios?.changed ?? look.bios_changed;
  const plan = (list: Edit[], on: boolean) => {
    const rest = edits.filter((e) => !list.some((l) => l.key === e.key));
    setEdits(on ? [...rest, ...list] : rest);
  };
  if (look.bios_blocked || !bios) {
    return (
      <>
        {look.bios_blocked && <p>{look.bios_blocked}. You can still change it by hand.</p>}
        {busy ? <Progress {...busy} /> : (
          <div className="actions">
            {!look.bios_blocked && <Button onClick={() => ask({ do: "bios_read", tool })}>Read the BIOS settings</Button>}
            {menu}
          </div>
        )}
        <Wrong>{s.wrong.bios ?? s.wrong.restart}</Wrong>
        {s.wrong.bios && <Button kind="text" onClick={() => ask({ do: "pick", what: "SCEWIN_64", kind: "exe" })}>{tool ? `Using ${file(tool)}` : "Choose SCEWIN_64.exe"}</Button>}
        {hand}
      </>
    );
  }
  const q = query.trim().toLowerCase();
  const shown = bios.questions.filter((o) => `${o.name} ${o.help}`.toLowerCase().includes(q));
  return (
    <>
      <p>
        {look.pc.board.model}, BIOS {look.pc.board.bios}. Changes start working at the next restart.
      </p>
      {bios.advice.map((a) => {
        const on = !a.edits.length || a.edits.every((e) => edits.some((o) => o.key === e.key && o.code === e.code));
        return (
          <Fold key={a.id} head={a.title} side={<>
            {a.recommended && a.edits.length > 0 && <span className="word">Recommended</span>}
            {a.edits.length ? <Switch on={on} label={a.title} disabled={!!busy} onChange={(v) => plan(a.edits, v)} /> : <span className="word">Already set</span>}
          </>}>
            <p>{a.why}</p>
            {a.cost && <p className="cost">{a.cost}</p>}
          </Fold>
        );
      })}
      <Fold head={`Every BIOS setting (${bios.questions.length})`}>
        <input type="search" value={query} onInput={(e) => setQuery(e.currentTarget.value)} placeholder="Search" aria-label="Search BIOS settings" />
        {shown.slice(0, 60).map((o) => (
          <div key={o.key} className="check">
            <div><h3>{o.name}</h3>{o.help && <p>{o.help}</p>}</div>
            <Pick label={o.name} value={edits.find((e) => e.key === o.key)?.code ?? o.now} options={o.options.map((c) => ({ value: c.code, label: c.label }))} onChange={(code) => plan([{ key: o.key, code }], code !== o.now)} />
          </div>
        ))}
        {shown.length > 60 && <p className="soft">Search to see the other {shown.length - 60}.</p>}
      </Fold>
      {changed.length > 0 && (
        <>
          <h2>Changed by Stratum</h2>
          <dl className="lines">{changed.map((c) => <div key={c.back.key}><dt>{c.name}</dt><dd><span>{c.before}</span> → <b>{c.after}</b></dd></div>)}</dl>
        </>
      )}
      {busy ? <Progress {...busy} /> : (
        <div className="actions">
          {edits.length > 0 && <Button onClick={() => { ask({ do: "bios_change", tool, edits }); setEdits([]); }}>Write {count(edits.length, "setting")} to the BIOS</Button>}
          {changed.length > 0 && <Button kind="plain" onClick={() => ask({ do: "bios_undo", tool })}>Undo all {changed.length}</Button>}
          {menu}
        </div>
      )}
      <Wrong>{s.wrong.bios ?? s.wrong.restart}</Wrong>
      <p className="soft">Stratum saves a full copy first. If the PC won't start afterwards, use the board's Clear CMOS button, which resets the BIOS.</p>
      {hand}
    </>
  );
}

const EDITIONS = ["Windows 11 Pro", "Windows 11 Home", "Windows 11 Education", "Windows 11 Enterprise"];

function Custom({ look }: { look: Look }) {
  const s = useStratum();
  const own = EDITIONS.find((e) => look.pc.windows.includes(e)) ?? EDITIONS[0];
  const [edition, setEdition] = useState(own);
  const [account, setAccount] = useState("Player");
  const [second, setSecond] = useState(true);
  const [drivers, setDrivers] = useState(true);
  const [lean, setLean] = useState(true);
  const [oldPc, setOldPc] = useState(false);
  const iso = (s.got.pick?.kind === "iso" && s.got.pick.path) || look.iso;
  const busy = s.busy.image;
  // Your own changes come along, next to what Stratum would pick for anyone.
  const rules = look.rows.filter((r) => r.recommended || r.state === "on").map((r) => r.id);
  const out = iso && `${iso.slice(0, iso.length - file(iso).length)}Stratum Windows.iso`;
  const made = s.got.image?.out;
  if (busy) {
    return (
      <>
        <Progress {...busy} />
        <p className="soft">This takes 10 to 30 minutes. You can keep using the PC.</p>
      </>
    );
  }
  if (look.second && second) {
    return (
      <>
        <h2>Your second Windows is ready</h2>
        <p>It lives in {look.second.folder} and can grow to {look.second.gb} GB. Your usual Windows is untouched and stays the default.</p>
        <div className="actions">
          <Button onClick={() => ask({ do: "second_start" })}>Restart into it once</Button>
          <Button kind="plain" onClick={() => ask({ do: "second_reset" })}>Start it over</Button>
          <Button kind="plain" onClick={() => ask({ do: "second_remove" })}>Delete it</Button>
          <Button kind="text" onClick={() => setSecond(false)}>Make a USB installer instead</Button>
        </div>
        <Wrong>{s.wrong.image ?? s.wrong.restart}</Wrong>
      </>
    );
  }
  return (
    <>
      <div className="choice" role="group" aria-label="What to make">
        {([[true, "A second Windows", "Try it next to this one. You choose at startup, and can delete it again. Nothing on this PC changes."], [false, "A USB installer", "For a clean install on this PC or another one."]] as const).map(([v, t, d]) => (
          <button key={t} type="button" aria-pressed={second === v} onClick={() => setSecond(v)}>
            <b>{t}</b>
            <span>{d}</span>
          </button>
        ))}
      </div>
      <dl className="facts">
        <div>
          <dt>Windows from Microsoft</dt>
          <dd>{iso ? file(iso) : <Out to={look.iso_page}>Download the ISO first</Out>} <Button kind="text" onClick={() => ask({ do: "pick", what: "Windows ISO", kind: "iso" })}>{iso ? "Change" : "I have it"}</Button></dd>
        </div>
        <div><dt>Edition</dt><dd><Pick label="Edition" value={edition} options={EDITIONS.map((e) => ({ value: e, label: e }))} onChange={setEdition} /></dd></div>
        <div><dt><label htmlFor="account">Your account name</label></dt><dd><input id="account" value={account} maxLength={20} onInput={(e) => setAccount(e.currentTarget.value)} /></dd></div>
        <div><dt>Changes built in</dt><dd>{rules.length}</dd></div>
        <div><dt>Include this PC's drivers</dt><dd><Switch on={drivers} label="Include this PC's drivers" onChange={setDrivers} /></dd></div>
        <div><dt>Leave out OneDrive and old Windows tools</dt><dd><Switch on={lean} label="Leave out OneDrive and old Windows tools" onChange={setLean} /></dd></div>
        {!second && <div><dt>Allow PCs without TPM 2.0 or Secure Boot</dt><dd><Switch on={oldPc} label="Allow PCs without TPM 2.0 or Secure Boot" onChange={setOldPc} /></dd></div>}
      </dl>
      {made && !second && <p className="result" role="status"><b>Your installer is ready.</b> It's at {made}. Write it to a USB stick with Rufus and start the PC from it.</p>}
      <div className="actions">
        <Button disabled={!iso || !account.trim()} onClick={() => iso && ask({ do: "image", image: { iso, out: second ? null : out!, edition, account, drivers, lean, old_pc: oldPc, rules } })}>
          {second ? "Make the second Windows" : "Make the installer"}
        </Button>
      </div>
      <Wrong>{s.wrong.image}</Wrong>
      <p className="soft">{second ? "It needs 100 GB free on a drive without BitLocker." : "Setup still asks which disk to use, so nothing is erased by itself."}</p>
    </>
  );
}

function Focus({ look }: { look: Look }) {
  const s = useStratum();
  const now = s.got.focus;
  if (look.focus_blocked) return <p>{look.focus_blocked}.</p>;
  return (
    <>
      <div className="check">
        <div>
          <h3>{now?.on ? "On until you close Stratum" : "Off"}</h3>
          <p>{now?.on ? (now.moved.length ? `Moved ${now.moved.join(", ")}. Apps you open later move too.` : "No background apps are open yet. They move when you open them.") : "Your game itself is never touched, so anti-cheats don't mind."}</p>
        </div>
        <Switch on={!!now?.on} label="Game focus" disabled={!!s.busy.focus} onChange={(on) => ask({ do: "focus", on })} />
      </div>
      <Wrong>{s.wrong.focus}</Wrong>
    </>
  );
}
