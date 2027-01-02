// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore bsdutils toybox

#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
#[cfg(unix)]
use uutests::{util::TestScenario, util_name};

struct TestData<'b> {
    name: &'b str,
    args: &'b [&'b str],
    ins: &'b [&'b str],
    out: &'b str,
}

const EXAMPLE_DATA: &[TestData] = &[
    // Ensure that paste properly handles files lacking a final newline.
    TestData {
        name: "no-nl-1",
        args: &[],
        ins: &["a", "b"],
        out: "a\tb\n",
    },
    TestData {
        name: "no-nl-2",
        args: &[],
        ins: &["a\n", "b"],
        out: "a\tb\n",
    },
    TestData {
        name: "no-nl-3",
        args: &[],
        ins: &["a", "b\n"],
        out: "a\tb\n",
    },
    TestData {
        name: "no-nl-4",
        args: &[],
        ins: &["a\n", "b\n"],
        out: "a\tb\n",
    },
    TestData {
        name: "zno-nl-1",
        args: &["-z"],
        ins: &["a", "b"],
        out: "a\tb\0",
    },
    TestData {
        name: "zno-nl-2",
        args: &["-z"],
        ins: &["a\0", "b"],
        out: "a\tb\0",
    },
    TestData {
        name: "zno-nl-3",
        args: &["-z"],
        ins: &["a", "b\0"],
        out: "a\tb\0",
    },
    TestData {
        name: "zno-nl-4",
        args: &["-z"],
        ins: &["a\0", "b\0"],
        out: "a\tb\0",
    },
    // Same as above, but with a two lines in each input file and the
    // addition of the -d option to make SPACE be the output
    // delimiter.
    TestData {
        name: "no-nla-1",
        args: &["-d", " "],
        ins: &["1\na", "2\nb"],
        out: "1 2\na b\n",
    },
    TestData {
        name: "no-nla-2",
        args: &["-d", " "],
        ins: &["1\na\n", "2\nb"],
        out: "1 2\na b\n",
    },
    TestData {
        name: "no-nla-3",
        args: &["-d", " "],
        ins: &["1\na", "2\nb\n"],
        out: "1 2\na b\n",
    },
    TestData {
        name: "no-nla-4",
        args: &["-d", " "],
        ins: &["1\na\n", "2\nb\n"],
        out: "1 2\na b\n",
    },
    TestData {
        name: "zno-nla1",
        args: &["-zd", " "],
        ins: &["1\0a", "2\0b"],
        out: "1 2\0a b\0",
    },
    TestData {
        name: "zno-nla2",
        args: &["-zd", " "],
        ins: &["1\0a\0", "2\0b"],
        out: "1 2\0a b\0",
    },
    TestData {
        name: "zno-nla3",
        args: &["-zd", " "],
        ins: &["1\0a", "2\0b\0"],
        out: "1 2\0a b\0",
    },
    TestData {
        name: "zno-nla4",
        args: &["-zd", " "],
        ins: &["1\0a\0", "2\0b\0"],
        out: "1 2\0a b\0",
    },
    TestData {
        name: "multibyte-delim",
        args: &["-d", "💣"],
        ins: &["1\na\n", "2\nb\n"],
        out: "1💣2\na💣b\n",
    },
    TestData {
        name: "multibyte-delim-serial",
        args: &["-d", "💣", "-s"],
        ins: &["1\na\n", "2\nb\n"],
        out: "1💣a\n2💣b\n",
    },
    TestData {
        name: "trailing whitespace",
        args: &["-d", "|"],
        ins: &["1 \na \n", "2\t\nb\t\n"],
        out: "1 |2\t\na |b\t\n",
    },
    TestData {
        name: "utf8-2byte-delim",
        args: &["-d", "\u{00A2}"],
        ins: &["1\n2\n", "a\nb\n"],
        out: "1\u{00A2}a\n2\u{00A2}b\n",
    },
    TestData {
        name: "utf8-3byte-delim",
        args: &["-d", "\u{20AC}"],
        ins: &["1\n2\n", "a\nb\n"],
        out: "1\u{20AC}a\n2\u{20AC}b\n",
    },
    TestData {
        name: "utf8-4byte-delim",
        args: &["-d", "\u{1F600}", "-s"],
        ins: &["1\n2\n3\n"],
        out: "1\u{1F600}2\u{1F600}3\n",
    },
    TestData {
        name: "utf8-multi-delim-cycle",
        args: &["-d", "\u{00A2}\u{20AC}"],
        ins: &["a\nb\nc\n", "1\n2\n3\n", "x\ny\nz\n"],
        out: "a\u{00A2}1\u{20AC}x\nb\u{00A2}2\u{20AC}y\nc\u{00A2}3\u{20AC}z\n",
    },
];

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_delimiter_hyphen_leading_as_separate_arg() {
    // A hyphen-leading delimiter value passed as its own argument (not
    // attached with `-d-x`/`=`) must not be mistaken for a new,
    // unrecognized flag.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f1", "a\nb\n");
    at.write("f2", "1\n2\n");
    ucmd.args(&["-d", "-x", "f1", "f2"])
        .succeeds()
        .stdout_is("a-1\nb-2\n");
}

