//! A project's DESIGN.md (docs/adr/0007-design-md-is-the-norm-for-the-look.md), in Google's format: `attach_design`
//! takes it at the end of a UI grill, Loft checks it and commits it at the root of the spec branch, so it ships in
//! the spec PR. The check is Loft's own, not Google's lint: the YAML of the tokens is read only as far as its keys
//! and references, and what the format doesn't know (a section, a token, a property) is fine.

use std::collections::HashMap;
use std::path::Path;

use crate::state::AppState;

/// Where the file goes, at the root of the repo.
pub const PATH: &str = "DESIGN.md";
pub const MAX_BYTES: usize = 100_000;

/// The format's sections, in its order, each with the names it also goes by (lowercase).
const SECTIONS: &[&[&str]] = &[
    &["overview", "brand & style"],
    &["colors"],
    &["typography"],
    &["layout", "layout & spacing"],
    &["elevation & depth", "elevation"],
    &["shapes"],
    &["motion & micro-interaction", "motion & micro-interactions", "motion"],
    &["voice & content strategy"],
    &["components"],
    &["do's and don'ts"],
];
const ORDER: &str = "Overview, Colors, Typography, Layout, Elevation & Depth, Shapes, Motion & Micro-interaction, Voice & Content Strategy, Components, Do's and Don'ts";

/// The DESIGN.md `attach_design` was given: its text, or the local path of the file (a relative one is taken from
/// the agent's workspace). A single line is a path, since the file opens with a `---` line of its own.
pub fn given(state: &AppState, agent_id: &str, v: &str) -> Result<String, String> {
    if v.trim().contains('\n') {
        return Ok(v.to_string());
    }
    let given = Path::new(v.trim());
    let src = if given.is_absolute() { given.to_path_buf() } else { crate::agents::workspace(state, agent_id).join(given) };
    let meta = std::fs::metadata(&src).ok().filter(|m| m.is_file()).ok_or_else(|| format!("there's no file at {} (give the file's content, or its path)", v.trim()))?;
    if meta.len() > MAX_BYTES as u64 {
        return Err(format!("it's {} bytes, over the {MAX_BYTES} Loft takes", meta.len()));
    }
    let bytes = std::fs::read(&src).map_err(|e| format!("can't read {}: {e}", v.trim()))?;
    String::from_utf8(bytes).map_err(|_| format!("{} isn't UTF-8 text", v.trim()))
}

/// Checks a DESIGN.md against the format: the YAML front matter that opens and closes, each top-level key once (the
/// front matter and the ```yaml blocks are one token tree), each `##` section once and the known ones in the format's
/// order, every `{group.name}` reference to a token that exists, and the size. The error says what and where.
pub fn check(text: &str) -> Result<(), String> {
    if text.len() > MAX_BYTES {
        return Err(format!("it's {} bytes, over the {MAX_BYTES} Loft takes", text.len()));
    }
    let lines: Vec<&str> = text.strip_prefix('\u{feff}').unwrap_or(text).lines().map(|l| l.trim_end_matches('\r')).collect();
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return Err("line 1: the file must open with its YAML front matter, a line of exactly `---`".into());
    }
    let close = lines.iter().skip(1).position(|l| l.trim_end() == "---").map(|i| i + 1).ok_or("the YAML front matter opened at line 1 never closes: end it with a line of exactly `---`")?;
    let mut tree = Tree::default();
    tree.read(lines[1..close].iter().enumerate().map(|(i, l)| (i + 2, *l)))?;

    // The body: its `##` sections and its ```yaml blocks, outside other code blocks.
    let mut fence: Option<(char, usize, bool)> = None;
    let mut block: Vec<(usize, &str)> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut known: Vec<Option<usize>> = vec![None; SECTIONS.len()];
    let mut last: Option<(usize, usize, &str)> = None;
    for (i, line) in lines.iter().enumerate().skip(close + 1) {
        let n = i + 1;
        let indent = line.len() - line.trim_start_matches(' ').len();
        let t = (indent <= 3).then(|| &line[indent..]);
        let marker = t.and_then(|t| {
            let c = t.chars().next().filter(|c| "`~".contains(*c))?;
            let k = t.chars().take_while(|&x| x == c).count();
            (k >= 3 && !(c == '`' && t[k..].contains('`'))).then(|| (c, k, t[k..].trim()))
        });
        match (fence, marker) {
            (None, Some((c, k, info))) => {
                let yaml = matches!(info.split_whitespace().next().map(|w| w.to_ascii_lowercase()).as_deref(), Some("yaml" | "yml"));
                fence = Some((c, k, yaml));
                continue;
            }
            (Some((c, k, yaml)), Some((c2, k2, rest))) if c2 == c && k2 >= k && rest.is_empty() => {
                if yaml {
                    tree.read(block.drain(..))?;
                }
                fence = None;
                continue;
            }
            (Some((_, _, yaml)), _) => {
                if yaml {
                    block.push((n, line));
                }
                continue;
            }
            (None, None) => {}
        }
        let Some(name) = t.and_then(|t| t.strip_prefix("## ")) else { continue };
        let name = name.trim().trim_end_matches('#').trim();
        let key = name.to_lowercase().replace(['’', '‘'], "'");
        if let Some(first) = seen.insert(key.clone(), n) {
            return Err(format!("line {n}: the section `## {name}` is there twice (first at line {first})"));
        }
        let Some(at) = SECTIONS.iter().position(|names| names.contains(&key.as_str())) else { continue };
        if let Some(first) = known[at] {
            return Err(format!("line {n}: `## {name}` is the same section as the one at line {first}"));
        }
        known[at] = Some(n);
        if let Some((_, line_before, name_before)) = last.filter(|(b, _, _)| *b > at) {
            return Err(format!("line {n}: `## {name}` comes after `## {name_before}` (line {line_before}); the format's sections go in this order: {ORDER}"));
        }
        last = Some((at, n, name));
    }
    if let Some((_, _, true)) = fence {
        tree.read(block.drain(..))?;
    }

    for (r, n) in &tree.refs {
        if !tree.keys.contains_key(r) {
            return Err(format!("line {n}: `{{{r}}}` refers to a token that doesn't exist"));
        }
    }
    Ok(())
}

