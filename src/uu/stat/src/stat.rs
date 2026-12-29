// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore datetime

use std::ops::Range;
use uucore::diagnostics::OptionValue;
use uucore::error::{UError, UResult, USimpleError, set_exit_code};
use uucore::i18n::get_ctype_encoding;
use uucore::quoting_style::{QuotingStyle, escape_name, quoting_style_from_env};
use uucore::translate;

use clap::builder::ValueParser;
use uucore::display::Quotable;
use uucore::error::strip_errno;
use uucore::fs::{display_permissions, get_metadata, major, minor};
use uucore::fsext::{
    FsMeta, MetadataTimeField, StatFs, metadata_get_time, pretty_filetype, pretty_fstype,
    read_fs_list, statfs,
};
use uucore::libc::mode_t;
use uucore::{entries, format_usage, show_error, show_warning};

use clap::{Arg, ArgAction, ArgMatches, Command};
use std::borrow::Cow;
use std::cell::OnceCell;
use std::ffi::{OsStr, OsString};
use std::fs::{FileType, Metadata};
use std::io::{self, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

use uucore::time::{FormatSystemTimeFallback, format_system_time};

#[cfg(feature = "json")]
mod json;

#[derive(Debug, thiserror::Error)]
enum StatError {
    #[error("{}", translate!("stat-error-invalid-directive", "directive" => directive))]
    InvalidDirective { directive: String },
    #[error("{}", translate!("stat-error-cannot-read-filesystem", "error" => error))]
    CannotReadFilesystem { error: String },
    #[error("{}", translate!("stat-error-stdin-filesystem-mode"))]
    StdinFilesystemMode,
    #[error("{}", translate!("stat-error-cannot-read-filesystem-info", "file" => file, "error" => error))]
    CannotReadFilesystemInfo { file: String, error: String },
    #[error("{}", translate!("stat-error-cannot-statx", "file" => file, "error" => error))]
    CannotStatx { file: String, error: String },
}

impl UError for StatError {
    fn code(&self) -> i32 {
        1
    }
}

mod options {
    pub const DEREFERENCE: &str = "dereference";
    pub const FILE_SYSTEM: &str = "file-system";
    pub const FORMAT: &str = "format";
    pub const PRINTF: &str = "printf";
    pub const TERSE: &str = "terse";
    pub const FILES: &str = "files";
}

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
struct Flags {
    alter: bool,
    zero: bool,
    left: bool,
    space: bool,
    sign: bool,
    group: bool,
    major: bool,
    minor: bool,
    quote: bool,
}

/// checks if the string is within the specified bound,
/// if it gets out of bound, error out by printing sub-string from index `beg` to`end`,
/// where `beg` & `end` is the beginning and end index of sub-string, respectively
fn check_bound(slice: &str, bound: usize, beg: usize, end: usize) -> Result<(), DirectiveError> {
    if end >= bound {
        // `beg`/`end` are char indices, so take the directive by chars: byte-slicing
        // `slice` could land mid-UTF-8 when a multibyte char precedes the directive.
        let directive: String = slice.chars().skip(beg).take(end - beg).collect();
        return Err(DirectiveError::new(slice, &directive, beg, end));
    }
    Ok(())
}

/// Converts a character index to a byte index in a UTF-8 string
///
/// This is necessary because Rust strings are UTF-8 encoded, so character
/// positions don't always align with byte positions for multi-byte characters.
/// An index past the last character gives the end of the string.
fn char_index_to_byte_index(format_str: &str, char_index: usize) -> usize {
    format_str
        .char_indices()
        .nth(char_index)
        .map_or(format_str.len(), |(byte_idx, _)| byte_idx)
}

/// A directive stat does not know, and where it sat in the format string.
///
/// The message is the one stat always printed; the byte range is what a caret
/// needs to point inside the format rather than at all of it.
#[derive(Debug)]
struct DirectiveError {
    directive: String,
    span: Range<usize>,
}

impl DirectiveError {
    /// # Arguments
    ///
    /// * `format_str` - The format string the directive came from.
    /// * `directive` - The directive as written, without its quotes.
    /// * `beg`, `end` - Its char indices in `format_str`; `end` may sit past
    ///   the end, for a directive the format stops in the middle of.
    fn new(format_str: &str, directive: &str, beg: usize, end: usize) -> Self {
        Self {
            directive: directive.quote().to_string(),
            span: char_index_to_byte_index(format_str, beg)
                ..char_index_to_byte_index(format_str, end),
        }
    }

    /// The error to raise, a caret under the directive when the format was
    /// given on the command line and stderr is a terminal.
    ///
    /// # Arguments
    ///
    /// * `diag_args` - The arguments as typed, or `None` when they were not
    ///   kept.
    /// * `option` - The format as typed and the option it was given to, or
    ///   `None` for a format stat built itself, which is not on the command
    ///   line and has nothing to point at.
    #[cold]
    #[inline(never)]
    fn to_error(
        &self,
        diag_args: Option<&[OsString]>,
        option: Option<&OptionValue>,
    ) -> Box<dyn UError> {
        let message = StatError::InvalidDirective {
            directive: self.directive.clone(),
        }
        .to_string();
        uucore::diagnostics::error_after_report(
            diag_args,
            USimpleError::new(1, message.clone()),
            |args, _| {
                option.is_some_and(|option| {
                    uucore::diagnostics::Snapshot::with_program(args).render_option(
                        option,
                        self.span.clone(),
                        &message,
                        None,
                        Some(&translate!("stat-diag-help-directive")),
                    )
                })
            },
        )
    }
}

#[derive(Clone, Copy)]
enum Padding {
    Zero,
    Space,
}

/// pads the string with zeroes or spaces and prints it
///
/// # Example
/// ```ignore
/// uu_stat::pad_and_print("1", false, 5, Padding::Zero) == "00001";
/// ```
/// currently only supports '0' & ' ' as the padding character
/// because the format specification of print! does not support general
/// fill characters.
fn pad_and_print(result: &str, left: bool, width: usize, padding: Padding) {
    match (left, padding) {
        (false, Padding::Zero) => print!("{result:0>width$}"),
        (false, Padding::Space) => print!("{result:>width$}"),
        (true, Padding::Zero) => print!("{result:0<width$}"),
        (true, Padding::Space) => print!("{result:<width$}"),
    }
}

/// Pads and prints raw bytes (Unix-specific) or falls back to string printing
///
/// On Unix systems, this preserves non-UTF8 data by printing raw bytes
/// On other platforms, falls back to lossy string conversion
fn write_padded_bytes<W: Write>(
    mut writer: W,
    bytes: &[u8],
    left: bool,
    width: usize,
    precision: Precision,
) -> io::Result<()> {
    let display_bytes = match precision {
        Precision::Number(p) => bytes.get(..p).unwrap_or(bytes),
        _ => bytes,
    };

    let display_len = display_bytes.len();
    let padding_needed = width.saturating_sub(display_len);

    let (left_pad, right_pad) = if left {
        (0, padding_needed)
    } else {
        (padding_needed, 0)
    };

    if left_pad > 0 {
        write_padding(&mut writer, left_pad)?;
    }
    writer.write_all(display_bytes)?;
    if right_pad > 0 {
        write_padding(&mut writer, right_pad)?;
    }

    Ok(())
}

/// write padding based on a writer W and n size
/// writer is genric to be any buffer like: `std::io::stdout`
/// n is the calculated padding size
fn write_padding<W: Write>(writer: &mut W, n: usize) -> io::Result<()> {
    for _ in 0..n {
        writer.write_all(b" ")?;
    }
    Ok(())
}

#[derive(Debug)]
pub enum OutputType<'a> {
    Str(String),
    OsStr(&'a OsString),
    Integer(i64),
    Unsigned(u64),
    UnsignedHex(u64),
    UnsignedOct(u32),
    Timestamp(i64, u32),
    Unknown,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Precision {
    NotSpecified,
    NoNumber,
    Number(usize),
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Char(char),
    Byte(u8),
    Directive {
        flag: Flags,
        width: usize,
        precision: Precision,
        format: char,
    },
}

trait ScanUtil {
    fn scan_int(&self) -> Option<(Option<usize>, usize)>;
    fn scan_char(&self, radix: u32) -> Option<(char, usize)>;
}

impl ScanUtil for str {
    /// Scans the digits at the beginning of the string as a width or precision.
    /// Returns the value, or `None` when it is above `i32::MAX`, and the digit
    /// count, which equals the byte count since digits are ASCII.
    fn scan_int(&self) -> Option<(Option<usize>, usize)> {
        let count = self.bytes().take_while(u8::is_ascii_digit).count();
        (count > 0).then(|| (self[..count].parse::<i32>().ok().map(|n| n as usize), count))
    }

    fn scan_char(&self, radix: u32) -> Option<(char, usize)> {
        let count = match radix {
            8 => 3,
            16 => 2,
            _ => return None,
        };
        let chars = self.chars().enumerate();
        let mut res = 0;
        let mut offset = 0;
        for (i, c) in chars {
            if i >= count {
                break;
            }
            match c.to_digit(radix) {
                Some(digit) => {
                    let tmp = res * radix + digit;
                    if tmp < 256 {
                        res = tmp;
                    } else {
                        break;
                    }
                }
                None => break,
            }
            offset = i + 1;
        }
        if offset > 0 {
            Some((res as u8 as char, offset))
        } else {
            None
        }
    }
}

fn group_num(s: &str) -> Cow<'_, str> {
    let is_negative = s.starts_with('-');
    assert!(is_negative || s.chars().take(1).all(|c| c.is_ascii_digit()));
    assert!(s.chars().skip(1).all(|c| c.is_ascii_digit()));
    if s.len() < 4 {
        return s.into();
    }
    let mut res = String::with_capacity((s.len() - 1) / 3);
    let s = if is_negative {
        res.push('-');
        &s[1..]
    } else {
        s
    };
    let mut alone = (s.len() - 1) % 3 + 1;
    res.push_str(&s[..alone]);
    while alone != s.len() {
        res.push(',');
        res.push_str(&s[alone..alone + 3]);
        alone += 3;
    }
    res.into()
}

struct Stater {
    follow: bool,
    show_fs: bool,
    from_user: bool,
    files: Vec<OsString>,
    mount_list: OnceCell<Option<Vec<OsString>>>,
    mount_list_needed: bool,
    /// The quoting style of `%N` and `%Qn`, read on first use.
    quoting_style: OnceCell<QuotingStyle>,
    default_tokens: Vec<Token>,
    default_dev_tokens: Vec<Token>,
    /// A bad directive, raised once the tokens before it are printed.
    format_error: Option<DirectiveError>,
    /// What the caret needs: the format as typed, and the command line.
    format_option: Option<OptionValue>,
    diag_args: Option<Vec<OsString>>,
    /// With `--output-format=json`, the records of the files stat'ed so far.
    #[cfg(feature = "json")]
    json_records: Option<std::cell::RefCell<Vec<uucore::json::Value>>>,
}

/// Prints a formatted output based on the provided output type, flags, width, and precision.
///
/// # Arguments
///
/// * `output` - A reference to the [`OutputType`] enum containing the value to be printed.
/// * `flags` - A Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed output.
/// * `precision` - How many digits of precision, if any.
///
/// This function delegates the printing process to more specialized functions depending on the output type.
fn print_it(output: &OutputType, flags: Flags, width: usize, precision: Precision) {
    // If the precision is given as just '.', the precision is taken to be zero.
    // A negative precision is taken as if the precision were omitted.
    // This gives the minimum number of digits to appear for d, i, o, u, x, and X conversions,
    // the maximum number of characters to be printed from a string for s and S conversions.

    // #
    // The value should be converted to an "alternate form".
    // For o conversions, the first character of the output string  is made  zero  (by  prefixing  a 0 if it was not zero already).
    // For x and X conversions, a nonzero result has the string "0x" (or "0X" for X conversions) prepended to it.

    // 0
    // The value should be zero padded.
    // For d, i, o, u, x, X, a, A, e, E, f, F, g, and G conversions, the converted value is padded on the left with zeros rather than blanks.
    // If the 0 and - flags both appear, the 0 flag is ignored.
    // If a precision  is  given with a numeric conversion (d, i, o, u, x, and X), the 0 flag is ignored.
    // For other conversions, the behavior is undefined.

    // -
    // The converted value is to be left adjusted on the field boundary.  (The default is right justification.)
    // The  converted  value  is padded on the right with blanks, rather than on the left with blanks or zeros.
    // A - overrides a 0 if both are given.

    // ' ' (a space)
    // A blank should be left before a positive number (or empty string) produced by a signed conversion.

    // +
    // A sign (+ or -) should always be placed before a number produced by a signed conversion.
    // By default, a sign  is  used only for negative numbers.
    // A + overrides a space if both are used.
    let padding_char = determine_padding_char(flags);
    // With a precision, an integer conversion ignores the 0 flag.
    let integer_padding = if precision == Precision::NotSpecified {
        padding_char
    } else {
        Padding::Space
    };

    match output {
        OutputType::Str(s) => print_str(s, flags, width, precision),
        OutputType::OsStr(s) => print_os_str(s, flags, width, precision),
        OutputType::Integer(num) => print_integer(*num, flags, width, precision, integer_padding),
        OutputType::Unsigned(num) => {
            print_unsigned(*num, flags, width, precision, integer_padding);
        }
        OutputType::UnsignedOct(num) => {
            print_unsigned_oct(*num, flags, width, precision, integer_padding);
        }
        OutputType::UnsignedHex(num) => {
            print_unsigned_hex(*num, flags, width, precision, integer_padding);
        }
        OutputType::Timestamp(seconds, nanoseconds) => {
            print_timestamp(
                *seconds,
                *nanoseconds,
                flags,
                width,
                precision,
                padding_char,
            );
        }
        OutputType::Unknown => print!("?"),
    }
}

/// Determines the padding character based on the provided flags and precision.
///
/// # Arguments
///
/// * `flags` - A reference to the Flags struct containing formatting flags.
///
/// # Returns
///
/// * Padding - An instance of the Padding enum representing the padding character.
fn determine_padding_char(flags: Flags) -> Padding {
    if flags.zero && !flags.left {
        Padding::Zero
    } else {
        Padding::Space
    }
}

/// Prints a string value based on the provided flags, width, and precision.
///
/// # Arguments
///
/// * `s` - The string to be printed.
/// * `flags` - A reference to the Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed string.
/// * `precision` - How many digits of precision, if any.
fn print_str(s: &str, flags: Flags, width: usize, precision: Precision) {
    // Truncate and pad on the byte representation, so a precision that lands inside a multibyte character does not cause a panic.
    let _ = write_padded_bytes(io::stdout(), s.as_bytes(), flags.left, width, precision);
}

/// Prints a `OsString` value based on the provided flags, width, and precision.
/// for unix it converts it to bytes then tries to print it if failed print the lossy string version
/// for windows, `OsString` uses UTF-16 internally which doesn't map directly to bytes like Unix,
/// so we fall back to lossy string conversion to handle invalid UTF-8 sequences gracefully
///
/// # Arguments
///
/// * `s` - The `OsString` to be printed.
/// * `flags` - A reference to the Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed string.
/// * `precision` - How many digits of precision, if any.
fn print_os_str(s: &OsString, flags: Flags, width: usize, precision: Precision) {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;

        let bytes = s.as_bytes();

        if write_padded_bytes(io::stdout(), bytes, flags.left, width, precision).is_err() {
            // if an error occurred while trying to print bytes fall back to normal lossy string so it can be printed
            let fallback_string = s.to_string_lossy();
            print_str(&fallback_string, flags, width, precision);
        }
    }
    #[cfg(not(unix))]
    {
        let lossy_string = s.to_string_lossy();
        print_str(&lossy_string, flags, width, precision);
    }
}

