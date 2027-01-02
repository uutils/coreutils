// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (flags) lwmcL clmwL ; (path) bogusfile emptyfile manyemptylines moby notrailingnewline onelongemptyline onelongword weirdchars ioerrdir cdef
// spell-checker:ignore (linux) NOFILE
// spell-checker:ignore (encodings) big5 eucjp euckr gb18030

use rstest::rstest;
#[cfg(any(unix, feature = "json"))]
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::vec_of_size;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_count_bytes_large_stdin() {
    for n in [
        0,
        1,
        42,
        16 * 1024 - 7,
        16 * 1024 - 1,
        16 * 1024,
        16 * 1024 + 1,
        16 * 1024 + 3,
        32 * 1024,
        64 * 1024,
        80 * 1024,
        96 * 1024,
        112 * 1024,
        128 * 1024,
    ] {
        let data = vec_of_size(n);
        let expected = format!("{n}\n");
        new_ucmd!()
            .args(&["-c"])
            .pipe_in(data)
            .succeeds()
            .stdout_is_bytes(expected.as_bytes());
    }
}

#[test]
#[cfg(target_os = "linux")]
#[cfg(not(wasi_runner))]
fn test_count_bytes_page_aligned_without_splice() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input", &"x".repeat(64 * 1024));

    // Leave room for stdin, stdout, stderr and the input file, but not /dev/null.
    ucmd.args(&["-c", "input"])
        .limit(rlimit::Resource::NOFILE, 4, 4)
        .succeeds()
        .stdout_only("65536 input\n");
}

#[test]
fn test_stdin_default() {
    new_ucmd!()
        .pipe_in_fixture("lorem_ipsum.txt")
        .succeeds()
        .stdout_is("     13     109     772\n");
}

#[test]
fn test_stdin_explicit() {
    new_ucmd!()
        .pipe_in_fixture("lorem_ipsum.txt")
        .arg("-")
        .succeeds()
        .stdout_is("     13     109     772 -\n");
}

#[rstest]
#[case::utf8(&["-lwmcL"], "UTF_8_test.txt", "    303    2178   22457   23025      79\n")]
#[case::utf8_words(&["-w"], "UTF_8_weirdchars.txt", "89\n")]
#[case::utf8_line_length_words(&["-Lw"], "UTF_8_weirdchars.txt", "     89      48\n")]
#[case::utf8_line_length_chars(&["-Lm"], "UTF_8_weirdchars.txt", "    442      48\n")]
#[case::utf8_line_length_chars_words(&["-Lmw"], "UTF_8_weirdchars.txt", "     89     442      48\n")]
#[case::utf8_chars(&["-m"], "UTF_8_weirdchars.txt", "442\n")]
#[case::utf8_bytes_chars(&["-cm"], "UTF_8_weirdchars.txt", "    442     513\n")]
#[case::utf8_bytes_lines(&["-cl"], "UTF_8_weirdchars.txt", "     25     513\n")]
#[case::utf8_bytes_chars_lines(&["-cml"], "UTF_8_weirdchars.txt", "     25     442     513\n")]
#[case::utf8_chars_words(&["-mw"], "UTF_8_weirdchars.txt", "     89     442\n")]
#[case::utf8_line_length_lines(&["-Ll"], "UTF_8_weirdchars.txt", "     25      48\n")]
#[case::utf8_line_length_lines_words(&["-Llw"], "UTF_8_weirdchars.txt", "     25      89      48\n")]
#[case::utf8_lines_chars(&["-ml"], "UTF_8_weirdchars.txt", "     25     442\n")]
#[case::utf8_lines_words_chars(&["-mlw"], "UTF_8_weirdchars.txt", "     25      89     442\n")]
#[case::utf8_line_length_lines_chars(&["-Llm"], "UTF_8_weirdchars.txt", "     25     442      48\n")]
#[case::utf8_all(&["-lwmcL"], "UTF_8_weirdchars.txt", "     25      89     442     513      48\n")]
#[case::stdin_only_bytes(&["-c"], "lorem_ipsum.txt", "772\n")]
#[case::stdin_all_counts(&["-c", "-m", "-l", "-L", "-w"], "alice_in_wonderland.txt", "      5      57     302     302      66\n")]
fn test_wc_fixture(#[case] args: &[&str], #[case] fixture: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .pipe_in_fixture(fixture)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_chars_in_c_locale_count_bytes() {
    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "C")
        .pipe_in("é")
        .succeeds()
        .stdout_is("2\n");

    new_ucmd!()
        .arg("-mw")
        .env("LC_ALL", "C")
        .pipe_in("é")
        .succeeds()
        .stdout_is("      1       2\n");

    new_ucmd!()
        .arg("-ml")
        .env("LC_ALL", "C")
        .pipe_in("é")
        .succeeds()
        .stdout_is("      0       2\n");
}

