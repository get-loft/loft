//! Helper Macs (ADR 0014): other Macs of the user that run heavy jobs for this Loft.
//!
//! The user pastes one line in the other Mac's Terminal, `curl -fsSL <Loft's https address>/helper/install | sh`
//! (helpers/install.sh). It checks that Mac, then asks to be approved (`POST /helper/ask`): the answer stays open, one
//! line for each thing that Mac must know, with a short code first. Settings › Heavy jobs and Needs you show the same
//! code. Allow sends that Mac its own random key on that open answer, of which Loft keeps only the hash, and only then
//! does the script install anything: this same program, got with the key, as a background service of its user.
//!
//! There it runs in helper mode, `loft helper <folder>` ([`cli`], heavy/helper.rs): no agents, no page, no port. It only
//! calls the Loft in charge (`POST /helper/hello`), one call after the other, so a dropped connection is a call that
//! fails and the next one that doesn't. Loft holds each call a few seconds, and answers at once when there is a heavy job
//! for that Mac or one to stop (heavy/remote.rs). [`routes`] puts the key check on every route but the script and the one that asks.
//!
//! A Linux computer joins and works the same way, and gets a program built for it (helpers/linux.rs). Names here say Mac for
//! both; `system` tells them apart. It gets only jobs that ask for it by name, or that may run on any computer (heavy.rs `fits`).
//!
//! A Windows PC does too, with a Linux of Loft's own in WSL: `irm <address>/helper/windows | iex` in PowerShell sets it up
//! (helpers/install.ps1), runs the script above in it, and has Windows start it when the user logs in.
//!
//! Loft may rent a Linux computer too, which reaches only the routes that need a key (helpers/rent.rs).
//!
//! A Helper Mac of another version than this Loft's gets no job. Once it has none, Loft's answer names the version it is to
//! `update` to, and it gets that program from here, checks it, and restarts into it (heavy/helper.rs). An older helper
//! must always find its way: keep `/helper/hello` and `/helper/program` readable to it.
//!
//! A paused one gets no more jobs until the user resumes it. A removed one's key opens nothing from then on: each call with
//! it is answered 410, at which that Mac deletes all that Loft put there, now or when it next calls. [`REMOVE_LINE`] does
//! the same from its Terminal.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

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

pub mod card;
mod linux;
pub mod rent;
pub use linux::{MAC, sweep};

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

/// How long Loft holds a Helper Mac's call when it has nothing to say, and how long after a call it counts as online.
pub const EVERY: Duration = Duration::from_secs(10);
const ONLINE: Duration = Duration::from_secs(30);
/// How long a Mac just allowed counts as online before its first call: it downloads the program first.
const INSTALLS: Duration = Duration::from_secs(120);
/// How often `last_seen_at` is saved while a Mac is online: it matters only if Loft stops before that Mac does.
const SAVED: Duration = Duration::from_secs(10 * 60);
/// How long after an update of a Helper Mac failed it is told to try again.
const RETRY: Duration = Duration::from_secs(5 * 60);
/// The header of the program's SHA-256.
pub const CHECKSUM: &str = "x-loft-sha256";
/// `loft helper --version` says the commit it was built from.
pub const VERSION: &str = "--version";
/// `loft helper remove` deletes the helper from the Mac it runs on, and the line that does, where the script put the program.
pub const REMOVE: &str = "remove";
pub const REMOVE_LINE: &str = "~/.local/share/loft-helper/loft helper remove";

/// A Mac that asked to be a Helper Mac.
struct Ask {
    id: String,
    name: String,
    /// `mac`, `linux` or `windows`.
    system: &'static str,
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
    /// It called: one just allowed only downloads the program.
    called: bool,
    /// Why its last update failed, and when it said so.
    failed: Option<(String, Instant)>,
}

struct Inner {
    asks: Vec<Ask>,
    online: HashMap<String, Seen>,
    /// Whether the graphics card of each can draw, as it last said: also of one that is offline now.
    cards: HashMap<String, bool>,
    /// The version Helper Macs are to have and the program that is it: [`BUILT_FROM`] and the one that runs. Tests give
    /// others, as an update of Loft does, and shorten [`RETRY`].
    version: String,
    program: PathBuf,
    retry: Duration,
    /// The build of the program for Linux.
    linux: linux::Build,
}

