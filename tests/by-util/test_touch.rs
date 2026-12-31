// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (formats) cymdhm cymdhms datetime filestat mdhm mdhms mktime preopen strtime ymdhm ymdhms

use filetime::FileTime;
#[cfg(not(target_os = "freebsd"))]
use filetime::set_symlink_file_times;
use jiff::{fmt::strtime, tz::TimeZone};
use rstest::rstest;
use std::fs::remove_file;
use std::path::PathBuf;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::{AtPath, TestScenario};
use uutests::util_name;

fn get_file_times(at: &AtPath, path: &str) -> (FileTime, FileTime) {
    let m = at.metadata(path);
    (
        FileTime::from_last_access_time(&m),
        FileTime::from_last_modification_time(&m),
    )
}

#[cfg(not(target_os = "freebsd"))]
fn get_symlink_times(at: &AtPath, path: &str) -> (FileTime, FileTime) {
    let m = at.symlink_metadata(path);
    (
        FileTime::from_last_access_time(&m),
        FileTime::from_last_modification_time(&m),
    )
}

fn set_file_times(at: &AtPath, path: &str, atime: FileTime, mtime: FileTime) {
    filetime::set_file_times(at.plus(path), atime, mtime).unwrap();
}

fn str_to_filetime(format: &str, s: &str) -> FileTime {
    let tm = strtime::parse(format, s).unwrap();
    let dt = tm.to_datetime().unwrap();
    let ts = dt.to_zoned_datetime(TimeZone::UTC).unwrap().timestamp();
    FileTime::from_unix_time(ts.as_second(), ts.subsec_nanosecond() as u32)
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_touch_default() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_default_file";

    ucmd.arg(file).succeeds().no_stderr();

    assert!(at.file_exists(file));
}

#[test]
fn test_touch_no_create_file_absent() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_no_create_file_absent";

    ucmd.arg("-c").arg(file).succeeds().no_stderr();

    assert!(!at.file_exists(file));
}

#[test]
fn test_touch_no_create_file_exists() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_no_create_file_exists";

    at.touch(file);
    assert!(at.file_exists(file));

    ucmd.arg("-c").arg(file).succeeds().no_stderr();

    assert!(at.file_exists(file));
}

#[test]
fn test_touch_set_mdhm_time() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_mdhm_time";

    ucmd.args(&["-t", "01011234", file]).succeeds().no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime(
        "%Y%m%d%H%M",
        &format!("{}01010000", time::OffsetDateTime::now_utc().year()),
    );
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45240);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45240);
}

#[test]
fn test_touch_set_mdhms_time() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_mdhms_time";

    ucmd.args(&["-t", "01011234.56", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime(
        "%Y%m%d%H%M.%S",
        &format!("{}01010000.00", time::OffsetDateTime::now_utc().year()),
    );
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45296);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45296);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn test_touch_2_digit_years_68() {
    // 68 and before are 20xx
    // it will fail on 32 bits, because of wraparound for anything after
    // 2038-01-19
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_two_digit_68_time";

    ucmd.args(&["-t", "6801010000", file])
        .succeeds()
        .no_output();

    assert!(at.file_exists(file));

    //  January 1, 2068, 00:00:00
    let expected = FileTime::from_unix_time(3_092_601_600, 0);
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[test]
fn test_touch_2_digit_years_2038() {
    // Same as test_touch_2_digit_years_68 but for 32 bits systems
    // we test a date before the y2038 bug
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_two_digit_68_time";

    ucmd.args(&["-t", "3801010000", file])
        .succeeds()
        .no_output();

    assert!(at.file_exists(file));

    // January 1, 2038, 00:00:00
    let expected = FileTime::from_unix_time(2_145_916_800, 0);
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[uutests::wasi_ignore(PreEpochTimestampsUnrepresentable)]
#[test]
fn test_touch_2_digit_years_69() {
    // 69 and after are 19xx
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_two_digit_69_time";

    ucmd.args(&["-t", "6901010000", file])
        .succeeds()
        .no_output();

    assert!(at.file_exists(file));
    // January 1, 1969, 00:00:00
    let expected = FileTime::from_unix_time(-31_536_000, 0);
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[test]
fn test_touch_set_ymdhm_time() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_ymdhm_time";

    ucmd.args(&["-t", "1501011234", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45240);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45240);
}

#[test]
fn test_touch_set_ymdhms_time() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_ymdhms_time";

    ucmd.args(&["-t", "1501011234.56", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M.%S", "201501010000.00");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45296);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45296);
}

#[test]
fn test_touch_set_cymdhm_time() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_cymdhm_time";

    ucmd.args(&["-t", "201501011234", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45240);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45240);
}

#[test]
fn test_touch_set_cymdhms_time() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_cymdhms_time";

    ucmd.args(&["-t", "201501011234.56", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M.%S", "201501010000.00");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45296);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45296);
}

#[test]
fn test_touch_set_only_atime() {
    let atime_args = [
        "-a",
        "--time=access",
        "--time=atime",
        "--time=atim", // spell-checker:disable-line
        "--time=a",
        "--time=use",
    ];
    let file = "test_touch_set_only_atime";

    for atime_arg in atime_args {
        let (at, mut ucmd) = at_and_ucmd!();

        ucmd.args(&["-t", "201501011234", atime_arg, file])
            .succeeds()
            .no_stderr();

        assert!(at.file_exists(file));

        let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");
        let (atime, mtime) = get_file_times(&at, file);
        assert_ne!(atime, mtime);
        assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45240);
    }
}

#[test]
fn test_touch_set_only_mtime_failed() {
    let file = "test_touch_set_only_mtime";

    new_ucmd!()
        .args(&["-t", "2015010112342", "-m", file])
        .fails();
}

#[test]
fn test_touch_set_both_time_and_reference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ref_file = "test_touch_reference";
    let file = "test_touch_set_both_time_and_reference";

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");

    at.touch(ref_file);
    set_file_times(&at, ref_file, start_of_year, start_of_year);
    assert!(at.file_exists(ref_file));

    ucmd.args(&["-t", "2015010112342", "-r", ref_file, file])
        .fails();
}

#[test]
fn test_touch_set_both_date_and_reference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ref_file = "test_touch_reference";
    let file = "test_touch_set_both_date_and_reference";

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501011234");

    at.touch(ref_file);
    set_file_times(&at, ref_file, start_of_year, start_of_year);
    assert!(at.file_exists(ref_file));

    ucmd.args(&["-d", "Thu Jan 01 12:34:00 2015", "-r", ref_file, file])
        .succeeds()
        .no_stderr();
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, start_of_year);
    assert_eq!(mtime, start_of_year);
}

