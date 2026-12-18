//! SQLite: books with stable ids, their (mapped) files, processing state, block maps and
//! the chunk-job queue. Only leasing and SQL live here; the work is `pipeline`'s.

use std::{
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    path::Path,
};

use library::Book;
use pipeline::{
    AudioFile, BookSpec, ChunkJob, ChunkResult, MAP_VERSION, Outcome, TEXT_VERSION,
    TRANSCRIPT_VERSION,
};
use resolver::Progress;
use rusqlite::{
    Connection, OptionalExtension, Row, ToSql, Transaction, params,
    types::{FromSql, FromSqlError, FromSqlResult, ToSqlOutput, Type, ValueRef},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use types::{
    Action, AdminUser, ApiKey, AudioChapter, AuditEntry, BlockMap, BookDetail, Bookmark, Device,
    Job, JobCounts, JobKind, LibraryBook, LibraryStatus, Match, MatchState, Me, Mode, NewBookmark,
    Position, Role, Run, RunOutcome, Tint,
};

/// A book's stable id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BookId(pub i64);

impl std::fmt::Display for BookId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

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

/// User 1: the first admin, a placeholder without a username until setup completes it.
/// With `AUTH_DISABLED` every request is theirs.
pub const FIRST_ADMIN: i64 = 1;

/// A book's processing state (`books.process`; NULL while a file is missing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    Queued,
    Processing,
    Ready,
    /// Shown as "needs attention", with `books.error`.
    Failed,
}

/// How each state is stored; the only place the strings appear outside SQL text.
const PROCESS: [(Process, &str); 4] = [
    (Process::Queued, "queued"),
    (Process::Processing, "processing"),
    (Process::Ready, "ready"),
    (Process::Failed, "failed"),
];

impl ToSql for Process {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        let (_, s) = PROCESS
            .iter()
            .find(|(p, _)| p == self)
            .expect("every state is in PROCESS");
        Ok((*s).into())
    }
}

impl FromSql for Process {
    fn column_result(v: ValueRef<'_>) -> FromSqlResult<Self> {
        let s = v.as_str()?;
        PROCESS
            .iter()
            .find(|(_, name)| *name == s)
            .map(|(p, _)| *p)
            .ok_or(FromSqlError::InvalidType)
    }
}

/// Parses stored JSON; bad JSON is a database error, not a panic.
fn parse<T: DeserializeOwned>(s: &str, idx: usize) -> rusqlite::Result<T> {
    serde_json::from_str(s)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, Box::new(e)))
}

fn json<T: DeserializeOwned>(r: &Row, idx: usize) -> rusqlite::Result<T> {
    parse(&r.get::<_, String>(idx)?, idx)
}

fn to_json<T: Serialize>(v: &T) -> rusqlite::Result<String> {
    serde_json::to_string(v).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// A job that fails this many times (errors or expired leases) is given up on.
const MAX_ATTEMPTS: i64 = 3;

/// SQL: job `j` can be leased now (`?1` is now): queued, or leased by a worker whose lease
/// ran out.
macro_rules! runnable {
    () => {
        "j.state IN ('queued', 'leased') AND (j.state = 'queued' OR j.lease_until < ?1)"
    };
}

/// SQL: book `$b` has work: processing, an out-of-date sync, or a dense pass running. As
/// the `books_active` index has it.
macro_rules! active {
    ($b:literal) => {
        concat!(
            $b,
            ".process IN ('queued', 'processing') OR ",
            $b,
            ".update_level IS NOT NULL
               OR ",
            $b,
            ".process = 'ready' AND ",
            $b,
            ".dense < 100"
        )
    };
}

/// SQL: the priority of book `$b`'s work, the first leased first: 0 for its first pass and
/// rounds, or Sync again; 1 for an update of its out-of-date sync; 2 for its dense pass.
macro_rules! priority {
    ($b:literal) => {
        concat!(
            "CASE WHEN ",
            $b,
            ".update_level IS NOT NULL THEN 1 WHEN ",
            $b,
            ".process = 'ready' THEN 2 ELSE 0 END"
        )
    };
}

/// SQL: the order `claim` takes books of one priority in: those processing first, as they
/// were started.
macro_rules! claim_order {
    ($b:literal) => {
        concat!($b, ".process = 'queued', ", $b, ".id")
    };
}

/// SQL: the share of book `$b`'s audio its dense pass has checked, in percent, from its
/// first round until it's covered; NULL otherwise (`BookDetail::improving`).
macro_rules! improving {
    ($b:literal) => {
        concat!("iif(", $b, ".dense BETWEEN 1 AND 99, ", $b, ".dense, NULL)")
    };
}

/// The v2 schema, frozen. Databases older than v2 held only derived data and are recreated
/// at v2; from v2 on, `MIGRATIONS` upgrade them step by step, keeping user data.
const SCHEMA_V2: &str = "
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
  -- BookSpec as JSON, from planning: the part every chunk job of the book shares.
  spec TEXT,
  sync INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  -- The latest BlockMap as JSON, updated after every round.
  map TEXT
);
-- claim_book only looks at books with work left.
CREATE INDEX books_active ON books (id) WHERE process IN ('queued', 'processing');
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
  at_ms INTEGER NOT NULL,
  len_ms INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'queued' CHECK (state IN ('queued', 'leased', 'done', 'failed')),
  lease_until INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0,
  -- ChunkResult as JSON when done; 'null' for silence.
  result TEXT,
  error TEXT
);
CREATE INDEX jobs_by_book ON jobs (book_id);
-- Leasing and \"is the round over?\" are each one seek.
CREATE INDEX jobs_pending ON jobs (book_id, id) WHERE state IN ('queued', 'leased');
";

/// `MIGRATIONS[i]` takes the schema from version `2 + i` to `3 + i`. Append only; never
/// edit a step that has shipped.
const MIGRATIONS: &[&str] = &[
    // v3: reading positions, the first user data. Not touched by sync or reprocessing;
    // gone only with the book itself.
    "CREATE TABLE positions (
       book_id INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
       block_id TEXT NOT NULL,
       ms INTEGER NOT NULL,
       mode TEXT NOT NULL CHECK (mode IN ('read', 'listen')),
       -- Unix ms, from the client.
       updated_at INTEGER NOT NULL
     );",
    // v4: the audio files in play order with durations (`[AudioFile]` as JSON), probed when
    // first needed so a queued book can be listened to; planned books already know them.
    "ALTER TABLE books ADD COLUMN audio TEXT;
     UPDATE books SET audio = json_extract(spec, '$.audio') WHERE spec IS NOT NULL;",
    // v5: maps stored before `MappedBlock` gained `earlyMs` and `between` lack the guessed
    // blocks' bounds, so those books are processed again (as `restart` does, keeping the
    // probed audio, which hasn't changed). Positions are untouched.
    "DELETE FROM jobs WHERE book_id IN (
       SELECT id FROM books WHERE map IS NOT NULL AND instr(map, '\"earlyMs\"') = 0);
     UPDATE books SET process = 'queued', lease_until = NULL, spec = NULL, sync = 0,
       error = NULL, map = NULL
     WHERE map IS NOT NULL AND instr(map, '\"earlyMs\"') = 0 AND process IS NOT NULL;",
    // v6: the library is scanned from folders instead of synced from Chaptarr. Books are
    // known by their files' paths, so a book whose files haven't moved keeps its id, map and
    // position; the rest are replaced on the first scan. `matched` is the scan's `Match` as
    // JSON; `decisions` the user's review decisions (`library::Decision` as JSON), oldest
    // first.
    "DELETE FROM book_keys;
     INSERT OR IGNORE INTO book_keys (key, book_id) SELECT path, book_id FROM files;
     ALTER TABLE books ADD COLUMN matched TEXT NOT NULL
       DEFAULT '{\"state\":\"confident\",\"reasons\":[],\"sources\":[]}';
     CREATE TABLE decisions (id INTEGER PRIMARY KEY, decision TEXT NOT NULL);",
    // v7: covers from the files. `cover_sig` names the files last looked in (paths, sizes,
    // mtimes), so a cover is looked for again only when they change; `tint` is the found
    // cover's `Tint` as JSON, NULL when the files have none. The images are under
    // DATA_DIR/covers/<id>/.
    "ALTER TABLE books ADD COLUMN cover_sig TEXT;
     ALTER TABLE books ADD COLUMN tint TEXT;",
    // v8: how far through the text a position is, 0–100, for books without audio, whose
    // progress can't come from audio time. NULL where it isn't known (older positions).
    "ALTER TABLE positions ADD COLUMN text_pct INTEGER;",
    // v9: where a position is (`Place` as JSON, from the client), for the library's words;
    // and the audiobook's chapters (`[AudioChapter]` as JSON), probed when first needed.
    // NULL where they aren't known yet.
    "ALTER TABLE positions ADD COLUMN place TEXT;
     ALTER TABLE books ADD COLUMN audio_chapters TEXT;",
    // v10: the first author as the book sorts them (an EPUB's `file-as`); NULL when its
    // files don't say, until the next scan reads them.
    // A key that is another path of a file (a hardlink) names that file's path in `file`,
    // so it stays one after the path is gone.
    "ALTER TABLE books ADD COLUMN author_sort TEXT;
     ALTER TABLE book_keys ADD COLUMN file TEXT;",
    // v11: how many rounds in a row found no new anchor (`Progress::stalled`).
    "ALTER TABLE books ADD COLUMN stalled INTEGER NOT NULL DEFAULT 0;",
    // v12: accounts (docs/auth.md). User 1 is the first admin: a placeholder (no username)
    // until setup or the env bootstrap completes it. Existing positions become its.
    // `preferences` is a JSON object of the client's stores, opaque to the server.
    "CREATE TABLE users (
       id INTEGER PRIMARY KEY,
       username TEXT UNIQUE COLLATE NOCASE,
       email TEXT,
       -- argon2id PHC string; NULL: no local password.
       password_hash TEXT,
       role TEXT NOT NULL CHECK (role IN ('admin', 'user')),
       disabled INTEGER NOT NULL DEFAULT 0,
       oidc_issuer TEXT,
       oidc_subject TEXT,
       created_at INTEGER NOT NULL,
       last_login_at INTEGER,
       preferences TEXT NOT NULL DEFAULT '{}',
       UNIQUE (oidc_issuer, oidc_subject)
     );
     INSERT INTO users (id, role, created_at) VALUES (1, 'admin', unixepoch());
     CREATE TABLE sessions (
       -- SHA-256 of the cookie's token.
       token_hash TEXT PRIMARY KEY,
       user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       created_at INTEGER NOT NULL,
       -- Sliding expiry: SESSION_DAYS after this.
       seen_at INTEGER NOT NULL,
       id_token TEXT
     );
     CREATE INDEX sessions_by_user ON sessions (user_id);
     CREATE TABLE positions_v12 (
       user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
       block_id TEXT NOT NULL,
       ms INTEGER NOT NULL,
       mode TEXT NOT NULL CHECK (mode IN ('read', 'listen')),
       updated_at INTEGER NOT NULL,
       text_pct INTEGER,
       place TEXT,
       PRIMARY KEY (user_id, book_id)
     );
     INSERT INTO positions_v12 SELECT 1, book_id, block_id, ms, mode, updated_at, text_pct, place
       FROM positions;
     DROP TABLE positions;
     ALTER TABLE positions_v12 RENAME TO positions;",
    // v13: API keys (only their SHA-256 is kept; `prefix` is the key's first 8 characters,
    // to tell them apart), and the audit log: sign-ins, sign-outs and admin actions, kept
    // 90 days. `username` is the name at the time, so a row outlives its user.
    "CREATE TABLE api_keys (
       id INTEGER PRIMARY KEY,
       user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       name TEXT NOT NULL,
       key_hash TEXT NOT NULL UNIQUE,
       prefix TEXT NOT NULL,
       created_at INTEGER NOT NULL,
       last_used_at INTEGER,
       expires_at INTEGER
     );
     CREATE INDEX api_keys_by_user ON api_keys (user_id);
     CREATE TABLE audit (
       id INTEGER PRIMARY KEY,
       at INTEGER NOT NULL,
       ip TEXT,
       username TEXT,
       event TEXT NOT NULL,
       detail TEXT
     );
     CREATE INDEX audit_by_time ON audit (at);",
    // v14: what the book is about, as plain text (`library::Book::description`); NULL when
    // its files don't say, until the next scan reads them.
    "ALTER TABLE books ADD COLUMN description TEXT;",
    // v15: the playback speed each reader last listened to the book at, and when playback
    // paused (unix ms; NULL while playing or before it ever paused).
    "ALTER TABLE positions ADD COLUMN rate REAL;
     ALTER TABLE positions ADD COLUMN paused_at INTEGER;",
    // v16: each reader's bookmarks: a block (`''` without text), the playhead when set
    // while listening (NULL when reading), an optional note, and when it was set (unix
    // seconds). Like positions, they move with the book when it is paired.
    "CREATE TABLE bookmarks (
       id INTEGER PRIMARY KEY,
       user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
       block_id TEXT NOT NULL,
       ms INTEGER,
       note TEXT,
       created_at INTEGER NOT NULL
     );
     CREATE INDEX bookmarks_by_book ON bookmarks (user_id, book_id);",
    // v17: when the scan first saw the book (unix ms), for the library's Added sort.
    // Books already stored count as added now.
    "ALTER TABLE books ADD COLUMN added_at INTEGER NOT NULL DEFAULT 0;
     UPDATE books SET added_at = CAST(unixepoch('subsec') * 1000 AS INTEGER);",
    // v18: `text::normalize` folds accents now, so the chunk results of a book still being
    // processed hold offsets into the old normalized text: it's processed again from scratch
    // (as v5, keeping the probed audio). Ready and failed books keep their maps, which are
    // by block id.
    "DELETE FROM jobs WHERE book_id IN (
       SELECT id FROM books WHERE process IN ('queued', 'processing'));
     UPDATE books SET process = 'queued', lease_until = NULL, spec = NULL, sync = 0,
       error = NULL, map = NULL, stalled = 0
     WHERE process IN ('queued', 'processing');",
    // v19: Sync again keeps the book's sync until the new run is ready: the map and sync %
    // it had wait here, served instead of the run's, until the run reaches ready. Both NULL
    // when nothing is kept. Readers take `coalesce(kept_…, …)`; a step that drops `map` to
    // start over for other reasons drops these too.
    "ALTER TABLE books ADD COLUMN kept_map TEXT;
     ALTER TABLE books ADD COLUMN kept_sync INTEGER;",
    // v20: decisions come in actions: one join or "Not this book" makes several, listed
    // and undone together. `action` is the action's number, `kind` what the user did
    // (`ReviewAction` as JSON). Each older decision was an action of its own, of its kind.
    "ALTER TABLE decisions ADD COLUMN action INTEGER;
     ALTER TABLE decisions ADD COLUMN kind TEXT;
     UPDATE decisions SET action = id, kind = '\"' || CASE json_extract(decision, '$.kind')
       WHEN 'keep' THEN 'choose' ELSE json_extract(decision, '$.kind') END || '\"';",
    // v21: each reader's marks on each book, appended, never changed: `finished` (at its end
    // or by hand), `unfinished` ("Mark as not finished", or reading on from a place short of
    // the end: it cancels the `finished` before it), `reading` (reading a finished book
    // again from its start) and `restarted` ("Mark as not started", with the position it
    // replaced as JSON in `place`). The latest decides whether the book is finished; the
    // `finished` ones not cancelled count the times it was read. `at` is unix ms.
    // Like positions, they move with the book when it is paired. Positions already at the
    // end (as `progress` reckons it) count as finished then.
    "CREATE TABLE reading_events (
       id INTEGER PRIMARY KEY,
       user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       book_id INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
       kind TEXT NOT NULL CHECK (kind IN ('finished', 'unfinished', 'reading', 'restarted')),
       at INTEGER NOT NULL,
       place TEXT
     );
     CREATE INDEX reading_events_by_book ON reading_events (user_id, book_id, id);
     INSERT INTO reading_events (user_id, book_id, kind, at)
     SELECT p.user_id, p.book_id, 'finished', p.updated_at
     FROM positions p JOIN books b ON b.id = p.book_id
     WHERE CASE WHEN (SELECT sum(json_extract(value, '$.ms')) FROM json_each(b.audio)) > 0
       THEN p.ms >= (SELECT sum(json_extract(value, '$.ms')) FROM json_each(b.audio))
       ELSE coalesce(p.text_pct, 0) >= 100 END;",
    // v22: the series, the book's number in it and the narrator (`library::Book`); NULL
    // until the next scan reads them.
    "ALTER TABLE books ADD COLUMN series TEXT;
     ALTER TABLE books ADD COLUMN series_number TEXT;
     ALTER TABLE books ADD COLUMN narrator TEXT;",
    // v23: the app's devices are sessions too (docs/auth.md, Mobile sign-in), with a stable
    // id, since their tokens rotate. `token_hash` is then the access token's, `device` the
    // name the app gave (NULL: a browser), `refresh_family` the hash of the part of the
    // refresh token that stays the same across rotations (an old one is a reuse),
    // `refresh_hash` the current one's, `expires_at` the access token's, `ip` where the
    // device last refreshed from, `previous_hash` the refresh token before the current one
    // (accepted again for a short while: the app may have lost the answer). Rebuilt, as
    // SQLite can't add a primary key.
    "CREATE TABLE sessions_v23 (
       id INTEGER PRIMARY KEY,
       token_hash TEXT NOT NULL UNIQUE,
       user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
       created_at INTEGER NOT NULL,
       seen_at INTEGER NOT NULL,
       id_token TEXT,
       device TEXT,
       refresh_family TEXT UNIQUE,
       refresh_hash TEXT,
       previous_hash TEXT,
       expires_at INTEGER,
       ip TEXT
     );
     INSERT INTO sessions_v23 (token_hash, user_id, created_at, seen_at, id_token)
       SELECT token_hash, user_id, created_at, seen_at, id_token FROM sessions;
     DROP TABLE sessions;
     ALTER TABLE sessions_v23 RENAME TO sessions;
     CREATE INDEX sessions_by_user ON sessions (user_id, device);",
    // v24: the `pipeline::*_VERSION`s each book's sync was built with: the map's, stamped
    // with every round; the text's and the transcripts', with the plan (a search again
    // stamps the text's). `update_level` is the update a ready book's sync waits for
    // (`UPDATE_*`), NULL when none. Maps already stored are out of date, and their results'
    // hits may hold offsets into the text from before v18, so they're searched again;
    // their transcripts stand.
    "ALTER TABLE books ADD COLUMN map_version INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE books ADD COLUMN text_version INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE books ADD COLUMN transcript_version INTEGER NOT NULL DEFAULT 1;
     ALTER TABLE books ADD COLUMN update_level INTEGER;
     DROP INDEX books_active;
     CREATE INDEX books_active ON books (id)
       WHERE process IN ('queued', 'processing') OR update_level IS NOT NULL;",
    // v25: the dense pass (`DENSE_PASS`) of a ready book: the share of its audio transcribed,
    // in percent, while it runs (below 100; 0 until its first round), 100 once covered, NULL
    // when it isn't running.
    "ALTER TABLE books ADD COLUMN dense INTEGER;
     DROP INDEX books_active;
     CREATE INDEX books_active ON books (id)
       WHERE process IN ('queued', 'processing') OR update_level IS NOT NULL
         OR process = 'ready' AND dense < 100;",
    // v26: when each book's current run started (Unix seconds; NULL while none runs), and
    // the latest finished runs, for Settings › Server › Jobs: append-only, the oldest
    // dropped past `RECENT_RUNS`. `kind` and `outcome` are `JobKind` and `RunOutcome` as JSON.
    "ALTER TABLE books ADD COLUMN run_started INTEGER;
     CREATE TABLE runs (
       id INTEGER PRIMARY KEY,
       book_id INTEGER NOT NULL,
       title TEXT NOT NULL,
       kind TEXT NOT NULL,
       outcome TEXT NOT NULL,
       error TEXT,
       started_at INTEGER,
       finished_at INTEGER NOT NULL
     );",
];

/// `books.update_level`: the least work that brings a ready book's sync up to date.
const UPDATE_MAP: i64 = 1;
/// Search the stored transcripts again, then rebuild the map.
const UPDATE_SEARCH: i64 = 2;
/// Transcribe again, as Sync again does.
const UPDATE_TRANSCRIPT: i64 = 3;

const VERSION: i64 = 2 + MIGRATIONS.len() as i64;

/// Opens the database for the server, which owns every lease in it.
pub fn open(path: &Path) -> anyhow::Result<Connection> {
    let mut conn = connect(path)?;
    // shortcut: every lease belongs to this process's workers, so leases left by a previous
    // run are dead and released now rather than after they expire; keep remote workers'
    // leases once they exist.
    release_leases(&conn, None)?;
    let outdated = mark_outdated(&mut conn)?;
    if outdated > 0 {
        eprintln!("{outdated} books' sync is out of date; updating them when the server is free");
    }
    Ok(conn)
}

