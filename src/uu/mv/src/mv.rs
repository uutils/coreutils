// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) sourcepath targetpath nushell canonicalized unwriteable
// spell-checker:ignore renameat symlinkat unlinkat unguessability RDONLY CLOEXEC
// spell-checker:ignore renamer fsetxattr noreplace

mod error;
#[cfg(unix)]
mod hardlink;

use clap::builder::ValueParser;
use clap::error::ErrorKind;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "android",
    target_os = "netbsd"
))]
use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, IsTerminal};
#[cfg(unix)]
use std::os::unix;
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
#[cfg(windows)]
use std::os::windows;
use std::path::{Path, PathBuf, absolute};

#[cfg(unix)]
use crate::hardlink::{
    HardlinkGroupScanner, HardlinkOptions, HardlinkTracker, create_hardlink_context,
    with_optional_hardlink_context,
};
use uucore::backup_control::{self, backup_would_destroy_source};
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, UResult, USimpleError, UUsageError};
#[cfg(unix)]
use uucore::fs::display_permissions_unix;
use uucore::fs::{
    MissingHandling, ResolveMode, are_hardlinks_or_one_way_symlink_to_same_file,
    are_hardlinks_to_same_file, canonicalize, path_ends_with_terminator,
};
#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "android",
    target_os = "netbsd"
))]
use uucore::fsxattr;
#[cfg(unix)]
use uucore::safe_copy::preserved_mode;
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::set_selinux_security_context;
use uucore::translate;
use uucore::update_control;

// These are exposed for projects (e.g. nushell) that want to create an `Options` value, which
// requires these enums
pub use uucore::{backup_control::BackupMode, update_control::UpdateMode};
use uucore::{format_usage, prompt_yes, show};

use crate::error::MvError;

/// Options contains all the possible behaviors and flags for mv.
///
/// All options are public so that the options can be programmatically
/// constructed by other crates, such as nushell. That means that this struct is
/// part of our public API. It should therefore not be changed without good reason.
///
/// The fields are documented with the arguments that determine their value.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Options {
    /// specifies overwrite behavior
    /// '-n' '--no-clobber'
    /// '-i' '--interactive'
    /// '-f' '--force'
    pub overwrite: OverwriteMode,

    /// `--backup[=CONTROL]`, `-b`
    pub backup: BackupMode,

    /// '-S' --suffix' backup suffix
    pub suffix: String,

    /// Available update mode "--update-mode=all|none|older"
    pub update: UpdateMode,

    /// Specifies target directory
    /// '-t, --target-directory=DIRECTORY'
    pub target_dir: Option<OsString>,

    /// Treat destination as a normal file
    /// '-T, --no-target-directory
    pub no_target_dir: bool,

    /// '-v, --verbose'
    pub verbose: bool,

    /// '--strip-trailing-slashes'
    pub strip_slashes: bool,

    /// '-g, --progress'
    pub progress_bar: bool,

    /// `--debug`
    pub debug: bool,

    /// `-Z, --context`
    pub context: Option<String>,

    /// `--exchange` atomically exchange source and destination
    pub exchange: bool,

    /// `--no-copy` fail instead of copying when renaming fails
    pub no_copy: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            overwrite: OverwriteMode::default(),
            backup: BackupMode::default(),
            suffix: backup_control::DEFAULT_BACKUP_SUFFIX.to_owned(),
            update: UpdateMode::default(),
            target_dir: None,
            no_target_dir: false,
            verbose: false,
            strip_slashes: false,
            progress_bar: false,
            debug: false,
            context: None,
            exchange: false,
            no_copy: false,
        }
    }
}

/// specifies behavior of the overwrite flag
#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub enum OverwriteMode {
    /// No flag specified - prompt for unwriteable files when stdin is TTY
    #[default]
    Default,
    /// '-n' '--no-clobber'   do not overwrite
    NoClobber,
    /// '-i' '--interactive'  prompt before overwrite
    Interactive,
    ///'-f' '--force'         overwrite without prompt
    Force,
}

static OPT_FORCE: &str = "force";
static OPT_INTERACTIVE: &str = "interactive";
static OPT_NO_CLOBBER: &str = "no-clobber";
static OPT_STRIP_TRAILING_SLASHES: &str = "strip-trailing-slashes";
static OPT_TARGET_DIRECTORY: &str = "target-directory";
static OPT_NO_TARGET_DIRECTORY: &str = "no-target-directory";
static OPT_VERBOSE: &str = "verbose";
static OPT_PROGRESS: &str = "progress";
static ARG_FILES: &str = "files";
static OPT_DEBUG: &str = "debug";
static OPT_CONTEXT: &str = "context";
static OPT_SELINUX: &str = "selinux";
static OPT_EXCHANGE: &str = "exchange";
static OPT_NO_COPY: &str = "no-copy";

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    // Other options may be repeated, the last one winning, but, like GNU mv,
    // refuse a second target directory instead of silently picking one.
    if matches
        .get_many::<OsString>(OPT_TARGET_DIRECTORY)
        .is_some_and(|dirs| dirs.len() > 1)
    {
        return Err(USimpleError::new(
            1,
            translate!("mv-error-multiple-target-directories"),
        ));
    }

    let files: Vec<OsString> = matches
        .get_many::<OsString>(ARG_FILES)
        .unwrap_or_default()
        .cloned()
        .collect();

    if files.len() == 1 && !matches.contains_id(OPT_TARGET_DIRECTORY) {
        let err = uu_app().error(
            ErrorKind::TooFewValues,
            translate!("mv-error-insufficient-arguments", "arg_files" => ARG_FILES),
        );
        uucore::clap_localization::handle_clap_error_with_exit_code(err, 1);
    }

    let overwrite_mode = determine_overwrite_mode(&matches);
    let exchange = matches.get_flag(OPT_EXCHANGE);
    let backup_mode = backup_control::determine_backup_mode(&matches)?;
    let update_mode = update_control::determine_update_mode(&matches);

    if exchange
        && (matches.contains_id(backup_control::arguments::OPT_BACKUP)
            || matches.get_flag(backup_control::arguments::OPT_BACKUP_NO_ARG)
            || matches.contains_id(backup_control::arguments::OPT_SUFFIX))
    {
        return Err(UUsageError::new(
            1,
            translate!("mv-error-backup-with-exchange"),
        ));
    }

    if backup_mode != BackupMode::None
        && (overwrite_mode == OverwriteMode::NoClobber
            || update_mode == UpdateMode::None
            || update_mode == UpdateMode::NoneFail)
    {
        return Err(UUsageError::new(
            1,
            translate!("mv-error-backup-with-no-clobber"),
        ));
    }

    let backup_suffix = backup_control::determine_backup_suffix(&matches);

    let target_dir = matches.get_one::<OsString>(OPT_TARGET_DIRECTORY).cloned();

    if let Some(ref maybe_dir) = target_dir
        && !Path::new(&maybe_dir).is_dir()
    {
        // A target that cannot be accessed at all is reported with the reason.
        fs::metadata(maybe_dir).map_err_context(
            || translate!("mv-error-target-directory", "path" => maybe_dir.quote()),
        )?;
        return Err(MvError::TargetNotADirectory(maybe_dir.quote().to_string()).into());
    }

    // Handle -Z and --context options
    // If -Z is used, use the default context (empty string)
    // If --context=value is used, use that specific value
    let context = if matches.get_flag(OPT_SELINUX) {
        Some(String::new())
    } else {
        matches.get_one::<String>(OPT_CONTEXT).cloned()
    };

    let opts = Options {
        overwrite: overwrite_mode,
        backup: backup_mode,
        suffix: backup_suffix,
        update: update_mode,
        target_dir,
        no_target_dir: matches.get_flag(OPT_NO_TARGET_DIRECTORY),
        verbose: matches.get_flag(OPT_VERBOSE) || matches.get_flag(OPT_DEBUG),
        strip_slashes: matches.get_flag(OPT_STRIP_TRAILING_SLASHES),
        progress_bar: matches.get_flag(OPT_PROGRESS),
        debug: matches.get_flag(OPT_DEBUG),
        context,
        exchange,
        no_copy: matches.get_flag(OPT_NO_COPY),
    };

    mv(&files[..], &opts)
}

