//! The Earmark app's native side: which server it talks to, its tokens there, and the
//! `earmark-server://` protocol that forwards the web view's requests to the server with the
//! access token as `Authorization: Bearer`. The web view can't send that header on `<img>`
//! or `<audio>`, and the server has no CORS, so every request (API, covers, book images,
//! audio) goes through here; no token reaches a URL or the page. docs/mobile.md has the why.
//!
//! Signing in (docs/auth.md, "Mobile sign-in" and "Pairing with a QR code"): the page hands
//! over a pairing code from the QR code (`pair`), or starts a sign-in in the browser
//! (`browser`) and hands back its code (`finish`). The tokens wait in memory until the user
//! says yes to "Connect to <server> as <user>?" (`keep`), then go to the Keychain.

use std::{
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::Rng as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tauri::{
    AppHandle, Manager, State,
    http::{Method, Request, Response, StatusCode, header, response},
};
use tauri_plugin_opener::OpenerExt as _;

/// The server the app talks to, and its tokens there.
#[derive(Clone, Serialize, Deserialize)]
struct Server {
    url: String,
    access: String,
    refresh: String,
    /// Unix seconds: when the access token stops working.
    expires_at: u64,
    /// Seconds the access token lasts (`expiresIn`); 0 in what an older build kept.
    #[serde(default)]
    lasts: u64,
}

impl Server {
    /// Whether to refresh before sending: within a minute of expiry, or half the token's
    /// life when that is shorter (a 1-minute token refreshes every 30 s, not every request).
    fn due(&self, now: u64) -> bool {
        self.expires_at <= now + (self.lasts / 2).min(60)
    }
}

/// A sign-in the app started in the browser: where, and what proves its code is ours.
struct Started {
    url: String,
    state: String,
    verifier: String,
}

struct Connection {
    /// The server the app is connected to; the Keychain's copy.
    server: Mutex<Option<Server>>,
    /// Signed in, but waiting for the user's yes before it is kept.
    pending: Mutex<Option<Server>>,
    started: Mutex<Option<Started>>,
    /// Held while refreshing: one refresh at a time, as the server asks.
    refreshing: tokio::sync::Mutex<()>,
    http: reqwest::Client,
}

impl Connection {
    fn current(&self) -> Option<Server> {
        self.server.lock().unwrap().clone()
    }

    /// Replaces the connection whose access token is `from` with `to`, unless the app has
    /// connected anew meanwhile (a refresh that ends after a new sign-in mustn't write the old
    /// server back); whether it did.
    fn swap(&self, from: &str, to: Option<Server>) -> bool {
        let mut server = self.server.lock().unwrap();
        if server.as_ref().map(|s| s.access.as_str()) != Some(from) {
            return false;
        }
        if let Err(e) = keychain::save(to.as_ref()) {
            eprintln!("the Keychain refused the tokens: {e}");
        }
        *server = to;
        true
    }

    /// Connects to `server` from now on, or to none, here and in the Keychain.
    fn set(&self, server: Option<Server>) -> Result<(), String> {
        keychain::save(server.as_ref())?;
        *self.server.lock().unwrap() = server;
        Ok(())
    }
}

/// Where the server and its tokens are kept between launches.
#[cfg(target_vendor = "apple")]
mod keychain {
    use security_framework::{
        access_control::{ProtectionMode, SecAccessControl},
        passwords::{
            PasswordOptions, delete_generic_password, generic_password,
            set_generic_password_options,
        },
    };

    use super::Server;

    const SERVICE: &str = "app.earmark.mobile";
    const ACCOUNT: &str = "server";

    pub fn load() -> Option<Server> {
        let bytes = generic_password(PasswordOptions::new_generic_password(SERVICE, ACCOUNT));
        serde_json::from_slice(&bytes.ok()?).ok()
    }

    pub fn save(server: Option<&Server>) -> Result<(), String> {
        let _ = delete_generic_password(SERVICE, ACCOUNT);
        let Some(server) = server else {
            return Ok(());
        };
        let json = serde_json::to_vec(server).map_err(|e| e.to_string())?;
        let mut options = PasswordOptions::new_generic_password(SERVICE, ACCOUNT);
        // After the first unlock, not only while unlocked: a refresh while the phone is
        // locked (an audiobook playing) must still save the new tokens.
        let protection = Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly);
        let access = SecAccessControl::create_with_protection(protection, 0);
        options.set_access_control(access.map_err(|e| e.to_string())?);
        set_generic_password_options(&json, options).map_err(|e| e.to_string())
    }
}

