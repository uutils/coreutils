// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) bigdecimal extendedbigdecimal numberparse hexadecimalfloat biguint

use std::ffi::{OsStr, OsString};
use std::io::{BufWriter, Write, stdout};

use clap::{Arg, ArgAction, Command};
use num_bigint::BigUint;
use num_traits::ToPrimitive;
use num_traits::Zero;

use uucore::error::{FromIo, UResult};
use uucore::extendedbigdecimal::ExtendedBigDecimal;
use uucore::format::num_format::FloatVariant;
use uucore::format::{Format, num_format};
use uucore::{fast_inc::fast_inc, format_usage};

mod diagnostics;
mod error;

// public to allow fuzzing
#[cfg(fuzzing)]
pub mod number;
#[cfg(not(fuzzing))]
mod number;
mod numberparse;
use crate::error::SeqError;
use crate::number::PreciseNumber;

#[cfg(all(unix, not(target_os = "fuchsia")))]
use uucore::signals;
use uucore::translate;

const OPT_SEPARATOR: &str = "separator";
const OPT_TERMINATOR: &str = "terminator";
const OPT_EQUAL_WIDTH: &str = "equal-width";
pub(crate) const OPT_FORMAT: &str = "format";

const ARG_NUMBERS: &str = "numbers";

#[derive(Clone)]
struct SeqOptions<'a> {
    separator: OsString,
    terminator: OsString,
    equal_width: bool,
    format: Option<&'a str>,
}

/// A range of floats.
///
/// The elements are (first, increment, last).
type RangeFloat = (ExtendedBigDecimal, ExtendedBigDecimal, ExtendedBigDecimal);

/// Turn short args with attached value, for example "-s,", into two args "-s" and "," to make
/// them work with clap.
fn split_short_args_with_value(args: impl uucore::Args) -> impl uucore::Args {
    let mut v: Vec<OsString> = Vec::new();

    for arg in args {
        let bytes = arg.as_encoded_bytes();

        if bytes.len() > 2
            && (bytes.starts_with(b"-f") || bytes.starts_with(b"-s") || bytes.starts_with(b"-t"))
        {
            let (short_arg, value) = bytes.split_at(2);
            // SAFETY:
            // Both `short_arg` and `value` only contain content that originated from `OsStr::as_encoded_bytes`
            v.push(unsafe { OsString::from_encoded_bytes_unchecked(short_arg.to_vec()) });
            v.push(unsafe { OsString::from_encoded_bytes_unchecked(value.to_vec()) });
        } else {
            v.push(arg);
        }
    }

    v.into_iter()
}

/// Insert "--" in front of the first operand, so option parsing stops there.
/// An argument starting with "-" is an operand only when a
/// digit or "." follows (a negative number); anything else in front of the
/// first operand is an option, so `seq --foo` and `seq -inf 1` are rejected as
/// options instead of being parsed as numbers.
fn mark_first_operand(args: Vec<OsString>) -> Vec<OsString> {
    let mut out = Vec::with_capacity(args.len() + 1);
    let mut iter = args.into_iter();
    // the program name
    out.extend(iter.next());
    let mut takes_value = false;
    for arg in iter.by_ref() {
        let bytes = arg.as_encoded_bytes();
        if takes_value {
            takes_value = false;
            out.push(arg);
            continue;
        }
        if bytes == b"--" {
            out.push(arg);
            break;
        }
        let is_option = Some(&b'-') == bytes.first()
            && bytes
                .get(1)
                .is_some_and(|c| !(c.is_ascii_digit() || *c == b'.'));
        if !is_option {
            out.push(OsString::from("--"));
            out.push(arg);
            break;
        }
        if let Some(long) = bytes.strip_prefix(b"--") {
            takes_value = !long.contains(&b'=')
                && !long.is_empty()
                && [OPT_SEPARATOR, OPT_TERMINATOR, OPT_FORMAT]
                    .iter()
                    .any(|name| name.as_bytes().starts_with(long));
        } else {
            // a cluster of short options like "-ws", where the last one may
            // need the next argument as its value
            if let Some(i) = bytes
                .iter()
                .skip(1)
                .position(|c| matches!(c, b's' | b't' | b'f'))
            {
                takes_value = i + 2 == bytes.len();
            }
        }
        out.push(arg);
    }
    out.extend(iter);
    out
}

