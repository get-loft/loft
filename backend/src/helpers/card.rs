//! Whether this computer's graphics card can draw, which heavy jobs with `--gpu` need: tested by using it. A program like
//! `nvidia-smi` says nothing about it, as a driver may have only its computing parts, and llvmpipe, which draws with the
//! processor, counts as no.
//!
//! On a Mac, Metal gives its card or none: it never draws with the processor. Elsewhere it is Vulkan, in a program of its own:
//! the helper for Linux has all its libraries inside (scripts/build-linux-helper.sh), so it can't load a driver, and a
//! driver that crashes takes nothing along. Python 3 is that program, as Ubuntu and most others have it. Without it, the
//! answer is no.

/// `yes` or `no` in place of the test: for tests.
const VAR: &str = "LOFT_GPU";

/// How long the test may take.
#[cfg(all(unix, not(target_os = "macos")))]
const ANSWERS: std::time::Duration = std::time::Duration::from_secs(30);

pub fn draws() -> bool {
    match std::env::var(VAR).as_deref() {
        Ok("yes") => true,
        Ok("no") => false,
        _ => test(),
    }
}

#[cfg(target_os = "macos")]
fn test() -> bool {
    #[link(name = "Metal", kind = "framework")]
    unsafe extern "C" {
        fn MTLCreateSystemDefaultDevice() -> *mut std::ffi::c_void;
    }
    // Without it, Metal gives a program with no window no card.
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {}
    // SAFETY: it takes nothing, and what it gives is only looked at.
    unsafe { !MTLCreateSystemDefaultDevice().is_null() }
}

/// What it found goes to this program's log.
#[cfg(all(unix, not(target_os = "macos")))]
fn test() -> bool {
    use std::os::unix::process::CommandExt;
    let mut c = crate::sys::command("python3");
    // Alone: nothing of the user's Python is loaded.
    c.args(["-I", "-c", include_str!("card.py")]).stdin(std::process::Stdio::null()).process_group(0);
    let mut c = match c.spawn() {
        Ok(c) => c,
        Err(e) => {
            println!("the graphics card can't be tested: python3: {e}");
            return false;
        }
    };
    let since = std::time::Instant::now();
    while since.elapsed() < ANSWERS {
        if let Ok(Some(status)) = c.try_wait() {
            return status.success();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("the graphics card didn't answer");
    let _ = c.kill();
    false
}

#[cfg(not(unix))]
fn test() -> bool {
    false
}
