//! Speech-to-text behind one trait. Backends are cargo features; pick one at runtime by name.

use anyhow::{Result, bail};

#[cfg(feature = "candle-whisper")]
mod candle_whisper;
#[cfg(feature = "whisper-cpp")]
mod whisper_cpp;
#[cfg(feature = "whisper-cpp")]
pub use whisper_cpp::WhisperCpp;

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
///
/// One at a time in the process: hf-hub waits only ~5 s for another download's lock, so a
/// worker starting while another downloads the model would fail. Here it waits, then finds
/// the model in the cache.
#[cfg(any(feature = "candle-whisper", feature = "whisper-cpp"))]
pub fn fetch(repo: &str, file: &str) -> Result<std::path::PathBuf> {
    use anyhow::Context;
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    hf_hub::api::sync::ApiBuilder::from_env()
        .with_retries(3)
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

    /// Workers that start together all fetch the model at once. hf-hub gives up on another
    /// download's lock after ~5 s; a download that takes longer must not fail the others.
    #[test]
    fn fetches_at_once_wait_for_the_download() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for conn in server.incoming() {
                std::thread::spawn(move || {
                    let mut conn = conn.unwrap();
                    let mut probe = false;
                    for line in BufReader::new(&conn).lines() {
                        let line = line.unwrap().to_lowercase();
                        probe |= line == "range: bytes=0-0";
                        if line.is_empty() {
                            break;
                        }
                    }
                    let body = if probe {
                        "w"
                    } else {
                        // The file itself, slower than hf-hub waits for its lock.
                        std::thread::sleep(std::time::Duration::from_secs(7));
                        "wxyz"
                    };
                    write!(
                        conn,
                        "HTTP/1.1 206 Partial Content\r\netag: \"e1\"\r\nx-repo-commit: c1\r\n\
                         content-range: bytes 0-{}/4\r\ncontent-length: {}\r\n\
                         connection: close\r\n\r\n{body}",
                        body.len() - 1,
                        body.len()
                    )
                    .unwrap();
                });
            }
        });
        let home = std::env::temp_dir().join(format!("earmark-hf-race-{}", std::process::id()));
        // SAFETY: as above; nextest runs each test in its own process.
        unsafe {
            std::env::set_var("HF_HOME", &home);
            std::env::set_var("HF_ENDPOINT", &endpoint);
        }
        let fetches: Vec<_> = (0..2)
            .map(|_| std::thread::spawn(|| super::fetch("org/model", "w.bin")))
            .collect();
        for f in fetches {
            let path = f.join().unwrap().unwrap();
            assert_eq!(std::fs::read_to_string(path).unwrap(), "wxyz");
        }
        std::fs::remove_dir_all(&home).ok();
    }
}
