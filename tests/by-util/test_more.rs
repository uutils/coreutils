// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore mlatin mlong
#![cfg(all(unix, not(target_os = "redox")))]

#[cfg(unix)]
use rustix::process::{Pid, Signal, kill_process};
#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::fs::{Permissions, set_permissions};
#[cfg(unix)]
use std::io::Write as _;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use uutests::util::{pty_path, read_bytes_until, read_until, sized_pty_path};
#[cfg(unix)]
use uutests::{at_and_ucmd, new_ucmd};

#[cfg(unix)]
fn run_more_with_pty(
    args: &[&str],
    file: &str,
    content: &str,
) -> (uutests::util::UChild, File, String) {
    let (path, mut controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(file, content);

    let child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .controlling_terminal()
        .args(args)
        .arg(file)
        .run_no_wait();

    // The file name is in the prompt, drawn after the page
    let output = read_until(&mut controller, file);
    (child, controller, output)
}

#[cfg(unix)]
fn quit_more(mut controller: File, mut child: uutests::util::UChild) {
    controller.write_all(b"q").unwrap();
    child.delay(50);
    // Closing the controller hangs up the terminal and discards the output
    // nobody read, so `more` doesn't wait for it to drain when it exits
    drop(controller);
    // Not all options quit on `q` here
    child.kill();
}

#[cfg(unix)]
#[test]
fn test_no_arg() {
    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .fails()
        .stderr_contains("more: bad usage");
}

#[test]
#[cfg(unix)]
fn test_valid_arg() {
    let args_list: Vec<&[&str]> = vec![
        &["-c"],
        &["--clean-print"],
        &["-p"],
        &["--print-over"],
        &["-s"],
        &["--squeeze"],
        &["-u"],
        &["--plain"],
        &["-n", "10"],
        &["--lines", "0"],
        &["--number", "0"],
        &["-F", "10"],
        &["--from-line", "0"],
        &["-P", "something"],
        &["--pattern", "-1"],
        &["-f"],
        &["--logical"],
        &["-l"],
        &["--no-pause"],
    ];
    for args in args_list {
        test_alive(args);
    }
}

#[cfg(unix)]
fn test_alive(args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    let (path, controller, _replica) = pty_path();

    let content = "test content";
    let file = "test_file";
    at.write(file, content);

    let mut child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .controlling_terminal()
        .args(args)
        .arg(file)
        .run_no_wait();

    // wait for more to start and display the file
    child.delay(100);

    assert!(child.is_alive(), "Command should still be alive");

    quit_more(controller, child);
}

#[test]
#[cfg(unix)]
fn test_invalid_arg() {
    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("--invalid")
        .fails();

    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("--lines")
        .arg("-10")
        .fails();

    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("--from-line")
        .arg("-10")
        .fails();
}

#[test]
#[cfg(unix)]
fn test_file_arg() {
    // Directory as argument
    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg(".")
        .succeeds()
        .stderr_contains("'.': Is a directory");

    // Single argument errors
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("folder");
    ucmd.set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("folder")
        .succeeds()
        .stderr_contains("Is a directory");

    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("nonexistent_file")
        .succeeds()
        .stderr_contains("No such file or directory");

    // Multiple nonexistent files
    let (path, _controller, _replica) = pty_path();
    new_ucmd!()
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("file2")
        .arg("file3")
        .succeeds()
        .stderr_contains("file2")
        .stderr_contains("file3");
}

#[test]
#[cfg(unix)]
fn test_invalid_file_perms() {
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    let permissions = Permissions::from_mode(0o244);
    at.make_file("invalid-perms.txt");
    set_permissions(at.plus("invalid-perms.txt"), permissions).unwrap();
    ucmd.set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg("invalid-perms.txt")
        .succeeds()
        .stderr_contains("cannot open 'invalid-perms.txt': Permission denied");
}

#[test]
#[cfg(target_os = "linux")]
fn test_more_non_utf8_paths() {
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    let file_name = std::ffi::OsStr::from_bytes(b"test_\xFF\xFE.txt");
    // Create test file with normal name first
    at.write(
        file_name.to_string_lossy().to_string(),
        "test content for non-UTF-8 file",
    );

    // Test that more can handle non-UTF-8 filenames without crashing
    ucmd.set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .arg(file_name)
        .succeeds();
}

#[test]
#[cfg(unix)]
fn test_basic_display() {
    let (child, controller, output) = run_more_with_pty(&[], "test.txt", "line1\nline2\nline3\n");
    assert!(output.contains("line1"));
    quit_more(controller, child);
}

#[test]
#[cfg(unix)]
fn test_squeeze_blank_lines() {
    let (child, controller, output) =
        run_more_with_pty(&["-s"], "test.txt", "line1\n\n\n\nline2\n");
    assert!(output.contains("line1"));
    quit_more(controller, child);
}

#[test]
#[cfg(unix)]
fn test_pattern_search() {
    let (child, controller, output) = run_more_with_pty(
        &["-P", "target"],
        "test.txt",
        "foo\nbar\nbaz\ntarget\nend\n",
    );
    assert!(output.contains("target"));
    assert!(!output.contains("foo"));
    quit_more(controller, child);
}

#[test]
#[cfg(unix)]
fn test_from_line_option() {
    let (child, controller, output) =
        run_more_with_pty(&["-F", "2"], "test.txt", "line1\nline2\nline3\nline4\n");
    assert!(output.contains("line2"));
    assert!(!output.contains("line1"));
    quit_more(controller, child);
}

#[test]
#[cfg(unix)]
fn test_lines_option_max_u16_no_overflow() {
    // Regression test for https://github.com/uutils/coreutils/pull/12970
    // When -n is u16::MAX (65535), adding 1 for the banner line used to
    // overflow. Verify that more starts and displays content without crashing.
    let (child, controller, output) =
        run_more_with_pty(&["-n", "65535"], "test.txt", "line1\nline2\nline3\n");
    assert!(output.contains("line1"));
    quit_more(controller, child);
}

#[test]
#[cfg(unix)]
fn test_exits_when_terminal_closes() {
    let (child, controller, output) = run_more_with_pty(&[], "test.txt", "line1\n");
    assert!(output.contains("line1"));
    // Closing the controller hangs up the terminal
    drop(controller);
    let pid = Pid::from_raw(child.id().try_into().unwrap()).unwrap();
    let Ok(result) = child.wait() else {
        // Timed out: the waiting thread still owns the child, so kill it by pid
        kill_process(pid, Signal::KILL).ok();
        panic!("more did not exit when its terminal closed");
    };
    result.signal_name_is("HUP");
}

#[test]
#[cfg(unix)]
fn test_non_utf8_content() {
    let (path, mut controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("latin1.txt", b"abc\xff\nok line\n");

    let child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .controlling_terminal()
        .args(&["-n", "10", "latin1.txt"])
        .run_no_wait();
    let output = read_bytes_until(&mut controller, b"\x1b[7mlatin1.txt");
    quit_more(controller, child);
    // The invalid byte is written as it is
    let contains = |needle: &[u8]| output.windows(needle.len()).any(|w| w == needle);
    assert!(contains(b"\rabc\xff\n"), "{output:?}");
    assert!(contains(b"\rok line\n"), "{output:?}");
    assert!(!contains(b"valid UTF-8"), "{output:?}");
}

#[test]
#[cfg(unix)]
fn test_long_lines_wrap_into_screen_rows() {
    let (path, mut controller, _replica) = sized_pty_path(4, 10);
    let (at, mut ucmd) = at_and_ucmd!();
    // 25 columns take 3 rows of 10, so only that line fits on the first page
    at.write("long.txt", "1111111111222222222233333\nnext\n");

    let child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .controlling_terminal()
        .arg("long.txt")
        .run_no_wait();
    // The prompt, in reverse video, is drawn after the page
    let output = read_until(&mut controller, "\x1b[7mlong.txt");
    quit_more(controller, child);
    assert!(
        output.contains("\r1111111111\n\r2222222222\n\r33333\n"),
        "{output:?}"
    );
    assert!(!output.contains("next"), "{output:?}");
}

#[test]
#[cfg(unix)]
fn test_pattern_highlighted_across_wrapped_rows() {
    let (path, mut controller, _replica) = sized_pty_path(4, 10);
    let (at, mut ucmd) = at_and_ucmd!();
    // The match is cut by the edge of the screen after "fo"
    at.write("long.txt", "12345678foo\n");

    let child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .controlling_terminal()
        .args(&["-P", "foo", "long.txt"])
        .run_no_wait();
    let output = read_until(&mut controller, "\x1b[7mlong.txt");
    quit_more(controller, child);
    assert!(
        output.contains("\r12345678\x1b[7mfo\x1b[0m\n\r\x1b[7mo\x1b[0m\n"),
        "{output:?}"
    );
}

#[test]
#[cfg(unix)]
fn test_empty_file() {
    let (child, mut controller, output) = run_more_with_pty(&[], "empty.txt", "");
    assert!(!output.contains("Cannot seek"), "{output:?}");
    quit_more(&mut controller, child);
}
