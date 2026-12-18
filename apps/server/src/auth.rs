//! Accounts and sign-in (docs/auth.md): the config, the auth layer, and the setup, sign-in,
//! sign-out and preference routes.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    Json,
    body::Bytes,
    extract::{ConnectInfo, FromRequestParts, Path as UrlPath, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use rand::Rng as _;
use sha2::{Digest, Sha256};
use types::{ApiKey, AuthStatus, CreatedApiKey, NewApiKey, Role, Setup, SignIn, SignedOut};

use crate::{
    ApiError, Shared,
    db::{self, FIRST_ADMIN, User},
    internal, mobile, now, oidc, var,
};

/// Auth settings, from the environment only.
pub struct Config {
    /// `AUTH_DISABLED=true`: every request is the first admin's.
    pub disabled: bool,
    /// `PUBLIC_URL`'s origin (`https://earmark.example.com`): the `Origin` a browser sends,
    /// and `Secure` cookies when it is https. Without it, `Origin` must match `Host`.
    pub origin: Option<String>,
    /// A session ends after this many days unused.
    pub session_days: u64,
    /// `ADMIN_USERNAME` and its password: they complete the first admin at start, in setup.
    pub admin: Option<(String, String)>,
    /// Sign-in through a provider, with `OIDC_ISSUER`. `Auth::new` moves it to `Auth::oidc`.
    pub oidc: Option<oidc::Config>,
    /// `TRUSTED_PROXIES`: the peers whose `X-Forwarded-For` is believed.
    pub trusted_proxies: Vec<IpNet>,
    /// `MOBILE_REDIRECT_URIS`: where a sign-in the app started may return to, exactly.
    pub mobile_redirect_uris: Vec<String>,
    /// The app's access tokens last this many seconds (`MOBILE_ACCESS_MINUTES`).
    pub access_secs: u64,
    /// A device that gets no new tokens for this many seconds signs in again
    /// (`MOBILE_REFRESH_DAYS`).
    pub refresh_secs: u64,
}

/// Passwords shorter than this are refused (setup, `ADMIN_PASSWORD`).
const MIN_PASSWORD: usize = 8;

impl Config {
    pub fn from_env() -> Result<Self> {
        let disabled = flag("AUTH_DISABLED", false)?;
        let origin = var("PUBLIC_URL").map(|u| origin_of(&u)).transpose()?;
        let session_days = crate::num("SESSION_DAYS", 30)?;
        ensure!(session_days > 0, "SESSION_DAYS must be above 0");
        let admin = match (var("ADMIN_USERNAME"), secret("ADMIN_PASSWORD")?) {
            (Some(name), Some(password)) => {
                ensure!(!name.trim().is_empty(), "ADMIN_USERNAME is blank");
                ensure!(
                    password.chars().count() >= MIN_PASSWORD,
                    "ADMIN_PASSWORD must be at least {MIN_PASSWORD} characters"
                );
                Some((name.trim().to_owned(), password))
            }
            (None, None) => None,
            (Some(_), None) => {
                bail!("ADMIN_USERNAME is set without ADMIN_PASSWORD (or ADMIN_PASSWORD_FILE)")
            }
            (None, Some(_)) => bail!("ADMIN_PASSWORD is set without ADMIN_USERNAME"),
        };
        let oidc = oidc::Config::from_env(origin.as_deref())?;
        let trusted_proxies = var("TRUSTED_PROXIES")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.parse()
                    .or_else(|_| p.parse::<IpAddr>().map(IpNet::from))
                    .map(ipv4_if_mapped)
                    .with_context(|| {
                        format!("TRUSTED_PROXIES: {p:?} isn't an IP address or a CIDR range")
                    })
            })
            .collect::<Result<_>>()?;
        let mobile_redirect_uris = var("MOBILE_REDIRECT_URIS")
            .unwrap_or_else(|| "earmark://auth".into())
            .split(',')
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(|u| {
                url::Url::parse(u)
                    .ok()
                    .filter(|p| p.fragment().is_none())
                    .map(|_| u.to_owned())
                    .with_context(|| format!("MOBILE_REDIRECT_URIS: {u:?} isn't a URI"))
            })
            .collect::<Result<_>>()?;
        let access_minutes: u64 = crate::num("MOBILE_ACCESS_MINUTES", 60)?;
        let refresh_days: u64 = crate::num("MOBILE_REFRESH_DAYS", 90)?;
        ensure!(access_minutes > 0, "MOBILE_ACCESS_MINUTES must be above 0");
        ensure!(refresh_days > 0, "MOBILE_REFRESH_DAYS must be above 0");
        Ok(Self {
            disabled,
            origin,
            session_days,
            admin,
            oidc,
            trusted_proxies,
            mobile_redirect_uris,
            access_secs: access_minutes.saturating_mul(60),
            refresh_secs: refresh_days.saturating_mul(86_400),
        })
    }

    /// No sign-in: for tests of the routes behind it.
    #[cfg(test)]
    pub fn off() -> Self {
        Self {
            disabled: true,
            origin: None,
            session_days: 30,
            admin: None,
            oidc: None,
            trusted_proxies: Vec::new(),
            mobile_redirect_uris: vec!["earmark://auth".into()],
            access_secs: 3600,
            refresh_secs: 90 * 86_400,
        }
    }

    pub fn max_age(&self) -> u64 {
        self.session_days.saturating_mul(86_400)
    }
}

/// A `true` or `false` variable, `default` when unset.
pub fn flag(name: &str, default: bool) -> Result<bool> {
    match var(name).as_deref() {
        None => Ok(default),
        Some("false") => Ok(false),
        Some("true") => Ok(true),
        Some(v) => bail!("{name} must be true or false, got {v:?}"),
    }
}

/// A secret from `name`, or from the file `name_FILE` names (Docker secrets); not both.
pub fn secret(name: &str) -> Result<Option<String>> {
    let file = format!("{name}_FILE");
    match (var(name), var(&file)) {
        (Some(_), Some(_)) => bail!("{name} and {file} are both set; set one of them"),
        (value, None) => Ok(value),
        (None, Some(path)) => std::fs::read_to_string(&path)
            .map(|s| Some(s.trim_end_matches(['\r', '\n']).to_owned()))
            .with_context(|| format!("{file}: can't read {path}")),
    }
}

/// `https://earmark.example.com:443/` as `https://earmark.example.com`: as a browser sends
/// it in `Origin`, without the scheme's own port.
fn origin_of(url: &str) -> Result<String> {
    let uri: axum::http::Uri = url
        .parse()
        .ok()
        .filter(|u: &axum::http::Uri| {
            matches!(u.scheme_str(), Some("http" | "https")) && u.authority().is_some()
        })
        .with_context(|| format!("PUBLIC_URL must be an http(s) URL, got {url:?}"))?;
    let scheme = uri.scheme_str().unwrap_or_default();
    let host = uri.host().unwrap_or_default();
    let origin = match (scheme, uri.port_u16()) {
        ("http", Some(80)) | ("https", Some(443)) | (_, None) => format!("{scheme}://{host}"),
        (_, Some(port)) => format!("{scheme}://{host}:{port}"),
    };
    Ok(origin.to_ascii_lowercase())
}

/// What the server keeps in memory for sign-in.
pub struct Auth {
    pub config: Config,
    /// The setup code, logged at start while in setup; without its dash.
    pub setup_code: String,
    limit: Limit,
    /// Sign-in failures per client IP, across usernames.
    ip_limit: Limit,
    /// Setup-code tries, as one name: the code is short.
    setup_tries: Limit,
    /// OIDC sign-ins started per client IP: each holds a pending sign-in in memory.
    pub start_limit: Limit,
    /// Pairing codes made per user (Settings › Devices).
    pub pair_limit: Limit,
    pub oidc: Option<oidc::Oidc>,
    pub mobile: mobile::Mobile,
}

impl Auth {
    pub fn new(mut config: Config) -> Self {
        Self {
            oidc: config.oidc.take().map(oidc::Oidc::new),
            config,
            setup_code: setup_code(),
            limit: Limit::new(FREE_TRIES),
            ip_limit: Limit::new(FREE_IP_TRIES),
            setup_tries: Limit::new(FREE_TRIES),
            start_limit: Limit::new(FREE_IP_TRIES),
            pair_limit: Limit::new(FREE_TRIES),
            mobile: mobile::Mobile::new(),
        }
    }
}

/// Eight characters with no look-alikes (0/O, 1/I).
fn setup_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    (0..8)
        .map(|_| char::from(ALPHABET[rng.random_range(0..ALPHABET.len())]))
        .collect()
}

/// `4F7K9QXD` as the log shows it, `4F7K-9QXD`.
pub fn shown_code(code: &str) -> String {
    format!("{}-{}", &code[..4], &code[4..])
}

/// Tries per name (a username, a client IP): after `free` in 15 minutes, one try per 30
/// seconds. A sign-in counts as a failure from when it starts, until it succeeds, so a burst
/// of tries at once can't all pass before the first one fails.
pub struct Limit {
    tries: Mutex<HashMap<String, Tries>>,
    free: u32,
}

struct Tries {
    count: u32,
    first: Instant,
    last: Instant,
}

const WINDOW: Duration = Duration::from_secs(15 * 60);
const FREE_TRIES: u32 = 5;
/// Per client IP: a household behind one address shares it.
const FREE_IP_TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_secs(30);
/// Entries an in-memory map of strangers' requests holds at once (sign-in tries, pending OIDC
/// sign-ins): past it, the oldest goes, so a stream of made-up ones can't grow memory
/// without bound.
pub const MAX_TRACKED: usize = 10_000;

/// Makes room for one more entry in a map capped at `MAX_TRACKED`, dropping the one `at`
/// says is oldest.
pub fn make_room<V>(map: &mut HashMap<String, V>, at: impl Fn(&V) -> Instant) {
    if map.len() >= MAX_TRACKED {
        let oldest = map
            .iter()
            .min_by_key(|(_, v)| at(v))
            .map(|(k, _)| k.clone());
        map.remove(&oldest.expect("the map is full"));
    }
}
/// Things strangers start that wait a while in memory (pending sign-ins, the app's one-time
/// codes), each taken once, within `ttl`. At most `MAX_TRACKED` wait at once; none is dropped
/// early, so a flood of new ones can't push out a real one.
pub struct Expiring<V> {
    map: Mutex<HashMap<String, (Instant, V)>>,
    ttl: Duration,
}