#[test]
fn test_touch_set_both_offset_date_and_reference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ref_file = "test_touch_reference";
    let file = "test_touch_set_both_date_and_reference";

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501011234");
    let five_days_later = str_to_filetime("%Y%m%d%H%M", "201501061234");

    at.touch(ref_file);
    set_file_times(&at, ref_file, start_of_year, start_of_year);
    assert!(at.file_exists(ref_file));

    ucmd.args(&["-d", "+5 days", "-r", ref_file, file])
        .succeeds()
        .no_stderr();
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, five_days_later);
    assert_eq!(mtime, five_days_later);
}

#[test]
fn test_touch_offset_date_against_reference_with_different_atime_mtime() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ref_file = "test_touch_reference_different_atime_mtime";
    let file = "test_touch_offset_date_different_atime_mtime";

    let ref_atime = str_to_filetime("%Y%m%d%H%M", "201501011234");
    let ref_mtime = str_to_filetime("%Y%m%d%H%M", "201502021234");

    at.touch(ref_file);
    set_file_times(&at, ref_file, ref_atime, ref_mtime);

    // Each result is offset from its own reference time.
    ucmd.args(&["-d", "+1 day", "-r", ref_file, file])
        .succeeds()
        .no_stderr();
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, str_to_filetime("%Y%m%d%H%M", "201501021234"));
    assert_eq!(mtime, str_to_filetime("%Y%m%d%H%M", "201502031234"));
}

#[test]
fn test_touch_set_both_time_and_date() {
    let file = "test_touch_set_both_time_and_date";

    new_ucmd!()
        .args(&[
            "-t",
            "2015010112342",
            "-d",
            "Thu Jan 01 12:34:00 2015",
            file,
        ])
        .fails();
}

#[test]
fn test_touch_set_only_mtime() {
    let mtime_args = ["-m", "--time=modify", "--time=mtime", "--time=m"];
    let file = "test_touch_set_only_mtime";

    for mtime_arg in mtime_args {
        let (at, mut ucmd) = at_and_ucmd!();

        ucmd.args(&["-t", "201501011234", mtime_arg, file])
            .succeeds()
            .no_stderr();

        assert!(at.file_exists(file));

        let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");
        let (atime, mtime) = get_file_times(&at, file);
        assert_ne!(atime, mtime);
        assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45240);
    }
}

#[test]
fn test_touch_set_both() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_both";

    ucmd.args(&["-t", "201501011234", "-a", "-m", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - start_of_year.unix_seconds(), 45240);
    assert_eq!(mtime.unix_seconds() - start_of_year.unix_seconds(), 45240);
}

#[rstest]
#[case::date(&["-d", "@6", "-d", "@7"], (7, 7))]
#[case::date_after_invalid(&["-d", "bogus", "--date=@7"], (7, 7))]
#[case::timestamp(&["-t", "197001010000.06", "-t", "197001010000.07"], (7, 7))]
#[case::reference(&["-r", "missing", "-r", "ref"], (7, 7))]
#[case::access(&["-a", "-a", "-d", "@7"], (7, 5))]
#[case::modification(&["-m", "-m", "-d", "@7"], (5, 7))]
#[case::time_same(&["--time=atime", "--time=access", "-d", "@7"], (7, 5))]
#[case::time_both(&["--time=atime", "--time=mtime", "-d", "@7"], (7, 7))]
#[case::no_create(&["-c", "-c", "-d", "@7"], (7, 7))]
fn test_touch_repeated_options(#[case] args: &[&str], #[case] times: (i64, i64)) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("ref");
    set_file_times(
        &at,
        "ref",
        FileTime::from_unix_time(7, 0),
        FileTime::from_unix_time(7, 0),
    );
    at.touch("f");
    set_file_times(
        &at,
        "f",
        FileTime::from_unix_time(5, 0),
        FileTime::from_unix_time(5, 0),
    );

    ucmd.args(args).arg("f").succeeds().no_output();

    let (atime, mtime) = get_file_times(&at, "f");
    assert_eq!((atime.unix_seconds(), mtime.unix_seconds()), times);
}

