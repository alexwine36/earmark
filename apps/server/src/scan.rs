//! The library scan: walks `LIBRARY_DIRS`, reads the metadata of new and changed copies,
//! matches them into books (`library`) and stores them. Also the review endpoints, which
//! record the user's decisions and match again.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
};
use library::{Decision, File, Item, Meta};
use serde::Deserialize;
use types::{Format, Match};

use crate::{ApiError, Shared, db, internal, not_found, now};

/// NAS housekeeping folders (Synology, QNAP), skipped like hidden entries.
const HOUSEKEEPING: [&str; 5] = [
    "@eaDir",
    "#recycle",
    "#snapshot",
    "@Recycle",
    "@Recently-Snapshot",
];

fn skipped(name: &str) -> bool {
    name.starts_with('.') || HOUSEKEEPING.contains(&name)
}

/// Every file under `dir`, skipping hidden and NAS housekeeping entries and names that
/// aren't UTF-8. Linked files are followed, broken links skipped; linked folders aren't
/// followed, since one pointing up the tree would loop forever. Any other error fails the
/// scan, so an unreadable folder never drops its books.
fn walk(dir: &Path, out: &mut Vec<File>) -> Result<()> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("reading {}", dir.display()))?;
        let path = entry.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_none_or(skipped)
        {
            continue;
        }
        let meta = match std::fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            m => m.with_context(|| format!("reading {}", path.display()))?,
        };
        if meta.is_dir() {
            let linked = entry
                .file_type()
                .with_context(|| format!("reading {}", path.display()))?
                .is_symlink();
            if !linked {
                walk(&path, out)?;
            }
        } else if let Some(p) = path.to_str() {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
            out.push(File {
                path: p.into(),
                size: meta.len(),
                mtime,
            });
        }
    }
    Ok(())
}

/// The copy's OPF or tags; none (so matching goes by its names) if they can't be read.
fn read_meta(item: &Item) -> Meta {
    let path = Path::new(&item.files[0].path);
    let meta = match item.format {
        Format::Ebook => text::read_metadata(path).map(|m| Meta {
            title: m.title,
            authors: m.authors,
            identifiers: m.identifiers,
        }),
        Format::Audiobook => {
            audio::probe_tags(path).map(|t| Meta::from_tags(&t, item.files.len() > 1))
        }
    };
    meta.unwrap_or_else(|e| {
        eprintln!("scan: {}: {e:#}; going by its name", path.display());
        Meta::default()
    })
}

/// Walks the library folders and stores the books; returns how many. Only copies whose
/// first file is new, or changed size or modification time, are read again.
pub fn scan(state: &Shared, roots: &[PathBuf]) -> Result<usize> {
    let mut files = Vec::new();
    for root in roots {
        ensure!(
            root.is_dir(),
            "{} (in LIBRARY_DIRS) isn't a readable folder",
            root.display()
        );
        let found = files.len();
        walk(root, &mut files)?;
        // Books under a missing root are deleted, with their positions and decisions.
        ensure!(
            files.len() > found || !db::has_files_under(&state.db(), root)?,
            "{} (in LIBRARY_DIRS) is empty; keeping its books. Is the share mounted?",
            root.display()
        );
    }
    let prev: HashMap<String, Item> = state
        .items()
        .iter()
        .flatten()
        .map(|i| (i.key.clone(), i.clone()))
        .collect();
    let mut items = library::items(files);
    for item in &mut items {
        item.meta = match prev.get(&item.key) {
            Some(p) if p.files[0] == item.files[0] => p.meta.clone(),
            _ => read_meta(item),
        };
    }
    let mut guard = state.items();
    *guard = Some(items);
    rematch(state, guard.as_deref())
}

/// Matches the scanned copies into books with the user's decisions and stores them.
/// Decisions about copies that are gone are kept, so a share that drops out for one scan
/// loses no review work; the matcher ignores them. Before the first scan, does nothing.
/// Callers hold the `items` lock, which serializes the read-change-write of decisions.
fn rematch(state: &Shared, items: Option<&[Item]>) -> Result<usize> {
    let Some(items) = items else {
        return Ok(0);
    };
    let (decisions, in_use) = {
        let db = state.db();
        (db::decisions(&db)?, db::files_in_use(&db)?)
    };
    let books = library::match_books(items, &decisions, &in_use);
    db::replace_library(&mut state.db(), &books)?;
    Ok(books.len())
}

/// How long to wait before the next scan after `failures` failures in a row: the normal
/// interval after a success, else 30 s doubling up to it.
fn scan_delay(failures: u32, interval: Duration) -> Duration {
    match failures {
        0 => interval,
        n => Duration::from_secs(30)
            .saturating_mul(1u32.checked_shl(n - 1).unwrap_or(u32::MAX))
            .min(interval),
    }
}

