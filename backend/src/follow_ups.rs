//! Follow-ups (spec #733): problems an agent finds during a Delivery that the ticket under work didn't cause. The
//! agent hands them to Loft with its verdict (`review_ticket`) or its submit (`submit_ticket`), and Loft creates each
//! as a Loft issue labelled `follow-up`: a kind of issue that is never built as it is, so it has no
//! `ready-for-agent`, no agent and no owner, and is never published to GitHub on its own (`mirror::auto_publish`).
//! An agent that meets an open Follow-up of the project again names it in `seen_again` instead, and Loft counts the
//! sighting; one that sees it no longer happens names it in `no_longer_happens`, and Loft closes it. Outside a Delivery
//! (a check-in), any agent does all three with `report_follow_ups` (#742).

use crate::db::{Delivery, DeliveryTicket, FollowUp, FollowUpClosed, Sighting, Task};
use crate::state::AppState;
use serde_json::{Value, json};

/// The label that marks a Loft issue as a Follow-up.
pub const LABEL: &str = "follow-up";

/// A Follow-up's severities, lowest first.
pub const SEVERITIES: [&str; 3] = ["low", "medium", "high"];

/// Whether `t` is a Follow-up.
pub fn is_follow_up(t: &Task) -> bool {
    t.labels.iter().any(|l| l.eq_ignore_ascii_case(LABEL))
}

/// One Follow-up as an agent hands it in, checked whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Handed {
    pub title: String,
    pub severity: String,
    pub problem: String,
    pub how_to_see: String,
    pub fix: String,
}

/// The JSON schema of the `follow_ups` argument `review_ticket` and `submit_ticket` take.
pub fn schema() -> Value {
    json!({
        "type": "array",
        "description": "Problems you found that this ticket didn't cause (an older bug, a weakness in code the ticket didn't touch): Loft creates a Loft issue labelled `follow-up` for each, which doesn't hold the ticket. A problem in the code the ticket brought is never a Follow-up: it's changes. Every field is required: Loft refuses the whole call, and takes nothing in, when one is missing.",
        "items": { "type": "object", "properties": {
            "title": { "type": "string", "description": "What the problem is, in a few words." },
            "severity": { "type": "string", "enum": SEVERITIES, "description": "How much it hurts: low, medium or high." },
            "problem": { "type": "string", "description": "What's wrong." },
            "how_to_see": { "type": "string", "description": "How to see it: the steps, the file and line, or the command." },
            "fix": { "type": "string", "description": "The fix you suggest." }
        }, "required": ["title", "severity", "problem", "how_to_see", "fix"] }
    })
}

/// The JSON schema of the `seen_again` argument `review_ticket` and `submit_ticket` take.
pub fn seen_again_schema() -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "description": "The ids of the project's open Follow-ups (your brief lists them) that you met again: Loft counts each sighting, with this ticket, on the Follow-up that exists instead of creating another. Loft refuses the whole call, and takes nothing in, when an id isn't an open Follow-up of the project."
    })
}

/// The JSON schema of the `no_longer_happens` argument `review_ticket` and `submit_ticket` take.
pub fn no_longer_schema() -> Value {
    json!({
        "type": "array",
        "description": "The project's open Follow-ups (your brief lists them) that you checked no longer happen: Loft closes each, saying in its thread who told it and at which commit. Loft refuses the whole call, and takes nothing in, when an id isn't an open Follow-up of the project.",
        "items": { "type": "object", "properties": {
            "id": { "type": "string", "description": "The Follow-up's id." },
            "commit": { "type": "string", "description": "The SHA of the commit you checked it at." }
        }, "required": ["id", "commit"] }
    })
}

/// What an agent hands in about Follow-ups with its verdict or its submit: new ones, the ids of open ones it met again,
/// and open ones it saw no longer happen, each with the commit it checked at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Given {
    pub new: Vec<Handed>,
    pub seen_again: Vec<String>,
    pub no_longer: Vec<(String, String)>,
}

/// A list argument, or one sent as a JSON string, as some clients do. None given is an empty list.
fn list_arg(args: &Value, key: &str) -> Result<Vec<Value>, ()> {
    let v = match &args[key] {
        Value::Null => return Ok(vec![]),
        Value::String(s) if s.trim().is_empty() => return Ok(vec![]),
        Value::String(s) => serde_json::from_str(s).map_err(|_| ())?,
        v => v.clone(),
    };
    v.as_array().cloned().ok_or(())
}

/// Everything about Follow-ups in `args`, its shape checked whole (see [`handed_in`]); whether the ids are open
/// Follow-ups of the project is [`made`]'s to check. An error ends with `after`.
pub fn given(args: &Value, after: &str) -> Result<Given, String> {
    let new = handed_in(args, after)?;
    let id_of = |v: &Value| v.as_str().map(|s| s.trim().trim_matches('`').trim().to_string()).unwrap_or_default();
    let seen = list_arg(args, "seen_again").map_err(|_| format!("seen_again must be a list of Follow-up ids. {after}"))?;
    let mut seen_again: Vec<String> = vec![];
    for id in seen.iter().map(id_of) {
        if id.is_empty() {
            return Err(format!("seen_again must be a list of Follow-up ids, and one is empty. {after}"));
        }
        if !seen_again.contains(&id) {
            seen_again.push(id);
        }
    }
    let gone = list_arg(args, "no_longer_happens").map_err(|_| format!("no_longer_happens must be a list of Follow-ups, each with its `id` and the `commit` you checked it at. {after}"))?;
    let mut no_longer: Vec<(String, String)> = vec![];
    let mut wrong = vec![];
    for (i, e) in gone.iter().enumerate() {
        let (id, commit) = (id_of(&e["id"]), id_of(&e["commit"]));
        let name = if id.is_empty() { format!("no_longer_happens {}", i + 1) } else { format!("no_longer_happens {} (`{id}`)", i + 1) };
        if id.is_empty() || commit.is_empty() {
            let missing = [("id", &id), ("commit", &commit)].into_iter().filter(|(_, v)| v.is_empty()).map(|(k, _)| format!("`{k}`")).collect::<Vec<_>>().join(", ");
            wrong.push(format!("{name} has no {missing}"));
        } else if !(7..=40).contains(&commit.len()) || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
            wrong.push(format!("{name}'s `commit` is \"{commit}\": give the SHA of the commit you checked it at"));
        } else if seen_again.contains(&id) {
            wrong.push(format!("{name} is in `seen_again` too: a Follow-up you met again still happens"));
        } else if !no_longer.iter().any(|(x, _)| *x == id) {
            no_longer.push((id, commit.to_lowercase()));
        }
    }
    if !wrong.is_empty() {
        return Err(format!("{}. {after}", wrong.join("; ")));
    }
    Ok(Given { new, seen_again, no_longer })
}

/// The Follow-ups in `args["follow_ups"]` (a list, or one sent as a JSON string, as some clients do), each checked:
/// an error names every field missing, ending with `after`, what the caller says was (not) done. None given is an
/// empty list.
pub fn handed_in(args: &Value, after: &str) -> Result<Vec<Handed>, String> {
    let list = list_arg(args, "follow_ups").map_err(|_| format!("follow_ups must be a list of Follow-ups, each with `title`, `severity`, `problem`, `how_to_see` and `fix`. {after}"))?;
    let mut out = Vec::new();
    let mut wrong = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let field = |k: &str| e[k].as_str().map(str::trim).unwrap_or_default().to_string();
        let h = Handed { title: field("title").split_whitespace().collect::<Vec<_>>().join(" "), severity: field("severity").to_lowercase(), problem: field("problem"), how_to_see: field("how_to_see"), fix: field("fix") };
        let fields = [("title", &h.title), ("severity", &h.severity), ("problem", &h.problem), ("how_to_see", &h.how_to_see), ("fix", &h.fix)];
        let missing: Vec<&str> = fields.into_iter().filter(|(_, v)| v.is_empty()).map(|(k, _)| k).collect();
        let name = if h.title.is_empty() { format!("Follow-up {}", i + 1) } else { format!("Follow-up {} (\"{}\")", i + 1, h.title) };
        if !missing.is_empty() {
            let fields = missing.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
            wrong.push(format!("{name} has no {fields}"));
        } else if !SEVERITIES.contains(&h.severity.as_str()) {
            wrong.push(format!("{name}'s `severity` is \"{}\": it must be low, medium or high", h.severity));
        } else {
            out.push(h);
        }
    }
    if !wrong.is_empty() {
        return Err(format!(
            "{}. Every Follow-up needs its `title`, `severity` (low, medium or high), `problem` (what's wrong), `how_to_see` and `fix` (the fix you suggest). {after}",
            wrong.join("; ")
        ));
    }
    Ok(out)
}

/// What a verdict or submit does to Follow-ups, checked and not saved yet ([`made`]): the new issues, the open
/// Follow-ups seen again and those that no longer happen, with the commit they were checked at.
#[derive(Debug, Clone, Default)]
pub struct Made {
    /// The agent that handed them in, its name and its role.
    pub by: String,
    by_name: String,
    role: String,
    pub new: Vec<Task>,
    pub seen: Vec<(Task, Sighting)>,
    pub no_longer: Vec<(Task, String)>,
    /// Where it was found: `on ticket #7 "Title", in the Delivery of spec #3`, or `during a check-in`.
    on: String,
    who: String,
}

impl Made {
    pub fn is_empty(&self) -> bool {
        self.new.is_empty() && self.seen.is_empty() && self.no_longer.is_empty()
    }
}

/// The Follow-ups `given` by `by` (in `role`) on ticket `t` of `d` (None: the whole spec PR, in the final review),
/// checked, not saved yet: the new issues' ids are known, so the verdict can link them before it's posted. Every id
/// seen again or no longer happening must be an open Follow-up of `d`'s project: otherwise the error names each that
/// isn't, and why, ending with `after`.
pub fn made(state: &AppState, d: &Delivery, t: Option<&DeliveryTicket>, by: &crate::db::Agent, role: &str, given: &Given, after: &str) -> Result<Made, String> {
    let sighting = Sighting {
        by: by.id.clone(),
        by_name: by.name.clone(),
        role: role.into(),
        ticket: t.map_or(0, |t| t.number),
        ticket_id: t.map(|t| t.id.clone()).unwrap_or_default(),
        ticket_title: t.map(|t| t.title.clone()).unwrap_or_default(),
        ticket_repo: t.map(|t| if t.repo.is_empty() { d.repo.clone() } else { t.repo.clone() }).unwrap_or_default(),
        delivery_repo: d.repo.clone(),
        delivery_spec: d.spec,
        at: crate::db::now(),
    };
    let (seen, no_longer) = open_ones(state, d.project.trim(), &sighting, given, "listed in your brief", after)?;
    Ok(Made { by: by.id.clone(), by_name: by.name.clone(), role: role.into(), new: issues(d, t, by, role, &given.new), seen, no_longer, on: format!("on {}", on_line(d, t)), who: who(&by.name, role) })
}

