//! Sign-in through an OpenID Connect provider (docs/auth.md, "OIDC sign-in"): its config,
//! the provider as discovery finds it, and the start and callback routes. Every check of the
//! provider's answer is the `openidconnect` crate's; this decides what to do with the result.

use std::{
    collections::HashMap,
    error::Error as _,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use openidconnect::{
    AdditionalClaims, AuthorizationCode, ClaimsVerificationError, ClientId, ClientSecret,
    CsrfToken, EmptyExtraTokenFields, EndSessionUrl, EndpointMaybeSet, EndpointNotSet, EndpointSet,
    IdTokenFields, IssuerUrl, LogoutRequest, Nonce, PkceCodeChallenge, PkceCodeVerifier,
    PostLogoutRedirectUrl, ProviderMetadataWithLogout, RedirectUrl, RequestTokenError, Scope,
    SignatureVerificationError, StandardErrorResponse, StandardTokenResponse,
    core::{
        CoreAuthDisplay, CoreAuthPrompt, CoreAuthenticationFlow, CoreErrorResponseType,
        CoreGenderClaim, CoreJsonWebKey, CoreJweContentEncryptionAlgorithm,
        CoreJwsSigningAlgorithm, CoreRevocableToken, CoreRevocationErrorResponse,
        CoreTokenIntrospectionResponse, CoreTokenType,
    },
    reqwest,
};
use serde::{Deserialize, Serialize};
use types::{OidcSignIn, Role};

use crate::{
    Shared,
    auth::{self, ClientIp, Session, server_error},
    db::{self, LinkBy},
    mobile, now, var,
};

/// OIDC settings, from the environment only; `OIDC_ISSUER` turns it on.
pub struct Config {
    issuer: IssuerUrl,
    client_id: ClientId,
    secret: ClientSecret,
    /// Asked for besides `openid`, which is always.
    scopes: Vec<Scope>,
    button_text: String,
    auto_launch: bool,
    auto_register: bool,
    /// `None`: an admin links accounts by hand.
    link_by: Option<LinkBy>,
    trust_unverified_email: bool,
    /// The ID token claim holding groups, and the group whose members are admins.
    admin_group: Option<(String, String)>,
    /// `PUBLIC_URL`'s origin: the redirect URIs are built from it.
    public: String,
}

impl Config {
    /// `origin`: `PUBLIC_URL`'s. OIDC set half way is an error naming what is missing.
    pub fn from_env(origin: Option<&str>) -> Result<Option<Self>> {
        let Some(issuer) = var("OIDC_ISSUER") else {
            // vars() panics on a variable that isn't UTF-8, and this runs at every start.
            let set = std::env::vars_os()
                .filter(|(_, v)| !v.is_empty())
                .filter_map(|(k, _)| k.into_string().ok())
                .find(|k| k.starts_with("OIDC_"));
            if let Some(name) = set {
                bail!("{name} is set without OIDC_ISSUER");
            }
            return Ok(None);
        };
        let issuer = IssuerUrl::new(issuer.clone())
            .with_context(|| format!("OIDC_ISSUER must be a URL, got {issuer:?}"))?;
        let public = origin
            .context("OIDC_ISSUER needs PUBLIC_URL: the redirect URI is built from it")?
            .to_owned();
        let client_id =
            var("OIDC_CLIENT_ID").context("OIDC_ISSUER is set without OIDC_CLIENT_ID")?;
        let secret = auth::secret("OIDC_CLIENT_SECRET")?.context(
            "OIDC_ISSUER is set without OIDC_CLIENT_SECRET (or OIDC_CLIENT_SECRET_FILE)",
        )?;
        let link_by = match var("OIDC_LINK_BY").as_deref() {
            None | Some("email") => Some(LinkBy::Email),
            Some("username") => Some(LinkBy::Username),
            Some("none") => None,
            Some(v) => bail!("OIDC_LINK_BY must be email, username or none, got {v:?}"),
        };
        let admin_group = match (var("OIDC_GROUPS_CLAIM"), var("OIDC_ADMIN_GROUP")) {
            (Some(claim), Some(group)) => Some((claim, group)),
            (None, Some(_)) => {
                bail!("OIDC_ADMIN_GROUP needs OIDC_GROUPS_CLAIM: the ID token claim holding groups")
            }
            _ => None,
        };
        let scopes = var("OIDC_SCOPES").unwrap_or_else(|| "openid profile email".into());
        Ok(Some(Self {
            issuer,
            client_id: ClientId::new(client_id),
            secret: ClientSecret::new(secret),
            scopes: scopes
                .split_whitespace()
                .filter(|s| *s != "openid")
                .map(|s| Scope::new(s.into()))
                .collect(),
            button_text: var("OIDC_BUTTON_TEXT").unwrap_or_else(|| "Sign in with SSO".into()),
            auto_launch: auth::flag("OIDC_AUTO_LAUNCH", false)?,
            auto_register: auth::flag("OIDC_AUTO_REGISTER", false)?,
            link_by,
            trust_unverified_email: auth::flag("OIDC_TRUST_UNVERIFIED_EMAIL", false)?,
            admin_group,
            public,
        }))
    }

    /// The redirect URI to register at the provider.
    pub fn redirect_uri(&self) -> String {
        format!("{}/api/auth/oidc/callback", self.public)
    }

    /// The post-logout redirect URI to register at the provider.
    pub fn after_logout_uri(&self) -> String {
        format!("{}/sign-in", self.public)
    }
}

/// The ID token's claims besides the standard ones, for the groups claim (named by config).
#[derive(Debug, Deserialize, Serialize)]
#[serde(transparent)]
struct Extra(HashMap<String, serde_json::Value>);

impl AdditionalClaims for Extra {}

type IdToken = openidconnect::IdToken<
    Extra,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJwsSigningAlgorithm,
>;
type Tokens = StandardTokenResponse<
    IdTokenFields<
        Extra,
        EmptyExtraTokenFields,
        CoreGenderClaim,
        CoreJweContentEncryptionAlgorithm,
        CoreJwsSigningAlgorithm,
    >,
    CoreTokenType,
>;
/// A client as discovery makes it: an authorization endpoint, maybe a token endpoint.
type Client = openidconnect::Client<
    Extra,
    CoreAuthDisplay,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJsonWebKey,
    CoreAuthPrompt,
    StandardErrorResponse<CoreErrorResponseType>,
    Tokens,
    CoreTokenIntrospectionResponse,
    CoreRevocableToken,
    CoreRevocationErrorResponse,
    EndpointSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointNotSet,
    EndpointMaybeSet,
    EndpointMaybeSet,
>;

/// The provider as discovery last found it, with its keys.
struct Provider {
    client: Client,
    end_session: Option<EndSessionUrl>,
}

/// A sign-in sent to the provider, waiting for it to come back.
struct Pending {
    nonce: Nonce,
    verifier: PkceCodeVerifier,
    /// Where to go once signed in: a path on this site.
    next: String,
    /// Connecting the identity to a signed-in user (Settings), not signing in.
    link: Option<Link>,
    /// A sign-in the app started (`mobile::start`): its id. It ends with a code for the app.
    mobile: Option<String>,
}

/// Who is connecting an identity: the user, and the session they started it in, which must
/// still be theirs at the callback (not signed out, nor someone else's since).
struct Link {
    user: i64,
    session: String,
}

/// A sign-in at the provider longer than this starts again.
const PENDING_FOR: Duration = Duration::from_secs(10 * 60);
/// Binds a pending sign-in to the browser that started it, so another site can't finish
/// its own sign-in in a visitor's browser.
const STATE_COOKIE: &str = "earmark_oidc";
const STATE_PATH: &str = "/api/auth/oidc";

/// A failed discovery is remembered this long: a provider that's down isn't asked again by
/// every sign-in, each waiting for the timeout.
const RETRY_DISCOVERY: Duration = Duration::from_secs(30);

/// What the server keeps in memory for OIDC.
pub struct Oidc {
    pub config: Config,
    http: reqwest::Client,
    provider: Mutex<Option<Arc<Provider>>>,
    /// Held while discovery runs, so only one runs at a time; with when and why it last
    /// failed.
    discovering: tokio::sync::Mutex<Option<(Instant, String)>>,
    pending: auth::Expiring<Pending>,
}

impl Oidc {
    pub fn new(config: Config) -> Self {
        // No redirects: the crate's advice against SSRF. A provider that's down fails in
        // seconds, not minutes.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .expect("a client with no custom TLS always builds");
        Self {
            config,
            http,
            provider: Mutex::default(),
            discovering: tokio::sync::Mutex::default(),
            pending: auth::Expiring::new(PENDING_FOR),
        }
    }

    pub fn sign_in(&self) -> OidcSignIn {
        OidcSignIn {
            button_text: self.config.button_text.clone(),
            auto_launch: self.config.auto_launch,
        }
    }

    fn cached(&self) -> Option<Arc<Provider>> {
        self.provider
            .lock()
            .expect("provider lock poisoned")
            .clone()
    }

    /// The provider, discovered now if it isn't yet, or `again` (its keys changed). One
    /// discovery at a time; one that failed in the last `RETRY_DISCOVERY` fails again at once.
    async fn provider(&self, again: bool) -> Result<Arc<Provider>> {
        let before = self.cached();
        if !again && let Some(p) = before {
            return Ok(p);
        }
        let mut failed = self.discovering.lock().await;
        // Another sign-in discovered it while this one waited.
        let now = self.cached();
        if let Some(p) = &now
            && !before.as_ref().is_some_and(|b| Arc::ptr_eq(b, p))
        {
            return Ok(p.clone());
        }
        if let Some((at, why)) = &*failed
            && at.elapsed() < RETRY_DISCOVERY
        {
            bail!("{why} ({}s ago)", at.elapsed().as_secs());
        }
        let issuer = &self.config.issuer;
        let meta = match ProviderMetadataWithLogout::discover_async(issuer.clone(), &self.http)
            .await
            .with_context(|| format!("discovery at {}", issuer.as_str()))
        {
            Ok(meta) => meta,
            Err(e) => {
                *failed = Some((Instant::now(), format!("{e:#}")));
                return Err(e);
            }
        };
        *failed = None;
        let end_session = meta.additional_metadata().end_session_endpoint.clone();
        let client = Client::from_provider_metadata(
            meta,
            self.config.client_id.clone(),
            Some(self.config.secret.clone()),
        )
        .set_redirect_uri(RedirectUrl::new(self.config.redirect_uri())?);
        let p = Arc::new(Provider {
            client,
            end_session,
        });
        *self.provider.lock().expect("provider lock poisoned") = Some(p.clone());
        Ok(p)
    }

    /// At start: finds the provider, or logs why not (the next OIDC sign-in tries again).
    pub async fn discover(&self) {
        if let Err(e) = self.provider(false).await {
            eprintln!(
                "OIDC: the provider can't be reached ({e:#}); password sign-in works, and the \
                 next OIDC sign-in tries again"
            );
        }
    }

    /// Where to end the provider's session too, if it has an end-session endpoint.
    pub fn logout_url(&self, id_token: &str) -> Option<String> {
        let end_session = self.cached()?.end_session.clone()?;
        let hint: IdToken = id_token.parse().ok()?;
        let back = PostLogoutRedirectUrl::new(self.config.after_logout_uri()).ok()?;
        let url = LogoutRequest::from(end_session)
            .set_id_token_hint(&hint)
            .set_post_logout_redirect_uri(back)
            .http_get_url();
        Some(url.into())
    }
}

/// `next` if it is a path on this site, else `/`: resolved as a browser would, and the path
/// it resolves to mustn't be another site either. The web app's `safeNext`, for redirects
/// the server sends.
fn safe_next(next: Option<&str>) -> String {
    let here = url::Url::parse("http://earmark.invalid").expect("a valid URL");
    next.filter(|n| n.starts_with('/'))
        .and_then(|n| here.join(n).ok())
        .filter(|u| u.origin() == here.origin())
        .map(|u| u[url::Position::BeforePath..].to_owned())
        .filter(|p| !p.starts_with("//") && !p.starts_with("/\\"))
        .unwrap_or_else(|| "/".into())
}

/// Where a refused sign-in goes back to, to say why.
const SIGN_IN: &str = "/sign-in";

/// Where a refusal goes back to: Settings for a connection, the sign-in page otherwise (for
/// a sign-in the app started, still for the app).
fn back(link: bool, mobile: Option<&str>) -> String {
    match (link, mobile) {
        (true, _) => SETTINGS.into(),
        (false, Some(m)) => {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("mobile", m)
                .finish();
            format!("{SIGN_IN}?{query}")
        }
        (false, None) => SIGN_IN.into(),
    }
}
/// Where a connection's answer goes back to: the sign-in page would send a signed-in user
/// on to the library, dropping why.
const SETTINGS: &str = "/settings/account";

/// Back to the page `back` with why (`code`), logging `why` for whoever reads the log.
/// `detail`: the provider's own words, for the screen.
fn refuse_to(back: &str, code: &'static str, detail: Option<&str>, why: &str) -> Response {
    eprintln!("OIDC sign-in refused ({code}): {why}");
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("error", code)
        .extend_pairs(detail.map(|d| ("detail", d)))
        .finish();
    let sep = if back.contains('?') { '&' } else { '?' };
    let mut res = Redirect::to(&format!("{back}{sep}{query}")).into_response();
    res.extensions_mut().insert(auth::Outcome::Refused(code));
    res
}

#[derive(Deserialize)]
pub struct Start {
    next: Option<String>,
    /// A sign-in the app started (`mobile::start`): its id.
    mobile: Option<String>,
}

/// The provider is down, or discovery found it unusable; back to `back`.
fn unreachable(back: &str, e: impl std::fmt::Display) -> Response {
    let why = format!("the provider can't be reached: {e:#}");
    refuse_to(back, "oidc_provider", None, &why)
}

/// Sends the browser to the provider to sign in; for a sign-in the app started, only once
/// its user said yes to it in this browser (else back to the page that asks).
pub async fn start(
    State(s): State<Shared>,
    ip: ClientIp,
    headers: HeaderMap,
    Query(q): Query<Start>,
) -> Response {
    if let Some(m) = &q.mobile
        && !mobile::confirmed(&s, m, &headers)
    {
        eprintln!("OIDC sign-in held: the app's sign-in wasn't said yes to in this browser");
        return Redirect::to(&back(false, Some(m))).into_response();
    }
    begin(&s, &ip, safe_next(q.next.as_deref()), None, q.mobile).await
}

/// Sends the signed-in user to the provider to connect their identity to their account
/// (Settings), rather than to sign in: the account is the session's, never the URL's, and
/// never an API key's. A GET (a link), so only from this site: `check_origin` passes reads.
pub async fn connect(
    State(s): State<Shared>,
    ip: ClientIp,
    headers: HeaderMap,
    Session(session): Session,
    axum::Extension(user): axum::Extension<db::User>,
) -> Response {
    let site = headers.get("sec-fetch-site").map(|v| v.as_bytes());
    if site.is_some_and(|site| !matches!(site, b"same-origin" | b"none")) {
        let why = "connect came from another site";
        return refuse_to(SETTINGS, "origin", None, why);
    }
    let link = Link {
        user: user.id,
        session,
    };
    begin(&s, &ip, SETTINGS.into(), Some(link), None).await
}

/// Sends the browser to the provider, with a new `state`, `nonce` and PKCE challenge.
async fn begin(
    s: &Shared,
    ip: &ClientIp,
    next: String,
    link: Option<Link>,
    mobile: Option<String>,
) -> Response {
    let Some(oidc) = &s.auth.oidc else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let back = back(link.is_some(), mobile.as_deref());
    let back = back.as_str();
    if let Some(ip) = ip.key()
        && let Err((_, count)) = s.auth.start_limit.attempt(&ip, Instant::now())
    {
        let why = format!("{ip} started {count} sign-ins in 15 minutes");
        return refuse_to(back, "rate_limited", None, &why);
    }
    let provider = match oidc.provider(false).await {
        Ok(p) => p,
        Err(e) => return unreachable(back, e),
    };
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let (url, state, nonce) = provider
        .client
        .authorize_url(
            CoreAuthenticationFlow::AuthorizationCode,
            CsrfToken::new_random,
            Nonce::new_random,
        )
        .add_scopes(oidc.config.scopes.clone())
        .set_pkce_challenge(challenge)
        .url();
    let cookie = auth::set_cookie(
        s,
        STATE_COOKIE,
        STATE_PATH,
        state.secret(),
        PENDING_FOR.as_secs(),
    );
    let pended = oidc.pending.put(
        state.into_secret(),
        Pending {
            nonce,
            verifier,
            next,
            link,
            mobile,
        },
        Instant::now(),
    );
    if !pended {
        let why = format!("{} sign-ins are already in progress", auth::MAX_TRACKED);
        return refuse_to(back, "oidc_busy", None, &why);
    }
    match cookie {
        Ok(c) => ([(header::SET_COOKIE, c)], Redirect::to(url.as_str())).into_response(),
        Err(e) => e,
    }
}

#[derive(Deserialize)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// The provider sends the browser back here: signs the user in and goes on to `next`, or
/// back to the sign-in page with why. The state cookie has done its job either way.
pub async fn callback(
    State(s): State<Shared>,
    ip: ClientIp,
    headers: HeaderMap,
    Query(q): Query<Callback>,
) -> Response {
    let Some(oidc) = &s.auth.oidc else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let pending = q
        .state
        .as_deref()
        .and_then(|state| oidc.pending.take(state, Instant::now()));
    // Only sign-ins this server started (each counted by the /start limit) are recorded:
    // anyone can call the callback with a made-up state.
    let started = pending.is_some();
    let link = pending
        .as_ref()
        .and_then(|p| p.link.as_ref().map(|l| l.user));
    let mobile = pending.as_ref().and_then(|p| p.mobile.as_deref());
    let back = back(link.is_some(), mobile);
    let mut res = finish(&s, oidc, &headers, q, pending, &back)
        .await
        .unwrap_or_else(|e| e);
    match link {
        Some(user) => connected(&s, &ip, user, &res),
        None if started => auth::audit_sign_in(&s, &ip, "oidc", None, &res),
        None => {}
    }
    match auth::set_cookie(&s, STATE_COOKIE, STATE_PATH, "", 0) {
        Ok(clear) => _ = res.headers_mut().append(header::SET_COOKIE, clear),
        Err(e) => return e,
    }
    res
}

/// The rest of the callback, for the sign-in `pending` (taken for the callback's `state`);
/// a refusal goes back to `back`.
async fn finish(
    s: &Shared,
    oidc: &Oidc,
    headers: &HeaderMap,
    q: Callback,
    pending: Option<Pending>,
    back: &str,
) -> Result<Response, Response> {
    let refuse = |code, detail, why: &str| refuse_to(back, code, detail, why);
    // The provider's words only for a sign-in this server started: anyone can write them
    // into a link.
    if let (Some(error), Some(_)) = (&q.error, &pending) {
        let detail = q.error_description.as_deref().unwrap_or(error);
        let why = format!(
            "the provider sent error={error:?}, error_description={:?}",
            q.error_description
        );
        return Err(refuse("oidc_provider_error", Some(detail), &why));
    }
    let Some(pending) = pending else {
        return Err(refuse("oidc_state", None, "state unknown or expired"));
    };
    if auth::cookie_value(headers, STATE_COOKIE) != q.state.as_deref() {
        let why = "the state cookie doesn't match: the sign-in was started in another browser";
        return Err(refuse("oidc_state", None, why));
    }
    let Some(code) = q.code else {
        return Err(refuse("oidc_exchange", None, "the provider sent no code"));
    };
    let provider = oidc
        .provider(false)
        .await
        .map_err(|e| unreachable(back, e))?;
    let tokens = provider
        .client
        .exchange_code(AuthorizationCode::new(code))
        .map_err(|e| {
            refuse(
                "oidc_provider",
                None,
                &format!("discovery found no token endpoint: {e}"),
            )
        })?
        .set_pkce_verifier(pending.verifier)
        .request_async(&oidc.http)
        .await
        .map_err(|e| exchange_failed(e, &oidc.config.redirect_uri(), back))?;
    let Some(id_token) = tokens.extra_fields().id_token() else {
        return Err(refuse(
            "oidc_token",
            None,
            "the token answer has no ID token",
        ));
    };
    let config = &oidc.config;
    let who = match identity(&provider.client, id_token, &pending.nonce, config) {
        // A key we don't know: the provider rotated its keys since discovery.
        Err(ClaimsVerificationError::SignatureVerification(
            SignatureVerificationError::NoMatchingKey,
        )) => {
            let provider = oidc
                .provider(true)
                .await
                .map_err(|e| unreachable(back, e))?;
            identity(&provider.client, id_token, &pending.nonce, config)
        }
        found => found,
    }
    .map_err(|e| {
        let source = e.source().map(|s| format!(": {s}")).unwrap_or_default();
        refuse(
            "oidc_token",
            None,
            &format!("the ID token failed a check: {e}{source}"),
        )
    })?;
    if let Some(l) = pending.link {
        return link(s, l, &who);
    }
    let user = account(s, config, &who, back)?;
    let id_token = id_token.to_string();
    match pending.mobile {
        Some(m) => {
            let url = mobile::signed_in(s, &m, headers, user, Some(&id_token)).map_err(|code| {
                let why = "the app's sign-in is gone, wasn't said yes to here, or codes are full";
                refuse(code, None, why)
            })?;
            let mut res = Redirect::to(&url).into_response();
            res.extensions_mut().insert(auth::Outcome::SignedIn(user));
            Ok(res)
        }
        None => signed_in(s, user, &id_token, &pending.next),
    }
}

/// Connects `who` to the user who started it, if their session is still theirs, unless
/// another account has it or theirs has one already.
fn link(s: &Shared, Link { user, session }: Link, who: &Identity) -> Result<Response, Response> {
    let conn = s.db();
    let max_age = s.auth.config.max_age();
    let current = db::session_user(&conn, &session, crate::now(), max_age).map_err(server_error)?;
    if current.is_none_or(|(u, _)| u.id != user) {
        let why = format!(
            "account {user} signed out before connecting {}",
            who.describe()
        );
        return Err(refuse_to(SETTINGS, "signed_out", None, &why));
    }
    match db::oidc_account(&conn, who.ids()).map_err(server_error)? {
        Some(other) if other.user.id != user => {
            let why = format!(
                "{} is connected to account {} already; not connecting it to {user}",
                who.describe(),
                other.user.id
            );
            Err(refuse_to(SETTINGS, "oidc_already_linked", None, &why))
        }
        Some(_) => Ok(Redirect::to(SETTINGS).into_response()),
        None if db::link_oidc(&conn, user, who.ids()).map_err(server_error)? => {
            eprintln!("connected OIDC {} to account {user}", who.describe());
            Ok(Redirect::to(SETTINGS).into_response())
        }
        None => {
            let why = format!(
                "account {user} is connected already; not to {}",
                who.describe()
            );
            Err(refuse_to(SETTINGS, "oidc_has_link", None, &why))
        }
    }
}

/// A connection's answer, in the audit log: connected (back to Settings), or why not.
fn connected(s: &Shared, ip: &ClientIp, user: i64, res: &Response) {
    match res.extensions().get::<auth::Outcome>() {
        Some(auth::Outcome::Refused(code)) => {
            auth::audit(s, ip, db::Who::Id(user), "oidc_link_failed", Some(code));
        }
        _ if res.status().is_redirection() => {
            auth::audit(s, ip, db::Who::Id(user), "oidc_linked", None);
        }
        // A server error: logged where it happened.
        _ => {}
    }
}

/// How an OIDC sign-in in the browser ends: `user` signed in, on to `next`. One the app
/// started ends in `mobile::signed_in` instead, with no session in the browser.
fn signed_in(s: &Shared, user: i64, id_token: &str, next: &str) -> Result<Response, Response> {
    let cookie = auth::new_session(s, user, Some(id_token))?;
    let mut res = ([(header::SET_COOKIE, cookie)], Redirect::to(next)).into_response();
    res.extensions_mut().insert(auth::Outcome::SignedIn(user));
    Ok(res)
}

/// The provider's answer to the code exchange, as a refusal.
fn exchange_failed<E: std::error::Error + Send + Sync + 'static>(
    e: RequestTokenError<E, StandardErrorResponse<CoreErrorResponseType>>,
    redirect_uri: &str,
    back: &str,
) -> Response {
    let refuse = |code, detail, why: &str| refuse_to(back, code, detail, why);
    match e {
        RequestTokenError::ServerResponse(r) => {
            let description = r.error_description().map(String::as_str);
            let why = format!(
                "the provider refused the code: {} {description:?} (the redirect URI sent was \
                 {redirect_uri})",
                r.error()
            );
            let detail = description.map_or_else(|| r.error().to_string(), str::to_owned);
            refuse("oidc_exchange", Some(&detail), &why)
        }
        RequestTokenError::Request(e) => {
            let why = format!("the token request failed: {:#}", anyhow::Error::from(e));
            refuse("oidc_provider", None, &why)
        }
        // Display only: neither shows the answer's body, which may hold tokens.
        e => refuse(
            "oidc_exchange",
            None,
            &format!("the token answer couldn't be read: {e}"),
        ),
    }
}

