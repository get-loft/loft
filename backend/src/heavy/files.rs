//! The files a heavy job on a Helper Mac needs and makes. Both sides use it: Loft sends the job's folder from the agent's
//! workspace and takes the results in, and the Helper Mac does the reverse (helper.rs).
//!
//! A folder travels as its list first ([`walk`]). The Helper Mac makes its copy the same ([`mirror`]). For the files it
//! seems to have, there or in another of the agent's copies, it asks for their checksums ([`sums`]), and takes its own when
//! they match (copies.rs). It asks only for the others. Files are sent one after the other, each a JSON line that
//! says what it is and then its bytes ([`pack`]). They are kept aside ([`Unpack`]) and moved where they belong only once
//! they are all there ([`place`]), never through a link.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use aws_lc_rs::digest;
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

/// How long nothing may be sent while a file is read for its checksum. The helper gives a call up after a minute without a
/// word (helper.rs), and the next one would read the file from its start again.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 5 });

/// The SHA-256 of what a file holds.
pub type Sum = [u8; 32];

/// A file, with its checksum.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summed {
    #[serde(flatten)]
    pub entry: Entry,
    pub sum: Sum,
}

/// How many checksums are remembered, about 100 bytes each.
const REMEMBERED: usize = 500_000;

/// The checksums taken since this program started.
static SUMS: LazyLock<Sums> = LazyLock::new(Sums::default);

/// Checksums by file (its disk and its number there), each with what changes when the file does, so none is read again
/// before that.
#[derive(Default)]
struct Sums(Mutex<HashMap<(u64, u64), (Stamp, Sum)>>);

/// A file's size, when it was written, and when anything about it last changed, which no program can set back where the
/// file system [`keeps_changes`]. A program that writes through a memory mapping may leave them all as they were: on a Mac
/// until it closes the mapping, on Linux also after.
type Stamp = [i64; 5];

#[cfg(unix)]
fn stamp(m: &fs::Metadata) -> ((u64, u64), Stamp) {
    use std::os::unix::fs::MetadataExt;
    ((m.dev(), m.ino()), [m.size() as i64, m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()])
}

/// Whether the file system `f` is on says when a file last changed. exFAT and FAT give the time it was written for it,
/// which a program may set, HFS+ says nothing of a write through a memory mapping, even once that is closed, and a network
/// drive says what its server likes: only those known to are trusted.
#[cfg(unix)]
fn keeps_changes(f: &fs::File) -> bool {
    // SAFETY: a system call that fills `on`, for a file that is open.
    let on = unsafe {
        let mut on: libc::statfs = std::mem::zeroed();
        if libc::fstatfs(std::os::fd::AsRawFd::as_raw_fd(f), &mut on) != 0 {
            return false;
        }
        on
    };
    #[cfg(target_os = "macos")]
    // SAFETY: the system ends the name in NUL.
    return matches!(unsafe { std::ffi::CStr::from_ptr(on.f_fstypename.as_ptr()) }.to_bytes(), b"apfs");
    // ext4 (and ext2 and ext3), btrfs and XFS.
    #[cfg(not(target_os = "macos"))]
    return matches!(on.f_type as i64, 0xef53 | 0x9123_683e | 0x5846_5342);
}

