// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) ugoa cmode

use clap::builder::ValueParser;
use clap::parser::ValuesRef;
use clap::{Arg, ArgAction, ArgMatches, Command};
#[cfg(all(unix, not(target_os = "redox")))]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::io::{Write, stdout};
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use uucore::error::ExitCode;
use uucore::error::{FromIo, UResult, USimpleError};
#[cfg(not(windows))]
use uucore::mode;
use uucore::quoting_style::locale_aware_c_single_escape;
use uucore::{display::Quotable, fs::dir_strip_dot_for_creation};
use uucore::{format_usage, show_if_err};
use uucore::{translate, translate_text};

static DEFAULT_PERM: u32 = 0o777;

mod options {
    pub const MODE: &str = "mode";
    pub const PARENTS: &str = "parents";
    pub const VERBOSE: &str = "verbose";
    pub const DIRS: &str = "dirs";
    pub const SECURITY_CONTEXT: &str = "z";
    pub const CONTEXT: &str = "context";
}

/// Configuration for directory creation.
pub struct Config<'a> {
    /// Create parent directories as needed.
    pub recursive: bool,

    /// File permissions (octal) if provided via -m
    pub mode: Option<u32>,

    /// Print message for each created directory.
    pub verbose: bool,

    /// Set security context (SELinux/SMACK).
    pub set_security_context: bool,

    /// Specific `SELinux` context.
    pub context: Option<&'a String>,
}

#[cfg(windows)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "fn sig must match on all platforms"
)]
fn get_mode(_matches: &ArgMatches, _diag_args: Option<&[OsString]>) -> UResult<Option<u32>> {
    Ok(None)
}

/// `diag_args` is the argument list a caret can point into, or `None` when the
/// plain one-line message is all that is wanted.
#[cfg(not(windows))]
fn get_mode(matches: &ArgMatches, diag_args: Option<&[OsString]>) -> UResult<Option<u32>> {
    // Not tested on Windows
    let Some(m) = matches.get_one::<String>(options::MODE) else {
        // If no mode argument, let the kernel apply umask and ACLs naturally.
        return Ok(None);
    };
    mode::parse_chmod(DEFAULT_PERM, m, true, mode::get_umask())
        .map(Some)
        .map_err(|err| {
            if diag_args.is_some_and(|args| err.render_mode_value(args, m, 0, &err.to_string())) {
                // The diagnostic is already on stderr; exit quietly.
                ExitCode::new(1)
            } else {
                let quoted_mode = locale_aware_c_single_escape(m);
                USimpleError::new(
                    1,
                    translate!("mkdir-error-invalid-mode", "mode" => quoted_mode),
                )
            }
        })
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    // Linux-specific options, not implemented
    // opts.optflag("Z", "context", "set SELinux security context" +
    // " of each created directory to CTX"),
    let args: Vec<OsString> = args.collect();
    // Kept for the caret in mode diagnostics, which needs the mode as typed.
    let diag_args = uucore::diagnostics::operands(&args);
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let mode = get_mode(&matches, diag_args.as_deref())?;
    let dirs = matches
        .get_many::<OsString>(options::DIRS)
        .unwrap_or_default();
    let verbose = matches.get_flag(options::VERBOSE);
    let recursive = matches.get_flag(options::PARENTS);

    // Extract the SELinux related flags and options
    let set_security_context = matches.get_flag(options::SECURITY_CONTEXT);
    let context = matches.get_one::<String>(options::CONTEXT);

    let config = Config {
        recursive,
        mode,
        verbose,
        set_security_context: set_security_context || context.is_some(),
        context,
    };

    exec(dirs, &config);

    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("mkdir")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("mkdir"))
        .about(translate!("mkdir-about"))
        .override_usage(format_usage(&translate!("mkdir-usage")))
        .infer_long_args(true)
        .after_help(translate!("mkdir-after-help"))
        .arg(
            Arg::new(options::MODE)
                .short('m')
                .long(options::MODE)
                .help(translate!("mkdir-help-mode"))
                .allow_hyphen_values(true)
                .num_args(1),
        )
        .arg(
            Arg::new(options::PARENTS)
                .short('p')
                .long(options::PARENTS)
                .help(translate!("mkdir-help-parents"))
                .overrides_with(options::PARENTS)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::VERBOSE)
                .short('v')
                .long(options::VERBOSE)
                .help(translate!("mkdir-help-verbose"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::SECURITY_CONTEXT)
                .short('Z')
                .help(translate!("mkdir-help-selinux"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::CONTEXT)
                .long(options::CONTEXT)
                .value_name("CTX")
                .help(translate!("mkdir-help-context")),
        )
        .arg(
            Arg::new(options::DIRS)
                .action(ArgAction::Append)
                .num_args(1..)
                .required(true)
                .value_parser(ValueParser::os_string())
                .value_hint(clap::ValueHint::DirPath),
        )
}

