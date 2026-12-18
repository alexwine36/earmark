---
earmark:
  type: fix
"@repo/screens":
  type: fix
web:
  type: fix
mobile:
  type: fix
---

# The book page, the reader and Settings › Server › Library now explain a failure to load the way the library does: in plain words ("Can't reach earmark.example.com", "You're signed out" or "The server ran into a problem"), with Try again and the error behind Details. They also try again on their own, so a link that opens a book while the server is briefly unreachable opens it once the server answers. In the iPhone app they also say to allow Local Network access.
