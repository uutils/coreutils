// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) taaaa tbbbb tcccc

use rstest::rstest;
use uucore::display::Quotable;
use uutests::util::TestScenario;
use uutests::{at_and_ucmd, new_ucmd, util_name};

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
fn test_with_tab() {
    new_ucmd!()
        .arg("with-tab.txt")
        .succeeds()
        .stdout_contains("        ")
        .stdout_does_not_contain("\t");
}

#[test]
fn test_with_trailing_tab() {
    new_ucmd!()
        .arg("with-trailing-tab.txt")
        .succeeds()
        .stdout_contains("with tabs=>  ")
        .stdout_does_not_contain("\t");
}

#[test]
fn test_with_trailing_tab_i() {
    new_ucmd!()
        .arg("with-trailing-tab.txt")
        .arg("-i")
        .succeeds()
        .stdout_contains("        // with tabs=>\t");
}

#[test]
fn test_with_tab_size() {
    new_ucmd!()
        .arg("with-tab.txt")
        .arg("--tabs=10")
        .succeeds()
        .stdout_contains("          ");
}

#[test]
fn test_with_space() {
    new_ucmd!()
        .arg("with-spaces.txt")
        .succeeds()
        .stdout_contains("    return");
}

#[test]
fn test_with_multiple_files() {
    new_ucmd!()
        .arg("with-spaces.txt")
        .arg("with-tab.txt")
        .succeeds()
        .stdout_contains("    return")
        .stdout_contains("        ");
}

#[test]
fn test_tabs() {
    for list in ["3 6 9", "3,6,9", "3\t6\t9", ", \t3,\t6 9,"] {
        new_ucmd!()
            .arg("--tabs")
            .arg(list)
            .pipe_in("a\tb\tc\td\te")
            .succeeds()
            .stdout_is("a  b  c  d e");
    }
}

