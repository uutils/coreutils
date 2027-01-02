// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore xzaaa sixhundredfiftyonebytes ninetyonebytes threebytes asciilowercase ghijkl mnopq rstuv wxyz fivelines twohundredfortyonebytes onehundredlines nbbbb dxen ncccc rlimit NOFILE xdigit FSIZE sigxfsz nghijk

use rand::{RngExt as _, SeedableRng, rng};
use regex::Regex;
#[cfg(all(target_os = "linux", not(wasi_runner)))]
use rlimit::Resource;
use rstest::rstest;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::{
    fs::{self, File},
    io::{BufWriter, Read, Write},
};
use uutests::util::{AtPath, TestScenario};

use uutests::{at_and_ucmd, new_ucmd, util_name};

fn random_chars(n: usize) -> String {
    rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .map(char::from)
        .take(n)
        .collect::<String>()
}

struct Glob {
    directory: AtPath,
    regex: Regex,
}

impl Glob {
    fn new(at: &AtPath, directory: &str, regex: &str) -> Self {
        Self {
            directory: AtPath::new(Path::new(&at.plus_as_string(directory))),
            regex: Regex::new(regex).unwrap(),
        }
    }

    fn count(&self) -> usize {
        self.collect().len()
    }

    /// Get all files in `self.directory` that match `self.regex`
    fn collect(&self) -> Vec<String> {
        fs::read_dir(Path::new(&self.directory.subdir))
            .unwrap()
            .filter_map(|entry| {
                let path = entry.unwrap().path();
                let name = self
                    .directory
                    .minus_as_string(path.as_path().to_str().unwrap_or(""));
                if self.regex.is_match(&name) {
                    Some(name)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Accumulate bytes of all files in `self.collect()`
    fn collate(&self) -> Vec<u8> {
        let mut files = self.collect();
        files.sort();
        let mut data: Vec<u8> = vec![];
        for name in &files {
            data.extend(self.directory.read_bytes(name));
        }
        data
    }
}

/// File handle that user can add random bytes (line-formatted or not) to
struct RandomFile {
    inner: File,
}

impl RandomFile {
    /// Size of each line that's being generated
    const LINESIZE: usize = 32;

    /// `create()` file handle located at `at` / `name`
    fn new(at: &AtPath, name: &str) -> Self {
        Self {
            inner: File::create(at.plus(name)).unwrap(),
        }
    }

    fn add_bytes(&mut self, bytes: usize) {
        // Note that just writing random characters isn't enough to cover all
        // cases. We need truly random bytes.
        let mut writer = BufWriter::new(&self.inner);

        // Seed the rng so as to avoid spurious test failures.
        let mut rng = rand::rngs::StdRng::seed_from_u64(123);
        let mut buffer = [0; 1024];
        let mut remaining_size = bytes;

        while remaining_size > 0 {
            let to_write = std::cmp::min(remaining_size, buffer.len());
            let buf = &mut buffer[..to_write];
            rng.fill(buf);
            writer.write_all(buf).unwrap();

            remaining_size -= to_write;
        }
    }

    /// Add n lines each of size `RandomFile::LINESIZE`
    fn add_lines(&mut self, lines: usize) {
        self.add_lines_with_line_size(lines, Self::LINESIZE);
    }

    /// Add n lines each of the given size.
    fn add_lines_with_line_size(&mut self, lines: usize, line_size: usize) {
        let mut n = lines;
        while n > 0 {
            writeln!(self.inner, "{}", random_chars(line_size)).unwrap();
            n -= 1;
        }
    }
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_split_to_non_seekable() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("/dev/stdout", "xaa");

    ucmd.args(&["-"])
        .pipe_in("string")
        .succeeds()
        .stdout_is("string");
}

#[test]
fn test_split_non_existing_file() {
    new_ucmd!()
        .arg("non-existing")
        .fails_with_code(1)
        .stderr_is("split: cannot open 'non-existing' for reading: No such file or directory\n");
}

#[test]
fn test_split_default() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_default";
    RandomFile::new(&at, name).add_lines(2000);
    ucmd.args(&[name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_numeric_prefixed_chunks_by_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_num_prefixed_chunks_by_bytes";
    RandomFile::new(&at, name).add_bytes(10000);
    ucmd.args(&[
        "-d", // --numeric-suffixes
        "-b", // --bytes
        "1000", name, "a",
    ])
    .succeeds();

    let glob = Glob::new(&at, ".", r"a\d\d$");
    assert_eq!(glob.count(), 10);
    for filename in glob.collect() {
        assert_eq!(glob.directory.metadata(&filename).len(), 1000);
    }
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_str_prefixed_chunks_by_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_str_prefixed_chunks_by_bytes";
    RandomFile::new(&at, name).add_bytes(10000);
    // Important that this is less than 1024 since that's our internal buffer
    // size. Good to test that we don't overshoot.
    ucmd.args(&["-b", "1000", name, "b"]).succeeds();

    let glob = Glob::new(&at, ".", r"b[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 10);
    for filename in glob.collect() {
        assert_eq!(glob.directory.metadata(&filename).len(), 1000);
    }
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test short bytes option concatenated with value
#[test]
fn test_split_by_bytes_short_concatenated_with_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_by_bytes_short_concatenated_with_value";
    RandomFile::new(&at, name).add_bytes(10000);
    ucmd.args(&["-b1000", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 10);
    for filename in glob.collect() {
        assert_eq!(glob.directory.metadata(&filename).len(), 1000);
    }
    assert_eq!(glob.collate(), at.read_bytes(name));
}

// This is designed to test what happens when the desired part size is not a
// multiple of the buffer size and we hopefully don't overshoot the desired part
// size.
#[test]
fn test_split_bytes_prime_part_size() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "test_split_bytes_prime_part_size";
    RandomFile::new(&at, name).add_bytes(10000);
    // 1753 is prime and greater than the buffer size, 1024.
    ucmd.args(&["-b", "1753", name, "b"]).succeeds();

    let glob = Glob::new(&at, ".", r"b[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 6);
    let mut fns = glob.collect();
    // glob.collect() is not guaranteed to return in sorted order, so we sort.
    fns.sort();
    #[allow(clippy::needless_range_loop)]
    for i in 0..5 {
        assert_eq!(glob.directory.metadata(&fns[i]).len(), 1753);
    }
    assert_eq!(glob.directory.metadata(&fns[5]).len(), 1235);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_num_prefixed_chunks_by_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_num_prefixed_chunks_by_lines";
    RandomFile::new(&at, name).add_lines(10000);
    ucmd.args(&["-d", "-l", "1000", name, "c"]).succeeds();

    let glob = Glob::new(&at, ".", r"c\d\d$");
    assert_eq!(glob.count(), 10);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_str_prefixed_chunks_by_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_str_prefixed_chunks_by_lines";
    RandomFile::new(&at, name).add_lines(10000);
    ucmd.args(&["-l", "1000", name, "d"]).succeeds();

    let glob = Glob::new(&at, ".", r"d[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 10);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_additional_suffix() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_additional_suffix";
    RandomFile::new(&at, name).add_lines(2000);
    ucmd.args(&["--additional-suffix", ".txt", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]].txt$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_additional_suffix_dir_separator() {
    #[cfg(unix)]
    new_ucmd!()
        .args(&["--additional-suffix", "a/b"])
        .fails()
        .usage_error("invalid suffix 'a/b', contains directory separator");

    #[cfg(windows)]
    new_ucmd!()
        .args(&["--additional-suffix", "a\\b"])
        .fails()
        .usage_error("invalid suffix 'a\\b', contains directory separator");
}

#[test]
fn test_split_additional_suffix_hyphen_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_additional_suffix";
    RandomFile::new(&at, name).add_lines(2000);
    ucmd.args(&["--additional-suffix", "-300", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]-300$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[rstest]
#[case::elide_empty_files("-e")]
#[case::unbuffered("-u")]
#[case::verbose("--verbose")]
fn test_split_repeated_flag(#[case] flag: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "1\n2\n");
    ucmd.args(&[flag, flag, "in"]).succeeds();
    assert_eq!(at.read("xaa"), "1\n2\n");
}

#[rstest]
#[case::suffix_length(&["-a", "3", "-a", "1"], "xa")]
#[case::additional_suffix(&["--additional-suffix=.a", "--additional-suffix=.b"], "xaa.b")]
fn test_split_repeated_option_keeps_last(#[case] args: &[&str], #[case] file: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "1\n");
    ucmd.args(args).arg("in").succeeds();
    assert_eq!(at.read(file), "1\n");
}

#[rstest]
#[case::bytes(&["-b", "2", "-b", "3"])]
#[case::line_bytes(&["-C", "2", "-C", "3"])]
#[case::lines(&["-l", "2", "-l", "3"])]
#[case::number(&["-n", "2", "-n", "3"])]
fn test_split_repeated_strategy_fails(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "1\n");
    ucmd.args(args).arg("in").fails_with_code(1);
}

// note: the test_filter* tests below are unix-only
// windows support has been waived for now because of the difficulty of getting
// the `cmd` call right
// see https://github.com/rust-lang/rust/issues/29494

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_filter_repeated_keeps_last() {
    new_ucmd!()
        .args(&["--filter=echo first", "--filter=cat"])
        .pipe_in("1\n")
        .succeeds()
        .stdout_is("1\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_filter() {
    // like `test_split_default()` but run a command before writing
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "filtered";
    let n_lines = 3;
    RandomFile::new(&at, name).add_lines(n_lines);

    // change all characters to 'i'
    ucmd.args(&["--filter=sed s/./i/g > $FILE", name])
        .succeeds();

    // assert all characters are 'i' / no character is not 'i'
    // (assert that command succeeded)
    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert!(!glob.collate().iter().any(|&c| {
        // is not i
        c != (b'i')
            // is not newline
            && c != (b'\n')
    }));
}

#[test]
#[cfg(unix)]
fn test_filter_with_env_var_set() {
    // This test will ensure that if $FILE is already set in split's environment, --filter still
    // sets it to each output file name
    // implemented like `test_split_default()` but run a command before writing
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "filtered";
    let n_lines = 3;
    RandomFile::new(&at, name).add_lines(n_lines);

    ucmd.env("FILE", "some-value")
        .args(&[format!("--filter={}", "cat > $FILE").as_str(), name])
        .succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::lines(&["-l1"], "executing with FILE=xaa\nexecuting with FILE=xab\n")]
#[case::bytes(&["-b2"], "executing with FILE=xaa\nexecuting with FILE=xab\n")]
#[case::line_bytes(&["-C2"], "executing with FILE=xaa\nexecuting with FILE=xab\n")]
#[case::quoted_prefix(&["-l1", "-", "x y"], "executing with FILE='x yaa'\nexecuting with FILE='x yab'\n")]
#[cfg(unix)]
fn test_filter_verbose(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(&["--verbose", "--filter=cat > /dev/null"])
        .args(args)
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_only(expected);
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_filter_command_fails() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "filter-will-fail";
    RandomFile::new(&at, name).add_lines(4);

    ucmd.args(&["--filter=/a/path/that/totally/does/not/exist", name])
        .fails();
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::lines("-l1")]
#[case::bytes("-b2")]
#[case::line_bytes("-C2")]
#[cfg(unix)]
fn test_filter_exit_status_stops_split(#[case] mode: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "a\nb\nc\n");
    let filter = "cat > /dev/null; echo $FILE >> calls; exit 5";
    ucmd.args(&[mode, &format!("--filter={filter}"), "in"])
        .fails_with_code(5)
        .stderr_only(format!(
            "split: with FILE=xaa, exit 5 from command: {filter}\n"
        ));
    assert_eq!(at.read("calls"), "xaa\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::lines(&["-l1"])]
#[case::bytes(&["-b100000"])]
#[case::line_bytes(&["-C100000"])]
#[case::chunks(&["-n", "2"])]
#[cfg(unix)]
fn test_filter_exit_status_without_reading_input(#[case] mode: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    // More than a pipe holds, so the write fails once the filter has exited.
    at.write("in", &"a\n".repeat(150_000));
    ucmd.args(mode)
        .args(&["--filter=exit 5", "in"])
        .fails_with_code(5)
        .stderr_only("split: with FILE=xaa, exit 5 from command: exit 5\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::all_fail("exit 5", 5, "xaa")]
#[case::second_fails("[ $FILE = xab ] && exit 6; exit 0", 6, "xab")]
#[cfg(unix)]
fn test_filter_exit_status_round_robin(
    #[case] status: &str,
    #[case] code: i32,
    #[case] file: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "a\nb\nc\n");
    let filter = format!("cat > /dev/null; echo $FILE >> calls; {status}");
    ucmd.args(&["-n", "r/2", &format!("--filter={filter}"), "in"])
        .fails_with_code(code)
        .stderr_only(format!(
            "split: with FILE={file}, exit {code} from command: {filter}\n"
        ));
    assert_eq!(at.read("calls"), "xaa\nxab\n");
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_filter_killed_by_signal() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "a\nb\n");
    let filter = "cat > /dev/null; kill -KILL $$";
    ucmd.args(&["-l1", &format!("--filter={filter}"), "in"])
        .fails_with_code(128 + 9)
        .stderr_only(format!(
            "split: with FILE=xaa, signal KILL from command: {filter}\n"
        ));
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
#[cfg(unix)]
fn test_filter_killed_by_sigpipe_is_ignored() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "a\nb\n");
    ucmd.args(&["-l1", "--filter=cat > /dev/null; exec kill -PIPE $$", "in"])
        .succeeds()
        .no_output();
}

#[test]
#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
fn test_filter_broken_pipe() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "filter-big-input";

    RandomFile::new(&at, name).add_lines(1024 * 10);
    ucmd.args(&["--filter=head -c1 > /dev/null", "-n", "r/1", name])
        .succeeds();
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_round_robin_filter_exiting_early_keeps_other_records() {
    let (at, mut ucmd) = at_and_ucmd!();
    // The first record exceeds the pipe capacity, so split observes the filter closing.
    let mut input = "x".repeat(2 * 1024 * 1024);
    input.push_str("\n2\n3\n4\n5\n6\n");
    at.write("input", &input);

    ucmd.args(&[
        "-n",
        "r/2",
        r#"--filter=if [ "$FILE" = xab ]; then cat > "$FILE"; fi"#,
        "input",
    ])
    .succeeds()
    .no_output();

    assert_eq!(at.read("xab"), "2\n4\n6\n");
}

#[test]
#[cfg(unix)]
fn test_filter_with_kth_chunk() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .args(&["--filter='some'", "--number=1/2"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .no_stdout()
        .stderr_contains("--filter does not process a chunk extracted to stdout");
    scene
        .ucmd()
        .args(&["--filter='some'", "--number=l/1/2"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .no_stdout()
        .stderr_contains("--filter does not process a chunk extracted to stdout");
    scene
        .ucmd()
        .args(&["--filter='some'", "--number=r/1/2"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .no_stdout()
        .stderr_contains("--filter does not process a chunk extracted to stdout");
}

#[test]
fn test_split_lines_number() {
    // Test if stdout/stderr for '--lines' option is correct
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    scene
        .ucmd()
        .args(&["--lines", "2", "file"])
        .succeeds()
        .no_output();
    scene
        .ucmd()
        .args(&["--lines", "0", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '0'\n");
    scene
        .ucmd()
        .args(&["-0", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '0'\n");
    scene
        .ucmd()
        .args(&["--lines", "00", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '00'\n");
    scene
        .ucmd()
        .args(&["-00", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '0'\n");
    scene
        .ucmd()
        .args(&["--lines", "2fb", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '2fb'\n");
    scene
        .ucmd()
        .args(&["--lines", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: 'file'\n");
}

/// The line count is a plain decimal number, not a SIZE like `-b` takes.
#[test]
fn test_split_lines_number_is_decimal() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let name = "lines-decimal";
    RandomFile::new(at, name).add_lines(20);
    let glob = Glob::new(at, ".", r"x[[:alpha:]][[:alpha:]]$");

    // A leading zero does not make the count octal, in `-l` or the
    // obsolete `-NUMBER` form, and a leading `+` is allowed.
    for (args, chunks) in [
        (&["-l", "010"][..], 2),
        (&["-010"][..], 2),
        (&["-l", "+5"][..], 4),
        (&["-l", " 5"][..], 4),
    ] {
        scene.ucmd().args(args).arg(name).succeeds().no_output();
        assert_eq!(glob.count(), chunks);
        assert_eq!(glob.collate(), at.read_bytes(name));
        for file in glob.collect() {
            at.remove(&file);
        }
    }

    scene
        .ucmd()
        .args(&["-l", "0", name])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '0'\n");

    for count in ["1k", "1K", "0x10", "1e2", "5b"] {
        scene
            .ucmd()
            .args(&["-l", count, name])
            .fails_with_code(1)
            .stderr_only(format!("split: invalid number of lines: '{count}'\n"));
    }
}

/// Test interference between split line size and IO buffer capacity.
/// See issue #7869.
#[test]
fn test_split_lines_interfere_with_io_buf_capacity() {
    let buf_capacity = BufWriter::new(Vec::new()).capacity();
    // We intentionally set the line size to be less than the IO write buffer
    // capacity. This is to trigger the condition where after the first split
    // file is written, there are still bytes left in the buffer. We then
    // test that those bytes are written to the next split file.
    let line_size = buf_capacity - 2;

    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_lines_interfere_with_io_buf_capacity";
    RandomFile::new(&at, name).add_lines_with_line_size(2, line_size);
    ucmd.args(&["-l", "1", name]).succeeds();

    // Note that `lines_size` doesn't take the trailing newline into account,
    // we add 1 for adjustment.
    assert_eq!(at.read("xaa").len(), line_size + 1);
    assert_eq!(at.read("xab").len(), line_size + 1);
}

/// Test short lines option with value concatenated
#[test]
fn test_split_lines_short_concatenated_with_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_num_prefixed_chunks_by_lines";
    RandomFile::new(&at, name).add_lines(10000);
    ucmd.args(&["-l1000", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 10);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for obsolete lines option standalone
#[test]
fn test_split_obs_lines_standalone() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "obs-lines-standalone";
    RandomFile::new(&at, name).add_lines(4);
    ucmd.args(&["-2", name]).succeeds().no_output();
    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for obsolete lines option standalone overflow
#[test]
fn test_split_obs_lines_standalone_overflow() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "obs-lines-standalone";
    RandomFile::new(&at, name).add_lines(4);
    ucmd.args(&["-99999999999999999991", name])
        .succeeds()
        .no_output();
    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 1);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for obsolete lines option as part of invalid combined short options
#[test]
fn test_split_obs_lines_within_invalid_combined_shorts() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");

    ucmd.args(&["-2fb", "file"])
        .fails_with_code(1)
        .stderr_contains("error: unexpected argument '-f' found\n");
}

/// Test for obsolete lines option as part of combined short options
#[test]
fn test_split_obs_lines_within_combined_shorts() {
    let (at, mut ucmd) = at_and_ucmd!();

    let name = "obs-lines-within-shorts";
    RandomFile::new(&at, name).add_lines(400);

    ucmd.args(&["-x200de", name]).succeeds().no_output();
    let glob = Glob::new(&at, ".", r"x\d\d$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Digits that are the value of an option in the same combined short options,
/// as in `-dn10`, are not an obsolete lines option
#[test]
fn test_split_option_value_within_combined_shorts() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "option-value-within-shorts";
    RandomFile::new(&at, name).add_lines(100);

    ucmd.args(&["-dn10", name]).succeeds().no_output();
    let glob = Glob::new(&at, ".", r"x\d\d$");
    assert_eq!(glob.count(), 10);
    assert_eq!(glob.collate(), at.read_bytes(name));

    let (at, mut ucmd) = at_and_ucmd!();
    RandomFile::new(&at, name).add_lines(100);

    ucmd.args(&["-xl25", name]).succeeds().no_output();
    let glob = Glob::new(&at, ".", r"x[[:xdigit:]]{2}$");
    assert_eq!(glob.count(), 4);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for obsolete lines option as part of combined short options with tailing suffix length with value
#[test]
fn test_split_obs_lines_within_combined_shorts_tailing_suffix_length() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "obs-lines-combined-shorts-tailing-suffix-length";
    RandomFile::new(&at, name).add_lines(1000);

    ucmd.args(&["-d200a4", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x\d\d\d\d$");
    assert_eq!(glob.count(), 5);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for obsolete lines option starts as part of combined short options
#[test]
fn test_split_obs_lines_starts_combined_shorts() {
    let (at, mut ucmd) = at_and_ucmd!();

    let name = "obs-lines-starts-shorts";
    RandomFile::new(&at, name).add_lines(400);

    ucmd.args(&["-200xd", name]).succeeds().no_output();

    let glob = Glob::new(&at, ".", r"x\d\d$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for using both obsolete lines (standalone) option and short/long lines option simultaneously
#[test]
fn test_split_both_lines_and_obs_lines_standalone() {
    // This test will ensure that:
    // if both lines option '-l' or '--lines' (with value) and obsolete lines option '-100' are used - it fails
    // if standalone lines option is used incorrectly and treated as a hyphen prefixed value of other option - it fails
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    scene
        .ucmd()
        .args(&["-l", "2", "-2", "file"])
        .fails_with_code(1)
        .stderr_contains("split: cannot split in more than one way\n");
    scene
        .ucmd()
        .args(&["--lines", "2", "-2", "file"])
        .fails_with_code(1)
        .stderr_contains("split: cannot split in more than one way\n");
}

/// Test for using obsolete lines option incorrectly, so it is treated as a hyphen prefixed value of other option
#[test]
fn test_split_obs_lines_as_other_option_value() {
    // This test will ensure that:
    // if obsolete lines option is used incorrectly and treated as a hyphen prefixed value of other option - it fails
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    scene
        .ucmd()
        .args(&["--lines", "-200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of lines: '-200'\n");
    scene
        .ucmd()
        .args(&["-l", "-200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of lines: '-200'\n");
    scene
        .ucmd()
        .args(&["-a", "-200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid suffix length: '-200'\n");
    scene
        .ucmd()
        .args(&["--suffix-length", "-d200e", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid suffix length: '-d200e'\n");
    scene
        .ucmd()
        .args(&["-C", "-200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of bytes: '-200'\n");
    scene
        .ucmd()
        .args(&["--line-bytes", "-x200a4", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of bytes: '-x200a4'\n");
    scene
        .ucmd()
        .args(&["-b", "-200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of bytes: '-200'\n");
    scene
        .ucmd()
        .args(&["--bytes", "-200xd", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of bytes: '-200xd'\n");
    scene
        .ucmd()
        .args(&["-n", "-200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of chunks: '-200'\n");
    scene
        .ucmd()
        .args(&["--number", "-e200", "file"])
        .fails_with_code(1)
        .stderr_contains("split: invalid number of chunks: '-e200'\n");
}

/// A short option that requires value at the end of combined short options, as in `-dl`,
/// takes the following hyphen prefixed argument as its value
#[test]
fn test_split_obs_lines_as_value_of_option_ending_combined_shorts() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    scene
        .ucmd()
        .args(&["-dl", "-200", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of lines: '-200'\n");
    scene
        .ucmd()
        .args(&["-xa", "-200", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid suffix length: '-200'\n");
    // `-a` takes `2l` as its value here, so `-5` is not the value of `-l`
    scene
        .ucmd()
        .args(&["-a2l", "-5", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid suffix length: '2l'\n");
}

#[test]
fn test_split_chunks_by_line_or_round_robin_zero_chunks() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("file", "a\nb\nc\nd\n");
    scene
        .ucmd()
        .args(&["-n", "l/0", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of chunks: '0'\n");
    scene
        .ucmd()
        .args(&["-n", "r/0", "file"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of chunks: '0'\n");
}

/// Test for using more than one obsolete lines option (standalone)
/// last one wins
#[test]
fn test_split_multiple_obs_lines_standalone() {
    let (at, mut ucmd) = at_and_ucmd!();

    let name = "multiple-obs-lines";
    RandomFile::new(&at, name).add_lines(400);

    ucmd.args(&["-3000", "-200", name]).succeeds().no_output();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for using more than one obsolete lines option within combined shorts
/// last one wins
#[test]
fn test_split_multiple_obs_lines_within_combined() {
    let (at, mut ucmd) = at_and_ucmd!();

    let name = "multiple-obs-lines";
    RandomFile::new(&at, name).add_lines(400);

    ucmd.args(&["-d5000x", "-e200d", name])
        .succeeds()
        .no_output();

    let glob = Glob::new(&at, ".", r"x\d\d$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

/// Test for using both obsolete lines option within combined shorts with conflicting -n option simultaneously
#[test]
fn test_split_obs_lines_within_combined_with_number() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");

    scene
        .ucmd()
        .args(&["-3dxen", "4", "file"])
        .fails_with_code(1)
        .stderr_contains("split: cannot split in more than one way\n");
    scene
        .ucmd()
        .args(&["-dxe30n", "4", "file"])
        .fails_with_code(1)
        .stderr_contains("split: cannot split in more than one way\n");
}

#[test]
fn test_split_invalid_bytes_size() {
    new_ucmd!()
        .args(&["-b", "1024W"])
        .fails_with_code(1)
        .stderr_only("split: invalid number of bytes: '1024W'\n");
    #[cfg(target_pointer_width = "32")]
    {
        let sizes = ["1000G", "10T"];
        for size in &sizes {
            new_ucmd!().args(&["-b", size]).succeeds();
        }
    }
}

#[test]
fn test_split_overflow_bytes_size() {
    let (at, mut ucmd) = at_and_ucmd!();

    let name = "test_split_overflow_bytes_size";
    RandomFile::new(&at, name).add_bytes(1000);

    ucmd.args(&["-b", "1Y", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 1);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_stdin_num_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.args(&["--number=1"]).pipe_in("").succeeds();

    assert_eq!(at.read("xaa"), "");
    assert!(!at.plus("xab").exists());
}

#[test]
fn test_split_stdin_num_kth_chunk() {
    new_ucmd!()
        .args(&["--number=1/2"])
        .pipe_in("1\n2\n3\n4\n5\n")
        .succeeds()
        .stdout_only("1\n2\n3");
}

#[test]
fn test_split_stdin_num_line_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=l/2"])
        .pipe_in("1\n2\n3\n4\n5\n")
        .succeeds();
    assert_eq!(at.read("xaa"), "1\n2\n3\n");
    assert_eq!(at.read("xab"), "4\n5\n");
    assert!(!at.plus("xac").exists());
}

#[test]
fn test_split_stdin_num_kth_line_chunk() {
    new_ucmd!()
        .args(&["--number=l/2/5"])
        .pipe_in("1\n2\n3\n4\n5\n")
        .succeeds()
        .stdout_only("2\n");
}

/// Test for the default suffix length behavior: dynamically increasing size.
#[test]
fn test_alphabetic_dynamic_suffix_length() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Split into chunks of one byte each.
    //
    // The input file has (26^2) - 26 + 1 = 651 bytes. This is just
    // enough to force `split` to dynamically increase the length of
    // the filename for the very last chunk.
    //
    // We expect the output files to be named
    //
    //     xaa, xab, xac, ..., xyx, xyy, xyz, xzaaa
    //
    ucmd.args(&["-b", "1", "sixhundredfiftyonebytes.txt"])
        .succeeds();
    for i in b'a'..=b'y' {
        for j in b'a'..=b'z' {
            let filename = format!("x{}{}", i as char, j as char);
            let contents = at.read(&filename);
            assert_eq!(contents, "a");
        }
    }
    assert_eq!(at.read("xzaaa"), "a");
}

/// Test for the default suffix length behavior: dynamically increasing size.
#[test]
fn test_numeric_dynamic_suffix_length() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Split into chunks of one byte each, use numbers instead of
    // letters as file suffixes.
    //
    // The input file has (10^2) - 10 + 1 = 91 bytes. This is just
    // enough to force `split` to dynamically increase the length of
    // the filename for the very last chunk.
    //
    //     x00, x01, x02, ..., x87, x88, x89, x9000
    //
    ucmd.args(&["-d", "-b", "1", "ninetyonebytes.txt"])
        .succeeds();
    for i in 0..90 {
        let filename = format!("x{i:02}");
        let contents = at.read(&filename);
        assert_eq!(contents, "a");
    }
    assert_eq!(at.read("x9000"), "a");
}

#[test]
fn test_hex_dynamic_suffix_length() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Split into chunks of one byte each, use hexadecimal digits
    // instead of letters as file suffixes.
    //
    // The input file has (16^2) - 16 + 1 = 241 bytes. This is just
    // enough to force `split` to dynamically increase the length of
    // the filename for the very last chunk.
    //
    //     x00, x01, x02, ..., xed, xee, xef, xf000
    //
    ucmd.args(&["-x", "-b", "1", "twohundredfortyonebytes.txt"])
        .succeeds();
    for i in 0..240 {
        let filename = format!("x{i:02x}");
        let contents = at.read(&filename);
        assert_eq!(contents, "a");
    }
    assert_eq!(at.read("xf000"), "a");
}

/// Test for dynamic suffix length (auto-widening) disabled when suffix start number is specified
#[test]
fn test_dynamic_suffix_length_off_with_suffix_start() {
    new_ucmd!()
        .args(&["-b", "1", "--numeric-suffixes=89", "ninetyonebytes.txt"])
        .fails()
        .stderr_only("split: output file suffixes exhausted\n");
}

/// Test for dynamic suffix length (auto-widening) enabled when suffix start number is NOT specified
#[test]
fn test_dynamic_suffix_length_on_with_suffix_start_no_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-b", "1", "--numeric-suffixes", "ninetyonebytes.txt"])
        .succeeds();
    assert_eq!(at.read("x9000"), "a");
}

/// Test for suffix auto-width with --number strategy and suffix start number
#[test]
fn test_suffix_auto_width_with_number() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--numeric-suffixes=1", "--number=r/100", "fivelines.txt"])
        .succeeds();
    let glob = Glob::new(&at, ".", r"x\d\d\d$");
    assert_eq!(glob.count(), 100);
    assert_eq!(glob.collate(), at.read_bytes("fivelines.txt"));
    assert_eq!(at.read("x001"), "1\n");
    assert_eq!(at.read("x100"), "");

    new_ucmd!()
        .args(&["--numeric-suffixes=100", "--number=r/100", "fivelines.txt"])
        .fails();
}

/// Test that a suffix start value too large for the suffix length is rejected
/// before the input is read, even when the input is empty
#[rstest]
#[case::numeric(&["--numeric-suffixes=100"], "")]
#[case::numeric_with_input(&["--numeric-suffixes=100"], "a\n")]
#[case::hex(&["--hex-suffixes=100"], "")]
#[case::hex_with_input(&["--hex-suffixes=100"], "a\n")]
#[case::length_1(&["-a", "1", "--numeric-suffixes=10"], "")]
#[case::length_0(&["-a", "0", "--numeric-suffixes=100"], "")]
#[case::number(&["-n", "2", "--numeric-suffixes=100"], "")]
#[case::number_with_input(&["-n", "2", "--numeric-suffixes=100"], "a\n")]
#[case::number_round_robin(&["-n", "r/2", "--hex-suffixes=100"], "")]
fn test_suffix_start_too_large(#[case] args: &[&str], #[case] input: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .ignore_stdin_write_error()
        .fails()
        .usage_error("numerical suffix start value is too large for the suffix length");
}

/// Test that the suffix start value is checked before the input is opened
#[test]
fn test_suffix_start_too_large_missing_input() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--numeric-suffixes=100", "non-existing"])
        .fails()
        .usage_error("numerical suffix start value is too large for the suffix length");
    assert!(!at.file_exists("x100"));
}

#[rstest]
#[case::plus(
    "--numeric-suffixes=+5",
    "'+5': invalid start value for numerical suffix"
)]
#[case::hex_plus(
    "--hex-suffixes=+5",
    "'+5': invalid start value for hexadecimal suffix"
)]
#[case::minus(
    "--numeric-suffixes=-1",
    "'-1': invalid start value for numerical suffix"
)]
#[case::blank(
    "--numeric-suffixes= 5",
    "' 5': invalid start value for numerical suffix"
)]
#[case::not_hex(
    "--hex-suffixes=zz",
    "'zz': invalid start value for hexadecimal suffix"
)]
#[case::overflow(
    "--numeric-suffixes=99999999999999999999",
    "numerical suffix start value is too large for the suffix length"
)]
#[case::hex_overflow(
    "--hex-suffixes=ffffffffffffffffff",
    "numerical suffix start value is too large for the suffix length"
)]
fn test_invalid_suffix_start(#[case] arg: &str, #[case] error: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(arg).fails().usage_error(error);
    assert!(!at.file_exists("x05"));
}

#[rstest]
#[case::numeric("--numeric-suffixes=")]
#[case::hex("--hex-suffixes=")]
fn test_empty_suffix_start_is_zero(#[case] arg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(arg).pipe_in("a\n").succeeds().no_output();
    assert_eq!(at.read("x00"), "a\n");
}

/// Test that a suffix start at or past the number of chunks is not checked
/// against the auto-width suffix length, but against the default one
#[test]
fn test_suffix_start_past_number_of_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "2", "--numeric-suffixes=98", "fivelines.txt"])
        .succeeds();
    assert_eq!(at.read("x98") + &at.read("x99"), at.read("fivelines.txt"));

    new_ucmd!()
        .args(&["-n", "2", "--numeric-suffixes=99", "fivelines.txt"])
        .fails()
        .stderr_only("split: output file suffixes exhausted\n");
}

/// Test that a suffix start below a huge number of chunks does not overflow
/// the auto-width suffix length calculation
#[rstest]
#[case::numeric("r/1/18446744073709551615", "--numeric-suffixes=5")]
#[case::hex("l/1/18446744073709551615", "--hex-suffixes=5")]
fn test_suffix_start_with_huge_number_of_chunks(#[case] number: &str, #[case] suffix: &str) {
    new_ucmd!()
        .args(&["-n", number, suffix, "fivelines.txt"])
        .succeeds()
        .stdout_only("1\n");
}

/// Test for edge case of specifying 0 for suffix length
#[test]
fn test_suffix_length_zero() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&[
        "--numeric-suffixes=1",
        "--number=r/100",
        "-a",
        "0",
        "fivelines.txt",
    ])
    .succeeds();
    let glob = Glob::new(&at, ".", r"x\d\d\d$");
    assert_eq!(glob.count(), 100);

    new_ucmd!()
        .args(&[
            "--numeric-suffixes=100",
            "--number=r/100",
            "-a",
            "0",
            "fivelines.txt",
        ])
        .fails();

    new_ucmd!()
        .args(&[
            "-b",
            "1",
            "--numeric-suffixes=89",
            "-a",
            "0",
            "ninetyonebytes.txt",
        ])
        .fails()
        .stderr_only("split: output file suffixes exhausted\n");
}

#[test]
fn test_suffix_length_zero_with_number_uses_default_length() {
    // `-a 0` is the same as no `-a`, so the suffixes start at length 2
    // even when a shorter suffix would fit the number of chunks.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n2", "-a0", "fivelines.txt"]).succeeds();
    assert!(at.file_exists("xaa"));
    assert!(at.file_exists("xab"));
    assert!(!at.file_exists("xa"));

    let (at, mut ucmd) = at_and_ucmd!();
    let args = ["-d", "-n10", "-a0", "fivelines.txt"];
    ucmd.args(&args).succeeds();
    assert!(at.file_exists("x00"));
    assert!(at.file_exists("x09"));
    assert!(!at.file_exists("x0"));
}

#[test]
fn test_suffixes_exhausted() {
    new_ucmd!()
        .args(&["-b", "1", "-a", "1", "asciilowercase.txt"])
        .fails()
        .stderr_only("split: output file suffixes exhausted\n");
}

#[test]
fn test_suffix_length_req() {
    new_ucmd!()
        .args(&["-n", "100", "-a", "1", "asciilowercase.txt"])
        .fails()
        .stderr_only("split: the suffix length needs to be at least 2\n");
}

#[test]
fn test_suffix_length_req_huge_chunk_count() {
    // The suffix start plus a chunk count near u64::MAX used to overflow.
    for (suffixes, required) in [("--numeric-suffixes=5", 20), ("--hex-suffixes=5", 16)] {
        new_ucmd!()
            .args(&[
                "-n",
                "18446744073709551615",
                suffixes,
                "-a",
                "2",
                "asciilowercase.txt",
            ])
            .fails()
            .stderr_only(format!(
                "split: the suffix length needs to be at least {required}\n"
            ));
    }
}

// Chunk counts around a power of the radix that f64 cannot tell apart from it.
#[rstest]
#[case::decimal(&["-d", "-a", "16", "-n", "1/10000000000000001"], 17)]
#[case::hex(&["-x", "-a", "13", "-n", "1/4503599627370497"], 14)]
#[case::alphabetic(&["-a", "11", "-n", "1/3670344486987777"], 12)]
fn test_suffix_length_req_just_above_radix_power(#[case] args: &[&str], #[case] required: usize) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("empty");

    ucmd.args(args)
        .arg("empty")
        .fails_with_code(1)
        .stderr_only(format!(
            "split: the suffix length needs to be at least {required}\n"
        ));
}

#[rstest]
#[case::decimal(&["-d", "-a", "16", "-n", "1/10000000000000000"])]
#[case::hex(&["-x", "-a", "13", "-n", "1/4503599627370496"])]
#[case::alphabetic(&["-a", "11", "-n", "1/3670344486987776"])]
fn test_suffix_length_enough_at_radix_power(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("empty");

    ucmd.args(args).arg("empty").succeeds().no_output();
}

#[test]
fn test_large_suffix_length_is_rejected() {
    new_ucmd!()
        .args(&["-a", "66542562175252"])
        .fails_with_code(1)
        .stderr_only("split: invalid suffix length: '66542562175252'\n");
}

#[test]
fn test_verbose() {
    new_ucmd!()
        .args(&["-b", "5", "--verbose", "asciilowercase.txt"])
        .succeeds()
        .stdout_only(
            "creating file 'xaa'
creating file 'xab'
creating file 'xac'
creating file 'xad'
creating file 'xae'
creating file 'xaf'
",
        );
}

#[test]
fn test_number_n() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "5", "asciilowercase.txt"]).succeeds();
    assert_eq!(at.read("xaa"), "abcdef");
    assert_eq!(at.read("xab"), "ghijkl");
    assert_eq!(at.read("xac"), "mnopq");
    assert_eq!(at.read("xad"), "rstuv");
    assert_eq!(at.read("xae"), "wxyz\n");
    #[cfg(all(unix, not(wasi_runner)))]
    new_ucmd!()
        .args(&["--number=100", "/dev/null"])
        .succeeds()
        .stdout_only("");
}

#[test]
fn test_number_kth_of_n() {
    new_ucmd!()
        .args(&["--number=3/5", "asciilowercase.txt"])
        .succeeds()
        .stdout_only("mnopq");
    new_ucmd!()
        .args(&["--number=5/5", "asciilowercase.txt"])
        .succeeds()
        .stdout_only("wxyz\n");
    new_ucmd!()
        .args(&["-e", "--number=99/100", "asciilowercase.txt"])
        .succeeds()
        .stdout_only("");
    #[cfg(all(unix, not(wasi_runner)))]
    new_ucmd!()
        .args(&["--number=3/10", "/dev/null"])
        .succeeds()
        .stdout_only("");
    new_ucmd!()
        .args(&[
            "--number=r/9223372036854775807/18446744073709551615",
            "asciilowercase.txt",
        ])
        .succeeds()
        .stdout_only("");
    new_ucmd!()
        .args(&["--number=0/5", "asciilowercase.txt"])
        .fails()
        .stderr_contains("split: invalid chunk number: '0'");
    new_ucmd!()
        .args(&["--number=10/5", "asciilowercase.txt"])
        .fails()
        .stderr_contains("split: invalid chunk number: '10'");
    new_ucmd!()
        .args(&[
            "--number=9223372036854775807/18446744073709551616",
            "asciilowercase.txt",
        ])
        .fails()
        .stderr_contains("split: invalid number of chunks: '18446744073709551616'");
}

#[test]
fn test_number_kth_of_n_round_robin() {
    new_ucmd!()
        .args(&["--number", "r/2/3", "fivelines.txt"])
        .succeeds()
        .stdout_only("2\n5\n");
    new_ucmd!()
        .args(&["--number", "r/1/4", "fivelines.txt"])
        .succeeds()
        .stdout_only("1\n5\n");
    new_ucmd!()
        .args(&["-e", "--number", "r/7/7", "fivelines.txt"])
        .succeeds()
        .stdout_only("");
    new_ucmd!()
        .args(&["--number", "r/1/4294967296", "fivelines.txt"])
        .succeeds()
        .stdout_only("1\n");
    new_ucmd!()
        .args(&[
            "--number",
            "r/9223372036854775807/18446744073709551615",
            "fivelines.txt",
        ])
        .succeeds()
        .stdout_only("");
    new_ucmd!()
        .args(&[
            "--number",
            "r/9223372036854775807/18446744073709551616",
            "fivelines.txt",
        ])
        .fails()
        .stderr_contains("split: invalid number of chunks: '18446744073709551616'");
    new_ucmd!()
        .args(&["--number", "r/0/3", "fivelines.txt"])
        .fails()
        .stderr_contains("split: invalid chunk number: '0'");
    new_ucmd!()
        .args(&["--number", "r/10/3", "fivelines.txt"])
        .fails()
        .stderr_contains("split: invalid chunk number: '10'");
}

/// The chunk number and count of `-n` are plain decimal numbers: a leading
/// zero does not make them octal, and blanks and a `+` may come before them.
#[rstest]
#[case::leading_zeros("010/010", "z\n")]
#[case::leading_zero_with_eight_and_nine("09/10", "xy")]
#[case::blanks(" 2/\t5", "ghijkl")]
#[case::plus_signs("+2/+5", "ghijkl")]
fn test_number_kth_of_n_is_decimal(#[case] number: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(&["-n", number, "asciilowercase.txt"])
        .succeeds()
        .stdout_only(expected);
}

/// Unlike a SIZE, the numbers of `-n` take no multiplier suffix and no hex.
#[rstest]
#[case::suffix("1/5k", "split: invalid number of chunks: '5k'\n")]
#[case::block_suffix("1/5b", "split: invalid number of chunks: '5b'\n")]
#[case::hex("1/0x5", "split: invalid number of chunks: '0x5'\n")]
#[case::lines_suffix("l/1/5K", "split: invalid number of chunks: '5K'\n")]
#[case::round_robin_hex("r/1/0x5", "split: invalid number of chunks: '0x5'\n")]
fn test_number_rejects_size_syntax(#[case] number: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(&["-n", number, "asciilowercase.txt"])
        .fails_with_code(1)
        .stderr_only(expected);
}

#[test]
fn test_split_number_with_io_blksize() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "5", "asciilowercase.txt", "---io-blksize", "1024"])
        .succeeds();
    assert_eq!(at.read("xaa"), "abcdef");
    assert_eq!(at.read("xab"), "ghijkl");
    assert_eq!(at.read("xac"), "mnopq");
    assert_eq!(at.read("xad"), "rstuv");
    assert_eq!(at.read("xae"), "wxyz\n");
}

/// A small `--io-blksize` forces reads that split lines across buffers and
/// chunk boundaries that fall in the middle of a read, rather than aligning
/// with it.
#[test]
fn test_split_lines_with_small_io_blksize() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-l", "2", "---io-blksize", "5"])
        .pipe_in("1\n2\n3\n4\n5\n6\n")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n2\n");
    assert_eq!(at.read("xab"), "3\n4\n");
    assert_eq!(at.read("xac"), "5\n6\n");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_default_with_io_blksize() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_default_with_io_blksize";
    RandomFile::new(&at, name).add_lines(2000);
    ucmd.args(&[name, "---io-blksize", "2M"]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 2);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_split_invalid_io_blksize() {
    new_ucmd!()
        .args(&["---io-blksize=XYZ", "threebytes.txt"])
        .fails()
        .stderr_only("split: invalid IO block size: 'XYZ'\n");
    new_ucmd!()
        .args(&["---io-blksize=5000000000", "threebytes.txt"])
        .fails()
        .stderr_only("split: invalid IO block size: '5000000000'\n");
    #[cfg(target_pointer_width = "32")]
    new_ucmd!()
        .args(&["---io-blksize=2146435072", "threebytes.txt"])
        .fails()
        .stderr_only("split: invalid IO block size: '2146435072'\n");
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_split_number_oversized_stdin() {
    new_ucmd!()
        .args(&["--number=1/4"])
        .pipe_in_fixture("sixhundredfiftyonebytes.txt")
        .succeeds()
        .stdout_only("a".repeat(163));
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_split_number_by_lines_oversized_stdin() {
    new_ucmd!()
        .args(&["--number=l/1/4"])
        .pipe_in("x\n".repeat(300))
        .succeeds()
        .stdout_only("x\n".repeat(75));
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_split_number_piped_stdin_files() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    scene
        .ucmd()
        .args(&["-n", "3"])
        .pipe_in("a".repeat(651))
        .succeeds()
        .no_output();
    assert!(at.file_exists("xaa"));
    assert!(at.file_exists("xab"));
    assert!(at.file_exists("xac"));
    assert_eq!(at.read("xaa"), "a".repeat(217));
    assert_eq!(at.read("xab"), "a".repeat(217));
    assert_eq!(at.read("xac"), "a".repeat(217));
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_split_number_lines_piped_stdin_files() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    scene
        .ucmd()
        .args(&["-n", "l/3"])
        .pipe_in("x\n".repeat(300))
        .succeeds()
        .no_output();
    assert!(at.file_exists("xaa"));
    assert!(at.file_exists("xab"));
    assert!(at.file_exists("xac"));
    assert_eq!(at.read("xaa"), "x\n".repeat(100));
    assert_eq!(at.read("xab"), "x\n".repeat(100));
    assert_eq!(at.read("xac"), "x\n".repeat(100));
}

#[test]
fn test_invalid_suffix_length() {
    new_ucmd!()
        .args(&["-a", "xyz"])
        .fails()
        .no_stdout()
        .stderr_contains("invalid suffix length: 'xyz'");
}

/// Test short suffix length option with value concatenated
#[test]
fn test_split_suffix_length_short_concatenated_with_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "split_num_prefixed_chunks_by_lines";
    RandomFile::new(&at, name).add_lines(10000);
    ucmd.args(&["-a4", name]).succeeds();

    let glob = Glob::new(&at, ".", r"x[[:alpha:]][[:alpha:]][[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 10);
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_include_newlines() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-l", "2", "fivelines.txt"]).succeeds();

    let mut s = String::new();
    at.open("xaa").read_to_string(&mut s).unwrap();
    assert_eq!(s, "1\n2\n");

    let mut s = String::new();
    at.open("xab").read_to_string(&mut s).unwrap();
    assert_eq!(s, "3\n4\n");

    let mut s = String::new();
    at.open("xac").read_to_string(&mut s).unwrap();
    assert_eq!(s, "5\n");
}

/// Test short number of chunks option concatenated with value
#[test]
fn test_split_number_chunks_short_concatenated_with_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n3", "threebytes.txt"]).succeeds().no_output();
    assert_eq!(at.read("xaa"), "a");
    assert_eq!(at.read("xab"), "b");
    assert_eq!(at.read("xac"), "c");
}

#[test]
fn test_allow_empty_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "4", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "a");
    assert_eq!(at.read("xab"), "b");
    assert_eq!(at.read("xac"), "c");
    assert_eq!(at.read("xad"), "");
}

#[test]
fn test_elide_empty_files_n_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-e", "-n", "4", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "a");
    assert_eq!(at.read("xab"), "b");
    assert_eq!(at.read("xac"), "c");
    assert!(!at.plus("xad").exists());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_elide_dev_null_n_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-e", "-n", "3", "/dev/null"])
        .succeeds()
        .no_output();
    assert!(!at.plus("xaa").exists());
    assert!(!at.plus("xab").exists());
    assert!(!at.plus("xac").exists());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_dev_zero() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "3", "/dev/zero"])
        .fails()
        .stderr_only("split: /dev/zero: cannot determine file size\n");
    assert!(!at.plus("xaa").exists());
    assert!(!at.plus("xab").exists());
    assert!(!at.plus("xac").exists());
}

#[test]
fn test_elide_empty_files_l_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-e", "-n", "l/7", "fivelines.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n");
    assert_eq!(at.read("xab"), "2\n");
    assert_eq!(at.read("xac"), "3\n");
    assert_eq!(at.read("xad"), "4\n");
    assert_eq!(at.read("xae"), "5\n");
    assert!(!at.plus("xaf").exists());
    assert!(!at.plus("xag").exists());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_elide_dev_null_l_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-e", "-n", "l/3", "/dev/null"])
        .succeeds()
        .no_output();
    assert!(!at.plus("xaa").exists());
    assert!(!at.plus("xab").exists());
    assert!(!at.plus("xac").exists());
}

#[test]
fn test_elide_empty_files_preserves_line_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input", "aaaaaa\nb\nc\nd\ne\n");
    ucmd.args(&["-e", "-n", "l/6", "input"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("xaa"), "aaaaaa\n");
    assert_eq!(at.read("xab"), "b\n");
    assert_eq!(at.read("xac"), "c\n");
    assert_eq!(at.read("xad"), "d\n");
    assert_eq!(at.read("xae"), "e\n");
    assert!(!at.plus("xaf").exists());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_number_by_bytes_dev_zero() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "3", "/dev/zero"])
        .fails()
        .stderr_only("split: /dev/zero: cannot determine file size\n");
    assert!(!at.plus("xaa").exists());
    assert!(!at.plus("xab").exists());
    assert!(!at.plus("xac").exists());
}

#[test]
fn test_number_by_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Split into two files without splitting up lines.
    ucmd.args(&["-n", "l/2", "fivelines.txt"]).succeeds();

    assert_eq!(at.read("xaa"), "1\n2\n3\n");
    assert_eq!(at.read("xab"), "4\n5\n");
}

#[test]
fn test_number_by_lines_kth() {
    new_ucmd!()
        .args(&["-n", "l/3/10", "onehundredlines.txt"])
        .succeeds()
        .stdout_only("20\n21\n22\n23\n24\n25\n26\n27\n28\n29\n");
}

/// Chunks smaller than one byte must not loop forever.
///
/// When the input is shorter than the requested number of chunks, the trailing
/// chunks are zero-sized. The chunk-advancing loop used to make no progress in
/// that case and spun forever at 100% CPU.
#[test]
fn test_number_by_lines_fewer_bytes_than_chunks_elide() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "a");
    ucmd.args(&["-e", "-n", "l/3", "in"]).succeeds().no_output();
    assert_eq!(at.read("xaa"), "a");
    assert!(!at.plus("xab").exists());
    assert!(!at.plus("xac").exists());
}

/// A huge chunk count must not overflow the skipped-chunk counter.
///
/// With far more chunks than input bytes, all of the trailing chunks are
/// zero-sized and get skipped in one go. Counting them used to overflow and
/// panic in a build with overflow checks enabled.
#[test]
fn test_number_by_lines_kth_huge_number_of_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("in", "a");
    ucmd.args(&["-n", "l/1/9999999999", "in"])
        .succeeds()
        .stdout_only("a");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_number_by_lines_kth_dev_null() {
    new_ucmd!()
        .args(&["-n", "l/3/10", "/dev/null"])
        .succeeds()
        .stdout_only("");
}

#[test]
fn test_number_by_lines_kth_no_end_sep() {
    new_ucmd!()
        .args(&["-n", "l/3/10"])
        .pipe_in("1\n2222\n3\n4")
        .succeeds()
        .stdout_only("2222\n");
    new_ucmd!()
        .args(&["-e", "-n", "l/2/2"])
        .pipe_in("1\n2222\n3\n4")
        .succeeds()
        .stdout_only("3\n4");
}

#[test]
fn test_number_by_lines_rr_kth_no_end_sep() {
    new_ucmd!()
        .args(&["-n", "r/2/3"])
        .pipe_in("1\n2\n3\n4\n5")
        .succeeds()
        .stdout_only("2\n5");
}

#[test]
fn test_line_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-C", "8", "letters.txt"]).succeeds();
    assert_eq!(at.read("xaa"), "aaaaaaaa");
    assert_eq!(at.read("xab"), "a\nbbbb\n");
    assert_eq!(at.read("xac"), "cccc\ndd\n");
    assert_eq!(at.read("xad"), "ee\n");
}

#[test]
#[cfg(target_pointer_width = "64")]
fn test_line_bytes_overflow() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-C", "18446744073709551616", "letters.txt"])
        .succeeds();
    assert_eq!(at.read("xaa"), "aaaaaaaaa\nbbbb\ncccc\ndd\nee\n");
}

#[test]
fn test_line_bytes_concatenated_with_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-C8", "letters.txt"]).succeeds();
    assert_eq!(at.read("xaa"), "aaaaaaaa");
    assert_eq!(at.read("xab"), "a\nbbbb\n");
    assert_eq!(at.read("xac"), "cccc\ndd\n");
    assert_eq!(at.read("xad"), "ee\n");
}

#[test]
fn test_line_bytes_no_final_newline() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-C", "2"])
        .pipe_in("1\n2222\n3\n4")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n");
    assert_eq!(at.read("xab"), "22");
    assert_eq!(at.read("xac"), "22");
    assert_eq!(at.read("xad"), "\n");
    assert_eq!(at.read("xae"), "3\n");
    assert_eq!(at.read("xaf"), "4");
}

#[test]
fn test_line_bytes_no_empty_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-C", "1"])
        .pipe_in("1\n2222\n3\n4")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1");
    assert_eq!(at.read("xab"), "\n");
    assert_eq!(at.read("xac"), "2");
    assert_eq!(at.read("xad"), "2");
    assert_eq!(at.read("xae"), "2");
    assert_eq!(at.read("xaf"), "2");
    assert_eq!(at.read("xag"), "\n");
    assert_eq!(at.read("xah"), "3");
    assert_eq!(at.read("xai"), "\n");
    assert_eq!(at.read("xaj"), "4");
    assert!(!at.plus("xak").exists());
}

#[test]
fn test_line_bytes_no_eof() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-C", "3"])
        .pipe_in("1\n2222\n3\n4")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n");
    assert_eq!(at.read("xab"), "222");
    assert_eq!(at.read("xac"), "2\n");
    assert_eq!(at.read("xad"), "3\n");
    assert_eq!(at.read("xae"), "4");
    assert!(!at.plus("xaf").exists());
}

#[test]
fn test_guard_input() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .ucmd()
        .args(&["-C", "6"])
        .pipe_in("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n2\n3\n");

    scene
        .ucmd()
        .args(&["-C", "6"])
        .pipe_in("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n2\n3\n");

    scene
        .ucmd()
        .args(&["-C", "6", "xaa"])
        .fails()
        .stderr_only("split: 'xaa' would overwrite input; aborting\n");
    assert_eq!(at.read("xaa"), "1\n2\n3\n");
}

/// Reopening an existing output must retain `O_CREAT` so Linux's
/// `fs.protected_regular` and `fs.protected_fifos` checks apply. A dangling
/// symlink makes that flag observable without needing a multi-user test.
#[test]
#[cfg(all(unix, not(wasi_runner)))]
fn test_existing_output_is_reopened_with_create() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("input", "AB");

    // An existing caller-owned output must still be truncated.
    at.write("xaa", "stale contents that are longer than the chunk\n");

    at.symlink_file("xab_target", "xab");
    assert!(!at.file_exists("xab_target"));

    ucmd.args(&["-b", "1", "input"]).succeeds().no_output();

    assert_eq!(at.read("xaa"), "A");
    assert!(at.plus("xab").is_symlink());
    assert_eq!(
        fs::read_link(at.plus("xab")).unwrap(),
        at.plus("xab_target")
    );
    assert_eq!(at.read("xab_target"), "B");
}

#[test]
fn test_multiple_of_input_chunk() {
    let (at, mut ucmd) = at_and_ucmd!();
    let name = "multiple_of_input_chunk";
    RandomFile::new(&at, name).add_bytes(16 * 1024);
    ucmd.args(&["-b", "8K", name, "b"]).succeeds();

    let glob = Glob::new(&at, ".", r"b[[:alpha:]][[:alpha:]]$");
    assert_eq!(glob.count(), 2);
    for filename in glob.collect() {
        assert_eq!(glob.directory.metadata(&filename).len(), 8 * 1024);
    }
    assert_eq!(glob.collate(), at.read_bytes(name));
}

#[test]
fn test_numeric_suffix() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "4", "--numeric-suffixes=9", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x09"), "a");
    assert_eq!(at.read("x10"), "b");
    assert_eq!(at.read("x11"), "c");
    assert_eq!(at.read("x12"), "");
}

#[test]
fn test_numeric_suffix_inferred() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "4", "--numeric=9", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x09"), "a");
    assert_eq!(at.read("x10"), "b");
    assert_eq!(at.read("x11"), "c");
    assert_eq!(at.read("x12"), "");
}

#[test]
fn test_hex_suffix() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "4", "--hex-suffixes=9", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x09"), "a");
    assert_eq!(at.read("x0a"), "b");
    assert_eq!(at.read("x0b"), "c");
    assert_eq!(at.read("x0c"), "");
}

#[test]
fn test_hex_suffix_alias() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "4", "--hex=9", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x09"), "a");
    assert_eq!(at.read("x0a"), "b");
    assert_eq!(at.read("x0b"), "c");
    assert_eq!(at.read("x0c"), "");
}

#[test]
fn test_numeric_suffix_no_equal() {
    new_ucmd!()
        .args(&["-n", "4", "--numeric-suffixes", "9", "threebytes.txt"])
        .fails()
        .stderr_contains("split: cannot open '9' for reading: No such file or directory");
}

#[test]
fn test_hex_suffix_no_equal() {
    new_ucmd!()
        .args(&["-n", "4", "--hex-suffixes", "9", "threebytes.txt"])
        .fails()
        .stderr_contains("split: cannot open '9' for reading: No such file or directory");
}

/// Test for short numeric suffix not having any value
#[test]
fn test_short_numeric_suffix_no_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-l", "9", "-d", "onehundredlines.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x00"), "00\n01\n02\n03\n04\n05\n06\n07\n08\n");
    assert_eq!(at.read("x01"), "09\n10\n11\n12\n13\n14\n15\n16\n17\n");
    assert_eq!(at.read("x02"), "18\n19\n20\n21\n22\n23\n24\n25\n26\n");
    assert_eq!(at.read("x03"), "27\n28\n29\n30\n31\n32\n33\n34\n35\n");
    assert_eq!(at.read("x04"), "36\n37\n38\n39\n40\n41\n42\n43\n44\n");
    assert_eq!(at.read("x05"), "45\n46\n47\n48\n49\n50\n51\n52\n53\n");
    assert_eq!(at.read("x06"), "54\n55\n56\n57\n58\n59\n60\n61\n62\n");
    assert_eq!(at.read("x07"), "63\n64\n65\n66\n67\n68\n69\n70\n71\n");
    assert_eq!(at.read("x08"), "72\n73\n74\n75\n76\n77\n78\n79\n80\n");
    assert_eq!(at.read("x09"), "81\n82\n83\n84\n85\n86\n87\n88\n89\n");
    assert_eq!(at.read("x10"), "90\n91\n92\n93\n94\n95\n96\n97\n98\n");
    assert_eq!(at.read("x11"), "99\n");
}

/// Test for long numeric suffix not having any value
#[test]
fn test_numeric_suffix_no_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-l", "9", "--numeric-suffixes", "onehundredlines.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x00"), "00\n01\n02\n03\n04\n05\n06\n07\n08\n");
    assert_eq!(at.read("x01"), "09\n10\n11\n12\n13\n14\n15\n16\n17\n");
    assert_eq!(at.read("x02"), "18\n19\n20\n21\n22\n23\n24\n25\n26\n");
    assert_eq!(at.read("x03"), "27\n28\n29\n30\n31\n32\n33\n34\n35\n");
    assert_eq!(at.read("x04"), "36\n37\n38\n39\n40\n41\n42\n43\n44\n");
    assert_eq!(at.read("x05"), "45\n46\n47\n48\n49\n50\n51\n52\n53\n");
    assert_eq!(at.read("x06"), "54\n55\n56\n57\n58\n59\n60\n61\n62\n");
    assert_eq!(at.read("x07"), "63\n64\n65\n66\n67\n68\n69\n70\n71\n");
    assert_eq!(at.read("x08"), "72\n73\n74\n75\n76\n77\n78\n79\n80\n");
    assert_eq!(at.read("x09"), "81\n82\n83\n84\n85\n86\n87\n88\n89\n");
    assert_eq!(at.read("x10"), "90\n91\n92\n93\n94\n95\n96\n97\n98\n");
    assert_eq!(at.read("x11"), "99\n");
}

