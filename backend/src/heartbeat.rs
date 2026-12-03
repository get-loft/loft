//! The smart heartbeat (research/always-on/03): wake the model only when something happened.
//!
//! Every `interval_minutes` the heartbeat *checks*. What a check does:
//! - **Probes** first: shell commands Loft runs itself, with no model (`gh pr list …`, `git log origin/main..`).
//!   Each gives a fingerprint of its output. The model is woken only when one changed since the last check;
//!   otherwise the check is logged as skipped and costs nothing. Only the agent adds and removes probes
//!   (`add_probe`); the user sees them and can turn each off.
//! - An agent without probes wakes every check, as before, unless it set its own next wake (`schedule_wake`):
//!   then checks wait for that wake.
//!
//! The agent can also:
//! - **acknowledge silently** (`heartbeat_ok`, or a final reply of exactly `HEARTBEAT_OK`): the run leaves no
//!   Unread reply and no push, and its note goes to the heartbeat log only;
//! - **set its own wakes** (`schedule_wake`), kept between `MIN_WAKE` and `MAX_WAKE` from now, optionally watching a
//!   command: it wakes early when that command's output changes ("wake me when PR #412's CI finishes"). The user can
//!   turn a wake off rather than delete it, so nothing the agent set up is lost by mistake.
//!
//! Every check lands in the `heartbeats` table, which the Autonomy tab shows.
use std::time::Duration as StdDuration;

use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::agents::{self, emit_agent};
use crate::api::{bad, not_found, ApiResult};
use crate::db::Agent;
use crate::state::AppState;

/// The reply that acknowledges a heartbeat with nothing to do.
pub const ACK: &str = "HEARTBEAT_OK";
/// A probe that runs longer is stopped and counts as failed.
const PROBE_TIMEOUT: StdDuration = StdDuration::from_secs(60);
/// What Loft keeps of a probe's output (and shows the agent when it changes).
const KEEP_OUTPUT: usize = 4000;
/// At most this many probes per agent, and wakes it set.
pub const MAX_PROBES: usize = 12;
pub const MAX_WAKES: usize = 10;

/// The soonest and latest the agent may set its own next wake, in minutes from now. The soonest is also how often a
/// watched command is checked.
pub const MIN_WAKE: i64 = 5;
pub const MAX_WAKE: i64 = 7 * 24 * 60;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Heartbeat {
    #[serde(default)]
    pub probes: Vec<Probe>,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Probe {
    pub id: String,
    pub name: String,
    pub command: String,
    /// What the agent will do when its output changes, in its own words: shown to it on that wake.
    #[serde(default)]
    pub why: String,
    /// The user turned it off: it isn't run. Only the user turns it back on.
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub created_at: String,
    /// Its last check; None until it ran once.
    #[serde(default)]
    pub last: Option<ProbeRun>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProbeRun {
    pub fingerprint: String,
    /// The output it printed (stdout, then stderr), clipped.
    pub output: String,
    pub exit_code: Option<i32>,
    pub checked_at: String,
    /// When its fingerprint last changed (its first run counts).
    pub changed_at: String,
    /// Why it couldn't run (timeout, no shell). Such a run never counts as a change.
    #[serde(default)]
    pub error: Option<String>,
}

/// A wake the agent set itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Wake {
    pub id: String,
    /// When it's due (RFC 3339).
    pub at: String,
    pub reason: String,
    pub created_at: String,
    /// The user turned it off: it neither fires nor holds back the heartbeat.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// A command to watch meanwhile: the agent wakes early when its output changes.
    #[serde(default)]
    pub watch: Option<String>,
    #[serde(default)]
    pub watch_fingerprint: Option<String>,
    #[serde(default)]
    pub watch_output: Option<String>,
    #[serde(default)]
    pub watch_checked_at: Option<String>,
}

/// One line of the heartbeat log.
#[derive(Serialize, Clone, Debug)]
pub struct Beat {
    pub id: i64,
    pub at: String,
    /// skipped (no model call) | woke (model running) | ack (woke, nothing to do) | acted (woke and replied) | error
    pub outcome: String,
    pub reason: String,
    pub detail: String,
}

fn parse_t(t: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(t).ok().map(|t| t.with_timezone(&Utc))
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let tail: String = s.chars().rev().take(max).collect::<Vec<_>>().into_iter().rev().collect();
    format!("…{tail}")
}

fn local_hm(t: DateTime<Utc>) -> String {
    let l = t.with_timezone(&Local);
    if l.date_naive() == Local::now().date_naive() { l.format("%H:%M").to_string() } else { l.format("%a %d %b %H:%M").to_string() }
}

// ---- probes -------------------------------------------------------------

/// Where an agent's probes run: its main project's folder, else its workspace.
fn probe_dir(state: &AppState, a: &Agent) -> std::path::PathBuf {
    crate::repos::project_dir(state, &a.project).unwrap_or_else(|| {
        let ws = agents::workspace(state, &a.id);
        let _ = std::fs::create_dir_all(&ws);
        ws
    })
}

/// Runs `command` in `dir`: (fingerprint, output, exit code, error).
pub async fn run_command(dir: &std::path::Path, command: &str) -> (String, String, Option<i32>, Option<String>) {
    let shell = if cfg!(windows) { "bash" } else { "sh" };
    let mut cmd = crate::sys::async_command(shell);
    cmd.arg("-c").arg(command).current_dir(dir).stdin(std::process::Stdio::null()).kill_on_drop(true);
    match tokio::time::timeout(PROBE_TIMEOUT, cmd.output()).await {
        Err(_) => (String::new(), String::new(), None, Some(format!("timed out after {} s", PROBE_TIMEOUT.as_secs()))),
        Ok(Err(e)) => (String::new(), String::new(), None, Some(format!("couldn't run: {e}"))),
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.trim().is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&err);
            }
            let code = out.status.code();
            let fp = fingerprint(&text, code);
            (fp, clip(text.trim_end(), KEEP_OUTPUT), code, None)
        }
    }
}

