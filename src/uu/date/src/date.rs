// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore strtime ; (format) DATEFILE MMDDhhmm ; (vars) datetime datetimes getres AWST ACST AEST foobarbaz unparseable
// spell-checker:ignore ohos OHOS tzdata tzdb tzif zoneinfo euctw nonrelative wednes Ihours

mod date_names;
mod format_modifiers;
mod locale;

use clap::{Arg, ArgAction, Command};
use jiff::fmt::strtime::{self, BrokenDownTime, Config, PosixCustom};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone, TimeZoneDatabase};
use jiff::{Timestamp, ZonedDateTime};
use parse_datetime::{ExtendedDateTime, ParsedDateTime};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write, stderr};
use std::path::PathBuf;
use std::sync::OnceLock;
use uucore::display::Quotable;
use uucore::error::FromIo;
use uucore::error::{UError, UResult, strip_errno};
#[cfg(feature = "i18n-datetime")]
use uucore::i18n::datetime::{localize_format_string, should_use_icu_locale};
use uucore::i18n::get_ctype_encoding;
use uucore::quoting_style::{QuotingStyle, escape_bytes};
use uucore::translate;
use uucore::translate_text;
use uucore::{format_usage, show, show_if_err};
#[cfg(windows)]
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::SetSystemTime};

use uucore::parser::shortcut_value_parser::ShortcutValueParser;

/// OHOS helper: pass through the system time zone ID returned by
/// `TimeService` (`OH_TimeService_GetTimeZone`, e.g. "Asia/Shanghai") and
/// resolve it against the embedded IANA tzdata (jiff-tzdb) so that
/// historical DST rules and transitions are preserved. jiff's
/// `try_system()` is useless on OHOS because both `/etc/localtime` and
/// the zoneinfo dirs are absent.
#[cfg(target_env = "ohos")]
fn ohos_system_zone() -> jiff::tz::TimeZone {
    use core::ffi::{CStr, c_char};

    #[link(name = "time_service_ndk")]
    unsafe extern "C" {
        fn OH_TimeService_GetTimeZone(tz: *mut c_char, len: u32) -> i32;
    }
    let mut buf = [0u8; 64];
    let rc = unsafe { OH_TimeService_GetTimeZone(buf.as_mut_ptr() as *mut c_char, 64) };
    if rc != 0 {
        return jiff::tz::TimeZone::UTC;
    }
    let id = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }
        .to_string_lossy()
        .into_owned();
    if let Some((name, tzif)) = jiff_tzdb::get(&id) {
        if let Ok(tz) = jiff::tz::TimeZone::tzif(name, tzif) {
            return tz;
        }
    }
    jiff::tz::TimeZone::UTC
}

// Options
const DATE: &str = "date";
const HOURS: &str = "hours";
const MINUTES: &str = "minutes";
const SECONDS: &str = "seconds";
const NS: &str = "ns";

const OPT_DATE: &str = "date";
const OPT_FORMAT: &str = "format";
const OPT_FILE: &str = "file";
const OPT_DEBUG: &str = "debug";
const OPT_ISO_8601: &str = "iso-8601";
const OPT_RESOLUTION: &str = "resolution";
const OPT_RFC_EMAIL: &str = "rfc-email";
const OPT_RFC_822: &str = "rfc-822";
const OPT_RFC_2822: &str = "rfc-2822";
const OPT_RFC_3339: &str = "rfc-3339";
const OPT_SET: &str = "set";
const OPT_REFERENCE: &str = "reference";
const OPT_UNIVERSAL: &str = "universal";
const OPT_UNIVERSAL_2: &str = "utc";

// The last of these output format options wins.
const OUTPUT_FORMAT_OPTIONS: [&str; 3] = [OPT_ISO_8601, OPT_RFC_EMAIL, OPT_RFC_3339];

// GNU treats `-I` followed by a space as a flag and the next word as a format operand. Clap would
// consume that word as the optional value, so translate attached `-I<fmt>` forms, including short
// option groups such as `-uIhours`, to `--iso-8601=<fmt>` and let Clap handle bare `-I`. A preceding
// value-taking short option owns the rest of the group, so stop before its attached value.
fn normalize_iso_8601_args(args: impl uucore::Args) -> impl Iterator<Item = OsString> {
    args.scan(false, |options_ended, arg| {
        if *options_ended {
            return Some(vec![arg]);
        }

        let Some(arg_str) = arg.to_str() else {
            return Some(vec![arg]);
        };

        if arg_str == "--" {
            *options_ended = true;
            return Some(vec![arg]);
        }

        let Some(iso_index) = arg_str
            .strip_prefix('-')
            .filter(|arg| !arg.starts_with('-'))
            .and_then(|arg| {
                let bytes = arg.as_bytes();
                let mut index = 0;
                while let Some(&byte) = bytes.get(index) {
                    match byte {
                        b'I' => return Some(index),
                        b'd' | b'f' | b'r' | b's' => return None,
                        _ => index += 1,
                    }
                }
                None
            })
        else {
            return Some(vec![arg]);
        };

        let prefix = &arg_str[..=iso_index];
        let value = &arg_str[iso_index + 2..];
        let mut normalized = Vec::with_capacity(2);
        if prefix.len() > 1 {
            normalized.push(OsString::from(prefix));
        }
        if value.is_empty() && prefix.len() == 1 {
            normalized.push(arg);
        } else if value.is_empty() {
            normalized.push(OsString::from("-I"));
        } else {
            let value = value.strip_prefix('=').unwrap_or(value);
            normalized.push(OsString::from(format!("--{OPT_ISO_8601}={value}")));
        }

        Some(normalized)
    })
    .flatten()
}

#[derive(Debug, thiserror::Error)]
enum DateError {
    #[error("{}", translate!("date-error-write", "error" => strip_errno(.0)))]
    Write(std::io::Error),
    #[error("{}", translate!("date-error-extra-operand", "operand" => .operand))]
    ExtraOperand { operand: String },
    #[error("{}", translate_text!("date-error-invalid-date", "date" => .date))]
    InvalidDate { date: String },
    #[error("{}", translate_text!("date-error-format-missing-plus", "arg" => .arg))]
    FormatMissingPlus { arg: String },
    #[error("{}", translate!("date-error-multiple-output-formats"))]
    MultipleOutputFormats,
    #[error("{}", translate!("date-error-expected-file-got-directory", "path" => .path))]
    ExpectedFileGotDirectory { path: String },
    #[error("{}", translate!("date-error-cannot-set-date", "path" => .path, "error" => .error))]
    CannotSetDate { path: String, error: String },
    #[error("{}", translate!("date-error-invalid-format", "format" => .format, "error" => .error))]
    InvalidFormat { format: String, error: String },
    #[cfg(target_os = "redox")]
    #[error("{}", translate!("date-error-setting-date-not-supported-redox"))]
    SettingDateNotSupportedRedox,
    #[cfg(target_os = "wasi")]
    #[error("{}", translate!("date-error-setting-date-not-supported-wasi"))]
    SettingDateNotSupportedWasi,
}

impl UError for DateError {}

/// Settings for this program, parsed from the command line
struct Settings {
    utc: bool,
    format: Format,
    date_source: DateSource,
    debug: bool,
}

/// Options for parsing dates
#[derive(Clone, Copy)]
struct DebugOptions {
    /// Enable debug output
    debug: bool,
    /// Warn when midnight is used without explicit time specification
    warn_midnight: bool,
}

impl DebugOptions {
    fn new(debug: bool, warn_midnight: bool) -> Self {
        Self {
            debug,
            warn_midnight,
        }
    }
}

/// Various ways of displaying the date
enum Format {
    Iso8601(Iso8601Format),
    Rfc5322,
    Rfc3339(Rfc3339Format),
    Resolution,
    Custom(Vec<u8>),
    Default,
}

/// Various places that dates can come from
enum DateSource {
    Now,
    File(PathBuf),
    FileMtime(PathBuf),
    Stdin,
    Human(String),
    Resolution,
}

enum Iso8601Format {
    Date,
    Hours,
    Minutes,
    Seconds,
    Ns,
}

impl From<&str> for Iso8601Format {
    fn from(s: &str) -> Self {
        match s {
            HOURS => Self::Hours,
            MINUTES => Self::Minutes,
            SECONDS => Self::Seconds,
            NS => Self::Ns,
            DATE => Self::Date,
            // Note: This is caught by clap via `possible_values`
            _ => unreachable!(),
        }
    }
}

enum Rfc3339Format {
    Date,
    Seconds,
    Ns,
}

impl From<&str> for Rfc3339Format {
    fn from(s: &str) -> Self {
        match s {
            DATE => Self::Date,
            SECONDS => Self::Seconds,
            NS => Self::Ns,
            // Should be caught by clap
            _ => panic!("Invalid format: {s}"),
        }
    }
}

/// Indicates whether parsing a military timezone causes the date to remain the same, roll back to the previous day, or
/// advance to the next day.
/// This can occur when applying a military timezone with an optional hour offset crosses midnight
/// in either direction.
#[derive(PartialEq, Debug)]
enum DayDelta {
    /// The date does not change
    Same,
    /// The date rolls back to the previous day.
    Previous,
    /// The date advances to the next day.
    Next,
}

/// Escape user input for an error message the way GNU date quotes it: C
/// escapes for control characters and quotes, octal for bytes the locale
/// cannot display. The surrounding quotes come from the message itself.
fn escape_for_error(bytes: &[u8]) -> String {
    let style = QuotingStyle::C_SINGLE;
    let quoted = escape_bytes(bytes, style, get_ctype_encoding());
    String::from_utf8_lossy(&quoted[1..quoted.len() - 1]).into_owned()
}

/// Renders a command-line operand for an error message the way GNU does:
/// valid UTF-8 is kept as-is in UTF-8 locales; non-UTF-8 locale bytes and
/// invalid UTF-8 are octal-escaped.
fn operand_for_error(operand: &OsStr) -> String {
    escape_for_error(operand.as_encoded_bytes())
}

/// Strip parenthesized comments from a date string.
///
/// GNU date removes balanced parentheses and their content, treating them as comments.
/// If parentheses are unbalanced, everything from the unmatched '(' onwards is ignored.
///
/// Examples:
/// - "2026(comment)-01-05" -> "2026-01-05"
/// - "1(ignore comment to eol" -> "1"
/// - "(" -> ""
/// - "((foo)2026-01-05)" -> ""
fn strip_parenthesized_comments(input: &str) -> Cow<'_, str> {
    if !input.contains('(') {
        return Cow::Borrowed(input);
    }

    let mut result = String::with_capacity(input.len());
    let mut depth = 0;

    for c in input.chars() {
        match c {
            '(' => {
                depth += 1;
            }
            ')' if depth > 0 => {
                depth -= 1;
            }
            _ if depth == 0 => {
                result.push(c);
            }
            _ => {}
        }
    }

    Cow::Owned(result)
}

/// Parse military timezone with optional hour offset.
/// Pattern: single letter (a-z except j) optionally followed by 1-2 digits.
/// Returns `Some(total_hours_in_utc)` or None if pattern doesn't match.
///
/// Military timezone mappings:
/// - A-I: UTC+1 to UTC+9 (J is skipped for local time)
/// - K-M: UTC+10 to UTC+12
/// - N-Y: UTC-1 to UTC-12
/// - Z: UTC+0
///
/// The hour offset from digits is added to the base military timezone offset.
/// Examples: "m" -> 12 (noon UTC), "m9" -> 21 (9pm UTC), "a5" -> 4 (4am UTC next day)
fn parse_military_timezone_with_offset(s: &str) -> Option<(i32, DayDelta)> {
    let mut chars = s.chars();
    let letter = chars.next()?.to_ascii_lowercase();

    // Check if first character is a letter (a-z, except j which is handled separately)
    if !letter.is_ascii_lowercase() || letter == 'j' {
        return None;
    }
    if s.len() > 3 {
        return None;
    }

    // Parse optional digits (1-2 digits for hour offset)
    let additional_hours: i32 = if let Some(rest) = chars.as_str().chars().next() {
        if !rest.is_ascii_digit() {
            return None;
        }
        chars.as_str().parse().ok()?
    } else {
        0
    };
    if additional_hours > 23 {
        return None;
    }

    // Map military timezone letter to UTC offset
    let tz_offset = match letter {
        'a'..='i' => (letter as i32 - 'a' as i32) + 1, // A=+1, B=+2, ..., I=+9
        'k'..='m' => (letter as i32 - 'k' as i32) + 10, // K=+10, L=+11, M=+12
        'n'..='y' => -((letter as i32 - 'n' as i32) + 1), // N=-1, O=-2, ..., Y=-12
        'z' => 0,                                      // Z=+0
        _ => return None,
    };

    let day_delta = match additional_hours - tz_offset {
        h if h < 0 => DayDelta::Previous,
        h if h >= 24 => DayDelta::Next,
        _ => DayDelta::Same,
    };

    // Calculate total hours: midnight (0) + tz_offset + additional_hours
    // Midnight in timezone X converted to UTC
    let hours_from_midnight = (0 - tz_offset + additional_hours).rem_euclid(24);

    Some((hours_from_midnight, day_delta))
}

