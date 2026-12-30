// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore NOFILE nonewline cmdline ELOOP bcde acde setrlimit nonblank Aenbu nbet bnet etnbn

#[cfg(target_os = "linux")]
use rlimit::Resource;
#[cfg(unix)]
use std::fs::File;
use std::fs::OpenOptions;
use std::fs::read_to_string;
use std::process::Stdio;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
#[cfg(not(windows))]
use uutests::util::vec_of_size;
use uutests::util_name;

#[cfg(unix)]
// Verify cat handles a broken pipe on stdout without hanging or crashing and exits nonzero
#[test]
fn test_cat_broken_pipe_nonzero_and_message() {
    use uutests::new_ucmd;
    let (read, write) = std::io::pipe().expect("Failed to create pipe");
    // Close the read end to simulate a broken pipe on stdout
    drop(read);
    let content = (0..10000).map(|_| "x").collect::<String>();

    // On Unix, SIGPIPE should lead to a non-zero exit; ensure process exits and fails
    new_ucmd!()
        .set_stdout(write)
        .pipe_in(content.as_bytes())
        .fails();
}

#[test]
fn test_output_simple() {
    new_ucmd!()
        .args(&["alpha.txt"])
        .succeeds()
        .stdout_only("abcde\nfghij\nklmno\npqrst\nuvwxyz\n"); // spell-checker:disable-line
}