fn fingerprint(output: &str, code: Option<i32>) -> String {
    let mut h = Sha256::new();
    h.update(output.trim().as_bytes());
    h.update(format!("\0{code:?}").as_bytes());
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// What a probe check found.
pub struct Checked {
    /// Probes whose fingerprint changed: (probe, its previous run).
    pub changed: Vec<(Probe, Option<ProbeRun>)>,
    pub failed: Vec<String>,
    pub checked: usize,
}

/// Runs every probe of the agent, saves the results, and says which changed. A probe's first run is its
/// baseline, not a change.
pub async fn check_probes(state: &AppState, agent_id: &str) -> Option<Checked> {
    let a = state.db.get_agent(agent_id).ok()??;
    let dir = probe_dir(state, &a);
    let runs = futures_join(a.heartbeat.probes.iter().filter(|p| p.enabled).map(|p| (p.clone(), dir.clone()))).await;
    let now = Utc::now().to_rfc3339();
    let mut changed = Vec::new();
    let mut failed = Vec::new();
    let mut results: Vec<(String, ProbeRun)> = Vec::new();
    for (p, (fp, output, code, error)) in runs {
        let prev = p.last.clone();
        let run = match (&error, &prev) {
            // A failure to run keeps the last fingerprint, so it never reads as a change.
            (Some(e), Some(prev)) => ProbeRun { checked_at: now.clone(), error: Some(e.clone()), ..prev.clone() },
            (Some(e), None) => ProbeRun { fingerprint: String::new(), output: String::new(), exit_code: None, checked_at: now.clone(), changed_at: now.clone(), error: Some(e.clone()) },
            (None, _) => {
                let same = prev.as_ref().is_some_and(|r| r.fingerprint == fp);
                let baseline = prev.as_ref().is_none_or(|r| r.fingerprint.is_empty());
                if !same && !baseline {
                    changed.push((p.clone(), prev.clone()));
                }
                ProbeRun {
                    fingerprint: fp,
                    output,
                    exit_code: code,
                    checked_at: now.clone(),
                    changed_at: if same { prev.as_ref().map(|r| r.changed_at.clone()).unwrap_or(now.clone()) } else { now.clone() },
                    error: None,
                }
            }
        };
        if let Some(e) = &run.error {
            failed.push(format!("{}: {e}", p.name));
        }
        results.push((p.id.clone(), run));
    }
    let checked = results.len();
    if let Ok(Some(a)) = state.db.update_agent(agent_id, |a| {
        for p in a.heartbeat.probes.iter_mut() {
            if let Some((_, r)) = results.iter().find(|(id, _)| *id == p.id) {
                p.last = Some(r.clone());
            }
        }
    }) {
        emit_agent(state, &a);
    }
    Some(Checked { changed, failed, checked })
}

/// Runs the probes concurrently, keeping their order.
async fn futures_join(probes: impl Iterator<Item = (Probe, std::path::PathBuf)>) -> Vec<(Probe, (String, String, Option<i32>, Option<String>))> {
    let handles: Vec<_> = probes
        .map(|(p, dir)| {
            let cmd = p.command.clone();
            (p, tokio::spawn(async move { run_command(&dir, &cmd).await }))
        })
        .collect();
    let mut out = Vec::new();
    for (p, h) in handles {
        let r = h.await.unwrap_or_else(|e| (String::new(), String::new(), None, Some(e.to_string())));
        out.push((p, r));
    }
    out
}

// ---- the wake decision ---------------------------------------------------

/// The text that ends every heartbeat prompt: how to stay quiet and how to set the next wake.
fn closing() -> String {
    format!(
        "If nothing needs doing, call `mcp__loft__heartbeat_ok` with a one-line note (or reply exactly {ACK}): the user isn't notified. When you know when you next need to look, call `mcp__loft__schedule_wake` (between {} and {}); add `watch` to be woken early when a command's output changes. To be woken only when something changes, add a probe with `mcp__loft__add_probe`.",
        fmt_minutes(MIN_WAKE),
        fmt_minutes(MAX_WAKE)
    )
}

pub fn fmt_minutes(m: i64) -> String {
    match m {
        m if m % (24 * 60) == 0 => format!("{} d", m / (24 * 60)),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{m} min"),
    }
}

fn stamp() -> String {
    Utc::now().format("%Y-%m-%d %H:%M UTC").to_string()
}

/// The classic check-in, for an agent without probes.
pub fn check_in_prompt() -> String {
    format!(
        "[Autonomous check-in — {}] This is a scheduled wake-up, not a message from the user. Review your standing instructions and memory, then do whatever is most useful right now.\n\n{}",
        stamp(),
        closing()
    )
}

fn changes_prompt(a: &Agent, changed: &[(Probe, Option<ProbeRun>)]) -> String {
    let mut s = format!("[Heartbeat — {}] This is a scheduled wake-up, not a message from the user. These heartbeat probes changed since the last check:\n", stamp());
    for (p, prev) in changed {
        let now = a.heartbeat.probes.iter().find(|x| x.id == p.id).and_then(|x| x.last.clone());
        let why = if p.why.trim().is_empty() { String::new() } else { format!("You added it to: {}\n", p.why.trim()) };
        s += &format!(
            "\n### {}\n`{}`\n{why}Before:\n```\n{}\n```\nNow:\n```\n{}\n```\n",
            p.name,
            p.command,
            prev.as_ref().map_or("", |r| r.output.as_str()),
            now.as_ref().map_or("", |r| r.output.as_str())
        );
    }
    format!("{s}\nAct on what changed if it matters.\n\n{}", closing())
}

fn wake_prompt(w: &Wake, watched_changed: bool) -> String {
    let why = if watched_changed {
        format!(
            "The output of `{}`, which you asked to watch, changed. Now:\n```\n{}\n```\nYou had asked to be woken by {} for: {}",
            w.watch.as_deref().unwrap_or(""),
            w.watch_output.as_deref().unwrap_or(""),
            parse_t(&w.at).map(local_hm).unwrap_or_default(),
            w.reason
        )
    } else {
        format!("You asked to be woken now: {}", w.reason)
    };
    format!("[Your scheduled wake — {}] This is not a message from the user. {why}\n\n{}", stamp(), closing())
}

fn start_heartbeat_run(state: &AppState, a: &Agent, prompt: String, reason: &str) {
    let _ = state.db.add_beat(&a.id, "woke", reason, "");
    agents::heartbeat_wake(state, &a.id, prompt);
}

fn skip(state: &AppState, a: &Agent, reason: &str, detail: &str) {
    let _ = state.db.add_beat(&a.id, "skipped", reason, detail);
    state.emit(crate::state::Event::Heartbeat { agent_id: a.id.clone() });
}

/// A heartbeat check came due for `a` (the scheduler moved `next_run_at` on already, and it isn't running).
pub fn check(state: &AppState, a: Agent) {
    let own_wake = a.wakes.iter().filter(|w| w.enabled).min_by_key(|w| w.at.clone()).cloned();
    if !a.heartbeat.probes.iter().any(|p| p.enabled) {
        match own_wake {
            Some(w) => skip(state, &a, &format!("Waits for its own wake at {}", parse_t(&w.at).map(local_hm).unwrap_or_default()), &w.reason),
            None => start_heartbeat_run(state, &a, check_in_prompt(), &format!("Every {}", fmt_minutes(a.interval_minutes))),
        }
        return;
    }
    if !state.rt.lock().unwrap().probing.insert(a.id.clone()) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let checked = check_probes(&state, &a.id).await;
        state.rt.lock().unwrap().probing.remove(&a.id);
        let Some(c) = checked else { return };
        let Ok(Some(a)) = state.db.get_agent(&a.id) else { return };
        let failed = if c.failed.is_empty() { String::new() } else { format!("Failed: {}", c.failed.join("; ")) };
        if c.changed.is_empty() {
            let n = c.checked;
            skip(&state, &a, &format!("No change in {n} probe{}", if n == 1 { "" } else { "s" }), &failed);
            return;
        }
        let names: Vec<&str> = c.changed.iter().map(|(p, _)| p.name.as_str()).collect();
        start_heartbeat_run(&state, &a, changes_prompt(&a, &c.changed), &format!("Changed: {}", names.join(", ")));
    });
}