/// The SELinux security context of `file`, or why it cannot be read.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn security_context(file: &OsStr, follow_symbolic_links: bool) -> Result<String, String> {
    use uucore::selinux::{SeLinuxError, get_selinux_security_context};

    match get_selinux_security_context(Path::new(file), follow_symbolic_links) {
        Ok(context) => Ok(context),
        Err(SeLinuxError::SELinuxNotEnabled) => Err(context_not_supported()),
        // These wrap the cause in a sentence of their own; the caller
        // already says what failed.
        Err(
            SeLinuxError::FileOpenFailure(cause) | SeLinuxError::ContextRetrievalFailure(cause),
        ) => Err(cause),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(not(all(feature = "selinux", any(target_os = "linux", target_os = "android"))))]
fn security_context(_file: &OsStr, _follow_symbolic_links: bool) -> Result<String, String> {
    Err(context_not_supported())
}

fn context_not_supported() -> String {
    strip_errno(&io::Error::from_raw_os_error(uucore::libc::ENOTSUP))
}

fn quote_file_name(file_name: &OsStr, quoting_style: QuotingStyle) -> String {
    escape_name(file_name, quoting_style, get_ctype_encoding())
        .to_string_lossy()
        .to_string()
}

fn get_quoted_file_name(
    display_name: &str,
    file: &OsString,
    file_type: FileType,
    quoting_style: QuotingStyle,
) -> Result<String, i32> {
    if file_type.is_symlink() {
        let quoted_display_name = quote_file_name(OsStr::new(display_name), quoting_style);
        match fs::read_link(file) {
            Ok(dst) => {
                let quoted_dst = quote_file_name(dst.as_os_str(), quoting_style);
                Ok(format!("{quoted_display_name} -> {quoted_dst}"))
            }
            Err(e) => {
                show_error!("{e}");
                Err(1)
            }
        }
    } else {
        Ok(quote_file_name(OsStr::new(display_name), quoting_style))
    }
}