impl<V> Expiring<V> {
    pub fn new(ttl: Duration) -> Self {
        Self {
            map: Mutex::default(),
            ttl,
        }
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, (Instant, V)>> {
        self.map.lock().expect("expiring map lock poisoned")
    }

    /// Keeps `v` under `key`; false when `MAX_TRACKED` are already waiting.
    pub fn put(&self, key: String, v: V, now: Instant) -> bool {
        let mut map = self.map();
        // Expired ones linger until there's no room (`take` refuses them meanwhile).
        if map.len() >= MAX_TRACKED {
            map.retain(|_, (at, _)| now - *at < self.ttl);
        }
        if map.len() >= MAX_TRACKED {
            return false;
        }
        map.insert(key, (now, v));
        true
    }

    /// Takes what waits under `key`: once only, and within the time it waits.
    pub fn take(&self, key: &str, now: Instant) -> Option<V> {
        let (at, v) = self.map().remove(key)?;
        (now - at < self.ttl).then_some(v)
    }

    /// Runs `f` on what waits under `key`, leaving it there; `None` if nothing does in time.
    pub fn with<R>(&self, key: &str, now: Instant, f: impl FnOnce(&mut V) -> R) -> Option<R> {
        let mut map = self.map();
        let (at, v) = map.get_mut(key)?;
        (now - *at < self.ttl).then(|| f(v))
    }
}

/// Longer usernames are refused before they are counted or looked up.
const MAX_USERNAME: usize = 256;

impl Limit {
    fn new(free: u32) -> Self {
        Self {
            tries: Mutex::default(),
            free,
        }
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, Tries>> {
        self.tries.lock().expect("sign-in limit lock poisoned")
    }

    /// Counts a try by `name`, or refuses it with how long to wait and how many tries
    /// they have made.
    pub fn attempt(&self, name: &str, now: Instant) -> Result<(), (Duration, u32)> {
        let mut map = self.map();
        map.retain(|_, t| now - t.first < WINDOW);
        if !map.contains_key(name) {
            make_room(&mut map, |t| t.last);
        }
        let t = map.entry(name.to_owned()).or_insert(Tries {
            count: 0,
            first: now,
            last: now,
        });
        let since = now - t.last;
        if t.count >= self.free && since < PAUSE {
            return Err((PAUSE - since, t.count));
        }
        t.count += 1;
        t.last = now;
        Ok(())
    }

    fn succeeded(&self, name: &str) {
        self.map().remove(name);
    }

    /// Takes back one try that succeeded, keeping the failures: for a client IP, which other
    /// people's tries share.
    fn took_back(&self, name: &str) {
        if let Some(t) = self.map().get_mut(name) {
            t.count = t.count.saturating_sub(1);
        }
    }
}

/// An IPv4 range written as IPv6 (`::ffff:10.0.0.0/104`) as the IPv4 range it is: peers
/// are matched as IPv4.
fn ipv4_if_mapped(net: IpNet) -> IpNet {
    match net {
        IpNet::V6(v6) if v6.prefix_len() >= 96 => v6
            .addr()
            .to_ipv4_mapped()
            .and_then(|v4| Ipv4Net::new(v4, v6.prefix_len() - 96).ok())
            .map_or(net, IpNet::V4),
        _ => net,
    }
}

/// The client: the TCP peer's address, or, when that is one of `TRUSTED_PROXIES`, the
/// nearest hop in `X-Forwarded-For` that isn't (each proxy appends the address it heard
/// from, so the ones left of the first untrusted hop are the client's to write). `None`
/// only in tests, which have no peer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientIp(pub Option<String>);

impl ClientIp {
    /// For the rate limits' maps: an IPv6 address by its /64, which one client holds whole
    /// (so rotating addresses in it buys no more tries).
    pub fn key(&self) -> Option<String> {
        let shown = self.0.as_deref()?;
        Some(match shown.parse() {
            Ok(IpAddr::V6(v6)) => {
                Ipv6Net::new(v6, 64).map_or_else(|_| shown.to_owned(), |n| n.trunc().to_string())
            }
            _ => shown.to_owned(),
        })
    }
}

impl FromRequestParts<Shared> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, s: &Shared) -> Result<Self, Self::Rejection> {
        let Some(peer) = parts.extensions.get::<ConnectInfo<SocketAddr>>() else {
            return Ok(Self(None));
        };
        let trusted = &s.auth.config.trusted_proxies;
        let peer = peer.0.ip().to_canonical();
        if parts.headers.contains_key(FORWARDED_FOR) && !trusted.iter().any(|n| n.contains(&peer)) {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                eprintln!(
                    "WARNING: a request came through a proxy at {peer} (it sent \
                     X-Forwarded-For), which isn't in TRUSTED_PROXIES: every client then seems \
                     to be {peer}, sharing its sign-in limits. Set TRUSTED_PROXIES to the \
                     proxy's address or network."
                );
            });
        }
        Ok(Self(Some(client_ip(peer, &parts.headers, trusted))))
    }
}

const FORWARDED_FOR: &str = "x-forwarded-for";

fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> String {
    let is_trusted = |ip: &IpAddr| trusted.iter().any(|n| n.contains(ip));
    let peer = peer.to_canonical();
    if !is_trusted(&peer) {
        return peer.to_string();
    }
    let hops: Vec<&str> = headers
        .get_all(FORWARDED_FOR)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .collect();
    let mut client = peer.to_string();
    for hop in hops.into_iter().rev() {
        let Some(ip) = hop_ip(hop) else {
            // Not an address: what stands for the client, as far as anyone can tell.
            return hop.chars().take(64).collect();
        };
        client = ip.to_string();
        if !is_trusted(&ip) {
            break;
        }
    }
    client
}

/// A hop's address, with any port or brackets (`1.2.3.4:5678`, `[2001:db8::1]:443`).
fn hop_ip(hop: &str) -> Option<IpAddr> {
    let ip = hop
        .parse()
        .or_else(|_| hop.parse::<SocketAddr>().map(|a| a.ip()))
        .ok()
        .or_else(|| hop.strip_prefix('[')?.strip_suffix(']')?.parse().ok())?;
    Some(ip.to_canonical())
}

/// What a sign-in's answer did, for the audit log: who signed in, or why not. Set on the
/// answer by `failure` (and OIDC's refusals) and by the functions that start a session.
#[derive(Clone, Copy, Debug)]
pub enum Outcome {
    SignedIn(i64),
    Refused(&'static str),
}

/// A failure the screen shows: `{code, message}` with `status`.
pub fn failure(status: StatusCode, code: &'static str, message: &str) -> Response {
    let body = types::AuthFailure {
        code: code.into(),
        message: message.into(),
    };
    let mut res = (status, Json(body)).into_response();
    res.extensions_mut().insert(Outcome::Refused(code));
    res
}

/// Records an event in the audit log. A failure to is logged, never the caller's failure.
pub fn audit(s: &Shared, ip: &ClientIp, who: db::Who, event: &str, detail: Option<&str>) {
    let ip = ip.0.as_deref();
    if let Err(e) = db::audit(&s.db(), now(), ip, who, event, detail) {
        eprintln!("audit log: couldn't record {event}: {e}");
    }
}

/// Records a sign-in's answer (`how`: password, setup, oidc) in the audit log: who signed
/// in, or, with the name typed (`typed`), why not. Callers record only tries a rate limit
/// counts, so no one can write rows without bound.
pub fn audit_sign_in(s: &Shared, ip: &ClientIp, how: &str, typed: Option<&str>, res: &Response) {
    match res.extensions().get::<Outcome>() {
        Some(Outcome::SignedIn(id)) => audit(s, ip, db::Who::Id(*id), "sign_in", Some(how)),
        // The tries before it are recorded; the ones it turns away aren't, or a flood of
        // them would fill the log.
        Some(Outcome::Refused("rate_limited")) => {}
        Some(Outcome::Refused(code)) => {
            let who = typed.map_or(db::Who::Nobody, db::Who::Name);
            audit(s, ip, who, "sign_in_failed", Some(code));
        }
        // A server error: logged where it happened.
        None => {}
    }
}

pub fn server_error(e: impl std::fmt::Display) -> Response {
    internal(e).into_response()
}

const COOKIE: &str = "earmark_session";

/// The session token from the `Cookie` headers.
fn token(headers: &HeaderMap) -> Option<&str> {
    cookie_value(headers, COOKIE)
}

/// Cookie `name`'s value from the `Cookie` headers (HTTP/2 may send several).
pub fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(name)?.strip_prefix('='))
}

pub fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

/// Whether two secrets (or their hashes) are equal, in a time that doesn't tell how much of
/// them is.
pub fn same(a: &str, b: &str) -> bool {
    subtle::ConstantTimeEq::ct_eq(a.as_bytes(), b.as_bytes()).into()
}

/// The token of an `Authorization: Bearer` header, which a browser never sends by itself.
#[derive(Clone, Copy)]
enum Bearer<'a> {
    /// An API key (`ek_…`), or a token that is neither.
    Key(&'a str),
    /// The app's access token (`ea_…`, docs/auth.md, Mobile sign-in).
    App(&'a str),
}

/// The app's access token, when it's the caller.
pub fn app_token(headers: &HeaderMap) -> Option<&str> {
    match bearer(headers)? {
        Bearer::App(token) => Some(token),
        Bearer::Key(_) => None,
    }
}

fn bearer(headers: &HeaderMap) -> Option<Bearer<'_>> {
    let token = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?;
    Some(if token.starts_with(APP_PREFIX) {
        Bearer::App(token)
    } else {
        Bearer::Key(token)
    })
}

/// API keys start with this, so a leaked one is easy to recognise.
const KEY_PREFIX: &str = "ek_";
/// The app's access tokens start with this, so they are never looked up as keys.
pub const APP_PREFIX: &str = "ea_";

/// The caller: the first admin with `AUTH_DISABLED`, else the user of their API key or the
/// app's access token (with `Authorization: Bearer`) or of their session, and whether that
/// session's last use was written now (its cookie is then sent again).
pub fn caller(s: &Shared, headers: &HeaderMap) -> rusqlite::Result<Option<(User, bool)>> {
    if s.auth.config.disabled {
        let admin = User {
            id: FIRST_ADMIN,
            role: Role::Admin,
        };
        return Ok(Some((admin, false)));
    }
    let user = match bearer(headers) {
        Some(Bearer::Key(key)) => db::key_user(&s.db(), &token_hash(key), now())?,
        Some(Bearer::App(token)) => db::device_user(&s.db(), &token_hash(token), now())?,
        None => {
            let Some(token) = token(headers) else {
                return Ok(None);
            };
            return db::session_user(&s.db(), &token_hash(token), now(), s.auth.config.max_age());
        }
    };
    Ok(user.map(|u| (u, false)))
}

/// The auth layer over every private route: the caller's `User` goes into the request's
/// extensions, or the answer is `401 {code: "signed_out"}`. A session used again after an
/// hour gets its cookie again, so the browser keeps it as long as the server does.
pub async fn require_user(State(s): State<Shared>, mut req: Request, next: Next) -> Response {
    match caller(&s, req.headers()) {
        Ok(Some((user, renewed))) => {
            if bearer(req.headers()).is_none()
                && let Some(t) = token(req.headers())
            {
                let session = Session(token_hash(t));
                req.extensions_mut().insert(session);
            }
            let token = renewed.then(|| token(req.headers()).map(str::to_owned));
            req.extensions_mut().insert(user);
            let mut res = next.run(req).await;
            if let Some(Some(token)) = token {
                match cookie(&s, &token, s.auth.config.max_age()) {
                    Ok(c) => _ = res.headers_mut().append(header::SET_COOKIE, c),
                    Err(e) => return e,
                }
            }
            res
        }
        Ok(None) if matches!(bearer(req.headers()), Some(Bearer::Key(_))) => failure(
            StatusCode::UNAUTHORIZED,
            "bad_key",
            "That API key was revoked or has expired.",
        ),
        Ok(None) => failure(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "Sign in to continue.",
        ),
        Err(e) => server_error(e),
    }
}

