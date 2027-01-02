// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) Sdivide ading tfre xfeab xffe nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb

use jiff::{Timestamp, ToSpan};
use regex::Regex;
use rstest::rstest;
#[cfg(unix)]
use std::fmt::Write as _;
use std::fs::metadata;
#[cfg(unix)]
use uutests::at_and_ts;
use uutests::util::{TestScenario, UCommand};
use uutests::{at_and_ucmd, new_ucmd, util_name};

const DATE_TIME_FORMAT_DEFAULT: &str = "%Y-%m-%d %H:%M";

fn file_last_modified_time_format(ucmd: &UCommand, path: &str, format: &str) -> String {
    let tmp_dir_path = ucmd.get_full_fixture_path(path);
    metadata(tmp_dir_path)
        .and_then(|meta| meta.modified())
        .map(|mtime| {
            let dt: Timestamp = mtime.try_into().unwrap();
            dt.strftime(format).to_string()
        })
        .unwrap_or_default()
}

fn file_last_modified_time(ucmd: &UCommand, path: &str) -> String {
    file_last_modified_time_format(ucmd, path, DATE_TIME_FORMAT_DEFAULT)
}

fn all_minutes(from: Timestamp, to: Timestamp) -> Vec<String> {
    let to = to + 1.minute();
    let mut vec = vec![];
    let mut current = from;
    while current < to {
        vec.push(current.strftime(DATE_TIME_FORMAT_DEFAULT).to_string());
        current += 1.minute();
    }
    vec
}

fn valid_last_modified_template_vars(from: Timestamp) -> Vec<Vec<(String, String)>> {
    all_minutes(from, Timestamp::now())
        .into_iter()
        .map(|time| vec![("{last_modified_time}".to_string(), time)])
        .collect()
}

