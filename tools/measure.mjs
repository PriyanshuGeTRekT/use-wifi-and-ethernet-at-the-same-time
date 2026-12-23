// Steady download speed over a few seconds, the way a browser or Steam loads: many connections at once.
// Every request asks for the first 25 MB of URL (a file on a fast server).
// node tools/measure.mjs <label> <seconds> <lanes> <curl args...>
import { spawn } from "node:child_process";
const [label, secs, lanes, ...args] = process.argv.slice(2);
const end = Date.now() + secs * 1000;
let bytes = 0, fails = 0;
const one = () => new Promise((ok) => {
  const left = (end - Date.now()) / 1000;
  const c = spawn("curl", ["-s", "-o", process.platform === "win32" ? "NUL" : "/dev/null", "-w", "%{http_code} %{size_download}", "--max-time", left.toFixed(2), "-r", "0-24999999", ...args, process.env.URL ?? "https://dl.google.com/go/go1.25.0.windows-amd64.zip"]);
  let o = "";
  c.stdout.on("data", (d) => (o += d));
  c.on("close", () => { const [code, n] = o.split(" "); if (code === "200" || code === "206") bytes += +n; else fails++; ok(); });
});
await Promise.all(Array.from({ length: +lanes }, async () => { while (end - Date.now() > 300 && fails < 20) await one(); }));
console.log(`${label.padEnd(22)} ${(bytes * 8e-6 / secs).toFixed(0).padStart(5)} Mbps  (${(bytes / 1e6).toFixed(0)} MB, ${fails} failed)`);