#[test]
fn test_combine_pairs_of_lines() {
    for s in ["-s", "--serial"] {
        for d in ["-d", "--delimiters"] {
            new_ucmd!()
                .args(&[s, d, "\t\n", "html_colors.txt"])
                .succeeds()
                .stdout_is_fixture("html_colors.expected");
        }
    }
}

#[test]
fn test_multi_stdin() {
    for d in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[d, "\t\n", "-", "-"])
            .pipe_in_fixture("html_colors.txt")
            .succeeds()
            .stdout_is_fixture("html_colors.expected");
    }
}

#[test]
// TODO: make this test work on Windows
#[cfg(not(windows))]
fn test_delimiter_list_ending_with_escaped_backslash() {
    for d in ["-d", "--delimiters"] {
        let (at, mut ucmd) = at_and_ucmd!();
        let mut ins = vec![];
        for (i, one_in) in ["a\n", "b\n"].iter().enumerate() {
            let file = format!("in{i}");
            at.write(&file, one_in);
            ins.push(file);
        }
        ucmd.args(&[d, r"\\"])
            .args(&ins)
            .succeeds()
            .stdout_is("a\\b\n");
    }
}

#[test]
fn test_delimiter_list_ending_with_unescaped_backslash() {
    for d in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[d, r"\"])
            .fails()
            .stderr_contains(r"delimiter list ends with an unescaped backslash: \");

        new_ucmd!()
            .args(&[d, r"\\\"])
            .fails()
            .stderr_contains(r"delimiter list ends with an unescaped backslash: \\\");

        new_ucmd!()
            .args(&[d, r"_\"])
            .fails()
            .stderr_contains(r"delimiter list ends with an unescaped backslash: _\");
    }
}

#[test]
fn test_delimiter_list_empty() {
    for option_style in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[option_style, "", "-s"])
            .pipe_in(
                "\
A ALPHA 1 _
B BRAVO 2 _
C CHARLIE 3 _
",
            )
            .succeeds()
            .stdout_only(
                "\
A ALPHA 1 _B BRAVO 2 _C CHARLIE 3 _
",
            );
    }
}

// Was panicking (usize subtraction that would have resulted in a negative number)
// Not observable in release builds, since integer overflow checking is not enabled
#[test]
fn test_delimiter_truncation() {
    for option_style in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[option_style, "!@#", "-s", "-", "-", "-"])
            .pipe_in(
                "\
FIRST
SECOND
THIRD
FOURTH
ABCDEFG
",
            )
            .succeeds()
            .stdout_only(
                "\
FIRST!SECOND@THIRD#FOURTH!ABCDEFG


",
            );
    }
}

// With `-s`, each input file is written as its own output line, so the
// delimiter list must restart from its first element for every file instead
// of carrying the cycle over from the previous one.
#[test]
fn test_serial_delimiter_list_resets_per_file() {
    for option_style in ["-d", "--delimiters"] {
        for serial in ["-s", "--serial"] {
            let (at, mut ucmd) = at_and_ucmd!();
            at.write("f1", "a\nb\n");
            at.write("f2", "c\nd\ne\n");
            at.write("f3", "f\ng\n");

            ucmd.args(&[option_style, ":|", serial, "f1", "f2", "f3"])
                .succeeds()
                .stdout_only("a:b\nc:d|e\nf:g\n");
        }
    }
}

#[test]
#[cfg(unix)]
fn test_non_utf8_input() {
    // 0xC0 is not valid UTF-8
    const INPUT: &[u8] = b"Non-UTF-8 test: \xC0\x00\xC0.\n";

    new_ucmd!()
        .pipe_in(INPUT)
        .succeeds()
        .stdout_only_bytes(INPUT);
}

#[test]
fn test_three_trailing_backslashes_delimiter() {
    const ONE_BACKSLASH_STR: &str = r"\";

    let three_backslashes_string = ONE_BACKSLASH_STR.repeat(3);

    for option_style in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[option_style, &three_backslashes_string])
            .fails()
            .no_stdout()
            .stderr_str_check(|st| {
                st.ends_with(&format!(
                    ": delimiter list ends with an unescaped backslash: {three_backslashes_string}\n"
                ))
            });
    }
}

// "If any other characters follow the <backslash>, the results are unspecified."
// https://pubs.opengroup.org/onlinepubs/9799919799/utilities/paste.html
// However, other implementations remove the backslash
#[test]
fn test_posix_unspecified_delimiter() {
    for option_style in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[option_style, r"\z", "-s"])
            .pipe_in(
                "\
1
2
3
4
",
            )
            .succeeds()
            .stdout_only(
                "\
1z2z3z4
",
            );
    }
}

