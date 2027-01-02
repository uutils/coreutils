// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore TODO canonicalizes direntry pathbuf symlinked IRWXO IRWXG

//! Recursively copy the contents of a directory.
//!
//! See the [`copy_directory`] function for more information.

#[cfg(windows)]
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::convert::identity;
use std::env;
use std::fs::{self, exists};
use std::io;
use std::path::{Component, Path, PathBuf, StripPrefixError};

use crate::CopyProgress;
use uucore::display::Quotable;
use uucore::error::set_exit_code;
use uucore::fs::{
    FileInformation, MissingHandling, ResolveMode, canonicalize, path_ends_with_terminator,
};
use uucore::show;
use uucore::translate;
use walkdir::{DirEntry, WalkDir};

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use crate::set_selinux_context;
use crate::{
    CopyMode, CopyResult, CpError, Options, aligned_ancestors, context_for, copy_attributes,
    copy_file, create_parent_dirs, parents_destination, print_verbose_output,
    set_parent_dirs_attributes,
};

/// Represents a directory that needs permission fixup after copying its contents.
struct DirNeedingPermissions {
    /// Absolute path to the source directory
    source: PathBuf,
    /// Path to the destination directory
    dest: PathBuf,
    /// Whether this directory was freshly created by the copy operation
    was_created: bool,
}

/// Ensure a Windows path starts with a `\\?`.
#[cfg(windows)]
fn adjust_canonicalization(p: &Path) -> Cow<'_, Path> {
    // In some cases, \\? can be missing on some Windows paths.  Add it at the
    // beginning unless the path is prefixed with a device namespace.
    const VERBATIM_PREFIX: &str = r"\\?";
    const DEVICE_NS_PREFIX: &str = r"\\.";

    let has_prefix = p
        .components()
        .next()
        .and_then(|comp| comp.as_os_str().to_str())
        .is_some_and(|p_str| {
            p_str.starts_with(VERBATIM_PREFIX) || p_str.starts_with(DEVICE_NS_PREFIX)
        });

    if has_prefix {
        p.into()
    } else {
        Path::new(VERBATIM_PREFIX).join(p).into()
    }
}

/// Get a descendant path relative to the given parent directory.
///
/// If `root_parent` is `None` (the source is a filesystem root), then
/// this returns the `path` without its drive prefix and root directory,
/// so that joining it to the target does not discard the target.
/// Otherwise, this function strips the parent prefix from the
/// given `path`, leaving only the portion of the path relative to the
/// parent.
fn get_local_to_root_parent(
    path: &Path,
    root_parent: Option<&Path>,
) -> Result<PathBuf, StripPrefixError> {
    match root_parent {
        Some(parent) => {
            // On Windows, some paths are starting with \\?
            // but not always, so, make sure that we are consistent for strip_prefix
            // See https://docs.microsoft.com/en-us/windows/win32/fileio/naming-a-file for more info
            #[cfg(windows)]
            let (path, parent) = (
                adjust_canonicalization(path),
                adjust_canonicalization(parent),
            );
            let path = path.strip_prefix(parent)?;
            Ok(path.to_path_buf())
        }
        None => Ok(path
            .components()
            .filter(|c| !matches!(c, Component::Prefix(_) | Component::RootDir))
            .collect()),
    }
}

/// Given an iterator, return all its items except the last.
fn skip_last<T>(mut iter: impl Iterator<Item = T>) -> impl Iterator<Item = T> {
    let last = iter.next();
    iter.scan(last, Option::replace)
}

/// Paths that are invariant throughout the traversal when copying a directory.
struct Context<'a> {
    /// The current working directory at the time of starting the traversal.
    current_dir: PathBuf,

    /// The base that entry paths are made relative to: the parent of the
    /// source directory, or the source directory itself.
    root_parent: Option<PathBuf>,

    /// The target path to which the directory will be copied.
    target: &'a Path,
}