/// The Follow-ups `given` by `by` on a check-in, outside any Delivery, for `project` (#742): as [`made`], with no
/// ticket and no Delivery, and the agent's own role.
pub fn made_on_check_in(state: &AppState, project: &str, by: &crate::db::Agent, given: &Given, after: &str) -> Result<Made, String> {
    let role = if by.role.is_empty() { "custom" } else { by.role.as_str() };
    let sighting = Sighting { by: by.id.clone(), by_name: by.name.clone(), role: role.into(), at: crate::db::now(), ..Default::default() };
    let (seen, no_longer) = open_ones(state, project.trim(), &sighting, given, &format!("listed by `{TOOL}`"), after)?;
    let on = "during a check-in";
    let base = FollowUp { found_by: by.id.clone(), found_by_name: by.name.clone(), role: role.into(), ..Default::default() };
    Ok(Made { by: by.id.clone(), by_name: by.name.clone(), role: role.into(), new: new_issues(project.trim(), by, &who(&by.name, role), on, &base, &given.new), seen, no_longer, on: on.into(), who: who(&by.name, role) })
}

/// "Kiln (Security)": an agent and its role, or its name alone for a Custom one.
fn who(name: &str, role: &str) -> String {
    match role {
        "" | "custom" => name.to_string(),
        r => format!("{name} ({})", crate::planning::role_label(r)),
    }
}

/// The open Follow-ups of `project` that `given` names seen again (each with `sighting`) and no longer happening (each
/// with its commit). Every id must be one: otherwise the error names each that isn't, and why, saying where the open
/// ones are `listed` and ending with `after`.
#[allow(clippy::type_complexity)]
fn open_ones(state: &AppState, project: &str, sighting: &Sighting, given: &Given, listed: &str, after: &str) -> Result<(Vec<(Task, Sighting)>, Vec<(Task, String)>), String> {
    let mut wrong = vec![];
    let mut open = |id: &str, field: &str| -> Option<Task> {
        let why = match state.db.get_task(id).ok().flatten() {
            None => format!("`{field}` names `{id}`, which isn't a Loft issue"),
            Some(f) if !is_follow_up(&f) => format!("`{field}` names \"{}\" (`{id}`), which isn't a Follow-up", f.title),
            Some(f) if f.project.trim() != project => format!("`{field}` names \"{}\" (`{id}`), a Follow-up of the project {}, not of {project}", f.title, if f.project.trim().is_empty() { "(none)" } else { f.project.trim() }),
            Some(f) if f.state() == "closed" => format!("`{field}` names \"{}\" (`{id}`), a Follow-up that is closed ({})", f.title, f.status),
            Some(f) if field == "no_longer_happens" && rewriting(&f) => format!("`{field}` names \"{}\" (`{id}`), a Follow-up the user handed to the Lead: the Lead decides whether it still happens", f.title),
            Some(f) => return Some(f),
        };
        wrong.push(why);
        None
    };
    let seen: Vec<(Task, Sighting)> = given.seen_again.iter().filter_map(|id| open(id, "seen_again")).map(|f| (f, sighting.clone())).collect();
    let no_longer: Vec<(Task, String)> = given.no_longer.iter().filter_map(|(id, c)| open(id, "no_longer_happens").map(|f| (f, c.clone()))).collect();
    if !wrong.is_empty() {
        return Err(format!(
            "{}. Only the project's open Follow-ups, {listed}, can be seen again or closed: hand a new problem in with `follow_ups`. {after}",
            wrong.join("; ")
        ));
    }
    Ok((seen, no_longer))
}

/// The Loft issues for Follow-ups `handed` by `by` (in `role`) on ticket `t` of `d` (None: the whole spec PR, in the
/// final review), not saved yet.
pub fn issues(d: &Delivery, t: Option<&DeliveryTicket>, by: &crate::db::Agent, role: &str, handed: &[Handed]) -> Vec<Task> {
    let base = FollowUp {
        found_by: by.id.clone(),
        found_by_name: by.name.clone(),
        role: role.into(),
        ticket: t.map_or(0, |t| t.number),
        ticket_id: t.map(|t| t.id.clone()).unwrap_or_default(),
        ticket_title: t.map(|t| t.title.clone()).unwrap_or_default(),
        ticket_repo: t.map(|t| if t.repo.is_empty() { d.repo.clone() } else { t.repo.clone() }).unwrap_or_default(),
        delivery_repo: d.repo.clone(),
        delivery_spec: d.spec,
        spec_id: d.spec_id.clone(),
        ..Default::default()
    };
    new_issues(d.project.trim(), by, &who(&by.name, role), &format!("on {}", on_line(d, t)), &base, handed)
}

/// The Loft issues for Follow-ups `handed` by `by` (`who`, as its thread names it) in `project`, found `on` (`on ticket
/// #7 …`, `during a check-in`), each with `base`'s record and its own severity: not saved yet.
fn new_issues(project: &str, by: &crate::db::Agent, who: &str, on: &str, base: &FollowUp, handed: &[Handed]) -> Vec<Task> {
    let ts = crate::db::now();
    let found = format!("Found by {who} {on}.");
    handed
        .iter()
        .map(|h| Task {
            id: uuid::Uuid::new_v4().to_string(),
            title: h.title.clone(),
            description: format!("**What's wrong**\n\n{}\n\n**How to see it**\n\n{}\n\n**Suggested fix**\n\n{}\n\n---\n\n{found}", h.problem, h.how_to_see, h.fix),
            labels: vec![LABEL.into()],
            kind: "todo".into(),
            status: "inbox".into(),
            priority: "normal".into(),
            project: project.to_string(),
            created_by: by.id.clone(),
            created_at: ts.clone(),
            updated_at: ts.clone(),
            follow_up: Some(FollowUp { severity: h.severity.clone(), seen: 1, ..base.clone() }),
            ..Default::default()
        })
        .collect()
}

/// `ticket #7 "Title", in the Delivery of spec #3`: where a Follow-up was found in a Delivery.
fn on_line(d: &Delivery, t: Option<&DeliveryTicket>) -> String {
    let on = match t {
        Some(t) if d.local => format!("ticket \"{}\"", t.title),
        Some(t) => format!("ticket {} \"{}\"", crate::delivery::tag(d, t), t.title),
        None if d.local => format!("the final review of the {} `{}`", crate::delivery::branch_name(d), d.branch),
        None => format!("the final review of {} #{}", if d.standalone { "PR" } else { "spec PR" }, d.pr.unwrap_or_default()),
    };
    format!("{on}, in the Delivery of {}", crate::delivery::subject(d))
}

/// Saves what [`made`] checked: the new Follow-ups, each in the Inbox, with no agent and no owner, and never
/// published; a sighting on each one seen again; and each that no longer happens closed. Each says so in its thread.
pub async fn save(state: &AppState, made: &Made) {
    for t in &made.new {
        if let Err(e) = state.db.save_task(t) {
            tracing::warn!("follow-up \"{}\": couldn't save it: {e}", t.title);
            continue;
        }
        crate::tasks::emit(state, t);
        let fu = t.follow_up.as_ref().expect("made by issues()");
        crate::tasks::log_status(state, t, &t.created_by, &format!("Follow-up handed in by {} ({}), severity {}", fu.found_by_name, crate::planning::role_label(&fu.role), fu.severity));
    }
    for (f, sighting) in &made.seen {
        // Read again: it may have changed since it was checked (the Lead may have rewritten it as a ticket).
        let Some(mut t) = state.db.get_task(&f.id).ok().flatten().filter(is_follow_up) else { continue };
        // One labelled by hand has no record yet: it starts one, found once and low, as the brief listed it.
        let fu = t.follow_up.get_or_insert_with(|| FollowUp { severity: "low".into(), seen: 1, ..Default::default() });
        fu.seen = fu.times_seen() + 1;
        fu.seen_again.push(sighting.clone());
        let times = fu.seen;
        t.updated_at = crate::db::now();
        if let Err(e) = state.db.save_task(&t) {
            tracing::warn!("follow-up \"{}\": couldn't count a sighting: {e}", t.title);
            continue;
        }
        crate::tasks::emit(state, &t);
        crate::tasks::log_status(state, &t, &made.by, &format!("Seen again by {} {}: seen {times}×", made.who, made.on));
    }
    for (f, commit) in &made.no_longer {
        let Some(mut t) = state.db.get_task(&f.id).ok().flatten().filter(is_follow_up) else { continue };
        if t.state() == "closed" || rewriting(&t) {
            continue;
        }
        let before = t.clone();
        let short = &commit[..commit.len().min(7)];
        t.summary = format!("No longer happens: {} checked it at `{short}`.", made.who);
        let line = format!("Closed: {} says it no longer happens, checked at commit `{short}` {}", made.who, made.on);
        let fu = t.follow_up.get_or_insert_with(|| FollowUp { severity: "low".into(), seen: 1, ..Default::default() });
        fu.closed = Some(FollowUpClosed { by: made.by.clone(), by_name: made.by_name.clone(), role: made.role.clone(), commit: commit.clone(), at: crate::db::now(), ..Default::default() });
        if crate::tasks::set_status(state, &mut t, "done", &made.by, Some(&line)) {
            crate::mirror::write_through(state, &before, &t).await;
        }
    }
}

/// The list of Follow-ups `made` for a verdict's or submit's comment: those handed in (a heading, then one line each
/// with its severity and where it is in Loft), those seen again and those that no longer happen. Empty with none.
/// A note in Loft (`local`) links each by its title; on GitHub each is only its Loft issue id, since a Follow-up stays
/// in Loft until the user decides: no title and no Loft address go to a public repo.
pub fn listed(made: &Made, local: bool) -> String {
    if made.is_empty() {
        return String::new();
    }
    let link = |t: &Task| if local { format!("[{}](/issues/{})", t.title, t.id) } else { format!("Loft issue {}", t.id) };
    let sev = |t: &Task| t.follow_up.as_ref().map(|f| f.severity.as_str()).filter(|s| SEVERITIES.contains(s)).unwrap_or("low").to_string();
    let mut parts = vec![];
    if !made.new.is_empty() {
        let lines: Vec<String> = made.new.iter().map(|t| format!("- **{}** {}", sev(t), link(t))).collect();
        parts.push(format!("**Follow-ups** handed in ({}), each a Loft issue:\n{}", made.new.len(), lines.join("\n")));
    }
    if !made.seen.is_empty() {
        let lines: Vec<String> = made.seen.iter().map(|(t, _)| format!("- **{}** {}: seen {}×", sev(t), link(t), t.follow_up.as_ref().map_or(1, |f| f.times_seen()) + 1)).collect();
        parts.push(format!("**Follow-ups** seen again ({}):\n{}", made.seen.len(), lines.join("\n")));
    }
    if !made.no_longer.is_empty() {
        let lines: Vec<String> = made.no_longer.iter().map(|(t, c)| format!("- {}, checked at `{}`", link(t), &c[..c.len().min(7)])).collect();
        parts.push(format!("**Follow-ups** that no longer happen, closed ({}):\n{}", made.no_longer.len(), lines.join("\n")));
    }
    parts.join("\n\n")
}

