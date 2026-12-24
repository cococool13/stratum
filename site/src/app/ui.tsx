import { Collapsible } from "@base-ui/react/collapsible";
import { Select } from "@base-ui/react/select";
import { Switch as BaseSwitch } from "@base-ui/react/switch";
import type { ComponentProps, ReactNode } from "react";
import { ask, make, useStratum, type Line, type Row } from "./link";

export const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** "AMD Ryzen 7 9800X3D 8-Core Processor" → "Ryzen 7 9800X3D" */
export const short = (name: string) =>
  name.replace(/\((R|TM)\)|\b(AMD|NVIDIA|GeForce|Intel|Radeon(?= RX)|Processor|CPU|\d+-Core)\b|@.*$/gi, "").replace(/\s+/g, " ").trim();

export function Button({ kind = "main", ...rest }: ComponentProps<"button"> & { kind?: "main" | "plain" | "text" }) {
  return <button type="button" {...rest} className={`btn ${kind}`} />;
}

export function Switch({ on, label, disabled, onChange }: { on: boolean; label: string; disabled?: boolean; onChange: (on: boolean) => void }) {
  return (
    <BaseSwitch.Root className="switch" checked={on} disabled={disabled} aria-label={label} onCheckedChange={onChange}>
      <BaseSwitch.Thumb className="thumb" />
    </BaseSwitch.Root>
  );
}

export function Pick({ label, value, options, onChange }: { label: string; value: string; options: { value: string; label: string }[]; onChange: (v: string) => void }) {
  return (
    <Select.Root items={options} value={value} onValueChange={(v) => v !== null && onChange(v)}>
      <Select.Trigger className="pick" aria-label={label}>
        <Select.Value />
        <Chevron />
      </Select.Trigger>
      <Select.Portal>
        <Select.Positioner sideOffset={6} align="end" alignItemWithTrigger={false} className="pop">
          <Select.Popup className="menu">
            {options.map((o) => (
              <Select.Item key={o.value} value={o.value} className="item">
                <Select.ItemText>{o.label}</Select.ItemText>
                <Select.ItemIndicator>
                  <Tick />
                </Select.ItemIndicator>
              </Select.Item>
            ))}
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
}

export const Chevron = () => (
  <svg className="chevron" viewBox="0 0 12 12" width="12" height="12" aria-hidden>
    <path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);
export const Tick = () => (
  <svg className="tick" viewBox="0 0 16 16" width="16" height="16" aria-hidden>
    <path d="m3 8.5 3.4 3.4L13 4.8" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" pathLength="1" />
  </svg>
);

/** Something that opens in place. */
export function Fold({ head, side, children, open, onOpen }: { head: ReactNode; side?: ReactNode; children: ReactNode; open?: boolean; onOpen?: (open: boolean) => void }) {
  return (
    <Collapsible.Root className="fold" open={open} onOpenChange={onOpen}>
      <div className="head">
        <Collapsible.Trigger className="open">
          <Chevron />
          <span>{head}</span>
        </Collapsible.Trigger>
        {side}
      </div>
      <Collapsible.Panel className="panel">
        <div className="inside">{children}</div>
      </Collapsible.Panel>
    </Collapsible.Root>
  );
}

/** Opens a page in the person's own browser. */
export function Out({ to, children }: { to: string; children: ReactNode }) {
  return (
    <a
      href={to}
      onClick={(e) => {
        e.preventDefault();
        ask({ do: "open", url: to });
      }}
    >
      {children}
    </a>
  );
}

export function Progress({ text, at }: { text: string; at: number | null }) {
  return (
    <div className="progress" role="status">
      <div className="bar" data-loose={at === null || undefined}>
        <i style={at === null ? undefined : { transform: `scaleX(${at})` }} />
      </div>
      <p>{text || "Starting"}</p>
    </div>
  );
}

export const Wrong = ({ children }: { children?: ReactNode }) => (children ? <p className="wrong" role="alert">{children}.</p> : null);

export function Lines({ lines }: { lines: Line[] }) {
  const most = 6;
  return (
    <dl className="lines">
      {lines.slice(0, most).map(([setting, from, to]) => (
        <div key={setting}>
          <dt>{setting}</dt>
          <dd>
            <span>{from}</span> → <b>{to}</b>
          </dd>
        </div>
      ))}
      {lines.length > most && <div>and {lines.length - most} more</div>}
    </dl>
  );
}

const day = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "long" });

/** Why, what it costs, the exact setting, and who says so. */
export function Explain({ row }: { row: Row }) {
  const s = useStratum();
  const testing = s.busy.test;
  const tested = s.got.test?.rule === row.id ? s.got.test : undefined;
  return (
    <>
      <p>{row.why}</p>
      {row.cost && <p className="cost">{row.cost}</p>}
      {row.blocked && <p className="soft">{row.blocked}.</p>}
      {row.lines.length > 0 && <Lines lines={row.lines} />}
      <p className="notes">
        <span>{row.notes[0]}</span>
        {row.source ? <Out to={row.source}>{row.notes[1]}</Out> : <span>{row.notes[1]}</span>}
        {row.at && <span>Changed on {day.format(new Date(row.at))}</span>}
      </p>
      {row.takes === "now" && row.state === "off" && !testing && (
        <Button kind="plain" disabled={!!s.busy.change} onClick={() => ask({ do: "test", rule: row.id })}>
          Test if it helps
        </Button>
      )}
      {testing && s.testing === row.id && (
        <div className="live">
          <Progress {...testing} />
          <Button kind="plain" onClick={() => ask({ do: "stop" })}>Stop</Button>
        </div>
      )}
      {tested && !testing && (
        <p className="result" role="status">
          <b>{tested.says}</b> Off: {tested.off.toFixed(1)}. On: {tested.on.toFixed(1)} {tested.unit}.
          {!tested.game && " No game was open, so this measured Windows itself. Open a game first for a better answer."}
        </p>
      )}
    </>
  );
}
const WORDS = { trade_off: "Trade-off", security: "Less secure" } as const;

/** A change with its switch. Flipping it is instant, and flipping it back is the undo. */
export function Change({ row }: { row: Row }) {
  const s = useStratum();
  const flips = row.state === "on" || row.state === "off";
  const busy = !!s.busy.change || !!s.busy.test;
  const why = s.failed[row.id];
  return (
    <>
      <Fold
        head={row.title}
        side={
          <>
            {row.risk !== "safe" && row.state !== "no" && <span className="word">{WORDS[row.risk]}</span>}
            {row.back && <span className="word warn">Changed back</span>}
            {flips && <Switch on={row.state === "on"} label={row.title} disabled={busy} onChange={(on) => make([row], on)} />}
            {row.state === "already" && <span className="word">Already set</span>}
          </>
        }
      >
        <Explain row={row} />
      </Fold>
      <Wrong>{why}</Wrong>
    </>
  );
}
