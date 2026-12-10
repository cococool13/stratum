import { HazeShader } from "./HazeShader";
import { Mark } from "./Nav";
import { MACHINE } from "../lib/bench";

export function Closing() {
  return (
    <section className="closing" aria-labelledby="close-h">
      <div className="closing-ground" aria-hidden>
        <HazeShader className="cn-shader" />
        <div className="closing-falloff" />
      </div>
      <div className="closing-inner">
        <h2 id="close-h" className="closing-h">
          Measure first. <span>Then change Windows.</span>
        </h2>
        <p>Start with a fingerprint and a 10 second probe. Stratum writes nothing until you ask it to, and remembers how to put it back.</p>
        <a className="cn-btn" href="#install">
          Install Stratum
        </a>
      </div>
      <footer className="foot">
        <span className="foot-brand">
          <Mark /> Stratum
        </span>
        <span>Apache-2.0</span>
        <span>
          Figures measured on {MACHINE.name} at commit {MACHINE.commit}
        </span>
      </footer>
    </section>
  );
}
