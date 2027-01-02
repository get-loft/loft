//! Loft's side of the heavy jobs that run on a Helper Mac (its own side is helper.rs).
//!
//! The Helper Mac calls, always (ADR 0014). `POST /helper/hello` says which jobs it has, and its answer which to start and
//! to stop ([`orders`]). For each job it then asks what to run ([`job_route`]), the checksums of the files it may have
//! ([`sums_route`]) and the files it lacks ([`files_route`]), and sends the output ([`say_route`]), the results
//! ([`results_route`]) and how it ended ([`end_route`]). What it sends is numbered, so a call it had to make twice counts
//! once.
//!
//! When its calls stop, its jobs go on there and Loft waits ([`lost`]): what it couldn't send comes once it calls again.
//! After [`WAITS`] a job starts again on another Mac, or any computer that [`super::fits`] it ([`give_up`]), and the one there is stopped if that Mac returns. When the
//! user removes a Mac, its jobs do so at once ([`removed`]).
//!
//! Before anything is sent, the Helper Mac looks for the programs the job needs. When one is missing, the job goes to
//! another Mac ([`missing`]).
//!
//! Its key opens only the jobs it was given: the folder each one named, to read, and what it asked to bring back, to write.
//! Results wait in a folder of Loft's until they are all there, and are checked before the first one moves.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Extension, Path as UrlPath, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::files::{self, Entry, Kind, Unpack};
use super::{LIMIT, Live, Want, ended};
use crate::api::{ApiError, ApiResult};
use crate::db::HelperMac;
use crate::state::AppState;

/// How much output may wait for `loft-heavy` to read it: past it the job's own output waits, as in a full pipe.
const UNREAD: usize = 1024 * 1024;

/// How long Loft waits for a Helper Mac that dropped off before its jobs start again elsewhere.
pub const WAITS: Duration = Duration::from_secs(5 * 60);

/// The most a Helper Mac sends in one call.
pub(super) const PIECE: usize = 4 * 1024 * 1024;

/// What passed between Loft and the Helper Mac about one job.
#[derive(Default)]
pub(super) struct Link {
    /// That Mac was told to start it, and said it has it.
    pub(super) sent: bool,
    taken: bool,
    /// Since when that Mac is lost.
    pub(super) lost: Option<Instant>,
    /// It ended, and Loft is taking that in: it isn't started again any more.
    done: bool,
    /// Its Mac was removed: no call about it is taken any more.
    gone: bool,
    /// The output `loft-heavy` hasn't read yet, as [`weight`] counts it.
    pub(super) unread: Arc<AtomicUsize>,
    inbox: Arc<tokio::sync::Mutex<Inbox>>,
}

/// What came from the Helper Mac: the number of the next call, and the results so far.
#[derive(Default)]
struct Inbox {
    next: u64,
    files: Option<Unpack>,
}

/// What job a Helper Mac is given to run. Paths are from the agent's workspace.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Order {
    pub(super) agent: String,
    pub(super) command: Vec<String>,
    pub(super) cwd: String,
    pub(super) folder: Option<String>,
    pub(super) bring: Vec<String>,
    /// The programs it needs there.
    pub(super) needs: Vec<String>,
    /// All that is in the folder.
    pub(super) entries: Vec<Entry>,
    /// Why the folder can't be sent.
    pub(super) error: Option<String>,
    /// After how many seconds the command is stopped: only a quick one is.
    #[serde(default)]
    pub(super) limit: Option<u64>,
}

/// How a job ended on the Helper Mac: the command's exit code and what it was to bring back but didn't make, or why it
/// couldn't be run, or the programs it needs that aren't there.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct End {
    pub(super) code: Option<i32>,
    pub(super) missing: Vec<String>,
    pub(super) error: Option<String>,
    #[serde(default)]
    pub(super) lacks: Vec<String>,
}

/// Where job `id`'s results wait until they are all there: beside the agents' workspaces, on the same disk.
pub(super) fn aside(state: &AppState, id: &str) -> PathBuf {
    state.cfg.storage_dir.join(crate::agents::AGENT_FILES).join(format!("heavy-{id}"))
}

/// How much of `line`, one for `loft-heavy`, is output.
pub(super) fn weight(line: &Value) -> usize {
    line["out"].as_str().or(line["err"].as_str()).map_or(0, str::len)
}

