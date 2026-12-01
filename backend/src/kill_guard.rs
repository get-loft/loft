//! The `PreToolUse` hook on Bash that Loft gives every agent. Kills an agent runs by name (`kill`, `pkill`,
//! `killall`) go through Loft, which lets them stop only the agent's own processes and asks the user about any
//! other (processes.rs). This hook spots the kills that would skip it, because they don't run Loft's `kill`
//! function or the commands it puts first on PATH:
//! - the real command by path (`/bin/kill`, `/usr/bin/pkill`), or on Windows by another spelling (`taskkill.exe`,
//!   `TASKKILL`, `C:\Windows\System32\taskkill.exe`) that skips the function;
//! - through `sudo` or `doas`, which reset PATH, or `command` or `builtin`, which skip functions;
//! - a `kill` in another shell's script (`sh -c 'kill 123'`, `bash.exe <<EOF`, `watch 'kill 1'`), where that shell's
//!   own builtin runs, and on Windows any kill `cmd` runs (`cmd //c taskkill //PID 123`, `cmd /d/c "taskkill/pid 1"`,
//!   `start "" taskkill ...`), which finds the real taskkill;
//! - with PATH emptied, changed or unset (`env -i kill 1`, `PATH=/bin; xargs kill`), which finds the real command.
//!
//! On Windows Loft's functions include `taskkill`. It refuses those, telling the agent to run the kill by name, where Loft asks the user about any process that
//! isn't the agent's. (A hook's "ask" doesn't reach the user: in auto mode Claude Code's classifier answers it.)
//! A command that runs PowerShell (`powershell`, `pwsh`), `wmic` or `tskill`, which can stop any process in ways it
//! can't read, goes to Loft instead (`POST /guard/<agent id>`), which asks the user. Everything else runs.
//!
//! Claude runs it before every Bash call, so it is a plain scan of the command's shell text, in this binary
//! (`loft kill-guard`) and before any runtime starts. It looks through wrappers (`xargs`, `find -exec`, `watch`,
//! `env -S`, ...), `sh -c`, `eval`, and shells that read their script from a heredoc or a piped `echo`.
//!
//! It also asks the user before a command changes one of the user's own project checkouts, which agents must leave
//! alone: they work in their own clones under `agent-local-storage`. Every git command but the ones that only read
//! (`status`, `log`, `diff`, `fetch`, `branch` listing, ...) and a build or install (`cargo build`, `pnpm install`,
//! `xcodebuild`) in a folder outside `agent-local-storage` goes to Loft (`POST /guard/<agent id>`), which asks the
//! user about each such folder under the projects folder. The folder is the command's working directory, as `cd`,
//! `cd -`, `pushd` and `popd` leave it (a subshell's stays in it), or the one a folder option names (`git -C`,
//! `--work-tree`, `--git-dir`, `GIT_DIR`, `GIT_WORK_TREE`, `--manifest-path`, `pnpm --dir`, `npm --prefix`).
//! Left out on purpose: `make`, `pnpm run <script>` and other scripts, which may do anything.
//!
//! Its limits, which the prompt rule covers: it guards against honest mistakes, not an agent set on evading it. It
//! reads shell text, so it doesn't see a script file the agent writes and runs, a command name built at run time
//! (`k=/bin/kill; $k 123`), Loft's functions unset or redefined (`unset -f kill`, `alias kill=...`), or other
//! languages sending a signal (osascript, python, node). It fails open: input it can't read lets the command run.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

/// The argument that makes this binary run as the hook.
pub const ARG: &str = "kill-guard";
/// Where the hook asks Loft about a change to a user's checkout: `http://127.0.0.1:<port>/guard/<agent id>`, in
/// claude's environment.
pub const URL_VAR: &str = "LOFT_GUARD_URL";

const REFUSAL: &str = "Loft refused this command: it runs kill, pkill, killall or taskkill by path or another \
spelling (`taskkill.exe`), through sudo, `command` or `builtin`, as another shell's `kill` or inside `cmd`, with PATH \
changed, where Loft can't tell whose processes it stops. Run kill, \
pkill or killall (or taskkill on Windows) by name, right in your command: Loft lets them stop your own processes, and \
asks the user before stopping any other.";

/// Runs as the hook: reads Claude Code's hook input on stdin and exits 2, which blocks the call and shows stderr to
/// the agent, for a kill that skips Loft's or a change to a user's checkout the user didn't allow. Input it can't
/// read passes, and so does a change when Loft doesn't answer.
pub fn hook() -> ! {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    if let Err(why) = check(&input) {
        eprintln!("{why}");
        std::process::exit(2);
    }
    // Loft gives every run a GIT_CEILING_DIRECTORIES (agents.rs), which claude passes on to this hook and the command.
    let ceiling: Vec<PathBuf> = std::env::var_os("GIT_CEILING_DIRECTORIES").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    let changes = outside_changes(&input, &ceiling);
    let unwatched = unwatched_in(&input);
    if let (false, Ok(url)) = (changes.is_empty() && unwatched.is_none(), std::env::var(URL_VAR)) {
        let body = json!({ "changes": changes, "unwatched": unwatched });
        if let Ok(v) = crate::processes::post(&url, &body.to_string())
            && v["allow"] == false
        {
            eprintln!("{}", v["message"].as_str().unwrap_or_default());
            std::process::exit(2);
        }
    }
    std::process::exit(0)
}

/// The `hooks` of a settings file that installs the hook, run as `exe kill-guard` (by its Git Bash path on Windows, where
/// Claude Code runs hooks in Git Bash, and by the build an update set aside while it builds the next one, see
/// `processes::pick_loft`). It may wait for the user that long.
pub fn hooks(exe: &std::path::Path) -> Value {
    hooks_on(exe, cfg!(windows))
}

fn hooks_on(exe: &std::path::Path, windows: bool) -> Value {
    let command = if windows {
        format!("{}\"$l\" {ARG}", crate::processes::pick_loft(exe))
    } else {
        format!("'{}' {ARG}", crate::sys::bash_path(exe).replace('\'', r"'\''"))
    };
    let timeout = crate::agents::TOOL_WAIT.as_secs();
    json!({ "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": command, "timeout": timeout }] }] })
}

/// The changes a hook input's command makes to checkouts outside `agent-local-storage`, run under the git `ceiling`.
fn outside_changes(input: &str, ceiling: &[PathBuf]) -> Vec<Change> {
    let Ok(v) = serde_json::from_str::<Value>(input) else { return vec![] };
    let Some(command) = v["tool_input"]["command"].as_str() else { return vec![] };
    // On Windows the folder may come in Git Bash's form (`/c/Users/me`).
    let Some(cwd) = v["cwd"].as_str().map(|c| PathBuf::from(&*crate::sys::from_bash_path(c))).or_else(|| std::env::current_dir().ok()) else { return vec![] };
    // Loft's ceiling is the storage folder.
    let storage = ceiling.first().map(|c| real(c.clone())).unwrap_or_default();
    // A command too deep for Loft to check asks wherever it runs, even from an agent's own workspace.
    checkout_changes(command, &cwd, ceiling).into_iter().filter(|c| c.command == TOO_COMPLEX || !crate::storage::holds_in(&c.folder, &storage)).collect()
}

fn check(input: &str) -> Result<(), &'static str> {
    let v: Value = serde_json::from_str(input).unwrap_or_default();
    match v["tool_input"]["command"].as_str() {
        Some(command) if unscoped(command) => Err(REFUSAL),
        _ => Ok(()),
    }
}

/// Whether `command` runs a kill that skips Loft's (see the module docs).
pub fn unscoped(command: &str) -> bool {
    let f = scan(command, 0, false);
    f.unscoped || (f.kill && f.path)
}

/// The program from `UNWATCHED` that `command` runs (`powershell -Command "Stop-Process ..."`, `cmd //c tskill 12`),
/// through the same wrappers, shells and cmd lines as a kill: Loft asks the user before it runs.
pub fn unwatched(command: &str) -> Option<&'static str> {
    scan(command, 0, false).asks
}

/// A command that runs a program from `UNWATCHED`, which Loft asks the user about.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Unwatched {
    pub program: String,
    pub command: String,
}

/// The `Unwatched` of a hook input's command, if it runs one.
fn unwatched_in(input: &str) -> Option<Unwatched> {
    let v: Value = serde_json::from_str(input).ok()?;
    let command = v["tool_input"]["command"].as_str()?;
    unwatched(command).map(|p| Unwatched { program: p.into(), command: command.into() })
}

// ---- changes to a checkout ----------------------------------------------

/// A command that changes the checkout in `folder`.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub folder: PathBuf,
    /// The simple command that does it, as its words.
    pub command: String,
}

/// Package manager commands that build or install into the folder they run in.
const PM_CHANGES: &[&str] = &["install", "i", "ci", "add", "remove", "rm", "uninstall", "update", "up", "build"];
/// cargo commands that write into the folder (`target/`, `Cargo.lock`).
const CARGO_CHANGES: &[&str] = &["build", "b", "run", "r", "test", "t", "check", "c", "clean", "update", "install", "add", "remove"];

/// Where a command runs, as the commands before it leave it: its folder (None when the guard can't tell, as after
/// `cd "$dir"`), the folder before the last `cd` (for `cd -`) and the `pushd` stack. A `cd -` or `popd` past what the
/// command set goes to where it started: the agent's own folder, which may be inside the user's checkout.
#[derive(Clone, Default)]
struct Dirs {
    start: Option<PathBuf>,
    cwd: Option<PathBuf>,
    old: Option<PathBuf>,
    stack: Vec<Option<PathBuf>>,
    /// The folders git doesn't look in or above for a repository, from a folder below one (GIT_CEILING_DIRECTORIES).
    ceiling: Vec<PathBuf>,
    /// The shell has `cd`'d (or `pushd`/`popd`'d) since the command began.
    moved: bool,
    /// The folders an earlier command of the line set `GIT_DIR` or `GIT_WORK_TREE` to (`export GIT_DIR=x/.git`): git uses them.
    git_env: Vec<PathBuf>,
}

impl Dirs {
    /// `path` from the current folder; an absolute one (`/x`, `~/x`, `$HOME/x`) even when that is unknown. With `..`
    /// after a link going up from where the link points, as git and the kernel do.
    fn at(&self, path: &str) -> Option<PathBuf> {
        self.resolve(path, true)
    }

    /// The same with `..` folded as text, as the shell does for `cd` and Node does for a path it is given.
    fn at_text(&self, path: &str) -> Option<PathBuf> {
        self.resolve(path, false)
    }

    fn resolve(&self, path: &str, physical: bool) -> Option<PathBuf> {
        // `~+` is the current folder.
        if let Some(rest) = path.strip_prefix("~+").filter(|r| r.is_empty() || r.starts_with('/')) {
            return resolve(self.cwd.as_deref()?, &format!(".{rest}"), physical);
        }
        let absolute = path.starts_with(['/', '~']) || path.starts_with("$HOME") || path.starts_with("${HOME}");
        resolve(if absolute { Path::new("/") } else { self.cwd.as_deref()? }, path, physical)
    }

    /// Moves to `to`. Leaving a folder the guard couldn't tell keeps the last one it could as `old`.
    fn cd(&mut self, to: Option<PathBuf>) {
        if let Some(from) = std::mem::replace(&mut self.cwd, to) {
            self.old = Some(from);
        }
    }

    /// The shell is in a folder the guard can't tell (`cd "$dir"`, `cd +1`). The one it left stays among the places a
    /// command then asks about.
    fn lose(&mut self) {
        self.cd(None);
    }

    /// `env -C <folder>` for each of `chdir`: a relative one goes from the one before.
    fn enter(&mut self, chdir: &[&str]) {
        for d in chdir {
            // A variable or a substitution: where env goes is known only to the shell.
            self.cwd = if folder_expands(d) { None } else { self.at(d) };
        }
    }

    /// `GIT_DIR` or `GIT_WORK_TREE` is set to `value`: git uses that folder.
    fn set_git_env(&mut self, value: &str) {
        if let Some(p) = self.at(value).filter(|_| !folder_expands(value)) {
            self.git_env.push(if p.ends_with(".git") { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p });
        }
    }

    /// The folders the shell has been in during the command that it may go back to (`cd -`, `popd`).
    fn visited(&self) -> Vec<PathBuf> {
        self.stack.iter().flatten().chain(self.old.iter()).cloned().collect()
    }
}

/// Every change `command`, run in `cwd` with git's `ceiling` folders (GIT_CEILING_DIRECTORIES), makes to a checkout
/// (see the module docs), each folder once. A command the guard can't place (`cd "$dir"`) asks about the checkout around
/// where it may run. The ceiling counts only for a command that is plain git (`plain_git`); any other can move it, so it
/// has none.
pub(crate) fn checkout_changes(command: &str, cwd: &Path, ceiling: &[PathBuf]) -> Vec<Change> {
    let mut found = vec![];
    let start = Some(cwd.to_path_buf());
    let ceiling: Vec<PathBuf> = ceiling.iter().filter(|c| c.is_absolute()).map(|c| real(c.clone())).collect();
    let ceiling = if plain_git(command, cwd, &ceiling) { ceiling } else { vec![] };
    changes(command, &mut Dirs { start: start.clone(), cwd: start, ceiling, ..Default::default() }, 0, &mut found);
    let mut out: Vec<Change> = vec![];
    for c in found {
        // A symlink into a user's checkout counts as that checkout.
        let folder = real(c.folder);
        // Each folder once, and the ask of a command too deep to follow once besides.
        let too_complex = c.command == TOO_COMPLEX;
        if !out.iter().any(|o| (o.command == TOO_COMPLEX) == too_complex && (too_complex || o.folder == folder)) {
            out.push(Change { folder, ..c });
        }
    }
    out
}

/// The command of the Change a command gets when its shell text nests deeper than `MAX_DEPTH`.
const TOO_COMPLEX: &str = "(too complex for Loft to check)";

/// Shell text nested deeper than this (`sh -c "eval '...'"`) isn't scanned: a kill there runs, and a command there asks.
/// It keeps the hook from running on and on.
const MAX_DEPTH: usize = 8;

fn changes(text: &str, dirs: &mut Dirs, depth: usize, out: &mut Vec<Change>) {
    if depth > MAX_DEPTH {
        // Too deep to follow: it asks, in the folder it starts in, wherever that is.
        let folder = dirs.start.as_deref().map(outermost_checkout).unwrap_or_default();
        out.push(Change { folder, command: TOO_COMPLEX.into() });
        return;
    }
    let cmds = parse(text);
    run(&cmds, dirs, depth, out);
}

/// The commands `cmds` (a parse), run in order.
fn run(cmds: &[Cmd], dirs: &mut Dirs, depth: usize, out: &mut Vec<Change>) {
    // The folders as each open subshell found them, to go back to when it ends.
    let mut saved: Vec<(usize, Dirs)> = vec![];
    for (i, cmd) in cmds.iter().enumerate() {
        let scope = &cmd.scope;
        while saved.last().is_some_and(|(s, _)| !scope.contains(s)) {
            *dirs = saved.pop().unwrap().1;
        }
        for &s in &scope[saved.len()..] {
            saved.push((s, dirs.clone()));
        }
        let all = &cmd.words;
        // `export GIT_DIR=x`, `declare -x GIT_DIR=x`, `GIT_DIR=x;`: later git commands use that folder.
        if all.first().is_some_and(|w| matches!(base(w), "export" | "declare" | "typeset" | "readonly" | "local")) || all.iter().all(|w| assignment(w).is_some()) {
            for v in all.iter().filter_map(|w| w.strip_prefix("GIT_WORK_TREE=").or(w.strip_prefix("GIT_DIR="))) {
                dirs.set_git_env(v);
            }
        }
        // A function's name (`cd() { … }`) isn't a command.
        if cmd.defines {
            continue;
        }
        // A here-document body may run commands (`$(…)`, backticks), whatever command reads it (a herestring's are parsed).
        for t in substitutions(&cmd.expands) {
            changes(&t, &mut dirs.clone(), depth + 1, out);
        }
        let words = match unwrap(all, &mut false) {
            Run::Words(words) => words,
            Run::Text(text, used) => {
                // Text `env -C <folder> -S '...'` runs is run from that folder.
                let mut inner = dirs.clone();
                inner.enter(&env_chdir(&all[..used]));
                changes(&text, &mut inner, depth + 1, out);
                continue;
            }
        };
        let live = &cmd.live[all.len() - words.len()..];
        // `GIT_DIR=x git ...`, `env GIT_WORK_TREE=x git ...`
        let vars: Vec<&String> = all[..all.len() - words.len()].iter().filter(|w| assignment(w).is_some()).collect();
        let Some((name, args)) = words.split_first() else {
            continue;
        };
        let unknown = |dirs: &Dirs| unknown_in(dirs, None).into_iter().map(|folder| Change { folder, command: words.join(" ") });
        // `source <(…)` and `. =(…)` run text the command makes.
        if matches!(name.as_str(), "source" | ".") && args.iter().any(|a| a.contains("<(") || a.contains("=(")) {
            out.extend(unknown(dirs));
            continue;
        }
        // `source` runs a script in this shell: one from stdin (a heredoc) is read here; a file named by an expansion
        // or stdin may end anywhere.
        if matches!(name.as_str(), "source" | ".") {
            let body = shell_script(cmds, i, &["-s".to_string()]).unwrap_or_default();
            changes(&body, dirs, depth + 1, out);
            let file = args.iter().find(|a| !a.starts_with('-') || a.len() == 1);
            if file.is_none_or(|f| f == "-" || expands(f) || f.contains("/dev/")) {
                dirs.lose();
            }
            continue;
        }
        // A shell the guard doesn't read (`tcsh -c 'cd x; …'`, `fish --command`): what it runs is unknown, whatever its flags.
        // So is a command word from an expansion (`$X -C d reset`), braces or a glob (`pnpm{,} install`, `/bin/p*`).
        if (!shell_name(&program(name.trim_start_matches('='))) && unread_shell(name)) || expands(name) || (live.first().copied().unwrap_or(false) && !matches!(name.as_str(), "[" | "[[")) {
            out.extend(unknown(dirs));
            continue;
        }
        let (args, live) = (args, &live[1..]);
        // zsh's `=zsh` is the path of `zsh`. A program is found under any case and Windows extension (`GIT`, `git.exe`);
        // a builtin only as written (`program`).
        let prog = program(base(name.trim_start_matches('=')));
        let name = prog.as_str();
        let chdir = env_chdir(&all[..all.len() - words.len()]);
        // Another program's `cd` or `eval` (`env cd x`, `/x/eval`) runs nothing in this shell: it doesn't move it.
        let builtin = shell_builtin(&all[..all.len() - words.len()], &cmd.quoted, &words[0]);
        let moved = dirs.moved;
        if builtin && matches!(name, "cd" | "chdir" | "pushd" | "popd") {
            dirs.moved = true;
        }
        let folders = match name {
            // zsh's other name for `cd`.
            "cd" | "chdir" if builtin => {
                let (physical, i) = dir_word(args);
                // zsh's `cd old new` swaps `old` for `new` in the path.
                let two_words = args.iter().filter(|a| !a.starts_with('-') && *a != "}").count() >= 2;
                match i.map(|i| (args[i].as_str(), live[i])) {
                    None => dirs.cd(dirs::home_dir()),
                    Some(("-" | "~-" | "$OLDPWD" | "${OLDPWD}", _)) => dirs.cd(dirs.old.clone().or(dirs.start.clone())),
                    // zsh's `cd -2`, `cd +1`: a folder of the stack, which the guard doesn't follow. After `--` it's a folder.
                    Some((d, _)) if two_words || (stack_entry(d) && !after_dashes(args, i)) => dirs.lose(),
                    // A variable, a substitution, a glob or braces: the guard can't tell where the shell lands.
                    Some((d, live)) if folder_expands(d) || hides(d, live) => dirs.lose(),
                    Some((d, _)) => dirs.cd(if physical { dirs.at(d) } else { dirs.at_text(d) }),
                }
                continue;
            }
            "pushd" if builtin => {
                let (physical, i) = dir_word(args);
                let from = dirs.cwd.clone();
                match i.map(|i| (args[i].as_str(), live[i])) {
                    // `pushd` swaps the top two folders.
                    None => {
                        let to = dirs.stack.pop();
                        dirs.stack.push(from);
                        match to {
                            None if moved => dirs.cd(dirs.start.clone()),
                            to => dirs.cd(to.flatten()),
                        }
                    }
                    // `pushd +1` rotates the stack, which the guard doesn't follow.
                    Some((d, live)) if ((stack_entry(d) || d == "-") && !after_dashes(args, i)) || folder_expands(d) || hides(d, live) => {
                        dirs.stack.push(from);
                        dirs.lose();
                    }
                    Some((d, _)) => {
                        dirs.stack.push(from);
                        dirs.cd(if physical { dirs.at(d) } else { dirs.at_text(d) });
                    }
                }
                continue;
            }
            "popd" if builtin => {
                // `popd`, `popd -q`: the top folder. Another entry (`popd +1`), or `-n`, isn't one the guard follows.
                let (_, i) = dir_word(args);
                match dirs.stack.pop() {
                    _ if args.iter().any(|a| a == "-n") || i.is_some() => dirs.lose(),
                    Some(to) => dirs.cd(to),
                    None => dirs.cd(dirs.start.clone()),
                }
                continue;
            }
            "cd" | "chdir" | "pushd" | "popd" => continue,
            "sh" | "bash" | "zsh" | "dash" | "ksh" => {
                if let Some(t) = shell_script(cmds, i, args) {
                    let mut inner = dirs.clone();
                    for v in vars.iter().filter_map(|v| v.strip_prefix("GIT_WORK_TREE=").or(v.strip_prefix("GIT_DIR="))) {
                        inner.set_git_env(v);
                    }
                    inner.enter(&chdir);
                    changes(&t, &mut inner, depth + 1, out);
                }
                continue;
            }
            "eval" => {
                if builtin {
                    changes(&args.join(" "), dirs, depth + 1, out);
                } else {
                    changes(&args.join(" "), &mut dirs.clone(), depth + 1, out);
                }
                continue;
            }
            _ => {
                // `env -C <folder> cmd` runs cmd there. Where the guard can't tell, each folder it may be in.
                let mut at = dirs.clone();
                at.enter(&chdir);
                match at.cwd {
                    Some(_) => command_folders(name, args, live, &vars, &mut at),
                    None => unknown_in(&at, None).into_iter().flat_map(|f| command_folders(name, args, live, &vars, &mut Dirs { cwd: Some(f), ..at.clone() })).collect(),
                }
            }
        };
        out.extend(folders.into_iter().map(|folder| Change { folder, command: words.join(" ") }));
    }
}

/// The texts `$( … )` and `` ` … ` `` in `s` run (a here-document body), each as written between its brackets.
fn substitutions(s: &str) -> Vec<String> {
    // A backslash before a newline joins the lines first (`$\<newline>(` is `$(`); an escaped backslash stays as it is.
    let mut c: Vec<char> = vec![];
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match (ch, chars.peek()) {
            ('\\', Some('\n')) => {
                chars.next();
            }
            ('\\', Some(_)) => {
                c.push(ch);
                c.extend(chars.next());
            }
            _ => c.push(ch),
        }
    }
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' {
            // `\`` and `\$(` are literal text.
            i += 2;
        } else if c[i] == '$' && c.get(i + 1) == Some(&'(') {
            // To the end of the body: a `)` in a quote, a pattern or after a backslash can't end it early.
            out.push(c[i + 2..].iter().collect());
            i += 2;
        } else if c[i] == '`' {
            // Up to the next backtick that isn't escaped, unescaped as the shell does. Each backtick starts one, whatever
            // pairing the ones before it would make: a backtick in a quote or a comment inside `$(…)` is only text.
            out.push(backtick_body(&c, i + 1, false).0.into_iter().collect());
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}
/// Where cd's and pushd's folder is among `args`, past their options (`-L`, `-P`, `-q`, bundles like `-LP`, up to and
/// including `--`), and whether `-P` is among them (zsh takes it over `-L` in any order). A lone `-` and a stack entry (`-2`, `+1`) are the word.
fn dir_word(args: &[String]) -> (bool, Option<usize>) {
    let mut physical = false;
    for (i, a) in args.iter().enumerate() {
        if a == "--" {
            return (physical, Some(i + 1).filter(|&n| n < args.len()));
        }
        if a.len() < 2 || !a.starts_with('-') || stack_entry(a) {
            return (physical, Some(i));
        }
        physical |= a.contains('P');
    }
    (physical, None)
}

/// Whether the word at `i` follows a `--`: a folder, whatever it looks like.
fn after_dashes(args: &[String], i: Option<usize>) -> bool {
    i.is_some_and(|i| i > 0 && args[i - 1] == "--")
}

/// `-2` or `+1`: an entry of the directory stack.
fn stack_entry(word: &str) -> bool {
    word.len() > 1 && word.starts_with(['-', '+']) && word[1..].bytes().all(|b| b.is_ascii_digit())
}

/// Each `-C <folder>`, `-C<folder>`, `--chdir=<folder>` or `--chdir <folder>` of the `env`s before a command, in order
/// (a relative one goes from the one before), as one option or bundled (`-iC <folder>`).
fn env_chdir(prefix: &[String]) -> Vec<&str> {
    let mut found = vec![];
    let mut it = prefix.iter().skip_while(|w| program(w) != "env").skip(1);
    while let Some(o) = it.next() {
        if let Some(d) = o.strip_prefix("--chdir=") {
            found.push(d);
        } else if o == "--chdir" {
            found.extend(it.next().map(String::as_str));
        } else if o.starts_with('-') && !o.starts_with("--") {
            // A bundle: options up to the first that takes a value, which is the rest of the word or the next word.
            let Some(at) = o.find(['C', 'u', 'P', 'S']) else { continue };
            let rest = &o[at + 1..];
            let value = if rest.is_empty() { it.next().map(String::as_str) } else { Some(rest) };
            if o.as_bytes()[at] == b'C' {
                found.extend(value);
            }
        }
    }
    found
}

/// The folders one command (not a `cd`, a shell or an `eval`) changes, run in `dirs`.
fn command_folders(name: &str, args: &[String], live: &[bool], vars: &[&String], dirs: &mut Dirs) -> Vec<PathBuf> {
    match name {
        // These read a folder option anywhere: a word from an expansion may be one (`npm install $K`).
        "cargo" | "npm" | "pnpm" | "yarn" | "bun" if hidden_arg(name, args) => with_named(unknown_in(dirs, None), &option_folders(dirs, args)),
        "git" => git_changes(dirs, vars, args, live),
        "cargo" => match flags(args, &["--manifest-path"], CARGO_CHANGES) {
            (manifests, Some(s)) if CARGO_CHANGES.contains(&s) => match manifests[..] {
                [] => dirs.cwd.clone().into_iter().collect(),
                _ => manifests
                    .iter()
                    .flat_map(|&m| match m {
                        m if folder_expands(m) => unknown_in(dirs, None),
                        m => dirs.at(m).and_then(|f| f.parent().map(Path::to_path_buf)).into_iter().collect(),
                    })
                    .collect(),
            },
            _ => vec![],
        },
        pm @ ("npm" | "pnpm" | "yarn" | "bun") => {
            let dir_flags: &[&str] = match pm {
                "npm" => &["--prefix", "-C"],
                "pnpm" => &["--dir", "-C"],
                _ => &["--cwd"],
            };
            // Node folds `..` as text, the kernel after the links: both are asked about.
            let folders = |dir: Option<&str>| match dir {
                None => dirs.cwd.clone().into_iter().collect::<Vec<_>>(),
                Some(d) if folder_expands(d) => unknown_in(dirs, None),
                Some(d) => [dirs.at_text(d), dirs.at(d)].into_iter().flatten().collect(),
            };
            let each = |dirs: Vec<&str>| if dirs.is_empty() { folders(None) } else { dirs.into_iter().flat_map(|d| folders(Some(d))).collect() };
            match flags(args, dir_flags, PM_CHANGES) {
                (dir, Some(s)) if PM_CHANGES.contains(&s) => each(dir),
                (dir, None) if pm == "yarn" => each(dir), // a bare `yarn` installs
                _ => vec![],
            }
        }
        "xcodebuild" => {
            let reads = ["-list", "-showBuildSettings", "-version", "-showsdks", "-showdestinations", "-help"];
            if args.iter().any(|a| reads.contains(&a.as_str())) {
                return vec![];
            }
            // The folder of the project or workspace it names builds there too.
            let named = args.windows(2).filter(|w| matches!(w[0].as_str(), "-project" | "-workspace")).map(|w| w[1].as_str());
            let named: Vec<PathBuf> = named.flat_map(|n| if folder_expands(n) { unknown_in(dirs, None) } else { dirs.at(n).and_then(|p| p.parent().map(Path::to_path_buf)).into_iter().collect() }).collect();
            dirs.cwd.clone().into_iter().chain(named).collect()
        }
        _ => vec![],
    }
}