/// Marks each ready book whose sync was built with older `pipeline::*_VERSION`s as waiting
/// for the least update that covers them; one to transcribe again starts over as Sync again
/// does. How many were marked.
pub(crate) fn mark_outdated(conn: &mut Connection) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    let marked: Vec<(BookId, i64)> = tx
        .prepare(
            "UPDATE books SET update_level = CASE WHEN transcript_version < ?3 THEN ?6
               WHEN text_version < ?2 THEN ?5 ELSE ?4 END,
               run_started = NULL
             WHERE process = 'ready'
               AND (map_version < ?1 OR text_version < ?2 OR transcript_version < ?3)
             RETURNING id, update_level",
        )?
        .query_map(
            params![
                MAP_VERSION,
                TEXT_VERSION,
                TRANSCRIPT_VERSION,
                UPDATE_MAP,
                UPDATE_SEARCH,
                UPDATE_TRANSCRIPT
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    for (id, _) in marked.iter().filter(|(_, l)| *l == UPDATE_TRANSCRIPT) {
        restart(&tx, *id, Some(Process::Queued), true)?;
        // `restart` clears the mark, as Sync again must.
        tx.execute(
            "UPDATE books SET update_level = ?2 WHERE id = ?1",
            params![id, UPDATE_TRANSCRIPT],
        )?;
    }
    tx.commit()?;
    Ok(marked.len())
}

/// Starts or stops the ready books' dense pass (`DENSE_PASS`), at startup. Its queued jobs
/// go either way: a pass still running resolves its book first, which queues them again,
/// and an update of the book waits for none of them.
pub fn dense_pass(conn: &Connection, on: bool) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM jobs
         WHERE state = 'queued' AND book_id IN (SELECT id FROM books WHERE process = 'ready')",
        [],
    )?;
    conn.execute(
        "UPDATE books SET dense = iif(?1, coalesce(dense, 0), NULL),
           run_started = iif(?1, run_started, NULL)
         WHERE process = 'ready' AND (dense IS NULL OR dense < 100)",
        [on],
    )?;
    Ok(())
}

/// Opens and migrates the database, leaving leases alone: for a second process beside a
/// running server (`reset-password`), which SQLite's WAL allows.
pub fn connect(path: &Path) -> anyhow::Result<Connection> {
    let mut conn = Connection::open(path)?;
    // WAL keeps API reads from waiting on the worker's writes; in-memory databases ignore it.
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    // A write from the other process waits its turn instead of failing.
    conn.execute_batch(
        "PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;",
    )?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// Queues every leased job again and frees every claimed book: the workers holding them
/// are gone. With `stopped_at`, the server is shutting down on purpose: a job whose lease
/// is still live then gets back the attempt it used. A crash's attempt counts, and so does
/// an expired lease's (its worker hung or panicked), so a job that keeps doing that is
/// still given up on.
pub fn release_leases(conn: &Connection, stopped_at: Option<u64>) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE jobs SET state = 'queued', lease_until = NULL,
           attempts = attempts - coalesce(lease_until >= ?1, 0)
         WHERE state = 'leased'",
        [stopped_at],
    )?;
    conn.execute("UPDATE books SET lease_until = NULL", [])?;
    Ok(())
}

/// Brings the schema to `VERSION` in one transaction.
fn migrate(conn: &mut Connection) -> anyhow::Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    anyhow::ensure!(
        version <= VERSION,
        "the database is at schema v{version}, newer than this build's v{VERSION}"
    );
    if version == VERSION {
        return Ok(());
    }
    let tx = conn.transaction()?;
    if version < 2 {
        tx.execute_batch(&format!(
            "DROP TABLE IF EXISTS jobs; DROP TABLE IF EXISTS files;
             DROP TABLE IF EXISTS book_keys; DROP TABLE IF EXISTS books;
             {SCHEMA_V2}"
        ))?;
    }
    let done = usize::try_from(version.max(2) - 2).expect("version is at least 2 here");
    for step in &MIGRATIONS[done..] {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    Ok(())
}

fn files_sig(b: &Book) -> String {
    let mut lines: Vec<String> = [("e", &b.ebook), ("a", &b.audiobook)]
        .iter()
        .flat_map(|(t, files)| {
            files
                .iter()
                .map(move |f| format!("{t}\t{}\t{}", f.size, f.path))
        })
        .collect();
    lines.sort();
    lines.join("\n")
}

/// Makes the library match `books` and returns their ids, in order: a book keeps its id
/// when any of its keys (file paths) is already known (a book that merges into another
/// hands it its position and bookmarks), books that are gone are deleted, and books whose files in use
/// changed start processing over. Only books with both formats that need no review are
/// queued; one that comes to need review keeps the processing it has.
pub fn replace_library(conn: &mut Connection, books: &[Book]) -> rusqlite::Result<Vec<BookId>> {
    let tx = conn.transaction()?;
    let mut claimed = HashSet::new();
    let mut ids: Vec<Option<BookId>> = Vec::with_capacity(books.len());
    // The first stored book each book's keys named, taken or not: a book split off it in
    // review keeps when it was added.
    let mut was: Vec<Option<BookId>> = Vec::with_capacity(books.len());
    // (a stored book, the book it merges into): two books that became one, as by pairing.
    let mut merged: Vec<(BookId, BookId)> = Vec::new();
    for b in books {
        let mut find = tx.prepare_cached("SELECT book_id FROM book_keys WHERE key = ?1")?;
        let mut named: Vec<BookId> = Vec::new();
        for k in &b.keys {
            named.extend(find.query_row([k], |r| r.get::<_, BookId>(0)).optional()?);
        }
        was.push(named.iter().min().copied());
        let found: Vec<BookId> = named.into_iter().filter(|f| !claimed.contains(f)).collect();
        let id = found.iter().min().copied();
        if let Some(id) = id {
            merged.extend(found.iter().filter(|&&f| f != id).map(|&f| (f, id)));
        }
        claimed.extend(id);
        ids.push(id);
    }
    let existing: Vec<BookId> = tx
        .prepare("SELECT id FROM books")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in existing.iter().filter(|id| !claimed.contains(id)) {
        if let Some((_, into)) = merged.iter().find(|(from, _)| from == id) {
            // Each reader's position moves to the book it became part of, unless their
            // position there is newer.
            tx.prepare_cached(
                // Not its place: the chapters are the merged book's now.
                "INSERT INTO positions
                   (user_id, book_id, block_id, ms, mode, updated_at, text_pct, rate, paused_at)
                 SELECT user_id, ?2, block_id, ms, mode, updated_at, text_pct, rate, paused_at
                 FROM positions WHERE book_id = ?1
                 ON CONFLICT (user_id, book_id) DO UPDATE SET block_id = excluded.block_id,
                   ms = excluded.ms, mode = excluded.mode, updated_at = excluded.updated_at,
                   text_pct = coalesce(excluded.text_pct, positions.text_pct), place = NULL,
                   rate = coalesce(excluded.rate, positions.rate),
                   paused_at = excluded.paused_at
                 WHERE excluded.updated_at > positions.updated_at",
            )?
            .execute([id, into])?;
            // The speed comes along even when the kept position is newer (read in the
            // ebook, which has no speed).
            tx.prepare_cached(
                "UPDATE positions SET rate = (SELECT m.rate FROM positions m
                   WHERE m.book_id = ?1 AND m.user_id = positions.user_id)
                 WHERE book_id = ?2 AND rate IS NULL",
            )?
            .execute([id, into])?;
            tx.prepare_cached("UPDATE bookmarks SET book_id = ?2 WHERE book_id = ?1")?
                .execute([id, into])?;
            // Both books' marks; the latest decides.
            tx.prepare_cached("UPDATE reading_events SET book_id = ?2 WHERE book_id = ?1")?
                .execute([id, into])?;
            // Added when the first of the two was.
            tx.prepare_cached(
                "UPDATE books SET added_at = min(added_at, (SELECT added_at FROM books WHERE id = ?1))
                 WHERE id = ?2",
            )?
            .execute([id, into])?;
        }
        tx.prepare_cached("DELETE FROM books WHERE id = ?1")?
            .execute([id])?;
    }
    // Keys and files come from the scan, so they're simply rewritten.
    tx.execute_batch("DELETE FROM book_keys; DELETE FROM files;")?;
    let mut out = Vec::with_capacity(books.len());
    for ((b, id), was) in books.iter().zip(ids).zip(was) {
        let sig = files_sig(b);
        let matched = to_json(&b.matched)?;
        let (id, process, changed) = match id {
            Some(id) => {
                let (old_sig, process): (String, Option<Process>) = tx
                    .prepare_cached("SELECT files_sig, process FROM books WHERE id = ?1")?
                    .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                tx.prepare_cached(
                    "UPDATE books SET title = ?2, author = ?3, files_sig = ?4, matched = ?5,
                       author_sort = ?6, description = ?7, series = ?8, series_number = ?9,
                       narrator = ?10
                     WHERE id = ?1",
                )?
                .execute(params![
                    id,
                    b.title,
                    b.author,
                    sig,
                    matched,
                    b.author_sort,
                    b.description,
                    b.series,
                    b.series_number,
                    b.narrator
                ])?;
                (id, process, old_sig != sig)
            }
            None => {
                tx.prepare_cached(
                    "INSERT INTO books
                       (title, author, files_sig, matched, author_sort, description, series,
                        series_number, narrator, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?8, ?9, ?10, coalesce(
                       (SELECT added_at FROM books WHERE id = ?7),
                       CAST(unixepoch('subsec') * 1000 AS INTEGER)))",
                )?
                .execute(params![
                    b.title,
                    b.author,
                    sig,
                    matched,
                    b.author_sort,
                    b.description,
                    was,
                    b.series,
                    b.series_number,
                    b.narrator
                ])?;
                (BookId(tx.last_insert_rowid()), None, true)
            }
        };
        let mut key = tx.prepare_cached(
            "INSERT OR IGNORE INTO book_keys (key, book_id, file) VALUES (?1, ?2, ?3)",
        )?;
        for k in &b.keys {
            let file = b.links.iter().find(|(l, _)| l == k).map(|(_, f)| f);
            key.execute(params![k, id, file])?;
        }
        let mut file = tx.prepare_cached(
            "INSERT INTO files (book_id, media_type, path, size) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (media_type, files) in [("ebook", &b.ebook), ("audiobook", &b.audiobook)] {
            for f in files {
                file.execute(params![id, media_type, f.path, f.size])?;
            }
        }
        let processable = processable(!b.ebook.is_empty(), !b.audiobook.is_empty(), &b.matched);
        if changed && process.is_some() {
            // The results no longer fit the files in use.
            restart(&tx, id, processable.then_some(Process::Queued), false)?;
        } else if processable && process.is_none() {
            restart(&tx, id, Some(Process::Queued), false)?;
        }
        out.push(id);
    }
    tx.commit()?;
    Ok(out)
}

/// Drops a book's jobs, plan and map, and sets its processing state. Unless `keep_sync`
/// (the files are the same), its probed audio and chapters go too, with the place the
/// position names in them; with it, the map and sync % are kept and served until the new
/// run is ready.
fn restart(
    tx: &Transaction,
    id: BookId,
    process: Option<Process>,
    keep_sync: bool,
) -> rusqlite::Result<()> {
    tx.prepare_cached("DELETE FROM jobs WHERE book_id = ?1")?
        .execute([id])?;
    if !keep_sync {
        tx.prepare_cached("UPDATE positions SET place = NULL WHERE book_id = ?1")?
            .execute([id])?;
    }
    // Only a ready book's sync is kept: a partial or failed one is replaced round by round as
    // before. Kept already when a run before this one never got to ready: that's the one.
    tx.prepare_cached(
        "UPDATE books SET process = ?2, lease_until = NULL, spec = NULL, sync = 0, error = NULL,
           map = NULL, stalled = 0, update_level = NULL, dense = NULL, run_started = NULL,
           kept_map = iif(?3, coalesce(kept_map, iif(process = 'ready', map, NULL)), NULL),
           kept_sync = CASE WHEN NOT ?3 THEN NULL WHEN kept_map IS NOT NULL THEN kept_sync
             WHEN process = 'ready' AND map IS NOT NULL THEN sync END,
           audio = iif(?3, audio, NULL), audio_chapters = iif(?3, audio_chapters, NULL)
         WHERE id = ?1",
    )?
    .execute(params![id, process, keep_sync])?;
    Ok(())
}

pub enum Requeue {
    Queued,
    NotFound,
    /// It lacks a format, or awaits review.
    NotPaired,
}

/// Whether a book is processed: it has both formats and needs no review.
fn processable(has_ebook: bool, has_audiobook: bool, matched: &Match) -> bool {
    has_ebook && has_audiobook && matched.state == MatchState::Confident
}

/// Processes a book again from scratch, keeping its sync until the new run is ready.
pub fn requeue(conn: &mut Connection, id: BookId) -> rusqlite::Result<Requeue> {
    let tx = conn.transaction()?;
    let Some((e, a, matched)) = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM files WHERE book_id = ?1 AND media_type = 'ebook'),
               EXISTS(SELECT 1 FROM files WHERE book_id = ?1 AND media_type = 'audiobook'),
               matched
             FROM books WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, json::<Match>(r, 2)?)),
        )
        .optional()?
    else {
        return Ok(Requeue::NotFound);
    };
    if !processable(e, a, &matched) {
        return Ok(Requeue::NotPaired);
    }
    restart(&tx, id, Some(Process::Queued), true)?;
    tx.commit()?;
    Ok(Requeue::Queued)
}

/// SQL: column `$col` of the reader's (`?1`) latest event in book `$book`.
macro_rules! latest_event {
    ($col:literal, $book:literal) => {
        concat!(
            "(SELECT ",
            $col,
            " FROM reading_events WHERE user_id = ?1 AND book_id = ",
            $book,
            " ORDER BY id DESC LIMIT 1)"
        )
    };
}

const BOOKS: &str = concat!(
    "
SELECT id, title, author,
  EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND media_type = 'ebook') AS e,
  EXISTS (SELECT 1 FROM files WHERE book_id = books.id AND media_type = 'audiobook') AS a,
  iif(update_level IS NULL, process, 'ready'), coalesce(kept_sync, sync), error, audio,
  p.ms, matched, cover_sig, tint, p.mode, p.updated_at, p.text_pct, p.place, audio_chapters,
  author_sort, added_at, ",
    latest_event!("CASE kind WHEN 'finished' THEN at END", "books.id"),
    ",
  (SELECT count(*) FROM reading_events e
   WHERE e.user_id = ?1 AND e.book_id = books.id AND e.kind = 'finished'
     AND (SELECT kind FROM reading_events n
          WHERE n.user_id = ?1 AND n.book_id = books.id AND n.id > e.id
          ORDER BY n.id LIMIT 1) IS NOT 'unfinished'),
  series, series_number, narrator
FROM books LEFT JOIN positions p ON p.book_id = books.id AND p.user_id = ?1"
);

/// Nullable stored JSON.
fn json_opt<T: DeserializeOwned>(r: &Row, idx: usize) -> rusqlite::Result<Option<T>> {
    match r.get_ref(idx)? {
        ValueRef::Null => Ok(None),
        _ => json(r, idx),
    }
}

/// Reading progress, 0–100: the position's audio time over the audio's total length, or
/// without audio, how far through the text it is.
fn progress(audio: Option<&[AudioFile]>, position_ms: Option<u64>, text_pct: Option<u8>) -> u8 {
    let total: u64 = audio.map_or(0, |a| a.iter().map(|f| f.ms).sum());
    match position_ms {
        Some(ms) if total > 0 => {
            u8::try_from((ms.saturating_mul(100) / total).min(100)).expect("at most 100")
        }
        _ => text_pct.unwrap_or(0).min(100),
    }
}

/// "Forsyth, Mark" as "Mark Forsyth", so an author reads one way whichever file named them;
/// each of "A & B" on its own. Display only: the scan matches on what the files say.
fn display_author(author: String) -> String {
    if !author.contains(',') {
        return author;
    }
    author
        .split(" & ")
        .map(first_name_first)
        .collect::<Vec<_>>()
        .join(" & ")
}

/// "Le Guin, Ursula K." as "Ursula K. Le Guin", "King, Stephen, Jr." as "Stephen King Jr.".
/// Left alone when what follows the comma isn't given names: a second author ("Stephen Fry,
/// David Mitchell") or a company ("Marvel, Inc.").
fn first_name_first(name: &str) -> String {
    let lower = |w: &str| w.trim_end_matches('.').to_lowercase();
    let suffix = |w: &str| matches!(lower(w).as_str(), "jr" | "sr" | "ii" | "iii" | "iv");
    let parts: Vec<&str> = name.split(',').map(str::trim).collect();
    let (last, given, end) = match parts[..] {
        [last, given] => (last, given, None),
        [last, given, end] if suffix(end) => (last, given, Some(end)),
        _ => return name.to_owned(),
    };
    let words: Vec<&str> = given.split_whitespace().collect();
    // "K." or "K": an initial ends given names, where "Mitchell" ends a full name.
    let initial = |w: &str| {
        let n = w.chars().count();
        w.starts_with(char::is_uppercase) && (n == 1 || n == 2 && w.ends_with('.'))
    };
    let company = words.last().is_some_and(|w| {
        matches!(
            lower(w).as_str(),
            "inc" | "ltd" | "llc" | "co" | "corp" | "press" | "publishing" | "publishers" | "books"
        )
    });
    let given_names = words.len() == 1 || words.last().is_some_and(|w| initial(w));
    if last.is_empty() || company || !given_names {
        return name.to_owned();
    }
    [given, last]
        .into_iter()
        .chain(end)
        .collect::<Vec<_>>()
        .join(" ")
}

fn library_book(r: &Row) -> rusqlite::Result<LibraryBook> {
    let (e, a): (bool, bool) = (r.get(3)?, r.get(4)?);
    let status = match (e, a, r.get::<_, Option<Process>>(5)?) {
        (true, false, _) => LibraryStatus::EbookOnly,
        (false, true, _) => LibraryStatus::AudiobookOnly,
        (_, _, None) => LibraryStatus::Imported,
        (_, _, Some(Process::Queued)) => LibraryStatus::Queued,
        (_, _, Some(Process::Processing)) => LibraryStatus::Processing,
        (_, _, Some(Process::Ready)) => LibraryStatus::Ready,
        (_, _, Some(Process::Failed)) => LibraryStatus::NeedsAttention,
    };
    let tint: Option<Tint> = json_opt(r, 12)?;
    Ok(LibraryBook {
        id: r.get::<_, i64>(0)?.to_string(),
        title: r.get(1)?,
        author: display_author(r.get(2)?),
        author_sort: r.get(18)?,
        progress: progress(
            json_opt::<Vec<AudioFile>>(r, 8)?.as_deref(),
            r.get(9)?,
            r.get(15)?,
        ),
        status,
        sync: r.get(6)?,
        chapters: Vec::new(),
        matched: json(r, 10)?,
        cover: tint
            .and(r.get::<_, Option<String>>(11)?)
            .map(|sig| crate::covers::version(&sig)),
        tint,
        mode: mode_at(r, 13)?,
        opened_at: r.get(14)?,
        place: json_opt(r, 16)?,
        added_at: r.get(19)?,
        finished_at: r.get(20)?,
        times_finished: r.get(21)?,
        series: r.get(22)?,
        series_number: r.get(23)?,
        narrator: r.get(24)?,
    })
}

/// The library as `user` sees it (their positions), books with more files first, then by
/// title.
pub fn library(conn: &Connection, user: i64) -> rusqlite::Result<Vec<LibraryBook>> {
    conn.prepare(&format!(
        "{BOOKS} ORDER BY e + a DESC, title COLLATE NOCASE"
    ))?
    .query_map([user], library_book)?
    .collect()
}

pub fn book(conn: &Connection, user: i64, id: BookId) -> rusqlite::Result<Option<BookDetail>> {
    let Some((book, error, audio, audio_chapters)) = conn
        .query_row(&format!("{BOOKS} WHERE id = ?2"), params![user, id], |r| {
            Ok((
                library_book(r)?,
                r.get(7)?,
                json_opt::<Vec<AudioFile>>(r, 8)?,
                json_opt(r, 17)?,
            ))
        })
        .optional()?
    else {
        return Ok(None);
    };
    // Not in BOOKS: the library list would read every synopsis to drop it. A dense pass
    // shows from its first round: until then it's at 0.
    let (description, improving) = conn.query_row(
        concat!(
            "SELECT description, ",
            improving!("books"),
            " FROM books WHERE id = ?1"
        ),
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // The position's speed; after "Mark as not started", the one it had.
    let rate = conn.query_row(
        "SELECT coalesce(
           (SELECT rate FROM positions WHERE user_id = ?1 AND book_id = ?2),
           (SELECT json_extract(place, '$.rate') FROM reading_events
            WHERE user_id = ?1 AND book_id = ?2 AND kind = 'restarted'
            ORDER BY id DESC LIMIT 1))",
        params![user, id],
        |r| r.get(0),
    )?;
    let (round, jobs) = round_and_jobs(conn, id)?;
    let audio_ms = audio
        .unwrap_or_default()
        .iter()
        .map(|a| u32::try_from(a.ms).unwrap_or(u32::MAX))
        .collect();
    Ok(Some(BookDetail {
        book,
        error,
        round,
        jobs,
        improving,
        audio_ms,
        audio_chapters: audio_chapters.unwrap_or_default(),
        description,
        rate,
    }))
}

