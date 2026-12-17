//! Signing the app in (docs/auth.md, "Mobile sign-in"): it opens the system browser at
//! `start`, the user signs in on the normal sign-in page (password or the provider), and the
//! browser returns to the app's URI with a one-time code, which `token` turns into an access
//! and a refresh token. The browser is left without a session. Each device is a session.
//!
//! Anyone can start a sign-in and send someone the link, so no code is made until the user
//! has said yes to it on the page, in that browser (`confirm`): its cookie is then needed to
//! sign in with a password, to go to the provider, and for the code.
//!
//! A signed-in browser can also pair the app (`pair`): Settings › Devices shows a QR code
//! with a one-time pairing code, which the app trades for tokens the same way.

use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use types::{
    Device, MobileGrant, MobilePending, MobileSignIn, MobileSignedIn, MobileTokens, PairingCode,
    SignIn,
};

use crate::{
    ApiError, Shared,
    auth::{
        self, APP_PREFIX, ClientIp, Expiring, Outcome, Session, failure, random, same,
        server_error, token_hash,
    },
    db::{self, User},
    internal, now,
};

/// What the server keeps in memory for the app's sign-ins.
pub struct Mobile {
    /// Sign-ins the app started, by id (`/sign-in?mobile=<id>`), until the user signs in.
    starts: Expiring<Start>,
    /// One-time codes sent to the app, by their hash.
    codes: Expiring<Code>,
    /// Pairing codes shown as a QR code, by their hash: the hash of the browser session that
    /// showed it, so the code ends with that session (sign-out, a password reset).
    pairs: Expiring<String>,
}

impl Mobile {
    pub fn new() -> Self {
        Self {
            starts: Expiring::new(STARTS_WAIT),
            codes: Expiring::new(Duration::from_secs(60)),
            pairs: Expiring::new(PAIR_WAIT),
        }
    }
}

/// How long a sign-in the app started waits for the user.
const STARTS_WAIT: Duration = Duration::from_secs(10 * 60);

/// How long a pairing code works: long enough to find the app and scan it.
const PAIR_WAIT: Duration = Duration::from_secs(3 * 60);

/// A sign-in the app started: where to return, what it said, and its PKCE challenge.
struct Start {
    redirect_uri: String,
    state: String,
    device: String,
    challenge: String,
    /// The hash of the `CONFIRMED` cookie of the browser whose user said yes to it.
    browser: Option<String>,
}

/// The cookie of the browser that said yes to a sign-in the app started, sent with every
/// `/api/auth` request: the password form, the provider's start and its callback.
const CONFIRMED: &str = "earmark_app_sign_in";
const CONFIRMED_PATH: &str = "/api/auth";

/// A code sent to the app: for whom, and from which start.
struct Code {
    user: i64,
    start: Start,
    /// An OIDC sign-in's, so unlinking the identity signs the device out too.
    id_token: Option<String>,
}

/// The app's `state` is at most this many bytes.
const MAX_STATE: usize = 512;

#[derive(Deserialize)]
pub struct StartQuery {
    redirect_uri: Option<String>,
    state: Option<String>,
    device: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
}

fn bad(code: &'static str, message: &str) -> Response {
    failure(StatusCode::BAD_REQUEST, code, message)
}

fn busy() -> Response {
    failure(
        StatusCode::SERVICE_UNAVAILABLE,
        "oidc_busy",
        "Too many sign-ins are in progress. Try again in a minute.",
    )
}

