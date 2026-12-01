//! The end of a UI grill: `attach_design` writes the UI section, in text, on the spec and its UI tickets, and keeps
//! the spec mockups in a folder per spec in Loft's storage: never in the repo, and outside the workspaces and the
//! uploads (docs/adr/0005-workspaces-outside-the-checkout.md). The Delivery records it, so the Dev's and the
//! reviewers' briefs name the mockups.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::db::{Agent, Delivery, Design};
use crate::grill::{GrillSpec, GrillTicket};
use crate::state::AppState;

/// The heading of the UI section.
const HEADING: &str = "## UI";
/// Next to the workspaces folder, in Loft's storage: a folder per spec.
const FOLDER: &str = "spec-mockups";
const MAX_MOCKUPS: usize = 30;

pub fn mcp_tools() -> Vec<Value> {
    vec![json!({
        "name": "attach_design",
        "description": "At the end of a UI grill, before `grill_end`: write the UI section (`## UI`, in text) on the grill's spec and on each of its UI tickets, and hand Loft the final mockups. Loft writes or replaces the section on GitHub (or on the Loft issues of a plan kept in Loft), so calling it again replaces it and never doubles it. It copies the mockups into the spec mockups folder in its own storage, outside the repo, and the Dev and the reviewers get their paths in their briefs. A body must stay within the 20000 characters a Loft issue keeps.",
        "inputSchema": { "type": "object", "properties": {
            "spec": { "type": "string", "description": "The spec's UI section in Markdown, without the `## UI` heading: per screen, its flow, states (empty, loading, error, full), copy, the components to reuse and the names of its mockups. Use `###` for subheadings, never `##`." },
            "tickets": { "type": "array", "description": "The UI section of every UI ticket of the spec.", "items": { "type": "object", "properties": {
                "ticket": { "type": ["integer", "string"], "description": "The ticket: its GitHub issue number, or its Loft issue id in a plan kept in Loft." },
                "section": { "type": "string", "description": "The ticket's UI section, like the spec's, for its own screens only." }
            }, "required": ["ticket", "section"] } },
            "mockups": { "type": "array", "items": { "type": "string" }, "description": "The local paths of the final mockups (PNG, JPEG, GIF or WebP, at most 3.75 MB each), named as the sections name them (`home-empty.png`). They replace the ones attached before; leave it out to keep those." }
        }, "required": ["spec", "tickets"] }
    })]
}

/// Handles `attach_design`. None for any other tool.
pub async fn mcp_call(state: &AppState, me: &Agent, name: &str, args: &Value) -> Option<Result<String, String>> {
    (name == "attach_design").then_some(())?;
    Some(attach(state, me, args).await)
}

/// The spec mockups folder of spec #spec on `repo` (`loft:<project>` for a plan kept in Loft): beside the workspaces,
/// in Loft's storage. Named after the spec, with a hash of it so two names that read alike never share one.
pub fn mockups_dir(state: &AppState, repo: &str, spec: i64) -> PathBuf {
    use sha2::{Digest, Sha256};
    let storage = &state.cfg.storage_dir;
    let name: String = repo.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let hash: String = Sha256::digest(format!("{repo}#{spec}")).iter().take(4).map(|b| format!("{b:02x}")).collect();
    storage.parent().unwrap_or(storage).join(FOLDER).join(format!("{name}-{spec}-{hash}"))
}

/// The line of a ticket's brief that names the spec mockups, for a UI ticket of a Delivery whose UI grill attached its design.
pub fn brief_line(d: &Delivery, n: i64, what: &str) -> Option<String> {
    let design = d.design.as_ref().filter(|g| g.tickets.contains(&n))?;
    let mockups = if design.mockups.is_empty() {
        String::new()
    } else {
        format!(" and the spec mockups it names, in `{}`: {}", design.dir, design.mockups.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", "))
    };
    Some(format!("This is a UI ticket whose screens the UI grill decided: {what} the ticket's `## UI` section{mockups}."))
}

/// An issue the design goes on.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    Github { repo: String, number: i64 },
    Loft { id: String },
}

impl Target {
    fn shown(&self) -> String {
        match self {
            Target::Github { number, .. } => format!("#{number}"),
            Target::Loft { id } => format!("Loft issue {id}"),
        }
    }
}

