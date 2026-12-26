import { useState } from "preact/hooks";
import { myths, ruleCount } from "virtual:site-summary";
import { useStratum } from "./app/link";
import { Stratum } from "./app/Stratum";
import { Strata } from "./Strata";

const REPO = "https://github.com/cococool13/stratum";
const INSTALL = "irm https://stratum-os.pages.dev/install.ps1 | iex";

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
      <button type="button" className="copy" onClick={copy} aria-live="polite">
        {said}
      </button>
    </div>
  );
}

/** The same layers as in the app below, so the page settles when the app does. */
function Ground() {
  const look = useStratum((s) => s.look);
  const run = useStratum((s) => s.run);
  const layers = look?.rows.filter((r) => r.recommended && r.state !== "no") ?? Array.from({ length: 24 }, () => null);
  const rough = layers.map((r, i) => {
    const on = r && (run?.done[r.id] === null ? run.on : r.state !== "off");
    return on ? 0 : 0.8 + 0.6 * Math.abs(Math.sin(i * 7.7));
  });
  return <Strata className="ground" rough={rough} />;
}

// One possible order. The app shuffles each pair with a coin toss.
const PAIRS = [1, 0, 0, 1, 0, 1, 1, 0];

const TOOLS = [
  ["Stutter finder", "Listens to Windows while you play and names the driver that holds up your processor."],
  ["Clean graphics driver", "Takes the driver out of NVIDIA's or AMD's package and installs only that. One click goes back."],
  ["BIOS editor", "Changes BIOS settings from Windows on desktop boards with an AMI BIOS. It saves a copy first and reads every change back."],
  ["A second Windows", "Puts a custom Windows on a virtual disk next to yours. No partitions to change, and you can delete it any time."],
  ["Custom installer", "Builds a USB installer from Microsoft's own ISO with your changes, drivers and account already in it."],
  ["Game focus", "Keeps browsers, chat and launchers off the processor cores your game wants."],
];

export function Site() {
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <header className="wrap nav">
        <a className="brand" href="/">
          Stratum
        </a>
        <nav aria-label="Sections">
          <a href="#tools">Tools</a>
          <a href="#test">Test</a>
          <a href="#myths">Myths</a>
          <a href={REPO}>GitHub</a>
        </nav>
      </header>
      <main id="main">
        <div className="wrap hero">
          <h1>
            <span>Make Windows faster.</span> <span>Take any of it back.</span>
          </h1>
          <p className="lede">Stratum checks your PC, changes only what helps it, and remembers exactly how to undo every change.</p>
          <div>
            <Install />
            <p className="note">
              Paste it into PowerShell on Windows 11, or <a href={`${REPO}/releases/latest`}>download the zip</a>. Free and open source.
            </p>
          </div>
        </div>
        <section className="stagefront" aria-label="Try the app">
          <Ground />
          <div className="window">
            <Stratum />
          </div>
          <p className="caption">This is the real app on an example PC. Go ahead and press the button.</p>
        </section>
        <section id="tools" className="wrap two">
          <h2>{ruleCount} changes, and six tools for the rest</h2>
          <dl>
            {TOOLS.map(([name, text]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{text}</dd>
              </div>
            ))}
          </dl>
        </section>
        <section id="test" className="alt">
          <div className="wrap two">
            <div>
              <h2>Find out if a tweak works on your PC</h2>
              <p className="lede">Open a game and pick a change. Stratum switches it on and off 16 times in random order and measures the frames each time. If luck could explain the difference, the change comes off again.</p>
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
              <figcaption className="note">Eight pairs. A coin toss decides which half goes first.</figcaption>
            </figure>
          </div>
        </section>
        <section id="myths" className="wrap">
          <h2>Tweaks Stratum leaves out</h2>
          <p className="lede">Guides keep repeating these. If your PC already has a harmful one, Stratum repairs it.</p>
          <ul className="myths">
            {myths.map((m) => (
              <li key={m.claim}>
                <strong>{m.claim}</strong>
                <span className="verdict">{m.verdict}</span>
                <p>
                  {m.truth} {m.source && <a href={m.source}>Source</a>}
                </p>
              </li>
            ))}
          </ul>
        </section>
      </main>
      <footer className="alt">
        <div className="wrap two">
          <div>
            <h2>See what it would change first</h2>
            <p className="lede">Nothing changes until you say so.</p>
            <Install />
          </div>
          <div>
            <p>Everything works in the terminal too:</p>
            <pre>
              <code>{`stratum           # what would change
stratum apply     # change it
stratum undo      # put it all back
stratum --help    # the other tools`}</code>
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
