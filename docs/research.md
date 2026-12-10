# Research

Answers to the three open questions from the idea note (Obsidian: `Brain/Inbox/Read-along app idea (Storyteller alternative)`), researched 2026-12-09.

## Summary

1. **Speech engine:** Candle has no AMD GPU support. Use whisper.cpp (`whisper-rs`, Vulkan on the 780M, CPU fallback). Per §2, though, Whisper becomes a fallback for spots the aligner isn't sure about, not the main pass.
2. **Alignment:** don't transcribe the whole book. Run one pass of a small CTC model, then anchors, then Viterbi alignment between anchors (Storyteller's current approach). That's probably 10–40 min for a 10 h book on CPU instead of about 3 h (unverified).
3. **Chaptarr:** it has a Readarr-style v1 API. Ebook and audiobook records share a `foreignBookId`, which gives pairing for free, plus webhooks for changes. Sync from Chaptarr and keep folder scanning as the fallback.

**Next step before any architecture work:** a benchmark spike on the NAS. Run whisper.cpp on CPU and on Vulkan, Parakeet, and one or two CTC models (via `ort`) over the same chapter, and measure speed and accuracy.

## 1. Speech recognition engine (Candle vs alternatives)

**Recommendation: whisper.cpp through `whisper-rs`, with a Vulkan build for the NAS and a CPU-only build as the fallback. Benchmark Parakeet (`parakeet-rs`) next to it before we commit.**

### Candle won't use the 780M

`candle-core` 0.11 has CPU (MKL/Accelerate), CUDA and Metal. It has no ROCm, Vulkan or wgpu backend, and there's no upstream work toward one ([features](https://docs.rs/crate/candle-core/latest/features)). On the NAS it would run on the CPU only. Its Whisper example also gives segment timestamps only, with no word timestamps, and I found no CPU speed numbers.

### whisper.cpp / whisper-rs

