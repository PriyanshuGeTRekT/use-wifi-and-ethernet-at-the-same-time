#!/usr/bin/env bash
# Real tests on macOS, for a throwaway machine only: they change the system proxy.
set -euo pipefail
[ -n "${CI:-}" ] || { echo "This changes the system proxy. Run it in CI."; exit 1; }
CLI=$PWD/$1; APP=$PWD/$2; mkdir -p "$3" home; export LANEFUSE_HOME=$PWD/home
fail() { echo "FAILED: $*"; exit 1; }
same() { [ "$2" = "$3" ] || fail "$1: got '$2', expected '$3'"; echo "ok   $1"; }
echo "== links"; "$CLI" links
DEV=$(route -n get default | awk '/interface:/{print $2}')
SVC=$(networksetup -listnetworkserviceorder | grep -B1 "Device: $DEV)" | head -1 | sed 's/^([0-9*]*) //')
state() { networksetup -getwebproxy "$SVC"; networksetup -getsecurewebproxy "$SVC"; networksetup -getsocksfirewallproxy "$SVC"; networksetup -getproxybypassdomains "$SVC"; }
echo "== the system proxy of $SVC, set and put back"
networksetup -setwebproxy "$SVC" old.example 8080; networksetup -setwebproxystate "$SVC" on; BEFORE=$(state)
"$CLI" run --system-proxy --seconds 12 & sleep 7
networksetup -getsecurewebproxy "$SVC" | grep -q "Port: 7799" || { state; fail "the proxy was not set"; }; echo "ok   proxy points at LaneFuse"
same "traffic goes through" "$(curl -s -o /dev/null -w '%{http_code}' --proxy socks5h://127.0.0.1:7799 https://www.gstatic.com/generate_204)" 204
wait; same "put back after a normal end" "$(state)" "$BEFORE"
"$CLI" run --system-proxy & P=$!; sleep 7; kill -9 $P; sleep 5; same "put back after a crash" "$(state)" "$BEFORE"
networksetup -setwebproxystate "$SVC" off
echo "== counting"
"$CLI" apps --exact 20 --json > apps.json & sleep 5
curl -s -o /dev/null --limit-rate 5M -r 0-49999999 https://dl.google.com/android/repository/android-ndk-r27c-windows.zip; wait
python3 - <<'P'
import json
a = [x for x in json.load(open("apps.json")) if x["file"] == "curl"]
print("counted", a and a[0]["rx"], "bytes for a download of 50000000")
assert a and 45_000_000 <= a[0]["rx"] <= 52_500_000, [(x["name"], x["rx"]) for x in json.load(open("apps.json"))][:12]
P
echo "== safety"; "$CLI" check
echo "== the window"
"$APP" & P=$!; sleep 15; kill -0 $P || fail "the app closed by itself"; screencapture -x "$3/mac.png" || echo "no picture"; kill $P
[ ! -e "$LANEFUSE_HOME/window-error.txt" ] || { cat "$LANEFUSE_HOME/window-error.txt"; fail "a page in the window broke"; }; echo "ok   no page broke"
echo "== all good"