pub fn uu_app() -> Command {
    Command::new("mv")
        .version(uucore::crate_version!())
        .about(translate!("mv-about"))
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .override_usage(format_usage(&translate!("mv-usage")))
        .after_help(format!(
            "{}\n\n{}",
            translate!("mv-after-help"),
            backup_control::BACKUP_CONTROL_LONG_HELP
        ))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(OPT_FORCE)
                .short('f')
                .long(OPT_FORCE)
                .help(translate!("mv-help-force"))
                .overrides_with_all([OPT_INTERACTIVE, OPT_NO_CLOBBER])
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_INTERACTIVE)
                .short('i')
                .long(OPT_INTERACTIVE)
                .help(translate!("mv-help-interactive"))
                .overrides_with_all([OPT_FORCE, OPT_NO_CLOBBER])
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_NO_CLOBBER)
                .short('n')
                .long(OPT_NO_CLOBBER)
                .help(translate!("mv-help-no-clobber"))
                .overrides_with_all([OPT_FORCE, OPT_INTERACTIVE])
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_STRIP_TRAILING_SLASHES)
                .long(OPT_STRIP_TRAILING_SLASHES)
                .help(translate!("mv-help-strip-trailing-slashes"))
                .action(ArgAction::SetTrue),
        )
        .arg(backup_control::arguments::backup())
        .arg(backup_control::arguments::backup_no_args())
        .arg(backup_control::arguments::suffix())
        .arg(update_control::arguments::update())
        .arg(update_control::arguments::update_no_args())
        .arg(
            Arg::new(OPT_TARGET_DIRECTORY)
                .short('t')
                .long(OPT_TARGET_DIRECTORY)
                .help(translate!("mv-help-target-directory"))
                .value_name("DIRECTORY")
                .value_hint(clap::ValueHint::DirPath)
                .conflicts_with(OPT_NO_TARGET_DIRECTORY)
                .action(ArgAction::Append)
                .value_parser(ValueParser::os_string()),
        )
        .arg(
            Arg::new(OPT_NO_TARGET_DIRECTORY)
                .short('T')
                .long(OPT_NO_TARGET_DIRECTORY)
                .help(translate!("mv-help-no-target-directory"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_VERBOSE)
                .short('v')
                .long(OPT_VERBOSE)
                .help(translate!("mv-help-verbose"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_PROGRESS)
                .short('g')
                .long(OPT_PROGRESS)
                .help(translate!("mv-help-progress"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_SELINUX)
                .short('Z')
                .help(translate!("mv-help-selinux"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_CONTEXT)
                .long(OPT_CONTEXT)
                .value_name("CTX")
                .value_parser(clap::value_parser!(String))
                .help(translate!("mv-help-context"))
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value(""),
        )
        .arg(
            Arg::new(ARG_FILES)
                .action(ArgAction::Append)
                .num_args(1..)
                .required(true)
                .value_parser(ValueParser::os_string())
                .value_hint(clap::ValueHint::AnyPath),
        )
        .arg(
            Arg::new(OPT_DEBUG)
                .long(OPT_DEBUG)
                .help(translate!("mv-help-debug"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_EXCHANGE)
                .long(OPT_EXCHANGE)
                .help(translate!("mv-help-exchange"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_NO_COPY)
                .long(OPT_NO_COPY)
                .help(translate!("mv-help-no-copy"))
                .action(ArgAction::SetTrue),
        )
}

fn determine_overwrite_mode(matches: &ArgMatches) -> OverwriteMode {
    // This does not exactly match the GNU implementation:
    // The GNU mv defaults to Force, but if more than one of the
    // overwrite options are supplied, only the last takes effect.
    // To default to no-clobber in that situation seems safer:
    //
    if matches.get_flag(OPT_NO_CLOBBER) {
        OverwriteMode::NoClobber
    } else if matches.get_flag(OPT_INTERACTIVE) {
        OverwriteMode::Interactive
    } else if matches.get_flag(OPT_FORCE) {
        OverwriteMode::Force
    } else {
        OverwriteMode::Default
    }
}

#[cfg(unix)]
fn scan_hardlinks(files: &[PathBuf], options: &Options) -> (HardlinkTracker, HardlinkGroupScanner) {
    let hardlink_options = HardlinkOptions {
        verbose: options.verbose || options.debug,
    };

    let (tracker, mut scanner) = create_hardlink_context();

    scanner.scan_files(files, &hardlink_options);
    (tracker, scanner)
}

fn parse_paths(files: &[OsString], opts: &Options) -> Vec<PathBuf> {
    let paths = files.iter().map(Path::new);

    if opts.strip_slashes {
        paths
            .map(|p| p.components().as_path().to_owned())
            .collect::<Vec<PathBuf>>()
    } else {
        paths.map(ToOwned::to_owned).collect::<Vec<PathBuf>>()
    }
}

fn handle_two_paths(source: &Path, target: &Path, opts: &Options) -> UResult<()> {
    // `mv` never follows a symlink source, so the guard must not either.
    if backup_would_destroy_source(source, target, &opts.suffix, opts.backup, false) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            translate!("mv-error-backup-might-destroy-source", "target" => target.quote(), "source" => source.quote()),
        )
        .into());
    }
    // WASI may return file metadata even when a trailing slash requires a directory.
    let Some(source_metadata) = source
        .symlink_metadata()
        .ok()
        .filter(|metadata| !metadata.is_file() || !path_ends_with_terminator(source))
    else {
        return Err(if path_ends_with_terminator(source) {
            MvError::CannotStatNotADirectory(source.quote().to_string()).into()
        } else {
            MvError::NoSuchFile(source.quote().to_string()).into()
        });
    };

    // `symlink_metadata` does not follow symlinks, so this is equivalent to
    // `source.is_dir() && !source.is_symlink()` without the extra `stat` calls.
    let source_is_dir = source_metadata.is_dir();
    let target_is_dir = match target.symlink_metadata() {
        Ok(metadata) if metadata.is_symlink() => fs::canonicalize(target).is_ok_and(|p| p.is_dir()),
        Ok(metadata) => metadata.is_dir(),
        Err(_) => false,
    };

    if path_ends_with_terminator(target)
        && (!target_is_dir && !source_is_dir)
        && !opts.no_target_dir
        && opts.update != UpdateMode::IfOlder
    {
        return Err(MvError::FailedToAccessNotADirectory(target.quote().to_string()).into());
    }

    assert_not_same_file(source, target, target_is_dir, opts)?;

    if target_is_dir {
        if opts.no_target_dir {
            if source.is_dir() {
                rename(source, target, opts, None, None, None).map_err(|e| match e {
                    RenameError::Backup(e) => cannot_backup_error(e, target),
                    RenameError::Move(e) if is_declined_prompt(&e) => e.into(),
                    RenameError::Move(e) => cannot_move_error(e, source, target),
                })
            } else {
                Err(MvError::DirectoryToNonDirectory(
                    target.quote().to_string(),
                    source.quote().to_string(),
                )
                .into())
            }
        } else {
            move_files_into_dir(&[source.to_path_buf()], target, opts)
        }
    } else if source_is_dir && target.symlink_metadata().is_ok() {
        match opts.overwrite {
            OverwriteMode::NoClobber => return Ok(()),
            OverwriteMode::Interactive => prompt_overwrite(target, None)?,
            OverwriteMode::Force => {}
            OverwriteMode::Default => {
                let (writable, mode) = is_writable(target);
                if !writable && io::stdin().is_terminal() {
                    prompt_overwrite(target, mode)?;
                }
            }
        }
        Err(MvError::NonDirectoryToDirectory(
            source.quote().to_string(),
            target.quote().to_string(),
        )
        .into())
    } else {
        rename(source, target, opts, None, None, None).map_err(|e| match e {
            RenameError::Backup(e) => cannot_backup_error(e, target),
            // OS errors get the same "cannot move" context as GNU; our own
            // messages (e.g. "not replacing") are already complete.
            RenameError::Move(e) if e.raw_os_error().is_some() => {
                cannot_move_error(e, source, target)
            }
            RenameError::Move(e) => USimpleError::new(1, format!("{e}")),
        })
    }
}

fn assert_not_same_file(
    source: &Path,
    target: &Path,
    target_is_dir: bool,
    opts: &Options,
) -> UResult<()> {
    // we'll compare canonicalized_source and canonicalized_target for same file detection
    let canonicalized_source = match canonicalize(
        absolute(source)?,
        MissingHandling::Normal,
        ResolveMode::Logical,
    ) {
        Ok(source) if source.exists() => source,
        _ => absolute(source)?, // file or symlink target doesn't exist but its absolute path is still used for comparison
    };

    // special case if the target exists, is a directory, and the `-T` flag wasn't used
    let target_is_dir = target_is_dir && !opts.no_target_dir;
    let canonicalized_target = if target_is_dir {
        // `mv source_file target_dir` => target_dir/source_file
        // canonicalize the path that exists (target directory) and join the source file name
        canonicalize(
            absolute(target)?,
            MissingHandling::Normal,
            ResolveMode::Logical,
        )?
        .join(source.file_name().unwrap_or_default())
    } else {
        // `mv source target_dir/target` => target_dir/target
        // we canonicalize target_dir and join /target
        match absolute(target)?.parent() {
            Some(parent) if parent.to_str() != Some("") => {
                canonicalize(parent, MissingHandling::Normal, ResolveMode::Logical)?
                    .join(target.file_name().unwrap_or_default())
            }
            // path.parent() returns Some("") or None if there's no parent
            _ => absolute(target)?, // absolute paths should always have a parent, but we'll fall back just in case
        }
    };

    // Allow moving a symlink onto another hard link of its referent; replacing
    // the symlink's target name or the file's only link is still refused below.
    let symlink_onto_other_link = source.is_symlink()
        && canonicalized_source != canonicalized_target
        && uucore::fs::FileInformation::from_path(target, false)
            .is_ok_and(|info| info.number_of_links() > 1);

    let same_file = opts.backup == BackupMode::None
        && (canonicalized_source.eq(&canonicalized_target)
            || are_hardlinks_to_same_file(source, target)
            || (!symlink_onto_other_link
                && are_hardlinks_or_one_way_symlink_to_same_file(source, target)));

    // get the expected target path to show in errors
    // this is based on the argument and not canonicalized
    // only computed when an error is actually reported
    let target_display = || match source.file_name() {
        Some(file_name) if target_is_dir => {
            // join target_dir/source_file in a platform-independent manner
            let mut path = target
                .display()
                .to_string()
                .trim_end_matches('/')
                .to_owned();

            path.push('/');
            path.push_str(&file_name.to_string_lossy());

            path.quote().to_string()
        }
        _ => target.quote().to_string(),
    };

    if same_file
        && (canonicalized_source.eq(&canonicalized_target)
            || source.eq(Path::new("."))
            || source.ends_with("/.")
            || source.is_file())
    {
        // GNU mv skips the same-file check when it would not replace the
        // target anyway (-n, --update=none), so this is a silent no-op.
        if (opts.overwrite == OverwriteMode::NoClobber || opts.update == UpdateMode::None)
            && source.file_name().is_some()
        {
            return Ok(());
        }
        return Err(MvError::SameFile(source.quote().to_string(), target_display()).into());
    } else if (same_file || canonicalized_target.starts_with(canonicalized_source))
        // don't error if we're moving a symlink of a directory into itself;
        // a trailing slash makes lstat follow the link, so drop it first
        && !source.components().as_path().is_symlink()
    {
        return Err(
            MvError::SelfTargetSubdirectory(source.quote().to_string(), target_display()).into(),
        );
    }
    Ok(())
}

fn handle_multiple_paths(paths: &[PathBuf], opts: &Options) -> UResult<()> {
    if opts.no_target_dir {
        return Err(UUsageError::new(
            1,
            translate!("mv-error-extra-operand", "operand" => paths.last().unwrap().quote()),
        ));
    }
    let target_dir = paths.last().unwrap();
    let sources = &paths[..paths.len() - 1];

    move_files_into_dir(sources, target_dir, opts)
}

/// Execute the mv command. This moves 'source' to 'target', where
/// 'target' is a directory. If 'target' does not exist, and source is a single
/// file or directory, then 'source' will be renamed to 'target'.
pub fn mv(files: &[OsString], opts: &Options) -> UResult<()> {
    let paths = parse_paths(files, opts);

    if opts.exchange {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        return exchange_paths(&paths, opts);
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        return Err(USimpleError::new(
            1,
            translate!("mv-error-exchange-not-supported"),
        ));
    }

    if let Some(ref name) = opts.target_dir {
        return move_files_into_dir(&paths, &PathBuf::from(name), opts);
    }

    match paths.as_slice() {
        [path0, path1] => ignore_declined_prompt(handle_two_paths(path0, path1, opts)),
        _ => handle_multiple_paths(&paths, opts),
    }
}

/// Whether the user declined the prompt, which [`prompt_overwrite`] reports as an
/// empty error.
fn is_declined_prompt(error: &impl ToString) -> bool {
    error.to_string().is_empty()
}

/// A declined prompt is not a failure.
fn ignore_declined_prompt(result: UResult<()>) -> UResult<()> {
    match result {
        Err(e) if is_declined_prompt(&e) => Ok(()),
        result => result,
    }
}

/// Atomically exchange two paths with `--exchange` (renameat2 `RENAME_EXCHANGE`).
///
/// Unless `-T` is given, a directory destination selects the entry with the
/// same name as each source.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn exchange_paths(paths: &[PathBuf], opts: &Options) -> UResult<()> {
    if let Some(target_dir) = &opts.target_dir {
        return exchange_files_into_dir(paths, Path::new(target_dir), opts);
    }

    match paths {
        [] | [_] => Err(UUsageError::new(
            1,
            translate!("mv-error-exchange-two-operands"),
        )),
        [from, to] if opts.no_target_dir => {
            ignore_declined_prompt(exchange_two_paths(from, to, opts))
        }
        [_, _, extra, ..] if opts.no_target_dir => Err(UUsageError::new(
            1,
            translate!("mv-error-extra-operand", "operand" => extra.quote()),
        )),
        [sources @ .., target_dir] if target_dir.is_dir() => {
            exchange_files_into_dir(sources, target_dir, opts)
        }
        [from, to] => ignore_declined_prompt(exchange_two_paths(from, to, opts)),
        [.., target] => Err(MvError::TargetNotADirectory(target.quote().to_string()).into()),
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn exchange_files_into_dir(sources: &[PathBuf], target_dir: &Path, opts: &Options) -> UResult<()> {
    if !target_dir.is_dir() {
        return Err(MvError::NotADirectory(target_dir.quote().to_string()).into());
    }

    for source in sources {
        let Some(name) = source.file_name() else {
            show!(MvError::NoSuchFile(source.quote().to_string()));
            continue;
        };
        let result = exchange_two_paths(source, &target_dir.join(name), opts);
        if let Err(e) = ignore_declined_prompt(result) {
            show!(e);
        }
    }
    Ok(())
}

/// Atomically exchange the two given paths (renameat2 `RENAME_EXCHANGE`).
#[cfg(any(target_os = "linux", target_os = "android"))]
fn exchange_two_paths(from: &Path, to: &Path, opts: &Options) -> UResult<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};

    let canonicalize_or_absolute = |p: &Path| {
        canonicalize(absolute(p)?, MissingHandling::Normal, ResolveMode::Logical)
            .or_else(|_| absolute(p))
    };
    if canonicalize_or_absolute(from)?.eq(&canonicalize_or_absolute(to)?)
        || are_hardlinks_to_same_file(from, to)
    {
        return Err(MvError::SameFile(from.quote().to_string(), to.quote().to_string()).into());
    }

    // The source is stat'd before anything is attempted, so a missing source
    // is a failure to stat it whether or not the target happens to exist.
    from.symlink_metadata()
        .map_err_context(|| translate!("mv-error-cannot-stat", "path" => from.quote()))?;

    if to.symlink_metadata().is_ok()
        && !should_replace(from, to, opts).map_err(|e| {
            if e.raw_os_error().is_some() {
                cannot_exchange_error(e, from, to)
            } else {
                USimpleError::new(1, e.to_string())
            }
        })?
    {
        return Ok(());
    }

    renameat_with(CWD, from, CWD, to, RenameFlags::EXCHANGE)
        .map_err(io::Error::from)
        .map_err(|e| cannot_exchange_error(e, from, to))?;
    if opts.verbose {
        println!(
            "{}",
            translate!("mv-verbose-exchanged", "from" => from.quote(), "to" => to.quote())
        );
    }
    Ok(())
}

#[allow(clippy::cognitive_complexity)]
fn move_files_into_dir(files: &[PathBuf], target_dir: &Path, options: &Options) -> UResult<()> {
    // remember the moved destinations for further usage
    let mut moved_destinations: FxHashSet<PathBuf> =
        FxHashSet::with_capacity_and_hasher(files.len(), rustc_hash::FxBuildHasher);
    // Create hardlink tracking context
    #[cfg(unix)]
    let (mut hardlink_tracker, hardlink_scanner) = scan_hardlinks(files, options);

    if !target_dir.is_dir() {
        // A target that cannot be accessed at all is reported with the reason.
        fs::metadata(target_dir)
            .map_err_context(|| translate!("mv-error-target", "path" => target_dir.quote()))?;
        return Err(MvError::NotADirectory(target_dir.quote().to_string()).into());
    }

    let display_manager = options.progress_bar.then(MultiProgress::new);

    let count_progress = if let Some(ref display_manager) = display_manager {
        if files.len() > 1 {
            Some(
                display_manager.add(
                    ProgressBar::new(files.len().try_into().unwrap()).with_style(
                        ProgressStyle::with_template(&format!(
                            "{} {{msg}} {{wide_bar}} {{pos}}/{{len}}",
                            translate!("mv-progress-moving")
                        ))
                        .unwrap(),
                    ),
                ),
            )
        } else {
            None
        }
    } else {
        None
    };

    for sourcepath in files {
        if sourcepath.symlink_metadata().is_err() {
            show!(MvError::NoSuchFile(sourcepath.quote().to_string()));
            continue;
        }

        if let Some(ref pb) = count_progress {
            let msg = format!("{} (scanning hardlinks)", sourcepath.to_string_lossy());
            pb.set_message(msg);
        }

        let targetpath = if let Some(name) = sourcepath.file_name() {
            target_dir.join(name)
        } else {
            show!(MvError::NoSuchFile(sourcepath.quote().to_string()));
            continue;
        };

        if moved_destinations.contains(&targetpath) && options.backup != BackupMode::Numbered {
            // If the target file was already created in this mv call, do not overwrite
            show!(USimpleError::new(
                1,
                translate!("mv-error-will-not-overwrite-just-created", "target" => targetpath.quote(), "source" => sourcepath.quote()),
            ));
            continue;
        }

        // Check if we have mv dir1 dir2 dir2
        // And generate an error if this is the case
        if let Err(e) = assert_not_same_file(sourcepath, target_dir, true, options) {
            show!(e);
            continue;
        }

        #[cfg(unix)]
        let hardlink_params = (Some(&mut hardlink_tracker), Some(&hardlink_scanner));
        #[cfg(not(unix))]
        let hardlink_params = (None, None);

        match rename(
            sourcepath,
            &targetpath,
            options,
            display_manager.as_ref(),
            hardlink_params.0,
            hardlink_params.1,
        ) {
            Err(RenameError::Move(e)) if is_declined_prompt(&e) => {}
            Err(e) => {
                let e = match e {
                    RenameError::Backup(e) => cannot_backup_error(e, &targetpath),
                    RenameError::Move(e) => cannot_move_error(e, sourcepath, &targetpath),
                };
                if let Some(ref pb) = display_manager {
                    pb.suspend(|| show!(e));
                } else {
                    show!(e);
                }
            }
            Ok(()) => {
                moved_destinations.insert(targetpath.clone());
            }
        }
        if let Some(ref pb) = count_progress {
            pb.inc(1);
        }
    }
    Ok(())
}

fn should_replace(from: &Path, to: &Path, opts: &Options) -> io::Result<bool> {
    if opts.update == UpdateMode::None {
        if opts.debug {
            println!("{}", translate!("mv-debug-skipped", "target" => to.quote()));
        }
        return Ok(false);
    }

    if opts.update == UpdateMode::IfOlder {
        let from_metadata = fs::symlink_metadata(from)?;
        let to_metadata = fs::symlink_metadata(to)?;
        let from_is_dir =
            from_metadata.is_dir() || (path_ends_with_terminator(from) && from.is_dir());
        // Only a non-directory is skipped as up to date. A directory source is
        // always moved, and the rename reports it if it can't replace the
        // destination, as GNU mv does.
        if !from_is_dir && from_metadata.modified()? <= to_metadata.modified()? {
            if opts.debug {
                println!("{}", translate!("mv-debug-skipped", "target" => to.quote()));
            }
            return Ok(false);
        }
    }

    if opts.update == UpdateMode::NoneFail {
        let err_msg = translate!("mv-error-not-replacing", "target" => to.quote());
        return Err(io::Error::other(err_msg));
    }

    match opts.overwrite {
        OverwriteMode::NoClobber => {
            if opts.debug {
                println!("{}", translate!("mv-debug-skipped", "target" => to.quote()));
            }
            return Ok(false);
        }
        OverwriteMode::Interactive => prompt_overwrite(to, None)?,
        OverwriteMode::Force => {}
        OverwriteMode::Default => {
            // GNU mv prompts when stdin is a TTY and target is not writable
            let (writable, mode) = is_writable(to);
            if !writable && io::stdin().is_terminal() {
                prompt_overwrite(to, mode)?;
            }
        }
    }
    Ok(true)
}

enum RenameError {
    Backup(io::Error),
    Move(io::Error),
}

impl From<io::Error> for RenameError {
    fn from(err: io::Error) -> Self {
        Self::Move(err)
    }
}

fn cannot_backup_error(e: io::Error, target: &Path) -> Box<dyn UError> {
    e.map_err_context(|| translate!("backup-error-cannot-backup", "file" => target.quote()))
}

fn rename(
    from: &Path,
    to: &Path,
    opts: &Options,
    display_manager: Option<&MultiProgress>,
    #[cfg(unix)] hardlink_tracker: Option<&mut HardlinkTracker>,
    #[cfg(unix)] hardlink_scanner: Option<&HardlinkGroupScanner>,
    #[cfg(not(unix))] _hardlink_tracker: Option<()>,
    #[cfg(not(unix))] _hardlink_scanner: Option<()>,
) -> Result<(), RenameError> {
    let mut backup_path = None;

    // The destination entry itself is replaced, so look at it without
    // following symlinks: a dangling symlink is still there to protect.
    if to.symlink_metadata().is_ok() {
        if !should_replace(from, to, opts)? {
            return Ok(());
        }

        backup_path =
            backup_control::backup_with(opts.backup, to, &opts.suffix, |dst, no_clobber| {
                rename_with_fallback(
                    to,
                    dst,
                    display_manager,
                    false,
                    opts.no_copy,
                    no_clobber,
                    None,
                    None,
                )
            })
            .map_err(RenameError::Backup)?;
    }

    // "to" may no longer exist if it was backed up
    // `symlink_metadata` does not follow symlinks, so a symlink to a directory
    // is not reported as a directory, as with the previous
    // `to.exists() && to.is_dir() && !to.is_symlink()` check
    if to
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
    {
        // normalize behavior between *nix and windows
        // A symlink to a directory is not a directory: like any other
        // non-directory, it must not replace the empty directory. Drop
        // trailing slashes first, as they make lstat follow the symlink.
        if from
            .components()
            .as_path()
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_dir())
        {
            if is_empty_dir(to) {
                fs::remove_dir(to)?;
            } else {
                return Err(RenameError::Move(io::Error::new(
                    io::ErrorKind::DirectoryNotEmpty,
                    translate!("mv-error-directory-not-empty"),
                )));
            }
        }
    }

    #[cfg(unix)]
    {
        rename_with_fallback(
            from,
            to,
            display_manager,
            opts.verbose,
            opts.no_copy,
            false,
            hardlink_tracker,
            hardlink_scanner,
        )?;
    }
    #[cfg(not(unix))]
    {
        rename_with_fallback(
            from,
            to,
            display_manager,
            opts.verbose,
            opts.no_copy,
            false,
            None,
            None,
        )?;
    }

    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    if let Some(ref context) = opts.context {
        // -Z gives an empty context, which means the default context for `to`
        let context = Some(context).filter(|c| !c.is_empty());
        set_selinux_security_context(to, context).map_err(|e| io::Error::other(e.to_string()))?;
    }

    if opts.verbose {
        let message = if let Some(path) = backup_path {
            translate!("mv-verbose-renamed-with-backup", "from" => from.quote(), "to" => to.quote(), "backup" => path.quote())
        } else {
            translate!("mv-verbose-renamed", "from" => from.quote(), "to" => to.quote())
        };

        match display_manager {
            Some(pb) => pb.suspend(|| {
                println!("{message}");
            }),
            None => println!("{message}"),
        }
    }
    Ok(())
}

