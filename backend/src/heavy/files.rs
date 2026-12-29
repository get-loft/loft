//! The files a heavy job on a Helper Mac needs and makes. Both sides use it: Loft sends the job's folder from the agent's
//! workspace and takes the results in, and the Helper Mac does the reverse (helper.rs).
//!
//! A folder travels as its list first ([`walk`]). The Helper Mac makes its copy the same ([`mirror`]) and asks only for
//! the files whose size, time or mode differ, as rsync does. Files are sent one after the other, each a JSON line that
//! says what it is and then its bytes ([`pack`]). They are kept aside ([`Unpack`]) and moved where they belong only once
//! they are all there ([`place`]), never through a link.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A file, folder or link, by its path from the agent's workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    Dir,
    /// `mtime` in nanoseconds since 1970.
    File { size: u64, mtime: i64, mode: u32 },
    Link { to: String },
}

/// How much of a file is read at a time.
const CHUNK: usize = 256 * 1024;

fn file_kind(m: &fs::Metadata) -> Kind {
    let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64);
    #[cfg(unix)]
    let mode = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777;
    #[cfg(not(unix))]
    let mode = 0o644;
    Kind::File { size: m.len(), mtime, mode }
}

/// Whether `path` is `at` or in it, both from the workspace (which is `""`).
pub fn under(path: &str, at: &str) -> bool {
    at.is_empty() || path.strip_prefix(at).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// Whether `path` only goes down from where it starts.
fn plain(path: &str) -> bool {
    Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

/// What is at `at` in `root`, and in it, each folder before what it holds: nothing when there is nothing. Links aren't
/// followed. Sockets and the like are left out.
pub fn walk(root: &Path, at: &str) -> Result<Vec<Entry>> {
    let mut out = vec![];
    let mut left = vec![at.to_string()];
    while let Some(path) = left.pop() {
        let full = root.join(&path);
        let m = match full.symlink_metadata() {
            Ok(m) => m,
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => continue,
            Err(e) => return Err(e).with_context(|| format!("can't read {path}")),
        };
        let kind = if m.is_dir() {
            for e in fs::read_dir(&full).with_context(|| format!("can't read {path}"))? {
                let name = e?.file_name();
                let name = name.to_str().with_context(|| format!("a name in {path} isn't text"))?;
                left.push(if path.is_empty() { name.to_string() } else { format!("{path}/{name}") });
            }
            Kind::Dir
        } else if m.is_symlink() {
            Kind::Link { to: fs::read_link(&full)?.to_str().with_context(|| format!("what {path} points to isn't text"))?.to_string() }
        } else if m.is_file() {
            file_kind(&m)
        } else {
            continue;
        };
        out.push(Entry { path, kind });
    }
    Ok(out)
}

/// Opens the file at `path` in `root`, never through a link. `root` itself must have none in it.
fn open(root: &Path, path: &str) -> std::io::Result<fs::File> {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(target_os = "macos")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK);
    #[cfg(all(unix, not(target_os = "macos")))]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    o.open(root.join(path))
}

/// Gives `send` those of `entries` that are still in `root`, as [`Unpack`] reads them, until it says no. What can't be
/// read is told to the other side.
pub fn pack(root: &Path, entries: &[Entry], mut send: impl FnMut(Vec<u8>) -> bool) {
    let line = |v: Value| format!("{v}\n").into_bytes();
    for e in entries {
        if !matches!(e.kind, Kind::File { .. }) {
            if !send(line(json!(e))) {
                return;
            }
            continue;
        }
        let opened = open(root, &e.path).and_then(|f| Ok((f.metadata()?, f)));
        let (m, mut f) = match opened {
            Ok(o) => o,
            Err(why) if why.kind() == ErrorKind::NotFound => continue,
            Err(why) => {
                send(line(json!({ "error": format!("can't read {}: {why}", e.path) })));
                return;
            }
        };
        if !m.is_file() {
            continue;
        }
        if !send(line(json!(Entry { path: e.path.clone(), kind: file_kind(&m) }))) {
            return;
        }
        let mut left = m.len();
        while left > 0 {
            let mut buf = vec![0; CHUNK.min(left as usize)];
            let n = f.read(&mut buf).unwrap_or(0);
            if n == 0 {
                // Cut short while it was read. The other side is still owed its bytes before it can be told.
                while left > 0 {
                    let n = CHUNK.min(left as usize);
                    if !send(vec![0; n]) {
                        return;
                    }
                    left -= n as u64;
                }
                send(line(json!({ "error": format!("{} changed while it was being sent", e.path) })));
                return;
            }
            buf.truncate(n);
            left -= n as u64;
            if !send(buf) {
                return;
            }
        }
    }
}

/// What [`pack`] sent, kept aside in a folder of its own: each entry, and where its bytes are.
pub struct Unpack {
    dir: PathBuf,
    head: Vec<u8>,
    /// The file being received, and how many of its bytes are still to come.
    file: Option<(fs::File, u64)>,
    got: Vec<(Entry, PathBuf)>,
}

impl Unpack {
    pub fn new(dir: PathBuf) -> Result<Unpack> {
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(Unpack { dir, head: vec![], file: None, got: vec![] })
    }

    /// Takes the next bytes. An error is what the other side couldn't read, or what this one couldn't write.
    pub fn feed(&mut self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            if let Some((f, left)) = &mut self.file {
                let n = data.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
                f.write_all(&data[..n])?;
                *left -= n as u64;
                data = &data[n..];
                self.close()?;
                continue;
            }
            let end = data.iter().position(|b| *b == b'\n');
            self.head.extend(&data[..end.unwrap_or(data.len())]);
            ensure!(self.head.len() <= 64 * 1024, "the files came garbled");
            let Some(end) = end else { return Ok(()) };
            data = &data[end + 1..];
            let head: Value = serde_json::from_slice(&std::mem::take(&mut self.head)).context("the files came garbled")?;
            if let Some(why) = head["error"].as_str() {
                bail!("{why}");
            }
            let e: Entry = serde_json::from_value(head).context("the files came garbled")?;
            let aside = self.dir.join(self.got.len().to_string());
            if let Kind::File { size, .. } = e.kind {
                self.file = Some((fs::File::create(&aside)?, size));
            }
            self.got.push((e, aside));
            self.close()?;
        }
        Ok(())
    }

    /// Ends the file being received once it is whole.
    fn close(&mut self) -> Result<()> {
        if let Some((f, 0)) = &self.file
            && let Some((Entry { kind: Kind::File { mtime, mode, .. }, .. }, _)) = self.got.last()
        {
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_nanos((*mtime).max(0) as u64))?;
            #[cfg(unix)]
            f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(mode & 0o777))?;
            #[cfg(not(unix))]
            let _ = mode;
            self.file = None;
        }
        Ok(())
    }

    /// Everything that came, once it all did.
    pub fn finish(self) -> Result<Vec<(Entry, PathBuf)>> {
        ensure!(self.file.is_none() && self.head.is_empty(), "the files didn't all arrive");
        Ok(self.got)
    }
}

