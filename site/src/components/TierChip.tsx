import { tierOf, type Tier } from "../lib/data";

/** The only chip on the site: the rule's real risk tier, shaped and filled by level so colour is never the only cue. */
export function TierChip({ tier }: { tier: Tier }) {
  const t = tierOf(tier);
  return (
    <span className={`tier-chip tier-${t.n}`} title={t.meaning}>
      {t.label}
    </span>
  );
}