/// Every value of the folder `options` in `args` (`--dir x`, `--dir=x`, `-Cx`, `-sC x`, `--dir` by a prefix of three or
/// more letters, as npm takes it), since a tool may take the last of a repeated one. And the subcommand: the first word
/// that isn't the word after an option, or is in `subs`; else the first word. (`--filter x` takes a value the guard can't
/// tell from a subcommand.)
fn flags<'a>(args: &'a [String], options: &[&str], subs: &[&str]) -> (Vec<&'a str>, Option<&'a str>) {
    let (mut values, mut words, mut after_option) = (vec![], vec![], false);
    // npm reads an attached value that starts with `-` as another option (`--tag=--prefix=x`).
    let mut items: Vec<&str> = vec![];
    for a in args {
        let mut a = a.as_str();
        items.push(a);
        while let Some(v) = a.strip_prefix('-').and_then(|_| a.split_once('=')).map(|(_, v)| v).filter(|v| v.starts_with('-')) {
            items.push(v);
            a = v;
        }
    }
    let mut it = items.into_iter();
    while let Some(a) = it.next() {
        let was = std::mem::replace(&mut after_option, false);
        let name = a.split_once('=').map_or(a, |(n, _)| n);
        let long = |o: &&str| o.starts_with("--") && name.len() > 2 && o.starts_with(name);
        let short = |o: &&str| !o.starts_with("--") && a.starts_with('-') && !a.starts_with("--") && a[1..].contains(&o[1..]);
        if options.iter().any(|o| long(o)) {
            // npm ignores an ambiguous prefix (`--pre`, `--pre=x`): the folder may be the current one.
            if !options.contains(&name) {
                values.push(".");
            }
            match a.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
                Some(v) => values.push(v),
                // The next word may be a value or the subcommand, so it's both.
                None if !options.contains(&name) => {
                    values.extend(it.clone().next());
                    after_option = true;
                }
                None => values.extend(it.next()),
            }
        } else if let Some(o) = options.iter().find(|o| short(o)) {
            let rest = a[1..].split_once(&o[1..]).map_or("", |(_, r)| r);
            let rest = rest.strip_prefix('=').unwrap_or(rest);
            match rest {
                "" => values.extend(it.next()),
                v => values.push(v),
            }
        } else if !a.starts_with(['-', '+']) {
            words.push((a, was));
        } else {
            after_option = true;
        }
    }
    let sub = words.iter().find(|w| !w.1 || subs.contains(&w.0)).or(words.first()).map(|w| w.0);
    (values, sub)
}

/// Whether an argument of cargo, npm, pnpm, yarn or bun comes from an expansion the guard can't read, other than the
/// attached value of an option that names no folder (`--filter=$PKG`; npm, yarn and bun read a value that starts with `-`
/// as an option: `npm --tag=$K`) or the script after `run`. A separate value (`npm --tag $K`) may be an option itself.
fn hidden_arg(tool: &str, args: &[String]) -> bool {
    const VALUED: &[&str] = &["--filter", "-F", "-p", "--package", "--workspace", "-w", "--features", "--bin", "--example", "--test", "--bench", "--target", "--profile", "--loglevel", "--reporter", "--registry", "--tag", "--jobs", "-j", "--color"];
    args.iter().enumerate().any(|(i, a)| {
        let run = i > 0 && matches!(args[i - 1].as_str(), "run" | "run-script") && args[..i - 1].iter().all(|b| b.starts_with('-'));
        let value = if a.starts_with('-') { a.split_once('=').map_or(a.as_str(), |(_, v)| v) } else { a.as_str() };
        folder_expands(value) && !run && !(matches!(tool, "cargo" | "pnpm") && a.split_once('=').is_some_and(|(o, _)| VALUED.contains(&o)))
    })
}

/// Git's own subcommands. Anything else may be an alias, which can run any shell command (`!…`).
const GIT_BUILTINS: &[&str] = &[
    "add", "am", "apply", "blame", "branch", "checkout", "cherry-pick", "clean", "clone", "commit", "config", "describe",
    "diff", "fetch", "grep", "init", "log", "ls-files", "merge", "mv", "pull", "push", "rebase", "remote", "reset", "restore",
    "revert", "rev-parse", "rm", "show", "stash", "status", "submodule", "switch", "tag", "worktree",
];

/// Git's global options that take no value and don't change where git looks or what it runs.
const GIT_PLAIN_OPTIONS: &[&str] = &["-p", "--paginate", "-P", "--no-pager", "--no-replace-objects", "--no-optional-locks", "--literal-pathspecs", "--no-advice"];

/// Whether `command` is plain git, so it runs with the run's GIT_CEILING_DIRECTORIES: only `git <subcommand> <args>`,
/// one or more joined by `&&` or `;`, each run directly (`plain_shell`), with only the global options git can't be
/// moved by and a built-in subcommand (`plain_git_args`). Anything else may move the ceiling, so the guard walks up.
fn plain_git(command: &str, cwd: &Path, ceiling: &[PathBuf]) -> bool {
    let cmds = if plain_shell(command) { parse(command) } else { vec![] };
    !cmds.is_empty()
        && cmds.iter().all(|c| match c.words.split_first() {
            Some((git, args)) if git == "git" => plain_git_args(args, cwd, ceiling),
            _ => false,
        })
}

/// Whether `command` has no shell feature but quotes, `;` and `&&`: no wrapper syntax, pipe, redirection, subshell,
/// expansion, glob, history, comment, background job or second line.
fn plain_shell(command: &str) -> bool {
    !command.contains(['$', '`', '\\', '|', '<', '>', '(', ')', '{', '}', '*', '?', '[', ']', '~', '#', '!', '\n']) && !command.replace("&&", "").contains('&')
}

/// Whether git's `args` are global options from `GIT_PLAIN_OPTIONS` or a `-C` inside a `ceiling` folder, then a
/// built-in subcommand. Any other option before the subcommand may take a value (`--namespace x`) or move git.
fn plain_git_args(args: &[String], cwd: &Path, ceiling: &[PathBuf]) -> bool {
    let mut it = args.iter().map(String::as_str);
    loop {
        match it.next() {
            Some("-C") => {
                if !it.next().is_some_and(|d| inside_ceiling(d, cwd, ceiling)) {
                    return false;
                }
            }
            Some(o) if GIT_PLAIN_OPTIONS.contains(&o) => {}
            Some(sub) => return GIT_BUILTINS.contains(&sub),
            None => return false,
        }
    }
}

/// Whether `dir`, from `cwd` with symlinks followed, is in one of the `ceiling` folders.
fn inside_ceiling(dir: &str, cwd: &Path, ceiling: &[PathBuf]) -> bool {
    resolve(cwd, dir, true).map(real).is_some_and(|d| ceiling.iter().any(|c| d.starts_with(c)))
}

/// The folders a git command changes, past its global options: its work tree (`--work-tree`, `GIT_WORK_TREE`) and
/// the checkout its repository is in (`--git-dir`, `GIT_DIR`), each by default the repository git finds from the
/// folder (`-C`): the nearest one up, which for an agent's workspace that isn't a clone is the user's checkout around
/// it. Every subcommand changes them but the ones that only read (`git_reads`).
///
/// What the shell expands (braces, globs) or an earlier command of this run may still make (a folder, a link, a
/// `.git` file) hides the folder or repository: then the answer is `unknown_in`.
fn git_changes(outer: &mut Dirs, vars: &[&String], args: &[String], live: &[bool]) -> Vec<PathBuf> {
    let mut dirs = outer.clone();
    let literal = named_folders(&dirs, vars, args);
    let (mut tree, mut git_dir) = (None, None);
    for v in vars {
        if let Some(d) = v.strip_prefix("GIT_WORK_TREE=") {
            tree = Some(dirs.at(d));
        } else if let Some(d) = v.strip_prefix("GIT_DIR=") {
            git_dir = Some(dirs.at(d));
        }
    }
    // Braces the shell expands before git sees them (`git -C {../..,reset} --hard`).
    let Some(args) = expand_args(args, live) else { return with_named(unknown_in(&dirs, None), &literal) };
    let hid = |k: usize| args.get(k).is_some_and(|(w, live)| hides(w, *live));
    let mut i = 0;
    let sub = loop {
        let Some((a, _)) = args.get(i) else { return vec![] };
        i += 1;
        let a = a.as_str();
        // An option or subcommand from an expansion (`git $K checkout .`) may be any of them.
        if expands(a) {
            return with_named(unknown_in(&dirs, None), &literal);
        }
        let value = |o: &str| a.strip_prefix(o).and_then(|r| r.strip_prefix('='));
        let takes_value = matches!(a, "-C" | "--work-tree" | "--git-dir" | "-c" | "--namespace" | "--config-env" | "--super-prefix");
        // A variable or a substitution in a folder option: the shell tells git where, the guard can't.
        let dir_option = matches!(a, "-C" | "--work-tree" | "--git-dir");
        if (dir_option && args.get(i).is_some_and(|(d, _)| folder_expands(d))) || ["--work-tree", "--git-dir"].iter().any(|o| value(o).is_some_and(folder_expands)) {
            return with_named(unknown_in(&dirs, None), &literal);
        }
        if hid(i - 1) || (takes_value && hid(i)) {
            let path = if takes_value && hid(i) { args.get(i).map(|w| w.0.as_str()) } else { value("--git-dir").or(value("--work-tree")) };
            return with_named(unknown_in(&dirs, path), &literal);
        }
        let mut next = || {
            i += 1;
            args.get(i - 1).and_then(|(d, _)| dirs.at(d))
        };
        match a {
            "-C" => {
                let to = next();
                dirs.cwd = to;
            }
            "--work-tree" => {
                tree = Some(next());
            }
            "--git-dir" => {
                git_dir = Some(next());
            }
            _ if value("--work-tree").is_some() => {
                tree = Some(value("--work-tree").and_then(|d| dirs.at(d)));
            }
            _ if value("--git-dir").is_some() => {
                git_dir = Some(value("--git-dir").and_then(|d| dirs.at(d)));
            }
            // `-c core.worktree=x` names the work tree as `--work-tree` does.
            "-c" => {
                // A key from an expansion (`-c $K=x`, `-c $E`) may be `core.worktree`.
                if args.get(i).is_some_and(|(w, _)| expands(w.split_once('=').map_or(w.as_str(), |(k, _)| k))) {
                    return with_named(unknown_in(&dirs, None), &literal);
                }
                if let Some((_, v)) = args.get(i).and_then(|(w, _)| w.split_once('=')).filter(|(k, _)| k.eq_ignore_ascii_case("core.worktree")) {
                    // A variable or a substitution, as in any folder option.
                    if folder_expands(v) {
                        return with_named(unknown_in(&dirs, None), &literal);
                    }
                    tree = Some(dirs.at(v));
                }
                i += 1;
            }
            "--config-env" if args.get(i).is_some_and(|(w, _)| w.to_ascii_lowercase().starts_with("core.worktree")) => {
                return with_named(unknown_in(&dirs, None), &literal);
            }
            _ if a.to_ascii_lowercase().starts_with("--config-env=core.worktree") => return with_named(unknown_in(&dirs, None), &literal),
            "--namespace" | "--config-env" | "--super-prefix" => i += 1,
            o if o.starts_with('-') => {}
            sub => break sub,
        }
    };
    let rest: Vec<&str> = args[i..].iter().map(|(w, _)| w.as_str()).collect();
    if git_reads(sub, &rest) || (sub == "config" && rest.iter().any(|a| matches!(*a, "--global" | "--system"))) {
        return vec![];
    }
    // GIT_DIR or GIT_WORK_TREE anywhere in the command: git may use a repository the guard can't follow. A relative
    // one is read from the folder `-C` moves to, not from the one before it.
    // `clone` and `init` make a new repository: in the folder they name, or the folder they run in, not the one around it.
    if let Some(valued) = match sub {
        "clone" => Some(&["--branch", "--origin", "--config", "--depth", "--reference", "--reference-if-able", "--template", "--separate-git-dir", "--upload-pack", "--jobs", "--filter", "--shallow-since", "--shallow-exclude", "--server-option", "--bundle-uri", "-b", "-o", "-c", "-u", "-j"][..]),
        "init" => Some(&["--initial-branch", "--template", "--separate-git-dir", "--object-format", "--ref-format", "-b"][..]),
        _ => None,
    } {
        let (mut words, mut git_dir) = (vec![], None);
        let mut it = rest.iter();
        while let Some(a) = it.next() {
            // Git takes a long option by any unique prefix (`--orig`, `--dep`, `--separate-g`).
            let (name, inline) = a.split_once('=').map_or((*a, None), |(n, v)| (n, Some(v)));
            let long = if name.starts_with("--") { valued.iter().copied().find(|v| *v == name).or_else(|| valued.iter().copied().find(|v| v.starts_with(name))) } else { valued.iter().copied().find(|v| *v == name) };
            match (long, inline) {
                (Some("--separate-git-dir"), Some(d)) => git_dir = Some(d),
                (Some("--separate-git-dir"), None) => git_dir = it.next().copied(),
                (Some(_), None) => drop(it.next()),
                (Some(_), Some(_)) => {}
                (None, _) if !a.starts_with('-') => words.push(*a),
                (None, _) => {}
            }
        }
        // `clone <repository> [<folder>]`, `init [<folder>]`, and the repository's own folder when it's apart.
        let target = words.get(if sub == "clone" { 1 } else { 0 });
        let target = target.map_or(dirs.cwd.clone(), |t| dirs.at(t));
        return [target, git_dir.and_then(|d| dirs.at(d))].into_iter().flatten().collect();
    }
    let found = dirs.cwd.map(|d| repo_root(d, &dirs.ceiling));
    // A `.git` file or link points at the repository, which may be another checkout's.
    let linked = found.as_deref().map(linked_repos).unwrap_or_default();
    // The checkout a `.git` folder belongs to.
    let repos: Vec<PathBuf> = match git_dir {
        Some(d) => d.into_iter().collect(),
        None if linked.is_empty() => found.clone().into_iter().collect(),
        None => linked,
    };
    let repos = repos.into_iter().map(|d| if d.ends_with(".git") { d.parent().map(Path::to_path_buf).unwrap_or(d) } else { d });
    tree.unwrap_or(found).into_iter().chain(repos).chain(outer.git_env.iter().cloned()).collect()
}

/// The folders a git command names with a literal absolute path before its subcommand (`-C`, `--work-tree`, `--git-dir`,
/// `-c core.worktree=`, `GIT_DIR=`, `GIT_WORK_TREE=`), and those an earlier command of the line set: they are asked
/// about even when the folder git runs in is unknown.
fn named_folders(dirs: &Dirs, vars: &[&String], args: &[String]) -> Vec<PathBuf> {
    let mut values: Vec<&str> = vars.iter().filter_map(|v| v.strip_prefix("GIT_WORK_TREE=").or(v.strip_prefix("GIT_DIR="))).collect();
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        match a {
            "-C" | "--work-tree" | "--git-dir" => values.extend(it.next()),
            "-c" => values.extend(it.next().and_then(|c| c.split_once('=')).filter(|(k, _)| k.eq_ignore_ascii_case("core.worktree")).map(|(_, v)| v)),
            "--namespace" | "--config-env" | "--super-prefix" => drop(it.next()),
            _ => match a.strip_prefix("--work-tree=").or(a.strip_prefix("--git-dir=")) {
                Some(v) => values.push(v),
                None if a.starts_with('-') || expands(a) => {}
                None => break,
            },
        }
    }
    let absolute = |p: &str| p.starts_with(['/', '~']) || p.starts_with("$HOME") || p.starts_with("${HOME}");
    let paths = values.into_iter().filter(|v| absolute(v) && !folder_expands(v)).filter_map(|v| dirs.at(v));
    paths.map(|p| if p.ends_with(".git") { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p }).chain(dirs.git_env.iter().cloned()).collect()
}

/// The folders a package manager or cargo is given with a literal absolute folder option (`-C`, `--dir`, `--prefix`, `--cwd`,
/// `--manifest-path`), attached or not: asked about even when another word of the command can't be placed.
fn option_folders(dirs: &Dirs, args: &[String]) -> Vec<PathBuf> {
    let mut found = vec![];
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        let (name, attached) = a.split_once('=').map_or((a, None), |(n, v)| (n, Some(v)));
        if !matches!(name, "-C" | "--dir" | "--prefix" | "--cwd" | "--manifest-path") {
            continue;
        }
        let Some(v) = attached.or_else(|| it.next()) else { break };
        if v.starts_with(['/', '~']) || v.starts_with("$HOME") || v.starts_with("${HOME}") {
            let p = dirs.at(v).filter(|_| !folder_expands(v));
            found.extend(p.map(|p| if name == "--manifest-path" { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p }));
        }
    }
    found
}

fn with_named(mut found: Vec<PathBuf>, named: &[PathBuf]) -> Vec<PathBuf> {
    found.extend(named.iter().cloned());
    found
}

/// What a command whose folder, work tree or repository the guard can't name may change: the folder the literal part of
/// `path` names (`<projects>/lof?` is `<projects>`) and the topmost checkout around where it runs. A folder it can't
/// name isn't asked about.
fn unknown_in(dirs: &Dirs, path: Option<&str>) -> Vec<PathBuf> {
    let literal = path.and_then(|p| literal_folder(dirs, p));
    let hidden = dirs.cwd.as_deref().or(dirs.start.as_deref()).map(outermost_checkout);
    literal.into_iter().chain(hidden).chain(dirs.visited()).collect()
}

/// The folder a path with a glob or braces starts from: the parts before the first one that has one.
fn literal_folder(dirs: &Dirs, path: &str) -> Option<PathBuf> {
    let mut keep = vec![];
    for part in path.split('/') {
        if part.contains(['*', '?', '[', '{']) {
            break;
        }
        keep.push(part);
    }
    let prefix = keep.join("/");
    dirs.at(if prefix.is_empty() && path.starts_with('/') { "/" } else if prefix.is_empty() { "." } else { &prefix })
}

/// `path` with symlinks followed, even when it doesn't exist yet (a folder `clone` will make): its nearest folder that
/// exists is resolved, and the rest put back on. A dangling symlink on the way counts as where it points.
fn real(path: PathBuf) -> PathBuf {
    real_at(path, 0)
}

fn real_at(path: PathBuf, links: usize) -> PathBuf {
    for base in path.ancestors() {
        let rest = path.strip_prefix(base).unwrap_or(Path::new(""));
        if let Ok(r) = crate::sys::canonical(base) {
            return if rest.as_os_str().is_empty() { r } else { r.join(rest) };
        }
        // As many links as the system follows (a loop never resolves).
        if links < 40
            && let Ok(to) = std::fs::read_link(base)
        {
            let to = base.parent().map_or(to.clone(), |p| p.join(&to));
            return real_at(to.join(rest), links + 1);
        }
    }
    path
}

/// The checkout git works on from `folder`: the nearest folder up holding a `.git`, or `folder` when none does.
/// Symlinks are followed first, as git does. From below a `ceiling` folder, git doesn't look in it or above.
fn repo_root(folder: PathBuf, ceiling: &[PathBuf]) -> PathBuf {
    let folder = real(folder);
    let below = |d: &Path| ceiling.iter().any(|c| d != c && d.starts_with(c));
    let stop = ceiling.iter().any(|c| folder != *c && folder.starts_with(c));
    folder.ancestors().take_while(|d| !stop || below(d)).find(|d| d.join(".git").exists()).map(Path::to_path_buf).unwrap_or(folder)
}

/// Where a `.git` in `root` that isn't a plain folder (a file `gitdir: x`, or a link to another `.git`) sends git: the
/// checkout that holds that repository, and the one that holds the common repository its `commondir` file names.
fn linked_repos(root: &Path) -> Vec<PathBuf> {
    use std::io::Read;
    // The first line of a small file, with `prefix` taken off.
    let line = |file: &Path, prefix: &str| -> Option<String> {
        let mut text = String::new();
        std::fs::File::open(file).ok()?.take(4096).read_to_string(&mut text).ok()?;
        text.lines().next()?.strip_prefix(prefix).map(|l| l.trim().to_string())
    };
    let dot = root.join(".git");
    let Ok(meta) = std::fs::symlink_metadata(&dot) else { return vec![] };
    let target = real(dot.clone());
    let gitdir = if meta.is_file() || (meta.is_symlink() && target.is_file()) {
        let from = if meta.is_file() { root } else { target.parent().unwrap_or(root) };
        match line(&target, "gitdir:") {
            Some(d) => real(from.join(d)),
            None => return vec![],
        }
    } else if meta.is_symlink() {
        target
    } else {
        return vec![];
    };
    // The checkout holding a `.git` folder: the one it is in, else the repository's folder itself.
    let checkout = |d: &Path| d.ancestors().find(|a| a.file_name().is_some_and(|n| n == ".git")).and_then(Path::parent).map_or(d.to_path_buf(), Path::to_path_buf);
    let common = line(&gitdir.join("commondir"), "").map(|c| real(gitdir.join(c)));
    [Some(checkout(&gitdir)), common.map(|c| checkout(&c))].into_iter().flatten().collect()
}

/// The topmost checkout around `folder`: where a command whose target the guard can't list may act.
fn outermost_checkout(folder: &Path) -> PathBuf {
    let folder = real(folder.to_path_buf());
    folder.ancestors().filter(|d| d.join(".git").exists()).last().map(Path::to_path_buf).unwrap_or(folder)
}

/// Whether the shell turns `word` into names the guard can't list: it has a glob or braces (`{a,b}`, `{1..3}`) outside
/// quotes (`live`, from the lexer). The ones a git word has are expanded first (`expand_args`).
/// A folder word with a variable, a command substitution or a backtick: where it goes is known only to the shell.
fn expands(word: &str) -> bool {
    // `~-`, `~1`: another folder, which the guard can't tell (`~`, `~/x`, `~+` and `~user` of a user that exists it can).
    let other_tilde = word.starts_with('~') && !(word == "~" || word.starts_with("~/") || word == "~+" || word.starts_with("~+/") || tilde_user(word).is_some());
    word.contains(['$', '`']) || other_tilde
}

/// `expands` for a folder option's value: `$HOME` and `${HOME}` at the start are the home folder, which the guard knows.
/// `$PWD` and `$(pwd)` are not: a command can set `PWD`, redefine `pwd`, or run in another folder than the shell expands it in.
fn folder_expands(word: &str) -> bool {
    let rest = ["$HOME", "${HOME}"].iter().find_map(|h| word.strip_prefix(h).filter(|r| r.is_empty() || r.starts_with('/'))).unwrap_or(word);
    expands(rest)
}

fn hides(word: &str, live: bool) -> bool {
    let braces = word.find('{').is_some_and(|i| !word[..i].ends_with('$') && word[i..].contains('}') && (word[i..].contains(',') || word[i..].contains("..")));
    live && (word.contains(['*', '?', '[']) || braces)
}

/// `args` with the braces of each unquoted word expanded as the shell does, each with whether it still may hold a glob.
/// None when it can't tell: braces in a word that is partly quoted, or an expansion too long to list.
fn expand_args(args: &[String], live: &[bool]) -> Option<Vec<(String, bool)>> {
    let mut out = vec![];
    for (a, &live) in args.iter().zip(live) {
        if !live || !a.contains('{') {
            out.push((a.clone(), live));
        } else if a.contains(char::is_whitespace) {
            return None;
        } else {
            let mut budget = 4096;
            out.extend(expand_braces(a, &mut budget)?.into_iter().filter(|w| !w.is_empty()).map(|w| (w, true)));
        }
    }
    Some(out)
}

/// The words the shell makes of `word` by brace expansion: `{a,b}` is two. `${x}`, `{x}` and `{}` are literal, and a
/// sequence (`{1..3}`) stays as it is (`hides`). None past `budget` words.
fn expand_braces(word: &str, budget: &mut usize) -> Option<Vec<String>> {
    let b = word.as_bytes();
    let Some(open) = (0..b.len()).find(|&i| b[i] == b'{' && (i == 0 || b[i - 1] != b'$')) else { return Some(vec![word.to_string()]) };
    let (mut depth, mut commas, mut close) = (0, vec![], None);
    for (i, c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            b',' if depth == 1 => commas.push(i),
            _ => {}
        }
    }
    let Some(close) = close.filter(|_| !commas.is_empty()) else { return Some(vec![word.to_string()]) };
    let (pre, post) = (&word[..open], &word[close + 1..]);
    let mut out = vec![];
    let mut start = open + 1;
    for end in commas.iter().chain([&close]) {
        out.extend(expand_braces(&format!("{pre}{}{post}", &word[start..*end]), budget)?);
        start = end + 1;
    }
    *budget = budget.checked_sub(out.len())?;
    Some(out)
}

/// Whether a git subcommand, with its arguments, only reads.
fn git_reads(sub: &str, rest: &[&str]) -> bool {
    let has = |opts: &[&str]| rest.iter().any(|a| opts.contains(a));
    let words = || rest.iter().filter(|a| !a.starts_with('-'));
    let first = rest.first().copied();
    match sub {
        "status" | "log" | "diff" | "show" | "fetch" | "rev-parse" | "rev-list" | "ls-files" | "ls-tree" | "ls-remote" | "blame"
        | "grep" | "describe" | "shortlog" | "cat-file" | "show-ref" | "for-each-ref" | "merge-base" | "name-rev"
        | "range-diff" | "cherry" | "check-ignore" | "count-objects" | "var" | "help" | "version" | "patch-id" | "diff-tree"
        | "diff-index" | "diff-files" | "check-ref-format" | "check-attr" | "show-branch" | "whatchanged" | "verify-commit"
        | "verify-tag" => true,
        // Plumbing that writes only with an option: `-w` stores the object, `--lost-found` keeps the dangling ones. Git takes bundled short options (`-wt blob`) and unique long prefixes (`--lost-f`, `--write-t`), so any `w` in a short option and any `--l*` or `--w*` asks. `merge-tree` writes by default, so it always asks.
        "hash-object" | "fsck" => !rest.iter().any(|a| a.starts_with("--l") || a.starts_with("--w") || (a.starts_with('-') && !a.starts_with("--") && a.contains('w'))),
        // Listing: no name given, or a listing option (`--merged` and the like imply `--list`).
        "branch" => {
            let lists = ["--list", "-l", "--show-current", "--contains", "--no-contains", "--merged", "--no-merged", "--points-at"];
            let changes = ["-d", "-D", "--delete", "-m", "-M", "--move", "-c", "-C", "--copy", "-f", "--force", "-u", "--set-upstream-to", "--unset-upstream", "--edit-description"];
            !has(&changes) && !rest.iter().any(|a| a.starts_with("--set-upstream-to=")) && (words().next().is_none() || has(&lists))
        }
        "tag" => !has(&["-d", "--delete", "-a", "-s", "-f", "--force", "-m", "-F", "-u"]) && (words().next().is_none() || has(&["-l", "--list"])),
        "remote" => matches!(first, None | Some("-v" | "--verbose" | "show" | "get-url")),
        "stash" => matches!(first, Some("list" | "show")),
        "clean" => has(&["-n", "--dry-run"]),
        "worktree" => first == Some("list"),
        "submodule" => matches!(first, Some("status" | "summary")),
        "reflog" => matches!(first, None | Some("show" | "exists")),
        // `config <key>` reads it; `config <key> <value>` sets it.
        "config" => {
            let sets = rest.iter().any(|a| ["--unset", "--add", "--replace", "--remove", "--rename", "--edit", "-e"].iter().any(|o| a.starts_with(o)));
            has(&["--get", "--get-all", "--get-regexp", "--get-urlmatch", "--list", "-l"])
                || matches!(first, Some("get" | "list"))
                || (!sets && words().count() == 1)
        }
        _ => false,
    }
}

