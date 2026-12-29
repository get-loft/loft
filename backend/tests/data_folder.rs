//! The loft binary as a process on a data folder another process uses: it doesn't open, and changes nothing there. On
//! every system; two whole Lofts on one folder are in test_loft_kit.rs.

#[path = "../src/testdir.rs"]
#[allow(dead_code)]
mod testdir;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Every file and folder under `dir` with, for a file, what it holds.
fn contents(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().map(Result::unwrap) {
            let folder = e.file_type().unwrap().is_dir();
            // The lock file can't be read on Windows while it is held.
            let held = e.file_name() == "loft.lock";
            out.push((e.path(), (!folder && !held).then(|| std::fs::read(e.path()).unwrap())));
            if folder {
                todo.push(e.path());
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_loft_whose_data_folder_is_in_use_exits_naming_it_and_changes_nothing() {
    let tmp = testdir::TempDir::new("in-use");
    let (root, data) = (tmp.join("checkout"), tmp.join("data/loft/loft-1a2b3c4d"));
    // An install whose workspaces are still in its checkout, which a start would move, with a database it would migrate.
    std::fs::create_dir_all(root.join(".loft")).unwrap();
    std::fs::create_dir_all(root.join("agent-local-storage/an-agent")).unwrap();
    std::fs::create_dir_all(data.join("loft-ci/tries/a-try")).unwrap();
    std::fs::write(root.join(".loft/storage-dir"), data.join("agent-local-storage").to_str().unwrap()).unwrap();
    std::fs::write(root.join(".loft/loft.db"), "").unwrap();
    // One that did open would run no real Claude and read no real project.
    let (home, projects) = (tmp.join("home"), tmp.join("projects"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::write(root.join(".loft/settings.json"), serde_json::json!({ "projects_dir": projects, "claude_bin": tmp.join("no-claude") }).to_string()).unwrap();
    std::fs::write(root.join("agent-local-storage/an-agent/notes.md"), "notes").unwrap();
    std::fs::write(data.join("loft-ci/tries/a-try/README.md"), "a tried recipe's checkout").unwrap();
    let lock = std::fs::File::create(data.join("loft.lock")).unwrap();
    lock.try_lock().unwrap();
    let before = contents(&tmp);

    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_loft"))
        .env("LOFT_ROOT", &root)
        .env("LOFT_PORT", port.to_string())
        .env("XDG_DATA_HOME", tmp.join("data"))
        .env("HOME", &home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > end {
            child.kill().unwrap();
            panic!("loft opened on a data folder in use");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains(&format!("another Loft is already using the data folder {}", data.display())), "{stderr}");
    assert!(contents(&tmp) == before, "it changed the folders: {:?}", contents(&tmp).iter().map(|(p, _)| p).collect::<Vec<_>>());
    drop(lock);
}