/// Test for short hex suffix not having any value
#[test]
fn test_short_hex_suffix_no_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-l", "9", "-x", "onehundredlines.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x00"), "00\n01\n02\n03\n04\n05\n06\n07\n08\n");
    assert_eq!(at.read("x01"), "09\n10\n11\n12\n13\n14\n15\n16\n17\n");
    assert_eq!(at.read("x02"), "18\n19\n20\n21\n22\n23\n24\n25\n26\n");
    assert_eq!(at.read("x03"), "27\n28\n29\n30\n31\n32\n33\n34\n35\n");
    assert_eq!(at.read("x04"), "36\n37\n38\n39\n40\n41\n42\n43\n44\n");
    assert_eq!(at.read("x05"), "45\n46\n47\n48\n49\n50\n51\n52\n53\n");
    assert_eq!(at.read("x06"), "54\n55\n56\n57\n58\n59\n60\n61\n62\n");
    assert_eq!(at.read("x07"), "63\n64\n65\n66\n67\n68\n69\n70\n71\n");
    assert_eq!(at.read("x08"), "72\n73\n74\n75\n76\n77\n78\n79\n80\n");
    assert_eq!(at.read("x09"), "81\n82\n83\n84\n85\n86\n87\n88\n89\n");
    assert_eq!(at.read("x0a"), "90\n91\n92\n93\n94\n95\n96\n97\n98\n");
    assert_eq!(at.read("x0b"), "99\n");
}