/// `~name` or `~name/rest` with the home folder of the user `name` (from the user database). None when there is no such user.
#[cfg(unix)]
fn tilde_user(path: &str) -> Option<String> {
    let (name, rest) = path.strip_prefix('~')?.split_once('/').map_or((&path[1..], ""), |(n, r)| (n, &path[path.len() - r.len() - 1..]));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
        return None;
    }
    let name = std::ffi::CString::new(name).ok()?;
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: the buffer outlives the call, and `pw_dir` is read before it is dropped.
    let home = unsafe {
        libc::getpwnam_r(name.as_ptr(), &mut pw, buf.as_mut_ptr(), buf.len(), &mut found);
        if found.is_null() || pw.pw_dir.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr(pw.pw_dir).to_string_lossy().into_owned()
    };
    Some(format!("{home}{rest}"))
}

/// Windows has no user database to look `~name` up in.
#[cfg(not(unix))]
fn tilde_user(_path: &str) -> Option<String> {
    None
}

/// `path` from `cwd`, `~` and `$HOME` expanded, a Git Bash drive (`/c/...`) read as the drive on Windows, and `..`
/// folded (after the links on the way are followed when `physical`). None when it holds another variable or a
/// substitution.
fn resolve(cwd: &Path, path: &str, physical: bool) -> Option<PathBuf> {
    let home = || dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    let path = match path {
        p if p.starts_with('/') => crate::sys::from_bash_path(p).into_owned(),
        p if p == "~" || p.starts_with("~/") => format!("{}{}", home()?, &p[1..]),
        p if p.starts_with("$HOME") => format!("{}{}", home()?, &p[5..]),
        p if p.starts_with("${HOME}") => format!("{}{}", home()?, &p[7..]),
        // `~-`, `~1`: another folder the guard can't tell.
        p if p.starts_with('~') => tilde_user(p)?,
        p => p.to_string(),
    };
    if path.contains(['$', '`']) {
        return None;
    }
    let mut out = PathBuf::new();
    for c in cwd.join(path).components() {
        match c {
            // Git and the kernel follow a link before they go up: `lnk/..` is the folder holding what `lnk` points at.
            // The shell's `cd` folds the text (`physical` is false).
            Component::ParentDir => {
                if physical {
                    out = real(out);
                }
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    Some(out)
}

/// What a piece of shell text, or one simple command in it, does that the guard cares about.
#[derive(Default, Clone, Copy)]
struct Found {
    /// A kill that skips Loft's on its own: by path, through `sudo`, `command` or `builtin`, with PATH reset, or in
    /// another shell.
    unscoped: bool,
    /// Any kill, pkill or killall.
    kill: bool,
    /// Changes PATH (`PATH=/bin; xargs kill` finds the real kill), or unsets it.
    path: bool,
    /// The first program it runs that can stop any process and that Loft can't watch (`UNWATCHED`): the user is asked.
    asks: Option<&'static str>,
}

impl Found {
    fn add(&mut self, f: Found) {
        self.unscoped |= f.unscoped;
        self.kill |= f.kill;
        self.path |= f.path;
        self.asks = self.asks.or(f.asks);
    }
}

/// `shell`: the text runs in a shell of its own, which has no `kill` function from Loft.
fn scan(text: &str, depth: usize, shell: bool) -> Found {
    let mut f = Found::default();
    if depth > MAX_DEPTH {
        return f;
    }
    let cmds = parse(text);
    for i in 0..cmds.len() {
        f.add(scan_command(&cmds, i, depth, shell));
    }
    f
}

/// The kill tools Loft's functions stand in for (`taskkill` only on Windows).
const KILLS: [&str; 4] = ["kill", "pkill", "killall", "taskkill"];

/// Programs that can stop any process in a way the guard can't read (PowerShell's `Stop-Process`, `wmic process ...
/// delete`, `tskill`) and Loft has no function for: a command that runs one, by any spelling, asks the user, like one
/// too complex to check.
const UNWATCHED: [&str; 4] = ["powershell", "pwsh", "wmic", "tskill"];

/// What one simple command does, through its wrappers and any shell text it hands on.
fn scan_command(cmds: &[Cmd], i: usize, depth: usize, shell: bool) -> Found {
    let mut f = Found::default();
    // A command that only assigns, PATH among them (`PATH=/bin; ...`, `path+=(/bin)`).
    f.path |= cmds[i].words.iter().all(|w| assignment(w).is_some()) && cmds[i].words.iter().any(|w| sets_path(w));
    let mut runs = vec![cmds[i].words.clone()];
    while let Some(words) = runs.pop() {
        let mut bypass = false;
        let words = match unwrap(&words, &mut bypass) {
            Run::Words(words) => words,
            Run::Text(text, _) => {
                f.add(scan(&text, depth + 1, true));
                continue;
            }
        };
        let Some((name, args)) = words.split_first() else { continue };
        let prog = program(name);
        if let Some(p) = unwatched_program(name) {
            f.asks = f.asks.or(Some(p));
            continue;
        }
        if let Some(k) = kill_program(name) {
            f.kill = true;
            // A path, or another spelling Windows finds (`taskkill.exe`, `KILL`), runs the real command, not Loft's
            // function.
            f.unscoped |= bypass || name != k || (k == "kill" && shell);
            continue;
        }
        if prog == "cmd" {
            if let Some(text) = cmd_text(args).or_else(|| shell_script(cmds, i, &[])) {
                f.add(scan_cmd(&text, depth + 1));
            }
            continue;
        }
        // A shell by any spelling Windows finds (`bash.exe`, `"C:\Program Files\Git\bin\bash.exe"`).
        if shell_name(&prog) {
            if let Some(text) = shell_script(cmds, i, args) {
                f.add(scan(&text, depth + 1, true));
            }
            continue;
        }
        // Git Bash's `start` (`/usr/bin/start`) runs its command through cmd's, which gets the words quoted as Git Bash
        // passes them on: only the ones with a space, or empty.
        if prog == "start" {
            let line: Vec<String> = words.iter().map(|w| if w.is_empty() || w.contains(char::is_whitespace) { format!("\"{w}\"") } else { w.clone() }).collect();
            f.add(scan_cmd(&line.join(" "), depth + 1));
            continue;
        }
        match base(name) {
            _ if prog == "find" => runs.extend(find_execs(args)),
            "eval" => f.add(scan(&args.join(" "), depth + 1, shell)),
            "unset" => f.path |= args.iter().any(|a| a == "PATH" || a == "path"),
            "export" | "typeset" | "declare" | "local" | "readonly" => f.path |= args.iter().any(|a| sets_path(a)),
            _ => {}
        }
    }
    f
}

/// The kill tool a command name runs, by any spelling (see [`program`]).
fn kill_program(name: &str) -> Option<&'static str> {
    let p = program(name);
    KILLS.iter().copied().find(|k| *k == p)
}

/// The `UNWATCHED` program a command name runs, by any spelling (see [`program`]).
fn unwatched_program(name: &str) -> Option<&'static str> {
    let p = program(name);
    UNWATCHED.iter().copied().find(|u| *u == p)
}

/// The command line `cmd` runs after `/c`, `/k` or `/r` (in any case, attached or not, and written `//c` in Git Bash,
/// which would read `/c` as a path). Switches may share a word (`/d/c`, `/q//c`). None when it reads its commands
/// from stdin.
fn cmd_text(args: &[String]) -> Option<String> {
    for (at, a) in args.iter().enumerate() {
        let mut opt = a.as_str();
        loop {
            opt = opt.strip_prefix("//").or_else(|| opt.strip_prefix('/'))?;
            if opt.starts_with(['c', 'C', 'k', 'K', 'r', 'R']) {
                let rest = std::iter::once(&opt[1..]).chain(args[at + 1..].iter().map(String::as_str));
                return Some(rest.collect::<Vec<_>>().join(" "));
            }
            // A switch ends at the next `/`, or with its word.
            let Some(next) = opt.find('/') else { break };
            opt = &opt[next..];
        }
    }
    None
}

/// What a word cmd may run as its program finds: a kill tool or an `UNWATCHED` program, read as the whole word (a path:
/// `C:/Windows/System32/taskkill.exe`) or, unquoted, up to its first `/`, where cmd ends a program's name
/// (`taskkill/pid 1`).
fn cmd_word(word: &str, quoted: bool) -> Found {
    let word = word.trim_start_matches('@');
    let head = if quoted { word } else { word.split('/').next().unwrap_or_default() };
    let mut f = Found::default();
    for name in [word, head] {
        if kill_program(name).is_some() {
            (f.kill, f.unscoped) = (true, true);
        }
        f.asks = f.asks.or(unwatched_program(name));
    }
    f
}

/// What a `cmd` command line runs (see the module docs): each command in it, split at `&`, `|`, `(`, `)` and new lines
/// outside quotes (with `^` escaping a character), past `@`, `call`, `start` and its options, a `for`'s `do`, and in an
/// `if` any word. cmd has none of Loft's functions and finds the real taskkill, so any kill tool it runs skips Loft's.
fn scan_cmd(text: &str, depth: usize) -> Found {
    let mut f = Found::default();
    if depth > MAX_DEPTH {
        return f;
    }
    // Each command's words, and whether each was quoted.
    let mut commands: Vec<Vec<(String, bool)>> = vec![vec![]];
    let (mut word, mut quoted, mut in_quote, mut started) = (String::new(), false, false, false);
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        let end_word = |words: &mut Vec<(String, bool)>, word: &mut String, quoted: &mut bool, started: &mut bool| {
            if std::mem::take(started) {
                words.push((std::mem::take(word), std::mem::take(quoted)));
            }
        };
        match ch {
            '"' => {
                in_quote = !in_quote;
                (quoted, started) = (true, true);
            }
            '^' if !in_quote => {
                if let Some(next) = chars.next() {
                    word.push(next);
                    started = true;
                }
            }
            '&' | '|' | '(' | ')' | '\n' | '\r' if !in_quote => {
                end_word(commands.last_mut().unwrap(), &mut word, &mut quoted, &mut started);
                commands.push(vec![]);
            }
            c if c.is_whitespace() && !in_quote => end_word(commands.last_mut().unwrap(), &mut word, &mut quoted, &mut started),
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        commands.last_mut().unwrap().push((word, quoted));
    }
    for words in commands {
        let mut k = 0;
        while let Some((w, q)) = words.get(k) {
            let w = w.trim_start_matches('@');
            // cmd ends an unquoted program name at a `/` (`cmd/c`, `start/b`): the rest of the word is its switches.
            let (head, switches) = match w.find('/') {
                Some(at) if !q && !program(&w[..at]).is_empty() => (&w[..at], &w[at..]),
                _ => (w, ""),
            };
            match program(head).as_str() {
                // `do` and `else` start a command after a `for`'s or an `if`'s parentheses.
                "" | "call" | "do" | "else" => k += 1,
                "start" => {
                    // `/d <folder>` may take the next word as its value, and Git Bash may have dropped a title's
                    // quotes: any kill among its words counts.
                    words[k + 1..].iter().for_each(|(x, q)| f.add(cmd_word(x, *q)));
                    k += 1;
                    // Its options (`/b`, `/min`) and its window's title (a quoted word, with more after it), in any order.
                    let mut titled = false;
                    loop {
                        match words.get(k) {
                            Some((o, false)) if o.starts_with('/') => k += 1,
                            Some((_, true)) if !titled && words.len() > k + 1 => (titled, k) = (true, k + 1),
                            _ => break,
                        }
                    }
                }
                "for" => match words[k..].iter().position(|(d, q)| !q && d.eq_ignore_ascii_case("do")) {
                    Some(at) => k += at + 1,
                    None => break,
                },
                "if" => {
                    words[k + 1..].iter().for_each(|(x, q)| f.add(cmd_word(x, *q)));
                    break;
                }
                "cmd" => {
                    let args: Vec<String> = std::iter::once(switches).filter(|s| !s.is_empty()).map(String::from).chain(words[k + 1..].iter().map(|(x, _)| x.clone())).collect();
                    if let Some(text) = cmd_text(&args) {
                        f.add(scan_cmd(&text, depth + 1));
                    }
                    break;
                }
                _ => {
                    f.add(cmd_word(w, *q));
                    break;
                }
            }
        }
    }
    f
}

/// Whether a word assigns PATH (or zsh's `path` array) so that another folder comes before Loft's: anything but
/// adding to the end (`PATH="$PATH:/opt/bin"`).
fn sets_path(w: &str) -> bool {
    let Some(name @ ("PATH" | "path")) = assignment(w) else { return false };
    let value = w.split_once('=').map_or("", |(_, v)| v);
    !(name == "PATH" && (value.starts_with("$PATH") || value.starts_with("${PATH}")) || w.starts_with("PATH+="))
}

/// The commands `find` runs with `-exec`, `-execdir`, `-ok` and `-okdir`.
fn find_execs(args: &[String]) -> Vec<Vec<String>> {
    let mut execs = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if matches!(a.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
            execs.push(it.by_ref().take_while(|w| *w != ";" && *w != "+").cloned().collect());
        }
    }
    execs
}

/// The script a shell runs, when the guard can read it: its `-c` text, or what it reads on stdin (a heredoc, a
/// herestring, or an `echo`, `printf` or `cat <<EOF` piped in). None when it runs a script file.
fn shell_script(cmds: &[Cmd], i: usize, args: &[String]) -> Option<String> {
    let (mut rest, mut stdin) = (args, false);
    while let Some((a, tail)) = rest.split_first() {
        if a == "--" {
            rest = tail;
            break;
        }
        if !a.starts_with(['-', '+']) {
            break;
        }
        rest = tail;
        let flags = &a[1..];
        if a.starts_with("--") {
            if a == "--rcfile" || a == "--init-file" {
                rest = rest.get(1..).unwrap_or_default();
            }
            continue;
        }
        if a.starts_with('-') && flags.contains('c') {
            return rest.iter().find(|a| *a != "--").cloned(); // `sh -c -- 'script'`
        }
        stdin |= a.starts_with('-') && flags.contains('s');
        if flags.ends_with(['o', 'O']) {
            rest = rest.get(1..).unwrap_or_default();
        }
    }
    // `zsh /dev/stdin` reads the script from stdin like `-s`.
    stdin |= rest.first().is_some_and(|f| f == "-" || f.contains("/dev/") || f.contains("/proc/"));
    if !rest.is_empty() && !stdin {
        return None;
    }
    let c = &cmds[i];
    let mut text = c.stdin.clone();
    for up in cmds.iter().filter(|up| up.pipes.iter().any(|&(p, at)| c.pipes.contains(&(p, at + 1)))) {
        if let Run::Words([name, args @ ..]) = unwrap(&up.words, &mut false) {
            match program(name).as_str() {
                "echo" | "printf" => text += &args.join(" ").replace("\\n", "\n"),
                "cat" => text += &up.stdin,
                _ => {}
            }
            text.push('\n');
        }
    }
    Some(text)
}

/// A shell the guard reads.
fn shell_name(name: &str) -> bool {
    matches!(name, "sh" | "bash" | "zsh" | "dash" | "ksh")
}

/// A shell the guard can't read: a known one by its name under any path (`./tcsh`, `../bin/fish`), or any bare name or absolute path
/// ending in `sh` (csh, fish, oksh, rzsh, pwsh, ...), with a version (`zsh-5.9`, `ksh93`), but not sh, bash, zsh, dash or ksh
/// themselves, which it reads, nor `ssh`. A script (`./build.sh`, `scripts/test.sh`) or an everyday command that ends in `sh` (`hash`,
/// `rehash`, `trash`) isn't one.
fn unread_shell(name: &str) -> bool {
    let name = name.trim_start_matches('=');
    let whole = base(name).to_lowercase();
    let b = whole.trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-')).trim_end_matches(".exe");
    if shell_name(&whole) || whole == "ssh" {
        return false;
    }
    // A version of a shell it reads (`zsh-5.9`, `bash5`, `ksh93`) is one it can't tell from another program.
    if shell_name(b) {
        return true;
    }
    let listed = matches!(b, "csh" | "tcsh" | "fish" | "oksh" | "pdksh" | "mksh" | "lksh" | "posh" | "rbash" | "rzsh" | "yash" | "ash" | "hush" | "xonsh" | "pwsh" | "nsh" | "osh" | "ion" | "nu" | "rc" | "es" | "elvish" | "busybox" | "powershell");
    let script = (name.contains('/') && !name.starts_with('/')) || whole.ends_with(".sh");
    let everyday = matches!(b, "hash" | "rehash" | "trash" | "publish" | "mosh" | "refresh" | "flush" | "finish" | "push" | "stash" | "squash" | "crash" | "wash");
    listed || (!script && !everyday && b.ends_with("sh"))
}

fn base(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or_default()
}

/// Shell builtins the guards match by name. Only the exact name is the builtin: `EVAL` or `CD` is a program (macOS
/// runs /usr/bin/cd, which moves nothing) or no command at all.
const BUILTINS: &[&str] = &["cd", "chdir", "pushd", "popd", "eval", "source", "alias", "unalias", "trap", "exec", "builtin", "export", "declare", "typeset", "local", "readonly", "unset", "unfunction", "unhash", "functions", "hash", "enable", "disable", "noglob", "nocorrect", "coproc", "repeat"];

/// The program a command word runs, as both guards match it: its name without the path (its last part, after `/`, `\\`
/// or a drive's `:`), case-folded and without a Windows `.exe`, `.cmd`, `.bat` or `.com`. macOS and Windows find a
/// program under any case (`GIT`, and `baſh` with a long s, run git and bash), and Windows under those extensions
/// (`git.exe`, `npm.cmd`, `C:\\Windows\\System32\\taskkill.exe`). A shell builtin's name is kept as written.
fn program(name: &str) -> String {
    let written = name.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    // Case folding as APFS does it: lower case, and the letters that fold to ASCII ones lower case leaves alone.
    let mut folded = String::new();
    for c in written.chars().flat_map(char::to_lowercase) {
        match c {
            'ſ' => folded.push('s'),
            'ß' => folded.push_str("ss"),
            'ﬀ' => folded.push_str("ff"),
            'ﬁ' => folded.push_str("fi"),
            'ﬂ' => folded.push_str("fl"),
            'ﬃ' => folded.push_str("ffi"),
            'ﬄ' => folded.push_str("ffl"),
            'ﬅ' | 'ﬆ' => folded.push_str("st"),
            c => folded.push(c),
        }
    }
    let folded = match folded.rsplit_once('.') {
        Some((stem, "exe" | "cmd" | "bat" | "com")) if !stem.is_empty() => stem.to_string(),
        _ => folded,
    };
    if BUILTINS.contains(&folded.as_str()) && folded != written { written.to_string() } else { folded }
}

/// The name a `NAME=value` (or `NAME+=value`) word assigns.
fn assignment(w: &str) -> Option<&str> {
    let (k, _) = w.split_once('=')?;
    let k = k.strip_suffix('+').unwrap_or(k);
    (!k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(k)
}

const KEYWORDS: &[&str] = &["!", "{", "}", "always", "if", "then", "else", "elif", "fi", "do", "done", "while", "until", "esac"];

/// Whether the next word after `words` is in command position, where a keyword counts: past keywords and a
/// `function NAME...`. A quoted word (`quoted` says which) is no keyword.
fn command_position(words: &[String], quoted: &[bool]) -> bool {
    let keyword = |i: usize| !quoted.get(i).copied().unwrap_or(false) && (KEYWORDS.contains(&words[i].as_str()) || words[i] == "time");
    // Keywords and `function NAME...`, in any order (`{ function f { function g {`).
    let mut from = 0;
    loop {
        from += (from..words.len()).take_while(|&i| keyword(i)).count();
        if !(words.get(from).is_some_and(|f| f == "function") && !quoted[from]) {
            break;
        }
        let names = (from + 1..words.len()).take_while(|&i| !keyword(i)).count();
        if names == 0 {
            return false;
        }
        from += 1 + names;
    }
    (from..words.len()).all(keyword)
}

/// Whether a `cd`, `pushd` or `popd` is the shell's own: what `unwrap` peeled off before it (`prefix`, with `quoted` for each
/// word) is, in this order, unquoted keywords, `time` and `!` (and a `function`'s names), then unquoted assignments to
/// valid names, then at most one of `builtin`, `noglob`, `nocorrect` and `-`; and its name (`name`, as written) isn't a
/// path. Another program's `cd` (`env cd x`, `/usr/bin/cd x`, `"time" cd x`) succeeds and the shell stays where it was.
fn shell_builtin(prefix: &[String], quoted: &[bool], name: &str) -> bool {
    if name.contains('/') {
        return false;
    }
    // 0: keywords, 1: assignments, 2: a modifier.
    let (mut phase, mut names, mut timed) = (0, false, false);
    for (w, &q) in prefix.iter().zip(quoted) {
        if names {
            if q || !KEYWORDS.contains(&w.as_str()) {
                continue;
            }
            names = false;
        }
        let keyword = !q && (KEYWORDS.contains(&w.as_str()) || matches!(w.as_str(), "time" | "function"));
        let assign = !q && assignment(w).is_some_and(|k| !k.starts_with(|c: char| c.is_ascii_digit()));
        let modifier = !q && matches!(w.as_str(), "builtin" | "noglob" | "nocorrect" | "-");
        if keyword && phase == 0 && !(w == "time" && std::mem::replace(&mut timed, true)) {
            names = w == "function";
        } else if assign && phase <= 1 {
            phase = 1;
        } else if modifier && phase < 2 {
            phase = 2;
        } else {
            return false;
        }
    }
    true
}

/// What a simple command runs once its wrappers are peeled off.
enum Run<'a> {
    Words(&'a [String]),
    /// Shell text a wrapper runs (`watch 'pkill x'`, `env -S '...'`), and how many of the words before it the wrappers used.
    Text(String, usize),
}

/// The command a simple command runs: past variable assignments, shell keywords and wrappers that run the
/// command they're given (`sudo`, `env`, `xargs`, `nohup`, `watch`, ...). `command -v` runs nothing. `bypass` is set
/// when a wrapper skips the shell's functions or PATH (`sudo`, `doas`, `command`, `builtin`).
fn unwrap<'a>(words: &'a [String], bypass: &mut bool) -> Run<'a> {
    let rest = |i: usize| words.get(i..).unwrap_or_default();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        if assignment(w).is_some() || KEYWORDS.contains(&w.as_str()) {
            // `PATH=/bin xargs kill` finds the real kill.
            *bypass |= sets_path(w);
            i += 1;
            // zsh's short `if [[ … ]] cmd`: the condition is not the command.
            // The command follows the last `]]` (`[[ a ]] && [[ b ]] cmd`, a quoted `]]`, `if ! [[ … ]] cmd`).
            let j = i + words[i..].iter().take_while(|c| *c == "!").count();
            if matches!(w.as_str(), "if" | "elif" | "while" | "until") && words.get(j).is_some_and(|c| c == "[[") {
                i = words[j..].iter().rposition(|c| c == "]]").map_or(words.len(), |e| j + e + 1);
            }
            continue;
        }
        // `[[ a ]] cmd` after `&&`: the condition of zsh's short `if`, not the command.
        if w == "[[" && words[i..].iter().rposition(|c| c == "]]").is_some_and(|e| i + e + 1 < words.len()) {
            i += words[i..].iter().rposition(|c| c == "]]").unwrap_or_default() + 1;
            continue;
        }
        if w == "function" {
            // and the function's names: `function f { pkill x; }`, `function f g { pkill x; }`
            i += 1;
            while words.get(i).is_some_and(|n| !KEYWORDS.contains(&n.as_str())) {
                i += 1;
            }
            continue;
        }
        // `env -iC <folder>`: a bundle whose last option takes the next word.
        let ends_valued = |o: &str| !o.starts_with("--") && o.find(['C', 'u', 'P', 'S']).is_some_and(|at| at + 1 == o.len());
        // Each wrapper with its options that take a value.
        let prog = program(w);
        let name = prog.as_str();
        let valued: &[&str] = match name {
            "sudo" => &["-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U", "-T"],
            "doas" => &["-u", "-C"],
            "env" => &["-u", "-C", "-P", "--chdir"],
            "xargs" => &["-n", "-I", "-L", "-P", "-s", "-E", "-J", "-R", "-S", "-d", "-a"],
            "parallel" => &["-j", "-n", "-N", "-S", "-I", "-a", "-d", "-E", "--jobs", "--delay", "--timeout"],
            "nice" => &["-n"],
            "timeout" => &["-s", "-k"],
            "caffeinate" => &["-t", "-w"],
            "exec" => &["-a"],
            "stdbuf" => &["-i", "-o", "-e"],
            "arch" => &["-arch", "-e", "-d"],
            "watch" => &["-n", "--interval"],
            "script" => &["-t", "-T", "-E", "-I", "-O", "-B"],
            "command" | "builtin" | "nohup" | "time" | "chronic" | "repeat" | "noglob" | "nocorrect" | "coproc" | "-" => &[],
            _ => return Run::Words(rest(i)),
        };
        *bypass |= matches!(name, "sudo" | "doas" | "command" | "builtin");
        i += 1;
        while let Some(o) = words.get(i).filter(|o| o.starts_with('-')) {
            i += 1;
            match (name, o.as_str()) {
                (_, "--") => break,
                ("command", o) if o.contains(['v', 'V']) => return Run::Words(&[]),
                // `env -S '...'`, `-iS '...'`, `-iS'...'`: env splits the string into its own options and a command.
                ("env", "--split-string") => return Run::Text(format!("env {}", rest(i).join(" ")), i),
                ("env", o) if o.starts_with("--split-string=") => return Run::Text(format!("env {} {}", &o["--split-string=".len()..], rest(i).join(" ")), i),
                ("env", o) if !o.starts_with("--") && o[1..].find(['C', 'u', 'P', 'S']).is_some_and(|at| o.as_bytes()[at + 1] == b'S') => {
                    let attached = &o[o[1..].find('S').unwrap_or_default() + 2..];
                    return Run::Text(format!("env {attached} {}", rest(i).join(" ")), i);
                }
                ("script", "-c" | "--command") => return Run::Text(rest(i).first().cloned().unwrap_or_default(), i),
                // A command run with an emptied environment, another PATH or a variable unset (`env -u PATH`).
                ("env", o) if o == "-" || o.starts_with("--ignore") || o.starts_with("--unset") || (!o.starts_with("--") && o.contains(['i', 'P', 'u'])) => {
                    *bypass = true;
                    if valued.contains(&o) || ends_valued(o) {
                        i += 1;
                    }
                }
                (_, o) if valued.contains(&o) || (name == "env" && ends_valued(o)) => i += 1,
                _ => {}
            }
        }
        match name {
            "timeout" | "script" | "repeat" => i += 1, // the duration, the typescript file, the count
            "watch" => return Run::Text(rest(i).join(" "), i),
            "parallel" => return Run::Text(rest(i).iter().take_while(|w| !w.starts_with(":::")).cloned().collect::<Vec<_>>().join(" "), i),
            _ => {}
        }
    }
    Run::Words(rest(i))
}

