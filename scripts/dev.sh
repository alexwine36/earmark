#!/usr/bin/env bash
# `bun run dev`: the web app (turbo) and the server (release build) side by side. Bun has
# already loaded the root .env into the environment; variables set in the shell win.
# CHAPTARR_FORWARD=1 also starts scripts/lan-forward.py on CHAPTARR_FORWARD_PORT (18789)
# and points the server at it. Ctrl-C, or either side exiting, stops everything.
cd "$(dirname "$0")/.."

pids=()
stop() {
  trap - INT TERM EXIT
  kill "${pids[@]}" 2>/dev/null
  wait
  exit
}
trap stop INT TERM EXIT

if [ "${CHAPTARR_FORWARD:-}" = 1 ]; then
  port="${CHAPTARR_FORWARD_PORT:-18789}"
  # shortcut: plain http only (TLS would see the wrong host); fine for a LAN Chaptarr.
  python3 scripts/lan-forward.py "$port" "${CHAPTARR_URL:?CHAPTARR_URL must be set}" &
  pids+=($!)
  CHAPTARR_URL="$(printf '%s' "$CHAPTARR_URL" | sed -E "s#^[a-z]+://[^/]+#http://127.0.0.1:$port#")"
  export CHAPTARR_URL
fi

turbo run dev &
pids+=($!)
cargo run --release -p server &
pids+=($!)

# bash 3.2 (macOS) has no `wait -n`: poll until one of them exits.
while sleep 1; do
  for pid in "${pids[@]}"; do kill -0 "$pid" 2>/dev/null || exit; done
done
