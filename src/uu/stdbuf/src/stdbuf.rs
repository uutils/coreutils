// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) tempdir dyld dylib optgrps libstdbuf

use clap::{Arg, ArgAction, ArgMatches, Command};
use std::env::consts::DLL_EXTENSION;
use std::ffi::OsString;
#[cfg(all(unix, not(feature = "feat_external_libstdbuf")))]
use std::fs::Permissions;
#[cfg(all(unix, not(feature = "feat_external_libstdbuf")))]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process;
#[cfg(not(feature = "feat_external_libstdbuf"))]
use tempfile::TempDir;
use uucore::diagnostics::OptionValue;
use uucore::display::Quotable;
use uucore::error::{UResult, USimpleError, UUsageError, strip_errno};
use uucore::format_usage;
use uucore::parser::parse_size::{ParseSizeError, parse_size_u64};
use uucore::translate;

mod options {
    pub const INPUT: &str = "input";
    pub const INPUT_SHORT: char = 'i';
    pub const OUTPUT: &str = "output";
    pub const OUTPUT_SHORT: char = 'o';
    pub const ERROR: &str = "error";
    pub const ERROR_SHORT: char = 'e';
    pub const COMMAND: &str = "command";
}

const PRELOAD_ENV: &str = if cfg!(target_vendor = "apple") {
    "DYLD_LIBRARY_PATH"
} else {
    "LD_PRELOAD"
};

// `DLL_EXTENSION` cannot be used since only literals can be passed to `concat!()`.
#[cfg(all(
    not(feature = "feat_external_libstdbuf"),
    unix,
    not(target_vendor = "apple"),
    not(target_os = "cygwin")
))]
const STDBUF_INJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libstdbuf.so"));

#[cfg(all(not(feature = "feat_external_libstdbuf"), target_vendor = "apple"))]
const STDBUF_INJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libstdbuf.dylib"));

#[cfg(all(
    not(feature = "feat_external_libstdbuf"),
    any(target_os = "cygwin", windows)
))]
const STDBUF_INJECT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libstdbuf.dll"));

enum BufferType {
    Default,
    Line,
    Size(usize),
}

struct ProgramOptions {
    stdin: BufferType,
    stdout: BufferType,
    stderr: BufferType,
}

impl TryFrom<&ArgMatches> for ProgramOptions {
    type Error = ProgramOptionsError;

    fn try_from(matches: &ArgMatches) -> Result<Self, Self::Error> {
        // GNU accepts -i, -o and -e more than once: every value is
        // validated and the last one for each stream wins.
        let mut options = Self {
            stdin: BufferType::Default,
            stdout: BufferType::Default,
            stderr: BufferType::Default,
        };
        for (name, short) in [
            (options::INPUT, options::INPUT_SHORT),
            (options::OUTPUT, options::OUTPUT_SHORT),
            (options::ERROR, options::ERROR_SHORT),
        ] {
            for value in matches.get_many::<String>(name).unwrap_or_default() {
                let buffer_type = check_option(name, short, value)?;
                match name {
                    options::INPUT => options.stdin = buffer_type,
                    options::OUTPUT => options.stdout = buffer_type,
                    options::ERROR => options.stderr = buffer_type,
                    _ => unreachable!(),
                }
            }
        }
        Ok(options)
    }
}

/// A buffering mode that did not parse as a size, and where it came from.
///
/// The message is built where it always was; the rest is what a caret needs:
/// the mode as typed with the option it was given to, and what the size parser
/// made of it.
#[derive(Debug)]
struct ModeError {
    option: OptionValue,
    error: ParseSizeError,
}

#[derive(Debug, thiserror::Error)]
enum ProgramOptionsError {
    #[error("{}", translate!("stdbuf-error-line-buffering-stdin-meaningless"))]
    LineBufferingStdinMeaningless,
    #[error("{}", translate!("stdbuf-error-invalid-mode", "error" => _0.error.to_string()))]
    InvalidMode(Box<ModeError>),
    #[error("{}", translate!("stdbuf-error-value-too-large", "value" => _0))]
    ValueTooLarge(String),
}

