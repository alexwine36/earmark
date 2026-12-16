---

title: Sign-in
description: Accounts, the first admin, a reverse proxy and sign-in providers.
---

Earmark has accounts. Each reader has their own positions, bookmarks and settings (theme, tint, library size, the reader's Aa settings). The library is shared, and only an admin changes it: rescans, Sync again, and fixing matches.

## The first admin

Until the first admin exists, the server is _in setup_ and shows nothing else. There are two ways out.

- **From the environment**, with no step in the browser: set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE` (a file holding the password; `ADMIN_PASSWORD` works too, but not both). `compose.yaml` shows them with a compose `secrets:` entry. At start the server creates the admin and logs `created admin "<name>" from ADMIN_USERNAME`. Once the admin exists, the variables are ignored.
- **The setup page**: without them, the server logs a code at every start while in setup: `setup: open http://<this server>:8080/setup and enter code 4F7K-9QXD`. Open `/setup`, enter the code, and choose the admin's username and password (at least 8 characters).

## Behind a reverse proxy

Set [`PUBLIC_URL`](../configuration/#public_url) to the URL people open, such as `https://earmark.example.com`. It makes the session cookie `Secure`, and it's the only `Origin` accepted for changes.

- With an `https://` `PUBLIC_URL`, open Earmark at that URL. Over plain `http://` (a LAN address, say) the browser drops the `Secure` cookie, and signing in comes back to the sign-in page. For plain http on a LAN, leave `PUBLIC_URL` unset.
- Set [`TRUSTED_PROXIES`](../configuration/#trusted_proxies) to the proxy's own address or its Docker network's subnet (`docker network inspect <network>`), not a broad range such as `172.16.0.0/12`. Then the activity log and the per-address sign-in limits see the real client. Without it, every client shares the proxy's address, so 20 failed sign-ins from anyone hold everyone up. The server logs a warning when a proxy it doesn't trust sends `X-Forwarded-For`.
- Don't publish Earmark's port: clients reaching it directly bypass the proxy.

A session lasts [`SESSION_DAYS`](../configuration/#session_days) (30) unused.

## A sign-in provider (OIDC)

Earmark signs people in through any OpenID Connect provider, beside passwords. [Authentik](../authentik/) has a step-by-step guide.

1. Set `PUBLIC_URL`, `OIDC_ISSUER`, `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET_FILE` (`compose.yaml` shows the secret).
2. At the provider, register the redirect URI `https://earmark.example.com/api/auth/oidc/callback` and the post-logout URI `https://earmark.example.com/sign-in`. The server logs both at start.

The sign-in page then has a button ([`OIDC_BUTTON_TEXT`](../configuration/#oidc_button_text)). `OIDC_AUTO_LAUNCH=true` skips the page, and `/sign-in?local` brings the password form back.

- **Linking.** A first sign-in links to the account with the same email, if the provider says the email is verified ([`OIDC_LINK_BY`](../configuration/#oidc_link_by), [`OIDC_TRUST_UNVERIFIED_EMAIL`](../configuration/#oidc_trust_unverified_email)). An identity that matches no account is refused unless `OIDC_AUTO_REGISTER=true`. `OIDC_LINK_BY=username` trusts `preferred_username`, which most providers let users choose: it never links to an admin, but use it only if your provider controls usernames.
- **Roles.** With [`OIDC_GROUPS_CLAIM` and `OIDC_ADMIN_GROUP`](../configuration/#oidc_groups_claim-oidc_admin_group), members of the group are admins and everyone else a reader, at every sign-in. In setup, the first member to sign in becomes the first admin. Without the groups claim in the token, roles are left alone, and the log says so.
- If the provider is down, passwords still sign in.
- Half-set OIDC variables stop the server at start, naming what's missing.
- A provider behind a private CA: mount its certificate into the container and set `SSL_CERT_FILE` to it (such as `- ./my-ca.pem:/certs/my-ca.pem:ro` and `SSL_CERT_FILE: /certs/my-ca.pem`), or add it to `/usr/local/share/ca-certificates` in your own image and run `update-ca-certificates`.

## Users, API keys and activity

In Settings, admins add users, make them admins or readers, turn them off, set their passwords, unlink their sign-in provider and delete them. The last admin can't be demoted, turned off or deleted. With a sign-in provider, each user connects it to their account from Settings.

Admins also read the activity log: sign-ins (and why one failed), sign-outs and every admin action, with the client's address, kept 90 days.

Every user can make API keys for scripts, shown once, with an optional expiry, and revoke them in Settings. For example, a downloader asking for a rescan:

```sh
curl -X POST -H "Authorization: Bearer ek_…" https://earmark.example.com/api/library/scan
```

## Locked out?

```sh
docker exec -it earmark earmark-server reset-password <username>
```

It sets a new random password and prints it once, turns the account on, and signs it out everywhere. `--admin` also makes it an admin. It works while the server runs.

## No sign-in at all

`AUTH_DISABLED=true` serves everything without accounts: anyone who can reach the server can read, change and delete everything, so use it only on a trusted network. The server warns about it at start and hourly, and Settings says "Sign-in is off".
