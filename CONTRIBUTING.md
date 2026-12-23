# Contributing to LaneFuse

Thanks for helping out. Bug reports, ideas and pull requests are all welcome. Reports from Macs and Linux PCs with two
connections, two Wi-Fi adapters and phones over USB are especially useful, because those haven't been tested yet.

## Build

You need [Rust](https://rustup.rs) and [Node.js](https://nodejs.org) 22.12 or newer. On Linux, also the
[Tauri packages](https://v2.tauri.app/start/prerequisites/).

```
npm ci
npx tauri dev                          the app, with live reload
npm run dev                            only the window, in a browser at localhost:5199, with sample data
cargo test -p lanefuse-engine          unit tests
cargo run -p lanefuse-cli -- links     the command line tool
```

Set `LANEFUSE_HOME` to an empty folder to keep test settings apart from your own. On Windows, also set
`LANEFUSE_PROXY_KEY` (for example to `Software\LaneFuseTest`) so that your real proxy setting isn't touched.

## Where things are

| Folder | What |
|---|---|
| `crates/engine` | Everything that isn't a window: links, balancing, proxy, DNS, split downloads, app monitor, safety checks |
| `crates/cli` | The command line tool |
| `src-tauri` | The desktop shell: window, tray, commands for the window |
| `ui` | The window (React, hand-written CSS, one WebGL shader in `braid.ts`) |
| `tests` | Real tests that CI runs on Windows, macOS and Linux. They change system settings, so run them only on a throwaway machine |
| `tools` | Makes the icon, the map, the address tables and the README pictures |

## Style

- Don't run `cargo fmt` on the whole project: long, dense lines are on purpose here. Format what you change by hand.
- Keep the wording honest. If a number is a lower bound, say "at least". If combining doesn't help, say so.
- No telemetry and no new servers to contact without a line in the README's Privacy table.
- Every link keeps its colour, and a colour never stands alone: add a name or an icon.

## Reporting bugs

Use the [bug report form](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/issues/new?template=bug_report.yml).

**Privacy reminder:** issues are public. Replace your user name with `USERNAME`, and remove IP addresses, network names and
programs you don't want to show. For security problems, see [SECURITY.md](SECURITY.md).
