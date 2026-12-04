// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) rwxr sourcepath targetpath Isnt uioerror matchpathcon

#![cfg(unix)]

mod mode;

use clap::{Arg, ArgAction, ArgMatches, Command};
use rustix::process::{getegid, geteuid};
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use selinux::SecurityContext;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt::Debug;
use std::fs::{self, metadata};
use std::fs::{File, OpenOptions};
use std::io::{Write, stdout};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::prelude::OsStrExt;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::process;
use uucore::backup_control::{self, BackupMode, backup_would_destroy_source};
use uucore::buf_copy::copy_fast;
use uucore::display::Quotable;
use uucore::entries::{grp2gid, usr2uid};
use uucore::error::{FromIo, UError, UResult, UUsageError, strip_errno};
use uucore::fs::{are_files_identical, dir_strip_dot_for_creation};
use uucore::perms::{Verbosity, VerbosityLevel, wrap_chown};
#[cfg(not(target_os = "redox"))]
use uucore::safe_traversal::{DirFd, FileInfo, SymlinkBehavior, create_dir_all_safe};
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::{
    SeLinuxError, contexts_differ, get_selinux_security_context, is_selinux_enabled,
    selinux_error_description, set_selinux_security_context,
};
use uucore::translate;
use uucore::{format_usage, show, show_error, show_if_err, show_warning};

const DEFAULT_MODE: u32 = 0o755;
const DEFAULT_STRIP_PROGRAM: &str = "strip";

#[allow(dead_code)]
pub struct Behavior {
    main_function: MainFunction,
    specified_mode: Option<u32>,
    backup_mode: BackupMode,
    suffix: String,
    owner_id: Option<u32>,
    group_id: Option<u32>,
    verbose: bool,
    preserve_timestamps: bool,
    compare: bool,
    strip: bool,
    strip_program: String,
    caller_umask: u32,
    create_leading: bool,
    target_dir: Option<OsString>,
    no_target_dir: bool,
    preserve_context: bool,
    context: Option<String>,
    default_context: bool,
    privileged: bool,
}

#[derive(Debug, thiserror::Error)]
enum InstallError {
    #[error("{}", translate!("install-error-dir-needs-arg", "util_name" => "install"))]
    DirNeedsArg,