/// The Macs that ask, and the Helper Macs online.
pub struct Helpers {
    inner: Mutex<Inner>,
    /// [`CODE_LASTS`]; tests shorten it.
    lasts: Duration,
    started: SystemTime,
    /// Whether this Mac's graphics card can draw, once asked. Tests say it.
    pub card: std::sync::OnceLock<bool>,
}

impl Default for Helpers {
    fn default() -> Self {
        let inner = Inner { asks: vec![], online: HashMap::new(), cards: HashMap::new(), version: BUILT_FROM.into(), program: std::env::current_exe().unwrap_or_default(), retry: RETRY, linux: Default::default() };
        Helpers { inner: Mutex::new(inner), lasts: CODE_LASTS, started: SystemTime::now(), card: Default::default() }
    }
}

impl Inner {
    /// Helper Mac `id` was removed.
    fn forget(&mut self, id: &str) {
        self.online.remove(id);
        self.cards.remove(id);
    }
}

impl Helpers {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn hash(key: &str) -> String {
    sha256(key.as_bytes())
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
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

/// What another Mac says, on one line and `most` characters long.
fn one_line(text: &str, most: usize) -> String {
    let plain = |c: &char| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    text.chars().filter(plain).take(most).collect::<String>().trim().into()
}

/// A computer's name as it says it: it is shown beside Allow.
fn clean_name(name: &str) -> String {
    let name = one_line(name, 60);
    if name.is_empty() { "A computer".into() } else { name }
}

// ---- what a Helper Mac calls ----------------------------------------------

/// Whether this Loft has helpers: only one on a Mac, not hosted, or a test Loft (`LOFT_HELPER_URL`).
pub fn on() -> bool {
    (crate::api::ON_MAC || cfg!(test) || std::env::var_os(URL_VAR).is_some()) && !crate::hosted::on()
}

/// Everything under `/helper`: the script, the route that asks, and the ones that need a key.
pub fn routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/install", get(install_route))
        .route("/windows", get(windows_route))
        .route("/ask", post(ask_route))
        .merge(keyed(state))
        .layer(from_fn(crate::guard::same_origin_writes))
        .layer(from_fn(crate::guard::local_host))
}

/// The routes a helper calls once it has a key: all that a rented computer reaches (helpers/rent.rs).
fn keyed(state: &AppState) -> Router<AppState> {
    Router::new().route("/program", get(program_route)).route("/hello", post(hello_route)).merge(crate::heavy::remote::routes()).route_layer(from_fn_with_state(state.clone(), need_key))
}

/// The hash of the key the request carries.
fn key_hash(headers: &HeaderMap) -> Option<String> {
    headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).map(str::trim).filter(|k| !k.is_empty()).map(hash)
}

/// The Helper Mac whose key the request carries.
fn caller(state: &AppState, headers: &HeaderMap) -> Result<Option<HelperMac>, ApiError> {
    Ok(match key_hash(headers) {
        Some(hash) => state.db.helper_mac_with(&hash)?,
        None => None,
    })
}