/// Where a ticket of `spec` is: a GitHub issue (maybe of another repo, by its URL) or, in a plan kept in Loft, its Loft issue.
fn ticket_target(spec: &GrillSpec, t: &GrillTicket) -> Option<Target> {
    if spec.repo.is_empty() {
        return t.url.strip_prefix("/issues/").filter(|id| !id.is_empty()).map(|id| Target::Loft { id: id.into() });
    }
    let path = t.url.strip_prefix("https://github.com/")?;
    let mut parts = path.splitn(4, '/');
    let (owner, repo, issues, n) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    (issues == "issues").then_some(())?;
    Some(Target::Github { repo: format!("{owner}/{repo}"), number: n.parse().ok()? })
}

/// Whether `given` (a number, `#42`, a Loft issue id) names ticket `t`.
fn names(given: &Value, t: &GrillTicket, target: &Target) -> bool {
    let n = given.as_i64().or_else(|| given.as_str().and_then(|s| s.trim().trim_start_matches('#').parse().ok()));
    match target {
        Target::Loft { id } => given.as_str().is_some_and(|s| s.trim() == id) || n == Some(t.number),
        Target::Github { .. } => n == Some(t.number),
    }
}

/// The UI section the agent wrote, without a `## UI` heading of its own. Refused when empty or when it has a `##`
/// heading, which would end the section early and leave its rest behind the next time it's replaced.
fn section_text(v: &Value, what: &str) -> Result<String, String> {
    let text = v.as_str().unwrap_or("").trim();
    let text = text.strip_prefix(HEADING).filter(|r| r.starts_with('\n') || r.is_empty()).unwrap_or(text).trim();
    if text.is_empty() {
        return Err(format!("{what}'s UI section is empty: write its screens' flow, states, copy and components."));
    }
    if text.lines().any(|l| l.trim_start().starts_with("## ")) {
        return Err(format!("{what}'s UI section has a `##` heading: use `###` inside it, since `##` would end the section. Nothing was written."));
    }
    Ok(text.to_string())
}

/// `body` with this UI section in place of the one it had, or else before its "## Branch" section, or at its end.
pub(crate) fn with_section(body: &str, text: &str) -> String {
    let section = format!("{HEADING}\n\n{text}");
    // The part before the first `##` heading, then one block per section.
    let mut blocks: Vec<Vec<&str>> = vec![vec![]];
    for line in body.lines() {
        if line.starts_with("## ") {
            blocks.push(vec![]);
        }
        blocks.last_mut().unwrap().push(line);
    }
    let blocks: Vec<String> = blocks.into_iter().map(|b| b.join("\n").trim().to_string()).collect();
    let is = |b: &String, h: &str| b.lines().next().is_some_and(|l| l.trim_end() == h);
    let mut out: Vec<String> = vec![];
    let mut placed = false;
    for b in blocks.iter().filter(|b| !b.is_empty()) {
        if is(b, HEADING) {
            if !placed {
                out.push(section.clone());
                placed = true;
            }
            continue;
        }
        if !placed && is(b, "## Branch") {
            out.push(section.clone());
            placed = true;
        }
        out.push(b.clone());
    }
    if !placed {
        out.push(section);
    }
    out.join("\n\n")
}

/// A mockup's name in the folder: the file's own name, with the extension its bytes call for.
fn mockup_name(path: &str, ext: &str) -> String {
    let file = std::path::Path::new(path.trim()).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem: String = file.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    let stem = stem.trim_matches(['.', '-']);
    format!("{}.{ext}", if stem.is_empty() { "mockup" } else { stem })
}

/// The newest UI grill of `me` that wasn't replaced by another: running, or ended (a second call after `grill_end`).
fn ui_grill(state: &AppState, me: &Agent) -> Option<GrillSpec> {
    state.db.list_grills(&me.id).ok()?.into_iter().find(|s| s.is_ui() && s.end_reason.as_deref() != Some("superseded"))?.spec
}

async fn body_of(state: &AppState, t: &Target) -> Result<String, String> {
    match t {
        Target::Github { repo, number } => {
            let i = crate::github::get(state, &format!("/repos/{repo}/issues/{number}")).await.map_err(|e| format!("Couldn't read #{number} on {repo}: {e}. Nothing was written."))?;
            Ok(i["body"].as_str().unwrap_or("").to_string())
        }
        Target::Loft { id } => state.db.get_task(id).ok().flatten().map(|t| t.description).ok_or_else(|| format!("Loft issue {id} is gone. Nothing was written.")),
    }
}

