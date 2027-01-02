// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) bogusfile emptyfile abcdefghijklmnopqrstuvwxyz abcdefghijklmnopqrstu EOVERFLOW

use rstest::rstest;
#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
use std::io::{Read, Seek, SeekFrom};
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util_name;
static INPUT: &str = "lorem_ipsum.txt";

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_stdin_default() {
    new_ucmd!()
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_default.expected");
}

#[test]
fn test_stdin_1_line_obsolete() {
    new_ucmd!()
        .args(&["-1"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_1_line.expected");
}

#[test]
fn test_stdin_1_line() {
    new_ucmd!()
        .args(&["-n", "1"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_1_line.expected");
}

#[test]
fn test_stdin_negative_23_line() {
    new_ucmd!()
        .args(&["-n", "-23"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_1_line.expected");
}

#[test]
fn test_stdin_5_chars() {
    new_ucmd!()
        .args(&["-c", "5"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_5_chars.expected");
}

#[test]
fn test_single_default() {
    new_ucmd!()
        .arg(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_default.expected");
}

#[test]
fn test_single_1_line_obsolete() {
    new_ucmd!()
        .args(&["-1", INPUT])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_1_line.expected");
}

#[test]
fn test_single_1_line() {
    new_ucmd!()
        .args(&["-n", "1", INPUT])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_1_line.expected");
}

#[test]
fn test_single_1_line_presume_input_pipe() {
    new_ucmd!()
        .args(&["---presume-input-pipe", "-n", "1", INPUT])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_1_line.expected");
}

#[test]
fn test_single_5_chars() {
    new_ucmd!()
        .args(&["-c", "5", INPUT])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_5_chars.expected");
}

#[test]
fn test_verbose() {
    new_ucmd!()
        .args(&["-v", INPUT])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_verbose.expected");
}

#[test]
fn test_spams_newline() {
    new_ucmd!().pipe_in("a").succeeds().stdout_is("a");
}

#[test]
fn test_byte_syntax() {
    new_ucmd!()
        .args(&["-1c"])
        .pipe_in("abc")
        .succeeds()
        .stdout_is("a");
}

#[test]
fn test_line_syntax() {
    new_ucmd!()
        .args(&["-n", "2048m"])
        .pipe_in("a\n")
        .succeeds()
        .stdout_is("a\n");
}

#[test]
fn test_zero_terminated_syntax() {
    new_ucmd!()
        .args(&["-z", "-n", "1"])
        .pipe_in("x\0y")
        .succeeds()
        .stdout_is("x\0");
}

#[test]
fn test_zero_terminated_syntax_2() {
    new_ucmd!()
        .args(&["-z", "-n", "2"])
        .pipe_in("x\0y")
        .succeeds()
        .stdout_is("x\0y");
}

#[test]
fn test_non_terminated_input() {
    new_ucmd!()
        .args(&["-n", "-1"])
        .pipe_in("x\ny")
        .succeeds()
        .stdout_is("x\n");
}

#[test]
fn test_zero_terminated_negative_lines() {
    new_ucmd!()
        .args(&["-z", "-n", "-1"])
        .pipe_in("x\0y\0z\0")
        .succeeds()
        .stdout_is("x\0y\0");
}

#[test]
fn test_negative_byte_syntax() {
    new_ucmd!()
        .args(&["--bytes=-2"])
        .pipe_in("a\n")
        .succeeds()
        .no_output();
}

#[test]
fn test_negative_bytes_greater_than_input_size_stdin() {
    new_ucmd!()
        .args(&["-c", "-2"])
        .pipe_in("a")
        .succeeds()
        .no_output();
}

#[test]
fn test_negative_bytes_greater_than_input_size_file() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write_bytes("f", b"a");
    ts.ucmd().args(&["-c", "-2", "f"]).succeeds().no_output();
}

#[test]
fn test_negative_zero_lines() {
    new_ucmd!()
        .arg("--lines=-0")
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_is("a\nb\n");
    new_ucmd!()
        .arg("--lines=-0")
        .pipe_in("a\nb")
        .succeeds()
        .stdout_is("a\nb");
}

#[test]
fn test_negative_zero_bytes() {
    new_ucmd!()
        .args(&["--bytes=-0"])
        .pipe_in("qwerty")
        .succeeds()
        .stdout_is("qwerty");
}

#[test]
fn test_zero_bytes_with_suffix() {
    // --bytes=0K makes head stop before draining stdin, so the harness's write may fail
    // with EPIPE. That is expected and must not fail the test.
    //
    // "0K" must be 0 bytes, not 1KiB (bare suffix parses as 1)
    new_ucmd!()
        .args(&["--bytes=0K"])
        .ignore_stdin_write_error()
        .pipe_in("qwerty")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
    new_ucmd!()
        .args(&["--bytes=00K"])
        .ignore_stdin_write_error()
        .pipe_in("qwerty")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
    new_ucmd!()
        .args(&["--bytes=+0K"])
        .ignore_stdin_write_error()
        .pipe_in("qwerty")
        .ignore_stdin_write_error()
        .succeeds()
        .no_output();
}
#[test]
fn test_no_such_file_or_directory() {
    new_ucmd!()
        .arg("no_such_file.toml")
        .fails()
        .stderr_contains("cannot open 'no_such_file.toml' for reading: No such file or directory");
}

#[test]
fn test_lines_leading_zeros() {
    new_ucmd!()
        .arg("--lines=010")
        .pipe_in("\n\n\n\n\n\n\n\n\n\n\n\n")
        .succeeds()
        .stdout_is("\n\n\n\n\n\n\n\n\n\n");
}

/// Test that each non-existent files gets its own error message printed.
#[test]
fn test_multiple_nonexistent_files() {
    new_ucmd!()
        .args(&["bogusfile1", "bogusfile2"])
        .fails()
        .stdout_does_not_contain("==> bogusfile1 <==")
        .stderr_contains("cannot open 'bogusfile1' for reading: No such file or directory")
        .stdout_does_not_contain("==> bogusfile2 <==")
        .stderr_contains("cannot open 'bogusfile2' for reading: No such file or directory");
}

// there was a bug not caught by previous tests
// where for negative n > 3, the total amount of lines
// was correct, but it would eat from the second line
#[test]
fn test_sequence_fixture() {
    new_ucmd!()
        .args(&["-n", "-10", "sequence"])
        .succeeds()
        .stdout_is_fixture("sequence.expected");
}
#[test]
fn test_file_backwards() {
    new_ucmd!()
        .args(&["-c", "-10", "lorem_ipsum.txt"])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_backwards_file.expected");
}

#[test]
fn test_zero_terminated() {
    new_ucmd!()
        .args(&["-z", "zero_terminated.txt"])
        .succeeds()
        .stdout_is_fixture("zero_terminated.expected");
}

#[test]
fn test_obsolete_extras() {
    new_ucmd!()
        .args(&["-5zv"])
        .pipe_in("1\x002\x003\x004\x005\x006")
        .succeeds()
        .stdout_is("==> 'standard input' <==\n1\x002\x003\x004\x005\0");
}

#[test]
fn test_obsolete_lines_suffix() {
    // `l` selects lines and keeps the multiplier of an earlier suffix.
    for (arg, expected) in [
        ("-2l", "a\nb\n"),
        ("-2cl", "a\nb\n"),
        ("-2lc", "a\n"),
        ("-3lq", "a\nb\nc\n"),
    ] {
        new_ucmd!()
            .arg(arg)
            .pipe_in("a\nb\nc\nd\n")
            .succeeds()
            .stdout_only(expected);
    }
    new_ucmd!()
        .args(&["-0l", "lorem_ipsum.txt"])
        .succeeds()
        .no_output();

    let input = "x\n".repeat(600);
    new_ucmd!()
        .arg("-1bl")
        .pipe_in(input.as_str())
        .succeeds()
        .stdout_only("x\n".repeat(512));
    new_ucmd!()
        .arg("-1lb")
        .pipe_in(input.as_str())
        .succeeds()
        .stdout_only("x\n".repeat(256));
}

#[test]
fn test_obsolete_bad_format_names_the_argument() {
    for arg in ["-5x", "-5c3"] {
        new_ucmd!()
            .arg(arg)
            .fails_with_code(1)
            .stderr_is(format!("head: parse error: bad argument format: '{arg}'\n"));
    }
}

#[test]
fn test_multiple_files() {
    new_ucmd!()
        .args(&["emptyfile.txt", "emptyfile.txt"])
        .succeeds()
        .stdout_is("==> emptyfile.txt <==\n\n==> emptyfile.txt <==\n");
}

#[test]
fn test_multiple_files_with_stdin() {
    new_ucmd!()
        .args(&["emptyfile.txt", "-", "emptyfile.txt"])
        .pipe_in("hello\n")
        .succeeds()
        .stdout_is(
            "==> emptyfile.txt <==

==> 'standard input' <==
hello

==> emptyfile.txt <==
",
        );
}

#[test]
fn test_bad_utf8() {
    let bytes: &[u8] = b"\xfc\x80\x80\x80\x80\xaf";
    new_ucmd!()
        .args(&["-c", "6"])
        .pipe_in(bytes)
        .succeeds()
        .stdout_is_bytes(bytes);
}

#[test]
fn test_bad_utf8_lines() {
    let input: &[u8] =
        b"\xfc\x80\x80\x80\x80\xaf\nb\xfc\x80\x80\x80\x80\xaf\nb\xfc\x80\x80\x80\x80\xaf";
    let output = b"\xfc\x80\x80\x80\x80\xaf\nb\xfc\x80\x80\x80\x80\xaf\n";
    new_ucmd!()
        .args(&["-n", "2"])
        .pipe_in(input)
        .succeeds()
        .stdout_is_bytes(output);
}

#[test]
fn test_head_invalid_num() {
    new_ucmd!()
        .args(&["-c", "1024R", "emptyfile.txt"])
        .succeeds()
        .no_output();
    new_ucmd!()
        .args(&["-n", "1024R", "emptyfile.txt"])
        .succeeds()
        .no_output();
    new_ucmd!()
        .args(&["-c", "1Y", "emptyfile.txt"])
        .succeeds()
        .no_output();
    new_ucmd!()
        .args(&["-n", "1Y", "emptyfile.txt"])
        .succeeds()
        .no_output();
    #[cfg(target_pointer_width = "32")]
    {
        let sizes = ["1000G", "10T"];
        for size in &sizes {
            new_ucmd!().args(&["-c", size]).succeeds();
        }
    }
    #[cfg(target_pointer_width = "32")]
    {
        let sizes = ["-1000G", "-10T"];
        for size in &sizes {
            new_ucmd!().args(&["-c", size]).succeeds().no_output();
        }
    }
    new_ucmd!()
        .args(&["-c", "-³"])
        .fails()
        .stderr_is("head: invalid number of bytes: '³'\n");
}

#[test]
fn test_head_num_with_undocumented_sign_bytes() {
    // tail: '-' is not documented (8.32 man pages)
    // head: '+' is not documented (8.32 man pages)
    const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz";
    new_ucmd!()
        .args(&["-c", "5"])
        .pipe_in(ALPHABET)
        .succeeds()
        .stdout_is("abcde");
    new_ucmd!()
        .args(&["-c", "-5"])
        .pipe_in(ALPHABET)
        .succeeds()
        .stdout_is("abcdefghijklmnopqrstu");
    new_ucmd!()
        .args(&["-c", "+5"])
        .pipe_in(ALPHABET)
        .succeeds()
        .stdout_is("abcde");
}

#[test]
fn test_presume_input_pipe_default() {
    new_ucmd!()
        .args(&["---presume-input-pipe"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_default.expected");
}

#[test]
fn test_presume_input_pipe_5_chars() {
    new_ucmd!()
        .args(&["-c", "5", "---presume-input-pipe"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_5_chars.expected");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_all_but_last_bytes_large_file_piped() {
    // Validate print-all-but-last-n-bytes with a large piped-in (i.e. non-seekable) file.
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;

    // First, create all our fixtures.
    let seq_20000_file_name = "seq_20000";
    let seq_19000_file_name = "seq_19000";
    let seq_19001_20000_file_name = "seq_19001_20000";
    scene
        .cmd("seq")
        .arg("20000")
        .set_stdout(fixtures.make_file(seq_20000_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .arg("19000")
        .set_stdout(fixtures.make_file(seq_19000_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .args(&["19001", "20000"])
        .set_stdout(fixtures.make_file(seq_19001_20000_file_name))
        .succeeds();

    let seq_19001_20000_file_length = fixtures
        .open(seq_19001_20000_file_name)
        .metadata()
        .unwrap()
        .len();
    scene
        .ucmd()
        .args(&["-c", &format!("-{seq_19001_20000_file_length}")])
        .pipe_in_fixture(seq_20000_file_name)
        .succeeds()
        .stdout_only_fixture(seq_19000_file_name);
}

#[test]
fn test_all_but_last_lines_large_file_presume_input_pipe() {
    // Validate print-all-but-last-n-lines on the non-seekable path for a large terminated input.
    // This input shape forces repeated buffer reuse while some chunks end mid-line.
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;

    let input_file_name = "reused_line_chunks";
    let expected_output_file_name = "reused_line_chunks_elide_last";
    let line = "aaaaaa\n";
    let input_line_count: usize = 20_000;

    let mut input = String::with_capacity(line.len() * input_line_count);
    for _ in 0..input_line_count {
        input.push_str(line);
    }
    fixtures.write(input_file_name, &input);
    fixtures.write(
        expected_output_file_name,
        &line.repeat(input_line_count - 1),
    );

    scene
        .ucmd()
        .args(&["---presume-input-pipe", "-n", "-1", input_file_name])
        .succeeds()
        .stdout_only_fixture(expected_output_file_name);
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_all_but_last_lines_large_file() {
    // Create our fixtures on the fly. We need the input file to be at least double
    // the size of BUF_SIZE as specified in head.rs. Go for something a bit bigger
    // than that.
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;
    let seq_20000_file_name = "seq_20000";
    let seq_20000_truncated_file_name = "seq_20000_truncated";
    let seq_1000_file_name = "seq_1000";
    scene
        .cmd("seq")
        .arg("20000")
        .set_stdout(fixtures.make_file(seq_20000_file_name))
        .succeeds();
    // Create a file the same as seq_20000 except for the final terminating endline.
    scene
        .ucmd()
        .args(&["-c", "-1", seq_20000_file_name])
        .set_stdout(fixtures.make_file(seq_20000_truncated_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .arg("1000")
        .set_stdout(fixtures.make_file(seq_1000_file_name))
        .succeeds();

    // Now run our tests.
    scene
        .ucmd()
        .args(&["-n", "-19000", seq_20000_file_name])
        .succeeds()
        .stdout_only_fixture(seq_1000_file_name);

    scene
        .ucmd()
        .args(&["-n", "-20000", seq_20000_file_name])
        .succeeds()
        .stdout_only_fixture("emptyfile.txt");

    scene
        .ucmd()
        .args(&["-n", "-20001", seq_20000_file_name])
        .succeeds()
        .stdout_only_fixture("emptyfile.txt");

    // Confirm correct behavior when the input file doesn't end with a newline.
    scene
        .ucmd()
        .args(&["-n", "-19000", seq_20000_truncated_file_name])
        .succeeds()
        .stdout_only_fixture(seq_1000_file_name);

    scene
        .ucmd()
        .args(&["-n", "-20000", seq_20000_truncated_file_name])
        .succeeds()
        .stdout_only_fixture("emptyfile.txt");

    scene
        .ucmd()
        .args(&["-n", "-20001", seq_20000_truncated_file_name])
        .succeeds()
        .stdout_only_fixture("emptyfile.txt");
}

#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
#[uutests::wasi_ignore(StdinPositionNotPreserved)]
#[test]
fn test_validate_stdin_offset_lines() {
    // A handful of unix-only tests to validate behavior when reading from stdin on a seekable
    // file. GNU-compatibility requires that the stdin file be left such that if another
    // process is invoked on the same stdin file after head has run, the subsequent file should
    // start reading from the byte after the last byte printed by head.
    // Since this is unix-only requirement, keep this as a separate test rather than adding a
    // conditionally-compiled segment to multiple tests.
    //
    // Test scenarios...
    // 1 - Print the first n lines
    // 2 - Print all-but the last n lines
    // 3 - Print all but the last n lines, large file.
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;

    // Test 1 - Print the first n lines
    fixtures.write("f1", "a\nb\nc\n");
    let file = fixtures.open("f1");
    let mut file_shadow = file.try_clone().unwrap();
    scene
        .ucmd()
        .args(&["-n", "1"])
        .set_stdin(file)
        .succeeds()
        .stdout_only("a\n");
    let mut bytes_remaining_in_stdin = vec![];
    assert_eq!(
        file_shadow
            .read_to_end(&mut bytes_remaining_in_stdin)
            .unwrap(),
        4
    );
    assert_eq!(
        String::from_utf8(bytes_remaining_in_stdin).unwrap(),
        "b\nc\n"
    );

    // Test 2 - Print all-but the last n lines
    fixtures.write("f2", "a\nb\nc\n");
    let file = fixtures.open("f2");
    let mut file_shadow = file.try_clone().unwrap();
    scene
        .ucmd()
        .args(&["-n", "-1"])
        .set_stdin(file)
        .succeeds()
        .stdout_only("a\nb\n");
    let mut bytes_remaining_in_stdin = vec![];
    assert_eq!(
        file_shadow
            .read_to_end(&mut bytes_remaining_in_stdin)
            .unwrap(),
        2
    );
    assert_eq!(String::from_utf8(bytes_remaining_in_stdin).unwrap(), "c\n");

    // Test 3 - Print all but the last n lines, large input file.
    // First, create all our fixtures.
    let seq_20000_file_name = "seq_20000";
    let seq_1000_file_name = "seq_1000";
    let seq_1001_20000_file_name = "seq_1001_20000";
    scene
        .cmd("seq")
        .arg("20000")
        .set_stdout(fixtures.make_file(seq_20000_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .arg("1000")
        .set_stdout(fixtures.make_file(seq_1000_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .args(&["1001", "20000"])
        .set_stdout(fixtures.make_file(seq_1001_20000_file_name))
        .succeeds();

    let file = fixtures.open(seq_20000_file_name);
    let file_shadow = file.try_clone().unwrap();
    scene
        .ucmd()
        .args(&["-n", "-19000"])
        .set_stdin(file)
        .succeeds()
        .stdout_only_fixture(seq_1000_file_name);
    scene
        .cmd("cat")
        .set_stdin(file_shadow)
        .succeeds()
        .stdout_only_fixture(seq_1001_20000_file_name);

    // Test 4 - All but the last n lines of a large file whose stdin offset is
    // already past the first line.
    scene
        .cmd("seq")
        .args(&["2", "1000"])
        .set_stdout(fixtures.make_file("seq_2_1000"))
        .succeeds();
    let file = fixtures.open(seq_20000_file_name);
    let mut file_shadow = file.try_clone().unwrap();
    let mut first_line = [0u8; 2];
    file_shadow.read_exact(&mut first_line).unwrap();
    assert_eq!(&first_line, b"1\n");
    scene
        .ucmd()
        .args(&["-n", "-19000"])
        .set_stdin(file)
        .succeeds()
        .stdout_only_fixture("seq_2_1000");
    scene
        .cmd("cat")
        .set_stdin(file_shadow)
        .succeeds()
        .stdout_only_fixture(seq_1001_20000_file_name);
}

#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
#[test]
#[cfg_attr(
    wasi_runner,
    ignore = "WASI: stdin file position not preserved through wasmtime"
)]
fn test_stdin_offset_past_eof() {
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;
    scene
        .cmd("seq")
        .arg("20000")
        .set_stdout(fixtures.make_file("seq_20000"))
        .succeeds();

    for args in [["-n", "-1"], ["-c", "-1"]] {
        let mut file = fixtures.open("seq_20000");
        file.seek(SeekFrom::End(100)).unwrap();
        scene
            .ucmd()
            .args(&args)
            .set_stdin(file)
            .succeeds()
            .no_output();
    }
}

#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
#[uutests::wasi_ignore(StdinPositionNotPreserved)]
#[test]
fn test_validate_stdin_offset_bytes() {
    // A handful of unix-only tests to validate behavior when reading from stdin on a seekable
    // file. GNU-compatibility requires that the stdin file be left such that if another
    // process is invoked on the same stdin file after head has run, the subsequent file should
    // start reading from the byte after the last byte printed by head.
    // Since this is unix-only requirement, keep this as a separate test rather than adding a
    // conditionally-compiled segment to multiple tests.
    //
    // Test scenarios...
    // 1 - Print the first n bytes
    // 2 - Print all-but the last n bytes
    // 3 - Print all-but the last n bytes, with n=0 (i.e. print everything)
    // 4 - Print all but the last n bytes, large file.
    let scene = TestScenario::new(util_name!());
    let fixtures = &scene.fixtures;

    // Test 1 - Print the first n bytes
    fixtures.write("f1", "abc\ndef\n");
    let file = fixtures.open("f1");
    let mut file_shadow = file.try_clone().unwrap();
    scene
        .ucmd()
        .args(&["-c", "2"])
        .set_stdin(file)
        .succeeds()
        .stdout_only("ab");
    let mut bytes_remaining_in_stdin = vec![];
    assert_eq!(
        file_shadow
            .read_to_end(&mut bytes_remaining_in_stdin)
            .unwrap(),
        6
    );
    assert_eq!(
        String::from_utf8(bytes_remaining_in_stdin).unwrap(),
        "c\ndef\n"
    );

    // Test 2 - Print all-but the last n bytes
    fixtures.write("f2", "abc\ndef\n");
    let file = fixtures.open("f2");
    let mut file_shadow = file.try_clone().unwrap();
    scene
        .ucmd()
        .args(&["-c", "-3"])
        .set_stdin(file)
        .succeeds()
        .stdout_only("abc\nd");
    let mut bytes_remaining_in_stdin = vec![];
    assert_eq!(
        file_shadow
            .read_to_end(&mut bytes_remaining_in_stdin)
            .unwrap(),
        3
    );
    assert_eq!(String::from_utf8(bytes_remaining_in_stdin).unwrap(), "ef\n");

    // Test 3 - Print all-but the last n bytes, n=0 (i.e. print everything)
    fixtures.write("f3", "abc\ndef\n");
    let file = fixtures.open("f3");
    let mut file_shadow = file.try_clone().unwrap();
    scene
        .ucmd()
        .args(&["-c", "-0"])
        .set_stdin(file)
        .succeeds()
        .stdout_only("abc\ndef\n");
    let mut bytes_remaining_in_stdin = vec![];
    assert_eq!(
        file_shadow
            .read_to_end(&mut bytes_remaining_in_stdin)
            .unwrap(),
        0
    );
    assert_eq!(String::from_utf8(bytes_remaining_in_stdin).unwrap(), "");

    // Test 4 - Print all but the last n bytes, large input file.
    // First, create all our fixtures.
    let seq_20000_file_name = "seq_20000";
    let seq_19000_file_name = "seq_19000";
    let seq_19001_20000_file_name = "seq_19001_20000";
    scene
        .cmd("seq")
        .arg("20000")
        .set_stdout(fixtures.make_file(seq_20000_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .arg("19000")
        .set_stdout(fixtures.make_file(seq_19000_file_name))
        .succeeds();
    scene
        .cmd("seq")
        .args(&["19001", "20000"])
        .set_stdout(fixtures.make_file(seq_19001_20000_file_name))
        .succeeds();

    let file = fixtures.open(seq_20000_file_name);
    let file_shadow = file.try_clone().unwrap();
    let seq_19001_20000_file_length = fixtures
        .open(seq_19001_20000_file_name)
        .metadata()
        .unwrap()
        .len();
    scene
        .ucmd()
        .args(&["-c", &format!("-{seq_19001_20000_file_length}")])
        .set_stdin(file)
        .succeeds()
        .stdout_only_fixture(seq_19000_file_name);
    scene
        .cmd("cat")
        .set_stdin(file_shadow)
        .succeeds()
        .stdout_only_fixture(seq_19001_20000_file_name);

    // Test 5 - All but the last n bytes of a large file whose stdin offset is
    // already past the first line.
    scene
        .cmd("seq")
        .args(&["2", "10000"])
        .set_stdout(fixtures.make_file("seq_2_10000"))
        .succeeds();
    scene
        .cmd("seq")
        .args(&["10001", "20000"])
        .set_stdout(fixtures.make_file("seq_10001_20000"))
        .succeeds();
    let file = fixtures.open(seq_20000_file_name);
    let mut file_shadow = file.try_clone().unwrap();
    let mut first_line = [0u8; 2];
    file_shadow.read_exact(&mut first_line).unwrap();
    assert_eq!(&first_line, b"1\n");
    let suffix_length = fixtures.open("seq_10001_20000").metadata().unwrap().len();
    scene
        .ucmd()
        .args(&["-c", &format!("-{suffix_length}")])
        .set_stdin(file)
        .succeeds()
        .stdout_only_fixture("seq_2_10000");
    scene
        .cmd("cat")
        .set_stdin(file_shadow)
        .succeeds()
        .stdout_only_fixture("seq_10001_20000");
}

#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_read_backwards_bytes_proc_fs_version() {
    let ts = TestScenario::new(util_name!());

    let args = ["-c", "-1", "/proc/version"];
    let result = ts.ucmd().args(&args).succeeds();
    assert!(!result.stdout().is_empty());
}

#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest::rstest]
#[case::bytes("-c")]
#[case::lines("--lines")]
fn test_read_backwards_proc_fs_modules(#[case] count_option: &str) {
    // Kernels built without module support have no /proc/modules.
    if !std::path::Path::new("/proc/modules").exists() {
        return;
    }
    let ts = TestScenario::new(util_name!());

    let result = ts
        .ucmd()
        .args(&[count_option, "-1", "/proc/modules"])
        .succeeds();

    // Only expect output if the file is not empty, e.g. it is empty in default WSL2.
    if !ts.fixtures.read("/proc/modules").is_empty() {
        assert!(!result.stdout().is_empty());
    }
}

#[cfg(all(
    not(target_vendor = "apple"),
    not(target_os = "android"),
    not(target_os = "freebsd"),
    not(target_os = "openbsd"),
    not(windows)
))]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_read_backwards_bytes_sys_kernel_profiling() {
    let ts = TestScenario::new(util_name!());
    // in case the kernel was not built with profiling support, e.g. WSL
    if !ts.fixtures.file_exists("/sys/kernel/profiling") {
        println!("test skipped: /sys/kernel/profiling does not exist");
        return;
    }
    let args = ["-c", "-1", "/sys/kernel/profiling"];
    let result = ts.ucmd().args(&args).succeeds();
    let stdout_str = result.stdout_str();
    assert_eq!(stdout_str.len(), 1);
    assert!(stdout_str == "0" || stdout_str == "1");
}

#[test]
fn test_value_too_large() {
    const MAX: u64 = u64::MAX;

    new_ucmd!()
        .args(&["-n", format!("{MAX}0").as_str(), "lorem_ipsum.txt"])
        .succeeds();
}

#[test]
fn test_all_but_last_lines_huge_count_does_not_panic() {
    // https://github.com/uutils/coreutils/issues/12836
    new_ucmd!()
        .args(&["-n=-116265256266241262252526", "lorem_ipsum.txt"])
        .succeeds()
        .no_stdout();
}

#[test]
fn test_all_but_last_bytes_huge_count_does_not_panic() {
    // https://github.com/uutils/coreutils/issues/12837
    new_ucmd!()
        .args(&["-c=-116265256266241262252526", "lorem_ipsum.txt"])
        .succeeds()
        .no_stdout();
}

#[test]
fn test_all_but_last_lines() {
    new_ucmd!()
        .args(&["-n", "-15", "lorem_ipsum.txt"])
        .succeeds()
        .stdout_is_fixture("lorem_ipsum_backwards_15_lines.expected");
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest::rstest]
#[case::first_lines("-n", "1")]
#[case::first_bytes("-c", "1")]
#[case::all_but_last_lines("-n", "-1")]
#[case::all_but_last_bytes("-c", "-1")]
fn test_input_read_error(#[case] option: &str, #[case] count: &str) {
    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO));
    new_ucmd!()
        .args(&[option, count, "/proc/self/mem"])
        .fails_with_code(1)
        .stderr_only(format!("head: error reading '/proc/self/mem': {error}\n"));
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_stdin_read_error() {
    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO));
    new_ucmd!()
        .args(&["-n", "1"])
        .set_stdin(std::fs::File::open("/proc/self/mem").unwrap())
        .fails_with_code(1)
        .stderr_only(format!("head: error reading 'standard input': {error}\n"));
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest::rstest]
#[case::first_lines("-n", "1")]
#[case::first_bytes("-c", "5")]
fn test_mid_stream_write_error(#[case] option: &str, #[case] count: &str) {
    let ts = TestScenario::new(util_name!());
    ts.fixtures
        .write("input", &format!("{}\n", "x".repeat(128 * 1024)));

    ts.ucmd()
        .args(&[option, count, "input"])
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails_with_code(1)
        .stderr_is("head: error writing 'standard output': No space left on device\n");
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest::rstest]
#[case::all_but_last_lines("-n")]
#[case::all_but_last_bytes("-c")]
fn test_mid_stream_write_error_with_piped_input(#[case] option: &str) {
    // Make the output larger than the buffer so the error occurs during the copy.
    let line = format!("{}\n", "x".repeat(4095));
    new_ucmd!()
        .args(&[option, "-1"])
        .pipe_in(line.repeat(40))
        .ignore_stdin_write_error()
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails_with_code(1)
        .stderr_is("head: error writing 'standard output': No space left on device\n");
}

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
#[test]
fn test_write_to_dev_full() {
    use std::fs::OpenOptions;

    for append in [true, false] {
        {
            let dev_full = OpenOptions::new()
                .write(true)
                .append(append)
                .open("/dev/full")
                .unwrap();

            new_ucmd!()
                .pipe_in_fixture(INPUT)
                .set_stdout(dev_full)
                .fails()
                .stderr_is("head: error writing 'standard output': No space left on device\n");
        }
    }
}

/// The output of several files is written at the end, and its error must still be reported.
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
#[test]
fn test_write_to_dev_full_multiple_files() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.write("a", "a\n");
    ts.fixtures.write("b", "b\n");
    let dev_full = std::fs::File::create("/dev/full").unwrap();
    ts.ucmd()
        .args(&["a", "b"])
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is("head: error writing 'standard output': No space left on device\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_head_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a test file with non-UTF-8 bytes in the name
    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);

    std::fs::write(at.plus(non_utf8_name), "line1\nline2\nline3\n").unwrap();

    let result = scene.ucmd().arg(non_utf8_name).succeeds();

    let output = result.stdout_str_lossy();
    assert!(output.contains("line1"));
    assert!(output.contains("line2"));
    assert!(output.contains("line3"));
}
// Test that head handles non-UTF-8 file names without crashing

#[test]
fn test_do_not_attempt_to_read_a_directory() {
    new_ucmd!()
        .arg(".")
        .fails_with_code(1)
        .stderr_contains("error reading '.'");
}

/// Regression test for <https://github.com/uutils/coreutils/issues/12215>
/// `head -c0 <directory>` should succeed (nothing to read), matching GNU.
#[test]
fn test_zero_bytes_on_directory_succeeds() {
    new_ucmd!().args(&["-c", "0", "."]).succeeds().no_output();
}

/// `head -n0 <directory>` should also succeed.
#[test]
fn test_zero_lines_on_directory_succeeds() {
    new_ucmd!().args(&["-n", "0", "."]).succeeds().no_output();
}

/// GNU `head` prints the `==> name <==` header for every file argument
/// (including directories) when invoked with multiple files. With non-zero
/// output, directories also produce an "Is a directory" error after the
/// header.
#[cfg(not(windows))]
#[test]
fn test_directory_header_with_multiple_files() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("d");
    at.write("f", "hello\n");
    ts.ucmd()
        .args(&["-c", "5", "d", "f"])
        .fails_with_code(1)
        .stdout_is("==> d <==\n\n==> f <==\nhello")
        .stderr_contains("Is a directory");
}

/// Errors come after the output of the files before them, as with GNU.
#[cfg(not(windows))]
#[test]
fn test_errors_after_earlier_output() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("a", "a1\na2\n");
    at.mkdir("d");
    at.write("b", "b1\n");
    ts.ucmd()
        .args(&["-n1", "a", "missing", "d", "b"])
        .stderr_to_stdout()
        .fails_with_code(1)
        .stdout_is(
            "==> a <==\na1\n\
             head: cannot open 'missing' for reading: No such file or directory\n\
             \n==> d <==\n\
             head: error reading 'd': Is a directory\n\
             \n==> b <==\nb1\n",
        );
}

/// With `-c 0` (zero output), the directory header is still printed but no
/// error is emitted.
#[cfg(not(windows))]
#[test]
fn test_directory_header_with_multiple_files_zero_output() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("d");
    at.write("f", "hello\n");
    ts.ucmd()
        .args(&["-c", "0", "d", "f"])
        .succeeds()
        .stdout_is("==> d <==\n\n==> f <==\n")
        .no_stderr();
}

#[cfg(unix)]
#[uutests::wasi_ignore(StdioHandlesOpaque)]
#[rstest::rstest]
#[case::first_bytes("-c1", "x")]
#[case::first_lines("-n1", "x\n")]
#[case::all_but_last_bytes("-c-1", "x\ny")]
#[case::all_but_last_lines("-n-1", "x\n")]
#[case::all_but_zero("-n-0", "x\ny\n")]
fn test_directory_stdin_and_next_operand(#[case] mode: &str, #[case] next: &str) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("next", "x\ny\n");
    scene
        .ucmd()
        .args(&[mode, "-", "next"])
        .set_stdin(std::fs::File::open(".").unwrap())
        .fails_with_code(1)
        .stderr_is("head: error reading 'standard input': Is a directory\n")
        .stdout_is(format!("==> 'standard input' <==\n\n==> next <==\n{next}"));
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest::rstest]
#[case::bytes("-c1", Some("a"))]
#[case::lines("-n1", Some("abc\n"))]
#[case::zero("-c0", Some(""))]
// A negative count needs metadata, so this also checks that injection works.
#[case::all_but_last_line("-n-1", None)]
fn test_fstat_failure(#[case] mode: &str, #[case] expected: Option<&str>) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("data", "abc\ndef\n");
    let out = match std::process::Command::new("strace")
        .args([
            "-o",
            "/dev/null",
            "-e",
            "inject=%%stat:error=EOVERFLOW",
            "-P",
        ])
        .arg(scene.fixtures.plus("data"))
        .arg(&scene.bin_path)
        .args(["head", "-v", mode, "data"])
        .current_dir(scene.fixtures.as_string())
        .env("LC_ALL", "C")
        .output()
    {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipping: strace is not installed");
            return;
        }
        result => result.expect("failed to run strace"),
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ptrace") {
        eprintln!("skipping: {stderr}");
        return;
    }

    if let Some(data) = expected {
        assert!(out.status.success(), "{stderr}");
        assert!(stderr.is_empty(), "{stderr}");
        assert_eq!(out.stdout, format!("==> data <==\n{data}").as_bytes());
    } else {
        assert_eq!(out.status.code(), Some(1), "{stderr}");
        assert!(
            stderr.starts_with("head: cannot fstat 'data': "),
            "{stderr}"
        );
        assert_eq!(out.stdout, b"==> data <==\n");
    }
}

/// GNU `head` prints the `==> name <==` header only after the file is
/// successfully opened. A file that exists but cannot be opened (e.g. no read
/// permission) must therefore produce only an error and no header.
#[cfg(unix)]
#[test]
fn test_unreadable_file_prints_no_header() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("unreadable", "secret\n");
    at.write("readable", "hello\n");
    at.set_mode("unreadable", 0o000);

    // Running as root bypasses permission checks, so the open would succeed.
    if std::fs::File::open(at.plus("unreadable")).is_ok() {
        return;
    }

    ts.ucmd()
        .args(&["-c", "5", "unreadable", "readable"])
        .fails_with_code(1)
        .stdout_is("==> readable <==\nhello")
        .stdout_does_not_contain("==> unreadable <==")
        .stderr_contains("cannot open 'unreadable' for reading: Permission denied");
}

/// Regression for #13887: writing the `==> filename <==` verbose header to a
/// full/closed stdout must surface the write error instead of panicking inside
/// `print_verbatim(...).unwrap()`. A filename longer than the stdout buffer
/// forces the header write to flush mid-write so the failure surfaces inside
/// the filename write rather than at the next checked one.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_verbose_header_write_error_long_filename() {
    use std::fs::File;

    let dev_full =
        File::create("/dev/full").expect("Failed to open /dev/full - test must run on Linux");

    let long_path = format!("/dev/{}null", "./".repeat(512));

    new_ucmd!()
        .arg("-v")
        .arg(long_path)
        .set_stdout(dev_full)
        .fails()
        .code_is(1)
        .stderr_contains("No space left on device");
}

/// Regression for #11972: head must reject directories detected on the
/// open fd, not via a separate `Path::is_dir()` call. A symlink that
/// resolves to a directory must still be rejected — verifying the fd
/// check survives an indirection.
#[test]
#[cfg(unix)]
fn test_head_rejects_directory_through_symlink() {
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("real_dir");
    symlink("real_dir", at.plus("link_to_dir")).unwrap();

    scene
        .ucmd()
        .arg("link_to_dir")
        .fails_with_code(1)
        .stderr_contains("Is a directory");
}

/// Regression for #11972: a symlink that points to a regular file must
/// still be readable by head (the fd-based check must distinguish the
/// fd's mode, not the symlink's).
#[test]
#[cfg(unix)]
fn test_head_follows_symlink_to_regular_file() {
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("regular", "hello\n");
    symlink("regular", at.plus("link_to_regular")).unwrap();

    scene
        .ucmd()
        .arg("link_to_regular")
        .succeeds()
        .stdout_is("hello\n");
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

        // The number parsed; it is the unit that did not.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
head: invalid number of bytes: '1fb'
   ╭─[ head:1:10 ]
   │
 1 │ head -c 1fb /dev/null
   │          ─┬
   │           ╰── not a known unit
   │
   │ Help: a size is a number and an optional unit: K, M, G and so on for 1024, KB, MB, GB for 1000
───╯"
        );
    }

    #[test]
    fn test_snippet_underlines_a_size_with_no_number() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--bytes=xyz", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // Nothing usable was read, so the whole value is underlined, and the
        // message already says what is wrong.
        assert!(stderr.contains("head:1:14"), "{stderr}");
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_snippet_preserves_obsolete_option_spelling() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-5", "-c", "1fb", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("1 │ head -5 -c 1fb /dev/null"), "{stderr}");
        assert!(!stderr.contains("head -n 5 -c"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-c", "1fb", "/dev/null"])
            .fails_with_code(1)
            .stderr_is("head: invalid number of bytes: '1fb'\n");
    }
}

#[rstest::rstest]
#[case::empty("", "''")]
#[case::minus_only("-", "''")]
#[case::plus_only("+", "'+'")]
#[case::blank(" ", "' '")]
fn test_invalid_empty_count_is_quoted(#[case] count: &str, #[case] reported: &str) {
    for (option, what) in [("-c", "bytes"), ("-n", "lines")] {
        new_ucmd!()
            .args(&[option, count, "/dev/null"])
            .fails_with_code(1)
            .stderr_is(format!("head: invalid number of {what}: {reported}\n"));
    }
}

#[test]
fn test_invalid_count_keeps_its_leading_zeros() {
    // Leading zeros are stripped only so the count is read as decimal rather
    // than octal. That is internal, so GNU still names the argument as typed.
    new_ucmd!()
        .args(&["-c", "0fb", "/dev/null"])
        .fails_with_code(1)
        .stderr_is("head: invalid number of bytes: '0fb'\n");
    new_ucmd!()
        .args(&["-n", "00x", "/dev/null"])
        .fails_with_code(1)
        .stderr_is("head: invalid number of lines: '00x'\n");
}

#[test]
fn test_count_with_trailing_blank_is_rejected() {
    // Blanks are skipped before the count, not after it.
    new_ucmd!()
        .args(&["-c", " 2"])
        .pipe_in("abc")
        .succeeds()
        .stdout_is("ab");
    for (count, reported) in [("2 ", "2 "), ("2K ", "2K "), ("-2 ", "2 ")] {
        new_ucmd!()
            .args(&["-c", count, "/dev/null"])
            .fails_with_code(1)
            .stderr_is(format!("head: invalid number of bytes: '{reported}'\n"));
        new_ucmd!()
            .args(&["-n", count, "/dev/null"])
            .fails_with_code(1)
            .stderr_is(format!("head: invalid number of lines: '{reported}'\n"));
    }
}

#[test]
fn test_lowercase_multiplier_suffixes_rejected() {
    // GNU accepts a lowercase suffix only for "k" and "m"; every other
    // multiplier must be uppercase. "b" is bare-only (no B/iB/D form).
    for suffix in ["g", "t", "p", "e", "z", "y", "r", "q"] {
        new_ucmd!()
            .args(&["-c", &format!("2{suffix}")])
            .fails_with_code(1)
            .stderr_is(format!("head: invalid number of bytes: '2{suffix}'\n"));
        new_ucmd!()
            .args(&["-n", &format!("2{suffix}")])
            .fails_with_code(1)
            .stderr_is(format!("head: invalid number of lines: '2{suffix}'\n"));
    }
}

// GNU parses every -c/-n value, not just the one that survives the
// override, and reports the first invalid one in argument order.
#[rstest]
#[case("-c", "1-3", "-n", "1", "invalid number of bytes")]
#[case("-n", "1-3", "-c", "5", "invalid number of lines")]
#[case("-c", "1-3", "-c", "2", "invalid number of bytes")]
#[case("-n", "2", "-c", "1-3", "invalid number of bytes")]
#[case("-c", "1-3", "-n", "1-4", "invalid number of bytes")]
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
        .stdout_is("abcde");
    new_ucmd!()
        .args(&["-c5", "-c7"])
        .pipe_in(input)
        .succeeds()
        .stdout_is("abcdefg");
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
fn test_header_quotes_names_needing_it() {
    // A name with a space must come back quoted, an ordinary one must not.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("plain", "p\n");
    at.write("two words", "w\n");

    ts.ucmd()
        .args(&["-n1", "plain", "two words"])
        .succeeds()
        .stdout_only("==> plain <==\np\n\n==> 'two words' <==\nw\n");
}

// Windows rejects control characters in file names, so this one is unix-only.
#[test]
#[cfg(unix)]
fn test_header_quotes_name_with_control_char() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("tab\there", "t\n");

    ts.ucmd()
        .args(&["-v", "-n1", "tab\there"])
        .succeeds()
        .stdout_only("==> 'tab'$'\\t''here' <==\nt\n");
}