/**
 * Create the list of new directories
 */
fn exec(dirs: ValuesRef<OsString>, config: &Config) {
    for dir in dirs {
        let path_buf = PathBuf::from(dir);
        let path = path_buf.as_path();

        show_if_err!(mkdir(path, config));
    }
}

/// Create directory at a given `path`.
///
/// ## Options
///
/// * `recursive` --- create parent directories for the `path`, if they do not
///   exist.
/// * `mode` --- file mode for the directories (not implemented on windows).
/// * `verbose` --- print a message for each created directory.
///
/// ## Trailing dot
///
/// To match the GNU behavior, a path with the last directory being a single dot
/// (like `some/path/to/.`) is created (with the dot stripped).
pub fn mkdir(path: &Path, config: &Config) -> UResult<()> {
    if path.as_os_str().is_empty() {
        return Err(USimpleError::new(
            1,
            translate!("mkdir-error-empty-directory-name"),
        ));
    }
    // Special case to match GNU's behavior:
    // mkdir -p foo/. should work and just create foo/
    // std::fs::create_dir("foo/."); fails in pure Rust
    let path_buf = dir_strip_dot_for_creation(path);
    let path = path_buf.as_path();
    create_dir(path, false, config)
}

enum MkdirError {
    /// `mkdir(2)` rejected the full path because it is longer than `PATH_MAX`.
    /// The missing directories can still be created one component at a time.
    #[cfg(all(unix, not(target_os = "redox")))]
    NameTooLong(std::io::Error),
    Other(Box<dyn uucore::error::UError>),
}

fn settle(path: &Path, result: Result<(), MkdirError>) -> UResult<()> {
    match result {
        Ok(()) => Ok(()),
        #[cfg(all(unix, not(target_os = "redox")))]
        Err(MkdirError::NameTooLong(err)) => Err(cannot_create(path, err)),
        Err(MkdirError::Other(err)) => Err(err),
    }
}

// Create a directory at the given path.
// Uses iterative approach instead of recursion to avoid stack overflow with deep nesting.
fn create_dir(path: &Path, is_parent: bool, config: &Config) -> UResult<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }

    if !config.recursive {
        return settle(path, create_single_dir(path, is_parent, config));
    }

    // Create parents from the root down. A path longer than PATH_MAX cannot be
    // passed to mkdir(2) even when every component is short, so the rest of the
    // chain is created relative to the last directory that could be named.
    let mut last_anchor = None;
    let ancestors: Vec<PathBuf> = path
        .ancestors()
        .skip(1)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    for dir in ancestors.into_iter().rev() {
        if dir.exists() {
            last_anchor = Some(dir);
            continue;
        }
        match create_single_dir(&dir, true, config) {
            Ok(()) => last_anchor = Some(dir),
            #[cfg(all(unix, not(target_os = "redox")))]
            Err(MkdirError::NameTooLong(_)) => {
                return create_beyond_path_max(last_anchor.as_deref(), path, config);
            }
            Err(MkdirError::Other(err)) => return Err(err),
        }
    }

    match create_single_dir(path, is_parent, config) {
        Ok(()) => Ok(()),
        #[cfg(all(unix, not(target_os = "redox")))]
        Err(MkdirError::NameTooLong(_)) => {
            create_beyond_path_max(last_anchor.as_deref(), path, config)
        }
        Err(MkdirError::Other(err)) => Err(err),
    }
}

