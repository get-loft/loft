//! Heavy jobs (spec #1340): an agent puts `loft-heavy` in front of a long command of its own, and Loft runs only so many
//! at once on each Mac: this one (the `heavy_jobs` setting) and the user's Helper Macs (helpers.rs). The others wait, and
//! groups take turns ([`order`]).
//!
//! A job that names the folder it needs (`--folder`) goes to a Helper Mac with room first, else it runs here ([`place`]).
//! One that says `--any-computer` may go to a Linux computer too, and without a folder.
//! There the Helper Mac runs it (helper.rs), and remote.rs is Loft's side of that: files, output, exit code and results.
//! When that Mac drops off, Loft waits for it, then starts the job again on another, and at once when it lacks a program
//! the job needs ([`Ask::needs`]). The rest of this page is a job on this Mac.
//!
//! A quick command (`--quick`) runs on a helper computer beside its heavy jobs and is stopped there after [`LIMIT`]. It is a
//! [`Job`] too, with the same rules, but takes no place and has no turn ([`admit_quick`]).
//!
//! An agent on Codex runs its heavy jobs on this Mac only ([`only_here`]).
//!
//! The user can move a job that waits to another computer ([`move_route`]), within what [`moves`] allows.
//!
//! `loft-heavy <command>` is `loft heavy-job <command>` ([`cli`]), in the agent's own shell: it asks Loft for a place
//! (`POST /heavy/<agent id>`), waits to be told to start, and then runs the command itself. So the folder, the
//! environment, the output and the exit code are the command's own, and nothing goes through Loft. Only its priority is
//! lower, as on a Helper Mac, so Loft and the user's own programs come first. The kill guard, the
//! checkout guard and the permission rules read past `loft-heavy` as past `nohup` (kill_guard/lexer.rs, [`unwrapped`],
//! [`denied`]).
//!
//! The answer to that request stays open until the job ends, one JSON line for each thing the command must know, so each
//! side sees the other go. The command gone (its shell or its run was stopped, even with SIGKILL): Loft ends what the job
//! started and gives its place away. Loft gone: the command ends its job itself. Both gone: the next Loft ends what is
//! left as it starts ([`interrupted`]). [`end_tree`] says which processes are a job's.
//!
//! CI runs aren't heavy jobs: they have their own queue (ci_queue.rs). Only on a Mac are agents told about
//! `loft-heavy` and given it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::api::{ApiError, ApiResult, not_found};
use crate::db::{HelperMac, now};
use crate::state::AppState;

#[cfg(unix)]
mod copies;
#[cfg(unix)]
mod dns;
mod files;
#[cfg(unix)]
pub mod helper;
pub mod remote;
#[cfg(unix)]
mod service;

/// The argument that makes this binary run as an agent's `loft-heavy`.
pub const ARG: &str = "heavy-job";
/// The command agents put in front of theirs, a script in the folder of Loft's commands on their PATH (processes.rs).
pub const COMMAND: &str = "loft-heavy";
/// How agents are told to refresh the job folder of the project `game`: without what its git ignores, as a key file there
/// would go where the job goes. rsync's own `.gitignore` filter also leaves out what a `!` line keeps, so git gives the list,
/// each name as it is on disk (a Mac's git composes accents) and made a pattern for that one path: rsync reads a `\` as an
/// escape only beside a wildcard. The list goes to a file first, so nothing is copied when git fails, also halfway.
/// In a folder that a clone above it ignores, git may list only `./`, which leaves nothing out: it stops there too.
pub const REFRESH: &str = r"mkdir -p jobs && ! git -C game check-ignore -q . && git -C game -c core.precomposeunicode=false ls-files -zoi --exclude-standard --directory > jobs/game.skip && tr '\0' '\n' < jobs/game.skip | sed '/[[*?]/s|[[*?\]|\\&|g;s|^|/|' | rsync -rlpc --delete --exclude .git --exclude .godot --exclude /out --exclude-from=- game/ jobs/game/";
/// Where `loft-heavy` asks Loft: `http://127.0.0.1:<port>/heavy/<agent id>`, in the agent's environment.
pub const URL_VAR: &str = "LOFT_HEAVY_URL";
/// `loft-heavy`'s own options, which come before the command and each take a value: the folder the job needs, a file or
/// folder to bring back, the one Mac it may run on, and a program it needs.
pub const OPTIONS: [&str; 4] = ["--folder", "--bring", "--mac", "--needs"];
/// The one that takes no value: the job may run on any computer, a Linux one too. Without it, only on a Mac.
const ANY: &str = "--any-computer";
/// Another that takes none: the job goes to a computer with a graphics card first. Only a wish: with no room on one, it runs
/// on any other, and the job never waits for a card.
const GPU: &str = "--gpu";
/// Another that takes none: a short command for the helper computer `--mac` names, which starts at once.
const QUICK: &str = "--quick";
/// How long a quick command may run. Short in tests, which wait for it.
const LIMIT: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 4 } else { 60 });
/// The argument most programs say their version for.
const VERSION: &str = "--version";
/// Marks what a heavy job runs: the job's id, in its environment.
const MARK: &str = "LOFT_HEAVY_JOB";

/// How long Loft keeps a job that ended, and how many of them, the latest, it lists.
const KEPT: chrono::Duration = chrono::Duration::days(7);
const LISTED: usize = 50;

/// How long a cancelled job's command gets to be gone, once its processes ended, before its place is given away anyway.
const LEAVES: std::time::Duration = std::time::Duration::from_secs(5);

/// How much of a job's command, and of why it ended, Loft keeps, in characters: they are only shown.
const SHOWN: usize = 2000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub agent_id: String,
    pub agent_name: String,
    /// The agent's group, empty for one with none.
    pub group: String,
    pub command: String,
    /// The Mac it runs on, this one until it goes to another.
    pub mac: String,
    /// The one computer it may run on, if its agent named one or the user moved it to one.
    #[serde(default)]
    pub only: Option<String>,
    /// It may run on any computer ([`ANY`]).
    #[serde(default)]
    pub any: bool,
    /// It wants a graphics card ([`GPU`]).
    #[serde(default)]
    pub gpu: bool,
    /// It is a quick command ([`QUICK`]).
    #[serde(default)]
    pub quick: bool,
    /// The id of the Helper Mac it runs on; none for this Mac.
    #[serde(default)]
    pub helper: Option<String>,
    /// `waiting`, `running`, then `finished` (the command ended, with `exit_code`), `cancelled` or `interrupted` (Loft
    /// stopped before it ended), both with `why`.
    pub state: String,
    pub asked_at: String,
    pub started_at: Option<String>,
    /// On a helper computer, when its command started: until then that computer gets ready. Always none on this Mac, where
    /// it starts at once, and for a job saved before Loft kept it, whose JSON lacks it.
    #[serde(default)]
    pub ran_at: Option<String>,
    pub ended_at: Option<String>,
    pub exit_code: Option<i32>,
    pub why: Option<String>,
    /// The command's first process, once it runs. Not for clients.
    #[serde(default)]
    root: Option<Root>,
    /// The file its processes have open ([`os::mark`]), known before any of them starts. Not for clients.
    #[serde(default)]
    file: Option<File>,
}

/// A job's first process, which leads its process group, and when it started, which tells it from another process given
/// its PID later.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Root {
    pid: i32,
    start: u64,
}

/// A file, by its inode and when it was changed: on Linux, a new file can get the inode of one that is gone.
type File = (u64, u64);

impl Job {
    /// Whose turn the job takes: its group's, or its agent's own.
    fn team(&self) -> String {
        if self.group.trim().is_empty() { format!("agent {}", self.agent_id) } else { format!("group {}", self.group.trim()) }
    }

    fn json(&self) -> Value {
        shown(json!(self))
    }
}

/// A [`Job`]'s JSON, without what isn't for clients.
fn shown(mut job: Value) -> Value {
    if let Some(fields) = job.as_object_mut() {
        fields.remove("root");
        fields.remove("file");
    }
    job
}

/// What a job runs and needs, with paths from its agent's workspace.
#[derive(Clone, Default)]
struct Want {
    command: Vec<String>,
    /// The folder its command runs in.
    cwd: String,
    folder: Option<String>,
    bring: Vec<String>,
    /// The programs it needs, by name or whole path, whether this Mac lacks any, and which.
    needs: Vec<String>,
    lacks_here: bool,
    missing_here: Vec<String>,
    /// Those of them `loft-heavy` may run here to read their version ([`may_run`]).
    asks: Vec<String>,
}