// True if the path ends with a "." or ".." component (e.g. ".", "dir/.", "..", "dir/../").
fn ends_with_dot_component(path: &Path) -> bool {
    let mut bytes = path.as_os_str().as_encoded_bytes();
    while let [rest @ .., b'/' | b'\\'] = bytes {
        bytes = rest;
    }
    let last = bytes.rsplit(|&b| b == b'/' || b == b'\\').next();
    matches!(last, Some(b"." | b".."))
}

impl<'a> Context<'a> {
    fn new(root: &'a Path, target: &'a Path, no_target_dir: bool) -> io::Result<Self> {
        let current_dir = if root.is_absolute() {
            PathBuf::new()
        } else {
            env::current_dir()?
        };
        let root_path = current_dir.join(root);
        // With `-T` the contents of `root` go directly into `target`, so
        // destination paths are always relative to `root` itself.
        let root_parent = if !no_target_dir && target.exists() && !ends_with_dot_component(root) {
            root_path.parent().map(ToOwned::to_owned)
        } else {
            Some(root_path)
        };
        Ok(Self {
            current_dir,
            root_parent,
            target,
        })
    }
}

/// Data needed to perform a single copy operation while traversing a directory.
///
/// For convenience while traversing a directory, the [`Entry::new`]
/// function allows creating an entry from a [`Context`] and a
/// [`DirEntry`].
///
/// # Examples
///
/// For example, if the source directory structure is `a/b/c`, the
/// target is `d/`, a directory that already exists, and the copy
/// command is `cp -r a/b/c d`, then the overall set of copy
/// operations could be represented as three entries,
///
/// ```rust,ignore
/// let operations = [
///     Entry {
///         source_absolute: "/tmp/a".into(),
///         source_relative: "a".into(),
///         local_to_target: "d/a".into(),
///     }
///     Entry {
///         source_absolute: "/tmp/a/b".into(),
///         source_relative: "a/b".into(),
///         local_to_target: "d/a/b".into(),
///     }
///     Entry {
///         source_absolute: "/tmp/a/b/c".into(),
///         source_relative: "a/b/c".into(),
///         local_to_target: "d/a/b/c".into(),
///     }
/// ];
/// ```
struct Entry {
    /// The absolute path to file or directory to copy.
    source_absolute: PathBuf,

    /// The relative path to file or directory to copy.
    source_relative: PathBuf,

    /// The path to the destination, relative to the target.
    local_to_target: PathBuf,
}

impl Entry {
    fn new<A: AsRef<Path>>(
        context: &Context,
        source: A,
        no_target_dir: bool,
    ) -> Result<Self, StripPrefixError> {
        let source = source.as_ref();
        let source_relative = source.to_path_buf();
        let source_absolute = context.current_dir.join(&source_relative);
        let descendant =
            get_local_to_root_parent(&source_absolute, context.root_parent.as_deref())?;
        if no_target_dir
            && path_ends_with_terminator(context.target)
            && source.is_dir()
            && !exists(context.target).is_ok_and(identity)
            && let Err(e) = fs::create_dir_all(context.target)
        {
            eprintln!(
                "{}",
                translate!("cp-error-failed-to-create-directory", "error" => e)
            );
        }

        // `join("")` adds a separator that makes `copy_direntry` look through a
        // symlinked target; only `src/.` or `src/..` without `-T` keeps it, to copy into it.
        let local_to_target = if descendant.as_os_str().is_empty()
            && (no_target_dir
                || !context
                    .root_parent
                    .as_deref()
                    .is_some_and(ends_with_dot_component))
        {
            context.target.to_path_buf()
        } else {
            context.target.join(descendant)
        };
        Ok(Self {
            source_absolute,
            source_relative,
            local_to_target,
        })
    }
}

/// The directory that `dest` is in.
fn dest_parent(dest: &Path) -> PathBuf {
    // `join("..")` doesn't work for `\\?\` paths on Windows.
    dest.parent().unwrap_or(Path::new("")).join(".")
}

