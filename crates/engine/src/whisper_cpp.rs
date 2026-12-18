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
    /// Token ids from here up are special (timestamps, end of text): not words.
    first_special: i32,
}

impl WhisperCpp {
    pub fn load(model: &str, language: &str) -> Result<Self> {
        let path = crate::fetch("ggerganov/whisper.cpp", &format!("ggml-{model}.bin"))?;
        whisper_rs::install_logging_hooks(); // silences whisper.cpp's stderr chatter
        // The CPU features this build uses (AVX2, AVX512...): checks the Docker build flags.
        eprintln!("whisper.cpp: {}", whisper_rs::print_system_info());
        let ctx = WhisperContext::new_with_params(
            path.to_str().context("non-utf8 model path")?,
            WhisperContextParameters::default(),
        )
        .with_context(|| format!("loading {}", path.display()))?;
        let english_only = !ctx.is_multilingual();
        Ok(Self {
            name: format!("whisper-cpp/{model}"),
            first_special: ctx.token_eot(),
            state: ctx.create_state()?,
            english_only,
            language: language.into(),
        })
    }

    fn run(&mut self, audio: &[f32], token_timestamps: bool) -> Result<()> {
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
        p.set_token_timestamps(token_timestamps);
        self.state.full(p, audio)?;
        Ok(())
    }

    /// Each word heard, from whisper.cpp's token timestamps (its `-ml 1` word times). Not
    /// its DTW times: those abort on a segment of fewer tokens than their median filter.
    pub fn words(&mut self, audio: &[f32]) -> Result<Vec<Segment>> {
        self.run(audio, true)?;
        let mut words: Vec<Segment> = Vec::new();
        for s in self.state.as_iter() {
            for i in 0..s.n_tokens() {
                let Some(tok) = s.get_token(i) else { continue };
                let data = tok.token_data();
                if data.id >= self.first_special {
                    continue;
                }
                let text = tok
                    .to_str_lossy()
                    .map(|t| t.into_owned())
                    .unwrap_or_default();
                let (t0, t1) = (ms(data.t0), ms(data.t1));
                // A token starting with a space starts a word; the rest continue it.
                match words.last_mut() {
                    Some(w) if !text.starts_with(' ') => {
                        w.text += &text;
                        w.end_ms = t1;
                    }
                    _ => {
                        words.push(Segment {
                            start_ms: t0,
                            end_ms: t1,
                            text,
                            confidence: Some(tok.token_probability()),
                        });
                    }
                }
            }
        }
        Ok(words)
    }
}

impl Engine for WhisperCpp {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(&mut self, audio: &[f32]) -> Result<Vec<Segment>> {
        self.run(audio, false)?;
        Ok(self
            .state
            .as_iter()
            .map(|s| Segment {
                start_ms: ms(s.start_timestamp()),
                end_ms: ms(s.end_timestamp()),
                text: s.to_str_lossy().map(|t| t.into_owned()).unwrap_or_default(),
                confidence: None,
            })
            .collect())
    }
}

/// whisper.cpp timestamps are in 10 ms units.
fn ms(t: i64) -> u32 {
    (t.max(0) * 10) as u32
}
