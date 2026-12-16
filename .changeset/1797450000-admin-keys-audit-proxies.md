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

# Admins manage users in Settings: add them (with or without a password), make them admins or readers, turn them off, set their passwords, unlink their sign-in provider and delete them; the last admin can't be demoted, turned off or deleted. Settings › Activity shows admins every sign-in (and why one failed), sign-out and admin action, with the client's address, kept 90 days. Every user makes API keys for scripts (`Authorization: Bearer ek_…`), shown once, with an optional expiry, and revokes them there; with a sign-in provider, each user connects it to their account from Settings. Behind a reverse proxy, set `TRUSTED_PROXIES` so the server sees the real client; sign-in failures and provider sign-ins are now limited per address too. docs/authentik.md sets Earmark up with Authentik and Traefik
