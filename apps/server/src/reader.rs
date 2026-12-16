//! What the reader and player need: the book's text, its images, its audio, its map and
//! the reading position and bookmarks.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

use anyhow::Context;
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path as UrlPath, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use pipeline::AudioFile;
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use types::{
    AudioChapter, BlockKind, BlockMap, Bookmark, BookmarkNote, NewBookmark, Position, SearchHit,
};
use unicode_normalization::char::is_combining_mark;

use crate::{ApiError, Shared, db, hash_hex, internal, not_found, now, tagged};

/// A book's text as the reader gets it, parsed once.
pub struct Content {
    epub: String,
    modified: Option<SystemTime>,
    /// Changes with `json`, what is sent.
    etag: String,
    /// `Vec<ContentBlock>` as JSON.
    json: Bytes,
    /// Hash of the block ids in order, to check a map belongs to this text.
    ids: u64,
    /// Each block id's index in reading order, and the count.
    order: HashMap<String, usize>,
    /// Every image block's href: the only files `asset` serves.
    images: HashSet<String>,
    archive: Mutex<text::Archive>,
    /// The parsed text, for search.
    book: text::Book,
    /// Built on the first search that finds nothing exact (≈15 ms for a long book).
    fuzzy: OnceLock<index::Index>,
}

impl Content {
    /// An image's tag: the file's, not the text's, since an image can change while the text
    /// doesn't.
    fn asset_etag(&self, href: &str) -> String {
        etag_of((&self.epub, self.modified, href))
    }

    fn read(epub: String, modified: Option<SystemTime>) -> anyhow::Result<Self> {
        let path = Path::new(&epub);
        let book = text::read_epub(path).with_context(|| format!("reading {epub}"))?;
        let blocks = pipeline::content_blocks(&book);
        let images = blocks
            .iter()
            .filter_map(|b| match &b.kind {
                BlockKind::Image { href } if !href.is_empty() => Some(href.clone()),
                _ => None,
            })
            .collect();
        let json: Bytes = serde_json::to_vec(&blocks)?.into();
        Ok(Self {
            archive: Mutex::new(text::Archive::open(path)?),
            // Of what is sent, not the file: a server that reads the EPUB differently (a
            // new field) mustn't answer 304 with what the browser kept from the last one.
            etag: etag_of(&json),
            ids: ids_hash(blocks.iter().map(|b| b.id.as_str())),
            order: blocks
                .iter()
                .enumerate()
                .map(|(i, b)| (b.id.clone(), i))
                .collect(),
            json,
            images,
            epub,
            modified,
            book,
            fuzzy: OnceLock::new(),
        })
    }
}

fn etag_of(v: impl Hash) -> String {
    format!("\"{}\"", hash_hex(v))
}

fn ids_hash<'a>(ids: impl Iterator<Item = &'a str>) -> u64 {
    let mut h = DefaultHasher::new();
    ids.for_each(|id| id.hash(&mut h));
    h.finish()
}

/// Books kept parsed: a few people reading (and searching) different books don't make each
/// other parse again. A long book is some tens of MB parsed.
const PARSED: usize = 4;

/// The book's parsed text, from the cache unless the EPUB changed.
async fn content_of(s: &Shared, id: db::BookId) -> Result<Arc<Content>, ApiError> {
    let epub = db::epub(&s.db(), id)
        .map_err(internal)?
        .ok_or((StatusCode::NOT_FOUND, "the book has no EPUB".into()))?;
    let modified = tokio::fs::metadata(&epub)
        .await
        .and_then(|m| m.modified())
        .ok();
    // Held while parsing, so concurrent requests wait for one parse.
    let mut cache = s.content.lock().await;
    let c = match cache.iter().position(|c| c.epub == epub) {
        Some(k) if cache[k].modified == modified => cache.remove(k),
        found => {
            // A changed EPUB is parsed again; the old text goes.
            if let Some(k) = found {
                cache.remove(k);
            }
            let c = tokio::task::spawn_blocking(move || Content::read(epub, modified))
                .await
                .map_err(internal)?
                .map_err(internal)?;
            if cache.len() == PARSED {
                cache.remove(0);
            }
            Arc::new(c)
        }
    };
    cache.push(c.clone());
    Ok(c)
}

