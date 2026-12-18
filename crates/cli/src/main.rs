use anyhow::{Result, bail};
use audio::Timeline;
use clap::{Args, Parser, Subcommand};
use engine::Engine;
use index::Index;
use pipeline::{CachedBook, ChunkResult, Narration, Outcome};
use resolver::{BlockMap, Params, Policy, Progress, Resolution, Sample, State};
use serde::Serialize;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[cfg(feature = "align")]
mod align;

#[derive(Parser)]
#[command(
    name = "earmark",
    about = "Sync an ebook with its audiobook at block level"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Build the block ↔ time map, validate it, and write it as JSON.
    Sync {
        #[command(flatten)]
        common: Common,
        #[arg(long, default_value = "candle-whisper")]
        engine: String,
        /// Seconds between first-pass samples.
        #[arg(long, default_value_t = 120)]
        spacing_secs: u64,
        /// Max chunks to transcribe in total (first pass + refinement).
        #[arg(long, default_value_t = 1000)]
        budget: usize,
        /// Random held-out checks after syncing.
        #[arg(long, default_value_t = 20)]
        validate: usize,
        /// Continuous 10-minute stretches to transcribe in full after syncing, checking the
        /// map's time for every Whisper segment in them (`--dense` alone: 3), plus the
        /// opening 10 minutes, reported on their own.
        #[arg(long, default_value_t = 0, num_args = 0..=1, default_missing_value = "3")]
        dense: usize,
        /// Once synced, run the server's dense pass (`DENSE_PASS`) until the audio is
        /// covered, as a book that's been ready long enough has it.
        #[arg(long)]
        dense_pass: bool,
        #[arg(long, default_value = "block-map.json")]
        out: PathBuf,
    },
    /// Spike (#62): sync, then time words between anchors with a CTC aligner and with
    /// whisper.cpp's token timestamps, and compare them (docs/alignment-spike.md).
    #[cfg(feature = "align")]
    Align {
        #[command(flatten)]
        common: Common,
        /// 10-minute stretches to align, as `sync --dense` picks them, plus the opening.
        #[arg(long, default_value_t = 3)]
        stretches: usize,
        /// The int8 model instead of fp32.
        #[arg(long)]
        quantized: bool,
        /// ONNX Runtime threads (0: all cores).
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Audio per aligner window, plus 1 s of context on each side. Longer costs memory,
        /// not time: 16 s needs ~2.1 GB at peak with whisper, 28 s ~3.3 GB.
        #[arg(long, default_value_t = 16)]
        window_secs: u64,
        /// A word whose letters average a lower log-probability counts as not heard.
        #[arg(long, default_value_t = -3.0, allow_hyphen_values = true)]
        low_score: f32,
        #[arg(long, default_value = "align.json")]
        out: PathBuf,
    },
    /// Run every compiled-in engine over the same chunks; report speed and match rate.
    Bench {
        #[command(flatten)]
        common: Common,
        #[arg(long, default_value_t = 30)]
        chunks: usize,
    },
}

#[derive(Args)]
struct Common {
    epub: PathBuf,
    #[arg(required = true)]
    audio: Vec<PathBuf>,
    /// Whisper model: tiny.en, base.en, small.en, large-v3-turbo, ...
    #[arg(long, default_value = "base.en")]
    model: String,
    #[arg(long, default_value_t = 10)]
    chunk_secs: u64,
    /// Print every transcript and its match.
    #[arg(long)]
    verbose: bool,
}

struct Ctx {
    book: CachedBook,
    tl: Timeline,
    params: Params,
    /// Its `chunk_ms` is the chunk length for every command.
    policy: Policy,
    verbose: bool,
}

