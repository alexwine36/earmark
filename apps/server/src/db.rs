//! SQLite: books with stable ids, their (mapped) files, processing state, block maps and
//! the chunk-job queue.

use std::{collections::HashSet, path::Path};

use engine::ChunkResult;
use resolver::BlockMap;
use rusqlite::{
    Connection, OptionalExtension, Row, ToSql, Transaction, params,
    types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, Type, ValueRef},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use types::{LibraryBook, LibraryStatus};

use crate::worker::ChunkJob;

/// A book's stable id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BookId(pub i64);

/// A chunk job's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobId(i64);

impl ToSql for BookId {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for BookId {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(v).map(Self)
    }
}

impl ToSql for JobId {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for JobId {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(v).map(Self)
    }
}

/// A book's processing state (`books.process`; NULL while a file is missing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    Queued,
    Processing,
    Ready,
    /// Shown as "needs attention", with `books.error`.
    Failed,
}

impl ToSql for Process {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match self {
            Self::Queued => "queued",
            Self::Processing => "processing",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
        .into())
    }
}

impl FromSql for Process {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        match v.as_str()? {
            "queued" => Ok(Self::Queued),
            "processing" => Ok(Self::Processing),
            "ready" => Ok(Self::Ready),
            "failed" => Ok(Self::Failed),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

/// Parses a JSON column; bad JSON is a database error, not a panic.
fn json<T: DeserializeOwned>(r: &Row, idx: usize) -> rusqlite::Result<T> {
    let s: String = r.get(idx)?;
    serde_json::from_str(&s)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, Box::new(e)))
}

/// A file path (mapped to our mount) and its size in bytes.
pub type File = (String, u64);

/// A paired book as sync stores it.
pub struct Book {
    /// Every Chaptarr id the book is known by; matching any of them keeps its stable id.
    pub keys: Vec<String>,
    pub title: String,
    pub author: String,
    pub ebook_files: Vec<File>,
    pub audiobook_files: Vec<File>,
}

/// A job that fails this many times (errors or expired leases) is given up on.
const MAX_ATTEMPTS: i64 = 3;

const VERSION: i64 = 1;
const SCHEMA: &str = "
CREATE TABLE books (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  author TEXT NOT NULL,
  -- Paths and sizes of the book's files; processing restarts when this changes.
  files_sig TEXT NOT NULL,
  -- NULL: not processing (a file is missing).
  process TEXT CHECK (process IN ('queued', 'processing', 'ready', 'failed')),
  -- A worker is planning or resolving the book until then (unix seconds).
  lease_until INTEGER,
  sync INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  -- The latest BlockMap as JSON, updated after every round.
  map TEXT
);
CREATE TABLE book_keys (
  key TEXT PRIMARY KEY,
  book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE
);
CREATE TABLE files (
  book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
  media_type TEXT NOT NULL CHECK (media_type IN ('ebook', 'audiobook')),
  path TEXT NOT NULL,
  size INTEGER NOT NULL
);
CREATE INDEX files_by_book ON files (book_id, media_type);
CREATE TABLE jobs (
  id INTEGER PRIMARY KEY,
  book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
  round INTEGER NOT NULL,
  -- ChunkJob as JSON: everything a worker needs.
  spec TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued', 'leased', 'done', 'failed')),
  lease_until INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0,
  -- ChunkResult as JSON when done; 'null' for silence.
  result TEXT,
  error TEXT
);
CREATE INDEX jobs_by_book ON jobs (book_id, state);
";

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != VERSION {
        // shortcut: no user data existed before v1, so any other version is recreated;
        // write real migrations once positions or settings are stored.
        conn.execute_batch(&format!(
            "BEGIN;
             DROP TABLE IF EXISTS jobs; DROP TABLE IF EXISTS files;
             DROP TABLE IF EXISTS book_keys; DROP TABLE IF EXISTS books;
             {SCHEMA}
             PRAGMA user_version = {VERSION};
             COMMIT;"
        ))?;
    }
    Ok(conn)
}

fn files_sig(b: &Book) -> String {
    let mut lines: Vec<String> = [("e", &b.ebook_files), ("a", &b.audiobook_files)]
        .iter()
        .flat_map(|(t, files)| files.iter().map(move |(p, s)| format!("{t}\t{s}\t{p}")))
        .collect();
    lines.sort();
    lines.join("\n")
}

