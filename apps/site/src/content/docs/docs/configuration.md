---
title: Configuration
description: Every environment variable the server reads, with its default.
---

<!-- Generated from .env.example by `bun run config-reference` in apps/site: edit that file. -->

Every setting is an environment variable, set in `compose.yaml` or in an `.env` file (the [latest release](https://github.com/alexwine36/earmark/releases/latest)'s `.env.example` lists them all). Copy to .env and fill in. The server reads .env from its working directory or a parent; variables already set in the shell win over the file.

## `LIBRARY_DIRS`

The folders holding your ebooks (EPUB) and audiobooks (M4B, or a folder of MP3s), searched all the way down; several are separated by ':'. Required. compose.yaml sets /media/books.

```sh
LIBRARY_DIRS=/path/to/books
```

## `SCAN_INTERVAL_SECS`

Seconds between library scans; a failed scan retries sooner (default: 300).

```sh
SCAN_INTERVAL_SECS=300
```

## `DATA_DIR`

Where the database lives (default: ./data; the Docker image sets /data).

```sh
DATA_DIR=data
```

## `PORT`

The server's port; the web app's dev proxy follows it (default: 8080).

```sh
PORT=8080
```

## `ENGINE`, `MODEL`, `WORKERS`

Speech engine and model (from the Hugging Face cache), and how many books process at once.

```sh
ENGINE=whisper-cpp
MODEL=base.en
WORKERS=1
```

## `DENSE_PASS`, `DENSE_MAX_LOAD`

Once a book is synced, keep transcribing the audio between its samples in the background, improving the sync until the whole book is covered (about 1 s of work per 10 s of audio on a NAS). It runs only when nothing else is waiting, and on Linux only while the 1-minute load average is below DENSE_MAX_LOAD times the host's CPUs; its own work counts, so 0.5 keeps it to about half of an otherwise idle machine. A sync update that transcribes books again discards what it transcribed, and the pass then runs again.

```sh
DENSE_PASS=true
DENSE_MAX_LOAD=0.5
```

## `WEB_DIR`

The web app's build (default: /app/web, where the Docker image puts it). Running from the repo, `bun run dev` serves it on :3000 instead.

```sh
WEB_DIR=apps/web/dist/client
```

## `HF_HOME`

Models download into the Hugging Face cache (default ~/.cache/huggingface; the Docker image sets HF_HOME=/data/hf so they survive restarts).

```sh
HF_HOME=
```

## `ADMIN_USERNAME`, `ADMIN_PASSWORD`

Sign-in (docs/auth.md). With neither set, the server logs a one-time setup code at start (`setup: open …/setup and enter code 4F7K-9QXD`): open /setup and create the admin there. Set both to create the first admin at start instead; once it exists they are ignored (they never reset a password: `earmark-server reset-password <username>` does).

```sh
ADMIN_USERNAME=admin
ADMIN_PASSWORD=at-least-8-characters
```

## `ADMIN_PASSWORD_FILE`

Or the password from a file (a Docker secret); not both.

```sh
ADMIN_PASSWORD_FILE=/run/secrets/earmark_admin_password
```

## `PUBLIC_URL`

The URL people open. Makes the session cookie Secure for https, and is the only Origin accepted for changes (without it, the request's Host is).

```sh
PUBLIC_URL=https://earmark.example.com
```

## `SESSION_DAYS`

A session ends after this many days unused (default: 30).

```sh
SESSION_DAYS=30
```

## `MOBILE_REDIRECT_URIS`

The app's sign-in (docs/auth.md, Mobile sign-in): the addresses it may return to with its one-time code, comma-separated and matched exactly (default: earmark://auth).

```sh
MOBILE_REDIRECT_URIS=earmark://auth
```

## `MOBILE_ACCESS_MINUTES`

The app's access token lasts this many minutes; it then gets a new one (default: 60).

```sh
MOBILE_ACCESS_MINUTES=60
```

## `MOBILE_REFRESH_DAYS`

A device that hasn't used the app for this many days signs in again (default: 90). An idle limit: each time the app gets new tokens, it starts over.

```sh
MOBILE_REFRESH_DAYS=90
```

## `TRUSTED_PROXIES`

Behind a reverse proxy: the proxies whose X-Forwarded-For is believed (comma-separated IPs or CIDR ranges), so the audit log and the per-IP sign-in limits see the real client. Without it, every request seems to come from the proxy, and shares its limits. Use the proxy's network subnet (docker network inspect &lt;network>), not a broad range.

```sh
TRUSTED_PROXIES=172.20.0.0/16
```

## `AUTH_DISABLED`

true: no sign-in at all; anyone who can reach the server can read, change and delete everything. Only on a trusted network. The server warns at start and hourly.

```sh
AUTH_DISABLED=false
```

## `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`

Sign-in through an OpenID Connect provider (docs/auth.md, "OIDC sign-in"), beside passwords. OIDC_ISSUER turns it on and needs PUBLIC_URL, OIDC_CLIENT_ID and the secret. Register the redirect URI PUBLIC_URL/api/auth/oidc/callback and the post-logout URI PUBLIC_URL/sign-in at the provider (the server logs both at start).

```sh
OIDC_ISSUER=https://auth.example.com/application/o/earmark/
OIDC_CLIENT_ID=earmark
OIDC_CLIENT_SECRET=
```

## `OIDC_CLIENT_SECRET_FILE`

Or the secret from a file (a Docker secret); not both.

```sh
OIDC_CLIENT_SECRET_FILE=/run/secrets/earmark_oidc_client_secret
```

## `OIDC_SCOPES`

Space-separated; openid is always asked for (default: openid profile email).

```sh
OIDC_SCOPES=openid profile email
```

## `OIDC_BUTTON_TEXT`

The sign-in button's label (default: Sign in with SSO).

```sh
OIDC_BUTTON_TEXT=Sign in with SSO
```

## `OIDC_AUTO_LAUNCH`

true: skip the sign-in page and go straight to the provider (/sign-in?local shows it).

```sh
OIDC_AUTO_LAUNCH=false
```

## `OIDC_AUTO_REGISTER`

true: an identity matching no account gets a new one (username from preferred_username).

```sh
OIDC_AUTO_REGISTER=false
```

## `OIDC_LINK_BY`

A first sign-in links to the account whose email (verified by the provider) matches, default; or whose username matches preferred_username; or none (each user connects their identity in Settings). Careful with username: most providers let users choose preferred_username. It never links to an admin, but any other local account can be taken by a provider user who picks its name.

```sh
OIDC_LINK_BY=email
```

## `OIDC_TRUST_UNVERIFIED_EMAIL`

true: link by email even when the provider doesn't say it is verified.

```sh
OIDC_TRUST_UNVERIFIED_EMAIL=false
```

## `OIDC_GROUPS_CLAIM`, `OIDC_ADMIN_GROUP`

With both, the role follows the groups at every sign-in: members of the group are admins, others users (the last admin is never demoted). In setup, a member becomes the first admin.

```sh
OIDC_GROUPS_CLAIM=groups
OIDC_ADMIN_GROUP=earmark-admins
```
