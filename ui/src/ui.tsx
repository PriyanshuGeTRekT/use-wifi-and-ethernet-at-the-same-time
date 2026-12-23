import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "./icons";
import type { Config, Link, Status, Trust, Verdict } from "./types";

export interface Tick { t: number; rx: Record<string, number>; tx: number }
export interface Shared {
  status: Status; config: Config; os: string; past: Tick[];
  save: (change: Partial<Config>) => Promise<void>;
  say: (text: string, bad?: boolean) => void;
  open: (view: string, arg?: string) => void;
  arg: string;
}
export const Ctx = createContext<Shared>(null!);
export const useApp = () => useContext(Ctx);

/** Calls `f` now and then every `ms`, one call at a time, and not while the window is hidden. */
export function usePoll<T>(f: () => Promise<T>, ms: number, deps: unknown[] = []): [T | undefined, () => void] {
  const [v, set] = useState<T>();
  const again = useRef(() => {});
  useEffect(() => {
    let live = true, timer = 0, busy = false;
    const go = async () => {
      clearTimeout(timer);
      if (busy) return;
      busy = true;
      if (!document.hidden) try { const r = await f(); if (live) set(() => r); } catch (e) { console.error(e); }
      busy = false;
      if (live) timer = window.setTimeout(go, ms);
    };
    again.current = go;
    go();
    document.addEventListener("visibilitychange", go);
    return () => { live = false; clearTimeout(timer); document.removeEventListener("visibilitychange", go); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  return [v, useCallback(() => again.current(), [])];
}

// A link keeps its colour for good, also when others come and go.
const SLOTS = "lanefuse-colours";
let slots: string[] = JSON.parse(localStorage.getItem(SLOTS) ?? "[]");
export const slot = (id: string) => {
  let i = slots.indexOf(id);
  if (i < 0) { i = slots.push(id) - 1; localStorage.setItem(SLOTS, JSON.stringify(slots)); }
  return i % 6;
};
export const colour = (id: string) => `var(--c${slot(id)})`;
export const Dot = ({ id }: { id: string }) => <i className="dot" style={{ background: colour(id) }} />;

export const Toggle = ({ on, set, label, off }: { on: boolean; set: (v: boolean) => void; label: string; off?: boolean }) => (
  <button type="button" className="toggle" role="switch" aria-checked={on} aria-label={label} disabled={off} onClick={() => set(!on)}><i /></button>
);
export function Choice<T extends string>({ value, set, items, label }: { value: T; set: (v: T) => void; items: [T, string][]; label: string }) {
  return <div className="choice" role="radiogroup" aria-label={label}>{items.map(([v, t]) => <button type="button" role="radio" aria-checked={v === value} key={v} onClick={() => set(v)}>{t}</button>)}</div>;
}
export const Head = ({ title, sub, children }: { title: string; sub?: ReactNode; children?: ReactNode }) => (
  <header className="head"><div><h1>{title}</h1>{sub && <p>{sub}</p>}</div>{children && <div className="acts">{children}</div>}</header>
);
export const Empty = ({ title, children }: { title: string; children: ReactNode }) => <div className="empty"><b>{title}</b><p>{children}</p></div>;

const T: Record<Trust, [string, string]> = { signed: ["ok", "Signed"], unsigned: ["note", "Not signed"], unknown: ["unknown", "No signature info"] };
export const TrustMark = ({ trust, odd }: { trust: Trust; odd: boolean }) => {
  const [icon, text] = odd && trust === "unsigned" ? ["warn", "Not signed, odd folder"] : T[trust];
  return <span className={`mark ${icon}`}><Icon name={icon} size={15} />{text}</span>;
};
export const VERDICT: Record<Verdict, [string, string]> = { good: ["ok", "Fine"], unknown: ["unknown", "Not checked"], note: ["note", "Worth knowing"], warn: ["warn", "Look at this"], danger: ["danger", "Act on this"] };

/** The programs' own icons, or their first letter. */
export const Face = ({ icon, name, size = 28 }: { icon: string; name: string; size?: number }) =>
  icon ? <img className="face" src={icon} width={size} height={size} alt="" /> : <span className="face blank" style={{ width: size, height: size, fontSize: size * 0.48 }}>{(name[0] ?? "?").toUpperCase()}</span>;

export function Menu({ button, items }: { button: ReactNode; items: { text: string; act: () => void; id?: string }[] }) {
  const [open, set] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const shut = (e: Event) => { if (e instanceof KeyboardEvent ? e.key === "Escape" : !box.current?.contains(e.target as Node)) set(false); };
    addEventListener("pointerdown", shut); addEventListener("keydown", shut);
    return () => { removeEventListener("pointerdown", shut); removeEventListener("keydown", shut); };
  }, [open]);
  return (
    <div className="menu" ref={box}>
      <button type="button" className="btn" aria-haspopup="menu" aria-expanded={open} onClick={() => set(!open)}>{button}</button>
      {open && <div role="menu">{items.map((i) => <button type="button" role="menuitem" key={i.text} onClick={() => { set(false); i.act(); }}>{i.id && <Dot id={i.id} />}{i.text}</button>)}</div>}
    </div>
  );
}
export const usable = (s: Status): Link[] => s.links.filter((l) => l.prefs.enabled && l.up && !l.capped);
