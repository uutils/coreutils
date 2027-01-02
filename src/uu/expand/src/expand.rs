// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) ctype cwidth iflag nbytes nspaces nums tspaces Preprocess

use clap::{Arg, ArgAction, ArgMatches, Command};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write, stdin, stdout};
use std::num::IntErrorKind;
use std::path::Path;
use std::str::from_utf8;
use uucore::char_width::char_width_at;
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, UResult, set_exit_code};
use uucore::io::InputReader;
use uucore::quoting_style::locale_aware_shell_escape;
use uucore::{format_usage, show, translate};

pub mod options {
    pub static TABS: &str = "tabs";
    pub static INITIAL: &str = "initial";
    pub static NO_UTF8: &str = "no-utf8";
    pub static FILES: &str = "FILES";
}

static DEFAULT_TABSTOP: usize = 8;

/// Characters that separate the values of a tab stop list.
const TAB_STOP_SEPARATORS: [char; 3] = [' ', '\t', ','];

/// The mode to use when replacing tabs beyond the last one specified in
/// the `--tabs` argument.
#[derive(Clone, Copy, PartialEq)]
enum RemainingMode {
    None,
    Slash,
    Plus,
}

/// Decide whether the character is either a digit or a comma.
fn is_digit_or_comma(c: char) -> bool {
    c.is_ascii_digit() || c == ','
}

/// Errors that can occur when parsing a `--tabs` argument.
#[derive(Debug, thiserror::Error)]
enum ParseError {
    #[error("{}", translate!("expand-error-invalid-character", "char" => .0.quote()))]
    InvalidCharacter(String),
    #[error("{}", translate!("expand-error-specifier-not-at-start", "specifier" => .0.quote(), "number" => .1.quote()))]
    SpecifierNotAtStartOfNumber(String, String),
    #[error("{}", translate!("expand-error-specifier-only-allowed-with-last", "specifier" => .0.quote()))]
    SpecifierOnlyAllowedWithLastValue(String),
    #[error("{}", translate!("expand-error-tab-size-cannot-be-zero"))]
    TabSizeCannotBeZero,
    #[error("{}", translate!("expand-error-specifiers-mutually-exclusive"))]
    SpecifiersMutuallyExclusive,
    #[error("{}", translate!("expand-error-tab-size-too-large", "size" => .0.quote()))]
    TabSizeTooLarge(String),
    #[error("{}", translate!("expand-error-tab-sizes-must-be-ascending"))]
    TabSizesMustBeAscending,
}

impl UError for ParseError {}

