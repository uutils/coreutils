// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) autoformat nocheck FILENUM svcabc

use rstest::rstest;
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
use std::fs::OpenOptions;
#[cfg(unix)]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
#[cfg(windows)]
use std::{ffi::OsString, os::windows::ffi::OsStringExt};
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
#[cfg(unix)]
use uutests::util::is_locale_available;
use uutests::util_name;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn empty_files() {
    new_ucmd!()
        .arg("empty.txt")
        .arg("empty.txt")
        .succeeds()
        .stdout_only("");

    new_ucmd!()
        .arg("empty.txt")
        .arg("fields_1.txt")
        .succeeds()
        .stdout_only("");

    new_ucmd!()
        .arg("fields_1.txt")
        .arg("empty.txt")
        .succeeds()
        .stdout_only("");
}

#[test]
fn empty_intersection() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-2")
        .arg("2")
        .succeeds()
        .stdout_only("");
}

#[test]
fn default_arguments() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .succeeds()
        .stdout_only_fixture("default.expected");
}

#[test]
fn only_whitespace_separators_merge() {
    new_ucmd!()
        .arg("contiguous_separators.txt")
        .arg("-")
        .pipe_in(" a  ,c ")
        .succeeds()
        .stdout_only("a ,,,b ,c\n");

    new_ucmd!()
        .arg("contiguous_separators.txt")
        .arg("-t")
        .arg(",")
        .arg("-")
        .pipe_in(" a  ,c ")
        .succeeds()
        .stdout_only(" a  ,,,b,c \n");
}

#[test]
fn different_fields() {
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("fields_4.txt")
        .arg("-j")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("different_fields.expected");

    new_ucmd!()
        .arg("fields_2.txt")
        .arg("fields_4.txt")
        .arg("-1")
        .arg("2")
        .arg("-2")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("different_fields.expected");
}

#[test]
fn different_field() {
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("fields_3.txt")
        .arg("-2")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("different_field.expected");
}

#[test]
fn out_of_bounds_fields() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_4.txt")
        .arg("-1")
        .arg("3")
        .arg("-2")
        .arg("5")
        .succeeds()
        .stdout_only_fixture("out_of_bounds_fields.expected");

    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_4.txt")
        .arg("-j")
        .arg("100000000000000000000") // > usize::MAX for 64 bits
        .succeeds()
        .stdout_only_fixture("out_of_bounds_fields.expected");
}

#[test]
fn unpaired_lines() {
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("fields_3.txt")
        .arg("-a")
        .arg("1")
        .succeeds()
        .stdout_only_fixture("fields_2.txt");

    new_ucmd!()
        .arg("fields_3.txt")
        .arg("fields_2.txt")
        .arg("-1")
        .arg("2")
        .arg("-a")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("unpaired_lines.expected");

    new_ucmd!()
        .arg("fields_3.txt")
        .arg("fields_2.txt")
        .arg("-1")
        .arg("2")
        .arg("-a")
        .arg("1")
        .arg("-a")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("unpaired_lines_outer.expected");
}

#[test]
fn suppress_joined() {
    new_ucmd!()
        .arg("fields_3.txt")
        .arg("fields_2.txt")
        .arg("-1")
        .arg("2")
        .arg("-v")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("suppress_joined.expected");

    new_ucmd!()
        .arg("fields_3.txt")
        .arg("fields_2.txt")
        .arg("-1")
        .arg("2")
        .arg("-a")
        .arg("1")
        .arg("-v")
        .arg("2")
        .succeeds()
        .stdout_only_fixture("suppress_joined_outer.expected");
}

#[test]
fn case_insensitive() {
    new_ucmd!()
        .arg("capitalized.txt")
        .arg("fields_3.txt")
        .arg("-i")
        .succeeds()
        .stdout_only_fixture("case_insensitive.expected");
}

#[test]
fn case_insensitive_prints_each_lines_own_key() {
    // Keys that differ only in case form one group with -i, but each output
    // line still shows the key from its own file1 line.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "b z\n");
    ucmd.args(&["-i", "-", "f"])
        .pipe_in("B x\nb y\n")
        .succeeds()
        .stdout_only("B x z\nb y z\n");

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "B\n");
    ucmd.args(&["-i", "-o", "0", "-", "f"])
        .pipe_in("B\nb\n")
        .succeeds()
        .stdout_only("B\nb\n");
}

#[test]
fn case_insensitive_matches_sort_f_order() {
    // `sort -f` folds to upper case, so `_` sorts after letters.
    let scene = TestScenario::new(util_name!());
    scene
        .fixtures
        .write("requested", "svcabc mallory\nsvc_backup mallory\n");
    scene.fixtures.write("reserved", "SVC_BACKUP\n");
    scene
        .ucmd()
        .args(&["-i", "-v", "1", "requested", "reserved"])
        .succeeds()
        .stdout_only("svcabc mallory\n");
    scene
        .ucmd()
        .args(&["-i", "requested", "reserved"])
        .succeeds()
        .stdout_only("svc_backup mallory\n");
}

