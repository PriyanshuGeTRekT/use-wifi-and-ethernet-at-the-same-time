<div align="center">

<img src="docs/icon.png" width="96" alt="LaneFuse icon">

# LaneFuse

**Use Wi-Fi and Ethernet at the same time, or Wi-Fi and phone data, for faster internet.**<br>
A free app for Windows, macOS and Linux that uses all your connections at once, and shows what every program sends and receives.

**[Download](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest)** · [Video guide](https://youtu.be/pzIuBsHKPsc) · [FAQ](#faq) · [Report a bug](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/issues/new?template=bug_report.yml)

[![Latest release](https://img.shields.io/github/v/release/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time?style=flat-square&color=3D8BFF)](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/total?style=flat-square&color=3D8BFF)](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases)
[![Stars](https://img.shields.io/github/stars/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time?style=flat-square&color=3D8BFF)](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/stargazers)
[![Forks](https://img.shields.io/github/forks/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time?style=flat-square&color=3D8BFF)](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/forks)
[![Views](https://hits.sh/github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time.svg?label=views&style=flat-square&color=3D8BFF)](https://hits.sh/github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/)
[![Build](https://img.shields.io/github/actions/workflow/status/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/build.yml?branch=main&style=flat-square&label=build)](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/actions/workflows/build.yml)
[![Last commit](https://img.shields.io/github/last-commit/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time?style=flat-square&color=3D8BFF)](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/commits/main)
[![License: MIT](https://img.shields.io/github/license/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time?style=flat-square&color=3D8BFF)](LICENSE)
<br>
![Windows | macOS | Linux](https://img.shields.io/badge/Windows%20%7C%20macOS%20%7C%20Linux-3D8BFF?style=flat-square)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-3D8BFF?style=flat-square&logo=rust)
![No admin](https://img.shields.io/badge/no-admin%20needed-3D8BFF?style=flat-square)
![No account](https://img.shields.io/badge/no-account-3D8BFF?style=flat-square)

<a href="https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest"><img src="docs/banner.png" width="100%" alt="LaneFuse: use Wi-Fi, Ethernet and phone data at the same time"></a>

</div>

## Why

Your computer can be on Ethernet and Wi-Fi together, or on Wi-Fi with a phone plugged in, but it only uses one of them. The other just waits. LaneFuse puts all of them to work at the same time.

It also answers a second question: which program is using all that data, and where does it go?

## What you get

- **All your connections at once.** Ethernet, Wi-Fi, a second Wi-Fi adapter, a phone over USB, a mobile modem. LaneFuse gives each new connection to the link with the most room.
- **One big download over all links.** Split download fetches different parts of one file over each link, puts them together and shows the checksum.
- **A speed test that measures the gain.** Each link alone, then all together. If combining doesn't help you, it says so.
- **Keeps going when a link fails.** New connections move to the links that still work, and come back when the link does.
- **Every app's data, in the open.** What each program sent and received today or in the last 30 days, who signed it, and which companies and countries it talks to, on a map. Block a program with one click on Windows.
- **Safety checks.** Is your Wi-Fi protected? Is someone posing as your router? Is something reading your encrypted traffic? Are ports open to other devices? Plus alerts for odd programs and large uploads.
- **Rules and data limits.** Prefer one link for a program or a site, block it, or stop using your phone after 20 GB.
- **Your settings come back.** LaneFuse puts your old proxy setting back when you turn it off, after a crash, and after a power cut.

## How much faster?

Measured on one Windows 11 PC with a 200 Mbps Ethernet line and a 100 Mbps Wi-Fi line from another provider:

| | Ethernet alone | Wi-Fi alone | LaneFuse |
|---|---|---|---|
| Many downloads at once (6 s, two rounds) | 262 and 200 Mbps | 103 and 102 Mbps | **359 and 359 Mbps** |
| One 782 MB file, two rounds | 31.8 and 30.0 s | not measured | **20.6 and 21.2 s** (Split download) |

So here it was about 40 to 80% faster than the better line, not double. Results vary: two runs of the app's own speed test on this PC gave 1.07 and 1.44 times the better line. You get close to double only when both lines are about equally fast. Small files gain nothing, because they are done before a second link can help.

**When it can't help:**

- **Both links use the same router and the same line.** Ethernet and Wi-Fi from one router share one internet connection. LaneFuse notices this and tells you. You need a second line, and your phone's mobile data is the easiest one.
- **One single connection.** A video call, a game or a normal browser download is one connection, and that can only travel over one link. Web pages, app stores, video and download managers open many. For one big file, use Split download.
- **Programs that ignore the system proxy.** LaneFuse works as a local proxy, which browsers and most apps follow. Many games and some launchers don't, so they stay on your main link.
- **Linux without GNOME.** LaneFuse can set the system proxy on GNOME, Cinnamon, Budgie, MATE and similar desktops. On KDE, Xfce and others, enter `127.0.0.1`, port `7799`, as the proxy yourself.

## Install

| System | Get it |
|---|---|
| Windows 10 / 11 (64-bit) | **[LaneFuse-Setup.exe](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest/download/LaneFuse-Setup.exe)**, or **[LaneFuse-Portable.exe](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest/download/LaneFuse-Portable.exe)** without installing |
| macOS 11 or newer (Apple silicon and Intel) | **[LaneFuse.dmg](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest/download/LaneFuse.dmg)** |
| Linux (64-bit) | **[LaneFuse.AppImage](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest/download/LaneFuse.AppImage)** or **[LaneFuse.deb](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest/download/LaneFuse.deb)** |
| Command line only | `lanefuse-cli` for each system on the [Releases page](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/latest) |
| Build from source | See [Build from source](#build-from-source) |

> **Windows SmartScreen:** LaneFuse isn't code-signed, so Windows may show *"Windows protected your PC"* the first time. Click **More info**, then **Run anyway**.
>
> **macOS:** the app isn't notarized by Apple. After the first try to open it, go to **System Settings > Privacy & Security** and click **Open Anyway**.
>
> Every download is built by [GitHub Actions](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/actions/workflows/build.yml) from the source in this repo. You can check that with `gh attestation verify LaneFuse-Setup.exe -R PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time`, and compare it with `SHA256SUMS.txt`.

## Quick start

1. **Connect both.** For example, plug in the Ethernet cable and also join a Wi-Fi network. For phone data, connect the phone by USB and turn on **USB tethering** (Android) or **Personal Hotspot** (iPhone). On Windows, an iPhone also needs Apple's free **Apple Devices** app.
2. **Open LaneFuse.** Each connection shows up as a coloured fibre.
3. **Press the round button.** The fibres join, and your traffic uses all of them.
4. **Run the speed test** to see what it gives you.

## Watch the guide

<a href="https://youtu.be/pzIuBsHKPsc"><img src="docs/video.jpg" width="560" alt="Watch the video guide: combine two internet connections"></a>

[Full guide](https://youtu.be/pzIuBsHKPsc) (from 24 December 2026) · [30-second Short](https://youtube.com/shorts/lMy-jasZMvM) (from 25 December 2026) · [Step-by-step setup on Windows 11](https://youtu.be/cXclmtIqR6k) (from 26 December 2026)

## Screenshots

**These screenshots use built-in sample data, not a real PC.**

<table>
<tr>
<td align="center" width="50%"><img src="docs/main.png" alt="Sample data: Ethernet, Wi-Fi and a phone combined to 347 Mbps"><br><sub>Three links working as one (sample data)</sub></td>
<td align="center" width="50%"><img src="docs/off-light.png" alt="Sample data: light theme with LaneFuse turned off"><br><sub>Turned off, light theme (sample data)</sub></td>
</tr>
<tr>
<td align="center"><img src="docs/speed.png" alt="Sample data: speed test with each link alone and all together"><br><sub>Speed test: the real gain (sample data)</sub></td>
<td align="center"><img src="docs/split.png" alt="Sample data: one file downloaded over three links"><br><sub>One file over all links (sample data)</sub></td>
</tr>
<tr>
<td align="center"><img src="docs/app.png" alt="Sample data: data use per app with a map of the countries it talks to"><br><sub>What an app sends, and where (sample data)</sub></td>
<td align="center"><img src="docs/safety.png" alt="Sample data: safety checks, alerts and open ports"><br><sub>Safety checks and alerts (sample data)</sub></td>
</tr>
</table>

## Features in detail

### Combine

| Mode | What it does |
|---|---|
| Fastest | New connections go to the link with the most room. LaneFuse measures each new network for about a second the first time (up to 40 MB, or 4 MB on a USB phone or modem) and keeps learning from real traffic. |
| Take turns | Each link in turn. |
| Quickest reply | Always the link that answers quickest. |
| Backup only | Stays on your main link and switches when it fails. |

Set a link to **Backup** to use it only when no other link works, or give it a daily or monthly data limit. If a site doesn't answer over your other links within a few seconds, the backup link is tried too. To keep a link out completely, switch it off. Banks, payment and sign-in pages stay on one link, because some sites sign you out when your address changes. Printers and other devices in your home are always reached directly.

### Apps

On Windows, LaneFuse can read the system's own data count without extra rights. That count misses some traffic, so the app labels it "at least". **Count exactly** starts a small helper with administrator rights (one Windows prompt) that counts every byte per program and per address. On macOS and Linux, LaneFuse adds up what each connection reports while it runs. On Linux that covers TCP only, so calls and HTTP/3 are missing there and the real figure can be higher.

Names of countries and companies come from tables inside the app. Nothing is looked up online.

### Safety

- Wi-Fi protection of each network
- A second device answering for your router's address
- Something between you and websites that swaps their certificates (some antivirus programs and company networks do this too)
- A DNS server that gives wrong answers
- A system proxy or changes in the hosts file that you may not know about
- The Windows firewall, and ports open to other devices
- Programs that aren't signed and run from a temporary or downloads folder

These checks find common problems. They don't replace an antivirus program.

### Name lookups

Keep your network's DNS, or use encrypted lookups through Cloudflare, Quad9 (refuses known malware sites) or AdGuard (refuses known ad and tracking sites) for everything that goes through LaneFuse.

### Command line

```
lanefuse-cli links            the connections it found
lanefuse-cli run              combine them: SOCKS5 and HTTP proxy at 127.0.0.1:7799
lanefuse-cli run --system-proxy
lanefuse-cli test             each link alone, then together
lanefuse-cli get URL          one file over all links
lanefuse-cli apps             data use per program
lanefuse-cli check            the safety checks
```

Add `--json` to `links`, `test`, `apps` or `check` for output that scripts can read.

## What was tested

- **On a real PC** (Windows 11, Ethernet and Wi-Fi from two providers): combining, the speeds above, Split download with checksums, rules, blocking a site, UDP, per-app counting, the safety checks, and getting the proxy setting back after the app was killed.
- **On every change, automatically:** [two links of 80 and 40 Mbps on Linux](tests/two-links.sh) that must add up, survive losing one link in the middle of a download, and use it again when it returns. Both links are also unplugged and plugged in again during a download. The backup link, the data limit and the hosts file are checked there too. On [Windows](tests/windows.ps1), [macOS 15 on Intel](tests/mac.sh) and [Linux](tests/linux.sh): opening the window, setting the real system proxy and putting it back after a crash, and comparing the byte count with a download of known size. On Windows also the firewall block, the installer and the uninstaller.
- **Not tested yet:** Windows 10, Macs with Apple silicon, a real Mac or Linux PC with two connections, two Wi-Fi adapters, a phone over USB, a mobile modem, and Windows on ARM. Reports are welcome in [Discussions](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/discussions).

## FAQ

**Can I use Wi-Fi and Ethernet at the same time on Windows 10 and 11?**
Yes. Windows stays connected to both but sends everything over one. LaneFuse uses both.

**Will it double my internet speed?**
If both lines are about equally fast and you load many things at once, nearly. If one is much faster, you gain about what the slower one adds. If both come from the same router and line, you gain nothing.

**Can I combine mobile data and Wi-Fi?**
Yes. Connect the phone by USB cable and turn on tethering, so the phone becomes a second connection. Set a data limit for it in LaneFuse.

**Can I use two Wi-Fi networks at once?**
You need two Wi-Fi adapters, for example a cheap USB one. Windows can then join a different network on each.

**Does it lower my ping in games?**
No. A game is one connection on one link. "Quickest reply" can pick the better link for programs that follow the system proxy, but most games don't.

**Do I need to change metrics or bridge the connections?**
No. Changing the interface metric only chooses which link is used. Bridging joins networks, it doesn't add their speeds.

**Is it a VPN?**
No. Your traffic goes straight to its destination, and websites see the normal address of the link they were reached over. That also means LaneFuse can't speed up a single connection. Services such as Speedify can, by sending your traffic through their own servers.

**Can I use it together with my VPN?**
Not at the same time. LaneFuse sends connections straight out through your real networks, so they would go around the VPN. It warns you when it sees one. Keep LaneFuse off while you need the VPN.

**Is it safe?**
It is open source, needs no account and has no tracking. The proxy only accepts programs on your own computer. A program that a Windows firewall rule blocks completely stays blocked. Narrower rules (for some ports, addresses or networks) and company policies don't apply to traffic through LaneFuse.

## Troubleshooting

- **A site signs me out or behaves oddly.** Add a rule that sends the site over one link (**Rules**). Another link is used only if that one doesn't answer.
- **An app doesn't use both links.** It may ignore the system proxy. If it has its own proxy setting, enter SOCKS5 `127.0.0.1`, port `7799`.
- **"These links share one internet line".** Both go through the same router. Use a second line, such as your phone.
- **A second network is missing.** Check that it has internet by itself. VPNs and virtual adapters are left out on purpose.
- **Wi-Fi is gone after a restart.** Windows may leave Wi-Fi disconnected while the Ethernet cable is plugged in. Join the network again.
- **The internet doesn't work after an unusual shutdown.** Start LaneFuse once, or run `lanefuse-cli restore-proxy`.

## Privacy

No account, no telemetry, no ads. App history and settings stay in a `LaneFuse` folder in your user profile (`%APPDATA%` on Windows, `~/Library/Application Support` on macOS, `~/.config` on Linux).

LaneFuse itself connects to:

| Where | Why |
|---|---|
| `1.1.1.1`, `8.8.8.8`, `9.9.9.9` | A short connection to see if each link works |
| `speed.cloudflare.com` | Speed tests, and which provider each link uses |
| `*.hetzner.com` test servers | Speed tests when Cloudflare is busy |
| `www.cloudflare.com` | The check for swapped certificates |
| Your networks' own DNS servers | Names of the sites you open through LaneFuse, unless you choose encrypted lookups. The safety check also asks for two well-known names and a made-up one (`lanefuse-` and random letters), to see if they answer honestly |
| Cloudflare, Quad9 or AdGuard DNS | Only if you choose one of them |

## Build from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22.12 or newer, and on Linux the [Tauri packages](https://v2.tauri.app/start/prerequisites/).

```
git clone https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time.git
cd use-wifi-and-ethernet-at-the-same-time
npm ci
npx tauri build
```

The app is in `target/release`. For the command line tool alone: `cargo build --release -p lanefuse-cli`.

## More free tools by PriyanshuGeTRekT

| Tool | What it does |
|---|---|
| [PingPulse](https://github.com/PriyanshuGeTRekT/PingPulse) | Live ping, jitter and packet loss: is it your Wi-Fi or your provider? |
| [SleepWhenDone](https://github.com/PriyanshuGeTRekT/shutdown-pc-when-download-finishes) | Shut down or sleep when a download finishes |
| [SleepSleuth](https://github.com/PriyanshuGeTRekT/why-wont-my-pc-sleep-windows) | Find out why your PC won't sleep and what woke it |
| [Solstice](https://github.com/PriyanshuGeTRekT/solstice-pc-game-streaming-sunshine-moonlight) | One-click PC game streaming to a handheld |
| [SoundFlip](https://github.com/PriyanshuGeTRekT/SoundFlip) | Switch audio output with one hotkey |
| [MonitorPin](https://github.com/PriyanshuGeTRekT/open-app-on-specific-monitor-windows) | Make any app open on the monitor you choose |
| [DingDetective](https://github.com/PriyanshuGeTRekT/find-usb-device-disconnect-sound-windows) | Find the device behind the random USB sound |
| [MicLock](https://github.com/PriyanshuGeTRekT/lock-microphone-volume-windows) | Stop apps from changing your microphone volume |
| [Brightness Tray](https://github.com/PriyanshuGeTRekT/Universal-Monitor-Brightness-control) | Brightness slider for every monitor |
| [Claude Profile Switcher](https://github.com/PriyanshuGeTRekT/Claude-Code-Desktop-Switcher) | Several Claude desktop accounts at once (unofficial) |

## Star history

<a href="https://star-history.com/#PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time&type=Date&theme=dark">
    <img alt="Star history chart" src="https://api.star-history.com/svg?repos=PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time&type=Date" width="600">
  </picture>
</a>

## Contributing

Bug reports, ideas and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). For security problems, see [SECURITY.md](SECURITY.md).

## Credits

Built with [Tauri](https://tauri.app), [Tokio](https://tokio.rs), [rustls](https://github.com/rustls/rustls) and [React](https://react.dev). Address tables from [ip-location-db](https://github.com/sapics/ip-location-db) (public domain), map from [Natural Earth](https://www.naturalearthdata.com) (public domain), typeface [Archivo](https://github.com/Omnibus-Type/Archivo) (SIL Open Font License).

## License

[MIT](LICENSE) © 2026 PriyanshuGeTRekT
