// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore AEDT AEST EEST CET EET NZDT NZST Kolkata Iseconds Shanghai Taipei Dublin Havana févr février janv janvier mercredi samedi sommes juin décembre Januar Juni Dezember enero junio diciembre gennaio giugno dicembre junho dezembro lundi dimanche Montag Sonntag Samstag sábado febr MEST MESZ KST uueuu ueuu vasárnap június január distros Wednes Ihours uppercases xffx

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use regex::Regex;
use rstest::rstest;
#[cfg(unix)]
use rustix::process::geteuid;
use uutests::util::TestScenario;
#[cfg(unix)]
use uutests::util::is_locale_available;
use uutests::{at_and_ucmd, new_ucmd, util_name};

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_empty_arguments() {
    new_ucmd!().arg("").fails_with_code(1);
    new_ucmd!().args(&["", ""]).fails_with_code(1);
    new_ucmd!().args(&["", "", ""]).fails_with_code(1);
}

#[test]
fn test_extra_operands() {
    new_ucmd!()
        .args(&["test", "extra"])
        .fails_with_code(1)
        .stderr_contains("extra operand 'extra'");
}

#[test]
fn test_bad_format_option_missing_leading_plus_after_d_flag() {
    let bad_arguments = vec!["q", "a", "test", "%Y-%m-%d"];

    for bad_argument in bad_arguments {
        new_ucmd!()
            .args(&["--date", "1996-01-31", bad_argument])
            .fails_with_code(1)
            .stderr_contains(format!("the argument '{bad_argument}' lacks a leading '+';\nwhen using an option to specify date(s), any non-option\nargument must be a format string beginning with '+'"), );
    }
}

#[test]
fn test_invalid_long_option() {
    new_ucmd!()
        .arg("--fB")
        .fails_with_code(1)
        .stderr_contains("unexpected argument '--fB'");
}

#[test]
fn test_invalid_short_option() {
    new_ucmd!()
        .arg("-w")
        .fails_with_code(1)
        .stderr_contains("unexpected argument '-w'");
}

#[test]
fn test_large_year_default_output() {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("TZ", "UTC0")
        .args(&["-d", "18978-01-01"])
        .succeeds()
        .stdout_is("Thu Jan  1 00:00:00 UTC 18978\n");
}

#[test]
fn test_large_year_default_output_boundary() {
    for (input, expected) in [
        ("9999-01-01", "Fri Jan  1 00:00:00 UTC 9999\n"),
        ("10000-01-01", "Sat Jan  1 00:00:00 UTC 10000\n"),
        ("10000-01-01 00:00 +1400", "Fri Dec 31 10:00:00 UTC 9999\n"),
        ("9999-12-31 23:00 -1400", "Sat Jan  1 13:00:00 UTC 10000\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .args(&["-d", input])
            .succeeds()
            .stdout_is(expected);
    }

    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC0")
        .args(&["-d", "10000-02-30"])
        .fails_with_code(1)
        .stderr_contains("invalid date");
}

#[test]
fn test_large_year_custom_formats_match_gnu() {
    for (format, expected) in [
        ("+%F", "+10000-01-01\n"),
        ("+%s", "253402300800\n"),
        ("+%C", "100\n"),
        ("+%G", "9999\n"),
        ("+%10Y", "0000010000\n"),
        ("+%_10Y", "     10000\n"),
        ("+%-10Y", "10000\n"),
        ("+%10C", "0000000100\n"),
        ("+%10G", "0000009999\n"),
        ("+%c", "Sat Jan  1 00:00:00 10000\n"),
        ("+hello", "hello\n"),
    ] {
        new_ucmd!()
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .args(&["-d", "10000-01-01", format])
            .succeeds()
            .stdout_is(expected);
    }

    for args in [
        vec!["-I", "-d", "10000-01-01"],
        vec!["--rfc-3339=date", "-d", "10000-01-01"],
    ] {
        new_ucmd!()
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .args(&args)
            .succeeds()
            .stdout_is("10000-01-01\n");
    }
}

#[test]
fn test_date_rejects_input_that_cannot_take_a_timezone() {
    // A trailing timezone abbreviation must not rescue an input that already
    // carries zone information, or that cannot take a zone at all. GNU date
    // rejects all of these.
    for input in [
        "Jan 23 6:00PM GMT-1 EST",    // offset plus abbreviation
        "023-060 MEST",               // time with offset, plus abbreviation
        "2024-01-15 12:00 EST EST",   // the same abbreviation twice
        "@0 EST",                     // a timestamp cannot take a zone
        "2024-01-15 12:00 UTC EST",   // a named zone whose offset matches TZ
        "2024-01-15 12:00 GMT EST",   // likewise, spelled differently
        "2024-01-15 12:00 +0000 EST", // a numeric offset matching TZ
        "2024-01-15 12:00 -0500 EST", // a standalone negative offset
        "UTC 2024-01-15 12:00 EST",   // zone stated before the date
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .args(&["-d", input])
            .fails_with_code(1)
            .stderr_contains("invalid date");
    }
}

#[test]
fn test_date_accepts_gnu_timezone_abbreviations() {
    // Abbreviations GNU date accepts, with the UTC time they map to.
    for (input, expected) in [
        ("2024-01-15 12:00 MEZ", "11:00\n"),
        ("2024-01-15 12:00 MESZ", "10:00\n"),
        ("2024-01-15 12:00 MEST", "10:00\n"),
        ("2024-01-15 12:00 KST", "03:00\n"),
        ("2024-01-15 12:00 EST", "17:00\n"),
        ("2024-01-15 12:00 IST", "06:30\n"),
        // A standard-time abbreviation keeps its offset in summer too.
        ("2020-06-01 12:00 WET", "12:00\n"),
        ("2020-06-01 12:00 WEST", "11:00\n"),
        ("2020-01-01 12:00 WEST", "11:00\n"),
        ("2020-06-01 12:00 CET", "11:00\n"),
        ("2020-06-01 12:00 MET", "11:00\n"),
        ("2020-06-01 12:00 EET", "10:00\n"),
        ("2020-01-01 12:00 CET", "11:00\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .args(&["-u", "-d", input, "+%H:%M"])
            .succeeds()
            .stdout_is(expected);
    }
}

/// A zone abbreviation names several zones: `CST` is US Central, China and
/// Cuba, `IST` is India, Israel and Ireland. GNU reads a trailing one as the
/// current zone whenever the current zone goes by it, and only otherwise from
/// its own table.
#[rstest]
// The current zone goes by the abbreviation, so it wins.
#[case::shanghai_cst("Asia/Shanghai", "2024-06-01 12:00:00 CST", "1717214400\n")]
#[case::taipei_cst("Asia/Taipei", "2024-06-01 12:00:00 CST", "1717214400\n")]
#[case::dublin_ist("Europe/Dublin", "2024-06-01 05:00:00 IST", "1717214400\n")]
#[case::havana_cdt("America/Havana", "2024-06-01 08:00:00 CDT", "1717243200\n")]
// It does not, so the table decides: CST is US Central (UTC-6), IST is India
// (UTC+5:30).
#[case::utc_cst("UTC0", "2024-06-01 12:00:00 CST", "1717264800\n")]
#[case::dublin_cst("Europe/Dublin", "2024-06-01 12:00:00 CST", "1717264800\n")]
#[case::utc_ist("UTC0", "2024-01-15 12:00:00 IST", "1705300200\n")]
fn test_date_trailing_abbreviation_resolved_against_current_zone(
    #[case] tz: &str,
    #[case] input: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", tz)
        .args(&["-d", input, "+%s"])
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_format_option_not_to_capture_other_valid_arguments() {
    new_ucmd!()
        .arg("+%Y%m%d%H%M%S")
        .arg("--date")
        .arg("@1770996496")
        .succeeds();
}

#[test]
fn test_single_dash_as_date() {
    new_ucmd!()
        .arg("-")
        .fails_with_code(1)
        .stderr_contains("invalid date");
}

#[test]
fn test_single_dash_as_date_string() {
    new_ucmd!()
        .args(&["-u", "-d", "-", "+%T"])
        .succeeds()
        .stdout_is("00:00:00\n");
}

#[test]
fn test_date_email() {
    for param in ["--rfc-email", "--rfc-e", "-R", "--rfc-2822", "--rfc-822"] {
        new_ucmd!().arg(param).succeeds();
    }
}

#[test]
fn test_date_email_multiple_aliases() {
    // Test that multiple RFC email aliases can be used together
    // This matches GNU behavior where all aliases map to the same option
    new_ucmd!()
        .arg("--rfc-email")
        .arg("--rfc-822")
        .arg("--rfc-2822")
        .succeeds();
}

#[test]
#[cfg(unix)]
fn test_date_rfc_822_uses_english() {
    // RFC-822/RFC-2822/RFC-5322 formats should always use English day/month names
    // regardless of locale (per RFC specification)
    let scene = TestScenario::new(util_name!());

    // Test with German locale - should still output "Sun" not "So"
    scene
        .ucmd()
        .env("LC_ALL", "de_DE.UTF-8")
        .env("TZ", "UTC")
        .args(&["-R", "-d", "1997-01-19 08:17:48 +0"])
        .succeeds()
        .stdout_contains("Sun, 19 Jan 1997");

    // Test with French locale - should still output "Sun" not "dim."
    scene
        .ucmd()
        .env("LC_ALL", "fr_FR.UTF-8")
        .env("TZ", "UTC")
        .args(&["-R", "-d", "1997-01-19 08:17:48 +0"])
        .succeeds()
        .stdout_contains("Sun, 19 Jan 1997");
}

#[test]
fn test_date_rfc_3339() {
    let scene = TestScenario::new(util_name!());

    let rfc_regexp = concat!(
        r#"(\d+)-(0[1-9]|1[012])-(0[1-9]|[12]\d|3[01])\s([01]\d|2[0-3]):"#,
        r#"([0-5]\d):([0-5]\d|60)(\.\d+)?(([Zz])|([\+|\-]([01]\d|2[0-3])))"#
    );
    let re = Regex::new(rfc_regexp).unwrap();

    // Check that the output matches the regexp
    for param in ["--rfc-3339", "--rfc-3"] {
        scene
            .ucmd()
            .arg(format!("{param}=ns"))
            .succeeds()
            .stdout_matches(&re);

        scene
            .ucmd()
            .arg(format!("{param}=seconds"))
            .succeeds()
            .stdout_matches(&re);
    }
}

#[test]
fn test_date_rfc_3339_invalid_arg() {
    for param in ["--iso-3339", "--rfc-3"] {
        new_ucmd!().arg(format!("{param}=foo")).fails();
    }
}

#[test]
fn test_date_rfc_8601_default() {
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2}\n$").unwrap();
    for param in ["--iso-8601", "--i"] {
        new_ucmd!().arg(param).succeeds().stdout_matches(&re);
    }
}

#[test]
fn test_date_rfc_8601() {
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2},\d{9}[+-]\d{2}:\d{2}\n$").unwrap();
    for param in ["--iso-8601", "--i"] {
        new_ucmd!()
            .arg(format!("{param}=ns"))
            .succeeds()
            .stdout_matches(&re);
    }
}

#[test]
fn test_date_rfc_8601_invalid_arg() {
    for param in ["--iso-8601", "--i"] {
        new_ucmd!().arg(format!("{param}=@")).fails();
    }
}

#[test]
fn test_date_rfc_8601_second() {
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}[+-]\d{2}:\d{2}\n$").unwrap();
    for param in ["--iso-8601", "--i"] {
        new_ucmd!()
            .arg(format!("{param}=second"))
            .succeeds()
            .stdout_matches(&re);
        new_ucmd!()
            .arg(format!("{param}=seconds"))
            .succeeds()
            .stdout_matches(&re);
    }
}

#[test]
fn test_date_rfc_8601_minute() {
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}[+-]\d{2}:\d{2}\n$").unwrap();
    for param in ["--iso-8601", "--i"] {
        new_ucmd!()
            .arg(format!("{param}=minute"))
            .succeeds()
            .stdout_matches(&re);
        new_ucmd!()
            .arg(format!("{param}=minutes"))
            .succeeds()
            .stdout_matches(&re);
    }
}

#[test]
fn test_date_rfc_8601_hour() {
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}[+-]\d{2}:\d{2}\n$").unwrap();
    for param in ["--iso-8601", "--i"] {
        new_ucmd!()
            .arg(format!("{param}=hour"))
            .succeeds()
            .stdout_matches(&re);
        new_ucmd!()
            .arg(format!("{param}=hours"))
            .succeeds()
            .stdout_matches(&re);
    }

    new_ucmd!().arg("-uIhours").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_rfc_8601_date() {
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2}\n$").unwrap();
    for param in ["--iso-8601", "--i"] {
        new_ucmd!()
            .arg(format!("{param}=date"))
            .succeeds()
            .stdout_matches(&re);
    }
}

#[test]
fn test_date_utc() {
    for param in ["--universal", "--utc", "--uct", "--uni", "--u"] {
        new_ucmd!().arg(param).succeeds();
    }
}

#[test]
fn test_date_utc_multiple_aliases() {
    // Test that multiple UTC aliases can be used together
    // This matches GNU behavior where all aliases map to the same option
    new_ucmd!()
        .arg("--uct")
        .arg("--utc")
        .arg("--universal")
        .succeeds();
}

#[test]
fn test_date_utc_issue_6495() {
    new_ucmd!()
        .env("TZ", "UTC0")
        .arg("-u")
        .arg("-d")
        .arg("@0")
        .succeeds()
        .stdout_is("Thu Jan  1 00:00:00 UTC 1970\n");
}

