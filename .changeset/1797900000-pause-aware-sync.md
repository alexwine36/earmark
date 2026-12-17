---
earmark:
  type: fix
pipeline:
  type: fix
resolver:
  type: fix
cli:
  type: none
---

# The highlight now stays closer to the narrator between the points where processing matched the audio to the text. Times between two matched points now allow for the narrator's short pause before each paragraph and a longer one before each heading, instead of spreading the text evenly. On the sample books, nine in ten passages now land within 2.8 s instead of 3.8 s on one book and within 4.3 s instead of 5.2 s on another. Books processed before this update keep their current sync until they're processed again.
