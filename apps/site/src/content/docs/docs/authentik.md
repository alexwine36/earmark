---

title: Signing in with Authentik
description: Authentik as Earmark's sign-in provider, behind Traefik, with Docker secrets.
---

Earmark signs people in through any OpenID Connect provider ([Sign-in](../sign-in/#a-sign-in-provider-oidc)). This guide sets it up with [Authentik](https://goauthentik.io), behind Traefik, with Docker secrets. The examples use `https://earmark.example.com` for Earmark and `https://auth.example.com` for Authentik; use your own.

Local passwords keep working beside it: if Authentik is down, an account with a password still signs in, and `earmark-server reset-password` gives one to anyone who needs it.

## 1. The provider

In Authentik, **Applications › Applications › New Application**. Name it Earmark, with the slug `earmark`, and choose **OAuth2/OpenID Provider** as the provider type. On the provider page:

| Setting                    | Value                                                                                                                                        |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Client type                | **Confidential**. Earmark keeps the secret on the server and also uses PKCE.                                                                 |
| Client ID                  | Keep the generated one; it is `OIDC_CLIENT_ID`.                                                                                              |
| Client Secret              | Keep the generated one; it goes in the secret file for `OIDC_CLIENT_SECRET_FILE`.                                                            |
| Redirect URIs              | Strict: `https://earmark.example.com/api/auth/oidc/callback`. Add `https://earmark.example.com/sign-in` too, where sign-out comes back to.   |
| Signing Key                | A certificate, such as the self-signed one Authentik makes, so ID tokens are signed with RS256 and the keys are published.                   |
| Grant types                | Authorization code and refresh token only, where your version of Authentik offers the choice. Earmark uses only the authorization code flow. |
| Include claims in id_token | **On.** Earmark reads `email_verified` and `groups` from the ID token, not from the userinfo endpoint.                                       |

Earmark logs both URIs at start, and Settings › Server › Users shows them to admins. They are `PUBLIC_URL` + `/api/auth/oidc/callback` and `PUBLIC_URL` + `/sign-in`.

The issuer is the application's URL with the slug and a trailing slash: `https://auth.example.com/application/o/earmark/`. That is `OIDC_ISSUER`. Earmark finds the rest through discovery.

## 2. The scopes

Earmark asks for `openid profile email` (`OIDC_SCOPES`). Two claims need care.

### `email_verified`

Earmark links a first sign-in to an existing account by email only when the token says the email is verified (`OIDC_LINK_BY=email`, the default). Since 2025.10, Authentik's default `email` mapping says `email_verified: false`, so no one is linked by email, and sign-in is refused with "Your email isn't verified".

If Authentik's emails are ones you trust (you, not your users, set them), add a scope mapping that says so. Go to **Customization › Property Mappings › New Property Mapping › Scope Mapping**:

- Name: `Earmark email (verified)`
- Scope name: `email`
- Expression:

  ```python
  return {
      "email": request.user.email,
      "email_verified": True,
  }
  ```

In the provider's **Scopes**, replace the default `email` mapping with this one. Don't assign both.

This tells Earmark that every Authentik user's current email is theirs. If your users can change their own email in Authentik, don't do this. Use `OIDC_LINK_BY=none` instead, and have each person connect their sign-in from Settings › Account (**Connect**), signed in with their password.

### `groups`

With `OIDC_GROUPS_CLAIM=groups` and `OIDC_ADMIN_GROUP` set, the role follows the group at every sign-in: members are admins, the rest are readers. Authentik's default `profile` mapping sends the user's group names as `groups`, so keep it on the provider's **Scopes**. If you replaced it with your own profile mapping, make sure that one returns `groups` too.

Without the claim in the ID token (the profile mapping removed, or **Include claims in id_token** off), Earmark leaves roles as they are and logs a warning naming `OIDC_GROUPS_CLAIM`. It never demotes the last admin.

## 3. The variables

| Variable                                | Value here                                                                                                                                                                                                               |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `PUBLIC_URL`                            | `https://earmark.example.com`                                                                                                                                                                                            |
| `TRUSTED_PROXIES`                       | The subnet of the network Traefik and Earmark share (`docker network inspect traefik`), such as `172.20.0.0/16`, so the audit log and the sign-in limits see the real client. Not a broad range such as `172.16.0.0/12`. |
| `OIDC_ISSUER`                           | `https://auth.example.com/application/o/earmark/`                                                                                                                                                                        |
| `OIDC_CLIENT_ID`                        | The provider's Client ID.                                                                                                                                                                                                |
| `OIDC_CLIENT_SECRET_FILE`               | `/run/secrets/earmark_oidc_client_secret` (or `OIDC_CLIENT_SECRET`, not both).                                                                                                                                           |
| `OIDC_BUTTON_TEXT`                      | `Sign in with Authentik`                                                                                                                                                                                                 |
| `OIDC_AUTO_LAUNCH`                      | `true` to skip Earmark's sign-in page (`/sign-in?local` still shows it).                                                                                                                                                 |
| `OIDC_AUTO_REGISTER`                    | `true` to give anyone Authentik lets in an account; otherwise an admin adds them first.                                                                                                                                  |
| `OIDC_LINK_BY`                          | `email` (with the mapping above), `username`, or `none`.                                                                                                                                                                 |
| `OIDC_GROUPS_CLAIM`                     | `groups`                                                                                                                                                                                                                 |
| `OIDC_ADMIN_GROUP`                      | The Authentik group whose members are Earmark admins, such as `earmark-admins`.                                                                                                                                          |
| `ADMIN_USERNAME`, `ADMIN_PASSWORD_FILE` | Optional: a first admin with a password, made at the first start. Without them, a member of `OIDC_ADMIN_GROUP` who signs in first becomes the first admin, or the setup code in the log makes one.                       |

Every variable, with its default, is in [Configuration](../configuration/).

To let Authentik decide who may use Earmark at all, bind a policy or group to the application in Authentik. Earmark refuses anyone without an account unless `OIDC_AUTO_REGISTER=true`.

## 4. Compose, with Traefik

```yaml
services:
  earmark:
    image: ghcr.io/alexwine36/earmark:X.Y.Z # the release you run, as in compose.yaml
    restart: unless-stopped
    volumes:
      - ./data:/data
      - /srv/books:/media/books:ro
    environment:
      LIBRARY_DIRS: /media/books
      PUBLIC_URL: https://earmark.example.com
      TRUSTED_PROXIES: 172.20.0.0/16 # the traefik network's subnet
      ADMIN_USERNAME: admin
      ADMIN_PASSWORD_FILE: /run/secrets/earmark_admin_password
      OIDC_ISSUER: https://auth.example.com/application/o/earmark/
      OIDC_CLIENT_ID: earmark
      OIDC_CLIENT_SECRET_FILE: /run/secrets/earmark_oidc_client_secret
      OIDC_BUTTON_TEXT: Sign in with Authentik
      OIDC_GROUPS_CLAIM: groups
      OIDC_ADMIN_GROUP: earmark-admins
    secrets:
      - earmark_admin_password
      - earmark_oidc_client_secret
    labels:
      traefik.enable: "true"
      traefik.http.routers.earmark.rule: Host(`earmark.example.com`)
      traefik.http.routers.earmark.entrypoints: websecure
      traefik.http.routers.earmark.tls.certresolver: letsencrypt
      traefik.http.services.earmark.loadbalancer.server.port: "8080"
    networks:
      - traefik

secrets:
  earmark_admin_password:
    file: ./secrets/earmark_admin_password
  earmark_oidc_client_secret:
    file: ./secrets/earmark_oidc_client_secret

networks:
  traefik:
    external: true
```

Write each secret file with only the secret in it (a final newline is ignored), readable only by you: `chmod 600 secrets/*`. The entrypoint and certificate resolver names (`websecure`, `letsencrypt`) are whatever your Traefik uses.

Traefik adds `X-Forwarded-For` by default. `TRUSTED_PROXIES` must cover the address Earmark sees Traefik connect from: the `traefik` network's subnet, from `docker network inspect traefik`. The example publishes no port, so every request comes through Traefik.

If Authentik's certificate is from a private CA, mount the CA's certificate into the Earmark container and set `SSL_CERT_FILE` to it ([Sign-in](../sign-in/#a-sign-in-provider-oidc)).

## 5. Check it

1. `docker compose logs earmark` shows `OIDC: register the redirect URI https://earmark.example.com/api/auth/oidc/callback …`, and no warning that the provider can't be reached.
2. The sign-in page shows **Sign in with Authentik**. Sign in as a member of `earmark-admins`: you are an admin (Settings shows **Server**, with Users).
3. Settings › Server › Activity shows the sign-in with your own address, not Traefik's. If it shows Traefik's, `TRUSTED_PROXIES` doesn't cover it.
4. Sign out: you come back to Earmark's sign-in page, signed out of Authentik's session for Earmark too.

When a sign-in is refused, the page says why, and the server's log says more.
