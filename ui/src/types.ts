// Mirrors the structs of the Rust engine.
export type Kind = "ethernet" | "wifi" | "phone" | "mobile" | "other";
export type Mode = "fastest" | "even" | "lowLatency" | "failover";
export type Dns = "network" | "cloudflare" | "quad9" | "adGuard";
export interface LinkPrefs { enabled: boolean; role: "always" | "backup"; capBytes: number; capPeriod: "day" | "month" }
export interface Link {
  id: string; name: string; detail: string; kind: Kind; ip: string; gateway: string | null; dns: string[]; linkMbps: number; isDefault: boolean;
  prefs: LinkPrefs; up: boolean; ping: number | null; jitter: number; loss: number; pings: (number | null)[];
  rxRate: number; txRate: number; fusedRx: number; fusedTx: number; conns: number; used: number; capped: boolean; capacity: number;
  public: { ip: string; country: string; isp: string } | null;
}
export interface Status { at: number; fused: boolean; since: number; port: number; proxyOn: boolean; links: Link[]; open: number; blocked: number; sharedLine: string[][]; vpn: string | null; unseen: number; exact: boolean; downloads: number }
export type Action = { type: "block" } | { type: "use"; link: string };
export interface Rule { target: "app" | "site"; value: string; action: Action }
export interface Config {
  port: number; mode: Mode; dns: Dns; steadyLogins: boolean; systemProxy: boolean; fuseOnStart: boolean; links: Record<string, LinkPrefs>; rules: Rule[];
  alerts: { newApp: boolean; riskyApp: boolean; network: boolean; upload: boolean; uploadMb: number }; theme: "dark" | "light" | "system"; closeToTray: boolean; downloadDir: string;
}
export interface Conn { id: number; app: string; path: string; host: string; port: number; udp: boolean; link: string; ip: string | null; country: string; started: number; rx: number; tx: number; rate: number; state: "open" | "closed" | "blocked" | "failed" }
export interface Peer { ip: string; port: number; host: string; country: string; org: string; count: number; udp: boolean; rx: number; tx: number }
export type Trust = "signed" | "unsigned" | "unknown";
export interface AppRow { id: string; name: string; file: string; path: string; publisher: string; trust: Trust; icon: string; oddPlace: boolean; rxRate: number; txRate: number; rx: number; tx: number; byLink: Record<string, [number, number]>; conns: number; peers: Peer[]; firstSeen: number; online: boolean }
export interface Door { port: number; udp: boolean; app: string; path: string; trust: Trust; service: string; risky: boolean }
export interface Alert { id: number; at: number; level: "info" | "warn" | "danger"; kind: string; title: string; text: string; app: string; seen: boolean }
export type Verdict = "good" | "unknown" | "note" | "warn" | "danger";
export interface Check { id: string; verdict: Verdict; title: string; text: string }
export interface LinkResult { id: string; name: string; kind: Kind; down: number; up: number; ping: number; jitter: number; busyPing: number }
export interface Report { at: number; links: LinkResult[]; down: number; up: number; bytes: number; shared: boolean; server: string }
export interface Sample { phase: "ping" | "down" | "up"; link: string; mbps: number; progress: number }
export interface Download { id: number; url: string; name: string; path: string; size: number; done: number; rate: number; byLink: Record<string, number>; rateByLink: Record<string, number>; state: { type: "starting" | "running" | "done" | "stopped" } | { type: "failed"; text: string }; single: boolean; sha256: string; started: number; seconds: number; map: number[]; links: string[] }
export interface About { version: string; os: string; autostart: boolean; downloadDir: string }