/// A book's latest round (`None` before its plan), and its chunk jobs by state.
fn round_and_jobs(conn: &Connection, id: BookId) -> rusqlite::Result<(Option<u32>, JobCounts)> {
    conn.prepare_cached(
        "SELECT max(round),
           count(*) FILTER (WHERE state = 'queued'),
           count(*) FILTER (WHERE state = 'leased'),
           count(*) FILTER (WHERE state = 'done'),
           count(*) FILTER (WHERE state = 'failed')
         FROM jobs WHERE book_id = ?1",
    )?
    .query_row([id], |r| {
        let jobs = JobCounts {
            queued: r.get(1)?,
            leased: r.get(2)?,
            done: r.get(3)?,
            failed: r.get(4)?,
        };
        Ok((r.get(0)?, jobs))
    })
}

/// The files each book's cover was last looked for in, and whether one was found, for books
/// whose cover was.
pub fn cover_sigs(conn: &Connection) -> rusqlite::Result<HashMap<BookId, (String, bool)>> {
    conn.prepare("SELECT id, cover_sig, tint IS NOT NULL FROM books WHERE cover_sig IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect()
}

/// Every book's id.
pub fn book_ids(conn: &Connection) -> rusqlite::Result<HashSet<BookId>> {
    conn.prepare("SELECT id FROM books")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// Stores what looking in the files `sig` found: the cover's tint, or no cover.
pub fn save_cover(
    conn: &Connection,
    id: BookId,
    sig: &str,
    tint: Option<Tint>,
) -> rusqlite::Result<()> {
    let tint = tint.map(|t| to_json(&t)).transpose()?;
    conn.execute(
        "UPDATE books SET cover_sig = ?2, tint = ?3 WHERE id = ?1",
        params![id, sig, tint],
    )?;
    Ok(())
}

/// The files the book's cover came from; inner `None` when it has none, outer `None` if
/// there's no such book.
pub fn cover(conn: &Connection, id: BookId) -> rusqlite::Result<Option<Option<String>>> {
    conn.query_row(
        "SELECT iif(tint IS NULL, NULL, cover_sig) FROM books WHERE id = ?1",
        [id],
        |r| r.get(0),
    )
    .optional()
}

/// The book holding copy `key` (a file or audiobook folder path), if any.
pub fn book_with_key(conn: &Connection, key: &str) -> rusqlite::Result<Option<BookId>> {
    conn.query_row("SELECT book_id FROM book_keys WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .optional()
}

/// How the scan put the book together; `None` if there's no such book.
pub fn matched(conn: &Connection, id: BookId) -> rusqlite::Result<Option<Match>> {
    conn.query_row("SELECT matched FROM books WHERE id = ?1", [id], |r| {
        json(r, 0)
    })
    .optional()
}

/// Whether any book has a file at `path` or under it.
pub fn has_files_under(conn: &Connection, path: &Path) -> rusqlite::Result<bool> {
    // `join("")` ends the prefix with a separator, so `/books` doesn't match `/books2`.
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM book_keys WHERE key = ?1 OR substr(key, 1, length(?2)) = ?2)",
        [path.to_string_lossy(), path.join("").to_string_lossy()],
        |r| r.get(0),
    )
}

/// The paths of the files the books use.
pub fn files_in_use(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    conn.prepare("SELECT path FROM files")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// Every stored (path, path of the file it's a hardlink of).
pub fn links(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    conn.prepare("SELECT key, file FROM book_keys WHERE file IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect()
}

/// The user's review actions, oldest first.
pub fn decisions(conn: &Connection) -> rusqlite::Result<Vec<Action>> {
    let mut actions: Vec<(i64, Action)> = Vec::new();
    let mut q = conn.prepare("SELECT action, kind, decision FROM decisions ORDER BY id")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (n, d) = (r.get(0)?, json(r, 2)?);
        match actions.last_mut() {
            Some((m, a)) if *m == n => a.decisions.push(d),
            _ => actions.push((
                n,
                Action {
                    kind: json(r, 1)?,
                    decisions: vec![d],
                },
            )),
        }
    }
    Ok(actions.into_iter().map(|(_, a)| a).collect())
}

/// Replaces the stored actions with `actions`, oldest first.
pub fn save_decisions(conn: &mut Connection, actions: &[Action]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM decisions", [])?;
    for (n, a) in actions.iter().enumerate() {
        for d in &a.decisions {
            tx.execute(
                "INSERT INTO decisions (action, kind, decision) VALUES (?1, ?2, ?3)",
                params![n, to_json(&a.kind)?, to_json(d)?],
            )?;
        }
    }
    tx.commit()
}

/// The book's `BookSpec`, once processing has planned it.
pub fn spec(conn: &Connection, id: BookId) -> rusqlite::Result<Option<BookSpec>> {
    let spec: Option<String> = conn
        .query_row("SELECT spec FROM books WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .flatten();
    spec.map(|s| parse(&s, 0)).transpose()
}

/// The EPUB the reader shows: the one processing read, so the map's ids are the content's,
/// else (not planned yet, so no map) the book's EPUB file.
pub fn epub(conn: &Connection, id: BookId) -> rusqlite::Result<Option<String>> {
    if let Some(spec) = spec(conn, id)? {
        return Ok(Some(spec.epub));
    }
    conn.query_row(
        "SELECT path FROM files
         WHERE book_id = ?1 AND media_type = 'ebook' AND lower(path) LIKE '%.epub'
         ORDER BY path LIMIT 1",
        [id],
        |r| r.get(0),
    )
    .optional()
}

/// A book's audio as stored.
pub struct StoredAudio {
    /// Files with durations, once probed.
    pub files: Option<Vec<AudioFile>>,
    /// The audiobook's paths, to probe when there are no files yet.
    pub paths: Vec<String>,
    /// The chapters, once probed.
    pub chapters: Option<Vec<AudioChapter>>,
}

/// `None` if there's no such book.
pub fn audio(conn: &Connection, id: BookId) -> rusqlite::Result<Option<StoredAudio>> {
    let Some((files, chapters)) = conn
        .query_row(
            "SELECT audio, audio_chapters FROM books WHERE id = ?1",
            [id],
            |r| Ok((json_opt(r, 0)?, json_opt(r, 1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let paths = conn
        .prepare_cached("SELECT path FROM files WHERE book_id = ?1 AND media_type = 'audiobook'")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(StoredAudio {
        files,
        paths,
        chapters,
    }))
}

/// Stores the probed chapters of the audio in `files` (as JSON), unless the book's audio
/// has changed since.
pub fn save_audio_chapters(
    conn: &Connection,
    id: BookId,
    files: &[AudioFile],
    chapters: &[AudioChapter],
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE books SET audio_chapters = ?3 WHERE id = ?1 AND audio = ?2",
        params![id, to_json(&files)?, to_json(&chapters)?],
    )?;
    Ok(())
}

/// Stores probed audio, unless the book got some meanwhile.
pub fn save_audio(conn: &Connection, id: BookId, files: &[AudioFile]) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE books SET audio = ?2 WHERE id = ?1 AND audio IS NULL",
        params![id, to_json(&files)?],
    )?;
    Ok(())
}

const MODES: [(Mode, &str); 2] = [(Mode::Read, "read"), (Mode::Listen, "listen")];

fn mode_str(m: Mode) -> &'static str {
    MODES
        .iter()
        .find(|(x, _)| *x == m)
        .map(|(_, s)| *s)
        .expect("every mode is in MODES")
}

/// The mode in column `i`; `None` for NULL, an error for text that names no mode.
fn mode_at(r: &Row, i: usize) -> rusqlite::Result<Option<Mode>> {
    r.get::<_, Option<String>>(i)?
        .map(|s| {
            MODES
                .iter()
                .find(|(_, x)| *x == s)
                .map(|(m, _)| *m)
                .ok_or(rusqlite::Error::InvalidColumnType(i, s, Type::Text))
        })
        .transpose()
}

/// The user's position in the book; outer `None` if there's no such book.
pub fn position(
    conn: &Connection,
    user: i64,
    id: BookId,
) -> rusqlite::Result<Option<Option<Position>>> {
    conn.query_row(
        "SELECT p.block_id, p.ms, p.mode, p.updated_at, p.place, p.rate, p.paused_at
         FROM books b LEFT JOIN positions p ON p.book_id = b.id AND p.user_id = ?1
         WHERE b.id = ?2",
        params![user, id],
        |r| {
            let Some(block_id) = r.get::<_, Option<String>>(0)? else {
                return Ok(None);
            };
            // NOT NULL in a stored position.
            let mode = mode_at(r, 2)?.ok_or(rusqlite::Error::InvalidColumnType(
                2,
                "mode".into(),
                Type::Null,
            ))?;
            Ok(Some(Position {
                block_id,
                ms: r.get(1)?,
                mode,
                updated_at: r.get(3)?,
                place: json_opt(r, 4)?,
                rate: r.get(5)?,
                paused_at: r.get(6)?,
            }))
        },
    )
    .optional()
}

/// Stores the user's position, with how far through the text it is (`text_pct`, 0–100; `None` keeps
/// the stored one), unless a newer one is stored; false if there's no such book.
pub fn save_position(
    conn: &Connection,
    user: i64,
    id: BookId,
    p: &Position,
    text_pct: Option<u8>,
) -> rusqlite::Result<bool> {
    let exists = book_exists(conn, id)?;
    if exists {
        conn.execute(
            "INSERT INTO positions
               (user_id, book_id, block_id, ms, mode, updated_at, text_pct, place, rate,
                paused_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (user_id, book_id) DO UPDATE SET block_id = excluded.block_id,
               ms = excluded.ms, mode = excluded.mode, updated_at = excluded.updated_at,
               text_pct = coalesce(excluded.text_pct, positions.text_pct),
               place = excluded.place, rate = coalesce(excluded.rate, positions.rate),
               paused_at = excluded.paused_at
             WHERE excluded.updated_at >= positions.updated_at",
            params![
                user,
                id,
                p.block_id,
                p.ms,
                mode_str(p.mode),
                p.updated_at,
                text_pct,
                p.place.as_ref().map(to_json).transpose()?,
                p.rate,
                p.paused_at
            ],
        )?;
    }
    Ok(exists)
}

/// Adds the user's `kind` event to the book now, with the position it replaces for
/// `restarted`; with `when_finished`, only if whether the book is finished is that. False if
/// there's no such book.
fn add_event(
    conn: &Connection,
    user: i64,
    id: BookId,
    kind: &str,
    when_finished: Option<bool>,
) -> rusqlite::Result<bool> {
    let exists = book_exists(conn, id)?;
    if exists {
        conn.execute(
            concat!(
                "INSERT INTO reading_events (user_id, book_id, kind, at, place)
                 SELECT ?1, ?2, ?3, CAST(unixepoch('subsec') * 1000 AS INTEGER),
                   (SELECT json_object('blockId', block_id, 'ms', ms, 'mode', mode,
                      'updatedAt', updated_at, 'place', json(place), 'rate', rate,
                      'pausedAt', paused_at, 'textPct', text_pct)
                    FROM positions WHERE user_id = ?1 AND book_id = ?2 AND ?3 = 'restarted')
                 WHERE ?4 IS NULL OR ?4 = (",
                latest_event!("kind", "?2"),
                " IS 'finished')"
            ),
            params![user, id, kind, when_finished],
        )?;
    }
    Ok(exists)
}

/// Marks the book finished for the user, unless it is already; false if there's no such
/// book.
pub fn finish(conn: &Connection, user: i64, id: BookId) -> rusqlite::Result<bool> {
    add_event(conn, user, id, "finished", Some(false))
}

/// "Mark as not finished" (`again` false: the finish is cancelled, it doesn't count), or
/// reading the finished book again from its start (`again`). Its position stays. False if
/// there's no such book.
pub fn unfinish(conn: &Connection, user: i64, id: BookId, again: bool) -> rusqlite::Result<bool> {
    let kind = if again { "reading" } else { "unfinished" };
    add_event(conn, user, id, kind, Some(true))
}

/// "Mark as not started": the user's position goes into the event, and the book is unopened
/// again; its speed stays (`BookDetail::rate`). False if there's no such book.
pub fn not_started(conn: &mut Connection, user: i64, id: BookId) -> rusqlite::Result<bool> {
    let tx = conn.transaction()?;
    let exists = add_event(&tx, user, id, "restarted", None)?;
    tx.execute(
        "DELETE FROM positions WHERE user_id = ?1 AND book_id = ?2",
        params![user, id],
    )?;
    tx.commit()?;
    Ok(exists)
}

fn book_exists(conn: &Connection, id: BookId) -> rusqlite::Result<bool> {
    conn.query_row("SELECT 1 FROM books WHERE id = ?1", [id], |_| Ok(()))
        .optional()
        .map(|r| r.is_some())
}

/// The columns `bookmark_at` reads, in its order.
macro_rules! bookmark_cols {
    () => {
        "id, block_id, ms, note, created_at"
    };
}

fn bookmark_at(r: &Row) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: r.get::<_, i64>(0)?.to_string(),
        block_id: r.get(1)?,
        ms: r.get(2)?,
        note: r.get(3)?,
        created_at: r.get(4)?,
    })
}

/// The user's bookmarks in the book, oldest first; `None` if there's no such book.
pub fn bookmarks(
    conn: &Connection,
    user: i64,
    id: BookId,
) -> rusqlite::Result<Option<Vec<Bookmark>>> {
    if !book_exists(conn, id)? {
        return Ok(None);
    }
    conn.prepare_cached(concat!(
        "SELECT ",
        bookmark_cols!(),
        " FROM bookmarks WHERE user_id = ?1 AND book_id = ?2 ORDER BY id"
    ))?
    .query_map(params![user, id], bookmark_at)?
    .collect::<Result<_, _>>()
    .map(Some)
}

/// A new bookmark of the user's; `None` if there's no such book.
pub fn create_bookmark(
    conn: &Connection,
    user: i64,
    id: BookId,
    b: &NewBookmark,
    now: u64,
) -> rusqlite::Result<Option<Bookmark>> {
    if !book_exists(conn, id)? {
        return Ok(None);
    }
    conn.query_row(
        concat!(
            "INSERT INTO bookmarks (user_id, book_id, block_id, ms, note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING ",
            bookmark_cols!()
        ),
        params![user, id, b.block_id, b.ms, b.note, now],
        bookmark_at,
    )
    .map(Some)
}

/// Sets the note of one of the user's bookmarks in the book; `None` if they have no such
/// bookmark.
pub fn set_bookmark_note(
    conn: &Connection,
    user: i64,
    id: BookId,
    bookmark: i64,
    note: Option<&str>,
) -> rusqlite::Result<Option<Bookmark>> {
    conn.query_row(
        concat!(
            "UPDATE bookmarks SET note = ?4 WHERE user_id = ?1 AND book_id = ?2 AND id = ?3
             RETURNING ",
            bookmark_cols!()
        ),
        params![user, id, bookmark, note],
        bookmark_at,
    )
    .optional()
}

/// Deletes one of the user's bookmarks in the book; whether there was one.
pub fn delete_bookmark(
    conn: &Connection,
    user: i64,
    id: BookId,
    bookmark: i64,
) -> rusqlite::Result<bool> {
    conn.execute(
        "DELETE FROM bookmarks WHERE user_id = ?1 AND book_id = ?2 AND id = ?3",
        params![user, id, bookmark],
    )
    .map(|n| n > 0)
}

/// The book's latest block map as stored JSON, or the one Sync again keeps until the new
/// run is ready; outer `None` if there's no such book.
pub fn map(conn: &Connection, id: BookId) -> rusqlite::Result<Option<Option<String>>> {
    conn.query_row(
        "SELECT coalesce(kept_map, map) FROM books WHERE id = ?1",
        [id],
        |r| r.get(0),
    )
    .optional()
}

/// Book-level work a worker has leased.
pub struct BookClaim {
    pub id: BookId,
    /// For the logs.
    pub title: String,
    /// Proves the claim is still ours when writing back; a restart clears it.
    pub lease: u64,
    pub work: Work,
}

pub enum Work {
    /// Plan the first pass from these files.
    Plan {
        ebook_files: Vec<String>,
        audiobook_files: Vec<String>,
    },
    /// A round is over, or a ready book's sync is out of date: resolve it.
    Resolve {
        spec: BookSpec,
        /// How refinement went before this round.
        progress: Progress,
        /// For an out-of-date sync, whether its transcripts are searched again first.
        update: Option<Update>,
    },
}

/// The update an out-of-date ready book gets: no transcribing, only its map is rebuilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Update {
    Map,
    Search,
    /// A dense pass's round, rebuilding the map with the chunks it added.
    Dense,
}

/// Leases a book that's processing with no jobs left to run, or a queued one when no job of
/// its priority or higher can run: a free worker starts the next book at once, and chunk
/// work starts before every queued book is planned. Processing books come first, so a book
/// requeued meanwhile waits for the one in progress to finish. Work below the first
/// priority (`priority!`: updates of out-of-date syncs, then dense passes) waits until no
/// book has work of a higher one, and starts while no other book is leased. Never a dense
/// pass's (`claim_dense`).
pub fn claim_book(conn: &Connection, now: u64, ttl: u64) -> rusqlite::Result<Option<BookClaim>> {
    claim(conn, now, ttl, 0..=1)
}

/// Claims a book whose dense pass has a round to resolve, as `claim_book` does: for when
/// nothing else can run.
pub fn claim_dense(conn: &Connection, now: u64, ttl: u64) -> rusqlite::Result<Option<BookClaim>> {
    claim(conn, now, ttl, 2..=2)
}

