//! Heavy jobs on a Helper Mac, with the real programs: this Loft's server, `loft helper` with a home and a folder of its
//! own, and `loft-heavy`.

use std::path::{Path, PathBuf};
use std::process::{Child, Output, Stdio};
use std::time::Duration;

use sha2::Digest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::super::{MARK, URL_VAR};
use super::*;
use crate::agents::tests::until;
use crate::agents::{loft_exe, workspace};
use crate::sys::command;

/// The file a Terminal of the user's reads, which a shell that isn't interactive doesn't.
const PROFILE: &str = if cfg!(target_os = "macos") { ".zshrc" } else { ".bashrc" };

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
    // As Linux gives each user, for bash.
    std::fs::write(folder.join("home/.profile"), "case $- in *i*) . ~/.bashrc;; esac\n").unwrap();
    command(loft_exe().unwrap()).args([crate::helpers::ARG.as_ref(), folder.as_os_str()]).env("HOME", folder.join("home")).env("SHELL", super::super::service::SHELL).env_remove(MARK).stdout(Stdio::null()).spawn().unwrap()
}

/// Allows a Helper Mac called `name` and starts it, once Loft can give it jobs.
async fn attic(st: &AppState, name: &str) -> Attic {
    attic_by(st, name, &url(st, "")).await
}