/// Makes the library match `books`: a book keeps its id when any of its keys is already
/// known, books that are gone are deleted, and books that have both files and new or
/// changed ones are queued for processing.
pub fn replace_library(conn: &mut Connection, books: &[Book]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    let mut claimed = HashSet::new();
    let mut ids: Vec<Option<BookId>> = Vec::with_capacity(books.len());
    {
        let mut find = tx.prepare("SELECT book_id FROM book_keys WHERE key = ?1")?;
        for b in books {
            let mut id: Option<BookId> = None;
            for k in &b.keys {
                let found = find.query_row([k], |r| r.get(0)).optional()?;
                if let Some(f) = found.filter(|f| !claimed.contains(f)) {
                    id = Some(id.map_or(f, |i| i.min(f)));
                }
            }
            claimed.extend(id);
            ids.push(id);
        }
    }
    let existing: Vec<BookId> = tx
        .prepare("SELECT id FROM books")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in existing.iter().filter(|id| !claimed.contains(id)) {
        tx.execute("DELETE FROM books WHERE id = ?1", [id])?;
    }
    // Keys and files are derived from Chaptarr on every sync, so they're simply rewritten.
    tx.execute_batch("DELETE FROM book_keys; DELETE FROM files;")?;
    for (b, id) in books.iter().zip(ids) {
        let sig = files_sig(b);
        let (id, changed) = match id {
            Some(id) => {
                let (old_sig, process): (String, Option<Process>) = tx.query_row(
                    "SELECT files_sig, process FROM books WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                tx.execute(
                    "UPDATE books SET title = ?2, author = ?3, files_sig = ?4 WHERE id = ?1",
                    params![id, b.title, b.author, sig],
                )?;
                (id, old_sig != sig || process.is_none())
            }
            None => {
                tx.execute(
                    "INSERT INTO books (title, author, files_sig) VALUES (?1, ?2, ?3)",
                    params![b.title, b.author, sig],
                )?;
                (BookId(tx.last_insert_rowid()), true)
            }
        };
        for k in &b.keys {
            tx.execute(
                "INSERT OR IGNORE INTO book_keys (key, book_id) VALUES (?1, ?2)",
                params![k, id],
            )?;
        }
        for (media_type, files) in [("ebook", &b.ebook_files), ("audiobook", &b.audiobook_files)] {
            for (path, size) in files {
                tx.execute(
                    "INSERT INTO files (book_id, media_type, path, size) VALUES (?1, ?2, ?3, ?4)",
                    params![id, media_type, path, *size as i64],
                )?;
            }
        }
        let imported = !b.ebook_files.is_empty() && !b.audiobook_files.is_empty();
        if !imported {
            restart(&tx, id, None)?;
        } else if changed {
            restart(&tx, id, Some(Process::Queued))?;
        }
    }
    tx.commit()
}

/// Drops a book's jobs and map and sets its processing state.
fn restart(tx: &Transaction, id: BookId, process: Option<Process>) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM jobs WHERE book_id = ?1", [id])?;
    tx.execute(
        "UPDATE books SET process = ?2, lease_until = NULL, sync = 0, error = NULL, map = NULL
         WHERE id = ?1",
        params![id, process],
    )?;
    Ok(())
}

pub enum Requeue {
    Queued,
    NotFound,
    MissingFiles,
}

/// Processes a book again from scratch.
pub fn requeue(conn: &mut Connection, id: BookId) -> rusqlite::Result<Requeue> {
    let tx = conn.transaction()?;
    let Some(imported) = tx
        .query_row(
            "SELECT (SELECT count(DISTINCT media_type) FROM files WHERE book_id = ?1) = 2
             FROM books WHERE id = ?1",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .optional()?
    else {
        return Ok(Requeue::NotFound);
    };
    if !imported {
        return Ok(Requeue::MissingFiles);
    }
    restart(&tx, id, Some(Process::Queued))?;
    tx.commit()?;
    Ok(Requeue::Queued)
}

const BOOKS: &str = "
SELECT id, title, author,
  EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND media_type = 'ebook') AS e,
  EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND media_type = 'audiobook') AS a,
  process, sync
