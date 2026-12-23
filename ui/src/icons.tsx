import type { ReactNode } from "react";
const P: Record<string, ReactNode> = {
  fuse: <><path d="M2.5 6c5 0 6 8 10 8h5" /><path d="M2.5 14c5 0 6-8 10-8h5" /></>,
  speed: <><path d="M3 15a7.5 7.5 0 1 1 14 0" /><path d="m10 12 3.5-4.5" /></>,
  split: <><path d="M10 2.5v9m0 0L6.5 8M10 11.5 13.5 8" /><path d="M3 13.5v3h3.5m3 0h2m3 0H17v-3" /></>,
  apps: <><rect x="3" y="3" width="5.5" height="5.5" rx="1.5" /><rect x="11.5" y="3" width="5.5" height="5.5" rx="1.5" /><rect x="3" y="11.5" width="5.5" height="5.5" rx="1.5" /><path d="M11.5 14.25h5.5M14.25 11.5V17" /></>,
  safety: <><path d="M10 2.5 4 4.8v4.7c0 3.8 2.5 6.6 6 8 3.5-1.4 6-4.2 6-8V4.8z" /><path d="m7.4 9.9 1.9 1.9 3.4-3.7" /></>,
  rules: <><path d="M3 5.5h8m4 0h2M3 10h2m4 0h8M3 14.5h7m4 0h3" /><circle cx="13" cy="5.5" r="1.8" /><circle cx="7" cy="10" r="1.8" /><circle cx="12" cy="14.5" r="1.8" /></>,
  settings: <><circle cx="10" cy="10" r="2.6" /><path d="M10 2.8v2M10 15.2v2M2.8 10h2M15.2 10h2M4.9 4.9l1.4 1.4M13.7 13.7l1.4 1.4M15.1 4.9l-1.4 1.4M6.3 13.7l-1.4 1.4" /></>,
  ethernet: <><rect x="3" y="4" width="14" height="12" rx="2" /><path d="M6.5 16v-3.5h7V16M7 7v2m2-2v2m2-2v2m2-2v2" /></>,
  wifi: <><path d="M2.5 7.8a11 11 0 0 1 15 0M5 10.7a7.3 7.3 0 0 1 10 0M7.5 13.5a3.7 3.7 0 0 1 5 0" /><circle cx="10" cy="16" r=".6" fill="currentColor" /></>,
  phone: <><rect x="5.5" y="2.5" width="9" height="15" rx="2" /><path d="M9 15h2" /></>,
  mobile: <path d="M4 16.5v-3m4 3v-6m4 6v-9m4 9v-13" />,
  other: <><circle cx="10" cy="10" r="7" /><path d="M3 10h14M10 3c4 4 4 10 0 14M10 3c-4 4-4 10 0 14" /></>,
  power: <><path d="M10 2.8v6.4" /><path d="M5.6 5.4a6.6 6.6 0 1 0 8.8 0" /></>,
  ok: <><circle cx="10" cy="10" r="7.2" /><path d="m6.9 10.2 2.2 2.2 4.1-4.5" /></>,
  warn: <><path d="M10 3 2.5 16.5h15z" /><path d="M10 8.3v3.7m0 2.2v.1" /></>,
  danger: <><path d="M7 2.8h6l4.2 4.2v6L13 17.2H7L2.8 13V7z" /><path d="M10 6.5v4.3m0 2.4v.1" /></>,
  note: <><circle cx="10" cy="10" r="7.2" /><path d="M10 9.2v4.3M10 6.5v.1" /></>,
  unknown: <><circle cx="10" cy="10" r="7.2" /><path d="M7.9 7.8a2.2 2.2 0 1 1 3 2.3c-.6.3-.9.7-.9 1.5m0 2v.1" /></>,
  close: <path d="m5 5 10 10M15 5 5 15" />, search: <><circle cx="9" cy="9" r="5.5" /><path d="m13.2 13.2 3.6 3.6" /></>,
  block: <><circle cx="10" cy="10" r="7" /><path d="m5.2 5.2 9.6 9.6" /></>, folder: <path d="M2.5 15.5v-11h5l2 2.2h8v8.8z" />, down: <path d="M10 3.5v13m0 0-4.5-4.5M10 16.5l4.5-4.5" />, up: <path d="M10 16.5v-13m0 0L5.5 8M10 3.5 14.5 8" />,
};
export const Icon = ({ name, size = 18 }: { name: string; size?: number }) => (
  <svg className="icon" viewBox="0 0 20 20" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{P[name] ?? P.other}</svg>
);
