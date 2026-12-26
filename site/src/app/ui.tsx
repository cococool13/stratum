import { render, type ComponentChildren, type ComponentProps } from "preact";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "preact/hooks";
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
    <button
      type="button"
      role="switch"
      className="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      data-checked={on || undefined}
      data-disabled={disabled || undefined}
      onClick={() => !disabled && onChange(!on)}
    >
      <span className="thumb" data-checked={on || undefined} />
    </button>
  );
}

/** Keeps option `idx` visible inside `menu` without scrolling any ancestor container. */
function revealOption(menu: HTMLElement | null, idx: number) {
  const item = menu?.children[idx] as HTMLElement | undefined;
  if (!menu || !item) return;
  const top = item.offsetTop;
  const bottom = top + item.offsetHeight;
  if (top < menu.scrollTop) menu.scrollTop = top;
  else if (bottom > menu.scrollTop + menu.clientHeight) menu.scrollTop = bottom - menu.clientHeight;
}

/** Zero-dependency WAI-ARIA listbox select rendered into a body portal so overflow containers never clip it. */
export function Pick({ label, value, options, onChange }: { label: string; value: string; options: { value: string; label: string }[]; onChange: (v: string) => void }) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [navSeq, setNavSeq] = useState(0);
  const [entered, setEntered] = useState(false);
  const btnRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const portalRef = useRef<HTMLDivElement | null>(null);
  const latestRef = useRef({ options, value, onChange, active });
  latestRef.current = { options, value, onChange, active };
  const listId = useId();
  const current = options.find((o) => o.value === value)?.label ?? value;

  const openMenu = (startIdx?: number) => {
    const idx = startIdx ?? Math.max(0, options.findIndex((o) => o.value === value));
    setActive(idx);
    setNavSeq((n) => n + 1);
    setEntered(false);
    setOpen(true);
  };

  const closeMenu = (restoreFocus = false) => {
    setOpen(false);
    setEntered(false);
    if (restoreFocus) btnRef.current?.focus();
  };

  const choose = (val: string) => {
    closeMenu(true);
    const { value: cur, onChange: emit } = latestRef.current;
    if (val !== cur) emit(val);
  };

  const positionPortal = (portal: HTMLDivElement) => {
    const btn = btnRef.current;
    if (!btn) return false;
    const r = btn.getBoundingClientRect();
    if (r.bottom < 0 || r.top > window.innerHeight || r.right < 0 || r.left > window.innerWidth) {
      closeMenu(false);
      return false;
    }
    const gap = 6;
    const pad = 8;
    const below = window.innerHeight - r.bottom - gap - pad;
    const above = r.top - gap - pad;
    const up = below < 200 && above > below;
    const menuW = menuRef.current?.getBoundingClientRect().width || Math.max(r.width, 160);
    // Align to trigger's right edge when space allows, but always clamp inside [pad, innerWidth - menuW - pad].
    const maxLeft = Math.max(pad, window.innerWidth - menuW - pad);
    const left = Math.max(pad, Math.min(r.right - menuW, maxLeft));
    portal.style.left = `${left}px`;
    portal.style.right = "";
    const alignX = left + menuW / 2 > r.left + r.width / 2 ? "left" : "right";
    if (up) {
      portal.style.top = "";
      portal.style.bottom = `${window.innerHeight - r.top + gap}px`;
      portal.style.setProperty("--available-height", `${Math.max(120, above)}px`);
      portal.style.setProperty("--transform-origin", `bottom ${alignX}`);
    } else {
      portal.style.bottom = "";
      portal.style.top = `${r.bottom + gap}px`;
      portal.style.setProperty("--available-height", `${Math.max(120, below)}px`);
      portal.style.setProperty("--transform-origin", `top ${alignX}`);
    }
    return true;
  };

  useLayoutEffect(() => {
    if (!open) return;
    const portal = document.createElement("div");
    portal.className = "pop";
    document.body.appendChild(portal);
    portalRef.current = portal;

    const raf = requestAnimationFrame(() => setEntered(true));

    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (target && (portal.contains(target) || btnRef.current?.contains(target))) return;
      closeMenu(false);
    };
    const onScroll = (e: Event) => {
      if (e.target instanceof Node && portal.contains(e.target)) return;
      positionPortal(portal);
    };
    const onResize = () => positionPortal(portal);
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        closeMenu(true);
        return;
      }
      if (e.key === "Tab") {
        closeMenu(false);
        return;
      }
      const { options: opts, active: curActive } = latestRef.current;
      if (!opts.length) return;
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setActive((curActive + 1) % opts.length);
        setNavSeq((n) => n + 1);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setActive((curActive - 1 + opts.length) % opts.length);
        setNavSeq((n) => n + 1);
      } else if (e.key === "Home") {
        e.preventDefault();
        setActive(0);
        setNavSeq((n) => n + 1);
      } else if (e.key === "End") {
        e.preventDefault();
        setActive(opts.length - 1);
        setNavSeq((n) => n + 1);
      } else if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        const picked = opts[curActive];
        if (picked) choose(picked.value);
      }
    };

    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("resize", onResize);
    window.addEventListener("scroll", onScroll, true);

    return () => {
      cancelAnimationFrame(raf);
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("scroll", onScroll, true);
      render(null, portal);
      portal.remove();
      portalRef.current = null;
    };
  }, [open]);

  useLayoutEffect(() => {
    const portal = portalRef.current;
    if (!open || !portal) return;
    render(
      <div
        ref={menuRef}
        id={listId}
        role="listbox"
        aria-label={label}
        className="menu"
        data-starting-style={!entered || undefined}
      >
        {options.map((o, i) => {
          const selected = o.value === value;
          return (
            <div
              key={o.value}
              id={`${listId}-${i}`}
              role="option"
              aria-selected={selected}
              className="item"
              data-highlighted={i === active || undefined}
              onPointerMove={() => i !== active && setActive(i)}
              onClick={() => choose(o.value)}
            >
              <span>{o.label}</span>
              {selected && <Tick />}
            </div>
          );
        })}
      </div>,
      portal,
    );
    positionPortal(portal);
  }, [open, entered, active, value, options, label, listId]);

  // Only adjust menu scrollTop on open or keyboard navigation — never on pointer hover or parent re-renders.
  useLayoutEffect(() => {
    if (open) revealOption(menuRef.current, latestRef.current.active);
  }, [open, navSeq]);

  return (
    <button
      ref={btnRef}
      type="button"
      className="pick"
      aria-label={label}
      aria-haspopup="listbox"
      aria-expanded={open}
      aria-controls={open ? listId : undefined}
      aria-activedescendant={open && options[active] ? `${listId}-${active}` : undefined}
      onClick={() => (open ? closeMenu(true) : openMenu())}
      onKeyDown={(e) => {
        if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
          e.preventDefault();
          openMenu();
        }
      }}
    >
      <span>{current}</span>
      <Chevron />
    </button>
  );
}

