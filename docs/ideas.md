# Ideas (not part of the current plan)

Future directions worth keeping. **None of these are in scope for v1** or shape the current design, except where a line under "Cheap now" says so.

## Hosted version (monetization)

Instead of self-hosting, a user uploads their ebook and audiobook and our server processes them.

- **What it would change:** multiple users and accounts, uploads instead of a library mount, storage quotas, a billing provider, and processing paid for by us (cloud GPUs instead of the user's hardware).
- **Risks to work out first:** hosting copyrighted files that users upload (DMCA process, storage and retention policy), and model licenses. Some speech models are non-commercial only (Meta's MMS is CC-BY-NC, see research §2), so a paid service could only use permissively licensed ones.
- **Cheap now:** UI copy says "the server", not "your NAS" (see ux.md, Wording). Prefer Apache/MIT-licensed models in the engine crate. No accounts or multi-tenancy until this is real.

## Figures while listening

Narrators say "see figure 4.5", and listeners can't. Show the book's images at the right moment during playback.

1. **v1:** when the current audio position is in a block on a page that has an image, show the image in the player.
2. **v2:** smarter timing: show it when the narrator mentions it ("figure 4.5", "the map", "this photo") or when playback reaches the image's position, and keep it up for a sensible time.
3. **v3:** mobile Live Activities / lock-screen media artwork show the current figure. Tapping opens a full-screen, zoomable view. Platform limits to check: iOS Live Activities have tight size and update limits, and Android media notifications do it differently.

- **Cheap now:** the `text` crate should keep image (and figure/caption) elements as blocks with their position, instead of dropping non-text content. Then this feature is mostly UI work later. *Leonardo da Vinci* (one of our test books, 444 MB of images) is the natural test case.