#[uucore::main]
#[allow(clippy::cognitive_complexity)]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches =
        uucore::clap_localization::handle_clap_result(uu_app(), normalize_iso_8601_args(args))?;

    let date_source = if let Some(date_os) = matches
        .get_many::<OsString>(OPT_DATE)
        .and_then(|mut dates| dates.next_back())
    {
        // Convert OsString to String, handling invalid UTF-8 with GNU-compatible error
        let date = date_os.to_str().ok_or_else(|| DateError::InvalidDate {
            date: operand_for_error(date_os),
        })?;
        DateSource::Human(date.into())
    } else if let Some(file) = matches.get_one::<OsString>(OPT_FILE) {
        match file.as_encoded_bytes() {
            b"-" => DateSource::Stdin,
            _ => DateSource::File(file.into()),
        }
    } else if let Some(file) = matches.get_one::<OsString>(OPT_REFERENCE) {
        DateSource::FileMtime(file.into())
    } else if matches.get_flag(OPT_RESOLUTION) {
        DateSource::Resolution
    } else {
        DateSource::Now
    };

    // Check for extra operands (multiple positional arguments)
    if let Some(formats) = matches.get_many::<OsString>(OPT_FORMAT) {
        let format_args: Vec<&OsString> = formats.collect();
        if format_args.len() > 1 {
            return Err(Box::new(DateError::ExtraOperand {
                operand: operand_for_error(format_args[1]),
            }));
        }
    }

    let format = if let Some(fmt) = matches.get_one::<OsString>(OPT_FORMAT) {
        let bytes = uucore::os_str_as_bytes_lossy(fmt);
        let Some(rest) = bytes.strip_prefix(b"+") else {
            let arg = operand_for_error(fmt);
            // if an optional Format String was found but the user has not provided an input date
            // GNU prints an invalid date Error
            if matches!(date_source, DateSource::Now) {
                return Err(Box::new(DateError::InvalidDate { date: arg }));
            }
            // If the user did provide an input date with the --date flag and the Format String is
            // not starting with '+' GNU prints the missing '+' error message

            return Err(Box::new(DateError::FormatMissingPlus { arg }));
        };
        Format::Custom(rest.to_vec())
    } else if let Some(fmt) = matches
        .get_many::<String>(OPT_ISO_8601)
        .and_then(|mut iter| iter.next_back())
        .map(|fmt| fmt.as_str().into())
    {
        Format::Iso8601(fmt)
    } else if matches.get_flag(OPT_RFC_EMAIL) {
        Format::Rfc5322
    } else if let Some(fmt) = matches
        .get_one::<String>(OPT_RFC_3339)
        .map(|s| s.as_str().into())
    {
        Format::Rfc3339(fmt)
    } else if matches.get_flag(OPT_RESOLUTION) {
        Format::Resolution
    } else {
        Format::Default
    };

    let has_custom_format = matches.get_one::<OsString>(OPT_FORMAT).is_some();
    let has_option_format = matches.get_many::<String>(OPT_ISO_8601).is_some()
        || matches.get_flag(OPT_RFC_EMAIL)
        || matches.get_one::<String>(OPT_RFC_3339).is_some();
    if has_custom_format && has_option_format {
        return Err(Box::new(DateError::MultipleOutputFormats));
    }

    let utc = matches.get_flag(OPT_UNIVERSAL);
    let debug_mode = matches.get_flag(OPT_DEBUG);

    // Get the current time, either in the local time zone or UTC.
    let now = if utc {
        Timestamp::now().to_zoned_datetime(TimeZone::UTC)
    } else {
        #[cfg(target_env = "ohos")]
        {
            Timestamp::now().to_zoned_datetime(ohos_system_zone())
        }
        #[cfg(not(target_env = "ohos"))]
        {
            ZonedDateTime::now()
        }
    };

    let settings = Settings {
        utc,
        format,
        date_source,
        debug: debug_mode,
    };

    if let Some(input) = matches.get_one::<String>(OPT_SET) {
        return set_and_echo(input, &now, &settings);
    }

    let output_time_zone = now.time_zone().clone();

    // Iterate over all dates - whether it's a single date or a file.
    let dates: Box<dyn Iterator<Item = _>> = match settings.date_source {
        DateSource::Human(ref input) => {
            // GNU compatibility (Comments in parentheses)
            let input = strip_parenthesized_comments(input);
            let input = input.as_ref();
            let trimmed = input.trim();
            let parse = |input: &str, warn_midnight| {
                parse_date(
                    input,
                    &now,
                    DebugOptions::new(settings.debug, warn_midnight),
                )
            };

            // GNU compatibility (Empty string):
            // An empty string (or whitespace-only) should be treated as midnight today.
            let is_empty_or_whitespace = trimmed.is_empty();

            // GNU compatibility (Military timezone 'J'):
            // 'J' is reserved for local time in military timezones.
            // GNU date accepts it and treats it as midnight today (00:00:00).
            let is_military_j = trimmed.eq_ignore_ascii_case("j");

            // GNU compatibility (Military timezone with optional hour offset):
            // Single letter (a-z except j) optionally followed by 1-2 digits.
            // Letter represents midnight in that military timezone (UTC offset).
            // Digits represent additional hours to add.
            // Examples: "m" -> noon UTC (12:00); "m9" -> 21:00 UTC; "a5" -> 04:00 UTC
            let military_tz_with_offset = parse_military_timezone_with_offset(trimmed);

            // GNU compatibility (Pure numbers in date strings):
            // - Manual: https://www.gnu.org/software/coreutils/manual/html_node/Pure-numbers-in-date-strings.html
            // - Semantics: a pure decimal number denotes today's time-of-day (HH or HHMM).
            //   Examples: "0"/"00" => 00:00 today; "7"/"07" => 07:00 today; "0700" => 07:00 today.
            // For all other forms, fall back to the general parser.
            //
            // GNU compatibility (Military timezone 'J' after a time):
            // 'J' is local time, so "<digits>j"/"<digits>J" is the same time-of-day form
            // as the bare "<digits>" input ("9j" == "9"). Strip it before the digit check.
            let time_digits = trimmed.strip_suffix(['j', 'J']).unwrap_or(trimmed);
            let is_pure_digits = !time_digits.is_empty()
                && time_digits.len() <= 4
                && time_digits.chars().all(|c| c.is_ascii_digit());

            let date =
                if is_empty_or_whitespace || trimmed == "-" || trimmed == "+" || is_military_j {
                    // Treat empty string, single hyphen, or 'J' as midnight today in local time
                    let date_part =
                        strtime::format("%F", &now).unwrap_or_else(|_| String::from("1970-01-01"));
                    let offset = if settings.utc {
                        String::from("+00:00")
                    } else {
                        strtime::format("%:z", &now).unwrap_or_default()
                    };
                    let composed = if offset.is_empty() {
                        format!("{date_part} 00:00")
                    } else {
                        format!("{date_part} 00:00 {offset}")
                    };
                    if settings.debug {
                        let _ = writeln!(
                            stderr(),
                            "date: warning: using midnight as starting time: 00:00:00"
                        );
                    }
                    parse(&composed, false)
                } else if let Some((total_hours, day_delta)) = military_tz_with_offset {
                    // Military timezone with optional hour offset
                    // Convert to UTC time: midnight + military_tz_offset + additional_hours

                    // When calculating a military timezone with an optional hour offset, midnight may
                    // be crossed in either direction. `day_delta` indicates whether the date remains
                    // the same, moves to the previous day, or advances to the next day.
                    // Changing day can result in error, this closure will help handle these errors
                    // gracefully.
                    let format_date_with_epoch_fallback =
                        |date: Result<ZonedDateTime, _>| -> String {
                            date.and_then(|d| strtime::format("%F", &d))
                                .unwrap_or_else(|_| String::from("1970-01-01"))
                        };
                    let date_part = match day_delta {
                        DayDelta::Same => format_date_with_epoch_fallback(Ok(now.clone())),
                        DayDelta::Next => format_date_with_epoch_fallback(now.tomorrow()),
                        DayDelta::Previous => format_date_with_epoch_fallback(now.yesterday()),
                    };
                    let composed = format!("{date_part} {total_hours:02}:00:00 +00:00");
                    parse(&composed, false)
                } else if is_pure_digits {
                    // Derive HH and MM from the digits
                    let (hh_opt, mm_opt) = if time_digits.len() <= 2 {
                        (time_digits.parse::<u32>().ok(), Some(0u32))
                    } else {
                        let (h, m) = time_digits.split_at(time_digits.len() - 2);
                        (h.parse::<u32>().ok(), m.parse::<u32>().ok())
                    };

                    if let (Some(hh), Some(mm)) = (hh_opt, mm_opt) {
                        // Compose a concrete datetime string for today with zone offset.
                        // Use the already-determined 'now' and settings.utc to select offset.
                        let date_part = strtime::format("%F", &now)
                            .unwrap_or_else(|_| String::from("1970-01-01"));
                        // If -u, force +00:00; otherwise use the local offset of 'now'.
                        let offset = if settings.utc {
                            String::from("+00:00")
                        } else {
                            strtime::format("%:z", &now).unwrap_or_default()
                        };
                        let composed = if offset.is_empty() {
                            format!("{date_part} {hh:02}:{mm:02}")
                        } else {
                            format!("{date_part} {hh:02}:{mm:02} {offset}")
                        };
                        parse(&composed, false)
                    } else {
                        // Fallback on parse failure of digits
                        parse(input, true)
                    }
                } else {
                    parse(input, true)
                };

            let iter = std::iter::once(date);
            Box::new(iter)
        }
        DateSource::Stdin => parse_dates_from_reader(
            std::io::stdin(),
            &now,
            DebugOptions::new(settings.debug, true),
        ),
        DateSource::File(ref path) => {
            if path.is_dir() {
                return Err(Box::new(DateError::ExpectedFileGotDirectory {
                    path: path.quote().to_string(),
                }));
            }
            let file =
                File::open(path).map_err_context(|| path.as_os_str().maybe_quote().to_string())?;
            parse_dates_from_reader(file, &now, DebugOptions::new(settings.debug, true))
        }
        DateSource::FileMtime(ref path) => {
            let metadata = std::fs::metadata(path)
                .map_err_context(|| path.as_os_str().maybe_quote().to_string())?;
            let mtime = metadata.modified()?;
            let ts = Timestamp::try_from(mtime).map_err(|e| DateError::CannotSetDate {
                path: path.quote().to_string(),
                error: e.to_string(),
            })?;
            #[cfg(target_env = "ohos")]
            let date = ts.to_zoned_datetime(ohos_system_zone());
            #[cfg(not(target_env = "ohos"))]
            let date = ts.to_zoned_datetime(TimeZone::try_system().unwrap_or(TimeZone::UTC));
            let iter = std::iter::once(Ok(ParsedDateTime::InRange(date)));
            Box::new(iter)
        }
        DateSource::Resolution => {
            let resolution = get_clock_resolution();
            #[cfg(target_env = "ohos")]
            let date = resolution.to_zoned_datetime(ohos_system_zone());
            #[cfg(not(target_env = "ohos"))]
            let date = resolution.to_zoned_datetime(TimeZone::system());
            let iter = std::iter::once(Ok(ParsedDateTime::InRange(date)));
            Box::new(iter)
        }
        DateSource::Now => {
            let iter = std::iter::once(Ok(ParsedDateTime::InRange(now)));
            Box::new(iter)
        }
    };

    let output = OutputContext::new(&settings);
    let mut stdout = BufWriter::new(uucore::io::stdout_line());

    // Format all the dates
    for date in dates {
        match date {
            Ok(ParsedDateTime::InRange(date)) => {
                write_formatted_date(&mut stdout, date, &output, &settings)?;
            }
            Ok(ParsedDateTime::Extended(date)) => {
                let formatted = format_extended_default(
                    &date,
                    &output.chunks,
                    &output.config,
                    &output_time_zone,
                    matches!(&settings.format, Format::Custom(_)),
                );
                write_formatted_bytes(&mut stdout, formatted, &output)?;
            }
            Err((input, _err)) => {
                let _ = stdout.flush();

                show!(DateError::InvalidDate {
                    date: input.clone()
                });
            }
        }
    }

    stdout.flush().map_err(DateError::Write)?;
    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("date")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("date-about"))
        .override_usage(format_usage(&translate!("date-usage")))
        .infer_long_args(true)
        .arg(
            Arg::new(OPT_DATE)
                .short('d')
                .long(OPT_DATE)
                .value_name("STRING")
                .allow_hyphen_values(true)
                .action(ArgAction::Append)
                .value_parser(clap::value_parser!(OsString))
                .help(translate!("date-help-date")),
        )
        .arg(
            Arg::new(OPT_FILE)
                .short('f')
                .long(OPT_FILE)
                .value_name("DATEFILE")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .conflicts_with(OPT_DATE)
                .overrides_with(OPT_FILE)
                .help(translate!("date-help-file")),
        )
        .arg(
            Arg::new(OPT_ISO_8601)
                .short('I')
                .long(OPT_ISO_8601)
                .value_name("FMT")
                .value_parser(ShortcutValueParser::new([
                    DATE, HOURS, MINUTES, SECONDS, NS,
                ]))
                .num_args(0..=1)
                .require_equals(true)
                .default_missing_value(OPT_DATE)
                .overrides_with_all(OUTPUT_FORMAT_OPTIONS)
                .help(translate!("date-help-iso-8601")),
        )
        .arg(
            Arg::new(OPT_RESOLUTION)
                .long(OPT_RESOLUTION)
                .conflicts_with_all([OPT_DATE, OPT_FILE])
                .overrides_with(OPT_RESOLUTION)
                .help(translate!("date-help-resolution"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_RFC_EMAIL)
                .short('R')
                .long(OPT_RFC_EMAIL)
                .alias(OPT_RFC_2822)
                .alias(OPT_RFC_822)
                .overrides_with_all(OUTPUT_FORMAT_OPTIONS)
                .help(translate!("date-help-rfc-email"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_RFC_3339)
                .long(OPT_RFC_3339)
                .value_name("FMT")
                .value_parser(ShortcutValueParser::new([DATE, SECONDS, NS]))
                .overrides_with_all(OUTPUT_FORMAT_OPTIONS)
                .help(translate!("date-help-rfc-3339")),
        )
        .arg(
            Arg::new(OPT_DEBUG)
                .long(OPT_DEBUG)
                .help(translate!("date-help-debug"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_REFERENCE)
                .short('r')
                .long(OPT_REFERENCE)
                .value_name("FILE")
                .value_hint(clap::ValueHint::AnyPath)
                .value_parser(clap::value_parser!(OsString))
                .conflicts_with_all([OPT_DATE, OPT_FILE, OPT_RESOLUTION])
                .overrides_with(OPT_REFERENCE)
                .help(translate!("date-help-reference")),
        )
        .arg(
            Arg::new(OPT_SET)
                .short('s')
                .long(OPT_SET)
                .value_name("STRING")
                .allow_hyphen_values(true)
                .conflicts_with_all([OPT_DATE, OPT_FILE, OPT_REFERENCE, OPT_RESOLUTION])
                .help({
                    #[cfg(not(target_os = "redox"))]
                    {
                        translate!("date-help-set")
                    }
                    #[cfg(target_os = "redox")]
                    {
                        translate!("date-help-set-redox")
                    }
                }),
        )
        .arg(
            Arg::new(OPT_UNIVERSAL)
                .short('u')
                .long(OPT_UNIVERSAL)
                .visible_alias(OPT_UNIVERSAL_2)
                .alias("uct")
                .overrides_with(OPT_UNIVERSAL)
                .help(translate!("date-help-universal"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_FORMAT)
                .num_args(0..)
                .value_parser(clap::value_parser!(OsString)),
        )
}

/// Replace bare `%s` conversion specifiers in `fmt` with the Unix epoch second
/// using floor semantics.
///
/// GNU `date` rounds `%s` toward negative infinity for negative fractional
/// timestamps, whereas jiff's `%s` truncates toward zero. `%%` escapes are
/// preserved and every other specifier is left untouched for jiff to render.
fn substitute_epoch_seconds<'a>(fmt: &'a str, date: &ZonedDateTime) -> Cow<'a, str> {
    if !fmt.contains('%') || !fmt.contains('s') {
        return Cow::Borrowed(fmt);
    }

    let seconds = timestamp_seconds_floor(date.timestamp());
    Cow::Owned(substitute_epoch_seconds_value(fmt, seconds))
}

fn timestamp_seconds_floor(timestamp: Timestamp) -> i64 {
    timestamp.as_second() - i64::from(timestamp.subsec_nanosecond() < 0)
}

struct FormatSpec<'a> {
    flags: &'a str,
    width: Option<usize>,
    index: usize,
}

