//! A Helper Mac's side of the heavy jobs: `loft helper <folder>` (helpers.rs says how it got there, remote.rs is Loft's
//! side).
//!
//! It calls the Loft in charge with the jobs it has, and starts and stops the ones it is told to. A job gets a copy of its
//! folder in its agent's workspace, `<folder>/workspaces/<agent id>`, laid out as on the main Mac, so the same relative
//! paths work. Its command runs there as the user, from their login shell's environment and with the PATH of their
//! Terminal ([`Running::terminal_path`]), at a low priority. What it started ends with it. A job that needs a program this Mac lacks
//! isn't run, and nothing is copied for it.
//!
//! It may be a Linux computer too, which this page calls a Mac all the same: service.rs is what differs.
//!
//! While it has a job, the Mac is kept awake. Without a connection the job runs on, and what it did is sent once there is
//! one again.
//!
//! When Loft says so, between jobs, it updates itself ([`Helper::update`]): it goes on calling meanwhile, and its program
//! is replaced only by one that is whole and runs here.
//!
//! A copy no job used for 2 days is deleted (copies.rs), as is the workspace of an agent Loft no longer has. Once Loft says
//! this Mac was removed, or with `loft helper remove` in its Terminal ([`remove`]), all that Loft put here is.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch};

use super::copies::{self, Copies};
use super::files::{self, Entry, Kind, Summed, Unpack};
use super::remote::{End, Order, PIECE};
use super::service::{self, Awake};
use super::{File, Root, os};
use crate::db::now;
use crate::helpers::{ARG, CHECKSUM, EVERY, VERSION};
use crate::updater::BUILT_FROM;

/// How long after a call that failed the next one is made.
const AGAIN: Duration = Duration::from_secs(1);

/// How many files are asked for in one call.
const FILES: usize = 1000;

/// How much lower than the user's own programs a job's priority is (`nice`).
pub(super) const NICE: i32 = 10;

/// How much of a command's output is kept while Loft doesn't take it, in bytes: past it the command waits, as in a full
/// pipe. And how much of it goes in one call.
const KEPT: usize = 16 * 1024 * 1024;
const SAID: usize = 1024 * 1024;

/// How long the output of a command that ended may still come, when something keeps it open.
const TAIL: Duration = Duration::from_secs(5);

/// How long a program just downloaded may take to say its version. macOS checks it first.
const TRIED: Duration = Duration::from_secs(60);

/// Runs in the shell that starts a command: Loft's `kill` and `loft-heavy` before what the user's profile put on the PATH.
/// Through `env`, as zsh's `exec kill` is its own `kill`, not the one on the PATH.
const START: &str = r#"PATH="$LOFT_SHIMS:${LOFT_PATH:-$PATH}"; unset LOFT_SHIMS LOFT_PATH; exec /usr/bin/env -- "$@""#;

/// Prints the PATH of the shell it runs in between two NULs, which tell it from what the user's profile prints.
const SAY_PATH: &str = r#"/usr/bin/printf '\0%s\0' "$PATH""#;

/// How often copies nobody uses are looked for.
const SWEEPS: Duration = Duration::from_secs(60 * 60);

/// How long the user's profile may take to set the PATH.
const PROFILE: Duration = Duration::from_secs(20);

/// This computer, in what its user reads.
const THIS: &str = if cfg!(target_os = "macos") { "this Mac" } else { "this computer" };

struct Helper {
    http: reqwest::Client,
    url: String,
    key: String,
    folder: PathBuf,
    /// The jobs it has, each with the way to stop it.
    jobs: Mutex<HashMap<String, watch::Sender<bool>>>,
    copies: Arc<Copies>,
    /// The update under way, or why the last one failed until Loft was told.
    update: Mutex<Update>,
    /// A job is gone, or an update failed.
    news: Notify,
}

#[derive(Default)]
struct Update {
    busy: bool,
    failed: Option<String>,
}