fn process_token_filesystem(
    t: &Token,
    meta: &StatFs,
    display_name: &str,
    quote_name: impl Fn(&str) -> String,
) {
    match *t {
        Token::Byte(byte) => print_raw_byte(byte),
        Token::Char(c) => print!("{c}"),
        Token::Directive {
            flag,
            width,
            precision,
            format,
        } => {
            let output = match format {
                // free blocks available to non-superuser
                'a' => OutputType::Integer(meta.avail_blocks() as i64),
                // total data blocks in file system
                'b' => OutputType::Integer(meta.total_blocks() as i64),
                // total file nodes in file system
                'c' => OutputType::Unsigned(meta.total_file_nodes()),
                // free file nodes in file system
                'd' => OutputType::Integer(meta.free_file_nodes() as i64),
                // free blocks in file system
                'f' => OutputType::Integer(meta.free_blocks() as i64),
                // file system ID in hex
                'i' => OutputType::UnsignedHex(meta.fsid()),
                // maximum length of filenames
                'l' => OutputType::Unsigned(meta.namelen()),
                // quoted file name
                'n' if flag.quote => OutputType::Str(quote_name(display_name)),
                // file name
                'n' => OutputType::Str(display_name.to_string()),
                // block size (for faster transfers)
                's' => OutputType::Unsigned(meta.io_size()),
                // fundamental block size (for block counts)
                'S' => OutputType::Unsigned(meta.block_size() as u64),
                // file system type in hex
                't' => OutputType::UnsignedHex(meta.fs_type() as u64),
                // file system type in human readable form
                'T' => OutputType::Str(pretty_fstype(meta.fs_type()).into()),
                _ => OutputType::Unknown,
            };

            print_it(&output, flag, width, precision);
        }
    }
}

/// Prints an integer value based on the provided flags, width, and precision.
///
/// # Arguments
///
/// * `num` - The integer value to be printed.
/// * `flags` - A reference to the Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed integer.
/// * `precision` - How many digits of precision, if any.
/// * `padding_char` - The padding character as determined by `determine_padding_char`.
fn print_integer(
    num: i64,
    flags: Flags,
    width: usize,
    precision: Precision,
    padding_char: Padding,
) {
    let num = num.to_string();
    let arg = if flags.group {
        group_num(&num)
    } else {
        Cow::Borrowed(num.as_str())
    };
    let prefix = if flags.sign {
        "+"
    } else if flags.space {
        " "
    } else {
        ""
    };
    let extended = match precision {
        Precision::NotSpecified | Precision::NoNumber => format!("{prefix}{arg}"),
        Precision::Number(p) => format!("{prefix}{arg:0>p$}"),
    };
    pad_and_print(&extended, flags.left, width, padding_char);
}

fn format_timestamp(seconds: i64, nanoseconds: u32, precision: Precision) -> String {
    let precision = match precision {
        Precision::NotSpecified | Precision::Number(0) => return seconds.to_string(),
        Precision::NoNumber => 9,
        Precision::Number(p) => p,
    };

    let total_nanoseconds = i128::from(seconds) * 1_000_000_000 + i128::from(nanoseconds);
    if precision <= 9 {
        let divisor = 10_i128.pow((9 - precision) as u32);
        // Integer seconds use the floor, but fractional output truncates toward zero.
        let value = total_nanoseconds / divisor;
        format_scaled_decimal(value, precision, total_nanoseconds < 0)
    } else {
        let mut result = format_scaled_decimal(total_nanoseconds, 9, total_nanoseconds < 0);
        result.push_str(&"0".repeat(precision - 9));
        result
    }
}

fn system_time_to_timestamp(time: SystemTime) -> (i64, u32) {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
        Err(e) => {
            let d = e.duration();
            if d.subsec_nanos() == 0 {
                (-(d.as_secs() as i64), 0)
            } else {
                (-(d.as_secs() as i64) - 1, 1_000_000_000 - d.subsec_nanos())
            }
        }
    }
}

fn format_scaled_decimal(value: i128, precision: usize, negative: bool) -> String {
    let scale = 10_u128.pow(precision as u32);
    let magnitude = value.unsigned_abs();
    let whole = magnitude / scale;
    let fraction = magnitude % scale;
    let sign = if negative { "-" } else { "" };
    format!("{sign}{whole}.{fraction:0>precision$}")
}

fn print_timestamp(
    seconds: i64,
    nanoseconds: u32,
    flags: Flags,
    width: usize,
    precision: Precision,
    padding_char: Padding,
) {
    let num_str = format_timestamp(seconds, nanoseconds, precision);
    let (prefix, magnitude) = match num_str.strip_prefix('-') {
        Some(magnitude) => ("-", magnitude),
        None if flags.sign => ("+", num_str.as_str()),
        None if flags.space => (" ", num_str.as_str()),
        None => ("", num_str.as_str()),
    };
    if matches!(padding_char, Padding::Zero) {
        print!("{prefix}");
        pad_and_print(
            magnitude,
            flags.left,
            width.saturating_sub(prefix.len()),
            padding_char,
        );
    } else {
        let extended = format!("{prefix}{magnitude}");
        pad_and_print(&extended, flags.left, width, padding_char);
    }
}

