//! A project's LoftFlow (ADR 0008): the ordered steps its Deliveries run. A project the user never changed reads
//! the default made from its Ticket reviewers setting. Only the user changes it, through `PUT /api/projects/loftflow`
//! (a user endpoint, ADR 0004); no MCP tool does. Every change is logged: who, when, and the flow before and after.

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiResult, bad};
use crate::state::AppState;

/// How many log lines the endpoint returns.
const LOG_LIMIT: usize = 50;
/// The most steps a LoftFlow has.
const MAX_STEPS: usize = 12;
/// GitHub's longest label name.
const MAX_LABEL: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Before the build: the Designer's mockup for the spec's UI tickets.
    Design,
    /// The Dev builds the ticket.
    Build,
    /// Reviewers check each ticket.
    Check,
    /// The Code reviewer reviews the whole spec PR once every ticket is closed.
    FinalReview,
}

/// A role in a step, and the label a ticket needs for it to apply (none: every ticket).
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

/// `project`'s LoftFlow: the one the user saved, or the default.
pub fn flow(state: &AppState, project: &str) -> LoftFlow {
    let project = project.trim();
    state.db.loftflow(project).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| default_flow(state, project))
}

/// The roles of each check step of `project`'s flow, in order, with the label each needs.
pub fn checks(state: &AppState, project: &str) -> Vec<Vec<StepRole>> {
    flow(state, project).steps.into_iter().filter(|s| s.kind == Kind::Check && s.on).map(|s| s.roles).collect()
}

/// Whether `project`'s flow has its Design step on: UI tickets wait for the design from the spec's UI grill.
pub fn design_on(state: &AppState, project: &str) -> bool {
    flow(state, project).steps.iter().any(|s| s.kind == Kind::Design && s.on)
}

/// Whether `project`'s flow ends with the final Code Review.
pub fn has_final_review(state: &AppState, project: &str) -> bool {
    flow(state, project).steps.iter().any(|s| s.kind == Kind::FinalReview && s.on)
}

/// Checks a flow the user sent and tidies its labels (trimmed; an empty one is none). The shape is fixed: an
/// optional Design step first, the Build, the check steps, and an optional final Code Review last.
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
            Kind::FinalReview if i != f.steps.len() - 1 => return Err("The final Code Review is the last step.".into()),
            Kind::FinalReview if !only("code_reviewer", None) => return Err("The final Code Review has the Code reviewer alone.".into()),
            _ => {}
        }
        if !s.on && s.kind != Kind::Design {
            return Err("Only the Design step can be off: remove another step instead.".into());
        }
        if s.kind == Kind::Check {
            for (j, r) in s.roles.iter().enumerate() {
                if !crate::project_settings::REVIEWER_ROLES.iter().any(|(k, _)| *k == r.role) {
                    let roles = crate::project_settings::REVIEWER_ROLES.iter().map(|(k, _)| format!("`{k}`")).collect::<Vec<_>>().join(", ");
                    return Err(format!("`{}` can't check tickets: a check step takes {roles}.", r.role));
                }
                if s.roles[..j].iter().any(|o| o.role == r.role) {
                    return Err(format!("`{}` is twice in one step.", r.role));
                }
            }
        }
    }
    Ok(f)
}

fn view(state: &AppState, project: &str) -> Value {
    let log: Vec<Value> = state
        .db
        .loftflow_log(project, LOG_LIMIT)
        .unwrap_or_default()
        .into_iter()
        .map(|(at, by, before, after)| {
            let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap_or(Value::Null);
            json!({ "at": at, "by": by, "before": parse(&before), "after": parse(&after) })
        })
        .collect();
    let edited = state.db.loftflow(project).ok().flatten().is_some();
    // Every role a step can have, as the user sees it, with the team's agent in it (none: a step skips it).
    let roles: Vec<Value> = std::iter::once("dev")
        .chain(crate::project_settings::REVIEWER_ROLES.iter().map(|(k, _)| *k))
        .map(|r| {
            let agent = state.db.agent_with_role(project, r).ok().flatten().map(|a| json!({ "id": a.id, "name": a.name, "avatar": a.avatar }));
            json!({ "role": r, "label": crate::planning::role_label(r), "agent": agent })
        })
        .collect();
    json!({ "project": project, "flow": flow(state, project), "default": !edited, "log": log, "roles": roles })
}

fn project_of(raw: &str) -> Result<String, crate::api::ApiError> {
    match crate::repos::project_name(raw) {
        Ok(p) if !p.is_empty() => Ok(p),
        Ok(_) => Err(bad("project is required")),
        Err(e) => Err(bad(e)),
    }
}

#[derive(Deserialize)]
pub struct ProjectQuery {
    project: String,
}

/// `GET /api/projects/loftflow?project=`: the project's LoftFlow, whether it's still the default, and its changes.
pub async fn get_route(State(state): State<AppState>, Query(q): Query<ProjectQuery>) -> ApiResult<Value> {
    Ok(Json(view(&state, &project_of(&q.project)?)))
}

/// `PUT /api/projects/loftflow` with `{ project, steps }`: the user's whole new LoftFlow.
pub async fn put_route(State(state): State<AppState>, Json(body): Json<Value>) -> ApiResult<Value> {
    let project = project_of(body["project"].as_str().unwrap_or(""))?;
    let after: LoftFlow = serde_json::from_value(json!({ "steps": body["steps"] })).map_err(|e| bad(format!("steps aren't a LoftFlow: {e}")))?;
    let after = valid(after).map_err(bad)?;
    let before = flow(&state, &project);
    if after != before {
        let (b, a) = (serde_json::to_string(&before).unwrap(), serde_json::to_string(&after).unwrap());
        state.db.save_loftflow(&project, "user", &b, &a)?;
    }
    Ok(Json(view(&state, &project)))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn put(st: &AppState, project: &str, steps: Value) -> Result<Value, crate::api::ApiError> {
        put_route(State(st.clone()), Json(json!({ "project": project, "steps": steps }))).await.map(|Json(v)| v)
    }

    async fn get(st: &AppState, project: &str) -> Value {
        get_route(State(st.clone()), Query(ProjectQuery { project: project.into() })).await.ok().unwrap().0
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
        assert_eq!(checks(&st, "rv"), vec![vec![role("security", None), role("code_reviewer", None)]]);
        crate::project_settings::set(&st, "none", "ticket_reviewers", &json!([]), None).unwrap();
        assert!(checks(&st, "none").is_empty());
        assert!(has_final_review(&st, "none"));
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
        assert!(!has_final_review(&st, "loft"), "the final Code Review was removed");
        assert_eq!(checks(&st, "loft").len(), 2);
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
        assert_eq!(checks(&st, "loft")[0], vec![role("qa", None)]);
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
            json!([b, { "kind": "final_review", "roles": [{ "role": "qa" }] }]),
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
        assert!(checks(&st, "loft").is_empty() && !has_final_review(&st, "loft"));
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
            assert!(!text.contains("loftflow"), "{}", t["name"]);
        }
    }
}