/// Parse a list of tabstops from a `--tabs` argument.
///
/// This function returns both the vector of numbers appearing in the
/// space-, tab-, or comma-separated list, and also an optional mode, specified
/// by either a "/" or a "+" character appearing before the final number
/// in the list. This mode defines the strategy to use for computing the
/// number of spaces to use for columns beyond the end of the tab stop
/// list specified here.
fn tabstops_parse(s: &str) -> Result<(RemainingMode, Vec<usize>), ParseError> {
    // Leading spaces, tabs, and commas are ignored.
    let s = s.trim_start_matches(TAB_STOP_SEPARATORS);

    // If there were only spaces, tabs, and commas in the string, just use the
    // default tabstops.
    if s.is_empty() {
        return Ok((RemainingMode::None, vec![DEFAULT_TABSTOP]));
    }

    let mut nums = vec![];
    let mut remaining_mode = RemainingMode::None;
    // The specifier that already got a number, even if that number was zero.
    let mut used_specifier = RemainingMode::None;
    let mut is_size_zero = false;
    for word in s.split(TAB_STOP_SEPARATORS) {
        let bytes = word.as_bytes();
        for i in 0..bytes.len() {
            match bytes[i] {
                b'+' => remaining_mode = RemainingMode::Plus,
                b'/' => remaining_mode = RemainingMode::Slash,
                _ => {
                    // Parse a number from the byte sequence.
                    let s = from_utf8(&bytes[i..]).unwrap();
                    match s.parse::<usize>() {
                        // Only the last value can have a specifier.
                        Ok(_) if used_specifier != RemainingMode::None => {
                            if remaining_mode != used_specifier {
                                return Err(ParseError::SpecifiersMutuallyExclusive);
                            }
                            let specifier = if used_specifier == RemainingMode::Slash {
                                "/"
                            } else {
                                "+"
                            };
                            return Err(ParseError::SpecifierOnlyAllowedWithLastValue(
                                specifier.to_string(),
                            ));
                        }
                        // `+0` or `/0` sets no tab size: the list (or the
                        // default, if there is no list) is used as given.
                        Ok(0) if remaining_mode != RemainingMode::None => {
                            used_specifier = remaining_mode;
                            is_size_zero = true;
                            break;
                        }
                        // Tab size must be positive.
                        Ok(0) => return Err(ParseError::TabSizeCannotBeZero),
                        // Tab stops must be ascending. A number after `/` or `+` is a
                        // tab size for the remaining columns, not a tab stop.
                        Ok(num)
                            if remaining_mode == RemainingMode::None
                                && nums.last().is_some_and(|last| *last >= num) =>
                        {
                            return Err(ParseError::TabSizesMustBeAscending);
                        }
                        Ok(num) => {
                            used_specifier = remaining_mode;

                            // Append this tab stop to the list of all tabstops.
                            nums.push(num);
                            break;
                        }
                        Err(e) => {
                            if *e.kind() == IntErrorKind::PosOverflow {
                                return Err(ParseError::TabSizeTooLarge(s.to_string()));
                            }

                            let s = s.trim_start_matches(char::is_numeric);
                            return if s.starts_with('/') || s.starts_with('+') {
                                Err(ParseError::SpecifierNotAtStartOfNumber(
                                    s[0..1].to_string(),
                                    s.to_string(),
                                ))
                            } else {
                                Err(ParseError::InvalidCharacter(s.to_string()))
                            };
                        }
                    }
                }
            }
        }
    }

    // A specifier without a number, or with a zero, leaves the list as given.
    remaining_mode = if is_size_zero {
        RemainingMode::None
    } else {
        used_specifier
    };
    // If no numbers could be parsed (for example, if `s` were "+,+,+"),
    // then just use the default tabstops.
    if nums.is_empty() {
        nums = vec![DEFAULT_TABSTOP];
    }

    if nums.len() < 2 {
        remaining_mode = RemainingMode::None;
    }
    Ok((remaining_mode, nums))
}

/// Join the values of a repeated `--tabs` into one list. A `+N` or `/N` ending
/// one of them applies after all the tab stops, so it is moved to the end.
fn join_tabs_values<'a>(values: impl Iterator<Item = &'a str>) -> String {
    let mut stops = vec![];
    let mut specifiers = vec![];
    for value in values {
        let value = value.trim_end_matches(TAB_STOP_SEPARATORS);
        let start = value.rfind(TAB_STOP_SEPARATORS).map_or(0, |i| i + 1);
        if value[start..].starts_with(['+', '/']) {
            specifiers.push(&value[start..]);
            stops.push(value[..start].trim_end_matches(TAB_STOP_SEPARATORS));
        } else {
            stops.push(value);
        }
    }
    stops.extend(specifiers);
    stops.join(",")
}

struct Options {
    files: Vec<OsString>,
    tabstops: Vec<usize>,
    iflag: bool,
    utf8: bool,

    /// Strategy for expanding tabs for columns beyond those specified
    /// in `tabstops`.
    remaining_mode: RemainingMode,
}

impl Options {
    fn new(matches: &ArgMatches) -> Result<Self, ParseError> {
        let (remaining_mode, tabstops) = match matches.get_many::<String>(options::TABS) {
            Some(s) => tabstops_parse(&join_tabs_values(s.map(String::as_str)))?,
            None => (RemainingMode::None, vec![DEFAULT_TABSTOP]),
        };

        let iflag = matches.get_flag(options::INITIAL);
        let utf8 = !matches.get_flag(options::NO_UTF8);
        #[allow(clippy::unwrap_used, reason = "clap provides '-' by default")]
        let files = matches
            .get_many::<OsString>(options::FILES)
            .unwrap()
            .cloned()
            .collect();

        Ok(Self {
            files,
            tabstops,
            iflag,
            utf8,
            remaining_mode,
        })
    }
}