/// What Loft reads of the YAML of the tokens: every key's dotted path with its line, and every `{group.name}`
/// reference with its line.
#[derive(Default)]
struct Tree {
    keys: HashMap<String, usize>,
    refs: Vec<(String, usize)>,
}

/// A key on the way to the line being read.
struct Open {
    indent: usize,
    path: String,
    /// Whether it opens a mapping (nothing after its colon), and the indentation of its keys once one is read.
    map: bool,
    child: Option<usize>,
}

impl Tree {
    /// Reads one YAML block (the front matter or a ```yaml block), as `(line number, line)`: block mappings, with
    /// sequences, block scalars and continued values read past.
    fn read<'a>(&mut self, lines: impl IntoIterator<Item = (usize, &'a str)>) -> Result<(), String> {
        let mut stack: Vec<Open> = vec![];
        // Lines indented past this belong to the value above them: a sequence item, a block scalar, a continued value.
        let mut past: Option<usize> = None;
        for (n, line) in lines {
            let body = line.trim_start_matches([' ', '\t']);
            if body.is_empty() || body.starts_with('#') {
                continue;
            }
            let lead = &line[..line.len() - body.len()];
            if lead.contains('\t') {
                return Err(format!("line {n}: YAML is indented with spaces, not tabs"));
            }
            let indent = lead.len();
            if past.is_some_and(|p| indent > p) {
                self.refs_in(body, n);
                continue;
            }
            past = None;
            if body == "-" || body.starts_with("- ") {
                self.refs_in(body, n);
                past = Some(indent);
                continue;
            }
            let Some((key, value)) = key_value(body) else {
                // A plain value continued on the lines below its key.
                if let Some(o) = stack.last().filter(|o| !o.map && indent > o.indent) {
                    past = Some(o.indent);
                    self.refs_in(body, n);
                    continue;
                }
                return Err(format!("line {n}: `{}` isn't `key: value`", body.trim_end()));
            };
            while stack.last().is_some_and(|o| o.indent >= indent) {
                stack.pop();
            }
            let parent = match stack.last_mut() {
                None if indent > 0 => return Err(format!("line {n}: `{key}` is indented under nothing")),
                None => None,
                Some(o) if !o.map => return Err(format!("line {n}: `{key}` is indented under `{}`, which already has a value", o.path)),
                Some(o) => {
                    if o.child.is_some_and(|c| c != indent) {
                        return Err(format!("line {n}: `{key}` is indented differently from the other keys of `{}`", o.path));
                    }
                    o.child = Some(indent);
                    Some(o.path.clone())
                }
            };
            let path = parent.map(|p| format!("{p}.{key}")).unwrap_or_else(|| key.clone());
            if let Some(first) = self.keys.insert(path.clone(), n) {
                return Err(if stack.is_empty() {
                    format!("line {n}: the top-level key `{key}` is defined again (first at line {first}): each one goes once in the whole file, front matter and ```yaml blocks together")
                } else {
                    format!("line {n}: `{path}` is defined again (first at line {first})")
                });
            }
            let value = value.trim();
            if value.starts_with('|') || value.starts_with('>') {
                past = Some(indent);
            } else {
                self.refs_in(value, n);
            }
            stack.push(Open { indent, path, map: value.is_empty(), child: None });
        }
        Ok(())
    }

    /// Notes the `{a.b}` references in a value: a dotted path of names between braces.
    fn refs_in(&mut self, value: &str, n: usize) {
        let mut rest = value;
        while let Some(start) = rest.find('{') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('}') else { break };
            let inner = after[..end].trim();
            let named = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || "-_".contains(c));
            if inner.contains('.') && inner.split('.').all(named) {
                self.refs.push((inner.to_string(), n));
            }
            rest = &after[end + 1..];
        }
    }
}

