//! Loft CI (ADR 0012): Loft runs a project's CI recipe itself, on the machine it runs on, and records each CI run for
//! the exact content of the code and the recipe it ran.
//!
//! - **The CI recipe** is `loft-ci.toml` at the root of the project's repo, read from its base branch (the
//!   `base_branch` Project setting, else the repo's default branch): `[[prepare]]` commands (install dependencies,
//!   start services) apart from `[[check]]` commands (lint, types, tests), each with a `name`, the `run` it runs and a
//!   `timeout`. A project without the file has no Loft CI. docs/loft-ci.md documents the format.
//! - **The checkout** is Loft's own clone of the project, in `loft-ci/checkouts/` next to the agents' workspaces
//!   folder: never inside the user's projects or an agent's workspace ([`place_problem`]). It is fetched from the
//!   project folder's `origin` (with Loft's GitHub token for a GitHub repo), and checked out at the exact commit of
//!   each CI run. Build output it ignores (`node_modules/`, `target/`) stays from one run to the next.
//! - **A CI run** runs the prepare commands one after the other, stopping at the first that fails, then every check
//!   command, each in Git Bash on Windows and bash elsewhere, with its output in a log file of its own
//!   (`loft-ci/logs/<run>/`). It is recorded (the `ci_runs` table) for a hash of the commit's tree and the recipe's
//!   text: asking for a content that already has a green CI run returns that one instead of running again, whatever
//!   commit it came from. One CI run runs at a time in a Loft; the others wait their turn.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiError, ApiResult};
use crate::state::AppState;

/// The CI recipe's file, at the root of the project's repo.
pub const RECIPE_FILE: &str = "loft-ci.toml";

/// Loft CI's folder, next to the agents' workspaces folder.
const FOLDER: &str = "loft-ci";

/// The longest a command's `timeout` may be.
const MAX_TIMEOUT: u64 = 24 * 60 * 60;

/// The largest recipe Loft reads.
const MAX_RECIPE: usize = 64 * 1024;

/// How much of a command's log the API returns: its end.
const LOG_TAIL: u64 = 1024 * 1024;

/// A project's CI recipe, as Loft read and checked it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub prepare: Vec<Step>,
    pub check: Vec<Step>,
}

/// One command of a recipe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub name: String,
    pub run: String,
    /// As the recipe writes it (`10m`).
    pub timeout: String,
    pub timeout_secs: u64,
}

/// The recipe's file as written: unknown keys are refused, so a typo (`timout`) says so instead of being ignored.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeFile {
    #[serde(default)]
    prepare: Vec<StepFile>,
    #[serde(default)]
    check: Vec<StepFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepFile {
    name: String,
    run: String,
    timeout: String,
}

/// Reads a CI recipe: Err says what's wrong with it.
pub fn parse(text: &str) -> Result<Recipe, String> {
    let file: RecipeFile = toml::from_str(text).map_err(|e| e.to_string().trim().to_string())?;
    if file.check.is_empty() {
        return Err("it has no `[[check]]` command: add at least one".into());
    }
    let mut names: Vec<String> = vec![];
    let mut steps = |phase: &str, list: Vec<StepFile>| -> Result<Vec<Step>, String> {
        list.into_iter()
            .map(|s| {
                let name = s.name.trim().to_string();
                if name.is_empty() {
                    return Err(format!("a `[[{phase}]]` command has an empty `name`"));
                }
                if names.contains(&name) {
                    return Err(format!("two commands are named `{name}`: each needs a name of its own"));
                }
                names.push(name.clone());
                if s.run.trim().is_empty() {
                    return Err(format!("`{name}` has an empty `run`"));
                }
                let timeout = s.timeout.trim().to_string();
                let timeout_secs = duration_secs(&timeout).ok_or_else(|| format!("`{name}` has the timeout `{timeout}`, which isn't a duration like `90s`, `10m` or `1h30m`"))?;
                if timeout_secs > MAX_TIMEOUT {
                    return Err(format!("`{name}` has the timeout `{timeout}`, over the 24h a command may take"));
                }
                Ok(Step { name, run: s.run, timeout, timeout_secs })
            })
            .collect()
    };
    let prepare = steps("prepare", file.prepare)?;
    let check = steps("check", file.check)?;
    Ok(Recipe { prepare, check })
}

/// Seconds in a duration written as numbers with `h`, `m` or `s` (`90s`, `10m`, `1h30m`), none of them repeated;
/// None for anything else, or nothing at all.
fn duration_secs(s: &str) -> Option<u64> {
    let (mut total, mut number, mut seen) = (0u64, String::new(), String::new());
    for c in s.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        if number.is_empty() || seen.contains(c) {
            return None;
        }
        seen.push(c);
        total = total.checked_add(number.parse::<u64>().ok()?.checked_mul(unit)?)?;
        number.clear();
    }
    (number.is_empty() && total > 0).then_some(total)
}

/// One CI run, as recorded.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CiRun {
    pub id: String,
    pub project: String,
    /// The commit asked for, and its tree.
    pub sha: String,
    pub tree: String,
    /// What the run is recorded for: a hash of the tree and the recipe's text.
    pub content: String,
    /// The branch the recipe was read from.
    pub branch: String,
    /// `queued` (waiting for its turn), `running`, `passed`, `failed` (a command failed or timed out) or `error`
    /// (Loft couldn't run it: `error` says why).
    pub state: String,
    pub error: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub duration_ms: Option<u64>,
    pub commands: Vec<CommandRun>,
}

/// One command of a CI run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandRun {
    /// `prepare` or `check`.
    pub phase: String,
    pub name: String,
    pub run: String,
    pub timeout: String,
    pub timeout_secs: u64,
    /// `waiting`, `running`, `passed`, `failed`, `timed_out` or `skipped` (a prepare command failed before it).
    pub state: String,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
}

/// What Loft CI keeps while Loft runs: one CI run at a time, one git command at a time in each checkout.
#[derive(Default)]
pub struct Ci {
    /// Held by the CI run that is running.
    turn: tokio::sync::Mutex<()>,
    /// Held while a request looks for a CI run of its content and records a new one, so two requests for the same
    /// content make one.
    record: tokio::sync::Mutex<()>,
    checkouts: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl Ci {
    fn checkout_lock(&self, dir: &Path) -> Arc<tokio::sync::Mutex<()>> {
        self.checkouts.lock().unwrap_or_else(|e| e.into_inner()).entry(dir.to_path_buf()).or_default().clone()
    }
}

/// Loft CI's folder: next to the agents' workspaces folder, in Loft's data folder.
pub fn root(state: &AppState) -> PathBuf {
    let storage = &state.cfg.storage_dir;
    storage.parent().unwrap_or(storage).join(FOLDER)
}

/// The Loft CI checkout of `project`.
pub fn checkout_dir(state: &AppState, project: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    let name: String = project.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let hash: String = Sha256::digest(project).iter().take(4).map(|b| format!("{b:02x}")).collect();
    root(state).join("checkouts").join(format!("{name}-{hash}"))
}

fn logs_dir(state: &AppState, run: &str) -> PathBuf {
    root(state).join("logs").join(run)
}

/// Why Loft CI may not use the folder `dir`, if it may not: it is a symlink, or inside the agents' workspaces, a git
/// repo in the projects folder (one of the user's projects) or Loft's own checkout, or the projects folder itself
/// (unless that is the home folder or above it, as the data folder then is). Read at its real path, so a symlink an
/// agent planted on the way (agents can write in the data folder) can't point it anywhere else.
pub fn place_problem(state: &AppState, dir: &Path) -> Option<String> {
    if std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Some(format!("{} is a symlink", dir.display()));
    }
    let real = real_path(dir);
    let real_of = |p: &Path| real_path(p);
    if crate::sys::within(&real, &real_of(&state.cfg.storage_dir)) {
        return Some(format!("{} is inside the agents' workspaces", real.display()));
    }
    let projects = real_of(&state.settings.boot().projects_dir);
    let loft = real_of(&state.cfg.root);
    let held = |repo: &Path| crate::sys::within(repo, &projects) || crate::sys::within(repo, &loft);
    if let Some(repo) = real.ancestors().skip(1).find(|a| a.join(".git").exists() && held(a)) {
        return Some(format!("{} is inside the git repo {}", real.display(), repo.display()));
    }
    let home = dirs::home_dir().map(|h| real_of(&h));
    if crate::sys::within(&real, &projects) && !home.is_some_and(|h| crate::sys::within(&h, &projects)) {
        return Some(format!("{} is inside the projects folder", real.display()));
    }
    None
}

