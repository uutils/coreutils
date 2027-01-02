// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) nums aflag scol prevtab amode ctype cwidth nbytes lastcol pctype Preprocess iswblank

use clap::{Arg, ArgAction, Command};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Stdin, Stdout, Write, stdin, stdout};
use std::num::IntErrorKind;
use uucore::char_width::char_info_at;
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, UResult, set_exit_code};
use uucore::io::InputReader;
use uucore::quoting_style::locale_aware_shell_escape;
use uucore::translate;
use uucore::{format_usage, show};

const DEFAULT_TABSTOP: usize = 8;

#[derive(Debug, thiserror::Error)]
enum ParseError {
    #[error("{}", translate!("unexpand-error-invalid-character", "char" => _0.quote()))]
    InvalidCharacter(String),
    #[error("{}", translate!("unexpand-error-tab-size-cannot-be-zero"))]
    TabSizeCannotBeZero,
    #[error("{}", translate!("unexpand-error-tab-size-too-large"))]
    TabSizeTooLarge,
    #[error("{}", translate!("unexpand-error-tab-sizes-must-be-ascending"))]
    TabSizesMustBeAscending,
}

impl UError for ParseError {}

fn parse_tab_num(word: &str, allow_zero: bool) -> Result<usize, ParseError> {
    match word.parse::<usize>() {
        Ok(0) if !allow_zero => Err(ParseError::TabSizeCannotBeZero),
        Ok(num) => Ok(num),
        Err(e) => match e.kind() {
            IntErrorKind::PosOverflow => Err(ParseError::TabSizeTooLarge),
            _ => Err(ParseError::InvalidCharacter(
                word.trim_start_matches(char::is_numeric).to_string(),
            )),
        },
    }
}

fn parse_tabstops(s: &str) -> Result<TabConfig, ParseError> {
    // GNU accepts a blank (space or tab) or a comma as tab-list separators.
    let words = s.split([' ', '\t', ',']);

    let mut nums = Vec::new();
    let mut increment_size: Option<usize> = None;
    let mut extend_size: Option<usize> = None;

    // The last `+` or `/` seen; it applies to the next number, which may be
    // in a later item.
    let mut specifier = None;
    // The specifier of the `+N` or `/N` given; no other number may follow it.
    let mut final_specifier = None;

    for word in words {
        let digits = word.trim_start_matches(['+', '/']);
        let prefix = &word[..word.len() - digits.len()];
        let last_prefix = prefix.chars().last();
        if last_prefix.is_some() {
            specifier = last_prefix;
        }
        if digits.is_empty() {
            continue;
        }
        if final_specifier.is_some() {
            // Only a zero under the other specifier may follow.
            if specifier != final_specifier && parse_tab_num(digits, true)? == 0 {
                continue;
            }
            let invalid = last_prefix.map_or(word.to_string(), String::from);
            return Err(ParseError::InvalidCharacter(invalid));
        }
        let Some(c) = specifier else {
            nums.push(parse_tab_num(digits, false)?);
            continue;
        };

        let value = parse_tab_num(digits, true)?;
        if nums.is_empty() {
            // Standalone +N or /N: tab stops at multiples of N. A zero sets
            // no tab size yet.
            if value > 0 {
                nums.push(value);
                final_specifier = specifier;
            }
            continue;
        }
        // +N: N positions after the last tab stop, repeated.
        // /N: multiples of N after the last tab stop.
        (increment_size, extend_size) = if c == '+' {
            (Some(value), None)
        } else {
            (None, Some(value))
        };
        if value > 0 {
            final_specifier = specifier;
        }
    }

    if nums.is_empty() && increment_size.is_none() && extend_size.is_none() {
        return Ok(TabConfig {
            tabstops: vec![DEFAULT_TABSTOP],
            increment_size: None,
            extend_size: None,
        });
    }

    // Handle the increment if specified
    // Only add an extra tab stop if increment is non-zero
    if let Some(inc) = increment_size.filter(|&i| i > 0) {
        let last = *nums.last().unwrap();
        // Reject a last stop + increment that overflows usize instead of panicking/wrapping (matches GNU).
        let next = last.checked_add(inc).ok_or(ParseError::TabSizeTooLarge)?;
        nums.push(next);
    }

    if let (false, _) = nums
        .iter()
        .fold((true, 0), |(acc, last), &n| (acc && last < n, n))
    {
        return Err(ParseError::TabSizesMustBeAscending);
    }

    Ok(TabConfig {
        tabstops: nums,
        increment_size,
        extend_size,
    })
}

