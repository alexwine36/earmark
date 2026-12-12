#!/usr/bin/env bash
# `bun run dev`: the web app (turbo) and the server (release build) side by side, with the
# root .env loaded here (bun doesn't pass it to scripts); variables set in the shell win.
# Ctrl-C, or either side exiting, stops everything.
cd "$(dirname "$0")/.."

# KEY=value lines only; a variable already set in the shell keeps its value.
if [ -f .env ]; then
  while IFS='=' read -r key value || [ -n "$key" ]; do
    case "$key" in '' | \#*) continue ;; esac
    value="${value%\"}" value="${value#\"}"
    [ -z "${!key+set}" ] && export "$key=$value"
  done < .env
fi

: "${LIBRARY_DIRS:?LIBRARY_DIRS must be set: the folders holding your ebooks and audiobooks (copy .env.example to .env)}"

pids=()
stop() {
  trap - INT TERM EXIT
  kill "${pids[@]}" 2>/dev/null
  wait
  exit
}
trap stop INT TERM EXIT

turbo run dev &
pids+=($!)
cargo run --release -p server &
pids+=($!)

# bash 3.2 (macOS) has no `wait -n`: poll until one of them exits.
while sleep 1; do
  for pid in "${pids[@]}"; do kill -0 "$pid" 2>/dev/null || exit; done
done