/// Preprocess command line arguments and expand shortcuts. For example, "-7" is expanded to
/// "--tabs=7" and "-1,3" to "--tabs=1 --tabs=3".
fn expand_shortcuts(args: Vec<OsString>) -> Vec<OsString> {
    let mut processed_args = Vec::with_capacity(args.len());

    for arg in args {
        if let Some(shortcut) = arg
            .to_str()
            .and_then(|arg| arg.strip_prefix('-'))
            .filter(|shortcut| !shortcut.is_empty() && shortcut.chars().all(is_digit_or_comma))
        {
            shortcut
                .split(',')
                .filter(|s| !s.is_empty())
                .for_each(|s| processed_args.push(OsString::from(format!("--tabs={s}"))));
            continue;
        }
        processed_args.push(arg);
    }

    processed_args
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches =
        uucore::clap_localization::handle_clap_result(uu_app(), expand_shortcuts(args.collect()))?;

    expand(&Options::new(&matches)?)
}

pub fn uu_app() -> Command {
    uucore::clap_localization::configure_localized_command(
        Command::new("expand")
            .version(uucore::crate_version!())
            .about(translate!("expand-about"))
            .override_usage(format_usage(&translate!("expand-usage"))),
    )
    .infer_long_args(true)
    .args_override_self(true)
    .arg(
        Arg::new(options::INITIAL)
            .long(options::INITIAL)
            .short('i')
            .help(translate!("expand-help-initial"))
            .action(ArgAction::SetTrue),
    )
    .arg(
        Arg::new(options::TABS)
            .long(options::TABS)
            .short('t')
            .value_name("N, LIST")
            .action(ArgAction::Append)
            .help(translate!("expand-help-tabs")),
    )
    .arg(
        Arg::new(options::NO_UTF8)
            .long(options::NO_UTF8)
            .short('U')
            .help(translate!("expand-help-no-utf8"))
            .action(ArgAction::SetTrue),
    )
    .arg(
        Arg::new(options::FILES)
            .action(ArgAction::Append)
            .hide(true)
            .value_hint(clap::ValueHint::FilePath)
            .default_value("-")
            .value_parser(clap::value_parser!(OsString)),
    )
}

fn open(path: &OsString) -> UResult<InputReader> {
    if path == "-" {
        return Ok(InputReader::Stdin(stdin().lock()));
    }
    let path_ref = Path::new(path);
    // some platforms cannot catch this as read error. accept additional overhead.
    #[cfg(any(target_os = "wasi", windows))]
    if path_ref.is_dir() {
        return Err(uucore::error::USimpleError::new(
            1,
            translate!("expand-error-is-directory", "file" => locale_aware_shell_escape(path)),
        ));
    }
    let file = File::open(path_ref).map_err_context(|| locale_aware_shell_escape(path))?;
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
    let _ = rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::Sequential);
    Ok(InputReader::File(BufReader::new(file)))
}

/// Compute the number of spaces to the next tabstop.
///
/// `tabstops` is the sequence of tabstop locations.
///
/// `col` is the index of the current cursor in the line being written.
///
/// If `remaining_mode` is [`RemainingMode::Plus`], then the last entry
/// in the `tabstops` slice is interpreted as a relative number of
/// spaces, which this function will return for every input value of
/// `col` beyond the end of the second-to-last element of `tabstops`.
fn next_tabstop(tabstops: &[usize], col: usize, remaining_mode: RemainingMode) -> usize {
    let num_tabstops = tabstops.len();
    match remaining_mode {
        RemainingMode::Plus => {
            if let Some(t) = tabstops[0..num_tabstops - 1].iter().find(|&&t| t > col) {
                t - col
            } else {
                let step_size = tabstops[num_tabstops - 1];
                let last_fixed_tabstop = tabstops[num_tabstops - 2];
                let characters_since_last_tabstop = col - last_fixed_tabstop;

                step_size - characters_since_last_tabstop % step_size
            }
        }
        RemainingMode::Slash => {
            if let Some(t) = tabstops[0..num_tabstops - 1].iter().find(|&&t| t > col) {
                t - col
            } else {
                tabstops[num_tabstops - 1] - col % tabstops[num_tabstops - 1]
            }
        }
        RemainingMode::None => {
            if num_tabstops == 1 {
                tabstops[0] - col % tabstops[0]
            } else {
                match tabstops.iter().find(|&&t| t > col) {
                    Some(t) => t - col,
                    None => 1,
                }
            }
        }
    }
}