async fn need_key(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    match caller(&state, req.headers()) {
        Ok(Some(mac)) => {
            req.extensions_mut().insert(mac);
            next.run(req).await
        }
        Ok(None) if key_hash(req.headers()).is_some_and(|h| state.db.helper_mac_removed(&h).unwrap_or(false)) => (StatusCode::GONE, "This computer was removed from this Loft.\n").into_response(),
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

/// `GET /helper/windows`: the script the line for a Windows PC runs. As text, which PowerShell's `irm` gives as one string.
async fn windows_route() -> Response {
    ([("content-type", "text/plain; charset=utf-8"), ("cache-control", "no-store")], windows_script(address())).into_response()
}

fn windows_script(address: Option<String>) -> String {
    match address {
        Some(url) => include_str!("helpers/install.ps1").replace('\r', "").replace("@URL@", &url),
        None => "Write-Host 'This Loft has no Tailscale https address, which a helper computer needs. Turn it on in Settings > Other devices. Nothing was installed.' -ForegroundColor Red\n".into(),
    }
}

#[derive(Deserialize)]
struct Asking {
    name: String,
    /// What it is: `linux`, `windows`, or a Mac.
    #[serde(default)]
    system: String,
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

/// `POST /helper/ask`, a form with the Mac's `name` and its `system`: the one route a Mac with no key calls. The answer stays open, a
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
            return Ok((StatusCode::TOO_MANY_REQUESTS, "refused Too many computers asked in the last minutes. Try again in 10 minutes.\n").into_response());
        }
        // Two that wait never show the same code.
        let code = std::iter::repeat_with(random_code).find(|c| !waiting.contains(&c.as_str())).unwrap_or_default();
        let _ = tell.send(format!("code {code}\n"));
        h.asks.push(Ask { id: id.clone(), name: clean_name(&asking.name), system: linux::system(&asking.system), code, was, asked: Instant::now(), asked_at: now(), state: "waiting", tell: Some(tell) });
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

/// `GET /helper/program`: the program this Loft runs, for a Helper Mac, with its [`CHECKSUM`]. Read whole, so the two are of
/// the same bytes whatever happens to the file meanwhile. 503 while the one for Linux is being built: to be asked again.
async fn program_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>) -> Result<Response, ApiError> {
    let exe = match linux::program(&state, &mac.system) {
        Ok(exe) => exe,
        Err(linux::Not::Yet) => {
            // One just allowed is still there while it waits.
            if let Some(s) = state.helpers.lock().online.get_mut(&mac.id).filter(|s| !s.called) {
                s.until = Instant::now() + INSTALLS;
            }
            return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "Loft is still building its helper for Linux.".into()));
        }
        Err(linux::Not::Failed(why)) => return Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, format!("Loft couldn't build its helper for Linux: {why}"))),
    };
    let read = tokio::task::spawn_blocking(move || std::fs::read(exe).map(|program| (sha256(&program), program)));
    let (sum, program) = read.await.map_err(anyhow::Error::from)?.map_err(anyhow::Error::from)?;
    Ok(([("content-type", "application/octet-stream"), (CHECKSUM, sum.as_str())], program).into_response())
}

#[derive(Deserialize)]
struct Hello {
    /// The commit its program was built from.
    version: String,
    /// The heavy jobs it has.
    #[serde(default)]
    jobs: Vec<String>,
    /// Whether to hold the answer until there is something to say, [`EVERY`] at most.
    #[serde(default)]
    wait: bool,
    /// Why the update it was told to make failed, once.
    #[serde(default)]
    failed: Option<String>,
    /// The agents it has a workspace of.
    #[serde(default)]
    agents: Vec<String>,
    /// Whether its graphics card can draw (card.rs).
    #[serde(default)]
    gpu: bool,
}

/// `POST /helper/hello {version, jobs, wait, failed, agents, gpu}`: a Helper Mac is there. Answers with the ids of the heavy jobs it
/// is to `start` and to `stop`, the version it is to `update` to, null when it isn't to, and those of its agents that are
/// `gone`: deleted here, so their workspaces there go too.
async fn hello_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, Json(hello): Json<Hello>) -> ApiResult<Value> {
    let (news, save) = {
        let mut h = state.helpers.lock();
        let card = h.cards.insert(mac.id.clone(), hello.gpu);
        let before = h.online.get(&mac.id);
        let news = card != Some(hello.gpu) || hello.failed.is_some() || before.is_none_or(|s| s.version != hello.version || !s.called);
        let saved = before.map(|s| s.saved).filter(|s| !news && s.elapsed() < SAVED);
        let failed = match &hello.failed {
            Some(why) => Some((one_line(why, 300), Instant::now())),
            None => before.and_then(|s| s.failed.clone()),
        };
        h.online.insert(mac.id.clone(), Seen { until: Instant::now() + ONLINE, at: now(), saved: saved.unwrap_or_else(Instant::now), version: hello.version, called: true, failed });
        (news, saved.is_none())
    };
    if save {
        state.db.helper_mac_seen(&mac.id, &now())?;
    }
    if news {
        crate::heavy::admit(&state);
    }
    let (start, stop) = crate::heavy::remote::orders(&state, &mac, &hello.jobs, hello.wait).await;
    let update = if hello.jobs.is_empty() && start.is_empty() && stop.is_empty() { update_to(&state, &mac) } else { None };
    // Only one Loft surely doesn't have: not when it can't be read.
    let gone: Vec<&String> = hello.agents.iter().filter(|a| matches!(state.db.get_agent(a), Ok(None))).collect();
    Ok(Json(json!({ "start": start, "stop": stop, "update": update, "gone": gone })))
}

