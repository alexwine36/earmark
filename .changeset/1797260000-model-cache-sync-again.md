---
earmark:
  type: fix
server:
  type: fix
web:
  type: fix
engine:
  type: fix
pipeline:
  type: fix
audio:
  type: fix
"@repo/screens":
  type: fix
---

# Models download into HF_HOME (the image also sets HOME=/data), so the server runs under any user. If the model cache isn't writable, the server warns at startup, naming the folder. A model that can't load stops the book once, as Needs attention with the reason, instead of retrying every chunk, and errors name the file or folder. The book page shows why processing stopped, with Sync again, which a Ready book where part of processing failed has too. Workers that start together wait for one model download instead of failing, and a passing network or share blip is tried again before a book stops