/// Where the output is in the current line.
struct LineState {
    /// The column of the cursor.
    col: usize,
    /// Whether only blanks have been seen so far, for `--initial`.
    init: bool,
}

#[derive(PartialEq, Eq, Debug)]
enum CharType {
    Backspace,
    Tab,
    Other,
}

/// Classify a character and determine its width and byte length.
///
/// Returns `(CharType, display_width, byte_length)`.
#[inline]
fn classify_char(buf: &[u8], byte: usize, utf8: bool) -> (CharType, usize, usize) {
    use self::CharType::{Backspace, Other, Tab};

    let b = buf[byte];
    if b.is_ascii() {
        return match b {
            b'\t' => (Tab, 0, 1),
            b'\x08' => (Backspace, 0, 1),
            // NUL has no display width (`wcwidth(L'\0')` is 0).
            b'\0' => (Other, 0, 1),
            _ => (Other, 1, 1),
        };
    }

    if utf8 {
        let (width, nbytes) = char_width_at(buf, byte);
        return (Other, width, nbytes);
    }
    (Other, 1, 1) // implicit assumption: non-UTF-8 char is 1 col wide
}

/// Length of a trailing incomplete UTF-8 sequence in buf, or 0 if the
/// buffer does not end part-way through a character.
///
/// A lead byte at the very end of a read must not be counted yet: its
/// remaining bytes may arrive in the next read, and counting the partial
/// sequence (and then its continuation bytes) as separate one-column
/// characters would push the column count too far. Callers hold these
/// bytes back and prepend them to the next chunk. A trailing sequence
/// that is already invalid (for example a lead byte followed by a
/// non-continuation byte) is complete for this purpose and returns 0, so
/// it is handled by the usual one-byte resync.
fn incomplete_utf8_suffix_len(buf: &[u8]) -> usize {
    let len = buf.len();
    // A lead byte expecting up to three more bytes can start at most
    // three bytes before the end of the buffer.
    for start in (len.saturating_sub(3)..len).rev() {
        let expected = match buf[start] {
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => continue,
        };
        if start + expected > len && buf[start + 1..].iter().all(|&b| matches!(b, 0x80..=0xBF)) {
            return len - start;
        }
    }
    0
}

/// Whether `b` is an ASCII byte that takes one column and needs no special
/// handling: not a tab, backspace, newline or NUL.
#[inline]
fn is_plain(b: u8) -> bool {
    b.is_ascii() && !matches!(b, b'\t' | b'\x08' | b'\n' | b'\0')
}

/// Write spaces for a tab expansion.
#[inline]
fn write_spaces(output: &mut impl Write, mut n: usize) -> std::io::Result<()> {
    const SPACES: [u8; 256] = [b' '; 256];

    while n > 0 {
        let chunk = n.min(SPACES.len());
        output.write_all(&SPACES[..chunk])?;
        n -= chunk;
    }

    Ok(())
}

