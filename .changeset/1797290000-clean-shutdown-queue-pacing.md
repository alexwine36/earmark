---
earmark:
  type: fix
server:
  type: fix
pipeline:
  type: fix
resolver:
  type: fix
cli:
  type: fix
audio:
  type: fix
---

# The server stops within seconds on `docker stop` (SIGTERM) or Ctrl-C instead of being killed after the timeout: it takes no more work, closes the database, and the chunk it was running is redone at the next start without counting as a failed try. A second signal stops it at once. A book stops refining after three rounds in a row find nothing new (a round whose chunks all failed doesn't count), instead of sampling the same gap over and over; a worker with nothing to run starts the next queued book instead of waiting, and a book in progress finishes before a requeued one starts. The log says how long planning a book and loading its engine took
