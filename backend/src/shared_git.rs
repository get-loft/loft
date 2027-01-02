//! The Shared history of each GitHub project an agent works on: one bare repo per GitHub repo in Loft's data folder
//! (`shared-git/<owner>+<repo>.git`, next to the agents' workspaces), which the agents' clones borrow their git objects
//! from (git's alternates, `git clone --reference-if-able`), so a clone holds only what its agent made or fetched since.
//! There is no setting.
//!
//! - **Made and updated** as a run starts of an agent that works on the project ([`wanted`]), in the background, one at a
//!   time, and each at most once a day. It is made in a folder of its own (`….new`) and renamed once whole, so no clone
//!   borrows from half of one. It has every branch but `pr-assets`, whose images are most of a repo's size.
//! - **Nothing in it is ever removed**: a clone that borrows would break, also when the commits' branch was deleted or
//!   force-pushed on GitHub since. Its refs follow GitHub, its objects stay: git's `extensions.preciousObjects` makes git
//!   itself refuse to drop any, whoever runs `git gc`, `prune` or `repack -d` in it. The Sweep's git cleanup
//!   ([`crate::git_gc`]) only goes in the workspaces, and leaves out of a clone's packs what the clone borrows.
//! - **The agents** are told in their prompt where the copies of their own projects are ([`prompt_line`]). They read them;
//!   the checkout guard refuses a change to one ([`crate::kill_guard`]).
//! - **Deleted** whole, by Clean or by the Sweep once no agent used it for the clone days, and only when no repo in the
//!   workspaces borrows from it and no agent of the project is in a run, which may be cloning now ([`remove`]).
//! - **When Loft's data folder moves**, git still has the old path in each clone: Loft writes the new one as it starts
//!   ([`repoint`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use crate::state::AppState;
use crate::sys::Canonical;

/// The folder of the shared copies, next to the agents' workspaces folder. The checkout guard knows it by this name.
pub const FOLDER: &str = "shared-git";

/// A copy is updated at most once in this time, and one that couldn't be made is tried again after it.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub struct SharedGit {
    /// Held while Loft makes, updates or deletes a copy: one at a time.
    work: tokio::sync::Mutex<()>,
    /// When this Loft last tried to make or update each copy.
    tried: Mutex<HashMap<PathBuf, Instant>>,
    /// Tests: the folder of bare repos that stands for GitHub. Without one, a test reaches no GitHub.
    #[cfg(test)]
    pub fake_github: Mutex<Option<PathBuf>>,
}

/// The folder of the shared copies.
fn root(state: &AppState) -> PathBuf {
    let storage = &state.cfg.storage_dir;
    storage.parent().unwrap_or(storage).join(FOLDER)
}

/// The GitHub repo of `project`, lower case as GitHub ignores it, read from its folder's git config; None when it isn't
/// on GitHub.
fn slug(state: &AppState, project: &str) -> Option<String> {
    let config = crate::repos::project_dir(state, project)?.join(".git/config");
    let text = crate::git_check::read_small(&config).ok()??;
    let (_, url) = crate::git_check::remote_urls(&text).into_iter().find(|(name, _)| name == "origin")?;
    let slug = crate::repos::github_slug(&url)?.to_ascii_lowercase();
    // The names GitHub allows: the path goes in the agents' commands.
    slug.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c)).then_some(slug)
}

/// Where the copy of GitHub repo `slug` is, or will be. No GitHub name has a `+`, so no two repos share one.
fn dir_of(state: &AppState, slug: &str) -> PathBuf {
    root(state).join(format!("{}.git", slug.replacen('/', "+", 1)))
}

/// The folder a copy is made in, and goes to as it is deleted: never one a clone borrows from.
fn unfinished(dir: &Path) -> PathBuf {
    dir.with_extension("new")
}

/// When the copy `dir` was last updated: git writes `FETCH_HEAD` at each fetch.
fn updated(dir: &Path) -> Option<SystemTime> {
    dir.join("FETCH_HEAD").metadata().and_then(|m| m.modified()).ok()
}

