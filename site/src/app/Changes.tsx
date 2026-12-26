import { useState } from "preact/hooks";
import { ask, make, useStratum, type Look } from "./link";
import { Button, Change, count, Fold, Out } from "./ui";

export function Changes({ look, group, setGroup }: { look: Look; group: string; setGroup: (g: string) => void }) {
  const s = useStratum();
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const mine = look.rows.filter((r) => r.state === "on");
  const all = [
    ...(mine.length ? [{ id: "mine", title: "On by Stratum", about: "Everything Stratum has changed on this PC" }] : []),
    ...look.groups,
    { id: "myths", title: "Left out", about: "Popular tweaks that don't work, so Stratum never makes them" },
  ];
  const open = all.find((g) => g.id === group) ?? all[0];
  const rows = q
    ? look.rows.filter((r) => `${r.title} ${r.why} ${r.id} ${r.lines.map((l) => l[0]).join(" ")}`.toLowerCase().includes(q))
    : open.id === "mine" ? mine : look.rows.filter((r) => r.goal === open.id);
  const fits = rows.filter((r) => r.state !== "no");
  const rest = rows.filter((r) => r.state === "no");
  const waiting = Object.keys(s.waiting).length;
  const restart = Object.values(s.waiting).includes("restart");
  return (
    <div className="pair">
      <nav className="side" aria-label="Groups">
        <input type="search" value={query} onInput={(e) => setQuery(e.currentTarget.value)} placeholder="Search" aria-label="Search all changes" />
        {all.map((g) => (
          <button key={g.id} type="button" aria-current={!q && g.id === open.id ? "true" : undefined} onClick={() => { setGroup(g.id); setQuery(""); }}>
            {g.title}
            {g.id === "mine" && <span>{mine.length}</span>}
          </button>
        ))}
      </nav>
      <div className="stage" key={q ? "search" : open.id}>
        <header>
          <h1>{q ? count(rows.length, "result") : open.title}</h1>
          {!q && <p className="lede">{open.about}</p>}
          {!q && open.id === "mine" && <Button kind="plain" disabled={!!s.busy.change} onClick={() => make(mine, false)}>Undo all {mine.length}</Button>}
        </header>
        {!q && open.id === "myths" ? (
          look.myths.map((m) => (
            <Fold key={m.claim} head={m.claim} side={<span className="word">{m.verdict}</span>}>
              <p>{m.truth}</p>
              {m.source && <p className="notes"><Out to={m.source}>Source</Out></p>}
            </Fold>
          ))
        ) : (
          <>
            {fits.map((r) => <Change key={r.id} row={r} />)}
            {rest.length > 0 && (
              <div className="rest">
                <h2>{rest.length === 1 ? "One more doesn't fit this PC" : `${rest.length} more don't fit this PC`}</h2>
                {rest.map((r) => <Change key={r.id} row={r} />)}
              </div>
            )}
          </>
        )}
        {waiting > 0 && (
          <div className="foot" role="status">
            <span>{restart ? "Restart" : "Sign out and back in"} to finish {count(waiting, "change")}</span>
            {restart && <Button disabled={!!s.busy.restart} onClick={() => ask({ do: "restart", bios: false })}>Restart now</Button>}
          </div>
        )}
      </div>
    </div>
  );
}
