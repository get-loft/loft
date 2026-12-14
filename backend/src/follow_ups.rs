//! Follow-ups (spec #733): problems an agent finds during a Delivery that the ticket under work didn't cause. The
//! agent hands them to Loft with its verdict (`review_ticket`) or its submit (`submit_ticket`), and Loft creates each
//! as a Loft issue labelled `follow-up`: a kind of issue that is never built as it is, so it has no
//! `ready-for-agent`, no agent and no owner, and is never published to GitHub on its own (`mirror::auto_publish`).
//! An agent that meets an open Follow-up of the project again names it in `seen_again` instead, and Loft counts the
//! sighting; one that sees it no longer happens names it in `no_longer_happens`, and Loft closes it.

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
    /// Where it was found: `ticket #7 "Title", in the Delivery of spec #3`.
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
    let project = d.project.trim();
    let mut wrong = vec![];
    let mut open = |id: &str, field: &str| -> Option<Task> {
        let why = match state.db.get_task(id).ok().flatten() {
            None => format!("`{field}` names `{id}`, which isn't a Loft issue"),
            Some(f) if !is_follow_up(&f) => format!("`{field}` names \"{}\" (`{id}`), which isn't a Follow-up", f.title),
            Some(f) if f.project.trim() != project => format!("`{field}` names \"{}\" (`{id}`), a Follow-up of the project {}, not of {project}", f.title, if f.project.trim().is_empty() { "(none)" } else { f.project.trim() }),
            Some(f) if f.state() == "closed" => format!("`{field}` names \"{}\" (`{id}`), a Follow-up that is closed ({})", f.title, f.status),
            Some(f) => return Some(f),
        };
        wrong.push(why);
        None
    };
    let at = crate::db::now();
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
        at,
    };
    let seen: Vec<(Task, Sighting)> = given.seen_again.iter().filter_map(|id| open(id, "seen_again")).map(|f| (f, sighting.clone())).collect();
    let no_longer: Vec<(Task, String)> = given.no_longer.iter().filter_map(|(id, c)| open(id, "no_longer_happens").map(|f| (f, c.clone()))).collect();
    if !wrong.is_empty() {
        return Err(format!(
            "{}. Only the project's open Follow-ups, listed in your brief, can be seen again or closed: hand a new problem in with `follow_ups`. {after}",
            wrong.join("; ")
        ));
    }
    Ok(Made { by: by.id.clone(), by_name: by.name.clone(), role: role.into(), new: issues(d, t, by, role, &given.new), seen, no_longer, on: on_line(d, t), who: format!("{} ({})", by.name, crate::planning::role_label(role)) })
}

/// The Loft issues for Follow-ups `handed` by `by` (in `role`) on ticket `t` of `d` (None: the whole spec PR, in the
/// final review), not saved yet.
pub fn issues(d: &Delivery, t: Option<&DeliveryTicket>, by: &crate::db::Agent, role: &str, handed: &[Handed]) -> Vec<Task> {
    let ts = crate::db::now();
    let found = format!("Found by {} ({}) on {}.", by.name, crate::planning::role_label(role), on_line(d, t));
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
            project: d.project.trim().to_string(),
            created_by: by.id.clone(),
            created_at: ts.clone(),
            updated_at: ts.clone(),
            follow_up: Some(FollowUp {
                severity: h.severity.clone(),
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
                seen: 1,
                seen_again: vec![],
                closed: None,
            }),
            ..Default::default()
        })
        .collect()
}

/// `ticket #7 "Title", in the Delivery of spec #3`: where a Follow-up was found.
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
        // Read again: it may have changed since it was checked.
        let Some(mut t) = state.db.get_task(&f.id).ok().flatten() else { continue };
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
        crate::tasks::log_status(state, &t, &made.by, &format!("Seen again by {} on {}: seen {times}×", made.who, made.on));
    }
    for (f, commit) in &made.no_longer {
        let Some(mut t) = state.db.get_task(&f.id).ok().flatten() else { continue };
        if t.state() == "closed" {
            continue;
        }
        let before = t.clone();
        let short = &commit[..commit.len().min(7)];
        t.summary = format!("No longer happens: {} checked it at `{short}`.", made.who);
        let line = format!("Closed: {} says it no longer happens, checked at commit `{short}` on {}", made.who, made.on);
        let fu = t.follow_up.get_or_insert_with(|| FollowUp { severity: "low".into(), seen: 1, ..Default::default() });
        fu.closed = Some(FollowUpClosed { by: made.by.clone(), by_name: made.by_name.clone(), role: made.role.clone(), commit: commit.clone(), at: crate::db::now(), ..Default::default() });
        if crate::tasks::set_status(state, &mut t, "done", &made.by, Some(&line)) {
            crate::mirror::write_through(state, &before, &t).await;
        }
    }
}

/// The list of Follow-ups `made` for a verdict's or submit's comment: those handed in (a heading, then one line each
/// with its severity and its link in Loft: a path for a note in Loft, `local`; Loft's address on the tailnet for
/// GitHub), those seen again and those that no longer happen. Empty with none.
pub fn listed(state: &AppState, made: &Made, local: bool) -> String {
    if made.is_empty() {
        return String::new();
    }
    let web = if local { Some(String::new()) } else { crate::tailnet::web_url(state.cfg.port) };
    let link = |t: &Task| match &web {
        Some(web) => format!("[{}]({web}/issues/{})", t.title, t.id),
        None => format!("{} (Loft issue `{}`)", t.title, t.id),
    };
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

/// The brief lines that list the open Follow-ups of `project`, highest severity first, then the most recently seen,
/// and say how to mark one seen again or no longer happening with `tool`. Empty when it has none.
pub fn open_in_brief(state: &AppState, project: &str, tool: &str) -> String {
    let open = open_of(state, project);
    if open.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = open
        .iter()
        .map(|t| {
            let fu = t.follow_up.clone().unwrap_or_default();
            let sev = if SEVERITIES.contains(&fu.severity.as_str()) { fu.severity.as_str() } else { "low" };
            let times = if fu.times_seen() > 1 { format!(", seen {}×", fu.times_seen()) } else { String::new() };
            format!("  - {sev}: \"{}\" (`{}`{times})", t.title, t.id)
        })
        .collect();
    format!(
        "- The project's open Follow-ups are below. One you meet again isn't handed in again: put its id in `seen_again` of `{tool}`, and Loft counts it. One you see no longer happens goes in `no_longer_happens`, with its id and the commit you checked it at, and Loft closes it.\n{}\n",
        lines.join("\n")
    )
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_title_on_several_lines_is_put_on_one() {
        let e = json!({ "follow_ups": [{ "title": " Cache\n  never\r\nexpires ", "severity": "HIGH", "problem": "p", "how_to_see": "h", "fix": "f" }] });
        let h = handed_in(&e, "").unwrap();
        assert_eq!((h[0].title.as_str(), h[0].severity.as_str()), ("Cache never expires", "high"));
    }
}
