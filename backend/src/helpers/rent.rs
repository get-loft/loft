//! Rented computers (ADR 0014): when enough heavy jobs that may run on any computer wait, Loft rents one with NVIDIA Brev's
//! command line tool, runs them there and deletes it. Off until the user turns it on (`settings.rent`).
//!
//! [`watcher`] sees that jobs wait ([`due`]) and rents one ([`rent`]). Each is then kept on its own until it has nothing to do,
//! its time is up or the month's limit, which is for all together, is reached ([`keep`]). While jobs still wait, it rents the
//! next, up to the number the user chose, but starts one at a time. A kind that isn't offered, is refused or doesn't start in
//! time is followed by the next one the user chose.
//!
//! Jobs that want a graphics card (`--gpu`) and the others count apart, and each get kinds of their own on the user's list
//! ([`kinds`]). The first ones also count while they run without a card, as they never wait for one.
//!
//! It is a Linux helper like any other (helpers.rs), but not the user's, and it isn't on their Tailscale network. So Loft
//! connects to it, over the ssh that Brev set up, and that connection brings one port there to a listener here which serves
//! only what a helper calls with its key ([`super::keyed`], [`Line`]). Nothing says that what answers that ssh is the computer
//! (Brev's config turns the check off), so the key never goes over it: Loft makes the key and gives it to Brev, whose start-up
//! script puts it there ([`KEY`]). Another that answers has no key, and every call of its is refused. Nothing of the user goes
//! along: no ssh agent, key or login.
//!
//! What costs money is written down before it is asked for (`rentals` in db.rs), and is deleted until the provider no longer
//! lists it ([`delete`]). A Loft that starts deletes any the one before it left: their jobs ended with it. Loft only
//! ever touches the ones it wrote down.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Local, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::task::JoinHandle;

use super::linux;
use crate::api::{ApiError, ApiResult};
use crate::db::{Rental, now};
use crate::heavy;
use crate::state::AppState;

/// What the name of each rented computer starts with, and so its id as a helper.
pub const NAME: &str = "loft-rent-";
/// The type of the Needs you item of one that couldn't be deleted, and what its id starts with.
pub const ITEM: &str = "rented_computer";

/// The port at which Loft answers on a rented computer, on its loopback address only.
const PORT: u16 = 47420;

