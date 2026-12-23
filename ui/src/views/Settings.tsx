import { useEffect, useState } from "react";
import { api } from "../api";
import { Icon } from "../icons";
import type { About, Config, Dns } from "../types";
import { Choice, Head, Toggle, useApp } from "../ui";

const Row = ({ title, text, children }: { title: string; text?: string; children: React.ReactNode }) => <div className="setting"><div><b>{title}</b>{text && <p>{text}</p>}</div>{children}</div>;
const DNS: [Dns, string, string][] = [
  ["network", "Your network", "What your router or provider uses. Not encrypted."],
  ["cloudflare", "Cloudflare", "Encrypted. No filter."],
  ["quad9", "Quad9", "Encrypted. Refuses known malware and phishing sites."],
  ["adGuard", "AdGuard", "Encrypted. Refuses known ad and tracking sites."],
];

export function Settings() {
  const { config: c, save, say } = useApp();
  const [a, setA] = useState<About>();
  useEffect(() => { api.about().then(setA); }, []);
  const al = (k: Partial<Config["alerts"]>) => save({ alerts: { ...c.alerts, ...k } });
  return (
    <div className="page settings">
      <Head title="Settings" />
      <h2>Looks and start</h2>
      <Row title="Theme"><Choice label="Theme" value={c.theme} set={(theme) => save({ theme })} items={[["dark", "Dark"], ["light", "Light"], ["system", "System"]]} /></Row>
      <Row title="Start with the computer" text="Opens in the tray, without a window."><Toggle label="Start with the computer" on={!!a?.autostart} set={(on) => api.setAutostart(on).then(() => setA({ ...a!, autostart: on }), (e) => say(String(e), true))} /></Row>
      <Row title="Combine links as soon as LaneFuse starts"><Toggle label="Combine links at start" on={c.fuseOnStart} set={(fuseOnStart) => save({ fuseOnStart })} /></Row>
      <Row title="Keep running when the window is closed" text="LaneFuse stays in the tray. Quit it from there."><Toggle label="Keep running when closed" on={c.closeToTray} set={(closeToTray) => save({ closeToTray })} /></Row>
      <h2>How apps reach LaneFuse</h2>
      <Row title="Set the system proxy" text="Browsers and most apps follow it. Your old setting comes back when you turn LaneFuse off, and also after a crash."><Toggle label="Set the system proxy" on={c.systemProxy} set={(systemProxy) => save({ systemProxy })} /></Row>
      <Row title="Port" text={`Programs with their own proxy setting can use 127.0.0.1:${c.port} (SOCKS5 or HTTP).`}><input type="number" min="1024" max="65535" defaultValue={c.port} aria-label="Port" onBlur={(e) => { const port = +e.target.value; if (port >= 1024 && port <= 65535) { if (port !== c.port) save({ port }); } else { e.target.value = String(c.port); say("Choose a port from 1024 to 65535.", true); } }} /></Row>
      <Row title="Keep sign-ins on one link" text="Banks and sign-in pages may sign you out when your address changes."><Toggle label="Keep sign-ins on one link" on={c.steadyLogins} set={(steadyLogins) => save({ steadyLogins })} /></Row>
      <h2>Who looks up names</h2>
      <div className="dns" role="radiogroup" aria-label="DNS">{DNS.map(([v, t, d]) => <button type="button" role="radio" key={v} aria-checked={c.dns === v} onClick={() => save({ dns: v })}><b>{t}</b><span>{d}</span></button>)}</div>
      <p className="foot">Every site you open starts with a name lookup. This choice covers everything that goes through LaneFuse.</p>
      <h2>Tell me when</h2>
      <Row title="A new program goes online"><Toggle label="New program online" on={c.alerts.newApp} set={(newApp) => al({ newApp })} /></Row>
      <Row title="A program looks unusual" text="Not signed, and running from a temporary or downloads folder."><Toggle label="Unusual program" on={c.alerts.riskyApp} set={(riskyApp) => al({ riskyApp })} /></Row>
      <Row title="A program uploads a lot in one day"><span className="with"><input type="number" min="50" step="50" defaultValue={c.alerts.uploadMb} aria-label="Megabytes" onBlur={(e) => al({ uploadMb: Math.max(50, +e.target.value || 1000) })} /> MB<Toggle label="Large upload" on={c.alerts.upload} set={(upload) => al({ upload })} /></span></Row>
      <Row title="A link fails or a network looks unsafe"><Toggle label="Network problems" on={c.alerts.network} set={(network) => al({ network })} /></Row>
      <h2>About</h2>
      <p className="foot">LaneFuse {a?.version}. Free and open source, no account. Everything it learns about your apps stays on this computer.</p>
      <p className="acts"><button type="button" className="btn" onClick={() => api.openPage("repo")}>Website</button><button type="button" className="btn" onClick={() => api.openPage("releases")}><Icon name="down" />Look for a new version</button><button type="button" className="btn" onClick={() => api.openPage("bug")}>Report a problem</button></p>
    </div>
  );
}
