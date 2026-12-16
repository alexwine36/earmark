//! The Earmark app's native side: which server it talks to, and the `earmark-server://`
//! protocol that forwards the web view's requests there with the API key as
//! `Authorization: Bearer`. The web view can't send that header on `<img>` or `<audio>`, and
//! the server has no CORS, so every request (API, covers, book images, audio) goes through
//! here; the key never reaches a URL. docs/mobile.md has the why.

use std::{fs, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};
use tauri::{
    Manager, State,
    http::{Method, Request, Response, StatusCode, header, response},
};

/// The server the app talks to, and the key it signs in with.
#[derive(Clone, Serialize, Deserialize)]
struct Server {
    url: String,
    key: String,
}

struct Connection {
    /// Where `server` is kept between launches.
    // shortcut: a file in the app's sandbox, not the Keychain; move it there with real sign-in (#92).
    file: PathBuf,
    server: Mutex<Option<Server>>,
    http: reqwest::Client,
}

impl Connection {
    fn current(&self) -> Option<Server> {
        self.server.lock().unwrap().clone()
    }

    fn set(&self, server: Option<Server>) -> Result<(), String> {
        match &server {
            Some(s) => {
                let json = serde_json::to_vec(s).map_err(|e| e.to_string())?;
                fs::create_dir_all(self.file.parent().unwrap()).map_err(|e| e.to_string())?;
                fs::write(&self.file, json).map_err(|e| e.to_string())?;
            }
            None => {
                let _ = fs::remove_file(&self.file);
            }
        }
        *self.server.lock().unwrap() = server;
        Ok(())
    }
}

/// The server's URL, or none before the first run is done.
#[tauri::command]
fn server(c: State<Connection>) -> Option<String> {
    c.current().map(|s| s.url)
}

/// Talks to the server at `url` with `key` from now on. The seam for real sign-in (#92):
/// it ends with a token for this.
#[tauri::command]
fn connect(c: State<Connection>, url: String, key: String) -> Result<(), String> {
    let url = url.trim().trim_end_matches('/').to_owned();
    c.set(Some(Server { url, key }))
}

/// Forgets the server and the key: back to the first run.
#[tauri::command]
fn disconnect(c: State<Connection>) -> Result<(), String> {
    c.set(None)
}

/// The most one response holds: the protocol answers with whole bodies, so an audiobook
/// file is fetched in ranges of this size, never at once.
const CHUNK: u64 = 2 * 1024 * 1024;

/// `range`, a single `bytes=` range, cut to at most `CHUNK` bytes; an open end (`bytes=0-`)
/// gets one. Anything else (a suffix range, several ranges) passes as it is.
fn bounded(range: &str) -> String {
    let parsed = range.strip_prefix("bytes=").and_then(|r| r.split_once('-'));
    if let Some((start, end)) = parsed
        && let Ok(start) = start.parse::<u64>()
        && (end.is_empty() || end.parse::<u64>().is_ok_and(|end| end >= start + CHUNK))
    {
        return format!("bytes={start}-{}", start + CHUNK - 1);
    }
    range.to_owned()
}

/// Lets the page (at `tauri://localhost`) read what this protocol answers.
fn cors(r: response::Builder) -> response::Builder {
    r.header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "*")
        .header(header::ACCESS_CONTROL_ALLOW_METHODS, "*")
        .header(header::ACCESS_CONTROL_EXPOSE_HEADERS, "*")
}

/// A failure the shared HTTP client shows: `{ code, message }`, as the server's are.
fn failure(status: StatusCode, code: &str, message: &str) -> Response<Vec<u8>> {
    let body = serde_json::json!({ "code": code, "message": message });
    cors(Response::builder().status(status))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.to_string().into_bytes())
        .unwrap()
}

/// Sends `req` (`earmark-server://localhost/api/…`) on to the server, signed in, and gives
/// its answer.
async fn forward(c: &Connection, req: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if req.method() == Method::OPTIONS {
        return cors(Response::builder().status(StatusCode::NO_CONTENT))
            .body(Vec::new())
            .unwrap();
    }
    let Some(server) = c.current() else {
        return failure(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Connect to a server first.",
        );
    };
    let path = req.uri().path_and_query().map_or("/", |p| p.as_str());
    let mut out = c
        .http
        .request(req.method().clone(), format!("{}{path}", server.url))
        .bearer_auth(&server.key);
    for name in [header::CONTENT_TYPE, header::ACCEPT] {
        if let Some(v) = req.headers().get(&name) {
            out = out.header(name, v);
        }
    }
    if let Some(range) = req
        .headers()
        .get(header::RANGE)
        .and_then(|r| r.to_str().ok())
    {
        out = out.header(header::RANGE, bounded(range));
    }
    let body = req.into_body();
    if !body.is_empty() {
        out = out.body(body);
    }
    let res = match out.send().await {
        Ok(res) => res,
        Err(e) => {
            let message = format!("The server can't be reached: {e}");
            return failure(StatusCode::BAD_GATEWAY, "unreachable", &message);
        }
    };
    let mut answer = cors(Response::builder().status(res.status()));
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::CACHE_CONTROL,
        header::ETAG,
        header::LAST_MODIFIED,
        header::CONTENT_SECURITY_POLICY,
    ] {
        if let Some(v) = res.headers().get(&name) {
            answer = answer.header(name, v.clone());
        }
    }
    match res.bytes().await {
        Ok(bytes) => answer.body(bytes.into()).unwrap(),
        Err(e) => failure(StatusCode::BAD_GATEWAY, "unreachable", &e.to_string()),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let file = app.path().app_data_dir()?.join("server.json");
            let server = fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok());
            app.manage(Connection {
                file,
                server: Mutex::new(server),
                http: reqwest::Client::new(),
            });
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("earmark-server", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(forward(&app.state::<Connection>(), req).await);
            });
        })
        .invoke_handler(tauri::generate_handler![server, connect, disconnect])
        .run(tauri::generate_context!())
        .expect("error while running Earmark");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_cuts_long_and_open_ranges_to_a_chunk() {
        let last = CHUNK - 1;
        assert_eq!(bounded("bytes=0-"), format!("bytes=0-{last}"));
        assert_eq!(bounded("bytes=0-99999999"), format!("bytes=0-{last}"));
        assert_eq!(bounded("bytes=10-20"), "bytes=10-20");
        assert_eq!(bounded("bytes=-500"), "bytes=-500");
        assert_eq!(bounded("bytes=0-1,5-9"), "bytes=0-1,5-9");
    }
}