/// The caller's session (its token's hash), for what an API key mustn't do: make or revoke
/// keys, or connect a sign-in provider (either would outlive the key). `403 session_required`
/// for a caller with a key, or with no session (`AUTH_DISABLED`).
#[derive(Clone, Debug)]
pub struct Session(pub String);

impl FromRequestParts<Shared> for Session {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &Shared) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Self>().cloned().ok_or_else(|| {
            failure(
                StatusCode::FORBIDDEN,
                "session_required",
                "Sign in to do that: an API key can't.",
            )
        })
    }
}

/// CSRF protection for every `/api` request that changes something, signed in or not
/// (sign-in too: another site mustn't sign a visitor into its account), as Go's
/// `CrossOriginProtection` does it. A browser's `Sec-Fetch-Site` must say `same-origin` (or
/// `none`: typed in); a sibling subdomain is `same-site`, and refused. Without it, `Origin`
/// must be `PUBLIC_URL`'s, or without that, match `Host`. A request with neither isn't from
/// a browser, which always sends them on these; one with `Authorization: Bearer` isn't either.
pub async fn check_origin(State(s): State<Shared>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let reads = matches!(*req.method(), Method::GET | Method::HEAD);
    let fetch_site = h.get("sec-fetch-site").map(|v| v.as_bytes());
    let foreign = match fetch_site {
        Some(site) => !matches!(site, b"same-origin" | b"none"),
        None => foreign_origin(h, s.auth.config.origin.as_deref()),
    };
    if !reads && foreign && bearer(h).is_none() {
        let o = h.get(header::ORIGIN).and_then(|v| v.to_str().ok());
        eprintln!(
            "refused {} {}: Origin {o:?}, Sec-Fetch-Site {:?}: not this server's (set PUBLIC_URL to the URL people open)",
            req.method(),
            req.uri().path(),
            fetch_site.map(String::from_utf8_lossy),
        );
        return failure(
            StatusCode::FORBIDDEN,
            "origin",
            "That request came from another site.",
        );
    }
    next.run(req).await
}

/// Whether the request's `Origin` is another site's: not `expected` (`PUBLIC_URL`'s), or
/// without that, not the `Host` it was sent to. No `Origin`: not a browser, so not foreign.
fn foreign_origin(h: &HeaderMap, expected: Option<&str>) -> bool {
    let Some(origin) = h.get(header::ORIGIN) else {
        return false;
    };
    let origin = origin.to_str().unwrap_or_default();
    if let Some(expected) = expected {
        return !origin.eq_ignore_ascii_case(expected);
    }
    let host = h.get(header::HOST).and_then(|v| v.to_str().ok());
    match (origin.split_once("://"), host) {
        (Some((_, authority)), Some(host)) => !authority.eq_ignore_ascii_case(host),
        _ => true,
    }
}

/// For handlers only an admin may use: they change the library every reader shares, or
/// manage users. It holds the admin.
pub struct Admin(pub User);

impl<S: Send + Sync> FromRequestParts<S> for Admin {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        match parts.extensions.get::<User>() {
            Some(u) if u.role == Role::Admin => Ok(Self(*u)),
            _ => Err(failure(
                StatusCode::FORBIDDEN,
                "admin_only",
                "Only an admin can do this.",
            )),
        }
    }
}

pub fn hash(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::rng().fill(&mut salt);
    let salt = SaltString::encode_b64(&salt).expect("16 bytes is a valid salt");
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .expect("argon2's defaults hash any password")
        .to_string()
}

/// Checks `password` against a stored hash; with none, against a throwaway one, so an
/// unknown username takes as long as a wrong password.
fn verify(password: &str, stored: Option<&str>) -> bool {
    static DUMMY: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| hash("not a password"));
    let found = stored.is_some();
    let hash = stored.unwrap_or(&DUMMY);
    PasswordHash::new(hash).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    }) && found
}

/// Hashing is slow on purpose: off the async threads, and one per core at most, so a burst
/// of sign-ins (each a new username, past the rate limit) can't take every core and argon2's
/// memory many times over.
pub async fn hashing<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Response> {
    static CORES: std::sync::LazyLock<std::sync::Arc<tokio::sync::Semaphore>> =
        std::sync::LazyLock::new(|| {
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            std::sync::Arc::new(tokio::sync::Semaphore::new(cores))
        });
    let permit = CORES.clone().acquire_owned().await.map_err(server_error)?;
    // The permit goes with the hashing: a request dropped mid-hash (the client left) can't
    // free its core while the hash still runs.
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(server_error)
}

/// `n` random bytes as base64url: session tokens, recovery passwords.
pub fn random(n: usize) -> String {
    let mut bytes = vec![0u8; n];
    rand::rng().fill(&mut bytes[..]);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The session cookie, set to `token` for `max_age` seconds (0 clears it).
fn cookie(s: &Shared, token: &str, max_age: u64) -> Result<HeaderValue, Response> {
    set_cookie(s, COOKIE, "/", token, max_age)
}

/// Cookie `name` for `path`, set to `value` for `max_age` seconds (0 clears it).
pub fn set_cookie(
    s: &Shared,
    name: &str,
    path: &str,
    value: &str,
    max_age: u64,
) -> Result<HeaderValue, Response> {
    let secure = s
        .auth
        .config
        .origin
        .as_deref()
        .is_some_and(|o| o.starts_with("https:"));
    let cookie = format!(
        "{name}={value}; HttpOnly; SameSite=Lax; Path={path}; Max-Age={max_age}{}",
        if secure { "; Secure" } else { "" }
    );
    HeaderValue::from_str(&cookie).map_err(server_error)
}

/// A new session for `user` (`id_token`: an OIDC sign-in's), as its cookie.
pub fn new_session(s: &Shared, user: i64, id_token: Option<&str>) -> Result<HeaderValue, Response> {
    let token = random(32);
    let max_age = s.auth.config.max_age();
    db::create_session(&s.db(), &token_hash(&token), user, id_token, now(), max_age)
        .map_err(server_error)?;
    cookie(s, &token, max_age)
}

/// Signs `user` in with a password: a new session, its cookie, and the user as
/// `GET /api/auth` shows them.
fn start_session(s: &Shared, user: i64) -> Result<Response, Response> {
    let cookie = new_session(s, user, None)?;
    let me = db::me(&s.db(), user).map_err(server_error)?;
    let mut res = ([(header::SET_COOKIE, cookie)], Json(me)).into_response();
    res.extensions_mut().insert(Outcome::SignedIn(user));
    Ok(res)
}

pub async fn sign_in(State(s): State<Shared>, ip: ClientIp, Json(b): Json<SignIn>) -> Response {
    with_password(&s, &ip, b, start_session).await
}

/// A password sign-in, recorded in the audit log: `end` answers once the user is known (a
/// session for this browser, or a code for the app).
pub async fn with_password(
    s: &Shared,
    ip: &ClientIp,
    b: SignIn,
    end: impl FnOnce(&Shared, i64) -> Result<Response, Response>,
) -> Response {
    let typed = b.username.trim().to_owned();
    let res = password_sign_in(s, ip, b)
        .await
        .and_then(|user| end(s, user))
        .unwrap_or_else(|e| e);
    let typed = (typed.len() <= MAX_USERNAME).then_some(typed.as_str());
    audit_sign_in(s, ip, "password", typed, &res);
    res
}

/// The user whose username and password `b` holds, counted by the sign-in limits.
async fn password_sign_in(s: &Shared, ip: &ClientIp, b: SignIn) -> Result<i64, Response> {
    // As typed, for the lookup: the column's NOCASE folds only ASCII. Folded, for the limit.
    let name = b.username.trim();
    let key = name.to_lowercase();
    // Counted before anything else is refused, so every recorded failure is limited.
    if let Some(ip) = ip.key()
        && let Err((wait, count)) = s.auth.ip_limit.attempt(&ip, Instant::now())
    {
        eprintln!("sign-in refused: {ip} is rate limited after {count} failures");
        return Err(rate_limited(wait));
    }
    if name.len() > MAX_USERNAME {
        return Err(too_long());
    }
    if let Err(wait) = s.auth.limit.attempt(&key, Instant::now()) {
        eprintln!(
            "sign-in refused: {name:?} is rate limited after {} tries",
            wait.1
        );
        return Err(rate_limited(wait.0));
    }
    let account = db::account(&s.db(), name).map_err(server_error)?;
    let stored = account.as_ref().and_then(|a| a.hash.clone());
    let ok = hashing(move || verify(&b.password, stored.as_deref())).await?;
    let why = match &account {
        None => "no such user",
        Some(a) if a.hash.is_none() => "the account has no password",
        Some(_) => "wrong password",
    };
    let Some(account) = account.filter(|_| ok) else {
        eprintln!("sign-in failed for {name:?}: {why}");
        return Err(failure(
            StatusCode::UNAUTHORIZED,
            "bad_credentials",
            "Wrong username or password.",
        ));
    };
    if account.disabled {
        eprintln!("sign-in refused for {name:?}: the account is turned off");
        return Err(failure(
            StatusCode::UNAUTHORIZED,
            "disabled",
            "This account is turned off. Ask an admin.",
        ));
    }
    s.auth.limit.succeeded(&key);
    if let Some(ip) = ip.key() {
        s.auth.ip_limit.took_back(&ip);
    }
    Ok(account.user.id)
}

/// `429` with when to try again.
pub fn rate_limited(wait: Duration) -> Response {
    let mut res = failure(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        "Too many tries. Wait 30 seconds and try again.",
    );
    res.headers_mut()
        .insert(header::RETRY_AFTER, (wait.as_secs() + 1).into());
    res
}

/// A new account's username, trimmed: not blank, nor too long to sign in with.
pub fn valid_username(name: &str) -> Result<String, Response> {
    let name = name.trim();
    if name.is_empty() {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "username",
            "Choose a username.",
        ));
    }
    if name.len() > MAX_USERNAME {
        return Err(too_long());
    }
    Ok(name.to_owned())
}

pub fn valid_password(password: &str) -> Result<(), Response> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "password",
            &format!("Use at least {MIN_PASSWORD} characters for the password."),
        ));
    }
    Ok(())
}

fn too_long() -> Response {
    failure(
        StatusCode::BAD_REQUEST,
        "username",
        &format!("A username is at most {MAX_USERNAME} bytes."),
    )
}

/// Completes the first admin with the setup code from the log, and signs them in.
pub async fn setup(State(s): State<Shared>, ip: ClientIp, Json(b): Json<Setup>) -> Response {
    let res = complete_setup(&s, b).await.unwrap_or_else(|e| e);
    // Only what the setup-code limit counts: a set-up server's 409 or a blank username
    // would be rows anyone could write without bound.
    if matches!(
        res.extensions().get::<Outcome>(),
        Some(Outcome::SignedIn(_) | Outcome::Refused("setup_code"))
    ) {
        audit_sign_in(&s, &ip, "setup", None, &res);
    }
    res
}

