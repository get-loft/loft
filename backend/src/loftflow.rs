//! A project's LoftFlow (ADR 0009): the ordered steps its Deliveries run. A group can have one too (ADR 0011): a
//! Delivery runs its project's own flow, else its group's, else the default made from the project's Ticket reviewers
//! setting. Only the user changes it, through `PUT /api/projects/loftflow`
//! (a user endpoint, ADR 0004); no MCP tool does. The Lead can only propose one (`propose_loftflow`): it waits in Needs
//! you and applies on the user's Approve. Every change is logged: who, when, and the flow before and after.

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiResult, bad};
use crate::db::Agent;
use crate::state::AppState;

/// How many log lines the endpoint returns.
const LOG_LIMIT: usize = 50;
/// The most steps a LoftFlow has.
const MAX_STEPS: usize = 12;
/// GitHub's longest label name.
const MAX_LABEL: usize = 50;
/// A proposal's title and reason, at most.
const MAX_TITLE: usize = 120;
const MAX_REASON: usize = 500;
/// The user's description of how work should be checked, at most.
const MAX_DESCRIPTION: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Before the build: the Designer's mockup for the spec's UI tickets.
    Design,
    /// The Dev builds the ticket.
    Build,
    /// Reviewers check each ticket.
    Check,
    /// The final review: its reviewers check the whole spec PR once every ticket is closed, all at once (#1401).
    FinalReview,
}

/// A role in a step, and the label a ticket needs for it to apply (none: every ticket). In the final review, the label
/// at least one ticket of the spec needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRole {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// One step: the roles it wakes together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    pub kind: Kind,
    pub roles: Vec<StepRole>,
    /// Only the Design step is ever off.
    #[serde(default = "on")]
    pub on: bool,
}

fn on() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoftFlow {
    pub steps: Vec<FlowStep>,
}

fn role(role: &str, label: Option<&str>) -> StepRole {
    StepRole { role: role.into(), label: label.map(String::from) }
}

fn step(kind: Kind, roles: Vec<StepRole>) -> FlowStep {
    FlowStep { kind, roles, on: true }
}

/// The flow of a project the user never changed: the Design step (off), the build, one check step with its Ticket
/// reviewers (the Designer only on `ui`), then the final Code Review.
pub fn default_flow(state: &AppState, project: &str) -> LoftFlow {
    let checks: Vec<StepRole> = crate::project_settings::ticket_reviewers(state, project)
        .into_iter()
        .map(|r| role(r, (r == "designer").then_some("ui")))
        .collect();
    let mut steps = vec![FlowStep { on: false, ..step(Kind::Design, vec![role("designer", Some("ui"))]) }, step(Kind::Build, vec![role("dev", None)])];
    if !checks.is_empty() {
        steps.push(step(Kind::Check, checks));
    }
    steps.push(step(Kind::FinalReview, vec![role("code_reviewer", None)]));
    LoftFlow { steps }
}

/// The key a group's flow and its Changes are stored under: `~` and its name. No project name starts with `~`
/// ([`crate::repos::project_name`]), so the two never meet.
pub(crate) fn group_key(group: &str) -> String {
    format!("~{}", group.trim())
}

/// The flow saved under `key` (a project, or [`group_key`]), if the user saved one.
fn saved(state: &AppState, key: &str) -> Option<LoftFlow> {
    state.db.loftflow(key).ok().flatten().and_then(|s| serde_json::from_str(&s).ok())
}

/// The LoftFlow a Delivery of `project` delivered by `group` runs: the project's own, else the group's, else the
/// default. With no group (Project settings), the project's own or the default.
pub fn flow(state: &AppState, project: &str, group: &str) -> LoftFlow {
    let (project, group) = (project.trim(), group.trim());
    saved(state, project)
        .or_else(|| if group.is_empty() { None } else { saved(state, &group_key(group)) })
        .unwrap_or_else(|| default_flow(state, project))
}

/// The roles of each check step of the flow `project` runs for `group`, in order, with the label each needs.
pub fn checks(state: &AppState, project: &str, group: &str) -> Vec<Vec<StepRole>> {
    flow(state, project, group).steps.into_iter().filter(|s| s.kind == Kind::Check && s.on).map(|s| s.roles).collect()
}

/// Whether the flow `project` runs for `group` has its Design step on: UI tickets wait for the design from the
/// spec's UI grill.
pub fn design_on(state: &AppState, project: &str, group: &str) -> bool {
    design_is_on(&flow(state, project, group))
}

/// Whether flow `f` has its Design step on.
fn design_is_on(f: &LoftFlow) -> bool {
    f.steps.iter().any(|s| s.kind == Kind::Design && s.on)
}

/// `project`'s own flow was saved or removed: a waiting proposal for it now shows another Now, out of date, so an open
/// Needs you redraws it; and when its Design step went off (`designed` before) for `group`, its held UI tickets start.
async fn project_flow_changed(state: &AppState, project: &str, group: &str, designed: bool) {
    if state.db.loftflow_proposals().unwrap_or_default().iter().any(|p| p.project == project) {
        crate::needs_you::changed(state);
    }
    if designed && !design_on(state, project, group) {
        crate::delivery::flow_changed(state, project).await;
    }
}

/// The roles of the final review the flow `project` runs for `group` ends with, each with the label a ticket of the spec
/// needs for it. Empty without one.
pub fn final_roles(state: &AppState, project: &str, group: &str) -> Vec<StepRole> {
    flow(state, project, group).steps.into_iter().filter(|s| s.kind == Kind::FinalReview && s.on).flat_map(|s| s.roles).collect()
}

/// A reviewer role of a flow ([`reviewer_roles`]).
pub struct Reviewer {
    pub role: String,
    /// The label each of its check steps needs (None: every ticket); empty when it's only in the final review.
    pub labels: Vec<Option<String>>,
    /// Whether it's in the flow's final review.
    pub final_review: bool,
    /// The label a ticket of the spec needs for it to be in that final review (None: every spec).
    pub final_label: Option<String>,
}

/// The reviewer roles of the flow `project` runs for `group`, each once in flow order: the roles of its check steps,
/// then those only its final review has. A Delivery's checks
/// with no agent and `list_projects`' both go by it (#700). The Design step isn't one.
pub fn reviewer_roles(state: &AppState, project: &str, group: &str) -> Vec<Reviewer> {
    let f = flow(state, project, group);
    let mut out: Vec<Reviewer> = vec![];
    for r in f.steps.iter().filter(|s| s.kind == Kind::Check && s.on).flat_map(|s| &s.roles) {
        match out.iter_mut().find(|o| o.role == r.role) {
            Some(o) => o.labels.push(r.label.clone()),
            None => out.push(Reviewer { role: r.role.clone(), labels: vec![r.label.clone()], final_review: false, final_label: None }),
        }
    }
    for r in f.steps.iter().filter(|s| s.kind == Kind::FinalReview && s.on).flat_map(|s| &s.roles) {
        match out.iter_mut().find(|o| o.role == r.role) {
            Some(o) => (o.final_review, o.final_label) = (true, r.label.clone()),
            None => out.push(Reviewer { role: r.role.clone(), labels: vec![], final_review: true, final_label: r.label.clone() }),
        }
    }
    out
}

/// A group's own flow: the one the user saved, or the default (its projects' Ticket reviewers aside).
fn group_flow(state: &AppState, group: &str) -> LoftFlow {
    saved(state, &group_key(group)).unwrap_or_else(|| default_flow(state, ""))
}

/// Checks a flow the user sent and tidies its labels (trimmed; an empty one is none). The shape is fixed: an
/// optional Design step first, the Build, the check steps, and an optional final review last.
fn valid(mut f: LoftFlow) -> Result<LoftFlow, String> {
    if f.steps.len() > MAX_STEPS {
        return Err(format!("A LoftFlow has at most {MAX_STEPS} steps."));
    }
    for s in &mut f.steps {
        for r in &mut s.roles {
            r.role = r.role.trim().to_string();
            r.label = r.label.as_deref().map(str::trim).filter(|l| !l.is_empty()).map(String::from);
            if r.label.as_ref().is_some_and(|l| l.chars().count() > MAX_LABEL) {
                return Err(format!("A label has at most {MAX_LABEL} characters."));
            }
        }
    }
    let builds: Vec<usize> = f.steps.iter().enumerate().filter(|(_, s)| s.kind == Kind::Build).map(|(i, _)| i).collect();
    let [build] = builds[..] else { return Err("A LoftFlow has exactly one Build step.".into()) };
    for (i, s) in f.steps.iter().enumerate() {
        let only = |want: &str, label: Option<&str>| s.roles.len() == 1 && s.roles[0].role == want && s.roles[0].label.as_deref() == label;
        match s.kind {
            Kind::Design if i != 0 => return Err("The Design step comes first, before the Build.".into()),
            Kind::Design if !only("designer", Some("ui")) => return Err("The Design step has the Designer, only on `ui` tickets.".into()),
            Kind::Build if !only("dev", None) => return Err("The Build step has the Dev alone, on every ticket.".into()),
            Kind::Check if i < build => return Err("Check steps come after the Build.".into()),
            Kind::Check if s.roles.is_empty() => return Err("A check step has at least one role.".into()),
            Kind::FinalReview if i != f.steps.len() - 1 => return Err("The final review is the last step.".into()),
            Kind::FinalReview if s.roles.is_empty() => return Err("The final review has at least one role: remove the step instead.".into()),
            _ => {}
        }
        if !s.on && s.kind != Kind::Design {
            return Err("Only the Design step can be off: remove another step instead.".into());
        }
        if matches!(s.kind, Kind::Check | Kind::FinalReview) {
            for (j, r) in s.roles.iter().enumerate() {
                if !crate::project_settings::REVIEWER_ROLES.iter().any(|(k, _)| *k == r.role) {
                    let roles = crate::project_settings::REVIEWER_ROLES.iter().map(|(k, _)| format!("`{k}`")).collect::<Vec<_>>().join(", ");
                    let what = if s.kind == Kind::Check { "check tickets: a check step" } else { "check a finished spec: the final review" };
                    return Err(format!("`{}` can't {what} takes {roles}.", r.role));
                }
                if s.roles[..j].iter().any(|o| o.role == r.role) {
                    return Err(format!("`{}` is twice in one step.", r.role));
                }
            }
        }
    }
    Ok(f)
}

