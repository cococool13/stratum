import { useState } from "react";
import mythData from "../../crates/stratum-core/src/myths.json";
import ruleData from "../../crates/stratum-core/src/rules.json";
import { DIRECTIONS, useDirection, type DirectionId } from "./direction";
import { HazeShader } from "./HazeShader";

type Rule = {
  id: string;
  goal: string;
  title: string;
  why: string;
  cost?: string;
  recommended: boolean;
  risk: string;
  takes: string;
  basis: string;
  source?: string;
};
type Myth = { id: string; claim: string; verdict: string; truth: string; source?: string };

const RULES = ruleData as Rule[];
const MYTHS = mythData as Myth[];
const REPO = "https://github.com/cococool13/stratum";
const INSTALL = "irm https://stratum-os.pages.dev/install.ps1 | iex";

// The same words the app uses, from crates/stratum-core/src/catalog.rs.
const GOALS: Record<string, [string, string]> = {
  repair: ["Repair", "Undo damage from old tweak guides"],
  games: ["Games", "Less delay and steadier frames"],
  privacy: ["Privacy", "Send less to Microsoft"],
  cleanup: ["Cleanup", "Remove ads, widgets and unused apps"],
  look: ["Look and feel", "Menus, File Explorer and the taskbar"],
  security: ["Security trade-offs", "A little more speed, a lot less protection"],
};
const TAKES: Record<string, string> = {
  now: "Works right away",
  relaunch: "Works after you reopen the game or app",
  sign_in: "Works after you sign in again",
  restart: "Works after a restart",
};
const BASIS: Record<string, string> = {
  microsoft: "Documented by Microsoft",
  vendor: "Documented by the hardware maker",
  community: "Widely used, not officially documented",
  preference: "Personal preference",
};
const VERDICT: Record<string, string> = { harmful: "Makes it worse", no_effect: "Does nothing", depends: "Depends" };

const TOUR = {
  tune: ["Tune", "It checks your PC and switches on what fits. You press Apply once."],
  drivers: ["Drivers", "It listens to Windows for 20 seconds and names the driver behind stutter or crackling sound."],
  custom: ["Custom Windows", "It builds a Windows installer from Microsoft's own ISO, with your choices already in it."],
  history: ["History", "Every change is listed here. Undo one or all of them, in any order."],
} as const;
type Tab = keyof typeof TOUR;
const TABS = Object.keys(TOUR) as Tab[];
const SHOTS = import.meta.glob<string>("./shots/*.webp", { eager: true, query: "?url", import: "default" });

function Install() {
  const [said, say] = useState("Copy");
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(INSTALL);
      say("Copied");
    } catch {
      say("Select it");
    }
    setTimeout(() => say("Copy"), 1600);
  };
  return (
    <div className="install">
      <code>{INSTALL}</code>
      <button type="button" className="btn" onClick={copy} aria-live="polite">
        {said}
      </button>
    </div>
  );
}

function Tour({ theme }: { theme: DirectionId }) {
  const [tab, setTab] = useState<Tab>("tune");
  return (
    <div className="tour">
      <div className="pills" role="group" aria-label="App screens">
        {TABS.map((t) => (
          <button key={t} type="button" aria-pressed={t === tab} onClick={() => setTab(t)}>
            {TOUR[t][0]}
          </button>
        ))}
      </div>
      <p className="tour-text" aria-live="polite">
        {TOUR[tab][1]}
      </p>
      <div className="shot">
        <img src={SHOTS[`./shots/${theme}-${tab}.webp`]} width={1180} height={800} alt={`The ${TOUR[tab][0]} screen in Stratum, showing an example PC`} />
      </div>
    </div>
  );
}

// One possible order. The app shuffles each pair with a coin toss.
const PAIRS = [1, 0, 0, 1, 0, 1, 1, 0];

function Trial() {
  return (
    <section id="test" className="deep">
      <div className="wrap two">
        <div>
          <h2>Find out if a tweak works on your PC</h2>
          <p className="lede">
            Pick any change and a game. Stratum switches it on and off 16 times in random order and measures the frame times each time. If luck could explain the difference, the change comes off again.
          </p>
          <p>No game running? A quick response test takes about 90 seconds.</p>
        </div>
        <figure>
          <ol className="pairs" aria-label="Eight pairs of runs, each with the change on once and off once, in random order">
            {PAIRS.map((onFirst, i) => (
              <li key={i} aria-hidden>
                <span className={onFirst ? "on" : ""}>{onFirst ? "On" : "Off"}</span>
                <span className={onFirst ? "" : "on"}>{onFirst ? "Off" : "On"}</span>
              </li>
            ))}
          </ol>
          <figcaption>Eight pairs. A coin toss decides which half goes first.</figcaption>
        </figure>
      </div>
    </section>
  );
}