// "Empty string (not a null character)"
// https://pubs.opengroup.org/onlinepubs/9799919799/utilities/paste.html
#[test]
fn test_backslash_zero_delimiter() {
    for option_style in ["-d", "--delimiters"] {
        new_ucmd!()
            .args(&[option_style, r"\0z\0", "-s"])
            .pipe_in(
                "\
1
2
3
4
5
6
",
            )
            .succeeds()
            .stdout_only(
                "\
12z345z6
",
            );
    }
}

#[test]
fn test_paste_delimiter_escape_sequences() {
    let cases: &[(&str, u8)] = &[(r"\b", 0x08), (r"\f", 0x0C), (r"\r", 0x0D), (r"\v", 0x0B)];
    for &(esc, byte) in cases {
        let expected = [b'a', byte, b'b', byte, b'c', b'\n'];
        new_ucmd!()
            .args(&["-s", "-d", esc])
            .pipe_in("a\nb\nc\n")
            .succeeds()
            .stdout_only_bytes(expected);
    }
}

// As of 2024-10-09, only bsdutils (https://github.com/dcantrell/bsdutils, derived from FreeBSD) and toybox handle
// multibyte delimiter characters in the way a user would likely expect. BusyBox and GNU Core Utilities do not.
#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_multi_byte_delimiter() {
    for option_style in ["-d", "--delimiters"] {
        new_ucmd!()
            // A multibyte delimiter is stepped per character in a UTF-8 locale.
            .env("LC_ALL", "C.UTF-8")
            .args(&[option_style, "!ß@", "-s"])
            .pipe_in(
                "\
1
2
3
4
5
6
",
            )
            .succeeds()
            .stdout_only(
                "\
1!2ß3@4!5ß6
",
            );
    }
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_data() {
    for example in EXAMPLE_DATA {
        let (at, mut ucmd) = at_and_ucmd!();
        let mut ins = vec![];
        for (i, one_in) in example.ins.iter().enumerate() {
            let file = format!("in{i}");
            at.write(&file, one_in);
            ins.push(file);
        }
        println!("{}", example.name);
        // Some examples use multibyte delimiters, which need a UTF-8 locale.
        ucmd.env("LC_ALL", "C.UTF-8")
            .args(example.args)
            .args(&ins)
            .succeeds()
            .stdout_is(example.out);
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_non_utf8_delimiter() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f1", "1\n2\n");
    at.write("f2", "a\nb\n");
    let delim = std::ffi::OsString::from_vec(vec![0xA2, 0xE3]);
    ucmd.env("LC_ALL", "zh_CN.gb18030")
        .arg("-d")
        .arg(&delim)
        .args(&["f1", "f2"])
        .succeeds()
        .stdout_only_bytes(b"1\xA2\xE3a\n2\xA2\xE3b\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_paste_non_utf8_paths() {
    let (at, mut ucmd) = at_and_ucmd!();

    let filename1 = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    let filename2 = std::ffi::OsString::from_vec(vec![0xF0, 0x90]);

    std::fs::write(at.plus(&filename1), b"line1\nline2\n").unwrap();
    std::fs::write(at.plus(&filename2), b"col1\ncol2\n").unwrap();

    ucmd.arg(&filename1)
        .arg(&filename2)
        .succeeds()
        .stdout_is("line1\tcol1\nline2\tcol2\n");
}

#[cfg(target_os = "linux")]
fn make_broken_pipe() -> std::io::PipeWriter {
    let (read, write) = std::io::pipe().expect("Failed to create pipe");
    // Drop the read end so writes fail with EPIPE.
    drop(read);
    // Return the write end of the pipe
    write
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_dev_zero_write_error_dev_full() {
    use std::fs::File;

    let dev_full =
        File::create("/dev/full").expect("Failed to open /dev/full - test must run on Linux");

    new_ucmd!()
        .arg("/dev/zero")
        .set_stdout(dev_full)
        .fails()
        .code_is(1)
        .stderr_contains("No space left on device");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_dev_zero_closed_pipe() {
    new_ucmd!()
        .arg("/dev/zero")
        .set_stdout(make_broken_pipe())
        .run()
        .fails_silently();
}

#[test]
#[cfg(target_os = "linux")]
fn test_serial_with_limited_memory() {
    use rlimit::Resource;
    use std::io::Write;
    use std::process::Stdio;
    use uutests::util::TestScenario;

    let ts = TestScenario::new(uutests::util_name!());
    // Serial mode joins every line of a file into one output line; the input is
    // larger than the child's memory limit, so that line must not be held whole.
    let path = ts.fixtures.plus("many-lines");
    let mut file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    let chunk = b"a\n".repeat(512 * 1024);
    for _ in 0..128 {
        file.write_all(&chunk).unwrap();
    }
    file.flush().unwrap();
    drop(file);
    let mut cmd = ts.ucmd();
    cmd.args(&["-s", "many-lines"]).set_stdout(Stdio::null());
    if std::env::var("UUTESTS_WASM_RUNNER").is_ok() {
        cmd.env(
            "WASMTIME_WASM_MAX_MEMORY_SIZE",
            (64 * 1024 * 1024).to_string(),
        );
    } else {
        let memory_limit = if std::env::var_os("LLVM_PROFILE_FILE").is_some() {
            128 * 1024 * 1024
        } else {
            64 * 1024 * 1024
        };
        cmd.limit(Resource::AS, memory_limit, memory_limit);
    }
    cmd.succeeds().no_stderr();
}

#[test]
fn test_repeated_delimiter_takes_the_last() {
    // GNU lets a later -d override an earlier one rather than erroring.
    new_ucmd!()
        .args(&["-d", ",", "-d", ":", "-s", "-"])
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_is("a:b\n");
}

#[test]
fn test_crlf_input_in_serial_mode() {
    let expected = if cfg!(windows) {
        "1,2,3\n"
    } else {
        "1\r,2\r,3\r\n"
    };

    new_ucmd!()
        .args(&["-s", "-d", ","])
        .pipe_in(b"1\r\n2\r\n3\r\n")
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_crlf_input_in_parallel_mode() {
    let expected = if cfg!(windows) {
        "1\t3\n2\t4\n"
    } else {
        "1\r\t3\r\n2\r\t4\r\n"
    };

    let (at, mut ucmd) = at_and_ucmd!();

    at.write_bytes("a", b"1\r\n2\r\n");
    at.write_bytes("b", b"3\r\n4\r\n");

    ucmd.arg("a").arg("b").succeeds().stdout_is(expected);
}

#[test]
fn test_crlf_kept_when_input_is_zero_terminated() {
    new_ucmd!()
        .args(&["-s", "-z", "-d", ","])
        .pipe_in(b"1\r\n2\r\0")
        .succeeds()
        .stdout_is("1\r\n2\r\0");
}

#[test]
fn test_crlf_input_of_a_single_file_is_copied() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write_bytes("a", b"1\r\n2\r\n");

    ucmd.arg("a").succeeds().stdout_is("1\r\n2\r\n");
}

#[test]
fn test_crlf_kept_when_last_line_ends_with_cr_and_no_newline() {
    let expected = if cfg!(windows) {
        "1,2\r\n"
    } else {
        "1\r,2\r\n"
    };

    new_ucmd!()
        .args(&["-s", "-d", ","])
        .pipe_in(b"1\r\n2\r")
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_crlf_delimiter_not_eaten_by_an_empty_line() {
    let expected = if cfg!(windows) { "1\r\n" } else { "1\r\r\n" };

    new_ucmd!()
        .args(&["-s", "-d", "\\r"])
        .pipe_in(b"1\r\n\n")
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_missing_file_is_named_in_error() {
    new_ucmd!()
        .arg("missing.txt")
        .fails_with_code(1)
        .no_stdout()
        .stderr_only("paste: missing.txt: No such file or directory\n");
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
#[cfg(not(windows))]
fn test_read_error_names_the_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("sub");
    ucmd.arg("sub")
        .fails_with_code(1)
        .stderr_only("paste: sub: Is a directory\n");
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
#[cfg(not(windows))]
fn test_parallel_read_errors_preserve_other_columns() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.mkdir("dir2");
    at.write("left", "one\ntwo\n");
    at.write("right", "three\nfour\nfive\n");

    ucmd.args(&["left", "dir1", "right", "dir2"])
        .fails_with_code(1)
        .stdout_is("one\t\tthree\t\ntwo\t\tfour\t\n\t\tfive\t\n")
        .stderr_is("paste: dir1: Is a directory\npaste: dir2: Is a directory\n");
}

#[cfg(target_os = "linux")]
#[test]
fn test_serial_read_error_emits_empty_record() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("left", "one\ntwo\n");
    at.mkdir("dir");
    at.write("right", "three\nfour\n");
    let error = if cfg!(all(wasi_runner, not(wasip2_runner))) {
        "Bad file descriptor"
    } else {
        "Is a directory"
    };
    ucmd.args(&["-s", "left", "dir", "right"])
        .fails_with_code(1)
        .stdout_is("one\ttwo\n\nthree\tfour\n")
        .stderr_is(format!("paste: dir: {error}\n"));
}

#[cfg(target_os = "linux")]
#[rstest::rstest]
#[case::partial_field("red\0blue", "red:blue")]
#[case::after_terminator("red\0", "red")]
fn test_serial_read_error_preserves_record(#[case] input: &str, #[case] expected: &str) {
    use std::io::Write;
    use uutests::util::pty_path;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("next", "green\0white\0black");
    let (_, controller, mut replica) = pty_path();
    replica.write_all(input.as_bytes()).unwrap();
    // Closing the replica makes the controller return EIO after the buffered data.
    drop(replica);

    let error = if cfg!(wasi_runner) {
        "I/O error".to_owned()
    } else {
        uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO))
    };
    ucmd.args(&["-s", "-z", "-d", ":|", "-", "next"])
        .set_stdin(controller)
        .fails_with_code(1)
        .stdout_is(format!("{expected}\0green:white|black\0"))
        .stderr_is(format!("paste: -: {error}\n"));
}

#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[test]
fn test_partial_field_before_read_error() {
    use std::io::Write;
    use uutests::util::pty_path;

    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO));
    for (inputs, expected) in [
        (&["-"][..], "first\0last\0"),
        (&["-", "-"][..], "first\tlast\0"),
    ] {
        let (_, controller, mut replica) = pty_path();
        replica.write_all(b"first\0last").unwrap();
        // The controller yields the pending bytes, then EIO when the replica closes.
        drop(replica);

        new_ucmd!()
            .arg("-z")
            .args(inputs)
            .set_stdin(controller)
            .fails_with_code(1)
            .stdout_is(expected)
            .stderr_is(format!("paste: -: {error}\n").repeat(inputs.len()));
    }
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_closed_stdin() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("in", "a\n");
    let bad_descriptor = "paste: -: Bad file descriptor\n";
    for (command, stdout, stderr) in [
        ("in - <&-", "", "paste: standard input is closed\n"),
        ("- in <&-", "", "paste: standard input is closed\n"),
        (
            "- missing <&-",
            "",
            "paste: missing: No such file or directory\n",
        ),
        ("- <&-", "", bad_descriptor),
        // Each column reports its own error.
        (
            "- - <&-",
            "",
            "paste: -: Bad file descriptor\npaste: -: Bad file descriptor\n",
        ),
        ("-s in - <&-", "a\n\n", bad_descriptor),
        // A write-only stdin cannot be read either.
        ("- 0>out", "", bad_descriptor),
    ] {
        scene
            .cmd_shell(format!("\"$BIN\" paste {command}"))
            .env("BIN", &scene.bin_path)
            .fails_with_code(1)
            .stdout_is(stdout)
            .stderr_is(stderr);
    }
    // It does not matter when stdin is not read.
    scene
        .cmd_shell("\"$BIN\" paste in <&-")
        .env("BIN", &scene.bin_path)
        .succeeds()
        .stdout_only("a\n");
}
