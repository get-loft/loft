//! The Component registry: what an agent can place in its reply with the `show` tool, and the Components only Loft places.
//! Each entry's schema checks the agent's data and goes into the tool's description as is.
use serde_json::{Value, json};

pub struct Component {
    pub name: &'static str,
    /// Its name in words, for people: "Table", "Question buttons".
    pub title: &'static str,
    pub purpose: &'static str,
    /// The data it takes, as a JSON Schema (the subset `check_schema` reads); null for Loft's own Components.
    pub schema: Value,
    pub example: Value,
    /// Whether agents may `show` it; Loft's own Components are placed by Loft only.
    pub agents: bool,
    /// What the schema can't say about the data.
    pub check: fn(&Value) -> Result<(), String>,
    /// Its plain-text version, which the iPhone and Mac show and the message text carries.
    pub text: fn(&Value) -> String,
}

/// A Component an agent placed: what the message's meta keeps in its `components` list.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct Placed {
    pub name: String,
    pub data: Value,
    pub text: String,
}

fn fine(_: &Value) -> Result<(), String> {
    Ok(())
}

fn no_text(_: &Value) -> String {
    String::new()
}

fn lofts(name: &'static str, title: &'static str, purpose: &'static str) -> Component {
    Component { name, title, purpose, schema: Value::Null, example: Value::Null, agents: false, check: fine, text: no_text }
}

pub fn all() -> Vec<Component> {
    vec![
        Component {
            name: "table",
            title: "Table",
            purpose: "Rows and columns of facts: results, comparisons, lists with numbers.",
            schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "maxLength": 200, "description": "A line above the table." },
                    "columns": { "type": "array", "minItems": 1, "maxItems": 30, "items": { "type": "string", "maxLength": 200 }, "description": "The column headers, left to right." },
                    "rows": {
                        "type": "array", "maxItems": 1000,
                        "items": { "type": "array", "items": { "type": ["string", "number"], "maxLength": 2000 } },
                        "description": "Each row's cells, one per column. A column whose cells are all numbers (412, 1.9%, -0.4) is right-aligned."
                    }
                },
                "required": ["columns", "rows"],
                "additionalProperties": false
            }),
            example: json!({
                "title": "Errors by step, last 7 days",
                "columns": ["Page", "Step", "Sessions", "Error rate"],
                "rows": [["checkout", "Pay button", 412, "1.9%"], ["cart", "Coupon field", 388, "3.1%"]]
            }),
            agents: true,
            check: check_table,
            text: table_text,
        },
        Component {
            name: "checklist",
            title: "Checklist",
            purpose: "Items that are done or not: a plan's steps, acceptance criteria, what is left.",
            schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "maxLength": 200, "description": "A line above the list." },
                    "items": {
                        "type": "array", "minItems": 1, "maxItems": 200,
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string", "maxLength": 500, "description": "The item's text." },
                                "done": { "type": "boolean", "description": "Whether it is done." }
                            },
                            "required": ["text", "done"],
                            "additionalProperties": false
                        },
                        "description": "Each item's text, and whether it is done."
                    }
                },
                "required": ["items"],
                "additionalProperties": false
            }),
            example: json!({
                "title": "Refund work",
                "items": [
                    { "text": "Webhook retries on a 5xx", "done": true },
                    { "text": "Refund amount is checked against the order", "done": true },
                    { "text": "Tests for partial refunds", "done": true },
                    { "text": "Email the customer when a refund lands", "done": false },
                    { "text": "Docs: the refund states", "done": false }
                ]
            }),
            agents: true,
            check: check_checklist,
            text: checklist_text,
        },
        Component {
            name: "image",
            title: "Image",
            purpose: "A picture with a caption: a screenshot, a chart, a photo.",
            schema: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "maxLength": 2000, "description": "An https:// link to the image. Give this or path." },
                    "path": { "type": "string", "maxLength": 1000, "description": "A PNG, JPEG, GIF or WebP file in your workspace (up to 3.75 MB), relative to it. Give this or url." },
                    "caption": { "type": "string", "maxLength": 300, "description": "What it shows: the caption under it and its alt text." }
                },
                "required": ["caption"],
                "additionalProperties": false
            }),
            example: json!({ "path": "scratch/checkout-after.png", "caption": "Checkout after the fix: the Pay button stays in view" }),
            agents: true,
            check: check_image,
            text: image_text,
        },
        Component {
            name: "code",
            title: "Code",
            purpose: "Highlighted code with its file name and a Copy button.",
            schema: json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "maxLength": 200000, "description": "The code, as is." },
                    "language": { "type": "string", "maxLength": 40, "description": "Its language, as people write it: TypeScript, rust, bash. It labels the block and picks the highlighting." },
                    "file": { "type": "string", "maxLength": 300, "description": "The file it comes from, like src/lib/retry.ts." }
                },
                "required": ["code", "language"],
                "additionalProperties": false
            }),
            example: json!({
                "file": "src/lib/retry.ts",
                "language": "TypeScript",
                "code": "// Retry a request with a growing delay.\nexport async function retry<T>(run: () => Promise<T>, tries = 3) {\n  for (let i = 0; i < tries; i++) {\n    try {\n      return await run();\n    } catch (err) {\n      if (i === tries - 1) throw err;\n      await sleep(250 * 2 ** i);\n    }\n  }\n  throw new Error(\"unreachable\");\n}"
            }),
            agents: true,
            check: check_code,
            text: code_text,
        },
        Component {
            name: "html",
            title: "HTML",
            purpose: "The agent's own HTML, styles and scripts, in a sealed frame that can't reach Loft.",
            schema: json!({
                "type": "object",
                "properties": {
                    "html": { "type": "string", "maxLength": crate::uploads::MAX_HTML_CHARS, "description": "The page to draw. Loft's design tokens are there as CSS variables (--color-fg, --color-accent, --font-sans…); the frame can load from the web but can't reach Loft. Size by content, not with vh units: the frame grows to fit what it draws." },
                    "title": { "type": "string", "maxLength": 200, "description": "The line above the frame." },
                    "text": { "type": "string", "maxLength": 4000, "description": "A short text version, shown where the frame can't be drawn." }
                },
                "required": ["html", "text"],
                "additionalProperties": false
            }),
            example: json!({
                "title": "Deploys this week",
                "html": HTML_EXAMPLE,
                "text": "Deploys this week on kiln/shop: 23, with 1 rollback. Thursday had the most (6)."
            }),
            agents: true,
            check: check_html,
            text: html_text,
        },
        Component {
            name: "pull_requests",
            title: "Pull requests",
            purpose: "Pull requests in the order given, each with its status and Merge.",
            schema: json!({
                "type": "object",
                "properties": {
                    "pull_requests": {
                        "type": "array", "minItems": 1, "maxItems": 30,
                        "items": { "type": "string", "maxLength": 300 },
                        "description": "Their GitHub links (https://github.com/owner/repo/pull/N), in the order to show them."
                    }
                },
                "required": ["pull_requests"],
                "additionalProperties": false
            }),
            example: json!({ "pull_requests": ["https://github.com/kiln/shop/pull/41", "https://github.com/kiln/shop/pull/42", "https://github.com/kiln/shop/pull/43"] }),
            agents: true,
            check: check_prs,
            text: prs_text,
        },
        Component {
            name: "issue",
            title: "Issue",
            purpose: "One issue with its status; a click opens it.",
            schema: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "maxLength": 300, "description": "Its Loft link (/issues/<id>, the `link` the issue tools give) or its GitHub link." }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
            example: json!({ "url": "https://github.com/kiln/shop/issues/128" }),
            agents: true,
            check: check_issue,
            text: issue_text,
        },
        Component {
            name: "quote",
            title: "Quote",
            purpose: "Words someone said or wrote, and who.",
            schema: json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "maxLength": 5000, "description": "The words." },
                    "by": { "type": "string", "maxLength": 100, "description": "Who said them." },
                    "where": { "type": "string", "maxLength": 200, "description": "Where they said them: \"in #128\"." },
                    "link": { "type": "string", "maxLength": 500, "description": "A link for where: an https link or a Loft path (/issues/<id>)." }
                },
                "required": ["text", "by"],
                "additionalProperties": false
            }),
            example: json!({ "text": "Retry three times with a growing delay, then mark the refund as stuck and tell me.", "by": "Kiln Lead", "where": "in #128" }),
            agents: true,
            check: check_quote,
            text: quote_text,
        },
        lofts("permission", "Permission", "Asks you to allow a tool call, with Allow and Deny."),
        lofts("question", "Question buttons", "The answers under a question an agent asks you."),
        lofts("plan", "Plan", "A plan an agent proposes, for you to approve."),
        lofts("grill_round", "Grill round", "A round of questions in a grill, with mockups to compare and your answers under each question once sent."),
        lofts("end_of_planning", "End of planning", "The card that closes planning and starts a Delivery."),
    ]
}