/// The routes under `/helper` that heavy jobs need, each with the caller's key checked (helpers.rs).
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/jobs/{id}", get(job_route))
        .route("/jobs/{id}/files", post(files_route))
        .route("/jobs/{id}/sums", post(sums_route))
        .route("/jobs/{id}/say/{n}", post(say_route))
        .route("/jobs/{id}/results/{n}", post(results_route))
        .route("/jobs/{id}/end/{n}", post(end_route))
        .layer(DefaultBodyLimit::max(2 * PIECE))
}

// ---- which jobs -----------------------------------------------------------

/// The jobs Helper Mac `mac`, which has `jobs`, is to start and to stop. With `wait`, once there are any, or after
/// [`crate::helpers::EVERY`].
pub async fn orders(state: &AppState, mac: &HelperMac, jobs: &[String], wait: bool) -> (Vec<String>, Vec<String>) {
    has(state, mac, jobs);
    let until = tokio::time::Instant::now() + crate::helpers::EVERY;
    loop {
        // Listened to before the queue is read, so nothing is missed in between.
        let news = state.heavy.news.notified();
        tokio::pin!(news);
        news.as_mut().enable();
        let (mut start, mut stop) = (vec![], jobs.to_vec());
        {
            let mut q = state.heavy.queue();
            stop.retain(|id| !q.live.iter().any(|l| l.job.id == *id && on(l, mac) && !l.ending));
            // None starts before those are gone: one Loft gave up on may still be writing in the same folder. A quick command
            // has no folder and doesn't wait.
            for l in q.live.iter_mut().filter(|l| (stop.is_empty() || l.job.quick) && on(l, mac) && !l.ending && !jobs.contains(&l.job.id)) {
                l.link.sent = true;
                start.push(l.job.id.clone());
            }
        }
        if !start.is_empty() || !stop.is_empty() || !wait || tokio::time::timeout_at(until, news).await.is_err() {
            return (start, stop);
        }
    }
}

fn on(l: &Live, mac: &HelperMac) -> bool {
    l.job.state == "running" && l.job.helper.as_deref() == Some(&mac.id) && !l.link.gone
}

/// `mac` says it has `jobs`: Loft stops waiting for it. A cancelled one it no longer has is over, and one it had but lost
/// can't go on.
fn has(state: &AppState, mac: &HelperMac, jobs: &[String]) {
    let mut over = vec![];
    for l in state.heavy.queue().live.iter_mut().filter(|l| on(l, mac) && !l.link.done) {
        if l.link.lost.take().is_some() {
            let _ = l.tell.send(json!({ "note": format!("{} is back.", mac.name) }));
        }
        if jobs.contains(&l.job.id) {
            l.link.taken = true;
        } else if l.ending || l.link.taken {
            over.push((l.job.id.clone(), l.ending));
        }
    }
    for (id, cancelled) in over {
        if cancelled { ended(state, &id, "cancelled", None, None) } else { interrupt(state, &id, &format!("Loft's helper on {} restarted before it ended", mac.name)) }
    }
}

/// The Helper Macs `macs` stopped calling, as seen at `now`: their jobs go on there, and Loft waits. A cancelled one is
/// over, and is stopped when that Mac calls again. So is a quick command, which that Mac stops by itself.
pub fn lost(state: &AppState, macs: &[String], now: Instant) {
    let mut over = vec![];
    for l in state.heavy.queue().live.iter_mut().filter(|l| l.job.state == "running" && !l.link.done && l.job.helper.as_ref().is_some_and(|h| macs.contains(h))) {
        if l.ending {
            over.push((l.job.id.clone(), "cancelled", None, None));
        } else if l.job.quick {
            let why = format!("{} lost its connection to Loft, so how this command ended isn't known. It is stopped there after {} seconds at most", l.job.mac, LIMIT.as_secs());
            let _ = l.tell.send(json!({ "failed": why }));
            over.push((l.job.id.clone(), "finished", Some(1), Some(why)));
        } else {
            l.link.lost = Some(now);
            let _ = l.tell.send(json!({ "note": format!("{} lost its connection to Loft. The job goes on there, and Loft waits {} for it.", l.job.mac, waits()) }));
        }
    }
    for (id, how, code, why) in over {
        ended(state, &id, how, code, why);
    }
}

fn waits() -> String {
    format!("{} minutes", WAITS.as_secs() / 60)
}