/// `dir` at its real path: its nearest folder that exists resolved (symlinks too), with the rest after it.
fn real_path(dir: &Path) -> PathBuf {
    let mut rest = vec![];
    let mut at = dir;
    loop {
        if let Ok(real) = crate::sys::canonical(at) {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (at.file_name(), at.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => return dir.to_path_buf(),
        }
    }
}

/// Why a project can't have a CI run or show its recipe.
#[derive(Debug)]
pub enum Refusal {
    /// The project has no recipe on its base branch, so no Loft CI.
    NoRecipe(String),
    /// Its recipe isn't one.
    Invalid(String),
    /// What was asked for isn't right (no such project, no such commit).
    Bad(String),
    /// Loft couldn't do it (git failed, a folder couldn't be made).
    Failed(String),
}

impl Refusal {
    /// What it says.
    pub fn message(self) -> String {
        match self {
            Refusal::NoRecipe(m) | Refusal::Invalid(m) | Refusal::Bad(m) | Refusal::Failed(m) => m,
        }
    }
}

impl From<Refusal> for ApiError {
    fn from(r: Refusal) -> Self {
        match r {
            Refusal::NoRecipe(m) => ApiError(StatusCode::NOT_FOUND, m),
            Refusal::Invalid(m) => ApiError(StatusCode::UNPROCESSABLE_ENTITY, m),
            Refusal::Bad(m) => ApiError(StatusCode::BAD_REQUEST, m),
            Refusal::Failed(m) => ApiError(StatusCode::INTERNAL_SERVER_ERROR, m),
        }
    }
}

/// Where the checkout fetches from: the project folder's `origin`, through `https` with Loft's token when it is on
/// GitHub and Loft has one.
struct Remote {
    url: String,
    token: Option<String>,
}

/// Runs git in Loft's checkout `dir` with [`crate::repos::SAFE_GIT`], never prompting, with the token for github.com
/// in the environment (so it never shows in the process list or lands in the checkout's config): its trimmed output,
/// or what git said.
async fn git(dir: &Path, remote: &Remote, args: &[&str]) -> Result<String, String> {
    let mut cmd = crate::sys::async_command("git");
    cmd.arg("-C").arg(dir).args(crate::repos::SAFE_GIT).args(args).env("GIT_TERMINAL_PROMPT", "0");
    if let Some(token) = &remote.token {
        use base64::Engine;
        let auth = base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
        cmd.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
            .env("GIT_CONFIG_VALUE_0", format!("AUTHORIZATION: basic {auth}"));
    }
    let out = cmd.output().await.map_err(|e| format!("couldn't run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Whether `project` has Loft CI, as cheaply as Loft can tell, so a project without a recipe never gets a checkout: for
/// a repo on GitHub, whether GitHub has the recipe on its base branch; for any other, by reading it in Loft's checkout.
/// A recipe that isn't valid counts, since asking for a CI run says what is wrong with it. No without a project folder
/// with an `origin`. Err when Loft can't tell.
pub async fn is_on(state: &AppState, project: &str) -> Result<bool, String> {
    let project = match crate::repos::project_name(project) {
        Ok(p) if !p.is_empty() => p,
        _ => return Ok(false),
    };
    let remote = match remote_of(state, &project).await {
        Ok(r) => r,
        Err(Refusal::Bad(_)) => return Ok(false),
        Err(e) => return Err(e.message()),
    };
    if let Some(slug) = crate::repos::github_slug(&remote.url) {
        let at = crate::project_settings::base_branch(state, &project).map(|b| format!("?ref={}", crate::workflows::encode(&b))).unwrap_or_default();
        return match crate::github::get(state, &format!("/repos/{slug}/contents/{RECIPE_FILE}{at}")).await {
            Ok(f) => Ok(f.is_object()),
            Err(e) if crate::github::is_gone(&e) => Ok(false),
            Err(e) => Err(format!("Couldn't read {RECIPE_FILE} of {slug} on GitHub: {e}")),
        };
    }
    match read_recipe(state, &project).await {
        Ok(_) | Err(Refusal::Invalid(_)) => Ok(true),
        Err(Refusal::NoRecipe(_) | Refusal::Bad(_)) => Ok(false),
        Err(Refusal::Failed(e)) => Err(e),
    }
}

/// The project folder's `origin`, as the checkout fetches it.
async fn remote_of(state: &AppState, project: &str) -> Result<Remote, Refusal> {
    let dir = crate::repos::project_dir(state, project).filter(|d| d.is_dir()).ok_or_else(|| Refusal::Bad(format!("There's no project {project} in the projects folder.")))?;
    if !crate::repos::own_git_dir(&dir) {
        return Err(Refusal::Bad(format!("The project folder {} isn't a git repo of its own.", dir.display())));
    }
    let url = crate::repos::git(&dir, &["remote", "get-url", "origin"]).await.map_err(|_| Refusal::Bad(format!("The project {project} has no `origin` remote.")))?;
    let url = url.trim().to_string();
    Ok(match (crate::repos::github_slug(&url), crate::github::token(state)) {
        (Some(slug), Some(token)) => Remote { url: format!("https://github.com/{slug}.git"), token: Some(token) },
        _ => Remote { url, token: None },
    })
}

/// The project's recipe as its base branch has it, read in Loft's checkout of it.
struct Read {
    dir: PathBuf,
    remote: Remote,
    branch: String,
    text: String,
    recipe: Recipe,
}

/// Fetches Loft's checkout of `project` (making it the first time) and reads the recipe on its base branch. A
/// project with no recipe keeps no checkout: Loft CI leaves it as it was. Nor does a read that failed right after it
/// made one.
async fn read_recipe(state: &AppState, project: &str) -> Result<Read, Refusal> {
    let project = crate::repos::project_name(project).map_err(Refusal::Bad)?;
    if project.is_empty() {
        return Err(Refusal::Bad("project is required".into()));
    }
    let remote = remote_of(state, &project).await?;
    let dir = checkout_dir(state, &project);
    let lock = state.ci.checkout_lock(&dir);
    let _git = lock.lock().await;
    let made = prepare_checkout(state, &dir, &remote).await?;
    let read = async {
        let branch = match crate::project_settings::base_branch(state, &project) {
            Some(b) => b,
            None => default_branch(&dir, &remote).await?,
        };
        let base = format!("refs/remotes/origin/{branch}");
        git(&dir, &remote, &["fetch", "-q", "--no-tags", "origin", &format!("+refs/heads/{branch}:{base}")])
            .await
            .map_err(|e| Refusal::Failed(format!("Couldn't fetch the base branch `{branch}` of {project}: {e}")))?;
        let file = format!("{base}:{RECIPE_FILE}");
        if git(&dir, &remote, &["cat-file", "-e", &file]).await.is_err() {
            return Err(Refusal::NoRecipe(format!("{project} has no Loft CI: there's no {RECIPE_FILE} on `{branch}`.")));
        }
        let text = git_raw(&dir, &["cat-file", "blob", &file]).await.map_err(|e| Refusal::Failed(format!("Couldn't read {RECIPE_FILE} on `{branch}`: {e}")))?;
        if text.len() > MAX_RECIPE {
            return Err(Refusal::Invalid(format!("{RECIPE_FILE} on `{branch}` isn't a valid CI recipe: it is over {} KB.", MAX_RECIPE / 1024)));
        }
        let text = String::from_utf8(text).map_err(|_| Refusal::Invalid(format!("{RECIPE_FILE} on `{branch}` isn't a valid CI recipe: it isn't UTF-8 text.")))?;
        let recipe = parse(&text).map_err(|e| Refusal::Invalid(format!("{RECIPE_FILE} on `{branch}` isn't a valid CI recipe: {e}")))?;
        Ok((branch, text, recipe))
    }
    .await;
    match read {
        Ok((branch, text, recipe)) => Ok(Read { dir, remote, branch, text, recipe }),
        Err(e) => {
            // Without a recipe, any checkout goes, also one an earlier read left: unless a CI run queued before the
            // recipe was removed uses it.
            let in_use = || state.db.ci_runs_in(&["queued", "running"]).map_or(true, |rows| rows.iter().any(|r| serde_json::from_str::<CiRun>(r).is_ok_and(|r| r.project == project)));
            if made || (matches!(e, Refusal::NoRecipe(_)) && !in_use()) {
                remove_checkout(&dir);
            }
            Err(e)
        }
    }
}

/// Makes Loft's checkout `dir` when there is none, in a place [`place_problem`] allows, and points its `origin` at
/// `remote`. Whether it made it.
async fn prepare_checkout(state: &AppState, dir: &Path, remote: &Remote) -> Result<bool, Refusal> {
    if let Some(p) = place_problem(state, dir) {
        return Err(Refusal::Failed(format!("Loft CI won't keep a checkout there: {p}.")));
    }
    let fresh = !dir.join(".git").is_dir();
    if fresh {
        let parent = dir.parent().unwrap_or(dir);
        crate::owner_only::create_dir(&root(state), true).map_err(|e| Refusal::Failed(format!("Couldn't make {}: {e}", root(state).display())))?;
        std::fs::create_dir_all(parent).map_err(|e| Refusal::Failed(format!("Couldn't make {}: {e}", parent.display())))?;
        // Checked again now that the folders exist: one may have been a symlink.
        if let Some(p) = place_problem(state, dir) {
            return Err(Refusal::Failed(format!("Loft CI won't keep a checkout there: {p}.")));
        }
        let _ = std::fs::remove_dir_all(dir);
        git(parent, remote, &["init", "-q", &dir.to_string_lossy()]).await.map_err(|e| Refusal::Failed(format!("Couldn't make the Loft CI checkout: {e}")))?;
        git(dir, remote, &["remote", "add", "origin", &remote.url]).await.map_err(Refusal::Failed)?;
    } else {
        git(dir, remote, &["remote", "set-url", "origin", &remote.url]).await.map_err(Refusal::Failed)?;
    }
    Ok(fresh)
}

/// Removes Loft's checkout `dir`, never through a symlink.
fn remove_checkout(dir: &Path) {
    if std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The repo's default branch, as its `origin` says.
async fn default_branch(dir: &Path, remote: &Remote) -> Result<String, Refusal> {
    let out = git(dir, remote, &["ls-remote", "--symref", "origin", "HEAD"]).await.map_err(|e| Refusal::Failed(format!("Couldn't read the default branch: {e}")))?;
    out.lines()
        .find_map(|l| l.strip_prefix("ref: refs/heads/")?.split_whitespace().next().map(str::to_string))
        .ok_or_else(|| Refusal::Failed("Couldn't read the default branch: the repo has none.".into()))
}

/// [`git`] for a blob, as bytes: no remote needed.
async fn git_raw(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = crate::sys::async_command("git").arg("-C").arg(dir).args(crate::repos::SAFE_GIT).args(args).output().await.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(out.stdout)
}

/// What a CI run is recorded for: the commit's tree and the recipe's text.
fn content_key(tree: &str, recipe: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(format!("{tree}\n{recipe}")).iter().map(|b| format!("{b:02x}")).collect()
}

/// A CI run for commit `sha` of `project`: a green one already recorded for the same content (`reused`), one of it
/// that is queued or running, or a new one, queued to run in its turn.
pub async fn request(state: &AppState, project: &str, sha: &str) -> Result<(CiRun, bool), Refusal> {
    let sha = sha.trim();
    if sha.len() < 7 || sha.len() > 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Refusal::Bad(format!("`{sha}` isn't a commit SHA.")));
    }
    let read = read_recipe(state, project).await?;
    let project = crate::repos::project_name(project).map_err(Refusal::Bad)?;
    let (commit, tree) = {
        let lock = state.ci.checkout_lock(&read.dir);
        let _git = lock.lock().await;
        fetch_commit(&read.dir, &read.remote, sha).await?
    };
    let content = content_key(&tree, &read.text);
    let _record = state.ci.record.lock().await;
    if let Some(run) = load(state.db.ci_run_for(&project, &content, &["passed"]))? {
        return Ok((run, true));
    }
    if let Some(run) = load(state.db.ci_run_for(&project, &content, &["queued", "running"]))? {
        return Ok((run, false));
    }
    let commands = [("prepare", &read.recipe.prepare), ("check", &read.recipe.check)]
        .into_iter()
        .flat_map(|(phase, steps)| steps.iter().map(move |s| (phase, s)))
        .map(|(phase, s)| CommandRun {
            phase: phase.into(),
            name: s.name.clone(),
            run: s.run.clone(),
            timeout: s.timeout.clone(),
            timeout_secs: s.timeout_secs,
            state: "waiting".into(),
            exit_code: None,
            duration_ms: None,
        })
        .collect();
    let run = CiRun {
        id: uuid::Uuid::new_v4().to_string(),
        project,
        sha: commit,
        tree,
        content,
        branch: read.branch,
        state: "queued".into(),
        error: None,
        created_at: crate::db::now(),
        started_at: None,
        ended_at: None,
        duration_ms: None,
        commands,
    };
    save(state, &run).map_err(|e| Refusal::Failed(e.to_string()))?;
    let (st, queued) = (state.clone(), run.clone());
    tokio::spawn(async move {
        let _turn = st.ci.turn.lock().await;
        execute(&st, queued, read.dir, read.remote).await;
    });
    Ok((run, false))
}

/// The full SHA of commit `sha` and its tree, fetched into the checkout when it isn't there yet.
async fn fetch_commit(dir: &Path, remote: &Remote, sha: &str) -> Result<(String, String), Refusal> {
    let commit = format!("{sha}^{{commit}}");
    if git(dir, remote, &["rev-parse", "--verify", "--quiet", &commit]).await.is_err() {
        // Every branch first: a server may refuse a commit asked for by its SHA. Then the SHA itself (GitHub serves
        // any commit of the repo), when it is a full one.
        let _ = git(dir, remote, &["fetch", "-q", "--no-tags", "origin", "+refs/heads/*:refs/remotes/origin/*"]).await;
        if git(dir, remote, &["rev-parse", "--verify", "--quiet", &commit]).await.is_err() && sha.len() == 40 {
            let _ = git(dir, remote, &["fetch", "-q", "--no-tags", "origin", sha]).await;
        }
    }
    let full = git(dir, remote, &["rev-parse", "--verify", "--quiet", &commit]).await.map_err(|_| Refusal::Bad(format!("There's no commit {sha} in the project's repo.")))?;
    let tree = git(dir, remote, &["rev-parse", "--verify", "--quiet", &format!("{full}^{{tree}}")]).await.map_err(Refusal::Failed)?;
    Ok((full, tree))
}

fn load(row: anyhow::Result<Option<String>>) -> Result<Option<CiRun>, Refusal> {
    let row = row.map_err(|e| Refusal::Failed(e.to_string()))?;
    Ok(row.and_then(|data| serde_json::from_str(&data).ok()))
}

fn save(state: &AppState, run: &CiRun) -> anyhow::Result<()> {
    state.db.save_ci_run(&run.id, &run.project, &run.content, &run.state, &run.created_at, &serde_json::to_string(run)?)
}

/// The recorded CI run `id`.
pub fn get(state: &AppState, id: &str) -> Option<CiRun> {
    load(state.db.ci_run(id)).ok().flatten()
}

/// Runs `run` in Loft's checkout `dir`, saving it as each command starts and ends.
async fn execute(state: &AppState, mut run: CiRun, dir: PathBuf, remote: Remote) {
    let started = Instant::now();
    run.state = "running".into();
    run.started_at = Some(crate::db::now());
    let _ = save(state, &run);
    let logs = logs_dir(state, &run.id);
    let ready = async {
        let lock = state.ci.checkout_lock(&dir);
        let _git = lock.lock().await;
        if let Some(p) = place_problem(state, &dir) {
            return Err(format!("Loft CI won't run there: {p}."));
        }
        // The exact commit, with nothing left of another one: no file it doesn't have. Ignored build output stays.
        git(&dir, &remote, &["checkout", "-q", "--force", "--detach", &run.sha]).await?;
        git(&dir, &remote, &["clean", "-q", "-ffd"]).await?;
        crate::owner_only::create_dir(&logs, true).map_err(|e| format!("Couldn't make {}: {e}", logs.display()))
    }
    .await;
    if let Err(e) = ready {
        run.state = "error".into();
        run.error = Some(e);
    } else {
        let mut prepared = true;
        for i in 0..run.commands.len() {
            // Prepare commands come first: once one failed, nothing after it runs.
            if !prepared {
                run.commands[i].state = "skipped".into();
                continue;
            }
            run.commands[i].state = "running".into();
            let _ = save(state, &run);
            let c = &run.commands[i];
            let (outcome, exit_code, took) = run_command(&dir, &logs, i, &c.run, Duration::from_secs(c.timeout_secs)).await;
            let c = &mut run.commands[i];
            c.state = outcome.into();
            c.exit_code = exit_code;
            c.duration_ms = Some(took.as_millis() as u64);
            if c.phase == "prepare" && outcome != "passed" {
                prepared = false;
            }
        }
        run.state = if run.commands.iter().all(|c| c.state == "passed") { "passed" } else { "failed" }.into();
    }
    run.ended_at = Some(crate::db::now());
    run.duration_ms = Some(started.elapsed().as_millis() as u64);
    if let Err(e) = save(state, &run) {
        tracing::warn!("couldn't record the CI run {}: {e}", run.id);
    }
}

/// The log file of command `i` in a run's `logs` folder.
fn log_file(logs: &Path, i: usize) -> PathBuf {
    logs.join(format!("{i}.log"))
}

/// Runs one command in `dir`, as a script in bash (Git Bash on Windows) that stops at the first line that fails,
/// with its output and errors in its log: `passed`, `failed` or `timed_out`, its exit code and how long it took. On
/// a timeout every process it started is ended.
async fn run_command(dir: &Path, logs: &Path, i: usize, run: &str, timeout: Duration) -> (&'static str, Option<i32>, Duration) {
    let started = Instant::now();
    let log = log_file(logs, i);
    let script = logs.join(format!("{i}.sh"));
    let failed = |why: String| {
        let _ = std::fs::write(&log, format!("Loft CI couldn't start this command: {why}\n"));
        ("failed", None, started.elapsed())
    };
    // A recipe saved with Windows line ends would give bash a `\r` at the end of each line.
    if let Err(e) = std::fs::write(&script, run.replace("\r\n", "\n")) {
        return failed(format!("couldn't write {}: {e}", script.display()));
    }
    let out = match std::fs::File::create(&log) {
        Ok(f) => f,
        Err(e) => return failed(format!("couldn't write {}: {e}", log.display())),
    };
    let err = match out.try_clone() {
        Ok(f) => f,
        Err(e) => return failed(e.to_string()),
    };
    let mut cmd = crate::sys::async_command(crate::sys::program("bash"));
    cmd.args(["--noprofile", "--norc", "-eo", "pipefail"])
        .arg(crate::sys::bash_path(&script))
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(out)
        .stderr(err)
        .env("CI", "true")
        .env("LOFT_CI", "1");
    // Nothing of the Loft it runs in: a project's commands (Loft's own tests among them) must not reach it.
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("LOFT_") && k != "LOFT_CI" {
            cmd.env_remove(k);
        }
    }
    // Its processes in a group (a job on Windows) of their own, so a timeout ends all of them.
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    cmd.creation_flags(crate::job::CREATION_FLAGS);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return failed(format!("couldn't run bash: {e}")),
    };
    #[cfg(windows)]
    let tree = match crate::job::Tree::join(&child).await {
        Ok(t) => t,
        Err(e) => {
            let _ = child.wait().await;
            return failed(e.to_string());
        }
    };
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => (if status.success() { "passed" } else { "failed" }, status.code(), started.elapsed()),
        Ok(Err(e)) => failed(e.to_string()),
        Err(_) => {
            #[cfg(unix)]
            if let Some(pid) = child.id() {
                // SAFETY: no pointers; the group is the command's own (process_group(0) above).
                unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
            }
            #[cfg(windows)]
            tree.terminate();
            let _ = child.kill().await;
            let _ = child.wait().await;
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&log) {
                let _ = writeln!(f, "\nLoft CI stopped this command: it ran past its timeout.");
            }
            ("timed_out", None, started.elapsed())
        }
    }
}

