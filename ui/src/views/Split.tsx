import { useState } from "react";
import { api } from "../api";
import { bytes, span } from "../fmt";
import { Icon } from "../icons";
import type { Download } from "../types";
import { colour, Dot, Empty, Head, usable, useApp, usePoll } from "../ui";

function Item({ d, again }: { d: Download; again: () => void }) {
  const { status, say } = useApp();
  const name = (id: string) => status.links.find((l) => l.id === id)?.name ?? "Link";
  const running = d.state.type === "running" || d.state.type === "starting";
  const left = d.rate > 0 ? (d.size - d.done) / d.rate : 0;
  const act = (f: Promise<void>) => f.then(again, (e) => say(String(e), true));
  return (
    <li className="dl">
      <header><b>{d.name}</b><span>
        {d.state.type === "starting" ? "Asking the server" : d.state.type === "running" ? `${bytes(d.rate)}/s${left ? `, ${span(left)} left` : ""}` : d.state.type === "done" ? `Done in ${span(d.seconds)}` : d.state.type === "stopped" ? "Stopped" : "Failed"}</span></header>
      <div className="cells" role="progressbar" aria-valuenow={d.size ? Math.round((d.done / d.size) * 100) : 0} aria-label={d.name}>
        {d.map.length ? d.map.map((c, i) => <i key={i} style={c ? { background: colour(d.links[c - 1]) } : undefined} />) : <u style={{ width: `${d.size ? (d.done / d.size) * 100 : 0}%`, background: colour(Object.keys(d.byLink)[0] ?? "") }} />}
      </div>
      <footer>
        <span>{bytes(d.done)}{d.size ? ` of ${bytes(d.size)}` : ""}</span>
        {Object.entries(d.byLink).map(([id, n]) => <span key={id}><Dot id={id} />{name(id)} {bytes(n)}</span>)}
        {d.single && <span>This server allows one connection only, so one link did it all.</span>}
        {d.state.type === "failed" && <span className="bad">{d.state.text}</span>}
        {d.sha256 && <code title="SHA-256 checksum. Compare it with the one on the download page.">sha256 {d.sha256}</code>}
        <span className="acts">
          {running && <button type="button" className="btn" onClick={() => act(api.splitStop(d.id))}>Stop</button>}
          {d.state.type === "done" && <button type="button" className="btn" onClick={() => act(api.splitShow(d.id))}><Icon name="folder" />Show file</button>}
          {!running && <button type="button" className="btn" onClick={() => act(api.splitForget(d.id))}>Remove from list</button>}
        </span>
      </footer>
    </li>
  );
}

export function Split() {
  const { status, say, config, save } = useApp();
  const [list, again] = usePoll(api.splitList, 400), [url, setUrl] = useState("");
  const go = async (e: React.FormEvent) => { e.preventDefault(); try { await api.splitStart(url.trim()); setUrl(""); again(); } catch (x) { say(String(x), true); } };
  const n = usable(status).length;
  return (
    <div className="page">
      <Head title="Split download" sub={`One file, pulled through ${n > 2 ? `all ${n} links` : n === 2 ? "both links" : "your links"} at once and put back together.`}>
        <button type="button" className="btn" onClick={async () => { const p = await api.pickFolder(); if (p) save({ downloadDir: p }); }}><Icon name="folder" />{config.downloadDir ? "Change folder" : "Choose folder"}</button>
      </Head>
      <form className="ask" onSubmit={go}><input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="Paste a direct link to a file" aria-label="Link to a file" spellCheck={false} /><button className="btn main" disabled={!url.trim()}><Icon name="down" />Download</button></form>
      {!list?.length ? <Empty title="A normal download uses one link">Browsers fetch a file over a single connection, and one connection can only travel over one link. Here, each link fetches different parts of the file. Right-click a download button on a website, copy the link, and paste it above.</Empty> : <ul className="dls">{list.map((d) => <Item key={d.id} d={d} again={again} />)}</ul>}
    </div>
  );
}
