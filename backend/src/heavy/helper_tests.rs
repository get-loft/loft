//! Heavy jobs on a Helper Mac, with the real programs: this Loft's server, `loft helper` with a home and a folder of its
//! own, and `loft-heavy`.

use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};
use std::time::Duration;

use sha2::Digest;

use super::super::{MARK, URL_VAR};
use super::*;
use crate::agents::tests::until;
use crate::agents::{loft_exe, workspace};
use crate::sys::command;

/// `loft helper`, as the service of another Mac's user, whose folder is `folder`.
struct Attic {
    id: String,
    folder: crate::testdir::TempDir,
    child: Child,
}

impl Drop for Attic {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // As the next one does as it starts.
        super::super::helper::end_left(&self.folder);
    }
}

fn start(folder: &Path) -> Child {
    std::fs::create_dir_all(folder.join("home")).unwrap();
    command(loft_exe().unwrap()).args([crate::helpers::ARG.as_ref(), folder.as_os_str()]).env("HOME", folder.join("home")).env("SHELL", "/bin/zsh").env_remove(MARK).stdout(Stdio::null()).spawn().unwrap()
}

/// Allows a Helper Mac called `name` and starts it, once Loft can give it jobs.
async fn attic(st: &AppState, name: &str) -> Attic {
    let folder = crate::testdir::TempDir::new("helper");
    let id = uuid::Uuid::new_v4().to_string();
    let key = format!("key-{id}");
    let hash: String = sha2::Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    st.db.save_helper_mac(&id, name, &hash, &now()).unwrap();
    std::fs::write(folder.join("key"), key).unwrap();
    std::fs::write(folder.join("url"), url(st, "")).unwrap();
    let child = start(&folder);
    let attic = Attic { id, folder, child };
    until("the helper to call (the loft program next to these tests must be of the same commit: cargo build)", 30, || crate::helpers::ready(st).iter().any(|m| m.id == attic.id)).await;
    attic
}

impl Attic {
    /// Its copy of `a`'s workspace.
    fn copy(&self, a: &Agent) -> PathBuf {
        self.folder.join("workspaces").join(&a.id)
    }
}

/// A Loft that answers, an agent, and its workspace with the folder `game` in it.
async fn setup() -> (AppState, Agent, PathBuf) {
    let mut st = crate::tasks::tests::state();
    serve(&mut st).await;
    let a = agent(&st, "Ann", "");
    let ws = workspace(&st, &a.id);
    std::fs::create_dir_all(ws.join("game/art")).unwrap();
    std::fs::write(ws.join("game/scene"), "a scene").unwrap();
    std::fs::write(ws.join("game/art/tree"), "a tree").unwrap();
    // SAFETY: no pointers.
    crate::processes::record(&st.cfg.storage_dir, &a.id, unsafe { libc::getsid(0) } as u32).unwrap();
    (st, a, ws)
}

