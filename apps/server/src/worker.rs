//! The server's worker: threads that lease work from the database and run it with
//! `pipeline`.
//!
//! Book-level work (plan the first pass; resolve a finished round, then queue the next
//! round or end processing) and chunk jobs (decode, transcribe, search) are both leased
//! with an expiry, so work a worker abandons is picked up again.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, MutexGuard},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use pipeline::{BookSpec, Outcome, Runner};
use resolver::{Params, Policy, Progress, Sample};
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
    /// Worker threads.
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
            while !w.state.stopping() {
                let busy = match catch_unwind(AssertUnwindSafe(|| w.step())) {
                    Ok(Ok(busy)) => busy,
                    // Once stopping, the database may be closed already: the error means
                    // nothing, and the lease was handed back.
                    Ok(Err(e)) => {
                        if !w.state.stopping() {
                            eprintln!("worker: {e:#}");
                        }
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

    /// Does one piece of work; false when there's none, or the worker should idle first.
    fn step(&mut self) -> Result<bool> {
        let claim = db::claim_book(&self.db(), now(), LEASE_SECS)?;
        if let Some(c) = claim {
            let done = match &c.work {
                Work::Plan {
                    ebook_files,
                    audiobook_files,
                } => self.plan(&c, ebook_files, audiobook_files),
                Work::Resolve { spec, progress } => self.resolve(&c, spec, *progress),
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
        // Timed for the logs: where the time between two books goes.
        let preparing = Instant::now();
        if let Err(e) = self.runner.prepare(&lease.job.book) {
            eprintln!(
                "{:?} ({}), attempt {}: {e:#}",
                lease.title, lease.book_id, lease.attempts
            );
            db::setup_failed(&mut self.db(), &lease, &format!("{e:#}"))?;
            // Idle before trying again, so a passing blip (DNS, a share) can clear.
            return Ok(false);
        }
        if preparing.elapsed() >= Duration::from_secs(1) {
            eprintln!(
                "{:?} ({}): loading the engine and the EPUB took {:.1} s",
                lease.title,
                lease.book_id,
                preparing.elapsed().as_secs_f32()
            );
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
        eprintln!("{:?} ({}): planning", c.title, c.id);
        let planning = Instant::now();
        let epub = ebook_files
            .iter()
            .find(|p| p.to_lowercase().ends_with(".epub"))
            .with_context(|| format!("no EPUB among the ebook files {ebook_files:?}"))?;
        let spec = BookSpec::read(&self.cfg.engine, &self.cfg.model, epub, audiobook_files)?;
        let at = self.policy.first_pass(spec.timeline().total_ms());
        eprintln!(
            "{:?} ({}): first pass, {} chunks; probing the audio and reading the EPUB took {:.1} s",
            c.title,
            c.id,
            at.len(),
            planning.elapsed().as_secs_f32()
        );
        db::save_plan(&mut self.db(), c, &spec, &at, self.policy.chunk_ms)?;
        Ok(())
    }

    /// A round is over: resolve everything sampled so far, store the map, and queue the
    /// next round while the policy asks for one.
    fn resolve(&mut self, c: &BookClaim, spec: &BookSpec, progress: Progress) -> Result<()> {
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
            progress,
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
            round.progress.stalled,
            &round.outcome,
            self.policy.chunk_ms,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use pipeline::AudioFile;
    use types::LibraryStatus;

    use super::*;
    use crate::tests::Lock;

    /// An unwritable model cache without the model: after its tries, the book stops once,
    /// needing attention with a reason that names the cache, and no other chunk is tried.
    #[test]
    fn a_model_that_cannot_download_stops_the_book_once() {
        let home = std::env::temp_dir().join(format!("earmark-worker-hf-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let _lock = Lock::new(&home, 0);
        // SAFETY: nextest runs each test in its own process, so no thread reads the
        // environment meanwhile. The endpoint is unreachable: nothing downloads.
        unsafe {
            std::env::set_var("HF_HOME", &home);
            std::env::set_var("HF_ENDPOINT", "http://127.0.0.1:9");
        }
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let c = db::claim_book(&conn, now(), LEASE_SECS).unwrap().unwrap();
        let spec = BookSpec {
            engine: "whisper-cpp".into(),
            model: "tiny.en".into(),
            language: "en".into(),
            epub: "/a.epub".into(),
            audio: vec![AudioFile {
                path: "/a.mp3".into(),
                ms: 60_000,
            }],
        };
        db::save_plan(&mut conn, &c, &spec, &[0, 20_000, 40_000], 20_000).unwrap();
        let mut w = Worker {
            state: AppState::new(conn, PathBuf::new(), crate::auth::Config::off()),
            cfg: Arc::new(Config {
                engine: spec.engine.clone(),
                model: spec.model.clone(),
                workers: 1,
            }),
            policy: Policy::default(),
            runner: Runner::default(),
        };
        let status = |w: &Worker| {
            db::book(&w.db(), db::FIRST_ADMIN, c.id)
                .unwrap()
                .unwrap()
                .book
                .status
        };
        for _ in 0..2 {
            w.step().unwrap();
            assert_eq!(status(&w), LibraryStatus::Processing, "tried again");
        }
        w.step().unwrap();
        assert!(
            db::lease_job(&w.db(), now(), LEASE_SECS).unwrap().is_none(),
            "nothing is left to try"
        );
        let detail = db::book(&w.db(), db::FIRST_ADMIN, c.id).unwrap().unwrap();
        assert_eq!(detail.book.status, LibraryStatus::NeedsAttention);
        let error = detail.error.unwrap();
        assert!(
            error.contains(&home.join("hub").display().to_string()),
            "{error}"
        );
        assert_eq!((detail.jobs.failed, detail.jobs.queued), (3, 0));
    }
}
