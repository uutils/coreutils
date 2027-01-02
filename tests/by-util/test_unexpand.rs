// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore contenta edgecase behaviour tcaf

use rstest::rstest;
use uutests::{at_and_ucmd, new_ucmd};

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_bare_dash_reads_stdin_in_file_list() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("file", "file\n");

    ucmd.args(&["-", "file"])
        .pipe_in("stdin\n")
        .succeeds()
        .stdout_is("stdin\nfile\n");
}

#[test]
fn test_bare_dash_does_not_force_first_only() {
    new_ucmd!()
        .args(&["-t", "3", "-"])
        .pipe_in("a  b\n")
        .succeeds()
        .stdout_is("a\tb\n");
}

#[test]
fn test_first_only_with_bare_stdin_operand() {
    new_ucmd!()
        .args(&["--first-only", "-"])
        .pipe_in("        A     B\n")
        .succeeds()
        .stdout_is("\tA     B\n");
}

#[rstest]
#[case::unexpand_init_0(&["-t4"], " 1\n  2\n   3\n    4\n", " 1\n  2\n   3\n\t4\n")]
#[case::unexpand_init_1(&["-t4"], "     5\n      6\n       7\n        8\n", "\t 5\n\t  6\n\t   7\n\t\t8\n")]
#[case::unexpand_init_list_0(&["-t2,4"], " 1\n  2\n   3\n    4\n", " 1\n\t2\n\t 3\n\t\t4\n")]
#[case::unexpand_flag_a_0(&["--"], "e     E\nf      F\ng       G\nh        H\n", "e     E\nf      F\ng       G\nh        H\n")]
#[case::unexpand_flag_a_1(&["-a"], "e     E\nf      F\ng       G\nh        H\n", "e     E\nf      F\ng\tG\nh\t H\n")]
#[case::unexpand_flag_a_2(&["-t8"], "e     E\nf      F\ng       G\nh        H\n", "e     E\nf      F\ng\tG\nh\t H\n")]
#[case::unexpand_first_only_0(&["-t3"], "        A     B", "\t\t  A\t  B")]
#[case::unexpand_first_only_1(&["-t3", "--first-only"], "        A     B", "\t\t  A     B")]
#[case::unexpand_first_only_2(&["-t3", "-f"], "        A     B", "\t\t  A     B")]
#[case::unexpand_first_only_3(&["-f", "-t8"], "        A     B", "\tA     B")]
#[case::unexpand_spaces_after_fields(&["-a"], "   \t        A B C D             A\t\n", "\t\tA B C D\t\t    A\t\n")]
#[case::tabs_shortcut(&["-3"], "   a   b", "\ta   b")]
#[case::comma_separated_tabs_shortcut(&["-a", "-3,9"], "a  b     c", "a\tb\tc")]
fn test_unexpand_stdin(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn unexpand_init_list_1() {
    // Once the list is exhausted, spaces are not converted anymore
    new_ucmd!()
        .args(&["-t2,4"])
        .pipe_in("     5\n      6\n       7\n        8\n")
        .succeeds()
        .stdout_is("\t\t 5\n\t\t  6\n\t\t   7\n\t\t    8\n");
}

#[test]
fn unexpand_trailing_space_0() {
    // evil
    // Individual spaces before fields starting with non blanks should not be
    // converted, unless they are at the beginning of the line.
    new_ucmd!()
        .args(&["-t4"])
        .pipe_in("123 \t1\n123 1\n123 \n123 ")
        .succeeds()
        .stdout_is("123\t\t1\n123 1\n123 \n123 ");
}

#[test]
fn unexpand_trailing_space_1() {
    // super evil
    new_ucmd!()
        .args(&["-t1"])
        .pipe_in(" abc d e  f  g ")
        .succeeds()
        .stdout_is("\tabc d e\t\tf\t\tg ");
}

#[test]
fn unexpand_spaces_follow_tabs_0() {
    // The two first spaces can be included into the first tab.
    new_ucmd!()
        .pipe_in("  \t\t   A")
        .succeeds()
        .stdout_is("\t\t   A");
}

#[test]
fn unexpand_spaces_follow_tabs_1() {
    // evil
    // Explanation of what is going on here:
    //      'a' -> 'a'          // first tabstop (1)
    //    ' \t' -> '\t'         // second tabstop (4)
    //      ' ' -> '\t'         // third tabstop (5)
    // '  B \t' -> '  B \t'     // after the list is exhausted, nothing must change
    new_ucmd!()
        .args(&["-t1,4,5"])
        .pipe_in("a \t   B \t")
        .succeeds()
        .stdout_is("a\t\t  B \t");
}

#[test]
fn unexpand_leading_spaces_before_multibyte() {
    // Leading whitespace is converted even in the default (UTF-8) mode, and the
    // multibyte tail is copied verbatim.
    new_ucmd!()
        .pipe_in("        caf\u{e9}\n")
        .succeeds()
        .stdout_is("\tcaf\u{e9}\n");
}

#[test]
fn unexpand_deep_indent_stops_at_last_tabstop() {
    // With several tab stops, conversion stops past the last one: the extra
    // leading spaces beyond column 4 stay as spaces.
    new_ucmd!()
        .args(&["-t", "2,4"])
        .pipe_in("            x\n")
        .succeeds()
        .stdout_is("\t\t        x\n");
}

#[test]
fn unexpand_wide_char_width_before_tab() {
    // A 3-byte, double-width character advances the column by two, so the
    // following tab lands on the next tab stop.
    new_ucmd!()
        .args(&["-a", "-t", "4"])
        .pipe_in("   \u{3000}X\ty\n")
        .succeeds()
        .stdout_is("   \u{3000}X\ty\n");
}

#[test]
fn unexpand_ideographic_space_absorbed_into_tab() {
    // U+3000 is a width-2 blank: a run of them that reaches a tab stop is
    // converted to a tab, just like a run of ASCII spaces.
    new_ucmd!()
        .arg("-a")
        .pipe_in("\u{3000}\u{3000}\u{3000}\u{3000}Z\n")
        .succeeds()
        .stdout_is("\tZ\n");
}

#[test]
fn unexpand_ideographic_space_preserved_when_not_converted() {
    // A blank run that does not reach a tab stop is emitted verbatim, so the
    // multibyte blank keeps its original bytes rather than becoming spaces.
    new_ucmd!()
        .arg("-a")
        .pipe_in("a\u{3000}b\n")
        .succeeds()
        .stdout_is("a\u{3000}b\n");
}

#[test]
fn unexpand_single_ideographic_space_before_tab_stop() {
    // A single blank before a tab stop is kept, even when it is two columns
    // wide. A longer run ending at the same tab stop is still converted.
    for (input, expected) in [
        ("xxxxxx\u{3000}|\n", "xxxxxx\u{3000}|\n"),
        ("xxxx\u{3000}\u{3000}|\n", "xxxx\t|\n"),
        ("xxxxx \u{3000}|\n", "xxxxx\t|\n"),
    ] {
        new_ucmd!()
            .arg("-a")
            .pipe_in(input)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn unexpand_read_from_file() {
    new_ucmd!().arg("with_spaces.txt").arg("-t4").succeeds();
}

#[test]
fn unexpand_read_from_two_file() {
    new_ucmd!()
        .arg("with_spaces.txt")
        .arg("with_spaces.txt")
        .arg("-t4")
        .succeeds();
}

#[test]
fn test_tabs_shortcut_combined_with_all_arg() {
    fn run_cmd(all_arg: &str) {
        new_ucmd!()
            .args(&[all_arg, "-3"])
            .pipe_in("a  b  c")
            .succeeds()
            .stdout_is("a\tb\tc");
    }

    let all_args = vec!["-a", "--all"];

    for arg in all_args {
        run_cmd(arg);
    }
}

#[test]
fn test_blank_separated_tabs() {
    // GNU accepts a space or a tab as a tab-list separator, just like a comma.
    for sep in [" ", "\t"] {
        new_ucmd!()
            .args(&["-a", "-t", &format!("3{sep}9")])
            .pipe_in("a  b     c")
            .succeeds()
            .stdout_is("a\tb\tc");
    }
}

#[test]
fn test_tabs_cannot_be_zero() {
    new_ucmd!()
        .arg("--tabs=0")
        .fails()
        .stderr_contains("tab size cannot be 0");
}

#[test]
fn test_tabs_must_be_ascending() {
    new_ucmd!()
        .arg("--tabs=1,1")
        .fails()
        .stderr_contains("tab sizes must be ascending");
}

#[test]
fn test_tabs_with_invalid_chars() {
    new_ucmd!()
        .arg("--tabs=x")
        .fails()
        .stderr_contains("tab size contains invalid character(s): 'x'");
    new_ucmd!()
        .arg("--tabs=1x2")
        .fails()
        .stderr_contains("tab size contains invalid character(s): 'x2'");
}

#[test]
fn test_tabs_shortcut_with_too_large_size() {
    let arg = format!("-{}", u128::MAX);
    let expected_error = "tab stop is too large";

    new_ucmd!().arg(arg).fails().stderr_contains(expected_error);
}

#[test]
fn test_extended_tabstop_increment_overflow() {
    // `--tabs=N,+M` with N near usize::MAX must be rejected, not overflow the N+M stop.
    let arg = format!("--tabs={},+1", usize::MAX);
    new_ucmd!()
        .arg(arg)
        .fails()
        .stderr_contains("tab stop is too large");
}

#[test]
fn test_is_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_name = "dir";
    at.mkdir(dir_name);

    ucmd.arg(dir_name)
        .fails()
        .stderr_contains(format!("unexpand: {dir_name}: Is a directory"));
}

#[test]
fn test_multiple_files() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("file", "content");
    at.write("file1", "a        b");

    ucmd.args(&["file", "file1"])
        .succeeds()
        .stdout_is("contenta        b");
}

#[test]
fn test_one_nonexisting_file() {
    new_ucmd!()
        .arg("asdf.txt")
        .fails()
        .stderr_contains("asdf.txt: No such file or directory");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(all(target_os = "linux", not(target_env = "musl")))]
fn test_read_error() {
    new_ucmd!()
        .arg("/proc/self/mem")
        .fails()
        .stderr_contains("unexpand: /proc/self/mem: Input/output error");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_non_utf8_filename() {
    use std::os::unix::ffi::OsStringExt;

    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"        a\n").unwrap();

    ucmd.arg(&filename).succeeds().stdout_is("\ta\n");
}

#[test]
fn unexpand_multibyte_utf8_gnu_compat() {
    // Column position uses display width, not byte count (matches GNU 9.11).
    // "1ΔΔΔ5" is 5 columns wide (each Δ is a 2-byte char of display width 1),
    // so the run of 3 spaces reaches tab stop 8 and collapses to a single tab.
    new_ucmd!()
        .args(&["-a"])
        .pipe_in("1ΔΔΔ5   99999\n")
        .succeeds()
        .stdout_is("1ΔΔΔ5\t99999\n");
}

#[test]
fn unexpand_wide_multibyte_char_width() {
    // A 3-byte character of display width 2 must advance the column by 2, not by
    // its byte length. U+FF0D (full-width hyphen, 3 bytes, width 2) at column 0
    // reaches column 2; the following 6 spaces then collapse to one tab at
    // column 8. Regression for the byte-length-as-width bug.
    new_ucmd!()
        .args(&["-a"])
        .pipe_in("\u{FF0D}      X\n")
        .succeeds()
        .stdout_is("\u{FF0D}\tX\n");
}

#[test]
fn test_leading_unicode_blanks_with_final_newline() {
    // Leading multibyte blanks must be converted whether or not the line ends
    // in a newline. Four U+3000 (width 2 each) fill the first tab stop.
    for args in [&[][..], &["--first-only"][..]] {
        for (input, expected) in [
            ("\u{3000}\u{3000}\u{3000}\u{3000}X\n", "\tX\n"),
            ("\u{3000}\u{3000}\u{3000}\u{3000}X", "\tX"),
        ] {
            new_ucmd!()
                .args(args)
                .env("LC_ALL", "en_US.UTF-8")
                .pipe_in(input)
                .succeeds()
                .stdout_is(expected);
        }
    }
}

#[test]
fn test_blanks_ext1() {
    // Test unexpand with extended blank handling (blanks-ext1)
    // ['blanks-ext1', '-t', '3,+6', {IN=> "\t      "}, {OUT=> "\t\t"}],
    new_ucmd!()
        .args(&["-t", "3,+6"])
        .pipe_in("\t      ")
        .succeeds()
        .stdout_is("\t\t");
}

#[test]
fn test_blanks_ext2() {
    // Test unexpand with extended blank handling (blanks-ext2)
    // ['blanks-ext2', '-t', '3,/9', {IN=> "\t      "}, {OUT=> "\t\t"}],
    new_ucmd!()
        .args(&["-t", "3,/9"])
        .pipe_in("\t      ")
        .succeeds()
        .stdout_is("\t\t");
}

#[test]
fn test_tab_specifier_apart_from_its_number() {
    let test_cases = [
        // A specifier without a number sets no tab size
        ("+", "        ", "\t"),
        ("/", "        ", "\t"),
        ("+0", "        ", "\t"),
        ("4,+", "        ", "\t\t"),
        ("4,/", "        ", "\t\t"),
        // A specifier applies to the next number, even in a later item
        ("+,4", "        ", "\t\t"),
        ("+0,4", "        ", "\t\t"),
        ("+/4", "        ", "\t\t"),
        // Tab stops at 2, 6, 10
        ("2,+,4", "          ", "\t\t\t"),
        ("2 + 4", "          ", "\t\t\t"),
        ("2,+0,4", "          ", "\t\t\t"),
        // Tab stops at 2, 4, 8
        ("2,+,/4", "        ", "\t\t\t"),
    ];

    for (tabs, input, expected) in test_cases {
        new_ucmd!()
            .args(&["-t", tabs])
            .pipe_in(input)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_extended_tabstop_syntax() {
    let test_cases = [
        // Standalone /N: tabs at multiples of N
        ("-t /9", "         ", "\t"),            // 9 spaces -> 1 tab
        ("-t /9", "                  ", "\t\t"), // 18 spaces -> 2 tabs
        // Standalone +N: tabs at multiples of N
        ("-t +6", "      ", "\t"),         // 6 spaces -> 1 tab
        ("-t +6", "            ", "\t\t"), // 12 spaces -> 2 tabs
        // 3,/0 and 3,+0 should behave like just 3
        ("-t 3,/0", "          ", "\t\t\t "), // 10 spaces -> 3 tabs + 1 space
        ("-t 3,+0", "          ", "\t\t\t "), // 10 spaces -> 3 tabs + 1 space
        ("-t 3", "          ", "\t\t\t "),    // 10 spaces -> 3 tabs + 1 space
        // 3,/0 with text
        ("-t 3,/0", "   test", "\ttest"), // 3 spaces + text -> 1 tab + text
        // 3,+6 means tab stops at 3, 9, 15, 21, ...
        ("-t 3,+6", "                    ", "\t\t\t     "), // 20 spaces -> 3 tabs + 5 spaces
    ];

    for (args, input, expected) in test_cases {
        new_ucmd!()
            .args(&args.split_whitespace().collect::<Vec<_>>())
            .pipe_in(input)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_buffered_read_edgecase_behaviour() {
    // reads are done in 4096 chunks. Tests edgecase spaces around chunk bounds
    let test_cases = [
        {
            // input has newlines in first chunk and has leading spaces after newline in chunk
            let mut input = vec![b'0'; 180];
            input.push(b'\n');
            input.extend([b' '; 8]);
            input.extend([b'0'; 3897]);
            input.push(b'\n'); // 180 '0' -> 'n' -> 8 spaces -> 3897 '0' -> \n

            let mut expected = vec![b'0'; 180];
            expected.push(b'\n');
            expected.push(b'\t');
            expected.extend([b'0'; 3897]);
            expected.push(b'\n'); // 180 '0' -> 'n' -> 1 tab -> 3897 '0' -> \n
            (input, expected)
        },
        {
            // input has newline after first chunk with leading spaces
            let mut input = vec![b'0'; 4096];
            input.extend("\n        0000\n".as_bytes()); // 4096 '0' -> \n -> 8 spaces -> 4 '0' -> \n

            let mut expected = vec![b'0'; 4096];
            expected.extend("\n\t0000\n".as_bytes()); // 4096 '0' -> \n -> 1 tab -> 4 '0' -> \n
            (input, expected)
        },
        {
            // fixture has newlines in first chunk and has leading spaces after newline in chunk
            let mut input = vec![b'0'; 4095];
            input.extend("\n        0000\n".as_bytes()); // 4095 '0' -> \n -> 8 spaces -> 4 '0' -> \n

            let mut expected = vec![b'0'; 4095];
            expected.extend("\n\t0000\n".as_bytes()); // 4095 '0' -> \n -> 1 tab -> 4 '0' -> \n
            (input, expected)
        },
        {
            // input has trailing spaces in the first chunk (should not be unexpanded) into newline with leading
            // spaces which should be unexpanded
            let mut input = vec![b'0'; 4088];
            input.extend("        \n        0000\n".as_bytes()); // 4088 '0' -> 8 spaces -> \n -> 8 spaces -> 4 '0' -> \n

            let mut expected = vec![b'0'; 4088];
            expected.extend("        \n\t0000\n".as_bytes()); // 4088 '0' -> 8 spaces -> \n -> 8 spaces -> 4 '0' -> \n
            (input, expected)
        },
        {
            // input has a trailing normal chars after new line in first chunk into leading spaces for new
            // chunk (should not be unexpanded)
            let mut input = vec![b'0'; 4087];
            input.extend("\n00000000        \n".as_bytes()); // 4087 '0' -> \n -> 8 '0' -> 8 spaces -> \n

            let mut expected = vec![b'0'; 4087];
            expected.extend("\n00000000        \n".as_bytes()); // 4087 '0' -> \n -> 8 '0' -> 8 spaces -> \n
            (input, expected)
        },
        {
            // input has a trailing blanks after new line in first chunk (should be unexpanded) into leading spaces for new
            // chunk (should be unexpanded)
            let mut input = vec![b'0'; 4087];
            input.extend("\n                \n".as_bytes()); // 4087 '0' -> 16 spaces -> \n

            let mut expected = vec![b'0'; 4087];
            expected.extend("\n\t\t\n".as_bytes()); // 4087 '0' -> 2 tabs -> \n
            (input, expected)
        },
        {
            // input has a trailing blanks after new line in first chunk (should be unexpanded) into leading spaces for new
            // chunk (should be unexpanded) (tests space counting is done over chunk bounds)
            let mut input = vec![b'0'; 4091];
            input.extend("\n        \n".as_bytes()); // 4091 '0' -> 8 spaces -> \n

            let mut expected = vec![b'0'; 4091];
            expected.extend("\n\t\n".as_bytes()); // 4091 '0' -> 1 tab -> \n
            (input, expected)
        },
    ];

    for (input, expected) in test_cases {
        new_ucmd!()
            .pipe_in(input)
            .succeeds()
            .stdout_only(String::from_utf8(expected).unwrap());
    }
}

#[test]
fn test_backspaces_before_last_tab_stop_resume_conversion() {
    // issue #16120: backspaces moving column back below the last tab stop allow conversion
    new_ucmd!()
        .args(&["-t", "3,5"])
        .pipe_in("abcde\x08\x08  X\n")
        .succeeds()
        .stdout_is("abcde\x08\x08\tX\n");
}

// A blank at or past the last tab stop ends conversion for the rest of the
// line, even when backspaces later move the column back before that tab stop.
#[rstest]
#[case::tab_past_last_stop("2,5", "1-\t\t\x08\n", "1-\t\t\x08\n")]
#[case::space_at_last_stop("2,5", "   x  \x08\n", "\t x  \x08\n")]
#[case::spaces_past_last_stop("3,5", "abcd  \x08\x08\x08  X\n", "abcd  \x08\x08\x08  X\n")]
#[case::tab_past_last_stop_then_back("2,5", "1-\t\t\x08\x08\x08   x\n", "1-\t\t\x08\x08\x08   x\n")]
#[case::text_past_last_stop_then_back("3,5", "abcdef\x08\x08\x08  X\n", "abcdef\x08\x08\x08\tX\n")]
#[case::next_line_converts_again(
    "3,5",
    "abcd  \x08\x08\x08  X\nabcd \x08\x08  X\n",
    "abcd  \x08\x08\x08  X\nabcd \x08\x08\tX\n"
)]
fn test_blank_from_last_tab_stop_ends_conversion(
    #[case] tabs: &str,
    #[case] input: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .args(&["-t", tabs])
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

// A line that goes on in the next file keeps its state: once a blank past the
// last tab stop has ended conversion, backspaces in the next file do not
// resume it.
#[rstest]
#[case::backspace("\x08\n", "1-\t\t\x08\n")]
#[case::backspaces_then_spaces("\x08\x08\x08   x\n", "1-\t\t\x08\x08\x08   x\n")]
fn test_blank_from_last_tab_stop_ends_conversion_across_files(
    #[case] second: &str,
    #[case] expected: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("first", "1-\t\t");
    at.write("second", second);
    ucmd.args(&["-t", "2,5", "first", "second"])
        .succeeds()
        .stdout_only(expected);
}

// clap treats a repeated boolean flag as a conflict unless the command
// allows an argument to override itself.
#[rstest]
#[case::all(&["-a"], "\tA\t B\n")]
#[case::all_repeated(&["-a", "-a"], "\tA\t B\n")]
#[case::first_only(&["--first-only"], "\tA        B\n")]
#[case::first_only_repeated(&["--first-only", "--first-only"], "\tA        B\n")]
#[case::first_only_repeated_short_long(&["-f", "--first-only"], "\tA        B\n")]
#[case::no_utf8(&["-U"], "\tA        B\n")]
#[case::no_utf8_repeated(&["-U", "-U"], "\tA        B\n")]
fn test_repeated_flags_are_accepted(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in("        A        B\n")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_nul_has_zero_width() {
    // The NUL takes no column, so the 7 spaces end at column 7, before the
    // tab stop at 8, and stay as they are.
    new_ucmd!()
        .arg("-a")
        .pipe_in("\0       x\n")
        .succeeds()
        .stdout_is("\0       x\n");
    new_ucmd!()
        .arg("-a")
        .pipe_in("\0        x\n")
        .succeeds()
        .stdout_is("\0\tx\n");
}

#[test]
fn test_line_continues_into_next_file() {
    // Neither first file ends in a newline, so its blanks and text continue
    // the line in the next file.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "    ");
    at.write("b", "    x\n");
    ucmd.args(&["a", "b"]).succeeds().stdout_is("\tx\n");

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("c", "abcdef");
    at.write("d", "  x\n");
    ucmd.args(&["-a", "c", "d"])
        .succeeds()
        .stdout_is("abcdef\tx\n");
}

#[test]
fn test_trailing_blanks_of_last_file_are_kept() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "x\n");
    at.write("b", "   ");
    ucmd.args(&["a", "b"]).succeeds().stdout_is("x\n   ");
}

#[test]
fn test_line_continues_past_unreadable_file() {
    // A file that cannot be read does not end the line started before it.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "    ");
    at.mkdir("dir");
    at.write("b", "    x\n");
    ucmd.args(&["a", "dir", "b"])
        .fails()
        .stdout_is("\tx\n")
        .stderr_contains("unexpand: dir: Is a directory");
}

#[cfg(unix)]
#[test]
#[ignore = "a multi-byte char split across reads must count as one column"]
fn test_multibyte_char_split_across_reads() {
    let scene = uutests::util::TestScenario::new(uutests::util_name!());
    scene
        .cmd_shell("(printf '\\303'; sleep 0.3; printf '\\251       z\\n') | \"$BIN\" unexpand -a")
        .env("BIN", &scene.bin_path)
        .env("LC_ALL", "C.UTF-8")
        .succeeds()
        .stdout_only("\u{e9}\tz\n");
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("unexpand: {name}: "));
}

#[test]
fn test_bidi_directory_name_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "\u{2066}dir";
    at.mkdir(name);
    ucmd.arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("unexpand: {name}: "));
}

