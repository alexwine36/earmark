# Design

A self-hosted app that keeps an ebook and its audiobook in sync: switch between reading and listening and land in the same place. Background and sources are in [research.md](research.md).

## Goals for v1

- **Sync at the block level.** Given an audio position, find the block in the book, and the reverse. A block is about a paragraph. Highlighting each sentence as it's read is **not** in v1, but nothing in the design blocks it.
- **The media library is read-only.** Converted books, transcripts, indexes and generated read-along EPUBs live in the app's own storage.
- **Runs on your own hardware.** CPU first, a GPU when one is available. Cloud APIs are a later addition.
- **Config first.** Most settings come from Docker Compose environment variables and a config file. A CLI can do anything the UI can.
- **Errors are visible.** Failures show in the UI and CLI, not only in container logs.
- **Low resource use.** Processing has CPU and RAM caps so it doesn't starve Jellyfin and the rest.

## How a book gets synced

```
audio files ──► audio ──► chunks ──► engine ──► transcripts ─┐
                (timeline, voiced chunks)    (speech to text) │
                                                             ▼
EPUB ──► text ──► blocks ──► index ◄──── search ──── resolver ──► block ↔ time map
         (EPUB 2/3, normalize)  (fuzzy)                 │
                                                          └──► "sample more here" ──► audio
```

1. **Timeline.** One or more audio files (M4B, MP3, FLAC, or a book split across files) become one continuous timeline. Every chunk has a global time and maps back to a file and an offset.
2. **Pick chunks.** Find voiced regions and pick short chunks of a sentence or two, spread across the book. Don't transcribe everything.
3. **Transcribe the chunks** with whichever engine is configured, in batches.
4. **Search.** Each transcript is a fuzzy query against the book's text index, and returns candidate blocks with scores.
5. **Resolve.** Audio and text move forward together, so drop candidates that break that order (outliers), keep the rest as anchors, and fill the gaps between anchors by time. Each block ends up **anchored**, **guessed** or **unresolved**.
6. **Refine.** Where blocks are still unresolved, or matches disagree, the resolver asks for more chunks in that time range. Repeat until every block is resolved or the budget runs out.

Sampling first, then refining, keeps the cost low. The error of a guessed block is bounded by the distance between the anchors around it, and more samples shrink it. Sentence-level sync later means processing a range densely, using the same crates.

## Crates

All crates live in `crates/` in one Cargo workspace.

### `audio`
- `Timeline`: ordered files, their durations, chapter markers (from M4B or ID3 metadata), and global↔file time mapping.
- Decodes to 16 kHz mono `f32` (ffmpeg, or `symphonia` if it covers our formats).
- Finds voiced regions (an energy threshold first, Silero later if needed) and picks chunks.
- Picks chunks two ways: spread evenly across the book (first pass), or within a requested time range (refinement).

### `engine`
- One trait. The output is just text with timestamps, so any speech-to-text model fits:
  ```rust
  pub trait Engine {
      fn name(&self) -> &str;
      fn transcribe(&mut self, audio: &[f32]) -> Result<Vec<Segment>>; // 16 kHz mono
  }
  pub struct Segment { pub start_ms: u32, pub end_ms: u32, pub text: String, pub confidence: Option<f32> }
  ```
- Each backend is a cargo feature, so a build includes only what it needs:

  | Feature | Runtime | Where it fits |
  |---|---|---|
  | `candle-whisper` | Candle (pure Rust): CPU, Metal, CUDA | Mac, iOS/Android (no C++ build), anywhere |
  | `whisper-cpp` | `whisper-rs`: CPU, Vulkan, Metal | the NAS's 780M via Vulkan |
  | `ort-ctc` (later) | ONNX Runtime | small fast models if Whisper is too slow |
  | `parakeet` (later) | `parakeet-rs` | likely the fastest on CPU, to benchmark |

- Which engine and model to use come from config. A small `bench` binary runs every compiled-in engine over the same chunks and reports speed and match rate. **Comparing engines is a command, not a refactor.**

