//! Real git throughout: a folder of bare repos stands for GitHub, the clones are made by the commands the prompt gives.

use super::*;
use crate::db::Agent;

fn git(dir: &Path) -> std::process::Command {
    let mut cmd = crate::sys::command("git");
    cmd.arg("-C").arg(dir).args(crate::testdir::NO_MAINTENANCE).args(["-c", "user.name=T", "-c", "user.email=t@example.com"]).env("GIT_CONFIG_GLOBAL", "/dev/null");
    cmd
}

fn sh(dir: &Path, args: &[&str]) -> String {
    let out = git(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn has(dir: &Path, sha: &str) -> bool {
    git(dir).args(["cat-file", "-e", sha]).output().unwrap().status.success()
}

/// A commit of file `name`, 200 KB no compression shrinks: its SHA.
fn commit(dir: &Path, name: &str, seed: u64) -> String {
    std::fs::write(dir.join(name), crate::git_gc::tests::noise(200_000, seed)).unwrap();
    sh(dir, &["add", name]);
    sh(dir, &["commit", "-q", "-m", name]);
    sh(dir, &["rev-parse", "HEAD"])
}

/// The bytes of the files under `dir`.
fn bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| if e.file_type().unwrap().is_dir() { bytes(&e.path()) } else { e.metadata().unwrap().len() }).sum()
}

struct Rig {
    st: AppState,
    agent: Agent,
    /// A clone that stands for other people's work on GitHub.
    others: PathBuf,
    /// The repo on "GitHub".
    github: PathBuf,
    main: String,
    feat: String,
    shots: String,
}