/// Who signed in, from a verified ID token.
struct Identity {
    issuer: String,
    subject: String,
    email: Option<String>,
    email_verified: bool,
    username: Option<String>,
    /// Whether they are in `OIDC_ADMIN_GROUP`; `None` without it, or without the groups
    /// claim.
    admin: Option<bool>,
}

impl Identity {
    fn ids(&self) -> (&str, &str) {
        (&self.issuer, &self.subject)
    }

    /// For the log.
    fn describe(&self) -> String {
        format!(
            "sub {:?}, email {:?}, username {:?}",
            self.subject, self.email, self.username
        )
    }
}

/// The ID token's claims, checked: signature, issuer, audience, expiry and nonce.
fn identity(
    client: &Client,
    token: &IdToken,
    nonce: &Nonce,
    config: &Config,
) -> Result<Identity, ClaimsVerificationError> {
    let c = token.claims(&client.id_token_verifier(), nonce)?;
    let admin = config.admin_group.as_ref().and_then(|(claim, group)| {
        match c.additional_claims().0.get(claim) {
            Some(serde_json::Value::Array(groups)) => {
                Some(groups.iter().any(|g| g.as_str() == Some(group)))
            }
            Some(serde_json::Value::String(g)) => Some(g == group),
            // Not sent (a provider without the scope mapping): the role stays as it is.
            _ => {
                eprintln!(
                    "OIDC: the ID token has no {claim:?} claim (OIDC_GROUPS_CLAIM) holding \
                     groups; the role is left as it is"
                );
                None
            }
        }
    });
    Ok(Identity {
        issuer: c.issuer().as_str().to_owned(),
        subject: c.subject().as_str().to_owned(),
        email: c.email().map(|e| e.as_str().to_owned()),
        email_verified: c.email_verified() == Some(true),
        username: c.preferred_username().map(|u| u.as_str().to_owned()),
        admin,
    })
}