fn check_table(d: &Value) -> Result<(), String> {
    let n = d["columns"].as_array().map_or(0, Vec::len);
    for (i, row) in d["rows"].as_array().into_iter().flatten().enumerate() {
        let cells = row.as_array().map_or(0, Vec::len);
        if cells != n {
            let word = |k: usize| if k == 1 { "cell" } else { "cells" };
            return Err(format!("data.rows[{i}] has {cells} {}, but needs {n} {}, one per column", word(cells), word(n)));
        }
    }
    Ok(())
}

/// The `html` example: a bar chart drawn with plain HTML and Loft's tokens.
const HTML_EXAMPLE: &str = concat!(
    "<div style=\"padding:20px\">",
    "<div style=\"font-size:16px;font-weight:500\">Deploys this week</div>",
    "<div style=\"color:var(--color-fg-2);font-size:12.5px;margin-top:4px\">kiln/shop · 23 deploys, 1 rollback</div>",
    "<div style=\"display:flex;gap:8px;align-items:flex-end;height:120px;margin-top:24px;border-bottom:1px solid var(--color-line-strong)\">",
    "<div style=\"flex:1;height:50%;background:var(--color-seq-2);border-radius:4px 4px 0 0\"></div>",
    "<div style=\"flex:1;height:83%;background:var(--color-seq-2);border-radius:4px 4px 0 0\"></div>",
    "<div style=\"flex:1;height:33%;background:var(--color-seq-2);border-radius:4px 4px 0 0\"></div>",
    "<div style=\"flex:1;height:100%;background:var(--color-accent);border-radius:4px 4px 0 0\"></div>",
    "<div style=\"flex:1;height:67%;background:var(--color-seq-2);border-radius:4px 4px 0 0\"></div>",
    "<div style=\"flex:1;height:17%;background:var(--color-seq-2);border-radius:4px 4px 0 0\"></div>",
    "<div style=\"flex:1;height:33%;background:var(--color-seq-2);border-radius:4px 4px 0 0\"></div>",
    "</div>",
    "<div style=\"display:flex;gap:8px;margin-top:8px;font:11px var(--font-mono);color:var(--color-fg-3);text-align:center\">",
    "<span style=\"flex:1\">Mon</span><span style=\"flex:1\">Tue</span><span style=\"flex:1\">Wed</span><span style=\"flex:1\">Thu</span>",
    "<span style=\"flex:1\">Fri</span><span style=\"flex:1\">Sat</span><span style=\"flex:1\">Sun</span>",
    "</div></div>"
);

