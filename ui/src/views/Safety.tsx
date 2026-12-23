import { useEffect, useState } from "react";
import { api } from "../api";
import { ago } from "../fmt";
import { Icon } from "../icons";
import type { Alert, Check } from "../types";
import { Empty, Head, useApp, usePoll, VERDICT } from "../ui";

export function Safety() {
  const { say, open } = useApp();
  const [checks, setChecks] = useState<Check[]>(), [busy, setBusy] = useState(false);
  const [alerts, again] = usePoll(api.alerts, 3000), [doors] = usePoll(api.doors, 8000);
  const run = async () => { setBusy(true); try { setChecks(await api.safety()); } catch (e) { say(String(e), true); } setBusy(false); };
  useEffect(() => { run(); const t = setTimeout(() => api.alertsSeen(), 2500); return () => clearTimeout(t); /* once per visit */ // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const bad = checks?.filter((c) => c.verdict === "warn" || c.verdict === "danger") ?? [], fine = checks?.filter((c) => c.verdict === "good") ?? [], rest = checks?.filter((c) => c.verdict === "note" || c.verdict === "unknown") ?? [];
  const Row = ({ c }: { c: Check }) => { const [icon, word] = VERDICT[c.verdict]; return <li className={icon}><Icon name={icon} size={22} /><div><b>{c.title}</b><p>{c.text}</p></div><span>{word}</span></li>; };
  const level = (a: Alert) => ({ info: "note", warn: "warn", danger: "danger" })[a.level];
  return (
    <div className="page">
      <Head title="Safety" sub={busy || !checks ? "Checking your networks and this computer." : bad.length ? `${bad.length} of ${checks.length} checks need a look.` : rest.length ? `No problems found. ${rest.length === 1 ? "One thing is" : `${rest.length} things are`} worth knowing.` : `All ${checks.length} checks are fine.`}><button type="button" className="btn" disabled={busy} onClick={run}>{busy ? "Checking" : "Check again"}</button></Head>
      {checks && <ul className="checks">{bad.map((c) => <Row key={c.id} c={c} />)}{rest.map((c) => <Row key={c.id} c={c} />)}</ul>}
      {fine.length > 0 && <details className="finelist" open={!bad.length && !rest.length}><summary><Icon name="ok" size={22} /><b>{fine.length} checks are fine</b><span>{fine.slice(0, 3).map((c) => c.title).join(", ")}…</span></summary><ul className="checks">{fine.map((c) => <Row key={c.id} c={c} />)}</ul></details>}
      <div className="cols">
        <section><h2>What happened<button type="button" className="btn" hidden={!alerts?.length} onClick={() => api.alertsClear().then(again)}>Clear</button></h2>
          {alerts && !alerts.length ? <Empty title="Nothing yet">New apps going online, large uploads, lost links and data limits show up here.</Empty> :
            <ul className="events">{alerts?.slice(0, 40).map((a) => <li key={a.id} className={`${level(a)} ${a.seen ? "" : "new"}`}><Icon name={level(a)} /><div><b>{a.title}</b>{a.text && <p>{a.text}</p>}<small>{ago(a.at)}{a.app && <button type="button" className="link" onClick={() => open("apps", a.app)}>Show the app</button>}</small></div></li>)}</ul>}</section>
        <section><h2>Open to other devices</h2>
          {doors && !doors.length ? <Empty title="Nothing is open">No program here waits for connections from other devices.</Empty> :
            <table className="plainrows"><thead><tr><th>Port</th><th>Program</th><th>What it is</th></tr></thead><tbody>{doors?.map((d) => <tr key={`${d.port}${d.udp}${d.app}`}><td>{d.port}{d.udp ? " UDP" : ""}</td><td>{d.app}</td><td>{d.risky && <span className="mark warn"><Icon name="warn" size={15} /></span>}{d.service || "Not a well-known service"}</td></tr>)}</tbody></table>}</section>
      </div>
    </div>
  );
}