/// Why a job doesn't go on.
enum Halt {
    /// Loft stopped it, or gave it up.
    Stopped,
    Failed(String),
}

impl From<anyhow::Error> for Halt {
    fn from(e: anyhow::Error) -> Halt {
        Halt::Failed(format!("{e:#}"))
    }
}

/// A job's process, saved while it runs, so the next helper ends what this one left.
#[derive(Serialize, Deserialize)]
struct Left {
    root: Option<Root>,
    file: Option<File>,
}

pub fn run(url: String, key: String, folder: &Path) -> ! {
    let started = (|| {
        let folder = folder.canonicalize()?;
        end_left(&folder);
        // No limit on a whole call, which may be a big file: only on how long nothing comes.
        let http = reqwest::Client::builder().read_timeout(Duration::from_secs(60)).connect_timeout(EVERY).dns_resolver(super::dns::Dns).build()?;
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let copies = Arc::new(Copies::open(&folder));
        anyhow::Ok((rt, Helper { http, url, key, folder, copies, jobs: Default::default(), update: Default::default(), news: Notify::new() }))
    })();
    match started {
        Ok((rt, helper)) => rt.block_on(Arc::new(helper).call()),
        Err(e) => {
            eprintln!("loft {ARG}: {e:#}");
            std::process::exit(1);
        }
    }
}

/// Ends the jobs the helper before this one left running.
pub(super) fn end_left(folder: &Path) {
    for f in std::fs::read_dir(folder.join("jobs")).into_iter().flatten().flatten() {
        let left = std::fs::read(f.path()).ok().and_then(|t| serde_json::from_slice::<Left>(&t).ok());
        if let (Some(left), Some(id)) = (left, f.file_name().to_str()) {
            os::end_tree(left.root.filter(os::is_there), left.file, id);
        }
        let _ = std::fs::remove_file(f.path());
    }
}

/// Deletes all that Loft put on this Mac: what is in `folder` and the service's files. The key and the program go last, so one
/// cut short is done again when the service next starts. They stay when the key there isn't `key` any more, as the line was
/// pasted again. False when something couldn't be deleted, which it says.
fn clean(folder: &Path, key: Option<&str>) -> bool {
    end_left(folder);
    let mut all = true;
    let mut wipe = |at: PathBuf| {
        if let Err(e) = files::wipe(&at) {
            println!("{e:#}");
            all = false;
        }
    };
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if !["key", "url", "loft", "linger"].iter().any(|kept| e.file_name() == *kept) {
            wipe(e.path());
        }
    }
    let now = std::fs::read_to_string(folder.join("key"));
    if key.is_none_or(|key| !now.is_ok_and(|now| now.trim() != key)) {
        for at in service::files().into_iter().chain([folder.into()]) {
            wipe(at);
        }
    }
    all
}

/// `loft helper remove`: takes the helper off this Mac, whether Loft can be reached or not.
pub fn remove() -> ! {
    let folder = service::home(service::FOLDER);
    if !folder.exists() {
        println!("Loft's helper isn't on {THIS}.");
        std::process::exit(0);
    }
    // It ends first, so it makes nothing again.
    let (installed, lingers) = (service::installed(), service::lingers(&folder));
    if installed {
        service::stop();
    }
    if !clean(&folder, None) {
        println!("The rest of Loft's helper was removed from {THIS}. Delete what is named above yourself.");
        std::process::exit(1);
    }
    println!("Loft's helper was removed from {THIS}. Programs that agents installed here stay.\nIf Loft still lists {THIS}, remove it there too: Settings > Heavy jobs.");
    if installed {
        service::last(lingers);
    }
    std::process::exit(0)
}

