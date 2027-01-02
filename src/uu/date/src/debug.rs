// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.
// spell-checker:ignore isdst timespec

//! Diagnostics for date --debug. Only the normal parser decides whether an
//! operand is valid and which instant to print.

use super::{
    Abbreviation, Format, nonexistent_local_time, normalize_parse_input, timestamp_seconds_floor,
};
use jiff::ZonedDateTime;
use jiff::tz::{Offset, TimeZone};
use parse_datetime::ParsedDateTime;
use std::io::{self, Write, stderr};
use uucore::i18n::get_ctype_encoding;
use uucore::quoting_style::{QuotingStyle, escape_bytes};

fn output_format(format: &Format, fmt: &[u8]) -> Vec<u8> {
    // The built-in formats use shorthand internally. A user-supplied format
    // keeps its original specifiers, with the usual diagnostic quoting.
    let expanded;
    let fmt = match format {
        Format::Rfc5322 => b"%a, %d %b %Y %H:%M:%S %z".as_slice(),
        Format::Iso8601(_) | Format::Rfc3339(_) => {
            expanded = String::from_utf8_lossy(fmt)
                .replace("%F", "%Y-%m-%d")
                .replace("%T", "%H:%M:%S");
            expanded.as_bytes()
        }
        _ => fmt,
    };
    let quoted = escape_bytes(fmt, QuotingStyle::Locale, get_ctype_encoding());
    [b"date: output format: ", quoted.as_slice(), b"\n"].concat()
}

/// The zone and format are normally the same for every line of -f. Keep
/// them and the trace buffer for the invocation, only when --debug is set.
pub(super) struct Trace {
    zone: Zones,
    format: Vec<u8>,
    buffer: Vec<u8>,
}

struct Zones {
    input: String,
    display: String,
    military: Option<Offset>,
}

impl Zones {
    fn new(name: Option<&str>, in_operand: bool) -> Self {
        let display = match name {
            Some("UTC0") => "Universal Time".to_owned(),
            Some(name) => format!("TZ=\"{name}\" environment value"),
            None => "system default".to_owned(),
        };
        let input = match name {
            Some(name) if in_operand => format!("TZ=\"{name}\" in date string"),
            Some("UTC0") => "TZ=\"UTC0\" environment value or -u".to_owned(),
            _ => display.clone(),
        };
        Self {
            input,
            display,
            military: None,
        }
    }
}

impl Trace {
    pub fn new(settings: &super::Settings) -> Self {
        let zone = if settings.utc {
            Zones::new(Some("UTC0"), false)
        } else {
            Zones::new(std::env::var("TZ").ok().as_deref(), false)
        };
        Self {
            zone,
            format: output_format(&settings.format, super::make_format_string(settings)),
            buffer: Vec::new(),
        }
    }

    /// A military operand is expanded to a UTC timestamp before parsing.
    pub fn set_military_offset(&mut self, hours: i32) {
        self.zone.military = Offset::from_seconds(hours * 3600).ok();
    }

    pub fn show_format(&self) -> io::Result<()> {
        stderr().write_all(&self.format)
    }

    pub fn report(
        &mut self,
        input: &str,
        now: &ZonedDateTime,
        result: Option<&(ParsedDateTime, Option<Abbreviation>)>,
    ) -> io::Result<()> {
        self.buffer.clear();
        let input = input.trim();
        if let Some((name, operand)) = super::timezone_prefix(input) {
            let local = now.with_time_zone(uucore::time::input_timezone(input, now.time_zone()));
            let labels = Zones::new(Some(name), true);
            trace(
                &mut self.buffer,
                operand.trim_start(),
                &local,
                result,
                &labels,
            )?;
        } else {
            trace(&mut self.buffer, input, now, result, &self.zone)?;
        }
        if result.is_some() {
            self.buffer.extend_from_slice(&self.format);
        }
        stderr().write_all(&self.buffer)
    }
}

fn trace(
    out: &mut Vec<u8>,
    operand: &str,
    now: &ZonedDateTime,
    result: Option<&(ParsedDateTime, Option<Abbreviation>)>,
    zone: &Zones,
) -> io::Result<()> {
    let Some((result, abbreviation)) = result else {
        return invalid(out, operand, &zone.input, now);
    };
    let seconds = result.unix_epoch_second();
    if operand.starts_with('@') {
        writeln!(
            out,
            "date: parsed number of seconds part: number of seconds: {seconds}"
        )?;
        writeln!(out, "date: input timezone: '@timespec' - always UTC")?;
    } else if let Some(date) = result.as_zoned() {
        calendar(out, operand, now, date, zone, *abbreviation)?;
    }

    writeln!(out, "date: timezone: {}", zone.display)?;
    writeln!(
        out,
        "date: final: {seconds}.{:09} (epoch-seconds)",
        result.subsec_nanosecond()
    )?;
    if let Some(date) = result.as_zoned() {
        let ts = date.timestamp();
        let utc = TimeZone::UTC.to_datetime(ts);
        let offset = now.time_zone().to_offset(ts);
        let local = offset.to_datetime(ts);
        writeln!(
            out,
            "date: final: (Y-M-D) {} {:.0} (UTC)\ndate: final: (Y-M-D) {} {:.0} (UTC{offset})",
            utc.date(),
            utc.time(),
            local.date(),
            local.time()
        )?;
    }
    Ok(())
}