fn scan_format_spec(format_string: &str, start: usize) -> FormatSpec<'_> {
    let bytes = format_string.as_bytes();
    let mut index = start + 1;
    let flags_start = index;
    while bytes
        .get(index)
        .is_some_and(|byte| b"_0^#+-".contains(byte))
    {
        index += 1;
    }
    let width_start = index;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        index += 1;
    }

    let width_text = &format_string[width_start..index];
    let width = if width_text.is_empty() {
        None
    } else {
        Some(width_text.parse::<usize>().unwrap_or(usize::MAX))
    };

    FormatSpec {
        flags: &format_string[flags_start..width_start],
        width,
        index,
    }
}

/// Rewrite selected format specifiers while preserving escaped percent signs.
/// Returning `None` leaves an unrecognized specifier for the normal formatter.
fn rewrite_format_specifiers(
    format_string: &str,
    mut rewrite: impl FnMut(usize, u8, &FormatSpec<'_>) -> Option<String>,
) -> String {
    let mut output = String::with_capacity(format_string.len());
    let bytes = format_string.as_bytes();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] != b'%' {
            let ch = format_string[index..].chars().next().unwrap_or_default();
            output.push(ch);
            index += ch.len_utf8();
            continue;
        }

        let start = index;
        index += 1;
        if bytes.get(index) == Some(&b'%') {
            output.push_str("%%");
            index += 1;
            continue;
        }

        let spec = scan_format_spec(format_string, start);
        let Some(&specifier) = bytes.get(spec.index) else {
            output.push('%');
            break;
        };

        if let Some(replacement) = rewrite(start, specifier, &spec) {
            output.push_str(&replacement);
            index = spec.index + 1;
        } else {
            output.push('%');
            index = start + 1;
        }
    }

    output
}

/// Expand `%s` conversions that carry GNU flags or a width before the regular
/// formatter sees them. Other conversions are left intact for jiff.
fn substitute_epoch_seconds_value(fmt: &str, seconds: i64) -> String {
    if !fmt.contains('%') || !fmt.contains('s') {
        return fmt.to_string();
    }

    rewrite_format_specifiers(fmt, |start, specifier, spec| {
        if specifier != b's' {
            return None;
        }
        if spec.width.is_some_and(|width| width > u16::MAX as usize) {
            // Leave oversized fields for the normal modifier path, which
            // reports the bounded-allocation error instead of allocating.
            Some(fmt[start..=spec.index].to_string())
        } else {
            Some(format_epoch_seconds(seconds, spec.flags, spec.width))
        }
    })
}

/// Format epoch seconds while keeping the sign ahead of zero padding and
/// applying GNU's special no-padding and space-padding modes.
fn format_epoch_seconds(seconds: i64, flags: &str, width: Option<usize>) -> String {
    let Some(width) = width.filter(|_| !flags.ends_with('-')) else {
        return seconds.to_string();
    };

    if flags.ends_with('_') {
        format!("{seconds:width$}")
    } else {
        format!("{seconds:0width$}")
    }
}

/// A piece of a format string.
///
/// A format string is not necessarily valid UTF-8: a locale using a legacy
/// charset (`zh_TW.euctw`, `cs_CZ`, ...) describes its date format with bytes
/// of that charset, and the command line may contain arbitrary bytes too. Such
/// bytes are never part of a conversion specifier, so they are split off and
/// copied to the output untouched while the rest goes through the formatter.
enum FormatChunk<'a> {
    Specifiers(&'a str),
    RawBytes(&'a [u8]),
}

/// Split a format string into UTF-8 pieces and the raw bytes between them.
fn split_format(format: &[u8]) -> Vec<FormatChunk<'_>> {
    let mut chunks = Vec::new();
    let mut rest = format;

    while !rest.is_empty() {
        let error = match std::str::from_utf8(rest) {
            Ok(valid) => {
                chunks.push(FormatChunk::Specifiers(valid));
                break;
            }
            Err(error) => error,
        };

        // A trailing unpaired '%' would lose its specifier byte, so hand it to
        // the raw run instead; GNU prints it literally.
        let mut valid_len = error.valid_up_to();
        let trailing_percents = rest[..valid_len]
            .iter()
            .rev()
            .take_while(|&&b| b == b'%')
            .count();
        if trailing_percents % 2 == 1 {
            valid_len -= 1;
        }

        let valid = std::str::from_utf8(&rest[..valid_len]).unwrap_or_default();
        if !valid.is_empty() {
            chunks.push(FormatChunk::Specifiers(valid));
        }

        let invalid_end = error
            .error_len()
            .map_or(rest.len(), |len| error.valid_up_to() + len);
        chunks.push(FormatChunk::RawBytes(&rest[valid_len..invalid_end]));
        rest = &rest[invalid_end..];
    }

    chunks
}

/// Format each UTF-8 chunk with `format_chunk` and pass the other bytes through.
fn format_chunks(
    chunks: &[FormatChunk],
    mut format_chunk: impl FnMut(&str) -> Result<String, String>,
) -> Result<Vec<u8>, String> {
    if let [FormatChunk::Specifiers(fmt)] = chunks {
        return format_chunk(fmt).map(String::into_bytes);
    }
    let mut output = Vec::new();
    for chunk in chunks {
        match chunk {
            FormatChunk::Specifiers(fmt) => output.extend_from_slice(format_chunk(fmt)?.as_bytes()),
            FormatChunk::RawBytes(bytes) => output.extend_from_slice(bytes),
        }
    }
    Ok(output)
}

/// The format string, its chunks and the formatter config, shared by the
/// display loop, the `-s` echo and the tests.
struct OutputContext<'a> {
    format_string: &'a [u8],
    chunks: Vec<FormatChunk<'a>>,
    config: Config<PosixCustom>,
}

impl<'a> OutputContext<'a> {
    fn new(settings: &'a Settings) -> Self {
        let format_string = make_format_string(settings);
        Self {
            format_string,
            chunks: split_format(format_string),
            config: Config::new().custom(PosixCustom::new()).lenient(true),
        }
    }
}

/// Write one in-range date, newline-terminated, with the normal display
/// formatting.
fn write_formatted_date<W: Write>(
    writer: &mut W,
    date: ZonedDateTime,
    output: &OutputContext,
    settings: &Settings,
) -> UResult<()> {
    let skip_localization = matches!(settings.format, Format::Rfc5322 | Format::Rfc3339(_));
    let date = if settings.utc {
        date.with_time_zone(TimeZone::UTC)
    } else {
        date
    };
    write_formatted_bytes(
        writer,
        format_chunks(&output.chunks, |fmt| {
            // Resolve `O` first: the base conversion it leaves behind is what
            // the locale layer then expands, so `%Op` is the locale's marker
            // and `%Or` the locale's time format.
            let resolved = resolve_o_modifiers(fmt, &date, &output.config, skip_localization)?;
            let fmt = resolved.as_deref().unwrap_or(fmt);
            let fmt = expand_locale_formats(&date, fmt, &output.config, skip_localization, 0)?;
            format_date_with_locale_aware_months(&date, &fmt, &output.config, skip_localization)
        }),
        output,
    )
}

/// Write formatted bytes, newline-terminated, mapping a formatting failure to
/// `InvalidFormat` after flushing what made it out.
fn write_formatted_bytes<W: Write>(
    writer: &mut W,
    formatted: Result<Vec<u8>, String>,
    output: &OutputContext,
) -> UResult<()> {
    match formatted {
        Ok(bytes) => {
            writer.write_all(&bytes).map_err(DateError::Write)?;
            writer.write_all(b"\n").map_err(DateError::Write)?;
            Ok(())
        }
        Err(e) => {
            let _ = writer.flush();
            Err(Box::new(DateError::InvalidFormat {
                format: String::from_utf8_lossy(output.format_string).into_owned(),
                error: e,
            }))
        }
    }
}

/// Set the clock, then echo the resulting date like GNU does (issue #14677).
/// Report a set failure first, so it isn't lost when the echo write fails.
fn set_and_echo(input: &str, now: &ZonedDateTime, settings: &Settings) -> UResult<()> {
    match parse_date(input, now, DebugOptions::new(settings.debug, true)) {
        Ok(ParsedDateTime::InRange(date)) => {
            show_if_err!(set_system_datetime(convert_for_set(
                date.clone(),
                settings.utc
            )));

            let output = OutputContext::new(settings);
            let mut stdout = BufWriter::new(uucore::io::stdout_line());
            write_formatted_date(&mut stdout, date, &output, settings)?;
            stdout.flush().map_err(DateError::Write)?;
            Ok(())
        }
        Ok(ParsedDateTime::Extended(_)) => Err(Box::new(DateError::InvalidDate {
            date: escape_for_error(input.as_bytes()),
        })),
        Err((input, _)) => Err(Box::new(DateError::InvalidDate { date: input })),
    }
}