fn check_html(d: &Value) -> Result<(), String> {
    for k in ["html", "text"] {
        if d[k].as_str().is_some_and(|t| t.trim().is_empty()) {
            return Err(format!("data.{k} is empty"));
        }
    }
    Ok(())
}

/// The text the agent gave, under its title.
fn html_text(d: &Value) -> String {
    let text = d["text"].as_str().unwrap_or("").trim();
    match d["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => format!("**{t}**\n\n{text}"),
        None => text.to_string(),
    }
}

fn check_checklist(d: &Value) -> Result<(), String> {
    match d["items"].as_array().into_iter().flatten().position(|i| i["text"].as_str().is_some_and(|t| t.trim().is_empty())) {
        Some(i) => Err(format!("data.items[{i}].text is empty")),
        None => Ok(()),
    }
}

/// A Markdown task list under the title and the count: "**Refund work**: 3 of 5 done", then "- [x] …".
fn checklist_text(d: &Value) -> String {
    let items = d["items"].as_array().cloned().unwrap_or_default();
    let done = items.iter().filter(|i| i["done"] == true).count();
    let count = format!("{done} of {} done", items.len());
    let head = match d["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => format!("**{t}**: {count}"),
        None => count,
    };
    let list: Vec<String> = items
        .iter()
        .map(|i| format!("- [{}] {}", if i["done"] == true { "x" } else { " " }, i["text"].as_str().unwrap_or("").trim().replace('\n', " ")))
        .collect();
    format!("{head}\n\n{}", list.join("\n"))
}

fn check_image(d: &Value) -> Result<(), String> {
    let given = |k: &str| d[k].as_str().is_some_and(|v| !v.trim().is_empty());
    if d["caption"].as_str().is_none_or(|c| c.trim().is_empty()) {
        return Err("data.caption is empty".into());
    }
    match (given("url"), given("path")) {
        (true, true) => Err("give data.url or data.path, not both".into()),
        (false, false) => Err("data.url or data.path is missing".into()),
        (true, _) if !d["url"].as_str().unwrap().trim().starts_with("https://") => Err("data.url must start with https://".into()),
        _ => Ok(()),
    }
}

/// The caption, then the link (or the workspace path).
fn image_text(d: &Value) -> String {
    let link = d["url"].as_str().or(d["path"].as_str()).unwrap_or("").trim();
    format!("{}: {link}", d["caption"].as_str().unwrap_or("").trim())
}

/// What an agent's `show` needs from its workspace before it is placed: an image `path` must be an image file in it.
pub fn check_files(state: &crate::state::AppState, agent_id: &str, p: &Placed) -> Result<(), String> {
    match p.data["path"].as_str() {
        Some(path) if p.name == "image" => crate::uploads::read_image(state, agent_id, path).map(|_| ()),
        _ => Ok(()),
    }
}

/// A Component as the chat keeps it: an image from the workspace is copied into the agent's uploads, which Loft
/// serves, and its data gets that `url`. Only files in the workspace are copied.
pub fn store(state: &crate::state::AppState, agent_id: &str, mut p: Placed) -> Result<Placed, String> {
    if let Some(path) = p.data["path"].as_str().filter(|_| p.name == "image") {
        let file = crate::uploads::import_image(state, agent_id, path)?;
        p.data["url"] = json!(format!("/api/agents/{agent_id}/uploads/{file}"));
    }
    Ok(p)
}

