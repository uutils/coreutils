// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) strtime abbrev datetime LMT meridiem sept thur thurs tues Shanghai

//! Set of functions related to time handling

use jiff::ZonedDateTime;
use jiff::fmt::StdIoWrite;
use jiff::fmt::strtime::{BrokenDownTime, Config};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{UResult, USimpleError};
use crate::show_error;

/// Format the given date according to this time format style.
fn format_zoned<W: Write>(out: &mut W, zoned: ZonedDateTime, fmt: &str) -> UResult<()> {
    let tm = BrokenDownTime::from(&zoned);
    let mut out = StdIoWrite(out);
    let config = Config::new().lenient(true);
    tm.format_with_config(&config, fmt, &mut out)
        .map_err(|x| USimpleError::new(1, x.to_string()))
}

/// Convert a [`SystemTime`] to a number of seconds since [`UNIX_EPOCH`]
#[must_use]
#[inline]
pub fn system_time_to_sec(time: SystemTime) -> (i64, u32) {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
        Err(e) => {
            let d = e.duration();
            (-(d.as_secs() as i64), d.subsec_nanos())
        }
    }
}

pub mod format {
    pub static FULL_ISO: &str = "%Y-%m-%d %H:%M:%S.%N %z";
    pub static LONG_ISO: &str = "%Y-%m-%d %H:%M";
    pub static ISO: &str = "%Y-%m-%d";
}

/// Sets how `format_system_time` behaves if the time cannot be converted.
pub enum FormatSystemTimeFallback {
    Integer,      // Just print seconds since epoch (`ls`)
    IntegerError, // The above, and print an error (`du``)
    Float,        // Just print seconds+nanoseconds since epoch (`stat`)
}

/// Format a `SystemTime` according to given fmt, and append to vector out.
pub fn format_system_time<W: Write>(
    out: &mut W,
    time: SystemTime,
    fmt: &str,
    mode: FormatSystemTimeFallback,
) -> UResult<()> {
    let zoned: Result<ZonedDateTime, _> = time.try_into();
    if let Ok(zoned) = zoned {
        format_zoned(out, zoned, fmt)
    } else {
        // Assume that if we cannot build a ZonedDateTime element, the timestamp is
        // out of reasonable range, just print it then.
        // TODO: The range allowed by jiff is different from what GNU accepts,
        // but it still far enough in the future/past to be unlikely to matter:
        //  jiff: Year between -9999 to 9999 (UTC) [-377705023201..=253402207200]
        //  GNU: Year fits in signed 32 bits (timezone dependent)
        let (mut secs, mut nsecs) = system_time_to_sec(time);
        match mode {
            FormatSystemTimeFallback::Integer => out.write_all(secs.to_string().as_bytes())?,
            FormatSystemTimeFallback::IntegerError => {
                let str = secs.to_string();
                show_error!("time '{str}' is out of range");
                out.write_all(str.as_bytes())?;
            }
            FormatSystemTimeFallback::Float => {
                if secs < 0 && nsecs != 0 {
                    secs -= 1;
                    nsecs = 1_000_000_000 - nsecs;
                }
                out.write_fmt(format_args!("{secs}.{nsecs:09}"))?;
            }
        }
        Ok(())
    }
}

/// Extract an optional leading `TZ="..."` rule and return the byte offset
/// immediately after it along with the effective [`TimeZone`].
fn split_leading_tz(input: &str, default_tz: &TimeZone) -> (usize, TimeZone) {
    let trimmed_start = input.len() - input.trim_start().len();
    let Some(rest) = input[trimmed_start..].strip_prefix("TZ=\"") else {
        return (0, default_tz.clone());
    };

    let mut name = String::new();
    let mut chars = rest.char_indices();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\\' => {
                if let Some((_, escaped)) = chars.next() {
                    name.push(escaped);
                } else {
                    return (0, default_tz.clone());
                }
            }
            '"' => {
                let tz_name = name.strip_prefix(':').unwrap_or(&name);
                let tz = TimeZone::get(tz_name)
                    .or_else(|_| TimeZone::posix(tz_name))
                    .unwrap_or(TimeZone::UTC);
                let after_quote = trimmed_start + "TZ=\"".len() + idx + 1;
                return (after_quote, tz);
            }
            _ => name.push(ch),
        }
    }

    (0, default_tz.clone())
}

