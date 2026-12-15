// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore plass samp FFFD pignored nmixedhello nddd

use rstest::rstest;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
use uutests::{at_and_ucmd, new_ucmd};

const FMT_TEST_LINE_LIMIT: usize = 1024 * 1024;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_invalid_input() {
    new_ucmd!().arg(".").fails_with_code(1);
}

#[test]
fn test_fmt() {
    new_ucmd!()
        .arg("one-word-per-line.txt")
        .succeeds()
        .stdout_is("this is a file with one word per line\n");
}

#[test]
fn test_fmt_quick() {
    for param in ["-q", "--quick", "-qq"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param])
            .succeeds()
            .stdout_is("this is a file with one word per line\n");
    }
}

#[test]
fn test_fmt_width() {
    for param in ["-w", "--width"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "10"])
            .succeeds()
            .stdout_is("this is a\nfile with\none word\nper line\n");
    }
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-w50", "--width", "10"])
        .succeeds()
        .stdout_is("this is a\nfile with\none word\nper line\n");
}

#[test]
fn test_fmt_width_max_display_width() {
    let input = "aa bb cc dd ee";
    new_ucmd!()
        .args(&["-w", "8"])
        .pipe_in(input)
        .succeeds()
        .stdout_is("aa bb cc\ndd ee\n");
    new_ucmd!()
        .args(&["-w", "7"])
        .pipe_in(input)
        .succeeds()
        .stdout_is("aa\nbb cc\ndd ee\n");
}

/// Regression for <https://github.com/uutils/coreutils/issues/10095>
///
/// GNU `fmt` measures `-w` in UTF-8 bytes (not Unicode display columns).
/// These cases match GNU coreutils 9.11.
#[test]
fn test_fmt_width_multibyte_gnu_compatible() {
    new_ucmd!()
        .args(&["-w", "10"])
        .pipe_in("漢 字 test 日 本 語")
        .succeeds()
        .stdout_is("漢 字\ntest 日\n本 語\n");

    new_ucmd!()
        .args(&["-w", "15"])
        .pipe_in("漢字 test 日本語")
        .succeeds()
        .stdout_is("漢字 test\n日本語\n");
}

#[test]
fn test_fmt_width_invalid() {
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-w", "apple"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("fmt: invalid width: 'apple'\n");
    // an invalid width can be successfully overwritten later:
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-w", "apple", "-w10"])
        .succeeds()
        .stdout_is("this is a\nfile with\none word\nper line\n");
}

#[test]
fn test_fmt_positional_width() {
    new_ucmd!()
        .args(&["-10", "one-word-per-line.txt"])
        .succeeds()
        .stdout_is("this is a\nfile with\none word\nper line\n");
}

#[test]
fn test_small_width() {
    for width in ["0", "1", "2", "3"] {
        for param in ["-w", "--width"] {
            new_ucmd!()
                .args(&[param, width, "one-word-per-line.txt"])
                .succeeds()
                .stdout_is("this\nis\na\nfile\nwith\none\nword\nper\nline\n");
        }
    }
}

#[test]
fn test_fmt_width_too_big() {
    for param in ["-w", "--width"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "2501"])
            .fails_with_code(1)
            .stderr_is("fmt: invalid width: '2501': Numerical result out of range\n");
    }
    // However, as a temporary value it is okay:
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-w2501", "--width", "10"])
        .succeeds()
        .stdout_is("this is a\nfile with\none word\nper line\n");
}

#[test]
fn test_fmt_tab_width_too_big() {
    // The width is validated before stdin is read, so no input is piped in:
    // writing to the stdin of a process that has already exited with this
    // error races and can fail the test with a broken pipe.
    for param in ["-T", "--tab-width"] {
        new_ucmd!()
            .args(&[param, "2501"])
            .fails_with_code(1)
            .stderr_is("fmt: invalid width: '2501': Numerical result out of range\n");
    }
    // Use a fixed value instead of usize::MAX: the test binary may run on a
    // 64-bit host while the fmt binary under test is 32-bit (e.g. WASI),
    // where a 64-bit maximum fails to parse before reaching the range check.
    new_ucmd!()
        .args(&["-T", "4294967295"])
        .fails_with_code(1)
        .stderr_is("fmt: invalid width: '4294967295': Numerical result out of range\n");
    // The maximum itself is accepted:
    new_ucmd!()
        .args(&["-T", "2500"])
        .pipe_in("\thello world\n")
        .succeeds()
        .stdout_is("\thello\n\tworld\n");
}

#[test]
fn test_fmt_invalid_width() {
    for param in ["-w", "--width"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "invalid"])
            .fails_with_code(1)
            .stderr_contains("invalid width: 'invalid'");
    }
}

#[test]
fn test_fmt_positional_width_not_first() {
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-10"])
        .fails_with_code(1)
        .stderr_contains("fmt: invalid option -- 1; -WIDTH is recognized only when it is the first\noption; use -w N instead");
}

