//! Signing the app in (docs/auth.md, "Mobile sign-in"): it opens the system browser at
//! `start`, the user signs in on the normal sign-in page (password or the provider), and the
//! browser returns to the app's URI with a one-time code, which `token` turns into an access
//! and a refresh token. The browser is left without a session. Each device is a session.

use std::time::{Duration, Instant};

use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use types::{Device, MobileGrant, MobileSignIn, MobileSignedIn, MobileTokens, SignIn};

use crate::{
    ApiError, Shared,
    auth::{self, ClientIp, Expiring, Outcome, failure, random, server_error, token_hash},
    db::{self, User},
    internal, now,
};

/// What the server keeps in memory for the app's sign-ins.
pub struct Mobile {
    /// Sign-ins the app started, by id (`/sign-in?mobile=<id>`), until the user signs in.
    starts: Expiring<Start>,
    /// One-time codes sent to the app, by their hash.
    codes: Expiring<Code>,
}

impl Mobile {
    pub fn new() -> Self {
        Self {
            starts: Expiring::new(Duration::from_secs(10 * 60)),
            codes: Expiring::new(Duration::from_secs(60)),
        }
    }
}

/// A sign-in the app started: where to return, what it said, and its PKCE challenge.
struct Start {
    redirect_uri: String,
    state: String,
    device: String,
    challenge: String,
}

/// A code sent to the app: for whom, and from which start.
struct Code {
    user: i64,
    start: Start,
    /// An OIDC sign-in's, so unlinking the identity signs the device out too.
    id_token: Option<String>,
}

/// A device's name is at most this many characters, and the app's `state` this many bytes.
const MAX_DEVICE: usize = 100;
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

/// The app opens this in the system browser: it checks what the app sent, and shows the
/// normal sign-in page for it.
pub async fn start(State(s): State<Shared>, ip: ClientIp, Query(q): Query<StartQuery>) -> Response {
    if s.auth.config.disabled {
        return StatusCode::NOT_FOUND.into_response();
    }
    let start = match checked(&s, q) {
        Ok(start) => start,
        Err(e) => return e,
    };
    // Each start holds memory: limited as the provider's are.
    if let Some(ip) = ip.key()
        && let Err((wait, count)) = s.auth.start_limit.attempt(&ip, Instant::now())
    {
        eprintln!("app sign-in refused: {ip} started {count} sign-ins in 15 minutes");
        return auth::rate_limited(wait);
    }
    let id = random(32);
    if !s.auth.mobile.starts.put(id.clone(), start, Instant::now()) {
        return failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "oidc_busy",
            "Too many sign-ins are in progress. Try again in a minute.",
        );
    }
    Redirect::to(&format!("/sign-in?mobile={id}")).into_response()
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
    let device = q.device.unwrap_or_default().trim().to_owned();
    if device.is_empty() || device.chars().count() > MAX_DEVICE || device.contains(char::is_control)
    {
        return Err(bad(
            "device",
            &format!("The app must name the device, in at most {MAX_DEVICE} characters."),
        ));
    }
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
    })
}

/// How a sign-in the app started ends, once `user` has signed in (`id_token`: through the
/// provider): the app's URI with a one-time code and its `state`. `None`: the start is gone
/// (used, or older than ten minutes).
pub fn signed_in(s: &Shared, mobile: &str, user: i64, id_token: Option<&str>) -> Option<String> {
    let now = Instant::now();
    let start = s.auth.mobile.starts.take(mobile, now)?;
    let mut url = url::Url::parse(&start.redirect_uri).ok()?;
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
    // Each code takes a start, so there are never more codes than starts allowed.
    s.auth.mobile.codes.put(hash, code, now);
    Some(url.into())
}

/// Why `signed_in` found no start, for the screen.
pub const EXPIRED: &str = "The sign-in took too long. Start again in the app.";

