// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) lstat pathconf

use clap::{Arg, ArgAction, Command};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use uucore::display::Quotable;
use uucore::error::strip_errno;
use uucore::error::{UResult, set_exit_code};
use uucore::format_usage;
use uucore::show_error;
use uucore::translate;

// operating mode
enum Mode {
    Default, // use filesystem to determine information and limits
    Basic,   // check basic compatibility with POSIX
    Extra,   // check for leading dashes and empty names
    Both,    // a combination of `Basic` and `Extra`
}

mod options {
    pub const POSIX: &str = "posix";
    pub const POSIX_SPECIAL: &str = "posix-special";
    pub const PORTABILITY: &str = "portability";
    pub const PATH: &str = "path";
}

// a few global constants as used in the GNU implementation
const POSIX_PATH_MAX: usize = 256;
const POSIX_NAME_MAX: usize = 14;

#[cfg(all(unix, not(target_os = "redox")))]
const PATH_MAX: usize = libc::PATH_MAX as usize;
#[cfg(target_os = "redox")]
const PATH_MAX: usize = 4096;
// for Windows. But don't deny wasm
#[cfg(not(unix))]
const PATH_MAX: usize = 260;

#[uucore::main(no_signals)]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    // set working mode
    let is_posix = matches.get_flag(options::POSIX);
    let is_posix_special = matches.get_flag(options::POSIX_SPECIAL);
    let is_portability = matches.get_flag(options::PORTABILITY);

    let mode = if (is_posix && is_posix_special) || is_portability {
        Mode::Both
    } else if is_posix {
        Mode::Basic
    } else if is_posix_special {
        Mode::Extra
    } else {
        Mode::Default
    };

    // take necessary actions
    let paths = matches.get_many::<OsString>(options::PATH);

    // free strings are path operands
    // FIXME: TCS, seems inefficient and overly verbose (?)
    let mut res = true;
    for p in paths.unwrap() {
        let path_str = p.to_string_lossy();
        let mut path = Vec::new();
        for path_segment in path_str.split('/') {
            path.push(path_segment.to_string());
        }
        res &= check_path(&mode, &path);
    }

    // determine error code
    if !res {
        set_exit_code(1);
    }
    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("pathchk")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("pathchk"))
        .about(translate!("pathchk-about"))
        .override_usage(format_usage(&translate!("pathchk-usage")))
        .infer_long_args(true)
        .arg(
            Arg::new(options::POSIX)
                .short('p')
                .help(translate!("pathchk-help-posix"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::POSIX_SPECIAL)
                .short('P')
                .help(translate!("pathchk-help-posix-special"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PORTABILITY)
                .long(options::PORTABILITY)
                .help(translate!("pathchk-help-portability"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PATH)
                .hide(true)
                .action(ArgAction::Append)
                .value_hint(clap::ValueHint::AnyPath)
                .required(true)
                .value_parser(clap::value_parser!(OsString)),
        )
}

/// check a path, given as a slice of it's components and an operating mode
fn check_path(mode: &Mode, path: &[String]) -> bool {
    // GNU rejects an empty file name in any portability mode before touching the filesystem.
    if !matches!(mode, Mode::Default) && path.join("/").is_empty() {
        show_error!("{}", translate!("pathchk-error-empty-file-name"));
        return false;
    }

    match *mode {
        Mode::Basic => check_basic(path),
        Mode::Extra => check_default(path) && check_extra(path),
        Mode::Both => check_basic(path) && check_extra(path),
        Mode::Default => check_default(path),
    }
}

/// check a path in basic compatibility mode
fn check_basic(path: &[String]) -> bool {
    let joined_path = path.join("/");
    let total_len = joined_path.len();
    // _POSIX_PATH_MAX counts the terminating null byte, so the
    // longest portable file name is one byte shorter
    if total_len >= POSIX_PATH_MAX {
        show_error!(
            "{}",
            translate!("pathchk-error-posix-path-length-exceeded", "limit" => POSIX_PATH_MAX - 1, "length" => total_len, "path" => joined_path.quote())
        );
        return false;
    }

    // components: character portability and length
    for p in path {
        let component_len = p.len();
        if component_len > POSIX_NAME_MAX {
            show_error!(
                "{}",
                translate!("pathchk-error-posix-name-length-exceeded", "limit" => POSIX_NAME_MAX, "length" => component_len, "component" => p.quote())
            );
            return false;
        }
        if !check_portable_chars(p) {
            return false;
        }
    }
    // permission checks
    check_searchable(&joined_path)
}

/// check a path in extra compatibility mode
fn check_extra(path: &[String]) -> bool {
    // components: leading hyphens
    if let Some(p) = path.iter().find(|p| p.starts_with('-')) {
        show_error!(
            "{}",
            translate!("pathchk-error-leading-hyphen", "component" => p.quote())
        );
        return false;
    }
    true
}

/// check a path in default mode (using the file system)
fn check_default(path: &[String]) -> bool {
    let joined_path = path.join("/");
    let total_len = joined_path.len();
    // path length
    if total_len > PATH_MAX {
        show_error!(
            "{}",
            translate!("pathchk-error-path-length-exceeded", "limit" => PATH_MAX, "length" => total_len, "path" => joined_path.quote())
        );
        return false;
    }
    if total_len == 0 {
        // Some systems accept an empty file name as the current directory.
        // Preserve that behavior except on WASI, where a preopen makes
        // symlink_metadata("") succeed for an invalid empty path.
        if cfg!(target_os = "wasi") || fs::symlink_metadata(&joined_path).is_err() {
            show_error!("{}", translate!("pathchk-error-empty-path-not-found"));
            return false;
        }
    }

    // permission checks; this also reports a name too long for lstat itself
    if !check_searchable(&joined_path) {
        return false;
    }

    // components: length. A name that does not exist yet can still be too long
    // for the file system it would be created on.
    if let Some(limit) = name_max(path) {
        for p in path {
            let component_len = p.len();
            if component_len > limit {
                show_error!(
                    "{}",
                    translate!("pathchk-error-name-length-exceeded", "limit" => limit, "length" => component_len, "component" => p.quote())
                );
                return false;
            }
        }
    }
    true
}

/// The longest file name component allowed below the deepest existing
/// directory of `path`, as reported by `pathconf(_PC_NAME_MAX)`, or `None` if
/// the file system sets no limit.
#[cfg(all(unix, not(target_os = "redox")))]
fn name_max(path: &[String]) -> Option<usize> {
    use std::ffi::CString;
    use std::path::Path;

    let mut dir = if path.first().is_some_and(String::is_empty) {
        String::from("/")
    } else {
        String::from(".")
    };
    for i in 1..path.len() {
        let prefix = path[..i].join("/");
        if prefix.is_empty() {
            continue;
        }
        if !Path::new(&prefix).is_dir() {
            break;
        }
        dir = prefix;
    }

    let dir = CString::new(dir).ok()?;
    // SAFETY: `dir` is a valid NUL-terminated string that outlives the call.
    let limit = unsafe { libc::pathconf(dir.as_ptr(), libc::_PC_NAME_MAX) };
    usize::try_from(limit).ok()
}

#[cfg(not(all(unix, not(target_os = "redox"))))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "same signature as the pathconf version, which can report no limit"
)]
fn name_max(_path: &[String]) -> Option<usize> {
    Some(255)
}

/// check whether a path is or if other problems arise
fn check_searchable(path: &str) -> bool {
    // we use lstat, just like the original implementation
    match fs::symlink_metadata(path) {
        Ok(_) => true,
        Err(e) if e.kind() == ErrorKind::NotFound => true,
        Err(e) => {
            show_error!("{}: {}", path, strip_errno(&e));
            false
        }
    }
}

/// check whether a path segment contains only valid (read: portable) characters
fn check_portable_chars(path_segment: &str) -> bool {
    const VALID_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._-";
    for (i, ch) in path_segment.as_bytes().iter().enumerate() {
        if !VALID_CHARS.contains(ch) {
            let invalid = path_segment[i..].chars().next().unwrap();
            show_error!(
                "{}",
                translate!("pathchk-error-nonportable-character", "character" => invalid, "component" => path_segment.quote())
            );
            return false;
        }
    }
    true
}
