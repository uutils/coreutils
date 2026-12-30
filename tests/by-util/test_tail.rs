// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) abcdefghijklmnopqrstuvwxyz efghijklmnopqrstuvwxyz vwxyz emptyfile file siette ocho nueve diez MULT watchme nofile wxyz cdefghijkl hijklmnop retargeted fdinfo
// spell-checker:ignore (libs) kqueue ELOOP EISDIR FSIZE SIGXFSZ
// spell-checker:ignore (jargon) tailable untailable datasame runneradmin tmpi
// spell-checker:ignore (cmd) taskkill
// spell-checker:ignore nonblocking fdinfo dataother backpressure deviceold devicenew CLOEXEC WOULDBLOCK deviceregular

#![allow(
    clippy::unicode_not_nfc,
    clippy::cast_lossless,
    clippy::cast_possible_truncation
)]

use pretty_assertions::assert_eq;
use rand::distr::Alphanumeric;
use rstest::rstest;
#[cfg(all(not(target_os = "android"), not(target_os = "freebsd"), not(windows)))]
use rustix::process::{Pid, Signal, kill_process};
use std::char::from_digit;
use std::fs::File;
use std::io::Write;
use std::io::{Seek, SeekFrom};
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
use std::path::Path;
use std::process::Stdio;
use tail::chunks::BUFFER_SIZE as CHUNK_BUFFER_SIZE;
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
use tail::text;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::random::{AlphanumericNewline, RandomizedString};
#[cfg(unix)]
use uutests::unwrap_or_return;
use uutests::util::TestScenario;
#[cfg(unix)]
use uutests::util::expected_result;
#[cfg(unix)]
#[cfg(not(windows))]
use uutests::util::is_ci;
use uutests::util_name;

#[cfg(unix)]
fn wait_for_stdout(child: &mut uutests::util::UChild, expected: &str) -> bool {
    for _ in 0..500 {
        if child.stdout_all() == expected {
            return true;
        }
        child.delay(10);
    }
    child.stdout_all() == expected
}

#[cfg(all(unix, not(any(target_os = "fuchsia", target_os = "redox"))))]
fn write_pty_after_eof(controller: &mut File, data: &[u8]) {
    // End the initial read while keeping the device open, then deliver a partial line.
    controller.write_all(b"\x04").unwrap();
    controller.write_all(data).unwrap();
    controller.write_all(b"\x04").unwrap();
}

const FOOBAR_TXT: &str = "foobar.txt";
const FOOBAR_2_TXT: &str = "foobar2.txt";
const FOOBAR_WITH_NULL_TXT: &str = "foobar_with_null.txt";
#[allow(dead_code)]
const FOLLOW_NAME_TXT: &str = "follow_name.txt";
#[allow(dead_code)]
const FOLLOW_NAME_SHORT_EXP: &str = "follow_name_short.expected";
#[allow(dead_code)]
const FOLLOW_NAME_EXP: &str = "follow_name.expected";

#[cfg(target_vendor = "apple")]
const DEFAULT_SLEEP_INTERVAL_MILLIS: u64 = 1500;
#[cfg(not(target_vendor = "apple"))]
const DEFAULT_SLEEP_INTERVAL_MILLIS: u64 = 1000;

// The binary integer "10000000" is *not* a valid UTF-8 encoding
// of a character: https://en.wikipedia.org/wiki/UTF-8#Encoding
#[cfg(unix)]
const INVALID_UTF8: u8 = 0x80;
#[cfg(windows)]
const INVALID_UTF16: u16 = 0xD800;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
#[cfg(target_os = "linux")]
#[cfg(not(wasi_runner))]
fn test_tail_getrandom_eagain() {
    use std::process::Command;
    // `getrandom(2)` returns `EAGAIN` when the OS cannot provide random data immediately
    let Ok(out) = Command::new("strace")
        .args([
            "-o",
            "/dev/null",
            "-e",
            "inject=getrandom:error=EAGAIN",
            uutests::util::get_tests_binary(),
            "tail",
            "/dev/null",
        ])
        .output()
    else {
        return; // missing strace
    };
    assert!(out.status.success());
}

#[test]
fn test_stdin_default() {
    new_ucmd!()
        .pipe_in_fixture(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture("foobar_stdin_default.expected")
        .no_stderr();
}

#[test]
fn test_stdin_explicit() {
    new_ucmd!()
        .pipe_in_fixture(FOOBAR_TXT)
        .arg("-")
        .succeeds()
        .stdout_is_fixture("foobar_stdin_default.expected")
        .no_stderr();
}

#[test]
fn test_stdin_redirect_file() {
    // $ echo foo > f

    // $ tail < f
    // foo

    // $ tail -v < f
    // foo
    //

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("f", "foo");

    ts.ucmd()
        .set_stdin(File::open(at.plus("f")).unwrap())
        .succeeds()
        .stdout_is("foo");
    ts.ucmd()
        .set_stdin(File::open(at.plus("f")).unwrap())
        .arg("-v")
        .succeeds()
        .stdout_only("==> 'standard input' <==\nfoo");
}

#[test]
// FIXME: the -f test fails with: Assertion failed. Expected 'tail' to be running but exited with status=exit status: 0
#[ignore = "disabled until fixed"]
#[cfg(not(target_vendor = "apple"))] // FIXME: for currently not working platforms
fn test_stdin_redirect_file_follow() {
    // $ echo foo > f

    // $ tail -f < f
    // foo
    //

    let (at, mut ucmd) = at_and_ucmd!();

    at.write("f", "foo");

    let mut p = ucmd
        .arg("-f")
        .set_stdin(File::open(at.plus("f")).unwrap())
        .run_no_wait();

    p.make_assertion_with_delay(500).is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_only("foo");
}

#[test]
fn test_stdin_redirect_offset() {
    // Test following a file from the middle

    let (at, mut ucmd) = at_and_ucmd!();

    at.write("k", "1\n2\n");
    let mut fh = File::open(at.plus("k")).unwrap();
    fh.seek(SeekFrom::Start(2)).unwrap();

    ucmd.set_stdin(fh).succeeds().stdout_only("2\n");
}

// Runs `ucmd`, whose output is appended to `f`, and checks that it succeeds.
// Should tail not stop at the end of `f`, it is stopped once `f` grows past
// 1 MiB, long before the disk is full: by the file size cap on unix, and by
// watching the size of `f` where there is no such cap. With SIGXFSZ ignored,
// the cap fails writes instead of killing tail, which a coverage build would
// otherwise hit when writing its profile data on exit.
#[cfg(any(unix, windows))]
fn run_appending_to_input(at: &uutests::util::AtPath, ucmd: &mut uutests::util::UCommand) {
    const CAP: u64 = 1024 * 1024;
    #[cfg(unix)]
    ucmd.limit(rlimit::Resource::FSIZE, CAP, CAP)
        .ignore_sigxfsz();
    let mut child = ucmd.run_no_wait();
    while child.is_alive() {
        if at.metadata("f").len() > CAP {
            child.kill();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(
        at.metadata("f").len() <= CAP,
        "tail did not stop: f grew past {CAP} bytes"
    );
    child.wait().unwrap().success();
}

// `tail f >> f` must print what `f` held when tail started, and stop there
// rather than read back its own output, the header included. A file above
// one block takes the seeking path, a smaller one the streaming path.
#[uutests::wasi_ignore(NoRlimitSetrlimitSupport)]
#[rstest]
#[case::last_line_of_large_file(&["-n1"], true, Some("last\n"))]
#[case::last_line_of_large_file_after_header(&["-v", "-n1"], true, Some("==> f <==\nlast\n"))]
#[case::last_bytes_of_large_file_after_header(&["-v", "-c5"], true, Some("==> f <==\nlast\n"))]
#[case::large_file_from_start(&["-c+1"], true, None)]
#[case::small_file_from_second_line(&["-n+2"], false, Some("b\nc\n"))]
#[cfg(any(unix, windows))]
fn test_output_appended_to_input(
    #[case] args: &[&str],
    #[case] large: bool,
    #[case] expected_tail: Option<&str>,
) {
    use std::fs::OpenOptions;

    let (at, mut ucmd) = at_and_ucmd!();
    let content = if large {
        format!("{}\nlast\n", "x".repeat(100 * 1024))
    } else {
        "a\nb\nc\n".to_string()
    };
    // No expectation stands for the whole file.
    let expected_tail = expected_tail.unwrap_or(&content);
    at.write("f", &content);
    let out = OpenOptions::new().append(true).open(at.plus("f")).unwrap();

    run_appending_to_input(&at, ucmd.args(args).arg("f").set_stdout(out));
    assert_eq!(at.read("f"), format!("{content}{expected_tail}"));
}

// Same as above with `tail < f >> f`: standard input is the file as well.
#[uutests::wasi_ignore(NoRlimitSetrlimitSupport)]
#[test]
#[cfg(any(unix, windows))]
fn test_output_appended_to_stdin() {
    use std::fs::OpenOptions;

    let header = new_ucmd!()
        .args(&["-v", "-c1"])
        .pipe_in("")
        .succeeds()
        .stdout_move_str();
    let (at, mut ucmd) = at_and_ucmd!();
    let content = format!("{}\nlast\n", "x".repeat(100 * 1024));
    at.write("f", &content);
    let out = OpenOptions::new().append(true).open(at.plus("f")).unwrap();

    run_appending_to_input(
        &at,
        ucmd.args(&["-v", "-c+1"])
            .set_stdin(File::open(at.plus("f")).unwrap())
            .set_stdout(out),
    );
    assert_eq!(at.read("f"), format!("{content}{header}{content}"));
}

#[test]
fn test_stdin_redirect_offset2() {
    // like test_stdin_redirect_offset but with multiple files

    let (at, mut ucmd) = at_and_ucmd!();

    at.write("k", "1\n2\n");
    at.write("l", "3\n4\n");
    at.write("m", "5\n6\n");
    let mut fh = File::open(at.plus("k")).unwrap();
    fh.seek(SeekFrom::Start(2)).unwrap();

    ucmd.set_stdin(fh)
        .args(&["k", "-", "l", "m"])
        .succeeds()
        .stdout_only(
            "==> k <==\n1\n2\n\n==> 'standard input' <==\n2\n\n==> l <==\n3\n4\n\n==> m <==\n5\n6\n",
        );
}

#[test]
#[cfg(unix)]
fn test_stdin_redirect_advances_shared_offset() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("small", "a\nb\nc\n");
    // Larger than a block, so tail seeks from the end instead of reading it all.
    at.write("big", &"x\n".repeat(100_000));

    for name in ["small", "big"] {
        let mut fh = File::open(at.plus(name)).unwrap();
        ts.ucmd()
            .args(&["-n", "1"])
            .set_stdin(fh.try_clone().unwrap())
            .succeeds();
        let len = at.metadata(name).len();
        assert_eq!(fh.stream_position().unwrap(), len, "{name}");
    }
}

#[test]
fn test_nc_0_wo_follow() {
    // verify that -[nc]0 without -f, exit without reading

    let ts = TestScenario::new(util_name!());
    ts.ucmd().args(&["-n0", "missing"]).succeeds().no_output();
    ts.ucmd().args(&["-c0", "missing"]).succeeds().no_output();
}

#[test]
fn test_zero_bytes_with_suffix() {
    // "0K" must be 0 bytes, not 1KiB (bare suffix parses as 1)
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(&["-c0K"])
        .pipe_in("qwerty")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
    ts.ucmd()
        .args(&["-c00K"])
        .pipe_in("qwerty")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
    ts.ucmd()
        .args(&["-c+0K"])
        .pipe_in("qwerty")
        .succeeds()
        .stdout_is("qwerty");
}

#[test]
#[cfg(all(unix, not(target_os = "freebsd")))]
fn test_nc_0_wo_follow2() {
    use std::os::unix::fs::PermissionsExt;
    // verify that -[nc]0 without -f, exit without reading

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.make_file("unreadable")
        .set_permissions(PermissionsExt::from_mode(0o000))
        .unwrap();

    ts.ucmd()
        .args(&["-n0", "unreadable"])
        .succeeds()
        .no_output();
    ts.ucmd()
        .args(&["-c0", "unreadable"])
        .succeeds()
        .no_output();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_n0_with_follow() {
    let (at, mut ucmd) = at_and_ucmd!();
    let test_file = "test.txt";
    // Create file with multiple lines
    at.write(test_file, "line1\nline2\nline3\n");

    let mut child = ucmd.arg("-n0").arg("-f").arg(test_file).run_no_wait();
    child.make_assertion_with_delay(500).is_alive();

    // Append a new line
    at.append(test_file, "new\n");

    // Should only print the newly appended line
    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .with_current_output()
        .stdout_only("new\n");
    child.kill();
}

// TODO: Add similar test for windows
#[test]
#[cfg(unix)]
fn test_permission_denied() {
    use std::os::unix::fs::PermissionsExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.make_file("unreadable")
        .set_permissions(PermissionsExt::from_mode(0o000))
        .unwrap();

    let cmd = ts.ucmd().arg("unreadable").fails_with_code(1);
    cmd.no_stdout();

    if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        cmd.stderr_contains("tail: cannot open 'unreadable' for reading:");
    } else {
        cmd.stderr_is("tail: cannot open 'unreadable' for reading: Permission denied\n");
    }
}

// TODO: Add similar test for windows
#[test]
#[cfg(unix)]
fn test_permission_denied_multiple() {
    use std::os::unix::fs::PermissionsExt;

    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file1");
    at.touch("file2");

    at.make_file("unreadable")
        .set_permissions(PermissionsExt::from_mode(0o000))
        .unwrap();

    let cmd = ucmd
        .args(&["file1", "unreadable", "file2"])
        .fails_with_code(1);
    cmd.stdout_is("==> file1 <==\n\n==> file2 <==\n");

    if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        cmd.stderr_contains("tail: cannot open 'unreadable' for reading:");
    } else {
        cmd.stderr_is("tail: cannot open 'unreadable' for reading: Permission denied\n");
    }
}

#[test]
fn test_numeric_looking_file_names_are_kept_verbatim() {
    // File names such as "007" or "1e3" must not be reformatted as numbers
    // in error messages.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("2.50");
    ucmd.args(&["007", "1e3", "2.50"])
        .fails_with_code(1)
        .stdout_is("==> 2.50 <==\n")
        .stderr_is(
            "tail: cannot open '007' for reading: No such file or directory\n\
             tail: cannot open '1e3' for reading: No such file or directory\n\
             tail: error reading '2.50': Is a directory\n",
        );
}

#[test]
fn test_follow_redirect_stdin_name_retry() {
    // $ touch f && tail -F - < f
    // tail: cannot follow '-' by name
    // NOTE: Not sure why GNU's tail doesn't just follow `f` in this case.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("f");

    let mut args = vec!["-F", "-"];
    for _ in 0..2 {
        ts.ucmd()
            .set_stdin(File::open(at.plus("f")).unwrap())
            .args(&args)
            .fails_with_code(1)
            .no_stdout()
            .stderr_is("tail: cannot follow '-' by name\n");
        args.pop();
    }
}

#[test]
#[cfg(all(
    any(not(target_vendor = "apple"), wasi_runner),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_stdin_redirect_dir() {
    // $ mkdir dir
    // $ tail < dir, $ tail - < dir
    // tail: error reading 'standard input': Is a directory

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");

    let expected = if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        "tail: Is a directory\n"
    } else {
        "tail: error reading 'standard input': Is a directory\n"
    };

    ts.ucmd()
        .set_stdin(File::open(at.plus("dir")).unwrap())
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(expected);
    ts.ucmd()
        .set_stdin(File::open(at.plus("dir")).unwrap())
        .arg("-")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(expected);
}

// On macOS path.is_dir() can be false for directories if it was a redirect,
// e.g. `$ tail < DIR. The library feature to detect the
// std::io::ErrorKind::IsADirectory isn't stable so we currently show the a wrong
// error message.
// FIXME: If `std::io::ErrorKind::IsADirectory` becomes stable or macos handles
//  redirected directories like linux show the correct message like in
//  `test_stdin_redirect_dir`
#[test]
#[cfg(all(target_vendor = "apple", not(wasi_runner)))]
fn test_stdin_redirect_dir_when_target_os_is_macos() {
    // $ mkdir dir
    // $ tail < dir, $ tail - < dir
    // tail: error reading 'standard input': Is a directory

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");

    ts.ucmd()
        .set_stdin(File::open(at.plus("dir")).unwrap())
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: cannot open 'standard input' for reading: No such file or directory\n");
    ts.ucmd()
        .set_stdin(File::open(at.plus("dir")).unwrap())
        .arg("-")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: cannot open 'standard input' for reading: No such file or directory\n");
}

#[test]
#[cfg(unix)]
fn test_stdin_via_script_redirection_and_pipe() {
    // $ touch file.txt
    // $ echo line1 > file.txt
    // $ echo line2 >> file.txt
    // $ chmod +x test.sh
    // $ ./test.sh < file.txt
    // line1
    // line2
    // $ cat file.txt | ./test.sh
    // line1
    // line2
    use std::os::unix::fs::PermissionsExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let data = "line1\nline2\n";

    at.write("file.txt", data);

    let mut script = at.make_file("test.sh");
    writeln!(script, "#!/usr/bin/env sh").unwrap();
    writeln!(script, "tail").unwrap();
    script
        .set_permissions(PermissionsExt::from_mode(0o755))
        .unwrap();

    drop(script); // close the file handle to ensure file is not busy

    // test with redirection
    scene
        .cmd("sh")
        .current_dir(at.plus(""))
        .arg("-c")
        .arg("./test.sh < file.txt")
        .succeeds()
        .stdout_only(data);

    // test with pipe
    scene
        .cmd("sh")
        .current_dir(at.plus(""))
        .arg("-c")
        .arg("cat file.txt | ./test.sh")
        .succeeds()
        .stdout_only(data);
}

#[test]
fn test_follow_stdin_descriptor() {
    let ts = TestScenario::new(util_name!());

    let mut args = vec!["-f", "-"];
    for _ in 0..2 {
        let mut p = ts
            .ucmd()
            .set_stdin(Stdio::piped())
            .args(&args)
            .run_no_wait();
        p.make_assertion_with_delay(500).is_alive();
        p.kill().make_assertion().with_all_output().no_output();

        args.pop();
    }
}

#[test]
fn test_follow_stdin_name_retry() {
    // $ tail -F -
    // tail: cannot follow '-' by name
    let mut args = vec!["-F", "-"];
    for _ in 0..2 {
        new_ucmd!()
            .args(&args)
            .fails_with_code(1)
            .no_stdout()
            .stderr_is("tail: cannot follow '-' by name\n");
        args.pop();
    }
}

#[test]
fn test_follow_bad_fd() {
    // Provoke a "bad file descriptor" error by closing the fd
    // Test following stdin

    // `$ tail -f <&-` OR `$ tail -f - <&-`
    // tail: cannot fstat 'standard input': Bad file descriptor
    // tail: error reading 'standard input': Bad file descriptor
    // tail: no files remaining
    // tail: -: Bad file descriptor
    //
    // $ `tail <&-`
    // tail: cannot fstat 'standard input': Bad file descriptor
    // tail: -: Bad file descriptor

    // WONT-FIX:
    // see also: https://github.com/uutils/coreutils/issues/2873
}