/// What the tool's answer adds about the Follow-ups `made`: empty with none.
pub fn answer(made: &Made) -> String {
    let new = &made.new;
    let mut out = match new.len() {
        0 => String::new(),
        1 => format!(" Loft created the Follow-up \"{}\" (Loft issue {}): it holds nothing up.", new[0].title, new[0].id),
        n => format!(" Loft created {n} Follow-ups ({}): they hold nothing up.", new.iter().map(|t| format!("\"{}\" ({})", t.title, t.id)).collect::<Vec<_>>().join(", ")),
    };
    let names = |ts: Vec<&Task>| ts.iter().map(|t| format!("\"{}\"", t.title)).collect::<Vec<_>>().join(", ");
    match made.seen.len() {
        0 => {}
        1 => out += &format!(" Loft counted the Follow-up {} as seen again.", names(vec![&made.seen[0].0])),
        n => out += &format!(" Loft counted {n} Follow-ups as seen again: {}.", names(made.seen.iter().map(|(t, _)| t).collect())),
    }
    match made.no_longer.len() {
        0 => {}
        1 => out += &format!(" Loft closed the Follow-up {}: it no longer happens.", names(vec![&made.no_longer[0].0])),
        n => out += &format!(" Loft closed {n} Follow-ups that no longer happen: {}.", names(made.no_longer.iter().map(|(t, _)| t).collect())),
    }
    out
}

/// The user changes a Follow-up's severity from its page: `t` takes it (not saved), and the answer is the line its
/// thread gets once it's saved, None when it was already that. A hand-labelled one starts its record, found once and
/// low. Err on an issue that isn't a Follow-up, or a severity that isn't low, medium or high.
pub fn set_severity(t: &mut Task, severity: &str) -> Result<Option<String>, String> {
    if !is_follow_up(t) {
        return Err("only a Follow-up has a severity".into());
    }
    let severity = severity.trim().to_lowercase();
    if !SEVERITIES.contains(&severity.as_str()) {
        return Err(format!("severity must be one of {}", SEVERITIES.join(" | ")));
    }
    let fu = t.follow_up.get_or_insert_with(|| FollowUp { severity: "low".into(), seen: 1, ..Default::default() });
    let was = if SEVERITIES.contains(&fu.severity.as_str()) { fu.severity.clone() } else { "low".into() };
    fu.severity = severity.clone();
    Ok((was != severity).then(|| format!("Severity changed from {was} to {severity} by you")))
}

/// A Follow-up reopened (by the user, as any issue): it forgets how it was closed, so its page shows it whole again.
pub fn reopened(t: &mut Task) {
    if let Some(fu) = t.follow_up.as_mut() {
        fu.closed = None;
        fu.rewrite = None;
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct DismissBody {
    /// Why, in the user's words: optional.
    reason: String,
}

/// Dismiss: the user closes an open Follow-up as not planned (cancelled), with the reason they give, maybe none. Its
/// thread says so, its page shows who dismissed it and why, and Reopen brings it back.
pub async fn dismiss_route(
    axum::extract::State(state): axum::extract::State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    body: Option<axum::Json<DismissBody>>,
) -> Result<axum::Json<Value>, crate::api::ApiError> {
    use axum::http::StatusCode;
    use crate::api::ApiError;
    let reason: String = body.map(|b| b.0.reason).unwrap_or_default().trim().chars().take(2000).collect();
    let mut t = state.db.get_task(&id)?.ok_or_else(crate::api::not_found)?;
    if !is_follow_up(&t) {
        return Err(crate::api::bad("Only a Follow-up is dismissed: cancel this issue instead."));
    }
    if t.state() == "closed" {
        return Err(ApiError(StatusCode::CONFLICT, format!("This Follow-up is already closed ({}).", t.status)));
    }
    if crate::tasks::is_active(&t) {
        return Err(ApiError(StatusCode::CONFLICT, "An agent is working on this issue. Cancel it first.".into()));
    }
    let before = t.clone();
    let fu = t.follow_up.get_or_insert_with(|| FollowUp { severity: "low".into(), seen: 1, ..Default::default() });
    fu.closed = Some(FollowUpClosed { by: "user".into(), reason: reason.clone(), at: crate::db::now(), ..Default::default() });
    let line = if reason.is_empty() { "Dismissed by you".to_string() } else { format!("Dismissed by you: “{reason}”") };
    if !crate::tasks::set_status(&state, &mut t, "cancelled", "user", Some(&line)) {
        return Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, "couldn't save the issue".into()));
    }
    crate::mirror::write_through(&state, &before, &t).await;
    Ok(axum::Json(json!(state.db.get_task(&id)?.unwrap_or(t))))
}

/// Whether a Lead is rewriting `t` as a ticket now: the user pressed Start delivery, and it's in the Lead's hands
/// (working on it, or waiting for the user's answer to its question).
pub fn rewriting(t: &Task) -> bool {
    is_follow_up(t) && t.state() == "open" && crate::tasks::is_active(t) && t.follow_up.as_ref().is_some_and(|f| f.rewrite.is_some())
}

/// " Found by Kiln Security on #416.": who found a Follow-up and where, for the line that says it became a ticket.
fn found_by_line(t: &Task) -> String {
    let Some(f) = t.follow_up.as_ref().filter(|f| !f.found_by_name.is_empty()) else { return String::new() };
    let on = match () {
        _ if f.ticket > 0 => format!(" on #{}", f.ticket),
        _ if !f.ticket_title.is_empty() => format!(" on “{}”", f.ticket_title),
        _ => String::new(),
    };
    format!(" Found by {}{on}.", f.found_by_name)
}

/// Start delivery on a Follow-up (#740), from its page or its Needs you item: only the user presses it (no tool does).
/// Loft hands it to the project's Lead with the rewrite brief: check the problem still happens, then rewrite it as a
/// Standalone ticket (`rewrite_follow_up`), whose Delivery starts at once. Pressed again while the Lead has it, it
/// wakes nobody: the answer says so (`duplicate`). Refused with no Lead, and on a closed Follow-up.
pub async fn start(state: &AppState, id: &str) -> crate::api::ApiResult<Value> {
    hand_to_lead(state, id, None).await
}

/// The press of Start delivery (`to` None) or of Fix in this Delivery (`to` the spec's repo and number, #741): the
/// project's Lead gets the Follow-up with the brief for it.
async fn hand_to_lead(state: &AppState, id: &str, to: Option<(&str, i64)>) -> crate::api::ApiResult<Value> {
    use crate::api::{ApiError, bad};
    use axum::http::StatusCode;
    // One press at a time: a second one waits, then finds it under way.
    let _held = state.publish_locks.of(&format!("follow-up:{id}")).lock_owned().await;
    let mut t = state.db.get_task(id)?.ok_or_else(crate::api::not_found)?;
    let lead_of = |t: &Task| t.follow_up.as_ref().and_then(|f| f.rewrite.clone()).unwrap_or_default();
    if rewriting(&t) {
        let r = lead_of(&t);
        // Under way only while the Lead's run is alive (or it asked the user): one whose run ended without an answer
        // and wasn't put back yet is pressed again as new.
        if t.status != "in_progress" || crate::agents::is_running(state, &r.lead) {
            return Ok(axum::Json(json!({ "ok": true, "duplicate": true, "rewriting": true, "agent_id": r.lead, "agent_name": r.lead_name, "task": t })));
        }
        let line = format!("{}'s run ended without rewriting it as a ticket or closing it: it's a Follow-up again", r.lead_name);
        if !back_to_open(state, &mut t, &line) {
            return Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, "couldn't save the issue".into()));
        }
    }
    if !is_follow_up(&t) {
        return Err(bad("This isn't a Follow-up any more: reload its page."));
    }
    if t.state() == "closed" {
        return Err(ApiError(StatusCode::CONFLICT, format!("This Follow-up is closed ({}): reopen it first.", t.status)));
    }
    if crate::tasks::is_active(&t) {
        return Err(ApiError(StatusCode::CONFLICT, "An agent is working on this issue. Cancel it first.".into()));
    }
    let project = t.project.trim().to_string();
    if project.is_empty() {
        return Err(bad("Pick a project first: the project's Lead rewrites a Follow-up as a ticket."));
    }
    // Fix in this Delivery: the spec must still take tickets, by GitHub's word when it answers.
    let into = match to {
        Some((repo, spec)) => Some(fix_target(state, &t, repo, spec).await.map_err(|e| ApiError(StatusCode::CONFLICT, e))?),
        None => None,
    };
    let agents = state.db.list_agents()?;
    let finder = t.follow_up.as_ref().map(|f| f.found_by.clone()).unwrap_or_default();
    let lead = crate::delivery::lead_in(&agents, &project, &finder).ok_or_else(|| bad(format!("{project} has no Lead to check it and rewrite it as a ticket: add a Lead to its team, or Dismiss it.")))?;
    let ts = crate::db::now();
    let mut r = crate::db::FollowUpRewrite { lead: lead.id.clone(), lead_name: lead.name.clone(), at: ts.clone(), ..Default::default() };
    if let Some(d) = &into {
        (r.repo, r.spec, r.spec_title) = (d.repo.clone(), d.spec, spec_title(state, d));
    }
    let fu = t.follow_up.get_or_insert_with(|| FollowUp { severity: "low".into(), seen: 1, ..Default::default() });
    fu.rewrite = Some(r);
    t.agent_id = Some(lead.id.clone());
    t.status = "in_progress".into();
    t.error = String::new();
    t.started_at = Some(ts.clone());
    t.completed_at = None;
    t.updated_at = ts;
    state.db.save_task(&t)?;
    crate::tasks::emit(state, &t);
    let (line, brief) = match &into {
        Some(d) => (format!("Fix in this Delivery: sent to {} by you, to check it still happens and add it to spec #{}", lead.name, d.spec), fix_brief(state, &t, d)),
        None => (format!("Start delivery: sent to {} by you, to check it still happens and rewrite it as a ticket", lead.name), rewrite_brief(state, &t)),
    };
    crate::tasks::log_status(state, &t, "user", &line);
    crate::agents::enqueue_with(state, &lead.id, Some(brief), json!({ "task_id": t.id, "task_role": "brief" }), "user");
    Ok(axum::Json(json!({ "ok": true, "duplicate": false, "rewriting": true, "agent_id": lead.id, "agent_name": lead.name, "task": t })))
}

/// Fix in this Delivery (#741): the specs of `t`'s project it can join as one more ticket, each spec's Delivery on
/// GitHub whose spec PR is open, not known to be merged or closed. The Delivery that found it first, then the ones not
/// done (a done one is reopened), the newest first. None for an issue that isn't an open Follow-up, or one the Lead has
/// already.
pub fn fix_choices(state: &AppState, t: &Task) -> Vec<Delivery> {
    if !offers_fix(t) {
        return vec![];
    }
    let (ds, prs) = fix_reads(state);
    fix_choices_in(t, &ds, &prs)
}

/// What [`fix_choices_in`] reads: every Delivery and every PR card. Read once for many Follow-ups (Needs you).
pub fn fix_reads(state: &AppState) -> (Vec<Delivery>, Vec<crate::db::PullRequest>) {
    (state.db.all_deliveries().unwrap_or_default(), state.db.list_pull_requests(None).unwrap_or_default())
}