#[test]
fn numeric_sort() {
    // Input sorted with `sort -n`: keys are compared by value, so `01` pairs with `1`.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "-3.5 w\n01 x\n2 y\n10 z\n");
    ucmd.args(&["--numeric-sort", "--check-order", "-", "f"])
        .pipe_in("-3.50 v\n1 a\n2 b\n9 c\n10 d\n")
        .succeeds()
        .stdout_only("-3.50 v w\n1 a x\n2 b y\n10 d z\n");
}

#[test]
fn numeric_sort_missing_and_empty_fields_are_zero() {
    // `sort -n -k2` puts a missing or empty key between -1 and 1, like 0.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "x -1\ny 0\nz 1\n");
    ucmd.args(&["-n", "-1", "2", "-2", "2", "--check-order", "-", "f"])
        .pipe_in("a -1\nb\nc 1\n")
        .succeeds()
        .stdout_only("-1 a x\n b y\n1 c z\n");

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "x,-1\ny,0\nz,1\n");
    ucmd.args(&[
        "-n",
        "-t",
        ",",
        "-1",
        "2",
        "-2",
        "2",
        "--check-order",
        "-",
        "f",
    ])
    .pipe_in("a,-1\nb,\nc\nd,1\n")
    .succeeds()
    .stdout_only("-1,a,x\n,b,y\n,c,y\n1,d,z\n");
}

#[test]
fn numeric_sort_non_numeric_keys_are_zero() {
    // Like `sort -n`, keys that are not numbers compare equal to each other and to 0.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "0 p\nfoo q\n");
    ucmd.args(&["-n", "-", "f"])
        .pipe_in("abc x\n")
        .succeeds()
        .stdout_only("abc x p\nabc x q\n");
}

#[test]
#[cfg(unix)]
fn numeric_sort_locale_decimal_point() {
    let locale = "fr_FR.UTF-8";
    if !is_locale_available(locale) {
        return;
    }
    // With ',' as the decimal point, 1,5 and 1,7 differ; in the C locale both would be 1.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "1,7 x\n2,50 y\n");
    ucmd.env("LC_ALL", locale)
        .args(&["-n", "--check-order", "-", "f"])
        .pipe_in("1,5 a\n2,5 b\n")
        .succeeds()
        .stdout_only("2,5 b y\n");
}

#[test]
fn numeric_sort_lexicographic_input_is_unsorted() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "1\n10\n2\n");
    ucmd.args(&["-n", "--check-order", "-", "f"])
        .pipe_in("1\n2\n10\n")
        .fails_with_code(1)
        .stdout_is("1\n")
        .stderr_is("join: f:3: is not sorted: 2\n");
}

#[test]
fn semicolon_separated() {
    new_ucmd!()
        .arg("semicolon_fields_1.txt")
        .arg("semicolon_fields_2.txt")
        .arg("-t")
        .arg(";")
        .succeeds()
        .stdout_only_fixture("semicolon_separated.expected");
}

#[test]
fn new_line_separated() {
    new_ucmd!()
        .arg("-")
        .arg("fields_2.txt")
        .arg("-t")
        .arg("")
        .pipe_in("1 a\n1 b\n8 h\n")
        .succeeds()
        .stdout_only("1 a\n8 h\n");
}

#[test]
fn tab_multi_character() {
    new_ucmd!()
        .arg("semicolon_fields_1.txt")
        .arg("semicolon_fields_2.txt")
        .arg("-t")
        .arg("ab")
        .fails()
        .stderr_is("join: multi-character tab 'ab'\n");
}

#[test]
fn tab_hyphen_leading_as_separate_arg() {
    // A hyphen-leading separator value passed as its own argument (not
    // attached with `-t-x`/`=`) must not be mistaken for a new,
    // unrecognized flag.
    new_ucmd!()
        .arg("semicolon_fields_1.txt")
        .arg("semicolon_fields_2.txt")
        .arg("-t")
        .arg("-x")
        .fails()
        .stderr_is("join: multi-character tab '-x'\n");
}

#[test]
fn default_format() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("1.1 2.2")
        .succeeds()
        .stdout_only_fixture("default.expected");

    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("0 2.2")
        .succeeds()
        .stdout_only_fixture("default.expected");
}

#[test]
fn repeated_o_accumulates_fields() {
    // GNU lets -o repeat; the fields accumulate in the order they appear,
    // here giving the reverse of the default format.
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("2.2")
        .arg("-o")
        .arg("1.1")
        .succeeds()
        .stdout_only("a 1\nb 2\nc 3\ne 5\nh 8\n");
}