impl Sums {
    /// The file at `path` in `root`, as it is `now`. While it is read, `on` is asked whether to go on.
    fn of(&self, root: &Path, path: &str, now: SystemTime, on: impl FnMut() -> bool) -> std::io::Result<Summed> {
        let mut f = open(root, path)?;
        let m = f.metadata()?;
        if !m.is_file() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let entry = Entry { path: path.into(), kind: file_kind(&m) };
        #[cfg(unix)]
        {
            let (id, was) = stamp(&m);
            if let Some((_, sum)) = self.lock().get(&id).filter(|(s, _)| *s == was) {
                return Ok(Summed { entry, sum: *sum });
            }
            let sum = checksum(&mut f, on)?;
            if stamp(&f.metadata()?).1 != was {
                return Err(std::io::Error::other("it changed while it was read"));
            }
            // One that just changed could change again within the same tick of the disk's clock.
            let settled = now.duration_since(UNIX_EPOCH).is_ok_and(|d| was[3] + 2 <= d.as_secs() as i64);
            if settled && keeps_changes(&f) {
                let mut all = self.lock();
                if all.len() >= REMEMBERED {
                    all.clear();
                }
                all.insert(id, (was, sum));
            }
            Ok(Summed { entry, sum })
        }
        // Windows doesn't say when a file last changed, only what a program may set: it is read each time.
        #[cfg(not(unix))]
        {
            let _ = (self, now);
            let sum = checksum(&mut f, on)?;
            if file_kind(&f.metadata()?) != entry.kind {
                return Err(std::io::Error::other("it changed while it was read"));
            }
            Ok(Summed { entry, sum })
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(u64, u64), (Stamp, Sum)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The checksum of what is left to read of `f`, as long as `on` says to go on.
pub fn checksum(f: &mut fs::File, mut on: impl FnMut() -> bool) -> std::io::Result<Sum> {
    let (mut sum, mut buf) = (digest::Context::new(&digest::SHA256), vec![0; CHUNK]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(sum.finish().as_ref().try_into().expect("a SHA-256 has 32 bytes")),
            n if on() => sum.update(&buf[..n]),
            _ => return Err(std::io::Error::other("it isn't needed any more")),
        }
    }
}

/// The file at `path` in `root` as it is now, with its checksum. It is read only when it changed since the last time, or
/// when its file system can't tell ([`keeps_changes`]).
pub fn summed(root: &Path, path: &str) -> std::io::Result<Summed> {
    SUMS.of(root, path, SystemTime::now(), || true)
}

/// Gives `send` a line with each of `paths` that is a file in `root`, [`Summed`], until it says no. One that can't be read
/// is left out: asked for, [`pack`] says why. While a big one is read it gets an empty line now and then.
pub fn sums(root: &Path, paths: &[String], mut send: impl FnMut(Vec<u8>) -> bool) {
    let (mut said, mut there) = (Instant::now(), true);
    for path in paths {
        let on = || {
            if said.elapsed() < QUIET {
                return true;
            }
            there = send(b"\n".to_vec());
            said = Instant::now();
            there
        };
        if let Ok(file) = SUMS.of(root, path, SystemTime::now(), on) {
            there = send(format!("{}\n", json!(file)).into_bytes());
        }
        if !there {
            return;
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
            date(f, *mtime, *mode)?;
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

/// Gives `f` its time and mode.
pub fn date(f: &fs::File, mtime: i64, mode: u32) -> std::io::Result<()> {
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_nanos(mtime.max(0) as u64))?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(mode & 0o777))?;
    #[cfg(not(unix))]
    let _ = mode;
    Ok(())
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_again_only_once_it_changed_whatever_its_size_and_time_say() {
        let dir = crate::testdir::TempDir::new("sums");
        let root = dir.canonicalize().unwrap();
        let write = |text: &str| {
            fs::write(root.join("f"), text).unwrap();
            date(&fs::File::options().write(true).open(root.join("f")).unwrap(), 1_000_000_000, 0o644).unwrap();
        };
        let sum = |text: &str| -> Sum { <sha2::Sha256 as sha2::Digest>::digest(text).into() };
        let sums = Sums::default();
        let of = |later: u64| sums.of(&root, "f", SystemTime::now() + Duration::from_secs(later), || true).unwrap().sum;

        write("one");
        assert!(keeps_changes(&fs::File::open(root.join("f")).unwrap()), "this test needs its temp folder on APFS, ext4, btrfs or XFS");
        assert_eq!(of(0), sum("one"));
        assert!(sums.lock().is_empty(), "it changed just now, so it may again with the same times");
        assert_eq!(of(10), sum("one"));
        // Another sum is remembered for it: that one comes back, as the file isn't read.
        sums.lock().values_mut().for_each(|(_, s)| *s = [7; 32]);
        assert_eq!(of(10), [7; 32]);

        std::thread::sleep(Duration::from_millis(50));
        write("two");
        assert_eq!(of(10), sum("two"));

        std::os::unix::fs::symlink("f", root.join("link")).unwrap();
        let mut said = vec![];
        super::sums(&root, &["link", "gone", "f"].map(String::from), |line| {
            said.extend(line);
            true
        });
        let said: Summed = serde_json::from_slice(&said).expect("one line, of the only file");
        assert_eq!(said, Summed { entry: Entry { path: "f".into(), kind: Kind::File { size: 3, mtime: 1_000_000_000, mode: 0o644 } }, sum: sum("two") });
    }

    /// Folders on disks that aren't known to say when a file last changed: exFAT and HFS+ on a Mac, memory on Linux.
    fn unsure() -> Vec<PathBuf> {
        #[cfg(target_os = "macos")]
        return ["ExFAT", "HFS+"].map(|kind| {
            let dir = crate::testdir::for_this_test(kind).canonicalize().unwrap();
            let (image, at) = (dir.join("disk.dmg"), dir.join("disk"));
            let hdiutil = |args: &[&std::ffi::OsStr]| crate::sys::command("hdiutil").args(args).output().unwrap();
            let made = hdiutil(&["create".as_ref(), "-size".as_ref(), "8m".as_ref(), "-fs".as_ref(), kind.as_ref(), "-volname".as_ref(), "loft-test".as_ref(), image.as_ref()]);
            assert!(made.status.success(), "{made:?}");
            let on = hdiutil(&["attach".as_ref(), "-nobrowse".as_ref(), "-mountpoint".as_ref(), at.as_ref(), image.as_ref()]);
            assert!(on.status.success(), "{on:?}");
            let mounted = at.clone();
            crate::testdir::on_end(move || {
                let _ = crate::sys::command("hdiutil").args(["detach", "-force"]).arg(mounted).output();
            });
            at
        })
        .into();
        #[cfg(not(target_os = "macos"))]
        {
            let at = PathBuf::from(format!("/dev/shm/loft-unsure-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&at).unwrap();
            let made = at.clone();
            crate::testdir::on_end(move || {
                let _ = fs::remove_dir_all(made);
            });
            vec![at]
        }
    }

    #[test]
    fn a_file_is_read_each_time_where_the_disk_may_not_say_that_it_changed() {
        for root in unsure() {
            let write = |text: &str| {
                // In its place, as `rsync --inplace` does.
                let mut f = fs::File::options().write(true).create(true).truncate(false).open(root.join("f")).unwrap();
                f.write_all(text.as_bytes()).unwrap();
                date(&f, 1_000_000_000_000_000_000, 0o644).unwrap();
            };
            let sums = Sums::default();
            let of = || sums.of(&root, "f", SystemTime::now() + Duration::from_secs(10), || true).unwrap().sum;
            write("one");
            let one = of();
            write("two");
            assert_ne!(of(), one);
            assert!(sums.lock().is_empty(), "{}", root.display());
        }
    }

    #[test]
    fn a_big_file_is_not_read_in_silence_nor_once_nobody_listens() {
        let dir = crate::testdir::TempDir::new("quiet");
        let root = dir.canonicalize().unwrap();
        fs::write(root.join("f"), vec![7; 3 * CHUNK]).unwrap();
        let said = |most: usize| {
            let mut said = vec![];
            super::sums(&root, &["f".into(), "f".into()], |line| {
                said.push(line);
                said.len() < most
            });
            said
        };
        let all = said(usize::MAX);
        let (file, empty) = all.split_last().unwrap();
        assert!(empty.len() >= 3 && empty[..3].iter().all(|l| l == b"\n"), "one for each part read");
        assert!(serde_json::from_slice::<Summed>(file).is_ok());
        // The first word finds nobody there: the second file isn't even begun.
        assert_eq!(said(1), [b"\n"]);
    }
}
