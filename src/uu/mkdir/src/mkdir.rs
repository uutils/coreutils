// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) ugoa cmode mkdirat

use clap::builder::ValueParser;
use clap::parser::ValuesRef;
use clap::{Arg, ArgAction, ArgMatches, Command};
use std::ffi::OsString;
use std::io::{ErrorKind, Write, stdout};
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

    // Extract the SELinux related flags and options.
    // A bare `--context`, like `-Z`, requests the default context.
    let set_security_context =
        matches.get_flag(options::SECURITY_CONTEXT) || matches.contains_id(options::CONTEXT);
    let context = matches.get_one::<String>(options::CONTEXT);

    let config = Config {
        recursive,
        mode,
        verbose,
        set_security_context,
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
        .args_override_self(true)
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
                .value_parser(clap::value_parser!(String))
                .num_args(0..=1)
                .require_equals(true)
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
/// (like `some/path/to/.`) is created (with the dot stripped) if `recursive`.
pub fn mkdir(path: &Path, config: &Config) -> UResult<()> {
    if path.as_os_str().is_empty() {
        return Err(USimpleError::new(
            1,
            translate!("mkdir-error-empty-directory-name"),
        ));
    }
    // Special case to match GNU's behavior:
    // mkdir -p foo/. should work and just create foo/
    // std::fs::create_dir("foo/."); fails in pure Rust,
    // which is the expected result without -p
    let path_buf = if config.recursive {
        dir_strip_dot_for_creation(path)
    } else {
        path.to_path_buf()
    };
    let path = path_buf.as_path();
    create_dir(path, false, config)
}

// Create a directory at the given path.
// Uses iterative approach instead of recursion to avoid stack overflow with deep nesting.
fn create_dir(path: &Path, is_parent: bool, config: &Config) -> UResult<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }

    // Iterative implementation: collect all directories to create, then create them
    // This avoids stack overflow with deeply nested directories
    if config.recursive {
        // Pre-allocate approximate capacity to avoid reallocations
        let mut dirs_to_create = Vec::with_capacity(16);

        // First pass: collect all parent directories
        dirs_to_create.extend(
            path.ancestors()
                .skip(1)
                .take_while(|path| !path.as_os_str().is_empty()),
        );

        // Second pass: create directories from root to leaf, without a
        // stat of each one first.
        for dir in dirs_to_create.into_iter().rev() {
            if let Err(err) = create_single_dir(dir, true, config) {
                return create_beyond_path_max(dir, path, config, err);
            }
        }
    }

    // Create the target directory
    create_single_dir(path, is_parent, config)
        .or_else(|err| create_beyond_path_max(path, path, config, err))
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

/// Mode to pass to `mkdir(2)`, and the umask to install while calling it.
#[cfg_attr(not(unix), allow(unused_variables))]
fn creation_mode(is_parent: bool, config: &Config) -> (u32, u32) {
    #[cfg(unix)]
    let (mkdir_mode, shaped_umask) = {
        let umask = mode::get_umask();
        if is_parent {
            // Parent directories are never affected by -m (matches GNU behavior).
            // We pass 0o777 as the mode and shape the umask so it cannot block
            // owner write or execute (u+wx), ensuring the owner can traverse and
            // write into the parent to create children. All other umask bits are
            // preserved so the kernel applies them — and any default ACL on the
            // grandparent — through the normal mkdir(2) path.
            (DEFAULT_PERM, umask & !0o300)
        } else {
            match config.mode {
                // Explicit -m: shape umask so it cannot block explicitly requested bits.
                Some(m) => (m, umask & !m),
                // No -m: leave umask fully intact; kernel applies umask + ACL naturally.
                None => (DEFAULT_PERM, umask),
            }
        }
    };
    #[cfg(not(unix))]
    let (mkdir_mode, shaped_umask) = (config.mode.unwrap_or(DEFAULT_PERM), 0u32);

    (mkdir_mode, shaped_umask)
}

/// Install the context that `-Z` or `--context` gives to a new directory.
#[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
fn creation_context(
    path: &Path,
    mkdir_mode: u32,
    config: &Config,
) -> UResult<uucore::selinux::FsCreateContext> {
    let mode = uucore::libc::S_IFDIR | mkdir_mode as uucore::libc::mode_t;
    uucore::selinux::FsCreateContext::new(path, Some(mode), config.context)
        .map_err(|e| USimpleError::new(1, e.to_string()))
}

fn cannot_create(path: &Path) -> String {
    translate_text!("mkdir-error-cannot-create-directory", "path" => locale_aware_c_single_escape(path))
}

fn print_created(path: &Path) -> UResult<()> {
    writeln!(
        stdout(),
        "{}",
        translate!("mkdir-verbose-created-directory", "util_name" => "mkdir", "path" => path.quote())
    )?;
    Ok(())
}

