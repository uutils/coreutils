// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) Chmoder cmode fmode fperm fref ugoa RFILE RFILE's fchmod

#![cfg(unix)]

use clap::{Arg, ArgAction, Command};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use uucore::display::Quotable;
use uucore::error::{ExitCode, FromIo, UError, UResult, UUsageError, set_exit_code, strip_errno};
use uucore::fs::{FileInformation, display_permissions_unix, path_is_root_dir};
use uucore::mode;
use uucore::perms::{TraverseSymlinks, configure_symlink_and_recursion};

#[cfg(not(target_os = "redox"))]
use uucore::safe_traversal::{DirFd, SymlinkBehavior};
use uucore::{format_usage, show, show_error};

use uucore::{translate, translate_text};

#[derive(Debug, thiserror::Error)]
enum ChmodError {
    #[error("{}", translate!("perms-cannot-access", "file" => _0.quote(), "error" => strip_errno(_1)))]
    CannotStat(PathBuf, std::io::Error),
    #[error("{}", translate!("chmod-error-reference-stat", "file" => _0.quote(), "error" => strip_errno(_1)))]
    ReferenceStat(PathBuf, std::io::Error),
    #[error("{}", translate!("chmod-error-dangling-symlink", "file" => _0.quote()))]
    DanglingSymlink(PathBuf),
    #[cfg(not(target_os = "redox"))]
    #[error("{}", translate!("chmod-error-cannot-dereference", "file" => _0.quote(), "error" => strip_errno(_1)))]
    CannotDereference(PathBuf, std::io::Error),
    #[error("{}", translate!("chmod-error-no-such-file", "file" => _0.quote()))]
    NoSuchFile(PathBuf),
    #[error("{}", translate!("chmod-error-preserve-root", "file" => _0.quote()))]
    PreserveRoot(PathBuf),
    #[error("{}", translate!("chmod-error-preserve-root-same-as", "file" => _0.quote()))]
    PreserveRootSameAs(PathBuf),
    #[error("{}", translate!("chmod-error-permission-denied", "file" => _0.quote()))]
    PermissionDenied(PathBuf),
    #[error("{}", translate!("chmod-error-cannot-read-directory", "file" => _0.quote(), "err" => strip_errno(_1)))]
    CannotReadDirectory(PathBuf, std::io::Error),
    #[error("{}", translate!("chmod-error-new-permissions", "file" => _0.maybe_quote(), "actual" => _1, "expected" => _2))]
    NewPermissions(PathBuf, String, String),
    #[error("{}", translate!("chmod-error-changing-permissions", "file" => _0.quote(), "err" => strip_errno(_1)))]
    ChangingPermissions(PathBuf, std::io::Error),
    #[cfg(not(target_os = "redox"))]
    #[error("{}", translate!("perms-cannot-access-replaced", "file" => _0.quote()))]
    Replaced(PathBuf),
}

impl UError for ChmodError {}

// Keep a small window of directory descriptors, rather than one per ancestor.
// The operand's descriptor and temporary descriptors are additional to this cache.
// Keep the operand open as the anchor for reopening evicted frames.
#[cfg(not(target_os = "redox"))]
const MAX_CACHED_DIR_FDS: usize = 16;

#[cfg(not(target_os = "redox"))]
struct TraversalFrame {
    name: OsString,
    info: FileInformation,
    entries: std::vec::IntoIter<OsString>,
    fd: Option<DirFd>,
}

#[cfg(not(target_os = "redox"))]
enum DirectoryTarget<'a> {
    Operand,
    Entry {
        parent: &'a DirFd,
        name: &'a std::ffi::OsStr,
        metadata: &'a uucore::safe_traversal::Metadata,
        is_symlink: bool,
    },
}

#[cfg(not(target_os = "redox"))]
impl DirectoryTarget<'_> {
    fn open(&self, path: &Path, follow: SymlinkBehavior) -> std::io::Result<DirFd> {
        match self {
            Self::Operand => DirFd::open(path, follow),
            Self::Entry { parent, name, .. } => parent.open_subdir(name, follow),
        }
    }

    fn is_symlink(&self, path: &Path) -> bool {
        match self {
            Self::Operand => path.is_symlink(),
            Self::Entry { is_symlink, .. } => *is_symlink,
        }
    }
}

// Inherited descriptors or a small process limit can leave less room than the
// cache's upper bound. Release old ancestors and retry only the failed I/O,
// without repeating a permission change that may already have succeeded.
#[cfg(not(target_os = "redox"))]
fn with_fd_retry<T>(
    cache: &mut [TraversalFrame],
    mut operation: impl FnMut() -> std::io::Result<T>,
) -> std::io::Result<T> {
    loop {
        match operation() {
            Err(err) if release_cached_fd(cache, &err) => {}
            result => return result,
        }
    }
}

#[cfg(not(target_os = "redox"))]
fn release_cached_fd(cache: &mut [TraversalFrame], err: &std::io::Error) -> bool {
    if err.raw_os_error() != Some(uucore::libc::EMFILE) {
        return false;
    }
    let Some(frame) = cache.iter_mut().find(|frame| frame.fd.is_some()) else {
        return false;
    };
    frame.fd = None;
    true
}

#[cfg(not(target_os = "redox"))]
fn reopen_directory(
    root_fd: &DirFd,
    frames: &mut [TraversalFrame],
    symlink_behavior: SymlinkBehavior,
    path: &Path,
) -> Result<DirFd, ChmodError> {
    let unreadable = |err| ChmodError::CannotReadDirectory(path.into(), err);
    let (mut fd, anchor) = loop {
        let anchor = frames
            .iter()
            .rposition(|frame| frame.fd.is_some())
            .unwrap_or(0);
        let anchor_fd = frames[anchor].fd.as_ref().unwrap_or(root_fd);
        match anchor_fd.open_subdir(std::ffi::OsStr::new("."), SymlinkBehavior::NoFollow) {
            Err(err) if release_cached_fd(frames, &err) => {}
            result => break (result.map_err(unreadable)?, anchor),
        }
    };
    for index in anchor + 1..frames.len() {
        let (cache, current) = frames.split_at_mut(index);
        let frame = &current[0];
        fd = with_fd_retry(cache, || fd.open_subdir(&frame.name, symlink_behavior))
            .map_err(unreadable)?;
        // A rename or replacement must not redirect a suspended traversal into
        // another directory, even when -L permits following symbolic links.
        let info = FileInformation::from_file(&fd)
            .map_err(|err| ChmodError::CannotStat(path.into(), err))?;
        if info != frame.info {
            return Err(ChmodError::Replaced(path.into()));
        }
    }
    Ok(fd)
}