/// Whether Fix in this Delivery can be offered on `t` at all: an open Follow-up of a project the Lead doesn't have.
fn offers_fix(t: &Task) -> bool {
    is_follow_up(t) && t.state() == "open" && !crate::tasks::is_active(t) && !t.project.trim().is_empty()
}

/// [`fix_choices`] from Deliveries `ds` and PR cards `prs` already read.
pub fn fix_choices_in(t: &Task, ds: &[Delivery], prs: &[crate::db::PullRequest]) -> Vec<Delivery> {
    if !offers_fix(t) {
        return vec![];
    }
    let project = t.project.trim();
    let mut ds: Vec<Delivery> = ds.iter().filter(|d| d.project.trim() == project && takes_fixes(d, prs)).cloned().collect();
    ds.sort_by_key(|d| (!found_in(t, d), done(d), std::cmp::Reverse(d.spec)));
    ds
}

/// Whether `d` can take a Follow-up as one more ticket: a spec's Delivery on GitHub with its spec PR, and that PR isn't
/// known to be merged or closed, by its card in `prs` or by what Loft last read on GitHub (`pr_ended`).
fn takes_fixes(d: &Delivery, prs: &[crate::db::PullRequest]) -> bool {
    let card = d.pr.and_then(|n| prs.iter().find(|p| p.slug == d.repo && p.number == n));
    !d.local && !d.standalone && d.pr.is_some() && d.state != "merged" && d.pr_ended.is_empty() && card.is_none_or(|p| p.state == "open" && !p.gone)
}

/// GitHub says `d`'s spec PR is merged or closed now (`how`): Loft keeps it on the Delivery, and its card (when it has
/// one) is read again, so Fix in this Delivery stops offering the spec.
async fn spec_pr_ended(state: &AppState, d: &Delivery, how: &str) {
    crate::delivery::update(state, &d.repo, d.spec, |d| d.pr_ended = how.into());
    crate::delivery::track_pr(state, d).await;
}

/// "merged" or "closed" when GitHub's PR `p` is, None while it's open.
fn ended_how(p: &Value) -> Option<&'static str> {
    (p["state"] != "open").then(|| if p["merged"] == true || p["merged_at"].is_string() { "merged" } else { "closed" })
}

/// Whether Follow-up `t` was found in `d`.
fn found_in(t: &Task, d: &Delivery) -> bool {
    t.follow_up.as_ref().is_some_and(|f| f.delivery_spec == d.spec && f.delivery_repo.eq_ignore_ascii_case(&d.repo))
}

/// Whether `d` is done (its spec PR marked or found ready): a Follow-up joining it reopens it.
fn done(d: &Delivery) -> bool {
    matches!(d.state.as_str(), "ready" | "settled")
}

/// The title of `d`'s spec, from its Loft issue; its subject ("spec #40") when Loft has none.
fn spec_title(state: &AppState, d: &Delivery) -> String {
    let issue = state.db.task_of_issue(&d.repo, d.spec).ok().flatten();
    crate::delivery::title_of(d, issue.as_ref().map(|t| t.title.as_str()))
}

/// One choice of Fix in this Delivery's dialog: the spec, a line on where its Delivery is ("#412 · In Delivery · 3 of
/// 5 tickets", "#420 · Done, PR #425 not merged · Loft reopens it"), and whether it's the one that found it.
fn choice_json(state: &AppState, t: &Task, d: &Delivery) -> Value {
    let pr = d.pr.unwrap_or_default();
    let total = d.tickets.len();
    let line = match d.state.as_str() {
        _ if done(d) => format!("#{} · Done, PR #{pr} not merged · Loft reopens it", d.spec),
        "planned" => format!("#{} · Not started · {total} ticket{}", d.spec, if total == 1 { "" } else { "s" }),
        _ => format!("#{} · In Delivery · {} of {total} tickets", d.spec, d.tickets.iter().filter(|x| x.state == "closed").count()),
    };
    json!({ "repo": d.repo, "spec": d.spec, "title": spec_title(state, d), "pr": pr, "line": line, "found_it": found_in(t, d), "reopens": done(d) })
}

/// `GET /api/issues/{id}/fix-choices`: the specs Fix in this Delivery offers for a Follow-up (#741). Empty when there's
/// none, and then its page and Needs you item don't offer it.
pub async fn fix_choices_route(axum::extract::State(state): axum::extract::State<AppState>, axum::extract::Path(id): axum::extract::Path<String>) -> crate::api::ApiResult<Value> {
    let t = state.db.get_task(&id)?.ok_or_else(crate::api::not_found)?;
    let choices: Vec<Value> = fix_choices(&state, &t).iter().map(|d| choice_json(&state, &t, d)).collect();
    Ok(axum::Json(json!({ "choices": choices })))
}

#[derive(serde::Deserialize)]
pub struct FixBody {
    pub repo: String,
    pub spec: i64,
}

/// `POST /api/issues/{id}/fix-in-delivery` with `{ repo, spec }`: Fix in this Delivery (#741), from the Follow-up's
/// page or its Needs you item. The project's Lead checks it still happens and adds it as one more ticket of that spec
/// (`rewrite_follow_up`): a running Delivery builds it with its other tickets, a done one is reopened. Refused once the
/// spec PR is merged or closed, and otherwise as Start delivery is.
pub async fn fix_route(axum::extract::State(state): axum::extract::State<AppState>, axum::extract::Path(id): axum::extract::Path<String>, axum::Json(b): axum::Json<FixBody>) -> crate::api::ApiResult<Value> {
    hand_to_lead(&state, &id, Some((b.repo.trim(), b.spec))).await
}

/// The Delivery of spec #spec on `repo` that `t` can join, its spec PR read again on GitHub (a merge since Loft last
/// read it refuses it too, and is kept on the Delivery); when GitHub doesn't answer, what Loft knows. Why not otherwise.
async fn fix_target(state: &AppState, t: &Task, repo: &str, spec: i64) -> Result<Delivery, String> {
    let d = state.db.get_delivery(repo, spec).ok().flatten().filter(|d| !d.local && !d.standalone && d.project.trim() == t.project.trim());
    let Some(mut d) = d else { return Err(format!("Spec #{spec} isn't a spec of {} on GitHub: pick one of the specs Fix in this Delivery lists.", t.project.trim())) };
    let pr = d.pr.ok_or_else(|| format!("Spec #{spec} has no spec PR yet: a Follow-up joins a spec whose PR is open."))?;
    let ended = |how: &str| format!("Spec PR #{pr} is {how}, so spec #{spec} takes no more tickets. Start delivery makes this Follow-up a ticket of its own.");
    match crate::github::get(state, &format!("/repos/{}/pulls/{pr}", d.repo)).await {
        Ok(p) => match ended_how(&p) {
            Some(how) => {
                spec_pr_ended(state, &d, how).await;
                return Err(ended(how));
            }
            // Open again (a closed PR reopened on GitHub): it takes tickets again.
            None if !d.pr_ended.is_empty() => d = crate::delivery::update(state, repo, spec, |d| d.pr_ended.clear()).unwrap_or(d),
            None => {}
        },
        Err(e) if crate::github::is_gone(&e) => return Err(ended("gone from GitHub")),
        Err(_) => {}
    }
    let card = crate::delivery::tracked_pr(state, &d);
    if !takes_fixes(&d, card.as_slice()) {
        let card = card.map(|p| p.state).filter(|s| s == "closed");
        let known = Some(d.pr_ended.clone()).filter(|s| !s.is_empty()).or(card).unwrap_or_else(|| "merged".into());
        return Err(ended(&known));
    }
    Ok(d)
}

/// The Lead's brief for a Follow-up the user pressed Fix in this Delivery on, to join spec `d`.
fn fix_brief(state: &AppState, t: &Task, d: &Delivery) -> String {
    let found = found_line(state, t, &state.db.list_tasks().unwrap_or_default());
    let builds = if done(d) {
        format!("The Delivery is done and spec PR #{} isn't merged: Loft reopens it to build the ticket.", d.pr.unwrap_or_default())
    } else {
        "Its Delivery builds it as its other tickets.".into()
    };
    format!(
        "[Task {id}] Follow-up → ticket of spec #{spec}: {title}\n\n\
The user pressed Fix in this Delivery on this Follow-up of {project} ({severity}): it becomes one more ticket of spec #{spec} \"{spec_title}\" on {repo}. {found} As the project's Lead:\n\
1. Check that the problem still happens, on {branch} as it is now: read the code, and do what \"How to see it\" says.\n\
2. If it still happens, rewrite it as a ticket of that spec and hand it in with `rewrite_follow_up` (`outcome` \"ticket\"): a short `title`, and a `body` that says what to build (`## What to build`) and how to know it's done (`## Acceptance criteria`, a `- [ ]` list), as `planning_guide`'s ticket template does. Loft makes this same issue the ticket (it loses `follow-up` and gets `ready-for-agent`), publishes it on GitHub as a sub-issue of spec #{spec} on its branch, and hands it to the Delivery: the user already said yes. {builds}\n\
3. If it no longer happens, call `rewrite_follow_up` with `outcome` \"no_longer_happens\" and the `reason`, in one sentence: Loft closes the Follow-up, and nothing goes to GitHub.\n\
4. If it needs a decision only the user can make (what to build, or whether to), stop and ask: `update_issue` with status `blocked` and the question in `error`. It shows in Needs you, and the user's answer comes back to you here. Change nothing meanwhile.\n\n\
The Follow-up as it was handed in:\n\n{description}\n\n\
[Task id {id}: pass it as `id` to `rewrite_follow_up`.]",
        id = t.id,
        title = t.title,
        spec = d.spec,
        spec_title = spec_title(state, d),
        repo = d.repo,
        branch = if d.branch.is_empty() { "the spec branch".to_string() } else { format!("the spec branch `{}`", d.branch) },
        project = t.project.trim(),
        severity = severity_of(t),
        description = t.description.trim(),
    )
}

/// Puts a Follow-up whose rewrite went nowhere back to open, as it was before Start delivery: nobody on it, no rewrite,
/// in the Inbox (and in Needs you again when it's medium or high), with `line` in its thread. False when it couldn't
/// be saved.
fn back_to_open(state: &AppState, t: &mut Task, line: &str) -> bool {
    let by = t.follow_up.as_ref().and_then(|f| f.rewrite.as_ref()).map(|r| r.lead.clone()).unwrap_or_default();
    if let Some(fu) = t.follow_up.as_mut() {
        fu.rewrite = None;
    }
    t.agent_id = None;
    t.started_at = None;
    t.error = String::new();
    crate::tasks::set_status(state, t, "inbox", &by, Some(line))
}

/// The Follow-ups `lead` is rewriting and hasn't answered yet: working on them, not waiting for the user's answer.
fn unanswered(state: &AppState, lead: Option<&str>) -> Vec<Task> {
    state
        .db
        .list_tasks()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| rewriting(t) && t.status == "in_progress")
        .filter(|t| t.follow_up.as_ref().and_then(|f| f.rewrite.as_ref()).is_some_and(|r| lead.is_none_or(|l| r.lead == l)))
        .collect()
}

