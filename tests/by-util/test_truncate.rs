// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) RFILE newfstatat EFBIG

use rstest::rstest;
use std::io::{Seek, SeekFrom, Write};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use uutests::util::TestScenario;
use uutests::{at_and_ucmd, new_ucmd, util_name};

static FILE1: &str = "truncate_test_1";
static FILE2: &str = "truncate_test_2";

#[test]
fn test_increase_file_size() {
    let expected = 5 * 1024;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE1);
    ucmd.args(&["-s", "+5K", FILE1]).succeeds();

    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_increase_file_size_kb() {
    let expected = 5 * 1000;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE1);
    ucmd.args(&["-s", "+5KB", FILE1]).succeeds();

    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_zero_padded_decimal_size() {
    for (size, original, expected) in [
        ("010", "ABCDEFGHIJKL", "ABCDEFGHIJ"),
        ("<010", "ABCDEFGHIJ", "ABCDEFGHIJ"),
        ("009", "ABCDEFGHIJ", "ABCDEFGHI"),
        ("00K", "ABCDEFGHIJ", ""),
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write(FILE1, original);
        ucmd.args(&["-s", size, FILE1]).succeeds().no_output();
        assert_eq!(at.read(FILE1), expected, "size {size}");
    }
}

#[test]
fn test_size_above_i64_max_is_rejected_without_creating_file() {
    // A size above i64::MAX is rejected up front and the file is not created.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-s", "9223372036854775808", "new-file"])
        .fails_with_code(1)
        .stderr_contains("Value too large for defined data type");
    assert!(!at.file_exists("new-file"));
}