/// `loft-heavy <args>`, as a command of `a`'s in its workspace.
fn heavy(st: &AppState, a: &Agent, args: &[&str]) -> Child {
    command(loft_exe().unwrap()).arg(ARG).args(args).env(URL_VAR, url(st, &format!("/heavy/{}", a.id))).env_remove(MARK).current_dir(workspace(st, &a.id)).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

/// The same, run to its end: its exit code, output and errors.
async fn ran(st: &AppState, a: &Agent, args: &[&str]) -> (i32, String, String) {
    let child = heavy(st, a, args);
    let done = tokio::time::timeout(Duration::from_secs(60), tokio::task::spawn_blocking(move || child.wait_with_output().unwrap()));
    let Output { status, stdout, stderr } = done.await.expect("the job to end").unwrap();
    (status.code().unwrap(), String::from_utf8_lossy(&stdout).into(), String::from_utf8_lossy(&stderr).into())
}

fn text(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn alive(pid: i32) -> bool {
    // SAFETY: no pointers.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// The pids written to `file`, once there are `n`.
async fn pids(file: PathBuf, n: usize) -> Vec<i32> {
    let read = || text(&file).split_whitespace().filter_map(|p| p.parse().ok()).collect::<Vec<i32>>();
    until("the job's processes", 30, || read().len() == n).await;
    read()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_names_its_folder_runs_on_a_free_helper_mac_and_the_others_run_here() {
    let (st, a, ws) = setup().await;
    let game = ["--folder", "game", "sh", "-c", "pwd -P; cat game/scene"];
    let (_, _, err) = ran(&st, &a, &game).await;
    assert!(err.contains(&format!("Ran on {} in ", mac_name())), "with no Helper Mac: {err}");

    let mac = attic(&st, "Attic").await;
    let (code, out, err) = ran(&st, &a, &game).await;
    let there = std::fs::canonicalize(mac.copy(&a)).unwrap();
    assert_eq!((code, out), (0, format!("{}\na scene", there.display())), "{err}");
    assert!(err.starts_with("Ran on Attic in ") && err.lines().count() == 1, "{err}");
    let (_, out, err) = ran(&st, &a, &["sh", "-c", "pwd -P"]).await;
    assert_eq!(out.trim(), std::fs::canonicalize(&ws).unwrap().to_str().unwrap());
    assert!(err.contains(&format!("Ran on {} in ", mac_name())), "one that names no folder: {err}");

    // It takes 1 at once: the next runs here, and the page says which runs where.
    let mut busy = heavy(&st, &a, &["--folder", "game", "sh", "-c", "sleep 45"]);
    until("the first to run", 30, || running_on(&st, &mac.id) == 1).await;
    std::fs::create_dir_all(ws.join("film")).unwrap();
    let mut here = heavy(&st, &a, &["--folder", "film", "sh", "-c", "sleep 45"]);
    until("the second to run", 30, || st.heavy.queue().running(None).count() == 1).await;
    let v = list(&st).await;
    let on = |i: usize| (v["running"][i]["mac"].as_str().unwrap().to_string(), v["running"][i]["helper"].as_str().map(String::from));
    assert_eq!((on(0), on(1)), (("Attic".into(), Some(mac.id.clone())), (mac_name(), None)));
    assert_eq!(v["helpers"][0]["running"], 1);
    for c in [&mut busy, &mut here] {
        c.kill().unwrap();
        c.wait().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_agent_has_its_own_copy_and_the_next_job_sends_only_what_changed() {
    let (st, a, ws) = setup().await;
    let mac = attic(&st, "Attic").await;
    std::os::unix::fs::symlink("scene", ws.join("game/link")).unwrap();
    std::fs::write(ws.join("game/old"), "goes").unwrap();
    // What the job changed or made in its copy is put back at the next one.
    let look = ["--folder", "game", "sh", "-c", "cd game; ls; cat scene link; stat -f %i art/tree scene; echo mess > scene; echo x > made"];
    let (_, first, err) = ran(&st, &a, &look).await;
    assert!(first.starts_with("art\nlink\nold\nscene\na scenea scene"), "{first} {err}");
    std::fs::remove_file(ws.join("game/old")).unwrap();
    std::fs::write(ws.join("game/new"), "comes").unwrap();
    let (_, second, _) = ran(&st, &a, &look).await;
    assert!(second.starts_with("art\nlink\nnew\nscene\na scenea scene"), "{second}");
    let inode = |out: &str, back: usize| out.lines().rev().nth(back).unwrap().to_string();
    assert_eq!(inode(&first, 1), inode(&second, 1), "the tree didn't change: it is the same file, not sent again");
    assert_ne!(inode(&first, 0), inode(&second, 0), "the scene did");

    let b = agent(&st, "Bob", "");
    std::fs::create_dir_all(workspace(&st, &b.id).join("game")).unwrap();
    let (_, out, _) = ran(&st, &b, &["--folder", "game", "sh", "-c", "pwd -P; ls game"]).await;
    assert_eq!(out.trim(), std::fs::canonicalize(mac.copy(&b)).unwrap().to_str().unwrap(), "its own, with nothing of Ann's");

    // Folders a job made read-only, or closed: one to take away, one that stays and gets a new file.
    let lock = "mkdir -p game/mod/x game/shut; echo 1 > game/mod/x/f; chmod 555 game/mod/x game/mod game/art game; chmod 0 game/shut; chmod 555 .";
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "sh", "-c", lock]).await;
    assert_eq!(code, 0, "{err}");
    std::fs::write(ws.join("game/art/leaf"), "a leaf").unwrap();
    let (code, out, err) = ran(&st, &a, &["--folder", "game", "sh", "-c", "ls game game/art"]).await;
    assert_eq!((code, out.as_str()), (0, "game:\nart\nlink\nnew\nscene\n\ngame/art:\nleaf\ntree\n"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_folder_in_the_workspace_is_sent_and_only_what_is_in_it_comes_back() {
    let (st, a, ws) = setup().await;
    let outside = crate::testdir::TempDir::new("outside");
    std::os::unix::fs::symlink(&*outside, ws.join("game/out")).unwrap();
    std::os::unix::fs::symlink(&*outside, ws.join("away")).unwrap();
    let far = outside.to_str().unwrap();
    for (args, why) in [
        (vec!["--folder", far], "only a folder inside your workspace can be sent"),
        (vec!["--folder", ".."], "only a folder inside your workspace can be sent"),
        (vec!["--folder", "away"], "only a folder inside your workspace can be sent"),
        (vec!["--folder", "nope"], "there is no folder nope"),
        (vec!["--folder", "game", "--bring", far], "--bring names what is inside the folder"),
        (vec!["--folder", "game", "--bring", "game/../x"], "--bring names what is inside the folder"),
        (vec!["--folder", "game", "--bring", "game/new/../../x"], "--bring names what is inside the folder"),
        (vec!["--folder", "game", "--bring", "game/out/x"], "--bring names what is inside the folder"),
        (vec!["--bring", "game/x"], "--bring needs --folder"),
        (vec!["--mac", "Cellar"], "there is no Mac called Cellar"),
    ] {
        let (code, out, err) = ran(&st, &a, &[&args[..], &["echo", "ran"]].concat()).await;
        assert!(code == 126 && out.is_empty() && err.contains(why), "{args:?}: {code} {err}");
    }
    assert_eq!(under_way(&st), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_output_comes_as_it_is_written_with_the_exit_code_and_the_mac_last() {
    use std::io::{BufRead, BufReader, Read};
    let (st, a, _) = setup().await;
    let mac = attic(&st, "Attic").await;
    let mut c = heavy(&st, &a, &["--folder", "game", "sh", "-c", "echo one; while [ ! -f go ]; do sleep 0.05; done; head -c 3000000 /dev/zero; echo err >&2; exit 7"]);
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert_eq!((line.as_str(), c.try_wait().unwrap()), ("one\n", None), "read while it runs");
    std::fs::write(mac.copy(&a).join("go"), "").unwrap();
    let mut rest = vec![];
    out.read_to_end(&mut rest).unwrap();
    assert!(rest.len() == 3_000_000 && rest.iter().all(|b| *b == 0), "every byte, as it was: {}", rest.len());
    let mut err = String::new();
    c.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert!(err.starts_with("err\nRan on Attic in ") && err.lines().count() == 2, "{err}");
    assert_eq!(c.wait().unwrap().code(), Some(7));
    assert_eq!(list(&st).await["finished"][0]["exit_code"], 7);
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "no-such-program"]).await;
    assert!(code == 127 && err.contains("no-such-program"), "{err}");
}

#[test]
fn output_that_waits_for_the_next_call_isn_t_lost() {
    let (tx, mut rx) = tokio::sync::mpsc::channel(40);
    (0..40).for_each(|i| tx.try_send(i).unwrap());
    let mut got = vec![];
    while let Ok(first) = rx.try_recv() {
        got.extend(super::super::helper::batch(first, &mut rx));
    }
    assert_eq!(got, (0..40).collect::<Vec<_>>());
}

#[tokio::test(flavor = "multi_thread")]
async fn results_come_back_once_all_arrived_also_from_a_job_that_failed() {
    let (st, a, ws) = setup().await;
    let mac = attic(&st, "Attic").await;
    std::fs::create_dir_all(ws.join("game/out")).unwrap();
    std::fs::write(ws.join("game/out/mine"), "stays").unwrap();
    std::fs::write(ws.join("game/log"), "old").unwrap();
    let make = "cd game; mkdir -p out/deep; head -c 5000000 /dev/zero > out/deep/big; echo x > out/tool; chmod 755 out/tool; ln -s deep/big out/last; echo new > log; echo no > other; echo $$ > ../pid; while [ ! -f ../go ]; do sleep 0.05; done; exit 3";
    let job = heavy(&st, &a, &["--folder", "game", "--bring", "game/out", "--bring=game/log", "--bring", "game/never", "sh", "-c", make]);
    pids(mac.copy(&a).join("pid"), 1).await;
    assert_eq!((text(ws.join("game/log")).as_str(), ws.join("game/out/deep").exists()), ("old", false), "nothing before it ended");
    std::fs::write(mac.copy(&a).join("go"), "").unwrap();
    let out = job.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{err}");
    assert!(err.contains("Not brought back, as it isn't there: game/never\nRan on Attic"), "{err}");
    assert_eq!(std::fs::metadata(ws.join("game/out/deep/big")).unwrap().len(), 5_000_000);
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(ws.join("game/out/tool")).unwrap().permissions()) & 0o777, 0o755);
    assert_eq!(std::fs::read_link(ws.join("game/out/last")).unwrap(), Path::new("deep/big"));
    assert_eq!((text(ws.join("game/log")), text(ws.join("game/out/mine"))), ("new\n".into(), "stays".into()));
    assert!(!ws.join("game/other").exists(), "it wasn't named");
    let left: Vec<_> = std::fs::read_dir(st.cfg.storage_dir.join(crate::agents::AGENT_FILES)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("heavy-")).collect();
    assert!(left.is_empty(), "{left:?}");

    // A link that leads outside: nothing of it comes, and the job says so.
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "--bring", "game", "sh", "-c", "echo newer > game/log; ln -s /etc game/etc"]).await;
    assert!(code == 1 && err.contains("Nothing was brought back: game/etc is a link that leads outside your workspace (/etc)."), "{err}");
    assert_eq!(text(ws.join("game/log")), "new\n");
}

/// Allows a Helper Mac whose id, name and key are `id`, played by the test.
fn add(st: &AppState, id: &str) {
    let hash: String = sha2::Sha256::digest(id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    st.db.save_helper_mac(id, id, &hash, &now()).unwrap();
}

async fn post(st: &AppState, key: &str, path: &str, body: String) -> (u16, String) {
    let r = st.http.post(url(st, path)).bearer_auth(key).header("content-type", "application/json").body(body).send().await.unwrap();
    (r.status().as_u16(), r.text().await.unwrap())
}

fn hello(jobs: Value) -> String {
    json!({ "version": crate::updater::BUILT_FROM, "jobs": jobs }).to_string()
}

/// A job of `a`'s that Loft gave to "Attic", and its id.
async fn given(st: &AppState, a: &Agent, bring: &str) -> (Child, String) {
    let child = heavy(st, a, &["--folder", "game", "--bring", bring, "x"]);
    until("the job to start", 30, || running_on(st, "Attic") == 1).await;
    let v: Value = serde_json::from_str(&post(st, "Attic", "/helper/hello", hello(json!([]))).await.1).unwrap();
    (child, v["start"][0].as_str().unwrap().to_string())
}

/// The connection closes while Loft works on a call, which is then made again.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_cut_off_while_loft_works_on_it_loses_no_results_and_hides_no_failure() {
    const EACH: usize = 5000;
    let (st, a, ws) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let files = |from: usize| (from..from + EACH).map(|i| format!("{}\nbad", json!({ "path": format!("game/out/{i}"), "kind": "file", "size": 3, "mtime": 0, "mode": 420 }))).collect::<String>();
    // Makes the call and closes its connection once `begun` is there, then makes it again.
    let cut = async |path: String, body: String, begun: PathBuf| {
        tokio::select! {
            biased;
            r = post(&st, "Attic", &path, body.clone()) => panic!("answered before it was cut off: {r:?}"),
            _ = async { while !begun.exists() { tokio::time::sleep(Duration::from_millis(1)).await } } => {}
        }
        post(&st, "Attic", &path, body).await.0
    };
    let end = json!({ "code": 0, "missing": [] }).to_string();

    let (child, id) = given(&st, &a, "game/out").await;
    let at = |id: &str, what: &str| format!("/helper/jobs/{id}/{what}");
    assert_eq!(post(&st, "Attic", &at(&id, "results/0"), files(0)).await.0, 200);
    assert_eq!(cut(at(&id, "results/1"), files(EACH), remote::aside(&st, &id).join(EACH.to_string())).await, 200);
    assert_eq!(post(&st, "Attic", &at(&id, "end/2"), end.clone()).await.0, 200);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(std::fs::read_dir(ws.join("game/out")).unwrap().count(), 2 * EACH, "of both calls");

    // The last file can't be written: the job says so, whichever call it was.
    std::fs::remove_dir_all(ws.join("game/out")).unwrap();
    let locked = ws.join("game/out/locked");
    std::fs::create_dir_all(&locked).unwrap();
    let mode = |m| std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
    mode(0o555);
    let (child, id) = given(&st, &a, "game/out").await;
    let last = format!("{}\nbad", json!({ "path": "game/out/locked/x", "kind": "file", "size": 3, "mtime": 0, "mode": 420 }));
    assert_eq!(post(&st, "Attic", &at(&id, "results/0"), files(0) + &last).await.0, 200);
    cut(at(&id, "end/1"), end, ws.join("game/out/0")).await;
    let out = child.wait_with_output().unwrap();
    mode(0o755);
    assert!(out.status.code() == Some(1) && String::from_utf8_lossy(&out.stderr).contains("can't write game/out/locked/x"), "{out:?}");
}

/// What a Helper Mac that isn't as it should be may send.
#[tokio::test(flavor = "multi_thread")]
async fn a_helper_mac_reads_and_writes_only_what_its_job_named_and_only_while_it_has_it() {
    let (st, a, ws) = setup().await;
    std::fs::write(ws.join("secret"), "s").unwrap();
    std::os::unix::fs::symlink("../secret", ws.join("game/way")).unwrap();
    let outside = crate::testdir::TempDir::new("outside");
    std::fs::write(outside.join("pwned"), "o").unwrap();
    std::os::unix::fs::symlink(&*outside, ws.join("game/ext")).unwrap();
    add(&st, "Attic");
    add(&st, "Cellar");
    let post = async |key: &str, path: &str, body: String| post(&st, key, path, body).await;
    post("Attic", "/helper/hello", hello(json!([]))).await;
    let job = async |bring: &str| given(&st, &a, bring).await;
    let (child, id) = job("game/out").await;
    let at = |id: &str, what: &str| format!("/helper/jobs/{id}/{what}");
    for key in ["", "nope", "Cellar"] {
        let expected = if key == "Cellar" { 404 } else { 401 };
        assert_eq!(post(key, &at(&id, "files"), json!(["game/scene"]).to_string()).await.0, expected, "{key:?}");
        assert_eq!(post(key, &at(&id, "end/0"), json!({ "code": 0, "missing": [] }).to_string()).await.0, expected, "{key:?}");
        assert_eq!(st.http.get(url(&st, &format!("/helper/jobs/{id}"))).bearer_auth(key).send().await.unwrap().status().as_u16(), expected, "{key:?}");
    }
    let (code, sent) = post("Attic", &at(&id, "files"), json!(["game/scene"]).to_string()).await;
    assert!(code == 200 && sent.ends_with("}\na scene"), "{sent}");
    for path in ["secret", "game/../secret", "/etc/hosts", "gamer", "game/way/x"] {
        assert_eq!(post("Attic", &at(&id, "files"), json!([path]).to_string()).await.0, 403, "{path}");
    }
    let (_, sent) = post("Attic", &at(&id, "files"), json!(["game/way"]).to_string()).await;
    assert!(sent.contains("can't read game/way") && !sent.ends_with("\ns"), "a link isn't followed: {sent}");
    drop(child.wait_with_output_killed());
    until("the job to go", 30, || st.heavy.queue().live.iter().all(|l| l.ending)).await;
    assert_eq!(post("Attic", &at(&id, "files"), json!(["game/scene"]).to_string()).await.0, 404, "once stopped");
    post("Attic", "/helper/hello", hello(json!([]))).await;
    assert_eq!(under_way(&st), 0);

    let file = |path: &str| format!("{}\nbad", json!({ "path": path, "kind": "file", "size": 3, "mtime": 0, "mode": 420 }));
    let link = |path: &str, to: &str| format!("{}\n", json!({ "path": path, "kind": "link", "to": to }));
    for (results, why) in [
        (file("game/out/../../../x"), "leads outside the workspace"),
        (file("/tmp/x"), "isn't among what it was to bring back"),
        (file("game/scene"), "isn't among what it was to bring back"),
        (file("game/outer"), "isn't among what it was to bring back"),
        (link("game/out", "/etc"), "is a link that leads outside"),
        (link("game/out/l", "../../../x"), "is a link that leads outside"),
        (link("game/out/l", "a/../../../.."), "is a link that leads outside"),
        (link("game/out/l", "../way"), ""),
        (link("game/out", ".") + &file("game/out/x"), "goes through a link"),
        // One that leads outside through another that came with it, by a link that was there.
        (link("game/out/a", "sub/ext/pwned") + &link("game/out/sub", ".."), "Not brought back, as it is a link that leads outside your workspace: game/out/a\n"),
        (link("game/out/sub", "..") + &link("game/out/a", "sub/ext/new"), "Not brought back, as it is a link that leads outside your workspace: game/out/a\n"),
    ] {
        let (child, id) = job("game/out").await;
        assert_eq!(post("Attic", &at(&id, "results/0"), results.clone()).await.0, 200);
        // The same call made again counts once.
        assert_eq!(post("Attic", &at(&id, "results/0"), results.clone()).await.0, 200);
        assert_eq!(post("Attic", &at(&id, "end/1"), json!({ "code": 0, "missing": [] }).to_string()).await.0, 200);
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(if why.is_empty() { 0 } else { 1 }), "{results}: {err}");
        assert!(err.contains(why) && err.contains("brought back") != why.is_empty(), "{results}: {err}");
        assert!(ws.join("game/out/a").symlink_metadata().is_err(), "{results}");
        assert_eq!(text(ws.join("game/scene")), "a scene");
        if ws.join("game/out").symlink_metadata().is_ok() {
            std::fs::remove_dir_all(ws.join("game/out")).unwrap();
        }
    }

    // One Loft gave up on is stopped before another starts there.
    let child = heavy(&st, &a, &["--folder", "game", "x"]);
    until("the job to start", 30, || running_on(&st, "Attic") == 1).await;
    let told: Value = serde_json::from_str(&post("Attic", "/helper/hello", hello(json!(["old"]))).await.1).unwrap();
    assert_eq!((&told["start"], &told["stop"]), (&json!([]), &json!(["old"])));
    let told: Value = serde_json::from_str(&post("Attic", "/helper/hello", hello(json!([]))).await.1).unwrap();
    assert_eq!((told["start"].as_array().unwrap().len(), &told["stop"]), (1, &json!([])));
    drop(child.wait_with_output_killed());
}

trait Killed {
    fn wait_with_output_killed(self) -> Output;
}

impl Killed for Child {
    fn wait_with_output_killed(mut self) -> Output {
        self.kill().unwrap();
        self.wait_with_output().unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_waits_for_the_mac_it_asked_for_and_says_when_it_is_away() {
    use std::io::{BufRead, BufReader};
    let (st, a, _) = setup().await;
    let mut mac = attic(&st, "Attic").await;
    let (_, _, err) = ran(&st, &a, &["--mac", &mac_name(), "--folder", "game", "true"]).await;
    assert!(err.contains(&format!("Ran on {} in ", mac_name())), "this one, though the other is free: {err}");
    let (_, out, err) = ran(&st, &a, &["--mac", "attic", "sh", "-c", "pwd -P"]).await;
    assert!(err.contains("Ran on Attic in ") && out.trim() == std::fs::canonicalize(mac.copy(&a)).unwrap().to_str().unwrap(), "it needs no folder: {out} {err}");

    mac.child.kill().unwrap();
    mac.child.wait().unwrap();
    crate::helpers::tests::later(&st, Duration::from_secs(31));
    let mut waits = heavy(&st, &a, &["--mac", "Attic", "--folder", "game", "echo", "ran"]);
    let mut err = BufReader::new(waits.stderr.take().unwrap()).lines();
    assert_eq!(err.next().unwrap().unwrap(), "Attic isn't connected to Loft now. This heavy job waits for it: place 1 of 1 in the queue.");
    assert_eq!(list(&st).await["waiting"][0]["only"], "Attic");
    let (_, _, other) = ran(&st, &a, &["--folder", "game", "true"]).await;
    assert!(other.contains(&format!("Ran on {} in ", mac_name())), "it holds up no other: {other}");
    mac.child = start(&mac.folder);
    let last = tokio::task::spawn_blocking(move || err.last().unwrap().unwrap()).await.unwrap();
    assert!(last.starts_with("Ran on Attic in "), "{last}");
    assert_eq!(waits.wait_with_output().unwrap().stdout, b"ran\n");
}

/// A script that starts a child, a daemon in a session of its own whose parent is gone, and one that ignores SIGTERM.
const FAMILY: &str = r#"echo $$ >> pids; sleep 45 & echo $! >> pids
perl -MPOSIX -e 'exit if fork; setsid(); exit if fork; open F, ">>pids"; print F "$$\n"; close F; sleep 45'
perl -e '$SIG{TERM} = "IGNORE"; open F, ">>pids"; print F "$$\n"; close F; sleep 45 while 1' &"#;

#[tokio::test(flavor = "multi_thread")]
async fn stop_and_cancel_end_the_job_there_with_every_process_and_give_its_place_away() {
    let (st, a, _) = setup().await;
    let mut mac = attic(&st, "Attic").await;
    let family = format!("{FAMILY} wait");
    for how in ["stop", "cancel", "kill"] {
        let _ = std::fs::remove_file(mac.copy(&a).join("pids"));
        let mut c = heavy(&st, &a, &["--folder", "game", "sh", "-c", &family]);
        let started = pids(mac.copy(&a).join("pids"), 4).await;
        let id = list(&st).await["running"][0]["id"].as_str().unwrap().to_string();
        match how {
            "stop" => stop_agent(&st, &a.id),
            "cancel" => assert_eq!(st.http.post(url(&st, &format!("/api/heavy-jobs/{id}/cancel"))).json(&json!({})).send().await.unwrap().status(), 200),
            _ => c.kill().unwrap(),
        }
        until("its place to be free", 30, || under_way(&st) == 0).await;
        assert!(started.iter().all(|p| !alive(*p)), "{how}: gone before its place is");
        let out = c.wait_with_output().unwrap();
        if how != "kill" {
            assert_eq!(out.status.code(), Some(143));
            assert!(String::from_utf8_lossy(&out.stderr).contains("Stopped on Attic after "), "{how}");
        }
        assert_eq!(list(&st).await["finished"][0]["state"], "cancelled");
    }

    // What a job leaves running ends with it.
    std::fs::remove_file(mac.copy(&a).join("pids")).unwrap();
    let (code, _, _) = ran(&st, &a, &["--folder", "game", "sh", "-c", &format!("{FAMILY} while [ $(wc -l < pids) -lt 4 ]; do sleep 0.05; done")]).await;
    let left = pids(mac.copy(&a).join("pids"), 4).await;
    assert!(code == 0 && left.iter().all(|p| !alive(*p)));

    // The helper gone (a crash) and started again: it ends what it left, and Loft says the job was lost.
    std::fs::remove_file(mac.copy(&a).join("pids")).unwrap();
    let c = heavy(&st, &a, &["--folder", "game", "sh", "-c", &family]);
    let started = pids(mac.copy(&a).join("pids"), 4).await;
    mac.child.kill().unwrap();
    mac.child.wait().unwrap();
    mac.child = start(&mac.folder);
    let out = tokio::task::spawn_blocking(move || c.wait_with_output().unwrap()).await.unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("Loft's helper on Attic restarted before it ended, run it again."), "{out:?}");
    assert!(started.iter().all(|p| !alive(*p)));
    assert_eq!(list(&st).await["finished"][0]["state"], "interrupted");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_there_is_the_user_s_at_low_priority_and_never_more_than_that_mac_s_number() {
    let (st, a, ws) = setup().await;
    set_at_once(&st, json!(1)).await;
    let mac = attic(&st, "Attic").await;
    let (_, out, err) = ran(&st, &a, &["--folder", "game", "sh", "-c", "id -u; ps -o nice= -p $$"]).await;
    // SAFETY: no arguments.
    assert_eq!(out.split_whitespace().collect::<Vec<_>>(), [unsafe { libc::getuid() }.to_string().as_str(), "10"], "{err}");

    std::fs::create_dir_all(ws.join("film")).unwrap();
    let job = |folder: &str| heavy(&st, &a, &["--mac", "Attic", "--folder", folder, "sh", "-c", "sleep 45"]);
    let mut jobs = vec![job("game")];
    until("one", 30, || running_on(&st, &mac.id) == 1).await;
    // Of the same folder as the first, so it waits for it whatever the number is.
    jobs.push(job("game"));
    until("the second", 30, || under_way(&st) == 2).await;
    jobs.push(job("film"));
    jobs.push(job("film"));
    until("all of them", 30, || under_way(&st) == 4).await;
    assert_eq!(running_on(&st, &mac.id), 1);
    let put = st.http.put(url(&st, &format!("/api/helper-macs/{}", mac.id))).json(&json!({ "at_once": 3 })).send().await.unwrap();
    assert_eq!((put.status().as_u16(), running_on(&st, &mac.id)), (200, 2), "more at once start now, but one per folder");
    for c in &mut jobs {
        c.kill().unwrap();
        c.wait().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mac_is_kept_awake_while_a_job_runs_and_not_otherwise() {
    let (st, a, _) = setup().await;
    let mac = attic(&st, "Attic").await;
    // `-i` holds on battery too.
    let awake = || {
        let out = command("/usr/bin/pgrep").args(["-f", &format!("^/usr/bin/caffeinate -i -s -w {}$", mac.child.id())]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse::<i32>().ok()
    };
    assert_eq!(awake(), None);
    let mut c = heavy(&st, &a, &["--folder", "game", "sh", "-c", "touch up; sleep 45"]);
    until("the job to run", 30, || mac.copy(&a).join("up").exists()).await;
    let pid = awake().expect("kept awake");
    let held = command("/usr/bin/pmset").args(["-g", "assertions"]).output().unwrap();
    assert!(String::from_utf8_lossy(&held.stdout).lines().any(|l| l.contains(&format!("pid {pid}(caffeinate)")) && l.contains("PreventUserIdleSystemSleep")), "{held:?}");
    c.kill().unwrap();
    c.wait().unwrap();
    until("it to be let go", 30, || awake().is_none()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rules_and_the_guard_hold_there_as_here() {
    let (st, a, ws) = setup().await;
    let _mac = attic(&st, "Attic").await;
    st.db.update_agent(&a.id, |a| a.disallowed_tools = vec!["Bash(touch *)".into()]).unwrap();
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "touch", "game/x"]).await;
    assert!(code == 126 && err.contains("your permission rules deny it (Bash(touch *))"), "{err}");
    // A kill reaches only what the job started.
    let mut other = command("/bin/sleep").arg("45").spawn().unwrap();
    std::fs::write(ws.join("game/kills"), "sleep 44 & env kill $!; echo own $?\nenv kill $1; echo other $?\npkill -f 'sleep 45'; echo named $?\n").unwrap();
    let (_, out, err) = ran(&st, &a, &["--folder", "game", "sh", "game/kills", &other.id().to_string()]).await;
    assert_eq!(out, "own 0\nother 1\nnamed 1\n", "{err}");
    assert!(err.contains("on a Helper Mac a heavy job can stop only what it started"), "{err}");
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "kill", &other.id().to_string()]).await;
    assert!(code == 1 && err.contains("Loft didn't stop"), "{err}");
    assert!(other.try_wait().unwrap().is_none(), "the user's process runs on");
    other.kill().unwrap();
    other.wait().unwrap();
    // A heavy job in it has its place already.
    let (_, out, err) = ran(&st, &a, &["--folder", "game", "sh", "-c", "loft-heavy --folder game echo nested"]).await;
    assert_eq!((out.as_str(), err.lines().count()), ("nested\n", 1), "{err}");
}

/// A program that is Loft's helper of `version`: it says so, and calls Loft with the key and address it finds. It notes each
/// start in `starts`.
fn program(version: &str) -> String {
    format!(
        r#"#!/bin/sh
if [ "$2" = --version ]; then echo {version}; exit; fi
echo {version} >> "$2/starts"
while :; do
  curl -sf -o /dev/null -H "Authorization: Bearer $(cat "$2/key")" -H "content-type: application/json" -d '{{"version":"{version}","jobs":[],"wait":true}}' "$(cat "$2/url")/helper/hello" || sleep 1
done
"#
    )
}

const LATER: Duration = Duration::from_secs(300);

/// The state of the only Helper Mac, and why its update failed.
async fn shown(st: &AppState) -> (String, Value) {
    let v = list(st).await;
    assert_eq!((v["helpers"].as_array().unwrap().len(), &v["asks"]), (1, &json!([])), "no new Mac, and no new code");
    (v["helpers"][0]["state"].as_str().unwrap().into(), v["helpers"][0]["update_error"].clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_mac_updates_itself_once_its_job_ended_and_gets_no_job_until_then() {
    let (st, a, ws) = setup().await;
    let mac = attic(&st, "Attic").await;
    st.db.set_helper_mac_at_once(&mac.id, 4).unwrap();
    std::fs::write(mac.folder.join("loft"), "the old one").unwrap();
    let key = text(mac.folder.join("key"));
    let job = heavy(&st, &a, &["--folder", "game", "sh", "-c", "echo $$ > pid; while [ ! -f go ]; do sleep 0.05; done; echo done"]);
    pids(mac.copy(&a).join("pid"), 1).await;

    let new = st.cfg.storage_dir.join("new-loft");
    std::fs::write(&new, program("next")).unwrap();
    crate::helpers::tests::becomes(&st, "next", &new, LATER);
    assert_eq!(shown(&st).await, ("updating".into(), Value::Null));
    std::fs::create_dir_all(ws.join("film")).unwrap();
    let (_, _, err) = ran(&st, &a, &["--folder", "film", "true"]).await;
    assert!(err.contains(&format!("Ran on {} in ", mac_name())), "it has room, but not this version: {err}");

    assert_eq!(text(mac.folder.join("loft")), "the old one", "while its job runs");
    std::fs::write(mac.copy(&a).join("go"), "").unwrap();
    let out = job.wait_with_output().unwrap();
    assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(0), &b"done\n"[..]), "it ran to its end: {out:?}");
    until("the new version to call", 40, || crate::helpers::ready(&st).len() == 1).await;
    assert_eq!(shown(&st).await, ("online".into(), Value::Null));
    assert_eq!((text(mac.folder.join("loft")), text(mac.folder.join("starts"))), (program("next"), "next\n".into()));
    assert_eq!(text(mac.folder.join("key")), key);
    assert!(!mac.folder.join("loft.update").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_mac_away_during_several_updates_gets_only_the_last() {
    let (st, ..) = setup().await;
    let mut mac = attic(&st, "Attic").await;
    mac.child.kill().unwrap();
    mac.child.wait().unwrap();
    crate::helpers::tests::later(&st, Duration::from_secs(31));
    let new = st.cfg.storage_dir.join("new-loft");
    for version in ["second", "third"] {
        std::fs::write(&new, program(version)).unwrap();
        crate::helpers::tests::becomes(&st, version, &new, LATER);
    }
    assert_eq!(shown(&st).await.0, "offline");
    mac.child = start(&mac.folder);
    until("the new version to call", 30, || crate::helpers::ready(&st).len() == 1).await;
    assert_eq!(text(mac.folder.join("starts")), "third\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_that_fails_leaves_the_old_program_says_why_and_is_tried_again() {
    let (st, ..) = setup().await;
    let mut mac = attic(&st, "Attic").await;
    std::fs::write(mac.folder.join("loft"), "the old one").unwrap();
    let new = st.cfg.storage_dir.join("new-loft");
    std::fs::write(&new, "#!/bin/sh\nexit 3\n").unwrap();
    crate::helpers::tests::becomes(&st, "next", &new, Duration::ZERO);
    let mut events = st.events.subscribe();
    let said = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let (state, Value::String(why)) = shown(&st).await {
                return (state, why);
            }
            let _ = events.recv().await;
        }
    });
    assert_eq!(said.await.expect("why it failed"), ("updating".into(), "it doesn't run on this Mac (exit status: 3)".into()));
    assert_eq!((text(mac.folder.join("loft")).as_str(), mac.child.try_wait().unwrap()), ("the old one", None), "it runs on");
    std::fs::write(&new, program("next")).unwrap();
    until("the next try", 40, || crate::helpers::ready(&st).len() == 1).await;
    assert_eq!(shown(&st).await, ("online".into(), Value::Null));
    assert_eq!(text(mac.folder.join("starts")), "next\n");
}

/// The Loft in charge here is one that sends what it shouldn't.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_whole_program_with_its_checksum_and_of_the_version_said_replaces_the_old_one() {
    use axum::response::IntoResponse;
    /// The answer to the next download, and what the helper said failed.
    type Shared = std::sync::Arc<std::sync::Mutex<((u16, String, String), Vec<String>)>>;
    let shared = Shared::default();
    let (of_hello, of_program) = (shared.clone(), shared.clone());
    let hello = move |Json(said): Json<Value>| async move {
        // A held call.
        tokio::time::sleep(Duration::from_millis(50)).await;
        of_hello.lock().unwrap().1.extend(said["failed"].as_str().map(String::from));
        Json(json!({ "start": [], "stop": [], "update": "next" }))
    };
    let send = move || async move {
        let (status, sum, body) = of_program.lock().unwrap().0.clone();
        (axum::http::StatusCode::from_u16(status).unwrap(), [(crate::helpers::CHECKSUM, sum)], body).into_response()
    };
    let good = program("next");
    let sum = |body: &str| crate::helpers::sha256(body.as_bytes());
    shared.lock().unwrap().0 = (500, String::new(), String::new());
    let app = axum::Router::new().route("/helper/hello", axum::routing::post(hello)).route("/helper/program", axum::routing::get(send));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let folder = crate::testdir::TempDir::new("helper");
    for (file, holds) in [("url", format!("http://{}", listener.local_addr().unwrap())), ("key", "k".into()), ("loft", "the old one".into())] {
        std::fs::write(folder.join(file), holds).unwrap();
    }
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let child = start(&folder);
    let _mac = Attic { id: String::new(), folder, child };
    let folder = &_mac.folder;
    let half = good[..good.len() / 2].to_string();
    for (answer, why) in [
        ((500, sum(&good), good.clone()), "couldn't download it"),
        ((200, sum(&good), half), "doesn't match its checksum"),
        ((200, String::new(), good.clone()), "doesn't match its checksum"),
        ((200, sum(&program("other")), program("other")), "it isn't the version Loft said"),
        ((200, sum("not a program"), "not a program".into()), "on this Mac"),
    ] {
        shared.lock().unwrap().0 = answer;
        until(why, 30, || shared.lock().unwrap().1.last().is_some_and(|w| w.contains(why))).await;
        assert_eq!(text(folder.join("loft")), "the old one", "{why}");
        shared.lock().unwrap().1.clear();
    }
    assert!(!folder.join("starts").exists());
    shared.lock().unwrap().0 = (200, sum(&good), good);
    until("the good one", 30, || text(folder.join("starts")) == "next\n").await;
}
