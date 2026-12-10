//! The client against a fake Chaptarr serving responses recorded from a live
//! instance (trimmed to a few records).

use std::collections::HashMap;

use axum::{
    Router,
    extract::Query,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use chaptarr::{Client, MediaType, pair};

const KEY: &str = "test-key";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn authed(h: &HeaderMap, body: String) -> (StatusCode, String) {
    if h.get("X-Api-Key").is_some_and(|k| k == KEY) {
        (StatusCode::OK, body)
    } else {
        (StatusCode::UNAUTHORIZED, String::new())
    }
}

async fn fake_chaptarr() -> String {
    let app = Router::new()
        .route(
            "/api/v1/book",
            get(|h: HeaderMap| async move { authed(&h, fixture("book.json")) }),
        )
        .route(
            "/api/v1/author",
            get(|h: HeaderMap| async move { authed(&h, fixture("author.json")) }),
        )
        .route(
            "/api/v1/rootfolder",
            get(|h: HeaderMap| async move { authed(&h, fixture("rootfolder.json")) }),
        )
        .route(
            "/api/v1/bookfile",
            get(
                |h: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                    let body = std::fs::read_to_string(format!(
                        "{}/tests/fixtures/bookfile-{}.json",
                        env!("CARGO_MANIFEST_DIR"),
                        q["bookId"]
                    ))
                    .unwrap_or_else(|_| "[]".into());
                    authed(&h, body)
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn reads_and_pairs_recorded_library() {
    let url = fake_chaptarr().await;
    let client = Client::new(&url, KEY);

    let records = client.records().await.unwrap();
    assert_eq!(records.len(), 6);
    let unruly = records.iter().find(|r| r.book.id == 1).unwrap();
    assert_eq!(unruly.author, "David Mitchell");
    assert_eq!(unruly.book.media_type, MediaType::Audiobook);
    assert_eq!(
        unruly.files[0].match_provenance.book_provider_ids,
        ["hc:1100209", "gr:164914762"]
    );
    assert!(
        unruly.files[0]
            .path
            .ends_with("David Mitchell - Unruly.mp3")
    );

    let roots: Vec<String> = client
        .root_folders()
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.path)
        .collect();
    assert_eq!(
        roots,
        ["/data/media/books/ebooks", "/data/media/books/audiobooks"]
    );

    // Unruly has two ebook records with files; the newer one (289, the EPUB) wins.
    let pairs = pair(records);
    assert_eq!(pairs.len(), 3);
    let unruly = pairs
        .iter()
        .find(|p| p.audiobook.as_ref().is_some_and(|a| a.book.id == 1))
        .unwrap();
    let ebook = unruly.ebook.as_ref().unwrap();
    assert_eq!(ebook.book.id, 289);
    assert!(ebook.files[0].path.ends_with(".epub"));
    let jennings = pairs
        .iter()
        .find(|p| p.audiobook.as_ref().is_some_and(|a| a.book.id == 64))
        .unwrap();
    assert!(jennings.ebook.is_none());
}

#[tokio::test]
async fn reports_bad_api_key() {
    let url = fake_chaptarr().await;
    let err = Client::new(&url, "wrong").records().await.unwrap_err();
    assert!(format!("{err:#}").contains("401"), "{err:#}");
}