fn format_extended_default(
    date: &ExtendedDateTime,
    chunks: &[FormatChunk],
    config: &Config<PosixCustom>,
    output_time_zone: &TimeZone,
    plus_extended_year: bool,
) -> Result<Vec<u8>, String> {
    // Apply the output timezone to an equivalent in-range instant, then let the
    // existing formatter handle every field except the real extended year.
    let utc = ExtendedDateTime::from_unix_seconds(date.unix_seconds(), date.nanosecond, 0)
        .map_err(str::to_string)?;
    let surrogate = jiff::civil::DateTime::new(
        surrogate_year(utc.year),
        utc.month as i8,
        utc.day as i8,
        utc.hour as i8,
        utc.minute as i8,
        utc.second as i8,
        utc.nanosecond as i32,
    )
    .map_err(|e| e.to_string())?
    .to_zoned_datetime(TimeZone::UTC)
    .map_err(|e| e.to_string())?
    .with_time_zone(output_time_zone.clone());
    let output = ExtendedDateTime::from_unix_seconds(
        date.unix_seconds(),
        date.nanosecond,
        surrogate.offset().seconds(),
    )
    .map_err(str::to_string)?;
    let iso_year = extended_iso_week_year(&output);
    // Keep the real timestamp for `%s`; only calendar fields use the surrogate
    // year that makes the timezone formatter accept an extended date.
    let formatted = format_chunks(chunks, |fmt| {
        // Expand %x, %X and %r first, so that a %Y they hold is replaced too.
        let fmt = expand_locale_formats(&surrogate, fmt, config, false, 0)?;
        let fmt = expand_extended_composites(fmt.as_ref(), output.year, plus_extended_year);
        // Resolve `%O` before the year substitution, so `%OC`/`%OG`/`%OY` take
        // the real year; `%Os` still takes the real epoch seconds below.
        let resolved = resolve_o_modifiers(&fmt, &surrogate, config, false)?;
        let fmt = resolved.as_deref().unwrap_or(fmt.as_str()).to_string();
        let fmt = substitute_extended_year(&fmt, output.year, iso_year);
        let fmt = substitute_epoch_seconds_value(&fmt, date.unix_seconds());
        format_date_with_locale_aware_months(&surrogate, &fmt, config, false)
    })?;

    Ok(formatted)
}

/// Expand composites that embed year fields before extended-year substitution.
/// This lets `%F` and `%c` use the same out-of-range year as their components.
fn expand_extended_composites(format_string: &str, year: u32, plus_extended_year: bool) -> String {
    let mut output = String::with_capacity(format_string.len());
    let mut chars = format_string.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '%' {
            output.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => output.push_str("%%"),
            Some('F') => {
                if year > 9999 && plus_extended_year {
                    output.push_str("+%Y-%m-%d");
                } else {
                    output.push_str("%Y-%m-%d");
                }
            }
            Some('c') => output.push_str("%a %b %e %T %Y"),
            Some(specifier) => {
                output.push('%');
                output.push(specifier);
            }
            None => output.push('%'),
        }
    }

    output
}

/// Calculate the ISO week-year separately because the formatter only receives
/// a surrogate in-range date for extended years.
fn extended_iso_week_year(date: &ExtendedDateTime) -> u32 {
    let year = date.year;
    let weekday = i32::from(date.weekday_monday0());
    let day_of_year = i32::from(date.day_of_year());
    let week = (day_of_year - weekday + 10) / 7;

    if week < 1 {
        year.saturating_sub(1)
    } else if week > i32::from(iso_weeks_in_year(year)) {
        year.saturating_add(1)
    } else {
        year
    }
}

fn iso_weeks_in_year(year: u32) -> u8 {
    ExtendedDateTime::new(
        parse_datetime::DateParts {
            year,
            month: 1,
            day: 1,
        },
        parse_datetime::TimeParts {
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
        },
        0,
    )
    .map_or(52, |date| {
        let weekday = date.weekday_monday0();
        if weekday == 3 || (weekday == 2 && is_leap_year(year)) {
            53
        } else {
            52
        }
    })
}

fn surrogate_year(year: u32) -> i16 {
    // The Gregorian calendar and recurring timezone rules repeat every 400 years.
    const BASE: i64 = 9_599;
    (BASE + (i64::from(year) - BASE).rem_euclid(400)) as i16
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

/// Expand year conversions to an out-of-range year.
fn substitute_extended_year(format_string: &str, year: u32, iso_year: u32) -> String {
    rewrite_format_specifiers(format_string, |start, specifier, spec| {
        let (value, default_width) = (match specifier {
            b'Y' => Some((year, 4)),
            b'C' => Some((year / 100, 2)),
            b'G' => Some((iso_year, 4)),
            b'g' => Some((iso_year % 100, 2)),
            _ => None,
        })?;

        if spec.width.is_some_and(|width| width > u16::MAX as usize) {
            return Some(format_string[start..=spec.index].to_string());
        }

        Some(format_extended_year_value(
            value,
            default_width,
            spec.flags,
            spec.width,
        ))
    })
}

/// Expand `%x`, `%X` and `%r` to the locale's formats, which jiff hardcodes to
/// the C ones, and `%p` and `%P` to the locale's AM/PM markers. GNU pads and
/// cases a modified `%x`, `%X` or `%r` (`%10X`, `%^r`) as a whole, so that one
/// is formatted here and kept as literal text. `depth` counts the expansions
/// around `format`: a locale format may use one of them in turn (glibc's
/// `en_US` `%X` is `%r`).
fn expand_locale_formats<'a>(
    date: &ZonedDateTime,
    format: &'a str,
    config: &Config<PosixCustom>,
    skip_localization: bool,
    depth: u8,
) -> Result<Cow<'a, str>, String> {
    let mut output = String::new();
    let mut copied = 0;
    let mut i = 0;
    while let Some(offset) = format[i..].find('%') {
        i += offset;
        // jiff reads `%%`, also with flags or a width (`%10%`), as a literal `%`.
        let rest = format[i + 1..]
            .trim_start_matches(|c: char| "_0^#+-".contains(c) || c.is_ascii_digit());
        if rest.starts_with('%') {
            i = format.len() - rest.len() + 1;
            continue;
        }
        let Some(parsed) = format_modifiers::parse_format_spec(&format[i..]) else {
            i += 1;
            continue;
        };
        if let Some(marker) = locale::get_locale_ampm_marker(parsed.spec, date.hour() >= 12) {
            let marker = if parsed.flags.is_empty() && parsed.width.is_none() {
                marker
            } else {
                Cow::Owned(
                    format_modifiers::apply_modifiers(&marker, &parsed)
                        .map_err(|e| e.to_string())?,
                )
            };
            output.push_str(&format[copied..i]);
            // The marker is put into a format, so a `%` in it has to be doubled.
            output.push_str(&marker.replace('%', "%%"));
            i += parsed.len;
            copied = i;
            continue;
        }
        let locale_format = match locale::get_locale_format(parsed.spec) {
            Some(locale_format) if depth < 2 => locale_format,
            _ => {
                i += parsed.len;
                continue;
            }
        };
        let locale_format =
            expand_locale_formats(date, locale_format, config, skip_localization, depth + 1)?;

        output.push_str(&format[copied..i]);
        if parsed.flags.is_empty() && parsed.width.is_none() {
            output.push_str(&locale_format);
        } else {
            let formatted = format_date_with_locale_aware_months(
                date,
                &locale_format,
                config,
                skip_localization,
            )?;
            let modified = format_modifiers::apply_composite_modifiers(&formatted, &parsed)
                .map_err(|e| e.to_string())?;
            output.push_str(&modified.replace('%', "%%"));
        }
        i += parsed.len;
        copied = i;
    }

    if copied == 0 {
        return Ok(Cow::Borrowed(format));
    }
    output.push_str(&format[copied..]);
    Ok(Cow::Owned(output))
}

fn format_extended_year_value(
    value: u32,
    default_width: usize,
    flags: &str,
    width: Option<usize>,
) -> String {
    let mut digits = value.to_string();
    let mut pad = format_modifiers::Pad::Zero;
    // `+` only adds a sign when no other padding flag follows it.
    let mut force_sign = false;
    for flag in flags.chars() {
        match flag {
            '-' => pad = format_modifiers::Pad::None,
            '_' => pad = format_modifiers::Pad::Space,
            '0' | '+' => pad = format_modifiers::Pad::Zero,
            _ => continue,
        }
        force_sign = flag == '+';
    }
    let add_sign = force_sign
        && (width.is_some_and(|width| width > default_width) || digits.len() > default_width);
    if add_sign {
        digits.insert(0, '+');
    }
    let Some(width) = width else {
        return digits;
    };
    if matches!(pad, format_modifiers::Pad::None) || width <= digits.len() {
        return digits;
    }

    let padding = width - digits.len();
    if matches!(pad, format_modifiers::Pad::Zero) && digits.starts_with('+') {
        format!("+{}{}", "0".repeat(padding), &digits[1..])
    } else {
        let pad_char = match pad {
            format_modifiers::Pad::Space => ' ',
            format_modifiers::Pad::Zero => '0',
            format_modifiers::Pad::None => unreachable!(),
        };
        format!("{}{digits}", pad_char.to_string().repeat(padding))
    }
}

/// Returns true if `spec` (final letter) accepts the `O` locale modifier.
///
/// Covers the POSIX numeric set plus `%Oj`, `%Oz`, `%ON`, `%Op`, `%Ob`,
/// `%Oh`, `%OC`, `%Og`, `%OG`, `%Ok`, `%OZ`, and the pairs `%Os`, `%OR`,
/// `%OT`, `%Or`, `%Ol`, `%On`, `%Ot` and `%OP`, which ignore the modifier
/// and use the base conversion. Anything else (e.g. `%OY`) stays literal.
fn accepts_o_modifier(spec: char) -> bool {
    matches!(
        spec,
        'd' | 'e'
            | 'H'
            | 'I'
            | 'm'
            | 'M'
            | 'S'
            | 'u'
            | 'U'
            | 'V'
            | 'w'
            | 'W'
            | 'y'
            | 'Y'
            | 'q'
            | 'B'
            | 'j'
            | 'z'
            | 'N'
            | 'p'
            | 'b'
            | 'h'
            | 'C'
            | 'g'
            | 'G'
            | 'k'
            | 'Z'
            | 's'
            | 'R'
            | 'T'
            | 'r'
            | 'l'
            | 'n'
            | 't'
            | 'P'
    )
}

/// Render one base conversion (`%spec`) through the pipeline; used for the
/// `%-ON`/`%_ON` fraction, whose width counts digits rather than columns.
fn render_base_field(
    date: &Zoned,
    config: &Config<PosixCustom>,
    spec: &str,
    skip_localization: bool,
) -> Result<String, String> {
    let pattern = format!("%{spec}");
    #[cfg(feature = "i18n-datetime")]
    let pattern = if !skip_localization && should_use_icu_locale() {
        // Mirror the pipeline: the locale layer rewrites plain date fields for
        // calendars that are not Gregorian, so the text that gets padded must
        // be rendered after it to match the same field without a width.
        localize_format_string(&pattern, date.date())
    } else {
        pattern
    };
    BrokenDownTime::from(date)
        .to_string_with_config(config, &pattern)
        .map_err(|e| e.to_string())
}