#[cfg(unix)]
fn assert_file_and_fifo_outputs_match(args: &[&str], input: &[u8]) {
    use std::time::Duration;

    let (at, ts) = at_and_ts!();
    at.write_bytes("input.txt", input);

    let expected = ts
        .ucmd()
        .args(args)
        .arg("input.txt")
        .succeeds()
        .stdout_move_bytes();

    at.mkfifo("input.fifo");
    let writer_path = at.plus("input.fifo");
    let writer_input = input.to_vec();
    let writer = std::thread::spawn(move || {
        std::fs::write(writer_path, writer_input).unwrap();
    });

    let actual = ts
        .ucmd()
        .timeout(Duration::from_secs(5))
        .args(args)
        .arg("input.fifo")
        .succeeds()
        .stdout_move_bytes();

    writer.join().unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn test_invalid_flag() {
    new_ucmd!()
        .arg("--invalid-argument")
        .fails_with_code(1)
        .no_stdout();
}

#[test]
fn test_expand_tabs_multibyte_char_is_rejected() {
    for arg in ["-e€", "-e€3"] {
        new_ucmd!()
            .args(&[arg, "test_one_page.log"])
            .fails_with_code(1)
            .stderr_contains("pr: '-e' extra characters or invalid number in the argument");
    }
}

#[test]
fn test_number_lines_multibyte_separator_is_rejected() {
    for arg in ["-n€", "-n€5"] {
        new_ucmd!()
            .args(&[arg, "test_one_page.log"])
            .fails_with_code(1)
            .stderr_contains("pr: '-n' extra characters or invalid number in the argument");
    }
}

#[test]
fn test_number_lines_empty_value_is_rejected() {
    new_ucmd!()
        .args(&["--number-lines=", "test_one_page.log"])
        .fails_with_code(1)
        .stderr_contains("pr: '-n' extra characters or invalid number in the argument");
}

#[test]
fn test_number_lines_without_value_numbers_lines() {
    // A bare -n/--number-lines numbers lines with the default 5-wide, tab format.
    for arg in ["-n", "--number-lines"] {
        new_ucmd!()
            .args(&["-t", arg])
            .pipe_in("a\nb\n")
            .succeeds()
            .stdout_is("    1\ta\n    2\tb\n");
    }
}

#[test]
fn test_without_any_options() {
    let test_file_path = "test_one_page.log";
    let expected_test_file_path = "test_one_page.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&[test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_numbering_option_with_number_width() {
    let test_file_path = "test_num_page.log";
    let expected_test_file_path = "test_num_page_2.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["-n", "2", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_long_header_option() {
    let whitespace = " ".repeat(21);
    let blank_lines = "\n".repeat(61);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let pattern =
        format!("\n\n{datetime_pattern}{whitespace}new file{whitespace}Page 1\n\n\na{blank_lines}");
    let regex = Regex::new(&pattern).unwrap();
    new_ucmd!()
        .args(&["-h", "new file"])
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);
    new_ucmd!()
        .args(&["--header=new file"])
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_with_double_space_option() {
    let test_file_path = "test_one_page.log";
    let expected_test_file_path = "test_one_page_double_line.log.expected";
    for arg in ["-d", "--double-space"] {
        let mut scenario = new_ucmd!();
        let value = file_last_modified_time(&scenario, test_file_path);
        scenario
            .args(&[arg, test_file_path])
            .succeeds()
            .stdout_is_templated_fixture(
                expected_test_file_path,
                &[("{last_modified_time}", &value)],
            );
    }
}

#[test]
fn test_double_space_keeps_one_line_on_a_short_page() {
    // A page with room for a single line still prints it, followed by the
    // blank line of -d.
    for length in ["1", "3"] {
        new_ucmd!()
            .args(&["-d", "-l", length])
            .pipe_in("a\nb\n")
            .succeeds()
            .stdout_only("a\n\nb\n\n");
    }
    // Header and trailer leave one line with -l 11 and three with -l 13;
    // either way each page takes one input line.
    for length in ["11", "13"] {
        new_ucmd!()
            .args(&["-d", "-l", length])
            .pipe_in("a\nb\n")
            .succeeds()
            .stdout_contains("Page 1\n\n\na\n")
            .stdout_contains("Page 2\n\n\nb\n");
    }
}

#[test]
fn test_with_first_line_number_option() {
    let test_file_path = "test_one_page.log";
    let expected_test_file_path = "test_one_page_first_line.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["-N", "5", "-n", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_first_line_number_long_option() {
    let test_file_path = "test_one_page.log";
    let expected_test_file_path = "test_one_page_first_line.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["--first-line-number=5", "-n", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_number_option_with_custom_separator_char() {
    let test_file_path = "test_num_page.log";
    let expected_test_file_path = "test_num_page_char.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["-nc", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_number_option_with_custom_separator_char_and_width() {
    let test_file_path = "test_num_page.log";
    let expected_test_file_path = "test_num_page_char_one.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["-nc1", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_valid_page_ranges() {
    let test_file_path = "test_num_page.log";
    let mut scenario = new_ucmd!();
    scenario
        .args(&["--pages=20:5", test_file_path])
        .fails()
        .stderr_only("pr: invalid page range '20:5'\n");
    new_ucmd!()
        .args(&["--pages=1:5", test_file_path])
        .succeeds();
    new_ucmd!().args(&["--pages=1", test_file_path]).succeeds();
    new_ucmd!()
        .args(&["--pages=-1:5", test_file_path])
        .fails()
        .stderr_only("pr: invalid --pages argument '-1:5'\n");
    new_ucmd!()
        .args(&["--pages=1:-5", test_file_path])
        .fails()
        .stderr_only("pr: invalid --pages argument '1:-5'\n");
    new_ucmd!()
        .args(&["--pages=5:1", test_file_path])
        .fails()
        .stderr_only("pr: invalid page range '5:1'\n");
}

#[test]
fn test_start_page_exceeds_page_count() {
    new_ucmd!()
        .args(&["--pages=2", "hosts.log"])
        .succeeds()
        .stderr_only("pr: starting page number 2 exceeds page count 1\n");
}

#[test]
fn test_with_page_range() {
    let test_file_path = "test.log";
    let expected_test_file_path = "test_page_range_1.log.expected";
    let expected_test_file_path1 = "test_page_range_2.log.expected";
    for arg in [
        "--pages=15",
        "+15",
        "--pages=+15",
        "--pages= 15",
        "--pages=\x0B15",
        "++15",
    ] {
        let mut scenario = new_ucmd!();
        let value = file_last_modified_time(&scenario, test_file_path);
        scenario
            .args(&[arg, test_file_path])
            .succeeds()
            .stdout_is_templated_fixture(
                expected_test_file_path,
                &[("{last_modified_time}", &value)],
            );
    }
    for arg in ["--pages=15:17", "+15:17", "--pages=+15:+17", "+15: 17"] {
        let mut scenario = new_ucmd!();
        let value = file_last_modified_time(&scenario, test_file_path);
        scenario
            .args(&[arg, test_file_path])
            .succeeds()
            .stdout_is_templated_fixture(
                expected_test_file_path1,
                &[("{last_modified_time}", &value)],
            );
    }
}

#[test]
fn test_with_no_header_trailer_option() {
    let test_file_path = "test_one_page.log";
    let expected_test_file_path = "test_one_page_no_ht.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["-t", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_page_length_option() {
    let test_file_path = "test.log";
    for (arg, expected) in [
        ("100", "test_page_length.log.expected"),
        ("5", "test_page_length1.log.expected"),
    ] {
        let mut scenario = new_ucmd!();
        let value = file_last_modified_time(&scenario, test_file_path);
        scenario
            .args(&["--pages=2:3", "-l", arg, "-n", test_file_path])
            .succeeds()
            .stdout_is_templated_fixture(expected, &[("{last_modified_time}", &value)]);
    }
}

#[test]
fn test_with_suppress_error_option() {
    let test_file_path = "test_num_page.log";
    let mut scenario = new_ucmd!();
    scenario
        .args(&["--pages=20:5", "-r", test_file_path])
        .fails()
        .no_output();
}

#[test]
fn test_with_stdin() {
    let expected_file_path = "stdin.log.expected";
    let mut scenario = new_ucmd!();
    let start = Timestamp::now();
    scenario
        .pipe_in_fixture("stdin.log")
        .args(&["--pages=1:2", "-n", "-"])
        .succeeds()
        .stdout_is_templated_fixture_any(
            expected_file_path,
            &valid_last_modified_template_vars(start),
        );
}

#[test]
fn test_with_columns() {
    let test_file_path = "column.log";
    let expected_test_file_path = "column.log.expected";
    for arg in ["-3", "--columns=3"] {
        let mut scenario = new_ucmd!();
        let value = file_last_modified_time(&scenario, test_file_path);
        scenario
            .args(&["--pages=3:5", arg, "-n", test_file_path])
            .succeeds()
            .stdout_is_templated_fixture(
                expected_test_file_path,
                &[("{last_modified_time}", &value)],
            );
    }
}

#[rstest]
#[case::short(&["-2", "-W9"])]
#[case::long(&["--columns=2", "--page-width=9"])]
#[case::page_width_first(&["-2", "-W9", "-w15"])]
#[case::page_width_last(&["-2", "-w15", "-W9"])]
fn test_page_width_with_columns(#[case] args: &[&str]) {
    new_ucmd!()
        .args(&["-t", "-S,"])
        .args(args)
        .pipe_in("abcdefgh\nx\nABCDEFGH\nY\n")
        .succeeds()
        .stdout_only("abcd,ABCD\nx   ,Y\n");
}

#[test]
fn test_with_columns_and_across_option() {
    let test_file_path = "column.log";
    let expected_test_file_path = "column_across.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&["--pages=3:5", "--columns=3", "-a", "-n", test_file_path])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_with_columns_across_option_and_column_separator() {
    let test_file_path = "column.log";
    for (arg, expected) in [
        ("-s|", "column_across_sep.log.expected"),
        ("-Sdivide", "column_across_sep1.log.expected"),
    ] {
        let mut scenario = new_ucmd!();
        let value = file_last_modified_time(&scenario, test_file_path);
        scenario
            .args(&[
                "--pages=3:5",
                "--columns=3",
                arg,
                "-a",
                "-n",
                test_file_path,
            ])
            .succeeds()
            .stdout_is_templated_fixture(expected, &[("{last_modified_time}", &value)]);
    }
}

#[test]
fn test_with_mpr() {
    let test_file_path = "column.log";
    let test_file_path1 = "hosts.log";
    let expected_test_file_path = "mpr.log.expected";
    let expected_test_file_path1 = "mpr1.log.expected";
    let expected_test_file_path2 = "mpr2.log.expected";
    let start = Timestamp::now();
    new_ucmd!()
        .args(&["--pages=1:2", "-m", "-n", test_file_path, test_file_path1])
        .succeeds()
        .stdout_is_templated_fixture_any(
            expected_test_file_path,
            &valid_last_modified_template_vars(start),
        );

    let start = Timestamp::now();
    new_ucmd!()
        .args(&["--pages=2:4", "-m", "-n", test_file_path, test_file_path1])
        .succeeds()
        .stdout_is_templated_fixture_any(
            expected_test_file_path1,
            &valid_last_modified_template_vars(start),
        );

    let start = Timestamp::now();
    new_ucmd!()
        .args(&[
            "--pages=1:2",
            "-l",
            "100",
            "-n",
            "-m",
            test_file_path,
            test_file_path1,
            test_file_path,
        ])
        .succeeds()
        .stdout_is_templated_fixture_any(
            expected_test_file_path2,
            &valid_last_modified_template_vars(start),
        );
}

#[rstest]
#[case::long(&["--columns=2", "-m"])]
#[case::short_before_merge(&["-2", "-m"])]
#[case::short_after_merge(&["-m", "-2"])]
#[case::single_column(&["-1", "-m"])]
#[case::short_with_across(&["-a", "-2", "-m"])]
fn test_merge_rejects_columns(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .arg("column.log")
        .fails_with_code(1)
        .stderr_only("pr: cannot specify number of columns when printing in parallel\n");
}

#[test]
fn test_merge_rejects_across() {
    let test_file_path = "column.log";
    new_ucmd!()
        .args(&["-a", "-m", "-n", test_file_path])
        .fails()
        .stderr_only("pr: cannot specify both printing across and printing in parallel\n");
}

#[test]
fn test_with_offset_space_option() {
    let test_file_path = "column.log";
    let expected_test_file_path = "column_spaces_across.log.expected";
    let mut scenario = new_ucmd!();
    let value = file_last_modified_time(&scenario, test_file_path);
    scenario
        .args(&[
            "-o",
            "5",
            "--pages=3:5",
            "--columns=3",
            "-a",
            "-n",
            test_file_path,
        ])
        .succeeds()
        .stdout_is_templated_fixture(expected_test_file_path, &[("{last_modified_time}", &value)]);
}

#[test]
fn test_offset_indents_header() {
    // The margin goes on the first blank line and the header line too.
    let header = format!("   \n\n   STAMP{0}TITLE{0}Page 1\n\n\n", " ".repeat(28));
    new_ucmd!()
        .args(&["-h", "TITLE", "-D", "STAMP", "-l", "12", "-o", "3"])
        .pipe_in("line\n")
        .succeeds()
        .stdout_only(format!("{header}   line\n\n\n\n\n\n\n"));
    new_ucmd!()
        .args(&["-F", "-h", "TITLE", "-D", "STAMP", "-l", "12", "-o", "3"])
        .pipe_in("line\n")
        .succeeds()
        .stdout_only(format!("{header}   line\n\x0c"));
}

#[test]
fn test_offset_too_large() {
    let arg = "2147483648";
    new_ucmd!()
        .args(&["-o", arg])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: '-o MARGIN' invalid line offset: '{arg}': Value too large for defined data type\n"
        ));
}

#[test]
fn test_start_line_number_too_large() {
    let arg = "18446744073709551615";
    new_ucmd!()
        .args(&["-n", "-N", arg])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: '-N NUMBER' invalid starting line number: '{arg}': Value too large for defined data type\n"
        ));
}

#[test]
fn test_page_length_too_large() {
    let arg = "9999999999999999999";
    new_ucmd!()
        .args(&["-l", arg, "-3"])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: '-l PAGE_LENGTH' invalid number of lines: '{arg}': Value too large for defined data type\n"
        ));
}

#[test]
fn test_number_width_too_large() {
    let arg = "18446744073709551615";
    new_ucmd!()
        .args(&["-n", arg])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: '-n' extra characters or invalid number in the argument: '{arg}': Value too large for defined data type\nTry 'pr --help' for more information.\n"
        ));
}

#[test]
fn test_page_width_too_large() {
    let arg = "18446744073709551615";
    new_ucmd!()
        .args(&["-W", arg])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: '-W PAGE_WIDTH' invalid number of characters: '{arg}': Value too large for defined data type\n"
        ));
}

#[test]
fn test_column_width_too_large() {
    let arg = "18446744073709551615";
    new_ucmd!()
        .args(&["-w", arg, "-2"])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: '-w PAGE_WIDTH' invalid number of characters: '{arg}': Value too large for defined data type\n"
        ));
}