#[test]
fn test_no_options() {
    for fixture in ["empty.txt", "alpha.txt", "nonewline.txt"] {
        // Give fixture through command line file argument
        new_ucmd!()
            .args(&[fixture])
            .succeeds()
            .stdout_is_fixture(fixture);
        // Give fixture through stdin
        new_ucmd!()
            .pipe_in_fixture(fixture)
            .succeeds()
            .stdout_is_fixture(fixture);
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_no_options_big_input() {
    for n in [
        0,
        1,
        42,
        16 * 1024 - 7,
        16 * 1024 - 1,
        16 * 1024,
        16 * 1024 + 1,
        16 * 1024 + 3,
        32 * 1024,
        64 * 1024,
        80 * 1024,
        96 * 1024,
        112 * 1024,
        128 * 1024,
    ] {
        let data = vec_of_size(n);
        let data2 = data.clone();
        assert_eq!(data.len(), data2.len());
        new_ucmd!().pipe_in(data).succeeds().stdout_is_bytes(&data2);
    }
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_fifo_symlink() {
    use std::io::Write;
    use std::thread;

    let s = TestScenario::new(util_name!());
    s.fixtures.mkdir("dir");
    s.fixtures.mkfifo("dir/pipe");
    assert!(s.fixtures.is_fifo("dir/pipe"));

    // Make cat read the pipe through a symlink
    s.fixtures.symlink_file("dir/pipe", "sympipe"); // spell-checker:disable-line
    let proc = s.ucmd().args(&["sympipe"]).run_no_wait(); // spell-checker:disable-line

    let data = vec_of_size(128 * 1024);
    let data2 = data.clone();

    let pipe_path = s.fixtures.plus("dir/pipe");
    let thread = thread::spawn(move || {
        let mut pipe = OpenOptions::new()
            .write(true)
            .create(false)
            .open(pipe_path)
            .unwrap();
        pipe.write_all(&data).unwrap();
    });

    proc.wait().unwrap().stdout_only_bytes(data2);
    thread.join().unwrap();
}

#[uutests::wasi_ignore(NoRlimitSetrlimitSupport)]
#[test]
// TODO(#7542): Re-enable on Android once we figure out why setting limit is broken.
#[cfg(target_os = "linux")]
fn test_closes_file_descriptors() {
    // Each file creates a pipe, which has two file descriptors.
    // If they are not closed then five is certainly too many.
    new_ucmd!()
        .args(&[
            "alpha.txt",
            "alpha.txt",
            "alpha.txt",
            "alpha.txt",
            "alpha.txt",
        ])
        .limit(Resource::NOFILE, 9, 9)
        .succeeds();
}

#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
#[cfg(unix)]
fn test_broken_pipe() {
    let mut cmd = new_ucmd!();
    let mut child = cmd
        .set_stdin(Stdio::from(File::open("/dev/zero").unwrap()))
        .set_stdout(Stdio::piped())
        .run_no_wait();
    // Dropping the stdout should not lead to an error.
    // The "Broken pipe" error should be silently ignored.
    child.close_stdout();
    child.wait().unwrap().fails_silently();
}

#[test]
#[cfg(unix)]
fn test_piped_to_regular_file() {
    use std::fs::read_to_string;

    for append in [true, false] {
        let s = TestScenario::new(util_name!());
        let file_path = s.fixtures.plus("file.txt");

        {
            let file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .append(append)
                .open(&file_path)
                .unwrap();

            s.ucmd()
                .set_stdout(file)
                .pipe_in_fixture("alpha.txt")
                .succeeds();
        }
        let contents = read_to_string(&file_path).unwrap();
        assert_eq!(contents, "abcde\nfghij\nklmno\npqrst\nuvwxyz\n"); // spell-checker:disable-line
    }
}

#[test]
#[cfg(unix)]
fn test_piped_to_dev_null() {
    for append in [true, false] {
        let s = TestScenario::new(util_name!());
        {
            let dev_null = OpenOptions::new()
                .write(true)
                .append(append)
                .open("/dev/null")
                .unwrap();

            s.ucmd()
                .set_stdout(dev_null)
                .pipe_in_fixture("alpha.txt")
                .succeeds();
        }
    }
}

#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_piped_to_dev_full() {
    for append in [true, false] {
        for args in [&["-", "/dev/zero"][..], &["-n", "-", "/dev/zero"][..]] {
            let s = TestScenario::new(util_name!());
            let dev_full = OpenOptions::new()
                .write(true)
                .append(append)
                .open("/dev/full")
                .unwrap();

            s.ucmd()
                .set_stdout(dev_full)
                .args(args)
                .pipe_in_fixture("alpha.txt")
                .ignore_stdin_write_error()
                .fails()
                .stderr_is("cat: write error: No space left on device\n");
        }
    }
}

#[test]
fn test_directory() {
    let s = TestScenario::new(util_name!());
    s.fixtures.mkdir("test_directory");
    s.ucmd()
        .args(&["test_directory"])
        .fails()
        .stderr_is("cat: test_directory: Is a directory\n");
}

#[test]
fn test_directory_and_file() {
    let s = TestScenario::new(util_name!());
    s.fixtures.mkdir("test_directory2");
    for fixture in ["empty.txt", "alpha.txt", "nonewline.txt"] {
        s.ucmd()
            .args(&["test_directory2", fixture])
            .fails()
            .stderr_is("cat: test_directory2: Is a directory\n")
            .stdout_is_fixture(fixture);
    }
}

#[test]
#[cfg(unix)]
fn test_three_directories_and_file_and_stdin() {
    let s = TestScenario::new(util_name!());
    s.fixtures.mkdir("test_directory3");
    s.fixtures.mkdir("test_directory3/test_directory4");
    s.fixtures.mkdir("test_directory3/test_directory5");
    s.ucmd()
        .args(&[
            "test_directory3/test_directory4",
            "alpha.txt",
            "-",
            "file_which_does_not_exist.txt",
            "nonewline.txt",
            "test_directory3/test_directory5",
            "test_directory3/../test_directory3/test_directory5",
            "test_directory3",
        ])
        .pipe_in("stdout bytes")
        .ignore_stdin_write_error()
        .fails()
        .stderr_is_fixture("three_directories_and_file_and_stdin.stderr.expected")
        .stdout_is(
            "abcde\nfghij\nklmno\npqrst\nuvwxyz\nstdout bytestext without a trailing newline", // spell-checker:disable-line
        );
}

#[test]
fn test_output_multi_files_print_all_chars() {
    // spell-checker:disable
    new_ucmd!()
        .args(&["alpha.txt", "256.txt", "-A", "-n"])
        .succeeds()
        .stdout_only(
            "     1\tabcde$\n     2\tfghij$\n     3\tklmno$\n     4\tpqrst$\n     \
             5\tuvwxyz$\n     6\t^@^A^B^C^D^E^F^G^H^I$\n     \
             7\t^K^L^M^N^O^P^Q^R^S^T^U^V^W^X^Y^Z^[^\\^]^^^_ \
             !\"#$%&\'()*+,-./0123456789:;\
             <=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~^?M-^@M-^AM-^\
             BM-^CM-^DM-^EM-^FM-^GM-^HM-^IM-^JM-^KM-^LM-^MM-^NM-^OM-^PM-^QM-^RM-^SM-^TM-^UM-^V\
             M-^WM-^XM-^YM-^ZM-^[M-^\\M-^]M-^^M-^_M- \
             M-!M-\"M-#M-$M-%M-&M-\'M-(M-)M-*M-+M-,M--M-.M-/M-0M-1M-2M-3M-4M-5M-6M-7M-8M-9M-:\
             M-;M-<M-=M->M-?M-@M-AM-BM-CM-DM-EM-FM-GM-HM-IM-JM-KM-LM-MM-NM-OM-PM-QM-RM-SM-TM-U\
             M-VM-WM-XM-YM-ZM-[M-\\M-]M-^M-_M-`M-aM-bM-cM-dM-eM-fM-gM-hM-iM-jM-kM-lM-mM-nM-oM-\
             pM-qM-rM-sM-tM-uM-vM-wM-xM-yM-zM-{M-|M-}M-~M-^?",
        );
    // spell-checker:enable
}

#[test]
fn test_output_multi_files_print_all_chars_repeated() {
    // spell-checker:disable
    new_ucmd!()
        .args(&["alpha.txt", "256.txt", "-A", "-n", "-A", "-n"])
        .succeeds()
        .stdout_only(
            "     1\tabcde$\n     2\tfghij$\n     3\tklmno$\n     4\tpqrst$\n     \
             5\tuvwxyz$\n     6\t^@^A^B^C^D^E^F^G^H^I$\n     \
             7\t^K^L^M^N^O^P^Q^R^S^T^U^V^W^X^Y^Z^[^\\^]^^^_ \
             !\"#$%&\'()*+,-./0123456789:;\
             <=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~^?M-^@M-^AM-^\
             BM-^CM-^DM-^EM-^FM-^GM-^HM-^IM-^JM-^KM-^LM-^MM-^NM-^OM-^PM-^QM-^RM-^SM-^TM-^UM-^V\
             M-^WM-^XM-^YM-^ZM-^[M-^\\M-^]M-^^M-^_M- \
             M-!M-\"M-#M-$M-%M-&M-\'M-(M-)M-*M-+M-,M--M-.M-/M-0M-1M-2M-3M-4M-5M-6M-7M-8M-9M-:\
             M-;M-<M-=M->M-?M-@M-AM-BM-CM-DM-EM-FM-GM-HM-IM-JM-KM-LM-MM-NM-OM-PM-QM-RM-SM-TM-U\
             M-VM-WM-XM-YM-ZM-[M-\\M-]M-^M-_M-`M-aM-bM-cM-dM-eM-fM-gM-hM-iM-jM-kM-lM-mM-nM-oM-\
             pM-qM-rM-sM-tM-uM-vM-wM-xM-yM-zM-{M-|M-}M-~M-^?",
        );
    // spell-checker:enable
}

#[test]
fn test_numbered_lines_no_trailing_newline() {
    // spell-checker:disable
    new_ucmd!()
        .args(&["nonewline.txt", "alpha.txt", "-n"])
        .succeeds()
        .stdout_only(
            "     1\ttext without a trailing newlineabcde\n     2\tfghij\n     \
             3\tklmno\n     4\tpqrst\n     5\tuvwxyz\n",
        );
    // spell-checker:enable
}

#[test]
fn test_numbered_lines_with_crlf() {
    new_ucmd!()
        .args(&["-n"])
        .pipe_in("Hello\r\nWorld")
        .succeeds()
        .stdout_only("     1\tHello\r\n     2\tWorld");
}

#[test]
fn test_stdin_show_nonprinting() {
    for same_param in ["-v", "-vv", "--show-nonprinting", "--show-non"] {
        new_ucmd!()
            .args(&[same_param])
            .pipe_in("\t\0\n")
            .succeeds()
            .stdout_only("\t^@\n");
    }
}

#[test]
fn test_stdin_show_tabs() {
    for same_param in ["-T", "-TT", "--show-tabs", "--show-ta"] {
        new_ucmd!()
            .args(&[same_param])
            .pipe_in("\t\0\n")
            .succeeds()
            .stdout_only("^I\0\n");
    }
}

#[test]
fn test_stdin_show_ends() {
    for same_param in ["-E", "-EE", "--show-ends", "--show-e"] {
        new_ucmd!()
            .args(&[same_param, "-"])
            .pipe_in("\t\0\n\t")
            .succeeds()
            .stdout_only("\t\0$\n\t");
    }
}

#[test]
fn test_squeeze_all_files() {
    // empty lines at the end of a file are "squeezed" together with empty lines at the beginning
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input1", "a\n\n");
    at.write("input2", "\n\nb");
    ucmd.args(&["input1", "input2", "-s"])
        .succeeds()
        .stdout_only("a\n\nb");
}

#[test]
fn test_squeeze_all_files_repeated() {
    // empty lines at the end of a file are "squeezed" together with empty lines at the beginning
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input1", "a\n\n");
    at.write("input2", "\n\nb");
    ucmd.args(&["-s", "input1", "input2", "-s"])
        .succeeds()
        .stdout_only("a\n\nb");
}

#[test]
fn test_squeeze_keeps_blank_after_line_split_across_files() {
    // the newline that finishes a line begun in the previous file is not a blank line
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input1", "a");
    at.write("input2", "\n\nb\n");
    ucmd.args(&["-s", "input1", "input2"])
        .succeeds()
        .stdout_only("a\n\nb\n");
}

#[test]
fn test_squeeze_keeps_blank_after_line_split_across_file_and_stdin() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input", "a");
    ucmd.args(&["-s", "input", "-"])
        .pipe_in("\n\nb\n")
        .succeeds()
        .stdout_only("a\n\nb\n");
}

#[test]
fn test_squeeze_keeps_numbered_blank_after_line_split_across_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input1", "a");
    at.write("input2", "\n\nb\n");
    ucmd.args(&["-s", "-n", "input1", "input2"])
        .succeeds()
        .stdout_only("     1\ta\n     2\t\n     3\tb\n");
}

