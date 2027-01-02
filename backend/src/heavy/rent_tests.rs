//! Heavy jobs on a rented computer (helpers/rent.rs), from outside: the real `loft-heavy` and `loft helper`, with a `brev`
//! and an `ssh` of the test's own. A computer is a folder with a home, and its ssh runs what it is given in there.

use super::*;
use crate::helpers::rent::{NAME, Rent, Times, watcher};

/// The test Loft's (docs/test-loft.md), which say what each kind of computer does and what their switches are.
const BREV: &str = include_str!("../../../scripts/test-loft/brev");
const SSH: &str = include_str!("../../../scripts/test-loft/ssh");

struct Provider {
    dir: crate::testdir::TempDir,
}

impl Provider {
    fn new() -> Provider {
        let dir = crate::testdir::TempDir::new("brev");
        tool(&dir.join("bin/brev"), BREV);
        tool(&dir.join("bin/ssh"), SSH);
        std::fs::create_dir_all(dir.join("brev/there")).unwrap();
        Provider { dir }
    }

    /// A Loft that rents from it, one group's agent, and its workspace. This Mac runs 1 job, which it has.
    async fn loft(&self, times: Times) -> (AppState, Agent, PathBuf, Child) {
        let mut st = crate::tasks::tests::state();
        st.rent = self.rent(times);
        crate::helpers::tests::gives(&st, &loft_exe().unwrap());
        let (st, a, ws) = setup_with(st).await;
        tokio::spawn(watcher(st.clone()));
        assert_eq!(set_at_once(&st, json!(1)).await, 200);
        let full = heavy(&st, &a, &["sleep", "45"]);
        until("this Mac to be full", 30, || st.heavy.queue().running(None).count() == 1).await;
        (st, a, ws, full)
    }

    fn rent(&self, times: Times) -> std::sync::Arc<Rent> {
        let mut rent = Rent::default();
        (rent.brev, rent.ssh, rent.times) = (Some(self.dir.join("bin/brev")), Some(self.dir.join("bin/ssh")), times);
        std::sync::Arc::new(rent)
    }

    fn at(&self, file: &str) -> PathBuf {
        self.dir.join("brev").join(file)
    }

    fn calls(&self, what: &str) -> Vec<String> {
        text(self.at("calls")).lines().filter(|l| l.starts_with(what)).map(String::from).collect()
    }

    /// The kinds it was asked for, in order.
    fn asked(&self) -> Vec<String> {
        self.calls("create").iter().map(|l| l.split(' ').nth(3).unwrap().to_string()).collect()
    }

    /// The computers of Loft's there are.
    fn there(&self) -> Vec<String> {
        let all = std::fs::read_dir(self.at("there")).unwrap();
        all.map(|f| f.unwrap().file_name().into_string().unwrap()).filter(|n| n.starts_with(NAME)).collect()
    }

    fn set(&self, file: &str, on: bool) {
        if on { std::fs::write(self.at(file), "").unwrap() } else { std::fs::remove_file(self.at(file)).unwrap() }
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        let _ = command("pkill").arg("-f").arg(self.at("homes")).status();
    }
}

fn times() -> Times {
    let ms = Duration::from_millis;
    Times { tick: ms(50), start: ms(30_000), idle: ms(1500), most: ms(3_600_000), sure: ms(300), stuck: ms(1000) }
}

/// Turns renting on, with `more` over what the tests choose: 2 jobs, $5 an hour and $100 a month.
async fn turn(st: &AppState, more: Value) -> u16 {
    let mut rent = json!({ "on": true, "kinds": ["small"], "price": 5, "month": 100, "jobs": 2, "minutes": 15 });
    rent.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    st.http.put(url(st, "/api/settings")).json(&json!({ "rent": rent })).send().await.unwrap().status().as_u16()
}

async fn view(st: &AppState) -> Value {
    list(st).await["rent"].clone()
}

async fn items(st: &AppState) -> Vec<Value> {
    let all: Value = st.http.get(url(st, "/api/needs-you")).send().await.unwrap().json().await.unwrap();
    all["items"].as_array().unwrap().iter().filter(|i| i["type"] == crate::helpers::rent::ITEM).cloned().collect()
}

