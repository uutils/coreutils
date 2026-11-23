// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (path) eacces inacc rm-r4 unlinkat fstatat rootlink uerror

#![cfg(any(unix, windows, target_os = "wasi"))]

use clap::builder::{PossibleValue, ValueParser};
use clap::{Arg, ArgAction, Command};
use indicatif::{ProgressBar, ProgressStyle};
use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io::{self, IsTerminal, Write, stdin};
use std::ops::BitOr;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::MAIN_SEPARATOR;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, UResult, USimpleError, strip_errno};
use uucore::parser::gnu::{Event, Occurrence, OptionSpec, ParseError, Parser, Policy, Schema};
use uucore::parser::shortcut_value_parser::ShortcutValueParser;
use uucore::quoting_style::{QuotingStyle, locale_aware_escape_name};
use uucore::translate;
use uucore::{format_usage, os_str_as_bytes, prompt_yes, show_error};

mod platform;
#[cfg(all(unix, not(target_os = "redox")))]
use platform::{safe_remove_dir_recursive, safe_remove_empty_dir, safe_remove_file};

#[derive(Debug, thiserror::Error)]
enum RmError {
    #[error("{}", translate!("rm-error-missing-operand", "util_name" => *_0))]
    MissingOperand(&'static str),
    #[error("{}", translate!("rm-error-cannot-remove-no-such-file", "file" => QuotedPath(_0)))]
    CannotRemoveNoSuchFile(OsString),
    #[error("{}", translate!("rm-error-cannot-remove-permission-denied", "file" => QuotedPath(_0)))]
    CannotRemovePermissionDenied(OsString),
    #[error("{}", translate!("rm-error-cannot-remove-is-directory", "file" => QuotedPath(_0)))]
    CannotRemoveIsDirectory(OsString),
    #[error("{}", translate!("rm-error-dangerous-recursive-operation"))]
    DangerousRecursiveOperation,
    #[error("{}", translate!("rm-error-use-no-preserve-root"))]
    UseNoPreserveRoot,
    #[error("{}", translate!("rm-error-refusing-to-remove-directory", "path" => QuotedPath(_0)))]
    RefusingToRemoveDirectory(OsString),
    #[error("{}", translate!("rm-error-may-not-abbreviate-no-preserve-root"))]
    MayNotAbbreviateNoPreserveRoot,
}

impl UError for RmError {}

// Keep undecodable names unambiguous in prompts, errors and verbose output.
// Use octal shell escapes in the C locale, never raw terminal control bytes.
struct QuotedPath<'a>(&'a OsStr);

impl std::fmt::Display for QuotedPath<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.to_str().is_none() && uucore::parser::gnu::plain_diagnostics() {
            f.write_str(&uucore::quoting_style::locale_aware_shell_escape_always(
                self.0,
            ))
        } else {
            self.0.quote().fmt(f)
        }
    }
}

/// Write one verbose line to standard output, turning a write failure
/// (e.g. a full device or a closed pipe) into an error instead of
/// panicking like `println!` would.
fn write_verbose_line(message: &str) -> UResult<()> {
    writeln!(io::stdout().lock(), "{message}").map_err(|err| {
        USimpleError::new(
            1,
            translate!("rm-error-standard-output", "error" => strip_errno(&err)),
        )
    })?;
    Ok(())
}

/// Helper function to print verbose message for removed file
fn verbose_removed_file(path: &Path, options: &Options) -> UResult<()> {
    if options.verbose {
        write_verbose_line(&translate!(
            "rm-verbose-removed",
            "file" => QuotedPath(uucore::fs::normalize_path(path).as_os_str())
        ))?;
    }
    Ok(())
}

/// Helper function to print verbose message for removed directory
fn verbose_removed_directory(path: &Path, options: &Options) -> UResult<()> {
    if options.verbose {
        write_verbose_line(&translate!(
            "rm-verbose-removed-directory",
            "file" => QuotedPath(uucore::fs::normalize_path(path).as_os_str())
        ))?;
    }
    Ok(())
}

/// Set once a verbose write failure has happened. Like GNU, a broken standard
/// output neither interrupts the removal nor is reported more than once, but it
/// does make `rm` exit with a failure status.
static VERBOSE_WRITE_FAILED: AtomicBool = AtomicBool::new(false);

/// Helper function to report a verbose output write error, at most once
fn report_verbose_write_error(result: UResult<()>) {
    if let Err(e) = result
        && !VERBOSE_WRITE_FAILED.swap(true, Ordering::Relaxed)
    {
        show_error!("{e}");
    }
}

/// Helper function to show error with context and return error status
fn show_removal_error(error: io::Error, path: &Path) -> bool {
    let e = error.map_err_context(
        || translate!("rm-error-cannot-remove", "file" => QuotedPath(path.as_os_str())),
    );
    show_error!("{e}");
    true
}

/// Helper function for permission denied errors
fn show_permission_denied_error(path: &Path) -> bool {
    show_error!(
        "{}",
        translate!("rm-error-cannot-remove-permission-denied", "file" =>  QuotedPath(path.as_os_str()))
    );

    true
}

/// Removes an empty directory. On WASI, trailing separators are dropped first.
fn remove_dir_path(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "wasi")]
    let path = path.components().as_path();
    fs::remove_dir(path)
}

/// Helper function to remove a directory and handle results
fn remove_dir_with_feedback(path: &Path, options: &Options) -> bool {
    match remove_dir_path(path) {
        Ok(_) => {
            report_verbose_write_error(verbose_removed_directory(path, options));
            false
        }
        Err(e) => show_removal_error(e, path),
    }
}

/// Enum, determining when the `rm` will prompt the user about the file deletion
#[derive(Eq, PartialEq, Clone, Copy)]
pub enum InteractiveMode {
    /// Never prompt
    Never,
    /// Ask for confirmation a single time, covering the whole operation, when
    /// the request looks broad: a recursive removal, or more than three
    /// operands.
    Once,
    /// Prompt before every removal
    Always,
    /// Prompt only on write-protected files
    PromptProtected,
}