#[test]
fn repeated_o_ignores_auto_when_mixed() {
    // When -o is repeated and not every value is `auto`, each `auto` is
    // ignored: only the explicit fields are printed, repeats included.
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("auto")
        .arg("-o")
        .arg("2.2 2.2 1.1")
        .succeeds()
        .stdout_only("a a 1\nb b 2\nc c 3\ne e 5\nh h 8\n");
}

#[test]
fn repeated_o_auto_stays_auto() {
    // `auto` still applies when every -o value is `auto`.
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("auto")
        .arg("-o")
        .arg("auto")
        .succeeds()
        .stdout_only_fixture("default.expected");
}

#[test]
fn unpaired_lines_format() {
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("fields_3.txt")
        .arg("-a")
        .arg("2")
        .arg("-o")
        .arg("1.2 1.1 2.4 2.3 2.2 0")
        .succeeds()
        .stdout_only_fixture("unpaired_lines_format.expected");
}

#[test]
fn autoformat() {
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("different_lengths.txt")
        .arg("-o")
        .arg("auto")
        .succeeds()
        .stdout_only_fixture("autoformat.expected");

    new_ucmd!()
        .arg("-")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("auto")
        .pipe_in("1 x y z\n2 p")
        .succeeds()
        .stdout_only("1 x y z a\n2 p   b\n");

    new_ucmd!()
        .arg("-")
        .arg("fields_2.txt")
        .arg("-a")
        .arg("1")
        .arg("-o")
        .arg("auto")
        .arg("-e")
        .arg(".")
        .pipe_in("1 x y z\n2 p\n99 a b\n")
        .succeeds()
        .stdout_only("1 x y z a\n2 p . . b\n99 a b . .\n");
}

#[test]
fn empty_format() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("-o")
        .arg("")
        .fails()
        .stderr_is("join: invalid file number in field spec: ''\n");
}

#[rstest]
#[case::space("1.1,2.2 ")]
#[case::comma("1.1,2.2,")]
#[case::tab("1.1 2.2\t")]
fn format_with_a_trailing_separator(#[case] format: &str) {
    new_ucmd!()
        .args(&["-o", format, "fields_1.txt", "fields_2.txt"])
        .succeeds()
        .stdout_only("1 a\n2 b\n3 c\n5 e\n8 h\n");
}

#[rstest]
#[case::two_trailing("1.1  ")]
#[case::comma_and_space("1.1, ")]
#[case::leading(" 1.1")]
#[case::doubled_inside("1.1,,2.2")]
#[case::separator_only(",")]
fn format_with_an_empty_field(#[case] format: &str) {
    new_ucmd!()
        .args(&["-o", format, "fields_1.txt", "fields_2.txt"])
        .fails_with_code(1)
        .stderr_contains("join: invalid file number in field spec: ''");
}

#[test]
fn empty_key() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("empty.txt")
        .arg("-j")
        .arg("2")
        .arg("-a")
        .arg("1")
        .arg("-e")
        .arg("x")
        .succeeds()
        .stdout_only_fixture("empty_key.expected");
}

#[test]
fn missing_format_fields() {
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("different_lengths.txt")
        .arg("-o")
        .arg("0 1.2 2.4")
        .arg("-e")
        .arg("x")
        .succeeds()
        .stdout_only_fixture("missing_format_fields.expected");
}

#[test]
fn empty_fields_use_empty_filler() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // A blank line has zero fields, so the join field is missing and
    // compares as empty.
    at.write("blank", "hello\n\n\n");

    ts.ucmd()
        .args(&["-e", "EMPTY", "blank", "blank"])
        .succeeds()
        .stdout_only("hello\nEMPTY\nEMPTY\nEMPTY\nEMPTY\n");

    // The same holds for a line containing only whitespace.
    at.write("spaces", "   \n");

    ts.ucmd()
        .args(&["-e", "EMPTY", "-o", "0,1.1", "spaces", "spaces"])
        .succeeds()
        .stdout_only("EMPTY EMPTY\n");

    // A field between two adjacent separators is also present but empty.
    at.write("gap", "a,,b\n");

    ts.ucmd()
        .args(&[
            "-t",
            ",",
            "-e",
            "EMPTY",
            "-o",
            "0,1.1,1.2,1.3",
            "gap",
            "gap",
        ])
        .succeeds()
        .stdout_only("a,a,EMPTY,b\n");

    ts.ucmd()
        .args(&["-t", ",", "-e", "EMPTY", "gap", "gap"])
        .succeeds()
        .stdout_only("a,EMPTY,b,EMPTY,b\n");

    // Joining on a later field of blank lines prints only the join
    // field: the blank records have no other fields to fill with -e.
    at.write("one_blank", "\n");

    ts.ucmd()
        .args(&["-j", "2", "-e", "X", "one_blank", "one_blank"])
        .succeeds()
        .stdout_only("X\n");

    // The same holds with an explicit separator: a blank line still
    // has zero fields.
    ts.ucmd()
        .args(&["-t", ",", "-j", "2", "-e", "X", "one_blank", "one_blank"])
        .succeeds()
        .stdout_only("X\n");

    // A line containing only the separator has two empty fields.
    at.write("comma", ",\n");

    ts.ucmd()
        .args(&["-t", ",", "-j", "2", "-e", "X", "comma", "comma"])
        .succeeds()
        .stdout_only("X,X,X\n");
}

