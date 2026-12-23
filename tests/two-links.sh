#!/usr/bin/env bash
# Builds a small internet inside this Linux machine: one computer with two links of 80 and 40 Mbps,
# and one server. Then checks that LaneFuse adds the links together, survives losing one, and keeps
# to its rules. Needs root. Usage: sudo tests/two-links.sh path/to/lanefuse-cli
set -euo pipefail
CLI=$(realpath "$1"); HERE=$(dirname "$(realpath "$0")"); TMP=$(mktemp -d); SERVER=151.101.9.9; PROXY=socks5h://127.0.0.1:7799
export LANEFUSE_HOME=$TMP/home; mkdir -p "$LANEFUSE_HOME"
fail() { echo "FAILED: $*"; cat "$TMP/log" 2>/dev/null || true; exit 1; }
cleanup() { trap - EXIT; ip netns pids lf-pc 2>/dev/null | xargs -r kill 2>/dev/null || true; ip netns pids lf-net 2>/dev/null | xargs -r kill 2>/dev/null || true; ip netns del lf-pc 2>/dev/null || true; ip netns del lf-net 2>/dev/null || true; rm -rf /etc/netns/lf-pc; }
trap cleanup EXIT
pc() { ip netns exec lf-pc "$@"; }
net() { ip netns exec lf-net "$@"; }

mkdir -p /etc/netns/lf-pc; printf '127.0.0.1 localhost\n%s mine.example\n0.0.0.0 blocked.example\n127.0.0.1 dev.example\n' $SERVER > /etc/netns/lf-pc/hosts
ip netns add lf-pc; ip netns add lf-net
pc ip link set lo up; net ip link set lo up
for a in 1.1.1.1 $SERVER; do net ip addr add $a/32 dev lo; done
link() { # name, subnet, rate, metric
  ip link add lf-a type veth peer name lf-b # this machine may have an eth0 of its own
  ip link set lf-a netns lf-pc name "$1"; ip link set lf-b netns lf-net name "$1"
  pc ip addr add "$2.2/24" dev "$1"; net ip addr add "$2.1/24" dev "$1"
  pc ip link set "$1" up; net ip link set "$1" up
  net tc qdisc add dev "$1" root tbf rate "$3" burst 64kb latency 40ms
  pc tc qdisc add dev "$1" root tbf rate "$3" burst 64kb latency 40ms
  pc ip route add default via "$2.1" dev "$1" metric "$4"
}
link eth0 10.31.1 80mbit 100
link wlan0 10.31.2 40mbit 200
pc sysctl -qw net.ipv4.conf.all.rp_filter=0
net python3 "$HERE/server.py" 80 60000000 & net python3 "$HERE/server.py" 443 1000 &
sleep 2

echo "== links"; pc "$CLI" links | tee "$TMP/links"; [ "$(grep -c ' up ' "$TMP/links")" = 2 ] || fail "expected two working links"
pc "$CLI" run --mode even > "$TMP/log" 2>&1 & sleep 6

# Eight downloads at once, 5 s. Prints Mbps.
many() { rm -f "$TMP"/n.*; for i in 1 2 3 4 5 6 7 8; do (pc curl -s -o /dev/null --max-time 6 -w '%{size_download}\n' "$@" "http://$SERVER/file" > "$TMP/n.$i" || true) & P[$i]=$!; done; wait "${P[@]}"; awk '{s+=$1} END {printf "%.0f\n", s*8/6e6}' "$TMP"/n.*; }
echo "== speed"
A=$(many --interface eth0); B=$(many --interface wlan0); F=$(many --proxy $PROXY)
echo "eth0 $A Mbps, wlan0 $B Mbps, together $F Mbps"
[ "$F" -gt $((A + B * 7 / 10)) ] || fail "the links were not added together"

echo "== one file over both links"
HASH=$(pc curl -s "http://$SERVER/sha256")
pc "$CLI" get "http://$SERVER/file.bin" -d "$TMP" | tee "$TMP/get"
[ "$(sha256sum < "$TMP/file.bin" | cut -d' ' -f1)" = "$HASH" ] || fail "the file is damaged"
grep -q eth0 "$TMP/get" && grep -q wlan0 "$TMP/get" || fail "only one link was used"
pc "$CLI" get "http://$SERVER/plain.bin" -d "$TMP" > /dev/null
[ "$(sha256sum < "$TMP/plain.bin" | cut -d' ' -f1)" = "$HASH" ] || fail "the file without ranges is damaged"