#[test]
fn test_fmt_positional_width_zero() {
    // `-0` is a width like any other `-WIDTH`, not a file name.
    for width in ["-0", "-00"] {
        new_ucmd!()
            .arg(width)
            .pipe_in("a b c\n")
            .succeeds()
            .stdout_only("a\nb\nc\n");
        new_ucmd!()
            .args(&[width, "one-word-per-line.txt"])
            .succeeds()
            .stdout_only("this\nis\na\nfile\nwith\none\nword\nper\nline\n");
    }

    new_ucmd!()
        .args(&["one-word-per-line.txt", "-0"])
        .fails_with_code(1)
        .stderr_contains("fmt: invalid option -- 0; -WIDTH is recognized only when it is the first\noption; use -w N instead");
}

#[test]
fn test_fmt_negative_number_file_after_double_dash() {
    use uutests::util::TestScenario;
    use uutests::util_name;

    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("-9", "hidden text\n");
    scene.fixtures.write("f", "the quick brown fox jumps\n");
    for args in [&["--", "-9", "f"][..], &["-u", "--", "-9", "f"]] {
        scene
            .ucmd()
            .args(args)
            .succeeds()
            .stdout_only("hidden text\nthe quick brown fox jumps\n");
    }
    scene
        .ucmd()
        .args(&["f", "--", "-9"])
        .succeeds()
        .stdout_only("the quick brown fox jumps\nhidden text\n");
    scene
        .ucmd()
        .args(&["--", "-9"])
        .succeeds()
        .stdout_only("hidden text\n");
}

#[test]
fn test_fmt_width_not_valid_number() {
    new_ucmd!()
        .args(&["-25x", "one-word-per-line.txt"])
        .fails_with_code(1)
        .stderr_contains("fmt: invalid width: '25x'");
}

#[ignore = "our 'goal' algorithm is very different from GNU; fix this!"]
#[test]
fn test_fmt_goal() {
    for param in ["-g", "--goal"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "7"])
            .succeeds()
            .stdout_is("this is a\nfile with one\nword per line\n");
    }
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-g40", "-g7"])
        .succeeds()
        .stdout_is("this is a\nfile with one\nword per line\n");
}

#[test]
fn test_fmt_goal_too_big() {
    for param in ["-g", "--goal"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", "--width=75", param, "76"])
            .fails_with_code(1)
            .stderr_is("fmt: GOAL cannot be greater than WIDTH.\n");
    }
}

#[test]
fn test_fmt_goal_bigger_than_default_width_of_75() {
    for param in ["-g", "--goal"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "76"])
            .fails_with_code(1)
            .stderr_is("fmt: GOAL cannot be greater than WIDTH.\n");
    }
}

#[ignore = "our 'goal' algorithm is very different from GNU; fix this!"]
#[test]
fn test_fmt_too_big_goal_sometimes_okay() {
    new_ucmd!()
        .args(&["one-word-per-line.txt", "--width=75", "-g76", "-g10"])
        .succeeds()
        .stdout_is("this is a\nfile with one\nword per line\n");
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-g76", "-g10"])
        .succeeds()
        .stdout_is("this is a\nfile with one\nword per line\n");
}

#[test]
fn test_fmt_goal_too_small_to_check_negative_minlength() {
    for param in ["-g", "--goal"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", "--width=75", param, "10"])
            .succeeds()
            .stdout_is("this is a file with one word per line\n");
    }
}

#[test]
fn test_fmt_non_existent_file() {
    new_ucmd!()
        .args(&["non-existing"])
        .fails_with_code(1)
        .stderr_is("fmt: cannot open 'non-existing' for reading: No such file or directory\n");
}

// Windows refuses to open a directory as a file, so the error differs there.
#[cfg(not(windows))]
#[test]
fn test_fmt_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.arg("dir")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("fmt: error reading 'dir': Is a directory\n");
}

#[cfg(not(windows))]
#[test]
fn test_fmt_continues_after_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("a.txt", "one\ntwo\n");
    ucmd.args(&["dir", "non-existing", "a.txt"])
        .fails_with_code(1)
        .stdout_is("one two\n")
        .stderr_is(
            "fmt: error reading 'dir': Is a directory\n\
             fmt: cannot open 'non-existing' for reading: No such file or directory\n",
        );
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_fmt_reads_input_when_stat_fails() {
    use std::process::Command;

    let (at, scene) = uutests::at_and_ts!();
    let input = at.plus_as_string("one-word-per-line.txt");
    let trace_args = [
        "-o",
        "/dev/null",
        "-e",
        "inject=%%stat:error=EOVERFLOW",
        "-P",
        &input,
    ];

    if !Command::new("strace")
        .args(trace_args)
        .arg("true")
        .output()
        .is_ok_and(|probe| probe.status.success())
    {
        eprintln!("skipping: strace fault injection is unavailable");
        return;
    }

    scene
        .cmd("strace")
        .args(&trace_args)
        .arg(&scene.bin_path)
        .args(&["fmt", &input])
        .succeeds()
        .stdout_only("this is a file with one word per line\n");
}

