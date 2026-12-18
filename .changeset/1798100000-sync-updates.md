---
earmark:
  type: feat
server:
  type: feat
pipeline:
  type: feat
---

# Books already synced now come up to date on their own after an upgrade that changes how the sync is built, with no need to press Sync again on each one. Doing the least work that covers the change, the server rebuilds each book's sync from the transcripts it already stored, which takes seconds and doesn't transcribe the audio again; it transcribes again only when the upgrade changes what is heard. Updates run one book at a time, after any new books, and each book stays ready with its current sync until the update is done. After this upgrade, every book synced before it gets this year's footnote and pause improvements.