fn is_directory_not_empty_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::DirectoryNotEmpty
}

#[cfg(unix)]
fn is_fifo(filetype: fs::FileType) -> bool {
    filetype.is_fifo()
}

#[cfg(not(unix))]
fn is_fifo(_filetype: fs::FileType) -> bool {
    false
}

/// A wrapper around `fs::rename`, so that if it fails, we try falling back on
/// copying and removing.
/// Add GNU's "cannot move" (or "cannot overwrite" for a non-empty
/// directory) context to an error from `rename`.
/// `--exchange` swaps two paths, so neither is the "source" being moved onto
/// the other. Report the pair instead of a direction.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn cannot_exchange_error(e: io::Error, source: &Path, target: &Path) -> Box<dyn UError> {
    let message = translate!(
        "mv-error-cannot-exchange",
        "source" => source.quote(),
        "target" => target.quote()
    );
    e.map_err_context(|| message)
}

fn cannot_move_error(e: io::Error, source: &Path, target: &Path) -> Box<dyn UError> {
    let message = if is_directory_not_empty_error(&e) {
        translate!(
            "mv-error-cannot-overwrite-non-empty-directory",
            "target" => target.quote()
        )
    } else {
        translate!(
            "mv-error-cannot-move",
            "source" => source.quote(),
            "target" => target.quote()
        )
    };
    e.map_err_context(|| message)
}