#[test]
// FixME: Fails on freebsd because of a different nanos
#[cfg(not(target_os = "freebsd"))]
fn test_touch_no_dereference() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_touch_no_dereference_a";
    let file_b = "test_touch_no_dereference_b";
    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");
    let end_of_year = str_to_filetime("%Y%m%d%H%M", "201512312359");

    at.touch(file_a);
    set_file_times(&at, file_a, start_of_year, start_of_year);
    at.symlink_file(file_a, file_b);
    assert!(at.file_exists(file_a));
    assert!(at.is_symlink(file_b));

    ucmd.args(&["-t", "201512312359", "-h", file_b])
        .succeeds()
        .no_stderr();

    let (atime, mtime) = get_symlink_times(&at, file_b);
    assert_eq!(atime, mtime);
    assert_eq!(atime, end_of_year);
    assert_eq!(mtime, end_of_year);

    let (atime, mtime) = get_file_times(&at, file_a);
    assert_eq!(atime, mtime);
    assert_eq!(atime, start_of_year);
    assert_eq!(mtime, start_of_year);
}

#[test]
fn test_touch_reference() {
    let scenario = TestScenario::new(util_name!());
    let (at, mut _ucmd) = (scenario.fixtures.clone(), scenario.ucmd());
    let file_a = "test_touch_reference_a";
    let file_b = "test_touch_reference_b";
    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501010000");

    at.touch(file_a);
    set_file_times(&at, file_a, start_of_year, start_of_year);
    assert!(at.file_exists(file_a));
    for opt in ["-r", "--ref", "--reference"] {
        scenario
            .ccmd("touch")
            .args(&[opt, file_a, file_b])
            .succeeds()
            .no_stderr();

        assert!(at.file_exists(file_b));

        let (atime, mtime) = get_file_times(&at, file_b);
        assert_eq!(atime, mtime);
        assert_eq!(atime, start_of_year);
        assert_eq!(mtime, start_of_year);
        let _ = remove_file(file_b);
    }
}

#[test]
fn test_touch_reference_dangling() {
    let temp_dir = tempfile::tempdir().unwrap();
    let nonexistent_target = temp_dir.path().join("nonexistent_target");
    let dangling_symlink = temp_dir.path().join("test_touch_reference_dangling");

    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(&nonexistent_target, &dangling_symlink).unwrap();
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(&nonexistent_target, &dangling_symlink).unwrap();
    }

    new_ucmd!()
        .args(&[
            "--reference",
            dangling_symlink.to_str().unwrap(),
            "some_file",
        ])
        .fails()
        .stderr_contains("touch: failed to get attributes of");
}

#[test]
fn test_touch_set_date() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "Thu Jan 01 12:34:00 2015", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "201501011234");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, start_of_year);
    assert_eq!(mtime, start_of_year);
}

#[test]
fn test_touch_set_date2() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "2000-01-23", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let start_of_year = str_to_filetime("%Y%m%d%H%M", "200001230000");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, start_of_year);
    assert_eq!(mtime, start_of_year);
}

#[test]
fn test_touch_set_date3() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "@1623786360", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let expected = FileTime::from_unix_time(1_623_786_360, 0);
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[test]
fn test_touch_set_date4() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "1970-01-01 18:43:33", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let expected = FileTime::from_unix_time(67413, 0);
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[test]
fn test_touch_set_date5() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "1970-01-01 18:43:33.023456789", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    // Slightly different result on Windows for nano seconds
    // TODO: investigate
    #[cfg(windows)]
    let expected = FileTime::from_unix_time(67413, 23_456_700);
    #[cfg(not(windows))]
    let expected = FileTime::from_unix_time(67413, 23_456_789);

    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[test]
fn test_touch_set_date6() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "2000-01-01 00:00", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let expected = FileTime::from_unix_time(946_684_800, 0);

    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[test]