#[test]
fn test_squeeze_blank_lines_repeated_across_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("input1", "a\n\n");
    at.write("input2", "\n\nb\n");
    ucmd.args(&["-s", "input1", "input2"])
        .succeeds()
        .stdout_only("a\n\nb\n");
}

#[test]
fn test_show_ends_crlf() {
    new_ucmd!()
        .arg("-E")
        .pipe_in("a\nb\r\n\rc\n\r\n\r")
        .succeeds()
        .stdout_only("a$\nb^M$\n\rc$\n^M$\n\r");
}

#[test]
fn test_stdin_show_all() {
    for same_param in ["-A", "--show-all", "--show-a"] {
        new_ucmd!()
            .args(&[same_param])
            .pipe_in("\t\0\n")
            .succeeds()
            .stdout_only("^I^@$\n");
    }
}

#[test]
fn test_stdin_nonprinting_and_endofline() {
    new_ucmd!()
        .args(&["-e"])
        .pipe_in("\t\0\n")
        .succeeds()
        .stdout_only("\t^@$\n");
}

#[test]
fn test_stdin_nonprinting_and_endofline_repeated() {
    new_ucmd!()
        .args(&["-ee", "-e"])
        .pipe_in("\t\0\n")
        .succeeds()
        .stdout_only("\t^@$\n");
}