async fn write(state: &AppState, t: &Target, body: &str) -> Result<(), String> {
    match t {
        Target::Github { repo, number } => crate::mirror::write_body(state, repo, *number, body).await.map_err(|e| e.to_string()),
        Target::Loft { id } => {
            let mut task = state.db.get_task(id).ok().flatten().ok_or("it's gone")?;
            task.description = body.to_string();
            task.updated_at = crate::db::now();
            state.db.save_task(&task).map_err(|e| e.to_string())?;
            crate::tasks::emit(state, &task);
            Ok(())
        }
    }
}

/// Replaces the folder's mockups with these, as `(name, bytes)`.
fn keep_mockups(dir: &std::path::Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| format!("couldn't clear {}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).map_err(|e| format!("couldn't write {name}: {e}"))?;
    }
    Ok(())
}

async fn attach(state: &AppState, me: &Agent, args: &Value) -> Result<String, String> {
    let spec = ui_grill(state, me).ok_or("`attach_design` ends a UI grill, and you have none: the user starts one from the Lead's end-of-planning card.")?;
    let spec_target = if spec.repo.is_empty() { Target::Loft { id: spec.id.clone() } } else { Target::Github { repo: spec.repo.clone(), number: spec.number } };
    let spec_shown = if spec.repo.is_empty() { format!("the spec “{}”", spec.title) } else { format!("spec #{}", spec.number) };
    let d = if spec.repo.is_empty() { crate::delivery::local_of_issue(state, &spec.id) } else { state.db.get_delivery(&spec.repo, spec.number).ok().flatten() };
    let d = d.ok_or_else(|| format!("{spec_shown} has no Delivery, so there is nowhere to attach its design."))?;
    if matches!(d.state.as_str(), "settled" | "merged") {
        return Err(format!("{spec_shown} has ended: its design can't be attached any more."));
    }

    // Every UI ticket gets its section, and only UI tickets do.
    let mut sections: Vec<(Target, String, String)> = vec![(spec_target, section_text(&args["spec"], "The spec")?, spec_shown.clone())];
    let given = args["tickets"].as_array().cloned().unwrap_or_default();
    let mut tickets: Vec<i64> = vec![];
    for t in &spec.tickets {
        let target = ticket_target(&spec, t).ok_or_else(|| format!("Loft can't tell where the UI ticket “{}” is ({}).", t.title, t.url))?;
        let what = if spec.repo.is_empty() { format!("“{}”", t.title) } else { format!("#{}", t.number) };
        let mine: Vec<&Value> = given.iter().filter(|g| names(&g["ticket"], t, &target)).collect();
        match mine.as_slice() {
            [] => return Err(format!("{what} is a UI ticket of {spec_shown} and has no UI section: give one for every UI ticket. Nothing was written.")),
            [g] => sections.push((target.clone(), section_text(&g["section"], &what)?, what)),
            _ => return Err(format!("{what} has more than one UI section: give one. Nothing was written.")),
        }
        let n = match &target {
            Target::Loft { id } => d.tickets.iter().find(|x| &x.id == id).map(|x| x.number),
            Target::Github { .. } => Some(t.number),
        };
        tickets.extend(n);
    }
    let known = |g: &&Value| spec.tickets.iter().any(|t| ticket_target(&spec, t).is_some_and(|target| names(&g["ticket"], t, &target)));
    if let Some(g) = given.iter().find(|g| !known(g)) {
        let ui: Vec<String> = spec.tickets.iter().map(|t| if spec.repo.is_empty() { format!("“{}”", t.title) } else { format!("#{}", t.number) }).collect();
        return Err(format!("{} isn't a UI ticket of {spec_shown} (they are {}). Nothing was written.", g["ticket"], if ui.is_empty() { "none".into() } else { ui.join(", ") }));
    }

    // The mockups, read and checked before anything is written.
    let mockups = match args["mockups"].as_array() {
        None => None,
        Some(paths) if paths.len() > MAX_MOCKUPS => return Err(format!("At most {MAX_MOCKUPS} mockups: keep the final ones. Nothing was written.")),
        Some(paths) => {
            let mut files: Vec<(String, Vec<u8>)> = vec![];
            for p in paths {
                let p = p.as_str().unwrap_or("");
                let (bytes, ext) = crate::uploads::read_image(state, &me.id, p).map_err(|e| format!("Mockup {e}. Nothing was written."))?;
                let name = mockup_name(p, ext);
                if files.iter().any(|(n, _)| *n == name) {
                    return Err(format!("Two mockups are named `{name}`: give each its own name. Nothing was written."));
                }
                files.push((name, bytes));
            }
            Some(files)
        }
    };

    // Each body with its section, all within what a Loft issue keeps, before any is written.
    let mut bodies = vec![];
    for (target, text, what) in sections {
        let body = with_section(&body_of(state, &target).await?, &text);
        let n = body.chars().count();
        if n > crate::mirror::MAX_BODY {
            return Err(format!("{what} would be {n} characters with its UI section, over the {} a Loft issue keeps: shorten the section. Nothing was written.", crate::mirror::MAX_BODY));
        }
        bodies.push((target, body, what));
    }

    let dir = mockups_dir(state, &d.repo, d.spec);
    let kept_names: Vec<String> = match &mockups {
        Some(files) => {
            keep_mockups(&dir, files).map_err(|e| format!("The mockups weren't kept: {e}. Nothing else was written."))?;
            files.iter().map(|(n, _)| n.clone()).collect()
        }
        None => d.design.as_ref().map(|g| g.mockups.clone()).unwrap_or_default(),
    };
    let mut written: Vec<String> = vec![];
    for (target, body, what) in &bodies {
        if let Err(e) = write(state, target, body).await {
            let done = if written.is_empty() { String::new() } else { format!(" ({} got it)", written.join(", ")) };
            return Err(format!("Couldn't write {}'s UI section: {e}{done}. Call attach_design again: it replaces the sections, so none is doubled.", target.shown()));
        }
        written.push(what.clone());
    }
    let design = Design { dir: dir.display().to_string(), mockups: kept_names.clone(), tickets, by: me.id.clone(), attached_at: crate::db::now() };
    crate::delivery::update(state, &d.repo, d.spec, |d| d.design = Some(design)).ok_or("The Delivery record couldn't be saved.")?;
    let kept = if kept_names.is_empty() { "No mockups are attached.".to_string() } else { format!("{} mockup(s) are in `{}`: {}.", kept_names.len(), dir.display(), kept_names.join(", ")) };
    Ok(format!(
        "Attached the design: the `## UI` section is on {}. {kept} The Dev and the reviewers get them in their briefs. Now finish the grill with `mcp__loft__grill_end`.",
        written.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_is_replaced_in_place_or_goes_before_the_branch_or_at_the_end() {
        let body = "## What to build\n\nA screen.\n\n## Acceptance criteria\n\n- [ ] works\n\n## Branch\n\nCommit on `spec/1-x`.";
        let once = with_section(body, "### Home\n\nEmpty: “Nothing yet”.");
        assert_eq!(once, "## What to build\n\nA screen.\n\n## Acceptance criteria\n\n- [ ] works\n\n## UI\n\n### Home\n\nEmpty: “Nothing yet”.\n\n## Branch\n\nCommit on `spec/1-x`.");
        let twice = with_section(&once, "### Home\n\nEmpty: “No items”.");
        assert_eq!(twice, once.replace("Nothing yet", "No items"), "replaced, never doubled");
        assert_eq!(with_section("Intro.\n\n## Problem\n\nIt hurts.\n", "Two screens."), "Intro.\n\n## Problem\n\nIt hurts.\n\n## UI\n\nTwo screens.");
        assert_eq!(with_section("", "Two screens."), "## UI\n\nTwo screens.");
    }

    #[test]
    fn sections_with_a_level_two_heading_or_nothing_are_refused() {
        assert_eq!(section_text(&json!("## UI\n\n### Home\nFull."), "The spec").unwrap(), "### Home\nFull.");
        assert!(section_text(&json!("### Home\n\n## States"), "The spec").unwrap_err().contains("`##` heading"));
        assert!(section_text(&json!("  "), "#42").unwrap_err().starts_with("#42's UI section is empty"));
    }

    #[test]
    fn mockups_keep_their_names_with_the_extension_of_their_bytes() {
        assert_eq!(mockup_name("/tmp/x/home-empty.png", "png"), "home-empty.png");
        assert_eq!(mockup_name("shots/Home Full.jpeg", "jpg"), "Home-Full.jpg");
        assert_eq!(mockup_name("../..", "png"), "mockup.png");
    }
}