/// Test for long hex suffix not having any value
#[test]
fn test_hex_suffix_no_value() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-l", "9", "--hex-suffixes", "onehundredlines.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x00"), "00\n01\n02\n03\n04\n05\n06\n07\n08\n");
    assert_eq!(at.read("x01"), "09\n10\n11\n12\n13\n14\n15\n16\n17\n");
    assert_eq!(at.read("x02"), "18\n19\n20\n21\n22\n23\n24\n25\n26\n");
    assert_eq!(at.read("x03"), "27\n28\n29\n30\n31\n32\n33\n34\n35\n");
    assert_eq!(at.read("x04"), "36\n37\n38\n39\n40\n41\n42\n43\n44\n");
    assert_eq!(at.read("x05"), "45\n46\n47\n48\n49\n50\n51\n52\n53\n");
    assert_eq!(at.read("x06"), "54\n55\n56\n57\n58\n59\n60\n61\n62\n");
    assert_eq!(at.read("x07"), "63\n64\n65\n66\n67\n68\n69\n70\n71\n");
    assert_eq!(at.read("x08"), "72\n73\n74\n75\n76\n77\n78\n79\n80\n");
    assert_eq!(at.read("x09"), "81\n82\n83\n84\n85\n86\n87\n88\n89\n");
    assert_eq!(at.read("x0a"), "90\n91\n92\n93\n94\n95\n96\n97\n98\n");
    assert_eq!(at.read("x0b"), "99\n");
}

