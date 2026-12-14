//! The server's worker: threads that lease work from the database and run it with
//! `pipeline`.
//!
//! Book-level work (plan the first pass; resolve a finished round, then queue the next
//! round or end processing) and chunk jobs (decode, transcribe, search) are both leased
//! with an expiry, so work a worker abandons is picked up again.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, MutexGuard},
    time::Duration,
};

use anyhow::{Context, Result};
use pipeline::{BookSpec, Outcome, Runner};
use resolver::{Params, Policy, Sample};
use rusqlite::Connection;

use crate::{
    AppState,
    db::{self, BookClaim, Work},
    now,
};

/// Longer than any single job or round takes; how long abandoned work waits to be retried.
const LEASE_SECS: u64 = 600;
const IDLE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct Config {
    pub engine: String,
    pub model: String,
    /// Worker threads, which is also how many books are processed at once.
    pub workers: u32,
}

pub fn spawn(state: Arc<AppState>, cfg: Config) {
    let cfg = Arc::new(cfg);
    for _ in 0..cfg.workers {
        let (state, cfg) = (state.clone(), cfg.clone());
        // Built on its own thread: engines aren't `Send`.
        std::thread::spawn(move || {
            let mut w = Worker {
                state,
                cfg,
                policy: Policy::default(),
                runner: Runner::default(),
            };
            loop {
                let busy = match catch_unwind(AssertUnwindSafe(|| w.step())) {
                    Ok(Ok(busy)) => busy,
                    Ok(Err(e)) => {
                        eprintln!("worker: {e:#}");
                        false
                    }
                    // A panic (say, in an engine) drops the engine and book caches; the
                    // job it was running is retried when its lease expires.
                    Err(_) => {
                        w.runner = Runner::default();
                        false
                    }
                };
                if !busy {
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
    runner: Runner,
}

impl Worker {
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.state.db()
    }

    /// Does one piece of work; false when there's none.
    fn step(&mut self) -> Result<bool> {
        let claim = db::claim_book(&self.db(), now(), LEASE_SECS, self.cfg.workers)?;
        if let Some(c) = claim {
            let done = match &c.work {
                Work::Plan {
                    ebook_files,
                    audiobook_files,
                } => self.plan(&c, ebook_files, audiobook_files),
                Work::Resolve(spec) => self.resolve(&c, spec),
            };
            if let Err(e) = done {
                eprintln!("{:?} ({}): {e:#}", c.title, c.id);
                db::fail_book(&mut self.db(), &c, &format!("{e:#}"))?;
            }
            return Ok(true);
        }
        let Some(lease) = db::lease_job(&self.db(), now(), LEASE_SECS)? else {
            return Ok(false);
        };
        if let Err(e) = self.runner.prepare(&lease.job.book) {
            eprintln!("{:?} ({}): {e:#}", lease.title, lease.book_id);
            db::stop_book(&mut self.db(), lease.book_id, &format!("{e:#}"))?;
            return Ok(true);
        }
        let outcome = self.runner.run(&lease.job).map_err(|e| format!("{e:#}"));
        if let Err(e) = &outcome {
            eprintln!(
                "job {} of {:?} ({}): {e}",
                lease.id, lease.title, lease.book_id
            );
        }
        db::finish_job(&self.db(), lease.id, outcome)?;
        Ok(true)
    }

    /// The first pass: probe the audio, read the EPUB's language, queue evenly spread
    /// chunks.
    fn plan(
        &self,
        c: &BookClaim,
        ebook_files: &[String],
        audiobook_files: &[String],
    ) -> Result<()> {
        let epub = ebook_files
            .iter()
            .find(|p| p.to_lowercase().ends_with(".epub"))
            .with_context(|| format!("no EPUB among the ebook files {ebook_files:?}"))?;
        let spec = BookSpec::read(&self.cfg.engine, &self.cfg.model, epub, audiobook_files)?;
        let at = self.policy.first_pass(spec.timeline().total_ms());
        eprintln!("{:?} ({}): first pass, {} chunks", c.title, c.id, at.len());
        db::save_plan(&mut self.db(), c, &spec, &at, self.policy.chunk_ms)?;
        Ok(())
    }

    /// A round is over: resolve everything sampled so far, store the map, and queue the
    /// next round while the policy asks for one.
    fn resolve(&mut self, c: &BookClaim, spec: &BookSpec) -> Result<()> {
        let jobs = db::round_inputs(&self.db(), c.id)?;
        let sampled: Vec<u64> = jobs.iter().map(|(at, _)| *at).collect();
        let samples: Vec<Sample> = jobs
            .iter()
            .filter_map(|(_, r)| r.as_ref().map(Sample::from))
            .collect();
        let book = self.runner.book(&spec.epub)?;
        let round = pipeline::round(
            book,
            &self.policy,
            &Params::default(),
            &samples,
            &sampled,
            spec.timeline().total_ms(),
        );
        let next = match &round.outcome {
            Outcome::More(at) => format!("{} more chunks", at.len()),
            done => format!("{done:?}"),
        };
        eprintln!(
            "{:?} ({}): round resolved, {} anchors, {}% synced, {next}",
            c.title,
            c.id,
            round.resolution.anchors.len(),
            round.map.synced_pct(),
        );
        db::save_round(
            &mut self.db(),
            c,
            &round.map,
            &round.outcome,
            self.policy.chunk_ms,
        )?;
        Ok(())
    }
}
