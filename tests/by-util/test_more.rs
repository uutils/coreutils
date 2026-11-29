// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore founda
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
        run_more_with_pty(&["-s"], "test.txt", "line1\n\n\n\nline2\n");
    assert!(output.contains("line1"));
    quit_more(&mut controller, child);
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

#[cfg(unix)]
fn more_to_pipe(args: &[&str]) -> uutests::util::CmdResult {
    // stdin is a terminal so only the files are copied
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a1\n\n\na2\n");
    at.write("b.txt", "b1\nb2");
    ucmd.set_stdin(File::open(&path).unwrap()).args(args).run()
}

#[test]
#[cfg(unix)]
fn test_pipe_output_single_file() {
    more_to_pipe(&["-s", "-n", "1", "a.txt"])
        .success()
        .stdout_only("a1\n\n\na2\n");
}

#[test]
#[cfg(unix)]
fn test_pipe_output_multiple_files() {
    more_to_pipe(&["b.txt", "missing.txt", "a.txt"])
        .success()
        .stdout_is(
            "::::::::::::::\nb.txt\n::::::::::::::\nb1\nb2\
             ::::::::::::::\na.txt\n::::::::::::::\na1\n\n\na2\n",
        )
        .stderr_contains("missing.txt");
}

#[test]
#[cfg(unix)]
fn test_pipe_output_from_line() {
    // Only the first file starts at the requested line
    more_to_pipe(&["-F", "4", "a.txt", "b.txt"])
        .success()
        .stdout_only(
            "::::::::::::::\na.txt\n::::::::::::::\na2\n\
             ::::::::::::::\nb.txt\n::::::::::::::\nb1\nb2",
        );
}

#[test]
#[cfg(unix)]
fn test_pipe_output_pattern() {
    more_to_pipe(&["-P", "a2", "a.txt"])
        .success()
        .stdout_only("a2\n");
    // The message runs into the file shown after it
    more_to_pipe(&["-P", "none", "a.txt"])
        .success()
        .stdout_only("Pattern not founda1\n\n\na2\n");
    // or the file from the start line, when one is given
    more_to_pipe(&["-F", "2", "-P", "none", "a.txt"])
        .success()
        .stdout_only("Pattern not found\n\na2\n");
    // Skipping past the end leaves nothing to search
    more_to_pipe(&["-F", "100", "-P", "a1", "a.txt"])
        .success()
        .stdout_only("Pattern not found");
}

#[test]
#[cfg(unix)]
fn test_pipe_output_pattern_first_file_only() {
    // b.txt isn't searched, and three spaces come before the header
    more_to_pipe(&["-P", "b1", "a.txt", "b.txt"])
        .success()
        .stdout_only(
            "Pattern not found   ::::::::::::::\na.txt\n::::::::::::::\na1\n\n\na2\n\
             ::::::::::::::\nb.txt\n::::::::::::::\nb1\nb2",
        );
}

#[test]
#[cfg(unix)]
fn test_pipe_output_start_used_by_missing_file() {
    // A first file that can't be opened still takes the start line and pattern
    for args in [["-F", "2"], ["-P", "b2"], ["-P", "none"]] {
        more_to_pipe(&[&args[..], &["missing.txt", "b.txt"]].concat())
            .success()
            .stderr_contains("missing.txt")
            .stdout_is("::::::::::::::\nb.txt\n::::::::::::::\nb1\nb2");
    }
}

#[test]
#[cfg(unix)]
fn test_pipe_output_piped_stdin() {
    new_ucmd!()
        .pipe_in("piped\n")
        .succeeds()
        .stdout_only("piped\n");

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a1\n");
    ucmd.arg("a.txt")
        .pipe_in("piped\n")
        .succeeds()
        .stdout_only("piped\n::::::::::::::\na.txt\n::::::::::::::\na1\n");
}

#[test]
#[cfg(unix)]
fn test_pipe_output_pattern_fifo() {
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    let fifo = at.plus("fifo");
    let writer = std::thread::spawn(move || std::fs::write(fifo, "x\ny\nz\n").unwrap());
    ucmd.set_stdin(File::open(&path).unwrap())
        .args(&["-P", "y", "fifo"])
        .succeeds()
        .stdout_only("y\nz\n");
    writer.join().unwrap();
}

#[test]
#[cfg(unix)]
fn test_pipe_output_pattern_fifo_not_found() {
    // A FIFO can't be read again, so nothing is left to show after the message
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    let fifo = at.plus("fifo");
    let writer = std::thread::spawn(move || std::fs::write(fifo, "x\ny\nz\n").unwrap());
    ucmd.set_stdin(File::open(&path).unwrap())
        .args(&["-P", "none", "fifo"])
        .succeeds()
        .stdout_only("Pattern not found");
    writer.join().unwrap();
}

#[test]
#[cfg(unix)]
fn test_pipe_output_piped_stdin_is_first_input() {
    // stdin is the first input, so the file is shown from its first line
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a1\na2\n");
    ucmd.args(&["-F", "2", "a.txt"])
        .pipe_in("p1\np2\n")
        .succeeds()
        .stdout_only("p1\np2\n::::::::::::::\na.txt\n::::::::::::::\na1\na2\n");

    // and the file isn't searched
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a1\na2\n");
    ucmd.args(&["-P", "none", "a.txt"])
        .pipe_in("p1\n")
        .succeeds()
        .stdout_only("p1\n::::::::::::::\na.txt\n::::::::::::::\na1\na2\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_pipe_output_write_error_stops() {
    // A write error is not blamed on the file being read
    let (path, _controller, _replica) = pty_path();
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a\n");
    // A terminal on stdin, so the file is the only input and has no header
    ucmd.arg("a.txt")
        .set_stdin(File::open(&path).unwrap())
        .set_stdout(File::create("/dev/full").unwrap())
        .fails()
        .stderr_does_not_contain("a.txt")
        .stderr_contains("No space left on device");
}

#[test]
#[cfg(target_os = "linux")]
fn test_pipe_output_read_error_continues() {
    // Reading /proc/self/mem at offset 0 fails, the next file is still shown
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a\n");
    let eio = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO));
    ucmd.args(&["/proc/self/mem", "a.txt"])
        .succeeds()
        .stderr_is(format!("more: /proc/self/mem: {eio}\n"))
        .stdout_contains("a.txt\n::::::::::::::\na\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_pipe_output_stdin_read_error_continues() {
    // Reading a directory fails, the file is still shown
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("a.txt", "a\n");
    ucmd.arg("a.txt")
        .set_stdin(File::open(at.plus("dir")).unwrap())
        .succeeds()
        .stderr_is("more: standard input: Is a directory\n")
        .stdout_contains("a.txt\n::::::::::::::\na\n");
}
