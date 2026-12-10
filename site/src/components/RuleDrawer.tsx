import { Drawer } from "@base-ui/react/drawer";
import { Copy, X } from "@phosphor-icons/react";
import {
  ACTION_LABEL,
  ANTI_CHEAT_LABEL,
  CATEGORY_LABEL,
  EVIDENCE_KIND_LABEL,
  EVIDENCE_LABEL,
  SEVERITY_LABEL,
  mutationOf,
  preconditionText,
  ruleById,
  tierOf,
} from "../lib/data";
import { copyText } from "../lib/copy";
import { TierChip } from "./TierChip";

export function RuleDrawer({ ruleId, onClose, onOpenRule }: { ruleId: string | null; onClose: () => void; onOpenRule: (id: string) => void }) {
  const rule = ruleId ? ruleById(ruleId) : undefined;
  return (
    <Drawer.Root open={!!rule} onOpenChange={(o) => !o && onClose()} swipeDirection="right">
      <Drawer.Portal>
        <Drawer.Backdrop className="drawer-backdrop" />
        <Drawer.Viewport className="drawer-viewport">
          <Drawer.Popup className="drawer">
            {rule && (
              <Drawer.Content className="drawer-content">
                <div className="drawer-top">
                  <TierChip tier={rule.tier} />
                  <Drawer.Close className="icon-btn" aria-label="Close rule">
                    <X size={18} />
                  </Drawer.Close>
                </div>
                <Drawer.Title className="drawer-title">{rule.title}</Drawer.Title>
                <p className="drawer-id mono">{rule.id}</p>
                <Drawer.Description className="drawer-sum">{rule.summary}</Drawer.Description>

                <dl className="kv">
                  <div>
                    <dt>Category</dt>
                    <dd>{CATEGORY_LABEL[rule.category] ?? rule.category}</dd>
                  </div>
                  <div>
                    <dt>Risk</dt>
                    <dd>{tierOf(rule.tier).meaning}</dd>
                  </div>
                  <div>
                    <dt>Evidence</dt>
                    <dd>{EVIDENCE_LABEL[rule.evidence_status] ?? rule.evidence_status}</dd>
                  </div>
                  <div>
                    <dt>Reboot</dt>
                    <dd>{rule.requires_reboot ? "Required" : "Not required"}</dd>
                  </div>
                  <div>
                    <dt>Windows servicing</dt>
                    <dd>{rule.cbs_servicing_safe ? "Keeps CBS updates working" : "Breaks CBS servicing"}</dd>
                  </div>
                </dl>

                <h3 className="drawer-h">Why</h3>
                <p className="drawer-p">{rule.rationale}</p>
                {rule.tradeoff_warning && <p className="drawer-warn">{rule.tradeoff_warning}</p>}

                <h3 className="drawer-h">Preconditions</h3>
                {rule.preconditions.length ? (
                  <ul className="drawer-list">
                    {rule.preconditions.map((p, i) => (
                      <li key={i}>{preconditionText(p)}</li>
                    ))}
                  </ul>
                ) : (
                  <p className="drawer-p dim">None. Applies on any supported machine.</p>
                )}
                {(rule.depends_on.length > 0 || rule.conflicts_with.length > 0) && (
                  <ul className="drawer-list">
                    {rule.depends_on.map((d) => (
                      <li key={d}>
                        Depends on{" "}
                        <button type="button" className="linkish mono" onClick={() => onOpenRule(d)}>
                          {d}
                        </button>
                      </li>
                    ))}
                    {rule.conflicts_with.map((d) => (
                      <li key={d}>
                        Conflicts with{" "}
                        <button type="button" className="linkish mono" onClick={() => onOpenRule(d)}>
                          {d}
                        </button>
                      </li>
                    ))}
                  </ul>
                )}

                <h3 className="drawer-h">Windows changes</h3>
                <ol className="mutations">
                  {rule.actions.map((a, i) => {
                    const m = mutationOf(a);
                    return (
                      <li key={i}>
                        <div className="mut-head">
                          <span>{ACTION_LABEL[a.kind] ?? a.kind}</span>
                          <button type="button" className="icon-btn sm" onClick={() => copyText(m, "Change")} aria-label="Copy this change">
                            <Copy size={14} />
                          </button>
                        </div>
                        <pre className="mut mono">{m}</pre>
                      </li>
                    );
                  })}
                </ol>

                <h3 className="drawer-h">Anti-cheat</h3>
                <p className="drawer-p">
                  <b>{SEVERITY_LABEL[rule.anti_cheat_impact.severity] ?? rule.anti_cheat_impact.severity}</b>
                  {rule.anti_cheat_impact.affected.length > 0 && <> for {rule.anti_cheat_impact.affected.map((a) => ANTI_CHEAT_LABEL[a] ?? a).join(", ")}</>}. {rule.anti_cheat_impact.reason}
                </p>

                <h3 className="drawer-h">Rollback</h3>
                <p className="drawer-p">
                  {rule.reversible ? "Reversible. " : "Not reversible. "}
                  {rule.rollback_description}
                </p>

                <h3 className="drawer-h">Sources</h3>
                <ul className="sources">
                  {rule.evidence.map((e, i) => (
                    <li key={i}>
                      <span className="src-kind">{EVIDENCE_KIND_LABEL[e.kind] ?? e.kind}</span>
                      <span className="src-ref">{e.reference}</span>
                      <span className="src-sum">{e.summary}</span>
                      {e.sha256 && <span className="mono src-sha">sha256 {e.sha256}</span>}
                    </li>
                  ))}
                </ul>
              </Drawer.Content>
            )}
          </Drawer.Popup>
        </Drawer.Viewport>
      </Drawer.Portal>
    </Drawer.Root>
  );
}
