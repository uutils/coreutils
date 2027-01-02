// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore overridable colorterm cmex

use rstest::rstest;
use uutests::at_and_ucmd;
use uutests::new_ucmd;

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_dircolors_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"NORMAL 00\n*.txt 32\n").unwrap();

    ucmd.env("SHELL", "bash")
        .arg(&filename)
        .succeeds()
        .stdout_contains("LS_COLORS=")
        .stdout_contains("*.txt=32");
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test1() {
    test_helper("test1", "gnome");
}

#[test]
fn test_keywords() {
    test_helper("keywords", "");
}

#[test]
fn test_internal_db() {
    new_ucmd!()
        .arg("-p")
        .succeeds()
        .stdout_is_fixture("internal.expected");
}

#[test]
fn test_ls_colors() {
    new_ucmd!()
        .env("TERM", "screen")
        .arg("--print-ls-colors")
        .succeeds()
        .stdout_is_fixture("ls_colors.expected");
}

#[test]
fn test_bash_default() {
    new_ucmd!()
        .env("TERM", "screen")
        .arg("-b")
        .succeeds()
        .stdout_is_fixture("bash_def.expected");
}

#[test]
fn test_csh_default() {
    new_ucmd!()
        .env("TERM", "screen")
        .arg("-c")
        .succeeds()
        .stdout_is_fixture("csh_def.expected");
}
#[test]
fn test_overridable_args() {
    new_ucmd!()
        .env("TERM", "screen")
        .arg("-bc")
        .succeeds()
        .stdout_is_fixture("csh_def.expected");
    new_ucmd!()
        .env("TERM", "screen")
        .arg("-cb")
        .succeeds()
        .stdout_is_fixture("bash_def.expected");
}

#[test]
fn test_no_env() {
    // no SHELL and TERM
    new_ucmd!()
        .fails()
        .stderr_only("dircolors: no SHELL environment variable, and no shell type option given\n");
}

#[test]
fn test_exclusive_option() {
    new_ucmd!()
        .arg("-bp")
        .fails()
        .stderr_contains("mutually exclusive");
    new_ucmd!()
        .arg("-cp")
        .fails()
        .stderr_contains("mutually exclusive");
    new_ucmd!()
        .args(&["-b", "--print-ls-colors"])
        .fails()
        .stderr_contains("mutually exclusive");
    new_ucmd!()
        .args(&["-c", "--print-ls-colors"])
        .fails()
        .stderr_contains("mutually exclusive");
    new_ucmd!()
        .args(&["-p", "--print-ls-colors"])
        .fails()
        .stderr_contains("mutually exclusive");
}

#[test]
fn test_stdin() {
    new_ucmd!()
        .pipe_in("owt 40;33\n")
        .args(&["-b", "-"])
        .succeeds()
        .stdout_only("LS_COLORS='tw=40;33:';\nexport LS_COLORS\n");
}

#[test]
fn test_unrecognized_keyword_location() {
    new_ucmd!()
        .pipe_in("TERM xterm\nBOGUS 01\n")
        .env("TERM", "xterm")
        .args(&["-b", "-"])
        .fails_with_code(1)
        .stderr_only("dircolors: -:2: unrecognized keyword 'BOGUS'\n");

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("db", "DIR 01;34\nTERM xterm\nbogus 01\n");
    ucmd.args(&["-b", "db"])
        .env("TERM", "xterm")
        .fails_with_code(1)
        .stderr_only("dircolors: db:3: unrecognized keyword 'bogus'\n");
}

#[rstest]
#[case::bourne_shell("-b")]
#[case::c_shell("-c")]
fn test_unrecognized_keyword_is_not_escaped(#[case] fmt: &str) {
    new_ucmd!()
        .pipe_in("TERM xterm\nit's 1\n")
        .env("TERM", "xterm")
        .args(&[fmt, "-"])
        .fails_with_code(1)
        .stderr_only("dircolors: -:2: unrecognized keyword \"it's\"\n");

    new_ucmd!()
        .pipe_in("TERM xterm\na:b=c! 1\n")
        .env("TERM", "xterm")
        .args(&[fmt, "-"])
        .fails_with_code(1)
        .stderr_only("dircolors: -:2: unrecognized keyword 'a:b=c!'\n");
}