fn claim(
    conn: &Connection,
    now: u64,
    ttl: u64,
    priorities: RangeInclusive<i64>,
) -> rusqlite::Result<Option<BookClaim>> {
    let lease = now + ttl;
    let Some((id, process, spec, title, mut progress, level)) = conn
        .prepare_cached(concat!(
            "UPDATE books SET lease_until = ?2, run_started = coalesce(run_started, unixepoch())
             WHERE id = (
               SELECT id FROM books
               WHERE (",
            active!("books"),
            ") AND (lease_until IS NULL OR lease_until < ?1)
                 AND ",
            priority!("books"),
            " BETWEEN ?3 AND ?4 AND (",
            priority!("books"),
            " = 0 OR NOT EXISTS (
                   SELECT 1 FROM books o
                   WHERE (",
            active!("o"),
            ") AND o.id <> books.id AND (o.process = 'processing'
                       OR o.lease_until >= ?1 OR ",
            priority!("o"),
            " < ",
            priority!("books"),
            ")))
                 AND CASE process
                   WHEN 'queued' THEN NOT EXISTS (
                     SELECT 1 FROM jobs j JOIN books u ON u.id = j.book_id
                     WHERE ",
            priority!("u"),
            " <= ",
            priority!("books"),
            " AND ",
            runnable!(),
            ")
                   ELSE NOT EXISTS (
                     SELECT 1 FROM jobs WHERE book_id = books.id AND state IN ('queued', 'leased'))
                 END
               ORDER BY ",
            claim_order!("books"),
            " LIMIT 1)
             RETURNING id, process, spec, title, json_array_length(map, '$.anchors'), stalled,
               update_level",
        ))?
        .query_row(
            params![now, lease, priorities.start(), priorities.end()],
            |r| {
                Ok((
                    r.get::<_, BookId>(0)?,
                    r.get::<_, Process>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    Progress {
                        anchors: r.get(4)?,
                        stalled: r.get(5)?,
                    },
                    r.get::<_, Option<i64>>(6)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let work = match (process, spec) {
        (Process::Processing | Process::Ready, Some(spec)) => {
            let transcribed: bool = conn
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM jobs WHERE book_id = ?1 AND state = 'done'
                       AND round = (SELECT max(round) FROM jobs WHERE book_id = ?1))",
                )?
                .query_row([id], |r| r.get(0))?;
            progress.anchors = progress.anchors.filter(|_| transcribed);
            Work::Resolve {
                spec: parse(&spec, 2)?,
                progress,
                // A book transcribed again resolves its rounds as any other; a dense round
                // rebuilds a ready book's map as a map-level update does.
                update: match job_kind(Some(process), level, false) {
                    JobKind::UpdateText => Some(Update::Search),
                    JobKind::UpdateMap => Some(Update::Map),
                    JobKind::Dense => Some(Update::Dense),
                    _ => None,
                },
            }
        }
        _ => {
            let files = |media_type: &str| -> rusqlite::Result<Vec<String>> {
                conn.prepare_cached(
                    "SELECT path FROM files WHERE book_id = ?1 AND media_type = ?2",
                )?
                .query_map(params![id, media_type], |r| r.get(0))?
                .collect()
            };
            Work::Plan {
                ebook_files: files("ebook")?,
                audiobook_files: files("audiobook")?,
            }
        }
    };
    Ok(Some(BookClaim {
        id,
        title,
        lease,
        work,
    }))
}

/// Takes the claim back if it's still ours: false if the book was restarted meanwhile.
fn release(tx: &Transaction, c: &BookClaim) -> rusqlite::Result<bool> {
    Ok(tx.execute(
        "UPDATE books SET lease_until = NULL WHERE id = ?1 AND lease_until = ?2",
        params![c.id, c.lease],
    )? == 1)
}

/// Queues the book's next round: chunks at `at`, each about `len_ms` long.
fn insert_jobs(tx: &Transaction, book_id: BookId, at: &[u64], len_ms: u64) -> rusqlite::Result<()> {
    let round: i64 = tx.query_row(
        "SELECT coalesce(max(round), -1) + 1 FROM jobs WHERE book_id = ?1",
        [book_id],
        |r| r.get(0),
    )?;
    let mut insert = tx.prepare_cached(
        "INSERT INTO jobs (book_id, round, at_ms, len_ms) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for at_ms in at {
        insert.execute(params![book_id, round, at_ms, len_ms])?;
    }
    Ok(())
}

/// Stores the book's plan and its first pass, and moves it to processing.
pub fn save_plan(
    conn: &mut Connection,
    c: &BookClaim,
    spec: &BookSpec,
    at: &[u64],
    len_ms: u64,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if release(&tx, c)? {
        tx.execute(
            "UPDATE books SET process = ?2, spec = ?3, audio = ?4,
               audio_chapters = iif(audio IS ?4, audio_chapters, NULL),
               text_version = ?5, transcript_version = ?6
             WHERE id = ?1",
            params![
                c.id,
                Process::Processing,
                to_json(spec)?,
                to_json(&spec.audio)?,
                TEXT_VERSION,
                TRANSCRIPT_VERSION
            ],
        )?;
        insert_jobs(&tx, c.id, at, len_ms)?;
    }
    tx.commit()
}

/// Every job of the book: its id, where it sampled, and its result (`None` until done, or
/// if it failed).
pub fn round_inputs(
    conn: &Connection,
    book_id: BookId,
) -> rusqlite::Result<Vec<(i64, u64, Option<ChunkResult>)>> {
    conn.prepare_cached("SELECT id, at_ms, result FROM jobs WHERE book_id = ?1 ORDER BY id")?
        .query_map([book_id], |r| Ok((r.get(0)?, r.get(1)?, json_opt(r, 2)?)))?
        .collect()
}

/// Stores the book's results searched again in the current text, while the claim is ours.
pub fn save_search(
    conn: &mut Connection,
    c: &BookClaim,
    jobs: &[(i64, u64, Option<ChunkResult>)],
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if tx.execute(
        "UPDATE books SET text_version = ?3 WHERE id = ?1 AND lease_until = ?2",
        params![c.id, c.lease, TEXT_VERSION],
    )? == 1
    {
        let mut save = tx.prepare_cached("UPDATE jobs SET result = ?2 WHERE id = ?1")?;
        for (id, _, result) in jobs.iter().filter(|j| j.2.is_some()) {
            save.execute(params![id, to_json(result)?])?;
        }
    }
    tx.commit()
}

/// Stores a round's map and `Progress::stalled`, then queues the next round or ends
/// processing.
pub fn save_round(
    conn: &mut Connection,
    c: &BookClaim,
    map: &BlockMap,
    stalled: u32,
    outcome: &Outcome,
    len_ms: u64,
) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if release(&tx, c)? {
        tx.execute(
            "UPDATE books SET map = ?2, sync = ?3, stalled = ?4, map_version = ?5 WHERE id = ?1",
            params![c.id, to_json(map)?, map.synced_pct(), stalled, MAP_VERSION],
        )?;
        match outcome {
            Outcome::More(at) => insert_jobs(&tx, c.id, at, len_ms)?,
            // The new sync replaces the one kept, and is up to date; it stays ready while
            // the dense pass improves it.
            Outcome::Ready | Outcome::Dense { .. } => {
                let dense_left = matches!(outcome, Outcome::Dense { at, .. } if !at.is_empty());
                record_run(&tx, c.id, None, dense_left)?;
                let dense = match outcome {
                    Outcome::Dense { at, covered_pct } => {
                        insert_jobs(&tx, c.id, at, len_ms)?;
                        Some(covered_pct)
                    }
                    _ => None,
                };
                tx.execute(
                    "UPDATE books SET process = ?2, kept_map = NULL, kept_sync = NULL,
                       update_level = NULL, dense = coalesce(?3, dense),
                       run_started = iif(?4, coalesce(run_started, unixepoch()), NULL)
                     WHERE id = ?1",
                    params![c.id, Process::Ready, dense, dense_left],
                )?;
            }
            Outcome::NoMatch => mark_failed(
                &tx,
                c.id,
                "none of the ebook's text was found in the audio, so they may not be the same \
                 book",
            )?,
        }
    }
    tx.commit()
}

/// The book needs attention, for `error`. Unless it was ready (being updated, or in its
/// dense pass): that never leaves a book worse, so it stays ready with the sync it had (a
/// run transcribing it again gives back the one kept and drops its own jobs), and is tried
/// again at the next start.
fn mark_failed(tx: &Transaction, id: BookId, error: &str) -> rusqlite::Result<()> {
    record_run(tx, id, Some(error), false)?;
    let kept: Option<bool> = tx
        .query_row(
            "SELECT kept_map IS NOT NULL FROM books
             WHERE id = ?1 AND (update_level IS NOT NULL OR process = 'ready')",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    match kept {
        None => {
            tx.execute(
                "UPDATE books SET process = ?2, error = ?3 WHERE id = ?1",
                params![id, Process::Failed, error],
            )?;
        }
        Some(kept) => {
            if kept {
                tx.execute("DELETE FROM jobs WHERE book_id = ?1", [id])?;
            }
            // Versions left behind, so `mark_outdated` marks it again.
            tx.execute(
                "UPDATE books SET process = ?2, update_level = NULL, dense = NULL,
                   map = coalesce(kept_map, map), sync = coalesce(kept_sync, sync),
                   kept_map = NULL, kept_sync = NULL,
                   transcript_version = iif(?3, 0, transcript_version)
                 WHERE id = ?1",
                params![id, Process::Ready, kept],
            )?;
        }
    }
    Ok(())
}

/// Planning or resolving failed: the book needs attention.
pub fn fail_book(conn: &mut Connection, c: &BookClaim, error: &str) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    if release(&tx, c)? {
        mark_failed(&tx, c.id, error)?;
    }
    tx.commit()
}

/// A job couldn't start: the model can't be downloaded or loaded, or the EPUB can't be read.
/// The job is queued again, so the next try is the same job, until it's out of attempts;
/// then the book needs attention, with `error`, and its jobs left are failed, so the book
/// fails once, not once per chunk. Nothing happens to a job no longer leased: the book was
/// restarted meanwhile, and its new run stands.
pub fn setup_failed(conn: &mut Connection, lease: &Lease, error: &str) -> rusqlite::Result<()> {
    if lease.attempts < MAX_ATTEMPTS {
        return finish_job(conn, lease.id, Err(error.into())).map(drop);
    }
    let tx = conn.transaction()?;
    let leased: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE id = ?1 AND state = 'leased')",
        [lease.id],
        |r| r.get(0),
    )?;
    if leased {
        tx.execute(
            "UPDATE jobs SET state = 'failed', lease_until = NULL, error = ?2
             WHERE book_id = ?1 AND state IN ('queued', 'leased')",
            params![lease.book_id, error],
        )?;
        mark_failed(&tx, lease.book_id, error)?;
    }
    tx.commit()
}

/// A leased chunk job.
pub struct Lease {
    pub id: i64,
    pub book_id: BookId,
    /// The book's, for the logs.
    pub title: String,
    pub job: ChunkJob,
    /// This one included.
    pub attempts: i64,
}

/// Leases the next runnable job: queued, or leased by a worker whose lease ran out (it
/// hung). By priority (`priority!`), but never the dense pass's (`lease_dense`); then books
/// go one at a time, so a book's refinement doesn't wait behind every other book's first
/// pass. An expired job out of attempts is failed instead, and the next one tried.
/// Select-then-update is safe because the caller holds the only connection.
pub fn lease_job(conn: &Connection, now: u64, ttl: u64) -> rusqlite::Result<Option<Lease>> {
    lease(conn, now, ttl, 0..=1)
}

/// Leases the next job of a dense pass, as `lease_job` does: for when no other job can run.
pub fn lease_dense(conn: &Connection, now: u64, ttl: u64) -> rusqlite::Result<Option<Lease>> {
    lease(conn, now, ttl, 2..=2)
}

fn lease(
    conn: &Connection,
    now: u64,
    ttl: u64,
    priorities: RangeInclusive<i64>,
) -> rusqlite::Result<Option<Lease>> {
    loop {
        let mut next = None;
        // A pass per priority: sorting by it would sort every runnable job.
        for priority in priorities.clone() {
            next = conn
                .prepare_cached(concat!(
                    "SELECT j.id, j.book_id, j.at_ms, j.len_ms, b.spec,
                   j.state = 'leased' AND j.attempts >= ?2, b.title, j.attempts + 1
                 FROM jobs j JOIN books b ON b.id = j.book_id
                 WHERE ",
                    priority!("b"),
                    " = ?3 AND ",
                    runnable!(),
                    " ORDER BY j.book_id, j.id LIMIT 1",
                ))?
                .query_row(params![now, MAX_ATTEMPTS, priority], |r| {
                    let lease = Lease {
                        id: r.get(0)?,
                        book_id: r.get(1)?,
                        title: r.get(6)?,
                        job: ChunkJob {
                            book: json(r, 4)?,
                            at_ms: r.get(2)?,
                            len_ms: r.get(3)?,
                        },
                        attempts: r.get(7)?,
                    };
                    Ok((lease, r.get::<_, bool>(5)?))
                })
                .optional()?;
            if next.is_some() {
                break;
            }
        }
        let Some((lease, out_of_attempts)) = next else {
            return Ok(None);
        };
        if out_of_attempts {
            conn.prepare_cached(
                "UPDATE jobs SET state = 'failed', lease_until = NULL,
                   error = coalesce(error, 'the worker stopped responding')
                 WHERE id = ?1",
            )?
            .execute([lease.id])?;
            continue;
        }
        conn.prepare_cached(
            "UPDATE jobs SET state = 'leased', lease_until = ?2, attempts = attempts + 1
             WHERE id = ?1",
        )?
        .execute(params![lease.id, now + ttl])?;
        return Ok(Some(lease));
    }
}

/// Posts a job's outcome. An error queues it again until it's out of attempts. A job no
/// longer leased (its book stopped meanwhile) stays as it is. True when a job given up on
/// ended its book's dense pass.
pub fn finish_job(
    conn: &Connection,
    id: i64,
    outcome: Result<Option<ChunkResult>, String>,
) -> rusqlite::Result<bool> {
    match outcome {
        Ok(result) => {
            conn.prepare_cached(
                "UPDATE jobs SET state = 'done', result = ?2, lease_until = NULL
                 WHERE id = ?1 AND state = 'leased'",
            )?
            .execute(params![id, to_json(&result)?])?;
        }
        Err(e) => {
            let posted = conn.execute(
                "UPDATE jobs SET error = ?2, lease_until = NULL,
                   state = CASE WHEN attempts >= ?3 THEN 'failed' ELSE 'queued' END
                 WHERE id = ?1 AND state = 'leased'",
                params![id, e, MAX_ATTEMPTS],
            )?;
            if posted == 0 {
                return Ok(false);
            }
            // A ready book's sync is fine: its dense pass ends quietly, and starts again at
            // the next start.
            let ended = conn.execute(
                "UPDATE books SET dense = NULL
                 WHERE process = 'ready'
                   AND id = (SELECT book_id FROM jobs WHERE id = ?1 AND state = 'failed')",
                [id],
            )?;
            if ended > 0 {
                let book =
                    conn.query_row("SELECT book_id FROM jobs WHERE id = ?1", [id], |r| r.get(0))?;
                record_run(conn, book, Some(e.as_str()), false)?;
                conn.execute(
                    "DELETE FROM jobs WHERE state = 'queued'
                       AND book_id = ?1",
                    [book],
                )?;
                return Ok(true);
            }
            // A job that's given up on shows on its book.
            conn.execute(
                "UPDATE books SET error = ?2
                 WHERE id = (SELECT book_id FROM jobs WHERE id = ?1 AND state = 'failed')",
                params![id, e],
            )?;
        }
    }
    Ok(false)
}

/// What book work is, from its book's `process`, `update_level` and whether it keeps a
/// sync for the run (`kept_map`).
fn job_kind(process: Option<Process>, level: Option<i64>, kept: bool) -> JobKind {
    match level {
        Some(UPDATE_MAP) => JobKind::UpdateMap,
        Some(UPDATE_SEARCH) => JobKind::UpdateText,
        Some(_) => JobKind::UpdateTranscript,
        None if process == Some(Process::Ready) => JobKind::Dense,
        None if kept => JobKind::SyncAgain,
        None => JobKind::FirstPass,
    }
}

/// How many waiting books `jobs` lists: after a version bump, every ready book waits.
const WAITING_SHOWN: usize = 100;

/// How many finished runs `runs` keeps.
const RECENT_RUNS: i64 = 50;

/// Keeps book `id`'s run as finished now, read from the book before its end is stored:
/// with `error`, failed, or for a book that has a sync, kept. `dense_left`: a dense round
/// with more to come, which ends no run.
fn record_run(
    conn: &Connection,
    id: BookId,
    error: Option<&str>,
    dense_left: bool,
) -> rusqlite::Result<()> {
    let (title, process, level, kept, started): (String, _, _, _, Option<u64>) = conn
        .prepare_cached(
            "SELECT title, process, update_level, kept_map IS NOT NULL, run_started
             FROM books WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
    let kind = job_kind(process, level, kept);
    if kind == JobKind::Dense && dense_left {
        return Ok(());
    }
    let synced = !matches!(kind, JobKind::FirstPass | JobKind::SyncAgain);
    let outcome = match (error, synced) {
        (None, false) => RunOutcome::Ready,
        (None, true) => RunOutcome::Updated,
        (Some(_), false) => RunOutcome::Failed,
        (Some(_), true) => RunOutcome::Kept,
    };
    conn.prepare_cached(
        "INSERT INTO runs (book_id, title, kind, outcome, error, started_at, finished_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, unixepoch())",
    )?
    .execute(params![
        id,
        title,
        to_json(&kind)?,
        to_json(&outcome)?,
        error,
        started
    ])?;
    conn.prepare_cached("DELETE FROM runs WHERE id <= last_insert_rowid() - ?1")?
        .execute([RECENT_RUNS])?;
    conn.prepare_cached("UPDATE books SET run_started = NULL WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}

/// The books with work: those running (a book lease held, processing, or a chunk of theirs
/// leased), then those waiting, each in the order the server takes them (`priority!`, then
/// as `claim` does): the first `WAITING_SHOWN`, and how many wait in all.
pub fn jobs(conn: &Connection, now: u64) -> rusqlite::Result<(Vec<Job>, Vec<Job>, u32)> {
    let rows = conn
        .prepare_cached(concat!(
            "SELECT id, title, process, update_level, kept_map IS NOT NULL, ",
            priority!("b"),
            ", ",
            improving!("b"),
            ", run_started,
               b.process = 'processing' OR (b.lease_until IS NOT NULL AND b.lease_until >= ?1) OR EXISTS (
                 SELECT 1 FROM jobs j
                 WHERE j.book_id = b.id AND j.state = 'leased' AND j.lease_until >= ?1)
             FROM books b WHERE ",
            active!("b"),
            " ORDER BY ",
            priority!("b"),
            ", ",
            claim_order!("b"),
        ))?
        .query_map([now], |r| {
            let job = Job {
                id: r.get::<_, BookId>(0)?.to_string(),
                title: r.get(1)?,
                kind: job_kind(r.get(2)?, r.get(3)?, r.get(4)?),
                round: None,
                priority: r.get(5)?,
                jobs: None,
                improving: r.get(6)?,
                started_at: r.get(7)?,
            };
            Ok((r.get::<_, BookId>(0)?, job, r.get::<_, bool>(8)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let (mut running, mut waiting, mut waiting_total) = (vec![], vec![], 0);
    for (id, mut job, now_running) in rows {
        if !now_running {
            if waiting.len() < WAITING_SHOWN {
                waiting.push(job);
            }
            waiting_total += 1;
            continue;
        }
        let (round, jobs) = round_and_jobs(conn, id)?;
        job.round = round;
        // Chunks done of the run's, for a pass that transcribes: an update adds none, and a
        // dense pass's add to the first pass's (it shows `improving`).
        job.jobs = matches!(
            job.kind,
            JobKind::FirstPass | JobKind::SyncAgain | JobKind::UpdateTranscript
        )
        .then_some(jobs);
        running.push(job);
    }
    Ok((running, waiting, waiting_total))
}

/// The latest finished runs, newest first.
pub fn recent_runs(conn: &Connection) -> rusqlite::Result<Vec<Run>> {
    conn.prepare_cached(
        "SELECT b.id, r.title, r.kind, r.outcome, r.error, r.started_at, r.finished_at
         FROM runs r LEFT JOIN books b ON b.id = r.book_id AND b.title = r.title
         ORDER BY r.id DESC",
    )?
    .query_map([], |r| {
        Ok(Run {
            id: r.get::<_, Option<BookId>>(0)?.map(|id| id.to_string()),
            title: r.get(1)?,
            kind: json(r, 2)?,
            outcome: json(r, 3)?,
            error: r.get(4)?,
            started_at: r.get(5)?,
            finished_at: r.get(6)?,
        })
    })?
    .collect()
}

/// A sure book titled `title` in uppercase, known by its files.
/// A signed-in user, as the auth layer hands them to handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub role: Role,
}

/// The role in column `i`.
fn role_at(r: &Row, i: usize) -> rusqlite::Result<Role> {
    match r.get_ref(i)?.as_str()? {
        "admin" => Ok(Role::Admin),
        "user" => Ok(Role::User),
        s => Err(rusqlite::Error::InvalidColumnType(i, s.into(), Type::Text)),
    }
}

/// Whether the server is in setup: the first admin is still a placeholder.
pub fn in_setup(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT username IS NULL FROM users WHERE id = ?1",
        [FIRST_ADMIN],
        |r| r.get(0),
    )
}

/// Completes the placeholder first admin; false if it already was.
pub fn complete_admin(conn: &Connection, username: &str, hash: &str) -> rusqlite::Result<bool> {
    let n = conn.execute(
        "UPDATE users SET username = ?2, password_hash = ?3
         WHERE id = ?1 AND username IS NULL",
        params![FIRST_ADMIN, username, hash],
    )?;
    Ok(n == 1)
}

/// An account found by username (any case): the user, their password hash (`None`: no
/// local password) and whether it is turned off.
pub struct Account {
    pub user: User,
    pub hash: Option<String>,
    pub disabled: bool,
}

pub fn account(conn: &Connection, username: &str) -> rusqlite::Result<Option<Account>> {
    account_where(conn, "username = ?1", [username])
}

/// The account linked to an OIDC identity (issuer, `sub`).
pub fn oidc_account(
    conn: &Connection,
    (issuer, subject): (&str, &str),
) -> rusqlite::Result<Option<Account>> {
    account_where(
        conn,
        "oidc_issuer = ?1 AND oidc_subject = ?2",
        [issuer, subject],
    )
}

fn account_where(
    conn: &Connection,
    filter: &str,
    params: impl rusqlite::Params,
) -> rusqlite::Result<Option<Account>> {
    conn.query_row(
        &format!("SELECT id, role, password_hash, disabled FROM users WHERE {filter}"),
        params,
        |r| {
            Ok(Account {
                user: User {
                    id: r.get(0)?,
                    role: role_at(r, 1)?,
                },
                hash: r.get(2)?,
                disabled: r.get(3)?,
            })
        },
    )
    .optional()
}

/// Starts a session for `user` (its token's hash), and records the sign-in. Sessions unused
/// for `max_age` seconds go first. `id_token`: an OIDC sign-in's, the provider's logout hint.
pub fn create_session(
    conn: &Connection,
    token_hash: &str,
    user: i64,
    id_token: Option<&str>,
    now: u64,
    max_age: u64,
) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM sessions WHERE device IS NULL AND seen_at + ?2 <= ?1",
        [now, max_age],
    )?;
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, seen_at, id_token)
         VALUES (?1, ?2, ?3, ?3, ?4)",
        params![token_hash, user, now, id_token],
    )?;
    conn.execute(
        "UPDATE users SET last_login_at = ?2 WHERE id = ?1",
        params![user, now],
    )?;
    Ok(())
}

/// The user of a session used in the last `max_age` seconds, and whether its last use was
/// written now: at most once an hour, not on every request.
pub fn session_user(
    conn: &Connection,
    token_hash: &str,
    now: u64,
    max_age: u64,
) -> rusqlite::Result<Option<(User, bool)>> {
    let Some((user, seen_at)) = conn
        .query_row(
            "SELECT u.id, u.role, s.seen_at FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.device IS NULL AND s.seen_at + ?3 > ?2",
            params![token_hash, now, max_age],
            |r| {
                let user = User {
                    id: r.get(0)?,
                    role: role_at(r, 1)?,
                };
                Ok((user, r.get::<_, u64>(2)?))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let renewed = now.saturating_sub(seen_at) >= 3600;
    if renewed {
        conn.execute(
            "UPDATE sessions SET seen_at = ?2 WHERE token_hash = ?1",
            params![token_hash, now],
        )?;
    }
    Ok(Some((user, renewed)))
}

/// Ends a session: its user, and its ID token if it was an OIDC sign-in's.
pub fn delete_session(
    conn: &Connection,
    token_hash: &str,
) -> rusqlite::Result<Option<(i64, Option<String>)>> {
    conn.query_row(
        "DELETE FROM sessions WHERE token_hash = ?1 RETURNING user_id, id_token",
        [token_hash],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// The user as `GET /api/auth` shows them, with their preferences.
pub fn me(conn: &Connection, user: i64) -> rusqlite::Result<Me> {
    conn.query_row(
        "SELECT username, role, preferences, oidc_subject IS NOT NULL FROM users WHERE id = ?1",
        [user],
        |r| {
            Ok(Me {
                id: user.to_string(),
                username: r.get(0)?,
                role: role_at(r, 1)?,
                oidc_linked: r.get(3)?,
                preferences: json(r, 2)?,
            })
        },
    )
}

/// Replaces one of the user's preference stores (`value`: a JSON object).
pub fn save_preference(
    conn: &Connection,
    user: i64,
    key: &str,
    value: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET preferences = json_set(preferences, '$.' || json_quote(?2), json(?3))
         WHERE id = ?1",
        params![user, key, value],
    )?;
    Ok(())
}

/// Sets the account's password, turns it on, makes it admin with `admin`, and ends its
/// sessions; false if there's no such username.
pub fn reset_password(
    conn: &mut Connection,
    username: &str,
    hash: &str,
    admin: bool,
) -> rusqlite::Result<bool> {
    let tx = conn.transaction()?;
    let n = tx.execute(
        "UPDATE users SET password_hash = ?2, disabled = 0,
           role = iif(?3, 'admin', role)
         WHERE username = ?1",
        params![username, hash, admin],
    )?;
    let id = tx
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            [username],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        end_access(&tx, id)?;
    }
    tx.commit()?;
    Ok(n == 1)
}

/// Signs `user` out everywhere: when they are turned off (their keys are kept for when
/// they're turned on again).
fn end_sessions(conn: &Connection, user: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions WHERE user_id = ?1", [user])?;
    Ok(())
}

/// After a password reset: signs `user` out everywhere and revokes their API keys, which
/// whoever had the old password may have made. How many keys went.
fn end_access(conn: &Connection, user: i64) -> rusqlite::Result<usize> {
    end_sessions(conn, user)?;
    conn.execute("DELETE FROM api_keys WHERE user_id = ?1", [user])
}

/// Every username, in order.
pub fn usernames(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    conn.prepare("SELECT username FROM users WHERE username IS NOT NULL ORDER BY username")?
        .query_map([], |r| r.get(0))?
        .collect()
}

/// What an OIDC identity's first sign-in matches an account by (`OIDC_LINK_BY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkBy {
    Email,
    Username,
}

/// The accounts not linked to an OIDC identity yet whose email (any case) or username is
/// `value`.
pub fn unlinked(conn: &Connection, by: LinkBy, value: &str) -> rusqlite::Result<Vec<User>> {
    let matches = match by {
        LinkBy::Email => "lower(email) = lower(?1)",
        LinkBy::Username => "username = ?1",
    };
    conn.prepare(&format!(
        "SELECT id, role FROM users WHERE {matches} AND oidc_subject IS NULL ORDER BY id"
    ))?
    .query_map([value], |r| {
        Ok(User {
            id: r.get(0)?,
            role: role_at(r, 1)?,
        })
    })?
    .collect()
}

/// Links `user` to an OIDC identity (issuer, `sub`), unless the account is gone or has
/// one already (it is never replaced); whether it was linked.
pub fn link_oidc(
    conn: &Connection,
    user: i64,
    (issuer, subject): (&str, &str),
) -> rusqlite::Result<bool> {
    let n = conn.execute(
        "UPDATE users SET oidc_issuer = ?2, oidc_subject = ?3
         WHERE id = ?1 AND oidc_subject IS NULL",
        params![user, issuer, subject],
    )?;
    Ok(n == 1)
}

/// An account for an OIDC identity, with no local password, named `name` or, when that is
/// taken, `name2`, `name3`…: the placeholder first admin completed (`first_admin`, while in
/// setup), else a new user. Its id.
pub fn register_oidc(
    conn: &Connection,
    name: &str,
    email: Option<&str>,
    (issuer, subject): (&str, &str),
    first_admin: bool,
    now: u64,
) -> rusqlite::Result<i64> {
    let mut username = name.to_owned();
    for n in 2.. {
        let taken: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)",
            [&username],
            |r| r.get(0),
        )?;
        if !taken {
            break;
        }
        username = format!("{name}{n}");
    }
    let completed = first_admin
        && conn.execute(
            "UPDATE users SET username = ?2, email = ?3, oidc_issuer = ?4, oidc_subject = ?5
             WHERE id = ?1 AND username IS NULL",
            params![FIRST_ADMIN, username, email, issuer, subject],
        )? == 1;
    if completed {
        return Ok(FIRST_ADMIN);
    }
    conn.execute(
        "INSERT INTO users (username, email, role, oidc_issuer, oidc_subject, created_at)
         VALUES (?1, ?2, 'user', ?3, ?4, ?5)",
        params![username, email, issuer, subject, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Whether no admin but `user` can sign in (one with a username, turned on): demoting,
/// disabling or deleting `user`, if they are an admin, would leave the server without one.
pub fn last_admin(conn: &Connection, user: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM users WHERE role = 'admin' AND disabled = 0
                              AND username IS NOT NULL AND id != ?1)",
        [user],
        |r| r.get(0),
    )
}

/// Sets `user`'s role, unless that would demote the last admin who can sign in; whether it
/// was set.
pub fn set_role(conn: &Connection, user: i64, role: Role) -> rusqlite::Result<bool> {
    if role == Role::User && last_admin(conn, user)? {
        return Ok(false);
    }
    conn.execute(
        "UPDATE users SET role = ?2 WHERE id = ?1",
        params![user, role_str(role)],
    )?;
    Ok(true)
}

pub fn role_str(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::User => "user",
    }
}

const ADMIN_USER: &str = "SELECT id, username, email, role, disabled, password_hash IS NOT NULL,
     oidc_subject IS NOT NULL, created_at, last_login_at,
     (SELECT count(*) FROM sessions s WHERE s.user_id = users.id AND s.device IS NOT NULL)
     FROM users";

fn admin_user_at(r: &Row) -> rusqlite::Result<AdminUser> {
    Ok(AdminUser {
        id: r.get::<_, i64>(0)?.to_string(),
        username: r.get(1)?,
        email: r.get(2)?,
        role: role_at(r, 3)?,
        disabled: r.get(4)?,
        has_password: r.get(5)?,
        oidc_linked: r.get(6)?,
        created_at: r.get(7)?,
        last_login_at: r.get(8)?,
        devices: r.get(9)?,
    })
}

/// Every account (not the placeholder first admin, in setup), by username.
pub fn users(conn: &Connection) -> rusqlite::Result<Vec<AdminUser>> {
    conn.prepare(&format!(
        "{ADMIN_USER} WHERE username IS NOT NULL ORDER BY username"
    ))?
    .query_map([], admin_user_at)?
    .collect()
}

/// One account, as `users` lists it.
pub fn user(conn: &Connection, id: i64) -> rusqlite::Result<Option<AdminUser>> {
    conn.query_row(
        &format!("{ADMIN_USER} WHERE id = ?1 AND username IS NOT NULL"),
        [id],
        admin_user_at,
    )
    .optional()
}

/// A new account (`hash`: `None` for no local password); its id, or `None` if the username
/// is taken.
pub fn create_user(
    conn: &Connection,
    username: &str,
    email: Option<&str>,
    hash: Option<&str>,
    role: Role,
    now: u64,
) -> rusqlite::Result<Option<i64>> {
    let n = conn.execute(
        "INSERT INTO users (username, email, password_hash, role, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (username) DO NOTHING",
        params![username, email, hash, role_str(role), now],
    )?;
    Ok((n == 1).then(|| conn.last_insert_rowid()))
}

/// Whether `user` is an admin, and the last who can sign in (`false` if there's no such
/// account).
fn is_last_admin(conn: &Connection, user: i64) -> rusqlite::Result<bool> {
    let admin = conn
        .query_row(
            "SELECT role = 'admin' FROM users WHERE id = ?1",
            [user],
            |r| r.get(0),
        )
        .optional()?;
    Ok(admin == Some(true) && last_admin(conn, user)?)
}

/// What an admin changes about an account at once.
pub enum Changed {
    Done,
    /// Nothing: it would take away the last admin who can sign in.
    LastAdmin,
    /// Nothing: there's no such account.
    NoUser,
}

/// Changes an account's role, or turns it off (its sessions end) or on: all of it or
/// nothing.
pub fn change_user(
    conn: &mut Connection,
    user: i64,
    role: Option<Role>,
    disabled: Option<bool>,
) -> rusqlite::Result<Changed> {
    let tx = conn.transaction()?;
    let demoted = role == Some(Role::User) || disabled == Some(true);
    if demoted && is_last_admin(&tx, user)? {
        return Ok(Changed::LastAdmin);
    }
    let n = tx.execute(
        "UPDATE users SET role = coalesce(?2, role), disabled = coalesce(?3, disabled)
         WHERE id = ?1",
        params![user, role.map(role_str), disabled],
    )?;
    if n == 0 {
        return Ok(Changed::NoUser);
    }
    if disabled == Some(true) {
        end_sessions(&tx, user)?;
    }
    tx.commit()?;
    Ok(Changed::Done)
}

/// Sets an account's local password, ends its sessions and revokes its API keys; how many
/// keys went.
pub fn set_password(conn: &mut Connection, user: i64, hash: &str) -> rusqlite::Result<usize> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE users SET password_hash = ?2 WHERE id = ?1",
        params![user, hash],
    )?;
    let keys = end_access(&tx, user)?;
    tx.commit()?;
    Ok(keys)
}