- **Backends:** CPU, Vulkan, HIP/ROCm, Metal, Core ML (encoder), CUDA. Quantized models (Q5/Q8). iOS and Android examples exist upstream ([README](https://github.com/ggml-org/whisper.cpp)).
- **AMD iGPU:** v1.8.3 (Jan 2026) added optimized Vulkan support for integrated GPUs. A secondhand report says the Radeon 680M runs 3–4x faster than the CPU ([Phoronix](https://phoronix.com/news/whisper-cpp-1.8.3-12x-perf)). On Strix Halo in Docker, base.en ran at 20x realtime on Vulkan and 25x on ROCm. Several ROCm versions hung ([benchmarks](https://whylucian.github.io/softab/docker/whisper-cpp/BENCHMARKS.html)).
- **Docker:** Vulkan needs only `/dev/dri` plus the host's `render` group ID. ROCm also needs `/dev/kfd` and, on gfx1103, `HSA_OVERRIDE_GFX_VERSION=11.0.0`. **Skip ROCm:** it's fragile and only about 20% faster than Vulkan.
- **CPU reference:** the small model on an 8-thread i7-12700K runs at about 6x realtime ([faster-whisper README](https://github.com/SYSTRAN/faster-whisper)). A 10-hour book would take about 1.7 hours on CPU before any GPU speedup.
- **`whisper-rs` 0.16:** has `vulkan`, `hipblas` and `metal` features, and exposes DTW token timestamps (experimental). ⚠️ **The GitHub repo is archived (Jul 2025) and development moved to Codeberg** (`codeberg.org/tazz4843/whisper-rs`). The maintainer doesn't test mobile builds.
- **Risk:** on another AMD APU, llama.cpp's Vulkan backend hit device-lost errors from GPU timeouts ([issue](https://github.com/ggml-org/llama.cpp/issues/23126)). This isn't confirmed on the 780M, but keep the CPU fallback automatic.

### Other options

- **Parakeet TDT v3 via `parakeet-rs`** (0.5.0, released Dec 2026): runs on ONNX Runtime or on Burn, and Burn has Vulkan, wgpu and Metal backends. It gives token and word timestamps. The model only handles about 4–5 minutes of audio per call, so the audio must be split into chunks (we chunk anyway). There are no published speed numbers, but Parakeet is generally much faster than Whisper. **Worth benchmarking.**
- **`transcribe-rs`** (pulled out of the Tauri app Handy): one API over Parakeet, Moonshine and SenseVoice (ONNX), and Whisper (whisper.cpp). It's a good fit if processing ever moves into the Tauri app.
- **ONNX Runtime (`ort`):** upstream dropped its ROCm provider, so on the 780M it's effectively CPU only, unless the WebGPU provider turns out to work.
- **faster-whisper (Python):** about 15x realtime on the same CPU with int8 and good word timestamps. It's the fastest CPU option, but it's Python, so it only makes sense as a separate service if nothing in Rust is fast enough.
- **sherpa-onnx:** strong on mobile and has forced alignment, but there's no maintained Rust crate, so it would need bindings to its C API.

### Not verified

- No published numbers for the 780M or the Ryzen 7 255. **The first engineering task is a benchmark on the NAS:** `whisper-bench` on CPU and on Vulkan, plus Parakeet on CPU.
- Whether `whisper-rs` builds for iOS and Android.


## 2. Aligning instead of transcribing

**Recommendation: one pass of a small CTC acoustic model over the whole book, find anchor matches with the text, then run exact (Viterbi) alignment only between anchors. Whisper only re-checks the spots where the result looks unreliable.** This is how Storyteller's current pipeline works, and it's much cheaper than transcribing everything.

### What Storyteller does now

Storyteller moved off Whisper. Its current aligner (`stalign --ctc`) works like this ([smoores.dev write-up](https://smoores.dev/post/automating_immersive_reading/), [docs](https://storyteller-platform.dev/libraries/align)):

1. A CTC model (Meta's MMS, the default) produces character probabilities every 20 ms. Greedy decoding turns those into rough text.
2. The book text is normalized: lowercase, no punctuation, numbers spelled out.
3. Matching 10-character runs become anchors, filtered with RANSAC, about one every 2,000 characters. The anchors also locate chapters.
4. Viterbi (exact) alignment runs only between anchors. Character times are rolled up to word and sentence times.

The older pipeline (whisper.cpp plus text matching) took "around 1–4 hours for most books". Known problems: the parallel "turbo" mode drifts and skips text at chunk boundaries, and greedy anchoring can break the whole alignment when the edition differs ([docs](https://storyteller-platform.dev/docs/managing/aligning), [issue #380](https://gitlab.com/storyteller-platform/storyteller/-/issues/380)).

### About sampling sparse windows

My earlier "transcribe short windows and fill the gaps" idea **only goes half way**. Sparse windows can find chapters and anchors cheaply, but sentence times between anchors would then be interpolated, and that drifts with the narrator's pace and pauses. Sentence-level accuracy needs one cheap acoustic pass over all the audio. The savings come from using a small CTC model for that pass instead of Whisper, not from skipping audio.

### Prior art

- **aeneas** (TTS + DTW): last released in 2017. Memory grows with length (about 16 GB for 10 hours) and it breaks when the text and audio differ.
- **WhisperX:** Whisper plus wav2vec2 alignment. Heavy, and words with unusual characters get no timing.
- **CTC aligners:** torchaudio's `forced_align` is deprecated. `ctc-forced-aligner` weights are CC-BY-NC.
- **A 2026 paper** uses Hirschberg's algorithm for linear-memory Viterbi: same output in 1/3 of torchaudio's CPU time, with memory falling from 140 GB to 5 MB for 3-hour inputs ([arXiv 2609.21145](https://arxiv.org/abs/2609.21145)). That's useful if we ever align long spans.
- **Rust:** `wav2vec2-rs` (ONNX, word times with confidence) and `asry`. Neither handles EPUBs, so the alignment glue is ours to write.

### Rough cost for a 10-hour book (mostly estimates, ⚠️ benchmark first)

| Approach | 10 h book |
|---|---|
| whisper.cpp on CPU (RTF ~0.3 on a Ryzen 6800H, [PR](https://github.com/ggml-org/whisper.cpp/pull/3492)) | ~3 h; ~1 h on the 780M via Vulkan (extrapolated) |
| Small CTC model (quartznet / wav2vec2-base) + Viterbi | stalign says ">10x faster" than MMS. Unverified estimate: **10–40 min** |
| omniASR-CTC-300M (Apache-2.0, multilingual) | 96x realtime on GPU. CPU speed unknown |

### EPUB 3 Media Overlays

- **Readers that play them:** Thorium, Readest (some open bugs), BookFusion, the Storyteller apps, and KOReader through a community plugin. **Apple Books plays them only in fixed-layout books.** No evidence for Kobo.
- **No sidecar:** the spec says SMIL "MUST be packaged with the EPUB", so a separate SMIL file isn't standard. The audio itself can be remote, though.
- **So:** store alignments in our own database (the library stays read-only). Generate the read-along EPUB (id spans plus SMIL) as a derived copy in app storage or on download. Our own reader uses the database directly.
- Word-level overlays make the SMIL very large and break some readers. Default to sentence level for export, and keep word level for our own reader.

### Proposed pipeline

1. ffmpeg → 16 kHz mono, chapters taken from the M4B. Optionally run voice activity detection (Silero) to find silences.
2. Extract EPUB text per spine item (EPUB 2 and 3, read-only), normalize it, and keep a map from the normalized text back to the original document positions.
3. Small CTC model over all the audio via `ort`, in 20–40 s chunks with overlap, stitched at silences.
4. Greedy decode, then anchors (n-grams + RANSAC), then the chapter map, missing and extra spans (narrator intro, credits), and reordered chapters.
5. Viterbi between anchors with a skip token. Character times → word and sentence times, plus a confidence score.
6. Re-check low-confidence spans, optionally with whisper.cpp on just those windows.
7. Save to the database. Export an EPUB 3 read-along on demand.

### Risks

- **Model licenses:** MMS and the `ctc-forced-aligner` weights are **CC-BY-NC** (non-commercial). omniASR is Apache-2.0. The licenses for quartznet and wav2vec2-base are from memory and need checking.
- **CPU speed** of CTC models on the Ryzen 7 255 is unmeasured.
- **Mismatched editions** (abridged audio, different edition) are where Storyteller still fails. Show these as clear, fixable errors in the UI.
- **GPU for CTC:** ONNX Runtime has no good AMD iGPU path (see §1). WebGPU might work but is unverified. Expect CPU.


## 5. Chaptarr API

Checked against the live instance on the NAS (Chaptarr `0.9.1000.0`, `develop` branch, Docker).

**Yes, there's a usable API, and it's the Readarr v1 API with additions.** Authentication is the `X-Api-Key` header. The OpenAPI spec is served at `/docs/v1/openapi.json`, but it returned 401 or empty with the key, so I mapped the API by calling endpoints directly.

### What we need, and where it lives

| Need | Endpoint | Notes |
|---|---|---|
| List the library | `GET /api/v1/book` | 289 records here. Every record has `mediaType`: `ebook` or `audiobook`. |
| Pair ebook ↔ audiobook | `foreignBookId` on each book | An ebook and its audiobook are **separate records with the same `foreignBookId`**, e.g. `hc:1100209` for both *Unruly* records. That gives us pairing for free. |
| File paths | `GET /api/v1/bookfile?bookId=N` | Returns `path`, `size`, `quality` (MP3/M4B/FLAC/EPUB…), `narrator` and a `matchProvenance` block. |
| Root folders | `GET /api/v1/rootfolder` | Two roots: `/data/media/books/ebooks` and `/data/media/books/audiobooks`. Each has a `folderType`. `placeEbooksWithAudiobooks` is an option. |
| Request a title | `GET /api/v1/book/lookup?term=…` then `POST /api/v1/book` (Readarr flow: add with `addOptions.searchForNewBook`) | Lookup results carry `mediaType`, so we add the ebook and the audiobook as two requests. I didn't test the POST, to avoid changing your library. |
| Download state | `/api/v1/queue`, `/api/v1/wanted/missing`, `/api/v1/history` | All return 200. |
| Push updates | Webhook notification, or SignalR at `/signalr/messages` | Webhook events include `onReleaseImport`, `onUpgrade`, `onBookFileDelete`, `onRename`, `onBookAdded` and `onBookDelete`. The SignalR negotiate call returns 200. |

### Gotchas

- **Paths are container paths** (`/data/media/books/...`). Our container should mount the media at the same path (read-only), or config needs a path-mapping setting like the *arr apps have.
- **Book IDs come from mixed providers.** In the library, `foreignBookId` comes from Goodreads (`gr:`, 171), Hardcover (`hc:`, 108) and Amazon (`az:`, 10). If an ebook and audiobook were matched from different providers, their IDs won't be equal. Fallback: `bookfile.matchProvenance.bookProviderIds` lists the IDs across providers (e.g. `["hc:1100209", "gr:164914762"]`), so pair on any overlap there. Only after that fall back to fuzzy title/author matching.
- **Duplicate records exist.** *Unruly* has two ebook records (ids 17 and 289) with the same edition. Pairing has to handle more than one candidate, e.g. prefer the one with files, then the newest.
- Only 6 of 289 records currently have files, so the "both formats present" case is rare today. Most of the library is wanted, not owned.
- `develop` branch, version 0.9: expect the API to change. Keep the Chaptarr client in one small module, with recorded responses as test fixtures.

### Recommendation

Sync from Chaptarr instead of scanning folders: pull all of `/book` and `/bookfile` on a schedule, plus a webhook to us on import, upgrade, delete and rename. Keep a plain folder scan as a fallback for anyone without Chaptarr. That answers the "directory scans" open question too.