/// Copy a single entry during a directory traversal.
///
/// # Returns
///
/// Returns `Ok(true)` if this function created a new directory, `Ok(false)` otherwise.
/// This information is used to determine whether default directory permissions should
/// be preserved during attribute copying.
#[allow(clippy::too_many_arguments)]
fn copy_direntry(
    progress_bar: Option<&CopyProgress>,
    entry: &Entry,
    source_is_symlink: bool,
    source_is_dir: bool,
    options: &Options,
    symlinked_files: &mut HashSet<FileInformation>,
    preserve_hard_links: bool,
    copied_destinations: &HashSet<PathBuf>,
    copied_files: &mut HashMap<FileInformation, PathBuf>,
    created_parent_dirs: &mut HashSet<PathBuf>,
) -> CopyResult<bool> {
    if source_is_dir {
        // `exists()` resolves symlinks, so a destination entry that is itself
        // a symlink to a directory would look like an already-existing
        // directory and be descended into -- writing the source subtree
        // through the link and out of the destination tree. GNU refuses this
        // ("cannot overwrite non-directory ... with directory"), so treat a
        // symlink at the destination as the non-directory it is.
        let dest = &entry.local_to_target;
        let dest_metadata = dest.symlink_metadata();
        if dest_metadata.as_ref().is_ok_and(|dest| !dest.is_dir()) {
            return Err(CpError::CannotOverwriteNonDirectory(
                dest.clone(),
                entry.source_relative.clone(),
            ));
        }
        if dest_metadata.is_err() {
            build_dir(dest, false, options, Some(&entry.source_absolute))?;
            if options.verbose {
                print_verbose_output(false, progress_bar, &entry.source_relative, dest, None)?;
            }
            return Ok(true);
        }
    }

    // If the source is not a directory, then we need to copy the file.
    if !source_is_dir
        && let Err(err) = copy_file(
            progress_bar,
            &entry.source_relative,
            entry.local_to_target.as_path(),
            options,
            symlinked_files,
            copied_destinations,
            copied_files,
            created_parent_dirs,
            false,
        )
    {
        // A file left alone by --no-clobber, --update=none or a declined prompt
        // does not stop the traversal, and is not a failure.
        if matches!(err, CpError::Skipped) {
            return Ok(false);
        }
        if preserve_hard_links {
            if !source_is_symlink {
                return Err(err);
            }
            // silent the error with a symlink
            // In case we do --archive, we might copy the symlink
            // before the file itself
        } else {
            // At this point, `path` is just a plain old file.
            // Terminate this function immediately if there is any
            // kind of error *except* a "permission denied" error.
            //
            // TODO What other kinds of errors, if any, should
            // cause us to continue walking the directory?
            match err {
                CpError::SourceOpenError(e, _) if e.kind() == io::ErrorKind::PermissionDenied => {
                    show!(CpError::CannotOpenForReading(entry.source_relative.clone()));
                }
                CpError::IoErrContext(ref e, _) if e.kind() == io::ErrorKind::PermissionDenied => {
                    crate::show_error_if_needed(&err);
                    set_exit_code(crate::EXIT_ERR);
                }
                e => return Err(e),
            }
        }
    }

    // In any other case, there is nothing to do, so we just return to
    // continue the traversal.
    Ok(false)
}