/// Sends the agent's own wakes that came due, and checks the watched commands. Called every scheduler tick.
pub fn tick_wakes(state: &AppState, now: DateTime<Utc>) {
    let Ok(list) = state.db.list_agents() else { return };
    for a in list {
        if !a.wakes.iter().any(|w| w.enabled) || agents::is_running(state, &a.id) {
            continue;
        }
        // Working hours hold the agent's own wakes too: they're autonomous.
        if crate::schedule::quiet_until(&a.quiet_hours, now.with_timezone(&Local)).is_some() {
            continue;
        }
        if let Some(w) = a.wakes.iter().find(|w| w.enabled && parse_t(&w.at).is_some_and(|t| t <= now)).cloned() {
            fire(state, &a, &w, false);
            continue;
        }
        let every = Duration::minutes(MIN_WAKE);
        let due_watch = a.wakes.iter().find(|w| w.enabled && w.watch.is_some() && w.watch_checked_at.as_deref().and_then(parse_t).is_none_or(|t| t + every <= now)).cloned();
        if let Some(w) = due_watch {
            if !state.rt.lock().unwrap().probing.insert(format!("watch:{}", w.id)) {
                continue;
            }
            let (state, a) = (state.clone(), a.clone());
            tokio::spawn(async move {
                let dir = probe_dir(&state, &a);
                let (fp, output, _, error) = run_command(&dir, w.watch.as_deref().unwrap_or("")).await;
                state.rt.lock().unwrap().probing.remove(&format!("watch:{}", w.id));
                let changed = error.is_none() && w.watch_fingerprint.as_deref().is_some_and(|f| f != fp);
                let at = Utc::now().to_rfc3339();
                let before = w.watch_output.clone().unwrap_or_default();
                let Ok(Some(a)) = state.db.update_agent(&a.id, |a| {
                    if let Some(x) = a.wakes.iter_mut().find(|x| x.id == w.id) {
                        x.watch_checked_at = Some(at.clone());
                        if error.is_none() {
                            x.watch_fingerprint = Some(fp.clone());
                            x.watch_output = Some(output.clone());
                        }
                    }
                }) else {
                    return;
                };
                emit_agent(&state, &a);
                if changed && let Some(mut w) = a.wakes.iter().find(|x| x.id == w.id).cloned() {
                    w.reason = format!("{}\n\nBefore the change the output was:\n```\n{before}\n```", w.reason);
                    fire(&state, &a, &w, true);
                }
            });
        }
    }
}