fn select_precision(
    first: &PreciseNumber,
    increment: &PreciseNumber,
    last: &PreciseNumber,
) -> Option<usize> {
    match (
        first.num_fractional_digits,
        increment.num_fractional_digits,
        last.num_fractional_digits,
    ) {
        (Some(0), Some(0), Some(0)) => Some(0),
        (Some(f), Some(i), Some(_)) => Some(f.max(i)),
        _ => None,
    }
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let raw_args: Vec<OsString> = args.collect();
    // Captured before `-f%q` is split into two arguments, so that the caret
    // echoes the command line as it was typed.
    let diag_args = uucore::diagnostics::capture(&raw_args);
    let matches = uucore::clap_localization::handle_clap_result(
        uu_app(),
        mark_first_operand(split_short_args_with_value(raw_args.into_iter()).collect()),
    )?;

    let numbers_option = matches.get_many::<String>(ARG_NUMBERS);

    if numbers_option.is_none() {
        return Err(SeqError::NoArguments.into());
    }

    let numbers = numbers_option.unwrap().collect::<Vec<_>>();

    let options = SeqOptions {
        separator: matches
            .get_one::<OsString>(OPT_SEPARATOR)
            .cloned()
            .unwrap_or_else(|| OsString::from("\n")),
        terminator: matches
            .get_one::<OsString>(OPT_TERMINATOR)
            .cloned()
            .unwrap_or_else(|| OsString::from("\n")),
        equal_width: matches.get_flag(OPT_EQUAL_WIDTH),
        format: matches.get_one::<String>(OPT_FORMAT).map(String::as_str),
    };

    if options.equal_width && options.format.is_some() {
        return Err(SeqError::FormatAndEqualWidth.into());
    }

    let first = if numbers.len() > 1 {
        numbers[0]
            .parse()
            .map_err(|e| SeqError::ParseError(numbers[0].to_owned(), e))?
    } else {
        PreciseNumber::one()
    };
    let increment = if numbers.len() > 2 {
        numbers[1]
            .parse()
            .map_err(|e| SeqError::ParseError(numbers[1].to_owned(), e))?
    } else {
        PreciseNumber::one()
    };
    if increment.is_zero() {
        return Err(SeqError::ZeroIncrement(numbers[1].to_owned()).into());
    }
    let last: PreciseNumber = {
        // We are guaranteed that `numbers.len()` is greater than zero
        // and at most three because of the argument specification in
        // `uu_app()`.
        let n: usize = numbers.len();
        numbers[n - 1]
            .parse()
            .map_err(|e| SeqError::ParseError(numbers[n - 1].to_owned(), e))?
    };

    // If a format was passed on the command line, use that.
    // If not, use some default format based on parameters precision.
    let (format, padding, fast_allowed) = if let Some(str) = options.format {
        let format =
            Format::<num_format::Float, &ExtendedBigDecimal>::parse(str).map_err(|error| {
                uucore::diagnostics::error_after_report(
                    diag_args.as_deref(),
                    error,
                    |args, error| diagnostics::render(args, str, error),
                )
            })?;
        (format, 0, false)
    } else {
        let precision = select_precision(&first, &increment, &last);

        let padding = if options.equal_width {
            let precision_value = precision.unwrap_or(0);
            // The increment is never printed, so only its fractional digits
            // (through `precision`) matter, not its integral ones.
            // Saturate rather than overflow: a value with an astronomically large
            // exponent makes `num_integral_digits` near `usize::MAX`. The resulting
            // width is rejected later by the formatter's width check.
            first
                .num_integral_digits
                .max(last.num_integral_digits)
                .saturating_add(if precision_value > 0 {
                    precision_value.saturating_add(1)
                } else {
                    0
                })
        } else {
            0
        };

        let formatter = match precision {
            // format with precision: decimal floats and integers
            Some(precision) => num_format::Float {
                variant: FloatVariant::Decimal,
                width: padding,
                alignment: num_format::NumberAlignment::RightZero,
                precision: Some(precision),
                ..Default::default()
            },
            // format without precision: hexadecimal floats
            None => num_format::Float {
                variant: FloatVariant::Shortest,
                ..Default::default()
            },
        };
        // Allow fast printing if precision is 0 (integer inputs), `print_seq` will do further checks.
        (
            Format::from_formatter(formatter),
            padding,
            precision == Some(0),
        )
    };

    let result = print_seq(
        (first.number, increment.number, last.number),
        &options.separator,
        &options.terminator,
        &format,
        fast_allowed,
        padding,
    );

    match result {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {
            // GNU seq prints the Broken pipe message but still exits with status 0
            // unless SIGPIPE was explicitly ignored, in which case it should fail.
            let err = err.map_err_context(|| "write error".into());
            uucore::show_error!("{err}");
            #[cfg(all(unix, not(target_os = "fuchsia")))]
            if signals::sigpipe_was_ignored() {
                uucore::error::set_exit_code(1);
            }
            Ok(())
        }
        Err(err) => Err(err.map_err_context(|| "write error".into())),
    }
}