/// Whether the copy `dir` may be made or updated now ([`EVERY`]).
fn due(state: &AppState, dir: &Path) -> bool {
    let tried = state.shared_git.tried.lock().unwrap_or_else(|e| e.into_inner()).get(dir).is_some_and(|at| at.elapsed() < EVERY);
    !tried && !updated(dir).and_then(|at| at.elapsed().ok()).is_some_and(|d| d < EVERY)
}

/// Makes or updates, in the background, the shared copies of agent `agent_id`'s projects that are due: called as its run
/// starts, which doesn't wait for it.
pub fn wanted(state: &AppState, agent_id: &str) {
    let Ok(Some(a)) = state.db.get_agent(agent_id) else { return };
    let due: Vec<(String, PathBuf)> = a.projects.into_iter().filter_map(|p| slug(state, &p).map(|s| (p, dir_of(state, &s)))).filter(|(_, dir)| due(state, dir)).collect();
    if due.is_empty() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        for (project, dir) in due {
            if let Err(why) = update(&state, &project, &dir).await {
                tracing::warn!("shared git history of {project}: {why}");
            }
        }
    });
}

/// Where the copy of `project` is fetched from, as for Loft CI's checkout.
async fn remote(state: &AppState, project: &str) -> Result<crate::loft_ci::Remote, String> {
    #[cfg(test)]
    {
        let base = state.shared_git.fake_github.lock().unwrap().clone().ok_or("a test reaches no GitHub")?;
        let slug = slug(state, project).ok_or("not on GitHub")?;
        Ok(crate::loft_ci::remote_for(project, &format!("https://github.com/{slug}"), Some(&base), || None))
    }
    #[cfg(not(test))]
    crate::loft_ci::remote_of(state, project).await.map_err(crate::loft_ci::Refusal::message)
}

/// Makes the copy `dir` of `project`'s history, or brings it up to date, unless another run just did.
async fn update(state: &AppState, project: &str, dir: &Path) -> Result<(), String> {
    use crate::loft_ci::git;
    let _one = state.shared_git.work.lock().await;
    if !due(state, dir) {
        return Ok(());
    }
    state.shared_git.tried.lock().unwrap_or_else(|e| e.into_inner()).insert(dir.to_path_buf(), Instant::now());
    for d in [root(state).as_path(), dir] {
        if let Some(why) = crate::loft_ci::place_problem(state, d) {
            return Err(why);
        }
    }
    let remote = remote(state, project).await?;
    // Every branch but the PRs' images, over the refs there: a branch gone from GitHub goes too, its commits stay.
    let assets = format!("^refs/heads/{}", crate::delivery::PR_ASSETS);
    let fetch = ["fetch", "-q", "--prune", "--no-tags", "--no-auto-maintenance", &remote.url, "+refs/heads/*:refs/heads/*", &assets];
    if dir.is_dir() {
        return git(dir, &remote, &fetch).await.map(drop);
    }
    if crate::sweep::free_bytes(&root(state)).is_some_and(|free| free < crate::loft_ci::MIN_FREE) {
        return Err("not made: the disk is almost full".into());
    }
    let new = unfinished(dir);
    // Left by a Loft that stopped as it made it.
    delete(state, &new)?;
    crate::owner_only::create_dir(&new, true).map_err(|e| e.to_string())?;
    let made = async {
        git(&new, &remote, &["init", "-q", "--bare"]).await?;
        git(&new, &remote, &["config", "core.repositoryFormatVersion", "1"]).await?;
        git(&new, &remote, &["config", "extensions.preciousObjects", "true"]).await?;
        git(&new, &remote, &fetch).await?;
        std::fs::rename(&new, dir).map_err(|e| e.to_string())
    };
    let made = made.await;
    if made.is_err() {
        let _ = delete(state, &new);
    }
    made
}

/// Deletes the folder `path` right in [`root`], through no symlink; one already gone is fine.
fn delete(state: &AppState, path: &Path) -> Result<(), String> {
    if path.symlink_metadata().is_err() {
        return Ok(());
    }
    let root = root(state);
    let data = root.parent().unwrap_or(&root).canonical().map_err(|e| e.to_string())?;
    crate::sweep::remove_under(&data, &data.join(FOLDER).join(path.file_name().unwrap_or_default()))
}