/// Test for short numeric suffix having value provided after space - should fail
#[test]
fn test_short_numeric_suffix_with_value_spaced() {
    new_ucmd!()
        .args(&["-n", "4", "-d", "9", "threebytes.txt"])
        .fails()
        .stderr_contains("split: cannot open '9' for reading: No such file or directory");
}

/// Test for short numeric suffix having value provided after space - should fail
#[test]
fn test_short_hex_suffix_with_value_spaced() {
    new_ucmd!()
        .args(&["-n", "4", "-x", "9", "threebytes.txt"])
        .fails()
        .stderr_contains("split: cannot open '9' for reading: No such file or directory");
}

/// Test for some combined short options
#[test]
fn test_short_combination() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-dxen", "4", "threebytes.txt"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("x00"), "a");
    assert_eq!(at.read("x01"), "b");
    assert_eq!(at.read("x02"), "c");
    assert!(!at.file_exists("x03"));
}

/// Test for the last effective suffix, ignoring all others - numeric long last
/// Any combination of short and long (as well as duplicates) should be allowed
#[test]
fn test_effective_suffix_numeric_last() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&[
        "-n",
        "4",
        "--numeric-suffixes=7",
        "--hex-suffixes=4",
        "-d",
        "-x",
        "--numeric-suffixes=9",
        "threebytes.txt",
    ])
    .succeeds()
    .no_output();
    assert_eq!(at.read("x09"), "a");
    assert_eq!(at.read("x10"), "b");
    assert_eq!(at.read("x11"), "c");
    assert_eq!(at.read("x12"), "");
}