/// The book's blocks in reading order, ids matching the block map.
pub async fn content(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let c = content_of(&s, id).await?;
    tagged(
        &headers,
        &c.etag,
        "private, no-cache",
        "application/json",
        c.json.clone(),
    )
}

/// The latest block map: final once the book is ready, partial while it's processing; after
/// Sync again, the one it had until the new run is ready.
/// `null` if it doesn't fit the book's text (the EPUB changed since it was processed).
pub async fn map(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let map = db::map(&s.db(), id)
        .map_err(internal)?
        .ok_or_else(not_found)?
        .ok_or((StatusCode::NOT_FOUND, "not synced yet".into()))?;
    let c = content_of(&s, id).await?;
    let etag = etag_of((&map, &c.etag));
    let parsed: BlockMap = serde_json::from_str(&map).map_err(internal)?;
    let fits = ids_hash(parsed.blocks.iter().map(|b| b.id.as_str())) == c.ids;
    let body = if fits { map } else { "null".into() };
    tagged(
        &headers,
        &etag,
        "private, no-cache",
        "application/json",
        body,
    )
}

/// An image of the book: only hrefs of its image blocks, read from the EPUB.
pub async fn asset(
    State(s): State<Shared>,
    UrlPath((id, href)): UrlPath<(db::BookId, String)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let c = content_of(&s, id).await?;
    if !c.images.contains(&href) {
        return Err((StatusCode::NOT_FOUND, "no such image in this book".into()));
    }
    let etag = c.asset_etag(&href);
    let mime = mime_guess::from_path(&href).first_or_octet_stream();
    let bytes = {
        let c = c.clone();
        tokio::task::spawn_blocking(move || {
            c.archive.lock().expect("archive lock poisoned").read(&href)
        })
        .await
        .map_err(internal)?
        .map_err(internal)?
    };
    // SVG can carry script; it never runs from an <img>, but could if opened directly.
    let csp = [(header::CONTENT_SECURITY_POLICY, "script-src 'none'")];
    tagged(
        &headers,
        &etag,
        "private, max-age=86400",
        mime.as_ref(),
        (csp, bytes),
    )
}

/// Hits past this many aren't sent: a longer search narrows them down. The reader says
/// "100+" at this many (`MAX_HITS` in screens/search.tsx).
const MAX_HITS: usize = 100;
/// Chars of text kept before a match; twice as many after it.
const CONTEXT: usize = 40;
/// The least share of a search's trigrams a close (not exact) match needs.
const CLOSE: f32 = 0.5;

#[derive(Deserialize)]
pub struct Search {
    q: String,
}

/// Where the words `q` are in the book's text.
pub async fn search(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Query(Search { q }): Query<Search>,
) -> Result<Json<Vec<SearchHit>>, ApiError> {
    // The reader's search box holds as many (`MAX_QUERY` in screens/search.tsx); chars, as a
    // cap in bytes would refuse a shorter search in another script.
    if q.chars().count() > 200 {
        return Err((StatusCode::BAD_REQUEST, "the search is too long".into()));
    }
    let c = content_of(&s, id).await?;
    let hits = tokio::task::spawn_blocking(move || c.search(&q))
        .await
        .map_err(internal)?;
    Ok(Json(hits))
}