/// The same, which reaches Loft at `address`.
async fn attic_by(st: &AppState, name: &str, address: &str) -> Attic {
    let folder = crate::testdir::TempDir::new("helper");
    let id = uuid::Uuid::new_v4().to_string();
    let key = format!("key-{id}");
    let hash: String = sha2::Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    st.db.save_helper_mac(&id, name, "mac", &hash, &now()).unwrap();
    std::fs::write(folder.join("key"), key).unwrap();
    std::fs::write(folder.join("url"), address).unwrap();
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

    /// Until its helper ended by itself.
    async fn ends(&mut self) {
        for _ in 0..800 {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("its helper still runs");
    }
}

/// A Loft that answers, an agent, and its workspace with the folder `game` in it.
async fn setup() -> (AppState, Agent, PathBuf) {
    setup_with(crate::tasks::tests::state()).await
}

async fn setup_with(mut st: AppState) -> (AppState, Agent, PathBuf) {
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
    heavy_in(st, a, args, "")
}

/// The same, with the folders `tools` first on the PATH this Mac's agents have.
fn heavy_in(st: &AppState, a: &Agent, args: &[&str], tools: &str) -> Child {
    let path = format!("{tools}:{}", std::env::var("PATH").unwrap());
    command(loft_exe().unwrap()).arg(ARG).args(args).env("PATH", path.trim_start_matches(':')).env(URL_VAR, url(st, &format!("/heavy/{}", a.id))).env_remove(MARK).current_dir(workspace(st, &a.id)).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

/// The same, run to its end: its exit code, output and errors.
async fn ran(st: &AppState, a: &Agent, args: &[&str]) -> (i32, String, String) {
    ran_in(st, a, args, "").await
}

async fn ran_in(st: &AppState, a: &Agent, args: &[&str], tools: &str) -> (i32, String, String) {
    let child = heavy_in(st, a, args, tools);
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
    let j = list(&st).await["finished"][0].clone();
    assert!(j["started_at"].as_str() < j["ran_at"].as_str() && j["ran_at"].as_str() < j["ended_at"].as_str(), "when its command started: {j}");
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "sleep", "1"]).await;
    let j = list(&st).await["finished"][0].clone();
    let at = |what: &str| chrono::DateTime::parse_from_rfc3339(j[what].as_str().unwrap()).unwrap();
    assert!(code == 0 && at("ended_at") - at("ran_at") >= chrono::Duration::milliseconds(900), "one that says nothing too: {err} {j}");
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

/// A Linux computer called tower, as far as Loft knows.
async fn tower(st: &AppState) -> Attic {
    let tower = attic(st, "tower").await;
    let key = sha2::Sha256::digest(text(tower.folder.join("key")).as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
    st.db.save_helper_mac(&tower.id, "tower", "linux", &key, &now()).unwrap();
    tower
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_for_any_computer_goes_to_a_linux_one_with_room_and_says_so() {
    let (st, a, ws) = setup().await;
    let game = ["--any-computer", "--folder", "game", "--bring", "game/out", "sh", "-c", "pwd -P; cat game/scene; pwd -P > game/out"];
    let (code, _, err) = ran(&st, &a, &game).await;
    assert!(code == 0 && err.starts_with(&format!("Ran on {} in ", mac_name())), "with no other computer: {err}");
    let tower = tower(&st).await;
    let there = std::fs::canonicalize(&*tower.folder).unwrap().join("workspaces").join(&a.id);
    let (code, out, err) = ran(&st, &a, &game).await;
    assert_eq!((code, out), (0, format!("{}\na scene", there.display())), "{err}");
    assert!(err.starts_with("Ran on tower in ") && err.lines().count() == 1, "{err}");
    assert_eq!(text(ws.join("game/out")), format!("{}\n", there.display()));
    assert_eq!(list(&st).await["finished"][0]["any"], true);
    // It needs no folder.
    let (_, out, err) = ran(&st, &a, &["--any-computer", "pwd", "-P"]).await;
    assert_eq!(out.trim(), there.to_str().unwrap(), "{err}");

    // That one is full: this Mac takes it. Both are: it waits for either.
    let mut busy = vec![heavy(&st, &a, &["--mac", "tower", "sleep", "45"])];
    until("tower to be full", 30, || running_on(&st, &tower.id) == 1).await;
    let (_, _, err) = ran(&st, &a, &["--any-computer", "true"]).await;
    assert!(err.starts_with(&format!("Ran on {} in ", mac_name())), "{err}");
    assert_eq!(set_at_once(&st, json!(1)).await, 200);
    busy.push(heavy(&st, &a, &["sleep", "45"]));
    until("this Mac to be full", 30, || st.heavy.queue().running(None).count() == 1).await;
    let mut waits = heavy(&st, &a, &["--any-computer", "true"]);
    let said = listen(&mut waits);
    until("it to wait", 30, || said.lock().unwrap().contains('\n')).await;
    assert_eq!(said.lock().unwrap().as_str(), "Waiting for room on any computer: place 1 of 1 in the queue of heavy jobs.\n");
    for mut c in busy {
        c.kill().unwrap();
        c.wait().unwrap();
    }
    assert_eq!(ends(waits).await.status.code(), Some(0));

    let (code, _, err) = ran(&st, &a, &["--any-computer", "--mac", "tower", "true"]).await;
    assert!(code == 126 && err.contains("leave one out"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_wants_a_graphics_card_goes_to_one_with_room_and_else_runs_without() {
    let (st, a, _) = setup().await;
    assert_eq!(set_at_once(&st, json!(1)).await, 200);
    let tower = tower(&st).await;
    let wants = ["--any-computer", "--gpu", "true"];
    let without = "This heavy job runs without a graphics card, on tower, so it will be slower.\n";
    let (code, _, err) = ran(&st, &a, &wants).await;
    assert!(code == 0 && err.starts_with(&format!("Ran on {} in ", mac_name())) && err.lines().count() == 1, "this Mac has a card, tower counts as having none: {err}");
    assert_eq!(list(&st).await["finished"][0]["gpu"], true);
    // None with a card has room: it doesn't wait for one.
    let full = heavy(&st, &a, &["sleep", "45"]);
    until("this Mac to be full", 30, || st.heavy.queue().running(None).count() == 1).await;
    let (code, _, err) = ran(&st, &a, &wants).await;
    assert!(code == 0 && err.starts_with(&format!("{without}Ran on tower in ")), "{err}");
    // None at all has: it takes the first that has, here the one without.
    let mut busy = heavy(&st, &a, &["--mac", "tower", "sleep", "45"]);
    until("tower to be full", 30, || running_on(&st, &tower.id) == 1).await;
    let mut waits = heavy(&st, &a, &wants);
    let said = listen(&mut waits);
    until("it to wait", 30, || said.lock().unwrap().contains('\n')).await;
    assert_eq!(said.lock().unwrap().as_str(), "Waiting for room on any computer: place 1 of 1 in the queue of heavy jobs.\n");
    busy.kill().unwrap();
    busy.wait().unwrap();
    assert_eq!(ends(waits).await.status.code(), Some(0));
    assert!(said.lock().unwrap().contains(&format!("{without}Ran on tower in ")), "{}", said.lock().unwrap());
    // Another Mac has a card too.
    let _attic = attic(&st, "Attic").await;
    let (_, _, err) = ran(&st, &a, &wants).await;
    assert!(err.starts_with("Ran on Attic in "), "{err}");
    // The one it names, card or not.
    let (code, _, err) = ran(&st, &a, &["--gpu", "--mac", "tower", "true"]).await;
    assert!(code == 0 && err.starts_with(&format!("{without}Ran on tower in ")), "{err}");
    let mut full = full;
    full.kill().unwrap();
    full.wait().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_for_any_computer_goes_where_its_programs_are_and_ends_when_no_computer_has_them() {
    let (st, a, _) = setup().await;
    let job = ["--any-computer", "--folder", "game", "--needs", "renderer", "sh", "-c", "renderer"];
    let none = format!("Not run: {} has no renderer, and there is no other computer left to try.\n", mac_name());
    let (code, out, err) = ran(&st, &a, &job).await;
    assert_eq!((code, out.as_str(), err.as_str()), (1, "", none.as_str()), "with this Mac alone");

    // Neither computer has it: each is tried once.
    let tower = tower(&st).await;
    let (code, out, err) = ran(&st, &a, &job).await;
    assert_eq!((code, out.as_str()), (1, ""), "{err}");
    assert!(err.starts_with("tower has no renderer. This Mac doesn't have it either.") && err.ends_with(&format!("\nThis job needs another computer.\n{none}")), "{err}");
    assert_eq!(list(&st).await["finished"][0]["why"], none.trim_start_matches("Not run: ").trim_end_matches(".\n"));

    // Only this Mac has it, then only a third computer.
    let tools = crate::testdir::TempDir::new("tools");
    tool(&tools.join("renderer"), "echo here");
    let (code, out, err) = ran_in(&st, &a, &job, tools.to_str().unwrap()).await;
    assert!(code == 0 && out == "here\n" && err.contains(&format!("This job needs another computer.\nRan on {} in ", mac_name())), "{err}");
    let cellar = attic(&st, "Cellar").await;
    tool(&cellar.folder.join("home/bin/renderer"), "echo there");
    std::fs::write(cellar.folder.join("home").join(PROFILE), "export PATH=$HOME/bin:$PATH").unwrap();
    let (code, out, err) = ran(&st, &a, &job).await;
    assert!(code == 0 && out == "there\n" && err.contains("Ran on Cellar in "), "{err}");

    // The one that may have it is paused: the job waits for it, and ends once it is removed.
    pause(&st, &cellar.id, true).await;
    let mut waits = heavy(&st, &a, &job);
    let said = listen(&mut waits);
    until("why it waits", 30, || said.lock().unwrap().contains("in the queue")).await;
    let line = "No computer connected to Loft now has all this heavy job needs. It waits for one that is paused, away or updating: place 1 of 1 in the queue.\n";
    assert!(said.lock().unwrap().ends_with(line), "{}", said.lock().unwrap());
    remove(&st, &cellar.id).await;
    assert_eq!(ends(waits).await.status.code(), Some(1));
    until("its last line", 30, || said.lock().unwrap().ends_with(&none)).await;
    assert_eq!((under_way(&st), running_on(&st, &tower.id)), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_for_any_computer_whose_computer_is_away_too_long_starts_again_on_another_that_fits() {
    let (st, a, _) = setup().await;
    let wire = Wire::new(&st).await;
    let attic = attic_by(&st, "Attic", &wire.url()).await;
    // This Mac has no room, so only the Linux one is left for it.
    assert_eq!(set_at_once(&st, json!(1)).await, 200);
    let mut full = heavy(&st, &a, &["sleep", "45"]);
    until("this Mac to be full", 30, || st.heavy.queue().running(None).count() == 1).await;
    let script = format!("case $PWD in {}/*) echo $$ > pid; sleep 45;; esac; echo again", std::fs::canonicalize(&*attic.folder).unwrap().display());
    let mut c = heavy(&st, &a, &["--any-computer", "--folder", "game", "sh", "-c", &script]);
    let said = listen(&mut c);
    pids(attic.copy(&a).join("pid"), 1).await;
    let _tower = tower(&st).await;
    wire.cut();
    crate::helpers::tests::later(&st, GONE);
    // Loft hears of tower again, whose last call that moved into the past too.
    until("tower to be there", 30, || crate::helpers::ready(&st).iter().any(|m| m.name == "tower")).await;
    crate::helpers::tests::later(&st, GIVEN_UP);
    let out = ends(c).await;
    assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(0), &b"again\n"[..]));
    until("its last line", 30, || said.lock().unwrap().contains("Ran on tower in ")).await;
    let said = said.lock().unwrap().clone();
    assert!(said.contains("Attic wasn't back after 5 minutes. The job starts again from the beginning on another computer.\n"), "{said}");
    full.kill().unwrap();
    full.wait().unwrap();
    wire.restore(&st);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_linux_computer_gets_only_the_jobs_that_ask_for_it() {
    let (st, a, _) = setup().await;
    let tower = tower(&st).await;
    let (_, _, err) = ran(&st, &a, &["--folder", "game", "true"]).await;
    assert!(err.contains(&format!("Ran on {} in ", mac_name())), "{err}");
    // Nor when this Mac is full, or lacks a program.
    let mut busy = heavy(&st, &a, &["sleep", "45"]);
    until("this Mac to be full", 30, || st.heavy.queue().running(None).count() == 1).await;
    assert_eq!(set_at_once(&st, json!(1)).await, 200);
    let mut waits = heavy(&st, &a, &["--folder", "game", "--needs", "no-such-program", "true"]);
    until("the next to wait", 30, || st.heavy.queue().live.len() == 2).await;
    let (code, _, err) = ran(&st, &a, &["--mac", "Tower", "--folder", "game", "true"]).await;
    assert!(code == 0 && err.starts_with("Ran on tower in "), "{err}");
    assert_eq!((running_on(&st, &tower.id), list(&st).await["waiting"].as_array().unwrap().len()), (0, 1));
    for c in [&mut busy, &mut waits] {
        c.kill().unwrap();
        c.wait().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_on_codex_runs_its_jobs_on_this_mac_only() {
    let (st, a, ws) = setup().await;
    let a = st.db.update_agent(&a.id, |a| a.harness = crate::harness::CODEX.into()).unwrap().unwrap();
    // Free, and one of them has this Mac's name.
    add(&st, "Attic");
    add(&st, &mac_name());
    for name in ["Attic".to_string(), mac_name()] {
        post(&st, &name, "/helper/hello", hello(json!([]))).await;
    }
    for args in [vec!["--folder", "game", "pwd"], vec!["--mac", "Attic", "pwd"], vec!["--mac", "Cellar", "pwd"], vec!["--folder", "game", "--mac", &mac_name(), "pwd"], vec!["--bring", "game/out", "pwd"], vec!["--any-computer", "pwd"], vec!["--quick", "--mac", "Attic", "pwd"], vec!["--quick", "pwd"]] {
        let (code, out, err) = ran(&st, &a, &args).await;
        assert_eq!((code, out.as_str()), (126, ""), "{args:?}: {err}");
        assert!(err.contains(&format!("an agent on Codex runs its heavy jobs only on this Mac, {}, so leave out --folder", mac_name())), "{args:?}: {err}");
    }
    for args in [vec!["pwd", "-P"], vec!["--mac", &mac_name().to_uppercase(), "pwd", "-P"]] {
        let (code, out, err) = ran(&st, &a, &args).await;
        assert_eq!((code, out.trim()), (0, std::fs::canonicalize(&ws).unwrap().to_str().unwrap()), "{args:?}: {err}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_agent_has_its_own_copy_and_the_next_job_sends_only_what_changed() {
    let (st, a, ws) = setup().await;
    let mac = attic(&st, "Attic").await;
    std::os::unix::fs::symlink("scene", ws.join("game/link")).unwrap();
    std::fs::write(ws.join("game/old"), "goes").unwrap();
    // What the job changed or made in its copy is put back at the next one.
    let look = ["--folder", "game", "sh", "-c", "cd game; ls; cat scene link; ls -i art/tree; echo mess > scene; echo x > made"];
    let (_, first, err) = ran(&st, &a, &look).await;
    assert!(first.starts_with("art\nlink\nold\nscene\na scenea scene"), "{first} {err}");
    std::fs::remove_file(ws.join("game/old")).unwrap();
    std::fs::write(ws.join("game/new"), "comes").unwrap();
    let (_, second, _) = ran(&st, &a, &look).await;
    assert!(second.starts_with("art\nlink\nnew\nscene\na scenea scene"), "{second}");
    // Not the other way round for the scene, which was sent again, as what it holds says: Linux may give the new file the
    // number of the one it replaced.
    assert_eq!(first.lines().last(), second.lines().last(), "the tree didn't change: it is the same file, not sent again");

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
async fn a_new_folder_is_sent_only_the_files_no_other_copy_of_its_agent_has() {
    let (st, a, ws) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    let all = ["a scene", "a tree", "a leaf", "my tree"];
    // As `git archive` leaves them: all of one time.
    let make = |folder: &str, files: &[(&str, &str)]| {
        for (path, text) in files {
            let at = ws.join(folder).join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, text).unwrap();
            std::fs::File::options().write(true).open(&at).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        }
    };
    let run = async |a: &Agent, folder: &str| {
        let (code, out, err) = ran(&st, a, &["--folder", folder, "sh", "-c", "cd \"$0\"; cat scene art/*; echo mess > scene", folder]).await;
        assert!(code == 0 && err.contains("Ran on Attic"), "{err}");
        out
    };
    make("game", &[("scene", all[0]), ("art/tree", all[1])]);
    assert_eq!(run(&a, "game").await, "a scenea tree");
    assert_eq!(wire.sent(&all), all[..2], "all of the first");
    // Its scene is a mess there now. A job that leaves it alone puts it back.
    ran(&st, &a, &["--folder", "game", "true"]).await;
    assert_eq!(wire.sent(&all), all[..1]);

    make("tests/1/game", &[("scene", all[0]), ("art/tree", all[1]), ("art/leaf", all[2])]);
    assert_eq!(run(&a, "tests/1/game").await, "a scenea leafa tree");
    assert_eq!(wire.sent(&all), ["a leaf"], "only what no copy has");
    assert_eq!(text(mac.copy(&a).join("tests/1/game/scene")), "mess\n");
    assert_eq!(text(mac.copy(&a).join("game/scene")), "a scene", "the other copy is as it was");

    // The same path, size and time, with something else in it: in a new folder, and in one that is there.
    make("tests/2/game", &[("scene", all[0]), ("art/tree", "b tree")]);
    assert_eq!(run(&a, "tests/2/game").await, "a sceneb tree");
    make("game", &[("art/tree", "c tree")]);
    assert_eq!(run(&a, "game").await, "a scenec tree");
    assert!(wire.sent(&all).is_empty());

    // Another agent's copies aren't looked at.
    let b = agent(&st, "Bob", "");
    let own = workspace(&st, &b.id).join("game/art");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("../scene"), all[0]).unwrap();
    std::fs::write(own.join("tree"), all[1]).unwrap();
    assert_eq!(run(&b, "game").await, "a scenea tree");
    assert_eq!(wire.sent(&all), all[..2]);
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
        (vec!["--mac", "Cellar"], "there is no computer called Cellar"),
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
    use base64::Engine;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let room = std::sync::Arc::new(tokio::sync::Semaphore::new(1 << 30));
    let part = |i: u8| (1 + i % 2, vec![i; 100_000]);
    for (to, bytes) in (0..40).map(part) {
        tx.send((to, bytes, room.clone().try_acquire_many_owned(100_000).unwrap())).unwrap();
    }
    let (mut got, mut calls) = (vec![], 0);
    while let Ok(first) = rx.try_recv() {
        got.extend(super::super::helper::batch(first, &mut rx));
        calls += 1;
    }
    let got: Vec<_> = got.into_iter().map(|(to, b)| (to, base64::engine::general_purpose::STANDARD.decode(b).unwrap())).collect();
    assert!(got == (0..40).map(part).collect::<Vec<_>>() && calls == 4, "{} in {calls}", got.len());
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
    st.db.save_helper_mac(id, id, "mac", &hash, &now()).unwrap();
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

#[tokio::test(flavor = "multi_thread")]
async fn a_job_there_gets_ready_until_its_command_starts_and_one_that_starts_again_has_the_times_of_its_last_start() {
    let (st, a, _) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let (child, id) = given(&st, &a, "game/out").await;
    let first = list(&st).await["running"][0].clone();
    assert!(first["started_at"].is_string() && first["ran_at"].is_null(), "it gets ready: {first}");

    // Its command starts: clients hear of it, and what it says later changes nothing.
    let mut events = st.events.subscribe();
    let mut told = || std::iter::from_fn(|| events.try_recv().ok()).filter(|e| matches!(e, crate::state::Event::HeavyJobs)).count();
    let say = async |n: u64| post(&st, "Attic", &format!("/helper/jobs/{id}/say/{n}"), json!([[1, ""]]).to_string()).await.0;
    assert_eq!((say(0).await, told()), (200, 1));
    let runs = list(&st).await["running"][0].clone();
    assert!(runs["ran_at"].as_str() > runs["started_at"].as_str(), "{runs}");
    assert_eq!((say(1).await, told()), (200, 0));
    assert_eq!(list(&st).await["running"][0]["ran_at"], runs["ran_at"]);

    // Its Mac is removed: it starts again here, and has waited since it was asked for.
    remove(&st, "Attic").await;
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(127), "there is no program x here");
    let again = list(&st).await["finished"][0].clone();
    assert_eq!((&again["id"], &again["asked_at"], &again["ran_at"], &again["helper"]), (&first["id"], &first["asked_at"], &Value::Null, &Value::Null));
    assert!(again["started_at"].as_str() > runs["ran_at"].as_str(), "{again}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_helper_says_about_a_job_that_failed_is_kept_only_up_to_a_limit() {
    let (st, a, _) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let (child, id) = given(&st, &a, "game/out").await;
    assert_eq!(post(&st, "Attic", &format!("/helper/jobs/{id}/end/0"), json!({ "error": "é".repeat(100_000), "missing": [] }).to_string()).await.0, 200);
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(1));
    let job = list(&st).await["finished"][0].clone();
    assert_eq!((&job["id"], job["why"].as_str().unwrap().chars().count()), (&json!(id), SHOWN));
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
        assert_eq!(post(key, &at(&id, "sums"), json!(["game/scene"]).to_string()).await.0, expected, "{key:?}");
        assert_eq!(post(key, &at(&id, "end/0"), json!({ "code": 0, "missing": [] }).to_string()).await.0, expected, "{key:?}");
        assert_eq!(st.http.get(url(&st, &format!("/helper/jobs/{id}"))).bearer_auth(key).send().await.unwrap().status().as_u16(), expected, "{key:?}");
    }
    let (code, sent) = post("Attic", &at(&id, "files"), json!(["game/scene"]).to_string()).await;
    assert!(code == 200 && sent.ends_with("}\na scene"), "{sent}");
    for path in ["secret", "game/../secret", "/etc/hosts", "gamer", "game/way/x"] {
        assert_eq!(post("Attic", &at(&id, "files"), json!([path]).to_string()).await.0, 403, "{path}");
        assert_eq!(post("Attic", &at(&id, "sums"), json!([path]).to_string()).await.0, 403, "{path}");
    }
    assert_eq!(post("Attic", &at(&id, "sums"), json!(["game/way", "game/ext"]).to_string()).await, (200, String::new()), "nor what a link leads to");
    let (_, sent) = post("Attic", &at(&id, "files"), json!(["game/way"]).to_string()).await;
    assert!(sent.contains("can't read game/way") && !sent.ends_with("\ns"), "a link isn't followed: {sent}");
    drop(child.wait_with_output_killed());
    until("the job to go", 30, || st.heavy.queue().live.iter().all(|l| l.ending)).await;
    assert_eq!(post("Attic", &at(&id, "files"), json!(["game/scene"]).to_string()).await.0, 404, "once stopped");
    post("Attic", "/helper/hello", hello(json!([]))).await;
    assert_eq!(under_way(&st), 0);

    // One that names no folder reads nothing.
    for options in [&["--any-computer"][..], &["--mac", "Attic"]] {
        let child = heavy(&st, &a, &[options, &["x"]].concat());
        until("the job to start", 30, || running_on(&st, "Attic") == 1).await;
        let v: Value = serde_json::from_str(&post("Attic", "/helper/hello", hello(json!([]))).await.1).unwrap();
        let id = v["start"][0].as_str().unwrap();
        for path in ["secret", "game/scene", ""] {
            assert_eq!(post("Attic", &at(id, "files"), json!([path]).to_string()).await.0, 403, "{options:?}: {path}");
            assert_eq!(post("Attic", &at(id, "sums"), json!([path]).to_string()).await.0, 403, "{options:?}: {path}");
        }
        drop(child.wait_with_output_killed());
        until("the job to go", 30, || st.heavy.queue().live.iter().all(|l| l.ending)).await;
        post("Attic", "/helper/hello", hello(json!([]))).await;
        assert_eq!(under_way(&st), 0);
    }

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
    assert_eq!(out.split_whitespace().collect::<Vec<_>>(), [unsafe { libc::getuid() }.to_string(), low()], "{err}");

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

/// On Linux scripts/test-linux-helper.sh checks this, with its systemd.
#[cfg(target_os = "macos")]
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

/// The connection between a Helper Mac and the Loft in charge, which a test cuts and restores.
struct Wire {
    port: u16,
    /// The port of the Loft at its other end; none while it is cut.
    to: tokio::sync::watch::Sender<Option<u16>>,
    /// All that Loft sent over it.
    sent: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl Wire {
    async fn new(st: &AppState) -> Wire {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (to, seen) = tokio::sync::watch::channel(Some(st.cfg.port));
        let sent = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let heard = sent.clone();
        tokio::spawn(async move {
            while let Ok((mut near, _)) = listener.accept().await {
                let mut seen = seen.clone();
                let Some(port) = *seen.borrow_and_update() else { continue };
                let heard = heard.clone();
                tokio::spawn(async move {
                    let mut far = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                    let ((mut from_near, mut to_near), (mut from_far, mut to_far)) = (near.split(), far.split());
                    let back = async {
                        let mut buf = vec![0; 64 * 1024];
                        while let Ok(n @ 1..) = from_far.read(&mut buf).await {
                            heard.lock().unwrap().extend(&buf[..n]);
                            if to_near.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                        }
                    };
                    tokio::select! {
                        _ = tokio::io::copy(&mut from_near, &mut to_far) => {}
                        _ = back => {}
                        _ = seen.changed() => {}
                    }
                });
            }
        });
        Wire { port, to, sent }
    }

    /// Which of `texts` Loft sent since this was last asked.
    fn sent<'a>(&self, texts: &[&'a str]) -> Vec<&'a str> {
        let sent = String::from_utf8_lossy(&std::mem::take(&mut *self.sent.lock().unwrap())).into_owned();
        texts.iter().filter(|t| sent.contains(**t)).copied().collect()
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn cut(&self) {
        self.to.send(None).unwrap();
    }

    fn restore(&self, st: &AppState) {
        self.to.send(Some(st.cfg.port)).unwrap();
    }
}

/// What `loft-heavy` wrote to its errors so far.
type Said = std::sync::Arc<std::sync::Mutex<String>>;

fn listen(c: &mut Child) -> Said {
    use std::io::{BufRead, BufReader};
    let (said, err) = (Said::default(), c.stderr.take().unwrap());
    let to = said.clone();
    std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).for_each(|l| *to.lock().unwrap() += &format!("{l}\n")));
    said
}

async fn ends(c: Child) -> Output {
    let done = tokio::time::timeout(Duration::from_secs(60), tokio::task::spawn_blocking(move || c.wait_with_output().unwrap()));
    done.await.expect("the job to end").unwrap()
}

/// Long enough for Loft to see that a Mac is gone, and then to give it up.
const GONE: Duration = Duration::from_secs(31);
const GIVEN_UP: Duration = Duration::from_secs(31 + 5 * 60 + 1);

const LOST: &str = "Attic lost its connection to Loft. The job goes on there, and Loft waits 5 minutes for it.\n";
const AGAIN: &str = "Attic wasn't back after 5 minutes. The job starts again from the beginning on another Mac.\n";

#[tokio::test(flavor = "multi_thread")]
async fn short_drops_change_nothing() {
    let (st, a, ws) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    let make = "seq -f %.0f 1 2000000; mkdir game/out; for i in 1 2 3 4 5 6; do seq -f %.0f 1 1000000 > game/out/$i; done; exit 5";
    let mut c = heavy(&st, &a, &["--folder", "game", "--bring", "game/out", "sh", "-c", make]);
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let said = listen(&mut c);
    until("the job to start", 30, || running_on(&st, &mac.id) == 1).await;
    let ended = done.clone();
    let out = tokio::spawn(async move {
        let out = ends(c).await;
        ended.store(true, std::sync::atomic::Ordering::SeqCst);
        out
    });
    let mut cuts = 0;
    while !done.load(std::sync::atomic::Ordering::SeqCst) {
        wire.cut();
        tokio::time::sleep(Duration::from_millis(50)).await;
        wire.restore(&st);
        cuts += 1;
        // Longer each time, so the biggest call gets through in the end on any Mac.
        tokio::time::sleep(Duration::from_millis(100 * cuts)).await;
    }
    let out = out.await.unwrap();
    let seq = |n: u32| (1..=n).map(|i| format!("{i}\n")).collect::<String>();
    assert!(cuts > 5, "{cuts}");
    assert!(out.stdout == seq(2_000_000).as_bytes(), "{} bytes", out.stdout.len());
    until("its last line", 30, || said.lock().unwrap().contains("Ran on")).await;
    let said = said.lock().unwrap().clone();
    assert!(out.status.code() == Some(5) && said.starts_with("Ran on Attic in ") && said.lines().count() == 1, "{said}");
    let file = seq(1_000_000);
    assert!((1..=6).all(|i| text(ws.join(format!("game/out/{i}"))) == file));
}

#[tokio::test(flavor = "multi_thread")]
async fn while_its_mac_is_away_a_job_runs_on_and_nothing_is_missing_once_it_is_back() {
    let (st, a, ws) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    // The second one ends while the connection is down.
    for back_first in [true, false] {
        let make = "echo $$ > pid; while [ ! -f cut ]; do sleep 0.05; done; seq 1 500000; touch past; while [ ! -f go ]; do sleep 0.05; done; echo made > game/out; exit 3";
        let mut c = heavy(&st, &a, &["--folder", "game", "--bring", "game/out", "sh", "-c", make]);
        let said = listen(&mut c);
        // Read as it comes: a full pipe would hold up what it says next.
        let out = tokio::spawn(ends(c));
        let at = |file: &str| mac.copy(&a).join(file);
        let pid = pids(at("pid"), 1).await[0];
        wire.cut();
        crate::helpers::tests::later(&st, GONE);
        until("the job to say so", 30, || *said.lock().unwrap() == LOST).await;
        std::fs::write(at("cut"), "").unwrap();
        // More than its pipe holds.
        until("the job to go on", 30, || at("past").exists()).await;
        if back_first {
            wire.restore(&st);
            until("the Mac to be back", 30, || said.lock().unwrap().contains("Attic is back.\n")).await;
            assert!(alive(pid));
        }
        std::fs::write(at("go"), "").unwrap();
        if !back_first {
            until("the job to end there", 30, || text(at("game/out")) == "made\n").await;
            assert_eq!(text(ws.join("game/out")), "", "nothing came yet");
            wire.restore(&st);
        }
        let out = out.await.unwrap();
        until("its last line", 30, || said.lock().unwrap().contains("Ran on")).await;
        let said = said.lock().unwrap().clone();
        assert_eq!(out.status.code(), Some(3), "{said}");
        assert!(out.stdout == (1..=500_000).map(|i| format!("{i}\n")).collect::<String>().as_bytes(), "{} bytes", out.stdout.len());
        // How the job ended may come before that Mac's next call.
        let rest = said.strip_prefix(LOST).map(|r| r.strip_prefix("Attic is back.\n").unwrap_or(r));
        assert!(rest.is_some_and(|r| r.starts_with("Ran on Attic in ") && r.lines().count() == 1), "{said}");
        assert_eq!(text(ws.join("game/out")), "made\n");
        std::fs::remove_file(ws.join("game/out")).unwrap();
        for f in ["pid", "cut", "past", "go"] {
            std::fs::remove_file(at(f)).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mac_away_too_long_loses_its_job_to_another_and_what_it_did_is_dropped() {
    let (st, a, ws) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    let there = std::fs::canonicalize(&*mac.folder).unwrap();
    // The one there still runs when that Mac is back, or ended meanwhile.
    for ended in [false, true] {
        let make = format!("echo $$ > pid; pwd -P; pwd -P > game/out; case $PWD in {}/*) while [ ! -f go ]; do sleep 0.05; done;; esac", there.display());
        let mut c = heavy(&st, &a, &["--folder", "game", "--bring", "game/out", "sh", "-c", &make]);
        let said = listen(&mut c);
        let pid = pids(mac.copy(&a).join("pid"), 1).await[0];
        wire.cut();
        crate::helpers::tests::later(&st, GONE);
        crate::helpers::tests::later(&st, GIVEN_UP - Duration::from_secs(3));
        assert_eq!(running_on(&st, &mac.id), 1, "not yet");
        crate::helpers::tests::later(&st, GIVEN_UP);
        let out = ends(c).await;
        until("its last line", 30, || said.lock().unwrap().contains("Ran on")).await;
        let said = said.lock().unwrap().clone();
        assert!(said.starts_with(&format!("{LOST}{AGAIN}Ran on {} in ", mac_name())) && said.lines().count() == 3, "{said}");
        let here = format!("{}\n", std::fs::canonicalize(&ws).unwrap().display());
        assert!(out.status.code() == Some(0) && String::from_utf8_lossy(&out.stdout).ends_with(&here), "{out:?}");
        assert_eq!(list(&st).await["finished"][0]["mac"], mac_name());
        assert!(alive(pid), "Loft can't reach it yet");
        if ended {
            std::fs::write(mac.copy(&a).join("go"), "").unwrap();
            until("the one there to end", 30, || !alive(pid)).await;
        }
        wire.restore(&st);
        until("the one there to be stopped", 30, || !alive(pid)).await;
        // It gets another only once that one is gone.
        let (code, _, err) = ran(&st, &a, &["--mac", "Attic", "true"]).await;
        assert!(code == 0 && err.contains("Ran on Attic"), "{err}");
        assert_eq!(text(ws.join("game/out")), here, "one result only");
        let _ = std::fs::remove_file(mac.copy(&a).join("go"));
        for f in [ws.join("game/out"), ws.join("pid"), mac.copy(&a).join("pid")] {
            std::fs::remove_file(f).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_asked_for_the_mac_that_is_away_fails_and_a_cancelled_one_ends_at_once() {
    let (st, a, _) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    for cancelled in [false, true] {
        let mut c = heavy(&st, &a, &["--mac", "Attic", "sh", "-c", "echo $$ > pid; sleep 45"]);
        let said = listen(&mut c);
        let pid = pids(mac.copy(&a).join("pid"), 1).await[0];
        wire.cut();
        crate::helpers::tests::later(&st, GONE);
        if cancelled {
            let id = list(&st).await["running"][0]["id"].as_str().unwrap().to_string();
            assert_eq!(st.http.post(url(&st, &format!("/api/heavy-jobs/{id}/cancel"))).json(&json!({})).timeout(Duration::from_secs(10)).send().await.unwrap().status(), 200);
        } else {
            crate::helpers::tests::later(&st, GIVEN_UP);
        }
        let out = ends(c).await;
        let (code, first, last) = if cancelled { (143, "Stopped on Attic after ", ": the user cancelled it.\n") } else { (1, "Failed on Attic after ", ": Attic wasn't back after 5 minutes, and this job may run only there.\n") };
        until("its last line", 30, || said.lock().unwrap().ends_with(last)).await;
        let said = said.lock().unwrap().clone();
        assert!(out.status.code() == Some(code) && said.starts_with(&format!("{LOST}{first}")) && said.lines().count() == 2, "{said}");
        let job = list(&st).await["finished"][0].clone();
        assert_eq!((job["state"].as_str(), job["mac"].as_str()), (Some(if cancelled { "cancelled" } else { "finished" }), Some("Attic")), "{job}");
        assert!(under_way(&st) == 0 && alive(pid));
        wire.restore(&st);
        until("the one there to be stopped", 30, || !alive(pid)).await;
        std::fs::remove_file(mac.copy(&a).join("pid")).unwrap();
        until("the Mac to be back", 30, || crate::helpers::ready(&st).len() == 1).await;
    }
}

/// Loft takes in how a job ended just as it would give its Mac up.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_whose_results_are_being_placed_isn_t_started_again() {
    let (st, a, ws) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let (child, id) = given(&st, &a, "game/out").await;
    let files: String = (0..20_000).map(|i| format!("{}\nbad", json!({ "path": format!("game/out/{i}"), "kind": "file", "size": 3, "mtime": 0, "mode": 420 }))).collect();
    assert_eq!(post(&st, "Attic", &format!("/helper/jobs/{id}/results/0"), files).await.0, 200);
    crate::helpers::tests::later(&st, GONE);
    let end = async { post(&st, "Attic", &format!("/helper/jobs/{id}/end/1"), json!({ "code": 0, "missing": [] }).to_string()).await.0 };
    let gives_up = async {
        until("the first result", 30, || ws.join("game/out/0").exists()).await;
        assert!(!ws.join("game/out/19999").exists(), "too late to test it");
        crate::helpers::tests::later(&st, GIVEN_UP);
    };
    assert_eq!(tokio::join!(end, gives_up).0, 200);
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code() == Some(0) && err.starts_with(&format!("{LOST}Ran on Attic in ")), "{err}");
}

/// A Mac that is given up while Loft still takes in what it sent: that never mixes with what the next Mac sends.
#[tokio::test(flavor = "multi_thread")]
async fn results_still_being_taken_in_from_one_mac_don_t_mix_with_the_next_one_s() {
    const FILES: usize = 10_000;
    let (st, a, ws) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let (child, id) = given(&st, &a, "game/out").await;
    let files = |n: usize, what: &str| (0..n).map(|i| format!("{}\n{what}", json!({ "path": format!("game/out/{i}"), "kind": "file", "size": 3, "mtime": 0, "mode": 420 }))).collect::<String>();
    crate::helpers::tests::later(&st, GONE);
    let results = format!("/helper/jobs/{id}/results/0");
    let first = async { post(&st, "Attic", &results, files(FILES, "old")).await.0 };
    let gives_up = async {
        until("the first Mac's results to come", 30, || remote::aside(&st, &id).join("50").exists()).await;
        crate::helpers::tests::later(&st, GIVEN_UP);
        assert!(!remote::aside(&st, &id).join((FILES - 1).to_string()).exists(), "too late to test it");
        assert_eq!(running_on(&st, "Attic"), 1, "not while its call is worked on");
    };
    assert_eq!(tokio::join!(first, gives_up).0, 200);

    add(&st, "Cellar");
    post(&st, "Cellar", "/helper/hello", hello(json!([]))).await;
    // Only that: `later` would take Cellar for gone too.
    remote::give_up(&st, std::time::Instant::now() + GIVEN_UP);
    assert_eq!(running_on(&st, "Cellar"), 1);
    post(&st, "Cellar", "/helper/hello", hello(json!([]))).await;
    assert_eq!(post(&st, "Attic", &format!("/helper/jobs/{id}/results/1"), files(1, "old")).await.0, 404);
    // Fewer than the first Mac sent: none of the others may come along.
    assert_eq!(post(&st, "Cellar", &results, files(100, "new")).await.0, 200);
    assert_eq!(post(&st, "Cellar", &format!("/helper/jobs/{id}/end/1"), json!({ "code": 0, "missing": [] }).to_string()).await.0, 200);
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    assert!((0..100).all(|i| text(ws.join(format!("game/out/{i}"))) == "new"));
    assert_eq!(std::fs::read_dir(ws.join("game/out")).unwrap().count(), 100);
    assert!(!remote::aside(&st, &id).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_of_loft_its_jobs_there_are_stopped_and_show_as_interrupted() {
    let (st, a, _) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    // Its shell reaches Loft the same way, so it sees it go too.
    let job = ["--folder", "game", "sh", "-c", &format!("{FAMILY} wait")];
    let c = command(loft_exe().unwrap()).arg(ARG).args(job).env(URL_VAR, format!("{}/heavy/{}", wire.url(), a.id)).env_remove(MARK).current_dir(workspace(&st, &a.id)).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let started = pids(mac.copy(&a).join("pids"), 4).await;
    wire.cut();
    let out = ends(c).await;
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code() == Some(143) && err.starts_with("Stopped on Attic after ") && err.ends_with(": Loft stopped or restarted, run it again.\n"), "{err}");

    // The next Loft: the same data, and nothing in its memory.
    let mut next = st.clone();
    (next.heavy, next.helpers) = Default::default();
    interrupted(&next);
    serve(&mut next).await;
    let shown = list(&next).await["finished"][0].clone();
    assert_eq!((shown["state"].as_str(), shown["mac"].as_str(), shown["why"].as_str()), (Some("interrupted"), Some("Attic"), Some("Loft stopped before it ended")));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(started.iter().all(|p| alive(*p)), "it can't reach that Mac yet");
    wire.restore(&next);
    until("them to be stopped", 30, || started.iter().all(|p| !alive(*p))).await;
    let (code, _, err) = ran(&next, &a, &["--mac", "Attic", "true"]).await;
    assert!(code == 0 && err.contains("Ran on Attic"), "{err}");
}

/// A program at `path`, with this shell `script`.
fn tool(path: &Path, script: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// What `loft-heavy` says of `program`, which Attic lacks.
fn lacking(program: &str, has: &str) -> String {
    let same = if has.contains("either") { "" } else { ", in the same version as here" };
    format!("Attic has no {program}. {has} To run the next job there, install it{same}: loft-heavy --mac Attic <install command>\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_whose_programs_are_missing_goes_to_a_mac_that_has_them_and_says_which_and_our_version() {
    let (st, a, _) = setup().await;
    st.db.update_agent(&a.id, |a| a.allowed_tools = vec!["Bash(sh *)".into(), "Bash(mute *)".into()]).unwrap();
    let mac = attic(&st, "Attic").await;
    let tools = crate::testdir::TempDir::new("tools");
    let dir = tools.to_str().unwrap();
    tool(&tools.join("renderer"), "echo Renderer; echo '  build 4.2.1  '");
    // As a script in the agent's own folder could be: no rule allows it, and only `--needs` names it.
    tool(&tools.join("sneaky"), "touch \"$0.ran\"; echo 1.0");
    tool(&tools.join("mute"), "echo no such option >&2; exit 1");
    let here = |lacks: String| format!("{lacks}This job goes to another Mac.\nRan on {} in ", mac_name());
    let version = lacking("renderer", "This Mac has: build 4.2.1.");
    for (args, lacks) in [
        // The command's own, also behind a wrapper.
        (&["renderer"][..], version.clone()),
        (&["env", "SEED=4", "renderer"], version.clone()),
        // Those it names.
        (
            &["--needs", "sneaky", "--needs=mute", "sh", "-c", "renderer"],
            lacking("sneaky", "This Mac has it, but none of your permission rules allows `sneaky --version`, so its version wasn't read.") + &lacking("mute", "This Mac has it, but its version couldn't be read."),
        ),
    ] {
        let (code, out, err) = ran_in(&st, &a, &[&["--folder", "game"], args].concat(), dir).await;
        assert_eq!((code, out.as_str()), (0, "Renderer\n  build 4.2.1  \n"), "{err}");
        assert!(err.starts_with(&here(lacks)), "{err}");
    }
    assert!(!tools.join("sneaky.ran").exists(), "it ran with no one's approval");
    assert!(!mac.copy(&a).exists(), "nothing was sent for them");
    let (code, _, err) = ran(&st, &a, &["--folder", "game", "renderer"]).await;
    assert!(code == 127 && err.starts_with(&lacking("renderer", "This Mac doesn't have it either.")), "no Mac has it: {code} {err}");

    // Another Helper Mac has it, and this one doesn't: the job waits for that one, and doesn't fail here.
    let cellar = attic(&st, "Cellar").await;
    tool(&cellar.folder.join("home/bin/renderer"), "echo there");
    std::fs::write(cellar.folder.join("home").join(PROFILE), "export PATH=$HOME/bin:$PATH").unwrap();
    let mut busy = heavy(&st, &a, &["--mac", "Cellar", "sleep", "45"]);
    until("it to run", 30, || running_on(&st, &cellar.id) == 1).await;
    let mut c = heavy(&st, &a, &["--folder", "game", "renderer"]);
    let said = listen(&mut c);
    until("it to wait", 30, || said.lock().unwrap().contains("Waiting for room on any Mac")).await;
    busy.kill().unwrap();
    busy.wait().unwrap();
    let out = ends(c).await;
    until("its last line", 30, || said.lock().unwrap().contains("Ran on Cellar")).await;
    assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(0), &b"there\n"[..]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_asked_for_the_mac_that_lacks_its_program_fails_and_says_so() {
    let (st, a, _) = setup().await;
    st.db.update_agent(&a.id, |a| a.allowed_tools = vec!["Bash(renderer *)".into()]).unwrap();
    let _mac = attic(&st, "Attic").await;
    let tools = crate::testdir::TempDir::new("tools");
    tool(&tools.join("renderer"), "echo 4.2; touch ran");
    let (code, out, err) = ran_in(&st, &a, &["--mac", "Attic", "--needs", "renderer", "echo", "ran"], tools.to_str().unwrap()).await;
    let first = format!("{}Failed on Attic after ", lacking("renderer", "This Mac has: 4.2."));
    assert!(code == 1 && out.is_empty() && err.starts_with(&first) && err.ends_with(": Attic has no renderer, and this job may run only there.\n"), "{code} {err}");
    let job = list(&st).await["finished"][0].clone();
    assert_eq!((job["mac"].as_str(), job["why"].as_str()), (Some("Attic"), Some("Attic has no renderer, and this job may run only there")));
    assert_eq!(under_way(&st), 0);
}

/// The user's Terminal reads [`PROFILE`]. What that starts ends too.
#[tokio::test(flavor = "multi_thread")]
async fn a_job_installs_a_program_where_the_terminal_there_finds_it_and_the_next_one_runs_it() {
    let (st, a, _) = setup().await;
    let mac = attic(&st, "Attic").await;
    let pid = mac.child.id();
    let install = &r#"mkdir -p ~/tools; printf '#!/bin/sh\necho made on Attic\n' > ~/tools/renderer; chmod 755 ~/tools/renderer; printf 'echo Welcome\nsleep 45 &\necho $! >> ~/left\nexport PATH="$HOME/tools:$PATH"\n' > ~/PROFILE"#.replace("PROFILE", PROFILE);
    let (code, _, err) = ran(&st, &a, &["--mac", "Attic", "sh", "-c", install]).await;
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = ran(&st, &a, &["--folder", "game", "renderer"]).await;
    assert_eq!((code, out.as_str()), (0, "made on Attic\n"), "{err}");
    assert!(err.starts_with("Ran on Attic in ") && err.lines().count() == 1, "{err}");
    assert_eq!(mac.child.id(), pid);
    let left = pids(mac.folder.join("home/left"), 1).await;
    assert!(!alive(left[0]), "what the user's profile started runs on");
}

/// A Helper Mac names programs the job didn't ask about: `loft-heavy` would run them here for their version.
#[tokio::test(flavor = "multi_thread")]
async fn only_programs_the_job_needs_are_taken_as_missing() {
    let (st, a, _) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let (child, id) = given(&st, &a, "game/out").await;
    let end = json!({ "code": null, "missing": [], "lacks": ["/bin/date"] }).to_string();
    assert_eq!(post(&st, "Attic", &format!("/helper/jobs/{id}/end/0"), end).await.0, 200);
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code() == Some(1) && !err.contains("/bin/date") && err.contains("it didn't say how it ended"), "{err}");
}

/// Pauses or resumes Helper Mac `id`.
async fn pause(st: &AppState, id: &str, paused: bool) {
    assert_eq!(st.http.put(url(st, &format!("/api/helper-macs/{id}"))).json(&json!({ "paused": paused })).send().await.unwrap().status(), 200);
}

async fn remove(st: &AppState, id: &str) {
    assert_eq!(st.http.delete(url(st, &format!("/api/helper-macs/{id}"))).timeout(Duration::from_secs(10)).send().await.unwrap().status(), 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_mac_ends_its_job_and_gets_no_more_until_it_is_resumed() {
    let (st, a, ws) = setup().await;
    let mac = attic(&st, "Attic").await;
    st.db.set_helper_mac_at_once(&mac.id, 4).unwrap();
    let job = heavy(&st, &a, &["--folder", "game", "sh", "-c", "echo $$ > pid; while [ ! -f go ]; do sleep 0.05; done; echo done"]);
    pids(mac.copy(&a).join("pid"), 1).await;
    pause(&st, &mac.id, true).await;
    let shown = list(&st).await["helpers"][0].clone();
    assert_eq!((&shown["paused"], &shown["running"], &shown["state"]), (&json!(true), &json!(1), &json!("online")));
    std::fs::create_dir_all(ws.join("film")).unwrap();
    let (_, _, err) = ran(&st, &a, &["--folder", "film", "true"]).await;
    assert!(err.contains(&format!("Ran on {} in ", mac_name())), "it has room, but is paused: {err}");
    let mut waits = heavy(&st, &a, &["--mac", "Attic", "--folder", "film", "echo", "ran"]);
    let said = listen(&mut waits);
    until("why it waits", 30, || said.lock().unwrap().contains('\n')).await;
    assert_eq!(said.lock().unwrap().as_str(), "Attic is paused in Loft. This heavy job waits for it: place 1 of 1 in the queue.\n");

    std::fs::write(mac.copy(&a).join("go"), "").unwrap();
    let out = job.wait_with_output().unwrap();
    assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(0), &b"done\n"[..]), "it ran to its end: {out:?}");
    assert_eq!((running_on(&st, &mac.id), under_way(&st)), (0, 1), "the other still waits");
    pause(&st, &mac.id, false).await;
    let out = ends(waits).await;
    assert_eq!((out.status.code(), out.stdout.as_slice()), (Some(0), &b"ran\n"[..]));
    until("its last line", 30, || said.lock().unwrap().contains("Ran on Attic in ")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_mac_moves_its_job_fails_those_that_asked_for_it_and_cleans_it_up() {
    let (st, a, ws) = setup().await;
    let mut mac = attic(&st, "Attic").await;
    // Its folder goes too: what the test looks at later is elsewhere.
    let notes = crate::testdir::TempDir::new("notes");
    st.db.set_helper_mac_at_once(&mac.id, 2).unwrap();
    std::fs::create_dir_all(ws.join("film")).unwrap();
    let there = std::fs::canonicalize(&*mac.folder).unwrap();
    let on = |file: &str, more: &str| format!("case $PWD in {}/*) echo $$ > {}; {more} sleep 45;; esac; echo here", there.display(), notes.join(file).display());
    // A program it installs, out of Loft's folder.
    let mut moves = heavy(&st, &a, &["--folder", "game", "sh", "-c", &on("moves", &format!("echo tool > {}; chmod 555 game;", notes.join("tool").display()))]);
    let mut stuck = heavy(&st, &a, &["--mac", "Attic", "--folder", "film", "sh", "-c", &on("stuck", "")]);
    let started = [pids(notes.join("moves"), 1).await[0], pids(notes.join("stuck"), 1).await[0]];
    let mut waits = heavy(&st, &a, &["--mac", "Attic", "true"]);
    until("the third", 30, || under_way(&st) == 3).await;
    let said = [&mut moves, &mut stuck, &mut waits].map(listen);

    // This Mac has no room until Attic is done: it is the same computer here, and would end the job where it starts again too.
    assert_eq!(set_at_once(&st, json!(1)).await, 200);
    let full = Fake::ask(&st, &a, "full").await;
    remove(&st, &mac.id).await;
    assert_eq!(list(&st).await["helpers"], json!([]));
    mac.ends().await;
    full.ends(&st, &a, 0).await;
    let [moved, stuck, waited] = [ends(moves).await, ends(stuck).await, ends(waits).await];
    assert_eq!((moved.status.code(), moved.stdout.as_slice()), (Some(0), &b"here\n"[..]));
    assert_eq!((stuck.status.code(), waited.status.code()), (Some(1), Some(1)));
    let why = "Attic was removed from Loft, and this job may run only there.\n";
    for (said, starts, ends) in [
        (&said[0], "Attic was removed from Loft. The job starts again from the beginning on another Mac.\n".to_string(), String::new()),
        (&said[1], "Failed on Attic after ".into(), why.into()),
        (&said[2], "Waiting for room on Attic: place 1 of 1 in the queue of heavy jobs.\n".into(), format!("Not run: {why}")),
    ] {
        until("its last line", 30, || said.lock().unwrap().starts_with(&starts) && said.lock().unwrap().ends_with(&ends)).await;
    }

    assert!(!there.exists(), "with its program, key and workspaces, one of them read-only");
    assert!(started.iter().all(|p| !alive(*p)));
    assert_eq!(text(notes.join("tool")), "tool\n", "what an agent installed stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mac_removed_while_away_cleans_itself_up_when_it_is_back_but_not_one_added_again() {
    let (st, a, _) = setup().await;
    let wire = Wire::new(&st).await;
    let mut mac = attic_by(&st, "Attic", &wire.url()).await;
    let notes = crate::testdir::TempDir::new("notes");
    let script = format!("case $PWD in {}/*) echo $$ > {}; sleep 45;; esac", std::fs::canonicalize(&*mac.folder).unwrap().display(), notes.join("pid").display());
    let mut job = heavy(&st, &a, &["--folder", "game", "sh", "-c", &script]);
    let said = listen(&mut job);
    let pid = pids(notes.join("pid"), 1).await[0];
    wire.cut();
    crate::helpers::tests::later(&st, GONE);
    remove(&st, &mac.id).await;
    assert_eq!(ends(job).await.status.code(), Some(0), "at once, not after 5 minutes");
    assert!(said.lock().unwrap().contains("Attic was removed from Loft."));
    assert!(alive(pid) && mac.copy(&a).exists(), "Loft can't reach it yet");
    wire.restore(&st);
    mac.ends().await;
    assert!(!mac.folder.exists() && !alive(pid));

    // The line was pasted there again before the old helper heard.
    let mut mac = attic(&st, "Attic").await;
    std::fs::write(mac.folder.join("loft"), "the new one").unwrap();
    std::fs::write(mac.folder.join("key"), "the new key").unwrap();
    remove(&st, &mac.id).await;
    mac.ends().await;
    assert_eq!((text(mac.folder.join("key")).as_str(), text(mac.folder.join("loft")).as_str()), ("the new key", "the new one"));
}

/// The Mac is removed while Loft takes in what it sent, and while one of its jobs is being cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_mac_s_last_results_don_t_mix_with_the_next_one_s_and_a_cancelled_job_ends() {
    const FILES: usize = 10_000;
    let (st, a, ws) = setup().await;
    add(&st, "Attic");
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let (child, id) = given(&st, &a, "game/out").await;
    let files = |n: usize, what: &str| (0..n).map(|i| format!("{}\n{what}", json!({ "path": format!("game/out/{i}"), "kind": "file", "size": 3, "mtime": 0, "mode": 420 }))).collect::<String>();
    add(&st, "Cellar");
    let results = format!("/helper/jobs/{id}/results/0");
    let first = async { post(&st, "Attic", &results, files(FILES, "old")).await.0 };
    let removes = async {
        until("the first Mac's results to come", 30, || remote::aside(&st, &id).join("50").exists()).await;
        assert!(!remote::aside(&st, &id).join((FILES - 1).to_string()).exists(), "too late to test it");
        post(&st, "Cellar", "/helper/hello", hello(json!([]))).await;
        remove(&st, "Attic").await;
        assert!(remote::aside(&st, &id).join((FILES - 1).to_string()).exists(), "that call ended first");
    };
    tokio::join!(first, removes);
    assert_eq!(running_on(&st, "Cellar"), 1);
    assert_eq!(post(&st, "Attic", &format!("/helper/jobs/{id}/results/1"), files(1, "old")).await.0, 410);
    post(&st, "Cellar", "/helper/hello", hello(json!([]))).await;
    assert_eq!(post(&st, "Cellar", &results, files(100, "new")).await.0, 200);
    assert_eq!(post(&st, "Cellar", &format!("/helper/jobs/{id}/end/1"), json!({ "code": 0, "missing": [] }).to_string()).await.0, 200);
    assert_eq!(child.wait_with_output().unwrap().status.code(), Some(0));
    assert_eq!(std::fs::read_dir(ws.join("game/out")).unwrap().count(), 100);

    let child = heavy(&st, &a, &["--folder", "game", "x"]);
    until("the job to start", 30, || running_on(&st, "Cellar") == 1).await;
    post(&st, "Cellar", "/helper/hello", hello(json!([]))).await;
    stop_agent(&st, &a.id);
    assert_eq!(under_way(&st), 1, "until that Mac says it ended");
    remove(&st, "Cellar").await;
    assert_eq!((under_way(&st), child.wait_with_output().unwrap().status.code()), (0, Some(143)));
    assert_eq!(list(&st).await["finished"][0]["state"], "cancelled");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_unused_for_2_days_and_a_deleted_agent_s_workspace_go_from_that_mac() {
    let (st, a, ws) = setup().await;
    let mut mac = attic(&st, "Attic").await;
    std::fs::create_dir_all(ws.join("film")).unwrap();
    for folder in ["film", "game"] {
        let (code, _, err) = ran(&st, &a, &["--folder", folder, "true"]).await;
        assert!(code == 0 && err.contains("Ran on Attic"), "{err}");
    }
    let b = agent(&st, "Bob", "");
    std::fs::create_dir_all(workspace(&st, &b.id).join("game")).unwrap();
    ran(&st, &b, &["--folder", "game", "true"]).await;
    // A quick command, which names no folder, doesn't count as using them all.
    assert_eq!(ran(&st, &a, &there_quick("true")).await.0, 0);
    // As if the film was used 2 days ago: it is gone once the helper looks, as it does when it starts.
    until("its last use to be noted", 30, || text(mac.folder.join("used.json")).contains(&b.id)).await;
    mac.child.kill().unwrap();
    mac.child.wait().unwrap();
    let mut used: Value = serde_json::from_str(&text(mac.folder.join("used.json"))).unwrap();
    let last = used[&a.id]["film"].as_u64().unwrap();
    used[&a.id]["film"] = json!(last - 2 * 24 * 60 * 60);
    std::fs::write(mac.folder.join("used.json"), used.to_string()).unwrap();
    mac.child = start(&mac.folder);
    until("the film to go", 30, || !mac.copy(&a).join("film").exists()).await;
    assert_eq!(text(mac.copy(&a).join("game/scene")), "a scene", "the game was used since");

    st.db.delete_agent(&b.id).unwrap();
    until("Bob's workspace to go", 40, || !mac.copy(&b).exists()).await;
    assert!(mac.copy(&a).join("game/scene").exists());
    let (_, _, err) = ran(&st, &a, &["--folder", "film", "true"]).await;
    assert!(err.contains("Ran on Attic"), "its copy is made again: {err}");
}

/// A helper computer of kind `system` that can take jobs, played by the test: its id, name and key are `id`.
async fn joins(st: &AppState, id: &str, system: &str) {
    add(st, id);
    let hash: String = sha2::Sha256::digest(id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    st.db.save_helper_mac(id, id, system, &hash, &now()).unwrap();
    assert_eq!(post(st, id, "/helper/hello", hello(json!([]))).await.0, 200);
}

/// The user moves job `id`: the answer's status, and why not.
async fn moves_to(st: &AppState, id: &str, to: &str) -> (u16, String) {
    let r = st.http.post(url(st, &format!("/api/heavy-jobs/{id}/move"))).json(&json!({ "to": to })).send().await.unwrap();
    (r.status().as_u16(), r.json::<Value>().await.unwrap()["error"].as_str().unwrap_or_default().into())
}

/// Job `id`, which waits, as the page gets it.
async fn waits(st: &AppState, id: &str) -> Value {
    list(st).await["waiting"].as_array().unwrap().iter().find(|j| j["id"] == id).expect("it waits").clone()
}

/// Where the page lets the user move job `id`, each with why not.
async fn offered(st: &AppState, id: &str) -> Vec<(String, String)> {
    waits(st, id).await["moves"].as_array().unwrap().iter().map(|m| (m["to"].as_str().unwrap().into(), m["no"].as_str().unwrap_or_default().into())).collect()
}

/// What the agent in `ws` asks for with `--folder game`, and `more`.
fn with_folder(ws: &Path, more: Value) -> Value {
    let mut ask = json!({ "command": ["x"], "cwd": ws, "folder": "game" });
    ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    ask
}

/// [`setup`], with this Mac full.
async fn full() -> (AppState, Agent, PathBuf, Fake) {
    let (st, a, ws) = setup().await;
    assert_eq!(set_at_once(&st, json!(1)).await, 200);
    let busy = Fake::ask(&st, &a, "busy").await;
    (st, a, ws, busy)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_user_moves_a_waiting_job_to_each_kind_of_computer_and_it_starts_there_at_once() {
    let (st, a, ws, busy) = full().await;
    let all = [("tower", "linux"), ("DEN", "windows"), ("Attic", "mac")];
    for (name, system) in all {
        joins(&st, name, system).await;
    }
    // Else it takes one by itself.
    pause(&st, "Attic", true).await;
    for (name, _) in all {
        let mut job = Fake::asks(&st, &a, with_folder(&ws, json!({}))).await;
        job.hears(|l| l["place"] == 1).await;
        assert_eq!(waits(&st, &job.id).await["to"], ANY_MAC);
        assert_eq!(moves_to(&st, &job.id, name).await, (200, String::new()));
        if name == "Attic" {
            assert_eq!((waits(&st, &job.id).await["to"].as_str(), running_on(&st, name)), (Some(name), 0), "it waits for the one that is paused");
            pause(&st, name, false).await;
        }
        assert_eq!(running_on(&st, name), 1);
        let mut told = vec![];
        while !told.iter().any(|l: &Value| l["start"].is_string()) {
            told.extend(job.told().await);
        }
        let note = json!({ "note": format!("The user moved this heavy job to {name}.") });
        assert_eq!(told.iter().filter(|l| **l == note).count(), 1, "{told:?}");
        let start = told.last().unwrap();
        assert_eq!((&start["mac"], &start["there"]), (&json!(name), &json!(true)));
        // What it sends and brings back is as its agent asked.
        let order: Value = st.http.get(url(&st, &format!("/helper/jobs/{}", job.id))).bearer_auth(name).send().await.unwrap().json().await.unwrap();
        assert_eq!((&order["folder"], &order["command"]), (&json!("game"), &json!(["x"])));
    }

    // And to this Mac, which is full: it waits, and starts here next.
    pause(&st, "Attic", true).await;
    let mut job = Fake::asks(&st, &a, with_folder(&ws, json!({ "mac": "attic" }))).await;
    assert_eq!(waits(&st, &job.id).await["to"], "Attic");
    assert_eq!(moves_to(&st, &job.id, HERE).await.0, 200);
    job.hears(|l| l["place"] == 1 && l["mac"] == mac_name().as_str() && l["held"].is_null()).await;
    let j = waits(&st, &job.id).await;
    assert_eq!((&j["to"], &j["only"]), (&json!(HERE), &json!(mac_name())));
    pause(&st, "Attic", false).await;
    assert_eq!(running_on(&st, "Attic"), 0, "only here now");
    busy.ends(&st, &a, 0).await;
    let here = mac_name();
    job.hears(|l| l["start"].is_string() && l["mac"] == here.as_str() && l["there"] == false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_job_keeps_its_turn_and_loft_heavy_says_who_moved_it_and_where() {
    let (st, a, ws, _busy) = full().await;
    joins(&st, "tower", "linux").await;
    pause(&st, "tower", true).await;
    let mut first = heavy(&st, &a, &["--folder", "game", "x"]);
    let said = listen(&mut first);
    until("it to wait", 30, || said.lock().unwrap().contains("place 1 of 1")).await;
    let id = st.heavy.queue().waiting()[0].clone();
    let second = Fake::asks(&st, &a, with_folder(&ws, json!({}))).await;
    let third = Fake::asks(&st, &a, with_folder(&ws, json!({}))).await;
    let asked_at = waits(&st, &id).await["asked_at"].clone();
    // The one asked for first is moved last.
    for job in [&second.id, &id] {
        assert_eq!(moves_to(&st, job, "tower").await.0, 200);
    }
    assert_eq!(st.heavy.queue().waiting(), [id.clone(), second.id.clone(), third.id.clone()]);
    assert_eq!(waits(&st, &id).await["asked_at"], asked_at);
    until("what it is told", 30, || said.lock().unwrap().contains("paused")).await;
    let lines = said.lock().unwrap().clone();
    assert!(lines.ends_with("\nThe user moved this heavy job to tower.\ntower is paused in Loft. This heavy job waits for it: place 1 of 3 in the queue.\n"), "{lines}");
    // Chosen again, nothing changes and nothing is said.
    assert_eq!(moves_to(&st, &id, "tower").await.0, 200);
    pause(&st, "tower", false).await;
    assert_eq!(running_on(&st, "tower"), 1);
    assert_eq!(st.heavy.queue().waiting(), [second.id.clone(), third.id.clone()], "the first has the first turn");
    assert_eq!(said.lock().unwrap().matches("The user moved").count(), 1);
    first.kill().unwrap();
    first.wait().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_isn_t_moved_where_it_can_t_run_and_the_page_says_why() {
    let (st, a, ws, _busy) = full().await;
    joins(&st, "Attic", "mac").await;
    joins(&st, "tower", "linux").await;
    // Loft's own rented one isn't offered.
    joins(&st, "loft-rent-1", "linux").await;
    let refused = async |id: &str, to: &str, why: &str| {
        let before = waits(&st, id).await["to"].clone();
        let (status, said) = moves_to(&st, id, to).await;
        assert!(status == 409 && said.contains(why), "{to}: {status} {said}");
        assert_eq!(waits(&st, id).await["to"], before);
    };
    let all = |here: &str, attic: &str, tower: &str, any: &str| [(HERE, here), ("Attic", attic), ("tower", tower), (ANY_MAC, any)].map(|(to, no)| (to.to_string(), no.to_string())).to_vec();

    // No folder named, and an agent on Codex.
    let none = "Its agent named no folder";
    let plain = Fake::ask(&st, &a, "plain").await;
    assert_eq!((waits(&st, &plain.id).await["to"].as_str(), offered(&st, &plain.id).await), (Some(HERE), all("", none, none, none)));
    let codex = agent(&st, "Cody", "");
    let codex = st.db.update_agent(&codex.id, |a| a.harness = crate::harness::CODEX.into()).unwrap().unwrap();
    let cody = Fake::ask(&st, &codex, "cody").await;
    let on = "Its agent is on Codex";
    assert_eq!(offered(&st, &cody.id).await, all("", on, on, on));
    for to in ["Attic", "tower", ANY_MAC] {
        refused(&plain.id, to, none).await;
        refused(&cody.id, to, on).await;
    }
    for to in [ANY_COMPUTER, "loft-rent-1", "nope", ""] {
        refused(&plain.id, to, "no such computer").await;
    }

    // It was on Attic, which has no renderer. This Mac has none either.
    let needs = with_folder(&ws, json!({ "needs": ["renderer"], "lacks_here": true, "missing_here": ["renderer"] }));
    let job = Fake::asks(&st, &a, needs.clone()).await;
    assert_eq!(running_on(&st, "Attic"), 1);
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    let second = Fake::asks(&st, &a, needs).await;
    assert_eq!(offered(&st, &second.id).await, all("It has no renderer", "", "", ""));
    refused(&second.id, HERE, "has no renderer").await;
    assert_eq!(moves_to(&st, &second.id, "tower").await.0, 200);
    assert_eq!(running_on(&st, "tower"), 1);
    drop(second);
    assert_eq!(post(&st, "Attic", &format!("/helper/jobs/{}/end/0", job.id), json!({ "code": null, "missing": [], "error": null, "lacks": ["renderer"] }).to_string()).await.0, 200);
    let (here, was) = ("It has no renderer", "The job was there before and couldn't run");
    assert_eq!(offered(&st, &job.id).await, all(here, was, "", ""));
    refused(&job.id, "Attic", was).await;

    // A job that named a computer and no folder can go back there.
    pause(&st, "Attic", true).await;
    let named = Fake::asks(&st, &a, json!({ "command": ["x"], "mac": "Attic" })).await;
    assert_eq!(moves_to(&st, &named.id, HERE).await.0, 200);
    assert_eq!(offered(&st, &named.id).await, all("", "", none, none));
    assert_eq!(moves_to(&st, &named.id, "Attic").await.0, 200);

    // Another site's page can't.
    let other = st.http.post(url(&st, &format!("/api/heavy-jobs/{}/move", named.id))).header("sec-fetch-site", "cross-site").json(&json!({ "to": HERE })).send().await.unwrap();
    assert_eq!(other.status(), 403);
    assert_eq!(waits(&st, &named.id).await["to"], "Attic");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_moved_off_any_computer_never_starts_here_without_its_programs_nor_counts_for_renting() {
    let (st, a, ws) = setup().await;
    for (name, system) in [("Attic", "mac"), ("tower", "linux")] {
        joins(&st, name, system).await;
        pause(&st, name, true).await;
    }
    let mut job = Fake::asks(&st, &a, with_folder(&ws, json!({ "any": true, "needs": ["renderer"], "lacks_here": true, "missing_here": ["renderer"] }))).await;
    assert_eq!((waits(&st, &job.id).await["to"].as_str(), for_rented(&st, false).len()), (Some(ANY_COMPUTER), 1));
    for (to, counts) in [(ANY_MAC, 0), (ANY_COMPUTER, 1), ("tower", 0), (ANY_MAC, 0)] {
        assert_eq!(moves_to(&st, &job.id, to).await.0, 200);
        assert_eq!((waits(&st, &job.id).await["to"].as_str(), for_rented(&st, false).len()), (Some(to), counts), "this Mac has room, but no renderer");
    }
    // A Linux computer doesn't take one that is for any Mac now.
    pause(&st, "tower", false).await;
    assert_eq!(running_on(&st, "tower"), 0);
    remove(&st, "Attic").await;
    job.hears(|l| l["failed"].as_str().is_some_and(|w| w.contains("has no renderer, and there is no other computer left to try"))).await;
    // With no other Mac left, that isn't offered.
    pause(&st, "tower", true).await;
    let job = Fake::asks(&st, &a, with_folder(&ws, json!({ "any": true, "needs": ["renderer"], "lacks_here": true, "missing_here": ["renderer"] }))).await;
    let (status, why) = moves_to(&st, &job.id, ANY_MAC).await;
    assert!(status == 409 && why.contains("This Mac has no renderer, and there is no other to try"), "{why}");
    assert_eq!(waits(&st, &job.id).await["to"], ANY_COMPUTER);
}

#[tokio::test(flavor = "multi_thread")]
async fn of_two_computers_with_one_name_a_job_goes_to_the_one_the_user_chose() {
    let (st, a, ws, _busy) = full().await;
    for (id, system) in [("one", "mac"), ("two", "linux")] {
        joins(&st, id, system).await;
        let hash: String = sha2::Sha256::digest(id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        st.db.save_helper_mac(id, &mac_name(), system, &hash, &now()).unwrap();
        pause(&st, id, true).await;
    }
    let job = Fake::asks(&st, &a, with_folder(&ws, json!({}))).await;
    assert_eq!(moves_to(&st, &job.id, "one").await.0, 200);
    pause(&st, "two", false).await;
    assert_eq!((running_on(&st, "two"), waits(&st, &job.id).await["to"].as_str()), (0, Some("one")));
    assert_eq!(moves_to(&st, &job.id, HERE).await.0, 200);
    pause(&st, "one", false).await;
    assert_eq!((running_on(&st, "one"), running_on(&st, "two")), (0, 0), "nor to one with this Mac's name");
    assert_eq!(moves_to(&st, &job.id, "one").await.0, 200);
    assert_eq!(running_on(&st, "one"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_job_that_starts_ends_or_is_cancelled_as_the_user_moves_it_stays_as_it_is() {
    let (st, a, ws, mut busy) = full().await;
    joins(&st, "tower", "linux").await;
    let gone = (409, "It no longer waits, so it stays as it is.".to_string());
    assert_eq!(moves_to(&st, &busy.id, "tower").await, gone, "it runs");
    for _ in 0..20 {
        let mut job = Fake::asks(&st, &a, with_folder(&ws, json!({}))).await;
        // This Mac gets room at the same moment.
        let (moved, ()) = tokio::join!(moves_to(&st, &job.id, "tower"), busy.ends(&st, &a, 0));
        let mut starts = vec![];
        while starts.is_empty() {
            starts.extend(job.told().await.into_iter().filter(|l| l["start"].is_string()));
        }
        let there = starts[0]["there"] == true;
        assert_eq!((starts.len(), st.heavy.queue().live.len()), (1, 1));
        assert_eq!(moved, if there { (200, String::new()) } else { gone.clone() });
        // This Mac is full again for the next one.
        busy = if there { Fake::ask(&st, &a, "busy").await } else { job };
    }
    let job = Fake::asks(&st, &a, with_folder(&ws, json!({}))).await;
    assert_eq!(st.http.post(url(&st, &format!("/api/heavy-jobs/{}/cancel", job.id))).json(&json!({})).send().await.unwrap().status(), 200);
    assert_eq!(moves_to(&st, &job.id, "tower").await, gone, "it was cancelled");
}

#[path = "rent_tests.rs"]
mod on_a_rented_computer;

/// A heavy job of `a`'s that fills Attic, and one that waits for it.
async fn filled(st: &AppState, a: &Agent, mac: &Attic) -> [Child; 2] {
    let runs = heavy(st, a, &["--mac", "Attic", "sleep", "45"]);
    until("Attic to be full", 30, || running_on(st, &mac.id) == 1).await;
    let waits = heavy(st, a, &["--mac", "Attic", "sleep", "44"]);
    until("the next to wait", 30, || st.heavy.queue().live.len() == 2).await;
    [runs, waits]
}

/// The heavy jobs of [`filled`] are as they were.
async fn still_filled(st: &AppState, jobs: [Child; 2]) {
    let v = list(st).await;
    assert_eq!((commands(&v["running"]), commands(&v["waiting"]), &v["helpers"][0]["running"]), (vec!["sleep 45"], vec!["sleep 44"], &json!(1)));
    for mut c in jobs {
        c.kill().unwrap();
        c.wait().unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quick_command_starts_at_once_on_a_full_mac_one_at_a_time_and_takes_no_place() {
    let (st, a, _) = setup().await;
    let mac = attic(&st, "Attic").await;
    let jobs = filled(&st, &a, &mac).await;

    let mut one = heavy(&st, &a, &["--quick", "--mac", "attic", "sh", "-c", "echo $$ > pid; while [ ! -f go ]; do sleep 0.05; done; pwd -P; exit 3"]);
    let said = listen(&mut one);
    pids(mac.copy(&a).join("pid"), 1).await;
    let mut two = heavy(&st, &a, &["--mac", "Attic", "--quick", "echo", "two"]);
    let next = listen(&mut two);
    until("the second to wait its turn", 30, || next.lock().unwrap().contains('\n')).await;
    let second = st.heavy.queue().live.last().unwrap().job.id.clone();
    assert_eq!(st.http.post(url(&st, &format!("/api/heavy-jobs/{second}/move"))).json(&json!({ "to": HERE })).send().await.unwrap().status(), 409, "it isn't the user's to move");
    assert_eq!(next.lock().unwrap().as_str(), "Another quick command runs on Attic now. This one waits its turn.\n");
    let v = list(&st).await;
    assert_eq!((v["running"].as_array().unwrap().len(), &v["running"][0]["quick"], &v["running"][1]["quick"]), (2, &json!(false), &json!(true)));
    assert_eq!((commands(&v["waiting"]), &v["helpers"][0]["running"], running_on(&st, &mac.id), for_rented(&st, false).len()), (vec!["sleep 44"], &json!(1), 1, 0));

    std::fs::write(mac.copy(&a).join("go"), "").unwrap();
    let (one, two) = (ends(one).await, ends(two).await);
    let there = std::fs::canonicalize(mac.copy(&a)).unwrap();
    assert_eq!((one.status.code(), String::from_utf8_lossy(&one.stdout).trim()), (Some(3), there.to_str().unwrap()));
    assert_eq!((two.status.code(), two.stdout.as_slice()), (Some(0), &b"two\n"[..]));
    until("its last line", 30, || said.lock().unwrap().starts_with("Ran on Attic in ")).await;
    let ended = list(&st).await["finished"].clone();
    assert!(ended[0]["quick"] == true && ended[1]["quick"] == true && ended[1]["exit_code"] == 3, "{ended}");
    still_filled(&st, jobs).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quick_command_over_its_limit_is_stopped_with_all_it_started_also_while_loft_can_t_be_reached() {
    let (st, a, _) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    let jobs = filled(&st, &a, &mac).await;
    let family = format!("{FAMILY} wait");
    let (code, _, err) = ran(&st, &a, &["--quick", "--mac", "Attic", "sh", "-c", &family]).await;
    let started = pids(mac.copy(&a).join("pids"), 4).await;
    assert!(started.iter().all(|p| !alive(*p)), "gone before its agent hears");
    let why = format!("a quick command is stopped after {} seconds. Run it as a heavy job instead, without --quick", LIMIT.as_secs());
    assert!(code == 1 && err.starts_with("Failed on Attic after ") && err.ends_with(&format!(": {why}.\n")), "{err}");
    let job = list(&st).await["finished"][0].clone();
    assert_eq!((&job["state"], &job["exit_code"], &job["why"], &job["quick"]), (&json!("finished"), &json!(1), &json!(why), &json!(true)));
    still_filled(&st, jobs).await;

    // Its computer drops off: its agent hears at once, and it is stopped there all the same.
    std::fs::remove_file(mac.copy(&a).join("pids")).unwrap();
    let c = heavy(&st, &a, &["--quick", "--mac", "Attic", "sh", "-c", &family]);
    let started = pids(mac.copy(&a).join("pids"), 4).await;
    wire.cut();
    crate::helpers::tests::later(&st, GONE);
    let out = ends(c).await;
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.code() == Some(1) && err.contains(": Attic lost its connection to Loft, so how this command ended isn't known. It is stopped there after "), "{err}");
    assert_eq!(under_way(&st), 0);
    until("it to be stopped there", 30, || started.iter().all(|p| !alive(*p))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quick_command_that_ended_in_time_isn_t_stopped_for_its_last_output_reaching_loft_late() {
    let (st, a, _) = setup().await;
    let wire = Wire::new(&st).await;
    let mac = attic_by(&st, "Attic", &wire.url()).await;
    let c = heavy(&st, &a, &["--quick", "--mac", "Attic", "sh", "-c", "echo $$ > pid; while [ ! -f go ]; do sleep 0.05; done; echo done; exit 3"]);
    let pid = pids(mac.copy(&a).join("pid"), 1).await[0];
    wire.cut();
    std::fs::write(mac.copy(&a).join("go"), "").unwrap();
    tokio::time::sleep(LIMIT + Duration::from_secs(1)).await;
    wire.restore(&st);
    let out = ends(c).await;
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.code() == Some(3) && out.stdout == b"done\n" && !err.contains("is stopped after"), "{err}");
    assert!(!alive(pid));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quick_command_is_cancelled_with_all_it_started_and_the_next_one_starts() {
    let (st, a, _) = setup().await;
    let mac = attic(&st, "Attic").await;
    let c = heavy(&st, &a, &["--quick", "--mac", "Attic", "sh", "-c", &format!("{FAMILY} wait")]);
    let started = pids(mac.copy(&a).join("pids"), 4).await;
    let id = list(&st).await["running"][0]["id"].as_str().unwrap().to_string();
    let next = heavy(&st, &a, &["--quick", "--mac", "Attic", "echo", "next"]);
    until("the next to wait", 30, || st.heavy.queue().live.len() == 2).await;
    assert_eq!(st.http.post(url(&st, &format!("/api/heavy-jobs/{id}/cancel"))).json(&json!({})).send().await.unwrap().status(), 200);
    assert!(started.iter().all(|p| !alive(*p)));
    let out = ends(c).await;
    assert!(out.status.code() == Some(143) && String::from_utf8_lossy(&out.stderr).contains("the user cancelled it"), "{out:?}");
    assert_eq!(ends(next).await.stdout, b"next\n");
    let ended = list(&st).await["finished"].clone();
    assert!(ended[1]["state"] == "cancelled" && ended[1]["quick"] == true, "{ended}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quick_command_keeps_the_agent_s_rules_and_a_wrong_use_or_a_mac_not_ready_ends_it_at_once() {
    let (st, a, _) = setup().await;
    st.db.update_agent(&a.id, |a| a.disallowed_tools = vec!["Bash(touch *)".into()]).unwrap();
    add(&st, "Attic");
    let quick = async |args: &[&str]| {
        let (code, out, err) = ran(&st, &a, &[&["--quick"], args].concat()).await;
        assert!(out.is_empty() && under_way(&st) == 0, "{args:?}: {out}");
        (code, err)
    };
    for (args, says) in [
        (&["--mac", "Attic", "touch", "x"][..], "your permission rules deny it (Bash(touch *))"),
        (&["true"], "--quick needs --mac with the name of the helper computer"),
        (&["--any-computer", "true"], "leave out --folder, --bring and --any-computer, or leave out --quick"),
        (&["--mac", "Attic", "--folder", "game", "true"], "leave out --folder, --bring and --any-computer, or leave out --quick"),
        (&["--mac", "Attic", "--bring", "game/out", "true"], "leave out --folder, --bring and --any-computer, or leave out --quick"),
        (&["--mac", &mac_name(), "true"], "is this Mac: run the command without loft-heavy"),
        (&["--mac", "Cellar", "true"], "there is no computer called Cellar"),
    ] {
        let (code, err) = quick(args).await;
        assert!(code == 126 && err.contains(says), "{args:?}: {code} {err}");
    }
    let there = ["--mac", "Attic", "true"];
    assert_eq!(quick(&there).await, (1, "Not run: Attic isn't connected to Loft now.\n".into()));
    post(&st, "Attic", "/helper/hello", json!({ "version": "older", "jobs": [] }).to_string()).await;
    assert_eq!(quick(&there).await, (1, "Not run: Attic is updating its Loft helper. Try again in a minute.\n".into()));
    post(&st, "Attic", "/helper/hello", hello(json!([]))).await;
    pause(&st, "Attic", true).await;
    assert_eq!(quick(&there).await, (1, "Not run: Attic is paused in Loft.\n".into()));

    // One that waits its turn doesn't wait for a Mac that is paused meanwhile, and the one that runs there ends first.
    pause(&st, "Attic", false).await;
    let mut one = heavy(&st, &a, &there_quick("x"));
    until("the first to run", 30, || st.heavy.queue().live.iter().any(|l| l.job.state == "running")).await;
    let two = heavy(&st, &a, &there_quick("y"));
    until("the second to wait", 30, || st.heavy.queue().live.len() == 2).await;
    pause(&st, "Attic", true).await;
    let out = ends(two).await;
    assert!(out.status.code() == Some(1) && String::from_utf8_lossy(&out.stderr).ends_with("Not run: Attic is paused in Loft.\n"), "{out:?}");
    assert_eq!(under_way(&st), 1);
    one.kill().unwrap();
    one.wait().unwrap();
}

fn there_quick(command: &str) -> [&str; 4] {
    ["--quick", "--mac", "Attic", command]
}