fn fire(state: &AppState, a: &Agent, w: &Wake, watched: bool) {
    let Ok(Some(a)) = state.db.update_agent(&a.id, |a| a.wakes.retain(|x| x.id != w.id)) else { return };
    emit_agent(state, &a);
    let reason = if watched { format!("Watched output changed: {}", first_line(&w.reason)) } else { format!("Its own wake: {}", first_line(&w.reason)) };
    start_heartbeat_run(state, &a, wake_prompt(w, watched), &reason);
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

// ---- run end ------------------------------------------------------------

/// A heartbeat run (trigger "schedule") ended: whether it was a silent acknowledgement, which then leaves no
/// Unread reply. Logs it and keeps the agent's ack count.
pub fn run_ended(state: &AppState, agent_id: &str, last_text: &str, error: Option<&str>) -> bool {
    let note = state.rt.lock().unwrap().heartbeat_acks.remove(agent_id);
    let acked = error.is_none() && (note.is_some() || last_text.trim() == ACK);
    let (outcome, detail) = match (error, acked) {
        (Some(e), _) => ("error", first_line(e).to_string()),
        (None, true) => ("ack", note.unwrap_or_default()),
        (None, false) => ("acted", clip(first_line(last_text), 200)),
    };
    let _ = state.db.end_beat(agent_id, outcome, &detail);
    if let Ok(Some(a)) = state.db.update_agent(agent_id, |a| {
        if acked {
            a.acks_in_row += 1;
        } else if error.is_none() {
            a.acks_in_row = 0;
            a.last_acted_at = Some(Utc::now().to_rfc3339());
        }
    }) {
        emit_agent(state, &a);
    }
    state.emit(crate::state::Event::Heartbeat { agent_id: agent_id.into() });
    acked
}

// ---- MCP ----------------------------------------------------------------

pub fn mcp_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "schedule_wake",
            "description": "Set when you next wake up on your own, instead of waiting for the next heartbeat check. Give in_minutes, in_hours or at (RFC 3339), and the reason (it's shown to you when you wake, and to the user in the Autonomy tab). Add watch, a read-only shell command (like `gh pr checks 412`), to be woken early when its output changes. While you have a wake set and no heartbeat probes, the regular heartbeat waits for it.",
            "inputSchema": { "type": "object", "properties": {
                "in_minutes": { "type": "integer", "description": "Minutes from now." },
                "in_hours": { "type": "number", "description": "Or hours from now." },
                "at": { "type": "string", "description": "Or an RFC 3339 time." },
                "reason": { "type": "string", "description": "What you'll do then, one line." },
                "watch": { "type": "string", "description": "Optional read-only command; its output changing wakes you early." }
            }, "required": ["reason"] }
        }),
        json!({
            "name": "add_probe",
            "description": "Add a heartbeat probe: a read-only shell command Loft runs in your main project at every heartbeat check, with no model. You're woken only when its output changes (its first run is the baseline), and you're shown the before and after. Use it for what you'd otherwise wake up to look at: `gh pr list --author @me --json number,statusCheckRollup`, `gh issue list --json number,title`, `git ls-remote origin HEAD`. Keep the output stable: no timestamps or counters that change every run. The user can turn a probe off; don't add it again then.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Short name, like \"CI of my PRs\"." },
                "command": { "type": "string", "description": "Read-only shell command; under a minute." },
                "why": { "type": "string", "description": "What you'll do when its output changes, one line. Shown to you on that wake and to the user." }
            }, "required": ["name", "command", "why"] }
        }),
        json!({
            "name": "remove_probe",
            "description": "Remove one of your heartbeat probes by its id (from list_wakes) when you no longer need it.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] }
        }),
        json!({
            "name": "list_wakes",
            "description": "List your heartbeat probes, the wakes you set with schedule_wake, and when your next heartbeat check is.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "cancel_wake",
            "description": "Cancel a wake you set, by its id from list_wakes.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] }
        }),
        json!({
            "name": "heartbeat_ok",
            "description": "On a heartbeat or scheduled wake: say nothing needs doing. The run then leaves no unread reply and sends no notification; the note goes to the heartbeat log only. Call it as your last action.",
            "inputSchema": { "type": "object", "properties": {
                "note": { "type": "string", "description": "One line on what you checked." }
            } }
        })
    ]
}