/// Lets this user change what is in the folder at `path`, which a job may have made read-only.
pub fn unlock(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = path.symlink_metadata()?.permissions().mode();
        if mode & 0o700 != 0o700 {
            fs::set_permissions(path, PermissionsExt::from_mode(mode | 0o700)).with_context(|| format!("can't unlock {}", path.display()))?;
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// [`unlock`]s the folder at `path` and every one in it.
fn unlock_all(path: &Path) -> Result<()> {
    let mut left = vec![path.to_path_buf()];
    while let Some(dir) = left.pop() {
        unlock(&dir)?;
        for e in fs::read_dir(&dir)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                left.push(e.path());
            }
        }
    }
    Ok(())
}

/// Deletes what is at `path`, with what a job made read-only. A link goes, not what it leads to.
pub fn wipe(path: &Path) -> Result<()> {
    let gone = match path.symlink_metadata() {
        Ok(m) if m.is_dir() => {
            let _ = unlock_all(path);
            fs::remove_dir_all(path)
        }
        Ok(_) => fs::remove_file(path),
        Err(_) => return Ok(()),
    };
    gone.with_context(|| format!("can't delete {}", path.display()))
}

/// Makes the folders of `path` in `root` that aren't there. One that is a link or a file is refused. With `replace`, for
/// a Helper Mac's copy, it is taken away first, and those that are there are [`unlock`]ed.
pub fn folders(root: &Path, path: &str, replace: bool) -> Result<()> {
    ensure!(plain(path), "{path} leads outside the workspace");
    fs::create_dir_all(root)?;
    if replace {
        unlock(root)?;
    }
    let mut at = root.to_path_buf();
    for c in Path::new(path).components() {
        at.push(c);
        match at.symlink_metadata() {
            Ok(m) if m.is_dir() => {
                if replace {
                    unlock(&at)?;
                }
                continue;
            }
            Ok(_) if replace => fs::remove_file(&at)?,
            Ok(_) => bail!("{path} goes through a link or a file"),
            Err(_) => {}
        }
        fs::create_dir(&at).with_context(|| format!("can't make {path}"))?;
    }
    Ok(())
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

/// Why `path` can't be written in `root`: it, or a folder on the way, leads outside or is in the way.
pub fn blocked(root: &Path, path: &str) -> Option<String> {
    if !plain(path) {
        return Some(format!("{path} leads outside the workspace"));
    }
    let mut at = root.to_path_buf();
    for c in Path::new(parent(path)).components() {
        at.push(c);
        match at.symlink_metadata() {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Some(format!("{path} goes through a link or a file")),
            Err(_) => return None,
        }
    }
    None
}

/// Moves what came to its place in `root`, over what is there. Nothing moves when one of them can't: it leads outside, or
/// a folder is where a file goes.
pub fn place(root: &Path, got: &[(Entry, PathBuf)]) -> Result<()> {
    let solid: HashSet<&Path> = got.iter().filter(|(e, _)| e.kind != Kind::Dir).map(|(e, _)| Path::new(&e.path)).collect();
    for (e, _) in got {
        ensure!(!Path::new(&e.path).ancestors().skip(1).any(|p| solid.contains(p)), "{} goes through a link or a file", e.path);
        if let Some(why) = blocked(root, &e.path) {
            bail!("{why}");
        }
        if let Ok(m) = root.join(&e.path).symlink_metadata() {
            ensure!(m.is_dir() == (e.kind == Kind::Dir), "{} is a folder on one Mac and not on the other", e.path);
        }
    }
    // Links last, and each folder looked at again: a link that came can't lead a file that came with it elsewhere.
    let links = |link: bool| got.iter().filter(move |(e, _)| matches!(e.kind, Kind::Link { .. }) == link);
    for (e, aside) in links(false).chain(links(true)) {
        let to = root.join(&e.path);
        match &e.kind {
            Kind::Dir => folders(root, &e.path, false)?,
            Kind::File { .. } => {
                folders(root, parent(&e.path), false)?;
                fs::rename(aside, &to).with_context(|| format!("can't write {}", e.path))?;
            }
            Kind::Link { to: target } => {
                folders(root, parent(&e.path), false)?;
                let _ = fs::remove_file(&to);
                link(target, &to).with_context(|| format!("can't write {}", e.path))?;
            }
        }
    }
    Ok(())
}

fn link(target: &str, at: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, at);
    #[cfg(not(unix))]
    {
        let _ = (target, at);
        Err(ErrorKind::Unsupported.into())
    }
}

