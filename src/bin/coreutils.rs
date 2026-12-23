// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use clap::Command;
use coreutils::validation::{self, exit};
use itertools::Itertools as _;
use std::cmp;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use uucore::{Args, error::strip_errno};

const VERSION: &str = env!("CARGO_PKG_VERSION");

include!(concat!(env!("OUT_DIR"), "/uutils_map.rs"));

/// strip executable's suffix e.g. `.exe`, `.EXE`, `.wasm` only on required platforms.
/// Using the executable without suffix on those platforms are not supported.
fn util_name_from_path(path: &Path) -> &std::ffi::OsStr {
    if std::env::consts::EXE_SUFFIX.is_empty() {
        path.file_name().unwrap_or_default()
    } else {
        path.file_stem().unwrap_or_default()
    }
}

fn matched_utility<T>(name: &[u8], utils: &UtilityMap<T>) -> Option<&'static str> {
    if name.ends_with(b"utils") {
        return None;
    }
    // Prefer stty over tty, and never treat *utils as ls.
    utils
        .keys()
        .filter(|&&util| name.ends_with(util.as_bytes()))
        .max_by_key(|util| util.len())
        .copied()
}

/// When argv0 names no utility, a hardlink or copy acts as its individual binary:
/// the utility comes from its own file name. This resolves symlinks on the
/// Linux kernel and FreeBSD.
/// On Windows, when cmd or PowerShell found the binary, this uses the name stored on
/// the file system, e.g. `TRUE` finds `true.exe` if `true.exe` is the real name on a
/// case-insensitive file system. A direct `CreateProcess` keeps the caller's spelling.
#[cfg(any(
    target_os = "android",
    target_os = "cygwin",
    target_os = "freebsd",
    target_os = "linux",
    windows
))]
fn utility_from_real<T>(utils: &UtilityMap<T>) -> Option<&'static str> {
    let target = std::env::current_exe().ok()?;
    let name = util_name_from_path(&target);
    matched_utility(name.as_encoded_bytes(), utils)
}

#[cfg(not(any(
    target_os = "android",
    target_os = "cygwin",
    target_os = "freebsd",
    target_os = "linux",
    windows
)))]
fn utility_from_real<T>(_utils: &UtilityMap<T>) -> Option<&'static str> {
    // The backend of `std::env::current_exe` must not allow a race caused by the owner
    // of a symlink to the binary, e.g. argv0 + PATH lookup as a backend is disallowed.
    // Only a race caused by the owner of the binary is allowed.
    None
}

fn usage<T>(utils: &UtilityMap<T>, name: &[u8]) {
    let name = String::from_utf8_lossy(name);
    let display_list = utils.keys().copied().join(", ");
    let width = cmp::min(textwrap::termwidth(), 100) - 8; // (opinion/heuristic) max 100 chars wide with 4 character side indentions
    let indent_list = textwrap::indent(&textwrap::fill(&display_list, width), "    ");
    let s = format!(
        "{name} {VERSION} (multi-call binary)

Usage: {name} [function [arguments...]]
       {name} --list

Options:
      --list    lists all defined functions, one per row

Currently defined functions:

{indent_list}"
    );
    if let Err(e) = writeln!(io::stdout(), "{s}")
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        let _ = writeln!(io::stderr(), "coreutils: {}", strip_errno(&e));
        exit(1);
    }
}