/// No Keychain off Apple: CI builds and tests the crate on Linux.
// shortcut: nothing is kept between launches, store it in the OS's secret store if the app ships off Apple.
#[cfg(not(target_vendor = "apple"))]
mod keychain {
    use super::Server;

    pub fn load() -> Option<Server> {
        None
    }

    pub fn save(_: Option<&Server>) -> Result<(), String> {
        Ok(())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the app calls its device in the server's Settings › Devices.
// shortcut: one name for every iPhone (iOS gives apps no device name without an entitlement); let the user name it when more than one is common.
const DEVICE: &str = "iPhone";

/// Where the browser's sign-in comes back to (the server's `MOBILE_REDIRECT_URIS`).
const REDIRECT: &str = "earmark://auth";

/// The server's address as typed or scanned, as the user is shown it: `scheme://host[:port]`,
/// the host in its ASCII (punycode) form. Anything that could make one address look like
/// another is refused: a user name or password (`https://earmark.example.com@evil.net`),
/// a path, a query or a fragment.
fn server_url(input: &str) -> Result<String, String> {
    let bad = || "That isn't a server address. It looks like https://earmark.example.com.";
    let url = reqwest::Url::parse(input.trim()).map_err(|_| bad())?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    if !plain {
        return Err(bad().into());
    }
    Ok(url.origin().ascii_serialization())
}

/// Whether `a` and `b` are the same, in a time that doesn't tell how much of them is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// The server's tokens answer (`MobileTokens`).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tokens {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
}

/// The server's words for a refused request (`{ code, message }`).
#[derive(Deserialize)]
struct Failure {
    message: String,
}

/// Why the server gave no answer, down to the OS's own words ("No route to host"): reqwest's
/// message alone stops at "error sending request". Shown behind the library's Details.
fn unreachable(e: &reqwest::Error) -> String {
    let causes = std::iter::successors(std::error::Error::source(e), |s| s.source());
    causes.fold(format!("The server can't be reached: {e}"), |why, s| {
        format!("{why}: {s}")
    })
}

/// Trades `grant` at `url`'s token endpoint for a connection. `Err(None)`: the server said
/// no (`401 signed_out`); else why not, to show: unreachable, or the server's own words
/// (`503 oidc_busy`: try again in a minute).
async fn exchange(c: &Connection, url: &str, grant: Value) -> Result<Server, Option<String>> {
    let res = c
        .http
        .post(format!("{url}/api/auth/mobile/token"))
        .json(&grant)
        .send()
        .await
        .map_err(|e| Some(unreachable(&e)))?;
    let status = res.status();
    if status == StatusCode::UNAUTHORIZED {
        return Err(None);
    }
    if !status.is_success() {
        let failure = res.json::<Failure>().await;
        let why = failure.map_or_else(|_| format!("The server answered {status}."), |f| f.message);
        return Err(Some(why));
    }
    let t: Tokens = res.json().await.map_err(|e| Some(e.to_string()))?;
    Ok(Server {
        url: url.to_owned(),
        access: t.access_token,
        refresh: t.refresh_token,
        expires_at: now() + t.expires_in,
        lasts: t.expires_in,
    })
}

/// What the user is asked to say yes to: "Connect to <server> as <username>?".
#[derive(Serialize)]
struct Asked {
    server: String,
    username: String,
}

/// Signs in at `url` with `grant`, and asks who as, for the user to say yes to (`keep`);
/// `refused`: what to say when the server says no.
async fn sign_in(c: &Connection, url: &str, grant: Value, refused: &str) -> Result<Asked, String> {
    let server = exchange(c, url, grant).await;
    let server = server.map_err(|e| e.unwrap_or_else(|| refused.into()))?;
    let res = c
        .http
        .get(format!("{}/api/auth", server.url))
        .bearer_auth(&server.access)
        .send()
        .await
        .map_err(|e| unreachable(&e))?;
    let res = res.error_for_status().map_err(|e| e.to_string())?;
    let auth: Value = res.json().await.map_err(|e| e.to_string())?;
    let asked = Asked {
        server: server.url.clone(),
        username: auth["user"]["username"]
            .as_str()
            .unwrap_or("you")
            .to_owned(),
    };
    let replaced = c.pending.lock().unwrap().replace(server);
    if let Some(old) = replaced {
        let _ = sign_out(c, &old).await;
    }
    Ok(asked)
}

/// Ends the device `server`'s tokens are for, with its own access token.
async fn sign_out(c: &Connection, server: &Server) -> Result<(), String> {
    let url = format!("{}/api/auth/sign-out", server.url);
    let res = c.http.post(url).bearer_auth(&server.access).send().await;
    res.map(drop).map_err(|e| unreachable(&e))
}

/// The server's URL, or none before the first run is done.
#[tauri::command]
fn server(c: State<'_, Connection>) -> Option<String> {
    c.current().map(|s| s.url)
}

/// Signs in at `server` with the pairing code from its QR code: who as, for the user to
/// say yes to (`keep`).
#[tauri::command]
async fn pair(c: State<'_, Connection>, server: String, code: String) -> Result<Asked, String> {
    let url = server_url(&server)?;
    let grant = json!({ "grant": "pair", "code": code, "device": DEVICE });
    let refused = "That code didn't work: it was used, or it expired. Show a new one in Settings › Devices and scan again.";
    sign_in(&c, &url, grant, refused).await
}

/// `n` random bytes, base64url.
fn random(n: usize) -> String {
    let mut bytes = vec![0; n];
    rand::rng().fill(&mut bytes[..]);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Starts signing in at `server` in the browser, which comes back with `earmark://auth`.
#[tauri::command]
fn browser(app: AppHandle, c: State<'_, Connection>, server: String) -> Result<(), String> {
    let url = server_url(&server)?;
    // 32 bytes: a 43-character verifier, as RFC 7636 asks.
    let verifier = random(32);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random(16);
    let start = reqwest::Url::parse_with_params(
        &format!("{url}/api/auth/mobile/start"),
        [
            ("redirect_uri", REDIRECT),
            ("state", &state),
            ("device", DEVICE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .map_err(|e| e.to_string())?;
    *c.started.lock().unwrap() = Some(Started {
        url,
        state,
        verifier,
    });
    app.opener()
        .open_url(start.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// The browser came back with `earmark://auth?code=…&state=…`: who it signed in as, for
/// the user to say yes to (`keep`).
#[tauri::command]
async fn finish(c: State<'_, Connection>, code: String, state: String) -> Result<Asked, String> {
    let again = "The sign-in didn't work. Try again.";
    let started = take_started(&c.started, &state).ok_or(again)?;
    let grant = json!({
        "grant": "code",
        "code": code,
        "state": state,
        "codeVerifier": started.verifier,
    });
    sign_in(&c, &started.url, grant, again).await
}

/// The sign-in this app started in the browser, if `state` is its own; else it is left
/// waiting: a stray `earmark://auth` from some page mustn't cancel it.
fn take_started(started: &Mutex<Option<Started>>, state: &str) -> Option<Started> {
    let mut started = started.lock().unwrap();
    let ours = started.as_ref().is_some_and(|s| same(&s.state, state));
    if ours { started.take() } else { None }
}

/// The user said yes: the app is connected to the server it signed in at. The device it
/// was connected as before is signed out.
#[tauri::command]
async fn keep(c: State<'_, Connection>) -> Result<(), String> {
    let pending = c.pending.lock().unwrap().take();
    let new = pending.ok_or("Nothing to connect to. Scan the code again.")?;
    let old = c.current();
    c.set(Some(new))?;
    if let Some(old) = old {
        let _ = sign_out(&c, &old).await;
    }
    Ok(())
}

/// The user said no: the device it signed in as is signed out again.
#[tauri::command]
async fn discard(c: State<'_, Connection>) -> Result<(), String> {
    let pending = c.pending.lock().unwrap().take();
    match pending {
        Some(s) => sign_out(&c, &s).await,
        None => Ok(()),
    }
}

/// Forgets the server and the tokens: back to the first run.
#[tauri::command]
fn disconnect(c: State<'_, Connection>) -> Result<(), String> {
    c.set(None)
}

/// Opens `path` (`/settings/account`) of the server's web app in the browser: for what the
/// app's device token may not do, such as making API keys.
#[tauri::command]
fn web(app: AppHandle, c: State<'_, Connection>, path: String) -> Result<(), String> {
    let server = c.current().ok_or("Not connected to a server.")?;
    if !path.starts_with('/') {
        return Err(format!("not a path: {path}"));
    }
    app.opener()
        .open_url(format!("{}{path}", server.url), None::<&str>)
        .map_err(|e| e.to_string())
}

/// The most one response holds: the protocol answers with whole bodies, so an audiobook
/// file is fetched in ranges of this size, never at once.
const CHUNK: u64 = 2 * 1024 * 1024;

/// The `Range` to send the server for `path` (and the page's `range`): a single `bytes=` range cut
/// to at most `CHUNK` bytes, and always one for a book's audio files (`/api/books/{id}/audio/{n}`):
/// without it the server answers with a whole file in one body. Several ranges pass as they are.
fn range_for(path: &str, range: Option<&str>) -> Option<String> {
    let audio = path.split('/').nth(4) == Some("audio");
    let range = range.or(audio.then_some("bytes=0-"))?;
    let Some((start, end)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else {
        return Some(range.to_owned());
    };
    let last = |start: u64| start.saturating_add(CHUNK - 1);
    Some(match (start.parse::<u64>(), end.parse::<u64>()) {
        // The last `n` bytes: at most a chunk of them.
        (Err(_), Ok(n)) if start.is_empty() => format!("bytes=-{}", n.min(CHUNK)),
        (Ok(s), Ok(e)) if e > last(s) => format!("bytes={s}-{}", last(s)),
        (Ok(s), Err(_)) if end.is_empty() => format!("bytes={s}-{}", last(s)),
        _ => range.to_owned(),
    })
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

/// Signed out: the page goes back to the first run.
fn signed_out() -> Response<Vec<u8>> {
    failure(StatusCode::UNAUTHORIZED, "signed_out", "Sign in again.")
}

/// New tokens for `used`, the connection a request was sent with: one refresh at a time,
/// and none if another request has refreshed meanwhile. A refused refresh forgets the
/// server: the page gets `signed_out`.
async fn refresh(c: &Connection, used: &Server) -> Result<Server, Response<Vec<u8>>> {
    let _one = c.refreshing.lock().await;
    match c.current() {
        None => return Err(signed_out()),
        Some(s) if s.access != used.access => return Ok(s),
        Some(_) => {}
    }
    let grant = json!({ "grant": "refresh", "refreshToken": used.refresh });
    let mut tries = 0;
    let new = loop {
        match exchange(c, &used.url, grant.clone()).await {
            Ok(new) => break new,
            Err(None) => {
                eprintln!("refresh refused: signing out");
                c.swap(&used.access, None);
                return Err(signed_out());
            }
            // The answer may have been lost on the way: the server takes the same refresh
            // token once more within 30 seconds.
            Err(Some(_)) if tries == 0 => tries += 1,
            Err(Some(e)) => return Err(failure(StatusCode::BAD_GATEWAY, "unreachable", &e)),
        }
    };
    if !c.swap(&used.access, Some(new.clone())) {
        let why = "The app connected to another server meanwhile.";
        return Err(failure(StatusCode::CONFLICT, "changed", why));
    }
    Ok(new)
}

/// What the page asked for, to send on (again, after a refresh).
struct Ask {
    method: Method,
    path: String,
    headers: Vec<(header::HeaderName, header::HeaderValue)>,
    body: Vec<u8>,
}

impl Ask {
    async fn send(&self, c: &Connection, server: &Server) -> reqwest::Result<reqwest::Response> {
        let mut out = c
            .http
            .request(self.method.clone(), format!("{}{}", server.url, self.path))
            .bearer_auth(&server.access);
        for (name, value) in &self.headers {
            out = out.header(name, value);
        }
        if !self.body.is_empty() {
            out = out.body(self.body.clone());
        }
        out.send().await
    }
}

/// Sends `req` (`earmark-server://localhost/api/…`) on to the server, signed in, and gives
/// its answer. An access token about to run out, or refused, is refreshed first.
async fn forward(c: &Connection, req: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if req.method() == Method::OPTIONS {
        return cors(Response::builder().status(StatusCode::NO_CONTENT))
            .body(Vec::new())
            .unwrap();
    }
    let Some(server) = c.current() else {
        return signed_out();
    };
    let path = req
        .uri()
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_owned();
    let mut headers = Vec::new();
    for name in [header::CONTENT_TYPE, header::ACCEPT] {
        if let Some(v) = req.headers().get(&name) {
            headers.push((name, v.clone()));
        }
    }
    let range = req
        .headers()
        .get(header::RANGE)
        .and_then(|r| r.to_str().ok());
    if let Some(range) = range_for(req.uri().path(), range)
        && let Ok(v) = header::HeaderValue::from_str(&range)
    {
        headers.push((header::RANGE, v));
    }
    let ask = Ask {
        method: req.method().clone(),
        path,
        headers,
        body: req.into_body(),
    };
    match sent_signed_in(c, server, &ask).await {
        Ok(Ok(res)) => answer(res).await,
        Ok(Err(e)) => failure(StatusCode::BAD_GATEWAY, "unreachable", &unreachable(&e)),
        Err(res) => res,
    }
}

/// `ask` sent with `server`'s access token, refreshed first when it is about to run out,
/// and again when the server refuses it. `Err`: signed out, or the refresh failed.
async fn sent_signed_in(
    c: &Connection,
    mut server: Server,
    ask: &Ask,
) -> Result<reqwest::Result<reqwest::Response>, Response<Vec<u8>>> {
    if server.due(now()) {
        server = refresh(c, &server).await?;
    }
    let sent = ask.send(c, &server).await;
    if sent
        .as_ref()
        .is_ok_and(|r| r.status() == StatusCode::UNAUTHORIZED)
    {
        server = refresh(c, &server).await?;
        return Ok(ask.send(c, &server).await);
    }
    Ok(sent)
}

/// The server's answer, for the page.
async fn answer(res: reqwest::Response) -> Response<Vec<u8>> {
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
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            // The spike kept the server and an API key here, in the clear.
            let _ = std::fs::remove_file(app.path().app_data_dir()?.join("server.json"));
            app.manage(Connection {
                server: Mutex::new(keychain::load()),
                pending: Mutex::default(),
                started: Mutex::default(),
                refreshing: tokio::sync::Mutex::default(),
                // A server that stops answering gives `unreachable`, not a request hanging forever.
                http: reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .read_timeout(Duration::from_secs(30))
                    .build()?,
            });
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("earmark-server", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(forward(&app.state::<Connection>(), req).await);
            });
        })
        .invoke_handler(tauri::generate_handler![
            server, pair, browser, finish, keep, discard, disconnect, web
        ])
        .run(tauri::generate_context!())
        .expect("error while running Earmark");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_cut_to_a_chunk() {
        let last = CHUNK - 1;
        let page = |r| range_for("/api/books/1/content", Some(r));
        assert_eq!(page("bytes=0-").unwrap(), format!("bytes=0-{last}"));
        assert_eq!(page("bytes=0-99999999").unwrap(), format!("bytes=0-{last}"));
        assert_eq!(page("bytes=10-20").unwrap(), "bytes=10-20");
        assert_eq!(page("bytes=-500").unwrap(), "bytes=-500");
        assert_eq!(page("bytes=-99999999").unwrap(), format!("bytes=-{CHUNK}"));
        assert_eq!(page("bytes=0-1,5-9").unwrap(), "bytes=0-1,5-9");
        let near_end = u64::MAX - 1;
        assert_eq!(
            page(&format!("bytes={near_end}-")).unwrap(),
            format!("bytes={near_end}-{}", u64::MAX)
        );
    }

    #[test]
    fn a_server_address_is_only_scheme_host_and_port() {
        let ok = |a| server_url(a).unwrap();
        assert_eq!(
            ok("https://earmark.example.com/"),
            "https://earmark.example.com"
        );
        assert_eq!(ok(" http://192.168.1.20:8080 "), "http://192.168.1.20:8080");
        assert_eq!(
            ok("https://EARMARK.example.com:443"),
            "https://earmark.example.com"
        );
        // Shown as the ASCII the DNS sees, not a look-alike in another script.
        assert_eq!(
            ok("https://bücher.example"),
            "https://xn--bcher-kva.example"
        );
        for refused in [
            "https://earmark.example.com@evil.net",
            "https://user:pw@earmark.example.com",
            "https://earmark.example.com/earmark",
            "https://earmark.example.com/?next=x",
            "https://earmark.example.com/#x",
            "ftp://earmark.example.com",
            "earmark.example.com",
        ] {
            assert!(server_url(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_token_is_refreshed_early_by_a_minute_or_half_its_life() {
        let at = |lasts| Server {
            url: String::new(),
            access: String::new(),
            refresh: String::new(),
            expires_at: 1000 + lasts,
            lasts,
        };
        // An hour's token: in its last minute.
        assert!(!at(3600).due(1000 + 3600 - 61));
        assert!(at(3600).due(1000 + 3600 - 60));
        // A minute's token: after 30 s, not at once.
        assert!(!at(60).due(1000));
        assert!(!at(60).due(1029));
        assert!(at(60).due(1030));
    }

    #[test]
    fn only_its_own_state_finishes_the_browsers_sign_in() {
        let started = Mutex::new(Some(Started {
            url: "https://earmark.example.com".into(),
            state: "ours".into(),
            verifier: "v".into(),
        }));
        assert!(take_started(&started, "stray").is_none());
        assert!(take_started(&started, "our").is_none());
        assert!(take_started(&started, "ours").is_some());
        assert!(take_started(&started, "ours").is_none(), "once");
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("ab", "abc"));
    }

    #[test]
    fn unreachable_says_the_os_cause() {
        // Nothing listens on the discard port.
        let sent = reqwest::Client::new().get("http://127.0.0.1:9").send();
        let e = tauri::async_runtime::block_on(sent).unwrap_err();
        let why = unreachable(&e);
        assert!(why.contains("refused"), "{why}");
    }

    #[test]
    fn audio_always_goes_in_chunks() {
        let first = format!("bytes=0-{}", CHUNK - 1);
        assert_eq!(range_for("/api/books/1/audio/0", None), Some(first));
        assert_eq!(range_for("/api/books/1/cover/grid", None), None);
        // An EPUB's own folder named "audio" is a book asset, not the audiobook.
        assert_eq!(range_for("/api/books/1/assets/audio/a.png", None), None);
    }
}
