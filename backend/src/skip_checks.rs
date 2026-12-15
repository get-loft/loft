//! A Delivery with Loft CI spends no GitHub Actions minutes before its PR is ready (#782, ADR 0012). Its tickets close on
//! their CI runs and GitHub's CI is checked once, on the ready PR, yet every push to the branch of a draft PR still ran
//! the repo's workflows (`push`, and `pull_request` on the draft). Loft cuts those runs without editing any workflow:
//! - **The mark.** Every commit a Delivery pushes to its branch ends with GitHub's trailer `skip-checks: true`, for which
//!   GitHub starts no `push` or `pull_request` workflow. It doesn't depend on the agent: every agent run gets two git
//!   hooks through its environment ([`agent_env`], git's config-based hooks, git 2.54 or newer), which run beside the
//!   repo's own. `commit-msg` adds the trailer to a commit made on such a branch, a merge of the base among them, and
//!   `pre-push` refuses a push to one whose last commit lacks it (a rebase, a fast-forward, `--no-verify`), saying how to
//!   add it. `[skip ci]` isn't used: anywhere in a squash's message, it would skip the base's CI after the merge.
//! - **Which branches.** Those of the Deliveries in work, before their PR is ready, in a project with Loft CI that
//!   didn't turn on GitHub CI with Loft CI (that project asked for GitHub's runs on every ticket): [`marks`]. Loft writes
//!   them to a file beside the hooks, which they read ([`follow`], every minute, and as a Delivery starts).
//! - **The ready commit.** A head with the mark would run no CI on the ready PR: as Loft marks the PR ready, it adds an
//!   empty commit without the mark on top of it, through GitHub's API ([`ready_commit`]), and follows that commit's CI.
//!   The last commit on the branch, it's also what a merge, a squash or a rebase leaves at the end of the base's
//!   message, so the base's CI runs after the merge.
//! - **The safety net.** A workflow run GitHub still starts for such a branch on a push or a pull request (a commit
//!   without the mark: a git older than the hooks, a push from outside Loft) is cancelled once Loft sees it, within a
//!   minute ([`follow`]).

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::json;

use crate::db::Delivery;
use crate::state::AppState;

/// GitHub's trailer that skips a commit's `push` and `pull_request` workflows.
pub const MARK: &str = "skip-checks: true";

/// The folder of the hooks and the branches they mark, next to the agents' workspaces folder.
const FOLDER: &str = "git-hooks";
/// The hooks' script, in [`FOLDER`].
const SCRIPT_FILE: &str = "skip-checks.sh";
/// The branches the hooks mark, in [`FOLDER`]: a line `<owner>/<repo>\t<branch>` each, the repo in lower case.
const BRANCHES_FILE: &str = "branches";

/// The message of the ready commit ([`ready_commit`]).
pub const READY_MESSAGE: &str = "Run the CI on the ready PR\n\nLoft CI checked each commit of this Delivery, whose commits skipped GitHub's workflows (`skip-checks: true`): this empty commit runs them once, on the ready PR.";

/// The hooks, run by `sh` as `skip-checks.sh commit-msg <file>` and `skip-checks.sh pre-push <remote> <url>`, with git's
/// own commands and `sed`, `grep` and `tr` (Git Bash has them on Windows).
const SCRIPT: &str = r#"#!/bin/sh
# Loft's git hooks for the branches of Deliveries with Loft CI (backend/src/skip_checks.rs). `commit-msg <file>` ends
# the message with the trailer `skip-checks: true`, for which GitHub runs no workflow; `pre-push <remote> <url>` refuses
# a push whose last commit lacks it. Only on the branches listed in `branches`, beside this file. Loft writes both
# files: a change to them is lost.
list="$(dirname "$0")/branches"
[ -s "$list" ] || exit 0
tab=$(printf '\t')

# The owner/repo of a remote URL or path, in lower case: the last two parts of it.
slug() {
	printf '%s\n' "$1" | tr 'A-Z\\' 'a-z/' | sed -e 's#/*$##' -e 's#\.git$##' -e 's#.*[:/]\([^:/]*/[^:/]*\)$#\1#'
}

listed() {
	grep -qxF "$1$tab$2" "$list"
}