async fn gone(st: &AppState) {
    for _ in 0..600 {
        if view(st).await["computers"].as_array().unwrap().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("still there: {}", view(st).await);
}

fn end(mut c: Child) {
    c.kill().unwrap();
    c.wait().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pile_of_jobs_runs_on_one_rented_computer_which_is_then_deleted() {
    let p = Provider::new();
    // Not Loft's: it stays.
    std::fs::write(p.at("there/mine"), "RUNNING").unwrap();
    let (st, a, ws, full) = p.loft(times()).await;
    let job = |out: &str| ["--any-computer", "--folder", "game", "--bring", out, "sh", "-c"].map(String::from).into_iter().chain([format!("cat game/scene > {out}; pwd -P")]).collect::<Vec<_>>();
    let start = |args: Vec<String>| heavy(&st, &a, &args.iter().map(String::as_str).collect::<Vec<_>>());
    let off = start(job("game/one"));
    until("it to wait", 30, || for_rented(&st, false).len() == 1).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(p.calls("").is_empty(), "off, Loft doesn't even ask the provider");
    assert_eq!(turn(&st, json!({})).await, 200);
    // One that may run only on a Mac doesn't count, and never goes there.
    let mac_only = heavy(&st, &a, &["--folder", "game", "true"]);
    until("the second to wait", 30, || st.heavy.queue().waiting().len() == 2).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(p.asked().is_empty(), "2 are to wait for it");

    let two = start(job("game/two"));
    for (c, out) in [(off, "game/one"), (two, "game/two")] {
        let done = ends(c).await;
        let err = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(done.status.success() && err.contains(&format!("Ran on {NAME}")), "{err}");
        assert!(String::from_utf8_lossy(&done.stdout).contains("/homes/loft-rent-"));
        assert_eq!(text(ws.join(out)), "a scene");
    }
    let [name] = p.there().try_into().unwrap();
    let v = view(&st).await;
    let c = &v["computers"][0];
    assert_eq!((&c["name"], &c["kind"], &c["price"], &c["state"], &c["stuck"]), (&json!(name), &json!("small"), &json!(2.5), &json!("running"), &Value::Null));
    assert!(c["created_at"].is_string(), "{v}");
    assert_eq!(list(&st).await["helpers"], json!([]), "it isn't one of the user's");

    // What it was given: Loft's own files, and the user's ssh agent stays here.
    let home = p.at("homes").join(&name);
    let key = text(home.join(".local/share/loft-helper/key")).trim().to_string();
    assert_eq!(key.len(), 64);
    let (calls, ssh) = (text(p.at("calls")), text(p.at("ssh-calls")));
    assert!(!calls.contains(&key) && !ssh.contains(&key), "never among a program's arguments");
    // The provider puts it there. Over ssh, which may reach another, goes only the program.
    assert!(calls.lines().any(|l| l.starts_with("create") && l.contains("--startup-script @")), "{calls}");
    assert_eq!(text(p.at("script-mode")).trim(), "-rw-------");
    assert!(!st.cfg.storage_dir.with_file_name(format!("{name}.sh")).exists(), "kept no longer than needed");
    assert!(std::fs::read(home.join(".local/share/loft-helper/loft")).unwrap() == std::fs::read(loft_exe().unwrap()).unwrap());
    for never in ["ForwardAgent=no", "ForwardX11=no", "AddKeysToAgent=no", "ControlMaster=no", "RemoteCommand=none"] {
        assert!(ssh.lines().filter(|l| l.contains(NAME)).all(|l| l.contains(never)), "{never}");
    }

    gone(&st).await;
    assert_eq!((p.asked(), p.there().len(), p.at("there/mine").exists()), (vec!["small".to_string()], 0, true));
    assert_eq!(st.http.post(url(&st, "/helper/hello")).bearer_auth(&key).json(&json!({ "version": "x" })).send().await.unwrap().status(), 410, "its key stopped working");
    // Its cost counts whole seconds: more than one passed only now, however fast the jobs were.
    assert!(view(&st).await["spent"].as_f64().unwrap() > 0.0, "it still counts this month");
    assert_eq!(list(&st).await["waiting"].as_array().unwrap().len(), 1);
    end(mac_only);
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_reaches_only_what_a_helper_calls_with_its_own_key() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(Times { idle: Duration::from_secs(60), ..times() }).await;
    assert_eq!(turn(&st, json!({ "jobs": 5 })).await, 200);
    let one = heavy(&st, &a, &["--any-computer", "true"]);
    until("it to wait", 30, || for_rented(&st, false).len() == 1).await;
    let since = |min: i64| st.heavy.queue().live.iter_mut().filter(|l| l.job.any).for_each(|l| l.job.asked_at = (chrono::Utc::now() - chrono::Duration::minutes(min)).to_rfc3339());
    since(14);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(p.asked().is_empty());
    since(15);
    assert!(ends(one).await.status.success(), "alone, it is rented for after 15 minutes");
    let base = format!("http://127.0.0.1:{}", text(p.at(&format!("port-{}", p.there()[0]))).trim());
    let key = text(p.at("homes").join(&p.there()[0]).join(".local/share/loft-helper/key")).trim().to_string();
    let call = async |method: &str, path: &str, key: &str| {
        let r = st.http.request(method.parse().unwrap(), format!("{base}{path}")).bearer_auth(key).header("content-type", "application/json").body(r#"{"version":"x"}"#).send().await.unwrap();
        r.status().as_u16()
    };
    assert_eq!((call("POST", "/helper/hello", &key).await, call("POST", "/helper/hello", "").await, call("POST", "/helper/hello", "wrong").await), (200, 401, 401));
    assert_eq!((call("GET", "/helper/program", "").await, call("GET", "/helper/jobs/x", "").await, call("GET", "/helper/jobs/x", &key).await), (401, 401, 404));
    // Every other route Loft has, with its key.
    let all: Vec<&str> = include_str!("../main.rs").split(".route(\"").skip(1).map(|r| r.split('"').next().unwrap()).collect();
    assert!(all.len() > 100 && all.contains(&"/settings"), "{}", all.len());
    let paths = all.iter().flat_map(|r| [r.to_string(), format!("/api{r}")]).chain(["/", "/helper/install", "/helper/windows", "/helper/ask", "/helper/settings", "/helper/../api/settings"].map(String::from));
    for path in paths {
        for method in ["GET", "POST", "PUT", "DELETE"] {
            assert_eq!(call(method, &path.replace(['{', '}'], ""), &key).await, 404, "{method} {path}");
        }
    }
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kind_that_isn_t_offered_is_refused_or_doesn_t_start_is_followed_by_the_next() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(Times { start: Duration::from_secs(8), ..times() }).await;
    assert_eq!(turn(&st, json!({ "jobs": 1, "kinds": ["unknown", "arm", "dear", "none", "slow", "small", "none-too"] })).await, 200);
    let (code, _, err) = ran(&st, &a, &["--any-computer", "true"]).await;
    assert!(code == 0 && err.contains("Ran on loft-rent-"), "{err}");
    assert_eq!(p.asked(), ["none", "slow", "small"], "in the user's order, and only what is offered at that price");
    gone(&st).await;
    let asked: Vec<String> = p.calls("create").iter().map(|l| l.split(' ').nth(1).unwrap().to_string()).collect();
    assert!(p.there().is_empty() && !p.calls(&format!("delete {}", asked[1])).is_empty(), "the one that hung is deleted");
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_whose_start_up_script_left_no_key_that_works_is_deleted_and_followed_by_the_next() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(Times { start: Duration::from_secs(8), ..times() }).await;
    assert_eq!(turn(&st, json!({ "jobs": 1, "kinds": ["no-key", "wrong-key", "small"] })).await, 200);
    let (code, _, err) = ran(&st, &a, &["--any-computer", "true"]).await;
    assert!(code == 0 && err.contains("Ran on loft-rent-"), "{err}");
    assert_eq!(p.asked(), ["no-key", "wrong-key", "small"]);
    let asked: Vec<String> = p.calls("create").iter().map(|l| l.split(' ').nth(1).unwrap().to_string()).collect();
    let helper = |n: usize| p.at("homes").join(&asked[n]).join(".local/share/loft-helper/loft").exists();
    assert_eq!((helper(0), helper(1)), (false, true), "without a key it isn't even installed");
    gone(&st).await;
    assert!(p.there().is_empty());
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_runs_but_hasn_t_joined_is_deleted_at_once_when_its_only_job_is_cancelled() {
    let p = Provider::new();
    // Longer than `gone` waits.
    let (st, a, _, full) = p.loft(Times { start: Duration::from_secs(120), ..times() }).await;
    assert_eq!(turn(&st, json!({ "jobs": 1, "kinds": ["no-key", "small"] })).await, 200);
    let mut c = heavy(&st, &a, &["--any-computer", "true"]);
    let said = listen(&mut c);
    // It gets its key here once the provider says RUNNING.
    until("Loft to join it", 30, || !st.db.helper_macs().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((p.there().len(), p.calls("delete").len()), (1, 0), "a job still waits for it");
    let id = st.heavy.queue().waiting()[0].clone();
    assert_eq!(st.http.post(url(&st, &format!("/api/heavy-jobs/{id}/cancel"))).json(&json!({})).send().await.unwrap().status(), 200);
    gone(&st).await;
    assert!(p.there().is_empty() && st.db.helper_macs().unwrap().is_empty());
    assert_eq!((p.asked(), &view(&st).await["failed"]), (vec!["no-key".to_string()], &Value::Null), "no other is rented, and nothing failed");
    ends(c).await;
    assert!(!said.lock().unwrap().contains("couldn't rent"), "{}", said.lock().unwrap());
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_joins_and_takes_the_last_waiting_job_is_kept_until_that_ends() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    // For longer than one with no job is kept.
    let (code, out, err) = ran(&st, &a, &["--any-computer", "sh", "-c", "sleep 2; pwd -P"]).await;
    assert!(code == 0 && out.contains(&format!("/homes/{NAME}")) && !err.contains("was deleted"), "{out}{err}");
    assert_eq!((p.asked().len(), p.calls("delete").len()), (1, 0));
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_isn_t_deleted_under_a_quick_command() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    let job = heavy(&st, &a, &["--any-computer", "sh", "-c", "touch started; while [ ! -f go ]; do sleep 0.05; done"]);
    until("the job to start there", 60, || p.there().iter().any(|n| running_on(&st, n) == 1)).await;
    let name = p.there()[0].clone();
    // It runs on after the last job ended, for longer than one with nothing to do is kept.
    let quick = heavy(&st, &a, &["--quick", "--mac", &name, "sh", "-c", "touch go; sleep 3; echo whole"]);
    let (job, quick) = (ends(job).await, ends(quick).await);
    assert!(job.status.success(), "{job:?}");
    assert!(quick.status.success() && quick.stdout == b"whole\n", "{quick:?}");
    gone(&st).await;
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_without_a_graphics_card_runs_a_job_for_every_8_cpus_but_never_two_on_one_folder() {
    let p = Provider::new();
    // The list that has it is enough.
    p.set("no-gpu-list", true);
    let (st, a, ws, full) = p.loft(times()).await;
    std::fs::create_dir_all(ws.join("other")).unwrap();
    std::fs::create_dir_all(ws.join("third")).unwrap();
    for f in ["other/scene", "third/scene"] {
        std::fs::write(ws.join(f), "a scene").unwrap();
    }
    assert_eq!(turn(&st, json!({ "jobs": 4, "kinds": ["small", "cpu-16"] })).await, 200);
    let mut jobs = vec![];
    for folder in ["game", "game", "other", "third"] {
        jobs.push(heavy(&st, &a, &["--any-computer", "--folder", folder, "sh", "-c", "sleep 4"]));
        until("it to wait", 30, || for_rented(&st, false).len() == jobs.len()).await;
    }
    let there = || st.heavy.queue().live.iter().filter(|l| l.job.helper.is_some()).map(|l| l.want.folder.clone()).collect::<Vec<_>>();
    until("two to run there", 60, || there().len() == 2).await;
    let most = std::sync::atomic::AtomicUsize::new(2);
    until("all to have run", 90, || {
        let now = there();
        most.fetch_max(now.len(), std::sync::atomic::Ordering::Relaxed);
        assert!(now.len() < 2 || now[0] != now[1], "two on one folder: {now:?}");
        now.is_empty() && for_rented(&st, false).is_empty()
    })
    .await;
    assert_eq!(most.into_inner(), 2, "16 CPUs");
    for c in jobs {
        let done = ends(c).await;
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }
    assert_eq!(p.asked(), ["cpu-16"]);
    // Each has times of its own: its command's alone, however many ran beside it.
    let ended = st.db.ended_heavy_jobs(9).unwrap();
    assert_eq!(ended.len(), 4);
    for j in ended.iter().map(|j| serde_json::from_str::<Job>(j).unwrap()) {
        let at = |t: &Option<String>| chrono::DateTime::parse_from_rfc3339(t.as_ref().unwrap()).unwrap();
        assert!(at(&Some(j.asked_at.clone())) < at(&j.started_at) && at(&j.started_at) <= at(&j.ran_at), "{j:?}");
        assert!(at(&j.ended_at) - at(&j.ran_at) >= chrono::Duration::seconds(2), "about its 4 seconds: {j:?}");
    }
    gone(&st).await;
    assert!(p.there().is_empty());
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_of_a_git_repository_comes_back_from_it() {
    let p = Provider::new();
    let (st, a, ws, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    // Also a folder that is one itself, as a bare one is.
    for (git, make) in [(".git", "mkdir .git; echo x > .git/config"), (".GIT", "mkdir .GIT; echo x > .GIT/config"), ("HEAD", "mkdir objects refs; echo x > HEAD"), ("head", "mkdir objects refs; echo x > head")] {
        let make = format!("mkdir -p game/out && cd game/out && {{ {make}; echo y > film; }}");
        let (code, _, err) = ran(&st, &a, &["--any-computer", "--folder", "game", "--bring", "game/out", "sh", "-c", &make]).await;
        assert!(code == 1 && err.contains(&format!("Nothing was brought back: game/out/{git}")) && err.contains("Loft takes nothing in a .git or named HEAD from a rented computer"), "{err}");
        assert!(!ws.join("game/out").exists());
    }
    let (code, _, err) = ran(&st, &a, &["--any-computer", "--folder", "game", "--bring", "game/out", "sh", "-c", "mkdir -p game/out && echo x > game/out/.gitignore"]).await;
    assert_eq!((code, text(ws.join("game/out/.gitignore"))), (0, "x\n".into()), "{err}");
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn when_none_can_be_rented_a_job_goes_back_to_the_queue_or_ends_and_says_why() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "kinds": ["dear", "none", "none-too"] })).await, 200);
    let mut back = heavy(&st, &a, &["--any-computer", "echo", "here"]);
    let said = listen(&mut back);
    until("it to wait", 30, || for_rented(&st, false).len() == 1).await;
    // Without renting it would end at once: no computer has the program.
    let (code, _, err) = ran(&st, &a, &["--any-computer", "no-such-renderer"]).await;
    let why = "Loft couldn't rent a computer for this job: dear costs $9.00 an hour now, over your highest price; none: Brev's tool said: no capacity for none; none-too: Brev's tool said: no capacity for none-too.\n";
    assert_eq!(code, 1);
    assert!(err.starts_with("No computer connected to Loft has all this heavy job needs. It waits for one that Loft rents: place 2 of 2") && err.contains(why), "{err}");
    assert!(err.ends_with(&format!("Not run: {} has no no-such-renderer, and there is no other computer left to try.\n", mac_name())), "{err}");
    until("the other to hear of it", 30, || said.lock().unwrap().contains(why)).await;
    until("the page to say so", 30, || p.there().is_empty()).await;
    assert!(view(&st).await["failed"].as_str().unwrap().contains("no capacity for none-too"));
    end(full);
    assert_eq!(ends(back).await.stdout, b"here\n");
    assert_eq!(p.asked().len(), 2, "no other is rented for them");
    gone(&st).await;
    assert_eq!(view(&st).await["spent"], 0.0, "one that never was costs nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_can_t_be_deleted_is_in_needs_you_until_it_is_gone_and_no_other_is_rented() {
    let p = Provider::new();
    p.set("keeps", true);
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    ran(&st, &a, &["--any-computer", "true"]).await;
    let name = p.there()[0].clone();
    for _ in 0..200 {
        if !items(&st).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let item = items(&st).await[0].clone();
    assert_eq!((&item["title"], &item["text"]), (&json!(format!("{name} may still cost money")), &json!(format!("Brev's tool said: {name} can't be deleted yet"))));
    assert!(item["reason"].as_str().unwrap().starts_with("Loft can't delete this rented computer, and goes on trying."));
    assert_eq!(view(&st).await["computers"][0]["stuck"], format!("Brev's tool said: {name} can't be deleted yet"));
    // Loft's own words aren't the tool's.
    p.set("logged-out", true);
    let own = "Brev's tool is logged out. Run brev login in this Mac's Terminal";
    for _ in 0..200 {
        if items(&st).await[0]["text"] == own {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!((&items(&st).await[0]["text"], &view(&st).await["computers"][0]["stuck"]), (&json!(own), &json!(own)));
    p.set("logged-out", false);
    let (_, _, err) = ran(&st, &a, &["--any-computer", "no-such-renderer"]).await;
    assert!(err.contains(&format!("{name}, rented before, couldn't be deleted yet.")), "{err}");
    assert_eq!(p.asked().len(), 1);
    // The provider that can't be read isn't one that has it no more.
    p.set("down", true);
    p.set("keeps", false);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!((items(&st).await.len(), p.there().len()), (1, 1));
    p.set("down", false);
    gone(&st).await;
    assert_eq!((items(&st).await.len(), p.there().len()), (0, 0));
    end(full);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_loft_that_starts_deletes_what_the_one_before_it_left_in_any_state() {
    let p = Provider::new();
    std::fs::write(p.at("there/mine"), "RUNNING").unwrap();
    let mut st = crate::tasks::tests::state();
    st.rent = p.rent(times());
    let (st, _, _) = setup_with(st).await;
    // Stopped while it asked for one, which came after all, while it had jobs, and while it deleted one.
    for (n, (state, status)) in [("starting", "STARTING"), ("running", "RUNNING"), ("deleting", "RUNNING")].into_iter().enumerate() {
        let name = format!("{NAME}{n}");
        std::fs::write(p.at("there").join(&name), status).unwrap();
        st.db.save_rental(&crate::db::Rental { name: name.clone(), org: "films".into(), kind: "small".into(), price: 2.5, created_at: now(), state: state.into(), seen: n > 0, gone_at: None }).unwrap();
        st.db.save_helper_mac(&name, &name, "linux", &crate::helpers::sha256(name.as_bytes()), &now()).unwrap();
    }
    p.set("down", true);
    // Also when renting is off by now.
    tokio::spawn(watcher(st.clone()));
    until("it to ask", 30, || p.calls("ls --json").len() > 3).await;
    assert_eq!((p.there().len(), view(&st).await["computers"].as_array().unwrap().len()), (3, 3));
    assert!(st.db.helper_macs().unwrap().is_empty(), "their keys are dead already");
    p.set("down", false);
    gone(&st).await;
    assert_eq!((p.there().len(), p.at("there/mine").exists(), p.calls("delete").len() >= 3), (0, true, true));
}

#[tokio::test(flavor = "multi_thread")]
async fn it_is_deleted_at_the_month_s_limit_and_its_job_goes_back_to_the_queue() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    let mut c = heavy(&st, &a, &["--any-computer", "sh", "-c", "case $PWD in */homes/*) sleep 45;; esac; echo again"]);
    let said = listen(&mut c);
    until("it to run there", 60, || st.heavy.queue().live.iter().any(|l| l.job.helper.is_some())).await;
    // As if another had cost that much this month.
    let past = (chrono::Utc::now() - chrono::Duration::seconds(5)).to_rfc3339();
    st.db.save_rental(&crate::db::Rental { name: "loft-rent-old".into(), org: "films".into(), kind: "small".into(), price: 80_000.0, created_at: past, state: "gone".into(), seen: true, gone_at: Some(now()) }).unwrap();
    until("it to go back", 30, || said.lock().unwrap().contains("was deleted: this month's limit was reached. The job starts again from the beginning on another computer.\n")).await;
    gone(&st).await;
    assert!(p.there().is_empty());
    // None is rented for less than an hour.
    let (_, _, err) = ran(&st, &a, &["--any-computer", "no-such-renderer"]).await;
    assert!(err.contains("less than an hour of small is left of this month's limit"), "{err}");
    assert_eq!(p.asked().len(), 1);
    end(full);
    assert_eq!(ends(c).await.stdout, b"again\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_is_deleted_when_its_time_is_up_and_when_the_user_turns_renting_off() {
    let sleeps = ["--any-computer", "sh", "-c", "case $PWD in */homes/*) sleep 45;; esac"];
    for (most, why) in [(12, "its time was up (8 hours)"), (3600, "renting was turned off")] {
        let p = Provider::new();
        let (st, a, _, full) = p.loft(Times { most: Duration::from_secs(most), ..times() }).await;
        assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
        let mut c = heavy(&st, &a, &sleeps);
        let said = listen(&mut c);
        until("it to run there", 60, || st.heavy.queue().live.iter().any(|l| l.job.helper.is_some())).await;
        if most == 3600 {
            assert_eq!(turn(&st, json!({ "on": false })).await, 200);
        }
        until(why, 30, || said.lock().unwrap().contains(why)).await;
        gone(&st).await;
        assert!(p.there().is_empty());
        end(full);
        assert!(ends(c).await.status.success());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_whose_watch_crashed_is_deleted_and_no_other_is_rented_until_it_is_gone() {
    let p = Provider::new();
    p.set("keeps", true);
    // Longer than the test: once one is stuck, no other is rented anyway.
    let (st, a, _, full) = p.loft(Times { stuck: Duration::from_secs(600), ..times() }).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    let mut c = heavy(&st, &a, &["--any-computer", "sh", "-c", "case $PWD in */homes/*) sleep 45;; esac"]);
    let said = listen(&mut c);
    until("it to run there", 60, || st.heavy.queue().live.iter().any(|l| l.job.helper.is_some())).await;
    assert_eq!(turn(&st, json!({ "jobs": 1, "kinds": ["small", "loft-test-panic"] })).await, 200);
    until("its job to go back", 10, || said.lock().unwrap().contains("was deleted: Loft had a problem with it.")).await;
    until("Loft to delete it", 10, || !p.calls("delete").is_empty()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);

    let next = heavy(&st, &a, &["--any-computer", "pwd", "-P"]);
    until("the next to wait too", 30, || st.heavy.queue().waiting().len() == 2).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!((p.asked().len(), p.there().len()), (1, 1), "no other beside it");
    // Renting turned off doesn't keep it.
    assert_eq!(turn(&st, json!({ "on": false })).await, 200);
    p.set("keeps", false);
    gone(&st).await;
    assert!(p.there().is_empty());
    assert_eq!(turn(&st, json!({ "jobs": 1 })).await, 200);
    assert!(String::from_utf8_lossy(&ends(next).await.stdout).contains(&format!("/homes/{NAME}")), "once it is gone, another is");
    end(full);
    end(c);
}

/// How many jobs run on each rented computer, the one rented first first.
async fn there(st: &AppState) -> Vec<(String, usize)> {
    let v = view(st).await;
    v["computers"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).map(|n| (n.clone(), running_on(st, &n))).collect()
}

/// Waits until the rented computers run `jobs`, in the order they were rented.
async fn run(st: &AppState, jobs: &[usize]) -> Vec<String> {
    for _ in 0..600 {
        let now = there(st).await;
        if now.iter().map(|c| c.1).collect::<Vec<_>>() == jobs {
            return now.into_iter().map(|c| c.0).collect();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not {jobs:?}: {}", view(st).await);
}

const SLEEPS: [&str; 3] = ["--any-computer", "sleep", "60"];

#[tokio::test(flavor = "multi_thread")]
async fn a_second_is_rented_once_the_first_is_full_and_enough_jobs_wait_and_each_goes_by_itself() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 3, "computers": 2, "kinds": ["cpu-16"] })).await, 200);
    let jobs = |n: usize| (0..n).map(|_| heavy(&st, &a, &SLEEPS)).collect::<Vec<_>>();
    let mut all = jobs(4);
    // It takes 2, and the 2 that wait are too few.
    let [first] = run(&st, &[2]).await.try_into().unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(p.asked().len(), 1, "the pile never rents two where one is enough");
    all.extend(jobs(1));
    let [_, second] = run(&st, &[2, 2]).await.try_into().unwrap();
    // Never more than the number chosen, and lowering it cuts none.
    all.extend(jobs(3));
    until("4 to wait", 30, || for_rented(&st, false).len() == 4).await;
    assert_eq!(turn(&st, json!({ "jobs": 3, "computers": 1, "kinds": ["cpu-16"] })).await, 200);
    tokio::time::sleep(Duration::from_millis(2000)).await;
    assert_eq!((there(&st).await, p.asked().len()), (vec![(first.clone(), 2), (second.clone(), 2)], 2));

    // The first has nothing to do any more: it goes, and the jobs on the second go on.
    let ids = |on: Option<&str>| st.heavy.queue().live.iter().filter(|l| l.job.any && l.job.helper.as_deref() == on).map(|l| l.job.id.clone()).collect::<Vec<_>>();
    let stay = ids(Some(&second));
    for id in ids(None).into_iter().chain(ids(Some(&first))) {
        cancel(&st, &id, "enough");
    }
    assert_eq!(run(&st, &[2]).await, [second.clone()]);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((ids(Some(&second)), p.there()), (stay, vec![second]));
    // Turned off, all go.
    assert_eq!(turn(&st, json!({ "on": false })).await, 200);
    gone(&st).await;
    assert!(p.there().is_empty());
    end(full);
    all.into_iter().for_each(end);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_second_is_rented_for_jobs_in_one_folder_while_the_first_has_a_free_place() {
    let p = Provider::new();
    let (st, a, ws, full) = p.loft(times()).await;
    std::fs::create_dir_all(ws.join("game")).unwrap();
    assert_eq!(turn(&st, json!({ "jobs": 1, "computers": 2, "kinds": ["cpu-16"] })).await, 200);
    let mut all: Vec<Child> = (0..3).map(|_| heavy(&st, &a, &["--any-computer", "--folder", "game", "sleep", "60"])).collect();
    // It has 2 places, but runs one job of the folder at a time.
    run(&st, &[1]).await;
    until("2 to wait", 30, || for_rented(&st, false).len() == 2).await;
    tokio::time::sleep(Duration::from_millis(2000)).await;
    assert_eq!((there(&st).await.len(), p.asked().len()), (1, 1));
    // A job without a folder takes the other place: now it is full, and the jobs that wait get a second.
    all.push(heavy(&st, &a, &SLEEPS));
    run(&st, &[2, 1]).await;
    end(full);
    all.into_iter().for_each(end);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_hour_of_each_must_be_left_of_the_month_to_rent_one_more_and_all_go_at_its_limit() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    // Two cost $5 an hour, three $7.50.
    assert_eq!(turn(&st, json!({ "jobs": 1, "computers": 3, "month": 7 })).await, 200);
    let all: Vec<Child> = (0..3).map(|_| heavy(&st, &a, &SLEEPS)).collect();
    run(&st, &[1, 1]).await;
    let why = "less than an hour of small and of those already rented is left of this month's limit";
    for _ in 0..200 {
        if view(&st).await["failed"] == why {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!((&view(&st).await["failed"], p.asked().len(), for_rented(&st, false).len()), (&json!(why), 2, 1));
    let past = (chrono::Utc::now() - chrono::Duration::seconds(5)).to_rfc3339();
    st.db.save_rental(&crate::db::Rental { name: "loft-rent-old".into(), org: "films".into(), kind: "small".into(), price: 80_000.0, created_at: past, state: "gone".into(), seen: true, gone_at: Some(now()) }).unwrap();
    gone(&st).await;
    assert_eq!((p.there().len(), p.asked().len()), (0, 2));
    end(full);
    all.into_iter().for_each(end);
}

const WANTS: [&str; 4] = ["--any-computer", "--gpu", "sleep", "60"];

/// Whether each job on rented computer `name` wants a card.
fn wants_on(st: &AppState, name: &str) -> Vec<bool> {
    st.heavy.queue().running(Some(name)).map(|l| l.job.gpu).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_that_want_a_card_and_the_others_each_get_kinds_of_their_own() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 2, "computers": 2, "kinds": ["small", "cpu-8"] })).await, 200);
    // One of each: neither sort has 2.
    let mut all = vec![heavy(&st, &a, &SLEEPS), heavy(&st, &a, &WANTS)];
    until("both to wait", 30, || (for_rented(&st, false).len(), for_rented(&st, true).len()) == (1, 1)).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(p.asked().is_empty());
    all.push(heavy(&st, &a, &WANTS));
    let [card] = run(&st, &[1]).await.try_into().unwrap();
    assert_eq!((p.asked(), wants_on(&st, &card)), (vec!["small".to_string()], vec![true]));
    all.push(heavy(&st, &a, &SLEEPS));
    run(&st, &[1, 1]).await;
    assert_eq!(p.asked(), ["small", "cpu-8"]);
    // With no job left that wants a card, its computer goes, though one that wants none waits.
    let wants: Vec<String> = st.heavy.queue().live.iter().filter(|l| l.job.gpu).map(|l| l.job.id.clone()).collect();
    for id in &wants {
        cancel(&st, id, "enough");
    }
    let [cpu] = run(&st, &[1]).await.try_into().unwrap();
    assert_eq!((cpu != card, wants_on(&st, &cpu), for_rented(&st, false).len()), (true, vec![false], 1));
    end(full);
    all.into_iter().for_each(end);
}

#[tokio::test(flavor = "multi_thread")]
async fn jobs_that_run_without_the_card_they_want_have_one_rented_once_and_stay_where_they_are() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    let tower = tower(&st).await;
    st.db.set_helper_mac_at_once(&tower.id, 4).unwrap();
    assert_eq!(turn(&st, json!({ "jobs": 2, "computers": 3, "kinds": ["cpu-8", "small"] })).await, 200);
    let mut all = vec![heavy(&st, &a, &WANTS), heavy(&st, &a, &SLEEPS)];
    until("both to run", 30, || running_on(&st, &tower.id) == 2).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(p.asked().is_empty(), "one is too few");
    all.push(heavy(&st, &a, &WANTS));
    let card = || crate::helpers::ready(&st).into_iter().find(|m| m.rented()).map(|m| m.id);
    until("one with a card to be there", 60, || card().is_some()).await;
    let card = card().unwrap();
    assert_eq!((p.asked(), running_on(&st, &tower.id)), (vec!["small".to_string()], 3));
    // The next goes there, though tower has room too.
    let next = heavy(&st, &a, &WANTS);
    run(&st, &[1]).await;
    assert_eq!(wants_on(&st, &card), [true]);
    end(next);
    gone(&st).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!((p.asked().len(), running_on(&st, &tower.id)), (1, 3), "those that still run have no other rented");
    // One that has run without for long enough is enough.
    all.push(heavy(&st, &a, &WANTS));
    until("it to run", 30, || running_on(&st, &tower.id) == 4).await;
    st.heavy.queue().live.iter_mut().filter(|l| l.card).for_each(|l| l.job.asked_at = (chrono::Utc::now() - chrono::Duration::minutes(16)).to_rfc3339());
    until("one more to be asked for", 30, || p.asked() == ["small", "small"]).await;
    end(full);
    all.into_iter().for_each(end);
}

#[tokio::test(flavor = "multi_thread")]
async fn when_none_with_a_card_can_be_rented_a_job_that_wants_one_runs_without() {
    for (kinds, asked) in [(json!(["cpu-8"]), vec!["cpu-8"]), (json!(["none", "cpu-8"]), vec!["none", "cpu-8"])] {
        let p = Provider::new();
        let (st, a, _, full) = p.loft(times()).await;
        assert_eq!(turn(&st, json!({ "jobs": 1, "kinds": kinds })).await, 200);
        let (code, _, err) = ran(&st, &a, &["--any-computer", "--gpu", "true"]).await;
        assert!(code == 0 && err.contains("This heavy job runs without a graphics card, on loft-rent-") && !err.contains("couldn't rent"), "{err}");
        assert_eq!((p.asked(), &view(&st).await["failed"]), (asked.into_iter().map(String::from).collect(), &Value::Null));
        end(full);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn when_no_second_can_be_rented_the_jobs_wait_for_the_first() {
    let p = Provider::new();
    let (st, a, _, full) = p.loft(times()).await;
    assert_eq!(turn(&st, json!({ "jobs": 1, "computers": 2 })).await, 200);
    let on_first = heavy(&st, &a, &SLEEPS);
    let [first] = run(&st, &[1]).await.try_into().unwrap();
    assert_eq!(turn(&st, json!({ "jobs": 2, "computers": 2, "kinds": ["none"] })).await, 200);
    let mut waits = heavy(&st, &a, &["--any-computer", "pwd", "-P"]);
    let said = listen(&mut waits);
    until("it to wait", 30, || for_rented(&st, false).len() == 1).await;
    // As if only the rented one had its program: with no computer left to try, it would end.
    st.heavy.queue().live.iter_mut().filter(|l| l.job.state == "waiting").for_each(|l| l.want.lacks_here = true);
    let other = heavy(&st, &a, &SLEEPS);
    until("both to wait", 30, || for_rented(&st, false).len() == 2).await;
    until("the second to be refused", 30, || p.asked() == ["small", "none"]).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(view(&st).await["failed"].as_str().unwrap().contains("no capacity for none"));
    assert_eq!((p.asked().len(), run(&st, &[1]).await, for_rented(&st, false).len()), (2, vec![first.clone()], 2), "no other is asked for again, and nothing ended");
    // Jobs asked for since then count.
    let more: Vec<Child> = (0..2).map(|_| heavy(&st, &a, &SLEEPS)).collect();
    until("one more to be asked for", 30, || p.asked().len() == 3).await;
    let id = st.heavy.queue().running(Some(&first)).next().unwrap().job.id.clone();
    cancel(&st, &id, "enough");
    let done = ends(waits).await;
    assert!(done.status.success() && String::from_utf8_lossy(&done.stdout).contains(&first), "{}", said.lock().unwrap());
    end(full);
    [on_first, other].into_iter().chain(more).for_each(end);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_say_what_is_missing_and_the_page_gets_the_kinds_there_are() {
    let p = Provider::new();
    let mut st = crate::tasks::tests::state();
    st.rent = p.rent(times());
    let (st, ..) = setup_with(st).await;
    let rent = crate::settings::Rent::default();
    assert_eq!((rent.on, rent.computers, rent.jobs, rent.minutes), (false, 1, 5, 15));
    for bad in [json!({ "kinds": [] }), json!({ "price": 0 }), json!({ "month": 0 }), json!({ "month": -1 }), json!({ "jobs": 0 }), json!({ "minutes": 0 }), json!({ "kinds": ["--org"] }), json!({ "jobs": 1.5 })] {
        assert_eq!(turn(&st, bad.clone()).await, 400, "{bad}");
    }
    let put = async |rent: Value| st.http.put(url(&st, "/api/settings")).json(&json!({ "rent": rent })).send().await.unwrap().text().await.unwrap();
    for bad in [json!(0), json!(6), json!(-1), json!(1.5), Value::Null] {
        assert!(put(json!({ "computers": bad })).await.contains("Computers at the same time must be a whole number from 1 to 5"), "{bad}");
    }
    assert_eq!((turn(&st, json!({ "on": false, "computers": 5 })).await, st.settings.get().rent.computers), (200, 5));
    assert_eq!(crate::settings::Store::load(st.settings.dir()).unwrap().get().rent.computers, 5, "read back");
    assert_eq!((turn(&st, json!({ "on": false })).await, st.settings.get().rent.computers), (200, 1), "a page that doesn't know it");
    let kinds = async || st.http.get(url(&st, "/api/heavy-jobs/kinds")).send().await.unwrap().json::<Value>().await.unwrap();
    let all = kinds().await;
    assert_eq!((&all["problem"], &all["partial"]), (&Value::Null, &json!(false)));
    assert_eq!(all["kinds"].as_array().unwrap().iter().map(|k| k["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["cpu-8", "cpu-16", "none", "none-too", "slow", "no-key", "wrong-key", "small", "dear"], "the cheapest first, with and without a graphics card, and only x86_64");
    assert_eq!(all["kinds"][1], json!({ "kind": "cpu-16", "gpu": "-", "gpus": 0.0, "vram_gb": 0.0, "cpus": 16.0, "ram_gb": 64.0, "price": 0.54, "at_once": 2 }));
    assert_eq!(all["kinds"][7], json!({ "kind": "small", "gpu": "L4", "gpus": 1.0, "vram_gb": 24.0, "cpus": 8.0, "ram_gb": 32.0, "price": 2.5, "at_once": 1 }));
    // One list that can't be read doesn't hide the other.
    for (file, first, n, problem) in [
        ("no-gpu-list", "cpu-8", 2, "Loft couldn't read the kinds with a graphics card: Brev's tool said: no list of graphics cards"),
        ("no-cpu-list", "none", 7, "Loft couldn't read the kinds without a graphics card: Brev's tool said: no list of processors"),
    ] {
        p.set(file, true);
        let some = kinds().await;
        assert_eq!((&some["kinds"][0]["kind"], some["kinds"].as_array().unwrap().len(), &some["problem"], &some["partial"]), (&json!(first), n, &json!(problem), &json!(true)));
        p.set(file, false);
    }
    p.set("no-gpu-list", true);
    p.set("no-cpu-list", true);
    assert_eq!(st.http.get(url(&st, "/api/heavy-jobs/kinds")).send().await.unwrap().status(), 502);
    tool(&p.dir.join("bin/brev"), "[ \"$1\" = search ] && echo '[]' && exit\nprintf 'You are currently logged out, would you like to log in? [Y/n]: '; echo EOF >&2; exit 1");
    assert_eq!(kinds().await["problem"], "Brev's tool is logged out. Run brev login in this Mac's Terminal");
}