fn cell(v: &Value) -> String {
    let s = match v {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    s.replace('|', "\\|").replace('\n', " ")
}

fn table_text(d: &Value) -> String {
    let rows = d["rows"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    if let Some(t) = d["title"].as_str().filter(|t| !t.trim().is_empty()) {
        out.push(format!("**{}**", t.trim()));
    }
    if rows.is_empty() {
        out.push("No rows.".to_string());
        return out.join("\n\n");
    }
    let cols: Vec<String> = d["columns"].as_array().into_iter().flatten().map(cell).collect();
    let mut table = vec![format!("| {} |", cols.join(" | ")), format!("|{}", " --- |".repeat(cols.len()))];
    table.extend(rows.iter().map(|r| format!("| {} |", r.as_array().into_iter().flatten().map(cell).collect::<Vec<_>>().join(" | "))));
    out.push(table.join("\n"));
    out.join("\n\n")
}

/// A code Component needs some code: a blank block is refused, like blank text in the other Components.
fn check_code(d: &Value) -> Result<(), String> {
    if d["code"].as_str().is_some_and(|c| c.trim().is_empty()) {
        return Err("data.code is empty".into());
    }
    Ok(())
}

/// The code itself, as a fenced Markdown block in its language: a fence longer than any run of backticks in it.
fn code_text(d: &Value) -> String {
    let code = d["code"].as_str().unwrap_or_default().trim_end_matches('\n');
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    let lang = d["language"].as_str().unwrap_or_default().split_whitespace().next().unwrap_or_default();
    format!("{fence}{lang}\n{code}\n{fence}")
}

/// `https://github.com/owner/repo/<kind>/N` as `(owner/repo, N)`, when the whole trimmed `s` is one,
/// in the shape the web draws: owner and repo of `[\w.-]`, N of 1 to 9 digits, an optional trailing `/`.
fn github_link(s: &str, kind: &str) -> Option<(String, i64)> {
    let rest = s.trim().strip_prefix("https://github.com/")?;
    let p: Vec<&str> = rest.strip_suffix('/').unwrap_or(rest).split('/').collect();
    let name = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    let n = |x: &str| (1..=9).contains(&x.len()) && x.chars().all(|c| c.is_ascii_digit());
    (p.len() == 4 && name(p[0]) && name(p[1]) && p[2] == kind && n(p[3])).then(|| (format!("{}/{}", p[0], p[1]), p[3].parse().unwrap_or(0)))
}

/// A pull request's GitHub link as `(owner/repo, N)`, when `s` is one.
fn pr_link(s: &str) -> Option<(String, i64)> {
    github_link(s, "pull")
}

fn check_prs(d: &Value) -> Result<(), String> {
    for (i, u) in d["pull_requests"].as_array().into_iter().flatten().enumerate() {
        if pr_link(u.as_str().unwrap_or("")).is_none() {
            return Err(format!("data.pull_requests[{i}] isn't a pull request's GitHub link (https://github.com/owner/repo/pull/N)"));
        }
    }
    Ok(())
}

fn prs_text(d: &Value) -> String {
    let links = d["pull_requests"].as_array().into_iter().flatten().filter_map(|u| pr_link(u.as_str()?));
    links.map(|(slug, n)| format!("- https://github.com/{slug}/pull/{n}")).collect::<Vec<_>>().join("\n")
}

/// An issue's Loft link (`/issues/<id>`) or GitHub link, trimmed, when `s` is one.
fn issue_link(s: &str) -> Option<&str> {
    let s = s.trim();
    let id = s.strip_prefix("/issues/").filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    (id.is_some() || github_link(s, "issues").is_some()).then_some(s)
}

fn check_issue(d: &Value) -> Result<(), String> {
    match issue_link(d["url"].as_str().unwrap_or("")) {
        Some(_) => Ok(()),
        None => Err("data.url isn't an issue's Loft link (/issues/<id>) or GitHub link (https://github.com/owner/repo/issues/N)".into()),
    }
}

fn issue_text(d: &Value) -> String {
    issue_link(d["url"].as_str().unwrap_or("")).unwrap_or_default().to_string()
}

fn check_quote(d: &Value) -> Result<(), String> {
    if d["text"].as_str().is_some_and(|t| t.trim().is_empty()) {
        return Err("data.text is empty".into());
    }
    if d["by"].as_str().is_some_and(|t| t.trim().is_empty()) {
        return Err("data.by is empty".into());
    }
    match d["link"].as_str() {
        // A browser reads `\` as `/` and drops tabs and newlines, so `/\host` and `/\t/host` would be `//host`.
        // The scheme in any case, as the web reads it.
        Some(l) if !(l.to_ascii_lowercase().starts_with("https://") || l.to_ascii_lowercase().starts_with("http://") || (l.starts_with('/') && !l.starts_with("//") && !l.chars().any(|c| c == '\\' || c.is_control()))) => {
            Err("data.link must be an http(s) link or a Loft path starting with /".into())
        }
        _ => Ok(()),
    }
}

fn quote_text(d: &Value) -> String {
    let words = d["text"].as_str().unwrap_or("").trim().lines().map(|l| format!("> {l}").trim_end().to_string()).collect::<Vec<_>>().join("\n");
    let place = d["where"].as_str().map(str::trim).filter(|w| !w.is_empty());
    let by = d["by"].as_str().unwrap_or("").trim();
    format!("{words}\n>\n> — {}", place.map_or(by.to_string(), |w| format!("{by}, {w}")))
}

/// Checks `v` against the subset of JSON Schema the registry uses: type, properties, required,
/// additionalProperties: false, items, minItems, maxItems and maxLength. `at` names the value in the error.
fn check_schema(s: &Value, v: &Value, at: &str) -> Result<(), String> {
    if let Some(t) = s.get("type") {
        let types: Vec<&str> = t.as_str().map(|t| vec![t]).unwrap_or_else(|| t.as_array().into_iter().flatten().filter_map(Value::as_str).collect());
        let is = |t: &str| match t {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "number" => v.is_number(),
            "boolean" => v.is_boolean(),
            _ => false,
        };
        if !types.iter().any(|t| is(t)) {
            return Err(format!("{at} must be {}", types.iter().map(|t| format!("a{} {t}", if t.starts_with(['a', 'o']) { "n" } else { "" })).collect::<Vec<_>>().join(" or ")));
        }
    }
    if let (Some(max), Some(s)) = (s["maxLength"].as_u64(), v.as_str())
        && s.chars().count() as u64 > max
    {
        return Err(format!("{at} is longer than {max} characters"));
    }
    if let Some(items) = v.as_array() {
        if let Some(min) = s["minItems"].as_u64().filter(|m| (items.len() as u64) < *m) {
            return Err(format!("{at} needs at least {min} item{}", if min == 1 { "" } else { "s" }));
        }
        if let Some(max) = s["maxItems"].as_u64().filter(|m| items.len() as u64 > *m) {
            return Err(format!("{at} has more than {max} items"));
        }
        if let Some(each) = s.get("items") {
            for (i, item) in items.iter().enumerate() {
                check_schema(each, item, &format!("{at}[{i}]"))?;
            }
        }
    }
    if let Some(o) = v.as_object() {
        let props = s["properties"].as_object();
        for k in s["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !o.contains_key(k) {
                return Err(format!("{at}.{k} is missing"));
            }
        }
        for (k, item) in o {
            match props.and_then(|p| p.get(k)) {
                Some(ps) => check_schema(ps, item, &format!("{at}.{k}"))?,
                None if s["additionalProperties"] == false => return Err(format!("{at}.{k} isn't a field of this Component")),
                None => {}
            }
        }
    }
    Ok(())
}

/// The most a Component's data may take, as JSON bytes: it rides every message fetch and live event, twice
/// (the data and its text version). Above html's and code's 200000 characters, so those stay theirs to refuse.
const MAX_DATA: usize = 300_000;

/// The Component `name` filled with `data`, with its text version, or why it can't be placed.
pub fn place(name: &str, data: &Value) -> Result<Placed, String> {
    let all = all();
    let Some(c) = all.iter().find(|c| c.name == name) else {
        let names: Vec<_> = all.iter().filter(|c| c.agents).map(|c| c.name).collect();
        return Err(format!("There is no Component named \"{name}\". You can show: {}.", names.join(", ")));
    };
    if !c.agents {
        return Err(format!("\"{name}\" is placed by Loft only: agents can't show it."));
    }
    let too_large = || match serde_json::to_string(data).map_or(0, |j| j.len()) > MAX_DATA {
        true => Err(format!("data is too large (over {} KB), show less of it", MAX_DATA / 1000)),
        false => Ok(()),
    };
    too_large().and_then(|_| check_schema(&c.schema, data, "data")).and_then(|_| (c.check)(data)).map_err(|e| format!("Bad data for \"{name}\": {e}."))?;
    Ok(Placed { name: name.to_string(), data: data.clone(), text: (c.text)(data) })
}

/// A schema's type in words: "text", "number", "list", "list of lists".
fn type_words(s: &Value) -> String {
    let types: Vec<&str> = s["type"].as_str().map(|t| vec![t]).unwrap_or_else(|| s["type"].as_array().into_iter().flatten().filter_map(Value::as_str).collect());
    let word = |t: &str| match t {
        "string" => "text".to_string(),
        "boolean" => "yes or no".to_string(),
        "array" if s["items"]["type"] == "array" => "list of lists".to_string(),
        "array" => "list".to_string(),
        t => t.to_string(),
    };
    types.iter().map(|t| word(t)).collect::<Vec<_>>().join(" or ")
}

/// `GET /api/components`: the registry, for Settings → Components. Each Component with its name, title, purpose,
/// example, whether agents may show it, and its data's fields (required ones first) in words.
pub async fn route() -> axum::Json<Value> {
    let list = all()
        .iter()
        .map(|c| {
            let required: Vec<&str> = c.schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let mut fields: Vec<Value> = c.schema["properties"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, f)| json!({ "name": k, "type": type_words(f), "optional": !required.contains(&k.as_str()), "description": f["description"] }))
                .collect();
            fields.sort_by_key(|f| f["optional"].as_bool());
            json!({ "name": c.name, "title": c.title, "purpose": c.purpose, "agents": c.agents, "example": c.example, "fields": fields })
        })
        .collect();
    axum::Json(Value::Array(list))
}