/// The Changes of the flow saved under `key`, newest first. A removed flow's `after` is null.
fn log(state: &AppState, key: &str) -> Vec<Value> {
    state
        .db
        .loftflow_log(key, LOG_LIMIT)
        .unwrap_or_default()
        .into_iter()
        .map(|(at, by, before, after, note)| {
            let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
            json!({ "at": at, "by": by, "before": parse(&before), "after": parse(&after), "note": note })
        })
        .collect()
}

/// A project's flow as Project settings show it: the flow it runs (its own, else its first group's, else the default),
/// whether it has its own (`own_flow`; `default` when it never saved one), and the flows of the groups working in it
/// that have one (`group_flows`, by name: with no own flow it follows them, #1188).
fn view(state: &AppState, project: &str) -> Value {
    let edited = state.db.loftflow(project).ok().flatten().is_some();
    let groups = project_groups(state, project);
    let first = groups.first().map_or("", |(g, _)| g.as_str());
    // The describe-it box needs a Lead to draft: without one it says so and keeps the templates.
    let lead = state.db.agent_with_role(project, "lead").ok().flatten().map(|a| json!({ "id": a.id, "name": a.name, "avatar": a.avatar }));
    let group_flows: Vec<Value> = groups.iter().map(|(g, f)| json!({ "group": g, "flow": f })).collect();
    json!({ "project": project, "flow": flow(state, project, first), "default": !edited, "own_flow": edited, "group_flows": group_flows, "log": log(state, project), "roles": roles(state, project), "lead": lead })
}

/// The groups working in `project` that have a flow, by name, with it.
fn project_groups(state: &AppState, project: &str) -> Vec<(String, LoftFlow)> {
    let agents = state.db.list_agents().unwrap_or_default();
    let mut groups: Vec<&str> = agents.iter().filter(|a| !a.team().is_empty() && (a.project.trim() == project || a.has_project(project))).map(|a| a.team()).collect();
    groups.sort_unstable();
    groups.dedup();
    groups.into_iter().filter_map(|g| saved(state, &group_key(g)).map(|f| (g.to_string(), f))).collect()
}

/// The projects `group`'s agents work in, sorted.
fn group_projects(agents: &[Agent], group: &str) -> Vec<String> {
    let mut all: Vec<String> = agents
        .iter()
        .filter(|a| a.team() == group)
        .flat_map(|a| std::iter::once(a.project.trim().to_string()).chain(a.projects.iter().map(|p| p.trim().to_string())))
        .filter(|p| !p.is_empty())
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// A group's flow as its pane shows it: the flow, whether it has none yet, its Changes, the roles by the group's
/// agents, its Lead, the projects that follow it and those with their own flow.
fn group_view(state: &AppState, group: &str) -> Value {
    let agents = state.db.list_agents().unwrap_or_default();
    let (own, follows): (Vec<String>, Vec<String>) = group_projects(&agents, group).into_iter().partition(|p| saved(state, p).is_some());
    let lead = agents.iter().find(|a| a.team() == group && a.role == "lead").map(|a| json!({ "id": a.id, "name": a.name, "avatar": a.avatar }));
    let roles: Vec<Value> = std::iter::once("dev")
        .chain(crate::project_settings::REVIEWER_ROLES.iter().map(|(k, _)| *k))
        .map(|r| {
            let all: Vec<Agent> = agents.iter().filter(|a| a.team() == group && a.role == r).cloned().collect();
            json!({ "role": r, "label": crate::planning::role_label(r), "agent": crate::project_settings::shown(&all), "groups": null })
        })
        .collect();
    let key = group_key(group);
    json!({ "group": group, "flow": group_flow(state, group), "default": saved(state, &key).is_none(), "log": log(state, &key), "roles": roles, "lead": lead, "follows": follows, "own": own })
}

/// Every role a step can have, as the user sees it, with the agents a Delivery of the project wakes in it, by the
/// team rule as Project settings show them (none: a step skips it): the first one's face, every one's name and every
/// one's id (Live finds a run's role by its agent). When they depend on the group delivering, `agent` has every
/// group's, each name with its group, and `groups` each group's.
fn roles(state: &AppState, project: &str) -> Vec<Value> {
    let agents = state.db.list_agents().unwrap_or_default();
    std::iter::once("dev")
        .chain(crate::project_settings::REVIEWER_ROLES.iter().map(|(k, _)| *k))
        .map(|r| {
            let (agent, groups) = match crate::project_settings::role_agents(&agents, project, r) {
                Ok(a) => (a, None),
                Err(each) => (any_group(&each), Some(each)),
            };
            json!({ "role": r, "label": crate::planning::role_label(r), "agent": agent, "groups": groups })
        })
        .collect()
}

/// One role's agents across the groups `each` lists ([`crate::project_settings::role_agents`]): the first one's face,
/// every one's name with its group and every one's id, once each. None when no group has one.
fn any_group(each: &[Value]) -> Option<Value> {
    let (mut ids, mut names): (Vec<Value>, Vec<String>) = (vec![], vec![]);
    let mut first: Option<&Value> = None;
    for g in each {
        let a = &g["agent"];
        if a.is_null() {
            continue;
        }
        first.get_or_insert(a);
        for id in a["ids"].as_array().into_iter().flatten() {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        names.push(format!("{} ({})", a["name"].as_str().unwrap_or(""), g["group"].as_str().unwrap_or("")));
    }
    first.map(|a| json!({ "id": a["id"], "ids": ids, "name": names.join(", "), "avatar": a["avatar"] }))
}

fn project_of(raw: &str) -> Result<String, crate::api::ApiError> {
    match crate::repos::project_name(raw) {
        Ok(p) if !p.is_empty() => Ok(p),
        Ok(_) => Err(bad("project is required")),
        Err(e) => Err(bad(e)),
    }
}

/// A group's name as a request sends it: trimmed, not empty, at most 100 characters, no control characters.
fn group_of(raw: &str) -> Result<String, crate::api::ApiError> {
    let g = raw.trim();
    if g.is_empty() || g.chars().count() > 100 || g.chars().any(char::is_control) {
        return Err(bad("group must be a group's name"));
    }
    Ok(g.to_string())
}

/// What a request reads or writes: a project's flow, or a group's (`group` set).
#[derive(Deserialize)]
pub struct FlowQuery {
    #[serde(default)]
    project: String,
    #[serde(default)]
    group: Option<String>,
}

/// `GET /api/projects/loftflow?project=` or `?group=`: the project's LoftFlow, whether it's still the default, and its
/// changes; or the group's, with the projects that follow it. A group no agent has and with no flow is a 404.
pub async fn get_route(State(state): State<AppState>, Query(q): Query<FlowQuery>) -> ApiResult<Value> {
    if let Some(g) = q.group.as_deref() {
        let g = group_of(g)?;
        let known = saved(&state, &group_key(&g)).is_some() || state.db.list_agents()?.iter().any(|a| a.team() == g);
        if !known {
            return Err(crate::api::ApiError(axum::http::StatusCode::NOT_FOUND, format!("No group called {g}.")));
        }
        return Ok(Json(group_view(&state, &g)));
    }
    Ok(Json(view(&state, &project_of(&q.project)?)))
}

/// `PUT /api/projects/loftflow` with `{ project, steps, from? }` (`from`: the group's flow a following project's draft
/// was copied from, #1188) or `{ group, steps, follow? }`: the user's whole new LoftFlow.
/// `follow`: the group's projects with their own flow that follow the group's from now on (#1188).
pub async fn put_route(State(state): State<AppState>, Json(body): Json<Value>) -> ApiResult<Value> {
    let after: LoftFlow = serde_json::from_value(json!({ "steps": body["steps"] })).map_err(|e| bad(format!("steps aren't a LoftFlow: {e}")))?;
    if let Some(g) = body["group"].as_str() {
        let g = group_of(g)?;
        let after = valid(after).map_err(bad)?;
        let key = group_key(&g);
        let had = saved(&state, &key);
        let before = group_flow(&state, &g);
        // A first save keeps even the default's shape: the group has a flow from now on.
        let changed = had.is_none() || after != before;
        if changed {
            let (b, a) = (serde_json::to_string(&before).unwrap(), serde_json::to_string(&after).unwrap());
            state.db.save_loftflow(&key, "user", "", &b, &a)?;
        }
        // Projects of the group the user ticked to follow it (the first save asks): each loses its own flow, logged
        // in its Changes. Done before the wakes below, so they read the flow each project runs from now on.
        let mine = group_projects(&state.db.list_agents()?, &g);
        let mut followed = Vec::new();
        for p in body["follow"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let (true, Some(own)) = (mine.iter().any(|m| m == p), saved(&state, p)) {
                state.db.remove_loftflow(p, "user", &g, &serde_json::to_string(&own).unwrap())?;
                followed.push((p, design_is_on(&own)));
            }
        }
        // A waiting proposal for the group, or for a project that follows it, now shows another Now.
        if (changed || !followed.is_empty()) && !state.db.loftflow_proposals()?.is_empty() {
            crate::needs_you::changed(&state);
        }
        if changed && had.as_ref().is_some_and(design_is_on) && !design_is_on(&after) {
            crate::delivery::group_flow_changed(&state, &g).await;
        }
        for (p, designed) in followed {
            if designed && !design_on(&state, p, &g) {
                crate::delivery::flow_changed(&state, p).await;
            }
        }
        return Ok(Json(group_view(&state, &g)));
    }
    let project = project_of(body["project"].as_str().unwrap_or(""))?;
    let after = valid(after).map_err(bad)?;
    // A project with no flow of its own follows its groups' flows: its first save copies the one it came `from` (the
    // first group's when the body names none of them), even unchanged.
    let following = if saved(&state, &project).is_none() {
        let groups: Vec<String> = project_groups(&state, &project).into_iter().map(|(g, _)| g).collect();
        groups.iter().find(|g| Some(g.as_str()) == body["from"].as_str()).or(groups.first()).cloned()
    } else {
        None
    };
    let group = following.clone().unwrap_or_default();
    let before = flow(&state, &project, &group);
    let designed = design_on(&state, &project, &group);
    if after != before || following.is_some() {
        let (b, a) = (serde_json::to_string(&before).unwrap(), serde_json::to_string(&after).unwrap());
        state.db.save_loftflow(&project, "user", &group, &b, &a)?;
        project_flow_changed(&state, &project, &group, designed).await;
    }
    Ok(Json(view(&state, &project)))
}

/// `DELETE /api/projects/loftflow?group=`: removes the group's flow, logged on the group. Its projects without their
/// own flow run the default again. `?project=` (#1188): removes the project's own flow, logged in its Changes with the
/// group it follows from then on.
pub async fn delete_route(State(state): State<AppState>, Query(q): Query<FlowQuery>) -> ApiResult<Value> {
    let Some(g) = q.group.as_deref() else {
        let project = project_of(&q.project)?;
        let group = project_groups(&state, &project).into_iter().next().map(|(g, _)| g).unwrap_or_default();
        let designed = design_on(&state, &project, &group);
        if let Some(before) = saved(&state, &project) {
            state.db.remove_loftflow(&project, "user", &group, &serde_json::to_string(&before).unwrap())?;
            project_flow_changed(&state, &project, &group, designed).await;
        }
        return Ok(Json(view(&state, &project)));
    };
    let g = group_of(g)?;
    let key = group_key(&g);
    if let Some(before) = saved(&state, &key) {
        state.db.remove_loftflow(&key, "user", "", &serde_json::to_string(&before).unwrap())?;
        if !state.db.loftflow_proposals()?.is_empty() {
            crate::needs_you::changed(&state);
        }
        if design_is_on(&before) {
            crate::delivery::group_flow_changed(&state, &g).await;
        }
    }
    Ok(Json(group_view(&state, &g)))
}

#[derive(Deserialize)]
pub struct DraftBody {
    #[serde(default)]
    project: String,
    #[serde(default)]
    group: Option<String>,
    text: String,
}

/// `POST /api/projects/loftflow/draft` with `{ project, text }` or `{ group, text }`: the user describes how work
/// should be checked, and the project's (or the group's) Lead drafts a LoftFlow from it with `propose_loftflow`. The
/// user's words show in the Lead's chat.
pub async fn draft_route(State(state): State<AppState>, Json(body): Json<DraftBody>) -> ApiResult<Value> {
    if let Some(g) = body.group.as_deref() {
        let g = group_of(g)?;
        let text = described(&body.text)?;
        let lead = state
            .db
            .list_agents()?
            .into_iter()
            .find(|a| a.team() == g && a.role == "lead")
            .ok_or_else(|| crate::api::ApiError(axum::http::StatusCode::NOT_FOUND, format!("{g} has no Lead to draft a LoftFlow. Pick a template instead.")))?;
        crate::agents::add_msg(&state, &lead.id, None, "user", "text", text, json!({ "loftflow_draft_group": g }));
        let now = serde_json::to_string(&group_flow(&state, &g)).unwrap();
        let wake = format!(
            "[LoftFlow draft for the group {g}] The user describes how they want work in {g}'s Deliveries checked:\n{text}\n\nDraft {g}'s LoftFlow from it and send it with `mcp__loft__propose_loftflow` (group `{g}`), a short title and your reason in one sentence. It applies only if the user approves it. If the description can't be a LoftFlow, say why in one or two lines instead.\nThe LoftFlow now: {now}"
        );
        crate::agents::wake_for_user(&state, &lead.id, wake);
        return Ok(Json(json!({ "lead": { "id": lead.id, "name": lead.name, "avatar": lead.avatar } })));
    }
    let project = project_of(&body.project)?;
    let text = described(&body.text)?;
    let lead = state
        .db
        .agent_with_role(&project, "lead")?
        .ok_or_else(|| crate::api::ApiError(axum::http::StatusCode::NOT_FOUND, format!("{project} has no Lead to draft a LoftFlow. Pick a template instead.")))?;
    crate::agents::add_msg(&state, &lead.id, None, "user", "text", text, json!({ "loftflow_draft": project }));
    crate::agents::wake_for_user(&state, &lead.id, draft_prompt(&state, &project, lead.team(), text));
    Ok(Json(json!({ "lead": { "id": lead.id, "name": lead.name, "avatar": lead.avatar } })))
}

/// The user's description, trimmed: not empty, at most [`MAX_DESCRIPTION`] characters.
fn described(text: &str) -> Result<&str, crate::api::ApiError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(bad("Describe how you want work checked."));
    }
    if text.chars().count() > MAX_DESCRIPTION {
        return Err(bad(format!("A description has at most {MAX_DESCRIPTION} characters.")));
    }
    Ok(text)
}

