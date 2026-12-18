//! The sync pipeline that the server's worker and the CLI share: what a chunk job is,
//! how a worker runs one, and how a round of results becomes a block map and, if the
//! sampling policy asks for it, the next round.

use std::{path::PathBuf, time::Instant};

use anyhow::{Context, Result};
use audio::Timeline;
use engine::Engine;
use index::{Hit, Index};
use resolver::{Params, Policy, Progress, Resolution, Sample};
use serde::{Deserialize, Serialize};
use text::Book;
use types::{BlockKind, BlockMap, ContentBlock, NavEntry};

/// What a book's stored sync was built with, one number per level, stored with its map.
/// The server brings a ready book whose numbers are behind up to date on its own, doing the
/// least work that covers the change, so a PR that changes one of these levels bumps its
/// number:
///
/// - `MAP_VERSION`: how results become a map (`resolver`, `round`, `Narration`, pauses).
///   The map is rebuilt from the stored chunk results, with no transcription.
/// - `TEXT_VERSION`: the book's text or its search (`text`, normalization, `index`). The
///   stored transcripts are searched again, then the map rebuilt.
/// - `TRANSCRIPT_VERSION`: what is heard (`audio`, `engine`, the model, chunking, the
///   sampling `Policy`). The book is transcribed again, as Sync again does.
pub const MAP_VERSION: i64 = 2;
pub const TEXT_VERSION: i64 = 1;
pub const TRANSCRIPT_VERSION: i64 = 1;

/// An audio file and its duration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFile {
    pub path: String,
    pub ms: u64,
}

/// The part of a chunk job that's the same for the whole book, stored once per book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookSpec {
    pub engine: String,
    pub model: String,
    /// ISO 639-1, from the EPUB.
    pub language: String,
    pub epub: String,
    /// In play order, with durations, so a worker needn't probe them.
    pub audio: Vec<AudioFile>,
}

impl BookSpec {
    /// Probes the audio files (several at a time) and reads the EPUB's language; it
    /// doesn't read the book's text.
    ///
    /// # Errors
    ///
    /// When ffprobe can't read an audio file or the EPUB can't be opened.
    pub fn read(engine: &str, model: &str, epub: &str, audio: &[String]) -> Result<Self> {
        let audio = probe_audio(audio)?;
        let language =
            text::read_language(epub.as_ref()).with_context(|| format!("reading {epub}"))?;
        Ok(Self {
            engine: engine.into(),
            model: model.into(),
            language,
            epub: epub.into(),
            audio,
        })
    }

    #[must_use]
    pub fn timeline(&self) -> Timeline {
        let (files, durations): (Vec<PathBuf>, Vec<u64>) = self
            .audio
            .iter()
            .map(|a| (PathBuf::from(&a.path), a.ms))
            .unzip();
        Timeline::from_durations(files, &durations)
    }
}

/// The audio files in play order with their durations (ffprobe, several at a time).
///
/// # Errors
///
/// When ffprobe can't read a file.
pub fn probe_audio(paths: &[String]) -> Result<Vec<AudioFile>> {
    let mut files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    audio::sort_numeric(&mut files);
    let tl = Timeline::open(files)?;
    Ok(tl
        .files
        .iter()
        .zip(tl.durations_ms())
        .map(|(path, ms)| AudioFile {
            path: path.to_string_lossy().into_owned(),
            ms,
        })
        .collect())
}

/// The book's blocks as the reader renders them; ids and order match its `BlockMap`.
#[must_use]
pub fn content_blocks(book: &Book) -> Vec<ContentBlock> {
    let mut nav = vec![None; book.blocks.len()];
    for e in &book.toc {
        nav[e.block].get_or_insert_with(|| NavEntry {
            title: e.title.clone(),
            depth: e.depth,
        });
    }
    book.blocks
        .iter()
        .zip(nav)
        .map(|(b, nav)| ContentBlock {
            id: b.id.to_string(),
            spine: b.id.spine,
            kind: match &b.kind {
                text::Kind::Text => BlockKind::Paragraph,
                text::Kind::Heading => BlockKind::Heading,
                text::Kind::Image { href } => BlockKind::Image { href: href.clone() },
            },
            text: b.text.clone(),
            link: b.link.clone(),
            nav,
        })
        .collect()
}

/// One chunk to sample, with everything a worker needs to run it on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkJob {
    pub book: BookSpec,
    pub at_ms: u64,
    pub len_ms: u64,
}

