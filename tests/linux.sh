#!/usr/bin/env bash
# Real tests on Linux with GNOME's proxy settings, in a session of their own.
set -euo pipefail
CLI=$PWD/$1; APP=$PWD/$2; mkdir -p "$3" home; export LANEFUSE_HOME=$PWD/home OUT=$PWD/$3 IMAGE=$(realpath $4) CLI APP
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
"$APP" & P=$!; sleep 18; kill -0 $P || fail "the app closed by itself"; import -window root "$OUT/linux.png"; kill $P; sleep 3
[ ! -e "$LANEFUSE_HOME/window-error.txt" ] || { cat "$LANEFUSE_HOME/window-error.txt"; fail "a page in the window broke"; }; echo "ok   no page broke"
echo "== the AppImage"
export HOME=$PWD/home/user APPIMAGE_EXTRACT_AND_RUN=1; mkdir -p "$HOME"; echo "{\"fuseOnStart\":true}" > "$LANEFUSE_HOME/settings.json"
ENTRY=$HOME/.config/autostart/lanefuse-restore-proxy.desktop
on() { "$IMAGE" & P=$!; for i in $(seq 40); do sleep 1; [ "$(gsettings get org.gnome.system.proxy.http port)" = 7799 ] && return; done; fail "the AppImage did not set the proxy"; }
on; echo "ok   sets the proxy of the real desktop"
grep -q "\"$IMAGE\" --restore-proxy-if-left" "$ENTRY" || { cat "$ENTRY"; fail "the login entry does not point at the AppImage"; }; echo "ok   the login entry points at the AppImage"
A=$(pgrep -x lanefuse | head -1); kill -TERM "$A"; sleep 5; [ "$(state)" = "$BEFORE" ] || { state; fail "not put back at logout"; }; [ ! -e "$ENTRY" ] || fail "login entry left"; echo "ok   put back at logout"
on; sleep 2; pkill -9 -x lanefuse; sleep 1; [ "$(gsettings get org.gnome.system.proxy.http port)" = 7799 ] || fail "it is back already, so this would test nothing"
"$IMAGE" --restore-proxy-if-left; [ "$(state)" = "$BEFORE" ] || fail "the login entry did not put it back"; echo "ok   put back at the next login"
'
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
echo "== all good"
