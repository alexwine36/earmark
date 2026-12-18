//! Earmark server: scans the library folders, processes books with its worker,
//! and serves both over HTTP.

mod admin;
mod auth;
mod covers;
mod db;
mod mobile;
mod oidc;
mod reader;
mod scan;
mod worker;

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    str::FromStr,
    sync::{Arc, Mutex, MutexGuard, atomic::AtomicBool},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use axum::{
    Extension, Json, Router,
    extract::{Path as UrlPath, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, delete, get, patch, post, put},
};
use library::{Book, Item};
use rusqlite::Connection;
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::Notify,
};
use tower_http::services::{ServeDir, ServeFile};
use types::{Health, LibraryBook, ScanStatus};

/// Config comes from the environment only.
struct Config {
    /// The folders holding the ebooks and audiobooks.
    library_dirs: Vec<PathBuf>,
    data_dir: PathBuf,
    scan_interval: Duration,
    port: u16,
    /// The web app's build (`apps/web/dist/client`).
    web_dir: PathBuf,
    worker: worker::Config,
    auth: auth::Config,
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
        let dirs = var("LIBRARY_DIRS").context(
            "LIBRARY_DIRS must be set: the folders holding your ebooks and audiobooks, \
             separated by ':'",
        )?;
        let library_dirs: Vec<PathBuf> = std::env::split_paths(&dirs)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        ensure!(!library_dirs.is_empty(), "LIBRARY_DIRS names no folder");
        let interval = num("SCAN_INTERVAL_SECS", 300)?;
        ensure!(interval > 0, "SCAN_INTERVAL_SECS must be above 0");
        let engine = var("ENGINE").unwrap_or_else(|| "whisper-cpp".into());
        ensure!(
            engine::AVAILABLE.contains(&engine.as_str()),
            "ENGINE {engine:?} isn't compiled in; available: {:?}",
            engine::AVAILABLE
        );
        Ok(Self {
            library_dirs,
            data_dir: data_dir(),
            scan_interval: Duration::from_secs(interval),
            port: num("PORT", 8080)?,
            web_dir: var("WEB_DIR").unwrap_or_else(|| "/app/web".into()).into(),
            worker: worker::Config {
                engine,
                model: var("MODEL").unwrap_or_else(|| "base.en".into()),
                workers: num("WORKERS", 1)?,
                dense: auth::flag("DENSE_PASS", true)?,
                max_load: num("DENSE_MAX_LOAD", 0.5)?,
            },
            auth: auth::Config::from_env()?,
        })
    }
}

fn data_dir() -> PathBuf {
    var("DATA_DIR").unwrap_or_else(|| "data".into()).into()
}

struct AppState {
    db: Mutex<Connection>,
    scan: Mutex<ScanStatus>,
    /// The copies the last scan found, with their metadata; `None` before the first scan.
    /// Locked before `db` when both are.
    items: Mutex<Option<Vec<Item>>>,
    /// Wakes the scan loop early (`POST /api/library/scan`).
    trigger: Notify,
    /// Set once the server is shutting down: the workers take no more work.
    stop: tokio::sync::watch::Sender<bool>,
    /// The last few books read, parsed, least recently used first (`reader::PARSED`).
    content: tokio::sync::Mutex<Vec<Arc<reader::Content>>>,
    /// `DATA_DIR/covers`: the covers' resized images, one folder per book.
    covers: PathBuf,
    /// Held while covers are updated, so a review's update and the scan's don't overlap.
    covering: Mutex<()>,
    /// Whether an update of covers is already waiting on `covering` (`covers::update_soon`).
    cover_waiting: AtomicBool,
    /// The books as last matched, with their ids: what `covers::update` looks at.
    matched: Mutex<Arc<Vec<(db::BookId, Book)>>>,
    auth: auth::Auth,
    /// The workers' settings, once they start.
    worker: std::sync::OnceLock<worker::Config>,
}

impl AppState {
    fn new(db: Connection, covers: PathBuf, auth: auth::Config) -> Arc<Self> {
        Arc::new(Self {
            db: Mutex::new(db),
            scan: Mutex::default(),
            items: Mutex::default(),
            trigger: Notify::new(),
            stop: tokio::sync::watch::Sender::new(false),
            content: tokio::sync::Mutex::default(),
            covers,
            covering: Mutex::default(),
            cover_waiting: AtomicBool::default(),
            matched: Mutex::default(),
            auth: auth::Auth::new(auth),
            worker: std::sync::OnceLock::new(),
        })
    }

    fn matched(&self) -> Arc<Vec<(db::BookId, Book)>> {
        self.matched.lock().expect("matched lock poisoned").clone()
    }

    fn set_matched(&self, ids: Vec<db::BookId>, books: Vec<Book>) {
        *self.matched.lock().expect("matched lock poisoned") =
            Arc::new(ids.into_iter().zip(books).collect());
    }

    fn items(&self) -> MutexGuard<'_, Option<Vec<Item>>> {
        self.items.lock().expect("items lock poisoned")
    }

    fn stopping(&self) -> bool {
        *self.stop.borrow()
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // Poisoned only if a thread panicked inside a query: a bug, not a runtime failure.
        self.db.lock().expect("database lock poisoned")
    }
}

type Shared = Arc<AppState>;

