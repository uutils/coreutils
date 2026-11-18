// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore CLOEXEC RDONLY TOCTOU closedir dirp fdopendir fstatat openat REMOVEDIR unlinkat smallfile
// spell-checker:ignore RAII dirfd fchownat fchown FchmodatFlags fchmodat fchmod mkdirat CREAT WRONLY ELOOP ENOTDIR EXCL EEXIST
// spell-checker:ignore atimensec mtimensec ctimensec opath chmods fakeroot fakechroot EOVERFLOW chowned chmoded
// spell-checker:ignore LARGEFILE getdents atim mtim ctim statat FDCWD

// Safe directory traversal using openat() and related syscalls
// This module provides TOCTOU-safe filesystem operations for recursive traversal
//
// Available on Unix

#[cfg(test)]
use std::os::unix::ffi::OsStringExt;

use std::ffi::{CStr, CString, OsStr, OsString};
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::io::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::{fs, io};

#[cfg(not(any(target_os = "linux", target_os = "android")))]
use nix::dir::Dir;
use nix::fcntl::{OFlag, openat};
use nix::libc;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
use nix::sys::stat::fstatat;
use nix::sys::stat::{FchmodatFlags, Mode, fchmodat, mkdirat};
use nix::unistd::{Gid, Uid, UnlinkatFlags, fchownat, unlinkat};
use os_display::Quotable;
#[cfg(any(target_os = "linux", target_os = "android"))]
use rustix::fs::{RawDir, fstat, statat};

use crate::translate;

/// Enum to specify symlink following behavior.
///
/// This replaces boolean `follow_symlinks` parameters for better readability
/// at call sites. Instead of `open(path, true)`, use `open(path, SymlinkBehavior::Follow)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SymlinkBehavior {
    /// Follow symlinks (resolve to their target)
    #[default]
    Follow,
    /// Do not follow symlinks (operate on the symlink itself)
    NoFollow,
}

impl SymlinkBehavior {
    /// Returns `true` if symlinks should be followed
    #[inline]
    pub fn should_follow(self) -> bool {
        matches!(self, Self::Follow)
    }
}

impl From<bool> for SymlinkBehavior {
    fn from(follow: bool) -> Self {
        if follow { Self::Follow } else { Self::NoFollow }
    }
}

// Custom error types for better error reporting
#[derive(Debug, thiserror::Error)]
pub enum SafeTraversalError {
    #[error("{}", translate!("safe-traversal-error-path-contains-null"))]
    PathContainsNull,

    #[error("{}", translate!("safe-traversal-error-open-failed", "path" => path.quote(), "source" => source))]
    OpenFailed {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{}", translate!("safe-traversal-error-stat-failed", "path" => path.quote(), "source" => source))]
    StatFailed {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{}", translate!("safe-traversal-error-read-dir-failed", "path" => path.quote(), "source" => source))]
    ReadDirFailed {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("{}", translate!("safe-traversal-error-unlink-failed", "path" => path.quote(), "source" => source))]
    UnlinkFailed {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl From<SafeTraversalError> for io::Error {
    fn from(err: SafeTraversalError) -> Self {
        match err {
            SafeTraversalError::PathContainsNull => Self::new(
                io::ErrorKind::InvalidInput,
                translate!("safe-traversal-error-path-contains-null"),
            ),
            SafeTraversalError::OpenFailed { source, .. }
            | SafeTraversalError::StatFailed { source, .. }
            | SafeTraversalError::ReadDirFailed { source, .. }
            | SafeTraversalError::UnlinkFailed { source, .. } => source,
        }
    }
}

/// Use rustix's `Stat` on Linux and Android, whose inode and size fields
/// are 64 bits wide on every architecture, including the 32-bit targets
/// where the plain libc entry points overflow them. Use nix's `FileStat`
/// elsewhere.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub type FileStat = rustix::fs::Stat;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub use nix::sys::stat::FileStat;

// RawDir refills this buffer as needed; 8 KiB follows rustix's examples.
#[cfg(any(target_os = "linux", target_os = "android"))]
const READ_DIR_BUF_SIZE: usize = 8192;

// Helper function to read directory entries using rustix.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn read_dir_entries(fd: impl AsFd) -> io::Result<Vec<OsString>> {
    let mut buffer = [MaybeUninit::<u8>::uninit(); READ_DIR_BUF_SIZE];
    let mut dir = RawDir::new(fd.as_fd(), &mut buffer);
    let mut entries = Vec::new();

    let result = loop {
        match dir.next() {
            Some(Ok(entry)) => {
                let name = OsStr::from_bytes(entry.file_name().to_bytes());
                if name != "." && name != ".." {
                    entries.push(name.to_os_string());
                }
            }
            Some(Err(e)) => break Err(e),
            None => break Ok(()),
        }
    };

    // Rewind directory position.
    let rewind = rustix::fs::seek(fd, rustix::fs::SeekFrom::Start(0));
    result?;
    rewind?;
    Ok(entries)
}

// Helper function to read directory entries using nix.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn read_dir_entries(fd: impl AsFd) -> io::Result<Vec<OsString>> {
    let mut entries = Vec::new();

    // Duplicate the fd for Dir (it takes ownership)
    let dup_fd =
        nix::unistd::dup(fd.as_fd()).map_err(|e| io::Error::from_raw_os_error(e as i32))?;
    let mut dir = Dir::from_fd(dup_fd).map_err(|e| io::Error::from_raw_os_error(e as i32))?;
    for entry_result in dir.iter() {
        let entry = entry_result.map_err(|e| io::Error::from_raw_os_error(e as i32))?;
        let name = entry.file_name();
        let name_os = OsStr::from_bytes(name.to_bytes());
        if name_os != "." && name_os != ".." {
            entries.push(name_os.to_os_string());
        }
    }

    Ok(entries)
}

fn fstatat_fd(
    fd: impl AsFd,
    name: &CStr,
    symlink_behavior: SymlinkBehavior,
) -> io::Result<FileStat> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let flags = if symlink_behavior.should_follow() {
            rustix::fs::AtFlags::empty()
        } else {
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW
        };
        statat(fd, name, flags).map_err(Into::into)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let flags = if symlink_behavior.should_follow() {
            nix::fcntl::AtFlags::empty()
        } else {
            nix::fcntl::AtFlags::AT_SYMLINK_NOFOLLOW
        };
        fstatat(fd, name, flags).map_err(|e| io::Error::from_raw_os_error(e as i32))
    }
}

fn fstat_fd(fd: impl AsFd) -> io::Result<FileStat> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        fstat(fd).map_err(Into::into)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        nix::sys::stat::fstat(fd).map_err(|e| io::Error::from_raw_os_error(e as i32))
    }
}

/// A directory file descriptor that enables safe traversal
pub struct DirFd {
    fd: OwnedFd,
}

/// `O_LARGEFILE`, or nothing where the platform has no such flag.
///
/// The libc `open`/`openat` bindings do not add it the way glibc's large-file
/// entry points do, so on 32-bit Linux the kernel rejects anything whose
/// metadata overflows the 32-bit ranges with `EOVERFLOW`. The flag is 0 on
/// 64-bit, so adding it unconditionally costs nothing there.
#[cfg(any(target_os = "linux", target_os = "android"))]
const LARGEFILE: OFlag = OFlag::O_LARGEFILE;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const LARGEFILE: OFlag = OFlag::empty();

/// Flag that opens a directory as an anchor for `*at` calls without read access.
///
/// `mkdirat` and `openat` need write and execute on the anchor directory, but
/// opening it `O_RDONLY` also demands read, which fails on write-only
/// directories where GNU succeeds. `O_PATH` (Linux) and `O_SEARCH` (POSIX
/// 2008) both yield a descriptor that anchors `*at` calls without reading.
/// Such a descriptor cannot list directory entries.
#[cfg(has_o_path)]
const SEARCH_ONLY: Option<OFlag> = Some(OFlag::O_PATH);
#[cfg(has_o_search)]
const SEARCH_ONLY: Option<OFlag> = Some(OFlag::O_SEARCH);
/// Neither flag exists here (OpenBSD, for example), so creating an entry
/// inside a write-only directory fails with `EACCES` instead of succeeding the
/// way `mkdir` does.
#[cfg(not(any(has_o_path, has_o_search)))]
const SEARCH_ONLY: Option<OFlag> = None;

/// How many directory descriptors a recursive walk keeps open; directories
/// further up get theirs back through [`DirFd::reopen_parent`].
pub const OPEN_DIR_FDS: usize = 16;

/// View a Unix byte buffer as a [`Path`].
fn path_of(buf: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(buf))
}

/// Append a path component onto a shared byte buffer in place.
fn path_push(buf: &mut Vec<u8>, name: &OsStr) {
    if !buf.is_empty() && buf.last() != Some(&b'/') {
        buf.push(b'/');
    }
    buf.extend_from_slice(name.as_bytes());
}

struct DirFrame {
    dir_fd: Option<DirFd>,
    path_len: usize,
    dir_info: Option<FileInfo>,
    entries: std::vec::IntoIter<OsString>,
}

