import { useEffect, useState } from "react";
import { api, on } from "../api";
import { bytes, mbps, when } from "../fmt";
import { Icon } from "../icons";
import type { Report, Sample } from "../types";
import { colour, Dot, Empty, Head, usable, useApp } from "../ui";

export const gain = (r: Report) => { const best = Math.max(0, ...r.links.map((l) => l.down)); return best ? r.down / best : 0; };

const up = (v: number) => (v ? mbps(v) : "not measured");

export function Speed() {
  const { status, say } = useApp();
  const [past, setPast] = useState<Report[]>([]), [live, setLive] = useState<Sample | null>(null), [got, setGot] = useState<Record<string, number>>({});
  useEffect(() => { api.speedHistory().then(setPast); return on<Sample>("speed", (s) => { setLive(s); if (s.phase === "down") setGot((g) => ({ ...g, [s.link]: s.mbps })); }); }, []);
  const start = async () => {
    setGot({}); setLive({ phase: "ping", link: "", mbps: 0, progress: 0 });
    try { const r = await api.speedTest(); setPast((p) => [r, ...p.filter((x) => x.at !== r.at)]); } catch (e) { say(String(e), true); }
    setLive(null);
  };
  const r = live ? null : past[0], links = usable(status);
  const rows = r ? r.links.map((l) => ({ id: l.id, name: l.name, v: l.down })) : links.map((l) => ({ id: l.id, name: l.name, v: got[l.id] ?? 0 }));
  const all = r ? r.down : got.all ?? 0, top = Math.max(1, rows.reduce((n, x) => n + x.v, 0), all);
  const g = r ? gain(r) : 0, many = rows.length > 1;
  const doing = live && (live.phase === "ping" ? "Checking the answer time" : `${live.link === "all" ? "All together" : status.links.find((l) => l.id === live.link)?.name ?? ""}, ${live.phase === "down" ? "download" : "upload"}`);
  return (
    <div className="page">
      <Head title="Speed test" sub="Each link alone, then all of them at the same time.">
        <button type="button" className="btn main" disabled={!!live || !links.length} onClick={start}><Icon name="speed" />{live ? "Testing" : "Start test"}</button>
      </Head>
      {!r && !live ? <Empty title="No test yet">The test shows what combining your links really gives you. It takes about {Math.max(20, links.length * 18 + 16)} seconds and uses data: often a few hundred MB for each link, more on very fast ones, and at most 240 MB on a USB phone or modem.</Empty> : <>
        <section className="proof">
          <div className="verdict">
            {live ? <><b className="figure">{Math.round(live.mbps)}<small>Mbps</small></b><p>{doing}</p><i className="meter"><i style={{ width: `${live.progress * 100}%` }} /></i></> : r && <>
              <b className={`figure ${many ? "times" : ""}`}>{many ? g.toFixed(2) : Math.round(r.down)}<small>{many ? "×" : "Mbps"}</small></b>
              <p>{!many ? "With one link there is nothing to combine." : g >= 1.08 ? `${Math.round((g - 1) * 100)}% faster than your best single link.` : r.shared ? "No real gain, because these links share one internet line." : "No real gain this time. Another device may be using the line."}</p></>}
          </div>
          <div className="bars">
            {rows.map((x) => <div className="bar" key={x.id}><span><Dot id={x.id} />{x.name}</span><i><i style={{ width: `${(x.v / top) * 100}%`, background: colour(x.id) }} /></i><b>{x.v ? mbps(x.v) : ""}</b></div>)}
            {many && <div className="bar all"><span>Together</span><i><i style={{ width: `${(all / top) * 100}%` }} /></i><b>{all ? mbps(all) : ""}</b></div>}
          </div>
        </section>
        {r && <table className="plainrows"><thead><tr><th>Link</th><th className="num">Download</th><th className="num">Upload</th><th className="num">Answer time</th><th className="num">While busy</th><th className="num">Variation</th></tr></thead>
          <tbody>{r.links.map((l) => <tr key={l.id}><td><Dot id={l.id} />{l.name}</td><td className="num">{mbps(l.down)}</td><td className="num">{up(l.up)}</td><td className="num">{Math.round(l.ping)} ms</td><td className="num">{l.busyPing ? `${Math.round(l.busyPing)} ms` : ""}</td><td className="num">±{l.jitter.toFixed(1)} ms</td></tr>)}
            {many && <tr className="sum"><td>Together</td><td className="num">{mbps(r.down)}</td><td className="num">{up(r.up)}</td><td colSpan={3} className="num">{when(r.at)}, {bytes(r.bytes)} used, from {r.server || "Cloudflare"}</td></tr>}</tbody></table>}
      </>}
      {past.length > 1 && !live && <><h2>Earlier tests</h2><table className="plainrows"><thead><tr><th>When</th><th>Links</th><th className="num">Best alone</th><th className="num">Together</th><th className="num">Gain</th></tr></thead>
        <tbody>{past.slice(1, 13).map((p) => <tr key={p.at}><td>{when(p.at)}</td><td>{p.links.map((l) => l.name).join(", ")}</td><td className="num">{mbps(Math.max(...p.links.map((l) => l.down)))}</td><td className="num">{mbps(p.down)}</td><td className="num">{gain(p).toFixed(2)}×</td></tr>)}</tbody></table></>}
    </div>
  );
}