FROM books";

fn library_book(r: &rusqlite::Row) -> rusqlite::Result<LibraryBook> {
    let (e, a): (bool, bool) = (r.get(3)?, r.get(4)?);
    let process: Option<Process> = r.get(5)?;
    let status = match (e && a, process) {
        (false, _) => LibraryStatus::from_files(e, a),
        (true, None) => LibraryStatus::Imported,
        (true, Some(Process::Queued)) => LibraryStatus::Queued,
        (true, Some(Process::Processing)) => LibraryStatus::Processing,
        (true, Some(Process::Ready)) => LibraryStatus::Ready,
        (true, Some(Process::Failed)) => LibraryStatus::NeedsAttention,
    };
    Ok(LibraryBook {
        id: r.get::<_, i64>(0)?.to_string(),
        title: r.get(1)?,
        author: r.get(2)?,
        progress: 0,
        status,
        sync: r.get(6)?,
        chapters: Vec::new(),
    })
}

/// The library, books with more files first, then by title.
pub fn library(conn: &Connection) -> rusqlite::Result<Vec<LibraryBook>> {
    conn.prepare(&format!(
        "{BOOKS} ORDER BY e + a DESC, title COLLATE NOCASE"
    ))?
    .query_map([], library_book)?
    .collect()
}

/// A book with its processing detail.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookDetail {
    #[serde(flatten)]
    pub book: LibraryBook,
    /// The last processing error, if any.
    pub error: Option<String>,
    /// Refinement rounds so far (0 is the first pass).
    pub round: Option<i64>,
    pub jobs: JobCounts,
}

#[derive(Serialize, Default)]
pub struct JobCounts {
    pub queued: i64,
    pub leased: i64,
    pub done: i64,
    pub failed: i64,
}

pub fn book(conn: &Connection, id: BookId) -> rusqlite::Result<Option<BookDetail>> {
    let Some(book) = conn
        .query_row(&format!("{BOOKS} WHERE id = ?1"), [id], library_book)
        .optional()?
    else {
        return Ok(None);
    };
    let error = conn.query_row("SELECT error FROM books WHERE id = ?1", [id], |r| r.get(0))?;
    let round = conn.query_row(
        "SELECT max(round) FROM jobs WHERE book_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let mut jobs = JobCounts::default();
    let mut q =
        conn.prepare("SELECT state, count(*) FROM jobs WHERE book_id = ?1 GROUP BY state")?;
    for row in q.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
        let (state, n) = row?;
        match state.as_str() {
            "queued" => jobs.queued = n,
            "leased" => jobs.leased = n,
            "done" => jobs.done = n,
            _ => jobs.failed = n,
        }
    }
    Ok(Some(BookDetail {
        book,
        error,
        round,
        jobs,
    }))
}

/// The book's latest block map as stored JSON; outer `None` if there's no such book.
pub fn map(conn: &Connection, id: BookId) -> rusqlite::Result<Option<Option<String>>> {
    conn.query_row("SELECT map FROM books WHERE id = ?1", [id], |r| r.get(0))
        .optional()
}

/// Book-level work a worker has leased: plan the first pass, or resolve a finished round.
pub struct BookClaim {
    pub id: BookId,
    /// Proves the claim is still ours when writing back; a restart clears it.
    pub lease: i64,
    pub plan: bool,
    pub ebook_files: Vec<String>,
    pub audiobook_files: Vec<String>,
}

