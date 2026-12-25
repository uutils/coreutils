// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore crème brûlée

use rstest::rstest;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::unwrap_or_return;
use uutests::util::{TestScenario, expected_result};
use uutests::util_name;

use std::fs::{File, FileTimes, metadata};
use std::os::unix::fs::MetadataExt;
use std::time::{Duration, UNIX_EPOCH};

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_invalid_option() {
    new_ucmd!().arg("-w").arg("-q").arg("/").fails();
}

#[test]
fn test_format_hyphen_leading_as_separate_arg() {
    // A hyphen-leading format string passed as its own argument (not
    // attached with `=`) must not be mistaken for a new, unrecognized
    // flag.
    new_ucmd!()
        .args(&["--format", "-%n", "/"])
        .succeeds()
        .stdout_is("-/\n");
    new_ucmd!()
        .args(&["--printf", "-%n", "/"])
        .succeeds()
        .stdout_is("-/");
    new_ucmd!()
        .args(&["-c", "-%n", "/"])
        .succeeds()
        .stdout_is("-/\n");
}

#[rstest]
#[case::format(&["-c", "%n", "-c", "%s"], "12\n")]
#[case::printf(&["--printf", "%n", "--printf", "%s"], "12")]
#[case::dereference(&["-L", "-L", "-c", "%s"], "12\n")]
#[case::terse(&["-t", "-t", "-c", "%s"], "12\n")]
#[case::file_system(&["-f", "-f", "-c", "%n"], "f\n")]
fn test_repeated_option(#[case] args: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello world\n");
    ucmd.args(args).arg("f").succeeds().stdout_only(expected);
}

#[cfg(unix)]
const NORMAL_FORMAT_STR: &str =
    "%a %A %b %B %d %D %f %F %g %G %h %i %m %n %o %s %u %U %x %X %y %Y %z %Z"; // avoid "%w %W" (birth/creation) due to `stat` limitations and linux kernel & rust version capability variations
#[cfg(any(target_os = "linux", target_os = "android"))]
const DEV_FORMAT_STR: &str =
    "%a %A %b %B %d %D %f %F %g %G %h %i %m %n %o %s (%t/%T) %u %U %w %W %x %X %y %Y %z %Z";
#[cfg(target_os = "linux")]
const FS_FORMAT_STR: &str = "%b %c %i %l %n %s %S %t %T"; // avoid "%a %d %f" which can cause test failure due to race conditions

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_terse_fs_format() {
    let args = ["-f", "-t", "/proc"];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[test]
#[cfg(target_os = "linux")]
fn test_fs_format() {
    let args = ["-f", "-c", FS_FORMAT_STR, "/dev/shm"];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

// Like GNU, a file size is unsigned, so `+` and ` ` add no sign to it.
#[rstest]
#[case::plus("%+s", "12")]
#[case::space("% s", "12")]
#[case::plus_with_precision("%+.3s", "012")]
fn test_printf_size_takes_no_sign(#[case] format: &str, #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello world\n");
    ucmd.args(&["--printf", format, "f"])
        .succeeds()
        .stdout_only(expected);
}

#[rstest]
#[case::plus("%.+5s", "?5s")]
#[case::minus("%.-2s", "?2s")]
#[case::with_width("%5.+3s|", "?3s|")]
#[case::leading_zero("%.05s", "00012")]
fn test_printf_precision_takes_no_sign(#[case] format: &str, #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello world\n");
    ucmd.args(&["--printf", format, "f"])
        .succeeds()
        .stdout_only(expected);
}

// Like GNU, a width or precision above `INT_MAX` drops the whole directive.
#[rstest]
#[case::width("A%99999999999999999999sB")]
#[case::precision("A%.99999999999999999999dB")]
#[case::both("A%99999999999999999999.99999999999999999999sB")]
#[case::width_above_int_max("A%2147483648sB")]
#[case::precision_above_int_max("A%.2147483648sB")]
#[case::unknown_conversion("A%99999999999999999999zB")]
#[case::quoted_name("A%99999999999999999999QnB")]
#[case::major_device("A%99999999999999999999HdB")]
fn test_printf_width_above_int_max_drops_directive(#[case] format: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello world\n");
    ucmd.args(&["--printf", format, "f"])
        .succeeds()
        .stdout_only("AB");
}

// GNU prints the free and total block and free node counts of `-f` as signed
// numbers and the fundamental block size as an unsigned one.
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_fs_printf_sign() {
    let ts = TestScenario::new(util_name!());
    for format in ["%+a", "%+b", "%+d", "%+f"] {
        let result = ts.ucmd().args(&["-f", "--printf", format, "."]).succeeds();
        assert!(result.stdout_str().starts_with('+'), "{format}");
    }
    let result = ts.ucmd().args(&["-f", "--printf", "%+S", "."]).succeeds();
    assert!(!result.stdout_str().starts_with('+'));
}

#[test]
// `stat -f` is only implemented for these targets; elsewhere `fs_type` is
// still `unimplemented!()`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_fs_default_format_block_size_label() {
    // GNU prints "Block size:", not "Block Size:".
    new_ucmd!()
        .args(&["-f", "/"])
        .succeeds()
        .stdout_contains("Block size:");
}

#[test]
// `stat -f` is only implemented for these targets; elsewhere `fs_type` is
// still `unimplemented!()`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_fs_default_format_quotes_name() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.touch("a b");
    ts.ucmd()
        .args(&["-f", "a b"])
        .succeeds()
        .stdout_contains("  File: 'a b'\n");
    ts.ucmd()
        .args(&["-f", "-t", "a b"])
        .succeeds()
        .stdout_str_check(|s| s.starts_with("'a b' "));
}

