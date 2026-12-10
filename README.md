# Earmark

Earmark lets you read an ebook and listen to its audiobook from the same place: stop reading on one page, pick up the audiobook at the same paragraph, and switch back whenever you like. It's self-hosted, runs on your own hardware (a NAS is enough), and works with Chaptarr, which supplies the library. Earmark is early and in development: it runs, but expect rough edges and breaking changes. Design: [docs/design.md](docs/design.md), UX: [docs/ux.md](docs/ux.md).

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

## Run on a NAS (Docker)

One image holds the server and the web app (`Dockerfile`); `compose.yaml` runs it. There's no registry: build on the NAS, or build on a Mac and copy the image over.

Build args: `AVX512=ON` adds AVX-512 kernels (Zen 4/5, the NAS's Ryzen 7 255); without it the image needs only AVX2 and runs on any recent x86 CPU. `GPU=vulkan` builds whisper.cpp with Vulkan and Mesa RADV for the Radeon iGPU.

```sh
# On the NAS, from a copy of the repo:
docker build --build-arg AVX512=ON -t earmark:latest .

# Or on a Mac (emulated amd64, slower), then copy it over SSH:
docker buildx build --platform linux/amd64 --build-arg AVX512=ON -t earmark:latest --load .
docker save earmark:latest | gzip | ssh nas 'gunzip | docker load'

# The Vulkan variant: add --build-arg GPU=vulkan and tag it earmark:vulkan.
```

Then on the NAS, in a folder with `compose.yaml` and `.env`:

```sh
cp .env.example .env   # fill in CHAPTARR_URL, CHAPTARR_API_KEY, CHAPTARR_PATH_PREFIX, WEBHOOK_*
# edit compose.yaml: the media folder on the NAS (mounted read-only at /media/books)
mkdir -p data && sudo chown 1000:1000 data   # or set `user:` in compose.yaml
docker compose up -d
docker compose logs -f
```

Open `http://<nas>:8080`. The first book processed downloads the Whisper model (`MODEL`, base.en is about 150 MB) into `data/hf`; later starts reuse it. The log shows whisper.cpp's CPU features on model load (`AVX2 = 1`, `AVX512 = 1` with `AVX512=ON`). For the Vulkan image, uncomment `devices` and `group_add` in `compose.yaml` and use `image: earmark:vulkan`.

**Chaptarr webhook** (so imports show up without waiting for the next sync): in Chaptarr, Settings › Connect › + › Webhook:

- URL: `http://<nas>:8080/api/webhooks/chaptarr`, method POST
- Username and password: `WEBHOOK_USERNAME` and `WEBHOOK_PASSWORD` from `.env`
- Triggers: On Import, On Upgrade, On Rename, On Delete (any event triggers a full library sync)

Test sends an event too, which should succeed. Without `WEBHOOK_*` the webhook accepts anyone and the server logs a warning at startup. Nothing else is authenticated yet, so keep the server on the LAN.

## Quality gates

A change is done when this passes:

```sh
bun run check
```

It runs `biome check`, `tsc` in every package, the tests (`bun test` plus the Storybook stories and play functions in headless Chromium), `fallow` (dead code and duplication), `cargo fmt --check`, `cargo clippy -D warnings`, `cargo nextest run`, and the bindings drift check. The Storybook tests need Chromium once: `bun x playwright install chromium-headless-shell`.

lefthook runs `biome check` on staged files and `cargo fmt --check` before each commit.

After changing `crates/types`, run `cargo test -p types` and commit the regenerated `packages/bindings/src/index.ts`.

## Licence

Earmark is free software under the GNU Affero General Public License, version 3 or (at your option) any later version. See [LICENSE](LICENSE).