#[test]
fn test_chars_invalid_byte_sequence_in_c_locale() {
    new_ucmd!()
        .arg("-mw")
        .env("LC_ALL", "C")
        .pipe_in([0xe9])
        .succeeds()
        .stdout_is("      1       1\n");
}

#[test]
fn test_ascii_control() {
    // GNU coreutils "d1" test
    new_ucmd!()
        .arg("-w")
        .pipe_in(*b"\x01\n")
        .succeeds()
        .stdout_is("1\n");
}

#[rstest]
#[case::stdin_line_len_regression(&["-L"], "\n123456", "6\n")]
#[case::files0_from_with_stdin(&["--files0-from=-"], "lorem_ipsum.txt", "13 109 772 lorem_ipsum.txt\n")]
fn test_wc_stdin(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[rstest]
#[case::single_default(&["moby_dick.txt"], "  18  204 1115 moby_dick.txt\n")]
#[case::single_only_lines(&["-l", "moby_dick.txt"], "18 moby_dick.txt\n")]
#[case::single_only_bytes(&["-c", "lorem_ipsum.txt"], "772 lorem_ipsum.txt\n")]
#[case::single_all_counts(&["-c", "-l", "-L", "-m", "-w", "alice_in_wonderland.txt"], "  5  57 302 302  66 alice_in_wonderland.txt\n")]
// Test for an empty file.
#[case::file_empty(&["-clmwL", "emptyfile.txt"], "0 0 0 0 0 emptyfile.txt\n")]
// Test for a file containing a single non-whitespace character
// *without* a trailing newline.
#[case::file_single_line_no_trailing_newline(&["-clmwL", "notrailingnewline.txt"], "1 1 2 2 1 notrailingnewline.txt\n")]
// Test for a file that has 100 empty lines (that is, the contents of
// the file are the newline character repeated one hundred times).
#[case::file_many_empty_lines(&["-clmwL", "manyemptylines.txt"], "100   0 100 100   0 manyemptylines.txt\n")]
// Test for a file that has one long line comprising only spaces.
#[case::file_one_long_line_only_spaces(&["-clmwL", "onelongemptyline.txt"], "    1     0 10001 10001 10000 onelongemptyline.txt\n")]
// Test for a file that has one long line comprising a single "word".
#[case::file_one_long_word(&["-clmwL", "onelongword.txt"], "    1     1 10001 10001 10000 onelongword.txt\n")]
fn test_wc_args(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_only(expected);
}

#[cfg(unix)]
#[test]
fn test_gnu_compatible_quotation() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("some-dir1");
    at.touch("some-dir1/12\n34.txt");

    ucmd.args(&["some-dir1/12\n34.txt"])
        .succeeds()
        .stdout_is("0 0 0 'some-dir1/12'$'\\n''34.txt'\n");
}

#[cfg(feature = "test_risky_names")]
#[test]
fn test_non_unicode_names() {
    let (at, mut ucmd) = at_and_ucmd!();

    let target1 = uucore::os_str_from_bytes(b"some-dir1/1\xC0\n.txt")
        .expect("Only unix platforms can test non-unicode names");
    let target2 = uucore::os_str_from_bytes(b"some-dir1/2\xC0\t.txt")
        .expect("Only unix platforms can test non-unicode names");

    at.mkdir("some-dir1");
    at.touch(target1);
    at.touch(target2);

    ucmd.args(&[target1, target2]).succeeds().stdout_is_bytes(
        [
            b"0 0 0 'some-dir1/1'$'\\300\\n''.txt'\n".to_vec(),
            b"0 0 0 some-dir1/2\xC0\t.txt\n".to_vec(),
            b"0 0 0 total\n".to_vec(),
        ]
        .concat(),
    );
}

#[test]
fn test_multiple_default() {
    new_ucmd!()
        .args(&[
            "lorem_ipsum.txt",
            "moby_dick.txt",
            "alice_in_wonderland.txt",
            "alice in wonderland.txt",
        ])
        .succeeds()
        .stdout_is(concat!(
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  204 1115 moby_dick.txt\n",
            "   5   57  302 alice_in_wonderland.txt\n",
            "   5   57  302 alice in wonderland.txt\n",
            "  41  427 2491 total\n",
        ));
}