/// Scans every `interval`, or at once when `POST /api/library/scan` asks.
pub async fn run(state: Shared, roots: Vec<PathBuf>, interval: Duration) {
    let mut failures = 0u32;
    loop {
        let (s, r) = (state.clone(), roots.clone());
        let result = tokio::task::spawn_blocking(move || scan(&s, &r))
            .await
            .map_err(anyhow::Error::from)
            .and_then(|r| r);
        {
            let mut status = state.scan.lock().expect("scan lock poisoned");
            status.last_scan_at = Some(now());
            match result {
                Ok(n) => {
                    eprintln!("scan: {n} books");
                    status.last_success_at = status.last_scan_at;
                    status.last_error = None;
                    failures = 0;
                }
                Err(e) => {
                    let e = format!("{e:#}");
                    eprintln!("scan failed: {e}");
                    status.last_error = Some(e);
                    failures = failures.saturating_add(1);
                }
            }
        }
        tokio::select! {
            () = tokio::time::sleep(scan_delay(failures, interval)) => {}
            () = state.trigger.notified() => {}
        }
    }
}

pub async fn trigger(State(s): State<Shared>) -> StatusCode {
    s.trigger.notify_one();
    StatusCode::ACCEPTED
}

fn match_of(s: &Shared, id: db::BookId) -> Result<Match, ApiError> {
    db::matched(&s.db(), id)
        .map_err(internal)?
        .ok_or_else(not_found)
}

fn conflict(why: &str) -> ApiError {
    (StatusCode::CONFLICT, why.into())
}

/// Stores `new` in place of older decisions about the same copies and matches again.
async fn record(s: Shared, new: Vec<Decision>) -> Result<StatusCode, ApiError> {
    tokio::task::spawn_blocking(move || {
        let items = s.items();
        let mut decisions = db::decisions(&s.db())?;
        decisions.retain(|old| !new.iter().any(|n| n.replaces(old)));
        decisions.extend(new);
        db::save_decisions(&mut s.db(), &decisions)?;
        rematch(&s, items.as_deref())
    })
    .await
    .map_err(internal)?
    .map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SourceKey {
    key: String,
}

#[derive(Deserialize)]
pub struct OtherBook {
    /// The other book's id, as `LibraryBook::id`.
    with: String,
}

/// Accepts the book as shown: its pairing and the copies it uses.
pub async fn confirm(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<StatusCode, ApiError> {
    let new = Decision::confirm(&match_of(&s, id)?);
    record(s, new).await
}

/// Takes a copy out of the book: `{"key": <a source's key>}`.
pub async fn split(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(c): Json<SourceKey>,
) -> Result<StatusCode, ApiError> {
    let d = Decision::split(&match_of(&s, id)?, &c.key)
        .ok_or_else(|| conflict("that copy isn't part of this book, or is all of it"))?;
    record(s, vec![d]).await
}

/// Uses one of the book's copies over its others: `{"key": <a source's key>}`.
pub async fn choose(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(c): Json<SourceKey>,
) -> Result<StatusCode, ApiError> {
    let d = Decision::choose(&match_of(&s, id)?, &c.key)
        .ok_or_else(|| conflict("that copy isn't one of several of this book"))?;
    record(s, vec![d]).await
}

/// Pairs a single-format book with one of the other format: `{"with": <its id>}`.
pub async fn pair(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(o): Json<OtherBook>,
) -> Result<StatusCode, ApiError> {
    let with = o
        .with
        .parse()
        .map(db::BookId)
        .map_err(|_| (StatusCode::BAD_REQUEST, "`with` must be a book id".into()))?;
    let d = Decision::pair(&match_of(&s, id)?, &match_of(&s, with)?)
        .ok_or_else(|| conflict("pairing needs an ebook-only and an audiobook-only book"))?;
    record(s, vec![d]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_hidden_and_housekeeping_entries_only() {
        for name in [".DS_Store", "@eaDir", "#recycle", "@Recently-Snapshot"] {
            assert!(skipped(name), "{name}");
        }
        for name in ["#Girlboss.epub", "@Large", "Book.epub"] {
            assert!(!skipped(name), "{name}");
        }
    }

    #[test]
    fn failed_scans_retry_sooner_backing_off_to_the_interval() {
        let secs = |failures| scan_delay(failures, Duration::from_secs(900)).as_secs();
        let schedule: Vec<u64> = (0..8).map(secs).collect();
        assert_eq!(schedule, [900, 30, 60, 120, 240, 480, 900, 900]);
        assert_eq!(secs(u32::MAX), 900);
        assert_eq!(scan_delay(1, Duration::from_secs(10)).as_secs(), 10);
    }
}
