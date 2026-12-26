// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use clap::builder::TypedValueParser;
use clap::{Arg, ArgAction, Command};
use fancy_regex::{Regex, RegexBuilder};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write, stdout};
use std::num::{IntErrorKind, ParseIntError};
use std::path::Path;
use std::str::FromStr;
use uucore::error::{FromIo, UResult, USimpleError};
use uucore::i18n::{UEncoding, get_locale_encoding};
use uucore::{format_usage, quoting_style::locale_aware_shell_escape, show, translate};

mod helper;

// Settings store options used by nl to produce its output.
pub struct Settings {
    // The variables corresponding to the options -h, -b, and -f.
    header_numbering: NumberingStyle,
    body_numbering: NumberingStyle,
    footer_numbering: NumberingStyle,
    // The variable corresponding to -d
    section_delimiter: OsString,
    // The variables corresponding to the options -v, -i, -l, -w.
    starting_line_number: i64,
    line_increment: i64,
    join_blank_lines: u64,
    number_width: usize, // Used with String::from_char, hence usize.
    // The format of the number and the (default value for)
    // renumbering each page.
    number_format: NumberFormat,
    renumber: bool,
    // The string appended to each line number output.
    number_separator: OsString,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            header_numbering: NumberingStyle::None,
            body_numbering: NumberingStyle::NonEmpty,
            footer_numbering: NumberingStyle::None,
            section_delimiter: OsString::from("\\:"),
            starting_line_number: 1,
            line_increment: 1,
            join_blank_lines: 1,
            number_width: 6,
            number_format: NumberFormat::Right,
            renumber: true,
            number_separator: OsString::from("\t"),
        }
    }
}

struct Stats {
    line_number: Option<i64>,
    consecutive_empty_lines: u64,
    // Kept across files: nl treats all its inputs as one document.
    section: SectionDelimiter,
}

impl Stats {
    fn new(starting_line_number: i64) -> Self {
        Self {
            line_number: Some(starting_line_number),
            consecutive_empty_lines: 0,
            section: SectionDelimiter::Body,
        }
    }
}

// NumberingStyle stores which lines are to be numbered.
// The possible options are:
// 1. Number all lines
// 2. Number only nonempty lines
// 3. Don't number any lines at all
// 4. Number all lines that match a basic regular expression.
#[derive(Debug, Clone)]
enum NumberingStyle {
    All,
    NonEmpty,
    None,
    Regex {
        regex: Box<Regex>,
        encoding: UEncoding,
    },
}

impl FromStr for NumberingStyle {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "a" => Ok(Self::All),
            "t" => Ok(Self::NonEmpty),
            "n" => Ok(Self::None),
            _ if s.starts_with('p') => {
                let encoding = get_locale_encoding();
                let pattern = uucore::bre_regex::pattern_to_str(&s.as_bytes()[1..], encoding);
                let pattern = uucore::bre_regex::transpile(&pattern)
                    .map_err(|_| translate!("nl-error-invalid-regex"))?;
                let regex = RegexBuilder::new(&pattern)
                    .oniguruma_mode(true)
                    .leftmost_longest(true)
                    .build()
                    .map_err(|_| translate!("nl-error-invalid-regex"))?;
                Ok(Self::Regex {
                    regex: Box::new(regex),
                    encoding,
                })
            }
            _ => Err(translate!("nl-error-invalid-numbering-style", "style" => s)),
        }
    }
}

// NumberFormat specifies how line numbers are output within their allocated
// space. They are justified to the left or right, in the latter case with
// the option of having all unused space to its left turned into leading zeroes.
#[derive(Default)]
enum NumberFormat {
    Left,
    #[default]
    Right,
    RightZero,
}

impl<T: AsRef<str>> From<T> for NumberFormat {
    fn from(s: T) -> Self {
        match s.as_ref() {
            "ln" => Self::Left,
            "rn" => Self::Right,
            "rz" => Self::RightZero,
            _ => unreachable!("Should have been caught by clap"),
        }
    }
}