#[cfg(unix)]
#[test]
fn test_terse_normal_format() {
    // note: contains birth/creation date which increases test fragility
    // * results may vary due to built-in `stat` limitations as well as linux kernel and rust version capability variations
    let args = ["-t", "/"];
    let ts = TestScenario::new(util_name!());
    let actual = ts.ucmd().args(&args).succeeds().stdout_move_str();
    let expect = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    println!("actual: {actual:?}");
    println!("expect: {expect:?}");
    let v_actual: Vec<&str> = actual.trim().split(' ').collect();
    let mut v_expect: Vec<&str> = expect.trim().split(' ').collect();
    assert!(!v_expect.is_empty());

    // uu_stat does not support selinux
    if v_actual.len() == v_expect.len() - 1 && v_expect[v_expect.len() - 1].contains(':') {
        // assume last element contains: `SELinux security context string`
        v_expect.pop();
    }

    // * allow for inequality if `stat` (aka, expect) returns "0" (unknown value)
    assert!(
        expect == "0"
            || expect == "0\n"
            || v_actual
                .iter()
                .zip(v_expect.iter())
                .all(|(a, e)| a == e || *e == "0" || *e == "0\n")
    );
}

#[cfg(unix)]
#[test]
fn test_format_created_time() {
    let args = ["-c", "%w", "/bin"];
    let ts = TestScenario::new(util_name!());
    let actual = ts.ucmd().args(&args).succeeds().stdout_move_str();
    let expect = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    println!("actual: {actual:?}");
    println!("expect: {expect:?}");
    // note: using a regex instead of `split_whitespace()` in order to detect whitespace differences
    let re = regex::Regex::new(r"\s").unwrap();
    let v_actual: Vec<&str> = re.split(&actual).collect();
    let v_expect: Vec<&str> = re.split(&expect).collect();
    assert!(!v_expect.is_empty());
    // * allow for inequality if `stat` (aka, expect) returns "-" (unknown value)
    assert!(
        expect == "-"
            || expect == "-\n"
            || v_actual
                .iter()
                .zip(v_expect.iter())
                .all(|(a, e)| a == e || *e == "-" || *e == "-\n")
    );
}

#[cfg(unix)]
#[test]
fn test_format_created_seconds() {
    let args = ["-c", "%W", "/bin"];
    let ts = TestScenario::new(util_name!());
    let actual = ts.ucmd().args(&args).succeeds().stdout_move_str();
    let expect = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    println!("actual: {actual:?}");
    println!("expect: {expect:?}");
    // note: using a regex instead of `split_whitespace()` in order to detect whitespace differences
    let re = regex::Regex::new(r"\s").unwrap();
    let v_actual: Vec<&str> = re.split(&actual).collect();
    let v_expect: Vec<&str> = re.split(&expect).collect();
    assert!(!v_expect.is_empty());
    // * allow for inequality if `stat` (aka, expect) returns "0" (unknown value)
    assert!(
        expect == "0"
            || expect == "0\n"
            || v_actual
                .iter()
                .zip(v_expect.iter())
                .all(|(a, e)| a == e || *e == "0" || *e == "0\n")
    );
}

