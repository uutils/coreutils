// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nosuchfile hrllo awuyues nawuyues nhrllo

#![allow(clippy::cast_possible_wrap)]

use rstest::rstest;
use uutests::at_and_ucmd;
use uutests::new_ucmd;

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_tsort_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"a b\nb c\n").unwrap();

    ucmd.arg(&filename).succeeds().stdout_is("a\nb\nc\n");
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}
#[test]
fn test_sort_call_graph() {
    new_ucmd!()
        .arg("call_graph.txt")
        .succeeds()
        .stdout_is_fixture("call_graph.expected");
}

#[test]
fn test_sort_self_loop() {
    new_ucmd!()
        .pipe_in("first first\nfirst second second second")
        .succeeds()
        .stdout_only("first\nsecond\n");
}

#[test]
fn test_sort_floating_nodes() {
    new_ucmd!()
        .pipe_in("d d\nc c\na a\nb b")
        .succeeds()
        .stdout_only("a\nb\nc\nd\n");
}

#[rstest]
#[case::empty("", "")]
#[case::duplicate_edges("a b a c a b a a c c z z", "a\nz\nc\nb\n")]
#[case::interleaved_sources("z b a d z c a c z b d d", "a\nz\nd\nc\nb\n")]
#[case::shared_successor("a c a b c d b d", "a\nb\nc\nd\n")]
fn test_successor_order(#[case] input: &str, #[case] output: &str) {
    new_ucmd!().pipe_in(input).succeeds().stdout_only(output);
}

#[test]
fn test_no_such_file() {
    new_ucmd!()
        .arg("invalid_file_txt")
        .fails()
        .stderr_contains("No such file or directory");
}

#[test]
fn test_version_flag() {
    let version_short = new_ucmd!().arg("-V").succeeds();
    let version_long = new_ucmd!().arg("--version").succeeds();

    assert_eq!(version_short.stdout_str(), version_long.stdout_str());
}

#[test]
fn test_help_flag() {
    let help_short = new_ucmd!().arg("-h").succeeds();
    let help_long = new_ucmd!().arg("--help").succeeds();

    assert_eq!(help_short.stdout_str(), help_long.stdout_str());
}

#[test]
fn test_multiple_arguments() {
    new_ucmd!()
        .arg("call_graph.txt")
        .arg("invalid_file")
        .fails()
        .stderr_contains("extra operand 'invalid_file'");
}