// We implement `From` instead of `TryFrom` because clap guarantees that we only receive valid values.
//
// The `PromptProtected` variant is not supposed to be created from a string.
impl From<&str> for InteractiveMode {
    fn from(s: &str) -> Self {
        match s {
            "never" => Self::Never,
            "once" => Self::Once,
            "always" => Self::Always,
            _ => unreachable!("should be prevented by clap"),
        }
    }
}

/// Options for the `rm` command
///
/// All options are public so that the options can be programmatically
/// constructed by other crates, such as Nushell. That means that this struct
/// is part of our public API. It should therefore not be changed without good
/// reason.
///
/// The fields are documented with the arguments that determine their value.
pub struct Options {
    /// `-f`, `--force`
    pub force: bool,
    /// Iterative mode, determines when the command will prompt.
    ///
    /// Set by the following arguments:
    /// - `-i`: [`InteractiveMode::Always`]
    /// - `-I`: [`InteractiveMode::Once`]
    /// - `--interactive`: sets one of the above or [`InteractiveMode::Never`]
    /// - `-f`: implicitly sets [`InteractiveMode::Never`]
    ///
    /// If no other option sets this mode, [`InteractiveMode::PromptProtected`]
    /// is used
    pub interactive: InteractiveMode,
    /// `--one-file-system`
    pub one_fs: bool,
    /// `--preserve-root`/`--no-preserve-root`
    pub preserve_root: bool,
    /// `--preserve-root=all`
    pub preserve_root_all: bool,
    /// `-r`, `--recursive`
    pub recursive: bool,
    /// `-d`, `--dir`
    pub dir: bool,
    /// `-v`, `--verbose`
    pub verbose: bool,
    /// `-g`, `--progress`
    pub progress: bool,
    /// `---presume-input-tty`
    /// Always use `None`; GNU flag for testing use only
    #[doc(hidden)]
    pub __presume_input_tty: Option<bool>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            force: false,
            interactive: InteractiveMode::PromptProtected,
            one_fs: false,
            preserve_root: true,
            preserve_root_all: false,
            recursive: false,
            dir: false,
            verbose: false,
            progress: false,
            __presume_input_tty: None,
        }
    }
}

const OPT_DIR: &str = "dir";
const OPT_INTERACTIVE: &str = "interactive";
const OPT_FORCE: &str = "force";
const OPT_NO_PRESERVE_ROOT: &str = "no-preserve-root";
const OPT_ONE_FILE_SYSTEM: &str = "one-file-system";
const OPT_PRESERVE_ROOT: &str = "preserve-root";
const OPT_PROMPT_ALWAYS: &str = "prompt-always";
const OPT_PROMPT_ONCE: &str = "prompt-once";
const OPT_RECURSIVE: &str = "recursive";
const OPT_VERBOSE: &str = "verbose";
const OPT_PROGRESS: &str = "progress";
const PRESUME_INPUT_TTY: &str = "-presume-input-tty";

const ARG_FILES: &str = "files";

// The schema owns spellings, arity, and lazy presentation metadata for both
// execution and the public Clap interface used by documentation and completions.
static OPTIONS: Schema = Schema::new(&[
    OptionSpec::flag(OPT_FORCE, &['f'], &[OPT_FORCE], "rm-help-force"),
    OptionSpec::flag(OPT_PROMPT_ALWAYS, &['i'], &[], "rm-help-prompt-always"),
    OptionSpec::flag(OPT_PROMPT_ONCE, &['I'], &[], "rm-help-prompt-once"),
    OptionSpec::optional(
        OPT_INTERACTIVE,
        &[],
        &[OPT_INTERACTIVE],
        "rm-help-interactive",
        "always",
        "WHEN",
    ),
    OptionSpec::flag(
        OPT_ONE_FILE_SYSTEM,
        &[],
        &[OPT_ONE_FILE_SYSTEM],
        "rm-help-one-file-system",
    ),
    OptionSpec::flag(
        OPT_NO_PRESERVE_ROOT,
        &[],
        &[OPT_NO_PRESERVE_ROOT],
        "rm-help-no-preserve-root",
    ),
    OptionSpec::optional(
        OPT_PRESERVE_ROOT,
        &[],
        &[OPT_PRESERVE_ROOT],
        "rm-help-preserve-root",
        "",
        "all",
    )
    .no_default_missing(),
    // The extra dash is part of the name. A two-dash alias would make
    // --pres ambiguous and allow --presu to change prompting.
    OptionSpec::flag(PRESUME_INPUT_TTY, &[], &[PRESUME_INPUT_TTY], "").hidden(),
    OptionSpec::flag(
        OPT_RECURSIVE,
        &['r', 'R'],
        &[OPT_RECURSIVE],
        "rm-help-recursive",
    )
    .visible_aliases(),
    OptionSpec::flag(OPT_DIR, &['d'], &[OPT_DIR], "rm-help-dir"),
    OptionSpec::flag(OPT_VERBOSE, &['v'], &[OPT_VERBOSE], "rm-help-verbose"),
    OptionSpec::flag(OPT_PROGRESS, &['g'], &[OPT_PROGRESS], "rm-help-progress"),
    OptionSpec::flag("help", &['h'], &["help"], "").help_literal("Print help"),
    OptionSpec::flag("version", &['V'], &["version"], "").help_literal("Print version"),
]);

const INTERACTIVE_VALUES: &[(InteractiveMode, &[&str])] = &[
    (InteractiveMode::Always, &["always", "yes"]),
    (InteractiveMode::Once, &["once"]),
    (InteractiveMode::Never, &["never", "no", "none"]),
];