/// The jobs whose Helper Mac isn't back [`WAITS`] after it was lost wait for a place again, on another Mac. One that asked
/// for that Mac fails. When it does come back, it is told to stop them, and nothing it sends about them is taken. While
/// Loft still works on a call about a job, that job is left for the next look: its next Mac's results go in the same folder.
pub fn give_up(state: &AppState, now: Instant) {
    let (mut moved, mut failed) = (false, vec![]);
    for l in state.heavy.queue().live.iter_mut().filter(|l| !l.link.done && !l.ending && l.link.lost.is_some_and(|since| now >= since + WAITS) && l.link.inbox.try_lock().is_ok()) {
        let mac = l.job.mac.clone();
        if l.job.only.is_some() {
            let why = format!("{mac} wasn't back after {}, and this job may run only there", waits());
            let _ = l.tell.send(json!({ "failed": why }));
            l.link.done = true;
            failed.push((l.job.id.clone(), why));
            continue;
        }
        elsewhere(state, l, &format!("{mac} wasn't back after {}. The job starts again from the beginning on {}.", waits(), another(l)));
        moved = true;
    }
    for (id, why) in failed {
        ended(state, &id, "finished", Some(1), Some(why));
    }
    if moved {
        super::admit(state);
    }
}

/// Helper Mac `mac` was removed by the user, or Loft deleted the computer it rented (`how`). Its key is dead already: its jobs wait for a place again, on another Mac, and one that
/// asked for it fails. [`super::admit`] fails those that wait for it.
pub async fn removed(state: &AppState, mac: &HelperMac, how: &str) {
    let mut inboxes = vec![];
    for l in state.heavy.queue().live.iter_mut().filter(|l| on(l, mac) && !l.link.done) {
        l.link.gone = true;
        inboxes.push(l.link.inbox.clone());
    }
    // A call Loft still works on ends first: the next Mac's results go in the same folder.
    for inbox in inboxes {
        drop(inbox.lock().await);
    }
    let mut over = vec![];
    // Another Mac may have the same name.
    let others = state.db.helper_macs().unwrap_or_default();
    for l in state.heavy.queue().live.iter_mut().filter(|l| l.link.gone && l.job.helper.as_deref() == Some(&mac.id)) {
        if l.ending {
            over.push((l.job.id.clone(), "cancelled", None, None));
        } else if l.job.only.is_some() && !others.iter().any(|m| l.names(m)) {
            let why = only_there(&mac.name);
            let _ = l.tell.send(json!({ "failed": why }));
            over.push((l.job.id.clone(), "finished", Some(1), Some(why)));
        } else {
            elsewhere(state, l, &format!("{} {how}. The job starts again from the beginning on {}.", mac.name, another(l)));
        }
    }
    for (id, how, code, why) in over {
        ended(state, &id, how, code, why);
    }
    super::admit(state);
}

/// Why a job that asked for `mac`, which was removed, fails.
pub(super) fn only_there(mac: &str) -> String {
    format!("{mac} was removed from Loft, and this job may run only there")
}

/// Where job `l` goes when its Mac can't run it.
fn another(l: &Live) -> &'static str {
    if l.job.any { "another computer" } else { "another Mac" }
}

/// Has job `l` wait for a place again, on another Mac than the one it was given to, and tells its command `why`.
fn elsewhere(state: &AppState, l: &mut Live, why: &str) {
    l.rented |= l.job.helper.as_ref().is_some_and(|h| h.starts_with(crate::helpers::rent::NAME));
    l.left.extend(l.job.helper.take());
    l.card = l.job.gpu && !l.rented;
    (l.job.state, l.job.mac, l.job.started_at, l.job.ran_at, l.told) = ("waiting".into(), super::mac_name(), None, None, (0, None));
    l.link = Link { unread: l.link.unread.clone(), ..Default::default() };
    super::save(state, &l.job);
    let _ = l.tell.send(json!({ "note": why, "again": true }));
}

fn interrupt(state: &AppState, id: &str, why: &str) {
    if let Some(l) = state.heavy.queue().at(id) {
        let _ = l.tell.send(json!({ "cancelled": format!("{why}, run it again") }));
    }
    ended(state, id, "interrupted", None, Some(why.into()));
}

// ---- one job --------------------------------------------------------------

