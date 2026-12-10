//! Speech-to-text behind one trait. Backends are cargo features; pick one at runtime by name.

use anyhow::{Result, bail};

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
