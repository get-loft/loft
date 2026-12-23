//! How much was written to the disk Loft's data is on (#1271, #854), for the This Mac menu, Settings → Disk and a Needs
//! you item. Disk writes are what wear an SSD out: Loft once wrote 3.4 TB of SQLite temp files in two weeks (#1269), and
//! nothing showed it.
//!
//! The number is the whole disk's, whatever program wrote it, from the system's own counter (disk_counters.rs), and it
//! is exact. Its parts are Loft (its process and those it starts), the agents (the processes in their sessions,
//! processes.rs; on Windows, in their jobs), the Loft CI of each project (the processes of its CI runs' commands and of
//! the git that readies its checkout, loft_ci.rs), and the rest as not attributed: a service that runs outside Loft,
//! like a local database, is there whoever uses it. A process counts for whoever started it ([`owners`]).
//!
//! The parts are approximate: every [`INTERVAL`] Loft reads each process's bytes written since it started and counts
//! the difference from the reading before (one seen for the first time counts its whole total), so what a process
//! writes after the last reading before it exits is missed. The first reading only sets the baseline.
//!
//! The history is a total per 5 minutes for the last 8 days, by which a day and the last 24 hours are added up. It is
//! saved every 5 minutes with the disk's counter as last read, so it outlives a restart, and what was written while
//! Loft wasn't running still counts, as not attributed. Loft never holds work for it: past Settings → Disk's line it
//! only warns.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use chrono::{DateTime, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::disk_counters::{self, Disk, Io, Row};
use crate::loft_ci::Root;
use crate::state::AppState;

/// Short enough to see most of what a build or a test of a few seconds writes. Loft reads this often idle too, so a
/// reading must stay cheap: it opens no file it doesn't need, and starts no process.
pub const INTERVAL: Duration = Duration::from_secs(2);
/// The seconds each total of the history covers: every time zone's midnight falls between two of them.
const SLOT: i64 = 5 * 60;
/// The totals in 24 hours.
const DAY_SLOTS: i64 = 24 * 3600 / SLOT;
/// The days the history keeps: the last 7 whole, and today.
const KEEP_DAYS: i64 = 8;
/// The days Settings → Disk lists, today included.
const SHOWN_DAYS: usize = 7;
/// The agents the breakdown names.
const TOP_AGENTS: usize = 5;
/// The line for a disk whose size the system doesn't say, in GB: half of a 500 GB one.
const LINE_GB: u32 = 250;

/// Who wrote: Loft, an agent (by id) or the Loft CI of a project (by name).
#[derive(Debug, Clone, PartialEq)]
pub enum Owner {
    Loft,
    Agent(String),
    LoftCi(String),
}

/// One process's counter, and who it works for.
#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: i32,
    pub io: Io,
    pub owner: Owner,
}

/// One reading of the counters.
#[derive(Debug, Default)]
pub struct Reading {
    pub procs: Vec<Proc>,
    /// The whole disk's, when it can be read.
    pub disk: Option<Disk>,
    /// Whether a process's counter takes in its children's once they end ([`disk_counters::PARENT_ADDS_CHILDREN`]).
    pub adds_children: bool,
}

/// The disk's counter as last read, saved with the history: the next reading counts from it, also after a restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Last {
    /// When it was read, in seconds since 1970.
    at: i64,
    name: String,
    size: Option<u64>,
    written: u64,
    /// The run of the machine it was read in ([`Disk::boot`]). None too when saved by a Loft from before it was kept.
    #[serde(default)]
    boot: Option<String>,
    /// When the history started: Loft's first reading ever.
    since: i64,
}

/// What was written in a stretch of time: the disk's total, and the parts Loft knows.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Writes {
    pub total: u64,
    pub loft: u64,
    pub agents: BTreeMap<String, u64>,
    /// By project.
    pub loft_ci: BTreeMap<String, u64>,
}

impl Writes {
    pub fn agents_total(&self) -> u64 {
        self.agents.values().sum()
    }

    pub fn loft_ci_total(&self) -> u64 {
        self.loft_ci.values().sum()
    }

    /// What Loft can tell the writer of.
    fn parts(&self) -> u64 {
        self.loft + self.agents_total() + self.loft_ci_total()
    }

    /// What no part accounts for: other programs, services outside Loft, swap.
    pub fn unattributed(&self) -> u64 {
        self.total.saturating_sub(self.parts())
    }

    /// Every agent that wrote, most first.
    pub fn top(&self) -> Vec<(&str, u64)> {
        Self::most(&self.agents)
    }

    /// Every project whose Loft CI wrote, most first.
    pub fn projects(&self) -> Vec<(&str, u64)> {
        Self::most(&self.loft_ci)
    }

    fn most(part: &BTreeMap<String, u64>) -> Vec<(&str, u64)> {
        let mut top: Vec<(&str, u64)> = part.iter().filter(|a| *a.1 > 0).map(|(id, b)| (id.as_str(), *b)).collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        top
    }

    fn sum<'a>(slots: impl Iterator<Item = &'a Writes>) -> Writes {
        let mut w = Writes::default();
        for s in slots {
            w.total += s.total;
            w.loft += s.loft;
            for (id, b) in &s.agents {
                *w.agents.entry(id.clone()).or_default() += b;
            }
            for (project, b) in &s.loft_ci {
                *w.loft_ci.entry(project.clone()).or_default() += b;
            }
        }
        // The total is the exact number. The parts can pass it (Linux counts a write before it reaches the disk, Windows
        // what a process sent anywhere): then they share it.
        let parts = w.parts();
        if parts > w.total {
            let share = |b: u64| (b as u128 * w.total as u128 / parts as u128) as u64;
            w.loft = share(w.loft);
            w.agents.values_mut().chain(w.loft_ci.values_mut()).for_each(|b| *b = share(*b));
        }
        w
    }
}