#[test]
fn empty_fields_kept_without_empty_filler() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("gap", "a,,b\n");

    // Without -e an empty field stays empty.
    ts.ucmd()
        .args(&["-t", ",", "-o", "0,1.1,1.2,1.3", "gap", "gap"])
        .succeeds()
        .stdout_only("a,a,,b\n");

    // Passing an empty string to -e is equivalent to not passing it at all.
    ts.ucmd()
        .args(&["-t", ",", "-e", "", "-o", "0,1.1,1.2,1.3", "gap", "gap"])
        .succeeds()
        .stdout_only("a,a,,b\n");
}

#[test]
fn trailing_blanks_do_not_end_a_field() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Like leading blanks, trailing blanks are not followed by an empty field.
    at.write("a", "1 a \n2 b\t\n");
    at.write("b", "1 x\n2 y  \n");

    ts.ucmd()
        .args(&["a", "b"])
        .succeeds()
        .stdout_only("1 a x\n2 b y\n");

    ts.ucmd()
        .args(&["-o", "auto", "-e", "X", "a", "b"])
        .succeeds()
        .stdout_only("1 a x\n2 b y\n");

    // With -z, newline is a blank too, so one at the end of a line is dropped.
    at.write("z1", "1 a\n\x002 b\n");
    at.write("z2", "1 x\x002 y\n");

    ts.ucmd()
        .args(&["-z", "-o", "auto", "-e", "X", "z1", "z2"])
        .succeeds()
        .stdout_only("1 a x\x002 b y\x00");
}

#[test]
fn repeated_empty_filler() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("a", "1 a\n2 b\n");
    at.write("b", "1 c\n");

    // -e may be given more than once with the same string.
    ts.ucmd()
        .args(&["-a1", "-e", "d", "-e", "d", "-o", "1.1,1.2,2.2", "a", "b"])
        .succeeds()
        .stdout_only("1 a c\n2 b d\n");

    // Different strings conflict.
    ts.ucmd()
        .args(&["-a1", "-e", "d", "-e", "e", "-o", "1.1,1.2,2.2", "a", "b"])
        .fails_with_code(1)
        .stderr_only("join: conflicting empty-field replacement strings\n");
}

#[test]
fn nocheck_order() {
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .arg("--nocheck-order")
        .succeeds()
        .stdout_only_fixture("default.expected");
}

#[test]
fn wrong_line_order() {
    let ts = TestScenario::new(util_name!());
    new_ucmd!()
        .arg("fields_2.txt")
        .arg("fields_4.txt")
        .fails()
        .stdout_contains("7 g f 4 fg")
        .stderr_is(format!(
            "{0}: fields_4.txt:5: is not sorted: 11 g 5 gh\n{0}: input is not in sorted order\n",
            ts.util_name
        ));

    new_ucmd!()
        .arg("--check-order")
        .arg("fields_2.txt")
        .arg("fields_4.txt")
        .fails()
        .stdout_does_not_contain("7 g f 4 fg")
        .stderr_is(format!(
            "{0}: fields_4.txt:5: is not sorted: 11 g 5 gh\n",
            ts.util_name
        ));
}

#[test]
fn both_files_wrong_line_order() {
    let ts = TestScenario::new(util_name!());
    new_ucmd!()
        .arg("fields_4.txt")
        .arg("fields_5.txt")
        .fails()
        .stdout_contains("5 e 3 ef")
        .stderr_is(format!(
            "{0}: fields_5.txt:4: is not sorted: 3\n{0}: fields_4.txt:5: is not sorted: 11 g 5 gh\n{0}: input is not in sorted order\n",
            ts.util_name
        ));

    new_ucmd!()
        .arg("--check-order")
        .arg("fields_4.txt")
        .arg("fields_5.txt")
        .fails()
        .stdout_does_not_contain("5 e 3 ef")
        .stderr_is(format!(
            "{0}: fields_5.txt:4: is not sorted: 3\n",
            ts.util_name
        ));
}

#[test]
fn headers() {
    new_ucmd!()
        .arg("header_1.txt")
        .arg("header_2.txt")
        .arg("--header")
        .succeeds()
        .stdout_only_fixture("header.expected");
}

#[test]
fn headers_autoformat() {
    new_ucmd!()
        .arg("header_1.txt")
        .arg("header_2.txt")
        .arg("--header")
        .arg("-o")
        .arg("auto")
        .succeeds()
        .stdout_only_fixture("header_autoformat.expected");
}