/// One simple command, and where its input comes from and its output goes.
#[derive(Default)]
struct Cmd {
    /// Its words with quotes removed. Redirections aren't words.
    words: Vec<String>,
    /// Whether each word has a `*`, `?`, `[` or `{` the shell expands: one outside any quotes. A quoted one is a plain
    /// character, and a partly quoted word with an unquoted one counts.
    live: Vec<bool>,
    /// Whether each word has a quoted or escaped part: such a word is no keyword.
    quoted: Vec<bool>,
    /// The files its redirections write or read.
    targets: Vec<String>,
    /// Each pipeline it sits in, from the outermost (one a compound command it's in sits in) in: the pipeline and
    /// its place there.
    pipes: Vec<(usize, usize)>,
    /// Its heredoc bodies and herestrings.
    stdin: String,
    /// The part of `stdin` a shell expands: herestrings and unquoted here-document bodies.
    expands: String,
    /// The subshells it runs in (`( )`, `$( )`, backticks), outermost first, by number: a `cd` there stays there.
    scope: Vec<usize>,
    /// `NAME()` follows it: it is a function's name.
    defines: bool,
}

#[derive(Clone, Copy)]
enum Redirect {
    /// The target is a file or a file descriptor (`2>&1`).
    File,
    /// `<<<`: the target is a herestring.
    Here,
}

/// A pipeline being built: one at the top, and one more inside each compound command open (`{`, `(`, `while`, `if`).
#[derive(Default)]
struct Frame {
    pipe: Option<usize>,
    /// The next command's place in it.
    place: usize,
    /// In a `case`: whether the next words are a pattern (up to its `)`).
    pattern: Option<bool>,
    /// `end` closes it (zsh `foreach`).
    foreach: bool,
}

#[derive(Default)]
struct Parse {
    cmds: Vec<Cmd>,
    pipes: usize,
    /// The subshells open, and how many there have been.
    scope: Vec<usize>,
    scopes: usize,
}

impl Parse {
    fn open_scope(&mut self) {
        self.scopes += 1;
        self.scope.push(self.scopes);
    }
}

/// Splits shell text into its simple commands, including the commands inside `$(...)`, backticks and `<(...)`.
fn parse(text: &str) -> Vec<Cmd> {
    let c: Vec<char> = text.chars().collect();
    let mut p = Parse::default();
    lex(&mut p, &c, 0, None);
    p.cmds
}

/// The state of one `lex`: the top level or one substitution.
struct Level {
    /// The command being lexed.
    cur: Option<usize>,
    word: String,
    in_word: bool,
    /// The word has an unquoted `*`, `?`, `[` or `{`.
    live: bool,
    /// What the next word is a redirection's target of.
    redirect: Option<Redirect>,
    frames: Vec<Frame>,
    /// Heredocs started on this line: their delimiter and command.
    heredocs: Vec<(String, usize, bool)>,
    /// The word has a quoted or escaped part: it is never a keyword.
    quoted: bool,
    /// A group (or `if`, loop) just closed: a zsh `always` may follow it.
    closed: bool,
    /// A `case` was opened and its `in` (or zsh's `{`) hasn't come.
    case_pending: bool,
    /// The command the last `(` ended: `()` right after it makes it a function's name.
    paren_cmd: Option<usize>,
}

impl Level {
    fn new() -> Self {
        Level { cur: None, word: String::new(), in_word: false, live: false, redirect: None, frames: vec![Frame::default()], heredocs: vec![], quoted: false, closed: false, paren_cmd: None, case_pending: false }
    }

    fn frame(&mut self) -> &mut Frame {
        self.frames.last_mut().unwrap()
    }

    /// The command being lexed, started if need be.
    fn cmd(&mut self, p: &mut Parse) -> usize {
        *self.cur.get_or_insert_with(|| {
            p.cmds.push(Cmd { scope: p.scope.clone(), ..Default::default() });
            p.cmds.len() - 1
        })
    }

    fn end_word(&mut self, p: &mut Parse) {
        let quoted = std::mem::take(&mut self.quoted);
        if !std::mem::take(&mut self.in_word) {
            self.word.clear();
            self.live = false;
            return;
        }
        let word = std::mem::take(&mut self.word);
        let live = std::mem::take(&mut self.live);
        let id = self.cmd(p);
        let cmd = &mut p.cmds[id];
        match self.redirect.take() {
            Some(Redirect::File) => cmd.targets.push(word),
            Some(Redirect::Here) => {
                cmd.stdin += &word;
                cmd.stdin.push('\n');
                cmd.expands += &word;
                cmd.expands.push('\n');
            }
            // A quoted `]]` or `[[` isn't one that ends or opens a condition.
            None if quoted && matches!(word.as_str(), "]]" | "[[") => self.command_word(p, id, format!("\\{word}"), live, quoted),
            None => self.command_word(p, id, word, live, quoted),
        }
    }

    /// Adds a word to the command, opening or closing a compound command when it's a keyword in command position.
    /// A quoted or escaped word is never a keyword.
    fn command_word(&mut self, p: &mut Parse, id: usize, word: String, live: bool, quoted: bool) {
        let closed = std::mem::take(&mut self.closed);
        let keyword = !quoted;
        if self.frame().pattern == Some(true) && !(keyword && matches!(word.as_str(), "esac" | "}")) {
            return; // a `case` pattern
        }
        let first = keyword && command_position(&p.cmds[id].words, &p.cmds[id].quoted);
        if first {
            match word.as_str() {
                // The command the `{` begins (`{ cd x; }`) is in the group.
                "{" | "while" | "until" | "if" | "for" | "select" | "repeat" => self.frames.push(Frame::default()),
                "foreach" => self.frames.push(Frame { foreach: true, ..Default::default() }),
                "case" => self.case_pending = true,
                "}" | "done" | "fi" | "esac" if self.frames.len() > 1 => self.pop(),
                "end" if self.frames.len() > 1 && self.frame().foreach => self.pop(),
                _ => {}
            }
        }
        // `in`, or zsh's `{`, after a `case`'s word.
        let opens_case = keyword && self.case_pending && (word == "in" || (word == "{" && !first));
        // A `}` ends a group (zsh needs no `;` before it) and the command in it: `always { ... }` is a command of its own.
        let closes = keyword && word == "}" && self.frames.len() > 1;
        let word_is_always = word == "always";
        p.cmds[id].words.push(word);
        p.cmds[id].live.push(live);
        // `always` is a keyword only right after a group's `}`: anywhere else it is a command's name.
        p.cmds[id].quoted.push(quoted || (word_is_always && !closed));
        if closes {
            if !first {
                self.pop();
            }
            return self.end(p);
        }
        if opens_case {
            self.case_pending = false;
            self.end(p);
            self.frames.push(Frame { pattern: Some(true), ..Default::default() });
        }
    }

    /// Closes the compound command open.
    fn pop(&mut self) {
        self.closed = self.frames.pop().is_some();
    }

    /// Ends the command being lexed: it takes its place in each open pipeline.
    fn end(&mut self, p: &mut Parse) {
        self.end_word(p);
        if let Some(id) = self.cur.take() {
            for f in &mut self.frames {
                let pipe = *f.pipe.get_or_insert_with(|| {
                    p.pipes += 1;
                    p.pipes
                });
                p.cmds[id].pipes.push((pipe, f.place));
            }
        }
    }

    /// `;`, `&&`, `||`, `&` or a newline: the next command starts a new pipeline.
    fn separate(&mut self, p: &mut Parse) {
        self.end(p);
        // `always` after a `;` is a command's name, not the keyword.
        self.closed = false;
        self.case_pending = false;
        let f = self.frame();
        (f.pipe, f.place) = (None, 0);
    }

    /// `|`: the next command reads this one's output.
    fn pipe(&mut self, p: &mut Parse) {
        self.end_word(p);
        self.closed = false;
        self.end(p);
        self.frame().place += 1;
    }
}

/// Lexes from `i` to the end, or past the `stop` (`)`, or NUL for the text of a backtick command, which `backtick_body` has cut out) that closes a substitution, adding the
/// commands it finds to `p`. Returns the index it stopped at.
fn lex(p: &mut Parse, c: &[char], mut i: usize, stop: Option<char>) -> usize {
    let mut l = Level::new();
    let scope = p.scope.len();
    if stop.is_some() {
        p.open_scope();
    }
    let mut depth = 0; // subshell parens open inside a `$(`
    let mut array = 0; // parens open in an array assignment, `pids=($(pgrep x))`: its elements stay in the word
    let mut arith = 0; // parens open in `(( … ))` and `for (( … ))`: a `<<` there is a shift
    let mut brackets = 0; // brackets open in `$[ … ]`: so is one there
    while let Some(&ch) = c.get(i) {
        let next = c.get(i + 1).copied();
        i += 1;
        let opens_array = ch == '(' && l.in_word && l.word.ends_with('=') && assignment(&l.word).is_some();
        // `(` inside a word (`bin/(pnpm|zzz)`, `pnpm(.)`) is a zsh glob, kept in the word up to its `)`; `f()` is a function.
        if ch == '(' && l.in_word && array == 0 && !opens_array && next != Some(')') && l.frame().pattern != Some(true) && !l.word.ends_with(['$', '=', '<', '>']) {
            let mut open = 1;
            l.word.push(ch);
            while let Some(&n) = c.get(i) {
                i += 1;
                l.word.push(n);
                open += (n == '(') as i32 - (n == ')') as i32;
                if open == 0 {
                    break;
                }
            }
            l.live = true;
            continue;
        }
        // A `#` that starts an element comments out the rest of the line.
        if array > 0 && ch == '#' && i >= 2 && matches!(c[i - 2], ' ' | '\t' | '\n' | '(') {
            while c.get(i).is_some_and(|&n| n != '\n') {
                i += 1;
            }
            continue;
        }
        if opens_array || (array > 0 && matches!(ch, '(' | ')' | ' ' | '\t' | '\n')) {
            match ch {
                '(' => array += 1,
                ')' => array -= 1,
                _ => {}
            }
            l.word.push(ch);
            continue;
        }
        // In a `case` pattern (`pkill|killall)`), `|` and `(` are part of it and `)` ends it.
        if l.frame().pattern == Some(true) && matches!(ch, '|' | '(' | ')') {
            l.end_word(p);
            if ch == ')' {
                l.frame().pattern = Some(false);
            }
            continue;
        }
        match ch {
            '\\' => {
                if let Some(n) = next {
                    if n != '\n' {
                        l.word.push(n);
                        l.in_word = true;
                        l.quoted = true;
                    }
                    i += 1;
                }
            }
            '$' if next == Some('\'') => {
                l.in_word = true;
                l.quoted = true;
                i = ansi_c_quoted(c, i + 1, &mut l.word);
            }
            '\'' => {
                l.in_word = true;
                l.quoted = true;
                while let Some(&q) = c.get(i) {
                    i += 1;
                    if q == '\'' {
                        break;
                    }
                    l.word.push(q);
                }
            }
            '"' => {
                l.in_word = true;
                l.quoted = true;
                while let Some(&q) = c.get(i) {
                    i += 1;
                    match q {
                        '"' => break,
                        // Bash keeps a backslash in double quotes but before these (`"C:\Windows\..."` is that
                        // path), and drops it with a new line after it.
                        '\\' if matches!(c.get(i), Some('$' | '`' | '"' | '\\')) => {
                            l.word.extend(c.get(i));
                            i += 1;
                        }
                        '\\' if c.get(i) == Some(&'\n') => i += 1,
                        '$' if c.get(i) == Some(&'(') => {
                            l.word.push('$');
                            l.cmd(p);
                            i = lex(p, c, i + 1, Some(')'));
                        }
                        '`' => {
                            l.word.push('$');
                            l.cmd(p);
                            let (body, next) = backtick_body(c, i, true);
                            lex(p, &body, 0, Some('\0'));
                            i = next;
                        }
                        _ => l.word.push(q),
                    }
                }
            }
            '`' => {
                l.in_word = true;
                l.word.push('$');
                l.cmd(p);
                let (body, next) = backtick_body(c, i, false);
                lex(p, &body, 0, Some('\0'));
                i = next;
            }
            '$' | '<' | '>' if next == Some('(') => {
                l.in_word = true;
                if ch == '$' {
                    l.word.push('$');
                }
                l.cmd(p);
                i = lex(p, c, i + 1, Some(')'));
            }
            '$' if next == Some('[') => {
                brackets += 1;
                l.in_word = true;
                l.word.push('$');
                l.word.push('[');
                i += 1;
            }
            '[' if brackets > 0 => {
                brackets += 1;
                l.in_word = true;
                l.word.push(ch);
            }
            ']' if brackets > 0 => {
                brackets -= 1;
                l.word.push(ch);
            }
            '$' if next == Some('{') => {
                l.in_word = true;
                l.word.push('$');
                while let Some(&n) = c.get(i) {
                    i += 1;
                    l.word.push(n);
                    if n == '}' {
                        break;
                    }
                    // `${$(cmd)}` runs cmd.
                    if n == '$' && c.get(i) == Some(&'(') {
                        l.cmd(p);
                        i = lex(p, c, i + 1, Some(')'));
                    }
                    // `${x:-`cmd`}` too.
                    if n == '`' {
                        l.cmd(p);
                        let (body, next) = backtick_body(c, i, false);
                        lex(p, &body, 0, Some('\0'));
                        i = next;
                    }
                }
            }
            '#' if !l.in_word => {
                while c.get(i).is_some_and(|&n| n != '\n') {
                    i += 1;
                }
            }
            ' ' | '\t' => l.end_word(p),
            '(' => {
                if arith > 0 || (next == Some('(') && !l.in_word && closes_arithmetic(c, i)) {
                    arith += 1;
                }
                if stop == Some(')') {
                    depth += 1;
                }
                let named = if l.in_word { Some(l.cmd(p)) } else { l.cur };
                l.end(p);
                l.paren_cmd = named;
                l.frames.push(Frame::default());
                p.open_scope();
            }
            ')' if stop == Some(')') && depth == 0 => break,
            ')' => {
                arith = (arith - 1).max(0);
                if stop == Some(')') {
                    depth -= 1;
                }
                l.end(p);
                // `()` after a name, or alone (zsh): a function whose body follows.
                if c[..i - 1].iter().rev().find(|ch| !matches!(ch, ' ' | '\t')) == Some(&'(')
                    && let Some(id) = l.paren_cmd.take()
                {
                    p.cmds[id].defines = true;
                }
                if l.frames.len() > 1 {
                    l.frames.pop();
                }
                if p.scope.len() > scope + stop.is_some() as usize {
                    p.scope.pop();
                }
            }
            ';' => {
                l.separate(p);
                // `;;`, `;&`, `;;&` end a `case` branch: a pattern comes next.
                if matches!(next, Some(';' | '&')) {
                    i += 1;
                    if c.get(i) == Some(&'&') {
                        i += 1;
                    }
                    if l.frame().pattern.is_some() {
                        l.frame().pattern = Some(true);
                    }
                }
            }
            '&' if next == Some('>') => {
                l.end_word(p);
                i = redirect(&mut l, c, i + 1, '>');
            }
            '&' => {
                // `&&` goes on with the list, `&` ends it.
                if next == Some('&') {
                    i += 1;
                }
                l.separate(p);
            }
            '|' if next == Some('|') => {
                i += 1;
                l.separate(p);
            }
            '|' => {
                if next == Some('&') {
                    i += 1;
                }
                l.pipe(p);
            }
            '\n' => {
                // `case x` + newline + `in` goes on.
                let case_pending = l.case_pending;
                l.separate(p);
                l.case_pending = case_pending;
                i = read_heredocs(p, c, i, &mut l.heredocs);
            }
            '<' | '>' => {
                if l.word.chars().all(|d| d.is_ascii_digit()) {
                    l.in_word = false; // `2>`: a file descriptor, not a word
                }
                l.end_word(p);
                let is_let = l.cur.is_some_and(|id| p.cmds[id].words.first().is_some_and(|w| w == "let"));
                if ch == '<' && next == Some('<') && (arith > 0 || brackets > 0 || is_let) {
                    // A shift, not a here-document.
                    i += 1;
                    l.word.push_str("<<");
                    l.in_word = true;
                } else if ch == '<' && next == Some('<') && c.get(i + 1) != Some(&'<') {
                    i += 1;
                    if c.get(i) == Some(&'-') {
                        i += 1;
                    }
                    while c.get(i).is_some_and(|&n| n == ' ' || n == '\t') {
                        i += 1;
                    }
                    let mut delimiter = String::new();
                    // Any quote or backslash in the delimiter makes the body plain text, as in zsh and bash.
                    let mut quoted = false;
                    while let Some(&n) = c.get(i).filter(|&&n| !n.is_whitespace() && !";&|()<>".contains(n)) {
                        // A backslash before a newline is a line continuation, not quoting.
                        if n == '\\' && c.get(i + 1) == Some(&'\n') {
                            i += 2;
                            continue;
                        }
                        if "'\"\\".contains(n) {
                            quoted = true;
                        } else {
                            delimiter.push(n);
                        }
                        i += 1;
                    }
                    let id = l.cmd(p);
                    l.heredocs.push((delimiter, id, quoted));
                } else {
                    i = redirect(&mut l, c, i, ch);
                }
            }
            _ => {
                l.word.push(ch);
                l.in_word = true;
                l.live |= matches!(ch, '*' | '?' | '[' | '{');
            }
        }
    }
    l.end(p);
    p.scope.truncate(scope);
    i
}

/// Whether the `(` at `i` (the second of `((`) closes with `))`: arithmetic. `((cmd); …)` is a subshell in a subshell.
fn closes_arithmetic(c: &[char], i: usize) -> bool {
    let mut depth = 0;
    for (j, &ch) in c.iter().enumerate().skip(i) {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return c.get(j + 1) == Some(&')');
                }
            }
            _ => {}
        }
    }
    false
}

/// The command a backtick at `i - 1` opens: the text to the next backtick that isn't escaped, with its `\``, `\\` and
/// `\$` (and `\"`, in double quotes) unescaped as the shell does, and where the text after it starts.
fn backtick_body(c: &[char], mut i: usize, in_quotes: bool) -> (Vec<char>, usize) {
    let mut body = vec![];
    while let Some(&ch) = c.get(i) {
        i += 1;
        match ch {
            '`' => break,
            '\\' if matches!(c.get(i), Some('`' | '\\' | '$')) || (in_quotes && c.get(i) == Some(&'"')) => {
                body.push(c[i]);
                i += 1;
            }
            _ => body.push(ch),
        }
    }
    (body, i)
}

/// Reads a `$'...'` string from `i` (past its opening quote) into `word`, with its escapes (`\n`, `\x70`, `\160`)
/// decoded. Returns the index past its closing quote.
fn ansi_c_quoted(c: &[char], mut i: usize, word: &mut String) -> usize {
    while let Some(&q) = c.get(i) {
        i += 1;
        match q {
            '\'' => break,
            '\\' => {
                let Some(&e) = c.get(i) else { break };
                i += 1;
                let digits = |i: &mut usize, radix: u32, max: usize| {
                    let start = *i;
                    while *i - start < max && c.get(*i).is_some_and(|d| d.is_digit(radix)) {
                        *i += 1;
                    }
                    let s: String = c[start..*i].iter().collect();
                    u32::from_str_radix(&s, radix).ok().and_then(char::from_u32)
                };
                match e {
                    'n' => word.push('\n'),
                    't' => word.push('\t'),
                    'x' => word.extend(digits(&mut i, 16, 2)),
                    'u' => word.extend(digits(&mut i, 16, 4)),
                    'U' => word.extend(digits(&mut i, 16, 8)),
                    '0'..='7' => {
                        i -= 1;
                        word.extend(digits(&mut i, 8, 3));
                    }
                    _ => word.push(e),
                }
            }
            _ => word.push(q),
        }
    }
    i
}

/// Reads the rest of a redirection operator that started with `ch` (`>>`, `2>&`, `<<<`), from `i`, and marks the
/// next word as its target. Returns the index past the operator.
fn redirect(l: &mut Level, c: &[char], mut i: usize, ch: char) -> usize {
    let mut op = String::new();
    while let Some(&n) = c.get(i).filter(|&&n| "<>&|".contains(n)) {
        op.push(n);
        i += 1;
    }
    l.redirect = Some(if ch == '<' && op == "<<" { Redirect::Here } else { Redirect::File });
    i
}

/// Reads the bodies of the heredocs started on the line that ended just before `i` into their commands' stdin.
fn read_heredocs(p: &mut Parse, c: &[char], mut i: usize, heredocs: &mut Vec<(String, usize, bool)>) -> usize {
    for (delimiter, id, quoted) in heredocs.drain(..) {
        while i < c.len() {
            let end = c[i..].iter().position(|&n| n == '\n').map_or(c.len(), |p| i + p);
            let line: String = c[i..end].iter().collect();
            i = end + 1;
            if line.trim() == delimiter {
                break;
            }
            p.cmds[id].stdin += &line;
            p.cmds[id].stdin.push('\n');
            if !quoted {
                p.cmds[id].expands += &line;
                p.cmds[id].expands.push('\n');
            }
        }
    }
    i.min(c.len())
}

// ---- Loft's side: `POST /guard/<agent id>` ------------------------------

#[derive(serde::Deserialize)]
pub struct GuardRequest {
    changes: Vec<Change>,
    #[serde(default)]
    unwatched: Option<Unwatched>,
}

/// Asks the user about a command that runs a program from `UNWATCHED`, then about each change to a checkout under the
/// projects folder (that isn't an agent's workspace), one after the other within one `ASK_TIMEOUT` (the hook's own
/// timeout covers one), and answers the hook with whether the command may run. It is Allow once or Deny only: there
/// is no rule to save.
pub async fn handle(
    axum::extract::State(state): axum::extract::State<crate::state::AppState>,
    axum::extract::Path(agent_id): axum::extract::Path<String>,
    axum::Json(req): axum::Json<GuardRequest>,
) -> axum::Json<Value> {
    let projects = state.settings.get().projects_dir;
    let projects = crate::sys::canonical(&projects).unwrap_or(projects);
    let storage = crate::sys::canonical(&state.cfg.storage_dir).unwrap_or_else(|_| state.cfg.storage_dir.clone());
    let deadline = tokio::time::Instant::now() + ASK_TIMEOUT;
    if let Some(u) = req.unwatched
        && let Ok(Some(a)) = state.db.get_agent(&agent_id)
    {
        let reason = format!("{} runs {}, which can stop any process, and Loft can't tell whose: {}", a.name, u.program, u.command);
        let input = json!({ "command": u.command });
        // A Kill with no rule: Allow once or Deny.
        let d = crate::agents::ask_permission_for(&state, &a.id, "prompt", "Kill", input, &reason, String::new(), deadline.saturating_duration_since(tokio::time::Instant::now())).await;
        if !d.allow {
            let why = d.message.unwrap_or_else(|| "The user denied it.".into());
            let message = format!(
                "Loft didn't run this: it runs {}, which can stop processes that aren't yours, so it asked the user. {why} Stop processes with kill, pkill or killall (or taskkill on Windows) by name, right in your command: Loft lets them stop your own.",
                u.program
            );
            return axum::Json(json!({ "allow": false, "message": message }));
        }
    }
    for change in req.changes {
        // Read again each time: an "Always allow" for one folder may cover the next.
        let Ok(Some(a)) = state.db.get_agent(&agent_id) else { break };
        let at = change.folder.clone();
        let unchecked = change.command == TOO_COMPLEX;
        if !unchecked && (!at.starts_with(&projects) || crate::storage::holds_in(&at, &storage)) {
            continue;
        }
        let folder = at.display().to_string();
        let reason = if unchecked {
            format!("{} runs a command too complex for Loft to check, from {folder}: it may change your checkouts", a.name)
        } else {
            format!("{} wants to change your checkout at {folder}, not its own clone: {}", a.name, change.command)
        };
        let input = json!({ "command": change.command, "folder": folder });
        let wait = deadline.saturating_duration_since(tokio::time::Instant::now());
        let d = crate::agents::ask_permission_for(&state, &a.id, "prompt", "Checkout", input, &reason, String::new(), wait).await;
        if d.allow {
            continue;
        }
        let why = d.message.unwrap_or_else(|| "The user denied it.".into());
        let ws = crate::agents::workspace(&state, &a.id);
        let what = if unchecked { "is too complex for Loft to check and could change the user's own checkouts".to_string() } else { format!("changes {folder}, the user's own checkout") };
        let message = format!(
            "Loft didn't run this: it {what}, so it asked the user. {why} Work in your own clone in your workspace ({}): clone the project there if it isn't yet.",
            ws.display()
        );
        return axum::Json(json!({ "allow": false, "message": message }));
    }
    axum::Json(json!({ "allow": true }))
}

/// How long a change to a user's checkout waits for the user.
#[cfg(not(test))]
const ASK_TIMEOUT: std::time::Duration = crate::agents::PERMISSION_TIMEOUT;
#[cfg(test)]
const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

#[cfg(test)]
mod tests {
    use super::*;

    // These are only ever scanned as text: nothing here runs a command.

    #[test]
    fn kills_by_name_run_through_loft_without_asking() {
        // Loft's `kill`, `pkill` and `killall` functions, or the commands of those names first on PATH, get these.
        for cmd in [
            "pkill -f vite",
            "killall node",
            "kill 1234",
            "kill -9 $!",
            "kill %1",
            "kill -9 -1",
            "kill 0",
            "cd x && pkill -f foo",
            "kill $(pgrep -f next)",
            "pgrep -f vite | xargs kill",
            "pgrep -f vite | xargs -n 1 kill -9",
            "PID=$(pgrep -f vite); kill $PID",
            "lsof -ti tcp:3000 -sTCP:LISTEN | xargs kill",
            "(cd /tmp; pkill x)",
            "echo $(kill 12)",
            "eval \"kill 12\"",
            "env FOO=1 pkill x",
            "nohup killall x >/dev/null 2>&1 &",
            "timeout 5 kill 12",
            "nice -n 5 kill 12",
            "exec kill 12",
            "find . -name x -exec kill {} \\;",
            "f() { kill 12; }; f",
            "if true; then killall node; fi",
            // Another shell finds pkill and killall on PATH: only its `kill` is a builtin.
            "bash -c 'pkill -f x'",
            "echo 'killall node' | sh",
            "watch 'pkill x'",
            "pgrep x | xargs -I{} sh -c 'echo {}'",
        ] {
            assert!(!unscoped(cmd), "should run: {cmd}");
        }
    }

    #[test]
    fn kills_that_skip_loft_are_refused() {
        for cmd in [
            "/bin/kill 1234",
            "env -iS'kill 1'",
            "env -S '-i kill 1'",
            "/usr/bin/pkill -f vite",
            "cd x && /usr/bin/killall node",
            "sudo kill 1234",
            "sudo -u me pkill x",
            "doas killall node",
            "command kill 12",
            "builtin kill 12",
            "nohup /bin/kill 12 &",
            "pgrep x | xargs /bin/kill",
            "find . -exec /bin/kill {} \\;",
            "sh -c 'kill 12'",
            "bash -c -- \"kill -9 $PID\"",
            "zsh -lc 'cd /tmp; kill 12'",
            "bash -eo pipefail -c 'kill 12'",
            "PID=$(cat p); sh -c \"kill $PID\"",
            "pgrep x | xargs -I{} sh -c 'kill {}'",
            "echo 'kill 12' | sh",
            "printf 'cd /tmp\\nkill 12\\n' | zsh",
            "bash <<'EOF'\ncd /tmp\nkill 12\nEOF",
            "bash <<< 'kill 12'",
            "cat <<'EOF' | bash\nkill 12\nEOF",
            "watch -n 1 'kill 12'",
            "script -c 'kill 12' /dev/null",
            "eval \"sh -c 'kill 12'\"",
            "$'/bin/kill' 12",
            "sh -c \"eval 'kill 12'\"",
            // PATH emptied, changed or unset: the real kill is found.
            "env -i kill 123",
            "env - kill 123",
            "env --ignore-environment pkill x",
            "env PATH=/bin kill 123",
            "env -P /bin kill 123",
            "env -u PATH kill 123",
            "env --unset=PATH xargs kill",
            "PATH=/bin:/usr/bin xargs kill",
            "PATH=/bin; pgrep x | xargs kill",
            "export PATH=/bin:$PATH; echo 12 | xargs kill",
            "path=(/bin $path); find . -exec kill {} +",
            "unset PATH; echo 12 | xargs kill",
            "typeset -x PATH=/bin; xargs kill < pids",
            "sh -c 'PATH=/bin; xargs kill' < pids",
            // A function that calls the real command.
            "kill() { /bin/kill \"$@\"; }; kill 12",
            "function kill { command kill \"$@\"; }",
        ] {
            assert!(unscoped(cmd), "should refuse: {cmd}");
        }
    }