/// The sign-in page's password form, for a sign-in the app started: as `/api/auth/sign-in`,
/// but answering where the browser goes back to the app, and setting no cookie.
pub async fn sign_in(
    State(s): State<Shared>,
    ip: ClientIp,
    Json(b): Json<MobileSignIn>,
) -> Response {
    let MobileSignIn {
        mobile,
        username,
        password,
    } = b;
    let form = SignIn { username, password };
    auth::with_password(&s, &ip, form, |s, user| {
        let url =
            signed_in(s, &mobile, user, None).ok_or_else(|| bad("mobile_expired", EXPIRED))?;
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

/// New tokens for a device: an access token and its expiry, and the refresh token's
/// second part, which rotates.
struct Tokens {
    access: String,
    secret: String,
    expires_at: u64,
}

impl Tokens {
    fn new(s: &Shared, now: u64) -> Self {
        Self {
            access: random(32),
            secret: random(32),
            expires_at: now + s.auth.config.access_secs,
        }
    }

    /// The refresh token, `<family>.<secret>`: the family stays for the device's life, so
    /// an old refresh token is known as the device's.
    fn answer(self, s: &Shared, family: &str) -> Json<MobileTokens> {
        Json(MobileTokens {
            access_token: self.access,
            refresh_token: format!("{family}.{}", self.secret),
            expires_in: s.auth.config.access_secs,
        })
    }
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
    let new = Tokens::new(&s, now);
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
            if c.start.state != state {
                return Err(refused("the state isn't the one the sign-in started with"));
            }
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));
            if challenge != c.start.challenge {
                return Err(refused("the code verifier doesn't match the challenge"));
            }
            let family = random(32);
            let refresh = format!("{family}.{}", new.secret);
            let hashed = db::DeviceTokens {
                access: &token_hash(&new.access),
                expires_at: new.expires_at,
                refresh: &token_hash(&refresh),
            };
            let made = db::create_device(
                &s.db(),
                c.user,
                &c.start.device,
                &token_hash(&family),
                &hashed,
                c.id_token.as_deref(),
                ip.0.as_deref(),
                ages,
            )
            .map_err(server_error)?;
            if !made {
                return Err(refused("the account was turned off"));
            }
            let device = Some(c.start.device.as_str());
            auth::audit(&s, &ip, db::Who::Id(c.user), "device_signed_in", device);
            Ok(new.answer(&s, &family))
        }
        MobileGrant::Refresh { refresh_token } => {
            let Some((family, _)) = refresh_token.split_once('.') else {
                return Err(refused("the refresh token isn't one"));
            };
            let refresh = format!("{family}.{}", new.secret);
            let hashed = db::DeviceTokens {
                access: &token_hash(&new.access),
                expires_at: new.expires_at,
                refresh: &token_hash(&refresh),
            };
            let old = (token_hash(family), token_hash(&refresh_token));
            let done =
                db::refresh_device(&s.db(), (&old.0, &old.1), &hashed, ip.0.as_deref(), ages)
                    .map_err(server_error)?;
            match done {
                db::Refreshed::Done => Ok(new.answer(&s, family)),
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

/// The devices the caller is signed in on.
pub async fn devices(
    State(s): State<Shared>,
    axum::Extension(user): axum::Extension<User>,
) -> Result<Json<Vec<Device>>, ApiError> {
    db::devices(&s.db(), user.id).map(Json).map_err(internal)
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

    use axum::{Router, http::header};
    use serde_json::{Value, json};

    use super::*;
    use crate::auth::tests::{Answer, call, on, request, send, server, set_up};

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

    /// A sign-in the app started: its id, from the sign-in page's `?mobile=`.
    pub(crate) async fn started(app: &Router) -> String {
        let a = start_with(app, None).await;
        assert_eq!(a.status, StatusCode::SEE_OTHER, "{:?}", a.body);
        let to = a.headers[header::LOCATION].to_str().unwrap();
        to.strip_prefix("/sign-in?mobile=").unwrap().to_owned()
    }

    /// The query of the app's URI the browser went back to.
    pub(crate) fn returned(url: &str) -> HashMap<String, String> {
        assert!(url.starts_with("earmark://auth?"), "{url}");
        let url = url::Url::parse(url).unwrap();
        url.query_pairs().into_owned().collect()
    }

    /// Ada (set up first) signs the app in with her password: the app URI's query.
    async fn password(app: &Router) -> HashMap<String, String> {
        let mobile = started(app).await;
        let body = json!({ "mobile": mobile, "username": "ada", "password": "correct horse" });
        let a = call(app, "POST", "/api/auth/mobile/sign-in", None, Some(body)).await;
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

    /// The status of `GET uri` with the app's access token.
    async fn with_token(app: &Router, uri: &str, tokens: &Value) -> StatusCode {
        let mut req = request("GET", uri, None, None);
        let bearer = format!("Bearer {}", tokens["accessToken"].as_str().unwrap());
        req.headers_mut()
            .insert(header::AUTHORIZATION, bearer.parse().unwrap());
        send(app, req).await.status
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
        let long = "x".repeat(MAX_DEVICE + 1);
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
            with_token(&app, "/api/books/1/position", &a.body).await,
            StatusCode::OK
        );
        let me = {
            let mut req = request("GET", "/api/auth", None, None);
            let bearer = format!("Bearer {}", a.body["accessToken"].as_str().unwrap());
            req.headers_mut()
                .insert(header::AUTHORIZATION, bearer.parse().unwrap());
            send(&app, req).await.body
        };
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
        let body = json!({ "mobile": "made-up", "username": "ada", "password": "correct horse" });
        let a = call(&app, "POST", "/api/auth/mobile/sign-in", None, Some(body)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::BAD_REQUEST, "mobile_expired")
        );
        assert!(a.headers.get(header::SET_COOKIE).is_none());
    }

    #[tokio::test]
    async fn refreshing_rotates_and_an_old_refresh_token_signs_the_device_out() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        let first = tokens(&app).await;
        let a = grant(&app, refresh(&first)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        let second = a.body;
        assert_ne!(second["refreshToken"], first["refreshToken"]);
        assert_eq!(
            with_token(&app, "/api/library", &first).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            with_token(&app, "/api/library", &second).await,
            StatusCode::OK
        );

        // The first refresh token again: someone else may have it. The device is out.
        let a = grant(&app, refresh(&first)).await;
        assert_eq!(
            (a.status, a.code()),
            (StatusCode::UNAUTHORIZED, "signed_out")
        );
        assert_eq!(
            with_token(&app, "/api/library", &second).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            grant(&app, refresh(&second)).await.status,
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
        let id = listed[0]["id"].as_str().unwrap();
        let uri = format!("/api/me/devices/{id}");
        let a = call(&app, "DELETE", &uri, Some(&ada), None).await;
        assert_eq!(a.status, StatusCode::NO_CONTENT);
        assert_eq!(
            with_token(&app, "/api/library", &phone).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            grant(&app, refresh(&phone)).await.status,
            StatusCode::UNAUTHORIZED
        );
        assert!(events(&s).contains(&("device_revoked".into(), Some("Ada's iPhone".into()))));

        // The app signs itself out with its access token.
        let phone = tokens(&app).await;
        let mut req = request("POST", "/api/auth/sign-out", None, None);
        let bearer = format!("Bearer {}", phone["accessToken"].as_str().unwrap());
        req.headers_mut()
            .insert(header::AUTHORIZATION, bearer.parse().unwrap());
        send(&app, req).await;
        assert_eq!(
            with_token(&app, "/api/library", &phone).await,
            StatusCode::UNAUTHORIZED
        );

        // An admin signs out a user's devices, or turns the user off.
        let bob = json!({ "username": "bob", "email": null, "password": "bobs password", "role": "user" });
        let made = call(&app, "POST", "/api/admin/users", Some(&ada), Some(bob)).await;
        let bob_id = made.body["id"].as_str().unwrap().to_owned();
        let bobs = {
            let mobile = started(&app).await;
            let body = json!({ "mobile": mobile, "username": "bob", "password": "bobs password" });
            let a = call(&app, "POST", "/api/auth/mobile/sign-in", None, Some(body)).await;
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
            with_token(&app, "/api/library", &bobs).await,
            StatusCode::UNAUTHORIZED
        );
        let on = json!({ "role": null, "disabled": false });
        call(&app, "PATCH", &uri, Some(&ada), Some(on)).await;
        assert_eq!(
            with_token(&app, "/api/library", &bobs).await,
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
            with_token(&app, "/api/library", &ada_phone).await,
            StatusCode::UNAUTHORIZED
        );
    }
}
