//! The copies a Helper Mac keeps in `<folder>/workspaces/<agent id>`, and when a job last used each folder of them
//! (`<folder>/used.json`): what none used for [`KEPT`] is deleted, never what one uses.
//!
//! A job's files that are in another of them already aren't sent again ([`Others`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, ensure};

use super::files::{self, Entry, Kind, Sum, Summed, unlock, wipe};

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

/// The files in an agent's workspace that may be the same as those a job needs. Only their checksums tell.
pub(super) struct Others {
    /// By name and size, those whose checksum wasn't looked at yet.
    alike: HashMap<String, HashMap<u64, Vec<String>>>,
    known: HashMap<Sum, String>,
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl Others {
    /// Those in workspace `ws` with the name and size of one of `need`. What can't be read, or goes meanwhile, is left out.
    pub(super) fn find<'a>(ws: &Path, need: impl Iterator<Item = &'a Entry>) -> Others {
        let mut alike: HashMap<String, HashMap<u64, Vec<String>>> = HashMap::new();
        for e in need {
            if let Kind::File { size, .. } = e.kind {
                alike.entry(name(&e.path).into()).or_default().entry(size).or_default();
            }
        }
        let mut left = if alike.is_empty() { vec![] } else { vec![String::new()] };
        while let Some(dir) = left.pop() {
            for e in std::fs::read_dir(ws.join(&dir)).into_iter().flatten().flatten() {
                let (Ok(kind), Ok(name)) = (e.file_type(), e.file_name().into_string()) else { continue };
                let path = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
                if kind.is_dir() {
                    left.push(path);
                } else if kind.is_file()
                    && let Some(sizes) = alike.get_mut(&name)
                    && let Some(all) = e.metadata().ok().and_then(|m| sizes.get_mut(&m.len()))
                {
                    all.push(path);
                }
            }
        }
        Others { alike, known: HashMap::new() }
    }

    /// Whether one of them may be the same as `e`.
    pub(super) fn may_have(&self, e: &Entry) -> bool {
        matches!(e.kind, Kind::File { size, .. } if self.alike.get(name(&e.path)).and_then(|s| s.get(&size)).is_some_and(|all| !all.is_empty()))
    }

    /// One that holds the same as `file`.
    fn same(&mut self, ws: &Path, file: &Summed) -> Option<&String> {
        let Kind::File { size, .. } = file.entry.kind else { return None };
        if let Some(all) = self.alike.get_mut(name(&file.entry.path)).and_then(|s| s.get_mut(&size)) {
            while !self.known.contains_key(&file.sum)
                && let Some(path) = all.pop()
            {
                if let Ok(other) = files::summed(ws, &path) {
                    self.known.insert(other.sum, path);
                }
            }
        }
        self.known.get(&file.sum)
    }

    /// Puts those of `paths` that are in workspace `ws` already in their place, by way of the folder `aside`: a file that
    /// holds what `sums` says it does on the main Mac. Returns the others, which are to be sent.
    pub(super) fn reuse(&mut self, ws: &Path, aside: &Path, paths: Vec<String>, sums: &[Summed]) -> Result<Vec<String>> {
        std::fs::create_dir_all(aside)?;
        let sums: HashMap<&str, &Summed> = sums.iter().map(|s| (s.entry.path.as_str(), s)).collect();
        let (mut got, mut rest) = (vec![], vec![]);
        for (i, path) in paths.into_iter().enumerate() {
            let Some(file) = sums.get(path.as_str()) else {
                rest.push(path);
                continue;
            };
            // In its place, with the same size and time: it may still hold something else.
            if files::summed(ws, &path).is_ok_and(|is| is == **file) {
                continue;
            }
            let to = aside.join(format!("same-{i}"));
            match self.same(ws, file).map(|from| copy(&ws.join(from), &to, file)) {
                Some(Ok(())) => got.push((file.entry.clone(), to)),
                // It went or changed since its checksum was taken.
                Some(Err(_)) | None => rest.push(path),
            }
        }
        files::place(ws, &got)?;
        Ok(rest)
    }
}

/// Copies `from` to `to`, which must turn out to be `file`: `from` may be changing. Where the file system can (APFS), the copy
/// is a clone, which takes no space until one of the two changes.
fn copy(from: &Path, to: &Path, file: &Summed) -> Result<()> {
    std::fs::copy(from, to)?;
    // A clone has the flags too, such as the one that locks a file.
    #[cfg(target_os = "macos")]
    {
        let to = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(to.as_os_str()))?;
        // SAFETY: a path that ends in NUL.
        ensure!(unsafe { libc::chflags(to.as_ptr(), 0) } == 0, std::io::Error::last_os_error());
    }
    std::fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(to)?;
    ensure!(files::checksum(&mut f, || true)? == file.sum, "it changed");
    if let Kind::File { mtime, mode, .. } = file.entry.kind {
        files::date(&f, mtime, mode)?;
    }
    Ok(())
}

