// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore getpriority setpriority

#[cfg(unix)]
use rstest::rstest;
#[cfg(unix)]
use uutests::util::TestScenario;
#[cfg(unix)]
use uutests::{at_and_ucmd, new_ucmd, util_name};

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
    // A normal user is refused a negative niceness, which shows the value was
    // parsed; root or CAP_SYS_NICE really lowers it. The inner nice prints it.
    let ts = TestScenario::new(util_name!());
    let result = ts
        .ucmd()
        .args(&["--adj", "-20"])
        .arg(&ts.bin_path)
        .arg("nice")
        .succeeds();
    if result.stderr_str().is_empty() {
        let niceness: i32 = result.stdout_str().trim().parse().unwrap();
        assert!(niceness < 0, "niceness {niceness} was not lowered");
    } else {
        result.stderr_is("nice: warning: setpriority: Permission denied\n");
    }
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

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::not_found("no-such-command", 127, "No such file or directory")]
#[case::directory("./dir", 126, "Permission denied")]
#[cfg(unix)]
fn test_exec_error_has_no_os_error_suffix(
    #[case] command: &str,
    #[case] code: i32,
    #[case] error: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.arg(command)
        .fails_with_code(code)
        .stderr_only(format!("nice: '{command}': {error}\n"));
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
#[rstest]
#[case::sign_middle("-2+4")]
#[case::word("abc")]
#[case::decimal("1.5")]
#[case::double_dash("--")]
#[cfg(unix)]
fn test_adjustment_not_an_integer(#[case] value: &str) {
    new_ucmd!()
        .args(&["-n", value, "true"])
        .fails_with_code(125)
        .no_stdout()
        // deliberately use different error message with GNU
        .stderr_is(format!("nice: \"{value}\" is not an integer\n"));
}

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
