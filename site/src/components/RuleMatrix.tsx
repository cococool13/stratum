import { Select } from "@base-ui/react/select";
import { ToggleGroup } from "@base-ui/react/toggle-group";
import { Toggle } from "@base-ui/react/toggle";
import NumberFlow from "@number-flow/react";
import { CaretDown, Check, MagnifyingGlass, X } from "@phosphor-icons/react";
import { useDeferredValue, useMemo, useState } from "react";
import { CATEGORIES, CATEGORY_LABEL, RULES, TIERS, type Tier } from "../lib/data";
import { TierChip } from "./TierChip";

const ALL = "all";

export function RuleMatrix({ onOpen }: { onOpen: (id: string) => void }) {
  const [q, setQ] = useState("");
  const [tiers, setTiers] = useState<string[]>([]);
  const [cat, setCat] = useState<string>(ALL);
  const dq = useDeferredValue(q.trim().toLowerCase());

  const rows = useMemo(
    () =>
      RULES.filter(
        (r) =>
          (tiers.length === 0 || tiers.includes(r.tier)) &&
          (cat === ALL || r.category === cat) &&
          (!dq || `${r.title} ${r.id} ${r.summary}`.toLowerCase().includes(dq)),
      ),
    [dq, tiers, cat],
  );

  const reset = () => {
    setQ("");
    setTiers([]);
    setCat(ALL);
  };

  return (
    <section id="rules" className="sec g-deep" aria-labelledby="rules-h">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="rules-h" className="h2">
            {RULES.length} rules, each with a risk tier. <span className="dim">Open one to see exactly what it writes.</span>
          </h2>
          <p className="lede">
            Every rule names its evidence, its preconditions, the anti-cheats it touches and how it rolls back. Tier 1 is proven safe. Tier 4 edits firmware or breaks Windows servicing, and
            the solver refuses it without a typed confirmation.
          </p>
        </div>

        <div className="filters" role="search">
          <label className="field">
            <MagnifyingGlass size={16} aria-hidden />
            <input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search rules, ids, summaries" aria-label="Search rules" />
          </label>

          <ToggleGroup value={tiers} onValueChange={(v) => setTiers(v as string[])} multiple className="tiers" aria-label="Filter by tier">
            {TIERS.map((t) => (
              <Toggle key={t.id} value={t.id} className="tier-toggle" aria-label={`${t.label}: ${t.meaning}`}>
                {t.label}
                <span className="tnum count">{RULES.filter((r) => r.tier === t.id).length}</span>
              </Toggle>
            ))}
          </ToggleGroup>

          <Select.Root value={cat} onValueChange={(v) => setCat(String(v ?? ALL))} items={[{ value: ALL, label: "All categories" }, ...CATEGORIES.map((c) => ({ value: c, label: CATEGORY_LABEL[c] }))]}>
            <Select.Trigger className="select" aria-label="Filter by category">
              <Select.Value />
              <Select.Icon className="select-icon">
                <CaretDown size={14} />
              </Select.Icon>
            </Select.Trigger>
            <Select.Portal>
              <Select.Positioner className="select-pos" sideOffset={6} alignItemWithTrigger={false}>
                <Select.Popup className="select-pop">
                  <Select.List>
                    {[ALL, ...CATEGORIES].map((c) => (
                      <Select.Item key={c} value={c} className="select-item">
                        <Select.ItemIndicator className="select-check">
                          <Check size={14} />
                        </Select.ItemIndicator>
                        <Select.ItemText>{c === ALL ? "All categories" : CATEGORY_LABEL[c]}</Select.ItemText>
                        <span className="tnum count">{c === ALL ? RULES.length : RULES.filter((r) => r.category === c).length}</span>
                      </Select.Item>
                    ))}
                  </Select.List>
                </Select.Popup>
              </Select.Positioner>
            </Select.Portal>
          </Select.Root>

          <p className="filter-count tnum" aria-live="polite">
            <NumberFlow value={rows.length} /> of {RULES.length}
          </p>
        </div>

        {rows.length === 0 ? (
          <div className="empty">
            <p>No rule matches {q ? `"${q}"` : "these filters"}.</p>
            <button type="button" className="btn-ghost" onClick={reset}>
              <X size={14} aria-hidden /> Clear filters
            </button>
          </div>
        ) : (
          <ul className="matrix" aria-label="Rules">
            {rows.map((r) => (
              <li key={r.id}>
                <button type="button" className="mrow" onClick={() => onOpen(r.id)}>
                  <TierChip tier={r.tier as Tier} />
                  <span className="mrow-main">
                    <span className="mrow-title">{r.title}</span>
                    <span className="mrow-id mono">{r.id}</span>
                  </span>
                  <span className="mrow-cat">{CATEGORY_LABEL[r.category]}</span>
                  <span className="mrow-flags">
                    {r.requires_reboot ? "Reboot" : "Live"}
                    {r.anti_cheat_impact.severity !== "safe" && <span className="mrow-ac">Anti-cheat</span>}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