/// Test for the last effective suffix, ignoring all others - hex long last
/// Any combination of short and long (as well as duplicates) should be allowed
#[test]
fn test_effective_suffix_hex_last() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&[
        "-n",
        "4",
        "--hex-suffixes=7",
        "--numeric-suffixes=4",
        "-x",
        "-d",
        "--hex-suffixes=9",
        "threebytes.txt",
    ])
    .succeeds()
    .no_output();
    assert_eq!(at.read("x09"), "a");
    assert_eq!(at.read("x0a"), "b");
    assert_eq!(at.read("x0b"), "c");
    assert_eq!(at.read("x0c"), "");
}

#[test]
fn test_round_robin() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-n", "r/2", "fivelines.txt"]).succeeds();

    assert_eq!(at.read("xaa"), "1\n3\n5\n");
    assert_eq!(at.read("xab"), "2\n4\n");
}

#[test]
// TODO(#7542): Re-enable on Android once we figure out why rlimit is broken.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_round_robin_limited_file_descriptors() {
    new_ucmd!()
        .args(&["-n", "r/40", "onehundredlines.txt"])
        .limit(Resource::NOFILE, 9, 9)
        .succeeds();
}

#[test]
// TODO(#7542): Re-enable on Android once we figure out why rlimit is broken.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_number_bytes_chunk_larger_than_memory_limit() {
    let scene = TestScenario::new(util_name!());
    File::create(scene.fixtures.plus("large"))
        .unwrap()
        .set_len(256 * 1024 * 1024)
        .unwrap();
    // Coverage instrumentation and profile merging need additional address space.
    let memory_limit = if std::env::var_os("LLVM_PROFILE_FILE").is_some() {
        128 * 1024 * 1024
    } else {
        64 * 1024 * 1024
    };
    for n in ["1/2", "2/2"] {
        scene
            .ucmd()
            .args(&["-n", n, "large"])
            .limit(Resource::AS, memory_limit, memory_limit)
            .set_stdout(std::process::Stdio::null())
            .succeeds()
            .no_stderr();
    }
}

