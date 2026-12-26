// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore prefixcat rsplit testcat atexit profraw Cprofile

use std::ffi::{OsStr, OsString};
use std::io::{Write, stderr};
use std::path::PathBuf;
use std::process::{self, ExitCode};

use uucore::display::Quotable;
use uucore::locale;

// The instrumented binary built by `util/build-pgo.sh` (`--cfg pgo_training`)
// has to flush its own profile counters on Windows. Every exit below goes
// through `std::process::exit`, which is `libc::exit` on Unix but
// `ExitProcess` on Windows; the latter skips the `atexit` handler the LLVM
// profiling runtime writes the counters from, so the training runs would
// leave nothing but empty `.profraw` files behind.
#[cfg(all(pgo_training, windows))]
unsafe extern "C" {
    fn __llvm_profile_write_file() -> i32;
}

/// Terminates the process with `code`, flushing the PGO counters when the
/// binary was built for profile training on Windows.
pub fn exit(code: i32) -> ! {
    #[cfg(target_os = "wasi")]
    let code = uucore::error::wasi_safe_exit_code(code);
    #[cfg(all(pgo_training, windows))]
    // SAFETY: `__llvm_profile_write_file` is provided by the LLVM profiling
    // runtime, which is linked in whenever this cfg is set (the same build
    // passes `-Cprofile-generate`). It takes no arguments and only writes the
    // counter file named by `LLVM_PROFILE_FILE`.
    unsafe {
        __llvm_profile_write_file();
    }
    process::exit(code)
}

/// Gets all available utilities including "coreutils"
pub fn get_all_utilities<T>(util_map: &phf::OrderedMap<&'static str, T>) -> Vec<&'static str> {
    std::iter::once("coreutils")
        .chain(util_map.keys().copied())
        .collect()
}

/// Format the comma-separated list shared by coreutils and uudoc.
pub fn format_utility_list(list: &str) -> String {
    let columns = terminal_size::terminal_size().map_or(80, |(w, _)| usize::from(w.0));
    // Allow four spaces on either side. With no room for margins, keep
    // the list on a single line, as in the original release builds.
    let width = columns.min(100).checked_sub(8).unwrap_or(list.len()).max(1);
    wrap_utility_list(list, width)
}

fn wrap_utility_list(mut list: &str, width: usize) -> String {
    // Utility names are ASCII. Prefer breaking at a space, splitting a
    // name only when even that name alone would overflow the line.
    let mut out = String::new();
    while !list.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("    ");
        if list.len() <= width {
            out.push_str(list);
            break;
        }
        let end = list[..=width].rfind(' ').unwrap_or(width);
        out.push_str(&list[..end]);
        list = list[end..].trim_start_matches(' ');
    }
    out
}

/// Prints a "utility not found" error
pub fn not_found(util: &OsStr) -> ExitCode {
    let _ = writeln!(
        stderr(),
        "coreutils: unknown program '{}'",
        util.maybe_quote()
    );
    ExitCode::FAILURE
}

/// Prints an "unrecognized option" error
pub fn unrecognized_option(binary_name: &str, option: &OsStr) -> ExitCode {
    let _ = writeln!(
        stderr(),
        "{binary_name}: unrecognized option '{}'",
        option.to_string_lossy()
    );
    ExitCode::FAILURE
}

/// Sets up localization for a utility with proper error handling
pub fn setup_localization_or_exit(util_name: &str) {
    let util_name = get_canonical_util_name(util_name);
    locale::setup_localization(util_name).unwrap_or_else(|err| {
        match err {
            locale::LocalizationError::ParseResource {
                error: err_msg,
                snippet,
            } => eprintln!("Localization parse error at {snippet}: {err_msg}"),
            other => eprintln!("Could not init the localization system: {other}"),
        }
        exit(99)
    });
}

/// Gets the canonical utility name, resolving aliases
fn get_canonical_util_name(util_name: &str) -> &str {
    match util_name {
        // uu_test aliases - '[' is an alias for test
        "[" => "test",
        "dir" | "vdir" => "ls", // aliases for ls

        // Default case - return the util name as is
        _ => util_name,
    }
}

/// Gets the binary path from command line arguments
#[cfg(not(target_os = "linux"))]
pub fn binary_path(argv0: OsString) -> PathBuf {
    PathBuf::from(argv0)
    // no fallback for empty args. current_exe() (/proc/self/exe) is valid only for hardlinks
}
/// Pick the path used to identify the utility.
/// The kernel path (`AT_EXECFN`) is kept only when it plausibly matches argv0,
/// e.g. after a PATH lookup; otherwise argv0 is trusted as-is.
#[cfg(target_os = "linux")] // Android has no AppArmor
pub fn binary_path(argv0: OsString) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    let execfn = rustix::param::linux_execfn();
    let execfn_bytes = execfn.to_bytes();
    let exec_path = Path::new(OsStr::from_bytes(execfn_bytes));
    // When the names match, keep the kernel path: argv0 may lack the directory after PATH lookup.
    if execfn_bytes.rsplit(|&b| b == b'/').next() == argv0.as_bytes().rsplit(|&b| b == b'/').next()
    {
        exec_path.into()
    } else {
        // Deliberately trust argv0 here: the former protection (shebang sniffing)
        // was broken. Consequence: `env -a false /usr/bin/true` dispatches as
        // `false` until the guard is restored via /proc/self/exe, making a
        // hard-linked `true` behave like the individual `true` binary (#15785).
        argv0.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_canonical_util_name() {
        // Test a few key aliases
        assert_eq!(get_canonical_util_name("["), "test");
        assert_eq!(get_canonical_util_name("dir"), "ls");

        // Test passthrough case
        assert_eq!(get_canonical_util_name("cat"), "cat");
    }

    #[test]
    fn matches_previous_help_layout() {
        for list in [
            "",
            "true",
            "[, arch, false, ls, sha512sum, true, unexpand, yes",
        ] {
            for width in 1..=100 {
                assert_eq!(
                    wrap_utility_list(list, width),
                    textwrap::indent(&textwrap::fill(list, width), "    "),
                    "width {width}, list {list:?}"
                );
            }
        }
    }
}
