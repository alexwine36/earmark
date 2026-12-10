#!/usr/bin/env bash
# `bun run dev`: the web app (turbo) and the server (release build) side by side, with the
# root .env loaded here (bun doesn't pass it to scripts); variables set in the shell win.
# On macOS Chaptarr goes through scripts/lan-forward.py (CHAPTARR_FORWARD, default 1 there,
# port CHAPTARR_FORWARD_PORT, 18789): Local Network privacy tracks each build of the server
# as a new program, so a rebuilt server is blocked from the LAN until approved again, while
# python stays the same program. Ctrl-C, or either side exiting, stops everything.
cd "$(dirname "$0")/.."

# KEY=value lines only; a variable already set in the shell keeps its value.
if [ -f .env ]; then
  while IFS='=' read -r key value || [ -n "$key" ]; do
    case "$key" in '' | \#*) continue ;; esac
    value="${value%\"}" value="${value#\"}"
    [ -z "${!key+set}" ] && export "$key=$value"
  done < .env
fi

pids=()
stop() {
  trap - INT TERM EXIT
  kill "${pids[@]}" 2>/dev/null
  wait
  exit
}
trap stop INT TERM EXIT

default_forward=0
[ "$(uname)" = Darwin ] && default_forward=1
if [ "${CHAPTARR_FORWARD:-$default_forward}" = 1 ]; then
  port="${CHAPTARR_FORWARD_PORT:-18789}"
  : "${CHAPTARR_URL:?CHAPTARR_URL must be set (copy .env.example to .env)}"
  # shortcut: plain http only (TLS would see the wrong host); fine for a LAN Chaptarr.
  python3 scripts/lan-forward.py "$port" "$CHAPTARR_URL" &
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