// Chunks deferred because of the open files limit must still be created or
// truncated when they receive no data, so a reused prefix keeps no stale bytes.
#[rstest]
#[case::bytes("20")]
#[case::lines("l/20")]
#[case::round_robin("r/20")]
// TODO(#7542): Re-enable on Android once we figure out why rlimit is broken.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_limited_file_descriptors_truncates_unwritten_chunks(#[case] n: &str) {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let chunks: Vec<String> = (b'a'..=b't').map(|c| format!("xa{}", c as char)).collect();

    at.touch("empty");
    scene
        .ucmd()
        .args(&["-n", n, "empty"])
        .limit(Resource::NOFILE, 9, 9)
        .succeeds();
    for chunk in &chunks {
        assert!(at.file_exists(chunk), "{chunk} missing");
        assert_eq!(at.read(chunk), "", "{chunk} not empty");
    }

    at.write("long", &"a\n".repeat(20));
    at.write("short", "!\n");
    for input in ["long", "short"] {
        scene
            .ucmd()
            .args(&["-n", n, input])
            .limit(Resource::NOFILE, 9, 9)
            .succeeds();
    }
    let reassembled: String = chunks.iter().map(|c| at.read(c)).collect();
    assert_eq!(reassembled, "!\n");
}

// A short write on the last chunk must not be silently dropped: the rest
// has to be retried so that the resulting error is reported.
#[test]
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_short_write_on_last_chunk_is_reported() {
    for args in [&["-b", "8192"][..], &["-l", "1"][..]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("in", &"x".repeat(6000));
        ucmd.args(args)
            .arg("in")
            .limit(Resource::FSIZE, 4096, 4096)
            .ignore_sigxfsz()
            .fails_with_code(1)
            .stderr_contains("File too large");
    }
}

