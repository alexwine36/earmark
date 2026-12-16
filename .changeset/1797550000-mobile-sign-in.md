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

# Mobile sign-in: the app signs in through the browser, which first asks whether to sign in the app on the device it names, then takes your password or the sign-in provider, and gets its own access and refresh tokens. The browser itself stays signed out. Settings › Account lists the devices the app is signed in on, with when and where from each last signed in or refreshed, and Revoke signs one out at once. An admin can sign out all of a user's devices from Users. The allowed app addresses and the token lifetimes are set with `MOBILE_REDIRECT_URIS`, `MOBILE_ACCESS_MINUTES` and `MOBILE_REFRESH_DAYS`.