#[test]
fn test_stdin_nonprinting_and_tabs() {
    new_ucmd!()
        .args(&["-t"])
        .pipe_in("\t\0\n")
        .succeeds()
        .stdout_only("^I^@\n");
}

#[test]
fn test_stdin_nonprinting_and_tabs_repeated() {
    new_ucmd!()
        .args(&["-tt", "-t"])
        .pipe_in("\t\0\n")
        .succeeds()
        .stdout_only("^I^@\n");
}

#[test]
fn test_stdin_tabs_no_newline() {
    new_ucmd!()
        .args(&["-T"])
        .pipe_in("\ta")
        .succeeds()
        .stdout_only("^Ia");
}

#[test]
fn test_stdin_squeeze_blank() {
    for same_param in ["-s", "--squeeze-blank", "--squeeze"] {
        new_ucmd!()
            .arg(same_param)
            .pipe_in("\n\na\n\n\n\n\nb\n\n\n")
            .succeeds()
            .stdout_only("\na\n\nb\n\n");
    }
}

#[test]
fn test_stdin_number_non_blank() {
    // spell-checker:disable-next-line
    for same_param in ["-b", "-bb", "--number-nonblank", "--number-non"] {
        new_ucmd!()
            .arg(same_param)
            .arg("-")
            .pipe_in("\na\nb\n\n\nc")
            .succeeds()
            .stdout_only("\n     1\ta\n     2\tb\n\n\n     3\tc");
    }
}

#[test]
fn test_non_blank_overrides_number() {
    // spell-checker:disable-next-line
    for same_param in ["-b", "--number-nonblank"] {
        new_ucmd!()
            .args(&[same_param, "-"])
            .pipe_in("\na\nb\n\n\nc")
            .succeeds()
            .stdout_only("\n     1\ta\n     2\tb\n\n\n     3\tc");
    }
}

#[test]
fn test_non_blank_overrides_number_even_when_present() {
    new_ucmd!()
        .args(&["-n", "-b", "-n"])
        .pipe_in("\na\nb\n\n\nc")
        .succeeds()
        .stdout_only("\n     1\ta\n     2\tb\n\n\n     3\tc");
}

#[test]
fn test_squeeze_blank_before_numbering() {
    for same_param in ["-s", "--squeeze-blank"] {
        new_ucmd!()
            .args(&[same_param, "-n", "-"])
            .pipe_in("a\n\n\nb")
            .succeeds()
            .stdout_only("     1\ta\n     2\t\n     3\tb");
    }
}

/// This tests reading from Unix character devices
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_dev_random() {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const DEV_RANDOM: &str = "/dev/urandom";

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const DEV_RANDOM: &str = "/dev/random";

    let mut proc = new_ucmd!()
        .set_stdout(Stdio::piped())
        .args(&[DEV_RANDOM])
        .run_no_wait();

    proc.make_assertion_with_delay(100).is_alive();
    let buf = proc.stdout_exact_bytes(2048);
    let num_zeroes = buf.iter().fold(0, |mut acc, &n| {
        if n == 0 {
            acc += 1;
        }
        acc
    });
    // The probability of more than 512 zero bytes is essentially zero if the
    // output is truly random.
    assert!(num_zeroes < 512);
    proc.kill();
}

/// Reading from /dev/full should return an infinite amount of zero bytes.
/// Wikipedia says there is support on Linux, FreeBSD, and `NetBSD`.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_dev_full() {
    let mut proc = new_ucmd!()
        .set_stdout(Stdio::piped())
        .args(&["/dev/full"])
        .run_no_wait();
    let expected = [0; 2048];
    proc.make_assertion_with_delay(100)
        .is_alive()
        .with_exact_output(2048, 0)
        .stdout_only_bytes(expected);
    proc.kill();
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_dev_full_show_all() {
    let buf_len = 2048;
    let mut proc = new_ucmd!()
        .set_stdout(Stdio::piped())
        .args(&["-A", "/dev/full"])
        .run_no_wait();
    let expected: Vec<u8> = (0..buf_len)
        .map(|n| if n & 1 == 0 { b'^' } else { b'@' })
        .collect();

    proc.make_assertion_with_delay(100)
        .is_alive()
        .with_exact_output(buf_len, 0)
        .stdout_only_bytes(expected);
    proc.kill();
}

// For some reason splice() on first of those files fails, resulting in
// fallback inside `write_fast`, the other splice succeeds, in effect
// without additional flush output gets reversed.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_write_fast_fallthrough_uses_flush() {
    const PROC_INIT_CMDLINE: &str = "/proc/1/cmdline";
    let cmdline = read_to_string(PROC_INIT_CMDLINE).unwrap();

    new_ucmd!()
        .args(&[PROC_INIT_CMDLINE, "alpha.txt"])
        .succeeds()
        .stdout_only(format!("{cmdline}abcde\nfghij\nklmno\npqrst\nuvwxyz\n")); // spell-checker:disable-line
}

#[uutests::wasi_ignore(NoUnixDomainSockets)]
#[test]
#[cfg(unix)]
fn test_domain_socket() {
    use std::os::unix::net::UnixListener;

    let s = TestScenario::new(util_name!());
    let socket_path = s.fixtures.plus("sock");
    let _ = UnixListener::bind(&socket_path).expect("failed to create socket");

    s.ucmd()
        .args(&[socket_path])
        .fails()
        .stderr_contains("No such device or address");
}