/// Drop the trailing slashes of `to` when a directory is moved there.
///
/// Windows sometimes rejects them with `ERROR_INVALID_PARAMETER`. They are kept
/// for other sources, which must not be moved to a name ending with a slash.
#[cfg(windows)]
fn strip_dir_target_slashes<'a>(from: &Path, to: &'a Path) -> &'a Path {
    if path_ends_with_terminator(to) && from.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        to.components().as_path()
    } else {
        to
    }
}

#[allow(clippy::too_many_arguments)]
fn rename_with_fallback(
    from: &Path,
    to: &Path,
    display_manager: Option<&MultiProgress>,
    verbose: bool,
    no_copy: bool,
    no_clobber: bool,
    #[cfg(unix)] hardlink_tracker: Option<&mut HardlinkTracker>,
    #[cfg(unix)] hardlink_scanner: Option<&HardlinkGroupScanner>,
    #[cfg(not(unix))] _hardlink_tracker: Option<()>,
    #[cfg(not(unix))] _hardlink_scanner: Option<()>,
) -> io::Result<()> {
    #[cfg(windows)]
    let to = strip_dir_target_slashes(from, to);

    let rename_res = if no_clobber {
        backup_control::rename_noreplace(from, to)
    } else {
        fs::rename(from, to)
    };

    rename_res.or_else(|err| {
        // We will only copy if:
        // 1. Files are on different devices (CrossesDevices / EXDEV error)
        // 2. On Windows, if the target file exists and source file is opened by another process
        //    (MoveFileExW fails with "Access Denied" even if the source file has FILE_SHARE_DELETE permission)
        let should_fallback = err.kind() == io::ErrorKind::CrossesDevices
            || (err.kind() == io::ErrorKind::PermissionDenied
                && from.is_file()
                && can_delete_file(from));
        if !should_fallback || no_copy {
            return Err(err);
        }
        if no_clobber && to.symlink_metadata().is_ok() {
            return Err(backup_control::already_exists_error());
        }
        // Get metadata without following symlinks
        let metadata = from.symlink_metadata()?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            rename_symlink_fallback(from, to, no_clobber)
        } else if file_type.is_dir() {
            #[cfg(unix)]
            {
                with_optional_hardlink_context(
                    hardlink_tracker,
                    hardlink_scanner,
                    from,
                    &HardlinkOptions { verbose },
                    |tracker, scanner| {
                        rename_dir_fallback(
                            from,
                            to,
                            display_manager,
                            verbose,
                            no_clobber,
                            Some(tracker),
                            Some(scanner),
                        )
                    },
                )
            }
            #[cfg(not(unix))]
            {
                rename_dir_fallback(from, to, display_manager, verbose, no_clobber)
            }
        } else if is_fifo(file_type) {
            rename_fifo_fallback(from, to, no_clobber)
        } else {
            #[cfg(unix)]
            {
                with_optional_hardlink_context(
                    hardlink_tracker,
                    hardlink_scanner,
                    from,
                    &HardlinkOptions { verbose },
                    |tracker, scanner| {
                        rename_file_fallback(from, to, no_clobber, Some(tracker), Some(scanner))
                    },
                )
            }
            #[cfg(not(unix))]
            {
                rename_file_fallback(from, to, no_clobber)
            }
        }
    })
}