/// Deletes an account with its sessions, keys, positions and bookmarks, unless it is the last admin
/// who can sign in; whether it was deleted.
pub fn delete_user(conn: &Connection, user: i64) -> rusqlite::Result<bool> {
    if is_last_admin(conn, user)? {
        return Ok(false);
    }
    conn.execute("DELETE FROM users WHERE id = ?1", [user])?;
    Ok(true)
}

/// Forgets the account's OIDC identity, and ends the sessions it signed in: the provider
/// no longer signs in to it.
pub fn unlink_oidc(conn: &mut Connection, user: i64) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE users SET oidc_issuer = NULL, oidc_subject = NULL WHERE id = ?1",
        [user],
    )?;
    tx.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND id_token IS NOT NULL",
        [user],
    )?;
    tx.commit()
}

/// A new API key for `user` (its hash, and its first characters); its id.
pub fn create_api_key(
    conn: &Connection,
    user: i64,
    name: &str,
    (hash, prefix): (&str, &str),
    now: u64,
    expires_at: Option<u64>,
) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO api_keys (user_id, name, key_hash, prefix, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![user, name, hash, prefix, now, expires_at],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The user's API keys, newest first.
pub fn api_keys(conn: &Connection, user: i64) -> rusqlite::Result<Vec<ApiKey>> {
    conn.prepare(
        "SELECT id, name, prefix, created_at, last_used_at, expires_at FROM api_keys
         WHERE user_id = ?1 ORDER BY id DESC",
    )?
    .query_map([user], |r| {
        Ok(ApiKey {
            id: r.get::<_, i64>(0)?.to_string(),
            name: r.get(1)?,
            prefix: r.get(2)?,
            created_at: r.get(3)?,
            last_used_at: r.get(4)?,
            expires_at: r.get(5)?,
        })
    })?
    .collect()
}

/// Revokes one of the user's API keys; its name, or `None` if they have no such key.
pub fn delete_api_key(conn: &Connection, user: i64, id: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "DELETE FROM api_keys WHERE id = ?2 AND user_id = ?1 RETURNING name",
        [user, id],
        |r| r.get(0),
    )
    .optional()
}

/// The user of an API key (its hash) that hasn't expired, unless they are turned off; its
/// use is recorded, at most hourly (as sessions' are), not on every request.
pub fn key_user(conn: &Connection, hash: &str, now: u64) -> rusqlite::Result<Option<User>> {
    let user = conn
        .query_row(
            "SELECT u.id, u.role FROM api_keys k JOIN users u ON u.id = k.user_id
             WHERE k.key_hash = ?1 AND coalesce(k.expires_at > ?2, 1) AND u.disabled = 0",
            params![hash, now],
            |r| {
                Ok(User {
                    id: r.get(0)?,
                    role: role_at(r, 1)?,
                })
            },
        )
        .optional()?;
    if user.is_some() {
        conn.execute(
            "UPDATE api_keys SET last_used_at = ?2
             WHERE key_hash = ?1 AND coalesce(last_used_at <= ?2 - 3600, 1)",
            params![hash, now],
        )?;
    }
    Ok(user)
}

/// A device's tokens, hashed: the access token with its expiry, and the refresh token; and
/// the address it asked for them from.
pub struct DeviceTokens<'a> {
    pub access: &'a str,
    pub expires_at: u64,
    pub refresh: &'a str,
    pub ip: Option<&'a str>,
}

/// Signs the app in on a device named `name` for `user`, unless they are turned off now;
/// whether it did. `family`: the hash of the part of the refresh token every rotation
/// keeps. Devices that haven't refreshed in `max_age` seconds go first.
pub fn create_device(
    conn: &Connection,
    user: i64,
    name: &str,
    family: &str,
    t: &DeviceTokens,
    id_token: Option<&str>,
    (now, max_age): (u64, u64),
) -> rusqlite::Result<bool> {
    conn.execute(
        "DELETE FROM sessions WHERE device IS NOT NULL AND seen_at + ?2 <= ?1",
        [now, max_age],
    )?;
    let n = conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, seen_at, id_token, device,
           refresh_family, refresh_hash, expires_at, ip)
         SELECT ?1, id, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9 FROM users WHERE id = ?2 AND disabled = 0",
        params![
            t.access,
            user,
            now,
            id_token,
            name,
            family,
            t.refresh,
            t.expires_at,
            t.ip
        ],
    )?;
    conn.execute(
        "UPDATE users SET last_login_at = ?2 WHERE id = ?1 AND ?3",
        params![user, now, n == 1],
    )?;
    Ok(n == 1)
}

/// The user of a device's access token (its hash) that hasn't expired.
pub fn device_user(conn: &Connection, hash: &str, now: u64) -> rusqlite::Result<Option<User>> {
    conn.query_row(
        "SELECT u.id, u.role FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1 AND s.device IS NOT NULL AND s.expires_at > ?2",
        params![hash, now],
        |r| {
            Ok(User {
                id: r.get(0)?,
                role: role_at(r, 1)?,
            })
        },
    )
    .optional()
}

/// What a refresh token did.
#[derive(Debug, PartialEq, Eq)]
pub enum Refreshed {
    /// The device's tokens are now `new`.
    Done,
    /// It was an old one of the device's: someone else may hold it, so the device is
    /// signed out. Its user and name.
    Reused { user: i64, device: String },
    /// No device has it, or it went unused too long.
    Unknown,
}

/// How long after a refresh the refresh token it replaced still works: the app may not have
/// got the answer, and tries again with the token it has.
pub const REFRESH_GRACE: u64 = 30;

/// Rotates a device's tokens: the refresh token whose `family` and whole `hash` are given
/// becomes `new`, if it is the current one and was used in the last `max_age` seconds, or
/// the one before it within `REFRESH_GRACE` of that refresh (the window doesn't move).
pub fn refresh_device(
    conn: &Connection,
    (family, hash): (&str, &str),
    new: &DeviceTokens,
    (now, max_age): (u64, u64),
) -> rusqlite::Result<Refreshed> {
    let found = conn
        .query_row(
            "SELECT id, user_id, device, seen_at + ?2 > ?3 FROM sessions WHERE refresh_family = ?1",
            params![family, max_age, now],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((id, user, device, live)) = found else {
        return Ok(Refreshed::Unknown);
    };
    if !live {
        conn.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
        return Ok(Refreshed::Unknown);
    }
    // Only if it is still the current one (or the one before, just after): of two refreshes
    // with it, the second is a reuse. One statement, so two at once can't both pass.
    let n = conn.execute(
        "UPDATE sessions SET token_hash = ?3, refresh_hash = ?4, expires_at = ?5, ip = ?7,
           previous_hash = CASE WHEN refresh_hash = ?2 THEN refresh_hash ELSE previous_hash END,
           seen_at = CASE WHEN refresh_hash = ?2 THEN ?6 ELSE seen_at END
         WHERE id = ?1 AND (refresh_hash = ?2 OR (previous_hash = ?2 AND seen_at + ?8 > ?6))",
        params![
            id,
            hash,
            new.access,
            new.refresh,
            new.expires_at,
            now,
            new.ip,
            REFRESH_GRACE
        ],
    )?;
    if n == 1 {
        return Ok(Refreshed::Done);
    }
    conn.execute("DELETE FROM sessions WHERE id = ?1", [id])?;
    Ok(Refreshed::Reused { user, device })
}

/// The devices `user` is signed in on, last used first.
pub fn devices(
    conn: &Connection,
    user: i64,
    caller: Option<&str>,
) -> rusqlite::Result<Vec<Device>> {
    conn.prepare(
        "SELECT id, device, created_at, seen_at, ip, token_hash IS ?2 FROM sessions
         WHERE user_id = ?1 AND device IS NOT NULL ORDER BY seen_at DESC, id DESC",
    )?
    .query_map(params![user, caller], |r| {
        Ok(Device {
            id: r.get::<_, i64>(0)?.to_string(),
            name: r.get(1)?,
            created_at: r.get(2)?,
            last_used_at: r.get(3)?,
            ip: r.get(4)?,
            current: r.get(5)?,
        })
    })?
    .collect()
}

/// Signs one of `user`'s devices out; its name, or `None` if they have no such device.
pub fn delete_device(conn: &Connection, user: i64, id: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "DELETE FROM sessions WHERE id = ?2 AND user_id = ?1 AND device IS NOT NULL
         RETURNING device",
        [user, id],
        |r| r.get(0),
    )
    .optional()
}

/// Signs all of `user`'s devices out; how many.
pub fn delete_devices(conn: &Connection, user: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND device IS NOT NULL",
        [user],
    )
}

/// How long the audit log keeps a row: 90 days.
const AUDIT_DAYS: u64 = 90;
/// The audit log shows this many rows, newest first.
const AUDIT_SHOWN: u32 = 500;

/// Who an audit row is about: a user, by id (their name now is kept), or a name as typed.
pub enum Who<'a> {
    Id(i64),
    /// A username as typed: recorded only if it names an account, else `(unknown)` (people
    /// type passwords there by mistake).
    Name(&'a str),
    Nobody,
}