async fn complete_setup(s: &Shared, b: Setup) -> Result<Response, Response> {
    let set_up = || {
        failure(
            StatusCode::CONFLICT,
            "set_up",
            "This server is already set up. Sign in instead.",
        )
    };
    if !db::in_setup(&s.db()).map_err(server_error)? {
        return Err(set_up());
    }
    let name = valid_username(&b.username)?;
    valid_password(&b.password)?;
    // Counted before the code is compared, as sign-in's are.
    if let Err((wait, _)) = s.auth.setup_tries.attempt("", Instant::now()) {
        return Err(rate_limited(wait));
    }
    let code: String = b.code.chars().filter(char::is_ascii_alphanumeric).collect();
    if s.auth.config.disabled || !code.eq_ignore_ascii_case(&s.auth.setup_code) {
        return Err(failure(
            StatusCode::UNAUTHORIZED,
            "setup_code",
            "That setup code isn't right. Check the server's log for the current one.",
        ));
    }
    let hashed = hashing(move || hash(&b.password)).await?;
    if !db::complete_admin(&s.db(), &name, &hashed).map_err(server_error)? {
        return Err(set_up());
    }
    eprintln!("created admin {name:?} from the setup page");
    start_session(s, FIRST_ADMIN)
}

/// Ends the session, if there is one (the cookie's, or the app's with its access token), and
/// clears its cookie. An OIDC session's answer says where to end the provider's session too.
pub async fn sign_out(
    State(s): State<Shared>,
    ip: ClientIp,
    headers: HeaderMap,
) -> Result<Response, Response> {
    let ended = match app_token(&headers).or_else(|| token(&headers)) {
        Some(token) => db::delete_session(&s.db(), &token_hash(token)).map_err(server_error)?,
        None => None,
    };
    let (user, id_token) = ended.unzip();
    if let Some(user) = user {
        audit(&s, &ip, db::Who::Id(user), "sign_out", None);
    }
    let logout_url = id_token
        .flatten()
        .zip(s.auth.oidc.as_ref())
        .and_then(|(t, oidc)| oidc.logout_url(&t));
    let clear = cookie(&s, "", 0)?;
    Ok((
        [(header::SET_COOKIE, clear)],
        Json(SignedOut { logout_url }),
    )
        .into_response())
}

/// The web app's first call: who is calling, whether the server is in setup, and whether
/// sign-in is off.
pub async fn status(
    State(s): State<Shared>,
    headers: HeaderMap,
) -> Result<Json<AuthStatus>, ApiError> {
    let user = caller(&s, &headers).map_err(internal)?;
    let conn = s.db();
    Ok(Json(AuthStatus {
        user: user
            .map(|(u, _)| db::me(&conn, u.id))
            .transpose()
            .map_err(internal)?,
        setup: db::in_setup(&conn).map_err(internal)?,
        disabled: s.auth.config.disabled,
        oidc: s.auth.oidc.as_ref().map(|o| o.sign_in()),
    }))
}

/// The client's preference stores the server keeps for each user.
const STORES: [&str; 2] = ["earmark:appearance", "earmark:reader"];
const MAX_STORE: usize = 4096;

/// Replaces one of the caller's preference stores with the body, a JSON object.
pub async fn save_preference(
    State(s): State<Shared>,
    axum::Extension(user): axum::Extension<User>,
    UrlPath(key): UrlPath<String>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let bad = |why: &str| Err((StatusCode::BAD_REQUEST, why.to_owned()));
    if !STORES.contains(&key.as_str()) {
        return bad("no such preference store");
    }
    if body.len() > MAX_STORE {
        return bad("a preference store is at most 4 KiB");
    }
    if serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&body).is_err() {
        return bad("a preference store is a JSON object");
    }
    let body = std::str::from_utf8(&body).map_err(internal)?;
    db::save_preference(&s.db(), user.id, &key, body).map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn api_keys(
    State(s): State<Shared>,
    axum::Extension(user): axum::Extension<User>,
) -> Result<Json<Vec<ApiKey>>, ApiError> {
    db::api_keys(&s.db(), user.id).map(Json).map_err(internal)
}

/// A name someone gives (an API key's, the app's device's) is at most this many characters.
pub const MAX_NAME: usize = 100;

/// A name someone gives, trimmed: not blank, not too long, no control characters. `what`
/// says what is named, for the message.
pub fn valid_name(name: &str, code: &'static str, what: &str) -> Result<String, Response> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.contains(char::is_control) {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            code,
            &format!("Name {what}, in at most {MAX_NAME} characters."),
        ));
    }
    Ok(name.to_owned())
}

/// A new API key for the caller, answered this once: only its hash is kept.
pub async fn create_api_key(
    _: Session,
    State(s): State<Shared>,
    ip: ClientIp,
    axum::Extension(user): axum::Extension<User>,
    Json(b): Json<NewApiKey>,
) -> Result<Json<CreatedApiKey>, Response> {
    let name = &valid_name(&b.name, "key_name", "the key")?;
    let now = now();
    if b.expires_at.is_some_and(|at| at <= now) {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "key_expiry",
            "A key's expiry must be in the future.",
        ));
    }
    let key = format!("{KEY_PREFIX}{}", random(32));
    let prefix = &key[..8];
    let conn = s.db();
    let id = db::create_api_key(
        &conn,
        user.id,
        name,
        (&token_hash(&key), prefix),
        now,
        b.expires_at,
    )
    .map_err(server_error)?;
    drop(conn);
    audit(&s, &ip, db::Who::Id(user.id), "key_created", Some(name));
    let info = ApiKey {
        id: id.to_string(),
        name: name.to_owned(),
        prefix: prefix.to_owned(),
        created_at: now,
        last_used_at: None,
        expires_at: b.expires_at,
    };
    Ok(Json(CreatedApiKey { key, info }))
}

/// Revokes one of the caller's API keys.
pub async fn revoke_api_key(
    _: Session,
    State(s): State<Shared>,
    ip: ClientIp,
    axum::Extension(user): axum::Extension<User>,
    UrlPath(id): UrlPath<i64>,
) -> Result<StatusCode, ApiError> {
    let revoked = db::delete_api_key(&s.db(), user.id, id).map_err(internal)?;
    match revoked {
        Some(name) => {
            audit(&s, &ip, db::Who::Id(user.id), "key_revoked", Some(&name));
            Ok(StatusCode::NO_CONTENT)
        }
        None => Err((StatusCode::NOT_FOUND, "no such key".into())),
    }
}

/// At start: completes the first admin from `ADMIN_USERNAME` while in setup (sign-in off
/// too, so turning it on later needs no setup), else logs the setup code (`base`: where
/// people open the web app).
pub fn bootstrap(s: &Shared, base: &str) -> Result<()> {
    if !db::in_setup(&s.db())? {
        return Ok(());
    }
    if let Some((name, password)) = &s.auth.config.admin {
        db::complete_admin(&s.db(), name, &hash(password))?;
        eprintln!("created admin {name:?} from ADMIN_USERNAME");
    } else if !s.auth.config.disabled {
        eprintln!(
            "setup: open {base}/setup and enter code {}",
            shown_code(&s.auth.setup_code)
        );
    }
    Ok(())
}