/// Leases a book that's queued, or processing with no jobs left to run.
pub fn claim_book(conn: &Connection, now: i64, ttl: i64) -> rusqlite::Result<Option<BookClaim>> {
    let lease = now + ttl;
    let Some((id, process)) = conn
        .query_row(
            "UPDATE books SET lease_until = ?2 WHERE id = (
               SELECT id FROM books
               WHERE (lease_until IS NULL OR lease_until < ?1)
                 AND (process = 'queued' OR (process = 'processing' AND NOT EXISTS (
                   SELECT 1 FROM jobs WHERE book_id = books.id AND state IN ('queued', 'leased'))))
               ORDER BY id LIMIT 1)
             RETURNING id, process",
            params![now, lease],
            |r| Ok((r.get::<_, BookId>(0)?, r.get::<_, Process>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let files = |media_type: &str| -> rusqlite::Result<Vec<String>> {
        conn.prepare("SELECT path FROM files WHERE book_id = ?1 AND media_type = ?2")?
            .query_map(params![id, media_type], |r| r.get(0))?
            .collect()
    };
    Ok(Some(BookClaim {
        id,
        lease,
        plan: process == Process::Queued,
        ebook_files: files("ebook")?,
        audiobook_files: files("audiobook")?,
    }))
}

/// Takes the claim back if it's still ours: false if the book was restarted meanwhile.
fn release(tx: &Transaction, c: &BookClaim) -> rusqlite::Result<bool> {
    Ok(tx.execute(
        "UPDATE books SET lease_until = NULL WHERE id = ?1 AND lease_until = ?2",
        params![c.id, c.lease],
    )? == 1)
}

fn insert_jobs(
    tx: &Transaction,
    book_id: BookId,
    round: i64,
    jobs: &[ChunkJob],
) -> rusqlite::Result<()> {
    let mut insert = tx.prepare("INSERT INTO jobs (book_id, round, spec) VALUES (?1, ?2, ?3)")?;
    for j in jobs {
        let spec = serde_json::to_string(j).expect("a job serializes");
        insert.execute(params![book_id, round, spec])?;
    }
    Ok(())
}

/// Stores the first pass's jobs and moves the book to processing.
pub fn save_plan(conn: &mut Connection, c: &BookClaim, jobs: &[ChunkJob]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if release(&tx, c)? {
        insert_jobs(&tx, c.id, 0, jobs)?;
        tx.execute(
            "UPDATE books SET process = ?2 WHERE id = ?1",
            params![c.id, Process::Processing],
        )?;
    }
    tx.commit()
}

/// Every job of the book with its round and result (`None` until done, or if it failed).
pub fn book_jobs(
    conn: &Connection,
    book_id: BookId,
) -> rusqlite::Result<Vec<(i64, ChunkJob, Option<ChunkResult>)>> {
    conn.prepare("SELECT round, spec, result FROM jobs WHERE book_id = ?1 ORDER BY id")?
        .query_map([book_id], |r| {
            let result = match r.get_ref(2)? {
                ValueRef::Null => None,
                _ => json(r, 2)?,
            };
            Ok((r.get(0)?, json(r, 1)?, result))
        })?
        .collect()
}

/// Stores a round's map, then queues the next round, or ends processing in `done`.
pub fn save_round(
    conn: &mut Connection,
    c: &BookClaim,
    map: &BlockMap,
    next: (i64, &[ChunkJob]),
    done: Option<(Process, Option<&str>)>,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if release(&tx, c)? {
        let json = serde_json::to_string(map).expect("a map serializes");
        tx.execute(
            "UPDATE books SET map = ?2, sync = ?3 WHERE id = ?1",
            params![c.id, json, map.synced_pct()],
        )?;
        insert_jobs(&tx, c.id, next.0, next.1)?;
        if let Some((process, error)) = done {
            tx.execute(
                "UPDATE books SET process = ?2, error = coalesce(?3, error) WHERE id = ?1",
                params![c.id, process, error],
            )?;
        }
    }
    tx.commit()
}

/// Planning or resolving failed: the book needs attention.
pub fn fail_book(conn: &mut Connection, c: &BookClaim, error: &str) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if release(&tx, c)? {
        tx.execute(
            "UPDATE books SET process = ?2, error = ?3 WHERE id = ?1",
            params![c.id, Process::Failed, error],
        )?;
    }
    tx.commit()
}

/// Leases the next runnable job: queued, or leased by a worker whose lease ran out (it
/// crashed or hung). Books go one at a time, so a book's refinement doesn't wait behind
/// every other book's first pass. Jobs out of attempts are failed first.
pub fn lease_job(
    conn: &Connection,
    now: i64,
    ttl: i64,
) -> rusqlite::Result<Option<(JobId, ChunkJob)>> {
    conn.execute(
        "UPDATE jobs SET state = 'failed', error = coalesce(error, 'the worker stopped responding')
         WHERE state = 'leased' AND lease_until < ?1 AND attempts >= ?2",
        params![now, MAX_ATTEMPTS],
    )?;
    conn.query_row(
        "UPDATE jobs SET state = 'leased', lease_until = ?2, attempts = attempts + 1 WHERE id = (
           SELECT id FROM jobs WHERE state = 'queued' OR (state = 'leased' AND lease_until < ?1)
           ORDER BY book_id, id LIMIT 1)
         RETURNING id, spec",
        params![now, now + ttl],
        |r| Ok((r.get(0)?, json(r, 1)?)),
    )
    .optional()
}

