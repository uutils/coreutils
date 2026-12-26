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

/// Get actual binary to mimic individual binaries using hardlinks.
/// As a side-effect, this honors AppArmor (path-based) policies on hard-linked binaries.
/// Fallbacks to argv0 if the binary has an invalid name (including `/memfd: *`).
/// returns `None` if argv0 also has an invalid name, or it is `coreutils`.
/// Violation might happen if /proc is broken.
#[cfg(target_os = "linux")] // Android cannot use AppArmor
fn utility_from_real<T>(argv0_name: &[u8], utils: &UtilityMap<T>) -> Option<&'static str> {
    use std::os::unix::ffi::OsStrExt;
    let execfn = rustix::param::linux_execfn();
    let execfn_bytes = execfn.to_bytes();
    // don't pay `readlink(2)` when called via PATH which is the most common usecase.
    // `make LN="ln -s" BINDIR=/usr/bin` takes this fast-path too since execfn is nofollow.
    // execfn is path to the script when called via shebang, but valid packages do not
    // have fake `/usr/bin/true`.
    if execfn_bytes.starts_with(b"/usr/bin")
        && execfn_bytes.rsplit(|&b| b == b'/').next() == Some(argv0_name)
          // `/usr/bin/invalid-or-disabled` is filtered-out.
          && let Some(util) = matched_utility(argv0_name, utils)
    {
        Some(util)
    } else {
        // the hardlink `true` mimics individual `true` binary:
        // the symlink chain `false -> ... -> true` selects `true`.
        // only owner (root at the most cases) of the binary can cause race condition.
        std::env::current_exe()
            .ok()
            .and_then(|n| matched_utility(util_name_from_path(&n).as_bytes(), utils))
            // memfd ends with `(deleted)` which is not a known utility.
            .or_else(|| matched_utility(argv0_name, utils))
    }
}

#[cfg(not(target_os = "linux"))]
fn utility_from_real<T>(name: &[u8], utils: &UtilityMap<T>) -> Option<&'static str> {
    matched_utility(name, utils)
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

    let binary = std::path::PathBuf::from(args.next().unwrap_or_default());
    let binary = util_name_from_path(&binary);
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