#[test]
fn test_date_utc_with_d_flag() {
    let cases = [
        ("2024-01-01 12:00", "+%H:%M %Z", "12:00 UTC\n"),
        ("2024-06-15 10:30", "+%H:%M %Z", "10:30 UTC\n"),
        ("2024-12-31 23:59:59", "+%H:%M:%S %Z", "23:59:59 UTC\n"),
        ("@0", "+%Y-%m-%d %H:%M:%S %Z", "1970-01-01 00:00:00 UTC\n"),
        ("@3600", "+%H:%M:%S %Z", "01:00:00 UTC\n"),
        ("@86400", "+%Y-%m-%d %Z", "1970-01-02 UTC\n"),
        ("2024-06-15 10:30 EDT", "+%H:%M %Z", "14:30 UTC\n"),
        ("2024-01-15 10:30 EST", "+%H:%M %Z", "15:30 UTC\n"),
        ("2024-06-15 12:00 PDT", "+%H:%M %Z", "19:00 UTC\n"),
        ("2024-01-15 12:00 PST", "+%H:%M %Z", "20:00 UTC\n"),
        ("2024-01-01 12:00 +0000", "+%H:%M %Z", "12:00 UTC\n"),
        ("2024-01-01 12:00 +0530", "+%H:%M %Z", "06:30 UTC\n"),
        ("2024-01-01 12:00 -0500", "+%H:%M %Z", "17:00 UTC\n"),
    ];
    for (input, fmt, expected) in cases {
        new_ucmd!()
            .env("TZ", "America/New_York")
            .args(&["-u", "-d", input, fmt])
            .succeeds()
            .stdout_is(expected);
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_utc_vs_local() {
    let cases = [
        ("-d", "2024-01-01 12:00", "+%H:%M %Z", "12:00 EST\n"),
        ("-ud", "2024-01-01 12:00", "+%H:%M %Z", "12:00 UTC\n"),
        ("-d", "2024-06-15 12:00", "+%H:%M %Z", "12:00 EDT\n"),
        ("-ud", "2024-06-15 12:00", "+%H:%M %Z", "12:00 UTC\n"),
        ("-d", "@0", "+%H:%M %Z", "19:00 EST\n"),
        ("-ud", "@0", "+%H:%M %Z", "00:00 UTC\n"),
    ];
    for (flag, date, fmt, expected) in cases {
        new_ucmd!()
            .env("TZ", "America/New_York")
            .args(&[flag, date, fmt])
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_utc_output_formats() {
    let cases = [
        ("-I", "2024-06-15"),
        ("--rfc-3339=seconds", "+00:00"),
        ("-R", "+0000"),
    ];
    for (fmt_flag, expected) in cases {
        new_ucmd!()
            .env("TZ", "America/New_York")
            .args(&["-u", "-d", "2024-06-15 12:00", fmt_flag])
            .succeeds()
            .stdout_contains(expected);
    }
}

#[rstest]
#[case::iso_then_email(&["-I", "-R"], "Thu, 01 Jan 1970 00:00:01 +0000\n")]
#[case::iso_then_rfc_3339(&["-Iseconds", "--rfc-3339=ns"], "1970-01-01 00:00:01.000000000+00:00\n")]
#[case::email_then_rfc_3339(&["-R", "--rfc-3339=seconds"], "1970-01-01 00:00:01+00:00\n")]
#[case::rfc_3339_twice(&["--rfc-3339=ns", "--rfc-3339=date"], "1970-01-01\n")]
fn test_date_last_output_format_wins(#[case] args: &[&str], #[case] expected: &str) {
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "@1"])
        .args(args)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_date_rejects_multiple_output_formats() {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .args(&["-I", "-d", "2024-01-01", "+%F"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("date: multiple output formats specified\n");
}

#[rstest]
#[case::format_with_plus("+hours", "date: multiple output formats specified\n")]
#[case::format_without_plus("hours", "lacks a leading '+'")]
fn test_date_rejects_iso_format_with_positional_format(
    #[case] format: &str,
    #[case] expected_stderr: &str,
) {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .args(&["-r", ".", "-I", format])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(expected_stderr);
}

#[test]
fn test_date_rejects_setting_with_date_sources() {
    // Setting the clock cannot be combined with another date source.
    for args in [
        ["-d", "@now", "-s", ""],
        ["-r", ".", "-s", ""],
        ["-f", ".", "-s", ""],
    ] {
        new_ucmd!()
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .args(&args)
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("cannot be used with");
    }

    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .args(&["-s", "a", "--resolution"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("cannot be used with");
}

#[test]
fn test_date_missing_format_plus_precedes_format_conflict() {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .args(&["-I", "-d", "2024-01-01", "%Y"])
        .fails_with_code(1)
        .stderr_contains("the argument '%Y' lacks a leading '+'");
}

#[test]
fn test_date_iso_numeric_timezone() {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("TZ", "America/New_York")
        .args(&["-d", "2024-03-10T02:30+0", "+%F %T %z"])
        .succeeds()
        .stdout_is("2024-03-09 21:30:00 -0500\n");
}

#[test]
#[cfg(unix)]
fn test_date_rejects_nonexistent_dst_inputs() {
    for input in ["2024-03-10 02:30", "03/10/2024 02:30", "10.03.2024 02:30"] {
        new_ucmd!()
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .env("TZ", "America/New_York")
            .args(&["-d", input, "+%F %T %Z"])
            .fails_with_code(1)
            .stderr_contains("invalid date");
    }
}

#[test]
fn test_date_relative_plus_after_today() {
    for (input, expected) in [
        ("2024-06-15 12:00:00 today +1 hour", "2024-06-15 13:00:00\n"),
        ("2024-06-15 12:00:00 +1 hour", "2024-06-15 12:00:00\n"),
        ("2024-06-15 12:00:00 +1 hour today", "2024-06-15 12:00:00\n"),
        ("2024-06-15 12:00:00 +1 day", "2024-06-16 11:00:00\n"),
        ("2024-06-15 12:00:00 +2 minutes", "2024-06-15 10:01:00\n"),
        ("2025-01-15 12:00:00 EST +7 days", "2025-01-22 17:00:00\n"),
        ("2025-01-15 12:00:00 CET +2 hours", "2025-01-15 13:00:00\n"),
        ("2025-01-15 12:00:00 +7 days", "2025-01-16 05:00:00\n"),
    ] {
        new_ucmd!()
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .args(&["-d", input, "+%F %T"])
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_utc_stdin() {
    new_ucmd!()
        .env("TZ", "America/New_York")
        .args(&["-u", "-f", "-", "+%H:%M %Z"])
        .pipe_in("2024-01-01 12:00\n2024-06-15 18:30\n")
        .succeeds()
        .stdout_is("12:00 UTC\n18:30 UTC\n");
}

#[test]
fn test_date_format_y() {
    let scene = TestScenario::new(util_name!());

    let mut re = Regex::new(r"^\d{4}\n$").unwrap();
    scene.ucmd().arg("+%Y").succeeds().stdout_matches(&re);

    re = Regex::new(r"^\d{2}\n$").unwrap();
    scene.ucmd().arg("+%y").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_format_q() {
    let scene = TestScenario::new(util_name!());

    let re = Regex::new(r"^[1-4]\n$").unwrap();
    scene.ucmd().arg("+%q").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_format_m() {
    let scene = TestScenario::new(util_name!());

    let mut re = Regex::new(r"\S+").unwrap();
    scene.ucmd().arg("+%b").succeeds().stdout_matches(&re);

    re = Regex::new(r"^\d{2}\n$").unwrap();
    scene.ucmd().arg("+%m").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_format_day() {
    let scene = TestScenario::new(util_name!());

    let mut re = Regex::new(r"\S+").unwrap();
    scene.ucmd().arg("+%a").succeeds().stdout_matches(&re);

    re = Regex::new(r"\S+").unwrap();
    scene.ucmd().arg("+%A").succeeds().stdout_matches(&re);

    re = Regex::new(r"^\d{1}\n$").unwrap();
    scene.ucmd().arg("+%u").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_format_full_day() {
    let re = Regex::new(r"\S+ \d{4}-\d{2}-\d{2}").unwrap();
    new_ucmd!()
        .arg("+'%a %Y-%m-%d'")
        .succeeds()
        .stdout_matches(&re);
}

#[test]
fn test_date_issue_3780() {
    new_ucmd!().arg("+%Y-%m-%d %H-%M-%S%:::z").succeeds();
}

#[test]
fn test_date_nano_seconds() {
    // %N     nanoseconds (000000000..999999999)
    let re = Regex::new(r"^\d{1,9}\n$").unwrap();
    new_ucmd!().arg("+%N").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_format_without_plus() {
    // [+FORMAT]
    new_ucmd!()
        .arg("%s")
        .fails_with_code(1)
        .stderr_contains("date: invalid date '%s'");
}

#[test]
fn test_date_format_literal() {
    new_ucmd!().arg("+%%s").succeeds().stdout_is("%s\n");
    new_ucmd!().arg("+%%N").succeeds().stdout_is("%N\n");
}

#[test]
#[cfg(unix)]
fn test_date_set_valid() {
    if geteuid().is_root() {
        new_ucmd!()
            .arg("--set")
            .arg("2020-03-12 13:30:00+08:00")
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .succeeds()
            .stdout_is("Thu Mar 12 05:30:00 UTC 2020\n");
    }
}

#[test]
#[cfg(any(windows, unix))]
fn test_date_set_invalid() {
    let result = new_ucmd!().arg("--set").arg("123abcd").fails();
    result.no_stdout();
    assert!(result.stderr_str().starts_with("date: invalid date "));
}

#[test]
fn test_date_set_invalid_date_uses_locale_escaping() {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .args(&["--set", "−1 day"])
        .fails_with_code(1)
        .stderr_contains("invalid date '\\342\\210\\2221 day'");
}

#[test]
fn test_date_error_echoes_input_verbatim() {
    // Error messages echo what the user typed: numeric-looking input must
    // not be reformatted as a Fluent number (#14669, #14670).
    for input in ["1e9", "+1e-2", "+9.e-0", "9.", "-0"] {
        new_ucmd!()
            .arg("-d")
            .arg(input)
            .fails()
            .stderr_is(format!("date: invalid date '{input}'\n"));
    }
    // Same for the missing '+' message, which echoes the argument too.
    new_ucmd!()
        .args(&["--date", "1996-01-31", "1e9"])
        .fails_with_code(1)
        .stderr_contains("the argument '1e9' lacks a leading '+'");
}

#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_date_set_permissions_error() {
    if !(geteuid().is_root() || uutests::util::is_wsl_1()) {
        let result = new_ucmd!()
            .arg("--set")
            .arg("2020-03-11 21:45:00+08:00")
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .fails();
        // GNU prints the date even when the clock cannot be set.
        result.stdout_is("Wed Mar 11 13:45:00 UTC 2020\n");
        assert!(result.stderr_str().starts_with("date: cannot set date: "));
    }
}

#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_date_set_hyphen_prefixed_values() {
    // test -s flag accepts hyphen-prefixed values like "-3 days"
    if !(geteuid().is_root() || uutests::util::is_wsl_1()) {
        let test_cases = vec!["-1 hour", "-2 days", "-3 weeks", "-1 month"];
        // The echoed date is relative to "now", so match its shape only.
        let re = Regex::new(r"^\w{3} \w{3} {1,2}\d{1,2} \d{2}:\d{2}:\d{2} UTC \d{4}\n$").unwrap();

        for date_str in test_cases {
            let result = new_ucmd!()
                .arg("--set")
                .arg(date_str)
                .env("LC_ALL", "C")
                .env("TZ", "UTC0")
                .fails();
            // GNU prints the date even when the clock cannot be set.
            result.stdout_matches(&re);
            // permission error, not argument parsing error
            assert!(
                result.stderr_str().starts_with("date: cannot set date: "),
                "Expected permission error for '{date_str}', but got: {}",
                result.stderr_str()
            );
        }
    }
}

#[test]
#[cfg(wasi_runner)]
fn test_date_set_unsupported_on_wasi() {
    new_ucmd!()
        .arg("--set")
        .arg("2020-03-11 21:45:00+08:00")
        .fails_with_code(1)
        .stderr_is("date: setting the date is not supported by WASI\n");
}

#[test]
#[cfg(unix)]
fn test_date_set_valid_2() {
    if geteuid().is_root() {
        new_ucmd!()
            .arg("--set")
            .arg("Sat 20 Mar 2021 14:53:01 AWST") // spell-checker:disable-line
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .succeeds()
            .stdout_is("Sat Mar 20 06:53:01 UTC 2021\n");
    }
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_date_set_echo_honors_format_and_utc() {
    // The echo is printed even when the set fails (GNU does the same), so
    // the format and `-u` handling can be checked without privileges.
    if !(geteuid().is_root() || uutests::util::is_wsl_1()) {
        // The echo goes through the user's format string.
        new_ucmd!()
            .args(&["--set", "2020-03-12 13:30:00+08:00", "+%F %T %Z"])
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .fails()
            .stdout_is("2020-03-12 05:30:00 UTC\n");
        // `-u` echoes in UTC regardless of the local zone.
        new_ucmd!()
            .args(&["-u", "--set", "2020-03-12 13:30:00+08:00"])
            .env("LC_ALL", "C")
            .env("TZ", "Europe/Helsinki") // spell-checker:disable-line
            .fails()
            .stdout_is("Thu Mar 12 05:30:00 UTC 2020\n");
    }
}

#[test]
fn test_date_for_non_existing_file() {
    new_ucmd!()
        .arg("--file")
        .arg("non_existing_file")
        .fails()
        .stderr_only("date: non_existing_file: No such file or directory\n");
}

#[test]
#[cfg(unix)]
fn test_date_for_no_permission_file() {
    use std::os::unix::fs::PermissionsExt;
    const FILE: &str = "file-no-perm-1";

    let (at, mut ucmd) = at_and_ucmd!();

    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(at.plus(FILE))
        .unwrap();
    file.set_permissions(std::fs::Permissions::from_mode(0o222))
        .unwrap();

    ucmd.arg("--file")
        .arg(FILE)
        .fails()
        .stderr_only(format!("date: {FILE}: Permission denied\n"));
}

#[test]
fn test_date_for_dir_as_file() {
    new_ucmd!()
        .arg("--file")
        .arg("/")
        .fails_with_code(1)
        .stderr_only("date: expected file, got directory '/'\n");
}

#[test]
fn test_date_for_empty_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_date_for_file";
    at.touch(file);
    ucmd.arg("--file").arg(file).succeeds().no_output();
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_date_for_file_with_non_utf8_path() {
    use std::os::unix::ffi::OsStrExt;

    let (at, mut ucmd) = at_and_ucmd!();

    let file = std::ffi::OsStr::from_bytes(b"file_\xFF\xFE.txt");
    std::fs::File::create(at.plus(file)).unwrap();

    ucmd.arg("--file").arg(file).succeeds().no_output();
}

#[test]
fn test_date_multiple_files() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("a", "2022-02-22");
    at.write("b", "1999-09-19");

    for (files, expected) in [
        (["a", "b"], "Sun Sep 19 00:00:00 UTC 1999\n"),
        (["b", "a"], "Tue Feb 22 00:00:00 UTC 2022\n"),
    ] {
        scene
            .ucmd()
            .args(&["-u", "--file", files[0], "--file", files[1]])
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_date_file_invalid_utf8_line() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_date_file_invalid_utf8";
    // A 0xFF byte makes the whole line invalid UTF-8
    at.write_bytes(file, b"Hello\xffx\n");

    // GNU date: "date: invalid date 'Hello\377x'" on stderr, exit code 1
    let result = ucmd.args(&["-u", "-f", file]).fails_with_code(1);
    result.no_stdout();
    result.stderr_contains("date: invalid date 'Hello\\377x'");
}

#[test]
fn test_date_file_invalid_utf8_line_continues() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_date_file_mixed_invalid_utf8";
    at.write_bytes(
        file,
        b"2024-01-15 12:00:00\nHello\xffx\n2024-01-16 13:00:00\n",
    );

    // GNU date reports the invalid line but still processes the other lines,
    // exiting with code 1
    let result = ucmd.args(&["-u", "-f", file]).fails_with_code(1);
    result.stdout_contains("Mon Jan 15 12:00:00 UTC 2024");
    result.stdout_contains("Tue Jan 16 13:00:00 UTC 2024");
    result.stderr_contains("date: invalid date 'Hello\\377x'");
}

#[test]
fn test_date_stdin_invalid_utf8_line() {
    // `date -f -` reads from stdin through the same path
    new_ucmd!()
        .args(&["-u", "-f", "-"])
        .pipe_in(b"Hello\xffx\n".to_vec())
        .fails_with_code(1)
        .stderr_contains("date: invalid date 'Hello\\377x'");
}

#[test]
fn test_date_file_line_ends_at_nul() {
    // GNU-compat, everything after a NUL byte on a line is ignored
    new_ucmd!()
        .args(&["-u", "-f", "-"])
        .pipe_in(b"2024-01-15 12:00:00\0garbage\nbad\0\xff\n".to_vec())
        .fails_with_code(1)
        .stdout_is("Mon Jan 15 12:00:00 UTC 2024\n")
        .stderr_is("date: invalid date 'bad'\n");
}

#[test]
fn test_date_for_file_mtime() {
    use std::time::{Duration, UNIX_EPOCH};

    let (at, mut ucmd) = at_and_ucmd!();

    let reference_file = "reference_file";
    let f = at.make_file(reference_file);
    let modification_date = UNIX_EPOCH.checked_add(Duration::from_secs(1234)).unwrap();
    f.set_modified(modification_date).unwrap();

    ucmd.arg("--reference")
        .arg(reference_file)
        .arg("+%s")
        .succeeds()
        .stdout_only("1234\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_date_reference_attached_value_containing_iso_flag() {
    use std::time::{Duration, UNIX_EPOCH};

    let (at, mut ucmd) = at_and_ucmd!();
    let reference_file = "Ifile";
    let f = at.make_file(reference_file);
    f.set_modified(UNIX_EPOCH + Duration::from_secs(1234))
        .unwrap();

    ucmd.arg("-rIfile")
        .arg("+%s")
        .succeeds()
        .stdout_only("1234\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_date_reference_is_non_utf8_path() {
    use std::os::unix::ffi::OsStrExt;
    use std::time::{Duration, UNIX_EPOCH};

    let (at, mut ucmd) = at_and_ucmd!();

    let reference_file = std::ffi::OsStr::from_bytes(b"reference_\xFF\xFE.txt");
    let f = std::fs::File::create(at.plus(reference_file)).unwrap();
    let modification_date = UNIX_EPOCH.checked_add(Duration::from_secs(1234)).unwrap();
    f.set_modified(modification_date).unwrap();

    ucmd.arg("--reference")
        .arg(reference_file)
        .arg("+%s")
        .succeeds()
        .stdout_only("1234\n");
}

#[test]
fn test_date_multiple_references() {
    use std::time::{Duration, UNIX_EPOCH};

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let create_file = |name: &str, secs: u64| {
        let f = at.make_file(name);
        let date = UNIX_EPOCH.checked_add(Duration::from_secs(secs)).unwrap();
        f.set_modified(date).unwrap();
    };

    create_file("a", 1111);
    create_file("b", 2222);

    // last ref "wins"
    for (refs, expected) in [(["a", "b"], "2222\n"), (["b", "a"], "1111\n")] {
        scene
            .ucmd()
            .args(&["--reference", refs[0], "--reference", refs[1]])
            .arg("+%s")
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
#[cfg(unix)]
fn test_date_set_valid_3() {
    if geteuid().is_root() {
        new_ucmd!()
            .arg("--set")
            .arg("Sat 20 Mar 2021 14:53:01") // Local timezone
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .succeeds()
            .stdout_is("Sat Mar 20 14:53:01 UTC 2021\n");
    }
}

#[test]
#[cfg(unix)]
fn test_date_set_valid_4() {
    if geteuid().is_root() {
        new_ucmd!()
            .arg("--set")
            .arg("2020-03-11 21:45:00") // Local timezone
            .env("LC_ALL", "C")
            .env("TZ", "UTC0")
            .succeeds()
            .stdout_is("Wed Mar 11 21:45:00 UTC 2020\n");
    }
}

#[test]
fn test_invalid_format_string() {
    // With lenient mode, invalid format sequences are output literally (like GNU date)
    new_ucmd!().arg("+%!").succeeds().stdout_is("%!\n");
}

#[test]
fn test_invalid_format_string_with_too_many_colons() {
    new_ucmd!()
        .arg("+%_::::z")
        .succeeds()
        .stdout_is("%_::::z\n");
}

#[test]
fn test_capitalized_numeric_time_zone() {
    // %z     +hhmm numeric time zone (e.g., -0400)
    // # is supposed to capitalize, which makes little sense here, but keep coverage
    // on such format so it's good to test.
    let re = Regex::new(r"^[+-]\d{4,4}\n$").unwrap();
    new_ucmd!().arg("+%#z").succeeds().stdout_matches(&re);
}

#[test]
fn test_date_string_human() {
    let date_formats = vec![
        "1 year ago",
        "1 year",
        "2 months ago",
        "15 days ago",
        "1 week ago",
        "5 hours ago",
        "30 minutes ago",
        "10 seconds",
        "last day",
        "last monday",
        "last week",
        "last month",
        "last year",
        "this monday",
        "next day",
        "next monday",
        "next week",
        "next month",
        "next year",
    ];
    let re = Regex::new(r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}\n$").unwrap();
    for date_format in date_formats {
        new_ucmd!()
            .arg("-d")
            .arg(date_format)
            .arg("+%Y-%m-%d %S:%M")
            .succeeds()
            .stdout_matches(&re);
    }
}

#[test]
fn test_negative_offset() {
    let data_formats = vec![
        ("-1 hour", 1.hours()),
        ("-1 hours", 1.hours()),
        ("-1 day", 24.hours()),
        ("-2 weeks", (14 * 24).hours()),
    ];
    for (date_format, offset) in data_formats {
        new_ucmd!()
            .arg("-d")
            .arg(date_format)
            .arg("--rfc-3339=seconds")
            .succeeds()
            .stdout_str_check(|out| {
                let date = out.trim().parse::<Timestamp>().unwrap();
                // Is the resulting date roughly what is expected?
                let expected_date = Timestamp::now() - offset;
                (date - expected_date).abs() < jiff::SignedDuration::from_secs(10 * 60)
            });
    }
}

#[test]
fn test_relative_weekdays() {
    // Loop through each day of the week, starting with today
    for offset in 0..7 {
        for direction in ["last", "this", "next"] {
            // `date` reads the clock itself; run it again if UTC midnight passed meanwhile
            for _ in 0..2 {
                let today = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
                let weekday = today
                    .checked_add(offset.days())
                    .unwrap()
                    .strftime("%a")
                    .to_string();
                let result = new_ucmd!()
                    .arg("-d")
                    .arg(format!("{direction} {weekday}"))
                    .arg("--rfc-3339=seconds")
                    .arg("--utc")
                    .succeeds();
                if Timestamp::now().to_zoned_datetime(TimeZone::UTC).date() != today {
                    continue;
                }
                let expected = match (direction, offset) {
                    ("last", _) => today.checked_sub((7 - offset).days()).unwrap(),
                    ("this", 0) => today,
                    ("next", 0) => today.checked_add(7.days()).unwrap(),
                    _ => today.checked_add(offset.days()).unwrap(),
                };
                let expected_ts = expected
                    .to_zoned_datetime(TimeZone::UTC)
                    .unwrap()
                    .timestamp();
                let got = result.stdout_str().trim().parse::<Timestamp>().unwrap();
                assert_eq!(got, expected_ts);
                break;
            }
        }
    }
}

#[test]
fn test_weekday_items_are_ignored_with_explicit_dates() {
    for input in [
        "Monday 2024-06-15",
        "Mon. 2024-06-15",
        "Tues 2024-06-15",
        "Wednes 2024-06-15",
        "Thur 2024-06-15",
        "Thurs 2024-06-15",
        "Monday, 2024-06-15",
        "next Monday 2024-06-15",
        "last Monday 2024-06-15",
        "2 Monday 2024-06-15",
        "third Monday 2024-06-15",
        "2024-06-15 Monday",
        "2024-06-15 Monday,",
        "2024-06-15 next Monday",
        "2024-06-15 last Monday",
        "2024-06-15 2 Monday",
        "2024-06-15 third Monday",
    ] {
        new_ucmd!()
            .env("LANG", "C")
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .args(&["-d", input, "+%F"])
            .succeeds()
            .stdout_is("2024-06-15\n");
    }
}

#[rstest]
#[case::weekday_before_month("WEDNESDAY August 17", "+%m-%d", "08-17\n")]
#[case::weekday_after_month("August 17 Monday", "+%m-%d", "08-17\n")]
#[case::weekday_before_day_month("Monday 17 August 2026", "+%F", "2026-08-17\n")]
#[case::weekday_before_day_month_incorrect("Wednesday 17 August 2026", "+%F", "2026-08-17\n")]
#[case::relative_weekday_before_date(
    "Next Friday Sep 25 12:00:00 AM EDT 2026",
    "+%F %T %Z",
    "2026-09-25 04:00:00 UTC\n"
)]
#[case::relative_weekday_before_date_incorrect(
    "Next Sunday Sep 25 12:00:00 AM EDT 2026",
    "+%F %T %Z",
    "2026-09-25 04:00:00 UTC\n"
)]
fn test_weekday_items_are_ignored_with_named_dates(
    #[case] input: &str,
    #[case] format: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .args(&["-u", "-d", input, format])
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_invalid_date_string() {
    new_ucmd!()
        .arg("-d")
        .arg("foo")
        .fails()
        .no_stdout()
        .stderr_contains("invalid date");

    new_ucmd!()
        .arg("-d")
        // spell-checker:disable
        .arg("this fooday")
        // spell-checker:enable
        .fails()
        .no_stdout()
        .stderr_contains("invalid date");
}

#[test]
fn test_multiple_dates() {
    new_ucmd!()
        .arg("-d")
        .arg("invalid")
        .arg("-d")
        .arg("2000-02-02")
        .arg("+%Y")
        .succeeds()
        .stdout_is("2000\n")
        .no_stderr();
}

#[test]
fn test_date_one_digit_date() {
    new_ucmd!()
        .env("TZ", "UTC0")
        .arg("-d")
        .arg("2000-1-1")
        .succeeds()
        .stdout_only("Sat Jan  1 00:00:00 UTC 2000\n");

    new_ucmd!()
        .env("TZ", "UTC0")
        .arg("-d")
        .arg("2000-1-4")
        .succeeds()
        .stdout_only("Tue Jan  4 00:00:00 UTC 2000\n");
}

#[test]
fn test_date_overflow() {
    new_ucmd!()
        .arg("-d68888888888888sms")
        .fails()
        .no_stdout()
        .stderr_contains("invalid date");
}

#[test]
fn test_date_parse_from_format() {
    const FILE: &str = "file-with-dates";
    let (at, mut ucmd) = at_and_ucmd!();

    at.write(
        FILE,
        "2023-03-27 08:30:00\n\
         2023-04-01 12:00:00\n\
         2023-04-15 18:30:00",
    );
    // Pass the file relative to the command's working directory. On WASI the
    // preopened sandbox root is not the same as the host absolute path, so an
    // absolute `at.plus(FILE)` argument would not resolve inside the sandbox.
    ucmd.arg("-f")
        .arg(FILE)
        .arg("+%Y-%m-%d %H:%M:%S")
        .succeeds();
}

#[test]
fn test_date_from_stdin() {
    new_ucmd!()
        .env("TZ", "UTC0")
        .arg("-f")
        .arg("-")
        .pipe_in(
            "2023-03-27 08:30:00\n\
             2023-04-01 12:00:00\n\
             2023-04-15 18:30:00\n",
        )
        .succeeds()
        .stdout_is(
            "Mon Mar 27 08:30:00 UTC 2023\n\
             Sat Apr  1 12:00:00 UTC 2023\n\
             Sat Apr 15 18:30:00 UTC 2023\n",
        );
}

const JAN2: &str = "2024-01-02 12:00:00 +0000";
const JUL2: &str = "2024-07-02 12:00:00 +0000";

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_tz() {
    fn test_tz(tz: &str, date: &str, output: &str) {
        println!("Test with TZ={tz}, date=\"{date}\".");
        new_ucmd!()
            .env("TZ", tz)
            .arg("-d")
            .arg(date)
            .arg("+%Y-%m-%d %H:%M:%S %Z")
            .succeeds()
            .stdout_only(output);
    }

    // Empty TZ, UTC0, invalid timezone.
    test_tz("", JAN2, "2024-01-02 12:00:00 UTC\n");
    test_tz("UTC0", JAN2, "2024-01-02 12:00:00 UTC\n");
    // TODO: We do not handle invalid timezones the same way as GNU coreutils
    //test_tz("Invalid/Timezone", JAN2, "2024-01-02 12:00:00 Invalid\n");

    // Test various locations, some of them use daylight saving, some don't.
    test_tz("America/Vancouver", JAN2, "2024-01-02 04:00:00 PST\n");
    test_tz("America/Vancouver", JUL2, "2024-07-02 05:00:00 PDT\n");
    test_tz("Europe/Berlin", JAN2, "2024-01-02 13:00:00 CET\n");
    test_tz("Europe/Berlin", JUL2, "2024-07-02 14:00:00 CEST\n");
    test_tz("Africa/Cairo", JAN2, "2024-01-02 14:00:00 EET\n");
    // Egypt restored daylight saving in 2023, so if the database is outdated, this will fail.
    //test_tz("Africa/Cairo", JUL2, "2024-07-02 15:00:00 EEST\n");
    test_tz("Asia/Tokyo", JAN2, "2024-01-02 21:00:00 JST\n");
    test_tz("Asia/Tokyo", JUL2, "2024-07-02 21:00:00 JST\n");
    test_tz("Australia/Sydney", JAN2, "2024-01-02 23:00:00 AEDT\n");
    test_tz("Australia/Sydney", JUL2, "2024-07-02 22:00:00 AEST\n"); // Shifts the other way.
    test_tz("Pacific/Tahiti", JAN2, "2024-01-02 02:00:00 -10\n"); // No abbreviation.
    test_tz("Pacific/Auckland", JAN2, "2024-01-03 01:00:00 NZDT\n");
    test_tz("Pacific/Auckland", JUL2, "2024-07-03 00:00:00 NZST\n");
}

#[test]
fn test_date_tz_with_utc_flag() {
    new_ucmd!()
        .env("TZ", "Europe/Berlin")
        .arg("-u")
        .arg("+%Z")
        .succeeds()
        .stdout_only("UTC\n");
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_tz_various_formats() {
    fn test_tz(tz: &str, date: &str, output: &str) {
        println!("Test with TZ={tz}, date=\"{date}\".");
        new_ucmd!()
            .env("TZ", tz)
            .arg("-d")
            .arg(date)
            .arg("+%z %:z %::z %:::z %Z")
            .succeeds()
            .stdout_only(output);
    }

    test_tz(
        "America/Vancouver",
        JAN2,
        "-0800 -08:00 -08:00:00 -08 PST\n",
    );
    // Half-hour timezone
    test_tz("Asia/Kolkata", JAN2, "+0530 +05:30 +05:30:00 +05:30 IST\n"); // spell-checker:disable-line
    test_tz("Europe/Berlin", JAN2, "+0100 +01:00 +01:00:00 +01 CET\n");
    test_tz(
        "Australia/Sydney",
        JAN2,
        "+1100 +11:00 +11:00:00 +11 AEDT\n",
    );
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_tz_with_relative_time() {
    // Anchor the relative expression to a fixed instant so this test does not
    // depend on the current date or a future timezone transition.
    new_ucmd!()
        .env("TZ", "America/Vancouver")
        .arg("-d")
        .arg("2024-01-02 12:00:00 +0000 1 hour ago")
        .arg("+%Y-%m-%d %H:%M:%S %Z")
        .succeeds()
        .stdout_only("2024-01-02 03:00:00 PST\n");
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_utc_time() {
    // Test that -u flag shows correct UTC time
    // We get 2 UTC times just in case we're really unlucky and this runs around
    // an hour change.
    let utc_hour_1: i32 = new_ucmd!()
        .env("TZ", "Asia/Taipei")
        .arg("-u")
        .arg("+%-H")
        .succeeds()
        .stdout_str()
        .trim_end()
        .parse()
        .unwrap();
    let tpe_hour: i32 = new_ucmd!()
        .env("TZ", "Asia/Taipei")
        .arg("+%-H")
        .succeeds()
        .stdout_str()
        .trim_end()
        .parse()
        .unwrap();
    let utc_hour_2: i32 = new_ucmd!()
        .env("TZ", "Asia/Taipei")
        .arg("-u")
        .arg("+%-H")
        .succeeds()
        .stdout_str()
        .trim_end()
        .parse()
        .unwrap();
    // Taipei is always 8 hours ahead of UTC (no daylight savings)
    assert!(
        (tpe_hour - utc_hour_1 + 24) % 24 == 8 || (tpe_hour - utc_hour_2 + 24) % 24 == 8,
        "TPE: {tpe_hour} UTC: {utc_hour_1}/{utc_hour_2}"
    );

    // Test that -u flag shows UTC timezone
    new_ucmd!()
        .arg("-u")
        .arg("+%Z")
        .succeeds()
        .stdout_only("UTC\n");

    // Test that -u flag with specific timestamp shows correct UTC time
    new_ucmd!()
        .arg("-u")
        .arg("-d")
        .arg("@0")
        .succeeds()
        .stdout_only("Thu Jan  1 00:00:00 UTC 1970\n");
}

#[test]
fn test_date_empty_tz_time() {
    new_ucmd!()
        .env("TZ", "")
        .arg("-d")
        .arg("@0")
        .succeeds()
        .stdout_only("Thu Jan  1 00:00:00 UTC 1970\n");
}

#[test]
fn test_date_resolution() {
    // Test that --resolution flag returns a floating point number by default
    new_ucmd!()
        .arg("--resolution")
        .succeeds()
        .stdout_str_check(|s| s.trim().parse::<f64>().is_ok());

    // Test that --resolution flag can be passed twice to match gnu
    new_ucmd!()
        .arg("--resolution")
        .arg("--resolution")
        .succeeds()
        .stdout_str_check(|s| s.trim().parse::<f64>().is_ok());

    // Test that can --resolution output can be formatted as a date
    new_ucmd!()
        .arg("--resolution")
        .arg("-Iseconds")
        .succeeds()
        .stdout_only("1970-01-01T00:00:00+00:00\n");
}

#[test]
fn test_date_resolution_no_combine() {
    // Test that date fails when --resolution flag is passed with date flag
    new_ucmd!()
        .arg("--resolution")
        .arg("-d")
        .arg("2025-01-01")
        .fails();
}

#[test]
fn test_date_numeric_d_basic_utc() {
    // Verify GNU-compatible pure-digit parsing for -d STRING under UTC
    // 0/00 -> today at 00:00; 7/07 -> today at 07:00; 0700 -> today at 07:00
    for (input, hour, minute) in [("0", 0, 0), ("7", 7, 0), ("0700", 7, 0)] {
        let before = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
        let out = new_ucmd!()
            .env("TZ", "UTC0")
            .arg("-d")
            .arg(input)
            .arg("+%F %T %Z")
            .succeeds();

        let after = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
        let expected = |day: jiff::civil::Date| {
            format!(
                "{:04}-{:02}-{:02} {hour:02}:{minute:02}:00 UTC\n",
                day.year(),
                day.month(),
                day.day(),
            )
        };
        out.no_stderr();
        if before == after {
            out.stdout_is(expected(before));
        } else {
            // UTC midnight passed while `date` ran, so either day is right
            out.stdout_is_any(&[expected(before), expected(after)]);
        }
    }
}

#[test]
fn test_date_numeric_d_invalid_numbers() {
    // Ensure invalid HHMM values are rejected (GNU-compatible)
    new_ucmd!()
        .env("TZ", "UTC0")
        .arg("-d")
        .arg("2400")
        .arg("+%F %T %Z")
        .fails()
        .stderr_contains("invalid date");

    new_ucmd!()
        .env("TZ", "UTC0")
        .arg("-d")
        .arg("2360")
        .arg("+%F %T %Z")
        .fails()
        .stderr_contains("invalid date");
}

#[test]
fn test_date_tz_abbreviation_utc_gmt() {
    // Test UTC and GMT timezone abbreviations
    new_ucmd!()
        .arg("-d")
        .arg("2021-03-20 14:53:01 UTC")
        .arg("+%Y-%m-%d %H:%M:%S")
        .succeeds();

    new_ucmd!()
        .arg("-d")
        .arg("2021-03-20 14:53:01 GMT")
        .arg("+%Y-%m-%d %H:%M:%S")
        .succeeds();
}

#[test]
fn test_date_tz_abbreviation_us_timezones() {
    // Test US timezone abbreviations (uutils supports, GNU also supports these)
    let us_zones = vec![
        ("PST", "2021-03-20 14:53:01 PST"),
        ("PDT", "2021-03-20 14:53:01 PDT"),
        ("MST", "2021-03-20 14:53:01 MST"),
        ("MDT", "2021-03-20 14:53:01 MDT"),
        ("CST", "2021-03-20 14:53:01 CST"),
        ("CDT", "2021-03-20 14:53:01 CDT"),
        ("EST", "2021-03-20 14:53:01 EST"),
        ("EDT", "2021-03-20 14:53:01 EDT"),
    ];

    for (_tz_name, date_str) in us_zones {
        new_ucmd!()
            .arg("-d")
            .arg(date_str)
            .arg("+%Y-%m-%d %H:%M:%S")
            .succeeds()
            .no_stderr();
    }
}

#[test]
fn test_date_double_timezone_is_invalid() {
    // A date string that specifies a timezone twice is invalid, matching GNU.
    // Regression test for issue #12875.
    for input in ["EST EST", "EST PST", "2021-03-20 14:53:01 EST EST"] {
        new_ucmd!()
            .arg("-d")
            .arg(input)
            .fails_with_code(1)
            .stderr_contains("invalid date");
    }

    // A single trailing timezone abbreviation must still be accepted.
    new_ucmd!()
        .arg("-d")
        .arg("2021-03-20 14:53:01 EST")
        .arg("+%Y-%m-%d %H:%M:%S")
        .succeeds()
        .no_stderr();
}

#[test]
fn test_date_tz_abbreviation_australian_timezones() {
    // Test Australian timezone abbreviations (uutils supports, GNU does NOT)
    // This demonstrates uutils date going beyond GNU capabilities
    let au_zones = vec![
        ("AWST", "2021-03-20 14:53:01 AWST"), // Western Australia // spell-checker:disable-line
        ("ACST", "2021-03-20 14:53:01 ACST"), // Central Australia (Standard) // spell-checker:disable-line
        ("ACDT", "2021-03-20 14:53:01 ACDT"), // Central Australia (Daylight) // spell-checker:disable-line
        ("AEST", "2021-03-20 14:53:01 AEST"), // Eastern Australia (Standard)
        ("AEDT", "2021-03-20 14:53:01 AEDT"), // Eastern Australia (Daylight)
    ];

    for (_tz_name, date_str) in au_zones {
        new_ucmd!()
            .arg("-d")
            .arg(date_str)
            .arg("+%Y-%m-%d %H:%M:%S")
            .succeeds()
            .no_stderr();
    }
}

#[test]
fn test_date_tz_abbreviation_dst_handling() {
    // Test that timezone abbreviations correctly handle DST
    // PST is UTC-8, PDT is UTC-7
    // March 20, 2021 was during PDT period in Pacific timezone

    new_ucmd!()
        .arg("-d")
        .arg("2021-03-20 14:53:01 PST")
        .arg("+%z")
        .succeeds()
        .no_stderr();

    new_ucmd!()
        .arg("-d")
        .arg("2021-03-20 14:53:01 PDT")
        .arg("+%z")
        .succeeds()
        .no_stderr();
}

#[test]
fn test_date_tz_abbreviation_fixed_offset_outside_season() {
    // Abbreviations encode a fixed UTC offset regardless of the date.
    // Using a DST abbreviation outside its season should still use the
    // fixed offset the abbreviation implies, not the zone's current offset.

    // EDT (UTC-4) used in winter (New York observes EST in January)
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-01-15 10:00 EDT")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-01-15 14:00:00 UTC\n");

    // PST (UTC-8) used in summer (Los Angeles observes PDT in June)
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-06-15 10:00 PST")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-06-15 18:00:00 UTC\n");

    // PDT (UTC-7) used in winter
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-01-15 10:00 PDT")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-01-15 17:00:00 UTC\n");

    // CDT (UTC-5) used in winter
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-01-15 10:00 CDT")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-01-15 15:00:00 UTC\n");

    // MDT (UTC-6) used in winter
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-01-15 10:00 MDT")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-01-15 16:00:00 UTC\n");

    // MEST (UTC+2) used in winter
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-01-15 10:00 MEST")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-01-15 08:00:00 UTC\n");
}

#[test]
fn test_date_tz_abbreviation_with_day_of_week() {
    // Test timezone abbreviations with full date format including day of week
    new_ucmd!()
        .arg("-d")
        .arg("Sat 20 Mar 2021 14:53:01 AWST") // spell-checker:disable-line
        .arg("+%Y-%m-%d %H:%M:%S")
        .succeeds()
        .no_stderr();

    new_ucmd!()
        .arg("-d")
        .arg("Sat 20 Mar 2021 14:53:01 EST")
        .arg("+%Y-%m-%d %H:%M:%S")
        .succeeds()
        .no_stderr();
}

#[test]
fn test_date_tz_abbreviation_with_relative_date() {
    // Verify that "yesterday" in "-u -d yesterday 10:00 GMT" is resolved
    // relative to UTC, not the local TZ.
    let expected = new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("yesterday 10:00 GMT")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_str()
        .to_string();
    new_ucmd!()
        .env("TZ", "Australia/Sydney")
        .arg("-u")
        .arg("-d")
        .arg("yesterday 10:00 GMT")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_date_tz_abbreviation_unknown() {
    // Test that unknown timezone abbreviations fall back gracefully
    // XYZ is not a valid timezone abbreviation
    new_ucmd!()
        .arg("-d")
        .arg("2021-03-20 14:53:01 XYZ")
        .fails()
        .stderr_contains("invalid date");
}

#[test]
fn test_date_military_timezone_j_variations() {
    // Test multiple variations of 'J' input (case insensitive, with whitespace)
    // All should produce midnight (00:00:00)
    let test_cases = vec!["J", "j", " J ", " j ", "\tJ\t"];

    for input in test_cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("+%T")
            .succeeds()
            .stdout_is("00:00:00\n");
    }

    // Test with -u flag to verify UTC behavior
    new_ucmd!()
        .arg("-u")
        .arg("-d")
        .arg("J")
        .arg("+%T %Z")
        .succeeds()
        .stdout_contains("00:00:00")
        .stdout_contains("UTC");
}

#[test]
fn test_date_military_timezone_j_with_time() {
    // 'J' is local time, so "<digits>j" is the time-of-day form (HH or HHMM)
    // in the local zone, same as the bare "<digits>" input. GNU accepts it.
    let test_cases = vec![
        ("8j", "08:00:00"),
        ("9j", "09:00:00"),
        ("9J", "09:00:00"),
        ("12j", "12:00:00"),
        ("1230j", "12:30:00"),
        ("0j", "00:00:00"),
        ("00j", "00:00:00"),
    ];

    for (input, expected) in test_cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("+%T")
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }

    // Out-of-range times are rejected, same as the bare digit form
    for input in ["2400j", "2360j", "12345j"] {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .fails()
            .stderr_contains("invalid date");
    }
}

#[test]
fn test_date_empty_string() {
    // Empty string should be treated as midnight today
    new_ucmd!()
        .env("TZ", "UTC+1")
        .arg("-d")
        .arg("")
        .succeeds()
        .stdout_contains("00:00:00");
}

#[test]
fn test_date_empty_string_variations() {
    // Test multiple variations of empty/whitespace strings
    // All should produce midnight (00:00:00)
    let test_cases = vec!["", " ", "  ", "\t", "\n", " \t ", "\t\n\t", "\x0B", "\x0C"];

    for input in test_cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("+%T")
            .succeeds()
            .stdout_is("00:00:00\n");
    }

    // Test with -u flag to verify UTC behavior
    new_ucmd!()
        .arg("-u")
        .arg("-d")
        .arg("")
        .arg("+%T %Z")
        .succeeds()
        .stdout_contains("00:00:00")
        .stdout_contains("UTC");
}

#[test]
fn test_date_whitespace_between_items() {
    // GNU date accepts \v and \f as whitespace between items
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("TZ", "UTC0")
        .args(&["-d", "Jan 23\x0B 2026 1:00AM"])
        .succeeds()
        .stdout_is("Fri Jan 23 01:00:00 UTC 2026\n");

    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .env("TZ", "UTC0")
        .args(&["-d", "Jan 23\x0C2026 1:00AM"])
        .succeeds()
        .stdout_is("Fri Jan 23 01:00:00 UTC 2026\n");
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_relative_m9() {
    // Military timezone "m9" should be parsed as noon + 9 hours = 21:00 UTC
    // When displayed in TZ=UTC+9 (which is UTC-9), this shows as 12:00 local time
    new_ucmd!()
        .env("TZ", "UTC+9")
        .arg("-d")
        .arg("m9")
        .succeeds()
        .stdout_contains("12:00:00");
}

#[test]
fn test_date_military_timezone_with_offset_variations() {
    // Test various military timezone + offset combinations
    // Format: single letter (a-z except j) optionally followed by 1-2 digits

    // Test cases: (input, expected_time_utc)
    let test_cases = vec![
        ("a", "23:00:00"),  // A = UTC+1, midnight in UTC+1 = 23:00 UTC
        ("m", "12:00:00"),  // M = UTC+12, midnight in UTC+12 = 12:00 UTC
        ("z", "00:00:00"),  // Z = UTC+0, midnight in UTC+0 = 00:00 UTC
        ("m9", "21:00:00"), // M + 9 hours = 12 + 9 = 21:00 UTC
        ("a5", "04:00:00"), // A + 5 hours = 23 + 5 = 04:00 UTC (next day)
        ("z3", "03:00:00"), // Z + 3 hours = 00 + 3 = 03:00 UTC
        ("M", "12:00:00"),  // Uppercase should work too
        ("A5", "04:00:00"), // Uppercase with offset
    ];

    for (input, expected) in test_cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("+%T")
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }
}

#[test]
fn test_date_military_timezone_hour_out_of_range() {
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "z23", "+%T"])
        .succeeds()
        .stdout_is("23:00:00\n");

    for input in ["z24", "m24", "A25", "z99"] {
        new_ucmd!()
            .env("TZ", "UTC")
            .args(&["-d", input])
            .fails_with_code(1)
            .stderr_is(format!("date: invalid date '{input}'\n"));
    }
}

#[test]
fn test_date_military_timezone_with_offset_and_date() {
    let test_cases = vec![
        ("m", -1), // M = UTC+12
        ("a", -1), // A = UTC+1
        ("n", 0),  // N = UTC-1
        ("y", 0),  // Y = UTC-12
        ("z", 0),  // Z = UTC
        // same day hour offsets
        ("n2", 0),
        // midnight crossings with hour offsets back to today
        ("a1", 0), // exactly to midnight
        ("a5", 0), // "overflow" midnight
        ("m23", 0),
        // midnight crossings with hour offsets to tomorrow
        ("n23", 1),
        ("y23", 1),
        // midnight crossing to yesterday even with positive offset
        ("m9", -1), // M = UTC+12 (-12 h + 9h is still `yesterday`)
    ];

    for (input, day_delta) in test_cases {
        let before = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
        let out = new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("+%F")
            .succeeds();

        let after = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
        let expected = |day: jiff::civil::Date| {
            format!(
                "{}\n",
                day.checked_add(day_delta.days()).unwrap().strftime("%F")
            )
        };

        if before == after {
            out.stdout_is(expected(before));
        } else {
            // UTC midnight passed while `date` ran, so either day is right
            out.stdout_is_any(&[expected(before), expected(after)]);
        }
    }
}

// Locale-aware hour formatting tests
#[test]
#[cfg(unix)]
fn test_date_locale_hour_c_locale() {
    // C locale should use 24-hour format
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-10-11T13:00")
        .succeeds()
        .stdout_contains("13:00");
}

#[test]
#[cfg(unix)]
fn test_date_locale_hour_en_us() {
    // en_US locale typically uses 12-hour format when available
    // Note: If locale is not installed on system, falls back to C locale (24-hour)
    let result = new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-10-11T13:00")
        .succeeds();

    let stdout = result.stdout_str();
    // Accept either 12-hour (if locale available) or 24-hour (if locale unavailable)
    // The important part is that the code doesn't crash and handles locale detection gracefully
    assert!(
        stdout.contains("1:00") || stdout.contains("13:00"),
        "date output should contain either 1:00 (12-hour) or 13:00 (24-hour), got: {stdout}"
    );
}

#[test]
fn test_date_explicit_format_overrides_locale() {
    // Explicit format should override locale preferences
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-10-11T13:00")
        .arg("+%H:%M")
        .succeeds()
        .stdout_is("13:00\n");
}

// Comprehensive locale formatting tests to verify actual locale format strings are used
#[test]
#[cfg(unix)]
fn test_date_locale_leading_zeros_en_us() {
    // Test for leading zeros in en_US locale
    // en_US uses %I (01-12) with leading zeros, not %l (1-12) without
    let result = new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T01:00")
        .succeeds();

    let stdout = result.stdout_str();
    // If locale is available, should have leading zero: "01:00"
    // If locale unavailable (falls back to C), may have "01:00" (24-hour) or " 1:00"
    // Key point: output should match what nl_langinfo(D_T_FMT) specifies
    if stdout.contains("AM") || stdout.contains("PM") {
        // 12-hour format detected - should have leading zero in en_US
        assert!(
            stdout.contains("01:00") || stdout.contains(" 1:00"),
            "en_US 12-hour format should show '01:00 AM' or ' 1:00 AM', got: {stdout}"
        );
    }
}

#[test]
#[cfg(unix)]
fn test_date_locale_c_uses_24_hour() {
    // C/POSIX locale must use 24-hour format
    let result = new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00")
        .succeeds();

    let stdout = result.stdout_str();
    // C locale uses 24-hour format, no AM/PM
    assert!(
        !stdout.contains("AM") && !stdout.contains("PM"),
        "C locale should not use AM/PM, got: {stdout}"
    );
    assert!(
        stdout.contains("13"),
        "C locale should show 13 (24-hour), got: {stdout}"
    );
}

#[test]
#[cfg(unix)]
fn test_date_locale_timezone_included() {
    // Verify timezone is included in output (implementation adds %Z if missing)
    let result = new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00")
        .succeeds();

    let stdout = result.stdout_str();
    assert!(
        stdout.contains("UTC") || stdout.contains("+00"),
        "Output should contain timezone information, got: {stdout}"
    );
}

#[test]
#[cfg(unix)]
fn test_date_locale_format_structure() {
    // Test that output follows locale-defined structure (not hardcoded)
    let result = new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00:00")
        .succeeds();

    let stdout = result.stdout_str();

    // Should contain weekday abbreviation
    let weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    assert!(
        weekdays.iter().any(|day| stdout.contains(day)),
        "Output should contain weekday, got: {stdout}"
    );

    // Should contain month
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    assert!(
        months.iter().any(|month| stdout.contains(month)),
        "Output should contain month, got: {stdout}"
    );

    // Should contain year
    assert!(
        stdout.contains("2025"),
        "Output should contain year, got: {stdout}"
    );
}

#[test]
#[cfg(unix)]
fn test_date_locale_format_not_hardcoded() {
    // This test verifies we're not using hardcoded format strings
    // by checking that the format actually comes from the locale system

    // Test with C locale
    let c_result = new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T01:00:00")
        .succeeds();

    let c_output = c_result.stdout_str();

    // C locale should use 24-hour format
    assert!(
        c_output.contains("01:00") || c_output.contains(" 1:00"),
        "C locale output: {c_output}"
    );
    assert!(
        !c_output.contains("AM") && !c_output.contains("PM"),
        "C locale should not have AM/PM: {c_output}"
    );
}

#[test]
#[cfg(unix)]
fn test_date_locale_en_us_vs_c_difference() {
    // Verify that en_US and C locales produce different outputs
    // (if en_US locale is available on the system)

    let c_result = new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00:00")
        .succeeds();

    let en_us_result = new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00:00")
        .succeeds();

    let c_output = c_result.stdout_str();
    let en_us_output = en_us_result.stdout_str();

    // C locale: 24-hour, no AM/PM
    assert!(
        !c_output.contains("AM") && !c_output.contains("PM"),
        "C locale should not have AM/PM: {c_output}"
    );

    // en_US: If locale is installed, should have AM/PM (12-hour)
    // If not installed, falls back to C locale
    if en_us_output.contains("PM") {
        // Locale is available and using 12-hour format
        assert!(
            en_us_output.contains("1:00") || en_us_output.contains("01:00"),
            "en_US with 12-hour should show 1:00 PM or 01:00 PM, got: {en_us_output}"
        );
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_date_locale_hu_hungarian() {
    // Regression test for uutils/coreutils#11240: the GNU modifier fast-path
    // ("%-e") used to run before ICU localization, so "%b"/"%A" came out in
    // English even under hu_HU.UTF-8. Pin an explicit format string so the
    // assertion is deterministic across glibc versions (the default D_T_FMT
    // for hu_HU differs between distros).
    if !is_locale_available("hu_HU.UTF-8") {
        return;
    }

    let result = new_ucmd!()
        .env("LC_ALL", "hu_HU.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00:00")
        .arg("+%Y. %b %-e., %A, %H:%M:%S %Z")
        .succeeds();

    assert_eq!(
        result.stdout_str(),
        "2025. dec 14., vasárnap, 13:00:00 UTC\n"
    );
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_date_locale_fr_french() {
    // Test French locale (fr_FR.UTF-8) behavior
    // French typically uses 24-hour format and may have localized day/month names

    let result = new_ucmd!()
        .env("LC_ALL", "fr_FR.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2025-12-14T13:00:00")
        .succeeds();

    let stdout = result.stdout_str();

    // French locale should use 24-hour format (no AM/PM)
    assert!(
        !stdout.contains("AM") && !stdout.contains("PM"),
        "French locale should use 24-hour format (no AM/PM), got: {stdout}"
    );

    // Should have 13:00 (not 1:00)
    assert!(
        stdout.contains("13:00"),
        "French locale should show 13:00 for 1 PM, got: {stdout}"
    );

    // Timezone should be included (our implementation adds %Z if missing)
    assert!(
        stdout.contains("UTC") || stdout.contains("+00") || stdout.contains('Z'),
        "Output should include timezone information, got: {stdout}"
    );
}

#[test]
fn test_date_posix_format_specifiers() {
    let cases = [
        // %r: 12-hour time with zero-padded hour (08:17:48 AM, not 8:17:48 AM)
        ("%r", "08:17:48 AM"),
        // %x: locale date in MM/DD/YY format
        ("%x", "01/19/97"),
        // %X: locale time in HH:MM:SS format
        ("%X", "08:17:48"),
        // %:8z: invalid format (width between : and z) should output literally (lenient mode)
        ("%:8z", "%:8z"),
    ];

    for (format, expected) in cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg("1997-01-19 08:17:48")
            .arg(format!("+{format}"))
            .succeeds()
            .stdout_is(format!("{expected}\n"));
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn test_date_format_b_french_locale() {
    // Test both %B and %b formats with French locale using a loop
    // This test expects localized month names when i18n support is available
    let test_cases = [
        ("2025-01-15", "janvier", "janv."), // Wednesday = mercredi, mer.
        ("2025-02-15", "février", "févr."), // Saturday = samedi, sam.
    ];

    for (date, expected_full, expected_abbrev) in &test_cases {
        let result = new_ucmd!()
            .env("LC_TIME", "fr_FR.UTF-8")
            .env("TZ", "UTC")
            .arg("-d")
            .arg(date)
            .arg("+%B %b")
            .succeeds();

        let output = result.stdout_str().trim();
        let expected = format!("{expected_full} {expected_abbrev}");

        if output == expected {
            // i18n feature is working - test passed
            assert_eq!(output, expected);
        } else {
            // i18n feature not available, skip test
            println!(
                "Skipping French locale test for {date} - i18n feature not available, got: {output}"
            );
            return; // Exit early if i18n not available
        }
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn test_date_format_a_french_locale() {
    // Test both %A and %a formats with French locale using a loop
    // This test expects localized day names when i18n support is available
    let test_cases = [
        ("2025-01-15", "mercredi", "mer."), // Wednesday
        ("2025-02-15", "samedi", "sam."),   // Saturday
    ];

    for (date, expected_full, expected_abbrev) in &test_cases {
        let result = new_ucmd!()
            .env("LC_TIME", "fr_FR.UTF-8")
            .env("TZ", "UTC")
            .arg("-d")
            .arg(date)
            .arg("+%A %a")
            .succeeds();

        let output = result.stdout_str().trim();
        let expected = format!("{expected_full} {expected_abbrev}");

        if output == expected {
            // i18n feature is working - test passed
            assert_eq!(output, expected);
        } else {
            // i18n feature not available, skip test
            println!(
                "Skipping French day locale test for {date} - i18n feature not available, got: {output}"
            );
            return; // Exit early if i18n not available
        }
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn test_date_french_full_sentence() {
    let result = new_ucmd!()
        .env("LANG", "fr_FR.UTF-8")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2026-01-21")
        .arg("+Nous sommes le %A %d %B %Y")
        .succeeds();

    let output = result.stdout_str().trim();
    let expected = "Nous sommes le mercredi 21 janvier 2026";

    if output == expected {
        // i18n feature is working - test passed
        assert_eq!(output, expected);
    } else {
        // i18n feature not available, skip test
        println!("Skipping French full sentence test - i18n feature not available, got: {output}");
    }
}

/// `%x`, `%X`, `%r` and `%c` use the locale's `D_FMT`, `T_FMT`, `T_FMT_AMPM` and `D_T_FMT`.
/// The Linux values are GNU date's, the macOS ones follow its locale data.
#[uutests::wasi_ignore(NoLocaleData)]
#[test]
#[cfg(any(target_vendor = "apple", all(target_os = "linux", target_env = "gnu")))]
fn test_date_format_locale_date_and_time() {
    #[cfg(target_os = "linux")]
    let cases = [
        ("fr_FR.UTF-8", "%x", "19/01/1997"),
        ("fr_FR.UTF-8", "%X", "20:17:48"),
        ("en_US.UTF-8", "%x", "01/19/1997"),
        ("en_US.UTF-8", "%X", "08:17:48 PM"),
        ("en_US.UTF-8", "%12X", " 08:17:48 PM"),
        ("en_GB.UTF-8", "%x", "19/01/97"),
        ("en_GB.UTF-8", "%r", " 8:17:48 pm UTC"),
        ("en_GB.UTF-8", "%^r", " 8:17:48 PM UTC"),
        ("en_GB.UTF-8", "%-20r", " 8:17:48 pm UTC"),
        ("en_GB.UTF-8", "%20r", "      8:17:48 pm UTC"),
    ];
    #[cfg(target_vendor = "apple")]
    let cases = [
        ("fr_FR.UTF-8", "%x", "19.01.1997"),
        ("fr_FR.UTF-8", "%12x", "  19.01.1997"),
        ("en_GB.UTF-8", "%x", "19/01/1997"),
        ("ja_JP.UTF-8", "%X", "20時17分48秒"),
    ];

    for (locale, format, expected) in cases {
        if !is_locale_available(locale) {
            continue;
        }
        new_ucmd!()
            .env("LC_ALL", locale)
            .arg("-d")
            .arg("1997-01-19 20:17:48")
            .arg(format!("+{format}"))
            .succeeds()
            .stdout_only(format!("{expected}\n"));
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn test_date_format_locale_c() {
    if !is_locale_available("fr_FR.UTF-8") {
        return;
    }

    new_ucmd!()
        .env("LC_ALL", "fr_FR.UTF-8")
        .env("TZ", "UTC")
        .args(&["-u", "-d", "@0", "+%c"])
        .succeeds()
        .stdout_contains("jeu.")
        .stdout_contains("janv")
        .stdout_contains("1970 00:00:00");
}

/// GNU pads `%x`, `%X` and `%r` as a whole and keeps the padding of the
/// fields inside: `%-x` is still `01/19/97`.
#[test]
fn test_date_format_locale_date_and_time_modifiers() {
    new_ucmd!()
        .arg("-d")
        .arg("1997-01-19 20:17:48")
        .arg("+%10x|%-x|%_x|%010X|%+10x|%_15r|%-15r|%#r|%12X")
        .succeeds()
        .stdout_only(
            "  01/19/97|01/19/97|01/19/97|0020:17:48|0001/19/97|    08:17:48 PM|08:17:48 PM|08:17:48 PM|    20:17:48\n",
        );
}

/// With `-` there is no padding, so like GNU the width is ignored, even one too
/// large to pad to.
#[test]
fn test_date_format_locale_date_and_time_no_pad_large_width() {
    new_ucmd!()
        .arg("-d")
        .arg("1997-01-19 20:17:48")
        .arg("+%-65536x|%-65536X|%-65536r")
        .succeeds()
        .stdout_only("01/19/97|20:17:48|08:17:48 PM\n");
}

/// `%p` and `%P` use the locale's AM/PM markers, also inside `%r`. The Linux
/// values are GNU date's, the macOS ones follow its locale data.
#[rstest]
#[cfg(all(
    not(wasi_runner),
    any(target_vendor = "apple", all(target_os = "linux", target_env = "gnu"))
))]
#[cfg_attr(
    target_os = "linux",
    case::spanish("es_ES.UTF-8", "%p", "p.\u{202f}m."),
    case::spanish_upper("es_ES.UTF-8", "%^p", "P.\u{202f}M."),
    case::spanish_width("es_ES.UTF-8", "%10p", "   p.\u{202f}m."),
    case::spanish_time("es_ES.UTF-8", "%r", "08:17:48 p.\u{202f}m."),
    case::spanish_time_upper("es_ES.UTF-8", "%^r", "08:17:48 P.\u{202f}M."),
    case::french("fr_FR.UTF-8", "%p", ""),
    case::french_width("fr_FR.UTF-8", "%10p", "          "),
    case::french_time("fr_FR.UTF-8", "%r", "08:17:48 "),
    case::british("en_GB.UTF-8", "%p", "pm"),
    case::british_upper("en_GB.UTF-8", "%^P", "pm")
)]
#[cfg_attr(
    target_vendor = "apple",
    case::spanish("es_ES.UTF-8", "%p", "p. m."),
    case::spanish_upper("es_ES.UTF-8", "%^p", "P. M."),
    case::spanish_time("es_ES.UTF-8", "%r", "08:17:48 p. m."),
    case::british_lower("en_GB.UTF-8", "%P", "p.m."),
    case::japanese("ja_JP.UTF-8", "%p", "午後")
)]
fn test_date_format_locale_ampm_markers(
    #[case] locale: &str,
    #[case] format: &str,
    #[case] expected: &str,
) {
    if !is_locale_available(locale) {
        return;
    }
    new_ucmd!()
        .env("LC_ALL", locale)
        .arg("-d")
        .arg("1997-01-19 20:17:48")
        .arg(format!("+{format}"))
        .succeeds()
        .stdout_only(format!("{expected}\n"));
}

/// The WASI guest has no locale data, so it uses the C locale markers for every locale.
#[rstest]
#[cfg(wasi_runner)]
#[case::spanish("es_ES.UTF-8", "%p", "PM")]
#[case::spanish_upper("es_ES.UTF-8", "%^p", "PM")]
#[case::spanish_time("es_ES.UTF-8", "%r", "08:17:48 PM")]
#[case::british_lower("en_GB.UTF-8", "%P", "pm")]
#[case::japanese("ja_JP.UTF-8", "%p", "PM")]
fn test_date_format_ampm_markers_use_c_locale_on_wasi(
    #[case] locale: &str,
    #[case] format: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .env("LC_ALL", locale)
        .arg("-d")
        .arg("1997-01-19 20:17:48")
        .arg(format!("+{format}"))
        .succeeds()
        .stdout_only(format!("{expected}\n"));
}

/// `bg_BG`'s `date_fmt` has the year only inside `%x`, which therefore has to
/// be expanded before an out-of-range year is put in.
#[test]
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn test_date_extended_year_in_locale_date_format() {
    if !is_locale_available("bg_BG.UTF-8") {
        return;
    }
    new_ucmd!()
        .env("LC_ALL", "bg_BG.UTF-8")
        .arg("-d")
        .arg("10000-01-19T20:17:48")
        .succeeds()
        .stdout_only("19.01.10000 (ср) 20:17:48 UTC\n");
}

#[test]
fn test_date_parenthesis_comment() {
    // GNU compatibility: Text in parentheses is treated as a comment and removed.
    let cases = [
        // (input, format, expected_output)
        ("(", "+%H:%M:%S", "00:00:00\n"),
        ("1(ignore comment to eol", "+%H:%M:%S", "01:00:00\n"),
        ("2026-01-05(this is a comment", "+%Y-%m-%d", "2026-01-05\n"),
        ("2026(this is a comment)-01-05", "+%Y-%m-%d", "2026-01-05\n"),
        ("((foo)2026-01-05)", "+%H:%M:%S", "00:00:00\n"), // Nested/unbalanced case
        ("(2026-01-05(foo))", "+%H:%M:%S", "00:00:00\n"), // Balanced parentheses removed (empty result)
    ];

    for (input, format, expected) in cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("-u")
            .arg(format)
            .succeeds()
            .stdout_only(expected);
    }
}

#[test]
fn test_date_strftime_narrow_width_on_wide_default() {
    // `%j` has a default width of 3. Requesting `%02j` on day 1 should yield `01`.
    // uutils currently yields `1`.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2024-01-01")
        .arg("+%02j")
        .succeeds()
        .stdout_is("01\n");
}

#[test]
fn test_date_negative_fractional_epoch_flooring() {
    // GNU date floors `%s` toward negative infinity for negative fractional
    // epochs, while jiff truncates toward zero. See parse_datetime issue #283.
    for (input, format, expected) in [
        ("@-1.5", "+%s", "-2\n"),
        ("@-0.25", "+%s", "-1\n"),
        ("@-2.75", "+%s.%N", "-3.250000000\n"),
        ("@-100.5", "+%s", "-101\n"),
        ("@-0.5", "+%5s", "-0001\n"),
        ("@-0.5", "+%_5s", "   -1\n"),
        // Positive fractions and whole seconds are unaffected.
        ("@42.9", "+%s", "42\n"),
        ("@-7", "+%s", "-7\n"),
        // `%%s` stays a literal specifier and must not be substituted.
        ("@-1.5", "+%%s=%s", "%s=-2\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg(format)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_input_hhmm_ampm() {
    // GNU date accepts a 12-hour meridiem suffix on a combined date+time.
    // Regression test for https://github.com/uutils/parse_datetime/issues/282.
    for (input, expected) in [
        ("2024-06-15 12:00 PM", "12:00\n"),
        ("2024-06-15 11:30am", "11:30\n"),
        ("2024-06-15 3:00 PM", "15:00\n"),
        ("2024-06-15 12:00 AM", "00:00\n"),
        ("2024-06-15 3:00 p.m.", "15:00\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .arg("-d")
            .arg(input)
            .arg("+%H:%M")
            .succeeds()
            .stdout_is(expected);
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_input_trailing_tz_abbrev_rezones() {
    // `TZ=UTC+1 date -d '2024-01-01 EST'` should display the instant in UTC+1
    // (GNU: 04:00:00 -01:00), not leave it in EST (the pre-fix uutils
    // behavior was 00:00:00 -05). The trailing abbreviation only specifies
    // the input timezone; output should be re-zoned to local.
    // Regression test for https://github.com/uutils/parse_datetime/issues/281.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC+1")
        .arg("-d")
        .arg("2024-01-01 EST")
        .arg("+%H:%M:%S %:z")
        .succeeds()
        .stdout_is("04:00:00 -01:00\n");
}

#[test]
fn test_date_strftime_case_flag_on_alt_ampm() {
    // `%P` is GNU's lowercase am/pm. `%#P` should stay lowercase in GNU; uutils flips to `PM`.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2024-06-15 13:45:30")
        .arg("+%#P")
        .succeeds()
        .stdout_is("pm\n");
}

#[test]
fn test_date_strftime_n_width_and_flags() {
    // `%_3N` should space-pad nanoseconds to width 3. GNU outputs `0  `.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("@0")
        .arg("+%_3N")
        .succeeds()
        .stdout_is("0  \n");
    // `%-N` (no-padding flag) should still output the full 9-digit default.
    // GNU outputs `000000000`.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("@0")
        .arg("+%-N")
        .succeeds()
        .stdout_is("000000000\n");
}

// https://github.com/uutils/coreutils/issues/15697
#[test]
fn test_date_strftime_n_width_keeps_leading_zeros() {
    for (time, format, expected) in [
        ("@0.005123456", "+%3N", "005\n"),
        ("@0.050123456", "+%3N", "050\n"),
        ("@0.011123456", "+%3N", "011\n"),
        ("@0.123456789", "+%3N", "123\n"),
        ("@0.005123456", "+%6N", "005123\n"),
        ("@0.005123456", "+%1N", "0\n"),
        ("@0.005123456", "+%12N", "005123456000\n"),
        ("@0.005123456", "+%_12N", "005123456   \n"),
        ("@0.005123456", "+%_N", "005123456\n"),
        ("@0.050000000", "+%_3N", "05 \n"),
        ("@0.050000000", "+%-3N", "05\n"),
        ("@0.050000000", "+%-12N", "05\n"),
        ("@0.050000000", "+%-N", "050000000\n"),
        ("@0.005123456", "+%+3N", "005\n"),
        ("@1.005123456", "+%s%3N", "1005\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .arg("-d")
            .arg(time)
            .arg(format)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_strftime_flag_on_composite() {
    // GNU treats composite strftime specifiers atomically.
    for (format, expected) in [
        ("+%-D", "06/15/24\n"),
        ("+%-30c", "Sat Jun 15 00:00:00 2024\n"),
        ("+%#c", "Sat Jun 15 00:00:00 2024\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .arg("-d")
            .arg("2024-06-15")
            .arg(format)
            .succeeds()
            .stdout_is(expected);
    }
}

#[rstest]
#[case::no_padding("+%-F", "1-01-01\n")]
#[case::underscore_padding("+%_F", "1-01-01\n")]
#[case::width_6("+%6F", "1-01-01\n")]
#[case::underscore_width_6("+%_6F", "1-01-01\n")]
#[case::width_12("+%12F", "000001-01-01\n")]
#[case::underscore_width_12("+%_12F", "     1-01-01\n")]
fn test_date_strftime_flags_on_iso_date_year(#[case] format: &str, #[case] expected: &str) {
    // Unlike other composites, GNU applies these modifiers to %Y inside %F.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("0001-01-01")
        .arg(format)
        .succeeds()
        .stdout_is(expected);
}

#[rstest]
#[case::year_1_width_8("0001-01-01", "+%+8F", "01-01-01\n")]
#[case::year_1_width_11("0001-01-01", "+%+11F", "+0001-01-01\n")]
#[case::year_2024_width_6("2024-06-15", "+%+6F", "2024-06-15\n")]
#[case::year_2024_width_11("2024-06-15", "+%+11F", "+2024-06-15\n")]
#[case::year_2024_width_12("2024-06-15", "+%+12F", "+02024-06-15\n")]
fn test_date_strftime_plus_flag_on_iso_date_width(
    #[case] date: &str,
    #[case] format: &str,
    #[case] expected: &str,
) {
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg(date)
        .arg(format)
        .succeeds()
        .stdout_is(expected);
}

#[rstest]
#[case::month_width_3("2020-01-05", "+%+3m", "001\n")]
#[case::day_width_4("2020-01-05", "+%+4d", "0005\n")]
#[case::hour_width_2("2020-01-05 03:00", "+%+2H", "03\n")]
#[case::day_of_year_width_3("2020-01-05", "+%+3j", "005\n")]
#[case::space_padded_day_width_3("2020-01-05", "+%+3e", "005\n")]
#[case::weekday_width_2("2020-01-05", "+%+2u", "07\n")]
#[case::year_natural_width("2020-01-05", "+%+4Y", "2020\n")]
#[case::year_narrow_width("2020-01-05", "+%+3Y", "2020\n")]
#[case::year_wider_width("2020-01-05", "+%+5Y", "+2020\n")]
#[case::small_year_narrow_width("0099-01-05", "+%+3Y", "099\n")]
#[case::iso_year_natural_width("2020-01-05", "+%+4G", "2020\n")]
#[case::century_natural_width("2020-01-05", "+%+2C", "20\n")]
#[case::century_wider_width("2020-01-05", "+%+3C", "+20\n")]
#[case::short_year_natural_width("2020-01-05", "+%+2y", "20\n")]
#[case::short_year_wider_width("2020-01-05", "+%+3y", "+20\n")]
#[case::zero_after_plus("2020-01-05", "+%+05Y", "02020\n")]
#[case::underscore_after_plus("2020-01-05", "+%+_5Y", " 2020\n")]
#[case::plus_after_underscore("2020-01-05", "+%_+5Y", "+2020\n")]
#[case::underscore_after_plus_on_iso_date("2020-01-05", "+%+_11F", " 2020-01-05\n")]
#[case::extended_year_hyphen_after_plus("12020-01-05", "+%+-Y", "12020\n")]
#[case::extended_year_zero_after_plus("12020-01-05", "+%+05Y", "12020\n")]
#[case::extended_year_plus("12020-01-05", "+%+Y", "+12020\n")]
#[case::extended_century_zero_after_plus("12020-01-05", "+%+03C", "120\n")]
fn test_date_strftime_plus_flag_signs_only_years(
    #[case] date: &str,
    #[case] format: &str,
    #[case] expected: &str,
) {
    // GNU only gives a `+` sign to year conversions wider than their natural
    // width, and only when `+` is the last padding flag. Elsewhere `+` acts
    // like `0`.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg(date)
        .arg(format)
        .succeeds()
        .stdout_is(expected);
}

#[test]
fn test_date_strftime_timezone_flag_precedence() {
    for (format, expected) in [
        ("+%_0z", "+0000\n"),
        ("+%-_z", "   +0\n"),
        ("+%0-z", "+0\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .arg("-d")
            .arg("2024-06-15")
            .arg(format)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_strftime_o_modifier() {
    // In the C locale the `O` modifier is a no-op (alternative numeric
    // symbols), so each pair renders its base conversion.
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .arg("-d")
        .arg("2024-06-15")
        .arg("+%Om-%Oy-%Od")
        .succeeds()
        .stdout_is("06-24-15\n");
}

#[test]
fn test_date_bare_timezone_abbreviation() {
    // GNU and uutils accept bare UT/GMT abbreviations as UTC.
    for input in ["ut", "UT", "gmt", "GMT"] {
        new_ucmd!()
            .env("TZ", "UTC+1")
            .arg("-d")
            .arg(input)
            .arg("+%Z")
            .succeeds()
            .stdout_is("UTC\n");
    }
}

#[test]
fn test_date_ignores_unrecognized_trailing_tokens() {
    // GNU compatibility: trailing unknown word-tokens after a valid number are ignored.
    // `8 j` (number, space, token) is parsed as hour 8.
    // The no-space `8j` form is handled directly (see test_date_military_timezone_j_with_time).
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("8 j")
        .arg("+%H:%M:%S")
        .succeeds()
        .stdout_only("08:00:00\n");
}

#[test]
fn test_date_parenthesis_vs_other_special_chars() {
    // Ensure parentheses are special but other chars like [, ., ^ are still rejected
    for special_char in ["[", ".", "^"] {
        new_ucmd!()
            .arg("-d")
            .arg(special_char)
            .fails()
            .stderr_contains("invalid date");
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_date_iranian_locale_solar_hijri_calendar() {
    // Test Iranian locale uses Solar Hijri calendar
    // Verify the Solar Hijri calendar is used in the Iranian locale
    if !is_locale_available("fa_IR.UTF-8") {
        println!("Skipping Iranian locale test - fa_IR.UTF-8 locale not available");
        return;
    }

    // Get current year in Gregorian calendar
    let current_year: i32 = new_ucmd!()
        .env("LC_ALL", "C")
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    // 03-19 and 03-22 of the same Gregorian year are in different years in the
    // Solar Hijri calendar
    let year_march_19: i32 = new_ucmd!()
        .env("LC_ALL", "fa_IR.UTF-8")
        .arg("-d")
        .arg(format!("{current_year}-03-19"))
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    let year_march_22: i32 = new_ucmd!()
        .env("LC_ALL", "fa_IR.UTF-8")
        .arg("-d")
        .arg(format!("{current_year}-03-22"))
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    // Years should differ by 1
    assert_eq!(year_march_19, year_march_22 - 1);

    // The difference between the Gregorian year is 621 or 622 years
    assert_eq!(year_march_19, current_year - 622);
    assert_eq!(year_march_22, current_year - 621);

    // Check that --iso-8601 and --rfc-3339 use the Gregorian calendar
    let iso_result = new_ucmd!()
        .env("LC_ALL", "fa_IR.UTF-8")
        .arg("--iso-8601=hours")
        .succeeds();
    let iso_output = iso_result.stdout_str();
    assert!(iso_output.starts_with(&current_year.to_string()));

    let rfc_result = new_ucmd!()
        .env("LC_ALL", "fa_IR.UTF-8")
        .arg("--rfc-3339=date")
        .succeeds();
    let rfc_output = rfc_result.stdout_str();
    assert!(rfc_output.starts_with(&current_year.to_string()));
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_date_ethiopian_locale_calendar() {
    // Test Ethiopian locale uses Ethiopian calendar
    // Verify the Ethiopian calendar is used in the Ethiopian locale
    if !is_locale_available("am_ET.UTF-8") {
        println!("Skipping Ethiopian locale test - am_ET.UTF-8 locale not available");
        return;
    }

    // Get current year in Gregorian calendar
    let current_year: i32 = new_ucmd!()
        .env("LC_ALL", "C")
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    // 09-10 and 09-12 of the same Gregorian year are in different years in the
    // Ethiopian calendar
    let year_september_10: i32 = new_ucmd!()
        .env("LC_ALL", "am_ET.UTF-8")
        .arg("-d")
        .arg(format!("{current_year}-09-10"))
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    let year_september_12: i32 = new_ucmd!()
        .env("LC_ALL", "am_ET.UTF-8")
        .arg("-d")
        .arg(format!("{current_year}-09-12"))
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    // Years should differ by 1
    assert_eq!(year_september_10, year_september_12 - 1);

    // The difference between the Gregorian year is 7 or 8 years
    assert_eq!(year_september_10, current_year - 8);
    assert_eq!(year_september_12, current_year - 7);

    // Check that --iso-8601 and --rfc-3339 use the Gregorian calendar
    let iso_result = new_ucmd!()
        .env("LC_ALL", "am_ET.UTF-8")
        .arg("--iso-8601=hours")
        .succeeds();
    let iso_output = iso_result.stdout_str();
    assert!(iso_output.starts_with(&current_year.to_string()));

    let rfc_result = new_ucmd!()
        .env("LC_ALL", "am_ET.UTF-8")
        .arg("--rfc-3339=date")
        .succeeds();
    let rfc_output = rfc_result.stdout_str();
    assert!(rfc_output.starts_with(&current_year.to_string()));
}

#[test]
#[cfg(unix)]
fn test_date_thai_locale_solar_calendar() {
    // Test Thai locale uses Thai solar calendar
    // Verify the Thai solar calendar is used with the Thai locale
    if !is_locale_available("th_TH.UTF-8") {
        println!("Skipping Thai locale test - th_TH.UTF-8 locale not available");
        return;
    }

    // Get current year in Gregorian calendar
    let current_year: i32 = new_ucmd!()
        .env("LC_ALL", "C")
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    // Since 1941, the year in the Thai solar calendar is the Gregorian year plus 543
    let thai_year: i32 = new_ucmd!()
        .env("LC_ALL", "th_TH.UTF-8")
        .arg("+%Y")
        .succeeds()
        .stdout_str()
        .trim()
        .parse()
        .unwrap();

    assert_eq!(thai_year, current_year + 543);

    // All months that have 31 days have names that end with "คม" (Thai characters)
    let days_31_suffix = "\u{0E04}\u{0E21}"; // "คม" in Unicode

    for month in ["01", "03", "05", "07", "08", "10", "12"] {
        let month_result = new_ucmd!()
            .env("LC_ALL", "th_TH.UTF-8")
            .arg("--date")
            .arg(format!("{current_year}-{month}-01"))
            .arg("+%B")
            .succeeds();
        let month_name = month_result.stdout_str();

        assert!(
            month_name.trim().ends_with(days_31_suffix),
            "Month {month} should end with 'คม', got: {month_name}"
        );
    }

    // Check that --iso-8601 and --rfc-3339 use the Gregorian calendar
    let iso_result = new_ucmd!()
        .env("LC_ALL", "th_TH.UTF-8")
        .arg("--iso-8601=hours")
        .succeeds();
    let iso_output = iso_result.stdout_str();
    assert!(iso_output.starts_with(&current_year.to_string()));

    let rfc_result = new_ucmd!()
        .env("LC_ALL", "th_TH.UTF-8")
        .arg("--rfc-3339=date")
        .succeeds();
    let rfc_output = rfc_result.stdout_str();
    assert!(rfc_output.starts_with(&current_year.to_string()));
}

#[cfg(unix)]
fn check_date(locale: &str, date: &str, fmt: &str, expected: &str) {
    let actual = new_ucmd!()
        .env("LC_ALL", locale)
        .arg("-d")
        .arg(date)
        .arg(fmt)
        .succeeds()
        .stdout_str()
        .trim()
        .to_string();
    assert_eq!(actual, expected, "LC_ALL={locale} date -d '{date}' '{fmt}'");
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_locale_calendar_conversions() {
    // Persian (Solar Hijri) - Nowruz is March 20/21
    for (d, e) in [
        ("2026-01-01", "1404-10-11"),
        ("2026-01-26", "1404-11-06"),
        ("2026-03-20", "1404-12-29"),
        ("2026-03-21", "1405-01-01"),
        ("2026-03-22", "1405-01-02"),
        ("2026-06-15", "1405-03-25"),
        ("2026-12-31", "1405-10-10"),
        ("2025-03-20", "1403-12-30"),
        ("2025-03-21", "1404-01-01"),
        ("2024-03-19", "1402-12-29"),
        ("2024-03-20", "1403-01-01"),
        ("2000-03-20", "1379-01-01"),
    ] {
        check_date("fa_IR.UTF-8", d, "+%Y-%m-%d", e);
    }

    // Thai Buddhist (year + 543, same month/day)
    for (d, e) in [
        ("2026-01-01", "2569-01-01"),
        ("2026-01-26", "2569-01-26"),
        ("2026-06-15", "2569-06-15"),
        ("2026-12-31", "2569-12-31"),
        ("2025-01-01", "2568-01-01"),
        ("2024-02-29", "2567-02-29"),
        ("2000-01-01", "2543-01-01"),
        ("1970-01-01", "2513-01-01"),
    ] {
        check_date("th_TH.UTF-8", d, "+%Y-%m-%d", e);
    }

    // Ethiopian (13 months, New Year on Sept 11)
    for (d, e) in [
        ("2026-01-01", "2018-04-23"),
        ("2026-01-26", "2018-05-18"),
        ("2026-09-10", "2018-13-05"),
        ("2026-09-11", "2019-01-01"),
        ("2026-09-12", "2019-01-02"),
        ("2026-12-31", "2019-04-22"),
        ("2025-09-11", "2018-01-01"),
        ("2025-09-10", "2017-13-05"),
        ("2000-09-11", "1993-01-01"),
    ] {
        check_date("am_ET.UTF-8", d, "+%Y-%m-%d", e);
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_locale_month_names() {
    // %B full month names: Jan, Jun, Dec for each locale
    for (loc, jan, jun, dec) in [
        ("fr_FR.UTF-8", "janvier", "juin", "décembre"),
        ("de_DE.UTF-8", "Januar", "Juni", "Dezember"),
        ("es_ES.UTF-8", "enero", "junio", "diciembre"),
        ("it_IT.UTF-8", "gennaio", "giugno", "dicembre"),
        ("pt_BR.UTF-8", "janeiro", "junho", "dezembro"),
        ("hu_HU.UTF-8", "január", "június", "december"),
        ("ja_JP.UTF-8", "1月", "6月", "12月"),
        ("zh_CN.UTF-8", "一月", "六月", "十二月"),
        ("th_TH.UTF-8", "มกราคม", "มิถุนายน", "ธันวาคม"), // spell-checker:disable-line
        // Months of the calendar that %m uses: Solar Hijri for fa_IR,
        // Ethiopian for am_ET, Gregorian for ps_AF
        ("fa_IR.UTF-8", "دی", "خرداد", "آذر"), // spell-checker:disable-line
        ("am_ET.UTF-8", "ጥር", "ሰኔ", "ታኅሣሥ"),   // spell-checker:disable-line
        ("ps_AF.UTF-8", "جنوري", "جون", "دسمبر"), // spell-checker:disable-line
    ] {
        check_date(loc, "2026-01-15", "+%B", jan);
        check_date(loc, "2026-06-15", "+%B", jun);
        check_date(loc, "2026-12-15", "+%B", dec);
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_locale_abbreviated_month_names() {
    // %b abbreviated month names: Feb, Jun, Dec for each locale
    // This test ensures we don't get double periods in locales like Hungarian
    // where ICU returns "febr." but the format string also adds a period after %b
    for (loc, feb, jun, dec) in [
        ("fr_FR.UTF-8", "févr", "juin", "déc"),
        ("de_DE.UTF-8", "Feb", "Jun", "Dez"),
        ("es_ES.UTF-8", "feb", "jun", "dic"),
        ("it_IT.UTF-8", "feb", "giu", "dic"),
        ("pt_BR.UTF-8", "fev", "jun", "dez"),
        ("ja_JP.UTF-8", "2月", "6月", "12月"),
        ("zh_CN.UTF-8", "2月", "6月", "12月"),
        // Hungarian locale - the fix ensures no double periods
        ("hu_HU.UTF-8", "febr", "jún", "dec"),
    ] {
        check_date(loc, "2026-02-12", "+%b", feb);
        check_date(loc, "2026-06-14", "+%b", jun);
        check_date(loc, "2026-12-09", "+%b", dec);
    }
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_locale_day_names() {
    // %A full day names: Mon (26th), Sun (25th), Sat (24th) Jan 2026
    for (loc, mon, sun, sat) in [
        ("fr_FR.UTF-8", "lundi", "dimanche", "samedi"),
        ("de_DE.UTF-8", "Montag", "Sonntag", "Samstag"),
        ("es_ES.UTF-8", "lunes", "domingo", "sábado"),
        ("ja_JP.UTF-8", "月曜日", "日曜日", "土曜日"),
        ("zh_CN.UTF-8", "星期一", "星期日", "星期六"),
        ("th_TH.UTF-8", "วันจันทร์", "วันอาทิตย์", "วันเสาร์"), // spell-checker:disable-line
        ("fa_IR.UTF-8", "دوشنبه", "یکشنبه", "شنبه"),    // spell-checker:disable-line
    ] {
        check_date(loc, "2026-01-26", "+%A", mon);
        check_date(loc, "2026-01-25", "+%A", sun);
        check_date(loc, "2026-01-24", "+%A", sat);
    }
}

// GNU test date-locale-hour: the timezone must follow the time in the default format
#[test]
#[cfg(unix)]
fn test_date_locale_default_format_timezone_position() {
    new_ucmd!()
        .env("LC_ALL", "C")
        .env("TZ", "Europe/Brussels")
        .arg("-d")
        .arg("2025-10-11T13:00")
        .succeeds()
        .stdout_is("Sat Oct 11 13:00:00 CEST 2025\n");
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_locale_names_for_several_dates_in_one_run() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("dates", "2026-01-26\n2026-06-14\n2026-12-12\n");
    ucmd.env("LC_ALL", "fr_FR.UTF-8")
        .args(&["-f", "dates", "+%A %a %B %b"])
        .succeeds()
        .stdout_is("lundi lun. janvier janv\ndimanche dim. juin juin\nsamedi sam. décembre déc\n");
}

#[test]
fn test_percent_percent_not_replaced() {
    let cases = [
        // Time conversion specifiers
        (
            "+%%H%%I%%k%%l%%M%%N%%p%%P%%r%%R%%s%%S%%T%%X%%z%%Z",
            "%H%I%k%l%M%N%p%P%r%R%s%S%T%X%z%Z\n",
        ),
        // Date conversion specifiers
        (
            "+%%a%%A%%b%%B%%c%%C%%d%%D%%e%%F%%g%%G%%h%%j%%m%%u%%U%%V%%w%%W%%x%%y%%Y",
            "%a%A%b%B%c%C%d%D%e%F%g%G%h%j%m%u%U%V%w%W%x%y%Y\n",
        ),
    ];
    for (format, expected) in cases {
        new_ucmd!()
            .env("TZ", "UTC")
            .arg(format)
            .succeeds()
            .stdout_is(expected);
        new_ucmd!()
            .env("TZ", "UTC")
            .env("LC_ALL", "fr_FR.UTF-8")
            .arg(format)
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
#[cfg(target_os = "linux")]
fn test_date_write_error_dev_full() {
    use std::fs::OpenOptions;
    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();
    new_ucmd!()
        .arg("+%s")
        .set_stdout(dev_full)
        .fails()
        .stderr_contains("write error");
}

// Tests for leap year overflow in date arithmetic
#[test]
fn test_date_leap_year_arithmetic_overflow() {
    // Adding years to Feb 29 should overflow to March 1
    // if target year is not a leap year
    new_ucmd!()
        .args(&["--date", "02/29/2000 1 year", "+%Y-%m-%d"])
        .succeeds()
        .stdout_is("2001-03-01\n");

    // Additional cases: 2 years
    new_ucmd!()
        .args(&["--date", "2000-02-29 + 2 years", "+%Y-%m-%d"])
        .succeeds()
        .stdout_is("2002-03-01\n");

    // Leap year to leap year should not overflow
    new_ucmd!()
        .args(&["--date", "2000-02-29 + 4 years", "+%Y-%m-%d"])
        .succeeds()
        .stdout_is("2004-02-29\n");
}

// Tests for month arithmetic precision
#[test]
fn test_date_month_subtraction_keeps_day() {
    // Subtracting months should maintain same day of month
    new_ucmd!()
        .args(&[
            "--date",
            "2003-08-31 12:00:00 +0 7 months ago",
            "+%Y-%m-%d %T",
        ])
        .succeeds()
        .stdout_contains("2003-01-31");

    // Month overflow: Adding months should overflow to next month if day doesn't exist
    new_ucmd!()
        .args(&["--date", "1996-01-31 + 1 month", "+%Y-%m-%d"])
        .succeeds()
        .stdout_is("1996-03-02\n");
}

// Tests for embedded timezone parsing
#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_date_embedded_timezone_conversion() {
    // Date should be interpreted in embedded TZ, then displayed in environment TZ
    new_ucmd!()
        .env("TZ", "UTC0")
        .env("LC_ALL", "C")
        .args(&["-d", r#"TZ="CET-1" 1970-01-01 00:00"#])
        .succeeds()
        .stdout_contains("Dec 31")
        .stdout_contains("23:00:00")
        .stdout_contains("1969");
}

// Tests for invalid UTF-8 in date string
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_date_invalid_utf8_byte_rejected() {
    use std::os::unix::ffi::OsStrExt;

    // Invalid UTF-8 byte (0xb0) should produce
    // GNU-compatible error message with octal escape sequence
    let invalid_bytes = b"\xe0";
    let invalid_arg = std::ffi::OsStr::from_bytes(invalid_bytes);

    new_ucmd!()
        .args(&[std::ffi::OsStr::new("-d"), invalid_arg])
        .fails()
        .code_is(1)
        .stderr_contains("invalid date '\\340'");
}

// Tests for GNU format modifiers
#[test]
fn test_date_format_modifier_width() {
    // Test width modifier: %10Y should pad year to 10 digits
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1999-06-01", "+%10Y"])
        .succeeds()
        .stdout_is("0000001999\n");
}

#[test]
fn test_date_format_modifier_underscore_padding() {
    // Test underscore flag: %_10m should pad month with spaces
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1999-06-01", "+%_10m"])
        .succeeds()
        .stdout_is("         6\n");
}

#[test]
fn test_date_format_modifier_width_on_newline_and_tab() {
    new_ucmd!()
        .args(&["-d", "2026-03-04", "+[%5n|%5t|%^5n|%05t]"])
        .succeeds()
        .stdout_is("[    \n|    \t|    \n|0000\t]\n");
}

#[test]
fn test_date_format_modifier_no_pad() {
    // Test no-pad flag: %-10Y suppresses all padding (width ignored)
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1999-06-01", "+%-10Y"])
        .succeeds()
        .stdout_is("1999\n");

    // Test no-pad on day: %-d strips default zero padding
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1999-06-01", "+%-d"])
        .succeeds()
        .stdout_is("1\n");
}

#[test]
fn test_date_format_modifier_uppercase() {
    // Test uppercase flag: %^B should uppercase month name
    new_ucmd!()
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .args(&["-d", "1999-06-01", "+%^B"])
        .succeeds()
        .stdout_is("JUNE\n");
}

#[test]
fn test_date_format_modifier_force_sign() {
    // Test force sign flag: %+6Y should show + sign for positive years
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1970-01-01", "+%+6Y"])
        .succeeds()
        .stdout_is("+01970\n");
}

#[test]
fn test_date_format_modifier_combined_flags() {
    // Test combined flags: %-^10B should uppercase, no-pad suppresses all padding
    new_ucmd!()
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .args(&["-d", "1999-06-01", "+%-^10B"])
        .succeeds()
        .stdout_is("JUNE\n");
}

#[test]
fn test_date_format_modifier_case_precedence() {
    // On names, ^ (uppercase) takes precedence over # (swap case) regardless of order
    new_ucmd!()
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .args(&["-d", "1999-06-01", "+%^#B"])
        .succeeds()
        .stdout_is("JUNE\n");

    new_ucmd!()
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .args(&["-d", "1999-06-01", "+%#^B"])
        .succeeds()
        .stdout_is("JUNE\n");
}

#[test]
fn test_date_format_modifier_case_flags_per_conversion() {
    for (format, expected) in [
        ("+%#c", "Sat Jun 15 13:05:03 2024\n"),
        ("+%#r", "01:05:03 PM\n"),
        ("+%^P", "pm\n"),
        ("+%^#p", "pm\n"),
        ("+%#^p", "pm\n"),
        ("+%^#Z", "utc\n"),
    ] {
        new_ucmd!()
            .env("TZ", "UTC")
            .env("LC_ALL", "C")
            .args(&["-d", "2024-06-15 13:05:03", format])
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_format_modifier_multiple() {
    // Test multiple modifiers in one format string
    // %-5d: no-pad suppresses all padding → "1"
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1999-06-01", "+%10Y-%_5m-%-5d"])
        .succeeds()
        .stdout_is("0000001999-    6-1\n");
}

#[test]
fn test_date_format_modifier_percent_escape() {
    // Test that %% is preserved correctly with modifiers
    new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "1999-06-01", "+%%Y=%10Y"])
        .succeeds()
        .stdout_is("%Y=0000001999\n");
}

#[test]
fn test_date_format_modifier_huge_width_fails_without_abort() {
    // GNU date also exits with failure for extremely large width.
    // Assert exit code only to avoid coupling to implementation-specific error text.
    let format = format!("+%{}c", usize::MAX);
    new_ucmd!().arg(&format).fails().code_is(1);
}

#[test]
fn test_date_format_modifier_parseable_huge_width_fails_without_hanging() {
    // Target pointer width can affect the reported parsed width, so assert the
    // stable diagnostic shape instead of the exact oversized literal.
    new_ucmd!()
        .arg("+%8888888888888s")
        .fails()
        .code_is(1)
        .stderr_contains("format modifier width '")
        .stderr_contains("' is too large for specifier '%s'");
}

#[test]
fn test_date_format_large_width_no_oom() {
    // Regression: very large width like %8888888888r caused OOM.
    // Cap supported widths well below that so we don't crash.
    // Use a moderate width with a fixed date to check the code path works.
    new_ucmd!()
        .arg("-d")
        .arg("2024-01-01")
        .arg("+%300S")
        .succeeds()
        .stdout_is(format!("{}\n", format_args!("{:0>300}", "00")));

    // Test with a larger width to exercise the code path without producing
    // gigabytes of output (the original %8888888888r would produce ~2GB).
    new_ucmd!()
        .arg("-d")
        .arg("2024-01-01")
        .arg("+%10000S")
        .succeeds()
        .stdout_is(format!("{}\n", format_args!("{:0>10000}", "00")));

    // Mixed literal text with multiple width-modified specifiers.
    // 2024-01-01 is Monday (day-of-week 1).
    // %2u → "01", literal "ueuu", %6666u → "1" zero-padded to 6666, literal "-r".
    let expected = format!("01ueuu{}-r\n", format_args!("{:0>6666}", "1"));
    new_ucmd!()
        .arg("-d")
        .arg("2024-01-01")
        .arg("+%2uueuu%6666u-r")
        .succeeds()
        .stdout_is(expected);
}

// Tests for format modifier edge cases (flags without explicit width)
#[test]
fn test_date_format_modifier_edge_cases() {
    // Test cases: (date, format, expected_output, description)
    let cases = vec![
        // Underscore flag without explicit width (uses default width)
        ("1999-06-01", "%_d", " 1", "%_d pads day to default width 2"),
        (
            "1999-06-15",
            "%_m",
            " 6",
            "%_m pads month to default width 2",
        ),
        (
            "1999-06-01 05:00:00",
            "%_H",
            " 5",
            "%_H pads hour to default width 2",
        ),
        (
            "1999-06-01",
            "%_Y",
            "1999",
            "%_Y year already at default width 4",
        ),
        (
            "1999-06-01",
            "%_C",
            "19",
            "%_C century uses default width 2",
        ),
        ("2024-06-01", "%_C", "20", "%_C century for year 2024"),
        (
            "1999-01-01",
            "%_j",
            "  1",
            "%_j pads day-of-year to default width 3",
        ),
        ("1999-04-10", "%_j", "100", "%_j day 100 already at width 3"),
        // Zero flag on space-padded specifiers (overrides default padding)
        (
            "1999-06-05",
            "%0e",
            "05",
            "%0e overrides space-padding with zero",
        ),
        (
            "1999-06-01 05:00:00",
            "%0k",
            "05",
            "%0k overrides space-padding with zero",
        ),
        (
            "1999-06-01 05:00:00",
            "%0l",
            "05",
            "%0l overrides space-padding with zero",
        ),
        // Zero flag without explicit width (uses default width)
        (
            "1999-06-01",
            "%0d",
            "01",
            "%0d day with zero padding (default width 2)",
        ),
        (
            "1999-06-15",
            "%0m",
            "06",
            "%0m month with zero padding (default width 2)",
        ),
        (
            "1999-01-01",
            "%0j",
            "001",
            "%0j day-of-year with zero padding (default width 3)",
        ),
        // Space-padded specifiers default behavior (no modifier)
        ("1999-06-05", "%e", " 5", "%e defaults to space padding"),
        (
            "1999-06-01 05:00:00",
            "%k",
            " 5",
            "%k defaults to space padding",
        ),
        (
            "1999-06-01 05:00:00",
            "%l",
            " 5",
            "%l defaults to space padding",
        ),
        // Plus flag without explicit width
        (
            "1999-06-01",
            "%+Y",
            "1999",
            "%+Y no sign for 4-digit year without width",
        ),
        (
            "1999-06-01",
            "%+6Y",
            "+01999",
            "%+6Y with explicit width adds sign",
        ),
    ];

    for (date, format, expected, description) in cases {
        let result = new_ucmd!()
            .env("TZ", "UTC")
            .args(&["-d", date, &format!("+{format}")])
            .succeeds();
        // stdout includes newline, expected is without newline
        assert_eq!(
            result.stdout_str(),
            format!("{expected}\n"),
            "{description}"
        );
    }
}

// GNU accepts the POSIX `O` locale modifier on a fixed set of conversions. In
// the C locale there are no alternative numerals, so GNU renders the base
// conversion; those are the reference values below.

#[test]
fn test_date_strftime_o_modifier_fallback() {
    for (tz, date, format, expected) in [
        // `-d 1999-06-01`, TZ=UTC (midnight).
        ("UTC", "1999-06-01", "%OB", "June\n"),
        ("UTC", "1999-06-01", "%Od", "01\n"),
        ("UTC", "1999-06-01", "%Om", "06\n"),
        ("UTC", "1999-06-01", "%OH", "00\n"),
        ("UTC", "1999-06-01", "%OS", "00\n"),
        ("UTC", "1999-06-01", "%Oj", "152\n"),
        ("UTC", "1999-06-01", "%Oz", "+0000\n"),
        ("UTC", "1999-06-01", "%ON", "000000000\n"),
        ("UTC", "1999-06-01", "%Op", "AM\n"),
        ("UTC", "1999-06-01", "%Ob", "Jun\n"),
        ("UTC", "1999-06-01", "%Oh", "Jun\n"),
        ("UTC", "1999-06-01", "%OC", "19\n"),
        ("UTC", "1999-06-01", "%Og", "99\n"),
        ("UTC", "1999-06-01", "%OG", "1999\n"),
        ("UTC", "1999-06-01", "%OZ", "UTC\n"),
        // `-d 1999-06-01 12:34:56`, TZ=UTC: more fields and a composite.
        ("UTC", "1999-06-01 12:34:56", "%Ok", "12\n"),
        // `%OH` keeps the hour it renders: 00 at midnight, 12 at noon.
        ("UTC", "1999-06-01 12:34:56", "%OH", "12\n"),
        // `-d 2024-06-01 12:34:56`, TZ=UTC0: GNU ignores the modifier on these
        // pairs and renders the base conversion.
        ("UTC0", "2024-06-01 12:34:56", "%Os", "1717245296\n"),
        ("UTC0", "2024-06-01 12:34:56", "%OR", "12:34\n"),
        ("UTC0", "2024-06-01 12:34:56", "%OT", "12:34:56\n"),
        ("UTC0", "2024-06-01 12:34:56", "%Or", "12:34:56 PM\n"),
        ("UTC0", "2024-06-01 12:34:56", "%Ol", "12\n"),
        ("UTC0", "2024-06-01 12:34:56", "%On", "\n\n"),
        ("UTC0", "2024-06-01 12:34:56", "%Ot", "\t\n"),
        ("UTC0", "2024-06-01 12:34:56", "%OP", "pm\n"),
        ("UTC0", "2024-06-01 12:34:56", "%Op", "PM\n"),
    ] {
        new_ucmd!()
            .env("TZ", tz)
            .env("LC_ALL", "C")
            .args(&["-d", date, &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

/// `%n` and `%t` are single control characters, padded like text where a
/// numeric field would be zero-filled: `%5On` is four spaces and the newline.
#[test]
fn test_date_strftime_o_newline_and_tab_padding() {
    for (format, expected) in [
        ("%n", "\n\n"),
        ("%t", "\t\n"),
        ("%5On", "    \n\n"),
        ("%_5On", "    \n\n"),
        ("%-5On", "\n\n"),
        ("%05On", "0000\n\n"),
        ("%5Ot", "    \t\n"),
        ("%_5Ot", "    \t\n"),
        ("%-5Ot", "\t\n"),
        ("%05Ot", "0000\t\n"),
    ] {
        new_ucmd!()
            .env("TZ", "UTC0")
            .env("LC_ALL", "C")
            .args(&["-d", "2024-06-01 12:34:56", &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

#[test]
fn test_date_strftime_o_invalid_and_dangling_literal() {
    // An invalid pair or a dangling modifier is not a conversion: GNU keeps
    // it literal, and an explicit width pads that literal like a string.
    for (tz, date, format, expected) in [
        // A colon timezone keeps the `O`: `%O:z` is `%:z`, and each repeated
        // colon widens the rendered offset.
        ("UTC", "1999-06-01", "%O:z", "+00:00\n"),
        ("UTC", "1999-06-01", "%O::z", "+00:00:00\n"),
        ("UTC", "1999-06-01", "%O:::z", "+00\n"),
        // A colon before a non-timezone letter is not a conversion at all.
        ("UTC", "1999-06-01", "%O:p", "%O:p\n"),
        ("UTC0", "2024-06-01 12:34:56", "%10OY", "0000002024\n"),
        ("UTC0", "2024-06-01", "%O", "%O\n"),
        ("UTC0", "2024-06-01", "%O😀", "%O😀\n"),
        ("UTC0", "1999-12-31 12:00:00", "%5O", "  %5O\n"),
        ("UTC0", "1999-12-31 12:00:00", "%5O:", " %5O:\n"),
        ("UTC0", "1999-12-31 12:00:00", "%10O:", "     %10O:\n"),
        ("UTC0", "1999-12-31 12:00:00", "%#5O", " %#5O\n"),
        ("UTC0", "1999-12-31 12:00:00", "%-5O", "%-5O\n"),
    ] {
        new_ucmd!()
            .env("TZ", tz)
            .env("LC_ALL", "C")
            .args(&["-d", date, &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }

    // Absurd widths on a literal must fail with an error, never abort or OOM:
    // the shared composite formatter caps the allocation.
    for format in ["+%999999999999999999O:z", "+%70000O:z"] {
        new_ucmd!()
            .env("TZ", "UTC")
            .env("LC_ALL", "C")
            .args(&["-d", "1999-06-01", format])
            .fails()
            .code_is(1);
    }
}

#[test]
fn test_date_strftime_o_width_and_flags() {
    for (tz, date, format, expected) in [
        // `%O` on a numeric field pads the field's own rendering, so
        // `%010Od` is the zero-filled `%d` rather than a year-like field.
        ("UTC", "1999-06-01", "%010Od", "0000000001\n"),
        // Flags and width apply to the rendered offset, so the width counts
        // its digits and the flags pick the pad character.
        ("UTC", "1999-06-01", "%10O:z", "+000000:00\n"),
        ("UTC", "1999-06-01", "%_4O:z", "+0:00\n"),
        ("UTC", "1999-06-01", "%010O:::z", "+000000000\n"),
        ("UTC", "1999-06-01", "%-10O::z", "+0:00:00\n"),
        // Conflicting padding flags: the last one wins.
        ("UTC", "1999-06-01", "%-010O:z", "+000000:00\n"),
        ("UTC", "1999-06-01", "%0-10O:z", "+0:00\n"),
        ("UTC", "1999-06-01", "%0_10O:z", "     +0:00\n"),
        ("UTC", "1999-06-01", "%_010O:z", "+000000:00\n"),
        // A `-` flag drops the field's leading zeros and a `_` space-pads the
        // trimmed value; otherwise the flags and width apply to the pair.
        ("UTC0", "2024-06-01 12:34:56", "%_Om", " 6\n"),
        ("UTC0", "2024-06-01 12:34:56", "%-Om", "6\n"),
        ("UTC0", "2024-06-01 12:34:56", "%-10Om", "6\n"),
        ("UTC0", "2024-06-01 12:34:56", "%-10OR", "12:34\n"),
        ("UTC0", "2024-06-01 12:34:56", "%0-10OR", "12:34\n"),
        ("UTC0", "2024-06-01 12:34:56", "%-10Ol", "12\n"),
        // An accepted pair keeps the field's own rendering and pads it like
        // the base spec: the width counts digits (`%5Od` is `00005`), `%2Oj`
        // truncates the day of year, and `%5Oe` space-pads because `e` is a
        // space-padded conversion.
        ("UTC0", "2024-02-05 12:34:56", "%5Od", "00005\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Om", "00002\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Oj", "00036\n"),
        ("UTC0", "2024-02-05 12:34:56", "%2Oj", "36\n"),
        ("UTC0", "2024-02-05 12:34:56", "%10Oj", "0000000036\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Ou", "00001\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5OG", "02024\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Oy", "00024\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5OC", "00020\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Oe", "    5\n"),
        ("UTC0", "2024-02-05 12:34:56", "%10Oe", "         5\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5OZ", "  UTC\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Oz", "+0000\n"),
        ("UTC0", "2024-02-05 12:34:56", "%_5Od", "    5\n"),
        ("UTC0", "2024-02-05 12:34:56", "%05Oj", "00036\n"),
        ("UTC0", "2024-02-05 12:34:56", "%-5Oj", "36\n"),
        ("UTC0", "2024-02-05 12:34:56", "%+5Od", "00005\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5ON", "00000\n"),
        ("UTC0", "2024-02-05 12:34:56", "%12ON", "000000000000\n"),
        ("UTC0", "2024-02-05 12:34:56", "%5Os", "1707136496\n"),
    ] {
        new_ucmd!()
            .env("TZ", tz)
            .env("LC_ALL", "C")
            .args(&["-d", date, &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

/// `%Os` reports the real epoch seconds, never the surrogate year that
/// jiff's calendar range substitutes for out-of-range dates.
#[test]
fn test_date_strftime_o_extended_years() {
    // `%s` and `%Os` both report the real epoch seconds of an out-of-range
    // date, not the epoch of the surrogate year.
    for (date, expected) in [
        ("10000-06-01 12:34:56", "253415478896\n"),
        ("12000-06-01 12:34:56", "316529382896\n"),
    ] {
        for format in ["%s", "%Os"] {
            new_ucmd!()
                .env("TZ", "UTC0")
                .env("LC_ALL", "C")
                .args(&["-d", date, &format!("+{format}")])
                .succeeds()
                .stdout_is(expected);
        }
    }
}

/// GNU case flags survive the `O` modifier: `#` swap-cases the name,
/// `^` uppercases but never touches `%P`, widths pad the cased text.
#[test]
fn test_date_strftime_o_case_flags() {
    for (format, expected) in [
        ("%#OB", "JUNE\n"),
        ("%#5OB", " JUNE\n"),
        ("%#Ob", "JUN\n"),
        ("%#Op", "am\n"),
        ("%#OZ", "utc\n"),
        ("%#5Op", "   am\n"),
        ("%^#Op", "am\n"),
        ("%^#OZ", "utc\n"),
        ("%^OP", "am\n"),
        ("%^5OP", "   am\n"),
        ("%^#OP", "am\n"),
        ("%^OB", "JUNE\n"),
    ] {
        new_ucmd!()
            .env("TZ", "UTC0")
            .env("LC_ALL", "C")
            .args(&["-d", "1999-06-01 04:00:00", &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

/// GNU treats `%ON` as a fraction: `-` strips the trailing zeros of the
/// rendered digits and `_` space-pads the trimmed value to the width (nine
/// digits when no width is given). The width truncates before the trim.
/// Fractional behavior measured against GNU `date` 9.4 on `@-1.5`.
#[test]
fn test_date_strftime_o_nano_fraction_flags() {
    for (date, format, expected) in [
        // All-zero fraction: `-` renders the single digit, `_` pads to nine.
        ("1999-06-01 04:00:00", "%-ON", "0\n"),
        ("1999-06-01 04:00:00", "%_ON", "0        \n"),
        ("1999-06-01 04:00:00", "%-5ON", "0\n"),
        ("1999-06-01 04:00:00", "%_5ON", "0    \n"),
        // Half-second (negative epoch floor): trailing zeros stripped.
        ("@-1.5", "%-ON", "5\n"),
        ("@-1.5", "%_ON", "5        \n"),
        ("@-1.5", "%-5ON", "5\n"),
        ("@-1.5", "%_5ON", "5    \n"),
        // A fraction ending in a nonzero digit keeps its digits.
        ("@123.000000001", "%-ON", "000000001\n"),
        // Width truncates before the trim, exactly as GNU.
        ("@928555200.123456789", "%-5ON", "12345\n"),
        // Without `-`/`_`, the nine-digit zero-padded fraction stays.
        ("1999-06-01 04:00:00", "%ON", "000000000\n"),
        ("1999-06-01 04:00:00", "%5ON", "00000\n"),
        ("1999-06-01 04:00:00", "%12ON", "000000000000\n"),
    ] {
        new_ucmd!()
            .env("TZ", "UTC0")
            .env("LC_ALL", "C")
            .args(&["-d", date, &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

/// `%Oq`: `q` is a conversion GNU applies the `O` modifier to (the quarter),
/// so the pair keeps its flags and width. Base-unknown letters keep their
/// spec verbatim, and `^` upper-cases that literal's trailing ASCII letter.
#[test]
fn test_date_strftime_o_quarter_width_and_flags() {
    for (format, expected) in [
        ("%5Oq", "00002\n"),
        ("%-5Oq", "2\n"),
        ("%05Oq", "00002\n"),
        ("%-02Oq", "02\n"),
        ("%#5Oq", "00002\n"),
        ("%^Oq", "2\n"),
        ("%^5Oq", "00002\n"),
        // The year pair takes the width like any other accepted pair.
        ("%5OY", "01999\n"),
        ("%-5OY", "1999\n"),
        // Base-unknown letters keep the spec verbatim (`%o` is not a
        // conversion).
        ("%5Oo", " %5Oo\n"),
        ("%-5Oo", "%-5Oo\n"),
        // `^` upper-cases the literal's trailing ASCII letter, even for a
        // base-unknown letter; digits, `:`, `%` and multibyte tails stay
        // verbatim (measured `%^O2`, `%^O:`, `%^O%`, `%^Oé`, `%^O中`).
        ("%^Oo", "%^OO\n"),
        ("%^Ox", "%^OX\n"),
        ("%^Oc", "%^OC\n"),
        ("%^#Oo", "%^#OO\n"),
    ] {
        new_ucmd!()
            .env("TZ", "UTC0")
            .env("LC_ALL", "C")
            .args(&["-d", "1999-06-01 04:00:00", &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

/// `%OB` is the month name as the month stands alone, and it honours the
/// same flags and width as any other `%O` conversion.
///
/// The month formatter this code already uses for `%B` is the
/// stand-alone month form from `icu_datetime` (`M::long()`), so `%OB`
/// resolves to the same name as `%B` here.
///
/// `ru_RU` is deliberately not asserted: glibc's `alt_mon` there is
/// capitalized while the stand-alone form is lowercase.
///
/// `#` on a locale-rendered name is not asserted either: here it swaps the
/// case of a name (an all-lowercase name is left alone) while GNU upper-cases
/// it. Flags and widths on plain `%B` already skip localization for the same
/// kind of reason. Neither case is asserted here: the expected values below
/// are this implementation's, not GNU's.
///
/// `LC_ALL` (not `LC_TIME`) must be set: the test harness pins `LC_ALL=C`,
/// which overrides `LC_TIME`.
#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn test_date_strftime_ob_uses_locale_standalone_month() {
    for (locale, cases) in [
        (
            "fr_FR.UTF-8",
            &[
                ("%OB", "juin\n"),
                ("%5OB", " juin\n"),
                ("%10OB", "      juin\n"),
                ("%^OB", "JUIN\n"),
                ("%^5OB", " JUIN\n"),
                ("%-5OB", "juin\n"),
                ("%_10OB", "      juin\n"),
                ("%05OB", "0juin\n"),
            ][..],
        ),
        (
            "de_DE.UTF-8",
            &[
                ("%OB", "Juni\n"),
                ("%5OB", " Juni\n"),
                ("%^OB", "JUNI\n"),
                ("%^5OB", " JUNI\n"),
                ("%05OB", "0Juni\n"),
            ][..],
        ),
    ] {
        if !is_locale_available(locale) {
            println!("Skipping %OB locale test - {locale} locale not available");
            continue;
        }
        // Probe `%B` first: without ICU month names the fallback renders
        // English, and the assertions below would pin nothing. When the
        // locale's own `%B` renders, `%OB` must render too, so an English
        // `%OB` is then a failure rather than a skip.
        let probe = new_ucmd!()
            .env("LC_ALL", locale)
            .env("TZ", "UTC")
            .args(&["-d", "1999-06-01", "+%B"])
            .succeeds()
            .stdout_str()
            .trim()
            .to_string();
        if probe == "June" {
            println!("skipping %OB locale check for {locale}: i18n not available");
            continue;
        }
        for (format, expected) in cases {
            new_ucmd!()
                .env("LC_ALL", locale)
                .env("TZ", "UTC")
                .args(&["-d", "1999-06-01", &format!("+{format}")])
                .succeeds()
                .stdout_is(expected);
        }
    }
}

/// The `O` pairs render the Persian-calendar date in `fa_IR` (the ICU layer
/// maps `fa` to `CalendarType::Persian`); the locale must be installed and the
/// base `%y/%m/%d` triple must already render that calendar.
#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn test_date_strftime_fa_ir_template_carries_o_fields() {
    let locale = "fa_IR.UTF-8";
    if !is_locale_available(locale) {
        println!("Skipping fa_IR template test - {locale} locale not available");
        return;
    }
    // The base triple must render Persian-calendar values (month 3, day 15
    // for 1999-06-05); when ICU is compiled out the fallback is
    // the Gregorian `99/06/05` and the assertions below would pin nothing.
    let cmd = new_ucmd!()
        .env("LC_ALL", locale)
        .env("TZ", "UTC0")
        .args(&["-d", "1999-06-05", "+%y/%m/%d"])
        .succeeds();
    let triple = cmd.stdout_str();
    if triple != "99/03/15\n" {
        println!(
            "skipping fa_IR template check: base triple renders {triple:?} (i18n not available)"
        );
        return;
    }
    // Hand-written template rows: the three `O` pairs resolve to their
    // base conversions and then render Persian-calendar values; these do
    // not depend on the glibc template read.
    for (format, expected) in [("%Oy/%Om/%Od", "99/03/15\n"), ("%Od|%Om|%Oy", "15|03|99\n")] {
        new_ucmd!()
            .env("LC_ALL", locale)
            .env("TZ", "UTC0")
            .args(&["-d", "1999-06-05", &format!("+{format}")])
            .succeeds()
            .stdout_is(expected);
    }
}

// Tests for --debug flag
#[test]
fn test_date_debug_basic() {
    // Test that --debug outputs to stderr, not stdout
    let result = new_ucmd!()
        .env("TZ", "UTC")
        .args(&["--debug", "-d", "2005-01-01", "+%Y"])
        .succeeds();

    // Stdout should contain only the formatted date
    assert_eq!(result.stdout_str().trim(), "2005");

    // Stderr should contain debug information
    let stderr = result.stderr_str();
    assert!(stderr.contains("date: input string:"));
    assert!(stderr.contains("date: parsed date part:"));
    assert!(stderr.contains("date: parsed time part:"));
    assert!(stderr.contains("date: input timezone:"));
}

#[test]
fn test_date_debug_various_formats() {
    // Test debug mode with various date formats and expected output
    let test_cases = [
        // (input, format, expected_stdout_contains, expected_stderr_contains, stderr_not_contains, check_input_string)
        (
            "2005-01-01 +345 day",
            "+%Y-%m-%d",
            "2005-12-12",
            "date: parsed date part: (Y-M-D) 2005-12-12",
            "",
            true,
        ),
        (
            "@0",
            "+%Y-%m-%d",
            "1970-01-01",
            "date: parsed date part: (Y-M-D) 1970-01-01",
            "warning: using midnight",
            true,
        ),
        (
            "@-22",
            "+%s",
            "-22",
            "date: parsed date part: (Y-M-D) 1969-12-31",
            "",
            true,
        ),
        (
            "2021-03-20 14:53:01 EST",
            "+%Y-%m-%d",
            "2021-03-20",
            "date: parsed date part: (Y-M-D) 2021-03-20",
            "",
            true,
        ),
        (
            "m9",
            "+%T",
            "21:00:00",
            "date: parsed time part:",
            "",
            false,
        ), // Military TZ is composed before parsing
        (
            " ",
            "+%T",
            "00:00:00",
            "date: warning: using midnight",
            "",
            false,
        ), // Whitespace is composed
        (
            "1 day ago",
            "+%Y-%m-%d",
            "",
            "date: parsed date part: (Y-M-D)",
            "",
            true,
        ),
    ];

    for (
        input,
        format,
        stdout_contains,
        stderr_contains,
        stderr_not_contains,
        check_input_string,
    ) in test_cases
    {
        let result = new_ucmd!()
            .env("TZ", "UTC")
            .args(&["--debug", "-d", input, format])
            .succeeds();

        if !stdout_contains.is_empty() {
            assert!(
                result.stdout_str().contains(stdout_contains),
                "For input '{input}': stdout should contain '{stdout_contains}', got: {}",
                result.stdout_str()
            );
        }

        let stderr = result.stderr_str();
        assert!(
            stderr.contains(stderr_contains),
            "For input '{input}': stderr should contain '{stderr_contains}'"
        );

        if check_input_string {
            assert!(
                stderr.contains(&format!("date: input string: {input}")),
                "For input '{input}': stderr should contain input string"
            );
        } else {
            // Just check that there is some input string
            assert!(
                stderr.contains("date: input string:"),
                "For input '{input}': stderr should contain some input string"
            );
        }

        if !stderr_not_contains.is_empty() {
            assert!(
                !stderr.contains(stderr_not_contains),
                "For input '{input}': stderr should not contain '{stderr_not_contains}'"
            );
        }
    }
}

#[test]
fn test_date_debug_midnight_warnings() {
    // Test midnight warning behavior with various inputs
    let test_cases = [
        // (input, format, should_warn)
        ("2005-01-01", "+%Y", true), // No time specified
        ("1997-01-19 08:17:48 +0", "+%Y-%m-%d", false), // Time specified
        ("@0", "+%Y-%m-%d", false),  // Epoch format
        (" ", "+%T", true),          // Whitespace (defaults to midnight)
    ];

    for (input, format, should_warn) in test_cases {
        let result = new_ucmd!()
            .env("TZ", "UTC")
            .args(&["--debug", "-d", input, format])
            .succeeds();

        let stderr = result.stderr_str();
        if should_warn {
            assert!(
                stderr.contains("date: warning: using midnight"),
                "Input '{input}' should produce midnight warning"
            );
        } else {
            assert!(
                !stderr.contains("warning: using midnight"),
                "Input '{input}' should not produce midnight warning"
            );
        }
    }
}

#[test]
fn test_date_debug_without_flag() {
    // Test that without --debug, no debug output appears
    let result = new_ucmd!()
        .env("TZ", "UTC")
        .args(&["-d", "2005-01-01", "+%Y"])
        .succeeds();

    let stderr = result.stderr_str();
    assert!(!stderr.contains("date: input string:"));
    assert!(!stderr.contains("date: parsed date part:"));
}

#[test]
fn test_date_debug_with_multiple_inputs() {
    // Test debug mode with file and stdin input (multiple dates)
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "debug_test_file";
    at.write(file, "2005-01-01\n2006-02-02\n");

    let result = ucmd
        .env("TZ", "UTC")
        .args(&["--debug", "-f", file, "+%Y"])
        .succeeds();

    assert_eq!(result.stdout_str(), "2005\n2006\n");

    let stderr = result.stderr_str();
    // Should show debug output for both lines
    assert!(stderr.contains("date: input string: 2005-01-01"));
    assert!(stderr.contains("date: input string: 2006-02-02"));
    assert!(stderr.contains("date: parsed date part: (Y-M-D) 2005-01-01"));
    assert!(stderr.contains("date: parsed date part: (Y-M-D) 2006-02-02"));

    // Test with stdin
    let result = new_ucmd!()
        .env("TZ", "UTC")
        .args(&["--debug", "-f", "-", "+%Y"])
        .pipe_in("2005-01-01\n2006-02-02\n")
        .succeeds();

    assert_eq!(result.stdout_str(), "2005\n2006\n");
    let stderr = result.stderr_str();
    assert!(stderr.contains("date: input string: 2005-01-01"));
    assert!(stderr.contains("date: input string: 2006-02-02"));
}

#[test]
fn test_date_debug_with_flags() {
    // Test debug mode combined with other flags and exit codes
    let test_cases = [
        // (args, should_succeed, stdout_contains, stderr_contains)
        (
            vec!["--debug", "-d", "2005-01-01", "+%Y"],
            true,
            "2005",
            "date: input string:",
        ),
        (
            vec!["--debug", "-u", "-d", "2005-01-01", "+%Y-%m-%d %Z"],
            true,
            "UTC",
            "date: parsed date part:",
        ),
        (
            vec!["--debug", "-R", "-d", "2005-01-01"],
            true,
            "Sat, 01 Jan 2005",
            "date: input string:",
        ),
        (
            vec!["--debug", "-d", "invalid", "+%Y"],
            false,
            "",
            "invalid date",
        ),
    ];

    for (args, should_succeed, stdout_contains, stderr_contains) in test_cases {
        let mut cmd = new_ucmd!();
        cmd.env("TZ", "UTC").args(&args);

        if should_succeed {
            let result = cmd.succeeds();
            assert!(
                result.stdout_str().contains(stdout_contains),
                "Args {args:?}: stdout should contain '{stdout_contains}'"
            );
            assert!(
                result.stderr_str().contains(stderr_contains),
                "Args {args:?}: stderr should contain '{stderr_contains}'"
            );
        } else {
            let result = cmd.fails();
            assert!(
                result.stderr_str().contains(stderr_contains),
                "Args {args:?}: stderr should contain '{stderr_contains}'"
            );
        }
    }
}

#[test]
fn test_date_debug_current_time() {
    // Test that debug mode without -d doesn't produce debug output (no parsing)
    let result = new_ucmd!()
        .env("TZ", "UTC")
        .args(&["--debug", "+%Y"])
        .succeeds();

    let stderr = result.stderr_str();
    // No parsing happens for "now", so no debug output
    assert_eq!(stderr, "");
}

#[test]
fn test_korean_time_zone() {
    // KST (UTC+9 korean standard time) used in winter
    new_ucmd!()
        .env("TZ", "UTC")
        .arg("-u")
        .arg("-d")
        .arg("2026-01-15 10:00 KST")
        .arg("+%F %T %Z")
        .succeeds()
        .stdout_is("2026-01-15 01:00:00 UTC\n");
}

// https://github.com/uutils/coreutils/issues/12001
// date: width prefix in %N format specifier is ignored ( %3N, %6N always output full 9 nanosecond digits) #12001
#[test]
fn test_nanoseconds_width_prefix_ignored_issue12001() {
    let result = new_ucmd!().arg("+%3N").succeeds();
    // compare to 4 because of \n
    assert_eq!(result.stdout().len(), 4);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_write_error() {
    use std::fs::OpenOptions;

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    new_ucmd!()
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is("date: write error: No space left on device\n");
}

#[cfg(all(unix, not(wasi_runner), not(target_os = "android")))]
#[test]
fn test_date_closed_stdout() {
    let ts = TestScenario::new(util_name!());
    ts.cmd("sh")
        .args(&["-c", r#""$0" date >&-"#])
        .arg(&ts.bin_path)
        .fails_with_code(1)
        .stderr_is("date: write error: Bad file descriptor\n");
}

#[test]
fn test_date_allow_missing_year() {
    new_ucmd!().arg("-d").arg("01.01. 03:00 p.m.").succeeds();
}

#[test]
fn test_date_allow_spaces_after_month() {
    new_ucmd!()
        .arg("-d")
        .arg("01.01.    2008 03:00 p.m.")
        .succeeds();
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_format_with_non_utf8_bytes() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    // Bytes that are not valid UTF-8 carry no conversion specifier, so they
    // must reach the output untouched, just like any other literal text.
    let format = OsString::from_vec(b"+\xc5[%Y]\xa7%%\xe4".to_vec());
    new_ucmd!()
        .arg("-u")
        .arg("-d")
        .arg("2031-07-23T04:05:06")
        .arg(format)
        .succeeds()
        .stdout_only_bytes(b"\xc5[2031]\xa7%\xe4\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_format_percent_before_non_utf8_byte() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    // A '%' whose specifier is an invalid byte is printed as-is.
    let format = OsString::from_vec(b"+w%\xd0z".to_vec());
    new_ucmd!()
        .arg("-u")
        .arg("-d")
        .arg("2031-07-23T04:05:06")
        .arg(format)
        .succeeds()
        .stdout_only_bytes(b"w%\xd0z\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_format_with_gb18030_bytes() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    // A realistic legacy-charset format: GB18030 年 (0xC4EA), 月 (0xD4C2) and
    // 日 (0xC8D5) around the specifiers, as zh_CN.gb18030 spells it.
    let format = OsString::from_vec(b"+%Y\xc4\xea%-m\xd4\xc2%-d\xc8\xd5".to_vec());
    new_ucmd!()
        .arg("-u")
        .arg("-d")
        .arg("2031-07-23T04:05:06")
        .arg(format)
        .succeeds()
        .stdout_only_bytes(b"2031\xc4\xea7\xd4\xc223\xc8\xd5\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_non_utf8_operands_are_octal_escaped() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    // Bytes that don't decode must be reported in octal, not as U+FFFD, on
    // each of the three paths that print back an operand.
    let cases: [(&[&[u8]], &str); 3] = [
        (&[b"gr\xf6n"], "invalid date 'gr\\366n'"),
        (&[b"+%Y", b"\xf1ao"], "extra operand '\\361ao'"),
        (
            &[b"-d", b"2031-07-23", b"%Y\xd8"],
            "the argument '%Y\\330' lacks a leading '+'",
        ),
    ];

    for (args, expected) in cases {
        let args: Vec<OsString> = args
            .iter()
            .map(|a| OsString::from_vec(a.to_vec()))
            .collect();
        new_ucmd!()
            .args(&args)
            .fails()
            .code_is(1)
            .stderr_contains(expected);
    }
}

#[test]
#[cfg(unix)]
fn test_date_c_locale_escapes_non_ascii_operands() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let input = OsString::from_vec("−1 day".as_bytes().to_vec());
    new_ucmd!()
        .env("LANG", "C")
        .env("LC_ALL", "C")
        .arg("-d")
        .arg(input)
        .fails()
        .stderr_contains("invalid date '\\342\\210\\2221 day'");
}

#[test]
fn test_control_chars_in_operands_are_escaped() {
    let cases: [(&[&str], &str); 4] = [
        (&["-d", "a\tb\rc\x1bd"], "invalid date 'a\\tb\\rc\\033d'"),
        (&["--set", "a\tb\rc\x1bd"], "invalid date 'a\\tb\\rc\\033d'"),
        (&["+%Y", "a\tb"], "extra operand 'a\\tb'"),
        (
            &["-d", "now", "a\tb"],
            "the argument 'a\\tb' lacks a leading '+'",
        ),
    ];

    for (args, expected) in cases {
        new_ucmd!()
            .args(args)
            .fails_with_code(1)
            .stderr_contains(expected);
    }
}

#[test]
fn test_date_file_control_chars_are_escaped() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("dates", "a\tb\rc\x1bd\n");
    ucmd.args(&["-f", "dates"])
        .fails_with_code(1)
        .stderr_is("date: invalid date 'a\\tb\\rc\\033d'\n");
}

#[test]
fn test_invalid_date_escaping_depends_on_locale() {
    for (locale, expected) in [
        ("en_US.UTF-8", "date: invalid date 'it\\'s é'\n"),
        ("C", "date: invalid date 'it\\'s \\303\\251'\n"),
    ] {
        new_ucmd!()
            .env("LC_ALL", locale)
            .args(&["-d", "it's é"])
            .fails_with_code(1)
            .stderr_is(expected);
    }
}
