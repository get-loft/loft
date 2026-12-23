//! The test Loft kit (scripts/test-loft.sh, docs/test-loft.md): a test Loft comes up in the folder and on the port
//! asked, answers, keeps what it writes in that folder, talks to its fake GitHub and fake Claude, and goes down
//! with every process it started. Mac and Linux: the kit is a bash script.
#![cfg(unix)]

#[path = "../src/testdir.rs"]
#[allow(dead_code)]
mod testdir;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Runs the kit as a caller on a machine whose home is `machine` (no embedding model there, so the test Loft runs
/// without one and nothing is downloaded), with the binary these tests built.
fn kit(machine: &Path, args: &[&str]) -> String {
    try_kit(machine, args).unwrap_or_else(|text| panic!("test-loft.sh {args:?} failed:\n{text}"))
}

/// The same, with what it printed as the error when it fails.
fn try_kit(machine: &Path, args: &[&str]) -> Result<String, String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("scripts").join("test-loft.sh");
    let out = Command::new("bash")
        .arg(script)
        .args(args)
        .env("LOFT_BIN", env!("CARGO_BIN_EXE_loft"))
        .env("HOME", machine)
        .env_remove("XDG_DATA_HOME")
        .env_remove("LOFT_MODELS_DIR")
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if out.status.success() { Ok(text) } else { Err(text) }
}

/// A test Loft that is brought down when the test ends, even when it fails.
struct Up<'a> {
    machine: &'a Path,
    folder: PathBuf,
    port: u16,
}

impl<'a> Up<'a> {
    fn new(machine: &'a Path, folder: PathBuf) -> Self {
        Self::on(machine, folder, free_port)
    }

    /// On a port from `pick`. It's free only until something else takes it (a server of another test, before the kit looks),
    /// so when the kit says it's taken another one is picked.
    fn on(machine: &'a Path, folder: PathBuf, mut pick: impl FnMut() -> u16) -> Self {
        let mut tries = 0;
        let port = loop {
            let port = pick();
            tries += 1;
            match try_kit(machine, &["up", folder.to_str().unwrap(), &port.to_string(), "--no-build"]) {
                Ok(_) => break port,
                Err(text) if tries < 5 && text.contains(&format!("port {port} is taken")) => {}
                Err(text) => panic!("test-loft.sh up on port {port} failed:\n{text}"),
            }
        };
        let folder = folder.canonicalize().unwrap();
        Up { machine, folder, port }
    }

    fn down(&self) {
        kit(self.machine, &["down", self.folder.to_str().unwrap()]);
    }
}

impl Drop for Up<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.down()));
        }
    }
}

/// (status, body) of one request to the test Loft on `port`.
fn http(port: u16, method: &str, path: &str, body: Option<&Value>) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let (kind, body) = match body {
        Some(b) => ("Content-Type: application/json\r\n", b.to_string()),
        None => ("", String::new()),
    };
    write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{kind}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    // A chunked body, as axum sends JSON without a length: the chunks joined.
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = rest;
        while let Some((size, after)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if n == 0 {
                break;
            }
            out.push_str(&after[..n]);
            rest = after[n..].trim_start_matches("\r\n");
        }
        out
    } else {
        rest.to_string()
    };
    (status, body)
}

fn json(port: u16, method: &str, path: &str, body: Option<Value>) -> Value {
    let (status, text) = http(port, method, path, body.as_ref());
    assert!((200..300).contains(&status), "{method} {path}: {status} {text}");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{method} {path}: {e}: {text}"))
}

fn wait_for(what: &str, ok: impl FnMut() -> bool) {
    wait_up_to(30, what, ok);
}

fn wait_up_to(secs: u64, what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !ok() {
        assert!(Instant::now() < end, "waited {secs} s for {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The processes whose command line names a file in `folder`, and `pids` still alive.
fn running(folder: &Path, pids: &[String]) -> Vec<String> {
    let out = Command::new("ps").args(["-A", "-ww", "-o", "pid=", "-o", "command="]).output().unwrap();
    let mut left: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(&format!("{}/", folder.display()))).map(String::from).collect();
    for pid in pids {
        if Command::new("kill").args(["-0", pid]).status().unwrap().success() {
            left.push(format!("{pid} (recorded by up)"));
        }
    }
    left
}

/// Every file and folder under `dir`, as paths relative to it.
fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            out.push(e.path().strip_prefix(dir).unwrap().to_path_buf());
            if e.file_type().unwrap().is_dir() {
                todo.push(e.path());
            }
        }
    }
    out.sort();
    out
}