#[test]
fn test_fmt_continues_after_missing_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "one\ntwo\n");
    ucmd.args(&["non-existing", "a.txt"])
        .fails_with_code(1)
        .stdout_is("one two\n")
        .stderr_is("fmt: cannot open 'non-existing' for reading: No such file or directory\n");
}

#[test]
#[cfg(target_os = "linux")]
#[cfg_attr(wasi_runner, ignore = "WASI sandbox: host paths not visible")]
fn test_fmt_read_error() {
    // Reading /proc/self/mem from offset 0 fails with EIO.
    // fmt must propagate the read error instead of treating it as EOF.
    new_ucmd!()
        .arg("/proc/self/mem")
        .fails_with_code(1)
        .stderr_contains("fmt: error reading '/proc/self/mem'");
}

#[test]
#[cfg(target_os = "linux")]
#[cfg_attr(wasi_runner, ignore = "WASI sandbox: host paths not visible")]
fn test_fmt_continues_after_read_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("valid.txt", "one\ntwo\n");

    ucmd.args(&["/proc/self/mem", "valid.txt"])
        .fails_with_code(1)
        .stdout_is("one two\n")
        .stderr_contains("fmt: error reading '/proc/self/mem'");
}

#[test]
fn test_fmt_invalid_goal() {
    for param in ["-g", "--goal"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "invalid"])
            .fails_with_code(1)
            // GNU complains about "invalid width", which is confusing.
            // We intentionally deviate from GNU, and show a more helpful message:
            .stderr_contains("invalid goal: 'invalid'");
    }
}

#[test]
fn test_fmt_invalid_goal_override() {
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-g", "apple", "-g", "74"])
        .succeeds()
        .stdout_is("this is a file with one word per line\n");
}

