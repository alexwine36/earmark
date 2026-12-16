# Earmark

Earmark lets you read an ebook and listen to its audiobook from the same place: stop reading on one page, pick up the audiobook at the same paragraph, and switch back whenever you like. It's self-hosted, runs on your own hardware (a NAS is enough), and reads your books straight from a folder: EPUBs and audiobooks (M4B, or a folder of MP3s), in any layout, paired up by Earmark itself. Earmark is early and in development: it runs, but expect rough edges and breaking changes. Design: [docs/design.md](docs/design.md), UX: [docs/ux.md](docs/ux.md).

## Layout

- `crates/`: Rust (sync engine, CLI, `library` (which files are which book), and `types`, which generates `packages/bindings`)
- `packages/ui`: shadcn/ui on Tailwind CSS v4, with the theme from docs/ux.md
- `packages/screens`: shared screens, built on the `DataClient` interface
- `packages/bindings`: TS types generated from `crates/types` (specta)
- `apps/server`: Rust HTTP API (axum): scans the library folders into SQLite, syncs each book that has both formats with its worker, and serves `/api`
- `apps/web`: TanStack Start in SPA mode
- `apps/storybook`: stories and interaction tests for `ui` and `screens`

## Run it locally

```sh
bun install          # also installs the lefthook git hooks
cp .env.example .env # then set LIBRARY_DIRS: every variable the server reads, with notes
bun run dev          # the server (release build) and the web app; Ctrl-C stops both
bun run storybook    # storybook on :6006
```

Open http://localhost:3000; it proxies `/api` to the server on `PORT` (8080). `scripts/dev.sh` loads `.env` (bun does not pass it to scripts); variables set in the shell win.

`LIBRARY_DIRS` is required: one or more folders (separated by `:`) holding the books, searched all the way down. Each EPUB is an ebook; each M4B is an audiobook, and so are a folder's other audio files together (a book in parts, like `Leonardo da Vinci (23).mp3`). Hidden entries and NAS housekeeping folders (`@eaDir`, `#recycle`) are skipped. The server rescans every `SCAN_INTERVAL_SECS` (300), rereading only files whose size or modification time changed; `POST /api/library/scan` rescans now.

