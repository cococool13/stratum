import { Tabs } from "@base-ui/react/tabs";
import { Copy } from "@phosphor-icons/react";
import { useState } from "react";
import { copyText } from "../lib/copy";

export const INSTALL = [
  { id: "powershell", label: "PowerShell", cmd: "irm https://stratum-os.pages.dev/install.ps1 | iex", note: "Downloads v0.1.1 from GitHub, verifies SHA-256, and installs stratum.exe + stratum-gui.exe into %LOCALAPPDATA%\\Stratum\\bin." },
  { id: "cargo", label: "cargo", cmd: "cargo install --git https://github.com/cococool13/stratum stratum-cli", note: "Builds stratum.exe directly from the public Rust repository." },
  { id: "portable", label: "portable", cmd: ".\\stratum.exe plan --path new --max-tier 2", note: "Zero installer, zero WebView2, nothing resident. Auto-fingerprints live hardware." },
] as const;

export function InstallLine({ compact = false }: { compact?: boolean }) {
  const [tab, setTab] = useState<string>("powershell");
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