#[test]
fn test_reference() {
    let expected = 5 * 1000;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let mut file = at.make_file(FILE2);

    // manpage: "A FILE argument that does not exist is created."
    scene.ucmd().arg("-s").arg("+5KB").arg(FILE1).succeeds();

    scene
        .ucmd()
        .arg("--reference")
        .arg(FILE1)
        .arg(FILE2)
        .succeeds();

    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_reference_non_utf8_path() {
    use std::os::unix::ffi::OsStrExt;

    let expected = 5 * 1000;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let mut file = at.make_file(FILE2);

    let reference = std::ffi::OsStr::from_bytes(b"test_\xFF\xFE.txt");
    scene.ucmd().arg("-s").arg("+5KB").arg(reference).succeeds();

    scene
        .ucmd()
        .arg("--reference")
        .arg(reference)
        .arg(FILE2)
        .succeeds();

    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_decrease_file_size() {
    let expected = 6;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size=-4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_space_in_size() {
    let expected = 4;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", " 4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_trailing_whitespace_in_size_is_rejected() {
    for invalid_num in ["5 ", "+5 "] {
        new_ucmd!()
            .args(&["-s", invalid_num, FILE1])
            .fails()
            .stderr_contains(format!("Invalid number: '{invalid_num}'"));
    }
}

#[test]
fn test_failed() {
    new_ucmd!().fails();
}

#[test]
fn test_failed_incorrect_arg() {
    let (_at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-s", "+5A", FILE1]).fails();
}

#[test]
fn test_at_most_shrinks() {
    let expected = 4;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", "<4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_at_most_no_change() {
    let expected = 10;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", "<40", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_at_least_grows() {
    let expected = 15;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", ">15", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_at_least_no_change() {
    let expected = 10;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", ">4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_round_down() {
    let expected = 8;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", "/4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_round_up() {
    let expected = 12;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", "%4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[test]
fn test_round_up_file_smaller_than_size() {
    let expected = 4096;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890").unwrap();
    ucmd.args(&["--size", "%4K", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual);
}

#[test]
fn test_round_up_unaligned() {
    let expected = 16;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"1234567890123").unwrap();
    ucmd.args(&["--size", "%8", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual);
}

#[test]
fn test_round_up_already_aligned() {
    let expected = 8;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file = at.make_file(FILE2);
    file.write_all(b"12345678").unwrap();
    ucmd.args(&["--size", "%4", FILE2]).succeeds();
    file.seek(SeekFrom::End(0)).unwrap();
    let actual = file.stream_position().unwrap();
    assert_eq!(expected, actual);
}

#[test]
fn test_size_and_reference() {
    let expected = 15;
    let (at, mut ucmd) = at_and_ucmd!();
    let mut file1 = at.make_file(FILE1);
    let mut file2 = at.make_file(FILE2);
    file1.write_all(b"1234567890").unwrap();
    ucmd.args(&["--reference", FILE1, "--size", "+5", FILE2])
        .succeeds();
    file2.seek(SeekFrom::End(0)).unwrap();
    let actual = file2.stream_position().unwrap();
    assert_eq!(expected, actual, "expected '{expected}' got '{actual}'");
}

#[rstest]
#[case::reference_exists(&["--reference", FILE1, "--size", "5", FILE2])]
#[case::reference_missing(&["-r", "missing", "-s", "5", FILE2])]
#[case::zero_size(&["-s", "0", "-r", "missing", FILE2])]
fn test_absolute_size_with_reference(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(FILE1, "1234567890");
    ucmd.args(args)
        .fails_with_code(1)
        .usage_error("you must specify a relative '--size' with '--reference'");
    assert!(!at.file_exists(FILE2));
}

#[test]
fn test_error_filename_only() {
    // truncate: you must specify either '--size' or '--reference'
    new_ucmd!()
        .args(&["file"])
        .fails_with_code(1)
        .stderr_contains("error: the following required arguments were not provided:");
}

#[test]
fn test_invalid_option() {
    // truncate: cli parsing error returns 1
    new_ucmd!()
        .args(&["--this-arg-does-not-exist"])
        .fails_with_code(1);
}

#[test]
fn test_invalid_numbers() {
    new_ucmd!()
        .args(&["-s", "0X", "file"])
        .fails()
        .stderr_contains("Invalid number: '0X'");
    new_ucmd!()
        .args(&["-s", "0XB", "file"])
        .fails()
        .stderr_contains("Invalid number: '0XB'");
    new_ucmd!()
        .args(&["-s", "0B", "file"])
        .fails()
        .stderr_contains("Invalid number: '0B'");
    new_ucmd!()
        .args(&["-s", "1b", "file"])
        .fails()
        .stderr_contains("Invalid number: '1b'");
    new_ucmd!()
        .args(&["-s", "x", "-r", "missing", "file"])
        .fails_with_code(1)
        .stderr_only("truncate: Invalid number: 'x'\n");
    new_ucmd!()
        .args(&["-s", "+5f", "file"])
        .fails()
        .stderr_contains("Invalid number: '+5f'");
    new_ucmd!()
        .args(&["-s", "-5f", "file"])
        .fails()
        .stderr_contains("Invalid number: '-5f'");
}

#[test]
fn test_reference_file_not_found() {
    new_ucmd!()
        .args(&["-r", "a", "b"])
        .fails()
        .stderr_contains("cannot stat 'a': No such file or directory");
}

#[uutests::wasi_ignore(NoUnixDomainSockets)]
#[test]
#[cfg(unix)]
fn test_reference_socket_has_no_size() {
    use std::os::unix::net::UnixListener;

    let (at, mut ucmd) = at_and_ucmd!();
    let _listener = UnixListener::bind(at.plus("sock")).expect("failed to create socket");
    at.write(FILE1, "1234567890");

    // The reason differs between platforms (ENXIO on Linux).
    ucmd.args(&["-r", "sock", FILE1])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("truncate: cannot get the size of 'sock': ");
    assert_eq!(at.read(FILE1), "1234567890");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_reference_character_device() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(FILE1, "1234567890");

    ucmd.args(&["-r", "/dev/null", FILE1])
        .succeeds()
        .no_output();
    assert_eq!(at.read(FILE1), "");
}

// Like GNU, a directory's size is where a seek to its end lands, not its
// metadata length. The seek fails on tmpfs, gives 0 on btrfs, and on ext4
// lands on a hash offset too large for a file.
#[uutests::wasi_ignore(DirectorySizeFromMetadata)]
#[test]
#[cfg(unix)]
fn test_reference_directory_size_is_its_end_offset() {
    use std::io::{Seek, SeekFrom};

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/entry");
    at.write(FILE1, "1234567890");

    let end = std::fs::File::open(at.plus("dir")).and_then(|mut dir| dir.seek(SeekFrom::End(0)));
    let result = ucmd.args(&["-r", "dir", FILE1]).run();
    if let Ok(end) = end {
        if result.succeeded() {
            assert_eq!(at.metadata(FILE1).len(), end);
        } else {
            assert_eq!(at.read(FILE1), "1234567890");
        }
    } else {
        result
            .failure()
            .stderr_contains("truncate: cannot get the size of 'dir': ");
        assert_eq!(at.read(FILE1), "1234567890");
    }
}

#[test]
fn test_reference_with_size_file_not_found() {
    new_ucmd!()
        .args(&["-r", "a", "-s", "+1", "b"])
        .fails()
        .stderr_contains("cannot stat 'a': No such file or directory");
}

#[test]
fn test_truncate_bytes_size() {
    new_ucmd!()
        .args(&["--no-create", "--size", "K", "file"])
        .succeeds();
    new_ucmd!()
        .args(&["--size", "1024R", "file"])
        .fails_with_code(1)
        .stderr_only("truncate: Invalid number: '1024R': Value too large for defined data type\n");
    new_ucmd!()
        .args(&["--size", "1Y", "file"])
        .fails_with_code(1)
        .stderr_only("truncate: Invalid number: '1Y': Value too large for defined data type\n");
}

#[test]
fn test_relative_size_overflow_preserves_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(FILE1, "x");

    ucmd.args(&["--size=+18446744073709551615", FILE1])
        .fails_with_code(1)
        .stderr_contains("Value too large for defined data type");

    assert_eq!(at.read(FILE1), "x");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
fn test_io_blocks_uses_file_block_size() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write(FILE1, "x");
    let block_size = at.metadata(FILE1).blksize();

    ucmd.args(&["--io-blocks", "--size=1", FILE1])
        .succeeds()
        .no_output();

    assert_eq!(at.metadata(FILE1).len(), block_size);
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoBlockSizeSupport)]
#[test]
fn test_io_blocks_uses_parent_block_size_for_new_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let block_size = at.metadata(".").blksize();

    ucmd.args(&["--io-blocks", "--size=2", FILE1])
        .succeeds()
        .no_output();

    assert_eq!(at.metadata(FILE1).len(), 2 * block_size);
}

/// Test that truncating a non-existent file creates that file.
#[test]
fn test_new_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let filename = "new_file_that_does_not_exist_yet";
    ucmd.args(&["-s", "8", filename]).succeeds().no_output();
    assert!(at.file_exists(filename));
    assert_eq!(at.read_bytes(filename), vec![b'\0'; 8]);
}

/// Test that truncating a non-existent file creates that file, even in reference-mode.
#[test]
fn test_new_file_reference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut old_file = at.make_file(FILE1);
    old_file.write_all(b"1234567890").unwrap();
    let filename = "new_file_that_does_not_exist_yet";
    ucmd.args(&["-r", FILE1, filename]).succeeds().no_output();
    assert!(at.file_exists(filename));
    assert_eq!(at.read_bytes(filename), vec![b'\0'; 10]);
}

/// Test that truncating a non-existent file creates that file, even in size-and-reference-mode.
#[test]
fn test_new_file_size_and_reference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut old_file = at.make_file(FILE1);
    old_file.write_all(b"1234567890").unwrap();
    let filename = "new_file_that_does_not_exist_yet";
    ucmd.args(&["-s", "+3", "-r", FILE1, filename])
        .succeeds()
        .no_output();
    assert!(at.file_exists(filename));
    assert_eq!(at.read_bytes(filename), vec![b'\0'; 13]);
}

/// Test for not creating a non-existent file.
#[test]
fn test_new_file_no_create_size_only() {
    let (at, mut ucmd) = at_and_ucmd!();
    let filename = "new_file_that_does_not_exist_yet";
    ucmd.args(&["-s", "8", "-c", filename])
        .succeeds()
        .no_output();
    assert!(!at.file_exists(filename));
}

/// Test for not creating a non-existent file.
#[test]
fn test_new_file_no_create_reference_only() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut old_file = at.make_file(FILE1);
    old_file.write_all(b"1234567890").unwrap();
    let filename = "new_file_that_does_not_exist_yet";
    ucmd.args(&["-r", FILE1, "-c", filename])
        .succeeds()
        .no_output();
    assert!(!at.file_exists(filename));
}

/// Test for not creating a non-existent file.
#[test]
fn test_new_file_no_create_size_and_reference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut old_file = at.make_file(FILE1);
    old_file.write_all(b"1234567890").unwrap();
    let filename = "new_file_that_does_not_exist_yet";
    ucmd.args(&["-r", FILE1, "-s", "+8", "-c", filename])
        .succeeds()
        .no_output();
    assert!(!at.file_exists(filename));
}

#[test]
fn test_division_by_zero_size_only() {
    new_ucmd!()
        .args(&["-s", "/0", "file"])
        .fails()
        .no_stdout()
        .stderr_contains("division by zero");
    new_ucmd!()
        .args(&["-s", "%0", "file"])
        .fails()
        .no_stdout()
        .stderr_contains("division by zero");
}

#[test]
fn test_division_by_zero_reference_and_size() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.make_file(FILE1);
    ucmd.args(&["-r", FILE1, "-s", "/0", "file"])
        .fails()
        .no_stdout()
        .stderr_contains("division by zero");

    let (at, mut ucmd) = at_and_ucmd!();
    at.make_file(FILE1);
    ucmd.args(&["-r", FILE1, "-s", "%0", "file"])
        .fails()
        .no_stdout()
        .stderr_contains("division by zero");
}

#[test]
fn test_no_such_dir() {
    new_ucmd!()
        .args(&["-s", "0", "a/b"])
        .fails()
        .no_stdout()
        .stderr_contains("cannot open 'a/b' for writing: No such file or directory");
}

/// A failed size lookup must not be taken for an empty file, which would cut
/// the file to the size it was meant to grow by.
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_relative_size_with_failing_stat() {
    use std::process::Command;

    const CONTENTS: &str = "scratch data only\n";

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file = at.plus_as_string(FILE1);
    // Truncate the file while `inject` makes its size lookups fail.
    let run = |inject: &str, args: &[&str]| {
        at.write(FILE1, CONTENTS);
        Command::new("strace")
            .args(["-qqq", "-o", "/dev/null", "-P", &file, "-e", inject])
            .arg(&ts.bin_path)
            .arg("truncate")
            .args(args)
            .arg(&file)
            .output()
    };
    let stat_fails = "inject=stat,statx,newfstatat:error=EIO:when=1";
    let all_fail = "inject=stat,statx,fstat,newfstatat:error=EIO";

    if !run(stat_fails, &["-s", "3"]).is_ok_and(|output| output.status.success()) {
        eprintln!("TEST SKIPPED: strace syscall injection is not available");
        return;
    }
    assert_eq!(at.read(FILE1), "scr");

    // The opened file still knows its size.
    let output = run(stat_fails, &["-s", "+5"]).unwrap();
    assert!(output.status.success());
    assert_eq!(at.read(FILE1), format!("{CONTENTS}\0\0\0\0\0"));

    // Without any size, report the error and leave the file alone.
    for size in ["+5", "-5", "<5", ">5", "/5", "%5"] {
        let output = run(all_fail, &["-s", size]).unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{size}: {stderr}");
        assert!(
            stderr.contains("cannot get the size of") && stderr.contains("Input/output error"),
            "{size}: {stderr}"
        );
        assert_eq!(at.read(FILE1), CONTENTS, "{size}");
    }

    // An absolute size does not depend on the current one.
    let output = run(all_fail, &["-s", "5"]).unwrap();
    assert!(output.status.success());
    assert_eq!(at.read(FILE1), "scrat");
}

/// Test that truncate processes every file even if one fails.
#[test]
fn test_continue_after_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(&["-s", "0", "a", "dir", "b"])
        .fails()
        .no_stdout()
        .stderr_contains("dir");
    assert!(at.file_exists("a"));
    assert!(at.file_exists("b"));
}

