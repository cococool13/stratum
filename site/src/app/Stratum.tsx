import { useEffect, useState } from "preact/hooks";
import { nextDirection, useDirection } from "../direction";
import { Changes } from "./Changes";
import { Home } from "./Home";
import { ask, useStratum } from "./link";
import { Tools, type Tool } from "./Tools";
import "./app.css";

const TABS = ["Home", "Changes", "Tools"] as const;

export function Stratum() {
  const look = useStratum((s) => s.look);
  const closing = useStratum((s) => s.closing);
  const { label } = useDirection();
  const [tab, setTab] = useState<(typeof TABS)[number]>("Home");
  const [group, setGroup] = useState("games");
  const [tool, setTool] = useState<Tool>("stutter");
  const ready = !!look;
  // These only read, so they run by themselves.
  useEffect(() => {
    if (!ready) return;
    ask({ do: "listen", seconds: 12 });
    ask({ do: "gpu_find" });
  }, [ready]);
  const go = {
    changes: (g: string) => { setGroup(g); setTab("Changes"); },
    tool: (t: Tool) => { setTool(t); setTab("Tools"); },
  };
  return (
    <div className="st">
      <div className="frame">
        <header className="top">
          <nav aria-label="Main">
            {TABS.map((t) => (
              <button key={t} type="button" aria-current={t === tab ? "page" : undefined} disabled={!ready} onClick={() => setTab(t)}>
                {t}
              </button>
            ))}
            <i />
          </nav>
          <button type="button" className="dot" onClick={nextDirection} aria-label={`Change colors. Now ${label}`} title="Change colors" />
        </header>
        {tab === "Home" || !look ? <Home go={go} /> : tab === "Changes" ? <Changes look={look} group={group} setGroup={setGroup} /> : <Tools look={look} tool={tool} setTool={setTool} />}
        {closing && <p className="closing" role="status">Finishing this step first. Stratum closes by itself in a moment.</p>}
      </div>
    </div>
  );
}