/// Agent Worker of project `demo`, on GitHub as Lender/Demo: `main`, `feat` and `pr-assets`, one commit each.
fn rig() -> Rig {
    let st = crate::tasks::tests::state();
    // A remote at a path through `github.com` is GitHub to the git check.
    let base = crate::testdir::for_this_test("shared-git").canonical().unwrap().join("github.com");
    let github = base.join("lender/demo.git");
    std::fs::create_dir_all(&github).unwrap();
    sh(&github, &["init", "-q", "--bare", "-b", "main"]);
    let others = base.join("others");
    sh(&base, &["clone", "-q", github.to_str().unwrap(), others.to_str().unwrap()]);
    sh(&others, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let main = commit(&others, "a", 1);
    sh(&others, &["switch", "-q", "-c", "feat"]);
    let feat = commit(&others, "b", 2);
    sh(&others, &["switch", "-q", "--orphan", "pr-assets"]);
    let shots = commit(&others, "shot", 3);
    sh(&others, &["push", "-q", "origin", "main", "feat", "pr-assets"]);
    sh(&others, &["switch", "-q", "main"]);
    *st.shared_git.fake_github.lock().unwrap() = Some(base);
    project(&st, "demo", "git@github.com:Lender/Demo.git");
    let agent = crate::tasks::tests::agent(&st, "Worker");
    let agent = st.db.update_agent(&agent.id, |a| a.projects = vec!["demo".into()]).unwrap().unwrap();
    std::fs::create_dir_all(crate::agents::workspace(&st, &agent.id)).unwrap();
    Rig { st, agent, others, github, main, feat, shots }
}

fn project(st: &AppState, name: &str, origin: &str) {
    let dir = st.settings.boot().projects_dir.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    sh(&dir, &["init", "-q"]);
    sh(&dir, &["remote", "add", "origin", origin]);
}

impl Rig {
    fn ws(&self) -> PathBuf {
        crate::agents::workspace(&self.st, &self.agent.id).canonical().unwrap()
    }

    fn copy(&self) -> PathBuf {
        dir_of(&self.st, "lender/demo")
    }

    async fn update(&self) -> Result<(), String> {
        update(&self.st, "demo", &self.copy()).await
    }

    /// As if the last update was `ago`.
    fn aged(&self, ago: Duration) {
        self.st.shared_git.tried.lock().unwrap().clear();
        crate::testdir::set_modified(&self.copy().join("FETCH_HEAD"), SystemTime::now() - ago);
    }

    /// Runs the prompt's command that starts with `start`, for the clone `name`, in the workspace.
    /// GitHub is a `file://` URL: from a plain path git would link every object, `pr-assets` too.
    fn told(&self, start: &str, name: &str) -> std::process::Output {
        let p = crate::agents::system_prompt(&self.st, &self.agent);
        assert!(p.contains("--reference-if-able '<copy>' <url>"), "quoted: the data folder may have a space in its path");
        let command = p.split('`').find(|c| c.starts_with(start)).unwrap_or_else(|| panic!("no command {start}"));
        let path = |p: &Path| crate::sys::forward_slashes(p);
        // `file:///C:/…` on Windows.
        let url = format!("file:///{}", path(&self.github).trim_start_matches('/'));
        let command = command.replace("<copy>", &path(&self.copy())).replace("<url>", &url).replace("<clone>", &path(&self.ws().join(name)));
        crate::sys::command(crate::sys::program("bash")).arg("-c").arg(command).current_dir(self.ws()).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap()
    }

    fn cloned(&self, name: &str) -> PathBuf {
        let out = self.told("git clone --single-branch", name);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let clone = self.ws().join(name);
        sh(&clone, &["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
        sh(&clone, &["config", "--add", "remote.origin.fetch", "^refs/heads/pr-assets"]);
        sh(&clone, &["fetch", "-q", "origin"]);
        clone
    }

    fn item(&self) -> Copy {
        // Not the last walk, which is reused for a minute.
        copies(&self.st, &crate::sweep::walk_lent(&self.st.cfg.storage_dir.canonical().unwrap())).into_iter().next().expect("a copy")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_of_an_agent_of_the_project_makes_the_copy_with_every_branch_but_pr_assets() {
    let r = rig();
    wanted(&r.st, &r.agent.id);
    crate::agents::tests::until("the copy", 30, || r.copy().is_dir()).await;
    assert!(has(&r.copy(), &r.main) && has(&r.copy(), &r.feat));
    assert!(!has(&r.copy(), &r.shots), "no PR images");
    assert!(!unfinished(&r.copy()).exists());
    assert_eq!(r.copy().file_name().unwrap(), "lender+demo.git", "one for the repo, whatever the case of its origin");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_not_on_github_has_no_copy_and_its_agent_is_told_nothing_of_one() {
    let r = rig();
    project(&r.st, "local", "/somewhere/local.git");
    project(&r.st, "secret", "git@github.com:lender/secret.git");
    let a = r.st.db.update_agent(&r.agent.id, |a| a.projects = vec!["local".into()]).unwrap().unwrap();
    wanted(&r.st, &a.id);
    let p = crate::agents::system_prompt(&r.st, &a);
    assert!(p.contains("`git clone --single-branch <url> <clone>`") && !p.contains(FOLDER), "as before");
    // Another agent is told of its own project's only.
    let p = crate::agents::system_prompt(&r.st, &r.agent);
    assert!(p.contains(&format!("`demo`: `{}`", crate::sys::forward_slashes(&r.copy()))));
    assert!(!p.contains("secret"));
    assert!(!root(&r.st).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_updated_at_most_once_a_day_and_a_failed_make_leaves_nothing() {
    let r = rig();
    std::fs::rename(&r.github, r.github.with_extension("away")).unwrap();
    assert!(r.update().await.is_err());
    assert!(!r.copy().exists() && !unfinished(&r.copy()).exists());
    std::fs::rename(r.github.with_extension("away"), &r.github).unwrap();
    r.update().await.unwrap();
    assert!(!r.copy().exists(), "tried again only a day later");
    r.st.shared_git.tried.lock().unwrap().clear();
    // Left by a Loft that stopped in the middle of it.
    std::fs::create_dir_all(unfinished(&r.copy()).join("objects")).unwrap();
    r.update().await.unwrap();
    assert!(r.copy().is_dir());

    let new = commit(&r.others, "c", 4);
    sh(&r.others, &["push", "-q", "origin", "main"]);
    // Also in a Loft that just started, by what the disk says.
    r.aged(EVERY - Duration::from_secs(60));
    r.update().await.unwrap();
    assert!(!has(&r.copy(), &new));
    r.aged(EVERY);
    r.update().await.unwrap();
    assert!(has(&r.copy(), &new));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_clone_borrows_and_without_a_copy_the_same_command_makes_a_full_one() {
    let r = rig();
    let full = r.cloned("full");
    assert!(!full.join(".git/objects/info/alternates").exists() && has(&full, &r.feat) && !has(&full, &r.shots));
    r.update().await.unwrap();
    let small = r.cloned("small");
    assert!(has(&small, &r.main) && has(&small, &r.feat));
    assert!(bytes(&full.join(".git/objects")) > 200_000, "{}", bytes(&full.join(".git/objects")));
    assert!(bytes(&small.join(".git/objects")) < 20_000, "{}", bytes(&small.join(".git/objects")));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_existing_clone_borrows_and_keeps_its_branches_stash_worktree_and_unpushed_commits() {
    let r = rig();
    let clone = r.cloned("demo");
    let unpushed = commit(&clone, "mine", 5);
    std::fs::write(clone.join("mine"), "stashed").unwrap();
    sh(&clone, &["stash", "-q"]);
    let stash = sh(&clone, &["rev-parse", "stash"]);
    // A commit nothing names any more, as what a stopped rebase put aside.
    let loose = sh(&clone, &["commit-tree", "-m", "aside", "HEAD^{tree}"]);
    sh(&clone, &["worktree", "add", "-q", "-b", "side", r.ws().join("side").to_str().unwrap()]);
    let side = commit(&r.ws().join("side"), "s", 6);
    std::fs::write(r.ws().join("side/staged"), "staged").unwrap();
    sh(&r.ws().join("side"), &["add", "staged"]);
    sh(&clone, &["repack", "-a", "-d", "-k", "-q"]);
    let before = bytes(&clone.join(".git/objects"));

    // With no copy there, the first step stops and nothing changed.
    assert!(!r.told("test -d <copy>/objects", "demo").status.success());
    assert!(!clone.join(".git/objects/info/alternates").exists());
    r.update().await.unwrap();
    assert!(r.told("test -d <copy>/objects", "demo").status.success());
    sh(&clone, &["status"]);
    let out = r.told("git -C <clone> repack", "demo");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!r.told("test -d <copy>/objects", "demo").status.success(), "one time");

    for sha in [&unpushed, &stash, &loose, &side, &r.main, &r.feat] {
        assert!(has(&clone, sha), "{sha}");
    }
    sh(&clone, &["fsck", "--full"]);
    sh(&clone, &["stash", "pop", "-q"]);
    assert_eq!(std::fs::read_to_string(clone.join("mine")).unwrap(), "stashed");
    assert_eq!(sh(&r.ws().join("side"), &["status", "--porcelain"]), "A  staged");
    let after = bytes(&clone.join(".git/objects"));
    assert!(before - after > 200_000, "{before} to {after}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_deleted_or_force_pushed_on_github_stays_whole_for_a_clone_that_borrowed_it() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.cloned("demo");
    sh(&clone, &["branch", "kept", "origin/feat"]);
    sh(&r.others, &["push", "-q", "origin", ":feat"]);
    // A branch where the old one was a folder's name, and `main` rewritten.
    sh(&r.others, &["push", "-q", "origin", "main:refs/heads/feat/two"]);
    sh(&r.others, &["commit", "-q", "--amend", "-m", "rewritten"]);
    sh(&r.others, &["push", "-q", "--force", "origin", "main"]);
    r.aged(EVERY);
    r.update().await.unwrap();
    assert_eq!(sh(&r.copy(), &["for-each-ref", "--format=%(refname)"]), "refs/heads/feat/two\nrefs/heads/main");
    // Nor does any cleanup of git's own take them.
    for args in [&["gc", "--prune=now", "-q"][..], &["gc", "--auto"], &["prune", "--expire=now"], &["repack", "-a", "-d", "-q"], &["maintenance", "run"]] {
        let _ = git(&r.copy()).args(args).output().unwrap();
    }
    assert!(has(&r.copy(), &r.feat) && has(&r.copy(), &r.main));
    sh(&clone, &["fsck", "--full"]);
    sh(&clone, &["switch", "-q", "kept"]);
    assert!(clone.join("b").is_file());
}

/// Its GitHub is a folder named like the url: a Unix path, as in the git check's own tests.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_git_check_works_on_a_clone_that_borrows() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.cloned("demo");
    sh(&clone, &["remote", "set-url", "origin", r.github.to_str().unwrap()]);
    crate::git_check::FAKE_GITHUB.lock().unwrap().push(("lender/demo".into(), Some(r.github.clone())));
    let storage = r.st.cfg.storage_dir.clone();
    let check = async || crate::git_check::run(&storage, &r.agent.id, "demo", &[]).await;
    assert_eq!(check().await.state, "safe", "{:?}", check().await.lines);
    // Commits the copy has and GitHub no longer does are the clone's alone to lose.
    sh(&clone, &["branch", "kept", "origin/feat"]);
    sh(&r.others, &["push", "-q", "origin", ":feat"]);
    let c = check().await;
    assert_eq!((c.state, c.lines), ("unsafe", vec!["1 commit not pushed (kept)".to_string()]));
    sh(&clone, &["branch", "-D", "kept"]);
    commit(&clone, "mine", 7);
    let c = check().await;
    assert_eq!((c.state, c.lines), ("unsafe", vec!["1 commit not pushed (main)".to_string()]));
}

/// The copy drops a branch GitHub doesn't have, and the Sweep deletes it: a commit pushed only there isn't safe.
#[tokio::test(flavor = "multi_thread")]
async fn a_commit_pushed_only_to_a_copy_counts_as_not_pushed() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.ws().join("demo");
    sh(&r.ws(), &["clone", "-q", r.copy().to_str().unwrap(), "demo"]);
    sh(&clone, &["switch", "-q", "-c", "work"]);
    commit(&clone, "mine", 8);
    sh(&clone, &["push", "-q", "origin", "work"]);
    let c = crate::git_check::run(&r.st.cfg.storage_dir, &r.agent.id, "demo", &[]).await;
    assert_eq!(c.state, "unsafe", "{:?}", c.lines);
    assert!(c.lines.iter().any(|l| l.contains("not pushed") && l.contains("work")), "{:?}", c.lines);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_daily_cleanup_works_on_a_clone_that_borrows() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.cloned("demo");
    let mine = commit(&clone, "mine", 7);
    assert_eq!(crate::git_gc::gc(&r.st.cfg.storage_dir, &r.agent.id, "demo", crate::git_gc::TIMEOUT).await, crate::git_gc::Gc::Done);
    assert!(has(&clone, &mine) && has(&clone, &r.main));
    sh(&clone, &["fsck", "--full"]);
    let size = bytes(&clone.join(".git/objects"));
    assert!(size < 250_000, "only its own commit, not what it borrows: {size}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_is_deleted_only_when_no_clone_borrows_and_no_agent_of_the_project_works() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.cloned("demo");
    let (st, copy) = (r.st.clone(), r.copy());
    assert_eq!(r.item().blocked.as_deref(), Some("1 clone borrows from it"));
    r.aged(Duration::from_secs(30 * 24 * 60 * 60));
    let week = Duration::from_secs(7 * 24 * 60 * 60);
    assert_eq!(remove(&st, &copy), Err("1 clone borrows from it".into()));
    // A clone whose alternates can't be read may borrow from any.
    let alternates = clone.join(".git/objects/info/alternates");
    std::fs::remove_file(&alternates).unwrap();
    std::fs::create_dir(&alternates).unwrap();
    assert!(remove(&st, &copy).is_err());

    std::fs::remove_dir_all(&clone).unwrap();
    st.rt.lock().unwrap().running.insert(r.agent.id.clone(), Default::default());
    assert_eq!(remove(&st, &copy), Err("an agent of the project is working".into()), "it may be cloning");
    st.rt.lock().unwrap().running.clear();
    {
        let _updating = st.shared_git.work.lock().await;
        assert!(remove(&st, &copy).is_err());
    }
    assert!(has(&copy, &r.main), "whole so far");
    // The Sweep leaves one an agent of the project ran with within the clone days.
    r.aged(week - Duration::from_secs(60));
    assert!(sweep(&st, week).is_empty() && copy.is_dir());
    r.aged(week);
    std::fs::create_dir_all(root(&st).join("lender+half.new")).unwrap();
    let lines = sweep(&st, week);
    assert!(lines.iter().all(|l| l.error.is_none()), "{lines:?}");
    assert_eq!(lines.iter().map(|l| l.rel.as_str()).collect::<Vec<_>>(), ["shared-git/lender+demo.git", "shared-git/lender+half.new"]);
    assert!(std::fs::read_dir(root(&st)).unwrap().next().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn clean_all_lists_the_copy_with_its_size_among_the_clones_and_deletes_it_once_nothing_borrows() {
    let r = rig();
    r.update().await.unwrap();
    let path = r.copy();
    let list = async || {
        let q = axum::extract::Query(serde_json::from_value(serde_json::json!({})).unwrap());
        crate::sweep::preview(axum::extract::State(r.st.clone()), q).await.0.items.into_iter().find(|i| i.kind == "shared_git")
    };
    let clean = async |agent: Option<&str>| {
        let body = serde_json::from_value(serde_json::json!({ "agent": agent, "paths": [&path] })).unwrap();
        crate::sweep::clean(axum::extract::State(r.st.clone()), axum::Json(body)).await.0
    };
    let i = list().await.expect("its row");
    assert_eq!((i.name.as_str(), i.category, i.ticked, i.agent.as_str()), ("Shared git history of lender/demo", "clones", false, ""));
    assert!(i.bytes > 200_000, "{}", i.bytes);
    let clone = r.cloned("demo");
    let l = clean(None).await;
    assert_eq!(l.skipped.iter().map(|s| s.reason.as_str()).collect::<Vec<_>>(), ["kept: 1 clone borrows from it"]);
    std::fs::remove_dir_all(clone).unwrap();
    assert_eq!(clean(Some(&r.agent.id)).await.skipped[0].reason, "not in this agent's workspace");
    assert!(path.is_dir());
    assert_eq!(clean(None).await.removed, 1);
    assert!(!path.exists() && list().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn clones_that_borrow_keep_working_when_lofts_data_folder_moved() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.cloned("demo");
    let alternates = clone.join(".git/objects/info/alternates");
    // Where the data folder was, and a repo of the agent's own it borrows from too.
    let own = r.ws().join("own");
    std::fs::create_dir_all(&own).unwrap();
    sh(&own, &["init", "-q"]);
    let own = own.join(".git/objects").to_str().unwrap().to_string();
    let was = crate::sys::forward_slashes(&r.others.with_file_name("was"));
    std::fs::write(&alternates, format!("{was}/loft-1a2b3c4d/shared-git/lender+demo.git/objects\n{own}\n")).unwrap();
    assert!(!has(&clone, &r.main), "broken by the move");
    repoint(&r.st);
    assert!(has(&clone, &r.main));
    sh(&clone, &["fsck", "--full"]);
    let text = std::fs::read_to_string(&alternates).unwrap();
    assert_eq!(text, format!("{}\n{own}\n", crate::sys::forward_slashes(&r.copy().join("objects"))));
    // One with no copy here, or that isn't a shared copy, stays as written.
    let odd = format!("{was}/shared-git/lender+other.git/objects\n{was}/elsewhere/lender+demo.git/objects\n");
    std::fs::write(&alternates, &odd).unwrap();
    repoint(&r.st);
    assert_eq!(std::fs::read_to_string(&alternates).unwrap(), odd);
}

/// The hook reads the shell text on every OS; the folders compared here are Unix paths.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn agents_read_a_copy_and_the_checkout_guard_refuses_changes_to_it() {
    let r = rig();
    r.update().await.unwrap();
    let clone = r.cloned("demo");
    let (copy, at) = (r.copy().display().to_string(), clone.display().to_string());
    let storage = r.st.cfg.storage_dir.canonical().unwrap();
    let refused = |command: &str| crate::kill_guard::refused(command, &clone, &storage);
    for command in [
        format!("git -C {copy} gc --prune=now"),
        format!("git --git-dir={copy} repack -a -d"),
        format!("cd {copy} && git update-ref -d refs/heads/main"),
        format!("git -C {copy} config extensions.preciousObjects false"),
        format!("rm -rf {copy}"),
        format!("rm -rf {copy}/objects/*"),
        format!("cd {copy}/.. && rm -r lender+demo.git"),
        format!("mv {copy} /tmp/x"),
        format!("rm -rf {}", root(&r.st).display()),
    ] {
        assert!(refused(&command).is_some_and(|w| w.contains("shared copy")), "should refuse: {command}");
    }
    for command in [
        format!("git -C {copy} log --oneline -3"),
        format!("git clone --single-branch --reference-if-able {copy} https://github.com/lender/demo.git {at}2"),
        format!("test -d {copy}/objects && test ! -e {at}/.git/objects/info/alternates && echo '{copy}/objects' > {at}/.git/objects/info/alternates"),
        format!("git -C {at} repack -a -d -l -k"),
        format!("rm -rf {at}/target"),
        "git gc".into(),
    ] {
        assert_eq!(refused(&command), None, "should run: {command}");
    }
}