/// Replace the destination with a new pipe with the same name as the source.
#[cfg(unix)]
fn rename_fifo_fallback(from: &Path, to: &Path, no_clobber: bool) -> io::Result<()> {
    if !no_clobber && to.try_exists()? {
        fs::remove_file(to)?;
    }
    copy_fifo(from, to)?;
    fs::remove_file(from)
}

/// Create a FIFO at `to` with the ownership, mode and times of the one at `from`.
#[cfg(unix)]
fn copy_fifo(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{Mode, OFlags, open};
    use std::os::unix::fs::MetadataExt;

    let from_meta = from.symlink_metadata()?;
    // Private until it has its owner, as for regular files.
    // rustix::fs::mkfifoat is linux only
    nix::unistd::mkfifo(to, nix::sys::stat::Mode::from_bits_truncate(0o600))?;
    // Opening for reading with O_NONBLOCK does not wait for a writer.
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fifo = open(to, flags, Mode::empty()).map(fs::File::from);
    let ownership_preserved = preserve_ownership(from, to).unwrap_or(false);
    if let Ok(fifo) = fifo {
        let mode = preserved_mode(from_meta.mode(), ownership_preserved);
        let _ = fifo.set_permissions(fs::Permissions::from_mode(mode));
        preserve_times(&from_meta, &fifo);
    }
    Ok(())
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "fn sig must match on all platforms"
)]
fn rename_fifo_fallback(_from: &Path, _to: &Path, _no_clobber: bool) -> io::Result<()> {
    Ok(())
}

/// Move the given symlink to the given destination. On Windows, dangling
/// symlinks return an error.
#[cfg(unix)]
fn rename_symlink_fallback(from: &Path, to: &Path, no_clobber: bool) -> io::Result<()> {
    // Reading the link changes its access time.
    #[cfg(not(target_os = "redox"))]
    let from_meta = from.symlink_metadata()?;
    let path_symlink_points_to = fs::read_link(from)?;

    // On AlreadyExists, fall through to atomic temp-and-rename so the
    // destination is replaced rather than the call failing, unless no_clobber is set.
    match unix::fs::symlink(&path_symlink_points_to, to) {
        Ok(()) => {}
        Err(e) if !no_clobber && e.kind() == io::ErrorKind::AlreadyExists => {
            #[cfg(not(target_os = "redox"))]
            uucore::fs::replace_link(&path_symlink_points_to, to, true)?;
            #[cfg(target_os = "redox")]
            {
                fs::remove_file(to)?;
                unix::fs::symlink(&path_symlink_points_to, to)?;
            }
        }
        Err(e) => return Err(e),
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "android",
        target_os = "netbsd"
    ))]
    {
        if let Ok(failed) = fsxattr::copy_xattrs_ignore_unsupported(from, to) {
            show_xattr_failures(None, failed);
        }
    }
    let _ = preserve_ownership(from, to);
    #[cfg(not(target_os = "redox"))]
    preserve_times_by_path(&from_meta, to);
    fs::remove_file(from)
}
#[cfg(windows)]
fn rename_symlink_fallback(from: &Path, to: &Path, _no_clobber: bool) -> io::Result<()> {
    let path_symlink_points_to = fs::read_link(from)?;
    if path_symlink_points_to.exists() {
        if path_symlink_points_to.is_dir() {
            windows::fs::symlink_dir(&path_symlink_points_to, to)?;
        } else {
            windows::fs::symlink_file(&path_symlink_points_to, to)?;
        }
        fs::remove_file(from)
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            translate!("mv-error-dangling-symlink"),
        ))
    }
}

#[cfg(target_os = "wasi")]
fn rename_symlink_fallback(_from: &Path, _to: &Path, _no_clobber: bool) -> io::Result<()> {
    Err(io::Error::other(translate!("mv-error-no-symlink-support")))
}

