import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { Braid, laneY, plainPath, rgb, type Scene } from "../braid";
import { Bands, Pings } from "../charts";
import { bytes, country, mbps, span, speed } from "../fmt";
import { Icon } from "../icons";
import type { Link, LinkPrefs, Mode } from "../types";
import { Choice, colour, slot, Toggle, usable, useApp } from "../ui";

const MODES: [Mode, string][] = [["fastest", "Fastest"], ["even", "Take turns"], ["lowLatency", "Quickest reply"], ["failover", "Backup only"]];
const ABOUT: Record<Mode, string> = {
  fastest: "New connections go to the link with the most room.",
  even: "New connections go to each link in turn.",
  lowLatency: "Always the link that answers quickest. Good for calls and games.",
  failover: "Stay on your main link and switch only when it fails.",
};

function Hero() {
  const { status: s, config, say } = useApp();
  const canvas = useRef<HTMLCanvasElement>(null), braid = useRef<Braid>(null);
  const [busy, setBusy] = useState(false), [flat, setFlat] = useState(false);
  const links = s.links.slice(0, 6), live = usable(s);
  const light = document.documentElement.dataset.theme === "light";
  const now = links.reduce((n, l) => n + l.rxRate, 0), up = links.reduce((n, l) => n + l.txRate, 0);
  const css = getComputedStyle(document.documentElement);
  const scene: Scene = {
    fused: s.fused, light,
    strands: links.map((l) => ({
      color: rgb(css.getPropertyValue(`--c${slot(l.id)}`).trim() || "#3D8BFF"), main: l.isDefault, alive: live.includes(l) ? 1 : 0,
      share: now > 20_000 ? l.rxRate / now : 1 / links.length, load: Math.min(1, Math.sqrt(l.rxRate / Math.max(l.capacity, 2_500_000))),
    })),
  };
  if (braid.current) braid.current.scene = scene;
  // The picture lives as long as the view; new numbers are handed over above.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => { const b = new Braid(canvas.current!, scene, setFlat); braid.current = b; return () => b.stop(); }, []);
  const flip = async () => { setBusy(true); try { await api.fuse(!s.fused); } catch (e) { say(String(e), true); } setBusy(false); };
  const [big, unit] = speed(now), [ub, uu] = speed(up);
  return (
    <section className={`hero ${s.fused ? "on" : ""}`}>
      <canvas ref={canvas} hidden={flat} />
      {flat && <svg className="flat" viewBox="0 0 1000 1000" preserveAspectRatio="none" aria-hidden="true">
        {links.map((l, i) => {
          const d = plainPath(i, links.length, l.isDefault, s.fused), wide = 5 + 11 * Math.sqrt(scene.strands[i].share);
          return <g key={l.id} stroke={colour(l.id)} opacity={live.includes(l) ? 1 : 0.35}><path d={d} strokeWidth={wide * 2} opacity=".2" /><path d={d} strokeWidth={wide} /></g>;
        })}
      </svg>}
      <ul className="lanes">
        {links.map((l, i) => {
          const [v, u] = speed(l.rxRate), out = !live.includes(l);
          return <li key={l.id} style={{ top: `${laneY(i, links.length) * 100}%`, "--c": colour(l.id) } as React.CSSProperties} className={out ? "out" : ""}>
            <b><Icon name={l.kind} size={17} />{l.name}</b>
            <span>{out ? (l.capped ? "Data limit reached" : l.prefs.enabled ? "No internet" : "Switched off") : <><strong>{v}</strong> {u}{l.ping !== null && <em>{Math.round(l.ping)} ms</em>}</>}</span>
          </li>;
        })}
      </ul>
      <button type="button" className="splice" aria-pressed={s.fused} disabled={busy} onClick={flip}><Icon name="power" size={30} /><span>{busy ? "Wait" : s.fused ? "On" : "Turn on"}</span></button>
      <div className="total">
        <p>{s.fused ? (live.length > 1 ? `${live.length} links as one` : "Only 1 link available") : "Now, on your main link"}</p>
        <b className="figure">{big}<small>{unit}</small></b>
      </div>
      <div className="total low">
        <p><Icon name="up" size={14} />{ub} {uu} up{s.fused && <> · on for {span((Date.now() - s.since) / 1000)}</>}</p>
      </div>
      {s.fused && !s.proxyOn && Date.now() - s.since > 8000 && <p className="strip note"><Icon name="note" />Only apps you point at 127.0.0.1:{s.port} use it. {config.systemProxy ? "LaneFuse can't set the proxy on this desktop by itself, so enter it in your system's network settings." : "You turned off the system proxy in Settings."}</p>}
    </section>
  );
}