#[cfg(unix)]
#[test]
fn test_normal_format() {
    let args = ["-c", NORMAL_FORMAT_STR, "/bin"];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
#[test]
fn test_symlinks() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut tested: bool = false;
    // arbitrarily chosen symlinks with hope that the CI environment provides at least one of them
    for file in [
        "/bin/sh",
        "/data/data/com.termux/files/usr/bin/sh", // spell-checker:disable-line
        "/bin/sudoedit",
        "/usr/bin/ex",
        "/etc/localtime",
        "/etc/aliases",
    ] {
        if at.file_exists(file) && at.is_symlink(file) {
            tested = true;
            let args = ["-c", NORMAL_FORMAT_STR, file];
            let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
            ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
            // -L, --dereference    follow links
            let args = ["-L", "-c", NORMAL_FORMAT_STR, file];
            let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
            ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
        }
    }
    assert!(tested, "No symlink found to test in this environment");
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
#[test]
fn test_char() {
    // TODO: "(%t) (%x) (%w)" deviate from GNU stat for `character special file` on macOS
    // Diff < left / right > :
    // <"(f0000) (2021-05-20 23:08:03.442555000 +0200) (1970-01-01 01:00:00.000000000 +0100)\n"
    // >"(f) (2021-05-20 23:08:03.455598000 +0200) (-)\n"
    let args = [
        "-c",
        #[cfg(any(target_os = "linux", target_os = "android"))]
        DEV_FORMAT_STR,
        #[cfg(target_os = "linux")]
        "/dev/pts/ptmx",
        #[cfg(target_vendor = "apple")]
        "%a %A %b %B %d %D %f %F %g %G %h %i %m %n %o %s (/%T) %u %U %W %X %y %Y %z %Z",
        #[cfg(any(target_vendor = "apple", target_os = "android"))]
        "/dev/ptmx",
    ];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    eprintln!("{expected_stdout}");
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[cfg(target_os = "linux")]
#[test]
fn test_printf_atime_ctime_mtime_precision() {
    let args = ["-c", "%.0Y %.1Y %.2X %.2Y %.2Z", "/dev/pts/ptmx"];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    eprintln!("{expected_stdout}");
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[cfg(feature = "touch")]
#[test]
fn test_timestamp_format() {
    let ts = TestScenario::new(util_name!());

    // Create a file with a specific timestamp for testing
    ts.ccmd("touch")
        .args(&["-d", "1970-01-01 18:43:33.023456789", "k"])
        .succeeds()
        .no_stderr();

    let test_cases = vec![
        // Basic timestamp formats
        ("%Y", "67413"),
        ("%.Y", "67413.023456789"),
        ("%.1Y", "67413.0"),
        ("%.3Y", "67413.023"),
        ("%.6Y", "67413.023456"),
        ("%.9Y", "67413.023456789"),
        // Width and padding tests
        ("%13.6Y", " 67413.023456"),
        ("%013.6Y", "067413.023456"),
        ("%-13.6Y", "67413.023456 "),
        // Longer width/precision combinations
        ("%18.10Y", "  67413.0234567890"),
        ("%I18.10Y", "  67413.0234567890"),
        ("%018.10Y", "0067413.0234567890"),
        ("%-18.10Y", "67413.0234567890  "),
    ];

    for (format_str, expected) in test_cases {
        let result = ts
            .ucmd()
            .args(&["-c", format_str, "k"])
            .succeeds()
            .stdout_move_str();

        assert_eq!(
            result,
            format!("{expected}\n"),
            "Format '{format_str}' failed.\nExpected: '{expected}'\nGot: '{result}'",
        );
    }
}

#[test]
fn test_timestamp_format_preserves_nanoseconds() {
    let ts = TestScenario::new(util_name!());
    let path = ts.fixtures.plus("timestamp");
    let file = File::create(&path).unwrap();

    let timestamp = UNIX_EPOCH + Duration::new(1_755_300_000, 123_456_789);
    file.set_times(
        FileTimes::new()
            .set_accessed(timestamp)
            .set_modified(timestamp),
    )
    .unwrap();

    let metadata = metadata(&path).unwrap();
    let expected = format!(
        "1755300000.123456789 1755300000.123456789 {}.{:09}\n",
        metadata.ctime(),
        metadata.ctime_nsec()
    );

    ts.ucmd()
        .args(&["-c", "%.9X %.9Y %.9Z", "timestamp"])
        .succeeds()
        .stdout_is(expected);
}

#[test]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_timestamp_format_before_epoch() {
    let ts = TestScenario::new(util_name!());
    let path = ts.fixtures.plus("timestamp");
    let file = File::create(&path).unwrap();

    let timestamp = UNIX_EPOCH - Duration::new(0, 876_543_211);
    file.set_times(
        FileTimes::new()
            .set_accessed(timestamp)
            .set_modified(timestamp),
    )
    .unwrap();

    ts.ucmd()
        .args(&["-c", "%.1X %.3X %.9X %.1Y %.3Y %.9Y", "timestamp"])
        .succeeds()
        .stdout_is("-0.8 -0.876 -0.876543211 -0.8 -0.876 -0.876543211\n");
}

#[test]
fn test_timestamp_format_before_epoch_truncation() {
    let ts = TestScenario::new(util_name!());
    let file = File::create(ts.fixtures.plus("fractional-time")).unwrap();
    let timestamp = UNIX_EPOCH - Duration::new(2, 234_567_891);
    file.set_times(
        FileTimes::new()
            .set_accessed(timestamp)
            .set_modified(timestamp),
    )
    .unwrap();

    for directive in ['X', 'Y'] {
        let format = format!(
            "%{directive}|%.0{directive}|%.{directive}|%.2{directive}|%.6{directive}|%.12{directive}"
        );
        ts.ucmd()
            .args(&["-c", &format, "fractional-time"])
            .succeeds()
            .stdout_is("-3|-3|-2.234567891|-2.23|-2.234567|-2.234567891000\n");
    }
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
#[test]
fn test_date() {
    // Just test the date for the time 0.3 change
    let args = [
        "-c",
        #[cfg(any(target_os = "linux", target_os = "android"))]
        "%z",
        #[cfg(target_os = "linux")]
        "/bin/sh",
        #[cfg(target_vendor = "apple")]
        "%z",
        #[cfg(any(target_vendor = "apple", target_os = "android"))]
        "/bin/sh",
    ];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
    // Just test the date for the time 0.3 change
    let args = [
        "-c",
        #[cfg(any(target_os = "linux", target_os = "android"))]
        "%z",
        #[cfg(target_os = "linux")]
        "/dev/ptmx",
        #[cfg(target_vendor = "apple")]
        "%z",
        #[cfg(any(target_vendor = "apple", target_os = "android"))]
        "/dev/ptmx",
    ];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}
#[cfg(unix)]
#[test]
fn test_multi_files() {
    let args = [
        "-c",
        NORMAL_FORMAT_STR,
        "/dev",
        "/usr/lib",
        #[cfg(target_os = "linux")]
        "/etc/fstab",
        "/var",
    ];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[cfg(unix)]
#[test]
fn test_printf() {
    let args = [
        "--printf=123%-# 15q\\r\\\"\\\\\\a\\b\\x1B\\f\\x0B%+020.23m\\x12\\167\\132\\112\\n",
        "/",
    ];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[test]
#[cfg(unix)]
fn test_pipe_fifo() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("FIFO");
    ucmd.arg("FIFO")
        .succeeds()
        .no_stderr()
        .stdout_contains("fifo")
        .stdout_contains("File: FIFO");
}

// TODO(#7583): Re-enable on Mac OS X (and possibly other Unix platforms)
#[test]
#[cfg(all(
    unix,
    not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "freebsd",
        target_os = "openbsd"
    ))
))]
fn test_stdin_pipe_fifo1() {
    // $ echo | stat -
    // File: -
    // Size: 0               Blocks: 0          IO Block: 4096   fifo
    new_ucmd!()
        .arg("-")
        .set_stdin(std::process::Stdio::piped())
        .succeeds()
        .no_stderr()
        .stdout_contains("fifo")
        .stdout_contains("File: -");
    new_ucmd!()
        .args(&["-L", "-"])
        .set_stdin(std::process::Stdio::piped())
        .succeeds()
        .no_stderr()
        .stdout_contains("fifo")
        .stdout_contains("File: -");
}

