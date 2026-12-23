import { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import { WorldMap } from "../charts";
import { ago, bytes, country, small } from "../fmt";
import { Icon } from "../icons";
import type { AppRow, Rule } from "../types";
import { Choice, colour, Dot, Empty, Face, Head, Menu, TrustMark, useApp, usePoll } from "../ui";

function Detail({ a, close, blocked, again }: { a: AppRow; close: () => void; blocked: boolean; again: () => void }) {
  const { status, config, save, say, os } = useApp();
  const [pickedC, pick] = useState(""), [busy, setBusy] = useState(false);
  useEffect(() => { const f = (e: KeyboardEvent) => e.key === "Escape" && close(); addEventListener("keydown", f); return () => removeEventListener("keydown", f); }, [close]);
  const rule = config.rules.find((r) => r.target === "app" && r.value.toLowerCase() === a.file.toLowerCase());
  const setRule = (action: Rule["action"] | null) => save({ rules: [...config.rules.filter((r) => r !== rule), ...(action ? [{ target: "app" as const, value: a.file, action }] : [])] });
  const wall = async () => { setBusy(true); try { await api.firewallBlock(a.path, !blocked); say(blocked ? `${a.name} may go online again.` : `${a.name} can no longer go online.`); again(); } catch (e) { say(String(e), true); } setBusy(false); };
  const by = Object.entries(a.byLink).map(([id, n]) => [id, n[0] + n[1]] as const).filter(([id, n]) => id && n > 0), sum = by.reduce((n, x) => n + x[1], 0);
  const peers = a.peers.filter((p) => !pickedC || p.country === pickedC), counted = a.peers.some((p) => p.rx + p.tx > 0);
  const store = a.path !== "" && a.id !== a.path; // counted as a package, which the firewall can't block by file
  const home = status.links.find((l) => l.public)?.public?.country ?? "";
  return (
    <aside className="detail" aria-label={a.name}>
      <header><Face icon={a.icon} name={a.name} size={40} /><div><h2>{a.name}</h2><TrustMark trust={a.trust} odd={a.oddPlace} />{a.publisher && <small>{a.publisher}</small>}</div><button type="button" className="plain x" onClick={close} aria-label="Close"><Icon name="close" /></button></header>
      {a.trust === "unsigned" && a.oddPlace && <p className="strip warn"><Icon name="warn" />Not signed, and it runs from a temporary or downloads folder. If you don't know it, block it and scan the file.</p>}
      {blocked && <p className="strip note"><Icon name="block" />Blocked in the Windows firewall. It can't go online.</p>}
      <dl><div><dt>Received</dt><dd>{bytes(a.rx)}</dd></div><div><dt>Sent</dt><dd>{bytes(a.tx)}</dd></div><div><dt>First seen</dt><dd>{a.firstSeen ? ago(a.firstSeen) : "earlier"}</dd></div></dl>
      {sum > 0 && <div className="shares"><i className="stack">{by.map(([id, n]) => <i key={id} style={{ flexGrow: n, background: colour(id) }} />)}</i><p>{by.map(([id, n]) => <span key={id}><Dot id={id} />{status.links.find((l) => l.id === id)?.name ?? "Other network"} {bytes(n)}</span>)}</p></div>}
      <div className="acts">
        {os === "windows" && a.path && !store && <button type="button" className={`btn ${blocked ? "" : "bad"}`} disabled={busy} onClick={wall}><Icon name="block" />{blocked ? "Unblock" : "Block it"}</button>}
        {a.file && <Menu button={<>{rule ? (rule.action.type === "block" ? "Blocked in LaneFuse" : `Only ${status.links.find((l) => rule.action.type === "use" && l.id === rule.action.link)?.name ?? "one link"}`) : "Any link"}</>}
          items={[{ text: "Any link", act: () => setRule(null) }, ...status.links.map((l) => ({ text: `Keep on ${l.name}`, id: l.id, act: () => setRule({ type: "use", link: l.id }) })), ...(os === "windows" && !store ? [] : [{ text: "Block in LaneFuse", act: () => setRule({ type: "block" }) }])]} />}
        {a.path && <button type="button" className="btn" onClick={() => api.revealApp(a.path).catch((e) => say(String(e), true))}><Icon name="folder" />Show file</button>}
      </div>
      {os === "windows" && store && <p className="foot">Store apps can't be blocked in the Windows firewall by file. "Block in LaneFuse" stops what they send through LaneFuse.</p>}
      {!a.id && <p className="foot">Windows counted this traffic but does not say which program it belongs to.</p>}
      <h3>Who it talks to</h3>
      {a.peers.length ? <>
        <WorldMap peers={a.peers} home={home} picked={pickedC} pick={pick} />
        <ul className="peers">{peers.slice(0, 60).map((p) => <li key={`${p.ip}${p.port}${p.udp}`}><div><b>{p.host || p.org || p.ip}</b><small>{[p.host && p.org, country(p.country), `${p.ip.includes(":") ? `[${p.ip}]` : p.ip}:${p.port}${p.udp ? " UDP" : ""}`].filter(Boolean).join(" · ")}</small></div><span>{p.rx + p.tx ? <><Icon name="down" size={12} />{bytes(p.rx)}<br /><Icon name="up" size={12} />{bytes(p.tx)}</> : `${p.count} open`}</span></li>)}</ul>
        {!counted && os === "windows" && !status.exact && <p className="foot">Turn on exact counting to see how much goes to each address.</p>}
      </> : <p className="foot">No open connections right now.</p>}
      {a.path && <code>{a.path}</code>}
    </aside>
  );
}

export function Apps() {
  const { status, say, os, arg } = useApp();
  const [days, setDays] = useState<"0" | "6" | "29">("0"), [find, setFind] = useState(""), [open, setOpen] = useState<string | null>(arg || null), [sort, setSort] = useState<"total" | "now" | "sent">("total"), [busy, setBusy] = useState(false);
  const [list, again] = usePoll(() => api.apps(+days), 2000, [days]);
  const [walls, againW] = usePoll(api.firewallList, 15000);
  const rows = useMemo(() => {
    const f = find.toLowerCase(), key = { total: (a: AppRow) => a.rx + a.tx, now: (a: AppRow) => a.rxRate + a.txRate, sent: (a: AppRow) => a.tx }[sort];
    return (list ?? []).filter((a) => !f || [a.name, a.publisher, a.file, ...a.peers.flatMap((p) => [p.host, p.org, country(p.country)])].some((t) => t.toLowerCase().includes(f))).sort((a, b) => key(b) - key(a));
  }, [list, find, sort]);
  const most = Math.max(1, ...rows.map((a) => a.rx + a.tx)), a = list?.find((x) => x.id === open);
  const flip = async () => { setBusy(true); try { await api.exact(!status.exact); } catch (e) { say(String(e), true); } setBusy(false); };
  const Sort = ({ k, children }: { k: typeof sort; children: string }) => <button type="button" className="plain" aria-pressed={sort === k} onClick={() => setSort(k)}>{children}</button>;
  return (
    <div className={`page apps ${a ? "split" : ""}`}>
      <div className="main">
        <Head title="Apps" sub="What each program sends and receives, and who it talks to." />
        <div className="filters">
          <label className="find"><Icon name="search" /><input value={find} onChange={(e) => setFind(e.target.value)} placeholder="App, site, company or country" aria-label="Search" /></label>
          <Choice label="Period" value={days} set={setDays} items={[["0", "Today"], ["6", "7 days"], ["29", "30 days"]]} />
        </div>
        {os === "windows" && !status.exact && <div className="strip note"><Icon name="note" /><span><b>These are at least the amounts shown.</b> Windows' own count misses some traffic. Exact counting catches every byte and shows how much goes to each address. It needs your permission once per start.</span><button type="button" className="btn" disabled={busy} onClick={flip}>{busy ? "Waiting for Windows" : "Count exactly"}</button></div>}
        {os === "windows" && status.exact && <div className="strip good"><Icon name="ok" /><span>Counting every byte.</span><button type="button" className="btn" onClick={flip}>Stop</button></div>}
        {list && !rows.length ? <Empty title={find ? "Nothing matches" : "No traffic yet"}>{find ? "Try a shorter word, or a country such as Germany." : "Programs show up here as soon as they go online."}</Empty> :
          <table className="applist"><thead><tr><th>App</th><th className="num"><Sort k="now">Now</Sort></th><th className="num"><Sort k="total">Total</Sort></th><th className="num"><Sort k="sent">Of that, sent</Sort></th><th className="where">Talks to</th></tr></thead>
            <tbody>{rows.map((a) => {
              const where = [...new Set(a.peers.map((p) => p.country).filter(Boolean))];
              return <tr key={a.id} className={open === a.id ? "on" : ""} onClick={() => setOpen(open === a.id ? null : a.id)}>
                <td><div className="who"><Face icon={a.icon} name={a.name} /><div><button type="button" className="plain">{a.name}</button><small>{a.trust === "unsigned" || !a.publisher ? <TrustMark trust={a.trust} odd={a.oddPlace} /> : a.publisher}{walls?.some((w) => w.toLowerCase() === a.path.toLowerCase()) && a.path && <span className="mark note"><Icon name="block" size={15} />Blocked</span>}</small></div></div></td>
                <td className="num">{small(a.rxRate + a.txRate)}</td>
                <td className="num"><b>{bytes(a.rx + a.tx)}</b><i className="stack" style={{ width: `${Math.max(2, ((a.rx + a.tx) / most) * 100)}%` }}>{Object.entries(a.byLink).map(([id, n]) => <i key={id} style={{ flexGrow: n[0] + n[1], background: id ? colour(id) : "var(--faint)" }} />)}</i></td>
                <td className="num">{bytes(a.tx)}</td>
                <td className="where">{where.slice(0, 3).map(country).join(", ")}{where.length > 3 ? ` +${where.length - 3}` : ""}</td></tr>;
            })}</tbody></table>}
      </div>
      {a && <Detail key={a.id} a={a} close={() => setOpen(null)} blocked={!!a.path && !!walls?.some((w) => w.toLowerCase() === a.path.toLowerCase())} again={againW} />}
      <span hidden onClick={again} />
    </div>
  );
}
