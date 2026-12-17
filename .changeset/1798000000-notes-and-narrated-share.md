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

# A footnote the narrator reads at its reference now has that time in the sync, so opening a note in the reader or player lands where it's read instead of having no time. The synced share shown while processing now counts only the narrated text: front matter such as the title page and contents, and back matter such as acknowledgements, no longer lower it. A book whose narration is fully synced now says so (Mythos went from 86% to 99%). Books already processed update when they're synced again. `earmark sync` prints the share too.