#[allow(clippy::cognitive_complexity)]
fn main() -> ExitCode {
    let utils = util_map();
    let mut args = uucore::args_os().peekable();

    let binary = validation::binary_path(args.next().unwrap_or_default());
    let binary = util_name_from_path(&binary);
    let binary_as_util = binary.as_encoded_bytes();

    // binary name ends with util name?
    let is_coreutils = binary_as_util.ends_with(b"utils");
    let util_name = if let Some(util) = matched_utility(binary_as_util, &utils) {
        Some(OsString::from(util))
    } else if is_coreutils
        && let Some(util) = args
            .peek()
            .and_then(|arg| arg.to_str())
            .and_then(|arg| arg.strip_prefix("--coreutils-prog="))
    {
        if !utils.contains_key(util) {
            return validation::not_found(&OsString::from(util));
        }
        uucore::set_utility_name(util.to_owned());
        let util = OsString::from(util);
        uucore::set_utility_is_second_arg();
        args.next();
        Some(util)
    } else if is_coreutils || binary_as_util.ends_with(b"box") {
        // todo: Remove support of "*box" from binary
        uucore::set_utility_is_second_arg();
        args.next()
    } else if let Some(util) = utility_from_real(&utils) {
        Some(OsString::from(util))
    } else {
        return validation::not_found(binary);
    };

    // 0th argument equals util name?
    if let Some(util_os) = util_name {
        match util_os.as_encoded_bytes() {
            b"--list" => {
                if args.next().is_some() {
                    let _ = writeln!(io::stderr(), "coreutils: invalid argument");
                    return ExitCode::FAILURE;
                }
                let mut out = io::stdout().lock();
                for util in utils.keys() {
                    if let Err(e) = writeln!(out, "{util}")
                        && e.kind() != io::ErrorKind::BrokenPipe
                    {
                        let _ = writeln!(io::stderr(), "coreutils: {}", strip_errno(&e));
                        return ExitCode::FAILURE;
                    }
                }
                return ExitCode::SUCCESS;
            }
            b"--version" | b"-V" => {
                if let Err(e) = writeln!(io::stdout(), "coreutils {VERSION} (multi-call binary)")
                    && e.kind() != io::ErrorKind::BrokenPipe
                {
                    let _ = writeln!(io::stderr(), "coreutils: {}", strip_errno(&e));
                    return ExitCode::FAILURE;
                }
                return ExitCode::SUCCESS;
            }
            b if b == b"-h" || (b.starts_with(b"--h") && b"--help".starts_with(b)) => {
                usage(&utils, binary_as_util);
                return ExitCode::SUCCESS;
            }
            b if b.starts_with(b"-") => {
                // Argument looks like an option but wasn't recognized
                return validation::unrecognized_option(
                    &String::from_utf8_lossy(binary_as_util),
                    &util_os,
                );
            }
            // Not a special command: fallthrough to calling a util
            _ => {}
        }

        let Some(util) = util_os.to_str() else {
            return validation::not_found(&util_os);
        };
        let Some(&(uumain, _)) = utils.get(util) else {
            return validation::not_found(&util_os);
        };
        // only change `coreutils`. The symlink alias `dummy` -> `cat` should keep `dummy`.
        #[cfg(target_os = "linux")]
        if is_coreutils && let Ok(name) = std::ffi::CString::new(util_os.as_encoded_bytes()) {
            // No fallback by writing to `/proc/self/comm` for performance
            let _ = rustix::thread::set_name(&name);
        }
        // TODO: plug the deactivation of the translation
        // and load the English strings directly at compilation time in the
        // binary to avoid the load of the flt
        // Could be something like:
        // #[cfg(not(feature = "only_english"))]
        validation::setup_localization_or_exit(util);
        let code = uumain(vec![util_os].into_iter().chain(args));
        // `exit` remaps the code for WASI's `proc_exit`; preview 2 also maps
        // every nonzero `ExitCode` returned from main to 1, so WASI always
        // has to go through `exit` rather than return.
        #[cfg(target_os = "wasi")]
        exit(code);
        // ExitCode only holds a u8; larger codes (Windows) go through exit.
        #[cfg(not(target_os = "wasi"))]
        return u8::try_from(code).map_or_else(|_| exit(code), ExitCode::from);
    }
    // GNU just fails, but busybox tests needs usage
    // todo: patch the test suite instead
    if binary_as_util.ends_with(b"box") {
        usage(&utils, binary_as_util);
    } else {
        let _ = writeln!(io::stderr(), "coreutils: missing argument");
    }
    ExitCode::FAILURE
}
