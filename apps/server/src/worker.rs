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
use types::DensePass;

use crate::{
    AppState,
    db::{self, BookClaim, Update, Work},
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
    /// Run the dense pass of ready books (`DENSE_PASS`).
    pub dense: bool,
    /// The dense pass waits while the 1-minute load average is above this share of the host's
    /// CPUs (`DENSE_MAX_LOAD`; Linux only).
    pub max_load: f64,
}

impl Config {
    /// Whether the dense pass runs, at `load` (`load()`).
    pub fn dense_pass(&self, load: Option<f64>) -> DensePass {
        match load {
            _ if !self.dense => DensePass::Off,
            Some(load) if load >= self.max_load => DensePass::Paused {
                load,
                limit: self.max_load,
            },
            _ => DensePass::On,
        }
    }
}

/// The 1-minute load average per CPU, where the system says (Linux).
pub fn load() -> Option<f64> {
    let avg = std::fs::read_to_string("/proc/loadavg").ok()?;
    per_cpu(
        &avg,
        &std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default(),
    )
}

/// `loadavg` shared by the host's CPUs from `cpuinfo`: the load is the host's even in a
/// container limited to fewer CPUs, which `available_parallelism` (the fallback) follows.
fn per_cpu(loadavg: &str, cpuinfo: &str) -> Option<f64> {
    let cpus = match cpuinfo
        .lines()
        .filter(|l| l.starts_with("processor"))
        .count()
    {
        0 => std::thread::available_parallelism().ok()?.get(),
        n => n,
    };
    Some(loadavg.split_whitespace().next()?.parse::<f64>().ok()? / cpus as f64)
}

