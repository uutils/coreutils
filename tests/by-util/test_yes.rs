// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::ffi::OsStr;

use uutests::new_ucmd;

const NO_ARGS: &[&str] = &[];

/// Run `yes`, capture some of the output, then check exit status.
fn run(args: &[impl AsRef<OsStr>], expected: &[u8]) {
    let result = new_ucmd!().args(args).run_stdout_starts_with(expected);

    // On Unix systems (not WASI), yes should be terminated by SIGPIPE when the pipe closes.
    // On WASI and Windows, there are no signals, so just check the process succeeded.
    #[cfg(all(unix, not(wasi_runner)))]
    result.signal_name_is("PIPE");

    #[cfg(any(not(unix), wasi_runner))]
    result.success();
}

#[test]
#[cfg(all(unix, not(wasi_runner)))]
fn test_closed_stdout() {
    let res = std::process::Command::new("sh")
        .args([
            "-c",
            &format!("{} yes >&-", uutests::util::get_tests_binary()),
        ])
        .output()
        .unwrap();
    assert_eq!(res.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert_eq!(stderr, "yes: standard output: Bad file descriptor\n");
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_version() {
    new_ucmd!().arg("--version").succeeds();
}

#[test]
fn test_help_localized_headings_and_flags() {
    let en = new_ucmd!()
        .env("LANG", "en_US.UTF-8")
        .env("LC_ALL", "en_US.UTF-8")
        .arg("--help")
        .succeeds();
    let en_out = en.stdout_str();
    assert!(en_out.contains("Usage:"));
    assert!(en_out.contains("Arguments:"));
    assert!(en_out.contains("Options:"));
    assert!(en_out.contains("Print help information"));
    assert!(en_out.contains("Print version information"));

    let fr = new_ucmd!()
        .env("LANG", "fr_FR.UTF-8")
        .env("LC_ALL", "fr_FR.UTF-8")
        .arg("--help")
        .succeeds();
    let fr_out = fr.stdout_str();
    assert!(fr_out.contains("Utilisation:"));
    assert!(fr_out.contains("Afficher les informations d'aide"));
    assert!(fr_out.contains("Afficher les informations de version"));
    assert!(!fr_out.contains("Print help"));
    assert!(!fr_out.contains("Print version"));
}

#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
fn test_simple() {
    run(NO_ARGS, b"y\ny\ny\ny\n");
}

#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
fn test_args() {
    run(&["a", "bar", "c"], b"a bar c\na bar c\na ba");
}

#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
fn test_long_output() {
    run(NO_ARGS, "y\n".repeat(512 * 1024).as_bytes());
}

/// Test with an output that seems likely to get mangled in case of incomplete writes.
#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
fn test_long_odd_output() {
    run(&["abcdef"], "abcdef\n".repeat(1024 * 1024).as_bytes());
}

/// Test with an input that doesn't fit in the standard buffer.
#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
fn test_long_input() {
    #[cfg(not(windows))]
    const TIMES: usize = 14000;
    // On Windows the command line is limited to 8191 bytes.
    // This is not actually enough to fill the buffer, but it's still nice to
    // try something long.
    #[cfg(windows)]
    const TIMES: usize = 500;
    let arg = "abcdef".repeat(TIMES) + "\n";
    let expected_out = arg.repeat(5);
    run(&[&arg[..arg.len() - 1]], expected_out.as_bytes());
}

/// A joined line larger than the internal broker pipe's capacity (1 MiB)
/// can cause a deadlock
#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_long_line_exceeds_pipe_capacity() {
    // A single argv string is capped at ~128 KiB by the kernel, so use many
    // args joined by spaces to build a >1 MiB line instead of one huge arg.
    let word = "a".repeat(60_000);
    let args: Vec<&str> = std::iter::repeat_n(word.as_str(), 20).collect();
    let line = args.join(" ");
    run(&args, format!("{line}\n{line}\n").as_bytes());
}

#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_piped_to_dev_full() {
    use std::fs::OpenOptions;

    for append in [true, false] {
        {
            let dev_full = OpenOptions::new()
                .write(true)
                .append(append)
                .open("/dev/full")
                .unwrap();

            new_ucmd!()
                .set_stdout(dev_full)
                .fails()
                .stderr_contains("No space left on device");
        }
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
// WASI runners (wasmtime) require UTF-8 arguments, so skip this test when testing WASI binaries
fn test_non_utf8() {
    use std::os::unix::ffi::OsStrExt;

    run(
        &[
            OsStr::from_bytes(b"\xbf\xff\xee"),
            OsStr::from_bytes(b"bar"),
        ],
        &b"\xbf\xff\xee bar\n".repeat(5000),
    );
}