/// A run of `agent_id` ended: each Follow-up it was rewriting that it left with no answer (neither `rewrite_follow_up`
/// nor a question with `update_issue` blocked) goes back to open, so the user can press Start delivery again or
/// Dismiss it, and it's back in Needs you. Not while another run of the agent is queued: that one carries on.
pub async fn run_ended(state: &AppState, agent_id: &str) {
    let queued = || state.rt.lock().unwrap().queued.get(agent_id).is_some_and(|q| !q.is_empty());
    if queued() {
        return;
    }
    for t in unanswered(state, Some(agent_id)) {
        let _held = state.publish_locks.of(&format!("follow-up:{}", t.id)).lock_owned().await;
        // Start delivery may have handed the Lead a brief while this waited for the lock: that run carries on.
        if queued() {
            return;
        }
        let Some(mut t) = state.db.get_task(&t.id).ok().flatten().filter(|t| rewriting(t) && t.status == "in_progress") else { continue };
        let name = t.follow_up.as_ref().and_then(|f| f.rewrite.as_ref()).map(|r| r.lead_name.clone()).unwrap_or_default();
        back_to_open(state, &mut t, &format!("{name}'s run ended without rewriting it as a ticket or closing it: it's a Follow-up again"));
    }
}

/// At start-up, before any run: the Follow-ups whose Lead's run was lost with the last process go back to open, unless
/// the last process `held` a run of that Lead for its restart (it carries on, and [`run_ended`] follows it).
pub fn lost_on_restart(state: &AppState, held: &[crate::agents::HeldRun]) {
    for mut t in unanswered(state, None) {
        let r = t.follow_up.as_ref().and_then(|f| f.rewrite.clone()).unwrap_or_default();
        if held.iter().any(|h| h.agent_id == r.lead) {
            continue;
        }
        back_to_open(state, &mut t, &format!("Loft restarted while {} was rewriting it: it's a Follow-up again", r.lead_name));
    }
}

/// The Lead's brief for a Follow-up the user pressed Start delivery on.
fn rewrite_brief(state: &AppState, t: &Task) -> String {
    let found = found_line(state, t, &state.db.list_tasks().unwrap_or_default());
    format!(
        "[Task {id}] Follow-up → ticket: {title}\n\n\
The user pressed Start delivery on this Follow-up of {project} ({severity}). {found} As the project's Lead:\n\
1. Check that the problem still happens, on the project's code as it is now: read the code, and do what \"How to see it\" says.\n\
2. If it still happens, rewrite it as a Standalone ticket and hand it in with `rewrite_follow_up` (`outcome` \"ticket\"): a short `title`, and a `body` that says what to build (`## What to build`) and how to know it's done (`## Acceptance criteria`, a `- [ ]` list), as `planning_guide`'s ticket template does. Loft makes this same issue the ticket (it loses `follow-up` and gets `ready-for-agent`), publishes it on GitHub when the project has a repo, and starts its Delivery: the user already said yes.\n\
3. If it no longer happens, call `rewrite_follow_up` with `outcome` \"no_longer_happens\" and the `reason`, in one sentence: Loft closes the Follow-up, and nothing goes to GitHub.\n\
4. If it needs a decision only the user can make (what to build, or whether to), stop and ask: `update_issue` with status `blocked` and the question in `error`. It shows in Needs you, and the user's answer comes back to you here. Start nothing meanwhile.\n\n\
The Follow-up as it was handed in:\n\n{description}\n\n\
[Task id {id}: pass it as `id` to `rewrite_follow_up`.]",
        id = t.id,
        title = t.title,
        project = t.project.trim(),
        severity = severity_of(t),
        description = t.description.trim(),
    )
}

/// The tool any agent reports Follow-ups with outside a Delivery, on a check-in (#742).
pub const TOOL: &str = "report_follow_ups";

/// The `rewrite_follow_up` tool: the Lead hands in what Start delivery on a Follow-up asked of it. And
/// `report_follow_ups`: any agent's way, outside a Delivery, to hand in Follow-ups, mark open ones seen again, and say
/// which no longer happen.
pub fn mcp_tools() -> Vec<Value> {
    let mut no_longer = no_longer_schema();
    no_longer["description"] = json!("The project's open Follow-ups that you checked no longer happen: Loft closes each, saying in its thread who told it and at which commit. Loft refuses the whole call, and takes nothing in, when an id isn't an open Follow-up of the project.");
    vec![json!({
        "name": TOOL,
        "description": "Outside a Delivery (on a check-in, or when the user or another agent hands you work): report a problem you found as a Follow-up, the one way to report one. Loft creates a Loft issue labelled `follow-up` for each in `follow_ups`, marked with who found it and its severity, in the Inbox with no agent: only the user decides what happens to it. Call it with no `follow_ups`, `seen_again` or `no_longer_happens` first to list the project's open Follow-ups and their ids: one you meet again goes in `seen_again` (Loft counts it, no new issue), one you checked no longer happens in `no_longer_happens` (Loft closes it). Never create an issue to report a problem: `create_issue` is for delegating work. During a Delivery, hand Follow-ups in with your verdict (`review_ticket`) or your submit (`submit_ticket`) instead.",
        "inputSchema": { "type": "object", "properties": {
            "project": { "type": "string", "description": "The project the problems are in: one of yours. Defaults to your main project." },
            "follow_ups": schema(),
            "seen_again": { "type": "array", "items": { "type": "string" }, "description": "The ids of the project's open Follow-ups (this tool lists them) that you met again: Loft counts each sighting on the Follow-up that exists instead of creating another. Loft refuses the whole call, and takes nothing in, when an id isn't an open Follow-up of the project." },
            "no_longer_happens": no_longer
        } }
    }), json!({
        "name": "rewrite_follow_up",
        "description": "As the Lead, after the user pressed Start delivery or Fix in this Delivery on a Follow-up and Loft handed it to you: hand in what you found. `ticket`: it still happens, so Loft makes this same issue a ticket with your `title` and `body` (it needs its acceptance criteria): after Start delivery a Standalone ticket, published on GitHub when the project has a repo, whose Delivery starts; after Fix in this Delivery one more ticket of the spec your brief names, a sub-issue of it on GitHub, which its Delivery builds (a done one reopens). `no_longer_happens`: Loft closes the Follow-up with your `reason`, and nothing goes to GitHub. Refused for a Follow-up the user didn't hand you: only the user starts this.",
        "inputSchema": { "type": "object", "properties": {
            "id": { "type": "string", "description": "The Follow-up's Loft issue id, from your brief." },
            "outcome": { "type": "string", "enum": ["ticket", "no_longer_happens"] },
            "title": { "type": "string", "description": "For a ticket: its title, a few words." },
            "body": { "type": "string", "description": "For a ticket: what to build and its `## Acceptance criteria`, a `- [ ]` list, in Markdown." },
            "reason": { "type": "string", "description": "For no_longer_happens: why it no longer happens, in one sentence." }
        }, "required": ["id", "outcome"] }
    })]
}

/// Handle `rewrite_follow_up` and `report_follow_ups`. None for any other tool.
pub async fn mcp_call(state: &AppState, me: &crate::db::Agent, name: &str, args: &Value) -> Option<Result<String, String>> {
    match name {
        "rewrite_follow_up" => Some(Box::pin(rewrite(state, me, args)).await),
        TOOL => Some(report(state, me, args).await),
        _ => None,
    }
}

/// `report_follow_ups`: Follow-ups handed in, seen again or no longer happening outside a Delivery, with the same rules
/// as on a verdict or a submit, checked whole before anything is saved. With none of them, the project's open ones.
async fn report(state: &AppState, me: &crate::db::Agent, args: &Value) -> Result<String, String> {
    const AFTER: &str = "Loft took nothing in: call report_follow_ups again.";
    let project = match args["project"].as_str().map(str::trim).unwrap_or_default() {
        "" => me.project.trim().to_string(),
        p => p.to_string(),
    };
    if project.is_empty() {
        return Err(format!("Say which project the problems are in with `project`: you have no main project. {AFTER}"));
    }
    // An agent with projects reports only in them, as it creates issues.
    if !me.projects.is_empty() && !me.has_project(&project) && me.project.trim() != project {
        return Err(format!("You don't work in {project}, so you can't report Follow-ups there. Your projects: {}. {AFTER}", me.projects.join(", ")));
    }
    let given = given(args, AFTER)?;
    if given == Given::default() {
        let open = open_of(state, &project);
        if open.is_empty() {
            return Ok(format!("{project} has no open Follow-ups. Hand a problem in with `follow_ups`."));
        }
        let lines: Vec<String> = open.iter().map(|t| format!("  - {}", open_line(t))).collect();
        return Ok(format!(
            "The open Follow-ups of {project}, highest severity first:\n{}\nOne you meet again goes in `seen_again`, by its id; one you checked no longer happens in `no_longer_happens`, with the commit you checked it at; a new problem in `follow_ups`.",
            lines.join("\n")
        ));
    }
    let made = made_on_check_in(state, &project, me, &given, AFTER)?;
    save(state, &made).await;
    Ok(answer(&made).trim_start().to_string())
}

async fn rewrite(state: &AppState, me: &crate::db::Agent, args: &Value) -> Result<String, String> {
    let arg = |k: &str| args[k].as_str().map(str::trim).unwrap_or_default().to_string();
    let id = arg("id");
    let _held = state.publish_locks.of(&format!("follow-up:{id}")).lock_owned().await;
    let t = state.db.get_task(&id).map_err(|e| e.to_string())?.ok_or_else(|| format!("`{id}` isn't a Loft issue."))?;
    let handed = t.follow_up.as_ref().and_then(|f| f.rewrite.as_ref()).is_some_and(|r| r.lead == me.id);
    if !rewriting(&t) || !handed || t.agent_id.as_deref() != Some(me.id.as_str()) {
        return Err(format!("\"{}\" isn't a Follow-up the user handed you to rewrite: only the user starts this, with Start delivery on its page, and Loft then hands it to the project's Lead.", t.title));
    }
    match arg("outcome").as_str() {
        "ticket" => as_ticket(state, me, t, &arg("title"), &arg("body")).await,
        "no_longer_happens" => {
            let reason = arg("reason");
            if reason.is_empty() {
                return Err("no_longer_happens needs its `reason`: why it no longer happens, in one sentence. Nothing was closed.".into());
            }
            let mut t = t;
            let before = t.clone();
            let reason: String = reason.chars().take(2000).collect();
            let fu = t.follow_up.get_or_insert_with(Default::default);
            fu.rewrite = None;
            fu.closed = Some(FollowUpClosed { by: me.id.clone(), by_name: me.name.clone(), role: "lead".into(), reason: reason.clone(), at: crate::db::now(), ..Default::default() });
            t.agent_id = None;
            t.summary = format!("No longer happens: {reason}");
            let line = format!("Closed by {} (Lead): it no longer happens. {reason}", me.name);
            if !crate::tasks::set_status(state, &mut t, "cancelled", &me.id, Some(&line)) {
                return Err("Loft couldn't save the issue: try again.".into());
            }
            crate::mirror::write_through(state, &before, &t).await;
            Ok(format!("Closed the Follow-up \"{}\" as no longer happening, with your reason. Nothing went to GitHub.", t.title))
        }
        o => Err(format!("outcome is \"{o}\": it must be ticket or no_longer_happens.")),
    }
}