#[test]
fn test_empty_stdin() {
    new_ucmd!().pipe_in("").succeeds().no_output();
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" unexpand <&-"#)]
#[case::closed_dash(r#"exec "$0" unexpand - <&-"#)]
#[case::write_only(r#"exec "$0" unexpand 0>/dev/null"#)]
fn test_unreadable_stdin(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("unexpand: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_unreadable_stdin_with_file() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("f", "        x\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" unexpand f - <&-"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("\tx\n")
        .stderr_is("unexpand: -: Bad file descriptor\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" unexpand - f <&-"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("\tx\n")
        .stderr_is("unexpand: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_file_with_closed_stdin() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("f", "        x\n");
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" unexpand f <&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .stdout_only("\tx\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"printf '        x\n' | "$0" unexpand >&-"#)]
#[case::read_only(r#"printf '        x\n' | "$0" unexpand 1</dev/null"#)]
fn test_unwritable_stdout(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("unexpand: write error: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_empty_input_with_closed_stdout() {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" unexpand </dev/null >&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .no_output();
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_write_error_dev_full_stops_once() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("f1", &"        x\n".repeat(4096));
    at.write("f2", &"        y\n".repeat(4096));
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" unexpand f1 f2 >/dev/full"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("unexpand: write error: No space left on device\n");
}