export const Chevron = () => (
  <svg className="chevron" viewBox="0 0 12 12" width="12" height="12" aria-hidden>
    <path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);
export const Tick = () => (
  <svg className="tick" viewBox="0 0 16 16" width="16" height="16" aria-hidden>
    <path d="m3 8.5 3.4 3.4L13 4.8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" pathLength="1" />
  </svg>
);

const reducedMotion = () => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Something that opens in place. Children stay unmounted while closed so 84 rows create zero hidden DOM. */
export function Fold({ head, side, children, open, onOpen }: { head: ComponentChildren; side?: ComponentChildren; children: ComponentChildren; open?: boolean; onOpen?: (open: boolean) => void }) {
  const [innerOpen, setInnerOpen] = useState(false);
  const isOpen = open ?? innerOpen;
  const [phase, setPhase] = useState<"closed" | "opening" | "expanding" | "open" | "closing">(isOpen ? "open" : "closed");
  const panelRef = useRef<HTMLDivElement>(null);
  const panelId = useId();

  const toggle = () => {
    const next = !isOpen;
    if (open === undefined) setInnerOpen((o) => !o);
    onOpen?.(next);
  };

  useLayoutEffect(() => {
    if (isOpen) {
      if (reducedMotion()) {
        setPhase("open");
      } else {
        setPhase((p) => {
          if (p === "open" || p === "expanding") return p;
          if (p === "closing") {
            const el = panelRef.current;
            if (el) el.style.setProperty("--collapsible-panel-height", `${el.scrollHeight}px`);
            return "expanding";
          }
          return "opening";
        });
      }
    } else if (phase !== "closed") {
      const el = panelRef.current;
      const curH = el ? el.getBoundingClientRect().height : 0;
      if (reducedMotion() || phase === "opening" || curH <= 0.5) {
        setPhase("closed");
      } else {
        if (el) {
          el.style.setProperty("--collapsible-panel-height", `${curH}px`);
          el.style.height = "";
          void el.offsetHeight;
        }
        setPhase("closing");
      }
    }
  }, [isOpen]);

  useLayoutEffect(() => {
    const el = panelRef.current;
    if (!el || phase !== "opening") return;
    const h = el.scrollHeight;
    if (h <= 0) {
      setPhase("open");
      return;
    }
    el.style.setProperty("--collapsible-panel-height", `${h}px`);
    const raf = requestAnimationFrame(() => setPhase("expanding"));
    return () => cancelAnimationFrame(raf);
  }, [phase]);

  // Safety net: if a transition is cancelled or suppressed by a hidden ancestor, settle cleanly.
  useEffect(() => {
    if (phase !== "expanding" && phase !== "closing") return;
    const timer = setTimeout(() => {
      setPhase((p) => (p === "expanding" ? "open" : p === "closing" ? "closed" : p));
    }, 450);
    return () => clearTimeout(timer);
  }, [phase]);

  const finishTransition = (e: TransitionEvent) => {
    if (e.target !== e.currentTarget || e.propertyName !== "height") return;
    if (phase === "expanding" && isOpen) setPhase("open");
    else if (phase === "closing" && !isOpen) setPhase("closed");
  };

  const mounted = isOpen || phase !== "closed";
  return (
    <div className="fold">
      <div className="head">
        <button
          type="button"
          className="open"
          aria-expanded={isOpen}
          aria-controls={panelId}
          data-panel-open={isOpen || undefined}
          onClick={toggle}
        >
          <Chevron />
          <span>{head}</span>
        </button>
        {side}
      </div>
      {mounted && (
        <div
          ref={panelRef}
          id={panelId}
          className="panel"
          style={phase === "open" ? { height: "auto" } : undefined}
          data-starting-style={phase === "opening" || phase === "closed" ? true : undefined}
          data-ending-style={phase === "closing" || undefined}
          onTransitionEnd={finishTransition}
          onTransitionCancel={finishTransition}
        >
          <div className="inside">{children}</div>
        </div>
      )}
    </div>
  );
}

/** Opens a page in the person's own browser. */
export function Out({ to, children }: { to: string; children: ComponentChildren }) {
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

export const Wrong = ({ children }: { children?: ComponentChildren }) => (children ? <p className="wrong" role="alert">{children}.</p> : null);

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
  const busy = useStratum((s) => !!s.busy.change || !!s.busy.test);
  const why = useStratum((s) => s.failed[row.id]);
  const flips = row.state === "on" || row.state === "off";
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