/// Test that the total size of all the files in the input dictates
/// the display width.
///
/// The width in digits of any count is the width in digits of the
/// number of bytes in the file, regardless of whether the number of
/// bytes are displayed.
#[test]
fn test_file_bytes_dictate_width() {
    // . is a directory, so minimum_width should get set to 7
    #[cfg(not(windows))]
    const STDOUT: &str = concat!(
        "      0       0       0 emptyfile.txt\n",
        "      0       0       0 .\n",
        "      0       0       0 total\n",
    );
    #[cfg(windows)]
    const STDOUT: &str = concat!(
        "      0       0       0 emptyfile.txt\n",
        "      0       0       0 total\n",
    );

    // This file has 10,001 bytes. Five digits are required to
    // represent that. Even though the number of lines is 1 and the
    // number of words is 0, each of those counts is formatted with
    // five characters, filled with whitespace.
    new_ucmd!()
        .args(&["-lw", "onelongemptyline.txt"])
        .succeeds()
        .stdout_is("    1     0 onelongemptyline.txt\n");

    // This file has zero bytes. Only one digit is required to
    // represent that.
    new_ucmd!()
        .args(&["-lw", "emptyfile.txt"])
        .succeeds()
        .stdout_is("0 0 emptyfile.txt\n");

    // lorem_ipsum.txt contains 772 bytes, and alice_in_wonderland.txt contains
    // 302 bytes. The total is 1074 bytes, which has a width of 4
    new_ucmd!()
        .args(&["-lwc", "alice_in_wonderland.txt", "lorem_ipsum.txt"])
        .succeeds()
        .stdout_is(concat!(
            "   5   57  302 alice_in_wonderland.txt\n",
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  166 1074 total\n",
        ));

    new_ucmd!()
        .args(&["-lwc", "emptyfile.txt", "."])
        .fails()
        .stdout_is(STDOUT);
}

/// Test that getting counts from a directory is an error.
#[test]
fn test_read_from_directory_error() {
    let cmd = new_ucmd!().args(&["."]).fails();
    if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        // wasi-libc may report a different error string than the host libc
        cmd.stderr_contains("wc: .:");
    } else if cfg!(windows) {
        cmd.stderr_contains(".: Permission denied").no_stdout();
    } else {
        cmd.stderr_contains(".: Is a directory")
            .stdout_is("      0       0       0 .\n");
    }
}

#[cfg(unix)]
#[test]
fn test_read_error_order_with_stderr_to_stdout() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("ioerrdir");

    let cmd = ucmd.arg("ioerrdir").stderr_to_stdout().fails();
    if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        // wasi-libc may report a different error string than the host libc
        cmd.stdout_contains("wc: ioerrdir:");
    } else {
        let expected = format!(
            "{:>7} {:>7} {:>7} ioerrdir\nwc: ioerrdir: Is a directory\n",
            0, 0, 0
        );
        cmd.stdout_only(expected);
    }
}