fn agents(port: u16) -> Vec<Value> {
    json(port, "GET", "/api/agents", None).as_array().unwrap().clone()
}

#[test]
fn a_test_loft_comes_up_in_its_folder_talks_to_the_fakes_and_goes_down_with_no_process_left() {
    let machine = testdir::TempDir::new("kit-machine");
    std::fs::create_dir_all(machine.join(".local/share/loft")).unwrap();
    let before = listing(&machine);
    let scratch = testdir::TempDir::new("kit");
    let up = Up::new(&machine, scratch.join("727"));
    let (port, folder) = (up.port, up.folder.clone());

    // It answers on the port asked, with the sample project and an agent on it.
    assert_eq!(http(port, "GET", "/api/info", None).0, 200);
    let repos = json(port, "GET", "/api/repos", None);
    assert!(repos.as_array().unwrap().iter().any(|r| r["name"] == "demo"), "{repos}");
    let all = agents(port);
    let dev = all.iter().find(|a| a["name"] == "Dev").unwrap_or_else(|| panic!("no Dev: {all:?}"));
    assert_eq!(dev["project"], "demo");

    // Everything it keeps is in the folder: its data, its agents' workspaces; nothing went to the machine's.
    let storage = std::fs::read_to_string(folder.join("root/.loft/storage-dir")).unwrap();
    assert!(Path::new(storage.trim()).starts_with(folder.join("data")), "{storage}");
    assert!(folder.join("projects/demo/.git").is_dir());
    assert_eq!(listing(&machine), before, "the test Loft wrote in the machine's home");
    let env = std::fs::read_to_string(folder.join("env")).unwrap();
    assert!(env.contains("LOFT_EMBEDDINGS=off"), "no model on this machine, so none is loaded or fetched: {env}");

    // Its GitHub is the fake: the issues come from the seed, and the fake logs the reads.
    let sync = json(port, "POST", "/api/issues/sync", None);
    assert_eq!(sync["projects"][0]["repo"], "octo/demo", "{sync}");
    assert_eq!(sync["projects"][0]["created"], 4, "{sync}");
    let requests = std::fs::read_to_string(folder.join("github/requests.log")).unwrap();
    assert!(requests.contains("/repos/octo/demo/issues"), "{requests}");
    assert!(env.contains("LOFT_GITHUB_API_URL=http://127.0.0.1:"), "{env}");

    // Its Claude is the fake: a message to the Dev runs it, and its reply lands in the chat.
    let id = dev["id"].as_str().unwrap();
    json(port, "POST", &format!("/api/agents/{id}/messages"), Some(serde_json::json!({ "text": "Hello from the kit test" })));
    wait_for("the fake Claude's reply", || http(port, "GET", &format!("/api/agents/{id}/messages"), None).1.contains("Fake reply to: Hello from the kit test"));
    let calls = std::fs::read_to_string(folder.join("claude/calls.log")).unwrap();
    assert!(calls.contains("\"agent\": \"Dev\""), "{calls}");

    let pids: Vec<String> = ["loft", "github"].iter().map(|p| std::fs::read_to_string(folder.join("pids").join(p)).unwrap().lines().next().unwrap().to_string()).collect();
    up.down();
    assert_eq!(running(&folder, &pids), Vec::<String>::new(), "processes of the test Loft left running");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "something still answers on {port}");
    assert_eq!(listing(&machine), before);
}

