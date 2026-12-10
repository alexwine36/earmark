//! Greedy, no-timestamps Whisper decoding on Candle. One segment per call is enough for
//! block-level anchors; the chunk's own start time places it on the timeline.

use crate::{Engine, Segment};
use anyhow::{Context, Result};
use candle_core::{D, Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::whisper::{self as m, Config, audio, model::Whisper};
use tokenizers::Tokenizer;

pub struct CandleWhisper {
    name: String,
    model: Whisper,
    tokenizer: Tokenizer,
    device: Device,
    mel_filters: Vec<f32>,
    prompt: Vec<u32>,
    eot: u32,
    suppress: Tensor,
}

impl CandleWhisper {
    pub fn load(model: &str) -> Result<Self> {
        let repo = hf_hub::api::sync::Api::new()?.model(format!("openai/whisper-{model}"));
        let get = |f: &str| {
            repo.get(f)
                .with_context(|| format!("downloading {model}/{f}"))
        };
        let config: Config = serde_json::from_slice(&std::fs::read(get("config.json")?)?)?;
        let tokenizer = Tokenizer::from_file(get("tokenizer.json")?).map_err(anyhow::Error::msg)?;
        let weights = get("model.safetensors")?;

        #[cfg(feature = "candle-metal")]
        let device = Device::new_metal(0)?;
        #[cfg(not(feature = "candle-metal"))]
        let device = Device::Cpu;

        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[weights], m::DTYPE, &device)? };
        let tok = |t: &str| {
            tokenizer
                .token_to_id(t)
                .with_context(|| format!("no token {t}"))
        };
        let eot = tok(m::EOT_TOKEN)?;
        let mut prompt = vec![tok(m::SOT_TOKEN)?];
        if !model.ends_with(".en") {
            prompt.push(tok("<|en|>")?);
        }
        prompt.extend([tok(m::TRANSCRIBE_TOKEN)?, tok(m::NO_TIMESTAMPS_TOKEN)?]);

        // Every special token sorts after EOT; suppress them and the config's list.
        let suppress: Vec<f32> = (0..config.vocab_size as u32)
            .map(|i| {
                if i > eot || config.suppress_tokens.contains(&i) {
                    f32::NEG_INFINITY
                } else {
                    0.0
                }
            })
            .collect();
        let suppress = Tensor::new(suppress.as_slice(), &device)?;
        let mel_filters = mel_filters(config.num_mel_bins);
        Ok(Self {
            name: format!("candle-whisper/{model}"),
            model: Whisper::load(&vb, config)?,
            tokenizer,
            device,
            mel_filters,
            prompt,
            eot,
            suppress,
        })
    }
}

impl Engine for CandleWhisper {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(&mut self, audio_in: &[f32]) -> Result<Vec<Segment>> {
        let cfg = &self.model.config;
        let n_mels = cfg.num_mel_bins;
        let mel = audio::pcm_to_mel(cfg, audio_in, &self.mel_filters);
        let frames = mel.len() / n_mels;
        let mel = Tensor::from_vec(mel, (1, n_mels, frames), &self.device)?.narrow(
            2,
            0,
            m::N_FRAMES.min(frames),
        )?;
        let features = self.model.encoder.forward(&mel, true)?;
        let max_len = cfg.max_target_positions / 2;
        let mut tokens = self.prompt.clone();
        for i in 0..max_len {
            let t = Tensor::new(tokens.as_slice(), &self.device)?.unsqueeze(0)?;
            let ys = self.model.decoder.forward(&t, &features, i == 0)?;
            let (_, seq_len, _) = ys.dims3()?;
            let logits = self
                .model
                .decoder
                .final_linear(&ys.i((..1, seq_len - 1..))?)?
                .i(0)?
                .i(0)?
                .broadcast_add(&self.suppress)?;
            let next = logits.argmax(D::Minus1)?.to_scalar::<u32>()?;
            if next == self.eot {
                break;
            }
            tokens.push(next);
        }
        let text = self
            .tokenizer
            .decode(&tokens[self.prompt.len()..], true)
            .map_err(anyhow::Error::msg)?;
        let end_ms = (audio_in.len() * 1000 / m::SAMPLE_RATE) as u32;
        Ok(vec![Segment {
            start_ms: 0,
            end_ms,
            text,
            confidence: None,
        }])
    }
}

/// Slaney-style mel filterbank, identical to `librosa.filters.mel(sr=16000, n_fft=400)`
/// which is what Whisper was trained with. Row-major `[n_mels][201]`.
fn mel_filters(n_mels: usize) -> Vec<f32> {
    let n_freq = m::N_FFT / 2 + 1;
    let sr = m::SAMPLE_RATE as f64;
    let (f_sp, min_log_hz, min_log_mel, logstep) = (200.0 / 3.0, 1000.0, 15.0, 6.4f64.ln() / 27.0);
    let hz_to_mel = |f: f64| {
        if f < min_log_hz {
            f / f_sp
        } else {
            min_log_mel + (f / min_log_hz).ln() / logstep
        }
    };
    let mel_to_hz = |mm: f64| {
        if mm < min_log_mel {
            mm * f_sp
        } else {
            min_log_hz * ((mm - min_log_mel) * logstep).exp()
        }
    };
    let top = hz_to_mel(sr / 2.0);
    let hz: Vec<f64> = (0..n_mels + 2)
        .map(|i| mel_to_hz(top * i as f64 / (n_mels + 1) as f64))
        .collect();
    let mut out = vec![0f32; n_mels * n_freq];
    for i in 0..n_mels {
        let enorm = 2.0 / (hz[i + 2] - hz[i]);
        for j in 0..n_freq {
            let f = sr / 2.0 * j as f64 / (n_freq - 1) as f64;
            let lower = (f - hz[i]) / (hz[i + 1] - hz[i]);
            let upper = (hz[i + 2] - f) / (hz[i + 2] - hz[i + 1]);
            out[i * n_freq + j] = (lower.min(upper).max(0.0) * enorm) as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn mel_filters_spot_value() {
        // Row 1 spans 37.24..111.72 Hz peaking at 74.48; bin 1 is 40 Hz (worked by hand
        // from the Slaney formulas): (40 - 37.24) / 37.24 * 2 / (111.72 - 37.24).
        let f = super::mel_filters(80);
        assert!((f[201 + 1] - 0.001_991).abs() < 2e-5, "{}", f[202]);
        assert_eq!(f[0], 0.0);
    }
}