/// The version Helper Mac `id` is to update to now: it has another one, and its last try didn't just fail. None while this
/// Loft is about to restart into a newer build, which its program's file may already hold, and while the one for Linux is
/// being built.
fn update_to(state: &AppState, mac: &HelperMac) -> Option<String> {
    let version = {
        let h = state.helpers.lock();
        let s = h.online.get(&mac.id)?;
        let due = s.version != h.version && s.failed.as_ref().is_none_or(|(_, at)| at.elapsed() >= h.retry);
        (due && !crate::updater::newer_build_on_disk(state.helpers.started)).then(|| h.version.clone())?
    };
    linux::program(state, &mac.system).is_ok().then_some(version)
}

/// The Helper Macs, each with what it last said of its graphics card.
pub fn all(state: &AppState) -> anyhow::Result<Vec<HelperMac>> {
    let mut macs = state.db.helper_macs()?;
    let h = state.helpers.lock();
    macs.iter_mut().for_each(|m| m.gpu = h.cards.get(&m.id).copied());
    Ok(macs)
}

/// Whether this Mac's graphics card can draw. The first time it is tested, which may take a while.
pub fn draws_here(state: &AppState) -> bool {
    *state.helpers.card.get_or_init(card::draws)
}

/// The Helper Macs that can take heavy jobs now: online, with this Loft's version, and not paused.
pub fn ready(state: &AppState) -> Vec<HelperMac> {
    let mut macs = all(state).unwrap_or_default();
    let h = state.helpers.lock();
    macs.retain(|m| !m.paused && h.online.get(&m.id).is_some_and(|s| s.called && s.version == h.version));
    macs
}

/// Takes the Helper Macs that stopped calling off the online ones, and gives up those gone for too long.
pub async fn watcher(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tick.tick().await;
        look(&state, Instant::now());
    }
}

fn save_last_call(state: &AppState, id: &str, seen: &Seen) {
    if seen.called && let Err(e) = state.db.helper_mac_seen(id, &seen.at) {
        tracing::warn!("Helper Mac {id}: not saved: {e}");
    }
}

fn look(state: &AppState, now: Instant) {
    let gone: Vec<(String, Seen)> = state.helpers.lock().online.extract_if(|_, s| s.until <= now).collect();
    for (id, s) in &gone {
        save_last_call(state, id, s);
    }
    if !gone.is_empty() {
        crate::heavy::remote::lost(state, &gone.into_iter().map(|(id, _)| id).collect::<Vec<_>>(), now);
        crate::heavy::admit(state);
    }
    crate::heavy::remote::give_up(state, now);
}

// ---- what the user's apps call --------------------------------------------

/// A computer that waits for an answer, for Needs you.
pub struct Waiting {
    pub id: String,
    /// What it asks, and what to compare its `code` with: both say its kind.
    pub title: String,
    pub reason: &'static str,
    pub code: String,
    pub at: String,
}

