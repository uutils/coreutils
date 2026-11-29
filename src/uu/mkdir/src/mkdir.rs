// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) ugoa cmode ENAMETOOLONG mkdirat setxattr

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
    NameTooLong(std::io::Error),
    Other(Box<dyn uucore::error::UError>),
}

// Create a directory at the given path.
// Uses iterative approach instead of recursion to avoid stack overflow with deep nesting.
fn create_dir(path: &Path, is_parent: bool, config: &Config) -> UResult<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }

    if !config.recursive {
        return create_single_dir(path, is_parent, config).map_err(|err| match err {
            MkdirError::NameTooLong(err) => cannot_create(path, err),
            MkdirError::Other(err) => err,
        });
    }

    // Create parents from the root down. A path longer than PATH_MAX cannot be
    // passed to mkdir(2) even when every component is short, so the rest of the
    // chain is created relative to the last directory that could be named.
    let mut last_anchor = None;
    let ancestors: Vec<&Path> = path
        .ancestors()
        .skip(1)
        .take_while(|dir| !dir.as_os_str().is_empty())
        .collect();
    for dir in ancestors.into_iter().rev() {
        if dir.exists() {
            last_anchor = Some(dir);
            continue;
        }
        match create_single_dir(dir, true, config) {
            Ok(()) => last_anchor = Some(dir),
            Err(MkdirError::NameTooLong(err)) => {
                return create_beyond_path_max(last_anchor, path, config, err);
            }
            Err(MkdirError::Other(err)) => return Err(err),
        }
    }

    match create_single_dir(path, is_parent, config) {
        Ok(()) => Ok(()),
        Err(MkdirError::NameTooLong(err)) => create_beyond_path_max(last_anchor, path, config, err),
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

/// Label the directory at creation, as GNU does; relabelling after leaves a
/// window. The context stays installed until the returned guard is dropped.
#[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
fn selinux_creation_context(
    path: &Path,
    mkdir_mode: u32,
    config: &Config,
) -> UResult<Option<uucore::selinux::FsCreateContext>> {
    if !config.set_security_context || !uucore::selinux::is_selinux_enabled() {
        return Ok(None);
    }
    let mode = uucore::libc::S_IFDIR | mkdir_mode as uucore::libc::mode_t;
    uucore::selinux::FsCreateContext::new(path, Some(mode), config.context)
        .map(Some)
        .map_err(|e| USimpleError::new(1, e.to_string()))
}

fn create_single_dir(path: &Path, is_parent: bool, config: &Config) -> Result<(), MkdirError> {
    let (mkdir_mode, shaped_umask) = creation_mode(is_parent, config);

    #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
    let _selinux_guard =
        selinux_creation_context(path, mkdir_mode, config).map_err(MkdirError::Other)?;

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
        // ENAMETOOLONG on Unix.
        Err(e) if e.kind() == std::io::ErrorKind::InvalidFilename => {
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
/// `anchor` is the deepest directory whose path still fits in `PATH_MAX`, and
/// `too_long` the error from creating the first directory below it.
#[cfg(all(unix, not(target_os = "redox")))]
fn create_beyond_path_max(
    anchor: Option<&Path>,
    target: &Path,
    config: &Config,
    too_long: std::io::Error,
) -> UResult<()> {
    use std::path::Component;
    use uucore::safe_traversal::{DirFd, SymlinkBehavior};

    let Some(anchor) = anchor else {
        return Err(cannot_create(target, too_long));
    };

    let mut parent = DirFd::open_anchor(anchor).map_err(|err| cannot_create(anchor, err))?;
    let mut logical = anchor.to_path_buf();
    // The policy only lists absolute names, and the full name is too long to
    // be resolved by the kernel, so build it from the anchor.
    #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
    let mut policy_path = std::fs::canonicalize(anchor).unwrap_or_else(|_| anchor.to_path_buf());
    let rest: Vec<Component> = target
        .components()
        .skip(anchor.components().count())
        .collect();

    for (idx, component) in rest.iter().enumerate() {
        let is_leaf = idx + 1 == rest.len();
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                logical.push("..");
                #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
                policy_path.pop();
                parent = parent
                    .open_subdir(OsStr::new(".."), SymlinkBehavior::Follow)
                    .map_err(|err| cannot_create(&logical, err))?;
            }
            Component::Normal(name) => {
                logical.push(name);
                #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
                policy_path.push(name);
                let (mkdir_mode, shaped_umask) = creation_mode(!is_leaf, config);
                #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
                let selinux_guard = selinux_creation_context(&policy_path, mkdir_mode, config)?;
                let created = mode::with_umask(shaped_umask, || parent.mkdir_at(name, mkdir_mode));
                #[cfg(all(feature = "selinux", any(target_os = "android", target_os = "linux")))]
                drop(selinux_guard);
                match created {
                    Ok(()) => {
                        if config.verbose {
                            writeln!(
                                stdout(),
                                "{}",
                                translate!("mkdir-verbose-created-directory", "util_name" => "mkdir", "path" => logical.quote())
                            )?;
                        }
                        // The name is too long for a path-based setxattr, so
                        // go through the descriptor of the parent.
                        #[cfg(all(feature = "smack", target_os = "linux"))]
                        if config.set_security_context {
                            use std::os::fd::AsFd;
                            let created =
                                uucore::safe_traversal::proc_fd_path(parent.as_fd()).join(name);
                            uucore::smack::set_smack_label_and_cleanup(
                                created,
                                config.context,
                                |_| parent.unlink_at(name, true),
                            )?;
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        let is_dir = parent
                            .metadata_at(name, SymlinkBehavior::Follow)
                            .map_err(|stat_err| cannot_create(&logical, stat_err))?
                            .is_dir();
                        if !is_dir {
                            return Err(cannot_create(&logical, err));
                        }
                    }
                    Err(err) => return Err(cannot_create(&logical, err)),
                }
                if !is_leaf {
                    // Like `mkdir -p`, follow a symlink to a directory.
                    parent = parent
                        .open_subdir(name, SymlinkBehavior::Follow)
                        .map_err(|err| cannot_create(&logical, err))?;
                }
            }
            // `anchor` is an ancestor of `target`, so only relative parts remain.
            Component::RootDir | Component::Prefix(_) => {
                return Err(cannot_create(&logical, too_long));
            }
        }
    }
    Ok(())
}

/// Without `mkdirat`, a path that is too long cannot be created.
#[cfg(not(all(unix, not(target_os = "redox"))))]
fn create_beyond_path_max(
    _anchor: Option<&Path>,
    target: &Path,
    _config: &Config,
    too_long: std::io::Error,
) -> UResult<()> {
    Err(cannot_create(target, too_long))
}
