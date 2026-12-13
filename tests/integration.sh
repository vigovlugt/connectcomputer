#!/usr/bin/env bash
cd "$(dirname "$0")/.." && cargo build -q -p connectcomputer-cli || exit 1
DIR=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$DIR"' EXIT
CLI=target/debug/connectcomputer
wait_for() { for _ in {1..300}; do grep -qs "$1" "$2" && return; sleep 0.1; done; }

echo hello >"$DIR/index.html"
python3 -m http.server 28000 -b 127.0.0.1 -d "$DIR" &>/dev/null &
$CLI --endpoint-key-file "$DIR/host.key" host -p 28000 --allow-all >"$DIR/host.log" &
wait_for listening "$DIR/host.log"
$CLI --endpoint-key-file "$DIR/client.key" connect "$(awk '/^endpoint id/ {print $3}' "$DIR/host.log")" -p 28001:28000 >"$DIR/client.log" &
wait_for forwarding "$DIR/client.log"

NAME=$(uname -n)
wait_for "client $NAME (" "$DIR/host.log"

[ "$(curl -s 127.0.0.1:28001)" = hello ] \
  && grep -qF "client $NAME (" "$DIR/host.log" \
  && grep -qxF "connected to $NAME" "$DIR/client.log" \
  && echo ok || { echo FAIL; cat "$DIR"/*.log; exit 1; }