#[rstest]
#[case::multiple_tabs_args(&["--tabs=3", "--tabs=6", "--tabs=9"], "a\tb\tc\td\te", "a  b  c  d e")]
#[case::tabs_empty_string(&["--tabs", ""], "a\tb\tc", "a       b       c")]
#[case::tabs_comma_only(&["--tabs", ","], "a\tb\tc", "a       b       c")]
#[case::tabs_space_only(&["--tabs", " "], "a\tb\tc", "a       b       c")]
#[case::tabs_slash(&["--tabs", "/"], "a\tb\tc", "a       b       c")]
#[case::tabs_plus(&["--tabs", "+"], "a\tb\tc", "a       b       c")]
#[case::tabs_comma_separated_no_numbers(&["--tabs=+,/,+,/"], "\ta\tb\tc", "        a       b       c")]
fn test_expand_stdin(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_tabs_trailing_slash() {
    new_ucmd!()
        .arg("--tabs=1,/5")
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          0         1
        //          01234567890
        .stdout_is(" a   b    c");
}

#[test]
fn test_tabs_trailing_slash_long_columns() {
    new_ucmd!()
        .arg("--tabs=1,/3")
        .pipe_in("\taaaa\tbbbb\tcccc")
        .succeeds()
        //          0         1
        //          01234567890123456
        .stdout_is(" aaaa bbbb  cccc");
}

#[test]
fn test_tabs_trailing_plus() {
    new_ucmd!()
        .arg("--tabs=1,+5")
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          0         1
        //          012345678901
        .stdout_is(" a    b    c");
}

#[test]
fn test_tabs_trailing_plus_long_columns() {
    new_ucmd!()
        .arg("--tabs=1,+3")
        .pipe_in("\taaaa\tbbbb\tcccc")
        .succeeds()
        //          0         1
        //          012345678901234567
        .stdout_is(" aaaa  bbbb  cccc");
}

#[test]
fn test_tabs_must_be_ascending() {
    new_ucmd!()
        .arg("--tabs=1,1")
        .fails()
        .stderr_contains("tab sizes must be ascending");
}

#[test]
fn test_tabs_trailing_size_not_larger_than_last_stop() {
    // The number after `/` or `+` is a tab size, not a tab stop, so it
    // does not have to be larger than the previous tab stop.
    new_ucmd!()
        .arg("--tabs=2,/2")
        .pipe_in("a\tb\tc")
        .succeeds()
        //          012345
        .stdout_is("a b c");
    new_ucmd!()
        .arg("--tabs=4,+2")
        .pipe_in("\ta\tb")
        .succeeds()
        //          01234567
        .stdout_is("    a b");
}

#[test]
fn test_tabs_cannot_be_zero() {
    new_ucmd!()
        .arg("--tabs=0")
        .fails()
        .stderr_contains("tab size cannot be 0");
}

#[test]
fn test_tabs_keep_last_trailing_specifier() {
    // If there are multiple trailing specifiers, use only the last one
    // before the number.
    new_ucmd!()
        .arg("--tabs=1,+/+/5")
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          0         1
        //          01234567890
        .stdout_is(" a   b    c");
}

#[test]
fn test_tabs_with_specifier_not_at_start() {
    fn run_cmd(arg: &str, expected_prefix: &str, expected_suffix: &str) {
        let expected_msg = format!(
            "{} specifier not at start of number: {}",
            expected_prefix.quote(),
            expected_suffix.quote()
        );
        new_ucmd!().arg(arg).fails().stderr_contains(expected_msg);
    }
    run_cmd("--tabs=1/", "/", "/");
    run_cmd("--tabs=1/2", "/", "/2");
    run_cmd("--tabs=1+", "+", "+");
    run_cmd("--tabs=1+2", "+", "+2");
}

#[test]
fn test_tabs_with_specifier_only_allowed_with_last_value() {
    fn run_cmd(arg: &str, specifier: &str) {
        let expected_msg = format!(
            "{} specifier only allowed with the last value",
            specifier.quote()
        );
        new_ucmd!().arg(arg).fails().stderr_contains(expected_msg);
    }
    run_cmd("--tabs=/1,2,3", "/");
    run_cmd("--tabs=1,/2,3", "/");
    new_ucmd!().arg("--tabs=1,2,/3").succeeds();

    run_cmd("--tabs=+1,2,3", "+");
    run_cmd("--tabs=1,+2,3", "+");
    new_ucmd!().arg("--tabs=1,2,+3").succeeds();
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
fn test_tabs_with_too_large_size() {
    let arg = format!("--tabs={}", u128::MAX);
    let expected_error = format!("tab stop is too large '{}'", u128::MAX);

    new_ucmd!().arg(arg).fails().stderr_contains(expected_error);
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
#[uutests::wasi_ignore(AddressSpaceLimitUnsuitable)]
#[test]
fn test_large_tab_stop_without_tabs_does_not_allocate() {
    use rlimit::Resource;

    const AS_LIMIT: u64 = 200 * 1024 * 1024;

    new_ucmd!()
        .limit(Resource::AS, AS_LIMIT, AS_LIMIT)
        .arg("--tabs=267672676527678256")
        .pipe_in("hello\n")
        .succeeds()
        .stdout_is("hello\n");
}

#[test]
fn test_tabs_shortcut() {
    new_ucmd!()
        .args(&["-2", "-5", "-7"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("  a  b c");
}

#[test]
fn test_comma_separated_tabs_shortcut() {
    new_ucmd!()
        .args(&["-2,5", "-7"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("  a  b c");
}

#[test]
fn test_tabs_and_tabs_shortcut_mixed() {
    new_ucmd!()
        .args(&["-2", "--tabs=5", "-7"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("  a  b c");
}

#[test]
fn test_ignore_initial_plus() {
    new_ucmd!()
        .args(&["--tabs=+3"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("   a  b  c");
}

#[test]
fn test_ignore_initial_pluses() {
    new_ucmd!()
        .args(&["--tabs=++3"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("   a  b  c");
}

#[test]
fn test_ignore_initial_slash() {
    new_ucmd!()
        .args(&["--tabs=/3"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("   a  b  c");
}

#[test]
fn test_ignore_initial_slashes() {
    new_ucmd!()
        .args(&["--tabs=//3"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("   a  b  c");
}

#[test]
fn test_ignore_initial_plus_slash_combination() {
    new_ucmd!()
        .args(&["--tabs=+/3"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("   a  b  c");
}

#[test]
fn test_comma_with_plus_1() {
    new_ucmd!()
        .args(&["--tabs=3,+6"])
        .pipe_in("\t111\t222\t333")
        .succeeds()
        //          01234567890
        .stdout_is("   111   222   333");
}

#[test]
fn test_comma_with_plus_2() {
    new_ucmd!()
        .args(&["--tabs=1,+5"])
        .pipe_in("\ta\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is(" a    b    c");
}

#[test]
fn test_comma_with_plus_3() {
    new_ucmd!()
        .args(&["--tabs=2,+5"])
        .pipe_in("a\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("a b    c");
}

#[test]
fn test_comma_with_plus_4() {
    new_ucmd!()
        .args(&["--tabs=1,3,+5"])
        .pipe_in("a\tb\tc")
        .succeeds()
        //          01234567890
        .stdout_is("a  b    c");
}

#[test]
fn test_args_override() {
    new_ucmd!()
        .args(&["-i", "-i", "with-trailing-tab.txt"])
        .succeeds()
        .stdout_is(
            "// !note: file contains significant whitespace
// * indentation uses <TAB> characters
int main() {
        // * next line has both a leading & trailing tab
        // with tabs=>\t
        return 0;
}
",
        );
}

#[test]
fn test_expand_directory() {
    new_ucmd!()
        .args(&["."])
        .fails()
        .stderr_contains("expand: .: Is a directory");
}

#[test]
fn test_nonexisting_file() {
    new_ucmd!()
        .args(&["nonexistent", "with-spaces.txt"])
        .fails()
        .stderr_contains("expand: nonexistent: No such file or directory")
        .stdout_contains_line("// !note: file contains significant whitespace");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(all(target_os = "linux", not(target_env = "musl")))]
fn test_read_error() {
    new_ucmd!()
        .arg("/proc/self/mem")
        .fails()
        .stderr_contains("expand: /proc/self/mem: Input/output error");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_expand_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;
    use uutests::at_and_ucmd;

    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"hello\tworld\ntest\tline\n").unwrap();

    ucmd.arg(&filename)
        .succeeds()
        .stdout_is("hello   world\ntest    line\n");
}

#[test]
fn test_wide_multibyte_char_width() {
    // A tab following a wide character must expand to the next tab stop based
    // on the character's display width, not its byte length. Regression for a
    // bug where the UTF-8 sequence length was derived from the leading byte's
    // codepoint value, so 3- and 4-byte characters were mis-measured.
    // U+4E2D (中, 3 bytes, width 2): col 0->2, tab pads 6 spaces to column 8.
    new_ucmd!()
        .pipe_in("\u{4E2D}\t|".as_bytes())
        .succeeds()
        .stdout_is("\u{4E2D}      |");
    // U+1F600 (😀, 4 bytes, width 2) behaves the same.
    new_ucmd!()
        .pipe_in("\u{1F600}\t|".as_bytes())
        .succeeds()
        .stdout_is("\u{1F600}      |");
}

#[test]
fn test_nul_has_zero_width() {
    new_ucmd!()
        .pipe_in("\0\t|\n")
        .succeeds()
        .stdout_is("\0        |\n");
    new_ucmd!()
        .pipe_in("ab\0\0cd\tx\n")
        .succeeds()
        .stdout_is("ab\0\0cd    x\n");
    new_ucmd!()
        .arg("--no-utf8")
        .pipe_in("\0\t|\n")
        .succeeds()
        .stdout_is("\0        |\n");
}

#[test]
fn test_buffered_reads_new_line_no_tabs_in_first_chunk() {
    // test includes tabs after 1 full chunk of no tabs with new line
    // checks that the tabstop calculation is done to correct column
    new_ucmd!()
        .args(&["new_line_in_chunk.txt"])
        .succeeds()
        .stdout_is_fixture("new_line_in_chunk_expected.txt");
}

#[test]
fn test_line_continues_into_next_file() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write("f1", "a");
    at.write("f2", "\tb\n");
    at.write("f3", "\u{e9}");
    ts.ucmd()
        .args(&["f1", "f2", "f3", "f2"])
        .succeeds()
        .stdout_only("a       b\n\u{e9}       b\n");

    // The tab follows `a`, so it is not an initial one.
    ts.ucmd()
        .args(&["-i", "f1", "f2"])
        .succeeds()
        .stdout_only("a\tb\n");
}

#[test]
fn test_column_kept_across_read_buffers() {
    // Longer than one read buffer, with no tab before the end of the first one.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let prefix = format!("{}bcd", "a".repeat(8190));
    at.write("long", &format!("{prefix}\tx\n"));
    ts.ucmd()
        .args(&["-t3", "long"])
        .succeeds()
        .stdout_only(format!("{prefix}   x\n"));

    let prefix = format!("a{}", " ".repeat(8191));
    at.write("long_i", &format!("{prefix}\tx\n"));
    ts.ucmd()
        .args(&["-i", "long_i"])
        .succeeds()
        .stdout_only(format!("{prefix}\tx\n"));
}

#[rstest]
#[case::plus_in_first(&["-t", "1,+5", "-t", "2"], "a b    c    d\n")]
#[case::slash_in_first(&["-t", "1,/5", "-t", "2"], "a b  c    d\n")]
#[case::plus_alone_first(&["-t", "+5", "-t", "3"], "a  b    c    d\n")]
#[case::slash_then_larger_stop(&["-t", "2,/4", "-t", "9"], "a b      c  d\n")]
#[case::slash_before_two_values(&["-t", "/4", "-t", "2", "-t", "7"], "a b    c    d\n")]
fn test_specifier_in_an_earlier_tabs_value(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in("a\tb\tc\td\n")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_specifier_in_two_tabs_values() {
    new_ucmd!()
        .args(&["-t", "/4", "-t", "/5"])
        .fails_with_code(1)
        .stderr_is("expand: '/' specifier only allowed with the last value\n");
}

#[cfg(unix)]
#[test]
#[ignore = "a multi-byte char split across reads must count as one column"]
fn test_multibyte_char_split_across_reads() {
    let scene = TestScenario::new(util_name!());
    scene
        .cmd_shell("(printf '\\303'; sleep 0.3; printf '\\251\\tz\\n') | \"$BIN\" expand")
        .env("BIN", &scene.bin_path)
        .env("LC_ALL", "C.UTF-8")
        .succeeds()
        .stdout_only("\u{e9}       z\n");
}

#[test]
fn test_zero_increment_after_a_tab_list() {
    // As in GNU, `+0` and `/0` after a tab list set no tab size: the list is
    // used as given.
    for (list, expected) in [
        ("4,+0", "a   b   c   d   e\n"),
        ("4,/0", "a   b   c   d   e\n"),
        ("2,6,+0", "a b   c d e\n"),
        ("2,6,/0", "a b   c d e\n"),
        // A trailing `+` without a number sets no tab size either.
        ("2,6,+", "a b   c d e\n"),
        // Nor does it replace the specifier of the last number.
        ("1,2,+5,/", "a b    c    d    e\n"),
        ("1,2,/5,+", "a b  c    d    e\n"),
    ] {
        new_ucmd!()
            .args(&["-t", list])
            .pipe_in("a\tb\tc\td\te\n")
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_zero_increment_without_a_tab_list() {
    // A `+0` or `/0` with no tab stop before it sets no tab size either, so
    // the default applies, as in GNU.
    for (list, expected) in [
        ("+0", "a       b       c       d       e\n"),
        ("/0", "a       b       c       d       e\n"),
        ("/00", "a       b       c       d       e\n"),
    ] {
        new_ucmd!()
            .args(&["-t", list])
            .pipe_in("a\tb\tc\td\te\n")
            .succeeds()
            .stdout_only(expected);
    }
}

#[rstest]
#[case::slash_zero_then_stops(&["-t", "/0,2,5"], "'/' specifier only allowed with the last value")]
#[case::slash_zero_then_zero(&["-t", "/0,0"], "'/' specifier only allowed with the last value")]
#[case::plus_zero_between_stops(&["-t", "4,+0,8"], "'+' specifier only allowed with the last value")]
#[case::plus_twice(&["-t", "+0,+5"], "'+' specifier only allowed with the last value")]
#[case::slash_in_two_options(&["-t/0", "-t/5"], "'/' specifier only allowed with the last value")]
#[case::both(&["-t", "/3,+5"], "'/' specifier is mutually exclusive with '+'")]
#[case::both_reversed(&["-t", "+3,/5"], "'/' specifier is mutually exclusive with '+'")]
#[case::both_zero(&["-t", "/0,+0"], "'/' specifier is mutually exclusive with '+'")]
#[case::both_in_two_options(&["-t/0", "-t+0"], "'/' specifier is mutually exclusive with '+'")]
fn test_number_after_a_specifier(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .fails_with_code(1)
        .stderr_only(format!("expand: {expected}\n"));
}

#[test]
fn test_zero_increment_then_stop_in_a_later_option() {
    new_ucmd!()
        .args(&["-t/0", "-t5"])
        .pipe_in("a\tb\n")
        .succeeds()
        .stdout_only("a    b\n");
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("expand: {name}: "));
}

#[test]
fn test_bidi_directory_name_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "\u{2066}dir";
    at.mkdir(name);
    ucmd.arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("expand: {name}: "));
}

#[test]
fn test_empty_stdin() {
    new_ucmd!().pipe_in("").succeeds().no_output();
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" expand <&-"#)]
#[case::closed_dash(r#"exec "$0" expand - <&-"#)]
#[case::write_only(r#"exec "$0" expand 0>/dev/null"#)]
fn test_unreadable_stdin(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("expand: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_unreadable_stdin_with_file() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("f", "a\tb\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" expand f - <&-"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("a       b\n")
        .stderr_is("expand: -: Bad file descriptor\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" expand - f <&-"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("a       b\n")
        .stderr_is("expand: -: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_file_with_closed_stdin() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("f", "a\tb\n");
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" expand f <&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .stdout_only("a       b\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"printf 'a\tb\n' | "$0" expand >&-"#)]
#[case::read_only(r#"printf 'a\tb\n' | "$0" expand 1</dev/null"#)]
fn test_unwritable_stdout(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("expand: write error: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_empty_input_with_closed_stdout() {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" expand </dev/null >&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .no_output();
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_write_error_dev_full_stops_once() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("f1", &"a\tb\n".repeat(4096));
    at.write("f2", &"c\td\n".repeat(4096));
    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" expand f1 f2 >/dev/full"#])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("expand: write error: No space left on device\n");
}
