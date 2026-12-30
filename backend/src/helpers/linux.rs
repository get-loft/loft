//! The program for Linux computers (ADR 0014). The main Mac can't send them its own, so it builds theirs, from the commit
//! it was built from itself (scripts/build-linux-helper.sh): the first time one is allowed, and again when one is there and
//! Loft has another version. It takes minutes, in which that computer asks again.

use std::path::PathBuf;
use std::time::Instant;

use super::Inner;
use crate::state::AppState;

/// What a computer says it is as it asks: `uname -s` in small letters, or `windows` for the Linux that install.ps1 made on a
/// Windows PC. Any other is a Mac.
pub const LINUX: &str = "linux";
pub const WINDOWS: &str = "windows";
pub const MAC: &str = "mac";

/// The one of those that `said` is.
pub fn system(said: &str) -> &'static str {
    [LINUX, WINDOWS].into_iter().find(|s| *s == said).unwrap_or(MAC)
}

/// Whether this Loft's own program runs on Linux computers, which are all x86_64.
const OWN: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

#[derive(Default)]
pub struct Build {
    pub busy: bool,
    pub failed: Option<(String, Instant)>,
    /// The script that builds it, when it isn't the checkout's: for tests.
    pub script: Option<PathBuf>,
}

/// Why there is no program to give yet.
pub enum Not {
    Yet,
    Failed(String),
}

/// Where all that a build needs and makes is, beside the agents' workspaces. It goes with the last Linux computer.
fn folder(state: &AppState) -> PathBuf {
    state.cfg.storage_dir.with_file_name("linux-helper")
}

/// The program for a computer of this `system`, of this Loft's version. For one with Linux it is built when it isn't there,
/// unless that failed less than [`super::RETRY`] ago.
pub fn program(state: &AppState, system: &str) -> Result<PathBuf, Not> {
    let mut h = state.helpers.lock();
    if system == MAC || OWN {
        return Ok(h.program.clone());
    }
    let built = folder(state).join(format!("loft-{}", h.version));
    if built.is_file() {
        return Ok(built);
    }
    if h.linux.busy {
        return Err(Not::Yet);
    }
    if let Some((why, _)) = h.linux.failed.as_ref().filter(|(_, at)| at.elapsed() < h.retry) {
        return Err(Not::Failed(why.clone()));
    }
    start(state, &mut h);
    Err(Not::Yet)
}

fn start(state: &AppState, h: &mut Inner) {
    h.linux.busy = true;
    let script = h.linux.script.clone().unwrap_or_else(|| state.cfg.root.join("scripts/build-linux-helper.sh"));
    let (state, version) = (state.clone(), h.version.clone());
    tracing::info!("building Loft's helper for Linux, {version}");
    tokio::spawn(async move {
        let ran = crate::sys::async_command("bash").arg(script).arg(folder(&state)).arg(&version).stdin(std::process::Stdio::null()).output().await;
        let failed = match ran {
            Ok(out) if out.status.success() => None,
            Ok(out) => Some(crate::updater::said(&out.stderr)),
            Err(e) => Some(e.to_string()),
        };
        if let Some(why) = &failed {
            tracing::warn!("Loft's helper for Linux wasn't built: {why}");
        }
        let mut h = state.helpers.lock();
        h.linux.busy = false;
        h.linux.failed = failed.map(|why| (super::one_line(&why.replace('\n', " "), 300), Instant::now()));
        drop(h);
        // The last one may have been removed meanwhile.
        sweep(&state);
        super::changed(&state);
    });
}

/// Deletes what the builds left, once there is no Linux computer and Loft may rent none, unless one is under way.
pub fn sweep(state: &AppState) {
    let none = !super::rent::on(state) && state.db.helper_macs().is_ok_and(|all| all.iter().all(|m| m.system == MAC));
    // Locked, so no build starts meanwhile: moved aside first, as deleting takes a while.
    let h = state.helpers.lock();
    let (at, gone) = (folder(state), folder(state).with_file_name("linux-helper-old"));
    if none && !h.linux.busy && at.exists() {
        let _ = std::fs::remove_dir_all(&gone);
        if std::fs::rename(&at, &gone).is_ok() {
            tokio::task::spawn_blocking(move || std::fs::remove_dir_all(gone));
        }
    }
}