/// `earmark-server reset-password <username> [--admin]`: a new random password for the
/// account, printed once; it is turned on, made admin with `--admin`, signed out
/// everywhere, and its API keys revoked. Runs beside the server, on the same database.
pub fn reset_password(path: &std::path::Path, args: &[String]) -> Result<()> {
    let (admin, names): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| *a == "--admin");
    let [name] = names[..] else {
        bail!("usage: earmark-server reset-password <username> [--admin]");
    };
    let mut conn = db::connect(path)?;
    let password = random(15);
    if !db::reset_password(&mut conn, name, &hash(&password), !admin.is_empty())? {
        let names = db::usernames(&conn)?;
        bail!(
            "no user {name:?}; the users are: {}",
            if names.is_empty() {
                "none yet (the server is in setup)".into()
            } else {
                names.join(", ")
            }
        );
    }
    let who = db::Who::Name(name);
    db::audit(
        &conn,
        now(),
        None,
        who,
        "password_reset",
        Some("reset-password"),
    )?;
    println!("new password for \"{name}\": {password}");
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use axum::{Router, body::Body};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;
    use crate::{AppState, router};

    pub(crate) fn on() -> Config {
        Config {
            disabled: false,
            ..Config::off()
        }
    }

    /// A server with one book, an ebook alone, and `config`.
    pub(crate) fn server(config: Config) -> (Shared, Router) {
        let mut conn = db::open(Path::new(":memory:")).unwrap();
        db::replace_library(&mut conn, &[db::test_book("a", &["/a.epub"], &[])]).unwrap();
        let state = AppState::new(conn, PathBuf::new(), config);
        (state.clone(), router(state))
    }

    pub(crate) struct Answer {
        pub status: StatusCode,
        pub headers: HeaderMap,
        pub body: Value,
    }

    impl Answer {
        /// The session cookie it sets, as a `Cookie` header.
        pub fn cookie(&self) -> String {
            let set = self.headers[header::SET_COOKIE].to_str().unwrap();
            set.split(';').next().unwrap().to_owned()
        }

        pub fn code(&self) -> &str {
            self.body["code"].as_str().unwrap_or_default()
        }
    }

    /// A request from the web app (`Host` and `Origin` match), with `cookie`.
    pub(crate) fn request(
        method: &str,
        uri: &str,
        cookie: Option<&str>,
        body: Option<String>,
    ) -> Request {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "earmark.test")
            .header(header::ORIGIN, "http://earmark.test")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        req.body(body.map_or_else(Body::empty, Body::from)).unwrap()
    }

    /// `req` as if it came over TCP from `peer`.
    pub(crate) fn from_ip(mut req: Request, peer: &str) -> Request {
        let peer = SocketAddr::new(peer.parse().unwrap(), 50_000);
        req.extensions_mut().insert(ConnectInfo(peer));
        req
    }

    pub(crate) async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> Answer {
        let body = body.map(|b| b.to_string());
        send(app, request(method, uri, cookie, body)).await
    }

    /// The status of a body-less request with `cookie`.
    async fn status(app: &Router, method: &str, uri: &str, cookie: &str) -> StatusCode {
        call(app, method, uri, Some(cookie), None).await.status
    }

    pub(crate) async fn send(app: &Router, req: Request) -> Answer {
        let res = app.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Answer {
            status,
            headers,
            body,
        }
    }

    /// Sets up the first admin "ada" and answers their session cookie.
    pub(crate) async fn set_up(s: &Shared, app: &Router) -> String {
        let code = shown_code(&s.auth.setup_code).to_lowercase();
        let body = json!({ "code": code, "username": "Ada", "password": "correct horse" });
        let a = call(app, "POST", "/api/auth/setup", None, Some(body)).await;
        assert_eq!(a.status, StatusCode::OK, "{:?}", a.body);
        a.cookie()
    }

    pub(crate) async fn sign_in(app: &Router, username: &str, password: &str) -> Answer {
        let body = json!({ "username": username, "password": password });
        call(app, "POST", "/api/auth/sign-in", None, Some(body)).await
    }

    /// Every route in `router()` is listed here as public or private, so a new one can't be
    /// added without that decision; and signed out, every private one answers 401.
    #[tokio::test]
    async fn every_route_is_public_or_private() {
        let public = [
            ("GET", "/api/health"),
            ("GET", "/api/auth"),
            ("POST", "/api/auth/setup"),
            ("POST", "/api/auth/sign-in"),
            ("POST", "/api/auth/sign-out"),
            ("GET", "/api/auth/oidc/start"),
            ("GET", "/api/auth/oidc/callback"),
            ("GET", "/api/auth/mobile/start"),
            ("GET", "/api/auth/mobile/pending/{id}"),
            ("POST", "/api/auth/mobile/pending/{id}"),
            ("POST", "/api/auth/mobile/sign-in"),
            ("POST", "/api/auth/mobile/token"),
        ];
        let private = [
            ("GET", "/api/library", "/api/library"),
            ("POST", "/api/library/scan", "/api/library/scan"),
            ("GET", "/api/library/decisions", "/api/library/decisions"),
            (
                "POST",
                "/api/library/decisions/undo",
                "/api/library/decisions/undo",
            ),
            ("GET", "/api/books/{id}", "/api/books/1"),
            ("GET", "/api/books/{id}/map", "/api/books/1/map"),
            ("POST", "/api/books/{id}/process", "/api/books/1/process"),
            ("POST", "/api/books/{id}/confirm", "/api/books/1/confirm"),
            ("POST", "/api/books/{id}/split", "/api/books/1/split"),
            ("POST", "/api/books/{id}/choose", "/api/books/1/choose"),
            ("POST", "/api/books/{id}/pair", "/api/books/1/pair"),
            ("POST", "/api/books/{id}/join", "/api/books/1/join"),
            ("GET", "/api/books/{id}/content", "/api/books/1/content"),
            ("GET", "/api/books/{id}/search", "/api/books/1/search?q=a"),
            (
                "GET",
                "/api/books/{id}/assets/{*href}",
                "/api/books/1/assets/a.png",
            ),
            ("GET", "/api/books/{id}/audio/{n}", "/api/books/1/audio/0"),
            (
                "GET",
                "/api/books/{id}/cover/{size}",
                "/api/books/1/cover/small",
            ),
            ("GET", "/api/books/{id}/position", "/api/books/1/position"),
            ("PUT", "/api/books/{id}/position", "/api/books/1/position"),
            (
                "DELETE",
                "/api/books/{id}/position",
                "/api/books/1/position",
            ),
            ("PUT", "/api/books/{id}/finished", "/api/books/1/finished"),
            (
                "DELETE",
                "/api/books/{id}/finished",
                "/api/books/1/finished",
            ),
            ("GET", "/api/books/{id}/bookmarks", "/api/books/1/bookmarks"),
            (
                "POST",
                "/api/books/{id}/bookmarks",
                "/api/books/1/bookmarks",
            ),
            (
                "PUT",
                "/api/books/{id}/bookmarks/{bookmark}",
                "/api/books/1/bookmarks/1",
            ),
            (
                "DELETE",
                "/api/books/{id}/bookmarks/{bookmark}",
                "/api/books/1/bookmarks/1",
            ),
            (
                "PUT",
                "/api/me/preferences/{key}",
                "/api/me/preferences/earmark:reader",
            ),
            ("GET", "/api/me/keys", "/api/me/keys"),
            ("POST", "/api/me/keys", "/api/me/keys"),
            ("DELETE", "/api/me/keys/{id}", "/api/me/keys/1"),
            ("GET", "/api/admin/audit", "/api/admin/audit"),
            ("GET", "/api/me/oidc/connect", "/api/me/oidc/connect"),
            ("GET", "/api/me/devices", "/api/me/devices"),
            ("DELETE", "/api/me/devices/{id}", "/api/me/devices/1"),
            ("POST", "/api/me/devices/pair", "/api/me/devices/pair"),
            (
                "DELETE",
                "/api/admin/users/{id}/devices",
                "/api/admin/users/2/devices",
            ),
            ("GET", "/api/admin/jobs", "/api/admin/jobs"),
            ("GET", "/api/admin/users", "/api/admin/users"),
            ("POST", "/api/admin/users", "/api/admin/users"),
            ("PATCH", "/api/admin/users/{id}", "/api/admin/users/2"),
            ("DELETE", "/api/admin/users/{id}", "/api/admin/users/2"),
            (
                "PUT",
                "/api/admin/users/{id}/password",
                "/api/admin/users/2/password",
            ),
            (
                "DELETE",
                "/api/admin/users/{id}/oidc",
                "/api/admin/users/2/oidc",
            ),
            ("GET", "/api/{*rest}", "/api/nothing-here"),
        ];
        let source = include_str!("main.rs");
        let router_fn = &source[source.find("fn router(").unwrap()..];
        let router_fn = &router_fn[..router_fn.find("\n}\n").unwrap()];
        let mut routed: Vec<&str> = router_fn
            .split(".route(")
            .skip(1)
            .map(|r| r.trim_start().trim_start_matches('"'))
            .map(|r| &r[..r.find('"').unwrap()])
            .collect();
        let mut listed: Vec<&str> = public
            .iter()
            .map(|r| r.1)
            .chain(private.iter().map(|r| r.1))
            .collect();
        routed.sort_unstable();
        listed.sort_unstable();
        listed.dedup();
        assert_eq!(routed, listed, "a route needs a public or private decision");

        let (_, app) = server(on());
        for (method, _, uri) in private {
            let a = call(&app, method, uri, None, None).await;
            assert_eq!(
                (a.status, a.code()),
                (StatusCode::UNAUTHORIZED, "signed_out"),
                "{method} {uri}"
            );
        }
        for (method, uri) in public {
            let a = call(&app, method, uri, None, Some(json!({}))).await;
            assert_ne!(a.status, StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
        // Signed out, health says nothing about the library's folders.
        let health = call(&app, "GET", "/api/health", None, None).await;
        assert_eq!(health.body["scan"], Value::Null);
    }

    #[tokio::test]
    async fn setup_needs_the_code_from_the_log_and_happens_once() {
        let (s, app) = server(on());
        let status = call(&app, "GET", "/api/auth", None, None).await.body;
        assert_eq!(
            status,
            json!({ "user": null, "setup": true, "disabled": false, "oidc": null })
        );
        let setup = |code: &str, password: &str| json!({ "code": code, "username": " Ada ", "password": password });
        let wrong = call(
            &app,
            "POST",
            "/api/auth/setup",
            None,
            Some(setup("AAAA-AAAA", "correct horse")),
        )
        .await;
        assert_eq!(
            (wrong.status, wrong.code()),
            (StatusCode::UNAUTHORIZED, "setup_code")
        );
        let code = shown_code(&s.auth.setup_code);
        let short = call(
            &app,
            "POST",
            "/api/auth/setup",
            None,
            Some(setup(&code, "short")),
        )
        .await;
        assert_eq!(
            (short.status, short.code()),
            (StatusCode::BAD_REQUEST, "password")
        );
        assert!(db::in_setup(&s.db()).unwrap());

        let cookie = set_up(&s, &app).await;
        let me = call(&app, "GET", "/api/auth", Some(&cookie), None)
            .await
            .body;
        assert_eq!(me["user"]["username"], "Ada");
        assert_eq!(
            (me["user"]["role"].as_str(), me["setup"].as_bool()),
            (Some("admin"), Some(false))
        );
        let again = call(
            &app,
            "POST",
            "/api/auth/setup",
            None,
            Some(setup(&code, "another one")),
        )
        .await;
        assert_eq!(again.status, StatusCode::CONFLICT);
        // Signed in, health has the scan.
        let health = call(&app, "GET", "/api/health", Some(&cookie), None).await;
        assert!(health.body["scan"].is_object());
    }

    #[tokio::test]
    async fn a_session_ends_at_sign_out_and_at_a_password_reset() {
        let (s, app) = server(on());
        let first = set_up(&s, &app).await;
        assert_eq!(
            status(&app, "GET", "/api/library", &first).await,
            StatusCode::OK
        );

        // Any case of the username; one message for a wrong password and an unknown user.
        let wrong = sign_in(&app, "ADA", "wrong horse").await;
        let unknown = sign_in(&app, "bob", "correct horse").await;
        assert_eq!(
            (wrong.status, wrong.code()),
            (StatusCode::UNAUTHORIZED, "bad_credentials")
        );
        assert_eq!(wrong.body, unknown.body);
        let second = sign_in(&app, "ADA", "correct horse").await;
        assert_eq!(second.status, StatusCode::OK);
        assert_eq!(second.body["username"], "Ada");
        let set = second.headers[header::SET_COOKIE].to_str().unwrap();
        assert!(
            set.contains("HttpOnly") && set.contains("SameSite=Lax") && !set.contains("Secure"),
            "{set}"
        );
        let second = second.cookie();

        let out = call(&app, "POST", "/api/auth/sign-out", Some(&first), None).await;
        assert!(
            out.headers[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
        assert_eq!(
            status(&app, "GET", "/api/library", &first).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            status(&app, "GET", "/api/library", &second).await,
            StatusCode::OK
        );

        // Another cookie beside it, as a browser may send.
        let both = format!("theme=dark; {second}");
        assert_eq!(
            status(&app, "GET", "/api/library", &both).await,
            StatusCode::OK
        );
        assert!(db::reset_password(&mut s.db(), "ada", &hash("new password"), false).unwrap());
        assert_eq!(
            status(&app, "GET", "/api/library", &second).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            sign_in(&app, "ada", "new password").await.status,
            StatusCode::OK
        );
    }

    #[test]
    fn a_session_unused_for_session_days_ends() {
        let conn = db::open(Path::new(":memory:")).unwrap();
        let day = 86_400;
        db::create_session(&conn, "h", FIRST_ADMIN, None, 0, 30 * day).unwrap();
        let seen = || -> u64 {
            conn.query_row("SELECT seen_at FROM sessions", [], |r| r.get(0))
                .unwrap()
        };
        let renewed = |now| {
            db::session_user(&conn, "h", now, 30 * day)
                .unwrap()
                .map(|u| u.1)
        };
        // Written at most hourly.
        assert_eq!(renewed(1800), Some(false));
        assert_eq!(seen(), 0);
        assert_eq!(renewed(29 * day), Some(true));
        assert_eq!(seen(), 29 * day);
        assert!(
            db::session_user(&conn, "h", 59 * day + 1, 30 * day)
                .unwrap()
                .is_none()
        );
        assert!(
            db::session_user(&conn, "other", 29 * day, 30 * day)
                .unwrap()
                .is_none()
        );
    }

    /// Another site can't change anything, sign a visitor in or out; a request with no
    /// Origin (not a browser) can.
    #[tokio::test]
    async fn a_request_from_another_site_is_refused() {
        let (s, app) = server(on());
        let cookie = set_up(&s, &app).await;
        let from = |origin: Option<&str>, method: &str, uri: &str, body: Value| {
            let mut req = request(method, uri, Some(&cookie), Some(body.to_string()));
            req.headers_mut().remove(header::ORIGIN);
            if let Some(o) = origin {
                req.headers_mut()
                    .insert(header::ORIGIN, HeaderValue::from_str(o).unwrap());
            }
            req
        };
        let position = json!({ "blockId": "", "ms": 0, "mode": "read", "updatedAt": 1 });
        let sign_in = json!({ "username": "ada", "password": "correct horse" });
        for (method, uri, body) in [
            ("PUT", "/api/books/1/position", &position),
            ("POST", "/api/auth/sign-in", &sign_in),
            ("POST", "/api/auth/sign-out", &json!(null)),
        ] {
            let evil = send(
                &app,
                from(Some("https://evil.example"), method, uri, body.clone()),
            )
            .await;
            assert_eq!(
                (evil.status, evil.code()),
                (StatusCode::FORBIDDEN, "origin"),
                "{uri}"
            );
        }
        let get = Request::get("/api/library")
            .header(header::ORIGIN, "https://evil.example")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, get).await.status, StatusCode::OK);
        let ours = send(
            &app,
            from(
                Some("http://earmark.test"),
                "PUT",
                "/api/books/1/position",
                position.clone(),
            ),
        )
        .await;
        assert_eq!(ours.status, StatusCode::NO_CONTENT);
        let script = send(
            &app,
            from(None, "PUT", "/api/books/1/position", position.clone()),
        )
        .await;
        assert_eq!(script.status, StatusCode::NO_CONTENT);
        // An API client's bearer token is no browser's, so it passes on to the key check;
        // any other Authorization may be a browser's.
        for (auth, status) in [
            ("Basic YWRhOng=", StatusCode::FORBIDDEN),
            ("Bearer some-key", StatusCode::UNAUTHORIZED),
        ] {
            let mut req = from(
                Some("https://evil.example"),
                "PUT",
                "/api/books/1/position",
                position.clone(),
            );
            req.headers_mut()
                .insert(header::AUTHORIZATION, HeaderValue::from_static(auth));
            assert_eq!(send(&app, req).await.status, status, "{auth}");
        }
        // A browser that sends Sec-Fetch-Site is judged by it: a sibling subdomain
        // (same-site) is another site too.
        for (site, status) in [
            ("cross-site", StatusCode::FORBIDDEN),
            ("same-site", StatusCode::FORBIDDEN),
            ("same-origin", StatusCode::NO_CONTENT),
        ] {
            let mut req = from(None, "PUT", "/api/books/1/position", position.clone());
            req.headers_mut()
                .insert("sec-fetch-site", HeaderValue::from_static(site));
            assert_eq!(send(&app, req).await.status, status, "{site}");
        }

        // With PUBLIC_URL, only its origin, whatever the Host (behind a proxy).
        let (s, app) = server(Config {
            origin: Some(origin_of("https://Earmark.example.com/").unwrap()),
            ..on()
        });
        let code = shown_code(&s.auth.setup_code);
        let setup = json!({ "code": code, "username": "ada", "password": "correct horse" });
        let req = |origin: &str| {
            Request::post("/api/auth/setup")
                .header(header::HOST, "earmark:8080")
                .header(header::ORIGIN, origin)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(setup.to_string()))
                .unwrap()
        };
        assert_eq!(
            send(&app, req("http://earmark:8080")).await.status,
            StatusCode::FORBIDDEN
        );
        let a = send(&app, req("https://earmark.example.com")).await;
        assert_eq!(a.status, StatusCode::OK);
        assert!(
            a.headers[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .ends_with("; Secure")
        );
    }

    #[test]
    fn sign_in_is_limited_per_username_after_five_failures() {
        let limit = Limit::new(FREE_TRIES);
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        // Five at once, as a burst would send them: the sixth waits, though none has
        // finished failing yet.
        for _ in 0..5 {
            assert_eq!(limit.attempt("ada", at(0)), Ok(()));
        }
        assert_eq!(
            limit.attempt("ada", at(4)),
            Err((Duration::from_secs(26), 5))
        );
        assert_eq!(limit.attempt("bob", at(4)), Ok(()));
        // One try per 30 seconds.
        assert_eq!(limit.attempt("ada", at(30)), Ok(()));
        assert_eq!(
            limit.attempt("ada", at(40)),
            Err((Duration::from_secs(20), 6))
        );
        // A success, or 15 minutes, clears it.
        limit.succeeded("ada");
        assert_eq!(limit.attempt("ada", at(40)), Ok(()));
        for _ in 0..5 {
            limit.attempt("cy", at(5)).unwrap();
        }
        assert_eq!(limit.attempt("cy", at(15 * 60 + 5)), Ok(()));
    }

    /// Made-up names can't grow the map past `MAX_TRACKED`: the longest unused goes first,
    /// not a name being guessed at now.
    #[test]
    fn the_limit_forgets_the_longest_unused_name_when_full() {
        let limit = Limit::new(FREE_TRIES);
        let t0 = Instant::now();
        limit.attempt("old", t0).unwrap();
        for _ in 0..5 {
            limit.attempt("ada", t0 + Duration::from_secs(1)).unwrap();
        }
        let later = t0 + Duration::from_secs(2);
        // One past the cap with "old" and "ada".
        for n in 0..MAX_TRACKED - 1 {
            limit.attempt(&n.to_string(), later).unwrap();
        }
        let map = limit.map();
        assert_eq!(map.len(), MAX_TRACKED);
        assert!(!map.contains_key("old") && map.contains_key("ada"));
    }

    /// `X-Forwarded-For` is believed only from a trusted proxy, and only as far back as the
    /// first hop that isn't one: what is left of it, the client could have written.
    #[test]
    fn the_client_ip_comes_through_trusted_proxies_only() {
        let trusted: Vec<IpNet> = vec!["172.16.0.0/12".parse().unwrap()];
        let ip = |peer: &str, xff: &[&str]| {
            let mut h = HeaderMap::new();
            for v in xff {
                h.append("x-forwarded-for", HeaderValue::from_str(v).unwrap());
            }
            client_ip(peer.parse().unwrap(), &h, &trusted).to_string()
        };
        // An untrusted peer's header is ignored.
        assert_eq!(ip("198.51.100.1", &["203.0.113.9"]), "198.51.100.1");
        // Through the proxy: the address it heard from.
        assert_eq!(ip("172.18.0.2", &["203.0.113.9"]), "203.0.113.9");
        // A forged first hop is left of the real one, and not believed.
        assert_eq!(
            ip("172.18.0.2", &["6.6.6.6, 203.0.113.9", "172.18.0.3"]),
            "203.0.113.9"
        );
        // No header: the proxy itself.
        assert_eq!(ip("172.18.0.2", &[]), "172.18.0.2");
        // Ports and brackets, as some proxies write them.
        assert_eq!(ip("172.18.0.2", &["203.0.113.9:5678"]), "203.0.113.9");
        assert_eq!(ip("172.18.0.2", &["[2001:db8::1]:443"]), "2001:db8::1");
        assert_eq!(ip("172.18.0.2", &["[2001:db8::1]"]), "2001:db8::1");
        // A hop that isn't an address stands for the client, not the proxy.
        assert_eq!(ip("172.18.0.2", &["junk, 172.18.0.3"]), "junk");
        // IPv4 as IPv6 (a dual-stack socket) is matched as IPv4.
        assert_eq!(ip("::ffff:172.18.0.2", &["203.0.113.9"]), "203.0.113.9");
    }

    /// A range of TRUSTED_PROXIES written as IPv4-mapped IPv6 matches IPv4 peers.
    #[test]
    fn mapped_trusted_proxies_match_ipv4_peers() {
        let net = ipv4_if_mapped("::ffff:172.16.0.0/108".parse().unwrap());
        assert_eq!(net, "172.16.0.0/12".parse::<IpNet>().unwrap());
        let h = HeaderMap::from_iter([(
            header::HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static("203.0.113.9"),
        )]);
        assert_eq!(
            client_ip("172.18.0.2".parse().unwrap(), &h, &[net]),
            "203.0.113.9"
        );
    }

    /// An IPv6 client is limited by its /64: rotating addresses in it buys nothing.
    #[test]
    fn ipv6_clients_are_limited_by_their_64() {
        let key = |ip: &str| ClientIp(Some(ip.into())).key().unwrap();
        assert_eq!(key("2001:db8:1:2::1"), key("2001:db8:1:2:ffff::9"));
        assert_eq!(key("2001:db8:1:2::1"), "2001:db8:1:2::/64");
        assert_ne!(key("2001:db8:1:2::1"), key("2001:db8:1:3::1"));
        assert_eq!(key("203.0.113.9"), "203.0.113.9");
    }

    /// Failures from one IP are limited across usernames; a household signing in from one
    /// address never is.
    #[tokio::test]
    async fn sign_in_failures_are_limited_per_ip() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        let from = |ip: &str, username: &str, password: &str| {
            let body = json!({ "username": username, "password": password }).to_string();
            let req = request("POST", "/api/auth/sign-in", None, Some(body));
            send(&app, from_ip(req, ip))
        };
        let home = "203.0.113.7";
        for _ in 0..25 {
            assert_eq!(
                from(home, "ada", "correct horse").await.status,
                StatusCode::OK
            );
        }
        for n in 0..FREE_IP_TRIES {
            let a = from(home, &format!("guess{n}"), "x").await;
            assert_eq!(a.code(), "bad_credentials");
        }
        assert_eq!(
            from(home, "ada", "correct horse").await.code(),
            "rate_limited"
        );
        assert_eq!(
            from("203.0.113.8", "ada", "correct horse").await.status,
            StatusCode::OK
        );
    }

    /// Sign-ins (with why one failed), sign-outs and keys are in the audit log with the
    /// client's IP: the real one through a trusted proxy, never one an untrusted peer wrote.
    /// Only an admin reads it.
    #[tokio::test]
    async fn the_audit_log_records_sign_ins_with_the_client_ip() {
        let (s, app) = server(Config {
            trusted_proxies: vec!["172.16.0.0/12".parse().unwrap()],
            ..on()
        });
        let ada = set_up(&s, &app).await;
        let via = |peer: &str, xff: &str, username: &str, password: &str| {
            let body = json!({ "username": username, "password": password }).to_string();
            let mut req = request("POST", "/api/auth/sign-in", None, Some(body));
            req.headers_mut()
                .insert("x-forwarded-for", HeaderValue::from_str(xff).unwrap());
            send(&app, from_ip(req, peer))
        };
        via("172.18.0.2", "203.0.113.9", "ADA", "wrong horse").await;
        // A password typed as the username isn't recorded.
        via("172.18.0.2", "203.0.113.9", "correct horse", "x").await;
        via("198.51.100.1", "6.6.6.6", "ada", "correct horse").await;
        call(&app, "POST", "/api/auth/sign-out", Some(&ada), None).await;
        let ada = sign_in(&app, "ada", "correct horse").await.cookie();
        let key = json!({ "name": "downloader", "expiresAt": null });
        call(&app, "POST", "/api/me/keys", Some(&ada), Some(key)).await;

        let log = call(&app, "GET", "/api/admin/audit", Some(&ada), None).await;
        let rows: Vec<_> = log.body.as_array().unwrap().iter().rev().collect();
        let row = |r: &Value| {
            [&r["event"], &r["username"], &r["detail"], &r["ip"]]
                .map(|v| v.as_str().map(str::to_owned))
        };
        let s_ = |v: &str| Some(v.to_owned());
        assert_eq!(
            rows.iter().map(|r| row(r)).collect::<Vec<_>>(),
            [
                [s_("sign_in"), s_("Ada"), s_("setup"), None],
                [
                    s_("sign_in_failed"),
                    s_("Ada"),
                    s_("bad_credentials"),
                    s_("203.0.113.9")
                ],
                [
                    s_("sign_in_failed"),
                    s_("(unknown)"),
                    s_("bad_credentials"),
                    s_("203.0.113.9")
                ],
                [s_("sign_in"), s_("Ada"), s_("password"), s_("198.51.100.1")],
                [s_("sign_out"), s_("Ada"), None, None],
                [s_("sign_in"), s_("Ada"), s_("password"), None],
                [s_("key_created"), s_("Ada"), s_("downloader"), None],
            ]
        );
        assert!(rows.iter().all(|r| r["at"].as_u64().unwrap() >= now() - 60));

        db::test_user(&s.db(), "bob");
        db::reset_password(&mut s.db(), "bob", &hash("bobs password"), false).unwrap();
        let bob = sign_in(&app, "bob", "bobs password").await.cookie();
        let refused = call(&app, "GET", "/api/admin/audit", Some(&bob), None).await;
        assert_eq!(refused.code(), "admin_only");
    }

    /// Refusals no limit counts write no rows: a flood can't fill the log.
    #[tokio::test]
    async fn a_flood_of_refusals_writes_a_bounded_audit_log() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        let rows = || db::audit_log(&s.db()).unwrap().len();
        let before = rows();
        for n in 0..30 {
            let long = "a".repeat(MAX_USERNAME + 1);
            let name = if n % 2 == 0 {
                long
            } else {
                format!("guess{n}")
            };
            let body = json!({ "username": name, "password": "x" }).to_string();
            let req = request("POST", "/api/auth/sign-in", None, Some(body));
            send(&app, from_ip(req, "203.0.113.7")).await;
        }
        assert_eq!(rows() - before, FREE_IP_TRIES as usize);
        // Setup on a set-up server, any number of times.
        for _ in 0..10 {
            let setup = json!({ "code": "x", "username": " ", "password": "x" });
            call(&app, "POST", "/api/auth/setup", None, Some(setup)).await;
        }
        assert_eq!(rows() - before, FREE_IP_TRIES as usize);
    }

    /// Rows older than 90 days go as new ones come.
    #[test]
    fn the_audit_log_keeps_90_days() {
        let conn = db::open(Path::new(":memory:")).unwrap();
        let day = 86_400;
        db::audit(&conn, 0, None, db::Who::Nobody, "old", None).unwrap();
        db::audit(&conn, day, None, db::Who::Nobody, "kept", None).unwrap();
        db::audit(&conn, 91 * day, None, db::Who::Name("x"), "new", None).unwrap();
        let events: Vec<_> = db::audit_log(&conn)
            .unwrap()
            .into_iter()
            .map(|e| e.event)
            .collect();
        assert_eq!(events, ["new", "kept"]);
    }

    #[test]
    fn public_url_is_the_origin_a_browser_sends() {
        for (url, origin) in [
            (
                "https://Earmark.example.com/",
                "https://earmark.example.com",
            ),
            (
                "https://earmark.example.com:443/books",
                "https://earmark.example.com",
            ),
            ("http://nas.local:80", "http://nas.local"),
            ("http://nas.local:8080/", "http://nas.local:8080"),
            ("https://nas.local:80", "https://nas.local:80"),
        ] {
            assert_eq!(origin_of(url).unwrap(), origin, "{url}");
        }
    }

    #[tokio::test]
    async fn a_rate_limited_sign_in_says_when_to_try_again() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        for _ in 0..5 {
            assert_eq!(
                sign_in(&app, "ada", "wrong horse").await.status,
                StatusCode::UNAUTHORIZED
            );
        }
        let limited = sign_in(&app, "ada", "correct horse").await;
        assert_eq!(
            (limited.status, limited.code()),
            (StatusCode::TOO_MANY_REQUESTS, "rate_limited")
        );
        // Each argon2 sign-in can take a second on a slow runner, eating into the 30 s pause.
        let wait: u64 = limited.headers[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((1..=30).contains(&wait), "Retry-After: {wait}");
    }

    #[tokio::test]
    async fn each_reader_has_their_own_position_and_preferences() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        db::test_user(&s.db(), "bob");
        db::reset_password(&mut s.db(), "bob", &hash("bobs password"), false).unwrap();
        let bob = sign_in(&app, "bob", "bobs password").await;
        assert_eq!(bob.body["role"], "user");
        let bob = bob.cookie();

        let at = |at: u64| json!({ "blockId": "", "ms": 0, "mode": "read", "updatedAt": at });
        for (who, block) in [(&ada, 1), (&bob, 2)] {
            let saved = call(
                &app,
                "PUT",
                "/api/books/1/position",
                Some(who),
                Some(at(block)),
            )
            .await;
            assert_eq!(saved.status, StatusCode::NO_CONTENT);
        }
        for (who, at) in [(&ada, 1), (&bob, 2)] {
            let p = call(&app, "GET", "/api/books/1/position", Some(who), None)
                .await
                .body;
            assert_eq!(p["updatedAt"], at);
            let library = call(&app, "GET", "/api/library", Some(who), None)
                .await
                .body;
            assert_eq!(library.as_array().unwrap().len(), 1);
            assert_eq!(library[0]["openedAt"], at);
        }

        // One store doesn't touch the other, or another reader's.
        let put = |who: &String, key: &str, body: &str| {
            let uri = format!("/api/me/preferences/{key}");
            send(&app, request("PUT", &uri, Some(who), Some(body.to_owned())))
        };
        let reader = r#"{"textSize":3}"#;
        assert_eq!(
            put(&ada, "earmark:appearance", r#"{"theme":"dark"}"#)
                .await
                .status,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            put(&ada, "earmark:reader", reader).await.status,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            put(&ada, "earmark:appearance", r#"{"theme":"light"}"#)
                .await
                .status,
            StatusCode::NO_CONTENT
        );
        let ada_status = call(&app, "GET", "/api/auth", Some(&ada), None).await.body;
        assert_eq!(
            ada_status["user"]["preferences"],
            json!({ "earmark:appearance": { "theme": "light" }, "earmark:reader": { "textSize": 3 } })
        );
        let bob_status = call(&app, "GET", "/api/auth", Some(&bob), None).await.body;
        assert_eq!(bob_status["user"]["preferences"], json!({}));
        let big = format!(r#"{{"x":"{}"}}"#, "a".repeat(MAX_STORE));
        for (key, body) in [
            ("earmark:reader", "[1]"),
            ("earmark:reader", "not json"),
            ("earmark:reader", big.as_str()),
            ("earmark:other", "{}"),
        ] {
            assert_eq!(
                put(&ada, key, body).await.status,
                StatusCode::BAD_REQUEST,
                "{key} {body:.20}"
            );
        }

        // Changing the library is an admin's, with a message the screen can show.
        let refused = call(&app, "POST", "/api/library/scan", Some(&bob), None).await;
        assert_eq!(
            (refused.status, refused.code()),
            (StatusCode::FORBIDDEN, "admin_only")
        );
        assert_eq!(
            status(&app, "POST", "/api/library/scan", &ada).await,
            StatusCode::ACCEPTED
        );
    }

    /// Each reader sees and changes only their own bookmarks: another's is no such bookmark.
    #[tokio::test]
    async fn each_reader_has_their_own_bookmarks() {
        let (s, app) = server(on());
        let ada = set_up(&s, &app).await;
        db::test_user(&s.db(), "bob");
        db::reset_password(&mut s.db(), "bob", &hash("bobs password"), false).unwrap();
        let bob = sign_in(&app, "bob", "bobs password").await.cookie();
        let list = "/api/books/1/bookmarks";

        let new = json!({ "blockId": "b1", "ms": 5000, "note": "  the boat  " });
        let made = call(&app, "POST", list, Some(&ada), Some(new)).await;
        assert_eq!(made.status, StatusCode::CREATED);
        assert_eq!(
            (&made.body["blockId"], &made.body["ms"], &made.body["note"]),
            (&json!("b1"), &json!(5000), &json!("the boat"))
        );
        let one = format!("{list}/{}", made.body["id"].as_str().unwrap());
        // Set while reading: no time.
        let read = json!({ "blockId": "b2" });
        let read = call(&app, "POST", list, Some(&ada), Some(read)).await;
        assert_eq!(read.body["ms"], Value::Null);
        let none = json!({ "blockId": "b1" });
        let missing = call(
            &app,
            "POST",
            "/api/books/9/bookmarks",
            Some(&ada),
            Some(none),
        )
        .await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND);

        let mine = call(&app, "GET", list, Some(&ada), None).await.body;
        assert_eq!(mine.as_array().unwrap().len(), 2);
        assert_eq!(
            call(&app, "GET", list, Some(&bob), None).await.body,
            json!([])
        );
        let note = |n: &str| Some(json!({ "note": n }));
        for method in ["PUT", "DELETE"] {
            let a = call(&app, method, &one, Some(&bob), note("mine now")).await;
            assert_eq!(a.status, StatusCode::NOT_FOUND, "{method}");
        }

        // A blank note clears it; a long one is refused with a message.
        let cleared = call(&app, "PUT", &one, Some(&ada), note(" ")).await;
        assert_eq!(
            (cleared.status, &cleared.body["note"]),
            (StatusCode::OK, &Value::Null)
        );
        let long = "a".repeat(501);
        let refused = call(&app, "PUT", &one, Some(&ada), note(&long)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        let long = json!({ "blockId": "b1", "note": long });
        let refused = call(&app, "POST", list, Some(&ada), Some(long)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);

        assert_eq!(
            status(&app, "DELETE", &one, &ada).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            status(&app, "DELETE", &one, &ada).await,
            StatusCode::NOT_FOUND
        );
        let mine = call(&app, "GET", list, Some(&ada), None).await.body;
        assert_eq!(mine.as_array().unwrap().len(), 1);
    }

    /// A request from a script with `key` as `Authorization: Bearer`, and no `Origin`.
    pub(crate) fn with_key(method: &str, uri: &str, key: &str) -> Request {
        let mut req = request(method, uri, None, None);
        req.headers_mut().remove(header::ORIGIN);
        let bearer = HeaderValue::from_str(&format!("Bearer {key}")).unwrap();
        req.headers_mut().insert(header::AUTHORIZATION, bearer);
        req
    }

    /// A key acts as its user, with their role; it is shown once, and stops when revoked,
    /// expired, or its user is turned off.
    #[tokio::test]
    async fn an_api_key_works_until_revoked_or_expired() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        let bob = db::test_user(&s.db(), "bob");
        db::reset_password(&mut s.db(), "bob", &hash("bobs password"), false).unwrap();
        let cookie = sign_in(&app, "bob", "bobs password").await.cookie();
        let create = |name: &str| {
            call(
                &app,
                "POST",
                "/api/me/keys",
                Some(&cookie),
                Some(json!({ "name": name, "expiresAt": null })),
            )
        };
        let made = create("downloader").await;
        assert_eq!(made.status, StatusCode::OK, "{:?}", made.body);
        let key = made.body["key"].as_str().unwrap().to_owned();
        assert!(key.starts_with("ek_") && key.len() == 46, "{key}");
        assert_eq!(made.body["info"]["prefix"], key[..8]);
        let listed = call(&app, "GET", "/api/me/keys", Some(&cookie), None).await;
        assert_eq!(listed.body.as_array().unwrap().len(), 1);
        assert!(!listed.body.to_string().contains(&key));

        let library = send(&app, with_key("GET", "/api/library", &key)).await;
        assert_eq!(library.status, StatusCode::OK);
        let scan = send(&app, with_key("POST", "/api/library/scan", &key)).await;
        assert_eq!(scan.code(), "admin_only");
        let used = db::api_keys(&s.db(), bob).unwrap();
        assert!(used[0].last_used_at.is_some());

        // Turned off: refused; on again: it works again.
        let bad_key = |key: &str| {
            let key = key.to_owned();
            let app = app.clone();
            async move {
                let a = send(&app, with_key("GET", "/api/library", &key)).await;
                (a.status, a.code().to_owned())
            }
        };
        let refused = (StatusCode::UNAUTHORIZED, "bad_key".to_owned());
        s.db()
            .execute("UPDATE users SET disabled = 1 WHERE id = ?1", [bob])
            .unwrap();
        assert_eq!(bad_key(&key).await, refused);
        s.db()
            .execute("UPDATE users SET disabled = 0 WHERE id = ?1", [bob])
            .unwrap();
        assert_eq!(bad_key(&key).await.0, StatusCode::OK);

        s.db()
            .execute("UPDATE api_keys SET expires_at = ?1", [now() - 1])
            .unwrap();
        assert_eq!(bad_key(&key).await, refused);

        let other = create("other").await.body;
        let other_key = other["key"].as_str().unwrap();
        let id = other["info"]["id"].as_str().unwrap();
        assert_eq!(bad_key(other_key).await.0, StatusCode::OK);
        let uri = format!("/api/me/keys/{id}");
        let revoked = call(&app, "DELETE", &uri, Some(&cookie), None).await;
        assert_eq!(revoked.status, StatusCode::NO_CONTENT);
        assert_eq!(bad_key(other_key).await, refused);
        assert_eq!(bad_key("ek_made-up").await, refused);

        // Past expiry dates and blank names are refused.
        let past = json!({ "name": "x", "expiresAt": 1 });
        let a = call(&app, "POST", "/api/me/keys", Some(&cookie), Some(past)).await;
        assert_eq!(a.code(), "key_expiry");
        assert_eq!(create(" ").await.code(), "key_name");
    }

    /// The cookie's Max-Age would end a session in daily use: when the server renews the
    /// session (hourly at most), it sends the cookie again.
    #[tokio::test]
    async fn a_session_in_use_gets_its_cookie_again() {
        let (s, app) = server(on());
        let cookie = set_up(&s, &app).await;
        let set_cookie = |a: &Answer| a.headers.get(header::SET_COOKIE).cloned();
        let library = || call(&app, "GET", "/api/library", Some(&cookie), None);
        assert_eq!(set_cookie(&library().await), None);
        s.db()
            .execute("UPDATE sessions SET seen_at = seen_at - 7200", [])
            .unwrap();
        let renewed = library().await;
        assert_eq!(renewed.status, StatusCode::OK);
        assert_eq!(renewed.cookie(), cookie);
        let set = set_cookie(&renewed).unwrap();
        assert!(set.to_str().unwrap().contains("Max-Age=2592000"), "{set:?}");
        assert_eq!(set_cookie(&library().await), None);
    }

    /// SQLite's NOCASE folds only ASCII: a name with other capitals signs in as typed.
    /// A name too long to be one is refused before it is counted or looked up.
    #[tokio::test]
    async fn usernames_sign_in_as_typed() {
        let (s, app) = server(on());
        set_up(&s, &app).await;
        db::test_user(&s.db(), "Ádám");
        db::reset_password(&mut s.db(), "Ádám", &hash("his password"), false).unwrap();
        assert_eq!(
            sign_in(&app, " Ádám ", "his password").await.status,
            StatusCode::OK
        );
        let long = sign_in(&app, &"a".repeat(MAX_USERNAME + 1), "x").await;
        assert_eq!(
            (long.status, long.code()),
            (StatusCode::BAD_REQUEST, "username")
        );
    }

    /// The setup code is short: after five wrong ones, one try per 30 seconds.
    #[tokio::test]
    async fn setup_codes_are_rate_limited() {
        let (s, app) = server(on());
        let setup =
            |code: &str| json!({ "code": code, "username": "ada", "password": "correct horse" });
        for _ in 0..5 {
            let a = call(
                &app,
                "POST",
                "/api/auth/setup",
                None,
                Some(setup("AAAA-AAAA")),
            )
            .await;
            assert_eq!(a.status, StatusCode::UNAUTHORIZED);
        }
        let code = shown_code(&s.auth.setup_code);
        let limited = call(&app, "POST", "/api/auth/setup", None, Some(setup(&code))).await;
        assert_eq!(
            (limited.status, limited.code()),
            (StatusCode::TOO_MANY_REQUESTS, "rate_limited")
        );
    }

    /// With AUTH_DISABLED, every request is the first admin's, before setup too.
    #[tokio::test]
    async fn with_auth_disabled_everything_is_the_first_admins() {
        let (s, app) = server(Config::off());
        let status = call(&app, "GET", "/api/auth", None, None).await.body;
        assert_eq!(status["disabled"], true);
        assert_eq!(status["user"]["id"], "1");
        let at = json!({ "blockId": "x", "ms": 0, "mode": "read", "updatedAt": 1 });
        call(&app, "PUT", "/api/books/1/position", None, Some(at)).await;
        let p = db::position(&s.db(), FIRST_ADMIN, db::BookId(1)).unwrap();
        assert_eq!(p.unwrap().unwrap().block_id, "x");
        // The setup page isn't offered, and its code isn't accepted.
        let code = shown_code(&s.auth.setup_code);
        let setup = json!({ "code": code, "username": "ada", "password": "correct horse" });
        let a = call(&app, "POST", "/api/auth/setup", None, Some(setup)).await;
        assert_eq!(a.status, StatusCode::UNAUTHORIZED);
    }

    /// The recovery command works beside a running server: an account without a local
    /// password (OIDC only) gets one, becomes admin with `--admin`, and is signed out.
    #[test]
    fn reset_password_runs_beside_the_server() {
        let path = std::env::temp_dir().join(format!("earmark-reset-{}.db", std::process::id()));
        let server = db::open(&path).unwrap();
        let bob = db::test_user(&server, "bob");
        db::create_session(&server, "h", bob, None, now(), 3600).unwrap();
        let args = |a: &[&str]| a.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let unknown = reset_password(&path, &args(&["nobody"])).unwrap_err();
        assert!(
            format!("{unknown:#}").contains("the users are: bob"),
            "{unknown:#}"
        );
        reset_password(&path, &args(&["bob", "--admin"])).unwrap();
        let account = db::account(&server, "BOB").unwrap().unwrap();
        assert_eq!(account.user.role, Role::Admin);
        assert!(account.hash.is_some());
        assert_eq!(db::session_user(&server, "h", now(), 3600).unwrap(), None);
        assert!(reset_password(&path, &args(&["bob", "extra"])).is_err());
        drop(server);
        for ext in ["", "-wal", "-shm"] {
            std::fs::remove_file(format!("{}{ext}", path.display())).ok();
        }
    }

    /// Broken auth config stops the server at start, naming the variable.
    #[test]
    fn broken_config_is_refused_naming_the_variable() {
        let file = std::env::temp_dir().join(format!("earmark-secret-{}", std::process::id()));
        std::fs::write(&file, "from a file\n").unwrap();
        let err = |vars: &[(&str, &str)]| {
            // SAFETY: nextest runs each test in its own process, and no other thread runs.
            unsafe {
                for v in [
                    "ADMIN_USERNAME",
                    "ADMIN_PASSWORD",
                    "ADMIN_PASSWORD_FILE",
                    "PUBLIC_URL",
                    "TRUSTED_PROXIES",
                ] {
                    std::env::remove_var(v);
                }
                for (k, v) in vars {
                    std::env::set_var(k, v);
                }
            }
            Config::from_env().err().map(|e| format!("{e:#}"))
        };
        let path = file.to_str().unwrap();
        let both = err(&[
            ("ADMIN_USERNAME", "ada"),
            ("ADMIN_PASSWORD", "x"),
            ("ADMIN_PASSWORD_FILE", path),
        ]);
        assert!(
            both.unwrap()
                .contains("ADMIN_PASSWORD and ADMIN_PASSWORD_FILE")
        );
        let missing = err(&[
            ("ADMIN_USERNAME", "ada"),
            ("ADMIN_PASSWORD_FILE", "/no/such/file"),
        ]);
        assert!(missing.unwrap().contains("ADMIN_PASSWORD_FILE"));
        let short = err(&[("ADMIN_USERNAME", "ada"), ("ADMIN_PASSWORD", "short")]);
        assert!(short.unwrap().contains("ADMIN_PASSWORD must be at least 8"));
        let alone = err(&[("ADMIN_USERNAME", "ada")]);
        assert!(alone.unwrap().contains("ADMIN_PASSWORD"));
        let url = err(&[("PUBLIC_URL", "earmark.example.com")]);
        assert!(url.unwrap().contains("PUBLIC_URL"));
        let proxies = err(&[("TRUSTED_PROXIES", "10.0.0.1, proxy")]);
        assert!(proxies.unwrap().contains("TRUSTED_PROXIES: \"proxy\""));
        assert_eq!(err(&[("TRUSTED_PROXIES", "10.0.0.1, 172.16.0.0/12")]), None);
        assert_eq!(
            err(&[("ADMIN_USERNAME", "ada"), ("ADMIN_PASSWORD_FILE", path)]),
            None
        );
        assert_eq!(
            Config::from_env().unwrap().admin,
            Some(("ada".into(), "from a file".into()))
        );
        std::fs::remove_file(file).ok();
    }
}