// TODO(#7583): Re-enable on Mac OS X (and maybe Android)
#[test]
#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
fn test_stdin_pipe_fifo2() {
    // $ stat -
    // File: -
    // Size: 0               Blocks: 0          IO Block: 1024   character special file
    new_ucmd!()
        .arg("-")
        .set_stdin(std::process::Stdio::null())
        .succeeds()
        .no_stderr()
        .stdout_contains("character special file")
        .stdout_contains("File: -");
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_stdin_with_fs_option() {
    // $ stat -f -
    new_ucmd!()
        .arg("-f")
        .arg("-")
        .set_stdin(std::process::Stdio::null())
        .fails_with_code(1)
        .stderr_contains("using '-' to denote standard input does not work in file system mode");
}

#[test]
#[cfg(all(
    unix,
    not(any(
        target_vendor = "apple",
        target_os = "android",
        target_os = "freebsd",
        target_os = "openbsd"
    ))
))]
fn test_stdin_redirect() {
    // $ touch f && stat - < f
    // File: -
    // Size: 0               Blocks: 0          IO Block: 4096   regular empty file
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("f");
    ts.ucmd()
        .arg("-")
        .set_stdin(File::open(at.plus("f")).unwrap())
        .succeeds()
        .no_stderr()
        .stdout_contains("regular empty file")
        .stdout_contains("File: -");
}

#[test]
fn test_without_argument() {
    new_ucmd!()
        .fails()
        .stderr_contains("the following required arguments were not provided"); // clap provided message
}

#[test]
fn test_quoting_style_default() {
    // By default, a name is only quoted when needed (shell-escape).
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("plain");
    at.touch("a b");
    at.relative_symlink_file("plain", "link");
    ts.ucmd()
        .args(&["-c", "%N", "plain", "a b", "link"])
        .succeeds()
        .stdout_only("plain\n'a b'\nlink -> plain\n");

    ts.ucmd()
        .arg("a b")
        .succeeds()
        .stdout_contains("  File: 'a b'\n");
}

#[test]
fn test_quoted_name_directive() {
    // %Qn quotes the name like %N, without dereferencing a symbolic link.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a b");
    at.relative_symlink_file("a b", "link");
    ts.ucmd()
        .args(&["-c", "%Qn|%-6Qn|", "a b", "link"])
        .succeeds()
        .stdout_only("'a b'|'a b' |\nlink|link  |\n");

    ts.ucmd()
        .env("QUOTING_STYLE", "c")
        .args(&["-f", "-c", "%Qn", "a b"])
        .succeeds()
        .stdout_only("\"a b\"\n");

    ts.ucmd()
        .args(&["-t", "a b"])
        .succeeds()
        .stdout_str_check(|s| s.starts_with("'a b' "));
}

#[test]
fn test_quoting_style_env() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("it's");
    at.touch("tab\there");
    for (style, expected) in [
        ("literal", "it's\ntab\there\n"),
        ("shell", "\"it's\"\n'tab\there'\n"),
        ("shell-always", "\"it's\"\n'tab\there'\n"),
        ("shell-escape", "\"it's\"\n'tab'$'\\t''here'\n"),
        ("shell-escape-always", "\"it's\"\n'tab'$'\\t''here'\n"),
        ("c", "\"it's\"\n\"tab\\there\"\n"),
        ("escape", "it's\ntab\\there\n"),
        ("locale", "'it\\'s'\n'tab\\there'\n"),
        ("clocale", "\"it's\"\n\"tab\\there\"\n"),
    ] {
        ts.ucmd()
            .env("QUOTING_STYLE", style)
            .args(&["-c", "%N", "it's", "tab\there"])
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_quoting_style_locale() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("'");
    ts.ucmd()
        .env("QUOTING_STYLE", "locale")
        .args(&["-c", "%N", "'"])
        .succeeds()
        .stdout_only("'\\''\n");

    ts.ucmd()
        .args(&["-c", "%N", "'"])
        .succeeds()
        .stdout_only("\"'\"\n");

    // testing file having "
    at.touch("\"");
    ts.ucmd()
        .args(&["-c", "%N", "\""])
        .succeeds()
        .stdout_only("\'\"\'\n");
}

