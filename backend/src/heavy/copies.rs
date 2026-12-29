//! The copies a Helper Mac keeps in `<folder>/workspaces/<agent id>`, and when a job last used each folder of them
//! (`<folder>/used.json`): what none used for [`KEPT`] is deleted, never what one uses.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;

use super::files::{unlock, wipe};

/// How long a copy no job uses is kept.
const KEPT: Duration = Duration::from_secs(2 * 24 * 60 * 60);

pub(super) struct Copies {
    folder: PathBuf,
    inner: Mutex<Inner>,
}

struct Inner {
    /// For each agent, the folders its jobs used, from its workspace (`""` is all of it), and when, in seconds since 1970.
    used: BTreeMap<String, BTreeMap<PathBuf, u64>>,
    /// The jobs there are: their agent and the folders they use.
    jobs: HashMap<String, (String, Vec<PathBuf>)>,
}

impl Inner {
    /// Job `id` uses its folders at `now`.
    fn touch(&mut self, id: &str, now: u64) {
        if let Some((agent, folders)) = self.jobs.get(id) {
            self.used.entry(agent.clone()).or_default().extend(folders.iter().map(|f| (f.clone(), now)));
        }
    }
}

fn secs(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Copies {
    pub(super) fn open(folder: &Path) -> Copies {
        let used = std::fs::read(folder.join("used.json")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        Copies { folder: folder.into(), inner: Mutex::new(Inner { used, jobs: HashMap::new() }) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, inner: &Inner) {
        let new = self.folder.join("used.json.new");
        let saved = serde_json::to_vec(&inner.used).map_err(std::io::Error::from).and_then(|t| std::fs::write(&new, t)).and_then(|_| std::fs::rename(&new, self.folder.join("used.json")));
        if let Err(e) = saved {
            println!("used.json: not saved: {e}");
        }
    }

    pub(super) fn workspace(&self, agent: &str) -> PathBuf {
        self.folder.join("workspaces").join(agent)
    }

    /// The agents that have a workspace here.
    pub(super) fn agents(&self) -> Vec<String> {
        std::fs::read_dir(self.folder.join("workspaces")).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect()
    }

    /// Job `id` of `agent` uses `folder` and runs in `cwd`, until [`Self::end`]. Waits for a deletion under way.
    pub(super) fn begin(&self, id: &str, agent: &str, [folder, cwd]: [String; 2]) {
        let mut inner = self.lock();
        let mut folders = vec![PathBuf::from(folder)];
        // From the workspace itself, only the job's folder counts as used.
        folders.extend((!cwd.is_empty()).then(|| cwd.into()));
        inner.jobs.insert(id.into(), (agent.into(), folders));
        inner.touch(id, secs(SystemTime::now()));
        self.save(&inner);
    }

    pub(super) fn end(&self, id: &str) {
        let mut inner = self.lock();
        inner.touch(id, secs(SystemTime::now()));
        if inner.jobs.remove(id).is_some() {
            self.save(&inner);
        }
    }

    /// Deletes the workspace of `agent`, which Loft no longer has, unless a job still uses it: Loft says so again.
    pub(super) fn forget(&self, agent: &str) {
        let mut inner = self.lock();
        if inner.jobs.values().any(|(a, _)| a == agent) {
            return;
        }
        match wipe(&self.workspace(agent)) {
            Ok(()) => {
                inner.used.remove(agent);
                self.save(&inner);
            }
            Err(e) => println!("{e:#}"),
        }
    }

    /// Deletes what no job used in the [`KEPT`] before `now`, and a workspace with nothing else in use.
    pub(super) fn sweep(&self, now: SystemTime) {
        let now = secs(now);
        let mut inner = self.lock();
        for id in inner.jobs.keys().cloned().collect::<Vec<_>>() {
            inner.touch(&id, now);
        }
        // One it knows nothing of counts from now.
        for agent in self.agents() {
            inner.used.entry(agent).or_insert_with(|| [(PathBuf::new(), now)].into());
        }
        inner.used.retain(|agent, folders| {
            let ws = self.workspace(agent);
            let (old, fresh): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(folders).into_iter().partition(|(_, at)| now >= at + KEPT.as_secs());
            let keep: Vec<&Path> = fresh.keys().map(PathBuf::as_path).collect();
            let failed: BTreeMap<_, _> = old.into_iter().filter(|(f, _)| prune(&ws, if keep.is_empty() { Path::new("") } else { f }, &keep).inspect_err(|e| println!("{e:#}")).is_err()).collect();
            *folders = failed.into_iter().chain(fresh).collect();
            !folders.is_empty()
        });
        self.save(&inner);
    }
}

/// Deletes what is at `at` in workspace `ws`, but for the folders to `keep`. Never through a link, which a job may have put on
/// the way.
fn prune(ws: &Path, at: &Path, keep: &[&Path]) -> Result<()> {
    if keep.iter().any(|k| at.starts_with(k)) {
        return Ok(());
    }
    let mut dir = ws.to_path_buf();
    for name in at {
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        unlock(&dir)?;
        dir.push(name);
    }
    if !keep.iter().any(|k| k.starts_with(at)) {
        return wipe(&dir);
    }
    if dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        unlock(&dir)?;
        for e in std::fs::read_dir(&dir)? {
            prune(ws, &at.join(e?.file_name()), keep)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3600;

    #[test]
    fn what_no_job_used_for_2_days_goes_and_never_what_one_uses_or_what_a_link_leads_to() {
        let dir = crate::testdir::TempDir::new("copies");
        let outside = crate::testdir::TempDir::new("outside");
        std::fs::write(outside.join("mine"), "").unwrap();
        let at = |p: &str| dir.join("workspaces/ann").join(p);
        let make = |p: &str| {
            std::fs::create_dir_all(at(p).parent().unwrap()).unwrap();
            std::fs::write(at(p), "").unwrap();
        };
        let there = |all: &[&str]| all.iter().map(|p| at(p).exists()).collect::<Vec<_>>();
        let copies = Copies::open(&dir);
        let after = |hours: u64| SystemTime::now() + Duration::from_secs(hours * HOUR);
        let uses = |folder: &str, cwd: &str| [folder.to_string(), cwd.to_string()];
        for f in ["game/scene", "game/art/tree", "film/shot", "film/cut/x", "way/x", "stray"] {
            make(f);
        }
        std::fs::set_permissions(at("film/cut"), std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
        for (id, folder) in [("1", "game"), ("2", "film"), ("3", "way")] {
            copies.begin(id, "ann", uses(folder, ""));
            copies.end(id);
        }
        // A job left a link where a copy was.
        std::fs::remove_dir_all(at("way")).unwrap();
        std::os::unix::fs::symlink(&*outside, at("way")).unwrap();
        copies.sweep(after(47));
        assert_eq!(there(&["game/scene", "film/shot", "way/mine"]), [true; 3]);

        // One runs, for longer than that, in a folder of another copy.
        copies.begin("4", "ann", uses("game/art", "film/cut"));
        copies.sweep(after(49));
        assert_eq!(there(&["game/art/tree", "film/cut/x", "game/scene", "film/shot", "way"]), [true, true, false, false, false]);
        assert!(outside.join("mine").exists());
        copies.sweep(after(500));
        assert_eq!(there(&["game/art/tree", "film/cut/x", "stray"]), [true; 3]);
        copies.end("4");

        // The next helper goes on from what this one knew.
        drop(copies);
        let copies = Copies::open(&dir);
        std::fs::create_dir_all(dir.join("workspaces/unknown")).unwrap();
        copies.sweep(after(47));
        assert!(at("stray").exists());
        copies.sweep(after(49));
        assert_eq!(copies.agents(), ["unknown"], "with nothing in use, the whole workspace goes; one it knows nothing of counts from when it is seen");
        copies.sweep(after(47 + 49));
        assert!(copies.agents().is_empty());
    }

    #[test]
    fn a_job_with_no_folder_uses_the_whole_workspace() {
        let dir = crate::testdir::TempDir::new("copies");
        std::fs::create_dir_all(dir.join("workspaces/ann/game")).unwrap();
        let copies = Copies::open(&dir);
        copies.begin("1", "ann", ["game".into(), String::new()]);
        copies.end("1");
        copies.begin("2", "ann", Default::default());
        let later = SystemTime::now() + Duration::from_secs(49 * HOUR);
        copies.sweep(later);
        copies.forget("ann");
        assert!(dir.join("workspaces/ann/game").exists());
        copies.end("2");
        copies.forget("ann");
        assert!(copies.agents().is_empty());
    }
}
