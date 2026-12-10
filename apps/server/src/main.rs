//! Earmark server: syncs the library from Chaptarr, processes books with its worker,
//! and serves both over HTTP.

mod db;
mod reader;
mod worker;

use std::{
    path::{Path, PathBuf},
    str::FromStr,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Path as UrlPath, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::{any, get, post},
};
use chaptarr::{Pair, Record};
use rusqlite::Connection;
use subtle::ConstantTimeEq;
use tokio::sync::Notify;
use tower_http::services::{ServeDir, ServeFile};
use types::{Health, LibraryBook, SyncStatus};

/// Config comes from the environment only.
struct Config {
    chaptarr_url: String,
    chaptarr_api_key: String,
    /// Chaptarr's container path prefix, mapped to `media_path_prefix` here.
    chaptarr_path_prefix: String,
    media_path_prefix: String,
    data_dir: PathBuf,
    sync_interval: Duration,
    port: u16,
    /// The web app's build (`apps/web/dist/client`).
    web_dir: PathBuf,
    /// The `Authorization` header the webhook must send, if credentials are set.
    webhook_auth: Option<String>,
    worker: worker::Config,
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn num<T: FromStr>(name: &str, default: T) -> Result<T> {
    var(name).map_or(Ok(default), |v| {
        v.parse()
            .ok()
            .with_context(|| format!("{name} must be a number, got {v:?}"))
    })
}

impl Config {
    fn from_env() -> Result<Self> {
        let required = |name: &str| var(name).with_context(|| format!("{name} must be set"));
        let interval = num("SYNC_INTERVAL_SECS", 900)?;
        ensure!(interval > 0, "SYNC_INTERVAL_SECS must be above 0");
        let engine = var("ENGINE").unwrap_or_else(|| "whisper-cpp".into());
        ensure!(
            engine::AVAILABLE.contains(&engine.as_str()),
            "ENGINE {engine:?} isn't compiled in; available: {:?}",
            engine::AVAILABLE
        );
        let webhook_auth = match (var("WEBHOOK_USERNAME"), var("WEBHOOK_PASSWORD")) {
            (Some(user), Some(pass)) => Some(basic_auth(&user, &pass)),
            (None, None) => None,
            _ => anyhow::bail!("set both WEBHOOK_USERNAME and WEBHOOK_PASSWORD, or neither"),
        };
        Ok(Self {
            chaptarr_url: required("CHAPTARR_URL")?,
            chaptarr_api_key: required("CHAPTARR_API_KEY")?,
            chaptarr_path_prefix: var("CHAPTARR_PATH_PREFIX").unwrap_or_default(),
            media_path_prefix: var("MEDIA_PATH_PREFIX").unwrap_or_default(),
            data_dir: var("DATA_DIR").unwrap_or_else(|| "data".into()).into(),
            sync_interval: Duration::from_secs(interval),
            port: num("PORT", 8080)?,
            web_dir: var("WEB_DIR").unwrap_or_else(|| "/app/web".into()).into(),
            webhook_auth,
            worker: worker::Config {
                engine,
                model: var("MODEL").unwrap_or_else(|| "base.en".into()),
                workers: num("WORKERS", 1)?,
            },
        })
    }
}

struct AppState {
    db: Mutex<Connection>,
    sync: Mutex<SyncStatus>,
    /// Wakes the sync loop early (webhook).
    trigger: Notify,
    /// shortcut: only the last book opened is kept parsed (one user reads one book at a
    /// time); keep a few once several readers share a server.
    content: tokio::sync::Mutex<Option<Arc<reader::Content>>>,
    webhook_auth: Option<String>,
}

impl AppState {
    fn new(db: Connection, webhook_auth: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            webhook_auth,
            db: Mutex::new(db),
            sync: Mutex::default(),
            trigger: Notify::new(),
            content: tokio::sync::Mutex::default(),
        })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // Poisoned only if a thread panicked inside a query: a bug, not a runtime failure.
        self.db.lock().expect("database lock poisoned")
    }
}

type Shared = Arc<AppState>;

