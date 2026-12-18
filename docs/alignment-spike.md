# Alignment spike: words and sentences inside the anchors (#62)

Earmark syncs by paragraph. This spike measures what timing every word and sentence would cost, how accurate it is, and what shipping it would take. It is a measurement, not a feature: nothing here runs in the server.

**Answer:** a CTC aligner (wav2vec2-base-960h over ONNX Runtime) places sentence starts to within 100 ms of where the narrator starts speaking 95% of the time, on every unabridged sample book. It costs about **265 CPU-seconds per audio hour** on one Apple M5 core: roughly 1.8 core-hours for a 24-hour book here, and an estimated 4–11 core-hours on a NAS-class CPU. That is about 2.4× less CPU than the whisper.cpp dense pass (#147) already spends on the same audio. whisper.cpp's own word timestamps, the no-new-dependency baseline, are 5–10× less accurate (p50 120–240 ms, p90 0.6–1.8 s). Recommendation: build it as an optional, lowest-priority pass after the dense pass, sentence-level first (see the end of this doc).

## Options

| Option | Model, license, size | Rust path, no Python | Notes |
|---|---|---|---|
| **wav2vec2-base-960h CTC** (what WhisperX and torchaudio use for English) | 95 M params, Apache-2.0. ONNX export `Xenova/wav2vec2-base-960h`: fp32 377 MB, int8 95 MB | `ort` (ONNX Runtime; prebuilt binaries, downloaded at build time) plus ~100 lines of CTC Viterbi | English only: 26 letters and `'`. Earmark's normalized text (lowercase, digits spelled out) maps onto it directly. **Tried.** |
| **MMS-300m forced aligner** (torchaudio `MMS_FA`, `ctc-forced-aligner`) | 300 M params, 1,130 languages, **CC-BY-NC-4.0**, 1.26 GB | Same as above, after an ONNX export | The non-commercial license doesn't fit an AGPL project that others run. About 3× the compute of base. Not tried. |
| **whisper.cpp token timestamps** | Whatever Whisper model the server already uses | Already linked (`whisper-rs`) | **Tried, as the baseline.** Its DTW timestamps (`dtw_token_timestamps`) abort the process: `median_filter` asserts when a segment has fewer tokens than the filter width (whisper-rs-sys 0.15). |
| **candle** (already a backend: `CandleWhisper`) | — | candle-transformers has no wav2vec2; it would need a port | More code than `ort` for the same model. Not tried. |

Storyteller's developer describes a CTC aligner too. The "24-hour book in about a minute" claim isn't reproduced here: on this Mac's CPU, the same 24 hours of audio take about 25 minutes of wall time on all 18 cores. A GPU, or a much smaller model, would be needed for a minute.

## The prototype

`earmark align` in `crates/cli`, behind the `align` cargo feature (off by default; it pulls in `ort` and `libc`):

```sh
cargo run --release -p cli --features align,whisper-cpp-metal -- align book.epub audio.m4b --verbose
```

It syncs the book as `earmark sync` does (whisper.cpp base.en, the default policy), then takes the 10-minute stretches `sync --dense` uses (at 1/6, 1/2 and 5/6 of the audio) plus the opening 10 minutes. Inside them it aligns each span between two consecutive anchors:

1. The text is the book's normalized text between the two anchors' offsets, so the EPUB text the map already ties to the span.
2. The audio is decoded from one anchor's time to the next. wav2vec2 runs over it in 16 s windows with 1 s of context on each side, giving log-probabilities per 20 ms frame. The context is in the cost below: the model sees 18 s of audio for every 16 s it keeps.
3. CTC forced alignment (Viterbi over letters and blanks, with `|` between words) gives each letter's frames. A word starts at its first letter's first frame. Its score is its letters' mean log-probability.
4. whisper.cpp transcribes the same audio in 28 s pieces with token timestamps, for the baseline.

It skips spans that hold a note read at its reference (their text isn't contiguous in the index), spans whose text is faster than 25 chars/s (the resolver's `skipped`, an abridgement).

## How accuracy is measured

There's no hand-labelled ground truth. Two references, both independent of the aligner:

- **Sentence start against voice onset (primary).** A narrator nearly always pauses between sentences. The reference is the onset of voice after a pause of 300 ms or more, from the audio's energy (`audio::voiced_frames`, 20 ms frames). The error is the distance from each sentence's start (a word whose source text follows `.`, `!` or `?`, or starts a block) to the nearest onset. Limits: the 20 ms frame and the energy threshold put a floor of about 20–40 ms on it. A sentence read straight on, with no pause, has no onset of its own, so it scores as an error however well it is placed: Mythos's fast dialogue is the case below. "Nearest" is lenient, but onsets are seconds apart, so a placement off by a word or more still shows.
- **Agreement with whisper.cpp's word times.** The two word lists are matched in order (longest common subsequence of equal words). This is a check on both, not ground truth for either.

## Results

Whisper base.en (Metal) for the sync and the baseline; aligner fp32, 16 s windows, all 18 cores of an Apple M5 Max. 17 spans and about 31 minutes of audio per book (fewer where noted).

**Sentence start to the nearest voice onset:**

| Book | Sentences | CTC p50 / p90 | CTC within 100 ms | whisper.cpp p50 / p90 (same sentences) | whisper.cpp within 100 ms |
|---|---|---|---|---|---|
| Unruly (11.7 h) | 288 | 20 / 80 ms | 95% | 140 / 640 ms | 43% |
| Franklin (24.7 h) | 176 | 20 / 80 ms | 94% | 120 / 1,110 ms | 43% |
| Mythos (15.4 h) | 235 | 40 / 1,300 ms | 66% | 240 / 1,760 ms | 30% |
| Leonardo (9.2 h, abridged), all | 215 | 40 / 1,280 ms | 68% | 140 / 760 ms | 39% |
| Leonardo, sentences the aligner is sure of (score ≥ −1) | 143 | 20 / 80 ms | 96% | — | — |

**Word starts, CTC against whisper.cpp:** 96–98% of CTC's words matched (77% on Leonardo). The difference has p50 140–200 ms and p90 420–770 ms (1,170 ms on Leonardo). Since CTC's sentence starts sit on the onsets, most of that spread is whisper.cpp's.

**Mythos's p90 is the reference's limit, not the aligner's.** All 35 sentences that miss an onset by over 400 ms are confident (scores near 0). They cluster in rapid dialogue the narrator runs together without pauses, and whisper.cpp, an independent model, places the same words within 0.5 s of CTC in 30 of the 35. Only one burst, three short sentences within a second, looks really compressed (whisper.cpp puts them 1–2 s later).

**Front matter.** The opening stretches do as well as the rest (p50 20–40 ms, p90 80–200 ms). Before the first anchor (0:18 to 2:15 into these books, where a publisher's blurb or title is read) nothing is aligned: there's no span. That part keeps the block-level map.

**Notes read at their reference.** Mythos had 2 spans like this, skipped. A real pass should align the text in narrated order (`pipeline::Narration`), which puts the note inside the span. The prototype doesn't, because `Narration` has no narrated → index mapping.

**Skips (abridged Leonardo).** 21 of the 51 spans run faster than speech and were skipped. In the 30 aligned spans, 28% of words score under −3: text the narrator skipped, which CTC must still fit somewhere and squeezes into a few frames. **The score finds them.** Sentences scored −1 or better land within 100 ms 96% of the time. Those scored under −3 do so 8% of the time (p50 820 ms). In the unabridged books 0.6–2.4% of words score under −3. So a real pass keeps a sentence when its words score well, and leaves the rest to the block map, which `skipped` already marks.

## Cost

Process CPU time, every thread (`getrusage`), so other work on the machine doesn't skew it. Wall-clock times varied 2.5× between runs here while other builds ran.

| Configuration (Unruly, ~16 min of audio) | CPU s per audio hour | Wall s per audio hour |
|---|---|---|
| CTC fp32, 1 thread | **265** | 266 |
| CTC fp32, 4 threads | 359 | 98 |
| CTC fp32, 18 threads (every book: 441–456) | 454 | 63 |
| CTC int8, 18 threads (same accuracy; under −3: 4.8% of words, not 2.4%) | 281 | 50 |
| CTC Viterbi (any) | ~1 | ~1 |
| whisper.cpp base.en words, CPU only, 4 threads | 1,081 | 86 |

- **One thread is the cheapest per audio hour.** More threads finish sooner but spend more CPU in total, which is the wrong trade for a background pass. Part of the multi-thread figure may be ONNX Runtime's threads spinning while they wait (on by default; `session.intra_op.allow_spinning = 0` turns it off), which `getrusage` counts as CPU. 265 CPU-s per audio hour is 13.6× realtime on one M5 performance core, so a 24-hour book takes ~1.8 core-hours.
- **On a NAS:** an Intel N100-class core is roughly 2–3× slower than an M5 core at this kind of work, and an older Celeron (J4125) roughly 5–6×. That makes a 24-hour book about **4–5 core-hours on an N100, up to ~11 on a J4125**, at fp32. int8 should cut that by about a third (measured on 18 threads only), at the same accuracy. These are estimates from per-core speed, not measurements.
- **Against the dense pass:** whisper.cpp base.en on CPU spends ~1,080 CPU-s per audio hour. Alignment adds roughly a quarter to a half of that pass's cost to a book.
- **Memory:** peak resident memory of the whole process, whisper.cpp base.en included, was 2.0–2.3 GB with 16 s windows. whisper.cpp alone peaks at 0.35 GB (a CPU-only `earmark sync`), so the aligner takes about 1.7 GB. That follows the window length (activations, not weights): 8 s windows ~1.6 GB total, 28 s ~3.3 GB, at the same CPU cost. Turning off ONNX Runtime's arena and memory pattern saved under 0.1 GB. int8 peaked at 1.9 GB.
- **Model download:** 377 MB fp32 or 95 MB int8, into the same Hugging Face cache as Whisper.

## Recommendation

1. **Build sentence-level sync with the CTC aligner, as an optional pass.** It is far more accurate than whisper.cpp's word times, it's cheaper than the dense pass, and it can tell where it's wrong. whisper.cpp's token timestamps aren't good enough even for sentences (p90 0.6–1.8 s), and its DTW crashes.
2. **Sentences, not words, in the player first.** Word starts are just as available, but word highlighting is a bigger UI and storage change, and English-only either way.
3. **Use int8 and short windows** on the server: a third less CPU for the same accuracy. Check the int8 single-thread cost before settling it. **Memory:** on top of whisper.cpp, the aligner needs about 1.7 GB with 16 s windows and about 1.25 GB with 8 s windows (fp32; int8 a little less). That fits next to whisper.cpp in a container limited to 8 GB, but only one aligner should run at a time: one per worker would multiply it.
4. **English only** until there's a permissively licensed multilingual CTC model. MMS's is non-commercial. Books in other languages keep paragraph sync.

## What a real implementation would take

- **A pass in #147's queue.** An `align` pass per ready book, priority 3 (after the dense pass, the same quiet-machine rule as `DENSE_MAX_LOAD`), with one job per anchor span, so it can stop and resume like dense chunks. It needs the latest map's anchors, not the dense pass: it runs on any span under ~10 minutes, and denser anchors only shorten the spans. A setting to turn it on, like `DENSE_PASS`, since it costs hours of CPU per book. A new `ALIGN_VERSION` next to the other sync versions.
- **Engine.** `ort` as an optional dependency of a new crate (`crates/align`, holding the window loop and Viterbi from `crates/cli/src/align.rs`), behind a cargo feature the Docker image enables. ONNX Runtime's prebuilt Linux binaries are glibc x64/arm64, which suits the Debian image. The model downloads on first use, like Whisper's.
- **Text in narrated order.** Align the narrated text between anchors, so a note read at its reference is inside the span. That needs `Narration` to map narrated offsets back to the index.
- **Trust.** Keep a sentence when its words' mean score is above about −1 to −3 (to tune). Leave out spans the resolver marks `skipped`, and everything before the first anchor or after the last.
- **Storage.** Per sentence: the block, the char offset in the block's normalized text, and the start time, about 12 bytes. A 24-hour book has ~15,000 sentences, ~200 KB (about 1.2 MB for ~150,000 words). Store it in its own column or table next to the map, keyed by the map it was built from, and send it from its own endpoint with an ETag, so the map stays small.
- **Better block times for free.** An aligned span gives the exact start of every block in it. The map's anchored and guessed block times could come from the alignment where it's trusted, which would also fix the 1–3 s paragraph drift `docs/design.md` measures between anchors.
- **Player.** Map each sentence's normalized offset to its display text through `Block::norm_map`, and send display ranges or offsets the reader can highlight (the CSS Custom Highlight API, no DOM changes). Find the current sentence by binary search over the times, as `screens/sync.ts` does for blocks. Fall back to the block highlight where a block has no trusted sentences. Tapping a sentence could start playback there, more precisely than "Play from here" does today.