### `text`
- Reads EPUB 2 and EPUB 3 straight from the original file, with no rewrite. Later formats (AZW3, MOBI) would go through a conversion step that writes to app storage.
- Splits each spine item into **blocks**, roughly one block-level HTML element (a paragraph or heading). Each block has a stable id: spine index, element path and character range. That id doesn't change with zoom, font or page layout. Pages are a rendering concern only: a page shows some blocks.
- Normalizes text for matching (lowercase, no punctuation, numbers spelled out) and keeps a map back to the original.

### `index`
- A fuzzy index over the normalized book text (character n-grams, e.g. trigrams), returning `(block_id, offset, score)`.
- Stored on disk per book, so it's built once.
- Kept as its own crate so the same code can run on the server and in the mobile app.

### `resolver`
- Takes transcripts with their times and index hits, and produces the block↔time map along with the state of each block.
- Rejects hits that break the order of the book (longest increasing run, or RANSAC if needed), fills gaps by time, and gives each block a confidence.
- Decides which time range needs more chunks next. That's the work queue's input.
- Lookups in both directions: `time → block` (listening, then switching to reading) and `block → time` (reading, then switching to listening).

## Jobs and workers

- Work is a queue of **chunk jobs**. Each job is self-contained: book id, time range, engine config and audio location, and doesn't assume the server.
- Workers **lease** jobs, run them and post results. The server's own worker pool is just one worker.
- **Mobile processing later:** the Tauri app runs the same `engine` crate. When the server is busy and the phone is idle and charging, the phone leases jobs. It often already has the audio offline, so it only uploads small transcript results. The protocol needs no changes; only a new kind of worker joins.
- A cap on concurrent jobs and threads keeps the NAS responsive.

## Library sync

- **Chaptarr is the main source** (Readarr v1 API, research §5). Pull `/book` and `/bookfile` on a schedule, and receive webhooks on import, upgrade, delete and rename.
- **Pairing:** match on equal `foreignBookId`, then on any overlap in `matchProvenance.bookProviderIds`, then on fuzzy title and author. Duplicate records: prefer the one with files, then the newest.
- Path mapping config for Chaptarr's container paths. The media is mounted read-only.
- **Fallback:** a folder scan for setups without Chaptarr.
- Requesting a title from the app: Chaptarr lookup, then add, done twice (once as ebook, once as audiobook).

## Apps and packages

```
apps/
  server/      Rust: HTTP API + job queue + workers, also serves the web build
  web/         TanStack Start (SPA mode, so it can share screens with Tauri)
  mobile/      Tauri 2 (iOS/Android), local SQLite, offline reading and listening
  storybook/   Storybook for ui + screens: components, pages, interactions
packages/
  ui/          shadcn/ui + Tailwind CSS v4, shared components
  screens/     shared screens, built on a data-client interface
  bindings/    TS types generated from Rust (specta), with a drift check
crates/
  audio, engine, text, index, resolver, cli
```

- **One data interface for both apps.** `screens` call a typed client. On web it's HTTP to the server. On mobile it's Tauri commands backed by local SQLite. The Rust types live once in a shared crate, and `specta` (with `tauri-specta` for commands) generates the TS types and command bindings. A CI script fails if the generated bindings drift from the Rust types, as in skein.
- **Storybook from day one.** It's cheap to add while `ui` is empty and hard to retrofit. Stories cover components, then pages, with interaction tests. It runs Tailwind v4 through the shared config.
- **Deploy:** one Docker image (server + web build), with an optional Vulkan variant that has Mesa RADV and `/dev/dri` passthrough.

## Quality gates

A change is done only when all of these pass:

- `cargo test`, `cargo clippy -D warnings`, `cargo fmt --check`
- `bun test`, `tsc` typecheck, `biome check`
- `fallow` for dead and duplicated TS code. It doesn't cover Rust, so clippy and review cover that side.
- Review with `/ponytail` and `/simplify` before merging
- Unit and integration tests. End-to-end tests only once they're worth the cost.

lefthook runs the fast checks before each commit, as in skein.

## Open questions