/// Event yielded by [`DirWalker::next_step`].
pub enum WalkStep<'a> {
    /// Visit an entry `(parent_fd, entry_name, entry_path, depth)`.
    Entry(&'a DirFd, OsString, &'a Path, usize),
    /// Finished a subdirectory `(dir_path, depth)`.
    Leave(&'a Path, usize),
    /// Failed to read or reopen a directory `(dir_path, error)`.
    Error(&'a Path, io::Error),
}

/// Bounded-descriptor iterative walker over a directory hierarchy.
pub struct DirWalker {
    path_buf: Vec<u8>,
    stack: Vec<DirFrame>,
    ancestors: std::collections::HashSet<FileInfo>,
    aborted: bool,
    pending_err: Option<(usize, io::Error)>,
}

impl DirWalker {
    /// Start walking `root` from an already-open `dir_fd`.
    pub fn new(dir_fd: DirFd, root: &Path) -> Self {
        let path_buf = root.as_os_str().as_bytes().to_vec();
        let mut ancestors = std::collections::HashSet::new();
        let dir_info = dir_fd.metadata().ok().map(|m| m.file_info());
        if let Some(info) = dir_info {
            ancestors.insert(info);
        }
        let mut pending_err = None;
        let entries = dir_fd.read_dir().unwrap_or_else(|err| {
            pending_err = Some((path_buf.len(), err));
            Vec::new()
        });
        Self {
            stack: vec![DirFrame {
                dir_fd: Some(dir_fd),
                path_len: path_buf.len(),
                dir_info,
                entries: entries.into_iter(),
            }],
            path_buf,
            ancestors,
            aborted: false,
            pending_err,
        }
    }

    /// Push a newly opened directory frame while keeping physical directory fds bounded to
    /// `OPEN_DIR_FDS` (except for frames whose `..` is not their walk parent, e.g. symlink hops).
    /// Returns `false` if `dir_fd` is already an active ancestor (cycle).
    pub fn push_dir(&mut self, dir_fd: DirFd) -> bool {
        let dir_info = dir_fd.metadata().ok().map(|m| m.file_info());
        if dir_info.is_some_and(|info| !self.ancestors.insert(info)) {
            return false;
        }
        let entries = dir_fd.read_dir().unwrap_or_else(|err| {
            self.pending_err = Some((self.path_buf.len(), err));
            Vec::new()
        });
        if let Some(closable) = self.stack.len().checked_sub(OPEN_DIR_FDS)
            && self.stack[closable].dir_fd.is_some()
            && let Some(parent_info) = self.stack[closable].dir_info
            && self.stack[closable + 1].dir_fd.as_ref().is_some_and(|fd| {
                fd.metadata_at(OsStr::new(".."), SymlinkBehavior::NoFollow)
                    .is_ok_and(|m| m.file_info() == parent_info)
            })
        {
            self.stack[closable].dir_fd = None;
        }
        self.stack.push(DirFrame {
            dir_fd: Some(dir_fd),
            path_len: self.path_buf.len(),
            dir_info,
            entries: entries.into_iter(),
        });
        true
    }

    /// Return the next traversal event (`Entry`, post-order `Leave`, or `Error`).
    pub fn next_step(&mut self) -> Option<WalkStep<'_>> {
        if let Some((len, err)) = self.pending_err.take() {
            return Some(WalkStep::Error(path_of(&self.path_buf[..len]), err));
        }

        if self.stack.len() > 1
            && self
                .stack
                .last()
                .is_some_and(|top| self.aborted || top.entries.as_slice().is_empty())
        {
            let popped = self.stack.pop()?;
            if let Some(info) = popped.dir_info {
                self.ancestors.remove(&info);
            }
            self.path_buf.truncate(popped.path_len);
            let leave_depth = self.stack.len();
            let parent = self.stack.last_mut()?;
            if !self.aborted
                && parent.dir_fd.is_none()
                && let (Some(child_fd), Some(info)) = (popped.dir_fd, parent.dir_info)
            {
                match child_fd.reopen_parent(&info) {
                    Ok(fd) => parent.dir_fd = Some(fd),
                    Err(err) => {
                        self.pending_err = Some((parent.path_len, err));
                        self.aborted = true;
                    }
                }
            }
            return Some(WalkStep::Leave(path_of(&self.path_buf), leave_depth));
        }

        if self.aborted {
            return None;
        }
        let depth = self.stack.len();
        let top = self.stack.last_mut()?;
        let entry_name = top.entries.next()?;
        self.path_buf.truncate(top.path_len);
        path_push(&mut self.path_buf, &entry_name);
        Some(WalkStep::Entry(
            top.dir_fd.as_ref()?,
            entry_name,
            path_of(&self.path_buf),
            depth,
        ))
    }

    /// Stop reading the current directory and backtrack on the next iteration.
    pub fn leave_dir(&mut self) {
        if let Some(top) = self.stack.last_mut() {
            top.entries = Vec::new().into_iter();
        }
    }
}

impl DirFd {
    /// Open a directory and return a file descriptor
    ///
    /// # Arguments
    /// * `path` - The path to the directory to open
    /// * `symlink_behavior` - Whether to follow symlinks when opening
    pub fn open(path: &Path, symlink_behavior: SymlinkBehavior) -> io::Result<Self> {
        let mut flags = OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC | LARGEFILE;
        if !symlink_behavior.should_follow() {
            flags |= OFlag::O_NOFOLLOW;
        }
        let fd = nix::fcntl::open(path, flags, Mode::empty()).map_err(|e| {
            SafeTraversalError::OpenFailed {
                path: path.into(),
                source: io::Error::from_raw_os_error(e as i32),
            }
        })?;
        Ok(Self { fd })
    }

