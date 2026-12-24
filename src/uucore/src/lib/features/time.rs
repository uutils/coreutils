// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) strtime MMDDhhmm

//! Set of functions related to time handling

use jiff::fmt::StdIoWrite;
use jiff::fmt::strtime::{BrokenDownTime, Config};
use jiff::tz::{AmbiguousOffset, Offset};
use jiff::{ToSpan, ZonedDateTime};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{UResult, USimpleError};
use crate::show_error;

/// The two POSIX layouts for numeric time operands.
pub enum PosixTimeFormat {
    /// `date MMDDhhmm[[CC]YY][.ss]`
    Date,
    /// `touch -t [[CC]YY]MMDDhhmm[.ss]`
    Touch,
}

impl PosixTimeFormat {
    /// Interpret the operand in the time zone of `now`, defaulting to its year.
    pub fn parse(self, input: &str, now: &ZonedDateTime) -> Option<ZonedDateTime> {
        let (digits, seconds) = input.split_once('.').unwrap_or((input, "00"));
        let numeric = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        if seconds.len() != 2 || !numeric(seconds) || !numeric(digits) {
            return None;
        }
        let seconds = seconds.parse::<i8>().ok()?;
        if seconds > 60 {
            return None;
        }

        // %y uses the POSIX window, 1969 through 2068.
        let format = match (&self, digits.len()) {
            (_, 8) => "%m%d%H%M",
            (Self::Date, 10) => "%m%d%H%M%y",
            (Self::Date, 12) => "%m%d%H%M%Y",
            (Self::Touch, 10) => "%y%m%d%H%M",
            (Self::Touch, 12) => "%Y%m%d%H%M",
            _ => return None,
        };
        let mut parsed = jiff::fmt::strtime::parse(format, digits).ok()?;
        if parsed.year().is_none() {
            parsed.set_year(Some(now.year())).ok()?;
        }
        let local = parsed.to_datetime().ok()?;
        let zone = now.time_zone();
        let seconds = seconds.seconds();

        // Preserve touch's strict resolution of the final wall time.
        if let Self::Touch = self {
            let local = local.checked_add(seconds).ok()?;
            return zone.to_ambiguous_zoned_datetime(local).unambiguous().ok();
        }

        let zoned = zone.to_ambiguous_zoned_datetime(local);
        let date = match zoned.offset() {
            AmbiguousOffset::Gap { .. } => return None,
            // Observed with GNU date -Iseconds during the repeated hour:
            // Europe/Berlin     2024-10-27T02:30:00+01:00
            // America/New_York  2024-11-03T01:30:00-04:00
            AmbiguousOffset::Fold { after, .. }
                if zone.to_offset(Offset::UTC.to_timestamp(local).ok()?) == after =>
            {
                zoned.later()
            }
            _ => zoned.earlier(),
        }
        .ok()?;
        // Add seconds on the timeline so .60 can cross a DST transition.
        date.checked_add(seconds).ok()
    }
}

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

#[cfg(test)]
mod tests {
    use crate::time::{FormatSystemTimeFallback, PosixTimeFormat, format_system_time};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn test_posix_time_uses_local_year() {
        // The same instant is still in 2023 in UTC.
        let now = "2024-01-01T01:00:00+11:00[+11:00]".parse().unwrap();
        let date = PosixTimeFormat::Date.parse("11111111", &now).unwrap();
        assert_eq!(
            date.datetime(),
            jiff::civil::date(2024, 11, 11).at(11, 11, 0, 0)
        );
        assert_eq!(date.offset(), now.offset());
    }

    #[test]
    fn test_posix_date_spring_forward() {
        let zone = jiff::tz::TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        let now = jiff::Timestamp::UNIX_EPOCH.to_zoned_datetime(zone);
        assert!(PosixTimeFormat::Date.parse("031002302024", &now).is_none());
        let date = PosixTimeFormat::Date
            .parse("031001592024.60", &now)
            .unwrap();
        assert_eq!(
            date.datetime(),
            jiff::civil::date(2024, 3, 10).at(3, 0, 0, 0)
        );
    }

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
}