/// Return whether `word` is a calendar, weekday, meridiem, ordinal, or relative
/// keyword in GNU date syntax rather than a timezone abbreviation.
fn is_date_keyword(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "jan"
            | "feb"
            | "mar"
            | "apr"
            | "may"
            | "jun"
            | "jul"
            | "aug"
            | "sep"
            | "sept"
            | "oct"
            | "nov"
            | "dec"
            | "march"
            | "april"
            | "june"
            | "july"
            | "august"
            | "mon"
            | "tue"
            | "tues"
            | "wed"
            | "thu"
            | "thur"
            | "thurs"
            | "fri"
            | "sat"
            | "sun"
            | "monday"
            | "friday"
            | "sunday"
            | "am"
            | "pm"
            | "year"
            | "years"
            | "month"
            | "months"
            | "week"
            | "weeks"
            | "day"
            | "days"
            | "hour"
            | "hours"
            | "minute"
            | "min"
            | "mins"
            | "second"
            | "sec"
            | "secs"
            | "ago"
            | "hence"
            | "today"
            | "now"
            | "last"
            | "this"
            | "next"
            | "first"
            | "third"
            | "fourth"
            | "fifth"
            | "sixth"
            | "eighth"
            | "ninth"
            | "tenth"
            | "dst"
    )
}

/// If `tz` uses `abbrev` at `zoned`'s civil datetime (checking both sides of a
/// DST fall-back fold), return the corresponding UTC offset.
fn matching_local_offset(tz: &TimeZone, zoned: &Zoned, abbrev: &str) -> Option<Offset> {
    let dt = zoned.datetime();
    match tz.to_ambiguous_zoned(dt).offset() {
        AmbiguousOffset::Unambiguous { offset } => offset
            .to_timestamp(dt)
            .is_ok_and(|ts| {
                tz.to_offset_info(ts)
                    .abbreviation()
                    .eq_ignore_ascii_case(abbrev)
            })
            .then_some(offset),
        AmbiguousOffset::Fold { before, after } => [before, after].into_iter().find(|offset| {
            offset.to_timestamp(dt).is_ok_and(|ts| {
                tz.to_offset_info(ts)
                    .abbreviation()
                    .eq_ignore_ascii_case(abbrev)
            })
        }),
        AmbiguousOffset::Gap { .. } => None,
    }
}

/// Format an offset as an explicit `UTC±HH:MM` item for `parse_datetime`,
/// falling back to `j` (local zone) for historical sub-minute LMT offsets.
fn format_utc_offset(offset: Offset) -> String {
    let secs = offset.seconds();
    if secs % 60 != 0 {
        return String::from("j");
    }
    let sign = if secs < 0 { '-' } else { '+' };
    let total_minutes = secs.unsigned_abs() / 60;
    let hours = total_minutes / 60;
    let minutes = total_minutes % 60;
    format!("UTC{sign}{hours:02}:{minutes:02}")
}

/// Rewrite a timezone abbreviation token in `input` into an explicit
/// `UTC±HH:MM` offset when it matches the effective timezone's abbreviation at
/// the parsed instant.
///
/// Ambiguous abbreviations such as `CST` (China/Cuba vs US Central) or `IST`
/// (Ireland/Israel vs India) can appear either at the end of a date string or
/// before the year as in default `date` output (`Sat Jun  1 12:00:00 CST 2024`).
/// Resolving against the effective timezone first ensures round-tripping
/// `date`'s output through `date -d` and `touch -d` preserves the instant while
/// leaving non-local abbreviations to the underlying parser's fixed table.
///
/// `parse_probe` should parse a candidate string with the abbreviation slot
/// replaced by `j` (local timezone item) and return the resulting [`Zoned`]
/// value. Using `j` lets the underlying parser reject duplicate timezones,
/// explicit offsets combined with an abbreviation, and epoch timestamps.
pub fn rewrite_local_tz_abbreviation(
    input: &str,
    now: &Zoned,
    mut parse_probe: impl FnMut(&str) -> Option<Zoned>,
) -> Option<String> {
    let (scan_start, effective_tz) = split_leading_tz(input, now.time_zone());
    let bytes = input.as_bytes();
    let mut i = scan_start;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let end = i;
        let token = &input[start..end];

        if !(2..=6).contains(&token.len())
            || !token.bytes().all(|b| b.is_ascii_alphabetic())
            || is_date_keyword(token)
        {
            continue;
        }

        let mut probe = String::with_capacity(input.len());
        probe.push_str(&input[..start]);
        probe.push('j');
        probe.push_str(&input[end..]);

        let Some(zoned) = parse_probe(&probe) else {
            continue;
        };
        let Some(offset) = matching_local_offset(&effective_tz, &zoned, token) else {
            continue;
        };

        // Leave canonical zero-offset abbreviations intact so forms such as
        // `UTC +8` keep their existing parsing behavior without allocation.
        if offset == Offset::UTC
            && (token.eq_ignore_ascii_case("utc")
                || token.eq_ignore_ascii_case("gmt")
                || token.eq_ignore_ascii_case("ut"))
        {
            return None;
        }

        let replacement = format_utc_offset(offset);
        let mut rewritten = String::with_capacity(input.len() + replacement.len());
        rewritten.push_str(&input[..start]);
        rewritten.push_str(&replacement);
        rewritten.push_str(&input[end..]);
        return Some(rewritten);
    }

    None
}