impl Content {
    /// Exact matches from a word's start, case and accents aside, in reading order ("art"
    /// finds "artist" but not "start"). With none, a typo is likely:
    /// the index's close matches (the transcript matcher's, which tolerates them), best first.
    fn search(&self, q: &str) -> Vec<SearchHit> {
        let q = text::normalize(q).0;
        if q.is_empty() {
            return Vec::new();
        }
        let len = q.chars().count();
        let exact: Vec<SearchHit> = self
            .book
            .blocks
            .iter()
            .flat_map(|b| {
                b.norm
                    .match_indices(&q)
                    .filter(|&(at, _)| at == 0 || b.norm.as_bytes()[at - 1] == b' ')
                    .map(move |(at, _)| {
                        let s = b.norm[..at].chars().count();
                        hit(b, s, s + len)
                    })
            })
            .take(MAX_HITS)
            .collect();
        if !exact.is_empty() {
            return exact;
        }
        let index = self
            .fuzzy
            .get_or_init(|| index::Index::from_book(&self.book));
        let starts = index.block_starts();
        index
            .search(&q, MAX_HITS)
            .into_iter()
            .filter(|h| h.score >= CLOSE)
            .filter_map(|h| {
                let b = &self.book.blocks[h.block];
                let norm: Vec<char> = b.norm.chars().collect();
                // The match's place is approximate: widen it to whole words.
                let mut s = ((h.offset - starts[h.block]) as usize).min(norm.len().checked_sub(1)?);
                let mut e = (s + len).min(norm.len());
                while s > 0 && norm[s - 1] != ' ' {
                    s -= 1;
                }
                while e < norm.len() && norm[e] != ' ' {
                    e += 1;
                }
                Some(hit(b, s, e))
            })
            .collect()
    }
}

/// Normalized chars `s..e` of block `b` as a hit, in the block's display text.
fn hit(b: &text::Block, s: usize, e: usize) -> SearchHit {
    let map = &b.norm_map;
    let start = map[s] as usize;
    // Up to the next char the normalized text kept, less what follows the last word: a
    // number's words all map to its first digit, and the punctuation after it to nothing.
    let end = map[e..]
        .iter()
        .find(|&&m| m > map[e - 1])
        .map_or(b.text.len(), |&m| m as usize);
    // An accent written as its own char (a decomposed "é") stays with its letter.
    let hit = b.text[start..end]
        .trim_end_matches(|c: char| !c.is_alphanumeric() && !is_combining_mark(c));
    let (before, after) = (&b.text[..start], &b.text[start + hit.len()..]);
    let before = match before.char_indices().rev().nth(CONTEXT) {
        // From the next word start.
        Some((cut, _)) => {
            let rest = &before[cut..];
            let word = rest.find(char::is_whitespace).map_or(rest, |w| &rest[w..]);
            format!("…{}", word.trim_start())
        }
        None => before.into(),
    };
    let after = match after.char_indices().nth(2 * CONTEXT) {
        // To the last word end.
        Some((cut, _)) => {
            let rest = &after[..cut];
            format!(
                "{}…",
                rest.rfind(char::is_whitespace).map_or(rest, |w| &rest[..w])
            )
        }
        None => after.into(),
    };
    SearchHit {
        block_id: b.id.to_string(),
        before,
        hit: hit.into(),
        after,
    }
}

/// The book's audio files with durations, probed on first need (before processing has
/// planned the book, so it can be listened to while queued).
pub async fn audio_files(s: &Shared, id: db::BookId) -> Result<Vec<AudioFile>, ApiError> {
    let db::StoredAudio { files, paths, .. } = db::audio(&s.db(), id)
        .map_err(internal)?
        .ok_or_else(not_found)?;
    if let Some(files) = files {
        return Ok(files);
    }
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let files = tokio::task::spawn_blocking(move || pipeline::probe_audio(&paths))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    db::save_audio(&s.db(), id, &files).map_err(internal)?;
    Ok(files)
}

/// The audiobook's chapters, probed on first need: each file's own, or the file itself.
pub async fn audio_chapters(
    s: &Shared,
    id: db::BookId,
    files: Vec<AudioFile>,
) -> Result<Vec<AudioChapter>, ApiError> {
    if let Some(chapters) = db::audio(&s.db(), id)
        .map_err(internal)?
        .and_then(|a| a.chapters)
    {
        return Ok(chapters);
    }
    let (chapters, all, files) = tokio::task::spawn_blocking(move || {
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        let probed = audio::probe_each(&paths, |p| audio::probe_chapters(p).ok());
        let all = probed.iter().all(Option::is_some);
        // A file ffprobe can't read counts as one chapter, for now.
        let probed: Vec<_> = probed.into_iter().map(Option::unwrap_or_default).collect();
        (chapters_of(&files, &probed), all, files)
    })
    .await
    .map_err(internal)?;
    // Kept only when every file was read: a failure (the volume away a moment) is retried.
    if all {
        db::save_audio_chapters(&s.db(), id, &files, &chapters).map_err(internal)?;
    }
    Ok(chapters)
}