/// The Lead's wake for a description: the user's words, the flow now and the team's roles, and to answer with
/// `propose_loftflow`.
fn draft_prompt(state: &AppState, project: &str, group: &str, text: &str) -> String {
    let now = serde_json::to_string(&flow(state, project, group)).unwrap();
    let team: Vec<String> = roles(state, project)
        .iter()
        .map(|r| format!("`{}` ({})", r["role"].as_str().unwrap_or(""), r["agent"]["name"].as_str().map_or("no one on the team: a step skips it", |n| n)))
        .collect();
    format!(
        "[LoftFlow draft for {project}] The user describes how they want work on {project} checked:\n{text}\n\nDraft {project}'s LoftFlow from it and send it with `mcp__loft__propose_loftflow` (project `{project}`), a short title and your reason in one sentence. It shows on the user's graph with its changes marked and applies only if they approve it. If the description can't be a LoftFlow, say why in one or two lines instead.\nThe LoftFlow now: {now}\nThe roles: {}.",
        team.join(", ")
    )
}

// ---- the Lead's proposals --------------------------------------------------

pub fn mcp_tools() -> Vec<Value> {
    vec![json!({
        "name": "propose_loftflow",
        "description": "As a Lead: propose a whole new LoftFlow for one of your projects, or for your own group (`group`: the flow its projects follow unless they have their own), with a short title and your reason. It changes nothing: it waits in the user's Needs you, showing the flow now and the one you propose, and applies only if the user approves it. A new proposal replaces the one the project (or the group) had waiting. Read the current flow first with `project_settings`: `steps` is the whole list, in order, each `{ kind, roles: [{ role, label? }], on }`. `kind` is `design` (optional, first: the Designer only on `ui`, `on` true or false), `build` (exactly one: the Dev), `check` (after the build: one or more of `qa`, `security`, `designer`, `code_reviewer`, each on every ticket or only on tickets with its `label`, all running together) or `final_review` (optional, last: one or more of the same roles as a check step, all checking the whole spec PR at the same time once the spec's last ticket closes, each on every spec or only on specs with at least one ticket that has its `label`; the PR goes ready once all of them passed it).",
        "inputSchema": { "type": "object", "properties": {
            "project": { "type": "string", "description": "The project; your main project when omitted." },
            "group": { "type": "string", "description": "Your own group's name, to propose its flow instead of a project's." },
            "title": { "type": "string", "description": "What changes, in a few words, like \"Run Security before QA\"." },
            "reason": { "type": "string", "description": "Why, in a sentence the user reads before approving." },
            "steps": { "type": "array", "items": { "type": "object" }, "description": "The whole proposed LoftFlow, in order." }
        }, "required": ["title", "reason", "steps"] }
    })]
}

/// Handle the proposal tool. None when `name` isn't it.
pub fn mcp_call(state: &AppState, me: &Agent, name: &str, args: &Value) -> Option<Result<String, String>> {
    (name == "propose_loftflow").then(|| propose(state, me, args))
}

/// `propose_loftflow`: the Lead's whole new flow waits in Needs you; nothing changes until the user approves it.
fn propose(state: &AppState, me: &Agent, args: &Value) -> Result<String, String> {
    if me.role != "lead" {
        return Err("Only the project's Lead proposes a LoftFlow change. Tell the Lead what you'd change and why.".into());
    }
    let group = args["group"].as_str().map(str::trim).filter(|g| !g.is_empty());
    if let Some(g) = group {
        if args["project"].as_str().is_some_and(|p| !p.trim().is_empty()) {
            return Err("Send `project` or `group`, not both.".into());
        }
        if me.team().is_empty() {
            return Err(format!("You're in no group, so you can't propose {g}'s LoftFlow. Propose one for your project instead."));
        }
        if g != me.team() {
            return Err(format!("{g} isn't your group: you can only propose your own group's LoftFlow, {}'s.", me.team()));
        }
    }
    // A group's proposal waits under the group's key, as its flow is saved.
    let (key, name) = match group {
        Some(g) => (group_key(g), g.to_string()),
        None => {
            let p = crate::project_settings::project_arg(me, args)?;
            (p.clone(), p)
        }
    };
    let words = |k: &str, max: usize| -> Result<String, String> {
        let v = args[k].as_str().map(str::trim).filter(|v| !v.is_empty()).ok_or(format!("`{k}` is required."))?;
        if v.chars().count() > max {
            return Err(format!("`{k}` has at most {max} characters."));
        }
        Ok(v.to_string())
    };
    let (title, reason) = (words("title", MAX_TITLE)?, words("reason", MAX_REASON)?);
    let after: LoftFlow = serde_json::from_value(json!({ "steps": args["steps"] })).map_err(|e| format!("`steps` isn't a LoftFlow: {e}"))?;
    let after = valid(after)?;
    // The group's own flow; or the flow the project runs for the Lead's group: its own, else the group's it follows
    // (ADR 0011).
    let before = if group.is_some() { group_flow(state, &name) } else { flow(state, &name, me.team()) };
    if after == before {
        return Err(format!("That is {name}'s LoftFlow already: there is nothing to propose."));
    }
    state
        .db
        .propose_loftflow(&crate::db::LoftFlowProposal {
            id: 0,
            project: key,
            agent_id: me.id.clone(),
            title,
            reason,
            before: serde_json::to_string(&before).unwrap(),
            after: serde_json::to_string(&after).unwrap(),
            created_at: crate::db::now(),
        })
        .map_err(|e| e.to_string())?;
    Ok(format!("Proposed. It waits in the user's Needs you; {name}'s LoftFlow stays as it is unless the user approves it."))
}