/// Resolve the POSIX `O` locale modifier in `format_string`, before the GNU
/// modifier pass and jiff see it.
///
/// The pairs GNU accepts it on render their base conversion (`%Om` is `%m`),
/// padded like text when flags or a width were given; a pair it rejects
/// (`%OY`) or a dangling modifier stays literal, padded to any width given,
/// and every `%O` colon form collapses to the literal `%O:`. The base
/// conversion a pair leaves behind is what the stages after this pass render,
/// the locale layer among them, so the callers run it before that layer
/// (`%Op` is the locale's marker, `%Or` the locale's time format).
/// Substituted text is percent-doubled so those stages treat it as literal,
/// and `%%` stays escaped. `E` is never looked at: it stays an ordinary
/// specifier letter, exactly as it is without this pass.
///
/// Returns `None` when `format_string` contains no `O` byte, so the caller
/// keeps borrowing the original.
fn resolve_o_modifiers<'a>(
    format_string: &'a str,
    date: &Zoned,
    config: &Config<PosixCustom>,
    skip_localization: bool,
) -> Result<Option<Cow<'a, str>>, String> {
    // Runs once per date for every format, so it stays a plain scan: when the
    // modifier byte does not occur the caller keeps borrowing the original.
    if !format_string.contains('O') {
        return Ok(None);
    }
    let _ = skip_localization;

    let mut o_resolved = String::with_capacity(format_string.len());
    let bytes = format_string.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            let ch_len = format_string[i..].chars().next().map_or(1, char::len_utf8);
            o_resolved.push_str(&format_string[i..i + ch_len]);
            i += ch_len;
            continue;
        }
        // `%%` is a literal percent: keep it escaped for the later jiff pass
        // and never resolve inside it.
        if bytes.get(i + 1) == Some(&b'%') {
            o_resolved.push_str("%%");
            i += 2;
            continue;
        }
        // `scan_format_spec` stops on the conversion byte, so `field.index` is
        // where a locale modifier would sit. A truncated sequence (`%10`) ends
        // there as well and is copied unchanged.
        let field = scan_format_spec(format_string, i);
        let mod_at = field.index;
        if bytes.get(mod_at) != Some(&b'O') {
            // Not the locale modifier: copy the field spec and let the loop
            // read the conversion byte as plain text on the next step.
            o_resolved.push_str(&format_string[i..mod_at]);
            i = mod_at;
            continue;
        }
        // `O` is a locale modifier, never a flag: the conversion is up to
        // three colons and a single ASCII letter. Colons belong to the
        // timezone `z` only, so `%O:p` is not a conversion at all.
        let letter_start = mod_at + 1;
        let mut spec_start = letter_start;
        while bytes.get(spec_start) == Some(&b':') && spec_start - letter_start < 3 {
            spec_start += 1;
        }
        let spec_char = bytes
            .get(spec_start)
            .copied()
            .filter(u8::is_ascii_alphabetic);
        let accepted = spec_char.is_some_and(|letter| {
            accepts_o_modifier(char::from(letter)) && (spec_start == letter_start || letter == b'z')
        });
        if accepted {
            let spec_end = spec_start + 1;
            let spec = &format_string[letter_start..spec_end];
            if spec_start != letter_start {
                // `%O:z` is `%:z` in GNU 9.12; other colon forms stay literal.
                if spec_char == Some(b'z') {
                    o_resolved.push('%');
                    o_resolved.push_str(field.flags);
                    if let Some(width) = field.width {
                        o_resolved.push_str(&width.to_string());
                    }
                    o_resolved.push_str(spec);
                    i = spec_end;
                    continue;
                }
                // GNU renders every `%O` colon form as the literal `%O:`
                // (`%O:z`, `%O::z` and `%O:::z` all give `%O:`). Pad it with
                // the shared composite formatter: the last flag wins (`-`,
                // `_`, `0`, `+`) and the width stays allocation-capped. The
                // `%` is escaped so the later stages copy the text verbatim.
                let parsed = format_modifiers::ParsedSpec {
                    flags: field.flags,
                    width: field.width,
                    spec,
                    len: spec_end - i,
                };
                let padded = format_modifiers::apply_composite_modifiers("%O:", &parsed)
                    .map_err(|e| e.to_string())?;
                o_resolved.push_str(&padded.replace('%', "%%"));
                i = spec_end;
            } else {
                // No substitution: the conversion carries on as its base
                // field, which the locale layer expands (`%Op`, `%Or`).
                let last_pad = field
                    .flags
                    .chars()
                    .rfind(|c| matches!(*c, '-' | '_' | '0' | '+'));
                // GNU trims the `O` fraction for the `-`/`_` flags; the bare
                // `%-N` conversion is not trimmed, so this stays on the `O` path.
                if spec == "N" && matches!(last_pad, Some('-' | '_')) {
                    let raw = render_base_field(date, config, spec, skip_localization)?;
                    let padded = format_modifiers::apply_modifiers(
                        &raw,
                        &format_modifiers::ParsedSpec {
                            flags: field.flags,
                            width: Some(field.width.unwrap_or(9)),
                            spec,
                            len: spec_end - i,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    o_resolved.push_str(&padded.replace('%', "%%"));
                    i = spec_end;
                    continue;
                }
                // The stand-alone month name goes through the locale layer
                // before the width is applied, so `%5OB` keeps the locale's
                // name (` juin`) instead of the C fallback, and the case flags
                // apply to that name first.
                if spec == "B" && (field.width.is_some() || !field.flags.is_empty()) {
                    let raw = render_base_field(date, config, spec, skip_localization)?;
                    // The case flags apply to the locale-rendered name first,
                    // and the padding pass then only pads, so it cannot undo a
                    // `#`/`^` that already ran.
                    let case_flags: String = field
                        .flags
                        .chars()
                        .filter(|c| *c == '#' || *c == '^')
                        .collect();
                    let cased = if case_flags.is_empty() {
                        raw
                    } else {
                        format_modifiers::apply_modifiers(
                            &raw,
                            &format_modifiers::ParsedSpec {
                                flags: &case_flags,
                                width: None,
                                spec,
                                len: spec_end - i,
                            },
                        )
                        .map_err(|e| e.to_string())?
                    };
                    let pad_flags: String = field
                        .flags
                        .chars()
                        .filter(|c| *c != '#' && *c != '^')
                        .collect();
                    let padded = format_modifiers::apply_composite_modifiers(
                        &cased,
                        &format_modifiers::ParsedSpec {
                            flags: pad_flags.as_str(),
                            width: field.width,
                            spec,
                            len: spec_end - i,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    o_resolved.push_str(&padded.replace('%', "%%"));
                    i = spec_end;
                    continue;
                }
                // `%n` and `%t` are single control characters that GNU pads
                // like text, so they are rendered here instead of going through
                // the ordinary pass, which would zero-pad them.
                if matches!(spec, "n" | "t")
                    && (field.width.is_some() || !field.flags.is_empty())
                {
                    let raw = render_base_field(date, config, spec, skip_localization)?;
                    let padded = format_modifiers::apply_composite_modifiers(
                        &raw,
                        &format_modifiers::ParsedSpec {
                            flags: field.flags,
                            width: field.width,
                            spec,
                            len: spec_end - i,
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    o_resolved.push_str(&padded.replace('%', "%%"));
                    i = spec_end;
                    continue;
                }
                // GNU is transparent on an accepted pair: keep the flags and
                // width so the ordinary modifier pass pads like the base spec.
                o_resolved.push('%');
                o_resolved.push_str(field.flags);
                if let Some(width) = field.width {
                    o_resolved.push_str(&width.to_string());
                }
                o_resolved.push_str(spec);
                i = spec_end;
            }
        } else {
            // A sequence GNU cannot use is not a conversion: it stays literal,
            // padded to the requested width like a string (spaces by default),
            // and so do a dangling `%O` and a colon before a non-timezone
            // letter (`%10O:` is `     %10O:`, `%5O` is `  %5O`).
            let next = bytes.get(mod_at + 1);
            if next.is_none_or(u8::is_ascii) {
                // A `%` after the modifier starts the next conversion, so it is
                // not part of this literal; GNU keeps its escape handling.
                let end = match next {
                    Some(b'%') | None => mod_at + 1,
                    Some(_) => mod_at + 2,
                };
                let literal = &format_string[i..end];
                // GNU strips the flags from an `%Oq` literal and keeps the
                // width as padding: measured `%5Oq` is `  %Oq`, `%-5Oq` is
                // `%Oq`, `%05Oq` is `00%Oq`, `%^Oq` is `%OQ`.
                let padded = if bytes.get(mod_at + 1) == Some(&b'q') {
                    let parsed = format_modifiers::ParsedSpec {
                        flags: field.flags,
                        width: field.width,
                        spec: "%Oq",
                        len: 3,
                    };
                    format_modifiers::apply_composite_modifiers("%Oq", &parsed)
                        .map_err(|e| e.to_string())?
                } else if field.width.is_some() {
                    let parsed = format_modifiers::ParsedSpec {
                        flags: field.flags,
                        width: field.width,
                        spec: literal,
                        len: literal.len(),
                    };
                    format_modifiers::apply_composite_modifiers(literal, &parsed)
                        .map_err(|e| e.to_string())?
                } else {
                    // GNU upper-cases the literal's trailing letter under
                    // `^`, even for rejected pairs (`%^Oo` is `%^OO`); the
                    // width path above already does this through
                    // `apply_composite_modifiers`. Only an ASCII lowercase
                    // tail changes (`%^Oé` and `%^O中` stay verbatim, and
                    // digits, `:` and `%` are not letters).
                    let mut lit = literal.to_string();
                    if field.flags.contains('^')
                        && matches!(lit.as_bytes().last(), Some(b'a'..=b'z'))
                    {
                        let len = lit.len();
                        lit[len - 1..].make_ascii_uppercase();
                    }
                    lit
                };
                o_resolved.push_str(&padded.replace('%', "%%"));
                i = end;
            } else {
                // A multi-byte character after the modifier keeps no padding,
                // matching GNU; the modifier is copied on the next step as
                // plain text.
                o_resolved.push('%');
                i += 1;
            }
        }
    }

    Ok(Some(Cow::Owned(o_resolved)))
}

fn format_date_with_locale_aware_months(
    date: &ZonedDateTime,
    format_string: &str,
    config: &Config<PosixCustom>,
    skip_localization: bool,
) -> Result<String, String> {
    // Resolve `%O` before GNU modifier processing and jiff: the top-level
    // callers resolve it around the locale expansion, and a locale's own
    // format may still carry one. The base conversion it leaves behind is what
    // the stages after this pass render, and substituted text comes back
    // escaped so they copy it through as literal.
    #[cfg(feature = "i18n-datetime")]
    let o_scan = resolve_o_modifiers(format_string, date, config, skip_localization)?;
    #[cfg(not(feature = "i18n-datetime"))]
    let o_scan = resolve_o_modifiers(format_string, date, config, false)?;
    let scan_input: &str = o_scan.as_deref().unwrap_or(format_string);

    // Apply locale-aware name substitution (month/day names) before modifier
    // processing, so that formats like "%-e" don't bypass localization of "%b"/"%A".
    // The owned String is kept in `localized` so `fmt` can borrow from it for the
    // rest of the function without a dangling reference.
    #[cfg(feature = "i18n-datetime")]
    let localized: Option<String> = (!skip_localization && should_use_icu_locale())
        .then(|| localize_format_string(scan_input, date.date()));
    #[cfg(feature = "i18n-datetime")]
    let fmt: &str = localized.as_deref().unwrap_or(scan_input);
    #[cfg(not(feature = "i18n-datetime"))]
    let fmt: &str = scan_input;

    // jiff renders `%s` by truncating toward zero, but GNU `date` floors toward
    // negative infinity (e.g. `@-1.5` → `-2`, not `-1`). Every other field jiff
    // produces already agrees with GNU, so only `%s` needs correcting; rewrite it
    // to the floored epoch second before jiff sees the format string.
    let fmt = &*substitute_epoch_seconds(fmt, date);

    // Check if format string has GNU modifiers (width/flags) and format if present
    if let Some(result) = format_modifiers::format_with_modifiers_if_present(date, fmt, config) {
        return result.map_err(|e| e.to_string());
    }

    let broken_down = BrokenDownTime::from(date);
    broken_down
        .to_string_with_config(config, fmt)
        .map_err(|e| e.to_string())
}

/// Return the appropriate format string for the given settings.
///
/// Bytes rather than `str`: a user-supplied format, like the format of a
/// locale using a legacy charset, may not be valid UTF-8.
fn make_format_string(settings: &Settings) -> &[u8] {
    match settings.format {
        Format::Iso8601(ref fmt) => match *fmt {
            Iso8601Format::Date => b"%F",
            Iso8601Format::Hours => b"%FT%H%:z",
            Iso8601Format::Minutes => b"%FT%H:%M%:z",
            Iso8601Format::Seconds => b"%FT%T%:z",
            Iso8601Format::Ns => b"%FT%T,%N%:z",
        },
        Format::Rfc5322 => b"%a, %d %h %Y %T %z",
        Format::Rfc3339(ref fmt) => match *fmt {
            Rfc3339Format::Date => b"%F",
            Rfc3339Format::Seconds => b"%F %T%:z",
            Rfc3339Format::Ns => b"%F %T.%N%:z",
        },
        Format::Resolution => b"%s.%N",
        Format::Custom(ref fmt) => fmt,
        Format::Default => locale::get_locale_default_format(),
    }
}

/// Timezone abbreviations with known fixed UTC offsets.
/// Checked first because the abbreviation encodes the exact offset
/// (e.g., EDT always means UTC-4, even in winter when New York observes EST).
/// Offset is in seconds to support half-hour zones like IST (UTC+5:30).
/// All other timezones (JST, etc.) are dynamically resolved from IANA database.
// spell-checker:disable
static FIXED_OFFSET_ABBREVIATIONS: &[(&str, i32)] = &[
    ("UTC", 0),
    ("GMT", 0),
    ("MEST", 7200), // UTC+2 Middle European Summer Time
    // European timezones: the IANA zones of the same name observe DST,
    // but the abbreviation names one offset all year.
    ("WET", 0),     // UTC+0 Western European Time
    ("WEST", 3600), // UTC+1 Western European Summer Time
    ("CET", 3600),  // UTC+1 Central European Time
    ("MET", 3600),  // UTC+1 Middle European Time
    ("EET", 7200),  // UTC+2 Eastern European Time
    // US timezones (GNU compatible)
    ("PST", -28800), // UTC-8
    ("PDT", -25200), // UTC-7
    ("MST", -25200), // UTC-7
    ("MDT", -21600), // UTC-6
    ("CST", -21600), // UTC-6 (Ambiguous: US Central, not China/Cuba)
    ("CDT", -18000), // UTC-5
    ("EST", -18000), // UTC-5
    ("EDT", -14400), // UTC-4
    // Indian Standard Time (Ambiguous: India vs Israel vs Ireland)
    ("IST", 19800), // UTC+5:30
    // Australian timezones
    ("AWST", 28800), // UTC+8
    ("ACST", 34200), // UTC+9:30
    ("ACDT", 37800), // UTC+10:30
    ("AEST", 36000), // UTC+10
    ("AEDT", 39600), // UTC+11
    // German timezones
    ("MEZ", 3600),  // UTC+1
    ("MESZ", 7200), // UTC+2
    // Asian timezones
    ("KST", 32400), // UTC+9 Korean Standard Time
];
// spell-checker:enable

/// Lazy-loaded timezone abbreviation lookup map built from IANA database.
static TZ_ABBREV_CACHE: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Build timezone abbreviation lookup map from IANA database.
/// This is a fallback for abbreviations not covered by [`FIXED_OFFSET_ABBREVIATIONS`].
fn build_tz_abbrev_map() -> HashMap<String, String> {
    let mut map = HashMap::new();

    let tzdb = TimeZoneDatabase::from_env(); // spell-checker:disable-line
    // spell-checker:disable-next-line
    for tz_name in tzdb.available() {
        let tz_str = tz_name.as_str();
        // Use last component as potential abbreviation
        // e.g., "Pacific/Fiji" could map to "FIJI"
        if let Some(last_part) = tz_str.split('/').next_back() {
            let potential_abbrev = last_part.to_uppercase();
            // Only add if it looks like an abbreviation (2-5 uppercase chars)
            if potential_abbrev.len() >= 2
                && potential_abbrev.len() <= 5
                && potential_abbrev.chars().all(|c| c.is_ascii_uppercase())
            {
                map.entry(potential_abbrev)
                    .or_insert_with(|| tz_str.to_string());
            }
        }
    }

    map
}

/// Get IANA timezone name for a given abbreviation.
/// Uses lazy-loaded cache with preferred mappings for disambiguation.
fn tz_abbrev_to_iana(abbrev: &str) -> Option<&str> {
    let cache = TZ_ABBREV_CACHE.get_or_init(build_tz_abbrev_map);
    cache.get(abbrev).map(String::as_str)
}

/// Resolve a timezone abbreviation (e.g. "EST") to a [`TimeZone`].
///
/// Returns `None` if `word` is not shaped like an abbreviation (2-5 ASCII
/// uppercase letters) or is not a recognized abbreviation.
fn resolve_tz_abbreviation(word: &str) -> Option<TimeZone> {
    if word.len() < 2 || word.len() > 5 || !word.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }

    if let Some(&(_, offset_secs)) = FIXED_OFFSET_ABBREVIATIONS
        .iter()
        .find(|(abbr, _)| *abbr == word)
    {
        Offset::from_seconds(offset_secs).ok().map(TimeZone::fixed)
    } else {
        tz_abbrev_to_iana(word).and_then(|name| TimeZone::get(name).ok())
    }
}

/// Attempts to parse a date string that ends with a timezone abbreviation
/// (e.g. "10:30 EST").
///
/// If a trailing abbreviation is found and the rest of the string is a parsable
/// date that could still legally take a timezone, returns `Some(ZonedDateTime)`.
///
/// Returns `None` when no abbreviation is detected, when parsing fails, or when
/// the remainder already carries zone information or cannot take a zone at all
/// (GNU `date` rejects those). In every `None` case the caller should fall back
/// to standard parsing, which reports the error.
fn try_parse_with_abbreviation<S: AsRef<str>>(
    date_str: S,
    now: &ZonedDateTime,
) -> Option<ZonedDateTime> {
    let s = date_str.as_ref();

    // Look for a timezone abbreviation at the end of the string.
    let last_word = s.split_whitespace().last()?;
    let tz = resolve_tz_abbreviation(last_word)?;

    let date_part = s.trim_end_matches(last_word).trim();

    // GNU rejects "@0 EST": a timestamp cannot take a timezone.
    if date_part.starts_with('@') {
        return None;
    }

    // Parse in the target timezone so "10:30 EDT" means 10:30 in EDT.
    let parsed = parse_datetime::parse_datetime_at_date(now.clone(), date_part).ok()?;
    let zoned = parsed.into_zoned()?;

    // `parse_datetime` returns the zone the input named, or `now`'s when it named
    // none, so a mismatch means `date_part` carries one of its own.
    if zoned.time_zone() != now.time_zone() {
        return None;
    }

    // That check cannot see a zone whose offset equals `now`'s ("12:00 UTC EST"
    // under `-u`). Gated so the common case stays at one parse: `-f` runs this
    // once per line.
    let names_zone = date_part.contains('+')
        || date_part.contains(|c: char| c.is_ascii_alphabetic())
        || date_part.split_whitespace().any(|w| w.starts_with('-'));
    if names_zone {
        parse_datetime::parse_datetime_at_date(now.clone(), format!("{date_part} EST")).ok()?;
    }

    // An abbreviation can name several zones: "CST" is US Central, China and
    // Cuba; "IST" is India, Israel and Ireland. GNU resolves it against the
    // current zone before consulting its own table, so "CST" is +0800 under
    // `TZ=Asia/Shanghai` and "IST" is +0100 under `TZ=Europe/Dublin`. Only when
    // the current zone does not go by that abbreviation at this instant does
    // the table decide. `zoned` is `date_part` read in `now`'s zone, so its
    // timestamp is the instant to ask about.
    let local = now.time_zone();
    let tz = if local.to_offset_info(zoned.timestamp()).abbreviation() == last_word {
        local.clone()
    } else {
        tz
    };

    let zoned = zoned.datetime().to_zoned_datetime(tz).ok()?;

    // The trailing abbreviation only describes the *input* timezone. For display,
    // re-zone to the system timezone (i.e. `now`'s zone, which is UTC under `-u`).
    // This matches GNU `date` and keeps this path consistent with the generic
    // `parse_datetime` fallback, which already re-zones via `to_zoned_datetime(now.time_zone())`.
    Some(zoned.with_time_zone(now.time_zone().clone()))
}

/// Helper function to parse dates from a line-based reader (stdin or file)
///
/// Takes any `Read` source, reads it line by line, and parses each line as a date.
/// Returns a boxed iterator over the parse results.
fn parse_dates_from_reader<R: Read + 'static>(
    reader: R,
    now: &ZonedDateTime,
    dbg_opts: DebugOptions,
) -> Box<
    dyn Iterator<Item = Result<ParsedDateTime, (String, parse_datetime::ParseDateTimeError)>> + '_,
> {
    let mut reader = BufReader::new(reader);
    let mut bytes = Vec::new();
    Box::new(std::iter::from_fn(move || {
        bytes.clear();
        if reader.read_until(b'\n', &mut bytes).ok()? == 0 {
            return None;
        }
        // GNU handles each line as a C string, so a NUL byte (or trailing LF) ends it
        if let Some(end) = bytes.iter().position(|&b| b == 0 || b == b'\n') {
            bytes.truncate(end);
        }
        // Strip a trailing '\r' (CRLF input; GNU's lexer ignores it too)
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        Some(match std::str::from_utf8(&bytes) {
            Ok(s) => parse_date(s, now, dbg_opts),
            // Report lines with invalid UTF-8 (with non-printable bytes
            // octal-escaped like GNU) instead of silently stopping the input
            Err(_) => Err((
                escape_for_error(&bytes),
                parse_datetime::ParseDateTimeError::InvalidInput,
            )),
        })
    }))
}

/// Apply a token rewrite without changing the whitespace around each token.
/// Returning `None` avoids allocating when no token matched.
fn rewrite_whitespace_tokens(
    input: &str,
    mut rewrite: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    let mut output: Option<String> = None;
    let bytes = input.as_bytes();
    let mut start = 0;

    while start < bytes.len() {
        let whitespace = bytes[start].is_ascii_whitespace();
        let mut end = start + 1;
        while end < bytes.len() && bytes[end].is_ascii_whitespace() == whitespace {
            end += 1;
        }

        let part = &input[start..end];
        if !whitespace && let Some(replacement) = rewrite(part) {
            output
                .get_or_insert_with(|| input[..start].to_owned())
                .push_str(&replacement);
        } else if let Some(out) = &mut output {
            out.push_str(part);
        }
        start = end;
    }

    output
}

/// Convert the European `DD.MM[.][YYYY]` spelling to the slash-separated form
/// understood by the underlying parser, preserving a missing year.
fn rewrite_european_date_token(token: &str) -> Option<String> {
    if !token.contains('.') {
        return None;
    }
    let trailing_dot = token.ends_with('.');
    let core = token.strip_suffix('.').unwrap_or(token);
    let parts: Vec<&str> = core.split('.').collect();
    let (day, month, year) = match parts.as_slice() {
        [day, month, year]
            if day.chars().all(|c| c.is_ascii_digit())
                && month.chars().all(|c| c.is_ascii_digit())
                && year.chars().all(|c| c.is_ascii_digit()) =>
        {
            (*day, *month, Some(*year))
        }
        [day, month]
            if trailing_dot
                && day.chars().all(|c| c.is_ascii_digit())
                && month.chars().all(|c| c.is_ascii_digit()) =>
        {
            (*day, *month, None)
        }
        _ => return None,
    };

    if !is_calendar_day(day) || !is_calendar_month(month) {
        return None;
    }

    Some(match year {
        Some(year) => format!("{month}/{day}/{year}"),
        None => format!("{month}/{day}"),
    })
}

/// Normalize European dates and the compact times commonly following them.
fn normalize_european_dates(input: &str) -> Option<String> {
    let rewritten = rewrite_whitespace_tokens(input, rewrite_european_date_token)?;
    let has_short_date = input.split_whitespace().any(|token| {
        let core = token.strip_suffix('.').unwrap_or(token);
        core.split('.').count() == 2 && token.ends_with('.')
    });
    if !has_short_date {
        return Some(rewritten);
    }

    let mut after_date = false;
    let mut after_year = false;
    let time_rewritten = rewrite_whitespace_tokens(&rewritten, |token| {
        if token.split_once('/').is_some_and(|(month, day)| {
            month.chars().all(|c| c.is_ascii_digit()) && day.chars().all(|c| c.is_ascii_digit())
        }) {
            after_date = true;
            after_year = false;
            return None;
        }
        if after_date && token.len() <= 4 && token.chars().all(|c| c.is_ascii_digit()) {
            let value = token.parse::<u16>().ok()?;
            if token.len() == 4 && value >= 1000 {
                after_date = false;
                after_year = true;
                return None;
            }
            if value <= 2359 && (token.len() <= 2 || value % 100 < 60) {
                after_date = false;
                after_year = false;
                return Some(if token.len() <= 2 {
                    format!("{value:02}:00")
                } else {
                    format!("{:02}:{:02}", value / 100, value % 100)
                });
            }
        }
        if after_year && is_clock_with_seconds(token) {
            after_year = false;
            return None;
        }
        after_date = false;
        after_year = false;
        None
    });
    time_rewritten.or(Some(rewritten))
}

fn looks_like_explicit_calendar_date(input: &str) -> bool {
    let Some(token) = input.split_whitespace().next() else {
        return false;
    };
    if token.starts_with(['+', '-']) {
        return false;
    }
    let separators = token
        .chars()
        .filter(|c| matches!(c, '-' | '/' | '.'))
        .count();
    separators >= 2
        || token.contains('/')
        || (token.chars().all(|c| c.is_ascii_digit()) && token.len() >= 6)
}

fn is_calendar_number(token: &str, range: std::ops::RangeInclusive<u8>) -> bool {
    let token = token.strip_suffix(',').unwrap_or(token);
    token
        .parse::<u8>()
        .is_ok_and(|value| range.contains(&value))
}

fn is_calendar_day(token: &str) -> bool {
    is_calendar_number(token, 1..=31)
}

fn is_calendar_month(token: &str) -> bool {
    is_calendar_number(token, 1..=12)
}

fn is_calendar_year(token: &str) -> bool {
    let token = token.strip_suffix(',').unwrap_or(token);
    (2..=4).contains(&token.len()) && token.chars().all(|c| c.is_ascii_digit())
}

fn named_date_end(tokens: &[&str], date_index: usize) -> Option<usize> {
    // Keep the day, month, and optional year together so a following number is
    // not mistaken for an ordinal weekday prefix.
    let first = tokens.get(date_index)?;
    let second = tokens.get(date_index + 1)?;

    let month_day = date_names::is_month_name(first) && is_calendar_day(second);
    let day_month = is_calendar_day(first) && date_names::is_month_name(second);
    if !month_day && !day_month {
        return None;
    }

    let has_year = tokens
        .get(date_index + 2)
        .is_some_and(|year| is_calendar_year(year));
    Some(date_index + if has_year { 2 } else { 1 })
}

/// Drop weekday items when an explicit calendar date is present.
/// Relative-only inputs must remain untouched because the weekday can matter.
fn strip_weekday_for_explicit_date(input: &str) -> Option<String> {
    if !input.contains(|c: char| c.is_ascii_alphabetic() || !c.is_ascii()) {
        return None;
    }
    let mut spans = Vec::new();
    let mut token_start = None;
    for (index, character) in input.char_indices() {
        if character.is_whitespace() {
            if let Some(start) = token_start.take() {
                spans.push((start, index));
            }
        } else if token_start.is_none() {
            token_start = Some(index);
        }
    }
    if let Some(start) = token_start {
        spans.push((start, input.len()));
    }

    let tokens: Vec<&str> = spans
        .iter()
        .map(|&(start, end)| &input[start..end])
        .collect();
    let (date_index, named_date_end) = tokens.iter().enumerate().find_map(|(index, token)| {
        let numeric_date = !token.starts_with("TZ=\"")
            && !token.ends_with(',')
            && looks_like_explicit_calendar_date(token);
        if numeric_date {
            Some((index, None))
        } else {
            named_date_end(&tokens, index).map(|end| (index, Some(end)))
        }
    })?;
    let weekday_index = tokens.iter().enumerate().find_map(|(index, token)| {
        let weekday = token.strip_suffix(',').unwrap_or(token);
        (index != date_index && date_names::is_weekday_name(weekday)).then_some(index)
    })?;

    let mut removed = vec![false; tokens.len()];
    removed[weekday_index] = true;
    if let Some(prefix_index) = weekday_index.checked_sub(1)
        && prefix_index != date_index
        && !named_date_end.is_some_and(|end| (date_index + 1..=end).contains(&prefix_index))
        && date_names::is_weekday_prefix(tokens[prefix_index])
    {
        removed[prefix_index] = true;
    }

    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    for (index, &(start, end)) in spans.iter().enumerate() {
        result.push_str(&input[cursor..start]);
        if !removed[index] {
            result.push_str(&input[start..end]);
        }
        cursor = end;
    }
    result.push_str(&input[cursor..]);
    Some(result.trim().to_owned())
}

/// Normalize offsets whose minute component exceeds 59 into total minutes.
fn rewrite_large_offset_token(token: &str) -> Option<String> {
    if !token.starts_with(['+', '-']) {
        return None;
    }
    let (sign, rest) = token.split_at(1);
    let (hours, minutes) = rest.split_once(':')?;
    if hours.is_empty()
        || minutes.is_empty()
        || !hours.chars().all(|c| c.is_ascii_digit())
        || !minutes.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let hours = hours.parse::<u64>().ok()?;
    let minutes = minutes.parse::<u64>().ok()?;
    if minutes < 60 {
        return None;
    }
    let total_minutes = hours.checked_mul(60)?.checked_add(minutes)?;
    Some(format!(
        "{sign}{:02}:{:02}",
        total_minutes / 60,
        total_minutes % 60
    ))
}

fn normalize_large_offsets(input: &str) -> Option<String> {
    rewrite_whitespace_tokens(input, rewrite_large_offset_token)
}

fn is_clock_with_seconds(token: &str) -> bool {
    let mut parts = token.split(':');
    let (Some(hour), Some(minute), Some(second)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if parts.next().is_some() || hour.is_empty() || minute.is_empty() || second.is_empty() {
        return false;
    }

    let valid_second = match second.split_once('.') {
        Some((seconds, fraction)) => {
            !seconds.is_empty()
                && !fraction.is_empty()
                && seconds.chars().all(|c| c.is_ascii_digit())
                && fraction.chars().all(|c| c.is_ascii_digit())
        }
        None => second.chars().all(|c| c.is_ascii_digit()),
    };

    hour.chars().all(|c| c.is_ascii_digit())
        && minute.chars().all(|c| c.is_ascii_digit())
        && valid_second
}

/// Parse the ambiguous `+N unit` form after an absolute time using the same
/// parser for its timezone offset and relative item, rather than rewriting the
/// input into unrelated syntax.
fn parse_relative_plus(input: &str, now: &ZonedDateTime) -> Option<ParsedDateTime> {
    if !input.contains('+') {
        return None;
    }
    let words: Vec<&str> = input.split_whitespace().collect();
    if !words.iter().any(|word| is_clock_with_seconds(word))
        || words.iter().any(|word| {
            word.eq_ignore_ascii_case("utc")
                || word.eq_ignore_ascii_case("gmt")
                || word.starts_with("TZ=\"")
        })
    {
        return None;
    }

    let relative_marker = words.iter().position(|word| {
        matches!(
            word.to_ascii_lowercase().as_str(),
            "today" | "tomorrow" | "yesterday" | "now"
        )
    });
    for (index, pair) in words.windows(2).enumerate() {
        let number = pair[0];
        let unit = pair[1];
        let Some(number) = number.strip_prefix('+') else {
            continue;
        };
        // Only a number right after the clock is its timezone offset; after a
        // zone such as `EST`, `+7 days` is just a relative item.
        if index == 0 || !is_clock_with_seconds(words[index - 1]) {
            continue;
        }
        if number.is_empty()
            || !number.chars().all(|c| c.is_ascii_digit())
            || !unit.chars().all(|c| c.is_ascii_alphabetic())
            || relative_marker.is_some_and(|marker| index >= marker)
        {
            continue;
        }

        let mut base_input = String::with_capacity(input.len());
        for (word_index, word) in words.iter().enumerate() {
            if word_index == index + 1 {
                continue;
            }
            if !base_input.is_empty() {
                base_input.push(' ');
            }
            base_input.push_str(word);
        }

        let Some(base) = parse_datetime::parse_datetime_at_date(now.clone(), base_input)
            .ok()
            .and_then(ParsedDateTime::into_zoned)
        else {
            continue;
        };
        if let Ok(parsed) = parse_datetime::parse_datetime_at_date(base, unit) {
            return Some(parsed);
        }
    }

    None
}

/// Apply only the targeted syntax rewrites needed before [`parse_datetime`].
/// Keeping the input borrowed when possible also preserves the original text
/// for diagnostics.
fn normalize_parse_input(input: &str) -> Cow<'_, str> {
    let mut current = Cow::Borrowed(input);

    for rewrite in [
        strip_weekday_for_explicit_date,
        normalize_european_dates,
        normalize_large_offsets,
    ] {
        if let Some(rewritten) = rewrite(current.as_ref()) {
            current = Cow::Owned(rewritten);
        }
    }
    current
}

/// Extract a local wall-clock value for the DST-gap check and its diagnostics.
/// This is intentionally narrower than the full date parser.
fn parse_local_datetime(input: &str) -> Option<jiff::civil::DateTime> {
    let tokens = || input.split(|c: char| c.is_whitespace() || matches!(c, 'T' | 't'));
    let (year, month, day) = tokens().find_map(|token| {
        let sep = if token.contains('-') { '-' } else { '/' };
        let mut parts = token.split(sep);
        let (year, month, day) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(y), Some(m), Some(d), None) if sep == '-' => (y, m, d),
            (Some(m), Some(d), Some(y), None) if sep == '/' => (y, m, d),
            _ => return None,
        };
        if !year.chars().all(|c| c.is_ascii_digit())
            || !month.chars().all(|c| c.is_ascii_digit())
            || !day.chars().all(|c| c.is_ascii_digit())
        {
            return None;
        }
        Some((
            year.parse::<i16>().ok()?,
            month.parse::<i8>().ok()?,
            day.parse::<i8>().ok()?,
        ))
    })?;
    let (hour, minute, second, nanosecond) = tokens().find_map(|token| {
        let token = token
            .char_indices()
            .skip(1)
            .find(|&(index, ch)| {
                (ch == '+' || ch == '-')
                    && token[..index].contains(':')
                    && is_numeric_timezone(&token[index..])
            })
            .map_or(token, |(index, _)| &token[..index]);
        let mut parts = token.split(':');
        let (Some(hour), Some(minute)) = (parts.next(), parts.next()) else {
            return None;
        };
        let second = parts.next().unwrap_or("0");
        if parts.next().is_some() {
            return None;
        }
        let (second, fraction) = second.split_once('.').unwrap_or((second, ""));
        let fraction = if fraction.is_empty() {
            0
        } else {
            let mut digits = fraction.as_bytes().to_vec();
            digits.truncate(9);
            while digits.len() < 9 {
                digits.push(b'0');
            }
            std::str::from_utf8(&digits).ok()?.parse::<i32>().ok()?
        };
        Some((
            hour.parse::<i8>().ok()?,
            minute.parse::<i8>().ok()?,
            second.parse::<i8>().ok()?,
            fraction,
        ))
    })?;
    jiff::civil::DateTime::new(year, month, day, hour, minute, second, nanosecond).ok()
}