/// Whether a link at `path` in `root` that points to `to` stays in `root`. It may go up only at its start: after a link's
/// name, `..` goes up from where that link leads. `root` itself must have no link in it.
pub fn link_stays(root: &Path, path: &str, to: &str) -> bool {
    let mut at: Vec<_> = Path::new(parent(path)).components().collect();
    let mut down = false;
    for c in Path::new(to).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if !down && at.pop().is_some() => {}
            Component::Normal(_) => {
                down = true;
                at.push(c);
            }
            _ => return false,
        }
    }
    // Nor out by a link that is there already.
    let mut target = root.join(at.iter().collect::<PathBuf>());
    loop {
        match target.canonicalize() {
            Ok(real) => return real.starts_with(root),
            Err(_) if target.symlink_metadata().is_ok() || !target.pop() => return false,
            Err(_) => {}
        }
    }
}

/// Makes folder `at` in `root` the same as `entries`, the folder on the other Mac, and returns the files it still needs:
/// those it lacks or has in another version. What the other Mac doesn't have goes.
pub fn mirror(root: &Path, at: &str, entries: &[Entry]) -> Result<Vec<String>> {
    folders(root, at, true)?;
    unlock_all(&root.join(at))?;
    let want: HashMap<&str, &Entry> = entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let mut same = HashSet::new();
    for e in walk(root, at)? {
        let full = root.join(&e.path);
        if want.get(e.path.as_str()) == Some(&&e) {
            same.insert(e.path);
        } else if let Err(why) = if e.kind == Kind::Dir { fs::remove_dir_all(full) } else { fs::remove_file(full) }
            // Not found: it went with its folder.
            && why.kind() != ErrorKind::NotFound
        {
            return Err(why).with_context(|| format!("can't take away the old {}", e.path));
        }
    }
    let mut need = vec![];
    for e in entries.iter().filter(|e| !same.contains(&e.path)) {
        ensure!(plain(&e.path) && under(&e.path, at), "{} isn't in the folder", e.path);
        match &e.kind {
            Kind::Dir => folders(root, &e.path, true)?,
            Kind::Link { to } => link(to, &root.join(&e.path))?,
            Kind::File { .. } => need.push(e.path.clone()),
        }
    }
    Ok(need)
}