/// Test that getting counts from nonexistent file is an error.
#[test]
fn test_read_from_nonexistent_file() {
    new_ucmd!()
        .args(&["bogusfile"])
        .fails()
        .stderr_only("wc: bogusfile: No such file or directory\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_files_from_pseudo_filesystem() {
    use pretty_assertions::assert_ne;
    let result = new_ucmd!().arg("-c").arg("/proc/cpuinfo").succeeds();
    assert_ne!(result.stdout_str(), "0 /proc/cpuinfo\n");

    // the following block fails on Android with a "Permission denied" error
    // also skip in case the kernel was not built with profiling support, e.g. WSL
    #[cfg(target_os = "linux")]
    {
        let (at, mut ucmd) = at_and_ucmd!();
        if at.file_exists("/sys/kernel/profiling") {
            let result = ucmd.arg("-c").arg("/sys/kernel/profiling").succeeds();
            let actual = at.read("/sys/kernel/profiling").len();
            assert_eq!(
                result.stdout_str(),
                format!("{actual} /sys/kernel/profiling\n")
            );
        }
    }
}

#[test]
fn test_files0_disabled_files_argument() {
    const MSG: &str =
        "extra operand 'lorem_ipsum.txt'\nfile operands cannot be combined with --files0-from";
    new_ucmd!()
        .args(&["--files0-from=files0_list.txt"])
        .arg("lorem_ipsum.txt")
        .fails()
        .stderr_contains(MSG)
        .no_stdout();
}

#[test]
fn test_files0_from() {
    // file
    new_ucmd!()
        .args(&["--files0-from=files0_list.txt"])
        .succeeds()
        .stdout_is(concat!(
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  204 1115 moby_dick.txt\n",
            "   5   57  302 alice_in_wonderland.txt\n",
            "  36  370 2189 total\n",
        ));

    // stream
    new_ucmd!()
        .args(&["--files0-from=-"])
        .pipe_in_fixture("files0_list.txt")
        .succeeds()
        .stdout_is(concat!(
            "13 109 772 lorem_ipsum.txt\n",
            "18 204 1115 moby_dick.txt\n",
            "5 57 302 alice_in_wonderland.txt\n",
            "36 370 2189 total\n",
        ));
}

#[test]
fn test_files0_from_with_stdin_in_file() {
    new_ucmd!()
        .args(&["--files0-from=files0_list_with_stdin.txt"])
        .pipe_in_fixture("alice_in_wonderland.txt")
        .succeeds()
        .stdout_is(concat!(
            "     13     109     772 lorem_ipsum.txt\n",
            "     18     204    1115 moby_dick.txt\n",
            "      5      57     302 -\n", // alice_in_wonderland.txt
            "     36     370    2189 total\n",
        ));
}

// Recent Android versions open /dev/null on a closed stdin before the program starts.
#[cfg(all(unix, not(target_os = "android")))]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::bytes("-c")]
#[case::words("-w")]
fn test_files0_from_with_closed_stdin(#[case] count_option: &str) {
    let (at, scene) = uutests::at_and_ts!();
    at.write("list", "-\0");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" wc "$1" --files0-from=list <&-"#])
        .arg(&scene.bin_path)
        .arg(count_option)
        .fails_with_code(1)
        .stdout_is("0 -\n")
        .stderr_is("wc: -: Bad file descriptor\n");
}

#[test]
fn test_files0_from_with_stdin_try_read_from_stdin() {
    const MSG: &str = "when reading file names from standard input, no file name of '-' allowed";
    new_ucmd!()
        .args(&["--files0-from=-"])
        .pipe_in("-")
        .fails()
        .stderr_contains(MSG)
        .no_stdout();
}

#[test]
fn test_total_auto() {
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "--total=auto"])
        .succeeds()
        .stdout_is(" 13 109 772 lorem_ipsum.txt\n");
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "--tot=au"])
        .succeeds()
        .stdout_is(" 13 109 772 lorem_ipsum.txt\n");

    new_ucmd!()
        .args(&["lorem_ipsum.txt", "moby_dick.txt", "--total=auto"])
        .succeeds()
        .stdout_is(concat!(
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  204 1115 moby_dick.txt\n",
            "  31  313 1887 total\n",
        ));
}

#[test]
fn test_total_always() {
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "--total=always"])
        .succeeds()
        .stdout_is(concat!(
            " 13 109 772 lorem_ipsum.txt\n",
            " 13 109 772 total\n",
        ));
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "--total=al"])
        .succeeds()
        .stdout_is(concat!(
            " 13 109 772 lorem_ipsum.txt\n",
            " 13 109 772 total\n",
        ));

    new_ucmd!()
        .args(&["lorem_ipsum.txt", "moby_dick.txt", "--total=always"])
        .succeeds()
        .stdout_is(concat!(
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  204 1115 moby_dick.txt\n",
            "  31  313 1887 total\n",
        ));
}

#[test]
fn test_total_never() {
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "--total=never"])
        .succeeds()
        .stdout_is(" 13 109 772 lorem_ipsum.txt\n");

    new_ucmd!()
        .args(&["lorem_ipsum.txt", "moby_dick.txt", "--total=never"])
        .succeeds()
        .stdout_is(concat!(
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  204 1115 moby_dick.txt\n",
        ));
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "moby_dick.txt", "--total=n"])
        .succeeds()
        .stdout_is(concat!(
            "  13  109  772 lorem_ipsum.txt\n",
            "  18  204 1115 moby_dick.txt\n",
        ));
}

#[test]
fn test_total_only() {
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "--total=only"])
        .succeeds()
        .stdout_is("13 109 772\n");

    new_ucmd!()
        .args(&["lorem_ipsum.txt", "moby_dick.txt", "--total=only"])
        .succeeds()
        .stdout_is("31 313 1887\n");
    new_ucmd!()
        .args(&["lorem_ipsum.txt", "moby_dick.txt", "--t=o"])
        .succeeds()
        .stdout_is("31 313 1887\n");
}

