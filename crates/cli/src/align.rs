//! Spike (#62, docs/alignment-spike.md): word timing inside the spans between the resolver's
//! anchors, with a CTC aligner (wav2vec2-base-960h over ONNX Runtime) and, as the baseline,
//! whisper.cpp's DTW word times. Measures cost and accuracy; nothing here ships.

use anyhow::{Context, Result, anyhow};
use engine::WhisperCpp;
use ort::session::Session;
use ort::value::Tensor;
use std::time::{Duration, Instant};

use crate::{Ctx, fmt_ms, percentile};

const FRAME_MS: u64 = 20; // wav2vec2's stride: 320 samples at 16 kHz
const SAMPLES_PER_MS: usize = 16;
const BLANK: u8 = 0;
const WORD_SEP: u8 = 4;
/// wav2vec2-base-960h's letters, ids 5.. in order (its `vocab.json`).
const LETTERS: &str = "ETAONIHSRDLUMWCFGYPBVK'XJQZ";
/// Audio per whisper.cpp call: inside its 30 s window.
const WHISPER_MS: u64 = 28_000;
/// Audio on each side of an emission window that it sees but doesn't keep.
const CONTEXT_MS: u64 = 1_000;
/// A pause this long before voice makes an onset, the reference a sentence start is checked
/// against.
const ONSET_PAUSE_FRAMES: usize = 15;
/// Spans longer than this aren't aligned: the trellis grows with audio × text.
const MAX_SPAN_MS: u64 = 600_000;
/// Text faster than this per second of audio is a skip (the resolver's `skipped`).
const MAX_CHARS_PER_SEC: f64 = 25.0;

/// A word placed in the audio, ms on the book's timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// Mean log-probability of its letters over their frames: low where the audio didn't say it.
    pub score: f32,
    /// First word of a sentence in the book.
    pub sentence: bool,
}

pub struct Ctc {
    session: Session,
    window_ms: u64,
}

impl Ctc {
    pub fn load(quantized: bool, threads: usize, window_ms: u64) -> Result<Self> {
        let file = if quantized {
            "onnx/model_quantized.onnx"
        } else {
            "onnx/model.onnx"
        };
        let path = engine::fetch("Xenova/wav2vec2-base-960h", file)?;
        let env = ort::init().build().map_err(|e| anyhow!("{e}"))?;
        let session = Session::builder(&env)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(threads)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(&path)
            .map_err(|e| anyhow!("{e}"))
            .with_context(|| format!("loading {}", path.display()))?;
        Ok(Self { session, window_ms })
    }

    /// Log-probabilities per 20 ms frame over the 32 tokens, for 16 kHz mono `audio`. Runs
    /// in windows with context on both sides: attention grows with the square of the length.
    pub fn emissions(&mut self, audio: &[f32]) -> Result<Vec<[f32; 32]>> {
        let (win, ctx) = (
            self.window_ms as usize * SAMPLES_PER_MS,
            CONTEXT_MS as usize * SAMPLES_PER_MS,
        );
        let frames = audio.len() / (FRAME_MS as usize * SAMPLES_PER_MS);
        let mut out = Vec::with_capacity(frames);
        let mut at = 0;
        while at < audio.len() {
            let (from, to) = (at.saturating_sub(ctx), (at + win + ctx).min(audio.len()));
            let mut x = audio[from..to].to_vec();
            if x.len() < 400 {
                break; // shorter than one frame
            }
            let n = x.len() as f32;
            let mean = x.iter().sum::<f32>() / n;
            let sd = (x.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n + 1e-7).sqrt();
            x.iter_mut().for_each(|v| *v = (*v - mean) / sd);
            let len = x.len();
            let outputs = self
                .session
                .run(ort::inputs![
                    Tensor::from_array(([1usize, len], x)).map_err(|e| anyhow!("{e}"))?
                ])
                .map_err(|e| anyhow!("{e}"))?;
            let (_, logits) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| anyhow!("{e}"))?;
            let skip = (at - from) / (FRAME_MS as usize * SAMPLES_PER_MS);
            let keep = (to.min(at + win) - at) / (FRAME_MS as usize * SAMPLES_PER_MS);
            for f in logits.chunks_exact(32).skip(skip).take(keep) {
                let max = f.iter().copied().fold(f32::MIN, f32::max);
                let lse = max + f.iter().map(|v| (v - max).exp()).sum::<f32>().ln();
                out.push(std::array::from_fn(|i| f[i] - lse));
            }
            at += win;
        }
        out.truncate(frames);
        Ok(out)
    }
}

