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
use std::process::ExitCode;
use uucore::{Args, error::strip_errno};

const VERSION: &str = env!("CARGO_PKG_VERSION");

include!(concat!(env!("OUT_DIR"), "/uutils_map.rs"));

/// Get actual binary to mimic individual binaries using hardlinks.
/// As a side-effect, this honors AppArmor (path-based) policies on hard-linked binaries.
/// returns `None` if argv0 is reliable, `coreutils` was copied to memfd,
/// or the hardlink has an invalid name.
/// Vioration might happen if /proc is broken, or the package contains links
/// with an invalid name under /usr/bin.
#[cfg(target_os = "linux")] // Android cannot use AppArmor
fn utility_from_real<T>(argv0: &OsString, utils: &UtilityMap<T>) -> Option<&'static str> {
    use std::os::unix::ffi::OsStrExt;
    let execfn = rustix::param::linux_execfn();
    let execfn_bytes = execfn.to_bytes();
    // don't pay `readlink(2)` when called via PATH which is the most common usecase
    if execfn_bytes.starts_with(b"/usr/bin")
    // When the names match, keep the kernel path: argv0 may lack the directory after PATH lookup.
    // one of execfn or argv0 is correct since
    // - execfn is path to script.sh, and argv0 is interpreter with env -a fake script.sh
    // - otherwise, execfn is (nofollow) path to the binary.
    && execfn_bytes.rsplit(|&b| b == b'/').next() == argv0.as_bytes().rsplit(|&b| b == b'/').next()
    {
        None
    // invalid name is coming from script by our assumption for the package.
    // don't pay `readlink(2)` in the case.
    } else if argv0.as_bytes().starts_with(b"/usr/bin")
        && matched_utility(execfn_bytes, utils).is_none()
    {
        matched_utility(argv0.as_bytes(), utils)
    } else {
        // the hardlink `true` mimics individual `true` binary:
        // the symlink chain `false -> ... -> true` selects `true`.
        // only owner (root at the most cases) of the binary can cause race condition.
        let exe = std::env::current_exe()
            .ok()
            .filter(|b| !b.as_os_str().as_encoded_bytes().starts_with(b"/memfd:"))?;
        let name = validation::name(&exe)?;
        matched_utility(name.as_bytes(), utils)
    }
}

#[cfg(not(target_os = "linux"))]
fn utility_from_real<T>(_: &OsString, _: &UtilityMap<T>) -> Option<&'static str> {
    None
}

fn matched_utility<T>(name: &[u8], utils: &UtilityMap<T>) -> Option<&'static str> {
    // Prefer stty over tty, and never treat *utils as ls.
    utils
        .keys()
        .filter(|&&util| name.ends_with(util.as_bytes()) && !name.ends_with(b"utils"))
        .max_by_key(|util| util.len())
        .copied()
}

fn usage<T>(utils: &UtilityMap<T>, name: &str) {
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
    let argv0 = args.next().unwrap();

    let binary = std::path::PathBuf::from(&argv0);
    let Some(binary_as_util) = validation::name(&binary) else {
        usage(&utils, "<unknown binary name>");
        return ExitCode::SUCCESS;
    };

    // binary name ends with util name?
    let is_coreutils = binary_as_util.ends_with("utils");
    let util_name = if let Some(util) = utility_from_real(&argv0, &utils) {
        Some(OsString::from(util))
    } else if let Some(util) = matched_utility(binary_as_util.as_bytes(), &utils) {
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
    } else if is_coreutils || binary_as_util.ends_with("box") {
        // todo: Remove support of "*box" from binary
        uucore::set_utility_is_second_arg();
        args.next()
    } else {
        return validation::not_found(&OsString::from(binary_as_util));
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
            return validation::unrecognized_option(binary_as_util, &util_os);
        }
        return validation::not_found(&util_os);
    }
    // GNU just fails, but busybox tests needs usage
    // todo: patch the test suite instead
    if binary_as_util.ends_with("box") {
        usage(&utils, binary_as_util);
    } else {
        let _ = writeln!(io::stderr(), "coreutils: missing argument");
    }
    ExitCode::FAILURE
}