fn test_touch_set_date7() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date";

    ucmd.args(&["-d", "2004-01-16 12:00 +0000", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let expected = FileTime::from_unix_time(1_074_254_400, 0);

    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
fn test_touch_set_date_without_leading_zeroes() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_date_without_leading_zeroes";

    ucmd.env("TZ", "UTC-8")
        .args(&["-d", "2026-6-27 13:12", file])
        .succeeds()
        .no_stderr();

    let expected = FileTime::from_unix_time(1_782_537_120, 0);
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

/// Regression test for <https://github.com/uutils/coreutils/issues/11804>
///
/// Setting a pre-epoch date like `0000-01-01` used to panic on 32-bit targets
/// because the i64 Unix timestamp (~-62 billion) overflowed the i32 `tv_sec`
/// expected by the old nix-based implementation. After switching to rustix
/// (which uses i64 `tv_sec` natively), this should succeed on all targets.
#[uutests::wasi_ignore(PreEpochTimestampsUnrepresentable)]
#[test]
#[cfg(unix)]
fn test_touch_set_date_year_zero() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_year_zero";

    ucmd.args(&["-d", "0000-01-01", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));
}

/// Test for setting the date by a relative time unit.
#[test]
fn test_touch_set_date_relative_smoke() {
    // From the GNU documentation:
    //
    // > The unit of time displacement may be selected by the string
    // > ‘year’ or ‘month’ for moving by whole years or months.  These
    // > are fuzzy units, as years and months are not all of equal
    // > duration.  More precise units are ‘fortnight’ which is worth 14
    // > days, ‘week’ worth 7 days, ‘day’ worth 24 hours, ‘hour’ worth
    // > 60 minutes, ‘minute’ or ‘min’ worth 60 seconds, and ‘second’ or
    // > ‘sec’ worth one second.  An ‘s’ suffix on these units is
    // > accepted and ignored.
    //
    let times = [
        // "-1 year", "+1 year", "-1 years", "+1 years",
        // "-1 month", "+1 month", "-1 months", "+1 months",
        "-1 fortnight",
        "+1 fortnight",
        "-1 fortnights",
        "+1 fortnights",
        "fortnight",
        "fortnights",
        "-1 week",
        "+1 week",
        "-1 weeks",
        "+1 weeks",
        "week",
        "weeks",
        "-1 day",
        "+1 day",
        "-1 days",
        "+1 days",
        "day",
        "days",
        "-1 hour",
        "+1 hour",
        "-1 hours",
        "+1 hours",
        "hour",
        "hours",
        "-1 minute",
        "+1 minute",
        "-1 minutes",
        "+1 minutes",
        "minute",
        "minutes",
        "-1 min",
        "+1 min",
        "-1 mins",
        "+1 mins",
        "min",
        "mins",
        "-1 second",
        "+1 second",
        "-1 seconds",
        "+1 seconds",
        "second",
        "seconds",
        "-1 sec",
        "+1 sec",
        "-1 secs",
        "+1 secs",
        "sec",
        "secs",
    ];
    for time in times {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("f");
        ucmd.args(&["-d", time, "f"]).succeeds().no_output();
    }

    // From the GNU documentation:
    //
    // > The string ‘tomorrow’ is worth one day in the future
    // > (equivalent to ‘day’), the string ‘yesterday’ is worth one day
    // > in the past (equivalent to ‘day ago’).
    //
    let times = [
        "yesterday",
        "tomorrow",
        "now",
        "2 seconds",
        "2 years 1 week",
        "2 days ago",
        "2 months 1 second",
        "a",
    ];
    for time in times {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("f");
        ucmd.args(&["-d", time, "f"]).succeeds().no_output();
    }
}

#[rstest]
#[case::date(&["-d", "2005-43-21", "file"], "2005-43-21")]
#[case::date_without_operand(&["-d", "zz"], "zz")]
#[case::timestamp_without_operand(&["-t", "zz"], "zz")]
fn test_touch_set_date_wrong_format(#[case] args: &[&str], #[case] date: &str) {
    new_ucmd!()
        .args(args)
        .fails_with_code(1)
        .stderr_only(format!("touch: invalid date format '{date}'\n"));
}

#[test]
fn test_touch_missing_reference_without_operand() {
    new_ucmd!()
        .args(&["-r", "nope"])
        .fails_with_code(1)
        .stderr_only("touch: failed to get attributes of 'nope': No such file or directory\n");
}

#[test]
fn test_touch_valid_date_without_operand() {
    new_ucmd!()
        .args(&["-d", "@5"])
        .fails_with_code(1)
        .stderr_contains("missing file operand");
}

#[test]
fn test_touch_mtime_dst_succeeds() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_set_mtime_dst_succeeds";

    ucmd.args(&["-m", "-t", "202103140300", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let target_time = str_to_filetime("%Y%m%d%H%M", "202103140300");
    let (_, mtime) = get_file_times(&at, file);
    assert_eq!(target_time, mtime);
}

#[uutests::wasi_ignore(NoTzdb)]
#[test]
#[cfg(unix)]
fn test_touch_mtime_dst_fails() {
    let file = "test_touch_set_mtime_dst_fails";

    // Some timezones use daylight savings time, this leads to problems if the
    // specified time is within the jump forward. In EST (UTC-5), there is a
    // jump from 1:59AM to 3:00AM on, March 8 2020, so any thing in-between is
    // invalid.
    // See https://www.gnu.org/software/libc/manual/html_node/TZ-Variable.html
    // for information on the TZ variable, which where the string is copied from.
    new_ucmd!()
        .env("TZ", "EST+5EDT,M3.2.0/2,M11.1.0/2")
        .args(&["-m", "-t", "202003080200", file])
        .fails();
}

#[uutests::wasi_ignore(GuestRootWritablePreopen)]
#[test]
#[cfg(unix)]
fn test_touch_system_fails() {
    let file = "/";
    new_ucmd!()
        .args(&[file])
        .fails()
        .stderr_contains("setting times of '/'");
}

#[uutests::wasi_ignore(GuestRootWritablePreopen)]
#[test]
#[cfg(target_os = "linux")]
fn test_touch_explicit_time_on_root_owned_file_eperm() {
    // Setting explicit timestamps on a file we do not own fails with EPERM
    // (not EACCES), which GNU reports as "Operation not permitted" (#15020).
    if rustix::process::geteuid().is_root() {
        println!("Skipping test when running as root");
        return;
    }
    new_ucmd!()
        .args(&["-d", "2000-01-01", "/"])
        .fails()
        .stderr_only("touch: setting times of '/': Operation not permitted\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_touch_date_now_on_writable_file_owned_by_other() {
    // /dev/null is root-owned but writable, so `-d now` needs only write permission (#15019).
    if rustix::process::geteuid().is_root() {
        return;
    }
    new_ucmd!()
        .args(&["-d", "now", "/dev/null"])
        .succeeds()
        .no_output();
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_touch_fifo() {
    // touch must not hang on a reader-less FIFO and must update its times.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    ucmd.args(&["-d", "2020-01-01 00:00:00", "fifo"])
        .succeeds()
        .no_output();
    assert!(at.is_fifo("fifo"));
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_touch_fifo_does_not_open_it() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    let fifo = at.plus("fifo");

    // A blocking read-only open returns as soon as a writer shows up, so a
    // reader still waiting afterwards proves the FIFO was not opened.
    let reader = {
        let fifo = fifo.clone();
        std::thread::spawn(move || std::fs::File::open(fifo))
    };
    std::thread::sleep(std::time::Duration::from_millis(500));

    ucmd.args(&["-d", "2020-01-01 00:00:00", "fifo"])
        .succeeds()
        .no_output();

    let opened = reader.is_finished();

    // Release the reader so the thread can be joined either way.
    drop(std::fs::OpenOptions::new().write(true).open(&fifo));
    reader.join().unwrap().unwrap();

    assert!(!opened, "touch opened the FIFO");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_touch_device_without_write_permission() {
    use nix::unistd::{AccessFlags, access};

    let device = "/dev/console";
    if rustix::process::geteuid().is_root()
        || access(device, AccessFlags::W_OK) != Err(nix::errno::Errno::EACCES)
    {
        println!("Skipping test without a protected device");
        return;
    }

    new_ucmd!()
        .arg(device)
        .fails_with_code(1)
        .stderr_only(format!(
            "touch: setting times of '{device}': Permission denied\n"
        ));
}

#[uutests::wasi_ignore(NoStdoutFileRedirection)]
#[test]
#[cfg(unix)]
fn test_touch_dash_updates_stdout_file() {
    // `touch -` must update the times of the file open as stdout (fd 1), even
    // when it is read-only, and set them to "now" rather than a 1970 sentinel.
    use std::fs::File;
    use std::time::SystemTime;

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("c");
    // Age the file so the update to "now" is detectable.
    let old = FileTime::from_unix_time(1_000_000, 0);
    filetime::set_file_times(at.plus("c"), old, old).unwrap();

    let file = File::open(at.plus("c")).unwrap();
    ucmd.set_stdout(file).arg("-").succeeds();

    let mtime = at.metadata("c").modified().unwrap();
    let age = SystemTime::now().duration_since(mtime).unwrap();
    assert!(age.as_secs() < 60, "touch - left mtime stale: {age:?}");
}

#[test]
#[cfg(not(windows))]
fn test_touch_trailing_slash() {
    let file = "no-file/";
    new_ucmd!().args(&[file]).fails().stderr_only(format!(
        "touch: cannot touch '{file}': No such file or directory\n"
    ));
}

#[test]
#[cfg(windows)]
fn test_touch_trailing_slash_windows() {
    let file = "no-file/";
    new_ucmd!()
        .args(&[file])
        .fails()
        .stderr_contains(format!("touch: cannot touch '{file}'"));
}

#[test]
fn test_touch_no_such_file_error_msg() {
    let dirname = "nonexistent";
    let filename = "file";
    let path = PathBuf::from(dirname).join(filename);
    let path_str = path.to_str().unwrap();

    new_ucmd!().arg(&path).fails().stderr_only(format!(
        "touch: cannot touch '{path_str}': No such file or directory\n"
    ));
}

#[uutests::wasi_ignore(StdoutDashUnsupported)]
#[test]
#[cfg(not(any(target_os = "freebsd", target_os = "openbsd")))]
fn test_touch_changes_time_of_file_in_stdout() {
    // command like: `touch - 1< ./c`
    // should change the timestamp of c

    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_changes_time_of_file_in_stdout";

    at.touch(file);
    assert!(at.file_exists(file));
    let (_, mtime) = get_file_times(&at, file);

    ucmd.args(&["-"])
        .set_stdout(at.make_file(file))
        .succeeds()
        .no_stderr();

    let (_, mtime_after) = get_file_times(&at, file);
    assert_ne!(mtime_after, mtime);
}

#[uutests::wasi_ignore(PermissionErrorsSurfaceAsEnoent)]
#[test]
#[cfg(unix)]
fn test_touch_permission_denied_error_msg() {
    let (at, mut ucmd) = at_and_ucmd!();

    let dirname = "dir_with_read_only_access";
    let filename = "file";
    let path = PathBuf::from(dirname).join(filename);
    let path_str = path.to_str().unwrap();

    // create dest without write permissions
    at.mkdir(dirname);
    at.set_readonly(dirname);

    let full_path = at.plus_as_string(path_str);
    ucmd.arg(&full_path).fails().stderr_only(format!(
        "touch: cannot touch '{full_path}': Permission denied\n",
    ));
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_touch_existing_unwritable_file_error_msg() {
    use std::fs::OpenOptions;
    use std::path::Path;

    let path = "/etc/passwd";
    let write_error = OpenOptions::new().write(true).open(path).err();
    if rustix::process::geteuid().is_root()
        || !Path::new(path).is_file()
        || write_error.as_ref().and_then(std::io::Error::raw_os_error)
            != Some(rustix::io::Errno::ACCESS.raw_os_error())
    {
        println!("Skipping test without a protected system file");
        return;
    }

    for args in [&[path][..], &["-d", "2000-01-01", path], &["-c", path]] {
        let result = new_ucmd!().args(args).fails();
        assert!(matches!(
            result.stderr_str(),
            "touch: setting times of '/etc/passwd': Permission denied\n"
                | "touch: setting times of '/etc/passwd': Operation not permitted\n"
        ));
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_touch_inaccessible_parent_error_msg() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    if rustix::process::geteuid().is_root() {
        println!("Skipping test when running as root");
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("private");
    at.touch("private/file");
    let dir = at.plus("private");
    let file = at.plus("private/file");
    set_permissions(&dir, Permissions::from_mode(0o000)).unwrap();

    let default = ucmd.arg(&file).run();
    let no_create = new_ucmd!().args(&["-c"]).arg(&file).run();
    let no_deref = new_ucmd!().args(&["-h"]).arg(&file).run();

    set_permissions(&dir, Permissions::from_mode(0o700)).unwrap();

    default.failure();
    default.stderr_only(format!(
        "touch: setting times of '{}': Permission denied\n",
        file.display()
    ));
    no_create.failure();
    no_create.stderr_only(format!(
        "touch: setting times of '{}': Permission denied\n",
        file.display()
    ));
    no_deref.failure();
    no_deref.stderr_only(format!(
        "touch: setting times of '{}': Permission denied\n",
        file.display()
    ));
}

#[test]
fn test_touch_no_args() {
    let mut ucmd = new_ucmd!();
    ucmd.fails().no_stdout().usage_error("missing file operand");
}

#[test]
fn test_no_dereference_no_file() {
    new_ucmd!()
        .args(&["-h", "not-a-file"])
        .fails()
        .stderr_contains("setting times of 'not-a-file': No such file or directory");
    new_ucmd!()
        .args(&["-h", "not-a-file-1", "not-a-file-2"])
        .fails()
        .stderr_contains("setting times of 'not-a-file-1': No such file or directory")
        .stderr_contains("setting times of 'not-a-file-2': No such file or directory");
}

#[test]
fn test_touch_leap_second() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_touch_leap_sec";

    ucmd.args(&["-t", "197001010000.60", file])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));

    let epoch = str_to_filetime("%Y%m%d%H%M", "197001010000");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, mtime);
    assert_eq!(atime.unix_seconds() - epoch.unix_seconds(), 60);
    assert_eq!(mtime.unix_seconds() - epoch.unix_seconds(), 60);
}

#[test]
#[cfg(not(windows))]
// File::create doesn't support trailing separator in Windows
fn test_touch_trailing_slash_no_create() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    ucmd.args(&["-c", "file/"]).fails_with_code(1);

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-c", "no-file/"]).succeeds();
    assert!(
        !at.file_exists("no-file") && !at.dir_exists("no-file") && !at.symlink_exists("no-file")
    );

    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("nowhere", "dangling");
    ucmd.args(&["-c", "dangling/"]).succeeds();
    assert!(!at.file_exists("nowhere"));
    assert!(at.symlink_exists("dangling"));

    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("loop", "loop");
    ucmd.args(&["-c", "loop/"]).fails_with_code(1);
    assert!(!at.file_exists("loop"));

    #[cfg(not(target_vendor = "apple"))]
    // MacOS supports trailing slash for symlinks to files
    {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("file2");
        at.relative_symlink_file("file2", "link1");
        ucmd.args(&["-c", "link1/"]).fails_with_code(1);
        assert!(at.file_exists("file2"));
        assert!(at.symlink_exists("link1"));
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(&["-c", "dir/"]).succeeds();

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir2");
    at.relative_symlink_dir("dir2", "link2");
    ucmd.args(&["-c", "link2/"]).succeeds();
}

#[test]
fn test_touch_no_dereference_ref_dangling() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.relative_symlink_file("nowhere", "dangling");

    ucmd.args(&["-h", "-r", "dangling", "file"]).succeeds();
}

#[test]
fn test_touch_no_dereference_dangling() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("nowhere", "dangling");

    ucmd.args(&["-h", "dangling"]).succeeds();
}

#[uutests::wasi_ignore(StdoutDashUnsupported)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_touch_dash() {
    new_ucmd!().args(&["-h", "-"]).succeeds().no_output();
}

#[test]
#[cfg(wasi_runner)]
fn test_touch_dash_unsupported() {
    new_ucmd!()
        .arg("-")
        .fails_with_code(1)
        .stderr_only("touch: touch - (stdout) is not supported on WASI\n");
}

#[test]
fn test_touch_invalid_date_format() {
    let file = "test_touch_invalid_date_format";

    new_ucmd!()
        .args(&["-m", "-t", "+1000000000000 years", file])
        .fails()
        .stderr_contains("touch: invalid date format '+1000000000000 years'");
}

#[test]
fn test_touch_invalid_timestamp_leading_multibyte_char() {
    for ts in ["€123456789", "€23456789012"] {
        new_ucmd!()
            .args(&["-t", ts, "f"])
            .fails_with_code(1)
            .stderr_only(format!("touch: invalid date format '{ts}'\n"));
    }
}

#[test]
fn test_touch_invalid_timestamp_reports_original_input() {
    for ts in ["2026-04-10", "26-04-10", "00000000"] {
        new_ucmd!()
            .args(&["-t", ts, "f"])
            .fails_with_code(1)
            .stderr_only(format!("touch: invalid date format '{ts}'\n"));
    }
}

#[test]
#[cfg(not(target_os = "freebsd"))]
fn test_touch_symlink_with_no_deref() {
    let (at, mut ucmd) = at_and_ucmd!();
    let target = "foo.txt";
    let symlink = "bar.txt";
    let initial_time = FileTime::from_unix_time(123, 0);
    let updated_atime = FileTime::from_unix_time(456, 0);

    at.touch(target);
    let target_times = get_file_times(&at, target);
    at.relative_symlink_file(target, symlink);
    set_symlink_file_times(at.plus(symlink), initial_time, initial_time).unwrap();

    ucmd.args(&["-a", "--no-dereference", "-d", "@456", symlink])
        .succeeds();

    assert_eq!(
        (updated_atime, initial_time),
        get_symlink_times(&at, symlink)
    );
    assert_eq!(target_times, get_file_times(&at, target));
}

#[test]
#[cfg(not(target_os = "freebsd"))]
fn test_touch_reference_symlink_with_no_deref() {
    let (at, mut ucmd) = at_and_ucmd!();
    let target = "foo.txt";
    let symlink = "bar.txt";
    let arg = "baz.txt";
    let time = FileTime::from_unix_time(123, 0);

    at.touch(target);
    at.relative_symlink_file(target, symlink);
    set_symlink_file_times(at.plus(symlink), time, time).unwrap();
    at.touch(arg);

    ucmd.args(&["--reference", symlink, "--no-dereference", arg])
        .succeeds();
    // Times should be taken from the symlink, not the destination
    assert_eq!((time, time), get_symlink_times(&at, arg));
}

#[test]
fn test_obsolete_posix_format() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.env("_POSIX2_VERSION", "199209")
        .env("POSIXLY_CORRECT", "1")
        .args(&["01010000", "11111111"])
        .succeeds()
        .no_output();
    assert!(at.file_exists("11111111"));
    assert!(!at.file_exists("01010000"));
}

