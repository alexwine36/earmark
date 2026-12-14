//! Greedy Whisper decoding on Candle in timestamp mode (like whisper.cpp), with the
//! timestamp rules from openai/whisper's `ApplyTimestampRules`.

use crate::{Engine, Segment};
use anyhow::{Context, Result};
use candle_core::{Device, IndexOp, Tensor};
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
    /// First timestamp token (`<|0.00|>`); every later id is a timestamp, 20 ms apart.
    ts_begin: u32,
    always_suppressed: Vec<u32>,
}

impl CandleWhisper {
    pub fn load(model: &str, language: &str) -> Result<Self> {
        let repo = format!("openai/whisper-{model}");
        let get = |f: &str| crate::fetch(&repo, f);
        let config = get("config.json")?;
        let reading = || format!("reading {}", config.display());
        let config: Config = serde_json::from_slice(&std::fs::read(&config).with_context(reading)?)
            .with_context(reading)?;
        let tokenizer = get("tokenizer.json")?;
        let tokenizer = Tokenizer::from_file(&tokenizer)
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("reading {}", tokenizer.display()))?;
        let weights = get("model.safetensors")?;

        #[cfg(feature = "candle-metal")]
        let device = Device::new_metal(0)?;
        #[cfg(not(feature = "candle-metal"))]
        let device = Device::Cpu;

        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[&weights], m::DTYPE, &device) }
            .with_context(|| format!("reading {}", weights.display()))?;
        let tok = |t: &str| {
            tokenizer
                .token_to_id(t)
                .with_context(|| format!("no token {t}"))
        };
        let eot = tok(m::EOT_TOKEN)?;
        let ts_begin = tok(m::NO_TIMESTAMPS_TOKEN)? + 1;
        let mut prompt = vec![tok(m::SOT_TOKEN)?];
        // English-only models were trained with a bare <|startoftranscript|>; adding a
        // task token makes base.en and up stop after a few words.
        // Same rule as openai/whisper: multilingual vocabularies have 51865+ tokens.
        if config.vocab_size >= 51865 {
            prompt.extend([tok(&format!("<|{language}|>"))?, tok(m::TRANSCRIBE_TOKEN)?]);
        }
        // Specials between EOT and the timestamps (sot, languages, tasks) never belong in output.
        let mut always_suppressed: Vec<u32> = (eot + 1..ts_begin).collect();
        always_suppressed.extend(&config.suppress_tokens);
        let mel_filters = mel_filters(config.num_mel_bins);
        Ok(Self {
            name: format!("candle-whisper/{model}"),
            model: Whisper::load(&vb, config)?,
            tokenizer,
            device,
            mel_filters,
            prompt,
            eot,
            ts_begin,
            always_suppressed,
        })
    }

    /// Mask logits so the stream stays `<|t0|> text <|t1|><|t1|> text <|t2|> ... EOT`.
    fn apply_rules(&self, logits: &mut [f32], generated: &[u32]) {
        let (eot, ts) = (self.eot as usize, self.ts_begin as usize);
        let is_ts = |t: &u32| *t >= self.ts_begin;
        let ninf = |r: &mut [f32]| r.iter_mut().for_each(|l| *l = f32::NEG_INFINITY);
        for &i in &self.always_suppressed {
            if let Some(l) = logits.get_mut(i as usize) {
                *l = f32::NEG_INFINITY;
            }
        }
        let n = generated.len();
        if n == 0 {
            // Start with a timestamp no later than 1 s.
            let end = logits.len();
            ninf(&mut logits[..ts]);
            ninf(&mut logits[(ts + 51).min(end)..]);
            return;
        }
        let last_ts = is_ts(&generated[n - 1]);
        let pen_ts = n < 2 || is_ts(&generated[n - 2]);
        if last_ts && pen_ts {
            ninf(&mut logits[ts..]);
        } else if last_ts {
            ninf(&mut logits[..eot]);
        }
        if let Some(&t) = generated.iter().rev().find(|t| is_ts(t)) {
            ninf(&mut logits[ts..t as usize]); // timestamps never go backwards
        }
        // If timestamps as a group beat every single text token, a timestamp comes next.
        let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let p = |l: f32| (l - max).exp();
        let ts_mass: f32 = logits[ts..].iter().map(|&l| p(l)).sum();
        let text_max = logits[..ts]
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        if ts_mass > p(text_max) {
            ninf(&mut logits[..ts]);
        }
    }

    fn decode(&self, tokens: &[u32]) -> Result<String> {
        self.tokenizer
            .decode(tokens, true)
            .map_err(anyhow::Error::msg)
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
            let mut logits: Vec<f32> = self
                .model
                .decoder
                .final_linear(&ys.i((..1, seq_len - 1..))?)?
                .i(0)?
                .i(0)?
                .to_vec1()?;
            self.apply_rules(&mut logits, &tokens[self.prompt.len()..]);
            let next = (0..logits.len())
                .max_by(|&a, &b| logits[a].total_cmp(&logits[b]))
                .unwrap_or(self.eot as usize) as u32;
            if next == self.eot {
                break;
            }
            tokens.push(next);
        }
        // Split into segments at timestamp tokens.
        let ms = |t: u32| (t - self.ts_begin) * 20;
        let mut segs = Vec::new();
        let (mut start, mut text) = (0, Vec::new());
        let mut flush = |text: &mut Vec<u32>, start_ms, end_ms| -> Result<()> {
            if !text.is_empty() {
                segs.push(Segment {
                    start_ms,
                    end_ms,
                    text: self.decode(text)?,
                    confidence: None,
                });
                text.clear();
            }
            Ok(())
        };
        for &t in &tokens[self.prompt.len()..] {
            if t < self.ts_begin {
                text.push(t);
                continue;
            }
            flush(&mut text, start, ms(t))?;
            start = ms(t);
        }
        flush(
            &mut text,
            start,
            (audio_in.len() * 1000 / m::SAMPLE_RATE) as u32,
        )?;
        Ok(segs)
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