impl Helper {
    /// Calls the Loft in charge for as long as it runs. What it says goes to its log, once until it changes.
    async fn call(self: Arc<Self>) -> ! {
        let copies = self.copies.clone();
        tokio::spawn(async move {
            loop {
                let copies = copies.clone();
                let _ = tokio::task::spawn_blocking(move || copies.sweep(std::time::SystemTime::now())).await;
                tokio::time::sleep(SWEEPS).await;
            }
        });
        let mut said = String::new();
        // Held by Loft until there is something to do, but not while it isn't known to be there.
        let mut wait = false;
        loop {
            let has: Vec<String> = self.jobs.lock().unwrap().keys().cloned().collect();
            let failed = self.update.lock().unwrap().failed.clone();
            let hello = self.http.post(format!("{}/helper/hello", self.url)).bearer_auth(&self.key).timeout(EVERY * 2).json(&json!({ "version": BUILT_FROM, "jobs": has, "wait": wait, "failed": failed, "agents": self.copies.agents() }));
            let sent = tokio::select! {
                sent = hello.send() => sent,
                // Loft gives its place away once it hears.
                _ = self.news.notified() => continue,
            };
            let (say, orders) = match sent {
                Ok(r) if r.status().is_success() => (format!("connected to {}", self.url), r.json::<Value>().await.ok()),
                Ok(r) if r.status() == StatusCode::GONE => self.removed().await,
                Ok(r) if r.status() == StatusCode::UNAUTHORIZED => (format!("{} doesn't know this Mac's key", self.url), None),
                Ok(r) => (format!("{} answered {}", self.url, r.status()), None),
                Err(e) => {
                    let what = if e.is_timeout() { format!("{} doesn't answer", self.url) } else { format!("can't reach {}", self.url) };
                    (format!("{what}: {:#}", anyhow::Error::from(e.without_url())), None)
                }
            };
            if say != said {
                println!("{} {say}", now());
                said = say;
            }
            wait = orders.is_some();
            let Some(orders) = orders else {
                tokio::time::sleep(EVERY / 2).await;
                continue;
            };
            if failed.is_some() {
                self.update.lock().unwrap().failed = None;
            }
            let ids = |what: &str| orders[what].as_array().into_iter().flatten().filter_map(|id| id.as_str().map(String::from)).collect::<Vec<_>>();
            for id in ids("start") {
                self.clone().start(id);
            }
            for agent in ids("gone").into_iter().filter(|a| self.copies.agents().contains(a)) {
                let copies = self.copies.clone();
                tokio::task::spawn_blocking(move || copies.forget(&agent));
            }
            let stop = ids("stop");
            for id in &stop {
                if let Some(tell) = self.jobs.lock().unwrap().get(id) {
                    let _ = tell.send(true);
                }
            }
            if !stop.is_empty() {
                // Until they are gone, Loft answers at once.
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            if let Some(version) = orders["update"].as_str() {
                self.clone().update(version.into());
            }
        }
    }

    /// The user removed this Mac: ends its jobs, deletes all that Loft put here, and its service with this program.
    async fn removed(&self) -> ! {
        println!("{} removed by Loft: cleaning up", now());
        for tell in self.jobs.lock().unwrap().values() {
            let _ = tell.send(true);
        }
        // What is still there after that, `clean` ends.
        for _ in 0..300 {
            if self.jobs.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let (installed, lingers) = (service::installed(), service::lingers(&self.folder));
        let (folder, key) = (self.folder.clone(), self.key.clone());
        let _ = tokio::task::spawn_blocking(move || clean(&folder, Some(&key))).await;
        // Not when the line was pasted again: the service starts again, with the new key.
        if installed && !service::installed() {
            service::last(lingers);
        }
        std::process::exit(0)
    }

    /// Replaces this program with the Loft in charge's, of `version`, and restarts into it, unless it is doing so.
    fn update(self: Arc<Self>, version: String) {
        if std::mem::replace(&mut self.update.lock().unwrap().busy, true) {
            return;
        }
        println!("{} updating to {version}", now());
        tokio::spawn(async move {
            let new = self.folder.join("loft.update");
            let done = match self.download(&new, &version).await {
                Ok(()) => self.restart(&new),
                e => e,
            };
            let _ = std::fs::remove_file(&new);
            let mut update = self.update.lock().unwrap();
            update.busy = false;
            if let Err(e) = done {
                println!("{} not updated: {e:#}", now());
                update.failed = Some(format!("{e:#}"));
                self.news.notify_one();
            }
        });
    }

    /// Gets the program of `version` into `new`: checked against Loft's checksum, and seen to run on this Mac.
    async fn download(&self, new: &Path, version: &str) -> anyhow::Result<()> {
        let sent = self.http.get(format!("{}/helper/program", self.url)).bearer_auth(&self.key).send().await.and_then(Response::error_for_status);
        let sent = sent.map_err(|e| e.without_url()).context("couldn't download it")?;
        let sum = sent.headers().get(CHECKSUM).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        let program = sent.bytes().await.map_err(|e| e.without_url()).context("couldn't download it")?;
        let at = new.to_path_buf();
        tokio::task::spawn_blocking(move || {
            anyhow::ensure!(crate::helpers::sha256(&program) == sum, "what was downloaded doesn't match its checksum");
            let _ = std::fs::remove_file(&at);
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o700).open(&at).context("couldn't save it")?;
            std::io::Write::write_all(&mut file, &program).context("couldn't save it")
        })
        .await??;
        let mut c = tokio::process::Command::from(crate::sys::command(new));
        let said = tokio::time::timeout(TRIED, c.args([ARG, VERSION]).stdin(Stdio::null()).kill_on_drop(true).output()).await;
        let said = said.context("it doesn't answer on this Mac")?.context("it doesn't start on this Mac")?;
        anyhow::ensure!(said.status.success(), "it doesn't run on this Mac ({})", said.status);
        anyhow::ensure!(String::from_utf8_lossy(&said.stdout).trim() == version, "it isn't the version Loft said");
        Ok(())
    }

    /// Puts `new` in this program's place and becomes it, with the same process. Not while there is a job: Loft says again
    /// to update once there is none.
    fn restart(&self, new: &Path) -> anyhow::Result<()> {
        let jobs = self.jobs.lock().unwrap();
        if !jobs.is_empty() {
            return Ok(());
        }
        let program = self.folder.join("loft");
        std::fs::rename(new, &program).context("couldn't replace the old one")?;
        let e = crate::sys::command(&program).arg(ARG).arg(&self.folder).exec();
        // The new one is in place: its service starts it.
        eprintln!("loft {ARG}: can't restart: {e}");
        std::process::exit(1);
    }

    fn start(self: Arc<Self>, id: String) {
        // Its name is a file's here.
        if uuid::Uuid::parse_str(&id).is_err() {
            return;
        }
        let (tell, stop) = watch::channel(false);
        if self.jobs.lock().unwrap().contains_key(&id) {
            return;
        }
        self.jobs.lock().unwrap().insert(id.clone(), tell);
        tokio::spawn(async move {
            let awake = Awake::new();
            let mut job = Running { helper: self.clone(), id: id.clone(), stop, said: 0 };
            if let Err(Halt::Failed(why)) = job.run().await {
                println!("{} job {id}: {why}", now());
                let _ = job.send("end", |r| r.json(&End { error: Some(why.clone()), ..Default::default() })).await;
            }
            let _ = std::fs::remove_dir_all(job.parts());
            let (copies, job) = (self.copies.clone(), id.clone());
            let _ = tokio::task::spawn_blocking(move || copies.end(&job)).await;
            drop(awake);
            self.jobs.lock().unwrap().remove(&id);
            self.news.notify_one();
        });
    }
}

/// A job this Mac has.
struct Running {
    helper: Arc<Helper>,
    id: String,
    /// True once Loft stopped it.
    stop: watch::Receiver<bool>,
    /// How many calls about what it did were taken in.
    said: u64,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, Halt> {
    Ok(tokio::task::spawn_blocking(f).await.map_err(anyhow::Error::from)??)
}

/// Resolves once the job is stopped.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|s| *s).await;
}

impl Running {
    /// Where files wait until they are whole.
    fn parts(&self) -> PathBuf {
        self.helper.folder.join("parts").join(&self.id)
    }