#[rstest]
#[case::before_term(
    "-b",
    "DIR 1\nBOGUS 2\nLINK 3\n",
    "LS_COLORS='di=1:ln=3:';\nexport LS_COLORS\n"
)]
#[case::before_matched_term(
    "-b",
    "BOGUS 1\nTERM xterm\nDIR 1\n",
    "LS_COLORS='di=1:';\nexport LS_COLORS\n"
)]
#[case::csh("-c", "DIR 1\nbogus 2\n", "setenv LS_COLORS 'di=1:'\n")]
fn test_unrecognized_keyword_outside_term_block(
    #[case] fmt: &str,
    #[case] input: &str,
    #[case] expected: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("db", input);
    ucmd.args(&[fmt, "db"])
        .env("TERM", "xterm")
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_quoting() {
    new_ucmd!()
        .pipe_in("exec 'echo Hello;:'\n")
        .args(&["-b", "-"])
        .succeeds()
        .stdout_only("LS_COLORS='ex='\\''echo Hello;\\:'\\'':';\nexport LS_COLORS\n");
}

#[test]
fn test_escape_colon_and_equals() {
    for (input, expected) in [
        ("exec x=y 01;33\n", r"ex=x\=y 01;33:"),
        ("exec ^:x 01;33\n", r"ex=\^\:x 01;33:"),
        // A `^` or a `\` that starts no escape sequence is escaped too
        ("exec 40;33^\n", r"ex=40;33\^:"),
        ("exec 40;33\\\n", r"ex=40;33\\:"),
        ("exec ^1^[^?\n", r"ex=\^1^[^?:"),
        (".a^ 40;33\n", r"*.a\^=40;33:"),
        (".a\\ 40;33\n", r"*.a\\=40;33:"),
        ("exec x\\\\:y 01;33\n", r"ex=x\\\:y 01;33:"),
    ] {
        new_ucmd!()
            .pipe_in(input)
            .args(&["-b", "-"])
            .succeeds()
            .stdout_only(format!("LS_COLORS='{expected}';\nexport LS_COLORS\n"));
    }
}

#[test]
fn test_print_ls_colors_does_not_escape() {
    new_ucmd!()
        .pipe_in("exec a:b=c\n")
        .args(&["--print-ls-colors", "-"])
        .succeeds()
        .stdout_only("\x1B[a:b=cmex\ta:b=c\x1B[0m\n");
}

/*
#[test]
fn test_print_ls_colors() {
    new_ucmd!()
        .pipe_in("OWT 40;33\n")
        .args(&["--print-ls-colors"])
        .succeeds()
        .stdout_is("\x1B[40;33mtw\t40;33\x1B[0m\n")
        .no_stderr();
}
*/

#[test]
fn test_extra_operand() {
    new_ucmd!()
        .args(&["-c", "file1", "file2"])
        .fails()
        .stderr_contains("dircolors: extra operand 'file2'\n")
        .no_stdout();
}

#[test]
fn test_term_matching() {
    fn check(term_pattern: &str, term: &str, expectation: &str) {
        let theme = format!(
            "
TERM {term_pattern}

.term_matching    00;38;5;61
"
        );

        new_ucmd!()
            .env("TERM", term)
            .pipe_in(theme)
            .args(&["-b", "-"])
            .succeeds()
            .stdout_only(expectation);
    }

    let expectation_if_match = r"
LS_COLORS='*.term_matching=00;38;5;61:';
export LS_COLORS
"
    .trim_start();
    let expectation_if_no_match = r"
LS_COLORS='';
export LS_COLORS
"
    .trim_start();

    // sanity checks
    check("matches", "matches", expectation_if_match);
    check("matches", "no_match", expectation_if_no_match);
    // character set negation should treat ^ like !
    check("[!a]_negation", "a_negation", expectation_if_no_match);
    check("[!a]_negation", "b_negation", expectation_if_match);
    check("[^a]_negation", "a_negation", expectation_if_no_match);
    check("[^a]_negation", "b_negation", expectation_if_match);
}

fn test_helper(file_name: &str, term: &str) {
    new_ucmd!()
        .env("TERM", term)
        .arg("-c")
        .arg(format!("{file_name}.txt"))
        .succeeds()
        .stdout_is_fixture(format!("{file_name}.csh.expected"));

    new_ucmd!()
        .env("TERM", term)
        .arg("-b")
        .arg(format!("{file_name}.txt"))
        .succeeds()
        .stdout_is_fixture(format!("{file_name}.sh.expected"));
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
fn test_dircolors_for_dir_as_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(&["-c", "dir"])
        .fails_with_code(1)
        .stderr_only("dircolors: dir: read error: Is a directory\n");
}

#[test]
fn test_dircolors_missing_file() {
    new_ucmd!()
        .args(&["-b", "missing"])
        .fails_with_code(1)
        .stderr_only("dircolors: missing: No such file or directory\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_dircolors_read_error() {
    // The errno text comes from the libc (musl says "I/O error").
    new_ucmd!()
        .args(&["-b", "/proc/self/mem"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("dircolors: /proc/self/mem: read error: ");
}

#[test]
fn test_repeated() {
    for arg in ["-b", "-c", "--print-database", "--print-ls-colors"] {
        new_ucmd!().arg(arg).arg(arg).succeeds().no_stderr();
    }
}

#[test]
fn test_colorterm_empty_with_wildcard() {
    new_ucmd!()
        .env("COLORTERM", "")
        .pipe_in("COLORTERM ?*\nowt 40;33\n")
        .args(&["-b", "-"])
        .succeeds()
        .stdout_only("LS_COLORS='';\nexport LS_COLORS\n");
}

#[test]
fn test_invalid_term_glob() {
    new_ucmd!()
        .pipe_in("TERM [\nDIR 01;34\n")
        .args(&["-b", "-"])
        .succeeds()
        .stdout_only("LS_COLORS='';\nexport LS_COLORS\n");
}

#[test]
fn test_builtin_database_unknown_term() {
    for (arg, expected) in [
        ("-b", "LS_COLORS='';\nexport LS_COLORS\n"),
        ("-c", "setenv LS_COLORS ''\n"),
    ] {
        new_ucmd!()
            .env("TERM", "no-such-terminal")
            .arg(arg)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_builtin_database_no_term() {
    new_ucmd!()
        .arg("-b")
        .succeeds()
        .stdout_only("LS_COLORS='';\nexport LS_COLORS\n");
}

#[test]
fn test_builtin_database_print_ls_colors_unknown_term() {
    new_ucmd!()
        .env("TERM", "no-such-terminal")
        .arg("--print-ls-colors")
        .succeeds()
        .no_output();
}

#[rstest]
#[case::empty("")]
#[case::comment_only("# comment\n")]
#[case::unknown_term("TERM no-such-terminal\nDIR 01;34\n")]
fn test_print_ls_colors_no_entries(#[case] input: &str) {
    new_ucmd!()
        .env("TERM", "xterm")
        .pipe_in(input)
        .args(&["--print-ls-colors", "-"])
        .succeeds()
        .no_output();
}

#[test]
fn test_builtin_database_known_term() {
    new_ucmd!()
        .env("TERM", "xterm")
        .arg("-b")
        .succeeds()
        .stdout_is_fixture("bash_def.expected");
}

#[test]
fn test_builtin_database_colorterm_without_term() {
    new_ucmd!()
        .env("TERM", "no-such-terminal")
        .env("COLORTERM", "truecolor")
        .arg("-b")
        .succeeds()
        .stdout_is_fixture("bash_def.expected");
}

#[test]
fn test_print_database_ignores_term() {
    // -p dumps the database itself, so it is not filtered by TERM.
    new_ucmd!()
        .env("TERM", "no-such-terminal")
        .arg("-p")
        .succeeds()
        .stdout_is_fixture("internal.expected");
}

#[test]
fn test_csh_output_escapes_bang() {
    let scene = uutests::util::TestScenario::new(uutests::util_name!());
    scene.fixtures.write("db", "*.hey! 01;33\n");
    scene
        .ucmd()
        .args(&["-c", "db"])
        .succeeds()
        .stdout_only("setenv LS_COLORS '*.hey'\\!'=01;33:'\n");
    scene
        .ucmd()
        .args(&["-b", "db"])
        .succeeds()
        .stdout_only("LS_COLORS='*.hey!=01;33:';\nexport LS_COLORS\n");
}

#[test]
fn test_empty_stdin() {
    new_ucmd!()
        .pipe_in("")
        .args(&["-b", "-"])
        .succeeds()
        .stdout_only("LS_COLORS='';\nexport LS_COLORS\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" dircolors -b - <&-"#)]
#[case::write_only(r#"exec "$0" dircolors -b - 0>/dev/null"#)]
fn test_unreadable_stdin(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("dircolors: -: read error: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_unused_closed_stdin() {
    let (at, scene) = uutests::at_and_ts!();
    at.write("db", "DIR 01;34\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" dircolors -b <&-"#])
        .arg(&scene.bin_path)
        .env("TERM", "no-such-terminal")
        .succeeds()
        .stdout_only("LS_COLORS='';\nexport LS_COLORS\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" dircolors -b db <&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .stdout_only("LS_COLORS='di=01;34:';\nexport LS_COLORS\n");

    scene
        .cmd("sh")
        .args(&["-c", r#"exec "$0" dircolors -p <&-"#])
        .arg(&scene.bin_path)
        .succeeds()
        .stdout_is_fixture("internal.expected");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" dircolors -b >&-"#)]
#[case::read_only(r#"exec "$0" dircolors -b 1</dev/null"#)]
#[case::print_database(r#"exec "$0" dircolors -p >&-"#)]
#[case::print_ls_colors(r#"exec "$0" dircolors --print-ls-colors >&-"#)]
fn test_unwritable_stdout(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .env("TERM", "xterm")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("dircolors: write error: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_empty_print_ls_colors_with_closed_stdout() {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&[
            "-c",
            r#"exec "$0" dircolors --print-ls-colors - </dev/null >&-"#,
        ])
        .arg(&scene.bin_path)
        .succeeds()
        .no_output();
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest]
#[case::bourne(r#"exec "$0" dircolors -b >/dev/full"#)]
#[case::print_database(r#"exec "$0" dircolors -p >/dev/full"#)]
fn test_write_error_dev_full(#[case] command: &str) {
    let (_, scene) = uutests::at_and_ts!();
    scene
        .cmd("sh")
        .args(&["-c", command])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stderr_only("dircolors: write error: No space left on device\n");
}