#[derive(Default)]
pub struct Monitor {
    /// The last reading's processes, by (pid, start).
    procs: HashMap<(i32, u64), Proc>,
    /// Whether the processes were read since Loft started: the first reading is their baseline.
    read: bool,
    last: Option<Last>,
    /// What was written in each stretch of [`SLOT`] seconds, by its number since 1970.
    slots: BTreeMap<i64, Writes>,
    /// The ones that changed since they were saved, and the one they were saved in.
    changed: BTreeSet<i64>,
    saved: Option<i64>,
}

impl Monitor {
    /// The history as saved by the Loft before this one.
    pub fn load(db: &crate::db::Db) -> anyhow::Result<Self> {
        let (last, rows) = db.disk_writes()?;
        Ok(Monitor { last: last.map(|l| serde_json::from_str(&l)).transpose()?, slots: rows.into_iter().collect(), ..Default::default() })
    }

    /// Adds a reading taken at `at`. The first one ever is the disk's baseline, and so is the first of another disk
    /// (Loft's data moved). A reading without the disk's counter is left out: the next one counts from the one before.
    pub fn add(&mut self, at: DateTime<Local>, r: Reading) {
        let Some(disk) = r.disk else { return };
        let to = at.timestamp();
        let wrote = self.processes_wrote(r.procs, r.adds_children);
        let last = self.last.replace(Last { at: to, name: disk.name, size: disk.size, written: disk.written, boot: disk.boot, since: to });
        let Some(last) = last else { return };
        let now = self.last.as_mut().unwrap();
        now.since = last.since;
        if (&last.name, last.size) != (&now.name, now.size) {
            return;
        }
        // The counter starts over with the machine: all of it was written since, none of it while the machine was off.
        // With the same id it didn't restart, though its start moves past the last reading when the clock is set forward.
        // Another id alone doesn't say it did: a container gets a new one each time it starts, and the counter goes on.
        let same_boot = last.boot.is_some() && last.boot == now.boot;
        let booted = disk.booted.filter(|b| !same_boot && last.at < *b);
        let total = if booted.is_some() || disk.written < last.written { disk.written } else { disk.written - last.written };
        let from = booted.unwrap_or(last.at);
        self.spread(from, to, total, |w| &mut w.total);
        for (owner, bytes) in wrote {
            match owner {
                Owner::Loft => self.spread(from, to, bytes, |w| &mut w.loft),
                Owner::Agent(id) => self.spread(from, to, bytes, |w| w.agents.entry(id.clone()).or_default()),
                Owner::LoftCi(project) => self.spread(from, to, bytes, |w| w.loft_ci.entry(project.clone()).or_default()),
            }
        }
        let first = first_kept(to);
        self.slots = self.slots.split_off(&first);
        self.changed = self.changed.split_off(&first);
    }

    /// What each process wrote since the reading before, by owner.
    fn processes_wrote(&mut self, procs: Vec<Proc>, adds_children: bool) -> Vec<(Owner, u64)> {
        let now: HashMap<(i32, u64), Proc> = procs.iter().map(|p| ((p.pid, p.io.start), p.clone())).collect();
        let before = std::mem::replace(&mut self.procs, now);
        if !std::mem::replace(&mut self.read, true) {
            return vec![];
        }
        // Where a process's counter takes in its children's once they end, what was already counted of a child that
        // ended is taken off the nearest process above it that still runs.
        let mut counted = HashMap::<i32, u64>::new();
        if adds_children {
            let running: BTreeSet<i32> = self.procs.keys().map(|k| k.0).collect();
            let ended: HashMap<i32, Io> = before.iter().filter(|(k, _)| !self.procs.contains_key(k)).map(|(k, p)| (k.0, p.io)).collect();
            for io in ended.values() {
                let mut above = io.parent;
                // At most as many steps as there are processes: a reused pid could make them a circle.
                for _ in 0..ended.len() {
                    let Some(up) = ended.get(&above).filter(|_| !running.contains(&above)) else { break };
                    above = up.parent;
                }
                *counted.entry(above).or_default() += io.written;
            }
        }
        let wrote = |p: Proc| {
            let known = before.get(&(p.pid, p.io.start)).map_or(0, |b| b.io.written) + counted.get(&p.pid).unwrap_or(&0);
            (p.owner, p.io.written.saturating_sub(known))
        };
        procs.into_iter().map(wrote).filter(|w| w.1 > 0).collect()
    }

    /// Adds `bytes` written evenly from `from` to `to`: after a gap (Loft wasn't running, the machine slept) they
    /// aren't all of the day it ends on.
    fn spread(&mut self, from: i64, to: i64, bytes: u64, part: impl Fn(&mut Writes) -> &mut u64) {
        if bytes == 0 {
            return;
        }
        // The clock went back, or two readings in a second.
        let from = from.min(to - 1);
        // Written by `t`.
        let by = |t: i64| (bytes as u128 * (t.clamp(from, to) - from) as u128 / (to - from) as u128) as u64;
        // `to` itself isn't in the stretch, so a reading right at midnight is the day before's.
        for slot in (from.div_euclid(SLOT)).max(first_kept(to))..=(to - 1).div_euclid(SLOT) {
            *part(self.slots.entry(slot).or_default()) += by((slot + 1) * SLOT) - by(slot * SLOT);
            self.changed.insert(slot);
        }
    }

    /// The last reading's processes that work for an agent or Loft CI, by pid: when each started, and for whom.
    pub fn known(&self) -> HashMap<i32, (u64, Owner)> {
        self.procs.values().filter(|p| p.owner != Owner::Loft).map(|p| (p.pid, (p.io.start, p.owner.clone()))).collect()
    }

    /// When the last reading was taken.
    pub fn last_read(&self) -> Option<DateTime<Local>> {
        self.last.as_ref().and_then(|l| Local.timestamp_opt(l.at, 0).single())
    }

    /// The size of the disk last read.
    pub fn size(&self) -> Option<u64> {
        self.last.as_ref()?.size
    }

