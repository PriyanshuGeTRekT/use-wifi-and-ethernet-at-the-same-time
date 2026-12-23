**LaneFuse uses Wi-Fi, Ethernet and phone data at the same time, and shows what every program does online.**

![LaneFuse with three connections combined (sample data)](https://raw.githubusercontent.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/main/docs/main.png)

| System | Download |
|---|---|
| Windows 10 / 11 | [LaneFuse-Setup.exe](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/LaneFuse-Setup.exe) or [LaneFuse-Portable.exe](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/LaneFuse-Portable.exe) |
| macOS 11+ | [LaneFuse.dmg](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/LaneFuse.dmg) |
| Linux | [LaneFuse.AppImage](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/LaneFuse.AppImage) or [LaneFuse.deb](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/LaneFuse.deb) |
| Command line only | [Windows](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/lanefuse-cli.exe), [macOS](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/lanefuse-cli-macos), [Linux](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/download/v1.0.0/lanefuse-cli-linux) |

### What's in it
- Combines Ethernet, Wi-Fi, phones and mobile modems, and moves to another link when one fails
- Downloads one file over all links at once
- Speed test that shows the real gain
- Data use per program, with publisher, countries and one-click blocking on Windows
- Safety checks, alerts, rules and data limits

### Good to know
- `SHA256SUMS.txt` lists the checksum of every download.
- You need two different internet lines. Ethernet and Wi-Fi from the same router share one line.
- Programs that ignore the system proxy, such as many games, stay on your main link.
- On Linux, LaneFuse sets the system proxy by itself on GNOME-based desktops. On KDE, Xfce and others, enter `127.0.0.1`, port `7799`.
- The files aren't code-signed. On Windows, click **More info**, then **Run anyway**. On macOS, use **Open Anyway** in Privacy & Security.
- Not tested yet on Windows 10, on Macs with Apple silicon, on a real Mac or Linux PC with two connections, with two Wi-Fi adapters, with a phone over USB, with a mobile modem, or on Windows on ARM. Please tell us how it goes in [Discussions](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/discussions).