pub async fn mcp_call(state: &AppState, me: &Agent, name: &str, args: &Value) -> Option<Result<String, String>> {
    let s = |k: &str| args[k].as_str().unwrap_or("").trim().to_string();
    Some(match name {
        "heartbeat_ok" => {
            state.rt.lock().unwrap().heartbeat_acks.insert(me.id.clone(), s("note"));
            Ok("Acknowledged: this run ends quietly. Stop here.".into())
        }
        "list_wakes" => Ok(describe_wakes(me)),
        "cancel_wake" => {
            let id = s("id");
            if !me.wakes.iter().any(|w| w.id == id) {
                return Some(Err(format!("No wake {id}. Call list_wakes.")));
            }
            match state.db.update_agent(&me.id, |a| a.wakes.retain(|w| w.id != id)) {
                Ok(Some(a)) => {
                    emit_agent(state, &a);
                    Ok("Cancelled.".into())
                }
                _ => Err("couldn't save".into()),
            }
        }
        "schedule_wake" => schedule_wake(state, me, args).await,
        "add_probe" => add_probe(state, me, args).await,
        "remove_probe" => {
            let id = s("id");
            if !me.heartbeat.probes.iter().any(|p| p.id == id) {
                return Some(Err(format!("No probe {id}. Call list_wakes.")));
            }
            match state.db.update_agent(&me.id, |a| a.heartbeat.probes.retain(|p| p.id != id)) {
                Ok(Some(a)) => {
                    emit_agent(state, &a);
                    Ok("Removed.".into())
                }
                _ => Err("couldn't save".into()),
            }
        }
        _ => return None,
    })
}

fn describe_wakes(a: &Agent) -> String {
    let next = a.next_run_at.as_deref().and_then(parse_t).filter(|_| a.interval_minutes > 0);
    let mut s = match next {
        Some(t) => format!("Next heartbeat check: {} ({}).", local_hm(t), if !a.heartbeat.probes.iter().any(|p| p.enabled) { "wakes you unless you have a wake set" } else { "runs your probes; wakes you only on a change" }),
        None => "No regular heartbeat: you only wake for the wakes you set, and messages.".into(),
    };
    if a.heartbeat.probes.is_empty() {
        s += "\nNo probes.";
    } else {
        s += "\nProbes:";
    }
    for p in &a.heartbeat.probes {
        s += &format!("\n- {} {}: `{}`{}", p.id, p.name, p.command, if p.enabled { "" } else { " (turned off by the user)" });
    }
    if a.wakes.is_empty() {
        s += "\nNo wakes set.";
    } else {
        s += "\nWakes:";
    }
    for w in &a.wakes {
        let off = if w.enabled { "" } else { " (turned off by the user)" };
        s += &format!("\n- {} at {}{off}: {}", w.id, parse_t(&w.at).map(local_hm).unwrap_or_default(), w.reason);
        if let Some(c) = &w.watch {
            s += &format!(" (watching `{c}`)");
        }
    }
    s
}

