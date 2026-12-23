#!/usr/bin/env bash
# Real tests on Linux with GNOME's proxy settings, in a session of their own.
set -euo pipefail
CLI=$PWD/$1; APP=$PWD/$2; mkdir -p "$3" home; export LANEFUSE_HOME=$PWD/home OUT=$PWD/$3 CLI APP
echo "== links"; "$CLI" links
export XDG_CONFIG_HOME=$PWD/home/config XDG_CURRENT_DESKTOP=GNOME; mkdir -p "$XDG_CONFIG_HOME"
dbus-run-session -- bash -euo pipefail -c '
fail() { echo "FAILED: $*"; exit 1; }
state() { gsettings list-recursively org.gnome.system.proxy | sort; }
gsettings set org.gnome.system.proxy.http host old.example; gsettings set org.gnome.system.proxy.http port 8080; BEFORE=$(state)
echo "== the system proxy, set and put back"
"$CLI" run --system-proxy --seconds 12 & sleep 7
[ "$(gsettings get org.gnome.system.proxy mode)" = "'"'manual'"'" ] || fail "the proxy was not set"; echo "ok   proxy points at LaneFuse"
[ "$(curl -s -o /dev/null -w "%{http_code}" --proxy socks5h://127.0.0.1:7799 https://www.gstatic.com/generate_204)" = 204 ] || fail "no traffic"; echo "ok   traffic goes through"
wait; [ "$(state)" = "$BEFORE" ] || fail "not put back"; echo "ok   put back after a normal end"
"$CLI" run --system-proxy & P=$!; sleep 7; kill -9 $P; sleep 5; [ "$(state)" = "$BEFORE" ] || fail "not put back after a crash"; echo "ok   put back after a crash"
echo "== the window"
Xvfb :7 -screen 0 1280x860x24 & sleep 2; export DISPLAY=:7
"$APP" & P=$!; sleep 18; kill -0 $P || fail "the app closed by itself"; import -window root "$OUT/linux.png"; kill $P
'
echo "== counting"
"$CLI" apps --exact 20 --json > apps.json & sleep 5
curl -s -o /dev/null --limit-rate 10M -r 0-49999999 https://dl.google.com/android/repository/android-ndk-r27c-windows.zip; wait
python3 - <<'P'
import json
a = [x for x in json.load(open("apps.json")) if x["file"] == "curl"]
print("counted", a and a[0]["rx"], "bytes for a download of 50000000")
assert a and 45_000_000 <= a[0]["rx"] <= 52_500_000, [(x["name"], x["rx"]) for x in json.load(open("apps.json"))][:12]
P
echo "== safety"; "$CLI" check
echo "== all good"