#[cfg(test)]
mod tests {
    use crate::time::{FormatSystemTimeFallback, format_system_time};
    use std::time::{Duration, UNIX_EPOCH};

    // Test epoch SystemTime get printed correctly at UTC0, with 2 simple formats.
    #[test]
    fn test_simple_system_time() {
        temp_env::with_var("TZ", Some("UTC0"), || {
            let time = UNIX_EPOCH;
            let mut out = Vec::new();
            format_system_time(
                &mut out,
                time,
                "%Y-%m-%d %H:%M",
                FormatSystemTimeFallback::Integer,
            )
            .expect("Formatting error.");
            assert_eq!(String::from_utf8(out).unwrap(), "1970-01-01 00:00");

            let mut out = Vec::new();
            format_system_time(
                &mut out,
                time,
                "%Y-%m-%d %H:%M:%S.%N %z",
                FormatSystemTimeFallback::Integer,
            )
            .expect("Formatting error.");
            assert_eq!(
                String::from_utf8(out).unwrap(),
                "1970-01-01 00:00:00.000000000 +0000"
            );
        });
    }

    // Test that very large (positive or negative) lead to just the timestamp being printed.
    #[test]
    fn test_large_system_time() {
        let time = UNIX_EPOCH + Duration::from_secs(67_768_036_191_763_200);
        let mut out = Vec::new();
        format_system_time(
            &mut out,
            time,
            "%Y-%m-%d %H:%M",
            FormatSystemTimeFallback::Integer,
        )
        .expect("Formatting error.");
        assert_eq!(String::from_utf8(out).unwrap(), "67768036191763200");

        let time = UNIX_EPOCH - Duration::from_secs(67_768_040_922_076_800);
        let mut out = Vec::new();
        format_system_time(
            &mut out,
            time,
            "%Y-%m-%d %H:%M",
            FormatSystemTimeFallback::Integer,
        )
        .expect("Formatting error.");
        assert_eq!(String::from_utf8(out).unwrap(), "-67768040922076800");
    }

    // Test that very large (positive or negative) lead to just the timestamp being printed.
    #[test]
    fn test_large_system_time_float() {
        let time =
            UNIX_EPOCH + Duration::from_secs(67_768_036_191_763_000) + Duration::from_nanos(123);
        let mut out = Vec::new();
        format_system_time(
            &mut out,
            time,
            "%Y-%m-%d %H:%M",
            FormatSystemTimeFallback::Float,
        )
        .expect("Formatting error.");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "67768036191763000.000000123"
        );

        let time =
            UNIX_EPOCH - Duration::from_secs(67_768_040_922_076_000) + Duration::from_nanos(123);
        let mut out = Vec::new();
        format_system_time(
            &mut out,
            time,
            "%Y-%m-%d %H:%M",
            FormatSystemTimeFallback::Float,
        )
        .expect("Formatting error.");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "-67768040922076000.000000123"
        );
    }

    #[test]
    fn test_rewrite_local_tz_abbreviation_matches_and_skips() {
        use super::{format_utc_offset, is_date_keyword, rewrite_local_tz_abbreviation};
        use jiff::{
            Timestamp,
            tz::{Offset, TimeZone},
        };

        let shanghai = TimeZone::get("Asia/Shanghai").unwrap();
        let june_noon = Timestamp::from_second(1_717_214_400)
            .unwrap()
            .to_zoned(shanghai);

        let rewritten =
            rewrite_local_tz_abbreviation("Sat Jun  1 12:00:00 CST 2024", &june_noon, |probe| {
                (probe == "Sat Jun  1 12:00:00 j 2024").then(|| june_noon.clone())
            });
        assert_eq!(
            rewritten.as_deref(),
            Some("Sat Jun  1 12:00:00 UTC+08:00 2024")
        );

        // Non-matching abbreviation is left alone.
        let untouched =
            rewrite_local_tz_abbreviation("Sat Jun  1 12:00:00 EST 2024", &june_noon, |_| {
                Some(june_noon.clone())
            });
        assert_eq!(untouched, None);

        // Date/weekday keywords are never treated as timezone abbreviations.
        assert!(is_date_keyword("Sat"));
        assert!(is_date_keyword("Jun"));
        assert!(is_date_keyword("May"));
        assert!(!is_date_keyword("CST"));
        assert!(!is_date_keyword("IST"));

        // Sub-minute LMT offsets fall back to `j`.
        assert_eq!(
            format_utc_offset(Offset::from_seconds(28_800).unwrap()),
            "UTC+08:00"
        );
        assert_eq!(
            format_utc_offset(Offset::from_seconds(-14_400).unwrap()),
            "UTC-04:00"
        );
        assert_eq!(
            format_utc_offset(Offset::from_seconds(29_143).unwrap()),
            "j"
        );
    }
}