/// Wall-clock per stage, printed at the end.
#[derive(Default)]
struct Clock(Vec<(&'static str, Duration)>);

impl Clock {
    fn time<T>(&mut self, stage: &'static str, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let r = f();
        self.add(stage, t.elapsed());
        r
    }
    fn add(&mut self, stage: &'static str, d: Duration) {
        match self.0.iter_mut().find(|(s, _)| *s == stage) {
            Some((_, total)) => *total += d,
            None => self.0.push((stage, d)),
        }
    }
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Sync {
            common,
            engine,
            spacing_secs,
            budget,
            validate,
            dense,
            dense_pass,
            out,
        } => {
            let mut clock = Clock::default();
            let mut ctx = setup(&common, &mut clock)?;
            ctx.policy.spacing_ms = spacing_secs * 1000;
            ctx.policy.budget = budget;
            ctx.policy.dense = dense_pass;
            // Held-out checks need audio the sync didn't sample, and the dense pass leaves none.
            let validate = if dense_pass && validate > 0 {
                eprintln!(
                    "--dense-pass samples all the audio, so --validate has nothing held out to check; skipped"
                );
                0
            } else {
                validate
            };
            let mut eng = clock.time("engine load", || {
                engine::load(&engine, &common.model, ctx.book.book.language())
            })?;
            sync(&ctx, eng.as_mut(), validate, dense, &out, &mut clock)?;
            println!("\nwall time per stage:");
            for (s, d) in &clock.0 {
                println!("  {s:<16} {:>8.1} s", d.as_secs_f64());
            }
            Ok(())
        }
        #[cfg(feature = "align")]
        Cmd::Align {
            common,
            stretches,
            quantized,
            threads,
            window_secs,
            low_score,
            out,
        } => {
            let mut clock = Clock::default();
            let ctx = setup(&common, &mut clock)?;
            let mut whisper = clock.time("engine load", || {
                engine::WhisperCpp::load(&common.model, ctx.book.book.language())
            })?;
            let mut ctc = clock.time("aligner load", || {
                align::Ctc::load(quantized, threads, window_secs * 1000)
            })?;
            let synced = resolve_book(&ctx, &mut whisper, &mut clock)?;
            let report = align::run(
                &ctx,
                &synced.round.resolution,
                &synced.samples,
                &mut ctc,
                &mut whisper,
                stretches,
                low_score,
            )?;
            std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
            println!("wrote {}", out.display());
            Ok(())
        }
        Cmd::Bench { common, chunks } => {
            let mut clock = Clock::default();
            let ctx = setup(&common, &mut clock)?;
            bench(&ctx, &common.model, chunks)
        }
    }
}

fn setup(c: &Common, clock: &mut Clock) -> Result<Ctx> {
    let book = clock.time("read epub", || CachedBook::read(&c.epub.to_string_lossy()))?;
    let (index, book_text) = (&book.index, &book.book);
    let mut files = c.audio.clone();
    audio::sort_numeric(&mut files);
    let tl = clock.time("probe audio", || Timeline::open(files))?;
    println!(
        "book: {} spine items, {} blocks ({} images), {} normalized chars; audio: {} files, {:.2} h",
        book_text.spine.len(),
        book_text.blocks.len(),
        book_text
            .blocks
            .iter()
            .filter(|b| matches!(b.kind, text::Kind::Image { .. }))
            .count(),
        index.block_starts().last().unwrap_or(&0),
        tl.files.len(),
        tl.total_ms() as f64 / 3.6e6
    );
    Ok(Ctx {
        book,
        tl,
        params: Params::default(),
        policy: Policy {
            chunk_ms: c.chunk_secs * 1000,
            ..Policy::default()
        },
        verbose: c.verbose,
    })
}

/// One chunk job near `at_ms` (`None` if silence), with its stages on the clock.
fn sample(
    ctx: &Ctx,
    eng: &mut dyn Engine,
    at_ms: u64,
    len_ms: u64,
    clock: &mut Clock,
) -> Result<Option<ChunkResult>> {
    let t = Instant::now();
    let r = pipeline::run_chunk(eng, &ctx.tl, &ctx.book.index, at_ms, len_ms)?;
    let Some(r) = r else {
        clock.add("decode", t.elapsed());
        return Ok(None);
    };
    let (decode, transcribe) = (
        Duration::from_millis(r.decode_ms),
        Duration::from_millis(r.transcribe_ms),
    );
    clock.add("decode", decode);
    clock.add("transcribe", transcribe);
    clock.add("search", t.elapsed().saturating_sub(decode + transcribe));
    if ctx.verbose {
        let h = r.hit.map_or("-".into(), |h| {
            format!("block {} score {:.2}", h.block, h.score)
        });
        println!("  {} [{h}] {}", fmt_ms(r.start_ms), r.text);
    }
    Ok(Some(r))
}

fn sync(
    ctx: &Ctx,
    eng: &mut dyn Engine,
    n_validate: usize,
    n_dense: usize,
    out: &PathBuf,
    clock: &mut Clock,
) -> Result<()> {
    let total = ctx.tl.total_ms();
    let Synced {
        round,
        samples,
        sampled_at,
        transcribed_ms,
        rounds,
    } = resolve_book(ctx, eng, clock)?;
    let res = &round.resolution;

    let count = |s: State| res.states.iter().filter(|&&x| x == s).count();
    let matched = samples
        .iter()
        .filter(|s| s.score >= ctx.params.min_score)
        .count();
    println!("\nengine: {}", eng.name());
    println!(
        "chunks: {} attempted, {} transcribed, {} matched, {} anchors after ordering ({} refinement rounds)",
        sampled_at.len(),
        samples.len(),
        matched,
        res.anchors.len(),
        rounds
    );
    let transcribed_pct = 100.0 * transcribed_ms as f64 / total as f64;
    println!(
        "audio transcribed: {transcribed_pct:.1}% ({})",
        fmt_ms(transcribed_ms)
    );
    let (anch, gues, unres) = (
        count(State::Anchored),
        count(State::Guessed),
        count(State::Unresolved),
    );
    println!(
        "blocks: {} total, {anch} anchored, {gues} guessed, {unres} unresolved",
        res.states.len()
    );
    report_edges(ctx, res, total);
    let synced_pct = round.map.synced_pct();
    println!("synced: {synced_pct}% of the narrated text");

    let mut validation = serde_json::Value::Null;
    if n_validate > 0 {
        // Its decode/transcribe time lands in those stages; the clock is shared.
        validation = validate(ctx, eng, res, &sampled_at, n_validate, clock)?;
    }
    let mut drift = serde_json::Value::Null;
    if n_dense > 0 {
        drift = dense(ctx, eng, res, n_dense, clock)?;
    }
    write_map(
        &round.map,
        out,
        serde_json::json!({
            "engine": eng.name(),
            "chunks_transcribed": samples.len(),
            "audio_transcribed_pct": transcribed_pct,
            "synced_pct": synced_pct,
            "blocks": { "total": res.states.len(), "anchored": anch, "guessed": gues, "unresolved": unres },
            "validation": validation,
            "dense": drift,
        }),
    )?;
    println!("wrote {}", out.display());
    Ok(())
}

/// A book sampled and resolved as far as the policy goes.
struct Synced {
    round: pipeline::Round,
    samples: Vec<Sample>,
    /// Every attempt, silent or not.
    sampled_at: Vec<u64>,
    transcribed_ms: u64,
    rounds: usize,
}

/// Samples and resolves in rounds until the policy asks for nothing more.
fn resolve_book(ctx: &Ctx, eng: &mut dyn Engine, clock: &mut Clock) -> Result<Synced> {
    let total = ctx.tl.total_ms();
    let mut samples: Vec<Sample> = Vec::new();
    let mut sampled_at: Vec<u64> = Vec::new(); // every attempt, silent or not
    let mut transcribed_ms = 0u64;
    let mut queue = ctx.policy.first_pass(total);
    let (mut rounds, mut progress) = (0, Progress::default());
    let round = loop {
        for at in queue.drain(..) {
            sampled_at.push(at);
            if let Some(t) = sample(ctx, eng, at, ctx.policy.chunk_ms, clock)? {
                transcribed_ms += t.dur_ms;
                samples.push(Sample::from(&t));
            }
        }
        let mut round = clock.time("resolve", || {
            pipeline::round(
                &ctx.book,
                &ctx.policy,
                &ctx.params,
                &samples,
                &sampled_at,
                total,
                progress,
            )
        });
        progress = round.progress;
        match &mut round.outcome {
            Outcome::More(next) | Outcome::Dense { at: next, .. } if !next.is_empty() => {
                queue = std::mem::take(next);
            }
            _ => break round,
        }
        rounds += 1;
    };
    Ok(Synced {
        round,
        samples,
        sampled_at,
        transcribed_ms,
        rounds,
    })
}

/// Front/back matter: what's unresolved before the first anchor and after the last.
fn report_edges(ctx: &Ctx, res: &Resolution, total: u64) {
    let (Some(first), Some(last)) = (res.anchors.first(), res.anchors.last()) else {
        println!("no anchors at all: wrong book, or the engine produced nothing usable");
        return;
    };
    let (narration, blocks) = (&ctx.book.narration, &ctx.book.book.blocks);
    let fb = narration.block_at(first.1);
    let lb = narration.block_at(last.1);
    let spine = |b: usize| blocks.get(b).map_or(0, |b| b.id.spine);
    println!(
        "front: first anchor at {} in block {fb} (spine {}); {fb} blocks before it",
        fmt_ms(first.0),
        spine(fb)
    );
    println!(
        "back: last anchor at {} in block {lb} (spine {}); {} blocks and {} of audio after it",
        fmt_ms(last.0),
        spine(lb),
        blocks.len() - 1 - lb,
        fmt_ms(total - last.0)
    );
    let mid_unresolved = (fb..=lb)
        .filter(|&b| res.states[b] == State::Unresolved)
        .count();
    println!("unresolved between first and last anchor: {mid_unresolved} blocks");
}

/// Held-out check: transcribe random spots away from every sampled chunk and see whether
/// the text found there sits in (or next to) the block the map predicts.
fn validate(
    ctx: &Ctx,
    eng: &mut dyn Engine,
    res: &Resolution,
    sampled_at: &[u64],
    n: usize,
    clock: &mut Clock,
) -> Result<serde_json::Value> {
    let total = ctx.tl.total_ms();
    let len_ms = 8_000;
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut picks = Vec::new();
    for _ in 0..n * 100 {
        if picks.len() == n {
            break;
        }
        let t = xorshift(&mut rng) % total.saturating_sub(len_ms).max(1);
        if sampled_at
            .iter()
            .all(|&s| s.abs_diff(t) > ctx.policy.chunk_ms + 10_000)
        {
            picks.push(t);
        }
    }
    picks.sort_unstable();
    println!(
        "\nvalidation ({} held-out {}s spots):",
        picks.len(),
        len_ms / 1000
    );
    let narration = &ctx.book.narration;
    let (mut ok, mut wrong, mut unverifiable, mut unpredicted) = (0, 0, 0, 0);
    let mut errors_s: Vec<f64> = Vec::new();
    for t in picks {
        let Some(tr) = sample(ctx, eng, t, len_ms, clock)? else {
            unverifiable += 1;
            continue;
        };
        let start = tr.start_ms;
        let end = start + tr.dur_ms;
        let hit = tr.hit.filter(|h| h.score >= ctx.params.min_score);
        let block = |t| res.time_to_char(t).map(|o| narration.block_at(o));
        let pred = (block(start), block(end));
        let snippet: String = tr.text.chars().take(60).collect();
        let verdict = match (hit, pred) {
            (None, _) => {
                unverifiable += 1;
                "no confident match (not book text?)".to_string()
            }
            (Some(h), (Some(a), Some(b))) => {
                // Where it's narrated: a note is heard at its reference.
                let heard = narration.block_at(narration.offset(h.offset));
                if let Some(e) = time_error_ms(res, narration, h.offset, start) {
                    errors_s.push(e.unsigned_abs() as f64 / 1000.0);
                }
                if heard + 1 >= a && heard <= b + 1 {
                    ok += 1;
                    format!("ok   heard block {heard} predicted {a}..{b}")
                } else {
                    wrong += 1;
                    format!("MISS heard block {heard} predicted {a}..{b}")
                }
            }
            (Some(h), _) => {
                unpredicted += 1;
                let heard = narration.block_at(narration.offset(h.offset));
                format!("unresolved region (heard block {heard})")
            }
        };
        println!("  {} {verdict}  \"{snippet}\"", fmt_ms(start));
    }
    let checked = ok + wrong;
    let acc = if checked > 0 {
        100.0 * ok as f64 / checked as f64
    } else {
        0.0
    };
    errors_s.sort_by(f64::total_cmp);
    let (median, max) = (percentile(&errors_s, 0.5), percentile(&errors_s, 1.0));
    println!(
        "accuracy: {acc:.0}% ({ok}/{checked} within ±1 block); {unpredicted} in unresolved regions; {unverifiable} unverifiable; time error median {median:.1} s, max {max:.1} s"
    );
    Ok(serde_json::json!({
        "accuracy_pct": acc, "ok": ok, "wrong": wrong, "unpredicted": unpredicted,
        "unverifiable": unverifiable, "time_error_median_s": median, "time_error_max_s": max,
    }))
}

/// The map's time for the text at the index's char `offset` minus when it's heard, in ms:
/// negative when the map is early (the highlight runs ahead of the narrator). `None` where
/// the map has no time.
fn time_error_ms(
    res: &Resolution,
    narration: &Narration,
    offset: u32,
    heard_ms: u64,
) -> Option<i64> {
    let predicted = res.char_to_time(narration.offset(offset))?;
    Some(predicted as i64 - heard_ms as i64)
}

/// A Whisper segment heard at `heard_ms`, checked against the map: its time error (see
/// `time_error_ms`) and how far it is from the nearest anchor, in ms. `None` unless its text
/// is long enough to place, confidently found in one place in the book, and the map has a time
/// there.
fn segment_drift(
    index: &Index,
    narration: &Narration,
    res: &Resolution,
    min_score: f32,
    heard_ms: u64,
    text: &str,
) -> Option<(i64, u64)> {
    if text.len() < MIN_QUERY_CHARS {
        return None;
    }
    let hits = index.search(text, 2);
    let hit = hits.first().filter(|h| h.score >= min_score)?;
    // Found nearly as well somewhere else (a caption printed twice): can't tell where it is.
    if hits.get(1).is_some_and(|h| h.score >= 0.8 * hit.score) {
        return None;
    }
    let error = time_error_ms(res, narration, hit.offset, heard_ms)?;
    let nearest = res.anchors.iter().map(|a| a.0.abs_diff(heard_ms)).min()?;
    Some((error, nearest))
}

/// Shortest text the dense check looks up: shorter lines turn up all over a book.
const MIN_QUERY_CHARS: usize = 60;

/// Nearest-rank `p`-th quantile (0..=1) of `sorted`; NaN when empty.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() as f64 * p) as usize).min(sorted.len().saturating_sub(1));
    sorted.get(i).copied().unwrap_or(f64::NAN)
}