impl Options {
    /// Apply one occurrence in command-line order, including within a cluster.
    fn apply(&mut self, occurrence: &Occurrence) -> UResult<()> {
        match occurrence.id {
            OPT_FORCE => {
                self.force = true;
                self.interactive = InteractiveMode::Never;
            }
            OPT_PROMPT_ALWAYS => {
                self.force = false;
                self.interactive = InteractiveMode::Always;
            }
            OPT_PROMPT_ONCE => {
                self.force = false;
                self.interactive = InteractiveMode::Once;
            }
            OPT_INTERACTIVE => {
                let value = occurrence.value.as_deref().unwrap_or(OsStr::new("always"));
                self.interactive = interactive_value(value).ok_or_else(|| {
                    if uucore::parser::gnu::plain_diagnostics() {
                        let groups: Vec<_> = INTERACTIVE_VALUES
                            .iter()
                            .rev()
                            .map(|(_, names)| names.to_vec())
                            .collect();
                        return uucore::parser::gnu::plain_choice_error(occurrence, &groups);
                    }
                    ParseError::invalid_value(occurrence, &["always", "once", "never"]).to_uerror(1)
                })?;
                // GNU's 'never' changes prompting without cancelling -f.
                if self.interactive != InteractiveMode::Never {
                    self.force = false;
                }
            }
            OPT_ONE_FILE_SYSTEM => self.one_fs = true,
            OPT_NO_PRESERVE_ROOT => {
                // This failsafe deliberately requires the complete spelling.
                // Check here so --help only ignores options that follow it.
                if occurrence.spelling.as_os_str() != OsStr::new("--no-preserve-root") {
                    return Err(RmError::MayNotAbbreviateNoPreserveRoot.into());
                }
                self.preserve_root = false;
            }
            OPT_PRESERVE_ROOT => {
                if occurrence
                    .value
                    .as_deref()
                    .is_some_and(|value| value != "all")
                {
                    if uucore::parser::gnu::plain_diagnostics() {
                        return Err(USimpleError::new(
                            1,
                            format!(
                                "unrecognized --preserve-root argument: {}",
                                occurrence.value.as_deref().unwrap_or_default().quote()
                            ),
                        ));
                    }
                    return Err(ParseError::invalid_value(occurrence, &["all"]).to_uerror(1));
                }
                self.preserve_root = true;
                // Once requested, device protection survives later root-only
                // changes, including --no-preserve-root.
                self.preserve_root_all |= occurrence.value.is_some();
            }
            OPT_RECURSIVE => self.recursive = true,
            OPT_DIR => self.dir = true,
            OPT_VERBOSE => self.verbose = true,
            OPT_PROGRESS => self.progress = true,
            PRESUME_INPUT_TTY => self.__presume_input_tty = Some(true),
            _ => {}
        }
        Ok(())
    }
}

/// Accept exact values and unambiguous prefixes, counting aliases of the same
/// behavior as one match. Raw non-UTF-8 values never become valid by replacement.
fn interactive_value(value: &OsStr) -> Option<InteractiveMode> {
    let value = value.to_str()?;
    let mut matches = INTERACTIVE_VALUES
        .iter()
        .filter(|(_, names)| names.iter().any(|name| name.starts_with(value)));
    let first = matches.next()?.0;
    matches.next().is_none().then_some(first)
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let policy = Policy::from_env();
    let mut args: Vec<_> = args.collect();
    let diagnostic_args = uucore::diagnostics::capture(&args);
    let mut options = Options::default();
    let mut operands = Vec::new();
    // Only option-looking arguments can trigger the dash-file hint. Move
    // ordinary filenames into the scanner, leaving the candidates in order.
    let input = args.iter_mut().skip(1).map(|arg| {
        if dash_file_candidate(arg) {
            arg.clone()
        } else {
            std::mem::take(arg)
        }
    });
    for event in Parser::new(input, &OPTIONS, policy) {
        let event = match event {
            Ok(event) => event,
            Err(error) => return Err(handle_parse_error(error, &args, diagnostic_args.as_deref())),
        };
        match event {
            Event::Operand { value, .. } => operands.push(value),
            Event::Option(occurrence) => match occurrence.id {
                "help" => {
                    uu_app().print_help()?;
                    return Ok(());
                }
                "version" => {
                    io::stdout().write_all(uu_app().render_version().as_bytes())?;
                    return Ok(());
                }
                _ => options.apply(&occurrence).map_err(|error| {
                    uucore::diagnostics::error_after_report(
                        diagnostic_args.as_deref(),
                        error,
                        |args, error| {
                            let index = occurrence
                                .value_position
                                .map_or(occurrence.position.argument, |value| value.argument);
                            uucore::diagnostics::Snapshot::with_program(args).render(
                                index,
                                &error.to_string(),
                                None,
                                None,
                            )
                        },
                    )
                })?,
            },
        }
    }
    let files: Vec<_> = operands.iter().map(OsString::as_os_str).collect();
    if files.is_empty() && !options.force {
        let command = if uucore::parser::gnu::plain_diagnostics() {
            uucore::util_name()
        } else {
            uucore::execution_phrase()
        };
        return Err(RmError::MissingOperand(command).into());
    }

    if options.interactive == InteractiveMode::Once && (options.recursive || files.len() > 3) {
        let msg: String = format!(
            "remove {} {}{}",
            files.len(),
            if files.len() > 1 {
                "arguments"
            } else {
                "argument"
            },
            if options.recursive {
                " recursively?"
            } else {
                "?"
            }
        );
        if !prompt_yes!("{msg}") {
            return Ok(());
        }
    }

    if remove(&files, &options) || VERBOSE_WRITE_FAILED.load(Ordering::Relaxed) {
        return Err(1.into());
    }

    Ok(())
}

fn dash_file_candidate(argument: &OsStr) -> bool {
    argument.len() >= 2 && argument.as_encoded_bytes()[0] == b'-'
}