/// The account `who` signs in to (linked before, linked now, or new), with their role from
/// the groups claim; or a refusal.
fn account(s: &Shared, config: &Config, who: &Identity, back: &str) -> Result<i64, Response> {
    let conn = s.db();
    let found = db::oidc_account(&conn, who.ids()).map_err(server_error)?;
    let account = match found {
        Some(a) => a,
        None => {
            link_or_register(&conn, config, who, back)?;
            db::oidc_account(&conn, who.ids())
                .map_err(server_error)?
                .expect("just linked")
        }
    };
    let user = account.user;
    let name = || db::me(&conn, user.id).map(|m| m.username.unwrap_or_default());
    if account.disabled {
        let name = name().map_err(server_error)?;
        let why = format!("{name:?} is turned off");
        return Err(refuse_to(back, "disabled", None, &why));
    }
    let role = match who.admin {
        Some(true) => Role::Admin,
        Some(false) => Role::User,
        None => return Ok(user.id),
    };
    if role != user.role && !db::set_role(&conn, user.id, role).map_err(server_error)? {
        let name = name().map_err(server_error)?;
        eprintln!("not demoting {name:?}: the last admin (not in OIDC_ADMIN_GROUP)");
    }
    Ok(user.id)
}

/// A first sign-in: completes the placeholder first admin for a member of the admin group,
/// else links to an account by `OIDC_LINK_BY`, else registers one with `OIDC_AUTO_REGISTER`.
fn link_or_register(
    conn: &rusqlite::Connection,
    config: &Config,
    who: &Identity,
    back: &str,
) -> Result<(), Response> {
    let name = who
        .username
        .as_deref()
        .or(who.email.as_deref())
        .unwrap_or(&who.subject);
    let register = |first_admin| {
        db::register_oidc(
            conn,
            name,
            who.email.as_deref(),
            who.ids(),
            first_admin,
            now(),
        )
        .map_err(server_error)
    };
    if who.admin == Some(true) && db::in_setup(conn).map_err(server_error)? {
        register(true)?;
        eprintln!(
            "created admin from OIDC ({}), in OIDC_ADMIN_GROUP",
            who.describe()
        );
        return Ok(());
    }
    let verified = who.email_verified || config.trust_unverified_email;
    let value = match config.link_by {
        Some(LinkBy::Email) => who.email.as_deref().filter(|_| verified),
        Some(LinkBy::Username) => who.username.as_deref(),
        None => None,
    };
    if let (Some(by), Some(value)) = (config.link_by, value) {
        let found = db::unlinked(conn, by, value).map_err(server_error)?;
        let refused = match found[..] {
            [] => None,
            // preferred_username is the user's to choose at most providers.
            [user] if by == LinkBy::Username && user.role == Role::Admin => Some(format!(
                "{value:?} names an admin, and OIDC_LINK_BY=username never links to an admin \
                 (an admin links them by hand)"
            )),
            [user] => {
                let id = user.id;
                if db::link_oidc(conn, id, who.ids()).map_err(server_error)? {
                    eprintln!("linked OIDC {} to account {id} by {by:?}", who.describe());
                    return Ok(());
                }
                Some(format!(
                    "account {id} was linked to another identity meanwhile"
                ))
            }
            _ => Some(format!("several accounts share the {by:?} {value:?}")),
        };
        if let Some(why) = refused {
            let why = format!("{why}; not linking {}", who.describe());
            return Err(refuse_to(back, "oidc_no_account", None, &why));
        }
    }
    if config.auto_register {
        register(false)?;
        eprintln!("registered an account from OIDC ({})", who.describe());
        return Ok(());
    }
    if config.link_by == Some(LinkBy::Email) && who.email.is_some() && !verified {
        let why = format!(
            "{:?} isn't verified by the provider (email_verified isn't true), so it isn't \
             matched to an account; OIDC_TRUST_UNVERIFIED_EMAIL=true allows it",
            who.email
        );
        return Err(refuse_to(back, "oidc_unverified_email", None, &why));
    }
    let why = format!(
        "no account matches {}, and OIDC_AUTO_REGISTER is off",
        who.describe()
    );
    Err(refuse_to(back, "oidc_no_account", None, &why))
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, os::fd::AsRawFd, path::PathBuf};

    use axum::{
        Json, Router,
        routing::{get, post},
    };
    use base64::Engine as _;
    use openidconnect::{
        IdTokenClaims, JsonWebKeyId, PrivateSigningKey, core::CoreRsaPrivateSigningKey,
    };
    use serde_json::{Value, json};

    use super::*;
    use crate::auth::tests::{Answer, call, on, send, server, set_up};
    use axum::http::HeaderValue;

    const CLIENT: &str = "earmark";
    const SECRET: &str = "client-secret-7f3a91";
    const CODE: &str = "code-5b2d0e";
    const ACCESS: &str = "access-token-9c1e44";

    /// The provider, in-process: discovery, keys and a token endpoint whose next answer the
    /// test sets.
    struct Mock {
        issuer: String,
        keys: Mutex<Vec<Value>>,
        token: Mutex<(StatusCode, Value)>,
        /// The token requests' bodies.
        sent: Mutex<Vec<String>>,
    }

    fn key(pem: u8, kid: &str) -> CoreRsaPrivateSigningKey {
        let pem = match pem {
            1 => include_str!("../testdata/oidc-key-1.pem"),
            _ => include_str!("../testdata/oidc-key-2.pem"),
        };
        CoreRsaPrivateSigningKey::from_pem(pem, Some(JsonWebKeyId::new(kid.into()))).unwrap()
    }

    fn jwk(key: &CoreRsaPrivateSigningKey) -> Value {
        serde_json::to_value(key.as_verification_key()).unwrap()
    }

    async fn mock() -> Arc<Mock> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let m = Arc::new(Mock {
            issuer,
            keys: Mutex::new(vec![jwk(&key(1, "k1"))]),
            token: Mutex::new((StatusCode::OK, Value::Null)),
            sent: Mutex::default(),
        });
        let discovery = |State(m): State<Arc<Mock>>| async move {
            let at = |path: &str| format!("{}/{path}", m.issuer);
            Json(json!({
                "issuer": m.issuer,
                "authorization_endpoint": at("authorize"),
                "token_endpoint": at("token"),
                "jwks_uri": at("jwks"),
                "end_session_endpoint": at("end-session"),
                "response_types_supported": ["code"],
                "subject_types_supported": ["public"],
                "id_token_signing_alg_values_supported": ["RS256"],
            }))
        };
        let app = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route(
                "/jwks",
                get(|State(m): State<Arc<Mock>>| async move {
                    Json(json!({ "keys": *m.keys.lock().unwrap() }))
                }),
            )
            .route(
                "/token",
                post(|State(m): State<Arc<Mock>>, body: String| async move {
                    m.sent.lock().unwrap().push(body);
                    let (status, answer) = m.token.lock().unwrap().clone();
                    (status, Json(answer))
                }),
            )
            .with_state(m.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        m
    }

    fn config(issuer: &str) -> Config {
        Config {
            issuer: IssuerUrl::new(issuer.into()).unwrap(),
            client_id: ClientId::new(CLIENT.into()),
            secret: ClientSecret::new(SECRET.into()),
            scopes: vec![Scope::new("email".into())],
            button_text: "Sign in with SSO".into(),
            auto_launch: false,
            auto_register: false,
            link_by: Some(LinkBy::Email),
            trust_unverified_email: false,
            admin_group: Some(("groups".into(), "earmark-admins".into())),
            public: "http://earmark.test".into(),
        }
    }

    struct Test {
        s: Shared,
        app: Router,
        m: Arc<Mock>,
    }

    async fn test(change: impl FnOnce(&mut Config)) -> Test {
        let m = mock().await;
        let mut oidc = config(&m.issuer);
        change(&mut oidc);
        let (s, app) = server(auth::Config {
            oidc: Some(oidc),
            ..on()
        });
        Test { s, app, m }
    }

    impl Test {
        /// A user linked to the identity `sub`, an admin or not.
        fn linked(&self, name: &str, sub: &str, admin: bool) -> i64 {
            let conn = self.s.db();
            let id = db::test_user(&conn, name);
            conn.execute(
                "UPDATE users SET oidc_issuer = ?2, oidc_subject = ?3,
                   role = iif(?4, 'admin', 'user') WHERE id = ?1",
                rusqlite::params![id, self.m.issuer, sub, admin],
            )
            .unwrap();
            id
        }

        fn role(&self, id: i64) -> Role {
            db::me(&self.s.db(), id).unwrap().role
        }

        /// Starts a sign-in to `/books/1`; the provider's address and the state cookie.
        async fn start(&self, next: &str) -> (HashMap<String, String>, String) {
            let uri = format!("/api/auth/oidc/start?next={}", urlencode(next));
            self.start_at(&uri, None).await
        }

        /// Starts at `uri` with `session`: the provider's query, and the state cookie.
        async fn start_at(
            &self,
            uri: &str,
            session: Option<&str>,
        ) -> (HashMap<String, String>, String) {
            let a = call(&self.app, "GET", uri, session, None).await;
            assert_eq!(a.status, StatusCode::SEE_OTHER, "{:?}", a.headers);
            let to = url::Url::parse(location(&a)).unwrap();
            assert!(
                to.as_str()
                    .starts_with(&format!("{}/authorize", self.m.issuer))
            );
            (to.query_pairs().into_owned().collect(), a.cookie())
        }

        /// Signs in to `/books/1` with an ID token for "ada-sub" (`change` changes its claims)
        /// signed with `key`: the callback's answer.
        async fn sign_in(
            &self,
            key: &CoreRsaPrivateSigningKey,
            change: impl FnOnce(&mut Value),
        ) -> Answer {
            let (to, cookie) = self.start("/books/1").await;
            self.answer(&to, &cookie, key, change).await
        }

        /// The provider's answer to the sign-in started with `to` and `cookie`: an ID token
        /// for "ada-sub", changed by `change`.
        async fn answer(
            &self,
            to: &HashMap<String, String>,
            cookie: &str,
            key: &CoreRsaPrivateSigningKey,
            change: impl FnOnce(&mut Value),
        ) -> Answer {
            let mut claims = json!({
                "iss": self.m.issuer,
                "aud": [CLIENT],
                "exp": now() + 300,
                "iat": now(),
                "nonce": to["nonce"],
                "sub": "ada-sub",
                "email": "ada@example.com",
                "email_verified": true,
                "preferred_username": "ada",
                "groups": ["readers", "earmark-admins"],
            });
            change(&mut claims);
            let answer = json!({
                "access_token": ACCESS,
                "token_type": "Bearer",
                "expires_in": 300,
                "id_token": id_token(claims, key),
            });
            *self.m.token.lock().unwrap() = (StatusCode::OK, answer);
            self.callback(&format!("code={CODE}&state={}", to["state"]), cookie)
                .await
        }

        async fn callback(&self, query: &str, cookie: &str) -> Answer {
            let uri = format!("/api/auth/oidc/callback?{query}");
            call(&self.app, "GET", &uri, Some(cookie), None).await
        }
    }

    fn id_token(claims: Value, key: &CoreRsaPrivateSigningKey) -> String {
        let claims: IdTokenClaims<Extra, CoreGenderClaim> = serde_json::from_value(claims).unwrap();
        let alg = CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256;
        IdToken::new(claims, key, alg, None, None)
            .unwrap()
            .to_string()
    }

    fn urlencode(s: &str) -> String {
        url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
    }

    fn location(a: &Answer) -> &str {
        a.headers[header::LOCATION].to_str().unwrap()
    }

    /// The error code a failed sign-in went back to the sign-in page with.
    fn error(a: &Answer) -> String {
        let to = url::Url::parse("http://x")
            .unwrap()
            .join(location(a))
            .unwrap();
        assert_eq!(to.path(), "/sign-in", "{}", location(a));
        let q: HashMap<_, _> = to.query_pairs().into_owned().collect();
        q["error"].clone()
    }

    /// Everything this process writes to stderr from now on: nextest runs each test in its
    /// own process, without capturing output inside it.
    struct Logs(PathBuf);

    fn logs() -> Logs {
        let path = std::env::temp_dir().join(format!("earmark-logs-{}", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        // SAFETY: fd 2 is replaced by an open file; the file stays open through the dup.
        assert_eq!(unsafe { libc::dup2(file.as_raw_fd(), 2) }, 2);
        Logs(path)
    }

    impl Logs {
        fn text(&self) -> String {
            std::fs::read_to_string(&self.0).unwrap()
        }
    }

    impl Drop for Logs {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).ok();
        }
    }

    #[tokio::test]
    async fn a_linked_user_signs_in_and_goes_on_to_next() {
        let t = test(|_| {}).await;
        t.linked("ada", "ada-sub", false);
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(location(&a), "/books/1");
        let session = a.cookie();
        assert!(session.starts_with("earmark_session="), "{session}");
        let me = call(&t.app, "GET", "/api/auth", Some(&session), None).await;
        assert_eq!(me.body["user"]["username"], "ada");
        // The state cookie is cleared.
        let cleared = a.headers.get_all(header::SET_COOKIE).iter().any(|c| {
            let c = c.to_str().unwrap();
            c.starts_with("earmark_oidc=;") && c.contains("Max-Age=0")
        });
        assert!(cleared);

        // Signing out ends the provider's session too.
        let out = call(&t.app, "POST", "/api/auth/sign-out", Some(&session), None).await;
        let logout = url::Url::parse(out.body["logoutUrl"].as_str().unwrap()).unwrap();
        assert!(
            logout
                .as_str()
                .starts_with(&format!("{}/end-session", t.m.issuer))
        );
        let q: HashMap<_, _> = logout.query_pairs().into_owned().collect();
        assert_eq!(q["post_logout_redirect_uri"], "http://earmark.test/sign-in");
        assert!(q.contains_key("id_token_hint"));
    }

    #[tokio::test]
    async fn an_unlinked_user_with_a_verified_email_is_linked_then_found_by_sub() {
        let t = test(|c| c.admin_group = None).await;
        let id = db::test_user(&t.s.db(), "Ada Lovelace");
        t.s.db()
            .execute(
                "UPDATE users SET email = 'ADA@example.com' WHERE id = ?1",
                [id],
            )
            .unwrap();
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(location(&a), "/books/1");
        let changed = t
            .sign_in(&key(1, "k1"), |c| {
                c["email"] = json!("ada@elsewhere.example")
            })
            .await;
        assert_eq!(location(&changed), "/books/1");
        let me = call(&t.app, "GET", "/api/auth", Some(&changed.cookie()), None).await;
        assert_eq!(me.body["user"]["id"], id.to_string());
    }

    #[tokio::test]
    async fn an_unknown_or_reused_state_or_another_browser_is_refused() {
        let t = test(|_| {}).await;
        t.linked("ada", "ada-sub", false);
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(location(&a), "/books/1");
        let (to, cookie) = t.start("/").await;
        let unknown = t
            .callback(&format!("code={CODE}&state=made-up"), &cookie)
            .await;
        assert_eq!(error(&unknown), "oidc_state");
        // The right state, from a browser that didn't start it.
        let query = format!("code={CODE}&state={}", to["state"]);
        let elsewhere = t.callback(&query, "earmark_oidc=other").await;
        assert_eq!(error(&elsewhere), "oidc_state");
        // Taken by that try: once only.
        let again = t.callback(&query, &cookie).await;
        assert_eq!(error(&again), "oidc_state");
        // The audit log has the sign-in, and the refusal of a sign-in this server started,
        // with its reason; not made-up or spent states, which anyone can send.
        let log: Vec<_> = db::audit_log(&t.s.db())
            .unwrap()
            .into_iter()
            .rev()
            .map(|e| (e.event, e.username, e.detail.unwrap_or_default()))
            .collect();
        let ada = Some("ada".to_owned());
        let refused = ("sign_in_failed".to_owned(), None, "oidc_state".to_owned());
        assert_eq!(
            log,
            [("sign_in".to_owned(), ada, "oidc".to_owned()), refused]
        );
    }

    /// Every failed check of the ID token is `oidc_token`, with which one in the log.
    #[tokio::test]
    async fn an_id_token_that_fails_a_check_is_refused_saying_which() {
        let logs = logs();
        let t = test(|_| {}).await;
        t.linked("ada", "ada-sub", false);
        let k1 = key(1, "k1");
        // What the log says, how the token is changed, and the key that signs it.
        type Case<'a> = (
            &'a str,
            Box<dyn FnOnce(&mut Value)>,
            &'a CoreRsaPrivateSigningKey,
        );
        let cases: [Case; 4] = [
            ("nonce", Box::new(|c| c["nonce"] = json!("another")), &k1),
            ("Expired", Box::new(|c| c["exp"] = json!(now() - 3600)), &k1),
            (
                "found audiences",
                Box::new(|c| c["aud"] = json!(["someone-else"])),
                &k1,
            ),
            ("Signature", Box::new(|_| {}), &key(2, "k1")),
        ];
        for (logged, change, key) in cases {
            let a = t.sign_in(key, change).await;
            assert_eq!(error(&a), "oidc_token", "{logged}");
            assert!(logs.text().contains(logged), "{logged}: {}", logs.text());
        }
        // The audience line names the expected one and what came.
        assert!(logs.text().contains(CLIENT) && logs.text().contains("someone-else"));
    }

    #[tokio::test]
    async fn a_new_signing_key_is_found_by_discovering_again() {
        let t = test(|_| {}).await;
        t.linked("ada", "ada-sub", false);
        assert_eq!(
            location(&t.sign_in(&key(1, "k1"), |_| {}).await),
            "/books/1"
        );
        let rotated = key(2, "k2");
        *t.m.keys.lock().unwrap() = vec![jwk(&rotated)];
        assert_eq!(location(&t.sign_in(&rotated, |_| {}).await), "/books/1");
    }

    #[tokio::test]
    async fn the_providers_refusals_reach_the_screen_in_its_words() {
        let logs = logs();
        let t = test(|_| {}).await;
        let (to, cookie) = t.start("/").await;
        *t.m.token.lock().unwrap() = (
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_grant", "error_description": "The code has expired." }),
        );
        let a = t
            .callback(&format!("code={CODE}&state={}", to["state"]), &cookie)
            .await;
        assert_eq!(
            location(&a),
            "/sign-in?error=oidc_exchange&detail=The+code+has+expired."
        );
        assert!(logs.text().contains("invalid_grant"));
        assert!(
            logs.text()
                .contains("http://earmark.test/api/auth/oidc/callback")
        );

        let (to, cookie) = t.start("/").await;
        let query = format!(
            "error=access_denied&error_description=Not+for+you&state={}",
            to["state"]
        );
        let a = t.callback(&query, &cookie).await;
        assert_eq!(
            location(&a),
            "/sign-in?error=oidc_provider_error&detail=Not+for+you"
        );
        // A link someone wrote, not a sign-in this server started: no provider text.
        let crafted = "error=x&error_description=Call+555-0100&state=made-up";
        let a = t.callback(crafted, &cookie).await;
        assert_eq!(location(&a), "/sign-in?error=oidc_state");
    }

    /// Without a verified email nothing links: with auto-register on, a new account is made;
    /// off, refused saying why.
    #[tokio::test]
    async fn an_unverified_email_never_links() {
        for register in [false, true] {
            let t = test(|c| {
                c.auto_register = register;
                c.admin_group = None;
            })
            .await;
            let ada = db::test_user(&t.s.db(), "someone");
            t.s.db()
                .execute(
                    "UPDATE users SET email = 'ada@example.com' WHERE id = ?1",
                    [ada],
                )
                .unwrap();
            let a = t
                .sign_in(&key(1, "k1"), |c| c["email_verified"] = json!(false))
                .await;
            if register {
                let me = call(&t.app, "GET", "/api/auth", Some(&a.cookie()), None).await;
                assert_ne!(me.body["user"]["id"], ada.to_string());
                assert_eq!(me.body["user"]["username"], "ada");
            } else {
                assert_eq!(error(&a), "oidc_unverified_email");
            }
        }
    }

    #[tokio::test]
    async fn an_unknown_user_is_refused_or_registered_with_a_free_name() {
        let t = test(|_| {}).await;
        set_up(&t.s, &t.app).await;
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(error(&a), "oidc_no_account");

        let t = test(|c| c.auto_register = true).await;
        // "Ada" from setup, without an email: the new account is "ada2", in the group so admin.
        set_up(&t.s, &t.app).await;
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        let me = call(&t.app, "GET", "/api/auth", Some(&a.cookie()), None).await;
        assert_eq!(me.body["user"]["username"], "ada2");
        assert_eq!(me.body["user"]["role"], "admin");
    }

    #[tokio::test]
    async fn the_role_follows_the_admin_group_at_every_sign_in() {
        let t = test(|_| {}).await;
        set_up(&t.s, &t.app).await;
        let ada = t.linked("ada l", "ada-sub", false);
        t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(t.role(ada), Role::Admin);
        t.sign_in(&key(1, "k1"), |c| c["groups"] = json!(["readers"]))
            .await;
        assert_eq!(t.role(ada), Role::User);
    }

    #[tokio::test]
    async fn the_last_admin_is_never_demoted() {
        let logs = logs();
        let t = test(|_| {}).await;
        let ada = t.linked("ada", "ada-sub", true);
        // The placeholder first admin can't sign in, so doesn't count.
        let a = t.sign_in(&key(1, "k1"), |c| c["groups"] = json!([])).await;
        assert_eq!(location(&a), "/books/1");
        assert_eq!(t.role(ada), Role::Admin);
        assert!(
            logs.text()
                .contains(r#"not demoting "ada": the last admin (not in OIDC_ADMIN_GROUP)"#),
            "{}",
            logs.text()
        );
    }

    #[tokio::test]
    async fn a_turned_off_account_cant_sign_in_through_the_provider() {
        let t = test(|_| {}).await;
        let ada = t.linked("ada", "ada-sub", false);
        t.s.db()
            .execute("UPDATE users SET disabled = 1 WHERE id = ?1", [ada])
            .unwrap();
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(error(&a), "disabled");
        assert!(
            !a.headers
                .get_all(header::SET_COOKIE)
                .iter()
                .any(|c| { c.to_str().unwrap().starts_with("earmark_session=") })
        );
    }

    /// A sign-in the app started ends at the app's URI with a code, leaving no session in
    /// the browser; a refusal goes back to the sign-in page still for the app.
    #[tokio::test]
    async fn a_sign_in_the_app_started_returns_to_it_with_a_code_and_no_session() {
        use crate::mobile::tests::{confirmed, returned};
        let t = test(|_| {}).await;
        let (mobile, yes) = confirmed(&t.app).await;
        let uri = format!("/api/auth/oidc/start?mobile={mobile}");
        // Not said yes to in this browser: back to the page that asks, not to the provider.
        let a = call(&t.app, "GET", &uri, None, None).await;
        assert_eq!(location(&a), format!("/sign-in?mobile={mobile}"));
        let (to, cookie) = t.start_at(&uri, Some(&yes)).await;
        let cookie = format!("{cookie}; {yes}");
        let refused = t
            .answer(&to, &cookie, &key(1, "k1"), |c| c["groups"] = json!([]))
            .await;
        assert_eq!(error(&refused), "oidc_no_account");
        assert!(location(&refused).starts_with(&format!("/sign-in?mobile={mobile}&")));

        t.linked("ada", "ada-sub", false);
        let (to, cookie) = t.start_at(&uri, Some(&yes)).await;
        let a = t
            .answer(&to, &format!("{cookie}; {yes}"), &key(1, "k1"), |_| {})
            .await;
        assert_eq!(returned(location(&a))["state"], "st8");
        let session = a
            .headers
            .get_all(header::SET_COOKIE)
            .iter()
            .any(|c| c.to_str().unwrap().starts_with("earmark_session="));
        assert!(!session, "the browser stays signed out");
    }

    /// A flood of starts can't push out a sign-in in progress: past the cap, new ones wait.
    #[tokio::test]
    async fn starts_past_the_cap_are_refused_not_the_ones_in_progress() {
        let t = test(|_| {}).await;
        let oidc = t.s.auth.oidc.as_ref().unwrap();
        let (real, _) = t.start("/").await;
        for n in 1..auth::MAX_TRACKED {
            let p = Pending {
                nonce: Nonce::new(n.to_string()),
                verifier: PkceCodeVerifier::new(n.to_string()),
                next: "/".into(),
                link: None,
                mobile: None,
            };
            assert!(oidc.pending.put(n.to_string(), p, Instant::now()));
        }
        let a = call(&t.app, "GET", "/api/auth/oidc/start", None, None).await;
        assert_eq!(error(&a), "oidc_busy");
        let now = Instant::now();
        assert!(oidc.pending.take(&real["state"], now).is_some());
    }

    /// A signed-in user connects their identity from Settings: it then signs in to their
    /// account. One already connected to another account is refused, and nothing changes.
    #[tokio::test]
    async fn a_user_connects_their_identity_unless_another_account_has_it() {
        let t = test(|c| c.admin_group = None).await;
        let ada = set_up(&t.s, &t.app).await;
        let bob = t.linked("bob", "bob-sub", false);
        let connect = |sub: &'static str| {
            let t = &t;
            let ada = &ada;
            async move {
                let (to, cookie) = t.start_at("/api/me/oidc/connect", Some(ada)).await;
                t.answer(&to, &cookie, &key(1, "k1"), |c| c["sub"] = json!(sub))
                    .await
            }
        };
        let taken = connect("bob-sub").await;
        assert_eq!(
            location(&taken),
            "/settings/account?error=oidc_already_linked"
        );
        assert_eq!(
            db::oidc_account(&t.s.db(), (&t.m.issuer, "bob-sub"))
                .unwrap()
                .unwrap()
                .user
                .id,
            bob
        );
        let me = call(&t.app, "GET", "/api/auth", Some(&ada), None).await;
        assert_eq!(me.body["user"]["oidcLinked"], false);

        let done = connect("ada-sub").await;
        assert_eq!(location(&done), "/settings/account");
        // No new session: the user was signed in already.
        assert!(
            !done
                .headers
                .get_all(header::SET_COOKIE)
                .iter()
                .any(|c| { c.to_str().unwrap().starts_with("earmark_session=") })
        );
        let me = call(&t.app, "GET", "/api/auth", Some(&ada), None).await;
        assert_eq!(me.body["user"]["oidcLinked"], true);
        let signed_in = t.sign_in(&key(1, "k1"), |_| {}).await;
        let as_who = call(&t.app, "GET", "/api/auth", Some(&signed_in.cookie()), None).await;
        assert_eq!(as_who.body["user"]["username"], "Ada");

        let log: Vec<_> = db::audit_log(&t.s.db())
            .unwrap()
            .into_iter()
            .rev()
            .skip(1) // setup's sign-in
            .map(|e| (e.event, e.detail))
            .collect();
        assert_eq!(
            log[..2],
            [
                (
                    "oidc_link_failed".into(),
                    Some("oidc_already_linked".into())
                ),
                ("oidc_linked".into(), None)
            ]
        );
        // Signed out, there's no one to connect to.
        let out = call(&t.app, "GET", "/api/me/oidc/connect", None, None).await;
        assert_eq!(out.status, StatusCode::UNAUTHORIZED);
    }

    /// Only the user's own session, on this site, connects an identity: not an API key
    /// (it would become a sign-in that outlives the key), not another site, not a session
    /// signed out before the provider answered; and a connected account keeps its identity.
    #[tokio::test]
    async fn connecting_needs_the_users_own_session() {
        let t = test(|c| c.admin_group = None).await;
        let ada = set_up(&t.s, &t.app).await;
        let new_key = json!({ "name": "script", "expiresAt": null });
        let key_made = call(
            &t.app,
            "POST",
            "/api/me/keys",
            Some(&ada),
            Some(new_key.clone()),
        )
        .await;
        let api_key = format!("Bearer {}", key_made.body["key"].as_str().unwrap());
        let with = |method: &str, uri: &str, name: &'static str, value: &str| {
            let mut req = auth::tests::request(method, uri, None, Some(new_key.to_string()));
            req.headers_mut()
                .insert(name, HeaderValue::from_str(value).unwrap());
            send(&t.app, req)
        };
        for (method, uri) in [
            ("GET", "/api/me/oidc/connect"),
            ("POST", "/api/me/keys"),
            ("DELETE", "/api/me/keys/1"),
        ] {
            let by_key = with(method, uri, "authorization", &api_key).await;
            assert_eq!(by_key.status, StatusCode::FORBIDDEN, "{method} {uri}");
            assert_eq!(by_key.code(), "session_required");
        }
        // The key still reads as its user.
        let me = with("GET", "/api/auth", "authorization", &api_key).await;
        assert_eq!(me.body["user"]["username"], "Ada");

        let mut req = auth::tests::request("GET", "/api/me/oidc/connect", Some(&ada), None);
        req.headers_mut()
            .insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert_eq!(
            location(&send(&t.app, req).await),
            "/settings/account?error=origin"
        );

        let (to, cookie) = t.start_at("/api/me/oidc/connect", Some(&ada)).await;
        call(&t.app, "POST", "/api/auth/sign-out", Some(&ada), None).await;
        let late = t.answer(&to, &cookie, &key(1, "k1"), |_| {}).await;
        assert_eq!(location(&late), "/settings/account?error=signed_out");
        assert!(
            db::oidc_account(&t.s.db(), (&t.m.issuer, "ada-sub"))
                .unwrap()
                .is_none()
        );

        let ada = auth::tests::sign_in(&t.app, "ada", "correct horse")
            .await
            .cookie();
        let (to, cookie) = t.start_at("/api/me/oidc/connect", Some(&ada)).await;
        let done = t.answer(&to, &cookie, &key(1, "k1"), |_| {}).await;
        assert_eq!(location(&done), "/settings/account");
        let (to, cookie) = t.start_at("/api/me/oidc/connect", Some(&ada)).await;
        let again = t
            .answer(&to, &cookie, &key(1, "k1"), |c| c["sub"] = json!("eve-sub"))
            .await;
        assert_eq!(location(&again), "/settings/account?error=oidc_has_link");
        assert!(
            db::oidc_account(&t.s.db(), (&t.m.issuer, "ada-sub"))
                .unwrap()
                .is_some()
        );
        assert!(
            db::oidc_account(&t.s.db(), (&t.m.issuer, "eve-sub"))
                .unwrap()
                .is_none()
        );
    }

    /// Each start holds a pending sign-in: past 20 in 15 minutes from one IP, one per 30
    /// seconds; another IP isn't held up.
    #[tokio::test]
    async fn starts_are_limited_per_ip() {
        let t = test(|_| {}).await;
        let start = |ip: &str| {
            let req = auth::tests::from_ip(
                auth::tests::request("GET", "/api/auth/oidc/start", None, None),
                ip,
            );
            send(&t.app, req)
        };
        let to_provider = |a: &Answer| location(a).starts_with("http://127.0.0.1:");
        for _ in 0..20 {
            assert!(to_provider(&start("203.0.113.7").await));
        }
        assert_eq!(error(&start("203.0.113.7").await), "rate_limited");
        assert!(to_provider(&start("203.0.113.8").await));
    }

    /// A provider that doesn't send the groups claim leaves roles alone: it can't demote.
    #[tokio::test]
    async fn without_the_groups_claim_the_role_stays() {
        let logs = logs();
        let t = test(|_| {}).await;
        set_up(&t.s, &t.app).await;
        let ada = t.linked("ada l", "ada-sub", true);
        let a = t
            .sign_in(&key(1, "k1"), |c| {
                _ = c.as_object_mut().unwrap().remove("groups")
            })
            .await;
        assert_eq!(location(&a), "/books/1");
        assert_eq!(t.role(ada), Role::Admin);
        assert!(logs.text().contains("OIDC_GROUPS_CLAIM"), "{}", logs.text());
    }

    /// preferred_username is the user's to choose: it never links to an admin.
    #[tokio::test]
    async fn linking_by_username_never_takes_an_admin() {
        for (role, expected) in [(Role::Admin, false), (Role::User, true)] {
            let t = test(|c| {
                c.link_by = Some(LinkBy::Username);
                c.admin_group = None;
            })
            .await;
            let ada = db::test_user(&t.s.db(), "ada");
            db::set_role(&t.s.db(), ada, role).unwrap();
            let a = t.sign_in(&key(1, "k1"), |_| {}).await;
            let linked = db::oidc_account(&t.s.db(), (&t.m.issuer, "ada-sub")).unwrap();
            assert_eq!(linked.is_some(), expected, "{role:?}");
            if !expected {
                assert_eq!(error(&a), "oidc_no_account");
            }
        }
    }

    /// Two accounts with the email: which one is the person's isn't known, so neither.
    #[tokio::test]
    async fn an_email_two_accounts_share_links_to_neither() {
        let t = test(|c| c.admin_group = None).await;
        for name in ["ada", "ada again"] {
            let id = db::test_user(&t.s.db(), name);
            t.s.db()
                .execute(
                    "UPDATE users SET email = 'ada@example.com' WHERE id = ?1",
                    [id],
                )
                .unwrap();
        }
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        assert_eq!(error(&a), "oidc_no_account");
    }

    /// In setup, a member of the admin group completes the first admin.
    #[tokio::test]
    async fn the_first_admin_can_come_from_the_provider() {
        let t = test(|_| {}).await;
        let not_admin = t
            .sign_in(&key(1, "k1"), |c| c["groups"] = json!(["readers"]))
            .await;
        assert_eq!(error(&not_admin), "oidc_no_account");
        let no_claim = t
            .sign_in(&key(1, "k1"), |c| {
                _ = c.as_object_mut().unwrap().remove("groups")
            })
            .await;
        assert_eq!(error(&no_claim), "oidc_no_account");
        let a = t.sign_in(&key(1, "k1"), |_| {}).await;
        let me = call(&t.app, "GET", "/api/auth", Some(&a.cookie()), None).await;
        assert_eq!(me.body["user"]["id"], "1");
        assert_eq!(me.body["setup"], false);
    }

    #[tokio::test]
    async fn next_is_only_a_path_on_this_site() {
        let t = test(|_| {}).await;
        let (to, _) = t.start("https://evil.example").await;
        let pending = t.s.auth.oidc.as_ref().unwrap();
        let pending = pending.pending.take(&to["state"], Instant::now()).unwrap();
        assert_eq!(pending.next, "/");
    }

    /// The cases of the web app's `safeNext`.
    #[test]
    fn safe_next_matches_the_web_apps() {
        assert_eq!(
            safe_next(Some("/books/7?mode=listen")),
            "/books/7?mode=listen"
        );
        for next in [
            "https://evil.example",
            "//evil.example",
            "/\\evil.example",
            "/\t/evil.example",
            "/.//evil.example",
            "/..//evil.example",
            "/a/..//evil.example",
            "/%2e//evil.example",
            "/./\\evil.example",
        ] {
            assert_eq!(safe_next(Some(next)), "/", "{next:?}");
        }
        assert_eq!(safe_next(None), "/");
    }

    /// With the provider down, the server starts, says so, and passwords still sign in.
    #[tokio::test]
    async fn a_provider_thats_down_leaves_password_sign_in_working() {
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let (s, app) = server(auth::Config {
            oidc: Some(config(&issuer)),
            ..on()
        });
        let logs = logs();
        s.auth.oidc.as_ref().unwrap().discover().await;
        let a = call(&app, "GET", "/api/auth/oidc/start", None, None).await;
        assert_eq!(location(&a), "/sign-in?error=oidc_provider");
        // Remembered: the sign-in didn't ask the provider again.
        assert!(logs.text().contains("s ago)"), "{}", logs.text());
        set_up(&s, &app).await;
        let body = json!({ "username": "ada", "password": "correct horse" });
        let signed_in = call(&app, "POST", "/api/auth/sign-in", None, Some(body)).await;
        assert_eq!(signed_in.status, StatusCode::OK);
        let status = call(&app, "GET", "/api/auth", None, None).await;
        assert_eq!(
            status.body["oidc"],
            json!({ "buttonText": "Sign in with SSO", "autoLaunch": false })
        );
    }

    /// No log line holds a token, a code, the client secret or the PKCE verifier.
    #[tokio::test]
    async fn no_secret_reaches_the_log() {
        let logs = logs();
        let t = test(|_| {}).await;
        t.linked("ada", "ada-sub", false);
        let ok = t.sign_in(&key(1, "k1"), |_| {}).await;
        t.sign_in(&key(1, "k1"), |c| c["aud"] = json!(["x"])).await;
        t.sign_in(&key(2, "k1"), |_| {}).await;
        t.sign_in(&key(1, "k1"), |c| c["sub"] = json!("nobody"))
            .await;
        call(
            &t.app,
            "POST",
            "/api/auth/sign-out",
            Some(&ok.cookie()),
            None,
        )
        .await;
        let (to, cookie) = t.start("/").await;
        *t.m.token.lock().unwrap() = (
            StatusCode::UNAUTHORIZED,
            json!({ "error": "invalid_client" }),
        );
        t.callback(&format!("code={CODE}&state={}", to["state"]), &cookie)
            .await;

        let text = logs.text();
        assert!(text.contains("OIDC sign-in refused (oidc_token)"), "{text}");
        let sent = t.m.sent.lock().unwrap().join("&");
        let verifiers = url::form_urlencoded::parse(sent.as_bytes())
            .filter(|(k, _)| k == "code_verifier")
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<_>>();
        assert!(!verifiers.is_empty());
        let basic = base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT}:{SECRET}"));
        let session = ok.cookie();
        let session = session.trim_start_matches("earmark_session=");
        for secret in [SECRET, &basic, CODE, ACCESS, session]
            .into_iter()
            .map(str::to_owned)
            .chain(verifiers)
        {
            assert!(!text.contains(&secret), "{secret} is in the log");
        }
        // Every JWT starts with it: `{"`.
        assert!(!text.contains("eyJ"), "an ID token is in the log");
    }

    /// OIDC set half way stops the server at start, naming what is missing.
    #[test]
    fn oidc_set_half_way_is_refused_naming_the_variable() {
        let err = |vars: &[(&str, &str)]| {
            // SAFETY: nextest runs each test in its own process, and no other thread runs.
            unsafe {
                for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("OIDC_")) {
                    std::env::remove_var(k);
                }
                std::env::remove_var("PUBLIC_URL");
                for (k, v) in vars {
                    std::env::set_var(k, v);
                }
            }
            auth::Config::from_env().err().map(|e| format!("{e:#}"))
        };
        let full = [
            ("PUBLIC_URL", "https://earmark.example.com"),
            (
                "OIDC_ISSUER",
                "https://auth.example.com/application/o/earmark/",
            ),
            ("OIDC_CLIENT_ID", "earmark"),
            ("OIDC_CLIENT_SECRET", "s"),
        ];
        assert_eq!(err(&full), None);
        let config = auth::Config::from_env().unwrap().oidc.unwrap();
        assert_eq!(
            config.redirect_uri(),
            "https://earmark.example.com/api/auth/oidc/callback"
        );
        for (vars, named) in [
            (
                &[("OIDC_CLIENT_ID", "earmark")][..],
                "OIDC_CLIENT_ID is set without OIDC_ISSUER",
            ),
            (&full[1..], "PUBLIC_URL"),
            (&[full[0], full[1], full[3]][..], "OIDC_CLIENT_ID"),
            (&full[..3], "OIDC_CLIENT_SECRET"),
            (
                &[
                    full[0],
                    ("OIDC_ISSUER", "auth.example.com"),
                    full[2],
                    full[3],
                ][..],
                "OIDC_ISSUER",
            ),
            (
                &[&full[..], &[("OIDC_ADMIN_GROUP", "admins")]].concat(),
                "OIDC_GROUPS_CLAIM",
            ),
            (
                &[&full[..], &[("OIDC_LINK_BY", "name")]].concat(),
                "OIDC_LINK_BY",
            ),
            (
                &[&full[..], &[("OIDC_AUTO_REGISTER", "yes")]].concat(),
                "OIDC_AUTO_REGISTER",
            ),
        ] {
            let e = err(vars).unwrap_or_default();
            assert!(e.contains(named), "{named}: {e}");
        }
    }
}