/// Time error over a set of dense-check points, in seconds.
#[derive(Debug, Serialize, PartialEq)]
struct Stats {
    segments: usize,
    p50_s: f64,
    p90_s: f64,
    max_s: f64,
    /// Negative: the map is early on average.
    signed_mean_s: f64,
}

impl Stats {
    /// Over `(signed error ms, ms from the nearest anchor)` points.
    fn of(points: &[(i64, u64)]) -> Self {
        let mut abs: Vec<f64> = points
            .iter()
            .map(|p| p.0.unsigned_abs() as f64 / 1000.0)
            .collect();
        abs.sort_by(f64::total_cmp);
        let sum: f64 = points.iter().map(|p| p.0 as f64 / 1000.0).sum();
        Self {
            segments: points.len(),
            p50_s: percentile(&abs, 0.5),
            p90_s: percentile(&abs, 0.9),
            max_s: percentile(&abs, 1.0),
            signed_mean_s: sum / points.len().max(1) as f64,
        }
    }
}

/// Distance-from-anchor buckets the dense check reports: label, from, to (ms).
const ANCHOR_BUCKETS: [(&str, u64, u64); 4] = [
    ("0-30s", 0, 30_000),
    ("30-60s", 30_000, 60_000),
    ("60-120s", 60_000, 120_000),
    (">120s", 120_000, u64::MAX),
];

