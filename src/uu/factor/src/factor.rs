// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore funcs newtype

use std::collections::BTreeMap;
use std::fmt::Display;
use std::io::BufRead;
use std::io::{self, IsTerminal, Write, stdin, stdout};
use std::iter::once;
use std::num::IntErrorKind;

use clap::{Arg, ArgAction, Command};
use memchr::memchr3_iter;
use num_bigint::BigUint;
use num_prime::nt_funcs::{factorize64, factorize128, factors};
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError, set_exit_code, strip_errno};
use uucore::translate;
use uucore::{format_usage, show_error, show_if_err};

mod options {
    pub static EXPONENTS: &str = "exponents";
    pub static HELP: &str = "help";
    pub static NUMBER: &str = "NUMBER";
}

const LF: u8 = b'\n';
const CR: u8 = b'\r';
const DELIM_SPACE: u8 = b' ';
const DELIM_TAB: u8 = b'\t';
const DELIM_NULL: u8 = b'\0';

#[cfg(not(any(
    not(unix),
    target_env = "newlib",
    target_os = "haiku",
    target_os = "hurd",
    target_os = "nuttx",
    target_os = "redox",
    target_os = "vxworks",
)))]
const PIPE_BUF: usize = libc::PIPE_BUF as _;

#[cfg(any(
    not(unix),
    target_env = "newlib",
    target_os = "haiku",
    target_os = "hurd",
    target_os = "nuttx",
    target_os = "redox",
    target_os = "vxworks",
))]
const PIPE_BUF: usize = 4 * 1024;

#[derive(Debug, PartialEq, Eq)]
enum Number {
    U64(u64),
    U128(u128),
    BigUint(BigUint),
}

fn write_factors_str(
    num_str: &[u8],
    w: &mut io::BufWriter<impl Write>,
    out: &mut Vec<u8>,
    print_exponents: bool,
    flush_each: bool,
) -> UResult<()> {
    let parsed = parse_num(num_str);
    let Ok(x) = parsed else {
        // Keep the factors printed so far ahead of the error message.
        flush_stdout(w)?;
        show_if_err!(&parsed);
        // return Ok(). it's non-fatal and we should try the next number.
        return Ok(());
    };

    out.clear();
    match x {
        // use num_prime's factorize64 algorithm for u64 integers
        Number::U64(x) if x > 1 => write_result(out, &x, factorize64(x), print_exponents),
        Number::U64(x) => write_result(out, &x, BTreeMap::<u64, usize>::new(), print_exponents),
        // use num_prime's factorize128 algorithm for u128 integers
        Number::U128(x) => write_result(out, &x, factorize128(x), print_exponents),
        // use num_prime's fallible factorization for anything greater than u128::MAX
        Number::BigUint(x) => {
            let (prime_factors, remaining) = factors(x.clone(), None);
            if remaining.is_some() {
                return Err(USimpleError::new(
                    1,
                    translate!("factor-error-factorization-incomplete"),
                ));
            }
            write_result(out, &x, prime_factors, print_exponents)
        }
    }
    // Handing BufWriter whole lines means it only ever writes out complete lines,
    // so parallel runs appending to one file never interleave mid-line.
    .and_then(|()| w.write_all(out))
    .and_then(|()| if flush_each { w.flush() } else { Ok(()) })
    .map_err_context(|| translate!("factor-error-write-error"))
}

fn flush_stdout(w: &mut impl Write) -> UResult<()> {
    w.flush()
        .map_err_context(|| translate!("factor-error-write-error"))
}

fn parse_num(slice: &[u8]) -> UResult<Number> {
    let err_invalid = |s: &str| {
        USimpleError::new(
            1,
            format!("{} {}", s.quote(), translate!("factor-error-invalid-int")),
        )
    };
    let num = str::from_utf8(slice).map_err(|_| err_invalid(&NumError(slice).to_string()))?;
    // Only leading spaces are skipped; other whitespace makes the number invalid.
    let digits = num.trim_start_matches(' ');

    match digits.parse::<u64>() {
        Ok(x) => return Ok(Number::U64(x)),
        // If overflown, attempt a greater width
        Err(e) if *e.kind() == IntErrorKind::PosOverflow => {}
        Err(_) => return Err(err_invalid(num)),
    }

    match digits.parse::<u128>() {
        Ok(x) => return Ok(Number::U128(x)),
        // If overflown, attempt a greater width
        Err(e) if *e.kind() == IntErrorKind::PosOverflow => {}
        Err(_) => return Err(err_invalid(num)),
    }

    digits
        .parse::<BigUint>()
        .map(Number::BigUint)
        .map_err(|_| err_invalid(num))
}

/// This is a newtype wrapper over a potentially malformed UTF-8
/// string of a number, which has an optimized [`Display`] impl
/// matching GNU's formatting. This can be removed in favor of
/// the C quoting in uucore once support for byte slices is added.
#[repr(transparent)]
struct NumError<'a>(&'a [u8]);

impl Display for NumError<'_> {
    /// This function formats the valid string segments and displays
    /// the invalid ones as escaped octal, like GNU. For example, the
    /// (escaped) string "\xFFabc\x1C" is formatted as "\377abc\034".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for chunk in self.0.utf8_chunks() {
            f.write_str(chunk.valid())?;
            for &b in chunk.invalid() {
                write!(f, "\\{b:03o}")?;
            }
        }
        Ok(())
    }
}