    /// Makes a call to Loft about this job until it is answered, or the job is stopped or not this Mac's any more.
    async fn ask(&mut self, method: reqwest::Method, what: &str, with: impl Fn(RequestBuilder) -> RequestBuilder) -> Result<Response, Halt> {
        let h = self.helper.clone();
        loop {
            let call = with(h.http.request(method.clone(), format!("{}/helper/jobs/{}{what}", h.url, self.id)).bearer_auth(&h.key));
            let answer = tokio::select! {
                r = call.send() => r,
                _ = stopped(&mut self.stop) => return Err(Halt::Stopped),
            };
            match answer {
                Ok(r) if r.status().is_success() => return Ok(r),
                Ok(r) if r.status().is_client_error() => return Err(Halt::Stopped),
                _ => {}
            }
            tokio::select! {
                _ = tokio::time::sleep(AGAIN) => {}
                _ = stopped(&mut self.stop) => return Err(Halt::Stopped),
            }
        }
    }

    /// Sends the next of what this job did.
    async fn send(&mut self, what: &str, with: impl Fn(RequestBuilder) -> RequestBuilder) -> Result<(), Halt> {
        self.ask(reqwest::Method::POST, &format!("/{what}/{}", self.said), with).await?;
        self.said += 1;
        Ok(())
    }