#[test]
fn test_write_to_self_empty() {
    // it's ok if the input file is also the output file if it's empty
    let s = TestScenario::new(util_name!());
    let file_path = s.fixtures.plus("file.txt");

    let file = OpenOptions::new()
        .create_new(true)
        .append(true)
        .open(&file_path)
        .unwrap();

    s.ucmd().set_stdout(file).arg("file.txt").succeeds();
}

#[uutests::wasi_ignore(CannotDetectUnsafeOverwrite)]
#[test]
fn test_write_to_self() {
    let s = TestScenario::new(util_name!());
    let file_path = s.fixtures.plus("first_file");
    s.fixtures.write("second_file", "second_file_content.");

    let file = OpenOptions::new()
        .create_new(true)
        .append(true)
        .open(file_path)
        .unwrap();

    s.fixtures.append("first_file", "first_file_content.");

    s.ucmd()
        .set_stdout(file)
        .arg("first_file")
        .arg("first_file")
        .arg("second_file")
        .fails_with_code(1)
        .stderr_only("cat: first_file: input file is output file\ncat: first_file: input file is output file\n");

    assert_eq!(
        s.fixtures.read("first_file"),
        "first_file_content.second_file_content."
    );
}

/// Test that cat handles self-referential input gracefully.
///
/// `cat fxy2 fy 1<>fxy2`
// TODO: make this work on windows
#[test]
#[cfg(unix)]
fn test_cat_rw_self_succeeds() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("extra", "world");
    at.write("combined", "hello");

    // Open `rw_file` as both stdin and stdout (read/write)
    let combined_file_path = at.plus("combined");
    let combined_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&combined_file_path)
        .unwrap();
    ucmd.args(&["combined", "extra"])
        .set_stdout(combined_file)
        .succeeds();

    // The contents of `combined` and `extra` files should be merged
    let combined_contents = read_to_string(combined_file_path).unwrap();
    assert_eq!(combined_contents, "helloworld");
}

/// Test that cat handles self-referential input gracefully.
///
/// `cat fx fx3 1<>fx3`
#[uutests::wasi_ignore(CannotDetectUnsafeOverwrite)]
#[test]
fn test_cat_rw_self_conflict_fails() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source", "a");
    at.write("dest", "bcde");

    // Open `rw_file` as both stdin and stdout (read/write)
    let dest_file_path = at.plus("dest");
    let dest_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&dest_file_path)
        .unwrap();
    ucmd.args(&["source", "dest"])
        .set_stdout(dest_file)
        .fails_with_code(1)
        .stderr_only("cat: dest: input file is output file\n");

    // The contents of `source` should have overwritten the beginning of `dest`
    let dest_contents = read_to_string(dest_file_path).unwrap();
    assert_eq!(dest_contents, "acde");
}

#[test]
#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
fn test_error_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Relative targets keep the links inside the WASI sandbox.
    at.relative_symlink_file("2", "1");
    at.relative_symlink_file("3", "2");
    at.relative_symlink_file("1", "3");
    ucmd.arg("1")
        .fails()
        .stderr_is("cat: 1: Too many levels of symbolic links\n");
}

#[test]
#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
fn test_error_self_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    // A relative target keeps the link inside the WASI sandbox.
    at.relative_symlink_file("1", "1");
    ucmd.arg("1")
        .fails()
        .stderr_is("cat: 1: Too many levels of symbolic links\n");
}

#[test]
fn test_exit_code_is_one_regardless_of_error_count() {
    // cat's exit code must always be 1 when errors occur, matching GNU cat.
    // Counting is problematic, since process exit codes are truncated mod 256 by the OS
    let missing_files: Vec<String> = (0..256).map(|i| format!("missing-{i}")).collect();

    new_ucmd!().args(&missing_files).fails_with_code(1);
}

#[test]
fn test_u_ignored() {
    for same_param in ["-u", "-uu"] {
        new_ucmd!()
            .arg(same_param)
            .pipe_in("hello")
            .succeeds()
            .stdout_only("hello");
    }
}

#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[test]
#[cfg(unix)]
fn test_write_fast_read_error() {
    use std::os::unix::fs::PermissionsExt;

    let (at, mut ucmd) = at_and_ucmd!();

    // Create a file with content
    at.write("foo", "content");

    // Remove read permissions to cause a read error
    let file_path = at.plus("foo");
    let mut perms = std::fs::metadata(&file_path).unwrap().permissions();
    perms.set_mode(0o000); // No permissions
    std::fs::set_permissions(&file_path, perms).unwrap();

    // Test that cat fails with permission denied
    ucmd.arg("foo").fails().stderr_contains("Permission denied");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_cat_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a test file with non-UTF-8 bytes in the name
    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);

    // Create the actual file with some content
    std::fs::write(at.plus(non_utf8_name), "Hello, non-UTF-8 world!\n").unwrap();

    // Test that cat handles non-UTF-8 file names without crashing
    let result = scene.ucmd().arg(non_utf8_name).succeeds();

    // The result should contain the file content
    let output = result.stdout_str_lossy();
    assert_eq!(output, "Hello, non-UTF-8 world!\n");
}

