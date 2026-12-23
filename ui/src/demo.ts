// Sample data for screenshots and for working on the window in a browser. Never used inside the app.
import type * as T from "./types";

const q = new URLSearchParams(location.search);
const GB = 1e9, MB = 1e6, t0 = Date.now();
const wave = (t: number, a: number, b: number) => 0.5 + 0.3 * Math.sin(t / a) + 0.2 * Math.sin(t / b + 2);
let fused = q.get("off") === null;
let exact = false;
const base: [string, string, string, T.Kind, string, string, string, number, number, number, number][] = [
  // id, name, detail, kind, ip, public, isp, downMbps, upMbps, ping, link
  ["eth", "Ethernet", "Intel I225-V 2.5GbE", "ethernet", "192.168.1.20", "203.0.113.24", "Fibre provider", 212, 48, 5, 1000],
  ["wifi", "Wi-Fi", "Wi-Fi 6E adapter", "wifi", "192.168.0.14", "198.51.100.7", "Cable provider", 104, 22, 14, 1201],
  ["usb", "Phone (USB)", "Remote NDIS device", "phone", "192.168.42.77", "192.0.2.61", "5G carrier", 68, 12, 31, 480],
];
const cfg: T.Config = {
  port: 7799, mode: "fastest", dns: "quad9", steadyLogins: true, systemProxy: true, fuseOnStart: false,
  links: { usb: { enabled: true, role: "always", capBytes: 20 * GB, capPeriod: "month" } },
  rules: [{ target: "app", value: "zoom.exe", action: { type: "use", link: "eth" } }, { target: "site", value: "netflix.com", action: { type: "use", link: "wifi" } }, { target: "site", value: "ads.example.net", action: { type: "block" } }],
  alerts: { newApp: true, riskyApp: true, network: true, upload: true, uploadMb: 1000 }, theme: (q.get("theme") as "dark") ?? "dark", closeToTray: true, downloadDir: "",
};
const pings = base.map((b, i) => Array.from({ length: 30 }, (_, k) => Math.max(2, b[9] + (Math.sin(k * (1.3 + i)) + Math.sin(k * 2.7 + i)) * b[9] * 0.12)));
const links = (): T.Link[] => {
  const t = (Date.now() - t0) / 1000;
  return base.map(([id, name, detail, kind, ip, pub, isp, down, up, , link], i) => {
    const load = fused ? 0.72 + 0.28 * wave(t + i * 9, 7 + i, 3 + i) : i === 0 ? 0.8 + 0.2 * wave(t, 6, 3) : 0;
    const p = [...pings[i].slice(Math.floor(t / 4) % 30), ...pings[i].slice(0, Math.floor(t / 4) % 30)];
    return {
      id, name, detail, kind, ip, gateway: ip.replace(/\d+$/, "1"), dns: [ip.replace(/\d+$/, "1")], linkMbps: link, isDefault: i === 0,
      prefs: cfg.links[id] ?? { enabled: true, role: "always", capBytes: 0, capPeriod: "month" }, up: true, ping: p[29], jitter: 1.2 + i * 1.4, loss: 0, pings: p,
      rxRate: down * 125000 * load, txRate: up * 125000 * load * 0.12, fusedRx: [6.1, 2.9, 1.6][i] * GB, fusedTx: [410, 160, 90][i] * MB, conns: fused ? [23, 11, 7][i] : 0,
      used: [214, 88, 7.4][i] * GB, capped: false, capacity: down * 125000, public: { ip: pub, country: "DE", isp },
    };
  });
};
const mark = (letter: string, bg: string, fg = "#fff") => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="${bg}"/><text x="16" y="22" font-family="Arial" font-weight="700" font-size="17" text-anchor="middle" fill="${fg}">${letter}</text></svg>`)}`;
const P = (ip: string, host: string, c: string, org: string, rx: number, tx = rx / 30, port = 443, udp = false): T.Peer => ({ ip, port, host, country: c, org, count: 1 + Math.round(rx % 4), udp, rx: rx * MB, tx: tx * MB });
type Seed = [string, string, string, T.Trust, string, number, number, T.Peer[], [number, number, number], boolean?, string?];
const seeds: Seed[] = [
  ["Browser", "browser.exe", "Example Browser Inc.", "signed", mark("B", "#2F7DF6"), 4210, 220, [P("203.0.113.80", "video.example.com", "US", "Video CDN", 1900), P("198.51.100.20", "cdn.example.net", "DE", "Content network", 640), P("192.0.2.33", "mail.example.org", "IE", "Mail service", 90), P("203.0.113.9", "news.example", "GB", "News site", 41), P("198.51.100.77", "maps.example.com", "NL", "Map tiles", 120)], [2.4, 1.1, 0.7]],
  ["Game launcher", "launcher.exe", "Example Games", "signed", mark("G", "#1F9E77"), 9800, 60, [P("203.0.113.140", "content-fra.games.example", "DE", "Game content", 5200), P("203.0.113.141", "content-ams.games.example", "NL", "Game content", 3100), P("203.0.113.142", "content-par.games.example", "FR", "Game content", 1400)], [5.7, 2.6, 1.5]],
  ["Cloud backup", "backup.exe", "Example Storage Ltd.", "signed", mark("C", "#D07A16"), 40, 2300, [P("192.0.2.200", "upload.storage.example", "US", "Object storage", 30, 2280)], [0.03, 0.01, 0]],
  ["Video calls", "calls.exe", "Example Meetings", "signed", mark("V", "#B7407F"), 610, 540, [P("198.51.100.201", "media.calls.example", "DE", "Call relay", 590, 520, 3478, true)], [0.6, 0, 0]],
  ["Music", "music.exe", "Example Audio AB", "signed", mark("M", "#7C6A00"), 310, 6, [P("198.51.100.90", "audio.example.com", "SE", "Audio CDN", 300)], [0.2, 0.1, 0]],
  ["free-video-codec", "free-video-codec.exe", "", "unsigned", "", 3, 48, [P("192.0.2.250", "", "PA", "Hosting provider", 2, 47, 8443)], [0.002, 0.001, 0], true, "C:\\Users\\you\\AppData\\Local\\Temp\\free-video-codec.exe"],
  ["Windows", "", "Microsoft Windows", "signed", mark("W", "#0A7CC4"), 420, 30, [P("192.0.2.10", "update.example.com", "US", "System updates", 400)], [0.4, 0, 0]],
  ["Chat", "chat.exe", "Example Chat", "signed", mark("T", "#5661D8"), 88, 31, [P("198.51.100.44", "gateway.chat.example", "US", "Chat service", 80)], [0.08, 0, 0]],
  ["Code editor", "editor.exe", "Example Tools", "signed", mark("E", "#3A7CA5"), 26, 9, [P("192.0.2.71", "extensions.example.dev", "IE", "Extensions", 22)], [0.02, 0, 0]],
];
const apps = (days: number): T.AppRow[] => {
  const t = (Date.now() - t0) / 1000, k = [1, 5.4, 22][days === 0 ? 0 : days < 10 ? 1 : 2];
  return seeds.map(([name, file, publisher, trust, icon, rx, tx, peers, by, odd, path], i) => ({
    id: path ?? `C:\\Program Files\\${name}\\${file}`, name, file, path: path ?? (file ? `C:\\Program Files\\${name}\\${file}` : ""), publisher, trust, icon, oddPlace: !!odd, rx: rx * MB * k, tx: tx * MB * k,
    rxRate: [9.8, 26, 0.05, 0.3, 0.12, 0.01, 0, 0.006, 0][i] * MB * wave(t + i * 5, 5, 2.4) * 1.3, txRate: [0.4, 0.3, 3.2, 0.28, 0, 0.12, 0, 0.002, 0][i] * MB * wave(t + i * 3, 4, 2),
    byLink: { eth: [by[0] * GB * k, 0], wifi: [by[1] * GB * k, 0], usb: [by[2] * GB * k, 0] }, conns: peers.reduce((s, p) => s + p.count, 0), peers, firstSeen: t0 - 86400000 * (i + 2), online: true,
  }));
};
const alerts: T.Alert[] = [
  { id: 1, at: t0 - 6 * 60e3, level: "warn", kind: "riskyApp", title: "free-video-codec is online and looks unusual", text: "It is not signed by a publisher and runs from a temporary or downloads folder. That is normal for some small tools, but also typical for malware. If you don't know it, block it and scan the file.", app: seeds[5][10]!, seen: false },
  { id: 2, at: t0 - 52 * 60e3, level: "warn", kind: "upload", title: "Cloud backup uploaded 2.3 GB today", text: "It sent far more than it received. Expected for backups, cloud sync and streaming. If this program should not be sending your files anywhere, look at who it talks to.", app: "", seen: false },
  { id: 3, at: t0 - 3 * 3600e3, level: "info", kind: "link", title: "Phone (USB) is working", text: "", app: "", seen: true },
  { id: 4, at: t0 - 5 * 3600e3, level: "info", kind: "newApp", title: "Code editor went online for the first time", text: "Signed by Example Tools.", app: "", seen: true },
];
const checks: T.Check[] = [
  { id: "strangers", verdict: "warn", title: "Look at free-video-codec", text: "Not signed, and running from a temporary or downloads folder. If you don't recognise it, block it and scan it." },
  { id: "doors", verdict: "note", title: "1 service is listening for other devices", text: "File sharing (SMB) (port 445). Fine if you use them at home; turn them off if you don't. The firewall may still block access from outside." },
  ...([["wifi-wifi", "Wi-Fi: protected with WPA3", "Other people nearby can't read what goes over the air."], ["router-eth", "Ethernet: router is who it says it is", "No other device on this network answers in the router's name."], ["router-wifi", "Wi-Fi: router is who it says it is", "No other device on this network answers in the router's name."], ["dns-eth", "Ethernet: DNS answers are honest", "Known names got their real addresses."], ["dns-wifi", "Wi-Fi: DNS answers are honest", "Known names got their real addresses."], ["tls-eth", "Ethernet: encrypted traffic stays private", "A test site showed its real certificate, so nobody is reading along between you and the site."], ["tls-wifi", "Wi-Fi: encrypted traffic stays private", "A test site showed its real certificate, so nobody is reading along between you and the site."], ["proxy", "The system proxy is LaneFuse", "That is how your links are used together. Turning LaneFuse off puts the old setting back."], ["hosts", "Hosts file is clean", "No site is being redirected on this computer."], ["firewall", "The firewall is on", "Uninvited connections from other devices are turned away."]] as const).map(([id, title, text]) => ({ id, verdict: "good" as const, title, text })),
];
const doors: T.Door[] = [
  { port: 445, udp: false, app: "Windows", path: "", trust: "signed", service: "File sharing (SMB)", risky: true },
  { port: 5353, udp: true, app: "Browser", path: "", trust: "signed", service: "Finding devices nearby", risky: false },
  { port: 27036, udp: false, app: "Game launcher", path: "", trust: "signed", service: "", risky: false },
];
const report = (at: number, e: number, w: number, u: number, d: number): T.Report => ({
  at, down: d, up: 71, bytes: 1.1 * GB, shared: false, server: "Cloudflare",
  links: [{ id: "eth", name: "Ethernet", kind: "ethernet", down: e, up: 46, ping: 5, jitter: 0.8, busyPing: 19 }, { id: "wifi", name: "Wi-Fi", kind: "wifi", down: w, up: 20, ping: 14, jitter: 2.6, busyPing: 38 }, { id: "usb", name: "Phone (USB)", kind: "phone", down: u, up: 11, ping: 31, jitter: 6, busyPing: 84 }],
});
let history = [report(t0 - 40 * 60e3, 212, 104, 68, 371), report(t0 - 26 * 3600e3, 208, 98, 74, 366), report(t0 - 3 * 86400e3, 214, 101, 59, 352)];
let downloads: T.Download[] = [];
const ears: Record<string, ((p: unknown) => void)[]> = {};
const say = (e: string, p: unknown) => ears[e]?.forEach((f) => f(p));
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const make = (id: number, name: string, size: number, part: number): T.Download => {
  const map = Array.from({ length: 160 }, () => 0);
  // Three stretches per link, each filled from its start.
  const lanes = [1, 1, 1, 1, 2, 2, 3, 3], w = [27, 27, 26, 26, 14, 14, 13, 13];
  let at = 0;
  lanes.forEach((l, i) => { for (let k = 0; k < w[i] && at + k < 160; k++) if (k / w[i] < part) map[at + k] = l; at += w[i]; });
  const done = size * part, run = part < 1;
  return { id, url: "https://download.example.com/" + name, name, path: "Downloads\\" + name, size, done, rate: run ? 46.2 * MB : 0, byLink: { eth: done * 0.55, wifi: done * 0.27, usb: done * 0.18 }, rateByLink: run ? { eth: 25.4 * MB, wifi: 12.4 * MB, usb: 8.4 * MB } : {}, state: { type: run ? "running" : "done" }, single: false, sha256: run ? "" : "9f2c1b7ae05d4c83b1f6a27e8d3095c4410e6bb27f58d9a3c7e1504f8a6bd213", started: t0, seconds: done / (46.2 * MB), map, links: ["eth", "wifi", "usb"] };
};
if (q.get("view") === "split") downloads = [make(1, "linux-desktop-26.10-amd64.iso", 5.9 * GB, 0.58), make(2, "game-soundtrack-flac.zip", 1.2 * GB, 1)];