/// Preserve the dash-file hint without parsing argv again or constructing help.
fn handle_parse_error(
    mut error: ParseError,
    args: &[OsString],
    diagnostic_args: Option<&[OsString]>,
) -> Box<dyn UError> {
    error.order_candidates(&[
        OPT_FORCE,
        OPT_INTERACTIVE,
        OPT_ONE_FILE_SYSTEM,
        OPT_NO_PRESERVE_ROOT,
        OPT_PRESERVE_ROOT,
        PRESUME_INPUT_TTY,
        OPT_RECURSIVE,
        OPT_DIR,
        OPT_VERBOSE,
        "help",
        "version",
    ]);
    let dash_file = args
        .iter()
        .skip(1)
        .find(|argument| dash_file_candidate(argument) && fs::symlink_metadata(argument).is_ok());
    if let Some(file) = dash_file {
        // This advice supplements the scanner error. Value-validation errors
        // are handled separately and must not acquire a dash-file suggestion.
        let path = locale_aware_escape_name(file, QuotingStyle::SHELL_ESCAPE);
        let quoted = locale_aware_escape_name(file, QuotingStyle::SHELL_ESCAPE_ALWAYS);
        if let Some(message) = error.plain_message() {
            let advice = translate!(
                "rm-hint-dash-file",
                "util_name" => uucore::util_name(),
                "path" => path.to_string_lossy(),
                "file" => quoted.to_string_lossy()
            );
            return USimpleError::new(1, format!("{message}\n{advice}"));
        }
        let error = error.to_uerror_with_args(1, diagnostic_args);
        let message = error.to_string();
        if !message.is_empty() {
            show_error!("{message}");
        }
        let _ = writeln!(
            io::stderr(),
            "{}",
            translate!(
                "rm-hint-dash-file",
                "util_name" => uucore::execution_phrase(),
                "path" => path.to_string_lossy(),
                "file" => quoted.to_string_lossy()
            )
        );
        return 1.into();
    }
    error.to_uerror_with_args(1, diagnostic_args)
}

pub fn uu_app() -> Command {
    let mut command = Command::new("rm")
        .version(uucore::crate_version!())
        .about(translate!("rm-about"))
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .override_usage(format_usage(&translate!("rm-usage")))
        .after_help(translate!("rm-after-help"))
        .infer_long_args(true)
        .args_override_self(true)
        .disable_help_flag(true)
        .disable_version_flag(true);
    for option in OPTIONS.specs {
        // Clap forbids a leading dash in a long name. This hidden test
        // switch is runtime-only and must not acquire a two-dash alias.
        if option.id == PRESUME_INPUT_TTY {
            continue;
        }
        let argument = option.arg();
        let argument = match option.id {
            "help" => argument.action(ArgAction::Help),
            "version" => argument.action(ArgAction::Version),
            OPT_PROMPT_ALWAYS => argument.overrides_with_all([OPT_PROMPT_ONCE, OPT_INTERACTIVE]),
            OPT_PROMPT_ONCE => argument.overrides_with_all([OPT_PROMPT_ALWAYS, OPT_INTERACTIVE]),
            OPT_INTERACTIVE => argument
                .value_parser(ShortcutValueParser::new(INTERACTIVE_VALUES.iter().map(
                    |(_, names)| {
                        PossibleValue::new(names[0]).aliases(names.iter().skip(1).copied())
                    },
                )))
                .overrides_with_all([OPT_PROMPT_ALWAYS, OPT_PROMPT_ONCE]),
            OPT_NO_PRESERVE_ROOT => argument.overrides_with(OPT_PRESERVE_ROOT),
            OPT_PRESERVE_ROOT => argument.value_parser(["all"]),
            _ => argument,
        };
        command = command.arg(argument);
    }
    command.arg(
        Arg::new(ARG_FILES)
            .action(ArgAction::Append)
            .value_parser(ValueParser::os_string())
            .num_args(1..)
            .value_hint(clap::ValueHint::AnyPath),
    )
}

/// Creates a progress bar for rm operations if conditions are met.
/// Returns Some(ProgressBar) if `total_files` > 0, None otherwise.
fn create_progress_bar(files: &[&OsStr], recursive: bool) -> Option<ProgressBar> {
    let total_files = count_files(files, recursive);
    if total_files == 0 {
        return None;
    }

    Some(
        ProgressBar::new(total_files)
            .with_style(
                ProgressStyle::with_template(
                    "{msg}: [{elapsed_precise}] {wide_bar} {pos:>7}/{len:7} files",
                )
                .unwrap(),
            )
            .with_message(translate!("rm-progress-removing")),
    )
}

/// Count the total number of files and directories to be deleted.
/// This function recursively counts all files and directories that will be processed.
/// Files are not deduplicated when appearing in multiple sources. If `recursive` is set to `false`, the
/// directories in `paths` will be ignored.
fn count_files(paths: &[&OsStr], recursive: bool) -> u64 {
    let mut total = 0;
    for p in paths {
        let path = Path::new(p);
        if let Ok(md) = fs::symlink_metadata(path) {
            if md.is_dir() && !is_symlink_dir(&md) {
                if recursive {
                    total += count_files_in_directory(path);
                }
            } else {
                total += 1;
            }
        }
        // If we can't access the file, skip it for counting
        // This matches the behavior where -f suppresses errors for missing files
    }
    total
}

/// A helper for `count_files` specialized for directories.
fn count_files_in_directory(p: &Path) -> u64 {
    let entries_count = fs::read_dir(p).map_or(0, |entries| {
        entries
            .flatten()
            .map(|entry| match entry.file_type() {
                Ok(ft) if ft.is_dir() && !ft.is_symlink() => {
                    count_files_in_directory(&entry.path())
                }
                Ok(_) => 1,
                Err(_) => 0,
            })
            .sum()
    });

    1 + entries_count
}

