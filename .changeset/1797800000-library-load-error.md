---
earmark:
  type: fix
"@repo/screens":
  type: fix
web:
  type: fix
---

# When the library can't load, it now says why in plain words ("Can't reach earmark.example.com", "You're signed out" or "The server ran into a problem") and what to do, with a Try again button. The error itself is behind Details and wraps instead of running off the screen. It also tries again on its own: after a few seconds, then less often up to once a minute, and at once when the app comes back to the front or the network comes back. In the iPhone app, this covers a library that failed on the first launch after an install until the app was reopened. It also says to allow Local Network access for Earmark in the iPhone's Settings, which a server on the home network needs. The error there now also gives the network's own reason, such as "No route to host".