/// Adds a row to the audit log, and drops the rows past `AUDIT_DAYS`.
pub fn audit(
    conn: &Connection,
    now: u64,
    ip: Option<&str>,
    who: Who,
    event: &str,
    detail: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM audit WHERE at < ?1",
        [now.saturating_sub(AUDIT_DAYS * 86_400)],
    )?;
    let (id, name) = match who {
        Who::Id(id) => (Some(id), None),
        Who::Name(name) => (None, Some(name)),
        Who::Nobody => (None, None),
    };
    conn.execute(
        "INSERT INTO audit (at, ip, username, event, detail)
         VALUES (?1, ?2, coalesce(
           (SELECT username FROM users WHERE id = ?3 OR username = ?4),
           iif(?4 IS NULL, NULL, '(unknown)')
         ), ?5, ?6)",
        params![now, ip, id, name, event, detail],
    )?;
    Ok(())
}

/// The latest rows of the audit log, newest first.
pub fn audit_log(conn: &Connection) -> rusqlite::Result<Vec<AuditEntry>> {
    // shortcut: the newest AUDIT_SHOWN rows only; page back once someone needs older ones.
    conn.prepare("SELECT at, ip, username, event, detail FROM audit ORDER BY id DESC LIMIT ?1")?
        .query_map([AUDIT_SHOWN], |r| {
            Ok(AuditEntry {
                at: r.get(0)?,
                ip: r.get(1)?,
                username: r.get(2)?,
                event: r.get(3)?,
                detail: r.get(4)?,
            })
        })?
        .collect()
}

/// A reader who isn't an admin, as an admin would add them (phase W).
#[cfg(test)]
pub fn test_user(conn: &Connection, name: &str) -> i64 {
    conn.execute(
        "INSERT INTO users (username, role, created_at) VALUES (?1, 'user', 0)",
        [name],
    )
    .unwrap();
    conn.last_insert_rowid()
}

