// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore getpriority setpriority

#[cfg(unix)]
use rstest::rstest;
#[cfg(windows)]
use uutests::new_ucmd;
#[cfg(unix)]
use uutests::util::TestScenario;
#[cfg(windows)]
use uutests::util::get_tests_binary;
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

#[rstest]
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
        .stderr_is("nice: \"\" is not an integer\n");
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

/// The nice values Cygwin reports for the six Windows priority classes.
#[cfg(windows)]
const CYGWIN_NICENESS_VALUES: [i32; 6] = [-20, -16, -8, 0, 8, 16];

/// The niceness `nice` reports for the current process.
#[cfg(windows)]
fn current_niceness() -> i32 {
    new_ucmd!()
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .expect("nice should print the current niceness")
}

#[test]
#[cfg(windows)]
fn test_get_current_niceness_windows() {
    let niceness = current_niceness();
    assert!(
        CYGWIN_NICENESS_VALUES.contains(&niceness),
        "{niceness} is not the niceness of a Windows priority class"
    );
}

#[test]
#[cfg(windows)]
fn test_nice_reports_the_priority_class_it_set_windows() {
    // `-n` adds to the current niceness, so read it first to ask for an
    // absolute value regardless of the class the test runner is at.
    let current = current_niceness();

    // Both sides of every boundary of Cygwin's table, with the niceness it
    // reports for that class. REALTIME is left out: it needs elevation.
    for (niceness, reported) in [
        (-19, -16),
        (-13, -16),
        (-12, -8),
        (-5, -8),
        (-4, 0),
        (3, 0),
        (4, 8),
        (11, 8),
        (12, 16),
        (19, 16),
    ] {
        new_ucmd!()
            .args(&[
                "-n",
                &(niceness - current).to_string(),
                get_tests_binary(),
                "nice",
            ])
            .succeeds()
            .stdout_is(format!("{reported}\n"));
    }
}

#[test]
#[cfg(windows)]
fn test_exit_status_of_command_windows() {
    new_ucmd!()
        .args(&["-n", "0", get_tests_binary(), "false"])
        .fails_with_code(1);
}

#[test]
#[cfg(windows)]
fn test_missing_command_windows() {
    new_ucmd!()
        .args(&["-n", "0", "this-command-does-not-exist"])
        .fails_with_code(127)
        .no_stdout();
}

/// A file that exists but is not executable yields 126, like unix.
#[test]
#[cfg(any(unix, windows))]
fn test_command_that_cannot_be_executed() {
    use std::path::MAIN_SEPARATOR;
    use uutests::util::TestScenario;
    use uutests::util_name;

    let ts = TestScenario::new(util_name!());
    ts.fixtures.touch("not_executable.txt");
    // The explicit path is needed: a bare filename is searched in PATH (not
    // the current directory) and would fail with 127 instead.
    let path = format!(".{MAIN_SEPARATOR}not_executable.txt");
    ts.ucmd().args(&["-n", "0", &path]).fails_with_code(126);
}