/// A `key: value` (or `key:`) line's key, unquoted, and its value without a trailing comment.
fn key_value(line: &str) -> Option<(String, &str)> {
    let (key, rest) = match line.chars().next()? {
        q @ ('"' | '\'') => {
            let end = line[1..].find(q)? + 1;
            (line[1..end].to_string(), line[end + 1..].trim_start().strip_prefix(':')?)
        }
        _ => {
            let at = line.match_indices(':').map(|(i, _)| i).find(|&i| line[i + 1..].is_empty() || line[i + 1..].starts_with([' ', '\t']))?;
            (line[..at].trim().to_string(), &line[at + 1..])
        }
    };
    (!key.is_empty() && (rest.is_empty() || rest.starts_with([' ', '\t']))).then_some(())?;
    Some((key, strip_comment(rest)))
}

/// A value without its ` # comment`, outside quotes.
fn strip_comment(value: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    for (i, c) in value.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '#') if prev.is_whitespace() => return &value[..i],
            _ => {}
        }
        prev = c;
    }
    value
}

/// Whether `branch` of `repo` has a DESIGN.md at its root. No when GitHub can't say.
pub async fn on_branch(state: &AppState, repo: &str, branch: &str) -> bool {
    crate::github::get(state, &format!("/repos/{repo}/contents/{PATH}?ref={}", crate::workflows::encode(branch))).await.is_ok_and(|f| f.is_object())
}

