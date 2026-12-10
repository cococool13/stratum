import { Dialog } from "@base-ui/react/dialog";
import { Command } from "cmdk";
import { MagnifyingGlass } from "@phosphor-icons/react";
import { CLI_COMMANDS } from "../lib/cli";
import { copyText } from "../lib/copy";
import { CATEGORY_LABEL, MYTHS, mutationOf, RULES, tierOf, VERDICT_LABEL } from "../lib/data";
import { DIRECTIONS, DIRECTION_IDS, useDirection } from "../lib/direction";
import { SECTIONS } from "./Nav";
import { INSTALL } from "./InstallLine";

// Every query word must appear somewhere; titles and ids that start with the query rank first.
// cmdk's default fuzzy scorer matches scattered letters, so "useplatformclock" surfaced an unrelated GPU rule.
const filter = (value: string, search: string, keywords?: string[]) => {
  const hay = `${value} ${keywords?.join(" ") ?? ""}`.toLowerCase();
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.every((w) => hay.includes(w))) return 0;
  return value.toLowerCase().includes(search.toLowerCase().trim()) ? 1 : 0.5;
};

const go = (id: string) => document.getElementById(id)?.scrollIntoView({ behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth", block: "start" });

export function CommandPalette({ open, onOpenChange, onOpenRule }: { open: boolean; onOpenChange: (o: boolean) => void; onOpenRule: (id: string) => void }) {
  const { id: dir, set } = useDirection();
  const run = (f: () => void) => {
    onOpenChange(false);
    window.setTimeout(f, 10);
  };
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Backdrop className="k-backdrop" />
        <Dialog.Popup className="k-pop" aria-label="Search Stratum">
          <Dialog.Title className="sr-only">Search Stratum</Dialog.Title>
          <Command label="Search Stratum" loop filter={filter}>
            <div className="k-input">
              <MagnifyingGlass size={18} aria-hidden />
              <Command.Input placeholder={`Search ${RULES.length} rules, ${MYTHS.length} myths, commands, sections`} />
              <kbd>esc</kbd>
            </div>
            <Command.List className="k-list">
              <Command.Empty className="k-empty">Nothing matches. Try a rule id like usb.xhci or a key like useplatformclock.</Command.Empty>
              <Command.Group heading="Direction">
                {DIRECTION_IDS.map((d) => (
                  <Command.Item key={d} value={`direction ${DIRECTIONS[d].label}`} onSelect={() => run(() => set(d))}>
                    <span>Switch to {DIRECTIONS[d].label}</span>
                    {dir === d && <span className="k-meta">current</span>}
                  </Command.Item>
                ))}
              </Command.Group>
              <Command.Group heading="Sections">
                {SECTIONS.map((s) => (
                  <Command.Item key={s.id} value={`section ${s.label}`} onSelect={() => run(() => go(s.id))}>
                    {s.label}
                  </Command.Item>
                ))}
              </Command.Group>
              <Command.Group heading="Copy a command">
                {INSTALL.map((i) => (
                  <Command.Item key={i.id} value={`install ${i.label} ${i.cmd}`} onSelect={() => run(() => copyText(i.cmd))}>
                    <code>{i.cmd}</code>
                    <span className="k-meta">install</span>
                  </Command.Item>
                ))}
                {CLI_COMMANDS.map((c) => (
                  <Command.Item key={c.name} value={`cli ${c.name} ${c.example} ${c.purpose}`} onSelect={() => run(() => copyText(c.example))}>
                    <code>{c.example}</code>
                  </Command.Item>
                ))}
              </Command.Group>
              <Command.Group heading={`Rules (${RULES.length})`}>
                {RULES.map((r) => (
                  <Command.Item key={r.id} value={`rule ${r.id} ${r.title} ${CATEGORY_LABEL[r.category]}`} keywords={[r.summary, ...r.actions.map(mutationOf)]} onSelect={() => run(() => onOpenRule(r.id))}>
                    <span className="k-title">{r.title}</span>
                    <span className="k-meta">{tierOf(r.tier).label}</span>
                  </Command.Item>
                ))}
              </Command.Group>
              <Command.Group heading={`Debunked myths (${MYTHS.length})`}>
                {MYTHS.map((m) => (
                  <Command.Item
                    key={m.id}
                    value={`myth ${m.id} ${m.popular_claim} ${m.common_commands_or_keys.join(" ")}`}
                    onSelect={() =>
                      run(() => {
                        go(m.id);
                      })
                    }
                  >
                    <span className="k-title">{m.popular_claim}</span>
                    <span className="k-meta">{VERDICT_LABEL[m.verdict]}</span>
                  </Command.Item>
                ))}
              </Command.Group>
            </Command.List>
          </Command>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