// Helper function to create a single directory with appropriate permissions
fn create_single_dir(path: &Path, is_parent: bool, config: &Config) -> UResult<()> {
    let (mkdir_mode, shaped_umask) = creation_mode(is_parent, config);

    // Label the directory at creation, as GNU does; relabelling after leaves a window.
    #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
    let _selinux_guard = if config.set_security_context && uucore::selinux::is_selinux_enabled() {
        // Looking up the default context is costly, so skip parents that
        // already exist.
        if is_parent && config.context.is_none() && path.is_dir() {
            return Ok(());
        }
        Some(creation_context(path, mkdir_mode, config)?)
    } else {
        None
    };

    match create_dir_with_mode(path, mkdir_mode, shaped_umask) {
        Ok(()) => {
            if config.verbose {
                print_created(path)?;
            }

            // Apply SMACK context if requested
            #[cfg(all(feature = "smack", target_os = "linux"))]
            if config.set_security_context {
                uucore::smack::set_smack_label_and_cleanup(path, config.context, |p| {
                    std::fs::remove_dir(p)
                })?;
            }
            Ok(())
        }

        // A parent that is not a directory fails the next mkdir instead.
        Err(e) if is_parent && e.kind() == ErrorKind::AlreadyExists => Ok(()),
        // An existing directory can fail with another error, such as `C:\`
        // on Windows, which gives access denied.
        Err(_) if config.recursive && path.is_dir() => Ok(()),
        Err(e) => {
            #[cfg(unix)]
            let (path, e) = blame_dangling_parent(path, e, config);
            Err(e.map_err_context(|| cannot_create(path)))
        }
    }
}

/// With `-p`, report a parent that is a dangling or looping symlink.
#[cfg(unix)]
fn blame_dangling_parent<'a>(
    path: &'a Path,
    err: std::io::Error,
    config: &Config,
) -> (&'a Path, std::io::Error) {
    let errno = match err.raw_os_error() {
        Some(uucore::libc::ENOENT) => uucore::libc::EEXIST,
        Some(uucore::libc::ELOOP) => uucore::libc::ELOOP,
        _ => return (path, err),
    };
    match path.parent() {
        Some(parent)
            if config.recursive
                && (is_too_long(parent)
                    || parent.symlink_metadata().is_ok_and(|m| m.is_symlink()))
                && !parent.exists() =>
        {
            (parent, std::io::Error::from_raw_os_error(errno))
        }
        _ => (path, err),
    }
}

/// Whether `path` itself is rejected with `ENAMETOOLONG`.
#[cfg(unix)]
fn is_too_long(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| e.kind() == ErrorKind::InvalidFilename)
}

/// With `-p`, create `first`, which failed with `err`, and the directories
/// below it down to `target` when `first` is too long to be passed to
/// `mkdir(2)`: each one is created relative to its parent instead.
#[cfg(all(unix, not(target_os = "redox")))]
fn create_beyond_path_max(
    first: &Path,
    target: &Path,
    config: &Config,
    err: Box<dyn uucore::error::UError>,
) -> UResult<()> {
    use uucore::safe_traversal::{DirFd, SymlinkBehavior::Follow};

    let Some(anchor) = first
        .parent()
        .filter(|_| config.recursive && is_too_long(first))
    else {
        return Err(err);
    };
    let anchor_len = anchor.as_os_str().len();
    let anchor = if anchor_len == 0 {
        Path::new(".")
    } else {
        anchor
    };
    // The policy only lists absolute names, and the kernel cannot resolve a
    // name this long, so extend the resolved name of the anchor.
    #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
    let mut policy_path = std::fs::canonicalize(anchor).unwrap_or_else(|_| anchor.to_path_buf());

    let dirs: Vec<&Path> = target
        .ancestors()
        .take_while(|dir| dir.as_os_str().len() > anchor_len)
        .collect();
    let mut opened = DirFd::open_anchor(anchor);
    for (depth, dir) in dirs.into_iter().enumerate().rev() {
        let is_parent = depth > 0;
        let parent = match opened {
            Ok(parent) => parent,
            Err(e) => {
                let (path, e) = blame_dangling_parent(dir, e, config);
                return Err(e.map_err_context(|| cannot_create(path)));
            }
        };
        // Only a path that ends in `..` has no file name.
        let name = dir.file_name().unwrap_or("..".as_ref());
        let (mkdir_mode, shaped_umask) = creation_mode(is_parent, config);

        #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
        let _selinux_guard = {
            if name == ".." {
                policy_path.pop();
            } else {
                policy_path.push(name);
            }
            if config.set_security_context && uucore::selinux::is_selinux_enabled() {
                Some(creation_context(&policy_path, mkdir_mode, config)?)
            } else {
                None
            }
        };

        match mode::with_umask(shaped_umask, || parent.mkdir_at(name, mkdir_mode)) {
            Ok(()) => {
                if config.verbose {
                    print_created(dir)?;
                }
                // Label it through its parent, as the path is too long.
                #[cfg(all(feature = "smack", target_os = "linux"))]
                if config.set_security_context {
                    use std::os::fd::AsFd;
                    let path = uucore::safe_traversal::proc_fd_path(parent.as_fd()).join(name);
                    uucore::smack::set_smack_label_and_cleanup(path, config.context, |_| {
                        parent.unlink_at(name, true)
                    })?;
                }
            }
            Err(e)
                if is_parent && e.kind() == ErrorKind::AlreadyExists
                    || parent.metadata_at(name, Follow).is_ok_and(|m| m.is_dir()) => {}
            Err(e) => return Err(e.map_err_context(|| cannot_create(dir))),
        }
        if !is_parent {
            break;
        }
        opened = parent.open_subdir(name, Follow);
    }
    Ok(())
}

/// Without `mkdirat`, a path that is too long cannot be created.
#[cfg(not(all(unix, not(target_os = "redox"))))]
fn create_beyond_path_max(
    _first: &Path,
    _target: &Path,
    _config: &Config,
    err: Box<dyn uucore::error::UError>,
) -> UResult<()> {
    Err(err)
}