mod options {
    pub const FILE: &str = "file";
    pub const ALL: &str = "all";
    pub const FIRST_ONLY: &str = "first-only";
    pub const TABS: &str = "tabs";
    pub const NO_UTF8: &str = "no-utf8";
}

struct TabConfig {
    tabstops: Vec<usize>,
    increment_size: Option<usize>,
    extend_size: Option<usize>,
}

struct Options {
    files: Vec<OsString>,
    tab_config: TabConfig,
    aflag: bool,
    utf8: bool,
}

impl Options {
    fn new(matches: &clap::ArgMatches) -> Result<Self, ParseError> {
        let tab_config = match matches.get_many::<String>(options::TABS) {
            None => TabConfig {
                tabstops: vec![DEFAULT_TABSTOP],
                increment_size: None,
                extend_size: None,
            },
            Some(s) => parse_tabstops(&s.map(String::as_str).collect::<Vec<_>>().join(","))?,
        };

        let aflag = (matches.get_flag(options::ALL) || matches.contains_id(options::TABS))
            && !matches.get_flag(options::FIRST_ONLY);
        let utf8 = !matches.get_flag(options::NO_UTF8);
        #[allow(clippy::unwrap_used, reason = "clap provides '-' by default")]
        let files = matches
            .get_many::<OsString>(options::FILE)
            .unwrap()
            .cloned()
            .collect();

        Ok(Self {
            files,
            tab_config,
            aflag,
            utf8,
        })
    }
}

/// Decide whether the character is either a digit or a comma.
fn is_digit_or_comma(c: char) -> bool {
    c.is_ascii_digit() || c == ','
}

/// Preprocess command line arguments and expand shortcuts. For example, "-7" is expanded to
/// "--tabs=7 --first-only" and "-1,3" to "--tabs=1 --tabs=3 --first-only". However, if "-a" or
/// "--all" is provided, "--first-only" is omitted.
fn expand_shortcuts(args: Vec<OsString>) -> Vec<OsString> {
    let mut processed_args = Vec::with_capacity(args.len());
    let mut is_all_arg_provided = false;
    let mut has_shortcuts = false;

    for arg in args {
        if let Some(arg) = arg.to_str() {
            if let Some(shortcut) = arg
                .strip_prefix('-')
                .filter(|shortcut| !shortcut.is_empty() && shortcut.chars().all(is_digit_or_comma))
            {
                shortcut
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .for_each(|s| processed_args.push(OsString::from(format!("--tabs={s}"))));
                has_shortcuts = true;
            } else {
                processed_args.push(arg.into());

                if arg == "--all" || arg == "-a" {
                    is_all_arg_provided = true;
                }
            }
        } else {
            processed_args.push(arg);
        }
    }

    if has_shortcuts && !is_all_arg_provided {
        processed_args.push("--first-only".into());
    }

    processed_args
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches =
        uucore::clap_localization::handle_clap_result(uu_app(), expand_shortcuts(args.collect()))?;

    unexpand(&Options::new(&matches)?)
}

