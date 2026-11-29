// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore roff
// spell-checker:ignore funnnnnnnnnnnnnnnnn

use rstest::rstest;
use uutests::{at_and_ucmd, new_ucmd};

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
    new_ucmd!().arg("-g").arg("0").fails_with_code(1);
    new_ucmd!().arg("-w").arg("0").fails_with_code(1);
}
#[test]
fn test_reference_format_for_stdin() {
    let input = "Rust is good language";
    let expected_output = concat!(
        r#".xx "" "" "Rust is good language" "" ":1""#,
        "\n",
        r#".xx "" "Rust is" "good language" "" ":1""#,
        "\n",
        r#".xx "" "Rust" "is good language" "" ":1""#,
        "\n",
        r#".xx "" "Rust is good" "language" "" ":1""#,
        "\n",
    );
    new_ucmd!()
        .args(&["-G", "-A"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected_output);
}
#[test]
fn test_tex_format_no_truncation_markers() {
    let input = "Hello world Rust is a fun language";
    new_ucmd!()
        .args(&["-G", "-w", "30", "--format=tex"])
        .pipe_in(input)
        .succeeds()
        .stdout_only_fixture("test_tex_format_no_truncation_markers.expected");
}
#[test]
fn gnu_ext_disabled_chunk_no_over_reading() {
    let input = "Hello World Rust is a fun language";
    new_ucmd!()
        .args(&["-G", "-w", "30"])
        .pipe_in(input)
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_chunk_no_over_reading.expected");
}

#[test]
fn test_no_truncation_mark_for_blanks_at_line_ends() {
    new_ucmd!()
        .pipe_in("a b \n")
        .succeeds()
        .stdout_only(format!("{}a b\n{}a   b\n", " ".repeat(39), " ".repeat(35)));

    new_ucmd!()
        .args(&["-G"])
        .pipe_in("a\t\n")
        .succeeds()
        .stdout_only(".xx \"\" \"\" \"a\" \"\"\n");
}

#[test]
fn test_truncation_no_extra_space_in_after() {
    new_ucmd!()
        .args(&["-G", "-w", "30"])
        .pipe_in("Rust is funnnnnnnnnnnnnnnnn")
        .succeeds()
        .stdout_contains(".xx \"\" \"Rust\" \"is/\" \"\"");
}

#[test]
fn gnu_ext_disabled_reference_calculation() {
    let input = "Hello World Rust is good language";
    let expected_output = concat!(
        r#".xx "language" "" "Hello World Rust is good" "" ":1""#,
        "\n",
        r#".xx "" "Hello World" "Rust is good language" "" ":1""#,
        "\n",
        r#".xx "" "Hello" "World Rust is good language" "" ":1""#,
        "\n",
        r#".xx "" "Hello World Rust is" "good language" "" ":1""#,
        "\n",
        r#".xx "" "Hello World Rust" "is good language" "" ":1""#,
        "\n",
        r#".xx "" "Hello World Rust is good" "language" "" ":1""#,
        "\n",
    );
    new_ucmd!()
        .args(&["-G", "-A"])
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected_output);
}