#[test]
fn test_quoting_newline_in_filename() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // example from issue #9925
    at.touch("test\nnewline");
    ts.ucmd()
        .args(&["-c", r#"{"name":"%N"}"#, "test\nnewline"])
        .succeeds()
        .stdout_only("{\"name\":\"'test'$'\\n''newline'\"}\n");

    // with stat, contiguous escape characters are clumped into one escape sequence
    at.touch("contiguous\n\nescape_characters");
    ts.ucmd()
        .args(&["-c", "%N", "contiguous\n\nescape_characters"])
        .succeeds()
        .stdout_only("'contiguous'$'\\n\\n''escape_characters'\n");

    at.touch("multiple\nescape\ncharacters");
    ts.ucmd()
        .args(&["-c", "%N", "multiple\nescape\ncharacters"])
        .succeeds()
        .stdout_only("'multiple'$'\\n''escape'$'\\n''characters'\n");

    // testing other escape characters
    at.touch("\t \n \r \x01");
    ts.ucmd()
        .args(&["-c", "%N", "\t \n \r \x01"])
        .succeeds()
        .stdout_only("''$'\\t'' '$'\\n'' '$'\\r'' '$'\\001'\n");
}

#[test]
fn test_quoting_style_invalid_env() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("baguette");
    at.touch("Croissant");
    at.touch("Escargot");

    let needle = "ignoring invalid value of environment variable QUOTING_STYLE";

    // A bogus value triggers exactly one warning across multiple files and the
    // output falls back to the default (shell-escape) style.
    let res = ts
        .ucmd()
        .env("QUOTING_STYLE", "fromage")
        .args(&["-c", "nom=[%N]", "baguette", "Croissant", "Escargot"])
        .succeeds();
    res.stdout_is("nom=[baguette]\nnom=[Croissant]\nnom=[Escargot]\n");
    assert_eq!(res.stderr_str().matches(needle).count(), 1);

    // An empty value is also invalid and must be reported with empty quotes.
    ts.ucmd()
        .env("QUOTING_STYLE", "")
        .args(&["-c", "%N", "baguette"])
        .succeeds()
        .stdout_is("baguette\n")
        .stderr_is("stat: ignoring invalid value of environment variable QUOTING_STYLE: ''\n");

    // %%%N: a literal '%' followed by the quoted name, fallback style applies.
    ts.ucmd()
        .env("QUOTING_STYLE", "soufflé")
        .args(&["-c", "%%%N", "baguette"])
        .succeeds()
        .stdout_is("%baguette\n")
        .stderr_is(
            "stat: ignoring invalid value of environment variable QUOTING_STYLE: 'soufflé'\n",
        );

    // When the format never consults %N, QUOTING_STYLE must not be parsed at all.
    ts.ucmd()
        .env("QUOTING_STYLE", "crème-brûlée")
        .args(&["-c", "taille=%s genre:%F brut=%n", "baguette"])
        .succeeds()
        .no_stderr();
}

// Like printf, an integer conversion with a precision ignores the 0 flag.
#[uutests::wasi_ignore(NoPermissionBits)]
#[rstest]
#[case::size("%08.4s", "    0012")]
#[case::size_no_precision("%08s", "00000012")]
#[case::size_precision_zero("%08.0s", "      12")]
#[case::size_precision_dot("%08.s", "      12")]
#[case::octal_mode("%08.4a", "    0644")]
#[case::hex_mode("%08.4f", "    81a4")]
#[case::links("%08.4h", "    0001")]
fn test_printf_zero_flag_with_precision(#[case] format: &str, #[case] expected: &str) {
    use std::os::unix::fs::PermissionsExt;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "hello world\n");
    std::fs::set_permissions(at.plus("f"), std::fs::Permissions::from_mode(0o644)).unwrap();
    ucmd.args(&["--printf", format, "f"])
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_printf_octal_1() {
    let ts = TestScenario::new(util_name!());
    let expected_stdout = vec![0x0A, 0xFF]; // Newline + byte 255
    ts.ucmd()
        .args(&["--printf=\\012\\377", "."])
        .succeeds()
        .stdout_is_bytes(expected_stdout);
}

#[test]
fn test_printf_octal_2() {
    let ts = TestScenario::new(util_name!());
    let expected_stdout = vec![b'.', 0x0A, b'a', 0xFF, b'b'];
    ts.ucmd()
        .args(&["--printf=.\\012a\\377b", "."])
        .succeeds()
        .stdout_is_bytes(expected_stdout);
}

#[test]
fn test_printf_octal_out_of_range() {
    // Octal escapes whose value exceeds 255 wrap around, as they do in GNU stat.
    let ts = TestScenario::new(util_name!());
    let expected_stdout = vec![0x00, 0xFF]; // \400 -> 256 & 0xFF, \777 -> 511 & 0xFF
    ts.ucmd()
        .args(&["--printf=\\400\\777", "."])
        .succeeds()
        .stdout_is_bytes(expected_stdout);
}

#[test]
fn test_printf_incomplete_hex() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(&["--printf=\\x", "."])
        .succeeds()
        .stderr_contains("warning: incomplete hex escape");
}

#[test]
fn test_printf_bel_etc() {
    let ts = TestScenario::new(util_name!());
    let expected_stdout = vec![0x07, 0x08, 0x0C, 0x0A, 0x0D, 0x09]; // BEL, BS, FF, LF, CR, TAB
    ts.ucmd()
        .args(&["--printf=\\a\\b\\f\\n\\r\\t", "."])
        .succeeds()
        .stdout_is_bytes(expected_stdout);
}

#[test]
fn test_printf_invalid_directive() {
    let ts = TestScenario::new(util_name!());

    ts.ucmd()
        .args(&["--printf=%9", "."])
        .fails_with_code(1)
        .stderr_contains("'%9': invalid directive");

    ts.ucmd()
        .args(&["--printf=%9%", "."])
        .fails_with_code(1)
        .stderr_contains("'%9%': invalid directive");

    ts.ucmd()
        .args(&["--printf=%99999999999999999999%", "."])
        .fails_with_code(1)
        .stderr_contains("'%99999999999999999999%': invalid directive");
}