/// Create a directory with the exact mode specified, bypassing umask.
///
/// GNU mkdir temporarily sets umask to a shaped umask before calling mkdir(2),
/// ensuring the directory is created atomically with the correct permissions.
/// This avoids a race condition where the directory briefly exists with
/// umask-based permissions.
#[cfg(unix)]
fn create_dir_with_mode(path: &Path, mode: u32, shaped_umask: u32) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    mode::with_umask(shaped_umask, || {
        std::fs::DirBuilder::new().mode(mode).create(path)
    })
}

#[cfg(not(unix))]
fn create_dir_with_mode(path: &Path, _mode: u32, _shaped_umask: u32) -> std::io::Result<()> {
    std::fs::create_dir(path)
}

/// Mode passed to `mkdir(2)`, and the umask to install while calling it.
///
/// Parent directories are never affected by `-m` (matches GNU behavior).
/// We pass `0o777` as the mode and shape the umask so it cannot block owner
/// write or execute (`u+wx`), ensuring the owner can traverse and write into
/// the parent to create children. All other umask bits are preserved so the
/// kernel applies them — and any default ACL on the grandparent — through the
/// normal `mkdir(2)` path.
fn creation_mode(is_parent: bool, config: &Config) -> (u32, u32) {
    #[cfg(unix)]
    {
        let umask = mode::get_umask();
        if is_parent {
            (DEFAULT_PERM, umask & !0o300)
        } else {
            match config.mode {
                // Explicit -m: shape umask so it cannot block explicitly requested bits.
                Some(m) => (m, umask & !m),
                // No -m: leave umask fully intact; kernel applies umask + ACL naturally.
                None => (DEFAULT_PERM, umask),
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = is_parent;
        (config.mode.unwrap_or(DEFAULT_PERM), 0)
    }
}

fn create_single_dir(path: &Path, is_parent: bool, config: &Config) -> Result<(), MkdirError> {
    let (mkdir_mode, shaped_umask) = creation_mode(is_parent, config);

    // Label the directory at creation, as GNU does; relabelling after leaves a window.
    #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
    let _selinux_guard = if config.set_security_context && uucore::selinux::is_selinux_enabled() {
        let mode = uucore::libc::S_IFDIR | mkdir_mode as uucore::libc::mode_t;
        match uucore::selinux::FsCreateContext::new(path, Some(mode), config.context) {
            Ok(guard) => Some(guard),
            Err(e) => return Err(MkdirError::Other(USimpleError::new(1, e.to_string()))),
        }
    } else {
        None
    };

    match create_dir_with_mode(path, mkdir_mode, shaped_umask) {
        Ok(()) => {
            if config.verbose {
                writeln!(
                    stdout(),
                    "{}",
                    translate!("mkdir-verbose-created-directory", "util_name" => "mkdir", "path" => path.quote())
                )
                .map_err(|err| MkdirError::Other(err.into()))?;
            }

            // Apply SMACK context if requested
            #[cfg(all(feature = "smack", target_os = "linux"))]
            if config.set_security_context {
                uucore::smack::set_smack_label_and_cleanup(path, config.context, |p| {
                    std::fs::remove_dir(p)
                })
                .map_err(MkdirError::Other)?;
            }
            Ok(())
        }

        Err(_) if config.recursive && path.is_dir() => {
            // Directory already exists - check if this is a logical directory creation
            // (i.e., not just a parent reference like "test_dir/..")
            let ends_with_parent_dir = matches!(
                path.components().next_back(),
                Some(std::path::Component::ParentDir)
            );

            // Print verbose message for logical directories, even if they exist
            // This matches GNU behavior for paths like "test_dir/../test_dir_a"
            if config.verbose && is_parent && config.recursive && !ends_with_parent_dir {
                writeln!(
                    stdout(),
                    "{}",
                    translate!("mkdir-verbose-created-directory", "util_name" => "mkdir", "path" => path.quote())
                )
                .map_err(|err| MkdirError::Other(err.into()))?;
            }
            Ok(())
        }
        #[cfg(all(unix, not(target_os = "redox")))]
        Err(e) if e.raw_os_error() == Some(uucore::libc::ENAMETOOLONG) => {
            Err(MkdirError::NameTooLong(e))
        }
        Err(e) => Err(MkdirError::Other(cannot_create(path, e))),
    }
}

fn cannot_create(path: &Path, err: std::io::Error) -> Box<dyn uucore::error::UError> {
    err.map_err_context(|| {
        translate_text!(
            "mkdir-error-cannot-create-directory",
            "path" => locale_aware_c_single_escape(path)
        )
    }) as Box<dyn uucore::error::UError>
}

/// Create the components of `target` that are below `anchor` with `mkdirat`.
///
/// `anchor` is the deepest directory whose path still fits in `PATH_MAX`.
#[cfg(all(unix, not(target_os = "redox")))]
fn create_beyond_path_max(anchor: Option<&Path>, target: &Path, config: &Config) -> UResult<()> {
    use uucore::safe_traversal::{DirFd, SymlinkBehavior};

    let Some(anchor) = anchor else {
        return Err(cannot_create(
            target,
            std::io::Error::from_raw_os_error(uucore::libc::ENAMETOOLONG),
        ));
    };

    let mut parent = DirFd::open_anchor(anchor).map_err(|err| cannot_create(anchor, err))?;
    let mut logical = anchor.to_path_buf();
    let rest: Vec<std::path::Component> = target
        .components()
        .skip(anchor.components().count())
        .collect();

    for (idx, component) in rest.iter().enumerate() {
        let is_leaf = idx + 1 == rest.len();
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                logical.push("..");
                parent = parent
                    .open_subdir(OsStr::new(".."), SymlinkBehavior::Follow)
                    .map_err(|err| cannot_create(&logical, err))?;
            }
            std::path::Component::Normal(name) => {
                logical.push(name);
                let (mkdir_mode, shaped_umask) = creation_mode(!is_leaf, config);
                match mode::with_umask(shaped_umask, || parent.mkdir_at(name, mkdir_mode)) {
                    Ok(()) => {
                        if config.verbose {
                            writeln!(
                                stdout(),
                                "{}",
                                translate!("mkdir-verbose-created-directory", "util_name" => "mkdir", "path" => logical.quote())
                            )?;
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        let is_dir = is_directory(&parent, name)
                            .map_err(|stat_err| cannot_create(&logical, stat_err))?;
                        if !is_dir {
                            return Err(cannot_create(&logical, err));
                        }
                    }
                    Err(err) => return Err(cannot_create(&logical, err)),
                }
                if !is_leaf {
                    parent =
                        open_next(&parent, name).map_err(|err| cannot_create(&logical, err))?;
                }
            }
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                return Err(cannot_create(
                    &logical,
                    std::io::Error::from_raw_os_error(uucore::libc::ENAMETOOLONG),
                ));
            }
        }
    }
    Ok(())
}

/// Open the directory `name` under `parent`.
///
/// A symlink to a directory is followed, matching `mkdir -p`.
#[cfg(all(unix, not(target_os = "redox")))]
fn open_next(
    parent: &uucore::safe_traversal::DirFd,
    name: &OsStr,
) -> std::io::Result<uucore::safe_traversal::DirFd> {
    use uucore::safe_traversal::SymlinkBehavior;

    match parent.open_subdir(name, SymlinkBehavior::NoFollow) {
        Ok(dir) => Ok(dir),
        Err(_) => parent.open_subdir(name, SymlinkBehavior::Follow),
    }
}

/// True when `name` is a directory, following a symlink to one.
#[cfg(all(unix, not(target_os = "redox")))]
fn is_directory(parent: &uucore::safe_traversal::DirFd, name: &OsStr) -> std::io::Result<bool> {
    use uucore::safe_traversal::SymlinkBehavior;

    let stat = parent.stat_at(name, SymlinkBehavior::Follow)?;
    Ok((stat.st_mode as uucore::libc::mode_t) & uucore::libc::S_IFMT == uucore::libc::S_IFDIR)
}