async fn schedule_wake(state: &AppState, me: &Agent, args: &Value) -> Result<String, String> {
    let reason = args["reason"].as_str().unwrap_or("").trim().to_string();
    if reason.is_empty() {
        return Err("reason is required: what you'll do when you wake".into());
    }
    let now = Utc::now();
    // Models sometimes send numbers as text, or hours: take both.
    let num = |k: &str| args[k].as_f64().or_else(|| args[k].as_str().and_then(|v| v.trim().parse().ok()));
    let minutes = num("in_minutes").or_else(|| num("in_hours").map(|h| h * 60.0)).map(|m| m.round() as i64);
    let at = match (minutes, args["at"].as_str()) {
        (Some(m), _) => now + Duration::minutes(m),
        (None, Some(t)) => parse_t(t).ok_or("at must be an RFC 3339 time, like 2026-12-03T15:00:00Z")?,
        _ => return Err("give in_minutes or at".into()),
    };
    let (lo, hi) = (MIN_WAKE, MAX_WAKE);
    let mins = (at - now).num_minutes();
    let (at, note) = if mins < lo {
        (now + Duration::minutes(lo), format!(" Moved to the soonest allowed, {} from now.", fmt_minutes(lo)))
    } else if mins > hi {
        (now + Duration::minutes(hi), format!(" Moved to the latest allowed, {} from now.", fmt_minutes(hi)))
    } else {
        (at, String::new())
    };
    if me.wakes.iter().filter(|w| w.enabled).count() >= MAX_WAKES {
        return Err(format!("You already have {MAX_WAKES} wakes set. Cancel one first (list_wakes)."));
    }
    let watch = args["watch"].as_str().map(str::trim).filter(|c| !c.is_empty()).map(String::from);
    let mut w = Wake { id: format!("w{}", &uuid::Uuid::new_v4().simple().to_string()[..6]), at: at.to_rfc3339(), reason, created_at: now.to_rfc3339(), enabled: true, watch: watch.clone(), watch_fingerprint: None, watch_output: None, watch_checked_at: None };
    let mut extra = String::new();
    if let Some(c) = &watch {
        // The baseline: what the output is now.
        let (fp, output, code, error) = run_command(&probe_dir(state, me), c).await;
        if let Some(e) = error {
            return Err(format!("The watch command failed: {e}. Fix it or leave watch out."));
        }
        w.watch_fingerprint = Some(fp);
        w.watch_output = Some(output.clone());
        w.watch_checked_at = Some(now.to_rfc3339());
        extra = format!(
            " Watching `{c}` every {} (exit {}); its output now:\n{}",
            fmt_minutes(MIN_WAKE),
            code.map_or("?".into(), |c| c.to_string()),
            clip(&output, 600)
        );
    }
    let a = state.db.update_agent(&me.id, |a| {
        a.wakes.push(w.clone());
        a.wakes.sort_by(|x, y| x.at.cmp(&y.at));
    });
    match a {
        Ok(Some(a)) => {
            emit_agent(state, &a);
            Ok(format!("Wake {} set for {}.{note}{extra}", w.id, local_hm(at)))
        }
        _ => Err("couldn't save".into()),
    }
}

async fn add_probe(state: &AppState, me: &Agent, args: &Value) -> Result<String, String> {
    let s = |k: &str| args[k].as_str().unwrap_or("").trim().to_string();
    let (name, command, why) = (s("name"), s("command"), s("why"));
    if command.is_empty() || name.is_empty() {
        return Err("name and command are required".into());
    }
    if let Some(p) = me.heartbeat.probes.iter().find(|p| p.command == command) {
        return Err(if p.enabled {
            format!("You have this probe already: {} ({}).", p.name, p.id)
        } else {
            format!("The user turned this probe off ({}). Don't add it again; ask them if you think it's needed.", p.name)
        });
    }
    if me.heartbeat.probes.len() >= MAX_PROBES {
        return Err(format!("You have {MAX_PROBES} probes already. Remove one first (list_wakes)."));
    }
    // Its first run, now: the baseline, and a check that it works.
    let (fp, output, code, error) = run_command(&probe_dir(state, me), &command).await;
    if let Some(e) = error {
        return Err(format!("The command failed: {e}. Fix it and add it again."));
    }
    // A probe that fails now would only ever report its failure: it's refused, with why.
    if code != Some(0) {
        return Err(format!("Not added: the command exited with {}. Its output:\n{}\nFix it (run it yourself first) and add it again.", code.map_or("a signal".into(), |c| c.to_string()), clip(&output, 600)));
    }
    let now = Utc::now().to_rfc3339();
    let p = Probe {
        id: format!("p{}", &uuid::Uuid::new_v4().simple().to_string()[..6]),
        name,
        command,
        why,
        enabled: true,
        created_at: now.clone(),
        last: Some(ProbeRun { fingerprint: fp, output: output.clone(), exit_code: code, checked_at: now.clone(), changed_at: now, error: None }),
    };
    match state.db.update_agent(&me.id, |a| a.heartbeat.probes.push(p.clone())) {
        Ok(Some(a)) => {
            emit_agent(state, &a);
            let every = if a.interval_minutes > 0 { format!("every {}", fmt_minutes(a.interval_minutes)) } else { "once the user turns your heartbeat on (it's off now)".into() };
            Ok(format!(
                "Probe {} added. Loft runs it {every} and wakes you when its output changes. Exit {}; output now:\n{}",
                p.id,
                code.map_or("?".into(), |c| c.to_string()),
                clip(&output, 600)
            ))
        }
        _ => Err("couldn't save".into()),
    }
}