#[test]
fn test_format_flags_closed_by_percent_are_invalid() {
    // GNU rejects flag-only fragments ended by another '%', e.g. `%++-+%`.
    new_ucmd!()
        .args(&["--format=%++-+%1212x", "/"])
        .fails_with_code(1)
        .stderr_is("stat: '%++-+%': invalid directive\n");
}

#[test]
fn test_format_adds_newline_after_trailing_newline() {
    let ts = TestScenario::new(util_name!());
    // `--format` prints a newline after the output even when the format
    // already ends with one.
    for (fmt, expected) in [
        ("%n\n", ".\n\n"),
        ("\n", "\n\n"),
        ("%n\n\n", ".\n\n\n"),
        ("%%\n", "%\n\n"),
        // a directive that takes the newline as its conversion char
        ("%\n", "?\n"),
    ] {
        ts.ucmd()
            .args(&["-c", fmt, "."])
            .succeeds()
            .stdout_only(expected);
    }
    ts.ucmd()
        .args(&["--format=%n\n", ".", "."])
        .succeeds()
        .stdout_only(".\n\n.\n\n");
    ts.ucmd()
        .args(&["-t", "-c", "%n\n", "."])
        .succeeds()
        .stdout_only(".\n\n");
    // `--printf` adds nothing.
    ts.ucmd()
        .args(&["--printf=%n\n", "."])
        .succeeds()
        .stdout_only(".\n");
}

#[rstest]
#[case::format_short(&["-c", "", "."], "\n")]
#[case::format_long(&["--format=", "."], "\n")]
#[case::format_two_files(&["-c", "", ".", "."], "\n\n")]
#[case::format_terse(&["-t", "-c", "", "."], "\n")]
#[case::printf(&["--printf=", "."], "")]
fn test_empty_format_is_used(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_only(expected);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[rstest]
#[case::format(&["-f", "-c", "", "."], "\n")]
#[case::printf(&["-f", "--printf=", "."], "")]
fn test_fs_empty_format_is_used(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_only(expected);
}

#[test]
fn test_default_formats_end_with_a_single_newline() {
    let ts = TestScenario::new(util_name!());
    let mut cases: Vec<&[&str]> = vec![&["."], &["-t", "."]];
    if cfg!(any(target_os = "linux", target_os = "android")) {
        cases.extend([&["-f", "."][..], &["-f", "-t", "."]]);
    }
    for args in cases {
        let out = ts.ucmd().args(args).succeeds().stdout_move_str();
        assert!(
            out.ends_with('\n') && !out.ends_with("\n\n"),
            "{args:?}: {out:?}"
        );
    }
}

#[test]
fn test_invalid_directive_after_multibyte_char() {
    let ts = TestScenario::new(util_name!());
    // The text before the directive is printed, as GNU does. What is checked
    // here is the directive named: a multibyte char must not shift its offset.
    for (fmt, before, directive) in [("€%-", "€", "%-"), ("ä%0", "ä", "%0"), ("€%.", "€", "%.")]
    {
        ts.ucmd()
            .args(&["-c", fmt, "."])
            .fails_with_code(1)
            .stdout_is(before)
            .stderr_is(format!("stat: '{directive}': invalid directive\n"));
    }
}

#[test]
fn test_unknown_multibyte_directive_keeps_trailing_bytes() {
    let ts = TestScenario::new(util_name!());
    // Only the first byte of a multibyte char after `%` is taken as the
    // (unknown) directive, so the remaining bytes are still printed.
    for (fmt, expected) in [
        ("%\u{bf}", &b"?\xbf"[..]),
        ("a%\u{e9}b", &b"a?\xa9b"[..]),
        ("%\u{20ac}%n", &b"?\x82\xac."[..]),
        ("%5\u{20ac}", &b"?\x82\xac"[..]),
        // GNU keeps it even when the width would drop the directive.
        ("%99999999999999999999\u{e9}", &b"?\xa9"[..]),
    ] {
        ts.ucmd()
            .arg(format!("--printf={fmt}"))
            .arg(".")
            .succeeds()
            .stdout_only_bytes(expected);
    }
    ts.ucmd()
        .args(&["-c", "%\u{bf}", "."])
        .succeeds()
        .stdout_only_bytes(b"?\xbf\n");
}

#[test]
fn test_precision_splits_multibyte_char_in_value() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("é");
    ts.ucmd()
        .args(&["-c", "%.1n", "é"])
        .succeeds()
        .stdout_only_bytes([0xc3, b'\n']);
}