/// What one chunk job produces: where the chunk landed, what was heard, and where (if
/// anywhere) that is in the book.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkResult {
    pub start_ms: u64,
    pub dur_ms: u64,
    pub text: String,
    pub hit: Option<Hit>,
    pub decode_ms: u64,
    pub transcribe_ms: u64,
}

impl ChunkResult {
    /// Looks up what was heard in the book.
    pub fn search(&mut self, index: &Index) {
        self.hit = index.search(&self.text, 1).first().copied();
    }
}

impl From<&ChunkResult> for Sample {
    fn from(r: &ChunkResult) -> Self {
        Self {
            time_ms: r.start_ms,
            offset: r.hit.map(|h| h.offset),
            score: r.hit.map_or(0.0, |h| h.score),
        }
    }
}

/// Decodes about `len_ms` of audio near `at_ms`, transcribes it and looks it up in the
/// book. `None` if it's silence.
///
/// # Errors
///
/// When ffmpeg can't decode the audio or the engine fails.
pub fn run_chunk(
    eng: &mut dyn Engine,
    tl: &Timeline,
    index: &Index,
    at_ms: u64,
    len_ms: u64,
) -> Result<Option<ChunkResult>> {
    let t = Instant::now();
    let Some(chunk) = audio::pick_chunk(tl, at_ms, len_ms)? else {
        return Ok(None);
    };
    let decode_ms = millis(t);
    let t = Instant::now();
    let segs = eng.transcribe(&chunk.samples)?;
    let transcribe_ms = millis(t);
    let text = segs
        .iter()
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let mut r = ChunkResult {
        start_ms: chunk.start_ms,
        dur_ms: chunk.dur_ms(),
        hit: None,
        text,
        decode_ms,
        transcribe_ms,
    };
    r.search(index);
    Ok(Some(r))
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A book read and indexed for matching.
pub struct CachedBook {
    pub epub: String,
    pub book: Book,
    pub index: Index,
    pub narration: Narration,
    /// The narrator's pause before each block, ms.
    pub pauses: Vec<u32>,
}

/// The book's text in the order it's narrated: a note (`text::Block::read_at`) is read at
/// its reference, not in the back matter where the book prints it. Offsets are chars, like
/// the index's; the resolver works in this order, so reading a note doesn't break its chain.
pub struct Narration {
    /// Narrated offset where each block starts, plus the total at the end. A note is empty
    /// where it's printed; its text is inside the block that refers to it.
    starts: Vec<u32>,
    /// (index offset, narrated offset) where each stretch read in book order starts, sorted.
    runs: Vec<(u32, u32)>,
    /// (block, narrated start, narrated end) of each note read at its reference.
    read_notes: Vec<(usize, u32, u32)>,
}

/// The narrator's pause before a paragraph and before a heading, fitted to the dense check
/// on the sample books (docs/design.md, "Measured accuracy").
const PARAGRAPH_PAUSE_MS: u32 = 250;
const HEADING_PAUSE_MS: u32 = 4_000;

impl Narration {
    /// `s`: the index's block starts; `read_at`: each block's `text::Block::read_at`.
    #[must_use]
    pub fn new(s: &[u32], read_at: &[Option<(usize, u32)>]) -> Self {
        // A note referred to from another note stays where it's printed.
        let note_of = |b: usize| read_at[b].filter(|&(r, _)| read_at[r].is_none());
        let mut notes: Vec<Vec<(u32, usize)>> = vec![Vec::new(); read_at.len()];
        for k in 0..read_at.len() {
            if let Some((r, at)) = note_of(k) {
                notes[r].push((at, k));
            }
        }
        let (mut starts, mut runs, mut read_notes, mut pos) =
            (Vec::new(), Vec::new(), Vec::new(), 0);
        let mut read = |from: u32, to: u32, pos: &mut u32| {
            if to > from {
                runs.push((from, *pos));
                *pos += to - from;
            }
        };
        for (b, notes) in notes.iter_mut().enumerate() {
            starts.push(pos);
            if note_of(b).is_some() {
                continue;
            }
            notes.sort_unstable();
            let mut from = s[b];
            for &(at, k) in notes.iter() {
                let at = (s[b] + at).min(s[b + 1]);
                read(from, at, &mut pos);
                let note_at = pos;
                read(s[k], s[k + 1], &mut pos);
                read_notes.push((k, note_at, pos));
                from = at;
            }
            read(from, s[b + 1], &mut pos);
        }
        starts.push(pos);
        runs.sort_unstable();
        Self {
            starts,
            runs,
            read_notes,
        }
    }

    /// The narrated offset of the index's char `offset`.
    #[must_use]
    pub fn offset(&self, offset: u32) -> u32 {
        let i = self
            .runs
            .partition_point(|r| r.0 <= offset)
            .saturating_sub(1);
        self.runs
            .get(i)
            .map_or(offset, |&(from, at)| at + offset.saturating_sub(from))
    }

    /// Resolves `samples`, whose offsets are the index's, in narrated order. `pauses`: the
    /// narrator's pause before each block (`resolver::resolve`). A note takes the time of
    /// where it's read.
    #[must_use]
    pub fn resolve(&self, samples: &[Sample], pauses: &[u32], params: &Params) -> Resolution {
        let samples: Vec<Sample> = samples
            .iter()
            .map(|s| Sample {
                offset: s.offset.map(|o| self.offset(o)),
                ..*s
            })
            .collect();
        let mut res = resolver::resolve(&samples, &self.starts, pauses, params);
        for &(b, s, e) in &self.read_notes {
            res.place(b, s, e);
        }
        res
    }

    /// The block narrated at `offset`: for a note's text, the block that refers to it.
    #[must_use]
    pub fn block_at(&self, offset: u32) -> usize {
        index::block_at(&self.starts, offset)
    }
}

impl CachedBook {
    /// # Errors
    ///
    /// When the EPUB can't be read.
    pub fn read(epub: &str) -> Result<Self> {
        let book = text::read_epub(epub.as_ref()).with_context(|| format!("reading {epub}"))?;
        let index = Index::from_book(&book);
        let read_at: Vec<_> = book.blocks.iter().map(|b| b.read_at).collect();
        let pauses = book
            .blocks
            .iter()
            .map(|b| match b.kind {
                text::Kind::Heading => HEADING_PAUSE_MS,
                _ => PARAGRAPH_PAUSE_MS,
            })
            .collect();
        let narration = Narration::new(index.block_starts(), &read_at);
        Ok(Self {
            epub: epub.into(),
            book,
            index,
            narration,
            pauses,
        })
    }
}

/// Which engine a worker has loaded.
#[derive(Debug, PartialEq, Eq)]
struct EngineKey {
    engine: String,
    model: String,
    language: String,
}

impl EngineKey {
    fn of(spec: &BookSpec) -> Self {
        Self {
            engine: spec.engine.clone(),
            model: spec.model.clone(),
            language: spec.language.clone(),
        }
    }

    fn matches(&self, spec: &BookSpec) -> bool {
        self.engine == spec.engine && self.model == spec.model && self.language == spec.language
    }
}

/// Runs chunk jobs, keeping the engine (loaded once) and the last book read.
#[derive(Default)]
pub struct Runner {
    engine: Option<(EngineKey, Box<dyn Engine>)>,
    book: Option<CachedBook>,
}

impl Runner {
    /// The book at `epub`, read now unless it's the last one read.
    ///
    /// # Errors
    ///
    /// When the EPUB can't be read.
    pub fn book(&mut self, epub: &str) -> Result<&CachedBook> {
        cached(&mut self.book, epub)
    }

    /// Loads the engine and reads the book a job of `spec` needs, unless they're loaded.
    /// Its errors are the book's, not one chunk's: no retry of a chunk fixes them.
    ///
    /// # Errors
    ///
    /// When the engine can't be loaded (the model can't be downloaded, say) or the EPUB
    /// can't be read.
    pub fn prepare(&mut self, spec: &BookSpec) -> Result<()> {
        if self.engine.as_ref().is_none_or(|(k, _)| !k.matches(spec)) {
            let eng = engine::load(&spec.engine, &spec.model, &spec.language)?;
            self.engine = Some((EngineKey::of(spec), eng));
        }
        cached(&mut self.book, &spec.epub)?;
        Ok(())
    }

    /// # Errors
    ///
    /// As `prepare`, or when the chunk can't be decoded or transcribed.
    pub fn run(&mut self, job: &ChunkJob) -> Result<Option<ChunkResult>> {
        let spec = &job.book;
        self.prepare(spec)?;
        let index = &self.book.as_ref().expect("prepared").index;
        let (_, eng) = self.engine.as_mut().expect("prepared");
        run_chunk(eng.as_mut(), &spec.timeline(), index, job.at_ms, job.len_ms)
    }
}

/// The book in `slot`, read into it unless it's already the one at `epub`.
fn cached<'a>(slot: &'a mut Option<CachedBook>, epub: &str) -> Result<&'a CachedBook> {
    if slot.as_ref().is_none_or(|b| b.epub != epub) {
        *slot = Some(CachedBook::read(epub)?);
    }
    Ok(slot.as_ref().expect("just filled"))
}