#[test]
fn test_zero_length_files() {
    // A trailing zero is ignored, but otherwise empty file names are an error...
    const LIST: &str = "\0moby_dick.txt\0\0alice_in_wonderland.txt\0\0lorem_ipsum.txt\0";

    // Try with and without the last \0
    for l in [LIST.len(), LIST.len() - 1] {
        new_ucmd!()
            .args(&["--files0-from=-"])
            .pipe_in(&LIST[..l])
            .fails()
            .stdout_is(concat!(
                "18 204 1115 moby_dick.txt\n",
                "5 57 302 alice_in_wonderland.txt\n",
                "13 109 772 lorem_ipsum.txt\n",
                "36 370 2189 total\n",
            ))
            .stderr_is(concat!(
                "wc: -:1: invalid zero-length file name\n",
                "wc: -:3: invalid zero-length file name\n",
                "wc: -:5: invalid zero-length file name\n",
            ));
    }

    // But, just as important, a zero-length file name may still be at the end...
    new_ucmd!()
        .args(&["--files0-from=-"])
        .pipe_in(
            LIST.as_bytes()
                .iter()
                .chain(b"\0")
                .copied()
                .collect::<Vec<_>>(),
        )
        .fails()
        .stdout_is(concat!(
            "18 204 1115 moby_dick.txt\n",
            "5 57 302 alice_in_wonderland.txt\n",
            "13 109 772 lorem_ipsum.txt\n",
            "36 370 2189 total\n",
        ))
        .stderr_is(concat!(
            "wc: -:1: invalid zero-length file name\n",
            "wc: -:3: invalid zero-length file name\n",
            "wc: -:5: invalid zero-length file name\n",
            "wc: -:7: invalid zero-length file name\n",
        ));
}

#[test]
fn test_files0_errors_quoting() {
    // Column padding differs on WASI (different terminal width detection)
    let stdout = if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        "      0       0       0 total\n"
    } else {
        "0 0 0 total\n"
    };
    new_ucmd!()
        .args(&["--files0-from=files0 with nonexistent.txt"])
        .fails()
        .stderr_is(concat!(
            "wc: this_file_does_not_exist.txt: No such file or directory\n",
            "wc: 'files0 with nonexistent.txt':2: invalid zero-length file name\n",
            "wc: 'this file does not exist.txt': No such file or directory\n",
            "wc: \"this files doesn't exist either.txt\": No such file or directory\n",
        ))
        .stdout_is(stdout);
}

