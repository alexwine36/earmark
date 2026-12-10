use anyhow::{Result, bail};
use audio::{Chunk, Timeline};
use clap::{Args, Parser, Subcommand};
use engine::Engine;
use index::{Hit, Index};
use resolver::{Params, Resolution, Sample, State};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use text::Book;

#[derive(Parser)]
#[command(
    name = "read-sync",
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
        #[arg(long, default_value = "block-map.json")]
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
    book: Book,
    index: Index,
    tl: Timeline,
    params: Params,
    verbose: bool,
    chunk_ms: u64,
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
            out,
        } => {
            let mut clock = Clock::default();
            let ctx = setup(&common, &mut clock)?;
            let mut eng = clock.time("engine load", || engine::load(&engine, &common.model))?;
            sync(
                &ctx,
                eng.as_mut(),
                spacing_secs * 1000,
                budget,
                validate,
                &out,
                &mut clock,
            )?;
            println!("\nwall time per stage:");
            for (s, d) in &clock.0 {
                println!("  {s:<16} {:>8.1} s", d.as_secs_f64());
            }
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
    let book = clock.time("read epub", || text::read_epub(&c.epub))?;
    let index = clock.time("build index", || {
        Index::new(book.blocks.iter().map(|b| b.norm.as_str()))
    });
    let mut files = c.audio.clone();
    audio::sort_numeric(&mut files);
    let tl = clock.time("probe audio", || Timeline::open(files))?;
    println!(
        "book: {} spine items, {} blocks ({} images), {} normalized chars; audio: {} files, {:.2} h",
        book.spine.len(),
        book.blocks.len(),
        book.blocks
            .iter()
            .filter(|b| b.kind != text::Kind::Text)
            .count(),
        index.block_starts().last().unwrap_or(&0),
        tl.files.len(),
        tl.total_ms() as f64 / 3.6e6
    );
    Ok(Ctx {
        book,
        index,
        tl,
        params: Params::default(),
        verbose: c.verbose,
        chunk_ms: c.chunk_secs * 1000,
    })
}

struct Transcribed {
    chunk: Chunk,
    text: String,
    hit: Option<Hit>,
}

/// Decode, transcribe and look up one chunk near `at_ms`. `None` if it's silence.
fn sample(
    ctx: &Ctx,
    eng: &mut dyn Engine,
    at_ms: u64,
    len_ms: u64,
    clock: &mut Clock,
) -> Result<Option<Transcribed>> {
    let Some(chunk) = clock.time("decode", || audio::pick_chunk(&ctx.tl, at_ms, len_ms))? else {
        return Ok(None);
    };
    let segs = clock.time("transcribe", || eng.transcribe(&chunk.samples))?;
    let text: String = segs
        .iter()
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let hit = clock.time("search", || {
        ctx.index
            .search(&text::normalize(&text).0, 1)
            .first()
            .copied()
    });
    if ctx.verbose {
        let h = hit.map_or("-".into(), |h| {
            format!("block {} score {:.2}", h.block, h.score)
        });
        println!("  {} [{h}] {text}", fmt_ms(chunk.start_ms));
    }
    Ok(Some(Transcribed { chunk, text, hit }))
}

fn sync(
    ctx: &Ctx,
    eng: &mut dyn Engine,
    spacing_ms: u64,
    budget: usize,
    n_validate: usize,
    out: &PathBuf,
    clock: &mut Clock,
) -> Result<()> {
    let total = ctx.tl.total_ms();
    let mut samples: Vec<Sample> = Vec::new();
    let mut sampled_at: Vec<u64> = Vec::new(); // every attempt, silent or not
    let mut transcribed_ms = 0u64;
    let mut queue = audio::spread(0, total, (total / spacing_ms).max(1) as usize);
    queue.truncate(budget);
    let mut rounds = 0;
    let res = loop {
        for at in queue.drain(..) {
            sampled_at.push(at);
            if let Some(t) = sample(ctx, eng, at, ctx.chunk_ms, clock)? {
                transcribed_ms += t.chunk.dur_ms();
                samples.push(Sample {
                    time_ms: t.chunk.start_ms,
                    offset: t.hit.map(|h| h.offset),
                    score: t.hit.map_or(0.0, |h| h.score),
                });
            }
        }
        let res = clock.time("resolve", || {
            resolver::resolve(&samples, ctx.index.block_starts(), &ctx.params)
        });
        let left = budget.saturating_sub(sampled_at.len());
        let min_spacing = (ctx.chunk_ms * 3).max(30_000);
        queue = res
            .needs_samples(&sampled_at, total, min_spacing)
            .into_iter()
            .map(|(a, b)| (a + b) / 2)
            .take(left.min(32))
            .collect();
        if queue.is_empty() {
            break res;
        }
        rounds += 1;
    };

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
    report_edges(ctx, &res, total);

    let mut validation = serde_json::Value::Null;
    if n_validate > 0 {
        // Its decode/transcribe time lands in those stages; the clock is shared.
        validation = validate(ctx, eng, &res, &sampled_at, n_validate, clock)?;
    }
    write_map(
        ctx,
        &res,
        out,
        serde_json::json!({
            "engine": eng.name(),
            "chunks_transcribed": samples.len(),
            "audio_transcribed_pct": transcribed_pct,
            "blocks": { "total": res.states.len(), "anchored": anch, "guessed": gues, "unresolved": unres },
            "validation": validation,
        }),
    )?;
    println!("wrote {}", out.display());
    Ok(())
}

