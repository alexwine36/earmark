//! The library scan: walks `LIBRARY_DIRS`, reads the metadata of new and changed copies,
//! matches them into books (`library`) and stores them. Also the review endpoints, which
//! record the user's decisions and match again, and the list of decisions with their undo.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    os::unix::fs::MetadataExt,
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
use types::{Action, Format, Match, Review, ReviewAction};

use crate::{ApiError, Shared, covers, db, internal, not_found, now};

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

/// A file's device and inode: its hardlinks share them.
type Inode = (u64, u64);

/// Every file under `dir` with its [`Inode`] if it has hardlinks, skipping hidden and NAS housekeeping entries and names that
/// aren't UTF-8. Linked files are followed, broken links skipped; linked folders aren't
/// followed, since one pointing up the tree would loop forever. A folder below `dir` that
/// can't be read, or that holds an entry that can't, is logged and added to `unread`, whose
/// books the scan keeps as they were; `dir` itself failing to list is the error.
fn walk(
    dir: &Path,
    out: &mut Vec<(File, Option<Inode>)>,
    unread: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    fn skip(unread: &mut Vec<PathBuf>, path: PathBuf, e: &std::io::Error) {
        eprintln!(
            "scan: can't read {}: {e}; keeping its books",
            path.display()
        );
        unread.push(path);
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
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
            // Its folder is listed once: without search permission, none of its files read.
            Err(e) => {
                if !unread.iter().any(|u| u == dir) {
                    skip(unread, dir.into(), &e);
                }
                continue;
            }
            Ok(m) => m,
        };
        if meta.is_dir() {
            let walked = entry.file_type().and_then(|t| {
                if t.is_symlink() {
                    Ok(())
                } else {
                    walk(&path, out, unread)
                }
            });
            if let Err(e) = walked {
                skip(unread, path, &e);
            }
        } else if let Some(p) = path.to_str() {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
            out.push((
                File {
                    path: p.into(),
                    size: meta.len(),
                    mtime,
                    links: Vec::new(),
                },
                // Some network and FUSE file systems reuse inode numbers; only a file
                // with links is grouped.
                (meta.nlink() > 1).then(|| (meta.dev(), meta.ino())),
            ));
        }
    }
    Ok(())
}