/// A job that waits or runs, and the way to tell its command what happens.
struct Live {
    job: Job,
    want: Want,
    tell: UnboundedSender<Value>,
    /// The place in the queue its command was last told, and why it can't start now even with room: the Mac it
    /// asked for is `away` or `paused`, or no computer there now has what it needs (`lacks`), so Loft rents one (`rent`).
    told: (usize, Option<&'static str>),
    /// It is being cancelled: it keeps its place until its processes ended.
    ending: bool,
    /// On a Helper Mac, what passed between the two.
    link: remote::Link,
    /// The Helper Macs that dropped off with it, or lack a program it needs. It never goes back to one: its first copy
    /// may still be there.
    left: Vec<String>,
    /// It had its turn on a rented computer, or none could be rented: Loft rents no other for it.
    rented: bool,
    /// It waits or runs without the graphics card it wants, and Loft may still rent one with a card for such jobs. Each that runs
    /// sets that off once: it stays where it is, so a second one would only cost money.
    card: bool,
    /// Where its agent asked for it to run: [`HERE`], a helper's id, [`ANY_MAC`] or [`ANY_COMPUTER`].
    asked: String,
    /// Where the user moved it, likewise. By id, as two computers may have one name.
    chosen: Option<String>,
    /// Its agent is on Codex.
    codex: bool,
}

const HERE: &str = "here";
const ANY_MAC: &str = "any_mac";
const ANY_COMPUTER: &str = "any";

impl Live {
    /// Whether it waits for helper `m` alone.
    fn names(&self, m: &HelperMac) -> bool {
        match &self.chosen {
            Some(to) => *to == m.id,
            None => self.job.only.as_ref() == Some(&m.name),
        }
    }

    /// Whether it may run on this Mac.
    fn may_here(&self) -> bool {
        self.job.only.as_ref().is_none_or(|only| self.chosen.as_ref().map_or(*only == self.job.mac, |to| to == HERE))
    }

    /// Whether another computer can have what it needs: it names its folder, or its agent said it needs none.
    fn travels(&self) -> bool {
        self.want.folder.is_some() || self.asked == ANY_COMPUTER
    }

    /// Whether it waits for its programs rather than start here without them and fail.
    fn needs_all(&self) -> bool {
        self.job.any || self.chosen.is_some()
    }

    fn to(&self) -> &str {
        self.chosen.as_ref().unwrap_or(&self.asked)
    }
}

#[derive(Default)]
struct Queue {
    /// In the order they were asked for.
    live: Vec<Live>,
    /// When each team last got a place, counted in places given.
    served: HashMap<String, u64>,
    given: u64,
}

impl Queue {
    fn at(&mut self, id: &str) -> Option<&mut Live> {
        self.live.iter_mut().find(|l| l.job.id == id)
    }

    /// The jobs running on Helper Mac `helper`, or on this Mac, each in a place of its own: no quick command.
    fn running<'a>(&'a self, helper: Option<&'a str>) -> impl Iterator<Item = &'a Live> {
        self.live.iter().filter(move |l| l.job.state == "running" && !l.job.quick && l.job.helper.as_deref() == helper)
    }