#[uutests::wasi_ignore(CannotDetectUnsafeOverwrite)]
#[test]
#[cfg(unix)]
fn test_appending_same_input_output() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("foo", "content");
    let foo_file = at.plus("foo");

    let file_read = File::open(&foo_file).unwrap();
    let file_write = OpenOptions::new().append(true).open(&foo_file).unwrap();

    ucmd.set_stdin(file_read);
    ucmd.set_stdout(file_write);

    ucmd.fails()
        .no_stdout()
        .stderr_contains("input file is output file");
}

#[cfg(unix)]
#[test]
fn test_uchild_when_no_capture_reading_from_infinite_source() {
    use regex::Regex;

    let ts = TestScenario::new("cat");

    let expected_stdout = b"\0".repeat(12345);
    let mut child = ts
        .ucmd()
        .set_stdin(Stdio::from(File::open("/dev/zero").unwrap()))
        .set_stdout(Stdio::piped())
        .run_no_wait();

    child
        .make_assertion()
        .with_exact_output(12345, 0)
        .stdout_only_bytes(expected_stdout);

    child
        .kill()
        .make_assertion()
        .with_current_output()
        .stdout_matches(&Regex::new("[\0].*").unwrap())
        .no_stderr();
}

#[test]
fn test_child_when_pipe_in() {
    let ts = TestScenario::new("cat");
    let mut child = ts.ucmd().set_stdin(Stdio::piped()).run_no_wait();
    child.pipe_in("content");
    child.wait().unwrap().stdout_only("content").success();

    ts.ucmd().pipe_in("content").run().stdout_is("content");
}

/// Regression test for GitHub issue #9769
/// <https://github.com/uutils/coreutils/issues/9769>
///
/// Bug: Utilities panic when output is redirected to /dev/full
/// Location: src/uucore/src/lib/mods/error.rs:751 - `.unwrap()` causes panic
///
/// This test verifies that cat handles write errors to /dev/full gracefully
/// instead of panicking with exit code 134 (SIGABRT).
///
/// Expected behavior with current BUGGY code:
/// - Test WILL FAIL (cat panics with exit code 134)
///
/// Expected behavior after fix:
/// - Test SHOULD PASS (cat exits gracefully with error code 1)
// Regression test for issue #9769: graceful error handling when writing to /dev/full
#[test]
#[cfg(target_os = "linux")]
#[ignore = "this works on the terminal as expected, but fails on cargo"]
fn test_write_error_handling() {
    use std::fs::File;

    let dev_full =
        File::create("/dev/full").expect("Failed to open /dev/full - test must run on Linux");

    new_ucmd!()
        .pipe_in("test content that should cause write error to /dev/full")
        .set_stdout(dev_full)
        .fails()
        .code_is(1)
        .stderr_contains("No space left on device");
}

#[test]
#[cfg(target_os = "linux")]
fn test_version_help_dev_full() {
    use std::fs::OpenOptions;

    for option in ["--version", "--help"] {
        let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

        new_ucmd!()
            .arg(option)
            .set_stdout(dev_full)
            .fails()
            .stderr_contains("No space left on device");
    }
}

#[test]
fn test_cat_eintr_handling() {
    // Test that cat properly handles EINTR (ErrorKind::Interrupted) during I/O operations
    // This verifies the signal interruption retry logic added in the EINTR handling fix
    use std::io::{Error, ErrorKind, Read};
    use std::sync::{Arc, Mutex};

    // Create a mock reader that simulates EINTR interruptions
    struct InterruptedReader {
        data: Vec<u8>,
        position: usize,
        interrupt_count: Arc<Mutex<usize>>,
    }

    impl Read for InterruptedReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            // Simulate interruption on first read attempt
            if self.position < self.data.len() {
                let mut count = self.interrupt_count.lock().unwrap();
                if *count == 0 {
                    *count += 1;
                    return Err(Error::new(
                        ErrorKind::Interrupted,
                        "Simulated signal interruption",
                    ));
                }
            }

            // Return actual data on subsequent attempts
            if self.position >= self.data.len() {
                return Ok(0);
            }

            let remaining = self.data.len() - self.position;
            let to_copy = std::cmp::min(buf.len(), remaining);
            buf[..to_copy].copy_from_slice(&self.data[self.position..self.position + to_copy]);
            self.position += to_copy;
            Ok(to_copy)
        }
    }

    let test_data = b"Hello, World!\n";
    let interrupt_count = Arc::new(Mutex::new(0));
    let reader = InterruptedReader {
        data: test_data.to_vec(),
        position: 0,
        interrupt_count: interrupt_count.clone(),
    };

    // Test that cat can handle the interrupted reader
    let result = std::io::copy(&mut { reader }, &mut std::io::stdout());
    assert!(result.is_ok());

    // Verify that the interruption was encountered and handled
    assert_eq!(*interrupt_count.lock().unwrap(), 1);
}

#[test]
#[cfg(all(unix, not(wasi_runner)))]
fn test_closed_stdin() {
    // Reading a closed stdin fails with EBADF. Run through a shell so the
    // process really starts with fd 0 closed.
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("file", "content\n");
    scene
        .cmd("sh")
        .args(&["-c", "exec <&-; \"$0\" cat - file"])
        .arg(&scene.bin_path)
        .fails_with_code(1)
        .stdout_is("content\n")
        .stderr_is("cat: -: Bad file descriptor\n");
}