fn input_timezone(input: &str, now: &ZonedDateTime) -> TimeZone {
    let trimmed = input.trim_start();
    if let Some(rest) = trimmed.strip_prefix("TZ=\"")
        && let Some(end) = rest.find('"')
    {
        let name = &rest[..end];
        TimeZone::get(name)
            .or_else(|_| TimeZone::posix(name))
            .unwrap_or_else(|_| now.time_zone().clone())
    } else {
        now.time_zone().clone()
    }
}

fn has_explicit_numeric_timezone(input: &str) -> bool {
    input.split_whitespace().any(|token| {
        if is_numeric_timezone(token) {
            return true;
        }

        token.char_indices().skip(1).any(|(index, ch)| {
            (ch == '+' || ch == '-')
                && token[..index].contains(':')
                && is_numeric_timezone(&token[index..])
        })
    })
}

fn is_numeric_timezone(offset: &str) -> bool {
    let rest = offset.strip_prefix(['+', '-']).unwrap_or("");
    !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit() || c == ':')
        && (rest.contains(':') || (1..=4).contains(&rest.len()))
}

/// Detect a local wall-clock time that falls inside a timezone transition gap.
/// Explicit numeric offsets are absolute instants and therefore cannot be gaps.
fn is_nonexistent_local_time(input: &str, normalized: &str, now: &ZonedDateTime) -> bool {
    if has_explicit_numeric_timezone(input) {
        return false;
    }
    let Some(local) = parse_local_datetime(normalized) else {
        return false;
    };
    matches!(
        input_timezone(input, now)
            .to_ambiguous_zoned_datetime(local)
            .offset(),
        AmbiguousOffset::Gap { .. }
    )
}

