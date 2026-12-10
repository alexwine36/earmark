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

## Run it locally

```sh
bun install          # also installs the lefthook git hooks
cp .env.example .env # then fill it in: every variable the server reads, with notes
bun run dev          # the server (release build) and the web app; Ctrl-C stops both
bun run storybook    # storybook on :6006
```

Open http://localhost:3000; it proxies `/api` to the server on `PORT` (8080). `scripts/dev.sh` loads `.env` (bun does not pass it to scripts); variables set in the shell win.

On macOS, `bun run dev` routes Chaptarr through a localhost forwarder (`scripts/lan-forward.py`, port `CHAPTARR_FORWARD_PORT`, 18789). Local Network privacy treats every rebuild of the server as a new program and blocks it from the LAN ("No route to host") until it's approved again, while python stays the same program. The first run asks once to let python reach the local network. Set `CHAPTARR_FORWARD=0` to connect directly, as Docker and Linux do.

## Quality gates

A change is done when this passes:

```sh
bun run check
```

It runs `biome check`, `tsc` in every package, the tests (`bun test` plus the Storybook stories and play functions in headless Chromium), `fallow` (dead code and duplication), `cargo fmt --check`, `cargo clippy -D warnings`, `cargo nextest run`, and the bindings drift check. The Storybook tests need Chromium once: `bun x playwright install chromium-headless-shell`.

lefthook runs `biome check` on staged files and `cargo fmt --check` before each commit.

After changing `crates/types`, run `cargo test -p types` and commit the regenerated `packages/bindings/src/index.ts`.
