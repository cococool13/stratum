import { Collapsible } from "@base-ui/react/collapsible";
import { CaretDown, Copy } from "@phosphor-icons/react";
import { CLI_COMMANDS, ISO_DEEP, ISO_SAFE, TIER4_PLAN, UEFI_AUDIT, UEFI_PATCH, VHDX } from "../lib/cli";
import { copyText } from "../lib/copy";
import { RULES } from "../lib/data";
import { HoldToCopy } from "./HoldToCopy";
import { InstallLine } from "./InstallLine";

function Cmd({ text }: { text: string }) {
  return (
    <div className="cmd">
      <code>{text}</code>
      <button type="button" className="icon-btn" onClick={() => copyText(text)} aria-label="Copy command">
        <Copy size={16} />
      </button>
    </div>
  );
}

export function Docs() {
  const tier4 = RULES.filter((r) => r.tier === "tier4_extreme_red");
  return (
    <section id="docs" className="sec g-deep" aria-labelledby="docs-h">
      <div className="wrap">
        <div className="sec-head">
          <h2 id="docs-h" className="h2">
            Docs. <span className="dim">Install, the CLI, and the parts that touch firmware.</span>
          </h2>
        </div>

        <div className="docs">
          <nav className="docs-toc" aria-label="On this page">
            <a href="#install">Install</a>
            <a href="#cli">CLI reference</a>
            <a href="#iso">ISO and VHDX</a>
            <a href="#uefi">UEFI and SCEWIN</a>
            <a href="#tier4">Tier 4 safety</a>
          </nav>

          <div className="docs-body">
            <article id="install" className="doc">
              <h3 className="h3">Install</h3>
              <p>
                Stratum runs on Windows 11, x86_64. The CLI + TUI is one 2.27 MiB file with zero delay-loaded DLLs. The native Rust GUI is 4.85 MiB with embedded Gabarito and JetBrains Mono fonts and zero WebView2. Direct binaries and checksums are on{" "}
                <a href="https://github.com/cococool13/stratum/releases/latest" target="_blank" rel="noreferrer">
                  GitHub Releases ↗
                </a>
                .
              </p>
              <InstallLine />
              <p>Then fingerprint, probe and plan. Nothing is written until you run apply without --dry-run.</p>
              <Cmd text="stratum probe --live --duration 10 --out probe.json" />
              <Cmd text="stratum plan --probe probe.json --path new --max-tier 2" />
              <Cmd text="stratum watch" />
            </article>

            <article id="cli" className="doc">
              <h3 className="h3">CLI reference</h3>
              <p>Interactive terminals print guided tables in the active theme; piped commands and --json print strict JSON for automation.</p>
              <ul className="clirows">
                {CLI_COMMANDS.map((c) => (
                  <li key={c.name}>
                    <Collapsible.Root className="clirow">
                      <Collapsible.Trigger className="clirow-head">
                        <code className="clirow-name">{c.name}</code>
                        <span className="clirow-purpose">{c.purpose}</span>
                        <CaretDown size={14} className="clirow-caret" aria-hidden />
                      </Collapsible.Trigger>
                      <Collapsible.Panel className="clirow-panel">
                        <Cmd text={c.example} />
                        {c.flags && (
                          <p className="clirow-flags mono">
                            <span className="dim">flags</span> {c.flags}
                          </p>
                        )}
                      </Collapsible.Panel>
                    </Collapsible.Root>
                  </li>
                ))}
              </ul>
            </article>

            <article id="iso" className="doc">
              <h3 className="h3">ISO and VHDX</h3>
              <p>
                The ISO compiler starts from an official Microsoft image and writes a deterministic build plan plus autounattend.xml for Win11 Pro, Home, or IoT Enterprise LTSC 2024. The
                Servicing-Safe profile keeps cumulative updates working.
              </p>
              <Cmd text={ISO_SAFE} />
              <p>To try a build without risking the main install, boot it from a differencing VHDX on bare metal. No hypervisor, and rolling back means deleting the child disk.</p>
              <Cmd text={VHDX} />
            </article>

            <article id="uefi" className="doc">
              <h3 className="h3">UEFI and SCEWIN</h3>
              <p>
                Layer 1 is a read-only audit. Layer 2 edits AMI NVRAM through SCEWIN, after writing a SHA-256 backup, and removes amifldrv64.sys when it finishes. Layer 3 is a pre-boot guide for
                boards where HVCI or AMD CBS blocks direct writes.
              </p>
              <Cmd text={UEFI_AUDIT} />
              <Cmd text={UEFI_PATCH} />
            </article>

            <article id="tier4" className="doc doc-warn">
              <h3 className="h3">Tier 4 safety</h3>
              <p>
                {tier4.length} rules sit in Tier 4. Six edit UEFI NVRAM; one prunes the offline WIM and ends CBS servicing for that install. The solver will not plan any of them unless you pass the typed
                confirmation CONFIRM-TIER4, and the Deep-Strip ISO also needs --allow-cbs-breaking.
              </p>
              <ul className="t4list">
                {tier4.map((r) => (
                  <li key={r.id}>
                    <span>{r.title}</span>
                    <span className="mono dim">{r.id}</span>
                  </li>
                ))}
              </ul>
              <p>These commands are hold-to-copy so a stray click never puts them on your clipboard.</p>
              <div className="holds">
                <div>
                  <code className="hold-cmd">{TIER4_PLAN}</code>
                  <HoldToCopy text={TIER4_PLAN} label="Hold to copy the Tier 4 plan" />
                </div>
                <div>
                  <code className="hold-cmd">{ISO_DEEP}</code>
                  <HoldToCopy text={ISO_DEEP} label="Hold to copy the Deep-Strip build" />
                </div>
              </div>
            </article>
          </div>
        </div>
      </div>
    </section>
  );
}