/// The computers that wait for an answer, oldest first.
pub fn waiting(state: &AppState) -> Vec<Waiting> {
    let asks = |a: &Ask| match a.system {
        MAC => (format!("{} asks to be a Helper Mac", a.name), "Allow only if the Terminal on that Mac shows this code. Heavy jobs run there as you, with your full access on that Mac."),
        linux::WINDOWS => (
            format!("{} (Windows) asks to be a helper computer", a.name),
            "Allow only if PowerShell on that Windows PC shows this code. Heavy jobs run there in a Linux of Loft's own, apart from your Windows files.",
        ),
        _ => (
            format!("{} (Linux) asks to be a helper computer", a.name),
            "Allow only if the terminal on that Linux computer shows this code. Heavy jobs run there as you, with your full access on that computer.",
        ),
    };
    let one = |a: &Ask| {
        let (title, reason) = asks(a);
        Waiting { id: a.id.clone(), title, reason, code: a.code.clone(), at: a.asked_at.clone() }
    };
    state.helpers.lock().asks.iter().filter(|a| a.state == "waiting").map(one).collect()
}

/// For `GET /api/heavy-jobs`: the Helper Macs (`system` is `mac`, `linux` or `windows`; `state` is `online`, `offline`, `joining`: allowed, but it hasn't
/// called yet, or `updating`: another version than this Loft's, with why its last update failed; whether it is `paused`; and `last_seen_at`, null when it never called), and the Macs that asked in the last minutes, oldest first, with their code while they wait.
pub fn lists(state: &AppState) -> anyhow::Result<(Vec<Value>, Vec<Value>)> {
    let mut macs = state.db.helper_macs()?;
    // Those are listed on their own (helpers/rent.rs).
    macs.retain(|m| !m.rented());
    let running: Vec<usize> = macs.iter().map(|m| crate::heavy::running_on(state, &m.id)).collect();
    let h = state.helpers.lock();
    let macs = macs
        .iter()
        .zip(running)
        .map(|(m, running)| {
            let seen = h.online.get(&m.id);
            let is = seen.map_or("offline", |s| if !s.called { "joining" } else if s.version == h.version { "online" } else { "updating" });
            let failed = seen.filter(|_| is == "updating").and_then(|s| s.failed.as_ref().or(h.linux.failed.as_ref().filter(|_| m.system != MAC)));
            json!({ "id": m.id, "name": m.name, "system": m.system, "state": is, "paused": m.paused, "at_once": m.at_once, "running": running, "update_error": failed.map(|(why, _)| why), "last_seen_at": seen.filter(|s| s.called).map(|s| &s.at).or(m.last_seen_at.as_ref()) })
        })
        .collect();
    let asks = h
        .asks
        .iter()
        .filter(|a| a.asked.elapsed() < WINDOW)
        .map(|a| {
            let waits = a.state == "waiting";
            json!({ "id": a.id, "name": a.name, "system": a.system, "state": a.state, "code": waits.then_some(&a.code), "expires_in": waits.then(|| state.helpers.lasts.saturating_sub(a.asked.elapsed()).as_secs()) })
        })
        .collect();
    Ok((macs, asks))
}

/// `GET /api/helper-macs/line`: `{line}` to paste on another Mac or a Linux computer, and `{windows}` for a Windows PC, null when Loft has no Tailscale https address. Asks
/// Tailscale now.
pub async fn line_route(State(state): State<AppState>) -> Json<Value> {
    let port = state.cfg.port;
    let _ = tokio::task::spawn_blocking(move || crate::tailnet::check_https(port)).await;
    let url = address();
    let line = url.as_ref().map(|url| format!("curl -fsSL {url}/helper/install | sh"));
    Json(json!({ "line": line, "windows": url.map(|url| format!("irm {url}/helper/windows | iex")) }))
}

#[derive(Deserialize)]
pub struct Answer {
    allow: bool,
}