/// Prints an unsigned integer value based on the provided flags, width, and precision.
///
/// # Arguments
///
/// * `num` - The unsigned integer value to be printed.
/// * `flags` - A reference to the Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed unsigned integer.
/// * `precision` - How many digits of precision, if any.
/// * `padding_char` - The padding character as determined by `determine_padding_char`.
fn print_unsigned(
    num: u64,
    flags: Flags,
    width: usize,
    precision: Precision,
    padding_char: Padding,
) {
    let num = num.to_string();
    let s = if flags.group {
        group_num(&num)
    } else {
        Cow::Borrowed(num.as_str())
    };
    let s = match precision {
        Precision::NotSpecified | Precision::NoNumber => s,
        Precision::Number(p) => format!("{s:0>p$}").into(),
    };
    pad_and_print(&s, flags.left, width, padding_char);
}

/// Prints an unsigned octal integer value based on the provided flags, width, and precision.
///
/// # Arguments
///
/// * `num` - The unsigned octal integer value to be printed.
/// * `flags` - A reference to the Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed unsigned octal integer.
/// * `precision` - How many digits of precision, if any.
/// * `padding_char` - The padding character as determined by `determine_padding_char`.
fn print_unsigned_oct(
    num: u32,
    flags: Flags,
    width: usize,
    precision: Precision,
    padding_char: Padding,
) {
    let mut s = match precision {
        Precision::NotSpecified | Precision::NoNumber => format!("{num:o}"),
        Precision::Number(p) => format!("{num:0>p$o}"),
    };
    // `#` makes the number start with a 0, adding one only when needed.
    if flags.alter && !s.starts_with('0') {
        s.insert(0, '0');
    }
    pad_and_print(&s, flags.left, width, padding_char);
}

/// Prints an unsigned hexadecimal integer value based on the provided flags, width, and precision.
///
/// # Arguments
///
/// * `num` - The unsigned hexadecimal integer value to be printed.
/// * `flags` - A reference to the Flags struct containing formatting flags.
/// * `width` - The width of the field for the printed unsigned hexadecimal integer.
/// * `precision` - How many digits of precision, if any.
/// * `padding_char` - The padding character as determined by `determine_padding_char`.
fn print_unsigned_hex(
    num: u64,
    flags: Flags,
    width: usize,
    precision: Precision,
    padding_char: Padding,
) {
    let prefix = if flags.alter { "0x" } else { "" };
    let s = match precision {
        Precision::NotSpecified | Precision::NoNumber => format!("{prefix}{num:x}"),
        Precision::Number(p) => format!("{prefix}{num:0>p$x}"),
    };
    pad_and_print(&s, flags.left, width, padding_char);
}

fn print_raw_byte(byte: u8) {
    io::stdout().write_all(&[byte]).unwrap();
}

impl Stater {
    fn process_flags(chars: &[char], i: &mut usize, bound: usize, flag: &mut Flags) {
        for &c in &chars[*i..bound] {
            #[expect(clippy::match_same_arms)] // needs comment
            match c {
                '#' => flag.alter = true,
                '0' => flag.zero = true,
                '-' => flag.left = true,
                ' ' => flag.space = true,
                // This is not documented but the behavior seems to be
                // the same as a space. For example `stat -c "%I5s" f`
                // prints "    0".
                'I' => flag.space = true,
                '+' => flag.sign = true,
                '\'' => flag.group = true,
                _ => break,
            }
            *i += 1;
        }
    }

    fn handle_percent_case(
        chars: &[char],
        i: &mut usize,
        bound: usize,
        format_str: &str,
    ) -> Result<Option<Token>, DirectiveError> {
        let old = *i;

        *i += 1;
        if *i >= bound {
            return Ok(Some(Token::Char('%')));
        }
        if chars[*i] == '%' {
            return Ok(Some(Token::Char('%')));
        }

        let mut flag = Flags::default();

        Self::process_flags(chars, i, bound, &mut flag);

        // GNU rejects flag-only fragments closed by another '%', e.g. `%++-+%`.
        if *i < bound && chars[*i] == '%' {
            let invalid_directive: String = chars[old..=*i].iter().collect();
            return Err(DirectiveError::new(
                format_str,
                &invalid_directive,
                old,
                *i + 1,
            ));
        }

        let mut width = 0;
        let mut precision = Precision::NotSpecified;
        let mut too_large = false;
        let mut j = *i;

        let j_byte = char_index_to_byte_index(format_str, j);
        if let Some((field_width, offset)) = format_str[j_byte..].scan_int() {
            too_large |= field_width.is_none();
            width = field_width.unwrap_or(0);
            j += offset;

            // Reject directives like `%<NUMBER>` by checking if width has been parsed.
            if j >= bound || chars[j] == '%' {
                let end = j.min(bound - 1);
                let invalid_directive: String = chars[old..=end].iter().collect();
                return Err(DirectiveError::new(
                    format_str,
                    &invalid_directive,
                    old,
                    end + 1,
                ));
            }
        }
        check_bound(format_str, bound, old, j)?;

        if chars[j] == '.' {
            j += 1;
            check_bound(format_str, bound, old, j)?;

            let j_byte = char_index_to_byte_index(format_str, j);
            // A sign after '.' is not part of the precision.
            match format_str[j_byte..].scan_int() {
                Some((value, offset)) => {
                    too_large |= value.is_none();
                    precision = Precision::Number(value.unwrap_or(0));
                    j += offset;
                }
                None => precision = Precision::NoNumber,
            }
            check_bound(format_str, bound, old, j)?;
        }

        *i = j;

        // Check for multi-character specifiers (e.g., `%Hd`, `%Lr`)
        let format = if *i + 1 < bound
            && let Some(&next_char) = chars.get(*i + 1).filter(|c| **c == 'd' || **c == 'r')
            && (chars[*i] == 'H' || chars[*i] == 'L')
        {
            let is_major = chars[*i] == 'H';
            flag.major = is_major;
            flag.minor = !is_major; // chars[*i] == 'L'
            *i += 1;
            next_char
        } else if *i + 1 < bound && chars[*i] == 'Q' && chars[*i + 1] == 'n' {
            // `%Qn` is the quoted file name
            flag.quote = true;
            *i += 1;
            'n'
        } else {
            chars[*i]
        };

        // GNU drops a directive whose width or precision is above `INT_MAX`,
        // but still prints a multibyte conversion as an unknown `?`.
        if too_large && format.is_ascii() {
            return Ok(None);
        }
        Ok(Some(Token::Directive {
            flag,
            width,
            precision,
            format,
        }))
    }