// macOS and WASI reject file names that are not valid UTF-8.
#[rstest]
#[case::name(&["-c", "%n"], b"tool\xff\n")]
#[case::name_padded(&["-c", "%7n|%-7n|%.5n"], b"  tool\xff|tool\xff  |tool\xff\n")]
#[case::quoted(&["-c", "%N"], b"'tool'$'\\377'\n")]
#[case::quoted_name(&["-c", "%Qn"], b"'tool'$'\\377'\n")]
#[case::quoted_cut(&["-c", "%.2N|%6.4N|%.4Qn"], b"to|  tool|tool\n")]
#[case::file_system_name(&["-f", "-c", "%n"], b"tool\xff\n")]
#[case::file_system_quoted_name(&["-f", "-c", "%Qn|%.4Qn"], b"'tool'$'\\377'|tool\n")]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_non_utf8_file_name(
    #[case] args: &[&str],
    #[case] expected: &[u8],
    #[values("C", "C.UTF-8")] locale: &str,
) {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let name = OsStr::from_bytes(b"tool\xff");
    at.touch(name);
    ucmd.env("LC_ALL", locale)
        .args(args)
        .arg(name)
        .succeeds()
        .stdout_only_bytes(expected);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_non_utf8_symlink_target() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let ts = TestScenario::new(util_name!());
    let link = OsStr::from_bytes(b"l\xfe");
    std::os::unix::fs::symlink(OsStr::from_bytes(b"t\xff"), ts.fixtures.plus(link)).unwrap();
    for (style, expected) in [
        ("shell-escape", &b"'l'$'\\376' -> 't'$'\\377'\n"[..]),
        ("literal", &b"l\xfe -> t\xff\n"[..]),
    ] {
        ts.ucmd()
            .env("QUOTING_STYLE", style)
            .args(&["-c", "%N"])
            .arg(link)
            .succeeds()
            .stdout_only_bytes(expected);
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_stat_selinux() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("f");
    ts.ucmd()
        .arg("--printf='%C'")
        .arg("f")
        .succeeds()
        .no_stderr()
        .stdout_contains("unconfined_u");
    ts.ucmd()
        .arg("--printf='%C'")
        .arg("/bin/")
        .succeeds()
        .no_stderr()
        .stdout_contains("system_u");
    // Count that we have 4 fields
    let result = ts.ucmd().arg("--printf='%C'").arg("/bin/").succeeds();
    let s: Vec<_> = result.stdout_str().split(':').collect();
    assert_eq!(s.len(), 4);
}

#[test]
#[cfg(not(feature = "selinux"))]
fn test_context_without_selinux() {
    // A context that cannot be read is printed as "?" and reported, and the
    // rest of the format is still used.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    let result = ucmd
        .args(&["-c", "%n %3C|%-3C| %s", "f"])
        .fails_with_code(1);
    result.stdout_is("f   ?|?  | 0\n");
    let stderr = result.stderr_str();
    assert_eq!(stderr.lines().count(), 2, "{stderr}");
    for line in stderr.lines() {
        assert!(
            line.starts_with("stat: failed to get security context of 'f': "),
            "{line}"
        );
    }
}

#[cfg(unix)]
#[test]
fn test_mount_point_basic() {
    let ts = TestScenario::new(util_name!());
    let result = ts.ucmd().args(&["-c", "%m", "/"]).succeeds();
    let output = result.stdout_str().trim();
    assert!(!output.is_empty(), "Mount point should not be empty");
    assert_eq!(output, "/");
}

#[cfg(unix)]
#[test]
fn test_mount_point_width_and_alignment() {
    let ts = TestScenario::new(util_name!());

    // Right-aligned, width 15
    let result = ts.ucmd().args(&["-c", "%15m", "/"]).succeeds();
    let output = result.stdout_str();
    assert!(
        output.trim().len() <= 15 && output.len() >= 15,
        "Output should be padded to width 15"
    );

    // Left-aligned, width 15
    let result = ts.ucmd().args(&["-c", "%-15m", "/"]).succeeds();
    let output = result.stdout_str();

    assert!(
        output.trim().len() <= 15 && output.len() >= 15,
        "Output should be padded to width 15 (left-aligned)"
    );
}

#[cfg(unix)]
#[test]
fn test_mount_point_combined_with_other_specifiers() {
    let ts = TestScenario::new(util_name!());
    let result = ts.ucmd().args(&["-c", "%m %n %s", "/bin/sh"]).succeeds();
    let output = result.stdout_str();
    let parts: Vec<&str> = output.split_whitespace().collect();
    assert!(
        parts.len() >= 3,
        "Should print mount point, file name, and size"
    );
}

#[cfg(unix)]
#[test]
fn test_percent_escaping() {
    let ts = TestScenario::new(util_name!());
    let result = ts
        .ucmd()
        .args(&["--printf", "%%%m%%m%m%%%", "/bin/sh"])
        .succeeds();
    assert_eq!(result.stdout_str(), "%/%m/%%");
}

#[cfg(unix)]
#[test]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_correct_metadata() {
    use uucore::fs::{major, minor};

    let ts = TestScenario::new(util_name!());
    let parse = |(i, str): (usize, &str)| {
        // Some outputs (%[fDRtT]) are in hex; they're redundant, but we might
        // as well also test case conversion.
        let radix = if matches!(i, 2 | 10 | 14..) { 16 } else { 10 };
        i128::from_str_radix(str, radix)
    };
    for device in ["/", "/dev/null"] {
        let metadata = metadata(device).unwrap();
        // We avoid time vals because of fs race conditions, especially with
        // access time and status time (this previously killed an otherwise
        // perfect 11-hour-long CI run...). The large number of as-casts is
        // due to inconsistencies on some platforms (read: BSDs), and we use
        // i128 as a lowest-common denominator.
        let test_str = "%u %g %f %b %s %h %i %d %Hd %Ld %D %r %Hr %Lr %R %t %T";
        let expected = [
            metadata.uid() as _,
            metadata.gid() as _,
            metadata.mode() as _,
            metadata.blocks() as _,
            metadata.size() as _,
            metadata.nlink() as _,
            metadata.ino() as _,
            metadata.dev() as _,
            major(metadata.dev() as _) as _,
            minor(metadata.dev() as _) as _,
            metadata.dev() as _,
            metadata.rdev() as _,
            major(metadata.rdev() as _) as _,
            minor(metadata.rdev() as _) as _,
            metadata.rdev() as _,
            major(metadata.rdev() as _) as _,
            minor(metadata.rdev() as _) as _,
        ];
        let result = ts.ucmd().args(&["--printf", test_str, device]).succeeds();
        let output = result
            .stdout_str()
            .split(' ')
            .enumerate()
            .map(parse)
            .collect::<Result<Vec<i128>, _>>()
            .unwrap();
        assert_eq!(output, &expected);
    }
}

