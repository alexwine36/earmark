use crate::{Engine, Segment};
use anyhow::{Context, Result};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState,
};

pub struct WhisperCpp {
    name: String,
    state: WhisperState,
    english_only: bool,
    language: String,
}

impl WhisperCpp {
    pub fn load(model: &str, language: &str) -> Result<Self> {
        let path = hf_hub::api::sync::Api::new()?
            .model("ggerganov/whisper.cpp".into())
            .get(&format!("ggml-{model}.bin"))
            .with_context(|| format!("downloading ggml-{model}.bin"))?;
        whisper_rs::install_logging_hooks(); // silences whisper.cpp's stderr chatter
        // The CPU features this build uses (AVX2, AVX512...): checks the Docker build flags.
        eprintln!("whisper.cpp: {}", whisper_rs::print_system_info());
        let ctx = WhisperContext::new_with_params(
            path.to_str().context("non-utf8 model path")?,
            WhisperContextParameters::default(),
        )?;
        let english_only = !ctx.is_multilingual();
        Ok(Self {
            name: format!("whisper-cpp/{model}"),
            state: ctx.create_state()?,
            english_only,
            language: language.into(),
        })
    }
}

impl Engine for WhisperCpp {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(&mut self, audio: &[f32]) -> Result<Vec<Segment>> {
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        if !self.english_only {
            p.set_language(Some(&self.language));
        }
        p.set_n_threads(std::thread::available_parallelism().map_or(4, |n| n.get()) as i32);
        p.set_no_context(true);
        p.set_suppress_nst(true); // no "[BLANK_AUDIO]" style tags in the text
        p.set_single_segment(false);
        p.set_print_special(false);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        self.state.full(p, audio)?;
        Ok(self
            .state
            .as_iter()
            .map(|s| Segment {
                // whisper.cpp timestamps are in 10 ms units
                start_ms: (s.start_timestamp().max(0) * 10) as u32,
                end_ms: (s.end_timestamp().max(0) * 10) as u32,
                text: s.to_str_lossy().map(|t| t.into_owned()).unwrap_or_default(),
                confidence: None,
            })
            .collect())
    }
}
