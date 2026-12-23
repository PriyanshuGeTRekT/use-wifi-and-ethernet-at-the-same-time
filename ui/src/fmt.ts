const pick = (n: number, units: string[]) => {
  let i = 0;
  while (n >= 999.5 && i < units.length - 1) { n /= 1000; i++; }
  return [n >= 99.5 || i === 0 ? Math.round(n).toString() : n.toFixed(n >= 9.95 ? 0 : 1), units[i]] as const;
};
/** 1234567 -> "1.2 MB" */
export const bytes = (n: number) => pick(n, ["B", "KB", "MB", "GB", "TB"]).join(" ");
/** Bytes per second -> ["94", "Mbps"] */
export const speed = (perSec: number) => pick((perSec * 8) / 1e6 >= 0.95 ? (perSec * 8) / 1e6 : 0, ["Mbps", "Gbps"]);
export const small = (perSec: number) => (perSec < 100 ? "" : `${bytes(perSec)}/s`);
export const mbps = (m: number) => (m >= 995 ? `${(m / 1000).toFixed(2)} Gbps` : `${m < 10 ? m.toFixed(1) : Math.round(m)} Mbps`);
export const ago = (t: number) => {
  const s = Math.max(0, (Date.now() - t) / 1000);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return new Date(t).toLocaleDateString(undefined, { day: "numeric", month: "short" });
};
export const when = (t: number) => new Date(t).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
export const span = (s: number) => (s < 60 ? `${Math.max(0, Math.round(s))} s` : s < 3600 ? `${Math.floor(s / 60)} min ${Math.round(s % 60)} s` : `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`);
const names = new Intl.DisplayNames(["en"], { type: "region" });
export const country = (c: string) => { try { return c ? names.of(c) ?? c : ""; } catch { return c; } };