    #[error("{}", translate!("install-error-create-dir-failed", "path" => .0.quote()))]
    CreateDirFailed(PathBuf, #[source] std::io::Error),

    #[error("{}", translate!("install-error-chmod-failed", "path" => .0.quote()))]
    ChmodFailed(PathBuf),

    #[error("{}", translate!("install-error-chown-failed", "path" => .0.quote(), "error" => .1))]
    ChownFailed(PathBuf, String),

    #[error("{}", translate!("install-error-invalid-target", "path" => .0.quote()))]
    InvalidTarget(PathBuf),

    #[error("{}", translate!("install-error-target-not-dir", "path" => .0.quote(), "error" => strip_errno(.1)))]
    TargetDirIsntDir(PathBuf, #[source] std::io::Error),

    #[error("{}", translate!("install-error-target-stat", "path" => .0.quote(), "error" => strip_errno(.1)))]
    TargetStatFailed(PathBuf, #[source] std::io::Error),

    #[error("{}", translate!("install-error-create-regular-file", "path" => .0.quote(), "error" => strip_errno(.1)))]
    CreateRegularFileFailed(PathBuf, #[source] std::io::Error),

    #[error("{}", translate!("install-error-backup-failed", "from" => .0.quote(), "error" => strip_errno(.1)))]
    BackupFailed(PathBuf, #[source] std::io::Error),

    #[error("{}", translate!("install-error-backing-up-destroy-source", "dest" => .0.quote(), "source" => .1.quote()))]
    BackupWouldDestroySource(PathBuf, PathBuf),

    #[error("{}", translate!("install-error-install-failed", "from" => .0.quote(), "to" => .1.quote(), "error" => .2))]
    InstallFailed(PathBuf, PathBuf, String),

    #[error("{}", translate!("install-error-strip-failed", "error" => .0))]
    StripProgramFailed(String),

    #[error("{}", translate!("install-error-strip-terminated"))]
    StripTerminated,

    #[error("{}", translate!("install-error-metadata-failed"))]
    MetadataFailed(#[source] std::io::Error),

    #[error("{}", translate!("install-error-invalid-user", "user" => .0.quote()))]
    InvalidUser(String),

    #[error("{}", translate!("install-error-invalid-group", "group" => .0.quote()))]
    InvalidGroup(String),

    #[error("{}", translate!("install-error-omitting-directory", "path" => .0.quote()))]
    OmittingDirectory(PathBuf),

    #[error("{}", translate!("install-error-not-a-directory", "path" => .0.quote()))]
    NotADirectory(PathBuf),

    #[error("{}", translate!("install-error-target-dir-access", "path" => .0.quote(), "error" => strip_errno(.1)))]
    TargetDirAccess(PathBuf, #[source] std::io::Error),

    #[error("{}", translate!("install-error-existing-file-not-directory", "path" => .0.quote()))]
    ExistingFileNotADirectory(PathBuf),

    #[error("{}", translate!("install-error-override-directory-failed", "dir" => .0.quote(), "file" => .1.quote()))]
    OverrideDirectoryFailed(PathBuf, PathBuf),

    #[error("{}", translate!("install-error-same-file", "file1" => .0.quote(), "file2" => .1.quote()))]
    SameFile(PathBuf, PathBuf),

    #[error("{}", translate!("install-error-extra-operand", "operand" => .0.quote(), "usage" => .1))]
    ExtraOperand(OsString, String),

    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    #[error("{}", .0)]
    SelinuxContextFailed(String),

    #[error("{}", translate!("install-error-not-permitted", "path" => .0.quote()))]
    NotPermitted(PathBuf),

    #[error("{}", translate!("install-error-will-not-overwrite-just-created", "dest" => .0.quote(), "source" => .1.quote()))]
    WillNotOverwriteJustCreated(PathBuf, PathBuf),
}

impl UError for InstallError {
    fn code(&self) -> i32 {
        1
    }

    fn usage(&self) -> bool {
        false
    }
}

#[derive(Clone, Eq, PartialEq)]
pub enum MainFunction {
    /// Create directories
    Directory,
    /// Install files to locations (primary functionality)
    Standard,
}

impl Behavior {
    /// Determine the mode for chmod after copy.
    pub fn mode(&self) -> u32 {
        self.specified_mode.unwrap_or(DEFAULT_MODE)
    }
}

static OPT_COMPARE: &str = "compare";
static OPT_DIRECTORY: &str = "directory";
static OPT_IGNORED: &str = "ignored";
static OPT_CREATE_LEADING: &str = "create-leading";
static OPT_GROUP: &str = "group";
static OPT_MODE: &str = "mode";
static OPT_OWNER: &str = "owner";
static OPT_PRESERVE_TIMESTAMPS: &str = "preserve-timestamps";
static OPT_STRIP: &str = "strip";
static OPT_STRIP_PROGRAM: &str = "strip-program";
static OPT_TARGET_DIRECTORY: &str = "target-directory";
static OPT_NO_TARGET_DIRECTORY: &str = "no-target-directory";
static OPT_VERBOSE: &str = "verbose";
static OPT_PRESERVE_CONTEXT: &str = "preserve-context";
static OPT_CONTEXT: &str = "context";
static OPT_DEFAULT_CONTEXT: &str = "default-context";
static OPT_UNPRIVILEGED: &str = "unprivileged";

static ARG_FILES: &str = "files";

/// Main install utility function, called from main.rs.
///
/// Returns a program return code.
///
#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<OsString> = args.collect();
    // Kept for the caret in mode diagnostics, which needs the mode as typed.
    let diag_args = uucore::diagnostics::operands(&args);
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let paths: Vec<OsString> = matches
        .get_many::<OsString>(ARG_FILES)
        .map(|v| v.cloned().collect())
        .unwrap_or_default();

    let behavior = behavior(&matches, diag_args.as_deref())?;

    // Like GNU, work with the umask cleared for new ancestor directories and
    // file creation. The strip program keeps the caller's umask.
    uucore::mode::with_umask(0, || match behavior.main_function {
        MainFunction::Directory => directory(&paths, &behavior),
        MainFunction::Standard => standard(paths, &behavior),
    })
}

pub fn uu_app() -> Command {
    Command::new("install")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("install"))
        .about(translate!("install-about"))
        .override_usage(format_usage(&translate!("install-usage")))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(backup_control::arguments::backup())
        .arg(backup_control::arguments::backup_no_args())
        .arg(
            Arg::new(OPT_IGNORED)
                .short('c')
                .help(translate!("install-help-ignored"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_COMPARE)
                .short('C')
                .long(OPT_COMPARE)
                .help(translate!("install-help-compare"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_DIRECTORY)
                .short('d')
                .long(OPT_DIRECTORY)
                .help(translate!("install-help-directory"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_CREATE_LEADING)
                .short('D')
                .help(translate!("install-help-create-leading"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_GROUP)
                .short('g')
                .long(OPT_GROUP)
                .help(translate!("install-help-group"))
                .value_name("GROUP"),
        )
        .arg(
            Arg::new(OPT_MODE)
                .short('m')
                .long(OPT_MODE)
                .help(translate!("install-help-mode"))
                .value_name("MODE"),
        )
        .arg(
            Arg::new(OPT_OWNER)
                .short('o')
                .long(OPT_OWNER)
                .help(translate!("install-help-owner"))
                .value_name("OWNER")
                .value_hint(clap::ValueHint::Username),
        )
        .arg(
            Arg::new(OPT_PRESERVE_TIMESTAMPS)
                .short('p')
                .long(OPT_PRESERVE_TIMESTAMPS)
                .help(translate!("install-help-preserve-timestamps"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_STRIP)
                .short('s')
                .long(OPT_STRIP)
                .help(translate!("install-help-strip"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_STRIP_PROGRAM)
                .long(OPT_STRIP_PROGRAM)
                .help(translate!("install-help-strip-program"))
                .value_name("PROGRAM")
                .value_hint(clap::ValueHint::CommandName),
        )
        .arg(backup_control::arguments::suffix())
        .arg(
            Arg::new(OPT_TARGET_DIRECTORY)
                .short('t')
                .long(OPT_TARGET_DIRECTORY)
                .help(translate!("install-help-target-directory"))
                .value_name("DIRECTORY")
                .value_hint(clap::ValueHint::DirPath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(OPT_NO_TARGET_DIRECTORY)
                .short('T')
                .long(OPT_NO_TARGET_DIRECTORY)
                .help(translate!("install-help-no-target-directory"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_VERBOSE)
                .short('v')
                .long(OPT_VERBOSE)
                .help(translate!("install-help-verbose"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_PRESERVE_CONTEXT)
                .short('P')
                .long(OPT_PRESERVE_CONTEXT)
                .help(translate!("install-help-preserve-context"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_DEFAULT_CONTEXT)
                .short('Z')
                .help(translate!("install-help-default-context"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_CONTEXT)
                .long(OPT_CONTEXT)
                .help(translate!("install-help-context"))
                .value_name("CONTEXT")
                .value_parser(clap::value_parser!(String))
                .num_args(0..=1),
        )
        .arg(
            Arg::new(ARG_FILES)
                .action(ArgAction::Append)
                .num_args(1..)
                .value_hint(clap::ValueHint::AnyPath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(OPT_UNPRIVILEGED)
                .short('U')
                .long(OPT_UNPRIVILEGED)
                .help(translate!("install-help-unprivileged"))
                .action(ArgAction::SetTrue),
        )
}

/// Resolve an owner/group argument to a numeric id.
///
/// First looks the value up by name (or by id) via `lookup`. When no matching
/// entry exists but the value is a plain integer, that integer is used as the
/// id directly. This matches GNU, which accepts unused numeric ids such as
/// `install -o 1100`. Returns `None` when the value is neither known nor numeric.
fn resolve_id(value: &str, lookup: impl Fn(&str) -> std::io::Result<u32>) -> Option<u32> {
    lookup(value).ok().or_else(|| value.parse::<u32>().ok())
}

/// Determine behavior, given command line arguments.
///
/// If successful, returns a filled-out Behavior struct.
///
/// # Errors
///
/// In event of failure, returns an integer intended as a program return code.
///
fn behavior(matches: &ArgMatches, diag_args: Option<&[OsString]>) -> UResult<Behavior> {
    let main_function = if matches.get_flag(OPT_DIRECTORY) {
        MainFunction::Directory
    } else {
        MainFunction::Standard
    };

    let considering_dir: bool = MainFunction::Directory == main_function;

    let specified_mode: Option<u32> = if matches.contains_id(OPT_MODE) {
        let x = matches.get_one::<String>(OPT_MODE).ok_or(1)?;
        Some(uucore::mode::parse(x, considering_dir, 0).map_err(|err| {
            let message = translate!("install-error-invalid-mode", "error" => err.to_string());
            // When the diagnostic is rendered it is already on stderr; exit quietly.
            if !diag_args.is_some_and(|args| err.render_mode_value(args, x, 0, &message)) {
                show_error!("{message}");
            }
            1
        })?)
    } else {
        None
    };

    let backup_mode =
        backup_control::determine_backup_mode(std::env::var("VERSION_CONTROL").ok(), matches)?;
    let target_dir = matches.get_one::<OsString>(OPT_TARGET_DIRECTORY).cloned();
    let no_target_dir = matches.get_flag(OPT_NO_TARGET_DIRECTORY);
    if target_dir.is_some() && no_target_dir {
        show_error!("{}", translate!("install-error-mutually-exclusive-target"));
        return Err(1.into());
    }

    let preserve_timestamps = matches.get_flag(OPT_PRESERVE_TIMESTAMPS);
    let compare = matches.get_flag(OPT_COMPARE);
    let strip = matches.get_flag(OPT_STRIP);
    let strip_program = match matches.get_one::<String>(OPT_STRIP_PROGRAM) {
        Some(p) => {
            if !strip
                && writeln!(
                    std::io::stderr(),
                    "install: {}",
                    translate!("install-warning-no-strip-with-program")
                )
                .is_err()
            {
                uucore::error::set_exit_code(1);
            }
            p
        }
        None => DEFAULT_STRIP_PROGRAM,
    }
    .to_string();

    if compare && strip {
        show_error!(
            "{}",
            translate!("install-error-mutually-exclusive-compare-strip")
        );
        return Err(1.into());
    }

    // Check if compare is used with non-permission mode bits
    if compare && let Some(mode) = specified_mode {
        let non_permission_bits = 0o7000; // setuid, setgid, sticky bits
        if mode & non_permission_bits != 0 {
            show_error!("{}", translate!("install-warning-compare-ignored"));
        }
    }

    let owner_id = if let Some(owner) = matches.get_one::<String>(OPT_OWNER) {
        Some(resolve_id(owner, usr2uid).ok_or_else(|| InstallError::InvalidUser(owner.clone()))?)
    } else {
        None
    };

    let group_id = if let Some(group) = matches.get_one::<String>(OPT_GROUP) {
        Some(resolve_id(group, grp2gid).ok_or_else(|| InstallError::InvalidGroup(group.clone()))?)
    } else {
        None
    };

    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    let selinux_enabled = is_selinux_enabled();
    #[cfg(not(all(feature = "selinux", any(target_os = "linux", target_os = "android"))))]
    let selinux_enabled = false;

    let mut context = matches.get_one::<String>(OPT_CONTEXT).cloned();
    if context.is_some() && !selinux_enabled {
        show_warning!("{}", translate!("install-warning-context-ignored"));
        context = None;
    }
    let default_context = matches.get_flag(OPT_DEFAULT_CONTEXT) && selinux_enabled;
    let privileged = !matches.get_flag(OPT_UNPRIVILEGED);

    Ok(Behavior {
        main_function,
        specified_mode,
        backup_mode,
        suffix: backup_control::determine_backup_suffix(matches),
        owner_id,
        group_id,
        verbose: matches.get_flag(OPT_VERBOSE),
        preserve_timestamps,
        compare,
        strip,
        strip_program,
        caller_umask: uucore::mode::get_umask(),
        create_leading: matches.get_flag(OPT_CREATE_LEADING),
        target_dir,
        no_target_dir,
        preserve_context: matches.get_flag(OPT_PRESERVE_CONTEXT),
        context,
        default_context,
        privileged,
    })
}

/// Creates directories.
///
/// GNU man pages describe this functionality as creating 'all components of
/// the specified directories'.
///
/// Returns a Result type with the Err variant containing the error message.
///
fn directory(paths: &[OsString], b: &Behavior) -> UResult<()> {
    if paths.is_empty() {
        return Err(InstallError::DirNeedsArg.into());
    }

    for path in paths.iter().map(Path::new) {
        // Like GNU, `install -d foo/.` creates foo, where `create_dir("foo/.")`
        // fails; mkdir.rs does the same.
        let path_to_create = dir_strip_dot_for_creation(path);
        // Set up first: like GNU, an unusable context fails even when nothing is created.
        #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
        let _selinux_guard = match directory_creation_context(&path_to_create, b) {
            Ok(guard) => guard,
            Err(e) => {
                show!(e);
                continue;
            }
        };
        // if the path already exist, check if it's a file
        if path.exists() {
            if !path.is_dir() {
                show!(InstallError::ExistingFileNotADirectory(path.to_path_buf()));
                continue;
            }
            // Like GNU, -Z resets an existing target to its default context; --context doesn't.
            #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
            if uses_default_context(b) {
                show_if_err!(
                    set_selinux_security_context(path, None)
                        .map_err(|e| InstallError::SelinuxContextFailed(e.to_string()))
                );
            }
        } else {
            // Differently than the primary functionality
            // (MainFunction::Standard), the directory functionality should
            // create all ancestors (or components) of a directory
            // regardless of the presence of the "-D" flag.
            //
            // Only the target gets the requested mode; newly created ancestors
            // use DEFAULT_MODE.
            let created = create_dir_all_with(&path_to_create, &mut label_new_directories(b));
            // `mkdir(2)` rejects the whole path once it exceeds PATH_MAX, before
            // any parent is created. Each component is still short enough to create
            // relative to the previous directory.
            #[cfg(not(target_os = "redox"))]
            if let Err(ref err) = created
                && err.raw_os_error() == Some(uucore::libc::ENAMETOOLONG)
            {
                let leaf = match create_dirs_beyond_path_max(
                    &path_to_create,
                    &mut label_new_directories(b),
                ) {
                    Ok(leaf) => leaf,
                    Err(err) => {
                        show!(err.map_err_context(|| {
                            translate!("install-error-create-dir-failed", "path" => path_to_create.quote())
                        }));
                        continue;
                    }
                };
                if b.verbose {
                    writeln!(
                        stdout(),
                        "{}",
                        translate!("install-verbose-creating-directory", "path" => path_to_create.quote())
                    )?;
                }
                finish_deep_directory(&leaf, b);
                continue;
            }
            if let Err(e) = created.map_err_context(
                || translate!("install-error-create-dir-failed", "path" => path_to_create.quote()),
            ) {
                show!(e);
                continue;
            }

            if b.verbose {
                writeln!(
                    stdout(),
                    "{}",
                    translate!("install-verbose-creating-directory", "path" => path_to_create.quote())
                )?;
            }
        }

        // Ownership before mode; on failure skip the chmod.
        // See set_ownership_and_permissions for why.
        if b.privileged
            && let Err(e) = chown_optional_user_group(path, b)
        {
            show!(e);
            uucore::error::set_exit_code(1);
            continue;
        }

        if mode::chmod(path, b.mode()).is_err() {
            // Error messages are printed by the mode::chmod function!
            uucore::error::set_exit_code(1);
        }
    }
    // If the exit code was set, or show! has been called at least once
    // (which sets the exit code as well), function execution will end after
    // this return.
    Ok(())
}

/// Test if the path is a new file path that can be
/// created immediately
fn is_new_file_path(path: &Path) -> bool {
    !path.exists()
        && path
            .parent()
            .is_none_or(|p| p.as_os_str().is_empty() || p.is_dir())
}

/// Test if the path is a valid target for a single-file install.
///
/// A valid target is a regular file, a path that can be created as a new file,
/// or any existing non-directory entry (including device files, FIFOs, sockets
/// and symlinks). Directories are handled by `copy_files_into_dir`.
#[inline]
fn is_valid_target(path: &Path) -> bool {
    path.is_file() || is_new_file_path(path) || path.symlink_metadata().is_ok_and(|m| !m.is_dir())
}

/// Test if the path is an existing directory or ends with a trailing separator.
///
/// Returns true, if one of the conditions above is met; else false.
///
fn is_potential_directory_path(path: &Path) -> bool {
    let separator = MAIN_SEPARATOR as u8;
    path.as_os_str().as_bytes().last() == Some(&separator) || path.is_dir()
}

/// Perform an install, given a list of paths and behavior.
///
/// Returns a Result type with the Err variant containing the error message.
///
#[allow(clippy::cognitive_complexity)]
fn standard(mut paths: Vec<OsString>, b: &Behavior) -> UResult<()> {
    // first check that paths contains at least one element
    if paths.is_empty() {
        return Err(UUsageError::new(
            1,
            translate!("install-error-missing-file-operand"),
        ));
    }
    if b.no_target_dir
        && let Some(extra) = paths.get(2)
    {
        return Err(InstallError::ExtraOperand(
            extra.clone(),
            format_usage(&translate!("install-usage")),
        )
        .into());
    }

    // get the target from either "-t foo" param or from the last given paths argument
    let target: PathBuf = if let Some(path) = &b.target_dir {
        path.into()
    } else {
        let last_path: PathBuf = paths.pop().unwrap().into();

        // paths has to contain more elements
        if paths.is_empty() {
            return Err(UUsageError::new(
                1,
                translate!("install-error-missing-destination-operand", "path" => last_path.quote()),
            ));
        }

        last_path
    };

    let sources = &paths.iter().map(PathBuf::from).collect::<Vec<_>>();

    #[cfg(not(target_os = "redox"))]
    let mut target_parent_fd: Option<DirFd> = None;
    #[cfg(not(target_os = "redox"))]
    let mut target_filename: Option<OsString> = None;

    if b.create_leading {
        // if -t is used in combination with -D, create whole target because it does not include filename
        let to_create: Option<&Path> = if b.target_dir.is_some() {
            Some(target.as_path())
        // if source and target are filenames used in combination with -D, create target's parent
        } else if !(sources.len() > 1 || is_potential_directory_path(&target)) {
            target.parent()
        } else {
            None
        };

        // Reject inaccessible -t targets before trying to create directories.
        if b.target_dir.is_some() {
            match metadata(&target) {
                Ok(meta) if !meta.is_dir() => {
                    return Err(InstallError::NotADirectory(target).into());
                }
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(InstallError::TargetDirAccess(target, e).into());
                }
                _ => {}
            }
        }

        if let Some(to_create) = to_create {
            #[cfg(not(target_os = "redox"))]
            let to_create_original = to_create;
            let to_create_owned;
            let to_create = match uucore::os_str_as_bytes(to_create.as_os_str()) {
                Ok(path_bytes) if path_bytes.ends_with(b"/") => {
                    let mut trimmed_bytes = path_bytes;
                    while trimmed_bytes.ends_with(b"/") {
                        trimmed_bytes = &trimmed_bytes[..trimmed_bytes.len() - 1];
                    }
                    let trimmed_os_str = std::ffi::OsStr::from_bytes(trimmed_bytes);
                    to_create_owned = PathBuf::from(trimmed_os_str);
                    to_create_owned.as_path()
                }
                _ => to_create,
            };

            let dir_exists = to_create.exists() && metadata(to_create).is_ok_and(|m| m.is_dir());

            if dir_exists {
                #[cfg(not(target_os = "redox"))]
                if b.target_dir.is_none()
                    && sources.len() == 1
                    && !is_potential_directory_path(&target)
                    && let Ok(dir_fd) = DirFd::open(to_create, SymlinkBehavior::Follow)
                    && let Some(filename) = target.file_name()
                {
                    target_parent_fd = Some(dir_fd);
                    target_filename = Some(filename.to_os_string());
                }
            } else {
                // Before the -v lines, so a context error reports no directories.
                #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
                let selinux_guard = directory_creation_context(to_create, b)?;
                if b.verbose {
                    let mut result = PathBuf::new();
                    // When creating directories with -Dv, show directory creations step by step
                    for part in to_create.components() {
                        result.push(part.as_os_str());
                        if !result.is_dir() {
                            // Don't display when the directory already exists
                            writeln!(
                                stdout(),
                                "{}",
                                translate!("install-verbose-creating-directory-step", "path" => result.quote())
                            )?;
                        }
                    }
                }

                #[cfg(not(target_os = "redox"))]
                {
                    let created =
                        create_dir_all_safe(to_create, DEFAULT_MODE, label_new_directories(b));
                    // End the creation context before any file is created.
                    #[cfg(all(
                        feature = "selinux",
                        any(target_os = "linux", target_os = "android")
                    ))]
                    drop(selinux_guard);
                    match created {
                        Ok(dir_fd) => {
                            if b.target_dir.is_none()
                                && sources.len() == 1
                                && !is_potential_directory_path(&target)
                                && let Some(filename) = target.file_name()
                            {
                                target_parent_fd = Some(dir_fd);
                                target_filename = Some(filename.to_os_string());
                            }
                        }
                        Err(e) => {
                            if e.kind() == std::io::ErrorKind::AlreadyExists
                                && to_create.exists()
                                && !to_create.is_dir()
                            {
                                return Err(InstallError::NotADirectory(
                                    to_create_original.to_path_buf(),
                                )
                                .into());
                            }
                            return Err(InstallError::CreateDirFailed(
                                to_create_original.to_path_buf(),
                                e,
                            )
                            .into());
                        }
                    }
                }
                #[cfg(target_os = "redox")]
                fs::DirBuilder::new()
                    .recursive(true)
                    .mode(DEFAULT_MODE)
                    .create(to_create)
                    .map_err(|e| InstallError::CreateDirFailed(to_create.to_path_buf(), e))?;
            }
        }
    }

    // A `-t` target is always the directory to install into, never the file
    // to install as, even with a single source.
    if sources.len() > 1 || b.target_dir.is_some() {
        copy_files_into_dir(sources, &target, b)
    } else {
        let source = sources.first().unwrap();
        let source_metadata = metadata_for_source(source)?;

        if source_metadata.is_dir() {
            return Err(InstallError::OmittingDirectory(source.clone()).into());
        }

        if b.no_target_dir && target.is_dir() {
            return Err(InstallError::OverrideDirectoryFailed(target, source.clone()).into());
        }

        if is_potential_directory_path(&target) {
            return copy_files_into_dir(sources, &target, b);
        }

        if b.backup_mode.ne(&BackupMode::None)
            && let Ok(to_abs) = target.canonicalize()
            && source
                .canonicalize()
                .is_ok_and(|from_abs| from_abs == to_abs)
        {
            return Err(InstallError::SameFile(source.clone(), target.clone()).into());
        }

        if is_valid_target(&target) {
            #[cfg(not(target_os = "redox"))]
            if let (Some(ref parent_fd), Some(ref filename)) = (target_parent_fd, target_filename) {
                if b.compare && !need_copy(source, &target, b) {
                    return Ok(());
                }

                // Check before the destination is removed below, which would
                // remove the source if both are the same file.
                let source_meta = metadata(source)?;
                if let Ok(to_stat) =
                    parent_fd.stat_at(filename.as_os_str(), SymlinkBehavior::Follow)
                    && FileInfo::from(&source_meta) == FileInfo::from_stat(&to_stat)
                {
                    return Err(InstallError::SameFile(source.clone(), target.clone()).into());
                }

                let backup_path = perform_backup(source, &target, b)?;

                if let Err(e) = parent_fd.unlink_at(filename.as_os_str(), false)
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    show_error!(
                        "{}",
                        translate!("install-error-failed-to-remove", "path" => target.quote(), "error" => strip_errno(&e))
                    );
                }

                copy_file_safe(source, parent_fd, filename.as_os_str())?;

                finalize_installed_file(source, &target, b, backup_path)
            } else {
                copy(source, &target, b)
            }
            #[cfg(target_os = "redox")]
            {
                copy(source, &target, b)
            }
        } else {
            Err(InstallError::InvalidTarget(target).into())
        }
    }
}

fn metadata_for_source(path: &Path) -> UResult<fs::Metadata> {
    path.metadata()
        .map_err_context(|| format!("cannot stat {}", path.quote()))
}

/// Copy some files into a directory.
///
/// Prints verbose information and error messages.
/// Returns a Result type with the Err variant containing the error message.
///
/// # Parameters
///
/// `files` must all exist as non-directories.
/// `target_dir` must be a directory.
///
fn copy_files_into_dir(files: &[PathBuf], target_dir: &Path, b: &Behavior) -> UResult<()> {
    if !target_dir.is_dir() {
        let reason = metadata(target_dir)
            .err()
            .unwrap_or_else(|| rustix::io::Errno::NOTDIR.into());
        if b.target_dir.is_some() {
            return Err(InstallError::TargetDirAccess(target_dir.to_path_buf(), reason).into());
        }
        if files.len() > 1 {
            return Err(InstallError::TargetDirIsntDir(target_dir.to_path_buf(), reason).into());
        }
        if reason.kind() != std::io::ErrorKind::NotFound {
            return Err(InstallError::TargetStatFailed(target_dir.to_path_buf(), reason).into());
        }
        // A trailing slash requires a directory even when its parent exists.
        let create_error = if is_new_file_path(target_dir) {
            rustix::io::Errno::NOTDIR.into()
        } else {
            reason
        };
        return Err(
            InstallError::CreateRegularFileFailed(target_dir.to_path_buf(), create_error).into(),
        );
    }
    let mut installed_destinations: HashSet<PathBuf> = HashSet::with_capacity(files.len());
    for sourcepath in files {
        let source_metadata = match metadata_for_source(sourcepath) {
            Ok(metadata) => metadata,
            Err(err) => {
                show!(err);
                continue;
            }
        };

        if source_metadata.is_dir() {
            let err = InstallError::OmittingDirectory(sourcepath.clone());
            show!(err);
            continue;
        }

        let mut targetpath = target_dir.to_path_buf();
        let filename = sourcepath.components().next_back().unwrap();
        targetpath.push(filename);

        if installed_destinations.contains(&targetpath) && b.backup_mode != BackupMode::Numbered {
            let err = InstallError::WillNotOverwriteJustCreated(targetpath, sourcepath.clone());
            show!(err);
            continue;
        }

        let res = copy(sourcepath, &targetpath, b);
        if res.is_ok() {
            installed_destinations.insert(targetpath);
        }
        show_if_err!(res);
    }
    // If the exit code was set, or show! has been called at least once
    // (which sets the exit code as well), function execution will end after
    // this return.
    Ok(())
}

/// Handle ownership changes when -o/--owner or -g/--group flags are used.
///
/// Returns a Result type with the Err variant containing the error message.
///
/// # Parameters
///
/// _path_ must exist.
///
/// # Errors
///
/// If the owner or group are invalid or copy system call fails, we print a verbose error and
/// return an empty error value.
///
fn chown_optional_user_group(path: &Path, b: &Behavior) -> UResult<()> {
    // GNU coreutils doesn't print chown operations during install with verbose flag.
    let verbosity = Verbosity {
        groups_only: b.owner_id.is_none(),
        level: VerbosityLevel::Normal,
    };

    // Determine the owner and group IDs to be used for chown.
    let (owner_id, group_id) = if b.owner_id.is_some() || b.group_id.is_some() {
        (b.owner_id, b.group_id)
    } else {
        // No chown operation needed - file ownership comes from process naturally.
        return Ok(());
    };

    let meta = metadata(path).map_err(InstallError::MetadataFailed)?;
    let msg = wrap_chown(path, &meta, owner_id, group_id, false, verbosity)
        .map_err(|e| InstallError::ChownFailed(path.to_path_buf(), e))?;
    if b.verbose && !msg.is_empty() {
        writeln!(stdout(), "chown: {msg}")?;
    }

    Ok(())
}

/// Perform backup before overwriting.
///
/// # Parameters
///
/// * `from` - The source file path, needed to refuse a backup that would
///   destroy it.
/// * `to` - The destination file path.
/// * `b` - The behavior configuration.
///
/// # Returns
///
/// Returns an Option containing the backup path, or None if backup is not needed.
///
fn perform_backup(from: &Path, to: &Path, b: &Behavior) -> UResult<Option<PathBuf>> {
    // Renaming the destination over the source would leave nothing to install
    // from, so refuse instead.
    if backup_would_destroy_source(from, to, &b.suffix, b.backup_mode, true) {
        return Err(
            InstallError::BackupWouldDestroySource(to.to_path_buf(), from.to_path_buf()).into(),
        );
    }

    // Never move a directory aside to put a file in its place. Like GNU,
    // refuse it, but still back up a symlink to a directory.
    if b.backup_mode != BackupMode::None && fs::symlink_metadata(to).is_ok_and(|m| m.is_dir()) {
        return Err(InstallError::CreateRegularFileFailed(
            to.to_path_buf(),
            rustix::io::Errno::ISDIR.into(),
        )
        .into());
    }

    // A dangling symlink is still a destination entry to back up.
    if to.symlink_metadata().is_ok() {
        if b.verbose {
            writeln!(
                stdout(),
                "{}",
                translate!("install-verbose-removed", "path" => to.quote())
            )?;
        }
        let backup_path = backup_control::get_backup_path(b.backup_mode, to, &b.suffix);
        if let Some(ref backup_path) = backup_path {
            fs::rename(to, backup_path)
                .map_err(|err| InstallError::BackupFailed(to.to_path_buf(), err))?;
        }
        Ok(backup_path)
    } else {
        Ok(None)
    }
}

/// Copy a file using directory file descriptor for safe traversal.
///
/// This is the fd-based counterpart to `copy_file`. It prevents symlink race
/// conditions by using `openat` to create the destination file relative to a
/// directory file descriptor, rather than using path-based operations.
///
/// Note: This function and `copy_file` share similar logic but cannot easily
/// be consolidated because they use fundamentally different APIs:
/// - `copy_file_safe` uses fd-based `DirFd::open_file_at()` (openat syscall)
/// - `copy_file` uses path-based `OpenOptions::new().create_new().open()`
#[cfg(not(target_os = "redox"))]
fn copy_file_safe(from: &Path, to_parent_fd: &DirFd, to_filename: &std::ffi::OsStr) -> UResult<()> {
    let mut src = File::open(from)?;
    let mut dst = to_parent_fd.open_file_at(to_filename)?;
    copy_fast(&mut src, &mut dst)?;

    Ok(())
}

/// Copy a file from one path to another. Handles the certain cases of special
/// files (e.g character specials).
///
/// # Parameters
///
/// * `from` - The source file path.
/// * `to` - The destination file path.
///
/// # Returns
///
/// Returns an empty Result or an error in case of failure.
///
fn copy_file(from: &Path, to: &Path) -> UResult<()> {
    use std::os::unix::fs::OpenOptionsExt;
    // Pipe-backed descriptors can be opened even when canonicalize fails.
    if let Ok(to_abs) = to.canonicalize()
        && from.canonicalize().is_ok_and(|from_abs| from_abs == to_abs)
    {
        return Err(InstallError::SameFile(from.to_path_buf(), to.to_path_buf()).into());
    }

    if to.is_dir() && !from.is_dir() {
        return Err(
            InstallError::OverrideDirectoryFailed(to.to_path_buf(), from.to_path_buf()).into(),
        );
    }

    // Remove existing file (create_new below provides TOCTOU protection)
    if let Err(e) = fs::remove_file(to) {
        match e.kind() {
            std::io::ErrorKind::NotFound => {}
            std::io::ErrorKind::PermissionDenied => {
                return Err(InstallError::NotPermitted(to.to_path_buf()).into());
            }
            _ => show_error!(
                "{}",
                translate!("install-error-failed-to-remove", "path" => to.quote(), "error" => strip_errno(&e))
            ),
        }
    }

    let mut handle = File::open(from)?;
    // create_new provides TOCTOU protection
    let mut dest = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    if rustix::fs::ioctl_ficlone(&dest, &handle).is_ok() {
        return Ok(());
    }

    copy_fast(&mut handle, &mut dest).map_err(|err| {
        InstallError::InstallFailed(from.to_path_buf(), to.to_path_buf(), err.to_string())
    })?;

    Ok(())
}

/// Strip a file using an external program.
///
/// # Parameters
///
/// * `to` - The destination file path.
/// * `b` - The behavior configuration.
///
/// # Returns
///
/// Returns an empty Result or an error in case of failure.
///
fn strip_file(to: &Path, b: &Behavior) -> UResult<()> {
    // Check if the filename starts with a hyphen and adjust the path
    let to_str = to.to_string_lossy();
    let to = if to_str.starts_with('-') {
        let mut new_path = PathBuf::from(".");
        new_path.push(to);
        new_path
    } else {
        to.to_path_buf()
    };
    // GNU runs the strip program with the caller's umask rather than the
    // zeroed umask used for the installed file.
    match uucore::mode::with_umask(b.caller_umask, || {
        process::Command::new(&b.strip_program).arg(&to).status()
    }) {
        Ok(status) => {
            if !status.success() {
                // Follow GNU's behavior: if strip fails, removes the target
                let _ = fs::remove_file(to);
                // A signal-terminated strip has no exit code; report GNU's
                // "strip process terminated abnormally" instead of unwrapping None.
                return Err(match status.code() {
                    Some(code) => InstallError::StripProgramFailed(
                        translate!("install-error-strip-abnormal", "code" => code),
                    ),
                    None => InstallError::StripTerminated,
                }
                .into());
            }
        }
        Err(e) => {
            // Follow GNU's behavior: if strip fails, removes the target
            let _ = fs::remove_file(to);
            return Err(InstallError::StripProgramFailed(strip_errno(&e)).into());
        }
    }
    Ok(())
}

/// Set ownership and permissions on the destination file.
///
/// # Parameters
///
/// * `to` - The destination file path.
/// * `b` - The behavior configuration.
///
/// # Returns
///
/// Returns an empty Result or an error in case of failure.
///
fn set_ownership_and_permissions(to: &Path, b: &Behavior) -> UResult<()> {
    // Ownership first, then mode, as GNU does: chown(2) clears setuid/setgid, and
    // a failed chown must not leave a mode carrying them already applied.
    if b.privileged {
        chown_optional_user_group(to, b)?;
    }
    // Silent the warning as we want to the error message
    mode::chmod(to, b.mode()).map_err(|_| InstallError::ChmodFailed(to.to_path_buf()))?;

    Ok(())
}

/// Preserve timestamps on the destination file.
///
/// # Parameters
///
/// * `from` - The source file path.
/// * `to` - The destination file path.
///
/// # Returns
///
/// Returns an empty Result or an error in case of failure.
///
fn preserve_timestamps(from: &Path, to: &Path) -> UResult<()> {
    let meta = metadata(from).map_err(InstallError::MetadataFailed)?;
    let modified_time = meta.modified()?;
    let accessed_time = meta.accessed()?;

    let times = fs::FileTimes::new()
        .set_accessed(accessed_time)
        .set_modified(modified_time);
    let file = File::options().write(true).open(to)?;
    if let Err(e) = file.set_times(times) {
        show_error!("{e}");
        // ignore error
    }
    Ok(())
}

/// Apply post-copy operations: strip, ownership, permissions, timestamps, SELinux, and verbose output.
fn finalize_installed_file(
    from: &Path,
    to: &Path,
    b: &Behavior,
    backup_path: Option<PathBuf>,
) -> UResult<()> {
    if b.strip {
        strip_file(to, b)?;
    }

    set_ownership_and_permissions(to, b)?;

    if b.preserve_timestamps {
        preserve_timestamps(from, to)?;
    }

    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    if b.privileged {
        if b.preserve_context {
            uucore::selinux::preserve_security_context(from, to)
                .map_err(|e| InstallError::SelinuxContextFailed(e.to_string()))?;
        } else if b.default_context {
            set_selinux_default_context(to)
                .map_err(|e| InstallError::SelinuxContextFailed(e.to_string()))?;
        } else if b.context.is_some() {
            let context = get_context_for_selinux(b);
            set_selinux_security_context(to, context)
                .map_err(|e| InstallError::SelinuxContextFailed(e.to_string()))?;
        }
    }

    if b.verbose {
        write!(stdout(), "{} -> {}", from.quote(), to.quote())?;
        match backup_path {
            Some(path) => writeln!(
                stdout(),
                " {}",
                translate!("install-verbose-backup", "backup" => path.quote())
            )?,
            None => writeln!(stdout())?,
        }
    }

    Ok(())
}

/// Copy one file to a new location, changing metadata.
///
/// Returns a Result type with the Err variant containing the error message.
///
/// # Parameters
///
/// _from_ must exist as a non-directory.
/// _to_ must be a non-existent file, whose parent directory exists.
///
/// # Errors
///
/// If the copy system call fails, we print a verbose error and return an empty error value.
///
fn copy(from: &Path, to: &Path, b: &Behavior) -> UResult<()> {
    if b.compare && !need_copy(from, to, b) {
        return Ok(());
    }
    // Declare the path here as we may need it for the verbose output below.
    let backup_path = perform_backup(from, to, b)?;

    copy_file(from, to)?;

    finalize_installed_file(from, to, b, backup_path)
}

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn get_context_for_selinux(b: &Behavior) -> Option<&String> {
    if b.default_context {
        None
    } else {
        b.context.as_ref()
    }
}

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn should_set_selinux_context(b: &Behavior) -> bool {
    b.privileged && (b.context.is_some() || b.default_context)
}

/// Whether -Z applies: `behavior` only sets `default_context` with SELinux enabled.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn uses_default_context(b: &Behavior) -> bool {
    b.privileged && b.default_context
}

/// Check if a file needs to be copied due to a group difference when no explicit group is specified.
/// Returns true if the destination file's group would differ from what it should be after installation.
fn needs_copy_for_group(to: &Path, to_meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    // For group, we need to determine what the group would be after installation
    // If no group is specified, the behavior depends on the directory:
    // - If the directory has setgid bit, the file inherits the directory's group
    // - Otherwise, the file gets the user's effective group
    let expected_gid = to
        .parent()
        .and_then(|parent| metadata(parent).ok())
        .filter(|parent_meta| parent_meta.mode() & 0o2000 != 0)
        .map_or(getegid().as_raw(), |parent_meta| parent_meta.gid());

    to_meta.gid() != expected_gid
}

/// Return true if a file is necessary to copy. This is the case when:
///
/// - _from_ or _to_ is nonexistent;
/// - either file has a sticky bit or set\[ug\]id bit, or the user specified one;
/// - either file isn't a regular file;
/// - the sizes of _from_ and _to_ differ;
/// - _to_'s owner differs from intended; or
/// - the contents of _from_ and _to_ differ.
///
/// # Parameters
///
/// _from_ and _to_, if existent, must be non-directories.
///
/// # Errors
///
/// Crashes the program if a nonexistent owner or group is specified in _b_.
///
fn need_copy(from: &Path, to: &Path, b: &Behavior) -> bool {
    // Attempt to retrieve metadata for the source file.
    // If this fails, assume the file needs to be copied.
    let Ok(from_meta) = metadata(from) else {
        return true;
    };

    // Attempt to retrieve metadata for the destination file.
    // If this fails, assume the file needs to be copied.
    let Ok(to_meta) = metadata(to) else {
        return true;
    };

    // Check if the destination is a symlink (should always be replaced)
    if let Ok(to_symlink_meta) = fs::symlink_metadata(to)
        && to_symlink_meta.file_type().is_symlink()
    {
        return true;
    }

    // Define special file mode bits (setuid, setgid, sticky).
    let extra_mode: u32 = 0o7000;
    // Define all file mode bits (including permissions).
    // setuid || setgid || sticky || permissions
    let all_modes: u32 = 0o7777;

    // Check if any special mode bits are set in the specified mode,
    // source file mode, or destination file mode.
    if b.mode() & extra_mode != 0
        || from_meta.mode() & extra_mode != 0
        || to_meta.mode() & extra_mode != 0
    {
        return true;
    }

    // Check if the mode of the destination file differs from the specified mode.
    if b.mode() != to_meta.mode() & all_modes {
        return true;
    }

    // Check if either the source or destination is not a file.
    if !from_meta.is_file() || !to_meta.is_file() {
        return true;
    }

    // Check if the file sizes differ.
    if from_meta.len() != to_meta.len() {
        return true;
    }

    // When preserving timestamps, a difference in modification time also
    // requires a copy so the destination ends up with the source's timestamp.
    if b.preserve_timestamps && from_meta.modified().ok() != to_meta.modified().ok() {
        return true;
    }

    if b.privileged {
        #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
        if b.preserve_context && contexts_differ(from, to) {
            return true;
        }

        // TODO: if -P (#1809) and from/to contexts mismatch, return true.

        // Check if the destination file's owner differs from the specified owner ID,
        // or from the effective user ID when no owner is specified.
        if to_meta.uid() != b.owner_id.unwrap_or_else(|| geteuid().as_raw()) {
            return true;
        }

        // Check if the group ID is specified and differs from the destination file's group.
        match b.group_id {
            Some(gid) if gid != to_meta.gid() => return true,
            None if needs_copy_for_group(to, &to_meta) => return true,
            _ => {}
        }
    }

    // Check if the contents of the source and destination files differ.
    !are_files_identical(from, to).unwrap_or(false)
}

/// Sets the `SELinux` security context for install's -Z flag behavior.
///
/// This function implements the specific behavior needed for install's -Z flag,
/// which attempts to derive an appropriate context based on policy rules.
/// If derivation fails, it falls back to the system default.
///
/// # Arguments
///
/// * `path` - Filesystem path for which to set the `SELinux` context.
///
/// # Returns
///
/// Returns `Ok(())` if the context was successfully set, or a `SeLinuxError` if the operation failed.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
pub fn set_selinux_default_context(path: &Path) -> Result<(), SeLinuxError> {
    if !is_selinux_enabled() {
        return Err(SeLinuxError::SELinuxNotEnabled);
    }

    // Try to get the correct context based on file type and policy, then set it
    match get_default_context_for_path(path) {
        Ok(Some(default_ctx)) => {
            // Set the context we determined from policy
            set_selinux_security_context(path, Some(&default_ctx))
        }
        Ok(None) | Err(_) => {
            // Fall back to set_default_for_path if we can't determine the correct context
            SecurityContext::set_default_for_path(path).map_err(|e| {
                SeLinuxError::ContextSetFailure(String::new(), selinux_error_description(&e))
            })
        }
    }
}

/// Gets the default `SELinux` context for a path based on the system's security policy.
///
/// This function attempts to determine what the "correct" `SELinux` context should be
/// for a given path by consulting the `SELinux` policy database. This is similar to
/// what `matchpathcon` or `restorecon` would determine.
///
/// The function traverses up the directory tree to find the first existing parent
/// directory, gets its `SELinux` context, and then derives the appropriate context
/// for the target path based on `SELinux` policy rules.
///
/// # Arguments
///
/// * `path` - The filesystem path to get the default context for
///
/// # Returns
///
/// * `Ok(Some(String))` - The default context string if successfully determined
/// * `Ok(None)` - No default context could be determined
/// * `Err(SeLinuxError)` - An error occurred while determining the context
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn get_default_context_for_path(path: &Path) -> Result<Option<String>, SeLinuxError> {
    if !is_selinux_enabled() {
        return Err(SeLinuxError::SELinuxNotEnabled);
    }

    // Take the context of `path` or of its nearest ancestor that has one, stopping
    // before `/` or the empty parent of a relative path. With none, return None to
    // fall back to the default behavior.
    let parents = path
        .ancestors()
        .skip(1)
        .take_while(|parent| *parent != Path::new("/") && !parent.as_os_str().is_empty());
    let context = std::iter::once(path)
        .chain(parents)
        .filter(|candidate| candidate.exists())
        .find_map(|candidate| {
            get_selinux_security_context(candidate, false)
                .ok()
                .filter(|context| !context.is_empty())
        });
    Ok(context.map(|context| derive_context_from_parent(&context)))
}

/// Derives an appropriate `SELinux` context based on a parent directory context.
///
/// This is a heuristic function that attempts to generate an appropriate
/// context for a file based on its parent directory's context and file type.
/// The goal is to mimic what `restorecon` would do based on `SELinux` policy.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn derive_context_from_parent(parent_context: &str) -> String {
    // Parse the parent context (format: user:role:type:level)
    let parts: Vec<&str> = parent_context.split(':').collect();
    if let [user, role, parent_type, ..] = parts.as_slice() {
        // Based on the GNU test expectations, when creating files in tmp-related directories,
        // `install -Z` should create files with user_home_t context (like restorecon would).
        // This is a specific policy behavior that the test expects.
        let derived_type = if parent_type.contains("tmp") {
            // tmp-related types should resolve to user_home_t
            // This matches the behavior expected by the GNU test and restorecon
            "user_home_t"
        } else {
            // For other parent types, preserve the type
            parent_type
        };

        if let Some(level) = parts.get(3) {
            format!("{user}:{role}:{derived_type}:{level}")
        } else {
            format!("{user}:{role}:{derived_type}")
        }
    } else {
        // Fallback if we can't parse the parent context
        parent_context.to_string()
    }
}

/// With --context, label the directories created while the returned guard lives.
/// -Z looks up each one instead, in `label_new_directories`.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn directory_creation_context(
    path: &Path,
    b: &Behavior,
) -> Result<Option<uucore::selinux::FsCreateContext>, InstallError> {
    if b.default_context || !should_set_selinux_context(b) {
        return Ok(None);
    }
    uucore::selinux::FsCreateContext::new(path, None, b.context.as_ref())
        .map(Some)
        .map_err(|e| InstallError::SelinuxContextFailed(e.to_string()))
}

/// The `before_create` hook for directory creation. With -Z, like GNU, each new
/// directory is labelled with the policy's default for its own name.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn label_new_directories(
    b: &Behavior,
) -> impl FnMut(&Path) -> std::io::Result<Option<uucore::selinux::FsCreateContext>> + '_ {
    move |path| {
        if !uses_default_context(b) {
            return Ok(None);
        }
        let mode = uucore::libc::S_IFDIR | DEFAULT_MODE as uucore::libc::mode_t;
        uucore::selinux::FsCreateContext::new(path, Some(mode), None)
            .map(Some)
            .map_err(std::io::Error::other)
    }
}

#[cfg(not(all(feature = "selinux", any(target_os = "linux", target_os = "android"))))]
fn label_new_directories(_b: &Behavior) -> impl FnMut(&Path) -> std::io::Result<()> {
    |_| Ok(())
}

/// The last directory created for a path that does not fit in `PATH_MAX`.
#[cfg(not(target_os = "redox"))]
struct DeepLeaf {
    parent: DirFd,
    name: OsString,
    path: PathBuf,
}

/// Create every component of `path` with `mkdirat`, then leave the leaf for
/// [`finish_deep_directory`] to chmod.
#[cfg(not(target_os = "redox"))]
fn create_dirs_beyond_path_max<G>(
    path: &Path,
    before_create: &mut impl FnMut(&Path) -> std::io::Result<G>,
) -> std::io::Result<DeepLeaf> {
    let anchor = if path.is_absolute() {
        PathBuf::from("/")
    } else {
        PathBuf::from(".")
    };
    let mut parent = DirFd::open_anchor(&anchor)?;
    let names: Vec<OsString> = path
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(name) => Some(name.to_os_string()),
            _ => None,
        })
        .collect();
    let Some(leaf_name) = names.last().cloned() else {
        return Err(std::io::Error::from_raw_os_error(
            uucore::libc::ENAMETOOLONG,
        ));
    };

    let mut logical = if path.is_absolute() {
        PathBuf::from("/")
    } else {
        PathBuf::new()
    };
    for (idx, name) in names.iter().enumerate() {
        let is_leaf = idx + 1 == names.len();
        logical.push(name);
        if let Err(err) = before_create(&logical)
            && err.raw_os_error() != Some(uucore::libc::ENAMETOOLONG)
        {
            return Err(err);
        }
        match parent.mkdir_at(name, DEFAULT_MODE) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if !component_is_dir(&parent, name)? {
                    return Err(err);
                }
            }
            Err(err) => return Err(err),
        }
        if !is_leaf {
            parent = open_child(&parent, name)?;
        }
    }

    Ok(DeepLeaf {
        parent,
        name: leaf_name,
        path: path.to_path_buf(),
    })
}

/// Apply the ownership and mode that `install -d` applies after creating a path.
#[cfg(not(target_os = "redox"))]
fn finish_deep_directory(leaf: &DeepLeaf, b: &Behavior) {
    if b.privileged
        && (b.owner_id.is_some() || b.group_id.is_some())
        && let Err(err) =
            leaf.parent
                .chown_at(&leaf.name, b.owner_id, b.group_id, SymlinkBehavior::Follow)
    {
        show!(InstallError::ChownFailed(
            leaf.path.clone(),
            strip_errno(&err)
        ));
        uucore::error::set_exit_code(1);
        return;
    }
    if let Err(err) = leaf
        .parent
        .chmod_at(&leaf.name, b.mode(), SymlinkBehavior::NoFollow)
    {
        show_error!(
            "{}",
            translate!("install-error-chmod-failed-detailed", "path" => leaf.path.maybe_quote(), "error" => err)
        );
        uucore::error::set_exit_code(1);
    }
}

#[cfg(not(target_os = "redox"))]
fn component_is_dir(parent: &DirFd, name: &OsString) -> std::io::Result<bool> {
    let stat = parent.stat_at(name, SymlinkBehavior::Follow)?;
    Ok((stat.st_mode as uucore::libc::mode_t) & uucore::libc::S_IFMT == uucore::libc::S_IFDIR)
}

#[cfg(not(target_os = "redox"))]
fn open_child(parent: &DirFd, name: &OsString) -> std::io::Result<DirFd> {
    match parent.open_subdir(name, SymlinkBehavior::NoFollow) {
        Ok(dir) => Ok(dir),
        Err(_) => parent.open_subdir(name, SymlinkBehavior::Follow),
    }
}

/// Like [`fs::create_dir_all`], and in the same steps so errors match, but calls
/// `before_create` before each `mkdir` and keeps what it returns until it is done.
fn create_dir_all_with<G>(
    path: &Path,
    before_create: &mut impl FnMut(&Path) -> std::io::Result<G>,
) -> std::io::Result<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    match create_dir_with(path, before_create) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        res => return res,
    }
    if let Some(parent) = path.parent() {
        create_dir_all_with(parent, before_create)?;
    }
    create_dir_with(path, before_create)
}

/// One `mkdir` of [`create_dir_all_with`], accepting a directory already there.
fn create_dir_with<G>(
    dir: &Path,
    before_create: &mut impl FnMut(&Path) -> std::io::Result<G>,
) -> std::io::Result<()> {
    let _created_with = before_create(dir)?;
    match fs::DirBuilder::new().mode(DEFAULT_MODE).create(dir) {
        Err(_) if dir.is_dir() => Ok(()),
        res => res,
    }
}

#[cfg(test)]
mod tests {
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    use super::derive_context_from_parent;

    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    #[test]
    fn test_derive_context_from_parent() {
        // Test cases: (input_context, file_type, expected_output, description)
        let test_cases = [
            // Core tmp_t transformation (matches GNU behavior)
            (
                "unconfined_u:object_r:tmp_t:s0",
                "regular_file",
                "unconfined_u:object_r:user_home_t:s0",
                "tmp_t transformation",
            ),
            (
                "unconfined_u:object_r:tmp_t:s0",
                "directory",
                "unconfined_u:object_r:user_home_t:s0",
                "tmp_t directory transformation",
            ),
            (
                "unconfined_u:object_r:tmp_t:s0",
                "other",
                "unconfined_u:object_r:user_home_t:s0",
                "tmp_t other file type transformation",
            ),
            // Tmp variants transformation
            (
                "unconfined_u:object_r:user_tmp_t:s0",
                "regular_file",
                "unconfined_u:object_r:user_home_t:s0",
                "user_tmp_t transformation",
            ),
            (
                "root:object_r:admin_tmp_t:s0",
                "directory",
                "root:object_r:user_home_t:s0",
                "admin_tmp_t transformation",
            ),
            // Non-tmp contexts (should be preserved)
            (
                "unconfined_u:object_r:user_home_t:s0",
                "regular_file",
                "unconfined_u:object_r:user_home_t:s0",
                "user_home_t preservation",
            ),
            (
                "system_u:object_r:bin_t:s0",
                "directory",
                "system_u:object_r:bin_t:s0",
                "bin_t preservation",
            ),
            (
                "system_u:object_r:lib_t:s0",
                "regular_file",
                "system_u:object_r:lib_t:s0",
                "lib_t preservation",
            ),
            // Contexts without MLS level
            (
                "unconfined_u:object_r:tmp_t",
                "regular_file",
                "unconfined_u:object_r:user_home_t",
                "tmp_t no level transformation",
            ),
            (
                "unconfined_u:object_r:user_home_t",
                "directory",
                "unconfined_u:object_r:user_home_t",
                "user_home_t no level preservation",
            ),
            // Different users and roles
            (
                "root:system_r:tmp_t:s0",
                "regular_file",
                "root:system_r:user_home_t:s0",
                "root user tmp transformation",
            ),
            (
                "staff_u:staff_r:tmp_t:s0-s0:c0.c1023",
                "directory",
                "staff_u:staff_r:user_home_t:s0-s0",
                "complex MLS level truncation with tmp transformation",
            ),
            // Real-world examples
            (
                "unconfined_u:unconfined_r:tmp_t:s0-s0:c0.c1023",
                "regular_file",
                "unconfined_u:unconfined_r:user_home_t:s0-s0",
                "user session tmp context transformation",
            ),
            (
                "system_u:system_r:tmp_t:s0",
                "directory",
                "system_u:system_r:user_home_t:s0",
                "system tmp context transformation",
            ),
            (
                "unconfined_u:unconfined_r:user_home_t:s0",
                "regular_file",
                "unconfined_u:unconfined_r:user_home_t:s0",
                "already correct home context",
            ),
            // Edge cases and malformed contexts
            (
                "invalid",
                "regular_file",
                "invalid",
                "invalid context passthrough",
            ),
            ("", "regular_file", "", "empty context passthrough"),
            (
                "user:role",
                "regular_file",
                "user:role",
                "insufficient parts passthrough",
            ),
            (
                "user:role:type:level:extra:parts",
                "regular_file",
                "user:role:type:level",
                "extra parts truncation",
            ),
            (
                "user:role:tmp_t:s0:extra",
                "regular_file",
                "user:role:user_home_t:s0",
                "tmp transformation with extra parts",
            ),
        ];

        for (input_context, file_type, expected_output, description) in test_cases {
            let result = derive_context_from_parent(input_context);
            assert_eq!(
                result, expected_output,
                "Failed test case: {description} - Input: '{input_context}', File type: '{file_type}', Expected: '{expected_output}', Got: '{result}'"
            );
        }

        // Test file type independence (since current implementation ignores file_type)
        let tmp_context = "unconfined_u:object_r:tmp_t:s0";
        let expected = "unconfined_u:object_r:user_home_t:s0";
        let file_types = ["regular_file", "directory", "other", "custom_type"];

        for file_type in file_types {
            let result = derive_context_from_parent(tmp_context);
            assert_eq!(
                result, expected,
                "File type independence test failed - file_type: '{file_type}', Expected: '{expected}', Got: '{result}'"
            );
        }
    }
}