/// Read the contents of the directory `root` and recursively copy the
/// contents to `target`.
///
/// Any errors encountered copying files in the tree will be logged but
/// will not cause a short-circuit.
#[allow(clippy::too_many_arguments)]
pub(crate) fn copy_directory(
    progress_bar: Option<&CopyProgress>,
    root: &Path,
    target: &Path,
    options: &Options,
    symlinked_files: &mut HashSet<FileInformation>,
    copied_destinations: &HashSet<PathBuf>,
    copied_files: &mut HashMap<FileInformation, PathBuf>,
    created_parent_dirs: &mut HashSet<PathBuf>,
    new_dirs: &mut HashSet<FileInformation>,
    source_in_command_line: bool,
) -> CopyResult<()> {
    // if no-dereference is enabled and this is a symlink, copy it as a file
    if !options.dereference(source_in_command_line) && root.is_symlink() {
        return copy_file(
            progress_bar,
            root,
            target,
            options,
            symlinked_files,
            copied_destinations,
            copied_files,
            created_parent_dirs,
            source_in_command_line,
        );
    }

    if !options.recursive {
        return Err(translate!("cp-error-omitting-directory", "dir" => root.quote()).into());
    }

    // check if root is a prefix of target
    if path_has_prefix(target, root)? {
        let dest_name = root.file_name().unwrap_or(root.as_os_str());
        return Err(translate!("cp-error-cannot-copy-directory-into-itself", "source" => root.quote(), "dest" => target.join(dest_name).quote())
        .into());
    }

    // A directory cannot take the place of a file, nor of a symlink that
    // does not lead to a directory: a dangling one would be followed and
    // its target created.
    if target.symlink_metadata().is_ok() && !target.is_dir() {
        return Err(CpError::CannotOverwriteNonDirectory(
            target.to_path_buf(),
            root.to_path_buf(),
        ));
    }

    // If in `--parents` mode, create all the necessary ancestor directories.
    //
    // For example, if the command is `cp --parents a/b/c d`, that
    // means we need to copy the two ancestor directories first:
    //
    // a -> d/a
    // a/b -> d/a/b
    //
    let parents_dest = options
        .parents
        .then(|| parents_destination(root, target))
        .transpose()?;
    let mut parent_dirs = Vec::new();
    let target_dir = target;
    let mut copy_tree = || -> CopyResult<()> {
        let tmp = match (parents_dest.as_ref(), root.parent()) {
            (Some(parents_dest), Some(_)) => {
                create_parent_dirs(root, parents_dest, options, &mut parent_dirs)?;
                if root
                    .components()
                    .next_back()
                    .is_some_and(|component| matches!(component, Component::ParentDir))
                {
                    build_dir(parents_dest, false, options, Some(root))?;
                }
                if options.verbose {
                    // For example, if copying file `a/b/c` and its parents
                    // to directory `d/`, then print
                    //
                    //     'a' -> 'd/a'
                    //     'a/b' -> 'd/a/b'
                    //
                    for (x, y) in aligned_ancestors(root, parents_dest) {
                        println!("{}", context_for(x, y));
                    }
                }
                if ends_with_dot_component(root) {
                    // For `src/.`, copy its contents under `dest/src/.`. The final
                    // `.` requires `dest/src` to resolve to a directory and keeps
                    // `/.` in the destination paths printed by `--verbose`.
                    parents_dest.join(".")
                } else {
                    parents_dest.parent().unwrap_or(target).to_path_buf()
                }
            }
            _ => target.to_path_buf(),
        };
        let target = tmp.as_path();

        let preserve_hard_links = options.preserve_hard_links();

        // Collect some paths here that are invariant during the traversal
        // of the given directory, like the current working directory and
        // the target directory.
        let context = match Context::new(root, target, options.no_target_dir) {
            Ok(c) => c,
            Err(e) => {
                return Err(translate!("cp-error-failed-get-current-dir", "error" => e).into());
            }
        };

        // The directory we were in during the previous iteration
        let mut last_iter: Option<DirEntry> = None;

        // The directories that the current one and its parents are copied to, and if they are new.
        // If a new one is also inside of `root`, e.g. through a bind mount, only its identity
        // shows that.
        let mut dest_dirs: Vec<(Option<FileInformation>, bool)> = Vec::new();
        let mut root_dest = PathBuf::new();
        // Some file systems (btrfs, NTFS) don't list the new directory if it gets created
        // while they list its parent. Then only the parent shows that it's inside of `root`.
        let mut root_dest_parent = None;
        let mut copies_dest_parent = false;
        let show_into_itself = |root_dest: &Path| {
            show!(CpError::from(
                translate!("cp-error-cannot-copy-directory-into-itself", "source" => root.quote(), "dest" => root_dest.quote())
            ));
        };

        // With `-x`, the walker doesn't enter a directory on another file system.
        // `skip_current_dir` would then skip the rest of its parent.
        let only_device = options
            .one_file_system
            .then(|| FileInformation::from_path(root, true).ok())
            .flatten()
            .map(|info| info.dev());
        let is_entered =
            |info: &FileInformation| only_device.is_none_or(|device| device == info.dev());

        // Keep track of all directories we've created that need permission fixes
        let mut dirs_needing_permissions: Vec<DirNeedingPermissions> = Vec::new();

        // Traverse the contents of the directory, copying each one.
        let mut walker = WalkDir::new(root)
            .same_file_system(options.one_file_system)
            .follow_links(options.dereference)
            .into_iter();
        while let Some(direntry_result) = walker.next() {
            match direntry_result {
                Ok(direntry) => {
                    let direntry_type = direntry.file_type();
                    let direntry_path = direntry.path();
                    let (entry_is_symlink, entry_is_dir_no_follow) =
                        match direntry_path.symlink_metadata() {
                            Ok(metadata) => {
                                let file_type = metadata.file_type();
                                (file_type.is_symlink(), file_type.is_dir())
                            }
                            Err(_) => (direntry_type.is_symlink(), direntry_type.is_dir()),
                        };
                    let follow =
                        options.dereference(source_in_command_line && direntry.depth() == 0);
                    let followed_dir_symlink = entry_is_symlink && follow && direntry_path.is_dir();
                    let source_is_dir = entry_is_dir_no_follow || followed_dir_symlink;
                    let mut entry = Entry::new(&context, direntry_path, options.no_target_dir)?;
                    if followed_dir_symlink {
                        entry.source_absolute = canonicalize(
                            direntry_path,
                            MissingHandling::Normal,
                            ResolveMode::Physical,
                        )?;
                    }

                    let mut source_info = None;
                    if source_is_dir {
                        source_info = FileInformation::from_path(direntry_path, true)
                            .ok()
                            .filter(is_entered);
                        dest_dirs.truncate(direntry.depth());
                        // In the target, the finished copies must not be copied again, either.
                        let is_dest = |path: &Path| {
                            FileInformation::from_path(path, true).is_ok_and(|info| {
                                let is_info = |dir: &Option<FileInformation>| {
                                    dir.as_ref().is_some_and(|dir| *dir == info)
                                };
                                dest_dirs.iter().any(|(dir, _)| is_info(dir))
                                    || is_info(&FileInformation::from_path(target_dir, true).ok())
                            })
                        };
                        if source_info.as_ref().is_some_and(|info| {
                            dest_dirs
                                .iter()
                                .any(|(dir, is_new)| *is_new && dir.as_ref() == Some(info))
                                || new_dirs.contains(info)
                                    && direntry_path
                                        .ancestors()
                                        .skip(1)
                                        .take(direntry.depth())
                                        .any(is_dest)
                        }) {
                            show_into_itself(&root_dest);
                            copies_dest_parent = false;
                            walker.skip_current_dir();
                            continue;
                        }
                    }

                    let created = match copy_direntry(
                        progress_bar,
                        &entry,
                        entry_is_symlink,
                        source_is_dir,
                        options,
                        symlinked_files,
                        preserve_hard_links,
                        copied_destinations,
                        copied_files,
                        created_parent_dirs,
                    ) {
                        Ok(created) => created,
                        // The subtree has nowhere to go: report it, leave what is
                        // there alone, and go on with the next entry, as GNU does.
                        Err(err @ CpError::CannotOverwriteNonDirectory(..)) => {
                            show!(err);
                            if only_device.is_none()
                                || FileInformation::from_path(direntry_path, true)
                                    .is_ok_and(|source| is_entered(&source))
                            {
                                walker.skip_current_dir();
                            }
                            continue;
                        }
                        Err(err) => return Err(err),
                    };

                    if source_is_dir {
                        if direntry.depth() == 0 {
                            root_dest.clone_from(&entry.local_to_target);
                            root_dest_parent =
                                FileInformation::from_path(dest_parent(&root_dest), true)
                                    .ok()
                                    .filter(|parent| created && parent.has_id());
                        }
                        let dest_parent =
                            dest_dirs.last().map_or(&root_dest_parent, |(dir, _)| dir);
                        copies_dest_parent |= source_info.is_some()
                            && (source_info == root_dest_parent
                                || created && source_info == *dest_parent);
                        let dest = FileInformation::from_path(&entry.local_to_target, true)
                            .ok()
                            .filter(FileInformation::has_id);
                        // Without `-L`, the walker only gets into a new directory from the topmost
                        // new one, so remembering that is enough and saves memory.
                        let is_topmost = !dest_dirs.last().is_some_and(|(_, is_new)| *is_new);
                        if created && (is_topmost || options.dereference) {
                            new_dirs.extend(dest.clone());
                        }
                        dest_dirs.push((dest, created));
                    }

                    // We omit certain permissions when creating directories
                    // to prevent other users from accessing them before they're done.
                    // We thus need to fix the permissions of each directory we copy
                    // once it's contents are ready.
                    // This "fixup" is implemented here in a memory-efficient manner.
                    //
                    // We detect iterations where we "walk up" the directory tree,
                    // and fix permissions on all the directories we exited.
                    // (Note that there can be more than one! We might step out of
                    // `./a/b/c` into `./a/`, in which case we'll need to fix the
                    // permissions of both `./a/b/c` and `./a/b`, in that order.)
                    if source_is_dir {
                        // For --link mode, copy attributes immediately to avoid O(n) memory
                        if options.copy_mode == CopyMode::Link {
                            copy_attributes(
                                &entry.source_absolute,
                                &entry.local_to_target,
                                &options.attributes,
                                false,
                                options.set_selinux_context,
                            )?;
                            continue;
                        }
                        // Add this directory to our list for permission fixing later
                        dirs_needing_permissions.push(DirNeedingPermissions {
                            source: entry.source_absolute.clone(),
                            dest: entry.local_to_target.clone(),
                            was_created: created,
                        });

                        // If true, last_iter is not a parent of this iter.
                        // The means we just exited a directory.
                        let went_up = if let Some(last_iter) = &last_iter {
                            last_iter.path().strip_prefix(direntry_path).is_ok()
                        } else {
                            false
                        };

                        if went_up {
                            // Compute the "difference" between `last_iter` and `direntry`.
                            // For example, if...
                            // - last_iter = `a/b/c/d`
                            // - direntry = `a/b`
                            // then diff = `c/d`
                            //
                            // All the unwraps() here are unreachable.
                            let last_iter = last_iter.as_ref().unwrap();
                            let diff = last_iter.path().strip_prefix(direntry_path).unwrap();

                            // Fix permissions for every entry in `diff`, inside-out.
                            // We skip the last directory (which will be `.`) because
                            // its permissions will be fixed when we walk _out_ of it.
                            // (at this point, we might not be done copying `.`!)
                            for p in skip_last(diff.ancestors()) {
                                let src = direntry_path.join(p);
                                let entry = Entry::new(&context, &src, options.no_target_dir)?;

                                copy_attributes(
                                    &entry.source_absolute,
                                    &entry.local_to_target,
                                    &options.attributes,
                                    false,
                                    options.set_selinux_context,
                                )?;
                            }
                        }

                        last_iter = Some(direntry);
                    }
                }

                // Print an error message, but continue traversing the directory.
                Err(e) => show!(CpError::WalkDirErr(e)),
            }
        }

        if copies_dest_parent {
            show_into_itself(&root_dest);
        }

        // Fix permissions for all directories we created
        // This ensures that even sibling directories get their permissions fixed
        for dir in dirs_needing_permissions {
            copy_attributes(
                &dir.source,
                &dir.dest,
                &options.attributes,
                dir.was_created,
                options.set_selinux_context,
            )?;

            #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
            if options.set_selinux_context {
                set_selinux_context(&dir.dest, options.context.as_ref())?;
            }
        }

        Ok(())
    };
    let result = copy_tree();

    // Even after a failed copy, so that no `--parents` directory stays owner-only.
    let fixed = set_parent_dirs_attributes(&parent_dirs, options);
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    let fixed = fixed.and_then(|()| {
        if !options.set_selinux_context {
            return Ok(());
        }
        parent_dirs
            .iter()
            .try_for_each(|&(_, dst, _)| set_selinux_context(dst, options.context.as_ref()))
    });
    result.and(fixed)
}