#[test]
fn test_obsolete_posix_format_with_year() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.env("_POSIX2_VERSION", "199209")
        .env("POSIXLY_CORRECT", "1")
        .args(&["0101000090", "11111111"])
        .succeeds()
        .no_output();
    assert!(at.file_exists("11111111"));
    assert!(!at.file_exists("0101000090"));
}

#[test]
fn test_touch_f_option() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_f_option.txt";

    ucmd.args(&["-f", file]).succeeds().no_output();

    assert!(at.file_exists(file));
    at.remove(file);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_touch_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);

    scene.ucmd().arg(non_utf8_name).succeeds().no_output();
    assert!(std::fs::metadata(at.plus(non_utf8_name)).is_ok());
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_touch_device_files() {
    let (_, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["/dev/null", "/dev/zero", "/dev/full", "/dev/random"])
        .succeeds()
        .no_output();
}

// Touching a symlink to an existing file must not truncate the target, like
// GNU touch. The target exists, so this exercises the update_times path, not
// the create path changed for #10019 — it guards the general "touch never
// truncates" contract. The create-path fix itself is covered by the
// create_without_truncate unit tests in src/touch.rs and the syscall-flag
// check in util/check-safe-traversal.sh.
#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
#[cfg(unix)]
fn test_touch_does_not_truncate_symlink_target() {
    use std::os::unix::fs::symlink;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("victim", "do not truncate me");
    symlink(at.plus("victim"), at.plus("link")).unwrap();

    ucmd.arg("link").succeeds();

    assert_eq!(at.read("victim"), "do not truncate me");
}