#[test]
fn test_column_count_too_large() {
    let arg = "9999999999999999999";
    new_ucmd!()
        .args(&["--columns", arg])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: invalid number of columns: '{arg}': Value too large for defined data type\n"
        ));

    // The legacy -COLUMN operand form behaves the same.
    new_ucmd!()
        .args(&[format!("-{arg}")])
        .fails_with_code(1)
        .stderr_is(format!(
            "pr: invalid number of columns: '{arg}': Value too large for defined data type\n"
        ));
}

#[test]
fn test_large_number_width_does_not_panic() {
    // Widths above u16::MAX used to panic with "Formatting argument out
    // of range"; GNU pads the number out to the full width instead.
    // With -t (no page headers/footers) GNU emits no page padding, so the
    // output is exactly the numbered line.
    new_ucmd!()
        .args(&["-t", "-n", "70000"])
        .pipe_in("x\n")
        .succeeds()
        .stdout_is(format!("{}1\tx\n", " ".repeat(69999)));
}

#[test]
fn test_large_page_width_does_not_panic() {
    // A page width above u16::MAX used to panic in the header layout.
    new_ucmd!()
        .args(&["-W", "200000"])
        .pipe_in("x\n")
        .succeeds();
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(AddressSpaceLimitUnsuitable)]
#[test]
fn test_offset_large_value_does_not_abort_under_memory_limit() {
    use rlimit::Resource;
    use std::process::Stdio;

    const AS_LIMIT: u64 = 200 * 1024 * 1024;

    new_ucmd!()
        .limit(Resource::AS, AS_LIMIT, AS_LIMIT)
        .set_stdout(Stdio::null())
        .args(&["-t", "-o", "999999999"])
        .pipe_in("hi\n")
        .succeeds();

    // With the page header, which is also indented
    new_ucmd!()
        .limit(Resource::AS, AS_LIMIT, AS_LIMIT)
        .set_stdout(Stdio::null())
        .args(&["-o", "999999999"])
        .pipe_in("hi\n")
        .succeeds();
}

#[test]
fn test_offset_invalid() {
    new_ucmd!()
        .args(&["--indent=-5"])
        .fails_with_code(1)
        .stderr_is(
            "pr: '-o MARGIN' invalid line offset: '-5': Value too large for defined data type\n",
        );

    new_ucmd!()
        .args(&["-o", "abc"])
        .fails_with_code(1)
        .stderr_is("pr: '-o MARGIN' invalid line offset: 'abc'\n");

    // A negative zero is a margin of zero, as in GNU.
    new_ucmd!()
        .args(&["-t", "-o", "-0"])
        .pipe_in("a\n")
        .succeeds()
        .stdout_only("a\n");
}

#[test]
fn test_with_date_format() {
    let whitespace = " ".repeat(50);
    let blank_lines = "\n".repeat(61);
    let datetime_pattern = r"\d{4}__\d{10}";
    let pattern = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\na{blank_lines}");
    let regex = Regex::new(&pattern).unwrap();
    new_ucmd!()
        .args(&["-D", "%Y__%s"])
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);

    // "Format" doesn't need to contain any replaceable token.
    let whitespace = " ".repeat(60);
    let blank_lines = "\n".repeat(61);
    new_ucmd!()
        .args(&["-D", "Hello!"])
        .pipe_in("a")
        .succeeds()
        .stdout_only(format!("\n\nHello!{whitespace}Page 1\n\n\na{blank_lines}"));

    // Long option also works
    new_ucmd!()
        .args(&["--date-format=Hello!"])
        .pipe_in("a")
        .succeeds()
        .stdout_only(format!("\n\nHello!{whitespace}Page 1\n\n\na{blank_lines}"));

    // Option takes precedence over environment variables
    new_ucmd!()
        .env("POSIXLY_CORRECT", "1")
        .env("LC_TIME", "POSIX")
        .args(&["--date-format=Hello!"])
        .pipe_in("a")
        .succeeds()
        .stdout_only(format!("\n\nHello!{whitespace}Page 1\n\n\na{blank_lines}"));
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_with_date_format_env() {
    // POSIXLY_CORRECT + LC_ALL/TIME=POSIX uses "%b %e %H:%M %Y" date format
    let whitespace = " ".repeat(49);
    let blank_lines = "\n".repeat(61);
    let datetime_pattern = r"[A-Z][a-z][a-z] [ \d]\d \d\d:\d\d \d{4}";
    let pattern = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\na{blank_lines}");
    let regex = Regex::new(&pattern).unwrap();
    new_ucmd!()
        .env("POSIXLY_CORRECT", "1")
        .env("LC_ALL", "POSIX")
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);
    new_ucmd!()
        .env("POSIXLY_CORRECT", "1")
        .env("LC_TIME", "POSIX")
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);

    // But not if POSIXLY_CORRECT/LC_ALL is something else.
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let pattern = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\na{blank_lines}");
    let regex = Regex::new(&pattern).unwrap();
    new_ucmd!()
        .env("LC_TIME", "POSIX")
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);
    new_ucmd!()
        .env("POSIXLY_CORRECT", "1")
        .env("LC_TIME", "C")
        .pipe_in("a")
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_with_join_lines_option() {
    let test_file_1 = "hosts.log";
    let test_file_2 = "test.log";
    let expected_file_path = "joined.log.expected";
    let start = Timestamp::now();

    for join_lines_arg in ["-J", "--join-lines"] {
        new_ucmd!()
            .args(&["+1:2", join_lines_arg, "-m", test_file_1, test_file_2])
            .succeeds()
            .stdout_is_templated_fixture_any(
                expected_file_path,
                &valid_last_modified_template_vars(start),
            );
    }
}

#[test]
fn test_join_lines_keeps_column_separator() {
    // -J only stops truncation and alignment; columns are still separated
    new_ucmd!()
        .args(&["-2", "-t", "-J", "-S,"])
        .pipe_in("1\n2\n3\n4\n")
        .succeeds()
        .stdout_is("1,3\n2,4\n");
    new_ucmd!()
        .args(&["-2", "-t", "-J"])
        .pipe_in("1\n2\n3\n4\n")
        .succeeds()
        .stdout_is("1\t3\n2\t4\n");
}

#[test]
fn test_merge_with_column_separator() {
    // like GNU pr, -s joins the merged lines with the separator, unpadded
    // unless -w is given
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("one", "first line\n2\n");
    scene.fixtures.write("two", "x\ny\n");
    scene
        .ucmd()
        .args(&["-m", "-t", "-s,", "one", "two", "one"])
        .succeeds()
        .stdout_is("first line,x,first line\n2,y,2\n");
    scene
        .ucmd()
        .args(&["-m", "-t", "-s,", "-w", "10", "one", "two"])
        .succeeds()
        .stdout_is("firs,x\n2   ,y\n");
    // -S sets the separator but keeps the padding
    scene
        .ucmd()
        .args(&["-m", "-t", "-S,", "-w", "10", "one", "two"])
        .succeeds()
        .stdout_is("firs,x\n2   ,y\n");
    // without -s, -w still sets the merged line width
    scene
        .ucmd()
        .args(&["-m", "-t", "-w", "10", "one", "two"])
        .succeeds()
        .stdout_is("firs\tx\n2   \ty\n");
}

#[test]
fn test_merge_with_column_separator_and_page_width() {
    // -W truncates and pads merged lines like -w, and wins over -w
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("one", "first line\n2\n");
    scene.fixtures.write("two", "x\ny\n");
    for widths in [&["-W", "10"][..], &["-W", "10", "-w", "20"]] {
        scene
            .ucmd()
            .args(&["-m", "-t", "-s,"])
            .args(widths)
            .args(&["one", "two"])
            .succeeds()
            .stdout_is("firs,x\n2   ,y\n");
    }
}