#[test]
fn gnu_ext_disabled_rightward_no_ref() {
    new_ucmd!()
        .args(&["-G", "-R", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_rightward_no_ref.expected");
}

#[test]
fn gnu_ext_disabled_rightward_no_ref_empty_word_regexp() {
    new_ucmd!()
        .args(&["-G", "-R", "-W", "", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_rightward_no_ref.expected");
}

#[test]
fn gnu_ext_disabled_rightward_no_ref_word_regexp_exc_space() {
    new_ucmd!()
        .args(&["-G", "-R", "-W", "[^\t\n]+", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_rightward_no_ref_word_regexp_exc_space.expected");
}

#[test]
fn gnu_ext_disabled_rightward_input_ref() {
    new_ucmd!()
        .args(&["-G", "-r", "-R", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_rightward_input_ref.expected");
}

#[test]
fn gnu_ext_disabled_rightward_auto_ref() {
    new_ucmd!()
        .args(&["-G", "-A", "-R", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_rightward_auto_ref.expected");
}

#[test]
fn gnu_ext_disabled_tex_no_ref() {
    new_ucmd!()
        .args(&["-G", "-T", "-R", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_tex_no_ref.expected");
}

#[test]
fn gnu_ext_disabled_tex_input_ref() {
    new_ucmd!()
        .args(&["-G", "-T", "-r", "-R", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_tex_input_ref.expected");
}

#[test]
fn gnu_ext_disabled_tex_auto_ref() {
    new_ucmd!()
        .args(&["-G", "-T", "-A", "-R", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_tex_auto_ref.expected");
}

#[test]
fn gnu_ext_disabled_ignore_and_only_file() {
    new_ucmd!()
        .args(&["-G", "-o", "only", "-i", "ignore", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_ignore_and_only_file.expected");
}

#[test]
fn gnu_ext_disabled_output_width_50() {
    new_ucmd!()
        .args(&["-G", "-w", "50", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_output_width_50.expected");
}

#[test]
fn gnu_ext_disabled_output_width_70() {
    new_ucmd!()
        .args(&["-G", "-w", "70", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_output_width_70.expected");
}

#[test]
fn gnu_ext_disabled_break_file() {
    new_ucmd!()
        .args(&["-G", "-b", "break_file", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_break_file.expected");
}

#[test]
fn gnu_ext_disabled_empty_word_regexp_ignores_break_file() {
    new_ucmd!()
        .args(&["-G", "-b", "break_file", "-R", "-W", "", "input"])
        .succeeds()
        .stdout_only_fixture("gnu_ext_disabled_rightward_no_ref.expected");
}

#[test]
fn test_reject_too_many_operands() {
    new_ucmd!().args(&["-G", "-", "-", "-"]).fails_with_code(1);
}

#[test]
fn test_break_file_regex_escaping() {
    new_ucmd!()
        .pipe_in("\\.+*?()|[]{}^$#&-~")
        .args(&["-G", "-b", "-", "input"])
        .succeeds()
        .stdout_only_fixture("break_file_regex_escaping.expected");
}

#[test]
fn test_ignore_case() {
    new_ucmd!()
        .args(&["-G", "-f"])
        .pipe_in("a _")
        .succeeds()
        .stdout_only(".xx \"\" \"\" \"a _\" \"\"\n.xx \"\" \"a\" \"_\" \"\"\n");
}

#[test]
fn test_format() {
    new_ucmd!()
        .args(&["-G", "-O"])
        .pipe_in("a")
        .succeeds()
        .stdout_only(".xx \"\" \"\" \"a\" \"\"\n");
    new_ucmd!()
        .args(&["-G", "-T"])
        .pipe_in("a")
        .succeeds()
        .stdout_only("\\xx {}{}{a}{}{}\n");
    new_ucmd!()
        .args(&["-G", "--format=roff"])
        .pipe_in("a")
        .succeeds()
        .stdout_only(".xx \"\" \"\" \"a\" \"\"\n");
    new_ucmd!()
        .args(&["-G", "--format=tex"])
        .pipe_in("a")
        .succeeds()
        .stdout_only("\\xx {}{}{a}{}{}\n");
}

#[rstest]
#[case::roff("--format=r", ".xx \"\" \"\" \"a\" \"\"\n")]
#[case::tex("--format=te", "\\xx {}{}{a}{}{}\n")]
fn test_format_abbreviation(#[case] arg: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(&["-G", arg])
        .pipe_in("a")
        .succeeds()
        .stdout_only(expected);
}

#[cfg(target_os = "linux")]
#[test]
fn test_failed_write_is_reported() {
    new_ucmd!()
        .arg("-G")
        .pipe_in("hello")
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("ptx: write failed: No space left on device\n");
}

#[test]
fn test_utf8() {
    new_ucmd!()
        .args(&["-G"])
        .pipe_in("it’s disabled\n")
        .succeeds()
        .stdout_only(".xx \"\" \"it’s\" \"disabled\" \"\"\n.xx \"\" \"\" \"it’s disabled\" \"\"\n");
    new_ucmd!()
        .args(&["-G", "-T"])
        .pipe_in("it’s disabled\n")
        .succeeds()
        .stdout_only("\\xx {}{it’s}{disabled}{}{}\n\\xx {}{}{it’s}{ disabled}{}\n");
}

#[test]
fn test_sentence_regexp_basic() {
    new_ucmd!()
        .args(&["-G", "-S", "\\."])
        .pipe_in("Hello. World.")
        .succeeds()
        .stdout_contains("Hello")
        .stdout_contains("World");
}

#[test]
fn test_sentence_regexp_split_behavior() {
    new_ucmd!()
        .args(&["-G", "-w", "50", "-S", "[.!]"])
        .pipe_in("One sentence. Two sentence!")
        .succeeds()
        .stdout_contains("One sentence")
        .stdout_contains("Two sentence");
}

#[test]
fn test_sentence_regexp_empty_match_failure() {
    new_ucmd!()
        .args(&["-G", "-S", "^"])
        .fails()
        .stderr_contains("A regular expression cannot match a length zero string");
}

#[test]
fn test_sentence_regexp_newlines_are_spaces() {
    new_ucmd!()
        .args(&["-G", "-S", "\\."])
        .pipe_in("Start of\nsentence.")
        .succeeds()
        .stdout_contains("Start of sentence");
}

#[rstest]
#[case::sentence("-S", "ab[c")]
#[case::word("-W", "(wrong")]
fn test_invalid_regexp(#[case] option: &str, #[case] pattern: &str) {
    new_ucmd!()
        .args(&[option, pattern])
        .pipe_in("ab\n")
        .ignore_stdin_write_error()
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(format!(
            "ptx: Invalid regular expression (for regexp '{pattern}')\n"
        ));
}

#[test]
fn test_gnu_mode_dumb_format() {
    // Test GNU mode (dumb format) - the default mode without -G flag
    new_ucmd!().pipe_in("a b").succeeds().stdout_only(
        "                                       a b\n                                   a   b\n",
    );

    new_ucmd!()
        .pipe_in("2a")
        .succeeds()
        .stdout_only(format!("{}2   a\n", " ".repeat(35)));
}

#[test]
fn test_gnu_compatibility_narrow_width() {
    new_ucmd!()
        .args(&["-w", "2"])
        .pipe_in("qux")
        .succeeds()
        .stdout_only("      qux\n");
}

#[test]
fn test_gnu_compatibility_truncation_width() {
    new_ucmd!()
        .args(&["-w", "10"])
        .pipe_in("foo bar")
        .succeeds()
        .stdout_only("     /   bar\n        foo/\n");
}

#[test]
fn test_unicode_padding_alignment() {
    // The two lines are one sentence, so é is indexed beside a.
    let input = "a\né";
    new_ucmd!()
        .args(&["-w", "10"])
        .pipe_in(input)
        .succeeds()
        .stdout_only("        a/\n    a   é\n");
}

#[test]
fn test_gnu_compat_numeric_token_with_emoji_produces_no_index() {
    // GNU ptx produces no output for this input in default mode.
    new_ucmd!()
        .pipe_in("012345678901234567890123456789🛠\n")
        .succeeds()
        .no_output();
}

#[test]
fn test_unicode_truncation_alignment() {
    new_ucmd!()
        .args(&["-w", "10"])
        .pipe_in("föö bar")
        .succeeds()
        .stdout_only("     /   bar\n        föö/\n");
}

#[test]
fn test_unicode_in_after_chunk_does_not_panic() {
    // Regression test for a panic in get_output_chunks() when the computed
    // max_after_size used byte lengths but the output was assembled as chars.
    // The emoji is multibyte in UTF-8 and previously could trigger:
    // `assertion failed: max_after_size >= after.len()`.
    new_ucmd!()
        .pipe_in("We've got +11 more G of 1.70. 🛠\n")
        .succeeds()
        .stdout_contains("We've got +11");
}

#[test]
fn test_unicode_in_before_chunk_does_not_panic() {
    // Regression test for issue #10893: a panic in get_output_chunks() when the
    // computed max_before_size used char counts but the assert compared against
    // before.len() (byte length). A multibyte char in the before chunk could
    // trigger: `assertion failed: max_before_size >= before.len()`.
    new_ucmd!()
        .args(&["-w", "10"])
        .pipe_in("éé word\n")
        .succeeds()
        .no_stderr();
}

#[test]
fn test_unicode_tail_chunk_sizing() {
    // The tail chunk budget (max_tail_size) subtracts the size of the before
    // chunk. It must use the before chunk's char count, not its byte length,
    // otherwise a multibyte before chunk shrinks the tail too much and drops a
    // word that fits. Here "cc" wraps into the tail before "aé bé KEY"; with the
    // byte-based budget it was dropped.
    new_ucmd!()
        .args(&["-w", "20"])
        .pipe_in("aé bé KEY cc dd ee ff gg\n")
        .succeeds()
        .stdout_contains("cc/ aé");
}

#[test]
fn test_duplicate_input_files() {
    new_ucmd!()
        .args(&["one_word", "one_word"])
        .succeeds()
        .stdout_is("                                       rust\n                                       rust\n");
}

#[test]
fn test_narrow_width_with_long_reference_no_panic() {
    new_ucmd!()
        .args(&["-w", "1", "-A"])
        .pipe_in("content")
        .succeeds()
        .stdout_only(":1       content\n");
}

// -w and -g take C integers: octal and hexadecimal included.
#[rstest]
#[case::hex("-w", "0x10", "16")]
#[case::hex_upper("-g", "0X5", "5")]
#[case::octal("-w", "010", "8")]
#[case::plus_and_blanks("-w", " +12", "12")]
fn test_width_and_gap_accept_c_integers(
    #[case] option: &str,
    #[case] value: &str,
    #[case] decimal: &str,
) {
    let input = "foo bar baz\n";
    let expected = new_ucmd!()
        .args(&[option, decimal])
        .pipe_in(input)
        .succeeds()
        .stdout_move_str();
    new_ucmd!()
        .args(&[option, value])
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[rstest]
#[case::zero("-w", "0", "width")]
#[case::negative("-w", "-1", "width")]
#[case::bad_octal("-w", "08", "width")]
#[case::no_hex_digits("-w", "0x", "width")]
#[case::trailing_blank("-w", "5 ", "width")]
#[case::too_large("-w", "18446744073709551616", "width")]
#[case::two_signs("-w", "++5", "width")]
#[case::sign_after_prefix("-w", "0x+5", "width")]
#[case::exponent("-g", "1e1", "gap-size")]
#[case::gap_zero("-g", "0", "gap-size")]
fn test_width_and_gap_reject_invalid_numbers(
    #[case] option: &str,
    #[case] value: &str,
    #[case] long: &str,
) {
    new_ucmd!()
        .args(&[option, value])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(format!("invalid value '{value}' for '--{long} <NUMBER>'"));
}

#[test]
fn test_typeset_mode_default_width_100() {
    new_ucmd!()
        .args(&["-t"])
        .pipe_in("bar\n")
        .succeeds()
        .stdout_only(format!("{}bar\n", " ".repeat(53)));
}

#[test]
fn test_typeset_mode_w_overrides_t() {
    new_ucmd!()
        .args(&["-t", "-w", "10"])
        .pipe_in("bar\n")
        .succeeds()
        .stdout_only(format!("{}bar\n", " ".repeat(8)));
}

#[test]
fn test_default_width_72() {
    new_ucmd!()
        .pipe_in("bar\n")
        .succeeds()
        .stdout_only(format!("{}bar\n", " ".repeat(39)));
}

#[test]
fn test_invalid_regex_word_trailing_backslash() {
    new_ucmd!().args(&["-W", "bar\\"]).succeeds().no_stderr();
}

#[test]
fn test_missing_file_error_contains_filename() {
    new_ucmd!()
        .arg("zxc")
        .fails()
        .stderr_is("ptx: zxc: No such file or directory\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" ptx - <&-"#)]
#[case::write_only(r#"exec "$0" ptx 0>/dev/null"#)]
#[case::after_file(r#"exec "$0" ptx one_word - <&-"#)]
fn test_unreadable_stdin(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("ptx: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::ignore("-i")]
#[case::only("-o")]
#[case::word_breaks("-b")]
fn test_unreadable_filter_stdin(#[case] option: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" ptx "$1" - one_word <&-"#])
        .arg(&scene.bin_path)
        .arg(option)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("Bad file descriptor");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_file_with_closed_stdin() {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" ptx -G one_word <&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .stdout_only(".xx \"\" \"\" \"rust\" \"\"\n");
}

#[test]
fn test_empty_stdin() {
    new_ucmd!().pipe_in("").succeeds().no_output();
}

#[test]
fn test_file_errors_quote_names_only_when_needed() {
    // File names are quoted only when they need it, so plain names stay bare.
    new_ucmd!()
        .arg("a b")
        .fails()
        .stderr_is("ptx: 'a b': No such file or directory\n");
    new_ucmd!()
        .args(&["-G", "-", "missing/out"])
        .pipe_in("hello\n")
        .fails()
        .stderr_is("ptx: missing/out: No such file or directory\n");
}

#[test]
fn test_sentence_regex_trailing_backslash() {
    // GNU treats a trailing lone backslash as a literal one instead of erroring.
    new_ucmd!()
        .args(&["-S", "paris\\"])
        .pipe_in("")
        .succeeds()
        .no_output();
    new_ucmd!()
        .args(&["-S", "london\\\\\\"])
        .pipe_in("")
        .succeeds()
        .no_output();
}

#[test]
fn test_invalid_utf8_input_is_not_an_error() {
    new_ucmd!()
        .pipe_in(b"ab\xFFcd\n".to_vec())
        .succeeds()
        .no_stderr();
}

#[test]
fn test_nullable_word_regexp_no_empty_matches() {
    let expected = concat!(
        "                                       aa bb cc\n",
        "                                  aa   bb cc\n"
    );
    new_ucmd!()
        .args(&["-W", "[ab]{0,}"])
        .pipe_in("aa bb cc\n")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_repeated_flags_are_accepted() {
    new_ucmd!()
        .args(&["-G", "-A", "-A"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only(concat!(
            ".xx \"\" \"\" \"hello world\" \"\" \":1\"\n",
            ".xx \"\" \"hello\" \"world\" \"\" \":1\"\n"
        ));
    new_ucmd!()
        .args(&["-f", "-f"])
        .pipe_in("hello world\n")
        .succeeds()
        .stdout_only(concat!(
            "                                       hello world\n",
            "                               hello   world\n"
        ));
}

#[test]
fn test_whitespace_in_fields_is_output_as_space() {
    new_ucmd!()
        .pipe_in("ab\tcd\x0bef\x0cgh\rij kl\n")
        .succeeds()
        .stdout_only(concat!(
            "                                       ab cd ef gh ij kl\n",
            "                                  ab   cd ef gh ij kl\n",
            "                               ab cd   ef gh ij kl\n",
            "                            ab cd ef   gh ij kl\n",
            "                         ab cd ef gh   ij kl\n",
            "                      ab cd ef gh ij   kl\n",
        ));
    new_ucmd!()
        .args(&["-T"])
        .pipe_in("ab\tcd ef\n")
        .succeeds()
        .stdout_only(concat!(
            "\\xx {}{}{ab}{ cd ef}{}\n",
            "\\xx {}{ab}{cd}{ ef}{}\n",
            "\\xx {}{ab cd}{ef}{}{}\n",
        ));
    // A keyword spanning a tab has the tab replaced as well.
    new_ucmd!()
        .args(&["-W", "[^ ]+"])
        .pipe_in("ab\tcd ef\n")
        .succeeds()
        .stdout_only(concat!(
            "                                       ab cd ef\n",
            "                               ab cd   ef\n",
        ));
}

#[test]
fn test_ignore_case_applies_to_word_regexp() {
    new_ucmd!()
        .args(&["-f", "-w10", "-W", "bar"])
        .pipe_in("BaR\n")
        .succeeds()
        .stdout_only("        BaR\n");
    new_ucmd!()
        .args(&["-w10", "-W", "bar"])
        .pipe_in("BaR\n")
        .succeeds()
        .no_output();
}

#[test]
fn test_ignore_case_does_not_apply_to_break_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("break", "x \n");
    ucmd.args(&["-f", "-w20", "-b", "break"])
        .pipe_in("aXb\n")
        .succeeds()
        .stdout_only("             aXb\n");
}

#[test]
fn test_ignore_case_applies_to_sentence_regexp() {
    let sentences = |args: &[&str]| {
        new_ucmd!()
            .args(args)
            .args(&["-w20", "-S", "x"])
            .pipe_in("aXb")
            .succeeds()
            .stdout_str()
            .lines()
            .count()
    };
    assert_eq!(sentences(&["-f"]), 2);
    assert_eq!(sentences(&[]), 1);
}

#[test]
fn test_gnu_mode_joins_lines_into_a_sentence() {
    // No sentence-ending punctuation, so both lines are one sentence.
    new_ucmd!()
        .pipe_in("one two\nthree four\n")
        .succeeds()
        .stdout_only(concat!(
            "                       one two three   four\n",
            "                                       one two three four\n",
            "                             one two   three four\n",
            "                                 one   two three four\n",
        ));
}

#[test]
fn test_auto_reference_uses_the_input_line_of_the_keyword() {
    new_ucmd!()
        .arg("-A")
        .pipe_in("one two\nthree four\n")
        .succeeds()
        .stdout_only(concat!(
            ":2                       one two three   four\n",
            ":1                                       one two three four\n",
            ":2                             one two   three four\n",
            ":1                                 one   two three four\n",
        ));
}

#[test]
fn test_sentence_regexp_keeps_the_matched_end() {
    new_ucmd!()
        .args(&["-S", r"\.  "])
        .pipe_in("Hello world.  Foo bar\n")
        .succeeds()
        .stdout_only(concat!(
            "                                       Foo bar\n",
            "                                       Hello world.\n",
            "                                 Foo   bar\n",
            "                               Hello   world.\n",
        ));
}

#[test]
fn test_sentence_regexp_skips_empty_matches() {
    // `\b` also matches an empty string between words; only the `.  ` match
    // ends a sentence, and the empty matches after it must not stop splitting.
    new_ucmd!()
        .args(&["-S", r"\.  |\b"])
        .pipe_in("Hello world.  Foo bar.  Baz qux\n")
        .succeeds()
        .stdout_only(concat!(
            "                                       Baz qux\n",
            "                                       Foo bar.\n",
            "                                       Hello world.\n",
            "                                 Foo   bar.\n",
            "                                 Baz   qux\n",
            "                               Hello   world.\n",
        ));
}
