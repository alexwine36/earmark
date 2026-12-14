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
---

# The server stops within seconds on `docker stop` (SIGTERM) or Ctrl-C instead of being killed after the timeout: it takes no more work, closes the database, and the chunk it was running is redone at the next start without counting as a failed try. A book stops refining once a round finds nothing new, instead of sampling the same gap over and over, and a worker with nothing to run starts the next queued book instead of waiting