/// What `f` reads of job `id`, which must run on `mac` and not be stopping: a Helper Mac told otherwise drops the job.
fn live<T>(state: &AppState, mac: &HelperMac, id: &str, f: impl FnOnce(&mut Live) -> T) -> Result<T, ApiError> {
    let mut q = state.heavy.queue();
    q.at(id).filter(|l| on(l, mac) && !l.ending).map(f).ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "This heavy job isn't this Mac's to run any more.".into()))
}

/// The agent's workspace as it really is, with no link on the way, and its id and what the job wants.
fn wants(state: &AppState, mac: &HelperMac, id: &str) -> Result<(PathBuf, String, Want), ApiError> {
    let (agent, want) = live(state, mac, id, |l| (l.job.agent_id.clone(), l.want.clone()))?;
    let ws = crate::sys::canonical(crate::agents::workspace(state, &agent)).map_err(anyhow::Error::from)?;
    Ok((ws, agent, want))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> anyhow::Result<T> {
    Ok(tokio::task::spawn_blocking(f).await?)
}

/// `GET /helper/jobs/{id}`: the [`Order`].
async fn job_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, UrlPath(id): UrlPath<String>) -> ApiResult<Order> {
    let (ws, agent, want) = wants(&state, &mac, &id)?;
    let limit = live(&state, &mac, &id, |l| l.job.quick.then(|| LIMIT.as_secs()))?;
    let folder = want.folder.clone();
    let listed = blocking(move || folder.map_or(Ok(vec![]), |f| files::walk(&ws, &f))).await?;
    let (entries, error) = match listed {
        Ok(entries) => (entries, None),
        Err(e) => (vec![], Some(format!("{e:#}"))),
    };
    Ok(Json(Order { agent, command: want.command, cwd: want.cwd, folder: want.folder, bring: want.bring, needs: want.needs, entries, error, limit }))
}

/// The agent's workspace, for a Helper Mac that asks about `paths`: all must be in the folder job `id` sends.
fn sends(state: &AppState, mac: &HelperMac, id: &str, paths: &[String]) -> Result<PathBuf, ApiError> {
    let (ws, _, want) = wants(state, mac, id)?;
    let Some(folder) = want.folder else { return Err(ApiError(StatusCode::FORBIDDEN, "This job sends no folder.".into())) };
    if let Some(p) = paths.iter().find(|p| !files::under(p, &folder) || files::blocked(&ws, p).is_some()) {
        return Err(ApiError(StatusCode::FORBIDDEN, format!("{p} isn't in the folder this job sends.")));
    }
    Ok(ws)
}

/// An answer with what `write` gives its `send`, as it comes.
fn streamed(write: impl FnOnce(&dyn Fn(Vec<u8>) -> bool) + Send + 'static) -> Body {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Vec<u8>, std::convert::Infallible>>(8);
    tokio::task::spawn_blocking(move || write(&|bytes| tx.blocking_send(Ok(bytes)).is_ok()));
    Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx))
}

/// `POST /helper/jobs/{id}/files [path, ...]`: those files of the job's folder, as [`files::pack`] sends them.
async fn files_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, UrlPath(id): UrlPath<String>, Json(paths): Json<Vec<String>>) -> Result<Body, ApiError> {
    let ws = sends(&state, &mac, &id, &paths)?;
    // What each one is now is read as it is sent.
    let entries: Vec<Entry> = paths.into_iter().map(|path| Entry { path, kind: Kind::File { size: 0, mtime: 0, mode: 0 } }).collect();
    Ok(streamed(move |send| files::pack(&ws, &entries, send)))
}

/// `POST /helper/jobs/{id}/sums [path, ...]`: those files with their checksums, as [`files::sums`] gives them.
async fn sums_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, UrlPath(id): UrlPath<String>, Json(paths): Json<Vec<String>>) -> Result<Body, ApiError> {
    let ws = sends(&state, &mac, &id, &paths)?;
    Ok(streamed(move |send| files::sums(&ws, &paths, send)))
}

/// Does the `work` of a call to its end, also when the connection closes meanwhile: that call is made again, and must find
/// all of it done.
async fn whole(work: impl Future<Output = ApiResult<Value>> + Send + 'static) -> ApiResult<Value> {
    tokio::spawn(work).await.map_err(anyhow::Error::from)?
}