    /// The last 24 hours.
    pub fn day(&self, now: DateTime<Local>) -> Writes {
        Writes::sum(self.slots.range((now.timestamp() - 1).div_euclid(SLOT) - DAY_SLOTS + 1..).map(|s| s.1))
    }

    /// Each day of the history, the newest first.
    pub fn days(&self) -> Vec<(NaiveDate, Writes)> {
        let mut days = BTreeMap::<NaiveDate, Vec<&Writes>>::new();
        for (slot, w) in &self.slots {
            if let Some(at) = Local.timestamp_opt(slot * SLOT, 0).single() {
                days.entry(at.date_naive()).or_default().push(w);
            }
        }
        days.into_iter().rev().map(|(d, w)| (d, Writes::sum(w.into_iter()))).collect()
    }

    /// The day of the last reading, and what was written in it so far.
    pub fn today(&self) -> Option<(NaiveDate, Writes)> {
        let now = self.last_read()?;
        let day = now.date_naive();
        // A day is 25 hours long when the clocks go back.
        let since = now.timestamp().div_euclid(SLOT) - DAY_SLOTS - 3600 / SLOT;
        let on = |slot: i64| Local.timestamp_opt(slot * SLOT, 0).single().is_some_and(|at| at.date_naive() == day);
        Some((day, Writes::sum(self.slots.range(since..).filter(|s| on(*s.0)).map(|s| s.1))))
    }

    /// What to save, once the last time was in an earlier stretch: the counter as last read, as JSON, and the totals
    /// that changed.
    fn unsaved(&self) -> Option<(i64, String, Vec<(i64, Writes)>)> {
        let last = self.last.as_ref()?;
        let slot = last.at.div_euclid(SLOT);
        let rows = || self.changed.iter().filter_map(|s| Some((*s, self.slots.get(s)?.clone()))).collect();
        (self.saved != Some(slot)).then(|| (slot, serde_json::to_string(last).unwrap_or_default(), rows()))
    }
}

/// The first total the history keeps at `now`.
fn first_kept(now: i64) -> i64 {
    now.div_euclid(SLOT) - KEEP_DAYS * DAY_SLOTS
}

/// The line past which a day's total warns, in GB, when the user didn't set one: half the disk's size.
pub fn default_line_gb(size: Option<u64>) -> u32 {
    size.map_or(LINE_GB, |s| (s.saturating_add(1_000_000_000) / 2_000_000_000).clamp(1, *crate::settings::DISK_WRITES_DAY_GB.end() as u64) as u32)
}

/// Settings → Disk's line in bytes, None when the warning is off.
pub fn line(s: &crate::settings::Settings, size: Option<u64>) -> Option<u64> {
    let gb = s.disk_writes_day_gb.unwrap_or_else(|| default_line_gb(size));
    (gb > 0).then(|| gb as u64 * 1_000_000_000)
}

/// The kind of the Needs you item.
pub const ITEM: &str = "disk_writes";

/// Today's total once it is over the line: the day, what was written and the line. The Needs you item is one per day,
/// so a dismissed one shows again on the next day over the line.
pub fn over(state: &AppState) -> Option<(NaiveDate, Writes, u64)> {
    let settings = state.settings.get();
    let rt = state.rt.lock().unwrap();
    let line = line(&settings, rt.disk_writes.size())?;
    let (day, w) = rt.disk_writes.today()?;
    (w.total > line).then_some((day, w, line))
}

/// Reads the counters every [`INTERVAL`], from where the Loft before this one left the history.
pub async fn sampler(state: AppState) {
    match Monitor::load(&state.db) {
        Ok(m) => state.rt.lock().unwrap().disk_writes = m,
        Err(e) => tracing::warn!("couldn't read the disk writes history, starting a new one: {e:#}"),
    }
    let mut tick = tokio::time::interval(INTERVAL);
    // One reading after a stall counts all of it: no burst of the ones missed.
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let (storage, dir) = (state.cfg.storage_dir.clone(), state.settings.dir().to_path_buf());
        let known = state.rt.lock().unwrap().disk_writes.known();
        let Ok(reading) = tokio::task::spawn_blocking(move || read(&storage, &dir, &known)).await else { continue };
        record(&state, Local::now(), reading);
    }
}

/// Adds a reading to the history, and saves it every [`SLOT`].
pub fn record(state: &AppState, now: DateTime<Local>, reading: Reading) {
    let unsaved = {
        let mut rt = state.rt.lock().unwrap();
        rt.disk_writes.add(now, reading);
        rt.disk_writes.unsaved()
    };
    let Some((slot, last, rows)) = unsaved else { return };
    match state.db.save_disk_writes(&last, &rows, first_kept(now.timestamp())) {
        Ok(()) => {
            let mut rt = state.rt.lock().unwrap();
            rt.disk_writes.saved = Some(slot);
            rt.disk_writes.changed.clear();
        }
        // The next reading tries again.
        Err(e) => tracing::warn!("couldn't save the disk writes history: {e:#}"),
    }
}

/// Agent id -> name, for the breakdown and the item.
pub fn names(state: &AppState) -> HashMap<String, String> {
    state.db.list_agents().unwrap_or_default().into_iter().map(|a| (a.id, a.name)).collect()
}

/// `GET /api/disk-writes`: the last 24 hours with their parts, each of the last 7 days' total, and the line past which a
/// day warns; null where Loft can't read the disk's counter.
pub async fn get(State(state): State<AppState>) -> Json<Value> {
    Json(view(&state, Local::now()))
}