echo "== names in the hosts file"
[ "$(pc curl -s --max-time 5 --proxy $PROXY http://mine.example/sha256)" = "$HASH" ] || fail "a name from the hosts file does not work"
pc curl -s --max-time 5 --proxy $PROXY http://blocked.example/ip > /dev/null && fail "a name blocked in the hosts file works"
pc python3 "$HERE/server.py" 8099 1000 & sleep 1
[ "$(pc curl -s --max-time 5 --proxy $PROXY http://dev.example:8099/ip)" = 127.0.0.1 ] || fail "a name for this computer does not work"
echo "ok"

echo "== a backup link and a data limit"
used() { tail -2 "$TMP/get" | grep -oE "$1 [0-9]+ MB" | grep -oE '[0-9]+' | tail -1 || echo 0; } # megabytes
one() { mkdir -p "$TMP/h$1"; echo "{\"links\":{\"wlan0\":$2}}" > "$TMP/h$1/settings.json"; rm -f "$TMP/file.bin"; LANEFUSE_HOME=$TMP/h$1 pc "$CLI" get "http://$SERVER/file.bin" -d "$TMP" > "$TMP/get" 2>&1; tail -2 "$TMP/get"; [ "$(sha256sum < "$TMP/file.bin" | cut -d' ' -f1)" = "$HASH" ] || fail "the file is damaged"; }
one 1 '{"role":"backup"}'; [ "$(used wlan0)" = 0 ] || fail "the backup link was used"
one 2 '{"capBytes":6000000}'; W=$(used wlan0); [ "$W" -ge 2 ] && [ "$W" -le 16 ] || fail "wlan0 moved $W MB with a limit of 6 MB"

echo "== a VPN is noticed"
pc "$CLI" links | grep -q VPN && fail "a VPN where there is none"
pc ip tuntap add tun0 mode tun; pc ip addr add 10.99.0.2/24 dev tun0; pc ip link set tun0 up; pc ip route add default dev tun0 metric 5
pc "$CLI" links | grep 'VPN "tun0"' || fail "the VPN was not noticed"
pc ip link del tun0

echo "== a link dies while a file is split over it"
rm "$TMP/file.bin"; (sleep 2; net tc qdisc replace dev wlan0 root netem loss 100%) &
pc timeout 60 "$CLI" get "http://$SERVER/file.bin" -d "$TMP"
[ "$(sha256sum < "$TMP/file.bin" | cut -d' ' -f1)" = "$HASH" ] || fail "the file is damaged after losing a link"
sleep 8
for i in 1 2 3 4 5 6; do [ "$(pc curl -s --max-time 5 --proxy $PROXY "http://$SERVER/ip")" = 10.31.1.2 ] || fail "request $i did not move to the working link"; done
echo "6 of 6 requests moved to the working link"
net tc qdisc replace dev wlan0 root tbf rate 40mbit burst 64kb latency 40ms; sleep 10
[ "$(for i in 1 2 3 4 5 6; do pc curl -s --max-time 5 --proxy $PROXY "http://$SERVER/ip"; echo; done | sort -u | wc -l)" = 2 ] || fail "the link did not come back into use"
echo "and both are in use again after it came back"

down() { for l in "$@"; do pc ip link set "$l" down; done; }
up() { pc ip link set "$1" up; pc ip route add default via "$2.1" dev "$1" metric "$3"; }
echo "== the backup link steps in when the main one is unplugged"
(sleep 2; down eth0) & Q=$!; one 1 '{"role":"backup"}'; wait $Q; W=$(used wlan0); [ "$W" -ge 20 ] || fail "the backup link moved only $W MB"
up eth0 10.31.1 100
echo "== both links are unplugged for six seconds, then come back"
(sleep 2; down eth0 wlan0; sleep 6; up eth0 10.31.1 100; up wlan0 10.31.2 200) & Q=$!; one 3 '{}'; wait $Q
# Within two seconds wlan0 can't move more than 10 MB, so the rest came after it was back.
W=$(used wlan0); [ "$W" -ge 12 ] || fail "wlan0 did not join again: $W MB"
echo "== all good"