#[test]
fn single_file_with_header() {
    new_ucmd!()
        .arg("capitalized.txt")
        .arg("empty.txt")
        .arg("--header")
        .succeeds()
        .stdout_is("A 1\n");

    new_ucmd!()
        .arg("empty.txt")
        .arg("capitalized.txt")
        .arg("--header")
        .succeeds()
        .stdout_is("A 1\n");
}

#[test]
fn non_line_feeds() {
    new_ucmd!()
        .arg("non-line_feeds_1.txt")
        .arg("non-line_feeds_2.txt")
        .succeeds()
        .stdout_only_fixture("non-line_feeds.expected");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn non_unicode() {
    new_ucmd!()
        .arg("non-unicode_1.bin")
        .arg("non-unicode_2.bin")
        .succeeds()
        .stdout_only_fixture("non-unicode.expected");

    #[cfg(unix)]
    {
        let non_utf8_byte: u8 = 167;
        new_ucmd!()
            .arg("-t")
            .arg(OsStr::from_bytes(&[non_utf8_byte]))
            .arg("non-unicode_1.bin")
            .arg("non-unicode_2.bin")
            .succeeds()
            .stdout_only_fixture("non-unicode_sep.expected");

        new_ucmd!()
            .arg("-t")
            .arg(OsStr::from_bytes(&[non_utf8_byte, non_utf8_byte]))
            .arg("non-unicode_1.bin")
            .arg("non-unicode_2.bin")
            .fails()
            .stderr_is("join: non-UTF-8 multi-byte tab\n");
    }

    #[cfg(windows)]
    {
        let invalid_utf16: OsString = OsStringExt::from_wide(&[0xD800]);
        new_ucmd!()
            .arg("-t")
            .arg(&invalid_utf16)
            .arg("non-unicode_1.bin")
            .arg("non-unicode_2.bin")
            .fails()
            .stderr_is(
                "join: unprintable field separators are only supported on unix-like platforms\n",
            );
    }
}

#[test]
fn multibyte_sep() {
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg("-t§")
        .arg("multibyte_sep_1.txt")
        .arg("multibyte_sep_2.txt")
        .succeeds()
        .stdout_only_fixture("multibyte_sep.expected");
}

#[test]
fn multibyte_sep_in_c_locale() {
    new_ucmd!()
        .arg("-t§")
        .arg("multibyte_sep_1.txt")
        .arg("multibyte_sep_2.txt")
        .fails_with_code(1)
        .stderr_is("join: multi-character tab '\\302\\247'\n");
}

#[test]
fn null_field_separators() {
    new_ucmd!()
        .arg("-t")
        .arg("\\0")
        .arg("non-unicode_1.bin")
        .arg("non-unicode_2.bin")
        .succeeds()
        .stdout_only_fixture("null-sep.expected");
}

#[test]
fn null_line_endings() {
    new_ucmd!()
        .arg("-z")
        .arg("non-unicode_1.bin")
        .arg("non-unicode_2.bin")
        .succeeds()
        .stdout_only_fixture("z.expected");
}

#[uutests::wasip2_ignore(StreamWriteGenericIoError)]
#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_full() {
    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();
    new_ucmd!()
        .arg("fields_1.txt")
        .arg("fields_2.txt")
        .set_stdout(dev_full)
        .fails()
        .stderr_contains("No space left on device");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_join_non_utf8_paths() {
    use std::fs::File;
    use std::io::Write;

    let ts = TestScenario::new(util_name!());
    let test_dir = ts.fixtures.subdir.as_path();

    // Create files directly with non-UTF-8 names
    let file1_bytes = b"test_\xFF\xFE_1.txt";
    let file2_bytes = b"test_\xFF\xFE_2.txt";

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let file1_name = OsStr::from_bytes(file1_bytes);
        let file2_name = OsStr::from_bytes(file2_bytes);

        let mut file1 = File::create(test_dir.join(file1_name)).unwrap();
        file1.write_all(b"a 1\n").unwrap();

        let mut file2 = File::create(test_dir.join(file2_name)).unwrap();
        file2.write_all(b"a 2\n").unwrap();

        ts.ucmd()
            .arg(file1_name)
            .arg(file2_name)
            .succeeds()
            .stdout_only("a 1 2\n");
    }
}