fn rename_dir_fallback(
    from: &Path,
    to: &Path,
    display_manager: Option<&MultiProgress>,
    verbose: bool,
    no_clobber: bool,
    #[cfg(unix)] hardlink_tracker: Option<&mut HardlinkTracker>,
    #[cfg(unix)] hardlink_scanner: Option<&HardlinkGroupScanner>,
) -> io::Result<()> {
    // We remove the destination directory if it exists to match the
    // behavior of `fs::rename`, unless no_clobber is set.
    if !no_clobber && to.exists() {
        fs::remove_dir_all(to)?;
    }

    // Calculate total size of directory
    // Silently degrades:
    //    If finding the total size fails for whatever reason,
    //    the progress bar wont be shown for this file / dir.
    //    (Move will probably fail due to permission error later?)
    let total_size = display_manager.and_then(|_| get_dir_size(from).ok());

    let progress_bar = match (display_manager, total_size) {
        (Some(display_manager), Some(total_size)) => {
            let template = "{msg}: [{elapsed_precise}] {wide_bar} {bytes:>7}/{total_bytes:7}";
            let style = ProgressStyle::with_template(template).unwrap();
            let bar = ProgressBar::new(total_size).with_style(style);
            Some(display_manager.add(bar))
        }
        (_, _) => None,
    };

    // Retrieve xattrs through a file descriptor so a concurrent renamer cannot
    // redirect the list/get calls to a different inode.
    #[cfg(any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "android",
        target_os = "netbsd"
    ))]
    let xattrs = {
        use std::fs::File;
        File::open(from)
            .and_then(|f| fsxattr::retrieve_xattrs_fd(&f))
            .unwrap_or_else(|_| FxHashMap::default())
    };

    // Moving the symlinks out of `from` changes its times, so read them first.
    #[cfg(unix)]
    let from_meta = from.symlink_metadata()?;

    // Use directory copying (with or without hardlink support)
    copy_dir_contents(
        from,
        to,
        #[cfg(unix)]
        hardlink_tracker,
        #[cfg(unix)]
        hardlink_scanner,
        verbose,
        progress_bar.as_ref(),
        display_manager,
    )?;

    // Apply xattrs using a file descriptor to avoid TOCTOU races, ignoring
    // ENOTSUP/EOPNOTSUPP (filesystem without xattr support, which is expected
    // for cross-device moves).
    //
    // The fd is opened read-only: a directory cannot be opened for writing, and
    // fsetxattr checks write permission on the inode, not the open mode.
    #[cfg(any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "android",
        target_os = "netbsd"
    ))]
    {
        use std::fs::File;
        let dest = File::open(to)?;
        fsxattr::apply_xattrs_fd_ignore_unsupported(&dest, xattrs)?;
    }

    // As for subdirectories, the mode and times go on last.
    #[cfg(unix)]
    if let (Ok(src), Ok(dst)) = (open_dir_nofollow(from), open_dir_nofollow(to)) {
        copy_dir_mode(&src, &dst);
        preserve_times(&from_meta, &dst);
    }

    // Remove the source directory after successful copy
    fs::remove_dir_all(from)?;

    Ok(())
}

/// Copy directory recursively, optionally preserving hardlinks
/// Create `path`, refusing to reuse anything already there.
///
/// `create_dir_all` would accept a symlink planted at `path` after the caller
/// removed the destination, redirecting the move out of the destination tree.
///
/// The directory starts private (0700): its real mode is applied only after its
/// contents are copied, and until then, or for good if the copy fails, the
/// umask-based 0755 would expose entries that a 0700 source kept hidden.
fn create_dir_fail_closed(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    let created = unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(path);
    #[cfg(not(unix))]
    let created = fs::create_dir(path);
    created.map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                translate!("mv-error-dest-appeared", "path" => path.quote()),
            )
        } else {
            e
        }
    })
}

fn get_dir_size(path: &Path) -> io::Result<u64> {
    let metadata = path.symlink_metadata()?;

    if !metadata.is_dir() {
        return Ok(metadata.len());
    }

    let mut size = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        size += entry.metadata()?.len();
        if entry.file_type()?.is_dir() {
            size += get_dir_size(&entry.path())?;
        }
    }
    Ok(size)
}

fn copy_dir_contents(
    from: &Path,
    to: &Path,
    #[cfg(unix)] hardlink_tracker: Option<&mut HardlinkTracker>,
    #[cfg(unix)] hardlink_scanner: Option<&HardlinkGroupScanner>,
    verbose: bool,
    progress_bar: Option<&ProgressBar>,
    display_manager: Option<&MultiProgress>,
) -> io::Result<()> {
    // Create the destination directory
    create_dir_fail_closed(to)?;

    #[cfg(unix)]
    {
        // Preserve ownership (uid/gid) of the top-level directory
        let _ = preserve_ownership(from, to);

        if let (Some(tracker), Some(scanner)) = (hardlink_tracker, hardlink_scanner) {
            copy_dir_contents_recursive(
                from,
                to,
                tracker,
                scanner,
                verbose,
                progress_bar,
                display_manager,
            )?;
        }
    }
    #[cfg(not(unix))]
    {
        copy_dir_contents_recursive(from, to, verbose, progress_bar, display_manager)?;
    }

    Ok(())
}

fn copy_dir_contents_recursive(
    from_dir: &Path,
    to_dir: &Path,
    #[cfg(unix)] hardlink_tracker: &mut HardlinkTracker,
    #[cfg(unix)] hardlink_scanner: &HardlinkGroupScanner,
    verbose: bool,
    progress_bar: Option<&ProgressBar>,
    display_manager: Option<&MultiProgress>,
) -> io::Result<()> {
    // Helper closure to print verbose messages
    let print_verbose = |from: &Path, to: &Path| {
        if verbose {
            let message =
                translate!("mv-verbose-renamed", "from" => from.quote(), "to" => to.quote());
            match display_manager {
                Some(pb) => pb.suspend(|| {
                    println!("{message}");
                }),
                None => println!("{message}"),
            }
        }
    };

    let entries = fs::read_dir(from_dir)?;

    for entry in entries {
        let entry = entry?;
        let from_path = entry.path();
        let file_name = from_path.file_name().unwrap();
        let to_path = to_dir.join(file_name);

        if let Some(pb) = progress_bar {
            pb.set_message(from_path.to_string_lossy().to_string());
        }

        if from_path.is_symlink() {
            // Handle symlinks first, before checking is_dir() which follows symlinks.
            // This prevents symlinks to directories from being expanded into full copies.
            #[cfg(unix)]
            {
                copy_file_with_hardlinks_helper(
                    &from_path,
                    &to_path,
                    hardlink_tracker,
                    hardlink_scanner,
                )?;
            }
            #[cfg(not(unix))]
            {
                rename_symlink_fallback(&from_path, &to_path, false)?;
            }

            print_verbose(&from_path, &to_path);
        } else if from_path.is_dir() {
            // Recursively copy subdirectory (only real directories, not symlinks)
            #[cfg(unix)]
            let from_meta = from_path.symlink_metadata()?;
            create_dir_fail_closed(&to_path)?;

            // Preserve ownership (uid/gid) of the subdirectory
            #[cfg(unix)]
            let _ = preserve_ownership(&from_path, &to_path);

            print_verbose(&from_path, &to_path);

            copy_dir_contents_recursive(
                &from_path,
                &to_path,
                #[cfg(unix)]
                hardlink_tracker,
                #[cfg(unix)]
                hardlink_scanner,
                verbose,
                progress_bar,
                display_manager,
            )?;

            #[cfg(unix)]
            copy_subdir_attributes(&from_path, &from_meta, &to_path);
        } else {
            // Copy file with or without hardlink support based on platform
            #[cfg(unix)]
            {
                copy_file_with_hardlinks_helper(
                    &from_path,
                    &to_path,
                    hardlink_tracker,
                    hardlink_scanner,
                )?;
            }
            #[cfg(not(unix))]
            {
                // Symlinks are already handled above, so this is always a regular file
                fs::copy(&from_path, &to_path)?;
            }

            print_verbose(&from_path, &to_path);
        }

        if let Some(pb) = progress_bar
            && let Ok(metadata) = from_path.metadata()
        {
            pb.inc(metadata.len());
        }
    }

    Ok(())
}

