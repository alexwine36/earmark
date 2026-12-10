//! read-sync server: syncs the library from Chaptarr and serves it over HTTP.

mod db;

use std::{
    path::{Path, PathBuf},
    str::FromStr,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use chaptarr::{Pair, Record};
use rusqlite::Connection;
use serde::Serialize;
use tokio::sync::Notify;
use types::LibraryBook;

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
        Ok(Self {
            chaptarr_url: required("CHAPTARR_URL")?,
            chaptarr_api_key: required("CHAPTARR_API_KEY")?,
            chaptarr_path_prefix: var("CHAPTARR_PATH_PREFIX").unwrap_or_default(),
            media_path_prefix: var("MEDIA_PATH_PREFIX").unwrap_or_default(),
            data_dir: var("DATA_DIR").unwrap_or_else(|| "data".into()).into(),
            sync_interval: Duration::from_secs(interval),
            port: num("PORT", 8080)?,
        })
    }
}

/// The outcome of library sync, so failures are visible outside the logs.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncStatus {
    /// Unix seconds.
    last_sync_at: Option<u64>,
    last_success_at: Option<u64>,
    last_error: Option<String>,
}

struct AppState {
    db: Mutex<Connection>,
    sync: Mutex<SyncStatus>,
    /// Wakes the sync loop early (webhook).
    trigger: Notify,
}

impl AppState {
    fn new(db: Connection) -> Arc<Self> {
        Arc::new(Self {
            db: Mutex::new(db),
            sync: Mutex::default(),
            trigger: Notify::new(),
        })
    }
}

type Shared = Arc<AppState>;

fn router(state: Shared) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/library", get(library))
        .route("/api/webhooks/chaptarr", post(webhook))
        .with_state(state)
}

async fn health(State(s): State<Shared>) -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "sync": &*s.sync.lock().unwrap() }))
}

async fn library(State(s): State<Shared>) -> Result<Json<Vec<LibraryBook>>, (StatusCode, String)> {
    db::library(&s.db.lock().unwrap())
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// Any Chaptarr event (import, upgrade, delete, rename, test) triggers a full sync.
async fn webhook(State(s): State<Shared>) -> StatusCode {
    s.trigger.notify_one();
    StatusCode::ACCEPTED
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

async fn sync_loop(state: Shared, cfg: Config) {
    let client = chaptarr::Client::new(&cfg.chaptarr_url, &cfg.chaptarr_api_key);
    loop {
        let result = sync(&state, &client, &cfg).await;
        {
            let mut status = state.sync.lock().unwrap();
            status.last_sync_at = Some(now());
            match result {
                Ok(n) => {
                    eprintln!("sync: {n} books");
                    status.last_success_at = status.last_sync_at;
                    status.last_error = None;
                }
                Err(e) => {
                    eprintln!("sync failed: {e:#}");
                    status.last_error = Some(format!("{e:#}"));
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(cfg.sync_interval) => {}
            _ = state.trigger.notified() => {}
        }
    }
}

async fn sync(state: &AppState, client: &chaptarr::Client, cfg: &Config) -> Result<usize> {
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
    db::replace_library(&mut state.db.lock().unwrap(), &books)?;
    Ok(books.len())
}

fn to_book(pair: Pair, map: impl Fn(&str) -> String) -> db::Book {
    let files = |r: &Option<Record>| {
        r.iter()
            .flat_map(|r| &r.files)
            .map(|f| map(&f.path))
            .collect()
    };
    let main = pair.main();
    db::Book {
        id: main.book.foreign_book_id.clone(),
        title: main.book.title.clone(),
        author: main.author.clone(),
        ebook_files: files(&pair.ebook),
        audiobook_files: files(&pair.audiobook),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = Config::from_env()?;
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("creating DATA_DIR {}", cfg.data_dir.display()))?;
    let state = AppState::new(db::open(&cfg.data_dir.join("read-sync.db"))?);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", cfg.port)).await?;
    eprintln!("listening on {}", listener.local_addr()?);
    tokio::spawn(sync_loop(state.clone(), cfg));
    axum::serve(listener, router(state)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    use types::LibraryStatus;

    #[tokio::test]
    async fn serves_library() {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::book("hc:1", &["/b/a.epub"], &[])]).unwrap();
        let res = router(AppState::new(conn))
            .oneshot(Request::get("/api/library").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let books: Vec<LibraryBook> = serde_json::from_slice(&body).unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].id, "hc:1");
        assert_eq!(books[0].status, LibraryStatus::AudiobookMissing);
    }
}