    /// Open a directory to anchor `*at` calls, following symlinks.
    ///
    /// Falls back to a search-only descriptor when the directory denies read
    /// access, so that creating entries in a write-only directory works the
    /// way it does with `mkdir`. The returned descriptor is only guaranteed to
    /// support `*at` calls; it may not be able to list directory entries.
    pub fn open_anchor(path: &Path) -> io::Result<Self> {
        match Self::open(path, SymlinkBehavior::Follow) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                Self::open_search_only(path, e)
            }
            result => result,
        }
    }

    /// Retry a readable open of `path` that failed with `denied` using a
    /// search-only descriptor.
    ///
    /// If this open fails as well, its own error is returned. The readable
    /// open only adds a read-permission check, so a different error here
    /// (`ENOENT`, `ELOOP`, `ENOTDIR`) means `path` changed between the two
    /// calls and describes what is there now. Platforms without a search-only
    /// flag return `denied` unchanged.
    fn open_search_only(path: &Path, denied: io::Error) -> io::Result<Self> {
        let Some(search_only) = SEARCH_ONLY else {
            return Err(denied);
        };

        let flags = search_only | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC | LARGEFILE;
        let fd = nix::fcntl::open(path, flags, Mode::empty()).map_err(|e| {
            SafeTraversalError::OpenFailed {
                path: path.into(),
                source: io::Error::from_raw_os_error(e as i32),
            }
        })?;
        Ok(Self { fd })
    }

    /// Open a subdirectory relative to this directory
    ///
    /// # Arguments
    /// * `name` - The name of the subdirectory to open
    /// * `symlink_behavior` - Whether to follow symlinks when opening
    pub fn open_subdir(&self, name: &OsStr, symlink_behavior: SymlinkBehavior) -> io::Result<Self> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;
        let mut flags = OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC | LARGEFILE;
        if !symlink_behavior.should_follow() {
            flags |= OFlag::O_NOFOLLOW;
        }
        let fd = openat(&self.fd, name_cstr.as_c_str(), flags, Mode::empty()).map_err(|e| {
            SafeTraversalError::OpenFailed {
                path: name.into(),
                source: io::Error::from_raw_os_error(e as i32),
            }
        })?;
        Ok(Self { fd })
    }

    /// Reopen this directory's parent through "..", checking it is still the
    /// directory `parent` identifies and not one swapped in since.
    pub fn reopen_parent(&self, parent: &FileInfo) -> io::Result<Self> {
        let fd = self.open_subdir(OsStr::new(".."), SymlinkBehavior::NoFollow)?;
        if fd.metadata()?.file_info() == *parent {
            Ok(fd)
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    /// Hold the file `name` relative to this directory, see [`PinnedFile`]
    #[cfg(target_os = "linux")]
    pub fn pin_at(
        &self,
        name: &OsStr,
        symlink_behavior: SymlinkBehavior,
    ) -> io::Result<PinnedFile> {
        PinnedFile::open_at(&self.fd, name, symlink_behavior)
    }

    /// Get raw stat data for a file relative to this directory
    pub fn stat_at(&self, name: &OsStr, symlink_behavior: SymlinkBehavior) -> io::Result<FileStat> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;

        let stat = fstatat_fd(&self.fd, name_cstr.as_c_str(), symlink_behavior).map_err(|e| {
            SafeTraversalError::StatFailed {
                path: name.into(),
                source: e,
            }
        })?;

        Ok(stat)
    }

    /// Get metadata for a file relative to this directory
    pub fn metadata_at(
        &self,
        name: &OsStr,
        symlink_behavior: SymlinkBehavior,
    ) -> io::Result<Metadata> {
        self.stat_at(name, symlink_behavior)
            .map(Metadata::from_stat)
    }

    /// Get metadata for this directory
    pub fn metadata(&self) -> io::Result<Metadata> {
        self.fstat().map(Metadata::from_stat)
    }

    /// Get raw stat data for this directory
    pub fn fstat(&self) -> io::Result<FileStat> {
        let stat = fstat_fd(&self.fd).map_err(|e| SafeTraversalError::StatFailed {
            path: translate!("safe-traversal-current-directory").into(),
            source: e,
        })?;
        Ok(stat)
    }

    /// Read directory entries
    pub fn read_dir(&self) -> io::Result<Vec<OsString>> {
        read_dir_entries(&self.fd).map_err(|e| {
            SafeTraversalError::ReadDirFailed {
                path: translate!("safe-traversal-directory").into(),
                source: e,
            }
            .into()
        })
    }

    /// Remove a file or empty directory relative to this directory
    pub fn unlink_at(&self, name: &OsStr, is_dir: bool) -> io::Result<()> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;
        let flags = if is_dir {
            UnlinkatFlags::RemoveDir
        } else {
            UnlinkatFlags::NoRemoveDir
        };

        unlinkat(&self.fd, name_cstr.as_c_str(), flags).map_err(|e| {
            SafeTraversalError::UnlinkFailed {
                path: name.into(),
                source: io::Error::from_raw_os_error(e as i32),
            }
        })?;

        Ok(())
    }

    /// Change ownership of a file relative to this directory
    /// Use uid/gid of None to keep the current value
    pub fn chown_at(
        &self,
        name: &OsStr,
        uid: Option<u32>,
        gid: Option<u32>,
        symlink_behavior: SymlinkBehavior,
    ) -> io::Result<()> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;

        let flags = if symlink_behavior.should_follow() {
            nix::fcntl::AtFlags::empty()
        } else {
            nix::fcntl::AtFlags::AT_SYMLINK_NOFOLLOW
        };

        let uid = uid.map(Uid::from_raw);
        let gid = gid.map(Gid::from_raw);

        fchownat(&self.fd, name_cstr.as_c_str(), uid, gid, flags)
            .map_err(|e| io::Error::from_raw_os_error(e as i32))?;

        Ok(())
    }

    /// Change mode of a file relative to this directory
    ///
    /// Goes through the libc `fchmodat()` symbol, which `LD_PRELOAD` tools
    /// (fakeroot, fakechroot, pseudo) interpose and a raw syscall would bypass.
    /// glibc issues `fchmodat2` from there anyway, so nothing is lost.
    pub fn chmod_at(
        &self,
        name: &OsStr,
        mode: u32,
        symlink_behavior: SymlinkBehavior,
    ) -> io::Result<()> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;

        let flags = if symlink_behavior.should_follow() {
            FchmodatFlags::FollowSymlink
        } else {
            FchmodatFlags::NoFollowSymlink
        };

        // nix rather than rustix: rustix defaults to its linux_raw backend, so
        // its `chmod` is a raw syscall that no LD_PRELOAD wrapper can see.
        // A libc that cannot honor AT_SYMLINK_NOFOLLOW reports it rather than
        // following the symlink, so falling back on that error is safe.
        // Only the non-Linux tail below consumes this; on Linux the O_PATH
        // fallback takes over instead.
        #[cfg_attr(target_os = "linux", allow(unused_variables))]
        let libc_err = match fchmodat(
            &self.fd,
            name_cstr.as_c_str(),
            Mode::from_bits_truncate(mode as libc::mode_t),
            flags,
        ) {
            Ok(()) => return Ok(()),
            Err(e)
                if !symlink_behavior.should_follow()
                    && (e == nix::errno::Errno::ENOSYS
                        || e == nix::errno::Errno::EOPNOTSUPP
                        || e == nix::errno::Errno::ENOTSUP) =>
            {
                io::Error::from_raw_os_error(e as i32)
            }
            Err(e) => return Err(io::Error::from_raw_os_error(e as i32)),
        };

        // --- fchmodat2 fallback (Linux 6.6+, asm-generic arches only) ---
        // Uses the raw mode value directly; no nix::Mode conversion needed.
        // Only enabled on asm-generic architectures where syscall number 452 is
        // correct (x86_64, x86, arm, aarch64, riscv). MIPS/SPARC/PowerPC/Alpha
        // use different numbering and are not supported until libc exposes
        // SYS_fchmodat2 for them.
        #[cfg(all(
            target_os = "linux",
            any(
                target_arch = "x86_64",
                target_arch = "x86",
                target_arch = "arm",
                target_arch = "aarch64",
                target_arch = "riscv64",
                target_arch = "riscv32",
            ),
        ))]
        {
            use std::sync::atomic::{AtomicBool, Ordering};

            // Cache: if fchmodat2 returned ENOSYS once, the kernel is too old
            // and will never support it. Skip the syscall on subsequent calls.
            static FCHMODAT2_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

            if !FCHMODAT2_UNAVAILABLE.load(Ordering::Relaxed) {
                // Syscall number for fchmodat2 on asm-generic architectures.
                const SYS_FCHMODAT2: core::ffi::c_long = 452;
                // SAFETY: syscall(2) is an FFI call. We pass valid arguments:
                // - fd: valid open file descriptor
                // - name: valid C string pointer (name_cstr lives for the duration)
                // - mode: valid mode_t value
                // - flags: AT_SYMLINK_NOFOLLOW (valid flag for fchmodat2)
                let res = unsafe {
                    libc::syscall(
                        SYS_FCHMODAT2,
                        self.fd.as_raw_fd(),
                        name_cstr.as_ptr(),
                        mode as libc::mode_t,
                        libc::AT_SYMLINK_NOFOLLOW,
                    )
                };
                if res == 0 {
                    return Ok(());
                }
                let err = io::Error::last_os_error();
                match err.raw_os_error() {
                    Some(libc::ENOSYS) => {
                        FCHMODAT2_UNAVAILABLE.store(true, Ordering::Relaxed);
                        // Fall through to the O_PATH fallback
                    }
                    _ => return Err(err),
                }
            }
        }

        #[cfg(target_os = "linux")]
        {
            self.chmod_at_via_opath(name_cstr.as_c_str(), mode)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(libc_err)
        }
    }

    /// `O_PATH`-based fallback for chmod when fchmodat with `AT_SYMLINK_NOFOLLOW`
    /// is not available (musl on kernel < 6.6).
    ///
    /// Opens the file with `O_PATH|O_NOFOLLOW` to get an fd without following
    /// symlinks, then chmods via /proc/self/fd/{fd}. This avoids the TOCTOU
    /// race because the fd pins the inode.
    ///
    #[cfg(target_os = "linux")]
    fn chmod_at_via_opath(&self, name: &CStr, mode: u32) -> io::Result<()> {
        // Same reason as in chmod_at: rustix's linux_raw backend would make
        // these raw syscalls, invisible to LD_PRELOAD wrappers.
        use std::os::unix::fs::PermissionsExt;

        let fd = open_path_at(&self.fd, name, SymlinkBehavior::NoFollow)?;

        // set_permissions goes through the libc chmod() symbol.
        fs::set_permissions(proc_fd_path(fd.as_fd()), fs::Permissions::from_mode(mode))
    }

    /// Change mode of this directory
    pub fn fchmod(&self, mode: u32) -> io::Result<()> {
        let mode = Mode::from_bits_truncate(mode as libc::mode_t);

        nix::sys::stat::fchmod(&self.fd, mode)
            .map_err(|e| io::Error::from_raw_os_error(e as i32))?;

        Ok(())
    }

    /// Create a directory relative to this directory
    pub fn mkdir_at(&self, name: &OsStr, mode: u32) -> io::Result<()> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;
        let mode = Mode::from_bits_truncate(mode as libc::mode_t);

        if let Err(e) = mkdirat(self.fd.as_fd(), name_cstr.as_c_str(), mode) {
            let err = io::Error::from_raw_os_error(e as i32);
            return Err(SafeTraversalError::OpenFailed {
                path: name.into(),
                source: err,
            }
            .into());
        }
        Ok(())
    }

    /// Create a file for writing relative to this directory
    /// Fails with `EEXIST` if the name already exists
    pub fn open_file_at(&self, name: &OsStr) -> io::Result<fs::File> {
        let name_cstr =
            CString::new(name.as_bytes()).map_err(|_| SafeTraversalError::PathContainsNull)?;
        // Callers reach here right after unlinking `name`, which is precisely
        // the window an attacker races. O_NOFOLLOW alone only refuses a symlink
        // planted in it; a hard link to a victim file would still be opened and
        // truncated, then chowned and chmoded by the caller's finalization.
        // O_EXCL refuses both. Mode 0o600 rather than the umask-derived 0o666,
        // so no other user can read the content while it is being written —
        // same reasoning as `safe_copy::DEST_INITIAL_MODE` (issue #10011).
        let flags = OFlag::O_CREAT
            | OFlag::O_EXCL
            | OFlag::O_WRONLY
            | OFlag::O_CLOEXEC
            | OFlag::O_NOFOLLOW
            | LARGEFILE;
        let mode = Mode::from_bits_truncate(0o600);

        let fd: OwnedFd = openat(self.fd.as_fd(), name_cstr.as_c_str(), flags, mode)
            .map_err(|e| io::Error::from_raw_os_error(e as i32))?;

        Ok(fs::File::from(fd))
    }

    /// Create a [`DirFd`] from an existing file descriptor (takes ownership)
    pub fn from_raw_fd(fd: RawFd) -> io::Result<Self> {
        if fd < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                translate!("safe-traversal-error-invalid-fd"),
            ));
        }
        // SAFETY: We've verified fd >= 0, and the caller is transferring ownership
        let owned_fd = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(Self { fd: owned_fd })
    }
}

