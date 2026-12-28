#!/usr/bin/env bash
# Tries the browser version for real: a server on this machine only, a
# throwaway vault, and Chromium. Needs CHROMIUM, PYTHON (with playwright),
# release builds of pim-server and the web_seed example, and target/web/site.
#   apps/web/test/try.sh <folder for pictures and logs>
set -euo pipefail
cd "$(dirname "$0")/../../.."
out=$1; mkdir -p "$out"
data=$(mktemp -d)
port=${PORT:-18457}
export PIM_DATA=$data PIM_LISTEN=127.0.0.1:$port PIM_WEB=$PWD/target/web/site
invite=$(target/release/pim-server invite tester | grep -oE '^    [^ ]+' | tr -d ' ')
target/release/pim-server serve 2>"$out/server.log" &
server=$!
trap 'kill $server 2>/dev/null || true; rm -rf "$data"' EXIT
for _ in $(seq 50); do target/release/pim-server healthcheck && break; sleep 0.1; done
target/release/examples/web_seed fill "http://127.0.0.1:$port" tester "a long test password" "$invite"
URL=http://127.0.0.1:$port OUT=$out SERVER=$server "$PYTHON" -I apps/web/test/try.py