impl NumberFormat {
    /// Turns a line number into a `String` with at least `min_width` chars,
    /// formatted according to the `NumberFormat`s variant.
    fn format_to<W: Write>(&self, writer: &mut W, number: i64, min_width: usize) -> io::Result<()> {
        let mut buffer = itoa::Buffer::new();

        match self {
            Self::Left => {
                let num = buffer.format(number);
                writer.write_all(num.as_bytes())?;
                for _ in num.len()..min_width {
                    writer.write_all(b" ")?;
                }
            }
            Self::Right => {
                let num = buffer.format(number);
                for _ in num.len()..min_width {
                    writer.write_all(b" ")?;
                }
                writer.write_all(num.as_bytes())?;
            }
            Self::RightZero if number < 0 => {
                writer.write_all(b"-")?;
                let num = buffer.format(number.unsigned_abs());
                for _ in num.len()..min_width.saturating_sub(1) {
                    writer.write_all(b"0")?;
                }
                writer.write_all(num.as_bytes())?;
            }
            Self::RightZero => {
                let num = buffer.format(number);
                for _ in num.len()..min_width {
                    writer.write_all(b"0")?;
                }
                writer.write_all(num.as_bytes())?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum SectionDelimiter {
    Header,
    Body,
    Footer,
}

impl SectionDelimiter {
    /// A valid section delimiter contains the pattern one to three times,
    /// and nothing else. With an empty pattern, an empty line is a header.
    fn parse(bytes: &[u8], pattern: &OsStr) -> Option<Self> {
        let pattern = pattern.as_encoded_bytes();

        if pattern.is_empty() {
            return bytes.is_empty().then_some(Self::Header);
        }

        if bytes.is_empty() || !bytes.len().is_multiple_of(pattern.len()) {
            return None;
        }

        let count = bytes.len() / pattern.len();
        if !(1..=3).contains(&count) {
            return None;
        }

        if bytes
            .chunks_exact(pattern.len())
            .all(|chunk| chunk == pattern)
        {
            match count {
                1 => Some(Self::Footer),
                2 => Some(Self::Body),
                3 => Some(Self::Header),
                _ => unreachable!(),
            }
        } else {
            None
        }
    }
}

pub mod options {
    pub const HELP: &str = "help";
    pub const FILE: &str = "file";
    pub const BODY_NUMBERING: &str = "body-numbering";
    pub const SECTION_DELIMITER: &str = "section-delimiter";
    pub const FOOTER_NUMBERING: &str = "footer-numbering";
    pub const HEADER_NUMBERING: &str = "header-numbering";
    pub const LINE_INCREMENT: &str = "line-increment";
    pub const JOIN_BLANK_LINES: &str = "join-blank-lines";
    pub const NUMBER_FORMAT: &str = "number-format";
    pub const NO_RENUMBER: &str = "no-renumber";
    pub const NUMBER_SEPARATOR: &str = "number-separator";
    pub const STARTING_LINE_NUMBER: &str = "starting-line-number";
    pub const NUMBER_WIDTH: &str = "number-width";
}

/// Whitespace allowed before a numeric option value, as `strtol` skips it.
const LEADING_WHITESPACE: [char; 6] = [' ', '\t', '\n', '\r', '\x0B', '\x0C'];

/// Parses the value of `-v` and `-i`.
fn parse_line_number(s: &str) -> Result<i64, ParseIntError> {
    s.trim_start_matches(LEADING_WHITESPACE).parse()
}

/// Parses the value of `-l`. A number too large for `u64` saturates instead of
/// being rejected: it only sets how many blank lines make up one numbered line.
fn parse_join_blank_lines(s: &str) -> Result<u64, ParseIntError> {
    let s = s.trim_start_matches(LEADING_WHITESPACE);
    s.parse::<u64>().or_else(|e| {
        // `parse` reports an overflow without looking at the rest of the
        // value, so only saturate when all of it is digits.
        let all_digits = s
            .strip_prefix('+')
            .unwrap_or(s)
            .bytes()
            .all(|b| b.is_ascii_digit());
        if *e.kind() == IntErrorKind::PosOverflow && all_digits {
            Ok(u64::MAX)
        } else {
            Err(e)
        }
    })
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let mut settings = Settings::default();

    helper::parse_options(&mut settings, &matches);

    let files: Vec<OsString> = match matches.get_many::<OsString>(options::FILE) {
        Some(v) => v.cloned().collect(),
        None => vec![OsString::from("-")],
    };

    let mut stats = Stats::new(settings.starting_line_number);

    for file in &files {
        if file == "-" {
            // std::io::Stdin treats a write-only descriptor as EOF.
            #[cfg(not(windows))]
            let input = uucore::io::StdinRaw::new();
            #[cfg(windows)]
            let input = io::stdin().lock();
            nl(input, file, &mut stats, &settings)?;
        } else {
            match open_input(Path::new(file)) {
                Ok(input) => nl(input, file, &mut stats, &settings)?,
                Err(err) => show!(err.map_err_context(|| locale_aware_shell_escape(file))),
            }
        }
    }

    Ok(())
}

fn open_input(name: &Path) -> io::Result<File> {
    let file = File::open(name);
    #[cfg(windows)]
    if let Err(e) = &file
        && e.kind() == io::ErrorKind::PermissionDenied
        && name.is_dir()
    {
        return Err(io::Error::other(translate!("error-is-a-directory-text")));
    }
    // Linux, Apple platforms and OpenBSD report EISDIR on the normal read path.
    #[cfg(not(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "openbsd"
    )))]
    if let Ok(mut dir) = file.as_ref()
        && dir.metadata().is_ok_and(|m| m.is_dir())
    {
        // A filesystem may allow reading directory entries. Discard them, but
        // preserve a read failure such as EIO.
        use io::ErrorKind;
        match dir.read_exact(&mut [0]) {
            Ok(()) => {}
            Err(e) if matches!(e.kind(), ErrorKind::IsADirectory | ErrorKind::UnexpectedEof) => {}
            // WASI Preview 1 reports EBADF for an opened directory.
            #[cfg(all(target_os = "wasi", target_env = "p1"))]
            Err(e) if e.raw_os_error() == Some(uucore::libc::EBADF) => {}
            Err(e) => return Err(e),
        }
        return Err(io::Error::other(translate!("error-is-a-directory-text")));
    }
    file
}

