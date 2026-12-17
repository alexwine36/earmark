# Design

Earmark is a self-hosted app that keeps an ebook and its audiobook in sync: switch between reading and listening and land in the same place. Background and sources are in [research.md](research.md).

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
6. **Refine.** Where blocks are still unresolved, or matches disagree, the resolver asks for more chunks in that time range. Repeat until every block is resolved, three rounds in a row find no new anchor, or the budget runs out.

Sampling first, then refining, keeps the cost low. The error of a guessed block is bounded by the distance between the anchors around it, and more samples shrink it. Sentence-level sync later means processing a range densely, using the same crates.

### Measured accuracy (2026-12-17, whisper.cpp base.en)

`earmark sync --dense` transcribes three continuous 10-minute stretches in full, at 1/6, 1/2 and 5/6 of the audio, and the opening 10 minutes, reported on their own. It compares when each Whisper segment starts with the map's time for its text: the map's time minus the heard time, so negative means the highlight runs ahead. Default sampling (10 s chunks every 2 min, plus refinement); before → after allowing for pauses between anchors:

| Book | Segments placed | p50 | p90 | Max | Signed mean | p50 / p90, 0–30 s from an anchor | p50 / p90, 30–60 s | Opening p50 / p90 |
|---|---|---|---|---|---|---|---|---|
| Mythos (15.4 h) | 276/330 | 1.5 → 1.2 s | 5.1 → 4.3 s | 29.1 → 29.1 s | −0.6 s | 1.0 / 4.0 s | 1.6 / 5.4 s | 3.7 / 19.2 s |
| Franklin (24.7 h) | 265/303 | 1.3 → 1.2 s | 3.5 → 2.6 s | 8.1 → 6.9 s | −0.2 s | 0.8 / 2.6 s | 1.5 / 2.7 s | 1.4 / 291 s |
| Unruly (11.7 h) | 362/398 | 0.8 → 0.8 s | 2.5 → 2.4 s | 8.6 → 8.4 s | −0.2 s | 0.7 / 1.9 s | 0.9 / 3.3 s | 0.6 / 2.2 s |
| Leonardo (9.2 h, 36 MP3s) | 308/360 | 2.9 → 3.0 s | 14.7 → 13.1 s | 33.0 → 26.5 s | +0.6 s | 2.1 / 8.4 s | 10.4 / 19.7 s | 1.2 / 4.1 s |

There is no overall bias. The error grows with the distance from the nearest anchor, which is never more than about 60 s at this spacing. Some segments can't be placed, and the check skips them: those under 60 chars even with the text after them, and those whose text appears almost as well somewhere else in the book (such as a figure caption printed twice). The opening's max, and Franklin's opening p90, mean little: a publisher's blurb read before chapter 1 is found in similar text far into the book.

Between two anchors, the resolver allows for the narrator's pause before each block: 250 ms before a paragraph and 4 s before a heading, at most half the time between the anchors. The values come from replaying the interpolation over the dense check's segments and picking the best: they are about the same for every sample book. A pause where one audio file ends and the next begins didn't help (Leonardo's best value was 0), nor did one anchor per Whisper segment instead of one per chunk: the extra anchors sit within the same 10 s chunks, so the distance between anchors stays the same.

What remains:
- **Leonardo** is an abridged reading: inside a paragraph the narrator skips hundreds of chars at a time, so the map runs up to 26 s early or late between anchors. The resolver marks stretches that run faster than speech as `skipped`; skips shorter than that only more anchors would place.
- **Mythos's opening** drifts where the narrator reads footnotes aloud at their reference.

## Crates

All crates live in `crates/` in one Cargo workspace.

### `audio`
- `Timeline`: ordered files, their durations, chapter markers (from M4B or ID3 metadata), and global↔file time mapping.
- Decodes to 16 kHz mono `f32` (ffmpeg, or `symphonia` if it covers our formats).
- Finds voiced regions (an energy threshold first, Silero later if needed) and picks a chunk near a requested time, with its edges at pauses.