/// Test that truncate with a relative size less than 0 is not an error.
#[test]
fn test_underflow_relative_size() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-s-1", FILE1]).succeeds().no_output();
    assert!(at.file_exists(FILE1));
    assert!(at.read_bytes(FILE1).is_empty());
}

#[test]
fn test_negative_size_with_space() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-s", "-1", FILE1]).succeeds().no_output();
    assert!(at.file_exists(FILE1));
    assert!(at.read_bytes(FILE1).is_empty());
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_truncate_non_utf8_paths() {
    use std::os::unix::ffi::OsStrExt;
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let file_name = std::ffi::OsStr::from_bytes(b"test_\xFF\xFE.txt");
    at.write(file_name, "test content");

    // Test that truncate can handle non-UTF-8 filenames
    ts.ucmd().arg("-s").arg("10").arg(file_name).succeeds();
}

#[test]
fn test_empty_size() {
    new_ucmd!()
        .args(&["-s", "", "asd"])
        .fails()
        .stderr_is("truncate: Invalid number: ''\n");
}

#[test]
fn test_sign_as_a_size() {
    new_ucmd!()
        .args(&["-s", "+", "asd"])
        .fails()
        .stderr_is("truncate: Invalid number: '+'\n");
}

#[test]
fn test_repeated_size_takes_the_last() {
    // GNU lets a later -s override an earlier one rather than erroring.
    let (at, mut ucmd) = at_and_ucmd!();
    at.make_file("repeated");
    ucmd.args(&["-s", "1", "-s", "2", "repeated"]).succeeds();
    assert_eq!(at.metadata("repeated").len(), 2);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
fn test_reports_close_failure() {
    // FUSE and network file systems can report a failure to store the data
    // only when the file is closed.
    use std::process::Command;

    let (at, _ucmd) = at_and_ucmd!();
    at.touch(FILE1);

    // -P limits the injection to the descriptors of the file, so `when=1` is
    // its first close however many files the C library closes before it.
    let Ok(out) = Command::new("strace")
        .current_dir(at.as_string())
        .args(["-o", "/dev/null", "-P"])
        .arg(at.plus(FILE1))
        .args(["-e", "inject=close:error=EFBIG:when=1"])
        .arg(uutests::util::get_tests_binary())
        .args(["truncate", "-s", "10", FILE1])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
    else {
        return; // missing strace
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ptrace") {
        return; // tracing not permitted here
    }
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    // The text of EFBIG comes from the C library, glibc or musl.
    assert!(
        stderr.contains(&format!("truncate: failed to close '{FILE1}': ")),
        "{stderr}"
    );
    assert_eq!(at.metadata(FILE1).len(), 10);
}

#[cfg(unix)]
#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[test]
    fn test_snippet_counts_the_mode_character_before_the_size() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["--size=+2Zx", "probe"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // The `+` is part of the operand but not of the size, so the caret has
        // to count it back in to land on the unit.
        assert!(stderr.contains("truncate:1:19"), "{stderr}");
        assert!(stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        ucmd.args(&["-s", "10fb", "probe"])
            .fails_with_code(1)
            .stderr_contains("Invalid number: '10fb'");
    }
}

#[uutests::wasi_ignore(NoFifo)]
#[cfg(not(windows))]
mod fifo {
    use super::*;

    #[test]
    fn test_fifo_error_size_only() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkfifo("fifo");
        ucmd.args(&["-s", "0", "fifo"])
            .fails()
            .no_stdout()
            .stderr_contains("cannot open 'fifo' for writing: No such device or address");
    }

    #[test]
    fn test_fifo_as_reference_has_no_size() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkfifo("fifo");
        at.write(FILE1, "1234567890");

        // ESPIPE reads "Illegal seek" with glibc and "Invalid seek" with musl.
        ucmd.args(&["-r", "fifo", FILE1])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("truncate: cannot get the size of 'fifo': ");
        assert_eq!(at.read(FILE1), "1234567890");
    }

    #[test]
    fn test_fifo_as_reference_is_not_opened() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkfifo("fifo");
        at.write(FILE1, "1234567890");
        let fifo = at.plus("fifo");

        // A blocking write-only open returns as soon as a reader shows up, so a
        // writer still waiting afterwards proves the FIFO was not opened.
        let writer = {
            let fifo = fifo.clone();
            std::thread::spawn(move || std::fs::OpenOptions::new().write(true).open(fifo))
        };
        std::thread::sleep(std::time::Duration::from_millis(500));

        ucmd.args(&["-r", "fifo", FILE1]).fails_with_code(1);

        let opened = writer.is_finished();

        // Release the writer so the thread can be joined either way.
        drop(std::fs::File::open(&fifo));
        writer.join().unwrap().unwrap();

        assert!(!opened, "truncate opened the FIFO");
    }

    #[test]
    fn test_fifo_error_reference_file_only() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkfifo("fifo");
        at.make_file("reference_file");
        ucmd.args(&["-r", "reference_file", "fifo"])
            .fails()
            .no_stdout()
            .stderr_contains("cannot open 'fifo' for writing: No such device or address");
    }

    #[test]
    fn test_fifo_error_reference_and_size() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkfifo("fifo");
        at.make_file("reference_file");
        ucmd.args(&["-r", "reference_file", "-s", "+0", "fifo"])
            .fails()
            .no_stdout()
            .stderr_contains("cannot open 'fifo' for writing: No such device or address");
    }
}
