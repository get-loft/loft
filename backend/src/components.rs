//! The Component registry: what an agent can place in its reply with the `show` tool, and the cards only Loft places.
//! Each entry's schema checks the agent's data and goes into the tool's description as is.
use serde_json::{Value, json};

pub struct Component {
    pub name: &'static str,
    pub purpose: &'static str,
    /// The data it takes, as a JSON Schema (the subset `check_schema` reads); null for Loft's own cards.
    pub schema: Value,
    pub example: Value,
    /// Whether agents may `show` it; Loft's own cards are placed by Loft only.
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

fn lofts(name: &'static str, purpose: &'static str) -> Component {
    Component { name, purpose, schema: Value::Null, example: Value::Null, agents: false, check: fine, text: no_text }
}

pub fn all() -> Vec<Component> {
    vec![
        Component {
            name: "table",
            purpose: "Rows of values under column headers, to compare things side by side.",
            schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "maxLength": 200, "description": "Optional, shown above the table." },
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
            name: "image",
            purpose: "A picture (a screenshot, a chart you made) with its caption: drawn full width under your text, opened full size on a click.",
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
        lofts("permission", "A tool call waiting for the user's Allow or Deny."),
        lofts("question", "The answer buttons under a question the agent asked."),
        lofts("plan", "A plan the agent proposes, for the user to approve."),
        lofts("grill_round", "A round of questions in a grill, each with a recommendation."),
        lofts("end_of_planning", "The specs and tickets a grill ended with, and their Delivery."),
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
    check_schema(&c.schema, data, "data").and_then(|_| (c.check)(data)).map_err(|e| format!("Bad data for \"{name}\": {e}."))?;
    Ok(Placed { name: name.to_string(), data: data.clone(), text: (c.text)(data) })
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
    fn unknown_loft_only_and_bad_data_are_refused_with_what_to_fix() {
        let err = |n: &str, d: Value| place(n, &d).unwrap_err();
        assert_eq!(err("chart", json!({})), "There is no Component named \"chart\". You can show: table, image.");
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
    fn every_example_is_valid_data() {
        for c in all().iter().filter(|c| c.agents) {
            assert!(place(c.name, &c.example).is_ok(), "{}'s example", c.name);
        }
    }

    #[test]
    fn the_show_tool_lists_what_agents_may_show_and_nothing_else() {
        let t = &mcp_tools()[0];
        let d = t["description"].as_str().unwrap();
        assert!(d.contains("- `table`: Rows of values") && d.contains("\"columns\""), "{d}");
        assert!(!d.contains("permission"), "{d}");
        assert_eq!(t["inputSchema"]["properties"]["component"]["enum"], json!(["table", "image"]));
    }
}