/// Give a subdirectory copied by the cross-device fallback the xattrs (POSIX
/// ACLs included), the mode and the times of its source, whose metadata was
/// `from_meta` before the copy.
///
/// This runs once the subdirectory's contents are copied, so that neither a
/// default ACL nor a read-only mode applies to the entries created in it.
/// Both directories are opened without following symlinks, and the xattrs and
/// mode go through those fds, so a path swapped for a symlink is not followed.
#[cfg(unix)]
fn copy_subdir_attributes(from: &Path, from_meta: &fs::Metadata, to: &Path) {
    let (Ok(src), Ok(dst)) = (open_dir_nofollow(from), open_dir_nofollow(to)) else {
        return;
    };
    #[cfg(any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "android",
        target_os = "netbsd"
    ))]
    {
        if let Ok(failed) = fsxattr::copy_xattrs_fd(&src, &dst) {
            show_xattr_failures(Some(to), failed);
        }
    }
    copy_dir_mode(&src, &dst);
    preserve_times(from_meta, &dst);
}

/// Give `dest` the access and modification times in `source`, if possible.
#[cfg(unix)]
fn preserve_times(source: &fs::Metadata, dest: &fs::File) {
    if let (Ok(accessed), Ok(modified)) = (source.accessed(), source.modified()) {
        let times = fs::FileTimes::new()
            .set_accessed(accessed)
            .set_modified(modified);
        let _ = dest.set_times(times);
    }
}

/// Like [`preserve_times`], for a symlink, which cannot be opened.
#[cfg(all(unix, not(target_os = "redox")))]
fn preserve_times_by_path(source: &fs::Metadata, dest: &Path) {
    use rustix::fs::{AtFlags, CWD, Timespec, Timestamps, utimensat};
    use std::os::unix::fs::MetadataExt;

    let times = Timestamps {
        last_access: Timespec {
            tv_sec: source.atime(),
            tv_nsec: source.atime_nsec() as _,
        },
        last_modification: Timespec {
            tv_sec: source.mtime(),
            tv_nsec: source.mtime_nsec() as _,
        },
    };
    let _ = utimensat(CWD, dest, &times, AtFlags::SYMLINK_NOFOLLOW);
}

/// Give the directory `dst` the mode of `src`.
///
/// Call it after the ACL is set: while a directory has an ACL, the group bits
/// of its mode are the ACL mask, and chmod sets the mask from them.
#[cfg(unix)]
fn copy_dir_mode(src: &fs::File, dst: &fs::File) {
    use std::os::unix::fs::MetadataExt;

    if let (Ok(src_meta), Ok(dst_meta)) = (src.metadata(), dst.metadata()) {
        let ownership_preserved =
            src_meta.uid() == dst_meta.uid() && src_meta.gid() == dst_meta.gid();
        let mode = preserved_mode(src_meta.mode(), ownership_preserved);
        let _ = dst.set_permissions(fs::Permissions::from_mode(mode));
    }
}

#[cfg(unix)]
fn open_dir_nofollow(path: &Path) -> io::Result<fs::File> {
    use rustix::fs::{Mode, OFlags, open};

    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    Ok(open(path, flags, Mode::empty())?.into())
}

#[cfg(unix)]
fn copy_file_with_hardlinks_helper(
    from: &Path,
    to: &Path,
    hardlink_tracker: &mut HardlinkTracker,
    hardlink_scanner: &HardlinkGroupScanner,
) -> io::Result<()> {
    // Check if this file should be a hardlink to an already-copied file
    use crate::hardlink::HardlinkOptions;
    let hardlink_options = HardlinkOptions::default();
    // Create a hardlink instead of copying
    if let Some(existing_target) =
        hardlink_tracker.check_hardlink(from, to, hardlink_scanner, &hardlink_options)
    {
        fs::hard_link(&existing_target, to)?;
        return Ok(());
    }

    if from.is_symlink() {
        // Copy a symlink file (no-follow).
        // rename_symlink_fallback already preserves ownership and removes the source.
        rename_symlink_fallback(from, to, false)?;
    } else if is_fifo(from.symlink_metadata()?.file_type()) {
        copy_fifo(from, to)?;
    } else {
        copy_regular_file(from, to, false)?;
    }

    Ok(())
}

/// Copy a regular file with its xattrs, ownership, mode and times.
///
/// Open src/dst with `O_NOFOLLOW` and keep the fds alive across copy, chown,
/// xattr, and chmod so a concurrent path-swap can't redirect any step to a
/// different inode.
#[cfg(unix)]
fn copy_regular_file(from: &Path, to: &Path, no_clobber: bool) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use uucore::safe_copy::{DEST_INITIAL_MODE, create_dest_restrictive, open_source};

    let src_file = open_source(from, /* nofollow */ true)?;
    let src_meta = src_file.metadata()?;
    if !src_meta.is_file() {
        // Reading a device could never end.
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut dst_file = if no_clobber {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(DEST_INITIAL_MODE)
            .open(to)?
    } else {
        create_dest_restrictive(to, /* nofollow */ true)?
    };
    uucore::buf_copy::copy_fast(&mut &src_file, &mut dst_file)?;

    #[cfg(any(
        target_os = "freebsd",
        target_os = "hurd",
        target_os = "linux",
        target_os = "android",
        target_os = "netbsd"
    ))]
    if let Ok(failed) = fsxattr::copy_xattrs_fd(&src_file, &dst_file) {
        show_xattr_failures(Some(to), failed);
    }

    // chown before chmod: chown(2) clears setuid/setgid for non-root,
    // so the final mode must be applied last to preserve those bits.
    let ownership_preserved = preserve_ownership(from, to).unwrap_or(false);
    let dest_mode = preserved_mode(src_meta.mode(), ownership_preserved);
    let _ = dst_file.set_permissions(fs::Permissions::from_mode(dest_mode));
    preserve_times(&src_meta, &dst_file);
    Ok(())
}

fn rename_file_fallback(
    from: &Path,
    to: &Path,
    no_clobber: bool,
    #[cfg(unix)] hardlink_tracker: Option<&mut HardlinkTracker>,
    #[cfg(unix)] hardlink_scanner: Option<&HardlinkGroupScanner>,
) -> io::Result<()> {
    // Remove existing target file if it exists, unless no_clobber is set
    if !no_clobber {
        if to.is_symlink() {
            fs::remove_file(to).map_err(|err| {
                let inter_device_msg = translate!("mv-error-inter-device-move-failed", "from" => from.quote(), "to" => to.quote(), "err" => err);
                io::Error::new(err.kind(), inter_device_msg)
            })?;
        } else if to.exists() {
            // For non-symlinks, just remove the file without special error handling
            fs::remove_file(to)?;
        }
    }

    // Check if this file is part of a hardlink group and if so, create a hardlink instead of copying
    #[cfg(unix)]
    {
        if let (Some(tracker), Some(scanner)) = (hardlink_tracker, hardlink_scanner) {
            use crate::hardlink::HardlinkOptions;
            let hardlink_options = HardlinkOptions::default();
            if let Some(existing_target) =
                tracker.check_hardlink(from, to, scanner, &hardlink_options)
            {
                // Create a hardlink to the first moved file instead of copying
                fs::hard_link(&existing_target, to)?;
                fs::remove_file(from)?;
                return Ok(());
            }
        }
    }

    #[cfg(unix)]
    copy_regular_file(from, to, no_clobber).map_err(|err| {
        if no_clobber && err.kind() == io::ErrorKind::AlreadyExists {
            err
        } else {
            io::Error::new(err.kind(), translate!("mv-error-permission-denied"))
        }
    })?;

    #[cfg(not(unix))]
    {
        if no_clobber {
            let mut src_file = fs::File::open(from)?;
            let mut dst_file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(to)?;
            let copy_res = io::copy(&mut src_file, &mut dst_file);
            drop(dst_file);
            if let Err(err) = copy_res {
                let _ = fs::remove_file(to);
                return Err(io::Error::new(
                    err.kind(),
                    translate!("mv-error-permission-denied"),
                ));
            }
        } else {
            fs::copy(from, to).map_err(|err| {
                io::Error::new(err.kind(), translate!("mv-error-permission-denied"))
            })?;
        }
    }

    fs::remove_file(from)
        .map_err(|err| io::Error::new(err.kind(), translate!("mv-error-permission-denied")))?;
    Ok(())
}