/// Find the deepest existing directory ancestor for a path.
///
/// Returns the existing ancestor path and a list of components that need to be created.
/// Uses `metadata` (follows symlinks) so that symlinks to directories are treated as
/// existing ancestors rather than components to create.
fn find_existing_ancestor(path: &Path) -> io::Result<(PathBuf, Vec<OsString>)> {
    let mut current = path.to_path_buf();
    let mut components: Vec<OsString> = Vec::new();

    loop {
        // Use metadata (follow symlinks) so that symlinks to directories are
        // treated as existing ancestors rather than components to create.
        match fs::metadata(&current) {
            Ok(meta) if meta.is_dir() => {
                // Found a directory (real or via symlink)
                components.reverse();
                return Ok((current, components));
            }
            // A non-directory or a missing entry: record it as needing creation
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }

        if let Some(file_name) = current.file_name() {
            components.push(file_name.to_os_string());
        }
        if let Some(parent) = current.parent() {
            if parent.as_os_str().is_empty() {
                // Reached empty parent (for relative paths), use "."
                components.reverse();
                return Ok((PathBuf::from("."), components));
            }
            current = parent.to_path_buf();
        } else {
            // Reached filesystem root
            let root = if path.is_absolute() {
                PathBuf::from("/")
            } else {
                PathBuf::from(".")
            };
            components.reverse();
            return Ok((root, components));
        }
    }
}

/// Open or create a subdirectory using fd-based operations only.
///
/// This is a helper function for `create_dir_all_safe` that handles a single
/// path component. If a symlink to a directory exists, it is followed (GNU
/// coreutils behavior). Dangling symlinks and non-directory entries are errors.
///
/// # Arguments
/// * `parent_fd` - The parent directory file descriptor
/// * `name` - The name of the subdirectory to open or create
/// * `mode` - The mode to use when creating a new directory
///
/// # Returns
/// A [`DirFd`] for the subdirectory
fn open_or_create_subdir(parent_fd: &DirFd, name: &OsStr, mode: u32) -> io::Result<DirFd> {
    match parent_fd.stat_at(name, SymlinkBehavior::NoFollow) {
        Ok(stat) => {
            let file_type = (stat.st_mode as libc::mode_t) & libc::S_IFMT;
            match file_type {
                libc::S_IFDIR => parent_fd.open_subdir(name, SymlinkBehavior::NoFollow),
                libc::S_IFLNK => {
                    // Follow symlinks to directories (GNU coreutils behavior).
                    // O_DIRECTORY in open_subdir ensures we only succeed if the
                    // symlink resolves to a directory; dangling or non-dir symlinks error out.
                    parent_fd.open_subdir(name, SymlinkBehavior::Follow)
                }
                _ => Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "path component exists but is not a directory: {}",
                        name.display()
                    ),
                )),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => match parent_fd.mkdir_at(name, mode) {
            Ok(()) => parent_fd.open_subdir(name, SymlinkBehavior::NoFollow),
            // Another process created `name` between the stat and the mkdir
            // (issue #12355). Open what it created; O_NOFOLLOW keeps a symlink
            // that raced into the name from being followed.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                parent_fd.open_subdir(name, SymlinkBehavior::NoFollow)
            }
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// Safely create all parent directories for a path using directory file descriptors.
/// This prevents symlink race conditions by anchoring all operations to directory fds.
///
/// # Security
/// This function prevents TOCTOU race conditions for newly created directories by:
/// 1. Finding the deepest existing ancestor directory (path-based, following symlinks)
/// 2. Opening that ancestor with a file descriptor
/// 3. Creating all new directories using fd-based operations (mkdirat, openat with `O_NOFOLLOW`)
///
/// Once we have a fd for an existing ancestor, all subsequent operations use that fd
/// as the anchor. If an attacker replaces a newly-created directory with a symlink,
/// our openat with `O_NOFOLLOW` will fail, preventing the attack.
///
/// Pre-existing symlinks to directories in the path are followed (GNU coreutils behavior).
/// `O_DIRECTORY` is used when opening them, so dangling or non-directory symlinks error out.
/// Note that a residual TOCTOU window exists between stat and open for such symlinks,
/// which is the same trade-off made by GNU coreutils.
///
/// # Arguments
/// * `path` - The path to create directories for
/// * `mode` - The mode to use when creating new directories (e.g., 0o755). The actual
///   mode will be modified by the process umask.
/// * `before_create` - Called with the path of each missing directory before it is
///   created; what it returns is dropped once that directory is open.
///
/// # Returns
/// A [`DirFd`] for the final created directory, or the first existing parent if
/// all directories already exist.
#[cfg(unix)]
pub fn create_dir_all_safe<G>(
    path: &Path,
    mode: u32,
    mut before_create: impl FnMut(&Path) -> io::Result<G>,
) -> io::Result<DirFd> {
    let (mut current, components_to_create) = find_existing_ancestor(path)?;
    let mut dir_fd = DirFd::open_anchor(&current)?;

    for component in &components_to_create {
        current.push(component);
        let _created_with = before_create(&current)?;
        dir_fd = open_or_create_subdir(&dir_fd, component.as_os_str(), mode)?;
    }

    Ok(dir_fd)
}

impl AsRawFd for DirFd {
    fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }
}

impl AsFd for DirFd {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

/// Open `name`, relative to `dir`, as an `O_PATH` handle.
///
/// The handle grants neither read nor write access, but it pins the object:
/// operations done through it cannot be redirected by renaming or replacing
/// the entry. With [`SymlinkBehavior::NoFollow`], a symlink is opened itself.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn open_path_at<P: ?Sized + nix::NixPath>(
    dir: impl AsFd,
    name: &P,
    symlink_behavior: SymlinkBehavior,
) -> io::Result<OwnedFd> {
    let mut flags = OFlag::O_PATH | OFlag::O_CLOEXEC;
    if !symlink_behavior.should_follow() {
        flags |= OFlag::O_NOFOLLOW;
    }
    openat(dir, name, flags, Mode::empty()).map_err(|e| io::Error::from_raw_os_error(e as i32))
}

/// A file of any type held without opening it (`O_PATH`), so that what is learned
/// about it and done to it concern the same file, whatever its name points to.
#[cfg(target_os = "linux")]
pub struct PinnedFile {
    fd: OwnedFd,
}

#[cfg(target_os = "linux")]
impl PinnedFile {
    /// Hold the file at `path`
    pub fn open(path: &Path, symlink_behavior: SymlinkBehavior) -> io::Result<Self> {
        Self::open_at(nix::fcntl::AT_FDCWD, path, symlink_behavior)
    }

    fn open_at<P: ?Sized + nix::NixPath>(
        dir: impl AsFd,
        path: &P,
        symlink_behavior: SymlinkBehavior,
    ) -> io::Result<Self> {
        open_path_at(dir, path, symlink_behavior).map(|fd| Self { fd })
    }

    /// Get metadata for the held file
    pub fn metadata(&self) -> io::Result<Metadata> {
        fstat_fd(&self.fd).map(Metadata::from_stat)
    }

    /// Change ownership of the held file
    /// Use uid/gid of None to keep the current value
    pub fn chown(&self, uid: Option<u32>, gid: Option<u32>) -> io::Result<()> {
        // fchown refuses an O_PATH descriptor; an empty path names the
        // descriptor itself.
        fchownat(
            &self.fd,
            c"",
            uid.map(Uid::from_raw),
            gid.map(Gid::from_raw),
            nix::fcntl::AtFlags::AT_EMPTY_PATH,
        )
        .map_err(|e| io::Error::from_raw_os_error(e as i32))
    }
}

/// A path naming the object behind `fd`, for calls that only take a path.
///
/// Resolving it lands on the object the descriptor refers to, even when that
/// object is a symlink opened by [`open_path_at`].
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn proc_fd_path(fd: BorrowedFd<'_>) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()))
}

pub use crate::features::fs::FileInfo;

impl FileInfo {
    pub fn from_stat(stat: &FileStat) -> Self {
        // Allow unnecessary cast because st_dev and st_ino have different types on different platforms
        #[allow(clippy::unnecessary_cast)]
        Self {
            dev: stat.st_dev as u64,
            ino: stat.st_ino as u64,
        }
    }
}

/// File type enumeration for better type safety
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    Directory,
    RegularFile,
    Symlink,
    Other,
}

impl FileType {
    pub fn from_mode(mode: libc::mode_t) -> Self {
        match mode & libc::S_IFMT {
            libc::S_IFDIR => Self::Directory,
            libc::S_IFREG => Self::RegularFile,
            libc::S_IFLNK => Self::Symlink,
            _ => Self::Other,
        }
    }

