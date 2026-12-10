import { MYTHS, VERDICT_LABEL } from "../lib/data";

export function Myths() {
  return (
    <section id="myths" className="sec g-paper" aria-labelledby="myths-h">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="myths-h" className="h2">
            {MYTHS.length} tweaks Stratum refuses to ship. <span className="dim">Here is what the kernel does instead.</span>
          </h2>
          <p className="lede">Each one still circulates in batch packs and paid tweakers. Each one is placebo, noise, or makes the machine slower.</p>
        </div>
        <ol className="myths">
          {MYTHS.map((m) => (
            <li key={m.id} id={m.id} className="myth">
              <div className="myth-claim">
                <p className="myth-q">{m.popular_claim}</p>
                {m.common_commands_or_keys.map((c) => (
                  <code key={c} className="myth-cmd">
                    {c}
                  </code>
                ))}
              </div>
              <div className="myth-truth">
                <span className={`verdict v-${m.verdict}`}>{VERDICT_LABEL[m.verdict] ?? m.verdict}</span>
                <p>{m.kernel_truth}</p>
                <p className="myth-src">
                  Seen in {m.found_in_tools.join(", ")}. Source: {m.evidence.map((e) => e.reference).join("; ")}.
                </p>
              </div>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