fn view(state: &AppState, now: DateTime<Local>) -> Value {
    let (names, settings) = (names(state), state.settings.get());
    let rt = state.rt.lock().unwrap();
    let m = &rt.disk_writes;
    let Some(last) = &m.last else { return Value::Null };
    let day = m.day(now);
    let top: Vec<Value> = day.top().into_iter().take(TOP_AGENTS).map(|(id, b)| json!({ "id": id, "name": names.get(id), "bytes": b })).collect();
    let loft_ci: Vec<Value> = day.projects().into_iter().map(|(project, b)| json!({ "project": project, "bytes": b })).collect();
    let days: Vec<Value> = m.days().into_iter().take(SHOWN_DAYS).map(|(d, w)| json!({ "date": d.to_string(), "total": w.total, "loft": w.loft, "agents": w.agents_total(), "loft_ci": w.loft_ci_total(), "unattributed": w.unattributed() })).collect();
    json!({
        "since": Local.timestamp_opt(last.since, 0).single().map(|s| s.to_rfc3339()),
        "day": { "total": day.total, "loft": day.loft, "agents": day.agents_total(), "top": top, "loft_ci": loft_ci, "unattributed": day.unattributed() },
        "days": days,
        "line_gb": settings.disk_writes_day_gb.unwrap_or_else(|| default_line_gb(last.size)),
        "default_line_gb": default_line_gb(last.size),
    })
}

/// The disk under `data`, and the processes that work for Loft, an agent or Loft CI. `known`: whom those of the reading
/// before worked for ([`Monitor::known`]).
pub(crate) fn read(storage: &Path, data: &Path, known: &HashMap<i32, (u64, Owner)>) -> Reading {
    let me = std::process::id() as i32;
    let starts = starts(storage);
    // One that left its parent and its session (a daemon) still works for whom it did.
    let before = |pid: i32| known.get(&pid).filter(|k| disk_counters::process(pid).is_some_and(|io| io.start == k.0)).map(|k| k.1.clone());
    let own = |r: &Row| if r.pid == me { Some(Owner::Loft) } else { starts.of(r).or_else(|| before(r.pid)) };
    let procs = owners(&disk_counters::table(), own, is_child).into_iter().filter_map(|(pid, owner)| Some(Proc { pid, io: disk_counters::process(pid)?, owner })).collect();
    Reading { procs, disk: disk_counters::disk(data), adds_children: disk_counters::PARENT_ADDS_CHILDREN }
}

/// Whom each process works for: whoever `own` says, else whom its parent works for, as long as the parent the table
/// gives really is (`is_child`, asked of a process and its parent). Those that work for no one are left out.
fn owners(table: &[Row], own: impl Fn(&Row) -> Option<Owner>, is_child: impl Fn(i32, i32) -> bool) -> Vec<(i32, Owner)> {
    let rows: HashMap<i32, &Row> = table.iter().map(|r| (r.pid, r)).collect();
    let mut found = HashMap::<i32, Option<Owner>>::new();
    for r in table {
        // Up to the first process whose owner is known, then down again.
        let (mut path, mut at, mut above) = (vec![], Some(r), None);
        let mut owner = None;
        while let Some(r) = at.filter(|r| !path.contains(&r.pid)) {
            if let Some(o) = found.get(&r.pid) {
                (owner, above) = (o.clone(), Some(r.pid));
                break;
            }
            path.push(r.pid);
            owner = own(r);
            if owner.is_some() {
                break;
            }
            at = rows.get(&r.parent).copied();
        }
        for pid in path.into_iter().rev() {
            if owner.is_some() && above.is_some_and(|up| !is_child(pid, up)) {
                owner = None;
            }
            found.insert(pid, owner.clone());
            above = Some(pid);
        }
    }
    found.into_iter().filter_map(|(pid, o)| Some((pid, o?))).collect()
}

/// On Unix a process's parent runs, or it has another.
#[cfg(unix)]
fn is_child(_: i32, _: i32) -> bool {
    true
}

/// Windows keeps the number of a parent that ended, which a newer process may have by now.
#[cfg(windows)]
fn is_child(pid: i32, parent: i32) -> bool {
    disk_counters::process(pid).zip(disk_counters::process(parent)).is_some_and(|(child, parent)| parent.start <= child.start)
}

/// Where the processes of the agents and of Loft CI start.
#[cfg(unix)]
struct Starts {
    /// The agents' recorded sessions.
    sessions: HashMap<i32, String>,
    /// The process groups of Loft CI's commands, and the folder each works in, by project.
    groups: HashMap<i32, String>,
    folders: Vec<(PathBuf, String)>,
    /// Loft CI's git commands.
    gits: HashMap<i32, String>,
}

#[cfg(unix)]
fn starts(storage: &Path) -> Starts {
    let mut s = Starts { sessions: crate::processes::session_owners(storage), groups: HashMap::new(), folders: vec![], gits: HashMap::new() };
    crate::loft_ci::working(|project, dir, root| match root {
        Root::Process(pid) => drop(s.gits.insert(*pid, project.into())),
        Root::Group(id) => {
            s.groups.insert(*id, project.into());
            s.folders.push((dir.into(), project.into()));
        }
    });
    s
}

#[cfg(unix)]
impl Starts {
    fn of(&self, r: &Row) -> Option<Owner> {
        if let Some(id) = self.sessions.get(&r.session) {
            return Some(Owner::Agent(id.clone()));
        }
        // A service a command started, in a session of its own (`pg_ctl start`), may have left it before a reading saw
        // it there: it works in the checkout, where only Loft CI does. Asked only while a CI run's command runs.
        let works_in = || {
            let cwd = (!self.folders.is_empty()).then(|| crate::processes::cwd_of(r.pid)).flatten()?;
            self.folders.iter().find(|f| cwd.starts_with(&f.0)).map(|f| &f.1)
        };
        self.groups.get(&r.group).or_else(|| self.gits.get(&r.pid)).or_else(works_in).map(|p| Owner::LoftCi(p.clone()))
    }
}

/// The processes in the agents' jobs and in those of Loft CI's commands, and Loft CI's git commands.
#[cfg(windows)]
struct Starts(HashMap<i32, Owner>);

