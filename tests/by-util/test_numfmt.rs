// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (paths) gnutest ronna quetta unitless

use rstest::rstest;
use uutests::new_ucmd;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[rstest]
// This test failed when fixing #11653.
// Add a `--` separator to ensure floats are not rounded (it matches the gnu pattern).
#[case::should_not_round_floats(&["--", "0.99", "1.01", "1.1", "1.22", ".1", "-0.1"], "0.99\n1.01\n1.1\n1.22\n0.1\n-0.1\n")]
#[case::should_preserve_trailing_zeros(&["0.1000", "10.00"], "0.1000\n10.00\n")]
#[case::from_iec_i_without_suffix_are_bytes(&["--from=iec-i", "1024"], "1024\n")]
#[case::input_from_free_arguments(&["--from=si", "1K", "1.1M", "0.1G"], "1000\n1100000\n100000000\n")]
#[case::si_to_iec(&["--from=si", "--to=iec", "15334263563K"], "14T\n")]
#[case::leading_whitespace_in_free_argument_should_imply_padding(&["--from=auto", "   1Ki"], "  1024\n")]
#[case::should_calculate_implicit_padding_per_free_argument(&["--from=auto", "   1Ki", "        2K"], "  1024\n      2000\n")]
#[case::format_implied_range_and_field(&["--from=auto", "--field", "-2,4", "1K 2K 3K 4K 5K 6K"], "1000 2000 3K 4000 5K 6K\n")]
#[case::should_succeed_if_selected_field_out_of_range(&["--from=auto", "--field", "9", "1K 2K 3K"], "1K 2K 3K\n")]
#[case::format_selected_field_range(&["--from=auto", "--field", "2-5", "1K 2K 3K 4K 5K 6K"], "1K 2000 3000 4000 5000 6K\n")]
#[case::should_succeed_if_range_out_of_bounds(&["--from=auto", "--field", "5-10", "1K 2K 3K 4K 5K 6K"], "1K 2K 3K 4K 5000 6000\n")]
#[case::to_unitless_small_values_use_display_rounding(&["--to=si", "--", "0.4", "0.5", "0.6", "1.4", "3.14", "-0.4", "-0.5", "-0.6", "-1.4"], "0\n0\n1\n1\n3\n-0\n-0\n-1\n-1\n")]
#[case::invalid_arg_number_with_ignore_returns_status_0(&["--invalid=ignore", "4Q"], "4Q\n")]
#[case::from_unit(&["--from-unit=512", "4"], "2048\n")]
#[case::to_unit(&["--to-unit=512", "2048"], "4\n")]
#[case::from_unit_with_plus_and_lowercase_k(&["--from-unit=+2k", "4"], "8000\n")]
#[case::from_unit_with_lowercase_ki(&["--from-unit=2ki", "4"], "8192\n")]
#[case::to_unit_with_leading_blanks(&["--to-unit= \t\x0B512", "2048"], "4\n")]
#[case::format(&["--format=--%f--", "50"], "--50--\n")]
#[case::format_with_separate_value(&["--format", "--%f--", "50"], "--50--\n")]
#[case::format_padding_with_prefix_and_suffix(&["--format=--%6f--", "50"], "--    50--\n")]
#[case::format_negative_padding_with_prefix_and_suffix(&["--format=--%-6f--", "50"], "--50    --\n")]
#[case::format_with_format_padding_overriding_padding_option(&["--format=%6f", "--padding=10", "1234"], "  1234\n")]
#[case::format_with_format_padding_overriding_implicit_padding(&["--format=%6f", "      1234"], "  1234\n")]
#[case::format_with_negative_format_padding_and_suffix(&["--format=%-6f", "1234 ?"], "1234   ?\n")]
#[case::format_with_zero_padding_and_padding_option(&["--format=%06f", "--padding=8", "1234"], "  001234\n")]
#[case::format_with_zero_padding_and_negative_padding_option(&["--format=%06f", "--padding=-8", "1234"], "001234  \n")]
#[case::format_with_zero_padding_and_implicit_padding(&["--format=%06f", "    1234"], "  001234\n")]
#[case::format_with_zero_padding_and_suffix(&["--format=%06f", "1234 ?"], "001234 ?\n")]
// https://github.com/uutils/coreutils/issues/11653
// GNU rejects `-9923868` as an invalid short option (leading `-9`) and
// requires `--` separator; uutils accepts it as a negative positional number.
#[case::numfmt_negative_after_double_dash_ok(&["--to=iec", "--", "-8765432"], "-8.4M\n")]
// https://github.com/uutils/coreutils/issues/11654
// uutils parses large integers through f64, losing precision past 2^53.
#[case::large_integer_precision_loss_issue_11654(&["--from=iec", "9153396227555392131"], "9153396227555392131\n")]
// https://github.com/uutils/coreutils/issues/11663
// `--from-unit` multiplication with fractional input rounds to an integer;
// GNU preserves the fractional digits.
#[case::from_unit_fractional_precision_issue_11663(&["--from=iec", "--from-unit=959", "--", "-615484.454"], "-590249591.386\n")]
// https://github.com/uutils/coreutils/issues/11664
// Zero-padded `--format` places padding zeros before the sign for negative
// numbers; GNU (and C printf) puts the sign first.
#[case::zero_pad_sign_order_issue_11664(&["--from=none", "--format=%018.2f", "--", "-9869647"], "-00000009869647.00\n")]
#[case::to_unit_prefix_selection(&["--to=iec-i", "--to-unit=885", "100000"], "113\n")]
// https://github.com/uutils/coreutils/issues/11667
// `--format='%.0f'` with `--to=<scale>` still prints one fractional digit;
// the precision specifier `.0` is ignored.
#[case::format_precision_zero_with_to_scale_issue_11667(&["--to=iec", "--format=%.0f", "5183776"], "5M\n")]
// https://github.com/uutils/coreutils/issues/11937
// numfmt: --format width accounting diverges from GNU for multi-byte --suffix
#[case::multibyte_suffix_issue11937(&["--suffix=€", "--format=%10.2f", "692"], "   692.00€\n")]
#[case::float_precision_greater_than_16bits(&["--to=iec", "--format=%.65536f", "1"], "1\n")]
#[case::float_precision_greater_than_16bits_with_suffix(&["--to=si", "--format=%.65536f", "1000000"], "1M\n")]
// https://github.com/uutils/coreutils/issues/13272
// argument following `--header` must not be interpreted as the option's value
#[case::header_detached(&["--header", "1", "2"], "1\n2\n")]
fn test_numfmt_args(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_only(expected);
}

#[rstest]
#[case::from_si(&["--from=si"], "1000\n1.1M\n0.1G", "1000\n1100000\n100000000")]
#[case::from_iec(&["--from=iec"], "1024\n1.1M\n0.1G", "1024\n1153434\n107374183")]
#[case::from_iec_i(&["--from=iec-i"], "1.1Mi\n0.1Gi", "1153434\n107374183")]
#[case::from_auto(&["--from=auto"], "1K\n1Ki", "1000\n1024")]
#[case::to_si(&["--to=si"], "1000\n1100000\n100000000", "1.0k\n1.1M\n100M")]
#[case::to_iec(&["--to=iec"], "1024\n1153434\n107374182", "1.0K\n1.2M\n103M")]
#[case::to_iec_i(&["--to=iec-i"], "1024\n1153434\n107374182", "1.0Ki\n1.2Mi\n103Mi")]
#[case::padding(&["--from=si", "--padding=8"], "1K\n1.1M\n0.1G", "    1000\n 1100000\n100000000")]
#[case::negative_padding(&["--from=si", "--padding=-8"], "1K\n1.1M\n0.1G", "1000    \n1100000 \n100000000")]
#[case::unit_separator_hyphen_leading_as_separate_arg(&["--to=si", "--unit-separator", "-"], "1000\n", "1.0-k\n")]
#[case::optional_unit_separator_on_input(&["--from=auto", "--to=si", "--unit-separator=::"], "7K\n7::K\n", "7.0::k\n7.0::k\n")]
#[case::header(&["--from=si", "--header=2"], "header\nheader2\n1K\n1.1M\n0.1G", "header\nheader2\n1000\n1100000\n100000000")]
#[case::header_default(&["--from=si", "--header"], "header\n1K\n1.1M\n0.1G", "header\n1000\n1100000\n100000000")]
#[case::normalize(&["--from=si", "--to=si"], "10000000K\n0.001K", "10G\n1")]
#[case::should_convert_only_first_number_in_line(&["--from=auto"], "1Ki 2M 3G", "1024 2M 3G")]
#[case::should_calculate_implicit_padding_per_line(&["--from=auto"], "   1Ki\n        2K", "  1024\n      2000")]
#[case::delimiter_only(&["-d", ","], "1234,56", "1234,56")]
#[case::line_is_field_with_no_delimiter(&["-d,", "--to=iec"], "123456", "121K")]
#[case::delimiter_to_si(&["-d=,", "--to=si"], "1234,56", "1.3k,56")]
#[case::delimiter_skips_leading_whitespace(&["-d=,", "--to=si"], "     \t               1234,56", "1.3k,56")]
#[case::delimiter_preserves_leading_whitespace_in_unselected_fields(&["-d=|", "--to=si"], "             1000|   2000", "1.0k|   2000")]
#[case::delimiter_from_si(&["-d=,", "--from=si"], "1.2K,56", "1200,56")]
#[case::delimiter_with_padding(&["-d=|", "--to=si", "--padding=5"], "1000|2000", " 1.0k|2000")]
#[case::delimiter_with_padding_and_fields(&["-d=|", "--to=si", "--padding=5", "--field=-"], "1000|2000", " 1.0k| 2.0k")]
#[case::suffix_is_added_if_not_supplied(&["--suffix=TEST"], "1000", "1000TEST")]
#[case::suffix_is_preserved(&["--suffix=TEST"], "1000TEST", "1000TEST")]
#[case::suffix_is_only_applied_to_selected_field(&["--suffix=TEST", "--field=2"], "1000 2000 3000", "1000 2000TEST 3000")]
#[case::transform_with_suffix_on_input(&["--suffix=b", "--to=si"], "2000b", "2.0kb")]
#[case::transform_without_suffix_on_input(&["--suffix=b", "--to=si"], "2000", "2.0kb")]
#[case::transform_with_suffix_and_delimiter(&["--suffix=b", "--to=si", "-d=|"], "1000b|2000|3000", "1.0kb|2000|3000")]
#[case::suffix_with_padding(&["--suffix=pad", "--padding=12"], "1000 2000 3000", "     1000pad 2000 3000")]
#[case::invalid_stdin_number_with_ignore_returns_status_0(&["--invalid=ignore"], "4Q", "4Q")]
fn test_numfmt_stdin(#[case] args: &[&str], #[case] input: &str, #[case] expected: &str) {
    new_ucmd!()
        .args(args)
        .pipe_in(input)
        .succeeds()
        .stdout_only(expected);
}