/// Token ids for normalized text: its letters, `|` between words. Chars outside the vocabulary
/// (digits are spelled out already; letters like "ø") are dropped. Also each token's char
/// index in `text`, `None` for a separator.
fn tokens(text: &[char]) -> (Vec<u8>, Vec<Option<usize>>) {
    let (mut ids, mut at) = (Vec::new(), Vec::new());
    for (i, c) in text.iter().enumerate() {
        if *c == ' ' {
            if ids.last().is_some_and(|&t| t != WORD_SEP) {
                ids.push(WORD_SEP);
                at.push(None);
            }
        } else if let Some(p) = LETTERS.find(c.to_ascii_uppercase()) {
            ids.push(5 + p as u8);
            at.push(Some(i));
        }
    }
    if ids.last() == Some(&WORD_SEP) {
        ids.pop();
        at.pop();
    }
    (ids, at)
}

/// CTC forced alignment (Viterbi): each token's first and last frame and its mean
/// log-probability. Audio may start and end with frames of no token (blank). `None` when
/// the tokens can't fit in the frames.
fn force_align(em: &[[f32; 32]], ids: &[u8]) -> Option<Vec<(usize, usize, f32)>> {
    // States: blank, t0, blank, t1, ..., blank.
    let s_len = 2 * ids.len() + 1;
    let label = |s: usize| if s % 2 == 0 { BLANK } else { ids[s / 2] };
    if ids.is_empty() || em.len() < ids.len() {
        return None;
    }
    let mut score = vec![f32::NEG_INFINITY; s_len];
    score[0] = em[0][BLANK as usize];
    score[1] = em[0][label(1) as usize];
    let mut back = vec![0u8; em.len() * s_len]; // how many states back each step came from
    let mut next = vec![f32::NEG_INFINITY; s_len];
    for (t, e) in em.iter().enumerate().skip(1) {
        for s in 0..s_len {
            let l = label(s);
            let mut best = (score[s], 0u8);
            if s >= 1 && score[s - 1] > best.0 {
                best = (score[s - 1], 1);
            }
            if s >= 2 && l != BLANK && l != label(s - 2) && score[s - 2] > best.0 {
                best = (score[s - 2], 2);
            }
            next[s] = best.0 + e[l as usize];
            back[t * s_len + s] = best.1;
        }
        std::mem::swap(&mut score, &mut next);
    }
    let mut s = if score[s_len - 1] >= score[s_len - 2] {
        s_len - 1
    } else {
        s_len - 2
    };
    if score[s] == f32::NEG_INFINITY {
        return None;
    }
    let mut spans = vec![(usize::MAX, 0, 0.0f32); ids.len()];
    for t in (0..em.len()).rev() {
        if s % 2 == 1 {
            let k = s / 2;
            let sp = &mut spans[k];
            sp.0 = t;
            if sp.1 == 0 {
                sp.1 = t;
            }
            sp.2 += em[t][ids[k] as usize];
        }
        s -= back[t * s_len + s] as usize;
    }
    Some(
        spans
            .into_iter()
            .map(|(a, b, sum)| (a, b, sum / (b - a + 1) as f32))
            .collect(),
    )
}

/// Words of normalized `text` placed in `em`, which starts at `start_ms`; `sentence(i)` says
/// whether the word at char `i` starts a sentence.
fn place_words(
    em: &[[f32; 32]],
    text: &[char],
    start_ms: u64,
    sentence: impl Fn(usize) -> bool,
) -> Option<Vec<Word>> {
    let (ids, at) = tokens(text);
    let spans = force_align(em, &ids)?;
    let mut words: Vec<Word> = Vec::new();
    let mut fresh = true;
    let mut letters = 0;
    for (k, &(a, b, score)) in spans.iter().enumerate() {
        let Some(i) = at[k] else {
            fresh = true;
            continue;
        };
        let (s, e) = (
            start_ms + a as u64 * FRAME_MS,
            start_ms + (b as u64 + 1) * FRAME_MS,
        );
        if fresh {
            words.push(Word {
                text: String::new(),
                start_ms: s,
                end_ms: e,
                score: 0.0,
                sentence: sentence(i),
            });
            fresh = false;
            letters = 0;
        }
        let w = words.last_mut().expect("pushed above");
        w.text.push(text[i]);
        w.end_ms = e;
        letters += 1;
        w.score += (score - w.score) / letters as f32;
    }
    Some(words)
}