#[test]
fn test_fmt_invalid_goal_width_priority() {
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-g", "apple", "-w", "banana"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("fmt: invalid width: 'banana'\n");
    new_ucmd!()
        .args(&["one-word-per-line.txt", "-w", "banana", "-g", "apple"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("fmt: invalid width: 'banana'\n");
}

#[test]
fn test_fmt_set_goal_not_contain_width() {
    for param in ["-g", "--goal"] {
        new_ucmd!()
            .args(&["one-word-per-line.txt", param, "74"])
            .succeeds()
            .stdout_is("this is a file with one word per line\n");
    }
}

#[test]
fn split_does_not_reflow() {
    for arg in ["-s", "-ss", "--split-only"] {
        new_ucmd!()
            .arg("one-word-per-line.txt")
            .arg(arg)
            .succeeds()
            .stdout_is_fixture("one-word-per-line.txt");
    }
}

#[test]
fn prefix_minus() {
    for prefix_args in [
        vec!["-p-"],
        vec!["-p", "-"],
        vec!["--prefix=-"],
        vec!["--prefix", "-"],
        vec!["--pref=-"],
        vec!["--pref", "-"],
        // Test self-overriding:
        vec!["--prefix==", "--prefix=-"],
    ] {
        new_ucmd!()
            .args(&prefix_args)
            .arg("prefixed-one-word-per-line.txt")
            .succeeds()
            .stdout_is_fixture("prefixed-one-word-per-line_p-.txt");
    }
}

#[test]
fn prefix_equal() {
    for prefix_args in [
        vec!["-p="],
        vec!["-up="],
        vec!["-p", "="],
        vec!["--prefix=="],
        vec!["--prefix", "="],
        vec!["--pref=="],
        vec!["--pref", "="],
        // Test self-overriding:
        vec!["--prefix=-", "--prefix=="],
        vec!["-p-", "-p="],
    ] {
        new_ucmd!()
            .args(&prefix_args)
            .arg("prefixed-one-word-per-line.txt")
            .succeeds()
            .stdout_is_fixture("prefixed-one-word-per-line_p=.txt");
    }
}

#[test]
fn prefix_equal_skip_prefix_equal_two() {
    for prefix_args in [
        vec!["--prefix==", "-P=2"],
        vec!["-p=", "-uP=2"],
        vec!["--prefix==", "-P", "=2"],
        vec!["--prefix==", "--skip-prefix==2"],
        vec!["--prefix==", "--skip-prefix", "=2"],
        vec!["--prefix==", "--skip-pref==2"],
        vec!["--prefix==", "--skip-pref", "=2"],
        // Test self-overriding:
        vec!["--prefix==", "--skip-pref", "asdf", "-P", "=2"],
        vec!["-p=", "-Pignored", "-P=2"],
    ] {
        new_ucmd!()
            .args(&prefix_args)
            .arg("prefixed-one-word-per-line.txt")
            .succeeds()
            .stdout_is_fixture("prefixed-one-word-per-line_p=_P=2.txt");
    }
}

#[test]
fn prefix_with_multiple_equals() {
    for prefix_args in [vec!["-p=="], vec!["-up=="], vec!["--prefix==="]] {
        new_ucmd!()
            .args(&prefix_args)
            .pipe_in("=unchanged\n==one\n==two\n")
            .succeeds()
            .stdout_only("=unchanged\n==one two\n");
    }
}

#[test]
fn prefix_containing_short_option_spelling() {
    for prefix_args in [vec!["-p-p="], vec!["--prefix=-p="], vec!["-qp-p="]] {
        new_ucmd!()
            .args(&prefix_args)
            .pipe_in("-p=one\n-p=two\n")
            .succeeds()
            .stdout_only("-p=one two\n");
    }
}

#[test]
fn prefix_option_spelling_after_terminator_is_a_file() {
    let (at, mut cmd) = uutests::at_and_ucmd!();
    at.write("-p=", "one\ntwo\n");
    cmd.args(&["--", "-p="]).succeeds().stdout_only("one two\n");
}

#[test]
fn prefix_ignores_leading_whitespace_without_exact_prefix() {
    for prefix_args in [vec!["-p", "> "], vec!["--prefix", "> "]] {
        new_ucmd!()
            .args(&prefix_args)
            .pipe_in("  > alpha\n  > beta\n")
            .succeeds()
            .stdout_only("  > alpha beta\n");
    }
}

#[test]
fn exact_prefix_requires_the_prefix_to_start_the_line() {
    for prefix_args in [
        vec!["-x", "-p", "> "],
        vec!["--exact-prefix", "--prefix", "> "],
    ] {
        new_ucmd!()
            .args(&prefix_args)
            .pipe_in("  > alpha\n  > beta\n")
            .succeeds()
            .stdout_only("  > alpha\n  > beta\n");
    }
}

#[test]
fn skip_prefix_ignores_leading_whitespace_without_exact_skip_prefix() {
    for prefix_args in [vec!["-P", "#"], vec!["--skip-prefix", "#"]] {
        new_ucmd!()
            .args(&prefix_args)
            .pipe_in("  # note\n  # more\n")
            .succeeds()
            .stdout_only("  # note\n  # more\n");
    }
}

#[test]
fn exact_skip_prefix_requires_the_prefix_to_start_the_line() {
    for prefix_args in [
        vec!["-X", "-P", "#"],
        vec!["--exact-skip-prefix", "--skip-prefix", "#"],
    ] {
        new_ucmd!()
            .args(&prefix_args)
            .pipe_in("  # note\n  # more\n")
            .succeeds()
            .stdout_only("  # note # more\n");
    }
}

#[test]
fn test_fmt_unicode_whitespace_handling() {
    // Character classification fix: Test that Unicode whitespace characters like non-breaking space
    // are NOT treated as whitespace by fmt, maintaining GNU fmt compatibility.
    // GNU fmt only recognizes ASCII whitespace (space, tab, newline, etc.) and excludes
    // Unicode whitespace characters to ensure consistent formatting behavior.
    // This prevents regression of the character classification fix
    let non_breaking_space = "\u{00A0}"; // U+00A0 NO-BREAK SPACE
    let figure_space = "\u{2007}"; // U+2007 FIGURE SPACE
    let narrow_no_break_space = "\u{202F}"; // U+202F NARROW NO-BREAK SPACE

    // When fmt splits on width=1, these characters should NOT cause line breaks
    // because they should not be considered whitespace
    for (name, char) in [
        ("non-breaking space", non_breaking_space),
        ("figure space", figure_space),
        ("narrow no-break space", narrow_no_break_space),
        ("word joiner", "\u{2060}"),
        ("cyrillic kha", "\u{0445}"),
    ] {
        let input = format!("={char}=");
        let result = new_ucmd!()
            .args(&["-s", "-w1"])
            .pipe_in(input.as_bytes())
            .succeeds();

        // Should be 1 line since the Unicode char is not treated as whitespace
        assert_eq!(
            result.stdout_str().lines().count(),
            1,
            "Failed for {name}: Unicode character should not be treated as whitespace"
        );
    }
}

#[rstest]
#[case::crlf(&[], "a b\r\nc d\r\n", "a b\r c d\r\n")]
#[case::crlf_split_only(&["-s"], "a b\r\nc d\r\n", "a b\r\nc d\r\n")]
#[case::cr_line_is_not_blank(&[], "a\n\r\nb\n", "a \r b\n")]
#[case::cr_vt_ff_end_a_word(&["-w1"], "a\rb\x0Bc\x0Cd e\n", "a\n\rb\n\x0Bc\n\x0Cd\ne\n")]
fn test_fmt_keeps_cr_vt_ff(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_fmt_knuth_plass_line_breaking() {
    // Line breaking algorithm improvements: Test the enhanced Knuth-Plass optimal line breaking
    // algorithm that better handles sentence boundaries, word positioning constraints,
    // and produces more natural line breaks for complex text formatting.
    // This prevents regression of the line breaking algorithm improvements
    let input = "@command{fmt} prefers breaking lines at the end of a sentence, and tries to\n\
                avoid line breaks after the first word of a sentence or before the last word\n\
                of a sentence.  A @dfn{sentence break} is defined as either the end of a\n\
                paragraph or a word ending in any of @samp{.?!}, followed by two spaces or end\n\
                of line, ignoring any intervening parentheses or quotes.  Like @TeX{},\n\
                @command{fmt} reads entire ''paragraphs'' before choosing line breaks; the\n\
                algorithm is a variant of that given by\n\
                Donald E. Knuth and Michael F. Plass\n\
                in ''Breaking Paragraphs Into Lines'',\n\
                @cite{Software---Practice & Experience}\n\
                @b{11}, 11 (November 1981), 1119--1184.";

    let expected = "@command{fmt} prefers breaking lines at the end of a sentence,\n\
                   and tries to avoid line breaks after the first word of a sentence\n\
                   or before the last word of a sentence.  A @dfn{sentence break}\n\
                   is defined as either the end of a paragraph or a word ending\n\
                   in any of @samp{.?!}, followed by two spaces or end of line,\n\
                   ignoring any intervening parentheses or quotes.  Like @TeX{},\n\
                   @command{fmt} reads entire ''paragraphs'' before choosing line\n\
                   breaks; the algorithm is a variant of that given by Donald\n\
                   E. Knuth and Michael F. Plass in ''Breaking Paragraphs Into\n\
                   Lines'', @cite{Software---Practice & Experience} @b{11}, 11\n\
                   (November 1981), 1119--1184.\n";

    new_ucmd!()
        .args(&["-g", "60", "-w", "72"])
        .pipe_in(input)
        .succeeds()
        .stdout_is(expected);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_fmt_non_utf8_paths() {
    use uutests::at_and_ucmd;

    let (at, mut ucmd) = at_and_ucmd!();
    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);

    std::fs::write(at.plus(&filename), b"hello world this is a test").unwrap();

    ucmd.arg(&filename).succeeds();
}

#[test]
fn fmt_reflow_unicode() {
    new_ucmd!()
        .args(&["-w", "4"])
        .pipe_in("漢字漢字 💐 日本語の文字\n")
        .succeeds()
        .stdout_is("漢字漢字\n💐\n日本語の文字\n");
}

#[test]
fn test_fmt_invalid_utf8() {
    // Regression test for handling invalid UTF-8 input (e.g. ISO-8859-1)
    // fmt should not drop lines with invalid UTF-8.
    // \xA0 is non-breaking space in ISO-8859-1, but invalid in UTF-8.
    // We expect GNU-compatible passthrough of the raw byte, not lossy replacement.
    let input = b"=\xA0=";
    new_ucmd!()
        .args(&["-s", "-w1"])
        .pipe_in(input)
        .succeeds()
        .stdout_is_bytes(b"=\xA0=\n");
}

#[test]
fn test_fmt_width_multiplication_overflow() {
    new_ucmd!()
        .args(&["-w", "267672676527678256"])
        .fails_with_code(1)
        .stderr_is("fmt: invalid width: '267672676527678256'\n");
}

#[test]
fn test_fmt_goal_only_defaults_width_to_goal_plus_ten() {
    // GNU defaults the width to goal + 10 when only --goal is given, so `-g G`
    // has to lay a paragraph out exactly as `-w G+10 -g G` does.
    for goal in [5, 10, 20, 30, 50, 65] {
        let widened = new_ucmd!()
            .args(&[
                "one-word-per-line.txt",
                "-w",
                &(goal + 10).to_string(),
                "-g",
                &goal.to_string(),
            ])
            .succeeds()
            .stdout_move_str();

        new_ucmd!()
            .args(&["one-word-per-line.txt", "-g", &goal.to_string()])
            .succeeds()
            .stdout_is(&widened);
    }

    // The whole 37-column paragraph therefore fits on one line at goal 30.
    new_ucmd!()
        .args(&["one-word-per-line.txt", "--goal", "30"])
        .succeeds()
        .stdout_is("this is a file with one word per line\n");
}

#[test]
fn test_fmt_prefix_copies_unprefixed_last_line_without_adding_newline() {
    for (input, expected) in [
        ("x", "x"),
        ("  x", "  x"),
        ("a\nmixed", "a\nmixed"),
        // a line with the prefix is reformatted and gets its newline
        ("# hi", "# hi\n"),
        ("x\n# hi", "x\n# hi\n"),
        ("x\n#", "x\n#\n"),
    ] {
        for args in [vec!["-p", "#"], vec!["-s", "-p", "#"]] {
            new_ucmd!()
                .args(&args)
                .pipe_in(input)
                .succeeds()
                .stdout_only(expected);
        }
    }
}

#[test]
fn test_fmt_prefix_starting_with_hyphen() {
    for (prefix, input, expected) in [
        ("--", "-- a\n-- b\n", "-- a b\n"),
        ("-x", "-x a\n-x b\n", "-x a b\n"),
        ("---", "--- a\n--- b\n", "--- a b\n"),
        ("-x", "-- a\n-- b\n", "-- a\n-- b\n"),
    ] {
        new_ucmd!()
            .args(&["-p", prefix])
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_fmt_prefix_unprefixed_last_line_runs_into_next_file() {
    use uutests::at_and_ucmd;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f1", "a\nmixed");
    at.write("f2", "hello\n");
    ucmd.args(&["-p", "#", "f1", "f2"])
        .succeeds()
        .stdout_only("a\nmixedhello\n");
}

#[test]
fn test_fmt_anti_prefix_keeps_missing_final_newline() {
    for (args, input, expected) in [
        (vec!["-P", "#"], "a\n#x", "a\n#x"),
        (vec!["-P", "#"], "a\n#x\n", "a\n#x\n"),
        (vec!["-P", "#"], "#x\na\n", "#x\na\n"),
        (vec!["--skip-prefix", "#"], "a\n  #x", "a\n  #x"),
        (vec!["-p", ">", "-P", ">#"], "> a\n>#x", "> a\n>#x"),
        // a line that is reformatted gets its newline
        (vec!["-P", "#"], "a\nb", "a b\n"),
    ] {
        new_ucmd!()
            .args(&args)
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_fmt_width_is_a_hard_maximum() {
    // when no active break can take the next word, it must move to the next
    // line instead of overflowing WIDTH
    new_ucmd!()
        .args(&["-w", "20"])
        .pipe_in("    at a narrow width x y\n")
        .succeeds()
        .stdout_only("    at a narrow\n    width x y\n");
    new_ucmd!()
        .args(&["-w", "20"])
        .pipe_in("    indented text that is long enough to wrap at a narrow width\n")
        .succeeds()
        .stdout_only(
            "    indented text\n    that is long\n    enough to wrap\n    at a narrow\n    width\n",
        );
}

#[test]
fn test_fmt_first_word_ending_a_sentence() {
    // A first word that ends a sentence at the end of its line gets two
    // spaces after it, like any later word.
    for (args, input, expected) in [
        (&[][..], "Hello.\nWorld.\n", "Hello.  World.\n"),
        (&["-u"], "Why?\nnot\n", "Why?  not\n"),
        // --quick takes the greedy path
        (&["-q"], "Hello!\nWorld.\n", "Hello!  World.\n"),
        (&[], "A.\nB.\nC.\n", "A.  B.  C.\n"),
        (&["-p", "x"], "x Hello.\nx World.\n", "x Hello.  World.\n"),
    ] {
        new_ucmd!()
            .args(args)
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_fmt_tagged_one_line_paragraph_indent() {
    for (args, input, expected) in [
        (
            vec!["-t", "-w10"],
            "ab cd ef gh ij kl mn\n",
            "ab cd ef\n   gh ij\n   kl mn\n",
        ),
        (
            vec!["-t", "-w10"],
            "  ab cd ef gh ij kl mn\n",
            "  ab cd\nef gh ij\nkl mn\n",
        ),
        (
            vec!["-t", "-w10", "-p", "#"],
            "#ab cd ef gh ij kl mn\n",
            "#ab cd\n#ef gh ij\n#kl mn\n",
        ),
        // the space ending the prefix is not printed, so it takes no width
        (
            vec!["-t", "-w12", "-p", "# "],
            "# ab cd ef gh ij kl mn\n",
            "# ab cd ef\n#gh ij kl mn\n",
        ),
        // a second line sets the indent
        (
            vec!["-t", "-w10"],
            "ab cd ef gh\n  ij kl mn op qr\n",
            "ab cd ef\n  gh ij kl\n  mn op qr\n",
        ),
    ] {
        new_ucmd!()
            .args(&args)
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_fmt_balances_lines_before_a_lone_last_word() {
    for (width, input, expected) in [
        (
            "20",
            "The quick brown fox jumps over the lazy dog.\n",
            "The quick brown\nfox jumps over the\nlazy dog.\n",
        ),
        (
            "15",
            "one two three four five six seven\n",
            "one two three\nfour five\nsix seven\n",
        ),
        ("10", "aaa bbb ccc ddd eee\n", "aaa\nbbb ccc\nddd eee\n"),
        // already balanced, must stay as is
        ("8", "aa bb cc dd ee\n", "aa bb cc\ndd ee\n"),
        (
            "10",
            "aaa bbb ccc ddd eee fff\n",
            "aaa bbb\nccc ddd\neee fff\n",
        ),
        (
            "25",
            "The quick brown fox jumps over the lazy dog.\n",
            "The quick brown fox jumps\nover the lazy dog.\n",
        ),
    ] {
        new_ucmd!()
            .args(&["-w", width])
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_fmt_tab_between_words_keeps_input_width() {
    for (args, input, expected) in [
        (vec!["-c"], "hello\nworld\tbye\n", "hello world   bye\n"),
        (vec!["-c"], "a\tb\n\tc\td\n", "a\tb c\t  d\n"),
        (vec![], "a\tb\na\tc\n", "a\tb a\t  c\n"),
        (vec!["-q"], "a\tb\na\tc\n", "a\tb a\t  c\n"),
        (vec![], "aaaaaaaaaaa\na\t\tb\n", "aaaaaaaaaaa a\t\t    b\n"),
        (vec![], "a  \t  b\n", "a\t  b\n"),
        (vec!["-s"], "x \tb\n", "x\tb\n"),
        (vec!["-t"], "aaaaaaaaaa\n  b\tc\n", "aaaaaaaaaa b\t c\n"),
        // a lone tab that would only advance one column is written as a space
        (
            vec![],
            "aaaaaaaaaaaaa\na \tb\n",
            "aaaaaaaaaaaaa a       b\n",
        ),
        (
            vec![],
            "aaaaaaaaaaaaa\na\t\t\tb\n",
            "aaaaaaaaaaaaa a\t\t\t      b\n",
        ),
        (vec!["-w10"], "aaaaaaa bbbbbbb\tc\n", "aaaaaaa\nbbbbbbb c\n"),
        (vec!["-w10"], "aaaaaaa b\tc\n", "aaaaaaa\nb\tc\n"),
        (vec!["-p", ">"], "> a\tb\n> c\td\n", "> a\tb c\td\n"),
        (vec!["-u"], "a\tb\nc\td\n", "a b c d\n"),
    ] {
        new_ucmd!()
            .args(&args)
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_fmt_default_width_sentence_end_mid_paragraph() {
    // Only the last word of the paragraph is kept off a line of its own. A
    // sentence that ends mid-paragraph may start a line, as in GNU fmt.
    new_ucmd!()
        .pipe_in(
            "The coreutils should be very reliable.  This means that we should never panic.  \
             Therefore, you should avoid using unwrap and expect in the code.  \
             Sometimes the use of unreachable can be justified with a comment.\n",
        )
        .succeeds()
        .stdout_only(
            "The coreutils should be very reliable.  This means that we should never\n\
             panic.  Therefore, you should avoid using unwrap and expect in the code.\n\
             Sometimes the use of unreachable can be justified with a comment.\n",
        );
}

#[rstest]
#[case::ordinary(&[], "\talpha\n        beta\n", "\talpha beta\n")]
#[case::crown(&["-c"], "alpha\n\tbeta\n        gamma\n", "alpha beta gamma\n")]
#[case::tagged_equal(&["-t"], "\talpha\n        beta\n", "\talpha\n\tbeta\n")]
#[case::tagged_body(&["-t"], "alpha\n\tbeta\n        gamma\n", "alpha beta gamma\n")]
#[case::different_columns(&[], "\talpha\n       beta\n", "\talpha\n       beta\n")]
#[case::spaces_first(&[], "        alpha\n\tb\n", "\talpha b\n")]
#[case::mixed(&[], "  \talpha\n        beta\n", "\talpha beta\n")]
#[case::prefix(&["-p", ">"], "\t> one\n        > two\n", "\t> one two\n")]
#[case::after_prefix(&["-p", ">"], ">       a\n>\tb\n", ">\ta b\n")]
#[case::split_only(&["-s"], "\talpha\n        beta\n", "\talpha\n\tbeta\n")]
#[case::split_spaces_first(&["-s"], "        alpha\n\tbeta\n", "\talpha\n\tbeta\n")]
#[case::wrap(&["-w15"], "        alpha\n\tbeta\n", "\talpha\n\tbeta\n")]
#[case::spaces_only(&[], "        alpha\n        beta\n", "        alpha beta\n")]
#[case::no_final_newline(&[], "        é\n\tz", "\té z\n")]
#[case::later_paragraph(&[], "a\tb\n\n        c\n", "a\tb\n\n\tc\n")]
#[case::tab_width(&["-T4"], "\talpha\n    beta\n", "\talpha beta\n")]
fn test_fmt_paragraph_indentation_columns(
    #[case] args: &[&str],
    #[case] input: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[cfg(all(unix, not(wasi_runner)))]
#[test]
fn test_fmt_prefix_non_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    new_ucmd!()
        .arg("-p")
        .arg(OsStr::from_bytes(b"\xff"))
        .pipe_in(b"\xff a\n\xff b\n".as_slice())
        .succeeds()
        .stdout_only_bytes(b"\xff a b\n");
}

#[test]
fn test_fmt_line_limit_boundaries_raw_output() {
    let mut lf_input = vec![b'a'; FMT_TEST_LINE_LIMIT];
    lf_input.extend_from_slice(b"\nb\n");
    let lf_expected = lf_input.clone();

    let mut crlf_input = vec![b'a'; FMT_TEST_LINE_LIMIT - 1];
    crlf_input.extend_from_slice(b"\r\nb\n");
    let mut crlf_expected = vec![b'a'; FMT_TEST_LINE_LIMIT - 1];
    crlf_expected.extend_from_slice(b"\n\r\nb\n");

    for (input, expected) in [(lf_input, lf_expected), (crlf_input, crlf_expected)] {
        for split_only in [false, true] {
            let mut command = new_ucmd!();
            if split_only {
                command.arg("-s");
            }
            command
                .pipe_in(input.clone())
                .succeeds()
                .stdout_is_bytes(expected.clone());
        }
    }
}

#[test]
fn test_fmt_line_limit_preserves_utf8_characters() {
    for character in ["é", "あ", "😀"] {
        for trailing_bytes in 1..character.len() {
            let mut input = vec![b'a'; FMT_TEST_LINE_LIMIT - trailing_bytes];
            input.extend_from_slice(character.as_bytes());
            input.push(b'\n');
            let mut expected = vec![b'a'; FMT_TEST_LINE_LIMIT - trailing_bytes];
            expected.push(b'\n');
            expected.extend_from_slice(character.as_bytes());
            expected.push(b'\n');
            for args in [vec![], vec!["-s"]] {
                new_ucmd!()
                    .args(&args)
                    .pipe_in(input.clone())
                    .succeeds()
                    .stdout_is_bytes(&expected);
            }
        }
    }
}

#[test]
fn test_fmt_line_limit_preserves_unformatted_lines() {
    for args in [vec!["-p", "X"], vec!["-P", "a"]] {
        for length in [
            FMT_TEST_LINE_LIMIT - 1,
            FMT_TEST_LINE_LIMIT,
            FMT_TEST_LINE_LIMIT + 1,
            2 * FMT_TEST_LINE_LIMIT,
        ] {
            for ending in [b"\n".as_slice(), b"\r\n", b""] {
                let mut input = vec![b'a'; length];
                // This prefix inside the same logical line must not change its mode.
                input.extend_from_slice(b"X b   c");
                input.extend_from_slice(ending);
                let mut expected = input.clone();
                if !ending.is_empty() {
                    input.extend_from_slice(b"next\n");
                    expected.extend_from_slice(b"next\n");
                }
                new_ucmd!()
                    .args(&args)
                    .pipe_in(input)
                    .succeeds()
                    .stdout_is_bytes(expected);
            }
        }
    }
}

#[test]
fn test_fmt_line_limit_unformatted_exact_boundary() {
    for length in [
        FMT_TEST_LINE_LIMIT - 1,
        FMT_TEST_LINE_LIMIT,
        FMT_TEST_LINE_LIMIT + 1,
        2 * FMT_TEST_LINE_LIMIT,
    ] {
        for ending in [b"\n".as_slice(), b"\r\n", b""] {
            let mut input = vec![b'a'; length];
            input.extend_from_slice(ending);
            let expected = input.clone();
            new_ucmd!()
                .args(&["-p", "X"])
                .pipe_in(input)
                .succeeds()
                .stdout_is_bytes(expected);
        }
    }
}

#[test]
fn test_fmt_line_limit_keeps_matching_prefix_mode() {
    for args in [vec!["-p", "X", "-u"], vec!["-P", "Y", "-u"]] {
        let mut input = b"X".to_vec();
        input.extend(vec![b'a'; FMT_TEST_LINE_LIMIT - 1]);
        input.extend_from_slice(b"Y b   c\n");
        let mut expected = input[..FMT_TEST_LINE_LIMIT].to_vec();
        expected.extend_from_slice(b"\nY b c\n");
        new_ucmd!()
            .args(&args)
            .pipe_in(input)
            .succeeds()
            .stdout_is_bytes(expected);
    }
}

#[rstest::rstest]
#[case::missing_prefix(&["-p", "X", "-u"])]
#[case::skip_prefix(&["-P", "Y", "-u"])]
#[case::both_prefixes(&["-p", "X", "-P", "Y", "-u"])]
fn test_fmt_line_limit_preserves_leading_whitespace(#[case] args: &[&str]) {
    for length in [
        FMT_TEST_LINE_LIMIT,
        FMT_TEST_LINE_LIMIT + 1,
        2 * FMT_TEST_LINE_LIMIT,
    ] {
        for whitespace in [b" ".as_slice(), b"\t "] {
            for ending in [b"\n".as_slice(), b"\r\n", b""] {
                let mut input: Vec<_> = whitespace.iter().copied().cycle().take(length).collect();
                input.extend_from_slice(b"Y b   c");
                input.extend_from_slice(ending);
                let mut expected = input.clone();
                if !ending.is_empty() {
                    input.extend_from_slice(b"X a   b\n");
                    expected.extend_from_slice(b"X a b\n");
                }
                new_ucmd!()
                    .args(args)
                    .pipe_in(input)
                    .succeeds()
                    .stdout_is_bytes(expected);
            }
        }
    }
}

#[rstest::rstest]
#[case::both_prefixes(&["-p", "X", "-P", "X", "-u"])]
#[case::exact_skip_prefix(&["-p", "X", "-P", "X", "-X", "-s", "-u"])]
fn test_fmt_line_limit_checks_skip_prefix_after_prefix_only_chunk(#[case] args: &[&str]) {
    for length in [
        FMT_TEST_LINE_LIMIT - 1,
        FMT_TEST_LINE_LIMIT,
        2 * FMT_TEST_LINE_LIMIT,
    ] {
        for ending in [b"\n".as_slice(), b"\r\n", b""] {
            let mut input = b"X".to_vec();
            input.extend(std::iter::repeat_n(b' ', length));
            input.extend_from_slice(b"b   c");
            input.extend_from_slice(ending);
            let expected = input.clone();
            new_ucmd!()
                .args(args)
                .pipe_in(input)
                .succeeds()
                .stdout_is_bytes(expected);
        }
    }
}