    fn handle_escape_sequences(
        chars: &[char],
        i: &mut usize,
        bound: usize,
        format_str: &str,
    ) -> Token {
        *i += 1;
        if *i >= bound {
            show_warning!("{}", translate!("stat-warning-backslash-end-format"));
            return Token::Char('\\');
        }
        match chars[*i] {
            'a' => Token::Byte(0x07),   // BEL
            'b' => Token::Byte(0x08),   // Backspace
            'f' => Token::Byte(0x0C),   // Form feed
            'n' => Token::Byte(0x0A),   // Line feed
            'r' => Token::Byte(0x0D),   // Carriage return
            't' => Token::Byte(0x09),   // Horizontal tab
            '\\' => Token::Byte(b'\\'), // Backslash
            '\'' => Token::Byte(b'\''), // Single quote
            '"' => Token::Byte(b'"'),   // Double quote
            '0'..='7' => {
                // Parse octal escape sequence (up to 3 digits)
                // Accumulate in a wider type: three octal digits can reach 511,
                // and only the low byte is kept, which is what GNU prints for
                // an out-of-range escape such as `\400`.
                let mut value = 0u32;
                let mut count = 0;
                while *i < bound && count < 3 {
                    if let Some(digit) = chars[*i].to_digit(8) {
                        value = value * 8 + digit;
                        *i += 1;
                        count += 1;
                    } else {
                        break;
                    }
                }
                *i -= 1; // Adjust index to account for the outer loop increment
                Token::Byte(value as u8)
            }
            'x' => {
                // Parse hexadecimal escape sequence (\xNN format)
                // Uses UTF-8 safe byte indexing to handle multi-byte characters properly
                if *i + 1 < bound {
                    let byte_index = char_index_to_byte_index(format_str, *i + 1);
                    if let Some((c, offset)) = format_str[byte_index..].scan_char(16) {
                        *i += offset;
                        Token::Byte(c as u8)
                    } else {
                        show_warning!("{}", translate!("stat-warning-unrecognized-escape-x"));
                        Token::Byte(b'x')
                    }
                } else {
                    show_warning!("{}", translate!("stat-warning-incomplete-hex-escape"));
                    Token::Byte(b'x')
                }
            }
            other => {
                show_warning!(
                    "{}",
                    translate!("stat-warning-unrecognized-escape", "escape" => other)
                );
                Token::Byte(other as u8)
            }
        }
    }

    /// Split a format into its tokens, up to a directive stat does not know.
    ///
    /// Returns the tokens parsed before the bad one, so the caller can print
    /// them the way GNU does, and the error that stopped the parse. A format
    /// that ends in a bad directive keeps no trailing newline.
    fn generate_tokens(format_str: &str, use_printf: bool) -> (Vec<Token>, Option<DirectiveError>) {
        let mut tokens = Vec::new();
        let chars = format_str.chars().collect::<Vec<char>>();
        let bound = chars.len();
        let mut i = 0;
        while i < bound {
            match chars.get(i) {
                Some('%') => match Self::handle_percent_case(&chars, &mut i, bound, format_str) {
                    Ok(None) => {}
                    Ok(Some(token)) => {
                        // A directive takes a single byte as its conversion, so
                        // after a multibyte char (always an unknown directive,
                        // printed as `?`) the rest of its bytes are printed as is.
                        let rest = match token {
                            Token::Directive { format, .. } if !format.is_ascii() => {
                                format.encode_utf8(&mut [0; 4]).as_bytes()[1..].to_vec()
                            }
                            _ => Vec::new(),
                        };
                        tokens.push(token);
                        tokens.extend(rest.into_iter().map(Token::Byte));
                    }
                    Err(error) => return (tokens, Some(error)),
                },
                Some('\\') => {
                    if use_printf {
                        tokens.push(Self::handle_escape_sequences(
                            &chars, &mut i, bound, format_str,
                        ));
                    } else {
                        tokens.push(Token::Char('\\'));
                    }
                }
                Some(c) => tokens.push(Token::Char(*c)),
                None => break,
            }
            i += 1;
        }
        (tokens, None)
    }

    fn populate_mount_list() -> UResult<Vec<OsString>> {
        let mut mount_list = read_fs_list()
            .map_err(|e| {
                USimpleError::new(
                    e.code(),
                    StatError::CannotReadFilesystem {
                        error: e.to_string(),
                    }
                    .to_string(),
                )
            })?
            .iter()
            .map(|mi| mi.mount_dir.clone())
            .collect::<Vec<_>>();

        // Reverse sort. The longer comes first.
        mount_list.sort();
        mount_list.reverse();

        Ok(mount_list)
    }

    fn new(matches: &ArgMatches, diag_args: Option<&[OsString]>) -> UResult<Self> {
        #[expect(clippy::unwrap_used, reason = "set as required by clap")]
        let files: Vec<OsString> = matches
            .get_many::<OsString>(options::FILES)
            .map(|v| v.cloned().collect())
            .unwrap();
        let use_printf = matches.contains_id(options::PRINTF);
        let format_option = if use_printf {
            options::PRINTF
        } else {
            options::FORMAT
        };
        // An empty format given by the user is still used instead of the default.
        let user_format = matches.get_one::<String>(format_option).map(String::as_str);
        let format_str = user_format.unwrap_or_default();
        let terse = matches.get_flag(options::TERSE);
        let show_fs = matches.get_flag(options::FILE_SYSTEM);

        // Only the format the user typed can be pointed at; the ones stat
        // builds for itself never fail, and are not on the command line.
        // `--printf` has no short form; `--format` also answers to `-c`.
        let given_option = || {
            OptionValue::with_names(
                format_str,
                if use_printf { None } else { Some('c') },
                Some(format_option),
            )
        };
        // A format stat built itself cannot hold an unknown directive, so an
        // error there is our bug, has nothing to point at, and is raised now.
        let mut format_error = None;
        let default_tokens = if user_format.is_none() {
            let (tokens, error) =
                Self::generate_tokens(&Self::default_format(show_fs, terse, false), use_printf);
            if let Some(error) = error {
                return Err(error.to_error(diag_args, None));
            }
            tokens
        } else {
            let (mut tokens, error) = Self::generate_tokens(format_str, use_printf);
            // `--format` always prints a newline after the output, even when
            // the format already ends with one; `--printf` never adds one.
            if !use_printf && error.is_none() {
                tokens.push(Token::Char('\n'));
            }
            format_error = error;
            tokens
        };
        let (default_dev_tokens, default_dev_error) =
            Self::generate_tokens(&Self::default_format(show_fs, terse, true), use_printf);
        if let Some(error) = default_dev_error {
            return Err(error.to_error(diag_args, None));
        }

        // mount points aren't displayed when showing filesystem information, or
        // whenever the format string does not request the mount point.
        let mount_list_needed = !show_fs
            && default_tokens
                .iter()
                .any(|tok| matches!(tok, Token::Directive { format: 'm', .. }));

        Ok(Self {
            follow: matches.get_flag(options::DEREFERENCE),
            show_fs,
            from_user: user_format.is_some(),
            files,
            mount_list: OnceCell::new(),
            mount_list_needed,
            quoting_style: OnceCell::new(),
            default_tokens,
            default_dev_tokens,
            format_option: format_error.is_some().then(given_option),
            format_error,
            diag_args: diag_args.map(<[OsString]>::to_vec),
            #[cfg(feature = "json")]
            json_records: uucore::json::is_json(matches).then(Default::default),
        })
    }

    fn quoting_style(&self) -> QuotingStyle {
        *self.quoting_style.get_or_init(|| {
            quoting_style_from_env()
                .unwrap_or(QuotingStyle::SHELL_ESCAPE)
                .show_control(true)
        })
    }

    fn find_mount_point<P: AsRef<Path>>(&self, p: P) -> Option<&OsString> {
        if !self.mount_list_needed {
            return None;
        }

        let mount_list = self.mount_list.get_or_init(|| {
            match Self::populate_mount_list() {
                Ok(list) => Some(list),
                Err(e) => {
                    // Show warning like GNU does when mount information cannot be read
                    show_warning!(
                        "{}",
                        translate!("stat-error-cannot-read-filesystem", "error" => e.to_string())
                    );
                    None
                }
            }
        });

        let path = p.as_ref().canonicalize().ok()?;
        mount_list
            .as_ref()?
            .iter()
            .find(|root| path.starts_with(root))
    }