// Touching a dangling symlink creates its target as an empty file, like GNU.
#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
#[cfg(unix)]
fn test_touch_through_dangling_symlink_creates_target() {
    use std::os::unix::fs::symlink;

    let (at, mut ucmd) = at_and_ucmd!();
    symlink(at.plus("missing"), at.plus("link")).unwrap();

    ucmd.arg("link").succeeds();

    assert!(at.file_exists("missing"));
    assert_eq!(at.read("missing"), "");
}

// touch must be able to update the times of an owned file that is neither
// readable nor writable (mode 0). Setting explicit times via utimensat-by-path
// only requires ownership, so this succeeds even though the file cannot be
// opened. Regression test: touch should fail gracefully on unwritable directory.
#[test]
#[cfg(unix)]
fn test_touch_set_time_on_unreadable_unwritable_file() {
    use std::os::unix::fs::PermissionsExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let file = "no_rights";
    at.touch(file);
    std::fs::set_permissions(at.plus(file), std::fs::Permissions::from_mode(0o000)).unwrap();

    ucmd.args(&["-d", "2000-01-03 00:00", "-c", file])
        .succeeds()
        .no_output();

    // Restore permissions so the test harness can read back the metadata.
    std::fs::set_permissions(at.plus(file), std::fs::Permissions::from_mode(0o644)).unwrap();
    let expected = str_to_filetime("%Y-%m-%d %H:%M", "2000-01-03 00:00");
    let (atime, mtime) = get_file_times(&at, file);
    assert_eq!(atime, expected);
    assert_eq!(mtime, expected);
}

