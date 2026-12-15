---
earmark:
  type: breaking
server:
  type: breaking
web:
  type: breaking
types:
  type: breaking
"@repo/bindings":
  type: breaking
"@repo/screens":
  type: breaking
"@repo/ui":
  type: breaking
---

# Earmark has accounts and sign-in. The server now needs a first admin before it shows anything: after upgrading, set `ADMIN_USERNAME` and `ADMIN_PASSWORD_FILE` (or `ADMIN_PASSWORD`), or open `/setup` with the code from the server's log (README, "Signing in"). Every saved position becomes the first admin's. Each reader has their own positions and library progress, and their theme, tint, library size and reader settings follow them to any device. Rescanning, Sync again and the review actions are for admins. Settings shows who is signed in, with Sign out. `earmark-server reset-password <username> [--admin]` recovers an account while the server runs. `AUTH_DISABLED=true` turns sign-in off for a trusted network, with a warning in the log. `/api/health` names the library's folders only to a signed-in caller