#[test]
fn test_files0_progressive_stream() {
    use std::process::Stdio;
    // You should be able to run wc and have a back-and-forth exchange with wc...
    let mut child = new_ucmd!()
        .args(&["--files0-from=-"])
        .set_stdin(Stdio::piped())
        .set_stdout(Stdio::piped())
        .set_stderr(Stdio::piped())
        .run_no_wait();

    macro_rules! chk {
        ($fn:ident, $exp:literal) => {
            assert_eq!(child.$fn($exp.len()), $exp.as_bytes());
        };
    }

    // File in, count out...
    child.write_in("moby_dick.txt\0");
    chk!(stdout_exact_bytes, "18 204 1115 moby_dick.txt\n");
    child.write_in("lorem_ipsum.txt\0");
    chk!(stdout_exact_bytes, "13 109 772 lorem_ipsum.txt\n");

    // Introduce an error!
    child.write_in("\0");
    chk!(
        stderr_exact_bytes,
        "wc: -:3: invalid zero-length file name\n"
    );

    // wc is quick to forgive, let's move on...
    child.write_in("alice_in_wonderland.txt\0");
    chk!(stdout_exact_bytes, "5 57 302 alice_in_wonderland.txt\n");

    // Fin.
    child
        .wait()
        .expect("wc should finish")
        .failure()
        .stdout_only("36 370 2189 total\n");
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_files0_stops_after_stdout_write_error() {
    use std::fs::OpenOptions;

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    let stderr = new_ucmd!()
        .args(&["--files0-from=-", "--total=never"])
        .set_stdout(dev_full)
        .pipe_in(b"/dev/null\0/dev/null\0/dev/null\0")
        .fails()
        .stderr_str()
        .to_string();

    assert_eq!(
        stderr
            .matches("failed to print result for /dev/null")
            .count(),
        1,
        "wc should stop after the first stdout write error: {stderr:?}"
    );
}

#[test]
fn files0_from_dir() {
    #[cfg(not(windows))]
    macro_rules! dir_err {
        ($p:literal) => {
            concat!("wc: ", $p, ": read error: Is a directory\n")
        };
    }
    #[cfg(windows)]
    macro_rules! dir_err {
        ($p:literal) => {
            concat!("wc: cannot open ", $p, " for reading: Permission denied\n")
        };
    }
    #[cfg(windows)]
    const DOT_ERR: &str = dir_err!("'.'");
    #[cfg(not(windows))]
    const DOT_ERR: &str = dir_err!(".");

    // On Unix, `read(open("."))` fails. On Windows, `open(".")` fails. Thus, the errors happen in
    // different contexts. On WASI, the error string may differ (e.g., "Bad file descriptor").
    let wasm = std::env::var("UUTESTS_WASM_RUNNER").is_ok();

    let cmd = new_ucmd!().args(&["--files0-from=dir with spaces"]).fails();
    if wasm {
        cmd.stderr_contains("wc: 'dir with spaces': read error:");
    } else {
        cmd.stderr_only(dir_err!("'dir with spaces'"));
    }

    // Those contexts have different rules about quoting in errors...
    let cmd = new_ucmd!().args(&["--files0-from=."]).fails();
    if wasm {
        cmd.stderr_contains("wc: .: read error:");
    } else {
        cmd.stderr_only(DOT_ERR);
    }

    // That also means you cannot `< . wc --files0-from=-` on Windows.
    #[cfg(not(windows))]
    new_ucmd!()
        .args(&["--files0-from=-"])
        .set_stdin(std::fs::File::open(".").unwrap())
        .fails()
        .stderr_only(dir_err!("-"));
}

#[test]
fn test_args_override() {
    new_ucmd!()
        .args(&["-ll", "-l", "alice_in_wonderland.txt"])
        .succeeds()
        .stdout_is("5 alice_in_wonderland.txt\n");

    new_ucmd!()
        .args(&["--total=always", "--total=never", "alice_in_wonderland.txt"])
        .succeeds()
        .stdout_is("  5  57 302 alice_in_wonderland.txt\n");
}

#[test]
fn wc_w_words_with_emoji_separator() {
    new_ucmd!()
        .args(&["-w"])
        .pipe_in("foo 💐 bar\n")
        .succeeds()
        .stdout_contains("3");
}

#[test]
fn test_invalid_byte_sequence_word_count() {
    // wc should count invalid byte sequences as words
    // Input: "a \xff b\n" should produce: 1 line, 3 words, 6 bytes
    new_ucmd!()
        .pipe_in([b'a', b' ', 0xff, b' ', b'b', b'\n'])
        .succeeds()
        .stdout_is("      1       3       6\n");
}

#[rstest]
#[case::default(&[])]
#[case::bytes(&["-c"])]
#[case::words(&["-w"])]
#[case::lines_and_words(&["-lw"])]
#[case::lines_and_chars(&["-lm"])]
#[case::lines_and_max_length(&["-lL"])]
fn test_debug_silent_outside_line_counting(#[case] flags: &[&str]) {
    new_ucmd!()
        .arg("--debug")
        .args(flags)
        .env("LC_ALL", "C.UTF-8")
        .pipe_in("é\n")
        .succeeds()
        .no_stderr();
}

#[cfg(all(target_arch = "x86_64", not(wasi_runner)))]
#[rstest]
#[case::lines("-l", "1\n")]
#[case::lines_and_bytes("-lc", "      1       3\n")]
#[case::lines_and_single_byte_chars("-lm", "      1       3\n")]
fn test_debug_reports_sse2_on_x86_64(#[case] flags: &str, #[case] expected: &str) {
    // SSE2 is part of the x86_64 baseline
    new_ucmd!()
        .args(&[flags, "--debug"])
        .env("LC_ALL", "C")
        .env("GLIBC_TUNABLES", "")
        .pipe_in("é\n")
        .succeeds()
        .stdout_is(expected)
        .stderr_contains("using hardware support")
        .stderr_contains("SSE2");
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_simd_respects_glibc_tunables() {
    use std::fmt::Write as _;

    // Ensure debug output reflects that SIMD paths are disabled via GLIBC_TUNABLES
    let debug_output = new_ucmd!()
        .args(&["-l", "--debug", "/dev/null"])
        .env("GLIBC_TUNABLES", "glibc.cpu.hwcaps=-AVX2,-AVX512F")
        .succeeds()
        .stderr_str()
        .to_string();
    assert!(
        !debug_output.contains("using hardware support"),
        "SIMD should be reported as disabled when GLIBC_TUNABLES blocks AVX features: {debug_output}"
    );
    assert!(
        debug_output.contains("hardware support disabled"),
        "Debug output should acknowledge GLIBC_TUNABLES restrictions: {debug_output}"
    );

    // WC results should be identical with and without GLIBC_TUNABLES overrides
    let sample_sizes = [0usize, 1, 7, 128, 513, 999];
    for &lines in &sample_sizes {
        let content: String = (0..lines).fold(String::new(), |mut acc, i| {
            // Build the input buffer efficiently without allocating per line.
            let _ = writeln!(acc, "{i}");
            acc
        });

        let base = new_ucmd!()
            .arg("-l")
            .pipe_in(content.clone())
            .succeeds()
            .stdout_str()
            .trim()
            .to_string();

        let no_avx512 = new_ucmd!()
            .arg("-l")
            .env("GLIBC_TUNABLES", "glibc.cpu.hwcaps=-AVX512F")
            .pipe_in(content.clone())
            .succeeds()
            .stdout_str()
            .trim()
            .to_string();

        let no_avx2_avx512 = new_ucmd!()
            .arg("-l")
            .env("GLIBC_TUNABLES", "glibc.cpu.hwcaps=-AVX2,-AVX512F")
            .pipe_in(content)
            .succeeds()
            .stdout_str()
            .trim()
            .to_string();

        assert_eq!(
            base, no_avx512,
            "Line counts should not change when AVX512 is disabled (lines={lines})"
        );
        assert_eq!(
            base, no_avx2_avx512,
            "Line counts should not change when AVX2/AVX512 are disabled (lines={lines})"
        );
    }
}

#[test]
fn test_posixly_correct_whitespace() {
    let input = "word\u{00A0}word"; // Non-breaking space

    // Default: Unicode whitespace is respected
    new_ucmd!()
        .arg("-w")
        .pipe_in(input)
        .succeeds()
        .stdout_is("2\n");

    // POSIXLY_CORRECT: Only ASCII whitespace
    new_ucmd!()
        .arg("-w")
        .env("POSIXLY_CORRECT", "1")
        .pipe_in(input)
        .succeeds()
        .stdout_is("1\n");
}

#[test]
fn test_word_joiner_separator() {
    let input = "a\u{2060}b\n";

    new_ucmd!()
        .arg("-w")
        .env("LC_ALL", "C.UTF-8")
        .pipe_in(input)
        .succeeds()
        .stdout_is("2\n");

    new_ucmd!()
        .arg("-w")
        .env("LC_ALL", "C.UTF-8")
        .env("POSIXLY_CORRECT", "1")
        .pipe_in(input)
        .succeeds()
        .stdout_is("1\n");

    new_ucmd!()
        .arg("-w")
        .env("LC_ALL", "C")
        .pipe_in(input)
        .succeeds()
        .stdout_is("1\n");
}

#[cfg(unix)]
#[rstest::rstest]
#[case::partial(6, 1)]
#[case::at_eof(6, 6)]
#[case::page_aligned(4096, 0)]
#[case::page_aligned_partial(4096, 4095)]
fn test_count_bytes_from_partial_stdin_offset(#[case] size: u64, #[case] offset: u64) {
    use std::io::{Seek, SeekFrom};
    let (at, mut command) = at_and_ucmd!();
    at.write("input", &"x".repeat(usize::try_from(size).unwrap()));
    let mut input = std::fs::File::open(at.plus("input")).unwrap();
    input.seek(SeekFrom::Start(offset)).unwrap();
    let shared = input.try_clone().unwrap();
    command
        .arg("-c")
        .set_stdin(shared)
        .succeeds()
        .stdout_only(format!("{}\n", size - offset));
    assert_eq!(input.stream_position().unwrap(), size);
}

#[cfg(unix)]
#[test]
fn test_count_bytes_from_repeated_redirected_stdin() {
    use std::io::Seek;
    let (at, mut command) = at_and_ucmd!();
    at.write("input", "abcdef");
    let mut input = std::fs::File::open(at.plus("input")).unwrap();
    command
        .args(&["-c", "-", "-"])
        .set_stdin(input.try_clone().unwrap())
        .succeeds()
        .stdout_only("      6 -\n      0 -\n      6 total\n");
    assert_eq!(input.stream_position().unwrap(), 6);
}

#[cfg(feature = "json")]
#[test]
fn test_wc_json_default_counts_and_total() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("pair", "uno dos\ntres\n");
    at.write("odd", "x");
    let result = ucmd
        .args(&["--output-format=json", "pair", "odd"])
        .succeeds();
    let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    assert_eq!(
        value,
        serde_json::json!([
            {"filename": "pair", "lines": 2, "words": 3, "bytes": 13},
            {"filename": "odd", "lines": 0, "words": 1, "bytes": 1},
            {"filename": "total", "lines": 2, "words": 4, "bytes": 14},
        ])
    );
}

#[cfg(feature = "json")]
#[rstest]
#[case::chars(&["-m", "-"], serde_json::json!([{"filename": "-", "characters": 8}]))]
#[case::bytes_and_longest(&["-cL", "-"], serde_json::json!([{"filename": "-", "bytes": 8, "max_line_length": 7}]))]
#[case::implicit_stdin(&[], serde_json::json!([{"lines": 1, "words": 2, "bytes": 8}]))]
#[case::total_only(&["-w", "--total=only", "-", "-"], serde_json::json!([{"words": 2}]))]
fn test_wc_json_selected_counts(#[case] args: &[&str], #[case] expected: serde_json::Value) {
    let result = new_ucmd!()
        .arg("--output-format=json")
        .args(args)
        .pipe_in("ab cdef\n")
        .succeeds();
    let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    assert_eq!(value, expected);
}

#[test]
fn test_chars_gb18030_split_across_reads() {
    // 2-byte GB18030 character split across the 64 KiB read buffer boundary.
    let mut two_byte = vec![b'a'; 65535];
    two_byte.extend_from_slice(b"\xb0\xa1b");
    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(two_byte)
        .succeeds()
        .stdout_only("65537\n");

    // 4-byte GB18030 character split at 3+1, 2+2, and 1+3 across the 64 KiB boundary.
    for prefix_len in [65533usize, 65534, 65535] {
        let mut data = vec![b'a'; prefix_len];
        data.extend_from_slice(b"\x81\x30\x81\x30b\n");
        let expected_chars = prefix_len + 3; // prefix + 4-byte char + 'b' + '\n'
        let expected_bytes = data.len();

        new_ucmd!()
            .arg("-m")
            .env("LC_ALL", "zh_CN.GB18030")
            .pipe_in(data.clone())
            .succeeds()
            .stdout_only(format!("{expected_chars}\n"));

        new_ucmd!()
            .arg("-cml")
            .env("LC_ALL", "zh_CN.GB18030")
            .pipe_in(data.clone())
            .succeeds()
            .stdout_only(format!("      1 {expected_chars:>7} {expected_bytes:>7}\n"));

        new_ucmd!()
            .arg("-mw")
            .env("LC_ALL", "zh_CN.GB18030")
            .pipe_in(data)
            .succeeds()
            .stdout_only(format!("      1 {expected_chars:>7}\n"));
    }
}

#[test]
fn test_chars_non_utf8_multibyte_locales() {
    // Valid 2-byte and 4-byte GB18030 sequences, plus invalid and truncated sequences.
    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"a\xb0\xa1\x81\x30\x81\x30\x90\x30\x81\x30\n")
        .succeeds()
        .stdout_only("5\n");

    // Incomplete or invalid GB18030 lead bytes do not count as characters, while
    // valid following bytes still do.
    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"\x81\x30\x81\x40")
        .succeeds()
        .stdout_only("2\n");

    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"\x81\x30")
        .succeeds()
        .stdout_only("1\n");

    // Ideographic space (U+3000 = 0xA1 0xA1) and 4-byte Unicode spaces
    // (such as U+2003 = 0x81 0x36 0xA3 0x39) separate words in GB18030.
    new_ucmd!()
        .arg("-mw")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"a\xa1\xa1b")
        .succeeds()
        .stdout_only("      2       3\n");

    new_ucmd!()
        .arg("-mw")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"a\x81\x36\xa3\x39b")
        .succeeds()
        .stdout_only("      2       3\n");

    // CJK characters in GB18030 are 2 columns wide; U+2003 is 1 column wide.
    new_ucmd!()
        .arg("-L")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"\xb0\xa1")
        .succeeds()
        .stdout_only("2\n");

    new_ucmd!()
        .arg("-L")
        .env("LC_ALL", "zh_CN.GB18030")
        .pipe_in(b"\xb0\xa1\x81\x36\xa3\x39\x81\x39\xee\x39")
        .succeeds()
        .stdout_only("5\n");

    // EUC-JP: 2-byte, SS2 2-byte, and SS3 3-byte characters.
    new_ucmd!()
        .arg("-mL")
        .env("LC_ALL", "ja_JP.EUC-JP")
        .pipe_in(b"\xa4\xa2\x8e\xa1\x8f\xb0\xa1")
        .succeeds()
        .stdout_only("      3       5\n");

    // EUC-KR: 2-byte character plus trailing incomplete byte.
    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "ko_KR.EUC-KR")
        .pipe_in(b"\xb0\xa1\xb0")
        .succeeds()
        .stdout_only("1\n");

    // Big5: 2-byte characters with low and high trailing bytes.
    new_ucmd!()
        .arg("-m")
        .env("LC_ALL", "zh_TW.BIG5")
        .pipe_in(b"\xa4\x40\xa4\xa1")
        .succeeds()
        .stdout_only("2\n");
}
