// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore TOCTOU NOFOLLOW CLOEXEC ELOOP RDONLY WRONLY WUSR RUSR

//! Path-based primitives for security-sensitive file copies.
//!
//! These wrap `open(2)` with the security defaults that copy-style
//! utilities (`cp`, `mv`) need to avoid TOCTOU races and permission-leak
//! windows:
//!
//! * [`open_source`] adds `O_NOFOLLOW` when requested, so a path swap
//!   between an `lstat` check and the open cannot redirect the read
//!   through an attacker-supplied symlink (issue #10017).
//! * [`create_dest_restrictive`] creates the destination with mode
//!   `0o600` instead of the umask-derived 0o644, so another user in a
//!   shared directory cannot open the file before the caller narrows the
//!   final permissions via `set_permissions` (issue #10011). The same
//!   `nofollow` flag refuses to truncate through a symlink that may have
//!   been swapped in at the destination path.

use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{Mode, OFlags, open};

/// Mode the destination file is created with, before the caller applies
/// the final permissions via `set_permissions`. `0o600` ensures no other
/// user can open the file during the copy — see issue #10011.
pub const DEST_INITIAL_MODE: u32 = 0o600;

const SOURCE_FLAGS: OFlags = OFlags::RDONLY.union(OFlags::CLOEXEC);
const DEST_FLAGS: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::TRUNC)
    .union(OFlags::CLOEXEC);

/// Open `path` for reading, optionally with `O_NOFOLLOW`.
///
/// Pass `nofollow = true` whenever the caller has already verified via
/// `lstat`/`symlink_metadata` that the source is not a symlink, or when
/// the user has explicitly requested no-dereference behavior (e.g. cp's
/// `-P`). With `O_NOFOLLOW` set, an attacker who swaps the path to a
/// symlink between the metadata check and this open gets `ELOOP`
/// instead of redirecting the read.
pub fn open_source<P: AsRef<Path>>(path: P, nofollow: bool) -> io::Result<File> {
    let mut flags = SOURCE_FLAGS;
    if nofollow {
        flags |= OFlags::NOFOLLOW;
    }
    let fd: OwnedFd = open(path.as_ref(), flags, Mode::empty())?;
    Ok(File::from(fd))
}

/// Create `path` with the restrictive [`DEST_INITIAL_MODE`].
///
/// On a pre-existing file `O_TRUNC` empties the contents but the existing
/// inode's mode is preserved; the restrictive mode only applies to a
/// freshly created inode. Callers that need to widen the destination to
/// the source's permissions should do so via `set_permissions` *after*
/// the content copy completes.
///
/// With `nofollow = true`, an existing symlink at `path` causes `ELOOP`
/// rather than truncating the symlink's target. Pass `true` whenever the
/// caller has not just unlinked `path` itself: without it, an attacker
/// who plants `path` as a symlink between the caller's check and this
/// open can redirect the truncate (and the subsequent write) to any file
/// the caller has permission to write.
pub fn create_dest_restrictive<P: AsRef<Path>>(path: P, nofollow: bool) -> io::Result<File> {
    let mut flags = DEST_FLAGS;
    if nofollow {
        flags |= OFlags::NOFOLLOW;
    }
    let fd: OwnedFd = open(path.as_ref(), flags, Mode::RUSR.union(Mode::WUSR))?;
    Ok(File::from(fd))
}

/// The permission bits to give a copy of a file whose mode is `src_mode`.
///
/// If the chown of the copy did not take, it belongs to whoever ran the
/// copy, and keeping setuid/setgid would hand them a binary running as
/// themselves that used to run as someone else. Those bits are dropped, and
/// so is the sticky bit, like GNU does.
pub fn preserved_mode(src_mode: u32, ownership_preserved: bool) -> u32 {
    let mode = src_mode & 0o7777;
    if ownership_preserved {
        mode
    } else {
        mode & 0o777
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, symlink};
    use tempfile::tempdir;

    #[test]
    fn preserved_mode_drops_special_bits_only_without_ownership() {
        assert_eq!(preserved_mode(0o10_7755, true), 0o7755);
        assert_eq!(preserved_mode(0o10_7755, false), 0o755);
    }

    #[test]
    fn open_source_follows_when_not_nofollow() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        File::create(&target).unwrap().write_all(b"ok").unwrap();
        symlink(&target, &link).unwrap();

        let mut f = open_source(&link, false).unwrap();
        let mut buf = String::new();
        f.read_to_string(&mut buf).unwrap();
        assert_eq!(buf, "ok");
    }

    #[test]
    #[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
    fn open_source_rejects_symlink_with_nofollow() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        File::create(&target).unwrap();
        symlink(&target, &link).unwrap();

        let err = open_source(&link, true).unwrap_err();
        assert_eq!(
            err.raw_os_error(),
            Some(rustix::io::Errno::LOOP.raw_os_error())
        );
    }

    #[test]
    fn open_source_nofollow_accepts_regular_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("regular");
        File::create(&path).unwrap();
        open_source(&path, true).unwrap();
    }

    #[test]
    fn open_source_accepts_regular_file_without_nofollow() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("regular");
        File::create(&path).unwrap().write_all(b"data").unwrap();
        let mut f = open_source(&path, false).unwrap();
        let mut buf = String::new();
        f.read_to_string(&mut buf).unwrap();
        assert_eq!(buf, "data");
    }

    #[test]
    fn create_dest_uses_restrictive_initial_mode() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("new");
        let f = create_dest_restrictive(&path, false).unwrap();
        let mode = f.metadata().unwrap().mode() & 0o777;
        assert_eq!(mode, DEST_INITIAL_MODE);
    }

    #[test]
    fn create_dest_truncates_but_preserves_existing_mode() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("existing");
        {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o644)
                .open(&path)
                .unwrap();
            f.write_all(b"old contents").unwrap();
        }
        // Re-open via the helper — mode of the existing inode stays 0o644,
        // only the contents are truncated.
        create_dest_restrictive(&path, false).unwrap();
        let mode = std::fs::metadata(&path).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o644);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    }

    #[test]
    #[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
    fn create_dest_rejects_symlink_with_nofollow() {
        // Without nofollow on the dest, an attacker swapping `dst` to a
        // symlink between check and open would silently truncate the
        // symlink's target. With nofollow=true the open returns ELOOP and
        // the would-be victim file is left untouched.
        let dir = tempdir().unwrap();
        let victim = dir.path().join("victim");
        let dst = dir.path().join("dst");
        std::fs::write(&victim, b"do not truncate me").unwrap();
        symlink(&victim, &dst).unwrap();

        let err = create_dest_restrictive(&dst, true).unwrap_err();
        assert_eq!(
            err.raw_os_error(),
            Some(rustix::io::Errno::LOOP.raw_os_error())
        );
        assert_eq!(std::fs::read(&victim).unwrap(), b"do not truncate me");
    }
}