### `engine`
- One trait. The output is just text with timestamps, so any speech-to-text model fits:
  ```rust
  pub trait Engine {
      fn name(&self) -> &str;
      fn transcribe(&mut self, audio: &[f32]) -> Result<Vec<Segment>>; // 16 kHz mono
  }
  pub struct Segment { pub start_ms: u32, pub end_ms: u32, pub text: String, pub confidence: Option<f32> }
  ```
- `load` takes the book's language (EPUB `dc:language`, else English); English-only models ignore it. The crate depends on nothing else in the workspace.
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
- Normalizes text for matching (lowercase, no accents, no punctuation, numbers spelled out) and keeps a map back to the original.
  Dropping accents also folds letters some languages count as their own (が → か, й → и): a search for either finds both, and alignment matches them as one. That's the trade for a reader typing without accents. Letters without marks, like a Korean syllable, stay whole.
- Reads the book's language from `dc:language`.

### `index`
- A fuzzy index over the normalized book text (character n-grams, e.g. trigrams), returning `(block_id, offset, score)`.
- Built from the book (`Index::from_book`); `search` takes raw transcript text and normalizes it itself.
- Built in memory when needed (about 15 ms for a long book: 1.6 M chars, measured 2026-12); workers keep the last book's index. Store it on disk per book if that cost starts to show.
- The reader's search (`GET /api/books/{id}/search?q=`) doesn't start here: typed words want every exact match in reading order, and a plain scan of the normalized blocks takes about 1 ms on that book. Only when nothing matches exactly (a typo) does it ask the index, keeping hits with at least half the query's trigrams, best first. Up to 100 hits.
- Kept as its own crate so the same code can run on the server and in the mobile app.

### `resolver`
- Takes transcripts with their times and index hits, and produces the block↔time map along with the state of each block.
- Rejects hits that break the order of the book (longest increasing run, or RANSAC if needed), fills gaps by time, and gives each block a confidence.
- Decides which time range needs more chunks next. That's the work queue's input.
- `Policy` is the sampling policy: first-pass spacing (120 s), refinement at the midpoints of the stretches the resolver distrusts (at most 32 a round), and a budget per book (1,000 chunks).
- Builds the `BlockMap` (defined in `types`, so the TS apps get it too): each block's id, state and start time, plus the anchors. A guessed block also carries its bound: `earlyMs`, the time of the trusted anchor before it, and `between`, the anchored blocks around it. `skipped` marks a guessed block whose anchors are further apart in the text than speech covers in the time between (an abridged reading): where in it the narrator is isn't known, so the player marks no sentence as the one read. The resolver samples such stretches further, down to the 30 s floor. The clients keep only UX policy (the lead-in, how early a guess may start, what to wash).

### `library`
- Which files are which book, and the pairing of ebooks with audiobooks: pure functions over the files the server finds and the metadata it reads (see "Library scan"), with table-driven tests over the cases below.