    fn exec(&self) -> UResult<i32> {
        let stdin_is_fifo = rustix::fs::fstat(io::stdin())
            .is_ok_and(|s| rustix::fs::FileType::from_raw_mode(s.st_mode).is_fifo());

        let mut ret = 0;
        for f in &self.files {
            ret |= self.do_stat(f, stdin_is_fifo)?;
        }
        #[cfg(feature = "json")]
        if let Some(records) = &self.json_records {
            uucore::json::print_json(&uucore::json::Value::Array(records.take()))?;
        }
        Ok(ret)
    }

    #[allow(clippy::too_many_arguments)]
    fn process_token_files(
        &self,
        t: &Token,
        meta: &Metadata,
        display_name: &str,
        file: &OsString,
        file_type: FileType,
        follow_symbolic_links: bool,
    ) -> Result<(), i32> {
        match *t {
            Token::Byte(byte) => print_raw_byte(byte),
            Token::Char(c) => io::stdout()
                .write_all(c.to_string().as_bytes())
                .map_err(|_| 1)?,

            Token::Directive {
                flag,
                width,
                precision,
                format,
            } => {
                let output = match format {
                    // access rights in octal
                    'a' => OutputType::UnsignedOct(0o7777 & meta.mode()),
                    // access rights in human readable form
                    'A' => OutputType::Str(display_permissions(meta, true)),
                    // number of blocks allocated (see %B)
                    'b' => OutputType::Unsigned(meta.blocks()),

                    // the size in bytes of each block reported by %b
                    // FIXME: blocksize differs on various platform
                    // See coreutils/gnulib/lib/stat-size.h ST_NBLOCKSIZE // spell-checker:disable-line
                    'B' => OutputType::Unsigned(512),
                    // SELinux security context string
                    'C' => match security_context(file, follow_symbolic_links) {
                        Ok(context) => OutputType::Str(context),
                        Err(error) => {
                            show_error!(
                                "{}",
                                translate!(
                                    "stat-selinux-failed-get-context",
                                    "file" => quote_file_name(
                                        OsStr::new(display_name),
                                        QuotingStyle::SHELL_ESCAPE_ALWAYS
                                    ),
                                    "error" => error
                                )
                            );
                            set_exit_code(1);
                            OutputType::Str("?".to_string())
                        }
                    },
                    // device number in decimal
                    'd' if flag.major => OutputType::Unsigned(major(meta.dev() as _) as u64),
                    'd' if flag.minor => OutputType::Unsigned(minor(meta.dev() as _) as u64),
                    'd' => OutputType::Unsigned(meta.dev()),
                    // device number in hex
                    'D' => OutputType::UnsignedHex(meta.dev()),
                    // raw mode in hex
                    'f' => OutputType::UnsignedHex(meta.mode() as u64),
                    // file type
                    'F' => OutputType::Str(pretty_filetype(meta.mode() as mode_t, meta.len())),
                    // group ID of owner
                    'g' => OutputType::Unsigned(meta.gid() as u64),
                    // group name of owner
                    'G' => {
                        let group_name =
                            entries::gid2grp(meta.gid()).unwrap_or_else(|_| "UNKNOWN".to_owned());
                        OutputType::Str(group_name)
                    }
                    // number of hard links
                    'h' => OutputType::Unsigned(meta.nlink()),
                    // inode number
                    'i' => OutputType::Unsigned(meta.ino()),
                    // mount point
                    'm' => match self.find_mount_point(file) {
                        Some(s) => OutputType::OsStr(s),
                        None => OutputType::Str(String::new()),
                    },
                    // quoted file name
                    'n' if flag.quote => OutputType::Str(quote_file_name(
                        OsStr::new(display_name),
                        self.quoting_style(),
                    )),
                    // file name
                    'n' => OutputType::Str(display_name.to_string()),
                    // quoted file name with dereference if symbolic link
                    'N' => {
                        let file_name = get_quoted_file_name(
                            display_name,
                            file,
                            file_type,
                            self.quoting_style(),
                        )?;
                        OutputType::Str(file_name)
                    }
                    // optimal I/O transfer size hint
                    'o' => OutputType::Unsigned(meta.blksize()),
                    // total size, in bytes
                    's' => OutputType::Unsigned(meta.len()),
                    // major device type in hex, for character/block device special
                    // files
                    't' => OutputType::UnsignedHex(major(meta.rdev() as _) as u64),
                    // minor device type in hex, for character/block device special
                    // files
                    'T' => OutputType::UnsignedHex(minor(meta.rdev() as _) as u64),
                    // user ID of owner
                    'u' => OutputType::Unsigned(meta.uid() as u64),
                    // user name of owner
                    'U' => {
                        let user_name =
                            entries::uid2usr(meta.uid()).unwrap_or_else(|_| "UNKNOWN".to_owned());
                        OutputType::Str(user_name)
                    }

                    // time of file birth, human-readable; - if unknown
                    'w' => OutputType::Str(pretty_time(meta, MetadataTimeField::Birth)),

                    // time of file birth, seconds since Epoch; 0 if unknown
                    'W' => OutputType::Integer(
                        metadata_get_time(meta, MetadataTimeField::Birth)
                            .map_or(0, |x| system_time_to_timestamp(x).0),
                    ),

                    // time of last access, human-readable
                    'x' => OutputType::Str(pretty_time(meta, MetadataTimeField::Access)),
                    // time of last access, seconds since Epoch
                    'X' => {
                        let (sec, nsec) = metadata_get_time(meta, MetadataTimeField::Access)
                            .map_or((0, 0), system_time_to_timestamp);
                        OutputType::Timestamp(sec, nsec)
                    }
                    // time of last data modification, human-readable
                    'y' => OutputType::Str(pretty_time(meta, MetadataTimeField::Modification)),
                    // time of last data modification, seconds since Epoch
                    'Y' => {
                        let (sec, nsec) = metadata_get_time(meta, MetadataTimeField::Modification)
                            .map_or((0, 0), system_time_to_timestamp);
                        OutputType::Timestamp(sec, nsec)
                    }
                    // time of last status change, human-readable
                    'z' => OutputType::Str(pretty_time(meta, MetadataTimeField::Change)),
                    // time of last status change, seconds since Epoch
                    'Z' => {
                        let (sec, nsec) = metadata_get_time(meta, MetadataTimeField::Change)
                            .map_or((0, 0), system_time_to_timestamp);
                        OutputType::Timestamp(sec, nsec)
                    }
                    'R' => OutputType::UnsignedHex(meta.rdev()),
                    'r' if flag.major => OutputType::Unsigned(major(meta.rdev() as _) as u64),
                    'r' if flag.minor => OutputType::Unsigned(minor(meta.rdev() as _) as u64),
                    'r' => OutputType::Unsigned(meta.rdev()),
                    _ => OutputType::Unknown,
                };
                print_it(&output, flag, width, precision);
            }
        }
        Ok(())
    }

    /// Raise a bad directive, now that the tokens before it are printed.
    ///
    /// stdout is flushed first, or the report would land ahead of them.
    fn raise_format_error(&self) -> UResult<()> {
        match &self.format_error {
            None => Ok(()),
            Some(error) => {
                io::stdout().flush()?;
                Err(error.to_error(self.diag_args.as_deref(), self.format_option.as_ref()))
            }
        }
    }