pub fn uu_app() -> Command {
    Command::new("unexpand")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .override_usage(format_usage(&translate!("unexpand-usage")))
        .about(translate!("unexpand-about"))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .action(ArgAction::Append)
                .value_hint(clap::ValueHint::FilePath)
                .default_value("-")
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::ALL)
                .short('a')
                .long(options::ALL)
                .help(translate!("unexpand-help-all"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FIRST_ONLY)
                .short('f')
                .long(options::FIRST_ONLY)
                .help(translate!("unexpand-help-first-only"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::TABS)
                .short('t')
                .long(options::TABS)
                .help(translate!("unexpand-help-tabs"))
                .action(ArgAction::Append)
                .value_name("N, LIST"),
        )
        .arg(
            Arg::new(options::NO_UTF8)
                .short('U')
                .long(options::NO_UTF8)
                .help(translate!("unexpand-help-no-utf8"))
                .action(ArgAction::SetTrue),
        )
}

fn open(path: &OsString) -> UResult<BufReader<InputReader<File, Stdin>>> {
    // some platforms show different read error
    #[cfg(any(target_os = "wasi", windows))]
    {
        let filename = std::path::Path::new(path);
        if filename.is_dir() {
            return Err(uucore::error::USimpleError::new(
                1,
                translate!("unexpand-error-is-directory", "path" => locale_aware_shell_escape(filename)),
            ));
        }
    }
    if path == "-" {
        return Ok(BufReader::new(InputReader::Stdin(stdin())));
    }
    let f = File::open(path).map_err_context(|| locale_aware_shell_escape(path))?;
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
    let _ = rustix::fs::fadvise(&f, 0, None, rustix::fs::Advice::Sequential);
    Ok(BufReader::new(InputReader::File(f)))
}

fn next_tabstop(tab_config: &TabConfig, col: usize) -> Option<usize> {
    let tabstops = &tab_config.tabstops;

    if tabstops.is_empty() {
        None
    } else if let [tabstop] = tabstops[..]
        && !matches!(tab_config.increment_size, Some(1..))
        && !matches!(tab_config.extend_size, Some(1..))
    {
        // Simple case: single tab stop, repeat at that interval
        Some(tabstop - col % tabstop)
    } else {
        // Find next larger tab
        if let Some(&next_tab) = tabstops.iter().find(|&&t| t > col) {
            Some(next_tab - col)
        } else {
            // We're past the last explicit tab stop
            if let Some(&last_tab) = tabstops.last() {
                if let Some(extend_size) = tab_config.extend_size {
                    // /N: tab stops at multiples of N
                    if extend_size == 0 {
                        return None;
                    }
                    Some(extend_size - (col % extend_size))
                } else if let Some(increment_size) = tab_config.increment_size {
                    // +N: continue with increment after last tab stop
                    if increment_size == 0 || col < last_tab {
                        return None;
                    }
                    let distance_from_last = col - last_tab;
                    let remainder = distance_from_last % increment_size;
                    Some(if remainder == 0 {
                        increment_size
                    } else {
                        increment_size - remainder
                    })
                } else {
                    // No more tabs
                    None
                }
            } else {
                None
            }
        }
    }
}

fn write_tabs(
    output: &mut BufWriter<Stdout>,
    tab_config: &TabConfig,
    print_state: &mut PrintState,
    amode: bool,
) -> UResult<()> {
    // This conditional establishes the following:
    // We never turn a single space before a non-blank into
    // a tab, unless it's at the start of the line.
    let ai = print_state.leading || amode;
    // A blank wider than one column is still a single blank.
    let single_wide_blank = matches!(
        print_state.pending_wide[..],
        [(start, width, _)] if start == print_state.scol && start + width == print_state.col
    );
    if (ai
        && print_state.pctype != CharType::Tab
        && print_state.col > print_state.scol + 1
        && !single_wide_blank)
        || (print_state.col > print_state.scol
            && (print_state.leading || ai && print_state.pctype == CharType::Tab))
    {
        while let Some(nts) = next_tabstop(tab_config, print_state.scol) {
            let target = print_state.scol + nts;
            if print_state.col < target {
                break;
            }
            // A tab may absorb a wide blank that lies fully within it, but not
            // one that straddles the tab stop; stop converting before it.
            if print_state
                .pending_wide
                .iter()
                .any(|&(start, width, _)| start < target && target < start + width)
            {
                break;
            }

            output.write_all(b"\t")?;
            print_state.scol = target;
        }
    }

    // Fill the remaining columns. Wide blanks that were not absorbed into a tab
    // are emitted verbatim; everything else is a plain space.
    let mut wide_idx = 0;
    while print_state.col > print_state.scol {
        while wide_idx < print_state.pending_wide.len()
            && print_state.pending_wide[wide_idx].0 < print_state.scol
        {
            wide_idx += 1;
        }
        if wide_idx < print_state.pending_wide.len()
            && print_state.pending_wide[wide_idx].0 == print_state.scol
        {
            let (_, width, bytes) = &print_state.pending_wide[wide_idx];
            output.write_all(bytes)?;
            print_state.scol += width;
            wide_idx += 1;
        } else {
            output.write_all(b" ")?;
            print_state.scol += 1;
        }
    }
    print_state.pending_wide.clear();
    Ok(())
}

