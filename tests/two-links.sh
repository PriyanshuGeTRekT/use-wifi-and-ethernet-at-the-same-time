#!/usr/bin/env bash
# Builds a small internet inside this Linux machine: one computer with two links of 80 and 40 Mbps,
# and one server. Then checks that LaneFuse adds the links together, survives losing one, and keeps
# to its rules. Needs root. Usage: sudo tests/two-links.sh path/to/lanefuse-cli
set -euo pipefail
CLI=$(realpath "$1"); HERE=$(dirname "$(realpath "$0")"); TMP=$(mktemp -d); SERVER=151.101.9.9; PROXY=socks5h://127.0.0.1:7799
export LANEFUSE_HOME=$TMP/home; mkdir -p "$LANEFUSE_HOME"
fail() { echo "FAILED: $*"; cat "$TMP/log" 2>/dev/null || true; exit 1; }
cleanup() { trap - EXIT; ip netns pids lf-pc 2>/dev/null | xargs -r kill 2>/dev/null || true; ip netns pids lf-net 2>/dev/null | xargs -r kill 2>/dev/null || true; ip netns del lf-pc 2>/dev/null || true; ip netns del lf-net 2>/dev/null || true; }
trap cleanup EXIT
pc() { ip netns exec lf-pc "$@"; }
net() { ip netns exec lf-net "$@"; }

ip netns add lf-pc; ip netns add lf-net
pc ip link set lo up; net ip link set lo up
for a in 1.1.1.1 $SERVER; do net ip addr add $a/32 dev lo; done
link() { # name, subnet, rate, metric
  ip link add "$1" netns lf-pc type veth peer name "$1" netns lf-net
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
echo "== all good"