#[cfg(windows)]
fn starts(storage: &Path) -> Starts {
    let mut s: HashMap<i32, Owner> = crate::job::agents(storage).into_iter().flat_map(|id| crate::job::pids(storage, &id).into_iter().map(move |pid| (pid as i32, Owner::Agent(id.clone())))).collect();
    crate::loft_ci::working(|project, _, root| {
        let of = |pid| (pid, Owner::LoftCi(project.into()));
        match root {
            Root::Process(pid) => s.extend([of(*pid)]),
            Root::Job(job) => s.extend(job.pids().into_iter().map(|pid| of(pid as i32))),
        }
    });
    Starts(s)
}

#[cfg(windows)]
impl Starts {
    fn of(&self, r: &Row) -> Option<Owner> {
        self.0.get(&r.pid).cloned()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn at(h: u32, m: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 20, h, m, 0).unwrap()
    }

    fn proc(pid: i32, written: u64, owner: Owner) -> Proc {
        Proc { pid, io: Io { start: 1, written, parent: 0 }, owner }
    }

    fn loft(written: u64) -> Proc {
        proc(10, written, Owner::Loft)
    }

    fn agent(pid: i32, id: &str, written: u64) -> Proc {
        proc(pid, written, Owner::Agent(id.into()))
    }

    fn loft_ci(pid: i32, project: &str, written: u64) -> Proc {
        proc(pid, written, Owner::LoftCi(project.into()))
    }

    /// A reading of a 500 GB disk of a machine that started on December 1.
    pub(crate) fn reading(disk: u64, procs: Vec<Proc>) -> Reading {
        let booted = Local.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap().timestamp();
        Reading { procs, disk: Some(Disk { name: "SSD".into(), size: Some(500 * GB), written: disk, booted: Some(booted), boot: None }), adds_children: false }
    }

    fn writes(total: u64, loft: u64, agents: &[(&str, u64)]) -> Writes {
        Writes { total, loft, agents: agents.iter().map(|a| (a.0.to_string(), a.1)).collect(), ..Default::default() }
    }

    #[test]
    fn counts_the_whole_disk_after_the_baseline_and_what_no_part_wrote_as_not_attributed() {
        let mut m = Monitor::default();
        m.add(at(9, 0), reading(1_000_000, vec![loft(500), agent(20, "dev", 7_000)]));
        assert_eq!(m.day(at(9, 0)), Writes::default(), "the first reading is the baseline");
        // The dev's process wrote 3 000 more; a new QA process counts its whole total.
        m.add(at(9, 1), reading(1_050_000, vec![loft(800), agent(20, "dev", 10_000), agent(30, "qa", 4_000)]));
        m.add(at(9, 2), reading(1_060_000, vec![loft(900), agent(30, "qa", 4_500)]));
        let day = m.day(at(9, 2));
        assert_eq!(day, writes(60_000, 400, &[("dev", 3_000), ("qa", 4_500)]));
        assert_eq!((day.top(), day.unattributed()), (vec![("qa", 4_500), ("dev", 3_000)], 52_100));
    }

    #[test]
    fn a_reused_pid_is_another_process() {
        let mut m = Monitor::default();
        m.add(at(9, 0), reading(0, vec![agent(20, "dev", 9_000)]));
        let mut again = agent(20, "dev", 1_000);
        again.io.start = 2;
        m.add(at(9, 1), reading(GB, vec![again]));
        assert_eq!(m.day(at(9, 1)).agents_total(), 1_000);
    }

    /// Linux adds a child's counter to its parent's once it ends: what was counted of the child isn't counted twice.
    #[test]
    fn a_finished_childs_writes_count_once_where_its_parent_takes_them_in() {
        let of = |pid, parent, written| {
            let mut p = agent(pid, "dev", written);
            p.io.parent = parent;
            p
        };
        let read = |disk, procs| Reading { adds_children: true, ..reading(disk, procs) };
        let mut m = Monitor::default();
        m.add(at(9, 0), read(0, vec![of(20, 1, 100)]));
        // The shell 20 started 30, which started 40.
        m.add(at(9, 1), read(GB, vec![of(20, 1, 100), of(30, 20, 1_000), of(40, 30, 5_000)]));
        assert_eq!(m.day(at(9, 1)).agents_total(), 6_000);
        // Both ended, having written 1 000 more each: the shell's counter has it all, and 10 of its own.
        m.add(at(9, 2), read(2 * GB, vec![of(20, 1, 100 + 2_000 + 6_000 + 10)]));
        assert_eq!(m.day(at(9, 2)).agents_total(), 8_010);
    }

    #[test]
    fn the_parts_never_pass_the_disks_total() {
        let mut m = Monitor::default();
        m.add(at(9, 0), reading(0, vec![loft(0), agent(20, "dev", 0)]));
        m.add(at(9, 1), reading(1_000, vec![loft(1_000), agent(20, "dev", 3_000)]));
        let day = m.day(at(9, 1));
        assert_eq!((day.total, day.loft, day.agents_total(), day.unattributed()), (1_000, 250, 750, 0), "they share the total");
        let mut m = Monitor::default();
        m.add(at(9, 0), reading(0, vec![loft(0)]));
        m.add(at(9, 1), reading(1_000, vec![loft(1_000), agent(20, "dev", 1_000), loft_ci(40, "loft", 2_000), loft_ci(50, "kiln", 1_000)]));
        let day = m.day(at(9, 1));
        assert_eq!((day.loft, day.agents_total(), day.projects(), day.unattributed()), (200, 200, vec![("loft", 400), ("kiln", 200)], 0), "Loft CI's too");
    }

    #[test]
    fn keeps_eight_days_and_adds_up_the_last_24_hours_and_each_day() {
        let mut m = Monitor::default();
        let start = at(0, 0) - chrono::Duration::days(10);
        // 1 GB an hour for ten days and six hours.
        for h in 0..=246 {
            m.add(start + chrono::Duration::hours(h), reading(h as u64 * GB, vec![]));
        }
        let now = at(6, 0);
        let near = |got: u64, want: u64| assert!(got.abs_diff(want) < 1_000, "{got} for {want}");
        near(m.day(now).total, 24 * GB);
        let days = m.days();
        assert_eq!(days.len(), 9, "today, seven whole days and the end of the eighth");
        assert_eq!(days[0].0.to_string(), "2026-12-20");
        near(days[0].1.total, 6 * GB);
        near(m.today().unwrap().1.total, 6 * GB);
        for (_, w) in &days[1..8] {
            near(w.total, 24 * GB);
        }
    }