/// Remove (or unlink) the given files
///
/// Returns true if it has encountered an error.
///
/// Behavior is determined by the `options` parameter, see [`Options`] for
/// details.
pub fn remove(files: &[&OsStr], options: &Options) -> bool {
    let mut had_err = false;

    // Check if any files actually exist before creating progress bar
    let mut progress_bar: Option<ProgressBar> = None;
    let mut any_files_processed = false;

    for filename in files {
        let file = Path::new(filename);

        // Must run before the root check: on WASI, ".." can fail to stat.
        if path_is_current_or_parent_directory(file) {
            show_error!(
                "{}",
                RmError::RefusingToRemoveDirectory(
                    clean_trailing_slashes(file).as_os_str().to_os_string()
                )
            );
            had_err = true;
            continue;
        }

        // Check if the path (potentially with trailing slash) resolves to root
        // This needs to happen before symlink_metadata to catch cases like "rootlink/"
        // where rootlink is a symlink to root.
        if uucore::fs::path_ends_with_terminator(file)
            && options.recursive
            && options.preserve_root
            && is_root_path(file)
        {
            show_preserve_root_error(file);
            had_err = true;
            continue;
        }

        had_err = match file.symlink_metadata() {
            Ok(metadata) => {
                // Create progress bar on first successful file metadata read
                if options.progress && progress_bar.is_none() {
                    progress_bar = create_progress_bar(files, options.recursive);
                }

                any_files_processed = true;
                if metadata.is_dir() {
                    handle_dir(file, options, progress_bar.as_ref())
                } else if is_symlink_dir(&metadata) {
                    remove_dir(file, options, progress_bar.as_ref())
                } else {
                    remove_file(file, options, progress_bar.as_ref())
                }
            }

            Err(_e) => {
                // TODO: actually print out the specific error
                // TODO: When the error is not about missing files
                // (e.g., permission), even rm -f should fail with
                // outputting the error, but there's no easy way.
                if options.force {
                    false
                } else {
                    show_error!(
                        "{}",
                        RmError::CannotRemoveNoSuchFile(filename.to_os_string())
                    );
                    true
                }
            }
        }
        .bitor(had_err);
    }

    // Only finish progress bar if it was created and files were processed
    if let Some(pb) = progress_bar
        && any_files_processed
    {
        pb.finish();
    }

    had_err
}

/// Whether the given directory is empty.
///
/// `path` must be a directory. If there is an error reading the
/// contents of the directory, this returns `false`.
fn is_dir_empty(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut iter| iter.next().is_none())
}

#[cfg(unix)]
fn is_readable_metadata(metadata: &Metadata) -> bool {
    let mode = metadata.permissions().mode();
    (mode & 0o400) > 0
}

/// Whether the given file or directory is readable.
#[cfg(all(any(not(unix), target_os = "redox"), not(target_os = "wasi")))]
fn is_readable(_path: &Path) -> bool {
    true
}

/// Checks directory readability on WASI, which has no `PermissionsExt`.
#[cfg(target_os = "wasi")]
fn is_readable(path: &Path) -> bool {
    fs::read_dir(path).is_ok()
}

#[cfg(unix)]
fn is_writable_metadata(metadata: &Metadata) -> bool {
    let mode = metadata.permissions().mode();
    (mode & 0o200) > 0
}

#[cfg(not(unix))]
fn is_writable_metadata(_metadata: &Metadata) -> bool {
    true
}

/// Recursively remove the directory tree rooted at the given path.
///
/// If `path` is a file or a symbolic link, just remove it. If it is a
/// directory, remove all of its entries recursively and then remove the
/// directory itself. In case of an error, print the error message to
/// `stderr` and return `true`. If there were no errors, return `false`.
fn remove_dir_recursive(
    path: &Path,
    options: &Options,
    progress_bar: Option<&ProgressBar>,
) -> bool {
    // Base case 1: this is a file or a symbolic link.
    //
    // The symbolic link case is important because it could be a link to
    // a directory and we don't want to recurse. In particular, this
    // avoids an infinite recursion in the case of a link to the current
    // directory, like `ln -s . link`.
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) => return show_removal_error(e, path),
    };
    if is_symlink_dir(&metadata) {
        return remove_dir(path, options, progress_bar);
    }
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return remove_file(path, options, progress_bar);
    }

    // Base case 2: this is a non-empty directory, but the user
    // doesn't want to descend into it.
    if options.interactive == InteractiveMode::Always
        && !is_dir_empty(path)
        && !prompt_descend(path)
    {
        return false;
    }

    // Use secure traversal on Unix (except Redox) for all recursive directory removals
    #[cfg(all(unix, not(target_os = "redox")))]
    {
        safe_remove_dir_recursive(path, options, progress_bar)
    }

    // Fallback for non-Unix, Redox, or use fs::remove_dir_all for very long paths
    #[cfg(any(not(unix), target_os = "redox"))]
    {
        if path.to_str().is_some_and(|s| s.len() > 1000) {
            match fs::remove_dir_all(path) {
                Ok(_) => return false,
                Err(e) => {
                    let e = e.map_err_context(
                        || translate!("rm-error-cannot-remove", "file" => QuotedPath(path.as_os_str())),
                    );
                    show_error!("{e}");
                    return true;
                }
            }
        }

        // Recursive case: this is a directory.
        let mut error = false;
        match fs::read_dir(path) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                // This is not considered an error.
            }
            Err(_) => error = true,
            Ok(iter) => {
                for entry in iter {
                    match entry {
                        Err(_) => error = true,
                        Ok(entry) => {
                            let child_error =
                                remove_dir_recursive(&entry.path(), options, progress_bar);
                            error = error || child_error;
                        }
                    }
                }
            }
        }

        // Ask the user whether to remove the current directory.
        if options.interactive == InteractiveMode::Always && !prompt_dir(path, options) {
            return false;
        }

        // Try removing the directory itself.
        match remove_dir_path(path) {
            Err(_) if !error && !is_readable(path) => {
                // For compatibility with GNU test case
                // `tests/rm/unread2.sh`, show "Permission denied" in this
                // case instead of "Directory not empty".
                show_permission_denied_error(path);
                error = true;
            }
            Err(e) if !error => {
                let e = e.map_err_context(
                    || translate!("rm-error-cannot-remove", "file" => QuotedPath(path.as_os_str())),
                );
                show_error!("{e}");
                error = true;
            }
            Err(_) => {
                // If there has already been at least one error when
                // trying to remove the children, then there is no need to
                // show another error message as we return from each level
                // of the recursion.
            }
            Ok(_) => report_verbose_write_error(verbose_removed_directory(path, options)),
        }

        error
    }
}

