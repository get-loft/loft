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

/// The Loft these tests built.
const LOFT: &str = env!("CARGO_BIN_EXE_loft");

/// Runs the kit as a caller on a machine whose home is `machine` (no embedding model there, so the test Loft runs
/// without one and nothing is downloaded), with the binary these tests built.
fn kit(machine: &Path, args: &[&str]) -> String {
    let (ok, text) = try_kit(machine, Path::new(LOFT), args);
    assert!(ok, "test-loft.sh {args:?} failed:\n{text}");
    text
}

/// The same with `loft` as the binary, and whether it succeeded.
fn try_kit(machine: &Path, loft: &Path, args: &[&str]) -> (bool, String) {
    try_kit_of(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), machine, loft, args)
}

/// The same with the kit of the checkout at `repo`.
fn try_kit_of(repo: &Path, machine: &Path, loft: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new("bash")
        .arg(repo.join("scripts/test-loft.sh"))
        .args(args)
        .env("LOFT_BIN", loft)
        .env("HOME", machine)
        .env_remove("XDG_DATA_HOME")
        .env_remove("LOFT_MODELS_DIR")
        .env_remove("CLAUDE_CONFIG_DIR")
        .output()
        .unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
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

    /// On the first port `pick` gives that no other process has, five at most: another process may take one once
    /// `free_port` lets it go, and then `up` says so. Any other failure of `up` fails the test.
    fn on(machine: &'a Path, folder: PathBuf, pick: impl FnMut() -> u16) -> Self {
        Self::running(machine, Path::new(LOFT), folder, pick)
    }

    /// The same, running `loft`.
    fn running(machine: &'a Path, loft: &Path, folder: PathBuf, mut pick: impl FnMut() -> u16) -> Self {
        let mut tries = 0;
        let port = loop {
            let port = pick();
            // LOFT_BIN alone should run the supplied app without building this checkout.
            let args = ["up", folder.to_str().unwrap(), &port.to_string()];
            let (ok, text) = try_kit(machine, loft, &args);
            if ok {
                break port;
            }
            tries += 1;
            assert!(tries < 5 && text.contains(&format!("port {port} is taken")), "test-loft.sh {args:?} failed:\n{text}");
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
    // In one write: a fake that reads once and closes would reset the connection on the rest.
    let request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{kind}Content-Length: {}\r\n\r\n{body}", body.len());
    s.write_all(request.as_bytes()).unwrap();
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

/// Loft is killed while messages wait for a busy agent: started again, it delivers each once, in order, and neither the
/// one the agent already had nor the cancelled one (#1402).
#[test]
fn messages_waiting_for_a_busy_agent_are_delivered_after_loft_is_killed() {
    let machine = testdir::TempDir::new("kit-machine-crash");
    let scratch = testdir::TempDir::new("kit-crash");
    let up = Up::new(&machine, scratch.join("1402"));
    let (port, folder) = (up.port, up.folder.clone());
    let handover = serde_json::json!({ "agent": "Dev", "kind": "needs_action", "ticket": "octo/demo#1", "text": "Message two" });
    let replies = serde_json::json!([
        { "when": "Stay busy", "reply": "Done", "sleep": 20 },
        { "when": "Tell the Dev", "reply": "Told", "tools": [{ "name": "message_agent", "arguments": handover }] },
    ]);
    std::fs::write(folder.join("claude/replies.json"), replies.to_string()).unwrap();
    let dev = agents(port).iter().find(|a| a["name"] == "Dev").expect("the Dev")["id"].as_str().unwrap().to_string();
    let send = |id: &str, text: &str| json(port, "POST", &format!("/api/agents/{id}/messages"), Some(serde_json::json!({ "text": text })))["message"]["id"].clone();
    // Every prompt the Dev's Claude got, oldest first.
    let prompts = || {
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder.join("claude/prompts")).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        files.iter().map(|f| std::fs::read_to_string(f).unwrap()).filter(|p| p.starts_with("Dev\n")).collect::<Vec<_>>()
    };
    let queued = || json(port, "GET", &format!("/api/agents/{dev}"), None)["queued_messages"].as_array().unwrap().len();

    send(&dev, "Stay busy");
    wait_for("the Dev's run", || prompts().iter().any(|p| p.contains("Stay busy")));
    send(&dev, "Message one");
    send("loft", "Tell the Dev");
    wait_for("the hand-over to wait", || queued() == 2);
    send(&dev, "Message three");
    let cancelled = send(&dev, "Message four");
    assert_eq!(json(port, "POST", &format!("/api/agents/{dev}/messages/{cancelled}/cancel"), None)["ok"], true);
    assert_eq!(queued(), 3);

    let loft = std::fs::read_to_string(folder.join("pids/loft")).unwrap().lines().next().unwrap().to_string();
    assert!(Command::new("kill").args(["-9", &loft]).status().unwrap().success());
    // The fake GitHub outlives it: `down` stops it, for `up` to start both again.
    up.down();
    let up = Up::on(&machine, folder.clone(), || port);
    wait_for("the waiting messages", || prompts().iter().any(|p| p.contains("Message three")));
    let all = prompts().join("\n=====\n");
    let at = |t: &str| all.find(t).unwrap_or_else(|| panic!("no {t}: {all}"));
    assert!(at("Message one") < at("Message two") && at("Message two") < at("Message three"), "{all}");
    assert!(all.contains("ticket \"octo/demo#1\""), "{all}");
    for t in ["Stay busy", "Message one", "Message two", "Message three"] {
        assert_eq!(all.matches(t).count(), 1, "{t}: {all}");
    }
    assert!(!all.contains("Message four"), "{all}");
    up.down();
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

/// Another Loft process on the folders of the test Loft in `folder`, as `up` starts it but on `port`, stopped when the
/// test ends. Its output goes to the file `log`.
struct Another {
    child: std::process::Child,
    log: PathBuf,
}

impl Another {
    fn start(folder: &Path, port: u16, log: &str, by_exit: bool) -> Self {
        let log = folder.join("logs").join(log);
        let out = std::fs::File::create(&log).unwrap();
        let mut cmd = Command::new(LOFT);
        for var in ["GH_TOKEN", "GITHUB_TOKEN", "GH_HOST", "LOFT_MODE", "LOFT_AGENT_PORTS", "LOFT_RESTART_BY_EXIT", "HERDR_SOCKET_PATH", "NEEDS_YOU_FIXTURE", "LOFT_DREAM_ANYTIME", "LOFT_MODELS_DIR"] {
            cmd.env_remove(var);
        }
        let env = std::fs::read_to_string(folder.join("env")).unwrap();
        cmd.envs(env.lines().filter_map(|l| l.split_once('='))).env("LOFT_PORT", port.to_string());
        if by_exit {
            cmd.env("LOFT_RESTART_BY_EXIT", "1");
        }
        let child = cmd.current_dir(folder.join("root")).stdin(std::process::Stdio::null()).stdout(out.try_clone().unwrap()).stderr(out).spawn().unwrap();
        Another { child, log }
    }

    fn said(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap()
    }

    /// Its exit code and what it said, once it ended by itself.
    fn ended(&mut self) -> (Option<i32>, String) {
        let mut code = None;
        wait_for("the other Loft to exit", || self.child.try_wait().unwrap().inspect(|s| code = s.code()).is_some());
        (code, self.said())
    }

    /// Waits until it has opened `times` times, a restart in place counting as one more.
    fn opened(&mut self, times: usize) {
        wait_for("the Loft to open", || {
            let said = self.said();
            assert!(self.child.try_wait().unwrap().is_none(), "it exited: {said}");
            said.matches("loft listening on").count() == times
        });
    }

    fn signal(&self, sig: &str) {
        assert!(Command::new("kill").args([sig, &self.child.id().to_string()]).status().unwrap().success());
    }
}

impl Drop for Another {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The folder in the machine's data home that the test Loft in `folder` locks.
fn data_folder(folder: &Path) -> PathBuf {
    let storage = std::fs::read_to_string(folder.join("root/.loft/storage-dir")).unwrap();
    Path::new(storage.trim()).parent().unwrap().to_path_buf()
}

/// Asks the Loft on `port` to restart, once no agent runs.
fn restart(port: u16) {
    wait_for("the restart to be taken", || (200..300).contains(&http(port, "POST", "/api/restart", Some(&serde_json::json!({}))).0));
}

/// #896: with a CI command running in the first Loft, a second one on its data folder, on its port or another, exits
/// and says which folder is in use; the CI run ends as it would have, and a tried recipe's checkout stays.
#[test]
fn a_second_loft_on_the_data_folder_exits_and_leaves_the_firsts_ci_run_alone() {
    let machine = testdir::TempDir::new("kit-machine-second");
    let scratch = testdir::TempDir::new("kit-second");
    let up = Up::new(&machine, scratch.join("896"));
    let (port, folder) = (up.port, up.folder.clone());
    let demo = folder.join("projects/demo");
    let (started, go) = (folder.join("ci-started"), folder.join("ci-go"));
    // It ends once the test says so, or by itself after a minute.
    let run = format!("touch '{}'; for _ in $(seq 1 300); do [ -e '{}' ] && echo went on && exit 0; sleep 0.2; done; exit 1", started.display(), go.display());
    std::fs::write(demo.join("loft-ci.toml"), format!("[[check]]\nname = \"slow\"\nrun = \"\"\"\n{run}\n\"\"\"\ntimeout = \"2m\"\n")).unwrap();
    git_in(&folder, &demo, &["add", "loft-ci.toml"]);
    git_in(&folder, &demo, &["commit", "-q", "-m", "Loft CI recipe"]);
    git_in(&folder, &demo, &["push", "-q", "origin", "HEAD:main"]);
    let sha = git_in(&folder, &demo, &["rev-parse", "HEAD"]);
    let asked = json(port, "POST", "/api/loft-ci/runs", Some(serde_json::json!({ "project": "demo", "sha": sha })));
    let id = asked["run"]["id"].as_str().unwrap().to_string();
    wait_for("the CI command to start", || started.exists());
    let data = data_folder(&folder);
    let tried = data.join("loft-ci/tries/a-try/README.md");
    std::fs::create_dir_all(tried.parent().unwrap()).unwrap();
    std::fs::write(&tried, "a tried recipe's checkout").unwrap();

    for (port, log) in [(port, "same-port.log"), (free_port(), "other-port.log")] {
        let (code, said) = Another::start(&folder, port, log, false).ended();
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains(&format!("another Loft is already using the data folder {}", data.display())), "{said}");
    }

    let read = || json(port, "GET", &format!("/api/loft-ci/runs/{id}?logs="), None)["run"].clone();
    assert_eq!(read()["state"], "running");
    std::fs::write(&go, "").unwrap();
    wait_for("the CI run to end", || !matches!(read()["state"].as_str(), Some("queued" | "running")));
    let ended = read();
    assert_eq!((&ended["state"], &ended["error"]), (&Value::from("passed"), &Value::Null), "{ended}");
    assert!(tried.exists(), "the tried recipe's checkout is gone");
    up.down();
}

/// #896: what lets the lock go lets the next Loft open: a restart in place, one by exit (as start.sh and an update on
/// Windows do), a stop with the next one started right away, and a `kill -9`.
#[test]
fn a_loft_opens_after_a_restart_a_stop_and_a_kill() {
    let machine = testdir::TempDir::new("kit-machine-again");
    let scratch = testdir::TempDir::new("kit-again");
    let up = Up::new(&machine, scratch.join("896"));
    let (port, folder) = (up.port, up.folder.clone());
    let first = std::fs::read_to_string(folder.join("pids/loft")).unwrap().lines().next().unwrap().to_string();
    let log = || std::fs::read_to_string(folder.join("logs/loft.log")).unwrap();
    restart(port);
    wait_for("Loft to open again in place", || log().matches("loft listening on").count() == 2);

    // Stopped, with the next one started before it has ended.
    assert!(Command::new("kill").args(["-TERM", &first]).status().unwrap().success());
    let port = free_port();
    let mut second = Another::start(&folder, port, "second.log", true);
    second.opened(1);
    restart(port);
    let (code, said) = second.ended();
    assert_eq!(code, Some(75), "{said}");
    let mut third = Another::start(&folder, port, "third.log", true);
    third.opened(1);

    third.signal("-KILL");
    let mut fourth = Another::start(&folder, free_port(), "fourth.log", false);
    fourth.opened(1);
    for said in [log(), said, third.said(), fourth.said()] {
        assert!(!said.contains("data folder lock not taken"), "{said}");
    }
    drop(fourth);
    up.down();
}

/// #896: a lock that can't be taken for another reason (here `loft.lock` is a folder, as a file system without locks
/// would fail) is only logged.
#[test]
fn a_loft_that_cant_lock_its_data_folder_logs_it_and_opens() {
    let machine = testdir::TempDir::new("kit-machine-unlockable");
    let scratch = testdir::TempDir::new("kit-unlockable");
    let first = Up::new(&machine, scratch.join("896"));
    first.down();
    let lock = data_folder(&first.folder).join("loft.lock");
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    let up = Up::new(&machine, scratch.join("896"));
    let log = std::fs::read_to_string(up.folder.join("logs/loft.log")).unwrap();
    assert_eq!(log.matches("data folder lock not taken").count(), 1, "{log}");
    up.down();
}

/// A Loft started with the `ulimit` commands `limits` runs a CI run: its command's soft and hard limits of open files,
/// and Loft's log.
fn open_files_of_a_ci_command(name: &str, limits: &str) -> (String, String, String) {
    let machine = testdir::TempDir::new(&format!("{name}-machine"));
    let scratch = testdir::TempDir::new(name);
    let loft = scratch.join("limited-loft");
    script(&loft, &format!("#!/bin/bash\n{limits} && exec '{LOFT}' \"$@\"\n"));
    let up = Up::running(&machine, &loft, scratch.join("868"), free_port);
    let (port, folder) = (up.port, up.folder.clone());
    let demo = folder.join("projects/demo");
    std::fs::write(demo.join("loft-ci.toml"), "[[check]]\nname = \"limit\"\nrun = \"echo open files $(ulimit -Sn) $(ulimit -Hn)\"\ntimeout = \"1m\"\n").unwrap();
    git_in(&folder, &demo, &["add", "loft-ci.toml"]);
    git_in(&folder, &demo, &["commit", "-q", "-m", "Loft CI recipe"]);
    git_in(&folder, &demo, &["push", "-q", "origin", "HEAD:main"]);
    let sha = git_in(&folder, &demo, &["rev-parse", "HEAD"]);
    let run = json(port, "POST", "/api/loft-ci/runs", Some(serde_json::json!({ "project": "demo", "sha": sha })));
    let id = run["run"]["id"].as_str().unwrap().to_string();
    let mut last = Value::Null;
    wait_for("the CI run to end", || {
        last = json(port, "GET", &format!("/api/loft-ci/runs/{id}"), None)["run"].clone();
        !matches!(last["state"].as_str(), Some("queued" | "running"))
    });
    assert_eq!(last["state"], "passed", "{last}");
    let text = last.to_string();
    let told = text.split("open files ").nth(1).unwrap_or_else(|| panic!("no limit in the log: {last}"));
    let mut told = told.split(|c: char| !c.is_ascii_alphanumeric()).map(String::from);
    let (soft, hard) = (told.next().unwrap(), told.next().unwrap());
    let log = std::fs::read_to_string(folder.join("logs/loft.log")).unwrap();
    up.down();
    (soft, hard, log)
}

/// As launchd starts Loft: a soft limit of 256 open files and a higher hard one, whatever this machine's terminal has.
#[test]
fn a_ci_command_may_open_more_files_than_the_256_loft_was_started_with() {
    let (soft, hard, log) = open_files_of_a_ci_command("kit-files", "ulimit -Sn 256");
    let soft: u64 = soft.parse().unwrap();
    let enough = hard.parse::<u64>().map_or(8192, |h| h.min(8192));
    assert!(enough > 256, "this machine's hard limit is {hard}: too low to test with");
    assert_eq!(soft, enough, "the hard limit is {hard}");
    assert!(!log.contains("open files: ") || enough < 8192, "{log}");
}

/// A Loft that can't have more than 256 open files starts and runs its CI all the same, and logs the limit it has.
#[test]
fn a_loft_that_cant_raise_its_open_files_runs_its_ci_and_logs_the_limit() {
    let (soft, hard, log) = open_files_of_a_ci_command("kit-files2", "ulimit -Sn 256 && ulimit -Hn 256");
    assert_eq!((soft.as_str(), hard.as_str()), ("256", "256"));
    assert!(log.contains("open files: the limit is 256"), "{log}");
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
    let a = Up::new(&machine, scratch.join("a"));
    let b = Up::new(&machine, scratch.join("b"));
    assert_ne!(a.port, b.port);
    for up in [&a, &b] {
        assert!(!up.folder.join("logs/build.log").exists(), "the reviewers share one executable");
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

/// Tries `up` on the ports `pick` gives, for a test Loft that mustn't come up: how many ports it tried, and what the
/// test fails with.
fn fails_up(machine: &Path, folder: PathBuf, mut pick: impl FnMut() -> u16) -> (usize, String) {
    let mut tried = 0;
    let up = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Up::on(machine, folder, || {
            tried += 1;
            pick()
        })
    }));
    match up {
        Ok(up) => {
            up.down();
            panic!("a test Loft came up on {}", up.port);
        }
        Err(e) => (tried, *e.downcast::<String>().unwrap()),
    }
}

#[test]
fn a_port_taken_before_up_is_left_for_another_five_at_most_and_any_other_failure_fails_at_once() {
    let machine = testdir::TempDir::new("kit-machine7");
    let scratch = testdir::TempDir::new("kit7");
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = other.local_addr().unwrap().port();

    let mut first = Some(taken);
    let up = Up::on(&machine, scratch.join("a"), || first.take().unwrap_or_else(free_port));
    assert_ne!(up.port, taken);
    assert_eq!(http(up.port, "GET", "/api/info", None).0, 200);
    up.down();

    let (tried, text) = fails_up(&machine, scratch.join("b"), || taken);
    assert_eq!(tried, 5, "{text}");
    assert!(text.contains(&format!("port {taken} is taken")), "{text}");

    // A folder that isn't a test Loft's: another port wouldn't help.
    std::fs::create_dir_all(scratch.join("c")).unwrap();
    std::fs::write(scratch.join("c/notes.txt"), "mine").unwrap();
    let (tried, text) = fails_up(&machine, scratch.join("c"), free_port);
    assert_eq!(tried, 1, "{text}");
    assert!(text.contains("isn't empty and isn't a test Loft"), "{text}");
}

/// Writes a script `up` runs as its Loft. A child process writes it, as `fake_program::write` does, so it can run on
/// Linux while other tests fork.
fn script(path: &Path, text: &str) {
    let out = Command::new("sh").args(["-c", "printf %s \"$2\" > \"$1\" && chmod +x \"$1\"", "sh"]).arg(path).arg(text).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Another process that takes a port while `up` runs: the port is its own from the start, so nobody else gets it, but
/// `up`'s first check finds it free, as it listens there only once `program`, which `up` is to run as its Loft or its
/// Vite, starts. That one then goes on as the real one.
struct Taker {
    process: std::process::Child,
    port: u16,
    program: PathBuf,
    /// Where `program` writes its pid.
    pid: PathBuf,
}

impl Taker {
    /// With its files in `dir`. It answers every request with a 200, or none when `answers` is false.
    fn new(dir: &Path, answers: bool) -> Self {
        Self::on("127.0.0.1", dir, answers, Path::new(LOFT))
    }

    /// The same on the address `host` (`::` is every address), its `program` going on as `real`.
    fn on(host: &str, dir: &Path, answers: bool, real: &Path) -> Self {
        let code = r#"
import os, socket, sys, time
folder, answers, host = sys.argv[1], sys.argv[2] == "true", sys.argv[3]
if host == "::" and socket.has_dualstack_ipv6():
    s = socket.socket(socket.AF_INET6)
    s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
else:
    s = socket.socket()
    host = "" if host == "::" else host
s.bind((host, 0))
print(s.getsockname()[1], flush=True)
while not os.path.exists(folder + "/starting"):
    time.sleep(0.02)
s.listen(16)
open(folder + "/taken", "w").close()
while True:
    if not answers:
        time.sleep(1)
        continue
    c, _ = s.accept()
    try:
        c.recv(65536)
        c.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
    except OSError:
        pass
    c.close()
"#;
        std::fs::create_dir_all(dir).unwrap();
        let (program, pid) = (dir.join("program"), dir.join("pid"));
        let (at, real) = (dir.display(), real.display());
        script(&program, &format!("#!/bin/sh\necho $$ > '{at}/pid'\n: > '{at}/starting'\nn=0\nwhile [ ! -e '{at}/taken' ] && [ $n -lt 300 ]; do sleep 0.1; n=$((n + 1)); done\nexec '{real}' \"$@\"\n"));
        let mut process = Command::new("python3").args(["-c", code]).arg(dir).arg(answers.to_string()).arg(host).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut port = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(process.stdout.take().unwrap()), &mut port).unwrap();
        Taker { process, port: port.trim().parse().unwrap(), program, pid }
    }
}

impl Drop for Taker {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// A port taken after `up` found it free and before its Loft opens it, by a process that answers as a Loft would and
/// by one that never answers: `up` says it's taken and stops what it started, not that process.
#[test]
fn a_port_taken_while_up_runs_is_told_and_leaves_no_process_and_a_folder_another_up_takes() {
    let machine = testdir::TempDir::new("kit-machine8");
    let scratch = testdir::TempDir::new("kit8");
    let scratch = scratch.canonicalize().unwrap();
    for answers in [true, false] {
        let mut taker = Taker::new(&scratch.join(format!("taker-{answers}")), answers);
        let folder = scratch.join(format!("loft-{answers}"));
        let (ok, text) = try_kit(&machine, &taker.program, &["up", folder.to_str().unwrap(), &taker.port.to_string(), "--no-build"]);
        let loft = std::fs::read_to_string(&taker.pid).unwrap_or_else(|e| panic!("up never started its Loft ({e}):\n{text}"));
        if ok {
            kit(&machine, &["down", folder.to_str().unwrap()]);
        }
        assert!(!ok, "up succeeded on a port another process has (it answers: {answers}):\n{text}");
        assert!(text.contains(&format!("port {} is taken", taker.port)), "{text}");
        assert!(!text.contains("didn't answer"), "{text}");

        assert_eq!(running(&folder, &[loft.trim().to_string()]), Vec::<String>::new(), "processes of the failed up left running");
        assert!(taker.process.try_wait().unwrap().is_none(), "up stopped the process that has the port");
        if answers {
            assert_eq!(http(taker.port, "GET", "/api/info", None), (200, "{}".to_string()));
        } else {
            assert!(TcpStream::connect(("127.0.0.1", taker.port)).is_ok());
        }

        let up = Up::new(&machine, folder);
        assert_ne!(up.port, taker.port);
        assert!(agents(up.port).iter().any(|a| a["name"] == "Dev"));
        up.down();
    }
}

/// A Loft that ends for its own reasons: `up` shows the end of its log, and what an earlier start left there (one that
/// opened its port, one that found it taken) doesn't count.
#[test]
fn a_loft_that_ends_for_another_reason_didnt_answer_and_its_log_is_shown() {
    let machine = testdir::TempDir::new("kit-machine9");
    let scratch = testdir::TempDir::new("kit9");
    let (folder, loft) = (scratch.join("a"), scratch.join("loft"));
    script(&loft, "#!/bin/sh\necho 'Error: the database is broken' >&2\nexit 1\n");
    std::fs::create_dir_all(folder.join("logs")).unwrap();
    std::fs::write(folder.join("test-loft"), "A test Loft").unwrap();
    std::fs::write(folder.join("logs/loft.log"), "loft listening on http://127.0.0.1:1\nError: Address already in use (os error 48)\n").unwrap();
    // A port no other process gets meanwhile: the taker's, which never listens as its own `program` never starts.
    let taker = Taker::new(&scratch.join("taker"), false);
    let port = taker.port;
    let (ok, text) = try_kit(&machine, &loft, &["up", folder.to_str().unwrap(), &port.to_string(), "--no-build"]);
    assert!(!ok, "{text}");
    assert!(text.contains("Error: the database is broken"), "{text}");
    assert!(text.contains(&format!("Loft didn't answer on port {port}")), "{text}");
    assert!(!text.contains("is taken"), "{text}");
    assert_eq!(running(&folder.canonicalize().unwrap(), &[]), Vec::<String>::new());
}

/// A checkout with this one's kit alone: no backend to build and no `frontend/node_modules`.
fn checkout(repo: &Path) {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("scripts");
    std::fs::create_dir_all(repo.join("scripts")).unwrap();
    let copied = Command::new("cp").arg("-R").args([scripts.join("test-loft.sh"), scripts.join("test-loft")]).arg(repo.join("scripts")).status().unwrap();
    assert!(copied.success());
}

/// Makes `vite` the Vite of the checkout at `repo`.
fn install_vite(repo: &Path, vite: &str) {
    let bin = repo.join("frontend/node_modules/.bin");
    std::fs::create_dir_all(&bin).unwrap();
    script(&bin.join("vite"), vite);
}

/// A checkout with this one's kit and `vite` as its frontend's Vite, so `up --web` needs no `node_modules`.
fn checkout_with(repo: &Path, vite: &str) {
    checkout(repo);
    install_vite(repo, vite);
}

/// What Vite does for `up`: it opens its port on every address and says it's ready, or says the port is in use and
/// ends. Its pages are its pid.
const FAKE_VITE: &str = r#"#!/usr/bin/env python3
import os, socket, sys
port = int(sys.argv[sys.argv.index("--port") + 1])
v6 = socket.has_dualstack_ipv6()
s = socket.socket(socket.AF_INET6 if v6 else socket.AF_INET)
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
if v6:
    s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
try:
    s.bind(("::" if v6 else "", port))
    s.listen(16)
except OSError:
    sys.exit(f"error when starting dev server:\nError: Port {port} is already in use\n    at Server.onError")
print("\n  VITE v6.4.5  ready in 165 ms\n", flush=True)
while True:
    c, _ = s.accept()
    try:
        c.recv(65536)
        page = str(os.getpid())
        c.sendall(f"HTTP/1.1 200 OK\r\nContent-Length: {len(page)}\r\nConnection: close\r\n\r\n{page}".encode())
    except OSError:
        pass
    c.close()
"#;

/// `up --web <web>` of the checkout at `repo`: Loft's port, whether it succeeded and what it said. Another process may
/// take Loft's port before Vite's turn comes: then it tries another, five at most.
fn up_web(repo: &Path, machine: &Path, folder: &Path, web: u16) -> (u16, bool, String) {
    let mut tries = 0;
    loop {
        let port = free_port();
        let args = ["up", folder.to_str().unwrap(), &port.to_string(), "--web", &web.to_string()];
        let (ok, text) = try_kit_of(repo, machine, Path::new(LOFT), &args);
        tries += 1;
        if ok || tries == 5 || !text.contains(&format!("port {port} is taken")) {
            return (port, ok, text);
        }
    }
}

/// The same on the first web port `pick` gives that no other process has, five at most: also the web's port.
fn up_free_web(repo: &Path, machine: &Path, folder: &Path, mut pick: impl FnMut() -> u16) -> (u16, u16, bool, String) {
    let mut tries = 0;
    loop {
        let web = pick();
        let (port, ok, text) = up_web(repo, machine, folder, web);
        tries += 1;
        if ok || tries == 5 || !text.contains(&format!("port {web} is taken")) {
            return (port, web, ok, text);
        }
    }
}

/// The web's port taken after `up` found it free and before its Vite opens it, by a process on every address, which
/// Vite says is in use, and by one on 127.0.0.1 alone, beside which a Mac lets Vite open it: `up` says it's taken and
/// stops all it started, not that process.
#[test]
fn a_web_port_taken_while_up_runs_is_told_and_leaves_no_process() {
    let machine = testdir::TempDir::new("kit-machine10");
    let scratch = testdir::TempDir::new("kit10");
    let scratch = scratch.canonicalize().unwrap();
    let vite = scratch.join("vite");
    script(&vite, FAKE_VITE);
    for (name, host) in [("every", "::"), ("loopback", "127.0.0.1")] {
        let mut taker = Taker::on(host, &scratch.join(format!("taker-{name}")), true, &vite);
        let (repo, folder) = (scratch.join(format!("repo-{name}")), scratch.join(format!("loft-{name}")));
        checkout_with(&repo, &format!("#!/bin/sh\nexec '{}' \"$@\"\n", taker.program.display()));
        let (port, ok, text) = up_web(&repo, &machine, &folder, taker.port);
        if ok {
            kit(&machine, &["down", folder.to_str().unwrap()]);
        }
        assert!(!ok, "up succeeded on a web port another process has on {host}:\n{text}");
        assert!(text.contains(&format!("port {} is taken", taker.port)), "{host}: {text}");
        assert!(!text.contains("didn't start"), "{host}: {text}");

        let pid = std::fs::read_to_string(&taker.pid).unwrap_or_else(|e| panic!("up never started its Vite ({e}):\n{text}"));
        assert_eq!(running(&folder, &[pid.trim().to_string()]), Vec::<String>::new(), "processes of the failed up left running");
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "its Loft still answers on {port}");
        assert!(taker.process.try_wait().unwrap().is_none(), "up stopped the process that has the port");
        assert_eq!(http(taker.port, "GET", "/", None), (200, "{}".to_string()));
    }
}

#[test]
fn the_web_port_up_shows_is_the_one_its_own_vite_opened() {
    let machine = testdir::TempDir::new("kit-machine11");
    let scratch = testdir::TempDir::new("kit11");
    let (repo, folder) = (scratch.join("repo"), scratch.join("a"));
    checkout_with(&repo, FAKE_VITE);
    let (port, web, ok, text) = up_free_web(&repo, &machine, &folder, free_port);
    assert!(ok, "{text}");
    let up = Up { machine: &machine, folder: folder.canonicalize().unwrap(), port };
    assert!(text.contains(&format!("web:      http://127.0.0.1:{web}\n")), "{text}");
    let vite = std::fs::read_to_string(up.folder.join("pids/web")).unwrap().lines().next().unwrap().to_string();
    assert_eq!(http(web, "GET", "/", None), (200, vite.clone()));
    up.down();
    assert_eq!(running(&up.folder, &[vite]), Vec::<String>::new());
}

/// A Vite that ends for its own reasons: `up` shows the end of its log without waiting out its 150 looks, and what an
/// earlier `up` left there (a Vite that was ready, one that found the port taken) doesn't count.
#[test]
fn a_vite_that_ends_for_another_reason_didnt_start_and_its_log_is_shown() {
    let machine = testdir::TempDir::new("kit-machine12");
    let scratch = testdir::TempDir::new("kit12");
    let (repo, folder, looks) = (scratch.join("repo"), scratch.join("a"), scratch.join("looks"));
    let at = looks.display();
    checkout_with(&repo, &format!("#!/bin/sh\necho 'Error: the config is broken' >&2\n: > '{at}'\nexit 1\n"));
    // The kit with a sleep that counts, once Vite ran: how long `up` waits doesn't depend on how busy the machine is.
    let kit_script = repo.join("scripts/test-loft.sh");
    let text = std::fs::read_to_string(&kit_script).unwrap();
    let counted = format!("set -euo pipefail\nsleep() {{ [ ! -e '{at}' ] || echo >> '{at}'; command sleep \"$@\"; }}\n");
    std::fs::write(&kit_script, text.replacen("set -euo pipefail\n", &counted, 1)).unwrap();
    std::fs::create_dir_all(folder.join("logs")).unwrap();
    std::fs::write(folder.join("test-loft"), "A test Loft").unwrap();
    let (port, web, ok, text) = up_free_web(&repo, &machine, &folder, || {
        let web = free_port();
        std::fs::write(folder.join("logs/web.log"), format!("  VITE v6.4.5  ready in 165 ms\nError: Port {web} is already in use\n")).unwrap();
        web
    });
    if ok {
        kit(&machine, &["down", folder.to_str().unwrap()]);
    }
    assert!(!ok, "{text}");
    assert!(text.contains("Error: the config is broken"), "{text}");
    assert!(text.contains(&format!("Vite didn't start on port {web}")), "{text}");
    assert!(!text.contains("is taken") && !text.contains("ready in"), "{text}");
    // `down` sleeps too, 51 times at most.
    let slept = std::fs::read_to_string(&looks).unwrap().lines().count();
    assert!(slept < 100, "up looked {slept} times for a Vite that had ended");
    assert_eq!(running(&folder.canonicalize().unwrap(), &[]), Vec::<String>::new());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "its Loft still answers on {port}");
}

/// A checkout with no Vite: `up --web` says so before it builds, makes or starts anything, and `up` alone needs none.
#[test]
fn up_web_without_a_vite_fails_before_it_builds_or_makes_anything() {
    let machine = testdir::TempDir::new("kit-machine13");
    let scratch = testdir::TempDir::new("kit13");
    let scratch = scratch.canonicalize().unwrap();
    let (repo, folder) = (scratch.join("repo"), scratch.join("a"));
    checkout(&repo);
    let (port, web) = (free_port(), free_port());
    let (at, web_at) = (port.to_string(), web.to_string());
    let args = ["up", folder.to_str().unwrap(), &at, "--web", &web_at];
    // No binary given, so `up` would build this checkout's backend, which fails as it has none.
    let (ok, text) = try_kit_of(&repo, &machine, Path::new(""), &args);
    assert!(!ok, "{text}");
    assert!(text.contains("no Vite in frontend/node_modules: run pnpm install in frontend"), "{text}");
    assert!(!text.contains("building the backend"), "{text}");
    assert!(!folder.exists(), "the failed up made its folder: {:?}", listing(&folder));
    assert_eq!(running(&folder, &[]), Vec::<String>::new());

    // The same command once Vite is there. Another process may have a port for a moment: five tries at most.
    install_vite(&repo, FAKE_VITE);
    let mut tries = 0;
    let (ok, text) = loop {
        let (ok, text) = try_kit_of(&repo, &machine, Path::new(LOFT), &args);
        tries += 1;
        if ok || tries == 5 || !text.contains("is taken") {
            break (ok, text);
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    assert!(ok, "{text}");
    let up = Up { machine: &machine, folder, port };
    assert_eq!(http(port, "GET", "/api/info", None).0, 200);
    assert_eq!(http(web, "GET", "/", None).0, 200);
    up.down();
}

#[test]
fn up_without_web_needs_no_vite() {
    let machine = testdir::TempDir::new("kit-machine14");
    let scratch = testdir::TempDir::new("kit14");
    let (repo, folder) = (scratch.join("repo"), scratch.join("a"));
    checkout(&repo);
    let mut tries = 0;
    let (port, ok, text) = loop {
        let port = free_port();
        let (ok, text) = try_kit_of(&repo, &machine, Path::new(LOFT), &["up", folder.to_str().unwrap(), &port.to_string()]);
        tries += 1;
        if ok || tries == 5 || !text.contains(&format!("port {port} is taken")) {
            break (port, ok, text);
        }
    };
    assert!(ok, "{text}");
    let up = Up { machine: &machine, folder: folder.canonicalize().unwrap(), port };
    assert_eq!(http(port, "GET", "/api/info", None).0, 200);
    up.down();
}

/// A Loft that comes up, has no agents and refuses every new one.
const NO_DEV_LOFT: &str = r#"#!/usr/bin/env python3
import os
from http.server import BaseHTTPRequestHandler, HTTPServer

class Handler(BaseHTTPRequestHandler):
    def answer(self, status, body):
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        self.answer(200, b"[]")
    def do_POST(self):
        self.answer(400, b"no new agents")

try:
    server = HTTPServer(("127.0.0.1", int(os.environ["LOFT_PORT"])), Handler)
except OSError:
    raise SystemExit("Error: Address already in use")
print("loft listening on it", flush=True)
server.serve_forever()
"#;

/// A Loft that refuses the Dev: `up` says so and stops that Loft and the fake GitHub, so another `up` takes the same
/// folder and port with no `down` between.
#[test]
fn a_dev_that_cant_be_added_is_told_and_leaves_no_process() {
    let machine = testdir::TempDir::new("kit-machine15");
    let scratch = testdir::TempDir::new("kit15");
    let scratch = scratch.canonicalize().unwrap();
    let (folder, loft) = (scratch.join("a"), scratch.join("loft"));
    script(&loft, NO_DEV_LOFT);
    // Each port the last `up` tries is one that `up` just failed on this way.
    let up = Up::on(&machine, folder.clone(), || {
        let mut tries = 0;
        let (port, ok, text) = loop {
            let port = free_port();
            let (ok, text) = try_kit(&machine, &loft, &["up", folder.to_str().unwrap(), &port.to_string()]);
            tries += 1;
            if ok || tries == 5 || !text.contains(&format!("port {port} is taken")) {
                break (port, ok, text);
            }
        };
        let github: u16 = std::fs::read_to_string(folder.join("github/port")).unwrap().trim().parse().unwrap();
        let left = running(&folder, &[]);
        let answering: Vec<u16> = [port, github].into_iter().filter(|p| TcpStream::connect(("127.0.0.1", *p)).is_ok()).collect();
        if ok || !left.is_empty() || !answering.is_empty() {
            kit(&machine, &["down", folder.to_str().unwrap()]);
        }
        assert!(!ok, "up succeeded without its Dev:\n{text}");
        assert!(text.contains("couldn't add the Dev agent"), "{text}");
        assert_eq!(left, Vec::<String>::new(), "processes of the failed up left running");
        assert_eq!(answering, Vec::<u16>::new(), "Loft (port {port}) or the fake GitHub (port {github}) still answers");
        port
    });
    assert!(agents(up.port).iter().any(|a| a["name"] == "Dev"));
    up.down();
}

/// #1344: the line Settings › Heavy jobs gives, pasted in a Terminal whose home is another folder: the script asks, shows the
/// code Loft shows, and once allowed installs the program and starts it in helper mode, a second real Loft program.
/// `launchctl` is a fake that starts what the service's file says, so nothing is installed on this Mac.
#[cfg(target_os = "macos")]
#[test]
fn a_helper_mac_is_approved_by_its_code_then_runs_loft_in_helper_mode_and_reconnects() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::fs::PermissionsExt;

    /// The helper, stopped when the test ends, even when it fails.
    struct Helper(PathBuf);
    impl Drop for Helper {
        fn drop(&mut self) {
            if let Ok(pid) = std::fs::read_to_string(&self.0) {
                let _ = Command::new("kill").arg(pid.trim()).status();
            }
        }
    }

    let machine = testdir::TempDir::new("kit-helper");
    std::fs::create_dir_all(machine.join(".local/share/loft")).unwrap();
    let scratch = testdir::TempDir::new("kit-helper-lofts");
    let up = Up::new(&machine, scratch.join("main"));
    let port = up.port;

    let home = scratch.join("attic");
    let bin = scratch.join("bin");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let service = "#!/bin/sh\necho \"$1 $2\" >> \"$HOME/launchctl\"\n[ \"$1\" = print ] && exit 1\n[ \"$1\" = bootout ] && { [ -f \"$HOME/pid\" ] && kill $(cat \"$HOME/pid\"); exit; }\n[ \"$1\" = bootstrap ] || exit 0\nat() { plutil -extract \"$1\" raw \"$plist\"; }\nplist=$3\n\"$(at ProgramArguments.0)\" \"$(at ProgramArguments.1)\" \"$(at ProgramArguments.2)\" >> \"$(at StandardOutPath)\" 2>&1 < /dev/null &\necho $! > \"$HOME/pid\"\n";
    std::fs::write(bin.join("launchctl"), service).unwrap();
    std::fs::set_permissions(bin.join("launchctl"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let _helper = Helper(home.join("pid"));

    let lines = json(port, "GET", "/api/helper-macs/line", None);
    assert_eq!(lines["windows"], format!("irm http://127.0.0.1:{port}/helper/windows | iex"));
    let line = lines["line"].as_str().unwrap().to_string();
    assert_eq!(line, format!("curl -fsSL http://127.0.0.1:{port}/helper/install | sh"));
    let mut terminal = Command::new("sh")
        .args(["-c", &format!("{line} 2>&1")])
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display()))
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(terminal.stdout.take().unwrap()).lines().map(Result::unwrap);
    let is_code = |l: &String| l.trim().len() == 7 && l.trim().replace(' ', "").bytes().all(|b| b.is_ascii_digit());
    let code = said.by_ref().find(is_code).expect("the Terminal shows a code");

    let view = || json(port, "GET", "/api/heavy-jobs", None);
    let ask = view()["asks"][0].clone();
    assert_eq!((ask["code"].as_str(), ask["state"].as_str()), (Some(code.trim()), Some("waiting")));
    let folder = home.join(".local/share/loft-helper");
    assert!(!folder.exists(), "nothing is installed before Allow");
    json(port, "POST", &format!("/api/helper-macs/asks/{}", ask["id"].as_str().unwrap()), Some(serde_json::json!({ "allow": true })));
    let rest: Vec<String> = said.collect();
    assert!(terminal.wait().unwrap().success(), "{rest:?}");
    assert!(rest.last().unwrap().starts_with("This Mac is now a Helper Mac."), "{rest:?}");
    assert_eq!(view()["helpers"][0]["state"], "online", "it says so once the helper has called");

    // The same program, and a key only its user reads, which Loft doesn't keep. The helper that called made used.json.
    assert_eq!(listing(&folder), ["key", "loft", "url", "used.json"].map(PathBuf::from));
    assert_eq!(std::fs::metadata(folder.join("loft")).unwrap().len(), std::fs::metadata(LOFT).unwrap().len());
    assert_eq!(std::fs::metadata(folder.join("key")).unwrap().permissions().mode() & 0o777, 0o600);
    let key = std::fs::read_to_string(folder.join("key")).unwrap().trim().to_string();
    assert_eq!(key.len(), 64);
    for f in listing(&up.folder.join("root")).iter().map(|f| up.folder.join("root").join(f)).filter(|f| f.is_file()) {
        let bytes = std::fs::read(&f).unwrap_or_default();
        assert!(!bytes.windows(key.len()).any(|w| w == key.as_bytes()), "the key is in {}", f.display());
    }

    // It calls the Loft in charge, and listens on nothing.
    let log = || std::fs::read_to_string(home.join("Library/Logs/loft-helper.log")).unwrap_or_default();
    wait_for("the helper to connect", || log().contains("connected to"));
    let mac = view()["helpers"][0].clone();
    assert_eq!((mac["state"].as_str(), mac["at_once"].as_i64()), (Some("online"), Some(1)), "{mac}");
    let pid = std::fs::read_to_string(home.join("pid")).unwrap();
    let ports = Command::new("/usr/sbin/lsof").args(["-nP", "-a", "-p", pid.trim(), "-iTCP", "-sTCP:LISTEN"]).output().unwrap();
    assert!(ports.stdout.is_empty(), "{}", String::from_utf8_lossy(&ports.stdout));
    let files = listing(&home);
    assert!(!files.iter().any(|f| f.to_string_lossy().contains(".db") || f.ends_with("agent-local-storage")), "no data of a Loft of its own: {files:?}");
    // Its service starts at login, and again if it ends.
    let plist = home.join("Library/LaunchAgents/dev.loft.helper.plist");
    for key in ["RunAtLoad", "KeepAlive"] {
        let out = Command::new("/usr/bin/plutil").args(["-extract", key, "raw"]).arg(&plist).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "true", "{key}");
    }

    // The Loft in charge stops and comes back: the helper reconnects by itself.
    up.down();
    wait_for("the helper to notice", || log().contains("can't reach"));
    let up = Up::on(&machine, up.folder.clone(), || port);
    wait_for("the helper to reconnect", || json(port, "GET", "/api/heavy-jobs", None)["helpers"][0]["state"] == "online");

    // Removed on the page, it deletes all the script made, with its service. What the user has there stays.
    let made = |all: &[PathBuf]| all.iter().filter(|f| home.join(f).is_file() && f.to_string_lossy().contains("oft") && !f.starts_with("bin")).cloned().collect::<Vec<_>>();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("bin/blender"), "installed by an agent").unwrap();
    let id = view()["helpers"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(made(&listing(&home)).len(), 6, "the program, key, url, used.json, service and log: {:?}", listing(&home));
    std::fs::remove_file(home.join("launchctl")).unwrap();
    json(port, "DELETE", &format!("/api/helper-macs/{id}"), None);
    let calls = || std::fs::read_to_string(home.join("launchctl")).unwrap_or_default();
    wait_for("the service to go", || calls().starts_with("bootout gui/") && calls().trim().ends_with("/dev.loft.helper"));
    assert!(!folder.exists() && !plist.exists(), "{:?}", listing(&home));
    assert_eq!(made(&listing(&home)), Vec::<PathBuf>::new());
    assert!(home.join("bin/blender").exists());

    // The line of the page does the same in that Mac's Terminal, with Loft gone.
    std::fs::create_dir_all(folder.join("workspaces/a")).unwrap();
    std::fs::copy(LOFT, folder.join("loft")).unwrap();
    std::fs::write(&plist, "").unwrap();
    let line = view()["remove_line"].as_str().unwrap().to_string();
    up.down();
    let paste = || Command::new("sh").args(["-c", &line]).env("HOME", &home).env("PATH", format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", bin.display())).output().unwrap();
    let out = paste();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).starts_with("Loft's helper was removed from this Mac."), "{out:?}");
    assert!(!folder.exists() && !plist.exists());
    assert!(home.join("bin/blender").exists());
}