**Matching.** Titles and authors come from the EPUB's OPF and the audio's tags, else from the file and folder names. An ebook and an audiobook by the same author with nearly the same title become one book. When Earmark isn't sure (close titles, an unclear author), or finds several copies of one format, it still makes one book but marks it **needs review**, and doesn't process it until you confirm, split, re-pair or choose a copy (`POST /api/books/:id/confirm`, `/split`, `/pair`, `/choose`). Your decisions are kept and always win. Details: [docs/design.md](docs/design.md#library-scan).

## Run on a NAS (Docker)

One image holds the server and the web app (`Dockerfile`); `compose.yaml` runs it, pinned to the latest release. GitHub publishes the CPU image (amd64, AVX2) to `ghcr.io/alexwine36/earmark`:

| Tag      | What it is                                                                |
| -------- | ------------------------------------------------------------------------- |
| `X.Y.Z`  | exactly that release (e.g. `0.2.0`): what `compose.yaml` pins             |
| `X.Y`    | the latest X.Y.x release (e.g. `0.2`): pin a minor version for fixes only |
| `latest` | the latest release, including the next minor version's changes            |
| `main`   | every merge to `main`: the bleeding edge, untested by a release           |

To build the image yourself (AVX-512 or Vulkan), build on the NAS, or build on a Mac and copy the image over.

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
cp .env.example .env   # compose.yaml sets LIBRARY_DIRS=/media/books
# edit compose.yaml: the books folder on the NAS (mounted read-only at /media/books)
mkdir -p data && sudo chown 1000:1000 data   # or set `user:` in compose.yaml
docker compose up -d
docker compose logs -f
```

Open `http://<nas>:8080`. If 8080 is already taken on the NAS (qBittorrent's web UI often uses it), change the host side of `ports` in `compose.yaml`, e.g. `"8081:8080"`, and open that port instead. The first book processed downloads the Whisper model (`MODEL`, base.en is about 150 MB) into `data/hf`; later starts reuse it. The log shows whisper.cpp's CPU features on model load (`AVX2 = 1`, `AVX512 = 1` with `AVX512=ON`). For the Vulkan image, uncomment `devices` and `group_add` in `compose.yaml` and use `image: earmark:vulkan`.

New books show up at the next scan (5 minutes by default); an admin's `POST /api/library/scan` scans now.

### Signing in

Earmark has accounts: each reader has their own positions and settings (theme, tint, library size, the reader's Aa settings); the library is shared, and only an admin changes it (rescan, Sync again, the review actions). Until the first admin exists, the server is _in setup_ and shows nothing else. Two ways out:

- **From the environment** (headless, no UI step): set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE` (a file holding the password; `ADMIN_PASSWORD` works too, not both) in `.env` or `compose.yaml`, which shows a compose `secrets:` entry. At start the server creates the admin and logs `created admin "<name>" from ADMIN_USERNAME`. Once the admin exists, the variables are ignored.
- **The setup page**: without them, the server logs a code at every start while in setup, `setup: open http://<this server>:8080/setup and enter code 4F7K-9QXD`. Open `/setup`, enter the code, and choose the admin's username and password (at least 8 characters).

Behind a reverse proxy, set `PUBLIC_URL` to the URL people open (e.g. `https://earmark.example.com`): it makes the session cookie `Secure` and is the only `Origin` accepted for changes. With an `https://` `PUBLIC_URL`, open Earmark at that URL: over plain `http://` (a LAN address, say) the browser drops the `Secure` cookie, and signing in comes back to the sign-in page. For plain-http use on the LAN, leave `PUBLIC_URL` unset. `SESSION_DAYS` (30) is how long a session lasts unused. Set `TRUSTED_PROXIES` to the proxy's own address or its Docker network's subnet (`docker network inspect <network>`; not a broad range such as `172.16.0.0/12`) so the audit log and the per-IP sign-in limits see the real client. Without it, every client shares the proxy's address, so 20 failed sign-ins from anyone hold everyone up; the server logs a warning when a proxy it doesn't trust sends `X-Forwarded-For`. With a proxy in front, don't publish Earmark's port: clients reaching it directly bypass the proxy. Every variable is in `.env.example`.

**Through a sign-in provider (OIDC)**, such as Authentik, beside passwords: set `PUBLIC_URL`, `OIDC_ISSUER`, `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET_FILE` (`compose.yaml` shows the secret), and register the redirect URI `https://earmark.example.com/api/auth/oidc/callback` and the post-logout URI `https://earmark.example.com/sign-in` at the provider (the server logs both at start). The sign-in page then has a button (`OIDC_BUTTON_TEXT`); `OIDC_AUTO_LAUNCH=true` skips the page, and `/sign-in?local` brings the password form back. A first sign-in links to the account with the same email, if the provider says it is verified (`OIDC_LINK_BY`, `OIDC_TRUST_UNVERIFIED_EMAIL`); an identity matching no account is refused unless `OIDC_AUTO_REGISTER=true`. With `OIDC_GROUPS_CLAIM` and `OIDC_ADMIN_GROUP`, members of the group are admins and others users, at every sign-in, and in setup the first member to sign in becomes the first admin. `OIDC_LINK_BY=username` trusts `preferred_username`, which most providers let users choose: it never links to an admin, but use it only if your provider controls usernames. Without the groups claim in the token, roles are left alone (the log says so). If the provider is down, passwords still sign in. Step by step for Authentik behind Traefik, with the scope mappings it needs: [docs/authentik.md](docs/authentik.md). Half-set OIDC variables stop the server at start, naming what is missing. A provider behind a private CA: mount its certificate into the container and set `SSL_CERT_FILE` to it (e.g. `- ./my-ca.pem:/certs/my-ca.pem:ro` and `SSL_CERT_FILE: /certs/my-ca.pem`), or add it to `/usr/local/share/ca-certificates` in your own image and run `update-ca-certificates`.

**Users, API keys and activity.** In Settings, admins add users, make them admins or readers, turn them off, set their passwords, unlink their sign-in provider and delete them, and read the activity log: sign-ins (and why one failed), sign-outs and every admin action, with the client's address, kept 90 days. The last admin can't be demoted, turned off or deleted. With a sign-in provider, each user connects it to their account from Settings. Every user can make API keys for scripts (for example a downloader asking for a rescan with `curl -X POST -H "Authorization: Bearer ek_…" https://earmark.example.com/api/library/scan`), shown once, with an optional expiry, and revoked there.

**Upgrading from a version without accounts.** The server now needs an admin before it shows anything: after the upgrade, set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE`, or use the setup code from `docker compose logs earmark`. Every saved position becomes the first admin's, and the first device that loads Earmark after the upgrade keeps its settings, which become theirs.

**Locked out?** `docker exec -it earmark earmark-server reset-password <username>` sets a new random password and prints it once, turns the account on, and signs it out everywhere; `--admin` also makes it an admin. It works while the server runs.

**No sign-in at all.** `AUTH_DISABLED=true` serves everything without accounts, as before: anyone who can reach the server can read, change and delete everything, so use it only on a trusted network. The server warns about it at start and hourly, and Settings says "Sign-in is off".

## Releases

Every crate and package has its own version, managed by [monochange](https://monochange.dev) from changesets. A change bumps its package and, through the dependency graph, the packages that use it: a `packages/ui` change bumps screens and the web app, not the server; a `crates/types` change bumps the server, not the web app. Three things get tags and GitHub releases: the **image** (`vX.Y.Z`, the root `package.json`), the **server** (`server/vX.Y.Z`) and the **web app** (`web/vX.Y.Z`). The image's version is what `/api/health` reports and Settings shows. The release PR also moves `compose.yaml`'s image pin to the new version.

**A changeset per PR.** A PR that changes code adds a changeset naming the packages it changed and saying what changed for someone using Earmark. Anything that goes into the image (the server, the web app, `crates/`, `packages/`, the `Dockerfile`) also names `earmark`, the image:

```sh
monochange create --package server --package earmark --type fix --reason "Scans no longer skip M4B files with uppercase extensions"
```

`--type feat` for a feature, `breaking` for a change that breaks something. While on 0.x, `feat` and `breaking` bump the minor version and `fix` the patch. CI's "Changeset" check fails a PR whose changesets don't cover every package it changed, and says which ones are missing. A `none` entry covers a package without releasing it: `server: fix` with `earmark: none` releases the server but not the image, for a change that doesn't reach the image's users. A PR that changes code but nothing anyone would notice in a release (CI, tooling, a refactor, tests) gets the `no-changeset-required` label instead. Docs, Markdown, `LICENSE`, `.github/` and Storybook need neither. A lockfile-only PR (`Cargo.lock`, `bun.lock`) needs one of the two: a changeset if the update ships in a release, else the label.

**How a release happens.** On each merge, monochange's GitHub App updates one release PR, `chore(release): prepare release`, which bumps the versions and writes the changelogs (`CHANGELOG.md` for the image, `apps/server/CHANGELOG.md`, `apps/web/CHANGELOG.md`). Merging it tags each released package, creates their GitHub releases (the newest image release is marked Latest) and, when the image is among them, publishes its `X.Y.Z`, `X.Y` and `latest` tags.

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