/// Check if a path is the root directory.
/// Returns true if the path is root, false otherwise.
fn is_root_path(path: &Path) -> bool {
    // Check simple case: literal "/" path. Costs no syscall.
    if path.has_root() && path.parent().is_none() {
        return true;
    }

    // Otherwise settle by (st_dev, st_ino): a bind mount of "/" is a directory
    // whose path never resolves to "/", so a name check misses it (symlinks too).
    if uucore::fs::path_is_root_dir(path, true) {
        return true;
    }

    // Platforms without (st_dev, st_ino) keep the name-based test.
    #[cfg(not(unix))]
    if let Ok(canonical) = path.canonicalize() {
        return canonical.has_root() && canonical.parent().is_none();
    }

    false
}

/// Show error message for attempting to remove root.
fn show_preserve_root_error(path: &Path) {
    let path_looks_like_root = path.has_root() && path.parent().is_none();

    if path_looks_like_root {
        // Path is literally "/"
        show_error!("{}", RmError::DangerousRecursiveOperation);
    } else {
        // Path resolves to root but isn't literally "/" (e.g., symlink to /)
        show_error!(
            "{}",
            translate!("rm-error-dangerous-recursive-operation-same-as-root",
            "path" => QuotedPath(path.as_os_str()))
        );
    }
    show_error!("{}", RmError::UseNoPreserveRoot);
}

fn handle_dir(path: &Path, options: &Options, progress_bar: Option<&ProgressBar>) -> bool {
    let mut had_err = false;

    let path = clean_trailing_slashes(path);

    let is_root = is_root_path(path);
    if options.recursive && (!is_root || !options.preserve_root) {
        had_err = remove_dir_recursive(path, options, progress_bar);
    } else if options.dir && (!is_root || !options.preserve_root) {
        had_err = remove_dir(path, options, progress_bar).bitor(had_err);
    } else if options.recursive {
        show_preserve_root_error(path);
        had_err = true;
    } else {
        show_error!(
            "{}",
            RmError::CannotRemoveIsDirectory(path.as_os_str().to_os_string())
        );
        had_err = true;
    }

    had_err
}

/// Remove the given directory, asking the user for permission if necessary.
///
/// Returns true if it has encountered an error.
fn remove_dir(path: &Path, options: &Options, progress_bar: Option<&ProgressBar>) -> bool {
    // Ask the user for permission.
    if !prompt_dir(path, options) {
        return false;
    }

    // Called to remove a symlink_dir (windows) without "-r"/"-R" or "-d".
    if !options.dir && !options.recursive {
        show_error!(
            "{}",
            RmError::CannotRemoveIsDirectory(path.as_os_str().to_os_string())
        );
        return true;
    }

    // Use safe traversal on Unix (except Redox) for empty directory removal
    #[cfg(all(unix, not(target_os = "redox")))]
    {
        if let Some(result) = safe_remove_empty_dir(path, options, progress_bar) {
            return result;
        }
    }

    // Update progress bar for directory removal
    if let Some(pb) = progress_bar {
        pb.inc(1);
    }

    // Fallback method for non-Linux or when safe traversal is unavailable
    remove_dir_with_feedback(path, options)
}

fn remove_file(path: &Path, options: &Options, progress_bar: Option<&ProgressBar>) -> bool {
    if prompt_file(path, options) {
        // Update progress bar before removing the file
        if let Some(pb) = progress_bar {
            pb.inc(1);
        }

        // Use safe traversal on Unix (except Redox) for individual file removal
        #[cfg(all(unix, not(target_os = "redox")))]
        {
            if let Some(result) = safe_remove_file(path, options, progress_bar) {
                return result;
            }
        }

        // Fallback method for non-Unix, Redox, or when safe traversal is unavailable
        match fs::remove_file(path) {
            Ok(_) => {
                report_verbose_write_error(verbose_removed_file(path, options));
            }
            Err(e) => {
                if e.kind() == io::ErrorKind::PermissionDenied {
                    // GNU compatibility (rm/fail-eacces.sh)
                    show_error!(
                        "{}",
                        RmError::CannotRemovePermissionDenied(path.as_os_str().to_os_string())
                    );
                } else {
                    return show_removal_error(e, path);
                }
                return true;
            }
        }
    }

    false
}

fn prompt_dir(path: &Path, options: &Options) -> bool {
    // If interactive is Never we never want to send prompts
    if options.interactive == InteractiveMode::Never {
        return true;
    }

    // We can't use metadata.permissions.readonly for directories because it only works on files
    // So we have to handle whether a directory is writable manually
    if let Ok(metadata) = fs::metadata(path) {
        handle_writable_directory(path, options, &metadata)
    } else {
        true
    }
}

fn prompt_file(path: &Path, options: &Options) -> bool {
    // If interactive is Never we never want to send prompts
    if options.interactive == InteractiveMode::Never {
        return true;
    }

    let Ok(metadata) = fs::symlink_metadata(path) else {
        return true;
    };

    if metadata.is_symlink() {
        return options.interactive != InteractiveMode::Always
            || prompt_yes!("remove symbolic link {}?", QuotedPath(path.as_os_str()));
    }

    if options.interactive == InteractiveMode::Always && is_writable_metadata(&metadata) {
        return prompt_writable_file(path, metadata.is_file(), metadata.len() == 0);
    }

    prompt_file_permission_readonly(path, options, &metadata)
}

