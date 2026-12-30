//! The sidebar: the web inspector's Config, Access, Memory and Files tabs, plus the chat's actions.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use serde_json::{Value, json};
use unicode_width::UnicodeWidthChar;

use crate::composer::Composer;
use crate::transcript::{AGENT, BAD, DIM, WARN, clip, input_summary, wrap};
use crate::util;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Actions,
    Config,
    Access,
    Memory,
    Files,
}

const TABS: [(Tab, &str); 5] = [(Tab::Actions, "Actions"), (Tab::Config, "Config"), (Tab::Access, "Access"), (Tab::Memory, "Memory"), (Tab::Files, "Files")];

/// What the sidebar asks the chat to do.
#[derive(Debug, PartialEq)]
pub enum Do {
    Nothing,
    /// `POST /agents/{id}/{what}`: run, stop, restart, reset-session, read.
    Post(&'static str),
    Compact,
    Resume,
    Code,
    ClearHistory,
    ToggleEarlier,
    ToggleThinking,
    ToggleTools,
    Patch(Value),
    /// Edit a long text field in $EDITOR.
    Edit(&'static str),
    Decide(String, &'static str),
    AddMemory(String),
    DeleteMemory(i64, String),
    LoadMemories,
    LoadFiles,
    Unfocus,
}

const ACTIONS: &[(&str, &str)] = &[
    ("Run now", "Wake the agent now, as its schedule would"),
    ("Stop run", "Stop the run in flight (esc in the chat)"),
    ("Restart run", "Stop a run that went quiet; queued messages run next"),
    ("Clear context", "/clear: start a fresh session; memory is kept"),
    ("Compact", "/compact: summarize the session in place"),
    ("Resume a past session", "/resume"),
    ("Open in VS Code", "/code"),
    ("Show earlier messages", "Before the latest /clear (alt+e)"),
    ("Show full thinking", "ctrl+t"),
    ("Show tool output", "ctrl+o"),
    ("Clear chat history", "Delete every message in this chat"),
];

fn action_do(i: usize) -> Do {
    match i {
        0 => Do::Post("run"),
        1 => Do::Post("stop"),
        2 => Do::Post("restart"),
        3 => Do::Post("reset-session"),
        4 => Do::Compact,
        5 => Do::Resume,
        6 => Do::Code,
        7 => Do::ToggleEarlier,
        8 => Do::ToggleThinking,
        9 => Do::ToggleTools,
        _ => Do::ClearHistory,
    }
}

type Choices = &'static [(&'static str, &'static str)];

const MODELS: Choices = &[("sonnet", "Sonnet · balanced"), ("opus", "Opus · most capable"), ("fable", "Fable"), ("haiku", "Haiku · fastest")];
const SUB_MODELS: Choices = &[("", "Default"), ("sonnet", "Sonnet"), ("opus", "Opus"), ("fable", "Fable"), ("haiku", "Haiku")];
const EFFORTS: Choices = &[("", "Default"), ("low", "low"), ("medium", "medium"), ("high", "high"), ("xhigh", "xhigh"), ("max", "max")];
const MODES: Choices = &[("auto", "Auto"), ("default", "Ask"), ("acceptEdits", "Accept edits"), ("plan", "Plan only"), ("bypassPermissions", "Bypass")];
const ROLES: Choices = &[("lead", "Lead"), ("dev", "Dev"), ("code_reviewer", "Code reviewer"), ("qa", "QA"), ("security", "Security"), ("custom", "Custom")];
const INTERVALS: Choices = &[("0", "Manual only"), ("15", "Every 15 min"), ("60", "Hourly"), ("360", "Every 6 hours"), ("1440", "Daily")];

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Long,
    Choice(Choices),
    /// A choice stored as a number.
    Number(Choices),
    /// The permission mode, whose choices depend on the harness.
    Mode,
}

const FIELDS: &[(&str, &str, Kind)] = &[
    ("name", "Name", Kind::Text),
    ("title", "Title", Kind::Text),
    ("group", "Group", Kind::Text),
    ("role", "Role", Kind::Choice(ROLES)),
    ("model", "Model", Kind::Choice(MODELS)),
    ("effort", "Effort", Kind::Choice(EFFORTS)),
    ("permission_mode", "Permissions", Kind::Mode),
    ("interval_minutes", "Schedule", Kind::Number(INTERVALS)),
    ("subagent_model", "Subagent model", Kind::Choice(SUB_MODELS)),
    ("prompt", "Instructions", Kind::Long),
    ("personality", "Personality", Kind::Long),
];

fn field_value(agent: &Value, key: &str) -> String {
    match agent.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}

fn label_of(choices: Choices, value: &str) -> String {
    choices.iter().find(|(v, _)| *v == value).map(|(_, l)| l.to_string()).unwrap_or_else(|| if value.is_empty() { "Default".into() } else { value.to_string() })
}

/// Codex runs with no approvals inside its sandbox (backend/src/codex.rs), so an agent on it has two modes: Plan only,
/// and running without asking, which is every other mode it can have saved.
fn on_codex(agent: &Value) -> bool {
    field_value(agent, "harness") == "codex"
}

fn mode_label(agent: &Value) -> String {
    let mode = field_value(agent, "permission_mode");
    if on_codex(agent) && mode != "plan" { "Runs without asking".into() } else { label_of(MODES, &mode) }
}

/// A schedule the list doesn't name, such as one set by an agent: "Every 7 days".
fn every(minutes: i64) -> String {
    match minutes {
        m if m <= 0 => "Manual only".into(),
        m if m % 1440 == 0 => format!("Every {} day{}", m / 1440, if m == 1440 { "" } else { "s" }),
        m if m % 60 == 0 => format!("Every {} hours", m / 60),
        m => format!("Every {m} min"),
    }
}

/// The next (or previous) value of a choice field.
fn cycle(choices: Choices, value: &str, back: bool) -> &'static str {
    let i = choices.iter().position(|(v, _)| *v == value);
    let n = choices.len();
    let next = match (i, back) {
        (None, _) => 0,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    };
    choices[next].0
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Action(usize),
    Field(usize),
    Pending(String),
    Mode,
    Heading(&'static str),
    Tool(&'static str, usize),
    AddTool(&'static str),
    AddMemory,
    Memory(usize),
    File(usize),
    Info(String),
}

impl Row {
    fn selectable(&self) -> bool {
        !matches!(self, Row::Heading(_) | Row::Info(_))
    }
}

enum Editing {
    Field(&'static str),
    Tool(&'static str),
    Memory,
}

pub struct Inspector {
    pub tab: Tab,
    sel: usize,
    editing: Option<(Editing, Composer)>,
    pub memories: Option<Vec<Value>>,
    pub files: Option<Vec<Value>>,
    open_memory: Option<i64>,
    /// On Codex, the last mode the agent had other than Plan only: "Runs without asking" gives it back.
    own_mode: Option<String>,
    /// The request whose rule the last draw showed whole: `a` saves only that one.
    rule_seen: Option<String>,
}

fn strings(agent: &Value, key: &str) -> Vec<String> {
    agent.get(key).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

pub fn pending(perms: &HashMap<String, Value>) -> Vec<&Value> {
    let mut p: Vec<&Value> = perms.values().filter(|p| p.get("status").and_then(|s| s.as_str()) == Some("pending")).collect();
    p.sort_by_key(|p| p.get("created_at").and_then(|c| c.as_str()).unwrap_or("").to_string());
    p
}

/// Whether the agent asked for the rule itself (`request_permission`): allowing it always saves the rule, so there's no
/// Allow once.
pub fn asks_rule(p: &Value) -> bool {
    p.get("source").and_then(|s| s.as_str()) == Some("request")
}

/// Whether there's a rule for `a` to save: Loft sends none with what can only be allowed once.
pub fn has_rule(p: &Value) -> bool {
    p.get("rule").and_then(|r| r.as_str()).is_some_and(|r| !r.trim().is_empty())
}

/// What `a` does: `words`, then the rule it saves, whole, on as many lines as it takes; nothing without a rule. A
/// character that would show as nothing or as a space is written out as its code.
pub fn rule_lines(p: &Value, words: &str, w: usize) -> Vec<String> {
    if !has_rule(p) {
        return vec![];
    }
    let rule = p.get("rule").and_then(|r| r.as_str()).unwrap_or("");
    let blank = |c: char| c != ' ' && (c.is_whitespace() || c.width().unwrap_or(0) == 0 || matches!(c, '\u{2800}' | '\u{115f}' | '\u{3164}' | '\u{ffa0}'));
    let shown: String = rule.chars().map(|c| if blank(c) { format!("\\u{{{:x}}}", c as u32) } else { c.to_string() }).collect();
    wrap(&format!("{words} {shown}"), w)
}

impl Inspector {
    pub fn new() -> Self {
        Self { tab: Tab::Actions, sel: 0, editing: None, memories: None, files: None, open_memory: None, own_mode: None, rule_seen: None }
    }

    /// Takes in the agent as Loft last sent it. Off Codex there's no mode to give back: the user sees and picks all five.
    pub fn see(&mut self, agent: &Value) {
        let mode = field_value(agent, "permission_mode");
        if !on_codex(agent) {
            self.own_mode = None;
        } else if !mode.is_empty() && mode != "plan" {
            self.own_mode = Some(mode);
        }
    }

    /// The next (or previous) permission mode: one of five, or on Codex the other of its two.
    fn cycle_mode(&self, agent: &Value, back: bool) -> Do {
        let mode = field_value(agent, "permission_mode");
        let next = match on_codex(agent) {
            false => cycle(MODES, &mode, back),
            true if mode == "plan" => self.own_mode.as_deref().unwrap_or("auto"),
            true => "plan",
        };
        Do::Patch(json!({ "permission_mode": next }))
    }

    fn rows(&self, agent: &Value, perms: &HashMap<String, Value>) -> Vec<Row> {
        match self.tab {
            Tab::Actions => (0..ACTIONS.len()).map(Row::Action).collect(),
            Tab::Config => (0..FIELDS.len()).map(Row::Field).collect(),
            Tab::Access => {
                let mut rows = Vec::new();
                let p = pending(perms);
                if !p.is_empty() {
                    rows.push(Row::Heading("Waiting for you"));
                    rows.extend(p.iter().map(|p| Row::Pending(p.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string())));
                }
                rows.push(Row::Mode);
                for (key, title) in [("allowed_tools", "Allowed tools"), ("disallowed_tools", "Denied tools")] {
                    rows.push(Row::Heading(title));
                    rows.extend((0..strings(agent, key).len()).map(|i| Row::Tool(key, i)));
                    rows.push(Row::AddTool(key));
                }
                rows
            }
            Tab::Memory => match &self.memories {
                None => vec![Row::Info("Loading…".into())],
                Some(m) => {
                    let mut rows = vec![Row::AddMemory];
                    if m.is_empty() {
                        rows.push(Row::Info("No memories yet.".into()));
                    }
                    rows.extend((0..m.len()).map(Row::Memory));
                    rows
                }
            },
            Tab::Files => {
                let mut rows = vec![Row::Info(agent.get("workspace").and_then(|w| w.as_str()).unwrap_or("").to_string())];
                match &self.files {
                    None => rows.push(Row::Info("Loading…".into())),
                    Some(f) if f.is_empty() => rows.push(Row::Info("The workspace is empty.".into())),
                    Some(f) => rows.extend((0..f.len()).map(Row::File)),
                }
                rows
            }
        }
    }

    fn fix_sel(&mut self, rows: &[Row]) {
        if rows.is_empty() {
            self.sel = 0;
            return;
        }
        self.sel = self.sel.min(rows.len() - 1);
        if !rows[self.sel].selectable() {
            if let Some(i) = (self.sel..rows.len()).chain((0..self.sel).rev()).find(|&i| rows[i].selectable()) {
                self.sel = i;
            }
        }
    }

    fn step(&mut self, rows: &[Row], down: bool) {
        let mut i = self.sel;
        loop {
            let next = if down { i + 1 } else { i.wrapping_sub(1) };
            if next >= rows.len() {
                return;
            }
            i = next;
            if rows[i].selectable() {
                self.sel = i;
                return;
            }
        }
    }

    pub fn set_tab(&mut self, tab: Tab) -> Do {
        self.tab = tab;
        self.sel = 0;
        self.editing = None;
        match tab {
            Tab::Memory if self.memories.is_none() => Do::LoadMemories,
            Tab::Files if self.files.is_none() => Do::LoadFiles,
            _ => Do::Nothing,
        }
    }

    pub fn key(&mut self, k: KeyEvent, agent: &Value, perms: &HashMap<String, Value>) -> Do {
        if let Some((what, c)) = &mut self.editing {
            match k.code {
                KeyCode::Esc => self.editing = None,
                KeyCode::Enter => {
                    let text = c.text.trim().to_string();
                    let done = match what {
                        Editing::Field(key) => Do::Patch(json!({ *key: text })),
                        Editing::Tool(key) if !text.is_empty() => {
                            let mut list = strings(agent, key);
                            if !list.contains(&text) {
                                list.push(text);
                            }
                            Do::Patch(json!({ *key: list }))
                        }
                        Editing::Memory if !text.is_empty() => Do::AddMemory(text),
                        _ => Do::Nothing,
                    };
                    self.editing = None;
                    return done;
                }
                KeyCode::Backspace => c.backspace(),
                KeyCode::Delete => c.delete(),
                KeyCode::Left => c.left(),
                KeyCode::Right => c.right(),
                KeyCode::Home => c.home(),
                KeyCode::End => c.end(),
                KeyCode::Char('w') if k.modifiers.contains(KeyModifiers::CONTROL) => c.delete_word(),
                KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => c.delete_line(),
                KeyCode::Char(ch) if !k.modifiers.contains(KeyModifiers::CONTROL) => c.insert(ch),
                _ => {}
            }
            return Do::Nothing;
        }
        let rows = self.rows(agent, perms);
        self.fix_sel(&rows);
        let tab_index = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
        match k.code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => Do::Unfocus,
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('[') => self.set_tab(TABS[(tab_index + TABS.len() - 1) % TABS.len()].0),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(']') => self.set_tab(TABS[(tab_index + 1) % TABS.len()].0),
            KeyCode::Char(c @ '1'..='5') => self.set_tab(TABS[(c as u8 - b'1') as usize].0),
            KeyCode::Up | KeyCode::Char('k') => {
                self.step(&rows, false);
                Do::Nothing
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.step(&rows, true);
                Do::Nothing
            }
            KeyCode::Char('r') if matches!(self.tab, Tab::Memory | Tab::Files) => {
                if self.tab == Tab::Memory {
                    Do::LoadMemories
                } else {
                    Do::LoadFiles
                }
            }
            code => {
                let Some(row) = rows.get(self.sel).cloned() else { return Do::Nothing };
                self.on_row(row, code, agent, perms)
            }
        }
    }

    fn on_row(&mut self, row: Row, code: KeyCode, agent: &Value, perms: &HashMap<String, Value>) -> Do {
        let activate = matches!(code, KeyCode::Enter | KeyCode::Char(' '));
        let back = matches!(code, KeyCode::Char('-') | KeyCode::Backspace);
        let delete = matches!(code, KeyCode::Char('d') | KeyCode::Delete | KeyCode::Backspace);
        match row {
            Row::Action(i) if activate => action_do(i),
            Row::Field(i) => {
                let (key, _, kind) = FIELDS[i];
                let value = field_value(agent, key);
                match kind {
                    Kind::Choice(c) if activate || back => Do::Patch(json!({ key: cycle(c, &value, back) })),
                    Kind::Number(c) if activate || back => Do::Patch(json!({ key: cycle(c, &value, back).parse::<i64>().unwrap_or(0) })),
                    Kind::Mode if activate || back => self.cycle_mode(agent, back),
                    Kind::Text if activate => {
                        self.editing = Some((Editing::Field(key), Composer::with(&value)));
                        Do::Nothing
                    }
                    Kind::Long if activate || code == KeyCode::Char('e') => Do::Edit(key),
                    _ => Do::Nothing,
                }
            }
            Row::Pending(id) if perms.get(&id).is_some_and(asks_rule) => match code {
                KeyCode::Char('a') if self.rule_seen.as_ref() == Some(&id) => Do::Decide(id, "allow_always"),
                KeyCode::Char('n') => Do::Decide(id, "deny"),
                _ => Do::Nothing,
            },
            Row::Pending(id) => match code {
                KeyCode::Char('y') | KeyCode::Enter => Do::Decide(id, "allow_once"),
                KeyCode::Char('a') if self.rule_seen.as_ref() == Some(&id) => Do::Decide(id, "allow_always"),
                KeyCode::Char('n') => Do::Decide(id, "deny"),
                _ => Do::Nothing,
            },
            Row::Mode if activate || back => self.cycle_mode(agent, back),
            Row::Tool(key, i) if delete => {
                let mut list = strings(agent, key);
                if i < list.len() {
                    list.remove(i);
                }
                Do::Patch(json!({ key: list }))
            }
            Row::AddTool(key) if activate => {
                self.editing = Some((Editing::Tool(key), Composer::default()));
                Do::Nothing
            }
            Row::AddMemory if activate => {
                self.editing = Some((Editing::Memory, Composer::default()));
                Do::Nothing
            }
            Row::Memory(i) => {
                let Some(m) = self.memories.as_ref().and_then(|m| m.get(i)) else { return Do::Nothing };
                let id = m.get("id").and_then(|x| x.as_i64()).unwrap_or(0);
                if activate {
                    self.open_memory = if self.open_memory == Some(id) { None } else { Some(id) };
                    Do::Nothing
                } else if delete {
                    Do::DeleteMemory(id, m.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string())
                } else {
                    Do::Nothing
                }
            }
            _ => Do::Nothing,
        }
    }

    /// `asks`: when the selected row is a permission to answer, whether it's a request for a rule, which `y` doesn't
    /// allow. `a` is offered only when the rule shows whole.
    pub fn hints(&self, asks: Option<bool>) -> &'static str {
        if self.editing.is_some() {
            return "enter save · esc cancel";
        }
        match self.tab {
            Tab::Actions => "↑↓ choose · enter run · ←→ tabs · tab back to chat",
            Tab::Config => "enter change · - previous · ←→ tabs · tab back to chat",
            Tab::Access => match (asks, self.rule_seen.is_some()) {
                (Some(true), false) => "n deny · ↑↓ choose · ←→ tabs",
                (Some(true), true) => "a always allow · n deny · ↑↓ choose · ←→ tabs",
                (Some(false), false) => "y allow once · n deny · ↑↓ choose · ←→ tabs",
                (Some(false), true) => "y allow once · a always · n deny · ↑↓ choose · ←→ tabs",
                (None, _) => "y allow · a always · n deny · enter change · d remove",
            },
            Tab::Memory => "enter open · d forget · r reload · ←→ tabs",
            Tab::Files => "r reload · ←→ tabs · tab back to chat",
        }
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect, agent: &Value, perms: &HashMap<String, Value>, focused: bool) {
        let border = if focused { Color::Cyan } else { DIM };
        let block = Block::default().borders(Borders::LEFT).border_style(Style::new().fg(border));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let w = inner.width.saturating_sub(2) as usize;
        let mut lines: Vec<Line> = Vec::new();

        let mut tabs = vec![Span::raw(" ")];
        let pending_count = pending(perms).len();
        for (t, name) in TABS {
            let style = if t == self.tab { Style::new().fg(Color::Black).bg(if focused { Color::Cyan } else { Color::Gray }) } else { Style::new().fg(DIM) };
            let label = if t == Tab::Access && pending_count > 0 { format!(" {name} {pending_count} ") } else { format!(" {name} ") };
            tabs.push(Span::styled(label, style));
        }
        lines.push(Line::from(tabs));
        lines.push(Line::default());

        let rows = self.rows(agent, perms);
        self.fix_sel(&rows);
        let mut sel_line = 0;
        // Where the selected permission's answers end, whose they are, and whether its rule is among them.
        let mut answers: Option<(usize, &Value, bool)> = None;
        let hint_h = 2u16;
        let body_h = inner.height.saturating_sub(hint_h) as usize;
        for (i, row) in rows.iter().enumerate() {
            let selected = focused && i == self.sel;
            if i == self.sel {
                sel_line = lines.len();
            }
            let mark = if selected { "▸ " } else { "  " };
            let hi = |s: Style| if selected { s.add_modifier(Modifier::BOLD) } else { s };
            match row {
                Row::Action(a) => {
                    lines.push(Line::styled(format!(" {mark}{}", ACTIONS[*a].0), hi(Style::new())));
                    if selected {
                        for l in wrap(ACTIONS[*a].1, w.saturating_sub(4)) {
                            lines.push(Line::styled(format!("     {l}"), Style::new().fg(DIM)));
                        }
                    }
                }
                Row::Field(fi) => {
                    let (key, label, kind) = FIELDS[*fi];
                    let value = field_value(agent, key);
                    let shown = match kind {
                        Kind::Choice(c) => label_of(c, &value),
                        Kind::Number(c) => match c.iter().find(|(v, _)| *v == value) {
                            Some((_, l)) => l.to_string(),
                            None => every(value.parse().unwrap_or(0)),
                        },
                        Kind::Mode => mode_label(agent),
                        Kind::Text | Kind::Long => {
                            let first = value.lines().next().unwrap_or("").to_string();
                            if first.is_empty() { "—".into() } else { first }
                        }
                    };
                    lines.push(Line::styled(format!(" {mark}{label}"), Style::new().fg(DIM)));
                    match &self.editing {
                        Some((Editing::Field(k), c)) if *k == key => lines.push(edit_line(c, w)),
                        _ => lines.push(Line::styled(format!("     {}", clip(&shown, w.saturating_sub(4))), hi(Style::new()))),
                    }
                    if selected && matches!(kind, Kind::Long) {
                        lines.push(Line::styled("     enter edits in $EDITOR", Style::new().fg(DIM)));
                    }
                }
                Row::Heading(h) => {
                    if lines.len() > 2 {
                        lines.push(Line::default());
                    }
                    lines.push(Line::styled(format!("  {h}"), Style::new().fg(DIM).add_modifier(Modifier::BOLD)));
                }
                Row::Info(t) => {
                    for l in wrap(t, w.saturating_sub(2)) {
                        lines.push(Line::styled(format!("  {l}"), Style::new().fg(DIM)));
                    }
                }
                Row::Pending(id) => {
                    if let Some(p) = perms.get(id) {
                        let tool = p.get("tool_name").and_then(|t| t.as_str()).unwrap_or("");
                        lines.push(Line::styled(format!(" {mark}⚠ {tool}"), hi(Style::new().fg(WARN))));
                        for l in wrap(&input_summary(p.get("input")), w.saturating_sub(4)).into_iter().take(if selected { 8 } else { 2 }) {
                            lines.push(Line::styled(format!("     {l}"), Style::new().fg(DIM)));
                        }
                        if selected {
                            let mut rule = rule_lines(p, "a always allow", w.saturating_sub(4));
                            // A blocked tool call has other answers: a rule too long to show with them is left out.
                            if !asks_rule(p) && lines.len() - sel_line + rule.len() + 1 > body_h {
                                rule.clear();
                            }
                            let ruled = !rule.is_empty();
                            for l in rule {
                                lines.push(Line::styled(format!("     {l}"), Style::new().fg(WARN)));
                            }
                            lines.push(Line::styled(if asks_rule(p) { "     n deny" } else { "     y allow once · n deny" }, Style::new().fg(WARN)));
                            answers = Some((lines.len(), p, ruled));
                        }
                    }
                }
                Row::Mode => {
                    lines.push(Line::styled(format!(" {mark}Permission mode"), Style::new().fg(DIM)));
                    lines.push(Line::styled(format!("     {}", mode_label(agent)), hi(Style::new())));
                }
                Row::Tool(key, ti) => {
                    let t = strings(agent, key).get(*ti).cloned().unwrap_or_default();
                    let color = if *key == "allowed_tools" { AGENT } else { BAD };
                    lines.push(Line::styled(format!(" {mark}{}", clip(&t, w.saturating_sub(3))), hi(Style::new().fg(color))));
                }
                Row::AddTool(key) => match &self.editing {
                    Some((Editing::Tool(k), c)) if k == key => lines.push(edit_line(c, w)),
                    _ => lines.push(Line::styled(format!(" {mark}+ add a rule, e.g. Bash(npm *)"), hi(Style::new().fg(DIM)))),
                },
                Row::AddMemory => match &self.editing {
                    Some((Editing::Memory, c)) => lines.push(edit_line(c, w)),
                    _ => lines.push(Line::styled(format!(" {mark}+ remember something"), hi(Style::new().fg(DIM)))),
                },
                Row::Memory(mi) => {
                    let Some(m) = self.memories.as_ref().and_then(|m| m.get(*mi)) else { continue };
                    let title = m.get("title").and_then(|t| t.as_str()).unwrap_or("");
                    lines.push(Line::styled(format!(" {mark}{}", clip(title, w.saturating_sub(3))), hi(Style::new())));
                    let id = m.get("id").and_then(|x| x.as_i64());
                    if id.is_some() && id == self.open_memory {
                        let body = m.get("content").and_then(|t| t.as_str()).unwrap_or("");
                        for l in wrap(if body.is_empty() { "(no body)" } else { body }, w.saturating_sub(4)) {
                            lines.push(Line::styled(format!("     {l}"), Style::new().fg(DIM)));
                        }
                        lines.push(Line::styled(format!("     {}", util::ago(m.get("created_at").and_then(|c| c.as_str()).unwrap_or(""))), Style::new().fg(DIM)));
                    }
                }
                Row::File(fi) => {
                    let Some(e) = self.files.as_ref().and_then(|v| v.get(*fi)) else { continue };
                    let path = e.get("path").and_then(|p| p.as_str()).unwrap_or("");
                    let depth = e.get("depth").and_then(|d| d.as_u64()).unwrap_or(0) as usize;
                    let dir = e.get("dir").and_then(|d| d.as_bool()) == Some(true);
                    let repo = e.get("is_repo").and_then(|d| d.as_bool()) == Some(true);
                    let name = path.rsplit('/').next().unwrap_or(path);
                    let size = e.get("size").and_then(|s| s.as_f64()).filter(|_| !dir).map(util::bytes).unwrap_or_default();
                    let icon = if repo { "⎇ " } else if dir { "▸ " } else { "  " };
                    let left = format!(" {}{}{icon}{name}", if selected { "›" } else { " " }, "  ".repeat(depth));
                    let pad = w.saturating_sub(left.chars().count() + size.len());
                    lines.push(Line::from(vec![
                        Span::styled(clip(&left, w.saturating_sub(size.len() + 1)), if dir { Style::new().fg(Color::Blue) } else { Style::new() }),
                        Span::styled(format!("{}{size}", " ".repeat(pad)), Style::new().fg(DIM)),
                    ]));
                }
            }
        }
        let mut skip = sel_line.saturating_sub(body_h.saturating_sub(4));
        let asks = answers.map(|(_, p, _)| asks_rule(p));
        self.rule_seen = None;
        if let Some((end, p, ruled)) = answers {
            // The rule shows down to its end, or `a` doesn't save it.
            skip = skip.max(end.saturating_sub(body_h)).min(sel_line);
            if end - skip <= body_h {
                self.rule_seen = p.get("id").and_then(|i| i.as_str()).filter(|_| ruled).map(str::to_string);
            } else if body_h > 0 {
                let words = if asks_rule(p) { "Too long to show here: allow it on the web" } else { "y allow once · n deny" };
                let why = wrap(words, w.saturating_sub(4));
                lines.truncate(skip + body_h.saturating_sub(why.len()));
                lines.extend(why.into_iter().map(|l| Line::styled(format!("     {l}"), Style::new().fg(WARN))));
            }
        }
        let body: Vec<Line> = lines.into_iter().skip(skip).collect();
        f.render_widget(Paragraph::new(body), Rect { height: inner.height.saturating_sub(hint_h), ..inner });
        let hints = Rect { y: inner.y + inner.height.saturating_sub(hint_h), height: hint_h, ..inner };
        let text: Vec<Line> = wrap(if focused { self.hints(asks) } else { "tab or ctrl+s to use the sidebar" }, w).into_iter().map(|l| Line::styled(format!(" {l}"), Style::new().fg(DIM))).collect();
        f.render_widget(Paragraph::new(text), hints);
    }
}

fn edit_line(c: &Composer, w: usize) -> Line<'static> {
    let (rows, _) = c.layout(w.saturating_sub(6));
    let last = rows.last().cloned().unwrap_or_default();
    Line::from(vec![Span::styled("   ✎ ", Style::new().fg(Color::Cyan)), Span::raw(last), Span::styled("▏", Style::new().fg(Color::Cyan))])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent { code, modifiers: KeyModifiers::NONE, kind: KeyEventKind::Press, state: crossterm::event::KeyEventState::NONE }
    }

    #[test]
    fn cycles_choices_both_ways() {
        assert_eq!(cycle(MODELS, "sonnet", false), "opus");
        assert_eq!(cycle(MODELS, "sonnet", true), "haiku");
        assert_eq!(cycle(EFFORTS, "unknown", false), "");
        assert_eq!(every(10080), "Every 7 days");
        assert_eq!(every(120), "Every 2 hours");
    }

    #[test]
    fn config_changes_go_out_as_patches() {
        let agent = json!({"model":"sonnet","interval_minutes":60,"allowed_tools":["Bash"],"disallowed_tools":[]});
        let perms = HashMap::new();
        let mut i = Inspector::new();
        i.set_tab(Tab::Config);
        // Down to Model (row 4).
        for _ in 0..4 {
            i.key(key(KeyCode::Down), &agent, &perms);
        }
        assert_eq!(i.key(key(KeyCode::Enter), &agent, &perms), Do::Patch(json!({"model":"opus"})));
        for _ in 0..3 {
            i.key(key(KeyCode::Down), &agent, &perms);
        }
        assert_eq!(i.key(key(KeyCode::Enter), &agent, &perms), Do::Patch(json!({"interval_minutes":360})));
    }

    #[test]
    fn answers_and_edits_access() {
        let agent = json!({"allowed_tools":["Bash","WebFetch"],"disallowed_tools":[]});
        let perms = HashMap::from([("p1".to_string(), json!({"id":"p1","status":"pending","tool_name":"Bash","rule":"Bash(ls *)","input":{"command":"ls"}}))]);
        let mut i = Inspector::new();
        i.set_tab(Tab::Access);
        screen(&mut i, 50, 30, &perms);
        assert_eq!(i.key(key(KeyCode::Char('a')), &agent, &perms), Do::Decide("p1".into(), "allow_always"));
        // Pending, Mode, then the first allowed tool.
        i.key(key(KeyCode::Down), &agent, &perms);
        i.key(key(KeyCode::Down), &agent, &perms);
        assert_eq!(i.key(key(KeyCode::Char('d')), &agent, &perms), Do::Patch(json!({"allowed_tools":["WebFetch"]})));
    }

    fn screen(i: &mut Inspector, w: u16, h: u16, perms: &HashMap<String, Value>) -> String {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        t.draw(|f| i.draw(f, f.area(), &agent("claude", "default"), perms, true)).unwrap();
        t.backend().to_string()
    }

    fn asked(source: &str, rule: &str) -> HashMap<String, Value> {
        HashMap::from([("p1".to_string(), json!({"id":"p1","status":"pending","source":source,"tool_name":rule,"rule":rule,"input":{}}))])
    }

    #[test]
    fn a_request_for_a_rule_is_always_allowed_or_denied_never_once() {
        let a = agent("claude", "default");
        let mut i = Inspector::new();
        i.set_tab(Tab::Access);
        let perms = asked("request", "Bash(npm *)");
        let s = screen(&mut i, 50, 30, &perms);
        assert!(s.contains("a always allow Bash(npm *)") && s.contains("n deny"), "{s}");
        assert!(!s.contains("once") && !s.contains("y allow"), "{s}");
        for code in [KeyCode::Char('y'), KeyCode::Enter] {
            assert_eq!(i.key(key(code), &a, &perms), Do::Nothing, "{code:?}");
        }
        assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Decide("p1".into(), "allow_always"));
        assert_eq!(i.key(key(KeyCode::Char('n')), &a, &perms), Do::Decide("p1".into(), "deny"));

        // A blocked tool call keeps its three answers.
        let perms = asked("prompt", "Bash");
        let s = screen(&mut i, 50, 30, &perms);
        assert!(s.contains("a always allow Bash") && s.contains("y allow once · n deny"), "{s}");
        for code in [KeyCode::Char('y'), KeyCode::Enter] {
            assert_eq!(i.key(key(code), &a, &perms), Do::Decide("p1".into(), "allow_once"));
        }
    }

    #[test]
    fn a_saves_only_a_rule_the_screen_shows_whole() {
        let a = agent("claude", "default");
        let mut i = Inspector::new();
        i.set_tab(Tab::Access);
        let long = format!("Bash({}END *)", "make-it-long ".repeat(20));
        let perms = asked("request", &long);
        let s = screen(&mut i, 50, 30, &perms);
        assert!(s.contains("END *)"), "wrapped, not cut: {s}");
        assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Decide("p1".into(), "allow_always"));
        let s = screen(&mut i, 50, 9, &perms);
        assert!(!s.contains("END *)") && s.contains("Too long to show here: allow it on the web"), "{s}");
        assert!(!s.contains("a always allow · n deny") && s.contains("n deny · ↑↓ choose"), "the keys don't offer a: {s}");
        // Narrow, the sentence wraps: where to allow it is never cut.
        let s = screen(&mut i, 34, 9, &perms);
        assert!(s.contains("Too long to show here") && s.contains("on the web"), "{s}");
        assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Nothing);
        assert_eq!(i.key(key(KeyCode::Char('n')), &a, &perms), Do::Decide("p1".into(), "deny"));

        let hidden = json!({"rule":"Bash(ls\u{200b}\u{202e}\n\u{3164}*)"});
        assert_eq!(rule_lines(&hidden, "a", 80), ["a Bash(ls\\u{200b}\\u{202e}\\u{a}\\u{3164}*)"]);
    }