#[test]
fn test_merge_stops_after_last_line_without_header() {
    // without a page trailer there is nothing to pad to: like GNU pr, stop
    // after the last merged line (-F still prints the 5 header lines and a form feed)
    // -J keeps the columns from being padded, so the lines are short
    let body = "a\tc\nb\td\n";
    let header = format!("\n\nX{}Page 1\n\n\n", " ".repeat(65));
    for (args, expected) in [
        (vec!["-J", "-t"], body.to_string()),
        (vec!["-J", "-T"], body.to_string()),
        (vec!["-J", "-F", "-D", "X"], format!("{header}{body}\x0c")),
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("one", "a\nb\n");
        at.write("two", "c\nd\n");
        ucmd.arg("-m")
            .args(&args)
            .args(&["one", "two"])
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_value_for_number_lines() {
    // *5 is of the form [SEP[NUMBER]] so is accepted and succeeds
    new_ucmd!().args(&["-n", "*5", "test.log"]).succeeds();

    // a is of the form [SEP[NUMBER]] so is accepted and succeeds
    new_ucmd!().args(&["-n", "a", "test.log"]).succeeds();

    // foo5.txt is of not the form [SEP[NUMBER]] so is not used as value.
    // Therefore, pr tries to access the file, which does not exist.
    new_ucmd!().args(&["-n", "foo5.txt", "test.log"]).fails();
}

#[test]
fn test_header_formatting_with_custom_date_format() {
    // This test verifies that the header is properly formatted with:
    // - Date/time on the left
    // - Filename centered
    // - "Page X" on the right
    // This matches GNU pr behavior for the time-style test

    let test_file_path = "test_one_page.log";

    // Set a specific date format for consistent output
    let output = new_ucmd!()
        .args(&["-D", "+%Y-%m-%d %H:%M:%S %z (%Z)", test_file_path])
        .succeeds()
        .stdout_move_str();

    // Extract the header line (3rd line of output)
    let lines: Vec<&str> = output.lines().collect();
    assert!(
        lines.len() >= 5,
        "Output should have at least 5 lines for header"
    );

    let header_line = lines[2];

    // The header should be 72 characters wide (default page width)
    assert_eq!(header_line.chars().count(), 72);

    // Check that it contains the expected parts
    assert!(header_line.contains(test_file_path));
    assert!(header_line.contains("Page 1"));

    // Verify the filename is roughly centered
    let filename_pos = header_line.find(test_file_path).unwrap();
    let page_pos = header_line.find("Page 1").unwrap();

    // Filename should be somewhere in the middle third of the line
    assert!(filename_pos > 24 && filename_pos < 48);

    // Page should be right-aligned (near the end)
    assert!(page_pos >= 60);
}

#[test]
fn test_help() {
    new_ucmd!().arg("--help").succeeds();
}

#[test]
fn test_version() {
    new_ucmd!().arg("--version").succeeds();
}

#[test]
fn test_directory_read_error_includes_path() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("input_dir");

    ucmd.arg("input_dir")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("pr: input_dir: ");
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_pr_char_device_dev_null() {
    new_ucmd!().arg("/dev/null").succeeds();
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_streaming_char_device_from_infinite_source() {
    use std::process::Stdio;
    use std::time::Duration;

    let mut cmd = new_ucmd!();
    cmd.timeout(Duration::from_secs(5));

    let mut child = cmd
        .arg("/dev/zero")
        .set_stdout(Stdio::piped())
        .run_no_wait();

    // `pr` should start writing promptly and terminate quietly on a closed pipe.
    child.close_stdout();
    child.wait().unwrap().fails_silently();
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_streaming_stdin_from_infinite_source() {
    use std::fs::File;
    use std::process::Stdio;
    use std::time::Duration;

    let mut cmd = new_ucmd!();
    cmd.timeout(Duration::from_secs(5));

    let mut child = cmd
        .set_stdin(Stdio::from(File::open("/dev/zero").unwrap()))
        .set_stdout(Stdio::piped())
        .run_no_wait();

    // `pr` should stream stdin promptly and terminate quietly on a closed pipe.
    child.close_stdout();
    child.wait().unwrap().fails_silently();
}

#[cfg(unix)]
#[test]
fn test_streaming_stdin_stops_at_last_page_before_eof() {
    use std::io::{Write, pipe};
    use std::time::Duration;

    let (reader, mut writer) = pipe().unwrap();
    writer.write_all(b"first\n").unwrap();

    let result = new_ucmd!()
        .args(&["+1:1", "-t", "-l", "1"])
        .set_stdin(reader)
        .timeout(Duration::from_secs(5))
        .run_no_wait()
        .wait();

    // Keep stdin open until pr has stopped at the requested page.
    drop(writer);
    result.unwrap().success().stdout_only("first\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_streaming_fifo_with_invalid_utf8_succeeds() {
    use std::time::Duration;

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");

    let writer_path = at.plus("fifo");
    let writer = std::thread::spawn(move || {
        std::fs::write(writer_path, [0xFF_u8, b'\n']).unwrap();
    });

    ucmd.timeout(Duration::from_secs(5));
    ucmd.arg("fifo")
        .succeeds()
        .no_stderr()
        .stdout_contains_bytes([0xFF_u8]);

    writer.join().unwrap();
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_streaming_fifo_preserves_non_utf8_filename() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::time::Duration;

    let (at, mut ucmd) = at_and_ucmd!();
    let name = OsStr::from_bytes(b"input-\xff");
    at.mkfifo(name);
    let writer_path = at.plus(name);
    let writer = std::thread::spawn(move || {
        std::fs::write(writer_path, b"line\n").unwrap();
    });

    ucmd.timeout(Duration::from_secs(5));
    ucmd.arg(name)
        .succeeds()
        .no_stderr()
        .stdout_contains_bytes(b"input-\xff")
        .stdout_contains_bytes(b"line\n");

    writer.join().unwrap();
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_streaming_fifo_page_header_matches_file() {
    assert_file_and_fifo_outputs_match(&["-h", "H", "-D", "date", "-l", "12"], b"line\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_streaming_fifo_multi_page_matches_file() {
    let input = (1..=20).fold(String::new(), |mut input, line| {
        writeln!(input, "line{line}").unwrap();
        input
    });

    assert_file_and_fifo_outputs_match(&["-h", "H", "-l", "5"], input.as_bytes());
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_streaming_fifo_with_headers_suppressed_by_page_length() {
    assert_file_and_fifo_outputs_match(&["-h", "H", "-l", "10"], b"line1\nline2\nline3\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_streaming_fifo_double_space_on_short_pages() {
    assert_file_and_fifo_outputs_match(&["-h", "H", "-d", "-l", "11"], b"line1\nline2\nline3\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_streaming_fifo_double_space_with_long_unterminated_line() {
    let input = format!("first\n{}", "x".repeat(20_000));
    assert_file_and_fifo_outputs_match(&["-t", "-d"], input.as_bytes());
}

#[test]
fn test_b_flag_backwards_compat() {
    // -b is a no-op for backwards compatibility (column-down is now the default)
    new_ucmd!().args(&["-b", "-t"]).pipe_in("a\nb\n").succeeds();
}

#[test]
fn test_page_header_width() {
    let blank_lines = "\n".repeat(61);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    // The header fills the page width, with or without -J.
    for (args, padding) in [
        (&[][..], 50),
        (&["-W", "40"], 18),
        (&["-w", "40"], 18),
        (&["-J", "-W", "40"], 18),
        (&["-J", "-w", "40"], 18),
        (&["-J", "-W", "100"], 78),
    ] {
        let whitespace = " ".repeat(padding);
        let pattern = format!("^\n\n{datetime_pattern}{whitespace}Page 1\n\n\na{blank_lines}$");
        let regex = Regex::new(&pattern).unwrap();
        new_ucmd!()
            .args(args)
            .pipe_in("a")
            .succeeds()
            .stdout_matches(&regex);
    }
}

#[test]
fn test_separator_options_default_values() {
    // -s and -S without arguments should use default values (TAB and space)
    // TODO: verify output matches GNU pr behavior
    new_ucmd!()
        .args(&["-t", "-2", "-s"])
        .pipe_in("a\nb\n")
        .succeeds();
    new_ucmd!()
        .args(&["-t", "-2", "-S"])
        .pipe_in("a\nb\n")
        .succeeds();
}

#[rstest]
#[case::short_option(&["-t", "-l", "12", "+2:2"], 12)]
#[case::long_option(&["--omit-header", "-l12", "--pages=2:2"], 12)]
#[case::omit_pagination(&["-T", "-l12", "+2:2"], 12)]
#[case::default_length(&["-t", "+2:2"], 66)]
#[case::form_feed(&["-t", "-F", "+2:2"], 66)]
fn test_full_page_length_without_headers(#[case] args: &[&str], #[case] length: usize) {
    let expected = "second\n".repeat(length);
    let input = format!("{}{expected}third\n", "first\n".repeat(length));
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[rstest]
#[case::after_newline(&["-t"], "A\n\x0cB\n", "A\n\x0cB\n")]
#[case::down(&["-t", "-2", "-J", "-S:"], "A\nB\n\x0cC\nD\n", "A:B\n\x0cC:D\n")]
#[case::across(&["-t", "-2", "-a", "-J", "-S:"], "A\nB\nC\x0cD\nE\n", "A:B\nC\n\x0cD:E\n")]
#[case::empty_pages(&["-t", "-n:1"], "\x0c\x0c\nA\n\x0c", "\x0c\x0c1:A\n\x0c")]
#[case::selected_page(&["-t", "+2:2"], "A\x0cB\x0cC", "B\n\x0c")]
#[case::implicit_omit_header(&["-l10"], "A\x0c\nB", "A\n\x0cB\n")]
#[case::short_page_implies_t(&["-T", "-l2"], "A\n\x0cB\n", "A\n\x0cB\n")]
#[case::full_page(&["-t", "-l2", "+2:2"], "A\nB\n\x0c\nC\n", "C\n")]
#[case::full_columns_down(&["-t", "-l2", "-2", "-J", "-S:", "+2"], "1\n2\n3\n4\nA\nB\n\x0cC\n", "A:C\nB\n")]
#[case::full_columns_across(&["-t", "-l2", "-2", "-a", "-J", "-S:", "+2"], "1\n2\n3\n4\nA\n\x0cB\nC\n", "A:B\nC\n")]
#[case::only_input_breaks(&["-t", "-F", "-l2"], "A\nB\nC\n\x0cD", "A\nB\nC\n\x0cD\n")]
#[case::double_space(&["-t", "-d"], "A\x0cB\n\x0c", "A\n\x0cB\n\n\x0c")]
#[case::omit_pagination(&["-T"], "\x0cA\n\x0c\x0cB\n", "A\nB\n")]
#[case::omit_last(&["-t", "--omit-pagination"], "A\n\x0cB\n", "A\nB\n")]
#[case::keep_last(&["-T", "-t"], "A\n\x0cB\n", "A\n\x0cB\n")]
fn test_input_form_feeds_without_headers(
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

#[test]
fn test_merge_input_form_feeds_without_headers() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("left", "A\n\x0c\x0cB\n");
    at.write("right", "1\n\x0c2\n");
    ucmd.args(&["-m", "-t", "-J", "-S:", "left", "right"])
        .succeeds()
        .stdout_only("A:1\n\x0c:2\n\x0cB:\n");
}

#[test]
fn test_form_feed_newlines() {
    // Here we define the expected output.
    //
    // Each page should have the same number of blank lines before the
    // form-feed character.
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let page1 = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n\n\x0c");
    let page2 = format!("\n\n{datetime_pattern}{whitespace}Page 2\n\n\n\n\x0c");
    let pattern = format!("{page1}{page2}");
    let regex = Regex::new(&pattern).unwrap();

    // Command line: `printf "\f\f" | pr -f`.
    //
    // Escape code `\x0c` in a Rust string literal is the ASCII escape
    // code `\f` for the "form feed" character (which appears like
    // `^L` in the terminal).
    new_ucmd!()
        .arg("-f")
        .pipe_in("\x0c\x0c")
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_form_feed_and_omit_header() {
    for args in [&["-t", "-f"], &["-t", "-F"], &["-T", "-F"], &["-T", "-f"]] {
        new_ucmd!()
            .args(args)
            .pipe_in("a\nb\n")
            .succeeds()
            .stdout_is("a\nb\n");
    }
}

#[test]
fn test_new_line_followed_by_form_feed() {
    // Here we define the expected output.
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let pattern = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\nabc\n\x0c");
    let regex = Regex::new(&pattern).unwrap();

    // Command line: `printf "abc\n\f" | pr -f`.
    new_ucmd!()
        .arg("-f")
        .pipe_in("abc\n\x0c")
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_form_feed_followed_by_new_line() {
    // Here we define the expected output.
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let blank_lines_61 = "\n".repeat(61);
    let blank_lines_60 = "\n".repeat(60);
    let page1 = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n{blank_lines_61}");
    let page2 = format!("\n\n{datetime_pattern}{whitespace}Page 2\n\n\nabc\n{blank_lines_60}");
    let pattern = format!("{page1}{page2}");
    let regex = Regex::new(&pattern).unwrap();

    // Command line: `printf "\f\nabc" | pr`.
    new_ucmd!()
        .pipe_in("\x0c\nabc")
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_line_numbers_continue_after_form_feed() {
    // Command line: `printf "a\fb\nc\n" | pr -T -n:1`.
    new_ucmd!()
        .args(&["-T", "-n:1"])
        .pipe_in("a\x0cb\nc\n")
        .succeeds()
        .stdout_is("1:a\n2:b\n3:c\n");

    // Command line: `printf "a\fb\fc\n" | pr -T -n:1`.
    new_ucmd!()
        .args(&["-T", "-n:1"])
        .pipe_in("a\x0cb\x0cc\n")
        .succeeds()
        .stdout_is("1:a\n2:b\n3:c\n");

    // Command line: `printf "a\n\fb\nc\n" | pr -T -n:1`.
    new_ucmd!()
        .args(&["-T", "-n:1"])
        .pipe_in("a\n\x0cb\nc\n")
        .succeeds()
        .stdout_is("1:a\n2:b\n3:c\n");
}

#[test]
fn test_columns() {
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let header = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");
    // TODO Our output still does not match the behavior of GNU
    // pr. The correct output should be:
    //
    //     "a\t\t\t\t    b\n";
    //
    let data = "a                                  \tb\n";
    let blank_lines_60 = "\n".repeat(60);
    let pattern = format!("{header}{data}{blank_lines_60}");
    let regex = Regex::new(&pattern).unwrap();

    // Command line: `printf "a\nb\n" | pr -2`.
    new_ucmd!()
        .arg("-2")
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_columns_partly_filled_page() {
    // Three lines do not divide evenly into two columns. GNU pr puts the
    // ceiling of 3 / 2 in the first column and what is left in the second, so
    // "c" has to show up next to "a".
    //
    // Command line: `printf "a\nb\nc\n" | pr -t -2 -w 20`.
    new_ucmd!()
        .args(&["-t", "-2", "-w", "20"])
        .pipe_in("a\nb\nc\n")
        .succeeds()
        .stdout_is("a        \tc\nb\n");
}

#[test]
fn test_columns_partly_filled_page_across() {
    // Same input read across instead of down.
    //
    // Command line: `printf "a\nb\nc\n" | pr -t -a -2 -w 20`.
    new_ucmd!()
        .args(&["-t", "-a", "-2", "-w", "20"])
        .pipe_in("a\nb\nc\n")
        .succeeds()
        .stdout_is("a        \tb\nc\n");
}

#[test]
fn test_columns_fewer_lines_than_columns() {
    // Fewer lines than columns still has to print those lines.
    //
    // Command line: `printf "a\n" | pr -t -3 -w 20`.
    new_ucmd!()
        .args(&["-t", "-3", "-w", "20"])
        .pipe_in("a\n")
        .succeeds()
        .stdout_is("a\n");

    // Command line: `printf "a\nb\n" | pr -t -3 -w 20`.
    new_ucmd!()
        .args(&["-t", "-3", "-w", "20"])
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_is("a     \tb\n");
}

#[test]
fn test_columns_last_column_not_padded() {
    // GNU pr pads a column only to line up the next one, so a line never ends
    // with spaces.
    //
    // Command line: `printf "ab\nc\n" | pr -2 -t -w 9 -s'|'`.
    new_ucmd!()
        .args(&["-2", "-t", "-w", "9", "-s|"])
        .pipe_in("ab\nc\n")
        .succeeds()
        .stdout_is("ab  |c\n");
}

#[test]
fn test_columns_last_page() {
    // Nine lines over pages that hold four each leave the ninth alone on page
    // three, which must not come out as an empty page.
    //
    // Command line: `seq 9 | pr -2 -l 12 -w 20 -D DATE`.
    let header = "\n\nDATE          Page ";
    let expected = format!(
        "{header}1\n\n\n1        \t3\n2        \t4\n{blank}\
         {header}2\n\n\n5        \t7\n6        \t8\n{blank}\
         {header}3\n\n\n9\n\n\n\n\n\n\n",
        blank = "\n".repeat(5),
    );
    new_ucmd!()
        .args(&["-2", "-l", "12", "-w", "20", "-D", "DATE"])
        .pipe_in("1\n2\n3\n4\n5\n6\n7\n8\n9\n")
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_merge() {
    // Create the two files to merge.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "a\n");
    at.write("g", "b\n");

    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let header = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");
    // TODO Our output still does not match the behavior of GNU
    // pr. The correct output should be:
    //
    //     "a\t\t\t\t    b\n";
    let data = "a                                  \tb\n";
    // Like GNU pr, the rest of the page is filled with empty lines.
    let blank_lines_55 = "\n".repeat(55);
    let footer = "\n".repeat(5);
    let pattern = format!("{header}{data}{blank_lines_55}{footer}");
    let regex = Regex::new(&pattern).unwrap();

    // Command line: `(echo "a" > f; echo "b" > g; pr -m f g)`.
    ucmd.args(&["-m", "f", "g"])
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_merge_one_long_one_short() {
    // Create the two files to merge.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "a\na\n");
    at.write("g", "b\n");

    // Page 1 should have the first line of `f` and the first line of
    // `b` side-by-side.
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let header = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");
    let data = "a                                  \tb\n";
    let footer = "\n".repeat(5);
    let page1 = format!("{header}{data}{footer}");

    // Page 2 should have just the second line of `f`.
    let header = format!("\n\n{datetime_pattern}{whitespace}Page 2\n\n\n");
    let data = "a                                  \t\n";
    let page2 = format!("{header}{data}{footer}");

    let pattern = format!("{page1}{page2}");
    let regex = Regex::new(&pattern).unwrap();

    // Command line:
    //
    //     printf "a\na\n" > f
    //     printf "b\n" > g
    //     pr -l11 -m f g
    //
    // The line length of 11 leaves room for a 5-line header, a 5-line
    // footer, and one line of data from the input files. The extra
    // line from the file `f` will be on the second page.
    ucmd.args(&["-l", "11", "-m", "f", "g"])
        .succeeds()
        .stdout_matches(&regex);
}

#[test]
fn test_simple_expand_tab() {
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let page_1_beginning = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");

    let output_regex = Regex::new(&format!("{page_1_beginning}hello   world\nabc     def\n        leading\ntrail   \n8chars00        \n")).unwrap();

    new_ucmd!()
        .arg("-e")
        .pipe_in("hello\tworld\nabc\tdef\n\tleading\ntrail\t\n8chars00\t\n")
        .succeeds()
        .stdout_matches(&output_regex);
}

#[test]
fn test_expand_tab_after_non_ascii_character() {
    new_ucmd!()
        .env("LC_ALL", "C")
        .args(&["-t", "-e4"])
        .pipe_in("aé\tQ\n")
        .succeeds()
        .stdout_only("aé   Q\n");
}

#[test]
fn test_backspace_at_start_of_column() {
    new_ucmd!()
        .arg("-t")
        .pipe_in("\x08L\nx\x08\x08R\n\t\x08\x08Z\n")
        .succeeds()
        .stdout_only("L\nx\x08R\n\t\x08\x08Z\n");
}

#[rstest]
#[case::tab("-e4", "ab\x08\tQ\n", "ab\x08   Q\n")]
#[case::zero_width_control("-e4", "a\r\x08\tQ\n", "a\r\x08    Q\n")]
#[case::custom_tab_then_tab("-e@3", "ab\x08@Q\tR\n", "ab\x08  Q    R\n")]
#[case::backspace_as_input_tab("-e\x083", "\x08a\x08Q\n", "   a  Q\n")]
fn test_tab_expansion_with_backspaces(
    #[case] option: &str,
    #[case] input: &str,
    #[case] output: &str,
) {
    new_ucmd!()
        .args(&["-t", option])
        .pipe_in(input)
        .succeeds()
        .stdout_only(output);
}

#[test]
fn test_expand_tab_at_end_of_short_flag_cluster() {
    // `-e` closing a cluster of value-less short flags carries no attached argument, so it has
    // to fall back to the defaults rather than report a missing value.
    for arg in ["-tre", "-tre8", "-tfre", "-tfre8"] {
        new_ucmd!()
            .arg(arg)
            .pipe_in("oi\n")
            .succeeds()
            .stdout_only("oi\n");
    }
}

#[test]
fn test_expand_tab_does_not_consume_following_operand() {
    // A bare `-e` must leave the file operand alone.
    new_ucmd!()
        .args(&["-t", "-e"])
        .pipe_in("a\tb\n")
        .succeeds()
        .stdout_only("a       b\n");
}

#[test]
fn test_simple_expand_tab_with_digit_argument() {
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let page_1_beginning = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");
    let input = "hello\tworld\nabc\tdef\n\tleading\ntrail\t\n8chars00\t\n";

    let test_cases = vec![
        ("-e2", Regex::new(&format!("{page_1_beginning}hello world\nabc def\n  leading\ntrail \n8chars00  \n")).unwrap()),
        ("-e3", Regex::new(&format!("{page_1_beginning}hello world\nabc   def\n   leading\ntrail \n8chars00 \n")).unwrap()),
        ("-e8", Regex::new(&format!("{page_1_beginning}hello   world\nabc     def\n        leading\ntrail   \n8chars00        \n")).unwrap()),
        ("-e10", Regex::new(&format!("{page_1_beginning}hello     world\nabc       def\n          leading\ntrail     \n8chars00  \n")).unwrap()),
    ];
    for (arg, output_regex) in test_cases {
        new_ucmd!()
            .arg(arg)
            .pipe_in(input)
            .succeeds()
            .stdout_matches(&output_regex);
    }
}

#[test]
fn test_simple_expand_tab_with_char_argument() {
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let page_1_beginning = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");
    let input = "hello\tworld\nabc\tdef\n\tleading\ntrail\t\n8chars00\t\n";

    let test_cases = vec![
        ("-ea", Regex::new(&format!("{page_1_beginning}hello   world\n        bc      def\n        le      ding\ntr      il      \n8ch     rs00    \n")).unwrap()),
        ("-ee", Regex::new(&format!("{page_1_beginning}h       llo     world\nabc     d       f\n        l       ading\ntrail   \n8chars00        \n")).unwrap()),
    ];
    for (arg, output_regex) in test_cases {
        new_ucmd!()
            .arg(arg)
            .pipe_in(input)
            .succeeds()
            .stdout_matches(&output_regex);
    }
}

#[test]
fn test_simple_expand_tab_with_both_arguments() {
    // test different variations of what char to expand
    // a2, e3, t10
    let whitespace = " ".repeat(50);
    let datetime_pattern = r"\d\d\d\d-\d\d-\d\d \d\d:\d\d";
    let page_1_beginning = format!("\n\n{datetime_pattern}{whitespace}Page 1\n\n\n");
    let input = "hello\tworld\nabc\tdef\n\tleading\ntrail\t\n8chars00\t\n";

    let test_cases = vec![
        ("-ea2", Regex::new(&format!("{page_1_beginning}hello   world\n  bc    def\n        le  ding\ntr  il  \n8ch rs00        \n")).unwrap()),
        ("-ee3", Regex::new(&format!("{page_1_beginning}h  llo  world\nabc     d   f\n        l   ading\ntrail   \n8chars00        \n")).unwrap()),
        ("-et10", Regex::new(&format!("{page_1_beginning}hello   world\nabc     def\n        leading\n          rail  \n8chars00        \n")).unwrap()),
    ];
    for (arg, output_regex) in test_cases {
        new_ucmd!()
            .arg(arg)
            .pipe_in(input)
            .succeeds()
            .stdout_matches(&output_regex);
    }
}

// spell-checker:disable
#[test]
fn test_invalid_expand_tab_arguments() {
    let test_file_path = "empty_test_file";

    let test_cases = vec![
        // incorrect argument
        ("-esdgjiojiosdgjiogd", "dgjiojiosdgjiogd"),
        // 2 non digit parameter
        ("-eab", "b"),
        // non digit after first digit
        ("-e1a", "1a"),
        // non digit after first digit after allowed input char
        ("-ea1a", "1a"),
        // > i32 max
        ("-e2147483648", "2147483648"),
        // > i32 max after allowed input char
        ("-ea2147483648", "2147483648"),
    ];

    for (arg, error_msg_field) in test_cases {
        new_ucmd!()
            .args(&[arg, test_file_path])
            .fails()
            .stderr_contains(format!("pr: '-e' extra characters or invalid number in the argument: '{error_msg_field}'\nTry 'pr --help' for more information."));
    }
}
// spell-checker:enable

#[test]
fn test_expand_tab_does_not_consume_next_argument() {
    let test_file_path = "empty_test_file";
    new_ucmd!().args(&["-e", test_file_path]).succeeds();
    new_ucmd!().args(&["-ea", test_file_path]).succeeds();
    new_ucmd!().args(&["-ea1", test_file_path]).succeeds();
}

#[test]
fn test_zero_columns() {
    new_ucmd!()
        .arg("--columns=0")
        .fails_with_code(1)
        .stderr_contains("pr: invalid number of columns: '0': Numerical result out of range");
}

#[test]
fn test_zero_columns_shortcut() {
    new_ucmd!()
        .arg("-0")
        .fails_with_code(1)
        .stderr_contains("pr: invalid number of columns: '0': Numerical result out of range");
}

#[test]
fn test_filename_ending_with_dash_number_is_not_an_option() {
    for name in ["a-0", "a-b-0", "a-3"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write(name, "RUST-pr\n");
        ucmd.args(&["-t", name])
            .succeeds()
            .stdout_contains("RUST-pr");
    }
}

#[test]
fn test_double_dash_terminates_option_parsing() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("-0", "RUST-pr\n");
    ucmd.args(&["-t", "--", "-0"])
        .succeeds()
        .stdout_contains("RUST-pr");
}

#[test]
fn test_double_dash_shields_expand_tabs_filename() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("-e", "RUST-pr\n");
    ucmd.args(&["-t", "--", "-e"])
        .succeeds()
        .stdout_contains("RUST-pr");
}

#[test]
fn test_double_dash_shields_number_lines_filename() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("-n", "first\n");
    at.write("data", "second\n");
    ucmd.args(&["-t", "--", "-n", "data"])
        .succeeds()
        .stdout_contains("first")
        .stdout_contains("second");
}

#[test]
fn test_double_dash_shields_filename_ending_with_dash_zero() {
    for name in ["a-0", "a-b-0"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write(name, "RUST-pr\n");

        ucmd.args(&["-t", "--", name])
            .succeeds()
            .stdout_contains("RUST-pr\n");
    }
}

#[test]
fn test_zero_expand_tab_width() {
    let expected = "pr: '-e' extra characters or invalid number in the argument: '0'\nTry 'pr --help' for more information.\n";
    new_ucmd!()
        .arg("-e0")
        .fails_with_code(1)
        .stderr_only(expected);
    new_ucmd!()
        .arg("-eX0")
        .fails_with_code(1)
        .stderr_only(expected);
}

#[test]
fn test_zero_column_width() {
    new_ucmd!().args(&["-w", "0"]).fails_with_code(1).stderr_is(
        "pr: '-w PAGE_WIDTH' invalid number of characters: '0': Numerical result out of range\n",
    );
}

#[test]
fn test_zero_page_width() {
    new_ucmd!().args(&["-W", "0"]).fails_with_code(1).stderr_is(
        "pr: '-W PAGE_WIDTH' invalid number of characters: '0': Numerical result out of range\n",
    );
}

#[test]
fn test_page_length_ten_implies_omit_header() {
    // `pr --help` states it twice: a page length of 10 or less implies `-t`.
    // At exactly 10 the header and trailer were kept and then subtracted from
    // the page, which left no room for content: `-h` printed empty pages and
    // `-t` printed nothing at all.
    new_ucmd!()
        .args(&["-l", "10", "-h", "hdr"])
        .pipe_in("a\nb\nc\n")
        .succeeds()
        .stdout_only("a\nb\nc\n");

    new_ucmd!()
        .args(&["-l", "10", "-t"])
        .pipe_in("a\nb\nc\n")
        .succeeds()
        .stdout_only("a\nb\nc\n");
}

#[test]
fn test_page_length_eleven_keeps_header() {
    new_ucmd!()
        .args(&["-l", "11", "-h", "hdr"])
        .pipe_in("a\nb\nc\n")
        .succeeds()
        .stdout_contains("hdr");
}

#[test]
fn test_zero_length() {
    new_ucmd!().args(&["-l", "0"]).fails_with_code(1).stderr_is(
        "pr: '-l PAGE_LENGTH' invalid number of lines: '0': Numerical result out of range\n",
    );
}

#[test]
fn test_zero_pages() {
    new_ucmd!()
        .args(&["--pages", "0"])
        .fails_with_code(1)
        .stderr_is("pr: invalid page range '0'\n");
}

#[test]
fn test_hyphen_in_expand_tabs() {
    new_ucmd!()
        .pipe_in("a-b")
        .args(&["-e-4", "-t"])
        .succeeds()
        .stdout_is("a   b\n");
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_merge_empty_input() {
    new_ucmd!()
        .args(&["-m", "/dev/null", "/dev/null"])
        .succeeds()
        .no_output();
}

#[test]
fn test_missing_file_error_message() {
    // A nonexistent operand must be reported as "pr: <file>: <message>", like
    // GNU pr, with the raw "(os error N)" suffix stripped. The exact message
    // text is platform dependent, so only assert the portable parts.
    new_ucmd!()
        .arg("nonexistent_file")
        .fails_with_code(1)
        .stderr_contains("pr: nonexistent_file: ")
        .stderr_does_not_contain("(os error");
}

#[rstest]
#[case::first(&["-t", "missing", "a"], "a\n")]
#[case::between(&["-t", "a", "missing", "b"], "a\nb\n")]
#[case::suppressed(&["-t", "-r", "missing", "a"], "a\n")]
#[case::merge_first(&["-t", "-m", "missing", "a"], "a\n")]
#[case::merge_last(&["-t", "-m", "a", "missing"], "a\n")]
#[case::merge_between(&["-t", "-m", "-s,", "a", "missing", "b"], "a,b\n")]
#[case::merge_keeps_width(&["-t", "-m", "missing", "long"], "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n")]
fn test_missing_file_does_not_stop_the_others(#[case] args: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "a\n");
    at.write("b", "b\n");
    at.write("long", &format!("{}\n", "x".repeat(40)));
    let result = ucmd.args(args).fails_with_code(1);
    result.stdout_is(expected);
    if args.contains(&"-r") {
        result.no_stderr();
    } else {
        result.stderr_contains("pr: missing: ");
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_non_utf8_input_filename() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let (at, mut ucmd) = at_and_ucmd!();
    let name = OsStr::from_bytes(b"input-\xff");
    std::fs::write(at.plus(name), b"from file\n").unwrap();
    ucmd.arg("-t")
        .arg(name)
        .pipe_in("from stdin\n")
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_only("from file\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_missing_non_utf8_input_does_not_read_stdin() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    new_ucmd!()
        .arg("-t")
        .arg(OsStr::from_bytes(b"missing-\xff"))
        .pipe_in("from stdin\n")
        .ignore_stdin_write_error()
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("missing-")
        .stderr_does_not_contain("(os error");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_merge_non_utf8_input_filename() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let (at, mut ucmd) = at_and_ucmd!();
    let name = OsStr::from_bytes(b"input-\xff");
    std::fs::write(at.plus(name), b"left\n").unwrap();
    at.write("right", "right\n");
    ucmd.args(&["-T", "-m", "-l1"])
        .arg(name)
        .arg("right")
        .succeeds()
        .stdout_only(format!("{:<35}\t{}\n", "left", "right"));
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_header_preserves_non_utf8_filename() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let (at, mut command) = at_and_ucmd!();
    let name = OsStr::from_bytes(b"input-\xff");
    std::fs::write(at.plus(name), b"01234567890123456789\n").unwrap();
    command
        .args(&["-D", "date", "-W20", "-l12"])
        .arg(name)
        .succeeds()
        .stdout_only_bytes(b"\n\ndate input-\xff  Page 1\n\n\n01234567890123456789\n\n\n\n\n\n\n");
}

#[test]
fn test_non_utf8_input_is_written_unchanged() {
    new_ucmd!()
        .arg("-t")
        .pipe_in(b"\xff\xfe abc\n\xc3( x\n\x80\n")
        .succeeds()
        .stdout_is_bytes(b"\xff\xfe abc\n\xc3( x\n\x80\n");

    new_ucmd!()
        .args(&["-n", "-t"])
        .pipe_in(b"\xff\n")
        .succeeds()
        .stdout_is_bytes(b"    1\t\xff\n");
}

#[test]
fn test_non_utf8_input_in_columns() {
    // As in GNU pr, an invalid byte takes no width, so "\xff\xfeab" is padded
    // like "ab" to the column width of 4.
    new_ucmd!()
        .args(&["-2", "-t", "-w", "9", "-s|"])
        .pipe_in(b"\xff\xfeab\nc\n")
        .succeeds()
        .stdout_is_bytes(b"\xff\xfeab  |c\n");

    // An invalid byte right after a full column is kept, and the next
    // character is cut off.
    new_ucmd!()
        .args(&["-2", "-t", "-w", "9", "-s|"])
        .pipe_in(b"abcd\xffe\nc\n")
        .succeeds()
        .stdout_is_bytes(b"abcd\xff|c\n");
}

#[test]
fn test_numeric_option_diagnostics() {
    // A value that is not a number is quoted after the option; a number
    // that is out of range gets the errno text, as GNU reports them.
    let cases = [
        (
            &["-l", "x"][..],
            "pr: '-l PAGE_LENGTH' invalid number of lines: 'x'\n",
        ),
        (
            &["-l", "-1"],
            "pr: '-l PAGE_LENGTH' invalid number of lines: '-1': Numerical result out of range\n",
        ),
        (
            &["-l", "-0"],
            "pr: '-l PAGE_LENGTH' invalid number of lines: '-0': Numerical result out of range\n",
        ),
        (
            &["-w", "+0"],
            "pr: '-w PAGE_WIDTH' invalid number of characters: '+0': Numerical result out of range\n",
        ),
        (
            &["-W", "x"],
            "pr: '-W PAGE_WIDTH' invalid number of characters: 'x'\n",
        ),
        (
            &["-J", "-W", "x"],
            "pr: '-W PAGE_WIDTH' invalid number of characters: 'x'\n",
        ),
        (
            &["-N", "x"],
            "pr: '-N NUMBER' invalid starting line number: 'x'\n",
        ),
        (&["--columns=x"], "pr: invalid number of columns: 'x'\n"),
        (&["--pages=1:x"], "pr: invalid --pages argument '1:x'\n"),
        (&["--pages=1:0"], "pr: invalid page range '1:0'\n"),
        (&["--pages=1x"], "pr: invalid page range '1x'\n"),
        (&["--pages=+0"], "pr: invalid page range '+0'\n"),
        (&["--pages=++1"], "pr: invalid --pages argument '++1'\n"),
        (&["--pages=+ 1"], "pr: invalid --pages argument '+ 1'\n"),
        (
            &["--pages=99999999999999999999"],
            "pr: --pages argument '99999999999999999999' too large\n",
        ),
        (&["+x"], "pr: invalid + argument 'x'\n"),
        (&["+1:"], "pr: invalid + argument '1:'\n"),
        (&["+1:3x"], "pr: invalid suffix in + argument '1:3x'\n"),
        (
            &["+99999999999999999999"],
            "pr: + argument '99999999999999999999' too large\n",
        ),
        (
            &["+99999999999999999999:3"],
            "pr: invalid suffix in + argument '99999999999999999999:3'\n",
        ),
    ];
    for (args, stderr) in cases {
        new_ucmd!()
            .args(args)
            .arg("test_one_page.log")
            .fails()
            .stderr_only(stderr);
    }
}

#[test]
fn test_option_value_is_not_an_operand() {
    // `-l -1` holds no column operand, and `-l +5` no page operand: the
    // value goes with the option, however it looks.
    new_ucmd!()
        .args(&["-l", "+5", "-t", "test_one_page.log"])
        .succeeds()
        .stdout_is_fixture("test_one_page.log");
    new_ucmd!()
        .args(&["-N", "-1", "test_one_page.log"])
        .fails()
        .stderr_only("pr: '-N NUMBER' invalid starting line number: '-1'\n");
    // The option may end a cluster, or be cut short.
    for args in [&["-tl", "-1"][..], &["--len", "-1"]] {
        new_ucmd!()
            .args(args)
            .arg("test_one_page.log")
            .fails()
            .stderr_only(
                "pr: '-l PAGE_LENGTH' invalid number of lines: '-1': Numerical result out of range\n",
            );
    }
    new_ucmd!()
        .args(&["-h", "-1"])
        .pipe_in("a")
        .succeeds()
        .stdout_contains(" -1 ");
    // A value attached to the option leaves the next argument an operand,
    // also for `-e`, whose value is filled in before the scan.
    for args in [&["-tl1", "+2"][..], &["-e", "+2", "-l", "1"]] {
        new_ucmd!()
            .args(args)
            .pipe_in("a\nb\nc\n")
            .succeeds()
            .stdout_only("b\nc\n");
    }
}

#[test]
fn test_plus_operand_that_is_not_a_page_range_names_a_file() {
    // GNU takes a first page of 0, a last page before the first, or digits
    // followed by other characters for a file name.
    for operand in ["+0", "+2:1", "+1x", "+1x:3"] {
        new_ucmd!()
            .args(&[operand, "test_one_page.log"])
            .fails()
            .stderr_contains(format!("pr: {operand}: "));
    }
}

#[test]
fn test_expand_tabs_equals_is_the_char() {
    new_ucmd!()
        .args(&["-t", "-e=4"])
        .pipe_in("x=y\tz\n")
        .succeeds()
        .stdout_is("x   y   z\n");

    // Same when -e is grouped with other flags.
    new_ucmd!()
        .arg("-te=4")
        .pipe_in("x=y\tz\n")
        .succeeds()
        .stdout_is("x   y   z\n");

    new_ucmd!()
        .args(&["-t", "-e=-7"])
        .fails_with_code(1)
        .stderr_is(
            "pr: '-e' extra characters or invalid number in the argument: '-7'\n\
             Try 'pr --help' for more information.\n",
        );
}

#[test]
fn test_expand_tabs_line_too_long() {
    new_ucmd!()
        .args(&["-t", "-e4000"])
        .pipe_in(vec![b'\t'; 600_000])
        .fails_with_code(1)
        .stderr_only("pr: integer overflow\n");
}

#[test]
#[ignore = "a character wider than the page width must be dropped"]
fn test_page_width_narrower_than_leading_tab() {
    new_ucmd!()
        .args(&["-t", "-W", "5"])
        .pipe_in("\tone\n\ttwo\n\tthree\n")
        .succeeds()
        .stdout_only("\n\n\n");
    new_ucmd!()
        .args(&["-t", "-n", "-W", "5"])
        .pipe_in("\tone\n\ttwo\n")
        .succeeds()
        .stdout_only("    1\t\n    2\t\n");
}

#[rstest]
#[case::default_counts_skipped_lines(&["-l1", "+2", "-n:1"], "a\nb\n", "2:b\n")]
#[case::explicit_one(&["-l1", "+2", "-n:1", "-N1"], "a\nb\n", "1:b\n")]
#[case::explicit_eight(&["-l1", "+2", "-n:1", "-N8"], "a\nb\n", "8:b\n")]
#[case::first_number_zero(&["-l2", "+2", "-n:1", "-N0"], "a\nb\nc\nd\ne\nf\ng\n", "0:c\n1:d\n2:e\n3:f\n4:g\n")]
#[case::two_pages_skipped(&["-l2", "+3", "-n:1", "-N5"], "a\nb\nc\nd\ne\nf\ng\n", "5:e\n6:f\n7:g\n")]
#[case::form_feed_pages(&["+3", "-n:1", "-N5"], "a\x0cb\nc\x0cd\n", "5:d\n")]
#[case::with_end_page(&["-l1", "+2:3", "-n:1", "-N8"], "a\nb\nc\nd\n", "8:b\n9:c\n")]
fn test_first_line_number_with_skipped_pages(
    #[case] args: &[&str],
    #[case] input: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .arg("-t")
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_bare_number_lines_after_first_line_number() {
    // A trailing bare `-n` must keep the `-N` value given before it.
    new_ucmd!()
        .args(&["-t", "-l1", "+2", "-N8", "-n"])
        .pipe_in("a\nb\n")
        .succeeds()
        .stdout_only("    8\tb\n");
}

#[test]
fn test_double_space_last_line_without_newline() {
    for (input, expected) in [("a", "a\n"), ("a\nb", "a\n\nb\n"), ("a\nb\n", "a\n\nb\n\n")] {
        new_ucmd!()
            .args(&["-t", "-d"])
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_offset_written_once_per_line() {
    // Like GNU pr, the margin of -o is written before the first column only.
    for (args, expected) in [
        (
            ["-t", "-2", "-o", "3", "-S|", "-w", "20"],
            "   aaaaaaaaa|c\n   bbbbbbbbb\n",
        ),
        (
            ["-t", "-3", "-o", "2", "-S|", "-w", "20"],
            "  aaaaaa|bbbbbb|c\n",
        ),
    ] {
        new_ucmd!()
            .args(&args)
            .pipe_in("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\nc\n")
            .succeeds()
            .stdout_only(expected);
    }
}