const answers: Record<string, (a: Record<string, unknown>) => unknown> = {
  about: () => ({ version: "1.0.0", os: "windows", autostart: false, downloadDir: "C:\\Users\\you\\Downloads" }),
  status: () => ({ at: Date.now(), fused, since: t0 - 47 * 60e3, port: 7799, proxyOn: fused, links: links(), open: fused ? 41 : 0, blocked: 128, vpn: q.get("vpn"), sharedLine: q.get("shared") === null ? [] : [["eth", "wifi"]], unseen: alerts.filter((a) => !a.seen && a.level !== "info").length, exact, downloads: downloads.filter((d) => d.state.type === "running").length } satisfies T.Status),
  fuse: ({ on }) => { fused = on as boolean; say("fused", fused); },
  config: () => structuredClone(cfg),
  set_config: ({ config }) => { Object.assign(cfg, config); },
  connections: () => [],
  apps: ({ days }) => apps(days as number),
  doors: () => doors,
  alerts: () => alerts.map((a) => ({ ...a })),
  alerts_seen: () => alerts.forEach((a) => (a.seen = true)),
  alerts_clear: () => { alerts.length = 0; },
  exact: async ({ on }) => { await wait(600); exact = on as boolean; },
  safety_check: async () => { await wait(900); return checks; },
  firewall_list: () => [],
  speed_test: async () => {
    const r = history[0], steps = r.links.flatMap((l) => [[l.id, "down", l.down], [l.id, "up", l.up]] as const).concat([["all", "down", r.down], ["all", "up", r.up]] as never);
    for (let s = 0; s < steps.length; s++) for (let k = 0; k <= 20; k++) { say("speed", { phase: steps[s][1], link: steps[s][0], mbps: steps[s][2] * Math.min(1, k / 6) * (0.94 + Math.random() * 0.1), progress: (s + k / 20) / steps.length }); await wait(90); }
    const n = { ...r, at: Date.now() };
    history = [n, ...history];
    return n;
  },
  speed_history: () => history,
  split_start: ({ url }) => {
    const id = Date.now(), name = String(url).split("/").pop() || "download";
    if (!/^https?:\/\//.test(String(url))) throw "That is not a web address.";
    let part = 0;
    downloads = [make(id, name, 1.4 * GB, 0), ...downloads];
    const t = setInterval(() => { part = Math.min(1, part + 0.012); downloads = downloads.map((d) => (d.id === id ? make(id, name, 1.4 * GB, part) : d)); if (part >= 1) clearInterval(t); }, 300);
    return id;
  },
  split_list: () => downloads,
  split_forget: ({ id }) => { downloads = downloads.filter((d) => d.id !== id); },
  pick_folder: () => null,
};
export const demo = {
  call: async (cmd: string, a: Record<string, unknown>) => answers[cmd]?.(a),
  on(e: string, f: (p: unknown) => void) { (ears[e] ??= []).push(f); return () => { ears[e] = ears[e].filter((x) => x !== f); }; },
};
