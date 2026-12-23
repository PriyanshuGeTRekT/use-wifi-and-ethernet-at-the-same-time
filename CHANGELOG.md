# Changelog

All notable changes to LaneFuse are listed here.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.0.0] - 2026-12-23

### Added
- **Combine**: a local proxy that spreads connections over Ethernet, Wi-Fi, phones and mobile modems, with four ways to share them, backup links and data limits.
- **Split download**: one file over all links at once, with checksum.
- **Speed test**: each link alone, then together, with the measured gain.
- **Apps**: data use per program, publisher, addresses, companies and countries, with exact counting on request on Windows and one-click blocking in the Windows firewall. Programs that a firewall rule blocks completely can't get out through LaneFuse either.
- **Safety**: checks of your networks and computer, alerts, and a list of ports open to other devices.
- **Rules** for programs and sites, and encrypted name lookups.
- A command line tool for all of it.

### Known limits
- Programs that ignore the system proxy, such as many games, stay on the main link.
- A single connection can't be split over links. Split download does it for files.
- Not tested yet on Windows 10, on Macs with Apple silicon, on a real Mac or Linux PC with two connections, with two Wi-Fi adapters, or with a phone over USB.
- The downloads aren't code-signed.

[Unreleased]: https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/PriyanshuGeTRekT/use-wifi-and-ethernet-at-the-same-time/releases/tag/v1.0.0