    pub fn is_directory(self) -> bool {
        matches!(self, Self::Directory)
    }

    pub fn is_regular_file(self) -> bool {
        matches!(self, Self::RegularFile)
    }

    pub fn is_symlink(self) -> bool {
        matches!(self, Self::Symlink)
    }
}

/// Metadata wrapper for safer access to file information
#[derive(Debug, Clone)]
pub struct Metadata {
    stat: FileStat,
}

impl Metadata {
    pub fn from_stat(stat: FileStat) -> Self {
        Self { stat }
    }

    pub fn file_type(&self) -> FileType {
        FileType::from_mode(self.stat.st_mode as libc::mode_t)
    }

    pub fn file_info(&self) -> FileInfo {
        FileInfo::from_stat(&self.stat)
    }

    // st_size type varies by platform (i64 vs u64)
    #[allow(clippy::unnecessary_cast)]
    pub fn size(&self) -> u64 {
        self.stat.st_size as u64
    }

    // st_mode type varies by platform (u16 on macOS, u32 on Linux)
    #[allow(clippy::unnecessary_cast)]
    pub fn mode(&self) -> u32 {
        self.stat.st_mode as u32
    }

    pub fn nlink(&self) -> u64 {
        // st_nlink type varies by platform (u16 on FreeBSD, u32/u64 on others)
        #[allow(clippy::unnecessary_cast)]
        {
            self.stat.st_nlink as u64
        }
    }

    /// Compatibility methods to match [`std::fs::Metadata`] interface
    pub fn is_dir(&self) -> bool {
        self.file_type().is_directory()
    }

    pub fn len(&self) -> u64 {
        self.size()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn time_from_secs_nsecs(secs: i64, nsecs: i64) -> Option<SystemTime> {
        use std::time::{Duration, UNIX_EPOCH};
        if secs >= 0 {
            UNIX_EPOCH.checked_add(Duration::new(secs as u64, nsecs as u32))
        } else {
            UNIX_EPOCH.checked_sub(Duration::new((-secs) as u64, 0))
        }
    }

    pub fn modified(&self) -> Option<SystemTime> {
        Self::time_from_secs_nsecs(self.mtime(), self.mtime_nsec())
    }

    pub fn accessed(&self) -> Option<SystemTime> {
        Self::time_from_secs_nsecs(self.atime(), self.atime_nsec())
    }

    pub fn changed(&self) -> Option<SystemTime> {
        Self::time_from_secs_nsecs(self.ctime(), self.ctime_nsec())
    }
}

// Add MetadataExt trait implementation for compatibility
impl MetadataExt for Metadata {
    // st_dev type varies by platform (i32 on macOS, u64 on Linux)
    #[allow(clippy::unnecessary_cast)]
    fn dev(&self) -> u64 {
        self.stat.st_dev as u64
    }

    fn ino(&self) -> u64 {
        // st_ino type varies by platform (u32 on FreeBSD, u64 on Linux)
        #[allow(clippy::unnecessary_cast)]
        {
            self.stat.st_ino as u64
        }
    }

    // st_mode type varies by platform (u16 on macOS, u32 on Linux)
    #[allow(clippy::unnecessary_cast)]
    fn mode(&self) -> u32 {
        self.stat.st_mode as u32
    }

    fn nlink(&self) -> u64 {
        // st_nlink type varies by platform (u16 on FreeBSD, u32/u64 on others)
        #[allow(clippy::unnecessary_cast)]
        {
            self.stat.st_nlink as u64
        }
    }

    fn uid(&self) -> u32 {
        self.stat.st_uid
    }

    fn gid(&self) -> u32 {
        self.stat.st_gid
    }

    // st_rdev type varies by platform (i32 on macOS, u64 on Linux)
    #[allow(clippy::unnecessary_cast)]
    fn rdev(&self) -> u64 {
        self.stat.st_rdev as u64
    }

    // st_size type varies by platform (i64 on some platforms, u64 on others)
    #[allow(clippy::unnecessary_cast)]
    fn size(&self) -> u64 {
        self.stat.st_size as u64
    }

    fn atime(&self) -> i64 {
        // aix and hurd only have the timespec fields
        #[cfg(any(target_os = "aix", target_os = "hurd"))]
        {
            self.stat.st_atim.tv_sec as _
        }
        #[cfg(not(any(target_os = "aix", target_os = "hurd")))]
        {
            #[allow(clippy::useless_conversion)]
            self.stat.st_atime.into()
        }
    }

    fn atime_nsec(&self) -> i64 {
        #[cfg(target_os = "netbsd")]
        {
            #[allow(clippy::unnecessary_cast)]
            (self.stat.st_atimensec as i64)
        }

        #[cfg(any(target_os = "aix", target_os = "hurd"))]
        {
            self.stat.st_atim.tv_nsec as _
        }

        #[cfg(not(any(target_os = "netbsd", target_os = "aix", target_os = "hurd")))]
        {
            #[allow(clippy::unnecessary_cast)]
            (self.stat.st_atime_nsec as i64)
        }
    }

    fn mtime(&self) -> i64 {
        #[cfg(any(target_os = "aix", target_os = "hurd"))]
        {
            self.stat.st_mtim.tv_sec as _
        }
        #[cfg(not(any(target_os = "aix", target_os = "hurd")))]
        {
            #[allow(clippy::useless_conversion)]
            self.stat.st_mtime.into()
        }
    }

    fn mtime_nsec(&self) -> i64 {
        #[cfg(target_os = "netbsd")]
        {
            #[allow(clippy::unnecessary_cast)]
            (self.stat.st_mtimensec as i64)
        }
        #[cfg(any(target_os = "aix", target_os = "hurd"))]
        {
            self.stat.st_mtim.tv_nsec as _
        }
        #[cfg(not(any(target_os = "netbsd", target_os = "aix", target_os = "hurd")))]
        {
            #[allow(clippy::unnecessary_cast)]
            (self.stat.st_mtime_nsec as i64)
        }
    }

    fn ctime(&self) -> i64 {
        #[cfg(any(target_os = "aix", target_os = "hurd"))]
        {
            self.stat.st_ctim.tv_sec as _
        }
        #[cfg(not(any(target_os = "aix", target_os = "hurd")))]
        {
            #[allow(clippy::useless_conversion)]
            self.stat.st_ctime.into()
        }
    }

    fn ctime_nsec(&self) -> i64 {
        #[cfg(target_os = "netbsd")]
        {
            #[allow(clippy::unnecessary_cast)]
            (self.stat.st_ctimensec as i64)
        }
        #[cfg(any(target_os = "aix", target_os = "hurd"))]
        {
            self.stat.st_ctim.tv_nsec as _
        }
        #[cfg(not(any(target_os = "netbsd", target_os = "aix", target_os = "hurd")))]
        {
            #[allow(clippy::unnecessary_cast)]
            (self.stat.st_ctime_nsec as i64)
        }
    }

    // st_blksize type varies by platform (i32/i64/u32/u64 depending on platform)
    #[allow(clippy::unnecessary_cast)]
    fn blksize(&self) -> u64 {
        self.stat.st_blksize as u64
    }

    // st_blocks type varies by platform (i64 on some platforms, u64 on others)
    #[allow(clippy::unnecessary_cast)]
    fn blocks(&self) -> u64 {
        self.stat.st_blocks as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::os::unix::io::IntoRawFd;
    use tempfile::TempDir;

    #[test]
    fn test_dirfd_open_valid_directory() {
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        assert!(dir_fd.as_raw_fd() >= 0);
    }

    #[test]
    fn test_dirfd_open_nonexistent_directory() {
        let result = DirFd::open("/nonexistent/path".as_ref(), SymlinkBehavior::Follow);
        assert!(result.is_err());
        if let Err(e) = result {
            // The error should be the underlying io::Error
            assert!(
                e.kind() == io::ErrorKind::NotFound || e.kind() == io::ErrorKind::PermissionDenied
            );
        }
    }

    #[test]
    fn test_dirfd_open_file_not_directory() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_file");
        fs::write(&file_path, "test content").unwrap();

        let result = DirFd::open(&file_path, SymlinkBehavior::Follow);
        assert!(result.is_err());
    }

    #[test]
    fn test_dirfd_open_subdir() {
        let temp_dir = TempDir::new().unwrap();
        let subdir = temp_dir.path().join("subdir");
        fs::create_dir(&subdir).unwrap();

        let parent_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let subdir_fd = parent_fd
            .open_subdir(OsStr::new("subdir"), SymlinkBehavior::Follow)
            .unwrap();
        assert!(subdir_fd.as_raw_fd() >= 0);
    }

    #[test]
    fn test_dirfd_open_subdir_nofollow_refuses_symlink() {
        // A symlink to a directory must NOT be opened as a subdir when NoFollow
        // is requested. Recursive chown/chgrp/chmod/rm rely on this to refuse a
        // directory that was swapped for a symlink mid-traversal (TOCTOU),
        // instead of following it off-tree.
        let temp_dir = TempDir::new().unwrap();
        let real_dir = temp_dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        symlink(&real_dir, temp_dir.path().join("link")).unwrap();

        let parent_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        // NoFollow must reject the symlink (ELOOP).
        let nofollow = parent_fd.open_subdir(OsStr::new("link"), SymlinkBehavior::NoFollow);
        assert!(nofollow.is_err());

        // Follow still resolves it (the explicit `-L` opt-in).
        let follow = parent_fd.open_subdir(OsStr::new("link"), SymlinkBehavior::Follow);
        assert!(follow.is_ok());

        // A real directory is opened fine either way.
        assert!(
            parent_fd
                .open_subdir(OsStr::new("real"), SymlinkBehavior::NoFollow)
                .is_ok()
        );
    }