// ---- HTTP ---------------------------------------------------------------

/// GET /api/agents/{id}/heartbeats: the log, newest first.
pub async fn list(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Value> {
    state.db.get_agent(&id)?.ok_or_else(not_found)?;
    Ok(Json(json!({ "beats": state.db.list_beats(&id, 100)? })))
}

/// POST /api/agents/{id}/heartbeat/check: run the probes now, without waking the model. Says what changed.
pub async fn check_now(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Value> {
    let a = state.db.get_agent(&id)?.ok_or_else(not_found)?;
    if a.heartbeat.probes.is_empty() {
        return Err(bad("add a probe first"));
    }
    if !state.rt.lock().unwrap().probing.insert(id.clone()) {
        return Err(bad("its probes are running already"));
    }
    let c = check_probes(&state, &id).await;
    state.rt.lock().unwrap().probing.remove(&id);
    let c = c.ok_or_else(not_found)?;
    let names: Vec<String> = c.changed.iter().map(|(p, _)| p.name.clone()).collect();
    let reason = if names.is_empty() { format!("Checked by hand: no change in {} probes", c.checked) } else { format!("Checked by hand: changed {}", names.join(", ")) };
    let _ = state.db.add_beat(&id, "skipped", &reason, &c.failed.join("; "));
    state.emit(crate::state::Event::Heartbeat { agent_id: id.clone() });
    Ok(Json(json!({ "changed": names, "failed": c.failed })))
}

#[derive(Deserialize)]
pub struct Toggle {
    enabled: bool,
}

/// POST /api/agents/{id}/probes/{pid}: the user turns a probe the agent added on or off.
pub async fn toggle_probe(State(state): State<AppState>, Path((id, pid)): Path<(String, String)>, Json(t): Json<Toggle>) -> ApiResult<Value> {
    let a = state.db.get_agent(&id)?.ok_or_else(not_found)?;
    if !a.heartbeat.probes.iter().any(|p| p.id == pid) {
        return Err(not_found());
    }
    let a = state
        .db
        .update_agent(&id, |a| {
            for p in a.heartbeat.probes.iter_mut().filter(|p| p.id == pid) {
                p.enabled = t.enabled;
            }
        })?
        .ok_or_else(not_found)?;
    emit_agent(&state, &a);
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/agents/{id}/wakes/{wid}: the user turns a wake the agent set on or off.
pub async fn toggle_wake(State(state): State<AppState>, Path((id, wid)): Path<(String, String)>, Json(t): Json<Toggle>) -> ApiResult<Value> {
    let a = state.db.get_agent(&id)?.ok_or_else(not_found)?;
    if !a.wakes.iter().any(|w| w.id == wid) {
        return Err(not_found());
    }
    let a = state
        .db
        .update_agent(&id, |a| {
            for w in a.wakes.iter_mut().filter(|w| w.id == wid) {
                w.enabled = t.enabled;
            }
        })?
        .ok_or_else(not_found)?;
    emit_agent(&state, &a);
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
#[cfg_attr(not(unix), allow(dead_code, unused_imports))]
mod tests {
    use super::*;

    fn agent(st: &AppState) -> Agent {
        crate::tasks::tests::agent(st, "Beater")
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn only_the_agent_adds_probes_and_one_the_user_turned_off_stays_off() {
        let st = crate::tasks::tests::state();
        let a = agent(&st);
        let r = mcp_call(&st, &a, "add_probe", &json!({ "name": "Echo", "command": "echo hi", "why": "say hi back" })).await.unwrap().unwrap();
        assert!(r.contains("added") && r.contains("hi"), "{r}");
        let a = st.db.get_agent(&a.id).unwrap().unwrap();
        let p = a.heartbeat.probes[0].clone();
        assert!(p.enabled && p.last.is_some(), "added on, with its baseline");
        assert!(mcp_call(&st, &a, "add_probe", &json!({ "name": "Again", "command": "echo hi", "why": "x" })).await.unwrap().unwrap_err().contains("already"));
        assert!(mcp_call(&st, &a, "add_probe", &json!({ "name": "Broken", "command": "", "why": "x" })).await.unwrap().is_err());
        let r = mcp_call(&st, &a, "add_probe", &json!({ "name": "Fails", "command": "echo nope; exit 3", "why": "x" })).await.unwrap().unwrap_err();
        assert!(r.contains("exited with 3") && r.contains("nope"), "{r}");
        // The user turns it off: it isn't run, and the agent can't add it back.
        st.db.update_agent(&a.id, |x| x.heartbeat.probes[0].enabled = false).unwrap();
        let a = st.db.get_agent(&a.id).unwrap().unwrap();
        assert!(mcp_call(&st, &a, "add_probe", &json!({ "name": "Again", "command": "echo hi", "why": "x" })).await.unwrap().unwrap_err().contains("turned this probe off"));
        assert_eq!(check_probes(&st, &a.id).await.unwrap().checked, 0);
        assert!(mcp_call(&st, &a, "list_wakes", &json!({})).await.unwrap().unwrap().contains("(turned off by the user)"));
        mcp_call(&st, &a, "remove_probe", &json!({ "id": p.id })).await.unwrap().unwrap();
        assert!(st.db.get_agent(&a.id).unwrap().unwrap().heartbeat.probes.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn the_first_check_is_a_baseline_and_only_a_change_counts() {
        let st = crate::tasks::tests::state();
        let a = agent(&st);
        let file = crate::testdir::for_this_test("heartbeat-probe").join("v");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "one").unwrap();
        // Added with its first run, the baseline.
        mcp_call(&st, &a, "add_probe", &json!({ "name": "file", "command": format!("cat {}", file.display()), "why": "read it" })).await.unwrap().unwrap();
        let c = check_probes(&st, &a.id).await.unwrap();
        assert!(c.changed.is_empty(), "same output");
        std::fs::write(&file, "two").unwrap();
        let c = check_probes(&st, &a.id).await.unwrap();
        assert_eq!(c.changed.len(), 1);
        assert_eq!(c.changed[0].1.as_ref().unwrap().output, "one");
        let p = changes_prompt(&st.db.get_agent(&a.id).unwrap().unwrap(), &c.changed);
        assert!(p.contains("You added it to: read it\nBefore:\n```\none\n```\nNow:\n```\ntwo\n```"), "{p}");
    }

    #[test]
    fn an_ack_is_quiet_and_counted_and_a_reply_resets_the_count() {
        let st = crate::tasks::tests::state();
        let a = agent(&st);
        st.db.add_beat(&a.id, "woke", "Every 30 min", "").unwrap();
        st.rt.lock().unwrap().heartbeat_acks.insert(a.id.clone(), "nothing new".into());
        assert!(run_ended(&st, &a.id, "All quiet.", None));
        st.db.add_beat(&a.id, "woke", "Every 30 min", "").unwrap();
        assert!(run_ended(&st, &a.id, " HEARTBEAT_OK\n", None), "the reply alone acks too");
        assert_eq!(st.db.get_agent(&a.id).unwrap().unwrap().acks_in_row, 2);
        st.db.add_beat(&a.id, "woke", "Every 30 min", "").unwrap();
        assert!(!run_ended(&st, &a.id, "Opened PR #3", None));
        let b = st.db.get_agent(&a.id).unwrap().unwrap();
        assert_eq!((b.acks_in_row, b.last_acted_at.is_some()), (0, true));
        let beats = st.db.list_beats(&a.id, 10).unwrap();
        let outcomes: Vec<&str> = beats.iter().map(|b| b.outcome.as_str()).collect();
        assert_eq!(outcomes, ["acted", "ack", "ack"]);
        assert_eq!(beats[2].detail, "nothing new");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_wake_is_kept_within_the_agents_bounds() {
        let st = crate::tasks::tests::state();
        let a = agent(&st);
        let r = mcp_call(&st, &a, "schedule_wake", &json!({ "in_minutes": 1, "reason": "look at CI" })).await.unwrap().unwrap();
        assert!(r.contains("soonest allowed, 5 min"), "{r}");
        let a = st.db.get_agent(&a.id).unwrap().unwrap();
        let r = mcp_call(&st, &a, "schedule_wake", &json!({ "in_minutes": 999999, "reason": "later" })).await.unwrap().unwrap();
        assert!(r.contains("latest allowed, 7 d"), "{r}");
        let a = st.db.get_agent(&a.id).unwrap().unwrap();
        assert_eq!(a.wakes.len(), 2);
        assert!(mcp_call(&st, &a, "schedule_wake", &json!({ "in_minutes": 10 })).await.unwrap().is_err(), "a reason is required");
        let r = mcp_call(&st, &a, "schedule_wake", &json!({ "in_hours": "1.5", "reason": "hours as text" })).await.unwrap().unwrap();
        assert!(r.starts_with("Wake ") && !r.contains("allowed"), "{r}");
        let a = st.db.get_agent(&a.id).unwrap().unwrap();
        let listed = mcp_call(&st, &a, "list_wakes", &json!({})).await.unwrap().unwrap();
        assert!(listed.contains("look at CI") && listed.contains("later"), "{listed}");
        let id = a.wakes[0].id.clone();
        mcp_call(&st, &a, "cancel_wake", &json!({ "id": id })).await.unwrap().unwrap();
        assert_eq!(st.db.get_agent(&a.id).unwrap().unwrap().wakes.len(), 2);
    }
}