case "$1" in
commit-msg)
	branch=$(git symbolic-ref -q --short HEAD) || exit 0
	remote=$(git config --get "branch.$branch.remote") || remote=origin
	url=$(git config --get "remote.$remote.url") || exit 0
	listed "$(slug "$url")" "$branch" || exit 0
	git interpret-trailers --in-place --where end --if-exists addIfDifferentNeighbor --trailer 'skip-checks: true' "$2"
	;;
pre-push)
	repo=$(slug "$3")
	refused=0
	while read -r lref lsha rref rsha; do
		case "$rref" in refs/heads/*) ;; *) continue ;; esac
		case "$lsha" in *[!0]*) ;; *) continue ;; esac
		branch=${rref#refs/heads/}
		listed "$repo" "$branch" || continue
		last=$(git log -1 --format=%B "$lsha" | sed -e '/^[[:space:]]*$/d' | tail -n 1)
		printf '%s\n' "$last" | grep -qiE '^skip-checks: ?true[[:space:]]*$' && continue
		echo "Loft refused this push: $branch is the branch of a Delivery with Loft CI, where every commit ends with the trailer \`skip-checks: true\` so GitHub runs no workflow on it (Loft CI checks it instead), and $(git rev-parse --short "$lsha"), the last commit pushed, doesn't. Add it to that commit if it's your own and not pushed yet (\`git commit --amend --no-edit --trailer 'skip-checks: true'\`), or add a commit with it on top (\`git commit --allow-empty -m 'Skip GitHub CI: Loft CI checks this Delivery' --trailer 'skip-checks: true'\`), then push again." >&2
		refused=1
	done
	exit $refused
	;;
esac
exit 0
"#;

/// Whether GitHub skips the workflows of a commit with this message: its last line that isn't blank is the trailer
/// `skip-checks: true` (or `skip-checks:true`).
pub fn marked(message: &str) -> bool {
    message.lines().rev().map(str::trim).find(|l| !l.is_empty()).is_some_and(|l| {
        let l = l.to_ascii_lowercase();
        l.strip_prefix("skip-checks:").is_some_and(|v| v.trim_start() == "true" && v.len() - v.trim_start().len() <= 1)
    })
}

fn folder(state: &AppState) -> PathBuf {
    let storage = state.cfg.storage_dir.as_path();
    storage.parent().unwrap_or(storage).join(FOLDER)
}

/// Writes the hooks' script, and an empty list of branches when there is none yet.
fn install(state: &AppState) -> std::io::Result<()> {
    let dir = folder(state);
    std::fs::create_dir_all(&dir)?;
    let script = dir.join(SCRIPT_FILE);
    if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
        write_atomic(&script, SCRIPT)?;
    }
    let branches = dir.join(BRANCHES_FILE);
    if !branches.exists() {
        write_atomic(&branches, "")?;
    }
    Ok(())
}

/// Writes `path` whole, so a hook never reads half of it.
fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// `s` in single quotes for `sh`.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The environment an agent's run gets so that git runs Loft's hooks: `GIT_CONFIG_*` entries for git's config-based
/// hooks, after any Loft's own environment already has. It writes nothing: [`follow`] writes the hooks, on the poller's
/// first tick, and a hook whose script isn't there yet does nothing (the safety net cancels what that lets through).
pub fn agent_env(state: &AppState) -> Vec<(String, String)> {
    let script = folder(state).join(SCRIPT_FILE);
    let script = quoted(&crate::sys::forward_slashes(&std::path::absolute(&script).unwrap_or(script)));
    // Git runs it as `sh -c '<command> "$@"'` with the hook's arguments: they go to the last command.
    let command = |event: &str| format!("test ! -f {script} || sh {script} {event}");
    let entries = [
        ("hook.loft-skip-checks.event".to_string(), "commit-msg".to_string()),
        ("hook.loft-skip-checks.command".to_string(), command("commit-msg")),
        ("hook.loft-skip-checks-push.event".to_string(), "pre-push".to_string()),
        ("hook.loft-skip-checks-push.command".to_string(), command("pre-push")),
    ];
    let first: usize = std::env::var("GIT_CONFIG_COUNT").ok().and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    let mut env = vec![("GIT_CONFIG_COUNT".to_string(), (first + entries.len()).to_string())];
    for (i, (key, value)) in entries.into_iter().enumerate() {
        env.push((format!("GIT_CONFIG_KEY_{}", first + i), key));
        env.push((format!("GIT_CONFIG_VALUE_{}", first + i), value));
    }
    env
}

/// How often Loft asks again whether a project has Loft CI, for [`marks`]: a submit asks anyway.
const ASK_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Whether the commits of `d` carry the mark now: a Delivery on GitHub in work whose PR isn't ready yet (the ready PR's
/// CI is GitHub's to run), in a project with Loft CI that didn't turn on `github_ci_with_loft_ci`. Loft CI is what a
/// ticket's CI run says, else what Loft read of the project in the last [`ASK_EVERY`], else asked now.
pub(crate) async fn marks(state: &AppState, d: &Delivery) -> bool {
    if d.local || d.branch.is_empty() || !d.final_ci.is_empty() || !crate::delivery::IN_WORK.contains(&d.state.as_str()) {
        return false;
    }
    if crate::project_settings::github_ci_with_loft_ci(state, &d.project) {
        return false;
    }
    if crate::delivery::used_loft_ci(d) {
        return true;
    }
    let key = d.project.trim().to_string();
    let recent = state.rt.lock().unwrap().loft_ci_asked.get(&key).is_some_and(|at| at.elapsed() < ASK_EVERY);
    match state.ci.known_on(&d.project).filter(|_| recent) {
        Some(on) => on,
        None => {
            state.rt.lock().unwrap().loft_ci_asked.insert(key, std::time::Instant::now());
            crate::loft_ci::is_on(state, &d.project).await.unwrap_or(false)
        }
    }
}

/// Writes the branches to mark, those of the Deliveries [`marks`] says, and cancels the workflow runs GitHub started
/// for them all the same. On every tick of the Delivery poller, and as a Delivery starts.
pub(crate) async fn follow(state: &AppState) {
    let mut marking = vec![];
    for s in crate::delivery::IN_WORK {
        for d in state.db.deliveries_in_state(s).unwrap_or_default() {
            if marks(state, &d).await {
                marking.push(d);
            }
        }
    }
    let lines: BTreeSet<String> = marking.iter().map(|d| format!("{}\t{}\n", d.repo.to_lowercase(), d.branch)).collect();
    if let Err(e) = write_branches(state, &lines.into_iter().collect::<String>()) {
        tracing::warn!("couldn't write the branches whose commits Loft marks for Loft CI: {e}");
    }
    for d in marking {
        if let Err(e) = cancel_runs(state, &d).await {
            tracing::warn!("delivery {}#{}: couldn't cancel the workflow runs of its branch: {e}", d.repo, d.spec);
        }
    }
}

/// [`follow`] in the background, as a Delivery starts: its Dev's first commit is marked without waiting for the tick.
pub(crate) fn follow_soon(state: &AppState) {
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        let state = state.clone();
        rt.spawn(async move { follow(&state).await });
    }
}

fn write_branches(state: &AppState, text: &str) -> std::io::Result<()> {
    install(state)?;
    let path = folder(state).join(BRANCHES_FILE);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text) {
        return Ok(());
    }
    write_atomic(&path, text)
}

/// The events a commit pushed to the branch starts workflows for, which the mark skips.
const MARKED_EVENTS: [&str; 2] = ["push", "pull_request"];

/// Cancels each workflow run of `d`'s branch not finished yet that a push or a pull request started: a commit without
/// the mark reached GitHub. Never the ready commit's ([`ready_commit`]), recorded before it's pushed.
async fn cancel_runs(state: &AppState, d: &Delivery) -> Result<(), String> {
    let path = format!("/repos/{}/actions/runs?branch={}&per_page=50", d.repo, crate::workflows::encode(&d.branch));
    let v = crate::github::get(state, &path).await.map_err(|e| e.to_string())?;
    for r in v["workflow_runs"].as_array().into_iter().flatten() {
        let Some(id) = r["id"].as_i64() else { continue };
        let leaked = r["status"] != "completed" && MARKED_EVENTS.iter().any(|e| r["event"] == *e) && r["head_branch"].as_str().is_none_or(|b| b == d.branch);
        if !leaked || (!d.final_ci_fix.is_empty() && r["head_sha"] == d.final_ci_fix.as_str()) {
            continue;
        }
        let sha = r["head_sha"].as_str().unwrap_or_default();
        match crate::github::request(state, reqwest::Method::POST, &format!("/repos/{}/actions/runs/{id}/cancel", d.repo), None).await {
            Ok(_) => tracing::info!(
                "delivery {}#{}: cancelled workflow run {id} ({}) of `{}`: with Loft CI its commits skip GitHub's workflows until the PR is ready",
                d.repo,
                d.spec,
                r["name"].as_str().unwrap_or("?"),
                sha.get(..7).unwrap_or(sha),
            ),
            // One that finished meanwhile can't be cancelled (409): nothing to do.
            Err(e) => tracing::warn!("delivery {}#{}: couldn't cancel workflow run {id}: {e}", d.repo, d.spec),
        }
    }
    Ok(())
}

/// As `d`'s PR goes ready: when `head`, its newest commit, carries the mark, an empty commit without it on top of it on
/// `branch`, made through GitHub's API so that GitHub's CI runs once, on the ready PR. `record` keeps its SHA on the
/// Delivery before it's pushed (the safety net leaves its runs alone). The new commit's SHA, or None when `head` has no
/// mark, so its CI runs already.
pub(crate) async fn ready_commit(state: &AppState, repo: &str, branch: &str, head: &str, record: impl FnOnce(&str)) -> Result<Option<String>, String> {
    let c = crate::github::get(state, &format!("/repos/{repo}/git/commits/{head}")).await.map_err(|e| format!("GitHub didn't give its newest commit `{}`: {e}", short(head)))?;
    if !marked(c["message"].as_str().unwrap_or_default()) {
        return Ok(None);
    }
    let tree = c["tree"]["sha"].as_str().ok_or_else(|| format!("GitHub gave its newest commit `{}` no tree", short(head)))?;
    let body = json!({ "message": READY_MESSAGE, "tree": tree, "parents": [head] });
    let made = crate::github::request(state, reqwest::Method::POST, &format!("/repos/{repo}/git/commits"), Some(body)).await.map_err(|e| format!("GitHub refused to make it: {e}"))?;
    let sha = made["sha"].as_str().ok_or("GitHub gave it no SHA")?.to_string();
    record(&sha);
    let path = format!("/repos/{repo}/git/refs/heads/{}", crate::workflows::encode(branch));
    crate::github::request(state, reqwest::Method::PATCH, &path, Some(json!({ "sha": sha, "force": false }))).await.map_err(|e| format!("GitHub refused to push it to {branch}: {e}"))?;
    Ok(Some(sha))
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;
    use std::path::Path;

    /// A workflow run as GitHub lists it.
    pub(crate) fn run(id: i64, status: &str, event: &str, branch: &str, sha: &str) -> Value {
        json!({ "id": id, "name": "CI", "status": status, "event": event, "head_branch": branch, "head_sha": sha })
    }

    /// The branches the hooks mark now, as their file lists them.
    pub(crate) fn branches(st: &AppState) -> String {
        std::fs::read_to_string(folder(st).join(BRANCHES_FILE)).unwrap_or_default()
    }

    /// Commits `file` changed, with the hooks of `env`.
    pub(crate) fn commit_file(dir: &Path, env: &[(String, String)], file: &str, msg: &str) {
        std::fs::write(dir.join(file), msg).unwrap();
        git(dir, env, &["add", file]).unwrap();
        git(dir, env, &["commit", "-q", "-m", msg]).unwrap();
    }

    #[test]
    fn a_message_is_marked_when_its_last_line_is_the_trailer() {
        assert!(marked("Fix\n\nRefs #1\n\nskip-checks: true\n"));
        assert!(marked("Fix\n\nCo-Authored-By: A <a@a>\nskip-checks:true"));
        assert!(marked("Fix\n\nSkip-Checks: True  \n\n"));
        assert!(!marked("Fix\n\nskip-checks: true\n\nCo-Authored-By: A <a@a>"), "not at the end");
        assert!(!marked("Fix [skip ci]"));
        assert!(!marked("skip-checks:  true"));
        assert!(!marked("skip-checks: false"));
        assert!(!marked(""));
        assert!(!marked(READY_MESSAGE));
    }

    /// Git in `dir` with the hooks an agent's run gets from `env`, as the agent's user `t`: its output, or Err with
    /// what it said when it failed.
    pub(crate) fn git(dir: &Path, env: &[(String, String)], args: &[&str]) -> Result<String, String> {
        let mut cmd = crate::sys::command("git");
        cmd.arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().unwrap();
        if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
    }

    /// The whole message of commit `rev` in `dir`.
    pub(crate) fn message(dir: &Path, rev: &str) -> String {
        git(dir, &[], &["log", "-1", "--format=%B", rev]).unwrap()
    }

    /// A bare repo `octo/<name>.git` with `main` holding one commit, and an agent's clone of it on `branch`, made from
    /// `main`: the clone, and a second clone to push the base from.
    pub(crate) fn clones(name: &str, branch: &str) -> (PathBuf, PathBuf) {
        let base = crate::testdir::for_this_test("skip-checks");
        let origin = base.join("octo").join(format!("{name}.git"));
        std::fs::create_dir_all(&origin).unwrap();
        git(&origin, &[], &["init", "-q", "--bare", "-b", "main"]).unwrap();
        let other = base.join("other");
        git(&base, &[], &["clone", "-q", origin.to_str().unwrap(), other.to_str().unwrap()]).unwrap();
        git(&other, &[], &["symbolic-ref", "HEAD", "refs/heads/main"]).unwrap();
        git(&other, &[], &["commit", "-q", "--allow-empty", "-m", "Start"]).unwrap();
        git(&other, &[], &["push", "-q", "origin", "main"]).unwrap();
        let work = base.join("work");
        git(&base, &[], &["clone", "-q", origin.to_str().unwrap(), work.to_str().unwrap()]).unwrap();
        git(&work, &[], &["switch", "-q", "-c", branch, "origin/main"]).unwrap();
        (work, other)
    }

    #[tokio::test]
    async fn the_hooks_mark_commits_only_on_a_listed_branch_and_refuse_a_push_of_one_without_the_mark() {
        let st = crate::planning::tests::state();
        let env = agent_env(&st);
        assert_eq!(env.iter().find(|(k, _)| k == "GIT_CONFIG_COUNT").map(|(_, v)| v.as_str()), Some("4"));
        let (work, _) = clones("hooked", "spec/7-x");
        // Before Loft wrote the hooks, they do nothing.
        assert!(!folder(&st).join(SCRIPT_FILE).exists());
        git(&work, &env, &["commit", "-q", "--allow-empty", "-m", "Early"]).unwrap();
        assert_eq!(message(&work, "HEAD"), "Early");
        write_branches(&st, "octo/hooked\tspec/7-x\n").unwrap();

        // On the listed branch: marked, after the trailers it had.
        git(&work, &env, &["commit", "-q", "--allow-empty", "-m", "Build #8\n\nRefs #8\n\nCo-Authored-By: A <a@a>"]).unwrap();
        assert_eq!(message(&work, "HEAD"), "Build #8\n\nRefs #8\n\nCo-Authored-By: A <a@a>\nskip-checks: true");
        // An amend keeps one mark, at the end.
        git(&work, &env, &["commit", "-q", "--amend", "--no-edit", "--allow-empty"]).unwrap();
        assert_eq!(message(&work, "HEAD"), "Build #8\n\nRefs #8\n\nCo-Authored-By: A <a@a>\nskip-checks: true");
        git(&work, &env, &["push", "-q", "-u", "origin", "spec/7-x"]).unwrap();

        // `--no-verify` skips the commit hook: the push hook refuses that commit, saying how to add the mark.
        git(&work, &env, &["commit", "-q", "--no-verify", "--allow-empty", "-m", "Unmarked"]).unwrap();
        let refused = git(&work, &env, &["push", "-q", "origin", "spec/7-x"]).unwrap_err();
        assert!(refused.contains("Loft refused this push: spec/7-x is the branch of a Delivery with Loft CI") && refused.contains("git commit --amend --no-edit --trailer 'skip-checks: true'"), "{refused}");
        git(&work, &env, &["commit", "-q", "--amend", "--no-edit", "--allow-empty", "--no-verify", "--trailer", MARK]).unwrap();
        git(&work, &env, &["push", "-q", "origin", "spec/7-x"]).unwrap();

        // Another branch, another repo's branch of the same name, or none listed: nothing is marked or refused.
        git(&work, &env, &["switch", "-q", "-c", "spec/9-y"]).unwrap();
        git(&work, &env, &["commit", "-q", "--allow-empty", "-m", "Elsewhere"]).unwrap();
        assert_eq!(message(&work, "HEAD"), "Elsewhere");
        git(&work, &env, &["push", "-q", "origin", "spec/9-y"]).unwrap();
        write_branches(&st, "octo/other\tspec/7-x\n").unwrap();
        git(&work, &env, &["switch", "-q", "spec/7-x"]).unwrap();
        git(&work, &env, &["commit", "-q", "--allow-empty", "-m", "Not listed"]).unwrap();
        assert_eq!(message(&work, "HEAD"), "Not listed");
        git(&work, &env, &["push", "-q", "origin", "spec/7-x"]).unwrap();
    }

    #[test]
    fn the_hooks_come_after_the_git_config_loft_itself_was_given() {
        let st = crate::planning::tests::state();
        let env = agent_env(&st);
        let keys: Vec<&str> = env.iter().filter(|(k, _)| k.starts_with("GIT_CONFIG_KEY_")).map(|(k, _)| k.as_str()).collect();
        let first: usize = std::env::var("GIT_CONFIG_COUNT").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        assert_eq!(keys, (first..first + 4).map(|i| format!("GIT_CONFIG_KEY_{i}")).collect::<Vec<_>>());
        let command = &env.iter().find(|(_, v)| v.ends_with(" commit-msg")).unwrap().1;
        assert!(command.starts_with("test ! -f '") && command.ends_with(&format!("{SCRIPT_FILE}' commit-msg")) && !command.contains('\\'), "{command}");
    }

    /// The base's push after a merge of a Delivery's branch, by each of GitHub's merge methods: the message GitHub writes
    /// for it ends with the last commit's, the ready commit's, so it carries no mark and the base's CI runs.
    #[test]
    fn after_a_merge_a_squash_or_a_rebase_the_bases_push_carries_no_mark() {
        let st = crate::planning::tests::state();
        let env = agent_env(&st);
        let (work, other) = clones("merged", "spec/40-rounds");
        write_branches(&st, "octo/merged\tspec/40-rounds\n").unwrap();
        commit_file(&work, &env, "a.txt", "Build #41\n\nRefs #41");
        commit_file(&work, &env, "b.txt", "Build #42\n\nRefs #42");
        // The ready commit, as GitHub's API makes it: no hook runs.
        git(&work, &[], &["commit", "-q", "--allow-empty", "-m", READY_MESSAGE]).unwrap();
        let commits: Vec<String> = git(&work, &[], &["rev-list", "--reverse", "origin/main..HEAD"]).unwrap().lines().map(String::from).collect();
        let messages: Vec<String> = commits.iter().map(|c| message(&work, c)).collect();
        assert_eq!(messages.iter().map(|m| marked(m)).collect::<Vec<_>>(), [true, true, false]);
        // The base moved on meanwhile.
        commit_file(&other, &[], "c.txt", "Elsewhere on main");
        git(&other, &[], &["push", "-q", "origin", "main"]).unwrap();
        git(&work, &[], &["fetch", "-q", "origin"]).unwrap();
        let merge = |how: &str| -> String {
            git(&work, &[], &["switch", "-q", "-C", &format!("main-{how}"), "origin/main"]).unwrap();
            match how {
                // "Merge pull request #500 from octo/spec/40-rounds", then the PR's title.
                "merge" => git(&work, &[], &["merge", "-q", "--no-ff", "spec/40-rounds", "-m", "Merge pull request #500 from octo/spec/40-rounds\n\nLoft CI rounds"]).unwrap(),
                // The PR's title, then each commit's message as a list item, oldest first.
                "squash" => {
                    git(&work, &[], &["merge", "-q", "--squash", "spec/40-rounds"]).unwrap();
                    let list: Vec<String> = messages.iter().map(|m| format!("* {m}")).collect();
                    git(&work, &[], &["commit", "-q", "-m", &format!("Loft CI rounds (#500)\n\n{}", list.join("\n\n"))]).unwrap()
                }
                // Each commit again, on the base: the push's last one is the ready commit.
                _ => {
                    git(&work, &[], &["switch", "-q", "-C", "rebased", "spec/40-rounds"]).unwrap();
                    git(&work, &[], &["rebase", "-q", "origin/main"]).unwrap();
                    git(&work, &[], &["switch", "-q", "-C", &format!("main-{how}"), "rebased"]).unwrap()
                }
            };
            message(&work, "HEAD")
        };
        for how in ["merge", "squash", "rebase"] {
            let m = merge(how);
            assert!(!marked(&m), "{how}: {m}");
        }
        assert!(merge("squash").starts_with("Loft CI rounds (#500)\n\n* Build #41\n\nRefs #41\n\nskip-checks: true\n\n"));
        assert_eq!(merge("rebase"), READY_MESSAGE);
    }
}