#[test]
fn join_emoji_delim_inner_key() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("file1", "a🗿b\n");
    at.write("file2", "u🗿b\n");

    ts.ucmd()
        .env("LC_ALL", "en_US.UTF-8")
        .args(&["-t🗿", "-1", "2", "-2", "2", "file1", "file2"])
        .succeeds()
        .stdout_only("b🗿a🗿u\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[cfg(unix)]
#[test]
fn test_locale_collation() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("f1.sorted", "abc:d 2\nab:d  1\n");
    at.write("f2.sorted", "abc:d y\nab:d  x\n");

    ts.ucmd()
        .env("LC_ALL", "en_US.UTF-8")
        .arg("--check-order")
        .arg("f1.sorted")
        .arg("f2.sorted")
        .succeeds()
        .stdout_contains("abc:d 2 y")
        .stdout_contains("ab:d 1 x");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[cfg(unix)]
#[test]
fn test_locale_collation_does_not_pair_punctuation_variants() {
    // The collator gives no weight to `-`, but the keys differ.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("accounts", "admin:1\n");
    at.write("requests", "ad-min:2\n");

    ts.ucmd()
        .env("LC_ALL", "en_US.UTF-8")
        .args(&["-t:", "accounts", "requests"])
        .succeeds()
        .no_stdout();
}

#[uutests::wasi_ignore(NoLocaleData)]
#[cfg(unix)]
#[test]
fn test_locale_collation_keeps_punctuation_apart() {
    // Like GNU in a UTF-8 locale, "a-b" and "ab" are different keys,
    // and "a-b" sorts first.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("f1", "a-b 1\nab 3\n");
    at.write("f2", "a-b 2\nab 4\n");
    at.write("dash", "a-b 1\n");
    at.write("nodash", "ab 2\n");

    ts.ucmd()
        .env("LC_ALL", "en_US.UTF-8")
        .args(&["--check-order", "f1", "f2"])
        .succeeds()
        .stdout_only("a-b 1 2\nab 3 4\n");
    ts.ucmd()
        .env("LC_ALL", "en_US.UTF-8")
        .args(&["dash", "nodash"])
        .succeeds()
        .no_output();
}

#[uutests::wasi_ignore(Usize32BitOverflow)]
#[rstest]
#[case::small("3")]
#[case::above_f64_precision("9007199254740993")]
#[case::long_max("9223372036854775807")]
#[case::usize_max("18446744073709551615")]
#[case::overflow("99999999999999999999999")]
fn test_incompatible_fields_reports_exact_field_number(#[case] field: &str) {
    // Field numbers are shown zero-based, like GNU.
    //
    // GNU stores field numbers in a signed long, so a value too big for that
    // is shown as the largest signed long minus one. The localization layer
    // must print that ceiling exactly rather than rounding it through
    // Fluent's f64-backed number type.
    let ceiling = std::os::raw::c_long::MAX as u128 - 1;
    let expected = field
        .parse::<u128>()
        .map_or(ceiling, |n| (n - 1).min(ceiling));
    new_ucmd!()
        .args(&["-j", field, "-1", "5", "/dev/null", "/dev/null"])
        .fails()
        .stderr_only(format!("join: incompatible join fields {expected}, 4\n"));
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_failing_field_of_a_list() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-o", "1.2,2.x", "/dev/null", "/dev/null"])
            .fails_with_code(1);

        // The first field is fine; only the second one is at fault.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
join: invalid field number: 'x'
   ╭─[ join:1:13 ]
   │
 1 │ join -o 1.2,2.x /dev/null /dev/null
   │             ───
   │
   │ Help: an output field is FILENUM.FIELD, as in -o 1.2,2.1; 0 stands for the join field
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_inside_a_glued_short_option() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-o1.2,0.4", "/dev/null", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("join:1:12"), "{stderr}");
        assert!(stderr.contains("invalid field specifier"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-o", "1.2,2.x", "/dev/null", "/dev/null"])
            .fails_with_code(1)
            .stderr_is("join: invalid field number: 'x'\n");
    }
}

#[test]
fn test_hyphen_leading_field_number_is_reported_as_invalid() {
    // GNU hands the argument after the option to that option even when it
    // starts with a hyphen, so it is reported as an invalid field number
    // rather than as an unknown option.
    for opt in ["-1", "-2", "-j"] {
        new_ucmd!()
            .args(&[opt, "-1", "empty.txt", "empty.txt"])
            .fails()
            .stderr_contains("invalid field number: '-1'");
    }
}

#[test]
fn test_field_numbers_take_leading_blanks() {
    // GNU skips blanks before a field number, as strtoul does.
    let ts = TestScenario::new(util_name!());
    ts.fixtures.write("f1", "x a b\n");
    ts.fixtures.write("f2", "y a z\n");
    for (args, expected) in [
        (&["-1", " 2", "-2", "\t+2"][..], "a x b y z\n"),
        (&["-j", "\x0B2"][..], "a x b y z\n"),
        (&["-j", "2", "-o", "1.\x0B3,2.\x0C1"][..], "b y\n"),
    ] {
        ts.ucmd()
            .args(args)
            .args(&["f1", "f2"])
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_overflowing_field_number_with_garbage_is_invalid() {
    let field = "99999999999999999999x";
    for (opt, value) in [("-1", field), ("-j", field), ("-o", &format!("1.{field}"))] {
        new_ucmd!()
            .args(&[opt, value, "empty.txt", "empty.txt"])
            .fails_with_code(1)
            .stderr_is(format!("join: invalid field number: '{field}'\n"));
    }
}

#[test]
fn test_invalid_file_number() {
    for (option, value) in [("-a", "3"), ("-a", "x"), ("-v", "0")] {
        new_ucmd!()
            .args(&[option, value, "fields_1.txt", "fields_2.txt"])
            .fails_with_code(1)
            .stderr_only(format!("join: invalid file number: '{value}'\n"));
    }
}

#[test]
fn test_operand_count() {
    new_ucmd!()
        .fails_with_code(1)
        .stderr_contains("join: missing operand\n")
        .stderr_contains("--help");
    new_ucmd!()
        .args(&["-t", "x", "fields_1.txt"])
        .fails_with_code(1)
        .stderr_contains("join: missing operand after 'fields_1.txt'\n")
        .stderr_contains("--help");
    new_ucmd!()
        .args(&["fields_1.txt", "fields_2.txt", "fields_3.txt"])
        .fails_with_code(1)
        .stderr_contains("join: extra operand 'fields_3.txt'\n")
        .stderr_contains("--help");
}

#[test]
fn test_missing_key_is_empty_key() {
    // Like `sort -k`, a line too short to have the join field has an empty key.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("short", "x,\ny\nbob,1002\n");
    at.write("keys", "1002\n");
    ts.ucmd()
        .args(&["-t", ",", "-1", "2", "--check-order", "short", "keys"])
        .succeeds()
        .stdout_only("1002,bob\n");

    // ...and pairs with lines whose join field is empty.
    ts.ucmd()
        .args(&["-t", ",", "-j", "2", "short", "short"])
        .succeeds()
        .stdout_only(",x,x\n,x,y\n,y,x\n,y,y\n1002,bob,bob\n");

    // Same with the default blank separator and a trailing blank.
    at.write("blank", "a \nb\nbob 1002\n");
    ts.ucmd()
        .args(&["-1", "2", "--check-order", "blank", "keys"])
        .succeeds()
        .stdout_only("1002 bob\n");
}

#[test]
fn test_last_of_check_order_nocheck_order_wins() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("a.txt", "b\na\n");
    scene
        .ucmd()
        .args(&["--check-order", "--nocheck-order", "a.txt", "a.txt"])
        .succeeds()
        .stdout_is("b\na\n");

    // The other order: --check-order wins and the unsorted input is reported.
    scene
        .ucmd()
        .args(&["--nocheck-order", "--check-order", "a.txt", "a.txt"])
        .fails_with_code(1)
        .stderr_is("join: a.txt:2: is not sorted: a\n");
}

#[test]
fn test_o_separate_field_operands() {
    // GNU accepts -o fields as separate argv words when they follow -o.
    new_ucmd!()
        .args(&["-o", "1.1", "1.2", "2.2", "fields_1.txt", "fields_2.txt"])
        .succeeds()
        .stdout_only("1  a\n2  b\n3  c\n5  e\n8  h\n");
}

#[test]
fn test_o_separate_fields_leave_two_files() {
    // Files whose names look like field specs are still FILE1 and FILE2.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("2.1", "id lhs\n");
    at.write("1.3", "id rhs\n");
    ucmd.args(&["-o", "1.1", "2.2", "1.2", "2.1", "1.3"])
        .succeeds()
        .stdout_only("id rhs lhs\n");

    new_ucmd!()
        .args(&["-o", "0", "1.2", "1.3", "9.9"])
        .fails_with_code(1)
        .no_stdout()
        // Windows quotes the name differently, so only check the operand is reported.
        .stderr_contains("1.3")
        .stderr_contains("No such file or directory");
}

#[test]
fn test_o_separate_fields_only_before_a_file() {
    // A separate field is only taken while a file operand still follows it.
    for args in [
        &["fields_1.txt", "fields_2.txt", "-o", "1.1", "1.2"][..],
        &["fields_1.txt", "fields_2.txt", "-o", "1.1", "2.2", "1.2"],
    ] {
        new_ucmd!()
            .args(args)
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("join: extra operand '{}'", args[4]));
    }

    new_ucmd!()
        .args(&["fields_1.txt", "-o", "1.1", "2.2", "fields_2.txt"])
        .succeeds()
        .stdout_only("1 a\n2 b\n3 c\n5 e\n8 h\n");
}

#[test]
fn test_empty_value_may_look_like_an_option() {
    // GNU takes the next argument as the value of -e, even if it is "-a1".
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "1 a\n2 b\n");
    at.write("b", "2 x\n3 y\n");
    ucmd.args(&["-e", "-a1", "-a1", "-o", "0,1.2,2.2", "a", "b"])
        .succeeds()
        .stdout_only("1 a -a1\n2 b x\n");
}

#[cfg(all(unix, not(wasi_runner)))]
#[test]
fn test_empty_filler_non_utf8() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("a", "a 1\nb 2\n");
    at.write("b", "a 3\n");
    scene
        .ucmd()
        .arg("-e")
        .arg(OsStr::from_bytes(b"\xff"))
        .args(&["-a", "1", "-o", "0,1.2,2.2", "a", "b"])
        .succeeds()
        .stdout_only_bytes(b"a 1 3\nb 2 \xff\n");
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .arg("b")
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("join: {name}: "));
}

