//! What the reader and player need: the book's text, its images, its audio and the
//! reading position.

use std::{collections::HashSet, path::Path, sync::Arc, time::SystemTime};

use anyhow::Context;
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use types::{BlockKind, ContentBlock, Position};

use crate::{ApiError, Shared, db, internal, not_found};

/// A book's text as the reader gets it, parsed once.
pub struct Content {
    epub: String,
    modified: Option<SystemTime>,
    /// `Vec<ContentBlock>` as JSON.
    json: Bytes,
    /// Every image block's href: the only files `asset` serves.
    images: HashSet<String>,
}

impl Content {
    fn read(epub: String, modified: Option<SystemTime>) -> anyhow::Result<Self> {
        let book = text::read_epub(Path::new(&epub)).with_context(|| format!("reading {epub}"))?;
        let mut images = HashSet::new();
        let blocks: Vec<ContentBlock> = book
            .blocks
            .into_iter()
            .map(|b| {
                let kind = match &b.kind {
                    text::Kind::Image { href } => {
                        images.insert(href.clone());
                        BlockKind::Image { href: href.clone() }
                    }
                    text::Kind::Text if b.is_heading() => BlockKind::Heading,
                    text::Kind::Text => BlockKind::Paragraph,
                };
                ContentBlock {
                    id: b.id.to_string(),
                    spine: b.id.spine,
                    kind,
                    text: b.text,
                }
            })
            .collect();
        Ok(Self {
            epub,
            modified,
            json: serde_json::to_vec(&blocks)?.into(),
            images,
        })
    }
}

fn failed(e: impl std::fmt::Display) -> ApiError {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))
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
    let cached = s.content.lock().expect("cache lock poisoned").clone();
    if let Some(c) = cached.filter(|c| c.epub == epub && c.modified == modified) {
        return Ok(c);
    }
    let c = tokio::task::spawn_blocking(move || Content::read(epub, modified))
        .await
        .map_err(failed)?
        .map_err(failed)?;
    let c = Arc::new(c);
    *s.content.lock().expect("cache lock poisoned") = Some(c.clone());
    Ok(c)
}

/// The book's blocks in reading order, ids matching the block map.
pub async fn content(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<impl IntoResponse, ApiError> {
    let c = content_of(&s, id).await?;
    Ok(([(header::CONTENT_TYPE, "application/json")], c.json.clone()))
}

/// An image of the book: only hrefs of its image blocks, read from the EPUB.
pub async fn asset(
    State(s): State<Shared>,
    UrlPath((id, href)): UrlPath<(db::BookId, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let c = content_of(&s, id).await?;
    if !c.images.contains(&href) {
        return Err((StatusCode::NOT_FOUND, "no such image in this book".into()));
    }
    let mime = mime_of(&href);
    let epub = c.epub.clone();
    let bytes = tokio::task::spawn_blocking(move || text::read_file(Path::new(&epub), &href))
        .await
        .map_err(failed)?
        .map_err(failed)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            // SVG can carry script; it never runs from an <img>, but could if opened directly.
            (header::CONTENT_SECURITY_POLICY, "script-src 'none'"),
        ],
        bytes,
    ))
}

/// Audio file `n` of the book, with range requests, so the player can seek.
pub async fn audio(
    State(s): State<Shared>,
    UrlPath((id, n)): UrlPath<(db::BookId, usize)>,
    req: Request,
) -> Result<Response, ApiError> {
    let path = db::spec(&s.db(), id)
        .map_err(internal)?
        .and_then(|spec| spec.audio.into_iter().nth(n))
        .map(|a| a.path)
        .ok_or((StatusCode::NOT_FOUND, "no such audio file".into()))?;
    let mime = mime_of(&path);
    let mut res = ServeFile::new(&path)
        .oneshot(req)
        .await
        .map_err(|e| match e {})?;
    if res.status().is_success() {
        // mime_guess doesn't know M4B; Chromium needs audio/mp4 for it.
        res.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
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

fn mime_of(path: &str) -> &'static str {
    let ext = path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp3" => "audio/mpeg",
        "m4b" | "m4a" | "mp4" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}
