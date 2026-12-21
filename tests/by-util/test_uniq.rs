// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nabcd badoption schar nosuchfile

use rstest::rstest;
use uutests::at_and_ucmd;
use uutests::new_ucmd;

static INPUT: &str = "sorted.txt";
static OUTPUT: &str = "sorted-output.txt";
static SKIP_CHARS: &str = "skip-chars.txt";
static SKIP_FIELDS: &str = "skip-fields.txt";
static SORTED_ZERO_TERMINATED: &str = "sorted-zero-terminated.txt";

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_help_and_version_on_stdout() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .no_stderr()
        .stdout_contains("Usage");
    new_ucmd!()
        .arg("--version")
        .succeeds()
        .no_stderr()
        .stdout_contains("uniq");
}

#[test]
fn test_stdin_default() {
    new_ucmd!()
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-simple.expected");
}

#[test]
fn test_single_default() {
    new_ucmd!()
        .arg(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-simple.expected");
}

#[test]
fn test_single_default_output() {
    let (at, mut ucmd) = at_and_ucmd!();
    let expected = at.read("sorted-simple.expected");
    ucmd.args(&[INPUT, OUTPUT]).succeeds();
    let found = at.read(OUTPUT);
    assert_eq!(found, expected);
}

#[test]
fn test_stdin_counts() {
    new_ucmd!()
        .args(&["-c"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-counts.expected");
}

#[test]
fn test_stdin_skip_1_char() {
    new_ucmd!()
        .args(&["-s1"])
        .pipe_in_fixture(SKIP_CHARS)
        .succeeds()
        .stdout_is_fixture("skip-1-char.expected");
}

#[test]
fn test_stdin_skip_5_chars() {
    new_ucmd!()
        .args(&["-s5"])
        .pipe_in_fixture(SKIP_CHARS)
        .succeeds()
        .stdout_is_fixture("skip-5-chars.expected");
}

#[test]
fn test_stdin_skip_and_check_2_chars() {
    new_ucmd!()
        .args(&["-s3", "-w2"])
        .pipe_in_fixture(SKIP_CHARS)
        .succeeds()
        .stdout_is_fixture("skip-3-check-2-chars.expected");
}

#[test]
fn test_stdin_skip_2_fields() {
    new_ucmd!()
        .args(&["-f2"])
        .pipe_in_fixture(SKIP_FIELDS)
        .succeeds()
        .stdout_is_fixture("skip-2-fields.expected");
}

#[test]
fn test_stdin_skip_2_fields_obsolete() {
    new_ucmd!()
        .args(&["-2"])
        .pipe_in_fixture(SKIP_FIELDS)
        .succeeds()
        .stdout_is_fixture("skip-2-fields.expected");
}

#[test]
fn test_stdin_skip_21_fields() {
    new_ucmd!()
        .args(&["-f21"])
        .pipe_in_fixture(SKIP_FIELDS)
        .succeeds()
        .stdout_is_fixture("skip-21-fields.expected");
}

#[rstest]
#[case::joined(&["-21"])]
#[case::split(&["-2", "-1"])]
#[case::split_after_skip_fields(&["-f5", "-2", "-1"])]
fn test_stdin_skip_21_fields_obsolete(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .pipe_in_fixture(SKIP_FIELDS)
        .succeeds()
        .stdout_is_fixture("skip-21-fields.expected");
}

#[test]
fn test_stdin_skip_invalid_fields_obsolete() {
    new_ucmd!()
        .args(&["-5q"])
        .fails()
        .stderr_contains("error: unexpected argument '-q' found\n");
}

#[rstest]
#[case::skip_fields("-cf2", "      3 a x 1\n      1 d z 2\n")]
#[case::skip_chars("-us4", "d z 2\n")]
#[case::check_chars("-cw1", "      2 a x 1\n      1 c y 1\n      1 d z 2\n")]
fn test_clustered_option_value_is_not_obsolete(#[case] arg: &str, #[case] expected: &str) {
    new_ucmd!()
        .arg(arg)
        .pipe_in("a x 1\na y 1\nc y 1\nd z 2\n")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_stdin_all_repeated() {
    new_ucmd!()
        .args(&["--all-repeated"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated.expected");
    new_ucmd!()
        .args(&["--all-repeated=none"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated.expected");
    new_ucmd!()
        .args(&["--all-repeated=non"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated.expected");
    new_ucmd!()
        .args(&["--all-repeated=n"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated.expected");
}

#[test]
fn test_repeated_all_repeated_uses_final_delimiter() {
    const DUPLICATE_RUNS: &str = "copper\ncopper\nsilver\ngold\ngold\nplatinum\n";

    new_ucmd!()
        .args(&["--all-repeated=prepend", "-D"])
        .pipe_in(DUPLICATE_RUNS)
        .succeeds()
        .stdout_is("copper\ncopper\ngold\ngold\n");

    new_ucmd!()
        .args(&["-D", "--all-repeated=separate"])
        .pipe_in(DUPLICATE_RUNS)
        .succeeds()
        .stdout_is("copper\ncopper\n\ngold\ngold\n");
}

#[rstest]
#[case::abbreviated("-D=n")]
#[case::full("-D=prepend")]
#[case::clustered("-uD=separate")]
fn test_short_all_repeated_takes_no_method(#[case] arg: &str) {
    new_ucmd!()
        .arg(arg)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("unexpected argument '-=' found");
}

#[test]
fn test_all_repeated_followed_by_filename() {
    let filename = "test.txt";
    let (at, mut ucmd) = at_and_ucmd!();

    at.write(filename, "a\na\n");

    ucmd.args(&["--all-repeated", filename])
        .succeeds()
        .stdout_is("a\na\n");
}

#[rstest]
#[case::all_repeated_skip_fields(&["--all-repeated", "-1"], "x a\ny a\nz b\nw b\n")]
#[case::all_repeated_skip_chars(&["--all-repeated", "+1"], "x a\ny a\nz b\nw b\n")]
#[case::group_skip_fields(&["--group", "-1"], "x a\ny a\n\nz b\nw b\n\nv c\n")]
fn test_obsolete_skip_after_optional_method(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in("x a\ny a\nz b\nw b\nv c\n")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_stdin_all_repeated_separate() {
    new_ucmd!()
        .args(&["--all-repeated=separate"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated-separate.expected");
    new_ucmd!()
        .args(&["--all-repeated=separat"]) // spell-checker:disable-line
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated-separate.expected");
    new_ucmd!()
        .args(&["--all-repeated=s"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated-separate.expected");
}

#[test]
fn test_stdin_all_repeated_prepend() {
    new_ucmd!()
        .args(&["--all-repeated=prepend"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated-prepend.expected");
    new_ucmd!()
        .args(&["--all-repeated=prepen"]) // spell-checker:disable-line
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated-prepend.expected");
    new_ucmd!()
        .args(&["--all-repeated=p"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-all-repeated-prepend.expected");
}

#[test]
fn test_stdin_unique_only() {
    new_ucmd!()
        .args(&["-u"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-unique-only.expected");
}

#[test]
fn test_stdin_repeated_only() {
    new_ucmd!()
        .args(&["-d"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-repeated-only.expected");
}

#[test]
fn test_stdin_ignore_case() {
    new_ucmd!()
        .args(&["-i"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("sorted-ignore-case.expected");
}

#[test]
fn test_stdin_zero_terminated() {
    new_ucmd!()
        .args(&["-z"])
        .pipe_in_fixture(SORTED_ZERO_TERMINATED)
        .succeeds()
        .stdout_is_fixture("sorted-zero-terminated.expected");
}

#[test]
fn test_gnu_locale_fr_schar() {
    new_ucmd!()
        .args(&["-f1", "locale-fr-schar.txt"])
        .env("LC_ALL", "C")
        .succeeds()
        .stdout_is_fixture_bytes("locale-fr-schar.txt");
}

#[test]
fn test_group() {
    new_ucmd!()
        .args(&["--group"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group.expected");
}

#[test]
fn test_group_followed_by_filename() {
    let filename = "test.txt";
    let (at, mut ucmd) = at_and_ucmd!();

    at.write(filename, "a\na\n");

    ucmd.args(&["--group", filename])
        .succeeds()
        .stdout_is("a\na\n");
}

#[test]
fn test_group_prepend() {
    new_ucmd!()
        .args(&["--group=prepend"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-prepend.expected");
    new_ucmd!()
        .args(&["--group=p"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-prepend.expected");
}

#[test]
fn test_group_append() {
    new_ucmd!()
        .args(&["--group=append"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-append.expected");
    new_ucmd!()
        .args(&["--group=a"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-append.expected");
}

#[test]
fn test_group_both() {
    new_ucmd!()
        .args(&["--group=both"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-both.expected");
    new_ucmd!()
        .args(&["--group=bot"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-both.expected");
    new_ucmd!()
        .args(&["--group=b"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group-both.expected");
}

#[test]
fn test_group_separate() {
    new_ucmd!()
        .args(&["--group=separate"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group.expected");
    new_ucmd!()
        .args(&["--group=s"])
        .pipe_in_fixture(INPUT)
        .succeeds()
        .stdout_is_fixture("group.expected");
}

#[test]
fn test_case2() {
    new_ucmd!().pipe_in("a\na\n").succeeds().stdout_is("a\n");
}

struct TestCase {
    name: &'static str,
    args: &'static [&'static str],
    input: &'static str,
    stdout: Option<&'static str>,
    stderr: Option<&'static str>,
    exit: Option<i32>,
}

#[test]
#[allow(clippy::too_many_lines)]
fn uniq_basic_dedup_cases() {
    let cases = [
        TestCase {
            name: "tc_01",
            args: &[],
            input: "",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "tc_02",
            args: &[],
            input: "x\nx\n",
            stdout: Some("x\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "tc_03",
            args: &[],
            input: "x\nx",
            stdout: Some("x\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "tc_04",
            args: &[],
            input: "p\nq",
            stdout: Some("p\nq\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "tc_05",
            args: &[],
            input: "x\nx\ny",
            stdout: Some("x\ny\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "tc_06",
            args: &[],
            input: "q\np\np\n",
            stdout: Some("q\np\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "tc_07",
            args: &[],
            input: "r\ns\nt\n",
            stdout: Some("r\ns\nt\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "2z",
            args: &["-z"],
            input: "x\nx\n",
            stdout: Some("x\nx\n\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "3z",
            args: &["-z"],
            input: "a\na",
            stdout: Some("a\na\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "4z",
            args: &["-z"],
            input: "a\nb",
            stdout: Some("a\nb\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "5z",
            args: &["-z"],
            input: "a\na\nb",
            stdout: Some("a\na\nb\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "10z",
            args: &["-z", "-f1"],
            input: "a\nb\n\0c\nb\n\0",
            stdout: Some("a\nb\n\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "20z",
            args: &["-dz"],
            input: "a\na\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "8",
            args: &[],
            input: "ö\nv\n",
            stdout: Some("ö\nv\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "9",
            args: &["-u"],
            input: "a\na\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "10",
            args: &["-u"],
            input: "a\nb\n",
            stdout: Some("a\nb\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "11",
            args: &["-u"],
            input: "a\nb\na\n",
            stdout: Some("a\nb\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "12",
            args: &["-u"],
            input: "a\na\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "13",
            args: &["-u"],
            input: "a\na\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "20",
            args: &["-d"],
            input: "a\na\n",
            stdout: Some("a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "21",
            args: &["-d"],
            input: "a\nb\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "22",
            args: &["-d"],
            input: "a\nb\na\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "23",
            args: &["-d"],
            input: "a\na\nb\n",
            stdout: Some("a\n"),
            stderr: None,
            exit: None,
        },
        // Obsolete syntax for "-f 1"
        TestCase {
            name: "obs30",
            args: &["-1"],
            input: "a a\nb a\n",
            stdout: Some("a a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "31",
            args: &["-f", "1"],
            input: "a a\nb a\n",
            stdout: Some("a a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "32",
            args: &["-f", "1"],
            input: "a a\nb b\n",
            stdout: Some("a a\nb b\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "33",
            args: &["-f", "1"],
            input: "a a a\nb a c\n",
            stdout: Some("a a a\nb a c\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "34",
            args: &["-f", "1"],
            input: "b a\na a\n",
            stdout: Some("b a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "35",
            args: &["-f", "2"],
            input: "a a c\nb a c\n",
            stdout: Some("a a c\n"),
            stderr: None,
            exit: None,
        },
        // Obsolete syntax for "-s 1"
        TestCase {
            name: "obs-plus40",
            args: &["+1"],
            input: "aaa\naaa\n",
            stdout: Some("aaa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "obs-plus41",
            args: &["+1"],
            input: "baa\naaa\n",
            stdout: Some("baa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "42",
            args: &["-s", "1"],
            input: "aaa\naaa\n",
            stdout: Some("aaa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "43",
            args: &["-s", "2"],
            input: "baa\naaa\n",
            stdout: Some("baa\n"),
            stderr: None,
            exit: None,
        },
        // Obsolete syntax for "-s 1"
        TestCase {
            name: "obs-plus44",
            args: &["+1", "--"],
            input: "aaa\naaa\n",
            stdout: Some("aaa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "obs-plus45",
            args: &["+1", "--"],
            input: "baa\naaa\n",
            stdout: Some("baa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "50",
            args: &["-f", "1", "-s", "1"],
            input: "a aaa\nb ab\n",
            stdout: Some("a aaa\nb ab\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "51",
            args: &["-f", "1", "-s", "1"],
            input: "a aaa\nb aaa\n",
            stdout: Some("a aaa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "52",
            args: &["-s", "1", "-f", "1"],
            input: "a aaa\nb ab\n",
            stdout: Some("a aaa\nb ab\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "53",
            args: &["-s", "1", "-f", "1"],
            input: "a aaa\nb aaa\n",
            stdout: Some("a aaa\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "54",
            args: &["-s", "4"],
            input: "abc\nabcd\n",
            stdout: Some("abc\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "55",
            args: &["-s", "0"],
            input: "abc\nabcd\n",
            stdout: Some("abc\nabcd\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "56",
            args: &["-s", "0"],
            input: "abc\n",
            stdout: Some("abc\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "57",
            args: &["-w", "0"],
            input: "abc\nabcd\n",
            stdout: Some("abc\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "60",
            args: &["-w", "1"],
            input: "a a\nb a\n",
            stdout: Some("a a\nb a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "61",
            args: &["-w", "3"],
            input: "a a\nb a\n",
            stdout: Some("a a\nb a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "62",
            args: &["-w", "1", "-f", "1"],
            input: "a a a\nb a c\n",
            stdout: Some("a a a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "63",
            args: &["-f", "1", "-w", "1"],
            input: "a a a\nb a c\n",
            stdout: Some("a a a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "64",
            args: &["-f", "1", "-w", "4"],
            input: "a a a\nb a c\n",
            stdout: Some("a a a\nb a c\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "65",
            args: &["-f", "1", "-w", "3"],
            input: "a a a\nb a c\n",
            stdout: Some("a a a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "90",
            args: &[],
            input: "a\0a\na\n",
            stdout: Some("a\0a\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "91",
            args: &[],
            input: "a\ta\na a\n",
            stdout: Some("a\ta\na a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "92",
            args: &["-f", "1"],
            input: "a\ta\na a\n",
            stdout: Some("a\ta\na a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "93",
            args: &["-f", "2"],
            input: "a\ta a\na a a\n",
            stdout: Some("a\ta a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "94",
            args: &["-f", "1"],
            input: "a\ta\na\ta\n",
            stdout: Some("a\ta\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "101",
            args: &["-c"],
            input: "a\nb\n",
            stdout: Some("      1 a\n      1 b\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "102",
            args: &["-c"],
            input: "a\na\n",
            stdout: Some("      2 a\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "110",
            args: &["-D"],
            input: "a\na\n",
            stdout: Some("a\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "111",
            args: &["-D", "-w1"],
            input: "a a\na b\n",
            stdout: Some("a a\na b\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "112",
            args: &["-D", "-c"],
            input: "", // Note: Different from GNU test, but should not matter
            stdout: Some(""),
            stderr: Some(concat!(
                "uniq: printing all duplicated lines and repeat counts is meaningless\n",
                "Try 'uniq --help' for more information.\n"
            )),
            exit: Some(1),
        },
        TestCase {
            name: "113",
            args: &["--all-repeated=separate"],
            input: "a\na\n",
            stdout: Some("a\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "114",
            args: &["--all-repeated=separate"],
            input: "a\na\nb\nc\nc\n",
            stdout: Some("a\na\n\nc\nc\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "115",
            args: &["--all-repeated=separate"],
            input: "a\na\nb\nb\nc\n",
            stdout: Some("a\na\n\nb\nb\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "116",
            args: &["--all-repeated=prepend"],
            input: "a\na\n",
            stdout: Some("\na\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "117",
            args: &["--all-repeated=prepend"],
            input: "a\na\nb\nc\nc\n",
            stdout: Some("\na\na\n\nc\nc\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "118",
            args: &["--all-repeated=prepend"],
            input: "a\nb\n",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "119",
            args: &["--all-repeated=badoption"],
            input: "", // Note: Different from GNU test, but should not matter
            stdout: Some(""),
            stderr: Some(concat!(
                "error: invalid value 'badoption' for '--all-repeated[=<delimit-method>]'\n",
                "\n",
                "  [possible values: none, prepend, separate]\n",
                "\n",
                "For more information, try '--help'.\n"
            )),
            exit: Some(1),
        },
        // \x08 is the backspace char
        TestCase {
            name: "120",
            args: &["-d", "-u"],
            input: "a\na\n\x08",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        // u128::MAX = 340282366920938463463374607431768211455
        TestCase {
            name: "121",
            args: &["-d", "-u", "-w340282366920938463463374607431768211456"],
            input: "a\na\n\x08",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        // Test 122 is the same as 121, just different big int overflow number
        TestCase {
            name: "123",
            args: &["--zero-terminated"],
            input: "a\na\nb",
            stdout: Some("a\na\nb\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "124",
            args: &["--zero-terminated"],
            input: "a\0a\0b",
            stdout: Some("a\0b\0"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "125",
            args: &[],
            input: "A\na\n",
            stdout: Some("A\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "126",
            args: &["-i"],
            input: "A\na\n",
            stdout: Some("A\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "127",
            args: &["--ignore-case"],
            input: "A\na\n",
            stdout: Some("A\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "128",
            args: &["--group=prepend"],
            input: "a\na\nb\n",
            stdout: Some("\na\na\n\nb\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "129",
            args: &["--group=append"],
            input: "a\na\nb\n",
            stdout: Some("a\na\n\nb\n\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "130",
            args: &["--group=separate"],
            input: "a\na\nb\n",
            stdout: Some("a\na\n\nb\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "131",
            args: &["--group"],
            input: "a\na\nb\n",
            stdout: Some("a\na\n\nb\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "132",
            args: &["--group=both"],
            input: "a\na\nb\n",
            stdout: Some("\na\na\n\nb\n\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "133",
            args: &["--group=prepend"],
            input: "a\na\n",
            stdout: Some("\na\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "134",
            args: &["--group=append"],
            input: "a\na\n",
            stdout: Some("a\na\n\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "135",
            args: &["--group=separate"],
            input: "a\na\n",
            stdout: Some("a\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "136",
            args: &["--group"],
            input: "a\na\n",
            stdout: Some("a\na\n"),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "137",
            args: &["--group=prepend"],
            input: "",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "138",
            args: &["--group=append"],
            input: "",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "139",
            args: &["--group=separate"],
            input: "",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "140",
            args: &["--group=both"],
            input: "",
            stdout: Some(""),
            stderr: None,
            exit: None,
        },
        TestCase {
            name: "141",
            args: &["--group", "-c"],
            input: "",
            stdout: Some(""),
            stderr: Some(concat!(
                "error: the argument '--group[=<group-method>]' cannot be used with '--count'\n",
                "\n",
                "For more information, try '--help'.\n"
            )),
            exit: Some(1),
        },
        TestCase {
            name: "142",
            args: &["--group", "-d"],
            input: "",
            stdout: Some(""),
            stderr: Some(concat!(
                "error: the argument '--group[=<group-method>]' cannot be used with '--repeated'\n",
                "\n",
                "For more information, try '--help'.\n"
            )),
            exit: Some(1),
        },
        TestCase {
            name: "143",
            args: &["--group", "-u"],
            input: "",
            stdout: Some(""),
            stderr: Some(concat!(
                "error: the argument '--group[=<group-method>]' cannot be used with '--unique'\n",
                "\n",
                "For more information, try '--help'.\n"
            )),
            exit: Some(1),
        },
        TestCase {
            name: "144",
            args: &["--group", "-D"],
            input: "",
            stdout: Some(""),
            stderr: Some(concat!(
                "error: the argument '--group[=<group-method>]' cannot be used with '-D'\n",
                "\n",
                "For more information, try '--help'.\n"
            )),
            exit: Some(1),
        },
        TestCase {
            name: "145",
            args: &["--group=badoption"],
            input: "",
            stdout: Some(""),
            stderr: Some(concat!(
                "error: invalid value 'badoption' for '--group[=<group-method>]'\n",
                "\n",
                "  [possible values: separate, prepend, append, both]\n",
                "\n",
                "For more information, try '--help'.\n"
            )),
            exit: Some(1),
        },
    ];

    // run regular version of tests with regular file as input
    for case in cases {
        // prep input file
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("input-file", case.input);

        // first - run a version of tests with regular file as input
        eprintln!("Test {}", case.name);
        let result = ucmd.args(case.args).arg("input-file").run();
        if let Some(stdout) = case.stdout {
            result.stdout_is(stdout);
        }
        if let Some(stderr) = case.stderr {
            result.stderr_is(stderr);
        }
        if let Some(exit) = case.exit {
            result.code_is(exit);
        }

        // then - ".stdin" version of tests with input piped in
        // NOTE: GNU has another variant for stdin redirect from a file
        // as in `uniq < input-file`
        // For now we treat it as equivalent of piped in stdin variant
        // as in `cat input-file | uniq`
        eprintln!("Test {}.stdin", case.name);
        let result = new_ucmd!().args(case.args).run_piped_stdin(case.input);
        if let Some(stdout) = case.stdout {
            result.stdout_is(stdout);
        }
        if let Some(stderr) = case.stderr {
            result.stderr_is(stderr);
        }
        if let Some(exit) = case.exit {
            result.code_is(exit);
        }
    }
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_stdin_w1_multibyte() {
    let input = "à\ná\n";
    new_ucmd!()
        .args(&["-w1"])
        .env("LC_ALL", "en_US.UTF-8")
        .pipe_in(input)
        .succeeds()
        .stdout_is("à\ná\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_empty_lc_all_uses_lc_ctype() {
    new_ucmd!()
        .args(&["-w", "1", "-c"])
        .env("LC_ALL", "")
        .env("LC_CTYPE", "en_US.UTF-8")
        .env("LANG", "C")
        .pipe_in("àx\náy\n")
        .succeeds()
        .stdout_is("      1 àx\n      1 áy\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_skip_chars_multibyte() {
    // Skipping two characters leaves "y" and "xy", which differ.
    new_ucmd!()
        .args(&["-s", "2", "-c"])
        .env("LC_ALL", "en_US.UTF-8")
        .pipe_in("éxy\nABxy\n")
        .succeeds()
        .stdout_is("      1 éxy\n      1 ABxy\n");
    // In the C locale, two bytes are skipped and both keys are "xy".
    new_ucmd!()
        .args(&["-s", "2", "-c"])
        .env("LC_ALL", "C")
        .pipe_in("éxy\nABxy\n")
        .succeeds()
        .stdout_is("      2 éxy\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_skip_chars_with_check_chars_multibyte() {
    // Skip one character, then compare one: é, é and è.
    new_ucmd!()
        .args(&["-s", "1", "-w", "1", "-c"])
        .env("LC_ALL", "en_US.UTF-8")
        .pipe_in("xé1\nyé2\nzè3\n")
        .succeeds()
        .stdout_is("      2 xé1\n      1 zè3\n");
    // In the C locale both count bytes: the first byte of é and è is the same.
    new_ucmd!()
        .args(&["-s", "1", "-w", "1", "-c"])
        .env("LC_ALL", "C")
        .pipe_in("xé1\nyé2\nzè3\n")
        .succeeds()
        .stdout_is("      3 xé1\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_skip_chars_invalid_utf8_counts_bytes() {
    // Invalid UTF-8 falls back to bytes, as for -w.
    new_ucmd!()
        .args(&["-s", "3", "-c"])
        .env("LC_ALL", "en_US.UTF-8")
        .pipe_in(&b"a\xff\xfeX\nb\xff\xfeY\n"[..])
        .succeeds()
        .stdout_is_bytes(&b"      1 a\xff\xfeX\n      1 b\xff\xfeY\n"[..]);
    new_ucmd!()
        .args(&["-s", "1", "-w", "2", "-c"])
        .env("LC_ALL", "en_US.UTF-8")
        .pipe_in(&b"a\xff\xfeX\nb\xff\xfeY\n"[..])
        .succeeds()
        .stdout_is_bytes(&b"      2 a\xff\xfeX\n"[..]);
}

#[test]
fn test_c_locale_counts_bytes() {
    let input = "가나다라마\n가나다바사\n";
    new_ucmd!()
        .args(&["-w", "4"])
        .env("LC_ALL", "C")
        .pipe_in(input)
        .succeeds()
        .stdout_is("가나다라마\n");
}

#[cfg(target_os = "linux")]
#[test]
fn test_failed_write_is_reported() {
    new_ucmd!()
        .pipe_in("hello")
        .args(&["-z"])
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("uniq: write error: No space left on device\n");
}

#[cfg(all(target_os = "linux", not(wasi_runner)))]
mod read_errors {
    use rustix::termios::{OptionalActions, OutputModes, tcgetattr, tcsetattr};
    use std::io::Write;
    use uutests::{new_ucmd, util::pty_path};

    fn check_read_error(args: &[&str], input: &[u8], expected: &[u8]) {
        let (_, controller, mut replica) = pty_path();
        let mut termios = tcgetattr(&replica).unwrap();
        // Preserve the input bytes, including newlines and NUL delimiters.
        termios.output_modes.remove(OutputModes::OPOST);
        tcsetattr(&replica, OptionalActions::Now, &termios).unwrap();
        replica.write_all(input).unwrap();
        // Linux reads the queued bytes before returning EIO once the replica closes.
        drop(replica);

        new_ucmd!()
            .args(args)
            .set_stdin(controller)
            .fails_with_code(1)
            .stdout_is_bytes(expected)
            .stderr_contains("uniq: read error:");
    }

    #[test]
    fn test_read_error_preserves_complete_lines() {
        for (input, expected) in [
            (&b"cedar\nmaple\n"[..], &b"cedar\nmaple\n"[..]),
            (b"cedar\ncedar\n", b"cedar\n"),
            (b"cedar\nmaple", b"cedar\n"),
            (b"cedar\ncedar", b"cedar\n"),
            (b"\n\n", b"\n"),
            (b"partial", b""),
            (b"", b""),
        ] {
            check_read_error(&[], input, expected);
        }
    }

    #[test]
    fn test_read_error_preserves_zero_terminated_lines() {
        check_read_error(&["-z"], b"cedar\0maple\0partial", b"cedar\0maple\0");
    }

    #[test]
    fn test_read_error_preserves_group_delimiters() {
        for (arg, expected) in [
            ("--group=separate", &b"cedar\ncedar\n\nmaple\n"[..]),
            ("--group=prepend", b"\ncedar\ncedar\n\nmaple\n"),
            ("--group=append", b"cedar\ncedar\n\nmaple\n\n"),
            ("--group=both", b"\ncedar\ncedar\n\nmaple\n\n"),
        ] {
            check_read_error(&[arg], b"cedar\ncedar\nmaple\npartial", expected);
        }
    }

    #[test]
    fn test_read_error_does_not_finalize_counts_or_filtered_groups() {
        for (arg, input, expected) in [
            ("-c", &b"cedar\nmaple\n"[..], &b"      1 cedar\n"[..]),
            ("-c", b"cedar\nmaple", b""),
            ("-c", b"cedar\ncedar\n", b""),
            ("-u", b"cedar\nmaple\n", b"cedar\n"),
            ("-d", b"cedar\ncedar\nmaple\n", b"cedar\n"),
            ("-d", b"cedar\ncedar\n", b""),
            ("-D", b"cedar\ncedar\n", b"cedar\n"),
        ] {
            check_read_error(&[arg], input, expected);
        }
    }
}

#[test]
fn test_repeated_skip_fields_takes_the_last() {
    // GNU lets a later -f override an earlier one rather than erroring.
    new_ucmd!()
        .args(&["-f", "1", "-f", "2"])
        .pipe_in("x y a\nz w a\n")
        .succeeds()
        .stdout_is("x y a\n");
}

#[rstest]
#[case::fields_after_short(&["-f", "2", "-1"], "a x 1\nb y 1\nd z 2\n")]
#[case::fields_after_long(&["--skip-fields=2", "-1"], "a x 1\nb y 1\nd z 2\n")]
#[case::fields_after_in_cluster(&["-f", "0", "-u2"], "d z 2\n")]
#[case::fields_between(&["-1", "-f", "0", "-2"], "a x 1\nd z 2\n")]
#[case::fields_before_cluster(&["-1", "-uf", "2"], "d z 2\n")]
#[case::fields_before_long(&["-1", "--skip-f", "2"], "a x 1\nd z 2\n")]
#[case::chars_after_short(&["-s", "4", "+0"], "a x 1\nb y 1\nc y 1\nd z 2\n")]
#[case::chars_after_long(&["--skip-c=4", "+0"], "a x 1\nb y 1\nc y 1\nd z 2\n")]
#[case::chars_before_cluster(&["+0", "-us4"], "d z 2\n")]
#[case::chars_before_long(&["+0", "--skip-chars", "4"], "a x 1\nd z 2\n")]
fn test_last_of_obsolete_and_new_skip_wins(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in("a x 1\nb y 1\nc y 1\nd z 2\n")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_skip_fields_carriage_return_is_not_a_separator() {
    // Only space and tab separate fields, so each line is a single field.
    new_ucmd!()
        .args(&["-f1"])
        .pipe_in("a\rb\nc\rd\n")
        .succeeds()
        .stdout_is("a\rb\n");
}

#[test]
fn test_skip_fields_form_feed_is_not_a_separator() {
    new_ucmd!()
        .args(&["-c", "-f1"])
        .pipe_in("a\x0cb\nc\x0cd\n")
        .succeeds()
        .stdout_is("      2 a\x0cb\n");
}

#[test]
fn test_skip_fields_newline_inside_zero_terminated_record_still_separates() {
    // GNU still ends a field at a newline with -z, so "b" and "d" are compared.
    new_ucmd!()
        .args(&["-z", "-c", "-f1"])
        .pipe_in("a\nb\0c\nd\0")
        .succeeds()
        .stdout_is("      1 a\nb\0      1 c\nd\0");
}

#[test]
fn test_nonexistent_input_file_error_matches_gnu() {
    new_ucmd!()
        .arg("nosuchfile.txt")
        .fails_with_code(1)
        .stderr_only("uniq: nosuchfile.txt: No such file or directory\n");
}

#[test]
fn test_obsolete_skip_fields_not_read_after_double_dash() {
    // After `--` there are no more options, so `-1` names a file rather than
    // being taken as the obsolete "skip 1 field" spelling.
    new_ucmd!()
        .args(&["--", "-1"])
        .fails()
        .stderr_contains("-1");
}

#[rstest]
#[case::one(&["+1"], "xa\nzb\n")]
#[case::two(&["+1", "+2"], "xa\n")]
fn test_obsolete_skip_chars_by_default(
    #[case] args: &[&str],
    #[case] expected: &str,
    #[values(None, Some(""), Some("200111"), Some("200809"))] posix: Option<&str>,
) {
    let mut ucmd = new_ucmd!();
    if let Some(version) = posix {
        ucmd.env("_POSIX2_VERSION", version);
    }
    ucmd.args(args)
        .pipe_in("xa\nya\nzb\n")
        .succeeds()
        .stdout_is(expected);
}

#[rstest]
#[case::from_2001("200112")]
#[case::until_2008("200808")]
fn test_obsolete_skip_chars_disabled(#[case] posix: &str) {
    new_ucmd!()
        .env("_POSIX2_VERSION", posix)
        .arg("+1")
        .fails_with_code(1)
        .stderr_is("uniq: +1: No such file or directory\n");
}

#[rstest]
#[case::skip_chars_max(&["+18446744073709551615"])]
#[case::skip_chars_overflow(&["+18446744073709551616"])]
#[case::skip_chars_huge(&["+99999999999999999999"])]
#[case::skip_fields_max(&["-18446744073709551615"])]
#[case::skip_fields_overflow(&["-18446744073709551616"])]
#[case::skip_fields_huge(&["-99999999999999999999"])]
fn test_obsolete_skip_saturates_on_overflow(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_is("a\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_long_line_with_limited_memory() {
    use rlimit::Resource;
    use std::process::Stdio;
    use uutests::util::TestScenario;

    let ts = TestScenario::new(uutests::util_name!());
    // The line is a quarter of the child's memory limit, so it must not be
    // copied into a second buffer before it is written.
    ts.fixtures
        .write_bytes("long-line", &b"a".repeat(16 * 1024 * 1024));
    let mut cmd = ts.ucmd();
    cmd.args(&["-u", "long-line"]).set_stdout(Stdio::null());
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