/// Commits `text` as DESIGN.md at the root of `branch` on `repo`, unless it's there with this text already. The new
/// commit's SHA; None when nothing changed.
pub async fn commit(state: &AppState, repo: &str, branch: &str, spec: i64, text: &str) -> Result<Option<String>, String> {
    use base64::Engine;
    let existing = match crate::github::get(state, &format!("/repos/{repo}/contents/{PATH}?ref={}", crate::workflows::encode(branch))).await {
        Ok(f) => Some((f["sha"].as_str().unwrap_or("").to_string(), crate::workflows::decode(&f))),
        Err(e) if crate::github::is_gone(&e) => None,
        Err(e) => return Err(e.to_string()),
    };
    if existing.as_ref().is_some_and(|(_, old)| old.as_deref() == Some(text)) {
        return Ok(None);
    }
    let verb = if existing.is_some() { "Update" } else { "Add" };
    let mut put = serde_json::json!({
        "message": format!("{verb} DESIGN.md from the UI grill of spec #{spec}"),
        "content": base64::engine::general_purpose::STANDARD.encode(text),
        "branch": branch,
    });
    if let Some((sha, _)) = &existing {
        put["sha"] = serde_json::json!(sha);
    }
    let made = crate::github::request(state, reqwest::Method::PUT, &format!("/repos/{repo}/contents/{PATH}"), Some(put)).await.map_err(|e| e.to_string())?;
    Ok(Some(made["commit"]["sha"].as_str().unwrap_or("").to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "---\nversion: alpha\nname: Daylight # the name\ncolors:\n  primary: \"#1A1C1E\"\n  light:\n    surface: \"#FAFDF7\"\nrounded:\n  md: 8px\nomitted:\n  - spacing\n  - section: motion\n    reason: \"none yet\"\ndescription: >\n  Calm and: dense.\ntagline: Calm\n  and dense.\n---\n\n# Daylight\n\n## Overview\n\nCalm.\n\n## Colors\n\n```yaml\ntypography:\n  body-md:\n    fontFamily: Public Sans\n```\n\n```markdown\n## Colors\n```\n\n## Iconography\n\nLine icons.\n\n## Components\n\n```yaml\ncomponents:\n  button-primary:\n    backgroundColor: \"{colors.primary}\"\n    textColor: \"{colors.light.surface}\"\n    typography: \"{typography.body-md}\"\n    rounded: \"{rounded.md}\"\n    borderColor: \"{colors.primary}\"\n```\n";

    #[test]
    fn a_file_in_the_format_passes_with_sections_and_tokens_it_doesnt_know() {
        assert_eq!(check(GOOD), Ok(()));
        assert_eq!(check(&GOOD.replace("## Overview", "## Brand & Style").replace("## Components", "## Do’s and Don’ts")), Ok(()));
        assert_eq!(check(&GOOD.replace('\n', "\r\n")), Ok(()));
    }

    #[test]
    fn each_mistake_is_refused_with_its_line() {
        let refused = |text: &str| check(text).unwrap_err();
        assert_eq!(refused("# Daylight\n---\nname: x\n---\n"), "line 1: the file must open with its YAML front matter, a line of exactly `---`");
        assert_eq!(refused("---\nname: x\n\n## Colors\n"), "the YAML front matter opened at line 1 never closes: end it with a line of exactly `---`");
        assert!(refused(&GOOD.replace("rounded:\n  md: 8px", "rounded:\n  md: 8px\ncolors:\n  x: red")).starts_with("line 10: the top-level key `colors` is defined again (first at line 4)"));
        assert_eq!(refused(&GOOD.replace("## Components\n\n```yaml\ncomponents:", "## Components\n\n```yaml\nrounded:\n  sm: 4px\ncomponents:")), "line 45: the top-level key `rounded` is defined again (first at line 8): each one goes once in the whole file, front matter and ```yaml blocks together");
        assert_eq!(refused(&GOOD.replace("  md: 8px", "  md: 8px\n  md: 9px")), "line 10: `rounded.md` is defined again (first at line 9)");
        assert_eq!(refused(&GOOD.replace("## Iconography", "## Overview")), "line 38: the section `## Overview` is there twice (first at line 22)");
        assert_eq!(refused(&GOOD.replace("## Iconography", "## Brand & Style")), "line 38: `## Brand & Style` is the same section as the one at line 22");
        assert_eq!(refused(&GOOD.replace("## Iconography", "## Do's and Don'ts")), format!("line 42: `## Components` comes after `## Do's and Don'ts` (line 38); the format's sections go in this order: {ORDER}"));
        assert_eq!(refused(&GOOD.replace("{rounded.md}", "{rounded.lg}")), "line 50: `{rounded.lg}` refers to a token that doesn't exist");
        assert_eq!(refused(&format!("{GOOD}\n{}", "x".repeat(MAX_BYTES))), format!("it's {} bytes, over the 100000 Loft takes", GOOD.len() + 1 + MAX_BYTES));
        assert_eq!(refused("---\nname: x\ncolors\n---\n"), "line 3: `colors` isn't `key: value`");
        assert_eq!(refused("---\nname: x\n  colors: {}\n---\n"), "line 3: `colors` is indented under `name`, which already has a value");
        assert_eq!(refused("---\n  name: x\n---\n"), "line 2: `name` is indented under nothing");
        assert_eq!(refused("---\ncolors:\n  a: red\n   b: blue\n---\n"), "line 4: `b` is indented under `colors.a`, which already has a value");
        assert_eq!(refused("---\ncolors:\n    a: red\n  b: blue\n---\n"), "line 4: `b` is indented differently from the other keys of `colors`");
        assert_eq!(refused("---\ncolors:\n\ta: red\n---\n"), "line 3: YAML is indented with spaces, not tabs");
    }

    #[test]
    fn keys_values_and_comments() {
        assert_eq!(key_value("primary: \"#1A1C1E\" # ink"), Some(("primary".into(), " \"#1A1C1E\" ")));
        assert_eq!(key_value("\"on: top\": red"), Some(("on: top".into(), " red")));
        assert_eq!(key_value("url: http://x.y/z"), Some(("url".into(), " http://x.y/z")));
        assert_eq!(key_value("colors:"), Some(("colors".into(), "")));
        assert_eq!(key_value("just text"), None);
    }
}