    /// The ids of the jobs that wait, in the order they start. Quick commands have no place among them.
    fn waiting(&self) -> Vec<String> {
        let waiting: Vec<(String, String)> = self.live.iter().filter(|l| l.job.state == "waiting" && !l.job.quick && !l.ending).map(|l| (l.job.id.clone(), l.job.team())).collect();
        order(waiting, self.served.clone(), self.given)
    }
}

/// The heavy jobs of this Loft that wait or run.
#[derive(Default)]
pub struct Heavy {
    queue: Mutex<Queue>,
    /// A job started or is to stop: Helper Macs that wait to hear of theirs look again.
    news: tokio::sync::Notify,
}

impl Heavy {
    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The order in which `waiting` jobs (id and team, first asked first) start: each place goes to the team that got one the
/// longest ago (`served`), and in it to the job asked for first.
fn order(mut waiting: Vec<(String, String)>, mut served: HashMap<String, u64>, mut given: u64) -> Vec<String> {
    let mut out = vec![];
    while let Some(i) = (0..waiting.len()).min_by_key(|&i| served.get(&waiting[i].1).copied().unwrap_or(0)) {
        let (id, team) = waiting.remove(i);
        given += 1;
        served.insert(team, given);
        out.push(id);
    }
    out
}

/// Whether the job may go to helper `m`: the one it asked for, or any when it says so, else a Mac when it names its folder.
/// Results may differ on a Linux computer, and a Mac's programs don't run there.
fn fits(l: &Live, m: &HelperMac) -> bool {
    let may = match &l.job.only {
        Some(_) => l.names(m),
        None if m.rented() => l.job.any && !l.rented && (l.job.gpu || !m.spared),
        None => l.job.any || (l.travels() && m.system == crate::helpers::MAC),
    };
    may && !l.left.contains(&m.id)
}

/// Whether helper `m` has room for job `l` now.
fn room(q: &Queue, m: &HelperMac, l: &Live) -> bool {
    // Two jobs of an agent in one copy of a folder would undo each other's files.
    let shares = |o: &Live| o.job.agent_id == l.job.agent_id && o.want.folder.as_deref().zip(l.want.folder.as_deref()).is_some_and(|(a, b)| files::under(a, b) || files::under(b, a));
    q.running(Some(&m.id)).count() < m.at_once as usize && !q.running(Some(&m.id)).any(shares)
}

/// The Mac with room for the job that waits: a helper of `macs` it [`fits`] first, then this one (`None`), which runs
/// `here` at once, unless it lacks a program that another may have. Nothing when it has to wait. One for any computer, or
/// that the user moved, never runs here without its programs: [`admit`] ends it when no other computer is left. One that wants
/// a graphics card takes a helper without one last, after this Mac, which has one.
fn place(q: &Queue, macs: &[HelperMac], here: usize, l: &Live) -> Option<Option<HelperMac>> {
    let mut others = macs.iter().filter(|m| fits(l, m));
    let free = |card: bool| others.clone().find(|m| (!l.job.gpu || m.card == card) && room(q, m, l)).map(|m| Some(m.clone()));
    let (first, last) = (free(true), free(false));
    let may = l.may_here() && (!l.want.lacks_here || !(l.needs_all() || others.next().is_some()));
    first.or_else(|| (may && q.running(None).count() < here).then_some(None)).or(last)
}

/// Starts job `l` on helper `mac`, or here, and tells its command.
fn begin(state: &AppState, l: &mut Live, mac: Option<HelperMac>) {
    l.job.state = "running".into();
    l.job.started_at = Some(now());
    if let Some(m) = mac {
        (l.job.mac, l.job.helper) = (m.name, Some(m.id));
    }
    save(state, &l.job);
    let _ = l.tell.send(json!({ "start": l.job.id, "mac": l.job.mac, "file": mark_path(&l.job.id), "there": l.job.helper.is_some() }));
}

/// Starts the quick commands, one at a time on each computer, whatever else runs there: the next waits for it. Returns those
/// whose computer isn't one of `macs`, which are ready, with why: they don't wait for it.
fn admit_quick(state: &AppState, q: &mut Queue, macs: &[HelperMac]) -> Vec<(String, String)> {
    let mut failed = vec![];
    for i in 0..q.live.len() {
        let l = &q.live[i];
        if !l.job.quick || l.job.state != "waiting" || l.ending {
            continue;
        }
        let there: Vec<&HelperMac> = macs.iter().filter(|m| fits(l, m)).collect();
        let free = there.iter().find(|m| !q.live.iter().any(|o| o.job.quick && o.job.state == "running" && o.job.helper.as_ref() == Some(&m.id)));
        let l = &mut q.live[i];
        if let Some(m) = free {
            begin(state, l, Some((*m).clone()));
        } else if there.is_empty() {
            let why = crate::helpers::not_ready(state, l.job.only.as_deref().unwrap_or_default());
            let _ = l.tell.send(json!({ "failed": why }));
            failed.push((l.job.id.clone(), why));
        } else if std::mem::replace(&mut l.told.0, 1) != 1 {
            let _ = l.tell.send(json!({ "note": format!("Another quick command runs on {} now. This one waits its turn.", there[0].name) }));
        }
    }
    failed
}

/// A place the user can move a job to.
#[derive(Serialize)]
struct Move {
    /// [`HERE`], a helper's id, [`ANY_MAC`] or [`ANY_COMPUTER`].
    to: String,
    name: String,
    /// That one computer has room for it now.
    room: bool,
    /// Its agent asked for this.
    asked: bool,
    /// Why it can't go there.
    no: Option<String>,
}

/// Where the user can move job `l`, which waits: this Mac, which runs `here` at once, each helper of theirs (`all`, of which
/// `ready` can take jobs now), any Mac, and any computer if its agent allowed that.
fn moves(q: &Queue, all: &[HelperMac], ready: &[HelperMac], here: usize, l: &Live) -> Vec<Move> {
    let missing = l.want.missing_here.join(", ");
    let stays = || if l.codex { "Its agent is on Codex".to_string() } else { "Its agent named no folder".to_string() };
    let one = |to: &str, name: &str, room: bool, no: Option<String>| Move { to: to.into(), name: name.into(), room, asked: to == l.asked, no: no.filter(|_| to != l.to()) };
    let mut out = vec![one(HERE, &l.job.mac, q.running(None).count() < here, l.want.lacks_here.then(|| format!("It has no {missing}")))];
    let helpers = all.iter().filter(|m| !m.rented());
    for m in helpers.clone() {
        let no = if l.left.contains(&m.id) {
            Some("The job was there before and couldn't run".into())
        } else {
            (!l.travels() && l.asked != m.id).then(stays)
        };
        out.push(one(&m.id, &m.name, ready.iter().any(|r| r.id == m.id) && room(q, m, l), no));
    }
    let another = helpers.clone().any(|m| m.system == crate::helpers::MAC && !l.left.contains(&m.id));
    let no = if !l.travels() { Some(stays()) } else { (l.want.lacks_here && !another).then(|| format!("This Mac has no {missing}, and there is no other to try")) };
    out.push(one(ANY_MAC, "any Mac", false, no));
    if l.asked == ANY_COMPUTER {
        out.push(one(ANY_COMPUTER, "any computer", false, None));
    }
    out
}

/// Starts the jobs that have room, with the settings as they are now, and tells the others their place when it changed.
/// Called when a job is asked for or ends, and when a setting or a Helper Mac changes: clients are told to read the
/// queue again.
pub fn admit(state: &AppState) {
    let mut q = state.heavy.queue();
    // Read with the queue locked, so the last change counts.
    let here = state.settings.get().heavy_jobs as usize;
    let macs = crate::helpers::ready(state);
    let mut failed = admit_quick(state, &mut q, &macs);
    loop {
        let next = q.waiting().into_iter().find_map(|id| Some((place(&q, &macs, here, q.live.iter().find(|l| l.job.id == id)?)?, id)));
        let Some((mac, id)) = next else { break };
        q.given += 1;
        let given = q.given;
        let Some(l) = q.at(&id) else { break };
        l.card = l.card && mac.as_ref().is_some_and(|m| !m.card);
        if let Some(m) = mac.as_ref().filter(|m| l.job.gpu && !m.card) {
            let _ = l.tell.send(json!({ "note": format!("This heavy job runs without a graphics card, on {}, so it will be slower.", m.name) }));
        }
        begin(state, l, mac);
        let team = l.job.team();
        q.served.insert(team, given);
    }
    let waiting = q.waiting();
    let of = waiting.len();
    let all = state.db.helper_macs();
    for (i, id) in waiting.iter().enumerate() {
        let Some(l) = q.at(id) else { continue };
        let mut held = None;
        if let (Some(only), Ok(all)) = (l.job.only.as_ref().filter(|_| !l.may_here()), &all) {
            if !all.iter().any(|m| l.names(m)) {
                let why = remote::only_there(only);
                let _ = l.tell.send(json!({ "failed": why }));
                failed.push((id.clone(), why));
                continue;
            }
            if !macs.iter().any(|m| l.names(m)) {
                held = Some(if all.iter().any(|m| l.names(m) && m.paused) { "paused" } else { "away" });
            }
        }
        let others = macs.iter().any(|m| fits(l, m));
        if l.job.only.is_none() && l.needs_all() && l.want.lacks_here && !others && let Ok(all) = &all {
            // One that is paused, away or updating may have them, or one that Loft rents.
            let there = all.iter().any(|m| !m.rented() && fits(l, m));
            if !there && (!l.job.any || l.rented || !crate::helpers::rent::on(state)) {
                let why = format!("{} has no {}, and there is no other computer left to try", l.job.mac, l.want.missing_here.join(", "));
                let _ = l.tell.send(json!({ "failed": why }));
                failed.push((id.clone(), why));
                continue;
            }
            held = Some(if there { "lacks" } else { "rent" });
        }
        // The Mac it waits for: none for one that takes any.
        let mac = l.job.only.clone().or_else(|| (!others).then(|| l.job.mac.clone()));
        if std::mem::replace(&mut l.told, (i + 1, held)) != (i + 1, held) {
            let _ = l.tell.send(json!({ "place": i + 1, "of": of, "mac": mac, "any": l.job.any, "held": held }));
        }
    }
    drop(q);
    state.heavy.news.notify_waiters();
    state.emit(crate::state::Event::HeavyJobs);
    for (id, why) in failed {
        ended(state, &id, "finished", Some(1), Some(why));
    }
}

/// How many heavy jobs run on Helper Mac `id`.
pub fn running_on(state: &AppState, id: &str) -> usize {
    state.heavy.queue().running(Some(id)).count()
}

/// Whether anything runs on Helper Mac `id`, a quick command too.
pub fn in_use(state: &AppState, id: &str) -> bool {
    state.heavy.queue().live.iter().any(|l| l.job.state == "running" && l.job.helper.as_deref() == Some(id))
}

/// The jobs Loft may rent a computer for, with a card or not (`card`): since when each waits, or runs without the card it wants.
pub fn for_rented(state: &AppState, card: bool) -> Vec<String> {
    state.heavy.queue().live.iter().filter(|l| l.card == card && (for_one(l) || runs_without(l))).map(|l| l.job.asked_at.clone()).collect()
}

fn runs_without(l: &Live) -> bool {
    l.card && l.job.any && l.job.state == "running" && !l.ending
}

/// One with a card was `rented`, or none could be: those that run without set off no other. Those that wait count with the jobs
/// that want none when it couldn't, so a card is never what they wait for.
pub fn card_tried(state: &AppState, rented: bool) {
    state.heavy.queue().live.iter_mut().filter(|l| !rented || runs_without(l)).for_each(|l| l.card = false);
}

fn for_one(l: &Live) -> bool {
    l.job.state == "waiting" && !l.ending && l.job.any && !l.rented
}

/// No computer could be rented for the jobs that wait for any: they wait for the others, or end when none has what they need.
pub fn not_rented(state: &AppState, why: &str) {
    for l in state.heavy.queue().live.iter_mut().filter(|l| for_one(l) && !l.card) {
        (l.rented, l.told) = (true, (0, None));
        let _ = l.tell.send(json!({ "note": format!("Loft couldn't rent a computer for this job: {why}.") }));
    }
    admit(state);
}

/// How many heavy jobs wait or run: an update of Loft waits for them.
pub fn under_way(state: &AppState) -> usize {
    state.heavy.queue().live.len()
}

fn save(state: &AppState, job: &Job) {
    let saved = serde_json::to_string(job).map_err(anyhow::Error::from).and_then(|data| state.db.save_heavy_job(&job.id, &job.state, &data, &(chrono::Utc::now() - KEPT).to_rfc3339()));
    if let Err(e) = saved {
        tracing::warn!("heavy job {}: not saved: {e}", job.id);
    }
}

/// The file that marks job `id`'s processes. Loft makes it, so it knows which file it is whatever the agent says, and
/// `loft-heavy` removes its name once it has it open.
fn mark_path(id: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{COMMAND}-{id}"))
}

/// Job `id` ended: its place goes to the next one. Only its first end counts.
fn ended(state: &AppState, id: &str, how: &str, exit_code: Option<i32>, why: Option<String>) {
    {
        let mut q = state.heavy.queue();
        let Some(i) = q.live.iter().position(|l| l.job.id == id) else { return };
        let mut job = q.live.remove(i).job;
        (job.state, job.exit_code, job.ended_at) = (how.into(), exit_code, Some(now()));
        // A cancelled one has it already. A helper computer may have said it, however long.
        job.why = why.or(job.why).map(|w| w.chars().take(SHOWN).collect());
        save(state, &job);
    }
    // Still there when its command never ran, or didn't end.
    let _ = std::fs::remove_file(mark_path(id));
    let _ = std::fs::remove_dir_all(remote::aside(state, id));
    admit(state);
}

/// Cancels job `id`, telling its command `why`: it keeps its place until every process it started ended. False when it
/// neither waits nor runs.
fn cancel(state: &AppState, id: &str, why: &str) -> bool {
    let (running, file, tell) = {
        let mut q = state.heavy.queue();
        let Some(l) = q.at(id) else { return false };
        if std::mem::replace(&mut l.ending, true) {
            return true;
        }
        l.job.why = Some(why.into());
        let _ = l.tell.send(json!({ "cancelled": why }));
        if l.job.helper.is_some() {
            // The Helper Mac ends its processes and says when they are gone (remote.rs), unless it never heard of it, or
            // dropped off: then it ends them once it is back.
            let heard = l.link.sent && l.link.lost.is_none();
            drop(q);
            if heard { state.heavy.news.notify_waiters() } else { ended(state, id, "cancelled", None, None) }
            return true;
        }
        (l.job.state == "running", l.job.file, l.tell.clone())
    };
    let (state, id, why) = (state.clone(), id.to_string(), why.to_string());
    std::thread::spawn(move || {
        if running {
            let end = || {
                // Read each time: the command may tell its process meanwhile.
                let root = state.heavy.queue().at(&id).and_then(|l| l.job.root);
                os::end_tree(root, file, &id);
            };
            end();
            // The command may have been about to start its process: once it is gone (its connection closed), it can't.
            let since = std::time::Instant::now();
            while !tell.is_closed() && since.elapsed() < LEAVES {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            end();
        }
        ended(&state, &id, "cancelled", None, Some(why));
    });
    true
}

/// Cancels every heavy job of an agent whose run the user stops.
pub fn stop_agent(state: &AppState, agent_id: &str) {
    let ids: Vec<String> = state.heavy.queue().live.iter().filter(|l| l.job.agent_id == agent_id).map(|l| l.job.id.clone()).collect();
    for id in ids {
        cancel(state, &id, "the agent's run was stopped");
    }
}

/// The jobs the Loft before this one left waiting or running: what still runs of them is ended, and they show as
/// interrupted. Loft calls this as it starts. A Helper Mac stops its own once it calls (remote.rs).
pub fn interrupted(state: &AppState) {
    let mut left = vec![];
    for data in state.db.live_heavy_jobs().unwrap_or_default() {
        let Ok(mut job) = serde_json::from_str::<Job>(&data) else { continue };
        if job.state == "running" && job.helper.is_none() {
            left.push((job.root.filter(os::is_there), job.file, job.id.clone()));
        }
        let _ = std::fs::remove_file(mark_path(&job.id));
        let _ = std::fs::remove_dir_all(remote::aside(state, &job.id));
        job.state = "interrupted".into();
        job.why = Some("Loft stopped before it ended".into());
        job.ended_at = Some(now());
        save(state, &job);
    }
    for (root, file, id) in left {
        std::thread::spawn(move || os::end_tree(root, file, &id));
    }
}

// ---- what agents may run ------------------------------------------------

/// The command `loft-heavy` runs in `command`, a Bash call's text, or `command` itself: what the permission rules read.
/// Also `command` itself when the options have more in them than plain words, which could hide another command.
pub fn unwrapped(command: &str) -> &str {
    let command = command.trim();
    let Some(mut rest) = command.strip_prefix(COMMAND).filter(|r| r.starts_with(BLANK)).map(|r| r.trim_start_matches(BLANK)) else { return command };
    while rest.starts_with("--") {
        let Some((option, after)) = word(rest) else { return command };
        rest = after;
        if option == "--" {
            break;
        }
        if [ANY, GPU, QUICK].contains(&option) {
            continue;
        }
        if !OPTIONS.contains(&option.split('=').next().unwrap_or_default()) {
            return command;
        }
        if !option.contains('=') {
            let Some((_, after)) = word(rest) else { return command };
            rest = after;
        }
    }
    rest
}

/// Whether `command`, a Bash call's text, is a heavy job and Loft can't read which program it runs, as in parentheses or
/// braces: there is no rule to save for it.
pub fn unreadable(command: &str) -> bool {
    let heavy = |text: &str| {
        let first = text.trim_start_matches(|c: char| c.is_whitespace() || "({".contains(c)).split(|c: char| c.is_whitespace() || ";&|<>()".contains(c)).next().unwrap_or_default();
        first.replace(['"', '\'', '\\'], "").rsplit('/').next() == Some(COMMAND)
    };
    let runs = unwrapped(command);
    heavy(command) && (word(runs).is_none() || heavy(runs))
}

/// What ends a word for a shell, on one line. Other white space, like a no-break space, is part of the word.
const BLANK: [char; 2] = [' ', '\t'];

/// The first word of `text` as written, and the rest. None when it isn't a plain one, bare or in quotes.
fn word(text: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    let mut end = text.len();
    for (i, c) in text.char_indices() {
        match (quote, c) {
            (_, ';' | '&' | '|' | '<' | '>' | '(' | ')' | '$' | '`' | '\\' | '#' | '*' | '?' | '[' | '{') => return None,
            (_, c) if (c.is_whitespace() || c.is_control()) && !BLANK.contains(&c) => return None,
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, c) if BLANK.contains(&c) => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    (quote.is_none() && end > 0).then(|| (&text[..end], text[end..].trim_start_matches(BLANK)))
}

/// An agent's allow rules, with each one for a Bash command (`Bash(blender *)`) also for the same command as a heavy job.
/// Claude Code reads past `nohup` or `timeout` by itself, but doesn't know `loft-heavy`.
pub fn allowing(rules: Vec<String>) -> Vec<String> {
    let heavy: Vec<String> = rules.iter().filter_map(|r| Some(format!("Bash({COMMAND} {}", r.trim().strip_prefix("Bash(")?))).collect();
    [rules, heavy].concat()
}

/// Whether `loft-heavy` may run `program`, which a job of `a`'s with this `command` needs, to read its version. Nobody
/// approved one that only `--needs` names, so an allow rule must cover it. The command's own were approved with it.
fn may_run(a: &crate::db::Agent, command: &[String], program: &String) -> bool {
    let asks = json!({ "command": crate::processes::shell_line(&[program.clone(), VERSION.into()]) });
    a.permission_mode == "bypassPermissions" || os::own_programs(command).contains(program) || a.allowed_tools.iter().any(|r| crate::agents::rule_matches(r, "Bash", &asks))
}

/// The agent's deny rule that covers heavy command `words`. Claude Code, which doesn't know `loft-heavy`, lets it by.
fn denied<'a>(rules: &'a [String], words: &[String]) -> Option<&'a String> {
    // Also past the wrappers Claude Code reads past: `timeout 60 rm x` is `rm x`.
    let inner = crate::kill_guard::past_wrappers(words);
    let texts: Vec<String> = [words, &inner].into_iter().flat_map(|w| [w.join(" "), crate::processes::shell_line(w)]).collect();
    rules.iter().find(|r| {
        let Some(spec) = r.trim().strip_prefix("Bash(").and_then(|s| s.strip_suffix(')')) else { return false };
        // `Bash(rm:*)` is `Bash(rm *)`, which covers a bare `rm` too.
        let spec = spec.strip_suffix(":*").map_or(spec.to_string(), |s| format!("{s} *"));
        texts.iter().any(|t| covers(&spec, t) || spec.strip_suffix(" *").is_some_and(|s| covers(s, t)))
    })
}

/// Whether `spec`, in which `*` is any text, covers all of `text`.
fn covers(spec: &str, text: &str) -> bool {
    match spec.split_once('*') {
        None => spec == text,
        Some((head, rest)) => text.strip_prefix(head).is_some_and(|t| t.char_indices().map(|(i, _)| i).chain([t.len()]).any(|i| covers(rest, &t[i..]))),
    }
}

// ---- Loft's side ----------------------------------------------------------

/// What `loft-heavy` asks. While Loft updates, a new `loft-heavy` asks the old Loft: a field never changes its type, and a
/// new one has a default.
#[derive(Deserialize)]
pub struct Ask {
    command: Vec<String>,
    /// Where `loft-heavy` runs, which the paths below are from.
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    bring: Vec<String>,
    #[serde(default)]
    mac: Option<String>,
    #[serde(default)]
    any: bool,
    #[serde(default)]
    gpu: bool,
    #[serde(default)]
    quick: bool,
    /// The programs the job needs: the command's own ([`os::own_programs`]) and those it names. `loft-heavy` looks for
    /// them on this Mac, as only it has the agent's PATH, and says which are missing.
    #[serde(default)]
    needs: Vec<String>,
    #[serde(default)]
    lacks_here: bool,
    #[serde(default)]
    missing_here: Vec<String>,
}

/// What `ask` wants, with its paths from the agent's workspace `ws`, or why it can't have it: only what is in the
/// workspace is sent, and only there are results written.
fn wanted(ws: &Path, ask: &Ask) -> Result<Want, String> {
    let ws = crate::sys::canonical(ws).map_err(|e| format!("your workspace can't be read: {e}"))?;
    if let Some(p) = ask.needs.iter().find(|p| p.is_empty() || p.starts_with('-') || (p.contains('/') && !p.starts_with('/'))) {
        return Err(format!("--needs takes a program's name, like ffmpeg, or its whole path, and \"{p}\" is neither"));
    }
    if ask.any && ask.mac.is_some() {
        return Err(format!("--mac names the one computer the job may run on, and {ANY} allows them all: leave one out"));
    }
    if ask.quick {
        if ask.folder.is_some() || !ask.bring.is_empty() || ask.any {
            return Err(format!("{QUICK} runs a short command on one helper computer, with no files: leave out --folder, --bring and {ANY}, or leave out {QUICK} to run it as a heavy job"));
        }
        if ask.mac.is_none() {
            return Err(format!("{QUICK} needs --mac with the name of the helper computer to run it on. On this Mac, run the command without {COMMAND}"));
        }
    }
    let (needs, lacks_here, missing_here) = (ask.needs.clone(), ask.lacks_here, ask.missing_here.clone());
    let inside = |p: &Path| p.strip_prefix(&ws).ok().and_then(Path::to_str).map(String::from);
    let at = ask.cwd.as_deref().and_then(|c| crate::sys::canonical(c).ok());
    let cwd = at.as_deref().and_then(inside);
    let Some(folder) = &ask.folder else {
        if !ask.bring.is_empty() {
            return Err("--bring needs --folder: results come from the folder you send".into());
        }
        return Ok(Want { command: ask.command.clone(), cwd: cwd.unwrap_or_default(), needs, lacks_here, missing_here, ..Default::default() });
    };
    let (Some(at), Some(cwd)) = (at, cwd) else { return Err(format!("with --folder, run it from inside your workspace ({})", ws.display())) };
    let sent = crate::sys::canonical(at.join(folder)).ok().filter(|p| p.is_dir()).ok_or_else(|| format!("there is no folder {folder}"))?;
    let sent = inside(&sent).ok_or_else(|| format!("only a folder inside your workspace can be sent, and {folder} isn't"))?;
    let mut bring = vec![];
    for b in &ask.bring {
        // It may not be there yet: the folders on the way that are, are read as they really are.
        let given = at.join(b);
        let there = given.ancestors().find_map(|p| Some(crate::sys::canonical(p).ok()?.join(given.strip_prefix(p).ok()?)));
        let rel = there.as_deref().and_then(inside).filter(|r| files::under(r, &sent) && files::blocked(&ws, r).is_none());
        bring.push(rel.ok_or_else(|| format!("--bring names what is inside the folder you send, and {b} isn't"))?);
    }
    Ok(Want { command: ask.command.clone(), cwd, folder: Some(sent), bring, needs, lacks_here, missing_here, ..Default::default() })
}

/// Why an agent on Codex can't have what `ask` wants: its heavy jobs run on this Mac, `here`.
fn only_here(here: &str, ask: &Ask) -> Result<(), String> {
    let elsewhere = ask.mac.as_ref().is_some_and(|m| m.trim().to_lowercase() != here.to_lowercase());
    if elsewhere || ask.any || ask.quick || ask.folder.is_some() || !ask.bring.is_empty() {
        return Err(format!("an agent on Codex runs its heavy jobs only on this Mac, {here}, so leave out --folder, --bring, --mac, {QUICK} and {ANY}"));
    }
    Ok(())
}

/// The Mac or other computer called `name`, as it is written, or why there is none: this one (`here`) or a helper.
fn named(state: &AppState, here: &str, name: &str) -> Result<String, String> {
    let macs: Vec<String> = std::iter::once(here.to_string()).chain(state.db.helper_macs().unwrap_or_default().into_iter().map(|m| m.name)).collect();
    macs.iter().find(|m| m.to_lowercase() == name.trim().to_lowercase()).cloned().ok_or_else(|| format!("there is no computer called {name}. There is: {}", macs.join(", ")))
}

/// A job's place, from when it is asked for until its command is gone: dropped with the answer to `loft-heavy`, whose
/// connection closed. A job that didn't end by then was stopped.
struct Seat {
    state: AppState,
    id: String,
}

impl Drop for Seat {
    fn drop(&mut self) {
        cancel(&self.state, &self.id, "its command was stopped");
    }
}

/// `POST /heavy/{agent id} {command}`: `loft-heavy` asks for a place. The answer stays open until the job ends, one JSON
/// line at a time: `{place, of, mac, any, held}` each time its place in the queue changed (`mac`: the one it waits for, none
/// for any Mac, or any computer with `any`; `held`: `away` when that Mac isn't connected, or `paused`, or `lacks` when no
/// computer there now has what it needs, or `rent` when Loft rents one for that), `{note}`, `{start: <job id>, mac, file, there}` when it may run,
/// its processes marked with that file ([`os::mark`]), and `{cancelled: <why>}`, or `{failed: <why>}` when the Mac it asked
/// for was removed, or no computer has what it needs; or only `{refused: <why>}`. With `there` it runs on a Helper
/// Mac, and the lines after are remote.rs's.
pub async fn ask_route(State(state): State<AppState>, UrlPath(agent_id): UrlPath<String>, Json(ask): Json<Ask>) -> Result<axum::body::Body, ApiError> {
    use futures::StreamExt;
    let a = state.db.get_agent(&agent_id)?.ok_or_else(not_found)?;
    // `loft-heavy` may run a program the job needs, to read its version.
    let versions = ask.needs.iter().map(|p| vec![p.clone(), VERSION.into()]);
    if let Some(rule) = std::iter::once(ask.command.clone()).chain(versions).find_map(|words| denied(&a.disallowed_tools, &words)) {
        return Ok(line(&json!({ "refused": format!("Loft didn't run this: your permission rules deny it ({rule}).") })).into());
    }
    let asks = ask.needs.iter().filter(|p| may_run(&a, &ask.command, p)).cloned().collect();
    let ws = crate::agents::workspace(&state, &a.id);
    let codex = a.harness() == crate::harness::CODEX;
    let (st, mac, any, gpu, quick) = (state.clone(), ask.mac.clone(), ask.any, ask.gpu, ask.quick);
    let read = move || {
        let here = mac_name();
        let only = if codex {
            only_here(&here, &ask)?;
            None
        } else {
            mac.map(|name| named(&st, &here, &name)).transpose()?
        };
        let asked = match &only {
            Some(only) if *only != here => st.db.helper_macs().unwrap_or_default().into_iter().find(|m| m.name == *only).map_or(HERE.into(), |m| m.id),
            None if ask.any => ANY_COMPUTER.into(),
            None if ask.folder.is_some() => ANY_MAC.into(),
            _ => HERE.to_string(),
        };
        if quick && only.as_ref() == Some(&here) {
            return Err(format!("{QUICK} is for a helper computer, and {here} is this Mac: run the command without {COMMAND}"));
        }
        // The workspace is there once the agent ran.
        let _ = std::fs::create_dir_all(&ws);
        Ok::<_, String>((Want { asks, ..wanted(&ws, &ask)? }, only, asked, here))
    };
    let (want, only, asked, mac) = match tokio::task::spawn_blocking(read).await.map_err(anyhow::Error::from)? {
        Ok(w) => w,
        Err(why) => return Ok(line(&json!({ "refused": format!("Not run: {why}.") })).into()),
    };
    let id = uuid::Uuid::new_v4().to_string();
    let file = os::make_mark(&mark_path(&id));
    let job = Job {
        id,
        agent_id: a.id,
        agent_name: a.name,
        group: a.group,
        command: crate::processes::shell_line(&want.command).chars().take(SHOWN).collect(),
        mac,
        only,
        any,
        gpu,
        quick,
        helper: None,
        state: "waiting".into(),
        asked_at: now(),
        started_at: None,
        ran_at: None,
        ended_at: None,
        exit_code: None,
        why: None,
        root: None,
        file,
    };
    save(&state, &job);
    let (tell, told) = unbounded_channel();
    let seat = Seat { state: state.clone(), id: job.id.clone() };
    let link = remote::Link::default();
    let unread = link.unread.clone();
    state.heavy.queue().live.push(Live { job, want, tell, told: (0, None), ending: false, link, left: vec![], rented: false, card: gpu, asked, chosen: None, codex });
    admit(&state);
    let lines = tokio_stream::wrappers::UnboundedReceiverStream::new(told).map(move |v| {
        let _ = &seat;
        unread.fetch_sub(remote::weight(&v), std::sync::atomic::Ordering::Relaxed);
        Ok::<_, std::convert::Infallible>(line(&v))
    });
    Ok(axum::body::Body::from_stream(lines))
}

fn line(v: &Value) -> String {
    format!("{v}\n")
}

/// What `loft-heavy` tells about its job: the process it started, then how that ended.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Report {
    Pid(i32),
    Code(i32),
}

/// `POST /heavy/{agent id}/{job} {pid} | {code}`.
pub async fn report_route(State(state): State<AppState>, UrlPath((agent_id, id)): UrlPath<(String, String)>, Json(report): Json<Report>) -> ApiResult<Value> {
    if !state.heavy.queue().at(&id).is_some_and(|l| l.job.agent_id == agent_id && l.job.state == "running" && l.job.helper.is_none()) {
        return Err(not_found());
    }
    match report {
        Report::Pid(pid) => {
            // Loft ends this process when the job is cancelled: only ever one of the agent's.
            let (storage, agent) = (state.cfg.storage_dir.clone(), agent_id.clone());
            let root = tokio::task::spawn_blocking(move || crate::processes::owns(&storage, &agent, pid).then(|| os::root(pid)).flatten()).await.ok().flatten();
            if let (Some(root), Some(l)) = (root, state.heavy.queue().at(&id)) {
                l.job.root = Some(root);
                save(&state, &l.job);
            }
        }
        // A cancelled job's end is the cancel's to tell, once all its processes ended.
        Report::Code(code) => {
            if !state.heavy.queue().at(&id).is_some_and(|l| l.ending) {
                ended(&state, &id, "finished", Some(code), None);
            }
        }
    }
    Ok(Json(json!({ "ok": true })))
}

/// `GET /api/heavy-jobs`: this Mac's name (`mac`), how many run at once on it (`at_once`), the jobs `running`, those
/// `waiting` in the order they start, and the last ones that ended (`finished`, latest first), each a [`Job`]; and the
/// Helper Macs (`helpers`) and the Macs that ask to be one (`asks`), as [`crate::helpers::lists`] gives them, and the line
/// that takes the helper off a Mac (`remove_line`); and what Loft rents (`rent`, [`crate::helpers::rent::view`]). One that
/// waits also says where it may run now (`to`) and where the user can move it (`moves`, each a [`Move`]).
pub async fn list_route(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Value> {
    crate::guard::same_site_read(&headers)?;
    let ended: Vec<Value> = state.db.ended_heavy_jobs(LISTED)?.iter().filter_map(|d| serde_json::from_str(d).ok()).map(shown).collect();
    let mac = tokio::task::spawn_blocking(mac_name).await.unwrap_or_default();
    let (helpers, asks) = crate::helpers::lists(&state)?;
    let rent = crate::helpers::rent::view(&state)?;
    let (all, at_once) = (state.db.helper_macs()?, state.settings.get().heavy_jobs);
    let q = state.heavy.queue();
    let ready = crate::helpers::ready(&state);
    let running: Vec<Value> = q.live.iter().filter(|l| l.job.state == "running").map(|l| l.job.json()).collect();
    let waits = |id: &String| {
        let l = q.live.iter().find(|l| l.job.id == *id)?;
        let mut job = l.job.json();
        (job["to"], job["moves"]) = (json!(l.to()), json!(moves(&q, &all, &ready, at_once as usize, l)));
        Some(job)
    };
    let waiting: Vec<Value> = q.waiting().iter().filter_map(waits).collect();
    Ok(Json(json!({ "mac": mac, "at_once": at_once, "running": running, "waiting": waiting, "finished": ended, "helpers": helpers, "asks": asks, "rent": rent, "remove_line": crate::helpers::REMOVE_LINE })))
}

/// `POST /api/heavy-jobs/{id}/cancel`: the user cancels a job that waits or runs, and hears back once it
/// ended with every process it started. 409 for one that ended before.
pub async fn cancel_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult<Value> {
    if !cancel(&state, &id, "the user cancelled it") {
        return Err(ApiError(StatusCode::CONFLICT, "This heavy job isn't waiting or running, so there's nothing to cancel.".into()));
    }
    while state.heavy.queue().at(&id).is_some() {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct MoveTo {
    to: String,
}

/// `POST /api/heavy-jobs/{id}/move {to}`: the user moves a job that waits to another place of its [`moves`]. It keeps its turn,
/// and its command is told. 409 for one that no longer waits, or that can't go there.
pub async fn move_route(State(state): State<AppState>, UrlPath(id): UrlPath<String>, Json(MoveTo { to }): Json<MoveTo>) -> ApiResult<Value> {
    let refused = |why: String| ApiError(StatusCode::CONFLICT, why);
    {
        let mut q = state.heavy.queue();
        // Read with the queue locked, as `admit` does.
        let (all, here) = (state.db.helper_macs()?, state.settings.get().heavy_jobs as usize);
        let job = q.live.iter().find(|l| l.job.id == id && l.job.state == "waiting" && !l.job.quick && !l.ending).ok_or_else(|| refused("It no longer waits, so it stays as it is.".into()))?;
        let there = moves(&q, &all, &crate::helpers::ready(&state), here, job).into_iter().find(|m| m.to == to).ok_or_else(|| refused("There is no such computer to move it to.".into()))?;
        if let Some(no) = there.no {
            return Err(refused(format!("It can't go to {}. {no}.", there.name)));
        }
        let Some(l) = q.at(&id).filter(|l| l.to() != to) else { return Ok(Json(json!({ "ok": true }))) };
        l.job.any = to == ANY_COMPUTER;
        l.job.only = (![ANY_MAC, ANY_COMPUTER].contains(&to.as_str())).then(|| there.name.clone());
        // Told anew what it waits for.
        (l.chosen, l.told) = (Some(to), (0, None));
        save(&state, &l.job);
        let _ = l.tell.send(json!({ "note": format!("The user moved this heavy job to {}.", there.name) }));
    }
    admit(&state);
    Ok(Json(json!({ "ok": true })))
}

/// This Mac's name, as its user sees it in System Settings.
fn mac_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let out = crate::sys::command("/usr/sbin/scutil").args(["--get", "ComputerName"]).output().ok().filter(|o| o.status.success());
        out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(crate::sys::hostname)
    })
    .clone()
}

// ---- the agent's side: `loft-heavy <command>` ------------------------------

pub use os::{cli, own_pids};

#[cfg(unix)]
mod os {
    use std::collections::HashSet;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::path::{Path, PathBuf};
    use std::process::{Stdio, exit};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::helper::NICE;
    use super::{ANY, COMMAND, File, GPU, MARK, QUICK, Root, URL_VAR, VERSION};
    use crate::ci_usage::MARK_FD;
    use crate::ci_usage::os::{Proc, changed, environ, open_as, related, table};