    async fn run(&mut self) -> Result<(), Halt> {
        let order: Order = loop {
            match self.ask(reqwest::Method::GET, "", |r| r).await?.bytes().await {
                Ok(order) => break serde_json::from_slice(&order).map_err(anyhow::Error::from)?,
                // The connection broke.
                Err(_) => tokio::time::sleep(AGAIN).await,
            }
        };
        if let Some(why) = order.error {
            return Err(Halt::Failed(why));
        }
        if uuid::Uuid::parse_str(&order.agent).is_err() {
            return Err(Halt::Failed("its agent's id isn't one".into()));
        }
        // Read for each job, so it finds what the one before installed.
        let path = self.terminal_path().await?;
        let shims = crate::processes::write_shims(&self.helper.folder, &std::env::current_exe().map_err(anyhow::Error::from)?, true)?;
        if let Some(path) = &path {
            let all = std::env::join_paths(std::iter::once(shims.clone()).chain(std::env::split_paths(path))).map_err(anyhow::Error::from)?;
            let lacks: Vec<String> = order.needs.iter().filter(|p| os::find(p, &all).is_none()).cloned().collect();
            if !lacks.is_empty() {
                return self.send("end", |r| r.json(&End { lacks: lacks.clone(), ..Default::default() })).await;
            }
        }
        let ws = self.helper.copies.workspace(&order.agent);
        let (copies, id, agent) = (self.helper.copies.clone(), self.id.clone(), order.agent.clone());
        // A job with no folder may use any of them. A quick command keeps none from being deleted.
        if order.limit.is_none() {
            let uses = [order.folder.clone().unwrap_or_default(), order.cwd.clone()];
            blocking(move || Ok(copies.begin(&id, &agent, uses))).await?;
        }
        let entries = Arc::new(order.entries);
        if let Some(folder) = order.folder.clone() {
            self.copy(&ws, folder, entries.clone()).await?;
        }
        let (at, cwd) = (ws.clone(), order.cwd.clone());
        blocking(move || files::folders(&at, &cwd, true)).await?;
        let code = self.command(&order.command, &ws.join(&order.cwd), &shims, path, order.limit).await?;
        let missing = self.bring(&ws, order.bring, entries).await?;
        self.send("end", |r| r.json(&End { code: Some(code), missing: missing.clone(), ..Default::default() })).await
    }