fn check_option(
    name: &'static str,
    short: char,
    value: &str,
) -> Result<BufferType, ProgramOptionsError> {
    match value {
        "L" => {
            if name == options::INPUT {
                Err(ProgramOptionsError::LineBufferingStdinMeaningless)
            } else {
                Ok(BufferType::Line)
            }
        }
        x => parse_size_u64(x).map_or_else(
            |error| {
                Err(ProgramOptionsError::InvalidMode(Box::new(ModeError {
                    option: OptionValue::new(x, short, name),
                    error,
                })))
            },
            |m| {
                Ok(BufferType::Size(m.try_into().map_err(|_| {
                    ProgramOptionsError::ValueTooLarge(x.to_string())
                })?))
            },
        ),
    }
}

fn set_command_env(command: &mut process::Command, buffer_name: &str, buffer_type: &BufferType) {
    match buffer_type {
        BufferType::Size(m) => {
            command.env(buffer_name, m.to_string());
        }
        BufferType::Line => {
            command.env(buffer_name, "L");
        }
        BufferType::Default => {}
    }
}

/// Whether nobody but root and the effective user can rename or replace `dir`
/// or one of its ancestors.
#[cfg(all(
    unix,
    not(target_os = "android"),
    not(feature = "feat_external_libstdbuf")
))]
fn is_out_of_reach_of_others(dir: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    // TODO(feature(unix_process_user_group_ids)): use `std::os::unix::process::effective_uid` once stabilized
    // https://github.com/rust-lang/rust/issues/166252
    let euid = rustix::process::geteuid().as_raw();
    dir.ancestors().all(|path| {
        path.metadata().is_ok_and(|m| {
            let writable_by_owner_only = m.mode() & 0o022 == 0;
            let sticky = m.mode() & 0o1000 != 0;
            (m.uid() == euid || m.uid() == 0) && (writable_by_owner_only || sticky)
        })
    })
}

/// Whoever can replace the extracted directory chooses the library the command
/// preloads, so use `$TMPDIR` or `/tmp` only when other users cannot.
#[cfg(not(feature = "feat_external_libstdbuf"))]
fn create_preload_dir() -> std::io::Result<TempDir> {
    // Android has no /tmp, and every writable directory there sits below the
    // system-owned /data, so the check above would always fail.
    #[cfg(target_os = "android")]
    {
        let mut builder = tempfile::Builder::new();
        builder.permissions(Permissions::from_mode(0o700));
        builder.tempdir_in(std::env::temp_dir().canonicalize()?)
    }
    #[cfg(all(unix, not(target_os = "android")))]
    {
        let mut builder = tempfile::Builder::new();
        builder.permissions(Permissions::from_mode(0o700));
        for base in [std::env::temp_dir(), PathBuf::from("/tmp")] {
            let Ok(base) = base.canonicalize() else {
                continue;
            };
            let Ok(dir) = builder.tempdir_in(base) else {
                continue;
            };
            if is_out_of_reach_of_others(dir.path()) {
                return Ok(dir);
            }
        }
        // Falling back to an unchecked $TMPDIR here would let whoever fills
        // /tmp bring the old behavior back.
        Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            translate!("stdbuf-error-no-private-temp-dir"),
        ))
    }
    #[cfg(not(unix))]
    tempfile::Builder::new().tempdir()
}

#[cfg(not(feature = "feat_external_libstdbuf"))]
fn get_preload_path(tmp_dir: &TempDir) -> UResult<PathBuf> {
    use std::fs::OpenOptions;
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let inject_path = tmp_dir
        .path()
        .join("libstdbuf")
        .with_extension(DLL_EXTENSION);

    let mut open_options = OpenOptions::new();
    open_options.write(true).create_new(true);
    #[cfg(unix)]
    open_options.mode(0o600);
    let mut file = open_options.open(&inject_path)?;
    file.write_all(STDBUF_INJECT)?;

    Ok(inject_path)
}