### `pipeline`
- What the server's worker and the CLI share, on top of the crates above: `ChunkJob` (a book's `BookSpec`, the per-book part with engine, model, language, EPUB and audio files with durations, plus a time and length), `run_chunk` (decode, transcribe, search), `probe_audio` (files in play order with durations), `content_blocks` (a parsed book as the reader's `ContentBlock`s), `Runner` (keeps the engine and the last book read), and `round` (resolve what's been sampled, build the map, and say what's next: more chunks, ready, or no match).
- Lookups in both directions: `time → block` (listening, then switching to reading) and `block → time` (reading, then switching to listening).

## Jobs and workers

- Work is a queue of **chunk jobs**. Each job is self-contained: book id, time range, engine config and audio location, and doesn't assume the server.
- Workers **lease** jobs, run them and post results. The server's own worker pool is just one worker.
- **Mobile processing later:** the Tauri app runs the same `engine` crate. When the server is busy and the phone is idle and charging, the phone leases jobs. It often already has the audio offline, so it only uploads small transcript results. The protocol needs no changes; only a new kind of worker joins.
- A cap on concurrent jobs and threads keeps the NAS responsive.

How the server does it today (all in SQLite, `apps/server`):

- **Books have stable integer ids.** A scanned book keeps the id of any stored book sharing one of its files' paths (unused duplicate copies included), so a book that gains its second format keeps its id, block map and jobs. When a pairing is split, the ebook keeps the id; when two books merge into one, it keeps the lower id and the newer of their positions.
- **Book states:** not processing (a format is missing, or the book awaits review) → queued → processing → ready, or failed (shown as "needs attention" with the error). A book with both files is queued when it first has both, when a file's path or size changes, or on `POST /api/books/:id/process`. Any of these starts over: jobs and map are dropped. On `POST /api/books/:id/process` (the files are the same) a ready book's map, sync %, audio chapters and positions' places are kept and served until the new run is ready, and kept if it fails. A book that comes to need review keeps its processing and results; only a change of the files it uses starts it over.
- **Two kinds of leased work**, both with a 10-minute lease, so abandoned work is retried: book work (plan the first pass: probe the audio in parallel, read the EPUB's language, store the `BookSpec` on the book and queue the chunks; or resolve a finished round) and chunk jobs (a row with the time and length; leasing joins in the book's spec to hand out a self-contained `ChunkJob`). A chunk job is tried 3 times, then failed; its error shows on the book, and the round goes on without it. All leases are released when the server starts, since today one process owns them all. On SIGTERM or SIGINT (`docker stop`), workers take no more work, HTTP drains for up to 3 s, a job whose lease is still live is queued again without using an attempt (a crash's or an expired lease's still counts one), the database closes, and the server `_exit`s, skipping C++ static destructors (ggml's Metal device aborts in its own while an engine is loaded). A second signal stops it at once. ffmpeg and ffprobe run in their own process group, so a terminal's Ctrl-C doesn't kill them into a failed chunk.
- **A round ends** when the book has no queued or leased jobs. A worker then resolves everything sampled so far, stores the map (so it fills in while refining), and queues the chunks the policy asks for. When it asks for none, or three rounds in a row found no new anchor (a round whose chunks all failed doesn't count; the count is `books.stalled`), the book is ready, or failed if nothing matched. One fruitless round isn't enough: a round samples one midpoint per distrusted stretch, and on a hard book a whole round can miss where bisecting further hits narration.
- **The worker** is `WORKERS` threads (default 1), each with its own engine (`ENGINE`, `MODEL`; loaded once) and its last book cached. Jobs are leased book by book, so one book finishes, refinement included, before the next starts. A queued book is planned only when no job can run: a free worker starts the next book at once, and a large first import starts transcribing before every book is planned.
- **API:** `GET /api/books/:id` (status, sync %, job counts, round, error, each audio file's duration), `GET /api/books/:id/map` (the latest `BlockMap`), `POST /api/books/:id/process`, and the review endpoints and `POST /api/library/scan` (see "Library scan"). For the reader: `GET /api/books/:id/content` (the blocks in reading order, each a paragraph, heading or image; parsed once and cached, only the last book opened), `GET /api/books/:id/assets/{href}` (only hrefs of the book's image blocks, read from the EPUB; cached a day), `GET /api/books/:id/audio/{n}` (the book's own audio files by index, with range requests; M4B and M4A are served as `audio/mp4`), and `GET`/`PUT /api/books/:id/position`. Content and map send ETags and answer `If-None-Match` with 304.
- **Content and map come from one EPUB:** once a book is planned, content is read from the spec's EPUB, the one processing read, so map ids are content ids. Before that there's no map, and content comes from the book's EPUB file. If they ever differ (the EPUB changed on disk since processing), `/map` returns `null` rather than a map that doesn't fit.
- **Audio durations** are probed (ffprobe) on the first detail request and stored with the book, so a queued book can be listened to before processing plans it. Planning stores them too; reprocessing clears them. `GET /api/health` reports the last library scan (`Health`), so an empty library can say why.
- **Positions:** one per book (one user, decision 4): block id, audio ms, mode and the client's `updatedAt`. An older position never replaces a newer one. Rescans and reprocessing leave them alone; they go only with the book (so a book whose files move to new paths loses its position). `LibraryBook.progress` is the position's ms over the stored audio's total, computed in Rust.
- **Schema versions:** `PRAGMA user_version`, migrated step by step in one transaction (`MIGRATIONS` in `db.rs`, append only). v2 is the frozen base; anything older held only derived data and is recreated at v2 first. A database newer than the build is refused. v3 adds positions; v4 the stored audio durations; v5 reprocesses maps without guessed bounds; v6 moves from Chaptarr to the folder scan: book keys become file paths (so books whose files stayed put keep their ids, maps and positions), and it adds `books.matched` and the `decisions` table. v7 adds the cover columns (`cover_sig`, `tint`); v8 `positions.text_pct`; v9 `positions.place` and `books.audio_chapters`; v10 `books.author_sort` and `book_keys.file` (the file a hardlink's path belongs to). The database runs in WAL mode.

## Library scan

Earmark reads the library straight from the file system (`LIBRARY_DIRS`, mounted read-only). Integrations with download managers (Chaptarr, Shelfmark) may come back later as optional add-ons; nothing depends on them. A book is listed once it has at least one file on disk, and ebook-only and audiobook-only books are complete books.

- **The scan** (`apps/server/src/scan.rs`) walks every root, skipping hidden entries and the NAS's own folders (`@eaDir`, `#recycle`, `#snapshot`, `@Recycle`, `@Recently-Snapshot`). Linked files are followed; linked folders aren't, since a link up the tree would loop. It runs every `SCAN_INTERVAL_SECS` (300), retrying sooner after a failure, and on `POST /api/library/scan`. No inotify: it's unreliable on network shares. A copy's metadata is read again only when its first file's size or modification time changed; the last scan's copies are kept in memory, so a restart reads everything once. An unreadable root fails the scan, and so does a root that comes back empty while books are known under it (an unmounted share), so neither drops books, their positions or the user's decisions. A folder below a root that can't be read, or that holds an entry that can't (a root-owned `lost+found`), is logged and skipped: the copies the last scan saw under it are carried forward as they were, and `ScanStatus.unreadable` lists it. Right after a restart there is no last scan, so a book stored under an unreadable path fails the scan instead. Hardlinks of one file (another downloader's copy, a file with more than one link and the same extension) are one file: the scan keeps the path in use, else one in a folder in use, so a book in parts stays together, else the first. The others stay keys of its book and are stored with it, so when the downloader removes the path kept, even while the server is down, the book keeps its id, position and decisions; decisions naming them or their folder are pointed at the copy kept. Shortcut: the link that takes over has another path, so the book is processed again.
- **Copies** (`library::items`): each EPUB is an ebook; each M4B is an audiobook; a folder's other audio files (MP3, M4A, ...) together are one audiobook, in parts, ordered by `audio::sort_numeric`. A folder with no audio of its own whose audio folders all have disc names (`CD1`, `Disc 2`, `Disk 03`, `Part 1`) is one audiobook too, keyed by that folder and played disc by disc. A copy's key, which reviews and decisions use, is the EPUB's or M4B's path, or the folder's. Shortcut: two single-file MP3 books loose in one folder become one book in parts.
- **Metadata:** an EPUB's OPF `dc:title`, `dc:creator`s and `dc:identifier`s, and the first creator's sort key (`opf:file-as`, or an EPUB 3 `file-as` refinement) (not Calibre's "Unknown"), which a book takes from its ebook as `LibraryBook.authorSort`: the client sorts by its surname (before the comma) over the last-word rule, so "Le Guin", "García Márquez" and "Folger Shakespeare Library" sort where they belong; audio tags `album` (else, for a single file, `title`; a book in parts has chapter titles there) and `album_artist` (else `artist`) via ffprobe, from the first file. A creator is one name as written ("Penn & Teller"), less a trailing `,` or `;`. An artist tag may list several names, split by `;`, `&`, `/`, `,` or ` and ` (not "Tetlock, Philip E."), without a trailing separator. Missing either, the names stand in: the file's stem (a folder's name for a book in parts), an `Author - Title` name, and last the parent folder as a weak author. **Series and number:** an EPUB 3 `belongs-to-collection` whose `collection-type` is `series` (number: `group-position`), else Calibre's `calibre:series` and `calibre:series_index`; audio tags `series` > `show` > `mvnm` and `series-part` > `mvin` > `part`, else `grouping` read as "Name #N"; else the names: "(Name #N)", "[Name, Book N]", "Name, Book Two" (not "N - Title", which has no series name and looks like a track). The number is stored as a number ("1.0" is "1", "2/7" is "2"). ffprobe doesn't surface MP4's `©mvn`/`©mvi`. **Narrator:** the `narrator` tag, else `composer` (Audible's) unless it names the author, and the OPF creators with role `nrt` (authors only if they have another role too); shown without "Read by" or ", Narrator", and on the book page only when it has audio. A book takes its series from the ebook, else the audiobook, and its narrator from the audiobook, else the ebook; search finds them.
- **Normalized titles:** lowercase words; `_ ` (Shelfmark's stand-in for `:`) and look-alike colons read as colons; `(…)`/`[…]` dropped (Unabridged, years, series); an author's name in front, `(un)abridged`, a trailing "Book 3" and a leading article dropped. A title with a subtitle is compared with and without it, since folder names run them together.
- **Copies of one book** (one format): titles at least 0.9 alike (normalized Levenshtein, `strsim`) with agreeing authors, or ebooks sharing an identifier whose authors don't differ (Calibre numbers its books from 1 in every library). The copy used: the user's choice, else the copy already in use (so a re-download doesn't throw away its processing), else an M4B, then the largest, then the newest, then the first path. Several copies make the book **need review**, listing the others, until the user confirms or chooses. Audiobooks whose narrators are both known and share no one ("Ray Porter" and "Ray Porter, Narrator" share him) are different editions, never copies, unless the user chose between them (a `keep`).
- **Pairs:** authors must agree, order- and initial-tolerant ("Isaacson, Walter" = "Walter Isaacson", "J.R.R. Tolkien" = "John Ronald Reuel Tolkien"); if one side has no author or only a folder name, they're unclear. Title similarity of 0.9 with agreeing authors pairs them (**confident**); 0.75, or unclear authors, pairs them needing review with a reason (`titles differ: “…” and “…”`); less leaves them apart. Both titles having different subtitles caps equal main titles at 0.75, and so does one title merely starting with the other. Titles whose numbers differ (digits or Roman numerals, so "Rocky II" is "Rocky 2") are different books ("What If?" and "What If? 2"), for copies too. A number counts as the main title's last word or a part between colons that is only a number ("What If_ 2_ …"); one in a subtitle doesn't ("Unbroken: A World War II Story"). The last number before a " - " subtitle counts too ("What If 2 - Additional…"), but not a lone number ("2 - Dune Messiah") or an author's numeral ("Robert S. Mueller III - …"); a zero-padded number alone after a final " - " (a track, "Project Hail Mary - 01") and a year ending the main title are compared only when both titles have one ("Best American Science Writing 2019" and "2020" differ, and so do "- 01" and "- 02"), and are left out of the words compared ("The Martian 2015" is "The Martian", "1984 - 01" is "1984"). A number after Book, Volume, Vol. or Part, also spelled out ("Part One" to "Twenty") or a single Roman letter ("Book I"), on one side only is no difference ("The Hobbit" and "Hobbit, Book 1"). Different numbers in one series are different books unless their whole titles are surely one (Narnia is numbered by publication and by story), not just one's main title and the other ("Mistborn" and "Mistborn: The Well of Ascension"). The same series and number with agreeing authors make a candidate pair sure (`PairedBy::Series`), unless both have identifiers and none match; they never make a pair or copies on their own (a prequel, and Calibre's 1 for an unnumbered series, share a number). An ebook that would pair surely with two editions read by different narrators (any copy of each may name them) pairs with the best one needing review (`narrators differ: “…” and “…”`), and the other stays its own book. In a folder holding only that ebook and that audiobook, both thresholds drop by 0.15. The best pairs are taken first.
- **The user decides** with `POST /api/books/:id/confirm` (accept the pairing and copies shown), `/split` (`key`: take a copy out: the other format, or an unused copy), `/pair` (`with`: an ebook-only book with an audiobook-only one) and `/choose` (`key`: use that copy). Each takes a `Review`, whose `seen` lists the keys of `match.sources` as the client showed them; if a scan changed the match since, the answer is 409, so the user never decides about copies they didn't see. Decisions (`library::Decision`: pair, split, keep) are stored by copy key in `decisions`, a newer one replacing older ones about the same copies; the matcher never overrides them. A decision naming a copy that's gone is kept but has no effect, so a copy that's missing for one scan comes back as the user left it. Each endpoint matches again at once, without rescanning, and answers the id of the book that now holds the reviewed book's files (the copy kept, or for a split the copies left): a merge keeps the lower id, so it may be another book's.
- **Exposed** as `LibraryBook.match`: `confident` or `needsReview`, the reasons, and the sources (each copy's key, format, title and author, and whether it's in use). `LibraryStatus` stays about files and processing: `ebookOnly`, `audiobookOnly`, then the processing states. Books awaiting review aren't processed.
- **Covers** (`apps/server/src/covers.rs`) come from the files: the EPUB's declared cover (EPUB 3 `properties="cover-image"`, else EPUB 2 `<meta name="cover">`; `text::read_cover`), else the audiobook's embedded art (the attached-picture stream of its first file, not chapter images; `audio::art_stream`). The ebook's wins. With neither, `LibraryBook.cover` and `tint` are `null` and the client draws a generated cover. Covers are looked for after matching, outside the `items` lock, one pass at a time (the `covering` lock), over the books last matched (`AppState::matched`, read once the pass has the lock, so a scan's pass that waited behind a review's renders the review's match, not its own older one). A review action, which can change a book's files, starts a pass in the background and answers at once: the scan's pass may be rendering the whole library. Only books are looked at whose ebook or first audio file changed path, size or mtime since the last look (`books.cover_sig`), or one of whose images is missing. A file with no cover isn't looked in again until it changes, and neither is one that fails (ffmpeg, a broken EPUB, an unreadable share): it's logged and skipped, so a broken file isn't redone every scan. Images that couldn't be written are missing, so they're rendered on the next pass. Review actions share one pass waiting on the lock. Nothing here fails the scan. Only JPEG, PNG, GIF and WebP covers go to ffmpeg (checked by their first bytes), EPUB entries are read up to 50 MB, ffmpeg decodes at most 50 megapixels, and every ffmpeg and ffprobe run is killed after 60 s, so one bad file or a stalled share can't take the server down or hang the scan. One ffmpeg run flattens transparency onto white and scales the image to three JPEGs under `DATA_DIR/covers/<book id>/` (`grid` 320 px wide, `page` 600, `player` 1000, at most twice as tall, never enlarged), written to a side folder and swapped in whole, and to 32×32 RGB for the tint. Folders of books that are gone are deleted. No image crate: ffmpeg is already a runtime dependency and decodes JPEG and PNG.
- **Tint** (`LibraryBook.tint`): the cover's dominant colour as OKLCH hue and chroma, from the 32×32 pixels in Oklab. The hue is where the pixels' chroma piles up most, in 30° bands each counted with its neighbours, so a red-and-blue cover is red or blue rather than the purple between; the chroma is the mean over all pixels, so a grey cover with a bright title stays grey (below about 0.02 the client uses the neutral tint). Lightness is the theme's: the client draws dark ≈ `oklch(0.26 0.05 H)` and light ≈ `oklch(0.91 0.035 H)`.
- **Served** at `GET /api/books/:id/cover/:size` (`grid`, `page`, `player`) as JPEG. `LibraryBook.cover` is the cover's version (a CRC-32 of its source files' signature, stable across toolchains), and clients put it in the URL (`?v=`; `DataClient.coverUrl`), so the response is cached `immutable` and a changed cover gets a new URL; the ETag is the version too. A missing image (mid-swap, or a lost folder the next pass renders again) is a 404.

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
  audio, engine, text, index, resolver, pipeline, types, library, cli
```

- **One data interface for both apps.** `screens` call a typed client. On web it's HTTP to the server. On mobile it's Tauri commands backed by local SQLite. The Rust types live once in a shared crate, and `specta` (with `tauri-specta` for commands) generates the TS types and command bindings. A CI script fails if the generated bindings drift from the Rust types, as in skein.
- **Storybook from day one.** It's cheap to add while `ui` is empty and hard to retrofit. Stories cover components, then pages, with interaction tests. It runs Tailwind v4 through the shared config.
- **Deploy:** one Docker image (`Dockerfile`, `compose.yaml`): the server serves the web build from `WEB_DIR`, falling back to `_shell.html` for app routes. Build args pick the variant: `GPU=vulkan` adds whisper.cpp's Vulkan backend and Mesa RADV (run with `/dev/dri` passed through), and `AVX512=ON` adds AVX-512 kernels. The default needs only AVX2 (x86-64-v3). ggml's runtime CPU dispatch (`GGML_BACKEND_DL` + `GGML_CPU_ALL_VARIANTS`) would pick per CPU, but it needs shared libraries and whisper-rs links ggml statically; `GGML_NATIVE=ON` would tune for the build machine. The server logs whisper.cpp's system info (`AVX2 = 1 ...`) when it loads a model.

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
- **Export:** generate EPUB 3 Media Overlays (SMIL) at block level for Thorium, Readest and other readers. Apple Books only plays them in fixed-layout books.

## Spike results (2026-12-09)

Measured on an M5 Max with Metal, 10 s chunks, one chunk every 120 s plus refinement. Full numbers are in the spike commit message and report.

- **Sparse sampling works.** About 9% of the audio transcribed. *Unruly* (11.7 h, one MP3): 20/20 held-out checks within ±1 block. *Leonardo da Vinci* (9.2 h, 36 MP3s): 17/20 (85–90%).
- **Speed:** whisper.cpp ran at 0.005–0.008× realtime with tiny/base, about 3× faster than Candle (0.015–0.027×). Both transcribed accurately. **Decoding with ffmpeg took more time than transcription** on the single large MP3.
- **Leonardo's misses come from gap filling, not speech recognition.** The same spots miss with tiny and large-v3-turbo models. Next step: allow extra time at headings and paragraph breaks when filling gaps, or sample more densely there.
- **Front and back matter** (title pages, notes, index) are the large "unresolved" counts: 0 unresolved blocks between the first and last anchor. Pin front matter to t=0 and mark back matter "not narrated".

### Deferred from the server step

- Run decoding and transcription at the same time (decode workers feed a channel).
- Replace the per-chunk ffmpeg process (decoding cost above).
- The UI and `/api` have no authentication. Add it, or an authenticating proxy, before exposing the server beyond the LAN.
- The Vulkan image builds but hasn't run on the NAS's Radeon 780M yet: the `bench` step measures it against the CPU build.
- HTTP lease endpoints for remote (mobile) workers. `ChunkJob` and `ChunkResult` already serialize; the database lease is the only transport today.
- Each whisper.cpp job uses every CPU thread. With `WORKERS` above 1, cap threads per worker so the NAS stays responsive.
- Fill `LibraryBook::chapters` from the block map, and flag a low anchor rate (edition mismatch) as needing attention. Today only errors and "nothing matched at all" do.
- Releasing every lease at startup assumes one process owns them. Keep remote workers' leases once they exist.
- Text normalization (numbers spelled out) is English-only, even though engines now get the book's language.

## Web reader and listener (2026-12-10)

The book page (`screens/book-page.tsx`, route `/books/$id`) shows the cover, Read / Listen, the review panel, the sync map and chapters. The book screen (`screens/book.tsx`, route `/books/$id/read`, `?mode=listen` for the player) holds the reader, the player and the switch between them. The switch logic is pure functions in `screens/sync.ts` (binary searches over the map's timed blocks), and what the screen shows is pure functions in `screens/book-state.ts`, both unit-tested. Chapters (`toc`) are found by their headings, which decide their ranges and what's narrated; the EPUB's own table of contents (`nav.xhtml`, else `toc.ncx`, read by `text` and given per block as `ContentBlock.nav`) only renames and nests them, and splits one where an entry starts mid-file. The Storybook play functions test it end to end against the mock client, whose fixture book mixes anchored, guessed and unresolved blocks and plays generated silent audio.

- **Our own paginator, not foliate-js.** The reader renders our blocks, so every element carries its block id and index: the reading line, the landing wash and follow-along are plain DOM lookups. foliate-js renders the EPUB's own XHTML in an iframe, so we'd have to map its CFIs back to our block ids, and we'd ship a second EPUB parser beside `text`. The paginator is CSS columns one page wide inside a clipped box, turned a page at a time, one chapter (spine item) at a time so layout stays cheap on long books. Scrolling is a setting. The cost: publisher CSS, inline formatting (italics), tables and footnotes aren't rendered, only our block text.
- **The switch, as built:** "here" is the block a navigation landed on, or the block at the reading line (30% down) after paging by hand. (In follow-along, a tap on a paragraph picks it for **Play from here**; ux.md, "Follow-along mini player".) Start times follow ux.md's table, with "guessed" meaning the previous anchor's time but never more than 20 s early. The "now" block is the last timed block at or before the playhead plus the 1.5 s lead-in, so a switch shows the block it started for. Switching to Read pauses unless "Keep playing while I read" is on.
- **Follow-along ships whole:** the setting, the mini player, the narrator's dot and wash, the page following the narrator, "Back to the narrator · p. N" after paging by hand, and **Play from here** on a picked paragraph (#13).
- **The position** is saved 2 s after the block changes, at once on a mode switch (not on open), on page hide (`keepalive`), and on leaving the book; it's restored on open. Reading a book with no map keeps the saved audio time instead of resetting it. Opening in Listen from a place last read goes through the switch (lead-in, early start, bar); from a place last listened to, it resumes. Settings (page theme, size, layout, follow-along) live in `localStorage`.
- **Browser ties are hooks:** `useSettings` (localStorage) and `usePositionSaver` (page hide) in `screens/book-hooks.ts`; mobile swaps them for its own storage and app lifecycle.
- **The player is an interface** (`Player` in `screens/use-player.ts`): the screen gets a `createPlayer` and never touches `<audio>`. `web-player.ts` implements it over one `<audio>` element for the web app and Storybook; mobile brings a native one. Playback time is an external store: the screen re-renders when the "now" block changes, and only the scrubber and mini player read the time itself.
- Dusk and Night pages match the `dark:` variant and dark tokens in CSS, so shared controls on them look right whatever the app theme.

### Deferred from the reader step

- **The shared-element View Transition** on a switch (ux.md, 320 ms) and its reduced-motion crossfade. Switches are instant today.
- **Feathered edges** on the guessed wash: a mask would also fade the text once the wash is gone. It's a fainter, wider wash without them.
- Scrubber chapter ticks and unsynced hatching, and fonts other than Literata (ideas.md).
- **"Started 40 s earlier"** in the unresolved bar: we don't know the unsynced block's time, so the bar says "at the last sure point".
- **Nudges teaching the resolver** ("sample more here"): Earlier / Later only move playback or the highlight.
- **Progress for ebook-only books:** progress is audio ms over total, so it's 0 without audio.
- **"Listen from the start of chapter 12 anyway?"**: the disabled Listen pill explains, but offers no way to start anyway.
- **Picking a paragraph from the keyboard.** Tapping one is a pointer shortcut; keyboard users get "here" from the reading line.
- The content cache holds one book; gzip for `/content` (about 1 MB for a long book) isn't on.
- In Listen, the position saves on a block change; in a long unsynced stretch (no block changes), only page hide and leaving save it.

## Build order

1. **Feasibility spike (crates only):** `audio` + `engine` (both Whisper backends) + `text` + `index` + `resolver` + `cli`/`bench`. Run on one real book. Success = blocks resolve correctly at a reasonable speed on the NAS.
2. **Monorepo shell:** Turborepo + Bun, `ui` (shadcn + Tailwind v4), Storybook, `bindings`, quality gates and lefthook.
3. **Server:** library scan and matching, job queue, API.
4. **Web reader and listener** on shared screens.
5. **Mobile:** offline use, then mobile workers.