    /// The checksums of those of `paths` that are files on the main Mac now.
    async fn sums(&mut self, paths: &[String]) -> Result<Vec<Summed>, Halt> {
        loop {
            let answer = self.ask(reqwest::Method::POST, "/sums", |r| r.json(paths)).await?;
            let said = tokio::select! {
                said = answer.bytes() => said,
                _ = stopped(&mut self.stop) => return Err(Halt::Stopped),
            };
            if let Ok(said) = said {
                let sums = serde_json::Deserializer::from_slice(&said).into_iter().collect::<Result<_, _>>();
                return Ok(sums.map_err(anyhow::Error::from)?);
            }
            // The connection broke.
            tokio::time::sleep(AGAIN).await;
        }
    }

    /// Makes this Mac's copy of `folder` what it is on the main Mac, with only the files sent that aren't in any copy its
    /// agent has here.
    async fn copy(&mut self, ws: &Path, folder: String, entries: Arc<Vec<Entry>>) -> Result<(), Halt> {
        let at = ws.to_path_buf();
        let (mut others, maybe, mut need) = blocking(move || {
            let need = files::mirror(&at, &folder, &entries)?;
            Ok(copies::split(&at, &entries, need))
        })
        .await?;
        for some in maybe.chunks(FILES) {
            let sums = self.sums(some).await?;
            let (at, aside, some) = (ws.to_path_buf(), self.parts(), some.to_vec());
            let rest;
            (others, rest) = blocking(move || {
                let rest = others.reuse(&at, &aside, some, &sums)?;
                Ok((others, rest))
            })
            .await?;
            need.extend(rest);
        }
        for some in need.chunks(FILES) {
            loop {
                let mut answer = self.ask(reqwest::Method::POST, "/files", |r| r.json(some)).await?;
                let dir = self.parts();
                let mut parts = blocking(move || Unpack::new(dir)).await?;
                let whole = loop {
                    let bytes = tokio::select! {
                        b = answer.chunk() => b,
                        _ = stopped(&mut self.stop) => return Err(Halt::Stopped),
                    };
                    match bytes {
                        Ok(Some(bytes)) => parts = blocking(move || parts.feed(&bytes).map(|_| parts)).await?,
                        Ok(None) => break true,
                        // The connection broke: these are asked for again.
                        Err(_) => break false,
                    }
                };
                if whole {
                    let at = ws.to_path_buf();
                    blocking(move || files::place(&at, &parts.finish()?)).await?;
                    break;
                }
                tokio::time::sleep(AGAIN).await;
            }
        }
        Ok(())
    }

