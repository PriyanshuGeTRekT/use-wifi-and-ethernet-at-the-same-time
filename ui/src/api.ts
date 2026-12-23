import type * as T from "./types";
import { demo } from "./demo";

const inApp = "__TAURI_INTERNALS__" in window;
/** Without the app around it (in a browser) the window shows sample data. */
export const isDemo = !inApp;

async function call<R>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  if (!inApp) return (await demo.call(cmd, args ?? {})) as R;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<R>(cmd, args);
}
/** Returns a function that stops listening. */
export function on<P>(event: "speed" | "alert" | "fused", f: (p: P) => void): () => void {
  if (!inApp) return demo.on(event, f as (p: unknown) => void);
  let stop = () => {}, gone = false;
  import("@tauri-apps/api/event").then(({ listen }) => listen<P>(event, (e) => f(e.payload))).then((u) => (gone ? u() : (stop = u)));
  return () => { gone = true; stop(); };
}

export const api = {
  about: () => call<T.About>("about"),
  /** Keeps the last error of the window in a file, for bug reports and for the tests. */
  broke: (text: string) => call<void>("broke", { text }),
  status: () => call<T.Status>("status"),
  fuse: (on: boolean) => call<void>("fuse", { on }),
  config: () => call<T.Config>("config"),
  setConfig: (config: T.Config) => call<void>("set_config", { config }),
  connections: () => call<T.Conn[]>("connections"),
  closeConnection: (id: number) => call<void>("close_connection", { id }),
  apps: (days: number) => call<T.AppRow[]>("apps", { days }),
  doors: () => call<T.Door[]>("doors"),
  alerts: () => call<T.Alert[]>("alerts"),
  alertsSeen: () => call<void>("alerts_seen"),
  alertsClear: () => call<void>("alerts_clear"),
  exact: (on: boolean) => call<void>("exact", { on }),
  safety: () => call<T.Check[]>("safety_check"),
  firewallBlock: (path: string, block: boolean) => call<void>("firewall_block", { path, block }),
  firewallList: () => call<string[]>("firewall_list"),
  speedTest: () => call<T.Report>("speed_test"),
  speedHistory: () => call<T.Report[]>("speed_history"),
  splitStart: (url: string) => call<number>("split_start", { url }),
  splitList: () => call<T.Download[]>("split_list"),
  splitStop: (id: number) => call<void>("split_stop", { id }),
  splitForget: (id: number) => call<void>("split_forget", { id }),
  splitShow: (id: number) => call<void>("split_show", { id }),
  revealApp: (path: string) => call<void>("reveal_app", { path }),
  pickFolder: () => call<string | null>("pick_folder"),
  setAutostart: (on: boolean) => call<void>("set_autostart", { on }),
  openPage: (page: "bug" | "releases" | "repo") => call<void>("open_page", { page }),
};