pub fn uu_app() -> Command {
    Command::new("nl")
        .about(translate!("nl-about"))
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .override_usage(format_usage(&translate!("nl-usage")))
        .after_help(translate!("nl-after-help"))
        .infer_long_args(true)
        .disable_help_flag(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::HELP)
                .long(options::HELP)
                .help(translate!("nl-help-help"))
                .action(ArgAction::Help),
        )
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .action(ArgAction::Append)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::BODY_NUMBERING)
                .short('b')
                .long(options::BODY_NUMBERING)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-body-numbering"))
                .value_parser(|s: &str| NumberingStyle::from_str(s))
                .value_name("STYLE"),
        )
        .arg(
            Arg::new(options::SECTION_DELIMITER)
                .short('d')
                .long(options::SECTION_DELIMITER)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-section-delimiter"))
                .value_parser(clap::value_parser!(OsString))
                .value_name("CC"),
        )
        .arg(
            Arg::new(options::FOOTER_NUMBERING)
                .short('f')
                .long(options::FOOTER_NUMBERING)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-footer-numbering"))
                .value_parser(|s: &str| NumberingStyle::from_str(s))
                .value_name("STYLE"),
        )
        .arg(
            Arg::new(options::HEADER_NUMBERING)
                .short('h')
                .long(options::HEADER_NUMBERING)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-header-numbering"))
                .value_parser(|s: &str| NumberingStyle::from_str(s))
                .value_name("STYLE"),
        )
        .arg(
            Arg::new(options::LINE_INCREMENT)
                .short('i')
                .long(options::LINE_INCREMENT)
                .help(translate!("nl-help-line-increment"))
                .value_name("NUMBER")
                .allow_hyphen_values(true)
                .value_parser(parse_line_number),
        )
        .arg(
            Arg::new(options::JOIN_BLANK_LINES)
                .short('l')
                .long(options::JOIN_BLANK_LINES)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-join-blank-lines"))
                .value_name("NUMBER")
                .value_parser(parse_join_blank_lines),
        )
        .arg(
            Arg::new(options::NUMBER_FORMAT)
                .short('n')
                .long(options::NUMBER_FORMAT)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-number-format"))
                .value_name("FORMAT")
                .value_parser(["ln", "rn", "rz"]),
        )
        .arg(
            Arg::new(options::NO_RENUMBER)
                .short('p')
                .long(options::NO_RENUMBER)
                .help(translate!("nl-help-no-renumber"))
                .action(ArgAction::SetFalse),
        )
        .arg(
            Arg::new(options::NUMBER_SEPARATOR)
                .short('s')
                .long(options::NUMBER_SEPARATOR)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-number-separator"))
                .value_parser(clap::value_parser!(OsString))
                .value_name("STRING"),
        )
        .arg(
            Arg::new(options::STARTING_LINE_NUMBER)
                .short('v')
                .long(options::STARTING_LINE_NUMBER)
                .help(translate!("nl-help-starting-line-number"))
                .value_name("NUMBER")
                .allow_hyphen_values(true)
                .value_parser(parse_line_number),
        )
        .arg(
            Arg::new(options::NUMBER_WIDTH)
                .short('w')
                .long(options::NUMBER_WIDTH)
                .allow_hyphen_values(true)
                .help(translate!("nl-help-number-width"))
                .value_name("NUMBER")
                .value_parser(NumberWidthParser),
        )
}

