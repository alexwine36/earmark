#!/usr/bin/env bash
# Fails if packages/bindings is stale relative to crates/types.
set -euo pipefail
cargo nextest run -p types -E 'test(=tests::export_typescript_bindings)' >/dev/null
if [ -n "$(git status --porcelain packages/bindings/src/index.ts)" ]; then
  git --no-pager diff packages/bindings/src/index.ts
  echo "packages/bindings/src/index.ts is out of date: run 'cargo test -p types' and commit."
  exit 1
fi
echo "bindings OK"
