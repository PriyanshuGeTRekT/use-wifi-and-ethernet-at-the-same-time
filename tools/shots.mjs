// Makes the pictures in docs/ from the built-in sample data. Needs `npm run dev` running and Edge or Chrome.
// node tools/shots.mjs [browser.exe]
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const exe = process.argv[2] ?? "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", port = 9444, dir = mkdtempSync(join(tmpdir(), "shots-"));
const b = spawn(exe, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${dir}`, "--hide-scrollbars", "--no-first-run", "--guest", "--disable-sync", "about:blank"], { stdio: "ignore" });
let t; for (let i = 0; i < 60 && !t; i++) { try { t = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((x) => x.type === "page"); } catch {} await new Promise((r) => setTimeout(r, 250)); }
const ws = new WebSocket(t.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
let id = 0; const wait = new Map(); ws.onmessage = (m) => { const d = JSON.parse(m.data); wait.get(d.id)?.(d.result); };
const send = (method, params = {}) => new Promise((r) => { wait.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
const shots = [["main", "", 1240, 820], ["off-light", "?off&theme=light", 1240, 820], ["speed", "?view=speed", 1240, 640], ["split", "?view=split", 1240, 640], ["apps", "?view=apps", 1240, 820], ["app", "?view=apps", 1240, 900, "document.querySelectorAll('.applist tbody tr')[1].click()"], ["safety", "?view=safety", 1240, 820], ["rules", "?view=rules&theme=light", 1240, 640]];
for (const [name, q, width, height, js] of shots) {
  await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1.5, mobile: false });
  await send("Page.navigate", { url: `http://localhost:5199/${q}` });
  await new Promise((r) => setTimeout(r, 2600));
  if (js) { await send("Runtime.evaluate", { expression: js }); await new Promise((r) => setTimeout(r, 900)); }
  writeFileSync(`docs/${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64"));
  console.log(name);
}
await send("Browser.close").catch(() => {});
b.kill(); setTimeout(() => { try { rmSync(dir, { recursive: true, force: true }); } catch {} process.exit(); }, 1500);