    /// How long a job's processes get to exit after SIGTERM, before SIGKILL.
    const GRACE: Duration = Duration::from_secs(5);

    /// The exit code of a job that was stopped before its command ran: SIGTERM's.
    const STOPPED: i32 = 128 + libc::SIGTERM;

    /// How long a program gets to say its version.
    const SAYS: Duration = Duration::from_secs(5);

    const USAGE: &str = "usage: loft-heavy [--folder <folder> [--bring <path>]...] [--mac <name> | --any-computer] [--gpu] [--needs <program>]... <command> [arguments]
       loft-heavy --quick --mac <name> <command> [arguments]
Runs a long, heavy command when a Mac has room for it.
  --folder  the folder it needs: with it, the command may run on a Helper Mac, on a copy of the folder
  --bring   a file or folder it makes in there, to bring back; may be given again
  --mac     the one Mac, or Linux computer, it may run on, by name
  --needs   a program it needs besides the command's own; may be given again
  --any-computer  it may run on any computer, a Linux one too; without it, only on a Mac
  --gpu     it is faster with a graphics card: it goes to a computer with one first, and runs without when none has room
  --quick   it takes seconds: it starts at once on the helper computer --mac names, and is stopped after 60 seconds";

    /// Takes `loft-heavy`'s own options off the front of `args`: what it asks Loft, or None when they are wrong.
    pub(super) fn options(args: &mut Vec<String>) -> Option<Value> {
        let (mut folder, mut bring, mut mac, mut needs, mut any, mut gpu, mut quick) = (None, vec![], None, vec![], false, false, false);
        while args.first().is_some_and(|a| a.starts_with("--")) {
            let option = args.remove(0);
            if option == "--" {
                break;
            }
            if option == ANY {
                any = true;
                continue;
            }
            if option == GPU {
                gpu = true;
                continue;
            }
            if option == QUICK {
                quick = true;
                continue;
            }
            let (name, value) = match option.split_once('=') {
                Some((name, value)) => (name, value.to_string()),
                None if args.is_empty() => return None,
                None => (option.as_str(), args.remove(0)),
            };
            match name {
                "--folder" => folder = Some(value),
                "--bring" => bring.push(value),
                "--mac" => mac = Some(value),
                "--needs" => needs.push(value),
                _ => return None,
            }
        }
        needs.extend(own_programs(args));
        let mut named = std::collections::HashSet::new();
        needs.retain(|p| named.insert(p.clone()));
        let missing_here: Vec<&String> = needs.iter().filter(|p| here(p).is_none()).collect();
        Some(json!({ "folder": folder, "bring": bring, "mac": mac, "any": any, "gpu": gpu, "quick": quick, "needs": needs, "lacks_here": !missing_here.is_empty(), "missing_here": missing_here, "cwd": std::env::current_dir().ok() }))
    }

