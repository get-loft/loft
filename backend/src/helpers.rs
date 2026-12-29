//! Helper Macs (ADR 0014): other Macs of the user that run heavy jobs for this Loft.
//!
//! The user pastes one line in the other Mac's Terminal, `curl -fsSL <Loft's https address>/helper/install | sh`
//! (helpers/install.sh). It checks that Mac, then asks to be approved (`POST /helper/ask`): the answer stays open, one
//! line for each thing that Mac must know, with a short code first. Settings › Heavy jobs and Needs you show the same
//! code. Allow sends that Mac its own random key on that open answer, of which Loft keeps only the hash, and only then
//! does the script install anything: this same program, got with the key, as a background service of its user.
//!
//! There it runs in helper mode, `loft helper <folder>` ([`cli`]): no agents, no page, no port. It only calls the Loft
//! in charge (`POST /helper/hello`) every few seconds, so a dropped connection is a call that fails and the next one
//! that doesn't. [`routes`] puts the key check on every route but the script and the one that asks.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Extension, Form, Path as UrlPath, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::api::{ApiError, ApiResult, bad, not_found};
use crate::db::{HelperMac, now};
use crate::state::{AppState, Event};
use crate::updater::BUILT_FROM;

/// The argument that makes this binary run in helper mode.
pub const ARG: &str = "helper";
/// The type of the Needs you item of a Mac that asks, and what its id starts with.
pub const ITEM: &str = "helper_mac";
/// The address Helper Macs use in place of Loft's Tailscale https one: for tests, which have no Tailscale.
const URL_VAR: &str = "LOFT_HELPER_URL";

/// How long a code can be allowed. The web counts it down too (`CODE_SECONDS` in heavyJobs.ts).
const CODE_LASTS: Duration = Duration::from_secs(120);
/// How many Macs may wait for an answer at once, and ask in [`WINDOW`].
const WAITING: usize = 3;
const ASKS: usize = 10;
/// Also how long a request that ended stays listed, so an open dialog learns how.
const WINDOW: Duration = Duration::from_secs(10 * 60);

/// How often a Helper Mac calls, and how long after a call it counts as online.
const EVERY: Duration = Duration::from_secs(10);
const ONLINE: Duration = Duration::from_secs(30);
/// How long a Mac just allowed counts as online before its first call: it downloads the program first.
const INSTALLS: Duration = Duration::from_secs(120);
/// How often `last_seen_at` is saved while a Mac is online: it matters only if Loft stops before that Mac does.
const SAVED: Duration = Duration::from_secs(10 * 60);

/// A Mac that asked to be a Helper Mac.
struct Ask {
    id: String,
    name: String,
    code: String,
    /// The Helper Mac it already is: the line was pasted there again.
    was: Option<String>,
    asked: Instant,
    asked_at: String,
    /// `waiting`, then `allowed`, `denied`, `expired`, or `left` (its Terminal stopped waiting).
    state: &'static str,
    /// Its open answer, until it ends.
    tell: Option<UnboundedSender<String>>,
}

/// A Helper Mac that is online.
struct Seen {
    until: Instant,
    at: String,
    saved: Instant,
    version: String,
}

#[derive(Default)]
struct Inner {
    asks: Vec<Ask>,
    online: HashMap<String, Seen>,
}

/// The Macs that ask, and the Helper Macs online.
pub struct Helpers {
    inner: Mutex<Inner>,
    /// [`CODE_LASTS`]; tests shorten it.
    lasts: Duration,
}

impl Default for Helpers {
    fn default() -> Self {
        Helpers { inner: Default::default(), lasts: CODE_LASTS }
    }
}