/// Writing out the prime factors for integers
fn write_result(
    w: &mut Vec<u8>,
    x: &impl Display,
    factorization: BTreeMap<impl Display, usize>,
    print_exponents: bool,
) -> io::Result<()> {
    write!(w, "{x}:")?;
    for (factor, n) in factorization {
        if print_exponents {
            if n > 1 {
                write!(w, " {factor}^{n}")?;
            } else {
                write!(w, " {factor}")?;
            }
        } else {
            // Format a repeated factor once and copy its text: formatting a big
            // factor costs far more than copying it.
            let start = w.len();
            write!(w, " {factor}")?;
            let end = w.len();
            for _ in 1..n {
                w.extend_from_within(start..end);
            }
        }
    }
    writeln!(w)
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    // If matches find --exponents flag than variable print_exponents is true and p^e output format will be used.
    let print_exponents = matches.get_flag(options::EXPONENTS);

    let stdout = stdout();
    let values = matches.get_many::<String>(options::NUMBER);
    // Show each result while typing, including when output is piped elsewhere.
    let flush_each = stdout.is_terminal() || (values.is_none() && stdin().is_terminal());
    // Keep batches of short lines within the atomic write limit for a shared pipe.
    let mut w = io::BufWriter::with_capacity(PIPE_BUF, stdout.lock());
    let mut out = Vec::new();

    if let Some(values) = values {
        for number in values {
            write_factors_str(
                number.as_bytes(),
                &mut w,
                &mut out,
                print_exponents,
                flush_each,
            )?;
        }
    } else {
        let stdin = stdin();
        let lines = stdin.lock().split(LF);
        for line in lines {
            match line {
                Ok(line) => {
                    // Ignore CR on Windows if present; disabled everywhere else for GNU compatibility.
                    let le = if cfg!(windows) && line.last() == Some(&CR) {
                        line.len() - 1
                    } else {
                        line.len()
                    };

                    // GNU factor treats numbers optionally as null-terminated due to its
                    // implementation details. Here we also split the line with nulls and
                    // ignore those chunks until another delimiter is found.
                    let (mut display, mut prev) = (true, 0);
                    for i in memchr3_iter(DELIM_SPACE, DELIM_TAB, DELIM_NULL, &line).chain(once(le))
                    {
                        let has_null = line.get(i) == Some(&DELIM_NULL);
                        if display && (prev != i || has_null) {
                            write_factors_str(
                                &line[prev..i],
                                &mut w,
                                &mut out,
                                print_exponents,
                                flush_each,
                            )?;
                        }
                        (display, prev) = (!has_null, i + 1);
                    }
                }
                Err(e) => {
                    flush_stdout(&mut w)?;
                    set_exit_code(1);
                    show_error!(
                        "{}",
                        translate!("factor-error-reading-input", "error" => strip_errno(&e))
                    );
                    return Ok(());
                }
            }
        }
    }

    flush_stdout(&mut w)
}

pub fn uu_app() -> Command {
    Command::new("factor")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("factor-about"))
        .override_usage(format_usage(&translate!("factor-usage")))
        .infer_long_args(true)
        .disable_help_flag(true)
        .args_override_self(true)
        .arg(Arg::new(options::NUMBER).action(ArgAction::Append))
        .arg(
            Arg::new(options::EXPONENTS)
                .short('h')
                .long(options::EXPONENTS)
                .help(translate!("factor-help-exponents"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::HELP)
                .long(options::HELP)
                .help(translate!("factor-help-help"))
                .action(ArgAction::Help),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_correct_parsing() {
        const U128_MAX_ONE: &str = "340282366920938463463374607431768211456";
        let zero = parse_num(b"0").unwrap();
        let u64_max = parse_num(u64::MAX.to_string().as_bytes()).unwrap();
        let u128_one = parse_num((u64::MAX as u128 + 1).to_string().as_bytes()).unwrap();
        let u128_max = parse_num(u128::MAX.to_string().as_bytes()).unwrap();
        let bigint = parse_num(U128_MAX_ONE.as_bytes()).unwrap();
        assert_eq!(
            (
                Number::U64(0),
                Number::U64(u64::MAX),
                Number::U128(u64::MAX as u128 + 1),
                Number::U128(u128::MAX),
                Number::BigUint(U128_MAX_ONE.parse().unwrap())
            ),
            (zero, u64_max, u128_one, u128_max, bigint)
        );
    }

    #[test]
    #[should_panic]
    fn test_incorrect_parsing() {
        parse_num(b"abcd").unwrap();
        parse_num(b"12\x00\xFF\x1D").unwrap();
    }

    #[derive(Default)]
    struct RecordWriter(Vec<Vec<u8>>);

    impl Write for RecordWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.push(buf.to_vec());
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn batch_output_without_splitting_records() {
        let mut writer = io::BufWriter::with_capacity(32, RecordWriter::default());
        let mut record = Vec::new();
        for _ in 0..50 {
            write_factors_str(b"2", &mut writer, &mut record, false, false).unwrap();
        }
        // A record larger than the buffer is still one write.
        write_factors_str(b"1048576", &mut writer, &mut record, false, false).unwrap();
        writer.flush().unwrap();
        let writes = &writer.get_ref().0;
        assert!(writes.len() < 50);
        assert!(writes.iter().all(|write| write.ends_with(b"\n")));
        let expected = format!("{}1048576:{}\n", "2: 2\n".repeat(50), " 2".repeat(20));
        assert_eq!(writes.concat(), expected.as_bytes());
    }
}