    /// A directory fd must end up with the same open-file status flags as one
    /// `std::fs::File` would produce, `O_LARGEFILE` included. On 32-bit Linux a
    /// missing `O_LARGEFILE` makes the kernel reject directories whose metadata
    /// overflows the 32-bit ranges with EOVERFLOW.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn test_dirfd_open_status_flags_match_std() {
        use nix::fcntl::{FcntlArg, fcntl};

        let temp_dir = TempDir::new().unwrap();
        fs::create_dir(temp_dir.path().join("nested")).unwrap();

        let reference = fs::File::open(temp_dir.path().join("nested")).unwrap();
        // F_GETFL reports O_DIRECTORY back for a directory fd; std opens the
        // same directory as a plain file, so add it to the expected flags.
        let expected = fcntl(&reference, FcntlArg::F_GETFL).unwrap() | libc::O_DIRECTORY;

        let parent = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let direct = DirFd::open(&temp_dir.path().join("nested"), SymlinkBehavior::Follow).unwrap();
        let sub = parent
            .open_subdir(OsStr::new("nested"), SymlinkBehavior::Follow)
            .unwrap();

        assert_eq!(fcntl(&direct.fd, FcntlArg::F_GETFL).unwrap(), expected);
        assert_eq!(fcntl(&sub.fd, FcntlArg::F_GETFL).unwrap(), expected);
    }

    #[test]
    fn test_dirfd_open_nonexistent_subdir() {
        let temp_dir = TempDir::new().unwrap();
        let parent_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        let result = parent_fd.open_subdir(OsStr::new("nonexistent"), SymlinkBehavior::Follow);
        assert!(result.is_err());
    }

    #[test]
    fn test_find_existing_ancestor() {
        let temp_dir = TempDir::new().unwrap();
        let base = temp_dir.path();
        fs::write(base.join("plain"), "").unwrap();
        fs::create_dir(base.join("real")).unwrap();
        symlink(base.join("real"), base.join("link")).unwrap();

        let names = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();

        // Missing entries are all left to create.
        let (ancestor, missing) = find_existing_ancestor(&base.join("m1/m2/m3")).unwrap();
        assert_eq!(ancestor, base);
        assert_eq!(missing, names(&["m1", "m2", "m3"]));

        // A non-directory is walked past like a missing entry.
        let (ancestor, missing) = find_existing_ancestor(&base.join("plain")).unwrap();
        assert_eq!(ancestor, base);
        assert_eq!(missing, names(&["plain"]));

        // A symlink to a directory is an existing ancestor.
        let (ancestor, missing) = find_existing_ancestor(&base.join("link/inner")).unwrap();
        assert_eq!(ancestor, base.join("link"));
        assert_eq!(missing, names(&["inner"]));
    }

    #[test]
    fn test_dirfd_stat_at() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_file");
        fs::write(&file_path, "test content").unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let stat = dir_fd
            .stat_at(OsStr::new("test_file"), SymlinkBehavior::Follow)
            .unwrap();