#[test]
fn test_bidi_filename_not_sorted() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "\u{2066}";
    at.write(name, "b\na\n");
    at.write("b", "a\n");
    ucmd.arg("--check-order")
        .arg(name)
        .arg("b")
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_only(format!("join: {name}:2: is not sorted: a\n"));
}

#[rstest]
#[case::field_1(&["-1", "1", "-1", "1"], "fields_1.txt", "fields_2.txt", "default.expected")]
#[case::field_2(&["-2", "2", "-2", "2"], "fields_2.txt", "fields_3.txt", "different_field.expected")]
#[case::field_both(&["-j", "1", "-j", "1"], "fields_1.txt", "fields_2.txt", "default.expected")]
#[case::tab(&["-t", ";", "-t", ";"], "semicolon_fields_1.txt", "semicolon_fields_2.txt", "semicolon_separated.expected")]
#[case::header(&["--header", "--header"], "header_1.txt", "header_2.txt", "header.expected")]
fn test_repeated_options(
    #[case] options: &[&str],
    #[case] file1: &str,
    #[case] file2: &str,
    #[case] expected: &str,
) {
    // A repeated option is fine when it gives the same value again.
    new_ucmd!()
        .args(options)
        .args(&[file1, file2])
        .succeeds()
        .stdout_only_fixture(expected);
}