fn expand_buf(
    buf: &[u8],
    output: &mut BufWriter<std::io::Stdout>,
    tabstops: &[usize],
    options: &Options,
    line: &mut LineState,
) -> std::io::Result<()> {
    use self::CharType::{Backspace, Other, Tab};

    // The state carries over to the next buffer and the next file, as they
    // continue the same line. Copied into locals so that the loop does not
    // reload it through the reference after every write.
    let LineState { mut col, mut init } = *line;
    let mut byte = 0;

    // Fast path: if there are no tabs, backspaces, and (in UTF-8 mode or no carriage returns),
    // the lines can be written directly without character-by-character processing.
    // Single pass with early exit instead of up to 3 separate .contains() scans.
    // Only the complete lines are written this way, the rest of the buffer goes
    // through the loop below so that the column is known when the line goes on.
    let needs_processing = buf
        .iter()
        .any(|&b| b == b'\t' || b == b'\x08' || (!options.utf8 && b == b'\r'));
    if !needs_processing && let Some(n) = buf.iter().rposition(|&b| b == b'\n') {
        output.write_all(&buf[..=n])?;
        col = 0;
        init = true;
        byte = n + 1;
    }

    while byte < buf.len() {
        // Write a run of plain one-column ASCII bytes at once.
        if is_plain(buf[byte]) {
            let end = buf[byte + 1..]
                .iter()
                .position(|&b| !is_plain(b))
                .map_or(buf.len(), |n| byte + 1 + n);
            let plain = &buf[byte..end];
            if init {
                init = plain.iter().all(|&b| b == b' ');
            }
            col += plain.len();
            output.write_all(plain)?;
            byte = end;
            continue;
        }

        let (ctype, cwidth, nbytes) = classify_char(buf, byte, options.utf8);

        // figure out how many columns this char takes up
        match ctype {
            Tab => {
                // figure out how many spaces to the next tabstop
                let nts = next_tabstop(tabstops, col, options.remaining_mode);
                col += nts;

                // now dump out either spaces if we're expanding, or a literal tab if we're not
                if init || !options.iflag {
                    write_spaces(output, nts)?;
                } else {
                    output.write_all(&buf[byte..byte + nbytes])?;
                }
            }
            Backspace => {
                col = col.saturating_sub(1);

                // if we're writing anything other than a space, then we're
                // done with the line's leading spaces
                if buf[byte] != b' ' {
                    init = false;
                }

                output.write_all(&buf[byte..byte + nbytes])?;
            }
            Other => {
                col += cwidth;

                // if we're writing anything other than a space, then we're
                // done with the line's leading spaces
                if buf[byte] != b' ' {
                    init = false;
                }

                if buf[byte] == b'\n' {
                    col = 0;
                    init = true;
                }

                output.write_all(&buf[byte..byte + nbytes])?;
            }
        }

        byte += nbytes; // advance the pointer
    }

    *line = LineState { col, init };
    Ok(())
}

fn expand_file(
    file: &OsString,
    output: &mut BufWriter<std::io::Stdout>,
    options: &Options,
    line: &mut LineState,
    pending: &mut Vec<u8>,
) -> UResult<()> {
    let mut input = open(file)?;
    let ts = options.tabstops.as_ref();
    loop {
        match input.fill_buf() {
            Ok([]) => break,
            Ok(buf) => {
                let len = buf.len();
                // A multi-byte character may be split across reads (a slow
                // pipe or terminal, or a buffer boundary). Hold back a
                // trailing incomplete sequence in pending instead of
                // counting its bytes as separate columns, and prepend it
                // to the next chunk so the character is counted once.
                // The pending bytes are flushed at the end of the whole
                // input in expand(), so a genuinely truncated sequence
                // at EOF is still written out as before.
                if pending.is_empty() {
                    let hold = if options.utf8 {
                        incomplete_utf8_suffix_len(buf)
                    } else {
                        0
                    };
                    pending.extend_from_slice(&buf[len - hold..]);
                    expand_buf(&buf[..len - hold], output, ts, options, line)
                        .map_err_context(|| translate!("expand-error-failed-to-write-output"))?;
                } else {
                    let mut combined = std::mem::take(pending);
                    combined.extend_from_slice(buf);
                    let hold = if options.utf8 {
                        incomplete_utf8_suffix_len(&combined)
                    } else {
                        0
                    };
                    let safe_len = combined.len() - hold;
                    *pending = combined[safe_len..].to_vec();
                    expand_buf(&combined[..safe_len], output, ts, options, line)
                        .map_err_context(|| translate!("expand-error-failed-to-write-output"))?;
                }
                input.consume(len);
            }
            Err(e) => return Err(e.map_err_context(|| locale_aware_shell_escape(file))),
        }
    }
    Ok(())
}