function LinkRow({ l }: { l: Link }) {
  const { config, save, status } = useApp();
  const [edit, setEdit] = useState(false);
  const p = l.prefs, set = (c: Partial<LinkPrefs>) => save({ links: { ...config.links, [l.id]: { ...p, ...c } } });
  const last = p.enabled && usable(status).length === 1 && usable(status)[0].id === l.id;
  const total = status.links.reduce((n, x) => n + x.fusedRx + x.fusedTx, 0);
  return (
    <>
      <tr className={p.enabled ? "" : "off"}>
        <td><div className="who"><i className="fibre" style={{ background: colour(l.id) }} /><div><b>{l.name}</b><small>{l.public ? `${l.public.isp || "Unknown provider"}${l.public.country ? `, ${country(l.public.country)}` : ""}` : l.detail}</small></div></div></td>
        <td><Pings v={l.pings} /><small>{l.up && l.ping !== null ? `${Math.round(l.ping)} ms, ±${l.jitter.toFixed(1)}${l.loss >= 1 ? `, ${Math.round(l.loss)}% lost` : ""}` : "no answer"}</small></td>
        <td className="num"><b>{mbps((l.rxRate * 8) / 1e6)}</b><small>{l.capacity ? `up to ${mbps((l.capacity * 8) / 1e6)}` : "not measured yet"}</small></td>
        <td className="num"><b>{bytes(l.fusedRx + l.fusedTx)}</b><small>{total ? `${Math.round(((l.fusedRx + l.fusedTx) / total) * 100)}% of the work` : "through LaneFuse"}</small></td>
        <td className="cap">
          <button type="button" className="plain" onClick={() => setEdit(!edit)} aria-expanded={edit}>
            <span><b>{bytes(l.used)}</b> {p.capBytes ? `of ${bytes(p.capBytes)}` : ""} this {p.capPeriod}</span>
            {p.capBytes > 0 ? <i className={`meter ${l.capped ? "full" : ""}`}><i style={{ width: `${Math.min(100, (l.used / p.capBytes) * 100)}%`, background: colour(l.id) }} /></i> : <small>Set a data limit</small>}
          </button>
        </td>
        <td><Choice label={`When to use ${l.name}`} value={p.role} set={(role) => set({ role })} items={[["always", "Always"], ["backup", "Backup"]]} /></td>
        <td><Toggle on={p.enabled} set={(enabled) => set({ enabled })} label={`Use ${l.name}`} off={last} /></td>
      </tr>
      {edit && <tr className="edit"><td colSpan={7}><form onSubmit={(e) => { e.preventDefault(); const f = new FormData(e.currentTarget); set({ capBytes: Math.max(0, Number(f.get("gb")) || 0) * 1e9, capPeriod: f.get("per") as "day" }); setEdit(false); }}>
        <label>Stop using {l.name} after <input name="gb" type="number" min="0" step="0.1" defaultValue={p.capBytes ? p.capBytes / 1e9 : ""} placeholder="0" autoFocus /> GB per <select name="per" defaultValue={p.capPeriod}><option>month</option><option>day</option></select></label>
        <button className="btn main">Save limit</button><button type="button" className="btn" onClick={() => { set({ capBytes: 0 }); setEdit(false); }}>No limit</button></form></td></tr>}
    </>
  );
}

export function Fuse() {
  const { status: s, config, save, past, open } = useApp();
  const twins = s.sharedLine[0]?.map((id) => s.links.find((l) => l.id === id)?.name).filter(Boolean);
  return (
    <div className="fuseview">
      <Hero />
      <div className="page">
        {!s.links.length && <p className="strip warn"><Icon name="warn" />No internet connection found. Plug in a cable, join a Wi-Fi network or connect a phone over USB.</p>}
        {s.links.length === 1 && <p className="strip note"><Icon name="note" /><span><b>You have one link: {s.links[0].name}.</b> Add a second one to combine them: join a Wi-Fi network, plug in a cable, or connect your phone and turn on USB tethering.</span></p>}
        {twins && twins.length > 1 && <p className="strip warn"><Icon name="warn" /><span><b>{twins.join(" and ")} share one internet line.</b> They reach the internet through the same provider connection, so their speeds don't add up. For more speed, use a second line, such as your phone.</span></p>}
        {s.vpn && <p className="strip warn"><Icon name="warn" /><span><b>Your VPN is on ({s.vpn}).</b> What LaneFuse combines goes around the VPN, straight to the internet. Keep LaneFuse off while you need the VPN.</span></p>}
        <div className="modes"><Choice label="How to share connections" value={config.mode} set={(mode) => save({ mode })} items={MODES} /><p>{ABOUT[config.mode]}</p></div>
        {s.links.length > 0 && <table className="links"><thead><tr><th>Link</th><th>Answer time</th><th className="num">Now</th><th className="num">Since start</th><th className="cap">Data used</th><th>Use it</th><th><span className="hide">On or off</span></th></tr></thead><tbody>{s.links.map((l) => <LinkRow key={l.id} l={l} />)}</tbody></table>}
        <Bands past={past} links={s.links} />
        <p className="foot"><button type="button" className="btn" onClick={() => open("speed")}><Icon name="speed" />Measure the gain</button><span>{s.fused ? `${s.open} open connections, ${s.blocked} blocked` : "Your normal connection is unchanged while LaneFuse is off."}</span></p>
      </div>
    </div>
  );
}