/// Posts a job's outcome. An error queues it again until it's out of attempts.
pub fn finish_job(
    conn: &Connection,
    id: JobId,
    outcome: Result<Option<ChunkResult>, String>,
) -> rusqlite::Result<()> {
    match outcome {
        Ok(result) => {
            let json = serde_json::to_string(&result).expect("a result serializes");
            conn.execute(
                "UPDATE jobs SET state = 'done', result = ?2, lease_until = NULL WHERE id = ?1",
                params![id, json],
            )?;
        }
        Err(e) => {
            conn.execute(
                "UPDATE jobs SET error = ?2, lease_until = NULL,
                   state = CASE WHEN attempts >= ?3 THEN 'failed' ELSE 'queued' END
                 WHERE id = ?1",
                params![id, e, MAX_ATTEMPTS],
            )?;
            // A job that's given up on shows on its book.
            conn.execute(
                "UPDATE books SET error = ?2
                 WHERE id = (SELECT book_id FROM jobs WHERE id = ?1 AND state = 'failed')",
                params![id, e],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn test_book(keys: &[&str], ebook: &[&str], audiobook: &[&str]) -> Book {
    let files = |p: &[&str]| p.iter().map(|s| (s.to_string(), 1)).collect();
    Book {
        keys: keys.iter().map(|s| s.to_string()).collect(),
        title: keys[0].to_uppercase(),
        author: "Author".into(),
        ebook_files: files(ebook),
        audiobook_files: files(audiobook),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(conn: &Connection) -> Vec<(String, LibraryStatus)> {
        library(conn)
            .unwrap()
            .into_iter()
            .map(|b| (b.title, b.status))
            .collect()
    }

    fn id_of(conn: &Connection, key: &str) -> BookId {
        conn.query_row("SELECT book_id FROM book_keys WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .unwrap()
    }

    fn job(book_id: BookId) -> ChunkJob {
        ChunkJob {
            book_id,
            at_ms: 1000,
            len_ms: 10_000,
            engine: "whisper-cpp".into(),
            model: "tiny.en".into(),
            language: "en".into(),
            epub: "/b.epub".into(),
            audio: vec![("/b.mp3".into(), 60_000)],
        }
    }

    #[test]
    fn upserts_deletes_and_queues() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book(&["a"], &["/a.epub"], &["/a1.mp3", "/a2.mp3"]),
                test_book(&["b"], &[], &[]),
            ],
        )
        .unwrap();
        assert_eq!(
            summary(&conn),
            [
                ("A".into(), LibraryStatus::Queued),
                ("B".into(), LibraryStatus::Wanted)
            ]
        );
        let mut a = test_book(&["a"], &["/a.epub"], &[]);
        a.title = "A renamed".into();
        replace_library(&mut conn, &[a, test_book(&["c"], &[], &["/c.m4b"])]).unwrap();
        assert_eq!(
            summary(&conn),
            [
                ("A renamed".into(), LibraryStatus::AudiobookMissing),
                ("C".into(), LibraryStatus::EbookMissing),
            ]
        );
        let files: i64 = conn
            .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(files, 2);
    }

    #[test]
    fn ids_are_stable_and_results_survive_sync() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        // The ebook arrives first, under its own provider id.
        replace_library(
            &mut conn,
            &[test_book(&["hc:1", "chaptarr:2"], &["/u.epub"], &[])],
        )
        .unwrap();
        let id = id_of(&conn, "hc:1");
        // The audiobook arrives with a different foreignBookId, paired via provider ids.
        let both = test_book(
            &["chaptarr:2", "chaptarr:5", "gr:9", "hc:1"],
            &["/u.epub"],
            &["/u.mp3"],
        );
        replace_library(&mut conn, std::slice::from_ref(&both)).unwrap();
        assert_eq!(id_of(&conn, "gr:9"), id);
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Queued);

        // Processing finishes; a resync with the same files keeps the result.
        conn.execute(
            "UPDATE books SET process = 'ready', map = '{}', sync = 90",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO jobs (book_id, round, spec, state) VALUES (?1, 0, '{}', 'done')",
            [id],
        )
        .unwrap();
        replace_library(&mut conn, &[both]).unwrap();
        let b = library(&conn).unwrap().remove(0);
        assert_eq!(
            (b.id, b.status, b.sync),
            (id.0.to_string(), LibraryStatus::Ready, 90)
        );
        assert_eq!(map(&conn, id).unwrap(), Some(Some("{}".into())));

        // The ebook record is replaced (new ids) and the audiobook re-encoded (new size):
        // same book, processed again.
        let mut changed = test_book(
            &["chaptarr:7", "chaptarr:5", "gr:9"],
            &["/u.epub"],
            &["/u.mp3"],
        );
        changed.audiobook_files[0].1 = 2;
        replace_library(&mut conn, &[changed]).unwrap();
        assert_eq!(id_of(&conn, "chaptarr:7"), id);
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Queued);
        assert_eq!(map(&conn, id).unwrap(), Some(None));
        let jobs: i64 = conn
            .query_row("SELECT count(*) FROM jobs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(jobs, 0);
    }

    #[test]
    fn expired_leases_are_retried_then_failed() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(&mut conn, &[test_book(&["a"], &["/a.epub"], &["/a.mp3"])]).unwrap();
        let id = id_of(&conn, "a");
        let tx = conn.transaction().unwrap();
        insert_jobs(&tx, id, 0, &[job(id)]).unwrap();
        tx.execute("UPDATE books SET process = 'processing'", [])
            .unwrap();
        tx.commit().unwrap();
        assert!(
            claim_book(&conn, 0, 10).unwrap().is_none(),
            "round still running"
        );

        let (j, spec) = lease_job(&conn, 0, 10).unwrap().unwrap();
        assert_eq!(spec.at_ms, 1000);
        assert!(lease_job(&conn, 5, 10).unwrap().is_none(), "still leased");
        // The worker died: the lease runs out and another worker gets the job.
        assert_eq!(lease_job(&conn, 11, 10).unwrap().unwrap().0, j);
        finish_job(&conn, j, Err("ffmpeg failed".into())).unwrap();
        assert_eq!(lease_job(&conn, 12, 10).unwrap().unwrap().0, j);
        // Third attempt expires too: given up.
        assert!(lease_job(&conn, 100, 10).unwrap().is_none());
        let detail = book(&conn, id).unwrap().unwrap();
        assert_eq!((detail.jobs.failed, detail.jobs.queued), (1, 0));

        // The round is over (failed jobs count as done): the book is ready to resolve.
        let claim = claim_book(&conn, 100, 10).unwrap().unwrap();
        assert!(!claim.plan);
    }

    #[test]
    fn old_schema_is_recreated() {
        let path = std::env::temp_dir().join(format!("read-sync-db-{}.db", std::process::id()));
        std::fs::remove_file(&path).ok();
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(
                "CREATE TABLE books (id TEXT PRIMARY KEY, title TEXT NOT NULL, author TEXT NOT NULL);
                 CREATE TABLE files (book_id TEXT NOT NULL REFERENCES books(id), media_type TEXT, path TEXT);
                 INSERT INTO books VALUES ('hc:1', 'Old', 'A');
                 INSERT INTO files VALUES ('hc:1', 'ebook', '/a.epub');",
            )
            .unwrap();
        }
        let mut conn = open(&path).unwrap();
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, VERSION);
        assert!(library(&conn).unwrap().is_empty());
        replace_library(&mut conn, &[test_book(&["hc:1"], &["/a.epub"], &[])]).unwrap();
        drop(conn);
        // Reopening at the current version keeps the data.
        assert_eq!(library(&open(&path).unwrap()).unwrap().len(), 1);
        std::fs::remove_file(&path).ok();
    }
}
