//! Follow-ups (spec #733): problems an agent finds during a Delivery that the ticket under work didn't cause. The
//! agent hands them to Loft with its verdict (`review_ticket`) or its submit (`submit_ticket`), and Loft creates each
//! as a Loft issue labelled `follow-up`: a kind of issue that is never built as it is, so it has no
//! `ready-for-agent`, no agent and no owner, and is never published to GitHub on its own (`mirror::auto_publish`).

use crate::db::{Delivery, DeliveryTicket, FollowUp, Task};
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

/// The Follow-ups in `args["follow_ups"]` (a list, or one sent as a JSON string, as some clients do), each checked:
/// an error names every field missing, ending with `after`, what the caller says was (not) done. None given is an
/// empty list.
pub fn handed_in(args: &Value, after: &str) -> Result<Vec<Handed>, String> {
    let v = match &args["follow_ups"] {
        Value::Null => return Ok(vec![]),
        Value::String(s) if s.trim().is_empty() => return Ok(vec![]),
        Value::String(s) => serde_json::from_str(s).map_err(|_| format!("follow_ups must be a list of Follow-ups, each with `title`, `severity`, `problem`, `how_to_see` and `fix`. {after}"))?,
        v => v.clone(),
    };
    let list = v.as_array().ok_or_else(|| format!("follow_ups must be a list of Follow-ups, each with `title`, `severity`, `problem`, `how_to_see` and `fix`. {after}"))?;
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

/// The Loft issues for Follow-ups `handed` by `by` (in `role`) on ticket `t` of `d` (None: the whole spec PR, in the
/// final review), not saved yet: their ids are known, so the verdict can link them before it's posted.
pub fn issues(d: &Delivery, t: Option<&DeliveryTicket>, by: &crate::db::Agent, role: &str, handed: &[Handed]) -> Vec<Task> {
    let ts = crate::db::now();
    let found = found_line(d, t, by, role);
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
            }),
            ..Default::default()
        })
        .collect()
}

/// `Found by Tester (QA) on ticket #7 "Title", in the Delivery of spec #3.`
fn found_line(d: &Delivery, t: Option<&DeliveryTicket>, by: &crate::db::Agent, role: &str) -> String {
    let on = match t {
        Some(t) if d.local => format!("ticket \"{}\"", t.title),
        Some(t) => format!("ticket {} \"{}\"", crate::delivery::tag(d, t), t.title),
        None if d.local => format!("the final review of the {} `{}`", crate::delivery::branch_name(d), d.branch),
        None => format!("the final review of {} #{}", if d.standalone { "PR" } else { "spec PR" }, d.pr.unwrap_or_default()),
    };
    format!("Found by {} ({}) on {on}, in the Delivery of {}.", by.name, crate::planning::role_label(role), crate::delivery::subject(d))
}

/// Saves Follow-up issues made by [`issues`]: each in the Inbox, with no agent and no owner, and never published.
pub fn save(state: &AppState, made: &[Task]) {
    for t in made {
        if let Err(e) = state.db.save_task(t) {
            tracing::warn!("follow-up \"{}\": couldn't save it: {e}", t.title);
            continue;
        }
        crate::tasks::emit(state, t);
        let fu = t.follow_up.as_ref().expect("made by issues()");
        crate::tasks::log_status(state, t, &t.created_by, &format!("Follow-up handed in by {} ({}), severity {}", fu.found_by_name, crate::planning::role_label(&fu.role), fu.severity));
    }
}

/// The list of Follow-ups `made` for a verdict's or submit's comment: a heading, then one line each with its severity
/// and its link in Loft (a path for a note in Loft, `local`; Loft's address on the tailnet for GitHub). Empty with none.
pub fn listed(state: &AppState, made: &[Task], local: bool) -> String {
    if made.is_empty() {
        return String::new();
    }
    let web = if local { Some(String::new()) } else { crate::tailnet::web_url(state.cfg.port) };
    let lines: Vec<String> = made
        .iter()
        .map(|t| {
            let sev = t.follow_up.as_ref().map_or("low", |f| f.severity.as_str());
            match &web {
                Some(web) => format!("- **{sev}** [{}]({web}/issues/{})", t.title, t.id),
                None => format!("- **{sev}** {} (Loft issue `{}`)", t.title, t.id),
            }
        })
        .collect();
    format!("**Follow-ups** handed in ({}), each a Loft issue:\n{}", made.len(), lines.join("\n"))
}

/// What the tool's answer adds about the Follow-ups `made`: empty with none.
pub fn answer(made: &[Task]) -> String {
    match made.len() {
        0 => String::new(),
        1 => format!(" Loft created the Follow-up \"{}\" (Loft issue {}): it holds nothing up.", made[0].title, made[0].id),
        n => format!(" Loft created {n} Follow-ups ({}): they hold nothing up.", made.iter().map(|t| format!("\"{}\" ({})", t.title, t.id)).collect::<Vec<_>>().join(", ")),
    }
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