fn router(state: Shared) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/library", get(library))
        .route("/api/books/{id}", get(book))
        .route("/api/books/{id}/map", get(reader::map))
        .route("/api/books/{id}/process", post(process))
        .route("/api/books/{id}/content", get(reader::content))
        .route("/api/books/{id}/assets/{*href}", get(reader::asset))
        .route("/api/books/{id}/audio/{n}", get(reader::audio))
        .route(
            "/api/books/{id}/position",
            get(reader::position).put(reader::save_position),
        )
        .route("/api/webhooks/chaptarr", post(webhook))
        // Unknown API paths stay 404 instead of falling through to the web app.
        .route("/api/{*rest}", any(StatusCode::NOT_FOUND))
        .with_state(state)
}

/// The API, plus the web app from `web_dir`: its files, else the SPA shell for any other path
/// outside `/assets` (a missing asset is a 404, not the shell cached for a year).
fn app(state: Shared, web_dir: &Path) -> Router {
    let files = ServeDir::new(web_dir).fallback(ServeFile::new(web_dir.join("_shell.html")));
    router(state).fallback_service(
        Router::new()
            .nest_service("/assets", ServeDir::new(web_dir.join("assets")))
            .fallback_service(files)
            .layer(middleware::from_fn(cache_control)),
    )
}

/// Vite's hashed `/assets/` never change; the shell must be revalidated to pick up a deploy.
async fn cache_control(req: Request, next: Next) -> Response {
    let hashed = req.uri().path().starts_with("/assets/");
    let mut res = next.run(req).await;
    let html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"text/html"));
    let value = match (res.status().is_success(), hashed, html) {
        (true, true, _) => "public, max-age=31536000, immutable",
        (_, _, true) => "no-cache",
        _ => return res,
    };
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));
    res
}

fn basic_auth(user: &str, pass: &str) -> String {
    use base64::Engine;
    let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
    format!("Basic {token}")
}

async fn health(State(s): State<Shared>) -> Json<Health> {
    Json(Health {
        ok: true,
        sync: s.sync.lock().expect("sync lock poisoned").clone(),
    })
}

type ApiError = (StatusCode, String);

fn internal(e: impl std::fmt::Display) -> ApiError {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))
}

fn not_found() -> ApiError {
    (StatusCode::NOT_FOUND, "no such book".into())
}

async fn library(State(s): State<Shared>) -> Result<Json<Vec<LibraryBook>>, ApiError> {
    db::library(&s.db()).map(Json).map_err(internal)
}