/// A shared copy on disk.
pub struct Copy {
    pub path: PathBuf,
    /// Its GitHub repo.
    pub slug: String,
    /// One Loft stopped in the middle of making or deleting: no clone borrows from it.
    pub unfinished: bool,
    /// When it was last updated, which the run of an agent of the project does.
    updated: SystemTime,
    /// Why it can't be deleted now.
    pub blocked: Option<String>,
}

/// The shared copies on disk. `lent` is what the repos in the workspaces borrow ([`crate::sweep::lent`]), read before
/// this looks at who is in a run: an agent that clones meanwhile is. Blocking.
fn copies(state: &AppState, lent: &[(PathBuf, PathBuf)]) -> Vec<Copy> {
    let root = root(state);
    if root.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return vec![];
    }
    let running: Vec<String> = state.rt.lock().unwrap().running.keys().cloned().collect();
    let agents = state.db.list_agents().unwrap_or_default();
    let working: Vec<PathBuf> = agents.iter().filter(|a| running.contains(&a.id)).flat_map(|a| &a.projects).filter_map(|p| slug(state, p)).map(|s| dir_of(state, &s)).collect();
    // What a repo whose alternates can't be read is said to borrow from: it may be any copy.
    let storage = state.cfg.storage_dir.canonical().unwrap_or_default();
    let mut found: Vec<Copy> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| {
            let path = e.path();
            let real = path.canonical().unwrap_or_else(|_| path.clone());
            let borrowers = lent.iter().filter(|(_, to)| to.starts_with(&real) || *to == storage).map(|(repo, _)| repo).collect::<std::collections::HashSet<_>>().len();
            let blocked = match borrowers {
                0 if working.contains(&path) => Some("an agent of the project is working".to_string()),
                0 => None,
                1 => Some("1 clone borrows from it".into()),
                n => Some(format!("{n} clones borrow from it")),
            };
            Copy {
                slug: path.file_stem().unwrap_or_default().to_string_lossy().replacen('+', "/", 1),
                unfinished: path.extension().is_some_and(|x| x == "new"),
                updated: updated(&path).or_else(|| path.metadata().and_then(|m| m.modified()).ok()).unwrap_or_else(SystemTime::now),
                blocked,
                path,
            }
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The shared copies, as Clean all lists them. Blocking.
pub fn clean_items(state: &AppState) -> Vec<Copy> {
    // No walk of every workspace for a Loft with no copy.
    if !root(state).is_dir() {
        return vec![];
    }
    let lent = state.cfg.storage_dir.canonical().map(|s| crate::sweep::lent(&s)).unwrap_or_default();
    let mut found = copies(state, &lent);
    if state.shared_git.work.try_lock().is_err() {
        found.iter_mut().filter(|c| c.unfinished).for_each(|c| c.blocked = Some("Loft is making it".into()));
    }
    found
}

/// Whether `path` is one [`clean_items`] lists, or was.
pub fn is_listed(state: &AppState, path: &Path) -> bool {
    path.parent() == Some(root(state).as_path())
}

/// `path`, one [`is_listed`], as Clean and the Sweep's log write it: `shared-git/<name>`.
pub fn rel(path: &Path) -> String {
    format!("{FOLDER}/{}", path.file_name().unwrap_or_default().to_string_lossy())
}

/// Deletes the copy `path`, when no repo in the workspaces borrows from it, looked at again now, and no agent of its
/// project is in a run; Err says why it stays. Blocking.
pub fn remove(state: &AppState, path: &Path) -> Result<(), String> {
    let Ok(_one) = state.shared_git.work.try_lock() else { return Err("Loft is updating a shared history: try again in a few minutes".into()) };
    // Not the last walk ([`crate::sweep::lent`] reuses it for a minute): a clone made since may borrow.
    let lent = crate::sweep::walk_lent(&state.cfg.storage_dir.canonical().map_err(|e| e.to_string())?);
    let copy = copies(state, &lent).into_iter().find(|c| c.path == path).ok_or("gone")?;
    if let Some(why) = copy.blocked {
        return Err(why);
    }
    if copy.unfinished {
        return delete(state, path);
    }
    // Out of the way first, whole: no clone ever borrows from half of it.
    let going = unfinished(path);
    delete(state, &going)?;
    std::fs::rename(path, &going).map_err(|e| e.to_string())?;
    delete(state, &going)
}

/// The Sweep's part: deletes each copy no agent of the project ran with for `idle` (the clone days) and no clone borrows
/// from, and each one left unfinished. Blocking.
pub fn sweep(state: &AppState, idle: Duration) -> Vec<crate::sweep::Line> {
    let old = |c: &Copy| c.unfinished || c.updated.elapsed().is_ok_and(|d| d >= idle);
    let goes = clean_items(state).into_iter().filter(|c| c.blocked.is_none() && old(c));
    goes.map(|c| {
        let (bytes, command) = (crate::sweep::size(&c.path), crate::sweep::rm_command(&c.path));
        let error = remove(state, &c.path).err();
        crate::sweep::Line { agent: String::new(), rel: rel(&c.path), path: c.path, bytes: if error.is_none() { bytes } else { 0 }, error, command, done: String::new(), anyway: None }
    })
    .collect()
}

/// Points each clone in the workspaces that borrows from a shared copy no longer where it was (Loft's data folder moved)
/// to the copy of the same repo in this data folder. Run as Loft starts, before any run.
pub fn repoint(state: &AppState) {
    let root = root(state);
    if !root.is_dir() {
        return;
    }
    for clone in crate::sweep::workspace_clones(&state.cfg.storage_dir) {
        let file = clone.join(".git/objects/info/alternates");
        let Ok(Some(text)) = crate::git_check::read_small(&file) else { continue };
        let lines: Vec<String> = text.lines().map(|l| moved(&root, l).unwrap_or_else(|| l.to_string())).collect();
        if lines.iter().map(String::as_str).eq(text.lines()) {
            continue;
        }
        match std::fs::write(&file, lines.join("\n") + "\n") {
            Ok(()) => tracing::info!("shared git history: {} borrows from {} now", clone.display(), root.display()),
            Err(e) => tracing::warn!("shared git history: couldn't update {}: {e}", file.display()),
        }
    }
}

/// Where the copy the alternates line `line` names is now, when it isn't there and `root` has it.
fn moved(root: &Path, line: &str) -> Option<String> {
    let was = Path::new(line.trim());
    let copy = was.parent().filter(|c| was.ends_with("objects") && c.parent().is_some_and(|p| p.ends_with(FOLDER)))?;
    let now = root.join(copy.file_name()?).join("objects");
    (was.is_absolute() && !was.exists() && now.is_dir()).then(|| crate::sys::forward_slashes(&now))
}

/// What goes in an agent's prompt, by its `projects`: the option of its clone command, and the line that says where the
/// copies are and how a clone it already has borrows. Both empty without a project on GitHub.
pub fn prompt_line(state: &AppState, projects: &[String]) -> (&'static str, String) {
    let copies: Vec<String> = projects.iter().filter_map(|p| Some(format!("`{p}`: `{}`", crate::sys::forward_slashes(&dir_of(state, &slug(state, p)?))))).collect();
    if copies.is_empty() {
        return ("", String::new());
    }
    let line = format!(
        "- `<copy>` is Loft's shared copy of a project's git history, which your clone borrows from, so it takes a few MB instead of the whole history: {}. Use each only for a clone of its own project, and leave `--reference-if-able '<copy>'` out for any other repository. When a copy isn't there yet, git says so and makes a full clone. Only read a copy: Loft updates it, and every clone that borrows breaks if something in it goes. A clone you already have borrows too once you run, one time, `test -d <copy>/objects && test ! -e <clone>/.git/objects/info/alternates && echo '<copy>/objects' > <clone>/.git/objects/info/alternates` and, only if that worked, `git -C <clone> repack -a -d -l -k`. That keeps every branch, stash, worktree and unpushed commit; if a step fails, the clone still works as it is: carry on with it.\n",
        copies.join(", ")
    );
    ("--reference-if-able '<copy>' ", line)
}

#[cfg(test)]
#[path = "shared_git_tests.rs"]
mod tests;