/// Report xattr failures as warnings without failing the move. When `to` is
/// provided, unsupported xattrs produce one warning for the file, except when
/// only POSIX ACLs could not be set. Other failures are reported per attribute.
#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "android",
    target_os = "netbsd"
))]
fn show_xattr_failures(to: Option<&Path>, failed: Vec<(OsString, io::Error)>) {
    use uucore::error::strip_errno;
    use uucore::show_error;

    let failed = if let Some(to) = to {
        let (unsupported, failed): (Vec<_>, Vec<_>) = failed
            .into_iter()
            .partition(|(_, err)| fsxattr::is_xattr_unsupported(err));
        let is_acl = |name: &OsString| {
            matches!(
                name.to_str(),
                Some("system.posix_acl_access" | "system.posix_acl_default")
            )
        };
        if let Some((_, err)) = unsupported.iter().find(|(name, _)| !is_acl(name)) {
            show_error!(
                "{}",
                translate!(
                    "mv-error-setting-attributes",
                    "path" => to.quote(),
                    "err" => strip_errno(err)
                )
            );
        }
        failed
    } else {
        failed
    };

    for (name, err) in failed {
        show_error!(
            "{}",
            translate!(
                "mv-error-setting-attribute",
                "name" => name.quote(),
                "err" => strip_errno(&err)
            )
        );
    }
}

/// Preserve ownership (uid/gid) from source to destination.
/// Uses lchown so it works on symlinks without following them.
/// Errors are silently ignored for non-root users who cannot chown.
///
/// Returns whether the destination ended up with the source's uid and gid.
/// Callers that re-apply the source mode must strip setuid/setgid when this is
/// false: those bits on a file that changed hands grant the new owner's
/// identity, not the original one's, which is why GNU drops them.
#[cfg(unix)]
fn preserve_ownership(from: &Path, to: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;

    let source_meta = from.symlink_metadata()?;
    let uid = source_meta.uid();
    let gid = source_meta.gid();

    let dest_meta = to.symlink_metadata()?;
    let dest_uid = dest_meta.uid();
    let dest_gid = dest_meta.gid();

    // Only chown if ownership actually differs
    if uid != dest_uid || gid != dest_gid {
        use uucore::perms::{Verbosity, VerbosityLevel, wrap_chown};
        // Use follow=false so lchown is used (works on symlinks)
        // Silently ignore errors: non-root users typically cannot chown to
        // arbitrary uid, matching GNU mv behavior which also uses best-effort.
        if wrap_chown(
            to,
            &dest_meta,
            Some(uid),
            Some(gid),
            false,
            Verbosity {
                groups_only: false,
                level: VerbosityLevel::Silent,
            },
        )
        .is_err()
        {
            return Ok(false);
        }
    }

    Ok(true)
}

fn is_empty_dir(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut contents| contents.next().is_none())
}

/// Check if file is writable, returning the mode for potential reuse.
#[cfg(unix)]
fn is_writable(path: &Path) -> (bool, Option<u32>) {
    if let Ok(metadata) = path.symlink_metadata() {
        let mode = metadata.permissions().mode();
        // Check if user write bit is set
        ((mode & 0o200) != 0, Some(mode))
    } else {
        (false, None) // If we can't get metadata, prompt user to be safe
    }
}

/// Check if file is writable.
#[cfg(not(unix))]
fn is_writable(path: &Path) -> (bool, Option<u32>) {
    if let Ok(metadata) = path.symlink_metadata() {
        (!metadata.permissions().readonly(), None)
    } else {
        (false, None) // If we can't get metadata, prompt user to be safe
    }
}

#[cfg(unix)]
fn get_interactive_prompt(to: &Path, cached_mode: Option<u32>) -> String {
    // Use cached mode if available, otherwise fetch it
    let mode = cached_mode.or_else(|| to.symlink_metadata().ok().map(|m| m.permissions().mode()));
    if let Some(mode) = mode {
        let file_mode = mode & 0o777;
        // Check if file is not writable by user
        if (mode & 0o200) == 0 {
            let perms = display_permissions_unix(mode, false);
            let mode_info = format!("{file_mode:04o} ({perms})");
            return translate!("mv-prompt-overwrite-mode", "target" => to.quote(), "mode_info" => mode_info);
        }
    }
    translate!("mv-prompt-overwrite", "target" => to.quote())
}

#[cfg(not(unix))]
fn get_interactive_prompt(to: &Path, _cached_mode: Option<u32>) -> String {
    translate!("mv-prompt-overwrite", "target" => to.quote())
}

/// Prompts the user for confirmation and returns an empty error if declined.
fn prompt_overwrite(to: &Path, cached_mode: Option<u32>) -> io::Result<()> {
    if !prompt_yes!("{}", get_interactive_prompt(to, cached_mode)) {
        return Err(io::Error::other(""));
    }
    Ok(())
}

/// Checks if a file can be deleted by attempting to open it with delete permissions.
#[cfg(windows)]
fn can_delete_file(path: &Path) -> bool {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::DELETE;

    OpenOptions::new().access_mode(DELETE).open(path).is_ok()
}

#[cfg(not(windows))]
fn can_delete_file(_: &Path) -> bool {
    // On non-Windows platforms, always return false to indicate that we don't need
    // to try the copy+delete fallback. This is because on Unix-like systems,
    // rename() failing with errors other than EXDEV means the operation cannot
    // succeed even with a copy+delete approach (e.g. permission errors).
    false
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn test_strip_dir_target_slashes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("dir");
        let file = tmp.path().join("file");
        fs::create_dir(&dir).unwrap();
        fs::write(&file, "").unwrap();

        // `Path` ignores trailing slashes when comparing, `OsStr` does not
        let strip = |from: &Path, to| strip_dir_target_slashes(from, Path::new(to)).as_os_str();
        assert_eq!(strip(&dir, "new/"), "new");
        assert_eq!(strip(&dir, "a\\new\\\\"), "a\\new");
        assert_eq!(strip(&dir, "new"), "new");
        assert_eq!(strip(&dir, "C:\\"), "C:\\");
        assert_eq!(strip(&file, "new/"), "new/");
    }

    /// Run the copy used when `from` can't be renamed to another file system.
    #[cfg(unix)]
    fn copy_no_clobber(kind: &str, from: &Path, to: &Path) -> io::Result<()> {
        match kind {
            "file" => rename_file_fallback(from, to, true, None, None),
            "dir" => with_optional_hardlink_context(
                None,
                None,
                from,
                &HardlinkOptions { verbose: false },
                |tracker, scanner| {
                    rename_dir_fallback(from, to, None, false, true, Some(tracker), Some(scanner))
                },
            ),
            "symlink" => rename_symlink_fallback(from, to, true),
            "fifo" => rename_fifo_fallback(from, to, true),
            _ => unreachable!(),
        }
    }

    #[cfg(unix)]
    fn create_source(kind: &str, path: &Path) {
        match kind {
            "file" => fs::write(path, "new").unwrap(),
            "dir" => {
                fs::create_dir(path).unwrap();
                fs::write(path.join("f"), "new").unwrap();
            }
            "symlink" => unix::fs::symlink("new", path).unwrap(),
            "fifo" => {
                nix::unistd::mkfifo(path, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
            }
            _ => unreachable!(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_no_clobber_fallback_keeps_an_existing_destination() {
        for kind in ["file", "dir", "symlink", "fifo"] {
            let tmp = tempfile::tempdir().unwrap();
            let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
            create_source(kind, &from);
            if kind == "dir" {
                fs::create_dir(&to).unwrap();
                fs::write(to.join("old"), "old").unwrap();
            } else {
                fs::write(&to, "old").unwrap();
            }

            let err = copy_no_clobber(kind, &from, &to).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::AlreadyExists, "{kind}");
            assert!(from.symlink_metadata().is_ok(), "{kind}");
            let old = if kind == "dir" { to.join("old") } else { to };
            assert_eq!(fs::read(old).unwrap(), b"old", "{kind}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_no_clobber_fallback_moves_to_a_new_name() {
        for kind in ["file", "dir", "symlink", "fifo"] {
            let tmp = tempfile::tempdir().unwrap();
            let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
            create_source(kind, &from);
            let file_type = from.symlink_metadata().unwrap().file_type();

            copy_no_clobber(kind, &from, &to).unwrap();
            assert!(from.symlink_metadata().is_err(), "{kind}");
            assert_eq!(to.symlink_metadata().unwrap().file_type(), file_type);
            match kind {
                "file" => assert_eq!(fs::read(&to).unwrap(), b"new"),
                "dir" => assert_eq!(fs::read(to.join("f")).unwrap(), b"new"),
                "symlink" => assert_eq!(fs::read_link(&to).unwrap(), Path::new("new")),
                _ => {}
            }
        }
    }
}