/// What a round leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Sample at these times next.
    More(Vec<u64>),
    /// Synced as far as the policy goes.
    Ready,
    /// Synced, and `Policy::dense` is on: the dense pass samples at `at` next (nothing once
    /// it's covered), having covered this share of the audio, in percent.
    Dense { at: Vec<u64>, covered_pct: u8 },
    /// Nothing matched: likely not the same book.
    NoMatch,
}

pub struct Round {
    pub resolution: Resolution,
    pub map: BlockMap,
    pub outcome: Outcome,
    /// How refinement has gone, this round included.
    pub progress: Progress,
}

/// Resolves everything sampled so far and decides what comes next. `sampled` holds
/// every attempt, silent or failed included; `samples` the chunks that were transcribed;
/// `progress` how refinement went before this round.
#[must_use]
pub fn round(
    book: &CachedBook,
    policy: &Policy,
    params: &Params,
    samples: &[Sample],
    sampled: &[u64],
    total_ms: u64,
    progress: Progress,
) -> Round {
    let resolution = book.narration.resolve(samples, &book.pauses, params);
    let map = resolution.block_map(book.book.blocks.iter().map(|b| b.id.to_string()), |o| {
        book.narration.block_at(o)
    });
    let progress = progress.after(resolution.anchors.len());
    let next = policy.refine(&resolution, sampled, total_ms, progress);
    let outcome = if !next.is_empty() {
        Outcome::More(next)
    } else if resolution.anchors.is_empty() {
        Outcome::NoMatch
    } else {
        synced(policy, &resolution, sampled, total_ms)
    };
    Round {
        resolution,
        map,
        outcome,
        progress,
    }
}

