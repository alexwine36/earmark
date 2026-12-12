//! What the reader and player need: the book's text, its images, its audio, its map and
//! the reading position.

use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

use anyhow::Context;
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use pipeline::AudioFile;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use types::{BlockKind, BlockMap, Position};

use crate::{ApiError, Shared, db, internal, not_found};

/// A book's text as the reader gets it, parsed once.
pub struct Content {
    epub: String,
    modified: Option<SystemTime>,
    /// Changes with the EPUB file.
    etag: String,
    /// `Vec<ContentBlock>` as JSON.
    json: Bytes,
    /// Hash of the block ids in order, to check a map belongs to this text.
    ids: u64,
    /// Every image block's href: the only files `asset` serves.
    images: HashSet<String>,
    archive: Mutex<text::Archive>,
}

impl Content {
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
        Ok(Self {
            archive: Mutex::new(text::Archive::open(path)?),
            etag: etag_of((&epub, modified)),
            ids: ids_hash(blocks.iter().map(|b| b.id.as_str())),
            json: serde_json::to_vec(&blocks)?.into(),
            images,
            epub,
            modified,
        })
    }
}

/// A short hex hash of `v`. Not stable across Rust releases: only for cache validators.
pub fn hash_hex(v: impl Hash) -> String {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn etag_of(v: impl Hash) -> String {
    format!("\"{}\"", hash_hex(v))
}

fn ids_hash<'a>(ids: impl Iterator<Item = &'a str>) -> u64 {
    let mut h = DefaultHasher::new();
    ids.for_each(|id| id.hash(&mut h));
    h.finish()
}

/// The response for a body tagged `etag`: 304 if the client has it already.
pub fn tagged(
    headers: &HeaderMap,
    etag: &str,
    cache: &'static str,
    content_type: &str,
    body: impl IntoResponse,
) -> Result<Response, ApiError> {
    let etag = HeaderValue::from_str(etag).map_err(internal)?;
    let fresh = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag || t.trim() == "*"));
    let tags = [
        (header::ETAG, etag),
        (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
    ];
    if fresh {
        return Ok((StatusCode::NOT_MODIFIED, tags).into_response());
    }
    let content_type = HeaderValue::from_str(content_type).map_err(internal)?;
    Ok((tags, [(header::CONTENT_TYPE, content_type)], body).into_response())
}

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
    if let Some(c) = cache
        .as_ref()
        .filter(|c| c.epub == epub && c.modified == modified)
    {
        return Ok(c.clone());
    }
    let c = tokio::task::spawn_blocking(move || Content::read(epub, modified))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    let c = Arc::new(c);
    *cache = Some(c.clone());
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

/// The latest block map: final once the book is ready, partial while it's processing.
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
    let etag = etag_of((&c.etag, &href));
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

/// The book's audio files with durations, probed on first need (before processing has
/// planned the book, so it can be listened to while queued).
pub async fn audio_files(s: &Shared, id: db::BookId) -> Result<Vec<AudioFile>, ApiError> {
    let db::StoredAudio { files, paths } = db::audio(&s.db(), id)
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
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<Json<Option<Position>>, ApiError> {
    db::position(&s.db(), id)
        .map_err(internal)?
        .map(Json)
        .ok_or_else(not_found)
}

pub async fn save_position(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
    Json(p): Json<Position>,
) -> Result<StatusCode, ApiError> {
    if db::save_position(&s.db(), id, &p).map_err(internal)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found())
    }
}