- **Engine defaults per platform:** decided by the `bench` binary on the NAS (whisper.cpp with Vulkan vs Candle on CPU vs Parakeet).
- **Chunk length and density:** how many seconds per chunk, and how many chunks per minute, give reliable anchors? Measure this with `bench` on real books.
- **Mismatched editions** (abridged audio, different edition): detect them as a low anchor rate and show the problem in the UI.
- **Reader:** build our own over the block model, or wrap an engine (foliate-js, Readium)? The block ids have to map onto whatever renders.
- **Export:** generate EPUB 3 Media Overlays (SMIL) at block level for Thorium, Readest and other readers. Apple Books only plays them in fixed-layout books.

## Spike results (2026-12-09)

Measured on an M5 Max with Metal, 10 s chunks, one chunk every 120 s plus refinement. Full numbers are in the spike commit message and report.

- **Sparse sampling works.** About 9% of the audio transcribed. *Unruly* (11.7 h, one MP3): 20/20 held-out checks within ±1 block. *Leonardo da Vinci* (9.2 h, 36 MP3s): 17/20 (85–90%).
- **Speed:** whisper.cpp ran at 0.005–0.008× realtime with tiny/base, about 3× faster than Candle (0.015–0.027×). Both transcribed accurately. **Decoding with ffmpeg took more time than transcription** on the single large MP3.
- **Leonardo's misses come from gap filling, not speech recognition.** The same spots miss with tiny and large-v3-turbo models. Next step: allow extra time at headings and paragraph breaks when filling gaps, or sample more densely there.
- **Front and back matter** (title pages, notes, index) are the large "unresolved" counts: 0 unresolved blocks between the first and last anchor. Pin front matter to t=0 and mark back matter "not narrated".

### Deferred to the server step

- Move the per-chunk job (decode, transcribe, normalize, search) and the sampling policy (first-pass spacing, refinement midpoints, budget) out of `cli` into the library crates, so server and mobile workers share them.
- `index` should own query normalization (build from the book, normalize inside `search`), so a caller can't forget it and get silently low scores.
- Define the block-map output as a serializable type next to `Resolution`, not ad-hoc JSON in the CLI.
- Run decoding and transcription at the same time (decode workers feed a channel), and probe file durations in parallel.
- Replace the per-chunk ffmpeg process (decoding cost above).
- Docker/NAS builds must set `GGML_NATIVE=ON`. The repo's `.cargo/config.toml` turns it off for the M5 Mac.
- Pass the book's language to the engines instead of forcing English.
- `LibraryStatus` (crates/types) covers what sync knows today (wanted / ebook missing / audiobook missing / imported). Add the processing states (ready, readable with a percentage, needs attention) with the job queue, and requested/downloading from Chaptarr's queue.
- Fetch `/bookfile` concurrently (or in one request, if Chaptarr accepts several `bookId`s like Readarr) once many books have files. It's one request per book today.

- Give books a stable internal id, matched on any known Chaptarr id. Today a book's id is its ebook's (or audiobook's) `foreignBookId`, so it changes when a second format with a different provider id arrives, and the book is deleted and re-added. Fix before anything is stored per book (positions, processing results).
- The Chaptarr webhook has no authentication. Add a shared secret before exposing the server beyond the LAN.

### Deferred to the next UI work

- Put ux.md's UI type scale (12/13/15/17/20/24/30 px) and the pill shadow into the `@theme` tokens, and replace one-off sizes like `text-[13px]` in components. This changes rendered sizes slightly (14→13, 16→15 px).
- Move `BookRow` and a `StatusLine` into `ui` once a second screen needs them (ux.md's component list).

## Build order

1. **Feasibility spike (crates only):** `audio` + `engine` (both Whisper backends) + `text` + `index` + `resolver` + `cli`/`bench`. Run on one real book. Success = blocks resolve correctly at a reasonable speed on the NAS.
2. **Monorepo shell:** Turborepo + Bun, `ui` (shadcn + Tailwind v4), Storybook, `bindings`, quality gates and lefthook.
3. **Server:** library sync with Chaptarr, job queue, API.
4. **Web reader and listener** on shared screens.
5. **Mobile:** offline use, then mobile workers.