pub fn spawn(state: Arc<AppState>, cfg: Config) {
    let _ = state.worker.set(cfg.clone());
    let cfg = Arc::new(cfg);
    for _ in 0..cfg.workers {
        let (state, cfg) = (state.clone(), cfg.clone());
        // Built on its own thread: engines aren't `Send`.
        std::thread::spawn(move || {
            let mut w = Worker {
                policy: Policy {
                    dense: cfg.dense,
                    ..Policy::default()
                },
                state,
                cfg,
                runner: Runner::default(),
                load,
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
    /// `load`, or a stand-in in tests.
    load: fn() -> Option<f64>,
}

impl Worker {
    fn db(&self) -> MutexGuard<'_, Connection> {
        self.state.db()
    }

    /// Whether the dense pass may run: the machine isn't busy.
    fn quiet(&self) -> bool {
        !matches!(self.cfg.dense_pass((self.load)()), DensePass::Paused { .. })
    }

    /// Does one piece of work; false when there's none, or the worker should idle first.
    /// The dense pass's comes last, while the machine is quiet: its next chunk, else its
    /// next round. So a book's chunks are handed out before another book's round starts,
    /// though with several workers two books' passes can overlap.
    fn step(&mut self) -> Result<bool> {
        let claim = db::claim_book(&self.db(), now(), LEASE_SECS)?;
        if let Some(c) = claim {
            return self.book(&c);
        }
        let mut lease = db::lease_job(&self.db(), now(), LEASE_SECS)?;
        if lease.is_none() && self.policy.dense && self.quiet() {
            lease = db::lease_dense(&self.db(), now(), LEASE_SECS)?;
            if lease.is_none() {
                let claim = db::claim_dense(&self.db(), now(), LEASE_SECS)?;
                return claim.map_or(Ok(false), |c| self.book(&c));
            }
        }
        let Some(lease) = lease else {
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
        if db::finish_job(&self.db(), lease.id, outcome)? {
            eprintln!(
                "{:?} ({}): a chunk failed {} times, so its dense pass ends and the sync stays",
                lease.title, lease.book_id, lease.attempts
            );
        }
        Ok(true)
    }

    /// Does book-level work: plans the book or resolves its round.
    fn book(&mut self, c: &BookClaim) -> Result<bool> {
        let done = match &c.work {
            Work::Plan {
                ebook_files,
                audiobook_files,
            } => self.plan(c, ebook_files, audiobook_files),
            Work::Resolve {
                spec,
                progress,
                update,
            } => self.resolve(c, spec, *progress, *update),
        };
        if let Err(e) = done {
            eprintln!("{:?} ({}): {e:#}", c.title, c.id);
            db::fail_book(&mut self.db(), c, &format!("{e:#}"))?;
        }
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
    /// next round while the policy asks for one. With `update`, a ready book's sync is out of
    /// date: its map is rebuilt from what was sampled, searched again first for
    /// `Update::Search`, and nothing more is sampled.
    fn resolve(
        &mut self,
        c: &BookClaim,
        spec: &BookSpec,
        progress: Progress,
        update: Option<Update>,
    ) -> Result<()> {
        let started = Instant::now();
        let mut jobs = db::round_inputs(&self.db(), c.id)?;
        let book = self.runner.book(&spec.epub)?;
        if update == Some(Update::Search) {
            for r in jobs.iter_mut().filter_map(|j| j.2.as_mut()) {
                r.search(&book.index);
            }
            // Before the map: if that fails, the next try needn't search again.
            db::save_search(&mut self.state.db(), c, &jobs)?;
        }
        let sampled: Vec<u64> = jobs.iter().map(|j| j.1).collect();
        let samples: Vec<Sample> = jobs
            .iter()
            .filter_map(|j| j.2.as_ref().map(Sample::from))
            .collect();
        let mut round = pipeline::round(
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
            Outcome::Dense { at, covered_pct } => {
                format!(
                    "dense pass {covered_pct}% covered, {} more chunks",
                    at.len()
                )
            }
            done => format!("{done:?}"),
        };
        let done = update.map_or("round resolved".into(), |u| {
            format!(
                "sync updated ({u:?}) in {:.1} s",
                started.elapsed().as_secs_f32()
            )
        });
        eprintln!(
            "{:?} ({}): {done}, {} anchors, {}% synced, {next}",
            c.title,
            c.id,
            round.resolution.anchors.len(),
            round.map.synced_pct(),
        );
        if update.is_some() {
            // An update samples nothing more for the sync: a map-level change that wanted
            // more audio needed a transcript-level bump.
            anyhow::ensure!(
                round.outcome != Outcome::NoMatch,
                "the rebuilt sync found none of the text, so the sync it had stays"
            );
            if update == Some(Update::Dense) {
                let kept = db::map(&self.db(), c.id)?.flatten().unwrap_or_default();
                let kept: types::BlockMap = serde_json::from_str(&kept)?;
                anyhow::ensure!(
                    round.map.synced_pct() >= kept.synced_pct()
                        && round.map.anchors.len() >= kept.anchors.len(),
                    "the dense pass's map was worse ({} anchors, {}% synced, against {}, {}%), \
                     so the sync it had stays and the pass ends",
                    round.map.anchors.len(),
                    round.map.synced_pct(),
                    kept.anchors.len(),
                    kept.synced_pct()
                );
            }
            if let Outcome::More(_) = round.outcome {
                round.outcome = pipeline::synced(
                    &self.policy,
                    &round.resolution,
                    &sampled,
                    spec.timeline().total_ms(),
                );
            }
        }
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
    use types::{BlockMap, JobKind, LibraryStatus, RunOutcome};

    use super::*;
    use crate::tests::Lock;

    fn worker(conn: Connection) -> Worker {
        Worker {
            state: AppState::new(conn, PathBuf::new(), crate::auth::Config::off()),
            cfg: Arc::new(Config {
                engine: "whisper-cpp".into(),
                model: "tiny.en".into(),
                workers: 1,
                dense: false,
                max_load: 0.5,
            }),
            policy: Policy::default(),
            runner: Runner::default(),
            load: || None,
        }
    }

    /// A spec as `worker()` plans it: one audio file of `ms`.
    fn spec(epub: &str, mp3: &str, ms: u64) -> BookSpec {
        BookSpec {
            engine: "whisper-cpp".into(),
            model: "tiny.en".into(),
            language: "en".into(),
            epub: epub.into(),
            audio: vec![AudioFile {
                path: mp3.into(),
                ms,
            }],
        }
    }

    /// Claims and plans the next queued book, with one chunk of 1 s that heard "First
    /// words." and found `hit`.
    fn heard(conn: &mut Connection, epub: &str, mp3: &str, hit: Option<index::Hit>) -> BookClaim {
        let c = db::claim_book(conn, now(), LEASE_SECS).unwrap().unwrap();
        db::save_plan(conn, &c, &spec(epub, mp3, 1_000), &[0], 1_000).unwrap();
        let l = db::lease_job(conn, now(), LEASE_SECS).unwrap().unwrap();
        db::finish_job(conn, l.id, Ok(Some(chunk(0, 1_000, hit)))).unwrap();
        c
    }

    /// A chunk at `start_ms` that heard "First words." and found `hit`.
    fn chunk(start_ms: u64, dur_ms: u64, hit: Option<index::Hit>) -> pipeline::ChunkResult {
        pipeline::ChunkResult {
            start_ms,
            dur_ms,
            text: "First words.".into(),
            hit,
            decode_ms: 0,
            transcribe_ms: 0,
        }
    }

    /// Settings › Server › Jobs' Recent: each finished run's kind and outcome, newest first.
    fn recent(w: &Worker) -> Vec<(JobKind, RunOutcome)> {
        let runs = db::recent_runs(&w.db()).unwrap();
        runs.into_iter().map(|r| (r.kind, r.outcome)).collect()
    }

    fn status(w: &Worker, id: db::BookId) -> LibraryStatus {
        db::book(&w.db(), db::FIRST_ADMIN, id)
            .unwrap()
            .unwrap()
            .book
            .status
    }

    /// #27: the step that ends a book's last round asks for no idle, and the next step
    /// plans the queued book, so it starts at once.
    #[test]
    fn the_step_after_a_ready_round_plans_the_next_queued_book() {
        let dir = std::env::temp_dir().join(format!("earmark-next-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = |name: &str| dir.join(name).to_str().unwrap().to_string();
        for name in ["a.epub", "b.epub"] {
            crate::tests::tiny_epub(&dir.join(name), "First words.", b"PNG");
        }
        audio::ffmpeg(|c| {
            c.args([
                "-f",
                "lavfi",
                "-t",
                "0.1",
                "-i",
                "anullsrc=r=8000:cl=mono",
                "-y",
            ])
            .arg(dir.join("b.mp3"))
        })
        .unwrap();
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        let books = [
            db::test_book("a", &[&p("a.epub")], &[&p("a.mp3")]),
            db::test_book("b", &[&p("b.epub")], &[&p("b.mp3")]),
        ];
        db::replace_library(&mut conn, &books).unwrap();
        // a is planned and its only chunk heard the book's words: its round ends Ready.
        let hit = index::Hit {
            block: 1,
            offset: 0,
            score: 1.0,
        };
        let a = heard(&mut conn, &p("a.epub"), &p("a.mp3"), Some(hit));
        let mut w = worker(conn);
        assert!(w.step().unwrap(), "busy: no idle after a's last round");
        assert_eq!(status(&w, a.id), LibraryStatus::Ready);
        assert!(w.step().unwrap());
        let b = db::lease_job(&w.db(), now(), LEASE_SECS)
            .unwrap()
            .expect("b's first pass");
        assert_eq!(b.job.book.audio[0].path, p("b.mp3"));
    }

    const OLD_MAP: &str = r#"{"blocks":[],"anchors":[]}"#;

    /// #141: a ready book whose sync (`OLD_MAP`) is out of date is updated in one step,
    /// without a chunk job: at the text level its stored transcript is searched again, at
    /// the map level not. `column` is the version that's behind; `epub` the book's file,
    /// read only if it's there. The book's map, its one result's hit, and whether the next
    /// start updates it again.
    fn updated(
        column: &str,
        epub: &str,
    ) -> (String, Option<index::Hit>, bool, Vec<(JobKind, RunOutcome)>) {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book("a", &[epub], &["/a.mp3"])]).unwrap();
        // Heard the book's words, but its hit (from an older text) is lost.
        let c = heard(&mut conn, epub, "/a.mp3", None);
        conn.execute(
            &format!("UPDATE books SET process = 'ready', map = ?1, {column} = 0"),
            [OLD_MAP],
        )
        .unwrap();
        db::mark_outdated(&mut conn).unwrap();
        let mut w = worker(conn);
        assert!(w.step().unwrap());
        assert!(
            db::lease_job(&w.db(), now(), LEASE_SECS).unwrap().is_none(),
            "no chunk job"
        );
        // An update never leaves a book worse: it's ready whatever happened.
        assert_eq!(status(&w, c.id), LibraryStatus::Ready);
        let map = db::map(&w.db(), c.id).unwrap().unwrap().unwrap();
        let jobs = db::round_inputs(&w.db(), c.id).unwrap();
        assert_eq!(jobs.len(), 1, "nothing more sampled");
        assert!(
            db::claim_book(&w.db(), now(), LEASE_SECS)
                .unwrap()
                .is_none(),
            "not tried again until the next start"
        );
        let recent = recent(&w);
        let again = db::mark_outdated(&mut w.db()).unwrap() > 0;
        (map, jobs[0].2.as_ref().unwrap().hit, again, recent)
    }

    /// A temporary EPUB of "First words.", for `updated`.
    fn epub(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("earmark-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let epub = dir.join("a.epub");
        crate::tests::tiny_epub(&epub, "First words.", b"PNG");
        epub.to_str().unwrap().to_string()
    }

    #[test]
    fn an_out_of_date_map_is_rebuilt_from_stored_results() {
        let (map, hit, again, recent) = updated("text_version", &epub("text"));
        let map: BlockMap = serde_json::from_str(&map).unwrap();
        assert_eq!((map.anchors.len(), hit.is_some(), again), (1, true, false));
        assert_eq!(recent, [(JobKind::UpdateText, RunOutcome::Updated)]);
    }

    /// A rebuilt map that finds nothing (here, at the map level, the stored hit is lost)
    /// doesn't replace the sync the book had.
    #[test]
    fn an_update_that_finds_nothing_keeps_the_sync() {
        let (map, hit, again, recent) = updated("map_version", &epub("map"));
        assert_eq!((map.as_str(), hit, again), (OLD_MAP, None, true));
        assert_eq!(recent, [(JobKind::UpdateMap, RunOutcome::Kept)]);
    }

    /// An update that fails (the library's share isn't mounted yet) leaves the book ready
    /// with its sync, for the next start.
    #[test]
    fn an_update_that_fails_keeps_the_book_ready() {
        let (map, _, again, _) = updated("map_version", "/not/mounted/a.epub");
        assert_eq!((map.as_str(), again), (OLD_MAP, true));
    }

    /// A book synced after its first pass, which heard its start, with the dense pass on:
    /// its first round of 5 chunks is queued.
    fn dense_book(name: &str) -> (Worker, db::BookId) {
        let epub = epub(name);
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book("a", &[&epub], &["/a.mp3"])]).unwrap();
        let c = db::claim_book(&conn, now(), LEASE_SECS).unwrap().unwrap();
        db::save_plan(&mut conn, &c, &spec(&epub, "/a.mp3", 60_000), &[0], 10_000).unwrap();
        let mut w = worker(conn);
        (w.policy.dense, w.policy.patience) = (true, 0);
        Arc::get_mut(&mut w.cfg).unwrap().dense = true;
        hear(&w, 0, Some(0));
        assert!(w.step().unwrap());
        assert_eq!(
            (status(&w, c.id), anchors(&w, c.id)),
            (LibraryStatus::Ready, 1)
        );
        (w, c.id)
    }

    /// Leases the next chunk, at `at`, and posts that it heard the book at `offset`.
    fn hear(w: &Worker, at: u64, offset: Option<u32>) {
        let l = db::lease_job(&w.db(), now(), LEASE_SECS).unwrap();
        let l = l.or_else(|| db::lease_dense(&w.db(), now(), LEASE_SECS).unwrap());
        let l = l.unwrap();
        assert_eq!(l.job.at_ms, at);
        let hit = offset.map(|offset| index::Hit {
            block: 1,
            offset,
            score: 1.0,
        });
        db::finish_job(&w.db(), l.id, Ok(Some(chunk(at, 10_000, hit)))).unwrap();
    }

    fn anchors(w: &Worker, id: db::BookId) -> usize {
        let map = db::map(&w.db(), id).unwrap().unwrap().unwrap();
        serde_json::from_str::<BlockMap>(&map)
            .unwrap()
            .anchors
            .len()
    }

    /// #145: with the dense pass on, a ready book's sync keeps improving from the audio
    /// between its samples, staying ready; while the machine is busy, it waits.
    #[test]
    fn a_dense_round_adds_anchors_and_keeps_the_book_ready() {
        let (mut w, id) = dense_book("dense");
        let detail = db::book(&w.db(), db::FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!((detail.improving, detail.jobs.queued), (Some(16), 5));
        w.load = || Some(1.0);
        assert!(!w.step().unwrap(), "busy: it waits");
        let detail = db::book(&w.db(), db::FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!(detail.jobs.queued, 5, "nothing leased");
        w.load = || Some(0.1);
        // The farthest from the anchor at 0 first.
        for (i, at) in [50_000, 40_000, 30_000, 20_000, 10_000]
            .into_iter()
            .enumerate()
        {
            hear(&w, at, Some(5 - i as u32));
        }
        assert!(w.step().unwrap());
        assert_eq!((status(&w, id), anchors(&w, id)), (LibraryStatus::Ready, 6));
        let detail = db::book(&w.db(), db::FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!((detail.improving, detail.jobs.queued), (None, 0), "covered");
        assert!(!w.step().unwrap(), "done");
        assert_eq!(
            recent(&w),
            [
                (JobKind::Dense, RunOutcome::Updated),
                (JobKind::FirstPass, RunOutcome::Ready)
            ]
        );
        let runs = db::recent_runs(&w.db()).unwrap();
        assert!(runs.iter().all(|r| r.started_at.is_some()), "{runs:?}");
    }

    /// A dense round never leaves a book worse: a map with fewer anchors than the one it
    /// would replace isn't stored, and the pass ends without an error.
    #[test]
    fn a_worse_dense_round_keeps_the_sync() {
        let (mut w, id) = dense_book("worse");
        // The sync it has knows one anchor more than the audio will give.
        let map = db::map(&w.db(), id).unwrap().unwrap().unwrap();
        let mut map: BlockMap = serde_json::from_str(&map).unwrap();
        map.anchors.push(map.anchors[0]);
        w.db()
            .execute(
                "UPDATE books SET map = ?2 WHERE id = ?1",
                rusqlite::params![id, serde_json::to_string(&map).unwrap()],
            )
            .unwrap();
        for at in [50_000, 40_000, 30_000, 20_000, 10_000] {
            hear(&w, at, None);
        }
        assert!(w.step().unwrap());
        assert_eq!(anchors(&w, id), 2, "the sync it had");
        let detail = db::book(&w.db(), db::FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!(
            (detail.book.status, detail.error, detail.improving),
            (LibraryStatus::Ready, None, None)
        );
        assert!(!w.step().unwrap(), "the pass ended");
        let refused = &db::recent_runs(&w.db()).unwrap()[0];
        assert_eq!(
            (refused.kind, refused.outcome),
            (JobKind::Dense, RunOutcome::Kept)
        );
        assert!(refused.error.as_ref().unwrap().contains("worse"));
    }

    /// A dense chunk that keeps failing (the audio moved since the sync) ends the pass
    /// quietly: the book's sync is fine, so it shows no error.
    #[test]
    fn a_failing_dense_chunk_ends_the_pass_quietly() {
        let (w, id) = dense_book("failing");
        let ended = (0..15).any(|_| {
            let l = db::lease_dense(&w.db(), now(), LEASE_SECS)
                .unwrap()
                .unwrap();
            db::finish_job(&w.db(), l.id, Err("no such file".into())).unwrap()
        });
        assert!(ended);
        let detail = db::book(&w.db(), db::FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!(
            (detail.book.status, detail.error, detail.improving),
            (LibraryStatus::Ready, None, None)
        );
        assert_eq!(detail.jobs.queued, 0);
        assert_eq!(recent(&w)[0], (JobKind::Dense, RunOutcome::Kept));
        assert!(
            db::claim_dense(&w.db(), now(), LEASE_SECS)
                .unwrap()
                .is_none()
        );
    }

    /// The load is the host's, so it's shared by the host's CPUs, not a container's limit.
    #[test]
    fn the_load_is_shared_by_the_hosts_cpus() {
        let cpuinfo = "processor\t: 0\nmodel name\t: x\n\nprocessor\t: 1\n\nprocessor\t: 2\n\nprocessor\t: 3\n";
        assert_eq!(per_cpu("2.00 1.50 1.00 3/200 4242\n", cpuinfo), Some(0.5));
        assert_eq!(per_cpu("", cpuinfo), None);
    }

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
        let spec = spec("/a.epub", "/a.mp3", 60_000);
        db::save_plan(&mut conn, &c, &spec, &[0, 20_000, 40_000], 20_000).unwrap();
        let mut w = worker(conn);
        for _ in 0..2 {
            w.step().unwrap();
            assert_eq!(status(&w, c.id), LibraryStatus::Processing, "tried again");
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
        assert_eq!(recent(&w), [(JobKind::FirstPass, RunOutcome::Failed)]);
    }
}