/// The start-up script the provider runs on a rented computer: it leaves the helper's key in the home of whoever ssh logs in
/// as. Brev doesn't say who runs it: as root, that is every home there is.
const KEY: &str = r#"#!/bin/bash
umask 077
for h in "${HOME:-/root}" /home/*; do
  [ -w "$h" ] || continue
  printf '%s\n' '@KEY@' > "$h/.loft-key"
  [ "$(id -u)" != 0 ] || chown --reference="$h" "$h/.loft-key"
done
"#;

/// Puts Loft's helper, which comes as its input, on a rented computer and starts it, once the start-up script left the key.
/// It must have come whole: a connection that drops looks like its end.
/// Without a service, as the computer is deleted, never restarted. Once the program is in place, it was started already.
const INSTALL: &str = r#"umask 077; d="$HOME/.local/share/loft-helper"; [ ! -e "$d/loft" ] || exit 0
[ -s "$HOME/.loft-key" ] && mkdir -p "$d" && cp "$HOME/.loft-key" "$d/key" && printf '%s\n' 'http://127.0.0.1:@PORT@' > "$d/url" &&
cat > "$d/loft.new" && [ "$(wc -c < "$d/loft.new")" -eq @SIZE@ ] && chmod 700 "$d/loft.new" && mv "$d/loft.new" "$d/loft" && { setsid nohup "$d/loft" helper "$d" </dev/null >"$d/helper.log" 2>&1 & }"#;

/// Ssh to a rented computer, whatever the config Brev writes says: nothing of the user's is reachable from there, and each
/// call is a connection of its own.
const SSH: [&str; 11] = ["ForwardAgent=no", "ForwardX11=no", "IdentitiesOnly=yes", "AddKeysToAgent=no", "ControlMaster=no", "ControlPath=none", "RemoteCommand=none", "RequestTTY=no", "BatchMode=yes", "ConnectTimeout=15", "ServerAliveInterval=15"];

/// How long things take. Tests shorten them.
#[derive(Clone)]
pub struct Times {
    /// Between two looks at the queue, or at the provider.
    pub tick: Duration,
    /// From asking for one until it can take jobs: past it, the next kind is tried.
    pub start: Duration,
    /// With no job, before it is deleted.
    pub idle: Duration,
    /// The most any is kept.
    pub most: Duration,
    /// The provider must not list it for this long before it counts as gone.
    pub sure: Duration,
    /// Not gone after this, the user is told.
    pub stuck: Duration,
}

/// How long the provider's tool may take to answer.
const ANSWERS: Duration = Duration::from_secs(120);

/// Deleting takes the provider some minutes, which cost too: it starts this long before the month's limit.
const MARGIN: Duration = Duration::from_secs(10 * 60);

impl Default for Times {
    fn default() -> Self {
        let min = |m: u64| Duration::from_secs(m * 60);
        Times { tick: Duration::from_secs(10), start: min(15), idle: min(5), most: min(8 * 60), sure: min(1), stuck: min(10) }
    }
}

pub struct Rent {
    /// Brev's tool and ssh, when they aren't the ones found: for tests.
    pub brev: Option<PathBuf>,
    pub ssh: Option<PathBuf>,
    pub times: Times,
    /// Why no computer could be rented the last time.
    failed: Mutex<Option<String>>,
    /// The ones that couldn't be deleted for too long: their name, since when and what the provider's tool last said.
    stuck: Mutex<Vec<(String, String, String)>>,
    /// Whether each kind offered since Loft started has a graphics card, as one that isn't offered now isn't in the provider's
    /// list, and each computer rented.
    cards: Mutex<HashMap<String, bool>>,
}

impl Default for Rent {
    fn default() -> Self {
        Rent { brev: None, ssh: None, times: Times::default(), failed: Default::default(), stuck: Default::default(), cards: Default::default() }
    }
}

/// Whether Loft may rent computers: the user turned it on.
pub fn on(state: &AppState) -> bool {
    super::on() && state.settings.get().rent.on
}

// ---- the provider's tool --------------------------------------------------

/// What Brev's tool prints for `args`, or why it failed. It has no input, so it never asks to log in.
async fn brev(state: &AppState, args: &[&str]) -> Result<String, String> {
    let tool = state.rent.brev.clone().or_else(|| crate::sys::find_tool("brev")).ok_or("Brev's command line tool, brev, isn't on this Mac")?;
    let mut c = crate::sys::async_command(tool);
    let out = c.args(args).env("BREV_NO_ANALYTICS", "1").env("DO_NOT_TRACK", "1").stdin(Stdio::null()).kill_on_drop(true).output();
    // Asking for a computer may take its time.
    let limit = if args[0] == "create" { state.rent.times.start } else { ANSWERS };
    let out = tokio::time::timeout(limit, out).await.map_err(|_| "Brev's tool didn't answer".to_string())?.map_err(|e| format!("Brev's tool didn't start: {e}"))?;
    let (said, err) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    if out.status.success() {
        return Ok(said);
    }
    if format!("{said}{err}").contains("logged out") {
        return Err("Brev's tool is logged out. Run brev login in this Mac's Terminal".into());
    }
    // Its last line says why, without the colours. Only these words are the tool's own: every other reason is Loft's.
    let line = err.lines().chain(said.lines()).map(plain).filter(|l| !l.is_empty()).next_back();
    Err(line.map_or_else(|| format!("Brev's tool failed ({})", out.status), |l| format!("Brev's tool said: {l}")))
}

/// `line` without a terminal's colours.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut parts = line.split("\u{1b}[");
    out += parts.next().unwrap_or_default();
    for p in parts {
        out += p.split_once('m').map_or(p, |(_, rest)| rest);
    }
    super::one_line(out.trim(), 300)
}

fn parse<T: for<'a> Deserialize<'a>>(said: &str) -> Result<T, String> {
    // A notice may come before it.
    let json = said.find(['[', '{']).map_or("", |at| &said[at..]);
    serde_json::from_str(json).map_err(|_| "Brev's tool answered something Loft doesn't understand".to_string())
}

#[derive(Deserialize)]
struct Org {
    name: String,
    #[serde(default)]
    is_active: bool,
}

/// The user's active organisation: a computer stays in the one it was rented in, whichever is active later.
async fn org(state: &AppState) -> Result<String, String> {
    let all: Vec<Org> = parse(&brev(state, &["ls", "orgs", "--json"]).await?)?;
    all.into_iter().find(|o| o.is_active).map(|o| o.name).ok_or_else(|| "Brev has no active organisation. Run brev set <organisation> in this Mac's Terminal".into())
}

/// A kind of computer that can be rented now.
#[derive(Deserialize)]
struct Kind {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    gpu_name: String,
    #[serde(default)]
    gpu_count: f64,
    #[serde(default)]
    vram_per_gpu_gb: f64,
    #[serde(default)]
    vcpus: f64,
    #[serde(default)]
    ram_gb: f64,
    #[serde(default)]
    arch: String,
    price_per_hour: f64,
}

impl Kind {
    /// How many heavy jobs one runs at once: one for every 8 CPUs, and at least one.
    fn at_once(&self) -> u32 {
        ((self.vcpus / 8.0) as u32).max(1)
    }
}

/// The kinds offered now that Loft's helper runs on, the cheapest first, and why some are missing, if so. Brev lists those
/// with a graphics card and those without apart: when one list can't be read, the other's can still be rented.
async fn offered(state: &AppState) -> Result<(Vec<Kind>, Option<String>), String> {
    let list = async |args: &[&str]| parse::<Vec<Kind>>(&brev(state, args).await?);
    let (mut all, problem) = match tokio::join!(list(&["search", "--json"]), list(&["search", "cpu", "--json"])) {
        (Ok(with), Ok(without)) => (with.into_iter().chain(without).collect(), None),
        (Ok(with), Err(why)) => (with, Some(format!("Loft couldn't read the kinds without a graphics card: {why}"))),
        (Err(why), Ok(without)) => (without, Some(format!("Loft couldn't read the kinds with a graphics card: {why}"))),
        (Err(why), Err(_)) => return Err(why),
    };
    all.retain(|k: &Kind| k.arch == "x86_64" && k.price_per_hour > 0.0);
    all.sort_by(|a, b| a.price_per_hour.total_cmp(&b.price_per_hour));
    state.rent.cards.lock().unwrap().extend(all.iter().map(|k| (k.kind.clone(), k.gpu_count > 0.0)));
    Ok((all, problem))
}

/// The state of `r` at the provider, None when it isn't there. An error says nothing about that.
async fn listed(state: &AppState, r: &mut Rental) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct Ls {
        workspaces: Option<Vec<There>>,
    }
    #[derive(Deserialize)]
    struct There {
        name: String,
        #[serde(default)]
        status: String,
    }
    let all: Ls = parse(&brev(state, &["ls", "--json", "--org", &r.org]).await?)?;
    let is = all.workspaces.unwrap_or_default().into_iter().find(|w| w.name == r.name).map(|w| w.status);
    if is.is_some() && !r.seen {
        r.seen = true;
        save(state, r);
    }
    Ok(is)
}

/// Runs `command` on rented computer `name`, with ssh's own options `more`.
fn ssh(state: &AppState, name: &str, more: &[&str], command: &str) -> tokio::process::Command {
    let mut c = crate::sys::async_command(state.rent.ssh.clone().unwrap_or_else(|| "ssh".into()));
    c.arg("-F").arg(dirs::home_dir().unwrap_or_default().join(".brev/ssh_config"));
    c.args(SSH.iter().flat_map(|o| ["-o", o])).args(more).arg(name).arg(command).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    c
}

// ---- what it costs --------------------------------------------------------

fn save(state: &AppState, r: &Rental) {
    if let Err(e) = state.db.save_rental(r) {
        tracing::warn!("rented computer {}: not saved: {e}", r.name);
    }
}

fn when(at: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(at).map_or_else(|_| Utc::now(), |t| t.to_utc())
}

/// When the month of `at` began, where the user is.
fn month(at: DateTime<Utc>) -> DateTime<Utc> {
    let here = at.with_timezone(&Local);
    Local.with_ymd_and_hms(here.year(), here.month(), 1, 0, 0, 0).earliest().map_or(at, |t| t.to_utc())
}

/// The rented computers that cost something in the month of `at`, or aren't gone.
fn rentals(state: &AppState, at: DateTime<Utc>) -> anyhow::Result<Vec<Rental>> {
    state.db.rentals(&month(at).to_rfc3339())
}

/// What `all` cost in the month of `at`, up to then, from when each was asked for until it was gone: a little more than the
/// provider counts.
fn spent(all: &[Rental], at: DateTime<Utc>) -> f64 {
    let from = month(at);
    let hours = |r: &Rental| (r.gone_at.as_deref().map_or(at, when).min(at) - when(&r.created_at).max(from)).num_seconds().max(0) as f64 / 3600.0;
    all.iter().filter(|r| r.gone_at.is_none() || r.seen).map(|r| r.price * hours(r)).fold(0.0, |all, one| all + one)
}

/// Why `r` can't go on, if so. When what was spent can't be read, it doesn't.
fn over(state: &AppState, r: &Rental) -> Option<String> {
    let rent = state.settings.get().rent;
    let now = Utc::now();
    if !rent.on {
        return Some("renting was turned off".into());
    }
    if (now - when(&r.created_at)).to_std().unwrap_or_default() >= state.rent.times.most {
        return Some(format!("its time was up ({} hours)", Times::default().most.as_secs() / 3600));
    }
    match rentals(state, now) {
        Ok(all) if spent(&all, now + MARGIN) < rent.month => None,
        Ok(_) => Some("this month's limit was reached".into()),
        Err(e) => Some(format!("Loft couldn't read what was spent: {e}")),
    }
}

// ---- one rented computer, from start to end --------------------------------

/// A rented computer that is ready, and the task that keeps it: that ends when its deletion begins, or after a crash in it once
/// it is gone.
type Kept = (JoinHandle<()>, Rental);

/// Rents computers for the jobs that wait, for as long as Loft runs. It starts one at a time.
pub async fn watcher(state: AppState) {
    match rentals(&state, Utc::now()) {
        Ok(left) => {
            for r in left.into_iter().filter(|r| r.gone_at.is_none()) {
                tokio::spawn(delete(state.clone(), r, None, "Loft restarted".into()));
            }
        }
        // With no list of them, none is rented.
        Err(e) => return tracing::error!("rented computers can't be read, so none is rented or deleted: {e}"),
    }
    let mut kept: Vec<Kept> = vec![];
    // When renting one more failed: the jobs asked for until then wait for the computers there are, and no other is rented
    // for them as long as one is there.
    // When none could be rented while one ran: for jobs that want no card, and for those that do.
    let mut tried = [None; 2];
    loop {
        tokio::time::sleep(state.rent.times.tick).await;
        for gpu in [true, false] {
            let has = |kept: &[Kept]| kept.iter().any(|(task, r)| !task.is_finished() && runs(&state, &r.name, gpu));
            let tried = &mut tried[gpu as usize];
            kept.retain(|(task, _)| !task.is_finished());
            if !has(&kept) {
                *tried = None;
            }
            if !due(&state, &kept, *tried, gpu) {
                continue;
            }
            *state.rent.failed.lock().unwrap() = None;
            match rent(&state, &kept, gpu).await {
                Ok((r, line)) => {
                    kept.push((tokio::spawn(keep(state.clone(), r.clone(), line)), r));
                    if gpu {
                        heavy::card_tried(&state, true);
                    }
                }
                // Nobody wants one any more, or the user lowered the number.
                Err(why) if why.is_empty() || !wanted(&state, gpu) => {}
                Err(why) => {
                    tracing::warn!("no computer rented: {why}");
                    if has(&kept) {
                        *tried = Some(Utc::now());
                    } else if gpu {
                        heavy::card_tried(&state, false);
                    } else {
                        heavy::not_rented(&state, &why);
                    }
                    *state.rent.failed.lock().unwrap() = Some(why);
                    super::changed(&state);
                }
            }
        }
    }
}

/// Whether there is a job to rent one for, with a card (`gpu`) or not.
fn wanted(state: &AppState, gpu: bool) -> bool {
    on(state) && !heavy::for_rented(state, gpu).is_empty()
}

/// Whether the kind or rented computer `name` has a graphics card.
pub fn card(state: &AppState, name: &str) -> bool {
    state.rent.cards.lock().unwrap().get(name) == Some(&true)
}

/// Whether rented computer `name` is for jobs that want a card (`gpu`), or for the others: those leave one with a card alone when
/// the user's list has a kind without.
pub fn runs(state: &AppState, name: &str, gpu: bool) -> bool {
    card(state, name) == gpu || !(gpu || without(state))
}

/// Whether the user's list has a kind without a graphics card.
fn without(state: &AppState) -> bool {
    let (list, cards) = (state.settings.get().rent.kinds, state.rent.cards.lock().unwrap());
    list.iter().any(|k| cards.get(k) == Some(&false))
}

/// The kinds of the user's list to rent for jobs that want a card (`gpu`), or for the others. One Loft never saw offered is in
/// both: it isn't offered now either.
fn kinds(state: &AppState, gpu: bool) -> Vec<String> {
    let mut list = state.settings.get().rent.kinds;
    list.retain(|k| !state.rent.cards.lock().unwrap().contains_key(k) || runs(state, k, gpu));
    list
}

/// Whether one more, with a card (`gpu`) or not, may be rented beside those `kept`, and enough jobs wait, or one has for long
/// enough. Jobs asked for until `tried` don't count.
fn due(state: &AppState, kept: &[Kept], tried: Option<DateTime<Utc>>, gpu: bool) -> bool {
    let rent = state.settings.get().rent;
    if !on(state) || kept.len() >= rent.computers as usize {
        return false;
    }
    let waiting: Vec<_> = heavy::for_rented(state, gpu).iter().map(|at| when(at)).filter(|at| tried.is_none_or(|t| *at > t)).collect();
    let Some(longest) = waiting.iter().min() else { return false };
    if waiting.len() < rent.jobs as usize && (Utc::now() - longest).num_minutes() < rent.minutes.into() {
        return false;
    }
    // Each must be full: jobs can wait beside a free place, as two of an agent in one folder never run together. And one that
    // lost its connection may have room for them once it is back.
    let ready = super::ready(state);
    kept.iter().filter(|(_, r)| runs(state, &r.name, gpu)).all(|(_, r)| ready.iter().any(|m| m.id == r.name && heavy::running_on(state, &r.name) >= m.at_once as usize))
}

/// Rents the first kind the user allows that starts, with a card (`gpu`) or not, beside those `kept`, or says why none did.
async fn rent(state: &AppState, kept: &[Kept], gpu: bool) -> Result<(Rental, Line), String> {
    if let Some((name, ..)) = state.rent.stuck.lock().unwrap().first() {
        return Err(format!("{name}, rented before, couldn't be deleted yet"));
    }
    // It may have to be built first, which isn't to cost anything.
    while let Err(not) = linux::program(state, linux::LINUX) {
        if let linux::Not::Failed(why) = not {
            return Err(format!("Loft couldn't build its helper for Linux: {why}"));
        }
        tokio::time::sleep(state.rent.times.tick).await;
    }
    let (org, (offered, problem)) = (org(state).await?, offered(state).await?);
    let kinds = kinds(state, gpu);
    // None on the list has a card.
    if kinds.is_empty() {
        heavy::card_tried(state, false);
        return Err(String::new());
    }
    let mut why = vec![];
    for kind in kinds {
        // Read again each time: the one before may have cost something, and the user may have changed their mind.
        let limits = state.settings.get().rent;
        let others: Vec<f64> = kept.iter().filter(|(task, _)| !task.is_finished()).map(|(_, r)| r.price).collect();
        if !wanted(state, gpu) || others.len() >= limits.computers as usize {
            break;
        }
        let Some(found) = offered.iter().find(|k| k.kind == kind) else {
            why.push(problem.as_ref().map_or_else(|| format!("{kind} isn't offered now"), |p| format!("{kind} isn't in what Loft could read. {p}")));
            continue;
        };
        let price = found.price_per_hour;
        if price > limits.price {
            why.push(format!("{kind} costs ${price:.2} an hour now, over your highest price"));
            continue;
        }
        let now = Utc::now();
        // An hour of each.
        if spent(&rentals(state, now).map_err(|e| e.to_string())?, now) + others.iter().sum::<f64>() + price > limits.month {
            let more = if others.is_empty() { "" } else { " and of those already rented" };
            why.push(format!("less than an hour of {kind}{more} is left of this month's limit"));
            continue;
        }
        let mut r = Rental { name: format!("{NAME}{}", &super::random_key()[..8]), org: org.clone(), kind: kind.clone(), price, created_at: crate::db::now(), state: "starting".into(), seen: false, gone_at: None };
        // Not asked for unless it is written down.
        state.db.save_rental(&r).map_err(|e| e.to_string())?;
        state.rent.cards.lock().unwrap().insert(r.name.clone(), found.gpu_count > 0.0);
        super::changed(state);
        let started = tokio::time::timeout(state.rent.times.start, start(state, &mut r, found.at_once(), gpu)).await;
        let failed = match started {
            Ok(Ok(line)) => return Ok((r, line)),
            Ok(Err(e)) => e,
            Err(_) => format!("it wasn't ready after {} minutes", Times::default().start.as_secs() / 60),
        };
        why.push(format!("{kind}: {failed}"));
        tokio::spawn(delete(state.clone(), r, None, failed));
    }
    Err(why.join("; "))
}

/// Has the provider start `r` and joins it to this Loft, to run `at_once` jobs at once, for those that want a card or not.
async fn start(state: &AppState, r: &mut Rental, at_once: u32, gpu: bool) -> Result<Line, String> {
    let tick = state.rent.times.tick;
    let key = super::random_key();
    let script = script(state, &r.name);
    write_script(&script, &key).map_err(|e| format!("Loft couldn't write its start-up script: {e}"))?;
    let created = brev(state, &["create", &r.name, "--type", &r.kind, "--detached", "--jupyter=false", "--org", &r.org, "--startup-script", &format!("@{}", script.display())]).await;
    let _ = std::fs::remove_file(&script);
    created?;
    loop {
        if let Some(why) = over(state, r) {
            return Err(why);
        }
        if !wanted(state, gpu) {
            return Err("no job waits for it any more".into());
        }
        match listed(state, r).await.ok().flatten().as_deref() {
            Some("RUNNING") => break,
            Some(is @ ("FAILURE" | "STOPPING" | "STOPPED" | "DELETING")) => return Err(format!("the provider says {is}")),
            _ => tokio::time::sleep(tick).await,
        }
    }
    // Writes how to reach it in Brev's ssh config.
    brev(state, &["refresh", "--org", &r.org]).await?;
    let line = Line::open(state, &r.name).await.map_err(|e| e.to_string())?;
    let program = linux::program(state, linux::LINUX).map_err(|_| "Loft's helper for Linux isn't there any more")?;
    let program = tokio::fs::read(program).await.map_err(|e| e.to_string())?;
    state.db.save_helper_mac(&r.name, &r.name, linux::LINUX, &super::hash(&key), &now()).map_err(|e| e.to_string())?;
    state.db.set_helper_mac_at_once(&r.name, at_once).map_err(|e| e.to_string())?;
    let mut sent = false;
    loop {
        // Read before whether it joined: one that did may have taken the last job that waited, and is then in use.
        let wanted = wanted(state, gpu);
        if super::ready(state).iter().any(|m| m.id == r.name) {
            break;
        }
        if let Some(why) = over(state, r) {
            return Err(why);
        }
        if !wanted {
            return Err("no job waits for it any more".into());
        }
        // Again until it answers and has its key: both may take a while after the computer started.
        if !sent {
            sent = install(state, &r.name, &program).await;
        }
        tokio::time::sleep(tick).await;
    }
    r.state = "running".into();
    save(state, r);
    super::changed(state);
    Ok(line)
}

/// Where the start-up script of rented computer `name` is while the provider's tool reads it, in Loft's own folder.
fn script(state: &AppState, name: &str) -> PathBuf {
    state.cfg.storage_dir.with_file_name(format!("{name}.sh"))
}

/// Writes it with `key`, for the user only: as an argument, other programs here would see the key.
fn write_script(at: &Path, key: &str) -> std::io::Result<()> {
    crate::owner_only::options().write(true).create_new(true).open(at)?.write_all(KEY.replace("@KEY@", key).as_bytes())
}

/// Puts the helper on rented computer `name` and starts it.
async fn install(state: &AppState, name: &str, program: &[u8]) -> bool {
    let command = INSTALL.replace("@PORT@", &PORT.to_string()).replace("@SIZE@", &program.len().to_string());
    let Ok(mut c) = ssh(state, name, &[], &command).stdin(Stdio::piped()).spawn() else { return false };
    if let Some(mut to) = c.stdin.take() {
        // One that was installed already, or has no key yet, doesn't read it.
        let _ = to.write_all(program).await;
        let _ = to.shutdown().await;
    }
    c.wait().await.is_ok_and(|s| s.success())
}

/// Keeps `r` for as long as it has jobs and may go on, then deletes it, also when what watches it crashed. Then no other is
/// rented in its place until it is gone, as that one may crash too.
async fn keep(state: AppState, r: Rental, line: Line) {
    match tokio::spawn(watch(state.clone(), r.clone())).await {
        Ok(why) => drop(tokio::spawn(delete(state, r, Some(line), why))),
        Err(e) => {
            tracing::error!("rented computer {}: what watches it crashed: {e}", r.name);
            delete(state, r, Some(line), "Loft had a problem with it".into()).await;
        }
    }
}

/// Returns why `r` is to be deleted, once it has no jobs or can't go on.
async fn watch(state: AppState, r: Rental) -> String {
    let mut busy = Instant::now();
    loop {
        #[cfg(test)]
        if state.settings.get().rent.kinds.iter().any(|k| k == "loft-test-panic") {
            panic!("the watch of a rented computer panicked");
        }
        if heavy::in_use(&state, &r.name) {
            busy = Instant::now();
        }
        if let Some(why) = over(&state, &r) {
            return why;
        }
        if busy.elapsed() >= state.rent.times.idle {
            return "no job waited for it".into();
        }
        tokio::time::sleep(state.rent.times.tick).await;
    }
}

/// Deletes `r` and asks the provider until it no longer lists it. Its key stops working at once, and its jobs go back to the
/// queue. Tells the user when it takes too long.
async fn delete(state: AppState, mut r: Rental, line: Option<Line>, why: String) {
    tracing::info!("deleting rented computer {}: {why}", r.name);
    r.state = "deleting".into();
    save(&state, &r);
    // Still there when asking for it was cut short.
    let _ = std::fs::remove_file(script(&state, &r.name));
    match state.db.remove_helper_mac(&r.name, &now()) {
        Ok(Some(mac)) => {
            state.helpers.lock().online.remove(&r.name);
            linux::sweep(&state);
            heavy::remote::removed(&state, &mac, &format!("was deleted: {why}")).await;
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("rented computer {}: its key wasn't removed: {e}", r.name),
    }
    drop(line);
    super::changed(&state);
    let times = &state.rent.times;
    let since = Instant::now();
    let mut absent: Option<(Instant, String)> = None;
    loop {
        let trouble = match listed(&state, &mut r).await {
            Ok(None) => {
                let (from, at) = absent.get_or_insert_with(|| (Instant::now(), now()));
                if from.elapsed() >= times.sure {
                    r.gone_at = Some(at.clone());
                    break;
                }
                None
            }
            Ok(Some(is)) => {
                absent = None;
                let asked = if is == "DELETING" { Ok(String::new()) } else { brev(&state, &["delete", &r.name, "--org", &r.org]).await };
                Some(asked.err().unwrap_or_else(|| format!("The provider still lists it as {is}")))
            }
            Err(e) => {
                absent = None;
                Some(e)
            }
        };
        let late = since.elapsed() >= times.stuck;
        if let Some(why) = trouble.filter(|_| late) {
            stuck(&state, &r.name, Some(why));
        }
        // Less often once it takes long.
        tokio::time::sleep(if late { times.tick * 6 } else { times.tick }).await;
    }
    r.state = "gone".into();
    save(&state, &r);
    stuck(&state, &r.name, None);
    super::changed(&state);
}

/// Notes `why` rented computer `name` can't be deleted, or that it is gone.
fn stuck(state: &AppState, name: &str, why: Option<String>) {
    let news = {
        let mut all = state.rent.stuck.lock().unwrap();
        let was = all.iter().position(|s| s.0 == name).map(|i| all.remove(i));
        let news = was.is_some() != why.is_some() || was.as_ref().map(|w| &w.2) != why.as_ref();
        if let Some(why) = why {
            all.push((name.into(), was.map_or_else(now, |w| w.1), why));
        }
        news
    };
    if news {
        super::changed(state);
    }
}

/// How a rented computer reaches Loft, until dropped: a listener here that serves only what a helper calls, and the ssh
/// connection that brings it there.
struct Line([JoinHandle<()>; 2]);

impl Line {
    async fn open(state: &AppState, name: &str) -> std::io::Result<Line> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let routes = Router::new().nest("/helper", super::keyed(state)).with_state(state.clone());
        let serve = tokio::spawn(async move { drop(axum::serve(listener, routes).await) });
        Ok(Line([serve, tokio::spawn(tunnel(state.clone(), name.into(), port))]))
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.0.iter().for_each(JoinHandle::abort);
    }
}

/// Connects to rented computer `name`, so that its port [`PORT`] is `port` here, again each time that ends.
async fn tunnel(state: AppState, name: String, port: u16) {
    loop {
        // One that dropped may still hold the port there.
        let _ = ssh(&state, &name, &[], r#"kill "$(cat .loft-line)"; rm -f .loft-line"#).stdin(Stdio::null()).status().await;
        let to = format!("127.0.0.1:{PORT}:127.0.0.1:{port}");
        if let Ok(mut c) = ssh(&state, &name, &["-o", "ExitOnForwardFailure=yes", "-R", &to], "echo $PPID > .loft-line; exec cat").stdin(Stdio::piped()).spawn() {
            // Open for as long as this Loft is there.
            let _open = c.stdin.take();
            let _ = c.wait().await;
        }
        tokio::time::sleep(state.rent.times.tick).await;
    }
}

// ---- what the user sees ---------------------------------------------------

/// The ones that couldn't be deleted, for Needs you: name, since when, and why.
pub fn undeleted(state: &AppState) -> Vec<(String, String, String)> {
    state.rent.stuck.lock().unwrap().clone()
}

/// For `GET /api/heavy-jobs`: the `settings`, what was `spent` this month, the computers there are (`computers`, each with its `kind`, `price`
/// an hour, since when, its `state` and what keeps it from being deleted), and why none could be rented (`failed`).
pub fn view(state: &AppState) -> anyhow::Result<Value> {
    let at = Utc::now();
    let all = rentals(state, at)?;
    let stuck = undeleted(state);
    let computers: Vec<Value> = all
        .iter()
        .filter(|r| r.gone_at.is_none())
        .map(|r| json!({ "name": r.name, "kind": r.kind, "price": r.price, "created_at": r.created_at, "state": r.state, "stuck": stuck.iter().find(|s| s.0 == r.name).map(|s| &s.2) }))
        .collect();
    Ok(json!({ "settings": state.settings.get().rent, "spent": spent(&all, at), "computers": computers, "failed": *state.rent.failed.lock().unwrap() }))
}

/// `GET /api/heavy-jobs/kinds`: the `kinds` of computer that can be rented now, the cheapest first, and the `problem` that keeps
/// Loft from renting any, such as Brev's tool being logged out, or some (then the list is `partial`).
pub async fn kinds_route(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Value> {
    crate::guard::same_site_read(&headers)?;
    let (org, offered) = tokio::join!(org(&state), offered(&state));
    let (kinds, missing) = offered.map_err(|why| ApiError(axum::http::StatusCode::BAD_GATEWAY, why))?;
    let kinds: Vec<Value> = kinds.iter().map(|k| json!({ "kind": k.kind, "gpu": k.gpu_name, "gpus": k.gpu_count, "vram_gb": k.vram_per_gpu_gb, "cpus": k.vcpus, "ram_gb": k.ram_gb, "price": k.price_per_hour, "at_once": k.at_once() })).collect();
    Ok(Json(json!({ "kinds": kinds, "partial": missing.is_some(), "problem": org.err().or(missing) })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_s_cost_is_what_each_was_there_for_in_that_month_and_nothing_for_one_the_provider_never_had() {
        let at = |day: u32, hour: u32| Local.with_ymd_and_hms(2026, 5, day, hour, 0, 0).unwrap().to_utc();
        let r = |from: DateTime<Utc>, to: Option<DateTime<Utc>>, seen| Rental { name: "x".into(), org: "o".into(), kind: "k".into(), price: 2.0, created_at: from.to_rfc3339(), state: "gone".into(), seen, gone_at: to.map(|t| t.to_rfc3339()) };
        let april = at(1, 0) - chrono::Duration::hours(5);
        for (rental, dollars) in [
            (r(at(3, 10), Some(at(3, 13)), true), 6.0),
            // From the month before: only this month's part.
            (r(april, Some(at(1, 2)), true), 4.0),
            (r(april, Some(at(1, 0) - chrono::Duration::hours(1)), true), 0.0),
            // Still there, listed or not yet: up to now.
            (r(at(9, 12), None, true), 12.0),
            (r(at(9, 12), None, false), 12.0),
            (r(at(3, 10), Some(at(3, 13)), false), 0.0),
        ] {
            assert_eq!(spent(&[rental.clone()], at(9, 18)), dollars, "{rental:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_cut_short_isn_t_installed_so_the_next_try_is() {
        let home = crate::testdir::TempDir::new("rented");
        std::fs::write(home.join(".loft-key"), "key\n").unwrap();
        let program = "#!/bin/sh\n";
        let install = |sent: &str| {
            let command = INSTALL.replace("@PORT@", "1").replace("@SIZE@", &program.len().to_string());
            let mut c = crate::sys::command("sh").args(["-c", &command]).env("HOME", &*home).stdin(Stdio::piped()).spawn().unwrap();
            c.stdin.take().unwrap().write_all(sent.as_bytes()).unwrap();
            (c.wait().unwrap().success(), home.join(".local/share/loft-helper/loft").exists())
        };
        assert_eq!(install(&program[..4]), (false, false));
        assert_eq!(install(program), (true, true));
    }

    #[test]
    fn one_runs_a_job_for_every_8_cpus_and_at_least_one() {
        for (cpus, jobs) in [(0, 1), (2, 1), (8, 1), (15, 1), (16, 2), (30, 3), (32, 4)] {
            let kind: Kind = serde_json::from_value(json!({ "type": "x", "vcpus": cpus, "price_per_hour": 1 })).unwrap();
            assert_eq!(kind.at_once(), jobs, "{cpus} CPUs");
        }
    }

    #[test]
    fn what_the_tool_says_is_shown_without_colours_and_read_past_a_notice() {
        assert_eq!(plain("\u{1b}[31mno capacity\u{1b}[0m in \u{1b}[1mus-east\u{1b}[0m\r"), "no capacity in us-east");
        let all: Vec<Org> = parse("A new version is out\n[{\"name\": \"films\", \"is_active\": true}]\n").unwrap();
        assert_eq!(all[0].name, "films");
        assert!(parse::<Vec<Org>>("You are currently logged out").is_err());
    }
}