#[cfg(test)]
pub fn test_book(title: &str, ebook: &[&str], audiobook: &[&str]) -> Book {
    let files = |p: &[&str]| -> Vec<library::File> {
        p.iter()
            .map(|s| library::File {
                path: s.to_string(),
                size: 1,
                mtime: 0,
                links: Vec::new(),
            })
            .collect()
    };
    Book {
        keys: ebook
            .iter()
            .chain(audiobook)
            .map(|s| s.to_string())
            .collect(),
        title: title.to_uppercase(),
        author: "Author".into(),
        author_sort: None,
        description: None,
        series: None,
        series_number: None,
        narrator: None,
        links: Vec::new(),
        ebook: files(ebook),
        audiobook: files(audiobook),
        matched: Match::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use library::Decision;
    use types::ReviewAction;

    fn summary(conn: &Connection) -> Vec<(String, LibraryStatus)> {
        library(conn, FIRST_ADMIN)
            .unwrap()
            .into_iter()
            .map(|b| (b.title, b.status))
            .collect()
    }

    fn id_of(conn: &Connection, key: &str) -> BookId {
        book_with_key(conn, key).unwrap().unwrap()
    }

    fn spec() -> BookSpec {
        BookSpec {
            engine: "whisper-cpp".into(),
            model: "tiny.en".into(),
            language: "en".into(),
            epub: "/a.epub".into(),
            audio: vec![AudioFile {
                path: "/a.mp3".into(),
                ms: 60_000,
            }],
        }
    }

    /// Runs the book's one queued job (finding nothing), then resolves the round to `outcome`
    /// with an empty map.
    fn round(conn: &mut Connection, outcome: &Outcome) {
        let l = lease_job(conn, 0, 10).unwrap().unwrap();
        finish_job(conn, l.id, Ok(None)).unwrap();
        let c = claim_book(conn, 0, 10).unwrap().unwrap();
        save_round(conn, &c, &empty_map(), 0, outcome, 10_000).unwrap();
    }

    /// Where the book's jobs sampled, and their results.
    fn sampled(conn: &Connection, id: BookId) -> Vec<(u64, Option<ChunkResult>)> {
        let jobs = round_inputs(conn, id).unwrap();
        jobs.into_iter().map(|(_, at, r)| (at, r)).collect()
    }

    fn empty_map() -> BlockMap {
        BlockMap {
            blocks: vec![],
            anchors: vec![],
        }
    }

    /// Claims and plans the only queued book, with one chunk at 1 s.
    fn plan(conn: &mut Connection, now: u64) -> BookId {
        let c = claim_book(conn, now, 10).unwrap().expect("a queued book");
        assert!(matches!(c.work, Work::Plan { .. }));
        save_plan(conn, &c, &spec(), &[1000], 10_000).unwrap();
        c.id
    }

    /// A ready book "a" whose sync was built with `column` at 0, marked for its update.
    fn outdated(column: &str) -> (Connection, BookId) {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(&mut conn, &[test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let id = plan(&mut conn, 0);
        round(&mut conn, &Outcome::Ready);
        conn.execute(&format!("UPDATE books SET {column} = 0"), [])
            .unwrap();
        assert_eq!(mark_outdated(&mut conn).unwrap(), 1);
        (conn, id)
    }

    /// #141: an update goes behind a newly added book's work, and starts once it's done.
    #[test]
    fn an_update_waits_for_new_books() {
        let (mut conn, a) = outdated("map_version");
        let books = [
            test_book("a", &["/a.epub"], &["/a.mp3"]),
            test_book("b", &["/b.epub"], &["/b.mp3"]),
        ];
        replace_library(&mut conn, &books).unwrap();
        let b = plan(&mut conn, 0);
        assert_ne!(a, b);
        assert!(
            claim_book(&conn, 0, 10).unwrap().is_none(),
            "b's chunk comes first"
        );
        round(&mut conn, &Outcome::Ready);
        let c = claim_book(&conn, 0, 10).unwrap().expect("a's update");
        assert_eq!(c.id, a);
        assert!(matches!(
            c.work,
            Work::Resolve {
                update: Some(Update::Map),
                ..
            }
        ));
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Ready);
    }

    /// #141: a transcript-level bump transcribes the book again, serving its sync meanwhile;
    /// it reads as ready throughout.
    #[test]
    fn a_transcript_bump_transcribes_again_keeping_the_sync() {
        let (mut conn, id) = outdated("transcript_version");
        let served = map(&conn, id).unwrap().unwrap();
        assert!(served.is_some());
        let c = claim_book(&conn, 0, 10).unwrap().unwrap();
        assert!(matches!(c.work, Work::Plan { .. }));
        save_plan(&mut conn, &c, &spec(), &[0, 5_000], 10_000).unwrap();
        // A book added meanwhile is planned, and its chunks run first.
        let books = [
            test_book("a", &["/a.epub"], &["/a.mp3"]),
            test_book("b", &["/b.epub"], &["/b.mp3"]),
        ];
        replace_library(&mut conn, &books).unwrap();
        let b = plan(&mut conn, 0);
        assert_eq!(lease_job(&conn, 0, 10).unwrap().unwrap().book_id, b);
        assert_eq!(lease_job(&conn, 0, 10).unwrap().unwrap().book_id, id);
        assert_eq!(map(&conn, id).unwrap().unwrap(), served);
        assert_eq!(summary(&conn)[0], ("A".into(), LibraryStatus::Ready));
    }

    /// #141: a run transcribing a ready book again that fails (the model can't download,
    /// say) gives back the sync it had, ready, and is tried again at the next start.
    #[test]
    fn a_failed_transcript_update_gives_back_the_sync() {
        let (mut conn, id) = outdated("transcript_version");
        let served = map(&conn, id).unwrap().unwrap();
        let c = claim_book(&conn, 0, 10).unwrap().unwrap();
        save_plan(&mut conn, &c, &spec(), &[0], 10_000).unwrap();
        for attempts in 1..=MAX_ATTEMPTS {
            let l = lease_job(&conn, 0, 10).unwrap().unwrap();
            assert_eq!(l.attempts, attempts);
            setup_failed(&mut conn, &l, "offline").unwrap();
        }
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Ready);
        assert_eq!(map(&conn, id).unwrap().unwrap(), served);
        let detail = book(&conn, FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!((detail.jobs.failed, detail.error), (0, None));
        assert!(claim_book(&conn, 0, 10).unwrap().is_none());
        assert_eq!(mark_outdated(&mut conn).unwrap(), 1, "tried again");
    }

    /// #145: a new book's first pass comes first, then an update, and the dense pass only
    /// when asked for (`lease_dense`, `claim_dense`), behind both.
    #[test]
    fn the_dense_pass_comes_after_new_books_and_updates() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let mut books = vec![test_book("a", &["/a.epub"], &["/a.mp3"])];
        replace_library(&mut conn, &books).unwrap();
        let a = plan(&mut conn, 0);
        let dense = Outcome::Dense {
            at: vec![20_000],
            covered_pct: 30,
        };
        round(&mut conn, &dense);
        // b is ready, its sync out of date; c is new.
        books.push(test_book("b", &["/b.epub"], &["/b.mp3"]));
        replace_library(&mut conn, &books).unwrap();
        let b = plan(&mut conn, 0);
        round(&mut conn, &Outcome::Ready);
        conn.execute("UPDATE books SET map_version = 0 WHERE id = ?1", [b])
            .unwrap();
        mark_outdated(&mut conn).unwrap();
        books.push(test_book("c", &["/c.epub"], &["/c.mp3"]));
        replace_library(&mut conn, &books).unwrap();
        let c = plan(&mut conn, 0);
        let first = lease_job(&conn, 0, 10).unwrap().unwrap();
        assert_eq!(first.book_id, c);
        assert!(lease_job(&conn, 0, 10).unwrap().is_none(), "no dense job");
        assert!(claim_book(&conn, 0, 10).unwrap().is_none(), "c first");
        assert!(claim_dense(&conn, 0, 10).unwrap().is_none(), "c first");
        let dense_job = lease_dense(&conn, 0, 10).unwrap().unwrap();
        assert_eq!(dense_job.book_id, a);
        finish_job(&conn, first.id, Ok(None)).unwrap();
        let c_round = claim_book(&conn, 0, 10).unwrap().unwrap();
        assert_eq!(c_round.id, c);
        save_round(
            &mut conn,
            &c_round,
            &empty_map(),
            0,
            &Outcome::Ready,
            10_000,
        )
        .unwrap();
        let update = claim_book(&conn, 0, 10).unwrap().unwrap();
        assert_eq!(update.id, b, "the update, though a's dense job runs");
        save_round(&mut conn, &update, &empty_map(), 0, &Outcome::Ready, 10_000).unwrap();
        assert!(claim_dense(&conn, 0, 10).unwrap().is_none(), "its job runs");
        finish_job(&conn, dense_job.id, Ok(None)).unwrap();
        assert!(
            claim_book(&conn, 0, 10).unwrap().is_none(),
            "only when asked"
        );
        let resolve = claim_dense(&conn, 0, 10).unwrap().unwrap();
        assert_eq!(resolve.id, a);
        assert!(matches!(
            resolve.work,
            Work::Resolve {
                update: Some(Update::Dense),
                ..
            }
        ));
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Ready);
    }

    /// #149: Jobs lists the books waiting in the order the server takes them: a's dense
    /// pass, b's update and the new books c and d, added in that order, go c, d, b, a.
    #[test]
    fn waiting_books_show_in_the_order_they_are_claimed() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let books = ["a", "b", "c", "d"].map(|t| test_book(t, &[], &[]));
        let ids = replace_library(&mut conn, &books).unwrap();
        conn.execute_batch(&format!(
            "UPDATE books SET process = 'queued' WHERE id IN ({}, {});
             UPDATE books SET process = 'ready', dense = 0 WHERE id = {};
             UPDATE books SET process = 'ready', update_level = {UPDATE_MAP} WHERE id = {};",
            ids[2], ids[3], ids[0], ids[1]
        ))
        .unwrap();
        let (running, waiting, _) = jobs(&conn, 0).unwrap();
        assert!(running.is_empty());
        let shown: Vec<_> = waiting.into_iter().map(|j| j.id).collect();
        let mut claimed = vec![];
        while let Some(c) = claim_book(&conn, 0, 10)
            .unwrap()
            .or_else(|| claim_dense(&conn, 0, 10).unwrap())
        {
            assert_eq!(jobs(&conn, 0).unwrap().0[0].id, c.id.to_string(), "running");
            claimed.push(c.id.to_string());
            // Its work is done.
            conn.execute(
                "UPDATE books SET process = 'ready', update_level = NULL, dense = 100,
                   lease_until = NULL WHERE id = ?1",
                [c.id],
            )
            .unwrap();
        }
        assert_eq!(shown, claimed);
        assert_eq!(claimed, [3, 4, 2, 1].map(|i| ids[i - 1].to_string()));
    }

    /// #149: Jobs lists the first `WAITING_SHOWN` books waiting, and counts them all.
    #[test]
    fn waiting_shows_the_first_books_and_counts_all() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let books: Vec<_> = (0..WAITING_SHOWN + 2)
            .map(|n| test_book(&n.to_string(), &[], &[]))
            .collect();
        let ids = replace_library(&mut conn, &books).unwrap();
        conn.execute("UPDATE books SET process = 'queued'", [])
            .unwrap();
        let (_, waiting, total) = jobs(&conn, 0).unwrap();
        assert_eq!((waiting.len(), total as usize), (WAITING_SHOWN, ids.len()));
        assert_eq!(waiting[0].id, ids[0].to_string());
    }

    /// #149: a run's start ends with its pass: turning the dense pass off, or an update
    /// taking over the book, doesn't hand the next run the old start.
    #[test]
    fn a_dense_pass_cut_short_leaves_no_start() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let ids = replace_library(&mut conn, &[test_book("a", &[], &[])]).unwrap();
        let started = |conn: &Connection| -> Option<u64> {
            conn.query_row("SELECT run_started FROM books", [], |r| r.get(0))
                .unwrap()
        };
        let mid_pass = "UPDATE books SET process = 'ready', dense = 40, run_started = 1";
        conn.execute(mid_pass, []).unwrap();
        dense_pass(&conn, true).unwrap();
        assert_eq!(started(&conn), Some(1), "still running");
        dense_pass(&conn, false).unwrap();
        assert_eq!(started(&conn), None, "off");
        conn.execute(mid_pass, []).unwrap();
        conn.execute("UPDATE books SET map_version = 0 WHERE id = ?1", [ids[0]])
            .unwrap();
        assert_eq!(mark_outdated(&mut conn).unwrap(), 1);
        assert_eq!(started(&conn), None, "updated");
    }

    /// #149: a run links to its book only while that book is still there: an id given to
    /// a new book doesn't open it.
    #[test]
    fn a_run_links_only_to_its_own_book() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let ids = replace_library(&mut conn, &[test_book("a", &[], &[])]).unwrap();
        record_run(&conn, ids[0], None, false).unwrap();
        let link = |conn: &Connection| recent_runs(conn).unwrap()[0].id.clone();
        assert_eq!(link(&conn), Some(ids[0].to_string()));
        conn.execute("UPDATE books SET title = 'B'", []).unwrap();
        assert_eq!(link(&conn), None, "another book");
        replace_library(&mut conn, &[]).unwrap();
        assert_eq!(link(&conn), None, "gone");
    }

    /// #149: the runs kept are the latest `RECENT_RUNS`, newest first.
    #[test]
    fn recent_runs_keep_the_latest() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let ids = replace_library(&mut conn, &[test_book("a", &[], &[])]).unwrap();
        for n in 0..RECENT_RUNS + 2 {
            record_run(&conn, ids[0], Some(&n.to_string()), false).unwrap();
        }
        let recent = recent_runs(&conn).unwrap();
        assert_eq!(recent.len() as i64, RECENT_RUNS);
        assert_eq!(recent[0].error.as_deref(), Some("51"));
        assert_eq!(recent.last().unwrap().error.as_deref(), Some("2"));
        assert_eq!(
            (recent[0].kind, recent[0].outcome),
            (JobKind::FirstPass, RunOutcome::Failed)
        );
    }

    #[test]
    fn upserts_deletes_and_queues() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let mut unsure = test_book("u", &["/u.epub"], &["/u.m4b"]);
        unsure.matched.state = MatchState::NeedsReview;
        replace_library(
            &mut conn,
            &[
                test_book("a", &["/a.epub"], &["/a1.mp3", "/a2.mp3"]),
                test_book("b", &["/b.epub"], &[]),
                unsure,
            ],
        )
        .unwrap();
        // Awaiting review: both formats, but not processed.
        assert_eq!(
            summary(&conn),
            [
                ("A".into(), LibraryStatus::Queued),
                ("U".into(), LibraryStatus::Imported),
                ("B".into(), LibraryStatus::EbookOnly),
            ]
        );
        let u = id_of(&conn, "/u.epub");
        assert!(matches!(requeue(&mut conn, u).unwrap(), Requeue::NotPaired));
        assert_eq!(
            matched(&conn, u).unwrap().unwrap().state,
            MatchState::NeedsReview
        );
        let mut a = test_book("a", &["/a.epub"], &[]);
        a.title = "A renamed".into();
        a.author_sort = Some("Le Guin, Ursula K.".into());
        a.description = Some("About A.".into());
        (a.series, a.series_number) = (Some("Earthsea".into()), Some("1".into()));
        let mut c = test_book("c", &[], &["/c.m4b"]);
        c.author_sort = Some("Folger Shakespeare Library".into());
        c.description = Some("About C.".into());
        c.narrator = Some("Ray Porter".into());
        replace_library(&mut conn, &[a, c]).unwrap();
        // Updated (A) and inserted (C) books both keep them.
        let read: Vec<_> = library(&conn, FIRST_ADMIN)
            .unwrap()
            .into_iter()
            .map(|b| (b.series, b.series_number, b.narrator))
            .collect();
        assert_eq!(
            read,
            [
                (Some("Earthsea".into()), Some("1".into()), None),
                (None, None, Some("Ray Porter".into()))
            ]
        );
        assert_eq!(
            summary(&conn),
            [
                ("A renamed".into(), LibraryStatus::EbookOnly),
                ("C".into(), LibraryStatus::AudiobookOnly),
            ]
        );
        let sorts: Vec<_> = library(&conn, FIRST_ADMIN)
            .unwrap()
            .into_iter()
            .map(|b| b.author_sort)
            .collect();
        assert_eq!(
            sorts,
            [
                Some("Le Guin, Ursula K.".into()),
                Some("Folger Shakespeare Library".into())
            ]
        );
        let about = |key| {
            book(&conn, FIRST_ADMIN, id_of(&conn, key))
                .unwrap()
                .unwrap()
                .description
        };
        // An update (a was stored before) and an insert.
        assert_eq!(about("/a.epub").as_deref(), Some("About A."));
        assert_eq!(about("/c.m4b").as_deref(), Some("About C."));
        let files: i64 = conn
            .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(files, 2);
    }

    #[test]
    fn ids_are_stable_and_results_survive_rescans() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        // The ebook arrives first.
        replace_library(&mut conn, &[test_book("u", &["/u.epub"], &[])]).unwrap();
        let id = id_of(&conn, "/u.epub");
        // Its audiobook arrives and pairs with it: same book.
        let both = test_book("u", &["/u.epub"], &["/u.mp3"]);
        replace_library(&mut conn, std::slice::from_ref(&both)).unwrap();
        assert_eq!(id_of(&conn, "/u.mp3"), id);
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Queued);

        // Processing finishes; a rescan with the same files keeps the result.
        assert_eq!(plan(&mut conn, 0), id);
        conn.execute(
            "UPDATE books SET process = 'ready', map = '{}', sync = 90",
            [],
        )
        .unwrap();
        replace_library(&mut conn, std::slice::from_ref(&both)).unwrap();
        let b = library(&conn, FIRST_ADMIN).unwrap().remove(0);
        assert_eq!(
            (b.id, b.status, b.sync),
            (id.0.to_string(), LibraryStatus::Ready, 90)
        );
        assert_eq!(map(&conn, id).unwrap(), Some(Some("{}".into())));
        assert_eq!(
            book(&conn, FIRST_ADMIN, id).unwrap().unwrap().jobs.queued,
            1
        );

        // A second copy appears and the book needs review, but the files in use are the
        // same: it stays ready with its map, and stays so once the review is settled.
        let mut dup = both.clone();
        dup.keys.push("/copy.mp3".into());
        dup.matched.state = MatchState::NeedsReview;
        for b in [&dup, &both] {
            replace_library(&mut conn, std::slice::from_ref(b)).unwrap();
            assert_eq!(summary(&conn)[0].1, LibraryStatus::Ready);
            assert_eq!(map(&conn, id).unwrap(), Some(Some("{}".into())));
        }

        // The audiobook is re-encoded (new size): same book, processed again.
        let mut changed = test_book("u", &["/u.epub"], &["/u.mp3"]);
        changed.audiobook[0].size = 2;
        replace_library(&mut conn, &[changed]).unwrap();
        assert_eq!(summary(&conn)[0].1, LibraryStatus::Queued);
        assert_eq!(map(&conn, id).unwrap(), Some(None));
        assert_eq!(book(&conn, FIRST_ADMIN, id).unwrap().unwrap().round, None);

        // Split: the ebook (first) keeps the id; the audiobook becomes a new book.
        let (e, a) = (
            test_book("u", &["/u.epub"], &[]),
            test_book("v", &[], &["/u.mp3"]),
        );
        conn.execute("UPDATE books SET added_at = 100", []).unwrap();
        replace_library(&mut conn, &[e, a]).unwrap();
        assert_eq!(id_of(&conn, "/u.epub"), id);
        assert_ne!(id_of(&conn, "/u.mp3"), id);
        // Both halves were added when the book was, not at the split.
        let added: Vec<_> = library(&conn, FIRST_ADMIN)
            .unwrap()
            .iter()
            .map(|b| b.added_at)
            .collect();
        assert_eq!(added, [100, 100]);
    }

    #[test]
    fn a_book_keeps_when_it_was_added_across_rescans_and_pairing() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book("e", &["/p.epub"], &[]),
                test_book("a", &[], &["/p.m4b"]),
            ],
        )
        .unwrap();
        let added = |conn: &Connection| {
            library(conn, FIRST_ADMIN)
                .unwrap()
                .iter()
                .map(|b| b.added_at)
                .collect::<Vec<_>>()
        };
        assert!(added(&conn).iter().all(|&at| at > 0));
        // The audiobook (the book that merges away) was found first.
        conn.execute_batch(
            "UPDATE books SET added_at = 200 WHERE title = 'E';
             UPDATE books SET added_at = 100 WHERE title = 'A';",
        )
        .unwrap();
        let both = test_book("p", &["/p.epub"], &["/p.m4b"]);
        for _ in 0..2 {
            replace_library(&mut conn, std::slice::from_ref(&both)).unwrap();
            assert_eq!(added(&conn), [100]);
        }
    }

    #[test]
    fn pairing_two_books_keeps_the_newer_position() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book("e", &["/p.epub"], &[]),
                test_book("a", &[], &["/p.m4b"]),
            ],
        )
        .unwrap();
        let (e, a) = (id_of(&conn, "/p.epub"), id_of(&conn, "/p.m4b"));
        let at = |block: &str, mode, updated_at| Position {
            block_id: block.into(),
            ms: 5,
            mode,
            updated_at,
            place: None,
            rate: None,
            paused_at: None,
        };
        save_position(&conn, FIRST_ADMIN, e, &at("b1", Mode::Read, 1), None).unwrap();
        // Listened to later: the audiobook's position is the one to keep, with how far
        // through the text it is.
        save_position(&conn, FIRST_ADMIN, a, &at("b9", Mode::Listen, 2), Some(30)).unwrap();
        // Another reader read the ebook, then listened further: theirs moves too.
        let other = test_user(&conn, "other");
        save_position(&conn, other, e, &at("b2", Mode::Read, 1), Some(10)).unwrap();
        save_position(&conn, other, a, &at("b7", Mode::Listen, 3), Some(70)).unwrap();
        // A third only listened: theirs moves over, speed, pause and all.
        let third = test_user(&conn, "third");
        let fast = Position {
            rate: Some(2.0),
            paused_at: Some(4),
            ..at("b3", Mode::Listen, 4)
        };
        save_position(&conn, third, a, &fast, None).unwrap();
        // A fourth listened at 2×, then read the ebook later: the newer reading position is
        // kept, with the speed they listen at.
        let fourth = test_user(&conn, "fourth");
        save_position(&conn, fourth, a, &fast, None).unwrap();
        save_position(&conn, fourth, e, &at("b4", Mode::Read, 5), None).unwrap();
        replace_library(&mut conn, &[test_book("p", &["/p.epub"], &["/p.m4b"])]).unwrap();
        let id = id_of(&conn, "/p.m4b");
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap().len(), 1);
        assert_eq!(
            position(&conn, FIRST_ADMIN, id).unwrap(),
            Some(Some(at("b9", Mode::Listen, 2)))
        );
        assert_eq!(
            position(&conn, other, id).unwrap(),
            Some(Some(at("b7", Mode::Listen, 3)))
        );
        assert_eq!(position(&conn, third, id).unwrap(), Some(Some(fast)));
        let read = Position {
            rate: Some(2.0),
            ..at("b4", Mode::Read, 5)
        };
        assert_eq!(position(&conn, fourth, id).unwrap(), Some(Some(read)));
        // No audio probed yet: progress is the carried text position, each reader's own.
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap()[0].progress, 30);
        assert_eq!(library(&conn, other).unwrap()[0].progress, 70);
    }

    fn mark(conn: &Connection, user: i64, id: BookId, block: &str, ms: Option<u32>) -> Bookmark {
        let b = NewBookmark {
            block_id: block.into(),
            ms,
            note: None,
        };
        create_bookmark(conn, user, id, &b, 0).unwrap().unwrap()
    }

    fn marks(conn: &Connection, user: i64, id: BookId) -> Vec<(String, Option<u32>)> {
        bookmarks(conn, user, id)
            .unwrap()
            .unwrap()
            .into_iter()
            .map(|b| (b.block_id, b.ms))
            .collect()
    }

    #[test]
    fn bookmarks_move_with_the_book_when_paired_and_go_with_their_reader() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book("e", &["/p.epub"], &[]),
                test_book("a", &[], &["/p.m4b"]),
            ],
        )
        .unwrap();
        let (e, a) = (id_of(&conn, "/p.epub"), id_of(&conn, "/p.m4b"));
        let other = test_user(&conn, "other");
        mark(&conn, FIRST_ADMIN, e, "b1", None);
        mark(&conn, FIRST_ADMIN, a, "", Some(9000));
        mark(&conn, other, a, "", Some(1000));
        // A rescan with changed files keeps them.
        let mut changed = test_book("a", &[], &["/p.m4b"]);
        changed.audiobook[0].size = 2;
        replace_library(&mut conn, &[test_book("e", &["/p.epub"], &[]), changed]).unwrap();
        assert_eq!(marks(&conn, FIRST_ADMIN, a), [("".into(), Some(9000))]);

        replace_library(&mut conn, &[test_book("p", &["/p.epub"], &["/p.m4b"])]).unwrap();
        let id = id_of(&conn, "/p.m4b");
        assert_eq!(
            marks(&conn, FIRST_ADMIN, id),
            [("b1".into(), None), ("".into(), Some(9000))]
        );
        assert_eq!(marks(&conn, other, id), [("".into(), Some(1000))]);
        assert!(delete_user(&conn, other).unwrap());
        let left: i64 = conn
            .query_row("SELECT count(*) FROM bookmarks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 2);
    }

    #[test]
    fn finished_is_each_readers_own_and_a_log_the_marks_add_to() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book("e", &["/p.epub"], &[]),
                test_book("a", &[], &["/p.m4b"]),
            ],
        )
        .unwrap();
        let (e, a) = (id_of(&conn, "/p.epub"), id_of(&conn, "/p.m4b"));
        let other = test_user(&conn, "other");
        let state = |conn: &Connection, user: i64, id: BookId| {
            let b = library(conn, user)
                .unwrap()
                .into_iter()
                .find(|b| b.id == id.to_string())
                .unwrap();
            (b.finished_at.is_some(), b.times_finished)
        };
        let p = Position {
            block_id: "b9".into(),
            ms: 5,
            mode: Mode::Listen,
            updated_at: 1,
            place: None,
            rate: Some(1.5),
            paused_at: None,
        };
        save_position(&conn, FIRST_ADMIN, e, &p, None).unwrap();

        // Finished once, however often it's marked; another reader's book isn't.
        assert!(finish(&conn, FIRST_ADMIN, e).unwrap());
        finish(&conn, FIRST_ADMIN, e).unwrap();
        assert_eq!(state(&conn, FIRST_ADMIN, e), (true, 1));
        assert_eq!(state(&conn, other, e), (false, 0));
        assert!(!finish(&conn, FIRST_ADMIN, BookId(99)).unwrap());
        // Not finished: a mistake, so it isn't counted, and the place is where it was.
        assert!(unfinish(&conn, FIRST_ADMIN, e, false).unwrap());
        unfinish(&conn, FIRST_ADMIN, e, false).unwrap();
        assert_eq!(state(&conn, FIRST_ADMIN, e), (false, 0));
        assert_eq!(
            position(&conn, FIRST_ADMIN, e).unwrap(),
            Some(Some(p.clone()))
        );
        // Finished, then read again from the start: that finish counts, and so does the next.
        finish(&conn, FIRST_ADMIN, e).unwrap();
        assert!(unfinish(&conn, FIRST_ADMIN, e, true).unwrap());
        assert_eq!(state(&conn, FIRST_ADMIN, e), (false, 1));
        finish(&conn, FIRST_ADMIN, e).unwrap();
        assert_eq!(state(&conn, FIRST_ADMIN, e), (true, 2));

        // Not started: unopened and not finished, the old place kept in the log, the speed
        // still the book's.
        assert!(not_started(&mut conn, FIRST_ADMIN, e).unwrap());
        assert_eq!(state(&conn, FIRST_ADMIN, e), (false, 2));
        assert_eq!(position(&conn, FIRST_ADMIN, e).unwrap(), Some(None));
        let kept: String = conn
            .query_row(
                "SELECT json_extract(place, '$.blockId') FROM reading_events
                 WHERE kind = 'restarted'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, "b9");
        let detail = book(&conn, FIRST_ADMIN, e).unwrap().unwrap();
        assert_eq!((detail.book.opened_at, detail.rate), (None, Some(1.5)));
        assert!(!not_started(&mut conn, FIRST_ADMIN, BookId(99)).unwrap());

        // Paired, the book keeps the ebook's id and both books' marks: the latest decides.
        finish(&conn, other, e).unwrap();
        finish(&conn, other, a).unwrap();
        finish(&conn, FIRST_ADMIN, a).unwrap();
        replace_library(&mut conn, &[test_book("p", &["/p.epub"], &["/p.m4b"])]).unwrap();
        let id = id_of(&conn, "/p.m4b");
        assert_eq!(id, e);
        assert_eq!(state(&conn, FIRST_ADMIN, id), (true, 3));
        assert_eq!(state(&conn, other, id), (true, 2));
        // Gone with the reader.
        assert!(delete_user(&conn, other).unwrap());
        let left: i64 = conn
            .query_row("SELECT count(*) FROM reading_events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 7);
    }

    #[test]
    fn a_bookmark_belongs_to_its_book_and_goes_with_it() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book("a", &["/a.epub"], &[]),
                test_book("b", &["/b.epub"], &[]),
            ],
        )
        .unwrap();
        let (a, b) = (id_of(&conn, "/a.epub"), id_of(&conn, "/b.epub"));
        let m: i64 = mark(&conn, FIRST_ADMIN, a, "b1", None).id.parse().unwrap();
        // Under another book's URL, it isn't there.
        assert_eq!(
            set_bookmark_note(&conn, FIRST_ADMIN, b, m, Some("x")).unwrap(),
            None
        );
        assert!(!delete_bookmark(&conn, FIRST_ADMIN, b, m).unwrap());
        assert_eq!(marks(&conn, FIRST_ADMIN, a), [("b1".into(), None)]);
        // A rescan without the book takes its bookmarks with it.
        replace_library(&mut conn, &[test_book("b", &["/b.epub"], &[])]).unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM bookmarks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn library_books_carry_the_last_mode_when_they_were_opened_and_text_progress() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(
            &mut conn,
            &[
                test_book("a", &["/a.epub"], &[]),
                test_book("b", &["/b.epub"], &[]),
            ],
        )
        .unwrap();
        let p = Position {
            block_id: "b1".into(),
            ms: 5,
            mode: Mode::Listen,
            updated_at: 42,
            place: None,
            rate: Some(1.2),
            paused_at: None,
        };
        // An ebook alone: progress is how far through the text, with no audio to time it. A
        // later save that doesn't know (the text wasn't parsed) keeps it; one from a client
        // that doesn't send the speed keeps that.
        save_position(&conn, FIRST_ADMIN, id_of(&conn, "/b.epub"), &p, Some(40)).unwrap();
        let later = Position {
            updated_at: 43,
            rate: None,
            paused_at: None,
            ..p.clone()
        };
        save_position(&conn, FIRST_ADMIN, id_of(&conn, "/b.epub"), &later, None).unwrap();
        let kept = position(&conn, FIRST_ADMIN, id_of(&conn, "/b.epub")).unwrap();
        assert_eq!(kept.flatten().and_then(|p| p.rate), Some(1.2));
        let opened: Vec<_> = library(&conn, FIRST_ADMIN)
            .unwrap()
            .into_iter()
            .map(|b| (b.title, b.mode, b.opened_at, b.progress))
            .collect();
        assert_eq!(
            opened,
            [
                ("A".into(), None, None, 0),
                ("B".into(), Some(Mode::Listen), Some(43), 40)
            ]
        );
    }

    #[test]
    fn authors_read_first_name_first() {
        for (stored, shown) in [
            ("Forsyth, Mark", "Mark Forsyth"),
            ("Mark Forsyth", "Mark Forsyth"),
            // Two authors, not a surname and a first name.
            ("Stephen Fry, David Mitchell", "Stephen Fry, David Mitchell"),
            (
                "Fry, Stephen, Mitchell, David",
                "Fry, Stephen, Mitchell, David",
            ),
            ("Plato,", "Plato,"),
            ("Le Guin, Ursula K.", "Ursula K. Le Guin"),
            ("Tolkien, J. R. R.", "J. R. R. Tolkien"),
            ("King, Stephen, Jr.", "Stephen King Jr."),
            ("Marvel, Inc.", "Marvel, Inc."),
            ("Penguin, Books", "Penguin, Books"),
            (
                "Pratchett, Terry & Gaiman, Neil",
                "Terry Pratchett & Neil Gaiman",
            ),
        ] {
            assert_eq!(display_author(stored.into()), shown);
        }
    }

    #[test]
    fn decisions_round_trip_in_order() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let ds = [
            Decision::Split {
                a: "/a".into(),
                b: "/b".into(),
            },
            Decision::Keep {
                keep: "/c".into(),
                over: vec!["/d".into()],
            },
        ];
        // Two actions, the first of two decisions.
        let actions = [
            Action {
                kind: ReviewAction::Join,
                decisions: ds.to_vec(),
            },
            Action {
                kind: ReviewAction::Split,
                decisions: ds[..1].to_vec(),
            },
        ];
        save_decisions(&mut conn, &actions).unwrap();
        assert_eq!(decisions(&conn).unwrap(), actions);
        save_decisions(&mut conn, &actions[1..]).unwrap();
        assert_eq!(decisions(&conn).unwrap(), actions[1..]);
    }

    /// A planned book with three chunks; its first job leased and failed to start twice, and
    /// leased a third time, its last attempt.
    fn setup_failed_twice(conn: &mut Connection) -> Lease {
        replace_library(conn, &[test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let c = claim_book(conn, 0, 10).unwrap().unwrap();
        save_plan(conn, &c, &spec(), &[0, 1000, 2000], 1000).unwrap();
        for attempt in 1..=2 {
            let l = lease_job(conn, 0, 10).unwrap().unwrap();
            assert_eq!(l.attempts, attempt);
            setup_failed(conn, &l, "offline").unwrap();
            let detail = book(conn, FIRST_ADMIN, c.id).unwrap().unwrap();
            assert_eq!(
                (detail.book.status, detail.error),
                (LibraryStatus::Processing, None),
                "not stopped before its last attempt"
            );
        }
        let l = lease_job(conn, 0, 10).unwrap().unwrap();
        assert_eq!(
            (l.job.at_ms, l.attempts),
            (0, MAX_ATTEMPTS),
            "the same job again"
        );
        l
    }

    #[test]
    fn a_setup_failure_that_passes_leaves_the_book_processing() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let l = setup_failed_twice(&mut conn);
        finish_job(&conn, l.id, Ok(None)).unwrap();
        let detail = book(&conn, FIRST_ADMIN, l.book_id).unwrap().unwrap();
        assert_eq!(detail.book.status, LibraryStatus::Processing);
        assert_eq!((detail.jobs.done, detail.jobs.queued), (1, 2));
    }

    #[test]
    fn a_setup_failure_that_lasts_stops_the_book_once() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let l = setup_failed_twice(&mut conn);
        setup_failed(&mut conn, &l, "downloading into /hf/hub: Permission denied").unwrap();
        // The other chunks aren't tried, and a late error doesn't queue the job again.
        finish_job(&conn, l.id, Err("Permission denied".into())).unwrap();
        assert!(lease_job(&conn, 1, 10).unwrap().is_none());
        assert!(claim_book(&conn, 1, 10).unwrap().is_none());
        let detail = book(&conn, FIRST_ADMIN, l.book_id).unwrap().unwrap();
        assert_eq!(detail.book.status, LibraryStatus::NeedsAttention);
        assert_eq!(
            detail.error.as_deref(),
            Some("downloading into /hf/hub: Permission denied")
        );
        assert_eq!(detail.jobs.failed, 3);
        // Sync again.
        assert!(matches!(
            requeue(&mut conn, l.book_id).unwrap(),
            Requeue::Queued
        ));
        let detail = book(&conn, FIRST_ADMIN, l.book_id).unwrap().unwrap();
        assert_eq!(
            (detail.book.status, detail.error),
            (LibraryStatus::Queued, None)
        );
    }

    #[test]
    fn a_setup_failure_after_a_restart_leaves_the_new_run() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let l = setup_failed_twice(&mut conn);
        // Sync again while the last attempt is still downloading.
        assert!(matches!(
            requeue(&mut conn, l.book_id).unwrap(),
            Requeue::Queued
        ));
        setup_failed(&mut conn, &l, "offline").unwrap();
        let detail = book(&conn, FIRST_ADMIN, l.book_id).unwrap().unwrap();
        assert_eq!(
            (detail.book.status, detail.error),
            (LibraryStatus::Queued, None)
        );
    }

    #[test]
    fn expired_leases_are_retried_then_failed() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(&mut conn, &[test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let id = plan(&mut conn, 0);
        assert!(
            claim_book(&conn, 0, 10).unwrap().is_none(),
            "round still running"
        );

        let l = lease_job(&conn, 0, 10).unwrap().unwrap();
        assert_eq!((l.book_id, l.job.at_ms, l.job.book), (id, 1000, spec()));
        assert!(lease_job(&conn, 5, 10).unwrap().is_none(), "still leased");
        // The worker hung: the lease runs out and another worker gets the job.
        assert_eq!(lease_job(&conn, 11, 10).unwrap().unwrap().id, l.id);
        finish_job(&conn, l.id, Err("ffmpeg failed".into())).unwrap();
        assert_eq!(lease_job(&conn, 12, 10).unwrap().unwrap().id, l.id);
        // Third attempt expires too: given up.
        assert!(lease_job(&conn, 100, 10).unwrap().is_none());
        let detail = book(&conn, FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!(
            (detail.jobs, detail.round, detail.error.as_deref()),
            (
                JobCounts {
                    failed: 1,
                    ..JobCounts::default()
                },
                Some(0),
                None
            )
        );

        // The round is over (failed jobs count as done): the book is ready to resolve.
        let c = claim_book(&conn, 100, 10).unwrap().unwrap();
        // Its only chunk failed: the round transcribed nothing.
        assert!(matches!(
            c.work,
            Work::Resolve { spec: ref s, progress, update: None }
                if *s == spec() && progress == Progress::default()
        ));
        save_round(
            &mut conn,
            &c,
            &empty_map(),
            2,
            &Outcome::More(vec![5]),
            10_000,
        )
        .unwrap();
        assert_eq!(sampled(&conn, id), [(1000, None), (5, None)]);
        assert_eq!(
            book(&conn, FIRST_ADMIN, id).unwrap().unwrap().round,
            Some(1)
        );
        // The next round's resolve knows how refinement went; its chunk was transcribed
        // (as silence).
        let l = lease_job(&conn, 101, 10).unwrap().unwrap();
        finish_job(&conn, l.id, Ok(None)).unwrap();
        let c = claim_book(&conn, 101, 10).unwrap().unwrap();
        let progress = Progress {
            anchors: Some(0),
            stalled: 2,
        };
        assert!(matches!(c.work, Work::Resolve { progress: p, .. } if p == progress));
        // A round whose chunks all failed has nothing to compare: it can't count as one
        // that found nothing.
        save_round(
            &mut conn,
            &c,
            &empty_map(),
            2,
            &Outcome::More(vec![7]),
            10_000,
        )
        .unwrap();
        for now in 102..105 {
            let l = lease_job(&conn, now, 10).unwrap().unwrap();
            finish_job(&conn, l.id, Err("share down".into())).unwrap();
        }
        let c = claim_book(&conn, 105, 10).unwrap().unwrap();
        let progress = Progress {
            anchors: None,
            stalled: 2,
        };
        assert!(matches!(c.work, Work::Resolve { progress: p, .. } if p == progress));
    }

    #[test]
    fn a_job_stopped_by_a_shutdown_is_redone_at_the_next_start_without_using_an_attempt() {
        let path = temp_db("shutdown");
        let mut conn = open(&path).unwrap();
        replace_library(&mut conn, &[test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let c = claim_book(&conn, 0, 10).unwrap().unwrap();
        save_plan(&mut conn, &c, &spec(), &[1000, 2000, 3000], 10_000).unwrap();
        let done = lease_job(&conn, 0, 10).unwrap().unwrap();
        finish_job(&conn, done.id, Ok(None)).unwrap();
        let stopped = lease_job(&conn, 0, 10).unwrap().unwrap();
        // Its worker hung: the lease ran out before the shutdown.
        let hung = lease_job(&conn, 0, 1).unwrap().unwrap();
        release_leases(&conn, Some(5)).unwrap();
        // The worker's late result is dropped: the job is queued again.
        finish_job(&conn, stopped.id, Err("cut off".into())).unwrap();
        conn.close().unwrap();

        let conn = open(&path).unwrap();
        let again = lease_job(&conn, 1, 10).unwrap().unwrap();
        assert_eq!((again.id, again.attempts), (stopped.id, 1));
        finish_job(&conn, again.id, Ok(None)).unwrap();
        let hung_again = lease_job(&conn, 1, 10).unwrap().unwrap();
        assert_eq!((hung_again.id, hung_again.attempts), (hung.id, 2));
        finish_job(&conn, hung_again.id, Ok(None)).unwrap();
        assert_eq!(
            sampled(&conn, again.book_id),
            [(1000, None), (2000, None), (3000, None)]
        );
        let detail = book(&conn, FIRST_ADMIN, again.book_id).unwrap().unwrap();
        assert_eq!((detail.jobs.failed, detail.error), (0, None));
        drop(conn);
        remove_db(&path);
    }

    #[test]
    fn a_free_worker_starts_the_next_book() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let books = [
            test_book("a", &["/a.epub"], &["/a.mp3"]),
            test_book("b", &["/b.epub"], &["/b.mp3"]),
        ];
        replace_library(&mut conn, &books).unwrap();
        let a = plan(&mut conn, 0);
        // While a has a job to run, b waits.
        assert!(claim_book(&conn, 0, 10).unwrap().is_none());
        // a's only job is running: a worker with nothing to run plans b.
        lease_job(&conn, 0, 10).unwrap().unwrap();
        let c = claim_book(&conn, 0, 10).unwrap().expect("b");
        assert!(c.id != a && matches!(c.work, Work::Plan { .. }));
    }

    #[test]
    fn a_requeued_book_waits_for_the_book_in_progress() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        let books = [
            test_book("a", &["/a.epub"], &["/a.mp3"]),
            test_book("b", &["/b.epub"], &["/b.mp3"]),
        ];
        replace_library(&mut conn, &books).unwrap();
        let a = plan(&mut conn, 0);
        round(&mut conn, &Outcome::Ready);
        let b = plan(&mut conn, 0);
        let l = lease_job(&conn, 0, 10).unwrap().unwrap();
        finish_job(&conn, l.id, Ok(None)).unwrap();
        // Sync again on a, whose id is lower, while b's round ends.
        assert!(matches!(requeue(&mut conn, a).unwrap(), Requeue::Queued));
        let c = claim_book(&conn, 0, 10).unwrap().unwrap();
        assert!(c.id == b && matches!(c.work, Work::Resolve { .. }));
    }

    /// Sync again on a ready book: its map, sync %, audio chapters and place stay served
    /// through the new run, a server restart included, until the run is ready; a run that
    /// fails keeps them, and shows why.
    #[test]
    fn sync_again_keeps_the_sync_until_the_new_run_is_ready() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(&mut conn, &[test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let id = plan(&mut conn, 0);
        conn.execute(
            "UPDATE books SET process = 'ready', map = '{\"old\":1}', sync = 90,
               audio_chapters = '[{\"title\":\"One\",\"startMs\":0}]'",
            [],
        )
        .unwrap();
        let place = types::Place {
            chapter: Some("One".into()),
            chapter_left_ms: Some(9),
        };
        let at = Position {
            block_id: "b".into(),
            ms: 5,
            mode: Mode::Listen,
            updated_at: 7,
            place: Some(place),
            rate: None,
            paused_at: None,
        };
        save_position(&conn, FIRST_ADMIN, id, &at, None).unwrap();
        let served = |conn: &Connection| {
            let d = book(conn, FIRST_ADMIN, id).unwrap().unwrap();
            let map = map(conn, id).unwrap().unwrap().unwrap();
            let kept = (d.audio_chapters.len(), d.book.place.is_some());
            (d.book.status, map, d.book.sync, kept)
        };
        let old = |status| (status, r#"{"old":1}"#.to_string(), 90, (1, true));

        assert!(matches!(requeue(&mut conn, id).unwrap(), Requeue::Queued));
        assert_eq!(served(&conn), old(LibraryStatus::Queued));
        // The server restarts mid-run; the run's own rounds don't replace it either.
        release_leases(&conn, None).unwrap();
        plan(&mut conn, 0);
        round(&mut conn, &Outcome::More(vec![2000]));
        assert_eq!(served(&conn), old(LibraryStatus::Processing));
        // Ready: the new sync replaces it.
        round(&mut conn, &Outcome::Ready);
        let (status, map_now, sync, _) = served(&conn);
        assert_eq!(
            (status, map_now, sync),
            (LibraryStatus::Ready, to_json(&empty_map()).unwrap(), 0)
        );

        // Again, and this run fails: the sync it had stays, with the reason.
        conn.execute("UPDATE books SET map = '{\"old\":1}', sync = 90", [])
            .unwrap();
        requeue(&mut conn, id).unwrap();
        let c = claim_book(&conn, 0, 10).unwrap().unwrap();
        fail_book(&mut conn, &c, "no EPUB").unwrap();
        assert_eq!(served(&conn), old(LibraryStatus::NeedsAttention));
        let d = book(&conn, FIRST_ADMIN, id).unwrap().unwrap();
        assert_eq!(d.error.as_deref(), Some("no EPUB"));
        // Sync again after the failure still keeps that sync, not the failed run's.
        requeue(&mut conn, id).unwrap();
        assert_eq!(served(&conn), old(LibraryStatus::Queued));
        // The files change: what was kept no longer fits them, and goes.
        let mut changed = test_book("a", &["/a.epub"], &["/a.mp3"]);
        changed.audiobook[0].size = 2;
        replace_library(&mut conn, &[changed]).unwrap();
        assert_eq!(map(&conn, id).unwrap(), Some(None));
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap()[0].sync, 0);
    }

    /// A sync that never got to ready isn't kept: the new run's maps show round by round.
    #[test]
    fn sync_again_after_a_failed_first_run_shows_the_new_run() {
        let mut conn = open(Path::new(":memory:")).unwrap();
        replace_library(&mut conn, &[test_book("a", &["/a.epub"], &["/a.mp3"])]).unwrap();
        let id = plan(&mut conn, 0);
        round(&mut conn, &Outcome::NoMatch);
        assert_eq!(summary(&conn)[0].1, LibraryStatus::NeedsAttention);
        requeue(&mut conn, id).unwrap();
        assert_eq!(map(&conn, id).unwrap(), Some(None));
        plan(&mut conn, 0);
        round(&mut conn, &Outcome::More(vec![2000]));
        assert_eq!(
            map(&conn, id).unwrap(),
            Some(Some(to_json(&empty_map()).unwrap()))
        );
    }

    fn temp_db(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("earmark-{name}-{}.db", std::process::id()));
        remove_db(&path);
        path
    }

    #[test]
    fn v22_to_v23_keeps_sessions_and_gives_them_ids() {
        let path = temp_db("v22");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..20] {
                old.execute_batch(step).unwrap();
            }
            old.execute_batch(
                "UPDATE users SET username = 'ada' WHERE id = 1;
                 INSERT INTO sessions VALUES ('h', 1, 5, 5, NULL);
                 PRAGMA user_version = 22;",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let (user, _) = session_user(&conn, "h", 10, 100).unwrap().unwrap();
        assert_eq!(user.id, FIRST_ADMIN);
        let id: i64 = conn
            .query_row("SELECT id FROM sessions WHERE token_hash = 'h'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(id, 1);
        assert!(devices(&conn, FIRST_ADMIN, None).unwrap().is_empty());
        drop(conn);
        remove_db(&path);
    }

    #[test]
    fn v11_positions_become_the_first_admins() {
        let path = temp_db("v11");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..9] {
                old.execute_batch(step).unwrap();
            }
            old.execute_batch(
                "INSERT INTO books (id, title, author, files_sig) VALUES (1, 'T', 'A', '');
                 INSERT INTO positions VALUES (1, 'b', 5, 'read', 7, 40, NULL);
                 PRAGMA user_version = 11;",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let p = position(&conn, FIRST_ADMIN, BookId(1))
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!((p.block_id.as_str(), p.ms, p.updated_at), ("b", 5, 7));
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap()[0].progress, 40);
        // The placeholder admin, still without a name: the server is in setup.
        let admin: (Option<String>, String) = conn
            .query_row("SELECT username, role FROM users", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(admin, (None, "admin".into()));
        // Another reader sees the book unopened.
        let other = test_user(&conn, "other");
        assert_eq!(position(&conn, other, BookId(1)).unwrap(), Some(None));
        drop(conn);
        remove_db(&path);
    }

    /// v24: a ready book synced before the versions is searched again and its map
    /// rebuilt; its transcripts stand, and a book still processing is left alone.
    #[test]
    fn v23_to_v24_searches_ready_books_again() {
        let path = temp_db("v23");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..21] {
                old.execute_batch(step).unwrap();
            }
            old.execute_batch(
                "INSERT INTO books (id, title, author, files_sig, process, map)
                 VALUES (1, 'R', 'A', '', 'ready', '{}'), (2, 'P', 'A', '', 'processing', NULL);
                 PRAGMA user_version = 23;",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let levels: Vec<(String, Option<i64>)> = conn
            .prepare("SELECT process, update_level FROM books ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            levels,
            [
                ("ready".into(), Some(UPDATE_SEARCH)),
                ("processing".into(), None)
            ]
        );
        drop(conn);
        remove_db(&path);
    }

    /// v20: each decision stored before actions is an action of its own, of its kind.
    #[test]
    fn v19_to_v20_makes_each_decision_an_action() {
        let path = temp_db("v19");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..17] {
                old.execute_batch(step).unwrap();
            }
            old.execute_batch(
                r#"INSERT INTO decisions (decision) VALUES
                     ('{"kind":"split","a":"/a","b":"/b"}'),
                     ('{"kind":"keep","keep":"/k","over":["/o"]}');
                   PRAGMA user_version = 19;"#,
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let s = String::from;
        assert_eq!(
            decisions(&conn).unwrap(),
            [
                Action {
                    kind: ReviewAction::Split,
                    decisions: vec![Decision::Split {
                        a: s("/a"),
                        b: s("/b")
                    }]
                },
                Action {
                    kind: ReviewAction::Choose,
                    decisions: vec![Decision::Keep {
                        keep: s("/k"),
                        over: vec![s("/o")]
                    }]
                },
            ]
        );
        drop(conn);
        remove_db(&path);
    }

    #[test]
    fn v16_to_v18_keep_positions_and_bookmarks_date_books_and_restart_processing() {
        let path = temp_db("v16");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..14] {
                old.execute_batch(step).unwrap();
            }
            old.execute_batch(
                "INSERT INTO books (id, title, author, files_sig) VALUES (1, 'T', 'A', '');
                 INSERT INTO positions (user_id, book_id, block_id, ms, mode, updated_at)
                   VALUES (1, 1, 'b', 5, 'listen', 7);
                 INSERT INTO books (id, title, author, files_sig, process, spec, sync, map)
                   VALUES (2, 'P', 'A', '', 'processing', '{}', 40, '{}'),
                          (3, 'R', 'A', '', 'ready', '{}', 100, '{}');
                 INSERT INTO jobs (book_id, round, at_ms, len_ms, state, result)
                   VALUES (2, 1, 0, 1, 'done', '{}'), (3, 1, 0, 1, 'done', '{}');
                 PRAGMA user_version = 16;",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        // Processing: its chunk results are gone and it starts over. Ready: as it was.
        let book = |id: i64| -> (String, i64, bool, i64) {
            conn.query_row(
                "SELECT process, sync, map IS NULL,
                   (SELECT count(*) FROM jobs WHERE book_id = ?1)
                 FROM books WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        };
        assert_eq!(book(2), ("queued".into(), 0, true, 0));
        assert_eq!(book(3), ("ready".into(), 100, false, 1));
        let p = position(&conn, FIRST_ADMIN, BookId(1))
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!((p.block_id.as_str(), p.ms), ("b", 5));
        // Stored before books knew when they were added: added at the upgrade.
        assert!(library(&conn, FIRST_ADMIN).unwrap()[0].added_at > 0);
        assert_eq!(marks(&conn, FIRST_ADMIN, BookId(1)), []);
        mark(&conn, FIRST_ADMIN, BookId(1), "b", Some(5));
        assert_eq!(bookmarks(&conn, FIRST_ADMIN, BookId(9)).unwrap(), None);
        drop(conn);
        // Reopened, they're kept.
        let conn = open(&path).unwrap();
        assert_eq!(
            marks(&conn, FIRST_ADMIN, BookId(1)),
            [("b".into(), Some(5))]
        );
        drop(conn);
        remove_db(&path);
    }

    /// v21: positions at the end, by the audio or the text, count as finished once.
    #[test]
    fn v20_to_v21_marks_positions_at_the_end_finished() {
        let path = temp_db("v20");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..18] {
                old.execute_batch(step).unwrap();
            }
            old.execute_batch(
                r#"INSERT INTO books (id, title, author, files_sig, audio) VALUES
                     (1, 'A', 'A', '', '[{"path":"a","ms":50}]'),
                     (2, 'B', 'A', '', NULL),
                     (3, 'C', 'A', '', '[{"path":"a","ms":5}]');
                   INSERT INTO positions
                     (user_id, book_id, block_id, ms, mode, updated_at, text_pct)
                   VALUES (1, 1, 'b', 5, 'listen', 7, NULL), (1, 2, 'z', 0, 'read', 8, 100),
                          (1, 3, '', 5, 'listen', 9, NULL);
                   PRAGMA user_version = 20;"#,
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        // B was read to the end of its text, C listened to the end; A is a tenth in.
        let finished = |conn: &Connection| -> Vec<(String, u32)> {
            library(conn, FIRST_ADMIN)
                .unwrap()
                .into_iter()
                .filter(|b| b.finished_at.is_some())
                .map(|b| (b.id, b.times_finished))
                .collect()
        };
        assert_eq!(finished(&conn), [("2".into(), 1), ("3".into(), 1)]);
        finish(&conn, FIRST_ADMIN, BookId(1)).unwrap();
        drop(conn);
        // Reopened, the marks are kept.
        let conn = open(&path).unwrap();
        assert_eq!(finished(&conn).len(), 3);
        drop(conn);
        remove_db(&path);
    }

    fn remove_db(path: &Path) {
        for suffix in ["", "-wal", "-shm"] {
            std::fs::remove_file(format!("{}{suffix}", path.display())).ok();
        }
    }

    #[test]
    fn v2_migrates_and_positions_survive_rescans_and_reprocessing() {
        let path = temp_db("v2");
        {
            // A database as the v2 server left it: one planned book.
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            old.execute(
                "INSERT INTO books (id, title, author, files_sig, process, spec)
                 VALUES (1, 'U', 'A', ?1, 'ready', ?2)",
                params![
                    files_sig(&test_book("u", &["/u.epub"], &["/u.mp3"])),
                    to_json(&spec()).unwrap()
                ],
            )
            .unwrap();
            old.execute_batch(
                "INSERT INTO book_keys VALUES ('u', 1);
                 INSERT INTO files VALUES (1, 'ebook', '/u.epub', 1), (1, 'audiobook', '/u.mp3', 1);
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        }
        let mut conn = open(&path).unwrap();
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, VERSION);
        assert_eq!(summary(&conn), [("U".into(), LibraryStatus::Ready)]);
        let id = BookId(1);
        assert_eq!(position(&conn, FIRST_ADMIN, id).unwrap(), Some(None));
        assert_eq!(position(&conn, FIRST_ADMIN, BookId(9)).unwrap(), None);

        let at = |ms, updated_at| Position {
            block_id: "0:/p[1]:0-5".into(),
            ms,
            mode: Mode::Listen,
            updated_at,
            place: None,
            rate: None,
            paused_at: None,
        };
        assert!(save_position(&conn, FIRST_ADMIN, id, &at(30_000, 10), None).unwrap());
        assert!(!save_position(&conn, FIRST_ADMIN, BookId(9), &at(1, 10), None).unwrap());
        // An older position (another device, offline) doesn't replace a newer one.
        save_position(&conn, FIRST_ADMIN, id, &at(1_000, 5), None).unwrap();
        // 50%: v4 took the durations from the planned spec.
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap()[0].progress, 50);

        // A rescan with changed files restarts processing; requeue does too. Neither loses
        // it, and v6 kept the book's id by its files' paths.
        let mut changed = test_book("u", &["/u.epub"], &["/u.mp3"]);
        changed.audiobook[0].size = 2;
        replace_library(&mut conn, &[changed]).unwrap();
        assert!(matches!(requeue(&mut conn, id).unwrap(), Requeue::Queued));
        drop(conn);
        let conn = open(&path).unwrap();
        assert_eq!(
            position(&conn, FIRST_ADMIN, id).unwrap(),
            Some(Some(at(30_000, 10)))
        );
        // The restart drops the probed audio: no total to measure progress against.
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap()[0].progress, 0);
        drop(conn);

        // A newer schema than this build knows is refused, not clobbered.
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", VERSION + 1)
            .unwrap();
        assert!(open(&path).is_err());
        remove_db(&path);
    }

    #[test]
    fn v4_maps_without_guessed_bounds_are_reprocessed_and_positions_kept() {
        let path = temp_db("v4");
        {
            // Book 1's map predates `earlyMs`/`between`; book 2's has them.
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA_V2).unwrap();
            for step in &MIGRATIONS[..2] {
                old.execute_batch(step).unwrap();
            }
            let old_map =
                r#"{"blocks":[{"id":"b","state":"unresolved","startMs":null}],"anchors":[]}"#;
            let new_map = r#"{"blocks":[{"id":"b","state":"unresolved","startMs":null,"earlyMs":null,"between":null}],"anchors":[]}"#;
            for (id, map) in [(1, old_map), (2, new_map)] {
                old.execute(
                    "INSERT INTO books (id, title, author, files_sig, process, spec, sync, map, audio)
                     VALUES (?1, 'T', 'A', '', 'ready', ?2, 80, ?3, '[]')",
                    params![id, to_json(&spec()).unwrap(), map],
                )
                .unwrap();
            }
            old.execute_batch(
                "INSERT INTO jobs (book_id, round, at_ms, len_ms, state) VALUES (1, 0, 0, 1, 'done');
                 INSERT INTO positions VALUES (1, 'b', 5, 'read', 1);
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        let state = |id: i64| -> (Option<Process>, Option<String>, Option<String>, i64) {
            conn.query_row(
                "SELECT process, map, audio, (SELECT count(*) FROM jobs WHERE book_id = ?1)
                 FROM books WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap()
        };
        assert_eq!(
            state(1),
            (Some(Process::Queued), None, Some("[]".into()), 0)
        );
        assert_eq!(state(2).0, Some(Process::Ready));
        assert!(state(2).1.is_some());
        assert_eq!(
            position(&conn, FIRST_ADMIN, BookId(1))
                .unwrap()
                .unwrap()
                .unwrap()
                .ms,
            5
        );
        drop(conn);
        remove_db(&path);
    }

    #[test]
    fn old_schema_is_recreated() {
        let path = temp_db("old");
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
        assert!(library(&conn, FIRST_ADMIN).unwrap().is_empty());
        replace_library(&mut conn, &[test_book("hc", &["/a.epub"], &["/a.mp3"])]).unwrap();
        plan(&mut conn, 0);
        lease_job(&conn, 0, 600).unwrap().unwrap();
        // A round's resolve is claimed but never finished.
        conn.execute("UPDATE books SET lease_until = 600", [])
            .unwrap();
        drop(conn);
        // Reopening at the current version keeps the data, and the dead run's leases are
        // released at once, not after they expire.
        let conn = open(&path).unwrap();
        assert_eq!(library(&conn, FIRST_ADMIN).unwrap().len(), 1);
        assert!(lease_job(&conn, 1, 600).unwrap().is_some());
        let lease: Option<i64> = conn
            .query_row("SELECT lease_until FROM books", [], |r| r.get(0))
            .unwrap();
        assert_eq!(lease, None);
        drop(conn);
        remove_db(&path);
    }
}
