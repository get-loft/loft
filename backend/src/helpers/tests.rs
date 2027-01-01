use std::sync::Arc;

use serde_json::{Value, json};

use super::*;

const FORM: &str = "application/x-www-form-urlencoded";

struct Loft {
    st: AppState,
    base: String,
    http: reqwest::Client,
}

/// This Loft's own API and the one Helper Macs call, served as main.rs does, with codes that last `lasts`.
async fn loft(lasts: Duration) -> Loft {
    let mut st = crate::tasks::tests::state();
    st.helpers = Arc::new(Helpers { lasts, ..Default::default() });
    let api = Router::new()
        .route("/heavy-jobs", get(crate::heavy::list_route))
        .route("/needs-you", get(crate::needs_you::list))
        .route("/needs-you/{id}/dismiss", post(crate::needs_you::dismiss_item))
        .route("/helper-macs/asks/{id}", post(answer_route))
        .route("/helper-macs/{id}", axum::routing::put(put_route).delete(remove_route));
    let router = Router::new().nest("/api", api).nest("/helper", routes(&st)).with_state(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Loft { st, base, http: reqwest::Client::new() }
}

impl Loft {
    async fn get(&self, path: &str) -> Value {
        self.http.get(format!("{}/api{path}", self.base)).send().await.unwrap().json().await.unwrap()
    }

    /// A Mac called `name` asks, as the script does.
    async fn ask(&self, name: &str, key: &str) -> reqwest::Response {
        self.ask_with(key, format!("name={}", name.replace(' ', "+"))).await
    }

    /// The same with the whole form.
    async fn ask_with(&self, key: &str, form: String) -> reqwest::Response {
        // Its answer stays open, so its connection is never one of `http`'s: that client's pool sometimes gave it to the
        // next request too, which then waited forever for this answer to end.
        let own = reqwest::Client::builder().pool_max_idle_per_host(0).build().unwrap();
        own.post(format!("{}/helper/ask", self.base)).bearer_auth(key).header("content-type", FORM).body(form).send().await.unwrap()
    }

    /// The answer to the request of the Mac called `name`: the status.
    async fn answer(&self, name: &str, allow: bool) -> u16 {
        let view = self.get("/heavy-jobs").await;
        let id = view["asks"].as_array().unwrap().iter().rev().find(|a| a["name"] == name).unwrap()["id"].as_str().unwrap().to_string();
        self.http.post(format!("{}/api/helper-macs/asks/{id}", self.base)).json(&json!({ "allow": allow })).send().await.unwrap().status().as_u16()
    }

    /// Adds a Helper Mac; its key.
    async fn add(&self, name: &str, key: &str) -> String {
        let mut open = self.ask(name, key).await;
        line(&mut open).await;
        assert_eq!(self.answer(name, true).await, 200);
        line(&mut open).await.strip_prefix("key ").unwrap().to_string()
    }

    async fn hello(&self, key: Option<&str>, version: &str) -> u16 {
        let req = self.http.post(format!("{}/helper/hello", self.base)).json(&json!({ "version": version }));
        let req = if let Some(k) = key { req.bearer_auth(k) } else { req };
        req.send().await.unwrap().status().as_u16()
    }

    async fn items(&self) -> Vec<Value> {
        self.get("/needs-you").await["items"].as_array().unwrap().iter().filter(|i| i["type"] == ITEM).cloned().collect()
    }

    /// (name, state) of each Helper Mac.
    async fn macs(&self) -> Vec<(String, String)> {
        self.get("/heavy-jobs").await["helpers"].as_array().unwrap().iter().map(|m| (m["name"].as_str().unwrap().into(), m["state"].as_str().unwrap().into())).collect()
    }

    /// Until the last request listed is `state`.
    async fn ends(&self, state: &str) {
        for _ in 0..500 {
            if self.get("/heavy-jobs").await["asks"].as_array().unwrap().last().is_some_and(|a| a["state"] == state) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the request isn't {state}: {}", self.get("/heavy-jobs").await["asks"]);
    }
}

/// The next line of an open answer.
async fn line(open: &mut reqwest::Response) -> String {
    let chunk = tokio::time::timeout(Duration::from_secs(20), open.chunk()).await.expect("no line").unwrap().expect("the answer ended");
    String::from_utf8_lossy(&chunk).trim_end().to_string()
}

/// As if `later` had passed since the Helper Macs last called.
pub(crate) fn later(st: &AppState, later: Duration) {
    look(st, Instant::now() + later);
}

/// As if this Loft had been updated to `version`, whose program is `program`. An update that failed is tried again after
/// `retry`.
pub(crate) fn becomes(st: &AppState, version: &str, program: &Path, retry: Duration) {
    let mut h = st.helpers.lock();
    (h.version, h.program, h.retry) = (version.into(), program.into(), retry);
}

/// This Loft's own version has `program`, also for Linux computers.
pub(crate) fn gives(st: &AppState, program: &Path) {
    // Whole at once, as the real script: Loft may look meanwhile.
    let script = st.cfg.storage_dir.with_file_name("build-linux.sh");
    std::fs::write(&script, format!("mkdir -p \"$1\" && cp '{}' \"$1/new\" && mv \"$1/new\" \"$1/loft-$2\"\n", program.display())).unwrap();
    let mut h = st.helpers.lock();
    (h.program, h.linux.script) = (program.into(), Some(script));
}

const LONG: Duration = Duration::from_secs(120);

#[tokio::test(flavor = "multi_thread")]
async fn both_sides_show_the_same_code_and_allow_gives_that_mac_a_key_loft_keeps_only_the_hash_of() {
    let l = loft(LONG).await;
    let mut open = l.ask("Attic MacBook", "").await;
    let code = line(&mut open).await.strip_prefix("code ").unwrap().to_string();
    assert!(code.len() == 7 && code.replace(' ', "").bytes().all(|b| b.is_ascii_digit()), "{code}");
    let ask = l.get("/heavy-jobs").await["asks"][0].clone();
    assert_eq!((&ask["name"], &ask["state"], &ask["code"]), (&json!("Attic MacBook"), &json!("waiting"), &json!(code)));
    assert!((110..=120).contains(&ask["expires_in"].as_u64().unwrap()), "{ask}");

    // The Needs you item every app draws: the code whole, and Allow and Deny as requests they send as given.
    let item = l.items().await[0].clone();
    assert_eq!((&item["title"], &item["text"]), (&json!("Attic MacBook asks to be a Helper Mac"), &json!(code)));
    assert_eq!(item["reason"], "Allow only if the Terminal on that Mac shows this code. Heavy jobs run there as you, with your full access on that Mac.");
    let actions = item["actions"].as_array().unwrap();
    assert_eq!(actions.iter().map(|a| a["label"].as_str().unwrap()).collect::<Vec<_>>(), ["Allow", "Deny", "Open Heavy jobs"]);
    assert!(actions[2]["target"]["url"].as_str().unwrap().ends_with("/settings/heavy"));
    let id = item["id"].as_str().unwrap();
    assert_eq!(l.http.post(format!("{}/api/needs-you/{id}/dismiss", l.base)).send().await.unwrap().status(), 400, "only an answer takes it off");

    let sent = l.http.post(format!("{}{}", l.base, actions[0]["path"].as_str().unwrap())).json(&actions[0]["body"]).send().await.unwrap();
    assert_eq!(sent.status(), 200);
    let key = line(&mut open).await.strip_prefix("key ").unwrap().to_string();
    assert_eq!(open.chunk().await.unwrap(), None, "its answer ends");
    assert_eq!(key.len(), 64);
    assert!(l.st.db.helper_mac_with(&key).unwrap().is_none() && l.st.db.helper_mac_with(&hash(&key)).unwrap().is_some(), "only the hash is kept");
    let view = l.get("/heavy-jobs").await;
    assert!(!view.to_string().contains(&key) && !view.to_string().contains(&hash(&key)), "never shown");
    assert_eq!((view["asks"][0]["state"].clone(), view["asks"][0]["code"].clone()), (json!("allowed"), Value::Null));
    assert_eq!(l.macs().await, [("Attic MacBook".to_string(), "joining".to_string())], "online only once it calls");
    assert!(l.items().await.is_empty(), "answered in one place, it goes from the other");
    assert_eq!(l.answer("Attic MacBook", false).await, 409, "answered once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_denied_an_expired_and_an_abandoned_request_give_no_key_and_leave_needs_you() {
    let l = loft(LONG).await;
    let mut open = l.ask("Attic", "").await;
    line(&mut open).await;
    assert_eq!(l.answer("Attic", false).await, 200);
    assert_eq!(line(&mut open).await, "refused Loft's user didn't allow this computer.");
    assert!(l.items().await.is_empty());
    // Ctrl-C in its Terminal.
    let mut open = l.ask("Attic", "").await;
    line(&mut open).await;
    drop(open);
    l.ends("left").await;
    assert!(l.items().await.is_empty());
    assert_eq!(l.answer("Attic", true).await, 409);
    assert!(l.macs().await.is_empty());

    let l = loft(Duration::from_millis(300)).await;
    let mut open = l.ask("Attic", "").await;
    line(&mut open).await;
    assert!(line(&mut open).await.starts_with("refused The code expired"));
    l.ends("expired").await;
    assert!(l.items().await.is_empty());
    assert_eq!(l.answer("Attic", true).await, 409, "an expired code can't be allowed");
    assert!(l.macs().await.is_empty());
}

#[test]
fn a_code_lasts_2_minutes() {
    assert_eq!(Helpers::default().lasts, Duration::from_secs(120));
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_3_macs_wait_at_once_and_10_ask_in_10_minutes() {
    let l = loft(LONG).await;
    let mut open = vec![];
    for n in 0..3 {
        open.push(l.ask(&format!("Mac {n}"), "").await);
    }
    let r = l.ask("One more", "").await;
    assert_eq!(r.status(), 429);
    assert!(r.text().await.unwrap().starts_with("refused Too many computers asked"));
    for n in 0..3 {
        assert_eq!(l.answer(&format!("Mac {n}"), false).await, 200);
    }
    for n in 3..10 {
        let asked = l.ask(&format!("Mac {n}"), "").await;
        assert_eq!(asked.status(), 200, "{n}");
        assert_eq!(l.answer(&format!("Mac {n}"), false).await, 200);
    }
    assert_eq!(l.ask("The 11th", "").await.status(), 429, "with none waiting");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_route_but_the_script_and_the_one_that_asks_needs_a_key() {
    let l = loft(LONG).await;
    let key = l.add("Attic", "").await;
    let hashed = hash(&key);
    let program = format!("{}/helper/program", l.base);
    for wrong in [None, Some(""), Some("nope"), Some(hashed.as_str())] {
        assert_eq!(l.hello(wrong, "x").await, 401, "{wrong:?}");
        let req = l.http.get(&program);
        assert_eq!(if let Some(k) = wrong { req.bearer_auth(k) } else { req }.send().await.unwrap().status(), 401, "{wrong:?}");
    }
    assert_eq!(l.hello(Some(&key), BUILT_FROM).await, 200);
    let sent = l.http.get(&program).bearer_auth(&key).send().await.unwrap();
    assert_eq!((sent.status().as_u16(), sent.content_length()), (200, Some(std::fs::metadata(std::env::current_exe().unwrap()).unwrap().len())), "the program this Loft runs");
    let sum = sent.headers()[CHECKSUM].to_str().unwrap().to_string();
    assert_eq!(sum, sha256(&sent.bytes().await.unwrap()));
    // A web page can't ask in the user's name, nor one rebound to this Mac.
    let ask = || l.http.post(format!("{}/helper/ask", l.base)).header("content-type", FORM).body("name=x");
    assert_eq!(ask().header("sec-fetch-site", "cross-site").send().await.unwrap().status(), 403);
    assert_eq!(ask().header("host", "evil.example").send().await.unwrap().status(), 403);

    // The line pasted again on the same Mac: the same Helper Mac, with its number and a new key.
    let id = l.get("/heavy-jobs").await["helpers"][0]["id"].as_str().unwrap().to_string();
    l.st.db.set_helper_mac_at_once(&id, 4).unwrap();
    let again = l.add("Attic renamed", &key).await;
    assert_eq!((l.hello(Some(&key), "x").await, l.hello(Some(&again), BUILT_FROM).await), (401, 200));
    let macs = l.get("/heavy-jobs").await["helpers"].clone();
    assert_eq!((macs.as_array().unwrap().len(), &macs[0]["name"], &macs[0]["at_once"]), (1, &json!("Attic renamed"), &json!(4)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_mac_shows_whether_it_is_online_and_runs_1_job_at_once_until_changed() {
    let l = loft(LONG).await;
    let key = l.add("Attic", "").await;
    let state = async || l.macs().await[0].1.clone();
    assert_eq!(l.hello(Some(&key), BUILT_FROM).await, 200);
    assert_eq!(state().await, "online");
    assert_eq!(l.hello(Some(&key), "another version").await, 200);
    assert_eq!(state().await, "updating");
    // It calls every 10 seconds: one call missed isn't offline yet.
    let mut events = l.st.events.subscribe();
    look(&l.st, Instant::now() + Duration::from_secs(20));
    assert_eq!(state().await, "updating");
    look(&l.st, Instant::now() + Duration::from_secs(31));
    assert_eq!(state().await, "offline");
    assert!(matches!(events.try_recv(), Ok(Event::HeavyJobs)), "clients read it again");
    assert_eq!(l.hello(Some(&key), BUILT_FROM).await, 200);
    assert_eq!(state().await, "online", "back by itself");

    let mac = l.get("/heavy-jobs").await["helpers"][0].clone();
    assert_eq!(mac["at_once"], 1);
    let put = async |id: &str, n: Value| l.http.put(format!("{}/api/helper-macs/{id}", l.base)).json(&json!({ "at_once": n })).send().await.unwrap().status().as_u16();
    let id = mac["id"].as_str().unwrap();
    for refused in [json!(0), json!(17), json!(1.5), json!("2"), Value::Null] {
        assert_eq!(put(id, refused.clone()).await, 400, "{refused}");
    }
    assert_eq!((put(id, json!(16)).await, put("nobody", json!(2)).await), (200, 404));
    assert_eq!(l.get("/heavy-jobs").await["helpers"][0]["at_once"], 16);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_mac_was_last_seen_when_it_last_called_not_when_it_was_allowed() {
    let l = loft(LONG).await;
    // As a Loft that just started, too: all it knows is what the last one saved.
    let shown = async || {
        let mac = l.get("/heavy-jobs").await["helpers"][0].clone();
        assert_eq!(json!(l.st.db.helper_macs().unwrap()[0].last_seen_at), mac["last_seen_at"], "saved");
        (mac["state"].as_str().unwrap().to_string(), mac["last_seen_at"].clone())
    };
    let key = l.add("Attic", "").await;
    assert_eq!(shown().await, ("joining".into(), Value::Null));
    later(&l.st, INSTALLS);
    assert_eq!(shown().await, ("offline".into(), Value::Null));
    let key = l.add("Attic", &key).await;
    later(&l.st, INSTALLS);
    assert_eq!(shown().await, ("offline".into(), Value::Null), "allowed twice, it still never called");

    // The first call is saved at once, the next ones only now and then.
    assert_eq!(l.hello(Some(&key), BUILT_FROM).await, 200);
    assert_eq!(l.hello(Some(&key), BUILT_FROM).await, 200);
    let called = l.get("/heavy-jobs").await["helpers"][0]["last_seen_at"].clone();
    // Allowed again while it is online, and it never calls with its new key.
    l.add("Attic", &key).await;
    assert_eq!(shown().await, ("joining".into(), called.clone()));
    later(&l.st, INSTALLS);
    assert_eq!(shown().await, ("offline".into(), called));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_mac_with_another_version_is_told_to_update_between_jobs_and_again_later_when_it_failed() {
    let l = loft(LONG).await;
    let key = l.add("Attic", "").await;
    let hello = async |more: Value| {
        let mut body = json!({ "version": "old", "jobs": [] });
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let r = l.http.post(format!("{}/helper/hello", l.base)).bearer_auth(&key).json(&body).send().await.unwrap();
        r.json::<Value>().await.unwrap()["update"].clone()
    };
    let program = crate::testdir::TempDir::new("helper-program").join("loft");
    becomes(&l.st, "new", &program, Duration::from_millis(300));
    assert_eq!(hello(json!({})).await, "new");
    assert_eq!(hello(json!({ "jobs": ["a"] })).await, Value::Null, "its job ends first");
    assert_eq!(hello(json!({ "version": "new" })).await, Value::Null);
    assert!(ready(&l.st).len() == 1);
    assert_eq!(hello(json!({})).await, "new");
    assert!(ready(&l.st).is_empty(), "no job until the versions match");

    let error = async || l.get("/heavy-jobs").await["helpers"][0]["update_error"].clone();
    assert_eq!(error().await, Value::Null);
    let mut events = l.st.events.subscribe();
    assert_eq!(hello(json!({ "failed": "no\nspace" })).await, Value::Null, "not at once");
    assert!(matches!(events.try_recv(), Ok(Event::HeavyJobs)), "clients read it again");
    assert_eq!((error().await, l.macs().await[0].1.as_str()), (json!("nospace"), "updating"));
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(hello(json!({})).await, "new", "again later");
    assert_eq!(hello(json!({ "version": "new" })).await, Value::Null);
    assert_eq!((error().await, l.macs().await[0].1.as_str()), (Value::Null, "online"));

    // A newer build waits on disk for this Loft to restart: its program may be that one already.
    let mut st = l.st.clone();
    st.helpers = Arc::new(Helpers { started: SystemTime::UNIX_EPOCH, ..Default::default() });
    let mac = st.db.helper_macs().unwrap().remove(0);
    st.helpers.lock().online.insert(mac.id.clone(), Seen { until: Instant::now() + LONG, at: now(), saved: Instant::now(), version: "old".into(), called: true, failed: None });
    assert_eq!(update_to(&st, &mac), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_mac_s_key_opens_nothing_and_it_is_told_and_the_line_pasted_there_again_makes_a_new_one() {
    let l = loft(LONG).await;
    let (key, other) = (l.add("Attic", "").await, l.add("Cellar", "").await);
    let id = l.get("/heavy-jobs").await["helpers"][0]["id"].as_str().unwrap().to_string();
    let send = async |id: &str, method: reqwest::Method, body: Value| l.http.request(method, format!("{}/api/helper-macs/{id}", l.base)).json(&body).send().await.unwrap().status().as_u16();
    for (body, expected) in [(json!({ "paused": 1 }), 400), (json!({ "paused": null }), 400), (json!({ "paused": true }), 200)] {
        assert_eq!(send(&id, reqwest::Method::PUT, body.clone()).await, expected, "{body}");
    }
    assert_eq!(send("nobody", reqwest::Method::PUT, json!({ "paused": true })).await, 404);
    assert_eq!(l.hello(Some(&key), BUILT_FROM).await, 200, "a paused one still calls");
    let mac = l.get("/heavy-jobs").await["helpers"][0].clone();
    assert_eq!((&mac["paused"], &mac["state"], ready(&l.st).len()), (&json!(true), &json!("online"), 0));

    assert_eq!((send(&id, reqwest::Method::DELETE, Value::Null).await, send(&id, reqwest::Method::DELETE, Value::Null).await), (200, 404));
    assert_eq!(l.macs().await.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["Cellar"]);
    for (method, path) in [("POST", "hello"), ("GET", "program"), ("GET", "jobs/x"), ("POST", "jobs/x/files"), ("POST", "jobs/x/end/0")] {
        let r = l.http.request(method.parse().unwrap(), format!("{}/helper/{path}", l.base)).bearer_auth(&key).json(&json!({ "version": BUILT_FROM })).send().await.unwrap();
        assert_eq!(r.status(), 410, "{path}");
    }
    assert_eq!((l.hello(Some("nope"), BUILT_FROM).await, l.hello(Some(&other), BUILT_FROM).await), (401, 200));
    let again = l.add("Attic", &key).await;
    assert_eq!((l.hello(Some(&key), BUILT_FROM).await, l.hello(Some(&again), BUILT_FROM).await), (410, 200));
    let new = l.get("/heavy-jobs").await["helpers"][1].clone();
    assert!(new["id"] != json!(id) && new["paused"] == false, "{new}");
}

#[test]
fn an_update_that_failed_is_tried_again_after_5_minutes() {
    assert_eq!(Helpers::default().lock().retry, Duration::from_secs(300));
}

#[test]
fn a_mac_s_name_is_one_short_line() {
    assert_eq!(clean_name("  Attic\nMacBook\u{202e} "), "AtticMacBook");
    assert_eq!(clean_name("Zoë’s Mac"), "Zoë’s Mac");
    assert_eq!(clean_name(" \n"), "A computer");
    assert_eq!(clean_name(&"x".repeat(500)).len(), 60);
}

/// Runs the script on a computer whose `uname` answers `os` and `arch`, and whose user has a systemd when `systemd`, with an
/// empty home: its exit code, what it says, and whether it left no file or folder of Loft's in the home.
#[cfg(unix)]
fn paste(address: Option<&str>, os: &str, arch: &str, systemd: bool) -> (i32, String, bool) {
    let (out, empty) = pasted(address, os, arch, systemd);
    (out.status.code().unwrap(), String::from_utf8_lossy(&out.stderr).trim().to_string(), empty)
}

#[cfg(unix)]
fn pasted(address: Option<&str>, os: &str, arch: &str, systemd: bool) -> (std::process::Output, bool) {
    use std::os::unix::fs::PermissionsExt;
    let home = crate::testdir::TempDir::new("helper-home");
    let bin = crate::testdir::TempDir::new("helper-bin");
    for (name, body) in [("uname", format!("[ \"$1\" = -s ] && echo {os} || echo {arch}")), ("systemctl", format!("{systemd}")), ("loginctl", "false".into()), ("id", "[ \"$1\" = -un ] && echo loft-test-nobody || exec /usr/bin/id \"$@\"".into()), ("sleep", "exec /bin/sleep 0.01".into()), ("sysctl", format!("[ {arch} = arm64 ] && echo 1 || echo 0"))] {
        std::fs::write(bin.join(name), format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:/usr/bin:/bin:/usr/sbin", bin.display());
    let out = crate::sys::command("sh").arg("-c").arg(script(address.map(String::from))).env("HOME", &*home).env("PATH", path).output().unwrap();
    let left = crate::sys::command("find").arg(&*home).args(["-mindepth", "1", "!", "-name", ".local", "!", "-name", "share"]).output().unwrap();
    (out, left.status.success() && left.stdout.is_empty())
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_linux_computer_whose_helper_does_not_reach_loft_is_told_so_and_how_to_have_it_start_with_the_computer() {
    let l = loft(LONG).await;
    let dir = crate::testdir::TempDir::new("helper-program");
    std::fs::write(dir.join("loft"), "#!/bin/sh\n").unwrap();
    gives(&l.st, &dir.join("loft"));
    let url = l.base.clone();
    // Its systemd starts nothing, so nobody calls, and it doesn't let the user linger: a made-up one, as this computer's may.
    let pasted = tokio::task::spawn_blocking(move || pasted(Some(&url), "Linux", "x86_64", true));
    l.ends("waiting").await;
    assert_eq!(l.answer("x86_64", true).await, 200);
    let (out, empty) = pasted.await.unwrap();
    let (said, why) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.code() == Some(21) && !empty && why.contains("Loft's helper is installed, but it hasn't reached Loft yet"), "{out:?}");
    assert!(said.contains("To have it start with this computer, run: sudo loginctl enable-linger loft-test-nobody\n") && !said.contains("now runs heavy jobs"), "{out:?}");
}

#[cfg(unix)]
#[test]
fn the_wrong_computer_or_a_loft_with_no_https_address_gets_a_clear_message_and_nothing_is_installed() {
    let (mine, other) = if std::env::consts::ARCH == "aarch64" { ("arm64", "x86_64") } else { ("x86_64", "arm64") };
    let url = Some("http://127.0.0.1:9");
    let (code, said, empty) = paste(url, "Darwin", other, false);
    assert!(code == 1 && empty && said.contains(&format!("another kind of processor ({other}) than the Mac Loft runs on ({mine})")), "{said}");
    let (code, said, empty) = paste(url, "Linux", "aarch64", true);
    assert!(code == 1 && empty && said.starts_with("A Linux computer that helps Loft needs an x86_64 processor, and this one has another kind (aarch64)."), "{said}");
    let (code, said, empty) = paste(url, "FreeBSD", "x86_64", true);
    assert!(code == 1 && empty && said.starts_with("Only a Mac or a Linux computer can help Loft, and this computer is neither (FreeBSD)."), "{said}");
    let (code, said, empty) = paste(url, "Linux", "x86_64", false);
    assert!(code == 1 && empty && said.starts_with("Loft's helper runs as a service of your systemd, and it doesn't answer here."), "{said}");
    // The right Linux computer, not allowed.
    let (code, said, empty) = paste(url, "Linux", "x86_64", true);
    assert!(code == 1 && empty && said.ends_with("This computer wasn't added. Nothing was installed."), "{said}");
    let (code, said, empty) = paste(None, "Darwin", mine, false);
    assert!(code == 1 && empty && said.starts_with("This Loft has no Tailscale https address"), "{said}");
    // The right Mac, not allowed (here Loft doesn't answer).
    let (code, said, empty) = paste(url, "Darwin", mine, false);
    assert!(code == 1 && empty && said.ends_with("This Mac wasn't added. Nothing was installed."), "{said}");
}

/// What the script does on Windows is tried by scripts/test-windows-helper.py, in GitHub's CI.
#[tokio::test(flavor = "multi_thread")]
async fn a_windows_pc_joins_with_a_line_of_its_own_and_is_shown_as_one_with_the_program_for_linux() {
    let l = loft(LONG).await;
    let sent = l.http.get(format!("{}/helper/windows", l.base)).send().await.unwrap();
    assert_eq!((sent.status().as_u16(), sent.headers()["content-type"].to_str().unwrap()), (200, "text/plain; charset=utf-8"), "PowerShell reads it as one text");
    let script = windows_script(Some("https://studio.example".into()));
    assert!(script.contains("$url = 'https://studio.example'") && script.contains("'https://studio.example/helper/install'") && !script.contains("@URL@"));
    assert!(script.is_ascii() && !script.contains('\r'), "Windows PowerShell and Linux read it the same");
    assert!(windows_script(None).starts_with("Write-Host 'This Loft has no Tailscale https address"));

    let mut open = l.ask_with("", "name=DEN&system=windows".into()).await;
    line(&mut open).await;
    let item = l.items().await.remove(0);
    assert_eq!(item["title"], "DEN (Windows) asks to be a helper computer");
    assert_eq!(item["reason"], "Allow only if PowerShell on that Windows PC shows this code. Heavy jobs run there in a Linux of Loft's own, apart from your Windows files.");
    assert_eq!(l.answer("DEN", true).await, 200);
    let view = l.get("/heavy-jobs").await;
    assert_eq!((&view["asks"][0]["system"], &view["helpers"][0]["system"]), (&json!("windows"), &json!("windows")));
    assert_eq!(l.st.db.helper_macs().unwrap()[0].system, "windows");
    // The program for Linux, which only a Loft on Linux has at once.
    let mac = l.st.helpers.lock().program.clone();
    l.st.helpers.lock().linux.script = Some("/nowhere".into());
    assert_eq!(linux::program(&l.st, "windows").is_ok_and(|p| p == mac), cfg!(all(target_os = "linux", target_arch = "x86_64")));
}

/// On a Mac, whose own program doesn't run on Linux.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_linux_computer_gets_a_program_built_for_it_for_each_version_of_loft_until_the_last_one_is_removed() {
    let l = loft(LONG).await;
    let mac = l.add("Attic", "").await;
    let mut open = l.ask_with("", "name=tower&system=linux".into()).await;
    line(&mut open).await;
    let item = l.items().await.remove(0);
    assert_eq!(item["title"], "tower (Linux) asks to be a helper computer");
    assert_eq!(item["reason"], "Allow only if the terminal on that Linux computer shows this code. Heavy jobs run there as you, with your full access on that computer.");
    assert_eq!(l.answer("tower", true).await, 200);
    let key = line(&mut open).await.strip_prefix("key ").unwrap().to_string();
    let view = l.get("/heavy-jobs").await;
    assert_eq!((&view["helpers"][0]["system"], &view["helpers"][1]["system"], &view["asks"][1]["system"]), (&json!("mac"), &json!("linux"), &json!("linux")));

    // A build that takes until `go` is there, and fails when that says so.
    let dir = crate::testdir::TempDir::new("helper-linux");
    let (script, go, own) = (dir.join("build.sh"), dir.join("go"), dir.join("loft"));
    std::fs::write(&own, "the Mac's").unwrap();
    std::fs::write(&script, format!("while [ ! -s '{0}' ]; do sleep 0.02; done\nread -r how < '{0}'; rm '{0}'\necho built >> '{1}/builds'\n[ \"$how\" = ok ] || {{ echo 'error: no Zig' >&2; exit 1; }}\nmkdir -p \"$1\"; echo \"for Linux $2\" > \"$1/loft-$2\"\n", go.display(), dir.display())).unwrap();
    let is = |version: &str, retry| {
        becomes(&l.st, version, &own, retry);
        l.st.helpers.lock().linux.script = Some(script.clone());
    };
    let gets = async |key: &str| {
        let r = l.http.get(format!("{}/helper/program", l.base)).bearer_auth(key).send().await.unwrap();
        (r.status().as_u16(), r.headers().get(CHECKSUM).map(|v| v.to_str().unwrap().to_string()), r.text().await.unwrap())
    };
    let done = async |how: &str| {
        std::fs::write(&go, format!("{how}\n")).unwrap();
        while l.st.helpers.lock().linux.busy {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    is("one", LONG);
    assert_eq!((gets(&key).await.0, gets(&key).await.0), (503, 503), "it asks again meanwhile");
    assert_eq!(gets(&mac).await.2, "the Mac's");
    done("no").await;
    let (status, _, said) = gets(&key).await;
    assert!(status == 500 && said.contains("Loft couldn't build its helper for Linux: error: no Zig"), "{status} {said}");
    is("one", Duration::ZERO);
    assert_eq!(gets(&key).await.0, 503, "tried again");
    done("ok").await;
    assert_eq!(gets(&key).await, (200, Some(sha256(b"for Linux one\n")), "for Linux one\n".into()));

    // Another version of Loft: it is told to update once its own program is built, and the Mac at once.
    let hello = async |key: &str| {
        let r = l.http.post(format!("{}/helper/hello", l.base)).bearer_auth(key).json(&json!({ "version": "one", "jobs": [] })).send().await.unwrap();
        r.json::<Value>().await.unwrap()["update"].clone()
    };
    is("two", LONG);
    assert_eq!((hello(&key).await, hello(&mac).await), (Value::Null, json!("two")));
    done("no").await;
    assert_eq!(hello(&key).await, Value::Null);
    let view = l.get("/heavy-jobs").await;
    assert_eq!((&view["helpers"][0]["update_error"], &view["helpers"][1]["update_error"]), (&Value::Null, &json!("error: no Zig")));
    is("two", Duration::ZERO);
    assert_eq!(hello(&key).await, Value::Null);
    done("ok").await;
    assert_eq!((hello(&key).await, gets(&key).await.2), (json!("two"), "for Linux two\n".into()));
    assert_eq!(std::fs::read_to_string(dir.join("builds")).unwrap().lines().count(), 4, "one at a time, and none that is there already");

    let built = l.st.cfg.storage_dir.with_file_name("linux-helper");
    assert!(built.exists());
    for (helper, stays) in [(0, true), (0, false)] {
        let id = l.get("/heavy-jobs").await["helpers"][helper]["id"].as_str().unwrap().to_string();
        l.http.delete(format!("{}/api/helper-macs/{id}", l.base)).send().await.unwrap();
        assert_eq!(built.exists(), stays, "what builds need goes with the last Linux computer");
    }
}

/// On a Mac, whose own program doesn't run on Linux.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_linux_computer_allowed_again_has_its_program_built_again_and_one_removed_during_the_build_leaves_nothing() {
    let l = loft(LONG).await;
    let dir = crate::testdir::TempDir::new("helper-linux");
    let (script, go) = (dir.join("build.sh"), dir.join("go"));
    becomes(&l.st, "one", &dir.join("loft"), LONG);
    l.st.helpers.lock().linux.script = Some(script.clone());
    let join = async || {
        let url = l.base.clone();
        let pasted = tokio::task::spawn_blocking(move || paste(Some(&url), "Linux", "x86_64", true));
        l.ends("waiting").await;
        assert_eq!(l.answer("x86_64", true).await, 200);
        pasted
    };
    let builds = async |busy: bool| {
        for _ in 0..500 {
            if l.st.helpers.lock().linux.busy == busy {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the build isn't as expected: busy {busy}");
    };

    std::fs::write(&script, "echo 'error: no rustup' >&2; exit 1\n").unwrap();
    let (code, said, _) = join().await.await.unwrap();
    assert!(code == 1 && said.contains("\nLoft couldn't build its helper for Linux: error: no rustup\n"), "{said}");

    // Pasted again once that is put right, well before Loft would try again by itself.
    std::fs::write(&script, format!("mkdir -p \"$1\"; while [ ! -e '{}' ]; do sleep 0.02; done; echo built > \"$1/loft-$2\"\n", go.display())).unwrap();
    let pasted = join().await;
    builds(true).await;
    for mac in l.get("/heavy-jobs").await["helpers"].as_array().unwrap() {
        l.http.delete(format!("{}/api/helper-macs/{}", l.base, mac["id"].as_str().unwrap())).send().await.unwrap();
    }
    let (code, said, empty) = pasted.await.unwrap();
    assert!(code == 1 && empty && said.ends_with("This computer was removed from Loft meanwhile. Nothing was installed."), "{said}");
    let built = l.st.cfg.storage_dir.with_file_name("linux-helper");
    assert!(built.exists(), "the build goes on");
    std::fs::write(&go, "").unwrap();
    builds(false).await;
    for _ in 0..500 {
        if !built.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the build's folder stays after the last Linux computer");
}
