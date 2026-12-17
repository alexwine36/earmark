---
earmark:
  type: fix
resolver:
  type: fix
types:
  type: feat
"@repo/bindings":
  type: feat
"@repo/screens":
  type: fix
server:
  type: none
---

# Listening to an abridged audiobook paired with the full ebook no longer shows text the narrator isn't reading. Where the text between two matches runs faster than anyone reads aloud, processing samples there until it finds where the narrator picks up again, and the paragraphs it still can't place exactly are marked as skipped: the player shows such a paragraph without marking a sentence as the one being read. Re-sync an abridged book to get the closer map.