// A carriage return, vertical tab, form feed or no-break space does not
// separate fields: it belongs to the number, which is then invalid.
#[rstest]
#[case::carriage_return("1000\r\n")]
#[case::vertical_tab("1000\x0b\n")]
#[case::form_feed("1000\x0c\n")]
#[case::no_break_space("1000\u{a0}\n")]
fn test_only_space_and_tab_are_blanks(#[case] input: &str) {
    new_ucmd!()
        .arg("--to=si")
        .pipe_in(input)
        .fails_with_code(2)
        .no_stdout()
        .stderr_contains("invalid suffix in input");
}

#[rstest]
#[case::vertical_tab(&["--to=si", "--field=2"], "1000\x0b2000\n", "1000\x0b2000\n")]
#[case::carriage_return(&["--to=si", "--field=2"], "1000\r2000\n", "1000\r2000\n")]
#[case::ignored(&["--to=si", "--invalid=ignore"], "1000\r\n", "1000\r\n")]
fn test_other_whitespace_stays_in_the_field(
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
fn test_from_iec_i_requires_suffix() {
    new_ucmd!()
        .args(&["--from=iec-i", "10M"])
        .fails_with_code(2)
        .stderr_is("numfmt: missing 'i' suffix in input: '10M' (e.g Ki/Mi/Gi)\n");
}

#[test]
fn test_from_iec_fails_if_i_suffix() {
    new_ucmd!()
        .args(&["--from=iec", "10Mi"])
        .fails_with_code(2)
        .stderr_is("numfmt: invalid suffix in input '10Mi': 'i'\n");
}

#[test]
fn test_negative_padding_as_separate_arg() {
    // A negative padding value passed as its own argument (not attached
    // with `=`) must not be mistaken for a new, unrecognized flag.
    new_ucmd!()
        .args(&["--from=si", "--padding", "-8"])
        .pipe_in("1K\n1.1M\n0.1G")
        .succeeds()
        .stdout_is("1000    \n1100000 \n100000000");
}

#[test]
fn test_suffix_hyphen_leading_as_separate_arg() {
    // A hyphen-leading suffix value passed as its own argument (not
    // attached with `=`) must not be mistaken for a new, unrecognized
    // flag.
    new_ucmd!()
        .args(&["--suffix", "-x"])
        .pipe_in("5\n")
        .succeeds()
        .stdout_is("5-x\n");
}

#[test]
fn test_delimiter_hyphen_leading_as_separate_arg() {
    // A hyphen-leading delimiter value passed as its own argument (not
    // attached with `-d-x`/`=`) must not be mistaken for a new,
    // unrecognized flag.
    new_ucmd!()
        .args(&["-d", "-x", "--field=1"])
        .fails()
        .stderr_contains("the delimiter must be a single character");
}

#[test]
fn test_unit_size_hyphen_leading_as_separate_arg() {
    // A hyphen-leading unit size passed as its own argument must reach
    // our own validation instead of being read as an unknown flag.
    for opt in ["--from-unit", "--to-unit"] {
        new_ucmd!()
            .args(&[opt, "-1"])
            .fails()
            .stderr_contains("invalid unit size: '-1'");
    }
}

#[test]
fn test_unit_hyphen_leading_as_separate_arg() {
    // Same for the --from/--to units.
    for opt in ["--from", "--to"] {
        new_ucmd!()
            .args(&[opt, "-x"])
            .fails()
            .stderr_contains("invalid argument '-x' for '--");
    }
}

#[test]
fn test_unambiguous_abbreviations_for_from_and_to() {
    // `--from=a` is `--from=auto`, `--from=s` is `--from=si`, and
    // `--from=iec-` is `--from=iec-i`.
    new_ucmd!()
        .args(&["--from=a", "1K", "1Ki"])
        .succeeds()
        .stdout_only("1000\n1024\n");
    new_ucmd!()
        .args(&["--from=s", "1K"])
        .succeeds()
        .stdout_only("1000\n");
    new_ucmd!()
        .args(&["--from=iec-", "1Ki"])
        .succeeds()
        .stdout_only("1024\n");
    new_ucmd!()
        .args(&["--from=n", "5"])
        .succeeds()
        .stdout_only("5\n");
    // `--to` accepts the same abbreviations, except `auto`, which it never takes.
    new_ucmd!()
        .args(&["--to=s", "1000"])
        .succeeds()
        .stdout_only("1.0k\n");
    new_ucmd!()
        .args(&["--to=iec-", "1024"])
        .succeeds()
        .stdout_only("1.0Ki\n");
    // An exact value that is a prefix of another still wins: `iec`, not `iec-i`.
    new_ucmd!()
        .args(&["--from=iec", "1K"])
        .succeeds()
        .stdout_only("1024\n");
}

#[test]
fn test_unambiguous_abbreviations_for_invalid() {
    // `a` is abort, `f` is fail, `w` is warn and `i` is ignore.
    new_ucmd!()
        .args(&["--invalid=a", "4Q"])
        .fails_with_code(2)
        .stderr_only("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
    new_ucmd!()
        .args(&["--invalid=f", "4Q"])
        .fails_with_code(2)
        .stdout_is("4Q\n")
        .stderr_is("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
    new_ucmd!()
        .args(&["--invalid=w", "4Q"])
        .succeeds()
        .stdout_is("4Q\n")
        .stderr_is("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
    new_ucmd!()
        .args(&["--invalid=i", "4Q"])
        .succeeds()
        .stdout_only("4Q\n");
}

#[test]
fn test_ambiguous_abbreviations() {
    // `i` and `ie` could be `iec` or `iec-i`, and the empty string could be
    // anything, so all of them are rejected rather than guessed at.
    for (opt, value) in [
        ("--from", "i"),
        ("--from", "ie"),
        ("--from", ""),
        ("--to", "i"),
        ("--to", "ie"),
        ("--to", ""),
    ] {
        new_ucmd!()
            .args(&[&format!("{opt}={value}")])
            .fails_with_code(1)
            .stderr_is(format!(
                "numfmt: ambiguous argument '{value}' for '{opt}'\n"
            ));
    }
    // `--invalid` has no ambiguous non-empty prefix; the empty string
    // matches every mode. Clap reports `--invalid=` as a missing value,
    // as it does for `--round=`, but it is still rejected with status 1.
    new_ucmd!()
        .args(&["--invalid="])
        .fails_with_code(1)
        .stderr_contains("a value is required for '--invalid <INVALID>' but none was supplied");
}

#[test]
fn test_abbreviation_case_and_invalid_values() {
    // Abbreviations are case-sensitive, like the exact values.
    for (arg, expected) in [
        ("--from=A", "invalid argument 'A' for '--from'"),
        ("--from=auX", "invalid argument 'auX' for '--from'"),
        ("--to=a", "invalid argument 'a' for '--to'"),
        ("--to=auto", "invalid argument 'auto' for '--to'"),
        ("--invalid=A", "invalid value 'A' for '--invalid"),
        ("--invalid=ABORT", "invalid value 'ABORT' for '--invalid"),
    ] {
        new_ucmd!()
            .args(&[arg])
            .fails_with_code(1)
            .stderr_contains(expected);
    }
}

#[test]
fn test_header_error_if_non_numeric() {
    new_ucmd!()
        .args(&["--header=two"])
        .fails()
        .stderr_is("numfmt: invalid header value 'two'\n");
}

#[test]
fn test_header_error_if_0() {
    new_ucmd!()
        .args(&["--header=0"])
        .fails()
        .stderr_is("numfmt: invalid header value '0'\n");
}

#[test]
fn test_header_error_if_negative() {
    new_ucmd!()
        .args(&["--header=-3"])
        .fails()
        .stderr_is("numfmt: invalid header value '-3'\n");
}

#[test]
fn test_reject_leading_plus_and_scientific_notation() {
    // GNU numfmt rejects a leading '+' as an invalid number and rejects scientific
    // notation as an invalid suffix; Rust's parsers accept both, so guard against it.
    for input in ["+5", "+5K", "+1e-3"] {
        new_ucmd!()
            .arg("--from=auto")
            .pipe_in(format!("{input}\n"))
            .fails_with_code(2)
            .stderr_is(format!("numfmt: invalid number: '{input}'\n"));
    }
    for input in ["1e-3", "1e+3", "5e-5", "1.0e-2", "-1e-5"] {
        new_ucmd!()
            .arg("--from=auto")
            .pipe_in(format!("{input}\n"))
            .fails_with_code(2)
            .stderr_is(format!("numfmt: invalid suffix in input: '{input}'\n"));
    }
}

#[test]
fn test_negative() {
    new_ucmd!()
        .args(&["--from=si"])
        .pipe_in("-1000\n-1.1M\n-0.1G")
        .succeeds()
        .stdout_is("-1000\n-1100000\n-100000000");
    new_ucmd!()
        .args(&["--to=iec-i"])
        .pipe_in("-1024\n-1153434\n-107374182")
        .succeeds()
        .stdout_is("-1.0Ki\n-1.2Mi\n-103Mi");
}

#[test]
fn test_negative_zero() {
    new_ucmd!()
        .pipe_in("-0\n-0.0")
        .succeeds()
        .stdout_is("0\n0.0");
}

// A negative number that rounds to zero prints an unsigned zero.
#[rstest]
#[case::round_up_format_precision(&["--round=up", "--format=%.0f", "--", "-0.3"], "0\n")]
#[case::to_unit_round_nearest(&["--to-unit=10", "--round=nearest", "--", "-3"], "0\n")]
#[case::zero_padded(&["--round=up", "--format=%05.0f", "--", "-0.3"], "00000\n")]
#[case::fractional_precision(&["--round=nearest", "--format=%.1f", "--", "-0.04"], "0.0\n")]
fn test_negative_number_rounded_to_zero(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!().args(args).succeeds().stdout_only(expected);
}

#[test]
fn test_no_op() {
    new_ucmd!()
        .pipe_in("1024\n1234567")
        .succeeds()
        .stdout_is("1024\n1234567");
}

#[test]
fn test_should_report_invalid_empty_number_on_empty_stdin() {
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("\n")
        .fails()
        .stderr_is("numfmt: invalid number: ''\n");
}

#[test]
fn test_should_report_invalid_empty_number_on_blank_stdin() {
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("  \t  \n")
        .fails()
        .stderr_is("numfmt: invalid number: ''\n");
}

#[test]
fn test_suffixes() {
    let valid_suffixes = ['K', 'M', 'G', 'T', 'P', 'E', 'Z', 'Y', 'R', 'Q', 'k'];

    for c in ('A'..='Z').chain('a'..='z') {
        let args = ["--from=si", "--to=si", &format!("1{c}")];

        if valid_suffixes.contains(&c) {
            let s = if c == 'K' { 'k' } else { c };
            new_ucmd!()
                .args(&args)
                .succeeds()
                .stdout_only(format!("1.0{s}\n"));
        } else {
            new_ucmd!()
                .args(&args)
                .fails_with_code(2)
                .stderr_only(format!("numfmt: invalid suffix in input: '1{c}'\n"));
        }
    }
}

#[test]
fn test_invalid_following_valid_suffix() {
    let valid_suffixes = ['K', 'M', 'G', 'T', 'P', 'E', 'Z', 'Y', 'R', 'Q', 'k'];

    for valid_suffix in valid_suffixes {
        for c in ('A'..='Z').chain('a'..='z') {
            let args = ["--from=si", "--to=si", &format!("1{valid_suffix}{c}")];

            new_ucmd!()
                .args(&args)
                .fails_with_code(2)
                .stderr_only(format!(
                    "numfmt: invalid suffix in input '1{valid_suffix}{c}': '{c}'\n"
                ));
        }
    }
}

#[test]
fn test_long_invalid_suffix() {
    let args = ["--from=si", "--to=si", "1500VVVVVVVV"];

    new_ucmd!()
        .args(&args)
        .fails_with_code(2)
        .stderr_only("numfmt: invalid suffix in input: '1500VVVVVVVV'\n");
}

#[test]
fn test_should_report_invalid_suffix_on_nan() {
    // GNU numfmt reports this one as "invalid number"
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("NaN")
        .fails()
        .stderr_is("numfmt: invalid number: 'NaN'\n");
}

#[test]
fn test_should_report_invalid_number_with_interior_junk() {
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("1x0K")
        .fails()
        .stderr_is("numfmt: invalid suffix in input: '1x0K'\n");
}

#[test]
fn test_should_report_invalid_number_with_sign_after_decimal() {
    new_ucmd!()
        .args(&["--", "-0.-1"])
        .fails_with_code(2)
        .stderr_is("numfmt: invalid number: '-0.-1'\n");
}

#[test]
fn test_should_skip_leading_space_from_stdin() {
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in(" 2Ki")
        .succeeds()
        .stdout_is("2048");

    // multi-line
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("\t1Ki\n  2K")
        .succeeds()
        .stdout_is("1024\n2000");
}

#[test]
fn test_leading_whitespace_should_imply_padding() {
    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("   1K")
        .succeeds()
        .stdout_is(" 1000");

    new_ucmd!()
        .args(&["--from=auto"])
        .pipe_in("    202Ki")
        .succeeds()
        .stdout_is("   206848");
}

#[test]
fn test_rounding_past_top_suffix() {
    new_ucmd!()
        .args(&["--to=si", "999500000000000000000000000000000"])
        .fails_with_code(2)
        .stderr_only("numfmt: Number is too big and unsupported\n");
    new_ucmd!()
        .args(&["--to=iec", "999500000000000000000000000000000"])
        .succeeds()
        .stdout_only("789Q\n");
    new_ucmd!()
        .args(&[
            "--to=si",
            "--round=down",
            "999500000000000000000000000000000",
        ])
        .succeeds()
        .stdout_only("999Q\n");
}

#[test]
fn test_to_si_should_truncate_output() {
    new_ucmd!()
        .args(&["--to=si"])
        .pipe_in_fixture("gnutest_si_input.txt")
        .succeeds()
        .stdout_is_fixture("gnutest_si_result.txt");
}

#[test]
fn test_to_iec_should_truncate_output() {
    new_ucmd!()
        .args(&["--to=iec"])
        .pipe_in_fixture("gnutest_iec_input.txt")
        .succeeds()
        .stdout_is_fixture("gnutest_iec_result.txt");
}

#[test]
fn test_to_iec_i_should_truncate_output() {
    new_ucmd!()
        .args(&["--to=iec-i"])
        .pipe_in_fixture("gnutest_iec_input.txt")
        .succeeds()
        .stdout_is_fixture("gnutest_iec-i_result.txt");
}

#[test]
fn test_format_selected_field() {
    new_ucmd!()
        .args(&["--from=auto", "--field", "3", "1K 2K 3K"])
        .succeeds()
        .stdout_only("1K 2K 3000\n");
    new_ucmd!()
        .args(&["--from=auto", "--field", "2", "1K 2K 3K"])
        .succeeds()
        .stdout_only("1K 2000 3K\n");
}

#[test]
fn test_field_with_multibyte_whitespace_separator() {
    // A multibyte Unicode whitespace separator (U+3000) before a selected field
    // is normalized to a single space rather than sliced mid-character.
    new_ucmd!()
        .args(&["--field", "2", "1　2"])
        .succeeds()
        .stdout_only("1 2\n");

    new_ucmd!()
        .args(&["--from=auto", "--field", "2"])
        .pipe_in("1K\u{3000}2K\n")
        .succeeds()
        .stdout_only("1K 2000\n");
}

// https://github.com/uutils/coreutils/issues/15552
#[test]
fn test_first_blank_between_fields_is_written_as_space_issue15552() {
    // The first blank after a field is written as a space, the others as they are.
    for (args, input, expected) in [
        (&[][..], "1\t2\n", "1 2\n"),
        (&[], "1\t2\t3\n", "1 2 3\n"),
        (&[], "1\t\t2\n", "1 \t2\n"),
        (&[], "1 \t2\n", "1 \t2\n"),
        (&[], "1\t2\t\n", "1 2 \n"),
        (&["--to=si"], "1000\t2\n", "1.0k 2\n"),
        (&["--field=2", "--to=si"], "1000\t2000\n", "1000 2.0k\n"),
        (&["--field=-", "--to=si"], "1000\t2000\n", "1.0k 2.0k\n"),
        // blanks before the first field are kept
        (&[], "  1\t 2000\n", "  1  2000\n"),
        (&["--field=2"], "\t1\t2\n", "\t1 2\n"),
        // an invalid line is echoed with the same blanks
        (&["--invalid=ignore"], "a\tb\n", "a b\n"),
        (&["--invalid=ignore"], "a\t\tb\n", "a \tb\n"),
        // an explicit delimiter leaves the input alone
        (&["-d\t"], "1\t2\n", "1\t2\n"),
        (&["-d\t", "--invalid=ignore"], "a\t\tb\n", "a\t\tb\n"),
    ] {
        new_ucmd!()
            .args(args)
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }

    new_ucmd!()
        .args(&["--invalid=warn"])
        .pipe_in("a\tb\n")
        .succeeds()
        .stdout_is("a b\n")
        .stderr_is("numfmt: invalid number: 'a'\n");
}

#[test]
fn test_format_selected_fields() {
    new_ucmd!()
        .args(&["--from=auto", "--field", "1,4,3", "1K 2K 3K 4K 5K 6K"])
        .succeeds()
        .stdout_only("1000 2K 3000 4000 5K 6K\n");

    new_ucmd!()
        .args(&["--from=auto", "--field", "1,4 3", "1K 2K 3K 4K 5K 6K"])
        .succeeds()
        .stdout_only("1000 2K 3000 4000 5K 6K\n");

    new_ucmd!()
        .args(&["--from=auto", "--field", "1,4\t3", "1K 2K 3K 4K 5K 6K"])
        .succeeds()
        .stdout_only("1000 2K 3000 4000 5K 6K\n");
}

#[test]
fn test_format_all_fields() {
    let all_fields_patterns = vec!["-", "-,3", "3,-", "1,-,3", "- 3"];

    for pattern in all_fields_patterns {
        new_ucmd!()
            .args(&["--from=auto", "--field", pattern, "1K 2K 3K 4K 5K 6K"])
            .succeeds()
            .stdout_only("1000 2000 3000 4000 5000 6000\n");
    }
}

#[test]
fn test_implied_initial_field_value() {
    new_ucmd!()
        .args(&["--from=auto", "--field", "-2", "1K 2K 3K"])
        .succeeds()
        .stdout_only("1000 2000 3K\n");

    // same as above but with the equal sign
    new_ucmd!()
        .args(&["--from=auto", "--field=-2", "1K 2K 3K"])
        .succeeds()
        .stdout_only("1000 2000 3K\n");
}

#[test]
fn test_field_df_example() {
    // df -B1 | numfmt --header --field 2-4 --to=si
    new_ucmd!()
        .args(&["--header", "--field", "2-4", "--to=si"])
        .pipe_in_fixture("df_input.txt")
        .succeeds()
        .stdout_is_fixture("df_expected.txt");
}

#[test]
fn test_delimiter_must_not_be_empty() {
    new_ucmd!().args(&["-d"]).fails();
}

#[test]
fn test_delimiter_must_not_be_more_than_one_character() {
    new_ucmd!()
        .args(&["--delimiter", "sad"])
        .fails()
        .stderr_is("numfmt: the delimiter must be a single character\n");
}

#[test]
fn test_delimiter_overrides_whitespace_separator() {
    new_ucmd!()
        .args(&["-d,"])
        .pipe_in("1 234,56")
        .fails()
        .stderr_is("numfmt: invalid suffix in input: '1 234'\n");
}

#[test]
fn test_round() {
    for (method, exp) in [
        ("from-zero", ["9.1k", "-9.1k", "9.1k", "-9.1k"]),
        ("from-zer", ["9.1k", "-9.1k", "9.1k", "-9.1k"]),
        ("f", ["9.1k", "-9.1k", "9.1k", "-9.1k"]),
        ("towards-zero", ["9.0k", "-9.0k", "9.0k", "-9.0k"]),
        ("up", ["9.1k", "-9.0k", "9.1k", "-9.0k"]),
        ("down", ["9.0k", "-9.1k", "9.0k", "-9.1k"]),
        ("nearest", ["9.0k", "-9.0k", "9.1k", "-9.1k"]),
        ("near", ["9.0k", "-9.0k", "9.1k", "-9.1k"]),
        ("n", ["9.0k", "-9.0k", "9.1k", "-9.1k"]),
    ] {
        new_ucmd!()
            .args(&[
                "--to=si",
                &format!("--round={method}"),
                "--",
                "9001",
                "-9001",
                "9099",
                "-9099",
            ])
            .succeeds()
            .stdout_only(exp.join("\n") + "\n");
    }
}

#[test]
fn test_round_with_to_unit() {
    for (method, exp) in [
        ("from-zero", ["6", "-6", "5.9", "-5.9", "5.86", "-5.86"]),
        ("towards-zero", ["5", "-5", "5.8", "-5.8", "5.85", "-5.85"]),
        ("up", ["6", "-5", "5.9", "-5.8", "5.86", "-5.85"]),
        ("down", ["5", "-6", "5.8", "-5.9", "5.85", "-5.86"]),
        ("nearest", ["6", "-6", "5.9", "-5.9", "5.86", "-5.86"]),
    ] {
        new_ucmd!()
            .args(&[
                "--to-unit=1024",
                &format!("--round={method}"),
                "--",
                "6000",
                "-6000",
                "6000.0",
                "-6000.0",
                "6000.00",
                "-6000.00",
            ])
            .succeeds()
            .stdout_only(exp.join("\n") + "\n");
    }
}

#[test]
fn test_round_without_suffix() {
    // A value printed without a suffix is rounded with the method too, and
    // the suffix is only added if the rounded value needs one.
    for (method, exp) in [
        ("from-zero", ["13", "-13", "1.0k", "1.0K"]),
        ("towards-zero", ["12", "-12", "999", "1023"]),
        ("up", ["13", "-12", "1.0k", "1.0K"]),
        ("down", ["12", "-13", "999", "1023"]),
        ("nearest", ["12", "-12", "1.0k", "1.0K"]),
    ] {
        let round = format!("--round={method}");
        new_ucmd!()
            .args(&["--to=si", &round, "--", "12.1", "-12.1", "999.9"])
            .succeeds()
            .stdout_only(exp[..3].join("\n") + "\n");
        new_ucmd!()
            .args(&["--to=iec", &round, "1023.9"])
            .succeeds()
            .stdout_only(format!("{}\n", exp[3]));
    }

    // Below 10 the value is first rounded to one decimal, ties to even, and
    // then with the method, as GNU does: 9.95 gives 10 even when rounding
    // down.
    for (method, exp) in [
        ("from-zero", "2\n2\n10\n"),
        ("towards-zero", "1\n2\n10\n"),
        ("up", "2\n2\n10\n"),
        ("down", "1\n2\n10\n"),
        ("nearest", "2\n2\n10\n"),
    ] {
        new_ucmd!()
            .args(&["--to=si", &format!("--round={method}")])
            .args(&["--", "1.45", "2.5", "9.95"])
            .succeeds()
            .stdout_only(exp);
    }

    // With a `--format` precision, the value is rounded to an integer first.
    for (method, exp) in [
        ("from-zero", "13.0\n-13.0\n1.0k\n2.0\n"),
        ("towards-zero", "12.0\n-12.0\n999.0\n1.0\n"),
        ("up", "13.0\n-12.0\n1.0k\n2.0\n"),
        ("down", "12.0\n-13.0\n999.0\n1.0\n"),
        ("nearest", "12.0\n-12.0\n1.0k\n1.0\n"),
    ] {
        new_ucmd!()
            .args(&["--to=si", "--format=%.1f", &format!("--round={method}")])
            .args(&["--", "12.1", "-12.1", "999.9", "1.44"])
            .succeeds()
            .stdout_only(exp);
    }
}

#[test]
fn test_to_unit_with_unitless_small_value_uses_display_rounding() {
    new_ucmd!()
        .args(&["--to=iec", "--to-unit=689", "701"])
        .succeeds()
        .stdout_only("1\n");

    new_ucmd!()
        .args(&["--to=si", "--to-unit=689", "701"])
        .succeeds()
        .stdout_only("1\n");

    new_ucmd!()
        .args(&["--to=none", "--to-unit=689", "701"])
        .succeeds()
        .stdout_only("2\n");
}

#[test]
fn test_invalid_stdin_number_returns_status_2() {
    new_ucmd!().pipe_in("hello").fails_with_code(2);
}

#[test]
fn test_invalid_stdin_number_in_middle_of_input() {
    new_ucmd!()
        .pipe_in("100\nhello\n200")
        .ignore_stdin_write_error()
        .fails_with_code(2)
        .stdout_is("100\n");
}

#[test]
fn test_invalid_stdin_number_with_warn_returns_status_0() {
    new_ucmd!()
        .args(&["--invalid=warn"])
        .pipe_in("4Q")
        .succeeds()
        .stdout_is("4Q")
        .stderr_is("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
}

#[test]
fn test_invalid_stdin_number_with_abort_returns_status_2() {
    new_ucmd!()
        .args(&["--invalid=abort"])
        .pipe_in("4Q")
        .fails_with_code(2)
        .stderr_only("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
}

#[test]
fn test_invalid_stdin_number_with_fail_returns_status_2() {
    new_ucmd!()
        .args(&["--invalid=fail"])
        .pipe_in("4Q")
        .fails_with_code(2)
        .stdout_is("4Q")
        .stderr_is("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
}

#[test]
fn test_invalid_arg_number_with_warn_returns_status_0() {
    new_ucmd!()
        .args(&["--invalid=warn", "4Q"])
        .succeeds()
        .stdout_is("4Q\n")
        .stderr_is("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
}

#[test]
fn test_invalid_arg_number_with_abort_returns_status_2() {
    new_ucmd!()
        .args(&["--invalid=abort", "4Q"])
        .fails_with_code(2)
        .stderr_only("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
}

#[test]
fn test_invalid_arg_number_with_fail_returns_status_2() {
    new_ucmd!()
        .args(&["--invalid=fail", "4Q"])
        .fails_with_code(2)
        .stdout_is("4Q\n")
        .stderr_is("numfmt: rejecting suffix in input: '4Q' (consider using --from)\n");
}

#[test]
fn test_invalid_argument_returns_status_1() {
    new_ucmd!()
        .args(&["--header=hello"])
        .pipe_in("53478")
        .ignore_stdin_write_error()
        .fails_with_code(1);
}

#[test]
fn test_invalid_padding_value() {
    let padding_values = vec!["A", "0"];

    for padding_value in padding_values {
        new_ucmd!()
            .arg(format!("--padding={padding_value}"))
            .arg("5")
            .fails_with_code(1)
            .stderr_contains(format!("invalid padding value '{padding_value}'"));
    }
}

#[test]
fn test_invalid_unit_size() {
    let commands = vec!["from", "to"];
    let invalid_sizes = vec![
        "A",
        "0",
        "",
        "+K",
        " K",
        "++5",
        "18446744073709551616",
        "18446744073709551615K",
        "18014398509481984Ki",
    ];

    for command in commands {
        for invalid_size in &invalid_sizes {
            new_ucmd!()
                .arg(format!("--{command}-unit={invalid_size}"))
                .fails_with_code(1)
                .stderr_contains(format!("invalid unit size: '{invalid_size}'"));
        }
    }
}

#[test]
fn test_valid_but_forbidden_suffix() {
    let numbers = vec!["12K", "12Ki"];

    for number in numbers {
        new_ucmd!()
            .arg(number)
            .fails_with_code(2)
            .stderr_contains(format!(
                "rejecting suffix in input: '{number}' (consider using --from)"
            ));
    }
}

#[test]
fn test_format_with_zero_padding() {
    let formats = vec!["%06f", "%0 6f"];

    for format in formats {
        new_ucmd!()
            .args(&[format!("--format={format}"), String::from("1234")])
            .succeeds()
            .stdout_is("001234\n");
    }
}

// GNU zero-pads the number only: "Optional zero (%010f) width will zero pad
// the number". The unit from --to and the --suffix text stay outside the width.
#[test]
fn test_format_with_zero_padding_excludes_unit_suffix() {
    let cases = [
        (vec!["--format=%05.1f", "--to=si", "1234567"], "001.3M"),
        (vec!["--format=%06.1f", "--to=si", "1234"], "0001.3k"),
        (
            vec!["--format=%08.1f", "--to=iec-i", "1234567"],
            "000001.2Mi",
        ),
        (
            vec!["--format=%08.1f", "--to=si", "--", "-1234567"],
            "-00001.3M",
        ),
        (vec!["--format=%03.1f", "--to=si", "1234567"], "1.3M"),
        (
            vec!["--format=%05.1f", "--to=si", "--suffix=B", "1234567"],
            "001.3MB",
        ),
        (vec!["--format=%05.1f", "--suffix=B", "1.5"], "001.5B"),
        (
            vec!["--format=%08.1f", "--to=si", "--padding=12", "1234567"],
            "   000001.3M",
        ),
    ];

    for (args, expected) in cases {
        new_ucmd!()
            .args(&args)
            .succeeds()
            .stdout_only(format!("{expected}\n"));
    }
}

#[test]
fn test_format_with_precision() {
    let values = vec![("0.99", "1.0"), ("1", "1.0"), ("1.01", "1.1")];

    for (input, expected) in values {
        new_ucmd!()
            .args(&["--format=%.1f", input])
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }

    let values = vec![("0.99", "0.99"), ("1", "1.00"), ("1.01", "1.01")];

    for (input, expected) in values {
        new_ucmd!()
            .args(&["--format=%.2f", input])
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }
}

#[test]
fn test_format_with_precision_and_down_rounding() {
    let values = vec![("0.99", "0.9"), ("1", "1.0"), ("1.01", "1.0")];

    for (input, expected) in values {
        new_ucmd!()
            .args(&["--format=%.1f", input, "--round=down"])
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }
}

#[test]
fn test_format_with_precision_and_to_arg() {
    let values = vec![("%.1f", "10.0G"), ("%.4f", "9.9913G")];

    for (format, expected) in values {
        new_ucmd!()
            .args(&[
                format!("--format={format}"),
                "9991239123".to_string(),
                "--to=si".to_string(),
            ])
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }
}

#[test]
fn test_format_with_precision_and_unitless_to_arg() {
    new_ucmd!()
        .args(&["--to=si", "--format=%.1f", "3.14"])
        .succeeds()
        .stdout_is("4.0\n");

    new_ucmd!()
        .args(&["--to=si", "--format=%.1f", "--round=down", "3.14"])
        .succeeds()
        .stdout_is("3.0\n");
}

#[test]
fn test_format_preserve_trailing_zeros_if_no_precision_is_specified() {
    let values = vec!["10.0", "0.0100"];

    for value in values {
        new_ucmd!()
            .args(&["--format=%f", value])
            .succeeds()
            .stdout_is(format!("{value}\n"));
    }
}

#[test]
fn test_format_without_percentage_directive() {
    let invalid_formats = vec!["", "hello"];

    for invalid_format in invalid_formats {
        new_ucmd!()
            .arg(format!("--format={invalid_format}"))
            .fails_with_code(1)
            .stderr_contains(format!("format '{invalid_format}' has no % directive"));
    }
}

#[test]
fn test_format_with_percentage_directive_at_end() {
    let invalid_format = "hello%";

    new_ucmd!()
        .arg(format!("--format={invalid_format}"))
        .fails_with_code(1)
        .stderr_contains(format!("format '{invalid_format}' ends in %"));
}

#[test]
fn test_format_with_too_many_percentage_directives() {
    let invalid_format = "%f %f";

    new_ucmd!()
        .arg(format!("--format={invalid_format}"))
        .fails_with_code(1)
        .stderr_contains(format!(
            "format '{invalid_format}' has too many % directives"
        ));
}

#[test]
fn test_format_with_invalid_format() {
    let invalid_formats = vec!["%d", "% -43 f"];

    for invalid_format in invalid_formats {
        new_ucmd!()
            .arg(format!("--format={invalid_format}"))
            .fails_with_code(1)
            .stderr_contains(format!(
                "invalid format '{invalid_format}', directive must be %[0]['][-][N][.][N]f"
            ));
    }
}

#[test]
fn test_format_with_width_overflow() {
    let invalid_format = "%18446744073709551616f";
    new_ucmd!()
        .arg(format!("--format={invalid_format}"))
        .fails_with_code(1)
        .stderr_contains(format!(
            "invalid format '{invalid_format}' (width overflow)"
        ));
}

#[test]
fn test_format_with_invalid_precision() {
    let invalid_formats = vec!["%.-1f", "%.+1f", "%. 1f", "%.18446744073709551616f"];

    for invalid_format in invalid_formats {
        new_ucmd!()
            .arg(format!("--format={invalid_format}"))
            .fails_with_code(1)
            .stderr_contains(format!("invalid precision in format '{invalid_format}'"));
    }
}

#[test]
fn test_format_error_escapes_special_characters() {
    // A control character in --format used to be written to stderr verbatim,
    // which split the error across lines or moved the cursor. Each error that
    // quotes the format is covered here.
    let cases = [
        ("ab\ncd", r"format 'ab\ncd' has no % directive"),
        ("a\nb%", r"format 'a\nb%' ends in %"),
        ("a\nb%f%", r"format 'a\nb%f%' has too many % directives"),
        ("a\tb%f%", r"format 'a\tb%f%' has too many % directives"),
        ("a\\b%f%", r"format 'a\\b%f%' has too many % directives"),
        ("a'b%f%", r"format 'a\'b%f%' has too many % directives"),
        // A space is printable and must stay a space, not become "\ ".
        ("a b%f%", r"format 'a b%f%' has too many % directives"),
        (
            "a\nb%q",
            r"invalid format 'a\nb%q', directive must be %[0]['][-][N][.][N]f",
        ),
        (
            "a\nb%99999999999999999999f",
            r"invalid format 'a\nb%99999999999999999999f' (width overflow)",
        ),
        ("a\nb%.-f", r"invalid precision in format 'a\nb%.-f'"),
    ];

    for (invalid_format, expected) in cases {
        new_ucmd!()
            .arg(format!("--format={invalid_format}"))
            .fails_with_code(1)
            .stderr_contains(expected);
    }
}

#[test]
fn test_format_grouping_conflicts_with_to_option() {
    new_ucmd!()
        .args(&["--format=%'f", "--to=si"])
        .fails_with_code(1)
        .stderr_contains("grouping cannot be combined with --to");
}

#[test]
fn test_grouping_conflicts_with_format_option() {
    new_ucmd!()
        .args(&["--format=%f", "--grouping"])
        .fails_with_code(1)
        .stderr_contains("--grouping cannot be combined with --format");
}

#[test]
fn test_zero_terminated_command_line_args() {
    new_ucmd!()
        .args(&["--zero-terminated", "--to=si", "1000"])
        .succeeds()
        .stdout_is("1.0k\x00");

    new_ucmd!()
        .args(&["-z", "--to=si", "1000"])
        .succeeds()
        .stdout_is("1.0k\x00");

    new_ucmd!()
        .args(&["-z", "--to=si", "1000", "2000"])
        .succeeds()
        .stdout_is("1.0k\x002.0k\x00");
}

#[test]
fn test_zero_terminated_input() {
    let values = vec![
        ("1000", "1.0k"),
        ("1000\x00", "1.0k\x00"),
        ("1000\x002000\x00", "1.0k\x002.0k\x00"),
    ];

    for (input, expected) in values {
        new_ucmd!()
            .args(&["-z", "--to=si"])
            .pipe_in(input)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_zero_terminated_embedded_newline() {
    new_ucmd!()
        .args(&["-z", "--from=si", "--field=-"])
        .pipe_in("1K\n2K\x003K\n4K\x00")
        .succeeds()
        // Newlines get replaced by a single space
        .stdout_is("1000 2000\x003000 4000\x00");
}

#[test]
fn test_zero_terminated_initial_newline() {
    for (args, input, expected) in [
        // kept before a field that is not converted
        (&["--field=2"][..], "\n1\n2\x00", "\n1 2\x00"),
        (&["--field=2"], "\n\n1 2\x00", "\n\n1 2\x00"),
        (&["--field=2"], "\nabc\n2\x00", "\nabc 2\x00"),
        (&["--field=2", "--to=si"], "\n1\n2\x00", "\n1 2\x00"),
        // kept in a line that is echoed because it is invalid
        (&["--invalid=ignore"], "\nabc\x00", "\nabc\x00"),
        // padding before a converted field
        (&["--to=si"], "\n1000\x00", " 1.0k\x00"),
    ] {
        new_ucmd!()
            .arg("-z")
            .args(args)
            .pipe_in(input)
            .succeeds()
            .stdout_only(expected);
    }
}

#[cfg(unix)]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_non_utf8_delimiter() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    // Single-byte non-UTF8 (0xFF) and multi-byte (0xA2E3, e.g. GB18030)
    for delim in [&[0xFFu8][..], &[0xA2, 0xE3]] {
        let input: Vec<u8> = [b"1", delim, b"2K"].concat();
        let expected: Vec<u8> = [b"1", delim, b"2000\n"].concat();
        new_ucmd!()
            .args(&["--from=si", "--field=2", "-d"])
            .arg(OsStr::from_bytes(delim))
            .arg(OsStr::from_bytes(&input))
            .succeeds()
            .stdout_is_bytes(expected);
    }
}

#[test]
fn test_unit_separator() {
    for (args, expected) in [
        (&["--to=si", "--unit-separator= ", "1000"][..], "1.0 k\n"),
        (&["--to=iec", "--unit-separator= ", "1024"], "1.0 K\n"),
        (&["--to=iec-i", "--unit-separator= ", "2048"], "2.0 Ki\n"),
        (&["--to=si", "--unit-separator=__", "1000"], "1.0__k\n"),
        (&["--to=si", "--unit-separator= ", "500"], "500\n"), // no unit = no separator
    ] {
        new_ucmd!().args(args).succeeds().stdout_only(expected);
    }
}

#[test]
fn test_unit_separator_does_not_shift_fields() {
    // "R" is a valid suffix, but it is a field of its own, not the unit of "42"
    new_ucmd!()
        .args(&[
            "--field=3",
            "--from-unit=1024",
            "--to=iec-i",
            "--unit-separator= ",
        ])
        .pipe_in("41 S 8192 2048\n42 R 8192 2048\n")
        .succeeds()
        .stdout_only("41 S 8.0 Mi 2048\n42 R 8.0 Mi 2048\n");
}

#[test]
fn test_debug_warnings() {
    new_ucmd!()
        .args(&["--debug", "4096"])
        .succeeds()
        .stdout_is("4096\n")
        .stderr_is("numfmt: no conversion option specified\n");

    new_ucmd!()
        .args(&["--debug", "--padding=10", "4096"])
        .succeeds()
        .stdout_only("      4096\n");

    new_ucmd!()
        .args(&["--debug", "--header", "--to=iec", "4096"])
        .succeeds()
        .stdout_is("4.0K\n")
        .stderr_is("numfmt: --header ignored with command-line input\n");

    new_ucmd!()
        .env("LC_ALL", "C")
        .args(&["--debug", "--grouping", "--from=si", "4.0K"])
        .succeeds()
        .stdout_is("4000\n")
        .stderr_is("numfmt: grouping has no effect in this locale\n");
}

#[test]
fn test_debug_reports_failed_conversions_summary() {
    new_ucmd!()
        .args(&[
            "--invalid=fail",
            "--debug",
            "--to=si",
            "1000",
            "Foo",
            "3000",
        ])
        .fails_with_code(2)
        .stdout_is("1.0k\nFoo\n3.0k\n")
        .stderr_is(
            "numfmt: invalid number: 'Foo'\nnumfmt: failed to convert some of the input numbers\n",
        );
}

#[test]
fn test_invalid_fail_with_fields_does_not_duplicate_output() {
    new_ucmd!()
        .args(&["--invalid=fail", "--field=2", "--from=si", "--to=iec"])
        .pipe_in("A 1K x\nB Foo y\nC 3G z\n")
        .fails_with_code(2)
        .stdout_is("A 1000 x\nB Foo y\nC 2.8G z\n")
        .stderr_is("numfmt: invalid number: 'Foo'\n");
}

#[test]
fn test_invalid_field_does_not_stop_the_line() {
    // Each invalid field is reported and written as it is, and the fields
    // around it are still converted.
    new_ucmd!()
        .args(&["--invalid=fail", "--to=si", "--field=-"])
        .pipe_in("x 1000 y 2000\n")
        .fails_with_code(2)
        .stdout_is("x 1.0k y 2.0k\n")
        .stderr_is("numfmt: invalid number: 'x'\nnumfmt: invalid number: 'y'\n");

    new_ucmd!()
        .args(&["--invalid=warn", "--to=si", "--field=-", "-d:"])
        .pipe_in("x:1000:y\n")
        .succeeds()
        .stdout_is("x:1.0k:y\n")
        .stderr_is("numfmt: invalid number: 'x'\nnumfmt: invalid number: 'y'\n");

    new_ucmd!()
        .args(&["--invalid=ignore", "--to=si", "--field=-"])
        .pipe_in("   x    1000\n")
        .succeeds()
        .stdout_only("   x    1.0k\n");
}

#[test]
fn test_abort_with_fields_preserves_partial_output() {
    new_ucmd!()
        .args(&["--field=3", "--from=auto", "Hello 40M World 90G"])
        .fails_with_code(2)
        .stdout_is("Hello 40M ")
        .stderr_is("numfmt: invalid number: 'World'\n");
}

#[test]
fn test_rejects_malformed_number_forms() {
    new_ucmd!()
        .args(&["--from=si", "12.K"])
        .fails_with_code(2)
        .stderr_contains("invalid number: '12.K'");

    new_ucmd!()
        .args(&["--from=si", "--delimiter=,", "12.  2"])
        .fails_with_code(2)
        .stderr_contains("invalid number: '12.  2'");

    new_ucmd!()
        .arg("..1")
        .fails_with_code(2)
        .stderr_contains("invalid suffix in input: '..1'");
}

#[test]
fn test_empty_delimiter_success() {
    for (args, expected) in [
        // Single space between number and suffix is allowed by default
        (&["-d", "", "--from=si", "4.0 K"][..], "4000\n"),
        // Trailing spaces without suffix are allowed
        (&["-d", "", "--from=si", "4  "], "4\n"),
        (&["-d", "", "--from=auto", "2 "], "2\n"),
        (&["-d", "", "--from=auto", "2  "], "2\n"),
        // Trailing space after suffix is allowed
        (&["-d", "", "--from=auto", "2K "], "2000\n"),
        // Explicit --unit-separator=" " allows single space
        (
            &["-d", "", "--from=si", "--unit-separator= ", "1 K"],
            "1000\n",
        ),
        (
            &["-d", "", "--from=iec", "--unit-separator= ", "2 M"],
            "2097152\n",
        ),
    ] {
        new_ucmd!().args(args).succeeds().stdout_only(expected);
    }
}

#[test]
fn test_empty_delimiter_multi_char_unit_separator() {
    // Two-space unit separator allows two spaces between number and suffix
    new_ucmd!()
        .args(&["-d", "", "--from=si", "--unit-separator=  "])
        .pipe_in("1  K\n2  M\n3  G\n")
        .succeeds()
        .stdout_only("1000\n2000000\n3000000000\n");
}

#[test]
fn test_whitespace_mode_parses_custom_unit_separator_inputs() {
    new_ucmd!()
        .args(&["--from=iec", "--unit-separator=::"])
        .pipe_in("4::K\n")
        .succeeds()
        .stdout_only("4096\n");

    new_ucmd!()
        .args(&["--from=iec", "--unit-separator=\u{a0}"])
        .pipe_in("4\u{a0}K\n")
        .succeeds()
        .stdout_only("4096\n");
}

#[rstest]
#[case::partial("4:K")]
#[case::repeated("4::::K")]
fn test_invalid_unit_separator_on_input(#[case] input: &str) {
    new_ucmd!()
        .args(&["--from=auto", "--unit-separator=::", input])
        .fails_with_code(2)
        .no_stdout()
        .stderr_contains("invalid suffix in input");
}

#[test]
fn test_empty_delimiter_whitespace_rejection() {
    new_ucmd!()
        .args(&["-d", "", "--from=auto", "2  K"])
        .fails_with_code(2)
        .stderr_contains("invalid suffix in input");

    new_ucmd!()
        .args(&["-d", "", "--from=si", "--unit-separator=", "1 K"])
        .fails_with_code(2)
        .stderr_contains("invalid suffix in input");
}

#[test]
fn test_null_byte_input() {
    new_ucmd!()
        .pipe_in("1000\x00\n")
        .succeeds()
        .stdout_is("1000\n");

    new_ucmd!().pipe_in("1000\x00").succeeds().stdout_is("1000");
}

#[test]
fn test_null_byte_input_multiline() {
    new_ucmd!()
        .pipe_in("1000\x00\n2000\x00")
        .succeeds()
        .stdout_is("1000\n2000");

    new_ucmd!()
        .pipe_in("1000\x002000\n3000")
        .succeeds()
        .stdout_is("1000\n3000");
}

// https://github.com/uutils/coreutils/issues/11653
// GNU rejects `-9923868` as an invalid short option (leading `-9`) and
// requires `--` separator; uutils accepts it as a negative positional number.
#[test]
fn test_numfmt_negative_treated_as_option() {
    new_ucmd!()
        .args(&["--to=iec", "-8765432"])
        .fails_with_code(1)
        .stderr_contains("unexpected argument");
}

// https://github.com/uutils/coreutils/issues/11655
// uutils accepts scientific notation (`1e9`, `5e-3`, ...); GNU rejects it
// as "invalid suffix in input".
#[test]
fn test_numfmt_scientific_notation_rejected() {
    new_ucmd!()
        .arg("2e8")
        .fails_with_code(2)
        .stderr_contains("invalid suffix in input");
}

// Scientific notation is only rejected in the field being converted; other
// fields are passed through unchanged, as in GNU.
#[test]
fn test_scientific_notation_in_unselected_field_is_kept() {
    new_ucmd!()
        .arg("--to=si")
        .pipe_in("1000 1e3\n")
        .succeeds()
        .stdout_only("1.0k 1e3\n");

    new_ucmd!()
        .args(&["--field=2", "1e3"])
        .succeeds()
        .stdout_only("1e3\n");

    new_ucmd!()
        .args(&["--field=2", "--to=si"])
        .pipe_in("1e3 5000\n")
        .succeeds()
        .stdout_only("1e3 5.0k\n");
}

#[test]
fn test_to_auto_rejected_at_parse_time() {
    new_ucmd!()
        .args(&["--to=auto", "100"])
        .fails_with_code(1)
        .stderr_contains("invalid argument 'auto' for '--to'");
}

// `--format=%.0f` with `--to=<scale>` must round the scaled value with the
// selected `--round` method, instead of first keeping a fractional digit and
// then rounding that to nearest.
#[test]
fn test_format_precision_zero_with_to_scale_honors_round_method() {
    let cases = [
        (vec!["--to=si", "--format=%.0f", "1234567"], "2M"),
        (vec!["--to=si", "--format=%.0f", "--", "-1234567"], "-2M"),
        (vec!["--to=iec", "--format=%.0f", "1234567"], "2M"),
        (
            vec!["--to=si", "--format=%.0f", "--round=up", "1234567"],
            "2M",
        ),
        (
            vec!["--to=si", "--format=%.0f", "--round=down", "1934567"],
            "1M",
        ),
        (
            vec!["--to=si", "--format=%.0f", "--round=nearest", "1234567"],
            "1M",
        ),
        (
            vec![
                "--to=si",
                "--format=%.0f",
                "--round=towards-zero",
                "1934567",
            ],
            "1M",
        ),
        // rounding carries into the next suffix
        (vec!["--to=si", "--format=%.0f", "999999"], "1M"),
        (vec!["--to=iec", "--format=%.0f", "1048575"], "1M"),
        (
            vec!["--to=si", "--format=%.0f", "--round=nearest", "999999"],
            "1M",
        ),
        (
            vec!["--to=si", "--format=%.0f", "--round=down", "999999"],
            "999k",
        ),
    ];

    for (args, expected) in cases {
        new_ucmd!()
            .args(&args)
            .succeeds()
            .stdout_only(format!("{expected}\n"));
    }
}

#[test]
fn test_invalid_utf8_input() {
    // 0xFF is invalid UTF-8
    new_ucmd!()
        .pipe_in(*b"10\n\xFF")
        .fails_with_code(2)
        .stdout_is("10\n")
        .stderr_is("numfmt: invalid number: '\\377'\n");
}

#[test]
fn test_format_value_too_large_issue_11936() {
    // value * 10^precision needing 20+ digits should be rejected
    let cases = [
        (vec!["--format=%5.1f", "1000000000000000000"], "1e+18/1"),
        (vec!["--format=%.2f", "100000000000000000"], "1e+17/2"),
        (vec!["--format=%.3f", "10000000000000000"], "1e+16/3"),
    ];
    for (args, hint) in cases {
        new_ucmd!()
            .args(&args)
            .fails_with_code(2)
            .stderr_contains("value/precision too large")
            .stderr_contains(hint);
    }
}

#[test]
fn test_format_value_below_large_threshold_ok() {
    // one below the cutoff still formats
    new_ucmd!()
        .args(&["--format=%5.1f", "999999999999999999"])
        .succeeds()
        .stdout_is("999999999999999999.0\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_locale_fr_output() {
    // Output uses the locale separator
    new_ucmd!()
        .env("LC_ALL", "fr_FR.UTF-8")
        .args(&["--to=iec", "1500"])
        .succeeds()
        .stdout_is("1,5K\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_locale_fr_input_comma() {
    // fr_FR should take '1,5' as a number
    new_ucmd!()
        .env("LC_ALL", "fr_FR.UTF-8")
        .args(&["--format=%.3f", "1,5"])
        .succeeds()
        .stdout_is("1,500\n");
}

#[uutests::wasi_ignore(NoLocaleData)]
#[test]
fn test_locale_fr_rejects_period() {
    // '.' isn't valid in fr_FR, should bail
    new_ucmd!()
        .env("LC_ALL", "fr_FR.UTF-8")
        .args(&["--format=%.3f", "1.5"])
        .fails()
        .stderr_contains("invalid");
}

#[test]
fn test_locale_c_uses_period() {
    // C locale should still use '.' as usual
    new_ucmd!()
        .env("LC_ALL", "C")
        .args(&["--to=iec", "1500"])
        .succeeds()
        .stdout_is("1.5K\n");
}

// https://github.com/uutils/coreutils/issues/11935
// the rejection path bypasses --invalid=warn/ignore/fail handling
#[test]
fn test_ignores_invalid_mode_issue11935() {
    new_ucmd!()
        .args(&["--invalid=warn", "100", "1e5", "200"])
        .succeeds()
        .stderr_is("numfmt: invalid suffix in input: '1e5'\n")
        .stdout_is("100\n1e5\n200\n");
}

#[test]
fn test_iec_format_precision_cap() {
    // gnu zero pads after 3 decimals on iec
    let cases = [
        ("1500", "1.46500K"),
        ("999999", "976.56200K"),
        ("310174", "302.90500K"),
    ];
    for (input, expected) in cases {
        new_ucmd!()
            .args(&["--to=iec", "--format=%.5f", input])
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }
}

#[test]
fn test_si_format_precision_no_cap() {
    // si shouldn't get the cap, full precision
    new_ucmd!()
        .args(&["--to=si", "--format=%.5f", "1234567"])
        .succeeds()
        .stdout_is("1.23457M\n");
}

#[test]
fn test_value_too_large_without_precision() {
    new_ucmd!()
        .arg("10000000000000000000")
        .fails_with_code(2)
        .stderr_only("numfmt: value too large to be printed: '1e+19' (consider using --to)\n");
    new_ucmd!()
        .args(&["--format=%.20f", "1"])
        .fails_with_code(2)
        .stderr_only(
            "numfmt: value/precision too large to be printed: '1/20' (consider using --to)\n",
        );
    new_ucmd!()
        .args(&["--format=%.65536f", "1.5"])
        .fails_with_code(2)
        .stderr_only(
            "numfmt: value/precision too large to be printed: '1.5/65536' (consider using --to)\n",
        );
}

#[test]
fn test_value_with_suffix_too_large_to_print() {
    new_ucmd!()
        .args(&["--from=si", "1Z"])
        .fails_with_code(2)
        .stderr_only("numfmt: value too large to be printed: '1e+21' (consider using --to)\n");
    new_ucmd!()
        .args(&["--from=si", "--format=%.1f", "1Z"])
        .fails_with_code(2)
        .stderr_only(
            "numfmt: value/precision too large to be printed: '1e+21/1' (consider using --to)\n",
        );
    new_ucmd!()
        .args(&["--from=si", "9E"])
        .succeeds()
        .stdout_only("9000000000000000000\n");
}

#[test]
fn test_format_precision_too_large_on_zero() {
    new_ucmd!()
        .args(&["--format=%.40f", "0"])
        .fails_with_code(2)
        .stderr_only(
            "numfmt: value/precision too large to be printed: '0/40' (consider using --to)\n",
        );
    new_ucmd!()
        .args(&["--format=%.18f", "0"])
        .succeeds()
        .stdout_only("0.000000000000000000\n");
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_bad_directive() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=%q", "1000"])
            .fails_with_code(1);

        // The whole report: the `numfmt: ` prefix of the plain form, the
        // argument list echoed back, a caret on the `q` inside `--format=%q`,
        // and the format syntax advice.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid format '%q', directive must be %[0]['][-][N][.][N]f
   ╭─[ numfmt:1:18 ]
   │
 1 │ numfmt --format=%q 1000
   │                  ┬
   │                  ╰── f is the only conversion numfmt has; %d, %e, %g and the other C conversions are not accepted
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_stray_percent() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=%f%", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: format '%f%' has too many % directives
   ╭─[ numfmt:1:19 ]
   │
 1 │ numfmt --format=%f% 1000
   │                   ┬
   │                   ╰── a literal % must be written %%
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_the_oversized_precision() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=%.88888888888888888888f", "1000"])
            .fails_with_code(1);

        // The underline covers the whole run of digits, not one character.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid precision in format '%.88888888888888888888f'
   ╭─[ numfmt:1:19 ]
   │
 1 │ numfmt --format=%.88888888888888888888f 1000
   │                   ──────────┬─────────
   │                             ╰─────────── this number is too large
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_marks_a_format_without_a_directive() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=qwe", "1000"])
            .fails_with_code(1);

        // Nothing inside is wrong on its own, so the whole format is marked.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: format 'qwe' has no % directive
   ╭─[ numfmt:1:17 ]
   │
 1 │ numfmt --format=qwe 1000
   │                 ───
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_an_unknown_unit() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--from=xyz", "1000"])
            .fails_with_code(1);

        // The value is wrong as a whole, so it is underlined as a whole and
        // the help lists what --from would have taken instead.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid argument 'xyz' for '--from'
   ╭─[ numfmt:1:15 ]
   │
 1 │ numfmt --from=xyz 1000
   │               ───
   │
   │ Help: --from and --to take none, si, iec or iec-i, and --from also takes auto
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_says_auto_belongs_to_from() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--to", "auto", "1000"])
            .fails_with_code(1);

        // 'auto' exists, it is just not a unit --to can scale to; the label
        // says so rather than leaving the help to imply it is unknown.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid argument 'auto' for '--to'
   ╭─[ numfmt:1:13 ]
   │
 1 │ numfmt --to auto 1000
   │             ──┬─
   │               ╰─── auto guesses the unit of the input, so only --from takes it
   │
   │ Help: --from and --to take none, si, iec or iec-i, and --from also takes auto
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_an_unknown_unit_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--from-unit=Q", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid unit size: 'Q'
   ╭─[ numfmt:1:20 ]
   │
 1 │ numfmt --from-unit=Q 1000
   │                    ─
   │
   │ Help: a unit size is a number, a K, M, G, T, P or E multiplier, or both, as in 512, K or 2Ki
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_says_a_unit_size_cannot_be_zero() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--to-unit", "0", "1000"])
            .fails_with_code(1);

        // A zero is spelled like a valid size, so the label says what the
        // syntax in the help cannot.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid unit size: '0'
   ╭─[ numfmt:1:18 ]
   │
 1 │ numfmt --to-unit 0 1000
   │                  ┬
   │                  ╰── a unit size must be at least 1
   │
   │ Help: a unit size is a number, a K, M, G, T, P or E multiplier, or both, as in 512, K or 2Ki
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_says_why_a_zero_padding_is_refused() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--padding=0", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid padding value '0'
   ╭─[ numfmt:1:18 ]
   │
 1 │ numfmt --padding=0 1000
   │                  ┬
   │                  ╰── a padding is a width in characters, so 0 asks for nothing
   │
   │ Help: --padding takes a non-zero whole number; a negative one left-aligns, as in --padding=-10
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_header_count() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--header=x", "1000"])
            .fails_with_code(1);

        // Nothing about 'x' is worth a label the message does not already
        // carry, so the caret is bare and the help says what is taken.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid header value 'x'
   ╭─[ numfmt:1:17 ]
   │
 1 │ numfmt --header=x 1000
   │                 ─
   │
   │ Help: --header takes the number of leading lines to pass through unchanged, at least 1
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_suffix_of_a_bad_number() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--to=si", "12abc"])
            .fails_with_code(2);

        // The number numfmt could read is left alone; the caret starts where
        // it stopped.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid suffix in input: '12abc'
   ╭─[ numfmt:1:18 ]
   │
 1 │ numfmt --to=si 12abc
   │                  ───
   │
   │ Help: without --from a number must be plain; --from=auto reads a K, M or Gi suffix
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_marks_an_input_that_is_not_a_number() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["abc"])
            .fails_with_code(2);

        // Nothing of it parsed, so all of it is marked, and advice about
        // suffixes would be beside the point.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid number: 'abc'
   ╭─[ numfmt:1:8 ]
   │
 1 │ numfmt abc
   │        ───
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_i_a_unit_does_not_take() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--from=si", "1Ki"])
            .fails_with_code(2);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid suffix in input '1Ki': 'i'
   ╭─[ numfmt:1:20 ]
   │
 1 │ numfmt --from=si 1Ki
   │                    ─
   │
   │ Help: the suffixes are K, M, G, T, P, E, Z, Y, R and Q, with an optional i under --from=auto or iec-i
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_input_from_stdin_keeps_its_plain_message() {
        // There is no command line to point at, so the message stays as it is.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .pipe_in("12abc\n")
            .fails_with_code(2);

        assert_eq!(
            result.stderr_str().trim_end(),
            "numfmt: invalid suffix in input: '12abc'"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_a_line_of_fields_keeps_its_plain_message() {
        // The failure is inside one field of the argument; the offsets are of
        // the whole line, so no caret is drawn.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--field=2", "x 12abc"])
            .fails_with_code(2);

        assert_eq!(
            result.stderr_str().trim_end(),
            "numfmt: invalid suffix in input: '12abc'"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_other_option_errors_keep_their_plain_message() {
        // The format is fine; the failure is elsewhere and must not be
        // decorated with a caret into --format. The pseudo-terminal turns the
        // newline into CRLF, hence the trim.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=%f", "--delimiter=ab", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_str().trim_end(),
            "numfmt: the delimiter must be a single character"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_ignores_another_option_with_the_same_value() {
        // --delimiter carries the same text as --format; the caret must land
        // inside --format, not the option that merely shares its suffix.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--delimiter=%q", "--format=%q", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid format '%q', directive must be %[0]['][-][N][.][N]f
   ╭─[ numfmt:1:33 ]
   │
 1 │ numfmt --delimiter=%q --format=%q 1000
   │                                 ┬
   │                                 ╰── f is the only conversion numfmt has; %d, %e, %g and the other C conversions are not accepted
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_marks_a_whitespace_only_number() {
        // There is no number to point past, so the whitespace is marked whole
        // rather than the two ends of it crossing.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&[" "])
            .fails_with_code(2);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid number: ''
   ╭─[ numfmt:1:9 ]
   │
 1 │ numfmt ' '
   │         ─
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_ignores_an_option_value_with_the_number_text() {
        // --suffix takes a detached `q`, the same text as the operand; the
        // caret must land on the operand, not on the value that precedes it.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--suffix", "q", "--from", "si", "q"])
            .fails_with_code(2);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid number: ''
   ╭─[ numfmt:1:29 ]
   │
 1 │ numfmt --suffix q --from si q
   │                             ─
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_says_nothing_about_suffixes_without_a_number() {
        // A lone sign is the start of a number but not one yet, so advice about
        // what may follow a number does not apply.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--from=si", "--", "-"])
            .fails_with_code(2);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid number: '-'
   ╭─[ numfmt:1:21 ]
   │
 1 │ numfmt --from=si -- -
   │                     ─
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_names_no_conversion_when_the_format_has_none() {
        // Nothing stands where the conversion belongs, so there is no
        // conversion to name — only a directive that never ends.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=%10", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid format '%10', directive must be %[0]['][-][N][.][N]f
   ╭─[ numfmt:1:17 ]
   │
 1 │ numfmt --format=%10 1000
   │                 ───
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_leaves_the_suffix_out_of_the_bad_conversion() {
        // What follows the conversion would have been a valid suffix, so only
        // the character standing in for `f` is underlined.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--format=%d bytes", "1000"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid format '%d bytes', directive must be %[0]['][-][N][.][N]f
   ╭─[ numfmt:1:19 ]
   │
 1 │ numfmt '--format=%d bytes' 1000
   │                   ┬
   │                   ╰── f is the only conversion numfmt has; %d, %e, %g and the other C conversions are not accepted
   │
   │ Help: a format is [PREFIX]%[0]['][-][WIDTH][.PRECISION]f[SUFFIX], as in \"%'-10.2f\"
───╯"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_blames_the_suffix_not_the_zero_in_a_unit_size() {
        // `0x` fails on the unknown `x`, not on the zero, so the label about a
        // size of at least 1 would be beside the point.
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--from-unit=0x", "1"])
            .fails_with_code(1);

        assert_eq!(
            result.stderr_as_displayed(),
            "\
numfmt: invalid unit size: '0x'
   ╭─[ numfmt:1:20 ]
   │
 1 │ numfmt --from-unit=0x 1
   │                    ──
   │
   │ Help: a unit size is a number, a K, M, G, T, P or E multiplier, or both, as in 512, K or 2Ki
───╯"
        );
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        // The test harness pipes stderr, so the report must not appear.
        new_ucmd!()
            .args(&["--format=%q", "1000"])
            .fails_with_code(1)
            .stderr_only("numfmt: invalid format '%q', directive must be %[0]['][-][N][.][N]f\n");
    }
}

#[cfg(unix)]
#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod field_diagnostics {
    use super::*;

    #[test]
    fn test_snippet_points_at_the_inverted_field_range() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--field", "1,3-2", "--to=si", "1"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("numfmt:1:18"), "{stderr}");
        assert!(
            stderr.contains("this range ends before it starts"),
            "{stderr}"
        );
    }

    #[test]
    fn test_snippet_points_at_the_zero_field() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--field=0", "--to=si", "1"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        assert!(stderr.contains("numfmt:1:16"), "{stderr}");
        assert!(stderr.contains("fields are numbered from 1"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .args(&["--field=0", "--to=si", "1"])
            .fails_with_code(1)
            .stderr_contains("range '0' was invalid: fields and positions are numbered from 1");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn test_write_error_is_reported_and_fatal() {
    // A full output device must be diagnosed, not panic, whatever --invalid says.
    for extra in [&["--to=si"][..], &["--invalid=ignore"][..]] {
        let mut ucmd = new_ucmd!();
        ucmd.args(extra)
            .pipe_in("81920\n4096\n1024\n")
            .set_stdout(std::fs::File::create("/dev/full").unwrap())
            .fails_with_code(1)
            .stderr_is("numfmt: write error: No space left on device\n");
    }
}

#[test]
fn test_repeated_option_last_one_wins() {
    new_ucmd!()
        .args(&["--to=si", "--to=si", "1000"])
        .succeeds()
        .stdout_only("1.0k\n");
    new_ucmd!()
        .args(&["--to=si", "--to=iec", "2000"])
        .succeeds()
        .stdout_only("2.0K\n");
}

#[test]
fn test_repeated_field_is_an_error() {
    new_ucmd!()
        .args(&["--field=1", "--field=1", "1000"])
        .fails_with_code(1)
        .stderr_only("numfmt: multiple field specifications\n");
}

#[rstest]
#[case::leading_zero(&["01K"], "01K")]
#[case::trailing_zero(&["1.50K"], "1.50K")]
#[case::leading_dot(&[".5K"], ".5K")]
#[case::from_unit(&["--from-unit=512", "1K"], "1K")]
#[case::from_unit_negative(&["--from-unit=3", "--", "-0.5K"], "-0.5K")]
#[case::unit_separator(&["--unit-separator=:", "--from-unit=2", "1:K"], "1:K")]
#[case::with_i(&["1.0Ki"], "1.0Ki")]
#[case::unit_separator_no_separator(&["--unit-separator=:", "01K"], "01K")]
fn test_rejecting_suffix_shows_input_as_given(#[case] args: &[&str], #[case] input: &str) {
    new_ucmd!()
        .args(args)
        .fails_with_code(2)
        .stderr_only(format!(
            "numfmt: rejecting suffix in input: '{input}' (consider using --from)\n"
        ));
}

#[rstest]
#[case::trailing_zero(&["--from=iec-i", "1.50K"], "1.50K")]
#[case::from_unit(&["--from=iec-i", "--from-unit=2", "1K"], "1K")]
fn test_missing_i_suffix_shows_input_as_given(#[case] args: &[&str], #[case] input: &str) {
    new_ucmd!()
        .args(args)
        .fails_with_code(2)
        .stderr_only(format!(
            "numfmt: missing 'i' suffix in input: '{input}' (e.g Ki/Mi/Gi)\n"
        ));
}