mod options {
    pub const HELP: &str = "help";
    pub const CHANGES: &str = "changes";
    pub const QUIET: &str = "quiet"; // visible_alias("silent")
    pub const VERBOSE: &str = "verbose";
    pub const NO_PRESERVE_ROOT: &str = "no-preserve-root";
    pub const PRESERVE_ROOT: &str = "preserve-root";
    pub const REFERENCE: &str = "RFILE";
    pub const RECURSIVE: &str = "recursive";
    pub const MODE: &str = "MODE";
    pub const FILE: &str = "FILE";
}

/// Extract negative modes (starting with '-') from the rest of the arguments.
///
/// This is mainly required for GNU compatibility, where "non-positional negative" modes are used
/// as the actual positional MODE. Some examples of these cases are:
/// * "chmod -w -r file", which is the same as "chmod -w,-r file"
/// * "chmod -w file -r", which is the same as "chmod -w,-r file"
///
/// These can currently not be handled by clap.
/// Therefore it might be possible that a pseudo MODE is inserted to pass clap parsing.
/// The pseudo MODE is later replaced by the extracted (and joined) negative modes.
fn extract_negative_modes(args: impl uucore::Args) -> (Option<String>, Vec<OsString>, Vec<usize>) {
    let is_negative_mode = |arg: &OsString| {
        let Some(arg) = arg.to_str() else {
            return false;
        };
        // A mode can also be "-=r", "-+x" or "-,u+x". No option starts with '=', '+' or ',',
        // and a second '-' (a long option) is deliberately not listed.
        arg.len() >= 2
            && arg.starts_with('-')
            && matches!(
                arg.chars().nth(1).unwrap(),
                'r' | 'w' | 'x' | 'X' | 's' | 't' | 'u' | 'g' | 'o' | '=' | '+' | ',' | '0'..='7'
            )
    };

    // we look up the args until "--" is found
    // "-mode" will be extracted into parsed_cmode_vec
    let mut args = args.enumerate();
    let mut parsed_cmode_vec: Vec<OsString> = Vec::new();
    // Where each extracted mode sat in the original argument list, so that a
    // diagnostic can point back at it.
    let mut mode_indices = Vec::new();
    let mut pre_double_hyphen_args = Vec::new();
    let mut tail = Vec::new();
    while let Some((index, arg)) = args.next() {
        if arg == "--" {
            if let Some((_, next)) = args.next() {
                // as there is still something left in the iterator, we previously consumed the "--"
                // -> add it to the args again
                tail.push(OsString::from("--"));
                tail.push(next);
                tail.extend(args.map(|(_, arg)| arg));
            }
            break;
        }
        if is_negative_mode(&arg) {
            mode_indices.push(index);
            parsed_cmode_vec.push(arg);
        } else {
            pre_double_hyphen_args.push(arg);
        }
    }

    let mut clean_args = Vec::new();
    if !parsed_cmode_vec.is_empty() {
        // we need a pseudo cmode for clap, which won't be used later.
        // this is required because clap needs the default "chmod MODE FILE" scheme.
        clean_args.push("w".into());
    }
    clean_args.extend(pre_double_hyphen_args);
    clean_args.extend(tail);

    let parsed_cmode = Some(
        parsed_cmode_vec
            .iter()
            .map(|s| s.to_str().unwrap())
            .collect::<Vec<&str>>()
            .join(","),
    )
    .filter(|s| !s.is_empty());
    (parsed_cmode, clean_args, mode_indices)
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<OsString> = args.skip(1).collect(); // skip binary name
    // Kept for the caret in mode diagnostics, which needs the mode as typed,
    // before `extract_negative_modes` replaces a negative mode by a pseudo one.
    let mode_args = uucore::diagnostics::capture(&args);
    let (parsed_cmode, args, mode_indices) = extract_negative_modes(args.into_iter());
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let changes = matches.get_flag(options::CHANGES);
    let quiet = matches.get_flag(options::QUIET);
    let verbose = matches.get_flag(options::VERBOSE);
    let preserve_root = matches.get_flag(options::PRESERVE_ROOT);
    let fmode = match matches.get_one::<OsString>(options::REFERENCE) {
        Some(fref) => Some(
            fs::metadata(fref)
                .map(|meta| meta.mode() & 0o7777)
                .map_err(|err| ChmodError::ReferenceStat(fref.into(), err))?,
        ),
        None => None,
    };

    let modes = matches.get_one::<String>(options::MODE);
    // Whether the mode reached us as an option-like operand ("chmod -w f") rather than as an
    // ordinary positional operand ("chmod -- -w f"). This decides whether the umask diagnostic
    // below is emitted; see the comment on `option_like_mode`.
    let option_like_mode = parsed_cmode.is_some();
    let cmode = if let Some(parsed_cmode) = parsed_cmode {
        parsed_cmode
    } else {
        modes.unwrap().to_owned() // modes is required
    };
    let mut files: Vec<OsString> = matches
        .get_many::<OsString>(options::FILE)
        .map(|v| v.cloned().collect())
        .unwrap_or_default();
    let cmode = if fmode.is_some() {
        // "--reference" and MODE are mutually exclusive
        // if "--reference" was used MODE needs to be interpreted as another FILE,
        // it is the first FILE, keep the command-line order
        // it wasn't possible to implement this behavior directly with clap
        files.insert(0, OsString::from(cmode));
        None
    } else {
        Some(cmode)
    };

    if files.is_empty() {
        return Err(UUsageError::new(
            1,
            translate!("chmod-error-missing-operand"),
        ));
    }

    let (recursive, dereference, traverse_symlinks) =
        configure_symlink_and_recursion(&matches, TraverseSymlinks::First)?;

    let chmoder = Chmoder {
        changes,
        quiet,
        verbose,
        preserve_root,
        recursive,
        fmode,
        cmode,
        option_like_mode,
        traverse_symlinks,
        dereference,
        #[cfg(not(target_os = "redox"))]
        dereference_in_tree: matches.get_flag(uucore::perms::options::dereference::DEREFERENCE),
        args: mode_args,
        mode_indices,
        write_error: OnceCell::new(),
    };

    let result = chmoder.chmod(&files);
    if let Some(err) = chmoder.write_error.into_inner() {
        show!(err.map_err_context(|| translate!("common-write-error")));
    }
    result
}