/// The `ticket` outcome: `t` becomes a Standalone ticket with `title` and `body`, the same issue, published on GitHub
/// when its project has a repo, and its Delivery starts, delivered by `lead`'s group.
async fn as_ticket(state: &AppState, lead: &crate::db::Agent, t: Task, title: &str, body: &str) -> Result<String, String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut missing = vec![];
    if title.is_empty() {
        missing.push("its `title`");
    }
    if body.is_empty() {
        missing.push("its `body`");
    } else if crate::delivery::acceptance_criteria(body).is_empty() {
        missing.push("acceptance criteria in its `body` (a `## Acceptance criteria` section with a `- [ ]` list)");
    }
    if !missing.is_empty() {
        return Err(format!("The ticket needs {}. Nothing changed: it's still a Follow-up.", missing.join(" and ")));
    }
    // Fix in this Delivery (#741): one more ticket of that spec.
    if let Some(r) = t.follow_up.as_ref().and_then(|f| f.rewrite.clone()).filter(|r| r.spec > 0) {
        return into_spec(state, lead, t, &title, body, &r).await;
    }
    let before = t.clone();
    let mut t = t;
    t.title = title.chars().take(200).collect();
    t.description = body.to_string();
    t.labels.retain(|l| !l.eq_ignore_ascii_case(LABEL));
    t.labels.push("ready-for-agent".into());
    if let Some(fu) = t.follow_up.as_mut() {
        fu.rewrite = None;
    }
    t.agent_id = None;
    t.status = "inbox".into();
    t.started_at = None;
    t.error = String::new();
    t.updated_at = crate::db::now();
    state.db.save_task(&t).map_err(|e| e.to_string())?;
    crate::tasks::emit(state, &t);
    crate::tasks::log_status(state, &t, &lead.id, &format!("{} rewrote this Follow-up as a ticket.{}", lead.name, found_by_line(&before)));
    state.emit(crate::state::Event::Issues { project: t.project.clone() });
    // Published once already (Publish to GitHub): GitHub takes the new title, body and labels.
    crate::mirror::write_through(state, &before, &t).await;
    let (id, title) = (t.id.clone(), t.title.clone());
    let not_started = |why: String| -> Result<String, String> {
        let why = if why.ends_with('.') { why } else { format!("{why}.") };
        if let Ok(Some(x)) = state.db.get_task(&id) {
            crate::tasks::log_status(state, &x, &lead.id, &format!("Its Delivery didn't start: {why}"));
        }
        Ok(format!("\"{title}\" is a Standalone ticket now, but its Delivery didn't start: {why} The user can start it from its page."))
    };
    if t.github.is_none() && crate::repos::github_repo(state, &t.project).await.is_ok()
        && let Err(e) = crate::mirror::publish(state, &t.id, &lead.id).await
    {
        return not_started(format!("it couldn't be published on GitHub: {e}"));
    }
    let agents = state.db.list_agents().unwrap_or_default();
    let fresh = state.db.get_task(&t.id).map_err(|e| e.to_string())?.unwrap_or(t);
    let group = (!crate::delivery::start_choices(state, &agents, &fresh).is_empty()).then(|| lead.team().to_string());
    match Box::pin(crate::delivery::start_issue(state, &fresh.id, group.as_deref())).await {
        Ok(v) => {
            let on = fresh.github.as_ref().map_or_else(|| format!("Loft issue {}", fresh.id), |g| format!("#{} on {}", g.number, g.repo));
            // With a Dev on the team, its first step is the Lead's own: handing the ticket out.
            let next = match v.0["agent_id"].as_str() {
                Some(id) if id == lead.id => "Loft wakes you to hand it to a Dev".to_string(),
                _ => format!("{} has it", v.0["agent_name"].as_str().unwrap_or("the team")),
            };
            Ok(format!("\"{}\" is a Standalone ticket now ({on}), and its Delivery started: {next}.", fresh.title))
        }
        Err(e) => not_started(e.1),
    }
}

/// The `ticket` outcome after Fix in this Delivery (#741): `t` becomes one more ticket of spec `r.spec`, the same issue,
/// with `title` and `body` (its "## Parent" and the spec's "## Branch" added), published on GitHub as a sub-issue of the
/// spec, and its Delivery takes it: a running one hands it out as its other tickets, a done one reopens. When the spec
/// PR was merged or closed meanwhile, nothing changes on GitHub and the Follow-up goes back to the user.
async fn into_spec(state: &AppState, lead: &crate::db::Agent, t: Task, title: &str, body: &str, r: &crate::db::FollowUpRewrite) -> Result<String, String> {
    let (repo, spec) = (r.repo.as_str(), r.spec);
    let (id, was) = (t.id.clone(), t.title.clone());
    let back = |why: String| -> Result<String, String> {
        if let Ok(Some(mut x)) = state.db.get_task(&id) {
            back_to_open(state, &mut x, &format!("Not added to spec #{spec}: {why}. It's a Follow-up again"));
        }
        Err(format!("\"{was}\" can't join spec #{spec}: {why}. Nothing changed on GitHub, and Loft gave the Follow-up back to the user, who can press Start delivery or Fix in this Delivery again. Stop here."))
    };
    let Some(d) = state.db.get_delivery(repo, spec).ok().flatten() else { return back("its Delivery is gone".into()) };
    let Some(pr) = d.pr else { return back("it has no spec PR".into()) };
    let p = crate::github::get(state, &format!("/repos/{repo}/pulls/{pr}")).await.map_err(|e| format!("Loft couldn't read spec PR #{pr} on {repo}: {e}. Nothing changed: it's still a Follow-up. Call rewrite_follow_up again."))?;
    if let Some(how) = ended_how(&p) {
        spec_pr_ended(state, &d, how).await;
        return back(format!("its spec PR #{pr} is {how} now"));
    }
    let on = match &t.github {
        Some(g) => g.repo.clone(),
        None => crate::repos::github_repo(state, &t.project).await.unwrap_or_default(),
    };
    if !on.eq_ignore_ascii_case(repo) {
        return back(if on.is_empty() { format!("{} has no GitHub repo", t.project.trim()) } else { format!("it's on {on}, and the spec on {repo}") });
    }
    let mut body = body.trim().to_string();
    if !body.lines().any(|l| l.trim_end() == "## Parent") {
        body = format!("## Parent\n\n#{spec}\n\n{body}");
    }
    if let Ok(Some(section)) = crate::planning::branch_section(state, repo, spec).await {
        body = crate::planning::with_branch(&body, &section);
    }
    let before = t.clone();
    let mut t = t;
    t.title = title.chars().take(200).collect();
    t.description = body.clone();
    t.labels.retain(|l| !l.eq_ignore_ascii_case(LABEL));
    t.labels.push("ready-for-agent".into());
    if let Some(parent) = state.db.task_of_issue(repo, spec).ok().flatten() {
        t.parent_id = Some(parent.id);
    }
    if let Some(fu) = t.follow_up.as_mut() {
        fu.rewrite = None;
    }
    t.agent_id = None;
    t.status = "inbox".into();
    t.started_at = None;
    t.error = String::new();
    t.updated_at = crate::db::now();
    state.db.save_task(&t).map_err(|e| e.to_string())?;
    crate::tasks::emit(state, &t);
    crate::tasks::log_status(state, &t, &lead.id, &format!("{} rewrote this Follow-up as a ticket of spec #{spec}.{}", lead.name, found_by_line(&before)));
    state.emit(crate::state::Event::Issues { project: t.project.clone() });
    // Published once already (Publish to GitHub): GitHub takes the new title, body and labels.
    crate::mirror::write_through(state, &before, &t).await;
    let t = match &t.github {
        Some(_) => t,
        None => match crate::mirror::publish(state, &t.id, &lead.id).await {
            Ok(t) => t,
            Err(e) => {
                // As it was, and back to the user: a ticket of the spec must be on GitHub.
                let mut x = before.clone();
                x.updated_at = crate::db::now();
                let _ = state.db.save_task(&x);
                return back(format!("it couldn't be published on GitHub ({e})"));
            }
        },
    };
    let n = t.github.as_ref().map(|g| g.number).ok_or("Loft lost the ticket's GitHub link: tell the user.")?;
    let mut notes = vec![];
    let lk = format!("{spec}/{n}");
    if !matches!(state.db.published_issue(repo, "sub_issue", &lk), Ok(Some(_))) {
        let linked = match crate::planning::issue_id(state, repo, n, None).await {
            Ok(id) => crate::github::request(state, reqwest::Method::POST, &format!("/repos/{repo}/issues/{spec}/sub_issues"), Some(json!({ "sub_issue_id": id }))).await.map_err(|e| e.to_string()),
            Err(e) => Err(e),
        };
        match linked {
            Ok(_) => {
                let _ = state.db.record_published_issue(repo, "sub_issue", &lk, n);
            }
            Err(e) => notes.push(format!("GitHub didn't make it a sub-issue of spec #{spec} ({e}), but the Delivery has it.")),
        }
    }
    crate::delivery::record_ticket_waiting(state, repo, spec, n, &t.title, vec![], vec![]);
    if t.labels.iter().any(|l| l.eq_ignore_ascii_case("ui")) {
        crate::delivery::mark_ui(state, repo, spec, n);
    }
    let d = state.db.get_delivery(repo, spec).ok().flatten().unwrap_or(d);
    let next = match d.state.as_str() {
        _ if done(&d) => match Box::pin(crate::delivery::reopen(state, repo, spec)).await {
            Ok(m) => {
                crate::tasks::log_status(state, &t, &lead.id, &format!("Spec #{spec}'s Delivery was done: Loft reopened it to build this ticket."));
                format!("Its Delivery was done, so Loft reopened it. {m}")
            }
            Err(e) => format!("Its Delivery was done, and didn't reopen: {e} The user can press Reopen delivery on the spec's page."),
        },
        "running" => {
            let _held = state.publish_locks.of(repo).lock_owned().await;
            let out = Box::pin(crate::delivery::advance(state, repo, spec)).await;
            format!("Its Delivery is running and builds it as its other tickets.{}", if out.trim().is_empty() { String::new() } else { format!(" {}", out.trim()) })
        }
        // Its final review passed the spec PR already, and Loft couldn't mark it ready yet: it builds this one first.
        "final_review" if d.ready_retry => {
            let _held = state.publish_locks.of(repo).lock_owned().await;
            Box::pin(crate::delivery::build_again(state, &d)).await.map_or_else(|| "Its Delivery builds it as its other tickets.".into(), |l| l.trim().to_string())
        }
        "final_fixes" if d.final_ci == "fixing" => format!("Spec PR #{pr} is ready and the Dev is fixing its red CI: once that fix is in, the Delivery builds this ticket before the PR can be merged, and the PR goes back to draft when it starts."),
        "final_fixes" if d.merging_base => "The Dev is merging the base into the spec branch: once that's in, the Delivery builds this ticket, before its final review.".into(),
        "final_review" | "final_fixes" => {
            let roles = crate::delivery::final_roles(&d);
            format!("Its Delivery is in its {}: once {} {} the spec PR, the Delivery builds this ticket before the PR is marked ready.", crate::delivery::final_name(&roles), crate::delivery::the_roles(&roles), if roles.len() == 1 { "passes" } else { "pass" })
        }
        "planned" => "Its Delivery hasn't started: it builds it with the other tickets once the user starts it.".into(),
        s => format!("Its Delivery builds it once it carries on (it's {s} now)."),
    };
    notes.insert(0, next);
    Ok(format!("\"{}\" is a ticket of spec #{spec} now (#{n} on {repo}). {}", t.title, notes.join(" ")))
}