/// Stats per distance-from-anchor bucket.
fn by_anchor_distance(points: &[(i64, u64)]) -> Vec<(&'static str, Stats)> {
    ANCHOR_BUCKETS
        .iter()
        .map(|&(label, from, to)| {
            let pts: Vec<_> = points
                .iter()
                .copied()
                .filter(|p| (from..to).contains(&p.1))
                .collect();
            (label, Stats::of(&pts))
        })
        .collect()
}

/// Length of a stretch the dense check (and `align`) covers in full.
const STRETCH_MS: u64 = 600_000;
/// Audio per transcription when covering a stretch: with pick_chunk's slack, inside
/// Whisper's 30 s window.
const PIECE_MS: u64 = 28_000;

/// Where the `n` stretches start: centred in n even slots, the first past chapter 1's front
/// matter in any real book; then the opening, where the front matter comes before the first
/// anchor.
fn stretch_starts(total: u64, n: usize) -> impl Iterator<Item = u64> {
    resolver::spread(0, total, n)
        .into_iter()
        .map(|centre| centre.saturating_sub(STRETCH_MS / 2))
        .chain([0])
}

/// Dense check: transcribes `n` continuous 10-minute stretches spread over the book in full
/// and checks the map's time for every Whisper segment in them, so drift between anchors
/// shows, not only at a few spots.
fn dense(
    ctx: &Ctx,
    eng: &mut dyn Engine,
    res: &Resolution,
    n: usize,
    clock: &mut Clock,
) -> Result<serde_json::Value> {
    let total = ctx.tl.total_ms();
    let (mut points, mut opening, mut heard_segments) = (Vec::new(), Vec::new(), 0);
    for (k, mut t) in stretch_starts(total, n).enumerate() {
        let is_opening = k == n;
        let points = if is_opening {
            &mut opening
        } else {
            &mut points
        };
        let end = (t + STRETCH_MS).min(total);
        println!("\ndense stretch {}..{}:", fmt_ms(t), fmt_ms(end));
        while t < end {
            // Not pipeline::run_chunk: it joins the segments and drops their times.
            let Some(chunk) = clock.time("decode", || audio::pick_chunk(&ctx.tl, t, PIECE_MS))?
            else {
                t += PIECE_MS;
                continue;
            };
            let segs = clock.time("transcribe", || eng.transcribe(&chunk.samples))?;
            heard_segments += if is_opening { 0 } else { segs.len() };
            for (i, s) in segs.iter().enumerate() {
                // A short line ("Who are you?") is found all over the book: look it up with
                // the text after it; the match still starts where it does.
                let mut text = String::new();
                for next in &segs[i..] {
                    if text.len() >= MIN_QUERY_CHARS {
                        break;
                    }
                    text += next.text.trim();
                    text += " ";
                }
                let heard = chunk.start_ms + u64::from(s.start_ms);
                let p = segment_drift(
                    &ctx.book.index,
                    &ctx.book.narration,
                    res,
                    ctx.params.min_score,
                    heard,
                    &text,
                );
                if ctx.verbose {
                    let e = p.map_or("-".into(), |(e, d)| {
                        format!("{:+.1} s ({} s from anchor)", e as f64 / 1000.0, d / 1000)
                    });
                    println!("  {} {e} {}", fmt_ms(heard), s.text.trim());
                }
                points.extend(p);
            }
            // Never stuck: pick_chunk pulls a start near the end back.
            t = (chunk.start_ms + chunk.dur_ms()).max(t + 1_000);
        }
    }
    let all = Stats::of(&points);
    println!(
        "dense: {} of {heard_segments} segments placed; time error p50 {:.1} s, p90 {:.1} s, max {:.1} s, signed mean {:+.1} s (negative: map early)",
        all.segments, all.p50_s, all.p90_s, all.max_s, all.signed_mean_s
    );
    let buckets = by_anchor_distance(&points);
    for (label, b) in &buckets {
        println!(
            "  {label:>9} from an anchor: {:>4} segments, p50 {:.1} s, p90 {:.1} s, mean {:+.1} s",
            b.segments, b.p50_s, b.p90_s, b.signed_mean_s
        );
    }
    // Its max means little: an opening's publisher blurb is often found elsewhere in the book.
    let opening = Stats::of(&opening);
    println!(
        "  opening 10 min: {} segments, p50 {:.1} s, p90 {:.1} s, max {:.1} s, mean {:+.1} s",
        opening.segments, opening.p50_s, opening.p90_s, opening.max_s, opening.signed_mean_s
    );
    let buckets: Vec<_> = buckets
        .iter()
        .map(|(label, stats)| serde_json::json!({ "within": label, "stats": stats }))
        .collect();
    Ok(serde_json::json!({
        "heard_segments": heard_segments, "all": all, "by_anchor_distance": buckets, "opening": opening,
    }))
}

