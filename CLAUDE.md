# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Earmark: a self-hosted server that syncs an EPUB with its audiobook, so a reader can switch between reading and listening at the same paragraph. Rust workspace (`crates/*`, `apps/server`) plus a bun/turbo TS monorepo (`apps/web`, `apps/storybook`, `apps/site`, `packages/*`). Design: `docs/design.md` (architecture, DB schema history, library scan rules); UX: `docs/ux.md`.

## Commands

```sh
bun install                      # also installs lefthook hooks (biome + cargo fmt pre-commit)
cp .env.example .env             # LIBRARY_DIRS is required; every server env var is documented there
bun run dev                      # server (cargo run --release -p server) + web app on :3000 (proxies /api to :8080)
bun run storybook                # :6006

bun run check                    # the full gate: a change is done when this passes
bun run lint / format            # biome (TS); format also runs cargo fmt
bun run check-types              # tsc in every package
bun run test                     # bun test (web, screens) + Storybook stories/play functions via vitest in headless Chromium
bun run fallow                   # dead code + duplication (TS only)
bun run lint:rust                # cargo fmt --check + clippy -D warnings
bun run test:rust                # cargo nextest run --workspace
bun run test:bindings-drift
bun run test:site-drift          # apps/site's configuration page vs .env.example
```

Single tests:

- Rust: `cargo nextest run -p <crate> -E 'test(<name>)'` (e.g. `-p library`, `-p server`)
- TS: `cd packages/screens && bun test src/sync.test.ts` (or `-t '<name>'`)
- Storybook: `cd apps/storybook && bunx vitest run <file>`; needs `bun x playwright install chromium-headless-shell` once

The Rust build compiles whisper.cpp (needs cmake, libclang) and tests need `ffmpeg`/`ffprobe` on PATH. On macOS the server uses whisper.cpp with Metal.

## Architecture

**Sync pipeline** (crates, each with a module doc at the top of `src/lib.rs`): `audio` (many files → one timeline, decode to 16 kHz mono, pick voiced chunks) → `engine` (speech-to-text trait; backends are cargo features) → `text` (EPUB → blocks with stable `BlockId`s, normalization) → `index` (trigram fuzzy search of transcripts in the book) → `resolver` (longest order-preserving chain of matches → `BlockMap` of anchored/guessed/unresolved blocks, plus where to sample next). `pipeline` ties them together for both the server worker and `crates/cli`. Sampling is sparse first, then refined where the resolver distrusts the map, in rounds until done or out of budget.

**Sync versions:** a PR that changes how a book's sync is built bumps the matching constant at the top of `crates/pipeline/src/lib.rs`: `MAP_VERSION` for how results become a map (resolver, `round`, narration), `TEXT_VERSION` for the text or its search (EPUB parsing, normalization, the index), `TRANSCRIPT_VERSION` for what is heard (audio, engine, model, chunking, sampling policy). On startup the server updates each ready book that's behind, at the cheapest level (`mark_outdated` in `db.rs`).

**`library`** is pure: which files are copies of which book and how ebooks pair with audiobooks. The server's `scan.rs` walks `LIBRARY_DIRS`, reads metadata and stores results; user decisions (pair/split/keep) always override the matcher.

**`apps/server`** (axum + SQLite, WAL): `scan.rs` (library scan), `worker.rs` (leased book work and chunk jobs, `WORKERS` threads each with its own engine), `db.rs` (schema via `PRAGMA user_version`; `MIGRATIONS` is append-only), `auth.rs`/`oidc.rs`/`admin.rs` (accounts, sessions, API keys, audit log), `reader.rs`, `covers.rs`. It also serves the built web app from `WEB_DIR`. Config comes only from env vars (secrets also as `*_FILE`); add new settings to `.env.example`, then run `bun run config-reference` in `apps/site` and commit the regenerated configuration page.

**Types across the boundary:** Rust types shared with TS live in `crates/types` (specta). `cargo test -p types` regenerates `packages/bindings/src/index.ts`; commit it, or the drift check fails. Never hand-edit bindings.

**Frontend:** `packages/screens` holds all screens and their state logic, written against the `DataClient` interface (`packages/screens/src/client.ts`), so the web app and a future Tauri app share them. `apps/web` (TanStack Start, SPA mode) implements `DataClient` over HTTP in `src/api.ts` and wires routes; `mock-client.ts` backs Storybook. `packages/ui` is shadcn/ui on Tailwind v4 with the theme from `docs/ux.md`. Testable logic sits in plain `.ts` files next to the `.tsx` screens (`book-state.ts`, `sync.ts`, ...) with `bun test` files beside them.

**Website:** `apps/site` (Astro + Starlight, base `/earmark/`) is the public site and the user docs; user-facing guides live there, not in the README or `docs/` (`docs/` stays internal). It renders `@repo/ui` components to static HTML and uses the same tokens. Release notes come from `apps/site/src/content/releases/<version>.json`, written by monochange's `site` changelog output; screenshots are captured from the built Storybook at build time. `release.yml` calls `.github/workflows/site.yml` to deploy each new `vX.Y.Z` tag to Pages.

## Changesets

A PR that changes code needs a `.changeset/*.md` naming every package it changed (and `earmark`, the image, for anything that ships in it), with a user-facing description; or the `no-changeset-required` label for changes no user would notice. Docs, Markdown, `.github/`, Storybook and `apps/site` need neither. monochange may not be installed locally: write the file by hand, following an existing one in `.changeset/` (front matter maps package → `type: feat|fix|breaking|none`). Details: README "Releases".