/// The brief lines that list the open Follow-ups of `project`, highest severity first, then the most recently seen,
/// and say how to mark one seen again or no longer happening with `tool`. Empty when it has none.
pub fn open_in_brief(state: &AppState, project: &str, tool: &str) -> String {
    let open = open_of(state, project);
    if open.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = open.iter().map(|t| format!("  - {}", open_line(t))).collect();
    format!(
        "- The project's open Follow-ups are below. One you meet again isn't handed in again: put its id in `seen_again` of `{tool}`, and Loft counts it. One you see no longer happens goes in `no_longer_happens`, with its id and the commit you checked it at, and Loft closes it.\n{}\n",
        lines.join("\n")
    )
}

/// `high: "Stale cache" (`<id>`, seen 3×)`: an open Follow-up as a list of them names it.
fn open_line(t: &Task) -> String {
    let times = t.follow_up.as_ref().map_or(1, |f| f.times_seen());
    let times = if times > 1 { format!(", seen {times}×") } else { String::new() };
    format!("{}: \"{}\" (`{}`{times})", severity_of(t), t.title, t.id)
}

/// The open Follow-ups of `project`: highest severity first, then the most recently seen.
pub fn open_of(state: &AppState, project: &str) -> Vec<Task> {
    let project = project.trim();
    let mut open: Vec<Task> = state.db.list_tasks().unwrap_or_default().into_iter().filter(|t| is_follow_up(t) && t.project.trim() == project && t.state() == "open").collect();
    let rank = |t: &Task| SEVERITIES.iter().position(|s| t.follow_up.as_ref().is_some_and(|f| f.severity == *s)).unwrap_or(0);
    let last = |t: &Task| t.follow_up.as_ref().and_then(|f| f.seen_again.last()).map_or_else(|| t.created_at.clone(), |s| s.at.clone());
    open.sort_by(|a, b| rank(b).cmp(&rank(a)).then_with(|| last(b).cmp(&last(a))));
    open
}

/// A Follow-up's severity: low when it has none (one labelled by hand) or an unknown one.
pub fn severity_of(t: &Task) -> &str {
    t.follow_up.as_ref().map(|f| f.severity.as_str()).filter(|s| SEVERITIES.contains(s)).unwrap_or("low")
}

/// The severity as a word that opens a line: "High", "Medium" or "Low".
fn severity_word(t: &Task) -> &'static str {
    match severity_of(t) {
        "high" => "High",
        "medium" => "Medium",
        _ => "Low",
    }
}

/// Whether `t` shows in Needs you: an open Follow-up, medium or high. A low one doesn't interrupt; one leaves when it
/// turns low, is dismissed, closes or becomes a ticket (it loses the `follow-up` label), and while the Lead rewrites it
/// (Start delivery): the Lead's question, if it asks one, is its own item.
pub fn interrupts(t: &Task) -> bool {
    is_follow_up(t) && t.state() == "open" && severity_of(t) != "low" && !crate::tasks::is_active(t)
}

/// Where a Follow-up was found, for its Needs you item: "Found on #416 of spec Offline sync.", "Found on #416." (a
/// standalone ticket's Delivery), "Found in the final review of spec Offline sync." or, outside a Delivery, "Found
/// during a check-in.". `tasks` is where the spec's title is looked up.
pub fn found_line(state: &AppState, t: &Task, tasks: &[Task]) -> String {
    let Some(fu) = t.follow_up.as_ref().filter(|f| !f.delivery_repo.is_empty() || !f.spec_id.is_empty()) else {
        return "Found during a check-in.".into();
    };
    let d = state.db.get_delivery(&fu.delivery_repo, fu.delivery_spec).ok().flatten();
    let issue = tasks.iter().find(|x| !fu.spec_id.is_empty() && x.id == fu.spec_id);
    let mut on = match () {
        _ if fu.ticket > 0 => format!("#{}", fu.ticket),
        _ if !fu.ticket_title.is_empty() => format!("“{}”", fu.ticket_title),
        _ => String::new(),
    };
    let spec = match &d {
        Some(d) if d.standalone => {
            // A standalone ticket's own final review: it was found on that ticket.
            if on.is_empty() && !d.local {
                on = format!("#{}", d.spec);
            }
            None
        }
        // "spec Offline sync", or "spec #40" while its issue isn't here.
        Some(d) => Some(issue.filter(|_| !d.local).map_or_else(|| crate::delivery::subject(d).replace('"', ""), |i| format!("spec {}", i.title))),
        None => issue.map(|i| format!("spec {}", i.title)),
    };
    match (on.is_empty(), spec) {
        (false, Some(s)) => format!("Found on {on} of {s}."),
        (false, None) => format!("Found on {on}."),
        (true, Some(s)) => format!("Found in the final review of {s}."),
        (true, None) => "Found in a Delivery's final review.".into(),
    }
}

/// The first sentence of a Follow-up's What's wrong (the description Loft wrote for it), or of its description when
/// it has no such part (one labelled by hand, or edited). Empty when there's nothing.
pub fn first_problem_sentence(t: &Task) -> String {
    let d = t.description.as_str();
    let part = d.split_once("**What's wrong**").map_or(d, |(_, r)| r);
    let part = part.split("**How to see it**").next().unwrap_or_default();
    let para = part.split("\n\n").map(str::trim).find(|p| !p.is_empty()).unwrap_or_default();
    let para = para.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = para.char_indices().find(|&(i, c)| matches!(c, '.' | '!' | '?') && para[i + c.len_utf8()..].starts_with(' ')).map(|(i, c)| i + c.len_utf8());
    end.map_or(para.clone(), |e| para[..e].to_string())
}

/// The Follow-ups handed in during Delivery `d` (on its tickets and in its final review), open or not, as long as they
/// are still Follow-ups (one rewritten as a ticket isn't): highest severity first, then in the order they came.
pub fn left_by(state: &AppState, d: &crate::db::Delivery) -> Vec<Task> {
    left_in(&state.db.list_tasks().unwrap_or_default(), d)
}

/// [`left_by`] out of `tasks`, the Loft issues already read: the board's summary reads them once for every Delivery.
pub fn left_in(tasks: &[Task], d: &crate::db::Delivery) -> Vec<Task> {
    let mut left: Vec<Task> = tasks
        .iter()
        .filter(|t| is_follow_up(t) && t.follow_up.as_ref().is_some_and(|f| f.delivery_repo == d.repo && f.delivery_spec == d.spec && !f.delivery_repo.is_empty()))
        .cloned()
        .collect();
    let rank = |t: &Task| SEVERITIES.iter().position(|s| *s == severity_of(t)).unwrap_or(0);
    left.sort_by(|a, b| rank(b).cmp(&rank(a)).then_with(|| a.created_at.cmp(&b.created_at)));
    left
}

/// The done summary's short line about the Follow-ups a Delivery `left` ([`left_by`]): "Left 3 Follow-ups: 1 high,
/// 1 medium, 1 low.", naming only the severities there are. None when it left none.
pub fn left_short(left: &[Task]) -> Option<String> {
    if left.is_empty() {
        return None;
    }
    let counts: Vec<String> = SEVERITIES.iter().rev().filter_map(|s| Some(left.iter().filter(|t| severity_of(t) == *s).count()).filter(|n| *n > 0).map(|n| format!("{n} {s}"))).collect();
    let n = left.len();
    Some(format!("Left {n} Follow-up{}: {}.", if n == 1 { "" } else { "s" }, counts.join(", ")))
}

/// Who found a Follow-up and where, for the done summary: "Security on #416", "QA on “Title”", or the role alone
/// (in the final review).
fn found_by_on(t: &Task) -> String {
    let Some(f) = t.follow_up.as_ref() else { return String::new() };
    let who = if f.role.is_empty() { f.found_by_name.clone() } else { crate::planning::role_label(&f.role).to_string() };
    match () {
        _ if f.ticket > 0 => format!("{who} on #{}", f.ticket),
        _ if !f.ticket_title.is_empty() => format!("{who} on “{}”", f.ticket_title),
        _ => who,
    }
}

/// The done summary's list of the Follow-ups a Delivery `left`, one line each with its severity, its title (`link`
/// makes it a link, or leaves it as it is) and who found it where, under a heading. None when it left none.
pub fn left_list(left: &[Task], link: impl Fn(&Task) -> String) -> Option<String> {
    if left.is_empty() {
        return None;
    }
    let lines: Vec<String> = left
        .iter()
        .map(|t| {
            let by = found_by_on(t);
            format!("- {}: {}{}", severity_word(t), link(t), if by.is_empty() { String::new() } else { format!(" ({by})") })
        })
        .collect();
    Some(format!("Follow-ups it left ({}):\n{}", left.len(), lines.join("\n")))
}

/// The Follow-ups a Delivery left, for its spec page: each one's id, title, severity, who found it (role) and on which
/// ticket (0 in the final review), in [`left_by`]'s order.
pub fn left_json(left: &[Task]) -> Value {
    json!(left
        .iter()
        .map(|t| {
            let f = t.follow_up.clone().unwrap_or_default();
            json!({ "id": t.id, "title": t.title, "severity": severity_of(t), "role": f.role, "ticket": f.ticket, "ticket_title": f.ticket_title, "state": t.state() })
        })
        .collect::<Vec<_>>())
}

/// The one-time marking of the issues agents opened for their findings before spec #733 ([`mark_old_once`]), as
/// `done_once` marks it.
const MARK_OLD: &str = "follow_ups_mark_733";

/// Whether `t` is what an agent opened for a finding before Follow-ups existed: a Loft issue an agent created (not the
/// user, not the mirror), in the Inbox, with no owner and no agent, never on GitHub, and neither a spec, a ticket nor
/// a Follow-up already.
fn old_finding(t: &Task) -> bool {
    let by = t.created_by.trim();
    !by.is_empty()
        && by != "user"
        && by != crate::mirror::FROM_GITHUB
        && t.status == "inbox"
        && t.owner.trim().is_empty()
        && t.agent_id.is_none()
        && t.github.is_none()
        && !t.was_on_github
        && !crate::tasks::has_priority_label(&t.labels)
        && !is_follow_up(t)
}

