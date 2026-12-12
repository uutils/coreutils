// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore getpriority setpriority

#[cfg(unix)]
use uutests::new_ucmd;

#[test]
#[cfg(unix)]
#[cfg(not(target_os = "android"))]
fn test_get_current_niceness() {
    // Test that the nice command with no arguments returns the default nice value.
    // WASI has no getpriority syscall, so nice always reports a fixed niceness of 0
    // there, regardless of the host's actual value.
    #[cfg(wasi_runner)]
    let nice = 0;
    #[cfg(not(wasi_runner))]
    let nice = rustix::process::getpriority_process(None).unwrap();
    new_ucmd!().succeeds().stdout_is(format!("{nice}\n"));
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
#[cfg(not(target_os = "android"))]
fn test_nice_adj_negative() {
    // This assumes the test suite is run as a normal (non-root) user, and as
    // such attempting to set a negative niceness value will be rejected by
    // the OS.  If it gets denied, then we know a negative value was parsed
    // correctly.

    new_ucmd!()
        .args(&["--adj", "-20", "true"])
        .succeeds()
        .stderr_is("nice: warning: setpriority: Permission denied\n");
}

#[test]
#[cfg(unix)]
fn test_adjustment_with_no_command_should_error() {
    new_ucmd!()
        .args(&["-n", "19"])
        .fails()
        .usage_error("A command must be given with an adjustment.");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_command_with_no_adjustment() {
    new_ucmd!().args(&["echo", "a"]).succeeds().stdout_is("a\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_command_with_no_args() {
    new_ucmd!()
        .args(&["-n", "19", "echo"])
        .succeeds()
        .stdout_is("\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_command_with_args() {
    new_ucmd!()
        .args(&["-n", "19", "echo", "a", "b", "c"])
        .succeeds()
        .stdout_is("a b c\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_command_where_command_takes_n_flag() {
    new_ucmd!()
        .args(&["-n", "19", "echo", "-n", "a"])
        .succeeds()
        .stdout_is("a");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_command_with_non_utf8_args() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    new_ucmd!()
        .args(&["-n", "19", "echo"])
        .arg(OsStr::from_bytes(b"a\xffb"))
        .succeeds()
        .stdout_only_bytes(b"a\xffb\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_non_utf8_command_not_found() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    new_ucmd!()
        .arg(OsStr::from_bytes(b"no-such-command-\xff"))
        .fails_with_code(127)
        .no_stdout()
        .stderr_contains("no-such-command-\\xFF");
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_non_utf8_command_path() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use uutests::util::TestScenario;
    use uutests::util_name;

    // The path of the command is not valid UTF-8 and must reach exec unchanged.
    let ts = TestScenario::new(util_name!());
    let dir = ts.fixtures.plus(OsStr::from_bytes(b"dir-\xff"));
    std::fs::create_dir(&dir).unwrap();
    let cmd = dir.join("coreutils");
    std::os::unix::fs::symlink(&ts.bin_path, &cmd).unwrap();
    ts.ucmd()
        .arg(&cmd)
        .args(&["nice", "--version"])
        .succeeds()
        .stdout_only(format!("nice {}\n", uucore::crate_version!()));
}

#[test]
#[cfg(unix)]
fn test_invalid_argument() {
    new_ucmd!().arg("--invalid").fails_with_code(125);
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_bare_adjustment() {
    new_ucmd!()
        .args(&["-1", "echo", "-n", "a"])
        .succeeds()
        .stdout_is("a");
}

#[test]
#[cfg(unix)]
fn test_trailing_empty_adjustment() {
    new_ucmd!()
        .args(&["-n", "1", "-n"])
        .fails()
        .stderr_str()
        .starts_with(
        "error: The argument '--adjustment <adjustment>' requires a value but none was supplied",
    );
}

#[rstest::rstest]
#[case::short(&["-n", "", "echo", "a"])]
#[case::short_before_number(&["-n", "", "5", "echo", "a"])]
#[case::long(&["--adjustment", "", "echo", "a"])]
#[case::long_prefix(&["--adj", "", "echo", "a"])]
#[case::last_wins(&["-n", "1", "-n", "", "echo", "a"])]
#[cfg(unix)]
fn test_empty_adjustment(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .fails_with_code(125)
        .no_stdout()
        .stderr_is("nice: \"\" is not a valid number: cannot parse integer from empty string\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_empty_adjustment_overridden() {
    new_ucmd!()
        .args(&["-n", "", "-n", "1", "echo", "a"])
        .succeeds()
        .stdout_is("a\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_nice_huge() {
    new_ucmd!()
        .args(&[
            "-n",
            "99999999999999999999999999999999999999999999999999999999999999999999999999999999999999999",
            "true",
        ])
        .succeeds()
        .no_stdout();
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_nice_huge_negative() {
    new_ucmd!().args(&["-n", "-9999999999", "true"]).succeeds();
    //.stderr_contains("Permission denied"); Depending on platform?
}

// Because WASI lacks subprocess support, `nice` fails with exit code 126.
// This tests that Wasmtime exits cleanly via `proc_exit` rather than trapping.
#[test]
#[cfg(all(unix, wasi_runner))]
fn test_exec_failure_remaps_exit_code_under_wasi() {
    new_ucmd!().arg("true").fails_with_code(125);
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_sign_middle() {
    new_ucmd!()
        .args(&["-n", "-2+4", "true"])
        .fails_with_code(125)
        .no_stdout()
        .stderr_contains("invalid");
}
//uu: "-2+4" is not a valid number: invalid digit found in string
//gnu: invalid adjustment `-2+4'
//Both message is fine

#[test]
#[cfg(unix)]
fn test_adjustment_accepts_leading_blanks() {
    new_ucmd!()
        .args(&["-n", " 3", "echo", "hi"])
        .succeeds()
        .stdout_only("hi\n");
    new_ucmd!()
        .args(&["-n", "3 ", "echo", "hi"])
        .fails_with_code(125);
    new_ucmd!()
        .args(&["-n", " ", "echo", "hi"])
        .fails_with_code(125);
}