/// Runs `touch ARGS target.txt` under strace with `filter`, if strace runs.
#[cfg(target_os = "linux")]
fn strace_touch(ts: &TestScenario, filter: &str, args: &[&str]) -> Option<String> {
    if !std::process::Command::new("strace")
        .args(["-o", "/dev/null", "true"])
        .output()
        .is_ok_and(|probe| probe.status.success())
    {
        eprintln!("skipping: strace is unavailable");
        return None;
    }
    ts.cmd("strace")
        .args(&["-qq", "-y", "-o", "trace", "-e", filter])
        .arg(&ts.bin_path)
        .arg("touch")
        .args(args)
        .arg("target.txt")
        .succeeds()
        .no_output();
    Some(ts.fixtures.read("trace"))
}

/// `touch` creates the file or sets its times without a stat of it first.
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[rstest]
#[case::new_file(false, &[])]
#[case::existing_file(true, &[])]
#[case::existing_with_date(true, &["-d", "2000-01-02 03:04"])]
#[case::atime_only(true, &["-a"])]
#[case::mtime_only(true, &["-m"])]
#[case::no_create_missing(false, &["-c"])]
#[case::no_create_existing(true, &["-c"])]
fn test_no_stat_of_file(#[case] existing: bool, #[case] args: &[&str]) {
    let ts = TestScenario::new(util_name!());
    if existing {
        ts.fixtures.touch("target.txt");
    }
    let Some(trace) = strace_touch(&ts, "trace=%%stat", args) else {
        return;
    };
    assert!(!trace.contains("target.txt"), "{trace}");
    assert_eq!(
        ts.fixtures.file_exists("target.txt"),
        existing || !args.contains(&"-c")
    );
}

/// `touch -a` and `touch -m` leave the other time alone.
#[rstest]
#[case::atime_only("-a")]
#[case::mtime_only("-m")]
fn test_one_time_only_keeps_the_other(#[case] arg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("target.txt");
    let old = str_to_filetime("%Y-%m-%d %H:%M", "2001-01-01 00:00");
    filetime::set_file_times(at.plus("target.txt"), old, old).unwrap();
    ucmd.args(&[arg, "-d", "2000-01-02 03:04", "target.txt"])
        .succeeds()
        .no_output();
    let new = str_to_filetime("%Y-%m-%d %H:%M", "2000-01-02 03:04");
    let expected = if arg == "-a" { (new, old) } else { (old, new) };
    assert_eq!(get_file_times(&at, "target.txt"), expected);
}

/// A file created by `touch -d` gets the given times.
#[test]
fn test_create_with_date() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-d", "2000-01-02 03:04", "new.txt"])
        .succeeds()
        .no_output();
    let expected = str_to_filetime("%Y-%m-%d %H:%M", "2000-01-02 03:04");
    assert_eq!(get_file_times(&at, "new.txt"), (expected, expected));
}