impl Helpers {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn hash(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// 244 random bits, from the system's generator.
fn random_key() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Six random digits, as both sides show them: `482 913`.
fn random_code() -> String {
    let n = uuid::Uuid::new_v4().as_u128() as u64 % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// A Mac's name as it says it, on one line and short: it is shown beside Allow.
fn clean_name(name: &str) -> String {
    let plain = |c: &char| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let name: String = name.chars().filter(plain).take(60).collect();
    if name.trim().is_empty() { "A Mac".into() } else { name.trim().into() }
}

// ---- what a Helper Mac calls ----------------------------------------------

/// Everything under `/helper`: the script, the route that asks, and the ones that need a key.
pub fn routes(state: &AppState) -> Router<AppState> {
    let keyed = Router::new().route("/program", get(program_route)).route("/hello", post(hello_route)).route_layer(from_fn_with_state(state.clone(), need_key));
    Router::new()
        .route("/install", get(install_route))
        .route("/ask", post(ask_route))
        .merge(keyed)
        .layer(from_fn(crate::guard::same_origin_writes))
        .layer(from_fn(crate::guard::local_host))
}

/// The Helper Mac whose key the request carries.
fn caller(state: &AppState, headers: &HeaderMap) -> Result<Option<HelperMac>, ApiError> {
    let key = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::trim).filter(|k| !k.is_empty());
    Ok(match key {
        Some(key) => state.db.helper_mac_with(&hash(key))?,
        None => None,
    })
}

async fn need_key(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    match caller(&state, req.headers()) {
        Ok(Some(mac)) => {
            req.extensions_mut().insert(mac);
            next.run(req).await
        }
        Ok(None) => (StatusCode::UNAUTHORIZED, "This needs the key of a Helper Mac of this Loft.\n").into_response(),
        Err(e) => e.into_response(),
    }
}

/// Where Helper Macs reach this Loft, as last checked.
fn address() -> Option<String> {
    std::env::var(URL_VAR).ok().filter(|u| !u.is_empty()).or_else(crate::tailnet::https_url)
}

/// `GET /helper/install`: the script the line runs.
async fn install_route() -> Response {
    ([("content-type", "text/x-shellscript; charset=utf-8"), ("cache-control", "no-store")], script(address())).into_response()
}

fn script(address: Option<String>) -> String {
    match address {
        Some(url) => {
            let arch = if std::env::consts::ARCH == "aarch64" { "arm64" } else { std::env::consts::ARCH };
            include_str!("helpers/install.sh").replace("@URL@", &url).replace("@ARCH@", arch)
        }
        None => "echo \"This Loft has no Tailscale https address, which a Helper Mac needs. Turn it on in Settings > Other devices. Nothing was installed.\" >&2\nexit 1\n".into(),
    }
}

#[derive(Deserialize)]
struct Asking {
    name: String,
}

/// An open answer to a Mac that asks: dropped with its connection, so a request nobody waits for ends.
struct Seat {
    state: AppState,
    id: String,
}

impl Drop for Seat {
    fn drop(&mut self) {
        end(&self.state, &self.id, "left", String::new());
    }
}

/// `POST /helper/ask`, a form with the Mac's `name`: the one route a Mac with no key calls. The answer stays open, a
/// line at a time: `code <code>`, then `key <key>` or `refused <why>`.
async fn ask_route(State(state): State<AppState>, headers: HeaderMap, Form(asking): Form<Asking>) -> Result<Response, ApiError> {
    use futures::StreamExt;
    let was = caller(&state, &headers)?.map(|m| m.id);
    let (tell, told) = unbounded_channel();
    let id = uuid::Uuid::new_v4().to_string();
    {
        let mut h = state.helpers.lock();
        h.asks.retain(|a| a.asked.elapsed() < WINDOW);
        let waiting: Vec<&str> = h.asks.iter().filter(|a| a.state == "waiting").map(|a| a.code.as_str()).collect();
        if h.asks.len() >= ASKS || waiting.len() >= WAITING {
            return Ok((StatusCode::TOO_MANY_REQUESTS, "refused Too many Macs asked in the last minutes. Try again in 10 minutes.\n").into_response());
        }
        // Two that wait never show the same code.
        let code = std::iter::repeat_with(random_code).find(|c| !waiting.contains(&c.as_str())).unwrap_or_default();
        let _ = tell.send(format!("code {code}\n"));
        h.asks.push(Ask { id: id.clone(), name: clean_name(&asking.name), code, was, asked: Instant::now(), asked_at: now(), state: "waiting", tell: Some(tell) });
    }
    let seat = Seat { state: state.clone(), id: id.clone() };
    changed(&state);
    tokio::spawn(async move {
        tokio::time::sleep(state.helpers.lasts).await;
        end(&state, &id, "expired", "refused The code expired before it was allowed. Paste the line again for a new one.\n".into());
    });
    let lines = tokio_stream::wrappers::UnboundedReceiverStream::new(told).map(move |l| {
        let _ = &seat;
        Ok::<_, std::convert::Infallible>(l)
    });
    Ok(([("content-type", "text/plain; charset=utf-8")], axum::body::Body::from_stream(lines)).into_response())
}

/// Ends the request `id` if it still waits, telling its Mac `line`. False when it had ended.
fn end(state: &AppState, id: &str, how: &'static str, line: String) -> bool {
    {
        let mut h = state.helpers.lock();
        let Some(a) = h.asks.iter_mut().find(|a| a.id == id && a.state == "waiting") else { return false };
        a.state = how;
        if let Some(tell) = a.tell.take() {
            let _ = tell.send(line);
        }
    }
    changed(state);
    true
}

/// Clients read the Macs and Needs you again.
fn changed(state: &AppState) {
    state.emit(Event::HeavyJobs);
    crate::needs_you::changed(state);
}

/// `GET /helper/program`: the program this Loft runs, for a Helper Mac.
async fn program_route(req: Request) -> Result<Response, ApiError> {
    let exe = std::env::current_exe().map_err(anyhow::Error::from)?;
    let served = tower_http::services::ServeFile::new(exe).try_call(req).await.map_err(anyhow::Error::from)?;
    Ok(served.into_response())
}

#[derive(Deserialize)]
struct Hello {
    /// The commit its program was built from.
    version: String,
}

/// `POST /helper/hello {version}`: a Helper Mac is there. Answers with this Loft's own version.
async fn hello_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, Json(hello): Json<Hello>) -> ApiResult<Value> {
    let (news, save) = {
        let mut h = state.helpers.lock();
        let before = h.online.get(&mac.id);
        let news = before.is_none_or(|s| s.version != hello.version);
        let saved = before.map(|s| s.saved).filter(|s| !news && s.elapsed() < SAVED);
        h.online.insert(mac.id.clone(), Seen { until: Instant::now() + ONLINE, at: now(), saved: saved.unwrap_or_else(Instant::now), version: hello.version });
        (news, saved.is_none())
    };
    if save {
        state.db.helper_mac_seen(&mac.id, &now())?;
    }
    if news {
        state.emit(Event::HeavyJobs);
    }
    Ok(Json(json!({ "version": BUILT_FROM })))
}

/// Takes the Helper Macs that stopped calling off the online ones.
pub async fn watcher(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tick.tick().await;
        look(&state, Instant::now());
    }
}