    /// The programs `command` itself names: its first word, and what that runs when it is a wrapper (`env SEED=4 blender`).
    /// Not one at a path from the folder it runs in, which comes with that folder.
    pub(super) fn own_programs(command: &[String]) -> Vec<String> {
        let inner = crate::kill_guard::past_wrappers(command);
        let mut own: Vec<String> = command.first().into_iter().chain(inner.first().filter(|_| command.ends_with(&inner))).cloned().collect();
        own.dedup();
        own.retain(|p| p.starts_with('/') || !(p.is_empty() || p.starts_with('-') || p.contains(['/', '='])));
        own
    }

    /// Where `program`, a name or a whole path, is with this `path`, a PATH.
    pub(super) fn find(program: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
        let runs = |f: &PathBuf| f.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
        if program.starts_with('/') {
            return Some(program.into()).filter(runs);
        }
        std::env::split_paths(path).map(|dir| dir.join(program)).find(runs)
    }

    fn here(program: &str) -> Option<PathBuf> {
        find(program, &std::env::var_os("PATH").unwrap_or_default())
    }

    /// What to tell the agent about `program`, which Helper Mac `mac` lacks. Only one that `runs` is run, for its version.
    fn lacking(program: &str, mac: &str, runs: bool) -> String {
        let (has, same) = match here(program) {
            None => ("This Mac doesn't have it either.".into(), ""),
            Some(_) if !runs => (format!("This Mac has it, but none of your permission rules allows `{program} {VERSION}`, so its version wasn't read."), ", in the same version as here"),
            Some(at) => match version(&at) {
                Some(v) => (format!("This Mac has: {v}."), ", in the same version as here"),
                None => ("This Mac has it, but its version couldn't be read.".into(), ", in the same version as here"),
            },
        };
        format!("{mac} has no {program}. {has} To run the next job there, install it{same}: {COMMAND} --mac {} <install command>", crate::processes::shell_line(&[mac.into()]))
    }

