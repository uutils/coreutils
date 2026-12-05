// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore lmnop xlmnop

use rstest::rstest;
use uutests::new_ucmd;
#[cfg(unix)]
use uutests::util::TestScenario;
#[cfg(unix)]
use uutests::util_name;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_no_args() {
    new_ucmd!()
        .fails_with_code(1)
        .stderr_contains("missing operand");
}

#[test]
fn test_format_and_equal_width() {
    new_ucmd!()
        .args(&["-w", "-f", "%f", "1"])
        .fails_with_code(1)
        .stderr_contains("format string may not be specified");
}

#[test]
fn test_format_precision_too_large() {
    // A precision near usize::MAX used to overflow the precision arithmetic
    // shared with the float formatters; it must be rejected as invalid.
    for spec in ["%.18446744073709551615e", "%.9999999999999999999a"] {
        new_ucmd!()
            .args(&[format!("--format={spec}"), "1".to_string()])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("invalid precision");
    }
}

#[test]
fn test_format_extreme_exponent_does_not_overflow() {
    // A value with an exponent that does not fit in an i32 used to overflow the
    // hex-float exponent math. GNU seq rejects such astronomically large
    // magnitudes outright (unlike printf, which tolerates them as inf/0), so it
    // must now fail cleanly with a parse error instead of panicking.
    new_ucmd!()
        .args(&[
            "--format=%a",
            "5e8123456789012345678",
            "5e8123456789012345678",
        ])
        .fails_with_code(1)
        .no_stdout()
        .usage_error("invalid floating point argument: '5e8123456789012345678'");
}

#[test]
fn test_equal_width_huge_exponent_does_not_overflow() {
    // Equal-width padding adds the integral-digit count to the precision; a value
    // with an astronomically large exponent used to overflow that arithmetic.
    // GNU seq rejects such magnitudes as an invalid argument rather than
    // accepting them, so it must fail cleanly instead of panicking or succeeding.
    new_ucmd!()
        .args(&["-w", "1e9223372036854775807", "1e-9223372036854775807", "1"])
        .fails_with_code(1)
        .no_stdout()
        .usage_error("invalid floating point argument: '1e9223372036854775807'");
}