/// Runs `check` with the port of the kit's fake GitHub, started alone on its own seed, and stops it after.
fn with_github(check: impl FnOnce(u16) + std::panic::UnwindSafe) {
    let scratch = testdir::TempDir::new("kit-github");
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("scripts/test-loft");
    let port_file = scratch.join("port");
    let mut fake = Command::new("python3")
        .arg(scripts.join("fake_github.py"))
        .arg("--dir")
        .arg(scratch.join("github"))
        .arg("--seed")
        .arg(scripts.join("github.json"))
        .arg("--port-file")
        .arg(&port_file)
        .spawn()
        .unwrap();
    let outcome = std::panic::catch_unwind(|| {
        let port = || std::fs::read_to_string(&port_file).ok().and_then(|p| p.trim().parse::<u16>().ok());
        wait_for("the fake GitHub's port", || port().is_some());
        check(port().unwrap());
    });
    let _ = fake.kill();
    let _ = fake.wait();
    if let Err(e) = outcome {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn the_kits_github_takes_a_new_pr_assets_branch_and_gives_it_back() {
    with_github(|port| {
        // As Loft asks when a Delivery starts: is it there, where is the default branch, then make it.
        let assets = "/repos/octo/demo/git/ref/heads/pr-assets";
        assert_eq!(http(port, "GET", assets, None).0, 404);
        let main = json(port, "GET", "/repos/octo/demo/git/ref/heads/main", None)["object"]["sha"].clone();
        let made = http(port, "POST", "/repos/octo/demo/git/refs", Some(&serde_json::json!({ "ref": "refs/heads/pr-assets", "sha": main })));
        assert_eq!(made.0, 201, "{}", made.1);
        assert_eq!(json(port, "GET", assets, None)["object"]["sha"], main);
    });
}

/// GitHub's comments, labels and assignees calls of an issue take a pull request's number, as Loft uses them on a
/// spec PR: what they change is the pull request's.
#[test]
fn the_kits_github_takes_a_pull_requests_number_on_the_issue_calls() {
    with_github(|port| {
        let repo = "/repos/octo/demo";
        let made = json(port, "POST", &format!("{repo}/pulls"), Some(serde_json::json!({ "title": "Spec PR", "head": "spec/1-a-spec", "base": "main" })));
        let n = made["number"].as_u64().unwrap();
        let (on, pull) = (format!("{repo}/issues/{n}"), format!("{repo}/pulls/{n}"));
        let send = |method: &str, path: &str, body: Value| http(port, method, &format!("{on}{path}"), Some(&body));
        let names = |v: &Value, key: &str| v.as_array().unwrap().iter().map(|x| x[key].as_str().unwrap().to_string()).collect::<Vec<_>>();

        // A comment is on the PR: read back on the same call, and counted on it.
        assert_eq!(json(port, "GET", &format!("{on}/comments"), None), serde_json::json!([]));
        let (status, text) = send("POST", "/comments", serde_json::json!({ "body": "QA passed" }));
        assert_eq!(status, 201, "{text}");
        assert!(text.contains(&format!("https://github.com/octo/demo/pull/{n}#issuecomment-")), "{text}");
        assert_eq!(names(&json(port, "GET", &format!("{on}/comments"), None), "body"), ["QA passed"]);
        assert_eq!(json(port, "GET", &pull, None)["comments"], 1);
        let query = format!(r#"{{ p0: repository(owner: "octo", name: "demo") {{ pullRequest(number: {n}) {{ comments {{ totalCount }} }} }} }}"#);
        let node = json(port, "POST", "/graphql", Some(serde_json::json!({ "query": query })));
        assert_eq!(node["data"]["p0"]["pullRequest"]["comments"]["totalCount"], 1, "{node}");

        // Labels and assignees added and removed there are the PR's.
        let labels = || names(&json(port, "GET", &pull, None)["labels"], "name");
        assert_eq!(send("POST", "/labels", serde_json::json!({ "labels": ["changes-requested", "security:passed"] })).0, 200);
        assert_eq!(labels(), ["changes-requested", "security:passed"]);
        assert_eq!(http(port, "DELETE", &format!("{on}/labels/security%3Apassed"), None).0, 200);
        assert_eq!(labels(), ["changes-requested"]);
        assert_eq!(send("PUT", "/labels", serde_json::json!({ "labels": ["qa-passed"] })).0, 200);
        assert_eq!(labels(), ["qa-passed"]);
        let assignees = || names(&json(port, "GET", &pull, None)["assignees"], "login");
        let (status, text) = send("POST", "/assignees", serde_json::json!({ "assignees": ["octo-me", "octo-you"] }));
        assert_eq!(status, 201, "{text}");
        assert_eq!(assignees(), ["octo-me", "octo-you"]);
        assert_eq!(send("DELETE", "/assignees", serde_json::json!({ "assignees": ["octo-you"] })).0, 200);
        assert_eq!(assignees(), ["octo-me"]);

        // An issue's stay its own, and a number that is neither is not found.
        assert_eq!(json(port, "GET", &format!("{repo}/issues/1/comments"), None), serde_json::json!([]));
        let none = format!("{repo}/issues/{}", n + 1);
        assert_eq!(http(port, "GET", &format!("{none}/comments"), None).0, 404);
        for (method, path) in [("POST", "/comments"), ("POST", "/labels"), ("PUT", "/labels"), ("DELETE", "/labels/ui"), ("POST", "/assignees"), ("DELETE", "/assignees")] {
            assert_eq!(http(port, method, &format!("{none}{path}"), Some(&serde_json::json!({}))).0, 404, "{method} {path}");
        }
    });
}

/// A Delivery of the sample spec, its Lead, Dev and QA scripted: the QA's verdict is posted on the spec PR and closes
/// the ticket, with no stub in faults.json.
#[test]
fn a_delivery_in_the_kit_posts_the_qas_verdict_on_the_spec_pr() {
    let machine = testdir::TempDir::new("kit-machine6");
    let scratch = testdir::TempDir::new("kit6");
    let up = Up::new(&machine, scratch.join("787"));
    let (port, folder) = (up.port, up.folder.clone());
    let rule = |when: &str, tool: &str, arguments: Value| serde_json::json!({ "when": when, "reply": "Done", "tools": [{ "name": tool, "arguments": arguments }] });
    let replies = serde_json::json!([
        rule("hand out its tickets", "assign_ticket", serde_json::json!({ "ticket": 2, "dev": "Builder" })),
        rule("You are the Dev on this Delivery: build ticket #2", "submit_ticket", serde_json::json!({ "number": 2, "commits": ["a".repeat(40)], "map": [{ "criterion": 1, "manual": "Look at an order" }] })),
        rule("(?s)#2.*review_ticket", "review_ticket", serde_json::json!({ "number": 2, "verdict": "pass", "notes": "Checked the due date" })),
    ]);
    std::fs::write(folder.join("claude/replies.json"), replies.to_string()).unwrap();
    json(port, "POST", "/api/issues/sync", None);
    for (name, role) in [("Lead", "lead"), ("Builder", "dev"), ("QA", "qa")] {
        json(port, "POST", "/api/agents", Some(serde_json::json!({ "name": name, "role": role, "project": "demo", "group": "demo" })));
    }
    let issues = json(port, "GET", "/api/issues", None);
    let spec = issues.as_array().unwrap().iter().find(|t| t["github"]["number"] == 1).unwrap_or_else(|| panic!("no spec #1: {issues}"));
    let started = json(port, "POST", &format!("/api/issues/{}/start-delivery?group=demo", spec["id"].as_str().unwrap()), None);
    let pr = started["pr"].as_u64().unwrap_or_else(|| panic!("no spec PR: {started}"));

    let state = || serde_json::from_str::<Value>(&std::fs::read_to_string(folder.join("github/state.json")).unwrap()).unwrap()["repos"]["octo/demo"].clone();
    // Three agent runs one after the other, so longer than one step gets.
    wait_up_to(120, "the ticket to close", || state()["issues"]["2"]["state"] == "closed");
    let pull = state()["pulls"][pr.to_string()].clone();
    assert!(pull["comments"].as_array().unwrap().iter().any(|c| c["body"].as_str().unwrap().contains("(QA) passed ticket #2")), "{pull}");
    assert!(pull["labels"].as_array().unwrap().contains(&Value::from("qa-passed")), "{pull}");
    let on = format!("/repos/octo/demo/issues/{pr}/");
    let log = std::fs::read_to_string(folder.join("github/requests.log")).unwrap();
    let calls: Vec<Value> = log.lines().map(|l| serde_json::from_str(l).unwrap()).filter(|r: &Value| r["path"].as_str().unwrap().starts_with(&on)).collect();
    assert!(calls.iter().any(|r| r["method"] == "POST" && r["path"].as_str().unwrap().ends_with("/comments") && r["status"] == 201), "{calls:?}");
    assert!(calls.iter().all(|r| r["status"] != 404), "{calls:?}");
    assert!(!folder.join("github/faults.json").exists());
    up.down();
}

/// Runs git as the test Loft in `folder` does: its home's config, not the user's.
fn git_in(folder: &Path, dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("HOME", folder.join("home")).env("XDG_CONFIG_HOME", folder.join("home/.config")).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn loft_ci_on_a_sample_project_reads_and_fetches_its_local_remote_never_github_com() {
    let machine = testdir::TempDir::new("kit-machine4");
    let scratch = testdir::TempDir::new("kit4");
    let up = Up::new(&machine, scratch.join("781"));
    let (port, folder) = (up.port, up.folder.clone());
    let remotes = folder.join("remotes/git@github.com");
    let env = std::fs::read_to_string(folder.join("env")).unwrap();
    assert!(env.contains(&format!("LOFT_GITHUB_GIT_URL={}\n", remotes.display())), "{env}");
    // Anything git of the test Loft sends github.com goes nowhere instead, so a run that passes fetched locally.
    let nowhere = format!("file://{}/", folder.join("no-github").display());
    git_in(&folder, &folder, &["config", "--global", &format!("url.{nowhere}.insteadOf"), "https://github.com/"]);

    // A recipe pushed to the sample project's remote is the project's Loft CI.
    let demo = folder.join("projects/demo");
    std::fs::write(demo.join("loft-ci.toml"), "[[check]]\nname = \"readme\"\nrun = \"test -f README.md\"\ntimeout = \"1m\"\n").unwrap();
    git_in(&folder, &demo, &["add", "loft-ci.toml"]);
    git_in(&folder, &demo, &["commit", "-q", "-m", "Loft CI recipe"]);
    git_in(&folder, &demo, &["push", "-q", "origin", "HEAD:main"]);
    let sha = git_in(&folder, &demo, &["rev-parse", "HEAD"]);
    let recipe = json(port, "GET", "/api/loft-ci/recipe?project=demo", None);
    assert_eq!((&recipe["has_recipe"], &recipe["branch"], &recipe["check"][0]["name"]), (&Value::from(true), &Value::from("main"), &Value::from("readme")), "{recipe}");

    // A CI run of its commit fetches it from the local remote and passes.
    let run = json(port, "POST", "/api/loft-ci/runs", Some(serde_json::json!({ "project": "demo", "sha": sha })));
    let id = run["run"]["id"].as_str().unwrap().to_string();
    let mut last = Value::Null;
    wait_for("the CI run to end", || {
        last = json(port, "GET", &format!("/api/loft-ci/runs/{id}?logs="), None)["run"].clone();
        !matches!(last["state"].as_str(), Some("queued" | "running"))
    });
    assert_eq!((&last["state"], &last["error"]), (&Value::from("passed"), &Value::Null), "{last}");
    let checkout = listing(&folder).into_iter().find(|p| p.parent().is_some_and(|d| d.ends_with("checkouts")) && p.file_name().unwrap().to_string_lossy().starts_with("demo-")).expect("no Loft CI checkout of demo");
    assert_eq!(PathBuf::from(git_in(&folder, &folder.join(checkout), &["remote", "get-url", "origin"])), remotes.join("octo/demo.git"));
    // The fake GitHub took its "Loft CI" status.
    wait_for("the status of the run on the fake GitHub", || {
        std::fs::read_to_string(folder.join("github/requests.log")).unwrap().lines().any(|l| l.contains(&format!("/statuses/{sha}")) && l.contains("\"success\"") && l.ends_with("\"status\": 201}"))
    });
    up.down();
}

/// `down` on a folder `up` never made a test Loft of (a typo, the parent of one, a workspace) stops nothing: it
/// fails, and leaves the processes naming files in that folder, and the test Lofts under it, running.
#[test]
fn down_on_a_folder_that_isnt_a_test_loft_stops_nothing() {
    let machine = testdir::TempDir::new("kit-machine3");
    let scratch = testdir::TempDir::new("kit3");
    let scratch = scratch.canonicalize().unwrap();
    let plain = scratch.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    // Somebody else's process, whose command line names a file in the folder.
    let mut other = Command::new("python3").args(["-c", "import time; time.sleep(120)", plain.join("work.txt").to_str().unwrap()]).spawn().unwrap();
    let up = Up::new(&machine, scratch.join("a"));

    let mut succeeded = Vec::new();
    for folder in [&plain, &scratch] {
        let out = Command::new("bash")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("scripts").join("test-loft.sh"))
            .args(["down", folder.to_str().unwrap()])
            .env("HOME", &*machine)
            .output()
            .unwrap();
        if out.status.success() {
            succeeded.push(format!("{}: {}", folder.display(), String::from_utf8_lossy(&out.stdout).trim()));
        }
    }
    let alive = other.try_wait().unwrap().is_none();
    let _ = other.kill();
    let _ = other.wait();
    assert_eq!(succeeded, Vec::<String>::new(), "down on folders that aren't a test Loft succeeded");
    assert!(alive, "down on a folder that isn't a test Loft stopped a process naming a file in it");
    assert_eq!(http(up.port, "GET", "/api/info", None).0, 200, "down on its parent folder stopped the test Loft");
    up.down();
}

/// `down` stops a recorded pid only while its start time is the one `up` recorded: a pid file that outlived its
/// process (a reboot, a crash) may name somebody else's process now, which it leaves running, and an older kit's
/// one-line file naming a process that ended doesn't keep `down` from finishing.
#[test]
fn down_stops_a_recorded_pid_only_while_its_start_time_matches() {
    let machine = testdir::TempDir::new("kit-machine5");
    let folder = testdir::TempDir::new("kit5");
    let folder = folder.canonicalize().unwrap();
    std::fs::write(folder.join("test-loft"), "A test Loft").unwrap();
    std::fs::create_dir_all(folder.join("pids")).unwrap();
    // Detached, so init reaps them: a child of this test would stay a zombie that still looks alive once stopped.
    let sleep = || {
        let out = Command::new("sh").args(["-c", "sleep 120 >/dev/null 2>&1 & echo $!"]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let start = |pid: &str| String::from_utf8(Command::new("ps").args(["-o", "lstart=", "-p", pid]).env("LC_ALL", "C").env("TZ", "UTC").output().unwrap().stdout).unwrap();
    let alive = |pid: &str| Command::new("kill").args(["-0", pid]).status().unwrap().success();
    let (mine, reused) = (sleep(), sleep());
    std::fs::write(folder.join("pids/loft"), format!("{mine}\n{}", start(&mine))).unwrap();
    std::fs::write(folder.join("pids/github"), format!("{reused}\nThu Jan  1 00:00:00 1970\n")).unwrap();
    let ended = String::from_utf8(Command::new("sh").args(["-c", "echo $$"]).output().unwrap().stdout).unwrap();
    std::fs::write(folder.join("pids/web"), ended).unwrap();

    kit(&machine, &["down", folder.to_str().unwrap()]);
    let (mine_left, reused_left) = (alive(&mine), alive(&reused));
    let _ = Command::new("kill").args([&mine, &reused]).status();
    assert!(!mine_left, "down left the process up recorded running");
    assert!(reused_left, "down stopped a process whose pid was reused");

    // `down` in a shell with another locale and time zone than `up`'s still knows the process.
    std::fs::create_dir_all(folder.join("pids")).unwrap();
    let mine = sleep();
    std::fs::write(folder.join("pids/loft"), format!("{mine}\n{}", start(&mine))).unwrap();
    let out = Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("scripts").join("test-loft.sh"))
        .args(["down", folder.to_str().unwrap()])
        .env("HOME", &*machine)
        .env("LANG", "pt_BR.UTF-8")
        .env("TZ", "Pacific/Auckland")
        .output()
        .unwrap();
    let mine_left = alive(&mine);
    let _ = Command::new("kill").arg(&mine).status();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!mine_left, "down in another locale and time zone left the process up recorded running");
}

#[test]
fn two_test_lofts_in_their_own_folders_and_ports_run_side_by_side() {
    let machine = testdir::TempDir::new("kit-machine2");
    let scratch = testdir::TempDir::new("kit2");
    // The first port picked for `a` is one something already listens on: it comes up on the next.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut picks = vec![free_port(), taken.local_addr().unwrap().port()];
    let a = Up::on(&machine, scratch.join("a"), || picks.pop().unwrap_or_else(free_port));
    let b = Up::new(&machine, scratch.join("b"));
    assert_ne!(a.port, b.port);
    for up in [&a, &b] {
        assert_eq!(http(up.port, "GET", "/api/info", None).0, 200);
        assert!(agents(up.port).iter().any(|x| x["name"] == "Dev"));
    }
    let storage = |up: &Up| std::fs::read_to_string(up.folder.join("root/.loft/storage-dir")).unwrap();
    assert!(Path::new(storage(&a).trim()).starts_with(&a.folder) && Path::new(storage(&b).trim()).starts_with(&b.folder));

    // One going down leaves the other up.
    a.down();
    assert!(TcpStream::connect(("127.0.0.1", a.port)).is_err());
    assert_eq!(http(b.port, "GET", "/api/info", None).0, 200);
    b.down();
    assert_eq!(running(&scratch.canonicalize().unwrap(), &[]), Vec::<String>::new());
}