/// The end of command `i`'s log in CI run `id`, and whether there was more before it.
fn read_log(state: &AppState, id: &str, i: usize) -> (String, bool) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(log_file(&logs_dir(state, id), i)) else { return (String::new(), false) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let cut = len > LOG_TAIL;
    if cut {
        let _ = f.seek(SeekFrom::Start(len - LOG_TAIL));
    }
    let mut bytes = vec![];
    let _ = f.read_to_end(&mut bytes);
    (String::from_utf8_lossy(&bytes).into_owned(), cut)
}

/// The last `lines` lines of command `i`'s log in CI run `id`.
pub fn log_tail(state: &AppState, id: &str, i: usize, lines: usize) -> String {
    let (log, _) = read_log(state, id, i);
    let all: Vec<&str> = log.trim_end().lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// A CI run as the API shows it: with each command's log when `logs`.
fn run_json(state: &AppState, run: &CiRun, logs: bool) -> Value {
    let mut v = json!(run);
    if logs && let Some(commands) = v["commands"].as_array_mut() {
        for (i, c) in commands.iter_mut().enumerate() {
            let (log, cut) = read_log(state, &run.id, i);
            c["log"] = json!(log);
            c["log_truncated"] = json!(cut);
        }
    }
    v
}

/// The `error` of a CI run Loft stopped in the middle of: not the machine's fault, so a Delivery asks for it again.
pub const INTERRUPTED: &str = "Loft stopped before this CI run ended.";

/// The CI runs Loft was running or about to run when it stopped: they never end, so they are errors.
pub fn interrupted(state: &AppState) {
    let Ok(rows) = state.db.ci_runs_in(&["queued", "running"]) else { return };
    for data in rows {
        let Ok(mut run) = serde_json::from_str::<CiRun>(&data) else { continue };
        run.state = "error".into();
        run.error = Some(INTERRUPTED.into());
        for c in run.commands.iter_mut().filter(|c| matches!(c.state.as_str(), "waiting" | "running")) {
            c.state = "skipped".into();
        }
        let _ = save(state, &run);
    }
}

#[derive(Deserialize)]
pub struct RunRequest {
    project: String,
    sha: String,
}

/// `POST /api/loft-ci/runs {project, sha}`: a CI run for the commit, `reused` when the same content already had a
/// green one.
pub async fn run_route(State(state): State<AppState>, Json(req): Json<RunRequest>) -> ApiResult<Value> {
    let (run, reused) = request(&state, &req.project, &req.sha).await?;
    Ok(Json(json!({ "reused": reused, "run": run_json(&state, &run, false) })))
}

/// `GET /api/loft-ci/runs/{id}`: the CI run, with each command's result, duration and log.
pub async fn get_route(State(state): State<AppState>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> ApiResult<Value> {
    crate::guard::same_site_read(&headers)?;
    let run = get(&state, &id).ok_or_else(crate::api::not_found)?;
    Ok(Json(json!({ "run": run_json(&state, &run, true) })))
}

#[derive(Deserialize)]
pub struct ProjectQuery {
    project: String,
}

/// `GET /api/loft-ci/recipe?project=`: whether the project has Loft CI, and the recipe on its base branch.
pub async fn recipe_route(State(state): State<AppState>, Query(q): Query<ProjectQuery>) -> ApiResult<Value> {
    match read_recipe(&state, &q.project).await {
        Ok(r) => Ok(Json(json!({ "on": true, "file": RECIPE_FILE, "branch": r.branch, "prepare": r.recipe.prepare, "check": r.recipe.check }))),
        Err(Refusal::NoRecipe(why)) => Ok(Json(json!({ "on": false, "file": RECIPE_FILE, "why": why }))),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_recipe_lists_prepare_commands_apart_from_check_commands_each_with_a_name_and_a_timeout() {
        let r = parse(
            r#"
            # Loft CI
            [[prepare]]
            name = "install"
            run = "pnpm install --frozen-lockfile"
            timeout = "10m"

            [[check]]
            name = "lint"
            run = "pnpm lint"
            timeout = "90s"

            [[check]]
            name = "test"
            run = """
            pnpm build
            pnpm test
            """
            timeout = "1h30m"
            "#,
        )
        .unwrap();
        assert_eq!(r.prepare.iter().map(|s| (s.name.as_str(), s.timeout_secs)).collect::<Vec<_>>(), [("install", 600)]);
        assert_eq!(r.check.iter().map(|s| (s.name.as_str(), s.timeout_secs)).collect::<Vec<_>>(), [("lint", 90), ("test", 5400)]);
        assert_eq!(r.prepare[0].run, "pnpm install --frozen-lockfile");
        assert_eq!(r.check[1].timeout, "1h30m");
        // Prepare commands are optional.
        assert!(parse("[[check]]\nname = \"t\"\nrun = \"true\"\ntimeout = \"1m\"\n").unwrap().prepare.is_empty());
    }

    #[test]
    fn an_invalid_recipe_says_what_is_wrong() {
        let check = |body: &str| parse(body).unwrap_err();
        let one = "[[check]]\nname = \"test\"\nrun = \"make test\"\n";
        assert!(check(one).contains("missing field `timeout`"), "{}", check(one));
        assert!(check(&format!("{one}timeout = \"ten minutes\"\n")).contains("`test` has the timeout `ten minutes`, which isn't a duration"));
        assert!(check(&format!("{one}timeout = \"25h\"\n")).contains("over the 24h"));
        assert!(check(&format!("{one}timeout = \"0s\"\n")).contains("isn't a duration"));
        assert!(check(&format!("{one}timeout = \"10m\"\ntimout = \"1m\"\n")).contains("unknown field `timout`"));
        assert_eq!(check("[[prepare]]\nname = \"i\"\nrun = \"true\"\ntimeout = \"1m\"\n"), "it has no `[[check]]` command: add at least one");
        assert_eq!(check(""), "it has no `[[check]]` command: add at least one");
        let twice = format!("{one}timeout = \"1m\"\n[[prepare]]\nname = \"test\"\nrun = \"true\"\ntimeout = \"1m\"\n");
        assert_eq!(check(&twice), "two commands are named `test`: each needs a name of its own");
        assert_eq!(check("[[check]]\nname = \" \"\nrun = \"x\"\ntimeout = \"1m\"\n"), "a `[[check]]` command has an empty `name`");
        assert_eq!(check("[[check]]\nname = \"t\"\nrun = \"\"\ntimeout = \"1m\"\n"), "`t` has an empty `run`");
        let syntax = check("[[check]\nname = \"t\"\n");
        assert!(syntax.contains("line 1"), "a TOML error names where it is: {syntax}");
    }

    #[test]
    fn durations_are_hours_minutes_and_seconds() {
        assert_eq!(duration_secs("90s"), Some(90));
        assert_eq!(duration_secs("10m"), Some(600));
        assert_eq!(duration_secs("1h30m"), Some(5400));
        assert_eq!(duration_secs("1h2m3s"), Some(3723));
        for bad in ["", "10", "m", "1m1m", "1.5m", "-1m", "1 m", "10min", "0m"] {
            assert_eq!(duration_secs(bad), None, "{bad}");
        }
    }

    /// A git command in `dir`, which must work: its output.
    pub(crate) fn sh(dir: &Path, args: &[&str]) -> String {
        let out = crate::sys::command("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A project of `st` whose `origin` is a repo of its own, with a clone of that repo to commit and push from.
    pub(crate) struct Repo {
        pub(crate) work: PathBuf,
    }

    impl Repo {
        pub(crate) fn new(st: &AppState, project: &str) -> Repo {
            let (r, origin) = Repo::started();
            let projects = st.settings.boot().projects_dir.clone();
            sh(&projects, &["clone", "-q", origin.to_str().unwrap(), project]);
            r
        }

        /// A repo of its own as the `origin` of `project`'s folder, which a test made already.
        pub(crate) fn origin_of(st: &AppState, project: &str) -> Repo {
            let (r, origin) = Repo::started();
            sh(&st.settings.boot().projects_dir.join(project), &["remote", "set-url", "origin", origin.to_str().unwrap()]);
            r
        }

        /// A bare repo with one commit on `main`, and a clone of it: the clone and the bare repo's path.
        fn started() -> (Repo, PathBuf) {
            let base = crate::testdir::for_this_test("ci-remote");
            let origin = base.join("origin.git");
            sh(&base, &["init", "-q", "--bare", "-b", "main", origin.to_str().unwrap()]);
            let work = base.join("work");
            sh(&base, &["clone", "-q", origin.to_str().unwrap(), work.to_str().unwrap()]);
            sh(&work, &["symbolic-ref", "HEAD", "refs/heads/main"]);
            let r = Repo { work };
            r.commit(&[("README.md", "demo\n")], "Start");
            (r, origin)
        }

        /// Commits these files on the branch checked out, and pushes it: the commit's SHA.
        pub(crate) fn commit(&self, files: &[(&str, &str)], message: &str) -> String {
            for (name, text) in files {
                std::fs::write(self.work.join(name), text).unwrap();
            }
            sh(&self.work, &["add", "-A"]);
            sh(&self.work, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", message]);
            let branch = sh(&self.work, &["rev-parse", "--abbrev-ref", "HEAD"]);
            sh(&self.work, &["push", "-q", "origin", &branch]);
            sh(&self.work, &["rev-parse", "HEAD"])
        }
    }

    pub(crate) fn recipe(prepare: &[(&str, &str)], check: &[(&str, &str, &str)]) -> String {
        let mut s = String::new();
        for (name, run) in prepare {
            s += &format!("[[prepare]]\nname = \"{name}\"\nrun = '''{run}'''\ntimeout = \"1m\"\n");
        }
        for (name, run, timeout) in check {
            s += &format!("[[check]]\nname = \"{name}\"\nrun = '''{run}'''\ntimeout = \"{timeout}\"\n");
        }
        s
    }

    async fn post(st: &AppState, project: &str, sha: &str) -> Result<Value, ApiError> {
        let req = RunRequest { project: project.into(), sha: sha.into() };
        run_route(State(st.clone()), Json(req)).await.map(|Json(v)| v)
    }

    /// CI run `id` through the API once it has ended.
    async fn finished(st: &AppState, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            let Json(v) = get_route(State(st.clone()), HeaderMap::new(), UrlPath(id.to_string())).await.unwrap();
            if !matches!(v["run"]["state"].as_str(), Some("queued" | "running")) {
                return v["run"].clone();
            }
            assert!(Instant::now() < deadline, "the CI run never ended: {v}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn recipe_of(st: &AppState, project: &str) -> Result<Value, ApiError> {
        recipe_route(State(st.clone()), Query(ProjectQuery { project: project.into() })).await.map(|Json(v)| v)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_recipe_is_read_from_the_base_branch_and_an_invalid_one_says_what_is_wrong() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        repo.commit(&[(RECIPE_FILE, &recipe(&[], &[("on-main", "true", "1m")]))], "Recipe");
        sh(&repo.work, &["checkout", "-q", "-b", "develop"]);
        repo.commit(&[(RECIPE_FILE, &recipe(&[("install", "true")], &[("on-develop", "true", "2m")]))], "Recipe on develop");

        let v = recipe_of(&st, "demo").await.unwrap();
        assert_eq!((v["on"].as_bool(), v["branch"].as_str(), v["file"].as_str()), (Some(true), Some("main"), Some(RECIPE_FILE)));
        assert_eq!(v["check"][0]["name"], "on-main");
        assert_eq!(v["prepare"], json!([]));

        crate::project_settings::set(&st, "demo", "base_branch", &json!("develop"), None).unwrap();
        let v = recipe_of(&st, "demo").await.unwrap();
        assert_eq!((v["branch"].as_str(), v["prepare"][0]["name"].as_str(), v["check"][0]["timeout_secs"].as_u64()), (Some("develop"), Some("install"), Some(120)));

        repo.commit(&[(RECIPE_FILE, "[[check]]\nname = \"test\"\nrun = \"true\"\n")], "Broken recipe");
        let err = recipe_of(&st, "demo").await.unwrap_err();
        assert_eq!(err.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(err.1.starts_with("loft-ci.toml on `develop` isn't a valid CI recipe: ") && err.1.contains("missing field `timeout`"), "{}", err.1);
        let err = post(&st, "demo", &sh(&repo.work, &["rev-parse", "HEAD"])).await.unwrap_err();
        assert_eq!(err.0, StatusCode::UNPROCESSABLE_ENTITY, "a CI run needs a valid recipe");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_project_without_a_recipe_has_no_loft_ci_and_keeps_nothing_of_it() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "plain");
        let sha = repo.commit(&[("a.txt", "a\n")], "Work");
        // On another branch, a recipe the base branch doesn't have counts for nothing.
        sh(&repo.work, &["checkout", "-q", "-b", "spec/1-x"]);
        repo.commit(&[(RECIPE_FILE, &recipe(&[], &[("t", "true", "1m")]))], "Recipe on a spec branch");

        let v = recipe_of(&st, "plain").await.unwrap();
        assert_eq!(v["on"], false);
        assert_eq!(v["why"], "plain has no Loft CI: there's no loft-ci.toml on `main`.");
        let err = post(&st, "plain", &sha).await.unwrap_err();
        assert_eq!((err.0, err.1.as_str()), (StatusCode::NOT_FOUND, "plain has no Loft CI: there's no loft-ci.toml on `main`."));
        assert!(st.db.ci_runs_in(&["queued", "running", "passed", "failed", "error"]).unwrap().is_empty(), "no CI run was recorded");
        assert!(!checkout_dir(&st, "plain").exists(), "no checkout was kept");
        assert!(sh(&st.settings.boot().projects_dir.join("plain"), &["status", "--porcelain"]).is_empty(), "the project folder is untouched");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_ci_run_of_a_branch_that_changes_the_recipe_runs_the_base_branchs_recipe() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        repo.commit(&[(RECIPE_FILE, &recipe(&[], &[("from-main", "echo checked by main\nexit 1", "1m")]))], "Recipe");
        sh(&repo.work, &["checkout", "-q", "-b", "spec/1-x"]);
        let spec = repo.commit(&[(RECIPE_FILE, &recipe(&[], &[("from-spec", "exit 0", "1m")]))], "A recipe that always passes");

        let v = post(&st, "demo", &spec).await.unwrap();
        let run = finished(&st, v["run"]["id"].as_str().unwrap()).await;
        assert_eq!((run["state"].as_str(), run["branch"].as_str(), run["sha"].as_str()), (Some("failed"), Some("main"), Some(spec.as_str())));
        let names: Vec<&str> = run["commands"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["from-main"]);
        assert_eq!(run["commands"][0]["log"], "checked by main\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_checkout_left_by_a_failed_read_goes_once_the_project_shows_it_has_no_recipe() {
        let st = crate::tasks::tests::state();
        Repo::new(&st, "plain");
        let project = st.settings.boot().projects_dir.join("plain");
        let origin = sh(&project, &["remote", "get-url", "origin"]);
        let dir = checkout_dir(&st, "plain");

        // The first read fails (origin unreachable): the checkout it made doesn't stay.
        sh(&project, &["remote", "set-url", "origin", &format!("{origin}-gone")]);
        let err = recipe_of(&st, "plain").await.unwrap_err();
        assert_eq!(err.0, StatusCode::INTERNAL_SERVER_ERROR, "{}", err.1);
        assert!(!dir.exists(), "a failed read keeps no checkout");

        // One left anyway (by an earlier Loft) goes once the base branch shows there's no recipe.
        sh(&project, &["remote", "set-url", "origin", &origin]);
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        sh(dir.parent().unwrap(), &["init", "-q", dir.to_str().unwrap()]);
        sh(&dir, &["remote", "add", "origin", &origin]);
        assert_eq!(recipe_of(&st, "plain").await.unwrap()["on"], false);
        assert!(!dir.exists(), "no checkout was kept");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_ci_run_prepares_then_checks_in_lofts_checkout_at_the_exact_commit() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        let r = recipe(&[("install", "echo installed > prepared.txt")], &[("version", "cat version.txt; cat prepared.txt; git rev-parse HEAD", "1m")]);
        let first = repo.commit(&[(RECIPE_FILE, &r), ("version.txt", "one\n"), (".gitignore", "prepared.txt\n")], "One");
        let tip = repo.commit(&[("version.txt", "two\n")], "Two");

        let v = post(&st, "demo", &first[..12]).await.unwrap();
        assert_eq!(v["reused"], false);
        assert_eq!(v["run"]["sha"], first.as_str(), "the commit asked for, not the branch's tip");
        let run = finished(&st, v["run"]["id"].as_str().unwrap()).await;
        assert_eq!(run["state"], "passed", "{run}");
        let log = run["commands"][1]["log"].as_str().unwrap();
        assert_eq!(log.lines().collect::<Vec<_>>(), ["one", "installed", first.as_str()], "checked after preparing, at the commit: {log}");

        let dir = checkout_dir(&st, "demo");
        assert!(dir.starts_with(root(&st)));
        assert_eq!(sh(&dir, &["rev-parse", "HEAD"]), first);
        // The user's project folder never moved.
        let project = st.settings.boot().projects_dir.join("demo");
        assert_ne!(sh(&project, &["rev-parse", "HEAD"]), first);

        let v = post(&st, "demo", &tip).await.unwrap();
        let run = finished(&st, v["run"]["id"].as_str().unwrap()).await;
        assert_eq!(run["commands"][1]["log"].as_str().unwrap().lines().next(), Some("two"));

        let err = post(&st, "demo", &"f".repeat(40)).await.unwrap_err();
        assert_eq!((err.0, err.1), (StatusCode::BAD_REQUEST, format!("There's no commit {} in the project's repo.", "f".repeat(40))));
        assert_eq!(post(&st, "demo", "main; rm -rf /").await.unwrap_err().0, StatusCode::BAD_REQUEST);
        assert_eq!(post(&st, "nowhere", &tip).await.unwrap_err().1, "There's no project nowhere in the projects folder.");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_ci_run_keeps_each_commands_result_duration_and_log() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        let r = recipe(
            &[("install", "echo installing")],
            &[("lint", "echo lint ok", "1m"), ("test", "echo 'expected 3 to be 4' >&2\nexit 3", "1m"), ("slow", "echo started\nsleep 30\necho never", "1s"), ("types", "false\necho never", "1m")],
        );
        let sha = repo.commit(&[(RECIPE_FILE, &r)], "Recipe");

        let v = post(&st, "demo", &sha).await.unwrap();
        let started = Instant::now();
        let run = finished(&st, v["run"]["id"].as_str().unwrap()).await;
        assert!(started.elapsed() < Duration::from_secs(20), "the timeout ended the command");
        assert_eq!(run["state"], "failed");
        assert_eq!(run["branch"], "main");
        assert!(run["duration_ms"].as_u64().is_some() && run["started_at"].is_string() && run["ended_at"].is_string());
        let commands = run["commands"].as_array().unwrap();
        let seen: Vec<(&str, &str, &str, Option<i64>)> =
            commands.iter().map(|c| (c["phase"].as_str().unwrap(), c["name"].as_str().unwrap(), c["state"].as_str().unwrap(), c["exit_code"].as_i64())).collect();
        assert_eq!(
            seen,
            [
                ("prepare", "install", "passed", Some(0)),
                ("check", "lint", "passed", Some(0)),
                ("check", "test", "failed", Some(3)),
                ("check", "slow", "timed_out", None),
                ("check", "types", "failed", Some(1)),
            ]
        );
        assert!(commands.iter().all(|c| c["duration_ms"].is_u64()));
        assert!(commands[3]["duration_ms"].as_u64().unwrap() >= 1000);
        assert_eq!(commands[0]["log"], "installing\n");
        assert_eq!(commands[2]["log"], "expected 3 to be 4\n", "errors are in the log");
        let slow = commands[3]["log"].as_str().unwrap();
        assert!(slow.starts_with("started\n") && slow.ends_with("Loft CI stopped this command: it ran past its timeout.\n") && !slow.contains("never"), "{slow}");
        assert_eq!(commands[4]["log"], "", "a script stops at its first line that fails");
        assert_eq!(commands[0]["timeout"], "1m");

        // A prepare command that fails skips the checks.
        let r = recipe(&[("install", "echo no network; exit 7"), ("services", "true")], &[("lint", "true", "1m")]);
        let sha = repo.commit(&[(RECIPE_FILE, &r)], "Failing install");
        let v = post(&st, "demo", &sha).await.unwrap();
        let run = finished(&st, v["run"]["id"].as_str().unwrap()).await;
        let states: Vec<&str> = run["commands"].as_array().unwrap().iter().map(|c| c["state"].as_str().unwrap()).collect();
        assert_eq!((run["state"].as_str(), states), (Some("failed"), vec!["failed", "skipped", "skipped"]));
        assert_eq!(run["commands"][0]["log"], "no network\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_same_content_with_a_green_ci_run_is_never_run_again_even_from_another_commit() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        // Each time the check runs, it adds a line to a file outside the checkout.
        let counter = crate::testdir::for_this_test("ci-counter").join("runs");
        let count = || std::fs::read_to_string(&counter).map(|s| s.lines().count()).unwrap_or(0);
        let r = recipe(&[], &[("test", &format!("echo ran >> '{}'\ntest \"$(cat ok.txt)\" = yes", crate::sys::bash_path(&counter)), "1m")]);
        let green = repo.commit(&[(RECIPE_FILE, &r), ("ok.txt", "yes\n")], "Green");

        let v = post(&st, "demo", &green).await.unwrap();
        let id = v["run"]["id"].as_str().unwrap().to_string();
        assert_eq!(finished(&st, &id).await["state"], "passed");
        assert_eq!(count(), 1);

        // The same commit, and another commit with the same content: the green CI run recorded.
        let same = repo.commit(&[], "Nothing changed");
        assert_ne!(same, green);
        for sha in [&green, &same] {
            let v = post(&st, "demo", sha).await.unwrap();
            assert_eq!((v["reused"].as_bool(), v["run"]["id"].as_str(), v["run"]["state"].as_str()), (Some(true), Some(id.as_str()), Some("passed")));
        }
        assert_eq!(count(), 1, "it didn't run again");

        // Another content runs, and a red one runs again each time it's asked for.
        let red = repo.commit(&[("ok.txt", "no\n")], "Red");
        let v = post(&st, "demo", &red).await.unwrap();
        let first_red = v["run"]["id"].as_str().unwrap().to_string();
        assert_eq!(finished(&st, &first_red).await["state"], "failed");
        let v = post(&st, "demo", &red).await.unwrap();
        assert_eq!(v["reused"], false);
        assert_ne!(v["run"]["id"].as_str(), Some(first_red.as_str()));
        finished(&st, v["run"]["id"].as_str().unwrap()).await;
        assert_eq!(count(), 3);

        // The recipe is part of the content: the green code with a changed recipe runs again.
        let back = repo.commit(&[("ok.txt", "yes\n")], "Green again");
        let v = post(&st, "demo", &back).await.unwrap();
        assert_eq!((v["reused"].as_bool(), v["run"]["id"].as_str()), (Some(true), Some(id.as_str())));
        let r2 = format!("{r}[[check]]\nname = \"more\"\nrun = \"true\"\ntimeout = \"1m\"\n");
        let changed = repo.commit(&[(RECIPE_FILE, &r2)], "Another check");
        let v = post(&st, "demo", &changed).await.unwrap();
        assert_eq!(v["reused"], false);
        assert_eq!(finished(&st, v["run"]["id"].as_str().unwrap()).await["state"], "passed");
        assert_eq!(count(), 4);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_for_content_already_queued_or_running_gets_that_run_and_runs_take_turns() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        let marks = crate::testdir::for_this_test("ci-marks");
        let m = crate::sys::bash_path(&marks);
        let r = recipe(&[], &[("test", &format!("touch '{m}/'\"$(cat n.txt)\".start\nsleep 1\nls '{m}' > '{m}/'\"$(cat n.txt)\".seen\ntouch '{m}/'\"$(cat n.txt)\".end"), "1m")]);
        let one = repo.commit(&[(RECIPE_FILE, &r), ("n.txt", "1\n")], "One");
        let two = repo.commit(&[("n.txt", "2\n")], "Two");

        let a = post(&st, "demo", &one).await.unwrap();
        let b = post(&st, "demo", &two).await.unwrap();
        let again = post(&st, "demo", &one).await.unwrap();
        assert_eq!((again["reused"].as_bool(), again["run"]["id"].as_str()), (Some(false), a["run"]["id"].as_str()), "the same content isn't queued twice");
        for v in [&a, &b] {
            assert_eq!(finished(&st, v["run"]["id"].as_str().unwrap()).await["state"], "passed");
        }
        // Whichever ran first had ended before the other started.
        let seen = |n: &str| std::fs::read_to_string(marks.join(format!("{n}.seen"))).unwrap();
        let (first, second) = if seen("1").contains("2.start") { ("2", "1") } else { ("1", "2") };
        assert!(!seen(first).contains(&format!("{second}.start")), "{}", seen(first));
        assert!(seen(second).contains(&format!("{first}.end")), "{}", seen(second));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_left_unfinished_by_a_restart_is_an_error() {
        let st = crate::tasks::tests::state();
        let mut run: CiRun = serde_json::from_value(json!({
            "id": "r1", "project": "demo", "sha": "a", "tree": "t", "content": "c", "branch": "main", "state": "running", "error": null,
            "created_at": "2026-12-15T00:00:00Z", "started_at": null, "ended_at": null, "duration_ms": null,
            "commands": [{ "phase": "check", "name": "t", "run": "true", "timeout": "1m", "timeout_secs": 60, "state": "running", "exit_code": null, "duration_ms": null }],
        }))
        .unwrap();
        save(&st, &run).unwrap();
        run.id = "r2".into();
        run.state = "passed".into();
        save(&st, &run).unwrap();
        interrupted(&st);
        let r1 = get(&st, "r1").unwrap();
        assert_eq!((r1.state.as_str(), r1.error.as_deref(), r1.commands[0].state.as_str()), ("error", Some("Loft stopped before this CI run ended."), "skipped"));
        assert_eq!(get(&st, "r2").unwrap().state, "passed");
    }

    #[test]
    fn the_checkout_is_never_inside_a_project_or_an_agents_workspace() {
        let st = crate::tasks::tests::state();
        let dir = checkout_dir(&st, "work/isa");
        assert!(dir.starts_with(root(&st)) && dir.file_name().unwrap().to_string_lossy().starts_with("work_isa-"));
        assert_eq!(place_problem(&st, &dir), None);
        assert!(!crate::sys::within(&dir, &st.cfg.storage_dir));

        let projects = st.settings.boot().projects_dir.clone();
        let project = projects.join("demo");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        assert!(place_problem(&st, &project.join("ci")).unwrap().contains("is inside the git repo"));
        assert!(place_problem(&st, &projects.join("other/ci")).unwrap().ends_with("is inside the projects folder"));
        assert!(place_problem(&st, &st.cfg.storage_dir.join("a1/ci")).unwrap().ends_with("is inside the agents' workspaces"));
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_symlink_planted_on_the_way_never_puts_the_checkout_in_a_workspace_or_a_project() {
        let st = crate::tasks::tests::state();
        let repo = Repo::new(&st, "demo");
        let sha = repo.commit(&[(RECIPE_FILE, &recipe(&[], &[("t", "touch ran", "1m")]))], "Recipe");
        let workspace = st.cfg.storage_dir.join("a1");
        std::fs::create_dir_all(&workspace).unwrap();
        std::os::unix::fs::symlink(&workspace, root(&st)).unwrap();

        let err = post(&st, "demo", &sha).await.unwrap_err();
        assert!(err.1.starts_with("Loft CI won't keep a checkout there: ") && err.1.contains("is inside the agents' workspaces"), "{}", err.1);
        assert!(std::fs::read_dir(&workspace).unwrap().next().is_none(), "nothing was made in the workspace");

        std::fs::remove_file(root(&st)).unwrap();
        std::os::unix::fs::symlink(st.settings.boot().projects_dir.join("demo"), root(&st)).unwrap();
        let err = post(&st, "demo", &sha).await.unwrap_err();
        assert!(err.1.contains("is inside the git repo"), "{}", err.1);
        assert!(sh(&st.settings.boot().projects_dir.join("demo"), &["status", "--porcelain"]).is_empty());
    }
}