/// The public routes, then the rest behind the auth layer: a new route is private unless
/// it's added to the public ones. One Origin check covers both.
fn router(state: Shared) -> Router {
    let public = Router::new()
        .route("/api/health", get(health))
        .route("/api/auth", get(auth::status))
        .route("/api/auth/setup", post(auth::setup))
        .route("/api/auth/sign-in", post(auth::sign_in))
        .route("/api/auth/sign-out", post(auth::sign_out))
        .route("/api/auth/oidc/start", get(oidc::start))
        .route("/api/auth/oidc/callback", get(oidc::callback))
        .route("/api/auth/mobile/start", get(mobile::start))
        .route(
            "/api/auth/mobile/pending/{id}",
            get(mobile::pending).post(mobile::confirm),
        )
        .route("/api/auth/mobile/sign-in", post(mobile::sign_in))
        .route("/api/auth/mobile/token", post(mobile::token));
    let private = Router::new()
        .route("/api/library", get(library))
        .route("/api/library/scan", post(scan::trigger))
        .route("/api/library/decisions", get(scan::decisions))
        .route("/api/library/decisions/undo", post(scan::undo))
        .route("/api/books/{id}", get(book))
        .route("/api/books/{id}/map", get(reader::map))
        .route("/api/books/{id}/process", post(process))
        .route("/api/books/{id}/confirm", post(scan::confirm))
        .route("/api/books/{id}/split", post(scan::split))
        .route("/api/books/{id}/choose", post(scan::choose))
        .route("/api/books/{id}/pair", post(scan::pair))
        .route("/api/books/{id}/join", post(scan::join))
        .route("/api/books/{id}/content", get(reader::content))
        .route("/api/books/{id}/search", get(reader::search))
        .route("/api/books/{id}/assets/{*href}", get(reader::asset))
        .route("/api/books/{id}/audio/{n}", get(reader::audio))
        .route("/api/books/{id}/cover/{size}", get(covers::cover))
        .route(
            "/api/books/{id}/position",
            get(reader::position)
                .put(reader::save_position)
                .delete(reader::forget_position),
        )
        .route(
            "/api/books/{id}/finished",
            put(reader::finish).delete(reader::unfinish),
        )
        .route(
            "/api/books/{id}/bookmarks",
            get(reader::bookmarks).post(reader::create_bookmark),
        )
        .route(
            "/api/books/{id}/bookmarks/{bookmark}",
            put(reader::set_bookmark_note).delete(reader::delete_bookmark),
        )
        .route("/api/me/preferences/{key}", put(auth::save_preference))
        .route(
            "/api/me/keys",
            get(auth::api_keys).post(auth::create_api_key),
        )
        .route("/api/me/keys/{id}", delete(auth::revoke_api_key))
        .route("/api/me/oidc/connect", get(oidc::connect))
        .route("/api/me/devices", get(mobile::devices))
        .route("/api/me/devices/{id}", delete(mobile::revoke_device))
        .route("/api/me/devices/pair", post(mobile::pair))
        .route("/api/admin/audit", get(admin::audit_log))
        .route("/api/admin/jobs", get(admin::jobs))
        .route(
            "/api/admin/users",
            get(admin::users).post(admin::create_user),
        )
        .route(
            "/api/admin/users/{id}",
            patch(admin::change_user).delete(admin::delete_user),
        )
        .route("/api/admin/users/{id}/password", put(admin::set_password))
        .route("/api/admin/users/{id}/oidc", delete(admin::unlink_oidc))
        .route(
            "/api/admin/users/{id}/devices",
            delete(admin::revoke_devices),
        )
        // Unknown API paths stay 404 instead of falling through to the web app; signed out,
        // 401, which says nothing about which paths exist.
        .route("/api/{*rest}", any(StatusCode::NOT_FOUND))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_user,
        ));
    public
        .merge(private)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::check_origin,
        ))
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

/// Public, for the Docker `HEALTHCHECK`; the scan only for a signed-in caller, since it
/// names the library's folders.
async fn health(State(s): State<Shared>, headers: HeaderMap) -> Json<Health> {
    let signed_in = matches!(auth::caller(&s, &headers), Ok(Some(_)));
    Json(Health {
        ok: true,
        // The image's version when built as one (Dockerfile), else this crate's.
        version: var("EARMARK_VERSION").unwrap_or_else(|| env!("CARGO_PKG_VERSION").into()),
        scan: signed_in.then(|| s.scan.lock().expect("scan lock poisoned").clone()),
    })
}

type ApiError = (StatusCode, String);

fn internal(e: impl std::fmt::Display) -> ApiError {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))
}

fn not_found() -> ApiError {
    (StatusCode::NOT_FOUND, "no such book".into())
}