#[test]
fn test_single_default() {
    new_ucmd!()
        .arg(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture("foobar_single_default.expected");
}

#[test]
fn test_n_greater_than_number_of_lines() {
    new_ucmd!()
        .arg("-n")
        .arg("99999999")
        .arg(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture(FOOBAR_TXT);
}

#[test]
fn test_null_default() {
    new_ucmd!()
        .arg("-z")
        .arg(FOOBAR_WITH_NULL_TXT)
        .succeeds()
        .stdout_is_fixture("foobar_with_null_default.expected");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_follow_single() {
    let (at, mut ucmd) = at_and_ucmd!();

    let mut child = ucmd.arg("-f").arg(FOOBAR_TXT).run_no_wait();

    let expected_fixture = "foobar_single_default.expected";

    child
        .make_assertion_with_delay(200)
        .is_alive()
        .with_current_output()
        .stdout_only_fixture(expected_fixture);

    // We write in a temporary copy of foobar.txt
    let expected = "line1\nline2\n";
    at.append(FOOBAR_TXT, expected);

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected);
}

#[test]
#[cfg(wasi_runner)]
fn test_follow_file_unsupported() {
    new_ucmd!()
        .arg("-f")
        .arg(FOOBAR_TXT)
        .fails_with_code(1)
        .stdout_is_fixture("foobar_single_default.expected")
        .stderr_is("tail: follow mode is not supported on this platform\n");
}

/// Test for following when bytes are written that are not valid UTF-8.
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(not(windows))] // FIXME: test times out
fn test_follow_non_utf8_bytes() {
    // Tail the test file and start following it.
    let (at, mut ucmd) = at_and_ucmd!();
    let mut child = ucmd.arg("-f").arg(FOOBAR_TXT).run_no_wait();

    child
        .make_assertion_with_delay(500)
        .is_alive()
        .with_current_output()
        .stdout_only_fixture("foobar_single_default.expected");

    // Now append some bytes that are not valid UTF-8.
    //
    // We also write the newline character because our implementation
    // of `tail` is attempting to read a line of input, so the
    // presence of a newline character will force the `follow()`
    // function to conclude reading input bytes and start writing them
    // to output. The newline character is not fundamental to this
    // test, it is just a requirement of the current implementation.
    let expected = [INVALID_UTF8, b'\n'];
    at.append_bytes(FOOBAR_TXT, &expected);

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .with_current_output()
        .stdout_only_bytes(expected);

    child.make_assertion().is_alive();
    child.kill();
}

#[test]
#[cfg(unix)]
fn test_permission_denied_is_not_reported_as_not_found() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    if rustix::process::geteuid().is_root() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("noexec");
    at.touch("noexec/file");

    let dir = at.plus("noexec");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).unwrap();

    ucmd.arg("noexec/file")
        .fails()
        .stderr_contains("Permission denied");

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_follow_multiple() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut child = ucmd
        .arg("-f")
        .arg(FOOBAR_TXT)
        .arg(FOOBAR_2_TXT)
        .run_no_wait();

    child
        .make_assertion_with_delay(500)
        .is_alive()
        .with_current_output()
        .stdout_only_fixture("foobar_follow_multiple.expected");

    let first_append = "trois\n";
    at.append(FOOBAR_2_TXT, first_append);

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .with_current_output()
        .stdout_only(first_append);

    let second_append = "twenty\nthirty\n";
    at.append(FOOBAR_TXT, second_append);

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .with_current_output()
        .stdout_only_fixture("foobar_follow_multiple_appended.expected");

    child.make_assertion().is_alive();
    child.kill();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_follow_name_multiple() {
    // spell-checker:disable-next-line
    for argument in ["--follow=name", "--follo=nam", "--f=n"] {
        let (at, mut ucmd) = at_and_ucmd!();
        let mut child = ucmd
            .arg(argument)
            .arg(FOOBAR_TXT)
            .arg(FOOBAR_2_TXT)
            .run_no_wait();

        #[cfg(target_os = "linux")]
        let delay = 100;
        #[cfg(target_vendor = "apple")]
        let delay = 2000;
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        let delay = 1000;

        child
            .make_assertion_with_delay(delay)
            .is_alive()
            .with_all_output()
            .stdout_only_fixture("foobar_follow_multiple.expected");

        let first_append = "trois\n";
        at.append(FOOBAR_2_TXT, first_append);

        child
            .make_assertion_with_delay(delay)
            .with_current_output()
            .stdout_only(first_append);

        let second_append = "twenty\nthirty\n";
        at.append(FOOBAR_TXT, second_append);

        child
            .make_assertion_with_delay(delay)
            .with_current_output()
            .stdout_only_fixture("foobar_follow_multiple_appended.expected");

        child.make_assertion().is_alive();
        child.kill();
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_follow_multiple_untailable() {
    // $ tail -f DIR1 DIR2
    // ==> DIR1 <==
    // tail: error reading 'DIR1': Is a directory
    // tail: DIR1: cannot follow end of this type of file; giving up on this name
    //
    // ==> DIR2 <==
    // tail: error reading 'DIR2': Is a directory
    // tail: DIR2: cannot follow end of this type of file; giving up on this name
    // tail: no files remaining

    let expected_stdout = "==> DIR1 <==\n\n==> DIR2 <==\n";
    let expected_stderr = "tail: error reading 'DIR1': Is a directory\n\
        tail: DIR1: cannot follow end of this type of file; giving up on this name\n\
        tail: error reading 'DIR2': Is a directory\n\
        tail: DIR2: cannot follow end of this type of file; giving up on this name\n\
        tail: no files remaining\n";

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("DIR1");
    at.mkdir("DIR2");
    ucmd.arg("-f")
        .arg("DIR1")
        .arg("DIR2")
        .fails_with_code(1)
        .stderr_is(expected_stderr)
        .stdout_is(expected_stdout);
}

#[test]
fn test_follow_stdin_pipe() {
    new_ucmd!()
        .arg("-f")
        .pipe_in_fixture(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture("follow_stdin.expected")
        .no_stderr();
}

#[test]
#[cfg(not(windows))] // FIXME: for currently not working platforms
fn test_follow_invalid_pid() {
    let wasm = std::env::var("UUTESTS_WASM_RUNNER").is_ok();
    let negative_pid_error = if wasm {
        "tail: invalid PID: '-1234': invalid digit found in string\n"
    } else {
        "tail: invalid PID: '-1234'\n"
    };

    new_ucmd!()
        .args(&["-f", "--pid=-1234"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(negative_pid_error);
    new_ucmd!()
        .args(&["-f", "--pid=abc"])
        .fails()
        .no_stdout()
        .stderr_is("tail: invalid PID: 'abc': invalid digit found in string\n");

    let max_pid = if wasm {
        (u128::from(u64::MAX) + 1).to_string()
    } else {
        (i64::from(i32::MAX) + 1).to_string()
    };
    new_ucmd!()
        .args(&["-f", "--pid", &max_pid])
        .fails()
        .no_stdout()
        .stderr_is(format!(
            "tail: invalid PID: '{max_pid}': number too large to fit in target type\n"
        ));
}

// FixME: test PASSES for usual windows builds, but fails for coverage testing builds (likely related to the specific RUSTFLAGS '-Zpanic_abort_tests -Cpanic=abort') // spell-checker:disable-line
// FIXME: FreeBSD: See issue https://github.com/uutils/coreutils/issues/4306
//        Fails intermittently in the CI, but couldn't reproduce the failure locally.
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_with_pid() {
    use std::process::Command;

    let (at, mut ucmd) = at_and_ucmd!();

    // A process that just waits; with stdin detached, so it can't read from
    // whatever feeds the test runner (on CI, the rest of the job script).
    let mut dummy = Command::new("sleep")
        .arg("100000")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let pid = dummy.id();

    // A short sleep interval makes tail check the pid well within the delay
    // below, so it is gone before the last append arrives.
    let mut child = ucmd
        .arg("-f")
        .arg("-s.1")
        .arg(format!("--pid={pid}"))
        .arg(FOOBAR_TXT)
        .arg(FOOBAR_2_TXT)
        .run_no_wait();

    child
        .make_assertion_with_delay(500)
        .is_alive()
        .with_current_output()
        .stdout_only_fixture("foobar_follow_multiple.expected");

    let first_append = "trois\n";
    at.append(FOOBAR_2_TXT, first_append);

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .with_current_output()
        .stdout_only(first_append);

    let second_append = "twenty\nthirty\n";
    at.append(FOOBAR_TXT, second_append);

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .is_alive()
        .with_current_output()
        .stdout_only_fixture("foobar_follow_multiple_appended.expected");

    // kill the dummy process and give tail time to notice this
    kill_process(
        Pid::from_raw(i32::try_from(pid).unwrap()).unwrap(),
        Signal::USR1,
    )
    .unwrap();
    let _ = dummy.wait();

    child.delay(DEFAULT_SLEEP_INTERVAL_MILLIS);

    let third_append = "should\nbe\nignored\n";
    at.append(FOOBAR_TXT, third_append);

    child.wait().unwrap().no_output().success();
}

#[test]
fn test_single_big_args() {
    const FILE: &str = "single_big_args.txt";
    const EXPECTED_FILE: &str = "single_big_args_expected.txt";
    const LINES: usize = 1_000_000;
    const N_ARG: usize = 100_000;

    let (at, mut ucmd) = at_and_ucmd!();

    let mut big_input = at.make_file(FILE);
    for i in 0..LINES {
        writeln!(big_input, "Line {i}").expect("Could not write to FILE");
    }
    big_input.flush().expect("Could not flush FILE");

    let mut big_expected = at.make_file(EXPECTED_FILE);
    for i in (LINES - N_ARG)..LINES {
        writeln!(big_expected, "Line {i}").expect("Could not write to EXPECTED_FILE");
    }
    big_expected.flush().expect("Could not flush EXPECTED_FILE");

    ucmd.arg(FILE).arg("-n").arg(format!("{N_ARG}")).succeeds();
    // .stdout_is(at.read(EXPECTED_FILE));
}

#[test]
fn test_bytes_single() {
    new_ucmd!()
        .arg("-c")
        .arg("10")
        .arg(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture("foobar_bytes_single.expected");
}

#[test]
fn test_bytes_stdin() {
    new_ucmd!()
        .pipe_in_fixture(FOOBAR_TXT)
        .arg("-c")
        .arg("13")
        .succeeds()
        .stdout_is_fixture("foobar_bytes_stdin.expected")
        .no_stderr();
}

#[test]
fn test_bytes_big() {
    const FILE: &str = "test_bytes_big.txt";
    const EXPECTED_FILE: &str = "test_bytes_big_expected.txt";
    const BYTES: usize = 1_000_000;
    const N_ARG: usize = 100_000;

    let (at, mut ucmd) = at_and_ucmd!();

    let mut big_input = at.make_file(FILE);
    for i in 0..BYTES {
        let digit = from_digit((i % 10) as u32, 10).unwrap();
        write!(big_input, "{digit}").expect("Could not write to FILE");
    }
    big_input.flush().expect("Could not flush FILE");

    let mut big_expected = at.make_file(EXPECTED_FILE);
    for i in (BYTES - N_ARG)..BYTES {
        let digit = from_digit((i % 10) as u32, 10).unwrap();
        write!(big_expected, "{digit}").expect("Could not write to EXPECTED_FILE");
    }
    big_expected.flush().expect("Could not flush EXPECTED_FILE");

    let result = ucmd
        .arg(FILE)
        .arg("-c")
        .arg(format!("{N_ARG}"))
        .succeeds()
        .stdout_move_str();
    let expected = at.read(EXPECTED_FILE);

    assert_eq!(result.len(), expected.len());
    for (actual_char, expected_char) in result.chars().zip(expected.chars()) {
        assert_eq!(actual_char, expected_char);
    }
}

#[test]
fn test_lines_with_size_suffix() {
    const FILE: &str = "test_lines_with_size_suffix.txt";
    const EXPECTED_FILE: &str = "test_lines_with_size_suffix_expected.txt";
    const LINES: usize = 3_000;
    const N_ARG: usize = 2 * 1024;

    let (at, mut ucmd) = at_and_ucmd!();

    let mut big_input = at.make_file(FILE);
    for i in 0..LINES {
        writeln!(big_input, "Line {i}").expect("Could not write to FILE");
    }
    big_input.flush().expect("Could not flush FILE");

    let mut big_expected = at.make_file(EXPECTED_FILE);
    for i in (LINES - N_ARG)..LINES {
        writeln!(big_expected, "Line {i}").expect("Could not write to EXPECTED_FILE");
    }
    big_expected.flush().expect("Could not flush EXPECTED_FILE");

    ucmd.arg(FILE)
        .arg("-n")
        .arg("2K")
        .succeeds()
        .stdout_is_fixture(EXPECTED_FILE);
}

#[test]
fn test_lines_file_size_multiple_of_block_size() {
    // Files of exactly one and two 64 KiB blocks.
    for size in [65_536, 131_072] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("f", &"y\n".repeat(size / 2));
        ucmd.args(&["-n", "1", "f"]).succeeds().stdout_only("y\n");
    }
}

#[test]
fn test_lines_reach_into_first_block() {
    // 8192 lines of 16 bytes each: a file of exactly two 64 KiB blocks.
    const LINES: usize = 8192;
    let lines: Vec<String> = (0..LINES).map(|i| format!("{i:015}\n")).collect();
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("f", &lines.concat());
    for n in [5000, LINES, LINES + 1] {
        scene
            .ucmd()
            .args(&["-n", &n.to_string(), "f"])
            .succeeds()
            .stdout_only(lines[LINES.saturating_sub(n)..].concat());
    }
}

#[test]
fn test_multiple_input_files() {
    new_ucmd!()
        .arg(FOOBAR_TXT)
        .arg(FOOBAR_2_TXT)
        .succeeds()
        .no_stderr()
        .stdout_is_fixture("foobar_follow_multiple.expected");
}

#[test]
fn test_multiple_input_files_missing() {
    new_ucmd!()
        .arg(FOOBAR_TXT)
        .arg("missing1")
        .arg(FOOBAR_2_TXT)
        .arg("missing2")
        .fails()
        .stdout_is_fixture("foobar_follow_multiple.expected")
        .stderr_is(
            "tail: cannot open 'missing1' for reading: No such file or directory\n\
                tail: cannot open 'missing2' for reading: No such file or directory\n",
        );
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_follow_missing() {
    // Ensure that --follow=name does not imply --retry.
    // Ensure that --follow={descriptor,name} (without --retry) does *not wait* for the
    // file to appear.
    for follow_mode in &["--follow=descriptor", "--follow=name", "--fo=d", "--fo=n"] {
        new_ucmd!()
            .arg(follow_mode)
            .arg("missing")
            .fails_with_code(1)
            .no_stdout()
            .stderr_is(
                "tail: cannot open 'missing' for reading: No such file or directory\n\
                    tail: no files remaining\n",
            );
    }
}

#[test]
fn test_follow_name_stdin() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("FILE1");
    at.touch("FILE2");
    ts.ucmd()
        .arg("--follow=name")
        .arg("-")
        .fails_with_code(1)
        .stderr_is("tail: cannot follow '-' by name\n");
    ts.ucmd()
        .arg("--follow=name")
        .arg("FILE1")
        .arg("-")
        .arg("FILE2")
        .fails_with_code(1)
        .stderr_is("tail: cannot follow '-' by name\n");
}

#[test]
fn test_multiple_input_files_with_suppressed_headers() {
    new_ucmd!()
        .arg(FOOBAR_TXT)
        .arg(FOOBAR_2_TXT)
        .arg("-q")
        .succeeds()
        .stdout_is_fixture("foobar_multiple_quiet.expected");
}

#[test]
fn test_multiple_input_quiet_flag_overrides_verbose_flag_for_suppressing_headers() {
    new_ucmd!()
        .arg(FOOBAR_TXT)
        .arg(FOOBAR_2_TXT)
        .arg("-v")
        .arg("-q")
        .succeeds()
        .stdout_is_fixture("foobar_multiple_quiet.expected");
}

#[test]
fn test_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("DIR");
    ucmd.arg("DIR")
        .fails_with_code(1)
        .stderr_is("tail: error reading 'DIR': Is a directory\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_dir_follow() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("DIR");
    for mode in &["--follow=descriptor", "--follow=name"] {
        ts.ucmd()
            .arg(mode)
            .arg("DIR")
            .fails_with_code(1)
            .no_stdout()
            .stderr_is(
                "tail: error reading 'DIR': Is a directory\n\
                    tail: DIR: cannot follow end of this type of file; giving up on this name\n\
                    tail: no files remaining\n",
            );
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_dir_follow_retry() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("DIR");
    ts.ucmd()
        .arg("--follow=descriptor")
        .arg("--retry")
        .arg("DIR")
        .fails_with_code(1)
        .stderr_is(
            "tail: warning: --retry only effective for the initial open\n\
                tail: error reading 'DIR': Is a directory\n\
                tail: DIR: cannot follow end of this type of file\n\
                tail: no files remaining\n",
        );
}

#[test]
fn test_negative_indexing() {
    let positive_lines_index = new_ucmd!().arg("-n").arg("5").arg(FOOBAR_TXT).succeeds();

    let negative_lines_index = new_ucmd!().arg("-n").arg("-5").arg(FOOBAR_TXT).succeeds();

    let positive_bytes_index = new_ucmd!().arg("-c").arg("20").arg(FOOBAR_TXT).succeeds();

    let negative_bytes_index = new_ucmd!().arg("-c").arg("-20").arg(FOOBAR_TXT).succeeds();

    assert_eq!(positive_lines_index.stdout(), negative_lines_index.stdout());
    assert_eq!(positive_bytes_index.stdout(), negative_bytes_index.stdout());
}

#[test]
fn test_sleep_interval() {
    new_ucmd!().arg("-s").arg("10").arg(FOOBAR_TXT).succeeds();
    new_ucmd!().arg("-s").arg(".1").arg(FOOBAR_TXT).succeeds();
    new_ucmd!().arg("-s.1").arg(FOOBAR_TXT).succeeds();
    new_ucmd!().arg("-s").arg("-1").arg(FOOBAR_TXT).fails();
    new_ucmd!()
        .arg("-s")
        .arg("1..1")
        .arg(FOOBAR_TXT)
        .fails_with_code(1)
        .stderr_contains("invalid number of seconds: '1..1'");
}

/// Test for reading all but the first NUM bytes: `tail -c +3`.
#[test]
fn test_positive_bytes() {
    new_ucmd!()
        .args(&["-c", "+3"])
        .pipe_in("abcde")
        .succeeds()
        .stdout_is("cde");
}

/// Test for reading all bytes, specified by `tail -c +0`.
#[test]
fn test_positive_zero_bytes() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(&["-c", "+0"])
        .pipe_in("abcde")
        .succeeds()
        .stdout_is("abcde");
    ts.ucmd()
        .args(&["-c", "0"])
        .pipe_in("abcde")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
}

/// Test for reading all but the first NUM lines: `tail -n +3`.
#[test]
fn test_positive_lines() {
    new_ucmd!()
        .args(&["-n", "+3"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_is("c\nd\ne\n");
}

/// Test for reading all but the first NUM lines of a file: `tail -n +3 infile`.
#[test]
fn test_positive_lines_file() {
    new_ucmd!()
        .args(&["-n", "+7", "foobar.txt"])
        .succeeds()
        .stdout_is(
            "siette
ocho
nueve
diez
once
",
        );
}

/// Test for reading all but the first NUM bytes of a file: `tail -c +3 infile`.
#[test]
fn test_positive_bytes_file() {
    new_ucmd!()
        .args(&["-c", "+42", "foobar.txt"])
        .succeeds()
        .stdout_is(
            "ho
nueve
diez
once
",
        );
}

/// Test for reading all but the first NUM lines: `tail -3`.
#[test]
fn test_obsolete_syntax_positive_lines() {
    new_ucmd!()
        .args(&["-3"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_is("c\nd\ne\n");
}

/// Test for reading all but the first NUM lines: `tail -n -10`.
#[test]
fn test_small_file() {
    new_ucmd!()
        .args(&["-n -10"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_is("a\nb\nc\nd\ne\n");
}

/// Test for reading all but the first NUM lines: `tail -10`.
#[test]
fn test_obsolete_syntax_small_file() {
    new_ucmd!()
        .args(&["-10"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_is("a\nb\nc\nd\ne\n");
}

/// Test for obsolete syntax `tail -0 FILE`: print nothing and exit cleanly.
#[test]
fn test_obsolete_syntax_zero_lines_file() {
    new_ucmd!()
        .args(&["-0", "foobar.txt"])
        .succeeds()
        .no_output();
}

/// Test for obsolete syntax `tail +0`: like `+1`, print the whole input.
#[test]
fn test_obsolete_syntax_positive_zero_lines() {
    for arg in ["+0", "+00", "+0l"] {
        new_ucmd!()
            .args(&[arg])
            .pipe_in("a\nb\nc\nd\ne\n")
            .succeeds()
            .no_stderr()
            .stdout_is("a\nb\nc\nd\ne\n");
    }
}

/// Test for obsolete syntax `tail +0c`: like `+1c`, print the whole input.
#[test]
fn test_obsolete_syntax_positive_zero_bytes() {
    new_ucmd!()
        .args(&["+0c"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .no_stderr()
        .stdout_is("a\nb\nc\nd\ne\n");
}

/// Test for reading all lines, specified by `tail -n +0`.
#[test]
fn test_positive_zero_lines() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(&["-n", "+0"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .succeeds()
        .stdout_is("a\nb\nc\nd\ne\n");
    ts.ucmd()
        .args(&["-n", "0"])
        .pipe_in("a\nb\nc\nd\ne\n")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
}

#[test]
fn test_invalid_num() {
    new_ucmd!()
        .args(&["-c", "1024R", "emptyfile.txt"])
        .fails()
        .stderr_str()
        .starts_with("tail: invalid number of bytes: '1024R'");
    new_ucmd!()
        .args(&["-n", "1024R", "emptyfile.txt"])
        .fails()
        .stderr_str()
        .starts_with("tail: invalid number of lines: '1024R'");
    // 1Y overflows to u64::MAX (like GNU tail 9.9.x), so it succeeds
    new_ucmd!()
        .args(&["-c", "1Y"])
        .pipe_in("x")
        .succeeds()
        .stdout_is("x");
    new_ucmd!()
        .args(&["-n", "1Y"])
        .pipe_in("x\n")
        .succeeds()
        .stdout_is("x\n");
    new_ucmd!()
        .args(&["-c", "-³"])
        .fails()
        .stderr_str()
        .starts_with("tail: invalid number of bytes: '³'");
}

#[test]
fn test_lowercase_multiplier_suffixes_rejected() {
    // GNU accepts a lowercase suffix only for "k" and "m"; every other
    // multiplier must be uppercase. "b" is bare-only (no B/iB/D form).
    for suffix in ["g", "t", "p", "e", "z", "y", "r", "q"] {
        new_ucmd!()
            .args(&["-c", &format!("2{suffix}")])
            .fails()
            .stderr_str()
            .starts_with(&format!("tail: invalid number of bytes: '2{suffix}'"));
        new_ucmd!()
            .args(&["-n", &format!("2{suffix}")])
            .fails()
            .stderr_str()
            .starts_with(&format!("tail: invalid number of lines: '2{suffix}'"));
    }
}

// GNU parses every -c/-n value, not just the one that survives the
// override, and reports the first invalid one in argument order.
#[rstest]
#[case("--bytes", "1,2", "--lines", "2", "invalid number of bytes")]
#[case("-n", "1-3", "-c", "5", "invalid number of lines")]
#[case("--bytes", "1,2", "--bytes", "3", "invalid number of bytes")]
#[case("-n", "1-3", "-c", "1,2", "invalid number of lines")]
fn test_every_count_is_validated_even_when_overridden(
    #[case] first_flag: &str,
    #[case] first_value: &str,
    #[case] second_flag: &str,
    #[case] second_value: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .args(&[first_flag, first_value, second_flag, second_value])
        .fails_with_code(1)
        .stderr_contains(expected);
}

#[test]
fn test_last_count_wins_when_both_are_valid() {
    let input = "abcdefghij\n";
    new_ucmd!()
        .args(&["-c", "5", "-n", "2"])
        .pipe_in(input)
        .succeeds()
        .stdout_is(input);
    new_ucmd!()
        .args(&["-n", "2", "-c", "5"])
        .pipe_in(input)
        .succeeds()
        .stdout_is("ghij\n");
    new_ucmd!()
        .args(&["-c5", "-c7"])
        .pipe_in(input)
        .succeeds()
        .stdout_is("efghij\n");
}

#[test]
fn test_accepted_multiplier_suffixes() {
    for suffix in [
        "b", "k", "m", "K", "M", "G", "T", "P", "E", "Z", "Y", "R", "Q", "kB", "KiB", "kD", "MiB",
        "GB",
    ] {
        new_ucmd!()
            .args(&["-c", &format!("1{suffix}")])
            .pipe_in("x")
            .ignore_stdin_write_error()
            .succeeds();
    }
}

#[test]
fn test_oversized_num() {
    const BIG: &str = "99999999999999999999999999999";
    const DATA: &str = "abcd";
    // -c <big> and -n <big>: output all (request more than available)
    new_ucmd!()
        .args(&["-c", BIG])
        .pipe_in(DATA)
        .succeeds()
        .stdout_is(DATA);
    new_ucmd!()
        .args(&["-n", BIG])
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_is("a\nb\n");
    // +<big>: skip beyond input (empty output)
    new_ucmd!()
        .args(&["-c", &format!("+{BIG}")])
        .pipe_in(DATA)
        .succeeds()
        .no_stdout();
    new_ucmd!()
        .args(&["-n", &format!("+{BIG}")])
        .pipe_in("a\nb\n")
        .succeeds()
        .no_stdout();
    // Obsolete syntax
    new_ucmd!()
        .arg(format!("+{BIG}c"))
        .pipe_in(DATA)
        .succeeds()
        .no_stdout();
    new_ucmd!()
        .arg(format!("-{BIG}c"))
        .pipe_in(DATA)
        .succeeds()
        .stdout_is(DATA);
}

// `tail -c +N` on a seekable file larger than the block size seeks to byte
// `N-1`. An offset past the largest seekable position must not abort the
// process; it should behave like a start beyond the end of the file.
#[test]
fn test_positive_bytes_file_offset_past_seek_limit() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Larger than tail's `sane_blksize` (~4 KiB) so the seek path is taken.
    at.write("big", &"a".repeat(8192));
    ucmd.args(&["-c", "+18446744073709551615", "big"])
        .succeeds()
        .no_stdout();
}

// A `-c -N` count past `i64::MAX` asks for the whole file.
#[test]
fn test_negative_bytes_file_count_past_seek_limit() {
    for count in ["-9223372036854775808", "-18446744073709551615"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("big", &"a".repeat(8192));
        ucmd.args(&["-c", count, "big"])
            .succeeds()
            .stdout_only("a".repeat(8192));
    }
}

#[test]
fn test_num_with_undocumented_sign_bytes() {
    // tail: '-' is not documented (8.32 man pages)
    // head: '+' is not documented (8.32 man pages)
    const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz";
    new_ucmd!()
        .args(&["-c", "5"])
        .pipe_in(ALPHABET)
        .succeeds()
        .stdout_is("vwxyz");
    new_ucmd!()
        .args(&["-c", "-5"])
        .pipe_in(ALPHABET)
        .succeeds()
        .stdout_is("vwxyz");
    new_ucmd!()
        .args(&["-c", "+5"])
        .pipe_in(ALPHABET)
        .succeeds()
        .stdout_is("efghijklmnopqrstuvwxyz");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_bytes_for_funny_unix_files() {
    // Test tail with byte count
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    for file in ["/proc/version", "/sys/kernel/profiling"] {
        if !at.file_exists(file) {
            continue;
        }
        let args = ["--bytes", "1", file];
        let exp_result = unwrap_or_return!(expected_result(&ts, &args));
        let result = ts.ucmd().args(&args).succeeds();
        result
            .stdout_is(exp_result.stdout_str())
            .stderr_is(exp_result.stderr_str());
    }
}

#[test]
fn test_retry_warn_without_follow() {
    // Test tail --retry behavior
    // Ensure --retry without --follow results in a warning.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file_name = "FILE";
    at.touch(file_name);

    ts.ucmd()
        .arg(file_name)
        .arg("--retry")
        .succeeds()
        .stderr_is("tail: warning: --retry ignored; --retry is useful only when following\n")
        .code_is(0);
}

#[test]
fn test_retry_missing_file_error() {
    // Test tail --retry behavior
    // The same as test_retry2 with a missing file: expect error message and exit 1.

    let ts = TestScenario::new(util_name!());
    let missing = "absent";

    ts.ucmd()
        .arg(missing)
        .arg("--retry")
        .fails_with_code(1)
        .stderr_is(
            "tail: warning: --retry ignored; --retry is useful only when following\n\
                tail: cannot open 'absent' for reading: No such file or directory\n",
        );
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_retry_follow_name_waits_for_creation() {
    // Test tail --retry behavior
    // Ensure that `tail --retry --follow=name` waits for the file to appear.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let missing = "watchme";

    let expected_stderr = "tail: cannot open 'watchme' for reading: No such file or directory\n\
        tail: 'watchme' has appeared;  following new file\n";
    let expected_stdout = "hello\n";

    let mut delay = 1500;
    let mut args = vec!["--follow=name", "--retry", missing, "--use-polling"];
    for _ in 0..2 {
        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.touch(missing);
        p.delay(delay);

        at.truncate(missing, "hello\n");
        p.delay(delay);

        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(expected_stderr)
            .stdout_is(expected_stdout);

        at.remove(missing);
        args.pop();
        delay /= 3;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_retry_descriptor_detects_truncation() {
    // Test tail --retry behavior
    // Ensure that `tail --retry --follow=descriptor` waits for the file to appear.
    // Ensure truncation is detected.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let missing = "watchme";

    let initial_stderr = "tail: warning: --retry only effective for the initial open\n\
        tail: cannot open 'watchme' for reading: No such file or directory\n";
    let appeared = format!("{initial_stderr}tail: 'watchme' has appeared;  following new file\n");
    let expected_stderr = format!("{appeared}tail: watchme: file truncated\n");
    let expected_stdout = "greetings\nhi\n";
    let mut args = vec![
        "-s.1",
        "--max-unchanged-stats=1",
        "--follow=descriptor",
        "--retry",
        missing,
        "---disable-inotify",
    ];
    for _ in 0..2 {
        let mut p = ts.ucmd().args(&args).run_no_wait();

        wait_for_output(&mut p, "", initial_stderr);

        at.touch(missing);
        wait_for_output(&mut p, "", &appeared);

        at.truncate(missing, "greetings\n");
        wait_for_output(&mut p, "greetings\n", &appeared);

        // shorter than the previous content, so tail sees the shrink as a truncation
        at.truncate(missing, "hi\n");
        wait_for_output(&mut p, expected_stdout, &expected_stderr);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(&expected_stderr)
            .stdout_is(expected_stdout);

        at.remove(missing);
        args.pop();
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_retry_descriptor_gives_up_on_untailable() {
    // Test tail --retry behavior
    // Ensure that `tail --follow=descriptor --retry` exits when the file appears untailable.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let missing = "watchme";

    let expected_stderr = "tail: warning: --retry only effective for the initial open\n\
        tail: cannot open 'watchme' for reading: No such file or directory\n\
        tail: 'watchme' has been replaced with an untailable file; giving up on this name\n\
        tail: no files remaining\n";

    let mut delay = 1500;
    let mut args = vec!["--follow=descriptor", "--retry", missing, "--use-polling"];
    for _ in 0..2 {
        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.mkdir(missing);
        p.delay(delay);

        p.make_assertion()
            .is_not_alive()
            .with_all_output()
            .stderr_only(expected_stderr)
            .failure();

        at.rmdir(missing);
        args.pop();
        delay /= 3;
    }
}

// intermittent failures on android with diff
// Diff < left / right > :
// ==> existing <==
// >X
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(not(windows), not(target_os = "android")))] // FIXME: for currently not working platforms
fn test_descriptor_no_retry_skips_late_file() {
    // Test tail --retry behavior
    // Ensure that --follow=descriptor (without --retry) does *not* try
    // to open a file after an initial fail, even when there are other tailable files.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let missing = "nofile";
    let existing = "active";
    at.touch(existing);

    let expected_stderr = "tail: cannot open 'nofile' for reading: No such file or directory\n";
    let expected_stdout = "==> active <==\nhere\n";

    let mut p = ts
        .ucmd()
        .arg("--follow=descriptor")
        .arg("nofile")
        .arg("active")
        .run_no_wait();

    #[cfg(target_vendor = "apple")]
    let delay = 1500;
    #[cfg(not(target_vendor = "apple"))]
    let delay = 1000;
    p.make_assertion_with_delay(delay).is_alive();

    at.truncate(missing, "gone\n");
    p.delay(delay);

    at.truncate(existing, "here\n");
    p.delay(delay);

    p.make_assertion().is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_is(expected_stdout)
        .stderr_is(expected_stderr);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_capital_f_recovers_after_dir_swap() {
    // Test tail --retry behavior
    // Ensure that `tail -F` retries when the file is initially untailable.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let untailable = "dir_node";

    let expected_stderr = "tail: error reading 'dir_node': Is a directory\n\
        tail: dir_node: cannot follow end of this type of file\n\
        tail: 'dir_node' has become accessible\n\
        tail: 'dir_node' has become inaccessible: No such file or directory\n\
        tail: 'dir_node' has been replaced with an untailable file\n\
        tail: 'dir_node' has become accessible\n";
    let expected_stdout = "alpha\nbeta\n";

    let mut args = vec![
        "-s.1",
        "--max-unchanged-stats=1",
        "-F",
        untailable,
        "--use-polling",
    ];

    let mut delay = 500;
    for _ in 0..2 {
        at.mkdir(untailable);

        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        // tail: 'untailable' has become accessible
        // or (The first is the common case, "has appeared" arises with slow rmdir):
        // tail: 'untailable' has appeared;  following new file
        at.rmdir(untailable);
        at.truncate(untailable, "alpha\n");
        p.delay(delay);

        // NOTE: GNU's `tail` only shows "become inaccessible"
        // if there's a delay between rm and mkdir.
        // tail: 'dir_node' has become inaccessible: No such file or directory
        at.remove(untailable);
        p.delay(delay);

        // tail: 'dir_node' has been replaced with an untailable file\n";
        at.mkdir(untailable);
        p.delay(delay);

        // full circle, back to the beginning
        at.rmdir(untailable);
        at.truncate(untailable, "beta\n");
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(expected_stderr)
            .stdout_is(expected_stdout);

        args.pop();
        at.remove(untailable);
        delay /= 3;
    }
}

/// Under `--follow=name`, a watched file replaced by a symlink must be reported
/// as untailable, not silently followed to the link target (which would
/// exfiltrate its contents).
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
#[cfg(not(target_os = "android"))]
fn test_follow_name_replaced_by_symlink_is_untailable() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("secret", "secret-must-not-leak\n");
    at.write("watched", "visible\n");

    let mut p = ts
        .ucmd()
        .args(&[
            "-F",
            "-s.1",
            "--max-unchanged-stats=1",
            "--use-polling",
            "watched",
        ])
        .run_no_wait();
    p.make_assertion_with_delay(500).is_alive();

    // Wait until tail's *initial* read of "watched" has actually completed
    // (i.e. the pre-existing content has been printed) before swapping it
    // for a symlink. Otherwise, under scheduler contention, tail's initial
    // open (which legitimately follows symlinks, like any other file open)
    // could race with the swap and open the symlink's target on its very
    // first read -- before the untailable-symlink guard (which only applies
    // to the follow loop) is even active. That would be a test timing bug,
    // not the vulnerability this test is meant to catch.
    for _ in 0..50 {
        if p.stdout_all().contains("visible") {
            break;
        }
        p.delay(20);
    }

    // Swap the watched file for a symlink pointing at a secret file.
    // Create the symlink under a temporary name and rename it into place
    // atomically, so the poller never observes an intermediate state where
    // "watched" is missing (which would race with the poll interval and be
    // reported as "has become inaccessible" instead).
    at.symlink_file("secret", "watched.tmp");
    at.rename("watched.tmp", "watched");
    p.delay(1000);

    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_does_not_contain("secret-must-not-leak")
        .stderr_contains("has been replaced with an untailable symbolic link");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_retry8() {
    // Ensure that inotify will switch to polling mode if directory
    // of the watched file was initially missing and later created.
    // This is similar to test_retry9, but without:
    // tail: directory containing watched file was removed\n\
    // tail: inotify cannot be used, reverting to polling\n\

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let watched_file = Path::new("watched_file");
    let parent_dir = Path::new("parent_dir");
    let user_path = parent_dir.join(watched_file);
    let parent_dir = parent_dir.to_str().unwrap();
    let user_path = user_path.to_str().unwrap();

    let expected_stderr = "\
        tail: cannot open 'parent_dir/watched_file' for reading: No such file or directory\n\
        tail: 'parent_dir/watched_file' has appeared;  following new file\n\
        tail: 'parent_dir/watched_file' has become inaccessible: No such file or directory\n\
        tail: 'parent_dir/watched_file' has appeared;  following new file\n";
    let expected_stdout = "foo\nbar\n";

    let delay = 1000;

    let mut p = ts
        .ucmd()
        .arg("-F")
        .arg("-s.1")
        .arg("--max-unchanged-stats=1")
        .arg(user_path)
        .run_no_wait();

    p.make_assertion_with_delay(delay).is_alive();

    // 'parent_dir/watched_file' is orphan
    // tail: cannot open 'parent_dir/watched_file' for reading: No such file or directory\n\

    // tail: 'parent_dir/watched_file' has appeared;  following new file\n\
    at.mkdir(parent_dir); // not an orphan anymore
    at.append(user_path, "foo\n");
    p.delay(delay);

    // tail: 'parent_dir/watched_file' has become inaccessible: No such file or directory\n\
    at.remove(user_path);
    at.rmdir(parent_dir); // 'parent_dir/watched_file' is orphan *again*
    p.delay(delay);

    // Since 'parent_dir/watched_file' is orphan, this needs to be picked up by polling
    // tail: 'parent_dir/watched_file' has appeared;  following new file\n";
    at.mkdir(parent_dir); // not an orphan anymore
    at.append(user_path, "bar\n");
    p.delay(delay);

    p.make_assertion().is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stderr_is(expected_stderr)
        .stdout_is(expected_stdout);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_retry9() {
    // Test inotify behavior when directory is recreated
    // Ensure that inotify will switch to polling mode if directory
    // of the watched file was removed and recreated.

    use text::BACKEND;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let watched_file = Path::new("watched_file");
    let parent_dir = Path::new("parent_dir");
    let user_path = parent_dir.join(watched_file);
    let parent_dir = parent_dir.to_str().unwrap();
    let user_path = user_path.to_str().unwrap();

    let expected_stderr = format!(
        "\
            tail: 'parent_dir/watched_file' has become inaccessible: No such file or directory\n\
            tail: directory containing watched file was removed\n\
            tail: {BACKEND} cannot be used, reverting to polling\n\
            tail: 'parent_dir/watched_file' has appeared;  following new file\n\
            tail: 'parent_dir/watched_file' has become inaccessible: No such file or directory\n\
            tail: 'parent_dir/watched_file' has appeared;  following new file\n\
            tail: 'parent_dir/watched_file' has become inaccessible: No such file or directory\n\
            tail: 'parent_dir/watched_file' has appeared;  following new file\n"
    );
    let expected_stdout = "foo\nbar\nfoo\nbar\n";

    let delay = 400;

    at.mkdir(parent_dir);
    at.truncate(user_path, "foo\n");
    let mut p = ts
        .ucmd()
        .arg("-F")
        .arg("-s.2")
        .arg("--max-unchanged-stats=1")
        .arg(user_path)
        .run_no_wait();

    p.make_assertion_with_delay(delay).is_alive();

    at.remove(user_path);
    at.rmdir(parent_dir);
    p.delay(delay);

    at.mkdir(parent_dir);
    at.truncate(user_path, "bar\n");
    p.delay(delay);

    at.remove(user_path);
    at.rmdir(parent_dir);
    p.delay(delay);

    at.mkdir(parent_dir);
    at.truncate(user_path, "foo\n");
    p.delay(delay);

    at.remove(user_path);
    at.rmdir(parent_dir);
    p.delay(delay);

    at.mkdir(parent_dir);
    at.truncate(user_path, "bar\n");
    p.delay(delay);

    p.make_assertion().is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stderr_is(expected_stderr)
        .stdout_is(expected_stdout);
}

/// The removal of the followed file can be handled while its directory still
/// exists; the later removal of the directory must still switch to polling,
/// so the file is picked up again once the directory is recreated.
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_name_dir_removed_after_file_event() {
    use text::BACKEND;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.write("dir/file", "foo\n");
    let mut p = ts
        .ucmd()
        .args(&["-F", "-s.1", "--max-unchanged-stats=1", "dir/file"])
        .run_no_wait();
    p.make_assertion_with_delay(500).is_alive();

    at.remove("dir/file");
    // Leave tail time to handle the file removal before the directory goes.
    p.delay(500);
    at.rmdir("dir");
    p.delay(500);

    at.mkdir("dir");
    at.write("dir/file", "bar\n");
    p.delay(1000);

    p.make_assertion().is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stderr_is(format!(
            "tail: 'dir/file' has become inaccessible: No such file or directory\n\
             tail: directory containing watched file was removed\n\
             tail: {BACKEND} cannot be used, reverting to polling\n\
             tail: 'dir/file' has appeared;  following new file\n"
        ))
        .stdout_is("foo\nbar\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_descriptor_vs_rename1() {
    // Test file descriptor behavior vs rename
    // $ ((rm -f A && touch A && sleep 1 && echo -n "A\n" >> A && sleep 1 && \
    // mv A B && sleep 1 && echo -n "B\n" >> B &)>/dev/null 2>&1 &) ; \
    // sleep 1 && target/debug/tail --follow=descriptor A ---disable-inotify
    // $ A
    // $ B

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file_a = "FILE_A";
    let file_b = "FILE_B";
    let file_c = "FILE_C";

    let mut args = vec![
        "--follow=descriptor",
        "-s.1",
        "--max-unchanged-stats=1",
        file_a,
        "---disable-inotify",
    ];

    let mut delay = 100;
    for _ in 0..2 {
        at.touch(file_a);

        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.append(file_a, "A\n");
        p.delay(delay);

        at.rename(file_a, file_b);
        p.delay(delay);

        at.append(file_b, "B\n");
        p.delay(delay);

        at.rename(file_b, file_c);
        p.delay(delay);

        at.append(file_c, "C\n");
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stdout_only("A\nB\nC\n");

        args.pop();
        delay /= 3;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_descriptor_vs_rename2() {
    // Ensure the headers are correct for --verbose.
    // NOTE: GNU's tail does not update the header from FILE_A to FILE_C after `mv FILE_A FILE_C`

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file_a = "FILE_A";
    let file_b = "FILE_B";
    let file_c = "FILE_C";

    let mut args = vec![
        "--follow=descriptor",
        "-s.1",
        "--max-unchanged-stats=1",
        file_a,
        file_b,
        "--verbose",
        "---disable-inotify",
    ];

    let mut delay = 150;
    for _ in 0..2 {
        at.touch(file_a);
        at.touch(file_b);
        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.rename(file_a, file_c);
        p.delay(delay);

        at.append(file_c, "X\n");
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stdout_only("==> FILE_A <==\n\n==> FILE_B <==\n\n==> FILE_A <==\nX\n");

        args.pop();
        delay /= 3;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_name_shows_headers_on_creation() {
    // Test -F flag with file headers
    // Ensure tail -F distinguishes output with the
    // correct headers for created/renamed files

    /*
    $ tail --follow=descriptor -s.1 --max-unchanged-stats=1 -F log1 log2
    tail: cannot open 'log1' for reading: No such file or directory
    tail: cannot open 'log2' for reading: No such file or directory
    tail: 'log1' has appeared;  following new file
    ==> log1 <==
    ping
    tail: 'log2' has appeared;  following new file

    ==> log2 <==
    pong
    */

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file_a = "log1";
    let file_b = "log2";

    let mut args = vec![
        "-F",
        "-s.1",
        "--max-unchanged-stats=1",
        file_a,
        file_b,
        "---disable-inotify",
    ];

    let initial_stderr = "tail: cannot open 'log1' for reading: No such file or directory\n\
        tail: cannot open 'log2' for reading: No such file or directory\n";
    let first_stderr = format!("{initial_stderr}tail: 'log1' has appeared;  following new file\n");
    let expected_stderr = format!("{first_stderr}tail: 'log2' has appeared;  following new file\n");
    let expected_stdout = "\n==> log1 <==\nping\n\n==> log2 <==\npong\n";

    for _ in 0..2 {
        let mut p = ts.ucmd().args(&args).run_no_wait();

        wait_for_output(&mut p, "", initial_stderr);

        at.truncate(file_a, "ping\n");
        wait_for_output(&mut p, "\n==> log1 <==\nping\n", &first_stderr);

        at.truncate(file_b, "pong\n");
        wait_for_output(&mut p, expected_stdout, &expected_stderr);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stdout_is(expected_stdout)
            .stderr_is(&expected_stderr);

        at.remove(file_a);
        at.remove(file_b);
        args.pop();
    }
}

/// Run `tail --follow=name FILE`, with `--retry` and `--use-polling` if asked,
/// let `change` act on `file` once tail is running, then check how tail ends:
/// with `--retry` it keeps running and is killed, without it it exits with failure.
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn follow_name_after(
    ts: &TestScenario,
    file: &str,
    polling: bool,
    retry: bool,
    change: impl FnOnce(&mut uutests::util::UChild, u64),
) -> uutests::util::CmdResult {
    let mut cmd = ts.ucmd();
    cmd.args(&["--follow=name", file]);
    if retry {
        cmd.arg("--retry");
    }
    if polling {
        cmd.arg("--use-polling");
    }
    let delay = if polling { 1500 } else { 500 };

    let mut p = cmd.run_no_wait();
    p.make_assertion_with_delay(delay).is_alive();

    change(&mut p, delay);

    if retry {
        p.make_assertion().is_alive();
        p.kill().make_assertion().with_all_output()
    } else {
        let result = p.make_assertion().is_not_alive().with_all_output();
        result.failure();
        result
    }
}

/// What tail prints when the file it follows by name goes away.
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn follow_name_gone_stderr(util_name: &str, file: &str, retry: bool) -> String {
    if retry {
        format!("{util_name}: '{file}' has become inaccessible: No such file or directory\n")
    } else {
        format!("{util_name}: {file}: No such file or directory\n{util_name}: no files remaining\n")
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
#[rstest]
fn test_follow_name_remove(
    #[values(false, true)] polling: bool,
    #[values(false, true)] retry: bool,
) {
    // This test triggers a remove event while `tail --follow=name file` is running.
    // ((sleep 2 && rm file &)>/dev/null 2>&1 &) ; tail --follow=name file
    // Without --retry, tail exits when the file is removed and no files remain.
    // With --retry, it reports the file as inaccessible and keeps running.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let file = "source_copy";
    at.copy(FOLLOW_NAME_TXT, file);

    follow_name_after(&ts, file, polling, retry, |p, delay| {
        at.remove(file);
        p.delay(delay);
    })
    .stdout_is(at.read(FOLLOW_NAME_SHORT_EXP))
    .stderr_is(follow_name_gone_stderr(&ts.util_name, file, retry));
}

/// Polls a running tail until its output matches, for up to 5 s, then asserts it.
fn wait_for_output(
    child: &mut uutests::util::UChild,
    expected_stdout: &str,
    expected_stderr: &str,
) {
    for _ in 0..500 {
        if child.stdout_all() == expected_stdout && child.stderr_all() == expected_stderr {
            return;
        }
        child.delay(10);
    }
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stdout_is(expected_stdout)
        .stderr_is(expected_stderr);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(not(target_os = "android"), not(target_os = "freebsd")))] // FIXME: for currently not working platforms
fn test_follow_name_truncate1() {
    // This test triggers a truncate event while `tail --follow=name file` is running.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let source = FOLLOW_NAME_TXT;
    let contents = at.read(source);
    let initial_stdout = at.read(FOLLOW_NAME_SHORT_EXP);
    let expected_stdout = at.read(FOLLOW_NAME_EXP);
    let expected_stderr = format!("{}: {source}: file truncated\n", ts.util_name);

    let mut p = ts.ucmd().args(&["--follow=name", source]).run_no_wait();
    wait_for_output(&mut p, &initial_stdout, "");

    at.touch(source);
    wait_for_output(&mut p, &initial_stdout, &expected_stderr);

    // Restore in a single write. On Windows, copying sets the final size
    // before writing the data, so tail could read zeros there and then wait
    // for more data after them.
    at.write(source, &contents);
    wait_for_output(&mut p, &expected_stdout, &expected_stderr);

    p.make_assertion().is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stderr_is(expected_stderr)
        .stdout_is(expected_stdout);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(not(target_os = "android"), not(target_os = "freebsd")))] // FIXME: for currently not working platforms
fn test_follow_name_truncate2() {
    // This test triggers a truncate event while `tail --follow=name file` is running.
    // $ ((sleep 1 && echo -n "x\nx\nx\n" >> file && sleep 1 && \
    // echo -n "x\n" > file &)>/dev/null 2>&1 &) ; tail --follow=name file

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let source = "file";
    at.touch(source);

    let expected_stdout = "x\nx\nx\nx\n";
    let expected_stderr = format!("{}: {source}: file truncated\n", ts.util_name);

    let args = ["--follow=name", source];
    let mut p = ts.ucmd().args(&args).run_no_wait();

    p.make_assertion().is_alive();

    at.append(source, "x\n");
    wait_for_output(&mut p, "x\n", "");

    at.append(source, "x\n");
    wait_for_output(&mut p, "x\nx\n", "");

    at.append(source, "x\n");
    wait_for_output(&mut p, "x\nx\nx\n", "");

    at.truncate(source, "x\n");
    wait_for_output(&mut p, expected_stdout, &expected_stderr);

    p.make_assertion().is_alive();

    p.kill()
        .make_assertion()
        .with_all_output()
        .stderr_is(expected_stderr)
        .stdout_is(expected_stdout);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_follow_name_truncate3() {
    // Opening an empty file in truncate mode should not trigger a truncate event while
    // `tail --follow=name file` is running.
    // $ rm -f file && touch file
    // $ ((sleep 1 && echo -n "x\n" > file &)>/dev/null 2>&1 &) ; tail --follow=name file

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let source = "file";
    at.touch(source);

    let expected_stdout = "x\n";

    let args = ["--follow=name", source];
    let mut p = ts.ucmd().args(&args).run_no_wait();

    let delay = 1000;
    p.make_assertion_with_delay(delay).is_alive();

    at.truncate(source, "x\n");
    wait_for_output(&mut p, expected_stdout, "");

    p.make_assertion().is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_only(expected_stdout);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(windows),
    not(feature = "selinux") // flaky
))] // FIXME: for currently not working platforms
fn test_follow_name_truncate4() {
    // Truncating a file with the same content it already has should not trigger a truncate event

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut args = vec!["-s.1", "--max-unchanged-stats=1", "-F", "file"];

    let mut delay = 500;
    for i in 0..2 {
        at.append("file", "foobar\n");

        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.truncate("file", "foobar\n");
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stdout_only("foobar\n");

        at.remove("file");
        if i == 0 {
            args.push("---disable-inotify");
        }
        delay *= 3;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(not(windows))] // FIXME: for currently not working platforms
fn test_follow_detects_file_truncation() {
    // Test tail behavior on file truncation
    // Ensure all logs are output upon file truncation

    // This is similar to `test_follow_name_truncate1-3` but uses very short delays
    // to better mimic the tight timings used in the "truncate.sh" test.
    // This is here to test for "speed" only, all the logic is already covered by other tests.

    if is_ci() {
        println!("TEST SKIPPED (too fast for CI)");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut args = vec![
        "-s.1",
        "--max-unchanged-stats=1",
        "data",
        "---disable-inotify",
    ];
    let follow = vec!["-f", "-F"];

    let mut delay = 1000;
    for _ in 0..2 {
        for mode in &follow {
            args.push(mode);

            at.truncate("data", "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");

            let mut p = ts.ucmd().args(&args).run_no_wait();
            p.make_assertion_with_delay(delay).is_alive();

            at.truncate("data", "11\n12\n13\n14\n15\n");
            p.delay(delay);

            p.make_assertion().is_alive();
            p.kill()
                .make_assertion()
                .with_all_output()
                .stderr_is("tail: data: file truncated\n")
                .stdout_is("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n");

            args.pop();
        }
        args.pop();
        delay = 250;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
#[rstest]
fn test_follow_name_move_create1(
    #[values(false, true)] polling: bool,
    #[values(false, true)] retry: bool,
) {
    // This test triggers a move/create event while `tail --follow=name file` is running.
    // ((sleep 2 && mv file backup && sleep 2 && cp backup file &)>/dev/null 2>&1 &) ; tail --follow=name file
    // Without --retry, tail exits on the move because no files remain.
    // With --retry, it reports the file as inaccessible, keeps running and
    // follows the file once it is recreated.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let file = FOLLOW_NAME_TXT;
    let backup = "backup";

    let gone = follow_name_gone_stderr(&ts.util_name, file, retry);
    let (expected_stdout, expected_stderr) = if retry {
        (
            at.read(FOLLOW_NAME_EXP),
            format!(
                "{gone}{}: '{file}' has appeared;  following new file\n",
                ts.util_name
            ),
        )
    } else {
        (at.read(FOLLOW_NAME_SHORT_EXP), gone)
    };

    follow_name_after(&ts, file, polling, retry, |p, delay| {
        at.rename(file, backup);
        p.delay(delay);
        if retry {
            at.copy(backup, file);
            p.delay(delay);
        }
    })
    .stdout_is(expected_stdout)
    .stderr_is(expected_stderr);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_name_hash_table_stress() {
    // Test inotify hash table under heavy file churn by watching 9 files simultaneously.
    // Exercises an abort-inducing flaw in inotify-enabled tail -F

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    for n in ["1", "2", "3", "4", "5", "6", "7", "8", "9"] {
        at.touch(n);
    }

    let mut args = vec![
        "-s.1",
        "--max-unchanged-stats=1",
        "-q",
        "-F",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
    ];

    let mut delay = 100;
    for i in 0..2 {
        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.truncate("9", "x\n");
        p.delay(delay);

        at.rename("1", "moved");
        p.delay(delay);

        at.truncate("1", "a\n");
        p.delay(delay);

        // NOTE: Files used in the previous loop iteration are reused intentionally
        // during the first loop iteration, we also don't clear them to get the same side-effects.
        // Side-effects are truncating a file with the same content, see: test_follow_name_truncate4
        // at.remove("1");
        // at.touch("1");
        // at.remove("9");
        // at.touch("9");
        let expected_stdout = if args.len() == 14 {
            "a\nx\na\n"
        } else {
            "x\na\n"
        };
        let expected_stderr = "tail: '1' has become inaccessible: No such file or directory\n\
                tail: '1' has appeared;  following new file\n";

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(expected_stderr)
            .stdout_is(expected_stdout);

        at.remove("moved");
        if i == 0 {
            args.push("---disable-inotify");
        }
        delay *= 3;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_name_move2() {
    // Like test_follow_name_move_create1, but move to a name that's already monitored.

    // $ echo file1_content > file1; echo file2_content > file2; \
    // ((sleep 2 ; mv file1 file2 ; sleep 1 ; echo "more_file2_content" >> file2 ; sleep 1 ; \
    // echo "more_file1_content" >> file1 &)>/dev/null 2>&1 &) ; \
    // tail --follow=name file1 file2
    // ==> file1 <==
    // file1_content
    //
    // ==> file2 <==
    // file2_content
    // tail: file1: No such file or directory
    // tail: 'file2' has been replaced;  following new file
    // file1_content
    // more_file2_content
    // tail: 'file1' has appeared;  following new file
    //
    // ==> file1 <==
    // more_file1_content

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let file1 = "file1";
    let file2 = "file2";

    let expected_stdout = format!(
        "==> {file1} <==\n{file1}_content\n\n==> {file2} <==\n{file2}_content\n{file1}_content\n\
            more_{file2}_content\n\n==> {file1} <==\nmore_{file1}_content\n"
    );
    let mut expected_stderr = format!(
        "{0}: {1}: No such file or directory\n\
            {0}: '{2}' has been replaced;  following new file\n\
            {0}: '{1}' has appeared;  following new file\n",
        ts.util_name, file1, file2
    );

    let mut args = vec!["--follow=name", file1, file2];

    let mut delay = 500;
    for i in 0..2 {
        at.truncate(file1, "file1_content\n");
        at.truncate(file2, "file2_content\n");

        let mut p = ts.ucmd().args(&args).run_no_wait();
        p.make_assertion_with_delay(delay).is_alive();

        at.rename(file1, file2);
        p.delay(delay);

        at.append(file2, "more_file2_content\n");
        p.delay(delay);

        at.append(file1, "more_file1_content\n");
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(&expected_stderr)
            .stdout_is(&expected_stdout);

        if i == 0 {
            args.push("--use-polling");
        }
        delay *= 3;
        // NOTE: Switch the first and second line because the events come in this order from
        //  `notify::PollWatcher`. However, for GNU's tail, the order between polling and not
        //  polling does not change.
        expected_stderr = format!(
            "{0}: '{2}' has been replaced;  following new file\n\
                {0}: {1}: No such file or directory\n\
                {0}: '{1}' has appeared;  following new file\n",
            ts.util_name, file1, file2
        );
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_name_move_retry1() {
    // Similar to test_follow_name_move_create1 but with `--retry` (`-F`)
    // This test triggers two move/rename events while `tail --follow=name --retry file` is running.

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let source = FOLLOW_NAME_TXT;
    let backup = "backup";

    let expected_stderr = format!(
        "{0}: '{1}' has become inaccessible: No such file or directory\n\
            {0}: '{1}' has appeared;  following new file\n",
        ts.util_name, source
    );
    let expected_stdout = "tailed\nnew content\n";

    let mut args = vec!["--follow=name", "--retry", source, "--use-polling"];

    let mut delay = 1500;
    for _ in 0..2 {
        at.touch(source);
        let mut p = ts.ucmd().args(&args).run_no_wait();

        p.make_assertion_with_delay(delay).is_alive();

        at.append(source, "tailed\n");
        p.delay(delay);

        // with --follow=name, tail should stop monitoring the renamed file
        at.rename(source, backup);
        p.delay(delay);
        // overwrite backup while it's not monitored
        at.truncate(backup, "new content\n");
        p.delay(delay);
        // move back, tail should pick this up and print new content
        at.rename(backup, source);
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(&expected_stderr)
            .stdout_is(expected_stdout);

        at.remove(source);
        args.pop();
        delay /= 3;
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))] // FIXME: for currently not working platforms
fn test_follow_name_rename_chain() {
    // Test -F flag behavior across file renames
    // Similar to test_follow_name_move2 (move to a name that's already monitored)
    // but with `--retry` (`-F`)

    /*
    $ touch a b
    $ ((sleep 1; echo x > a; mv a b; echo x2 > a; echo y >> b; echo z >> a  &)>/dev/null 2>&1 &) ; tail -F a b
    ==> a <==

    ==> b <==

    ==> a <==
    x
    tail: 'a' has become inaccessible: No such file or directory
    tail: 'b' has been replaced;  following new file

    ==> b <==
    x
    tail: 'a' has appeared;  following new file

    ==> a <==
    x2

    ==> b <==
    y

    ==> a <==
    z
    */

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let file1 = "a";
    let file2 = "b";

    let expected_stdout = format!(
        "==> {file1} <==\n\n==> {file2} <==\n\n==> {file1} <==\nx\n\n==> {file2} <==\
            \nx\n\n==> {file1} <==\nx2\n\n==> {file2} <==\ny\n\n==> {file1} <==\nz\n"
    );
    let mut expected_stderr = format!(
        "{0}: '{1}' has become inaccessible: No such file or directory\n\
            {0}: '{2}' has been replaced;  following new file\n\
            {0}: '{1}' has appeared;  following new file\n",
        ts.util_name, file1, file2
    );

    let mut args = vec!["-s.1", "--max-unchanged-stats=1", "-F", file1, file2];

    let mut delay = 60;
    for i in 0..2 {
        at.touch(file1);
        at.touch(file2);

        let mut p = ts.ucmd().args(&args).run_no_wait();
        p.make_assertion_with_delay(delay).is_alive();

        at.truncate(file1, "x\n");
        p.delay(delay);

        at.rename(file1, file2);
        p.delay(delay);

        at.truncate(file1, "x2\n");
        p.delay(delay);

        at.append(file2, "y\n");
        p.delay(delay);

        at.append(file1, "z\n");
        p.delay(delay);

        p.make_assertion().is_alive();
        p.kill()
            .make_assertion()
            .with_all_output()
            .stderr_is(&expected_stderr)
            .stdout_is(&expected_stdout);

        at.remove(file1);
        at.remove(file2);
        if i == 0 {
            args.push("--use-polling");
        }
        delay *= 3;
        // NOTE: Switch the first and second line because the events come in this order from
        //  `notify::PollWatcher`. However, for GNU's tail, the order between polling and not
        //  polling does not change.
        expected_stderr = format!(
            "{0}: '{2}' has been replaced;  following new file\n\
                {0}: '{1}' has become inaccessible: No such file or directory\n\
                {0}: '{1}' has appeared;  following new file\n",
            ts.util_name, file1, file2
        );
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(not(windows))] // FIXME: for currently not working platforms
fn test_follow_inotify_only_regular() {
    // The GNU test inotify-only-regular.sh uses strace to ensure that `tail -f`
    // doesn't make inotify syscalls and only uses inotify for regular files or fifos.
    // We just check if tailing a character device has the same behavior as GNU's tail.

    let ts = TestScenario::new(util_name!());

    let mut p = ts.ucmd().arg("-f").arg("/dev/null").run_no_wait();

    p.make_assertion_with_delay(200).is_alive();
    p.kill().make_assertion().with_all_output().no_output();
}

#[test]
fn test_no_such_file() {
    new_ucmd!()
        .arg("missing")
        .fails_with_code(1)
        .stderr_is("tail: cannot open 'missing' for reading: No such file or directory\n")
        .no_stdout();
}

#[test]
fn test_no_trailing_newline() {
    new_ucmd!().pipe_in("x").succeeds().stdout_only("x");
}

#[test]
fn test_lines_zero_terminated() {
    new_ucmd!()
        .args(&["-z", "-n", "2"])
        .pipe_in("a\0b\0c\0d\0e\0")
        .succeeds()
        .stdout_only("d\0e\0");
    new_ucmd!()
        .args(&["-z", "-n", "+2"])
        .pipe_in("a\0b\0c\0d\0e\0")
        .succeeds()
        .stdout_only("b\0c\0d\0e\0");
}

#[test]
fn test_presume_input_pipe_default() {
    new_ucmd!()
        .arg("---presume-input-pipe")
        .pipe_in_fixture(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture("foobar_stdin_default.expected")
        .no_stderr();
}

#[test]
#[cfg(not(windows))]
fn test_fifo() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("FIFO");

    let mut p = ts.ucmd().arg("FIFO").run_no_wait();
    p.make_assertion_with_delay(500).is_alive();
    p.kill().make_assertion().with_all_output().no_output();

    for arg in ["-f", "-F"] {
        let mut p = ts.ucmd().arg(arg).arg("FIFO").run_no_wait();
        p.make_assertion_with_delay(500).is_alive();
        p.kill().make_assertion().with_all_output().no_output();
    }
}

/// A followed name that is replaced by a FIFO without a writer must not stop
/// tail from printing the other followed files, in name and descriptor mode.
#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(not(windows))]
fn test_follow_replaced_by_fifo_does_not_block_other_files() {
    for follow in ["-F", "-f"] {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;
        at.write("a", "a1\n");
        at.write("b", "b1\n");

        let mut p = ts.ucmd().args(&[follow, "a", "b"]).run_no_wait();
        wait_for_output(&mut p, "==> a <==\na1\n\n==> b <==\nb1\n", "");

        at.mkfifo("tmp_fifo");
        at.rename("tmp_fifo", "b");
        // Give tail a chance to process the replacement before the append.
        p.make_assertion_with_delay(500).is_alive();

        at.append("a", "a2\n");
        for _ in 0..500 {
            if p.stdout_all().lines().any(|line| line == "a2") {
                break;
            }
            p.delay(10);
        }
        p.make_assertion().is_alive();

        p.kill()
            .make_assertion()
            .with_all_output()
            .stdout_contains_line("a2");
    }
}

/// Test that tail with --pid exits when the monitored process dies, even with a FIFO.
/// Without non-blocking FIFO open, tail would block forever waiting for a writer.
#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(all(
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
fn test_fifo_with_pid() {
    use std::process::{Command, Stdio};

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("FIFO");

    let mut dummy = Command::new("sh").stdin(Stdio::null()).spawn().unwrap();
    let pid = dummy.id();

    let mut child = ucmd
        .arg("-f")
        .arg(format!("--pid={pid}"))
        .arg("FIFO")
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();

    kill_process(
        Pid::from_raw(i32::try_from(pid).unwrap()).unwrap(),
        Signal::USR1,
    )
    .unwrap();
    let _ = dummy.wait();

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .is_not_alive()
        .with_all_output()
        .no_output()
        .success();
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(target_os = "linux")]
fn test_pid_without_follow_waits_for_fifo_eof() {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;
    let (at, mut command) = at_and_ucmd!();
    at.mkfifo("fifo");
    let mut writer = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(at.plus("fifo"))
        .unwrap();
    writer.write_all(b"first\n").unwrap();
    let mut child = command
        .arg("--pid=0")
        .args(&["-n1", "fifo"])
        .timeout(std::time::Duration::from_secs(5))
        .run_no_wait();
    child
        .make_assertion_with_delay(500)
        .is_alive()
        .with_all_output()
        .no_stdout();
    writer.write_all(b"last\n").unwrap();
    drop(writer);
    child.wait().unwrap().success().stdout_is("last\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_fifo_with_pid_reads_while_writer_stays_open() {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::Command;

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    let mut writer = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(at.plus("fifo"))
        .unwrap();
    writer.write_all(b"skip\nfirst\n").unwrap();
    let mut monitored = Command::new("sh")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut child = ucmd
        .args(&["-f", "-s.05", "-n1", "fifo"])
        .arg(format!("--pid={}", monitored.id()))
        .timeout(std::time::Duration::from_secs(5))
        .run_no_wait();
    child
        .make_assertion_with_delay(500)
        .is_alive()
        .with_all_output()
        .stdout_is("first\n");
    writer.write_all(b"second\n").unwrap();
    child
        .make_assertion_with_delay(500)
        .is_alive()
        .with_all_output()
        .stdout_is("first\nsecond\n");
    monitored.stdin.take();
    monitored.wait().unwrap();
    // Keep the FIFO writer open: only the process-exit check can stop tail.
    child.wait().unwrap().success().no_stderr();
}

#[cfg(target_os = "linux")]
fn tail_input_flags(pid: u32, target: &Path) -> std::io::Result<Option<u32>> {
    // /proc/<pid>/fd/<n> resolves symlinks, so compare against the
    // canonical path: the target may sit behind one (a symlinked TMPDIR,
    // or /tmp -> /var/volatile/tmp on volatile-tmp systems).
    let target = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    let read_flags = || -> std::io::Result<Option<u32>> {
        for descriptor in std::fs::read_dir(format!("/proc/{pid}/fd"))? {
            let descriptor = descriptor?;
            if descriptor
                .file_name()
                .to_string_lossy()
                .parse::<u32>()
                .is_ok_and(|fd| fd > 2)
                && std::fs::read_link(descriptor.path()).is_ok_and(|path| path == target)
            {
                let info = std::fs::read_to_string(format!(
                    "/proc/{pid}/fdinfo/{}",
                    descriptor.file_name().to_string_lossy()
                ))?;
                return Ok(info
                    .lines()
                    .find_map(|line| line.strip_prefix("flags:\t"))
                    .and_then(|flags| u32::from_str_radix(flags, 8).ok()));
            }
        }
        Ok(None)
    };
    match read_flags() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        result => result,
    }
}

#[rstest]
#[case::without_pid(false)]
#[case::pid_zero(true)]
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(TailFollowDisabled)]
fn test_pid_controls_nonblocking_mode(#[case] with_pid: bool) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("regular");
    let target = at.plus("regular");
    ucmd.args(&["-f", "-s.05"]).arg(&target);
    if with_pid {
        ucmd.arg("--pid=0");
    }
    let mut child = ucmd.run_no_wait();
    let mut flags = None;
    for _ in 0..500 {
        flags = tail_input_flags(child.id(), &target).unwrap();
        if flags.is_some() || !child.is_alive() {
            break;
        }
        child.delay(10);
    }
    child.kill();
    let flags = flags.expect("tail did not open the input");
    assert_eq!(flags & libc::O_NONBLOCK as u32 != 0, with_pid);
}

#[test]
#[cfg(unix)]
#[ignore = "disabled until fixed"]
fn test_illegal_seek() {
    // This is here for reference only.
    // We don't call seek on fifos, so we don't hit this error case.
    // (Also see: https://github.com/coreutils/coreutils/pull/36)

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.append("FILE", "foo\n");
    at.mkfifo("FIFO");

    let mut p = ts.ucmd().arg("FILE").run_no_wait();
    p.make_assertion_with_delay(500).is_alive();

    at.rename("FILE", "FIFO");
    p.delay(500);

    p.make_assertion().is_alive();
    let expected_stderr = "tail: 'FILE' has been replaced;  following new file\n\
                                 tail: FILE: cannot seek to offset 0: Illegal seek\n";
    p.kill()
        .make_assertion()
        .with_all_output()
        .stderr_is(expected_stderr)
        .stdout_is("foo\n")
        .code_is(1); // is this correct? after kill the code is not meaningful.
}

#[test]
fn test_pipe_when_lines_option_value_is_higher_than_contained_lines() {
    let test_string = "a\nb\n";
    new_ucmd!()
        .args(&["-n", "3"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-n", "4"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-n", "999"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-n", "+3"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-n", "+4"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-n", "+999"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
}

#[test]
fn test_pipe_when_negative_lines_option_given_no_newline_at_eof() {
    let test_string = "a\nb";

    new_ucmd!()
        .args(&["-n", "0"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-n", "1"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("b");

    new_ucmd!()
        .args(&["-n", "2"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a\nb");
}

#[test]
fn test_pipe_when_positive_lines_option_given_no_newline_at_eof() {
    let test_string = "a\nb";

    new_ucmd!()
        .args(&["-n", "+0"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a\nb");

    new_ucmd!()
        .args(&["-n", "+1"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a\nb");

    new_ucmd!()
        .args(&["-n", "+2"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("b");
}

#[test]
fn test_pipe_when_lines_option_given_multibyte_utf8_characters() {
    // the test string consists of from left to right a 4-byte,3-byte,2-byte,1-byte utf-8 character
    let test_string = "𝅘𝅥𝅮\n⏻\nƒ\na";

    new_ucmd!()
        .args(&["-n", "+0"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-n", "+2"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("⏻\nƒ\na");

    new_ucmd!()
        .args(&["-n", "+3"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("ƒ\na");

    new_ucmd!()
        .args(&["-n", "+4"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a");

    new_ucmd!()
        .args(&["-n", "+5"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-n", "-4"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-n", "-3"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("⏻\nƒ\na");

    new_ucmd!()
        .args(&["-n", "-2"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("ƒ\na");

    new_ucmd!()
        .args(&["-n", "-1"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a");

    new_ucmd!()
        .args(&["-n", "-0"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
}

#[test]
fn test_pipe_when_lines_option_given_input_size_is_equal_to_buffer_size_no_newline_at_eof() {
    let total_lines = 1;
    let random_string = RandomizedString::generate_with_delimiter(
        Alphanumeric,
        b'\n',
        total_lines,
        false,
        CHUNK_BUFFER_SIZE,
    );
    let random_string = random_string.as_str();
    let lines = random_string.split_inclusive('\n');

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "+2"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-1"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_pipe_when_lines_option_given_input_size_is_equal_to_buffer_size() {
    let total_lines = 100;
    let random_string = RandomizedString::generate_with_delimiter(
        Alphanumeric,
        b'\n',
        total_lines,
        true,
        CHUNK_BUFFER_SIZE,
    );
    let random_string = random_string.as_str();
    let lines = random_string.split_inclusive('\n');

    new_ucmd!()
        .args(&["-n", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "+2"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    new_ucmd!()
        .args(&["-n", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    let expected = lines.clone().skip(total_lines - 1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-1"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-99"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    new_ucmd!()
        .args(&["-n", "-100"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);
}

#[test]
fn test_pipe_when_lines_option_given_input_size_is_one_byte_greater_than_buffer_size() {
    let total_lines = 100;
    let random_string = RandomizedString::generate_with_delimiter(
        Alphanumeric,
        b'\n',
        total_lines,
        true,
        CHUNK_BUFFER_SIZE + 1,
    );
    let random_string = random_string.as_str();
    let lines = random_string.split_inclusive('\n');

    new_ucmd!()
        .args(&["-n", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    let expected = lines.clone().skip(total_lines - 1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-1"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "+2"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-99"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);
}

// FIXME: windows: this test failed with timeout in the CI. Running this test in
// a Windows VirtualBox image produces no errors.
#[test]
#[cfg(not(windows))]
fn test_pipe_when_lines_option_given_input_size_has_multiple_size_of_buffer_size() {
    let total_lines = 100;
    let random_string = RandomizedString::generate_with_delimiter(
        Alphanumeric,
        b'\n',
        total_lines,
        true,
        CHUNK_BUFFER_SIZE * 3 + 1,
    );
    let random_string = random_string.as_str();
    let lines = random_string.split_inclusive('\n');

    new_ucmd!()
        .args(&["-n", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "+2"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    new_ucmd!()
        .args(&["-n", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    let expected = lines.clone().skip(total_lines - 1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-1"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    let expected = lines.clone().skip(1).collect::<String>();
    new_ucmd!()
        .args(&["-n", "-99"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(expected);

    new_ucmd!()
        .args(&["-n", "-100"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);
}

#[test]
fn test_pipe_when_bytes_option_value_is_higher_than_contained_bytes() {
    let test_string = "a\nb";
    new_ucmd!()
        .args(&["-c", "4"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-c", "5"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-c", "999"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-c", "+4"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-c", "+5"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-c", "+999"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
}

#[test]
fn test_pipe_when_bytes_option_given_multibyte_utf8_characters() {
    // the test string consists of from left to right a 4-byte,3-byte,2-byte,1-byte utf-8 character
    let test_string = "𝅘𝅥𝅮⏻ƒa";

    new_ucmd!()
        .args(&["-c", "+0"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);

    new_ucmd!()
        .args(&["-c", "+2"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(&test_string.as_bytes()[1..]);

    new_ucmd!()
        .args(&["-c", "+5"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("⏻ƒa");

    new_ucmd!()
        .args(&["-c", "+8"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("ƒa");

    new_ucmd!()
        .args(&["-c", "+10"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a");

    new_ucmd!()
        .args(&["-c", "+11"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["-c", "-1"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("a");

    new_ucmd!()
        .args(&["-c", "-2"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(&"ƒa".as_bytes()[1..]);

    new_ucmd!()
        .args(&["-c", "-3"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("ƒa");

    new_ucmd!()
        .args(&["-c", "-6"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("⏻ƒa");

    new_ucmd!()
        .args(&["-c", "-10"])
        .pipe_in(test_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(test_string);
}

#[test]
fn test_pipe_when_bytes_option_given_input_size_is_equal_to_buffer_size() {
    let random_string = RandomizedString::generate(AlphanumericNewline, CHUNK_BUFFER_SIZE);
    let random_string = random_string.as_str();

    new_ucmd!()
        .args(&["-c", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    let expected = &random_string.as_bytes()[1..];
    new_ucmd!()
        .args(&["-c", "+2"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    new_ucmd!()
        .args(&["-c", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    let expected = &random_string.as_bytes()[1..];
    new_ucmd!()
        .args(&["-c", "-8191"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    new_ucmd!()
        .args(&["-c", "-8192"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(random_string);

    new_ucmd!()
        .args(&["-c", "-8193"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(random_string);

    let expected = &random_string.as_bytes()[CHUNK_BUFFER_SIZE - 1..];
    new_ucmd!()
        .args(&["-c", "-1"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);
}

#[test]
fn test_pipe_when_bytes_option_given_input_size_is_one_byte_greater_than_buffer_size() {
    let random_string = RandomizedString::generate(AlphanumericNewline, CHUNK_BUFFER_SIZE + 1);
    let random_string = random_string.as_str();

    new_ucmd!()
        .args(&["-c", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    let expected = &random_string.as_bytes()[1..];
    new_ucmd!()
        .args(&["-c", "+2"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    new_ucmd!()
        .args(&["-c", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    let expected = &random_string.as_bytes()[CHUNK_BUFFER_SIZE..];
    new_ucmd!()
        .args(&["-c", "-1"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[1..];
    new_ucmd!()
        .args(&["-c", "-8192"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    new_ucmd!()
        .args(&["-c", "-8193"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);
}

// FIXME: windows: this test failed with timeout in the CI. Running this test in
// a Windows VirtualBox image produces no errors.
#[test]
#[cfg(not(windows))]
fn test_pipe_when_bytes_option_given_input_size_has_multiple_size_of_buffer_size() {
    let random_string = RandomizedString::generate(AlphanumericNewline, CHUNK_BUFFER_SIZE * 3);
    let random_string = random_string.as_str();

    new_ucmd!()
        .args(&["-c", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    new_ucmd!()
        .args(&["-c", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    let expected = &random_string.as_bytes()[8192..];
    new_ucmd!()
        .args(&["-c", "+8193"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[8193..];
    new_ucmd!()
        .args(&["-c", "+8194"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[16384..];
    new_ucmd!()
        .args(&["-c", "+16385"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[16385..];
    new_ucmd!()
        .args(&["-c", "+16386"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[16384..];
    new_ucmd!()
        .args(&["-c", "-8192"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[16383..];
    new_ucmd!()
        .args(&["-c", "-8193"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[8192..];
    new_ucmd!()
        .args(&["-c", "-16384"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    let expected = &random_string.as_bytes()[8191..];
    new_ucmd!()
        .args(&["-c", "-16385"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only_bytes(expected);

    new_ucmd!()
        .args(&["-c", "-24576"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);
}

#[test]
fn test_seek_bytes_backward_outside_file() {
    new_ucmd!()
        .arg("-c")
        .arg("100")
        .arg(FOOBAR_TXT)
        .succeeds()
        .stdout_is_fixture(FOOBAR_TXT);
}

#[test]
fn test_seek_bytes_forward_outside_file() {
    new_ucmd!()
        .arg("-c")
        .arg("+100")
        .arg(FOOBAR_TXT)
        .succeeds()
        .no_output();
}

// Some basic tests for ---presume-input-pipe. These tests build upon the
// debug_assert in bounded tail to detect that we're using the bounded_tail in
// case the option is given on command line.
#[cfg(all(not(target_os = "android"), not(windows)))] // FIXME:
#[test]
fn test_args_when_presume_input_pipe_given_input_is_pipe() {
    let random_string = RandomizedString::generate(AlphanumericNewline, 1000);
    let random_string = random_string.as_str();

    new_ucmd!()
        .args(&["---presume-input-pipe", "-c", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["---presume-input-pipe", "-c", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);

    new_ucmd!()
        .args(&["---presume-input-pipe", "-n", "-0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();

    new_ucmd!()
        .args(&["---presume-input-pipe", "-n", "+0"])
        .pipe_in(random_string)
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only(random_string);
}

#[test]
fn test_args_when_presume_input_pipe_given_input_is_file() {
    let random_string = RandomizedString::generate(AlphanumericNewline, 1000);
    let random_string = random_string.as_str();

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("data", random_string);

    ts.ucmd()
        .args(&["---presume-input-pipe", "-c", "-0", "data"])
        .succeeds()
        .no_output();

    ts.ucmd()
        .args(&["---presume-input-pipe", "-c", "+0", "data"])
        .succeeds()
        .stdout_only(random_string);

    ts.ucmd()
        .args(&["---presume-input-pipe", "-n", "-0", "data"])
        .succeeds()
        .no_output();

    ts.ucmd()
        .args(&["---presume-input-pipe", "-n", "+0", "data"])
        .succeeds()
        .stdout_only(random_string);
}

#[test]
#[ignore = "disabled until fixed"]
// FIXME: currently missing in the error message is the last line >>tail: no files remaining<<
fn test_when_follow_retry_given_redirected_stdin_from_directory_then_correct_error_message() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");

    let expected = "tail: warning: --retry only effective for the initial open\n\
                        tail: error reading 'standard input': Is a directory\n\
                        tail: 'standard input': cannot follow end of this type of file\n\
                        tail: no files remaining\n";
    ts.ucmd()
        .set_stdin(File::open(at.plus("dir")).unwrap())
        .args(&["-f", "--retry"])
        .fails_with_code(1)
        .stderr_only(expected);
}

#[test]
fn test_when_argument_file_is_a_directory() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");

    let expected = "tail: error reading 'dir': Is a directory\n";
    ts.ucmd()
        .arg("dir")
        .fails_with_code(1)
        .stderr_only(expected);
}

#[cfg(unix)]
#[test]
fn test_unreadable_directory_is_an_open_error() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.write("next", "one\ntwo\n");
    at.set_mode("dir", 0o111);
    // Privileged users can still open this directory.
    if File::open(at.plus("dir")).is_err() {
        ts.ucmd()
            .args(&["-n1", "dir", "next"])
            .fails_with_code(1)
            .stdout_is("==> next <==\ntwo\n")
            .stderr_is("tail: cannot open 'dir' for reading: Permission denied\n");
    }
    at.set_mode("dir", 0o755);
}

// strace runs the native binary directly. The WASI test harness also builds on Linux.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[rstest]
#[case("-n1")]
#[case("-c1")]
#[case("-n+1")]
#[case("-c+1")]
fn test_directory_read_error(#[case] count: &str) {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("dir");
    let Ok(output) = std::process::Command::new("strace")
        .args([
            "-qq",
            "-o",
            "/dev/null",
            "-e",
            "inject=read,splice:error=EIO",
            "-P",
        ])
        .arg(ts.fixtures.plus("dir"))
        .arg(&ts.bin_path)
        .args(["tail", count, "dir"])
        .current_dir(ts.fixtures.as_string())
        .env("LC_ALL", "C")
        .output()
    else {
        return; // strace is unavailable
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("ptrace") {
        return; // tracing is restricted
    }
    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO));
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(stderr, format!("tail: error reading 'dir': {error}\n"));
}

// TODO: make this work on windows
#[test]
#[cfg(unix)]
fn test_when_argument_file_is_a_symlink() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut file = at.make_file("target");

    at.relative_symlink_file("target", "link");

    ts.ucmd().args(&["-c", "+0", "link"]).succeeds().no_output();

    let random_string = RandomizedString::generate(AlphanumericNewline, 100);
    let result = file.write_all(random_string.as_bytes());
    assert!(result.is_ok());

    ts.ucmd()
        .args(&["-c", "+0", "link"])
        .succeeds()
        .stdout_only(random_string);
}

// TODO: make this work on windows
#[test]
#[cfg(unix)]
fn test_when_argument_file_is_a_symlink_to_directory_then_error() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("dir");
    at.relative_symlink_file("dir", "dir_link");

    ts.ucmd()
        .arg("dir_link")
        .fails_with_code(1)
        .stderr_only("tail: error reading 'dir_link': Is a directory\n");
}

// TODO: make this work on windows
#[test]
#[cfg(unix)]
#[ignore = "disabled until fixed"]
fn test_when_argument_file_is_a_faulty_symlink_then_error() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.symlink_file("self", "self");

    #[cfg(all(not(target_env = "musl"), not(target_os = "android")))]
    let expected = "tail: cannot open 'self' for reading: Too many levels of symbolic links";
    #[cfg(all(not(target_env = "musl"), target_os = "android"))]
    let expected = "tail: cannot open 'self' for reading: Too many symbolic links encountered";
    #[cfg(all(target_env = "musl", not(target_os = "android")))]
    let expected = "tail: cannot open 'self' for reading: Symbolic link loop";

    ts.ucmd()
        .arg("self")
        .fails_with_code(1)
        .stderr_only(expected);

    at.symlink_file("missing", "broken");

    let expected = "tail: cannot open 'broken' for reading: No such file or directory";
    ts.ucmd()
        .arg("broken")
        .fails_with_code(1)
        .stderr_only(expected);
}

#[test]
#[cfg(unix)]
#[ignore = "disabled until fixed"]
fn test_when_argument_file_is_non_existent_unix_socket_address_then_error() {
    use std::os::unix::net;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let socket = "socket";

    // We only bind to create the socket file but do not listen
    let result = net::UnixListener::bind(at.plus(socket));
    assert!(result.is_ok());

    #[cfg(not(any(target_vendor = "apple", target_os = "freebsd")))]
    let expected_stderr =
        format!("tail: cannot open '{socket}' for reading: No such device or address\n");
    #[cfg(target_os = "freebsd")]
    let expected_stderr =
        format!("tail: cannot open '{socket}' for reading: Operation not supported\n");
    #[cfg(target_vendor = "apple")]
    let expected_stderr =
        format!("tail: cannot open '{socket}' for reading: Operation not supported on socket\n");

    ts.ucmd()
        .arg(socket)
        .fails_with_code(1)
        .stderr_only(&expected_stderr);

    let path = "file";
    let mut file = at.make_file(path);

    let random_string = RandomizedString::generate(AlphanumericNewline, 100);
    let result = file.write_all(random_string.as_bytes());
    assert!(result.is_ok());

    let expected_stdout = [format!("==> {path} <=="), random_string].join("\n");
    ts.ucmd()
        .args(&["-c", "+0", path, socket])
        .fails_with_code(1)
        .stdout_is(&expected_stdout)
        .stderr_is(&expected_stderr);

    // tail does not stop processing files when having encountered a "No such
    // device or address" error.
    ts.ucmd()
        .args(&["-c", "+0", socket, path])
        .fails()
        .stdout_is(&expected_stdout)
        .stderr_is(&expected_stderr);
}

#[test]
#[ignore = "disabled until fixed"]
fn test_when_argument_files_are_simple_combinations_of_stdin_and_regular_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("empty");
    at.write("data", "file data");
    at.write("fifo", "fifo data");

    let expected = "==> 'standard input' <==\n\
                fifo data\n\
                ==> empty <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "empty"])
        .set_stdin(File::open(at.plus("fifo")).unwrap())
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                \n\
                ==> empty <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "empty"])
        .pipe_in("")
        .succeeds()
        .stdout_only(expected);

    let expected = "==> empty <==\n\
                \n\
                ==> 'standard input' <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "empty", "-"])
        .pipe_in("")
        .succeeds()
        .stdout_only(expected);

    let expected = "==> empty <==\n\
                \n\
                ==> 'standard input' <==\n\
                fifo data";
    scene
        .ucmd()
        .args(&["-c", "+0", "empty", "-"])
        .set_stdin(File::open(at.plus("fifo")).unwrap())
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                pipe data\n\
                ==> data <==\n\
                file data";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "data"])
        .pipe_in("pipe data")
        .succeeds()
        .stdout_only(expected);

    let expected = "==> data <==\n\
                file data\n\
                ==> 'standard input' <==\n\
                pipe data";
    scene
        .ucmd()
        .args(&["-c", "+0", "data", "-"])
        .pipe_in("pipe data")
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                pipe data\n\
                ==> 'standard input' <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "-"])
        .pipe_in("pipe data")
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                fifo data\n\
                ==> 'standard input' <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "-"])
        .set_stdin(File::open(at.plus("fifo")).unwrap())
        .succeeds()
        .stdout_only(expected);
}

#[test]
#[ignore = "disabled until fixed"]
fn test_when_argument_files_are_triple_combinations_of_fifo_pipe_and_regular_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("empty");
    at.write("data", "file data");
    at.write("fifo", "fifo data");

    let expected = "==> 'standard input' <==\n\
                \n\
                ==> empty <==\n\
                \n\
                ==> 'standard input' <==\n";

    scene
        .ucmd()
        .args(&["-c", "+0", "-", "empty", "-"])
        .set_stdin(File::open(at.plus("empty")).unwrap())
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                \n\
                ==> empty <==\n\
                \n\
                ==> 'standard input' <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "empty", "-"])
        .pipe_in("")
        .stderr_to_stdout()
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                pipe data\n\
                ==> data <==\n\
                file data\n\
                ==> 'standard input' <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "data", "-"])
        .pipe_in("pipe data")
        .succeeds()
        .stdout_only(expected);

    // Correct behavior in a sh shell is to remember the file pointer for the fifo, so we don't
    // print the fifo twice. This matches the behavior, if only the pipe is present without fifo
    // (See test above). Note that for example a zsh shell prints the pipe data and has therefore
    // different output from the sh shell (or cmd shell on windows).

    // windows: tail returns with success although there is an error message present (on some
    // windows systems). This error message comes from `echo` (the line ending `\r\n` indicates that
    // too) which cannot write to the pipe because tail finished before echo was able to write to
    // the pipe. Seems that windows `cmd` (like posix shells) ignores pipes when a fifo is present.
    // This is actually the wished behavior and the test therefore succeeds.
    #[cfg(windows)]
    let expected = "==> 'standard input' <==\n\
        fifo data\n\
        ==> data <==\n\
        file data\n\
        ==> 'standard input' <==\n\
        (The process tried to write to a nonexistent pipe.\r\n)?";
    #[cfg(unix)]
    let expected = "==> 'standard input' <==\n\
        fifo data\n\
        ==> data <==\n\
        file data\n\
        ==> 'standard input' <==\n";

    #[cfg(windows)]
    let cmd = ["cmd", "/C"];
    #[cfg(unix)]
    let cmd = ["sh", "-c"];

    scene
        .cmd(cmd[0])
        .arg(cmd[1])
        .arg(format!(
            "echo pipe data | {} tail -c +0  - data - < fifo",
            scene.bin_path.display(),
        ))
        .succeeds()
        .stdout_only(expected);

    let expected = "==> 'standard input' <==\n\
                fifo data\n\
                ==> data <==\n\
                file data\n\
                ==> 'standard input' <==\n";
    scene
        .ucmd()
        .args(&["-c", "+0", "-", "data", "-"])
        .set_stdin(File::open(at.plus("fifo")).unwrap())
        .succeeds()
        .stdout_only(expected);
}

// Bug description: The content of a file is not printed to stdout if the output data does not
// contain newlines and --follow was given as arguments.
//
// This test is only formal on linux, since we currently do not detect this kind of error within the
// test system. However, this behavior shows up on the command line and, at the time of writing this
// description, with this test on macos and windows.
#[test]
#[ignore = "disabled until fixed"]
fn test_when_follow_retry_then_initial_print_of_file_is_written_to_stdout() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let expected_stdout = "file data";
    at.write("data", expected_stdout);

    let mut child = scene
        .ucmd()
        .args(&["--follow=name", "--retry", "data"])
        .run_no_wait();

    child
        .delay(1500)
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);
}

// TODO: Add test for the warning `--pid=PID is not supported on this system`
#[test]
fn test_args_when_settings_check_warnings_then_shows_warnings() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_data = "file data\n";
    at.write("data", file_data);

    let expected_stdout = format!(
        "tail: warning: --retry ignored; --retry is useful only when following\n\
        {file_data}"
    );
    scene
        .ucmd()
        .args(&["--retry", "data"])
        .stderr_to_stdout()
        .succeeds()
        .stdout_only(expected_stdout);

    let expected_stdout = format!(
        "tail: warning: PID ignored; --pid=PID is useful only when following\n\
        {file_data}"
    );
    scene
        .ucmd()
        .args(&["--pid=0", "data"])
        .stderr_to_stdout()
        .succeeds()
        .stdout_only(expected_stdout);

    let expected_stdout = format!(
        "tail: warning: --retry ignored; --retry is useful only when following\n\
        tail: warning: PID ignored; --pid=PID is useful only when following\n\
        {file_data}"
    );
    scene
        .ucmd()
        .args(&["--pid=1000", "--retry", "data"])
        .stderr_to_stdout()
        .succeeds()
        .stdout_only(&expected_stdout);
    scene
        .ucmd()
        .args(&["--pid=1000", "--pid=1000", "--retry", "data"])
        .stderr_to_stdout()
        .succeeds()
        .stdout_only(expected_stdout);
}

#[test]
fn test_args_when_settings_check_warnings_follow_retry() {
    let scene = TestScenario::new(util_name!());
    let file_data = "file data\n";
    scene.fixtures.write("data", file_data);

    if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        scene
            .ucmd()
            .args(&["--follow=descriptor", "--retry", "data"])
            .stderr_to_stdout()
            .fails_with_code(1)
            .stdout_only(format!(
                "tail: warning: --retry only effective for the initial open\n\
                {file_data}\
                tail: follow mode is not supported on this platform\n"
            ));
        return;
    }

    let expected_stdout = format!(
        "tail: warning: --retry only effective for the initial open\n\
        {file_data}"
    );
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "--retry", "data"])
        .stderr_to_stdout()
        .run_no_wait();

    child
        .delay(500)
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);
}

/// TODO: Write similar tests for windows
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_args_when_settings_check_warnings_follow_indefinitely_then_warning() {
    let scene = TestScenario::new(util_name!());

    let file_data = "file data\n";
    scene.fixtures.write("data", file_data);

    let expected_stdout = "==> 'standard input' <==\n";
    let expected_stderr = "tail: warning: following standard input indefinitely is ineffective\n";

    // `tail -f - data` (without any redirect) would also print this warning in a terminal but we're
    // not attached to a `tty` in the ci, so it's not possible to setup a test case for this
    // particular usage. However, setting stdin to a `tty` behaves equivalently and we're faking an
    // attached `tty` that way.

    // testing here that the warning is printed to stderr
    // tail -f - data < /dev/ptmx
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "-", "data"])
        .set_stdin(File::open(text::DEV_PTMX).unwrap())
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stderr_is(expected_stderr)
        .stdout_is(expected_stdout);

    let expected_stdout = "tail: warning: following standard input indefinitely is ineffective\n\
                                 ==> 'standard input' <==\n";
    // same like above but this time the order of the output matters and we're redirecting stderr to
    // stdout
    // tail -f - data < /dev/ptmx
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "-", "data"])
        .set_stdin(File::open(text::DEV_PTMX).unwrap())
        .stderr_to_stdout()
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);

    let expected_stdout = format!(
        "tail: warning: following standard input indefinitely is ineffective\n\
        ==> data <==\n\
        {file_data}\n\
        ==> 'standard input' <==\n"
    );
    // tail -f data - < /dev/ptmx
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "data", "-"])
        .set_stdin(File::open(text::DEV_PTMX).unwrap())
        .stderr_to_stdout()
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);

    let expected_stdout = "tail: warning: following standard input indefinitely is ineffective\n\
                                 ==> 'standard input' <==\n";
    // tail -f - - < /dev/ptmx
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "-", "-"])
        .set_stdin(File::open(text::DEV_PTMX).unwrap())
        .stderr_to_stdout()
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);

    let expected_stdout = "tail: warning: following standard input indefinitely is ineffective\n\
                                 ==> 'standard input' <==\n";
    // tail -f - - data < /dev/ptmx
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "-", "-", "data"])
        .set_stdin(File::open(text::DEV_PTMX).unwrap())
        .stderr_to_stdout()
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);

    let expected_stdout = "tail: warning: following standard input indefinitely is ineffective\n\
                                 ==> 'standard input' <==\n";
    // tail --pid=100000 -f - data < /dev/ptmx
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "--pid=100000", "-", "data"])
        .set_stdin(File::open(text::DEV_PTMX).unwrap())
        .stderr_to_stdout()
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_args_when_settings_check_warnings_follow_indefinitely_then_no_warning() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    #[cfg(target_vendor = "apple")]
    let delay = 1000;
    #[cfg(not(target_vendor = "apple"))]
    let delay = 500;

    let file_data = "file data\n";
    let fifo_data = "fifo data\n";
    let fifo_name = "fifo";
    let file_name = "data";
    at.write(file_name, file_data);
    at.write(fifo_name, fifo_data);

    let pipe_data = "pipe data";
    let expected_stdout = format!(
        "==> 'standard input' <==\n\
        {pipe_data}\n\
        ==> {file_name} <==\n\
        {file_data}"
    );
    let mut child = scene
        .ucmd()
        .args(&["--follow=descriptor", "-", file_name])
        .pipe_in(pipe_data)
        .stderr_to_stdout()
        .run_no_wait();

    child.make_assertion_with_delay(delay).is_alive();
    child
        .kill()
        .make_assertion_with_delay(delay)
        .with_current_output()
        .stdout_only(expected_stdout);

    // Test with regular file instead of /dev/tty
    // Fails currently on macos with
    // Diff < left / right > :
    // <tail: cannot open 'standard input' for reading: No such file or directory
    // >==> 'standard input' <==
    // >fifo data
    // >
    //  ==> data <==
    //  file data
    #[cfg(not(target_vendor = "apple"))]
    {
        let expected_stdout = format!(
            "==> 'standard input' <==\n\
        {fifo_data}\n\
        ==> {file_name} <==\n\
        {file_data}"
        );
        let mut child = scene
            .ucmd()
            .args(&["--follow=descriptor", "-", file_name])
            .set_stdin(File::open(at.plus(fifo_name)).unwrap())
            .stderr_to_stdout()
            .run_no_wait();

        child.make_assertion_with_delay(delay).is_alive();
        child
            .kill()
            .make_assertion_with_delay(delay)
            .with_current_output()
            .stdout_only(expected_stdout);

        let expected_stdout = format!(
            "==> 'standard input' <==\n\
        {fifo_data}\n\
        ==> {file_name} <==\n\
        {file_data}"
        );
        let mut child = scene
            .ucmd()
            .args(&["--follow=descriptor", "--pid=0", "-", file_name])
            .set_stdin(File::open(at.plus(fifo_name)).unwrap())
            .stderr_to_stdout()
            .run_no_wait();

        child.make_assertion_with_delay(delay).is_alive();
        child
            .kill()
            .make_assertion_with_delay(delay)
            .with_current_output()
            .stdout_only(expected_stdout);
    }
}

/// The expected test outputs come from gnu's tail.
#[test]
#[ignore = "disabled until fixed"]
fn test_follow_when_files_are_pointing_to_same_relative_file_and_data_is_appended() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_data = "file data";
    let relative_path_name = "data";

    at.write(relative_path_name, file_data);
    let absolute_path = at.plus("data").canonicalize().unwrap();

    // run with relative path first and then the absolute path
    let mut child = scene
        .ucmd()
        .args(&[
            "--follow=name",
            relative_path_name,
            absolute_path.to_str().unwrap(),
        ])
        .run_no_wait();

    let more_data = "more data";
    child.delay(500);

    at.append(relative_path_name, more_data);

    let expected_stdout = format!(
        "==> {0} <==\n\
        {1}\n\
        ==> {2} <==\n\
        {1}\n\
        ==> {0} <==\n\
        {3}",
        relative_path_name,
        file_data,
        absolute_path.to_str().unwrap(),
        more_data
    );

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stderr_only(expected_stdout);

    // run with absolute path first and then the relative path
    at.write(relative_path_name, file_data);
    let mut child = scene
        .ucmd()
        .args(&[
            "--follow=name",
            absolute_path.to_str().unwrap(),
            relative_path_name,
        ])
        .run_no_wait();

    child.delay(500);
    let more_data = "more data";
    at.append(relative_path_name, more_data);

    let expected_stdout = format!(
        "==> {0} <==\n\
        {1}\n\
        ==> {2} <==\n\
        {1}\n\
        ==> {0} <==\n\
        {3}",
        absolute_path.to_str().unwrap(),
        file_data,
        relative_path_name,
        more_data
    );

    child
        .make_assertion_with_delay(DEFAULT_SLEEP_INTERVAL_MILLIS)
        .is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);
}

/// The expected test outputs come from gnu's tail.
#[test]
#[ignore = "disabled until fixed"]
fn test_follow_when_files_are_pointing_to_same_relative_file_and_file_is_truncated() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_data = "file data";
    let relative_path_name = "data";

    at.write(relative_path_name, file_data);
    let absolute_path = at.plus("data").canonicalize().unwrap();

    let mut child = scene
        .ucmd()
        .args(&[
            "--follow=descriptor",
            "--max-unchanged-stats=1",
            "--sleep-interval=0.1",
            relative_path_name,
            absolute_path.to_str().unwrap(),
        ])
        .stderr_to_stdout()
        .run_no_wait();

    child.delay(500);
    let less_data = "less";
    at.write(relative_path_name, "less");

    let expected_stdout = format!(
        "==> {0} <==\n\
        {1}\n\
        ==> {2} <==\n\
        {1}{4}: {0}: file truncated\n\
        \n\
        ==> {0} <==\n\
        {3}",
        relative_path_name,              // 0
        file_data,                       // 1
        absolute_path.to_str().unwrap(), // 2
        less_data,                       // 3
        scene.util_name                  // 4
    );

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);
}

/// The expected test outputs come from gnu's tail.
#[test]
#[cfg(unix)]
#[ignore = "disabled until fixed"]
fn test_follow_when_file_and_symlink_are_pointing_to_same_file_and_append_data() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_data = "file data";
    let path_name = "data";
    let link_name = "link";

    at.write(path_name, file_data);
    at.symlink_file(path_name, link_name);

    let mut child = scene
        .ucmd()
        .args(&[
            "--follow=descriptor",
            "--max-unchanged-stats=1",
            "--sleep-interval=0.1",
            path_name,
            link_name,
        ])
        .run_no_wait();

    child.delay(500);
    let more_data = "more data";
    at.append(path_name, more_data);

    let expected_stdout = format!(
        "==> {path_name} <==\n\
        {file_data}\n\
        ==> {link_name} <==\n\
        {file_data}\n\
        ==> {path_name} <==\n\
        {more_data}\n\
        ==> {link_name} <==\n\
        {more_data}"
    );

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);

    at.write(path_name, file_data);
    let mut child = scene
        .ucmd()
        .args(&[
            "--follow=descriptor",
            "--max-unchanged-stats=1",
            "--sleep-interval=0.1",
            link_name,
            path_name,
        ])
        .run_no_wait();

    child.delay(500);
    let more_data = "more data";
    at.append(path_name, more_data);

    let expected_stdout = format!(
        "==> {link_name} <==\n\
        {file_data}\n\
        ==> {path_name} <==\n\
        {file_data}\n\
        ==> {link_name} <==\n\
        {more_data}\n\
        ==> {path_name} <==\n\
        {more_data}"
    );

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_only(expected_stdout);
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_args_when_directory_given_shorthand_big_f_together_with_retry() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dirname = "dir";
    at.mkdir(dirname);
    let expected_stderr = format!(
        "tail: error reading '{dirname}': Is a directory\n\
         tail: {dirname}: cannot follow end of this type of file\n"
    );
    let mut child = scene.ucmd().args(&["-F", "--retry", "dir"]).run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stderr_only(&expected_stderr);

    let mut child = scene.ucmd().args(&["--retry", "-F", "dir"]).run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stderr_only(expected_stderr);
}

/// Fails on macos sometimes with
/// Diff < left / right > :
/// ==> data <==
/// file data
/// ==> /absolute/path/to/data <==
/// <file datasame data
/// >file data
///
/// Fails on windows with
/// Diff < left / right > :
//  ==> data <==
//  file data
//  ==> \\?\C:\Users\runneradmin\AppData\Local\Temp\.tmpi6lNnX\data <==
// >file data
// <
//
// Fails on freebsd with
// Diff < left / right > :
//  ==> data <==
//  file data
//  ==> /tmp/.tmpZPXPlS/data <==
// >file data
// <
#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(all(
    not(target_vendor = "apple"),
    not(windows),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(feature = "selinux") // flaky
))]
fn test_follow_when_files_are_pointing_to_same_relative_file_and_file_stays_same_size() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_data = "file data";
    let relative_path_name = "data";

    at.write(relative_path_name, file_data);
    let absolute_path = scene.fixtures.plus("data").canonicalize().unwrap();

    let mut child = scene
        .ucmd()
        .args(&[
            "--follow=descriptor",
            "--max-unchanged-stats=1",
            "--sleep-interval=0.1",
            relative_path_name,
            absolute_path.to_str().unwrap(),
        ])
        .run_no_wait();

    let expected_stdout = format!(
        "==> {0} <==\n\
        {1}\n\
        ==> {2} <==\n\
        {1}",
        relative_path_name,              // 0
        file_data,                       // 1
        absolute_path.to_str().unwrap(), // 2
    );

    wait_for_output(&mut child, &expected_stdout, "");
    let same_data = "same data"; // equal size to file_data
    // Overwrite in place: at.write() briefly truncates the file to zero bytes.
    let mut file = File::options().write(true).open(&absolute_path).unwrap();
    file.write_all(same_data.as_bytes()).unwrap();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stdout_only(expected_stdout);
}

#[rstest]
#[case::underscore_delimiter("1_000")]
#[case::only_point(".")]
#[case::space_in_primes("' '")]
#[case::space(" ")]
#[case::empty("")]
#[case::comma_separator("0,0")]
#[case::words_nominator_fract("one.zero")]
#[case::words_fract(".zero")]
#[case::words_nominator("one.")]
#[case::two_points("0..0")]
#[case::seconds_unit("1.0s")]
#[case::circumflex_exponent("1.0e^1000")]
fn test_args_sleep_interval_when_illegal_argument_then_usage_error(#[case] sleep_interval: &str) {
    new_ucmd!()
        .args(&["--sleep-interval", sleep_interval])
        .fails_with_code(1)
        .usage_error(format!("invalid number of seconds: '{sleep_interval}'"));
}

#[test]
fn test_tail_obsolete_plus_bytes() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("+2c")
        .pipe_in("wxyz")
        .succeeds()
        .stdout_only("xyz");
    scene
        .ucmd()
        .arg("+8c")
        .pipe_in("wxyz")
        .succeeds()
        .stdout_only("");
    scene
        .ucmd()
        .arg("+c")
        .pipe_in(format!("x{}z", "y".repeat(10)))
        .succeeds()
        .stdout_only("yyz");
}

#[test]
fn test_tail_obsolete_bytes() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("-1c")
        .pipe_in("wxyz")
        .succeeds()
        .stdout_only("z");
    scene
        .ucmd()
        .arg("-9c")
        .pipe_in("wxyz")
        .succeeds()
        .stdout_only("wxyz");
    scene
        .ucmd()
        .arg("-12c")
        .pipe_in(format!("x{}z", "y".repeat(12)))
        .succeeds()
        .stdout_only(format!("{}z", "y".repeat(11)));
}

#[test]
fn test_tail_obsolete_lines() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("-1l")
        .pipe_in("x")
        .succeeds()
        .stdout_only("x");
    scene
        .ucmd()
        .arg("-1l")
        .pipe_in("x\ny\n")
        .succeeds()
        .stdout_only("y\n");
    scene
        .ucmd()
        .arg("-1l")
        .pipe_in("x\ny")
        .succeeds()
        .stdout_only("y");
    scene
        .ucmd()
        .arg("-l")
        .pipe_in(format!("x{}z", "y\n".repeat(10)))
        .succeeds()
        .stdout_only(format!("{}z", "y\n".repeat(9)));
}

#[test]
fn test_tail_obsolete_plus_lines() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("+1l")
        .pipe_in("x\ny\n")
        .succeeds()
        .stdout_only("x\ny\n");
    scene
        .ucmd()
        .arg("+2l")
        .pipe_in("x\ny\n")
        .succeeds()
        .stdout_only("y\n");
    scene
        .ucmd()
        .arg("+l")
        .pipe_in(format!("x\n{}z", "y\n".repeat(10)))
        .succeeds()
        .stdout_only("y\ny\nz");
}

#[test]
fn test_tail_obsolete_number() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("-1")
        .pipe_in("x")
        .succeeds()
        .stdout_only("x");
    scene
        .ucmd()
        .arg("-1")
        .pipe_in("x\ny\n")
        .succeeds()
        .stdout_only("y\n");
    scene
        .ucmd()
        .arg("-1")
        .pipe_in("x\ny")
        .succeeds()
        .stdout_only("y");
}

#[test]
fn test_tail_obsolete_plus_number() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("+1")
        .pipe_in("x\ny\n")
        .succeeds()
        .stdout_only("x\ny\n");
    scene
        .ucmd()
        .arg("+2")
        .pipe_in("x\ny\n")
        .succeeds()
        .stdout_only("y\n");
}

#[test]
fn test_tail_obsolete_blocks() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("-b")
        .pipe_in("x\n".repeat(512 * 10 / 2 + 1))
        .succeeds()
        .stdout_only("x\n".repeat(512 * 10 / 2));
}

#[test]
fn test_tail_obsolete_error_cases() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .arg("+cl")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: cannot open '+cl' for reading: No such file or directory\n");
    scene
        .ucmd()
        .arg("-cl")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: invalid number of bytes: 'l'\n");
    scene
        .ucmd()
        .arg("+2cz")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: cannot open '+2cz' for reading: No such file or directory\n");
    scene
        .ucmd()
        .arg("-2cX")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: option used in invalid context -- 2\n");
    scene
        .ucmd()
        .arg("-c99999999999999999999")
        .pipe_in("x")
        .succeeds()
        .stdout_is("x");
    scene
        .ucmd()
        .arg("-c --")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: invalid number of bytes: '-'\n");
    scene
        .ucmd()
        .arg("-5cz")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: option used in invalid context -- 5\n");
    // Large obsolete-syntax numbers clamp to u64::MAX
    scene
        .ucmd()
        .arg("-9999999999999999999b")
        .pipe_in("x")
        .succeeds()
        .stdout_is("x");
    scene
        .ucmd()
        .arg("-999999999999999999999b")
        .pipe_in("x")
        .succeeds()
        .stdout_is("x");
}

#[test]
fn test_tail_obsolete_bare_c_needs_posix_1992() {
    new_ucmd!()
        .ignore_stdin_write_error()
        .arg("-c")
        .pipe_in("abcdefghijkl")
        .fails_with_code(1)
        .no_stdout();
    new_ucmd!()
        .ignore_stdin_write_error()
        .env("_POSIX2_VERSION", "200809")
        .arg("-c")
        .pipe_in("abcdefghijkl")
        .fails_with_code(1)
        .no_stdout();
    new_ucmd!()
        .env("_POSIX2_VERSION", "199209")
        .arg("-c")
        .pipe_in("abcdefghijkl")
        .succeeds()
        .stdout_only("cdefghijkl");
}

#[test]
fn test_tail_obsolete_plus_is_a_file_under_posix_2001() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("+2", "file\n");
    ucmd.ignore_stdin_write_error()
        .env("_POSIX2_VERSION", "200112")
        .arg("+2")
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_only("file\n");
    new_ucmd!()
        .env("_POSIX2_VERSION", "200809")
        .arg("+2")
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_only("b\n");
    new_ucmd!()
        .env("_POSIX2_VERSION", "199209")
        .arg("+2")
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_only("b\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_tail_obsolete_f_flag() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "file";
    at.touch(source);
    let mut p = scene.ucmd().args(&["+f", source]).run_no_wait();
    p.make_assertion_with_delay(500).is_alive();
    p.kill().make_assertion().with_all_output().no_output();

    let mut p = scene
        .ucmd()
        .set_stdin(Stdio::piped())
        .arg("+f")
        .run_no_wait();
    p.make_assertion_with_delay(500).is_alive();
    p.kill().make_assertion().with_all_output().no_output();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_tail_obsolete_bytes_follow_stdin() {
    // `-f` is ignored when stdin is a pipe, so tail exits after printing.
    new_ucmd!()
        .arg("-cf")
        .pipe_in("abcdefghijklmnop\n")
        .succeeds()
        .stdout_only("hijklmnop\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_tail_obsolete_bytes_follow() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("file", "abcdefghijklmnop\n");
    let mut p = scene.ucmd().args(&["-cf", "file"]).run_no_wait();
    p.make_assertion_with_delay(500).is_alive();
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_only("hijklmnop\n");

    scene
        .ucmd()
        .arg("-c")
        .arg("f")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: invalid number of bytes: 'f'\n");

    scene
        .ucmd()
        .args(&["-5ff", "file"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: option used in invalid context -- 5\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_obsolete_encoding_unix() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let invalid_utf8_arg = OsStr::from_bytes(&[b'-', INVALID_UTF8, b'b']);

    scene
        .ucmd()
        .arg(invalid_utf8_arg)
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: bad argument encoding: $'-\\x80'$'b'\n");
}

#[test]
#[cfg(windows)]
fn test_obsolete_encoding_windows() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let scene = TestScenario::new(util_name!());
    let invalid_utf16_arg = OsString::from_wide(&['-' as u16, INVALID_UTF16, 'b' as u16]);

    scene
        .ucmd()
        .arg(&invalid_utf16_arg)
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("tail: bad argument encoding: \"-`u{D800}b\"\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_following_with_pid() {
    use std::process::Command;

    let ts = TestScenario::new(util_name!());

    // Plain seconds: a "d" suffix is a GNU extension the BSD sleep rejects.
    #[cfg(not(windows))]
    let mut sleep_command = Command::new("sleep")
        .arg("100000")
        .stdin(Stdio::null())
        .spawn()
        .expect("failed to start sleep command");
    #[cfg(windows)]
    let mut sleep_command = Command::new("powershell")
        .arg("-Command")
        .arg("Start-Sleep -Seconds 999")
        .spawn()
        .expect("failed to start sleep command");

    let sleep_pid = sleep_command.id();

    let at = &ts.fixtures;
    at.touch("f");
    // when -f is specified, tail should die after
    // the pid from --pid also dies
    let mut child = ts
        .ucmd()
        .args(&[
            "--pid",
            &sleep_pid.to_string(),
            "-f",
            at.plus("f").to_str().unwrap(),
        ])
        .stderr_to_stdout()
        .run_no_wait();
    child.make_assertion_with_delay(2000).is_alive();

    #[cfg(not(windows))]
    Command::new("kill")
        .arg("-9")
        .arg(sleep_pid.to_string())
        .output()
        .expect("failed to kill sleep command");
    #[cfg(windows)]
    Command::new("taskkill")
        .arg("/PID")
        .arg(sleep_pid.to_string())
        .arg("/F")
        .output()
        .expect("failed to kill sleep command");

    let _ = sleep_command.wait();

    child.make_assertion_with_delay(2000).is_not_alive();

    child.kill();
}

// This error was first detected when running tail so tail is used here but
// should fail with any command that takes piped input.
// See also https://github.com/uutils/coreutils/issues/3895
#[test]
#[cfg_attr(not(feature = "expensive_tests"), ignore = "")]
fn test_when_piped_input_then_no_broken_pipe() {
    let ts = TestScenario::new("tail");
    for i in 0..10000 {
        dbg!(i);
        let test_string = "a\nb\n";
        ts.ucmd()
            .args(&["-n", "0"])
            .pipe_in(test_string)
            .succeeds()
            .no_output();
    }
}

#[test]
#[cfg(unix)]
fn test_when_output_closed_then_no_broken_pipe() {
    let (at, mut cmd) = at_and_ucmd!();
    at.make_file("input").set_len(10_000_000).unwrap();

    let mut child = cmd
        .args(&["-c", "10000000", "input"])
        .set_stdout(Stdio::piped())
        .run_no_wait();
    // Dropping the stdout should not lead to an error.
    // The "Broken pipe" error should be silently ignored.
    child.close_stdout();
    child.wait().unwrap().fails_silently();
}

#[test]
fn test_when_output_closed_then_no_broken_pipe_with_verbose_header() {
    let (at, mut cmd) = at_and_ucmd!();
    at.make_file("input").set_len(10_000_000).unwrap();

    let mut child = cmd
        .args(&["-v", "-c", "10000000", "input"])
        .set_stdout(Stdio::piped())
        .run_no_wait();
    // Dropping the stdout should not lead to an error, even when the first
    // write is the "==> input <==" header rather than file content.
    child.close_stdout();
    child.wait().unwrap().fails_silently();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_when_output_closed_then_no_broken_pipe_while_following() {
    let (at, mut cmd) = at_and_ucmd!();
    at.write("input", "line1\n");

    let mut child = cmd
        .args(&["-f", "input"])
        .set_stdout(Stdio::piped())
        .run_no_wait();
    // Dropping the stdout should not lead to an error once new data
    // arrives for the followed file to write out.
    child.close_stdout();
    at.append("input", "line2\n");
    child.wait().unwrap().fails_silently();
}

#[test]
fn test_child_when_run_with_stderr_to_stdout() {
    let ts = TestScenario::new("tail");
    let at = &ts.fixtures;

    at.write("data", "file data\n");

    let expected_stdout = "==> data <==\n\
                                file data\n\
                                tail: cannot open 'missing' for reading: No such file or directory\n";
    ts.ucmd()
        .args(&["data", "missing"])
        .stderr_to_stdout()
        .fails()
        .stdout_only(expected_stdout);
}

#[cfg(target_os = "linux")]
#[uutests::wasip2_ignore(StreamWriteGenericIoError)]
#[test]
fn test_failed_write_is_reported() {
    new_ucmd!()
        .pipe_in("hello")
        .set_stdout(File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("tail: No space left on device\n");
}

#[cfg(target_os = "linux")]
#[uutests::wasip2_ignore(StreamWriteGenericIoError)]
#[test]
fn test_multiple_input_files_failed_write_is_reported() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("file1", "first file contents\n");
    at.write("file2", "second file contents\n");

    ucmd.args(&["file1", "file2"])
        .set_stdout(File::create("/dev/full").unwrap())
        .fails()
        .stderr_contains("tail: No space left on device")
        .stderr_does_not_contain("panicked");
}

#[cfg(target_os = "linux")]
#[test]
fn test_failed_warning_write_is_reported() {
    new_ucmd!()
        .args(&["--pid=0", "/dev/null"])
        .set_stderr(File::create("/dev/full").unwrap())
        .fails_with_code(1);
}

#[cfg(target_os = "linux")]
#[uutests::wasip2_ignore(StreamWriteGenericIoError)]
#[test]
fn test_failed_write_is_reported_on_seekable_input() {
    let ts = TestScenario::new("tail");
    let at = &ts.fixtures;

    at.write("bigfile", &"x\n".repeat(1_100_000));

    ts.ucmd()
        .arg("bigfile")
        .set_stdout(File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("tail: No space left on device\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_dev_zero() {
    new_ucmd!()
        .args(&["-c", "1", "/dev/zero"])
        .succeeds()
        .stdout_only("\0");
}

#[test]
fn tail_n_lines_with_emoji() {
    new_ucmd!()
        .args(&["-n", "1"])
        .pipe_in("a\n💐\n")
        .succeeds()
        .stdout_only("💐\n");
}

#[test]
fn test_tail_bytes_exceeds_file_size() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Should be > 4096 bytes (block size can vary):
    at.write("test_file.txt", &"x".repeat(5000));

    ts.ucmd()
        .arg("-c")
        .arg("1048576")
        .arg("test_file.txt")
        .succeeds()
        .stdout_only("x".repeat(5000));
}

#[test]
#[cfg(target_os = "linux")]
fn test_follow_pipe_f() {
    new_ucmd!()
        .args(&["-f", "-c3", "-s.1", "--max-unchanged-stats=1"])
        .pipe_in("foo\n")
        .succeeds()
        .stdout_only("oo\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_stdout_pipe_close() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "line1\nline2\n");

    let mut child = ucmd
        .args(&["-f", "-s.1", "--max-unchanged-stats=1", "f"])
        .set_stdout(Stdio::piped())
        .run_no_wait();

    child.stdout_exact_bytes(6); // read "line1\n"
    child.close_stdout();
    child.delay(2000).make_assertion().is_not_alive();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[rstest]
#[cfg(all(unix, not(any(target_os = "fuchsia", target_os = "redox"))))]
fn test_follow_character_device_reads_new_data(
    #[values("-f", "-F")] follow: &str,
    #[values(false, true)] use_polling: bool,
) {
    let (path, mut controller, _replica) = uutests::util::pty_path();
    let ts = TestScenario::new(util_name!());
    ts.fixtures.touch("other");
    let mut command = ts.ucmd();
    command.args(&["-q", "-n0", "-s.1", follow, &path, "other"]);
    if use_polling {
        command.arg("--use-polling");
    }
    let mut child = command.run_no_wait();

    // A partial line also checks that output is flushed.
    write_pty_after_eof(&mut controller, b"new data");
    assert!(
        wait_for_stdout(&mut child, "new data"),
        "device input was not read"
    );
    // A quiet device must not block output from the other input.
    ts.fixtures.append("other", "other file\n");
    let received = wait_for_stdout(&mut child, "new dataother file\n");
    let result = child.kill().make_assertion().with_all_output();
    assert!(received, "the other input stalled");
    result.stdout_is("new dataother file\n").no_stderr();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_follow_character_device_continuous_input() {
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    let ts = TestScenario::new(util_name!());
    ts.fixtures.symlink_file("/dev/null", "input");
    ts.fixtures.write("other", "ready\n");
    let mut process = ts.cmd("sleep").arg("60").run_no_wait();
    let (mut output, writer) = UnixStream::pair().unwrap();
    output
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut command = ts.ucmd();
    // Bound memory use if a regression buffers continuous input indefinitely.
    #[cfg(target_os = "linux")]
    command.limit(rlimit::Resource::AS, 200 * 1024 * 1024, 200 * 1024 * 1024);
    let mut child = command
        .args(&["-q", "-n1", "-s60", "-F", "input", "other"])
        .arg(format!("--pid={}", process.id()))
        .limit(rlimit::Resource::CORE, 0, 0)
        .set_stdout(OwnedFd::from(writer))
        .run_no_wait();
    let mut ready = [0; 6];
    output.read_exact(&mut ready).unwrap();
    assert_eq!(&ready, b"ready\n");

    ts.fixtures.symlink_file("/dev/zero", "replacement");
    ts.fixtures.rename("replacement", "input");
    // Read several batches without waiting for the 60-second polling interval.
    let mut zeros = vec![1; 256 * 1024];
    output.read_exact(&mut zeros).unwrap();
    assert!(zeros.iter().all(|byte| *byte == 0));

    ts.fixtures.append("other", "other file\n");
    let mut marker = Vec::new();
    let mut buffer = [0; 8192];
    let deadline = Instant::now() + Duration::from_secs(5);
    while marker.len() < b"other file\n".len() && Instant::now() < deadline {
        let count = output.read(&mut buffer).unwrap();
        if count == 0 {
            break;
        }
        marker.extend(buffer[..count].iter().copied().filter(|byte| *byte != 0));
    }
    assert_eq!(marker, b"other file\n", "the other input stalled");

    process.kill();
    // Drain stdout so output backpressure cannot prevent the next PID check.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if output.read(&mut buffer).unwrap() == 0 {
            break;
        }
    }
    while child.is_alive() && Instant::now() < deadline {
        child.delay(10);
    }
    assert!(
        child.is_not_alive(),
        "continuous device input blocked --pid"
    );
    child
        .wait()
        .unwrap()
        .success()
        .stderr_contains("'input' has been replaced");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[rstest]
#[cfg(target_os = "linux")]
fn test_follow_character_device_stdin_keeps_inherited_access(
    #[values(false, true)] use_polling: bool,
) {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    if rustix::process::geteuid().is_root() {
        return;
    }
    let (path, mut controller, replica) = uutests::util::pty_path();
    let permissions = replica.metadata().unwrap().permissions();
    let ts = TestScenario::new(util_name!());
    // Linux resolves redirected stdin through /proc/self/fd/0. It must keep
    // using that descriptor when the resolved device can no longer be opened.
    set_permissions(&path, Permissions::from_mode(0o0)).unwrap();
    let mut command = ts.ucmd();
    command
        .args(&["-q", "-n0", "-s.01", "-f", "-", "/dev/null"])
        .set_stdin(replica);
    if use_polling {
        command.arg("--use-polling");
    }
    let mut child = command.run_no_wait();
    write_pty_after_eof(&mut controller, b"device");
    let received = wait_for_stdout(&mut child, "device");
    set_permissions(&path, permissions).unwrap();
    let result = child.kill().make_assertion().with_all_output();
    assert!(received, "inherited device input was not read");
    result.stdout_is("device");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_follow_character_device_keeps_file_notifications() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.write("f", "ready\n");
    let mut child = ts
        .ucmd()
        .args(&["-q", "-n1", "-s60", "-f", "/dev/null", "f"])
        .run_no_wait();
    assert!(wait_for_stdout(&mut child, "ready\n"));

    // An append should arrive without waiting for the device's polling interval.
    ts.fixtures.append("f", "new data\n");
    let received = wait_for_stdout(&mut child, "ready\nnew data\n");
    let result = child.kill().make_assertion().with_all_output();
    assert!(received, "file notification was not handled promptly");
    result.stdout_is("ready\nnew data\n").no_stderr();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[rstest]
#[cfg(target_os = "linux")]
#[case::owned(false, false)]
#[case::owned_same_as_stdin(false, true)]
#[case::inherited(true, true)]
fn test_follow_character_device_read_flags(
    #[case] inherited: bool,
    #[case] same_as_stdin: bool,
    #[values(false, true)] use_polling: bool,
) {
    use rustix::fs::{OFlags, fcntl_getfl};

    let (path, mut controller, replica) = uutests::util::pty_path();
    let flags = fcntl_getfl(&replica).unwrap();
    assert!(!flags.contains(OFlags::NONBLOCK));
    let ts = TestScenario::new(util_name!());
    ts.fixtures.touch("other");
    let mut command = ts.ucmd();
    command.args(&["-q", "-n0", "-s.01", "-f"]);
    if inherited {
        command.arg("-");
    } else {
        command.arg(&path);
    }
    if same_as_stdin {
        command.set_stdin(replica.try_clone().unwrap());
    }
    command.arg("other");
    if use_polling {
        command.arg("--use-polling");
    }
    let mut child = command.run_no_wait();
    write_pty_after_eof(&mut controller, b"device");
    let received = wait_for_stdout(&mut child, "device");
    let device_flags = tail_input_flags(child.id(), Path::new(&path));
    let result = child.kill().make_assertion().with_all_output();

    assert!(received, "device input was not read");
    let device_flags = device_flags
        .unwrap()
        .expect("tail did not keep the device open");
    assert_eq!(device_flags & OFlags::NONBLOCK.bits() != 0, !inherited);
    assert_eq!(fcntl_getfl(&replica).unwrap(), flags);
    result.stdout_is("device");
    if inherited {
        result.stderr_is("tail: warning: following standard input indefinitely is ineffective\n");
    } else {
        result.no_stderr();
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[rstest]
#[cfg(all(unix, not(any(target_os = "fuchsia", target_os = "redox"))))]
fn test_follow_character_device_stdin_alias_keeps_flags(#[values(false, true)] use_polling: bool) {
    use rustix::fs::{OFlags, fcntl_getfl};

    let (_path, mut controller, replica) = uutests::util::pty_path();
    let flags = fcntl_getfl(&replica).unwrap();
    assert!(!flags.contains(OFlags::NONBLOCK));
    let ts = TestScenario::new(util_name!());
    let mut command = ts.ucmd();
    command
        .args(&["-n0", "-s.01", "-f", "/dev/fd/0"])
        .set_stdin(replica.try_clone().unwrap());
    if use_polling {
        command.arg("--use-polling");
    }
    let mut child = command.run_no_wait();
    write_pty_after_eof(&mut controller, b"device");
    let received = wait_for_stdout(&mut child, "device");
    let result = child.kill().make_assertion().with_all_output();

    assert!(received, "device input through stdin's alias was not read");
    assert_eq!(fcntl_getfl(&replica).unwrap(), flags);
    result.stdout_is("device").no_stderr();
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[rstest]
#[case("-f", "deviceold", false)]
#[case("-F", "devicenew", false)]
#[case("-F", "deviceregular\nmore\n", true)]
#[cfg(all(unix, not(any(target_os = "fuchsia", target_os = "redox"))))]
fn test_follow_character_device_retargeted_in_unreadable_parent(
    #[case] follow: &str,
    #[case] expected: &str,
    #[case] replacement_is_file: bool,
    #[values(false, true)] use_polling: bool,
) {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let (path, mut controller, _replica) = uutests::util::pty_path();
    let (new_path, mut new_controller, _new_replica) = uutests::util::pty_path();
    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("dir");
    ts.fixtures.symlink_file(&path, "dir/input");
    // Allow replacing the name while preventing a native parent-directory watch.
    ts.fixtures.set_mode("dir", 0o333);
    let mut command = ts.ucmd();
    command.args(&["-n0", "-s.1", follow, "dir/input"]);
    if use_polling {
        command.arg("--use-polling");
    }
    let mut child = command.run_no_wait();
    write_pty_after_eof(&mut controller, b"device");
    let ready = wait_for_stdout(&mut child, "device");
    let received = if ready {
        if replacement_is_file {
            ts.fixtures.write("replacement", "regular\n");
            ts.fixtures.rename("replacement", "dir/input");
            let reopened = wait_for_stdout(&mut child, "deviceregular\n");
            ts.fixtures.append("dir/input", "more\n");
            reopened && wait_for_stdout(&mut child, expected)
        } else {
            ts.fixtures.symlink_file(&new_path, "replacement");
            ts.fixtures.rename("replacement", "dir/input");
            write_pty_after_eof(&mut new_controller, b"new");
            // Descriptor following must keep reading the original device.
            write_pty_after_eof(&mut controller, b"old");
            wait_for_stdout(&mut child, expected)
        }
    } else {
        false
    };
    ts.fixtures.set_mode("dir", 0o700);
    let result = child.kill().make_assertion().with_all_output();
    assert!(ready, "initial device data was not read");
    assert!(received, "retargeted device input was not read");
    result.stdout_is(expected);
    if follow == "-F" {
        result.stderr_contains("'dir/input' has been replaced;  following new file");
    } else {
        result.no_stderr();
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_character_device_polling_does_not_read_siblings() {
    use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

    let (path, mut controller, _replica) = uutests::util::pty_path();
    let ts = TestScenario::new(util_name!());
    ts.fixtures.symlink_file(&path, "input");
    ts.fixtures.write("unrelated", "leave this file alone\n");
    let events = inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).unwrap();
    inotify::add_watch(&events, ts.fixtures.plus("unrelated"), WatchFlags::ACCESS).unwrap();

    let mut child = ts
        .ucmd()
        .args(&["-n0", "-s.1", "-F", "--use-polling", "input"])
        .run_no_wait();
    write_pty_after_eof(&mut controller, b"device");
    let received = wait_for_stdout(&mut child, "device");
    let result = child.kill().make_assertion().with_all_output();
    assert!(received, "device input was not read");
    result.stdout_is("device").no_stderr();
    assert_eq!(
        rustix::io::read(&events, &mut [0_u8; 512]),
        Err(rustix::io::Errno::WOULDBLOCK),
        "polling a device must not read unrelated files in its directory"
    );
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[rstest]
#[cfg(all(unix, not(any(target_os = "fuchsia", target_os = "redox"))))]
fn test_follow_character_device_replaced_by_file(#[values(false, true)] use_polling: bool) {
    let (path, mut controller, _replica) = uutests::util::pty_path();
    let ts = TestScenario::new(util_name!());
    ts.fixtures.symlink_file(&path, "input");
    let mut command = ts.ucmd();
    command.args(&["-n0", "-s.1", "-F", "input"]);
    if use_polling {
        command.arg("--use-polling");
    }
    let mut child = command.run_no_wait();
    write_pty_after_eof(&mut controller, b"device");
    assert!(wait_for_stdout(&mut child, "device"));

    ts.fixtures.write("replacement", "regular\n");
    ts.fixtures.rename("replacement", "input");
    assert!(
        wait_for_stdout(&mut child, "deviceregular\n"),
        "replacement was not read"
    );
    ts.fixtures.append("input", "more\n");
    let received = wait_for_stdout(&mut child, "deviceregular\nmore\n");
    let result = child.kill().make_assertion().with_all_output();
    assert!(received, "replacement file notification was not handled");
    result
        .stdout_is("deviceregular\nmore\n")
        .stderr_contains("'input' has been replaced;  following new file");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_debug_flag_with_polling() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("f");

    let mut child = ts
        .ucmd()
        .args(&["--debug", "-f", "--use-polling", "f"])
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stderr_contains("tail: using polling mode");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_debug_flag_with_inotify() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("f");

    let mut child = ts.ucmd().args(&["--debug", "-f", "f"]).run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stderr_contains("tail: using notification mode");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_debug_follow_descriptor_device_uses_blocking_mode() {
    let mut child = new_ucmd!()
        .args(&["--debug", "-f", "/dev/null"])
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stderr_is("tail: using blocking mode\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_debug_follow_name_device_uses_polling_mode() {
    let mut child = new_ucmd!()
        .args(&["--debug", "-F", "/dev/null"])
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stderr_is("tail: using polling mode\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_debug_follow_piped_stdin_and_device_uses_blocking_mode() {
    let mut child = new_ucmd!()
        .args(&["--debug", "-f", "/dev/null", "-"])
        .pipe_in("x\n")
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stderr_contains("tail: using blocking mode\n")
        .stderr_does_not_contain("notification");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
fn test_debug_follow_missing_file_prints_no_mode() {
    new_ucmd!()
        .args(&["--debug", "-f", "missing"])
        .fails_with_code(1)
        .stderr_does_not_contain("using");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_debug_mode_printed_after_initial_output() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello\n");

    let mut child = ucmd.args(&["--debug", "-F", "missing", "f"]).run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    child.kill().make_assertion().with_all_output().stderr_is(
        "tail: cannot open 'missing' for reading: No such file or directory\n\
             tail: using notification mode\n",
    );
}

/// Wait up to 5 seconds for the stderr of `child` to satisfy `done`.
#[cfg(target_os = "linux")]
fn wait_for_stderr(child: &mut uutests::util::UChild, done: impl Fn(&str) -> bool) {
    for _ in 0..100 {
        if done(&child.stderr_all()) {
            break;
        }
        child.delay(50);
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_debug_reports_switch_to_polling() {
    use text::BACKEND;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.write("dir/f", "hello\n");

    let mut child = ts
        .ucmd()
        .args(&["--debug", "-F", "-s.1", "--max-unchanged-stats=1", "dir/f"])
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    // Move the directory away before removing the file, so the parent is
    // already gone whenever tail handles the removal.
    at.rename("dir", "dir.gone");
    at.remove("dir.gone/f");
    wait_for_stderr(&mut child, |e| e.contains("using polling mode"));
    at.mkdir("dir");
    at.touch("dir/f");
    wait_for_stderr(&mut child, |e| e.contains("has appeared"));

    child.make_assertion().is_alive();
    child
        .kill()
        .make_assertion()
        .with_all_output()
        .stdout_is("hello\n")
        .stderr_is(format!(
            "tail: using notification mode\n\
             tail: 'dir/f' has become inaccessible: No such file or directory\n\
             tail: directory containing watched file was removed\n\
             tail: {BACKEND} cannot be used, reverting to polling\n\
             tail: using polling mode\n\
             tail: 'dir/f' has appeared;  following new file\n"
        ));
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_debug_reports_switch_to_polling_once() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.write("dir/a", "a\n");
    at.write("dir/b", "b\n");

    let mut child = ts
        .ucmd()
        .args(&["--debug", "-F", "-s.1", "dir/a", "dir/b"])
        .run_no_wait();

    child.make_assertion_with_delay(500).is_alive();
    // Move the directory away first, so both removals see it gone.
    at.rename("dir", "dir.gone");
    at.remove("dir.gone/a");
    at.remove("dir.gone/b");
    wait_for_stderr(&mut child, |e| {
        e.matches("reverting to polling").count() == 2
    });

    let stderr = child.kill().stderr_all();
    assert_eq!(stderr.matches("using polling mode").count(), 1, "{stderr}");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_dangling_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("target", "link");
    let mut p = ucmd
        .args(&["-s.1", "--max-unchanged-stats=1", "-F", "link"])
        .run_no_wait();
    p.delay(500);
    at.write("target", "X\n");
    p.delay(500);
    p.kill().make_assertion().with_all_output().stdout_is("X\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_symlink_target_change() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("t1", "A\n");
    at.symlink_file("t1", "link");
    let mut p = ucmd
        .args(&["-s.1", "--max-unchanged-stats=1", "-F", "link"])
        .run_no_wait();
    p.delay(500);
    at.remove("link");
    at.symlink_file("t2", "link");
    p.delay(500);
    at.write("t2", "B\n");
    p.delay(500);
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_contains("A\n")
        .stdout_contains("B\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(unix)]
fn test_follow_symlink_appends() {
    // Appends to the target of a symlink reach tail through the link, by
    // descriptor and by name alike: under --follow=name a symlink given on
    // the command line is not a file that was replaced by a symlink.
    // Wait for output, not a fixed delay: on macOS tail can take over a second to start.
    // It watches the file before its first read, so later appends must arrive via the watch.
    for follow in ["-f", "-F"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("2026-09-01.log", "a\n");
        at.symlink_file("2026-09-01.log", "latest.log");
        let mut p = ucmd
            .args(&["-s.1", "--max-unchanged-stats=1", follow, "latest.log"])
            .run_no_wait();
        wait_for_output(&mut p, "a\n", "");
        at.append("2026-09-01.log", "b\n");
        wait_for_output(&mut p, "a\nb\n", "");
        at.append("2026-09-01.log", "c\n");
        wait_for_output(&mut p, "a\nb\nc\n", "");
        p.kill()
            .make_assertion()
            .with_all_output()
            .stdout_only("a\nb\nc\n");
    }
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_name_symlink_retargeted() {
    // Pointing the link at another file follows that file, as GNU does.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("t1", "A\n");
    at.write("t2", "B\n");
    at.symlink_file("t1", "latest.log");
    let mut p = ucmd
        .args(&["-s.1", "--max-unchanged-stats=1", "-F", "latest.log"])
        .run_no_wait();
    p.delay(500);
    at.symlink_file("t2", "latest.tmp");
    at.rename("latest.tmp", "latest.log");
    p.delay(500);
    at.append("t2", "C\n");
    p.delay(500);
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_is("A\nB\nC\n")
        .stderr_is("tail: 'latest.log' has been replaced;  following new file\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_name_symlink_target_recreated() {
    // The target is removed and a new one created under the same name: the
    // link resolves again and is followed again.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("t1", "A\n");
    at.symlink_file("t1", "latest.log");
    let mut p = ucmd
        .args(&["-s.1", "--max-unchanged-stats=1", "-F", "latest.log"])
        .run_no_wait();
    p.delay(500);
    at.remove("t1");
    p.delay(500);
    at.write("t1", "B\n");
    p.delay(500);
    at.append("t1", "C\n");
    p.delay(500);
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_is("A\nB\nC\n")
        .stderr_is(
            "tail: 'latest.log' has become inaccessible: No such file or directory\n\
             tail: 'latest.log' has appeared;  following new file\n",
        );
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_descriptor_symlink_target_renamed() {
    // --follow=descriptor keeps following the file the link led to after
    // that file is renamed, as it does for a file named directly.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("t1", "A\n");
    at.symlink_file("t1", "latest.log");
    let mut p = ucmd.args(&["-s.1", "-f", "latest.log"]).run_no_wait();
    p.delay(500);
    at.rename("t1", "t1.old");
    p.delay(500);
    at.append("t1.old", "B\n");
    p.delay(500);
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_only("A\nB\n");
}

#[uutests::wasi_ignore(TailFollowDisabled)]
#[test]
#[cfg(target_os = "linux")]
fn test_follow_proc_fd_path() {
    // `/proc/<pid>/fd/N` is a symlink to the open file, and is followed
    // like one: inotify follows it, where the directory of the link
    // reports nothing.
    use std::os::unix::io::AsRawFd;

    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = File::create(at.plus("log")).unwrap();
    writeln!(file, "a").unwrap();
    let path = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
    let mut p = ucmd.args(&["-s.1", "-f", &path]).run_no_wait();
    p.delay(500);
    writeln!(file, "b").unwrap();
    p.delay(500);
    p.kill()
        .make_assertion()
        .with_all_output()
        .stdout_only("a\nb\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_no_skip_after_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello");
    ucmd.args(&["/proc/self/mem", "f"])
        .fails()
        .stdout_contains("hello");
}

#[cfg(unix)]
#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[test]
    fn test_snippet_points_at_the_unknown_unit() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-c", "1fb", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("tail:1:10"), "{stderr}");
        assert!(stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-n", "5QQ", "/dev/null"])
            .fails_with_code(1)
            .stderr_is("tail: invalid number of lines: '5QQ'\n");
    }
}

#[test]
fn test_count_with_trailing_blank_is_rejected() {
    // Blanks are skipped before the count, not after it.
    new_ucmd!()
        .args(&["-c", " 2"])
        .pipe_in("abc")
        .succeeds()
        .stdout_is("bc");
    for count in ["2 ", "2K "] {
        new_ucmd!()
            .args(&["-c", count, "/dev/null"])
            .fails_with_code(1)
            .stderr_is(format!("tail: invalid number of bytes: '{count}'\n"));
        new_ucmd!()
            .args(&["-n", count, "/dev/null"])
            .fails_with_code(1)
            .stderr_is(format!("tail: invalid number of lines: '{count}'\n"));
    }
}

#[test]
fn test_invalid_count_keeps_its_leading_zeros() {
    // Leading zeros are stripped only so the count is read as decimal rather
    // than octal. That is internal, so GNU still names the argument as typed.
    new_ucmd!()
        .args(&["-c", "0fb", "/dev/null"])
        .fails_with_code(1)
        .stderr_is("tail: invalid number of bytes: '0fb'\n");
    new_ucmd!()
        .args(&["-n", "000ff", "/dev/null"])
        .fails_with_code(1)
        .stderr_is("tail: invalid number of lines: '000ff'\n");
    // The sign is not put back with them: GNU reports `-c-0fb` as '0fb'.
    new_ucmd!()
        .args(&["-c-0fb", "/dev/null"])
        .fails_with_code(1)
        .stderr_is("tail: invalid number of bytes: '0fb'\n");
}

#[rstest]
#[case::empty("", "''")]
#[case::minus_only("-", "''")]
#[case::plus_only("+", "'+'")]
#[case::blank(" ", "' '")]
fn test_invalid_empty_count_is_quoted(#[case] count: &str, #[case] reported: &str) {
    new_ucmd!()
        .args(&["-c", count, "/dev/null"])
        .fails_with_code(1)
        .stderr_is(format!("tail: invalid number of bytes: {reported}\n"));
}

#[test]
fn test_header_quotes_names_needing_it() {
    // Same quoting rules as head: only names that need it are quoted.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("plain", "p\n");
    at.write("two words", "w\n");

    ucmd.args(&["-n1", "plain", "two words"])
        .succeeds()
        .stdout_only("==> plain <==\np\n\n==> 'two words' <==\nw\n");
}

// Windows rejects control characters in file names, so this one is unix-only.
#[test]
#[cfg(unix)]
fn test_header_quotes_name_with_control_char() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("tab\there", "t\n");

    ucmd.args(&["-v", "-n1", "tab\there"])
        .succeeds()
        .stdout_only("==> 'tab'$'\\t''here' <==\nt\n");
}

#[test]
fn test_huge_max_unchanged_stats_is_clamped() {
    // A value beyond u32 and one beyond u128 are both clamped, like GNU.
    for value in [
        "99999999999999999999",
        "999999999999999999999999999999999999999999",
    ] {
        new_ucmd!()
            .arg(format!("--max-unchanged-stats={value}"))
            .pipe_in("a\n")
            .succeeds()
            .stdout_only("a\n");
    }
}

#[test]
fn test_invalid_max_unchanged_stats_is_rejected() {
    for value in ["-1", "abc"] {
        new_ucmd!()
            .arg(format!("--max-unchanged-stats={value}"))
            .fails_with_code(1)
            .stderr_contains("invalid maximum number of unchanged stats between opens: '")
            .stderr_contains(value);
    }
}

#[uutests::wasi_ignore(StdinPositionNotPreserved)]
#[rstest]
#[case::lines(4, &["-n10"], "two\n")]
#[case::last_line(1, &["-n1"], "two\n")]
#[case::bytes(4, &["-c10"], "two\n")]
#[case::last_bytes(1, &["-c2"], "o\n")]
#[case::from_line(1, &["-n+2"], "two\n")]
#[case::from_byte(4, &["-c+2"], "wo\n")]
#[case::at_eof(8, &["-n10"], "")]
#[case::past_eof_lines(9, &["-n10"], "")]
#[case::past_eof_bytes(9, &["-c10"], "")]
#[cfg(any(unix, windows))]
fn test_stdin_redirect_large_offset(
    #[case] offset: u64,
    #[case] args: &[&str],
    #[case] expected: &str,
    #[values(false, true)] presume_input_pipe: bool,
    #[values(false, true)] append_output: bool,
) {
    use std::fs::OpenOptions;

    let (at, mut ucmd) = at_and_ucmd!();
    // Keep the file large enough for seeking, with a short unread suffix.
    // Neither path may read before stdin's offset or include our appended output.
    let prefix = "prefix\n".repeat(100_000);
    let content = format!("{prefix}one\ntwo\n");
    at.write("f", &content);
    let mut input = File::open(at.plus("f")).unwrap();
    input
        .seek(SeekFrom::Start(prefix.len() as u64 + offset))
        .unwrap();
    if presume_input_pipe {
        ucmd.arg("---presume-input-pipe");
    }
    ucmd.args(args).set_stdin(input);
    if append_output {
        let output = OpenOptions::new().append(true).open(at.plus("f")).unwrap();
        run_appending_to_input(&at, ucmd.arg("-v").set_stdout(output));
        assert_eq!(
            at.read("f"),
            format!("{content}==> 'standard input' <==\n{expected}")
        );
    } else {
        ucmd.succeeds().stdout_only(expected);
    }
}
