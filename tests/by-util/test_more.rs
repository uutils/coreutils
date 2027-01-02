// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

#![cfg(all(unix, not(target_os = "redox")))]

#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::fs::{Permissions, set_permissions};
#[cfg(unix)]
use std::io::{Read as _, Write as _};
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use uutests::util::pty_path;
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

    let mut child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .args(args)
        .arg(file)
        .run_no_wait();

    child.delay(200);
    let mut output = vec![0u8; 1024];
    let n = controller.read(&mut output).unwrap();
    let output_str = String::from_utf8_lossy(&output[..n]).to_string();

    (child, controller, output_str)
}

#[cfg(unix)]
fn quit_more(controller: &mut File, mut child: uutests::util::UChild) {
    controller.write_all(b"q").unwrap();
    child.delay(50);
    // Not all options quit on `q` here, and a `more` left behind spins once
    // its terminal hangs up.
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
    let (path, mut controller, _replica) = pty_path();

    let content = "test content";
    let file = "test_file";
    at.write(file, content);

    let mut child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .args(args)
        .arg(file)
        .run_no_wait();

    // wait for more to start and display the file
    child.delay(100);

    assert!(child.is_alive(), "Command should still be alive");

    quit_more(&mut controller, child);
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
    let (child, mut controller, output) =
        run_more_with_pty(&[], "test.txt", "line1\nline2\nline3\n");
    assert!(output.contains("line1"));
    quit_more(&mut controller, child);
}

#[test]
#[cfg(unix)]
fn test_squeeze_blank_lines() {
    let (child, mut controller, output) =
        run_more_with_pty(&["-s", "-n", "10"], "test.txt", "line1\n\n\n\nline2\n");
    quit_more(&mut controller, child);
    // The three blank lines are shown as one
    assert!(output.contains("\rline1\n\r\n\rline2\n"), "{output:?}");
}

#[test]
#[cfg(unix)]
fn test_pattern_search() {
    let (child, mut controller, output) = run_more_with_pty(
        &["-P", "target"],
        "test.txt",
        "foo\nbar\nbaz\ntarget\nend\n",
    );
    assert!(output.contains("target"));
    assert!(!output.contains("foo"));
    quit_more(&mut controller, child);
}

#[test]
#[cfg(unix)]
fn test_from_line_option() {
    let (child, mut controller, output) =
        run_more_with_pty(&["-F", "2"], "test.txt", "line1\nline2\nline3\nline4\n");
    assert!(output.contains("line2"));
    assert!(!output.contains("line1"));
    quit_more(&mut controller, child);
}

/// When the key tty hangs up, `more` must exit instead of busy-looping on EOF.
#[test]
#[cfg(unix)]
fn test_exits_on_tty_hangup() {
    let (path, controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    let content: String = (0..80).map(|i| format!("line {i}\n")).collect();
    at.write("hangup.txt", &content);

    // stdin is a tty, so crossterm (use-dev-tty) reads keys from stdin — the PTY.
    let mut child = ucmd
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create(&path).unwrap())
        .args(&["-n", "5", "hangup.txt"])
        .run_no_wait();

    child.delay(300);
    drop(controller); // hang up the key tty

    for _ in 0..50 {
        if !child.is_alive() {
            return;
        }
        child.delay(100);
    }
    child.kill();
    panic!("more still running after key tty hangup");
}

/// Piped content stdin must not be treated as the key tty: closing the writer
/// (POLLHUP on the data pipe) must not make `more` exit while waiting for keys.
#[test]
#[cfg(unix)]
fn test_piped_stdin_survives_writer_close() {
    use std::fs::OpenOptions;
    use std::io::pipe;

    // With a non-tty stdin, keys come from `/dev/tty`. Skip when it is absent
    // (some sandboxes); GitHub CI has it.
    if OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .is_err()
    {
        return;
    }

    let (path, mut controller, _replica) = pty_path();
    let (_at, mut ucmd) = at_and_ucmd!();
    let content: String = (0..80).map(|i| format!("line {i}\n")).collect();
    let (reader, mut writer) = pipe().unwrap();
    writer.write_all(content.as_bytes()).unwrap();
    drop(writer); // EOF / hangup on the data pipe only

    let mut child = ucmd
        .set_stdin(reader)
        .set_stdout(File::create(&path).unwrap())
        .args(&["-n", "5"])
        .run_no_wait();

    child.delay(500);
    assert!(
        child.is_alive(),
        "more exited after piped stdin closed; key tty should still be open"
    );
    // Best-effort quit via display pty (keys are on /dev/tty); then kill.
    let _ = controller.write_all(b"q");
    child.delay(50);
    child.kill();
}

#[test]
#[cfg(unix)]
fn test_lines_option_max_u16_no_overflow() {
    // Regression test for https://github.com/uutils/coreutils/pull/12970
    // When -n is u16::MAX (65535), adding 1 for the banner line used to
    // overflow. Verify that more starts and displays content without crashing.
    let (child, mut controller, output) =
        run_more_with_pty(&["-n", "65535"], "test.txt", "line1\nline2\nline3\n");
    assert!(output.contains("line1"));
    quit_more(&mut controller, child);
}

#[test]
#[cfg(unix)]
fn test_empty_file() {
    let (child, mut controller, output) = run_more_with_pty(&[], "empty.txt", "");
    assert!(!output.contains("Cannot seek"), "{output:?}");
    quit_more(&mut controller, child);
}