#[test]
fn test_hex_rejects_sign_after_identifier() {
    new_ucmd!()
        .args(&["0x-123ABC"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '0x-123ABC'");
    new_ucmd!()
        .args(&["0x+123ABC"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '0x+123ABC'");

    new_ucmd!()
        .args(&["--", "-0x-123ABC"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '-0x-123ABC'");
    new_ucmd!()
        .args(&["--", "-0x+123ABC"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '-0x+123ABC'");

    // test without "--" => argument parsed as (invalid) flag
    new_ucmd!()
        .args(&["-0x-123ABC"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '-0x-123ABC'");
    new_ucmd!()
        .args(&["-0x+123ABC"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '-0x+123ABC'");
}

#[test]
fn test_hex_lowercase_uppercase() {
    new_ucmd!()
        .args(&["0xa", "0xA"])
        .succeeds()
        .stdout_is("10\n");
    new_ucmd!()
        .args(&["0Xa", "0XA"])
        .succeeds()
        .stdout_is("10\n");
}

#[test]
fn test_hex_big_number() {
    new_ucmd!()
        .args(&[
            "0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
            "0x100000000000000000000000000000000",
        ])
        .succeeds()
        .stdout_is(
            "340282366920938463463374607431768211455\n340282366920938463463374607431768211456\n",
        );
}

#[test]
fn test_hex_identifier_in_wrong_place() {
    new_ucmd!()
        .args(&["1234ABCD0x"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1234ABCD0x'");
}

#[rstest]
#[case("NaN")]
#[case("nan(1)")]
fn test_rejects_nan(#[case] arg: &str) {
    new_ucmd!()
        .arg(arg)
        .fails()
        .usage_error(format!("invalid 'not-a-number' argument: '{arg}'"));
}

#[test]
fn test_rejects_non_floats() {
    new_ucmd!()
        .arg("foo")
        .fails()
        .usage_error("invalid floating point argument: 'foo'");
}

#[test]
fn test_accepts_option_argument_directly() {
    new_ucmd!()
        .arg("-s,")
        .arg("2")
        .succeeds()
        .stdout_is("1,2\n");
}

#[test]
fn test_option_with_detected_negative_argument() {
    new_ucmd!()
        .arg("-s,")
        .args(&["-1", "2"])
        .succeeds()
        .stdout_is("-1,0,1,2\n");
}

#[rstest]
#[case::unknown_long(&["--no-such-flag"])]
#[case::unknown_short(&["-x", "1"])]
#[case::inf(&["-inf", "1"])]
fn test_option_like_argument_before_operands(#[case] args: &[&str]) {
    // in front of the first operand, an argument starting with "-" is an
    // option unless a digit or "." follows, so these are not numbers
    new_ucmd!()
        .args(args)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("unexpected argument");
}

#[rstest]
#[case::after_operand(&["1", "--no-such-flag"], "--no-such-flag")]
#[case::after_double_dash(&["--", "-x"], "-x")]
fn test_option_like_argument_as_operand(#[case] args: &[&str], #[case] arg: &str) {
    new_ucmd!()
        .args(args)
        .fails()
        .usage_error(format!("invalid floating point argument: '{arg}'"));
}

#[rstest]
#[case::separator(&["--separator", "-x", "1", "3"], "1-x2-x3\n")]
#[case::negative_first(&["-w", "-.5", "1"], "-0.5\n00.5\n")]
fn test_hyphen_values_before_operands(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_is(expected);
}

#[test]
fn test_negative_number_as_separator() {
    new_ucmd!()
        .arg("-s")
        .args(&["-1", "2"])
        .succeeds()
        .stdout_is("1-12\n");
}

#[test]
fn test_invalid_float() {
    new_ucmd!()
        .args(&["1e2.3"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
    new_ucmd!()
        .args(&["1e2.3", "2"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
    new_ucmd!()
        .args(&["1", "1e2.3"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
    new_ucmd!()
        .args(&["1e2.3", "2", "3"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
    new_ucmd!()
        .args(&["1", "1e2.3", "3"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
    new_ucmd!()
        .args(&["1", "2", "1e2.3"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
}

#[test]
fn test_width_invalid_float() {
    new_ucmd!()
        .args(&["-w", "1e2.3"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '1e2.3'");
}

#[uutests::wasi_ignore(NoPipeSignalSupport)]
#[test]
#[cfg(unix)]
fn test_sigpipe_ignored_reports_write_error() {
    let scene = TestScenario::new(util_name!());
    let seq_bin = scene.bin_path.clone().into_os_string();
    let script = "trap '' PIPE; { \"$SEQ_BIN\" seq inf 2>err; echo $? >code; } | head -n1";
    let result = scene.cmd_shell(script).env("SEQ_BIN", &seq_bin).succeeds();

    assert_eq!(result.stdout_str(), "1\n");

    let err_contents = scene.fixtures.read("err");
    assert!(
        err_contents.contains("seq: write error: Broken pipe"),
        "stderr missing write error message: {err_contents:?}"
    );
    assert!(!err_contents.contains("Error flushing stdout"));
    assert_eq!(scene.fixtures.read("code"), "1\n");
}

// ---- Tests for the big integer based path ----

#[test]
fn test_count_up() {
    new_ucmd!()
        .args(&["10"])
        .succeeds()
        .stdout_is("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
}

#[test]
fn test_count_down() {
    new_ucmd!()
        .args(&["--", "5", "-1", "1"])
        .succeeds()
        .stdout_is("5\n4\n3\n2\n1\n");
    new_ucmd!()
        .args(&["5", "-1", "1"])
        .succeeds()
        .stdout_is("5\n4\n3\n2\n1\n");
}

#[test]
fn test_separator_and_terminator() {
    new_ucmd!()
        .args(&["-s", ",", "-t", "!", "2", "6"])
        .succeeds()
        .stdout_is("2,3,4,5,6!");
    new_ucmd!()
        .args(&["-s", ",", "2", "6"])
        .succeeds()
        .stdout_is("2,3,4,5,6\n");
    new_ucmd!()
        .args(&["-s", "", "2", "6"])
        .succeeds()
        .stdout_is("23456\n");
    new_ucmd!()
        .args(&["-s", "\n", "2", "6"])
        .succeeds()
        .stdout_is("2\n3\n4\n5\n6\n");
    new_ucmd!()
        .args(&["-s", "\\n", "2", "6"])
        .succeeds()
        .stdout_is("2\\n3\\n4\\n5\\n6\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_separator_non_utf8() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    fn create_arg(prefix: &[u8]) -> OsString {
        let separator = [0xFF, 0xFE];
        OsString::from_vec([prefix, &separator].concat())
    }

    let short = create_arg(b"-s");
    let long = create_arg(b"--separator=");
    let expected = [b'1', 0xFF, 0xFE, b'2', b'\n'];

    for arg in [short, long] {
        new_ucmd!()
            .arg(&arg)
            .arg("2")
            .succeeds()
            .stdout_is_bytes(expected);
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_terminator_non_utf8() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    fn create_arg(prefix: &[u8]) -> OsString {
        let terminator = [0xFF, 0xFE];
        OsString::from_vec([prefix, &terminator].concat())
    }

    let short = create_arg(b"-t");
    let long = create_arg(b"--terminator=");
    let expected = [b'1', b'\n', b'2', 0xFF, 0xFE];

    for arg in [short, long] {
        new_ucmd!()
            .arg(&arg)
            .arg("2")
            .succeeds()
            .stdout_is_bytes(expected);
    }
}

#[test]
fn test_equalize_widths() {
    let args = ["-w", "--equal-width"];
    for arg in args {
        new_ucmd!()
            .args(&[arg, "5", "10"])
            .succeeds()
            .stdout_is("05\n06\n07\n08\n09\n10\n");
    }
}

#[test]
fn test_seq_wrong_arg() {
    new_ucmd!().args(&["-w", "5", "10", "33", "32"]).fails();
}

#[test]
fn test_zero_step() {
    new_ucmd!().args(&["10", "0", "32"]).fails();
}

#[test]
fn test_big_numbers() {
    new_ucmd!()
        .args(&[
            "1000000000000000000000000000",
            "1000000000000000000000000001",
        ])
        .succeeds()
        .stdout_only("1000000000000000000000000000\n1000000000000000000000000001\n");
}

// ---- Tests for the floating point based path ----

#[test]
fn test_count_up_floats() {
    new_ucmd!()
        .args(&["10.0"])
        .succeeds()
        .stdout_is("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
}

#[test]
fn test_count_down_floats() {
    new_ucmd!()
        .args(&["--", "5", "-1.0", "1"])
        .succeeds()
        .stdout_is("5.0\n4.0\n3.0\n2.0\n1.0\n");
    new_ucmd!()
        .args(&["5", "-1", "1.0"])
        .succeeds()
        .stdout_is("5\n4\n3\n2\n1\n");
}

#[test]
fn test_separator_and_terminator_floats() {
    new_ucmd!()
        .args(&["-s", ",", "-t", "!", "2.0", "6"])
        .succeeds()
        .stdout_is("2.0,3.0,4.0,5.0,6.0!");
    new_ucmd!()
        .args(&["-s", "", "-t", "!", "2.0", "6"])
        .succeeds()
        .stdout_is("2.03.04.05.06.0!");
}

#[test]
fn test_equalize_widths_floats() {
    new_ucmd!()
        .args(&["-w", "5", "10.0"])
        .succeeds()
        .stdout_is("05\n06\n07\n08\n09\n10\n");
}

#[test]
fn test_seq_wrong_arg_floats() {
    new_ucmd!().args(&["-w", "5", "10.0", "33", "32"]).fails();
}

#[test]
fn test_zero_step_floats() {
    new_ucmd!().args(&["10.0", "0", "32"]).fails();
}

#[test]
fn test_preserve_negative_zero_start() {
    new_ucmd!()
        .args(&["-0", "1"])
        .succeeds()
        .stdout_only("-0\n1\n");
    new_ucmd!()
        .args(&["-0", "1", "2"])
        .succeeds()
        .stdout_only("-0\n1\n2\n");
    new_ucmd!()
        .args(&["-0", "1", "2.0"])
        .succeeds()
        .stdout_only("-0\n1\n2\n");
}

#[test]
fn test_drop_negative_zero_end() {
    new_ucmd!()
        .args(&["1", "-1", "-0"])
        .succeeds()
        .stdout_only("1\n0\n");
}

#[test]
fn test_width_scientific_notation() {
    new_ucmd!()
        .args(&["-w", "999", "1e3"])
        .succeeds()
        .stdout_only("0999\n1000\n");
    new_ucmd!()
        .args(&["-w", "999", "1E3"])
        .succeeds()
        .stdout_only("0999\n1000\n");
}

#[test]
fn test_width_negative_zero() {
    new_ucmd!()
        .args(&["-w", "-0", "1"])
        .succeeds()
        .stdout_only("-0\n01\n");
    new_ucmd!()
        .args(&["-w", "-0", "1", "2"])
        .succeeds()
        .stdout_only("-0\n01\n02\n");
    new_ucmd!()
        .args(&["-w", "-0", "1", "2.0"])
        .succeeds()
        .stdout_only("-0\n01\n02\n");
}

#[test]
fn test_width_negative_zero_decimal_notation() {
    new_ucmd!()
        .args(&["-w", "-0.0", "1"])
        .succeeds()
        .stdout_only("-0.0\n01.0\n");
    new_ucmd!()
        .args(&["-w", "-0.0", "1.0"])
        .succeeds()
        .stdout_only("-0.0\n01.0\n");
    new_ucmd!()
        .args(&["-w", "-0.0", "1", "2"])
        .succeeds()
        .stdout_only("-0.0\n01.0\n02.0\n");
    new_ucmd!()
        .args(&["-w", "-0.0", "1", "2.0"])
        .succeeds()
        .stdout_only("-0.0\n01.0\n02.0\n");
    new_ucmd!()
        .args(&["-w", "-0.0", "1.0", "2"])
        .succeeds()
        .stdout_only("-0.0\n01.0\n02.0\n");
    new_ucmd!()
        .args(&["-w", "-0.0", "1.0", "2.0"])
        .succeeds()
        .stdout_only("-0.0\n01.0\n02.0\n");
}

#[test]
fn test_width_negative_zero_scientific_notation() {
    new_ucmd!()
        .args(&["-w", "-0e0", "1"])
        .succeeds()
        .stdout_only("-0\n01\n");
    new_ucmd!()
        .args(&["-w", "-0e0", "1", "2"])
        .succeeds()
        .stdout_only("-0\n01\n02\n");
    new_ucmd!()
        .args(&["-w", "-0e0", "1", "2.0"])
        .succeeds()
        .stdout_only("-0\n01\n02\n");

    new_ucmd!()
        .args(&["-w", "-0e+1", "1"])
        .succeeds()
        .stdout_only("-00\n001\n");
    new_ucmd!()
        .args(&["-w", "-0e+1", "1", "2"])
        .succeeds()
        .stdout_only("-00\n001\n002\n");
    new_ucmd!()
        .args(&["-w", "-0e+1", "1", "2.0"])
        .succeeds()
        .stdout_only("-00\n001\n002\n");

    new_ucmd!()
        .args(&["-w", "-0.000e0", "1"])
        .succeeds()
        .stdout_only("-0.000\n01.000\n");
    new_ucmd!()
        .args(&["-w", "-0.000e0", "1", "2"])
        .succeeds()
        .stdout_only("-0.000\n01.000\n02.000\n");
    new_ucmd!()
        .args(&["-w", "-0.000e0", "1", "2.0"])
        .succeeds()
        .stdout_only("-0.000\n01.000\n02.000\n");

    new_ucmd!()
        .args(&["-w", "-0.000e-2", "1"])
        .succeeds()
        .stdout_only("-0.00000\n01.00000\n");
    new_ucmd!()
        .args(&["-w", "-0.000e-2", "1", "2"])
        .succeeds()
        .stdout_only("-0.00000\n01.00000\n02.00000\n");
    new_ucmd!()
        .args(&["-w", "-0.000e-2", "1", "2.0"])
        .succeeds()
        .stdout_only("-0.00000\n01.00000\n02.00000\n");

    new_ucmd!()
        .args(&["-w", "-0.000e5", "1"])
        .succeeds()
        .stdout_only("-000000\n0000001\n");
    new_ucmd!()
        .args(&["-w", "-0.000e5", "1", "2"])
        .succeeds()
        .stdout_only("-000000\n0000001\n0000002\n");
    new_ucmd!()
        .args(&["-w", "-0.000e5", "1", "2.0"])
        .succeeds()
        .stdout_only("-000000\n0000001\n0000002\n");

    new_ucmd!()
        .args(&["-w", "-0.000e5", "1"])
        .succeeds()
        .stdout_only("-000000\n0000001\n");
    new_ucmd!()
        .args(&["-w", "-0.000e5", "1", "2"])
        .succeeds()
        .stdout_only("-000000\n0000001\n0000002\n");
    new_ucmd!()
        .args(&["-w", "-0.000e5", "1", "2.0"])
        .succeeds()
        .stdout_only("-000000\n0000001\n0000002\n");
}

#[test]
fn test_width_decimal_scientific_notation_increment() {
    new_ucmd!()
        .args(&["-w", ".1", "1e-2", ".11"])
        .succeeds()
        .stdout_only("0.10\n0.11\n");

    new_ucmd!()
        .args(&["-w", ".0", "1.500e-1", ".2"])
        .succeeds()
        .stdout_only("0.0000\n0.1500\n");
}

/// Test that trailing zeros in the start argument contribute to precision.
#[test]
fn test_width_decimal_scientific_notation_trailing_zeros_start() {
    new_ucmd!()
        .args(&["-w", ".1000", "1e-2", ".11"])
        .succeeds()
        .stdout_only("0.1000\n0.1100\n");
}

/// Test that trailing zeros in the increment argument contribute to precision.
#[test]
fn test_width_decimal_scientific_notation_trailing_zeros_increment() {
    new_ucmd!()
        .args(&["-w", "1e-1", "0.0100", ".11"])
        .succeeds()
        .stdout_only("0.1000\n0.1100\n");
}

#[test]
fn test_width_negative_decimal_notation() {
    new_ucmd!()
        .args(&["-w", "-.1", ".1", ".11"])
        .succeeds()
        .stdout_only("-0.1\n00.0\n00.1\n");
}

#[test]
fn test_width_negative_scientific_notation() {
    new_ucmd!()
        .args(&["-w", "-1e-3", "1"])
        .succeeds()
        .stdout_only("-0.001\n00.999\n");
    new_ucmd!()
        .args(&["-w", "-1.e-3", "1"])
        .succeeds()
        .stdout_only("-0.001\n00.999\n");
    new_ucmd!()
        .args(&["-w", "-1.0e-4", "1"])
        .succeeds()
        .stdout_only("-0.00010\n00.99990\n");
    new_ucmd!()
        .args(&["-w", "-.1e2", "10", "100"])
        .succeeds()
        .stdout_only(
            "-010
0000
0010
0020
0030
0040
0050
0060
0070
0080
0090
0100
",
        );
    new_ucmd!()
        .args(&["-w", "-0.1e2", "10", "100"])
        .succeeds()
        .stdout_only(
            "-010
0000
0010
0020
0030
0040
0050
0060
0070
0080
0090
0100
",
        );
}

/// Test that trailing zeros in the end argument do not contribute to width.
#[test]
fn test_width_decimal_scientific_notation_trailing_zeros_end() {
    new_ucmd!()
        .args(&["-w", "1e-1", "1e-2", ".1100"])
        .succeeds()
        .stdout_only("0.10\n0.11\n");
}

#[test]
fn test_width_floats() {
    new_ucmd!()
        .args(&["-w", "9.0", "10.0"])
        .succeeds()
        .stdout_only("09.0\n10.0\n");
}

/// Test infinite sequences - these produce endless output, so we check they start correctly
/// and terminate with SIGPIPE on Unix, a write error on WASI (which reports a closed pipe as a
/// generic I/O error rather than delivering a signal), or succeed on other non-Unix platforms.
#[rstest]
#[case::neg_inf(
    &["--", "-inf", "0"],
    b"-inf\n-inf\n-inf\n"
)]
#[case::neg_infinity(
    &["--", "-infinity", "0"],
    b"-inf\n-inf\n-inf\n"
)]
#[case::inf(
    &["inf"],
    b"1\n2\n3\n"
)]
#[case::infinity(
    &["infinity"],
    b"1\n2\n3\n"
)]
#[case::inf_width(
    &["-w", "1.000", "inf", "inf"],
    b"1.000\n  inf\n  inf\n  inf\n"
)]
#[case::neg_inf_width(
    &["-w", "1.000", "-inf", "-inf"],
    b"1.000\n -inf\n -inf\n -inf\n"
)]
#[case::precision_inf(
    &["1", "1.2", "inf"],
    b"1.0\n2.2\n3.4\n"
)]
#[case::equalize_width_inf(
    &["-w", "1", "1.2", "inf"],
    b"1.0\n2.2\n3.4\n"
)]
fn test_infinite_sequence(#[case] args: &[&str], #[case] expected_start: &[u8]) {
    let result = new_ucmd!()
        .args(args)
        .run_stdout_starts_with(expected_start);
    #[cfg(not(wasi_runner))]
    {
        #[cfg(unix)]
        result.signal_name_is("PIPE");
        #[cfg(not(unix))]
        result.success();
    }
    #[cfg(wasi_runner)]
    result
        .code_is(1)
        .stderr_contains("seq: write error: I/O error");
}

#[test]
fn test_ignore_leading_whitespace() {
    new_ucmd!().arg("   1").succeeds().stdout_only("1\n");
    // like strtod, any whitespace C's isspace() accepts, '\v' included
    new_ucmd!()
        .arg("\u{b}\u{c}\r 1")
        .succeeds()
        .stdout_only("1\n");
}

#[test]
fn test_trailing_whitespace_error() {
    // In some locales, the GNU error message has curly quotes (‘)
    // instead of straight quotes ('). We just test the straight single
    // quotes.
    new_ucmd!()
        .arg("1 ")
        .fails()
        .usage_error("invalid floating point argument: '1 '");
}

#[test]
fn test_negative_zero_int_start_float_increment() {
    new_ucmd!()
        .args(&["-0", "0.1", "0.1"])
        .succeeds()
        .stdout_only("-0.0\n0.1\n");
}

#[test]
fn test_float_precision_increment() {
    new_ucmd!()
        .args(&["999", "0.1", "1000.1"])
        .succeeds()
        .stdout_only(
            "999.0
999.1
999.2
999.3
999.4
999.5
999.6
999.7
999.8
999.9
1000.0
1000.1
",
        );
}

/// Test for floating point precision issues.
#[test]
fn test_negative_increment_decimal() {
    new_ucmd!()
        .args(&["0.1", "-0.1", "-0.2"])
        .succeeds()
        .stdout_only("0.1\n0.0\n-0.1\n-0.2\n");
}

#[test]
fn test_zero_not_first() {
    new_ucmd!()
        .args(&["-w", "-0.1", "0.1", "0.1"])
        .succeeds()
        .stdout_only("-0.1\n00.0\n00.1\n");
}

#[test]
fn test_rounding_end() {
    new_ucmd!()
        .args(&["1", "-1", "0.1"])
        .succeeds()
        .stdout_only("1\n");
}

#[test]
fn test_parse_error_float() {
    new_ucmd!()
        .arg("lmnop")
        .fails()
        .usage_error("invalid floating point argument: 'lmnop'");
}

#[test]
fn test_parse_error_hex() {
    new_ucmd!()
        .arg("0xlmnop")
        .fails()
        .usage_error("invalid floating point argument: '0xlmnop'");
}

#[test]
fn test_format_option() {
    new_ucmd!()
        .args(&["-f", "%.2f", "0.0", "0.1", "0.5"])
        .succeeds()
        .stdout_only("0.00\n0.10\n0.20\n0.30\n0.40\n0.50\n");
}

#[test]
fn test_format_option_default_precision() {
    new_ucmd!()
        .args(&["-f", "%f", "0", "0.7", "2"])
        .succeeds()
        .stdout_only("0.000000\n0.700000\n1.400000\n");
}

#[test]
fn test_format_option_default_precision_short() {
    new_ucmd!()
        .args(&["-f", "%g", "0", "0.987654321", "2"])
        .succeeds()
        .stdout_only("0\n0.987654\n1.97531\n");
}

#[test]
fn test_format_option_default_precision_scientific() {
    new_ucmd!()
        .args(&["-f", "%E", "0", "0.7", "2"])
        .succeeds()
        .stdout_only("0.000000E+00\n7.000000E-01\n1.400000E+00\n");
}

#[test]
fn test_auto_precision() {
    new_ucmd!()
        .args(&["1", "0x1p-1", "2"])
        .succeeds()
        .stdout_only("1\n1.5\n2\n");
}

#[test]
fn test_undefined() {
    new_ucmd!()
        .args(&["1e-9223372036854775808"])
        .succeeds()
        .no_output();
}

#[test]
fn test_invalid_float_point_fail_properly() {
    // Note that we support arguments that are much bigger than what GNU coreutils supports.
    // Tests below use exponents larger than we support (i64)
    new_ucmd!()
        .args(&["66000e0000000000000000000000000000000000000000000000000000092233720368547758070"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '66000e0000000000000000000000000000000000000000000000000000092233720368547758070'");
    new_ucmd!()
        .args(&["-1.1e92233720368547758070"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '-1.1e92233720368547758070'");
    new_ucmd!()
        .args(&["-.1e92233720368547758070"])
        .fails()
        .no_stdout()
        .usage_error("invalid floating point argument: '-.1e92233720368547758070'");
}

#[test]
fn test_invalid_zero_increment_value() {
    new_ucmd!()
        .args(&["0", "0", "1"])
        .fails()
        .no_stdout()
        .usage_error("invalid Zero increment value: '0'");
}

#[test]
fn test_power_of_ten_display() {
    new_ucmd!()
        .args(&["-f", "%.2g", "10", "10"])
        .succeeds()
        .stdout_only("10\n");
}

#[test]
fn test_default_g_precision() {
    new_ucmd!()
        .args(&["-f", "%010g", "1e5", "1e5"])
        .succeeds()
        .stdout_only("0000100000\n");
    new_ucmd!()
        .args(&["-f", "%010g", "1e6", "1e6"])
        .succeeds()
        .stdout_only("000001e+06\n");
}

#[test]
fn test_invalid_format() {
    new_ucmd!()
        .args(&["-f", "%%g", "1"])
        .fails()
        .no_stdout()
        .stderr_contains("format '%%g' has no % directive");
    new_ucmd!()
        .args(&["-f", "%g%g", "1"])
        .fails()
        .no_stdout()
        .stderr_contains("format '%g%g' has too many % directives");
    new_ucmd!()
        .args(&["-f", "%g%", "1"])
        .fails()
        .no_stdout()
        .stderr_contains("format '%g%' has too many % directives");
    new_ucmd!()
        .args(&["-f", "%", "1"])
        .fails()
        .no_stdout()
        .stderr_contains("format '%' ends in %");
}

#[test]
fn test_format_length_modifier() {
    // GNU seq takes `L` in front of the conversion and no other length
    // modifier.
    new_ucmd!()
        .args(&["-f", "%Lg", "1", "2"])
        .succeeds()
        .stdout_only("1\n2\n");
    new_ucmd!()
        .args(&["-f", "%.2Lf", "1"])
        .succeeds()
        .stdout_only("1.00\n");
    for (format, directive) in [
        ("%lg", 'l'),
        ("%llf", 'l'),
        ("%hg", 'h'),
        ("%hhe", 'h'),
        ("%jg", 'j'),
        ("%zg", 'z'),
        ("%tg", 't'),
        ("%LLg", 'L'),
        ("%hLg", 'h'),
    ] {
        new_ucmd!()
            .args(&["-f", format, "1"])
            .fails_with_code(1)
            .stderr_only(format!(
                "seq: format '{format}' has unknown %{directive} directive\n"
            ));
    }
}

#[test]
fn test_format_unknown_directive() {
    // Like GNU seq, a directive that stops at anything but a float conversion
    // is named by the character it stops at, positional `%N$` included.
    for (format, directive) in [
        ("%d", 'd'),
        ("%5.2c", 'c'),
        ("x%sy", 's'),
        ("%2$g", '$'),
        ("%*g", '*'),
        ("%.3.3g", '.'),
        ("%5%", '%'),
        ("%Ld", 'd'),
        ("%é", 'é'),
    ] {
        new_ucmd!()
            .args(&["-f", format, "1"])
            .fails_with_code(1)
            .stderr_only(format!(
                "seq: format '{format}' has unknown %{directive} directive\n"
            ));
    }
}

#[test]
fn test_format_directive_cut_short() {
    // A directive with no conversion after its flags, width, precision or
    // `L` ends the format, so GNU says it ends in %.
    for format in ["%5", "%-", "%5.3", "x%L"] {
        new_ucmd!()
            .args(&["-f", format, "1"])
            .fails_with_code(1)
            .stderr_only(format!("seq: format '{format}' ends in %\n"));
    }
    new_ucmd!()
        .args(&["-f", "%g%5", "1"])
        .fails_with_code(1)
        .stderr_only("seq: format '%g%5' has too many % directives\n");
}

#[test]
fn test_parse_scientific_zero() {
    new_ucmd!()
        .args(&["0e15", "1"])
        .succeeds()
        .stdout_only("0\n1\n");
    new_ucmd!()
        .args(&["0.0e15", "1"])
        .succeeds()
        .stdout_only("0\n1\n");
    new_ucmd!()
        .args(&["0", "1"])
        .succeeds()
        .stdout_only("0\n1\n");
    new_ucmd!()
        .args(&["-w", "0e15", "1"])
        .succeeds()
        .stdout_only("0000000000000000\n0000000000000001\n");
    new_ucmd!()
        .args(&["-w", "0.0e15", "1"])
        .succeeds()
        .stdout_only("0000000000000000\n0000000000000001\n");
    new_ucmd!()
        .args(&["-w", "0", "1"])
        .succeeds()
        .stdout_only("0\n1\n");
}

#[test]
fn test_parse_valid_hexadecimal_float_two_args() {
    let test_cases = [
        (["0x1p-1", "2"], "0.5\n1.5\n"),
        (["0x.8p16", "32768"], "32768\n"),
        (["0xffff.4p-4", "4096"], "4095.95\n"),
        (["0xA.A9p-1", "6"], "5.33008\n"),
        (["0xa.a9p-1", "6"], "5.33008\n"),
        (["0xffffffffffp-30", "1024"], "1024\n"), // spell-checker:disable-line
        (["  0XA.A9P-1", "6"], "5.33008\n"),
        (["  0xee.", "  0xef."], "238\n239\n"),
    ];

    for (input_arguments, expected_output) in &test_cases {
        new_ucmd!()
            .args(input_arguments)
            .succeeds()
            .stdout_only(expected_output);
    }
}

#[test]
fn test_parse_valid_hexadecimal_float_three_args() {
    let test_cases = [
        (["0x3.4p-1", "0x4p-1", "4"], "1.625\n3.625\n"),
        (
            ["-0x.ep-3", "-0x.1p-3", "-0x.fp-3"],
            "-0.109375\n-0.117188\n",
        ),
    ];

    for (input_arguments, expected_output) in &test_cases {
        new_ucmd!()
            .args(input_arguments)
            .succeeds()
            .stdout_only(expected_output);
    }
}

#[test]
fn test_seq_float_precision_edge_cases() {
    // Known sequence values for verification
    new_ucmd!()
        .args(&[".64999", "1e-7", ".6499901"])
        .succeeds()
        .stdout_only("0.6499900\n0.6499901\n");

    new_ucmd!()
        .args(&["0", "0.000002", "0.000006"])
        .succeeds()
        .stdout_only("0.000000\n0.000002\n0.000004\n0.000006\n");
}

#[test]
fn test_parse_out_of_bounds_exponents() {
    // The value 1e-9223372036854775808 is used in GNU Coreutils and BigDecimal tests to verify
    // overflows and undefined behavior. Let's test the value too.
    new_ucmd!()
        .args(&["1e-9223372036854775808"])
        .succeeds()
        .stdout_only("");

    // GNU seq supports arbitrarily small exponents (and treats the value as 0).
    new_ucmd!()
        .args(&["1e-922337203685477580800000000", "1"])
        .succeeds()
        .stdout_only("0\n1\n");

    // Check we can also underflow to -0.0.
    new_ucmd!()
        .args(&["-1e-922337203685477580800000000", "1"])
        .succeeds()
        .stdout_only("-0\n1\n");
}

// A first value too close to 0 to matter behaves like 0.
#[rstest]
#[case::equal_width(&["-w", "1e-2147483648", "2"], "0\n1\n2\n")]
#[case::equal_width_negative(&["-w", "-1e-2147483648", "2"], "-0\n01\n02\n")]
#[case::equal_width_min_i64(&["-w", "1e-9223372036854775807", "2"], "0\n1\n2\n")]
#[case::default_format(&["1e-2147483648", "2"], "0\n1\n2\n")]
fn test_huge_negative_exponent(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .timeout(std::time::Duration::from_secs(5))
        .succeeds()
        .stdout_only(expected);
}

#[ignore = ""]
#[test]
fn test_parse_valid_hexadecimal_float_format_issues() {
    // These tests detect differences in the representation of floating-point values with GNU seq.
    // There are two key areas to investigate:
    //
    // 1. GNU seq uses long double (80-bit) types for values, while the current implementation
    // relies on f64 (64-bit). This can lead to differences due to varying precision. However, it's
    // likely not the primary cause, as even double (64-bit) values can differ when compared to
    // f64.
    //
    // 2. GNU seq uses the %Lg format specifier for printing (see the "get_default_format" function
    // ). It appears that Rust lacks a direct equivalent for this format. Additionally, %Lg
    // can use %f (floating) or %e (scientific) depending on the precision. There also seem to be
    // some differences in the behavior of C and Rust when displaying floating-point or scientific
    // notation, at least without additional configuration.
    //
    // It makes sense to begin by experimenting with formats and attempting to replicate
    // the printf("%Lg",...) behavior. Another area worth investigating is glibc, as reviewing its
    // code may help uncover additional corner cases or test data that could reveal more issues.

    //Test output: 0.00000000992804416455328464508056640625
    new_ucmd!()
        .args(&["0xa.a9p-30", "1"])
        .succeeds()
        .stdout_only("9.92804e-09\n1\n");
}

// GNU `seq` manual states that, when the parameters "all use a fixed point
// decimal representation", the format should be `%.pf`, where the precision
// is inferred from parameters. Else, `%g` is used.
//
// This is understandable, as translating hexadecimal precision to decimal precision
// is not straightforward or intuitive to the user. There are some exceptions though,
// if a mix of hexadecimal _integers_ and decimal floats are provided.
//
// The way precision is inferred is said to be able to "represent the output numbers
// exactly". In practice, this means that trailing zeros in first/increment number are
// considered, but not in the last number. This makes sense if we take that last number
// as a "bound", and not really part of input/output.
#[test]
fn test_precision_corner_cases() {
    // Mixed input with integer hex still uses precision in decimal float
    new_ucmd!()
        .args(&["0x1", "0.90", "3"])
        .succeeds()
        .stdout_is("1.00\n1.90\n2.80\n");

    // Mixed input with hex float reverts to %g
    new_ucmd!()
        .args(&["0x1.00", "0.90", "3"])
        .succeeds()
        .stdout_is("1\n1.9\n2.8\n");

    // Even if it's the last number.
    new_ucmd!()
        .args(&["1", "1.20", "0x3.000000"])
        .succeeds()
        .stdout_is("1\n2.2\n");

    // Otherwise, precision in last number is ignored.
    new_ucmd!()
        .args(&["1", "1.20", "3.000000"])
        .succeeds()
        .stdout_is("1.00\n2.20\n");
}

// GNU `seq` manual only makes guarantees about `-w` working if the
// provided numbers "all use a fixed point decimal representation",
// and guides the user to use `-f` for other cases.
#[test]
fn test_equalize_widths_corner_cases() {
    // Mixed input with hexadecimal does behave as expected
    new_ucmd!()
        .args(&["-w", "0x1", "5.2", "9"])
        .succeeds()
        .stdout_is("1.0\n6.2\n");

    // Confusingly, the number of integral digits in the last number is
    // used to pad the output numbers, while it is ignored for precision
    // computation.
    //
    // This problem has been reported on list here:
    // "bug#77179: seq incorrectly(?) pads output when last parameter magnitude"
    // https://lists.gnu.org/archive/html/bug-coreutils/2025-03/msg00028.html
    //
    // TODO: This case could be handled correctly, consider fixing this in
    // `uutils` implementation. Output should probably be "1.0\n6.2\n".
    new_ucmd!()
        .args(&["-w", "0x1", "5.2", "10.0000"])
        .succeeds()
        .stdout_is("01.0\n06.2\n");

    // But if we fixed the case above, we need to make sure we still pad
    // if the last number in the output requires an extra digit.
    new_ucmd!()
        .args(&["-w", "0x1", "5.2", "15.0000"])
        .succeeds()
        .stdout_is("01.0\n06.2\n11.4\n");

    // GNU `seq` bails out if any hex float is in the output.
    // Unlike the precision corner cases above, it is harder to justify
    // this behavior for hexadecimal float inputs, as it is always be
    // possible to output numbers with a fixed width.
    //
    // This problem has been reported on list here:
    // "bug#76070: Subject: seq, hexadecimal args and equal width"
    // https://lists.gnu.org/archive/html/bug-coreutils/2025-02/msg00007.html
    //
    // TODO: These cases could be handled correctly, consider fixing this in
    // `uutils` implementation.
    // If we ignore hexadecimal precision, the output should be "1.0\n6.2\n".
    new_ucmd!()
        .args(&["-w", "0x1.0000", "5.2", "10"])
        .succeeds()
        .stdout_is("1\n6.2\n");
    // The equivalent `seq -w 1.0625 1.00002 3` correctly pads the first number: "1.06250\n2.06252\n"
    new_ucmd!()
        .args(&["-w", "0x1.1", "1.00002", "3"])
        .succeeds()
        .stdout_is("1.0625\n2.06252\n");
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_failing_conversion() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-f", "%5.2c", "1", "3"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
seq: format '%5.2c' has unknown %c directive
   ╭─[ seq:1:8 ]
   │
 1 │ seq -f %5.2c 1 3
   │        ─────
   │
   │ Help: a format holds exactly one float conversion: %f, %e, %g or %a, as in -f%.3f
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_inside_a_glued_short_option() {
        // `-f%q` is split for clap, but the report echoes what was typed.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-f%q", "1", "3"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("1 │ seq -f%q 1 3"), "{stderr}");
        assert!(stderr.contains("seq:1:7"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_format_with_no_directive() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=abc", "1", "3"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("seq:1:14"), "{stderr}");
        assert!(stderr.contains("has no % directive"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["-f", "%5.2c", "1", "3"])
            .fails_with_code(1)
            .stderr_is("seq: format '%5.2c' has unknown %c directive\n");
    }
}

#[test]
fn test_format_precision_above_formatter_limit() {
    let result = new_ucmd!().args(&["-f", "%.66000f", "4", "4"]).succeeds();
    let out = result.stdout_str();
    assert_eq!(out.len(), 66_003); // "4." + 66000 zeros + newline
    assert!(out.starts_with("4."));
    assert!(out[2..].trim_end().bytes().all(|b| b == b'0'));
}

#[test]
fn test_format_zero_precision_above_formatter_limit() {
    new_ucmd!()
        .args(&["-f", "%.70000e", "0", "0"])
        .succeeds()
        .stdout_only(format!("0.{}e+00\n", "0".repeat(70000)));
}

/// The increment is never printed, so its sign and leading zeros must not widen
/// the output; only its fractional digits count (like for the other arguments).
#[rstest]
#[case::negative_increment(&["-w", "5", "-1", "3"], "5\n4\n3\n")]
#[case::negative_increment_to_zero(&["-w", "1", "-1", "0"], "1\n0\n")]
#[case::negative_increment_fractional(&["-w", "2", "-1.5", "0"], "2.0\n0.5\n")]
#[case::negative_hex_increment(&["-w", "5", "-0x1", "3"], "5\n4\n3\n")]
#[case::leading_zeros_increment(&["-w", "1", "007", "8"], "1\n8\n")]
#[case::leading_zeros_increment_negative_start(&["-w", "99", "-007", "80"], "99\n92\n85\n")]
#[case::plus_sign_increment(&["-w", "1", "+02", "5"], "1\n3\n5\n")]
#[case::wide_increment(&["-w", "1", "100", "3"], "1\n")]
#[case::scientific_increment(&["-w", "1", "1e2", "3"], "1\n")]
#[case::wide_fractional_increment(&["-w", "1", "007.5", "9"], "1.0\n8.5\n")]
#[case::fractional_increment(&["-w", "1", ".5", "2"], "1.0\n1.5\n2.0\n")]
#[case::fractional_negative_increment(&["-w", "1", "-1.5", "-3"], "01.0\n-0.5\n-2.0\n")]
#[case::fractional_increment_trailing_zero(&["-w", "1", "0.50", "2"], "1.00\n1.50\n2.00\n")]
#[case::narrow_increment_unchanged(&["-w", "10", "-3", "1"], "10\n07\n04\n01\n")]
#[case::narrow_increment_negative_range(&["-w", "-5", "-1", "-7"], "-5\n-6\n-7\n")]
#[case::sign_of_last_still_counts(&["-w", "5", "-10", "-20"], "005\n-05\n-15\n")]
#[case::zero_padded_last_still_counts(&["-w", "1", "1", "003"], "001\n002\n003\n")]
fn test_equal_width_ignores_increment_integer_width(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_only(expected);
}

#[test]
fn test_repeated_option_last_one_wins() {
    new_ucmd!()
        .args(&["-w", "-w", "8", "10"])
        .succeeds()
        .stdout_only("08\n09\n10\n");
    new_ucmd!()
        .args(&["-s", ",", "-s", ":", "3"])
        .succeeds()
        .stdout_only("1:2:3\n");
}

#[rstest]
#[case::pos_inf_down_to_pos_inf(&["inf", "-1", "inf"], "inf\n")]
#[case::neg_inf_up_to_neg_inf(&["--", "-inf", "3", "-inf"], "-inf\n")]
#[case::inf_plus_neg_inf_is_nan(&["inf", "-inf", "0"], "inf\n")]
#[ignore = "seq must stop once the value no longer changes"]
fn test_stalled_value_stops(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .timeout(std::time::Duration::from_secs(5))
        .succeeds()
        .stdout_only(expected);
}

#[cfg(unix)]
#[rstest]
#[case::comma_operands(&["0,25", "0,25", "1"], "0,25\n0,50\n0,75\n1,00\n")]
#[case::negative_comma_first(&["-,75", "1"], "-0,75\n0,25\n")]
#[case::negative_comma_increment(&["2", "-0,5", "1"], "2,0\n1,5\n1,0\n")]
#[ignore = "operands using the locale's decimal point must be accepted"]
fn test_locale_decimal_point_operands(#[case] args: &[&str], #[case] expected: &str) {
    let locale = "fr_FR.UTF-8";
    if !uutests::util::is_locale_available(locale) {
        return;
    }
    new_ucmd!()
        .args(args)
        .env("LC_ALL", locale)
        .succeeds()
        .stdout_only(expected);
}