#[cfg(feature = "feat_external_libstdbuf")]
fn get_preload_path() -> UResult<PathBuf> {
    // Use the directory provided at compile time via LIBSTDBUF_DIR environment variable
    // cannot use unwrap_or <https://github.com/rust-lang/rust/issues/143874>
    const LIBSTDBUF_DIR: &str = match option_env!("LIBSTDBUF_DIR") {
        Some(v) => v,
        None => "/usr/local/libexec/coreutils",
    };

    // Search paths in order:
    // 1. Directory where stdbuf is located (program_path)
    // 2. Compile-time directory from LIBSTDBUF_DIR
    let mut search_paths: Vec<PathBuf> = Vec::with_capacity(2);

    // First, try to get the directory where stdbuf is running from
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        search_paths.push(exe_dir.to_path_buf());
    }

    // Add the compile-time directory as fallback
    search_paths.push(PathBuf::from(LIBSTDBUF_DIR));

    // Search for libstdbuf in each path
    for base_path in search_paths {
        let path_buf = base_path.join("libstdbuf").with_extension(DLL_EXTENSION);
        if path_buf.exists() {
            return Ok(path_buf);
        }
    }

    // If not found in any path, report error
    let path_buf = PathBuf::from(LIBSTDBUF_DIR)
        .join("libstdbuf")
        .with_extension(DLL_EXTENSION);
    Err(USimpleError::new(
        1,
        translate!("stdbuf-error-external-libstdbuf-not-found", "path" => path_buf.display()),
    ))
}