/// Whose saved LoftFlow `project` runs for `me`'s group, "its own" or "the kiln group's": None on Loft's default, the only
/// one the Ticket reviewers shape.
pub(crate) fn saved_for(state: &AppState, me: &Agent, project: &str) -> Option<String> {
    let group = me.team();
    if saved(state, project).is_some() {
        return Some("its own".into());
    }
    (!group.is_empty() && saved(state, &group_key(group)).is_some()).then(|| format!("the {group} group's"))
}

/// The LoftFlow `project` runs for `me`'s group as `project_settings` shows it, its steps as `propose_loftflow` takes
/// them, and where it comes from. When it's the project's own, the group's follows, since a Lead can propose that too.
pub(crate) fn tool_text(state: &AppState, me: &Agent, project: &str) -> String {
    let steps = |f: &LoftFlow| serde_json::to_string(&f.steps).unwrap_or_default();
    let group = me.team();
    let groups = (!group.is_empty()).then(|| saved(state, &group_key(group))).flatten();
    let own = saved(state, project).is_some();
    let from = match (own, &groups) {
        (true, _) => "its own".to_string(),
        (false, Some(_)) => format!("it follows the {group} group's"),
        (false, None) => "Loft's default".to_string(),
    };
    let mut out = format!("LoftFlow of {project} ({from}), its steps in order: {}", steps(&flow(state, project, group)));
    if let (true, Some(g)) = (own, &groups) {
        out += &format!("\nLoftFlow of the {group} group, for its projects without their own: {}", steps(g));
    }
    out
}

/// The group of the Lead that sent proposal `p`: the project's flow it compares with is the one the project runs for
/// that group. Empty when the Lead is gone.
fn lead_group(state: &AppState, p: &crate::db::LoftFlowProposal) -> String {
    state.db.get_agent(&p.agent_id).ok().flatten().map(|a| a.team().to_string()).unwrap_or_default()
}

/// The group a proposal is for, when it's a group's ([`group_key`]); None for a project's.
pub(crate) fn proposal_group(p: &crate::db::LoftFlowProposal) -> Option<&str> {
    p.project.strip_prefix('~')
}

/// A proposal as its Needs you item shows it: the flow now and the proposed one, and whether the user changed the flow
/// after the Lead proposed (then Now is the current flow, not the one the Lead saw), the roles as the editor names them,
/// and the Lead's avatar for its sticker. A group's names the group and how many projects follow it (`project` is
/// empty); a project's that follows the Lead's group names that group in `follows`: approving gives it its own flow.
pub(crate) fn proposal_view(state: &AppState, p: &crate::db::LoftFlowProposal) -> Value {
    let seen: Option<LoftFlow> = serde_json::from_str(&p.before).ok();
    let proposed: Value = serde_json::from_str(&p.after).unwrap_or(Value::Null);
    let lead = state.db.get_agent(&p.agent_id).ok().flatten().map(|a| a.avatar);
    if let Some(g) = proposal_group(p) {
        let v = group_view(state, g);
        let now = group_flow(state, g);
        let projects = v["follows"].as_array().map_or(0, Vec::len);
        return json!({ "id": p.id, "project": "", "group": g, "projects": projects, "now": now, "proposed": proposed, "stale": seen.as_ref() != Some(&now), "roles": v["roles"], "lead_avatar": lead });
    }
    let group = lead_group(state, p);
    let now = flow(state, &p.project, &group);
    let follows = (!group.is_empty() && saved(state, &p.project).is_none() && saved(state, &group_key(&group)).is_some()).then_some(group);
    json!({ "id": p.id, "project": p.project, "follows": follows, "now": now, "proposed": proposed, "stale": seen.as_ref() != Some(&now), "roles": roles(state, &p.project), "lead_avatar": lead })
}

#[derive(Deserialize)]
pub struct Decision {
    decision: String,
}