    #[test]
    fn a_blocked_call_shows_the_rule_a_saves_or_doesnt_offer_a() {
        let a = agent("claude", "default");
        let ask = |rule: &str| HashMap::from([("p1".to_string(), json!({"id":"p1","status":"pending","source":"prompt","tool_name":"Bash","rule":rule,"input":{"command":"git status"}}))]);
        let long = format!("Bash({}END *)", "make-it-long ".repeat(200));
        // The narrowest sidebar and the widest.
        for w in [36, 56] {
            let mut i = Inspector::new();
            i.set_tab(Tab::Access);
            let perms = ask("Bash(git *)");
            assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Nothing, "{w}: not drawn yet");
            let s = screen(&mut i, w, 24, &perms);
            assert!(s.contains("a always allow Bash(git *)") && s.contains("y allow once · n deny"), "{s}");
            assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Decide("p1".into(), "allow_always"));

            for rule in [long.as_str(), "", " "] {
                let perms = ask(rule);
                let s = screen(&mut i, w, 24, &perms);
                assert!(s.contains("git status") && s.contains("y allow once · n deny") && s.contains("Actions") && s.contains("Permission mode"), "{s}");
                assert!(!s.contains("always") && !s.contains("make-it-long"), "neither the card nor the keys offer a: {s}");
                assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Nothing);
                assert_eq!(i.key(key(KeyCode::Char('y')), &a, &perms), Do::Decide("p1".into(), "allow_once"));
                assert_eq!(i.key(key(KeyCode::Char('n')), &a, &perms), Do::Decide("p1".into(), "deny"));
            }
        }

        // Too short even for the command: its answers still show, and the rule isn't saved.
        let mut i = Inspector::new();
        i.set_tab(Tab::Access);
        let mut perms = ask("Bash(git *)");
        perms.get_mut("p1").unwrap()["input"]["command"] = json!("git status\n".repeat(6));
        let s = screen(&mut i, 36, 7, &perms);
        assert!(s.contains("Bash") && s.contains("y allow once · n deny") && !s.contains("always"), "{s}");
        assert_eq!(i.key(key(KeyCode::Char('a')), &a, &perms), Do::Nothing);
    }

    #[test]
    fn opening_memory_asks_to_load_it_once() {
        let mut i = Inspector::new();
        assert_eq!(i.set_tab(Tab::Memory), Do::LoadMemories);
        i.memories = Some(vec![]);
        assert_eq!(i.set_tab(Tab::Memory), Do::Nothing);
    }

    /// The two places that show and change the permission mode: Access's line and Config's Permissions field.
    const PLACES: [(Tab, usize); 2] = [(Tab::Access, 0), (Tab::Config, 6)];

    fn agent(harness: &str, mode: &str) -> Value {
        json!({"harness":harness,"permission_mode":mode,"model":"opus","allowed_tools":[],"disallowed_tools":[]})
    }

    /// An inspector on that place's row, with the agent already seen.
    fn at((tab, row): (Tab, usize), agent: &Value) -> Inspector {
        let mut i = Inspector::new();
        i.see(agent);
        i.set_tab(tab);
        for _ in 0..row {
            i.key(key(KeyCode::Down), agent, &HashMap::new());
        }
        i
    }

    /// The mode a key asks Loft to save.
    fn picks(i: &mut Inspector, code: KeyCode, agent: &Value) -> String {
        match i.key(key(code), agent, &HashMap::new()) {
            Do::Patch(p) if p.as_object().is_some_and(|o| o.len() == 1) => field_value(&p, "permission_mode"),
            d => panic!("{d:?}"),
        }
    }

    /// The mode on screen: the line under the place's label, in the narrowest sidebar.
    fn shown(i: &mut Inspector, agent: &Value) -> String {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(36, 40)).unwrap();
        t.draw(|f| i.draw(f, f.area(), agent, &HashMap::new(), true)).unwrap();
        let cells = t.backend().buffer().content();
        let lines: Vec<String> = cells.chunks(36).map(|l| l.iter().map(|c| c.symbol()).collect::<String>().trim_matches(['│', '▸', ' ']).to_string()).collect();
        let label = if i.tab == Tab::Access { "Permission mode" } else { "Permissions" };
        lines[lines.iter().position(|l| l == label).unwrap() + 1].clone()
    }

    #[test]
    fn codex_shows_and_offers_only_its_two_modes() {
        for place in PLACES {
            for mode in ["auto", "default", "acceptEdits", "bypassPermissions"] {
                let (runs, plan) = (agent("codex", mode), agent("codex", "plan"));
                let mut i = at(place, &runs);
                assert_eq!(shown(&mut i, &runs), "Runs without asking", "{mode}");
                // Both ways it goes to Plan only, and from there back to the agent's own mode.
                for code in [KeyCode::Enter, KeyCode::Char('-')] {
                    assert_eq!(picks(&mut i, code, &runs), "plan", "{mode}");
                    i.see(&plan);
                    assert_eq!(shown(&mut i, &plan), "Plan only");
                    assert_eq!(picks(&mut i, code, &plan), mode);
                    i.see(&runs);
                }
            }
        }
    }

    #[test]
    fn codex_runs_as_auto_when_only_plan_is_known() {
        let plan = agent("codex", "plan");
        for place in PLACES {
            for code in [KeyCode::Enter, KeyCode::Char('-')] {
                assert_eq!(picks(&mut at(place, &plan), code, &plan), "auto");
            }
        }
        // A mode the agent left while on Claude Code isn't one to give back.
        let mut i = at(PLACES[0], &agent("claude", "bypassPermissions"));
        i.see(&agent("claude", "plan"));
        i.see(&plan);
        assert_eq!(picks(&mut i, KeyCode::Enter, &plan), "auto");
    }

    #[test]
    fn codex_gives_back_the_last_mode_it_had_there() {
        let on = |modes: &[(&str, &str)]| {
            let mut i = at(PLACES[0], &agent("codex", "bypassPermissions"));
            for (harness, mode) in modes {
                i.see(&agent(harness, mode));
            }
            picks(&mut i, KeyCode::Enter, &agent("codex", "plan"))
        };
        assert_eq!(on(&[("codex", "default"), ("codex", "plan")]), "default", "changed on the web");
        assert_eq!(on(&[("claude", "default"), ("claude", "plan"), ("codex", "plan")]), "auto", "left Codex");
    }

    #[test]
    fn another_field_leaves_the_mode_saved_on_codex_alone() {
        let a = agent("codex", "default");
        for tab in [Tab::Access, Tab::Config] {
            assert_eq!(at(PLACES[0], &a).set_tab(tab), Do::Nothing);
        }
        // Effort, the field above Permissions.
        let mut i = at((Tab::Config, 5), &a);
        assert_eq!(i.key(key(KeyCode::Enter), &a, &HashMap::new()), Do::Patch(json!({"effort":"low"})));
    }

    #[test]
    fn claude_code_and_an_unnamed_harness_keep_the_five_modes() {
        let unnamed = json!({"allowed_tools":[],"disallowed_tools":[]});
        for place in PLACES {
            for base in [agent("claude", ""), unnamed.clone()] {
                for (n, (mode, label)) in MODES.iter().enumerate() {
                    let mut a = base.clone();
                    a["permission_mode"] = json!(mode);
                    let mut i = at(place, &a);
                    assert_eq!(shown(&mut i, &a), *label);
                    assert_eq!(picks(&mut i, KeyCode::Enter, &a), MODES[(n + 1) % 5].0);
                    assert_eq!(picks(&mut i, KeyCode::Char('-'), &a), MODES[(n + 4) % 5].0);
                }
            }
        }
    }
}