/// Of `entries`, a job's folder, the files that may be in workspace `ws` already and those that can't, given what
/// [`files::mirror`] says it needs.
pub(super) fn split(ws: &Path, entries: &[Entry], need: Vec<String>) -> (Others, Vec<String>, Vec<String>) {
    let need: HashSet<&str> = need.iter().map(String::as_str).collect();
    let others = Others::find(ws, entries.iter().filter(|e| need.contains(e.path.as_str())));
    let (maybe, lacks): (Vec<&Entry>, Vec<&Entry>) = entries.iter().filter(|e| matches!(e.kind, Kind::File { .. })).partition(|e| !need.contains(e.path.as_str()) || others.may_have(e));
    let paths = |all: Vec<&Entry>| all.into_iter().map(|e| e.path.clone()).collect();
    (others, paths(maybe), paths(lacks))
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

    /// Workspace `ws` with these files, and what `new/<each>` would be with its text, as the main Mac says it.
    fn wanted(ws: &Path, there: &[(&str, &str)], want: &[(&str, &str)]) -> (Vec<Entry>, Vec<Summed>) {
        for (path, text) in there {
            std::fs::create_dir_all(ws.join(path).parent().unwrap()).unwrap();
            std::fs::write(ws.join(path), text).unwrap();
        }
        let sums = want.iter().map(|(path, text)| {
            let entry = Entry { path: format!("new/{path}"), kind: Kind::File { size: text.len() as u64, mtime: 5_000_000_000, mode: 0o444 } };
            Summed { entry, sum: <sha2::Sha256 as sha2::Digest>::digest(text).into() }
        });
        let sums: Vec<_> = sums.collect();
        (sums.iter().map(|s| s.entry.clone()).collect(), sums)
    }

    #[test]
    fn a_file_another_copy_has_is_taken_from_it_and_changes_on_its_own() {
        let dir = crate::testdir::TempDir::new("copies");
        let ws = dir.canonicalize().unwrap().join("ws");
        let there = [("a/x/scene", "scene 1"), ("b/scene", "scene 2"), ("b/locked", "locked"), ("b/tree", "tree 1"), ("c/other", "renamed")];
        let (entries, sums) = wanted(&ws, &there, &[("scene", "scene 2"), ("deep/scene", "scene 1"), ("locked", "locked"), ("tree", "tree 2"), ("leaf", "leaf")]);
        #[cfg(target_os = "macos")]
        assert!(crate::sys::command("/usr/bin/chflags").arg("uchg").arg(ws.join("b/locked")).status().unwrap().success());
        let need = files::mirror(&ws, "new", &entries).unwrap();
        let (mut others, maybe, lacks) = split(&ws, &entries, need);
        assert_eq!(lacks, ["new/leaf"], "nothing here has its name and size");
        let rest = others.reuse(&ws, &dir.join("aside"), maybe, &sums).unwrap();
        #[cfg(target_os = "macos")]
        assert!(crate::sys::command("/usr/bin/chflags").arg("nouchg").arg(ws.join("b/locked")).status().unwrap().success());
        assert_eq!(rest, ["new/tree"], "the same name and size, but not the same");
        let text = |p: &str| std::fs::read_to_string(ws.join(p)).unwrap();
        assert_eq!(["new/scene", "new/deep/scene", "new/locked"].map(text), ["scene 2", "scene 1", "locked"]);
        let now = files::walk(&ws, "new").unwrap();
        for e in entries.iter().filter(|e| !["new/tree", "new/leaf"].contains(&e.path.as_str())) {
            assert!(now.contains(e), "{e:?} has the main Mac's time and mode: {now:?}");
        }

        std::fs::set_permissions(ws.join("new/scene"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        std::fs::write(ws.join("new/scene"), "a mess").unwrap();
        assert_eq!(text("b/scene"), "scene 2");
    }

    #[test]
    fn what_goes_or_changes_in_another_copy_while_it_is_reused_is_sent() {
        let dir = crate::testdir::TempDir::new("copies");
        let ws = dir.canonicalize().unwrap().join("ws");
        let there = [("a/gone", "gone"), ("a/gone2", "gone 2"), ("a/changed", "before"), ("a/kept", "kept")];
        let (entries, sums) = wanted(&ws, &there, &[("gone", "gone"), ("gone2", "gone 2"), ("changed", "before"), ("kept", "kept")]);
        let need = files::mirror(&ws, "new", &entries).unwrap();
        let (mut others, maybe, _) = split(&ws, &entries, need);
        assert_eq!(maybe.len(), 4);
        // One goes before its checksum is taken, and the others after.
        std::fs::remove_file(ws.join("a/gone")).unwrap();
        for file in &sums[1..] {
            assert!(others.same(&ws, file).is_some());
        }
        std::fs::remove_file(ws.join("a/gone2")).unwrap();
        std::fs::write(ws.join("a/changed"), "after!").unwrap();
        let mut rest = others.reuse(&ws, &dir.join("aside"), maybe, &sums).unwrap();
        rest.sort();
        assert_eq!(rest, ["new/changed", "new/gone", "new/gone2"]);
        assert_eq!(std::fs::read_to_string(ws.join("new/kept")).unwrap(), "kept");
        assert!(!ws.join("new/changed").exists());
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