fn prompt_writable_file(path: &Path, regular: bool, empty: bool) -> bool {
    if empty {
        prompt_yes!(
            "remove regular empty file {}?",
            QuotedPath(path.as_os_str())
        )
    } else if regular {
        prompt_yes!("remove regular file {}?", QuotedPath(path.as_os_str()))
    } else {
        prompt_yes!("remove file {}?", QuotedPath(path.as_os_str()))
    }
}

fn prompt_file_permission_readonly(path: &Path, options: &Options, metadata: &Metadata) -> bool {
    let stdin_ok = options.__presume_input_tty.unwrap_or(false) || stdin().is_terminal();
    match (stdin_ok, options.interactive) {
        (false, InteractiveMode::PromptProtected) => true,
        _ if is_writable_metadata(metadata) => true,
        _ if metadata.len() == 0 => prompt_yes!(
            "remove write-protected regular empty file {}?",
            QuotedPath(path.as_os_str())
        ),
        _ => prompt_yes!(
            "remove write-protected regular file {}?",
            QuotedPath(path.as_os_str())
        ),
    }
}

/// Checks if the path is referring to current or parent directory.
///
/// Strips trailing separators, then checks if the last component is "." or "..".
///
/// Examples:
/// - ".", "./" -> true
/// - "..", "../" -> true
/// - "foo/.", "foo/.." -> true
/// - "foo/bar" -> false
fn path_is_current_or_parent_directory(path: &Path) -> bool {
    let Ok(bytes) = os_str_as_bytes(path.as_os_str()) else {
        return false;
    };

    // Strip all trailing separators
    let trimmed = match bytes.iter().rposition(|&b| !is_separator(b)) {
        Some(i) => &bytes[..=i],
        None => return false, // all separators or empty
    };

    // Extract the last component (after the last separator)
    let last = match trimmed.iter().rposition(|&b| is_separator(b)) {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    };

    last == b"." || last == b".."
}

fn is_separator(b: u8) -> bool {
    b == MAIN_SEPARATOR as u8 || cfg!(windows) && b == b'/'
}

#[cfg(test)]
mod path_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_path_is_current_or_parent_directory() {
        // Current directory
        assert!(path_is_current_or_parent_directory(Path::new(".")));
        assert!(path_is_current_or_parent_directory(Path::new("./")));
        assert!(path_is_current_or_parent_directory(Path::new(".//")));

        // Parent directory
        assert!(path_is_current_or_parent_directory(Path::new("..")));
        assert!(path_is_current_or_parent_directory(Path::new("../")));
        assert!(path_is_current_or_parent_directory(Path::new("..//")));

        // Nested paths ending in dot/dotdot
        assert!(path_is_current_or_parent_directory(Path::new("d/.")));
        assert!(path_is_current_or_parent_directory(Path::new("d/./")));
        assert!(path_is_current_or_parent_directory(Path::new("d/..")));
        assert!(path_is_current_or_parent_directory(Path::new("d/../")));
        assert!(path_is_current_or_parent_directory(Path::new("a/b/.")));
        assert!(path_is_current_or_parent_directory(Path::new("a/b/..")));

        // Not current/parent directory
        assert!(!path_is_current_or_parent_directory(Path::new("file")));
        assert!(!path_is_current_or_parent_directory(Path::new(".hidden")));
        assert!(!path_is_current_or_parent_directory(Path::new("..hidden")));
        assert!(!path_is_current_or_parent_directory(Path::new("dir/file")));
        assert!(!path_is_current_or_parent_directory(Path::new("...")));
    }
}

// For directories finding if they are writable or not is a hassle. In Unix we can use the built-in rust crate to check mode bits. But other os don't have something similar afaik
// Most cases are covered by keep eye out for edge cases
#[cfg(unix)]
fn handle_writable_directory(path: &Path, options: &Options, metadata: &Metadata) -> bool {
    let stdin_ok = options.__presume_input_tty.unwrap_or(false) || stdin().is_terminal();
    match (
        stdin_ok,
        is_readable_metadata(metadata),
        is_writable_metadata(metadata),
        options.interactive,
    ) {
        #[expect(clippy::match_same_arms)] // needs comment
        (false, _, _, InteractiveMode::PromptProtected) => true,
        (false, false, false, InteractiveMode::Never) => true, // Don't prompt when interactive is never
        (_, false, false, _) => prompt_yes!(
            "attempt removal of inaccessible directory {}?",
            QuotedPath(path.as_os_str())
        ),
        (_, false, true, InteractiveMode::Always) => prompt_yes!(
            "attempt removal of inaccessible directory {}?",
            QuotedPath(path.as_os_str())
        ),
        (_, true, false, _) => prompt_yes!(
            "remove write-protected directory {}?",
            QuotedPath(path.as_os_str())
        ),
        (_, _, _, InteractiveMode::Always) => {
            prompt_yes!("remove directory {}?", QuotedPath(path.as_os_str()))
        }
        (_, _, _, _) => true,
    }
}

// For Windows, metadata.permissions().readonly() checks FILE_ATTRIBUTE_READONLY
#[cfg(windows)]
fn handle_writable_directory(path: &Path, options: &Options, metadata: &Metadata) -> bool {
    let not_user_writable = metadata.permissions().readonly();
    let stdin_ok = options.__presume_input_tty.unwrap_or(false) || stdin().is_terminal();
    match (stdin_ok, not_user_writable, options.interactive) {
        (false, _, InteractiveMode::PromptProtected) => true,
        (_, true, _) => prompt_yes!(
            "remove write-protected directory {}?",
            QuotedPath(path.as_os_str())
        ),
        (_, _, InteractiveMode::Always) => {
            prompt_yes!("remove directory {}?", QuotedPath(path.as_os_str()))
        }
        (_, _, _) => true,
    }
}