/// `POST /api/projects/loftflow/proposals/{id}` with `{ decision: "approve" | "reject" }`: the user's answer to a
/// Lead's proposal. Approve saves the proposed flow, logged as the Lead's proposal with its reason; Reject drops it.
pub async fn decide_route(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<Decision>) -> ApiResult<Value> {
    let p = state.db.loftflow_proposals()?.into_iter().find(|p| p.id == id).ok_or_else(|| crate::api::ApiError(axum::http::StatusCode::NOT_FOUND, "That proposal is gone: it was approved, rejected or replaced.".into()))?;
    match body.decision.as_str() {
        "approve" => {
            let after: LoftFlow = serde_json::from_str(&p.after).map_err(|e| bad(format!("The proposal isn't a LoftFlow any more: {e}")))?;
            let after = valid(after).map_err(bad)?;
            if let Some(g) = proposal_group(&p) {
                // Logged on the group, as the Lead's with its reason; every project that follows it changes at once.
                let had = saved(&state, &p.project);
                let before = group_flow(&state, g);
                if had.is_none() || after != before {
                    state.db.save_loftflow(&p.project, "lead", &p.reason, &serde_json::to_string(&before).unwrap(), &serde_json::to_string(&after).unwrap())?;
                    if had.as_ref().is_some_and(design_is_on) && !design_is_on(&after) {
                        crate::delivery::group_flow_changed(&state, g).await;
                    }
                }
                state.db.delete_loftflow_proposal(id)?;
                return Ok(Json(group_view(&state, g)));
            }
            let group = lead_group(&state, &p);
            let before = flow(&state, &p.project, &group);
            let designed = design_on(&state, &p.project, &group);
            if after != before {
                state.db.save_loftflow(&p.project, "lead", &p.reason, &serde_json::to_string(&before).unwrap(), &serde_json::to_string(&after).unwrap())?;
                if designed && !design_on(&state, &p.project, &group) {
                    crate::delivery::flow_changed(&state, &p.project).await;
                }
            }
            state.db.delete_loftflow_proposal(id)?;
            Ok(Json(view(&state, &p.project)))
        }
        "reject" => {
            state.db.delete_loftflow_proposal(id)?;
            Ok(Json(match proposal_group(&p) {
                Some(g) => group_view(&state, g),
                None => view(&state, &p.project),
            }))
        }
        _ => Err(bad("decision is `approve` or `reject`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn put(st: &AppState, project: &str, steps: Value) -> Result<Value, crate::api::ApiError> {
        put_route(State(st.clone()), Json(json!({ "project": project, "steps": steps }))).await.map(|Json(v)| v)
    }

    async fn get(st: &AppState, project: &str) -> Value {
        get_route(State(st.clone()), Query(FlowQuery { project: project.into(), group: None })).await.ok().unwrap().0
    }

    fn default_json() -> Value {
        json!([
            { "kind": "design", "roles": [{ "role": "designer", "label": "ui" }], "on": false },
            { "kind": "build", "roles": [{ "role": "dev" }], "on": true },
            { "kind": "check", "roles": [{ "role": "qa" }, { "role": "security" }, { "role": "designer", "label": "ui" }], "on": true },
            { "kind": "final_review", "roles": [{ "role": "code_reviewer" }], "on": true },
        ])
    }

    #[tokio::test]
    async fn a_role_shows_every_agent_of_the_team_in_it() {
        let st = crate::tasks::tests::state();
        let mut ids = vec![];
        for n in ["Loft Designer", "Loft Designer (2)"] {
            let mut a = crate::tasks::tests::agent(&st, n);
            (a.project, a.role) = ("two".into(), "designer".into());
            st.db.save_agent(&a).unwrap();
            ids.push(a.id);
        }
        let v = get(&st, "two").await;
        let designer = v["roles"].as_array().unwrap().iter().find(|r| r["role"] == "designer").unwrap();
        assert_eq!(designer["agent"]["name"], "Loft Designer, Loft Designer (2)");
        assert_eq!(designer["agent"]["ids"], json!(ids), "Live finds a run's role by any of them");
        let rows = crate::project_settings::reviewer_rows(&st, "two");
        assert_eq!(rows.iter().find(|r| r["role"] == "designer").unwrap()["agent"]["name"], "Loft Designer, Loft Designer (2)");
    }

    #[tokio::test]
    async fn a_project_never_changed_reads_the_default_made_from_its_ticket_reviewers() {
        let st = crate::tasks::tests::state();
        let v = get(&st, "never-touched").await;
        assert_eq!(v["flow"]["steps"], default_json());
        assert_eq!((v["default"].clone(), v["log"].clone()), (json!(true), json!([])));
        // Every role a step can have, with the team's agent in it: none on this team.
        let roles: Vec<_> = v["roles"].as_array().unwrap().iter().map(|r| (r["role"].as_str().unwrap(), r["label"].as_str().unwrap(), r["agent"].is_null())).collect();
        assert_eq!(roles, [("dev", "Dev", true), ("qa", "QA", true), ("security", "Security", true), ("designer", "Designer", true), ("code_reviewer", "Code reviewer", true)]);
        // Its Ticket reviewers shape the check step; none at all leaves no check step.
        crate::project_settings::set(&st, "rv", "ticket_reviewers", &json!(["security", "code_reviewer"]), None).unwrap();
        assert_eq!(checks(&st, "rv", ""), vec![vec![role("security", None), role("code_reviewer", None)]]);
        crate::project_settings::set(&st, "none", "ticket_reviewers", &json!([]), None).unwrap();
        assert!(checks(&st, "none", "").is_empty());
        assert!(!final_roles(&st, "none", "").is_empty());
    }

    /// #700: one list of a flow's reviewer roles, for a Delivery's checks with no agent and for `list_projects`.
    #[tokio::test]
    async fn reviewer_roles_lists_each_role_once_with_the_labels_of_its_steps_then_the_final_reviewer() {
        let st = crate::tasks::tests::state();
        let roles = |p: &str| reviewer_roles(&st, p, "").into_iter().map(|r| (r.role, r.labels, r.final_review)).collect::<Vec<_>>();
        let (none, ui, api) = (None::<String>, Some("ui".to_string()), Some("api".to_string()));
        assert_eq!(roles("never-touched"), [("qa".into(), vec![none.clone()], false), ("security".into(), vec![none.clone()], false), ("designer".into(), vec![ui.clone()], false), ("code_reviewer".into(), vec![], true)]);
        let mine = json!([
            { "kind": "build", "roles": [{ "role": "dev" }] },
            { "kind": "check", "roles": [{ "role": "designer", "label": "ui" }, { "role": "code_reviewer", "label": "api" }] },
            { "kind": "check", "roles": [{ "role": "designer" }] },
            { "kind": "final_review", "roles": [{ "role": "code_reviewer" }] },
        ]);
        put(&st, "mine", mine).await.ok().unwrap();
        assert_eq!(roles("mine"), [("designer".into(), vec![ui, none], false), ("code_reviewer".into(), vec![api], true)]);
    }

    #[tokio::test]
    async fn the_user_saves_a_flow_and_every_change_is_logged_with_who_when_and_before_and_after() {
        let st = crate::tasks::tests::state();
        let mine = json!([
            { "kind": "build", "roles": [{ "role": "dev" }] },
            { "kind": "check", "roles": [{ "role": "qa" }] },
            { "kind": "check", "roles": [{ "role": "security", "label": " backend " }, { "role": "designer", "label": "" }] },
        ]);
        let v = put(&st, "loft", mine.clone()).await.ok().unwrap();
        assert_eq!(v["default"], false);
        assert_eq!(v["flow"]["steps"][2]["roles"], json!([{ "role": "security", "label": "backend" }, { "role": "designer" }]), "labels tidied");
        assert!(final_roles(&st, "loft", "").is_empty(), "the final Code Review was removed");
        assert_eq!(checks(&st, "loft", "").len(), 2);
        put(&st, "loft", v["flow"]["steps"].clone()).await.ok().unwrap(); // no change: no line
        let log = get(&st, "loft").await["log"].as_array().unwrap().clone();
        assert_eq!(log.len(), 1, "{log:?}");
        assert_eq!(log[0]["by"], "user");
        assert_eq!(log[0]["before"]["steps"], default_json());
        assert_eq!(log[0]["after"]["steps"], v["flow"]["steps"]);
        assert!(chrono::DateTime::parse_from_rfc3339(log[0]["at"].as_str().unwrap()).is_ok());
        assert_eq!(get(&st, "other").await["log"], json!([]), "another project is untouched");
        // Its Ticket reviewers no longer shape a flow the user saved.
        crate::project_settings::set(&st, "loft", "ticket_reviewers", &json!(["code_reviewer"]), None).unwrap();
        assert_eq!(checks(&st, "loft", "")[0], vec![role("qa", None)]);
    }

    #[tokio::test]
    async fn a_flow_out_of_shape_is_refused_and_changes_nothing() {
        let st = crate::tasks::tests::state();
        let b = json!({ "kind": "build", "roles": [{ "role": "dev" }] });
        let qa = json!({ "kind": "check", "roles": [{ "role": "qa" }] });
        let design = json!({ "kind": "design", "roles": [{ "role": "designer", "label": "ui" }], "on": false });
        let cr = json!({ "kind": "final_review", "roles": [{ "role": "code_reviewer" }] });
        let cases = [
            json!([]),
            json!([qa]),
            json!([b, b]),
            json!([qa, b]),
            json!([b, design]),
            json!([b, cr, qa]),
            json!([b, { "kind": "check", "roles": [] }]),
            json!([b, { "kind": "check", "roles": [{ "role": "dev" }] }]),
            json!([b, { "kind": "check", "roles": [{ "role": "lead" }] }]),
            json!([b, { "kind": "check", "roles": [{ "role": "qa" }, { "role": "qa", "label": "ui" }] }]),
            json!([b, { "kind": "check", "roles": [{ "role": "qa" }], "on": false }]),
            json!([b, { "kind": "check", "roles": [{ "role": "qa", "label": "x".repeat(51) }] }]),
            json!([{ "kind": "build", "roles": [{ "role": "qa" }] }]),
            json!([{ "kind": "design", "roles": [{ "role": "designer" }] }, b]),
            json!([b, { "kind": "final_review", "roles": [] }]),
            json!([b, { "kind": "final_review", "roles": [{ "role": "dev" }] }]),
            json!([b, { "kind": "final_review", "roles": [{ "role": "qa" }, { "role": "qa", "label": "ui" }] }]),
            json!([b, { "kind": "final_review", "roles": [{ "role": "qa" }], "on": false }]),
            json!([b, { "kind": "lead", "roles": [{ "role": "lead" }] }]),
            json!("build"),
            json!(std::iter::once(b.clone()).chain(std::iter::repeat_n(qa.clone(), MAX_STEPS)).collect::<Vec<_>>()),
        ];
        for steps in cases {
            let err = put(&st, "loft", steps.clone()).await.unwrap_err();
            assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST, "{steps}");
        }
        assert_eq!(get(&st, "loft").await["default"], true, "nothing saved");
        // The default's shape, the Design step on, and a flow with only the build are fine.
        put(&st, "loft", default_json()).await.ok().unwrap();
        put(&st, "loft", json!([{ "kind": "design", "roles": [{ "role": "designer", "label": "ui" }], "on": true }, b, qa, cr])).await.ok().unwrap();
        put(&st, "loft", json!([b])).await.ok().unwrap();
        assert!(checks(&st, "loft", "").is_empty() && final_roles(&st, "loft", "").is_empty());
    }

    /// #1401: the last step takes QA, Security and the Designer too, each on every spec or only with a label.
    #[tokio::test]
    async fn the_final_review_takes_one_or_more_reviewers_with_their_labels() {
        let st = crate::tasks::tests::state();
        let steps = json!([
            { "kind": "build", "roles": [{ "role": "dev" }], "on": true },
            { "kind": "final_review", "roles": [{ "role": "code_reviewer" }, { "role": "qa" }, { "role": "security", "label": "api" }, { "role": "designer", "label": "ui" }], "on": true },
        ]);
        let v = put(&st, "loft", steps.clone()).await.ok().unwrap();
        assert_eq!(v["flow"]["steps"], steps);
        let got: Vec<_> = reviewer_roles(&st, "loft", "").into_iter().map(|r| (r.role, r.labels.len(), r.final_review, r.final_label)).collect();
        assert_eq!(got, [("code_reviewer".into(), 0, true, None), ("qa".into(), 0, true, None), ("security".into(), 0, true, Some("api".into())), ("designer".to_string(), 0, true, Some("ui".to_string()))]);
        // Without the Code reviewer too.
        put(&st, "loft", json!([{ "kind": "build", "roles": [{ "role": "dev" }] }, { "kind": "final_review", "roles": [{ "role": "qa" }] }])).await.ok().unwrap();
        assert!(!final_roles(&st, "loft", "").is_empty());
    }

    /// #1401: a Lead reads the flow its project runs, its own, its group's or the default, before it proposes one.
    #[tokio::test]
    async fn project_settings_shows_the_lead_the_flow_its_project_runs() {
        let st = crate::tasks::tests::state();
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["kiln"]);
        let read = async || crate::project_settings::mcp_call(&st, &lead, "project_settings", &json!({ "project": "kiln" })).await.unwrap().unwrap();
        let text = read().await;
        assert!(text.contains(&format!("LoftFlow of kiln (Loft's default), its steps in order: {}", serde_json::to_string(&default_flow(&st, "kiln").steps).unwrap())), "{text}");
        let _ = put_group(&st, "Kiln", qa_only()).await.ok().unwrap();
        let text = read().await;
        assert!(text.contains("LoftFlow of kiln (it follows the Kiln group's), its steps in order: "), "{text}");
        assert!(!text.contains("LoftFlow of the Kiln group"), "said once: {text}");
        let mine = json!([{ "kind": "build", "roles": [{ "role": "dev" }] }, { "kind": "final_review", "roles": [{ "role": "designer", "label": "ui" }] }]);
        put(&st, "kiln", mine).await.ok().unwrap();
        let text = read().await;
        assert!(text.contains(r#"LoftFlow of kiln (its own), its steps in order: [{"kind":"build","roles":[{"role":"dev"}],"on":true},{"kind":"final_review","roles":[{"role":"designer","label":"ui"}],"on":true}]"#), "{text}");
        assert!(text.contains("LoftFlow of the Kiln group, for its projects without their own: "), "{text}");
    }

    #[tokio::test]
    async fn a_project_name_must_stay_inside_the_projects_folder() {
        let st = crate::tasks::tests::state();
        for p in ["", "../x", "/abs"] {
            assert!(put(&st, p, default_json()).await.is_err(), "{p:?}");
        }
    }

    #[test]
    fn no_mcp_tool_writes_the_loftflow() {
        let tools = crate::mcp::tools(&crate::tasks::tests::state());
        for t in tools.as_array().unwrap() {
            let text = t.to_string().to_lowercase();
            // `propose_loftflow` waits for the user, and `project_settings` only reads it.
            assert!(["propose_loftflow", "project_settings"].iter().any(|n| t["name"] == *n) || !text.contains("loftflow"), "{}", t["name"]);
        }
    }

    fn member(st: &AppState, role: &str) -> Agent {
        let mut a = crate::tasks::tests::agent(st, role);
        st.db.update_agent(&a.id, |x| (x.role, x.project) = (role.into(), "loft".into())).unwrap();
        a = st.db.get_agent(&a.id).unwrap().unwrap();
        a
    }

    fn security_first() -> Value {
        json!([
            { "kind": "build", "roles": [{ "role": "dev" }] },
            { "kind": "check", "roles": [{ "role": "security" }] },
            { "kind": "check", "roles": [{ "role": "qa" }] },
            { "kind": "final_review", "roles": [{ "role": "code_reviewer" }] },
        ])
    }

    fn propose_as(st: &AppState, me: &Agent, title: &str, steps: Value) -> Result<String, String> {
        mcp_call(st, me, "propose_loftflow", &json!({ "title": title, "reason": "Security fails often; running it first saves QA a run.", "steps": steps })).unwrap()
    }

    /// The Needs you item of the project's waiting proposal.
    fn item(st: &AppState) -> Option<Value> {
        crate::needs_you::snapshot(st).unwrap()["items"].as_array().unwrap().iter().find(|i| i["type"] == "loftflow").cloned()
    }

    async fn decide(st: &AppState, id: &Value, decision: &str) -> Result<Value, crate::api::ApiError> {
        decide_route(State(st.clone()), Path(id.as_i64().unwrap()), Json(Decision { decision: decision.into() })).await.map(|Json(v)| v)
    }

    #[tokio::test]
    async fn only_the_lead_proposes_and_a_proposal_changes_nothing_until_approved() {
        let st = crate::tasks::tests::state();
        for role in ["dev", "qa", "security", "designer", "code_reviewer", "custom"] {
            let err = propose_as(&st, &member(&st, role), "Run Security before QA", security_first()).unwrap_err();
            assert!(err.contains("Only the project's Lead"), "{role}: {err}");
        }
        assert!(item(&st).is_none());
        let lead = member(&st, "lead");
        propose_as(&st, &lead, "Run Security before QA", security_first()).unwrap();
        assert_eq!(get(&st, "loft").await["default"], true, "nothing saved");
        assert_eq!(get(&st, "loft").await["log"], json!([]));
        let i = item(&st).unwrap();
        assert_eq!((i["title"].clone(), i["project"].clone(), i["urgency"].clone()), (json!("Run Security before QA"), json!("loft"), json!(2)));
        assert_eq!(i["reason"], "Security fails often; running it first saves QA a run.");
        assert_eq!(i["agent"]["id"], json!(lead.id));
        assert_eq!(i["loftflow"]["now"]["steps"], default_json());
        assert_eq!(i["loftflow"]["proposed"]["steps"][1]["roles"], json!([{ "role": "security" }]));
        assert_eq!(i["loftflow"]["stale"], false);
        // A client that draws only the title and reason (the iPhone, the Mac) gets a link to the web card, never a
        // one-tap Approve: what's approved is the step list.
        let actions = i["actions"].as_array().unwrap();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["kind"], "open");
        assert!(actions[0]["target"]["url"].as_str().unwrap().ends_with("/needs-you"));
        assert!(actions.iter().all(|a| a.get("method").is_none() && a.get("path").is_none()), "{actions:?}");
        // It can't be dismissed: Reject is how it goes.
        let dismissed = crate::needs_you::dismiss_item(State(st.clone()), Path(i["id"].as_str().unwrap().into())).await;
        assert!(dismissed.is_err());
    }

    #[tokio::test]
    async fn a_description_reaches_the_projects_lead_and_a_project_with_none_says_so() {
        let st = crate::tasks::tests::state();
        let draft = |text: &str| draft_route(State(st.clone()), Json(DraftBody { project: "loft".into(), group: None, text: text.into() }));
        assert_eq!(get(&st, "loft").await["lead"], Value::Null);
        let err = draft("Security only on login tickets").await.err().unwrap();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND);
        assert!(err.1.contains("no Lead"), "{}", err.1);
        let lead = member(&st, "lead");
        crate::tasks::tests::busy(&st, &lead);
        assert_eq!(get(&st, "loft").await["lead"]["id"], json!(lead.id));
        assert!(draft("  ").await.is_err(), "an empty description");
        assert!(draft(&"x".repeat(MAX_DESCRIPTION + 1)).await.is_err(), "too long");
        let Json(r) = draft(" Security only on login tickets ").await.ok().unwrap();
        assert_eq!(r["lead"]["id"], json!(lead.id));
        // The Lead's wake: the words, the flow now and the tool to answer with.
        let q = st.rt.lock().unwrap().queued.get(&lead.id).map(|q| q.join("\n---\n")).unwrap_or_default();
        assert!(q.starts_with("[LoftFlow draft for loft] The user describes how they want work on loft checked:\nSecurity only on login tickets\n"), "{q}");
        assert!(q.contains("mcp__loft__propose_loftflow") && q.contains(&serde_json::to_string(&flow(&st, "loft", "")).unwrap()), "{q}");
        // Its chat keeps what the user wrote, as the user's message.
        let m = st.db.list_messages(&lead.id, 10, None).unwrap().pop().unwrap();
        assert_eq!((m.role.as_str(), m.content.as_str(), m.meta["loftflow_draft"].clone()), ("user", "Security only on login tickets", json!("loft")));
        assert_eq!(get(&st, "loft").await["default"], true, "nothing changes until the user approves a draft");
    }

    #[tokio::test]
    async fn a_proposal_out_of_shape_or_the_same_flow_is_refused() {
        let st = crate::tasks::tests::state();
        let lead = member(&st, "lead");
        assert!(propose_as(&st, &lead, "No build", json!([{ "kind": "check", "roles": [{ "role": "qa" }] }])).is_err());
        assert!(propose_as(&st, &lead, "Same", default_json()).unwrap_err().contains("already"));
        assert!(propose_as(&st, &lead, " ", security_first()).unwrap_err().contains("`title` is required"));
        let other = mcp_call(&st, &lead, "propose_loftflow", &json!({ "project": "not-mine", "title": "t", "reason": "r", "steps": security_first() })).unwrap();
        assert!(other.unwrap_err().contains("isn't one of your projects"));
        assert!(item(&st).is_none());
    }

    #[tokio::test]
    async fn approve_applies_the_proposal_and_logs_it_with_the_lead_and_its_reason() {
        let st = crate::tasks::tests::state();
        propose_as(&st, &member(&st, "lead"), "Run Security before QA", security_first()).unwrap();
        let id = item(&st).unwrap()["loftflow"]["id"].clone();
        let v = decide(&st, &id, "approve").await.ok().unwrap();
        assert_eq!(v["flow"]["steps"][1]["roles"], json!([{ "role": "security" }]));
        assert_eq!(checks(&st, "loft", ""), vec![vec![role("security", None)], vec![role("qa", None)]]);
        let log = v["log"].as_array().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!((log[0]["by"].clone(), log[0]["note"].clone()), (json!("lead"), json!("Security fails often; running it first saves QA a run.")));
        assert_eq!(log[0]["before"]["steps"], default_json());
        assert!(item(&st).is_none(), "it left Needs you");
        assert_eq!(decide(&st, &id, "approve").await.unwrap_err().0, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn reject_discards_the_proposal() {
        let st = crate::tasks::tests::state();
        propose_as(&st, &member(&st, "lead"), "Run Security before QA", security_first()).unwrap();
        let id = item(&st).unwrap()["loftflow"]["id"].clone();
        assert_eq!(decide(&st, &id, "maybe").await.unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
        let v = decide(&st, &id, "reject").await.ok().unwrap();
        assert_eq!((v["default"].clone(), v["log"].clone()), (json!(true), json!([])));
        assert!(item(&st).is_none());
    }

    #[tokio::test]
    async fn a_flow_the_user_changed_after_the_proposal_shows_as_out_of_date_and_approve_still_replaces_it() {
        let st = crate::tasks::tests::state();
        let lead = member(&st, "lead");
        propose_as(&st, &lead, "Run QA alone", json!([{ "kind": "build", "roles": [{ "role": "dev" }] }, { "kind": "check", "roles": [{ "role": "qa" }] }])).unwrap();
        // A new proposal replaces the one waiting.
        propose_as(&st, &lead, "Run Security before QA", security_first()).unwrap();
        let items = crate::needs_you::snapshot(&st).unwrap()["items"].as_array().unwrap().iter().filter(|i| i["type"] == "loftflow").count();
        assert_eq!(items, 1);
        let mine = json!([{ "kind": "build", "roles": [{ "role": "dev" }] }, { "kind": "check", "roles": [{ "role": "qa" }, { "role": "security" }] }]);
        let mut rx = st.events.subscribe();
        put(&st, "loft", mine.clone()).await.ok().unwrap();
        let told = std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(e, crate::state::Event::NeedsYou { .. }));
        assert!(told, "an open Needs you hears that the proposal's Now changed, though its ids didn't");
        let i = item(&st).unwrap();
        assert_eq!(i["title"], "Run Security before QA");
        assert_eq!((i["loftflow"]["stale"].clone(), i["loftflow"]["now"]["steps"][1]["roles"].clone()), (json!(true), mine[1]["roles"].clone()));
        let v = decide(&st, &i["loftflow"]["id"], "approve").await.ok().unwrap();
        assert_eq!(v["flow"]["steps"], get(&st, "loft").await["flow"]["steps"]);
        assert_eq!(v["flow"]["steps"][1]["roles"], json!([{ "role": "security" }]));
        assert_eq!(v["log"][0]["before"]["steps"][1]["roles"], mine[1]["roles"], "it logs the flow it replaced");
        assert_eq!(v["log"].as_array().unwrap().len(), 2);
    }

    fn in_group(st: &AppState, name: &str, role: &str, group: &str, projects: &[&str]) -> Agent {
        let a = crate::tasks::tests::agent(st, name);
        st.db.update_agent(&a.id, |x| (x.role, x.group, x.project, x.projects) = (role.into(), group.into(), projects[0].into(), projects.iter().map(|p| p.to_string()).collect())).unwrap();
        st.db.get_agent(&a.id).unwrap().unwrap()
    }

    async fn put_group(st: &AppState, group: &str, steps: Value) -> Result<Value, crate::api::ApiError> {
        put_route(State(st.clone()), Json(json!({ "group": group, "steps": steps }))).await.map(|Json(v)| v)
    }

    async fn get_group(st: &AppState, group: &str) -> Result<Value, crate::api::ApiError> {
        get_route(State(st.clone()), Query(FlowQuery { project: String::new(), group: Some(group.into()) })).await.map(|Json(v)| v)
    }

    fn qa_only() -> Value {
        json!([{ "kind": "build", "roles": [{ "role": "dev" }] }, { "kind": "check", "roles": [{ "role": "qa" }] }])
    }

    #[tokio::test]
    async fn a_delivery_runs_its_projects_own_flow_else_its_groups_else_the_default() {
        let st = crate::tasks::tests::state();
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["api", "web"]);
        // No flow anywhere: the default.
        assert_eq!(serde_json::to_value(flow(&st, "api", "Kiln")).unwrap()["steps"], default_json());
        // The group's flow reaches every project of it that has none of its own.
        put_group(&st, "Kiln", qa_only()).await.ok().unwrap();
        assert_eq!(checks(&st, "api", "Kiln"), vec![vec![role("qa", None)]]);
        assert_eq!(checks(&st, "web", "Kiln"), vec![vec![role("qa", None)]]);
        assert!(final_roles(&st, "web", "Kiln").is_empty());
        // A project's own flow wins over its group's.
        put(&st, "web", security_first()).await.ok().unwrap();
        assert_eq!(checks(&st, "web", "Kiln"), vec![vec![role("security", None)], vec![role("qa", None)]]);
        assert_eq!(checks(&st, "api", "Kiln"), vec![vec![role("qa", None)]]);
        // Without a group (Project settings) a project reads its own flow or the default.
        assert_eq!(serde_json::to_value(flow(&st, "api", "")).unwrap()["steps"], default_json());
        // The group's pane: who follows it and who has their own.
        let v = get_group(&st, "Kiln").await.ok().unwrap();
        assert_eq!((v["follows"].clone(), v["own"].clone(), v["default"].clone()), (json!(["api"]), json!(["web"]), json!(false)));
        assert_eq!(v["roles"].as_array().unwrap().iter().find(|r| r["role"] == "dev").unwrap()["agent"]["name"], "Kiln Dev");
        assert!(v["roles"].as_array().unwrap().iter().find(|r| r["role"] == "designer").unwrap()["agent"].is_null(), "a role the group lacks");
        assert_eq!(v["lead"], Value::Null);
    }

    #[tokio::test]
    async fn in_a_project_two_groups_share_each_delivery_runs_its_own_groups_flow() {
        let st = crate::tasks::tests::state();
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["shared"]);
        in_group(&st, "Oak Dev", "dev", "Oak", &["shared"]);
        put_group(&st, "Kiln", qa_only()).await.ok().unwrap();
        put_group(&st, "Oak", security_first()).await.ok().unwrap();
        assert_eq!(checks(&st, "shared", "Kiln"), vec![vec![role("qa", None)]]);
        assert_eq!(checks(&st, "shared", "Oak"), vec![vec![role("security", None)], vec![role("qa", None)]]);
        assert!(!final_roles(&st, "shared", "Oak").is_empty() && final_roles(&st, "shared", "Kiln").is_empty());
    }

    #[tokio::test]
    async fn a_groups_flow_is_saved_and_removed_through_the_api_and_logged_on_the_group() {
        let st = crate::tasks::tests::state();
        in_group(&st, "Kiln Lead", "lead", "Kiln", &["api"]);
        assert_eq!(get_group(&st, "Nobody").await.unwrap_err().0, axum::http::StatusCode::NOT_FOUND);
        assert_eq!(get_group(&st, " ").await.unwrap_err().0, axum::http::StatusCode::BAD_REQUEST);
        let v = get_group(&st, "Kiln").await.ok().unwrap();
        assert_eq!((v["default"].clone(), v["log"].clone(), v["follows"].clone()), (json!(true), json!([]), json!(["api"])));
        assert_eq!(v["lead"]["name"], "Kiln Lead");
        // A first save of the default's own shape still gives the group a flow.
        let v = put_group(&st, "Kiln", default_json()).await.ok().unwrap();
        assert_eq!((v["default"].clone(), v["log"].as_array().unwrap().len()), (json!(false), 1));
        let v = put_group(&st, "Kiln", qa_only()).await.ok().unwrap();
        assert_eq!(v["log"].as_array().unwrap().len(), 2);
        assert_eq!(v["log"][0]["after"]["steps"][1]["roles"], json!([{ "role": "qa" }]));
        assert!(put_group(&st, "Kiln", json!([])).await.is_err(), "out of shape");
        // Logged on the group, never on a project; the project's own flow is untouched.
        assert_eq!(get(&st, "api").await["log"], json!([]));
        assert_eq!(get(&st, "api").await["default"], true);
        // Removed: logged, and its projects run the default again.
        let Json(v) = delete_route(State(st.clone()), Query(FlowQuery { project: String::new(), group: Some("Kiln".into()) })).await.ok().unwrap();
        assert_eq!(v["default"], true);
        assert_eq!((v["log"].as_array().unwrap().len(), v["log"][0]["after"].clone()), (3, Value::Null));
        assert_eq!(serde_json::to_value(flow(&st, "api", "Kiln")).unwrap()["steps"], default_json());
        // A group with a flow and no agent any more keeps it, and its pane reads.
        put_group(&st, "Gone", qa_only()).await.ok().unwrap();
        assert_eq!(get_group(&st, "Gone").await.ok().unwrap()["follows"], json!([]));
    }

    #[tokio::test]
    async fn a_proposal_for_a_project_that_follows_its_group_compares_with_the_groups_flow() {
        let st = crate::tasks::tests::state();
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["api"]);
        crate::project_settings::set(&st, "api", "ticket_reviewers", &json!(["qa"]), None).unwrap();
        put_group(&st, "Kiln", security_first()).await.ok().unwrap();
        crate::tasks::tests::busy(&st, &lead);
        // The Lead's description starts from the flow api runs: Kiln's.
        draft_route(State(st.clone()), Json(DraftBody { project: "api".into(), group: None, text: "Designer on ui".into() })).await.ok().unwrap();
        let q = st.rt.lock().unwrap().queued.get(&lead.id).map(|q| q.join("\n")).unwrap_or_default();
        assert!(q.contains(&serde_json::to_string(&flow(&st, "api", "Kiln")).unwrap()), "{q}");
        // The same flow as the group's is nothing to propose.
        let same = mcp_call(&st, &lead, "propose_loftflow", &json!({ "project": "api", "title": "t", "reason": "r", "steps": security_first() })).unwrap();
        assert!(same.unwrap_err().contains("already"));
        let qa_designer = json!([{ "kind": "build", "roles": [{ "role": "dev" }] }, { "kind": "check", "roles": [{ "role": "qa" }, { "role": "designer", "label": "ui" }] }]);
        mcp_call(&st, &lead, "propose_loftflow", &json!({ "project": "api", "title": "QA and Designer", "reason": "r", "steps": qa_designer })).unwrap().unwrap();
        // Now is Kiln's flow, so the card shows Security going.
        let kiln = serde_json::to_value(flow(&st, "api", "Kiln")).unwrap()["steps"].clone();
        let i = item(&st).unwrap();
        assert_eq!(i["loftflow"]["now"]["steps"], kiln);
        assert_eq!(i["loftflow"]["stale"], false);
        let v = decide(&st, &i["loftflow"]["id"], "approve").await.ok().unwrap();
        assert_eq!(v["log"][0]["before"]["steps"], kiln, "it logs the group's flow it replaced");
        assert_eq!(checks(&st, "api", "Kiln"), vec![vec![role("qa", None), role("designer", Some("ui"))]], "api has its own flow now");
    }

    fn propose_group(st: &AppState, me: &Agent, group: &str, steps: Value) -> Result<String, String> {
        mcp_call(st, me, "propose_loftflow", &json!({ "group": group, "title": "QA alone", "reason": "Kiln ships small changes.", "steps": steps })).unwrap()
    }

    #[tokio::test]
    async fn a_lead_proposes_its_own_groups_flow_and_never_another_groups() {
        let st = crate::tasks::tests::state();
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["api"]);
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["api", "web", "pos"]);
        in_group(&st, "Oak Lead", "lead", "Oak", &["shared"]);
        put(&st, "pos", security_first()).await.ok().unwrap();
        // Another group, a Lead with no group, a group and a project at once, and the same flow are refused.
        assert!(propose_group(&st, &lead, "Oak", qa_only()).unwrap_err().contains("Oak isn't your group"));
        let loner = member(&st, "lead");
        assert!(propose_group(&st, &loner, "Kiln", qa_only()).unwrap_err().contains("in no group"));
        let both = mcp_call(&st, &lead, "propose_loftflow", &json!({ "group": "Kiln", "project": "api", "title": "t", "reason": "r", "steps": qa_only() })).unwrap();
        assert!(both.unwrap_err().contains("not both"));
        assert!(propose_group(&st, &lead, "Kiln", default_json()).unwrap_err().contains("Kiln's LoftFlow already"));
        assert!(item(&st).is_none());
        // Its own group's: it waits in Needs you naming the group and how many projects follow it; nothing changes.
        assert!(propose_group(&st, &lead, " Kiln ", qa_only()).unwrap().contains("Kiln's LoftFlow stays"));
        assert_eq!(get_group(&st, "Kiln").await.ok().unwrap()["default"], true, "nothing saved");
        let i = item(&st).unwrap();
        assert_eq!(i["project"], Value::Null, "a group's has no project");
        assert_eq!((i["loftflow"]["group"].clone(), i["loftflow"]["projects"].clone(), i["loftflow"]["project"].clone()), (json!("Kiln"), json!(2), json!("")));
        assert_eq!(i["loftflow"]["now"]["steps"], default_json());
        assert_eq!(i["loftflow"]["stale"], false);
        assert_eq!(i["loftflow"]["roles"].as_array().unwrap().iter().find(|r| r["role"] == "dev").unwrap()["agent"]["name"], "Kiln Dev", "the group's agents");
        // The group's proposal and a project's wait side by side.
        mcp_call(&st, &lead, "propose_loftflow", &json!({ "project": "api", "title": "t", "reason": "r", "steps": security_first() })).unwrap().unwrap();
        assert_eq!(crate::needs_you::snapshot(&st).unwrap()["items"].as_array().unwrap().iter().filter(|i| i["type"] == "loftflow").count(), 2);
    }

    #[tokio::test]
    async fn approving_a_groups_proposal_changes_the_groups_flow_and_logs_it_on_the_group() {
        let st = crate::tasks::tests::state();
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["api", "web"]);
        put(&st, "web", security_first()).await.ok().unwrap();
        propose_group(&st, &lead, "Kiln", qa_only()).unwrap();
        let id = item(&st).unwrap()["loftflow"]["id"].clone();
        let v = decide(&st, &id, "approve").await.ok().unwrap();
        assert_eq!((v["group"].clone(), v["default"].clone()), (json!("Kiln"), json!(false)));
        let log = v["log"].as_array().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!((log[0]["by"].clone(), log[0]["note"].clone()), (json!("lead"), json!("Kiln ships small changes.")));
        assert_eq!(log[0]["before"]["steps"], default_json());
        // Every project that follows it runs it; one with its own flow keeps it, and no project logs a change.
        assert_eq!(checks(&st, "api", "Kiln"), vec![vec![role("qa", None)]]);
        assert_eq!(checks(&st, "web", "Kiln"), vec![vec![role("security", None)], vec![role("qa", None)]]);
        assert_eq!(get(&st, "api").await["log"], json!([]));
        assert!(item(&st).is_none(), "it left Needs you");
        // Reject drops one and changes nothing.
        propose_group(&st, &lead, "Kiln", security_first()).unwrap();
        let id = item(&st).unwrap()["loftflow"]["id"].clone();
        let v = decide(&st, &id, "reject").await.ok().unwrap();
        assert_eq!((v["group"].clone(), v["log"].as_array().unwrap().len()), (json!("Kiln"), 1));
        assert_eq!(checks(&st, "api", "Kiln"), vec![vec![role("qa", None)]]);
    }

    #[tokio::test]
    async fn the_user_changing_the_groups_flow_makes_its_proposal_out_of_date() {
        let st = crate::tasks::tests::state();
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["api"]);
        propose_group(&st, &lead, "Kiln", qa_only()).unwrap();
        let mut rx = st.events.subscribe();
        put_group(&st, "Kiln", security_first()).await.ok().unwrap();
        assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(e, crate::state::Event::NeedsYou { .. })), "an open Needs you redraws it");
        let i = item(&st).unwrap();
        assert_eq!((i["loftflow"]["stale"].clone(), i["loftflow"]["now"]["steps"][1]["roles"].clone()), (json!(true), json!([{ "role": "security" }])));
    }

    #[tokio::test]
    async fn a_proposal_for_a_project_that_follows_its_group_says_approving_gives_it_its_own_flow() {
        let st = crate::tasks::tests::state();
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["api", "pos"]);
        let project = |p: &str| mcp_call(&st, &lead, "propose_loftflow", &json!({ "project": p, "title": "t", "reason": "r", "steps": qa_only() })).unwrap().unwrap();
        // No group flow yet: api runs the default and follows nothing.
        project("api");
        assert_eq!(item(&st).unwrap()["loftflow"]["follows"], Value::Null);
        put_group(&st, "Kiln", security_first()).await.ok().unwrap();
        assert_eq!(item(&st).unwrap()["loftflow"]["follows"], "Kiln");
        // A project with its own flow follows nothing.
        put(&st, "pos", json!([{ "kind": "build", "roles": [{ "role": "dev" }] }])).await.ok().unwrap();
        st.db.delete_loftflow_proposal(item(&st).unwrap()["loftflow"]["id"].as_i64().unwrap()).unwrap();
        project("pos");
        assert_eq!(item(&st).unwrap()["loftflow"]["follows"], Value::Null);
    }

    #[tokio::test]
    async fn a_description_in_the_groups_pane_wakes_the_groups_lead() {
        let st = crate::tasks::tests::state();
        let draft = |g: &str| draft_route(State(st.clone()), Json(DraftBody { project: String::new(), group: Some(g.into()), text: "QA only".into() }));
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["api"]);
        let err = draft("Kiln").await.err().unwrap();
        assert_eq!(err.0, axum::http::StatusCode::NOT_FOUND, "no Lead yet");
        let lead = in_group(&st, "Kiln Lead", "lead", "Kiln", &["api"]);
        crate::tasks::tests::busy(&st, &lead);
        let Json(r) = draft("Kiln").await.ok().unwrap();
        assert_eq!(r["lead"]["id"], json!(lead.id));
        let q = st.rt.lock().unwrap().queued.get(&lead.id).map(|q| q.join("\n")).unwrap_or_default();
        assert!(q.starts_with("[LoftFlow draft for the group Kiln]") && q.contains("(group `Kiln`)"), "{q}");
        let m = st.db.list_messages(&lead.id, 10, None).unwrap().pop().unwrap();
        assert_eq!((m.content.as_str(), m.meta["loftflow_draft_group"].clone()), ("QA only", json!("Kiln")));
        // What it proposes back is the group's, which the tool now takes.
        propose_group(&st, &lead, "Kiln", qa_only()).unwrap();
        assert_eq!(item(&st).unwrap()["loftflow"]["group"], "Kiln");
    }

    #[tokio::test]
    async fn a_project_follows_its_groups_flow_until_it_saves_its_own_and_goes_back_to_it() {
        let st = crate::tasks::tests::state();
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["pos"]);
        // No group flow: the project reads as today.
        let v = get(&st, "pos").await;
        assert_eq!((v["own_flow"].clone(), v["group_flows"].clone(), v["flow"]["steps"].clone()), (json!(false), json!([]), default_json()));
        put_group(&st, "Kiln", qa_only()).await.ok().unwrap();
        let v = get(&st, "pos").await;
        let kiln = v["group_flows"][0]["flow"]["steps"].clone();
        assert_eq!((v["own_flow"].clone(), v["group_flows"][0]["group"].clone()), (json!(false), json!("Kiln")));
        assert_eq!(v["flow"]["steps"], kiln, "it runs Kiln's flow");
        // Change for this project only, saved unchanged: it has its own flow now, a copy of Kiln's.
        let v = put(&st, "pos", kiln.clone()).await.ok().unwrap();
        assert_eq!((v["own_flow"].clone(), v["log"].as_array().unwrap().len(), v["log"][0]["note"].clone()), (json!(true), 1, json!("Kiln")));
        put(&st, "pos", security_first()).await.ok().unwrap();
        assert_eq!(checks(&st, "pos", "Kiln"), vec![vec![role("security", None)], vec![role("qa", None)]]);
        // Use Kiln's flow: its own is removed, logged with the group it follows again.
        let Json(v) = delete_route(State(st.clone()), Query(FlowQuery { project: "pos".into(), group: None })).await.ok().unwrap();
        assert_eq!((v["own_flow"].clone(), v["flow"]["steps"].clone()), (json!(false), kiln));
        assert_eq!((v["log"][0]["after"].clone(), v["log"][0]["note"].clone(), v["log"].as_array().unwrap().len()), (Value::Null, json!("Kiln"), 3));
        assert_eq!(checks(&st, "pos", "Kiln"), vec![vec![role("qa", None)]]);
        // A project with nothing of its own to remove is unchanged.
        let Json(v) = delete_route(State(st.clone()), Query(FlowQuery { project: "pos".into(), group: None })).await.ok().unwrap();
        assert_eq!(v["log"].as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn the_first_group_save_makes_only_the_ticked_projects_follow_it() {
        let st = crate::tasks::tests::state();
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["api", "web", "pos"]);
        in_group(&st, "Oak Dev", "dev", "Oak", &["other"]);
        for p in ["api", "web", "other"] {
            put(&st, p, security_first()).await.ok().unwrap();
        }
        let v = put_route(State(st.clone()), Json(json!({ "group": "Kiln", "steps": qa_only(), "follow": ["api", "other", "nope"] }))).await.ok().unwrap().0;
        assert_eq!((v["follows"].clone(), v["own"].clone()), (json!(["api", "pos"]), json!(["web"])));
        // api follows Kiln's flow, logged in its Changes; web and Oak's project keep theirs.
        let api = get(&st, "api").await;
        assert_eq!((api["own_flow"].clone(), api["log"][0]["after"].clone(), api["log"][0]["note"].clone()), (json!(false), Value::Null, json!("Kiln")));
        assert_eq!(get(&st, "web").await["own_flow"], true);
        assert_eq!(get(&st, "other").await["own_flow"], true, "not a Kiln project");
    }

    #[tokio::test]
    async fn a_project_in_two_groups_gets_its_own_flow_from_the_group_it_copied() {
        let st = crate::tasks::tests::state();
        in_group(&st, "Ember Dev", "dev", "Ember", &["giftcard"]);
        in_group(&st, "Kiln Dev", "dev", "Kiln", &["giftcard"]);
        put_group(&st, "Ember", default_json()).await.ok().unwrap();
        put_group(&st, "Kiln", qa_only()).await.ok().unwrap();
        let kiln = get_group(&st, "Kiln").await.ok().unwrap()["flow"]["steps"].clone();
        let v = put_route(State(st.clone()), Json(json!({ "project": "giftcard", "steps": kiln, "from": "Kiln" }))).await.ok().unwrap().0;
        assert_eq!((v["log"][0]["note"].clone(), v["log"][0]["before"]["steps"].clone()), (json!("Kiln"), kiln), "logged from Kiln's, unchanged");
    }
}
