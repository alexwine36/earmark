//! The server's worker: threads that lease work from the database and run it.
//!
//! Book-level work (plan the first pass; resolve a finished round, then queue the next
//! round or store the final map) and chunk jobs (decode, transcribe, search) are both
//! leased with an expiry, so a crashed worker's work is picked up again.

use std::{
    path::PathBuf,
    sync::{Arc, MutexGuard},
    time::Duration,
};

use anyhow::{Context, Result};
use audio::Timeline;
use engine::{ChunkResult, Engine};
use index::Index;
use resolver::{Params, Policy, Sample};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use text::Book;

use crate::{
    AppState,
    db::{self, BookId, Process},
    now,
};

/// Longer than any single job or round takes; how long crashed work waits to be retried.
const LEASE_SECS: i64 = 600;
const IDLE: Duration = Duration::from_secs(2);

/// One chunk to sample, with everything a worker needs, so any worker (later a phone)
/// can run it without asking the server anything else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkJob {
    pub book_id: BookId,
    pub at_ms: u64,
    pub len_ms: u64,
    pub engine: String,
    pub model: String,
    pub language: String,
    pub epub: String,
    /// Audio files in play order with their durations (ms), so a worker needn't probe them.
    pub audio: Vec<(String, u64)>,
}

#[derive(Clone)]
pub struct Config {
    pub engine: String,
    pub model: String,
    pub workers: usize,
}

pub fn spawn(state: Arc<AppState>, cfg: Config) {
    let cfg = Arc::new(cfg);
    for _ in 0..cfg.workers {
        let (state, cfg) = (state.clone(), cfg.clone());
        std::thread::spawn(move || {
            loop {
                // A panic (say, in an engine) drops the worker's caches and starts afresh;
                // its leased job runs again when the lease expires.
                let mut w = Worker {
                    state: state.clone(),
                    cfg: cfg.clone(),
                    policy: Policy::default(),
                    engine: None,
                    book: None,
                };
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    loop {
                        match w.step() {
                            Ok(true) => {}
                            Ok(false) => std::thread::sleep(IDLE),
                            Err(e) => {
                                eprintln!("worker: {e:#}");
                                std::thread::sleep(IDLE);
                            }
                        }
                    }
                }));
                if run.is_err() {
                    std::thread::sleep(IDLE);
                }
            }
        });
    }
}

struct Worker {
    state: Arc<AppState>,
    cfg: Arc<Config>,
    policy: Policy,
    /// Loaded once and reused; reloaded only if a job asks for another engine or language.
    engine: Option<(String, Box<dyn Engine>)>,
    /// The last book read, by EPUB path: chunk jobs come in book order.
    book: Option<(String, Book, Index)>,
}

/// Reads (or reuses) the book and its index.
fn cached_book<'a>(
    cache: &'a mut Option<(String, Book, Index)>,
    epub: &str,
) -> Result<&'a (String, Book, Index)> {
    if cache.as_ref().is_none_or(|(p, ..)| p != epub) {
        let book = text::read_epub(epub.as_ref()).with_context(|| format!("reading {epub}"))?;
        let index = Index::from_book(&book);
        *cache = Some((epub.into(), book, index));
    }
    Ok(cache.as_ref().expect("just filled"))
}

