---
earmark:
  type: fix
types:
  type: fix
pipeline:
  type: fix
resolver:
  type: fix
cli:
  type: fix
"@repo/screens":
  type: fix
---

# A footnote the narrator reads at its reference now has that time in the sync, so switching from reading to listening on a note starts where it's read. The synced share shown while processing now counts only the narrated text: front matter such as the title page and contents, and back matter such as notes and acknowledgements that aren't read, no longer lower it (Mythos went from 86% to 99%, Benjamin Franklin from 52% to 100%). Books already processed update when they're synced again. `earmark sync` prints the share too.