    #[test]
    fn what_was_written_in_a_gap_is_spread_over_it() {
        let mut m = Monitor::default();
        // Loft stopped at noon two days before, and starts at noon: 48 GB meanwhile, none of it all today's.
        m.add(at(12, 0) - chrono::Duration::days(2), reading(GB, vec![]));
        m.add(at(12, 0), reading(49 * GB, vec![]));
        let totals: Vec<u64> = m.days().into_iter().map(|d| (d.1.total + GB / 2) / GB).collect();
        assert_eq!(totals, [12, 24, 12]);
        assert_eq!(m.days().iter().map(|d| d.1.total).sum::<u64>(), 48 * GB, "not a byte lost");
    }

    #[test]
    fn the_counter_starts_over_with_the_machine_and_another_disk_is_a_new_baseline() {
        let mut m = Monitor::default();
        m.add(at(9, 0), reading(100 * GB, vec![]));
        // The machine restarted at 9:30, and wrote more since than the counter had before.
        let mut r = reading(130 * GB, vec![]);
        r.disk.as_mut().unwrap().booted = Some(at(9, 30).timestamp());
        m.add(at(10, 0), r);
        assert_eq!(m.day(at(10, 0)).total, 130 * GB);
        // Its start isn't known, but a counter never goes down.
        let mut r = reading(2 * GB, vec![]);
        r.disk.as_mut().unwrap().booted = None;
        m.add(at(10, 1), r);
        assert_eq!(m.day(at(10, 1)).total, 132 * GB);
        // Loft's data moved to another disk, whose counter says nothing of the last minute.
        let mut r = reading(900 * GB, vec![]);
        r.disk.as_mut().unwrap().name = "Other".into();
        m.add(at(10, 2), r);
        assert_eq!(m.day(at(10, 2)).total, 132 * GB);
        // A reading without the counter is made up for by the next.
        m.add(at(10, 3), Reading::default());
        let mut r = reading(903 * GB, vec![]);
        r.disk.as_mut().unwrap().name = "Other".into();
        m.add(at(10, 4), r);
        assert_eq!(m.day(at(10, 4)).total, 135 * GB);
    }

    #[test]
    fn after_the_machine_was_off_its_writes_are_of_the_time_since_it_started() {
        let mut m = Monitor::default();
        m.add(at(12, 0) - chrono::Duration::days(3), reading(1_000 * GB, vec![]));
        // Off since then, it started at 8:00 today.
        let mut r = reading(300 * GB, vec![]);
        r.disk.as_mut().unwrap().booted = Some(at(8, 0).timestamp());
        m.add(at(10, 0), r);
        assert_eq!(m.days(), [(at(8, 0).date_naive(), writes(300 * GB, 0, &[]))], "all of it today's, none on the days it was off");
        assert_eq!(m.slots.keys().next(), Some(&(at(8, 0).timestamp() / SLOT)), "from its start on");
    }