/// The `show` MCP tool, its description built from the registry.
pub fn mcp_tools() -> Vec<Value> {
    let all = all();
    let listed: Vec<String> = all
        .iter()
        .filter(|c| c.agents)
        .map(|c| format!("- `{}`: {}\n  Data (JSON Schema): {}\n  Example: {}", c.name, c.purpose, c.schema, c.example))
        .collect();
    let names: Vec<&str> = all.iter().filter(|c| c.agents).map(|c| c.name).collect();
    vec![json!({
        "name": "show",
        "description": format!(
            "Place a Component in your current reply: Loft draws it in the user's chat under your reply's text, in the order you call show. \
             Use it instead of faking the same thing in Markdown. Its plain-text version is added to your message for the apps that don't draw it yet. \
             Components you can show:\n{}",
            listed.join("\n")
        ),
        "inputSchema": { "type": "object", "properties": {
            "component": { "type": "string", "enum": names, "description": "The Component's name." },
            "data": { "type": "object", "description": "The Component's data, as its schema above says." }
        }, "required": ["component", "data"] }
    })]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_placed_with_its_text_version() {
        let p = place("table", &json!({ "title": "Errors", "columns": ["Page", "Sessions"], "rows": [["checkout", 412], ["a|b", 3]] })).unwrap();
        assert_eq!(p.text, "**Errors**\n\n| Page | Sessions |\n| --- | --- |\n| checkout | 412 |\n| a\\|b | 3 |");
        assert_eq!(place("table", &json!({ "columns": ["Page"], "rows": [] })).unwrap().text, "No rows.");
    }

    #[test]
    fn a_checklist_is_placed_with_its_items_and_their_state_as_text() {
        let items = json!([{ "text": "Webhook retries", "done": true }, { "text": "Email the\ncustomer", "done": false }]);
        let p = place("checklist", &json!({ "title": " Refund work ", "items": items })).unwrap();
        assert_eq!(p.text, "**Refund work**: 1 of 2 done\n\n- [x] Webhook retries\n- [ ] Email the customer");
        assert_eq!(place("checklist", &json!({ "items": [{ "text": "Lint passes", "done": true }] })).unwrap().text, "1 of 1 done\n\n- [x] Lint passes");
    }

    #[test]
    fn html_is_placed_with_the_text_the_agent_gave() {
        let p = place("html", &json!({ "title": " Deploys ", "html": "<b>hi</b>", "text": " 23 deploys. " })).unwrap();
        assert_eq!(p.text, "**Deploys**\n\n23 deploys.");
        assert_eq!(p.data["html"], "<b>hi</b>", "the HTML is kept as the agent sent it");
        assert_eq!(place("html", &json!({ "html": "<b>hi</b>", "text": "Hi." })).unwrap().text, "Hi.");
    }

    #[test]
    fn bad_html_is_refused() {
        let err = |d: Value| place("html", &d).unwrap_err();
        assert_eq!(err(json!({ "html": "<b>hi</b>" })), "Bad data for \"html\": data.text is missing.");
        assert_eq!(err(json!({ "text": "Hi." })), "Bad data for \"html\": data.html is missing.");
        assert_eq!(err(json!({ "html": " ", "text": "Hi." })), "Bad data for \"html\": data.html is empty.");
        assert_eq!(err(json!({ "html": "<b>hi</b>", "text": "" })), "Bad data for \"html\": data.text is empty.");
        assert_eq!(err(json!({ "html": "x".repeat(crate::uploads::MAX_HTML_CHARS + 1), "text": "Hi." })), format!("Bad data for \"html\": data.html is longer than {} characters.", crate::uploads::MAX_HTML_CHARS));
        assert_eq!(err(json!({ "html": "<b>hi</b>", "text": "Hi.", "css": "b{}" })), "Bad data for \"html\": data.css isn't a field of this Component.");
    }

    #[test]
    fn bad_checklists_are_refused() {
        let err = |d: Value| place("checklist", &d).unwrap_err();
        assert_eq!(err(json!({ "items": [] })), "Bad data for \"checklist\": data.items needs at least 1 item.");
        assert_eq!(err(json!({ "title": "x" })), "Bad data for \"checklist\": data.items is missing.");
        assert_eq!(err(json!({ "items": [{ "text": "a" }] })), "Bad data for \"checklist\": data.items[0].done is missing.");
        assert_eq!(err(json!({ "items": [{ "text": "a", "done": "yes" }] })), "Bad data for \"checklist\": data.items[0].done must be a boolean.");
        assert_eq!(err(json!({ "items": ["a"] })), "Bad data for \"checklist\": data.items[0] must be an object.");
        assert_eq!(err(json!({ "items": [{ "text": "a", "done": true, "url": "x" }] })), "Bad data for \"checklist\": data.items[0].url isn't a field of this Component.");
        assert_eq!(err(json!({ "items": [{ "text": "a", "done": true }, { "text": " ", "done": false }] })), "Bad data for \"checklist\": data.items[1].text is empty.");
    }

    #[test]
    fn code_is_placed_with_the_code_itself_as_its_text_version() {
        let p = place("code", &json!({ "code": "pnpm db:migrate\n", "language": "bash", "file": "run.sh" })).unwrap();
        assert_eq!(p.text, "```bash\npnpm db:migrate\n```");
        // The fence takes the language as the agent wrote it, its first word.
        assert_eq!(place("code", &json!({ "code": "let x = 1;", "language": "TypeScript" })).unwrap().text, "```TypeScript\nlet x = 1;\n```");
        // A fence in the code doesn't close the block early.
        assert_eq!(place("code", &json!({ "code": "```ts\nx\n```", "language": "markdown" })).unwrap().text, "````markdown\n```ts\nx\n```\n````");
        let err = |d: Value| place("code", &d).unwrap_err();
        assert_eq!(err(json!({ "code": "x" })), "Bad data for \"code\": data.language is missing.");
        assert_eq!(err(json!({ "code": 3, "language": "ts" })), "Bad data for \"code\": data.code must be a string.");
        assert_eq!(err(json!({ "code": "x", "language": "ts", "lines": true })), "Bad data for \"code\": data.lines isn't a field of this Component.");
        assert_eq!(err(json!({ "code": "", "language": "ts" })), "Bad data for \"code\": data.code is empty.");
        assert_eq!(err(json!({ "code": " \n ", "language": "ts" })), "Bad data for \"code\": data.code is empty.");
    }

    #[test]
    fn unknown_loft_only_and_bad_data_are_refused_with_what_to_fix() {
        let err = |n: &str, d: Value| place(n, &d).unwrap_err();
        assert_eq!(err("chart", json!({})), "There is no Component named \"chart\". You can show: table, checklist, image, code, html, pull_requests, issue, quote.");
        assert_eq!(err("permission", json!({})), "\"permission\" is placed by Loft only: agents can't show it.");
        assert_eq!(err("table", json!({ "rows": [] })), "Bad data for \"table\": data.columns is missing.");
        assert_eq!(err("table", json!({ "columns": [], "rows": [] })), "Bad data for \"table\": data.columns needs at least 1 item.");
        assert_eq!(err("table", json!({ "columns": ["A"], "rows": [[true]] })), "Bad data for \"table\": data.rows[0][0] must be a string or a number.");
        assert_eq!(err("table", json!({ "columns": ["A"], "rows": [["x", "y"]] })), "Bad data for \"table\": data.rows[0] has 2 cells, but needs 1 cell, one per column.");
        assert_eq!(err("table", json!({ "columns": ["A", "B"], "rows": [["x"]] })), "Bad data for \"table\": data.rows[0] has 1 cell, but needs 2 cells, one per column.");
        assert_eq!(err("table", json!({ "columns": ["A"], "rows": [], "colour": "red" })), "Bad data for \"table\": data.colour isn't a field of this Component.");
    }

    #[test]
    fn an_image_takes_an_https_url_or_a_path_and_its_text_is_the_caption_and_link() {
        let p = place("image", &json!({ "url": "https://x.dev/a.png", "caption": " Checkout " })).unwrap();
        assert_eq!(p.text, "Checkout: https://x.dev/a.png");
        assert_eq!(place("image", &json!({ "path": "shots/a.png", "caption": "A" })).unwrap().text, "A: shots/a.png");
        let err = |d: Value| place("image", &d).unwrap_err();
        assert_eq!(err(json!({ "url": "http://x.dev/a.png", "caption": "A" })), "Bad data for \"image\": data.url must start with https://.");
        assert_eq!(err(json!({ "url": "https://x.dev/a.png", "path": "a.png", "caption": "A" })), "Bad data for \"image\": give data.url or data.path, not both.");
        assert_eq!(err(json!({ "caption": "A" })), "Bad data for \"image\": data.url or data.path is missing.");
        assert_eq!(err(json!({ "url": "https://x.dev/a.png" })), "Bad data for \"image\": data.caption is missing.");
        assert_eq!(err(json!({ "url": "https://x.dev/a.png", "caption": " " })), "Bad data for \"image\": data.caption is empty.");
    }

    #[test]
    fn a_workspace_image_is_copied_into_uploads_and_a_path_out_of_the_workspace_is_refused() {
        let st = crate::tasks::tests::state();
        let a = crate::tasks::tests::agent(&st, "Worker");
        let ws = crate::agents::workspace(&st, &a.id);
        std::fs::create_dir_all(ws.join("shots")).unwrap();
        std::fs::write(ws.join("shots/a.png"), b"\x89PNG\r\n\x1a\n rest").unwrap();
        let p = place("image", &json!({ "path": "shots/a.png", "caption": "A" })).unwrap();
        check_files(&st, &a.id, &p).unwrap();
        let url = store(&st, &a.id, p).unwrap().data["url"].as_str().unwrap().to_string();
        let file = url.strip_prefix(&format!("/api/agents/{}/uploads/", a.id)).unwrap();
        assert!(file.ends_with(".png") && crate::uploads::dir(&st, &a.id).join(file).is_file(), "{url}");
        // Outside the workspace: refused, and nothing is copied.
        let outside = ws.parent().unwrap().join("secret.png");
        std::fs::write(&outside, b"\x89PNG\r\n\x1a\n").unwrap();
        for path in ["../secret.png", outside.to_str().unwrap()] {
            let p = place("image", &json!({ "path": path, "caption": "A" })).unwrap();
            assert!(check_files(&st, &a.id, &p).unwrap_err().contains("isn't in your workspace"), "{path}");
            assert!(store(&st, &a.id, p).is_err(), "{path}");
        }
        // An https image is placed as it is.
        let p = place("image", &json!({ "url": "https://x.dev/a.png", "caption": "A" })).unwrap();
        assert_eq!(store(&st, &a.id, p.clone()).unwrap(), p);
    }

    #[test]
    fn pull_requests_an_issue_and_a_quote_are_placed_with_their_text_versions() {
        let prs = place("pull_requests", &json!({ "pull_requests": ["https://github.com/kiln/shop/pull/42", " https://github.com/kiln/api/pull/9 "] })).unwrap();
        assert_eq!(prs.text, "- https://github.com/kiln/shop/pull/42\n- https://github.com/kiln/api/pull/9");
        assert_eq!(place("issue", &json!({ "url": "/issues/3f2a-91" })).unwrap().text, "/issues/3f2a-91");
        assert_eq!(place("issue", &json!({ "url": "https://github.com/kiln/shop/issues/128" })).unwrap().text, "https://github.com/kiln/shop/issues/128");
        let q = place("quote", &json!({ "text": "Retry three times.\nThen stop.", "by": "Kiln Lead", "where": "in #128", "link": "/issues/3f2a" })).unwrap();
        assert_eq!(q.text, "> Retry three times.\n> Then stop.\n>\n> — Kiln Lead, in #128");
        assert_eq!(place("quote", &json!({ "text": "Ship it.", "by": "Gustavo" })).unwrap().text, "> Ship it.\n>\n> — Gustavo");
    }

    #[test]
    fn bad_links_and_empty_lists_are_refused() {
        let err = |n: &str, d: Value| place(n, &d).unwrap_err();
        assert_eq!(err("pull_requests", json!({ "pull_requests": [] })), "Bad data for \"pull_requests\": data.pull_requests needs at least 1 item.");
        assert!(err("pull_requests", json!({ "pull_requests": ["#41"] })).contains("data.pull_requests[0] isn't a pull request's GitHub link"));
        assert!(err("pull_requests", json!({ "pull_requests": ["https://github.com/a/b/issues/3"] })).contains("isn't a pull request's"));
        // Only the shape the web draws as a card: anything more would be told "Placed" and drawn as a list.
        for bad in [
            "https://github.com/a/b/pull/9/files",
            "https://github.com/a/b/pull/9#issuecomment-1",
            "https://github.com/a/b/pull/9 (the base fix)",
            "https://github.com/a/b/pull/1234567890",
            "https://github.com/a b/c/pull/9",
            "https://github.com/a/b/pull/",
        ] {
            assert!(err("pull_requests", json!({ "pull_requests": [bad] })).contains("isn't a pull request's"), "{bad}");
        }
        assert_eq!(place("pull_requests", &json!({ "pull_requests": ["https://github.com/a.b/c-d_e/pull/9/"] })).unwrap().text, "- https://github.com/a.b/c-d_e/pull/9");
        for bad in ["https://github.com/a/b/issues/1234567890", "https://github.com/a:b/c/issues/1", "https://github.com/a/b/issues/3/x", "https://github.com/a/b/issues/3#x"] {
            assert!(err("issue", json!({ "url": bad })).contains("data.url isn't an issue's"), "{bad}");
        }
        assert!(place("issue", &json!({ "url": "https://github.com/a/b/issues/3/" })).is_ok());
        assert!(err("issue", json!({ "url": "https://evil.example/issues/1" })).contains("data.url isn't an issue's"));
        assert!(err("issue", json!({ "url": "/issues/../api" })).contains("data.url isn't an issue's"));
        assert!(err("quote", json!({ "text": "x", "by": "y", "link": "javascript:alert(1)" })).contains("data.link must be"));
        assert!(err("quote", json!({ "text": "x", "by": "y", "link": "//evil.example" })).contains("data.link must be"));
        for bad in ["/\\evil.example/x", "/\\/evil.example", "/\t/evil.example", "/\n/evil.example", "/issues/a\u{7f}"] {
            assert!(err("quote", json!({ "text": "x", "by": "y", "link": bad })).contains("data.link must be"), "{bad:?}");
        }
        for good in ["/issues/3f2a", "https://github.com/kiln/shop/issues/128", "HTTPS://example.com", "Http://example.com"] {
            assert!(place("quote", &json!({ "text": "x", "by": "y", "link": good })).is_ok(), "{good}");
        }
        assert!(err("quote", json!({ "text": " ", "by": "y" })).contains("data.text is empty"));
    }

    #[test]
    fn data_over_the_size_cap_is_refused() {
        let row = json!(["x".repeat(2000), "y".repeat(2000)]);
        let rows: Vec<Value> = (0..100).map(|_| row.clone()).collect();
        let err = place("table", &json!({ "columns": ["A", "B"], "rows": rows })).unwrap_err();
        assert_eq!(err, "Bad data for \"table\": data is too large (over 300 KB), show less of it.");
        // html and code keep their own 200000 characters, under the cap.
        assert!(place("code", &json!({ "code": "x".repeat(200_000), "language": "ts" })).is_ok());
    }

    #[test]
    fn every_example_is_valid_data() {
        for c in all().iter().filter(|c| c.agents) {
            assert!(place(c.name, &c.example).is_ok(), "{}'s example", c.name);
        }
    }

    #[test]
    fn the_show_tool_lists_what_agents_may_show_and_nothing_else() {
        let t = &mcp_tools()[0];
        let d = t["description"].as_str().unwrap();
        assert!(d.contains("- `table`: Rows and columns of facts") && d.contains("\"columns\""), "{d}");
        assert!(!d.contains("permission"), "{d}");
        assert_eq!(t["inputSchema"]["properties"]["component"]["enum"], json!(["table", "checklist", "image", "code", "html", "pull_requests", "issue", "quote"]));
    }

    #[tokio::test]
    async fn the_endpoint_lists_every_component_with_its_fields_in_words() {
        let list = route().await.0;
        let names: Vec<&str> = list.as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, all().iter().map(|c| c.name).collect::<Vec<_>>(), "every Component, in the registry's order");
        let table = &list[0];
        assert_eq!(table["title"], "Table");
        assert_eq!(table["agents"], true);
        assert_eq!(table["example"], all()[0].example);
        let fields: Vec<(&str, &str, bool)> = table["fields"].as_array().unwrap().iter().map(|f| (f["name"].as_str().unwrap(), f["type"].as_str().unwrap(), f["optional"].as_bool().unwrap())).collect();
        assert_eq!(fields, [("columns", "list", false), ("rows", "list of lists", false), ("title", "text", true)]);
        assert_eq!(table["fields"][2]["description"], "A line above the table.");
        let permission = list.as_array().unwrap().iter().find(|c| c["name"] == "permission").unwrap();
        assert_eq!((permission["title"].as_str(), permission["agents"].as_bool(), permission["fields"].as_array().map(Vec::len)), (Some("Permission"), Some(false), Some(0)));
        let grill = list.as_array().unwrap().iter().find(|c| c["name"] == "grill_round").unwrap();
        assert_eq!(grill["purpose"], "A round of questions in a grill, with mockups to compare and your answers under each question once sent.");
    }
}