fn invalid(
    out: &mut impl Write,
    input: &str,
    timezone: &str,
    now: &ZonedDateTime,
) -> io::Result<()> {
    // A wall time in the spring-forward gap has no instant to format.
    let normalized = normalize_parse_input(input);
    let Some(local) = nonexistent_local_time(input, &normalized, now) else {
        return writeln!(out, "date: error: parsing failed");
    };
    let date = local.date();
    let time = local.time();
    writeln!(
        out,
        "date: parsed date part: (Y-M-D) {date}\n\
                   date: parsed time part: {time:.0}\n\
                   date: input timezone: {timezone}\n\
                   date: using specified time as starting value: '{time:.0}'\n\
                   date: error: invalid date/time value:\n\
                   date:     user provided time: '(Y-M-D) {date} {time:.0}'"
    )?;
    if let Ok(actual) =
        local.to_zoned_datetime(uucore::time::input_timezone(input, now.time_zone()))
    {
        let label = "date:        normalized time: '(Y-M-D) ";
        writeln!(out, "{label}{}'", actual.strftime("%F %T"))?;
        let fields = ["%Y", "%m", "%d", "%H", "%M", "%S"];
        let markers = fields.map(|field| {
            let before = local.strftime(field).to_string();
            let changed = before != actual.strftime(field).to_string();
            if changed {
                "-".repeat(before.len())
            } else {
                " ".repeat(before.len())
            }
        });
        writeln!(
            out,
            "date: {}{}",
            " ".repeat(label.len() - "date: ".len()),
            markers.join(" ").trim_end()
        )?;
    }
    writeln!(
        out,
        "date:      possible reasons:\n\
                   date:        nonexistent due to daylight-saving time;\n\
                   date:        invalid day/month combination;\n\
                   date:        missing timezone"
    )
}

/// `parse_datetime` returns the resolved instant, without intermediate fields.
/// Only describe a calendar date as input if the entire operand matches it.
fn calendar(
    out: &mut impl Write,
    operand: &str,
    now: &ZonedDateTime,
    date: &ZonedDateTime,
    zone: &Zones,
    abbreviation: Option<Abbreviation>,
) -> io::Result<()> {
    let timezone = &zone.input;
    let mut midnight = false;
    if operand == date.date().to_string() {
        writeln!(out, "date: parsed date part: (Y-M-D) {}", date.date())?;
        midnight = true;
    } else if operand.len() == 8 && operand == date.strftime("%Y%m%d").to_string() {
        writeln!(out, "date: parsed number part: (Y-M-D) {}", date.date())?;
        midnight = true;
    } else if operand.is_empty() || operand.eq_ignore_ascii_case("J") {
        if !operand.is_empty() {
            writeln!(out, "date: parsed J part: ")?;
        }
        writeln!(out, "date: parsed number part: {:.0}", date.time())?;
    } else if let Some(zone) = zone.military {
        writeln!(out, "date: parsed zone part: UTC{zone}")?;
        if operand.len() > 1 {
            writeln!(
                out,
                "date: parsed number part: {:.0}",
                zone.to_datetime(date.timestamp()).time()
            )?;
        }
    } else {
        writeln!(out, "date: input string: {operand}")?;
    }
    let offset = match abbreviation {
        Some(Abbreviation::Local { dst }) => {
            writeln!(out, "date: parsed local_zone part: isdst={}", u8::from(dst))?;
            None
        }
        Some(Abbreviation::Explicit) => {
            writeln!(out, "date: parsed zone part: UTC{}", date.offset())?;
            Some(date.offset())
        }
        None => zone.military.or_else(|| {
            let fixed = date.time_zone().to_fixed_offset().ok()?;
            (date.time_zone() != now.time_zone()).then_some(fixed)
        }),
    };
    if let Some(offset) = offset {
        writeln!(
            out,
            "date: input timezone: parsed date/time string ({offset})"
        )?;
    } else {
        let suffix = if matches!(abbreviation, Some(Abbreviation::Local { dst: true })) {
            ", dst"
        } else {
            ""
        };
        writeln!(out, "date: input timezone: {timezone}{suffix}")?;
    }
    if midnight {
        writeln!(
            out,
            "date: warning: using midnight as starting time: 00:00:00"
        )?;
        writeln!(
            out,
            "date: starting date/time: '(Y-M-D) {} 00:00:00'",
            date.date()
        )?;
        writeln!(
            out,
            "date: '(Y-M-D) {} 00:00:00' = {} epoch-seconds",
            date.date(),
            timestamp_seconds_floor(date.timestamp())
        )?;
    }
    Ok(())
}
