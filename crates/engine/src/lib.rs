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

/// Where model weights download to: `$HF_HOME/hub`, or `~/.cache/huggingface/hub` without
/// `HF_HOME`. The first download needs it writable.
#[cfg(any(feature = "candle-whisper", feature = "whisper-cpp"))]
#[must_use]
pub fn model_cache() -> std::path::PathBuf {
    hf_hub::Cache::from_env().path().clone()
}

/// `file` of the Hugging Face model `repo`, downloaded into `model_cache()` unless it's
/// there. `ApiBuilder::from_env`, not `Api::new()`, which ignores `HF_HOME`.
#[cfg(any(feature = "candle-whisper", feature = "whisper-cpp"))]
fn fetch(repo: &str, file: &str) -> Result<std::path::PathBuf> {
    use anyhow::Context;
    hf_hub::api::sync::ApiBuilder::from_env()
        .build()?
        .model(repo.into())
        .get(file)
        .with_context(|| format!("downloading {repo}/{file} into {}", model_cache().display()))
}

/// `model` is a Whisper size such as `tiny.en`, `base.en`, `small.en`, `large-v3-turbo`.
/// Weights are fetched into `model_cache()`, never the repo.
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

#[cfg(all(test, any(feature = "candle-whisper", feature = "whisper-cpp")))]
mod tests {
    #[test]
    fn fetch_finds_weights_under_hf_home() {
        let home = std::env::temp_dir().join(format!("earmark-hf-home-{}", std::process::id()));
        let repo = home.join("hub/models--org--model");
        std::fs::create_dir_all(repo.join("refs")).unwrap();
        std::fs::create_dir_all(repo.join("snapshots/abc")).unwrap();
        std::fs::write(repo.join("refs/main"), "abc").unwrap();
        std::fs::write(repo.join("snapshots/abc/w.bin"), "").unwrap();
        // SAFETY: nextest runs each test in its own process, so no thread reads the
        // environment meanwhile. The endpoint is unreachable: a miss can't download.
        unsafe {
            std::env::set_var("HF_HOME", &home);
            std::env::set_var("HF_ENDPOINT", "http://127.0.0.1:9");
        }
        assert_eq!(super::model_cache(), home.join("hub"));
        assert_eq!(
            super::fetch("org/model", "w.bin").unwrap(),
            repo.join("snapshots/abc/w.bin")
        );
        let err = format!(
            "{:#}",
            super::fetch("org/model", "missing.bin").unwrap_err()
        );
        assert!(
            err.contains(&home.join("hub").display().to_string()),
            "{err}"
        );
        std::fs::remove_dir_all(&home).ok();
    }
}