pub fn uu_app() -> Command {
    Command::new("chmod")
        .version(uucore::crate_version!())
        .about(translate!("chmod-about"))
        .override_usage(format_usage(&translate!("chmod-usage")))
        .help_template(uucore::localized_help_template("chmod"))
        .args_override_self(true)
        .infer_long_args(true)
        .no_binary_name(true)
        .disable_help_flag(true)
        .after_help(translate!("chmod-after-help"))
        .arg(
            Arg::new(options::HELP)
                .long(options::HELP)
                .help(translate!("chmod-help-print-help"))
                .action(ArgAction::Help),
        )
        .arg(
            Arg::new(options::CHANGES)
                .long(options::CHANGES)
                .short('c')
                .help(translate!("chmod-help-changes"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::QUIET)
                .long(options::QUIET)
                .visible_alias("silent")
                .short('f')
                .help(translate!("chmod-help-quiet"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::VERBOSE)
                .long(options::VERBOSE)
                .short('v')
                .help(translate!("chmod-help-verbose"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::NO_PRESERVE_ROOT)
                .long(options::NO_PRESERVE_ROOT)
                .help(translate!("chmod-help-no-preserve-root"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PRESERVE_ROOT)
                .long(options::PRESERVE_ROOT)
                .help(translate!("chmod-help-preserve-root"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::RECURSIVE)
                .long(options::RECURSIVE)
                .short('R')
                .help(translate!("chmod-help-recursive"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::REFERENCE)
                .long("reference")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .help(translate!("chmod-help-reference")),
        )
        .arg(
            Arg::new(options::MODE).required_unless_present(options::REFERENCE),
            // It would be nice if clap could parse with delimiter, e.g. "g-x,u+x",
            // however .multiple_occurrences(true) cannot be used here because FILE already needs that.
            // Only one positional argument with .multiple_occurrences(true) set is allowed per command
        )
        .arg(
            Arg::new(options::FILE)
                .required_unless_present(options::MODE)
                .action(ArgAction::Append)
                .value_hint(clap::ValueHint::AnyPath)
                .value_parser(clap::value_parser!(OsString)),
        )
        // Add common arguments with chgrp, chown & chmod
        .args(uucore::perms::common_args())
}

struct Chmoder {
    changes: bool,
    quiet: bool,
    verbose: bool,
    preserve_root: bool,
    recursive: bool,
    fmode: Option<u32>,
    cmode: Option<String>,
    /// Set when the mode was given as an option-like operand, e.g. `chmod -w f`, instead of as a
    /// plain positional operand, e.g. `chmod -- -w f`. GNU only reports a mode whose effect was
    /// curtailed by the umask for the first spelling: the second one is unambiguous, so there is
    /// nothing to warn about.
    option_like_mode: bool,
    traverse_symlinks: TraverseSymlinks,
    dereference: bool,
    /// Set when `--dereference` is given: a symlink met while recursing then
    /// has its referent changed too. Dereferencing is otherwise the default
    /// for the operands only.
    #[cfg(not(target_os = "redox"))]
    dereference_in_tree: bool,
    /// The arguments as typed, kept only when a diagnostic may be rendered.
    args: Option<Vec<OsString>>,
    /// Where each extracted negative mode sat in `args`, in the order they
    /// were joined into `cmode`. Empty unless `option_like_mode` is set.
    mode_indices: Vec<usize>,
    /// The first failure to write `-v`/`-c` output, reported once at the end.
    write_error: OnceCell<std::io::Error>,
}

impl Chmoder {
    /// Calculate the new mode based on the current mode and the chmod specification.
    /// Returns (`new_mode`, `naively_expected_new_mode`) for symbolic modes, or (`new_mode`, `new_mode`) for numeric/reference modes.
    fn calculate_new_mode(&self, current_mode: u32, is_dir: bool) -> UResult<(u32, u32)> {
        if let Some(mode) = self.fmode {
            Ok((mode, mode))
        } else {
            let cmode_unwrapped = self.cmode.clone().unwrap();
            let mut new_mode = current_mode;
            let mut naively_expected_new_mode = current_mode;

            // Where the clause being parsed starts inside `cmode_unwrapped`, so
            // that an error can be pointed back at it.
            let mut offset = 0;
            for mode in cmode_unwrapped.split(',') {
                let clause_start = offset;
                offset += mode.len() + 1; // past the clause and its comma

                let result = if mode.chars().any(|c| c.is_ascii_digit()) {
                    mode::parse_numeric(new_mode, mode, is_dir).map(|v| (v, v))
                } else {
                    mode::parse_symbolic(new_mode, mode, mode::get_umask(), is_dir).map(|m| {
                        // calculate the new mode as if umask was 0
                        let naive_mode =
                            mode::parse_symbolic(naively_expected_new_mode, mode, 0, is_dir)
                                .unwrap(); // we know that mode must be valid, so this cannot fail
                        (m, naive_mode)
                    })
                };

                match result {
                    Ok((mode, naive_mode)) => {
                        new_mode = mode;
                        naively_expected_new_mode = naive_mode;
                    }
                    Err(error) => {
                        if self.quiet {
                            return Err(ExitCode::new(1));
                        }
                        if let Some(args) = &self.args
                            && let Some((index, operand, offset)) =
                                self.locate_clause(args, &cmode_unwrapped, clause_start)
                            && error.render_at(args, index, &operand, offset, &error.to_string())
                        {
                            // The diagnostic is already on stderr; exit quietly.
                            return Err(ExitCode::new(1));
                        }
                        // As GNU: name the whole mode, whichever clause failed.
                        return Err(UUsageError::new(
                            1,
                            translate!("chmod-error-invalid-mode-operand", "operand" => cmode_unwrapped.quote()),
                        ));
                    }
                }
            }
            Ok((new_mode, naively_expected_new_mode))
        }
    }

    /// Map `clause_start` — an offset into `cmode`, the joined mode string —
    /// back to the argument the failing clause came from.
    ///
    /// Returns the argument's index in `args`, the mode text that argument
    /// carries, and the clause's offset inside that text. A mode given as a
    /// plain positional is its own argument; extracted negative modes
    /// (`chmod -w -x f`) were joined with commas, so the offset is walked back
    /// through the recorded [`Chmoder::mode_indices`].
    fn locate_clause(
        &self,
        args: &[OsString],
        cmode: &str,
        clause_start: usize,
    ) -> Option<(usize, String, usize)> {
        if !self.option_like_mode {
            let index = args.iter().position(|arg| arg == cmode)?;
            return Some((index, cmode.to_string(), clause_start));
        }
        let mut start = 0;
        for &index in &self.mode_indices {
            let element = args.get(index)?.to_str()?;
            // The `+ 1` is the comma the join put after this element.
            if clause_start < start + element.len() + 1 {
                return Some((index, element.to_string(), clause_start - start));
            }
            start += element.len() + 1;
        }
        None
    }

    /// Report permission changes based on verbose and changes flags
    fn report_permission_change(&self, file_path: &Path, old_mode: u32, new_mode: u32) {
        if self.verbose || self.changes {
            let current_permissions = display_permissions_unix(old_mode, false);
            let new_permissions = display_permissions_unix(new_mode, false);

            if new_mode != old_mode {
                self.print(format_args!(
                    "mode of {} changed from {old_mode:04o} ({current_permissions}) to {new_mode:04o} ({new_permissions})",
                    file_path.quote(),
                ));
            } else if self.verbose {
                self.print(format_args!(
                    "mode of {} retained as {old_mode:04o} ({current_permissions})",
                    file_path.quote(),
                ));
            }
        }
    }

    /// Report when the umask kept bits a bare mode like -w asked to drop
    fn report_umask_conflict(&self, file: &Path, new_mode: u32, naively_expected_new_mode: u32) {
        // A bare mode such as `-w` is umask-relative, so the umask can keep permissions that
        // the user asked to drop. GNU reports that as an error, but only when the mode was
        // written in the option-like form (`chmod -w f`), where it doubles as a hint that the
        // argument was consumed as a mode. After `--` the operand is unambiguous and GNU stays
        // silent, so the diagnostic is suppressed here too.
        if self.fmode.is_none()
            && self.option_like_mode
            && (new_mode & !naively_expected_new_mode) != 0
        {
            // Shown even under `-f`, as GNU does: it is about the mode as
            // typed, not about this file.
            show!(ChmodError::NewPermissions(
                file.into(),
                display_permissions_unix(new_mode, false),
                display_permissions_unix(naively_expected_new_mode, false),
            ));
        }
    }

    /// Report a failure met on one file.
    ///
    /// The remaining operands, and the rest of a tree under `-R`, are still
    /// processed after a failure, so each one is reported where it happens
    /// rather than returned, which would keep only one of them. `-f` hides
    /// the message; the failure still decides the exit status, as in GNU.
    fn report_failure(&self, error: Box<dyn UError>) {
        if !self.quiet {
            show_error!("{error}");
        }
        set_exit_code(error.code());
    }

    /// Report a directory whose entries cannot be listed. Its own mode was
    /// changed before the attempt, so with `-v` GNU also says that the
    /// subtree was left alone.
    fn report_unreadable_dir(&self, path: &Path, err: std::io::Error) {
        self.report_failure(ChmodError::CannotReadDirectory(path.into(), err).into());
        self.report_not_accessed(path);
    }

    /// With --verbose, GNU follows a failure to stat or read FILE with
    /// "'FILE' could not be accessed" on stdout, even with --quiet.
    fn report_not_accessed(&self, path: &Path) {
        if self.verbose {
            self.print(translate!("chmod-verbose-could-not-be-accessed", "file" => path.quote()));
        }
    }

    fn print_neither_changed(&self, file: &Path) {
        self.print(translate!("chmod-verbose-neither-changed", "file" => file.quote()));
    }

    /// Print one line of `-v`/`-c` output.
    ///
    /// A failed write does not stop the run: the modes are still changed, as
    /// in GNU. The first error is kept and reported once at the end, and
    /// nothing more is printed after it.
    fn print(&self, message: impl std::fmt::Display) {
        if self.write_error.get().is_none() {
            // One write per line, so a failure leaves nothing buffered for
            // the flush at exit to fail on again.
            if let Err(err) = std::io::stdout().write_all(format!("{message}\n").as_bytes()) {
                let _ = self.write_error.set(err);
            }
        }
    }

    fn chmod(&self, files: &[OsString]) -> UResult<()> {
        // Whether the mode parses does not depend on the file, so check it
        // once before any file is touched: a bad mode is reported once and
        // changes nothing, as in GNU.
        self.calculate_new_mode(0, false)?;

        for filename in files {
            let file = Path::new(filename);
            // A symlink that is not dereferenced is left alone with its referent,
            // even when it dangles; -H or -L still lead -R into its directory.
            if !self.dereference
                && file.is_symlink()
                && (self.traverse_symlinks == TraverseSymlinks::None || !file.is_dir())
            {
                if self.verbose {
                    self.print_neither_changed(file);
                }
                continue;
            }
            // `Path::exists()` returns `false` when the path's metadata cannot be
            // read at all (for example a parent directory without search
            // permission), which made chmod misreport an existing but
            // inaccessible file as "No such file or directory". Use
            // `try_exists()` so a permission error is surfaced as such, matching
            // GNU (issue #9789).
            match file.try_exists() {
                Ok(false) => {
                    if file.is_symlink() {
                        if !self.quiet {
                            show!(ChmodError::DanglingSymlink(filename.into()));
                            set_exit_code(1);
                        }
                    } else if !self.quiet {
                        show!(ChmodError::NoSuchFile(filename.into()));
                    }
                    self.report_not_accessed(file);
                    // GNU exits with exit code 1 even if -q or --quiet are passed
                    // So we set the exit code, because it hasn't been set yet if `self.quiet` is true.
                    set_exit_code(1);
                    continue;
                }
                Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                    if !self.quiet {
                        show!(ChmodError::PermissionDenied(filename.into()));
                    }
                    self.report_not_accessed(file);
                    set_exit_code(1);
                    continue;
                }
                // Present, or an unexpected error that the chmod attempt below
                // will surface with a precise message.
                Ok(true) | Err(_) => {}
            }
            if self.recursive && self.preserve_root && Self::is_root(file) {
                // Name the operand the user gave: with a bind mount of "/" it is
                // not spelled "/", so say which path it is the same as.
                return Err(if file.as_os_str() == "/" {
                    ChmodError::PreserveRoot("/".into())
                } else {
                    ChmodError::PreserveRootSameAs(file.into())
                }
                .into());
            }
            if self.recursive {
                let mut ancestors = HashSet::new();
                self.walk_dir_with_context(file, true, &mut ancestors);
            } else if let Err(err) = self.chmod_file(file) {
                self.report_failure(err);
            }
        }
        Ok(())
    }

    /// Whether `file` is `/`, by `(st_dev, st_ino)` rather than by name, so a
    /// bind mount of `/` cannot slip past `--preserve-root` (as GNU does).
    fn is_root(file: impl AsRef<Path>) -> bool {
        path_is_root_dir(file, true)
    }

    /// `--preserve-root` guard re-checked at every descent: a symlink to `/`
    /// (under `-L`) or a bind mount of `/` met inside the tree is still `/`, so
    /// the operand-only check is not enough. GNU re-checks every entry too.
    fn descends_into_root(&self, path: &Path) -> bool {
        self.preserve_root && Self::is_root(path)
    }

    // Non-safe traversal implementation for platforms without safe_traversal support
    #[cfg(target_os = "redox")]
    fn walk_dir_with_context(
        &self,
        file_path: &Path,
        is_command_line_arg: bool,
        ancestors: &mut HashSet<FileInformation>,
    ) {
        // Skip (and diagnose) an entry that is '/' (a symlink to it, or a bind
        // mount) before touching it.
        if self.descends_into_root(file_path) {
            show!(ChmodError::PreserveRootSameAs(file_path.into()));
            return;
        }

        if let Err(err) = self.chmod_file(file_path) {
            self.report_failure(err);
        }

        // Determine whether to traverse symlinks based on context and traversal mode
        let should_follow_symlink = match self.traverse_symlinks {
            TraverseSymlinks::All => true,
            TraverseSymlinks::First => is_command_line_arg, // Only follow symlinks that are command line args
            TraverseSymlinks::None => false,
        };

        // If the path is a directory (or we should follow symlinks), recurse into it
        if (!file_path.is_symlink() || should_follow_symlink) && file_path.is_dir() {
            let entries = match file_path.read_dir() {
                Ok(entries) => entries,
                Err(err) => {
                    self.report_unreadable_dir(file_path, err);
                    return;
                }
            };

            // Cycle detection: identify this directory by its target's inode (resolved
            // via dereference=true) once, and reuse it for the backtrack below so we
            // don't stat the same directory twice. If it's already on the current path,
            // it's a cycle.
            let dir_info = FileInformation::from_path(file_path, true).ok();
            if let Some(info) = &dir_info
                && !ancestors.insert(info.clone())
            {
                return;
            }

            // We buffer all paths in this dir to not keep too many fd's open during recursion
            let mut paths_in_this_dir = Vec::new();

            for dir_entry in entries {
                match dir_entry {
                    Ok(entry) => paths_in_this_dir.push(entry.path()),
                    Err(err) => self.report_failure(err.into()),
                }
            }
            for path in paths_in_this_dir {
                self.walk_dir_with_context(path.as_path(), false, ancestors);
            }

            // Backtrack: remove this directory from ancestors so sibling subtrees
            // are not falsely treated as cycles.
            if let Some(info) = dir_info {
                ancestors.remove(&info);
            }
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn walk_dir_with_context(
        &self,
        file_path: &Path,
        is_command_line_arg: bool,
        ancestors: &mut HashSet<FileInformation>,
    ) {
        // Skip (and diagnose) an entry that is '/' (a symlink to it, or a bind
        // mount) before touching it.
        if self.descends_into_root(file_path) {
            show!(ChmodError::PreserveRootSameAs(file_path.into()));
            return;
        }

        // Determine whether to traverse symlinks based on context and traversal mode
        let should_follow_symlink = match self.traverse_symlinks {
            TraverseSymlinks::All => true,
            TraverseSymlinks::First => is_command_line_arg, // Only follow symlinks that are command line args
            TraverseSymlinks::None => false,
        };

        let descend = (!file_path.is_symlink() || should_follow_symlink) && file_path.is_dir();
        if !descend {
            if let Err(err) = self.chmod_file(file_path) {
                self.report_failure(err);
            }
            return;
        }

        if let Some(dir_fd) = self.chmod_and_open_directory(
            file_path,
            &DirectoryTarget::Operand,
            should_follow_symlink.into(),
            &mut [],
        ) {
            self.safe_traverse_dir(&dir_fd, file_path, ancestors);
        }
    }

    /// Pin a directory while changing its mode, then reopen it for descent so
    /// the new permissions decide whether its entries can be read. The reopened
    /// descriptor must still identify the directory whose mode was changed.
    #[cfg(not(target_os = "redox"))]
    fn chmod_and_open_directory(
        &self,
        file_path: &Path,
        target: &DirectoryTarget<'_>,
        follow: SymlinkBehavior,
        cache: &mut [TraversalFrame],
    ) -> Option<DirFd> {
        // A followed directory is pinned before changing it. A link under -h,
        // or a directory that does not open yet, is handled by name.
        let pinned = if !target.is_symlink(file_path) || self.dereference {
            match with_fd_retry(cache, || target.open(file_path, follow))
                .and_then(|dir_fd| Ok((dir_fd.metadata()?, dir_fd)))
            {
                Ok(pinned) => Some(pinned),
                Err(e)
                    if matches!(
                        e.raw_os_error(),
                        Some(uucore::libc::EACCES | uucore::libc::EPERM | uucore::libc::EMFILE)
                    ) =>
                {
                    None
                }
                // Other errors, such as the name now leading to a file or a symlink,
                // leave it alone rather than change whatever is there by path.
                Err(e) => {
                    self.report_failure(ChmodError::CannotStat(file_path.into(), e).into());
                    self.report_not_accessed(file_path);
                    return None;
                }
            }
        } else {
            None
        };
        // The descriptor is closed once the mode is changed, keeping only the
        // directory's identity, so the walk holds no more descriptors than without it.
        let (changed, result) = match pinned {
            Some((meta, dir_fd)) => {
                if self.preserve_root && uucore::fs::metadata_is_root_dir(&meta) {
                    show!(ChmodError::PreserveRootSameAs(file_path.into()));
                    return None;
                }
                let result = self.chmod_dir_fd(&dir_fd, meta.mode() & 0o7777, file_path);
                (Some(meta.file_info()), result)
            }
            None => (None, self.chmod_directory_by_name(file_path, target, cache)),
        };
        if let Err(err) = result {
            self.report_failure(err);
        }

        self.open_directory_for_descent(file_path, target, follow, changed, cache)
    }

    #[cfg(not(target_os = "redox"))]
    fn chmod_directory_by_name(
        &self,
        path: &Path,
        target: &DirectoryTarget<'_>,
        cache: &mut [TraversalFrame],
    ) -> UResult<()> {
        match target {
            DirectoryTarget::Operand => self.chmod_file(path),
            DirectoryTarget::Entry {
                is_symlink: true, ..
            } if !self.dereference => {
                // -L controls descent independently of -h.
                if self.verbose {
                    self.print_neither_changed(path);
                }
                Ok(())
            }
            DirectoryTarget::Entry {
                parent,
                name,
                metadata,
                is_symlink,
            } => self.safe_chmod_file(
                path,
                parent,
                name,
                metadata,
                (*is_symlink && self.dereference).into(),
                cache,
            ),
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn open_directory_for_descent(
        &self,
        file_path: &Path,
        target: &DirectoryTarget<'_>,
        follow: SymlinkBehavior,
        changed: Option<uucore::safe_traversal::FileInfo>,
        cache: &mut [TraversalFrame],
    ) -> Option<DirFd> {
        // Open again to descend, as GNU does, so the mode just set decides whether
        // the directory can be read.
        match with_fd_retry(cache, || target.open(file_path, follow)) {
            Ok(dir_fd) => {
                let meta = match dir_fd.metadata() {
                    Ok(meta) => meta,
                    Err(err) => {
                        self.report_failure(ChmodError::CannotStat(file_path.into(), err).into());
                        return None;
                    }
                };
                let info = meta.file_info();
                if let Some(changed) = changed {
                    // Descend only into the directory changed above, known not to be "/".
                    if info != changed {
                        self.report_failure(ChmodError::Replaced(file_path.into()).into());
                        return None;
                    }
                } else if self.preserve_root && uucore::fs::metadata_is_root_dir(&meta) {
                    show!(ChmodError::PreserveRootSameAs(file_path.into()));
                    return None;
                }
                Some(dir_fd)
            }
            // A directory that does not open cannot be read.
            Err(err) => {
                self.report_unreadable_dir(file_path, err);
                None
            }
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn safe_traverse_dir(
        &self,
        root_fd: &DirFd,
        root_path: &Path,
        ancestors: &mut HashSet<FileInformation>,
    ) {
        let root_info = match FileInformation::from_file(root_fd) {
            Ok(info) => info,
            Err(err) => {
                self.report_failure(ChmodError::CannotStat(root_path.into(), err).into());
                return;
            }
        };
        let entries = match root_fd.read_dir() {
            Ok(entries) => entries,
            Err(err) => {
                self.report_unreadable_dir(root_path, err);
                return;
            }
        };
        if !ancestors.insert(root_info.clone()) {
            return;
        }
        let mut frames = vec![TraversalFrame {
            name: OsString::new(),
            info: root_info,
            entries: entries.into_iter(),
            fd: None,
        }];
        let mut dir_path = root_path.to_path_buf();
        let follow = self.traverse_symlinks == TraverseSymlinks::All;

        while !frames.is_empty() {
            let index = frames.len() - 1;
            let Some(entry_name) = frames[index].entries.next() else {
                Self::leave_directory(&mut frames, &mut dir_path, ancestors);
                continue;
            };
            if !self.restore_directory(root_fd, &mut frames, &dir_path, follow.into()) {
                Self::leave_directory(&mut frames, &mut dir_path, ancestors);
                continue;
            }
            let entry_path = dir_path.join(&entry_name);
            // Keep the active descriptor out of the evictable ancestor cache.
            let (cache, current) = frames.split_at_mut(index);
            let dir_fd = current[0].fd.as_ref().unwrap_or(root_fd);
            if let Some(fd) = self.chmod_entry(dir_fd, &entry_name, &entry_path, cache) {
                self.enter_directory(fd, entry_name, &mut frames, &mut dir_path, ancestors);
            }
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn leave_directory(
        frames: &mut Vec<TraversalFrame>,
        path: &mut PathBuf,
        ancestors: &mut HashSet<FileInformation>,
    ) {
        if let Some(frame) = frames.pop() {
            ancestors.remove(&frame.info);
            // Avoid reopening the full chain when returning to an evicted parent
            // with more entries. Its identity must match even after -L or a rename.
            if frames.len() > 1
                && let Some(child) = &frame.fd
                && let Some(parent) = frames.last_mut()
            {
                Self::cache_parent_directory(parent, child);
            }
        }
        if !frames.is_empty() {
            path.pop();
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn cache_parent_directory(parent: &mut TraversalFrame, child: &DirFd) {
        if parent.fd.is_some() || parent.entries.as_slice().is_empty() {
            return;
        }
        let Ok(fd) = child.open_subdir(std::ffi::OsStr::new(".."), SymlinkBehavior::NoFollow)
        else {
            return;
        };
        if FileInformation::from_file(&fd).ok().as_ref() == Some(&parent.info) {
            parent.fd = Some(fd);
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn restore_directory(
        &self,
        root_fd: &DirFd,
        frames: &mut [TraversalFrame],
        path: &Path,
        follow: SymlinkBehavior,
    ) -> bool {
        let index = frames.len() - 1;
        if index == 0 || frames[index].fd.is_some() {
            return true;
        }
        match reopen_directory(root_fd, frames, follow, path) {
            Ok(fd) => {
                frames[index].fd = Some(fd);
                true
            }
            Err(err) => {
                self.report_failure(err.into());
                self.report_not_accessed(path);
                false
            }
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn chmod_entry(
        &self,
        dir_fd: &DirFd,
        name: &std::ffi::OsStr,
        path: &Path,
        cache: &mut [TraversalFrame],
    ) -> Option<DirFd> {
        let follow = self.traverse_symlinks == TraverseSymlinks::All;
        let mut is_symlink = false;
        let metadata = dir_fd
            .metadata_at(name, SymlinkBehavior::NoFollow)
            .and_then(|meta| {
                is_symlink = meta.file_type().is_symlink();
                if is_symlink && follow {
                    dir_fd.metadata_at(name, SymlinkBehavior::Follow)
                } else {
                    Ok(meta)
                }
            });
        let meta = match metadata {
            Ok(meta) => meta,
            Err(err) => {
                let error = if err.kind() == std::io::ErrorKind::NotFound && is_symlink {
                    ChmodError::DanglingSymlink(path.into())
                } else if err.kind() == std::io::ErrorKind::PermissionDenied {
                    ChmodError::PermissionDenied(path.into())
                } else {
                    ChmodError::CannotStat(path.into(), err)
                };
                self.report_failure(error.into());
                self.report_not_accessed(path);
                return None;
            }
        };
        if is_symlink && !follow {
            // `-R -P --dereference` is refused, so only -H gets here with it.
            let res =
                if self.traverse_symlinks == TraverseSymlinks::First && self.dereference_in_tree {
                    self.chmod_referent(path, dir_fd, name, cache)
                } else {
                    self.chmod_file_internal(path, false)
                };
            if let Err(err) = res {
                self.report_failure(err);
            }
            return None;
        }
        if meta.is_dir() {
            if self.preserve_root && uucore::fs::metadata_is_root_dir(&meta) {
                show!(ChmodError::PreserveRootSameAs(path.into()));
                return None;
            }
            self.chmod_and_open_directory(
                path,
                &DirectoryTarget::Entry {
                    parent: dir_fd,
                    name,
                    metadata: &meta,
                    is_symlink,
                },
                follow.into(),
                cache,
            )
        } else {
            if let Err(err) = self.safe_chmod_file(
                path,
                dir_fd,
                name,
                &meta,
                (is_symlink && self.dereference).into(),
                cache,
            ) {
                self.report_failure(err);
            }
            None
        }
    }

    #[cfg(not(target_os = "redox"))]
    fn enter_directory(
        &self,
        fd: DirFd,
        name: OsString,
        frames: &mut Vec<TraversalFrame>,
        path: &mut PathBuf,
        ancestors: &mut HashSet<FileInformation>,
    ) {
        let entry_path = path.join(&name);
        let info = match FileInformation::from_file(&fd) {
            Ok(info) => info,
            Err(err) => {
                self.report_failure(ChmodError::CannotStat(entry_path, err).into());
                return;
            }
        };
        if ancestors.contains(&info) {
            return;
        }
        let index = frames.len() - 1;
        match with_fd_retry(&mut frames[..index], || fd.read_dir()) {
            Ok(entries) => {
                ancestors.insert(info.clone());
                frames.push(TraversalFrame {
                    name,
                    info,
                    entries: entries.into_iter(),
                    fd: Some(fd),
                });
                *path = entry_path;
                // Evicted frames keep names and identities, not descriptors or full paths.
                if frames.len() > MAX_CACHED_DIR_FDS + 1 {
                    let evict = frames.len() - MAX_CACHED_DIR_FDS - 1;
                    frames[evict].fd = None;
                }
            }
            Err(err) => self.report_unreadable_dir(&entry_path, err),
        }
    }

    /// Change the mode of the referent of a symlink met under `-R --dereference`.
    /// Unlike with `-L`, a directory it points to is not descended into.
    #[cfg(not(target_os = "redox"))]
    fn chmod_referent(
        &self,
        path: &Path,
        dir_fd: &DirFd,
        entry_name: &std::ffi::OsStr,
        cache: &mut [TraversalFrame],
    ) -> UResult<()> {
        let meta = match dir_fd.metadata_at(entry_name, SymlinkBehavior::Follow) {
            Ok(meta) => meta,
            Err(err) => {
                self.report_failure(ChmodError::CannotDereference(path.into(), err).into());
                self.report_not_accessed(path);
                return Ok(());
            }
        };
        // The referent is what changes, so a link to "/" is "/" here.
        if self.preserve_root && uucore::fs::metadata_is_root_dir(&meta) {
            show!(ChmodError::PreserveRootSameAs(path.into()));
            return Ok(());
        }
        self.safe_chmod_file(
            path,
            dir_fd,
            entry_name,
            &meta,
            SymlinkBehavior::Follow,
            cache,
        )
    }

    #[cfg(not(target_os = "redox"))]
    fn safe_chmod_file(
        &self,
        file_path: &Path,
        dir_fd: &DirFd,
        entry_name: &std::ffi::OsStr,
        metadata: &uucore::safe_traversal::Metadata,
        symlink_behavior: SymlinkBehavior,
        cache: &mut [TraversalFrame],
    ) -> UResult<()> {
        // Use fd-relative metadata even when the display path exceeds PATH_MAX
        // or the kernel's limit on the number of symbolic links in a pathname.
        let current_mode = metadata.mode() & 0o7777;
        let (new_mode, naively_expected_new_mode) =
            self.calculate_new_mode(current_mode, metadata.is_dir())?;

        // Use safe traversal to change the mode
        if let Err(e) = with_fd_retry(cache, || {
            dir_fd.chmod_at(entry_name, new_mode, symlink_behavior)
        }) {
            self.report_failed_change(file_path, e, current_mode, new_mode);
            return Ok(());
        }

        // Report the change using the helper method
        self.report_permission_change(file_path, current_mode, new_mode);

        self.report_umask_conflict(file_path, new_mode, naively_expected_new_mode);

        Ok(())
    }

    fn chmod_file(&self, file: &Path) -> UResult<()> {
        self.chmod_file_internal(file, self.dereference)
    }

    fn chmod_file_internal(&self, file: &Path, dereference: bool) -> UResult<()> {
        use uucore::perms::get_metadata;

        let metadata = get_metadata(file, dereference);

        let fperm = match metadata {
            Ok(meta) => meta.mode() & 0o7777,
            Err(err) => {
                // Handle dangling symlinks or other errors
                return if file.is_symlink() && !dereference {
                    if self.verbose {
                        self.print_neither_changed(file);
                    }
                    Ok(()) // Skip dangling symlinks
                } else {
                    self.report_not_accessed(file);
                    if err.kind() == std::io::ErrorKind::PermissionDenied {
                        Err(ChmodError::PermissionDenied(file.into()).into())
                    } else {
                        Err(ChmodError::CannotStat(file.into(), err).into())
                    }
                };
            }
        };

        // Calculate the new mode using the helper method
        let (new_mode, naively_expected_new_mode) =
            self.calculate_new_mode(fperm, file.is_dir())?;

        // A symlink reached without dereferencing (for example one met while
        // walking a `-R` tree) must be left alone: chmod(2) follows the link,
        // so changing it would change the mode of the referent, which can live
        // outside the tree. On most Unix systems, symlink permissions are
        // ignored by the kernel anyway, so changing them has no effect.
        if file.is_symlink() && !dereference {
            if self.verbose {
                self.print_neither_changed(file);
            }
            return Ok(());
        }

        self.change_file(fperm, (new_mode, naively_expected_new_mode), file, |mode| {
            fs::set_permissions(file, fs::Permissions::from_mode(mode))
        });
        Ok(())
    }

    /// [`Self::chmod_file`] for a directory already open, which no rename can
    /// re-point, whose mode bits are `fperm`.
    #[cfg(not(target_os = "redox"))]
    fn chmod_dir_fd(&self, dir_fd: &DirFd, fperm: u32, file: &Path) -> UResult<()> {
        let new_modes = self.calculate_new_mode(fperm, true)?;
        self.change_file(fperm, new_modes, file, |mode| dir_fd.fchmod(mode));
        Ok(())
    }

    /// Apply the mode for `new_mode` to `file` with `set`, and report the
    /// outcome, a failure included.
    fn change_file(
        &self,
        fperm: u32,
        (new_mode, naively_expected_new_mode): (u32, u32),
        file: &Path,
        set: impl FnOnce(u32) -> std::io::Result<()>,
    ) {
        let mode = self.fmode.unwrap_or(new_mode);
        // Always issue the chmod(2) call, even when the bits are unchanged: the
        // syscall can still fail (e.g. lacking permission on the file) and that
        // failure must be reported, matching GNU.
        if let Err(err) = set(mode) {
            self.report_failed_change(file, err, fperm, mode);
            return;
        }

        // Use the helper method for consistent reporting
        self.report_permission_change(file, fperm, mode);
        self.report_umask_conflict(file, new_mode, naively_expected_new_mode);
    }

    /// Report a failed chmod: the error first, then the `-v` line, like GNU.
    fn report_failed_change(&self, file: &Path, err: std::io::Error, old_mode: u32, new_mode: u32) {
        self.report_failure(ChmodError::ChangingPermissions(file.into(), err).into());
        if self.verbose {
            self.print(translate_text!("chmod-verbose-failed-change",
                "file" => file.quote(),
                "old_mode" => format!("{old_mode:04o}"),
                "old_mode_display" => display_permissions_unix(old_mode, false),
                "new_mode" => format!("{new_mode:04o}"),
                "new_mode_display" => display_permissions_unix(new_mode, false)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "redox"))]
    #[test]
    fn test_chmod_directory_rejects_replaced_symlink_before_descent() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for name in ["first", "replacement"] {
            fs::create_dir(root.join(name)).unwrap();
            fs::set_permissions(root.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink("first", root.join("link")).unwrap();
        symlink("replacement", root.join("next")).unwrap();
        let chmoder = Chmoder {
            changes: false,
            quiet: true,
            verbose: false,
            preserve_root: true,
            recursive: true,
            fmode: Some(0o700),
            cmode: None,
            option_like_mode: false,
            traverse_symlinks: TraverseSymlinks::All,
            dereference: true,
            dereference_in_tree: false,
            args: None,
            mode_indices: Vec::new(),
            write_error: OnceCell::new(),
        };
        let fd = DirFd::open(&root.join("link"), SymlinkBehavior::Follow).unwrap();
        let meta = fd.metadata().unwrap();
        chmoder
            .chmod_dir_fd(&fd, meta.mode() & 0o7777, &root.join("link"))
            .unwrap();
        drop(fd);
        // Change the name after chmod, before the descent's open.
        fs::rename(root.join("next"), root.join("link")).unwrap();
        let result = chmoder.open_directory_for_descent(
            &root.join("link"),
            &DirectoryTarget::Operand,
            SymlinkBehavior::Follow,
            Some(meta.file_info()),
            &mut [],
        );
        assert!(result.is_none());
        assert_eq!(
            fs::metadata(root.join("first")).unwrap().mode() & 0o7777,
            0o700
        );
        assert_eq!(
            fs::metadata(root.join("replacement")).unwrap().mode() & 0o7777,
            0o755
        );
    }

    #[cfg(not(target_os = "redox"))]
    fn reopen_test_tree(cache_child: bool) -> (tempfile::TempDir, DirFd, Vec<TraversalFrame>) {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("child/leaf")).unwrap();
        let root_fd = DirFd::open(temp.path(), SymlinkBehavior::NoFollow).unwrap();
        let child_fd = root_fd
            .open_subdir("child".as_ref(), SymlinkBehavior::NoFollow)
            .unwrap();
        let leaf_fd = child_fd
            .open_subdir("leaf".as_ref(), SymlinkBehavior::NoFollow)
            .unwrap();
        let frames = vec![
            TraversalFrame {
                name: OsString::new(),
                info: FileInformation::from_file(&root_fd).unwrap(),
                entries: Vec::new().into_iter(),
                fd: None,
            },
            TraversalFrame {
                name: "child".into(),
                info: FileInformation::from_file(&child_fd).unwrap(),
                entries: Vec::new().into_iter(),
                fd: cache_child.then_some(child_fd),
            },
            TraversalFrame {
                name: "leaf".into(),
                info: FileInformation::from_file(&leaf_fd).unwrap(),
                entries: Vec::new().into_iter(),
                fd: None,
            },
        ];
        (temp, root_fd, frames)
    }

    #[cfg(not(target_os = "redox"))]
    #[test]
    fn test_reopen_directory_uses_cached_anchor_after_rename() {
        let (temp, root_fd, mut frames) = reopen_test_tree(true);
        let root = temp.path();
        fs::rename(root.join("child"), root.join("saved")).unwrap();
        // A cached descriptor still names the original directory after a rename.
        let reopened =
            reopen_directory(&root_fd, &mut frames, SymlinkBehavior::NoFollow, root).unwrap();
        assert!(FileInformation::from_file(&reopened).unwrap() == frames[2].info);
        drop(reopened);
        // Once evicted, a renamed ancestor cannot be recovered through its old
        // name, and a new directory at that name must not redirect the walk.
        frames[1].fd = None;
        fs::create_dir_all(root.join("child/leaf")).unwrap();
        let err = reopen_directory(&root_fd, &mut frames, SymlinkBehavior::NoFollow, root)
            .err()
            .unwrap();
        assert!(matches!(err, ChmodError::Replaced(_)));
        uucore::locale::setup_localization("chmod").unwrap();
        assert_eq!(
            err.to_string(),
            format!(
                "cannot access {}: replaced while it was being processed",
                root.quote()
            )
        );
    }

    #[cfg(not(target_os = "redox"))]
    #[test]
    fn test_cache_parent_directory_checks_identity() {
        let (temp, root_fd, mut frames) = reopen_test_tree(false);
        let root = temp.path();
        let child =
            reopen_directory(&root_fd, &mut frames, SymlinkBehavior::NoFollow, root).unwrap();
        frames[1].entries = vec!["pending".into()].into_iter();
        Chmoder::cache_parent_directory(&mut frames[1], &child);
        assert!(
            FileInformation::from_file(frames[1].fd.as_ref().unwrap()).unwrap() == frames[1].info
        );

        frames[1].fd = None;
        fs::create_dir(root.join("other")).unwrap();
        fs::rename(root.join("child/leaf"), root.join("other/leaf")).unwrap();
        // The physical parent no longer matches the suspended logical parent.
        Chmoder::cache_parent_directory(&mut frames[1], &child);
        assert!(frames[1].fd.is_none());
    }

    #[cfg(not(target_os = "redox"))]
    #[test]
    fn test_reopen_directory_symlink_policy_and_identity() {
        use std::os::unix::fs::symlink;
        let (temp, root_fd, mut frames) = reopen_test_tree(false);
        let root = temp.path();
        assert!(reopen_directory(&root_fd, &mut frames, SymlinkBehavior::NoFollow, root).is_ok());
        fs::rename(root.join("child"), root.join("saved")).unwrap();
        symlink("saved", root.join("child")).unwrap();
        // -P/-H must reject a swapped-in symlink, even to the original inode.
        assert!(reopen_directory(&root_fd, &mut frames, SymlinkBehavior::NoFollow, root).is_err());
        assert!(reopen_directory(&root_fd, &mut frames, SymlinkBehavior::Follow, root).is_ok());
        fs::remove_file(root.join("child")).unwrap();
        fs::create_dir(root.join("child")).unwrap();
        symlink("../saved/leaf", root.join("child/leaf")).unwrap();
        // Even if the leaf is unchanged, a replaced intermediate ancestor must
        // be rejected under both policies before traversing its contents.
        for policy in [SymlinkBehavior::NoFollow, SymlinkBehavior::Follow] {
            assert!(reopen_directory(&root_fd, &mut frames, policy, root).is_err());
        }
    }

    #[test]
    fn test_extract_negative_modes() {
        // "chmod -w -r file" becomes "chmod -w,-r file". clap does not accept "-w,-r" as MODE.
        // Therefore, "w" is added as pseudo mode to pass clap.
        let (c, a, i) = extract_negative_modes(["-w", "-r", "file"].iter().map(OsString::from));
        assert_eq!(c, Some("-w,-r".to_string()));
        assert_eq!(a, ["w", "file"]);
        assert_eq!(i, [0, 1]);

        // "chmod -w file -r" becomes "chmod -w,-r file". clap does not accept "-w,-r" as MODE.
        // Therefore, "w" is added as pseudo mode to pass clap.
        let (c, a, i) = extract_negative_modes(["-w", "file", "-r"].iter().map(OsString::from));
        assert_eq!(c, Some("-w,-r".to_string()));
        assert_eq!(a, ["w", "file"]);
        assert_eq!(i, [0, 2]);

        // "chmod -w -- -r file" becomes "chmod -w -r file", where "-r" is interpreted as file.
        // Again, "w" is needed as pseudo mode.
        let (c, a, i) = extract_negative_modes(["-w", "--", "-r", "f"].iter().map(OsString::from));
        assert_eq!(c, Some("-w".to_string()));
        assert_eq!(a, ["w", "--", "-r", "f"]);
        assert_eq!(i, [0]);

        // "chmod -- -r file" becomes "chmod -r file".
        let (c, a, i) = extract_negative_modes(["--", "-r", "file"].iter().map(OsString::from));
        assert_eq!(c, None);
        assert_eq!(a, ["--", "-r", "file"]);
        assert!(i.is_empty());
    }
}