/// Once, on the first start after the update (spec #733): each [`old_finding`] becomes a low Follow-up, found by the
/// agent that created it, and its thread says the update marked it. The user sets its severity from its page.
/// Nothing else is touched, and a second start changes nothing.
pub fn mark_old_once(state: &AppState) {
    if state.db.done_once(MARK_OLD).unwrap_or(true) {
        return;
    }
    let mut marked = 0;
    for mut t in state.db.list_tasks().unwrap_or_default().into_iter().filter(old_finding) {
        let by = state.db.get_agent(&t.created_by).ok().flatten();
        let role = by.as_ref().map(|a| if a.role.is_empty() { "custom".to_string() } else { a.role.clone() }).unwrap_or_default();
        t.labels.push(LABEL.into());
        t.follow_up = Some(FollowUp { severity: "low".into(), found_by: t.created_by.clone(), found_by_name: by.map(|a| a.name).unwrap_or_default(), role, seen: 1, ..Default::default() });
        t.updated_at = crate::db::now();
        if let Err(e) = state.db.save_task(&t) {
            tracing::warn!("follow-up \"{}\": couldn't mark it: {e}", t.title);
            continue;
        }
        crate::tasks::emit(state, &t);
        crate::tasks::log_status(state, &t, "loft", "Marked as a Follow-up, severity low, by the update: an agent created it and it waited in the Inbox with no owner. Set its severity here.");
        marked += 1;
    }
    if let Err(e) = state.db.mark_done_once(MARK_OLD) {
        tracing::warn!("follow-ups: couldn't mark the one-time marking done: {e}");
    }
    if marked > 0 {
        tracing::info!("follow-ups: marked {marked} older Loft issues agents created as low Follow-ups");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn follow_up(severity: &str, description: &str) -> Task {
        Task { title: "T".into(), labels: vec![LABEL.into()], status: "inbox".into(), description: description.into(), follow_up: Some(FollowUp { severity: severity.into(), ..Default::default() }), ..Default::default() }
    }

    #[test]
    fn the_first_sentence_of_whats_wrong() {
        let t = follow_up("high", "**What's wrong**\n\nThe sync worker logs the token on every retry. It's in sync.log v1.2.\n\n**How to see it**\n\nRun it.");
        assert_eq!(first_problem_sentence(&t), "The sync worker logs the token on every retry.");
        let t = follow_up("high", "**What's wrong**\n\nVersion 1.2 breaks\nthe build\n\n**How to see it**\n\nx");
        assert_eq!(first_problem_sentence(&t), "Version 1.2 breaks the build");
        assert_eq!(first_problem_sentence(&follow_up("high", "Written by hand. More.")), "Written by hand.");
    }

    #[test]
    fn only_an_open_medium_or_high_follow_up_interrupts() {
        assert!(interrupts(&follow_up("high", "")));
        assert!(interrupts(&follow_up("medium", "")));
        assert!(!interrupts(&follow_up("low", "")));
        assert!(!interrupts(&follow_up("", "")), "one with no severity is low");
        let mut closed = follow_up("high", "");
        closed.status = "cancelled".into();
        assert!(!interrupts(&closed));
        let mut ticket = follow_up("high", "");
        ticket.labels = vec!["ready-for-agent".into()];
        assert!(!interrupts(&ticket), "one rewritten as a ticket is no longer a Follow-up");
    }

    #[test]
    fn the_short_line_names_only_the_severities_there_are() {
        assert_eq!(left_short(&[]), None);
        assert_eq!(left_short(&[follow_up("low", "")]).unwrap(), "Left 1 Follow-up: 1 low.");
        let left = [follow_up("high", ""), follow_up("high", ""), follow_up("low", "")];
        assert_eq!(left_short(&left).unwrap(), "Left 3 Follow-ups: 2 high, 1 low.");
    }

    #[test]
    fn a_title_on_several_lines_is_put_on_one() {
        let e = json!({ "follow_ups": [{ "title": " Cache\n  never\r\nexpires ", "severity": "HIGH", "problem": "p", "how_to_see": "h", "fix": "f" }] });
        let h = handed_in(&e, "").unwrap();
        assert_eq!((h[0].title.as_str(), h[0].severity.as_str()), ("Cache never expires", "high"));
    }

    #[test]
    fn the_update_marks_once_only_the_inbox_issues_agents_opened_with_no_owner_and_no_github() {
        let st = crate::tasks::tests::state();
        let qa = crate::tasks::tests::agent(&st, "Sieve");
        let at = "2026-12-05T00:00:00Z";
        let issue = |id: &str, by: &str| Task {
            id: id.into(),
            title: format!("Flaky test {id}"),
            kind: "work".into(),
            status: "inbox".into(),
            priority: "normal".into(),
            project: "loft".into(),
            created_by: by.into(),
            created_at: at.into(),
            updated_at: at.into(),
            ..Default::default()
        };
        let linked = crate::db::GithubLink { repo: "octo/loft".into(), number: 12, state: "open".into(), ..Default::default() };
        let gone_agent = issue("by-a-gone-agent", "agent-deleted-since");
        let others = [
            issue("by-the-user", "user"),
            issue("from-github", crate::mirror::FROM_GITHUB),
            Task { github: Some(linked), ..issue("published", &qa.id) },
            Task { was_on_github: true, ..issue("once-published", &qa.id) },
            Task { owner: "octo-cat".into(), ..issue("owned", &qa.id) },
            Task { agent_id: Some(qa.id.clone()), ..issue("assigned", &qa.id) },
            Task { status: "ready".into(), ..issue("ready", &qa.id) },
            Task { status: "done".into(), ..issue("done", &qa.id) },
            Task { labels: vec!["spec".into()], ..issue("spec", &qa.id) },
            Task { labels: vec!["ready-for-agent".into()], ..issue("ticket", &qa.id) },
            Task { labels: vec![LABEL.into()], follow_up: Some(FollowUp { severity: "high".into(), seen: 3, ..Default::default() }), ..issue("follow-up", &qa.id) },
        ];
        for t in std::iter::once(issue("by-qa", &qa.id)).chain([gone_agent]).chain(others.iter().cloned()) {
            st.db.save_task(&t).unwrap();
        }
        let ids: Vec<String> = others.iter().map(|t| t.id.clone()).collect();
        let snapshot = |st: &AppState, ids: &[String]| ids.iter().map(|id| json!(st.db.get_task(id).unwrap().unwrap())).collect::<Vec<_>>();
        let before = snapshot(&st, &ids);

        mark_old_once(&st);
        let t = st.db.get_task("by-qa").unwrap().unwrap();
        assert!(is_follow_up(&t) && t.labels == [LABEL]);
        let fu = t.follow_up.clone().unwrap();
        assert_eq!((fu.severity.as_str(), fu.found_by.as_str(), fu.found_by_name.as_str(), fu.role.as_str(), fu.times_seen()), ("low", qa.id.as_str(), "Sieve", "custom", 1));
        assert_eq!((t.status.as_str(), t.title.as_str(), t.agent_id.as_ref(), t.github.as_ref()), ("inbox", "Flaky test by-qa", None, None));
        assert!(!interrupts(&t), "a low one doesn't reach Needs you");
        let thread: Vec<String> = st.db.list_task_comments("by-qa", 20, None).unwrap().into_iter().map(|c| c.text).collect();
        assert_eq!(thread, ["Marked as a Follow-up, severity low, by the update: an agent created it and it waited in the Inbox with no owner. Set its severity here."]);
        let gone = st.db.get_task("by-a-gone-agent").unwrap().unwrap();
        assert_eq!((severity_of(&gone), gone.follow_up.as_ref().unwrap().found_by.as_str()), ("low", "agent-deleted-since"), "an agent deleted since still created it");
        assert_eq!(snapshot(&st, &ids), before, "the user's, GitHub's, owned, assigned, outside the Inbox, specs, tickets and Follow-ups stay as they are");

        // Again: nothing changes, not even an issue an agent opened since, which takes the new way.
        let marked = snapshot(&st, &["by-qa".into(), "by-a-gone-agent".into()]);
        st.db.save_task(&issue("after", &qa.id)).unwrap();
        mark_old_once(&st);
        assert_eq!(snapshot(&st, &["by-qa".into(), "by-a-gone-agent".into()]), marked);
        assert_eq!(st.db.list_task_comments("by-qa", 20, None).unwrap().len(), 1);
        assert!(!is_follow_up(&st.db.get_task("after").unwrap().unwrap()));
        assert_eq!(snapshot(&st, &ids), before);
    }
    #[tokio::test]
    async fn one_rewritten_as_a_ticket_after_the_check_is_neither_closed_nor_counted() {
        let st = crate::tasks::tests::state();
        let qa = crate::tasks::tests::agent(&st, "Sieve");
        let at = crate::db::now();
        let fu = |id: &str| Task { id: id.into(), title: format!("Old bug {id}"), labels: vec![LABEL.into()], status: "inbox".into(), project: "loft".into(), created_at: at.clone(), updated_at: at.clone(), follow_up: Some(FollowUp { severity: "medium".into(), seen: 1, ..Default::default() }), ..Default::default() };
        for id in ["gone", "again"] {
            st.db.save_task(&fu(id)).unwrap();
        }
        let given = Given { seen_again: vec!["again".into()], no_longer: vec![("gone".into(), "abcdef1".into())], ..Default::default() };
        let made = made_on_check_in(&st, "loft", &qa, &given, "").unwrap();
        for id in ["gone", "again"] {
            let mut t = st.db.get_task(id).unwrap().unwrap();
            t.labels = vec!["ready-for-agent".into()];
            st.db.save_task(&t).unwrap();
        }
        save(&st, &made).await;
        let gone = st.db.get_task("gone").unwrap().unwrap();
        assert_eq!((gone.state(), gone.status.as_str()), ("open", "inbox"));
        assert!(st.db.get_task("again").unwrap().unwrap().follow_up.unwrap().seen_again.is_empty());
    }

    #[tokio::test]
    async fn one_the_lead_is_rewriting_is_never_closed_by_another_agent() {
        let st = crate::tasks::tests::state();
        let qa = crate::tasks::tests::agent(&st, "Sieve");
        let at = crate::db::now();
        let rewrite = Some(crate::db::FollowUpRewrite { lead: "lead".into(), lead_name: "Lead".into(), ..Default::default() });
        let t = Task { id: "held".into(), title: "Old bug".into(), labels: vec![LABEL.into()], status: "in_progress".into(), project: "loft".into(), created_at: at.clone(), updated_at: at, follow_up: Some(FollowUp { severity: "medium".into(), seen: 1, rewrite, ..Default::default() }), ..Default::default() };
        st.db.save_task(&t).unwrap();
        assert!(rewriting(&st.db.get_task("held").unwrap().unwrap()));
        let given = Given { no_longer: vec![("held".into(), "abcdef1".into())], ..Default::default() };
        let e = made_on_check_in(&st, "loft", &qa, &given, "").unwrap_err();
        assert!(e.contains("the Lead decides whether it still happens"), "{e}");
        // Handed to the Lead after the check: save leaves it to the Lead too.
        let mut t = st.db.get_task("held").unwrap().unwrap();
        let rw = t.follow_up.as_mut().unwrap().rewrite.take();
        t.status = "inbox".into();
        st.db.save_task(&t).unwrap();
        let made = made_on_check_in(&st, "loft", &qa, &given, "").unwrap();
        t.status = "in_progress".into();
        t.follow_up.as_mut().unwrap().rewrite = rw;
        st.db.save_task(&t).unwrap();
        save(&st, &made).await;
        assert_eq!(st.db.get_task("held").unwrap().unwrap().status, "in_progress");
    }
}