/// `POST /api/helper-macs/asks/{id} {allow}`: the user allows or denies a Mac that asks. 409 once it no longer waits.
pub async fn answer_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>, Json(answer): Json<Answer>) -> ApiResult<Value> {
    let over = || ApiError(StatusCode::CONFLICT, "This computer no longer waits for an answer. Paste the line there again for a new code.".into());
    if !answer.allow {
        return if end(&state, &id, "denied", "refused Loft's user didn't allow this computer.\n".into()) { Ok(Json(json!({ "ok": true }))) } else { Err(over()) };
    }
    {
        // Locked until the key is sent, so the request can't expire or be denied halfway.
        let mut h = state.helpers.lock();
        let version = h.version.clone();
        let a = h.asks.iter_mut().find(|a| a.id == id && a.state == "waiting").ok_or_else(over)?;
        let key = random_key();
        let mac = a.was.clone().unwrap_or_else(|| id.clone());
        state.db.save_helper_mac(&mac, &a.name, a.system, &hash(&key), &now())?;
        a.state = "allowed";
        if let Some(tell) = a.tell.take() {
            let _ = tell.send(format!("key {key}\n"));
        }
        // The user may have put right why it wasn't built.
        h.linux.failed = None;
        let before = h.online.insert(mac.clone(), Seen { until: Instant::now() + INSTALLS, at: now(), saved: Instant::now(), version, called: false, failed: None });
        if let Some(s) = before {
            save_last_call(&state, &mac, &s);
        }
    }
    changed(&state);
    Ok(Json(json!({ "ok": true })))
}

/// `PUT /api/helper-macs/{id} {at_once} | {paused}`: how many heavy jobs that Helper Mac runs at once, or whether it gets no
/// more until resumed. Those it runs go on.
pub async fn put_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>, Json(body): Json<Value>) -> ApiResult<Value> {
    let there = if let Some(paused) = body.get("paused") {
        state.db.set_helper_mac_paused(&id, paused.as_bool().ok_or_else(|| bad("paused must be true or false"))?)?
    } else {
        if let Some(why) = crate::settings::heavy_jobs_refused(&body["at_once"]) {
            return Err(bad(why));
        }
        state.db.set_helper_mac_at_once(&id, body["at_once"].as_u64().unwrap_or(1) as u32)?
    };
    if !there {
        return Err(not_found());
    }
    crate::heavy::admit(&state);
    Ok(Json(json!({ "ok": true })))
}

/// `DELETE /api/helper-macs/{id}`: it is no Helper Mac from now on. Its key opens nothing any more, its jobs go back to the
/// queue, and it cleans itself up at its next call.
pub async fn remove_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult<Value> {
    let mac = state.db.remove_helper_mac(&id, &now())?.ok_or_else(not_found)?;
    state.helpers.lock().forget(&id);
    linux::sweep(&state);
    // To its end, also when the page that asked is gone.
    tokio::spawn(async move { crate::heavy::remote::removed(&state, &mac, "was removed from Loft").await }).await.map_err(anyhow::Error::from)?;
    Ok(Json(json!({ "ok": true })))
}

// ---- the Helper Mac's side: `loft helper <folder>` -------------------------

/// Runs in helper mode: `folder` holds the Loft in charge's `url` and this Mac's `key`, as the script left them. With
/// [`VERSION`] in its place, only says its version, and with [`REMOVE`] takes the helper off this Mac.
pub fn cli() -> ! {
    let Some(folder) = std::env::args_os().nth(2) else {
        eprintln!("usage: loft {ARG} <folder>");
        std::process::exit(2);
    };
    if folder == VERSION {
        println!("{BUILT_FROM}");
        std::process::exit(0);
    }
    #[cfg(unix)]
    if folder == REMOVE {
        crate::heavy::helper::remove();
    }
    let read = |name: &str| {
        let file = Path::new(&folder).join(name);
        std::fs::read_to_string(&file).map(|t| t.trim().to_string()).unwrap_or_else(|e| {
            eprintln!("{}: {e}", file.display());
            std::process::exit(1);
        })
    };
    let (url, key) = (read("url"), read("key"));
    #[cfg(unix)]
    crate::heavy::helper::run(url, key, Path::new(&folder));
    #[cfg(not(unix))]
    {
        let _ = (url, key);
        eprintln!("loft {ARG}: this needs a Mac or a Linux computer.");
        std::process::exit(1)
    }
}

#[cfg(test)]
pub(crate) mod tests;
