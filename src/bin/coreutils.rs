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
fn util_name_from_path(path: &Path) -> Option<&std::ffi::OsStr> {
    if std::env::consts::EXE_SUFFIX.is_empty() {
        path.file_name()
    } else {
        path.file_stem()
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

#[cfg(any(
    target_os = "android",
    target_os = "cygwin",
    target_os = "freebsd",
    target_os = "linux",
    windows
))]
fn utility_from_real<T>(argv0_name: &[u8], utils: &UtilityMap<T>) -> Option<&'static str> {
    // argv0 is high-priority to avoid additional syscall
    matched_utility(argv0_name, utils).or_else(|| {
        // On platforms `std::env::current_exe` follows symlink, the hardlink `true`
        // mimics individual binaries e.g. `dummy` -> ... `true` works as `true`.
        // Some Windows applications try to call `true.exe` via `TRUE` which works on
        // some limited cases, but we don't explicitly support it.
        // GNUmakefile installs hardlinks by default.
        let target = std::env::current_exe().ok()?;
        let name = util_name_from_path(&target)?;
        matched_utility(name.as_encoded_bytes(), utils)
    })
}

#[cfg(not(any(
    target_os = "android",
    target_os = "cygwin",
    target_os = "freebsd",
    target_os = "linux",
    windows
)))]
fn utility_from_real<T>(argv0_name: &[u8], utils: &UtilityMap<T>) -> Option<&'static str> {
    // If `std::env::current_exe` is implemented by PATH lookup + argv0,
    // it causes race condition independently on the ownership of the binary.
    matched_utility(argv0_name, utils)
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

    let binary = validation::binary_path(args.next().unwrap());
    let Some(binary) = util_name_from_path(&binary) else {
        usage(&utils, b"<unknown binary name>");
        return ExitCode::SUCCESS;
    };
    let binary_as_util = binary.as_encoded_bytes();

    // binary name ends with util name?
    let is_coreutils = binary_as_util.ends_with(b"utils");
    let util_name = if let Some(util) = utility_from_real(binary_as_util, &utils) {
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
    } else {
        return validation::not_found(binary);
    };

    // 0th argument equals util name?
    if let Some(util_os) = util_name {
        let Some(util) = util_os.to_str() else {
            return validation::not_found(&util_os);
        };

        match util {
            "--list" => {
                // we should fail with additional args https://github.com/uutils/coreutils/issues/11383#issuecomment-4082564058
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
            "--version" | "-V" => {
                if let Err(e) = writeln!(io::stdout(), "coreutils {VERSION} (multi-call binary)")
                    && e.kind() != io::ErrorKind::BrokenPipe
                {
                    let _ = writeln!(io::stderr(), "coreutils: {}", strip_errno(&e));
                    return ExitCode::FAILURE;
                }
                return ExitCode::SUCCESS;
            }
            // Not a special command: fallthrough to calling a util
            _ => {}
        }

        if let Some(&(uumain, _)) = utils.get(util) {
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
        // GNU coreutils --help string shows help for coreutils
        if util == "-h" || (util.starts_with("--h") && "--help".starts_with(util)) {
            usage(&utils, binary_as_util);
            return ExitCode::SUCCESS;
        } else if util.starts_with('-') {
            // Argument looks like an option but wasn't recognized
            return validation::unrecognized_option(
                &String::from_utf8_lossy(binary_as_util),
                &util_os,
            );
        }
        return validation::not_found(&util_os);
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