#[test]
fn test_repeated_ignore_case() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "a 1\nB 2\nc 3\n");
    at.write("b", "A x\nb y\nc z\n");
    ucmd.args(&["-i", "-i", "a", "b"])
        .succeeds()
        .stdout_only("a 1 x\nB 2 y\nc 3 z\n");
}

#[test]
fn test_repeated_zero_terminated() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("z", "a 1\0b 2\0");
    ucmd.args(&["-z", "-z", "z", "z"])
        .succeeds()
        .stdout_only("a 1 1\0b 2 2\0");
}

#[rstest]
#[case::repeated_field_1(&["-1", "1", "-1", "2"], "0, 1")]
#[case::mixed_in_command_line_order(&["-1", "1", "-2", "2", "-j", "1"], "1, 0")]
fn test_repeated_field_conflict(#[case] options: &[&str], #[case] fields: &str) {
    // GNU shows the zero-based fields, the earlier value first.
    new_ucmd!()
        .args(options)
        .args(&["fields_1.txt", "fields_2.txt"])
        .fails_with_code(1)
        .stderr_only(format!("join: incompatible join fields {fields}\n"));
}

#[test]
fn test_huge_repeated_fields_are_compatible() {
    // Both values are too big for a signed long, so GNU lowers both to the
    // same field and they do not conflict.
    new_ucmd!()
        .args(&[
            "-j",
            "18446744073709551615",
            "-j",
            "99999999999999999999999",
        ])
        .args(&["/dev/null", "/dev/null"])
        .succeeds()
        .no_output();
}

#[rstest]
#[case::file_number_before_field_conflict(&["-a", "0", "-j", "1", "-2", "2"], "join: invalid file number: '0'\n")]
#[case::field_conflict_before_file_number(&["-j", "1", "-2", "2", "-a", "0"], "join: incompatible join fields 0, 1\n")]
#[case::tab_before_field_conflict(&["-t", "ab", "-1", "1", "-1", "2"], "join: multi-character tab 'ab'\n")]
#[case::field_conflict_before_tab(&["-1", "1", "-1", "2", "-t", "ab"], "join: incompatible join fields 0, 1\n")]
#[case::earlier_invalid_file_number(&["-a", "3", "-v", "0"], "join: invalid file number: '3'\n")]
fn test_first_error_on_the_command_line_is_reported(#[case] options: &[&str], #[case] error: &str) {
    // GNU checks options as it reads them, so it reports the first error.
    new_ucmd!()
        .args(options)
        .args(&["/dev/null", "/dev/null"])
        .fails_with_code(1)
        .stderr_only(error);
}

#[rstest]
#[case::bad_tab_parsed_first(&["-t", ",", "-t", "ab"], "join: multi-character tab 'ab'\n")]
#[case::different_tabs(&["-t", ";", "-t", ","], "join: incompatible tabs\n")]
fn test_repeated_tab_conflict(#[case] options: &[&str], #[case] error: &str) {
    // Each -t is parsed before the values are compared.
    new_ucmd!()
        .args(options)
        .args(&["fields_1.txt", "fields_2.txt"])
        .fails_with_code(1)
        .stderr_only(error);
}