#[derive(PartialEq, Eq, Debug)]
enum CharType {
    Backspace,
    Space,
    Tab,
    Other,
}

/// A multibyte blank is a horizontal space other than ASCII space/tab, i.e. a
/// character for which `iswblank` is true in a UTF-8 locale. Such a blank
/// participates in tab conversion (its columns can be absorbed into a tab), so
/// it must be classified as [`CharType::Space`]. The set is the Unicode space
/// separators minus the non-breaking ones (U+00A0, U+2007, U+202F).
fn is_multibyte_blank(c: char) -> bool {
    matches!(c,
        '\u{1680}'
        | '\u{2000}'..='\u{2006}'
        | '\u{2008}'..='\u{200A}'
        | '\u{205F}'
        | '\u{3000}')
}

/// Whether `b` is an ASCII byte that takes one column and needs no special
/// handling: not a blank, backspace or NUL.
#[inline]
fn is_plain(b: u8) -> bool {
    b.is_ascii() && !matches!(b, b' ' | b'\t' | b'\x08' | b'\0')
}

/// Classify the character at `buf[byte]` for tab conversion, returning its
/// [`CharType`] along with its display width and byte length. Unlike
/// [`char_info_at`], the first element is a classification rather than the
/// decoded `char`.
fn classify_char_at(utf8: bool, buf: &[u8], byte: usize) -> (CharType, usize, usize) {
    use CharType::{Backspace, Other, Space, Tab};
    let b = buf[byte];
    if b.is_ascii() {
        return match b {
            b' ' => (Space, 1, 1),
            b'\t' => (Tab, 0, 1),
            b'\x08' => (Backspace, 0, 1),
            // NUL has no display width (`wcwidth(L'\0')` is 0).
            b'\0' => (Other, 0, 1),
            _ => (Other, 1, 1),
        };
    }

    if utf8 {
        let (c, width, nbytes) = char_info_at(buf, byte);
        if c.is_some_and(is_multibyte_blank) {
            return (Space, width, nbytes);
        }
        return (Other, width, nbytes);
    }
    (Other, 1, 1)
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

// This struct is used to store the current state of printing the input buf.
// Things that need to be tracked are
// - are we in the leading whitespaces before any other chars of this line
// - what columns have already been printed
// - how many whitespaces have been found but not yet been printed
// - what type was the last Char
struct PrintState {
    col: usize,
    scol: usize,
    leading: bool,
    pctype: CharType,
    // Multibyte blanks buffered but not yet written, as (start column, display
    // width, bytes). They are absorbed into a tab when a run reaches a tab stop
    // and otherwise emitted verbatim by write_tabs. Empty for ASCII-only input.
    pending_wide: Vec<(usize, usize, Vec<u8>)>,
    // Set once a blank is reached at or past the last tab stop: from there on
    // the rest of the line is written as is, even if backspaces later move the
    // column back before that tab stop.
    past_last_stop: bool,
}

impl PrintState {
    fn new() -> Self {
        Self {
            col: 0,
            scol: 0,
            leading: true,
            pctype: CharType::Other,
            pending_wide: Vec::new(),
            past_last_stop: false,
        }
    }

    // reinitializes the PrintState struct to beginning of line values
    fn new_line(&mut self) {
        self.col = 0;
        self.scol = 0;
        self.leading = true;
        self.pctype = CharType::Other;
        self.pending_wide.clear();
        self.past_last_stop = false;
    }
}

#[allow(clippy::cognitive_complexity)]
fn unexpand_buf(
    buf: &[u8],
    output: &mut BufWriter<Stdout>,
    options: &Options,
    lastcol: usize,
    tab_config: &TabConfig,
    print_state: &mut PrintState,
) -> UResult<()> {
    // We can only fast forward if we don't need to calculate col/scol
    if Some(&b'\n') == buf.last() {
        // Fast path: if we're not converting all spaces (-a flag not set)
        // and the line doesn't start with spaces, just write it directly. In
        // UTF-8 mode a leading multibyte char may be a blank, so it needs the
        // general loop.
        if !options.aflag
            && buf.first().is_some_and(|&b| {
                !print_state.leading || (b != b' ' && b != b'\t' && (b.is_ascii() || !options.utf8))
            })
        {
            write_tabs(output, tab_config, print_state, options.aflag)?;
            print_state.scol = print_state.col;
            print_state.col += buf.len();
            output.write_all(buf)?;
            return Ok(());
        }
    }

    let mut byte = 0; // offset into the buffer

    // We can only fast forward if we don't need to calculate col/scol
    if let Some(b'\n') = buf.last() {
        // Fast path: count consecutive leading spaces/tabs at the start of the
        // line. Leading whitespace is ASCII, so this is independent of UTF-8
        // mode; the rest of the line is copied verbatim in default mode. It does
        // not apply once a finite last column is in play (multiple tab stops),
        // where the general loop stops converting past that column.
        if !options.aflag && print_state.leading && lastcol == 0 {
            // In default mode (not -a), we only convert leading spaces, so batch
            // over them and then copy the rest of the line. Compute the column
            // into a local without touching state: if the first non-blank is a
            // multibyte start it may be a blank that needs the general loop, so
            // bail out to it instead of committing here.
            let mut end = 0;
            let mut col = print_state.col;
            let mut saw_tab = false;
            while end < buf.len() {
                match buf[end] {
                    b' ' => col += 1,
                    b'\t' => {
                        col += next_tabstop(tab_config, col).unwrap_or(1);
                        saw_tab = true;
                    }
                    _ => break,
                }
                end += 1;
            }
            if end == buf.len() || buf[end].is_ascii() {
                print_state.col = col;
                if saw_tab {
                    print_state.pctype = CharType::Tab;
                }

                // If we found spaces/tabs, write them as tabs
                if end > 0 {
                    write_tabs(output, tab_config, print_state, options.aflag)?;
                }

                // Write the rest of the line directly (no more tab conversion needed)
                if end < buf.len() {
                    print_state.leading = false;
                    output.write_all(&buf[end..])?;
                }
                return Ok(());
            }
        }
    }

    while byte < buf.len() {
        // when we have a finite number of columns, never convert past the last column,
        // but only fast forward if there are no backspaces that could move col back,
        // or once a blank there has ended conversion for the rest of the line. A
        // line that goes on in the next read keeps its state, so it is only
        // fast forwarded once it ends here.
        if lastcol > 0
            && print_state.col >= lastcol
            && (print_state.past_last_stop
                || (buf.last() == Some(&b'\n') && !buf[byte..].contains(&b'\x08')))
        {
            write_tabs(output, tab_config, print_state, true)?;
            output.write_all(&buf[byte..])?;
            print_state.scol = print_state.col;
            break;
        }

        // Write a run of plain one-column ASCII bytes at once.
        if is_plain(buf[byte]) {
            let end = buf[byte + 1..]
                .iter()
                .position(|&b| !is_plain(b))
                .map_or(buf.len(), |n| byte + 1 + n);
            write_tabs(output, tab_config, print_state, options.aflag)?;
            print_state.leading = false;
            print_state.col += end - byte;
            output.write_all(&buf[byte..end])?;
            print_state.scol = print_state.col;
            print_state.pctype = CharType::Other;
            byte = end;
            continue;
        }

        // figure out how big the next char is, if it's UTF-8
        let (ctype, cwidth, nbytes) = classify_char_at(options.utf8, buf, byte);

        // now figure out how many columns this char takes up, and maybe print it
        let tabs_buffered = print_state.leading || options.aflag;
        match ctype {
            CharType::Space | CharType::Tab if lastcol > 0 && print_state.col >= lastcol => {
                // A blank at or past the last tab stop ends conversion for the
                // rest of the line: the fast path above writes the blanks
                // buffered up to it and copies the rest, this blank included.
                print_state.past_last_stop = true;
                continue;
            }
            CharType::Space | CharType::Tab => {
                // A buffered multibyte blank must be remembered so it can be
                // emitted verbatim if its run is not converted to a tab.
                if tabs_buffered && ctype == CharType::Space && nbytes > 1 {
                    print_state.pending_wide.push((
                        print_state.col,
                        cwidth,
                        buf[byte..byte + nbytes].to_vec(),
                    ));
                }

                // compute next col, but only write space or tab chars if not buffering
                print_state.col += if ctype == CharType::Space {
                    cwidth
                } else {
                    next_tabstop(tab_config, print_state.col).unwrap_or(1)
                };

                if !tabs_buffered {
                    output.write_all(&buf[byte..byte + nbytes])?;
                    print_state.scol = print_state.col; // now printed up to this column
                }
            }
            CharType::Other | CharType::Backspace => {
                // always
                write_tabs(output, tab_config, print_state, options.aflag)?;
                print_state.leading = false; // no longer at the start of a line
                print_state.col = if ctype == CharType::Other {
                    // use computed width
                    print_state.col + cwidth
                } else if print_state.col > 0 {
                    // Backspace case, but only if col > 0
                    print_state.col - 1
                } else {
                    0
                };
                output.write_all(&buf[byte..byte + nbytes])?;
                print_state.scol = print_state.col; // we've now printed up to this column
            }
        }

        byte += nbytes; // move on to next char
        print_state.pctype = ctype; // save the previous type
    }

    Ok(())
}

fn unexpand_file(
    file: &OsString,
    output: &mut BufWriter<Stdout>,
    options: &Options,
    lastcol: usize,
    tab_config: &TabConfig,
    line_state: &mut PrintState,
    pending: &mut Vec<u8>,
) -> UResult<()> {
    let mut input = open(file)?;
    // Work on a local copy of the line state, so it can stay in registers
    // while unexpanding, and hand it back when done with this file.
    let mut print_state = std::mem::replace(line_state, PrintState::new());
    let result = unexpand_input(
        &mut input,
        file,
        output,
        options,
        lastcol,
        tab_config,
        &mut print_state,
        pending,
    );
    *line_state = print_state;
    result
}

/// Unexpands the lines in buf, resetting the line state at each newline.
fn unexpand_lines(
    buf: &[u8],
    output: &mut BufWriter<Stdout>,
    options: &Options,
    lastcol: usize,
    tab_config: &TabConfig,
    print_state: &mut PrintState,
) -> UResult<()> {
    for line in buf.split_inclusive(|b| *b == b'\n') {
        unexpand_buf(line, output, options, lastcol, tab_config, print_state)?;
        if let Some(b'\n') = line.last() {
            print_state.new_line();
        }
    }
    Ok(())
}

/// Unexpands everything `input` yields, carrying the line state in `print_state`.
#[allow(clippy::too_many_arguments)]
fn unexpand_input(
    input: &mut impl BufRead,
    file: &OsString,
    output: &mut BufWriter<Stdout>,
    options: &Options,
    lastcol: usize,
    tab_config: &TabConfig,
    print_state: &mut PrintState,
    pending: &mut Vec<u8>,
) -> UResult<()> {
    while let buf @ [_, ..] = input
        .fill_buf()
        .map_err(|e| e.map_err_context(|| locale_aware_shell_escape(file)) as Box<dyn UError>)?
    {
        let len = buf.len();
        // A multi-byte character may be split across reads (a slow pipe or
        // terminal, or a buffer boundary). Hold back a trailing incomplete
        // sequence in pending instead of counting its bytes as separate
        // columns, and prepend it to the next chunk so the character is
        // counted once. The pending bytes are flushed at the end of the
        // whole input in unexpand(), so a genuinely truncated sequence at
        // EOF is still written out as before.
        if pending.is_empty() {
            let hold = if options.utf8 {
                incomplete_utf8_suffix_len(buf)
            } else {
                0
            };
            pending.extend_from_slice(&buf[len - hold..]);
            unexpand_lines(
                &buf[..len - hold],
                output,
                options,
                lastcol,
                tab_config,
                print_state,
            )?;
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
            unexpand_lines(
                &combined[..safe_len],
                output,
                options,
                lastcol,
                tab_config,
                print_state,
            )?;
        }
        input.consume(len);
    }
    Ok(())
}

fn unexpand(options: &Options) -> UResult<()> {
    let mut output = BufWriter::new(stdout());
    let tab_config = &options.tab_config;
    let lastcol = if tab_config.tabstops.len() > 1
        && tab_config.increment_size.is_none()
        && tab_config.extend_size.is_none()
    {
        *tab_config.tabstops.last().unwrap()
    } else {
        0
    };

    // Input files form a single stream: a line that does not end in a
    // newline continues in the next file.
    let mut print_state = PrintState::new();
    // Bytes of a multi-byte character split across reads, held back by
    // unexpand_input until the rest of the character arrives.
    let mut pending: Vec<u8> = Vec::new();

    for file in &options.files {
        if let Err(e) = unexpand_file(
            file,
            &mut output,
            options,
            lastcol,
            tab_config,
            &mut print_state,
            &mut pending,
        ) {
            show!(e);
            set_exit_code(1);
        }
    }
    // Flush a sequence that is still incomplete at the end of the input:
    // it is truncated, so unexpand_buf counts and writes it byte by byte
    // as before.
    if !pending.is_empty() {
        unexpand_buf(
            &pending,
            &mut output,
            options,
            lastcol,
            tab_config,
            &mut print_state,
        )?;
    }
    // write out anything remaining
    write_tabs(&mut output, tab_config, &mut print_state, options.aflag)?;
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{ParseError, is_digit_or_comma, parse_tab_num, parse_tabstops};

    #[test]
    fn test_is_digit_or_comma() {
        assert!(is_digit_or_comma('1'));
        assert!(is_digit_or_comma(','));
        assert!(!is_digit_or_comma('a'));
    }

    #[test]
    fn test_incomplete_utf8_suffix_len() {
        use crate::incomplete_utf8_suffix_len;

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

    #[test]
    fn test_parse_tab_num() {
        assert_eq!(parse_tab_num("6", false).unwrap(), 6);
        assert_eq!(parse_tab_num("12", false).unwrap(), 12);
        assert_eq!(parse_tab_num("9", false).unwrap(), 9);
        assert_eq!(parse_tab_num("4", false).unwrap(), 4);
    }

    #[test]
    fn test_parse_tab_num_errors() {
        // Zero is not allowed when allow_zero is false
        assert!(matches!(
            parse_tab_num("0", false),
            Err(ParseError::TabSizeCannotBeZero)
        ));

        // Zero is allowed when allow_zero is true
        assert_eq!(parse_tab_num("0", true).unwrap(), 0);

        // Invalid character
        assert!(matches!(
            parse_tab_num("6x", false),
            Err(ParseError::InvalidCharacter(_))
        ));

        // Invalid character
        assert!(matches!(
            parse_tab_num("9y", false),
            Err(ParseError::InvalidCharacter(_))
        ));
    }

    #[test]
    fn test_parse_tabstops_extended_syntax() {
        // Standalone +N is now allowed (treated as multiples of N)
        let config = parse_tabstops("+6").unwrap();
        assert_eq!(config.tabstops, vec![6]);
        assert_eq!(config.increment_size, None);
        assert_eq!(config.extend_size, None);

        // Standalone /N is now allowed (treated as multiples of N)
        let config = parse_tabstops("/9").unwrap();
        assert_eq!(config.tabstops, vec![9]);
        assert_eq!(config.increment_size, None);
        assert_eq!(config.extend_size, None);

        // A standalone +0 or /0, or a specifier without a number, sets no
        // tab size
        for list in ["+0", "/0", "+", "/", "++", "+/"] {
            let config = parse_tabstops(list).unwrap();
            assert_eq!(config.tabstops, vec![8], "{list}");
        }

        // A specifier applies to the next number, even in a later item
        for list in ["+,4", "/ 4", "+0,4", "+/4", "//4"] {
            let config = parse_tabstops(list).unwrap();
            assert_eq!(config.tabstops, vec![4], "{list}");
        }
        for list in ["2,+,4", "2,+0,4", "2,/,+4"] {
            let config = parse_tabstops(list).unwrap();
            assert_eq!(config.tabstops, vec![2, 6], "{list}");
            assert_eq!(config.increment_size, Some(4), "{list}");
        }
        let config = parse_tabstops("2,+,/4").unwrap();
        assert_eq!(config.tabstops, vec![2]);
        assert_eq!(config.extend_size, Some(4));
        let config = parse_tabstops("4,+").unwrap();
        assert_eq!(config.tabstops, vec![4]);

        // Valid +N with previous tab stop
        let config = parse_tabstops("3,+6").unwrap();
        assert_eq!(config.tabstops, vec![3, 9]);
        assert_eq!(config.increment_size, Some(6));

        // Valid /N with previous tab stop
        let config = parse_tabstops("3,/4").unwrap();
        assert_eq!(config.tabstops, vec![3]);
        assert_eq!(config.extend_size, Some(4));

        // +0 with previous tab stop should be allowed
        let config = parse_tabstops("3,+0").unwrap();
        assert_eq!(config.tabstops, vec![3]);
        assert_eq!(config.increment_size, Some(0));

        // /0 with previous tab stop should be allowed
        let config = parse_tabstops("3,/0").unwrap();
        assert_eq!(config.tabstops, vec![3]);
        assert_eq!(config.extend_size, Some(0));
    }

    #[test]
    fn test_next_tabstop_with_increment() {
        use crate::{next_tabstop, parse_tabstops};

        // Test with "3,+6" configuration
        let config = parse_tabstops("3,+6").unwrap();

        // Verify the parsed configuration
        assert_eq!(config.tabstops, vec![3, 9]);
        assert_eq!(config.increment_size, Some(6));

        // Tab stops should be at 3, 9, 15, 21, ...
        assert_eq!(next_tabstop(&config, 0), Some(3)); // 0 → 3
        assert_eq!(next_tabstop(&config, 1), Some(2)); // 1 → 3
        assert_eq!(next_tabstop(&config, 2), Some(1)); // 2 → 3
        assert_eq!(next_tabstop(&config, 3), Some(6)); // 3 → 9
        assert_eq!(next_tabstop(&config, 4), Some(5)); // 4 → 9
        assert_eq!(next_tabstop(&config, 8), Some(1)); // 8 → 9
        assert_eq!(next_tabstop(&config, 9), Some(6)); // 9 → 15
        assert_eq!(next_tabstop(&config, 15), Some(6)); // 15 → 21
    }
}
