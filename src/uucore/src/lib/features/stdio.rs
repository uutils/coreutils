// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore fcntl GETFD pfds revents POLLRDBAND POLLERR

//! Standard stream state at startup and pipe checks.

// Detect closed stdin/stdout before Rust reopens them as /dev/null (see issue #2873)
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
static STDIN_WAS_CLOSED: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
static STDERR_WAS_CLOSED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
static STARTUP_STATE_WAS_CAPTURED: AtomicBool = AtomicBool::new(false);

/// Captures stdio and SIGPIPE state at process initialization, before `main()` runs.
///
/// # Safety
/// Called from `.init_array` before `main()`. Only reads stdio/SIGPIPE state and reopens closed stdio.
#[cfg(unix)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "C" fn capture_startup_state() {
    use nix::libc;

    // No spinlock because we're single-threaded at this point
    if STARTUP_STATE_WAS_CAPTURED.swap(true, Ordering::Relaxed) {
        return;
    }

    // Capture stdio state
    let is_closed = |i: libc::c_int| unsafe { libc::fcntl(i, libc::F_GETFD) == -1 };
    let stdin_was_closed = is_closed(libc::STDIN_FILENO);
    STDIN_WAS_CLOSED.store(stdin_was_closed, Ordering::Relaxed);
    let stdout_was_closed = is_closed(libc::STDOUT_FILENO);
    let stderr_was_closed = is_closed(libc::STDERR_FILENO);
    STDERR_WAS_CLOSED.store(stderr_was_closed, Ordering::Relaxed);
    // open read-only stdout and stderr, and write-only stdin. Then `rustix::io` reports `EBADF`.
    // TODO(MSRV>=1.102): remove all of STD*_WAS_CLOSED <https://github.com/rust-lang/rust/pull/166117>
    let dev_null = c"/dev/null".as_ptr();
    // SAFETY: `dev_null` is a valid NUL-terminated path.
    if (stdin_was_closed && unsafe { libc::open(dev_null, libc::O_WRONLY) } != libc::STDIN_FILENO)
        || (stdout_was_closed
            && unsafe { libc::open(dev_null, libc::O_RDONLY) } != libc::STDOUT_FILENO)
        || (stderr_was_closed
            && unsafe { libc::open(dev_null, libc::O_RDONLY) } != libc::STDERR_FILENO)
    {
        // `std` crashes when `/dev` is not mounted and stdio was closed.
        // SAFETY: no preconditions.
        unsafe { libc::abort() }
    }

    super::signals::capture_sigpipe_state();
}

/// Initializes startup state capture. Call once at crate root level.
#[macro_export]
#[cfg(unix)]
macro_rules! init_startup_state_capture {
    () => {
        #[cfg(not(target_vendor = "apple"))]
        #[used]
        #[unsafe(link_section = ".init_array")]
        static CAPTURE_STARTUP_STATE: unsafe extern "C" fn() = $crate::stdio::capture_startup_state;

        #[cfg(target_vendor = "apple")]
        #[used]
        #[unsafe(link_section = "__DATA,__mod_init_func")]
        static CAPTURE_STARTUP_STATE: unsafe extern "C" fn() = $crate::stdio::capture_startup_state;
    };
}

#[macro_export]
#[cfg(not(unix))]
macro_rules! init_startup_state_capture {
    () => {};
}

#[cfg(unix)]
pub fn stdin_was_closed() -> bool {
    STDIN_WAS_CLOSED.load(Ordering::Relaxed)
}

#[cfg(not(unix))]
pub const fn stdin_was_closed() -> bool {
    false
}

#[cfg(unix)]
pub fn stderr_was_closed() -> bool {
    STDERR_WAS_CLOSED.load(Ordering::Relaxed)
}

#[cfg(not(unix))]
pub const fn stderr_was_closed() -> bool {
    false
}

#[cfg(target_os = "linux")]
pub fn ensure_stdout_not_broken() -> std::io::Result<bool> {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use nix::sys::stat::{SFlag, fstat};
    use std::io::stdout;
    use std::os::fd::AsFd;

    let out = stdout();

    // First, check that stdout is a fifo and return true if it's not the case
    let stat = fstat(&out)?;
    if !SFlag::from_bits_truncate(stat.st_mode).contains(SFlag::S_IFIFO) {
        return Ok(true);
    }

    // POLLRDBAND is the flag used by GNU tee.
    let mut pfds = [PollFd::new(out.as_fd(), PollFlags::POLLRDBAND)];

    // Then, ensure that the pipe is not broken.
    // Use ZERO timeout to return immediately - we just want to check the current state.
    let res = poll(&mut pfds, PollTimeout::ZERO)?;

    if res > 0 {
        // poll returned with events ready - check if POLLERR is set (pipe broken)
        let error = pfds.iter().any(|pfd| {
            if let Some(revents) = pfd.revents() {
                revents.contains(PollFlags::POLLERR)
            } else {
                true
            }
        });
        return Ok(!error);
    }

    // res == 0 means no events ready (timeout reached immediately with ZERO timeout).
    // This means the pipe is healthy (not broken).
    // res < 0 would be an error, but nix returns Err in that case.
    Ok(true)
}