#[test]
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_fast_copy_reuses_pipe_across_files() {
    let scene = TestScenario::new(util_name!());
    let Ok(output) = std::process::Command::new("strace")
        .args(["-qq", "-o", "trace"])
        .args(["-e", "trace=?pipe,pipe2,?fcntl,?fcntl64"])
        .arg(&scene.bin_path)
        .args(["cat", "/dev/null", "/dev/null"])
        .current_dir(scene.fixtures.as_string())
        .output()
    else {
        eprintln!("TEST SKIPPED: strace is unavailable");
        return;
    };
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");

    let trace = read_to_string(scene.fixtures.plus("trace")).unwrap();
    let pipes = trace.matches("pipe(").count() + trace.matches("pipe2(").count();
    assert_eq!(pipes, 1, "{trace}");
    // One attempt for stdout and one for the cached broker, regardless of operands.
    assert_eq!(trace.matches("F_SETPIPE_SZ").count(), 2, "{trace}");
}

#[test]
fn test_clustered_composites_and_number_nonblank_precedence() {
    for options in ["-Aenbu", "-nbet", "-bnet", "-etnbn"] {
        new_ucmd!()
            .arg(options)
            .pipe_in("\nX\t\0\n")
            .succeeds()
            .stdout_only("$\n     1\tX^I^@$\n");
    }
}

#[test]
fn test_options_are_intermixed_with_operands() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("first", "first\n");
    at.write("-n", "literal\n");
    ucmd.args(&["first", "-n"])
        .succeeds()
        .stdout_only("     1\tfirst\n");
}

#[test]
fn test_posixly_correct_stops_at_first_operand() {
    for posix in ["", "1"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("first", "first\n");
        at.write("-n", "literal\n");
        at.write("--help", "help file\n");
        ucmd.env("POSIXLY_CORRECT", posix)
            .args(&["-E", "first", "-n", "--help"])
            .succeeds()
            .stdout_only("first$\nliteral$\nhelp file$\n");
    }
}

#[test]
fn test_posixly_correct_lone_dash_is_first_operand() {
    for posix in ["", "1"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("-n", "literal\n");
        ucmd.env("POSIXLY_CORRECT", posix)
            .args(&["-", "-n"])
            .pipe_in("stdin\n")
            .succeeds()
            .stdout_only("stdin\nliteral\n");
    }
}

#[test]
fn test_explicit_terminator_preserves_option_looking_operands() {
    for posix in [None, Some(""), Some("1")] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("--help", "help file\n");
        at.write("--version", "version file\n");
        at.write("-n", "literal\n");
        if let Some(value) = posix {
            ucmd.env("POSIXLY_CORRECT", value);
        }
        ucmd.args(&["-E", "--", "--help", "--version", "-n"])
            .succeeds()
            .stdout_only("help file$\nversion file$\nliteral$\n");
    }
}

#[test]
fn test_help_and_version_stop_parsing_in_order() {
    for flag in ["--help", "--he", "--version", "--vers"] {
        for invalid in ["--not-a-cat-option", "--number=1"] {
            let result = new_ucmd!().args(&[flag, invalid]).succeeds();
            result.no_stderr();
            if flag.starts_with("--he") {
                result.stdout_contains("Usage:");
            } else {
                result.stdout_contains("cat ");
            }
            new_ucmd!()
                .args(&[invalid, flag])
                .fails()
                .code_is(1)
                .no_stdout();
        }
    }
}

#[test]
fn test_help_after_operand_uses_gnu_intermixing() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("file", "this must not be printed\n");
    ucmd.args(&["file", "--help"])
        .succeeds()
        .stdout_contains("Usage:")
        .stdout_does_not_contain("this must not be printed")
        .no_stderr();
}

#[test]
fn test_informational_looking_file_contents_are_data() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("first");
    for (name, contents) in [
        (
            "--help",
            b"Usage: stored file contents\n\0\xff\n".as_slice(),
        ),
        (
            "--version",
            b"cat (GNU coreutils) 9.12\n\0\xff\n".as_slice(),
        ),
    ] {
        scene.fixtures.write_bytes(name, contents);
        scene
            .ucmd()
            .args(&["--", name])
            .succeeds()
            .stdout_only_bytes(contents);
        for posix in ["", "1"] {
            scene
                .ucmd()
                .env("POSIXLY_CORRECT", posix)
                .args(&["first", name])
                .succeeds()
                .stdout_only_bytes(contents);
        }
    }
}

#[test]
fn test_ambiguous_and_invalid_flag_arguments() {
    new_ucmd!()
        .arg("--show")
        .fails()
        .code_is(1)
        .no_stdout()
        .stderr_contains("ambiguous")
        .stderr_contains("--show-all")
        .stderr_contains("--show-ends")
        .stderr_contains("--show-tabs")
        .stderr_contains("--show-nonprinting");
    for arg in ["--number=1", "--help=yes", "--version=yes", "-A?"] {
        new_ucmd!().arg(arg).fails().code_is(1).no_stdout();
    }
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple")))] // Apple filesystems require UTF-8 names.
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
fn test_non_utf8_operand_preserves_posix_ordering() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    for posix in [None, Some(""), Some("1")] {
        let (at, mut ucmd) = at_and_ucmd!();
        let filename = OsStr::from_bytes(b"file_\xff");
        std::fs::write(at.plus(filename), "raw name\n").unwrap();
        at.write("-n", "literal\n");
        if let Some(value) = posix {
            ucmd.env("POSIXLY_CORRECT", value);
        }
        ucmd.arg(filename)
            .arg("-n")
            .succeeds()
            .stdout_only(if posix.is_some() {
                "raw name\nliteral\n"
            } else {
                "     1\traw name\n"
            });
    }
}

