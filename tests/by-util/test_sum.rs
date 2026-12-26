// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

#[cfg(unix)]
use rstest::rstest;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
use uutests::at_and_ucmd;
use uutests::new_ucmd;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_bsd_single_file() {
    new_ucmd!()
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_only_fixture("bsd_single_file.expected");
}

#[test]
fn test_bsd_multiple_files() {
    new_ucmd!()
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_only_fixture("bsd_multiple_files.expected");
}

#[test]
fn test_bsd_stdin() {
    new_ucmd!()
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_only_fixture("bsd_stdin.expected");
}

#[test]
fn test_sysv_single_file() {
    new_ucmd!()
        .arg("-s")
        .arg("lorem_ipsum.txt")
        .succeeds()
        .stdout_only_fixture("sysv_single_file.expected");
}

#[test]
fn test_sysv_multiple_files() {
    new_ucmd!()
        .arg("-s")
        .arg("lorem_ipsum.txt")
        .arg("alice_in_wonderland.txt")
        .succeeds()
        .stdout_only_fixture("sysv_multiple_files.expected");
}

#[test]
fn test_sysv_stdin() {
    new_ucmd!()
        .arg("-s")
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_only_fixture("sysv_stdin.expected");
}

#[test]
fn test_invalid_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("a");

    ucmd.arg("a").fails().stderr_is("sum: a: Is a directory\n");
}

#[test]
fn test_invalid_file_does_not_stop_other_files() {
    // https://github.com/uutils/coreutils/issues/13131
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");
    at.write("f", "hello\n");

    ucmd.args(&["d", "f"])
        .fails_with_code(1)
        .stdout_is("36979     1 f\n")
        .stderr_is("sum: d: Is a directory\n");
}

#[test]
fn test_invalid_metadata() {
    let (_, mut ucmd) = at_and_ucmd!();

    ucmd.arg("b")
        .fails()
        .stderr_is("sum: b: No such file or directory\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_sum_non_utf8_paths() {
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"test content").unwrap();

    ucmd.arg(&filename).succeeds();
}

#[test]
fn test_filename_ends_with_slash() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");

    ucmd.arg("a/")
        .fails_with_code(1)
        .stderr_is("sum: a/: Not a directory\n");
}

#[cfg(target_os = "linux")] // use EIO
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_read_error() {
    let result = new_ucmd!().arg("/proc/self/mem").fails_with_code(1);

    let stderr = result.stderr_str();

    let input_output = "sum: /proc/self/mem: Input/output error\n";
    let io = "sum: /proc/self/mem: I/O error\n";

    assert!(stderr == input_output || stderr == io);
}

#[test]
fn test_repeated_flags_are_accepted() {
    new_ucmd!()
        .args(&["-r", "-r"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only("03762     1\n");
    new_ucmd!()
        .args(&["-s", "-s"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only("1126 1\n");
}

#[test]
fn test_last_of_r_s_wins() {
    // https://github.com/uutils/coreutils/issues/15986
    // GNU uses whichever of -r (BSD) and -s (System V) comes last.
    new_ucmd!()
        .args(&["-s", "-r"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only("03762     1\n");
    new_ucmd!()
        .args(&["-r", "-s"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only("1126 1\n");
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("sum: {name}: "));
}

#[test]
fn test_stdin_operand_prints_name() {
    new_ucmd!()
        .arg("-")
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only("03762     1 -\n");
    new_ucmd!()
        .args(&["-s", "-"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only("1126 1 -\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed("<&-")]
#[case::write_only("0>/dev/null")]
fn test_unreadable_stdin(#[case] redirect: &str, #[values("", "-s -")] args: &str) {
    // Run through a shell so the process really starts with an unreadable fd 0.
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", &format!("exec \"$0\" sum {args} {redirect}")])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("sum: -: Bad file descriptor\n");
}