/// A zero SIZE or NUMBER is rejected with the value quoted, in both option forms.
#[test]
fn test_split_invalid_input() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("file");

    for (option, message) in [
        ("-l", "invalid number of lines"),
        ("--lines", "invalid number of lines"),
        ("-b", "invalid number of bytes"),
        ("--bytes", "invalid number of bytes"),
        ("-C", "invalid number of bytes"),
        ("--line-bytes", "invalid number of bytes"),
        ("-n", "invalid number of chunks"),
        ("--number", "invalid number of chunks"),
    ] {
        scene
            .ucmd()
            .args(&[option, "0", "file"])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("split: {message}: '0'\n"));
    }
}

/// Test if there are invalid (non UTF-8) in the arguments - unix
/// clap is expected to fail/panic
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_split_non_utf8_argument_unix() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let name = "test_split_non_utf8_argument";
    let opt = OsStr::from_bytes("--additional-suffix".as_bytes());
    RandomFile::new(&at, name).add_lines(2000);
    // Here, the values 0x66 and 0x6f correspond to 'f' and 'o'
    // respectively. The value 0x80 is a lone continuation byte, invalid
    // in a UTF-8 sequence.
    let opt_value = [0x66, 0x6f, 0x80, 0x6f];
    let opt_value = OsStr::from_bytes(&opt_value[..]);
    let name = OsStr::from_bytes(name.as_bytes());
    ucmd.args(&[opt, opt_value, name]).succeeds();
}

/// Test if there are invalid (non UTF-8) in the arguments - windows
/// clap is expected to fail/panic
#[test]
#[cfg(windows)]
fn test_split_non_utf8_argument_windows() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let name = "test_split_non_utf8_argument";
    let opt = OsString::from("--additional-suffix");
    RandomFile::new(&at, name).add_lines(2000);
    // Here the values 0x0066 and 0x006f correspond to 'f' and 'o'
    // respectively. The value 0xD800 is a lone surrogate half, invalid
    // in a UTF-16 sequence.
    let opt_value = [0x0066, 0x006f, 0xD800, 0x006f];
    let opt_value = OsString::from_wide(&opt_value[..]);
    let name = OsString::from(name);
    ucmd.args(&[opt, opt_value, name]).succeeds();
}

// Test '--separator' / '-t' option
// test separators: '\n' , '\0' , ';'
// test with '--lines=2' , '--line-bytes=4' , '--number=l/3' , '--number=r/3' , '--number=l/1/3' , '--number=r/1/3'
#[test]
fn test_split_separator_nl_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--lines=2", "-t", "\n"])
        .pipe_in("1\n2\n3\n4\n5\n")
        .succeeds();

    assert_eq!(at.read("xaa"), "1\n2\n");
    assert_eq!(at.read("xab"), "3\n4\n");
    assert_eq!(at.read("xac"), "5\n");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nl_line_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--line-bytes=4", "-t", "\n"])
        .pipe_in("1\n2\n3\n4\n5\n")
        .succeeds();

    assert_eq!(at.read("xaa"), "1\n2\n");
    assert_eq!(at.read("xab"), "3\n4\n");
    assert_eq!(at.read("xac"), "5\n");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nl_number_l() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=l/3", "--separator=\n", "fivelines.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1\n2\n");
    assert_eq!(at.read("xab"), "3\n4\n");
    assert_eq!(at.read("xac"), "5\n");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nl_number_r() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=r/3", "--separator", "\n", "fivelines.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1\n4\n");
    assert_eq!(at.read("xab"), "2\n5\n");
    assert_eq!(at.read("xac"), "3\n");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nul_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--lines=2", "-t", "\\0", "separator_nul.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1\x002\0");
    assert_eq!(at.read("xab"), "3\x004\0");
    assert_eq!(at.read("xac"), "5\0");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nul_line_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--line-bytes=4", "-t", "\\0", "separator_nul.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1\x002\0");
    assert_eq!(at.read("xab"), "3\x004\0");
    assert_eq!(at.read("xac"), "5\0");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nul_number_l() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=l/3", "--separator=\\0", "separator_nul.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1\x002\0");
    assert_eq!(at.read("xab"), "3\x004\0");
    assert_eq!(at.read("xac"), "5\0");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_nul_number_r() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=r/3", "--separator=\\0", "separator_nul.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1\x004\0");
    assert_eq!(at.read("xab"), "2\x005\0");
    assert_eq!(at.read("xac"), "3\0");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_semicolon_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--lines=2", "-t", ";", "separator_semicolon.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1;2;");
    assert_eq!(at.read("xab"), "3;4;");
    assert_eq!(at.read("xac"), "5;");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_semicolon_line_bytes() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--line-bytes=4", "-t", ";", "separator_semicolon.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1;2;");
    assert_eq!(at.read("xab"), "3;4;");
    assert_eq!(at.read("xac"), "5;");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_semicolon_number_l() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=l/3", "--separator=;", "separator_semicolon.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1;2;");
    assert_eq!(at.read("xab"), "3;4;");
    assert_eq!(at.read("xac"), "5;");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_semicolon_number_r() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["--number=r/3", "--separator=;", "separator_semicolon.txt"])
        .succeeds();

    assert_eq!(at.read("xaa"), "1;4;");
    assert_eq!(at.read("xab"), "2;5;");
    assert_eq!(at.read("xac"), "3;");
    assert!(!at.plus("xad").exists());
}

#[test]
fn test_split_separator_semicolon_number_kth_l() {
    new_ucmd!()
        .args(&[
            "--number=l/1/3",
            "--separator",
            ";",
            "separator_semicolon.txt",
        ])
        .succeeds()
        .stdout_only("1;2;");
}

#[test]
fn test_split_separator_semicolon_number_kth_r() {
    new_ucmd!()
        .args(&[
            "--number=r/1/3",
            "--separator",
            ";",
            "separator_semicolon.txt",
        ])
        .succeeds()
        .stdout_only("1;4;");
}