#[test]
fn test_no_such_directory_message() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .arg("a")
        .fails_with_code(1)
        .stderr_is("stat: cannot statx 'a': No such file or directory\n");
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_failing_directive() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-c", "%d%.3", "/dev/null"])
            .fails_with_code(1);

        // The first directive is fine; the caret takes the second one alone.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
stat: '%.3': invalid directive
   ╭─[ stat:1:11 ]
   │
 1 │ stat -c %d%.3 /dev/null
   │           ───
   │
   │ Help: a directive is %[FLAGS][WIDTH][.PRECISION]LETTER, as in %-10.2s; a literal % is written %%
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_inside_a_printf_format() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--printf=%12", "/dev/null"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("stat:1:15"), "{stderr}");
        assert!(stderr.contains("'%12': invalid directive"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-c", "%d%.3", "/dev/null"])
            .fails_with_code(1)
            .stderr_is("stat: '%.3': invalid directive\n");
    }
}

#[test]
#[cfg(unix)]
fn test_error_message_preserves_non_utf8_filename() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    for (bytes, quoted) in [
        (b"missing-\xff".as_slice(), "'missing-'$'\\377'"),
        (b"missing-\xc3\xa9".as_slice(), "'missing-'$'\\303\\251'"),
    ] {
        let name = OsStr::from_bytes(bytes);
        for args in [vec![], vec!["-L"], vec!["-f"]] {
            new_ucmd!()
                .env("LC_ALL", "C")
                .args(&args)
                .arg(name)
                .fails_with_code(1)
                .stderr_contains(quoted);
        }
    }
}

// --format prints a trailing newline, --printf prints nothing. -c is the
// short form of --format and follows the same rule: the last one wins.
#[rstest]
#[case::printf_then_format(&["--printf=X", "--format=Y"], "Y\n")]
#[case::format_then_printf(&["--format=Y", "--printf=X"], "X")]
#[case::short_format_then_printf(&["-c", "Y", "--printf=X"], "X")]
#[case::printf_then_short_format(&["--printf=X", "-c", "Y"], "Y\n")]
fn test_last_of_format_printf_wins(#[case] args: &[&str], #[case] expected: &str) {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("a.txt", "");

    scene
        .ucmd()
        .args(args)
        .arg("a.txt")
        .succeeds()
        .stdout_is(expected);
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoPermissionBits)]
#[rstest]
#[case::alternate("%#a", "0644\n0\n")]
#[case::precision_with_zero("%#.4a", "0644\n0000\n")]
#[case::precision_above("%#.5a", "00644\n00000\n")]
#[case::precision_below("%#.2a", "0644\n00\n")]
#[case::width("%#8.4a", "    0644\n    0000\n")]
fn test_alternate_octal_adds_a_single_zero(#[case] format: &str, #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.set_mode("f", 0o644);
    at.touch("z");
    at.set_mode("z", 0o000);
    ucmd.args(&["-c", format, "f", "z"])
        .succeeds()
        .stdout_is(expected);
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_default_format_device_type_label() {
    new_ucmd!()
        .arg("/dev/null")
        .succeeds()
        .stdout_contains(" Device type: ");
}

#[cfg(feature = "json")]
#[test]
fn test_json_matches_text_fields() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("payload", "eleven char");
    at.set_mode("payload", 0o2640);
    at.relative_symlink_file("payload", "pointer");
    let format = "%s|%b|%o|%F|%Hd,%Ld|%i|%h|%a|%A|%u|%U|%g|%G|%x|%X|%y|%Y|%z|%Z|%w|%W";
    let text = new_ucmd!()
        .current_dir(at.as_string())
        .args(&["-c", format, "payload"])
        .succeeds()
        .stdout_move_str();
    let fields: Vec<&str> = text.trim_end().split('|').collect();
    let number = |field: &str| field.parse::<u64>().unwrap();
    let time = |text: &str, epoch: &str| match text {
        "-" => (serde_json::Value::Null, serde_json::Value::Null),
        _ => (text.into(), number(epoch).into()),
    };
    let (access, access_epoch) = time(fields[13], fields[14]);
    let (modify, modify_epoch) = time(fields[15], fields[16]);
    let (change, change_epoch) = time(fields[17], fields[18]);
    let (birth, birth_epoch) = time(fields[19], fields[20]);

    let result = ucmd
        .args(&["--output-format=json", "payload", "pointer"])
        .succeeds();
    let records: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    assert_eq!(
        records[0],
        serde_json::json!({
            "file": "payload",
            "size": number(fields[0]),
            "blocks": number(fields[1]),
            "io_blocks": number(fields[2]),
            "type": fields[3],
            "device": fields[4],
            "inode": number(fields[5]),
            "links": number(fields[6]),
            "access": "2640",
            "flags": "-rw-r-S---",
            "uid": number(fields[9]),
            "user": fields[10],
            "gid": number(fields[11]),
            "group": fields[12],
            "access_time": access,
            "access_time_epoch": access_epoch,
            "modify_time": modify,
            "modify_time_epoch": modify_epoch,
            "change_time": change,
            "change_time_epoch": change_epoch,
            "birth_time": birth,
            "birth_time_epoch": birth_epoch,
        })
    );
    assert_eq!(records[1]["link_to"], "payload");
}