/// The outcome of a round that samples nothing more for the sync: ready, or the dense
/// pass's next batch.
#[must_use]
pub fn synced(policy: &Policy, res: &Resolution, sampled: &[u64], total_ms: u64) -> Outcome {
    if !policy.dense {
        return Outcome::Ready;
    }
    let (at, covered_pct) = policy.dense_pass(res, sampled, total_ms);
    Outcome::Dense { at, covered_pct }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resolver::State;

    #[test]
    fn a_note_read_aloud_at_its_reference_keeps_the_chain() {
        // Blocks of 100 chars; block 3, printed last, is a note referred to halfway through
        // block 1. The narrator reads block 0, half of block 1, the note, the rest of block 1
        // and block 2, at 10 chars/s; a sample every 5 s holds the index's offset.
        let n = Narration::new(&[0, 100, 200, 300, 400], &[None, None, None, Some((1, 50))]);
        let read: Vec<u32> = (0..150).chain(300..400).chain(150..300).collect();
        let samples: Vec<Sample> = (0u64..)
            .zip(read.iter().step_by(50))
            .map(|(i, &o)| Sample {
                time_ms: i * 5_000,
                offset: Some(o),
                score: 0.9,
            })
            .collect();
        let res = n.resolve(&samples, &[], &Params::default());
        assert_eq!(res.anchors.len(), samples.len(), "no sample lost");
        // Halfway through the note, 20 s in: the reader is in the block that refers to it.
        assert_eq!(res.char_to_time(n.offset(350)), Some(20_000));
        assert_eq!(n.block_at(n.offset(350)), 1);
        assert_eq!(res.block_to_time(2), Some(30_000));
        // The note, printed after the last anchor, takes the time it's read: 15 s in.
        assert_eq!(
            (res.block_to_time(3), res.states[3]),
            (Some(15_000), State::Anchored)
        );
        // A note referred to from a note stays where it's printed; no text is lost.
        let nested = Narration::new(&[0, 100, 200, 300], &[None, Some((0, 10)), Some((1, 5))]);
        assert_eq!(
            (nested.offset(250), nested.starts),
            (250, vec![0, 200, 200, 300])
        );
    }

    #[test]
    fn job_json_is_camel_case_and_round_trips() {
        let job = ChunkJob {
            book: BookSpec {
                engine: "whisper-cpp".into(),
                model: "base.en".into(),
                language: "en".into(),
                epub: "/b.epub".into(),
                audio: vec![AudioFile {
                    path: "/b.mp3".into(),
                    ms: 60_000,
                }],
            },
            at_ms: 1_000,
            len_ms: 10_000,
        };
        let json = serde_json::to_string(&job).unwrap();
        assert!(
            json.contains(r#""atMs":1000"#) && json.contains(r#""ms":60000"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<ChunkJob>(&json).unwrap(), job);
        assert_eq!(job.book.timeline().total_ms(), 60_000);
    }
}