fn look(state: &AppState, now: Instant) {
    let gone: Vec<(String, Seen)> = state.helpers.lock().online.extract_if(|_, s| s.until <= now).collect();
    for (id, s) in &gone {
        if let Err(e) = state.db.helper_mac_seen(id, &s.at) {
            tracing::warn!("Helper Mac {id}: not saved: {e}");
        }
    }
    if !gone.is_empty() {
        state.emit(Event::HeavyJobs);
    }
}

// ---- what the user's apps call --------------------------------------------

/// The Macs that wait for an answer, oldest first, for Needs you: id, name, code and since when.
pub fn waiting(state: &AppState) -> Vec<(String, String, String, String)> {
    state.helpers.lock().asks.iter().filter(|a| a.state == "waiting").map(|a| (a.id.clone(), a.name.clone(), a.code.clone(), a.asked_at.clone())).collect()
}

/// For `GET /api/heavy-jobs`: the Helper Macs (`state` is `online`, `offline` or `updating`: another version than this
/// Loft's), and the Macs that asked in the last minutes, oldest first, with their code while they wait.
pub fn lists(state: &AppState) -> anyhow::Result<(Vec<Value>, Vec<Value>)> {
    let macs = state.db.helper_macs()?;
    let h = state.helpers.lock();
    let macs = macs
        .iter()
        .map(|m| {
            let seen = h.online.get(&m.id);
            let is = seen.map_or("offline", |s| if s.version == BUILT_FROM { "online" } else { "updating" });
            // No heavy job goes to a Helper Mac yet (#1345).
            json!({ "id": m.id, "name": m.name, "state": is, "at_once": m.at_once, "running": 0, "last_seen_at": seen.map_or(&m.last_seen_at, |s| &s.at) })
        })
        .collect();
    let asks = h
        .asks
        .iter()
        .filter(|a| a.asked.elapsed() < WINDOW)
        .map(|a| {
            let waits = a.state == "waiting";
            json!({ "id": a.id, "name": a.name, "state": a.state, "code": waits.then_some(&a.code), "expires_in": waits.then(|| state.helpers.lasts.saturating_sub(a.asked.elapsed()).as_secs()) })
        })
        .collect();
    Ok((macs, asks))
}

