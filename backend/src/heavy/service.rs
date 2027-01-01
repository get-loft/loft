//! What a helper needs of its system: the background service the script (helpers/install.sh) made, and a way to keep the
//! computer awake. On a Mac that is launchd and `caffeinate`, on Linux the user's systemd and `systemd-inhibit`.

use std::path::{Path, PathBuf};
use std::process::Stdio;

pub use os::{Awake, SHELL, files, last, stop};

/// What the script makes in the user's home.
pub const FOLDER: &str = ".local/share/loft-helper";

pub fn home(at: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(at)
}

/// Whether the script's service is there.
pub fn installed() -> bool {
    home(os::SERVICE).exists()
}

/// Whether `program <args>` works.
fn works(program: &str, args: &[&str]) -> bool {
    crate::sys::command(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;

    pub const SERVICE: &str = "Library/LaunchAgents/dev.loft.helper.plist";
    const LOG: &str = "Library/Logs/loft-helper.log";
    const LABEL: &str = "dev.loft.helper";

    /// The user's shell when nothing says which.
    pub const SHELL: &str = "/bin/zsh";

    /// The service's files outside its folder.
    pub fn files() -> Vec<PathBuf> {
        vec![home(SERVICE), home(LOG)]
    }

    fn launchctl(what: &str) -> bool {
        // SAFETY: no arguments.
        works("launchctl", &[what, &format!("gui/{}/{LABEL}", unsafe { libc::getuid() })])
    }

    /// Ends the service and waits until it is gone.
    pub fn stop() {
        launchctl("bootout");
        for _ in 0..40 {
            if !launchctl("print") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }

    /// Ends the service from within, once its files are deleted: the last thing it does.
    pub fn last(_lingers: bool) {
        launchctl("bootout");
    }

    /// Keeps the Mac awake, also on battery, until dropped or until this helper ends. Its screen may sleep.
    pub struct Awake(Option<std::process::Child>);

    impl Awake {
        pub fn new() -> Awake {
            let pid = std::process::id().to_string();
            Awake(crate::sys::command("/usr/bin/caffeinate").args(["-i", "-s", "-w", &pid]).stdin(Stdio::null()).spawn().ok())
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            if let Some(c) = &mut self.0 {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod os {
    use super::*;

    pub const SERVICE: &str = ".config/systemd/user/loft-helper.service";
    /// What has systemd start it.
    const WANTED: &str = ".config/systemd/user/default.target.wants/loft-helper.service";
    const UNIT: &str = "loft-helper.service";

    /// The user's shell when nothing says which.
    pub const SHELL: &str = "/bin/bash";

    /// The service's files outside its folder.
    pub fn files() -> Vec<PathBuf> {
        vec![home(WANTED), home(SERVICE)]
    }

    /// Ends the service and waits until it is gone.
    pub fn stop() {
        works("systemctl", &["--user", "stop", UNIT]);
    }

    /// Ends the service from within, once its files are deleted: the last thing it does. With `lingers`, the script had the
    /// user's services run while they aren't logged in, and that ends too.
    pub fn last(lingers: bool) {
        if lingers {
            works("loginctl", &["disable-linger"]);
        }
        works("systemctl", &["--user", "daemon-reload"]);
        works("systemctl", &["--user", "stop", UNIT]);
    }

    /// Keeps the computer awake until dropped or until this helper ends, where its system lets the user do that: many let only
    /// one at its screen hold off sleep, and any user count as not idle, so each is asked for on its own. `cat` ends, and the hold
    /// with it, once nothing can write to it any more.
    pub struct Awake(Vec<std::process::Child>);

    impl Awake {
        pub fn new() -> Awake {
            let hold = |what: &str| {
                let mut c = crate::sys::command("systemd-inhibit");
                c.args([&format!("--what={what}"), "--who=Loft", "--why=A heavy job runs", "--mode=block", "cat"]);
                c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
            };
            Awake(["sleep", "idle"].into_iter().filter_map(hold).collect())
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            for c in &mut self.0 {
                drop(c.stdin.take());
                let _ = c.wait();
            }
        }
    }
}

/// Whether the script had the user's services run while they aren't logged in, as it notes in `folder`: Linux only.
pub fn lingers(folder: &Path) -> bool {
    folder.join("linger").exists()
}