function RuleRow({ rule, goal }: { rule: Rule; goal: boolean }) {
  const tag = rule.recommended ? "On by default" : rule.risk === "safe" ? "" : rule.risk === "security" ? "Less secure" : "Trade-off";
  return (
    <details className="rule">
      <summary>
        <span>{rule.title}</span>
        <span className={`tag ${rule.recommended ? "" : "warn"}`}>{goal ? GOALS[rule.goal][0] : tag}</span>
      </summary>
      <p>{rule.why}</p>
      {rule.cost && <p className="cost">{rule.cost}</p>}
      <p className="meta">
        <span>{TAKES[rule.takes]}</span>
        {rule.source ? <a href={rule.source}>{BASIS[rule.basis]}</a> : <span>{BASIS[rule.basis]}</span>}
        <code>stratum apply {rule.id}</code>
      </p>
    </details>
  );
}

function Rules() {
  const [goal, setGoal] = useState("games");
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = RULES.filter((r) => (q ? `${r.title} ${r.why} ${r.id}`.toLowerCase().includes(q) : r.goal === goal));
  return (
    <section id="changes" className="paper">
      <div className="wrap">
        <h2>Every change, explained</h2>
        <p className="lede">
          Stratum knows {RULES.length} changes and switches on {RULES.filter((r) => r.recommended).length} of them by default. The rest are a matter of taste or cost you something, so you choose.
        </p>
        <div className="rules">
          <div className="goals">
            <input type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search, such as Copilot" aria-label="Search changes" />
            {Object.entries(GOALS).map(([id, [title, about]]) => (
              <button
                key={id}
                type="button"
                aria-pressed={!q && id === goal}
                onClick={() => {
                  setGoal(id);
                  setQuery("");
                }}
              >
                <span>{title}</span>
                <small>{about}</small>
              </button>
            ))}
          </div>
          <div className="list">
            {shown.map((r) => (
              <RuleRow key={r.id} rule={r} goal={q !== ""} />
            ))}
            {shown.length === 0 && <p className="none">Nothing matches “{query.trim()}”.</p>}
          </div>
        </div>
      </div>
    </section>
  );
}

function Myths() {
  return (
    <section id="myths" className="deep">
      <div className="wrap">
        <h2>Tweaks Stratum leaves out</h2>
        <p className="lede">Tweak guides keep repeating these. If your PC already has some of the harmful ones, Repair undoes them.</p>
        <ul className="myths">
          {MYTHS.map((m) => (
            <li key={m.id}>
              <strong>{m.claim}</strong>
              <span className="verdict">{VERDICT[m.verdict]}</span>
              <p>
                {m.truth} {m.source && <a href={m.source}>Source</a>}
              </p>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}

export function App() {
  const { id, next } = useDirection();
  const direction = DIRECTIONS[id];
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <div className="hero">
        <HazeShader className="plate" direction={direction} />
        <header className="wrap nav">
          <a className="brand" href="/">
            Stratum
          </a>
          <nav aria-label="Sections">
            <a href="#test">Test</a>
            <a href="#changes">Changes</a>
            <a href="#myths">Myths</a>
            <a href={REPO}>GitHub</a>
          </nav>
          <button type="button" className="dot" onClick={next} aria-label={`Change colors. Now ${direction.label}`} title="Change colors" />
        </header>
        <main id="main" className="wrap">
          <h1>
            <span>Make Windows faster.</span> <span>Take any of it back.</span>
          </h1>
          <p className="lede">Stratum finds what slows your games, fixes it in one click, and remembers exactly how to undo it.</p>
          <Install />
          <p className="note">
            Paste it into PowerShell on Windows 11, or <a href={`${REPO}/releases/latest`}>download the zip</a>. Free and open source.
          </p>
          <Tour theme={id} />
        </main>
      </div>
      <Trial />
      <Rules />
      <Myths />
      <footer className="paper">
        <div className="wrap two">
          <div>
            <h2>See what it would change first</h2>
            <p className="lede">Nothing changes until you say so.</p>
            <Install />
          </div>
          <div>
            <p>Prefer the terminal?</p>
            <pre>
              <code>{`stratum                 # preview
stratum apply           # change it
stratum undo            # put it all back
stratum test game-mode  # does it help?
stratum drivers         # what stutters?`}</code>
            </pre>
            <p className="note">
              Apache-2.0. <a href={REPO}>Read the code</a>.
            </p>
          </div>
        </div>
      </footer>
    </>
  );
}