// Test error edge cases for separator option
#[test]
fn test_split_separator_no_value() {
    new_ucmd!()
        .args(&["-t"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .stderr_contains("error: a value is required for '--separator <SEP>' but none was supplied")
        .stderr_contains("For more information, try '--help'.");
}

#[test]
fn test_split_separator_invalid_usage() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .args(&["--separator=xx"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .no_stdout()
        .stderr_contains("split: multi-character separator 'xx'");
    scene
        .ucmd()
        .args(&["-ta", "-tb"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .no_stdout()
        .stderr_contains("split: multiple separator characters specified");
    scene
        .ucmd()
        .args(&["-t'\n'", "-tb"])
        .ignore_stdin_write_error()
        .pipe_in("a\n")
        .fails()
        .no_stdout()
        .stderr_contains("split: multiple separator characters specified");
}

// Test using same separator multiple times
#[test]
fn test_split_separator_same_multiple() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .args(&["--separator=:", "--separator=:", "fivelines.txt"])
        .succeeds();
    scene
        .ucmd()
        .args(&["-t:", "--separator=:", "fivelines.txt"])
        .succeeds();
    scene
        .ucmd()
        .args(&["-t", ":", "-t", ":", "fivelines.txt"])
        .succeeds();
    scene
        .ucmd()
        .args(&["-t:", "-t:", "-t,", "fivelines.txt"])
        .fails();
}

#[test]
fn test_long_lines() {
    let (at, mut ucmd) = at_and_ucmd!();
    let line1 = [" ".repeat(131_070), String::from("\n")].concat();
    let line2 = [" ", "\n"].concat();
    let line3 = [" ".repeat(131_071), String::from("\n")].concat();
    let infile = [line1, line2, line3].concat();
    ucmd.args(&["-C", "131072"])
        .pipe_in(infile)
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa").len(), 131_071);
    assert_eq!(at.read("xab").len(), 2);
    assert_eq!(at.read("xac").len(), 131_072);
    assert!(!at.plus("xad").exists());
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_split_non_utf8_paths() {
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    fs::write(at.plus(&filename), b"line1\nline2\nline3\nline4\nline5\n").unwrap();

    ucmd.arg(&filename).succeeds();

    // Check that at least one split file was created
    assert!(at.plus("xaa").exists());
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_split_non_utf8_prefix_is_byte_preserving() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input.txt", "AB");

    let invalid_prefix_bytes = b"p\xFF";
    at.write("p�aa", "keep-aa");
    at.write("p�ab", "keep-ab");

    ucmd.args(&["-b", "1", "input.txt"])
        .arg(OsStr::from_bytes(invalid_prefix_bytes))
        .succeeds();

    let mut produced_split_files: Vec<Vec<u8>> = fs::read_dir(at.as_string())
        .expect("temporary split directory should be readable")
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_vec();
            if name.starts_with(invalid_prefix_bytes) {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    produced_split_files.sort();

    assert_eq!(
        produced_split_files,
        vec![b"p\xFFaa".to_vec(), b"p\xFFab".to_vec()]
    );
    assert_eq!(at.read("p�aa"), "keep-aa");
    assert_eq!(at.read("p�ab"), "keep-ab");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_split_non_utf8_additional_suffix_is_byte_preserving() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input.txt", "AB");

    let suffix_bytes = b"\xFF\xFE";
    ucmd.args(&["-b", "1", "input.txt", "--additional-suffix"])
        .arg(OsStr::from_bytes(suffix_bytes))
        .succeeds();

    let mut produced_with_suffix: Vec<Vec<u8>> = fs::read_dir(at.as_string())
        .expect("temporary split directory should be readable")
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_vec();
            if name.starts_with(b"xa") && name.ends_with(suffix_bytes) {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    produced_with_suffix.sort();

    assert_eq!(
        produced_with_suffix,
        vec![b"xaa\xFF\xFE".to_vec(), b"xab\xFF\xFE".to_vec()]
    );
}

#[test]
fn test_empty_input_does_not_create_output() {
    for args in [&[][..], &["-b", "1"], &["-l", "1"], &["-C", "1"]] {
        let scenario = TestScenario::new(util_name!());
        let at = &scenario.fixtures;

        scenario
            .ucmd()
            .args(args)
            .arg("--verbose")
            .pipe_in("")
            .succeeds()
            .no_output();
        assert!(!at.plus("xaa").exists());

        at.touch("empty");
        scenario
            .ucmd()
            .args(args)
            .arg("empty")
            .succeeds()
            .no_output();
        assert!(!at.plus("xaa").exists());
    }
}

#[test]
fn test_empty_input_preserves_existing_output() {
    for args in [&[][..], &["-b", "1"], &["-l", "1"], &["-C", "1"]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("xaa", "keep this output\n");

        ucmd.args(args).pipe_in("").succeeds().no_output();
        assert_eq!(at.read("xaa"), "keep this output\n");
        assert!(!at.plus("xab").exists());
    }
}

#[test]
fn test_empty_input_with_output_directory() {
    for args in [&[][..], &["-b", "1"], &["-l", "1"], &["-C", "1"]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("xaa");

        ucmd.args(args).pipe_in("").succeeds().no_output();
        assert!(at.plus("xaa").is_dir());
        assert!(!at.plus("xab").exists());
    }
}

#[test]
#[cfg(unix)] // To re-enable on Windows once I work out what goes wrong with it.
fn test_split_directory_already_exists() {
    for args in [&[][..], &["-b", "1"], &["-l", "1"], &["-C", "1"]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("xaa");

        ucmd.args(args)
            .pipe_in("data\n")
            .fails_with_code(1)
            .no_stdout()
            .stderr_is("split: 'xaa': Is a directory\n");
        assert!(at.plus("xaa").is_dir());
        assert!(!at.plus("xab").exists());
    }
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn test_io_error() {
    // /proc/self/mem causes EIO
    new_ucmd!()
        .arg("/proc/self/mem")
        .fails_with_code(1)
        //todo: add file path with proper distinction of input/output
        .stderr_contains("Input/output error\n");
}

/// Writing a chunk to a full device must be reported and must stop the split.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_write_error_on_full_device() {
    if !Path::new("/dev/full").exists() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();

    // The first chunk lands on /dev/full, so its write can never succeed.
    at.symlink_file("/dev/full", "xaa");
    ucmd.args(&["-b", "1"])
        .pipe_in("uv")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("split: xaa: No space left on device\n");

    // split must not have moved on to the next chunk.
    assert!(at.plus("xaa").is_symlink());
    assert_eq!(
        fs::read_link(at.plus("xaa")).unwrap(),
        Path::new("/dev/full")
    );
    assert!(!at.file_exists("xab"));
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unknown_unit() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-b", "7zq", "/dev/null"])
            .fails_with_code(1);

        // The number parsed; only the unit did not.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
split: invalid number of bytes: '7zq'
   ╭─[ split:1:11 ]
   │
 1 │ split -b 7zq /dev/null
   │           ─┬
   │            ╰── not a known unit
   │
   │ Help: a size is a number and an optional unit: K, M, G and so on for 1024, KB, MB, GB for 1000
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_inside_a_line_bytes_value() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--line-bytes=3qq", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("split:1:21"), "{stderr}");
        assert!(stderr.contains("not a known unit"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_count_with_no_number() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-l", "qq", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // Nothing usable was read, so the whole value is underlined and the
        // message says the rest.
        assert!(stderr.contains("invalid number of lines"), "{stderr}");
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_line_count_has_no_size_help() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-l", "3k", "/dev/null"])
            .fails_with_code(1);

        // `-l` takes no unit, so the SIZE help must not suggest one.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
split: invalid number of lines: '3k'
   ╭─[ split:1:10 ]
   │
 1 │ split -l 3k /dev/null
   │          ──
───╯"
        );
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-b", "7zq", "/dev/null"])
            .fails_with_code(1)
            .stderr_is("split: invalid number of bytes: '7zq'\n");
    }
}

#[test]
fn test_obsolete_lines_not_read_after_double_dash() {
    // After `--` there are no more options, so `-1` names a file rather than
    // being taken as the obsolete `split -1` line-count spelling.
    new_ucmd!()
        .args(&["--", "-1"])
        .fails()
        .stderr_contains("cannot open '-1' for reading");
}

#[rstest]
#[case::bytes("+2", &[("xaa", "a\nb\n"), ("xab", "c\nd\n")], "")]
#[case::lines("l/+2", &[("xaa", "a\nb\n"), ("xab", "c\nd\n")], "")]
#[case::round_robin("r/+2", &[("xaa", "a\nc\n"), ("xab", "b\nd\n")], "")]
#[case::bytes_first_half("+1/2", &[], "a\nb\n")]
#[case::lines_first_half("l/+1/2", &[], "a\nb\n")]
#[case::round_robin_first_half("r/+1/2", &[], "a\nc\n")]
fn test_number_with_plus_prefix(
    #[case] number: &str,
    #[case] expected_files: &[(&str, &str)],
    #[case] expected_stdout: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a.txt", "a\nb\nc\nd\n");

    let stdout = ucmd
        .args(&["-n", number, "a.txt"])
        .succeeds()
        .stdout_move_str();
    assert_eq!(stdout, expected_stdout, "-n {number}");

    let mut files: Vec<(String, String)> = fs::read_dir(at.as_string())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name.to_string_lossy().starts_with('x'))
        .map(|name| {
            let contents = at.read(at.plus(&name));
            (name.to_string_lossy().into_owned(), contents)
        })
        .collect();
    files.sort();

    let expected_files: Vec<(String, String)> = expected_files
        .iter()
        .map(|(name, contents)| (name.to_string(), contents.to_string()))
        .collect();
    assert_eq!(files, expected_files, "-n {number}");
}

#[test]
fn test_unbuffered() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-u", "-n", "r/2"])
        .pipe_in("1\n2\n3\n4\n5\n")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n3\n5\n");
    assert_eq!(at.read("xab"), "2\n4\n");

    new_ucmd!()
        .args(&["--unbuffered", "-t", "\\0", "-n", "r/2/3"])
        .pipe_in("1\x002\x003\x004\x005\x00")
        .succeeds()
        .stdout_is("2\x005\x00");

    // The other modes accept it too, where it changes nothing.
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-u", "-l", "2"])
        .pipe_in("1\n2\n3\n")
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "1\n2\n");
    assert_eq!(at.read("xab"), "3\n");
}

#[test]
fn test_unbuffered_record_longer_than_buffer() {
    let input = "abcde\nf\nghijk\nl\n";
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-u", "---io-blksize=2", "-n", "r/2"])
        .pipe_in(input)
        .succeeds()
        .no_output();
    assert_eq!(at.read("xaa"), "abcde\nghijk\n");
    assert_eq!(at.read("xab"), "f\nl\n");

    new_ucmd!()
        .args(&["-u", "---io-blksize=2", "-n", "r/1/2"])
        .pipe_in(input)
        .succeeds()
        .stdout_only("abcde\nghijk\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_number_filter_exiting_early_keeps_other_chunks() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut data = vec![b'k'; 200_000];
    data.extend(vec![b'm'; 200_000]);
    data.extend(vec![b'n'; 200_000]);
    at.write_bytes("three", &data);
    // `head -c` is not POSIX and OpenBSD's head lacks it; dd also stops after one byte.
    ucmd.args(&[
        "-n",
        "3",
        "--filter=dd bs=1 count=1 2>/dev/null > $FILE",
        "three",
    ])
    .succeeds()
    .no_output();
    assert_eq!(at.read("xaa") + &at.read("xab") + &at.read("xac"), "kmn");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_number_by_lines_appended_bytes_discarded() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("log", "one\ntwo\n");
    at.mkfifo("xaa");
    at.mkfifo("xab");

    let xaa_path = at.plus("xaa");
    let xab_path = at.plus("xab");
    let log_path = at.plus("log");

    let t = std::thread::spawn(move || {
        let mut xaa = File::open(xaa_path).unwrap();
        let mut log = fs::OpenOptions::new().append(true).open(log_path).unwrap();
        log.write_all(b"alpha\nbeta\n").unwrap();
        drop(log);

        let mut xab = File::open(xab_path).unwrap();
        let mut xaa_buf = Vec::new();
        let mut xab_buf = Vec::new();
        xab.read_to_end(&mut xab_buf).unwrap();
        xaa.read_to_end(&mut xaa_buf).unwrap();
        (xaa_buf, xab_buf)
    });

    ucmd.args(&["-n", "l/2", "log"]).succeeds();

    let (xaa, xab) = t.join().unwrap();

    assert_eq!(String::from_utf8(xaa).unwrap(), "one\n");
    assert_eq!(String::from_utf8(xab).unwrap(), "two\n");
}