    /// Runs `command` in `cwd`, with Loft's `shims` before `path`, sending its output as it comes, and ends all it started:
    /// its exit code. All of it is ended after `limit` seconds, also while Loft can't be reached.
    async fn command(&mut self, command: &[String], cwd: &Path, shims: &Path, path: Option<OsString>, limit: Option<u64>) -> Result<i32, Halt> {
        let helper = self.helper.clone();
        // The user's own shell, for what their profile sets. Another kind doesn't read `START`.
        let shell = std::env::var("SHELL").ok().filter(|s| matches!(s.rsplit('/').next(), Some("zsh" | "bash" | "sh"))).unwrap_or_else(|| service::SHELL.into());
        let mut c = crate::sys::command(shell);
        c.args(["-l", "-c", START, "loft-heavy"]).args(command).current_dir(cwd);
        c.env("LOFT_SHIMS", shims).env(crate::processes::URL_VAR, crate::processes::IN_JOB).env("GIT_CEILING_DIRECTORIES", helper.folder.join("workspaces"));
        if let Some(path) = path {
            c.env("LOFT_PATH", path);
        }
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // SAFETY: a system call only.
        unsafe {
            c.process_group(0).pre_exec(|| {
                libc::nice(NICE);
                Ok(())
            })
        };
        let (mut child, root, file) = self.start(c).map_err(|e| Halt::Failed(format!("can't start it: {e}")))?;
        // Beside the output, whose calls to Loft may take longer: a command that ended in time isn't late for that.
        let pid = child.id();
        let late = Arc::new(AtomicBool::new(false));
        let timer = limit.map(|seconds| {
            let (id, late) = (self.id.clone(), late.clone());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                late.store(!pid.is_none_or(has_ended), Ordering::SeqCst);
                let _ = tokio::task::spawn_blocking(move || os::end_tree(root, file, &id)).await;
            })
        });
        let status = self.output(&mut child, root, file).await;
        if let Some(timer) = timer {
            timer.abort();
        }
        self.end(child, root, file).await;
        let status = status?;
        if let Some(seconds) = limit.filter(|_| late.load(Ordering::SeqCst)) {
            return Err(Halt::Failed(format!("a quick command is stopped after {seconds} seconds. Run it as a heavy job instead, without --quick")));
        }
        Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
    }

    /// Starts `c`, which leads a process group, as this job's: what it starts is known as the job's too, also to the next
    /// helper if this one stops ([`end_left`]).
    fn start(&self, mut c: std::process::Command) -> std::io::Result<(tokio::process::Child, Option<Root>, Option<File>)> {
        let mark = self.helper.folder.join(format!("{}.mark", self.id));
        os::make_mark(&mark);
        let file = os::mark(&mut c, &self.id, &mark);
        let child = tokio::process::Command::from(c).spawn()?;
        let root = child.id().and_then(|pid| os::root(pid as i32));
        let _ = std::fs::create_dir_all(self.helper.folder.join("jobs")).and_then(|_| std::fs::write(self.saved(), json!(Left { root, file }).to_string()));
        Ok((child, root, file))
    }

    /// Ends what [`Self::start`] started, with all it left running.
    async fn end(&self, mut child: tokio::process::Child, root: Option<Root>, file: Option<File>) {
        let _ = tokio::join!(self.end_all(root, file), child.wait());
        let _ = std::fs::remove_file(self.saved());
    }

    fn saved(&self) -> PathBuf {
        self.helper.folder.join("jobs").join(&self.id)
    }

    /// The PATH of a Terminal this Mac's user would open now: of their shell, whichever it is, started as Terminal does,
    /// since many set it only for that (`~/.zshrc`). None when it doesn't say. What their profile leaves running is ended.
    async fn terminal_path(&mut self) -> Result<Option<OsString>, Halt> {
        let mut c = crate::sys::command(std::env::var_os("SHELL").unwrap_or_else(|| service::SHELL.into()));
        c.args(["-l", "-i", "-c", SAY_PATH]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // SAFETY: a system call only. In a session of its own, it has no terminal to take over.
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            })
        };
        let Ok((mut child, root, file)) = self.start(c) else { return Ok(None) };
        let out = child.stdout.take();
        let read = async {
            let (mut out, mut said) = (out?, vec![]);
            // Not to its end: what the profile leaves running may hold it open.
            while out.read_buf(&mut said).await.ok()? > 0 {
                if let [_, path, _, ..] = said.split(|b| *b == 0).collect::<Vec<_>>()[..] {
                    return Some(OsString::from_vec(path.to_vec())).filter(|p| !p.is_empty());
                }
            }
            None
        };
        let path = tokio::select! {
            path = tokio::time::timeout(PROFILE, read) => Ok(path.ok().flatten()),
            _ = stopped(&mut self.stop) => Err(Halt::Stopped),
        };
        self.end(child, root, file).await;
        path
    }

    async fn end_all(&self, root: Option<Root>, file: Option<File>) {
        let id = self.id.clone();
        let _ = tokio::task::spawn_blocking(move || os::end_tree(root, file, &id)).await;
    }

    /// Sends the command's output until it ended and its output did.
    async fn output(&mut self, child: &mut tokio::process::Child, root: Option<Root>, file: Option<File>) -> Result<std::process::ExitStatus, Halt> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let room = Arc::new(Semaphore::new(KEPT));
        // Nothing yet, which tells Loft that the command started.
        if let Ok(none) = room.clone().try_acquire_many_owned(0) {
            let _ = tx.send((1, vec![], none));
        }
        read(1, child.stdout.take(), tx.clone(), room.clone());
        read(2, child.stderr.take(), tx, room);
        let mut ended = None;
        let mut open = true;
        let mut stop = self.stop.clone();
        loop {
            if let (Some(status), false) = (ended, open) {
                return Ok(status);
            }
            tokio::select! {
                status = child.wait(), if ended.is_none() => {
                    ended = Some(status.map_err(anyhow::Error::from)?);
                    // What it left running would hold its output open, and run on with no one to stop it.
                    self.end_all(root, file).await;
                }
                first = rx.recv(), if open => {
                    let Some(first) = first else {
                        open = false;
                        continue;
                    };
                    let said = batch(first, &mut rx);
                    self.send("say", |r| r.json(&said)).await?;
                }
                _ = tokio::time::sleep(TAIL), if ended.is_some() => open = false,
                _ = stopped(&mut stop) => return Err(Halt::Stopped),
            }
        }
    }

    /// Sends back what is at `bring`, but for the files that are as they came: what of it isn't there.
    async fn bring(&mut self, ws: &Path, bring: Vec<String>, came: Arc<Vec<Entry>>) -> Result<Vec<String>, Halt> {
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(8);
        let at = ws.to_path_buf();
        let packed = tokio::task::spawn_blocking(move || {
            let (mut entries, mut missing) = (vec![], vec![]);
            for b in bring {
                let there = files::walk(&at, &b)?;
                if there.is_empty() {
                    missing.push(b);
                }
                entries.extend(there);
            }
            let came: HashMap<&str, &Kind> = came.iter().map(|e| (e.path.as_str(), &e.kind)).collect();
            entries.retain(|e| came.get(e.path.as_str()) != Some(&&e.kind));
            files::pack(&at, &entries, |bytes| tx.blocking_send(bytes).is_ok());
            anyhow::Ok(missing)
        });
        let mut piece: Vec<u8> = vec![];
        while let Some(more) = rx.recv().await {
            piece.extend(more);
            if piece.len() >= PIECE {
                let full = axum::body::Bytes::from(std::mem::take(&mut piece));
                self.send("results", |r| r.body(full.clone())).await?;
            }
        }
        if !piece.is_empty() {
            let last = axum::body::Bytes::from(piece);
            self.send("results", |r| r.body(last.clone())).await?;
        }
        Ok(packed.await.map_err(anyhow::Error::from)??)
    }
}

