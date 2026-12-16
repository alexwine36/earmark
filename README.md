# Earmark

Earmark lets you read an ebook and listen to its audiobook from the same place: stop reading on one page, pick up the audiobook at the same paragraph, and switch back whenever you like. It runs on your own server and reads your books straight from a folder: EPUBs and audiobooks (M4B, or a folder of MP3s), in any layout, paired up by Earmark itself. Earmark is early: it runs, but expect rough edges and breaking changes.

**Install, configure and upgrade it from the website: [alexwine36.github.io/earmark](https://alexwine36.github.io/earmark/)** ([install with Docker Compose](https://alexwine36.github.io/earmark/docs/install/), [configuration](https://alexwine36.github.io/earmark/docs/configuration/), [sign-in](https://alexwine36.github.io/earmark/docs/sign-in/), [what's new](https://alexwine36.github.io/earmark/docs/releases/)).

The rest of this README is for working on Earmark. Design: [docs/design.md](docs/design.md), UX: [docs/ux.md](docs/ux.md).

## Layout

- `crates/`: Rust (sync engine, CLI, `library` (which files are which book), and `types`, which generates `packages/bindings`)
- `packages/ui`: shadcn/ui on Tailwind CSS v4, with the theme from docs/ux.md
- `packages/screens`: shared screens, built on the `DataClient` interface
- `packages/bindings`: TS types generated from `crates/types` (specta)
- `apps/server`: Rust HTTP API (axum): scans the library folders into SQLite, syncs each book that has both formats with its worker, and serves `/api`
- `apps/web`: TanStack Start in SPA mode
- `apps/storybook`: stories and interaction tests for `ui` and `screens`
- `apps/site`: the website and user docs (Astro and Starlight), published to GitHub Pages from the latest release

## Run it locally

```sh
bun install          # also installs the lefthook git hooks
cp .env.example .env # then set LIBRARY_DIRS: every variable the server reads, with notes
bun run dev          # the server (release build) and the web app; Ctrl-C stops both
bun run storybook    # storybook on :6006
```

Open http://localhost:3000; it proxies `/api` to the server on `PORT` (8080). `scripts/dev.sh` loads `.env` (bun does not pass it to scripts); variables set in the shell win.

`LIBRARY_DIRS` is required: the folders holding the books ([Your library](https://alexwine36.github.io/earmark/docs/library/) on the website says how they're read and paired; [docs/design.md](docs/design.md#library-scan) has the details).

## Releases

Every crate and package has its own version, managed by [monochange](https://monochange.dev) from changesets. A change bumps its package and, through the dependency graph, the packages that use it: a `packages/ui` change bumps screens and the web app, not the server; a `crates/types` change bumps the server, not the web app. Three things get tags and GitHub releases: the **image** (`vX.Y.Z`, the root `package.json`), the **server** (`server/vX.Y.Z`) and the **web app** (`web/vX.Y.Z`). The image's version is what `/api/health` reports and Settings shows. The release PR also moves `compose.yaml`'s image pin to the new version.

**A changeset per PR.** A PR that changes code adds a changeset naming the packages it changed and saying what changed for someone using Earmark. Anything that goes into the image (the server, the web app, `crates/`, `packages/`, the `Dockerfile`) also names `earmark`, the image:

```sh
monochange create --package server --package earmark --type fix --reason "Scans no longer skip M4B files with uppercase extensions"
```

`--type feat` for a feature, `breaking` for a change that breaks something. While on 0.x, `feat` and `breaking` bump the minor version and `fix` the patch. CI's "Changeset" check fails a PR whose changesets don't cover every package it changed, and says which ones are missing. A `none` entry covers a package without releasing it: `server: fix` with `earmark: none` releases the server but not the image, for a change that doesn't reach the image's users. A PR that changes code but nothing anyone would notice in a release (CI, tooling, a refactor, tests) gets the `no-changeset-required` label instead. Docs, Markdown, `LICENSE`, `.github/`, Storybook and the website (`apps/site`) need neither. A lockfile-only PR (`Cargo.lock`, `bun.lock`) needs one of the two: a changeset if the update ships in a release, else the label.

**How a release happens.** On each merge, monochange's GitHub App updates one release PR, `chore(release): prepare release`, which bumps the versions and writes the changelogs (`CHANGELOG.md` for the image, `apps/server/CHANGELOG.md`, `apps/web/CHANGELOG.md`). Merging it tags each released package, creates their GitHub releases (the newest image release is marked Latest) and, when the image is among them, publishes its `X.Y.Z`, `X.Y` and `latest` tags.

**Release notes on the website.** The release PR also writes the image's release as `apps/site/src/content/releases/<version>.json` (monochange's `site` changelog output), which the website's What's new page and homepage read. A breaking change, or a changeset whose summary starts with "Upgrading", shows there as a **Before you upgrade** note: lead with what someone has to do.

## Website

`apps/site` is the website and the user docs, in Astro with Starlight, on the app's own theme (`@repo/ui`). `bun run dev` in `apps/site` serves it; `bun run build` there takes the homepage's screenshots from the built Storybook (build `apps/storybook` first, or run `bun run build` at the root).

- The configuration page is generated from `.env.example`: after changing that file, run `bun run config-reference` in `apps/site` and commit the page. `bun run test:site-drift` fails when it's stale.
- The user guides live in `apps/site/src/content/docs/docs/`; keep the README to development.
- Pages deploys when a release tags the image: `release.yml` calls `.github/workflows/site.yml` with the new `vX.Y.Z` tag, so the docs describe what people can install. Run Site by hand with a tag (or none, for the latest) to redeploy.

## Quality gates

A change is done when this passes:

```sh
bun run check
```

It runs `biome check`, `tsc` in every package, the tests (`bun test` plus the Storybook stories and play functions in headless Chromium), `fallow` (dead code and duplication), `cargo fmt --check`, `cargo clippy -D warnings`, `cargo nextest run`, the bindings drift check and the site's configuration page drift check. The Storybook tests need Chromium once: `bun x playwright install chromium-headless-shell`.

lefthook runs `biome check` on staged files and `cargo fmt --check` before each commit.

After changing `crates/types`, run `cargo test -p types` and commit the regenerated `packages/bindings/src/index.ts`.

## Licence

Earmark is free software under the GNU Affero General Public License, version 3 or (at your option) any later version. See [LICENSE](LICENSE).