/// Parse a string into either an in-range [`ZonedDateTime`] value or an extended date.
fn parse_date<S: AsRef<str>>(
    s: S,
    now: &ZonedDateTime,
    dbg_opts: DebugOptions,
) -> Result<ParsedDateTime, (String, parse_datetime::ParseDateTimeError)> {
    let input_str = s.as_ref();
    if dbg_opts.debug {
        let _ = writeln!(stderr(), "date: input string: {input_str}");
    }

    // Normalize parser-specific compatibility forms before parsing.
    let normalized = normalize_parse_input(input_str);
    let parse_input = normalized.as_ref();

    // First, try to parse any timezone abbreviations
    if let Some(zoned) = try_parse_with_abbreviation(parse_input, now) {
        if dbg_opts.debug {
            let mut err = stderr().lock();
            let _ = writeln!(
                err,
                "date: parsed date part: (Y-M-D) {}",
                strtime::format("%Y-%m-%d", &zoned).unwrap_or_default()
            );
            let _ = writeln!(
                err,
                "date: parsed time part: {}",
                strtime::format("%H:%M:%S", &zoned).unwrap_or_default()
            );
            let tz_display = zoned.time_zone().iana_name().unwrap_or("system default");
            let _ = writeln!(err, "date: input timezone: {tz_display}");
        }
        return Ok(ParsedDateTime::InRange(zoned));
    }

    let parsed = parse_relative_plus(parse_input, now).map_or_else(
        || parse_datetime::parse_datetime_at_date(now.clone(), parse_input),
        Ok,
    );

    match parsed {
        // Convert to system timezone for display
        // (parse_datetime returns a value in the input's timezone)
        Ok(ParsedDateTime::InRange(date)) => {
            // parse_datetime may normalize a nonexistent wall-clock time;
            // reject that result so DST gaps are not silently accepted.
            if is_nonexistent_local_time(input_str, parse_input, now) {
                return Err((
                    escape_for_error(input_str.as_bytes()),
                    parse_datetime::ParseDateTimeError::InvalidInput,
                ));
            }
            let result = date.timestamp().to_zoned_datetime(now.time_zone().clone());
            if dbg_opts.debug {
                // Show final parsed date and time
                let mut err = stderr().lock();
                let _ = writeln!(
                    err,
                    "date: parsed date part: (Y-M-D) {}",
                    strtime::format("%Y-%m-%d", &result).unwrap_or_default()
                );
                let _ = writeln!(
                    err,
                    "date: parsed time part: {}",
                    strtime::format("%H:%M:%S", &result).unwrap_or_default()
                );

                // Show timezone information
                let _ = writeln!(err, "date: input timezone: system default");

                // Check if time component was specified, if not warn about midnight usage
                // Only warn for date-only inputs (no time specified), but not for epoch formats (@N)
                // or inputs that explicitly specify a time (containing ':')
                if dbg_opts.warn_midnight && !input_str.contains(':') && !input_str.contains('@') {
                    // Input likely didn't specify a time, so midnight was assumed
                    let time_str = strtime::format("%H:%M:%S", &result).unwrap_or_default();
                    if time_str == "00:00:00" {
                        let _ = writeln!(
                            err,
                            "date: warning: using midnight as starting time: 00:00:00"
                        );
                    }
                }
            }
            Ok(ParsedDateTime::InRange(result))
        }
        Ok(ParsedDateTime::Extended(date)) => Ok(ParsedDateTime::Extended(date)),
        Err(e) => Err((escape_for_error(input_str.as_bytes()), e)),
    }
}