/// `GET /api/helper-macs/line`: `{line}` to paste on another Mac, null when Loft has no Tailscale https address. Asks
/// Tailscale now.
pub async fn line_route(State(state): State<AppState>) -> Json<Value> {
    let port = state.cfg.port;
    let _ = tokio::task::spawn_blocking(move || crate::tailnet::check_https(port)).await;
    Json(json!({ "line": address().map(|url| format!("curl -fsSL {url}/helper/install | sh")) }))
}

#[derive(Deserialize)]
pub struct Answer {
    allow: bool,
}

/// `POST /api/helper-macs/asks/{id} {allow}`: the user allows or denies a Mac that asks. 409 once it no longer waits.
pub async fn answer_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>, Json(answer): Json<Answer>) -> ApiResult<Value> {
    let over = || ApiError(StatusCode::CONFLICT, "This Mac no longer waits for an answer. Paste the line there again for a new code.".into());
    if !answer.allow {
        return if end(&state, &id, "denied", "refused Loft's user didn't allow this Mac.\n".into()) { Ok(Json(json!({ "ok": true }))) } else { Err(over()) };
    }
    {
        // Locked until the key is sent, so the request can't expire or be denied halfway.
        let mut h = state.helpers.lock();
        let a = h.asks.iter_mut().find(|a| a.id == id && a.state == "waiting").ok_or_else(over)?;
        let key = random_key();
        let mac = a.was.clone().unwrap_or_else(|| id.clone());
        state.db.save_helper_mac(&mac, &a.name, &hash(&key), &now())?;
        a.state = "allowed";
        if let Some(tell) = a.tell.take() {
            let _ = tell.send(format!("key {key}\n"));
        }
        h.online.insert(mac, Seen { until: Instant::now() + INSTALLS, at: now(), saved: Instant::now(), version: BUILT_FROM.into() });
    }
    changed(&state);
    Ok(Json(json!({ "ok": true })))
}

/// `PUT /api/helper-macs/{id} {at_once}`: how many heavy jobs that Helper Mac runs at once.
pub async fn put_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>, Json(body): Json<Value>) -> ApiResult<Value> {
    if let Some(why) = crate::settings::heavy_jobs_refused(&body["at_once"]) {
        return Err(bad(why));
    }
    if !state.db.set_helper_mac_at_once(&id, body["at_once"].as_u64().unwrap_or(1) as u32)? {
        return Err(not_found());
    }
    state.emit(Event::HeavyJobs);
    Ok(Json(json!({ "ok": true })))
}

// ---- the Helper Mac's side: `loft helper <folder>` -------------------------

/// Runs in helper mode: `folder` holds the Loft in charge's `url` and this Mac's `key`, as the script left them.
pub fn cli() -> ! {
    let Some(folder) = std::env::args_os().nth(2) else {
        eprintln!("usage: loft {ARG} <folder>");
        std::process::exit(2);
    };
    let read = |name: &str| {
        let file = Path::new(&folder).join(name);
        std::fs::read_to_string(&file).map(|t| t.trim().to_string()).unwrap_or_else(|e| {
            eprintln!("{}: {e}", file.display());
            std::process::exit(1);
        })
    };
    let (url, key) = (read("url"), read("key"));
    match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt.block_on(call(&url, &key)),
        Err(e) => {
            eprintln!("loft {ARG}: {e}");
            std::process::exit(1);
        }
    }
}

/// Calls the Loft in charge for as long as it runs. What it says goes to its log, once until it changes.
async fn call(url: &str, key: &str) -> ! {
    let http = reqwest::Client::new();
    let mut said = String::new();
    loop {
        let sent = http.post(format!("{url}/helper/hello")).bearer_auth(key).timeout(EVERY).json(&json!({ "version": BUILT_FROM })).send().await;
        let say = match sent {
            Ok(r) if r.status().is_success() => format!("connected to {url}"),
            Ok(r) if r.status() == StatusCode::UNAUTHORIZED => format!("{url} doesn't know this Mac's key"),
            Ok(r) => format!("{url} answered {}", r.status()),
            Err(e) if e.is_timeout() => format!("{url} doesn't answer"),
            Err(_) => format!("can't reach {url}"),
        };
        if say != said {
            println!("{} {say}", now());
            said = say;
        }
        tokio::time::sleep(EVERY).await;
    }
}

#[cfg(test)]
mod tests;