/// Parses the value of `-w`, keeping clap's range check and messages.
#[derive(Clone)]
struct NumberWidthParser;

impl TypedValueParser for NumberWidthParser {
    type Value = u64;

    fn parse_ref(
        &self,
        cmd: &Command,
        arg: Option<&Arg>,
        value: &OsStr,
    ) -> Result<Self::Value, clap::Error> {
        // An all-whitespace value is passed on as it is, to be reported as given.
        let value = value
            .to_str()
            .map(|s| s.trim_start_matches(LEADING_WHITESPACE))
            .filter(|s| !s.is_empty())
            .map_or(value, OsStr::new);
        clap::value_parser!(u64)
            .range(1..=(i32::MAX as u64))
            .parse_ref(cmd, arg, value)
    }
}

/// Helper to write: prefix bytes + line bytes + newline
fn write_line(writer: &mut impl Write, line: &[u8]) -> io::Result<()> {
    writer.write_all(line)?;
    writeln!(writer)
}

/// `nl` implements the main functionality for an individual buffer.
fn nl(input: impl Read, name: &OsStr, stats: &mut Stats, settings: &Settings) -> UResult<()> {
    let mut reader = BufReader::new(input);
    let mut writer = BufWriter::new(stdout());
    let mut line = Vec::new();
    // Written before every unnumbered line. Capped to avoid OOM on 32-bit targets
    // when -w i32::MAX is passed (allocating 2 GiB would panic).
    let blank_width = settings.number_width + settings.number_separator.as_encoded_bytes().len();
    let space_buf = vec![b' '; blank_width.min(4096)];

    loop {
        line.clear();
        // reads up to and including b'\n'; returns 0 on EOF
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(bytes_read) => bytes_read,
            Err(err) => {
                show!(err.map_err_context(|| locale_aware_shell_escape(name)));
                break;
            }
        };

        let _ = line.pop_if(|byte| *byte == b'\n');

        if let Some(section) = SectionDelimiter::parse(&line, &settings.section_delimiter) {
            stats.section = section;
            if settings.renumber {
                stats.line_number = Some(settings.starting_line_number);
            }
            writeln!(writer).map_err_context(|| translate!("nl-error-could-not-write"))?;
        } else {
            let current_numbering_style = match stats.section {
                SectionDelimiter::Header => &settings.header_numbering,
                SectionDelimiter::Body => &settings.body_numbering,
                SectionDelimiter::Footer => &settings.footer_numbering,
            };

            if let NumberingStyle::All = current_numbering_style {
                if line.is_empty() {
                    stats.consecutive_empty_lines += 1;
                } else {
                    stats.consecutive_empty_lines = 0;
                }
            }

            let is_line_numbered = match current_numbering_style {
                // consider $join_blank_lines consecutive empty lines to be one logical line
                // for numbering, and only number the last one
                NumberingStyle::All
                    if line.is_empty()
                        && settings.join_blank_lines > 0
                        && !stats
                            .consecutive_empty_lines
                            .is_multiple_of(settings.join_blank_lines) =>
                {
                    false
                }
                NumberingStyle::All => true,
                NumberingStyle::NonEmpty => !line.is_empty(),
                NumberingStyle::None => false,
                NumberingStyle::Regex { regex, encoding } => {
                    let line = uucore::bre_regex::input_to_str(&line, *encoding);
                    regex.is_match(line.as_ref()).map_err(|error| {
                        USimpleError::new(1, translate!("nl-error-regex-match", "error" => error))
                    })?
                }
            };

            if is_line_numbered {
                let line_number = stats.line_number.ok_or_else(|| {
                    USimpleError::new(1, translate!("nl-error-line-number-overflow"))
                })?;
                settings
                    .number_format
                    .format_to(&mut writer, line_number, settings.number_width)
                    .map_err_context(|| translate!("nl-error-could-not-write"))?;
                writer
                    .write_all(settings.number_separator.as_encoded_bytes())
                    .map_err_context(|| translate!("nl-error-could-not-write"))?;
                stats.line_number = line_number.checked_add(settings.line_increment);
            } else {
                let mut remaining = blank_width;
                while remaining > 0 {
                    let chunk = remaining.min(space_buf.len());
                    writer
                        .write_all(&space_buf[..chunk])
                        .map_err_context(|| translate!("nl-error-could-not-write"))?;
                    remaining -= chunk;
                }
            }
            write_line(&mut writer, &line)
                .map_err_context(|| translate!("nl-error-could-not-write"))?;
        }
    }
    writer
        .flush()
        .map_err_context(|| translate!("nl-error-could-not-write"))?;
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_format() {
        let helper = |fmt: NumberFormat, num: i64, width: usize| -> String {
            let mut buf = Vec::new();
            fmt.format_to(&mut buf, num, width).unwrap();
            String::from_utf8(buf).unwrap()
        };

        assert_eq!(helper(NumberFormat::Left, 12, 1), "12");
        assert_eq!(helper(NumberFormat::Left, -12, 1), "-12");
        assert_eq!(helper(NumberFormat::Left, 12, 4), "12  ");
        assert_eq!(helper(NumberFormat::Left, -12, 4), "-12 ");

        assert_eq!(helper(NumberFormat::Right, 12, 1), "12");
        assert_eq!(helper(NumberFormat::Right, -12, 1), "-12");
        assert_eq!(helper(NumberFormat::Right, 12, 4), "  12");
        assert_eq!(helper(NumberFormat::Right, -12, 4), " -12");

        assert_eq!(helper(NumberFormat::RightZero, 12, 1), "12");
        assert_eq!(helper(NumberFormat::RightZero, -12, 1), "-12");
        assert_eq!(helper(NumberFormat::RightZero, 12, 4), "0012");
        assert_eq!(helper(NumberFormat::RightZero, -12, 4), "-012");
    }
}