/// Decide whether the second path is a prefix of the first.
///
/// This function canonicalizes the paths via
/// [`fs::canonicalize`] before comparing.
///
/// # Errors
///
/// If there is an error determining the canonical, absolute form of
/// either path.
///
/// # Examples
///
/// ```rust,ignore
/// assert!(path_has_prefix(Path::new("/usr/bin"), Path::new("/usr")))
/// assert!(!path_has_prefix(Path::new("/usr"), Path::new("/usr/bin")))
/// assert!(!path_has_prefix(Path::new("/usr/bin"), Path::new("/var/log")))
/// ```
pub fn path_has_prefix(p1: &Path, p2: &Path) -> io::Result<bool> {
    // The target is often not created yet, and its parents may be missing too.
    let pathbuf1 = canonicalize(p1, MissingHandling::Missing, ResolveMode::Logical)?;
    let pathbuf2 = canonicalize(p2, MissingHandling::Normal, ResolveMode::Logical)?;

    Ok(pathbuf1.starts_with(pathbuf2))
}

/// Builds a directory at the specified path with the given options.
///
/// # Notes
/// - If `copy_attributes_from` is `Some`, the new directory's attributes will be
///   copied from the provided file. Otherwise, the new directory will have the default
///   attributes for the current user.
/// - This method excludes certain permissions if ownership or special mode bits could
///   potentially change. (See `test_dir_perm_race_with_preserve_mode_and_ownership`)
/// - The `recursive` flag determines whether parent directories should be created
///   if they do not already exist.
// we need to allow unused_variable since `options` might be unused in non unix systems
#[allow(unused_variables)]
fn build_dir(
    path: &Path,
    recursive: bool,
    options: &Options,
    copy_attributes_from: Option<&Path>,
) -> CopyResult<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(recursive);

    // To prevent unauthorized access before the folder is ready,
    // exclude certain permissions if ownership or special mode bits
    // could potentially change.
    #[cfg(unix)]
    {
        use crate::Preserve;
        use std::os::unix::fs::PermissionsExt;

        // we need to allow trivial casts here because some systems like linux have u32 constants in
        // in libc while others don't.
        #[allow(clippy::unnecessary_cast)]
        let mut excluded_perms = if matches!(options.attributes.ownership, Preserve::Yes { .. }) {
            libc::S_IRWXG | libc::S_IRWXO // exclude rwx for group and other
        } else if matches!(options.attributes.mode, Preserve::Yes { .. }) {
            libc::S_IWGRP | libc::S_IWOTH //exclude w for group and other
        } else {
            0
        } as u32;

        let umask = if let (Some(from), Preserve::Yes { .. }) =
            (copy_attributes_from, options.attributes.mode)
        {
            !fs::symlink_metadata(from)?.permissions().mode()
        } else {
            uucore::mode::get_umask()
        };

        excluded_perms |= umask;
        // Always keep the owner write bit so we can copy files into the directory.
        // The correct final permissions are applied afterward by dirs_needing_permissions.
        let mode = (!excluded_perms & 0o777) | 0o200; // mask to permission bits, always keep owner write
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, mode);
    }

    builder.create(path).map_err(|e| {
        CpError::IoErrContext(
            e,
            translate!("cp-error-cannot-create-directory", "path" => path.quote()),
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_local_to_root_parent_without_parent_is_relative() {
        // Copying a filesystem root (`cp -r / dst`, or `cp -r W:/ dst` on
        // Windows) has no parent; the result must not be absolute, or
        // `target.join(..)` would discard the target.
        let local = get_local_to_root_parent(Path::new("/a/b"), None).unwrap();
        assert_eq!(local, Path::new("a").join("b"));
        assert!(local.is_relative());
    }

    #[test]
    #[cfg(windows)]
    fn test_local_to_root_parent_without_parent_drops_drive() {
        let local = get_local_to_root_parent(Path::new("W:/id.dat"), None).unwrap();
        assert_eq!(local, Path::new("id.dat"));
    }
}
