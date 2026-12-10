# read-sync

Read an ebook and listen to its audiobook from the same position. Design: [docs/design.md](docs/design.md), UX: [docs/ux.md](docs/ux.md).

## Layout

- `crates/`: Rust (sync engine, CLI, and `types`, which generates `packages/bindings`)
- `packages/ui`: shadcn/ui on Tailwind CSS v4, with the theme from docs/ux.md
- `packages/screens`: shared screens, built on the `DataClient` interface
- `packages/bindings`: TS types generated from `crates/types` (specta)
- `apps/server`: Rust HTTP API (axum): syncs the library from Chaptarr into SQLite, syncs each book that has both files with its worker, and serves `/api`
- `apps/web`: TanStack Start in SPA mode
- `apps/storybook`: stories and interaction tests for `ui` and `screens`

```sh
bun install          # also installs the lefthook git hooks
bun run dev          # web on :3000, proxies /api to the server on :8080
CHAPTARR_URL=http://chaptarr:8789 CHAPTARR_API_KEY=... \
CHAPTARR_PATH_PREFIX=/data/media/books MEDIA_PATH_PREFIX=/mnt/books \
  cargo run -p server  # also DATA_DIR (./data), SYNC_INTERVAL_SECS (900), PORT (8080),
                       # ENGINE (whisper-cpp), MODEL (base.en, from the Hugging Face cache), WORKERS (1)
bun run storybook    # storybook on :6006
```

## Quality gates

A change is done when this passes:

```sh
bun run check
```

It runs `biome check`, `tsc` in every package, the tests (`bun test` plus the Storybook stories and play functions in headless Chromium), `fallow` (dead code and duplication), `cargo fmt --check`, `cargo clippy -D warnings`, `cargo nextest run`, and the bindings drift check. The Storybook tests need Chromium once: `bun x playwright install chromium-headless-shell`.

lefthook runs `biome check` on staged files and `cargo fmt --check` before each commit.

After changing `crates/types`, run `cargo test -p types` and commit the regenerated `packages/bindings/src/index.ts`.