    fn do_stat(&self, file: &OsStr, stdin_is_fifo: bool) -> UResult<i32> {
        let display_name = file.to_string_lossy();
        let quoted_name = || quote_file_name(file, QuotingStyle::SHELL_ESCAPE_ALWAYS);
        let file = if cfg!(unix) && display_name == "-" {
            if self.show_fs {
                show_error!("{}", StatError::StdinFilesystemMode);
                return Ok(1);
            }
            if let Ok(p) = Path::new("/dev/stdin").canonicalize() {
                p.into_os_string()
            } else {
                OsString::from("/dev/stdin")
            }
        } else {
            OsString::from(file)
        };
        if self.show_fs {
            match statfs(&file) {
                Ok(meta) => {
                    let tokens = &self.default_tokens;

                    // Usage
                    for t in tokens {
                        process_token_filesystem(t, &meta, &display_name, |name| {
                            quote_file_name(OsStr::new(name), self.quoting_style())
                        });
                    }
                    self.raise_format_error()?;
                }
                Err(error) => {
                    show_error!(
                        "{}",
                        StatError::CannotReadFilesystemInfo {
                            file: quoted_name(),
                            error
                        }
                    );
                    return Ok(1);
                }
            }
        } else {
            let follow_symbolic_links = self.follow || stdin_is_fifo && display_name == "-";
            let result = get_metadata(&file, follow_symbolic_links);
            match result {
                Ok(meta) => {
                    #[cfg(feature = "json")]
                    if let Some(records) = &self.json_records {
                        records
                            .borrow_mut()
                            .push(json::file_record(&display_name, &file, &meta));
                        return Ok(0);
                    }
                    let file_type = meta.file_type();
                    let tokens = if self.from_user
                        || !(file_type.is_char_device() || file_type.is_block_device())
                    {
                        &self.default_tokens
                    } else {
                        &self.default_dev_tokens
                    };

                    for t in tokens {
                        if let Err(code) = self.process_token_files(
                            t,
                            &meta,
                            &display_name,
                            &file,
                            file_type,
                            follow_symbolic_links,
                        ) {
                            return Ok(code);
                        }
                    }
                    self.raise_format_error()?;
                }
                Err(e) => {
                    show_error!(
                        "{}",
                        StatError::CannotStatx {
                            file: quoted_name(),
                            error: strip_errno(&e)
                        }
                    );
                    return Ok(1);
                }
            }
        }
        Ok(0)
    }

    fn default_format(show_fs: bool, terse: bool, show_dev_type: bool) -> String {
        // SELinux related format is *ignored*

        if show_fs {
            if terse {
                "%Qn %i %l %t %s %S %b %f %a %c %d\n".into()
            } else {
                format!(
                    "  {}: %Qn\n    {}: %-8i {}: %-7l {}: %T\n{}: %-10s \
                         {} {}: %S\n{}: {}: %-10b \
                         {}: %-10f {}: %a\n{}: {}: %-10c {}: %d\n",
                    translate!("stat-word-file"),
                    translate!("stat-word-id"),
                    translate!("stat-word-namelen"),
                    translate!("stat-word-type"),
                    translate!("stat-word-block-size-capitalized"),
                    translate!("stat-word-fundamental"),
                    translate!("stat-word-block-size"),
                    translate!("stat-word-blocks"),
                    translate!("stat-word-total"),
                    translate!("stat-word-free"),
                    translate!("stat-word-available"),
                    translate!("stat-word-inodes"),
                    translate!("stat-word-total"),
                    translate!("stat-word-free")
                )
            }
        } else if terse {
            "%Qn %s %b %f %u %g %D %i %h %t %T %X %Y %Z %W %o\n".into()
        } else {
            let device_line = if show_dev_type {
                format!(
                    "{}: %Hd,%Ld\t{}: %-10i  {}: %-5h {}: %t,%T\n",
                    translate!("stat-word-device"),
                    translate!("stat-word-inode"),
                    translate!("stat-word-links"),
                    translate!("stat-word-device-type")
                )
            } else {
                format!(
                    "{}: %Hd,%Ld\t{}: %-10i  {}: %h\n",
                    translate!("stat-word-device"),
                    translate!("stat-word-inode"),
                    translate!("stat-word-links")
                )
            };

            format!(
                "  {}: %N\n  {}: %-10s\t{}: %-10b {} {}: %-6o %F\n{device_line}{}: (%04a/%10.10A)  {}: (%5u/%8U)   {}: (%5g/%8G)\n{}: %x\n{}: %y\n{}: %z\n {}: %w\n",
                translate!("stat-word-file"),
                translate!("stat-word-size"),
                translate!("stat-word-blocks"),
                translate!("stat-word-io"),
                translate!("stat-word-block"),
                translate!("stat-word-access"),
                translate!("stat-word-uid"),
                translate!("stat-word-gid"),
                translate!("stat-word-access"),
                translate!("stat-word-modify"),
                translate!("stat-word-change"),
                translate!("stat-word-birth")
            )
        }
    }
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    // The command line is kept for the caret in format diagnostics, which
    // needs the format as typed.
    let (matches, diag_args) = uucore::clap_localization::handle_clap_result_with_diagnostics(
        uu_app(),
        args.collect(),
        1,
    )?;

    let stater = Stater::new(&matches, diag_args.as_deref())?;
    let exit_status = stater.exec()?;
    if exit_status == 0 {
        Ok(())
    } else {
        Err(exit_status.into())
    }
}