/// A short hex hash of `v`. Not stable across Rust releases: only for cache validators.
pub fn hash_hex(v: impl Hash) -> String {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    format!("{:016x}", h.finish())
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

async fn library(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
) -> Result<Json<Vec<LibraryBook>>, ApiError> {
    db::library(&s.db(), user.id).map(Json).map_err(internal)
}

/// A book's status, processing progress and audio durations.
async fn book(
    State(s): State<Shared>,
    Extension(user): Extension<db::User>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<Json<types::BookDetail>, ApiError> {
    // Probes the audio and its chapters if nothing has yet; the book still shows without.
    let probed = match reader::audio_files(&s, id).await {
        Ok(files) if !files.is_empty() => reader::audio_chapters(&s, id, files).await.map(drop),
        other => other.map(drop),
    };
    let detail = db::book(&s.db(), user.id, id)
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
    _: auth::Admin,
    State(s): State<Shared>,
    UrlPath(id): UrlPath<db::BookId>,
) -> Result<StatusCode, ApiError> {
    match db::requeue(&mut s.db(), id).map_err(internal)? {
        db::Requeue::Queued => Ok(StatusCode::ACCEPTED),
        db::Requeue::NotFound => Err(not_found()),
        db::Requeue::NotPaired => Err((
            StatusCode::CONFLICT,
            "the book needs both the ebook and the audiobook, with no review pending".into(),
        )),
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn main() -> Result<()> {
    // `.env` in the working directory or a parent; variables already set win. Loaded before
    // the runtime starts any thread, since it sets the process environment.
    if let Err(e) = dotenvy::dotenv()
        && !e.not_found()
    {
        return Err(e).context("reading .env");
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "reset-password") {
        return auth::reset_password(&db_path(&data_dir())?, &args[1..]);
    }
    let rt = tokio::runtime::Runtime::new()?;
    let served = rt.block_on(serve(Config::from_env()?));
    // Exits without waiting for a scan in progress: it writes nothing once the database
    // is closed.
    rt.shutdown_background();
    served?;
    // Skips C++ static destructors, as `exit` would run them: ggml's Metal device aborts
    // in its own while a worker's engine is loaded (exit 134). The database is closed,
    // and the logs are unbuffered.
    // SAFETY: `_exit` only ends the process; nothing after it runs.
    unsafe { libc::_exit(0) }
}

async fn serve(cfg: Config) -> Result<()> {
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("creating DATA_DIR {}", cfg.data_dir.display()))?;
    let conn = db::open(&db_path(&cfg.data_dir)?)?;
    db::dense_pass(&conn, cfg.worker.dense)?;
    let state = AppState::new(conn, cfg.data_dir.join("covers"), cfg.auth);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", cfg.port)).await?;
    // `docker stop` sends SIGTERM, then kills the server 10 s later.
    let mut term = signal(SignalKind::terminate())?;
    let mut int = signal(SignalKind::interrupt())?;
    eprintln!("listening on {}", listener.local_addr()?);
    let base = state.auth.config.origin.clone();
    auth::bootstrap(
        &state,
        &base.unwrap_or_else(|| format!("http://<this server>:{}", cfg.port)),
    )?;
    if let Some(o) = &state.auth.oidc {
        let (redirect, after_logout) = (o.config.redirect_uri(), o.config.after_logout_uri());
        eprintln!(
            "OIDC: register the redirect URI {redirect} and the post-logout URI {after_logout} \
             at the provider"
        );
        let state = state.clone();
        // In the background: a provider that's down doesn't hold up the start.
        tokio::spawn(async move {
            if let Some(o) = &state.auth.oidc {
                o.discover().await;
            }
        });
    }
    if state.auth.config.disabled {
        tokio::spawn(async {
            // The first tick is now: at start, then hourly.
            let mut hourly = tokio::time::interval(Duration::from_secs(3600));
            loop {
                hourly.tick().await;
                eprintln!(
                    "WARNING: AUTH_DISABLED=true: anyone who can reach this server can read, \
                     change and delete everything. Use it only on a trusted network."
                );
            }
        });
    }
    // Without a writable model cache a model can't download: each book then stops once,
    // needing attention with the reason, and Sync again recovers it once the cache is fixed.
    // A read-only cache that already holds the model still works, so this only warns.
    let cache = engine::model_cache();
    if let Err(e) = writable(&cache) {
        eprintln!(
            "warning: {e:#}. Unless the model is already there, processing will fail: make {} \
             writable by the server's user (or set HF_HOME to a folder that is).",
            cache.display()
        );
    }
    // Engine work is blocking, so the worker runs on its own threads.
    worker::spawn(state.clone(), cfg.worker.clone());
    let app = app(state.clone(), &cfg.web_dir);
    tokio::spawn(scan::run(
        state.clone(),
        cfg.library_dirs,
        cfg.scan_interval,
    ));
    tokio::spawn({
        let state = state.clone();
        async move {
            loop {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                }
                if state.stopping() {
                    eprintln!("stopping now");
                    std::process::exit(130);
                }
                eprintln!("shutting down (again to stop at once)");
                state.stop.send_replace(true);
            }
        }
    });
    let stopped = || {
        let mut stop = state.stop.subscribe();
        async move {
            stop.wait_for(|s| *s).await.ok();
        }
    };
    tokio::select! {
        served = axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(stopped()) => served?,
        // A response still streaming (audio) after a moment is cut off.
        () = async {
            stopped().await;
            tokio::time::sleep(Duration::from_secs(3)).await;
        } => {}
    }
    // A chunk still running is dropped: its job is queued again, the attempt not counted,
    // and redone at the next start. Closing checkpoints the WAL into the database file.
    let conn = std::mem::replace(&mut *state.db(), Connection::open_in_memory()?);
    db::release_leases(&conn, Some(now()))?;
    conn.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Creates `dir` if it's missing and checks a file can be written in it.
fn writable(dir: &Path) -> Result<()> {
    let probe = dir.join(".earmark-write-check");
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&probe, ""))
        .and_then(|()| std::fs::remove_file(&probe))
        .with_context(|| format!("the model cache {} isn't writable", dir.display()))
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

    /// A chunk job is running (its model download hangs) when `signal` comes: the server
    /// exits in seconds, and the job is queued again without using an attempt.
    async fn stops_with_a_job_running(signal: &str) {
        let dir = std::env::temp_dir().join(format!("earmark-stop-{}", std::process::id()));
        let (books, data) = (dir.join("books"), dir.join("data"));
        std::fs::create_dir_all(&books).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        // A server that takes the download's connection and never answers.
        let hang = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // SAFETY: nextest runs each test in its own process, and no other thread runs yet.
        unsafe {
            std::env::set_var("HF_HOME", dir.join("hf"));
            std::env::set_var(
                "HF_ENDPOINT",
                format!("http://{}", hang.local_addr().unwrap()),
            );
        }
        let db = db_path(&data).unwrap();
        let (epub, mp3) = (books.join("a.epub"), books.join("a.mp3"));
        {
            let mut conn = db::open(&db).unwrap();
            // Its files are gone, so the scan keeps the book rather than read an empty folder.
            let book = db::test_book("a", &[epub.to_str().unwrap()], &[mp3.to_str().unwrap()]);
            db::replace_library(&mut conn, &[book]).unwrap();
            let c = db::claim_book(&conn, now(), 600).unwrap().unwrap();
            let spec = pipeline::BookSpec {
                engine: "whisper-cpp".into(),
                model: "tiny.en".into(),
                language: "en".into(),
                epub: epub.display().to_string(),
                audio: vec![pipeline::AudioFile {
                    path: mp3.display().to_string(),
                    ms: 60_000,
                }],
            };
            db::save_plan(&mut conn, &c, &spec, &[0], 10_000).unwrap();
        }
        let server = tokio::spawn(serve(Config {
            library_dirs: vec![books],
            data_dir: data,
            scan_interval: Duration::from_secs(300),
            port: 0,
            web_dir: dir.join("web"),
            worker: worker::Config {
                engine: "whisper-cpp".into(),
                model: "tiny.en".into(),
                workers: 1,
                dense: false,
                max_load: 0.5,
            },
            auth: auth::Config::off(),
        }));
        let job = Connection::open(&db).unwrap();
        let state = || -> (String, i64) {
            job.query_row("SELECT state, attempts FROM jobs", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap()
        };
        let leasing = std::time::Instant::now();
        while state().0 != "leased" {
            assert!(leasing.elapsed() < Duration::from_secs(10), "never leased");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let stopping = std::time::Instant::now();
        let kill = std::process::Command::new("kill")
            .args([signal, &std::process::id().to_string()])
            .status()
            .unwrap();
        assert!(kill.success());
        tokio::time::timeout(Duration::from_secs(10), server)
            .await
            .expect("still running 10 s after the signal")
            .unwrap()
            .unwrap();
        assert!(
            stopping.elapsed() < Duration::from_secs(5),
            "{:?}",
            stopping.elapsed()
        );
        assert_eq!(state(), ("queued".into(), 0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sigterm_with_a_job_running() {
        stops_with_a_job_running("-TERM").await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sigint_with_a_job_running() {
        stops_with_a_job_running("-INT").await;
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

    #[test]
    fn an_unwritable_model_cache_is_named() {
        let dir = std::env::temp_dir().join(format!("earmark-cache-{}", std::process::id()));
        let cache = dir.join("hf/hub");
        writable(&cache).unwrap();
        assert!(cache.is_dir());
        let lock = Lock::new(&cache, 0);
        if lock.locked() {
            let err = format!("{:#}", writable(&cache).unwrap_err());
            assert!(err.contains(&cache.display().to_string()), "{err}");
        }
        drop(lock);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn serves_library() {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book("a", &["/b/a.epub"], &[])]).unwrap();
        let res = router(AppState::new(conn, PathBuf::new(), auth::Config::off()))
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
        assert_eq!(books[0].status, LibraryStatus::EbookOnly);
    }

    /// Takes every permission off a file or folder until dropped, so a test that fails still
    /// gives them back. False from `locked` when the lock doesn't hold (root reads anything).
    pub struct Lock(PathBuf, std::fs::Permissions);

    impl Lock {
        pub fn new(path: &Path, mode: u32) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let was = std::fs::metadata(path).unwrap().permissions();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
            Self(path.into(), was)
        }

        pub fn locked(&self) -> bool {
            std::fs::File::open(&self.0).is_err()
        }
    }

    impl Drop for Lock {
        fn drop(&mut self) {
            std::fs::set_permissions(&self.0, self.1.clone()).ok();
        }
    }

    /// A zip of `files` (name, contents) at `path`.
    pub fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }

    /// An EPUB of two chapters: a heading and `words`, then an image whose bytes are `png`.
    pub fn tiny_epub(path: &Path, words: &str, png: &[u8]) {
        let c1 = format!("<html><body><h1>One</h1><p>{words}</p></body></html>");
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
                c1.as_bytes(),
            ),
            (
                "OEBPS/c2.xhtml",
                br#"<html><body><p><img src="img/a.png" alt="A map"/></p></body></html>"#,
            ),
            ("OEBPS/img/a.png", png),
        ];
        write_zip(path, &files);
    }

    #[tokio::test]
    async fn reader_endpoints() {
        use types::{BlockKind, ContentBlock, Mode, Place, Position};
        let dir = std::env::temp_dir().join(format!("earmark-reader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (epub, mp3) = (dir.join("b.epub"), dir.join("b.mp3"));
        tiny_epub(&epub, "First words.", b"PNGDATA");
        std::fs::write(&mp3, b"ID3audio").unwrap();
        let (epub, mp3) = (epub.to_str().unwrap(), mp3.to_str().unwrap());
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book("b", &[epub], &[mp3])]).unwrap();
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
        let state = AppState::new(conn, PathBuf::new(), auth::Config::off());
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
        let (status, _, body, _) = call(get("/api/books/1/search?q=FIRST%20word")).await;
        assert_eq!(status, StatusCode::OK);
        let hits: Vec<types::SearchHit> = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            (hits[0].block_id.as_str(), hits[0].hit.as_str()),
            (blocks[1].id.as_str(), "First word")
        );
        let long = format!("/api/books/1/search?q={}", "a".repeat(201));
        assert_eq!(call(get(&long)).await.0, StatusCode::BAD_REQUEST);
        assert_eq!(
            call(get("/api/books/9/search?q=first")).await.0,
            StatusCode::NOT_FOUND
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
        // ffprobe can't read the file: its chapters aren't kept, so the next open tries again.
        assert_eq!(detail.audio_chapters, []);
        let stored = db::audio(&state.db(), db::BookId(1)).unwrap().unwrap();
        assert!(stored.chapters.is_none());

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
                    skipped: false,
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
            place: Some(Place {
                chapter: Some("One".into()),
                chapter_left_ms: Some(60_000),
            }),
            rate: Some(1.5),
            paused_at: Some(1_765_000_000_500),
        };
        let put = |uri: &str, p: &Position| {
            Request::put(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(p).unwrap()))
                .unwrap()
        };
        assert_eq!(
            call(put("/api/books/1/position", &p)).await.0,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            call(put("/api/books/9/position", &p)).await.0,
            StatusCode::NOT_FOUND
        );
        // A speed the browser would refuse is refused here instead.
        let fast = Position {
            rate: Some(100.0),
            updated_at: p.updated_at + 1,
            ..p.clone()
        };
        assert_eq!(
            call(put("/api/books/1/position", &fast)).await.0,
            StatusCode::BAD_REQUEST
        );
        let (_, _, body, _) = call(get("/api/books/1/position")).await;
        assert_eq!(serde_json::from_slice::<Position>(&body).unwrap(), p);
        let (_, _, body, _) = call(get("/api/library")).await;
        let listed = &serde_json::from_slice::<Vec<LibraryBook>>(&body).unwrap()[0];
        assert_eq!(listed.progress, 25);
        // The place the client saved, for the library's words.
        assert_eq!(listed.place, p.place);
        // How far through the text, kept for when there's no audio to time it.
        let text_pct: Option<usize> = state
            .db()
            .query_row(
                "SELECT text_pct FROM positions WHERE book_id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // Through the end of block 1: the text was parsed when the client loaded it.
        assert_eq!(text_pct, Some(200 / blocks.len()));

        // Finished, then "not started": unopened again.
        let library = || async {
            let (_, _, body, _) = call(get("/api/library")).await;
            serde_json::from_slice::<Vec<LibraryBook>>(&body).unwrap()[0].clone()
        };
        let done = call(
            Request::put("/api/books/1/finished")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .0;
        assert_eq!(done, StatusCode::NO_CONTENT);
        assert!(library().await.finished_at.is_some());
        let gone = call(
            Request::delete("/api/books/1/position")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .0;
        assert_eq!(gone, StatusCode::NO_CONTENT);
        let book = library().await;
        assert_eq!((book.finished_at, book.opened_at), (None, None));
        let missing = call(
            Request::put("/api/books/9/finished")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .0;
        assert_eq!(missing, StatusCode::NOT_FOUND);
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn serves_the_web_app_with_spa_fallback() {
        let dir = std::env::temp_dir().join(format!("earmark-web-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("_shell.html"), "<html>shell</html>").unwrap();
        std::fs::write(dir.join("assets/app-abc.js"), "js").unwrap();
        let app = app(
            AppState::new(
                db::open(Path::new(":memory:")).unwrap(),
                PathBuf::new(),
                auth::Config::off(),
            ),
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
    async fn book_endpoints() {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        let books = [
            db::test_book("hc", &["/a.epub"], &[]),
            db::test_book("hc", &["/b.epub"], &["/b.mp3"]),
        ];
        db::replace_library(&mut conn, &books).unwrap();
        let state = AppState::new(conn, PathBuf::new(), auth::Config::off());
        let app = router(state.clone());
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

    /// A folder the scan can't read keeps its books (ids, positions) as they were, and
    /// doesn't stop the rest of the library from being scanned.
    #[test]
    fn an_unreadable_folder_keeps_its_books() {
        let root = std::env::temp_dir().join(format!("earmark-unread-{}", std::process::id()));
        let (open, locked, listed) = (root.join("open"), root.join("locked"), root.join("listed"));
        for dir in [&open, &locked, &listed] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(open.join("A.m4b"), "a").unwrap();
        std::fs::write(locked.join("B.m4b"), "b").unwrap();
        // Its link outside is the same file, before and while the folder can't be read.
        std::fs::hard_link(locked.join("B.m4b"), open.join("B.m4b")).unwrap();
        for f in ["D.m4b", "E.m4b"] {
            std::fs::write(listed.join(f), f).unwrap();
        }
        let state = AppState::new(
            db::open(Path::new(":memory:")).unwrap(),
            root.with_extension("covers"),
            auth::Config::off(),
        );
        let roots = [root.clone()];
        assert_eq!(scan::scan(&state, &roots).unwrap().0, 4);
        let library = || -> Vec<(String, String)> {
            let mut l: Vec<_> = db::library(&state.db(), db::FIRST_ADMIN)
                .unwrap()
                .into_iter()
                .map(|b| (b.title, b.id))
                .collect();
            l.sort();
            l
        };
        let b = library()[1].1.parse().map(db::BookId).unwrap();
        let at = types::Position {
            block_id: "p1".into(),
            ms: 5,
            mode: types::Mode::Listen,
            updated_at: 1,
            place: None,
            rate: None,
            paused_at: None,
        };
        assert!(db::save_position(&state.db(), db::FIRST_ADMIN, b, &at, None).unwrap());
        let before = library();

        // Unreadable, and listed but not searchable (its files can't be read).
        let locks = [Lock::new(&locked, 0o000), Lock::new(&listed, 0o444)];
        if !locks[0].locked() {
            eprintln!("skipped: running as root");
            return;
        }
        std::fs::write(open.join("C.m4b"), "c").unwrap();
        let (n, mut unread) = scan::scan(&state, &roots).unwrap();
        unread.sort();
        let paths = [&listed, &locked].map(|p| p.display().to_string());
        assert_eq!((n, unread), (5, paths.to_vec()));
        let after = library();
        assert!(before.iter().all(|b| after.contains(b)), "{after:?}");
        assert_eq!(after[2].0, "C");
        assert_eq!(
            db::position(&state.db(), db::FIRST_ADMIN, b).unwrap(),
            Some(Some(at))
        );
        // After a restart nothing says what was there, so the scan fails instead.
        *state.items() = None;
        assert!(scan::scan(&state, &roots).is_err());
        assert_eq!(library(), after);
        drop(locks);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A hardlink of a file already scanned (another downloader's copy) is the same file:
    /// the book keeps its id, the path it used and the user's pairing, with no copies to
    /// choose between; and still does after that path is removed, across a restart.
    #[test]
    fn a_hardlink_is_one_file_not_two_copies() {
        let root = std::env::temp_dir().join(format!("earmark-links-{}", std::process::id()));
        let ebook = root.join("e/Alpha.epub");
        let (used, link) = (root.join("z/Zulu.m4b"), root.join("a/Zulu.m4b"));
        for dir in ["a", "e", "z"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(&ebook, "e").unwrap();
        std::fs::write(&used, "a").unwrap();
        let s = |p: &Path| p.to_str().unwrap().to_string();
        let state = AppState::new(
            db::open(Path::new(":memory:")).unwrap(),
            root.with_extension("covers"),
            auth::Config::off(),
        );
        // Titles this far apart pair only because the user said so.
        let paired = library::Decision::Pair {
            ebook: s(&ebook),
            audiobook: s(&used),
        };
        let paired = types::Action {
            kind: types::ReviewAction::Pair,
            decisions: vec![paired],
        };
        db::save_decisions(&mut state.db(), &[paired]).unwrap();
        let roots = [root.clone()];
        assert_eq!(scan::scan(&state, &roots).unwrap().0, 1);
        let id = db::library(&state.db(), db::FIRST_ADMIN).unwrap()[0]
            .id
            .clone();
        let at = types::Position {
            block_id: "p1".into(),
            ms: 5,
            mode: types::Mode::Listen,
            updated_at: 1,
            place: None,
            rate: None,
            paused_at: None,
        };
        let book_id = id.parse().map(db::BookId).unwrap();
        assert!(db::save_position(&state.db(), db::FIRST_ADMIN, book_id, &at, None).unwrap());
        let shown = || {
            let books = db::library(&state.db(), db::FIRST_ADMIN).unwrap();
            let b = &books[0];
            let keys: Vec<String> = b.matched.sources.iter().map(|x| x.key.clone()).collect();
            (books.len(), b.id.clone(), keys, b.matched.reasons.clone())
        };

        std::fs::hard_link(&used, &link).unwrap();
        scan::scan(&state, &roots).unwrap();
        // The path in use, though the link's sorts first.
        assert_eq!(shown(), (1, id.clone(), vec![s(&ebook), s(&used)], vec![]));

        // The downloader removes the path kept while the server is down.
        std::fs::remove_file(&used).unwrap();
        *state.items() = None;
        scan::scan(&state, &roots).unwrap();
        assert_eq!(shown(), (1, id, vec![s(&ebook), s(&link)], vec![]));
        assert_eq!(
            db::position(&state.db(), db::FIRST_ADMIN, book_id).unwrap(),
            Some(Some(at))
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// The library page's actions (#80): a sure pair split for good, two copies the matcher
    /// keeps apart joined, both listed, and undone. Positions, bookmarks and when a book was
    /// added follow the books, none lost or doubled.
    #[tokio::test]
    async fn manages_matches_by_hand() {
        use crate::auth::tests::call;
        use types::{Mode, NewBookmark, PairedBy, Position};
        let root = std::env::temp_dir().join(format!("earmark-manage-{}", std::process::id()));
        let franklin_e = root.join("ebooks/Walter Isaacson/Benjamin Franklin.epub");
        let franklin_a = root.join("audiobooks/Walter Isaacson/Benjamin Franklin.m4b");
        let what_if = root.join("ebooks/Randall Munroe/What If.epub");
        let what_if_2 = root.join("ebooks/Randall Munroe/What If 2.epub");
        for epub in [&franklin_e, &what_if, &what_if_2] {
            std::fs::create_dir_all(epub.parent().unwrap()).unwrap();
            tiny_epub(epub, "First words.", b"PNGDATA");
        }
        std::fs::create_dir_all(franklin_a.parent().unwrap()).unwrap();
        std::fs::write(&franklin_a, "a").unwrap();
        let s = |p: &Path| p.to_str().unwrap().to_string();
        let state = AppState::new(
            db::open(Path::new(":memory:")).unwrap(),
            root.with_extension("covers"),
            auth::Config::off(),
        );
        let roots = [root.clone()];
        let rescan = || scan::scan(&state, &roots).unwrap().0;
        assert_eq!(rescan(), 3);
        let app = router(state.clone());
        let user = db::FIRST_ADMIN;
        // The book holding a file.
        let find = |file: &Path| {
            db::library(&state.db(), user)
                .unwrap()
                .into_iter()
                .find(|b| b.matched.sources.iter().any(|x| x.key == s(file)))
                .unwrap()
        };
        let id = |file: &Path| db::BookId(find(file).id.parse().unwrap());
        let keys = |file: &Path| -> Vec<String> {
            find(file)
                .matched
                .sources
                .into_iter()
                .map(|x| x.key)
                .collect()
        };
        let act = |file: &Path, action: &str, extra: serde_json::Value| {
            let b = find(file);
            let mut body = extra;
            body["seen"] = b.matched.sources.iter().map(|x| x.key.clone()).collect();
            let (app, uri) = (app.clone(), format!("/api/books/{}/{action}", b.id));
            async move { call(&app, "POST", &uri, None, Some(body)).await }
        };

        // The scan is sure of Franklin; split anyway, and it stays split.
        assert_eq!(find(&franklin_e).matched.by, Some(PairedBy::TitleAndAuthor));
        let key = serde_json::json!({ "key": s(&franklin_e) });
        assert_eq!(act(&franklin_e, "split", key).await.status, StatusCode::OK);
        assert_eq!(rescan(), 4);

        // Each What If has a reader's place and a bookmark, and was added at its own time.
        let (one, two) = (id(&what_if), id(&what_if_2));
        for (book, at, added) in [(one, 1, 20), (two, 2, 10)] {
            let p = Position {
                block_id: format!("p{at}"),
                ms: 0,
                mode: Mode::Read,
                updated_at: at,
                place: None,
                rate: None,
                paused_at: None,
            };
            let db = state.db();
            assert!(db::save_position(&db, user, book, &p, None).unwrap());
            let mark = NewBookmark {
                block_id: format!("p{at}"),
                ms: None,
                note: None,
            };
            db::create_bookmark(&db, user, book, &mark, 0)
                .unwrap()
                .unwrap();
            db.execute(
                "UPDATE books SET added_at = ?2 WHERE id = ?1",
                rusqlite::params![book, added],
            )
            .unwrap();
        }
        let added = |book: db::BookId| -> i64 {
            state
                .db()
                .query_row("SELECT added_at FROM books WHERE id = ?1", [book], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        let marks = |book: db::BookId| -> Vec<String> {
            db::bookmarks(&state.db(), user, book)
                .unwrap()
                .unwrap_or_default()
                .into_iter()
                .map(|b| b.block_id)
                .collect()
        };

        // Joining needs the other book as shown: a scan may have changed it since.
        let stale = serde_json::json!({ "with": two.0.to_string(), "withSeen": [] });
        let refused = act(&what_if, "join", stale).await;
        assert_eq!(refused.status, StatusCode::CONFLICT);

        // Joined: one book, the lower id, its own copy in use, the newer place, both
        // bookmarks once, added first.
        let with = serde_json::json!({ "with": two.0.to_string(), "withSeen": keys(&what_if_2) });
        let joined = act(&what_if, "join", with).await;
        assert_eq!(joined.status, StatusCode::OK);
        assert_eq!(joined.body, serde_json::json!(one.0.to_string()));
        assert_eq!(rescan(), 3, "and still joined after a rescan");
        let b = find(&what_if);
        assert!(b.matched.reasons.is_empty(), "{:?}", b.matched.reasons);
        assert_eq!(b.matched.sources[0].key, s(&what_if));
        assert_eq!(marks(one), ["p1", "p2"]);
        assert_eq!(added(one), 10);
        let place = db::position(&state.db(), user, one)
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(place.block_id, "p2");

        // Both actions are listed, newest first, each with its decisions.
        let listed = call(&app, "GET", "/api/library/decisions", None, None).await;
        let join = serde_json::json!({ "kind": "join", "a": s(&what_if), "b": s(&what_if_2) });
        let keep =
            serde_json::json!({ "kind": "keep", "keep": s(&what_if), "over": [s(&what_if_2)] });
        let split =
            serde_json::json!({ "kind": "split", "a": s(&franklin_a), "b": s(&franklin_e) });
        let joining = serde_json::json!({ "kind": "join", "decisions": [join, keep] });
        let splitting = serde_json::json!({ "kind": "split", "decisions": [split] });
        assert_eq!(listed.body, serde_json::json!([joining, splitting]));

        // Undone, the matcher decides again: one Undo puts What If 2 back on its own, then
        // Franklin is a pair again. What If keeps its id and every bookmark; nothing is
        // doubled.
        let undo = |action: &serde_json::Value| {
            call(
                &app,
                "POST",
                "/api/library/decisions/undo",
                None,
                Some(action.clone()),
            )
        };
        assert_eq!(undo(&joining).await.status, StatusCode::NO_CONTENT);
        assert_eq!(rescan(), 4, "What If 2 on its own");
        assert_ne!(id(&what_if_2), one);
        assert_eq!(undo(&splitting).await.status, StatusCode::NO_CONTENT);
        assert_eq!(rescan(), 3);
        assert_eq!(id(&what_if), one);
        assert_eq!(marks(one), ["p1", "p2"]);
        assert!(marks(id(&what_if_2)).is_empty());
        assert_eq!(find(&franklin_e).matched.by, Some(PairedBy::TitleAndAuthor));
        assert_eq!(
            call(&app, "GET", "/api/library/decisions", None, None)
                .await
                .body,
            serde_json::json!([])
        );
        // Undoing what isn't listed any more (another tab undid it) is a 409: load again.
        assert_eq!(undo(&joining).await.status, StatusCode::CONFLICT);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A tree laid out like Shelfmark's, with no metadata (the audio isn't real), so books
    /// are matched by their names; then the review endpoints and rescans.
    #[tokio::test]
    #[expect(
        clippy::await_holding_lock,
        reason = "holds `covering` to show a review doesn't wait on a cover pass"
    )]
    async fn scans_folders_and_takes_review_decisions() {
        use types::{MatchState, Source};
        let root = std::env::temp_dir().join(format!("earmark-scan-{}", std::process::id()));
        let franklin_e =
            root.join("ebooks/Walter Isaacson/Benjamin Franklin_ An American Life.epub");
        let franklin_loose =
            root.join("audiobooks/Walter Isaacson/Benjamin Franklin_ An American Life.m4b");
        let franklin_nested = root.join("audiobooks/Walter Isaacson/Walter Isaacson/Benjamin Franklin An American Life/Walter Isaacson - Benjamin Franklin An American Life.m4b");
        let etym = root.join("audiobooks/Mark Forsyth/Mark Forsyth/The Etymologicon/Mark Forsyth - The Etymologicon.m4b");
        let eloquence = root.join("ebooks/Mark Forsyth/Mark Forsyth/The Elements of Eloquence How to Turn the Perfect English Phrase/Mark Forsyth - The Elements of Eloquence How to Turn the Perfect English Phrase.epub");
        let junk = [
            root.join("audiobooks/@eaDir/x.m4b"),
            root.join("audiobooks/.DS_Store"),
        ];
        for (path, body) in [
            (&franklin_loose, "a"),
            (&franklin_nested, "bb"),
            (&etym, "a"),
        ]
        .into_iter()
        .chain(junk.iter().map(|p| (p, "x")))
        {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        for epub in [&franklin_e, &eloquence] {
            std::fs::create_dir_all(epub.parent().unwrap()).unwrap();
            tiny_epub(epub, "First words.", b"PNGDATA");
        }
        // A link up the tree isn't followed, or the scan would never end.
        std::os::unix::fs::symlink(&root, root.join("audiobooks/loop")).unwrap();
        let s = |p: &Path| p.to_str().unwrap().to_string();

        let state = AppState::new(
            db::open(Path::new(":memory:")).unwrap(),
            root.with_extension("covers"),
            auth::Config::off(),
        );
        let roots = [root.clone()];
        assert_eq!(scan::scan(&state, &roots).unwrap().0, 3);
        let app = router(state.clone());
        let call = |method: &str, uri: String, body: Option<serde_json::Value>| {
            let req = Request::builder()
                .method(method)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
                .unwrap();
            let app = app.clone();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        // A review's answer: the id of the book now holding the reviewed one's files.
        let reviewed = |uri: String, body: serde_json::Value| {
            let req = Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            let app = app.clone();
            async move {
                let res = app.oneshot(req).await.unwrap();
                assert_eq!(res.status(), StatusCode::OK);
                let body = axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap();
                serde_json::from_slice::<String>(&body).unwrap()
            }
        };
        let library = || db::library(&state.db(), db::FIRST_ADMIN).unwrap();
        let find = |title: &str| library().into_iter().find(|b| b.title == title).unwrap();
        let franklin = "Benjamin Franklin: An American Life";

        let titles: Vec<(String, LibraryStatus, MatchState)> = library()
            .into_iter()
            .map(|b| (b.title, b.status, b.matched.state))
            .collect();
        assert_eq!(
            titles,
            [
                (
                    franklin.into(),
                    LibraryStatus::Imported,
                    MatchState::NeedsReview
                ),
                (
                    "The Elements of Eloquence How to Turn the Perfect English Phrase".into(),
                    LibraryStatus::EbookOnly,
                    MatchState::Confident
                ),
                (
                    "The Etymologicon".into(),
                    LibraryStatus::AudiobookOnly,
                    MatchState::Confident
                ),
            ]
        );
        let book = find(franklin);
        let used: Vec<&Source> = book.matched.sources.iter().filter(|s| s.in_use).collect();
        assert_eq!(used[1].key, s(&franklin_nested), "the bigger copy");
        assert_eq!(book.matched.reasons, ["2 copies of the audiobook"]);

        let id = book.id.clone();
        let url = |id: &str, action: &str| format!("/api/books/{id}/{action}");
        // The match's keys as a client shows them.
        let seen = |title: &str| -> Vec<String> {
            find(title)
                .matched
                .sources
                .into_iter()
                .map(|x| x.key)
                .collect()
        };
        // A client that saw the book before a scan changed it is refused.
        let stale = serde_json::json!({ "seen": [s(&franklin_e), s(&franklin_nested)] });
        assert_eq!(
            call("POST", url(&id, "confirm"), Some(stale)).await,
            StatusCode::CONFLICT
        );
        assert_eq!(find(franklin).matched.state, MatchState::NeedsReview);
        let shown = serde_json::json!({ "seen": seen(franklin) });
        // Answered while a cover pass runs: covers are updated after, in the background.
        let pass = state.covering.lock().unwrap();
        let answer =
            tokio::time::timeout(Duration::from_secs(5), reviewed(url(&id, "confirm"), shown));
        assert_eq!(answer.await.expect("the review waited on covers"), id);
        drop(pass);
        assert_eq!(find(franklin).status, LibraryStatus::Queued);

        // Split the ebook off: the ebook keeps the id, and the answer is the book left with
        // the copies the user kept, the audiobook.
        let key = || serde_json::json!({ "key": s(&franklin_e), "seen": seen(franklin) });
        let kept = reviewed(url(&id, "split"), key()).await;
        assert_eq!(library().len(), 4);
        assert_eq!(find(franklin).id, id);
        let kept = library().into_iter().find(|b| b.id == kept).unwrap();
        assert_eq!(kept.status, LibraryStatus::AudiobookOnly);
        assert_eq!(find(franklin).status, LibraryStatus::EbookOnly);
        assert_eq!(
            call("POST", url(&id, "split"), Some(key())).await,
            StatusCode::CONFLICT
        );
        // Decisions outlive rescans.
        assert_eq!(scan::scan(&state, &roots).unwrap().0, 4);

        // Pair it back, and choose the other copy.
        let audio = library()
            .into_iter()
            .find(|b| b.status == LibraryStatus::AudiobookOnly && b.title != "The Etymologicon")
            .unwrap();
        // Paired from the audiobook, the newer book: the pair keeps the ebook's lower id, and
        // the answer says so, so the client doesn't reload a book that's gone.
        assert!(audio.id.parse::<i64>().unwrap() > id.parse::<i64>().unwrap());
        let audio_seen: Vec<_> = audio.matched.sources.iter().map(|x| &x.key).collect();
        let with =
            serde_json::json!({ "with": id, "seen": audio_seen, "withSeen": seen(franklin) });
        assert_eq!(reviewed(url(&audio.id, "pair"), with).await, id);
        let pick = serde_json::json!({ "key": s(&franklin_loose), "seen": seen(franklin) });
        assert_eq!(reviewed(url(&id, "choose"), pick).await, id);
        let book = find(franklin);
        assert_eq!(
            (book.id.as_str(), book.status, book.matched.state),
            (id.as_str(), LibraryStatus::Queued, MatchState::Confident)
        );
        assert!(
            book.matched
                .sources
                .iter()
                .any(|x| x.in_use && x.key == s(&franklin_loose))
        );
        assert_eq!(
            call(
                "POST",
                url("99", "confirm"),
                Some(serde_json::json!({ "seen": [] }))
            )
            .await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call("POST", "/api/library/scan".into(), None).await,
            StatusCode::ACCEPTED
        );

        // A copy that's gone leaves its book; the decisions naming it stay, in case it's back.
        let kept = db::decisions(&state.db()).unwrap();
        std::fs::remove_file(&franklin_loose).unwrap();
        assert_eq!(scan::scan(&state, &roots).unwrap().0, 3);
        assert_eq!(find(franklin).matched.state, MatchState::Confident);
        assert_eq!(db::decisions(&state.db()).unwrap(), kept);

        // An empty share (unmounted) keeps its books, even beside one that isn't.
        let audiobooks = root.join("audiobooks");
        std::fs::remove_dir_all(&audiobooks).unwrap();
        std::fs::create_dir_all(&audiobooks).unwrap();
        assert!(scan::scan(&state, &[root.join("ebooks"), audiobooks]).is_err());
        assert_eq!(library().len(), 3);
        std::fs::remove_dir_all(&root).ok();
    }
}
