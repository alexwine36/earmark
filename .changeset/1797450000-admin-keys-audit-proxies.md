---
earmark:
  type: feat
server:
  type: feat
web:
  type: feat
types:
  type: feat
"@repo/bindings":
  type: feat
"@repo/screens":
  type: feat
---

# Upgrading behind a reverse proxy? Set `TRUSTED_PROXIES` to the proxy's network subnet (e.g. Traefik's Docker network), or every client shares the proxy's address and its sign-in limits; the server logs a warning when it's missing. Admins manage users in Settings: add them (with or without a password), make them admins or readers, turn them off, set their passwords, unlink their sign-in provider and delete them; the last admin can't be demoted, turned off or deleted. Settings › Activity shows admins every sign-in (and why one failed), sign-out and admin action, with the client's address, kept 90 days. Every user makes API keys for scripts (`Authorization: Bearer ek_…`), shown once, with an optional expiry, and revokes them there; with a sign-in provider, each user connects it to their account from Settings. Sign-in failures and provider sign-ins are now limited per address. Resetting a password now also revokes that user's API keys. docs/authentik.md sets Earmark up with Authentik and Traefik