// WASI has no `PermissionsExt`: use a `read_dir` probe, no write-protected prompt.
#[cfg(target_os = "wasi")]
fn handle_writable_directory(path: &Path, options: &Options, _metadata: &Metadata) -> bool {
    let stdin_ok = options.__presume_input_tty.unwrap_or(false) || stdin().is_terminal();

    let is_accessible = is_readable(path);

    match (stdin_ok, is_accessible, options.interactive) {
        (false, _, InteractiveMode::PromptProtected) | (false, false, InteractiveMode::Never) => {
            true
        }
        (_, false, _) => prompt_yes!(
            "attempt removal of inaccessible directory {}?",
            QuotedPath(path.as_os_str())
        ),
        (_, _, InteractiveMode::Always) => {
            prompt_yes!("remove directory {}?", QuotedPath(path.as_os_str()))
        }
        (_, _, _) => true,
    }
}

// I have this here for completeness but it will always return "remove directory {}" because metadata.permissions().readonly() only works for file not directories
#[cfg(not(any(windows, unix, target_os = "wasi")))]
fn handle_writable_directory(path: &Path, options: &Options, _metadata: &Metadata) -> bool {
    if options.interactive == InteractiveMode::Always {
        prompt_yes!("remove directory {}?", QuotedPath(path.as_os_str()))
    } else {
        true
    }
}

/// Removes trailing slashes, for example 'd/../////' yield 'd/../' required to fix rm-r4 GNU test
fn clean_trailing_slashes(path: &Path) -> &Path {
    let path_str = os_str_as_bytes(path.as_os_str());
    let dir_separator = MAIN_SEPARATOR as u8;

    if let Ok(path_bytes) = path_str {
        let mut idx = if path_bytes.len() > 1 {
            path_bytes.len() - 1
        } else {
            return path;
        };
        // Checks if element at the end is a '/'
        if path_bytes[idx] == dir_separator {
            for i in (1..path_bytes.len()).rev() {
                // Will break at the start of the continuous sequence of '/', eg: "abc//////" , will break at
                // "abc/", this will clean ////// to the root '/', so we have to be careful to not
                // delete the root.
                if path_bytes[i - 1] != dir_separator {
                    idx = i;
                    break;
                }
            }
            #[cfg(unix)]
            return Path::new(OsStr::from_bytes(&path_bytes[0..=idx]));

            #[cfg(not(unix))]
            // Unwrapping is fine here as os_str_as_bytes() would return an error on non unix
            // systems with non utf-8 characters and thus bypass the if let Ok branch
            return Path::new(std::str::from_utf8(&path_bytes[0..=idx]).unwrap());
        }
    }
    path
}

fn prompt_descend(path: &Path) -> bool {
    prompt_yes!("descend into directory {}?", QuotedPath(path.as_os_str()))
}

#[cfg(not(windows))]
fn is_symlink_dir(_metadata: &Metadata) -> bool {
    false
}

#[cfg(windows)]
fn is_symlink_dir(metadata: &Metadata) -> bool {
    use std::os::windows::fs::FileTypeExt;

    metadata.file_type().is_symlink_dir()
}

#[cfg(test)]
mod tests {
    use super::{InteractiveMode, OPTIONS, Options};
    use uucore::parser::gnu::{Event, Parser, Policy};

    fn parse_options(args: &[&str]) -> Options {
        let mut options = Options::default();
        for event in Parser::new(
            args.iter().map(std::ffi::OsString::from),
            &OPTIONS,
            Policy::gnu(),
        ) {
            if let Event::Option(occurrence) = event.unwrap() {
                options.apply(&occurrence).unwrap();
            }
        }
        options
    }

    #[test]
    fn preserve_root_prefix_reenables_protection_without_changing_tty() {
        for prefix in ["--pres", "--prese", "--preserve", "--preserve-roo"] {
            let options = parse_options(&["--no-preserve-root", prefix]);
            assert!(options.preserve_root);
            assert!(!options.preserve_root_all);
            assert_eq!(options.__presume_input_tty, None);

            let all = format!("{prefix}=all");
            let options = parse_options(&["--no-preserve-root", &all]);
            assert!(options.preserve_root && options.preserve_root_all);
            assert_eq!(options.__presume_input_tty, None);
        }
        let options = parse_options(&["---presume-input-tty", "--pres"]);
        assert_eq!(options.__presume_input_tty, Some(true));
    }

    #[test]
    fn preserve_root_order() {
        let options = parse_options(&["--no-preserve-root", "--preserve-root"]);
        assert!(options.preserve_root);
        assert!(!options.preserve_root_all);
        let options = parse_options(&["--preserve-root", "--no-preserve-root"]);
        assert!(!options.preserve_root);
        let options = parse_options(&["--preserve-root=all"]);
        assert!(options.preserve_root);
        assert!(options.preserve_root_all);
        let options = parse_options(&[
            "--preserve-root=all",
            "--no-preserve-root",
            "--preserve-root",
        ]);
        assert!(options.preserve_root);
        assert!(options.preserve_root_all);
        let options = parse_options(&["--preserve-root=all", "--no-preserve-root"]);
        assert!(!options.preserve_root);
        assert!(options.preserve_root_all);
    }

    #[test]
    fn typed_interaction_order() {
        for (arguments, force, interactive) in [
            (vec!["-fi"], false, InteractiveMode::Always),
            (vec!["-if"], true, InteractiveMode::Never),
            (vec!["-fI"], false, InteractiveMode::Once),
            (vec!["-If"], true, InteractiveMode::Never),
            (
                vec!["-f", "--interactive=never"],
                true,
                InteractiveMode::Never,
            ),
            (vec!["--interactive=never"], false, InteractiveMode::Never),
        ] {
            let options = parse_options(&arguments);
            assert_eq!(options.force, force, "{arguments:?}");
            assert!(options.interactive == interactive, "{arguments:?}");
        }
    }

    #[test]
    // Testing whether path the `/////` collapses to `/`
    fn test_collapsible_slash_path() {
        use std::path::Path;

        use crate::clean_trailing_slashes;
        let path = Path::new("/////");

        assert_eq!(Path::new("/"), clean_trailing_slashes(path));
    }
}