/// The exit status to report for a child that has already terminated.
///
/// `exec()` would have let the shell observe the child's own fate directly.
/// Now that a waiter sits in between, reproduce it: a child killed by a signal
/// is reported as `128 + signal`, the convention shells use, instead of the 0
/// that `ExitStatus::code()` yields for a signalled process.
fn exit_status_code(status: process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let raw_args: Vec<OsString> = args.collect();
    // Kept for the caret in mode diagnostics, which needs the mode as typed.
    let diag_args = uucore::diagnostics::capture(&raw_args);
    let matches =
        uucore::clap_localization::handle_clap_result_with_exit_code(uu_app(), raw_args, 125)?;

    let options = ProgramOptions::try_from(&matches).map_err(|e| {
        let message = e.to_string();
        uucore::diagnostics::error_after_report(
            diag_args.as_deref(),
            UUsageError::new(125, message.clone()),
            |args, _| match &e {
                ProgramOptionsError::InvalidMode(mode) => {
                    mode.error
                        .render_size_value(args, &mode.option, 0, &message)
                }
                // The rest is not about a mode that failed to parse, so there
                // is nothing to point a caret at.
                _ => false,
            },
        )
    })?;

    let mut command_values = matches
        .get_many::<OsString>(options::COMMAND)
        .ok_or_else(|| UUsageError::new(125, "no command specified"))?;
    let Some(first_command) = command_values.next() else {
        return Err(UUsageError::new(125, "no command specified"));
    };
    let mut command = process::Command::new(first_command);
    let command_params: Vec<&OsString> = command_values.collect();

    // When embedding the library, extract it into a temporary directory that is
    // private to this user (0700 on Unix, where the mode is applied at mkdir
    // time so the directory is never world-accessible in between). The TempDir
    // is kept alive until the child exits, so the loader can still find the
    // library, and is removed afterwards instead of being leaked.
    #[cfg(not(feature = "feat_external_libstdbuf"))]
    let (tmp_dir, libstdbuf) = {
        let tmp_dir = create_preload_dir()
            .map_err(|e| UUsageError::new(125, format!("failed to create temp directory: {e}")))?;
        let libstdbuf = get_preload_path(&tmp_dir)?;
        (tmp_dir, libstdbuf)
    };
    #[cfg(feature = "feat_external_libstdbuf")]
    let libstdbuf = get_preload_path()?;
    // The preload variable is a list separated by colons and, for the glibc and
    // musl loaders, by whitespace too, with no escaping mechanism. A path
    // containing a separator does not round-trip: the dynamic loader splits it
    // and treats the leading component as a library to load. Refuse instead of
    // preloading something we did not select.
    if libstdbuf
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        // is_ascii_whitespace() leaves out the vertical tab, the loaders do not
        .any(|b| *b == b':' || *b == 0x0b || b.is_ascii_whitespace())
    {
        return Err(USimpleError::new(
            125,
            translate!("stdbuf-error-preload-path-separator", "path" => libstdbuf.quote()),
        ));
    }
    command.env(PRELOAD_ENV, libstdbuf);
    set_command_env(&mut command, "_STDBUF_I", &options.stdin);
    set_command_env(&mut command, "_STDBUF_O", &options.stdout);
    set_command_env(&mut command, "_STDBUF_E", &options.stderr);
    command.args(command_params);

    // Windows has no exec(), so it has always waited on a child here; the
    // library it preloads is Cygwin's, shipped by a separate package, and no
    // temporary directory is involved.
    //
    // Unix used to exec(), which replaced this process before the TempDir
    // destructor could run and leaked the extracted library on every
    // invocation. Waiting on a child instead gives us somewhere to clean up
    // from.
    let e = match command.spawn() {
        Ok(mut child) => {
            let status = child.wait();
            // The child is gone: the library is no longer needed, remove it.
            #[cfg(not(feature = "feat_external_libstdbuf"))]
            drop(tmp_dir);
            let status = status.map_err(|err| {
                USimpleError::new(
                    1,
                    translate!("stdbuf-error-failed-to-execute", "error" => strip_errno(&err)),
                )
            })?;
            process::exit(exit_status_code(status));
        }
        Err(err) => err,
    };
    let exit_code = match e.kind() {
        std::io::ErrorKind::PermissionDenied => 126,
        std::io::ErrorKind::NotFound => 127,
        _ => 1,
    };
    Err(USimpleError::new(
        exit_code,
        translate!("stdbuf-error-failed-to-execute", "error" => strip_errno(&e)),
    ))
}

pub fn uu_app() -> Command {
    #[cfg(unix)]
    let about = translate!("stdbuf-about");
    #[cfg(windows)]
    let about = translate!("stdbuf-about-windows");
    Command::new("stdbuf")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("stdbuf"))
        .about(about)
        .after_help(translate!("stdbuf-after-help"))
        .override_usage(format_usage(&translate!("stdbuf-usage")))
        .trailing_var_arg(true)
        .infer_long_args(true)
        .arg(
            Arg::new(options::INPUT)
                .long(options::INPUT)
                .short(options::INPUT_SHORT)
                .help(translate!("stdbuf-help-input"))
                .value_name("MODE")
                .required_unless_present_any([options::OUTPUT, options::ERROR])
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new(options::OUTPUT)
                .long(options::OUTPUT)
                .short(options::OUTPUT_SHORT)
                .help(translate!("stdbuf-help-output"))
                .value_name("MODE")
                .required_unless_present_any([options::INPUT, options::ERROR])
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new(options::ERROR)
                .long(options::ERROR)
                .short(options::ERROR_SHORT)
                .help(translate!("stdbuf-help-error"))
                .value_name("MODE")
                .required_unless_present_any([options::INPUT, options::OUTPUT])
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new(options::COMMAND)
                .action(ArgAction::Append)
                .hide(true)
                .required(true)
                .value_hint(clap::ValueHint::CommandName)
                .value_parser(clap::value_parser!(OsString)),
        )
}
