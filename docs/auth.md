# Accounts and sign-in

Earmark has no authentication today: every `/api` route is open to anyone who can reach the server. This is the design for accounts, sign-in and per-user data ([#39](https://github.com/alexwine36/earmark/issues/39)). It is for review before any code.

The examples use `https://earmark.example.com` for Earmark and `https://auth.example.com` for the identity provider.

## Principles

- **Never open by accident.** The server either has accounts or was told, by one variable, to run without them. There is no in-between.
- **Everything through the environment.** A compose install needs no config file and no UI step. Secrets take a `_FILE` variant. The admin UI may *show* settings (such as the redirect URI to register) but never stores them.
- **Local accounts always work.** OIDC is added on top. If the identity provider is down, a local password still signs in, and a recovery command exists for when no one can.
- **The library stays shared.** Reading positions become per user. Everything else about a book is the same for everyone.
- **Errors say why.** A failed sign-in logs the reason and shows it in words. Tokens, passwords and secrets are never logged.

## Flows

### First run

A new database has one placeholder admin with no username and no password (see [Data model](#data-model)). Until it is completed, the server is *in setup*: the API answers only the public routes, and the web app shows the setup page.

There are two ways out of setup:

| Way | How | When |
|---|---|---|
| **Env bootstrap** | `ADMIN_USERNAME` and `ADMIN_PASSWORD` (or `ADMIN_PASSWORD_FILE`) are set. At start, if the admin is still a placeholder, the server completes it with them and logs `created admin "<name>" from ADMIN_USERNAME`. Once an admin exists, the variables are ignored (they never reset a password). | Headless and compose installs. |
| **Setup page** | The server logs a one-time setup code at every start while in setup: `setup: open https://earmark.example.com/setup and enter code 4F7K-9QXD`. The page asks for the code, a username and a password, and signs the new admin in. | Someone at the server's log, with a browser. |

The setup code closes the race where whoever reaches a fresh server first becomes its admin. It is random, held in memory, and replaced at each start.

A password has at least 8 characters, from setup and from `ADMIN_PASSWORD` (the server refuses to start, naming it); usernames are trimmed and must not be blank. Recovery makes its own password.

With OIDC configured, the first admin can also be the first person to sign in through the provider *if* they are in `OIDC_ADMIN_GROUP`. That completes the placeholder the same way, without a local password. The recovery command still works for them.

> **Change from the recommendations:** "with no auth configured, refuse to start". Local accounts are always on, so a fresh install is never "unconfigured": it is in setup. Refusing to start there would rule out the setup page. The server refuses to start instead on *broken* auth config: an unreadable `_FILE`, OIDC set half way, a `PUBLIC_URL` that isn't a URL. It never serves data without a signed-in user unless `AUTH_DISABLED=true`.

### No auth (opt-in)

`AUTH_DISABLED=true` serves everything without sign-in, as today. Every request acts as the first admin (the placeholder until setup, so positions still have an owner). The server logs at start, and again every hour:

```
WARNING: AUTH_DISABLED=true: anyone who can reach this server can read, change and delete everything. Use it only on a trusted network.
```

The setup page and the sign-in page aren't shown. Settings shows "Sign-in is off" so it is never a surprise.

### Local sign-in

1. The web app posts `{username, password}` to `POST /api/auth/sign-in`.
2. The server finds the user by username (case-insensitive), checks the argon2id hash, and checks the account isn't disabled.
3. On success it creates a session, sets the cookie, records `last_login_at`, and answers with the user.

Failures answer `401` with a reason code and a message. The screen shows the message. Unknown user and wrong password give the same message on screen (no username probing) but different log lines.

Sign-in is rate limited per username: after 5 tries in 15 minutes, one per 30 seconds, answered `429` with `Retry-After`. A try counts when it starts, so a burst can't pass before the first fails; a success clears it. The usernames are folded to lowercase for the limit only (the lookup is as typed, since `NOCASE` folds only ASCII), longer than 256 bytes is refused, and at most 10,000 are tracked, the longest unused dropped first. Setup-code tries are limited the same way, as one name.

It is also limited per client IP (see `TRUSTED_PROXIES`), across usernames: after 20 failures in 15 minutes, one try per 30 seconds. Only failures count: a try counts when it starts, and a success takes that one try back (without clearing earlier failures), so a household signing in from one address is never throttled. `GET /api/auth/oidc/start` is limited per IP too, counting every request (each holds a pending sign-in): after 20 in 15 minutes, one per 30 seconds, answered with `rate_limited` on the sign-in page.

### OIDC sign-in

Authorization code flow with PKCE (S256), as a confidential client.

1. The sign-in page shows a button (`OIDC_BUTTON_TEXT`). With `OIDC_AUTO_LAUNCH=true` it goes straight to the provider, unless the URL has `?local` (the way back to the password form).
2. `GET /api/auth/oidc/start?next=/books/12` creates `state`, `nonce` and a PKCE verifier, keeps them in memory for 10 minutes keyed by `state`, and redirects to the provider's authorization endpoint.
3. The provider redirects back to `GET /api/auth/oidc/callback?code=…&state=…`.
4. The server takes (and removes) the pending login for `state`, exchanges the code with the client secret and verifier, and verifies the ID token: signature against the provider's JWKS, `iss`, `aud`, `exp`, `nonce`. All of that is the `openidconnect` crate's job, not ours.
5. It finds the account linked to (issuer, `sub`). If there is one, it signs in. If not, see *First-time linking*.
6. With `OIDC_GROUPS_CLAIM` and `OIDC_ADMIN_GROUP` set, the role follows the claim at every sign-in: in the group, admin; not, user. Without them, roles are set in Earmark only. A token without the groups claim (a provider not set up to send it, such as Authentik without the scope mapping) leaves the role as it is and logs a warning naming `OIDC_GROUPS_CLAIM`; it never completes the placeholder admin either. A sign-in never demotes the last admin who can sign in: they stay admin, and the log says `not demoting "<name>": the last admin (not in OIDC_ADMIN_GROUP)`. Phase W's admin UI uses the same guard.
7. It creates the session and redirects to `next` (a same-site path only; anything else becomes `/`).

Pending logins live in memory: a restart in the middle of a sign-in means pressing the button again. Step 2 also sets a cookie holding `state` (`earmark_oidc`: `HttpOnly`, `SameSite=Lax`, `Path=/api/auth/oidc`, 10 minutes), and the callback refuses a `state` that isn't the cookie's (`oidc_state`) and clears it: otherwise another site could send a visitor to the callback with its own code, signing them in as the attacker. Discovery runs at start and is cached. When a token's key ID isn't in the cached JWKS, the server rediscovers once and retries, which covers key rotation. If the provider is down at start, the server still starts, logs it, and retries discovery on the next OIDC sign-in; local sign-in is unaffected. One discovery runs at a time, and a failed one is remembered for 30 seconds, so sign-ins during an outage fail at once instead of each waiting for the timeout. At most 10,000 sign-ins are pending at once; past that, `/start` refuses (`oidc_busy`) rather than dropping one in progress. The provider's certificate is checked against the bundled web roots and the system's store, so a provider behind a private CA works once its certificate is added to the container (the website's Sign-in page).

#### First-time linking

An identity that isn't linked yet links to an existing account, or registers a new one:

| `OIDC_LINK_BY` | Links to the account whose… |
|---|---|
| `email` (default) | email matches the token's `email`, **and** the token says `email_verified: true` (unless `OIDC_TRUST_UNVERIFIED_EMAIL=true`). |
| `username` | username matches `preferred_username`, and the account isn't an admin. Most providers let users choose `preferred_username`, so a provider user could otherwise take a local admin's name and become them; an admin connects their identity themselves (*Connecting an identity*). |
| `none` | Never links; each user connects their identity themselves (*Connecting an identity*). |

No match: with `OIDC_AUTO_REGISTER=true` a new account is created (username from `preferred_username`, a number added if it is taken; no local password). With it off (the default), sign-in is refused.

An email the token doesn't say is verified never links. With `OIDC_AUTO_REGISTER=true` the identity then gets a new account; with it off, sign-in is refused with `oidc_unverified_email` (rather than `oidc_no_account`), so the person learns why.

When several accounts match (two share an email), none is linked: `oidc_no_account`, logged as such. Once linked, the account is found by (issuer, `sub`) only. A later change of email at the provider changes nothing.

Authentik sends `email_verified: false` unless a scope mapping says otherwise. The [Authentik guide](https://alexwine36.github.io/earmark/docs/authentik/) shows the mapping.

#### Connecting an identity

A signed-in user whose account has no identity yet sees **Connect** (with `OIDC_BUTTON_TEXT`) in Settings › Account, when OIDC is on. It opens `GET /api/me/oidc/connect`, behind the auth layer, which starts the same flow with the session's user and the session itself (its token's hash) stored in the pending sign-in (never taken from the URL). Only a cookie session starts it: an API key gets `403 session_required`, since a key that connected an identity would leave a sign-in behind that outlives it. Being a GET, it also refuses a `Sec-Fetch-Site` other than `same-origin` or `none` (`origin`), so another site can't start one. At the callback, the session must still exist and still be that user's (`signed_out` otherwise: a shared browser signed out, or signed in as someone else, links nothing). Then the identity (issuer, `sub`) is linked to that user, and the browser goes back to Settings › Account; no new session is made. An identity already linked to another account is refused (`oidc_already_linked`), as is an account that has one already (`oidc_has_link`: unlink first); nothing changes. Refusals at the start (`rate_limited`, `oidc_busy`, `oidc_provider`) come back to Settings › Account too. Both outcomes are in the audit log. A refusal comes back to `/settings/account?error=<code>`, which shows the message.

This is how admins and `OIDC_LINK_BY=none` installs link accounts: providers such as Authentik don't show people their `sub`, so typing one in isn't asked of anyone. An admin can *unlink* any user's identity in the admin UI.

### Sign-out

`POST /api/auth/sign-out` deletes the session and clears the cookie. For an OIDC session, when the provider advertises an `end_session_endpoint`, the answer carries a logout URL (with `id_token_hint` and `post_logout_redirect_uri` = `PUBLIC_URL/sign-in`) and the web app goes there, so the provider's session ends too. Otherwise the app goes to the sign-in page.

### API keys (phase W)

For scripts and integrations, such as a downloader telling Earmark to rescan.

- Created in Settings › Account by any user, for themselves: a name and an optional expiry. Shown once, as `ek_` plus 32 random bytes in base64url.
- Stored as a SHA-256 hash (the key is random and long, so a slow hash adds nothing). The list shows name, first 8 characters, created, last used, expiry.
- Sent as `Authorization: Bearer ek_…`. A key acts as its user, with the user's role. Revoking deletes it. A request with `Bearer` uses the key alone (never the cookie): an unknown, revoked or expired key, or one whose user is turned off, is `401 {code: "bad_key"}`. Turning the user back on brings their keys back; deleting the user deletes them, and so does a password reset (by an admin or `reset-password`): whoever had the old password may have made one.
- A key can't make or revoke keys, or connect an identity: those need a cookie session (`403 session_required`). Otherwise it does what its user can, admin routes included.
- Routes: `GET`/`POST /api/me/keys`, `DELETE /api/me/keys/{id}`.

### Admin (phase W)

Settings › Server › Users, for admins: every account with its role, last sign-in and whether it has a password or a connected identity; and, with OIDC on, the redirect URIs to register at the provider.

- **Create** a user: username, an optional email (for `OIDC_LINK_BY=email`), an optional password (without one, the account signs in only through the provider), and a role.
- **Make admin / make user**, **turn off / on** (turning off ends their sessions), **delete** (with their positions, sessions and keys), **set a password** (ends their sessions and revokes their API keys; unlike `reset-password`, it doesn't turn the account on), and **unlink** their OIDC identity (ending the sessions it signed in). A change of role and on/off together is all or nothing.
- The last admin who can sign in can't be demoted, turned off or deleted (`last_admin`), through `db::set_role` and `db::last_admin`, the guard OIDC's group sync uses. Unlinking isn't guarded: the recovery command remains. User 1, the first admin, can't be deleted (`first_admin`): `AUTH_DISABLED` and "in setup" rely on its row. It can be turned off or demoted like any other.
- Routes, each taking `Admin`: `GET`/`POST /api/admin/users`, `PATCH`/`DELETE /api/admin/users/{id}` (`{role, disabled}`), `PUT /api/admin/users/{id}/password`, `DELETE /api/admin/users/{id}/oidc`, and `GET /api/admin/audit`.

### Audit log (phase W)

Sign-ins (`sign_in`, with how: password, setup, oidc), failed ones (`sign_in_failed`, with the reason code), sign-outs, API keys made and revoked, identities connected (`oidc_linked`, `oidc_link_failed`), and every admin action, each with the user (for a failed sign-in, the account the typed name matches, else `(unknown)`: people type passwords there; the name at the time, so a row outlives its user), the client's IP and the time. Per-IP limits and the audit log's bound key an IPv6 client by its /64, which one client holds whole. Rows older than 90 days go as new ones are written. Settings › Server › Activity shows admins the newest 500. Only tries a rate limit counts are recorded, so no one can write rows without bound: not the refusals a limit turns away (`rate_limited`), not a callback whose `state` this server never started, and not setup on a server already set up.

### Recovery

```
docker exec -it earmark earmark-server reset-password <username>
```

It runs as a second process on the same database (SQLite WAL allows it), so the server can stay up. It:

- sets a new random password and prints it once,
- enables the account if it was disabled, and makes it admin with `--admin`,
- signs the user out everywhere (deletes their sessions).

An unknown username prints the list of usernames. It works for OIDC-only accounts too, so an admin can always get in with a password while the provider is down. No other subcommand: the admin UI does the rest.

### Failure cases

Each failure has a reason code (for tests and logs) and a message (for the screen). The log line adds detail the screen leaves out.

| Code | Message on screen | Logged |
|---|---|---|
| `bad_credentials` | Wrong username or password. | which one, and the username |
| `disabled` | This account is turned off. Ask an admin. | username |
| `rate_limited` | Too many tries. Wait 30 seconds and try again. | username, count |
| `setup_code` | That setup code isn't right. Check the server's log for the current one. | — |
| `admin_only` | Only an admin can do this. | — |
| `oidc_state` | The sign-in took too long or was started elsewhere. Try again. | state unknown or expired |
| `oidc_provider` | The sign-in provider can't be reached. Sign in with a password, or try later. | the HTTP or discovery error |
| `oidc_exchange` | The sign-in provider refused the sign-in: *{provider's error}*. | error and description; a redirect URI mismatch says which URI was sent |
| `oidc_token` | The sign-in provider's answer couldn't be trusted. Ask an admin to check the server's log. | which check failed: signature, issuer, audience (expected vs got), nonce, or expiry (with the clock difference, for skew) |
| `oidc_unverified_email` | Your email isn't verified by the sign-in provider, so it can't be matched to an account. Ask an admin. | the email, and the setting that allows it |
| `oidc_no_account` | No account here matches your sign-in. Ask an admin to add you. | `sub`, email, username, and that `OIDC_AUTO_REGISTER` is off |
| `oidc_busy` | Too many sign-ins are in progress. Try again in a minute. | the number pending |
| `oidc_provider_error` | The sign-in provider said: *{error_description}*. | the error query parameters |
| `oidc_already_linked` | That sign-in is already connected to another account. | `sub`, email, username, and both accounts |
| `oidc_has_link` | This account is already connected to a sign-in provider. | the account and the identity |
| `bad_key` | That API key was revoked or has expired. | — |
| `session_required` | Sign in to do that: an API key can't. (403) | — |
| `last_admin` | This is the last admin: make someone else an admin first. | — |
| `first_admin` | The first admin can't be deleted. Turn the account off instead. | — |
| `username_taken` | That username is taken. | — |

OIDC failures redirect to `/sign-in?error=<code>` and the page shows the message; the one table of messages is in `packages/screens` (the server only logs). For `oidc_exchange` and `oidc_provider_error` (only for a `state` this server started; otherwise `oidc_state`) the provider's words come as `&detail=`: anyone can write that into a link, so the page shows it only inside those two messages, as text, cut at 200 characters. Tokens, codes, secrets and passwords never appear in a log line or an error.

## Data model

One migration, appended to `MIGRATIONS` in `apps/server/src/db.rs` (v12). Mobile sign-in rebuilds `sessions` in v23:

```sql
-- v23: the app's devices are sessions too, with a stable id (their tokens rotate).
CREATE TABLE sessions (
  id INTEGER PRIMARY KEY,
  token_hash TEXT NOT NULL UNIQUE,              -- SHA-256 of the cookie's token, or the app's access token
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  seen_at INTEGER NOT NULL,                     -- a device's: its last refresh
  id_token TEXT,
  device TEXT,                                  -- the name the app gave; NULL: a browser
  refresh_family TEXT UNIQUE,                   -- SHA-256 of the refresh token's lasting part
  refresh_hash TEXT,                            -- SHA-256 of the current refresh token
  previous_hash TEXT,                           -- the one before: works for 30 s after a refresh
  expires_at INTEGER,                           -- the access token's expiry
  ip TEXT                                       -- where the device last refreshed from
);
```

A device has no separate `kind` column: `device IS NULL` is a browser. The cookie lookup ignores device rows, and the bearer lookup ignores browser rows. Phase W adds `api_keys` and `audit` in a second migration (v13) rather than shipping empty tables early:

```sql
-- v13
CREATE TABLE api_keys (
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  key_hash TEXT NOT NULL UNIQUE,                -- SHA-256 of the key
  prefix TEXT NOT NULL,                         -- its first 8 characters, to tell keys apart
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  expires_at INTEGER                            -- NULL: never
);
CREATE INDEX api_keys_by_user ON api_keys (user_id);
CREATE TABLE audit (
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,
  ip TEXT,
  username TEXT,                                -- at the time; or the name typed
  event TEXT NOT NULL,
  detail TEXT
);
CREATE INDEX audit_by_time ON audit (at);
```

```sql
-- v12: accounts. User 1 is the first admin: a placeholder (no username) until setup or the
-- env bootstrap completes it. Existing positions become its, so nothing is lost.
CREATE TABLE users (
  id INTEGER PRIMARY KEY,
  username TEXT UNIQUE COLLATE NOCASE,          -- NULL only for the placeholder
  email TEXT,
  password_hash TEXT,                           -- argon2id PHC string; NULL: OIDC only
  role TEXT NOT NULL CHECK (role IN ('admin', 'user')),
  disabled INTEGER NOT NULL DEFAULT 0,
  oidc_issuer TEXT,
  oidc_subject TEXT,
  created_at INTEGER NOT NULL,                  -- unix seconds
  last_login_at INTEGER,
  -- Settings that follow the user: a JSON object of the client's stores, e.g.
  -- {"earmark:appearance": {...}, "earmark:reader": {...}}. Opaque to the server.
  preferences TEXT NOT NULL DEFAULT '{}',
  UNIQUE (oidc_issuer, oidc_subject)
);
INSERT INTO users (id, role, created_at) VALUES (1, 'admin', unixepoch());
CREATE TABLE sessions (
  token_hash TEXT PRIMARY KEY,                  -- SHA-256 of the cookie's token
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  seen_at INTEGER NOT NULL,                     -- sliding expiry: SESSION_DAYS after this
  id_token TEXT                                 -- OIDC only: the hint for RP-initiated logout
);
CREATE INDEX sessions_by_user ON sessions (user_id);
-- positions gains its owner: rebuilt, since SQLite can't change a primary key.
CREATE TABLE positions_v12 (
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
  block_id TEXT NOT NULL,
  ms INTEGER NOT NULL,
  mode TEXT NOT NULL CHECK (mode IN ('read', 'listen')),
  updated_at INTEGER NOT NULL,
  text_pct INTEGER,
  place TEXT,
  PRIMARY KEY (user_id, book_id)
);
INSERT INTO positions_v12 SELECT 1, book_id, block_id, ms, mode, updated_at, text_pct, place
  FROM positions;
DROP TABLE positions;
ALTER TABLE positions_v12 RENAME TO positions;
```

**Why a placeholder user.** Existing positions must go to the first admin, who doesn't exist until setup. Alternatives were a nullable `user_id` claimed at setup, or a side table copied in at setup. Both need every position query, and the scan's merge of positions (`replace_library` moves a merged book's position), to treat unowned rows specially, and scans run before setup. A real row with id 1 keeps `NOT NULL`, the foreign key and the upsert's conflict target working unchanged. Setup and the env bootstrap then *complete* user 1 (`UPDATE users SET username = …, password_hash = … WHERE id = 1 AND username IS NULL`) rather than insert. "In setup" is that row still having no username.

A fresh database runs the same migration, so it has the placeholder too: one path for new and upgraded installs.

**Queries that change.** Every position query takes the user: `db::position`, `db::save_position`, the library's `BOOKS` join (`LEFT JOIN positions p ON p.book_id = books.id AND p.user_id = ?`), and the merge in `replace_library`, which moves each user's position (`ON CONFLICT (user_id, book_id)`). Clearing `place` on new chapters stays for all users.

**What stays shared.** Books, files, maps, covers, jobs, and review `decisions`: they describe the library, not a reader.

**Preferences.** Theme, Tint from cover and Library size, and the reader's Aa settings (page colour, text size, layout, follow-along), follow the user. They are one JSON column on `users`, not a table: they are always read and written whole and never queried, so the server stores them without knowing their shape. A new setting then needs no migration and no bindings change. The client already checks every stored value (`Checks` in `packages/screens/src/stored.ts`), so a stale or unknown value reads as the default. With `AUTH_DISABLED` they are user 1's. See [Preferences in the web app](#preferences-in-the-web-app).

**Sessions survive restarts.** They are in the database. A session ends after `SESSION_DAYS` unused, at sign-out, or when the user is disabled, deleted or has their password reset. `seen_at` is written at most once an hour per session, not on every request; when it is, the response sends the cookie again, so its `Max-Age` slides with it.

## Configuration

Every setting is an environment variable. Secrets also read from `<NAME>_FILE` (a path, for Docker secrets); setting both is an error.

**Naming: unprefixed, like the existing variables.** `DATA_DIR`, `PORT`, `LIBRARY_DIRS`, `WORKERS` and `MODEL` are unprefixed, and a container's environment is already Earmark's own. One rule for every variable beats renaming the existing ones (which would break every `.env` and `compose.yaml` out there) or mixing two styles. `EARMARK_VERSION` stays as it is: the image sets it, not the user.

| Variable | Default | Meaning |
|---|---|---|
| `AUTH_DISABLED` | `false` | `true`: no sign-in at all. Logs a warning at start and hourly. |
| `PUBLIC_URL` | — | The URL people open, e.g. `https://earmark.example.com`. Required with OIDC (it builds the redirect URI). Also decides the cookie's `Secure` flag (on for `https`) and the expected `Origin`. Without it: `Secure` off, `Origin` must match `Host`. |
| `ADMIN_USERNAME` | — | Env bootstrap: the first admin's username. Used only while in setup. |
| `ADMIN_PASSWORD`, `_FILE` | — | Its password, at least 8 characters. Both or neither of these two. |
| `OIDC_ISSUER` | — | e.g. `https://auth.example.com/application/o/earmark/`. Setting it turns OIDC on. |
| `OIDC_CLIENT_ID` | — | Required with `OIDC_ISSUER`. |
| `OIDC_CLIENT_SECRET`, `_FILE` | — | Required with `OIDC_ISSUER`. |
| `OIDC_SCOPES` | `openid profile email` | Space-separated; `openid` is always added. |
| `OIDC_BUTTON_TEXT` | `Sign in with SSO` | The sign-in button's label. |
| `OIDC_AUTO_LAUNCH` | `false` | Skip the sign-in page and go to the provider (`/sign-in?local` still shows the form). |
| `OIDC_AUTO_REGISTER` | `false` | Create an account for an unknown identity. |
| `OIDC_LINK_BY` | `email` | First-time linking: `email`, `username` or `none`. |
| `OIDC_TRUST_UNVERIFIED_EMAIL` | `false` | Link by email even when `email_verified` isn't `true`. |
| `OIDC_GROUPS_CLAIM` | — | The ID token claim holding groups, e.g. `groups`. |
| `OIDC_ADMIN_GROUP` | — | Members are admins, others users. Needs `OIDC_GROUPS_CLAIM`. |
| `SESSION_DAYS` | `30` | A session ends after this many days unused. |
| `MOBILE_REDIRECT_URIS` | `earmark://auth` | Comma-separated: where a sign-in the app started may return to with its code, matched exactly. |
| `MOBILE_ACCESS_MINUTES` | `60` | The app's access token lasts this long. |
| `MOBILE_REFRESH_DAYS` | `90` | A device that gets no new tokens for this many days signs in again. An idle limit: each refresh starts it over. |
| `TRUSTED_PROXIES` | — | Comma-separated IPs or CIDRs whose `X-Forwarded-For` is believed, e.g. `172.16.0.0/12`. The client IP (for the audit log and the per-IP limits) is the TCP peer; when that is trusted, it is the nearest `X-Forwarded-For` hop that isn't (the ones left of it, the client could have written). Ports and brackets in a hop are dropped; a hop that isn't an address stands for the client. Use the proxy's own address or network, not a broad range. A request with `X-Forwarded-For` from a peer not listed logs a warning once per run: without it every client shares the proxy's address and its limits. |

The redirect URI to register at the provider is `PUBLIC_URL` + `/api/auth/oidc/callback`, and the post-logout URI is `PUBLIC_URL` + `/sign-in`. The server logs both at start when OIDC is on; Settings › Server › Users shows them to admins.

`.env.example` and `compose.yaml` gain the variables, commented out, with `OIDC_CLIENT_SECRET_FILE` shown against a compose `secrets:` entry. The README's Docker section says what to set for each case.

Not configurable, on purpose: argon2 parameters (the crate's defaults, which follow OWASP), cookie name, rate limits.

## Server seams

### Routes

`router()` in `apps/server/src/main.rs` becomes two routers merged: a public one, and the rest behind one auth layer, so a new route is private unless someone adds it to the public list.

| Public (no session) | |
|---|---|
| `GET /api/health` | `{ok, version}` signed out (the Docker `HEALTHCHECK` uses it); adds `scan` when signed in, since it names library folders. |
| `GET /api/auth` | The caller's user (with their preferences) or `null`, whether the server is in setup, whether auth is disabled, and OIDC's button text and auto-launch. The web app's first call. |
| `POST /api/auth/setup` | Setup code, username, password. `409` once an admin exists. |
| `POST /api/auth/sign-in` | Local sign-in. |
| `POST /api/auth/sign-out` | Ends the session if there is one. |
| `GET /api/auth/oidc/start`, `GET /api/auth/oidc/callback` | OIDC. |
| `GET /api/auth/mobile/start`, `GET`/`POST /api/auth/mobile/pending/{id}`, `POST /api/auth/mobile/sign-in`, `POST /api/auth/mobile/token` | The app's sign-in (see *Mobile sign-in*). |
| the web app's files and SPA shell | They hold no data. |

Behind the auth layer: the other 14 routes of today, plus `/api/me/*` (own account: `PUT /api/me/preferences/{key}`, API keys, connecting an identity) and `/api/admin/*`. The `/api/{*rest}` 404 stays last, after the auth layer, so an unknown path signed out is `401`, not a hint about which paths exist.

### The auth layer

A `middleware::from_fn_with_state` on the private router:

1. With `AUTH_DISABLED`, user 1. Otherwise:
2. `Authorization: Bearer ek_…` → API key (W); any other `Bearer` → the app's access token (*Mobile sign-in*); else the `earmark_session` cookie → session. Neither, or expired: `401 {code: "signed_out"}`.
3. A disabled user's sessions are deleted at disable time, so there is no per-request check of that.
4. The `User` (id, role) goes into the request's extensions; handlers that need it take `Extension<User>`.

**The Origin check** is a second layer, over all of `/api`, public routes included, as Go's `CrossOriginProtection` does it. A request other than `GET`/`HEAD` with `Sec-Fetch-Site` passes only when it is `same-origin` or `none` (a sibling subdomain sends `same-site`, and is refused). Without that header, its `Origin` must match `PUBLIC_URL` (or, without it, `Host`). Anything else is `403`. That, with `SameSite=Lax`, is the CSRF protection, and it covers sign-in (another site mustn't sign a visitor into its own account) and sign-out. A request with neither header passes: browsers send them on every such request, so it isn't from one; nor is a request with `Authorization: Bearer`, which a browser never adds by itself.

Admin-only routes check `role` in one small extractor (`Admin`), used by the handlers that need it.

**Which routes are admin-only?** Reading, listening and saving a position are for every user. `POST /api/library/scan`, `process`, and the review actions (`confirm`, `split`, `choose`, `pair`) change the shared library, so they are admin-only (see [Decisions](#decisions)).

### Cookie

`earmark_session=<32 random bytes, base64url>; HttpOnly; SameSite=Lax; Path=/; Max-Age=<SESSION_DAYS in seconds>`, plus `Secure` when `PUBLIC_URL` is `https`. The database holds only its SHA-256.

### Media requests

`<audio>`, `<img>` and the reader's assets can't send custom headers. They don't need to: they are same-origin `GET`s, so the browser sends the session cookie with them. Nothing changes in `audio`, `cover` or `assets` beyond being behind the layer. Their `Cache-Control` is already `private` (covers, assets), so no shared cache keeps them for another user. Tokens never go in query strings, where they would end up in proxy logs.

### The web app

The SPA shell and its assets stay public. In `packages/screens`:

- `DataClient` gains `auth()`, `signIn()`, `setup()`, `signOut()` and `savePreference()`.
- The root route calls `auth()` before anything else: in setup, it goes to `/setup`; signed out, to `/sign-in?next=<path>`; otherwise on as now.
- `httpClient`'s `get`/`send` turn a `401` into a redirect to `/sign-in?next=<path>` (a session that ran out mid-read). The position save on page hide (`keepalive`) loses that one save, which is fine: the next sign-in picks up from the last saved one.
- New screens: **Sign in** (username, password, the OIDC button, the error message from `?error=`) and **Setup** (code, username, password). Settings gains the account: who is signed in, Sign out, and (W) API keys and, for admins, users.

All are shared screens in `packages/screens` with Storybook stories, so the mobile app can reuse them.

### Preferences in the web app

`useStored` (`packages/screens/src/stored.ts`) stays the one seam: `useAppearance` and the reader's `useSettings` keep calling it, unchanged. Local storage stays too, as this device's copy. It is what `themeScript` reads before the first paint, and what a future offline app reads. The server's copy is the truth.

- **API.** `GET /api/auth` carries the user's `preferences`, so no second request is made before the first screen. `PUT /api/me/preferences/{key}` replaces one store (`earmark:appearance` or `earmark:reader`; another key is `400`), so a reader save and an appearance save never overwrite each other. The body is a JSON object of at most 4 KiB; anything else is `400`.
- **Sign-in and load.** When `auth()` answers, each store the server has is written to local storage with `save()`, which tells every reader and `watchTheme`, so the theme and the library size change at once. So a first sign-in on a new device takes the user's settings.
- **Saving.** `save()` also sends the store with `client.savePreference(key, value)`. The root route hands `stored.ts` that function once `auth()` answers (one module-level setter, as `stored.ts` keeps its state today). A failed send logs and keeps the local copy; the next save sends it again.
- **Before `/api/auth` answers.** This device's copy, as today: the right theme on a device used before, the system theme on a new one. The root route renders nothing else until `auth()` answers (it needs the answer to pick sign-in, setup or the app), so only the theme can change after first paint, and only on a new device.
- **Upgrade.** On first load after the upgrade, a store the user has nothing saved for on the server takes this device's value: it is sent with `savePreference`. The first device to load wins; later devices then take the server's. Local storage also records whose copy it is (`earmark:user`, the user id), and a device's values are sent only when that is unset (from before the upgrade) or the same user.
- **Sign-out** removes both stores and `earmark:user` from local storage. A session that ran out without a sign-out leaves them, but the owner check above keeps the next person from inheriting them.

## Crates

| Crate | For | Why |
|---|---|---|
| `openidconnect` 4 | Discovery, PKCE, nonce, code exchange, ID token and JWKS checks, end-session URL | The maintained, complete OIDC client for Rust. Every check in the recommendations is its job; we only choose what to do with the result. Uses `reqwest` 0.12, already in the tree. |
| `argon2` (RustCrypto) | Password hashes | argon2id with OWASP defaults, PHC strings, constant-time verify. Hashing runs in `spawn_blocking`. |
| `sha2` (RustCrypto) | Session token and API key hashes | Random 256-bit tokens need a fast hash, not a password hash. |
| `base64` | Session tokens, API keys, passwords from recovery (base64url) | Already in the tree. |
| `rand` 0.9 | Session tokens, API keys, setup code, passwords from recovery | Already in the tree; `rand::rng()` is a CSPRNG. |
| `ipnet` | `TRUSTED_PROXIES` (W) | Already in the tree. |

Not used:

- **`tower-sessions`**: our session is one table and two queries, and there is no maintained rusqlite store. Its store trait would be an interface with one implementation.
- **A rate limit crate** (`governor`, `tower_governor`): the limit is per username on one route, a small in-memory map.
- **`clap`**: one recovery subcommand reads `std::env::args`.
- **`axum-extra`**: the session cookie is found in the `Cookie` headers (every one, split on `;`) in a few lines, and set with one `format!`.
- **JWTs for sessions**: a server-side session can be revoked; a JWT can't, short of a deny list that is a session table anyway.

## Phases

### U: local accounts, sessions, per-user positions

- Migration v12; `users`, `sessions`, and per-user positions through every position query.
- Per-user preferences: the column, `PUT /api/me/preferences/{key}`, and `useStored` synced through `DataClient`.
- Setup page with the setup code, the env bootstrap, local sign-in and sign-out, the auth layer, `AUTH_DISABLED`, the config checks at start.
- The admin-only routes. `GET /api/auth`. Health split.
- Web: Sign in, Setup, the root route check, the `401` redirect, Sign out in Settings.
- `earmark-server reset-password <username> [--admin]`.
- Per-username rate limit on sign-in.
- `.env.example`, `compose.yaml`, README.

Acceptance:

- An upgraded database keeps every position, and they are the first admin's once setup completes it. Positions saved before setup (with `AUTH_DISABLED`) are too.
- Two users read the same book; each sees their own position and library progress.
- A user's theme, tint, library size and Aa settings follow them to a new device at sign-in. After the upgrade, the first device loaded keeps its settings and they become the user's.
- Fresh install with `ADMIN_USERNAME`/`ADMIN_PASSWORD_FILE`: sign in works with no UI step. Without them, the log shows the setup code and the page needs it.
- Every private route answers `401` without a session; a `PUT` with a foreign `Origin` answers `403`.
- A session survives a container restart, and ends at sign-out, password reset and disable.
- `reset-password` works while the server runs, and an OIDC-only account can then sign in with it.
- The server refuses to start with `ADMIN_PASSWORD` and `ADMIN_PASSWORD_FILE` both set, or a `_FILE` it can't read, naming the variable.

Tests (`cargo nextest`, in-process like `reader_endpoints`): the migration from a v11 database with positions; one table test over every route listing public vs private (fails when a route is added without a decision); a session's lifecycle; the Origin check; the rate limit; setup's code and `409`; the merge of a merged book's positions for two users. the preferences `PUT` (one store doesn't touch the other; a non-object or oversized body is `400`). Bun tests for the client's `401` redirect, the root route's choice of page, and `stored.ts`: server values win at load, a store the server lacks is sent from the device, a save is sent, sign-out clears both stores; Storybook stories for the two new screens.

### V: OIDC sign-in

- `openidconnect` client from discovery; start and callback; pending logins in memory; JWKS refresh on an unknown key.
- Linking by (issuer, `sub`), first-time linking by `OIDC_LINK_BY`, auto-register, roles from groups, and the last-admin guard (W reuses it).
- RP-initiated logout. The sign-in button and auto-launch. The failure codes and messages above.

Acceptance:

- With a provider configured, a linked user signs in; an unlinked one with a verified, matching email is linked, then found by `sub` after their email changes.
- Unverified email with `OIDC_AUTO_REGISTER=false`: refused, with the `oidc_unverified_email` message on screen and the reason in the log.
- With the provider stopped, the server starts and local sign-in works.
- No log line contains a token, code or secret (a test greps captured logs for the mock provider's values).

Tests: a mock provider in-process (an axum router serving discovery, JWKS, token and end-session, signing ID tokens with a test RSA key). One case each:

| Case | Expected |
|---|---|
| success, existing link | signed in, session cookie set |
| unknown or reused `state` | `oidc_state` |
| wrong `nonce` | `oidc_token` (nonce) |
| expired ID token | `oidc_token` (expiry) |
| wrong `aud` | `oidc_token` (audience, expected and got) |
| bad signature | `oidc_token` (signature) |
| key rotated (new `kid`) | rediscovers, signs in |
| token endpoint error (e.g. `invalid_grant`) | `oidc_exchange` with the provider's description |
| unverified email, link by email | `oidc_unverified_email` |
| unknown user, auto-register off | `oidc_no_account` |
| unknown user, auto-register on | new account, username de-duplicated |
| in `OIDC_ADMIN_GROUP` / not | admin / user, and it changes at the next sign-in |
| the only admin, no longer in `OIDC_ADMIN_GROUP` | stays admin, logged |
| `next=https://evil.example` | redirects to `/` |

### W: admin, API keys, audit, proxies, guide

- Admin UI in Settings: list users with last sign-in; create, disable, delete; reset a local password; unlink an OIDC identity; the redirect URIs to register. V's last-admin guard also stops demoting, disabling or deleting the last admin here.
- Connecting an identity: Settings' **Connect** for a signed-in user, through the OIDC flow (see *Connecting an identity*); an admin doesn't type a `sub`.
- API keys (migration v13: `api_keys`), in Settings for every user.
- Audit log (v13: `audit`): sign-ins and failures, sign-outs, and every admin action, with user, IP and time. Kept 90 days. Shown to admins.
- `TRUSTED_PROXIES`, the client IP from `X-Forwarded-For` only through them, a per-IP sign-in limit (failures only), and a per-IP limit on `GET /api/auth/oidc/start`.
- The Authentik guide (`apps/site/src/content/docs/docs/authentik.md`): the provider (confidential client, grant types limited to authorization code and refresh token, the redirect URIs), the `email_verified` scope mapping, the `groups` scope mapping, Traefik labels, the variables, and a compose example with `_FILE` secrets.

Acceptance: an admin manages users without the database; a key works as `Bearer`, stops when revoked or expired, and is shown only once; the audit log records a failed sign-in with its reason; behind a trusted proxy the log shows the real client IP, and an untrusted `X-Forwarded-For` is ignored.

Tests: the last-admin guard in the admin routes; key expiry and revoke; proxy trust (trusted vs untrusted peer); an admin route answers `403` for a user; the per-IP limits (a household's successes never count; `/start` counts every request); connecting an identity, and refusing one linked elsewhere.

### Mobile sign-in ([#92](https://github.com/alexwine36/earmark/issues/92))

The app signs in through the system browser, on the normal sign-in page, with a password or the provider. The browser then goes back to an allow-listed app URI with a one-time code, and the app exchanges the code for an access token and a refresh token. The OIDC client secret stays on the server, and the browser is left without an Earmark session. With `AUTH_DISABLED`, these routes answer `404`: the app needs no token.

1. The app makes a PKCE verifier (43 to 128 random characters) and its S256 challenge (`base64url(sha256(verifier))`, no padding), and a random `state`. It opens:

   ```
   GET /api/auth/mobile/start?redirect_uri=earmark://auth&state=<state>&device=<name>&code_challenge=<challenge>&code_challenge_method=S256
   ```

   Each value is checked before anything is kept:
   - `redirect_uri` must be one of `MOBILE_REDIRECT_URIS`, exactly (`redirect_uri`).
   - `state` must be 1 to 512 bytes (`state`).
   - `device` must be 1 to 100 characters after trimming, with no control characters (`device`). It is stored as given and shown as text.
   - The challenge must be S256 (`code_challenge`); `plain` or none is refused.

   Each refusal is `400 {code, message}` and never redirects. Starts count against the per-IP limit that `/api/auth/oidc/start` uses (`429 rate_limited`). The start is kept in memory for 10 minutes under a random id, and the browser goes to `/sign-in?mobile=<id>`.
2. The sign-in page first asks: "Sign in the Earmark app on <device>?", with **Continue** and **Cancel**. The device name comes from the server (`GET /api/auth/mobile/pending/{id}` → `MobilePending {device}`), not from the link, and is shown as text. Anyone can start a sign-in and send someone its link, so nothing goes on without this yes:
   - **Continue** posts to `POST /api/auth/mobile/pending/{id}`, which `check_origin` guards like every `/api` POST, so another site can't send it. It keeps the hash of a new random secret with the start, and gives the browser the secret as the `earmark_app_sign_in` cookie (HttpOnly, SameSite=Lax, `Path=/api/auth`, 10 minutes).
   - **Enforcement:** the password form, `/api/auth/oidc/start?mobile=` and the code all need that cookie, compared in constant time. Whoever started the sign-in can say yes in their own browser, but that doesn't help them in someone else's.
   - **Unconfirmed starts:** an unconfirmed provider start goes back to the page that asks. A password or provider sign-in that ends without the yes uses the start up (`mobile_expired`).
   - **No auto-launch:** `OIDC_AUTO_LAUNCH` never applies to these sign-ins.

   After Continue comes the usual form and the provider's button, with "This browser stays signed out." A browser already signed in still sees the form: it signs in the app, whoever the browser is.
   - **Password:** the form posts `{mobile, username, password}` to `POST /api/auth/mobile/sign-in`. It goes through the same checks, limits and audit rows as `POST /api/auth/sign-in`. It answers `{url}` and sets no cookie.
   - **Provider:** the button goes to `/api/auth/oidc/start?mobile=<id>`. The callback ends in a redirect to the app's URI instead of a session. A refusal comes back to `/sign-in?mobile=<id>&error=…`, so the user can try again for the app.
3. The browser goes to `earmark://auth?code=<code>&state=<state>`. The code is 32 random bytes, kept hashed in memory for one minute, and works once. The start it came from is used up too. If the start was older than 10 minutes, the sign-in is refused with `mobile_expired`. If 10,000 codes are already waiting, it is refused with `503 oidc_busy`.
4. The app exchanges the code:

   ```
   POST /api/auth/mobile/token
   {"grant": "code", "code": "…", "state": "…", "codeVerifier": "…"}
   → 200 {"accessToken": "…", "refreshToken": "…", "expiresIn": 3600}
   ```

   The code is taken before it is checked, so a wrong `state` or verifier uses it up. The verifier must be 43 to 128 of `A-Z a-z 0-9 - . _ ~` ([RFC 7636](https://www.rfc-editor.org/rfc/rfc7636#section-4.1)). An account turned off since step 2 gets no tokens. The `redirect_uri` isn't sent again here: with PKCE required, the verifier already binds the exchange to the app that started it, as in OAuth 2.1.
5. The app sends `Authorization: Bearer <accessToken>` on every request (access tokens start with `ea_`, API keys with `ek_`), media included, since it fetches audio itself. No token goes in a URL. `GET /api/auth` tells it who it is.
6. Before `expiresIn` runs out (or on a `401`), it refreshes:

   ```
   POST /api/auth/mobile/token
   {"grant": "refresh", "refreshToken": "…"}
   → 200 {"accessToken": "…", "refreshToken": "…", "expiresIn": 3600}
   ```

   Both tokens are replaced, and the old access token stops working at once. A refresh token older than `MOBILE_REFRESH_DAYS` since the device's last refresh signs in again.
7. To sign out, the app sends `POST /api/auth/sign-out` with its access token as `Bearer`. That ends the device.

Every refused grant is `401 {code: "signed_out"}`; the reason is in the server's log only. The app's answer is always the same: sign in again. A private route with an expired or revoked access token answers `401 signed_out` as well (an API key answers `bad_key`).

**Refresh token reuse.** A refresh token is `<family>.<secret>`. The family stays the same for the device's life, and the secret changes at every refresh. The server keeps hashes of both: the family's, to know the device, and the whole current token's. A refresh token whose family is known but isn't the current one is an old one. Someone else may hold it, so the device is signed out (`device_reuse_revoked` in the audit log), and every token it has stops working. One exception: an answer can get lost. For 30 seconds after a refresh, the token it replaced works once more and gets new tokens; the ones in the lost answer then stop working. The 30 seconds don't restart. Any older token, or the one before after that, is a reuse. The app should still refresh one at a time. A made-up token with an unknown family signs nobody out.

**Why PKCE as well as `state`.** Custom URI schemes aren't exclusive: another app can register `earmark://`, and the code and `state` travel in the same URL. The verifier never leaves the app ([RFC 8252](https://www.rfc-editor.org/rfc/rfc8252#section-8.1)). That stops a hostile app from using a code it catches from a sign-in the real app started. It doesn't stop a sign-in the hostile app started, which is why the page asks first and the user sees the device name. The lasting fix is a universal link: an `https://` redirect URI that only the real app can open (Apple's associated domains). `MOBILE_REDIRECT_URIS` already takes one.

**The browser.** No Earmark cookie is set, and a session the browser already had is left as it was. After a provider sign-in, the browser may still be signed in *at the provider*, as for any site using it: the next sign-in there, for the app or the web, may skip its password page. On iOS, an ephemeral `ASWebAuthenticationSession` avoids that if wanted.

**Devices.** Each app sign-in is a session (`device` set; see the v23 data model): Settings › Account › Devices lists them for their user, with the name the app gave, when it signed in, and when and from where (`TRUSTED_PROXIES` applies) it last got tokens. Revoke ends one at once. An admin's Users list shows each user's count with **Sign out N devices**, which asks for a second click. Devices end with the user's other sessions: at a password reset, when the user is turned off (and stay ended when they're turned back on) or deleted, and, for a device signed in through the provider, when the identity is unlinked. Like an API key, an access token can't make or revoke API keys or connect an identity (`403 session_required`). It can list and revoke devices.

**Pairing with a QR code** ([#99](https://github.com/alexwine36/earmark/issues/99)). A signed-in browser's Settings › Devices › Connect a phone makes a pairing code (`POST /api/me/devices/pair` → `PairingCode {code, server, expiresIn}`) and shows `earmark://connect?server=<server>&pair=<code>` as a QR code. `server` is `PUBLIC_URL`'s origin, or `null`: then the page's own origin. The app trades it for tokens with `{"grant": "pair", "code": "…", "device": "<name>"}`, which makes a device like any other sign-in.
- Only a browser's session makes a code (`403 session_required` for an access token or an API key): a device mustn't make more devices. It is a POST, so `check_origin` guards it.
- The code is 32 random bytes, kept hashed in memory, and works once within 3 minutes. It is bound to the browser session that showed it, and the device is that session's user's: when the session ends (sign-out, a password reset, the user turned off), so does the code. A restart voids every code. At 10,000 waiting, `503 oidc_busy`.
- A user makes 5 codes in 15 minutes, then one per 30 seconds (`429 rate_limited`). Not configurable, like the other limits.
- A turned-off user's code gets no tokens. A refused pairing is `401 signed_out`, as for every grant.
- No PKCE: the code goes straight from the screen to the camera, never through a redirect another app could catch. Whoever can read the screen within the 3 minutes can pair, which is why the code stays hidden until **Show code**.
- Audit log: `pair_code_created`, then `device_paired` (the device's name) when it is used.

**What the app must handle** (for the app and QR pairing, #93 and #99):
- Access tokens start with `ea_`. Anything else sent as `Bearer` is looked up as an API key (`ek_`).
- `503 {code: "oidc_busy"}`: too many sign-ins are waiting (the start, or the code at the end). Try again in a minute.
- `401 {code: "signed_out"}`: from the token endpoint or any private route. Sign in again.
- **Refreshes:** one at a time. A retry with the same refresh token within 30 seconds is fine.
- **Token request:** it carries no `redirect_uri`, only the verifier.

Routes and their shapes (types in `crates/types`, so `@repo/bindings` has them):

| Route | Body → answer |
|---|---|
| `GET /api/auth/mobile/start` | query as above → `303` to `/sign-in?mobile=<id>` |
| `GET /api/auth/mobile/pending/{id}` | → `MobilePending {device}`, or `400 mobile_expired` |
| `POST /api/auth/mobile/pending/{id}` | the user's yes → `204` and the `earmark_app_sign_in` cookie, or `400 mobile_expired` |
| `POST /api/auth/mobile/sign-in` | `MobileSignIn {mobile, username, password}` → `MobileSignedIn {url}` |
| `POST /api/auth/mobile/token` | `MobileGrant` (`{grant: "code", code, state, codeVerifier}`, `{grant: "refresh", refreshToken}` or `{grant: "pair", code, device}`) → `MobileTokens {accessToken, refreshToken, expiresIn}` |
| `POST /api/me/devices/pair` | a browser's session → `PairingCode {code, server, expiresIn}` |
| `GET /api/me/devices` | → `Device[]` `{id, name, createdAt, lastUsedAt, ip}` |
| `DELETE /api/me/devices/{id}` | → `204`, or `404` |
| `DELETE /api/admin/users/{id}/devices` | admin → `204` |

Audit log: `device_signed_in` (the device's name) when the code is exchanged, plus the browser step's `sign_in` or `sign_in_failed` as for the web. Also `device_reuse_revoked`, `device_revoked` (by its user) and `devices_revoked` (by an admin, with the count).

Also later: a read-only guest role.

## Decisions

Answered by the user on 2026-12-15, except where marked as a recommendation.

| Question | Answer |
|---|---|
| Naming: unprefixed (`OIDC_ISSUER`) or `EARMARK_OIDC_ISSUER`? | Unprefixed, matching every existing variable (see [Configuration](#configuration)). |
| Should the library-changing routes (rescan, Sync again, the review actions) be admin-only? | Yes. They change what every reader sees. |
| A fresh server with nothing set: refuse to start, or serve setup only? | Serve setup only, guarded by the setup code in the log. Refuse to start only on broken config. |
| Where do existing positions go? | To user 1, the placeholder admin that setup or the env bootstrap completes. |
| Should preferences (theme, tint, library size) follow the user? | Yes, stored on the server per user, from phase U. The reader's Aa settings too (one mechanism). |
| Can OIDC group sync demote the last admin? | No. The guard is in V; W reuses it. |
| Session lifetime and rate limits configurable? | `SESSION_DAYS` (default 30) is. Rate limits stay fixed. |
| Default for `OIDC_LINK_BY`? | Recommendation: `email`, which with the verified-email rule is safe and needs no admin step. |
| Sessions after a container restart? | Recommendation: they survive (stored in the database). |
| Keep the audit log how long? | Recommendation: 90 days, not configurable. |
