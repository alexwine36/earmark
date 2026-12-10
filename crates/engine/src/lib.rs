//! Speech-to-text behind one trait. Backends are cargo features; pick one at runtime by name.

use anyhow::{Result, bail};
use audio::Timeline;
use index::{Hit, Index};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[cfg(feature = "candle-whisper")]
mod candle_whisper;
#[cfg(feature = "whisper-cpp")]
mod whisper_cpp;

pub trait Engine {
    fn name(&self) -> &str;
    fn transcribe(&mut self, audio: &[f32]) -> Result<Vec<Segment>>; // 16 kHz mono
}

#[derive(Debug, Clone)]
pub struct Segment {
    pub start_ms: u32,
    pub end_ms: u32,
    pub text: String,
    pub confidence: Option<f32>,
}

/// Engines compiled into this build.
pub const AVAILABLE: &[&str] = &[
    #[cfg(feature = "candle-whisper")]
    "candle-whisper",
    #[cfg(feature = "whisper-cpp")]
    "whisper-cpp",
];

/// `model` is a Whisper size such as `tiny.en`, `base.en`, `small.en`, `large-v3-turbo`.
/// Weights are fetched into the Hugging Face cache (`~/.cache/huggingface`), never the repo.
/// `language` is an ISO 639-1 code such as `en`; English-only models ignore it.
pub fn load(engine: &str, model: &str, language: &str) -> Result<Box<dyn Engine>> {
    let _ = (model, language);
    match engine {
        #[cfg(feature = "candle-whisper")]
        "candle-whisper" => Ok(Box::new(candle_whisper::CandleWhisper::load(
            model, language,
        )?)),
        #[cfg(feature = "whisper-cpp")]
        "whisper-cpp" => Ok(Box::new(whisper_cpp::WhisperCpp::load(model, language)?)),
        _ => bail!("engine {engine:?} not compiled in; available: {AVAILABLE:?}"),
    }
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

/// The per-chunk job: decode about `len_ms` of audio near `at_ms`, transcribe it and look
/// it up in the book. `None` if it's silence.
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
    let decode_ms = t.elapsed().as_millis() as u64;
    let t = Instant::now();
    let segs = eng.transcribe(&chunk.samples)?;
    let transcribe_ms = t.elapsed().as_millis() as u64;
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