/// Job `id`'s inbox, for call `n` about it. None when that call was already taken in.
async fn turn(state: &AppState, mac: &HelperMac, id: &str, n: u64) -> Result<Option<tokio::sync::OwnedMutexGuard<Inbox>>, ApiError> {
    let inbox = live(state, mac, id, |l| l.link.inbox.clone())?.lock_owned().await;
    // The call before it may have ended the job.
    live(state, mac, id, |_| ())?;
    match n.cmp(&inbox.next) {
        std::cmp::Ordering::Less => Ok(None),
        std::cmp::Ordering::Equal => Ok(Some(inbox)),
        std::cmp::Ordering::Greater => Err(ApiError(StatusCode::CONFLICT, format!("call {} is missing", inbox.next))),
    }
}

/// `POST /helper/jobs/{id}/say/{n} [[1 or 2, base64], ...]`: what the command wrote to its output (1) and its errors (2),
/// in order. The first call comes as the command starts. `loft-heavy` gets each as `{out}` or `{err}`. 503 while it has too much left to read: to be sent again.
async fn say_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, UrlPath((id, n)): UrlPath<(String, u64)>, Json(said): Json<Vec<(u8, String)>>) -> ApiResult<Value> {
    let Some(mut inbox) = turn(&state, &mac, &id, n).await? else { return Ok(Json(json!({}))) };
    let since = std::time::Instant::now();
    while live(&state, &mac, &id, |l| l.link.unread.load(Ordering::Relaxed))? > UNREAD {
        if since.elapsed() > crate::helpers::EVERY {
            return Err(ApiError(StatusCode::SERVICE_UNAVAILABLE, "The output so far isn't read yet.".into()));
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let starts = live(&state, &mac, &id, |l| {
        let starts = l.job.ran_at.is_none();
        if starts {
            l.job.ran_at = Some(crate::db::now());
            super::save(&state, &l.job);
        }
        for (to, bytes) in said {
            let line = if to == 2 { json!({ "err": bytes }) } else { json!({ "out": bytes }) };
            l.link.unread.fetch_add(weight(&line), Ordering::Relaxed);
            let _ = l.tell.send(line);
        }
        starts
    })?;
    if starts {
        state.emit(crate::state::Event::HeavyJobs);
    }
    inbox.next += 1;
    Ok(Json(json!({})))
}

/// `POST /helper/jobs/{id}/results/{n}`: the next bytes of what [`files::pack`] sent there.
async fn results_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, UrlPath((id, n)): UrlPath<(String, u64)>, bytes: Bytes) -> ApiResult<Value> {
    whole(results(state, mac, id, n, bytes)).await
}

async fn results(state: AppState, mac: HelperMac, id: String, n: u64, bytes: Bytes) -> ApiResult<Value> {
    let Some(mut inbox) = turn(&state, &mac, &id, n).await? else { return Ok(Json(json!({}))) };
    let dir = aside(&state, &id);
    let files = inbox.files.take();
    let fed = blocking(move || {
        let mut files = files.map_or_else(|| Unpack::new(dir), Ok)?;
        files.feed(&bytes)?;
        anyhow::Ok(files)
    });
    match fed.await? {
        Ok(files) => inbox.files = Some(files),
        Err(e) => {
            fail(&state, &mac, &id, &format!("its results didn't come back: {e:#}"));
            return Ok(Json(json!({})));
        }
    }
    inbox.next += 1;
    Ok(Json(json!({})))
}

/// `POST /helper/jobs/{id}/end/{n}` [`End`]: the results move to their place, and `loft-heavy` gets `{code, note}` or
/// `{failed}`; or `{lacks: [<program>, ...], asks}` first, when the job couldn't run there without them (`asks`: those
/// it may run for their version).
async fn end_route(State(state): State<AppState>, Extension(mac): Extension<HelperMac>, UrlPath((id, n)): UrlPath<(String, u64)>, Json(end): Json<End>) -> ApiResult<Value> {
    whole(finish(state, mac, id, n, end)).await
}

async fn finish(state: AppState, mac: HelperMac, id: String, n: u64, end: End) -> ApiResult<Value> {
    let Some(mut inbox) = turn(&state, &mac, &id, n).await? else { return Ok(Json(json!({}))) };
    let (ws, _, want) = wants(&state, &mac, &id)?;
    // Only what the job asked about: `loft-heavy` runs these here for their version.
    let lacks: Vec<String> = want.needs.iter().filter(|p| end.lacks.contains(p)).cloned().collect();
    if !lacks.is_empty() {
        missing(&state, &mac, &id, &lacks)?;
        return Ok(Json(json!({})));
    }
    let Some(mut code) = end.code.filter(|_| end.error.is_none()) else {
        fail(&state, &mac, &id, end.error.as_deref().unwrap_or("it didn't say how it ended"));
        return Ok(Json(json!({})));
    };
    // Loft may have given it up just now: then its results are dropped.
    live(&state, &mac, &id, |l| l.link.done = true)?;
    let files = inbox.files.take();
    let rented = mac.rented();
    let placed = blocking(move || files.map_or(Ok(vec![]), |f| place(&ws, &want.bring, rented, f))).await?;
    let mut note = (!end.missing.is_empty()).then(|| format!("Not brought back, as it isn't there: {}", end.missing.join(", ")));
    let lacks = match placed {
        Ok(out) if out.is_empty() => None,
        Ok(out) => Some(format!("Not brought back, as it is a link that leads outside your workspace: {}", out.join(", "))),
        Err(e) => Some(format!("Nothing was brought back: {e:#}.")),
    };
    if lacks.is_some() {
        // The command may have done well, but what the agent asked for isn't here.
        code = if code == 0 { 1 } else { code };
        note = Some(note.into_iter().chain(lacks).collect::<Vec<_>>().join(". "));
    }
    let _ = live(&state, &mac, &id, |l| l.tell.send(json!({ "code": code, "note": note })));
    ended(&state, &id, "finished", Some(code), note);
    Ok(Json(json!({})))
}

/// Helper Mac `mac` lacks `programs` that job `id` needs: it goes to another Mac, and fails when it asked for that one.
fn missing(state: &AppState, mac: &HelperMac, id: &str, programs: &[String]) -> Result<(), ApiError> {
    let moved = live(state, mac, id, |l| {
        let _ = l.tell.send(json!({ "lacks": programs, "asks": l.want.asks }));
        let moves = l.job.only.is_none();
        if moves {
            elsewhere(state, l, &format!("This job {} {}.", if l.job.any { "needs" } else { "goes to" }, another(l)));
        }
        moves
    })?;
    if moved {
        super::admit(state);
    } else {
        fail(state, mac, id, &format!("{} has no {}, and this job may run only there", mac.name, programs.join(", ")));
    }
    Ok(())
}

/// Moves the results to their place in the agent's workspace `ws`: only what it asked to `bring` back, and no link that
/// leads out of the workspace. From a `rented` computer, which isn't the user's, nothing of a git repository either: git runs
/// the commands its config and hooks name. Returns the links it took away again, as they lead out through another that came.
fn place(ws: &std::path::Path, bring: &[String], rented: bool, files: Unpack) -> anyhow::Result<Vec<String>> {
    let got = files.finish()?;
    for (e, _) in &got {
        anyhow::ensure!(bring.iter().any(|b| files::under(&e.path, b)), "{} isn't among what it was to bring back", e.path);
        anyhow::ensure!(!rented || !e.path.split('/').any(is_git), "{} belongs to a git repository, and Loft takes nothing in a .git or named HEAD from a rented computer: name only the files the job makes with --bring", e.path);
        if let Kind::Link { to } = &e.kind {
            anyhow::ensure!(files::link_stays(ws, &e.path, to), "{} is a link that leads outside your workspace ({to})", e.path);
        }
    }
    files::place(ws, &got)?;
    let mut out = vec![];
    for (e, _) in &got {
        if let Kind::Link { to } = &e.kind
            && !files::link_stays(ws, &e.path, to)
        {
            std::fs::remove_file(ws.join(&e.path))?;
            out.push(e.path.clone());
        }
    }
    Ok(out)
}

/// Whether a Mac's disk may take `name` for `.git`, or for the `HEAD` without which git takes no other folder for a repository:
/// it ignores case, and some ignore invisible characters.
fn is_git(name: &str) -> bool {
    let name: String = name.chars().filter(char::is_ascii).collect();
    [".git", "HEAD"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Job `id` couldn't be run, or its results couldn't be taken in.
fn fail(state: &AppState, mac: &HelperMac, id: &str, why: &str) {
    let told = live(state, mac, id, |l| {
        l.link.done = true;
        let _ = l.tell.send(json!({ "failed": why }));
    });
    if told.is_ok() {
        ended(state, id, "finished", Some(1), Some(why.into()));
    }
}