#[cfg(target_os = "wasi")]
/// Returns the resolution of the system's realtime clock.
///
/// `rustix::time::clock_getres` excludes WASI, so `libc::clock_getres` is
/// used directly as a workaround.
fn get_clock_resolution() -> Timestamp {
    let mut timespec = std::mem::MaybeUninit::<libc::timespec>::uninit();

    // SAFETY: `clock_getres` writes a complete `timespec` into the provided
    // pointer when it returns 0. We only read `timespec` after checking for
    // success, so it is always fully initialized before use.
    let timespec = unsafe {
        let ret = libc::clock_getres(libc::CLOCK_REALTIME, timespec.as_mut_ptr());
        assert_eq!(
            ret,
            0,
            "clock_getres(CLOCK_REALTIME) failed: {}",
            std::io::Error::last_os_error()
        );
        timespec.assume_init()
    };

    #[allow(clippy::unnecessary_cast, reason = "needed for 32 bit target")]
    Timestamp::constant(timespec.tv_sec as _, timespec.tv_nsec as _)
}

#[cfg(not(any(unix, windows, target_os = "wasi")))]
fn get_clock_resolution() -> Timestamp {
    unimplemented!("getting clock resolution not implemented (unsupported target)");
}

/// Returns the resolution of the system’s realtime clock.
///
/// # Panics
///
/// Panics if `clock_getres` fails. On a POSIX-compliant system this should not occur,
/// as `CLOCK_REALTIME` is required to be supported.
/// Failure would indicate a non-conforming or otherwise broken implementation.
#[cfg(all(unix, not(target_os = "redox")))]
fn get_clock_resolution() -> Timestamp {
    use rustix::time::{ClockId, clock_getres};

    let timespec = clock_getres(ClockId::Realtime);

    #[allow(clippy::unnecessary_cast, reason = "needed for 32 bit target")]
    Timestamp::constant(timespec.tv_sec as _, timespec.tv_nsec as _)
}

#[cfg(target_os = "redox")]
fn get_clock_resolution() -> Timestamp {
    // Redox OS does not support the posix clock_getres function, however
    // internally it uses a resolution of 1ns to represent timestamps.
    // https://gitlab.redox-os.org/redox-os/kernel/-/blob/master/src/time.rs
    Timestamp::constant(0, 1)
}

#[cfg(windows)]
fn get_clock_resolution() -> Timestamp {
    // Windows does not expose a system call for getting the resolution of the
    // clock, however the FILETIME struct returned by GetSystemTimeAsFileTime,
    // and GetSystemTimePreciseAsFileTime has a resolution of 100ns.
    // https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime
    Timestamp::constant(0, 100)
}

#[cfg(not(any(unix, windows, target_os = "wasi")))]
fn set_system_datetime(_date: ZonedDateTime) -> UResult<()> {
    unimplemented!("setting date not implemented (unsupported target)");
}

/// Convert a parsed date for the system clock.
fn convert_for_set(date: ZonedDateTime, utc: bool) -> ZonedDateTime {
    if utc {
        date.timestamp().to_zoned_datetime(TimeZone::UTC)
    } else {
        date
    }
}

#[cfg(target_os = "wasi")]
/// The WASI sandbox has no syscall for setting the wall clock.
fn set_system_datetime(_date: ZonedDateTime) -> UResult<()> {
    Err(Box::new(DateError::SettingDateNotSupportedWasi))
}

#[cfg(target_os = "redox")]
fn set_system_datetime(_date: ZonedDateTime) -> UResult<()> {
    Err(Box::new(DateError::SettingDateNotSupportedRedox))
}

/// System call to set date (unix).
/// See here for more:
/// `<https://doc.rust-lang.org/libc/i686-unknown-linux-gnu/libc/fn.clock_settime.html>`
/// `<https://linux.die.net/man/3/clock_settime>`
/// `<https://www.gnu.org/software/libc/manual/html_node/Time-Types.html>`
#[cfg(all(unix, not(target_os = "redox")))]
fn set_system_datetime(date: ZonedDateTime) -> UResult<()> {
    use rustix::time::{ClockId, Timespec, clock_settime};

    let ts = date.timestamp();
    let timespec = Timespec {
        tv_sec: ts.as_second() as _,
        tv_nsec: ts.subsec_nanosecond() as _,
    };

    clock_settime(ClockId::Realtime, timespec)
        .map_err(std::io::Error::from)
        .map_err_context(|| translate!("date-error-cannot-set-date"))
}

/// System call to set date (Windows).
/// See here for more:
/// * <https://docs.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-setsystemtime>
/// * <https://docs.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-systemtime>
#[cfg(windows)]
fn set_system_datetime(date: ZonedDateTime) -> UResult<()> {
    let system_time = SYSTEMTIME {
        wYear: date.year() as u16,
        wMonth: date.month() as u16,
        // Ignored
        wDayOfWeek: 0,
        wDay: date.day() as u16,
        wHour: date.hour() as u16,
        wMinute: date.minute() as u16,
        wSecond: date.second() as u16,
        // TODO: be careful of leap seconds - valid range is [0, 999] - how to handle?
        wMilliseconds: ((date.subsec_nanosecond() / 1_000_000) % 1000) as u16,
    };

    let result = unsafe { SetSystemTime(&raw const system_time) };

    if result == 0 {
        Err(std::io::Error::last_os_error()
            .map_err_context(|| translate!("date-error-cannot-set-date")))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_military_timezone_with_offset() {
        // Valid cases: letter only, letter + digit, uppercase
        assert_eq!(
            parse_military_timezone_with_offset("m"),
            Some((12, DayDelta::Previous))
        ); // UTC+12 -> 12:00 UTC
        assert_eq!(
            parse_military_timezone_with_offset("m9"),
            Some((21, DayDelta::Previous))
        ); // 12 + 9 = 21
        assert_eq!(
            parse_military_timezone_with_offset("a5"),
            Some((4, DayDelta::Same))
        ); // 23 + 5 = 28 % 24 = 4
        assert_eq!(
            parse_military_timezone_with_offset("z"),
            Some((0, DayDelta::Same))
        ); // UTC+0 -> 00:00 UTC
        assert_eq!(
            parse_military_timezone_with_offset("M9"),
            Some((21, DayDelta::Previous))
        ); // Uppercase works

        // Invalid cases: 'j' reserved, empty, too long, starts with digit
        assert_eq!(parse_military_timezone_with_offset("j"), None); // Reserved for local time
        assert_eq!(parse_military_timezone_with_offset(""), None); // Empty
        assert_eq!(parse_military_timezone_with_offset("m999"), None); // Too long
        assert_eq!(parse_military_timezone_with_offset("z24"), None); // Not an hour
        assert_eq!(parse_military_timezone_with_offset("9m"), None); // Starts with digit
    }

    #[test]
    fn test_abbreviation_resolves_relative_date_against_now() {
        let now = "2025-03-15T20:00:00+00:00[UTC]"
            .parse::<ZonedDateTime>()
            .unwrap();
        let result = parse_date("yesterday 10:00 GMT", &now, DebugOptions::new(false, false))
            .unwrap()
            .into_zoned()
            .unwrap();
        assert_eq!(result.date(), jiff::civil::date(2025, 3, 14));
    }

    #[test]
    fn test_utc_conversion_preserves_offset() {
        let now = ZonedDateTime::now();

        let date = parse_date(
            "Sat 20 Mar 2021 14:53:01 AWST",
            &now,
            DebugOptions::new(false, false),
        )
        .unwrap()
        .into_zoned()
        .unwrap();
        let utc = convert_for_set(date, true);
        assert_eq!((utc.hour(), utc.minute(), utc.second()), (6, 53, 1)); // AWST(+08:00) -> -8h
    }

    #[test]
    fn test_is_clock_with_seconds_rejects_empty_components() {
        for input in ["::..", "::", ":12:34", "12::34", "12:34:"] {
            assert!(!is_clock_with_seconds(input), "unexpected clock: {input}");
        }
        for input in ["12:34:56", "12:34:56.789"] {
            assert!(is_clock_with_seconds(input), "missing clock: {input}");
        }
    }

    #[test]
    fn test_strip_parenthesized_comments() {
        assert_eq!(strip_parenthesized_comments("hello"), "hello");
        assert_eq!(strip_parenthesized_comments("2026-01-05"), "2026-01-05");
        assert_eq!(strip_parenthesized_comments("("), "");
        assert_eq!(strip_parenthesized_comments("1(comment"), "1");
        assert_eq!(
            strip_parenthesized_comments("2026-01-05(this is a comment"),
            "2026-01-05"
        );
        assert_eq!(
            strip_parenthesized_comments("2026(comment)-01-05"),
            "2026-01-05"
        );
        assert_eq!(strip_parenthesized_comments("()"), "");
        assert_eq!(strip_parenthesized_comments("((foo)2026-01-05)"), "");

        // These cases test the balanced parentheses removal feature
        // which extends beyond what GNU date strictly supports
        assert_eq!(strip_parenthesized_comments("a(b)c"), "ac");
        assert_eq!(strip_parenthesized_comments("a(b)c(d)e"), "ace");
        assert_eq!(strip_parenthesized_comments("(a)(b)"), "");

        // When parentheses are unmatched, processing stops at the unmatched opening paren
        // In this case "a(b)c(d", the (b) is balanced but (d is unmatched
        // We process "a(b)c" and stop at the unmatched "(d"
        assert_eq!(strip_parenthesized_comments("a(b)c(d"), "ac");

        // Additional edge cases for nested and complex parentheses
        assert_eq!(strip_parenthesized_comments("a(b(c)d)e"), "ae"); // Nested balanced
        assert_eq!(strip_parenthesized_comments("a(b(c)d"), "a"); // Nested unbalanced
        assert_eq!(strip_parenthesized_comments("a(b)c(d)e(f"), "ace"); // Multiple groups, last unmatched
    }

    #[test]
    fn test_strip_weekday_from_day_month_dates() {
        for input in ["Monday 17 August 2026", "Wednesday 17 August 2026"] {
            assert_eq!(
                strip_weekday_for_explicit_date(input).as_deref(),
                Some("17 August 2026")
            );
        }
        assert_eq!(strip_weekday_for_explicit_date("2026-08-17"), None);
    }

    #[test]
    fn test_rewrite_whitespace_tokens() {
        assert_eq!(
            rewrite_whitespace_tokens("a  10.03.2024\tb", rewrite_european_date_token).as_deref(),
            Some("a  03/10/2024\tb")
        );
        assert_eq!(
            rewrite_whitespace_tokens("a b", rewrite_european_date_token),
            None
        );
    }

    /// Run one date through the shared writer used by the display loop and
    /// the `-s` echo, returning what it produced.
    fn write_date_with_settings(date: ZonedDateTime, settings: Settings) -> String {
        let output = OutputContext::new(&settings);
        let mut out = Vec::new();
        write_formatted_date(&mut out, date, &output, &settings).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn test_write_formatted_date_custom_format() {
        // Specifiers that no locale rewrites, so the test is locale-independent.
        let date: ZonedDateTime = "2020-03-12T05:30:00+00:00[UTC]".parse().unwrap();
        let settings = Settings {
            utc: false,
            format: Format::Custom(b"%F %T %Z".to_vec()),
            date_source: DateSource::Now,
            debug: false,
        };
        assert_eq!(
            write_date_with_settings(date, settings),
            "2020-03-12 05:30:00 UTC\n"
        );
    }

    #[test]
    fn test_write_formatted_date_rfc5322_not_localized() {
        let date: ZonedDateTime = "2020-03-12T05:30:00+00:00[UTC]".parse().unwrap();
        let settings = Settings {
            utc: false,
            format: Format::Rfc5322,
            date_source: DateSource::Now,
            debug: false,
        };
        assert_eq!(
            write_date_with_settings(date, settings),
            "Thu, 12 Mar 2020 05:30:00 +0000\n"
        );
    }

    #[test]
    fn test_write_formatted_date_utc_rezones_for_display() {
        // Parsed at +08:00; `-u` echoes the same instant in UTC.
        let date: ZonedDateTime = "2020-03-12T13:30:00+08:00[+08:00]".parse().unwrap();
        let settings = Settings {
            utc: true,
            format: Format::Custom(b"%F %T %:z".to_vec()),
            date_source: DateSource::Now,
            debug: false,
        };
        assert_eq!(
            write_date_with_settings(date, settings),
            "2020-03-12 05:30:00 +00:00\n"
        );
    }

    #[test]
    fn test_get_clock_resolution() {
        let res = get_clock_resolution();

        // Every supported platform reports a resolution of at least 1ns.
        let nanos = res.as_second() as i128 * 1_000_000_000 + i128::from(res.subsec_nanosecond());
        assert!(
            (1..=1_000_000_000).contains(&nanos),
            "unexpected clock resolution: {nanos}ns"
        );
    }
}