pub fn uu_app() -> Command {
    Command::new("seq")
        .trailing_var_arg(true)
        .infer_long_args(true)
        .args_override_self(true)
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("seq-about"))
        .override_usage(format_usage(&translate!("seq-usage")))
        .arg(
            Arg::new(OPT_SEPARATOR)
                .short('s')
                .long("separator")
                .allow_hyphen_values(true)
                .help(translate!("seq-help-separator"))
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(OPT_TERMINATOR)
                .short('t')
                .long("terminator")
                .allow_hyphen_values(true)
                .help(translate!("seq-help-terminator"))
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(OPT_EQUAL_WIDTH)
                .short('w')
                .long("equal-width")
                .help(translate!("seq-help-equal-width"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_FORMAT)
                .short('f')
                .long(OPT_FORMAT)
                .allow_hyphen_values(true)
                .help(translate!("seq-help-format")),
        )
        .arg(
            // negative numbers like -1 or -.1 reach clap after a "--" that
            // mark_first_operand inserts, so no hyphen handling is needed here
            Arg::new(ARG_NUMBERS)
                .action(ArgAction::Append)
                .num_args(1..=3),
        )
}

/// Integer print, default format, positive increment: fast code path
/// that avoids reformatting digit at all iterations.
fn fast_print_seq(
    mut stdout: impl Write,
    first: &BigUint,
    increment: u64,
    last: &BigUint,
    separator: &OsStr,
    terminator: &OsStr,
    padding: usize,
) -> std::io::Result<()> {
    // Nothing to do, just return.
    if last < first {
        return Ok(());
    }

    // Do at most u64::MAX loops. We can print in the order of 1e8 digits per second,
    // u64::MAX is 1e19, so it'd take hundreds of years for this to complete anyway.
    // TODO: we can move this test to `print_seq` if we care about this case.
    let loop_cnt = ((last - first) / increment).to_u64().unwrap_or(u64::MAX);

    // Format the first number.
    let first_str = first.to_string();

    // Makeshift log10.ceil
    let last_length = last.to_string().len();

    // Allocate a large u8 buffer, that contains a preformatted string
    // of the number followed by the `separator`.
    //
    // | ... head space ... | number | separator |
    // ^0                   ^ start  ^ num_end   ^ size (==buf.len())
    //
    // We keep track of start in this buffer, as the number grows.
    // When printing, we take a slice between start and end.
    let size = last_length.max(padding) + separator.len();
    // Fill with '0', this is needed for equal_width, and harmless otherwise.
    let mut buf = vec![b'0'; size];
    let buf = buf.as_mut_slice();

    let num_end = buf.len() - separator.len();
    let mut start = num_end - first_str.len();

    // Initialize buf with first and separator.
    buf[start..num_end].copy_from_slice(first_str.as_bytes());
    buf[num_end..].copy_from_slice(separator.as_encoded_bytes());

    // Normally, if padding is > 0, it should be equal to last_length,
    // so start would be == 0, but there are corner cases.
    start = start.min(num_end - padding);

    // Prepare the number to increment with as a string
    let inc_str = increment.to_string();
    let inc_str = inc_str.as_bytes();

    for _ in 0..loop_cnt {
        stdout.write_all(&buf[start..])?;
        fast_inc(buf, &mut start, num_end, inc_str);
    }
    // Write the last number without separator, but with terminator.
    stdout.write_all(&buf[start..num_end])?;
    stdout.write_all(terminator.as_encoded_bytes())?;
    stdout.flush()?;
    Ok(())
}

fn done_printing<T: Zero + PartialOrd>(next: &T, increment: &T, last: &T) -> bool {
    if increment >= &T::zero() {
        next > last
    } else {
        next < last
    }
}

