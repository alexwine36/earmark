//! The sync pipeline that the server's worker and the CLI share: what a chunk job is,
//! how a worker runs one, and how a round of results becomes a block map and, if the
//! sampling policy asks for it, the next round.

use std::{path::PathBuf, time::Instant};

use anyhow::{Context, Result};
use audio::Timeline;
use engine::Engine;
use index::{Hit, Index};
use resolver::{Params, Policy, Resolution, Sample};
use serde::{Deserialize, Serialize};
use text::Book;
use types::{BlockKind, BlockMap, ContentBlock};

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
    book.blocks
        .iter()
        .map(|b| ContentBlock {
            id: b.id.to_string(),
            spine: b.id.spine,
            kind: match &b.kind {
                text::Kind::Text => BlockKind::Paragraph,
                text::Kind::Heading => BlockKind::Heading,
                text::Kind::Image { href } => BlockKind::Image { href: href.clone() },
            },
            text: b.text.clone(),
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
    Ok(Some(ChunkResult {
        start_ms: chunk.start_ms,
        dur_ms: chunk.dur_ms(),
        hit: index.search(&text, 1).first().copied(),
        text,
        decode_ms,
        transcribe_ms,
    }))
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A book read and indexed for matching.
pub struct CachedBook {
    pub epub: String,
    pub book: Book,
    pub index: Index,
}

impl CachedBook {
    /// # Errors
    ///
    /// When the EPUB can't be read.
    pub fn read(epub: &str) -> Result<Self> {
        let book = text::read_epub(epub.as_ref()).with_context(|| format!("reading {epub}"))?;
        let index = Index::from_book(&book);
        Ok(Self {
            epub: epub.into(),
            book,
            index,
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
    /// Nothing matched: likely not the same book.
    NoMatch,
}

pub struct Round {
    pub resolution: Resolution,
    pub map: BlockMap,
    pub outcome: Outcome,
}

/// Resolves everything sampled so far and decides what comes next. `sampled` holds
/// every attempt, silent or failed included; `samples` the chunks that were transcribed;
/// `prev_anchors` the anchors the last round found, `None` before the first round.
#[must_use]
pub fn round(
    book: &CachedBook,
    policy: &Policy,
    params: &Params,
    samples: &[Sample],
    sampled: &[u64],
    total_ms: u64,
    prev_anchors: Option<usize>,
) -> Round {
    let resolution = resolver::resolve(samples, book.index.block_starts(), params);
    let map = resolution.block_map(book.book.blocks.iter().map(|b| b.id.to_string()), |o| {
        book.index.block_at(o)
    });
    let next = policy.refine(&resolution, sampled, total_ms);
    let outcome = outcome(next, resolution.anchors.len(), prev_anchors);
    Round {
        resolution,
        map,
        outcome,
    }
}

/// More chunks while the policy asks for them and the last round found new anchors: a
/// round that found none stops, since the next would only sample the same gaps closer.
fn outcome(next: Vec<u64>, anchors: usize, prev_anchors: Option<usize>) -> Outcome {
    if !next.is_empty() && prev_anchors.is_none_or(|n| anchors > n) {
        Outcome::More(next)
    } else if anchors == 0 {
        Outcome::NoMatch
    } else {
        Outcome::Ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_that_finds_no_new_anchor_is_the_last() {
        assert_eq!(
            outcome(vec![5], 0, None),
            Outcome::More(vec![5]),
            "first round"
        );
        assert_eq!(outcome(vec![5], 8, Some(7)), Outcome::More(vec![5]));
        assert_eq!(outcome(vec![5], 7, Some(7)), Outcome::Ready);
        assert_eq!(outcome(vec![5], 0, Some(0)), Outcome::NoMatch);
        assert_eq!(outcome(vec![], 7, Some(3)), Outcome::Ready);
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