/// CPU time this process has used, every thread's: the aligner's cost, whatever else is
/// running on the machine.
fn cpu_time() -> Duration {
    // SAFETY: getrusage only writes the struct it's given.
    let ru = unsafe {
        let mut ru = std::mem::zeroed::<libc::rusage>();
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
        ru
    };
    let tv = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
    tv(ru.ru_utime) + tv(ru.ru_stime)
}

/// Starts of voice after a pause of `ONSET_PAUSE_FRAMES` or more, ms from the audio's start.
fn onsets(audio: &[f32]) -> Vec<u64> {
    let voiced = audio::voiced_frames(audio);
    (ONSET_PAUSE_FRAMES..voiced.len())
        .filter(|&f| voiced[f] && voiced[f - ONSET_PAUSE_FRAMES..f].iter().all(|v| !v))
        .map(|f| f as u64 * FRAME_MS)
        .collect()
}

/// Pairs of indexes of equal words in `a` and `b`, in order (longest common subsequence).
fn match_words(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let mut len = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            len[i][j] = if a[i] == b[j] {
                len[i + 1][j + 1] + 1
            } else {
                len[i + 1][j].max(len[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if len[i + 1][j] >= len[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn nearest(sorted: &[u64], t: u64) -> u64 {
    let i = sorted.partition_point(|&x| x < t);
    [i.checked_sub(1), Some(i)]
        .into_iter()
        .flatten()
        .filter_map(|i| sorted.get(i))
        .map(|&x| x.abs_diff(t))
        .min()
        .unwrap_or(u64::MAX)
}

/// Errors in ms, summarized: p50, p90 and the share within 100 and 250 ms.
fn summary(label: &str, mut ms: Vec<u64>) -> serde_json::Value {
    ms.sort_unstable();
    let s: Vec<f64> = ms.iter().map(|&m| m as f64).collect();
    let within =
        |lim: u64| 100.0 * ms.iter().filter(|&&m| m <= lim).count() as f64 / ms.len().max(1) as f64;
    let (p50, p90) = (percentile(&s, 0.5), percentile(&s, 0.9));
    println!(
        "  {label:<38} n={:>5}  p50 {p50:>5.0} ms  p90 {p90:>6.0} ms  ≤100 ms {:>3.0}%  ≤250 ms {:>3.0}%",
        ms.len(),
        within(100),
        within(250)
    );
    serde_json::json!({ "n": ms.len(), "p50_ms": p50, "p90_ms": p90, "within_100ms_pct": within(100), "within_250ms_pct": within(250) })
}

#[derive(Default)]
struct Tally {
    spans: usize,
    audio_ms: u64,
    skipped_notes: usize,
    skipped_fast: usize,
    skipped_long: usize,
    failed: usize,
    emissions: Duration,
    emissions_cpu: Duration,
    viterbi: Duration,
    whisper: Duration,
    whisper_cpu: Duration,
    ctc_sentence: Vec<u64>,
    both_sentence: (Vec<u64>, Vec<u64>),
    agreement: Vec<u64>,
    ctc_words: usize,
    whisper_words: usize,
    matched: usize,
    low_score: usize,
}

/// Aligns the spans between consecutive anchors inside `n` 10-minute stretches (as
/// `--dense` picks them) plus the opening, with both aligners, and reports.
#[allow(clippy::too_many_arguments)]
pub fn run(
    ctx: &Ctx,
    res: &resolver::Resolution,
    samples: &[resolver::Sample],
    ctc: &mut Ctc,
    whisper: &mut WhisperCpp,
    n: usize,
    low_score: f32,
) -> Result<serde_json::Value> {
    const STRETCH_MS: u64 = 600_000;
    let total = ctx.tl.total_ms();
    let book = &ctx.book;
    let text: Vec<char> = book
        .book
        .blocks
        .iter()
        .flat_map(|b| b.norm.chars().chain([' ']))
        .collect();
    let starts = book.index.block_starts();
    // A word at char `i` starts a sentence when the source text between it and the char
    // before ends one, or it starts a block.
    let sentence = |i: usize| {
        let b = book.index.block_at(i as u32);
        let local = i - starts[b] as usize;
        let blk = &book.book.blocks[b];
        local == 0
            || blk.text[blk.norm_map[local - 1] as usize..blk.norm_map[local] as usize]
                .contains(['.', '!', '?'])
    };
    let mut t = Tally::default();
    let windows = resolver::spread(0, total, n)
        .into_iter()
        .map(|c| c.saturating_sub(STRETCH_MS / 2))
        .chain([0]);
    for from in windows {
        let to = from + STRETCH_MS;
        // The anchors' index offsets: the resolver's are narrated.
        let anchors: Vec<(u64, u32)> = res
            .anchors
            .iter()
            .filter(|a| (from..to).contains(&a.0))
            .filter_map(|&(time, _)| {
                Some((time, samples.iter().find(|s| s.time_ms == time)?.offset?))
            })
            .collect();
        println!(
            "\nstretch {}..{}: {} anchors",
            fmt_ms(from),
            fmt_ms(to),
            anchors.len()
        );
        for pair in anchors.windows(2) {
            let ((t0, o0), (t1, o1)) = (pair[0], pair[1]);
            let (dur, chars) = (t1.saturating_sub(t0), o1.saturating_sub(o0));
            // Reordered text inside: a note read at its reference.
            if book.narration.offset(o1) - book.narration.offset(o0) != chars {
                t.skipped_notes += 1;
                continue;
            }
            if dur > MAX_SPAN_MS {
                t.skipped_long += 1;
                continue;
            }
            if f64::from(chars) / (dur as f64 / 1000.0) > MAX_CHARS_PER_SEC {
                t.skipped_fast += 1;
                continue;
            }
            let audio = ctx.tl.decode(t0, dur)?;
            let (clock, cpu) = (Instant::now(), cpu_time());
            let em = ctc.emissions(&audio)?;
            t.emissions += clock.elapsed();
            t.emissions_cpu += cpu_time() - cpu;
            let clock = Instant::now();
            let span = &text[o0 as usize..o1 as usize];
            let ctc_words = place_words(&em, span, t0, |i| sentence(o0 as usize + i));
            t.viterbi += clock.elapsed();
            let Some(ctc_words) = ctc_words else {
                t.failed += 1;
                continue;
            };
            let (clock, cpu) = (Instant::now(), cpu_time());
            let mut wh_words = Vec::new();
            for (k, piece) in audio
                .chunks(WHISPER_MS as usize * SAMPLES_PER_MS)
                .enumerate()
            {
                let at = t0 + k as u64 * WHISPER_MS;
                for w in whisper.words(piece)? {
                    // A number heard as digits is several words normalized.
                    for (k, part) in text::normalize(&w.text).0.split(' ').enumerate() {
                        if !part.is_empty() {
                            wh_words
                                .push((part.to_string(), at + u64::from(w.start_ms) + k as u64));
                        }
                    }
                }
            }
            t.whisper += clock.elapsed();
            t.whisper_cpu += cpu_time() - cpu;
            t.spans += 1;
            t.audio_ms += dur;
            let on: Vec<u64> = onsets(&audio).into_iter().map(|o| o + t0).collect();
            let a: Vec<String> = ctc_words.iter().map(|w| w.text.clone()).collect();
            let b: Vec<String> = wh_words.iter().map(|w| w.0.clone()).collect();
            let pairs = match_words(&a, &b);
            t.ctc_words += a.len();
            t.whisper_words += b.len();
            t.matched += pairs.len();
            t.low_score += ctc_words.iter().filter(|w| w.score < low_score).count();
            for w in ctc_words.iter().filter(|w| w.sentence) {
                t.ctc_sentence.push(nearest(&on, w.start_ms));
            }
            for &(i, j) in &pairs {
                let (c, w) = (ctc_words[i].start_ms, wh_words[j].1);
                t.agreement.push(c.abs_diff(w));
                if ctc_words[i].sentence {
                    t.both_sentence.0.push(nearest(&on, c));
                    t.both_sentence.1.push(nearest(&on, w));
                }
            }
            if ctx.verbose {
                for (i, w) in ctc_words.iter().enumerate().filter(|(_, w)| w.sentence) {
                    let heard = pairs.iter().find(|p| p.0 == i).map_or("-".into(), |p| {
                        format!("{:+}", wh_words[p.1].1 as i64 - w.start_ms as i64)
                    });
                    println!(
                        "  {} {:>5} ms from onset, whisper {heard} ms, score {:.2}: {}",
                        fmt_ms(w.start_ms),
                        nearest(&on, w.start_ms),
                        w.score,
                        w.text
                    );
                }
            }
        }
    }
    let hours = t.audio_ms as f64 / 3.6e6;
    let per_hour = |d: Duration| d.as_secs_f64() / hours.max(1e-9);
    println!(
        "\naligned {} spans, {} of audio; skipped {} with a note read at its reference, {} too fast (a skip), {} over {} min; {} failed",
        t.spans,
        fmt_ms(t.audio_ms),
        t.skipped_notes,
        t.skipped_fast,
        t.skipped_long,
        MAX_SPAN_MS / 60_000,
        t.failed
    );
    println!(
        "cost per audio hour: CTC emissions {:.1} s wall, {:.1} s CPU; Viterbi {:.1} s; whisper.cpp words {:.1} s wall, {:.1} s CPU",
        per_hour(t.emissions),
        per_hour(t.emissions_cpu),
        per_hour(t.viterbi),
        per_hour(t.whisper),
        per_hour(t.whisper_cpu)
    );
    println!(
        "words: CTC {}, whisper {}, matched {} ({:.0}% of CTC's); CTC words scoring under {low_score}: {:.1}%",
        t.ctc_words,
        t.whisper_words,
        t.matched,
        100.0 * t.matched as f64 / t.ctc_words.max(1) as f64,
        100.0 * t.low_score as f64 / t.ctc_words.max(1) as f64
    );
    println!("sentence start to the nearest voice onset (≥300 ms pause before it):");
    let ctc_all = summary("CTC, every sentence", t.ctc_sentence);
    let ctc_both = summary("CTC, sentences whisper also heard", t.both_sentence.0);
    let wh_both = summary("whisper, same sentences", t.both_sentence.1);
    println!("word start, CTC vs whisper:");
    let agree = summary("every matched word", t.agreement);
    Ok(serde_json::json!({
        "spans": t.spans, "audio_ms": t.audio_ms,
        "skipped": { "notes": t.skipped_notes, "fast": t.skipped_fast, "long": t.skipped_long, "failed": t.failed },
        "cost_s_per_audio_hour": {
            "ctc_emissions_wall": per_hour(t.emissions), "ctc_emissions_cpu": per_hour(t.emissions_cpu),
            "viterbi": per_hour(t.viterbi),
            "whisper_words_wall": per_hour(t.whisper), "whisper_words_cpu": per_hour(t.whisper_cpu),
        },
        "words": { "ctc": t.ctc_words, "whisper": t.whisper_words, "matched": t.matched, "low_score": t.low_score },
        "sentence_to_onset": { "ctc_all": ctc_all, "ctc_both": ctc_both, "whisper_both": wh_both },
        "ctc_vs_whisper": agree,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Emissions that say `ids` at the given frames and blank elsewhere.
    fn emissions(len: usize, said: &[(usize, u8)]) -> Vec<[f32; 32]> {
        let mut em = vec![[-10.0f32; 32]; len];
        for f in em.iter_mut() {
            f[BLANK as usize] = -0.01;
        }
        for &(t, id) in said {
            em[t] = [-10.0; 32];
            em[t][id as usize] = -0.01;
        }
        em
    }

    #[test]
    fn places_words_where_the_audio_says_them() {
        let text: Vec<char> = "a bb".chars().collect();
        let (ids, at) = tokens(&text);
        let (a, b) = (
            5 + LETTERS.find('A').unwrap() as u8,
            5 + LETTERS.find('B').unwrap() as u8,
        );
        assert_eq!(ids, [a, WORD_SEP, b, b]);
        assert_eq!(at, [Some(0), None, Some(2), Some(3)]);
        // "a" at frame 10; the separator at 12; "b" twice, a blank between, at 30 and 32.
        let em = emissions(50, &[(10, a), (12, WORD_SEP), (30, b), (32, b)]);
        let words = place_words(&em, &text, 1_000, |i| i == 0).unwrap();
        let got: Vec<_> = words
            .iter()
            .map(|w| (w.text.as_str(), w.start_ms, w.end_ms, w.sentence))
            .collect();
        assert_eq!(
            got,
            [("a", 1_200, 1_220, true), ("bb", 1_600, 1_660, false)]
        );
        assert!(words.iter().all(|w| w.score > -0.1));
        assert_eq!(
            force_align(&em[..2], &ids),
            None,
            "four tokens can't fit in two frames"
        );
        let bb = emissions(2, &[(0, b), (1, b)]);
        assert_eq!(
            force_align(&bb, &[b, b]),
            None,
            "a repeated letter needs a blank between"
        );
    }

    #[test]
    fn matches_words_in_order() {
        let w = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(
            match_words(&w("a b c d"), &w("a x c d")),
            [(0, 0), (2, 2), (3, 3)]
        );
        assert_eq!(nearest(&[100, 500, 900], 620), 120);
    }
}