/// A book's status, processing progress and audio durations.
async fn book(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<Json<types::BookDetail>, ApiError> {
    // Probes the audio if nothing has yet; the book still shows without it.
    let probed = reader::audio_files(&s, id).await;
    let detail = db::book(&s.db(), id)
        .map_err(internal)?
        .ok_or_else(not_found)?;
    if let Err((code, e)) = probed
        && code != StatusCode::NOT_FOUND
    {
        eprintln!("{:?} ({id}): probing audio failed: {e}", detail.book.title);
    }
    Ok(Json(detail))
}

/// Processes the book again from scratch.
async fn process(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<StatusCode, ApiError> {
    match db::requeue(&mut s.db(), id).map_err(internal)? {
        db::Requeue::Queued => Ok(StatusCode::ACCEPTED),
        db::Requeue::NotFound => Err(not_found()),
        db::Requeue::MissingFiles => Err((
            StatusCode::CONFLICT,
            "the book needs both the ebook and the audiobook".into(),
        )),
    }
}

/// Any Chaptarr event (import, upgrade, delete, rename, test) triggers a full sync.
async fn webhook(State(s): State<Shared>, headers: HeaderMap) -> StatusCode {
    if let Some(want) = &s.webhook_auth {
        let got = headers
            .get(header::AUTHORIZATION)
            .map(HeaderValue::as_bytes);
        if !bool::from(got.unwrap_or_default().ct_eq(want.as_bytes())) {
            return StatusCode::UNAUTHORIZED;
        }
    }
    s.trigger.notify_one();
    StatusCode::ACCEPTED
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// How long to wait before the next sync after `failures` failures in a row: the normal
/// interval after a success, else 30 s doubling up to it.
fn sync_delay(failures: u32, interval: Duration) -> Duration {
    match failures {
        0 => interval,
        n => Duration::from_secs(30)
            .saturating_mul(1u32.checked_shl(n - 1).unwrap_or(u32::MAX))
            .min(interval),
    }
}

/// The error as `/api/health` and the logs show it, with a fix for macOS's Local Network
/// privacy, which fails connections to the LAN with "No route to host".
fn sync_error(e: &anyhow::Error) -> String {
    let no_route = e
        .chain()
        .filter_map(|c| c.downcast_ref::<std::io::Error>())
        .any(|io| io.raw_os_error() == Some(65));
    if cfg!(target_os = "macos") && no_route {
        format!(
            "{e:#}. macOS Local Network privacy is blocking the connection. It treats every \
             rebuild of the server as a new program, so run it with `bun run dev`, which \
             goes through a localhost forwarder, or allow it under System Settings › \
             Privacy & Security › Local Network and restart it"
        )
    } else {
        format!("{e:#}")
    }
}

async fn sync_loop(state: Shared, cfg: Config) {
    let client = chaptarr::Client::new(&cfg.chaptarr_url, &cfg.chaptarr_api_key);
    let mut failures = 0u32;
    loop {
        let result = sync(&state, &client, &cfg).await;
        {
            let mut status = state.sync.lock().expect("sync lock poisoned");
            status.last_sync_at = Some(now());
            match result {
                Ok(n) => {
                    eprintln!("sync: {n} books");
                    status.last_success_at = status.last_sync_at;
                    status.last_error = None;
                    failures = 0;
                }
                Err(e) => {
                    let e = sync_error(&e);
                    eprintln!("sync failed: {e}");
                    status.last_error = Some(e);
                    failures = failures.saturating_add(1);
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(sync_delay(failures, cfg.sync_interval)) => {}
            _ = state.trigger.notified() => {}
        }
    }
}

async fn sync(state: &Shared, client: &chaptarr::Client, cfg: &Config) -> Result<usize> {
    let map = |p: &str| chaptarr::map_path(p, &cfg.chaptarr_path_prefix, &cfg.media_path_prefix);
    // A wrong path mapping fails the sync, instead of storing paths we can't read.
    for root in client.root_folders().await? {
        let path = map(&root.path);
        ensure!(
            Path::new(&path).is_dir(),
            "Chaptarr's root folder {} is {path} here, which isn't a readable folder: \
             check CHAPTARR_PATH_PREFIX and MEDIA_PATH_PREFIX",
            root.path
        );
    }
    let records = client.records().await?;
    // Sync deletes what Chaptarr no longer lists, so an empty answer would wipe the library.
    ensure!(
        !records.is_empty(),
        "Chaptarr returned no books; keeping the current library"
    );
    let books: Vec<db::Book> = chaptarr::pair(records)
        .into_iter()
        .map(|p| to_book(p, map))
        .collect();
    let n = books.len();
    let state = state.clone();
    // SQLite work blocks; keep it, and the database lock, off the runtime's threads.
    tokio::task::spawn_blocking(move || db::replace_library(&mut state.db(), &books)).await??;
    Ok(n)
}

fn to_book(pair: Pair, map: impl Fn(&str) -> String) -> db::Book {
    let files = |r: &Option<Record>| {
        r.iter()
            .flat_map(|r| &r.files)
            .map(|f| db::File {
                path: map(&f.path),
                size: f.size,
            })
            .collect()
    };
    let main = pair.main();
    db::Book {
        keys: pair.keys(),
        title: main.book.title.clone(),
        author: main.author.clone(),
        ebook_files: files(&pair.ebook),
        audiobook_files: files(&pair.audiobook),
    }
}

fn main() -> Result<()> {
    // `.env` in the working directory or a parent; variables already set win. Loaded before
    // the runtime starts any thread, since it sets the process environment.
    if let Err(e) = dotenvy::dotenv()
        && !e.not_found()
    {
        return Err(e).context("reading .env");
    }
    tokio::runtime::Runtime::new()?.block_on(serve(Config::from_env()?))
}

async fn serve(cfg: Config) -> Result<()> {
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("creating DATA_DIR {}", cfg.data_dir.display()))?;
    if cfg.webhook_auth.is_none() {
        eprintln!(
            "warning: WEBHOOK_USERNAME and WEBHOOK_PASSWORD aren't set, so anyone who can reach \
             the server can trigger a sync through the webhook"
        );
    }
    let state = AppState::new(
        db::open(&db_path(&cfg.data_dir)?)?,
        cfg.webhook_auth.clone(),
    );
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", cfg.port)).await?;
    eprintln!("listening on {}", listener.local_addr()?);
    // Engine work is blocking, so the worker runs on its own threads.
    worker::spawn(state.clone(), cfg.worker.clone());
    let app = app(state.clone(), &cfg.web_dir);
    tokio::spawn(sync_loop(state, cfg));
    axum::serve(listener, app).await?;
    Ok(())
}

/// `DATA_DIR/earmark.db`, first renaming the database from before the project was called
/// Earmark (`read-sync.db`) if only that one exists.
fn db_path(data_dir: &Path) -> Result<PathBuf> {
    let path = data_dir.join("earmark.db");
    let old = data_dir.join("read-sync.db");
    if !path.exists() && old.exists() {
        // The WAL files first: if this stops halfway, the next start finishes the job.
        for ext in ["-wal", "-shm", ""] {
            let (from, to) = (
                data_dir.join(format!("read-sync.db{ext}")),
                data_dir.join(format!("earmark.db{ext}")),
            );
            match std::fs::rename(&from, &to) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                r => {
                    r.with_context(|| format!("renaming {} to {}", from.display(), to.display()))?
                }
            }
        }
        eprintln!("renamed {} to {}", old.display(), path.display());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    use types::LibraryStatus;

    #[test]
    fn failed_sync_retries_sooner_backing_off_to_the_interval() {
        let secs = |failures| sync_delay(failures, Duration::from_secs(900)).as_secs();
        let schedule: Vec<u64> = (0..8).map(secs).collect();
        assert_eq!(schedule, [900, 30, 60, 120, 240, 480, 900, 900]);
        assert_eq!(secs(u32::MAX), 900);
        // An interval under 30 s is never exceeded.
        assert_eq!(sync_delay(1, Duration::from_secs(10)).as_secs(), 10);
    }

    #[test]
    fn renames_the_old_database_with_its_wal_files() {
        let dir = std::env::temp_dir().join(format!("earmark-db-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["", "-wal", "-shm"] {
            std::fs::write(dir.join(format!("read-sync.db{ext}")), ext).unwrap();
        }
        assert_eq!(db_path(&dir).unwrap(), dir.join("earmark.db"));
        for ext in ["", "-wal", "-shm"] {
            assert_eq!(
                std::fs::read_to_string(dir.join(format!("earmark.db{ext}"))).unwrap(),
                ext
            );
            assert!(!dir.join(format!("read-sync.db{ext}")).exists());
        }
        // An existing earmark.db wins; a leftover old file is not touched.
        std::fs::write(dir.join("read-sync.db"), "old").unwrap();
        db_path(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("earmark.db")).unwrap(), "");
        assert!(dir.join("read-sync.db").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn serves_library() {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book(&["hc:1"], &["/b/a.epub"], &[])]).unwrap();
        let res = router(AppState::new(conn, None))
            .oneshot(Request::get("/api/library").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let books: Vec<LibraryBook> = serde_json::from_slice(&body).unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].id, "1");
        assert_eq!(books[0].status, LibraryStatus::AudiobookMissing);
    }

    /// A two-chapter EPUB with a heading, a paragraph and an image.
    fn tiny_epub(path: &Path) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let files: [(&str, &[u8]); 5] = [
            (
                "META-INF/container.xml",
                br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#,
            ),
            (
                "OEBPS/content.opf",
                br#"<package><manifest><item id="c1" href="c1.xhtml"/><item id="c2" href="c2.xhtml"/></manifest><spine><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#,
            ),
            (
                "OEBPS/c1.xhtml",
                b"<html><body><h1>One</h1><p>First words.</p></body></html>",
            ),
            (
                "OEBPS/c2.xhtml",
                br#"<html><body><p><img src="img/a.png" alt="A map"/></p></body></html>"#,
            ),
            ("OEBPS/img/a.png", b"PNGDATA"),
        ];
        for (name, body) in files {
            z.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }

    #[tokio::test]
    async fn reader_endpoints() {
        use types::{BlockKind, ContentBlock, Mode, Position};
        let dir = std::env::temp_dir().join(format!("earmark-reader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (epub, mp3) = (dir.join("b.epub"), dir.join("b.mp3"));
        tiny_epub(&epub);
        std::fs::write(&mp3, b"ID3audio").unwrap();
        let (epub, mp3) = (epub.to_str().unwrap(), mp3.to_str().unwrap());
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book(&["b"], &[epub], &[mp3])]).unwrap();
        let spec = pipeline::BookSpec {
            engine: "e".into(),
            model: "m".into(),
            language: "en".into(),
            epub: epub.into(),
            audio: vec![pipeline::AudioFile {
                path: mp3.into(),
                ms: 60_000,
            }],
        };
        conn.execute(
            "UPDATE books SET spec = ?1, audio = json_extract(?1, '$.audio')",
            [serde_json::to_string(&spec).unwrap()],
        )
        .unwrap();
        let state = AppState::new(conn, None);
        let app = router(state.clone());
        let call = |req: Request<Body>| {
            let app = app.clone();
            async move {
                let res = app.oneshot(req).await.unwrap();
                let status = res.status();
                let mime = res.headers().get(header::CONTENT_TYPE).cloned();
                let etag = res.headers().get(header::ETAG).cloned();
                let body = axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, mime, body, etag)
            }
        };
        let get = |uri: &str| Request::get(uri).body(Body::empty()).unwrap();
        let revalidate = |uri: &str, etag: Option<axum::http::HeaderValue>| {
            Request::get(uri)
                .header(header::IF_NONE_MATCH, etag.unwrap())
                .body(Body::empty())
                .unwrap()
        };

        let (status, _, body, etag) = call(get("/api/books/1/content")).await;
        assert_eq!(status, StatusCode::OK);
        let uri = "/api/books/1/content";
        assert_eq!(
            call(revalidate(uri, etag)).await.0,
            StatusCode::NOT_MODIFIED
        );
        let blocks: Vec<ContentBlock> = serde_json::from_slice(&body).unwrap();
        let kinds: Vec<_> = blocks.iter().map(|b| (b.spine, b.kind.clone())).collect();
        assert_eq!(
            kinds,
            [
                (0, BlockKind::Heading),
                (0, BlockKind::Paragraph),
                (
                    1,
                    BlockKind::Image {
                        href: "OEBPS/img/a.png".into()
                    }
                )
            ]
        );
        let (status, mime, body, _) = call(get("/api/books/1/assets/OEBPS/img/a.png")).await;
        assert_eq!((status, &body[..]), (StatusCode::OK, &b"PNGDATA"[..]));
        assert_eq!(mime.unwrap(), "image/png");
        // In the EPUB but not an image block, or not in it at all: refused.
        for uri in [
            "/api/books/1/assets/OEBPS/c1.xhtml",
            "/api/books/1/assets/..%2F..%2Fetc%2Fpasswd",
        ] {
            assert_eq!(call(get(uri)).await.0, StatusCode::NOT_FOUND, "{uri}");
        }

        let range = Request::get("/api/books/1/audio/0")
            .header(header::RANGE, "bytes=3-")
            .body(Body::empty())
            .unwrap();
        let (status, mime, body, _) = call(range).await;
        assert_eq!(
            (status, &body[..]),
            (StatusCode::PARTIAL_CONTENT, &b"audio"[..])
        );
        assert_eq!(mime.unwrap(), "audio/mpeg");
        assert_eq!(
            call(get("/api/books/1/audio/1")).await.0,
            StatusCode::NOT_FOUND
        );
        let (_, _, body, _) = call(get("/api/books/1")).await;
        let detail: types::BookDetail = serde_json::from_slice(&body).unwrap();
        assert_eq!(detail.audio_ms, [60_000]);

        assert_eq!(&call(get("/api/books/1/position")).await.2[..], b"null");

        // The map comes only if its blocks are the content's; else null.
        let map_of = |ids: Vec<String>| types::BlockMap {
            blocks: ids
                .into_iter()
                .map(|id| types::MappedBlock {
                    id,
                    state: types::State::Unresolved,
                    start_ms: None,
                    early_ms: None,
                    between: None,
                })
                .collect(),
            anchors: Vec::new(),
        };
        let ids: Vec<String> = blocks.iter().map(|b| b.id.clone()).collect();
        for (ids, fits) in [(ids[1..].to_vec(), false), (ids, true)] {
            let map = serde_json::to_string(&map_of(ids)).unwrap();
            state
                .db()
                .execute("UPDATE books SET map = ?1", [&map])
                .unwrap();
            let (_, _, body, etag) = call(get("/api/books/1/map")).await;
            let want: &[u8] = if fits { map.as_bytes() } else { b"null" };
            assert_eq!(&body[..], want);
            let uri = "/api/books/1/map";
            assert_eq!(
                call(revalidate(uri, etag)).await.0,
                StatusCode::NOT_MODIFIED
            );
        }
        let p = Position {
            block_id: blocks[1].id.clone(),
            ms: 15_000,
            mode: Mode::Read,
            updated_at: 1_765_000_000_000,
        };
        let put = |uri: &str| {
            Request::put(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&p).unwrap()))
                .unwrap()
        };
        assert_eq!(
            call(put("/api/books/1/position")).await.0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(put("/api/books/9/position")).await.0,
            StatusCode::NOT_FOUND
        );
        let (_, _, body, _) = call(get("/api/books/1/position")).await;
        assert_eq!(serde_json::from_slice::<Position>(&body).unwrap(), p);
        let (_, _, body, _) = call(get("/api/library")).await;
        assert_eq!(
            serde_json::from_slice::<Vec<LibraryBook>>(&body).unwrap()[0].progress,
            25
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn serves_the_web_app_with_spa_fallback() {
        let dir = std::env::temp_dir().join(format!("earmark-web-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("_shell.html"), "<html>shell</html>").unwrap();
        std::fs::write(dir.join("assets/app-abc.js"), "js").unwrap();
        let app = app(
            AppState::new(db::open(Path::new(":memory:")).unwrap(), None),
            &dir,
        );
        let call = |uri: &'static str| {
            let app = app.clone();
            async move {
                let res = app
                    .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let cache = res.headers().get(header::CACHE_CONTROL).cloned();
                let status = res.status();
                let body = axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, cache, body)
            }
        };
        for uri in ["/", "/books/107"] {
            let (status, cache, body) = call(uri).await;
            assert_eq!(
                (status, &body[..]),
                (StatusCode::OK, &b"<html>shell</html>"[..])
            );
            assert_eq!(cache.unwrap(), "no-cache", "{uri}");
        }
        let (status, cache, body) = call("/assets/app-abc.js").await;
        assert_eq!((status, &body[..]), (StatusCode::OK, &b"js"[..]));
        assert_eq!(cache.unwrap(), "public, max-age=31536000, immutable");
        for uri in ["/api/x", "/assets/gone-123.js"] {
            assert_eq!(call(uri).await.0, StatusCode::NOT_FOUND, "{uri}");
        }
        assert_eq!(call("/api/library").await.0, StatusCode::OK);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn webhook_requires_basic_auth_when_set() {
        let state = |auth| AppState::new(db::open(Path::new(":memory:")).unwrap(), auth);
        let send = |state: Shared, auth: Option<&str>| {
            let mut req = Request::post("/api/webhooks/chaptarr");
            if let Some(a) = auth {
                req = req.header(header::AUTHORIZATION, a);
            }
            let req = req.body(Body::empty()).unwrap();
            async move { router(state).oneshot(req).await.unwrap().status() }
        };
        let good = basic_auth("chaptarr", "s3cret");
        let locked = state(Some(good.clone()));
        assert_eq!(
            send(locked.clone(), Some(&good)).await,
            StatusCode::ACCEPTED
        );
        let wrong = basic_auth("chaptarr", "nope");
        for auth in [None, Some(wrong.as_str())] {
            assert_eq!(send(locked.clone(), auth).await, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(send(state(None), None).await, StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn book_endpoints() {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        let books = [
            db::test_book(&["hc:1"], &["/a.epub"], &[]),
            db::test_book(&["hc:2"], &["/b.epub"], &["/b.mp3"]),
        ];
        db::replace_library(&mut conn, &books).unwrap();
        let app = router(AppState::new(conn, None));
        let call = |req: Request<Body>| {
            let app = app.clone();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        let get = |uri: &str| Request::get(uri).body(Body::empty()).unwrap();
        let post = |uri: &str| Request::post(uri).body(Body::empty()).unwrap();
        assert_eq!(call(get("/api/books/2")).await, StatusCode::OK);
        assert_eq!(call(get("/api/books/9")).await, StatusCode::NOT_FOUND);
        assert_eq!(call(get("/api/books/2/map")).await, StatusCode::NOT_FOUND);
        assert_eq!(
            call(post("/api/books/2/process")).await,
            StatusCode::ACCEPTED
        );
        assert_eq!(
            call(post("/api/books/1/process")).await,
            StatusCode::CONFLICT
        );
    }
}