    /// The line in which the program at `at` says its version, if it does.
    pub(super) fn version(at: &Path) -> Option<String> {
        let mut c = crate::sys::command(at).arg(VERSION).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn().ok()?;
        let (out, err) = (c.stdout.take()?, c.stderr.take()?);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for from in [Box::new(out) as Box<dyn Read + Send>, Box::new(err)] {
                let mut said = vec![];
                let _ = from.take(16 * 1024).read_to_end(&mut said);
                if let Some(v) = version_in(&String::from_utf8_lossy(&said)) {
                    let _ = tx.send(v);
                    return;
                }
            }
        });
        let said = rx.recv_timeout(SAYS).ok();
        // One that did something else than say its version isn't left running.
        // SAFETY: no pointers.
        unsafe { libc::killpg(c.id() as i32, libc::SIGKILL) };
        let _ = c.wait();
        said
    }

    /// The first line of `said` with a number like `4.2` in it.
    pub(super) fn version_in(said: &str) -> Option<String> {
        let numbered = |l: &&str| l.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit());
        said.lines().find(numbered).map(|l| l.trim().chars().filter(|c| !c.is_control()).take(100).collect())
    }

    /// Runs as `loft-heavy`. Outside an agent, or in a heavy job already (which has its place), it only runs the command.
    pub fn cli() -> ! {
        let mut args: Vec<String> = std::env::args().skip(2).collect();
        let options = options(&mut args);
        let Some((options, program)) = options.zip(args.first().filter(|a| !a.starts_with('-'))) else {
            eprintln!("{USAGE}");
            exit(2);
        };
        let mut command = crate::sys::command(program);
        command.args(&args[1..]);
        let url = match std::env::var(URL_VAR) {
            Ok(url) if std::env::var_os(MARK).is_none() => url,
            _ => cant_run(program, &command.exec()),
        };
        let mut wants = options;
        wants["command"] = json!(args);
        let mut lines = match ask(&url, &wants.to_string()) {
            Ok(lines) => lines,
            Err(e) => {
                eprintln!("{COMMAND}: not run: Loft, which gives heavy jobs their turn, didn't answer ({e}).");
                exit(1);
            }
        };
        let (id, mac, path) = loop {
            let Some(v) = next(&mut lines) else {
                eprintln!("{COMMAND}: not run: Loft stopped while this job waited. Run it again.");
                exit(STOPPED);
            };
            let mac = v["mac"].as_str().unwrap_or_default().to_string();
            if v["there"] == true {
                follow(&mut lines, &mac);
                continue;
            }
            if let Some(note) = v["note"].as_str() {
                eprintln!("{note}");
            }
            if let Some(id) = v["start"].as_str() {
                break (id.to_string(), mac, v["file"].as_str().unwrap_or_default().to_string());
            }
            if let Some(place) = v["place"].as_u64() {
                let of = &v["of"];
                match v["held"].as_str() {
                    Some("lacks") => eprintln!("No computer connected to Loft now has all this heavy job needs. It waits for one that is paused, away or updating: place {place} of {of} in the queue."),
                    Some("rent") => eprintln!("No computer connected to Loft has all this heavy job needs. It waits for one that Loft rents: place {place} of {of} in the queue."),
                    Some(held) => {
                        let why = if held == "paused" { "is paused in Loft" } else { "isn't connected to Loft now" };
                        eprintln!("{mac} {why}. This heavy job waits for it: place {place} of {of} in the queue.");
                    }
                    None => {
                        let any = if v["any"] == true { "any computer" } else { "any Mac" };
                        let mac = if mac.is_empty() { any } else { &mac };
                        eprintln!("Waiting for room on {mac}: place {place} of {of} in the queue of heavy jobs.");
                    }
                }
            } else if let Some(why) = v["refused"].as_str() {
                eprintln!("{why}");
                exit(126);
            } else if let Some(why) = v["cancelled"].as_str() {
                eprintln!("Not run: {why}.");
                exit(STOPPED);
            } else if let Some(why) = v["failed"].as_str() {
                eprintln!("Not run: {why}.");
                exit(1);
            }
        };

        let started = Instant::now();
        // The run and its end, told to Loft. It may be gone, which the lines below tell.
        let tell = |report: Value| drop(crate::processes::post(&format!("{url}/{id}"), &report.to_string()));
        // SAFETY: a system call only.
        unsafe {
            command.process_group(0).pre_exec(|| {
                libc::nice(NICE);
                Ok(())
            })
        };
        let file = mark(&mut command, &id, Path::new(&path));
        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(e) => {
                tell(json!({ "code": exit_code(&e) }));
                cant_run(program, &e)
            }
        };
        let root = root(child.id() as i32);
        // Why the job was stopped; held while its processes are ended.
        let stopped: Arc<Mutex<Option<String>>> = Default::default();
        let done = Arc::new(AtomicBool::new(false));
        std::thread::spawn({
            let (id, stopped, done) = (id.clone(), stopped.clone(), done.clone());
            move || {
                let why = next(&mut lines).and_then(|v| Some(v["cancelled"].as_str()?.to_string())).unwrap_or_else(|| "Loft stopped or restarted, run it again".into());
                let mut stopped = stopped.lock().unwrap();
                // Once the command ended, what it left running is as it would be without Loft.
                if !done.load(Ordering::SeqCst) {
                    *stopped = Some(why);
                    end_tree(root, file, &id);
                }
            }
        });
        tell(json!({ "pid": child.id() }));
        let status = child.wait();
        done.store(true, Ordering::SeqCst);
        let stopped = stopped.lock().unwrap().take();
        let mut code = status.map_or(1, |s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)));
        if stopped.is_some() && code == 0 {
            // It ended cleanly when asked to stop, but its work isn't done.
            code = STOPPED;
        }
        tell(json!({ "code": code }));
        let took = took(started.elapsed());
        match stopped {
            Some(why) => eprintln!("Stopped on {mac} after {took}: {why}."),
            None => eprintln!("Ran on {mac} in {took}"),
        }
        exit(code)
    }

    /// Shows what a job on Helper Mac `mac` says, as if it ran here, and ends as it does. Returns when the job is to start
    /// again on another Mac.
    fn follow(lines: &mut Lines, mac: &str) {
        let started = Instant::now();
        let took = || took(started.elapsed());
        loop {
            let Some(v) = next(lines) else {
                eprintln!("Stopped on {mac} after {}: Loft stopped or restarted, run it again.", took());
                exit(STOPPED);
            };
            let bytes = |name: &str| v[name].as_str().and_then(|b| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b).ok());
            let shown = match (bytes("out"), bytes("err")) {
                (Some(b), _) => std::io::stdout().write_all(&b).and_then(|_| std::io::stdout().flush()),
                (_, Some(b)) => std::io::stderr().write_all(&b),
                _ => Ok(()),
            };
            if shown.is_err() {
                // Nobody reads it any more, which ends a command here too. Loft stops the job as this goes.
                exit(128 + libc::SIGPIPE);
            }
            for program in v["lacks"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                eprintln!("{}", lacking(program, mac, v["asks"].as_array().is_some_and(|a| a.iter().any(|p| p == program))));
            }
            if let Some(note) = v["note"].as_str() {
                eprintln!("{note}");
            }
            if v["again"] == true {
                return;
            }
            if let Some(why) = v["cancelled"].as_str() {
                eprintln!("Stopped on {mac} after {}: {why}.", took());
                exit(STOPPED);
            }
            if let Some(why) = v["failed"].as_str() {
                eprintln!("Failed on {mac} after {}: {why}.", took());
                exit(1);
            }
            if let Some(code) = v["code"].as_i64() {
                eprintln!("Ran on {mac} in {}", took());
                exit(code as i32);
            }
        }
    }

    /// The exit code a shell gives for a program it can't run.
    fn exit_code(e: &std::io::Error) -> i32 {
        if e.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 }
    }

    fn cant_run(program: &str, e: &std::io::Error) -> ! {
        eprintln!("{COMMAND}: {program}: {e}");
        exit(exit_code(e))
    }

    type Lines = BufReader<std::net::TcpStream>;

    /// Asks Loft for a place: its answer, line by line for as long as the job is under way. HTTP/1.0, so the lines come
    /// as they are, not in chunks.
    fn ask(url: &str, body: &str) -> anyhow::Result<Lines> {
        let mut s = crate::processes::open_post(url, body, "HTTP/1.0")?;
        s.flush()?;
        let mut lines = BufReader::new(s);
        let (mut status, mut head) = (String::new(), String::new());
        lines.read_line(&mut status)?;
        anyhow::ensure!(status.split_whitespace().nth(1) == Some("200"), "{}", status.trim());
        while lines.read_line(&mut head)? > 2 {
            head.clear();
        }
        Ok(lines)
    }

    /// Loft's next line. None once it closed the connection, or is gone.
    fn next(lines: &mut Lines) -> Option<Value> {
        let mut l = String::new();
        lines.read_line(&mut l).ok().filter(|n| *n > 0)?;
        serde_json::from_str(&l).ok()
    }

    /// "12 s", "4 min", "1 h 5 min".
    pub(super) fn took(d: Duration) -> String {
        match d.as_secs() {
            s @ 0..60 => format!("{s} s"),
            s @ 60..3600 => format!("{} min", s / 60),
            s => format!("{} h {} min", s / 3600, s % 3600 / 60),
        }
    }

    // ---- a job's processes ------------------------------------------------

    /// Has `command`, which starts in a process group of its own, start job `id`: marked, so what leaves that group and its parent
    /// (a daemon) is still known as the job's. The mark is the job's id in the environment, and the file Loft
    /// made for it at `path` ([`make_mark`]) open as [`MARK_FD`], which it returns: macOS hides the environment of its own
    /// programs, and some programs close every file they inherit.
    pub(super) fn mark(command: &mut std::process::Command, id: &str, path: &Path) -> Option<File> {
        command.env(MARK, id);
        let f = std::fs::File::open(path).ok()?;
        // Its name isn't needed: it is there for as long as one of them has it open.
        let _ = std::fs::remove_file(path);
        let file = known(&f.metadata().ok()?);
        // SAFETY: dup2 only, on a file the command keeps open.
        unsafe { command.pre_exec(move || if libc::dup2(f.as_raw_fd(), MARK_FD) == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
        Some(file)
    }

    /// Makes the file that marks a job's processes.
    pub(super) fn make_mark(path: &Path) -> Option<File> {
        std::fs::File::create_new(path).and_then(|f| f.metadata()).ok().map(|m| known(&m))
    }

    fn known(m: &std::fs::Metadata) -> File {
        (m.ino(), changed(m.mtime(), m.mtime_nsec()))
    }

    /// The file that marks `pid`, as [`known`] has it.
    fn mark_of(pid: i32) -> Option<File> {
        open_as(pid, MARK_FD).map(|(_, ino, changed)| (ino, changed))
    }

    pub(super) fn root(pid: i32) -> Option<Root> {
        table()?.into_iter().find(|p| p.pid == pid && p.pgid == pid).map(|p| Root { pid, start: p.start })
    }

    /// Whether `root` still runs, and isn't another process given its PID since.
    pub(super) fn is_there(root: &Root) -> bool {
        self::root(root.pid).as_ref() == Some(root)
    }

    /// The processes of job `id`: its first one's process group, those that have its [`mark`], and what any of them
    /// started.
    fn tree(root: Option<Root>, file: Option<File>, id: &str) -> Vec<Proc> {
        let table = table().unwrap_or_default();
        let env = format!("{MARK}={id}");
        let marked = |p: &Proc| environ(p.pid).is_some_and(|e| e.split(|b| *b == 0).any(|v| v == env.as_bytes())) || (file.is_some() && mark_of(p.pid) == file);
        let mut pids: HashSet<i32> = table.iter().filter(|p| root.is_some_and(|r| p.pgid == r.pid && p.start >= r.start) || marked(p)).map(|p| p.pid).collect();
        // SAFETY: no pointers.
        related(&mut pids, &table, unsafe { libc::getpgrp() });
        table.into_iter().filter(|p| pids.contains(&p.pid) && p.pid != std::process::id() as i32).collect()
    }

    /// The processes of the heavy job this process is part of, but itself.
    pub fn own_pids() -> HashSet<i32> {
        let Ok(id) = std::env::var(MARK) else { return HashSet::new() };
        tree(None, mark_of(std::process::id() as i32), &id).into_iter().map(|p| p.pid).collect()
    }

    /// Ends every process of job `id` ([`tree`]): SIGTERM, then SIGKILL for those left after [`GRACE`]. Returns once none
    /// is left.
    pub(super) fn end_tree(root: Option<Root>, file: Option<File>, id: &str) {
        let since = Instant::now();
        let mut asked = HashSet::new();
        loop {
            let left = tree(root, file, id);
            if left.is_empty() || since.elapsed() > GRACE * 2 {
                return;
            }
            for p in left {
                let kill = since.elapsed() > GRACE;
                // One it starts while it ends is asked too.
                if kill || asked.insert((p.pid, p.start)) {
                    // SAFETY: no pointers.
                    unsafe { libc::kill(p.pid, if kill { libc::SIGKILL } else { libc::SIGTERM }) };
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Windows has no heavy jobs.
#[cfg(not(unix))]
mod os {
    use super::{File, Root};

    pub fn cli() -> ! {
        eprintln!("{}: heavy jobs need a Mac.", super::COMMAND);
        std::process::exit(1)
    }

    pub fn own_pids() -> std::collections::HashSet<i32> {
        Default::default()
    }

    pub(super) fn make_mark(_: &std::path::Path) -> Option<File> {
        None
    }

    pub(super) fn root(_: i32) -> Option<Root> {
        None
    }

    pub(super) fn is_there(_: &Root) -> bool {
        false
    }

    pub(super) fn end_tree(_: Option<Root>, _: Option<File>, _: &str) {}

    pub(super) fn own_programs(_: &[String]) -> Vec<String> {
        vec![]
    }
}

#[cfg(test)]
pub(crate) mod tests;