/// Arbitrary precision decimal number code path ("slow" path)
fn print_seq(
    range: RangeFloat,
    separator: &OsStr,
    terminator: &OsStr,
    format: &Format<num_format::Float, &ExtendedBigDecimal>,
    fast_allowed: bool,
    padding: usize, // Used by fast path only
) -> std::io::Result<()> {
    let stdout = stdout().lock();
    let mut stdout = BufWriter::new(stdout);
    let (first, increment, last) = range;

    if fast_allowed {
        // Test if we can use fast code path.
        // First try to convert the range to BigUint (u64 for the increment).
        let (first_bui, increment_u64, last_bui) = (
            first.to_biguint(),
            increment.to_biguint().and_then(|x| x.to_u64()),
            last.to_biguint(),
        );
        if let (Some(first_bui), Some(increment_u64), Some(last_bui)) =
            (first_bui, increment_u64, last_bui)
        {
            return fast_print_seq(
                stdout,
                &first_bui,
                increment_u64,
                &last_bui,
                separator,
                terminator,
                padding,
            );
        }
    }

    let mut value = first.clone();

    let mut is_first_iteration = true;
    while !done_printing(&value, &increment, &last) {
        if !is_first_iteration {
            stdout.write_all(separator.as_encoded_bytes())?;
        }
        format.fmt(&mut stdout, &value)?;
        is_first_iteration = false;
        let Some(next) = next_value(&value, &first, &increment, &last) else {
            break;
        };
        // TODO Implement augmenting addition.
        value = next;
    }
    if !is_first_iteration {
        stdout.write_all(terminator.as_encoded_bytes())?;
    }
    stdout.flush()?;
    Ok(())
}

fn is_nan(value: &ExtendedBigDecimal) -> bool {
    matches!(
        value,
        ExtendedBigDecimal::Nan | ExtendedBigDecimal::MinusNan
    )
}

/// Add `increment` to `value`, returning `None` when the sequence has stalled.
///
/// A sequence stalls when the addition produces NaN, or when the result is
/// equal to the previous value. An initial infinite bound is allowed to keep
/// repeating while the range still extends in the direction of the increment
/// (for example `seq -- -inf 0`), because there is no reachable final value
/// that would make the unchanged value an error.
fn next_value(
    value: &ExtendedBigDecimal,
    first: &ExtendedBigDecimal,
    increment: &ExtendedBigDecimal,
    last: &ExtendedBigDecimal,
) -> Option<ExtendedBigDecimal> {
    let next = value.clone() + increment.clone();
    if is_nan(&next) {
        return None;
    }
    if &next != value {
        return Some(next);
    }
    // Once a finite start has reached infinity, keep emitting it while the
    // range bound permits it (for example `seq 1 inf inf`).
    if value != first {
        return Some(next);
    }
    let zero = ExtendedBigDecimal::zero();
    let stays_open = match value {
        ExtendedBigDecimal::MinusInfinity => increment > &zero && last != value,
        ExtendedBigDecimal::Infinity => increment < &zero && last != value,
        _ => false,
    };
    if stays_open { Some(next) } else { None }
}

#[cfg(test)]
mod next_value_tests {
    use super::*;

    #[test]
    fn stops_when_positive_infinity_cannot_change() {
        let inf = ExtendedBigDecimal::Infinity;
        let step = ExtendedBigDecimal::from(1u8);
        assert!(next_value(&inf, &inf, &-step, &inf).is_none());
    }

    #[test]
    fn stops_when_negative_infinity_cannot_reach_negative_infinity() {
        let ninf = ExtendedBigDecimal::MinusInfinity;
        let step = ExtendedBigDecimal::from(3u8);
        assert!(next_value(&ninf, &ninf, &step, &ninf).is_none());
    }

    #[test]
    fn stops_on_nan_from_opposite_infinities() {
        let inf = ExtendedBigDecimal::Infinity;
        let zero = ExtendedBigDecimal::from(0u8);
        let step = ExtendedBigDecimal::MinusInfinity;
        assert!(next_value(&inf, &inf, &step, &zero).is_none());
    }

    #[test]
    fn open_ended_negative_infinity_keeps_looping() {
        let ninf = ExtendedBigDecimal::MinusInfinity;
        let step = ExtendedBigDecimal::from(1u8);
        let last = ExtendedBigDecimal::from(0u8);
        let next = next_value(&ninf, &ninf, &step, &last).unwrap();
        assert_eq!(next, ExtendedBigDecimal::MinusInfinity);
    }

    #[test]
    fn finite_start_that_reaches_infinity_keeps_going_until_last() {
        let first = ExtendedBigDecimal::from(1u8);
        let inf = ExtendedBigDecimal::Infinity;
        let next = next_value(&inf, &first, &inf, &inf).unwrap();
        assert_eq!(next, ExtendedBigDecimal::Infinity);
    }
}