    #[test]
    fn a_clock_set_right_isnt_a_restart() {
        let read = |gb: u64, booted: u32, boot: Option<&str>| {
            let mut r = reading(gb * GB, vec![]);
            let d = r.disk.as_mut().unwrap();
            (d.booted, d.boot) = (Some(at(booted, 0).timestamp()), boot.map(Into::into));
            r
        };
        // A VM up since 8:00 and paused from 10:00 to 18:00: its clock is then set right, and its start moves with it.
        let mut m = Monitor::default();
        m.add(at(8, 1), read(1, 8, Some("a")));
        m.add(at(10, 0), read(40, 8, Some("a")));
        m.add(at(18, 1), read(41, 16, Some("a")));
        assert_eq!(m.today().unwrap().1.total, 40 * GB);
        assert!(m.slots.contains_key(&(at(12, 0).timestamp() / SLOT)), "spread from the last reading, not from the start that moved");
        // It restarts at 19:00, with another id.
        m.add(at(20, 0), read(50, 19, Some("b")));
        assert_eq!(m.today().unwrap().1.total, 90 * GB);
        // A container started again has a new id on a machine that didn't restart.
        m.add(at(20, 5), read(51, 19, Some("c")));
        assert_eq!(m.today().unwrap().1.total, 91 * GB);
        // A reading saved before the id was kept has none: the machine's start says.
        let mut old = serde_json::to_value(m.last.take().unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("boot");
        m.last = Some(serde_json::from_value(old).unwrap());
        m.add(at(22, 0), read(60, 21, Some("d")));
        assert_eq!(m.today().unwrap().1.total, 151 * GB);
    }

    #[test]
    fn the_line_is_half_the_disk_unless_the_user_sets_one() {
        let set = |gb| crate::settings::Settings { disk_writes_day_gb: gb, ..Default::default() };
        assert_eq!(line(&set(None), Some(500_277_792_768)), Some(250 * GB));
        assert_eq!(line(&set(None), Some(2_000 * GB)), Some(1_000 * GB));
        assert_eq!(line(&set(None), None), Some(250 * GB), "a disk whose size isn't known");
        assert_eq!(line(&set(Some(80)), Some(500 * GB)), Some(80 * GB));
        assert_eq!(line(&set(Some(0)), Some(500 * GB)), None, "off");
        // #1279: a huge hand-edited line doesn't overflow.
        assert_eq!(line(&set(Some(u32::MAX)), None), Some(u32::MAX as u64 * GB));
    }

    /// A machine whose disk wrote `gb` today, past the 250 GB line when it's over, for tests elsewhere.
    pub(crate) fn wrote_today(st: &AppState, gb: u64) {
        let now = Local::now();
        let midnight = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
        let from = Local.from_local_datetime(&midnight).earliest().unwrap();
        record(st, from, reading(0, vec![]));
        record(st, now.max(from + chrono::Duration::seconds(1)), reading(gb * GB, vec![]));
    }

    /// `path` of Loft's API with `st`, as the app asks for it.
    async fn ask(st: &AppState, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let app = axum::Router::new().route("/api/disk-writes", axum::routing::get(get)).route("/api/settings", axum::routing::put(crate::api::put_settings)).with_state(st.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut r = reqwest::Client::new().request(method, format!("http://{addr}/api/{path}"));
        if let Some(b) = body {
            r = r.json(&b);
        }
        let r = r.send().await.unwrap();
        let got = (r.status().as_u16(), r.json().await.unwrap_or(Value::Null));
        server.abort();
        got
    }

    #[tokio::test]
    async fn the_api_gives_the_disks_total_in_24_h_with_its_parts_and_the_line() {
        let st = crate::tasks::tests::state();
        assert_eq!(ask(&st, reqwest::Method::GET, "disk-writes", None).await, (200, Value::Null), "no counter read");
        let dev = crate::tasks::tests::agent(&st, "Kiln Dev");
        let now = Local::now();
        let ago = |m| now - chrono::Duration::minutes(m);
        record(&st, ago(30), reading(7_000 * GB, vec![loft(0), agent(20, &dev.id, 0), agent(30, "gone", 0)]));
        // Two CI runs of the loft project and one of Kiln, each a new process.
        let ci = [loft_ci(40, "loft", 4 * GB), loft_ci(41, "loft", 2 * GB), loft_ci(50, "work/kiln", 9 * GB)];
        record(&st, ago(20), reading(7_096 * GB, [vec![loft(3 * GB), agent(20, &dev.id, 12 * GB), agent(30, "gone", 5 * GB)], ci.to_vec()].concat()));
        let (_, v) = ask(&st, reqwest::Method::GET, "disk-writes", None).await;
        let top = json!([{ "id": dev.id, "name": "Kiln Dev", "bytes": 12 * GB }, { "id": "gone", "name": null, "bytes": 5 * GB }]);
        assert_eq!(v["day"], json!({ "total": 96 * GB, "loft": 3 * GB, "agents": 17 * GB, "top": top, "loft_ci": [{ "project": "work/kiln", "bytes": 9 * GB }, { "project": "loft", "bytes": 6 * GB }], "unattributed": 61 * GB }));
        let days = v["days"].as_array().unwrap();
        assert_eq!(days.iter().map(|d| d["loft_ci"].as_u64().unwrap()).sum::<u64>(), 15 * GB, "each day has its total");
        assert_eq!(DateTime::parse_from_rfc3339(v["since"].as_str().unwrap()).unwrap().timestamp(), ago(30).timestamp());
        assert_eq!((&v["line_gb"], &v["default_line_gb"]), (&json!(250), &json!(250)), "half of the 500 GB disk");

        // The user's own line, then half the disk again; anything but a whole number in range is refused.
        let put = |gb: Value| ask(&st, reqwest::Method::PUT, "settings", Some(json!({ "disk_writes_day_gb": gb })));
        assert_eq!(put(json!(80)).await.1["settings"]["disk_writes_day_gb"], 80);
        let (_, v) = ask(&st, reqwest::Method::GET, "disk-writes", None).await;
        assert_eq!((&v["line_gb"], &v["default_line_gb"]), (&json!(80), &json!(250)));
        for bad in [json!(1.5), json!(-1), json!(100_001), json!("80")] {
            assert_eq!(put(bad.clone()).await.0, 400, "{bad}");
        }
        assert_eq!(put(Value::Null).await.1["settings"]["disk_writes_day_gb"], Value::Null);
        assert_eq!(ask(&st, reqwest::Method::GET, "disk-writes", None).await.1["line_gb"], 250);
    }

    /// Whatever the moment of the readings, a process that writes 1 GB in the 20 seconds it lives is nearly all in the
    /// part of who started it.
    #[tokio::test]
    async fn the_api_gives_at_least_80_percent_of_what_a_process_of_20_seconds_wrote_to_who_started_it() {
        for owner in [Owner::Loft, Owner::Agent("dev".into()), Owner::LoftCi("loft".into())] {
            for phase in [1, 500, 1_000, 1_999] {
                let st = crate::tasks::tests::state();
                let started = Local::now() - chrono::Duration::minutes(10);
                // Each byte it writes reaches the disk, among others' 1 GB.
                let wrote = |ms: i64| (GB as i64 * ms.clamp(0, 20_000) / 20_000) as u64;
                let mut ms = phase - 2 * INTERVAL.as_millis() as i64;
                while ms < 30_000 {
                    let alive = (0..20_000).contains(&ms).then(|| proc(20, wrote(ms), owner.clone()));
                    record(&st, started + chrono::Duration::milliseconds(ms), reading(2 * wrote(ms), alive.into_iter().collect()));
                    ms += INTERVAL.as_millis() as i64;
                }
                let day = ask(&st, reqwest::Method::GET, "disk-writes", None).await.1["day"].clone();
                let part = match owner {
                    Owner::Loft => &day["loft"],
                    Owner::Agent(_) => &day["agents"],
                    Owner::LoftCi(_) => &day["loft_ci"][0]["bytes"],
                };
                assert!((GB * 8 / 10..=GB).contains(&part.as_u64().unwrap()), "read {phase} ms after it started: {day}");
                assert_eq!(day["total"], 2 * GB);
            }
        }
    }

    #[test]
    fn a_process_works_for_whom_the_one_that_started_it_does() {
        let row = |pid, parent| Row { pid, parent, group: 0, session: 0 };
        // Loft (10) runs git (11), claude (20) and a CI command (30). Claude's shell (21) starts a build (22) and CI's a
        // compiler (31, 32). A terminal (40) and what it runs (41) are the user's.
        let table = [row(1, 0), row(32, 31), row(10, 1), row(11, 10), row(20, 10), row(22, 21), row(21, 20), row(30, 10), row(31, 30), row(40, 1), row(41, 40), row(50, 51), row(51, 50)];
        let own = |r: &Row| match r.pid {
            10 => Some(Owner::Loft),
            20 => Some(Owner::Agent("dev".into())),
            30 => Some(Owner::LoftCi("loft".into())),
            _ => None,
        };
        let of = |is_child: fn(i32, i32) -> bool| {
            let mut all: Vec<(i32, String)> = owners(&table, own, is_child).into_iter().map(|(pid, o)| (pid, match o {
                Owner::Loft => "Loft".into(),
                Owner::Agent(s) | Owner::LoftCi(s) => s,
            })).collect();
            all.sort();
            all.into_iter().map(|(pid, o)| format!("{pid} {o}")).collect::<Vec<_>>()
        };
        assert_eq!(of(|_, _| true), ["10 Loft", "11 Loft", "20 dev", "21 dev", "22 dev", "30 loft", "31 loft", "32 loft"]);
        // On Windows 31's parent ended, and a newer process has its number.
        assert_eq!(of(|pid, _| pid != 31), ["10 Loft", "11 Loft", "20 dev", "21 dev", "22 dev", "30 loft"]);
    }

    /// A daemon has neither the parent nor the session it started with; a new process with its number isn't it.
    #[test]
    fn a_process_known_from_the_reading_before_still_works_for_the_same() {
        let st = crate::tasks::tests::state();
        let mut child = crate::sys::command(if cfg!(windows) { "ping" } else { "sleep" }).args(if cfg!(windows) { &["-n", "60", "127.0.0.1"][..] } else { &["60"] }).stdout(std::process::Stdio::null()).spawn().unwrap();
        let pid = child.id() as i32;
        let start = disk_counters::process(pid).unwrap().start;
        let of = |start: u64| {
            let mut m = Monitor::default();
            let p = |owner| Proc { pid, io: Io { start, written: 0, parent: 0 }, owner };
            m.add(at(9, 0), reading(0, vec![p(Owner::Agent("dev".into())), loft(0)]));
            assert_eq!(m.known().len(), 1, "not Loft's own");
            read(&st.cfg.storage_dir, Path::new(env!("CARGO_MANIFEST_DIR")), &m.known()).procs.into_iter().find(|p| p.pid == pid).map(|p| p.owner)
        };
        let (same, reused) = (of(start), of(start + 1));
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(same, Some(Owner::Agent("dev".into())));
        assert_eq!(reused, Some(Owner::Loft), "this test's own child");
    }

    #[test]
    fn a_restart_keeps_the_last_seven_days_and_counts_what_was_written_meanwhile() {
        let st = crate::tasks::tests::state_on_file();
        let start = at(0, 0) - chrono::Duration::days(7);
        // 10 GB an hour, 1 GB of them Loft's.
        for h in 0..=(7 * 24) {
            record(&st, start + chrono::Duration::hours(h), reading(h as u64 * 10 * GB, vec![loft(h as u64 * GB), loft_ci(40, "kiln", h as u64 * 2 * GB)]));
        }
        let before = view(&st, at(0, 0));
        assert_eq!(before["day"]["loft_ci"][0]["project"], "kiln");
        let totals = |v: &Value| v["days"].as_array().unwrap().iter().map(|d| (d["date"].as_str().unwrap().to_string(), (d["total"].as_u64().unwrap() + GB / 2) / GB, (d["loft"].as_u64().unwrap() + GB / 2) / GB)).collect::<Vec<_>>();
        let want: Vec<(String, u64, u64)> = (13..=19).rev().map(|d| (format!("2026-12-{d}"), 240, 24)).collect();
        assert_eq!(totals(&before), want);

        // Another Loft on the same database file, as after a restart; the counters' next reading is an hour later.
        let mut again = crate::tasks::tests::state();
        again.db = crate::db::Db::open(&st.db.path().unwrap()).unwrap();
        again.rt.lock().unwrap().disk_writes = Monitor::load(&again.db).unwrap();
        assert_eq!(view(&again, at(0, 0)), before, "as it was");
        record(&again, at(1, 0), reading(7 * 240 * GB + 5 * GB, vec![loft(3 * GB)]));
        let after = view(&again, at(1, 0));
        assert_eq!(totals(&after)[0], ("2026-12-20".into(), 5, 0), "written while Loft was down: on the disk's total, no one's part");
        assert_eq!(totals(&after)[1..], want[..6]);
        assert_eq!(after["since"], before["since"]);
    }

    /// Between two saves the totals are only in memory; the counter saved with them makes the total whole again.
    #[test]
    fn a_restart_between_two_saves_loses_nothing_of_the_total() {
        let st = crate::tasks::tests::state_on_file();
        for m in 0..=8 {
            record(&st, at(9, m), reading(m as u64 * GB, vec![loft(m as u64 * GB / 2)]));
        }
        let mut again = Monitor::load(&st.db).unwrap();
        assert_eq!(again.day(at(9, 8)).total, 5 * GB, "saved at 9:05");
        again.add(at(9, 9), reading(9 * GB, vec![loft(0)]));
        assert_eq!(again.day(at(9, 9)).total, 9 * GB);
    }

    /// The real counters, once each: this process is Loft's, and the disk is the one this checkout is on.
    #[test]
    fn a_reading_has_lofts_own_process() {
        let st = crate::tasks::tests::state();
        let r = read(&st.cfg.storage_dir, std::path::Path::new(env!("CARGO_MANIFEST_DIR")), &HashMap::new());
        assert!(r.procs.iter().any(|p| p.owner == Owner::Loft && p.pid == std::process::id() as i32), "{r:?}");
    }
}