/// The app opens this in the system browser: it checks what the app sent, and shows the
/// normal sign-in page for it.
pub async fn start(
    State(s): State<Shared>,
    ip: ClientIp,
    Query(q): Query<StartQuery>,
) -> Result<Redirect, Response> {
    if s.auth.config.disabled {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    let start = checked(&s, q)?;
    // Each start holds memory: limited as the provider's are.
    if let Some(ip) = ip.key()
        && let Err((wait, count)) = s.auth.start_limit.attempt(&ip, Instant::now())
    {
        eprintln!("app sign-in refused: {ip} started {count} sign-ins in 15 minutes");
        return Err(auth::rate_limited(wait));
    }
    let id = random(32);
    if !s.auth.mobile.starts.put(id.clone(), start, Instant::now()) {
        return Err(busy());
    }
    // The id is base64url: nothing to escape.
    Ok(Redirect::to(&format!("/sign-in?mobile={id}")))
}

/// What the app sent to `start`, checked: an allowed return URI, a `state`, a device name
/// and an S256 PKCE challenge.
fn checked(s: &Shared, q: StartQuery) -> Result<Start, Response> {
    let redirect_uri = q.redirect_uri.unwrap_or_default();
    if !s.auth.config.mobile_redirect_uris.contains(&redirect_uri) {
        eprintln!("app sign-in refused: {redirect_uri:?} isn't in MOBILE_REDIRECT_URIS");
        return Err(bad(
            "redirect_uri",
            "The app's address isn't allowed here. Ask an admin to add it to MOBILE_REDIRECT_URIS.",
        ));
    }
    let state = q.state.unwrap_or_default();
    if state.is_empty() || state.len() > MAX_STATE {
        return Err(bad("state", "The app sent no state, or a too long one."));
    }
    let device = auth::valid_name(&q.device.unwrap_or_default(), "device", "the device")?;
    // The challenge of a 32-byte verifier hash, base64url: 43 characters. `plain` is refused.
    let challenge = q.code_challenge.unwrap_or_default();
    let s256 = q.code_challenge_method.as_deref() == Some("S256");
    if !s256 || URL_SAFE_NO_PAD.decode(&challenge).map(|b| b.len()) != Ok(32) {
        return Err(bad(
            "code_challenge",
            "The app must send an S256 code_challenge.",
        ));
    }
    Ok(Start {
        redirect_uri,
        state,
        device,
        challenge,
        browser: None,
    })
}

/// The app's sign-in is gone: used, or older than ten minutes.
fn expired() -> Response {
    bad(
        "mobile_expired",
        "The sign-in took too long. Start again in the app.",
    )
}

/// The sign-in the app started, for the page to ask about: the device it named.
pub async fn pending(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<MobilePending>, Response> {
    let device = s
        .auth
        .mobile
        .starts
        .with(&id, Instant::now(), |st| st.device.clone());
    Ok(Json(MobilePending {
        device: device.ok_or_else(expired)?,
    }))
}

/// The user said yes to the sign-in the app started, on the page: this browser may finish
/// it. A POST, so another site can't (`check_origin`).
pub async fn confirm(
    State(s): State<Shared>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, Response> {
    let secret = random(32);
    let hash = token_hash(&secret);
    let found = s
        .auth
        .mobile
        .starts
        .with(&id, Instant::now(), |st| st.browser = Some(hash));
    found.ok_or_else(expired)?;
    let cookie = auth::set_cookie(
        &s,
        CONFIRMED,
        CONFIRMED_PATH,
        &secret,
        STARTS_WAIT.as_secs(),
    )?;
    Ok(([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response())
}

/// Whether the browser that sent `headers` said yes to `start`.
fn confirmed_by(start: &Start, headers: &HeaderMap) -> bool {
    let cookie = auth::cookie_value(headers, CONFIRMED);
    match (cookie, &start.browser) {
        (Some(c), Some(hash)) => same(&token_hash(c), hash),
        _ => false,
    }
}

/// Whether this browser said yes to the sign-in the app started as `mobile`, still waiting.
pub fn confirmed(s: &Shared, mobile: &str, headers: &HeaderMap) -> bool {
    let now = Instant::now();
    let yes = s
        .auth
        .mobile
        .starts
        .with(mobile, now, |st| confirmed_by(st, headers));
    yes == Some(true)
}

/// How a sign-in the app started ends, once `user` has signed in in the browser that sent
/// `headers` (`id_token`: through the provider): the app's URI with a one-time code and its
/// `state`. Else why not, as a code: `mobile_expired` (gone, or not said yes to in this
/// browser: either way it is gone now) or `oidc_busy`.
pub fn signed_in(
    s: &Shared,
    mobile: &str,
    headers: &HeaderMap,
    user: i64,
    id_token: Option<&str>,
) -> Result<String, &'static str> {
    let now = Instant::now();
    let start = s.auth.mobile.starts.take(mobile, now);
    let start = start
        .filter(|st| confirmed_by(st, headers))
        .ok_or("mobile_expired")?;
    let mut url = url::Url::parse(&start.redirect_uri).map_err(|_| "mobile_expired")?;
    let code = random(32);
    url.query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", &start.state);
    let hash = token_hash(&code);
    let code = Code {
        user,
        start,
        id_token: id_token.map(str::to_owned),
    };
    if !s.auth.mobile.codes.put(hash, code, now) {
        return Err("oidc_busy");
    }
    Ok(url.into())
}

/// The sign-in page's password form, for a sign-in the app started: as `/api/auth/sign-in`,
/// but answering where the browser goes back to the app, and setting no cookie.
pub async fn sign_in(
    State(s): State<Shared>,
    ip: ClientIp,
    headers: HeaderMap,
    Json(b): Json<MobileSignIn>,
) -> Response {
    let MobileSignIn {
        mobile,
        username,
        password,
    } = b;
    let form = SignIn { username, password };
    auth::with_password(&s, &ip, form, |s, user| {
        let url = signed_in(s, &mobile, &headers, user, None).map_err(|code| match code {
            "oidc_busy" => busy(),
            _ => expired(),
        })?;
        let mut res = Json(MobileSignedIn { url }).into_response();
        res.extensions_mut().insert(Outcome::SignedIn(user));
        Ok(res)
    })
    .await
}

/// A refused grant: the app signs in again. `why` goes to the log only.
fn refused(why: &str) -> Response {
    eprintln!("app tokens refused: {why}");
    failure(StatusCode::UNAUTHORIZED, "signed_out", "Sign in again.")
}

/// New tokens for a device, with the hashes the server keeps. The refresh token is
/// `<family>.<secret>`: the family stays for the device's life, so an old refresh token is
/// known as the device's; the secret changes at each refresh.
struct Tokens {
    access: String,
    refresh: String,
    hashes: (String, String),
    expires_at: u64,
}

impl Tokens {
    fn new(s: &Shared, now: u64, family: &str) -> Self {
        let access = format!("{APP_PREFIX}{}", random(32));
        let refresh = format!("{family}.{}", random(32));
        Self {
            hashes: (token_hash(&access), token_hash(&refresh)),
            access,
            refresh,
            expires_at: now + s.auth.config.access_secs,
        }
    }

    /// What the server keeps of them; `ip`: where the device asked from.
    fn stored<'a>(&'a self, ip: &'a ClientIp) -> db::DeviceTokens<'a> {
        db::DeviceTokens {
            access: &self.hashes.0,
            expires_at: self.expires_at,
            refresh: &self.hashes.1,
            ip: ip.0.as_deref(),
        }
    }

    fn answer(self, s: &Shared) -> Json<MobileTokens> {
        Json(MobileTokens {
            access_token: self.access,
            refresh_token: self.refresh,
            expires_in: s.auth.config.access_secs,
        })
    }
}

/// A PKCE code verifier as RFC 7636 has it: 43 to 128 of `A-Z a-z 0-9 - . _ ~`.
fn verifier_ok(v: &str) -> bool {
    (43..=128).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

/// The app's one-time code, or its refresh token, for new tokens. A refresh token used a
/// second time signs its device out: someone else may hold it.
pub async fn token(
    State(s): State<Shared>,
    ip: ClientIp,
    Json(grant): Json<MobileGrant>,
) -> Result<Json<MobileTokens>, Response> {
    if s.auth.config.disabled {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    let now = now();
    let ages = (now, s.auth.config.refresh_secs);
    match grant {
        MobileGrant::Code {
            code,
            state,
            code_verifier,
        } => {
            let c = s
                .auth
                .mobile
                .codes
                .take(&token_hash(&code), Instant::now())
                .ok_or_else(|| refused("the code is unknown, used or expired"))?;
            if !same(&c.start.state, &state) {
                return Err(refused("the state isn't the one the sign-in started with"));
            }
            if !verifier_ok(&code_verifier) {
                return Err(refused(
                    "the code verifier isn't 43 to 128 unreserved characters",
                ));
            }
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));
            if !same(&challenge, &c.start.challenge) {
                return Err(refused("the code verifier doesn't match the challenge"));
            }
            let device = (c.user, c.start.device.as_str());
            new_device(&s, &ip, device, c.id_token.as_deref(), "device_signed_in")
        }
        MobileGrant::Pair { code, device } => {
            let device = auth::valid_name(&device, "device", "the device")?;
            let session = s
                .auth
                .mobile
                .pairs
                .take(&token_hash(&code), Instant::now())
                .ok_or_else(|| refused("the pairing code is unknown, used or expired"))?;
            let max_age = s.auth.config.max_age();
            let shown_by = db::session_user(&s.db(), &session, now, max_age);
            let (user, _) = shown_by
                .map_err(server_error)?
                .ok_or_else(|| refused("the browser that showed the pairing code signed out"))?;
            new_device(&s, &ip, (user.id, &device), None, "device_paired")
        }
        MobileGrant::Refresh { refresh_token } => {
            let Some((family, _)) = refresh_token.split_once('.') else {
                return Err(refused("the refresh token isn't one"));
            };
            let new = Tokens::new(&s, now, family);
            let old = (token_hash(family), token_hash(&refresh_token));
            let done = db::refresh_device(&s.db(), (&old.0, &old.1), &new.stored(&ip), ages)
                .map_err(server_error)?;
            match done {
                db::Refreshed::Done => Ok(new.answer(&s)),
                db::Refreshed::Unknown => Err(refused("the refresh token is unknown or expired")),
                db::Refreshed::Reused { user, device } => {
                    let who = db::Who::Id(user);
                    auth::audit(&s, &ip, who, "device_reuse_revoked", Some(&device));
                    Err(refused(&format!(
                        "an old refresh token of {device:?} (user {user}) was used again: \
                         the device is signed out"
                    )))
                }
            }
        }
    }
}

/// Signs the app in for `user` on a device it named, with its first tokens, unless the user
/// was turned off meanwhile. `event`: how, for the audit log.
fn new_device(
    s: &Shared,
    ip: &ClientIp,
    (user, name): (i64, &str),
    id_token: Option<&str>,
    event: &str,
) -> Result<Json<MobileTokens>, Response> {
    let now = now();
    let family = random(32);
    let new = Tokens::new(s, now, &family);
    let ages = (now, s.auth.config.refresh_secs);
    let made = db::create_device(
        &s.db(),
        user,
        name,
        &token_hash(&family),
        &new.stored(ip),
        id_token,
        ages,
    )
    .map_err(server_error)?;
    if !made {
        return Err(refused("the account was turned off"));
    }
    auth::audit(s, ip, db::Who::Id(user), event, Some(name));
    Ok(new.answer(s))
}

/// A pairing code for the app, for Settings › Devices to show as a QR code. Only from a
/// browser's session: a device or an API key mustn't make more devices.
pub async fn pair(
    Session(session): Session,
    State(s): State<Shared>,
    ip: ClientIp,
    axum::Extension(user): axum::Extension<User>,
) -> Result<Json<PairingCode>, Response> {
    let now = Instant::now();
    if let Err((wait, count)) = s.auth.pair_limit.attempt(&user.id.to_string(), now) {
        eprintln!(
            "pairing code refused: user {} made {count} in 15 minutes",
            user.id
        );
        return Err(auth::rate_limited(wait));
    }
    let code = random(32);
    if !s.auth.mobile.pairs.put(token_hash(&code), session, now) {
        return Err(busy());
    }
    auth::audit(&s, &ip, db::Who::Id(user.id), "pair_code_created", None);
    Ok(Json(PairingCode {
        code,
        server: s.auth.config.origin.clone(),
        expires_in: PAIR_WAIT.as_secs(),
    }))
}

/// The devices the caller is signed in on.
pub async fn devices(
    State(s): State<Shared>,
    axum::Extension(user): axum::Extension<User>,
    headers: HeaderMap,
) -> Result<Json<Vec<Device>>, ApiError> {
    let caller = auth::app_token(&headers).map(auth::token_hash);
    db::devices(&s.db(), user.id, caller.as_deref())
        .map(Json)
        .map_err(internal)
}

/// Signs one of the caller's devices out: its access token stops working at once.
pub async fn revoke_device(
    State(s): State<Shared>,
    ip: ClientIp,
    axum::Extension(user): axum::Extension<User>,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode, ApiError> {
    let gone = db::delete_device(&s.db(), user.id, id).map_err(internal)?;
    let device = gone.ok_or((StatusCode::NOT_FOUND, "no such device".into()))?;
    auth::audit(
        &s,
        &ip,
        db::Who::Id(user.id),
        "device_revoked",
        Some(&device),
    );
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use axum::{
        Router,
        http::{HeaderValue, header},
    };
    use serde_json::{Value, json};

    use super::*;
    use crate::auth::tests::{Answer, call, on, request, send, server, set_up, sign_in, with_key};

    pub(crate) const VERIFIER: &str = "a-verifier-the-app-keeps-to-itself-0123456789";

    /// Starts a sign-in as the app would, with `change` (name, value) in its query.
    pub(crate) async fn start_with(app: &Router, change: Option<(&str, &str)>) -> Answer {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER));
        let mut query = HashMap::from([
            ("redirect_uri", "earmark://auth"),
            ("state", "st8"),
            ("device", "Ada's iPhone"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        query.extend(change);
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(query)
            .finish();
        call(
            app,
            "GET",
            &format!("/api/auth/mobile/start?{query}"),
            None,
            None,
        )
        .await
    }

    /// A sign-in the app started (with `change`): its id, from the sign-in page's `?mobile=`.
    pub(crate) async fn started(app: &Router, change: Option<(&str, &str)>) -> String {
        let a = start_with(app, change).await;
        assert_eq!(a.status, StatusCode::SEE_OTHER, "{:?}", a.body);
        let to = a.headers[header::LOCATION].to_str().unwrap();
        to.strip_prefix("/sign-in?mobile=").unwrap().to_owned()
    }

    fn pending_uri(mobile: &str) -> String {
        format!("/api/auth/mobile/pending/{mobile}")
    }

    /// The page says yes to the sign-in `mobile`, as the user would: the browser's cookie.
    pub(crate) async fn confirm_in_browser(app: &Router, mobile: &str) -> String {
        let a = call(app, "POST", &pending_uri(mobile), None, None).await;
        assert_eq!(a.status, StatusCode::NO_CONTENT, "{:?}", a.body);
        a.cookie()
    }

    /// A sign-in the app started, said yes to: its id and the browser's cookie.
    pub(crate) async fn confirmed(app: &Router) -> (String, String) {
        let mobile = started(app, None).await;
        let cookie = confirm_in_browser(app, &mobile).await;
        (mobile, cookie)
    }

    /// The password form for the sign-in `mobile`, in the browser with `cookie`.
    async fn password_form(app: &Router, mobile: &str, cookie: Option<&str>) -> Answer {
        let body = json!({ "mobile": mobile, "username": "ada", "password": "correct horse" });
        call(app, "POST", "/api/auth/mobile/sign-in", cookie, Some(body)).await
    }

    /// The query of the app's URI the browser went back to.
    pub(crate) fn returned(url: &str) -> HashMap<String, String> {
        assert!(url.starts_with("earmark://auth?"), "{url}");
        let url = url::Url::parse(url).unwrap();
        url.query_pairs().into_owned().collect()
    }

    /// Ada (set up first) signs the app in with her password: the app URI's query.
    async fn password(app: &Router) -> HashMap<String, String> {
        password_with(app, None).await
    }

    /// As `password`, for a sign-in started with `change`.
    async fn password_with(app: &Router, change: Option<(&str, &str)>) -> HashMap<String, String> {
        let mobile = started(app, change).await;
        let cookie = confirm_in_browser(app, &mobile).await;
        let a = password_form(app, &mobile, Some(&cookie)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        assert!(
            a.headers.get(header::SET_COOKIE).is_none(),
            "the browser stays signed out"
        );
        returned(a.body["url"].as_str().unwrap())
    }

    async fn grant(app: &Router, body: Value) -> Answer {
        call(app, "POST", "/api/auth/mobile/token", None, Some(body)).await
    }

    fn code(q: &HashMap<String, String>, state: &str, verifier: &str) -> Value {
        json!({ "grant": "code", "code": q["code"], "state": state, "codeVerifier": verifier })
    }

    fn refresh(tokens: &Value) -> Value {
        json!({ "grant": "refresh", "refreshToken": tokens["refreshToken"] })
    }

    /// `method uri` with the app's access token.
    async fn with_token(app: &Router, method: &str, uri: &str, tokens: &Value) -> Answer {
        let token = tokens["accessToken"].as_str().unwrap();
        send(app, with_key(method, uri, token)).await
    }

    /// The status of `GET uri` with the app's access token.
    async fn status(app: &Router, uri: &str, tokens: &Value) -> StatusCode {
        with_token(app, "GET", uri, tokens).await.status
    }

    /// Ada signs the app in: its tokens.
    async fn tokens(app: &Router) -> Value {
        let q = password(app).await;
        let a = grant(app, code(&q, "st8", VERIFIER)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        a.body
    }

    fn events(s: &Shared) -> Vec<(String, Option<String>)> {
        let log = db::audit_log(&s.db()).unwrap();
        log.into_iter().map(|e| (e.event, e.detail)).collect()
    }

    #[tokio::test]
    async fn the_app_must_return_to_an_allowed_uri_with_an_s256_challenge() {
        let (_, app) = server(on());
        let long = "x".repeat(auth::MAX_NAME + 1);
        for (change, refused) in [
            (("redirect_uri", "evil://auth"), "redirect_uri"),
            (("redirect_uri", "earmark://auth/x"), "redirect_uri"),
            (("code_challenge_method", "plain"), "code_challenge"),
            (("code_challenge", "short"), "code_challenge"),
            (("state", ""), "state"),
            (("device", " "), "device"),
            (("device", &long), "device"),
            (("device", "a\u{7}b"), "device"),
        ] {
            let a = start_with(&app, Some(change)).await;
            let got = (a.status, a.code());
            assert_eq!(got, (StatusCode::BAD_REQUEST, refused), "{change:?}");
            assert!(a.headers.get(header::LOCATION).is_none());
        }
        let a = call(&app, "GET", "/api/auth/mobile/start", None, None).await;
        assert_eq!(a.code(), "redirect_uri");
    }

    /// The code works once, with the state and verifier its sign-in started with, and only
    /// for a minute.
    #[tokio::test]
    async fn the_code_is_single_use_and_bound_to_its_state_and_verifier() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        let q = password(&app).await;
        assert_eq!(q["state"], "st8");
        // A wrong state uses the code up.
        let a = grant(&app, code(&q, "other", VERIFIER)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::UNAUTHORIZED, "signed_out")
        );
        let a = grant(&app, code(&q, "st8", VERIFIER)).await;
        assert_eq!(a.status, StatusCode::UNAUTHORIZED);

        let q = password(&app).await;
        let a = grant(&app, code(&q, "st8", "not-the-verifier")).await;
        assert_eq!(a.status, StatusCode::UNAUTHORIZED);
        let q = password(&app).await;
        let missing = json!({ "grant": "code", "code": q["code"], "state": "st8" });
        assert!(grant(&app, missing).await.status.is_client_error());
        // A verifier RFC 7636 doesn't allow, even one that matches its challenge.
        for verifier in [
            "a".repeat(42),
            "a".repeat(129),
            format!("{}+", "a".repeat(42)),
        ] {
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
            let q = password_with(&app, Some(("code_challenge", &challenge))).await;
            let a = grant(&app, code(&q, "st8", &verifier)).await;
            assert_eq!(a.status, StatusCode::UNAUTHORIZED, "{verifier}");
        }

        let q = password(&app).await;
        let a = grant(&app, code(&q, "st8", VERIFIER)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        assert_eq!(a.body["expiresIn"], 3600);
        assert_eq!(
            grant(&app, code(&q, "st8", VERIFIER)).await.status,
            StatusCode::UNAUTHORIZED
        );
        // The start is used up too: its page can't make a second code.
        assert!(events(&s).contains(&("device_signed_in".into(), Some("Ada's iPhone".into()))));

        // Media and positions take the access token; nothing is in a URL.
        assert_eq!(
            status(&app, "/api/books/1/position", &a.body).await,
            StatusCode::OK
        );
        let me = with_token(&app, "GET", "/api/auth", &a.body).await.body;
        assert_eq!(me["user"]["username"], "Ada");
    }

    #[test]
    fn what_waits_is_taken_once_and_only_in_time() {
        let codes = Expiring::new(Duration::from_secs(60));
        let t = Instant::now();
        codes.put("a".into(), 1, t);
        codes.put("b".into(), 2, t);
        assert_eq!(codes.take("a", t + Duration::from_secs(59)), Some(1));
        assert_eq!(codes.take("a", t + Duration::from_secs(59)), None);
        assert_eq!(codes.take("b", t + Duration::from_secs(60)), None);
    }

    #[tokio::test]
    async fn the_password_form_needs_a_start_that_is_still_waiting() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        let a = password_form(&app, "made-up", None).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::BAD_REQUEST, "mobile_expired")
        );
        assert!(a.headers.get(header::SET_COOKIE).is_none());
        let a = call(&app, "GET", &pending_uri("made-up"), None, None).await;
        assert_eq!(a.code(), "mobile_expired");
    }

    /// Anyone can start a sign-in and send its link: no code until the user says yes to it,
    /// with a POST from this site, in the browser that signs in.
    #[tokio::test]
    async fn no_code_without_a_yes_in_the_browser_that_signs_in() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        // The page shows what the app called its device. A GET says no yes.
        let mobile = started(&app, None).await;
        let a = call(&app, "GET", &pending_uri(&mobile), None, None).await;
        assert_eq!(a.body, json!({ "device": "Ada's iPhone" }));
        assert!(a.headers.get(header::SET_COOKIE).is_none());
        let a = password_form(&app, &mobile, None).await;
        assert_eq!(a.code(), "mobile_expired");
        // Without a yes, the try used the start up.
        let a = call(&app, "POST", &pending_uri(&mobile), None, None).await;
        assert_eq!(a.code(), "mobile_expired");

        // Another site can't say yes for the user.
        let mobile = started(&app, None).await;
        let mut req = request("POST", &pending_uri(&mobile), None, None);
        req.headers_mut()
            .insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert_eq!(send(&app, req).await.status, StatusCode::FORBIDDEN);

        // Whoever started it says yes in their own browser: the user's browser still can't.
        let (mobile, _theirs) = confirmed(&app).await;
        let a = password_form(&app, &mobile, Some("earmark_app_sign_in=guess")).await;
        assert_eq!(a.code(), "mobile_expired");
        assert!(!events(&s).iter().any(|(e, _)| e == "device_signed_in"));
    }

    /// When the codes waiting are at the cap, the app gets a refusal, not a dead code.
    #[tokio::test]
    async fn a_sign_in_past_the_cap_of_codes_is_refused() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        for n in 0..auth::MAX_TRACKED {
            let start = Start {
                redirect_uri: String::new(),
                state: String::new(),
                device: String::new(),
                challenge: String::new(),
                browser: None,
            };
            let code = Code {
                user: 1,
                start,
                id_token: None,
            };
            assert!(s.auth.mobile.codes.put(n.to_string(), code, Instant::now()));
        }
        let (mobile, cookie) = confirmed(&app).await;
        let a = password_form(&app, &mobile, Some(&cookie)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::SERVICE_UNAVAILABLE, "oidc_busy")
        );
    }

    #[tokio::test]
    async fn refreshing_rotates_and_an_old_refresh_token_signs_the_device_out() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let first = tokens(&app).await;
        let listed = || call(&app, "GET", "/api/me/devices", Some(&ada), None);
        let id = listed().await.body[0]["id"].clone();
        let a = grant(&app, refresh(&first)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        let second = a.body;
        // The device keeps its id: Settings revokes what it listed before the refresh.
        assert_eq!(listed().await.body[0]["id"], id);
        assert_ne!(second["refreshToken"], first["refreshToken"]);
        assert_eq!(
            status(&app, "/api/library", &first).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(&app, "/api/library", &second).await, StatusCode::OK);
        // An access token is no cookie session.
        let cookie = format!(
            "earmark_session={}",
            second["accessToken"].as_str().unwrap()
        );
        assert_eq!(
            call(&app, "GET", "/api/library", Some(&cookie), None)
                .await
                .status,
            StatusCode::UNAUTHORIZED
        );

        // The answer got lost: the app tries again with the first refresh token, just after,
        // and gets new tokens. The lost ones stop working.
        let a = grant(&app, refresh(&first)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        let third = a.body;
        assert_eq!(
            status(&app, "/api/library", &second).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(&app, "/api/library", &third).await, StatusCode::OK);
        // Past the grace, the first one is a reuse.
        let family = first["refreshToken"]
            .as_str()
            .unwrap()
            .split_once('.')
            .unwrap()
            .0;
        let old = (
            token_hash(family),
            token_hash(first["refreshToken"].as_str().unwrap()),
        );
        let ip = ClientIp(None);
        let new = Tokens::new(&s, now(), family);
        let late = (now() + db::REFRESH_GRACE, s.auth.config.refresh_secs);
        let r = db::refresh_device(&s.db(), (&old.0, &old.1), &new.stored(&ip), late).unwrap();
        assert!(matches!(r, db::Refreshed::Reused { .. }), "{r:?}");
        assert_eq!(
            status(&app, "/api/library", &third).await,
            StatusCode::UNAUTHORIZED
        );

        // An older refresh token than the one before: someone else may have it. Out.
        let third = tokens(&app).await;
        let fourth = grant(&app, refresh(&third)).await.body;
        assert_eq!(grant(&app, refresh(&fourth)).await.status, StatusCode::OK);
        let a = grant(&app, refresh(&third)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::UNAUTHORIZED, "signed_out")
        );
        assert_eq!(
            grant(&app, refresh(&fourth)).await.status,
            StatusCode::UNAUTHORIZED
        );
        let reused = ("device_reuse_revoked".into(), Some("Ada's iPhone".into()));
        assert!(events(&s).contains(&reused));
        // A made-up refresh token signs nobody out.
        let made_up = json!({ "grant": "refresh", "refreshToken": "x.y" });
        assert_eq!(grant(&app, made_up).await.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_device_is_cut_off_at_once_when_revoked_signed_out_or_its_user_turned_off() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let phone = tokens(&app).await;
        let listed = call(&app, "GET", "/api/me/devices", Some(&ada), None)
            .await
            .body;
        assert_eq!(listed[0]["name"], "Ada's iPhone");
        // Only the device asking is "this device": not to the browser, but to the phone.
        assert_eq!(listed[0]["current"], false);
        let own = with_token(&app, "GET", "/api/me/devices", &phone)
            .await
            .body;
        assert_eq!(own[0]["current"], true);
        let id = listed[0]["id"].as_str().unwrap();
        let uri = format!("/api/me/devices/{id}");
        let a = call(&app, "DELETE", &uri, Some(&ada), None).await;
        assert_eq!(a.status, StatusCode::NO_CONTENT);
        assert_eq!(
            status(&app, "/api/library", &phone).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            grant(&app, refresh(&phone)).await.status,
            StatusCode::UNAUTHORIZED
        );
        assert!(events(&s).contains(&("device_revoked".into(), Some("Ada's iPhone".into()))));

        // The app signs itself out with its access token.
        let phone = tokens(&app).await;
        with_token(&app, "POST", "/api/auth/sign-out", &phone).await;
        assert_eq!(
            status(&app, "/api/library", &phone).await,
            StatusCode::UNAUTHORIZED
        );

        // An admin signs out a user's devices, or turns the user off.
        let bob = json!({ "username": "bob", "email": null, "password": "bobs password", "role": "user" });
        let made = call(&app, "POST", "/api/admin/users", Some(&ada), Some(bob)).await;
        let bob_id = made.body["id"].as_str().unwrap().to_owned();
        let bobs = {
            let (mobile, cookie) = confirmed(&app).await;
            let body = json!({ "mobile": mobile, "username": "bob", "password": "bobs password" });
            let sign_in = "/api/auth/mobile/sign-in";
            let a = call(&app, "POST", sign_in, Some(&cookie), Some(body)).await;
            let q = returned(a.body["url"].as_str().unwrap());
            grant(&app, code(&q, "st8", VERIFIER)).await.body
        };
        let users = call(&app, "GET", "/api/admin/users", Some(&ada), None)
            .await
            .body;
        let row = users["users"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["id"] == bob_id.as_str());
        assert_eq!(row.unwrap()["devices"], 1);
        let uri = format!("/api/admin/users/{bob_id}");
        let off = json!({ "role": null, "disabled": true });
        call(&app, "PATCH", &uri, Some(&ada), Some(off)).await;
        assert_eq!(
            status(&app, "/api/library", &bobs).await,
            StatusCode::UNAUTHORIZED
        );
        let on = json!({ "role": null, "disabled": false });
        call(&app, "PATCH", &uri, Some(&ada), Some(on)).await;
        assert_eq!(
            status(&app, "/api/library", &bobs).await,
            StatusCode::UNAUTHORIZED
        );

        let ada_phone = tokens(&app).await;
        let a = call(
            &app,
            "DELETE",
            "/api/admin/users/1/devices",
            Some(&ada),
            None,
        )
        .await;
        assert_eq!(a.status, StatusCode::NO_CONTENT);
        assert_eq!(
            status(&app, "/api/library", &ada_phone).await,
            StatusCode::UNAUTHORIZED
        );
    }

    /// Bob, a reader Ada (`ada`: her cookie) adds, signed in: his id and cookie.
    async fn bob(app: &Router, ada: &str) -> (String, String) {
        let bob = json!({ "username": "bob", "email": null, "password": "bobs password", "role": "user" });
        let made = call(app, "POST", "/api/admin/users", Some(ada), Some(bob)).await;
        let cookie = sign_in(app, "bob", "bobs password").await.cookie();
        (made.body["id"].as_str().unwrap().to_owned(), cookie)
    }

    /// A pairing code from `cookie`'s session, as Settings › Devices makes one.
    async fn pairing(app: &Router, cookie: &str) -> Answer {
        call(app, "POST", "/api/me/devices/pair", Some(cookie), None).await
    }

    fn pair(code: &Value) -> Value {
        json!({ "grant": "pair", "code": code, "device": "Ada's iPhone" })
    }

    /// The QR code's pairing code signs the app in once, as the user who made it, and only
    /// within three minutes.
    #[tokio::test]
    async fn a_pairing_code_works_once_for_its_user_and_expires() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let (_, bob) = bob(&app, &ada).await;

        let made = pairing(&app, &bob).await;
        assert_eq!(made.status, StatusCode::OK, "{:?}", made.body);
        assert_eq!(made.body["expiresIn"], 180);
        assert_eq!(made.body["server"], Value::Null, "no PUBLIC_URL");
        let a = grant(&app, pair(&made.body["code"])).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        // Bob's code is Bob's device, whoever's browser is around.
        let me = with_token(&app, "GET", "/api/auth", &a.body).await.body;
        assert_eq!(me["user"]["username"], "bob");
        let again = grant(&app, pair(&made.body["code"])).await;
        assert_eq!(
            (again.status, again.code()),
            (StatusCode::UNAUTHORIZED, "signed_out")
        );
        let made_up = grant(&app, pair(&json!("made-up"))).await;
        assert_eq!(made_up.status, StatusCode::UNAUTHORIZED);
        let log = events(&s);
        assert!(log.contains(&("pair_code_created".into(), None)));
        assert!(log.contains(&("device_paired".into(), Some("Ada's iPhone".into()))));

        // Three minutes, then it's gone.
        let code = pairing(&app, &ada).await.body["code"].clone();
        let hash = token_hash(code.as_str().unwrap());
        let late = Instant::now() + PAIR_WAIT;
        assert_eq!(s.auth.mobile.pairs.take(&hash, late), None);

        // The device's name is checked as at a sign-in's start.
        let code = pairing(&app, &ada).await.body["code"].clone();
        let unnamed = json!({ "grant": "pair", "code": code, "device": " " });
        assert_eq!(grant(&app, unnamed).await.code(), "device");
    }

    #[tokio::test]
    async fn a_turned_off_users_pairing_code_fails() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let (id, bob) = bob(&app, &ada).await;
        let code = pairing(&app, &bob).await.body["code"].clone();
        let uri = format!("/api/admin/users/{id}");
        let off = json!({ "role": null, "disabled": true });
        call(&app, "PATCH", &uri, Some(&ada), Some(off)).await;
        let a = grant(&app, pair(&code)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::UNAUTHORIZED, "signed_out")
        );
        assert!(!events(&s).iter().any(|(e, _)| e == "device_paired"));
    }

    /// A code ends with the browser session that showed it: at its sign-out, and when the
    /// user's password is reset (which signs them out everywhere).
    #[tokio::test]
    async fn a_pairing_code_ends_with_the_session_that_showed_it() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let (id, bob) = bob(&app, &ada).await;
        let code = pairing(&app, &bob).await.body["code"].clone();
        call(&app, "POST", "/api/auth/sign-out", Some(&bob), None).await;
        let a = grant(&app, pair(&code)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::UNAUTHORIZED, "signed_out")
        );

        let bob = sign_in(&app, "bob", "bobs password").await.cookie();
        let code = pairing(&app, &bob).await.body["code"].clone();
        let reset = json!({ "password": "a new password" });
        let uri = format!("/api/admin/users/{id}/password");
        let a = call(&app, "PUT", &uri, Some(&ada), Some(reset)).await;
        assert!(a.status.is_success(), "{:?}", a.body);
        assert_eq!(
            grant(&app, pair(&code)).await.status,
            StatusCode::UNAUTHORIZED
        );
        assert!(!events(&s).iter().any(|(e, _)| e == "device_paired"));
    }

    /// A device or an API key can't make more devices, another site can't make a code, and
    /// a user makes a few at most before waiting.
    #[tokio::test]
    async fn only_the_users_own_browser_makes_a_few_pairing_codes() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        let phone = tokens(&app).await;
        let by_phone = with_token(&app, "POST", "/api/me/devices/pair", &phone).await;
        assert_eq!(
            (by_phone.status, by_phone.code()),
            (StatusCode::FORBIDDEN, "session_required")
        );
        let key = json!({ "name": "script", "expiresAt": null });
        let key = call(&app, "POST", "/api/me/keys", Some(&ada), Some(key)).await;
        let by_key = send(
            &app,
            with_key(
                "POST",
                "/api/me/devices/pair",
                key.body["key"].as_str().unwrap(),
            ),
        )
        .await;
        assert_eq!(by_key.code(), "session_required");
        let mut req = request("POST", "/api/me/devices/pair", Some(&ada), None);
        req.headers_mut()
            .insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert_eq!(send(&app, req).await.status, StatusCode::FORBIDDEN);

        for _ in 0..5 {
            assert_eq!(pairing(&app, &ada).await.status, StatusCode::OK);
        }
        let a = pairing(&app, &ada).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::TOO_MANY_REQUESTS, "rate_limited")
        );
    }

    /// When the codes waiting are at the cap, a new one is refused, not dropped later.
    #[tokio::test]
    async fn a_pairing_code_past_the_cap_is_refused() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        for n in 0..auth::MAX_TRACKED {
            let session = String::new();
            assert!(
                s.auth
                    .mobile
                    .pairs
                    .put(n.to_string(), session, Instant::now())
            );
        }
        let a = pairing(&app, &ada).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::SERVICE_UNAVAILABLE, "oidc_busy")
        );
    }
}