pub fn uu_app() -> Command {
    let cmd = Command::new("stat")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("stat"))
        .about(translate!("stat-about"))
        .after_help(translate!("stat-after-help"))
        .override_usage(format_usage(&translate!("stat-usage")))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::DEREFERENCE)
                .short('L')
                .long(options::DEREFERENCE)
                .help(translate!("stat-help-dereference"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FILE_SYSTEM)
                .short('f')
                .long(options::FILE_SYSTEM)
                .help(translate!("stat-help-file-system"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::TERSE)
                .short('t')
                .long(options::TERSE)
                .help(translate!("stat-help-terse"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FORMAT)
                .short('c')
                .long(options::FORMAT)
                .help(translate!("stat-help-format"))
                .value_name("FORMAT")
                .allow_hyphen_values(true)
                .overrides_with(options::PRINTF),
        )
        .arg(
            Arg::new(options::PRINTF)
                .long(options::PRINTF)
                .value_name("FORMAT")
                .allow_hyphen_values(true)
                .overrides_with(options::FORMAT)
                .help(translate!("stat-help-printf")),
        )
        .arg(
            Arg::new(options::FILES)
                .action(ArgAction::Append)
                .value_parser(ValueParser::os_string())
                .required(true)
                .value_hint(clap::ValueHint::FilePath),
        );
    #[cfg(feature = "json")]
    // The JSON has the fields of the default output, which a custom format
    // or the file system information do not have.
    let cmd = cmd.arg(
        uucore::json::output_format_arg(translate!("stat-help-output-format"))
            .conflicts_with_all([options::FORMAT, options::PRINTF, options::FILE_SYSTEM]),
    );
    cmd
}

const PRETTY_DATETIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S.%N %z";

fn pretty_time(meta: &Metadata, md_time_field: MetadataTimeField) -> String {
    if let Some(time) = metadata_get_time(meta, md_time_field) {
        let mut tmp = Vec::new();
        if format_system_time(
            &mut tmp,
            time,
            PRETTY_DATETIME_FORMAT,
            FormatSystemTimeFallback::Float,
        )
        .is_ok()
        {
            return String::from_utf8(tmp).unwrap();
        }
    }
    "-".to_string()
}

#[cfg(test)]
mod tests {
    use crate::{quote_file_name, write_padded_bytes, write_padding};
    use std::ffi::OsStr;
    use uucore::quoting_style::QuotingStyle;

    use super::{Flags, Precision, ScanUtil, Stater, Token, format_timestamp, group_num};

    #[test]
    fn test_scanners() {
        assert_eq!(Some((Some(51), 2)), "51zxc".scan_int());
        assert_eq!(Some((Some(2_147_483_647), 10)), "2147483647zxc".scan_int());
        assert_eq!(Some((None, 10)), "2147483648zxc".scan_int());
        assert_eq!(None, "+192zxc".scan_int());
        assert_eq!(None, "z192zxc".scan_int());

        assert_eq!(Some(('a', 3)), "141zxc".scan_char(8));
        assert_eq!(Some(('\n', 2)), "12qzxc".scan_char(8)); // spell-checker:disable-line
        assert_eq!(Some(('\r', 1)), "dqzxc".scan_char(16)); // spell-checker:disable-line
        assert_eq!(None, "z2qzxc".scan_char(8)); // spell-checker:disable-line
    }

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn test_group_num() {
        assert_eq!("12,379,821,234", group_num("12379821234"));
        assert_eq!("21,234", group_num("21234"));
        assert_eq!("821,234", group_num("821234"));
        assert_eq!("1,821,234", group_num("1821234"));
        assert_eq!("1,234", group_num("1234"));
        assert_eq!("234", group_num("234"));
        assert_eq!("24", group_num("24"));
        assert_eq!("4", group_num("4"));
        assert_eq!("", group_num(""));
        assert_eq!("-5", group_num("-5"));
        assert_eq!("-1,234", group_num("-1234"));
    }

    #[test]
    #[should_panic]
    fn test_group_num_panic_if_invalid_numeric_characters() {
        group_num("³³³³³");
    }

    #[test]
    fn normal_format() {
        let s = "%'010.2ac%-#5.w\n";
        let expected = vec![
            Token::Directive {
                flag: Flags {
                    group: true,
                    zero: true,
                    ..Default::default()
                },
                width: 10,
                precision: Precision::Number(2),
                format: 'a',
            },
            Token::Char('c'),
            Token::Directive {
                flag: Flags {
                    left: true,
                    alter: true,
                    ..Default::default()
                },
                width: 5,
                precision: Precision::NoNumber,
                format: 'w',
            },
            Token::Char('\n'),
        ];
        let (tokens, error) = Stater::generate_tokens(s, false);
        assert!(error.is_none());
        assert_eq!(&expected, &tokens);
    }

    #[test]
    fn printf_format() {
        let s = r#"%-# 15a\t\r\"\\\a\b\x1B\f\x0B%+020.-23w\x12\167\132\112\n"#;
        let expected = vec![
            Token::Directive {
                flag: Flags {
                    left: true,
                    alter: true,
                    space: true,
                    ..Default::default()
                },
                width: 15,
                precision: Precision::NotSpecified,
                format: 'a',
            },
            Token::Byte(b'\t'),
            Token::Byte(b'\r'),
            Token::Byte(b'"'),
            Token::Byte(b'\\'),
            Token::Byte(b'\x07'),
            Token::Byte(b'\x08'),
            Token::Byte(b'\x1B'),
            Token::Byte(b'\x0C'),
            Token::Byte(b'\x0B'),
            Token::Directive {
                flag: Flags {
                    sign: true,
                    zero: true,
                    ..Default::default()
                },
                width: 20,
                precision: Precision::NoNumber,
                format: '-',
            },
            Token::Char('2'),
            Token::Char('3'),
            Token::Char('w'),
            Token::Byte(b'\x12'),
            Token::Byte(b'w'),
            Token::Byte(b'Z'),
            Token::Byte(b'J'),
            Token::Byte(b'\n'),
        ];
        let (tokens, error) = Stater::generate_tokens(s, true);
        assert!(error.is_none());
        assert_eq!(&expected, &tokens);
    }

    #[test]
    fn test_format_timestamp() {
        let cases = [
            (Precision::NotSpecified, "123"),
            (Precision::NoNumber, "123.456000000"),
            (Precision::Number(0), "123"),
            (Precision::Number(1), "123.4"),
            (Precision::Number(2), "123.45"),
            (Precision::Number(3), "123.456"),
            (Precision::Number(4), "123.4560"),
            (Precision::Number(5), "123.45600"),
        ];
        for (precision, expected) in cases {
            assert_eq!(format_timestamp(123, 456_000_000, precision), expected);
        }

        let zero_nanoseconds_cases = [
            (Precision::NotSpecified, "123"),
            (Precision::NoNumber, "123.000000000"),
            (Precision::Number(9), "123.000000000"),
        ];
        for (precision, expected) in zero_nanoseconds_cases {
            assert_eq!(format_timestamp(123, 0, precision), expected);
        }

        let pre_epoch_cases = [
            (Precision::NotSpecified, "-1"),
            (Precision::NoNumber, "-0.876543211"),
            (Precision::Number(0), "-1"),
            (Precision::Number(1), "-0.8"),
            (Precision::Number(3), "-0.876"),
            (Precision::Number(9), "-0.876543211"),
            (Precision::Number(10), "-0.8765432110"),
        ];
        for (precision, expected) in pre_epoch_cases {
            assert_eq!(format_timestamp(-1, 123_456_789, precision), expected);
        }
    }

    #[test]
    fn test_format_timestamp_negative_fraction_truncation() {
        for (seconds, nanoseconds, precision, expected) in [
            (-3, 765_432_109, Precision::NotSpecified, "-3"),
            (-3, 765_432_109, Precision::Number(0), "-3"),
            (-3, 765_432_109, Precision::Number(2), "-2.23"),
            (-3, 765_432_109, Precision::Number(6), "-2.234567"),
            (-1, 999_999_999, Precision::Number(1), "-0.0"),
            (-1, 999_999_999, Precision::Number(3), "-0.000"),
            (-1, 999_999_999, Precision::Number(9), "-0.000000001"),
            (-1, 999_999_999, Precision::Number(10), "-0.0000000010"),
            (-3, 0, Precision::Number(3), "-3.000"),
        ] {
            assert_eq!(format_timestamp(seconds, nanoseconds, precision), expected);
        }
    }

    #[test]
    fn test_write_padded_bytes() {
        // testing non-utf8 with normal settings
        let mut buffer = Vec::new();
        let bytes = b"\x80\xFF\x80";
        write_padded_bytes(&mut buffer, bytes, false, 3, Precision::NotSpecified).unwrap();
        assert_eq!(&buffer, b"\x80\xFF\x80");

        // testing left padding
        let mut buffer = Vec::new();
        let bytes = b"\x80\xFF\x80";
        write_padded_bytes(&mut buffer, bytes, false, 5, Precision::NotSpecified).unwrap();
        assert_eq!(&buffer, b"  \x80\xFF\x80");

        // testing right padding
        let mut buffer = Vec::new();
        let bytes = b"\x80\xFF\x80";
        write_padded_bytes(&mut buffer, bytes, true, 5, Precision::NotSpecified).unwrap();
        assert_eq!(&buffer, b"\x80\xFF\x80  ");
    }

    #[test]
    fn test_print_padding() {
        let mut buffer = Vec::new();
        write_padding(&mut buffer, 5).unwrap();
        assert_eq!(&buffer, b"     ");
    }

    #[test]
    fn test_quote_file_name() {
        let file_name = "nice' file";
        assert_eq!(
            quote_file_name(OsStr::new(file_name), QuotingStyle::SHELL_ESCAPE_ALWAYS),
            "\"nice' file\""
        );

        let file_name = "nice\" file";
        assert_eq!(
            quote_file_name(OsStr::new(file_name), QuotingStyle::SHELL_ESCAPE_ALWAYS),
            "\'nice\" file\'"
        );
    }
}