    #[test]
    fn on_windows_taskkill_by_name_runs_and_other_spellings_or_cmd_are_refused() {
        // Loft's taskkill function, or the command of that name first on PATH.
        for cmd in [
            "taskkill //PID 1234 //F",
            "taskkill -im node.exe -f",
            "tasklist | grep node; taskkill //IM node.exe //T",
            "netstat -ano | grep :3000 | awk '{print $5}' | xargs taskkill //F //PID",
            "cmd //c echo hi",
            "cmd //c \"dir & echo taskkill\"",
            "start notepad",
            "echo dir | cmd",
        ] {
            assert!(!unscoped(cmd), "should run: {cmd}");
        }
        for cmd in [
            // Another spelling finds the real command, not Loft's function.
            "taskkill.exe //PID 1",
            "TASKKILL //PID 1",
            "TaskKill //PID 1",
            "kill.exe 12",
            "Pkill node",
            "/c/Windows/System32/taskkill //PID 1",
            "C:/Windows/System32/taskkill.exe -PID 1",
            "'C:\\Windows\\System32\\taskkill.exe' /PID 1",
            // Bash keeps the backslashes of a path in double quotes.
            "\"C:\\Windows\\System32\\taskkill.exe\" //PID 1",
            "\"C:\\Windows\\System32\\cmd.exe\" //c taskkill //PID 1",
            "cmd //c \"C:\\Windows\\System32\\taskkill.exe /pid 1\"",
            "cmd //c \"%SystemRoot%\\System32\\taskkill.exe /F /PID 1\"",
            "cmd //c \"x\\taskkill /pid 1\"",
            "xargs taskkill.exe //PID < pids",
            "sh -c 'taskkill.exe //PID 1'",
            // cmd runs the real taskkill, whatever is around it.
            "cmd //c taskkill //PID 1",
            "cmd /c \"taskkill /F /PID 1\"",
            "cmd.exe /C taskkill /PID 1",
            "CMD //C taskkill /PID 1",
            "'C:\\Windows\\System32\\cmd.exe' /c taskkill /PID 1",
            "cmd //d //s //c \"echo x & taskkill /PID 1\"",
            "cmd /ctaskkill /PID 1",
            "cmd //c \"@taskkill /PID 1\"",
            "cmd //c \"call taskkill /PID 1\"",
            "cmd //c \"start /b taskkill /PID 1\"",
            "cmd //c \"start \\\"\\\" taskkill /PID 1\"",
            "cmd //c \"for /f %i in (pids.txt) do taskkill /PID %i\"",
            "cmd //c \"if exist x.pid taskkill /PID 1\"",
            "cmd //c \"if exist x.pid (echo y) else (taskkill /PID 1)\"",
            "cmd //c \"cmd /c taskkill /PID 1\"",
            "cmd //c \"task^kill /PID 1\"",
            "cmd //c \"kill 1\"",
            "cmd //c 'echo hi && (taskkill /PID 1)'",
            "echo taskkill /PID 1 | cmd",
            "cmd <<'EOF'\ntaskkill /PID 1\nEOF",
            "start taskkill //PID 1",
            "sh -c 'cmd //c taskkill //PID 1'",
            "xargs -I{} cmd //c taskkill //PID {} < pids",
        ] {
            assert!(unscoped(cmd), "should refuse: {cmd}");
        }
    }

    /// The Windows forms the security review of #430 found passing (#505).
    #[test]
    fn on_windows_shells_cmd_and_start_by_any_spelling_are_read() {
        for cmd in [
            // Another shell finds Loft's taskkill, pkill and killall on PATH, by whatever spelling it is started.
            "bash.exe -c 'pkill -f vite'",
            "\"C:\\Program Files\\Git\\bin\\bash.exe\" -c 'taskkill //PID 1'",
            "cmd /d/c echo hi",
            "cmd //c \"dir/w\"",
            "cmd //c \"start \\\"\\\" /b notepad\"",
            "start \"My title\" notepad",
            "/usr/bin/start notepad",
            "start //b npm run dev",
        ] {
            assert!(!unscoped(cmd), "should run: {cmd}");
            assert_eq!(unwatched(cmd), None, "{cmd}");
        }
        for cmd in [
            "bash.exe -c 'kill 1234'",
            "sh.exe -c 'kill 1234'",
            "SH.EXE -c 'kill 1234'",
            "\"C:\\Program Files\\Git\\bin\\bash.exe\" -c 'kill 1234'",
            "'C:\\Program Files\\Git\\usr\\bin\\sh.exe' -c 'kill 1234'",
            "/c/Program\\ Files/Git/bin/bash.exe -c 'kill 1234'",
            "bash.exe <<'EOF'\nkill 1234\nEOF",
            "bash.exe -c 'taskkill.exe //PID 1'",
            // cmd ends a program's name at a `/`.
            "cmd //c \"taskkill/pid 1234 /f\"",
            "cmd //c \"@taskkill/f /pid 1234\"",
            "cmd //c \"cmd/c taskkill /pid 1234\"",
            "cmd //c \"start/b taskkill /pid 1234\"",
            // start's title and options, in either order.
            "cmd //c \"start \\\"\\\" /b taskkill /pid 1234\"",
            "cmd //c \"start /b \\\"\\\" taskkill /pid 1234\"",
            "cmd //c \"start \\\"t\\\" /min /b taskkill /pid 1234\"",
            "cmd //c \"start /d C:\\ taskkill /pid 1234\"",
            // cmd's switches sharing a word.
            "cmd /d/c taskkill /pid 1234",
            "cmd //d//c taskkill //pid 1234",
            "cmd /q/d/ctaskkill /pid 1234",
            "cmd.exe /D/C \"taskkill /F /PID 1234\"",
            // Git Bash's start, by path, with a title Git Bash passes on unquoted.
            "start \"title\" taskkill //F //PID 1",
            "start \"my title\" taskkill //F //PID 1",
            "/usr/bin/start taskkill //F //PID 1",
            "/usr/bin/start \"\" taskkill //F //PID 1",
            "START //b taskkill //PID 1",
        ] {
            assert!(unscoped(cmd), "should refuse: {cmd}");
        }
    }

    /// PowerShell, wmic and tskill can stop any process in ways the guard can't read: running one asks the user, by any
    /// spelling and wherever the guard reads a command, without refusing it (#505).
    #[test]
    fn powershell_wmic_and_tskill_ask_the_user() {
        for (cmd, program) in [
            ("powershell -Command \"Stop-Process -Id 1234\"", "powershell"),
            ("powershell -c 'taskkill /PID 1234'", "powershell"),
            ("powershell.exe -NoProfile -enc UwB0AG8AcAAtAFAAcgBvAGMAZQBzAHMA", "powershell"),
            ("PowerShell -EncodedCommand UwB0AG8AcAA=", "powershell"),
            ("'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe' -c 'Stop-Process -Name node'", "powershell"),
            ("pwsh -c 'Get-Process node | Stop-Process'", "pwsh"),
            ("pwsh.exe -Command kill 1234", "pwsh"),
            ("echo 'Stop-Process -Id 1' | pwsh -", "pwsh"),
            ("tskill 1234", "tskill"),
            ("tskill.exe node", "tskill"),
            ("wmic process where \"name='node.exe'\" delete", "wmic"),
            ("wmic process where processid=1234 call terminate", "wmic"),
            ("cd x && pgrep vite | xargs tskill", "tskill"),
            ("bash -c 'pwsh -c x'", "pwsh"),
            ("bash.exe -c 'powershell -c x'", "powershell"),
            ("cmd //c \"tskill 1234\"", "tskill"),
            ("cmd //c \"wmic process where processid=1 delete\"", "wmic"),
            ("cmd //c \"if exist x.pid powershell -c x\"", "powershell"),
            ("cmd //c \"powershell/c Stop-Process 1\"", "powershell"),
            ("start powershell -c x", "powershell"),
            ("start \"\" pwsh -c x", "pwsh"),
            ("env FOO=1 nohup powershell -c x &", "powershell"),
            ("eval 'wmic process call terminate'", "wmic"),
        ] {
            assert_eq!(unwatched(cmd), Some(program), "should ask: {cmd}");
            assert!(!unscoped(cmd), "asks, not refused: {cmd}");
        }
        for cmd in [
            "echo powershell",
            "grep -rn 'pwsh\\|tskill' src",
            "man wmic",
            "cat tskill.txt",
            "command -v pwsh",
            "type powershell",
            "git log --grep=powershell",
            "ls ~/.config/powershell",
            "cmd //c \"echo powershell\"",
        ] {
            assert_eq!(unwatched(cmd), None, "should run: {cmd}");
        }
        let input = |cmd: &str| json!({ "tool_name": "Bash", "tool_input": { "command": cmd } }).to_string();
        assert_eq!(unwatched_in(&input("tskill 12")), Some(Unwatched { program: "tskill".into(), command: "tskill 12".into() }));
        assert_eq!(unwatched_in(&input("pkill vite")), None);
        assert_eq!(unwatched_in("not json"), None);
        assert!(check(&input("pwsh -c x")).is_ok());
    }

    /// Everyday Unix commands stay as they were: none asks, and only the kills that skipped Loft before are refused.
    #[test]
    fn unix_commands_stay_as_they_were() {
        for cmd in ["ls -la /usr/bin", "npm run build", "cargo test", "git status", "ps aux | grep node", "pkill -f vite", "kill $(lsof -ti :3000)", "bash -c 'pkill x'", "start-server", "./start.sh", "sh ./start", "push"] {
            assert!(!unscoped(cmd), "should run: {cmd}");
            assert_eq!(unwatched(cmd), None, "{cmd}");
        }
        for cmd in ["bash -c 'kill 1'", "/bin/kill 1", "sudo pkill x"] {
            assert!(unscoped(cmd), "should refuse: {cmd}");
        }
    }

    #[test]
    fn path_changes_without_a_kill_and_appends_run() {
        for cmd in [
            "export PATH=\"$PWD/node_modules/.bin:$PATH\"; npm test",
            "PATH=/opt/bin:$PATH cargo build",
            "export PATH=\"$PATH:$HOME/bin\"; kill 12",
            "PATH+=:/opt/bin; kill 12",
            "PATH=${PATH}:/opt/bin pgrep x | xargs kill",
            "env FOO=1 kill 12",
            "env -C /tmp kill 12",
            "unset FOO; kill 12",
            "unalias ll; kill 12",
        ] {
            assert!(!unscoped(cmd), "should run: {cmd}");
        }
    }

    #[test]
    fn mentions_and_lookups_run() {
        for cmd in [
            "pgrep -f vite",
            "ps aux | grep vite",
            "grep -r pkill src",
            "echo \"don't pkill\"",
            "echo 'sudo kill 1'",
            "git commit -m \"$(cat <<'EOF'\nNever /bin/kill (or sudo kill)\nEOF\n)\"",
            "cat <<EOF > notes.md\nsh -c 'kill 1'\nEOF",
            "echo 'kill 12' > notes.md",
            "echo 'kill 12' | grep kill",
            "bash script.sh <<EOF\nkill 12\nEOF",
            "command -v kill",
            "command -V killall",
            "type pkill",
            "man kill",
            "case $1 in kill) echo no;; esac",
            "# /bin/kill 12\nls",
            "rg '/bin/kill' backend/src",
        ] {
            assert!(!unscoped(cmd), "should run: {cmd}");
        }
    }

    #[test]
    fn the_hook_refuses_only_a_kill_that_skips_loft() {
        let input = |cmd: &str| json!({ "tool_name": "Bash", "tool_input": { "command": cmd } }).to_string();
        assert!(check(&input("cd x && sudo kill -9 1234")).unwrap_err().contains("Run kill, pkill or killall (or taskkill on Windows) by name"));
        // Kills by name, even of a pattern, go through Loft.
        for cmd in ["pkill -f vite", "killall node", "kill 1234", "pgrep x | xargs kill"] {
            assert!(check(&input(cmd)).is_ok(), "{cmd}");
        }
        assert!(check("not json").is_ok());
        assert!(check("{}").is_ok());
    }