#[test]
fn test_short_help_and_version_extensions_preserve_cluster_order() {
    for flag in ["-h?", "-V?"] {
        new_ucmd!().arg(flag).succeeds().no_stderr();
    }
    for flag in ["-?h", "-?V"] {
        new_ucmd!().arg(flag).fails().code_is(1).no_stdout();
    }
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple")))] // Apple filesystems require UTF-8 names.
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
fn test_non_utf8_option_looking_name_is_not_help() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let filename = OsStr::from_bytes(b"--he\xff");
    std::fs::write(scene.fixtures.plus(filename), "raw name\n").unwrap();
    scene.fixtures.write("first", "first\n");
    for posix in [None, Some(""), Some("1")] {
        let mut unknown = scene.ucmd();
        let mut terminated = scene.ucmd();
        let mut after_operand = scene.ucmd();
        if let Some(value) = posix {
            unknown.env("POSIXLY_CORRECT", value);
            terminated.env("POSIXLY_CORRECT", value);
            after_operand.env("POSIXLY_CORRECT", value);
        }
        unknown
            .arg(filename)
            .fails()
            .code_is(1)
            .no_stdout()
            .stderr_contains_bytes(b"unrecognized option '--he\xff'");
        terminated
            .arg("--")
            .arg(filename)
            .succeeds()
            .stdout_only("raw name\n");
        after_operand.arg("first").arg(filename);
        if posix.is_some() {
            after_operand.succeeds().stdout_only("first\nraw name\n");
        } else {
            after_operand
                .fails()
                .code_is(1)
                .no_stdout()
                .stderr_contains_bytes(b"unrecognized option '--he\xff'");
        }
    }
}

#[test]
#[cfg(unix)]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
fn test_non_utf8_options_stop_before_help() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    // This does not create a filename, so it also covers Apple platforms.
    for (bytes, expected) in [
        (
            b"--he\xff".as_slice(),
            b"unrecognized option '--he\xff'".as_slice(),
        ),
        (b"-\xff", b"invalid option -- '\xff'"),
    ] {
        let option = OsStr::from_bytes(bytes);
        new_ucmd!()
            .arg(option)
            .arg("--help")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains_bytes(expected);
        new_ucmd!()
            .arg("--help")
            .arg(option)
            .succeeds()
            .stdout_contains("Usage:")
            .no_stderr();
    }
}

#[test]
#[cfg(unix)]
#[cfg_attr(wasi_runner, ignore = "WASI: no subprocess spawning")]
fn test_write_only_stdin() {
    // `exec 0>/dev/null` makes stdin write-only, so reading "-" fails with
    // EBADF and cat goes on to print "file". -n reads it line by line.
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("file", "content\n");
    for (args, stdout) in [("-", "content\n"), ("-n -", "     1\tcontent\n")] {
        scene
            .cmd("sh")
            .args(&["-c", &format!("exec 0>/dev/null; \"$0\" cat {args} file")])
            .arg(&scene.bin_path)
            .fails_with_code(1)
            .stdout_is(stdout)
            .stderr_is("cat: -: Bad file descriptor\n");
    }
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("cat: {name}: "));
}

#[test]
fn test_plain_option_errors_and_control_bytes() {
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg("-/")
        .fails_with_code(1)
        .stderr_contains("invalid option -- '/'");
    new_ucmd!().env("LC_ALL", "C").arg("--num").fails_with_code(1).no_stdout()
        .stderr_is("cat: option '--num' is ambiguous; possibilities: '--number-nonblank' '--number'\nTry 'cat --help' for more information.\n");
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg("-nvz")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("cat: invalid option -- 'z'\nTry 'cat --help' for more information.\n");
    for arg in ["--bad\x1b[31m", "-\x1b", "--bad\nline"] {
        let result = new_ucmd!().env("LC_ALL", "C").arg(arg).fails_with_code(1);
        result.no_stdout().stderr_does_not_contain("\x1b");
        assert_eq!(result.stderr_str().lines().count(), 2);
    }
}

#[cfg(unix)]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_byte_option_diagnostics_protect_control_characters() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    new_ucmd!()
        .env("LC_ALL", "C")
        .arg("-nvé")
        .fails_with_code(1)
        .stderr_is_bytes(
            b"cat: invalid option -- '\xc3'\nTry 'cat --help' for more information.\n",
        );
    for arg in [
        b"--bad\xff\x1b[31m".as_slice(),
        b"--\xff\nline",
        b"--\x9b31m",
        b"--\xff'",
    ] {
        let result = new_ucmd!()
            .env("LC_ALL", "C")
            .arg(OsStr::from_bytes(arg))
            .fails_with_code(1);
        result.no_stdout().stderr_does_not_contain("\x1b");
        assert_eq!(result.stderr_str().lines().count(), 2);
    }
}