        assert!(stat.st_size > 0);
        assert_eq!(stat.st_mode & libc::S_IFMT, libc::S_IFREG);
    }

    #[test]
    fn test_dirfd_stat_at_symlink() {
        let temp_dir = TempDir::new().unwrap();
        let target_file = temp_dir.path().join("target");
        let symlink_file = temp_dir.path().join("link");

        fs::write(&target_file, "target content").unwrap();
        symlink(&target_file, &symlink_file).unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        // Follow symlinks
        let stat_follow = dir_fd
            .stat_at(OsStr::new("link"), SymlinkBehavior::Follow)
            .unwrap();
        assert_eq!(stat_follow.st_mode & libc::S_IFMT, libc::S_IFREG);

        // Don't follow symlinks
        let stat_nofollow = dir_fd
            .stat_at(OsStr::new("link"), SymlinkBehavior::NoFollow)
            .unwrap();
        assert_eq!(stat_nofollow.st_mode & libc::S_IFMT, libc::S_IFLNK);
    }

    /// A size of 2^31 overflows the plain 32-bit stat flavor, so this
    /// fails on 32-bit targets unless the wide one is used.
    #[test]
    #[allow(clippy::unnecessary_cast)]
    fn test_dirfd_stat_and_fstat_large_file() {
        let temp_dir = TempDir::new().unwrap();
        let file = fs::File::create(temp_dir.path().join("large")).unwrap();
        let overflow_size = 1u64 << 31;
        file.set_len(overflow_size).unwrap();
        let fstat_size = fstat_fd(file).unwrap().st_size as u64;
        assert_eq!(fstat_size, overflow_size);

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let stat = dir_fd
            .stat_at(OsStr::new("large"), SymlinkBehavior::Follow)
            .unwrap();
        assert_eq!(stat.st_size as u64, overflow_size);
    }

    #[test]
    fn test_dirfd_fstat() {
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let stat = dir_fd.fstat().unwrap();

        assert_eq!(stat.st_mode & libc::S_IFMT, libc::S_IFDIR);
    }

    #[test]
    fn test_dirfd_read_dir() {
        let temp_dir = TempDir::new().unwrap();
        let file1 = temp_dir.path().join("file1");
        let file2 = temp_dir.path().join("file2");

        fs::write(&file1, "content1").unwrap();
        fs::write(&file2, "content2").unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let entries = dir_fd.read_dir().unwrap();

        assert_eq!(entries.len(), 2);
        assert!(entries.contains(&OsString::from("file1")));
        assert!(entries.contains(&OsString::from("file2")));

        let entries_again = dir_fd.read_dir().unwrap();
        assert_eq!(entries_again.len(), 2);
        assert!(entries_again.contains(&OsString::from("file1")));
        assert!(entries_again.contains(&OsString::from("file2")));
    }

    #[test]
    fn test_dirfd_read_dir_refills_buffer() {
        let temp_dir = TempDir::new().unwrap();
        // Enough entries of enough length that a single 8 KiB getdents64
        // batch cannot hold them all, so the buffer-refill path is covered.
        let expected: std::collections::HashSet<OsString> = (0..500)
            .map(|i| {
                let name = format!("entry_with_a_rather_long_name_{i:03}");
                fs::write(temp_dir.path().join(&name), "x").unwrap();
                OsString::from(name)
            })
            .collect();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let entries: std::collections::HashSet<OsString> =
            dir_fd.read_dir().unwrap().into_iter().collect();

        assert_eq!(entries, expected);
    }

    #[test]
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn test_open_path_at_symlink() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(temp_dir.path().join("target"), "x").unwrap();
        symlink("target", temp_dir.path().join("link")).unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        let link = open_path_at(&dir_fd, OsStr::new("link"), SymlinkBehavior::NoFollow).unwrap();
        let meta = fs::metadata(proc_fd_path(link.as_fd())).unwrap();
        assert!(meta.file_type().is_symlink());

        let target = open_path_at(&dir_fd, OsStr::new("link"), SymlinkBehavior::Follow).unwrap();
        let meta = fs::metadata(proc_fd_path(target.as_fd())).unwrap();
        assert!(meta.is_file());
    }

    #[test]
    fn test_dirfd_unlink_at_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_file");
        fs::write(&file_path, "test content").unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        dir_fd.unlink_at(OsStr::new("test_file"), false).unwrap();

        assert!(!file_path.exists());
    }

    #[test]
    fn test_dirfd_unlink_at_directory() {
        let temp_dir = TempDir::new().unwrap();
        let subdir = temp_dir.path().join("empty_dir");
        fs::create_dir(&subdir).unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        dir_fd.unlink_at(OsStr::new("empty_dir"), true).unwrap();

        assert!(!subdir.exists());
    }

    #[test]
    fn test_from_raw_fd() {
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        // Duplicate the fd first so we don't have ownership conflicts
        let dup_fd = nix::unistd::dup(&dir_fd).unwrap();
        let from_raw_fd = DirFd::from_raw_fd(dup_fd.into_raw_fd()).unwrap();

        // Both should refer to the same directory
        let stat1 = dir_fd.fstat().unwrap();
        let stat2 = from_raw_fd.fstat().unwrap();
        assert_eq!(stat1.st_ino, stat2.st_ino);
        assert_eq!(stat1.st_dev, stat2.st_dev);
    }

    #[test]
    fn test_from_raw_fd_invalid() {
        let result = DirFd::from_raw_fd(-1);
        assert!(result.is_err());
    }

    #[test]
    #[allow(clippy::unnecessary_cast)]
    fn test_file_info() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_file");
        fs::write(&file_path, "test content").unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let stat = dir_fd
            .stat_at(OsStr::new("test_file"), SymlinkBehavior::Follow)
            .unwrap();
        let file_info = FileInfo::from_stat(&stat);
        assert_eq!(file_info.device(), stat.st_dev as u64);
        assert_eq!(file_info.inode(), stat.st_ino as u64);
    }

    #[test]
    fn test_file_info_new() {
        let file_info = FileInfo::new(123, 456);
        assert_eq!(file_info.device(), 123);
        assert_eq!(file_info.inode(), 456);
    }

    #[test]
    fn test_file_type() {
        // Test directory
        let dir_mode = libc::S_IFDIR | 0o755;
        let file_type = FileType::from_mode(dir_mode);
        assert_eq!(file_type, FileType::Directory);
        assert!(file_type.is_directory());
        assert!(!file_type.is_regular_file());
        assert!(!file_type.is_symlink());

        // Test regular file
        let file_mode = libc::S_IFREG | 0o644;
        let file_type = FileType::from_mode(file_mode);
        assert_eq!(file_type, FileType::RegularFile);
        assert!(!file_type.is_directory());
        assert!(file_type.is_regular_file());
        assert!(!file_type.is_symlink());

        // Test symlink
        let link_mode = libc::S_IFLNK | 0o777;
        let file_type = FileType::from_mode(link_mode);
        assert_eq!(file_type, FileType::Symlink);
        assert!(!file_type.is_directory());
        assert!(!file_type.is_regular_file());
        assert!(file_type.is_symlink());
    }

    #[test]
    #[allow(clippy::unnecessary_cast)]
    fn test_metadata_wrapper() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test_file");
        fs::write(&file_path, "test content with some length").unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let metadata = dir_fd
            .metadata_at(OsStr::new("test_file"), SymlinkBehavior::Follow)
            .unwrap();

        assert_eq!(metadata.file_type(), FileType::RegularFile);
        assert!(metadata.size() > 0);
        assert_eq!(metadata.mode() & libc::S_IFMT as u32, libc::S_IFREG as u32);
        assert_eq!(metadata.nlink(), 1);

        assert!(metadata.size() > 0);
    }

    #[test]
    fn test_metadata_directory() {
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let metadata = dir_fd.metadata().unwrap();

        assert_eq!(metadata.file_type(), FileType::Directory);
        assert!(metadata.file_type().is_directory());
    }

    #[test]
    fn test_path_with_null_byte() {
        let path_with_null = OsString::from_vec(b"test\0file".to_vec());
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        let result = dir_fd.open_subdir(&path_with_null, SymlinkBehavior::Follow);
        assert!(result.is_err());
        if let Err(e) = result {
            // Should be InvalidInput for null byte error
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
            // Reported as PathContainsNull, not as a raw EINVAL coming back
            // from the openat call itself.
            assert_eq!(e.raw_os_error(), None);
        }
    }

    #[test]
    fn test_error_chain() {
        let result = DirFd::open(
            "/nonexistent/deeply/nested/path".as_ref(),
            SymlinkBehavior::Follow,
        );
        assert!(result.is_err());

        if let Err(e) = result {
            // Test that we get the proper underlying error
            let io_err: io::Error = e;
            assert!(
                io_err.kind() == io::ErrorKind::NotFound
                    || io_err.kind() == io::ErrorKind::PermissionDenied
            );
        }
    }

    #[test]
    fn test_mkdir_at_creates_directory() {
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        dir_fd.mkdir_at(OsStr::new("new_subdir"), 0o755).unwrap();

        assert!(temp_dir.path().join("new_subdir").is_dir());
    }

    #[test]
    fn test_mkdir_at_fails_if_exists() {
        let temp_dir = TempDir::new().unwrap();
        let subdir = temp_dir.path().join("existing");
        fs::create_dir(&subdir).unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let result = dir_fd.mkdir_at(OsStr::new("existing"), 0o755);

        assert!(result.is_err());
    }

    #[test]
    fn test_open_file_at_creates_file() {
        use std::io::Write;

        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        let mut file = dir_fd.open_file_at(OsStr::new("new_file.txt")).unwrap();
        file.write_all(b"test content").unwrap();

        let content = fs::read_to_string(temp_dir.path().join("new_file.txt")).unwrap();
        assert_eq!(content, "test content");
    }

    #[test]
    fn test_open_file_at_refuses_existing() {
        // Including a hard link an attacker planted after the caller's unlink:
        // without O_EXCL the victim would be truncated and overwritten.
        let temp_dir = TempDir::new().unwrap();
        let victim = temp_dir.path().join("victim");
        fs::write(&victim, "SECRET").unwrap();
        fs::hard_link(&victim, temp_dir.path().join("planted")).unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        let err = dir_fd.open_file_at(OsStr::new("planted")).unwrap_err();

        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&victim).unwrap(), "SECRET");
    }

    #[test]
    fn test_open_file_at_uses_restrictive_mode() {
        let temp_dir = TempDir::new().unwrap();
        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        let file = dir_fd.open_file_at(OsStr::new("secret")).unwrap();
        assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn test_open_file_at_refuses_symlink() {
        // A symlink planted at the final component must not be followed:
        // otherwise the O_TRUNC would destroy the link's target.
        let temp_dir = TempDir::new().unwrap();
        let victim = temp_dir.path().join("victim");
        fs::write(&victim, "SECRET").unwrap();
        symlink(&victim, temp_dir.path().join("link")).unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();
        assert!(
            dir_fd.open_file_at(OsStr::new("link")).is_err(),
            "open_file_at followed a symlink at the final component"
        );
        assert_eq!(fs::read_to_string(&victim).unwrap(), "SECRET");
    }

    #[test]
    fn test_create_dir_all_safe_creates_nested_dirs() {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir(temp_dir.path().join("a")).unwrap();
        let nested_path = temp_dir.path().join("a/b/c");

        let mut seen = Vec::new();
        let dir_fd = create_dir_all_safe(&nested_path, 0o755, |p| {
            seen.push(p.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert!(dir_fd.as_raw_fd() >= 0);
        assert!(nested_path.is_dir());
        assert_eq!(seen, [temp_dir.path().join("a/b"), nested_path]);
    }

    #[test]
    #[cfg(any(has_o_path, has_o_search))]
    fn test_open_anchor_in_write_only_dir() {
        use std::os::unix::fs::PermissionsExt;

        if Uid::effective().is_root() {
            // root ignores the permission bits this test depends on
            return;
        }
        let temp_dir = TempDir::new().unwrap();
        let write_only = temp_dir.path().join("wx");
        fs::create_dir(&write_only).unwrap();
        fs::set_permissions(&write_only, fs::Permissions::from_mode(0o300)).unwrap();

        // Creating entries needs write and execute, not read.
        let dir_fd = DirFd::open_anchor(&write_only).unwrap();
        dir_fd.mkdir_at(OsStr::new("sub"), 0o755).unwrap();
        dir_fd.open_file_at(OsStr::new("file")).unwrap();

        fs::set_permissions(&write_only, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(write_only.join("sub").is_dir());
        assert!(write_only.join("file").is_file());
    }

    #[test]
    #[cfg(any(has_o_path, has_o_search))]
    fn test_open_search_only_keeps_its_own_error() {
        // If the path changes after the readable open was denied, report what
        // the search-only open found, not the earlier EACCES.
        let temp_dir = TempDir::new().unwrap();
        let missing = temp_dir.path().join("missing");
        let looping = temp_dir.path().join("loop");
        symlink(&looping, &looping).unwrap();
        let file = temp_dir.path().join("file");
        fs::write(&file, "").unwrap();

        for (path, errno) in [
            (&missing, libc::ENOENT),
            (&looping, libc::ELOOP),
            (&file, libc::ENOTDIR),
        ] {
            let denied = io::Error::from_raw_os_error(libc::EACCES);
            let err = DirFd::open_search_only(path, denied).err().unwrap();
            assert_eq!(err.raw_os_error(), Some(errno), "{}", path.display());
        }
    }

    #[test]
    fn test_create_dir_all_safe_existing_path() {
        let temp_dir = TempDir::new().unwrap();
        let existing_path = temp_dir.path().join("existing");
        fs::create_dir(&existing_path).unwrap();

        let dir_fd = create_dir_all_safe(&existing_path, 0o755, |_| Ok(())).unwrap();
        assert!(dir_fd.as_raw_fd() >= 0);
    }

    #[test]
    fn test_create_dir_all_safe_follows_symlink() {
        let temp_dir = TempDir::new().unwrap();
        let target_dir = temp_dir.path().join("target");
        fs::create_dir(&target_dir).unwrap();

        // Create a symlink pointing to an existing directory
        let symlink_path = temp_dir.path().join("link");
        symlink(&target_dir, &symlink_path).unwrap();
        assert!(symlink_path.is_symlink());

        // create_dir_all_safe should follow the symlink (GNU coreutils behavior)
        let dir_fd = create_dir_all_safe(&symlink_path, 0o755, |_| Ok(())).unwrap();
        assert!(dir_fd.as_raw_fd() >= 0);

        // Verify the symlink is preserved (not replaced with a real directory)
        assert!(symlink_path.is_symlink());
        assert!(symlink_path.is_dir()); // still resolves to a directory via the symlink
    }

    #[test]
    fn test_create_dir_all_safe_fails_on_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("file");
        fs::write(&file_path, "content").unwrap();

        let result = create_dir_all_safe(&file_path, 0o755, |_| Ok(()));
        assert!(result.is_err());
    }

    #[test]
    fn test_create_dir_all_safe_nested_symlink_in_path() {
        let temp_dir = TempDir::new().unwrap();

        // Create: parent/link -> target
        // Then create: parent/link/subdir
        let parent = temp_dir.path().join("parent");
        let target = temp_dir.path().join("target");
        fs::create_dir(&parent).unwrap();
        fs::create_dir(&target).unwrap();

        let symlink_in_path = parent.join("link");
        symlink(&target, &symlink_in_path).unwrap();

        // Try to create parent/link/subdir - the symlink should be followed (GNU behavior)
        let nested_path = symlink_in_path.join("subdir");
        let dir_fd = create_dir_all_safe(&nested_path, 0o755, |_| Ok(())).unwrap();
        assert!(dir_fd.as_raw_fd() >= 0);

        // The symlink should be preserved, not replaced
        assert!(symlink_in_path.is_symlink());
        assert!(symlink_in_path.is_dir()); // resolves via symlink

        // subdir should have been created inside the real target directory
        assert!(target.join("subdir").exists());
    }

    /// A walk that reopens a parent through ".." must notice that the directory
    /// it descended into was moved elsewhere meanwhile.
    #[test]
    fn test_reopen_parent_refuses_moved_child() {
        let temp_dir = TempDir::new().unwrap();
        let (parent, other) = (
            temp_dir.path().join("parent"),
            temp_dir.path().join("other"),
        );
        fs::create_dir_all(parent.join("child")).unwrap();
        fs::create_dir(&other).unwrap();
        let info = DirFd::open(&parent, SymlinkBehavior::NoFollow)
            .and_then(|dir| dir.metadata())
            .unwrap()
            .file_info();
        let child = DirFd::open(&parent.join("child"), SymlinkBehavior::NoFollow).unwrap();
        assert!(child.reopen_parent(&info).is_ok());

        fs::rename(parent.join("child"), other.join("child")).unwrap();
        let err = child.reopen_parent(&info).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn test_open_subdir_nofollow_fails_on_symlink() {
        let temp_dir = TempDir::new().unwrap();
        let target = temp_dir.path().join("target");
        fs::create_dir(&target).unwrap();

        let link = temp_dir.path().join("link");
        symlink(&target, &link).unwrap();

        let dir_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::Follow).unwrap();

        // With follow_symlinks=true, should succeed
        let result_follow = dir_fd.open_subdir(OsStr::new("link"), SymlinkBehavior::Follow);
        assert!(result_follow.is_ok());

        // With follow_symlinks=false, should fail (ELOOP or ENOTDIR)
        let result_nofollow = dir_fd.open_subdir(OsStr::new("link"), SymlinkBehavior::NoFollow);
        assert!(result_nofollow.is_err());
    }

    /// Verify that `chmod_at` with `NoFollow` does not change the symlink target's mode.
    /// This test demonstrates that the TOCTOU race in recursive chmod is closed:
    /// chmod on a symlink entry should not affect the target file.
    #[test]
    fn test_chmod_at_nofollow_preserves_target_mode() {
        let temp_dir = TempDir::new().unwrap();

        // Create a sentinel file outside the traversal directory
        let sentinel = temp_dir.path().join("sentinel");
        fs::write(&sentinel, "victim").unwrap();
        let sentinel_mode = fs::symlink_metadata(&sentinel).unwrap().mode();

        // Create a subdirectory with a symlink pointing to the sentinel
        let subdir = temp_dir.path().join("subdir");
        fs::create_dir(&subdir).unwrap();
        let link = subdir.join("link");
        symlink(&sentinel, &link).unwrap();

        // Open the subdirectory and chmod the symlink entry with NoFollow
        let dir_fd = DirFd::open(&subdir, SymlinkBehavior::Follow).unwrap();
        let result = dir_fd.chmod_at(OsStr::new("link"), 0o777, SymlinkBehavior::NoFollow);

        // On Linux 6.6+ (fchmodat2), the chmod should succeed without affecting the target.
        // On older kernels, fchmodat with AT_SYMLINK_NOFOLLOW returns EOPNOTSUPP/ENOTSUP,
        // which is acceptable — the important thing is the target is NOT modified.
        if let Ok(()) = result {
            // fchmodat2 succeeded: verify sentinel mode is unchanged
            let new_sentinel_mode = fs::symlink_metadata(&sentinel).unwrap().mode();
            assert_eq!(
                new_sentinel_mode, sentinel_mode,
                "sentinel mode should not change when chmod'ing symlink with NoFollow"
            );
        }
        // If result is Err (EOPNOTSUPP on old kernels), the target is also unchanged,
        // which is the correct behavior — no silent modification.
    }

    #[test]
    fn test_open_nofollow_fails_on_symlink() {
        let temp_dir = TempDir::new().unwrap();
        let target = temp_dir.path().join("target");
        fs::create_dir(&target).unwrap();

        let link = temp_dir.path().join("link");
        symlink(&target, &link).unwrap();

        // With follow_symlinks=true, should succeed
        let result_follow = DirFd::open(&link, SymlinkBehavior::Follow);
        assert!(result_follow.is_ok());

        // With follow_symlinks=false, should fail
        let result_nofollow = DirFd::open(&link, SymlinkBehavior::NoFollow);
        assert!(result_nofollow.is_err());
    }

    #[test]
    fn test_reopen_parent_identity_check() {
        let temp_dir = TempDir::new().unwrap();
        let child = temp_dir.path().join("child");
        fs::create_dir(&child).unwrap();

        let parent_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::NoFollow).unwrap();
        let child_fd = DirFd::open(&child, SymlinkBehavior::NoFollow).unwrap();
        let parent_id = parent_fd.metadata().unwrap().file_info();
        assert!(child_fd.reopen_parent(&parent_id).is_ok());

        let wrong_id = child_fd.metadata().unwrap().file_info();
        match child_fd.reopen_parent(&wrong_id) {
            Err(err) => assert_eq!(err.kind(), io::ErrorKind::NotFound),
            Ok(_) => panic!("expected NotFound on mismatched parent identity"),
        }
    }

    #[test]
    fn test_dir_walker_aborts_when_ancestor_moved() {
        let temp_dir = TempDir::new().unwrap();
        let root = temp_dir.path().join("chain");
        fs::create_dir(&root).unwrap();
        let mut chain = root.clone();
        for i in 0..=OPEN_DIR_FDS + 2 {
            chain.push(format!("d{i}"));
            fs::create_dir(&chain).unwrap();
        }
        let root_fd = DirFd::open(&root, SymlinkBehavior::NoFollow).unwrap();
        let mut walker = DirWalker::new(root_fd, &root);
        let (mut renamed, mut errs, mut entries_after_err) = (false, 0usize, 0usize);
        while let Some(step) = walker.next_step() {
            match step {
                WalkStep::Entry(fd, name, _, depth) => {
                    if errs > 0 {
                        entries_after_err += 1;
                    }
                    if depth == OPEN_DIR_FDS + 2 && !renamed {
                        fs::rename(root.join("d0/d1"), temp_dir.path().join("moved")).unwrap();
                        renamed = true;
                    }
                    if let Ok(sub) = fd.open_subdir(&name, SymlinkBehavior::NoFollow) {
                        walker.push_dir(sub);
                    }
                }
                WalkStep::Error(..) => errs += 1,
                WalkStep::Leave(..) => {}
            }
        }
        assert!(renamed);
        assert_eq!(errs, 1);
        assert_eq!(entries_after_err, 0);
    }

    #[test]
    fn test_dir_walker_leave_dir() {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir(temp_dir.path().join("sub")).unwrap();
        fs::write(temp_dir.path().join("sub/s1"), b"x").unwrap();
        fs::write(temp_dir.path().join("sub/s2"), b"x").unwrap();
        fs::write(temp_dir.path().join("sibling"), b"x").unwrap();

        let fd = DirFd::open(temp_dir.path(), SymlinkBehavior::NoFollow).unwrap();
        let mut walker = DirWalker::new(fd, temp_dir.path());
        let mut visited = Vec::new();
        while let Some(step) = walker.next_step() {
            if let WalkStep::Entry(top_fd, name, _, _) = step {
                visited.push(name.clone());
                if name == "sub" {
                    if let Ok(sub_fd) = top_fd.open_subdir(&name, SymlinkBehavior::NoFollow) {
                        walker.push_dir(sub_fd);
                    }
                } else if name == "s1" || name == "s2" {
                    walker.leave_dir();
                }
            }
        }
        assert!(visited.contains(&OsString::from("sibling")));
        assert_eq!(
            visited.iter().filter(|n| *n == "s1" || *n == "s2").count(),
            1
        );

        let root_fd = DirFd::open(temp_dir.path(), SymlinkBehavior::NoFollow).unwrap();
        let mut root_walker = DirWalker::new(root_fd, temp_dir.path());
        let mut root_seen = 0;
        while let Some(step) = root_walker.next_step() {
            if matches!(step, WalkStep::Entry(..)) {
                root_seen += 1;
                root_walker.leave_dir();
            }
        }
        assert_eq!(root_seen, 1);
    }
}