/// Front/back matter: what's unresolved before the first anchor and after the last.
fn report_edges(ctx: &Ctx, res: &Resolution, total: u64) {
    let (Some(first), Some(last)) = (res.anchors.first(), res.anchors.last()) else {
        println!("no anchors at all: wrong book, or the engine produced nothing usable");
        return;
    };
    let fb = ctx.index.block_at(first.1);
    let lb = ctx.index.block_at(last.1);
    let spine = |b: usize| ctx.book.blocks.get(b).map_or(0, |b| b.id.spine);
    println!(
        "front: first anchor at {} in block {fb} (spine {}); {fb} blocks before it",
        fmt_ms(first.0),
        spine(fb)
    );
    println!(
        "back: last anchor at {} in block {lb} (spine {}); {} blocks and {} of audio after it",
        fmt_ms(last.0),
        spine(lb),
        ctx.book.blocks.len() - 1 - lb,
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
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let t = rng % total.saturating_sub(len_ms).max(1);
        if sampled_at
            .iter()
            .all(|&s| s.abs_diff(t) > ctx.chunk_ms + 10_000)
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
    let (mut ok, mut wrong, mut unverifiable, mut unpredicted) = (0, 0, 0, 0);
    let mut errors_s: Vec<f64> = Vec::new();
    for t in picks {
        let Some(tr) = sample(ctx, eng, t, len_ms, clock)? else {
            unverifiable += 1;
            continue;
        };
        let start = tr.chunk.start_ms;
        let end = start + tr.chunk.dur_ms();
        let hit = tr.hit.filter(|h| h.score >= ctx.params.min_score);
        let block = |t| res.time_to_char(t).map(|o| ctx.index.block_at(o));
        let pred = (block(start), block(end));
        let snippet: String = tr.text.chars().take(60).collect();
        let verdict = match (hit, pred) {
            (None, _) => {
                unverifiable += 1;
                "no confident match (not book text?)".to_string()
            }
            (Some(h), (Some(a), Some(b))) => {
                if let Some(pt) = res.char_to_time(h.offset) {
                    errors_s.push((pt as f64 - start as f64).abs() / 1000.0);
                }
                if h.block + 1 >= a && h.block <= b + 1 {
                    ok += 1;
                    format!("ok   heard block {} predicted {a}..{b}", h.block)
                } else {
                    wrong += 1;
                    format!("MISS heard block {} predicted {a}..{b}", h.block)
                }
            }
            (Some(h), _) => {
                unpredicted += 1;
                format!("unresolved region (heard block {})", h.block)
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
    let median = errors_s
        .get(errors_s.len() / 2)
        .copied()
        .unwrap_or(f64::NAN);
    let max = errors_s.last().copied().unwrap_or(f64::NAN);
    println!(
        "accuracy: {acc:.0}% ({ok}/{checked} within ±1 block); {unpredicted} in unresolved regions; {unverifiable} unverifiable; time error median {median:.1} s, max {max:.1} s"
    );
    Ok(serde_json::json!({
        "accuracy_pct": acc, "ok": ok, "wrong": wrong, "unpredicted": unpredicted,
        "unverifiable": unverifiable, "time_error_median_s": median, "time_error_max_s": max,
    }))
}

fn write_map(ctx: &Ctx, res: &Resolution, out: &PathBuf, summary: serde_json::Value) -> Result<()> {
    let blocks: Vec<_> = ctx
        .book
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            serde_json::json!({
                "id": b.id.to_string(),
                "kind": b.kind,
                "state": res.states[i],
                "start_ms": res.times[i],
                "text": b.text.chars().take(80).collect::<String>(),
            })
        })
        .collect();
    let anchors: Vec<_> = res
        .anchors
        .iter()
        .map(|&(t, o)| serde_json::json!([t, ctx.index.block_at(o)]))
        .collect();
    let doc =
        serde_json::json!({ "summary": summary, "anchors_ms_block": anchors, "blocks": blocks });
    std::fs::write(out, serde_json::to_string_pretty(&doc)?)?;
    Ok(())
}

fn bench(ctx: &Ctx, model: &str, n: usize) -> Result<()> {
    if engine::AVAILABLE.is_empty() {
        bail!("no engines compiled in; build with --features candle-whisper,whisper-cpp");
    }
    let targets = audio::spread(0, ctx.tl.total_ms(), n);
    println!(
        "\n{:<28} {:>8} {:>8} {:>7} {:>8}",
        "engine", "audio s", "wall s", "RTF", "matched"
    );
    for name in engine::AVAILABLE {
        let mut eng = engine::load(name, model)?;
        let mut clock = Clock::default();
        let (mut audio_ms, mut matched, mut total) = (0, 0, 0);
        for &t in &targets {
            if let Some(tr) = sample(ctx, eng.as_mut(), t, ctx.chunk_ms, &mut clock)? {
                total += 1;
                audio_ms += tr.chunk.dur_ms();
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