/// The chapters of audio `files`, given each file's embedded ones (`probed`): a file with
/// none is one chapter, named from its file name. One file without chapters gives none.
fn chapters_of(files: &[AudioFile], probed: &[Vec<(u64, String)>]) -> Vec<AudioChapter> {
    if files.len() == 1 && probed.iter().all(Vec::is_empty) {
        return Vec::new();
    }
    let ms = |t: u64| u32::try_from(t).unwrap_or(u32::MAX);
    let mut out = Vec::new();
    let mut at = 0;
    for (file, own) in files.iter().zip(probed) {
        if own.is_empty() {
            let stem = Path::new(&file.path).file_stem().unwrap_or_default();
            out.push(AudioChapter {
                title: stem.to_string_lossy().into_owned(),
                start_ms: ms(at),
            });
        }
        for (start, title) in own {
            let title = if title.is_empty() {
                format!("Chapter {}", out.len() + 1)
            } else {
                title.clone()
            };
            out.push(AudioChapter {
                title,
                start_ms: ms(at + start),
            });
        }
        at += file.ms;
    }
    out
}

/// Audio file `n` of the book, with range requests, so the player can seek.
pub async fn audio(
    State(s): State<Shared>,
    UrlPath((id, n)): UrlPath<(db::BookId, usize)>,
    req: Request,
) -> Result<Response, ApiError> {
    let path = audio_files(&s, id)
        .await?
        .into_iter()
        .nth(n)
        .map(|a| a.path)
        .ok_or((StatusCode::NOT_FOUND, "no such audio file".into()))?;
    let mut res = ServeFile::new(&path)
        .oneshot(req)
        .await
        .map_err(|e| match e {})?;
    let ext = Path::new(&path).extension().map(|e| e.to_ascii_lowercase());
    // mime_guess doesn't know M4B and calls M4A audio/m4a; Chromium needs audio/mp4.
    if res.status().is_success() && ext.is_some_and(|e| e == "m4b" || e == "m4a") {
        res.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/mp4"));
    }
    Ok(res.into_response())
}

/// The position, or `null` before the book is first opened.
pub async fn position(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<Json<Option<Position>>, ApiError> {
    db::position(&s.db(), user.id, id)
        .map_err(internal)?
        .map(Json)
        .ok_or_else(not_found)
}

/// How far through the text block `block_id` ends, 0–100: the library's progress for a book
/// without audio to time it. Only from text already parsed (the reader loaded it): a save
/// never parses an EPUB or waits on a parse. `None` leaves the stored value as it was.
fn text_pct(s: &Shared, id: db::BookId, block_id: &str) -> Option<u8> {
    let cache = s.content.try_lock().ok()?;
    let epub = db::epub(&s.db(), id).ok()??;
    let c = cache.iter().find(|c| c.epub == epub)?;
    let i = *c.order.get(block_id)?;
    u8::try_from((i + 1) * 100 / c.order.len()).ok()
}

pub async fn save_position(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(p): Json<Position>,
) -> Result<StatusCode, ApiError> {
    // A speed the players offer, give or take: the browser refuses far ones, and the book
    // wouldn't open at it.
    if p.rate.is_some_and(|r| !(0.5..=4.0).contains(&r)) {
        return Err((StatusCode::BAD_REQUEST, "rate is from 0.5 to 4".to_owned()));
    }
    let pct = text_pct(&s, id, &p.block_id);
    done(db::save_position(&s.db(), user.id, id, &p, pct))
}

/// `PUT /api/books/{id}/finished`: the caller finished the book (its end, or by hand).
pub async fn finish(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<StatusCode, ApiError> {
    done(db::finish(&s.db(), user.id, id))
}

#[derive(Deserialize)]
pub struct Again {
    #[serde(default)]
    again: bool,
}

/// `DELETE /api/books/{id}/finished`: "Mark as not finished"; with `?again=true`, the
/// caller is reading the finished book again from its start.
pub async fn unfinish(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
    Query(Again { again }): Query<Again>,
) -> Result<StatusCode, ApiError> {
    done(db::unfinish(&s.db(), user.id, id, again))
}

/// `DELETE /api/books/{id}/position`: "Mark as not started", for the caller.
pub async fn forget_position(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<StatusCode, ApiError> {
    done(db::not_started(&mut s.db(), user.id, id))
}

/// 204 when the book exists, else 404.
fn done(exists: rusqlite::Result<bool>) -> Result<StatusCode, ApiError> {
    if exists.map_err(internal)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}

/// A bookmark's note is short: a few words to find it by.
const MAX_NOTE: usize = 500;

/// The note to store: trimmed, `None` when blank; refused when too long.
fn note(n: Option<String>) -> Result<Option<String>, ApiError> {
    let n = n.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    if n.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Keep the note under {MAX_NOTE} characters."),
        ));
    }
    Ok(n)
}

