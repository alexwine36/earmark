# Ideas (not part of the current plan)

Future directions worth keeping. **None of these are in scope for v1** or shape the current design, except where a line under "Cheap now" says so.

## Hosted version (monetization)

Instead of self-hosting, a user uploads their ebook and audiobook and our server processes them.

- **What it would change:** multiple users and accounts, uploads instead of a library mount, storage quotas, a billing provider, and processing paid for by us (cloud GPUs instead of the user's hardware).
- **Risks to work out first:** hosting copyrighted files that users upload (DMCA process, storage and retention policy), and model licenses. Some speech models are non-commercial only (Meta's MMS is CC-BY-NC, see research §2), so a paid service could only use permissively licensed ones.
- **Cheap now:** UI copy says "the server", not "your NAS" (see ux.md, Wording). Prefer Apache/MIT-licensed models in the engine crate. No accounts or multi-tenancy until this is real.

## Figures while listening

Narrators say "see figure 4.5", and listeners can't. Show the book's images at the right moment during playback.

Designed on 2026-12-11, for the player, full screen and the lock screen: see ux.md, "Design push decisions". It's still not scheduled.

1. **v1:** when the current audio position is in a block on a page that has an image, show the image in the player.
2. **v2:** smarter timing: show it when the narrator mentions it ("figure 4.5", "the map", "this photo") or when playback reaches the image's position, and keep it up for a sensible time.
3. **v3:** mobile Live Activities / lock-screen media artwork show the current figure. Tapping opens a full-screen, zoomable view. Platform limits to check: iOS Live Activities have tight size and update limits, and Android media notifications do it differently.

- **Cheap now:** the `text` crate should keep image (and figure/caption) elements as blocks with their position, instead of dropping non-text content. Then this feature is mostly UI work later. *Leonardo da Vinci* (one of our test books, 444 MB of images) is the natural test case.

## Listening without an audiobook (generated narration)

Many books have an ebook but no audiobook. Text-to-speech can fill the gap, and good voices may now cost nothing.

- **On the phone, free:** iOS (`AVSpeechSynthesizer`, including the Personal and Premium voices) and Android (`TextToSpeech`) speak text on-device. The block model already gives us the text in reading order, and sync is exact, because we generate the speech from each block and know where every block starts. No resolver needed.
- **On the server:** open models such as Kokoro (Apache-2.0) or Piper (MIT) could render a whole book to audio once, so it plays like a real audiobook on every device, offline included.
- **What it changes:** a book becomes listenable with only its ebook. The library would show these as "Listen (generated voice)", clearly different from a narrated audiobook, and a real audiobook replaces the generated one when it arrives.
- **Open questions:** voice quality against a human narrator for long listening; licences for commercial (hosted) use; whether to pre-render on the server or speak live on the device; and how it shares the player with real audio.
- **Cheap now:** keep the `Player` interface (screens) free of assumptions that audio comes from files with fixed durations, so a speech-synthesis player could implement it.

## Reading and sync detail

Designed in earlier ux.md drafts and left out of the A/C design push (2026-12-12). Not scheduled.

- **Font choice in Aa:** Literata, **Charter** (it ships on Apple platforms; bundle it elsewhere), **Atkinson Hyperlegible Next** for low vision, and the EPUB's own fonts as "Publisher".
- **"Spaced paragraphs"** in Aa: a gap between paragraphs instead of first-line indents.
- **Sync map detail:** a "you are here" marker on the book page's sync map, and a tooltip with a chapter's state when it's tapped.
- **Show sync detail:** colours every block's margin dot by state and shows its time and error bound when tapped, for debugging alignment on real books. Off by default, and not one of the app settings (ux.md, "Appearance settings").