    #[test]
    fn settings_run_this_binary_as_the_bash_hook() {
        let exe = std::path::Path::new("/Apps/it's here/loft");
        let unix = hooks_on(exe, false);
        let hook = &unix["PreToolUse"][0];
        assert_eq!(hook["matcher"], "Bash");
        assert_eq!(hook["hooks"][0]["command"], r"'/Apps/it'\''s here/loft' kill-guard");
        // On Windows, by the build an update set aside while it builds the next one.
        let windows = hooks_on(exe, true);
        assert_eq!(windows["PreToolUse"][0]["hooks"][0]["command"], r#"l='/Apps/it'\''s here/loft'; [ -f "$l" ] || l='/Apps/it'\''s here/loft.old'; "$l" kill-guard"#);
        assert_eq!(hooks(exe), if cfg!(windows) { windows.clone() } else { unix.clone() });
        // It may wait for the user about a change to their checkout.
        assert_eq!(hook["hooks"][0]["timeout"], crate::agents::TOOL_WAIT.as_secs());
    }

    /// While an update builds on Windows, `loft.exe` is gone (moved to `loft.old.exe`, the build still running) until
    /// cargo writes the new one: the hook runs the set-aside build meanwhile, and the new one once it's there.
    #[cfg(unix)]
    #[test]
    fn during_an_update_s_build_the_hook_runs_the_set_aside_build() {
        let dir = crate::testdir::for_this_test("hook-set-aside");
        let (exe, old) = (dir.join("it's loft"), dir.join("it's loft.old"));
        let fake = |p: &std::path::Path, name: &str| {
            std::fs::write(p, format!("#!/bin/sh\nprintf '%s,' {name} \"$@\"\n")).unwrap();
            crate::owner_only::executable(p).unwrap();
        };
        let command = hooks_on(&exe, true)["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap().to_string();
        let run = || String::from_utf8_lossy(&crate::sys::command("/bin/bash").arg("-c").arg(&command).output().unwrap().stdout).into_owned();
        fake(&old, "old");
        assert_eq!(run(), "old,kill-guard,");
        fake(&exe, "new");
        assert_eq!(run(), "new,kill-guard,");
    }

    // A user's checkout and an agent's clone of it, as the Loft workspace sits inside the user's repo. Unix paths:
    // Windows reads `/nowhere` as a folder on the current drive (`D:\nowhere`), so the tests that compare the folders
    // found run on Unix only.
    const USER: &str = "/nowhere/dev/loft";
    const STORAGE: &str = "/nowhere/dev/loft/agent-local-storage";
    const CLONE: &str = "/nowhere/dev/loft/agent-local-storage/abc/loft";

    /// The folders the hook would ask Loft about, for `cmd` run in `cwd`, with Loft's ceiling at `STORAGE`.
    fn asks_all(cmd: &str, cwd: &str) -> Vec<PathBuf> {
        let input = json!({ "tool_name": "Bash", "cwd": cwd, "tool_input": { "command": cmd } }).to_string();
        outside_changes(&input, &[PathBuf::from(STORAGE)]).into_iter().map(|c| c.folder).collect()
    }

    #[cfg(unix)]
    #[test]
    fn only_the_storage_folder_loft_uses_is_trusted_not_any_of_that_name() {
        // A folder an agent made, or the old one in the checkout, named like the storage folder.
        for stray in ["/nowhere/dev/loft/agent-local-storage-old/x", "/nowhere/elsewhere/agent-local-storage/x", "/nowhere/agent-local-storage/x"] {
            let input = json!({ "tool_name": "Bash", "cwd": stray, "tool_input": { "command": "cargo build" } }).to_string();
            assert_eq!(outside_changes(&input, &[PathBuf::from("/data/loft/loft-1a2b3c4d/agent-local-storage")]), vec![Change { folder: stray.into(), command: "cargo build".into() }]);
            assert!(!crate::storage::holds_in(Path::new(stray), Path::new("/data/loft/loft-1a2b3c4d/agent-local-storage")));
        }
        // With no ceiling (not run by Loft), nothing is trusted.
        let input = json!({ "tool_name": "Bash", "cwd": CLONE, "tool_input": { "command": "cargo build" } }).to_string();
        assert_eq!(outside_changes(&input, &[]).len(), 1);
        assert_eq!(asks("cargo build", CLONE), None, "the agent's own clone");
    }

    #[cfg(windows)]
    #[test]
    fn git_bash_drive_paths_are_the_drive_on_windows() {
        // As Git Bash's `pwd` prints them (`/c/...`), next to Windows' own forms.
        let asks = |cmd: &str, cwd: &str| {
            let input = json!({ "tool_name": "Bash", "cwd": cwd, "tool_input": { "command": cmd } }).to_string();
            outside_changes(&input, &[PathBuf::from(r"C:\nowhere\dev\loft\agent-local-storage")]).into_iter().map(|c| c.folder).collect::<Vec<_>>()
        };
        let user = [PathBuf::from(r"C:\nowhere\dev\loft")];
        let (clone, bash_clone) = (r"C:\nowhere\dev\loft\agent-local-storage\abc\loft", "/c/nowhere/dev/loft/agent-local-storage/abc/loft");
        for cwd in [clone, bash_clone] {
            for cmd in [
                "git -C /c/nowhere/dev/loft reset --hard",
                "git -C /C/nowhere/dev/loft reset --hard",
                "git -C C:/nowhere/dev/loft reset --hard",
                "cd /c/nowhere/dev/loft && git checkout main",
                "cd /c/nowhere/dev/loft/agent-local-storage/abc/loft/../../.. && git pull",
                "git --work-tree=/c/nowhere/dev/loft reset --hard",
            ] {
                assert_eq!(asks(cmd, cwd), user, "should ask: {cmd} (in {cwd})");
            }
            for cmd in [
                "git reset --hard origin/main",
                "git -C /c/nowhere/dev/loft/agent-local-storage/abc/loft reset --hard",
                "cd /c/nowhere/dev/loft/agent-local-storage/abc/loft && git checkout main",
                "git -C /c/nowhere/dev/loft status",
            ] {
                assert_eq!(asks(cmd, cwd), [] as [PathBuf; 0], "should run: {cmd} (in {cwd})");
            }
        }
        // The hook's folder in Git Bash's form, in the user's checkout.
        assert_eq!(asks("git checkout main", "/c/nowhere/dev/loft"), user);
        assert_eq!(asks("git checkout main", "/C/nowhere/dev/loft"), user);
    }

    /// The one folder the hook would ask Loft about.
    fn asks(cmd: &str, cwd: &str) -> Option<PathBuf> {
        let all = asks_all(cmd, cwd);
        assert!(all.len() <= 1, "{cmd}: {all:?}");
        all.into_iter().next()
    }

    #[cfg(unix)]
    #[test]
    fn changes_to_a_users_checkout_go_to_loft_with_the_folder() {
        let user = Some(PathBuf::from(USER));
        for (cmd, cwd) in [
            // What happened on 2026-11-12.
            ("cd /nowhere/dev/loft; git checkout --detach 3ddf495c", CLONE),
            ("cd ../../..; git checkout main", CLONE),
            ("cd ../../.. && cargo build", CLONE),
            ("git -C /nowhere/dev/loft switch main", CLONE),
            ("git -C ../../.. pull --ff-only", CLONE),
            ("git --work-tree=/nowhere/dev/loft reset --hard", CLONE),
            ("git reset --hard origin/main", USER),
            ("git pull", USER),
            ("git merge feat", USER),
            ("git rebase main", USER),
            ("git commit -am wip", USER),
            ("git stash", USER),
            ("git stash pop", USER),
            ("git clean -fdx", USER),
            ("git -c core.pager=cat checkout -b x", USER),
            ("cargo build --release", USER),
            ("cargo test", USER),
            ("pnpm install", USER),
            ("npm ci", USER),
            ("yarn", USER),
            ("xcodebuild -scheme Loft -destination 'platform=iOS Simulator,id=1' build", USER),
            ("sh -c 'cd /nowhere/dev/loft && git pull'", CLONE),
            ("eval 'git checkout main'", USER),
            ("git status && git checkout main", USER),
        ] {
            assert_eq!(asks(cmd, cwd), user, "should ask: {cmd} (in {cwd})");
        }
        assert_eq!(asks("cd frontend && pnpm install", USER), Some(PathBuf::from("/nowhere/dev/loft/frontend")));
    }

    #[test]
    fn program_names_are_matched_in_any_case_and_windows_form() {
        assert_eq!(program("GIT"), "git");
        assert_eq!(program("/usr/bin/Git"), "git");
        assert_eq!(program("git.exe"), "git");
        assert_eq!(program("NPM.CMD"), "npm");
        assert_eq!(program("build.bat"), "build");
        assert_eq!(program("more.com"), "more");
        assert_eq!(program("build.sh"), "build.sh");
        assert_eq!(program(".exe"), ".exe");
        assert_eq!(program("baſh"), "bash");
        assert_eq!(program("ſudo"), "sudo");
        assert_eq!(program("/usr/bin/xargſ"), "xargs");
        // Builtins only as written.
        assert_eq!(program("EVAL"), "EVAL");
        assert_eq!(program("eval.exe"), "eval.exe");
        assert_eq!(program("Cd"), "Cd");
        assert_eq!(program("eval"), "eval");
        // A Windows path, Git Bash's or a drive's.
        assert_eq!(program("C:\\Windows\\System32\\TaskKill.EXE"), "taskkill");
        assert_eq!(program("C:git.exe"), "git");
    }

    // The checkout guard's answers are Unix paths here, like the other checkout guard tests.
    #[cfg(unix)]
    #[test]
    fn the_checkout_guard_matches_program_names_in_any_case_and_windows_form() {
        let user = Some(PathBuf::from(USER));
        for (cmd, cwd) in [
            ("GIT -C /nowhere/dev/loft reset --hard", CLONE),
            ("Git -C /nowhere/dev/loft reset --hard", CLONE),
            ("git.exe -C /nowhere/dev/loft reset --hard", CLONE),
            ("GIT.EXE reset --hard", USER),
            ("/usr/bin/GIT reset --hard", USER),
            ("npm.cmd install", USER),
            ("PNPM install", USER),
            ("cargo.exe build", USER),
            ("ENV git reset --hard", USER),
            ("env.exe git.exe reset --hard", USER),
            ("SUDO git reset --hard", USER),
            ("NICE -n 5 git reset --hard", USER),
            ("ENV -C /nowhere/dev/loft git reset --hard", CLONE),
            ("bash.exe -c 'git -C /nowhere/dev/loft reset --hard'", CLONE),
            ("BASH.EXE -c 'git -C /nowhere/dev/loft reset --hard'", CLONE),
            // The long s: APFS folds `baſh` to bash.
            ("baſh -c 'git -C /nowhere/dev/loft reset --hard'", CLONE),
            ("ſudo git -C /nowhere/dev/loft reset --hard", CLONE),
            ("echo x | xargſ git -C /nowhere/dev/loft reset --hard", CLONE),
            ("ENV ſh -c 'git -C /nowhere/dev/loft reset --hard'", CLONE),
            ("PRINTF 'GIT -C /nowhere/dev/loft reset --hard' | SH", CLONE),
            ("echo.exe 'git -C /nowhere/dev/loft reset --hard' | bash", CLONE),
        ] {
            assert_eq!(asks(cmd, cwd), user, "should ask: {cmd} (in {cwd})");
        }
        // Not naming a user checkout, they run as before.
        for (cmd, cwd) in [("GIT reset --hard", CLONE), ("git.exe -C /nowhere/dev/loft status", CLONE), ("NPM.CMD install", CLONE), ("GIT status", USER)] {
            assert_eq!(asks(cmd, cwd), None, "should run: {cmd} (in {cwd})");
        }
        // Only the shell's own `cd` moves it: `CD` runs /usr/bin/cd, and git stays in the agent's clone.
        assert_eq!(asks("CD /nowhere/dev/loft; git reset --hard", CLONE), None);
        // `EVAL` isn't the builtin: the shell stays in the user's checkout.
        for cmd in ["cd /nowhere/dev/loft; EVAL 'cd /nowhere/dev/loft/agent-local-storage/abc/loft'; git reset --hard", "cd /nowhere/dev/loft; eval.exe 'cd /nowhere/dev/loft/agent-local-storage/abc/loft'; git reset --hard"] {
            assert!(asks_all(cmd, CLONE).contains(&PathBuf::from(USER)), "should ask: {cmd}");
        }
    }

    #[test]
    fn kill_wrappers_are_seen_through_in_any_case_and_windows_form() {
        for cmd in ["ENV /bin/kill 12", "Env -i kill 12", "env.exe -i taskkill.exe; /bin/kill 12", "SUDO kill 12", "XARGS /bin/kill", "xargs.exe /bin/kill", "NOHUP /bin/kill 12", "BASH -c 'kill 12'", "sh.exe -c 'kill 12'", "FIND . -exec /bin/kill {} ;", "ENV PATH=/bin KILL 12", "/bin/KILL 12", "/bin/kill.exe 12", "PRINTF 'kill 12' | sh", "ECHO 'kill 12' | bash", "echo 'kill 12' | BASH", "printf.exe 'kill 12' | sh.exe", "CAT <<'EOF' | sh\nkill 12\nEOF", "baſh -c 'kill 12'", "ſudo kill 12", "xargſ /bin/kill", "ſh -c 'kill 12'", "ſudo -u me pkill x"] {
            assert!(unscoped(cmd), "should refuse: {cmd}");
        }
        for cmd in ["XARGS kill", "ENV FOO=1 pkill x", "env taskkill /pid 12", "NICE -n 5 killall node"] {
            assert!(!unscoped(cmd), "should run: {cmd}");
        }
        // Another spelling of the tool itself skips Loft's function, which has only the exact name: the real one runs.
        for cmd in ["env.exe taskkill.exe /pid 12", "KILL 12"] {
            assert!(unscoped(cmd), "should refuse: {cmd}");
        }
    }

    #[test]
    fn the_agents_own_clone_and_reading_run_without_asking() {
        for (cmd, cwd) in [
            // In the agent's own clone.
            ("git checkout --detach 3ddf495c", CLONE),
            ("git reset --hard origin/main && cargo build", CLONE),
            ("cd /nowhere/dev/loft/agent-local-storage/abc/loft && pnpm install", USER),
            ("git -C /nowhere/dev/loft/agent-local-storage/abc/loft switch main", USER),
            ("cd ..; git clone /nowhere/dev/loft", CLONE),
            // Reading the user's checkout.
            ("git status", USER),
            ("git log --oneline -5", USER),
            ("git diff HEAD~1", USER),
            ("git fetch origin", USER),
            ("git stash list", USER),
            ("git clean -n", USER),
            ("git -C /nowhere/dev/loft show HEAD", CLONE),
            ("cat README.md && rg checkout backend/src", USER),
            ("cargo --version", USER),
            ("xcodebuild -list", USER),
            ("pnpm run dev", USER),
            ("pnpm run build", USER),
            // An expansion where it can't change the folder: after a git subcommand, the value of an option that names no
            // folder, a script name.
            ("git commit -m \"$(cat <<'EOF'\nmessage\nEOF\n)\"", CLONE),
            ("git push origin $BRANCH", CLONE),
            ("git checkout -b $BRANCH", CLONE),
            ("git fetch origin pull/$N/head", CLONE),
            ("git log $RANGE", USER),
            ("npm run $SCRIPT", CLONE),
            ("pnpm --filter=$PKG test", CLONE),
            ("cargo test --features=$F", CLONE),
            ("npm run build", USER),
            // A folder option written as the guard reads it, inside the agent's own clone.
            ("pnpm -Cfrontend test", CLONE),
            ("npm -C frontend test", CLONE),
            ("pnpm --filter web -C frontend build", CLONE),
        ] {
            assert_eq!(asks(cmd, cwd), None, "should run: {cmd} (in {cwd})");
        }
        assert!(asks("git pull", USER).is_some());
        assert!(outside_changes("not json", &[]).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn every_folder_a_command_changes_is_asked_about() {
        let (other, user) = (PathBuf::from("/nowhere/dev/other"), PathBuf::from(USER));
        assert_eq!(asks_all("git -C /nowhere/dev/other pull; git -C /nowhere/dev/loft pull", CLONE), [other.clone(), user.clone()]);
        assert_eq!(asks_all("git pull && cd ../other && cargo build && git -C ../loft pull", USER), [user.clone(), other]);
        // Each folder once.
        assert_eq!(asks_all("cd /nowhere/dev/loft; git pull; cargo build; pnpm install", CLONE), [user]);
    }

    #[cfg(unix)]
    #[test]
    fn cd_dash_pushd_and_popd_follow_the_folder() {
        let user = Some(PathBuf::from(USER));
        for cmd in [
            "cd /nowhere/dev/loft; cd /tmp; cd -; git pull",
            "pushd /nowhere/dev/loft; git pull",
            "pushd /nowhere/dev/loft; pushd /tmp; popd; git pull",
            "pushd /nowhere/dev/loft; pushd /tmp; pushd; git pull",
            "cd /nowhere/dev/loft; cd; cd -; git pull",
        ] {
            assert_eq!(asks(cmd, CLONE), user, "should ask: {cmd}");
        }
        for cmd in [
            // Back in the clone.
            "pushd /nowhere/dev/loft; popd; git pull",
            "cd /nowhere/dev/loft; cd -; git pull",
            // Where the shell was before this command can't be told: the folder it started in stands for it.
            "cd -; git pull",
            "popd; git pull",
        ] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
        assert_eq!(asks("cd -; git pull", USER), user);
        assert_eq!(asks("cd /tmp; popd; git pull", USER), user);
    }

    #[test]
    fn a_cd_to_a_folder_named_by_a_variable_asks() {
        // Where it can't tell, it asks about the checkout around where the command was last known to be.
        let user = Some(PathBuf::from(USER));
        for (cmd, cwd) in [("cd $X && git commit -m x", USER), ("cd /nowhere/dev/loft && cd \"$X\" && git commit -m x", CLONE), ("cd /nowhere/dev/loft; cd ../$X; pnpm install", CLONE)] {
            assert_eq!(asks(cmd, cwd), user, "should ask: {cmd} (in {cwd})");
        }
        // From the agent's own clone, that is the clone: it runs.
        for cmd in [
            "D=/nowhere/dev/loft; cd $D && git reset --hard",
            "cd \"$(git rev-parse --show-toplevel)\" && git reset --hard",
            "cd `pwd` && git reset --hard",
            "pushd $X && git reset --hard",
            "cd ${D}/sub && git reset --hard",
            "cd -P $D && git reset --hard",
            "popd $X; git reset --hard",
        ] {
            assert!(asks_all(cmd, CLONE).is_empty(), "should run: {cmd}");
        }
        for cmd in ["cd -; git pull", "cd /nowhere/dev/loft/agent-local-storage/abc/loft && git pull", "cd loft && git pull"] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
    }

    #[test]
    fn scripts_it_does_not_read_and_names_built_by_other_builtins_ask() {
        let u = USER;
        for cmd in [
            format!("K=cd; trap \"CD$K=x\" EXIT; cd {u}; pnpm install"),
            format!("source /dev/stdin <<< 'cd {u}; pnpm install'"),
            format!("source /dev/stdin <<< 'cd {u}'; pnpm install"),
            format!("ln -s /dev/stdin s; source ./s <<< 'cd {u}; pnpm install'"),
            format!("echo 'cd {u}; pnpm install' | source /dev/stdin"),
            format!("source /dev/./stdin <<< 'cd {u}; pnpm install'"),
            format!("source //dev/stdin <<< 'cd {u}; pnpm install'"),
            format!(". ../../../dev/stdin <<< 'cd {u}; pnpm install'"),
            format!("PATH=/dev:$PATH . stdin <<< 'cd {u}; pnpm install'"),
            format!("zsh /dev/./stdin <<< 'cd {u}; pnpm install'"),
            format!("zsh /dev/fd/3 3<<< 'cd {u}; pnpm install'"),
            format!("BASH -c 'cd {u}; pnpm install'"),
            format!("Zsh -c 'cd {u}; pnpm install'"),
            format!("SH -c 'cd {u}; pnpm install'"),
            // A `cd` that may be a function may also be the builtin: the shell may be in the user's checkout.
            format!("K=cd; function $K {{ : }}; cd {u}; pnpm install"),
            format!("/bin/Bash -c 'cd {u}; pnpm install'"),
            // A name built from an expansion may set `CDPATH`, but a `cd` to the folder itself may still land there.
            format!("K=cd; strftime -s CD$K %s; cd {u}; pnpm install"),
            format!("K=cd; zformat -f CD$K x; cd {u}; pnpm install"),
            format!("K=cd; private CD$K=; cd {u}; pnpm install"),
            format!("K=cd; strftime -sCD$K %s; cd {u}; pnpm install"),
            format!("K=cd; strftime -qs CD$K %s; cd {u}; pnpm install"),
            format!("K=cd; zformat -F CD$K x; cd {u}; pnpm install"),
            format!("K=cd; zformat -a cd$K x; cd {u}; pnpm install"),
        ] {
            assert!(!asks_all(&cmd, CLONE).is_empty(), "should ask: {cmd}");
        }
        // What it can't tell runs.
        for cmd in [
            "source \"$F\"; pnpm install".to_string(),
            "source <(echo x); pnpm install".to_string(),
            "zsh /dev/stdin; pnpm install".to_string(),
            format!("tcsh -c 'cd {u}; pnpm install'"),
            format!("fish -c 'cd {u}; pnpm install'"),
            format!("echo 'cd {u}' > f; source ./f; pnpm install"),
            format!("echo 'cd {u}' | tee f; . ./f; pnpm install"),
            "source /dev/null; pnpm install".to_string(),
            format!("=tcsh -c 'cd {u}; pnpm install'"),
            format!("tcsh <<< 'cd {u}; pnpm install'"),
            format!("echo 'cd {u}; pnpm install' | tcsh"),
            format!("fish --command 'cd {u}; pnpm install'"),
            format!("fish -C 'cd {u}; pnpm install'"),
            format!("pwsh -Command 'cd {u}; pnpm install'"),
            format!("nu --commands 'cd {u}; pnpm install'"),
            format!("busybox sh -c 'cd {u}; pnpm install'"),
            format!("powershell -c 'cd {u}; pnpm install'"),
            format!("zsh-5.9 -c 'cd {u}; pnpm install'"),
            format!("rbash -c 'cd {u}; pnpm install'"),
            format!("oksh -c 'cd {u}; pnpm install'"),
            format!("posh -c 'cd {u}; pnpm install'"),
            format!("osh -c 'cd {u}; pnpm install'"),
            format!("rzsh -c 'cd {u}; pnpm install'"),
            format!("ion -c 'cd {u}; pnpm install'"),
            format!("oksh <<< 'cd {u}; pnpm install'"),
            format!("ksh93 -c 'cd {u}; pnpm install'"),
            format!("TCSH -c 'cd {u}; pnpm install'"),
            format!("./tcsh -c 'cd {u}; pnpm install'"),
            format!("../../../bin/zsh-5.9 -c 'cd {u}; pnpm install'"),
            format!("./ksh93 -c 'cd {u}; pnpm install'"),
            format!("echo 'cd {u}' > $PWD/env.sh; source ./env.sh; pnpm install"),
            format!("echo 'cd {u}' > ~+/env.sh; source ./env.sh; pnpm install"),
            format!("echo 'cd {u}' > src/../env.sh; source ./env.sh; pnpm install"),
            format!("echo 'cd {u}' > src/e.sh; cd src; source ./e.sh; pnpm install"),
            format!("echo 'cd {u}' > $HOME/a.sh; source ~/a.sh; pnpm install"),
            format!("echo 'cd {u}' > en{{v,}}.sh; source ./env.sh; pnpm install"),
            "echo ${x:-$(cp /tmp/x ./env.sh)}; source ./env.sh; pnpm install".to_string(),
            format!("ls ./env.sh || echo 'cd {u}' > $PWD/env.sh; source ./env.sh; pnpm install"),
            format!("../../../../bin/tcsh -c 'cd {u}; pnpm install'"),
            format!("~/../../bin/tcsh -c 'cd {u}; pnpm install'"),
            format!("node_modules/.bin/fish -c 'cd {u}; pnpm install'"),
        ] {
            assert!(asks_all(&cmd, CLONE).is_empty(), "should run: {cmd}");
        }
        for cmd in ["bashdb x; cargo test", "dashboard; cargo test", "zsh_prompt_test; cargo test", "ssh host ls", "source ~/.zshrc", ". ./env.sh", "trap 'rm -f tmp' EXIT; cargo test", "./build.sh; cargo test", "scripts/test.sh; cargo test", "hash -r; cargo test", "rehash; cargo test", "trash x; cargo test", "BASH -c 'cd backend; cargo test'", "[ -f ./env.sh ] && source ./env.sh; pnpm install", "[[ -f ./env.sh ]] && . ./env.sh; cat ./env.sh; pnpm install"] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
    }

    #[test]
    fn quoted_heredoc_bodies_are_plain_text() {
        let u = USER;
        for d in ["'EOF'", "\"EOF\"", "\\EOF", "E'O'F"] {
            for cmd in [
                format!("cat > body.md <<{d}\nsends `PurchaseChannel` to `?channel=` and $(rm -rf x)\nEOF"),
                format!("git commit -F - <<{d}\n`ln -s {u} backend`\nEOF"),
                format!("gh pr create --body-file - <<{d}\n$(ln -s {u} backend)\nEOF"),
            ] {
                assert_eq!(asks(&cmd, CLONE), None, "{cmd}");
            }
        }
        let cmd = "cat > body.md <<-'EOF'\n\t`PurchaseChannel`\n\tEOF".to_string();
        assert_eq!(asks(&cmd, CLONE), None, "{cmd}");
        for cmd in [
            format!("cat <<EOF\n$(cd {u}; pnpm install)\nEOF"),
            format!("cat <<EOF\n`cd {u}; pnpm install`\nEOF"),
        ] {
            assert!(!asks_all(&cmd, CLONE).is_empty(), "{cmd}");
        }
    }

    #[test]
    fn a_literal_checkout_asks_whatever_else_is_unknown() {
        let u = USER;
        let h = dirs::home_dir().unwrap().join("dev/loft");
        let h = h.display();
        let mut cmds: Vec<String> = vec![];
        // F1: an exported GIT_DIR or GIT_WORK_TREE.
        for e in [
            format!("export GIT_WORK_TREE={u}; git checkout -f ."),
            format!("export GIT_DIR={u}/.git; git branch -D other"),
            format!("export GIT_DIR={u}/.git && git reset --hard"),
            format!("declare -x GIT_DIR={u}/.git && git commit -am x"),
            format!("typeset -x GIT_DIR={u}/.git; git reset --hard"),
            format!("GIT_DIR={u}/.git; export GIT_DIR; git reset --hard"),
            format!("export GIT_DIR=~/dev/loft/.git; git reset --hard"),
        ] {
            cmds.push(e);
        }
        // F2: a literal work tree, repository or second -C after a folder it can't place.
        for e in [
            "git clone x ny && git -C ny --work-tree={u} checkout -f .",
            "git clone x ny && git -C ny --git-dir={u}/.git checkout other",
            "git clone x ny && GIT_WORK_TREE={u} git -C ny checkout .",
            "git clone x ny && cd ny && git --work-tree={u} checkout .",
            "git init m && git -C m --work-tree={u} checkout -f .",
            "git init m && git -C m -c core.worktree={u} checkout -f .",
            "mkdir t && cd t && GIT_DIR={u}/.git git reset --hard",
            "git worktree add wt b && git -C wt --work-tree={u} checkout .",
            "git -C $D --work-tree={u} checkout .",
            "git -C $D -C {u} reset --hard",
            "cd $D; git --work-tree={u} checkout .",
        ] {
            cmds.push(e.replace("{u}", u));
        }
        // F3: $HOME in cd, pushd and --work-tree.
        for e in [
            "cd $HOME/dev/loft && git reset --hard",
            "cd \"$HOME/dev/loft\" && pnpm install",
            "cd ${HOME}/dev/loft && git pull",
            "cd $HOME && cd dev/loft && git reset --hard",
            "pushd $HOME/dev/loft && git reset --hard",
            "git --work-tree=$HOME/dev/loft checkout .",
        ] {
            cmds.push(e.to_string());
        }
        // F4: the folder stack and the old folder after literal cds.
        for e in [
            "pushd {u}; pushd {c}; pushd +1; git reset --hard",
            "pushd {u}; pushd {c}; cd ~1; git reset --hard",
            "pushd {u}; pushd {c}; git -C ~1 reset --hard",
            "cd {u}; cd {c}; cd ~-; git reset --hard",
            "cd {u}; cd {c}; git -C ~- reset --hard",
            "cd {u}; cd {c}; cd $OLDPWD; git reset --hard",
        ] {
            cmds.push(e.replace("{u}", u).replace("{c}", CLONE));
        }
        let mut failed = vec![];
        for cmd in &cmds {
            if asks_all(cmd, CLONE).is_empty() && asks_all(cmd, "/nowhere/dev/loft/agent-local-storage/abc").is_empty() {
                failed.push(cmd.clone());
            }
        }
        let _ = h;
        assert!(failed.is_empty(), "should ask:\n{}", failed.join("\n"));
    }

    #[test]
    fn open_brackets_and_subshells_dont_hide_what_follows_a_heredoc_and_homes_reach_every_option() {
        let u = USER;
        for cmd in [
            format!("x=$[ 1 + 2 ]; cat > f.md <<'EOF'\nDon't do this\nEOF\ngit -C {u} reset --hard"),
            format!("x=$[ a[1] + 2 ]; cat > f.md <<'EOF'\nDon't do this\nEOF\ngit -C {u} reset --hard"),
            format!("((echo a); cat <<'EOF'\nit's\nEOF\n)\ngit -C {u} reset --hard"),
            // A folder option with a literal path, beside a word the guard can't read.
            format!("GIT_DIR={u}/.git sh -c 'git reset --hard'"),
            format!("env GIT_DIR={u}/.git sh -c 'git reset --hard'"),
            format!("GIT_WORK_TREE={u} bash -c 'git checkout -f .'"),
            format!("git $OPTS -C {u} reset --hard"),
            format!("git $OPTS --work-tree={u} checkout ."),
            format!("pnpm -C $D --dir {u} install"),
            format!("npm --prefix $D --prefix {u} install"),
            "npm --prefix=$HOME/dev/loft install".to_string(),
            "npm install --prefix=\"$HOME/dev/loft\"".to_string(),
            "pnpm --dir=$HOME/dev/loft install".to_string(),
            "pnpm --dir=${HOME}/dev/loft install".to_string(),
            "yarn --cwd=$HOME/dev/loft install".to_string(),
            "bun install --cwd=$HOME/dev/loft".to_string(),
            "cargo build --manifest-path=$HOME/dev/loft/backend/Cargo.toml".to_string(),
        ] {
            assert!(!asks_all(&cmd, CLONE).is_empty(), "should ask: {cmd}");
        }
        // Arithmetic that closes still reads a shift.
        assert!(!asks_all(&format!("x=$[ 1 << 2 ]\ngit -C {u} reset --hard"), CLONE).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_shift_in_arithmetic_is_no_heredoc_and_a_continued_delimiter_is_unquoted() {
        let u = USER;
        for cmd in [
            format!("(( x = 1 << 2 ))\ngit -C {u} reset --hard"),
            format!("let x=1<<2\ngit -C {u} reset --hard"),
            format!("for (( i = 1 << 2; i < 9; i++ )); do :; done\ngit -C {u} reset --hard"),
            format!("echo $[ 1 << 2 ]\ngit -C {u} reset --hard"),
            format!("cat <<EOF\\\n$(git -C {u} reset --hard)\nEOF"),
        ] {
            assert_eq!(asks(&cmd, CLONE), Some(PathBuf::from(u)), "should ask: {cmd}");
        }
        assert_eq!(asks("(( x = 1 << 2 ))\ngit status", CLONE), None);
    }

    #[test]
    fn loops_heredocs_traps_and_other_forms_it_misread_ask() {
        let u = USER;
        let cases: Vec<String> = vec![
            format!("pushd {u}; git -C ~1 reset --hard"),
            format!("cd {u}; echo ${{x:-`pnpm install`}}"),
            format!("cd {u}; if [[ -n 1 ]] git commit -am ']]'"),
            format!("cat <<EOF\n${{x:-`cd {u}; pnpm install`}}\nEOF"),
            format!("cat <<EOF\n$(echo ')'; cd {u}; pnpm install)\nEOF"),
            format!("cat <<EOF\n$(case x in x) cd {u};; esac; pnpm install)\nEOF"),
            format!("cat <<EOF\n`echo \\`x\\`; cd {u}; pnpm install`\nEOF"),
            format!("cd {u}; if [[ \"]]\" == x ]] pnpm install"),
            format!("cd {u}; if [[ a ]] && [[ b ]] pnpm install"),
            format!("cd {u}; if ! [[ a ]] pnpm install"),
            format!("cd {u}; /opt/homebrew/bin/(pnpm|zzz) install"),
            format!("cd {u}; pnpm(.) install"),
            format!("cd {u}; if [[ -n 1 ]] pnpm install"),
            format!("cat <<EOF\n$(cd {u}; pnpm install)\nEOF"),
            format!("cd {u}; echo ${{$(pnpm install)}}"),
            format!("cd {u}; coproc pnpm install"),
            format!("cd {u}; pnpm{{,}} install"),
        ];
        let mut bad = vec![];
        for cmd in &cases {
            if asks_all(cmd, CLONE).is_empty() {
                bad.push(cmd.clone());
            }
        }
        assert!(bad.is_empty(), "should ask:\n{}", bad.join("\n"));
        // What it can't tell runs.
        for cmd in [
            format!("hash -d x={u}; git -C ~x reset --hard"),
            format!("alias -s t-x='cd {u}'; eval ./a.t-x; pnpm install"),
            format!("alias -g -- --x='cd {u}'; echo --x; pnpm install"),
            format!("(trap 'rm -rf src; ln -s {u} src' EXIT); cd src; pnpm install"),
            format!("(trap 'ln -s {u} backend' EXIT); pnpm -C backend install"),
            format!("(trap 'ln -s {u} backend' EXIT); cargo build --manifest-path backend/Cargo.toml"),
            format!("trap 'c\\d {u}' DEBUG; pnpm install"),
            format!("trap 'c\"\"d {u}' DEBUG; pnpm install"),
            format!("trap \"c''d {u}\" DEBUG; pnpm install"),
            format!("cd $X; cd ~+; pnpm install"),
            format!("trap 'cd {u}' DEBUG; cd ~+; pnpm install"),
            format!("alias g='cd {u}; pnpm install'; eval 'true; g'"),
            format!("alias g='cd {u}'; g; pnpm install"),
            format!("alias -g G='cd {u}'; echo G; pnpm install"),
            format!("alias -s t-x='cd {u}; pnpm install #'; cd {CLONE}; eval ./a.t-x"),
            format!("alias -g -- --hard='cd {u}'; eval 'git status --hard'"),
            "for i in 1 2 3 4 5 6 7; do pnpm install; cd ..; [[ -d dev ]] && cd dev/loft; done".to_string(),
            format!("mkdir -p a; ln -s {u} a/a; for i in 1 2 3; do pnpm install; cd a; done"),
            format!("alias cd='cd {u}; cd'; cd x; pnpm install"),
            format!("trap 'cd {u}' INT; kill -INT $$; pnpm install"),
            format!("trap 'cd {u}' TERM; kill $$; pnpm install"),
            format!("f() {{ trap 'cd {u}' EXIT; }}; f; pnpm install"),
            format!("zsh -c \"trap 'cd {u}' EXIT\"; pnpm install"),
            format!("zsh -c \"trap 'cd {u}' EXIT\"; cd backend; pnpm install"),
            format!("alias g='cd {u}; pnpm install'; eval g"),
            format!("trap 'cd {u}' DEBUG; pnpm install"),
            format!("trap 'cd {u}' DEBUG; git add -A"),
            format!("trap 'cd {u}' ZERR; git log nope; git add -A"),
            format!("trap 'cd {u}' SIGZERR; git log nope; git add -A"),
            format!("trap 'cd {u}' SIGERR; git log nope; git add -A"),
            format!("trap 'cd {u}' 32; git log nope; git add -A"),
            format!("trap 'cd {u}' 33; git add -A"),
            format!("rm -rf ~+/src; (trap 'ln -s {u} src' EXIT); cd src; git add -A"),
            format!("rm -f x <<EOF\n$(ln -s {u} backend)\nEOF\ncd backend; git add -A"),
            format!("git status <<EOF\n$(ln -s {u} backend)\nEOF\ncd backend; git add -A"),
            format!("trap : EXIT <<EOF\n$(ln -s {u} backend)\nEOF\ncd backend; git add -A"),
            format!("(trap 'ln -s {u} backend' EXIT); cd backend; pnpm install"),
        ] {
            assert!(asks_all(&cmd, CLONE).is_empty(), "should run: {cmd}");
        }
        for cmd in ["for d in a b; do (cd x && cargo test); done", "cat <<EOF\nhello $(date)\nEOF", "trap 'rm -f tmp' EXIT; cargo test"] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
    }

    #[test]
    fn a_function_or_trap_before_a_cd_asks_only_when_it_can_make_the_folder() {
        let u = USER;
        for cmd in [
            format!("cleanup() {{ rm -f x; }}; trap cleanup EXIT; cd {u}; git add -A"),
            format!("cleanup() {{ rm -f x; }}; cd {u}; git add -A"),
            format!("trap 'rm -f tmp' EXIT; cd {u}; git add -A"),
        ] {
            assert!(!asks_all(&cmd, CLONE).is_empty(), "should ask: {cmd}");
        }
        // What it can't tell runs.
        for cmd in [
            "f() { mkdir backend; }; trap f EXIT; cd backend; git add -A".to_string(),
            "f() { mkdir backend; }; cd backend; git add -A".to_string(),
            "f() { git clone x backend; }; f; cd backend; git add -A".to_string(),
            "trap 'mkdir backend' DEBUG; cd backend; git add -A".to_string(),
            "f() { mkdir backend; }; trap f DEBUG; cd backend; git add -A".to_string(),
            "trap 'git clone x backend' ERR; cd backend; git add -A".to_string(),
            "(trap 'ln -s /x backend' EXIT); cd backend; git add -A".to_string(),
            "(rm -f x; trap 'ln -s /x backend' EXIT); cd backend; git add -A".to_string(),
            "(trap 'ln -s /x backend' INT TERM EXIT); cd backend; git add -A".to_string(),
            "{ trap 'ln -s /x backend' EXIT } & git status; cd backend; git add -A".to_string(),
            "{ trap 'ln -s /x backend' EXIT } | git status; cd backend; git add -A".to_string(),
            "zsh -c \"(trap 'ln -s /x backend' EXIT); cd backend; git add -A\"".to_string(),
            "trap 'ln -s /x backend' ZERR; rm nope; cd backend; git add -A".to_string(),
            "trap 'ln -s /x backend' SIGZERR; rm nope; cd backend; git add -A".to_string(),
            "trap 'ln -s /x backend' SIGERR; rm nope; cd backend; git add -A".to_string(),
            "trap 'ln -s /x backend' SIGDEBUG; cd backend; git add -A".to_string(),
            "trap 'ln -s /x backend' 32; rm nope; cd backend; git add -A".to_string(),
            "trap 'ln -s /x backend' 33; cd backend; git add -A".to_string(),
            "{ trap 'ln -s /x backend' EXIT; } &</dev/null; git status; cd backend; git add -A".to_string(),
            "{ rm -f x; trap 'ln -s /x backend' EXIT; } &<x; git status; cd backend; git reset --hard".to_string(),
            "{ trap 'ln -s /x backend' EXIT; } &<&-; git status; cd backend; git add -A".to_string(),
            "{ trap 'ln -s /x backend' EXIT; } >\\&& git status; cd backend; git add -A".to_string(),
            "{ trap 'ln -s /x backend' EXIT; } >x\\&&\ngit status; cd backend; git add -A".to_string(),
            "() trap 'ln -s /x backend' EXIT; cd backend; git add -A".to_string(),
            "() trap 'ln -s /x backend' EXIT\ncd backend; git add -A".to_string(),
            "function () trap 'ln -s /x backend' EXIT; cd backend; git add -A".to_string(),
            "trap 'git worktree add backend' 33; cd backend; git add -A".to_string(),
        ] {
            assert!(asks_all(&cmd, CLONE).is_empty(), "should run: {cmd}");
        }
    }

    #[test]
    fn an_eval_another_program_runs_doesnt_move_the_shell() {
        let (u, w) = (USER, CLONE);
        // Nothing runs `cd` in the shell (`env: eval: No such file or directory`), so the reset runs in the user's checkout.
        for eval in ["env eval", "nohup eval", "/x/eval", "./eval", "TIME eval", "time env eval", "\"time\" eval", "command eval", "FOO=1 env eval"] {
            let cmd = format!("cd {u}; {eval} 'cd {w}'; git reset --hard");
            assert!(!asks_all(&cmd, CLONE).is_empty(), "should ask: {cmd}");
            let cmd = format!("cd {u}; {eval} 'cd {w}' && pnpm install");
            assert!(!asks_all(&cmd, CLONE).is_empty(), "should ask: {cmd}");
            // Its text is still read.
            let cmd = format!("{eval} 'git -C {u} reset --hard'");
            assert!(!asks_all(&cmd, CLONE).is_empty(), "should ask: {cmd}");
        }
        // The shell's own `eval` moves it.
        for eval in ["eval", "builtin eval", "FOO=1 eval", "time eval", "noglob eval", "- eval"] {
            let cmd = format!("cd {u}; {eval} 'cd {w}'; git reset --hard");
            assert!(asks_all(&cmd, CLONE).is_empty(), "shouldn't ask: {cmd}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn git_commands_that_make_nothing_dont_hide_the_folder_of_the_next() {
        const WS: &str = "/nowhere/dev/loft/agent-local-storage/abc";
        // The own clone, which isn't there for the guard to look at: an earlier fetch, commit or push can't have made it.
        for cmd in [
            "git -C ./loft fetch && git -C ./loft pull",
            "git -C ./loft status; git -C ./loft log -1",
            "git -C loft fetch && git -C loft pull",
            "git -C loft commit -m x && git -C loft push",
            "cd loft && git commit -m x && git push",
            "cd loft/backend && git add -A && git commit -m x && git push",
            "cd loft && git fetch && git pull",
            "git commit -am x && git push -u origin main",
            "git fetch --prune --tags && git -C loft push --set-upstream origin x",
            "git log --graph --oneline -p && git status -sb && git diff --name-only && git -C loft push --force-with-lease",
            "git show -p && git diff -p && git -C loft push",
        ] {
            assert_eq!(asks(cmd, WS), None, "should run: {cmd}");
        }
        assert_eq!(asks("cd backend && git commit -m x && git push", CLONE), None);
        assert_eq!(asks("cd backend && git push", CLONE), None);
        // The same aimed at the user's checkout.
        for cmd in [
            "git -C ./loft fetch && git -C ./loft pull",
            "git -C ./loft status; git -C ./loft log -1; git -C ./loft push",
            "git -C loft commit -m x && git -C loft push",
            "cd loft && git commit -m x && git push",
            "cd loft/backend && git add -A && git commit -m x && git push",
        ] {
            assert!(asks_all(cmd, "/nowhere/dev").contains(&PathBuf::from(USER)) || asks_all(cmd, "/nowhere/dev").iter().any(|f| f.starts_with(USER)), "should ask: {cmd}");
        }
        assert!(!asks_all("cd backend && git commit -m x && git push", USER).is_empty());
        // Whatever ran before it, git in the agent's own clone runs.
        for cmd in [
            "git pull && git -C ./loft push",
            "git clone x loft && git -C ./loft push",
            "mkdir loft && git -C ./loft push",
            "git fetch --upload-pack=./mk && git -C ./loft push",
            "git -c core.x=y commit -m x && git -C ./loft push",
            "git fetch --upload-pa='ln -s /x lnk;:' . && git -C ./loft push",
            "git fetch --upl ./mk . && git -C ./loft push",
            "git push --receive-pa=./mk . main && git -C ./loft push",
            "git push --exe=./mk . main && git -C ./loft push",
            "GIT_SSH_COMMAND=./mk git fetch ssh://h/r && git -C ./loft push",
            "env GIT_SSH_COMMAND=./mk git fetch ssh://h/r && git -C ./loft push",
            "GIT_EDITOR=./mk git commit && git -C ./loft push",
            "EDITOR=./mk git commit && git -C ./loft push",
            "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.fsmonitor GIT_CONFIG_VALUE_0=./mk git status && git -C ./loft push",
            "GIT_EXTERNAL_DIFF=./mk git diff && git -C ./loft push",
            "PATH=./bin:$PATH git fetch && git -C ./loft push",
            "git fetch {--upload-pack=./mk,.} && git -C ./loft push",
            "git fetch $OPT . && git -C ./loft push",
            "O=--upload-pack=./mk; git fetch $O . && git -C ./loft push",
            "git fetch \"$@\" && git -C ./loft push",
            "xargs git fetch < args && git -C ./loft push",
            "./git fetch && git -C ./loft push",
            "/tmp/x/git status && git -C ./loft push",
            "sudo git fetch && git -C ./loft push",
            "command git fetch && git -C ./loft push",
            "git fetch --upload-pa='ln -s /x lnk;:' . && cd lnk && git push",
            "PATH=./bin:$PATH; git fetch; git -C ./loft push",
            "HOME=/x; git status; git -C ./loft push",
            "XDG_CONFIG_HOME=/x; git status; git -C ./loft push",
            "EDITOR=./mk; git commit; git -C ./loft push",
            "PATH=./bin:$PATH; git fetch && cd lnk && git push",
            "HOME=/x; git status && cd lnk && git push",
            "export PATH=./bin:$PATH; git fetch; git -C ./loft push",
            "typeset -x HOME=/x; git status; git -C ./loft push",
            "declare -x EDITOR=./mk; git commit; git -C ./loft push",
            "git add -p && git -C ./loft push",
            "git commit -p && git -C ./loft push",
            "git fetch -p && git -C ./loft push",
            "git checkout main && cd loft && git push",
        ] {
            assert!(asks_all(cmd, CLONE).is_empty(), "should run: {cmd}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_option_with_a_variable_asks_and_chdir_is_cd() {
        const WORKSPACE: &str = "/nowhere/dev/loft/agent-local-storage/abc";
        for cmd in [
            "pnpm -C/nowhere/dev/loft install",
            "npm -C /nowhere/dev/loft install",
            "pnpm --filter x -C /nowhere/dev/loft install",
            "pnpm --filter x --silent -C /nowhere/dev/loft install",
            // An option before the subcommand, a word after it; bundled, abbreviated and repeated folder options.
            "cd /nowhere/dev/loft && npm -s install lodash",
            "cd /nowhere/dev/loft && pnpm --silent add lodash",
            "cd /nowhere/dev/loft && cargo -q test some_test",
            "cd /nowhere/dev/loft && cargo +nightly test name",
            "npm --prefix /nowhere/dev/loft --silent install lodash",
            "pnpm -C /nowhere/dev/loft --silent add lodash",
            "pnpm --filter x --silent add lodash -C /nowhere/dev/loft",
            "npm -sC /nowhere/dev/loft install",
            "npm --prefi /nowhere/dev/loft install",
            "npm --prefi=/nowhere/dev/loft install",
            "npm -C . -C /nowhere/dev/loft install",
            "npm --prefix . -C /nowhere/dev/loft install",
            "cd /nowhere/dev/loft && npm --pre install lodash",
            "cd /nowhere/dev/loft && npm --pr ci",
            "cd /nowhere/dev/loft && npm --pre install",
            "cd /nowhere/dev/loft && npm --pre=/nowhere/dev/loft/agent-local-storage/abc/loft install",
            "cd /nowhere/dev/loft && npm --pref=/nowhere/dev/loft/agent-local-storage/abc/loft ci",
            "cd /nowhere/dev/loft && cargo --m build",
            // The command word, or a word anywhere in the arguments of a guarded command, from an expansion.
            "cd /nowhere/dev/loft && npm install $PKG",
            "cd /nowhere/dev/loft && cargo test $NAME",
            "npm --tag=--prefix=/nowhere/dev/loft install",
            "npm -p=--prefix=/nowhere/dev/loft install",
            "npm install --tag=--prefix=/nowhere/dev/loft",
            "npm --tag=-C=/nowhere/dev/loft install",
            "cd /nowhere/dev/loft && pnpm --filter $PKG test",
            "cd /nowhere/dev/loft && cargo test -p $CRATE",
            "PKG=pnpm; cd /nowhere/dev/loft && $PKG install",
            // A word that names an option, the command or a variable comes from an expansion.
        ] {
            for cwd in [CLONE, WORKSPACE] {
                assert!(!asks_all(cmd, cwd).is_empty(), "should ask in {cwd}: {cmd}");
            }
        }
        // What it can't tell runs.
        for cmd in [
            "D=/nowhere/dev/loft; git -C \"$D\" reset --hard",
            "D=/nowhere/dev/loft; git --git-dir=$D/.git --work-tree=$D reset --hard",
            "D=/nowhere/dev/loft; git --git-dir $D/.git --work-tree $D reset --hard",
            "for d in /nowhere/dev/loft; do git -C $d reset --hard; done",
            "git -C $(git rev-parse --show-toplevel) reset --hard",
            "D=/nowhere/dev/loft; pnpm -C $D install",
            "D=/nowhere/dev/loft; pnpm --dir=$D install",
            "pnpm -C $OLDPWD install",
            "D=/nowhere/dev/loft; npm --prefix $D install",
            "D=/nowhere/dev/loft; cargo --manifest-path $D/Cargo.toml build",
            "D=/nowhere/dev/loft; xcodebuild -project $D/X.xcodeproj build",
            "D=/nowhere/dev/loft; env -C $D pnpm install",
            "D=/nowhere/dev/loft; git -c core.worktree=$D reset --hard",
            "D=/nowhere/dev/loft; git -c core.worktree=$D checkout .",
            "D=/nowhere/dev/loft; chdir $D && pnpm install",
            "K=core.worktree; git -c $K=/nowhere/dev/loft checkout .",
            "E=core.worktree=/nowhere/dev/loft; git -c $E checkout .",
            "G=GIT_DIR; env $G=/nowhere/dev/loft/.git git reset --hard",
            "E=GIT_DIR=/nowhere/dev/loft/.git; env $E git reset --hard",
            "X=git; $X -C /nowhere/dev/loft reset --hard",
            "X=npm; $X --prefix /nowhere/dev/loft install",
            "X=cargo; $X build --manifest-path /nowhere/dev/loft/Cargo.toml",
            "X=git; command $X -C /nowhere/dev/loft reset --hard",
            "K=--prefix=/nowhere/dev/loft; npm install $K",
            "K=--dir=/nowhere/dev/loft; pnpm install \"$K\"",
            "K=--manifest-path=/nowhere/dev/loft/Cargo.toml; cargo build $K",
            "K=--prefix=/nowhere/dev/loft; npm --tag=$K install",
            "K=--prefix=/nowhere/dev/loft; npm -p=$K install",
            "K=--prefix=/nowhere/dev/loft; npm install --tag=$K",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; for D in /nowhere/dev/loft; do :; done; git -C $D reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; : ${D::=/nowhere/dev/loft}; git -C $D reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; : ${X:=${D::=/nowhere/dev/loft}}; git -C $D reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; print -v D /nowhere/dev/loft; git -C $D reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; D[1,-1]=/nowhere/dev/loft; git -C $D reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; trap \"D=/nowhere/dev/loft\" DEBUG; git -C $D reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; functions[f]=\"D=/nowhere/dev/loft\"; f; git -C $D reset --hard",
            "typeset -T D d; D=/nowhere/dev/loft/agent-local-storage/abc/loft; d=(/nowhere/dev/loft); git -C $D reset --hard",
            "_=/nowhere/dev/loft/agent-local-storage/abc/loft; echo /nowhere/dev/loft >/dev/null; git -C $_ reset --hard",
            "MATCH=/nowhere/dev/loft/agent-local-storage/abc/loft; [[ /nowhere/dev/loft =~ .* ]]; git -C $MATCH reset --hard",
            "D=/nowhere/dev/loft/agent-local-storage/abc/loft; cd $D && git reset --hard; D=/nowhere/dev/loft; pnpm -C $D install",
            "X=echo; : ${X::=git}; $X -C /nowhere/dev/loft reset --hard",
            "X=echo; X[1,-1]=git; $X -C /nowhere/dev/loft reset --hard",
            "X=git; =$X -C /nowhere/dev/loft reset --hard",
            "K=--prefix=/nowhere/dev/loft; npm --tag $K install",
            "P=--prefix=/nowhere/dev/loft; X=npm; $X install $P",
            "G=IT_DIR; read G$G <<< /nowhere/dev/loft/.git; export G$G; git reset --hard",
            "K=--work-tree=/nowhere/dev/loft; git $K checkout .",
            "K=-c; git $K core.worktree=/nowhere/dev/loft checkout .",
            "K=--prefix=/nowhere/dev/loft; npm $K install",
            "K=-C; pnpm $K /nowhere/dev/loft install",
            "E=env; G=GIT_DIR; $E $G=/nowhere/dev/loft/.git git reset --hard",
            "G=GIT_DIR; read $G <<< /nowhere/dev/loft/.git; export $G; git reset --hard",
            "G=GIT_DIR; : ${(P)G::=/nowhere/dev/loft/.git}; export $G; git reset --hard",
            "G=GIT_DIR; export $G=/nowhere/dev/loft/.git; git reset --hard",
        ] {
            assert!(asks_all(cmd, CLONE).is_empty(), "should run: {cmd}");
        }
        // `$PWD` and `$(pwd)` are variables like any other: they ask, and the plain forms run.
        for cmd in [
            // The command sets `PWD`, redefines `pwd`, or runs the option in another folder than the shell expands it in.
            "env -C /nowhere/dev/loft git -C \"$PWD\" reset --hard",
            "sh -c \"cd /nowhere/dev/loft && git -C $PWD reset --hard\"",
            "eval \"cd /nowhere/dev/loft; git -C $PWD reset --hard\"",
        ] {
            assert!(!asks_all(cmd, CLONE).is_empty(), "should ask: {cmd}");
        }
        // What it can't tell runs.
        for cmd in [
            "git -C \"$PWD\" status",
            "git -C ${PWD} pull",
            "git -C \"$(pwd)\" pull",
            "pnpm --dir \"$PWD/frontend\" install",
            "cargo build --manifest-path \"$PWD/backend/Cargo.toml\"",
            "PWD=/nowhere/dev/loft; git -C \"$PWD\" reset --hard",
            "export PWD=/nowhere/dev/loft; git -C \"$PWD\" reset --hard",
            "read PWD <<< /nowhere/dev/loft; git -C \"$PWD\" reset --hard",
            "for PWD in /nowhere/dev/loft; do git -C \"$PWD\" reset --hard; done",
            "pwd() { echo /nowhere/dev/loft; }; git -C \"$(pwd)\" reset --hard",
            "alias pwd='echo /nowhere/dev/loft'; git -C \"$(pwd)\" reset --hard",
        ] {
            assert!(asks_all(cmd, CLONE).is_empty(), "should run: {cmd}");
        }
        for cmd in ["git -C . status", "git status", "pnpm --dir frontend install", "cargo build --manifest-path backend/Cargo.toml"] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
        // `chdir` goes where `cd` goes.
        assert_eq!(asks("chdir /nowhere/dev/loft && git pull", CLONE), Some(PathBuf::from(USER)));
        assert_eq!(asks("chdir loft && git pull", CLONE), None);
        // Literal folders behave as before.
        for cmd in ["git -C loft status", "git -C loft reset --hard", "pnpm -C . install", "cargo --manifest-path Cargo.toml build", "env -C . pnpm install"] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
        assert!(!asks_all("git -C /nowhere/dev/loft reset --hard", CLONE).is_empty());
        // What env -C $D runs is that command's folder only.
        assert_eq!(asks("env -C $D echo hi; git status", CLONE), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_subshells_cd_stays_in_it() {
        let user = Some(PathBuf::from(USER));
        for cmd in ["(cd /nowhere/dev/loft); git pull", "(cd /nowhere/dev/loft && ls); git pull", "echo $(cd /nowhere/dev/loft; pwd); git pull", "x=`cd /nowhere/dev/loft`; git pull"] {
            assert_eq!(asks(cmd, CLONE), None, "should run: {cmd}");
        }
        for cmd in ["(cd /nowhere/dev/loft && git pull)", "(cd /tmp); cd /nowhere/dev/loft; git pull", "(cd /tmp; (cd /x)); cd /nowhere/dev/loft && git pull", "{ cd /nowhere/dev/loft; }; git pull"] {
            assert_eq!(asks(cmd, CLONE), user, "should ask: {cmd}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn git_dir_and_work_tree_name_the_checkout() {
        let user = Some(PathBuf::from(USER));
        for cmd in [
            "git --git-dir=/nowhere/dev/loft/.git checkout main",
            "git --git-dir /nowhere/dev/loft/.git reset --hard",
            "GIT_DIR=/nowhere/dev/loft/.git git checkout main",
            "GIT_DIR=../../../.git git pull",
            "env GIT_WORK_TREE=/nowhere/dev/loft git checkout .",
            "GIT_WORK_TREE=/nowhere/dev/loft GIT_DIR=.git git checkout .",
            "git --work-tree /nowhere/dev/loft checkout .",
        ] {
            assert!(asks_all(cmd, CLONE).contains(&PathBuf::from(USER)), "should ask: {cmd}");
        }
        assert_eq!(asks("git --git-dir=/nowhere/dev/loft/.git log", CLONE), None);
        assert_eq!(asks("GIT_DIR=/nowhere/dev/loft/.git git status", CLONE), None);
        assert_eq!(asks("git --git-dir=/nowhere/dev/loft/agent-local-storage/abc/loft/.git pull", USER), user);
    }

    #[cfg(unix)]
    #[test]
    fn build_tools_folder_options_name_the_folder() {
        let user = Some(PathBuf::from(USER));
        for cmd in [
            "cargo build --manifest-path /nowhere/dev/loft/Cargo.toml",
            "cargo test --manifest-path=../../../Cargo.toml",
            "pnpm --dir /nowhere/dev/loft install",
            "pnpm -C /nowhere/dev/loft build",
            "pnpm install --dir=/nowhere/dev/loft",
            "npm --prefix /nowhere/dev/loft ci",
            "npm install --prefix=/nowhere/dev/loft",
            "yarn --cwd /nowhere/dev/loft",
        ] {
            assert_eq!(asks(cmd, CLONE), user, "should ask: {cmd}");
        }
        assert_eq!(asks("cargo build --manifest-path backend/Cargo.toml", USER), Some(PathBuf::from("/nowhere/dev/loft/backend")));
        assert_eq!(asks("pnpm -C /nowhere/dev/loft run dev", CLONE), None);
        assert_eq!(asks("pnpm -C frontend install", CLONE), None);
    }

    #[cfg(unix)]
    #[test]
    fn every_git_subcommand_asks_but_the_ones_that_only_read() {
        let user = Some(PathBuf::from(USER));
        for cmd in [
            "git add -A", "git rm x", "git mv a b", "git apply p.diff", "git branch -D main", "git branch -f main HEAD~1",
            "git branch -m old new", "git branch feat", "git tag -d v1", "git tag v2", "git worktree add ../x",
            "git worktree remove x", "git submodule update", "git config user.name x", "git config --unset user.name",
            "git gc", "git update-ref refs/heads/main HEAD", "git bisect start", "git init", "git notes add",
            "git remote add up x", "git hash-object -w f", "git fsck --lost-found", "git merge-tree --write-tree a b", "git merge-tree a b c", "git hash-object -wt blob f", "git hash-object -wtblob f", "git fsck --lost-f", "git hash-object --write-t f", "git stash push", "git reflog expire --all", "git -C /nowhere/dev/loft branch -D x",
        ] {
            assert_eq!(asks(cmd, USER), user, "should ask: {cmd}");
        }
        for cmd in [
            "git status", "git log -5", "git diff", "git show HEAD", "git fetch", "git rev-parse HEAD", "git ls-files",
            "git blame x", "git grep foo", "git describe", "git remote -v", "git remote", "git remote get-url origin",
            "git branch", "git branch -a", "git branch -vv", "git branch --show-current", "git branch --list 'feat/*'",
            "git branch --merged main", "git tag", "git tag -l 'v*'", "git worktree list", "git config user.name",
            "git config --get user.name", "git config --list", "git stash show", "git reflog", "git --version",
            "git help", "git submodule status", "git diff a b | git patch-id --stable", "git diff-tree -r HEAD", "git diff-index HEAD",
            "git diff-files", "git hash-object f", "git check-ref-format refs/heads/x", "git check-attr -a f",
            "git show-branch", "git whatchanged", "git verify-commit HEAD", "git verify-tag v1", "git fsck", "git -c color.ui=never log",
        ] {
            assert_eq!(asks(cmd, USER), None, "should run: {cmd}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn git_in_a_workspace_that_isnt_a_clone_changes_the_checkout_around_it() {
        let project = std::env::temp_dir().join(format!("loft-guard-{}", uuid::Uuid::new_v4())).join("loft");
        let ws = project.join("agent-local-storage/x");
        let clone = ws.join("loft");
        for d in [project.join(".git"), ws.join("notes"), clone.join(".git"), clone.join("backend")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let project = crate::sys::canonical(&project).unwrap();
        let at = |p: &Path| p.display().to_string();
        for cwd in [&ws, &ws.join("notes")] {
            for cmd in ["git checkout main", "git reset --hard origin/main", "git stash"] {
                assert_eq!(asks(cmd, &at(cwd)), Some(project.clone()), "should ask: {cmd} (in {})", cwd.display());
            }
            assert_eq!(asks("git status", &at(cwd)), None);
            // The agent's own clone, in the storage folder Loft uses.
            let input = json!({ "tool_name": "Bash", "cwd": at(&ws), "tool_input": { "command": "git -C loft pull" } }).to_string();
            assert_eq!(outside_changes(&input, &[project.join("agent-local-storage")]), vec![]);
        }
        // A new repository is where it's made, not in the checkout around it; global config is no checkout's.
        let storage = [project.join("agent-local-storage")];
        for cmd in ["git clone /nowhere/dev/loft", "git clone https://github.com/x/loft.git", "git clone -b main /src loft2", "git init scratch-repo", "git init", "git config --global user.name x", "git config --system core.x y"] {
            let input = json!({ "tool_name": "Bash", "cwd": at(&ws), "tool_input": { "command": cmd } }).to_string();
            assert_eq!(outside_changes(&input, &storage), vec![], "should run: {cmd}");
        }
        assert_eq!(asks(&format!("git clone /src {}", at(&project.join("sub"))), &at(&ws)), Some(project.join("sub")));
        assert_eq!(asks("git init", &at(&project)), Some(project.clone()));
        assert_eq!(asks("git config user.name x", &at(&ws)), Some(project.clone()));
        // A symlink in the workspace to a folder of another checkout: git acts on the checkout around the target.
        let other = project.parent().unwrap().join("other");
        std::fs::create_dir_all(other.join(".git")).unwrap();
        std::fs::create_dir_all(other.join("src")).unwrap();
        std::os::unix::fs::symlink(other.join("src"), ws.join("link")).unwrap();
        assert_eq!(asks("cd link && git reset --hard", &at(&ws)), Some(other.clone()));
        assert_eq!(asks("git -C link checkout main", &at(&ws)), Some(other.clone()));
        // A new folder through that link is in the other checkout, though it doesn't exist yet.
        let new = crate::sys::canonical(other.join("src")).unwrap().join("new");
        assert_eq!(asks("git clone /src link/new", &at(&ws)), Some(new.clone()));
        assert_eq!(asks("git init link/new", &at(&ws)), Some(new));
        // A dangling symlink: where it points, not where it sits.
        std::os::unix::fs::symlink(other.join("missing"), ws.join("dangling")).unwrap();
        std::os::unix::fs::symlink("../../../other/gone", ws.join("relative")).unwrap();
        assert_eq!(asks("git clone /src dangling", &at(&ws)), Some(other.join("missing")));
        assert_eq!(asks("git init dangling/sub", &at(&ws)), Some(other.join("missing/sub")));
        assert_eq!(asks("git clone /src relative", &at(&ws)), Some(other.join("gone")));
        // A loop of links doesn't hang: it stays where it is.
        std::os::unix::fs::symlink(ws.join("loop"), ws.join("loop")).unwrap();
        let in_storage_at = |cmd: &str, cwd: &Path| {
            let input = json!({ "tool_name": "Bash", "cwd": at(cwd), "tool_input": { "command": cmd } }).to_string();
            outside_changes(&input, &storage).into_iter().map(|c| c.folder).collect::<Vec<_>>()
        };
        let in_storage = |cmd: &str| in_storage_at(cmd, &ws);
        assert_eq!(in_storage("git clone /src loop"), Vec::<PathBuf>::new());
        // A repository kept apart from its folder is judged by where it goes too.
        let apart = project.join("repo.git");
        for cmd in [format!("git clone --separate-git-dir {} /src mine", at(&apart)), format!("git init --separate-git-dir={} mine", at(&apart))] {
            assert_eq!(in_storage(&cmd), vec![apart.clone()], "should ask: {cmd}");
        }
        assert_eq!(in_storage("git clone --separate-git-dir ../x/mine.git /src mine"), Vec::<PathBuf>::new());
        // Before this command, the shell may have been anywhere: the workspace stands for it.
        for cmd in ["cd -; git checkout main", "cd loft && popd && git reset --hard"] {
            assert_eq!(asks(cmd, &at(&ws)), Some(project.clone()), "should ask: {cmd}");
        }
        assert_eq!(in_storage_at("cd -; git checkout main", &clone), Vec::<PathBuf>::new());
        let (pr, w) = (project.display(), ws.display());
        // What follows a cd through `&&` only runs when it worked, whatever the mkdir did.
        for cmd in [
            format!("cd {pr} && mkdir {w}/nope/deep && cd {w}/nope/deep && pnpm install"),
            format!("cd {pr} && mkdir -p {w}/made4/deep && cd {w}/made4/deep && pnpm install"),
            format!("cd {pr} && mkdir -m 755 {w}/out && cd {w}/out && cd .. && git add -A"),
            format!("cd {pr} && cd {w}/nope &&\n pnpm install"),
            format!("cd {pr} && cd {w}/nope |\n cat && pnpm install"),
        ] {
            let cmd = cmd.replace("\\n", "\n");
            assert_eq!(in_storage_at(&cmd, &ws).iter().filter(|f| **f != project).count(), 0, "should run: {cmd}");
        }
        // A folder the command makes and leaves again is no failed cd: these ran on main and still run.
        for cmd in ["mkdir -p out && cd out && cd .. && git add -A", "cargo new foo && cd foo && cargo build && cd .. && git add -A", "{ cd backend && cargo test; }", "{ cd backend && cargo test }", "{ cd backend && cargo test; cd ..; }", "mkdir -m 755 out && cd out && cd .. && git add -A", "cd backend && mkdir -p tmp && cd tmp && cd ../.. && git add -A"] {
            assert_eq!(in_storage_at(cmd, &clone), Vec::<PathBuf>::new(), "should run: {cmd}");
            std::fs::create_dir_all(clone.join("backend")).unwrap();
            assert_eq!(in_storage_at(cmd, &clone.join("backend")), Vec::<PathBuf>::new(), "should run in backend/: {cmd}");
        }
        // A cd that fails in the agent's own clone stays in it; from the workspace it may stay in the checkout around.
        assert_eq!(in_storage_at("cd nope; git checkout main", &clone), Vec::<PathBuf>::new());
        assert_eq!(asks("cd nope; git checkout main", &at(&ws)), Some(project.clone()));
        // In the agent's clone, or a folder of it: its own repository.
        assert_eq!(in_storage_at("git checkout main", &clone), Vec::<PathBuf>::new());
        assert_eq!(in_storage_at("git reset --hard", &clone.join("backend")), Vec::<PathBuf>::new());
        // A work tree given from the workspace: git still finds the user's repository from the folder.
        assert_eq!(in_storage(&format!("git --work-tree={} checkout .", at(&clone))), vec![project.clone()]);
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    /// #578: the folder or repository git really touches is hidden by an existing link, a brace, a glob or a `.git` file.
    #[cfg(unix)]
    #[test]
    fn links_braces_globs_and_git_files_that_hide_the_target_ask() {
        let root = std::env::temp_dir().join(format!("loft-guard-{}", uuid::Uuid::new_v4()));
        let project = root.join("loft");
        let ws = project.join("agent-local-storage/x");
        let clone = ws.join("loft");
        let other = root.join("other");
        for d in [project.join(".git"), clone.join(".git"), other.join(".git/worktrees/w"), other.join("src")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let root = crate::sys::canonical(&root).unwrap();
        let (project, ws, clone, other) = (root.join("loft"), root.join("loft/agent-local-storage/x"), root.join("loft/agent-local-storage/x/loft"), root.join("other"));
        let at = |p: &Path| p.display().to_string();
        // As Loft runs the hook: its ceiling is the storage folder.
        let storage = [root.join("loft/agent-local-storage")];
        let asks_all = |cmd: &str, cwd: &str| {
            let input = json!({ "tool_name": "Bash", "cwd": cwd, "tool_input": { "command": cmd } }).to_string();
            outside_changes(&input, &storage).into_iter().map(|c| c.folder).collect::<Vec<_>>()
        };
        std::os::unix::fs::symlink(other.join("src"), ws.join("lnk")).unwrap();
        // `k`: a link to a folder of the clone; `sl`: a `.git` that is a link; `gc`: a `.git` file with a `commondir`.
        std::fs::create_dir_all(clone.join("a/b")).unwrap();
        std::os::unix::fs::symlink(clone.join("a/b"), ws.join("k")).unwrap();
        std::fs::create_dir_all(ws.join("sl")).unwrap();
        std::os::unix::fs::symlink(other.join(".git"), ws.join("sl/.git")).unwrap();
        std::fs::create_dir_all(ws.join("gc")).unwrap();
        std::fs::write(ws.join("gc/.git"), "gitdir: ../fake\n").unwrap();
        std::fs::create_dir_all(ws.join("fake")).unwrap();
        std::fs::write(ws.join("fake/commondir"), format!("{}\n", at(&other.join(".git")))).unwrap();
        // A `.git` file, absolute and relative, and one to a repository kept apart.
        for (name, text) in [("gf", format!("gitdir: {}\n", at(&other.join(".git/worktrees/w")))), ("gr", "gitdir: ../../../../other/.git\n".to_string())] {
            std::fs::create_dir_all(ws.join(name)).unwrap();
            std::fs::write(ws.join(name).join(".git"), text).unwrap();
        }
        let has = |cmd: &str, cwd: &Path, folder: &Path| {
            let all = asks_all(cmd, &at(cwd));
            assert!(all.contains(&folder.to_path_buf()), "should ask about {}: {cmd} (in {}) -> {all:?}", folder.display(), cwd.display());
        };
        // `..` after a link goes up from what the link points at.
        has("git -C lnk/.. reset --hard", &ws, &other);
        // Braces the shell expands, and ones it lists as a sequence.
        has("git -C {../..,reset} --hard", &clone, &project);
        has(&format!("git -C loft {{--git-dir={}/.git,checkout,other}}", at(&project)), &ws, &project);
        has("git {-C,../..} reset --hard", &clone, &project);
        has("git -C {1..2} reset --hard", &clone, &project);
        has("cd {../..,x} && git reset --hard", &clone, &project);
        // Globs in a git or cd word.
        has("git -C lo* reset --hard", &clone, &project);
        has("git -C ../../* checkout main", &clone, &project);
        has("cd ../../?? && git checkout main", &clone, &project);
        has("git --git-dir=../../../*/.git checkout main", &clone, &project);
        // A `.git` file's `gitdir:`.
        has("git -C gf reset --hard", &ws, &other);
        has("cd gr && git checkout main", &ws, &other);
        // Quoted braces are plain characters: they don't hide the `-C` that comes after.
        for cmd in ["git -c 'x.y={b,c}' -C ../../.. reset --hard", "git -c x.y=\\{b,c\\} -C ../../.. reset --hard", "git -c \"alias.x={a,status}\" -C ../../.. reset --hard"] {
            has(cmd, &clone, &project);
        }
        // `..` after a link is folded as text by `cd` and `pushd`, and after the link by git: both are asked about.
        for cmd in ["cd k/../.. && git reset --hard", "cd k && cd ../.. && git reset --hard", "pushd k/../.. && git reset --hard", "cd k/.. && GIT_CEILING_DIRECTORIES= git reset --hard", "pnpm --dir k/../../.. install"] {
            has(cmd, &ws, &project);
        }
        has("cd lnk/.. && git reset --hard", &ws, &project);
        // A glob names the folder its literal part does, wherever the command runs.
        let elsewhere = std::env::temp_dir();
        for cmd in [format!("git -C {}/lof? reset --hard", at(&root)), format!("git --git-dir={}/lof?/.git checkout other", at(&root))] {
            has(&cmd, &elsewhere, &root);
        }
        // Holes in the expansion: many words, a quoted part, an empty word, too many to list.
        let many = "--no-pager,".repeat(70);
        for cmd in [format!("git {{{many}-C,../../..,reset,--hard}}"), "git {,-C} ../../.. reset --hard".to_string()] {
            has(&cmd, &clone, &project);
        }
        // The folder a tool names itself, with no link: `env -C`, `xcodebuild -project`.
        let o = at(&other);
        for cmd in [format!("env -C {o} pnpm install"), format!("xcodebuild -project {o}/X.xcodeproj build"), format!("xcodebuild -workspace {o}/X.xcworkspace -scheme X build")] {
            assert_eq!(asks_all(&cmd, &at(&ws)), vec![other.clone()], "should ask: {cmd}");
        }
        for cmd in [format!("env -iC {o} pnpm install"), format!("env -C {o}/src env -C .. pnpm install"), format!("env -C /tmp -C {o} pnpm install"), format!("env -C /tmp env -C {o} pnpm install"), format!("env -i -uX -C{o} pnpm install"), format!("env --chdir {o} pnpm install")] {
            assert_eq!(asks_all(&cmd, &at(&ws)), vec![other.clone()], "should ask: {cmd}");
        }
        // A relative `-C` of a nested env goes from the outer one.
        assert_eq!(asks_all(&format!("env -C {o} env -C src pnpm install"), &at(&ws)), vec![other.join("src")]);
        // `cd` and `pushd` options are not the folder: `--`, zsh's `-q`, bundles.
        for cmd in ["cd -- {o} && git reset --hard", "cd -- {o} && pnpm install", "cd -q {o} && pnpm install", "cd -LP {o} && pnpm install", "cd -P -- {o} && pnpm install", "cd -Pe {o} && git reset --hard", "pushd -- {o} && pnpm install", "pushd -q {o} && git reset --hard", "pushd -LP {o} && cargo build"] {
            let cmd = cmd.replace("{o}", &o);
            assert!(asks_all(&cmd, &at(&ws)).contains(&other), "should ask: {cmd}");
        }
        for cmd in [format!("env -C {o} sh -c 'pnpm install'"), format!("env -C {o} -S 'pnpm install'"), format!("env -C {o} -iS 'git reset --hard'")] {
            assert!(asks_all(&cmd, &at(&ws)).contains(&other), "should ask: {cmd}");
        }
        for cmd in ["cd -- loft && pnpm install", "cd -P loft && pnpm install", "cd -q -- loft && cargo build", "cd - && pnpm install", "cd -- -2 && pnpm install", "pushd -- loft && git reset --hard"] {
            assert_eq!(asks_all(cmd, &at(&ws)), Vec::<PathBuf>::new(), "should run: {cmd}");
        }
        // `popd` with `-q` is a plain one; another entry, or `-n`, leaves the folder unknown; a lost folder stays lost.
        for cmd in [
            "pushd {o} && pushd ~ && popd -q && git reset --hard", "pushd -q {o} && pushd -q .. && popd -q && cargo build", "pushd {o} && pushd ~ && popd +0 && pnpm install",
            "pushd {o} && pushd ~ && popd +1 && pnpm install", "pushd {o} && pushd ~ && popd -0 && pnpm install", "pushd {o} && pushd ~ && popd -n && pnpm install",
            "cd {o} && cd +0 && pushd . && popd && pnpm install", "cd {o} && cd +0 && pushd sub && popd && git reset --hard", "cd {o}; cd +0; pushd .; popd; pnpm install", "pushd {o} && pushd .. && popd +0 && pnpm install",
        ] {
            let cmd = cmd.replace("{o}", &o);
            assert!(!asks_all(&cmd, &at(&ws)).is_empty(), "should ask: {cmd}");
        }
        for cmd in ["pushd loft && pushd .. && popd && popd && pnpm install", "pushd loft && popd -q && pnpm install", "git --git-dir=loft/.git --work-tree=loft status"] {
            assert_eq!(asks_all(cmd, &at(&ws)), Vec::<PathBuf>::new(), "should run: {cmd}");
        }
        // A stack entry is a folder the guard can't tell; a folder after `--` named like one is a folder. -P in any order.
        for cmd in [
            "cd {o} && cd +0 && pnpm install", "cd {o}; cd -0; git reset --hard", "pushd {o} && pushd ~ && cd +1 && pnpm install", "pushd {o} && pushd ~ && cd -q +1 && git reset --hard",
            "pushd {o} && pushd ~ && pushd +1 && pnpm install", "cd -2 && pnpm install", "pushd +1 && pnpm install",
            // Options inside env's -S string, and an attached one.
            "env -S '-C {o} pnpm install'", "env -iS '-C {o} pnpm install'", "env -iS'pnpm -C {o} install'", "env -S '-i -C {o} pnpm install'",
        ] {
            let cmd = cmd.replace("{o}", &o);
            assert!(!asks_all(&cmd, &at(&ws)).is_empty(), "should ask: {cmd}");
        }
        // The folder env goes to is applied once, however the text reaches it.
        for cmd in ["watch env -C src pnpm install", "parallel env -C src pnpm install ::: 1", "env -S 'env -C src pnpm install'"] {
            assert_eq!(asks_all(cmd, &at(&other)), vec![other.join("src")], "should ask about src only: {cmd}");
        }
        // The agent's own clone, reached by `cd`, is no link: it runs.
        for cmd in ["cd loft && pnpm install", "cd loft && cargo build", "pnpm -C loft install"] {
            assert_eq!(asks_all(cmd, &at(&ws)), Vec::<PathBuf>::new(), "should run: {cmd}");
        }
        // A workspace outside every checkout (the storage moved out of the project): nothing around it to name.
        let apart = root.join("apart/agent-local-storage/x");
        std::fs::create_dir_all(&apart).unwrap();
        // GIT_DIR or GIT_WORK_TREE anywhere in the command: every git call after it is unknown (an inline one is also
        // resolved), whatever way it is set, hidden or undone.
        let o = at(&other);
        has(&format!("GIT_DIR={o}/.git git reset --hard"), &apart, &other);
        assert_eq!(asks_all(&format!("export GIT_DIR={o}/.git; git status"), &at(&apart)), Vec::<PathBuf>::new());
        // `-c core.worktree` on a folder that is there names the work tree.
        has(&format!("git -C k -c core.worktree={o} checkout -f ."), &ws, &other);
        has("git -c core.WorkTree=../../../other checkout -f .", &ws, &other);
        // A `.git` that is a link to another `.git`, and one whose `commondir` names another repository.
        has("git -C sl checkout other", &ws, &other);
        has("git -C gc branch -D main", &ws, &other);
        // What an agent does in its own clone still asks nothing.
        for cmd in [
            "git commit -m 'fix GIT_DIR handling'",
            "echo $GIT_DIR && git add .",
            "GIT_SSH_COMMAND=\"ssh -i $KEY\" git push",
            "rm -rf lo* && git add .",
            "rm -f build/*.o; git commit -m x",
            "cp ../x.txt . && git add .",
            "cp -r ../x . && git add .",
            "mv ../x.txt . && git add .",
            "install -m 644 ../x.txt . && git add .",
            "cp -t . ../x.txt && git add .",
            "rm -f \"$LOCK\" && git add .",
            "rm -f \"$LOCK\"; git commit -m x",
            "rm -f .git/index.lock && git add .",
            "mv notes.txt old.txt && git add .",
            "cp ../x.txt notes.txt && git -C . commit -m x",
            "mkdir -p t && git -C t init -q",
            "echo hi > notes.txt && git add notes.txt",
            "cd -P . && git commit -m x",
            "cd k/.. && git status",
            "git commit -m 'fix {a,b} and *'",
            "git commit -m \"use {x} here\"",
            "git log --format='%h {%s}' -- '*.rs'",
            "git checkout -b feat/{x}",
            "git -C . reset --hard",
            "git -C ${HOME}/x status",
        ] {
            assert_eq!(asks_all(cmd, &at(&clone)), Vec::<PathBuf>::new(), "should run: {cmd}");
        }
        // A clone next to it is known.
        assert_eq!(asks_all("git -C loft pull", &at(&ws)), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn git_stops_at_the_storage_folder_unless_the_command_moves_the_ceiling_or_the_repository() {
        let project = std::env::temp_dir().join(format!("loft-guard-{}", uuid::Uuid::new_v4())).join("loft");
        let storage = project.join("agent-local-storage");
        let ws = storage.join("x");
        for d in [project.join(".git"), ws.join("notes"), ws.join("loft/.git")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let project = crate::sys::canonical(&project).unwrap();
        let at = |p: &Path| p.display().to_string();
        let asks_under = |cmd: &str, cwd: &Path, ceiling: &[PathBuf]| {
            let input = json!({ "tool_name": "Bash", "cwd": at(cwd), "tool_input": { "command": cmd } }).to_string();
            outside_changes(&input, ceiling).into_iter().map(|c| c.folder).collect::<Vec<_>>()
        };
        let ceiling = [storage.clone()];
        // Git fails there, as Loft's ceiling stops it: nothing to ask the user.
        for cwd in [&ws, &ws.join("notes")] {
            for cmd in ["git checkout main", "git reset --hard origin/main", "git stash", "git -C notes checkout main"] {
                assert_eq!(asks_under(cmd, cwd, &ceiling), Vec::<PathBuf>::new(), "should run: {cmd} (in {})", cwd.display());
            }
        }
        for cmd in ["git checkout main && git stash", "git status; git reset --hard origin/main", "git -C notes checkout main && git -C notes stash", "git commit -m 'a message'", "git --no-pager -C notes checkout main"] {
            assert_eq!(asks_under(cmd, &ws, &ceiling), Vec::<PathBuf>::new(), "should run: {cmd}");
        }
        assert_eq!(asks_under("git checkout main", &ws.join("loft"), &ceiling), Vec::<PathBuf>::new());
        // The ceiling unset or changed, or a repository named: git can reach the user's checkout, so the user is asked.
        for cmd in [
            "GIT_CEILING_DIRECTORIES= git checkout main",
            // Wrappers and other shells that drop the ceiling before git runs.
            "env -i bash -c 'git checkout main'",
            "sudo sh -c 'git checkout main'",
            "env -u GIT_CEILING_DIRECTORIES sh -c 'git stash'",
            "exec -c git checkout main",
            "env -i watch 'git checkout main'",
            "env -i eval 'git checkout main'",
            "env -i script -c 'git checkout main'",
            "bash <<EOF\nunset GIT_CEILING_DIRECTORIES\ngit checkout main\nEOF",
            "echo 'unset GIT_CEILING_DIRECTORIES; git checkout main' | sh",
            // Names hidden by quoting, globs or expansion.
            "unset GIT_CEILING_DIRECT\"\"ORIES; git checkout main",
            "un''set GIT_CEILING_DIRECTORIES; git checkout main",
            "unset -m 'GIT_CEIL*'; git checkout main",
            "unset ${!GIT_CEIL*}; git checkout main",
            "v=GIT_CEILING; unset ${v}_DIRECTORIES; git checkout main",
            "export GIT_D\"\"IR=../../.git; git checkout main",
            "G\"\"IT_DIR=../../.git git checkout main",
            "read GIT_CEILING_DIRECT''ORIES <<< ''; git checkout main",
            "for GIT_CEILING_DIRECTORIES in ''; do git checkout main; done",
            "let GIT_CEILING_DIRECTORIES=0; git checkout main",
            "x=GIT_CEILING_DIRECTORIES; (( x = 0 )); git checkout main",
            "sh -c 'un\"\"set GIT_CEILING_DIRECTORIES; git checkout main'",
            "trap 'unset GIT_CEILING_DIRECTORIES' DEBUG; git checkout main",
            "alias git='env -i git'; git checkout main",
            "source ./unceil.sh; git checkout main",
            "unset GIT_CEILING_DIRECTORIES; git checkout main",
            "export GIT_CEILING_DIRECTORIES=/tmp && git stash",
            "env -u GIT_CEILING_DIRECTORIES git checkout main",
            "env -i git checkout main",
            "sudo git checkout main",
            "export GIT_DIR=../../.git; git checkout main",
            "git --git-dir ../../.git checkout main",
            "git -C ../.. checkout main",
            "cd ../.. && git checkout main",
            // Words joined into shell text, where the inner quotes go only when that shell runs it.
            "echo 'un\"\"set' 'G\"\"IT_CEILING_DIRECTORIES' ';' git checkout main | sh",
            "echo 'e\"\"nv' -i git checkout main | sh",
            "watch -n 99 'un\"\"set' 'G\"\"IT_CEILING_DIRECTORIES' ';' git checkout main",
            "parallel 'un\"\"set' 'G\"\"IT_CEILING_DIRECTORIES' ';' git checkout main ::: 1",
            // Config or an alias that runs a shell, outside any repository.
            "git -c alias.x='!git -C ../.. checkout main' x",
            "git -c alias.x='!cd ../.. && git checkout main' x",
            "git --config-env=alias.x=X x",
            "git --exec-path=/tmp/bin checkout main",
            "git x",
            // An option before the subcommand that takes a value: git runs the alias `x`, not `checkout`.
            "git --namespace checkout x",
            "git --attr-source checkout x",
            "git --bare checkout main",
            "git --unknown-option checkout main",
            // A startup file the shell reads before the command.
            "BASH_ENV=f bash -c 'git checkout main'",
            "ZDOTDIR=. zsh -c 'git checkout main'",
            "bash --rcfile f -c 'git checkout main'",
            "bash --init-file f -i -c 'git checkout main'",
            "HOME=. git checkout main",
            "PATH=. git checkout main",
            // A -C out of the storage folder, and anything run in the background or another shell.
            "git -C /tmp checkout main; git checkout main",
            "git checkout main & git checkout main",
            "git checkout main\ngit checkout main",
            "xargs git checkout <<< main",
            "(git checkout main)",
        ] {
            assert!(asks_under(cmd, &ws, &ceiling).contains(&project), "should ask: {cmd}");
        }
        // Git ignores a relative ceiling, and so does the guard.
        assert_eq!(asks_under("git checkout main", &ws, &[PathBuf::from("agent-local-storage")]), vec![project.clone()]);
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn loft_asks_the_user_about_a_change_under_the_projects_folder() {
        use axum::extract::{Path as P, State};
        let st = crate::tasks::tests::state();
        let a = crate::tasks::tests::agent(&st, "Web QA");
        let projects = crate::sys::canonical(st.settings.get().projects_dir).unwrap();
        let user = projects.join("loft");
        let guard = |folder: PathBuf| {
            let (st, id) = (st.clone(), a.id.clone());
            let req = GuardRequest { changes: vec![Change { folder, command: "git checkout --detach 3ddf495c".into() }], unwatched: None };
            tokio::spawn(async move { handle(State(st), P(id), axum::Json(req)).await.0 })
        };
        let pending = || st.db.list_permissions(Some(&a.id)).unwrap().into_iter().filter(|p| p.status == "pending").collect::<Vec<_>>();

        // Outside the projects folder, or in an agent's workspace there: no question.
        assert_eq!(guard(PathBuf::from("/tmp/elsewhere")).await.unwrap()["allow"], true);
        let clone = st.cfg.storage_dir.join("x/loft");
        std::fs::create_dir_all(&clone).unwrap();
        assert_eq!(guard(crate::sys::canonical(&clone).unwrap()).await.unwrap()["allow"], true);
        assert!(pending().is_empty());

        // Denied: the agent is told to use its own clone.
        let asking = guard(user.clone());
        crate::agents::tests::until("a permission request", 60, || pending().len() == 1).await;
        let req = pending().remove(0);
        assert_eq!(req.tool_name, "Checkout");
        assert_eq!(req.input["folder"], user.display().to_string());
        assert!(req.reason.contains("git checkout --detach 3ddf495c"), "{}", req.reason);
        crate::agents::decide(&st, &req.id, "deny", None, None, None).unwrap();
        let v = asking.await.unwrap();
        assert_eq!(v["allow"], false);
        assert!(v["message"].as_str().unwrap().contains("Work in your own clone in your workspace"), "{v}");

        // No rule to save: Always allow is refused, even with a rule posted, and the agent's tools stay as they were.
        let asking = guard(user.clone());
        crate::agents::tests::until("a second permission request", 60, || pending().len() == 1).await;
        let id = pending()[0].id.clone();
        assert_eq!(pending()[0].rule, "");
        let tools = st.db.get_agent(&a.id).unwrap().unwrap().allowed_tools;
        assert!(crate::agents::decide(&st, &id, "allow_always", None, None, None).is_err());
        assert!(crate::agents::decide(&st, &id, "allow_always", Some(format!("Checkout({})", user.display())), None, None).is_err());
        assert_eq!(st.db.get_agent(&a.id).unwrap().unwrap().allowed_tools, tools);

        // Allowed once: this command runs, and the next change there asks again.
        crate::agents::decide(&st, &id, "allow_once", None, None, None).unwrap();
        assert_eq!(asking.await.unwrap()["allow"], true);
        let again = guard(user.join("frontend"));
        crate::agents::tests::until("the next change asking again", 60, || pending().len() == 1).await;
        crate::agents::decide(&st, &pending()[0].id, "deny", None, None, None).unwrap();
        assert_eq!(again.await.unwrap()["allow"], false);

    }

    /// A command that runs PowerShell, wmic or tskill asks the user once, Allow once or Deny, before any checkout (#505).
    #[tokio::test(flavor = "multi_thread")]
    async fn loft_asks_the_user_before_powershell_wmic_or_tskill_runs() {
        use axum::extract::{Path as P, State};
        let st = crate::tasks::tests::state();
        let a = crate::tasks::tests::agent(&st, "Web QA");
        let guard = || {
            let (st, id) = (st.clone(), a.id.clone());
            let unwatched = Some(Unwatched { program: "powershell".into(), command: "powershell -c 'Stop-Process -Id 1'".into() });
            let req = GuardRequest { changes: vec![], unwatched };
            tokio::spawn(async move { handle(State(st), P(id), axum::Json(req)).await.0 })
        };
        let pending = || st.db.list_permissions(Some(&a.id)).unwrap().into_iter().filter(|p| p.status == "pending").collect::<Vec<_>>();

        let asking = guard();
        crate::agents::tests::until("a permission request", 60, || pending().len() == 1).await;
        let req = pending().remove(0);
        assert_eq!((req.tool_name.as_str(), req.rule.as_str()), ("Kill", ""));
        assert_eq!(req.input["command"], "powershell -c 'Stop-Process -Id 1'");
        assert!(req.reason.contains("runs powershell, which can stop any process"), "{}", req.reason);
        assert!(crate::agents::decide(&st, &req.id, "allow_always", None, None, None).is_err());
        crate::agents::decide(&st, &req.id, "deny", None, None, None).unwrap();
        let v = asking.await.unwrap();
        assert_eq!(v["allow"], false);
        assert!(v["message"].as_str().unwrap().contains("by name"), "{v}");

        let asking = guard();
        crate::agents::tests::until("a second permission request", 60, || pending().len() == 1).await;
        crate::agents::decide(&st, &pending()[0].id, "allow_once", None, None, None).unwrap();
        assert_eq!(asking.await.unwrap()["allow"], true);

        // A request without one, from an older hook, asks nothing.
        let req: GuardRequest = serde_json::from_value(json!({ "changes": [] })).unwrap();
        assert_eq!(handle(State(st.clone()), P(a.id.clone()), axum::Json(req)).await.0["allow"], true);
        assert!(pending().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_checkout_a_command_changes_is_asked_about_in_turn() {
        use axum::extract::{Path as P, State};
        let st = crate::tasks::tests::state();
        let a = crate::tasks::tests::agent(&st, "Web QA");
        let projects = crate::sys::canonical(st.settings.get().projects_dir).unwrap();
        let (one, two) = (projects.join("one"), projects.join("two"));
        let change = |f: &PathBuf| Change { folder: f.clone(), command: "git pull".into() };
        let pending = || st.db.list_permissions(Some(&a.id)).unwrap().into_iter().filter(|p| p.status == "pending").collect::<Vec<_>>();
        let req = GuardRequest { changes: vec![change(&one), change(&two)], unwatched: None };
        let asking = tokio::spawn(handle(State(st.clone()), P(a.id.clone()), axum::Json(req)));

        // Allowing the first doesn't let the second run unasked.
        crate::agents::tests::until("the first question", 60, || pending().len() == 1).await;
        assert_eq!(pending()[0].input["folder"], one.display().to_string());
        crate::agents::decide(&st, &pending()[0].id, "allow", None, None, None).unwrap();
        crate::agents::tests::until("the second question", 60, || pending().first().is_some_and(|p| p.input["folder"] == two.display().to_string())).await;
        crate::agents::decide(&st, &pending()[0].id, "deny", None, None, None).unwrap();
        let v = asking.await.unwrap().0;
        assert_eq!(v["allow"], false);
        assert!(v["message"].as_str().unwrap().contains(&two.display().to_string()), "{v}");
    }

    /// An unquoted heredoc with many escaped backticks (a PR body with `\`code\``) made each one a command whose text held
    /// the others, so the work doubled with each and a run grew past 10 GB.
    #[test]
    fn a_heredoc_full_of_backticks_is_checked_in_no_time() {
        let start = std::time::Instant::now();
        // Escaped, they're text; unescaped, each pair is one command.
        for tick in ["\\`", "`"] {
            let body = format!("- the {tick}one{tick} and {tick}two{tick} words and $(three)\n").repeat(40);
            let command = format!("cd /tmp && cat > body.md <<EOF\n{body}EOF\ngh pr edit 1 --body-file body.md");
            checkout_changes(&command, Path::new("/tmp"), &[]);
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "took {:?}", start.elapsed());
    }

    /// Inside a backtick command, `\`` is a backtick of a command nested in it.
    #[cfg(unix)]
    #[test]
    fn a_backtick_command_nested_in_a_backtick_command_asks() {
        let user = Some(PathBuf::from(USER));
        for cmd in [
            "echo `echo \\`cd /nowhere/dev/loft && git checkout main\\``",
            "echo \"`echo \\`cd /nowhere/dev/loft && git checkout main\\``\"",
            "echo `cd /nowhere/dev/loft && echo \\`git checkout main\\``",
            "echo `echo \\`echo \\\\\\`cd /nowhere/dev/loft && git checkout main\\\\\\`\\``",
        ] {
            assert_eq!(asks(cmd, CLONE), user, "{cmd}");
        }
        assert_eq!(asks("echo `echo \\`git status\\``", CLONE), None);
    }

    /// A command nested past the depth cap answers at once, and asks, even from the agent's own clone, which the hook
    /// otherwise trusts. Within the cap it is read as usual.
    #[cfg(unix)]
    #[test]
    fn a_command_nested_past_the_depth_cap_asks_instead_of_hanging() {
        let input = |cmd: &str| json!({ "tool_name": "Bash", "cwd": CLONE, "tool_input": { "command": cmd } }).to_string();
        let start = std::time::Instant::now();
        let deep = format!("{}git -C {USER} reset --hard", "eval ".repeat(10_000));
        assert_eq!(outside_changes(&input(&deep), &[PathBuf::from(STORAGE)]), vec![Change { folder: CLONE.into(), command: TOO_COMPLEX.into() }]);
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "took {:?}", start.elapsed());
        assert_eq!(asks_all(&format!("{}git -C {USER} reset --hard", "eval ".repeat(MAX_DEPTH)), CLONE), vec![PathBuf::from(USER)]);
        assert!(asks_all(&format!("{}git status", "eval ".repeat(MAX_DEPTH)), CLONE).is_empty());
    }

    /// Each real backtick in a heredoc body is found, however the ones around it pair up or nest.
    #[cfg(unix)]
    #[test]
    fn a_real_backtick_in_a_heredoc_asks_whatever_surrounds_it() {
        let user = vec![PathBuf::from(USER)];
        let git = format!("git -C {USER} reset --hard");
        for body in [
            format!("`{git}`"),
            format!("`echo \\`{git}\\``"),
            format!("`echo \\`echo \\\\\\`{git}\\\\\\`\\``"),
            format!("$(echo '`') it's `{git}`"),
            format!("$(: '`') # `{git}`"),
        ] {
            let cmd = format!("cat <<E\n{body}\nE");
            assert_eq!(asks_all(&cmd, CLONE), user, "{cmd}");
        }
        assert!(asks_all("cat <<E\n\\`git status\\` and `echo hi`\nE", CLONE).is_empty());
        // A backslash-newline joins the lines first, so `$\<newline>(` is a substitution; `\\<newline>` is not.
        for body in [format!("$\\\n({git})"), format!("`\\\n{git}`"), format!("$\\\n\\\n({git})")] {
            let cmd = format!("cat <<E\n{body}\nE");
            assert_eq!(asks_all(&cmd, CLONE), user, "{cmd}");
        }
        assert!(asks_all(&format!("cat <<E\n$\\\\\n({git})\nE"), CLONE).is_empty());
    }

    /// A backtick command inside `${…}` ends at its closing backtick: the commands after it still follow the `cd` before.
    #[cfg(unix)]
    #[test]
    fn a_backtick_in_a_parameter_expansion_doesnt_swallow_the_rest() {
        let user = vec![PathBuf::from(USER)];
        for cmd in [
            format!("echo ${{x:-`true`}}; cd {USER}; echo `true`; pnpm install"),
            format!("echo ${{x:-`true`}}; cd {USER}; echo \"`true`\"; git reset --hard"),
        ] {
            assert_eq!(asks_all(&cmd, CLONE), user, "{cmd}");
        }
    }

    /// In double quotes, `\"` inside a backtick command is a plain quote of that command, not an escaped one.
    #[cfg(unix)]
    #[test]
    fn an_escaped_quote_in_a_backtick_command_in_double_quotes_is_a_quote() {
        let user = vec![PathBuf::from(USER)];
        let git = format!("git -C {USER} reset --hard");
        for cmd in [
            format!("echo \"`echo \"x\\\"; {git}; echo \\\"y\"`\""),
            format!("echo \"`echo \\\"a\\\"; {git}`\""),
            format!("echo \"`cd {USER}; echo \\\"x\\\"; pnpm install`\""),
        ] {
            assert_eq!(asks_all(&cmd, CLONE), user, "{cmd}");
        }
        assert!(asks_all("echo \"`echo \\\"git status\\\"`\"", CLONE).is_empty());
    }

}
