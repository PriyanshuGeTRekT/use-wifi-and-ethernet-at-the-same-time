import { useMemo, useRef, useState } from "react";
import { bytes, country, mbps } from "./fmt";
import type { Link, Peer } from "./types";
import { colour, Dot, type Tick } from "./ui";
import { AT, COLS, LAND, ROWS, TOP } from "./world";

const nice = (v: number) => { const p = 10 ** Math.floor(Math.log10(v)); return [1, 1.6, 2, 3, 4, 5, 6, 8, 10].map((k) => k * p).find((k) => k >= v)!; };

/** Download speed of the last two minutes, one band per link. */
export function Bands({ past, links }: { past: Tick[]; links: Link[] }) {
  const W = 1000, H = 190, N = 120;
  const box = useRef<SVGSVGElement>(null);
  const [at, setAt] = useState<number | null>(null);
  const data = past.slice(-N), x = (i: number) => W - (data.length - 1 - i) * (W / (N - 1));
  const mb = (t: Tick, id: string) => ((t.rx[id] ?? 0) * 8) / 1e6;
  const top = nice(Math.max(10, ...data.map((t) => links.reduce((s, l) => s + mb(t, l.id), 0))) * 1.05);
  const base = data.map(() => 0);
  const bands = links.map((l) => {
    const lo = [...base];
    data.forEach((t, i) => (base[i] += mb(t, l.id)));
    const y = (v: number) => (H - (v / top) * H).toFixed(1);
    const up = data.map((_, i) => `${x(i).toFixed(1)} ${y(base[i])}`), down = data.map((_, i) => `${x(i).toFixed(1)} ${y(lo[i])}`).reverse();
    return { l, d: data.length > 1 ? `M${up.join("L")}L${down.join("L")}Z` : "", edge: data.map((t, i) => (mb(t, l.id) > 0.05 ? `${i && mb(data[i - 1], l.id) > 0.05 ? "L" : "M"}${up[i]}` : "")).join("") }; // no line where a link carries nothing
  });
  const pick = at === null ? null : data[at];
  return (
    <figure className="bands">
      <figcaption><b>Download, last 2 minutes</b><span className="legend">{links.map((l) => <span key={l.id}><Dot id={l.id} />{l.name}</span>)}</span></figcaption>
      <div className="plot">
        <svg ref={box} viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label="Download speed per link over the last two minutes"
          onPointerMove={(e) => { const r = box.current!.getBoundingClientRect(), i = Math.round(data.length - 1 - ((r.right - e.clientX) / r.width) * (N - 1)); setAt(i >= 0 && i < data.length ? i : null); }} onPointerLeave={() => setAt(null)}>
          {[0, 0.5, 1].map((f) => <line key={f} x1="0" x2={W} y1={H * f} y2={H * f} className="grid" />)}
          {bands.map((b) => <g key={b.l.id} style={{ color: colour(b.l.id) }}><path d={b.d} fill="currentColor" opacity=".42" /><path d={b.edge} fill="none" stroke="currentColor" strokeWidth="2" vectorEffect="non-scaling-stroke" /></g>)}
          {at !== null && <line x1={x(at)} x2={x(at)} y1="0" y2={H} className="cross" />}
        </svg>
        <span className="tick" style={{ top: 0 }}>{mbps(top)}</span><span className="tick" style={{ top: "50%" }}>{mbps(top / 2)}</span>
        {pick && <div className="tip" style={{ left: `${(x(at!) / W) * 100}%`, transform: `translateX(${x(at!) > W / 2 ? "calc(-100% - 12px)" : "12px"})` }}>
          <small>{data.length - 1 - at! ? `${data.length - 1 - at!} s ago` : "Now"}</small>
          {links.map((l) => <p key={l.id}><Dot id={l.id} />{l.name}<b>{mbps(mb(pick, l.id))}</b></p>)}
          {links.length > 1 && <p className="sum">Together<b>{mbps(links.reduce((s, l) => s + mb(pick, l.id), 0))}</b></p>}
        </div>}
      </div>
    </figure>
  );
}

/** Answer times of a link. Gaps are lost probes. */
export function Pings({ v }: { v: (number | null)[] }) {
  const top = Math.max(20, ...v.map((p) => p ?? 0)) * 1.1, w = 96, h = 24;
  return <svg className="pings" width={w} height={h} aria-hidden="true">{v.map((p, i) => <rect key={i} x={i * 3.2} width="2" rx="1" y={p === null ? 0 : h - Math.max(2, (p / top) * h)} height={p === null ? h : Math.max(2, (p / top) * h)} className={p === null ? "lost" : ""} />)}</svg>;
}

const land = LAND.split("|").map((r) => [...r].map((c) => parseInt(c, 16).toString(2).padStart(4, "0")).join(""));
const spot = (c: string): [number, number] | null => (AT[c] ? [((AT[c][0] + 180) / 360) * COLS, ((TOP - AT[c][1]) / 360) * COLS] : null);

/** Where a program's data goes: one bubble per country, sized by data. */
export function WorldMap({ peers, home, picked, pick }: { peers: Peer[]; home: string; picked: string; pick: (c: string) => void }) {
  const dots = useMemo(() => land.map((r, j) => [...r.slice(0, COLS)].map((b, i) => (b === "1" ? `M${i + 0.5} ${j + 0.5}h0` : "")).join("")).join(""), []);
  const by = new Map<string, { n: number; b: number }>();
  for (const p of peers) if (p.country) { const e = by.get(p.country) ?? { n: 0, b: 0 }; by.set(p.country, { n: e.n + p.count, b: e.b + p.rx + p.tx }); }
  const most = Math.max(1, ...[...by.values()].map((v) => v.b)), from = spot(home);
  return (
    <svg className="map" viewBox={`0 0 ${COLS} ${ROWS}`} role="img" aria-label={`Talks to ${[...by.keys()].map(country).join(", ") || "nobody"}`}>
      <path d={dots} className="land" />
      {from && [...by].map(([c]) => { const to = spot(c); if (!to || c === home) return null; const mx = (from[0] + to[0]) / 2, my = Math.min(from[1], to[1]) - Math.hypot(to[0] - from[0], to[1] - from[1]) * 0.22; return <path key={c} d={`M${from[0]} ${from[1]}Q${mx} ${my} ${to[0]} ${to[1]}`} className={`arc ${picked && picked !== c ? "dim" : ""}`} />; })}
      {[...by].sort((a, b) => b[1].b - a[1].b).map(([c, v]) => { const p = spot(c); return p && <g key={c} className={`spot ${picked === c ? "on" : picked ? "dim" : ""}`} onClick={() => pick(picked === c ? "" : c)}><circle cx={p[0]} cy={p[1]} r="4.5" className="hit" /><circle cx={p[0]} cy={p[1]} r={1.1 + 2.1 * Math.sqrt(v.b / most)} /><title>{`${country(c)}: ${v.b ? bytes(v.b) : `${v.n} connection${v.n === 1 ? "" : "s"}`}`}</title></g>; })}
    </svg>
  );
}