impl Worker {
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.state.db()
    }

    /// Does one piece of work; false when there's none.
    fn step(&mut self) -> Result<bool> {
        let claim = db::claim_book(&self.db(), now() as i64, LEASE_SECS)?;
        if let Some(c) = claim {
            let done = if c.plan {
                self.plan(&c)
            } else {
                self.resolve(&c)
            };
            if let Err(e) = done {
                eprintln!("{:?}: {e:#}", c.id);
                db::fail_book(&mut self.db(), &c, &format!("{e:#}"))?;
            }
            return Ok(true);
        }
        let job = db::lease_job(&self.db(), now() as i64, LEASE_SECS)?;
        let Some((id, job)) = job else {
            return Ok(false);
        };
        let outcome = self.run(&job).map_err(|e| format!("{e:#}"));
        if let Err(e) = &outcome {
            eprintln!("{id:?} ({:?}): {e}", job.book_id);
        }
        db::finish_job(&self.db(), id, outcome)?;
        Ok(true)
    }

    /// The first pass: probe the audio, read the ebook, queue evenly spread chunks.
    fn plan(&mut self, c: &db::BookClaim) -> Result<()> {
        let epub = c
            .ebook_files
            .iter()
            .find(|p| p.to_lowercase().ends_with(".epub"))
            .with_context(|| format!("no EPUB among the ebook files {:?}", c.ebook_files))?;
        let mut files: Vec<PathBuf> = c.audiobook_files.iter().map(PathBuf::from).collect();
        audio::sort_numeric(&mut files);
        let audio = files
            .iter()
            .map(|f| Ok((f.to_string_lossy().into_owned(), audio::probe_ms(f)?)))
            .collect::<Result<Vec<_>>>()?;
        let total: u64 = audio.iter().map(|a| a.1).sum();
        let (_, book, _) = cached_book(&mut self.book, epub)?;
        let template = ChunkJob {
            book_id: c.id,
            at_ms: 0,
            len_ms: self.policy.chunk_ms,
            engine: self.cfg.engine.clone(),
            model: self.cfg.model.clone(),
            language: book.language.clone().unwrap_or_else(|| "en".into()),
            epub: epub.clone(),
            audio,
        };
        let jobs = jobs_at(&template, self.policy.first_pass(total));
        eprintln!("{:?}: first pass, {} chunks", c.id, jobs.len());
        db::save_plan(&mut self.db(), c, &jobs)?;
        Ok(())
    }

    /// A round is over: resolve everything sampled so far, store the map, and queue
    /// refinement while the resolver asks for it and the budget lasts.
    fn resolve(&mut self, c: &db::BookClaim) -> Result<()> {
        let jobs = db::book_jobs(&self.db(), c.id)?;
        // Every job carries the book's audio and EPUB; refinement copies the first one.
        let (_, template, _) = jobs.first().context("a processing book has jobs")?;
        let total: u64 = template.audio.iter().map(|a| a.1).sum();
        let sampled: Vec<u64> = jobs.iter().map(|(_, j, _)| j.at_ms).collect();
        let samples: Vec<Sample> = jobs
            .iter()
            .filter_map(|(_, _, r)| r.as_ref())
            .map(|r| Sample {
                time_ms: r.start_ms,
                offset: r.hit.map(|h| h.offset),
                score: r.hit.map_or(0.0, |h| h.score),
            })
            .collect();
        let round = jobs.iter().map(|(r, ..)| *r).max().unwrap_or(0) + 1;
        let (_, book, index) = cached_book(&mut self.book, &template.epub)?;
        let res = resolver::resolve(&samples, index.block_starts(), &Params::default());
        let map = res.block_map(
            book.blocks.iter().map(|b| b.id.to_string()),
            index.block_starts(),
        );
        let next = jobs_at(template, self.policy.refine(&res, &sampled, total));
        let done = match (next.is_empty(), res.anchors.is_empty()) {
            (false, _) => None,
            (true, false) => Some((Process::Ready, None)),
            (true, true) => Some((
                Process::Failed,
                Some(
                    "none of the ebook's text was found in the audio, so they may not be the same book",
                ),
            )),
        };
        eprintln!(
            "{:?}: round {} resolved, {} anchors, {}% synced, {} more chunks",
            c.id,
            round - 1,
            res.anchors.len(),
            map.synced_pct(),
            next.len()
        );
        db::save_round(&mut self.db(), c, &map, (round, &next), done)?;
        Ok(())
    }

    fn run(&mut self, job: &ChunkJob) -> Result<Option<ChunkResult>> {
        let key = format!("{}/{}/{}", job.engine, job.model, job.language);
        if self.engine.as_ref().is_none_or(|(k, _)| *k != key) {
            let eng = engine::load(&job.engine, &job.model, &job.language)?;
            self.engine = Some((key, eng));
        }
        let (_, eng) = self.engine.as_mut().expect("just loaded");
        let (_, _, index) = cached_book(&mut self.book, &job.epub)?;
        let (files, durations): (Vec<PathBuf>, Vec<u64>) = job
            .audio
            .iter()
            .map(|(p, d)| (PathBuf::from(p), *d))
            .unzip();
        let tl = Timeline::from_durations(files, &durations);
        engine::run_chunk(eng.as_mut(), &tl, index, job.at_ms, job.len_ms)
    }
}

fn jobs_at(template: &ChunkJob, at: Vec<u64>) -> Vec<ChunkJob> {
    at.into_iter()
        .map(|at_ms| ChunkJob {
            at_ms,
            ..template.clone()
        })
        .collect()
}