fn no_bookmark() -> ApiError {
    (StatusCode::NOT_FOUND, "no such bookmark".into())
}

/// The caller's bookmarks in the book, oldest first.
pub async fn bookmarks(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<Json<Vec<Bookmark>>, ApiError> {
    db::bookmarks(&s.db(), user.id, id)
        .map_err(internal)?
        .map(Json)
        .ok_or_else(not_found)
}

pub async fn create_bookmark(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(mut b): Json<NewBookmark>,
) -> Result<(StatusCode, Json<Bookmark>), ApiError> {
    b.note = note(b.note)?;
    db::create_bookmark(&s.db(), user.id, id, &b, now())
        .map_err(internal)?
        .map(|b| (StatusCode::CREATED, Json(b)))
        .ok_or_else(not_found)
}

/// Another reader's bookmark is no such bookmark.
pub async fn set_bookmark_note(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath((id, bookmark)): UrlPath<(db::BookId, i64)>,
    Json(b): Json<BookmarkNote>,
) -> Result<Json<Bookmark>, ApiError> {
    let n = note(b.note)?;
    db::set_bookmark_note(&s.db(), user.id, id, bookmark, n.as_deref())
        .map_err(internal)?
        .map(Json)
        .ok_or_else(no_bookmark)
}

pub async fn delete_bookmark(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath((id, bookmark)): UrlPath<(db::BookId, i64)>,
) -> Result<StatusCode, ApiError> {
    if db::delete_bookmark(&s.db(), user.id, id, bookmark).map_err(internal)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(no_bookmark())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_tag_follows_the_text_and_an_image_tag_the_file() {
        let dir = std::env::temp_dir().join(format!("earmark-etag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.epub");
        let read = |words: &str, png: &[u8], at: u64| {
            crate::tests::tiny_epub(&path, words, png);
            let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(at);
            Content::read(path.to_str().unwrap().into(), Some(at)).unwrap()
        };
        let img = "OEBPS/img/a.png";
        let a = read("First words.", b"PNG1", 1);
        // Other text under the same file stamp, as a server that reads the EPUB anew sees it.
        assert_ne!(read("Other words.", b"PNG1", 1).etag, a.etag);
        // A newer file with the same text and another image.
        let c = read("First words.", b"PNG2", 2);
        assert_eq!(c.etag, a.etag, "the same text, so the same tag");
        assert_ne!(c.asset_etag(img), a.asset_etag(img));
        std::fs::remove_dir_all(dir).ok();
    }

    fn content_of_words(name: &str, words: &str) -> Content {
        let dir = std::env::temp_dir().join(format!("earmark-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.epub");
        crate::tests::tiny_epub(&path, words, b"PNG");
        let c = Content::read(path.to_str().unwrap().into(), None).unwrap();
        std::fs::remove_dir_all(dir).ok();
        c
    }

    #[test]
    fn search_folds_case_and_accents_and_shows_the_words_around() {
        let c = content_of_words(
            "search",
            "It was a bright cold day in April, and the clocks were striking 13. In the Café \
             they served crème brûlée to whoever came in out of the cold, which was nobody.",
        );
        let shown = |q: &str| -> Vec<(String, String, String)> {
            c.search(q)
                .into_iter()
                .map(|h| (h.before, h.hit, h.after))
                .collect()
        };
        let s = |v: &str| v.to_owned();
        assert_eq!(
            shown("CREME brulee"),
            [(
                s("…striking 13. In the Café they served "),
                s("crème brûlée"),
                s(" to whoever came in out of the cold, which was nobody.")
            )]
        );
        // A number is found as written or as words; each match in reading order.
        assert_eq!(
            shown("thirteen"),
            [(
                s("…in April, and the clocks were striking "),
                s("13"),
                s(". In the Café they served crème brûlée to whoever came in out of the cold,…")
            )]
        );
        assert_eq!(c.search("cold").len(), 2);
        assert_eq!(shown("zebra crossing"), []);
        assert_eq!(shown("?!"), []);
        // Nothing exact: a typo finds the closest words, whole.
        assert_eq!(shown("brigth")[0].1, "bright");
    }

    #[test]
    fn search_matches_from_word_starts_and_keeps_a_written_accent() {
        let c = content_of_words(
            "starts",
            "Start the art of the restart, then smart artists. Cafe\u{301} at ten, often.",
        );
        let hits: Vec<_> = c.search("art").into_iter().map(|h| h.hit).collect();
        assert_eq!(hits, ["art", "art"], "not inside start, restart or smart");
        assert_eq!(c.search("10").len(), 1, "ten, not often");
        assert_eq!(c.search("cafe")[0].hit, "Cafe\u{301}");
    }

    #[tokio::test]
    async fn a_few_books_stay_parsed_the_least_recent_goes() {
        let dir = std::env::temp_dir().join(format!("earmark-parsed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let books: Vec<_> = (0..=PARSED)
            .map(|n| {
                let path = dir.join(format!("{n}.epub"));
                crate::tests::tiny_epub(&path, "Words.", b"PNG");
                path.to_str().unwrap().to_owned()
            })
            .collect();
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        let library: Vec<_> = books
            .iter()
            .enumerate()
            .map(|(n, p)| db::test_book(&format!("b{n}"), &[p], &[]))
            .collect();
        db::replace_library(&mut conn, &library).unwrap();
        let s = crate::AppState::new(conn, std::path::PathBuf::new(), crate::auth::Config::off());
        let parsed = |n: i64| content_of(&s, db::BookId(n));
        let first = parsed(1).await.unwrap();
        let second = parsed(2).await.unwrap();
        for n in 3..=PARSED as i64 {
            parsed(n).await.unwrap();
        }
        assert!(Arc::ptr_eq(&first, &parsed(1).await.unwrap()), "still kept");
        // One more book: the least recently read (book 2) goes, not book 1.
        parsed(PARSED as i64 + 1).await.unwrap();
        assert!(Arc::ptr_eq(&first, &parsed(1).await.unwrap()));
        assert!(
            !Arc::ptr_eq(&second, &parsed(2).await.unwrap()),
            "parsed again"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn search_stops_at_the_cap() {
        let c = content_of_words("cap", &"word ".repeat(MAX_HITS + 10));
        assert_eq!(c.search("word").len(), MAX_HITS);
    }

    #[test]
    fn audio_chapters_come_from_the_files_or_are_the_files() {
        let file = |path: &str, ms| AudioFile {
            path: path.into(),
            ms,
        };
        let chapter = |title: &str, start_ms| AudioChapter {
            title: title.into(),
            start_ms,
        };
        // A single file: its own chapters, an untitled one numbered; none without any.
        let one = [file("/a/Book.m4b", 9_000)];
        let own = vec![(0, "Opening".into()), (4_000, String::new())];
        assert_eq!(
            chapters_of(&one, std::slice::from_ref(&own)),
            [chapter("Opening", 0), chapter("Chapter 2", 4_000)]
        );
        assert_eq!(chapters_of(&one, &[Vec::new()]), []);
        // Files in parts: a file without chapters is one, and later ones start after it.
        let parts = [file("/a/01 Intro.mp3", 1_000), file("/a/02.m4b", 9_000)];
        assert_eq!(
            chapters_of(&parts, &[Vec::new(), own]),
            [
                chapter("01 Intro", 0),
                chapter("Opening", 1_000),
                chapter("Chapter 3", 5_000)
            ]
        );
    }
}