#[test]
fn test_error_on_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("tsort_test_dir");
    ucmd.arg("tsort_test_dir")
        .fails()
        .stderr_contains("tsort: tsort_test_dir: read error: Is a directory");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::closed(r#"exec "$0" tsort <&-"#)]
#[case::write_only(r#"exec "$0" tsort - 0>/dev/null"#)]
fn test_unreadable_stdin(#[case] command: &str) {
    let (_, ts) = uutests::at_and_ts!();
    ts.cmd("sh")
        .args(&["-c", command])
        .arg(&ts.bin_path)
        .fails_with_code(1)
        .stderr_only("tsort: -: read error: Bad file descriptor\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_file_with_closed_stdin() {
    let (at, ts) = uutests::at_and_ts!();
    at.write("edges", "build test\n");
    ts.cmd("sh")
        .args(&["-c", r#"exec "$0" tsort edges <&-"#])
        .arg(&ts.bin_path)
        .succeeds()
        .stdout_only("build\ntest\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_read_error() {
    use uucore::error::strip_errno;

    // Reading from offset zero of /proc/self/mem fails with EIO.
    let expected = format!(
        "tsort: /proc/self/mem: read error: {}\n",
        strip_errno(&std::io::Error::from_raw_os_error(libc::EIO))
    );
    new_ucmd!()
        .arg("/proc/self/mem")
        .fails_with_code(1)
        .stderr_only(expected);
}

#[test]
fn test_split_on_any_whitespace() {
    new_ucmd!()
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_only("a\nb\n");
}

#[test]
fn test_tokens_spanning_buffers() {
    let (at, mut ucmd) = at_and_ucmd!();
    let first = "a".repeat(64 * 1024 + 1);
    let second = "b".repeat(64 * 1024 + 1);
    // Exercise both a delimiter-terminated token and an EOF-terminated token.
    at.write("input", &format!("start {first}\n{first} {second}"));

    ucmd.arg("input")
        .succeeds()
        .stdout_only(format!("start\n{first}\n{second}\n"));
}

#[rstest]
#[case::before(8191)]
#[case::at(8192)]
#[case::after(8193)]
fn test_byte_token_at_buffer_boundary(#[case] offset: usize) {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut input = vec![b' '; offset];
    input.extend_from_slice(b"\xff a a b");
    std::fs::write(at.plus("input"), input).unwrap();

    ucmd.arg("input")
        .succeeds()
        .stdout_only_bytes(b"\xff\na\nb\n");
}

#[rstest]
#[case::before(8191)]
#[case::at(8192)]
#[case::after(8193)]
#[case::several_buffers(32769)]
fn test_mixed_token_lengths(#[case] length: usize) {
    let (at, mut ucmd) = at_and_ucmd!();
    let token = "x".repeat(length);
    at.write("input", &format!("a b b {token}\t \n{token} c"));

    ucmd.arg("input")
        .succeeds()
        .stdout_only(format!("a\nb\n{token}\nc\n"));
}

#[test]
fn test_whitespace_only() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input", &" \t\n".repeat(32 * 1024));
    ucmd.arg("input").succeeds().no_output();
}

#[test]
fn test_other_ascii_whitespace_is_part_of_tokens() {
    new_ucmd!()
        .pipe_in(b"a \r \r \x0b \x0b \x0c \x0c b")
        .succeeds()
        .stdout_only_bytes(b"a\n\r\n\x0b\n\x0c\nb\n");
}

#[test]
fn test_cycle() {
    // The graph looks like:  a --> b <==> c --> d
    new_ucmd!()
        .pipe_in("a b b c c d c b")
        .fails_with_code(1)
        .stdout_is("a\nb\nc\nd\n")
        .stderr_is("tsort: -: input contains a loop:\ntsort: b\ntsort: c\n");
}

#[test]
fn test_two_cycles() {
    // The graph looks like:
    //
    //        a
    //        |
    //        V
    // c <==> b <==> d
    //
    new_ucmd!()
        .pipe_in("a b b c c b b d d b")
        .fails_with_code(1)
        .stdout_is("a\nb\nd\nc\n")
        .stderr_is("tsort: -: input contains a loop:\ntsort: b\ntsort: c\ntsort: -: input contains a loop:\ntsort: b\ntsort: d\n");
}

#[test]
fn test_disjoint_cycles_after_acyclic_nodes() {
    new_ucmd!()
        .pipe_in("z z a a c d d c b c e f f e")
        .fails_with_code(1)
        .stdout_is("a\nb\nz\nc\nd\ne\nf\n")
        .stderr_is(concat!(
            "tsort: -: input contains a loop:\ntsort: c\ntsort: d\n",
            "tsort: -: input contains a loop:\ntsort: e\ntsort: f\n",
        ));
}

#[rstest]
#[case::first("a b b a b c b d")]
#[case::middle("a b b c b a b d")]
#[case::last("a b b c b d b a")]
fn test_cycle_edge_removal_preserves_successor_order(#[case] input: &str) {
    new_ucmd!()
        .pipe_in(input)
        .fails_with_code(1)
        .stdout_is("a\nb\nd\nc\n")
        .stderr_is("tsort: -: input contains a loop:\ntsort: a\ntsort: b\n");
}

#[test]
fn test_duplicate_cycle_edges() {
    new_ucmd!()
        .pipe_in("a b b c b a a b b d b a")
        .fails_with_code(1)
        .stdout_is("a\nb\nd\nc\n")
        .stderr_is(concat!(
            "tsort: -: input contains a loop:\ntsort: a\ntsort: b\n",
            "tsort: -: input contains a loop:\ntsort: a\ntsort: b\n",
        ));
}

#[test]
fn test_long_loop_no_stack_overflow() {
    use std::fmt::Write;
    const N: usize = 100_000;
    let mut input = String::new();
    for v in 0..N {
        let next = (v + 1) % N;
        let _ = write!(input, "{v} {next} ");
    }
    new_ucmd!()
        .pipe_in(input)
        .fails_with_code(1)
        .stderr_contains("tsort: -: input contains a loop");
}

#[test]
fn test_loop_for_iterative_dfs_correctness() {
    let input = r"
        A B
        B C
        C B
        C D
        D A
    ";

    new_ucmd!()
        .pipe_in(input)
        .fails_with_code(1)
        .stderr_contains("tsort: -: input contains a loop:\ntsort: B\ntsort: C");
}

const TSORT_LOOP_STDERR: &str = "tsort: f: input contains a loop:\ntsort: s\ntsort: t\n";
const TSORT_LOOP_STDERR_AC: &str = "tsort: f: input contains a loop:\ntsort: a\ntsort: b\ntsort: f: input contains a loop:\ntsort: a\ntsort: c\n";
const TSORT_ODD_ERROR: &str = "tsort: -: input contains an odd number of tokens\n";
const TSORT_EXTRA_OPERAND_ERROR: &str =
    "tsort: extra operand 'g'\nTry 'tsort --help' for more information.\n";

#[test]
fn test_cycle_loop_from_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "t b\nt s\ns t\n");

    ucmd.arg("f")
        .fails_with_code(1)
        .stdout_is("s\nt\nb\n")
        .stderr_is(TSORT_LOOP_STDERR);
}

#[test]
fn test_cycle_loop_with_extra_node_from_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "t x\nt s\ns t\n");

    ucmd.arg("f")
        .fails_with_code(1)
        .stdout_is("s\nt\nx\n")
        .stderr_is(TSORT_LOOP_STDERR);
}