fn expand(options: &Options) -> UResult<()> {
    let mut output = BufWriter::new(stdout());
    // The files are one stream: a line without a newline at the end of a file
    // goes on in the next one.
    let mut line = LineState { col: 0, init: true };
    // Bytes of a multi-byte character split across reads, held back by
    // expand_file until the rest of the character arrives.
    let mut pending: Vec<u8> = Vec::new();

    for file in &options.files {
        if let Err(e) = expand_file(file, &mut output, options, &mut line, &mut pending) {
            show!(e);
            set_exit_code(1);
        }
    }
    // Flush a sequence that is still incomplete at the end of the input:
    // it is truncated, so expand_buf counts and writes it byte by byte as
    // before.
    if !pending.is_empty() {
        expand_buf(
            &pending,
            &mut output,
            options.tabstops.as_ref(),
            options,
            &mut line,
        )
        .map_err_context(|| translate!("expand-error-failed-to-write-output"))?;
    }
    // Flush once at the end
    output
        .flush()
        .map_err_context(|| translate!("expand-error-failed-to-write-output"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::is_digit_or_comma;

    use super::RemainingMode;
    use super::next_tabstop;

    #[test]
    fn test_next_tabstop_remaining_mode_none() {
        assert_eq!(next_tabstop(&[1, 5], 0, RemainingMode::None), 1);
        assert_eq!(next_tabstop(&[1, 5], 3, RemainingMode::None), 2);
        assert_eq!(next_tabstop(&[1, 5], 6, RemainingMode::None), 1);
    }

    #[test]
    fn test_next_tabstop_remaining_mode_plus() {
        assert_eq!(next_tabstop(&[1, 5], 0, RemainingMode::Plus), 1);
        assert_eq!(next_tabstop(&[1, 5], 3, RemainingMode::Plus), 3);
        assert_eq!(next_tabstop(&[1, 5], 6, RemainingMode::Plus), 5);
    }

    #[test]
    fn test_next_tabstop_remaining_mode_plus_does_not_overflow() {
        assert_eq!(
            next_tabstop(&[1, usize::MAX - 2], usize::MAX, RemainingMode::Plus),
            usize::MAX - 3
        );
    }

    #[test]
    fn test_next_tabstop_remaining_mode_slash() {
        assert_eq!(next_tabstop(&[1, 5], 0, RemainingMode::Slash), 1);
        assert_eq!(next_tabstop(&[1, 5], 3, RemainingMode::Slash), 2);
        assert_eq!(next_tabstop(&[1, 5], 6, RemainingMode::Slash), 4);
    }

    #[test]
    fn test_is_digit_or_comma() {
        assert!(is_digit_or_comma('1'));
        assert!(is_digit_or_comma(','));
        assert!(!is_digit_or_comma('a'));
    }

    #[test]
    fn test_incomplete_utf8_suffix_len() {
        use super::incomplete_utf8_suffix_len;

        assert_eq!(incomplete_utf8_suffix_len(b""), 0);
        assert_eq!(incomplete_utf8_suffix_len(b"a"), 0);
        assert_eq!(incomplete_utf8_suffix_len("\u{e9}".as_bytes()), 0);
        assert_eq!(incomplete_utf8_suffix_len(&[0xC3]), 1);
        assert_eq!(incomplete_utf8_suffix_len(&[b'a', 0xC3]), 1);
        assert_eq!(incomplete_utf8_suffix_len(&[0xE3, 0x81]), 2);
        assert_eq!(incomplete_utf8_suffix_len(&[0xF0, 0x9F, 0x98]), 3);
        assert_eq!(incomplete_utf8_suffix_len(&[0xF0, 0x9F, 0x98, 0x80]), 0);
        // A complete character before the split one does not extend the hold-back.
        let mut buf = "a\u{e9}".as_bytes().to_vec();
        buf.push(0xC3);
        assert_eq!(incomplete_utf8_suffix_len(&buf), 1);
        // Already-invalid and stray sequences are not incomplete: they are
        // handled by the usual resync instead of being held back.
        assert_eq!(incomplete_utf8_suffix_len(&[0xC3, b'(']), 0);
        assert_eq!(incomplete_utf8_suffix_len(&[0xA9]), 0);
        assert_eq!(incomplete_utf8_suffix_len(&[0xFF, 0xC3]), 1);
    }
}
