import { useState } from "react";
import { Icon } from "../icons";
import type { Rule } from "../types";
import { Dot, Empty, Head, useApp } from "../ui";

export function Rules() {
  const { config, save, status, say, os } = useApp();
  const [target, setTarget] = useState<Rule["target"]>("site");
  const add = (e: React.FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const f = new FormData(e.currentTarget), act = String(f.get("act"));
    let value = String(f.get("value")).trim();
    if (target === "site") value = value.replace(/^[a-z]+:\/\//i, "").replace(/[/:?#].*$/, "").replace(/^(\*\.|www\.)/i, "").toLowerCase();
    if (!value || (target === "site" && !/^[^\s]+\.[^\s]+$/.test(value))) return say(target === "site" ? "Enter a site such as example.com." : "Enter a program such as chrome.exe.", true);
    const rule: Rule = { target, value, action: act === "block" ? { type: "block" } : { type: "use", link: act } };
    save({ rules: [...config.rules.filter((r) => !(r.target === target && r.value.toLowerCase() === value.toLowerCase())), rule] });
    e.currentTarget.reset();
  };
  const what = (r: Rule) => { if (r.action.type === "block") return <><Icon name="block" />Blocked</>; const id = r.action.link, l = status.links.find((x) => x.id === id); return <><Dot id={id} />Stays on {l?.name ?? "a link that is not connected"}</>; };
  return (
    <div className="page">
      <Head title="Rules" sub="Keep a site or a program on one link, or block it. If that link doesn't answer, another one is used. Rules work on everything that goes through LaneFuse." />
      <form className="ask rule" onSubmit={add}>
        <select value={target} onChange={(e) => setTarget(e.target.value as "app")} aria-label="Kind"><option value="site">Site</option><option value="app">Program</option></select>
        <input name="value" placeholder={target === "site" ? "example.com" : os === "windows" ? "chrome.exe" : "firefox"} aria-label={target === "site" ? "Site" : "Program"} spellCheck={false} />
        <select name="act" aria-label="What to do">{status.links.map((l) => <option key={l.id} value={l.id}>Keep on {l.name}</option>)}<option value="block">Block</option></select>
        <button className="btn main">Add rule</button>
      </form>
      {config.rules.length ? <table className="plainrows rules"><tbody>{config.rules.map((r) => <tr key={r.target + r.value}><td><b>{r.target === "app" ? r.value.replace(/^[^.]+\.(.+)_[a-z0-9]{13}$/, "$1") : r.value}</b><small>{r.target === "site" ? "Site, with all its subdomains" : "Program"}</small></td><td className="what">{what(r)}</td><td className="num"><button type="button" className="btn" onClick={() => save({ rules: config.rules.filter((x) => x !== r) })}>Remove</button></td></tr>)}</tbody></table> :
        <Empty title="No rules yet">Useful ones: keep video calls on your steadiest link, keep a streaming service on the link without a data limit, or block a site.</Empty>}
      <h2>Already taken care of</h2>
      <ul className="facts"><li>Banks, payments and sign-in pages stay on one link, so they don't sign you out. {config.steadyLogins ? "" : "You turned this off in Settings."}</li><li>Devices in your home, such as printers and network drives, are always reached directly.</li><li>If the link in a rule is down, LaneFuse uses another one instead of failing.</li></ul>
    </div>
  );
}