/// One path per file: hardlinks (another downloader's copy) are one file, not two copies.
/// Keeps the path in use, else one in a folder in use (the other parts of a book in parts
/// stay together), else the first; the others are its `links`. Only paths with the same
/// extension are one: a link named otherwise (none, `.m4a` for `.m4b`) is read as another
/// kind of copy, or none.
///
/// shortcut: when the path kept goes and a link takes over, the files' paths change, so the
/// book is processed again; sign the files by inode if that turns out to be common.
fn one_path_each(found: Vec<(File, Option<Inode>)>, in_use: &HashSet<String>) -> Vec<File> {
    let dir = |p: &str| Path::new(p).parent().map(Path::to_path_buf);
    let used_dirs: HashSet<PathBuf> = in_use.iter().filter_map(|p| dir(p)).collect();
    let mut files = Vec::new();
    let mut linked: BTreeMap<(Inode, Option<String>), Vec<File>> = BTreeMap::new();
    for (f, inode) in found {
        match inode {
            Some(i) => {
                let ext = Path::new(&f.path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                linked.entry((i, ext)).or_default().push(f);
            }
            None => files.push(f),
        }
    }
    files.extend(linked.into_values().map(|mut paths| {
        paths.sort_by_cached_key(|f| {
            let used_dir = dir(&f.path).is_some_and(|d| used_dirs.contains(&d));
            (!in_use.contains(&f.path), !used_dir, f.path.clone())
        });
        let mut kept = paths.remove(0);
        kept.links = paths.into_iter().map(|f| f.path).collect();
        kept
    }));
    files
}

/// Adds to `files` the links stored last time, `known` as (link, path of its file), whose
/// paths are gone: the book keeps those keys, and decisions naming them still find the
/// file, after a downloader removes the path that was kept.
fn remember_links(files: &mut [File], known: Vec<(String, String)>) {
    let here: HashSet<String> = files
        .iter()
        .flat_map(|f| std::iter::once(&f.path).chain(&f.links))
        .cloned()
        .collect();
    for (a, b) in known {
        for (on, gone) in [(&a, &b), (&b, &a)] {
            if here.contains(gone) {
                continue;
            }
            if let Some(f) = files
                .iter_mut()
                .find(|f| f.path == *on || f.links.contains(on))
                && !f.links.contains(gone)
            {
                f.links.push(gone.clone());
            }
        }
    }
}

/// The copy's OPF or tags; none (so matching goes by its names) if they can't be read.
fn read_meta(item: &Item) -> Meta {
    let path = Path::new(&item.files[0].path);
    let meta = match item.format {
        Format::Ebook => text::read_metadata(path).map(|m| Meta {
            title: m.title,
            authors: m.authors,
            identifiers: m.identifiers,
            author_sort: m.author_sort,
            description: m.description,
            series: m.series,
            series_number: m.series_number,
            narrator: m.narrator,
        }),
        Format::Audiobook => {
            audio::probe_tags(path).map(|t| Meta::from_tags(&t, item.files.len() > 1))
        }
    };
    let mut meta = meta.unwrap_or_else(|e| {
        eprintln!("scan: {}: {e:#}; going by its name", path.display());
        Meta::default()
    });
    // Once here, so the book page doesn't parse HTML on every view.
    meta.description = meta.description.as_deref().and_then(text::plain_text);
    meta
}

/// Walks the library folders and stores the books; returns how many, and the paths it
/// couldn't read. Only copies whose first file is new, or changed size or modification
/// time, are read again. The copies last seen under an unreadable path are kept as they
/// were; before the first scan since the server started there are none, so a stored book
/// under one fails the scan instead.
pub fn scan(state: &Shared, roots: &[PathBuf]) -> Result<(usize, Vec<String>)> {
    let (mut files, mut unread) = (Vec::new(), Vec::new());
    for root in roots {
        ensure!(
            root.is_dir(),
            "{} (in LIBRARY_DIRS) isn't a readable folder",
            root.display()
        );
        let found = (files.len(), unread.len());
        walk(root, &mut files, &mut unread)
            .with_context(|| format!("reading {}", root.display()))?;
        // Books under a missing root are deleted, with their positions and decisions.
        ensure!(
            (files.len(), unread.len()) != found || !db::has_files_under(&state.db(), root)?,
            "{} (in LIBRARY_DIRS) is empty; keeping its books. Is the share mounted?",
            root.display()
        );
    }
    let prev: Option<HashMap<String, Item>> = state
        .items()
        .as_ref()
        .map(|items| items.iter().map(|i| (i.key.clone(), i.clone())).collect());
    let under_unread = |f: &File| unread.iter().any(|d| Path::new(&f.path).starts_with(d));
    let kept: Vec<Item> = match &prev {
        Some(prev) => prev
            .values()
            .filter(|i| i.files.iter().any(under_unread))
            .cloned()
            .collect(),
        // shortcut: after a restart nothing says which copies were under an unreadable path,
        // so the scan fails; rebuild them from the stored books if that keeps happening.
        None => {
            for d in &unread {
                ensure!(
                    !db::has_files_under(&state.db(), d)?,
                    "can't read {}; keeping its books",
                    d.display()
                );
            }
            Vec::new()
        }
    };
    let mut files = one_path_each(files, &db::files_in_use(&state.db())?);
    // A link of a carried copy's file is that file, not a second copy.
    files.retain(|f| {
        !kept
            .iter()
            .flat_map(|k| &k.files)
            .any(|k| k.links.contains(&f.path))
    });
    remember_links(&mut files, db::links(&state.db())?);
    let mut items = library::items(files);
    items.retain(|i| !kept.iter().any(|k| k.key == i.key));
    for item in &mut items {
        item.meta = match prev.as_ref().and_then(|p| p.get(&item.key)) {
            Some(p) if p.files[0] == item.files[0] => p.meta.clone(),
            _ => read_meta(item),
        };
    }
    items.extend(kept);
    items.sort_by(|a, b| a.key.cmp(&b.key));
    let books = {
        let mut guard = state.items();
        // Under the lock, like a review's read-change-write of decisions.
        let mut actions = db::decisions(&state.db())?;
        let folded = actions.iter_mut().fold(false, |f, a| {
            library::fold_decisions(&mut a.decisions, &items) | f
        });
        if folded {
            actions.retain(|a| !a.decisions.is_empty());
            db::save_decisions(&mut state.db(), &actions)?;
        }
        *guard = Some(items);
        rematch(state, guard.as_deref())?
    };
    // After matching, outside the lock: reviews don't wait on covers.
    covers::update(state);
    let unread = unread.iter().map(|d| d.display().to_string()).collect();
    Ok((books, unread))
}

/// Matches the scanned copies into books with the user's decisions and stores them (for
/// covers too, in `AppState::matched`); returns how many. Decisions about copies that are gone are kept, so a share
/// that drops out for one scan loses no review work; the matcher ignores them. Before the
/// first scan, does nothing. Callers hold the `items` lock, which serializes the
/// read-change-write of decisions.
fn rematch(state: &Shared, items: Option<&[Item]>) -> Result<usize> {
    let Some(items) = items else {
        return Ok(0);
    };
    let (decisions, in_use) = {
        let db = state.db();
        (
            Action::decisions(&db::decisions(&db)?),
            db::files_in_use(&db)?,
        )
    };
    let books = library::match_books(items, &decisions, &in_use);
    let ids = db::replace_library(&mut state.db(), &books)?;
    let n = books.len();
    state.set_matched(ids, books);
    Ok(n)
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
                Ok((n, unread)) => {
                    eprintln!("scan: {n} books");
                    status.last_success_at = status.last_scan_at;
                    status.last_error = None;
                    status.unreadable = unread;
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

pub async fn trigger(_: crate::auth::Admin, State(s): State<Shared>) -> StatusCode {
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

/// Takes a review action on book `id`: `decide` turns its current match into decisions,
/// which replace older ones about the same copies, and the library is matched again. All
/// under the `items` lock, after checking that the match is still the one the client
/// showed (`Review::seen`), so a scan in between can't turn the user's answer into one
/// about copies they never saw. Answers the id of the book that now holds this one's
/// files: merging keeps the lower of two ids, so it may not be `id`.
async fn review(
    s: Shared,
    id: db::BookId,
    r: Review,
    kind: ReviewAction,
    decide: impl FnOnce(&Shared, &Match, &Review, &[Decision]) -> Result<Vec<Decision>, ApiError>
    + Send
    + 'static,
) -> Result<Json<String>, ApiError> {
    tokio::task::spawn_blocking(move || {
        let items = s.items();
        let m = match_of(&s, id)?;
        if !m.sources.iter().map(|x| &x.key).eq(&r.seen) {
            return Err(conflict(
                "the book changed since it was shown; load it again",
            ));
        }
        let mut actions = db::decisions(&s.db()).map_err(internal)?;
        let new = decide(&s, &m, &r, &Action::decisions(&actions))?;
        // The copy that stays with this book: what's kept, else the copy in use (for a
        // pairing, this book's only one).
        let stays = match new.first() {
            Some(Decision::Split { a, .. }) => Some(a),
            Some(Decision::Keep { keep, .. }) => Some(keep),
            _ => m.sources.iter().find(|x| x.in_use).map(|x| &x.key),
        }
        .cloned();
        Action::record(
            &mut actions,
            Action {
                kind,
                decisions: new,
            },
        );
        save(&s, items.as_deref(), &actions)?;
        // Under the lock, so no scan rematches in between.
        let now = match stays {
            Some(k) => db::book_with_key(&s.db(), &k).map_err(internal)?,
            None => None,
        };
        Ok(Json(now.unwrap_or(id).to_string()))
    })
    .await
    .map_err(internal)?
}

/// Stores the actions' decisions and matches the library again; the caller holds the
/// `items` lock.
fn save(s: &Shared, items: Option<&[Item]>, actions: &[Action]) -> Result<(), ApiError> {
    db::save_decisions(&mut s.db(), actions).map_err(internal)?;
    rematch(s, items).map_err(internal)?;
    // A pairing or split can change where a book's cover comes from. In the background:
    // the scan may be rendering the whole library.
    covers::update_soon(s);
    Ok(())
}

/// The user's actions, newest first.
pub async fn decisions(
    _: crate::auth::Admin,
    State(s): State<Shared>,
) -> Result<Json<Vec<Action>>, ApiError> {
    let mut d = db::decisions(&s.db()).map_err(internal)?;
    d.reverse();
    Ok(Json(d))
}

/// Undoes an action, given as listed: the matcher decides about those copies again. 409
/// if it's no longer listed so (undone elsewhere, or changed by a newer action or a scan).
pub async fn undo(
    _: crate::auth::Admin,
    State(s): State<Shared>,
    Json(action): Json<Action>,
) -> Result<StatusCode, ApiError> {
    tokio::task::spawn_blocking(move || {
        let items = s.items();
        let mut actions = db::decisions(&s.db()).map_err(internal)?;
        let n = actions
            .iter()
            .position(|x| *x == action)
            .ok_or_else(|| conflict("Your decisions changed. Load them again."))?;
        actions.remove(n);
        save(&s, items.as_deref(), &actions)?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
    .map_err(internal)?
}

fn key(r: &Review) -> Result<&str, ApiError> {
    r.key
        .as_deref()
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "`key` names no copy".into()))
}

/// Accepts the book as shown: its pairing and the copies it uses.
pub async fn confirm(
    _: crate::auth::Admin,
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(r): Json<Review>,
) -> Result<Json<String>, ApiError> {
    review(s, id, r, ReviewAction::Confirm, |_, m, _, _| {
        Ok(Decision::confirm(m))
    })
    .await
}

/// Takes copy `key` out of the book.
pub async fn split(
    _: crate::auth::Admin,
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(r): Json<Review>,
) -> Result<Json<String>, ApiError> {
    review(s, id, r, ReviewAction::Split, |_, m, r, decided| {
        let d = Decision::split(m, key(r)?, decided);
        if d.is_empty() {
            return Err(conflict(
                "that copy isn't part of this book, or is all of it",
            ));
        }
        Ok(d)
    })
    .await
}

/// Uses copy `key` over the book's other copies of its format.
pub async fn choose(
    _: crate::auth::Admin,
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(r): Json<Review>,
) -> Result<Json<String>, ApiError> {
    review(s, id, r, ReviewAction::Choose, |_, m, r, _| {
        let d = Decision::choose(m, key(r)?)
            .ok_or_else(|| conflict("that copy isn't one of several of this book"))?;
        Ok(vec![d])
    })
    .await
}

/// Pairs a single-format book with book `with`, of the other format.
pub async fn pair(
    _: crate::auth::Admin,
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(r): Json<Review>,
) -> Result<Json<String>, ApiError> {
    review(s, id, r, ReviewAction::Pair, move |s, m, r, _| {
        let d = Decision::pair(m, &with(s, id, r)?)
            .ok_or_else(|| conflict("pairing needs an ebook-only and an audiobook-only book"))?;
        Ok(vec![d])
    })
    .await
}

/// Makes book `with` part of this one (`Decision::join`): this book's copies stay in use.
pub async fn join(
    _: crate::auth::Admin,
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(r): Json<Review>,
) -> Result<Json<String>, ApiError> {
    review(s, id, r, ReviewAction::Join, move |s, m, r, _| {
        Ok(Decision::join(m, &with(s, id, r)?))
    })
    .await
}

/// The match of `Review::with`, the other book, if it's still the one the client showed
/// (`Review::with_seen`).
fn with(s: &Shared, id: db::BookId, r: &Review) -> Result<Match, ApiError> {
    let with = r
        .with
        .as_deref()
        .and_then(|w| w.parse().ok())
        .map(db::BookId)
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "`with` must be a book id".into()))?;
    if with == id {
        return Err((StatusCode::BAD_REQUEST, "a book can't join itself".into()));
    }
    let m = match_of(s, with)?;
    if !m.sources.iter().map(|x| &x.key).eq(&r.with_seen) {
        return Err(conflict(
            "the other book changed since it was shown; load it again",
        ));
    }
    Ok(m)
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
    fn hardlinks_keep_one_path_each() {
        let file = |path: &str| File {
            path: path.into(),
            size: 1,
            mtime: 0,
            links: Vec::new(),
        };
        let found = vec![
            // A book in parts in use from /z: its new part stays with it.
            (file("/a/B/03.mp3"), Some((1, 3))),
            (file("/z/B/03.mp3"), Some((1, 3))),
            // A link named otherwise is read as what its name says.
            (file("/a/T.m4b"), Some((1, 4))),
            (file("/dl/T"), Some((1, 4))),
            // Without links, the same inode (a reused number) isn't one file.
            (file("/a/X.m4b"), None),
            (file("/a/Y.m4b"), None),
        ];
        let in_use = HashSet::from(["/z/B/01.mp3".to_string()]);
        let mut got: Vec<(String, Vec<String>)> = one_path_each(found, &in_use)
            .into_iter()
            .map(|f| (f.path, f.links))
            .collect();
        got.sort();
        let want = [
            ("/a/T.m4b", vec![]),
            ("/a/X.m4b", vec![]),
            ("/a/Y.m4b", vec![]),
            ("/dl/T", vec![]),
            ("/z/B/03.mp3", vec!["/a/B/03.mp3".to_string()]),
        ]
        .map(|(p, l)| (p.to_string(), l));
        assert_eq!(got, want);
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
