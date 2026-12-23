import { Component, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { api, isDemo, on } from "./api";
import { Icon } from "./icons";
import type { Alert, Config } from "./types";
import { Ctx, usePoll, type Tick } from "./ui";
import { Apps } from "./views/Apps";
import { Fuse } from "./views/Fuse";
import { Rules } from "./views/Rules";
import { Safety } from "./views/Safety";
import { Settings } from "./views/Settings";
import { Speed } from "./views/Speed";
import { Split } from "./views/Split";

const VIEWS: Record<string, [string, () => ReactNode]> = { fuse: ["Combine", Fuse], speed: ["Speed test", Speed], split: ["Split download", Split], apps: ["Apps", Apps], safety: ["Safety", Safety], rules: ["Rules", Rules], settings: ["Settings", Settings] };

class Net extends Component<{ children: ReactNode }, { bad?: Error }> {
  state: { bad?: Error } = {};
  static getDerivedStateFromError(bad: Error) { return { bad }; }
  componentDidCatch(e: Error) { api.broke(`${e.message}\n${e.stack ?? ""}`).catch(() => {}); }
  render() { return this.state.bad ? <div className="page"><div className="empty"><b>This page stopped working</b><p>{this.state.bad.message}. Combining your links goes on in the background.</p><button type="button" className="btn" onClick={() => this.setState({ bad: undefined })}>Open it again</button></div></div> : this.props.children; }
}

const dark = matchMedia("(prefers-color-scheme: dark)");
const paint = (t: Config["theme"]) => { document.documentElement.dataset.theme = t === "system" ? (dark.matches ? "dark" : "light") : t; };

export function App() {
  const q = new URLSearchParams(location.search);
  const [view, setView] = useState(q.get("view") ?? "fuse"), [arg, setArg] = useState(q.get("arg") ?? "");
  const [config, setConfig] = useState<Config>(), [os, setOs] = useState("windows"), [toast, setToast] = useState<{ text: string; bad: boolean; n: number }>();
  const [status, again] = usePoll(api.status, 1000);
  const past = useRef<Tick[]>([]);
  if (status && past.current.at(-1)?.t !== status.at) {
    if (isDemo && !past.current.length) for (let i = 120; i > 0; i--) past.current.push({ t: i, tx: 0, rx: Object.fromEntries(status.links.map((l, k) => [l.id, l.capacity * (0.62 + 0.22 * Math.sin(i / (6 + k * 3)) + 0.12 * Math.sin(i / 2.3 + k))])) });
    past.current = [...past.current.slice(-150), { t: status.at, rx: Object.fromEntries(status.links.map((l) => [l.id, l.rxRate])), tx: 0 }];
  }
  const say = useCallback((text: string, bad = false) => setToast({ text, bad, n: Date.now() }), []);
  useEffect(() => { api.config().then((c) => { paint(c.theme); setConfig(c); }); api.about().then((a) => setOs(a.os)); }, []);
  useEffect(() => { const f = () => config && paint(config.theme); f(); dark.addEventListener("change", f); return () => dark.removeEventListener("change", f); }, [config?.theme]);
  useEffect(() => { const a = on("fused", again), b = on<Alert>("alert", (x) => x.level !== "info" && say(x.title)); return () => { a(); b(); }; }, [again, say]);
  useEffect(() => { if (!toast) return; const t = setTimeout(() => setToast(undefined), toast.bad ? 9000 : 4500); return () => clearTimeout(t); }, [toast]);
  useEffect(() => { const f = (e: KeyboardEvent) => { const v = Object.keys(VIEWS)[+e.key - 1]; if ((e.ctrlKey || e.metaKey) && v) { e.preventDefault(); setView(v); } }; addEventListener("keydown", f); return () => removeEventListener("keydown", f); }, []);
  if (!status || !config) return <div className="wait">Looking for your connections</div>;
  const save = async (change: Partial<Config>) => { const next = { ...config, ...change }; setConfig(next); try { await api.setConfig(next); again(); } catch (e) { say(String(e), true); setConfig(config); } };
  const open = (v: string, a = "") => { setArg(a); setView(v); };
  const View = VIEWS[view]?.[1] ?? Fuse;
  return (
    <Ctx.Provider value={{ status, config, os, past: past.current, save, say, open, arg }}>
      <nav aria-label="Main">
        <div className="brand"><svg viewBox="0 0 34 22" aria-hidden="true"><path d="M1 4.500C11 4.500 13 17.500 23 17.500S31 11 33 11" stroke="var(--c1)" /><path d="M1 17.500C11 17.500 13 4.500 23 4.500S31 11 33 11" stroke="var(--c0)" /></svg>LaneFuse</div>
        {Object.entries(VIEWS).map(([k, [t]]) => <button type="button" key={k} aria-current={view === k ? "page" : undefined} onClick={() => open(k)}><Icon name={k} />{t}{k === "safety" && status.unseen > 0 && <em>{status.unseen}</em>}{k === "split" && status.downloads > 0 && <em>{status.downloads}</em>}</button>)}
        <p className={status.fused ? "live" : ""}>{isDemo ? "Sample data" : status.fused ? "Links combined" : "Links not combined"}</p>
      </nav>
      <main key={view}><Net><View /></Net></main>
      {toast && <div className={`toast ${toast.bad ? "bad" : ""}`} role="status" key={toast.n}><Icon name={toast.bad ? "warn" : "ok"} />{toast.text}<button type="button" className="plain" aria-label="Close" onClick={() => setToast(undefined)}><Icon name="close" size={15} /></button></div>}
    </Ctx.Provider>
  );
}