/// The next of a fixed pseudo-random sequence, so runs pick the same spots.
fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn write_map(map: &BlockMap, out: &PathBuf, summary: serde_json::Value) -> Result<()> {
    let doc = serde_json::json!({ "summary": summary, "map": map });
    std::fs::write(out, serde_json::to_string_pretty(&doc)?)?;
    Ok(())
}

fn bench(ctx: &Ctx, model: &str, n: usize) -> Result<()> {
    if engine::AVAILABLE.is_empty() {
        bail!("no engines compiled in; build with --features candle-whisper,whisper-cpp");
    }
    let targets = resolver::spread(0, ctx.tl.total_ms(), n);
    println!(
        "\n{:<28} {:>8} {:>8} {:>7} {:>8}",
        "engine", "audio s", "wall s", "RTF", "matched"
    );
    for name in engine::AVAILABLE {
        let mut eng = engine::load(name, model, ctx.book.book.language())?;
        let mut clock = Clock::default();
        let (mut audio_ms, mut matched, mut total) = (0, 0, 0);
        for &t in &targets {
            if let Some(tr) = sample(ctx, eng.as_mut(), t, ctx.policy.chunk_ms, &mut clock)? {
                total += 1;
                audio_ms += tr.dur_ms;
                matched += tr.hit.is_some_and(|h| h.score >= ctx.params.min_score) as usize;
            }
        }
        let wall = clock
            .0
            .iter()
            .find(|(s, _)| *s == "transcribe")
            .map_or(0.0, |(_, d)| d.as_secs_f64());
        let audio_s = audio_ms as f64 / 1000.0;
        println!(
            "{:<28} {audio_s:>8.0} {wall:>8.1} {:>7.3} {:>7.0}%",
            eng.name(),
            wall / audio_s,
            100.0 * matched as f64 / total.max(1) as f64
        );
    }
    Ok(())
}

fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_checked_against_the_map_and_summarized() {
        // Ten blocks of 99 random letters (and a space), read at 10 chars/s; an anchor
        // every 200 chars puts char `o` at `o * 100` ms on the map.
        let mut rng = 0x2545_F491_4F6C_DD1Du64;
        let blocks: Vec<String> = (0..10)
            .map(|_| {
                (0..99)
                    .map(|_| char::from(b'a' + (xorshift(&mut rng) % 26) as u8))
                    .collect()
            })
            .collect();
        let index = Index::new(blocks.iter().map(String::as_str));
        let narration = Narration::new(index.block_starts(), &[None; 10]);
        let samples: Vec<Sample> = (0..1000)
            .step_by(200)
            .map(|o| Sample {
                time_ms: o * 100,
                offset: Some(o as u32),
                score: 1.0,
            })
            .collect();
        let res = narration.resolve(&samples, &[], &Params::default());
        let book: String = blocks.join(" ");
        // Chars 250..320 are on the map at 25 s; heard at 28 s, the map is 3 s early, and
        // the nearest anchor (20 s) is 8 s away.
        let text = &book[250..320];
        let check = |heard, text| segment_drift(&index, &narration, &res, 0.4, heard, text);
        assert_eq!(check(28_000, text), Some((-3_000, 8_000)));
        assert_eq!(check(28_000, &text[..40]), None, "too short to place");
        // Block 2 printed again at the end: its text could be heard at either.
        let twice = Index::new(blocks.iter().chain([&blocks[2]]).map(String::as_str));
        let n = Narration::new(twice.block_starts(), &[None; 11]);
        let line = &blocks[2][..70];
        assert!(segment_drift(&index, &narration, &res, 0.4, 28_000, line).is_some());
        assert_eq!(
            segment_drift(&twice, &n, &res, 0.4, 28_000, line),
            None,
            "ambiguous"
        );
        assert_eq!(
            check(
                28_000,
                "quantum chromodynamics lattice simulation on a supercomputer"
            ),
            None
        );

        let points = [
            (-3_000, 8_000),
            (1_000, 40_000),
            (2_000, 70_000),
            (-10_000, 200_000),
        ];
        let stats = |segments, p50_s, p90_s, max_s, signed_mean_s| Stats {
            segments,
            p50_s,
            p90_s,
            max_s,
            signed_mean_s,
        };
        assert_eq!(Stats::of(&points), stats(4, 3.0, 10.0, 10.0, -2.5));
        let buckets = by_anchor_distance(&points);
        assert_eq!(
            buckets
                .iter()
                .map(|(l, s)| (*l, s.max_s))
                .collect::<Vec<_>>(),
            [
                ("0-30s", 3.0),
                ("30-60s", 1.0),
                ("60-120s", 2.0),
                (">120s", 10.0)
            ]
        );
    }
}