/// Whether child `pid` ended, also when that wasn't read yet, which this leaves to be read.
fn has_ended(pid: u32) -> bool {
    // SAFETY: a system call only, which fills `info`.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) != 0 || info.si_pid() != 0
    }
}

/// What a command wrote to its output (1) or its errors (2), and its share of [`KEPT`].
pub(super) type Piece = (u8, Vec<u8>, OwnedSemaphorePermit);

/// `first` and what `rx` has after it, about [`SAID`] at most, as one call sends them: the others stay in `rx`.
pub(super) fn batch(first: Piece, rx: &mut mpsc::UnboundedReceiver<Piece>) -> Vec<(u8, String)> {
    let mut all = vec![];
    let mut size = 0;
    let mut next = Some(first);
    while let Some((to, bytes, share)) = next {
        size += share.num_permits();
        all.push((to, base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)));
        next = if size < SAID { rx.try_recv().ok() } else { None };
    }
    all
}

/// Reads `from` into `tx`, as `to`, until it ends, while there is `room`.
fn read(to: u8, from: Option<impl tokio::io::AsyncRead + Unpin + Send + 'static>, tx: mpsc::UnboundedSender<Piece>, room: Arc<Semaphore>) {
    let Some(mut from) = from else { return };
    tokio::spawn(async move {
        let mut buf = vec![0; 32 * 1024];
        while let Ok(n @ 1..) = from.read(&mut buf).await {
            // A short piece takes more than its bytes.
            let Ok(share) = room.clone().acquire_many_owned(n as u32 + 64).await else { return };
            if tx.send((to, buf[..n].to_vec(), share)).is_err() {
                return;
            }
        }
    });
}