#[test]
fn test_cycle_loop_multiple_loops_from_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "a a\na b\na c\nc a\nb a\n");

    ucmd.arg("f")
        .fails_with_code(1)
        .stdout_is("a\nc\nb\n")
        .stderr_is(TSORT_LOOP_STDERR_AC);
}

#[test]
fn test_posix_graph_examples() {
    new_ucmd!()
        .pipe_in("a b c c d e\ng g\nf g e f\nh h\n")
        .succeeds()
        .stdout_only("a\nc\nd\nh\nb\ne\nf\ng\n");

    new_ucmd!()
        .pipe_in("b a\nd c\nz h x h r h\n")
        .succeeds()
        .stdout_only("b\nd\nr\nx\nz\na\nc\nh\n");
}

#[test]
fn test_linear_tree_graphs() {
    new_ucmd!()
        .pipe_in("a b b c c d d e e f f g\n")
        .succeeds()
        .stdout_only("a\nb\nc\nd\ne\nf\ng\n");

    new_ucmd!()
        .pipe_in("a b b c c d d e e f f g\nc x x y y z\n")
        .succeeds()
        .stdout_only("a\nb\nc\nx\nd\ny\ne\nz\nf\ng\n");

    new_ucmd!()
        .pipe_in("a b b c c d d e e f f g\nc x x y y z\nf r r s s t\n")
        .succeeds()
        .stdout_only("a\nb\nc\nx\nd\ny\ne\nz\nf\nr\ng\ns\nt\n");
}

#[test]
fn test_odd_number_of_tokens() {
    new_ucmd!()
        .pipe_in("a\n")
        .fails_with_code(1)
        .stderr_only(TSORT_ODD_ERROR);
}

#[test]
fn test_only_one_input_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "");
    at.write("g", "");

    ucmd.arg("f")
        .arg("g")
        .fails_with_code(1)
        .stderr_only(TSORT_EXTRA_OPERAND_ERROR);
}

#[test]
fn test_nonexistent_file_error_includes_filename() {
    new_ucmd!()
        .arg("nosuchfile.txt")
        .fails_with_code(1)
        .stderr_only("tsort: nosuchfile.txt: No such file or directory\n");
}

#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_write_error() {
    use std::fs::OpenOptions;

    let (at, mut ucmd) = at_and_ucmd!();

    at.write("input", "a d\n");

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    ucmd.arg("input")
        .set_stdout(dev_full)
        .fails()
        .stderr_contains("write error")
        .stderr_contains("No space left on device");
}

#[test]
fn test_invalid_utf8_input() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Equivalent to:
    //
    // hrllo
    // awuyues
    // apple
    // iphone
    // iphone
    // a
    // \xff
    // \xff

    std::fs::write(
        at.plus("a"),
        b"hrllo\nawuyues\napple\niphone\niphone\na\n\xff\n\xff\n",
    )
    .unwrap();

    ucmd.arg("a")
        .succeeds()
        .stdout_only_bytes(b"apple\nhrllo\n\xff\niphone\nawuyues\na\n");
}

#[rstest]
#[case::once(&["-w"])]
#[case::twice(&["-w", "-w"])]
#[case::clustered(&["-ww"])]
fn test_repeated_w(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .pipe_in("a b\n")
        .succeeds()
        .stdout_only("a\nb\n");
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("tsort: {name}: "));
}

#[test]
fn test_bidi_extra_operand() {
    let name = "\u{2066}";
    new_ucmd!()
        .args(&["a", name])
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("tsort: extra operand '{name}'"));
}
