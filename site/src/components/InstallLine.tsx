import { Tabs } from "@base-ui/react/tabs";
import { Copy } from "@phosphor-icons/react";
import { useState } from "react";
import { copyText } from "../lib/copy";

export const INSTALL = [
  { id: "cargo", label: "cargo", cmd: "cargo install --path crates/stratum-cli", note: "From a clone of the repo. Builds stratum.exe for x86_64-pc-windows-msvc." },
  { id: "winget", label: "winget", cmd: "winget install Stratum.CLI", note: "Windows Package Manager (manifest queued for first public tag)." },
  { id: "portable", label: "portable", cmd: ".\\stratum.exe fingerprint --out fingerprint.json", note: "One 1.56 MiB file. No installer, no runtime, nothing resident." },
] as const;

export function InstallLine({ compact = false }: { compact?: boolean }) {
  const [tab, setTab] = useState<string>("cargo");
  const cur = INSTALL.find((i) => i.id === tab)!;
  if (compact) {
    const c = INSTALL[0];
    return (
      <div className="install is-compact">
        <div className="install-panel">
          <code className="install-cmd">
            <span aria-hidden className="install-prompt">
              &gt;
            </span>
            {c.cmd}
          </code>
          <button type="button" className="icon-btn" onClick={() => copyText(c.cmd)} aria-label="Copy install command">
            <Copy size={16} />
          </button>
        </div>
      </div>
    );
  }
  return (
    <Tabs.Root className="install" value={tab} onValueChange={(v) => setTab(String(v))}>
      <Tabs.List className="install-tabs" aria-label="Install method">
        {INSTALL.map((i) => (
          <Tabs.Tab key={i.id} value={i.id} className="install-tab">
            {i.label}
          </Tabs.Tab>
        ))}
        <Tabs.Indicator className="install-ind" />
      </Tabs.List>
      {INSTALL.map((i) => (
        <Tabs.Panel key={i.id} value={i.id} className="install-panel">
          <code className="install-cmd">
            <span aria-hidden className="install-prompt">
              &gt;
            </span>
            {i.cmd}
          </code>
          <button type="button" className="icon-btn" onClick={() => copyText(i.cmd)} aria-label={`Copy ${i.label} command`}>
            <Copy size={16} weight="regular" />
          </button>
        </Tabs.Panel>
      ))}
      <p className="install-note">{cur.note}</p>
    </Tabs.Root>
  );
}
