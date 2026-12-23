# Security policy

## Supported versions

| Version | Supported |
|---|---|
| 1.0.x (latest release) | Yes |
| Older builds | No, please update to the latest release |

## Reporting a vulnerability

Please **don't** open a public issue for security problems. Report it privately:
[Report a vulnerability](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/security/advisories/new)
(the **Security** tab, then **Report a vulnerability**).

Include what you found, how to reproduce it, and which version you used. A fix is released before the details are made
public, and you get credit in the release notes if you want it.

## What LaneFuse can do on your computer

- It listens on `127.0.0.1` only, so other devices can't use the proxy.
- It changes the system proxy setting while it is on, and puts the old one back. A copy is saved first, a second small process
  watches for a crash, and a one-time login entry covers a power cut.
- It runs with normal rights. Windows asks for permission in two cases: **Count exactly** (a helper that only reads network
  events) and **Block it** (one rule in the Windows firewall).
- It doesn't decrypt anything. It sees where connections go and how much they carry. For old unencrypted `http://` pages it
  also reads the request header, because a proxy has to pass that on.
- Its own HTTPS connections trust Mozilla's certificate list, not the computer's.

Only download LaneFuse from this repository's [Releases page](https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases). Each file has a build
attestation: `gh attestation verify FILE -R PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time`.
