// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) adFfmprt, kmerge Ffabm

use clap::{Arg, ArgAction, ArgMatches, Command};
use regex::Regex;
use std::ffi::{OsStr, OsString};
use std::fs::{File, metadata};
use std::io::{self, BufWriter, Read, Write, stderr, stdin, stdout};
use std::num::IntErrorKind;
use std::path::PathBuf;
use std::str::Utf8Error;
use std::string::FromUtf8Error;
use std::time::SystemTime;

use uucore::display::Quotable;
use uucore::error::{UResult, set_exit_code, strip_errno};
use uucore::format_usage;
use uucore::time::{FormatSystemTimeFallback, format, format_system_time};
use uucore::{show_error, translate};

const TAB: char = '\t';
const BACKSPACE: u8 = b'\x08';
const LINES_PER_PAGE: usize = 66;
const LINES_PER_PAGE_FOR_FORM_FEED: usize = 63;
const HEADER_LINES_PER_PAGE: usize = 5;
const TRAILER_LINES_PER_PAGE: usize = 5;
const FILE_STDIN: &str = "-";
const DEFAULT_COLUMN_WIDTH: usize = 72;
const DEFAULT_COLUMN_WIDTH_WITH_S_OPTION: usize = 512;
const DEFAULT_COLUMN_SEPARATOR: &char = &TAB;
const FF: u8 = 0x0C_u8;
const NL: u8 = b'\n';
const MAX_INT_VALUE: usize = i32::MAX as usize;

mod options {
    pub const HEADER: &str = "header";
    pub const DATE_FORMAT: &str = "date-format";
    pub const DOUBLE_SPACE: &str = "double-space";
    pub const NUMBER_LINES: &str = "number-lines";
    pub const FIRST_LINE_NUMBER: &str = "first-line-number";
    pub const PAGES: &str = "pages";
    pub const OMIT_HEADER: &str = "omit-header";
    pub const OMIT_PAGINATION: &str = "omit-pagination";
    pub const PAGE_LENGTH: &str = "length";
    pub const NO_FILE_WARNINGS: &str = "no-file-warnings";
    pub const FORM_FEED: &str = "form-feed";
    pub const COLUMN_WIDTH: &str = "width";
    pub const PAGE_WIDTH: &str = "page-width";
    pub const ACROSS: &str = "across";
    pub const COLUMN_DOWN: &str = "column-down";
    pub const COLUMNS: &str = "columns";
    pub const COLUMN_CHAR_SEPARATOR: &str = "separator";
    pub const COLUMN_STRING_SEPARATOR: &str = "sep-string";
    pub const MERGE: &str = "merge";
    pub const INDENT: &str = "indent";
    pub const JOIN_LINES: &str = "join-lines";
    pub const HELP: &str = "help";
    pub const FILES: &str = "files";
    pub const EXPAND_TABS: &str = "expand-tabs";
}

struct OutputOptions {
    /// Line numbering mode
    number: Option<NumberingMode>,
    header: OsString,
    double_space: bool,
    line_separator: String,
    content_line_separator: String,
    last_modified_time: String,
    start_page: usize,
    end_page: Option<usize>,
    display_header_and_trailer: bool,
    keep_input_form_feeds: bool,
    content_lines_per_page: usize,
    page_separator_char: String,
    column_mode_options: Option<ColumnModeOptions>,
    merge_files_print: Option<usize>,
    /// Number of merged files that could be opened. The others keep their
    /// share of the page width but get no column.
    merge_files_open: usize,
    offset_spaces: usize,
    form_feed_used: bool,
    col_sep_for_printing: String,
    line_width: Option<usize>,
    header_width: usize,
    expand_tabs: Option<ExpandTabsOptions>,
}

/// One line of an input file, annotated with file, page, and line number.
#[derive(Default, Clone)]
struct FileLine {
    file_id: usize,
    page_number: usize,
    /// `None` for a filler cell or an empty page with a form feed.
    line_number: Option<usize>,
    line_content: Vec<u8>,
    /// The line ended at EOF or a form feed instead of a newline.
    unterminated: bool,
    /// Keep the break with its file's last line when merging pages.
    followed_by_form_feed: bool,
}

impl FileLine {
    fn from_buf(
        file_id: usize,
        page_number: usize,
        line_number: usize,
        buf: &[u8],
        options: &OutputOptions,
    ) -> Result<Self, PrError> {
        Ok(Self {
            file_id,
            page_number,
            line_number: Some(line_number),
            line_content: prepare_line(buf, options.expand_tabs.as_ref())?,
            unterminated: false,
            followed_by_form_feed: false,
        })
    }
}

struct PageLine {
    /// `None` for an empty page carrying a form feed.
    line_number: Option<usize>,
    content: Vec<u8>,
    unterminated: bool,
    followed_by_form_feed: bool,
}

struct InputPage {
    page_number: usize,
    lines: Vec<PageLine>,
}

struct ColumnModeOptions {
    columns: usize,
    column_separator: String,
    across_mode: bool,
}

/// Line numbering mode
struct NumberingMode {
    width: usize,
    separator: String,
    first_number: Option<usize>,
}

impl Default for NumberingMode {
    fn default() -> Self {
        Self {
            width: 5,
            separator: TAB.to_string(),
            first_number: None,
        }
    }
}

#[derive(Debug)]
struct ExpandTabsOptions {
    input_char: char,
    width: i32,
}

impl Default for ExpandTabsOptions {
    fn default() -> Self {
        Self {
            width: 8,
            input_char: TAB,
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum PrError {
    #[error("pr: {msg}")]
    EncounteredErrors { msg: String },

    #[error("pr: {}", strip_errno(.0))]
    Read(io::Error),

    #[error("pr: {}", strip_errno(.0))]
    Write(io::Error),

    #[error("pr: {path}: {}", strip_errno(error))]
    ReadPath { path: PathBuf, error: io::Error },

    #[error("pr: {}", translate!("pr-error-integer-overflow"))]
    IntegerOverflow,
}

impl From<FromUtf8Error> for PrError {
    fn from(err: FromUtf8Error) -> Self {
        Self::EncounteredErrors {
            msg: err.to_string(),
        }
    }
}

impl From<Utf8Error> for PrError {
    fn from(err: Utf8Error) -> Self {
        Self::EncounteredErrors {
            msg: err.to_string(),
        }
    }
}

pub fn uu_app() -> Command {
    Command::new("pr")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("pr"))
        .about(translate!("pr-about"))
        .after_help(translate!("pr-after-help"))
        .override_usage(format_usage(&translate!("pr-usage")))
        .infer_long_args(true)
        .args_override_self(true)
        .disable_help_flag(true)
        .arg(
            Arg::new(options::PAGES)
                .long(options::PAGES)
                .help(translate!("pr-help-pages"))
                .value_name("FIRST_PAGE[:LAST_PAGE]"),
        )
        .arg(
            Arg::new(options::HEADER)
                .short('h')
                .long(options::HEADER)
                .help(translate!("pr-help-header"))
                .allow_hyphen_values(true)
                .value_name("STRING"),
        )
        .arg(
            Arg::new(options::DATE_FORMAT)
                .short('D')
                .long(options::DATE_FORMAT)
                .allow_hyphen_values(true)
                .value_name("FORMAT")
                .help(translate!("pr-help-date-format")),
        )
        .arg(
            Arg::new(options::DOUBLE_SPACE)
                .short('d')
                .long(options::DOUBLE_SPACE)
                .help(translate!("pr-help-double-space"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::NUMBER_LINES)
                .short('n')
                .long(options::NUMBER_LINES)
                .help(translate!("pr-help-number-lines"))
                .allow_hyphen_values(true)
                // GNU pr makes -n optional (defaults to width 5, tab).
                .num_args(0..=1)
                .value_name("[char][width]"),
        )
        .arg(
            Arg::new(options::FIRST_LINE_NUMBER)
                .short('N')
                .long(options::FIRST_LINE_NUMBER)
                .help(translate!("pr-help-first-line-number"))
                .allow_hyphen_values(true)
                .value_name("NUMBER"),
        )
        .arg(
            Arg::new(options::OMIT_HEADER)
                .short('t')
                .long(options::OMIT_HEADER)
                .overrides_with(options::OMIT_PAGINATION)
                .help(translate!("pr-help-omit-header"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::OMIT_PAGINATION)
                .short('T')
                .long(options::OMIT_PAGINATION)
                .help(translate!("pr-help-omit-pagination"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PAGE_LENGTH)
                .short('l')
                .long(options::PAGE_LENGTH)
                .help(translate!("pr-help-page-length"))
                .allow_hyphen_values(true)
                .value_name("PAGE_LENGTH"),
        )
        .arg(
            Arg::new(options::NO_FILE_WARNINGS)
                .short('r')
                .long(options::NO_FILE_WARNINGS)
                .help(translate!("pr-help-no-file-warnings"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FORM_FEED)
                .short('F')
                .visible_short_alias('f')
                .long(options::FORM_FEED)
                .help(translate!("pr-help-form-feed"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::COLUMN_WIDTH)
                .short('w')
                .long(options::COLUMN_WIDTH)
                .help(translate!("pr-help-column-width"))
                .allow_hyphen_values(true)
                .value_name("width"),
        )
        .arg(
            Arg::new(options::PAGE_WIDTH)
                .short('W')
                .long(options::PAGE_WIDTH)
                .help(translate!("pr-help-page-width"))
                .allow_hyphen_values(true)
                .value_name("width"),
        )
        .arg(
            Arg::new(options::ACROSS)
                .short('a')
                .long(options::ACROSS)
                .help(translate!("pr-help-across"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            // -b is a no-op for backwards compatibility (column-down is now the default)
            Arg::new(options::COLUMN_DOWN)
                .short('b')
                .hide(true)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::COLUMNS)
                .long(options::COLUMNS)
                .help(translate!("pr-help-columns"))
                .value_name("columns"),
        )
        .arg(
            Arg::new(options::COLUMN_CHAR_SEPARATOR)
                .short('s')
                .long(options::COLUMN_CHAR_SEPARATOR)
                .help(translate!("pr-help-column-char-separator"))
                .value_name("char")
                .num_args(0..=1)
                .default_missing_value("\t"),
        )
        .arg(
            Arg::new(options::COLUMN_STRING_SEPARATOR)
                .short('S')
                .long(options::COLUMN_STRING_SEPARATOR)
                .help(translate!("pr-help-column-string-separator"))
                .value_name("string")
                .num_args(0..=1)
                .default_missing_value(" "),
        )
        .arg(
            Arg::new(options::MERGE)
                .short('m')
                .long(options::MERGE)
                .help(translate!("pr-help-merge"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::INDENT)
                .short('o')
                .long(options::INDENT)
                .help(translate!("pr-help-indent"))
                .allow_hyphen_values(true)
                .value_name("margin"),
        )
        .arg(
            Arg::new(options::JOIN_LINES)
                .short('J')
                .long(options::JOIN_LINES)
                .help(translate!("pr-help-join-lines"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::HELP)
                .long(options::HELP)
                .help(translate!("pr-help-help"))
                .action(ArgAction::Help),
        )
        .arg(
            Arg::new(options::FILES)
                .action(ArgAction::Append)
                .default_value(FILE_STDIN)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::EXPAND_TABS)
                .long(options::EXPAND_TABS)
                .short('e')
                .num_args(1)
                .value_name("[CHAR][WIDTH]")
                .help(translate!("pr-help-expand-tabs")),
        )
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<_> = args.collect();

    let mut command = uu_app();
    // Settle what the options leave to clap's defaults, such as how many
    // values each takes, before the arguments are read against them.
    command.build();
    let (opt_args, operands) = recreate_arguments(&args, &command);

    let matches = uucore::clap_localization::handle_clap_result(command, opt_args)?;

    #[allow(clippy::unwrap_used, reason = "default value is set by clap")]
    let files = matches
        .get_many::<OsString>(options::FILES)
        .map(|v| v.map(OsString::as_os_str).collect::<Vec<_>>())
        .unwrap();

    let file_groups: Vec<_> = if matches.get_flag(options::MERGE) {
        vec![files]
    } else {
        files.into_iter().map(|i| vec![i]).collect()
    };

    for file_group in file_groups {
        let result_options = build_options(&matches, &file_group, &operands);
        let mut options = match result_options {
            Ok(options) => options,
            Err(err) => {
                print_error(&matches, &err);
                return Err(1.into());
            }
        };

        // A file that cannot be opened is reported and skipped, and the
        // remaining files are still printed. Keep each handle so FIFOs and
        // other non-regular inputs are not opened twice.
        let mut opened_files = Vec::with_capacity(file_group.len());
        for path in file_group {
            if path == FILE_STDIN {
                opened_files.push((path, None));
            } else {
                match File::open(path) {
                    Ok(file) => opened_files.push((path, Some(file))),
                    Err(error) => {
                        let path = PathBuf::from(path);
                        print_error(&matches, &PrError::ReadPath { path, error });
                        set_exit_code(1);
                    }
                }
            }
        }
        if opened_files.is_empty() {
            continue;
        }
        options.merge_files_open = opened_files.len();

        let cmd_result = if opened_files.len() == 1 {
            let (path, file) = opened_files.pop().unwrap();
            pr(path, file, &options)
        } else {
            mpr(opened_files, &options)
        };

        if let Err(e) = cmd_result {
            print_error(&matches, &e);
            return Err(1.into());
        }
    }
    Ok(())
}

/// Rewrite arguments before clap parsing, taking out the legacy numeric
/// operands that clap would not know.
fn recreate_arguments(args: &[OsString], cmd: &Command) -> (Vec<OsString>, ColumnPageOperands) {
    let num_regex = Regex::new(r"^[^-]\d*$").unwrap();
    // `-e` ends a cluster of short flags that take no value of their own, as in `-tre`.
    // Options that do take a value are excluded so that `-se` keeps meaning `-s e`.
    let e_regex = Regex::new(r"^-[dtTrFfabmJ]*e$").unwrap();
    let mut arguments = args.to_owned();
    let num_option = args
        .iter()
        .take_while(|arg| *arg != "--")
        .position(|x| x.to_str().is_some_and(|x| x.trim() == "-n"));
    if let Some(pos) = num_option
        && let Some(num_val_opt) = args.get(pos + 1)
        && !num_val_opt.to_str().is_some_and(|s| num_regex.is_match(s))
    {
        let could_be_file = arguments.remove(pos + 1);
        arguments.insert(pos + 1, NumberingMode::default().width.to_string().into());
        arguments.insert(pos + 2, could_be_file);
    }

    // `-e` takes an optional attached argument, which clap cannot express, so it is filled in
    // here. Without it clap would report a missing value for `-tre`, or swallow the following
    // argument, usually a file name, for a bare `-e`. clap also drops the `=` of `-e=VALUE`,
    // yet for `-e` it is the CHAR to expand, so that value is handed over as its own argument.
    let expand_tabs_option = arguments
        .iter()
        .take_while(|arg| *arg != "--")
        .enumerate()
        .find_map(|(pos, value)| {
            let value = value.to_str()?;
            if e_regex.is_match(value.trim()) {
                return Some((pos, vec![format!("{}\t8", value.trim())]));
            }
            let split = value.find("e=")? + 1;
            let (flags, char_value) = value.split_at(split);
            e_regex
                .is_match(flags)
                .then(|| (pos, vec![flags.to_string(), char_value.to_string()]))
        });
    if let Some((pos, replacement)) = expand_tabs_option {
        arguments.splice(pos..=pos, replacement.into_iter().map(OsString::from));
    }

    // Take out the whole-token legacy operands before `--`, keeping the first
    // of each kind. The value of an option is not one, however it looks
    // (`-l -1`, `-w +5`).
    let mut operands = ColumnPageOperands::default();
    let mut clap_args = Vec::with_capacity(arguments.len());
    let mut arguments = arguments.into_iter();
    let mut value_follows = false;
    for arg in arguments.by_ref() {
        if arg == "--" {
            clap_args.push(arg);
            break;
        }
        let is_value = value_follows;
        let text = arg.to_str();
        value_follows = text.is_some_and(|text| takes_next_argument(cmd, text));
        if is_value {
            clap_args.push(arg);
        } else if let Some(digits) = text.and_then(as_column_operand) {
            operands.column.get_or_insert_with(|| digits.to_string());
        } else if let Some(spec) = text.and_then(as_page_operand) {
            operands.page.get_or_insert_with(|| spec.to_string());
        } else {
            clap_args.push(arg);
        }
    }
    clap_args.extend(arguments);
    (clap_args, operands)
}

/// Whether `arg` is an option whose value is the next argument, going by
/// what `cmd` knows of its options.
fn takes_next_argument(cmd: &Command, arg: &str) -> bool {
    let takes_value = |opt: &Arg| {
        opt.get_action().takes_values()
            && opt.get_num_args().is_some_and(|n| n.min_values() >= 1)
            && !opt.is_require_equals_set()
    };
    if let Some(name) = arg.strip_prefix("--") {
        // `--NAME=VALUE` carries its value. `--NAME` may be cut short to a
        // prefix of one option only, as `uu_app()` sets `infer_long_args`,
        // which clap has no getter for.
        if name.is_empty() || name.contains('=') {
            return false;
        }
        let named = |opt: &&Arg| {
            opt.get_long_and_visible_aliases()
                .is_some_and(|longs| longs.contains(&name))
        };
        let prefixed = |opt: &&Arg| {
            opt.get_long_and_visible_aliases()
                .is_some_and(|longs| longs.iter().any(|long| long.starts_with(name)))
        };
        let option = cmd.get_arguments().find(named).or_else(|| {
            let mut options = cmd.get_arguments().filter(prefixed);
            options.next().filter(|_| options.next().is_none())
        });
        return option.is_some_and(takes_value);
    }
    // In a cluster of short options, only the last one can take the next
    // argument: an earlier one has its value attached (`-tl5`).
    let Some(cluster) = arg.strip_prefix('-') else {
        return false;
    };
    let mut chars = cluster.chars();
    while let Some(c) = chars.next() {
        let short = |opt: &&Arg| {
            opt.get_short_and_visible_aliases()
                .is_some_and(|shorts| shorts.contains(&c))
        };
        let Some(opt) = cmd.get_arguments().find(short) else {
            return false;
        };
        if takes_value(opt) {
            return chars.as_str().is_empty();
        }
    }
    false
}

#[derive(Default)]
struct ColumnPageOperands {
    column: Option<String>,
    page: Option<String>,
}

/// Return the digits from a whole-token `-COLUMN` operand.
fn as_column_operand(arg: &str) -> Option<&str> {
    arg.strip_prefix('-')
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Return the spec from a whole-token `+FIRST[:LAST]` operand.
///
/// GNU takes a spec that is not a page range for a file name, and
/// everything else that starts with `+` for a page operand, valid or not.
fn as_page_operand(arg: &str) -> Option<&str> {
    arg.strip_prefix('+')
        .filter(|spec| !matches!(parse_page_spec(spec), Err(PageSpecError::NotARange)))
}

/// Why a `FIRST[:LAST]` page spec gives no page range. The first three are
/// errors in a number; a spec that is not a range is a file name as a `+`
/// operand and an error as `--pages`.
enum PageSpecError {
    NotANumber,
    InvalidSuffix,
    TooLarge,
    NotARange,
}

/// Read `FIRST[:LAST]` the way GNU does: a number is the digits up to the
/// end or to what follows them, and a page range starts at 1 and does not
/// go backwards.
fn parse_page_spec(spec: &str) -> Result<(usize, Option<usize>), PageSpecError> {
    use PageSpecError::{InvalidSuffix, NotANumber, NotARange, TooLarge};
    fn number(part: &str) -> Result<(usize, &str), PageSpecError> {
        // Blanks and one `+` may come before the digits.
        let part = part.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
        let part = part.strip_prefix('+').unwrap_or(part);
        let digits_end = part
            .bytes()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(part.len());
        let (digits, rest) = part.split_at(digits_end);
        if digits.is_empty() {
            return Err(NotANumber);
        }
        match digits.parse::<usize>() {
            Ok(n) => Ok((n, rest)),
            Err(_) if rest.is_empty() => Err(TooLarge),
            Err(_) => Err(InvalidSuffix),
        }
    }
    let (first, rest) = number(spec)?;
    if first == 0 {
        return Err(NotARange);
    }
    let Some(rest) = rest.strip_prefix(':') else {
        return if rest.is_empty() {
            Ok((first, None))
        } else {
            Err(NotARange)
        };
    };
    let (last, rest) = number(rest)?;
    if !rest.is_empty() {
        Err(InvalidSuffix)
    } else if last < first {
        Err(NotARange)
    } else {
        Ok((first, Some(last)))
    }
}

fn print_error(matches: &ArgMatches, err: &PrError) {
    if !matches.get_flag(options::NO_FILE_WARNINGS) {
        let _ = writeln!(stderr(), "{err}");
    }
}

fn value_too_large(option_message: &str, raw: &str) -> String {
    translate!("pr-error-value-too-large", "message" => option_message, "value" => raw.quote())
}

fn out_of_range(option_message: &str, raw: &str) -> String {
    translate!("pr-error-value-out-of-range", "message" => option_message, "value" => raw.quote())
}

/// Whether `raw` is a `-` followed by digits.
fn is_negative_number(raw: &str) -> bool {
    raw.strip_prefix('-')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Parse the value of a numeric option, reported as GNU does: a value that
/// is not a number is quoted after `option_message`, one that does not fit
/// gets the errno text. A leading `+` is accepted.
fn parse_number(raw: &str, option_message: &str) -> Result<usize, PrError> {
    match raw.strip_prefix('+').unwrap_or(raw).parse::<usize>() {
        Ok(n @ ..=MAX_INT_VALUE) => Ok(n),
        Ok(_) => Err(PrError::EncounteredErrors {
            msg: value_too_large(option_message, raw),
        }),
        Err(e) if *e.kind() == IntErrorKind::PosOverflow => Err(PrError::EncounteredErrors {
            msg: value_too_large(option_message, raw),
        }),
        Err(_) => Err(PrError::EncounteredErrors {
            msg: translate!("pr-error-invalid-value", "message" => option_message, "value" => raw.quote()),
        }),
    }
}

/// Like [`parse_number`], for an option that wants a number from 1 up:
/// zero and negative numbers are numbers out of range.
fn parse_positive(raw: &str, option_message: &str) -> Result<usize, PrError> {
    match parse_number(raw, option_message) {
        Ok(0) => Err(PrError::EncounteredErrors {
            msg: out_of_range(option_message, raw),
        }),
        Err(_) if is_negative_number(raw) => Err(PrError::EncounteredErrors {
            msg: out_of_range(option_message, raw),
        }),
        result => result,
    }
}

fn parse_usize(
    matches: &ArgMatches,
    opt: &str,
    option_message: &str,
) -> Option<Result<usize, PrError>> {
    matches
        .get_one::<String>(opt)
        .map(|raw| parse_number(raw, option_message))
}

fn parse_positive_option(
    matches: &ArgMatches,
    opt: &str,
    option_message: &str,
) -> Option<Result<usize, PrError>> {
    matches
        .get_one::<String>(opt)
        .map(|raw| parse_positive(raw, option_message))
}

/// Parse `FIRST[:LAST]` from `--pages` or a `+` operand, named by `option`
/// in the messages, as GNU reports it.
fn parse_page_range(spec: &str, option: &str) -> Result<(usize, Option<usize>), PrError> {
    parse_page_spec(spec).map_err(|err| PrError::EncounteredErrors {
        msg: match err {
            PageSpecError::NotANumber => {
                translate!("pr-error-invalid-pages-argument", "option" => option, "spec" => spec.quote())
            }
            PageSpecError::InvalidSuffix => {
                translate!("pr-error-invalid-pages-suffix", "option" => option, "spec" => spec.quote())
            }
            PageSpecError::TooLarge => {
                translate!("pr-error-pages-argument-too-large", "option" => option, "spec" => spec.quote())
            }
            PageSpecError::NotARange => {
                translate!("pr-error-invalid-pages-range", "range" => spec.quote())
            }
        },
    })
}

fn get_date_format(matches: &ArgMatches) -> String {
    match matches.get_one::<String>(options::DATE_FORMAT) {
        Some(format) => format,
        None => {
            // Replicate behavior from GNU manual.
            if std::env::var("POSIXLY_CORRECT").is_ok()
                // TODO: This needs to be moved to uucore and handled by icu?
                && (std::env::var_os("LC_TIME").as_deref() == Some(OsStr::new("POSIX"))
                    || std::env::var_os("LC_ALL").as_deref() == Some(OsStr::new("POSIX")))
            {
                "%b %e %H:%M %Y"
            } else {
                format::LONG_ISO
            }
        }
    }
    .to_string()
}

#[allow(clippy::cognitive_complexity)]
fn build_options(
    matches: &ArgMatches,
    paths: &[&OsStr],
    operands: &ColumnPageOperands,
) -> Result<OutputOptions, PrError> {
    let form_feed_used = matches.get_flag(options::FORM_FEED);

    let is_merge_mode = matches.get_flag(options::MERGE);

    if is_merge_mode && (matches.contains_id(options::COLUMNS) || operands.column.is_some()) {
        return Err(PrError::EncounteredErrors {
            msg: translate!("pr-error-column-merge-conflict"),
        });
    }

    if is_merge_mode && matches.get_flag(options::ACROSS) {
        return Err(PrError::EncounteredErrors {
            msg: translate!("pr-error-across-merge-conflict"),
        });
    }

    let merge_files_print = if matches.get_flag(options::MERGE) {
        Some(paths.len())
    } else {
        None
    };

    let header = matches.get_one::<String>(options::HEADER).map_or_else(
        || {
            if is_merge_mode || paths[0] == FILE_STDIN {
                OsString::new()
            } else {
                paths[0].to_os_string()
            }
        },
        OsString::from,
    );

    let first_number = parse_usize(
        matches,
        options::FIRST_LINE_NUMBER,
        &translate!("pr-error-invalid-first-line-number"),
    )
    .transpose()?;

    let number = matches
        .get_one::<String>(options::NUMBER_LINES)
        .map(|i| {
            let invalid = |arg: &str| PrError::EncounteredErrors {
                msg: format!(
                    "{}\n{}",
                    translate!("pr-error-invalid-number-argument", "arg" => arg.quote()),
                    translate!("pr-try-help-message")
                ),
            };

            let invalid_too_large = |arg: &str| PrError::EncounteredErrors {
                msg: format!(
                    "{}\n{}",
                    value_too_large(
                        "'-n' extra characters or invalid number in the argument",
                        arg
                    ),
                    translate!("pr-try-help-message")
                ),
            };

            let parse_result = i.parse::<usize>();

            if matches!(
                &parse_result,
                Err(e) if *e.kind() == IntErrorKind::PosOverflow
            ) {
                return Err(invalid_too_large(i));
            }

            let separator = if parse_result.is_err() {
                match i.chars().next() {
                    Some(c) if c.is_ascii() => c.to_string(),
                    Some(_) | None => return Err(invalid(i)),
                }
            } else {
                NumberingMode::default().separator
            };

            let width = match parse_result {
                Ok(res @ ..=MAX_INT_VALUE) => res,
                Ok(_) => return Err(invalid_too_large(i)),
                Err(_) => {
                    let digits = i.get(1..).unwrap_or_default();
                    match digits.parse::<usize>() {
                        Ok(res @ ..=MAX_INT_VALUE) => res,
                        Ok(_) => return Err(invalid_too_large(digits)),
                        Err(e) if *e.kind() == IntErrorKind::PosOverflow => {
                            return Err(invalid_too_large(digits));
                        }
                        Err(_) => NumberingMode::default().width,
                    }
                }
            };

            Ok(NumberingMode {
                width,
                separator,
                first_number,
            })
        })
        .transpose()?
        .or_else(|| {
            matches
                .contains_id(options::NUMBER_LINES)
                .then(|| NumberingMode {
                    first_number,
                    ..NumberingMode::default()
                })
        });

    let expand_tabs = matches
        .get_one::<String>(options::EXPAND_TABS)
        .map(|s| {
            s.chars()
                .next()
                .map_or(Ok(ExpandTabsOptions::default()), |c| {
                    let invalid = |arg: &str| PrError::EncounteredErrors {
                        msg: format!(
                            "{}\n{}",
                            translate!("pr-error-invalid-expand-tab-argument", "arg" => arg.quote()),
                            translate!("pr-try-help-message")
                        ),
                    };
                    if c.is_ascii_digit() {
                        let width: i32 = s.parse().map_err(|_e| invalid(s))?;
                        if width <= 0 {
                            return Err(invalid(s));
                        }
                        Ok(ExpandTabsOptions {
                            input_char: TAB,
                            width,
                        })
                    } else if !c.is_ascii() {
                        Err(invalid(s))
                    } else if s.len() > 1 {
                        let width: i32 = s[1..].parse().map_err(|_e| invalid(&s[1..]))?;
                        if width <= 0 {
                            return Err(invalid(&s[1..]));
                        }
                        Ok(ExpandTabsOptions {
                            input_char: c,
                            width,
                        })
                    } else {
                        Ok(ExpandTabsOptions {
                            input_char: c,
                            width: 8,
                        })
                    }
                })
        })
        .transpose()?;

    let double_space = matches.get_flag(options::DOUBLE_SPACE);

    let content_line_separator = if double_space {
        "\n".repeat(2)
    } else {
        "\n".to_string()
    };

    let line_separator = "\n".to_string();

    let last_modified_time = {
        let time = if is_merge_mode || paths[0] == FILE_STDIN {
            Some(SystemTime::now())
        } else {
            metadata(paths.first().unwrap())
                .ok()
                .and_then(|i| i.modified().ok())
        };
        time.and_then(|time| {
            let mut v = Vec::new();
            format_system_time(
                &mut v,
                time,
                &get_date_format(matches),
                FormatSystemTimeFallback::Integer,
            )
            .ok()
            .map(|()| String::from_utf8_lossy(&v).to_string())
        })
        .unwrap_or_default()
    };

    // +page option is less priority than --pages
    let plus_range = operands
        .page
        .as_deref()
        .map(|spec| parse_page_range(spec, "+"))
        .transpose()?;
    let (start_page, end_page) = match matches.get_one::<String>(options::PAGES) {
        Some(spec) => parse_page_range(spec, "--pages")?,
        None => plus_range.unwrap_or((1, None)),
    };

    let omit_header = matches.get_flag(options::OMIT_HEADER);
    let omit_pagination = matches.get_flag(options::OMIT_PAGINATION);
    let default_lines_per_page = if form_feed_used && !omit_header && !omit_pagination {
        LINES_PER_PAGE_FOR_FORM_FEED
    } else {
        LINES_PER_PAGE
    };

    let page_length = parse_positive_option(
        matches,
        options::PAGE_LENGTH,
        &translate!("pr-error-invalid-page-length"),
    )
    .unwrap_or(Ok(default_lines_per_page))?;

    // A page too short for the header and trailer implies -t.
    let margins = HEADER_LINES_PER_PAGE + TRAILER_LINES_PER_PAGE;
    let keep_input_form_feeds = omit_header || page_length <= margins;
    let display_header_and_trailer = !keep_input_form_feeds && !omit_pagination;
    let content_lines_per_page = if display_header_and_trailer {
        page_length - margins
    } else {
        page_length
    };

    let page_separator_char = if matches.get_flag(options::FORM_FEED) {
        let bytes = vec![FF];
        String::from_utf8(bytes).unwrap()
    } else {
        "\n".to_string()
    };

    let across_mode = matches.get_flag(options::ACROSS);

    let column_separator = match matches.get_one::<String>(options::COLUMN_STRING_SEPARATOR) {
        Some(x) => Some(x),
        None => matches.get_one::<String>(options::COLUMN_CHAR_SEPARATOR),
    }
    .map_or_else(|| DEFAULT_COLUMN_SEPARATOR.to_string(), ToString::to_string);

    let default_column_width = if matches.contains_id(options::COLUMN_WIDTH)
        && matches.contains_id(options::COLUMN_CHAR_SEPARATOR)
    {
        DEFAULT_COLUMN_WIDTH_WITH_S_OPTION
    } else {
        DEFAULT_COLUMN_WIDTH
    };

    let column_width = parse_positive_option(
        matches,
        options::COLUMN_WIDTH,
        &translate!("pr-error-invalid-column-width"),
    )
    .unwrap_or(Ok(default_column_width))?;

    let given_page_width = parse_positive_option(
        matches,
        options::PAGE_WIDTH,
        &translate!("pr-error-invalid-page-width"),
    )
    .transpose()?;
    // -J leaves the lines alone, so the page width only sizes the header.
    let page_width = if matches.get_flag(options::JOIN_LINES) {
        None
    } else {
        given_page_width
    };

    // --columns has more priority than -column
    let column_option_value = match matches.get_one::<String>(options::COLUMNS) {
        Some(raw) => Some(parse_positive(
            raw,
            &translate!("pr-error-invalid-number-of-columns"),
        )?),
        None => operands
            .column
            .as_deref()
            .map(|digits| parse_positive(digits, &translate!("pr-error-invalid-number-of-columns")))
            .transpose()?,
    };

    let column_mode_options = column_option_value.map(|columns| ColumnModeOptions {
        columns,
        column_separator: column_separator.clone(),
        across_mode,
    });

    // Store the count. Spaces are streamed at print time to avoid huge allocations.
    let offset_spaces = match matches.get_one::<String>(options::INDENT) {
        None => 0,
        Some(raw) => {
            let option_message = translate!("pr-error-invalid-line-offset");
            match parse_number(raw, &option_message) {
                // A negative margin is reported like one that does not fit;
                // a negative zero is zero.
                Err(_) if is_negative_number(raw) => {
                    if raw.parse::<i64>() != Ok(0) {
                        return Err(PrError::EncounteredErrors {
                            msg: value_too_large(&option_message, raw),
                        });
                    }
                    0
                }
                result => result?,
            }
        }
    };

    let join_lines = matches.get_flag(options::JOIN_LINES);

    let col_sep_for_printing = column_mode_options.as_ref().map_or_else(
        || {
            merge_files_print
                .map(|_k| column_separator.clone())
                .unwrap_or_default()
        },
        |i| i.column_separator.clone(),
    );

    let columns_to_print =
        merge_files_print.unwrap_or_else(|| column_mode_options.as_ref().map_or(1, |i| i.columns));

    // Like GNU pr, -s without -w or -W merges files unpadded and untruncated.
    let merge_with_char_separator = merge_files_print.is_some()
        && matches.contains_id(options::COLUMN_CHAR_SEPARATOR)
        && !matches.contains_id(options::COLUMN_WIDTH)
        && !matches.contains_id(options::PAGE_WIDTH);

    let line_width = if join_lines || merge_with_char_separator {
        None
    } else if columns_to_print > 1 {
        // -W takes precedence over -w for both columns and merged files.
        Some(page_width.unwrap_or(column_width))
    } else {
        page_width
    };

    Ok(OutputOptions {
        number,
        header,
        double_space,
        line_separator,
        content_line_separator,
        last_modified_time,
        start_page,
        end_page,
        display_header_and_trailer,
        keep_input_form_feeds,
        content_lines_per_page,
        page_separator_char,
        column_mode_options,
        merge_files_print,
        merge_files_open: paths.len(),
        offset_spaces,
        form_feed_used,
        col_sep_for_printing,
        line_width,
        header_width: given_page_width.unwrap_or(column_width),
        expand_tabs,
    })
}

/// Read the entire contents of the given input into memory.
///
/// If `file` is `None`, then read from stdin.
fn read_to_end(name: &OsStr, file: Option<File>) -> Result<Vec<u8>, PrError> {
    let mut buf = vec![];
    match file {
        Some(mut f) => {
            f.read_to_end(&mut buf).map_err(|error| PrError::ReadPath {
                path: PathBuf::from(name),
                error,
            })?;
        }
        None => {
            stdin().read_to_end(&mut buf).map_err(PrError::Read)?;
        }
    }
    Ok(buf)
}

fn should_use_streaming_pr(file: Option<&File>, options: &OutputOptions) -> bool {
    let is_simple_layout = options.number.is_none()
        && options.expand_tabs.is_none()
        && options.column_mode_options.is_none()
        && options.merge_files_print.is_none()
        && options.line_width.is_none()
        && options.offset_spaces == 0;

    if !is_simple_layout {
        return false;
    }

    match file {
        Some(file) => file.metadata().is_ok_and(|meta| !meta.file_type().is_file()),
        None => should_stream_stdin(),
    }
}

#[cfg(any(unix, target_os = "wasi"))]
fn should_stream_stdin() -> bool {
    rustix::fs::fstat(stdin())
        .is_ok_and(|stat| !rustix::fs::FileType::from_raw_mode(stat.st_mode).is_file())
}

#[cfg(not(any(unix, target_os = "wasi")))]
fn should_stream_stdin() -> bool {
    // Platforms without this stdin type detection, including Windows,
    // still read piped stdin entirely into memory.
    false
}

fn write_page_header(out: &mut impl Write, options: &OutputOptions, page: usize) -> io::Result<()> {
    let line_separator = options.line_separator.as_bytes();
    if let Some(header_line) = header_content(options, page) {
        // The header is a blank line, another blank line, the header text and
        // two more blank lines. The left margin goes on the first blank line
        // and on the header text line, and is streamed rather than allocated.
        write_offset_spaces(out, options.offset_spaces)?;
        out.write_all(line_separator)?;
        out.write_all(line_separator)?;
        write_offset_spaces(out, options.offset_spaces)?;
        out.write_all(&header_line)?;
        out.write_all(line_separator)?;
        out.write_all(line_separator)?;
        out.write_all(line_separator)?;
    }
    Ok(())
}

fn write_page_trailer(
    out: &mut impl Write,
    options: &OutputOptions,
    print_form_feed: bool,
) -> io::Result<()> {
    let line_separator = options.line_separator.as_bytes();
    let trailer = trailer_content(options);
    for (index, line) in trailer.iter().enumerate() {
        out.write_all(line.as_bytes())?;
        if index + 1 != trailer.len() {
            out.write_all(line_separator)?;
        }
    }
    if options.display_header_and_trailer {
        out.write_all(options.page_separator_char.as_bytes())?;
    } else if print_form_feed {
        out.write_all(&[FF])?;
    }
    Ok(())
}

fn write_stream_page(
    out: &mut impl Write,
    options: &OutputOptions,
    page: &InputPage,
    streamed_lines: Option<usize>,
    line_column: &mut u64,
) -> io::Result<()> {
    if streamed_lines.is_none() {
        write_page_header(out, options, page.page_number + 1)?;
    }
    let (print_columns, print_form_feed) = if options.display_header_and_trailer {
        (true, false)
    } else {
        page.lines
            .iter()
            .fold((false, false), |(text, feed), line| {
                (
                    text || line.line_number.is_some(),
                    feed || line.followed_by_form_feed,
                )
            })
    };
    if print_columns {
        write_stream_lines(
            out,
            options,
            &page.lines[streamed_lines.unwrap_or(0)..],
            line_column,
        )?;
    }

    if options.display_header_and_trailer && !options.form_feed_used {
        // Pad the final rows just as write_columns does for buffered pages.
        for _ in page.lines.len()..text_lines_per_page(options) {
            out.write_all(options.content_line_separator.as_bytes())?;
        }
    }
    write_page_trailer(out, options, print_form_feed)
}

/// Write streaming line bytes while dropping backspaces at column 0.
fn write_stream_bytes(out: &mut impl Write, bytes: &[u8], column: &mut u64) -> io::Result<()> {
    let has_backspace = memchr::memchr(BACKSPACE, bytes).is_some();
    if !has_backspace {
        for &byte in bytes {
            if byte == TAB as u8 {
                *column += 8 - *column % 8;
            } else if byte.is_ascii_graphic() || byte == b' ' {
                *column += 1;
            }
        }
        return out.write_all(bytes);
    }

    let mut filtered = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        if byte == TAB as u8 {
            *column += 8 - *column % 8;
        } else if byte == BACKSPACE {
            if *column == 0 {
                continue;
            }
            *column -= 1;
        } else if byte.is_ascii_graphic() || byte == b' ' {
            *column += 1;
        }
        filtered.push(byte);
    }
    out.write_all(&filtered)
}

fn write_stream_lines(
    out: &mut impl Write,
    options: &OutputOptions,
    lines: &[PageLine],
    line_column: &mut u64,
) -> io::Result<()> {
    for line in lines {
        if line.line_number.is_none() {
            continue;
        }
        write_stream_bytes(out, &line.content, line_column)?;
        *line_column = 0;
        out.write_all(content_line_ending(options, line.unterminated))?;
    }
    Ok(())
}

fn pr_stream_simple_with_reader<R: Read>(
    mut reader: R,
    options: &OutputOptions,
) -> Result<i32, PrError> {
    let out = stdout();
    let mut out = BufWriter::new(out.lock());
    let mut page_builder = PageBuilder::new(options);
    // Some means the header and this many complete lines have been written.
    let mut streamed_lines = None;
    let mut line_column = 0_u64;

    let mut buf = [0_u8; 8192];
    loop {
        let n = reader.read(&mut buf).map_err(PrError::Read)?;
        if n == 0 {
            break;
        }

        for page in page_builder.push_chunk(&buf[..n]) {
            write_stream_page(
                &mut out,
                options,
                &page,
                streamed_lines.take(),
                &mut line_column,
            )
            .map_err(PrError::Write)?;
        }

        if let Some(pending) = page_builder.take_pending_for_streaming()
            && page_builder.current_page_in_range()
        {
            if streamed_lines.is_none() {
                write_page_header(&mut out, options, page_builder.page_number + 1)
                    .map_err(PrError::Write)?;
            }
            // Complete lines from this chunk must precede the partial line.
            write_stream_lines(
                &mut out,
                options,
                &page_builder.page[streamed_lines.unwrap_or(0)..],
                &mut line_column,
            )
            .map_err(PrError::Write)?;
            streamed_lines = Some(page_builder.page.len());
            write_stream_bytes(&mut out, &pending, &mut line_column).map_err(PrError::Write)?;
        }

        if page_builder.should_stop() {
            break;
        }
    }

    if !page_builder.should_stop()
        && let Some(page) = page_builder.finish()
    {
        write_stream_page(&mut out, options, &page, streamed_lines, &mut line_column)
            .map_err(PrError::Write)?;
    }

    out.flush().map_err(PrError::Write)?;
    Ok(0)
}

fn pr_stream_simple(path: &OsStr, file: File, options: &OutputOptions) -> Result<i32, PrError> {
    pr_stream_simple_with_reader(file, options).map_err(|error| match error {
        PrError::Read(error) => PrError::ReadPath {
            path: PathBuf::from(path),
            error,
        },
        other => other,
    })
}

/// Expand input tabs and keep backspaces within the current text column.
fn prepare_line(buf: &[u8], tabs: Option<&ExpandTabsOptions>) -> Result<Vec<u8>, PrError> {
    if tabs.is_none() && memchr::memchr(BACKSPACE, buf).is_none() {
        return Ok(buf.to_vec());
    }

    // The input position can move backward even as the output buffer grows.
    let mut column = 0_u64;
    let runs = buf.iter().map(move |&byte| {
        let tab_width = match tabs {
            Some(tabs) if byte == tabs.input_char as u8 => tabs.width as u64,
            _ if byte == TAB as u8 => 8,
            _ => 0,
        };
        if tab_width != 0 {
            let spaces = tab_width - column % tab_width;
            column += spaces;
            if tabs.is_some() {
                return (b' ', spaces as usize);
            }
        } else if byte == BACKSPACE {
            if column == 0 {
                return (byte, 0);
            }
            column -= 1;
        } else if byte.is_ascii_graphic() || byte == b' ' {
            column += 1;
        }
        (byte, 1)
    });

    // Measure unusually large expansions before allocating any of their output.
    let mut capacity = buf.len();
    if let Some(tabs) = tabs
        && buf.len().saturating_mul((tabs.width as usize).max(8)) > MAX_INT_VALUE
    {
        capacity = runs
            .clone()
            .try_fold(0_i32, |len, (_, count)| len.checked_add(count as i32))
            .ok_or(PrError::IntegerOverflow)? as usize;
    }

    let mut result = Vec::with_capacity(capacity);
    for (byte, count) in runs {
        result.extend(std::iter::repeat_n(byte, count));
    }
    Ok(result)
}

fn pr(path: &OsStr, file: Option<File>, options: &OutputOptions) -> Result<i32, PrError> {
    if should_use_streaming_pr(file.as_ref(), options) {
        return match file {
            Some(file) => pr_stream_simple(path, file, options),
            None => pr_stream_simple_with_reader(stdin(), options),
        };
    }

    // Read the entire contents of the file into a buffer.
    //
    // TODO Read incrementally.
    let buf = read_to_end(path, file)?;

    let mut writer = stdout().lock();
    let (pages, page_count) = get_pages(options, 0, &buf)?;
    if options.start_page > page_count {
        show_error!(
            "{}",
            translate!(
                "pr-error-starting-page-exceeds-page-count",
                "start" => options.start_page,
                "count" => page_count
            )
        );
        return Ok(0);
    }

    // Split the text into pages, and then print each line in each page.
    for page_with_page_number in pages {
        let page_number = page_with_page_number.0 + 1;
        let page = page_with_page_number.1;
        write_page(&mut writer, &page, options, page_number).map_err(PrError::Write)?;
    }

    Ok(0)
}

struct PageBuilder<'a> {
    options: &'a OutputOptions,
    lines_needed_per_page: usize,
    line_number: usize,
    page_number: usize,
    next_column: usize,
    page: Vec<PageLine>,
    pending: Vec<u8>,
    current_line_has_content: bool,
    last_delimiter: Option<u8>,
}

impl<'a> PageBuilder<'a> {
    fn new(options: &'a OutputOptions) -> Self {
        Self {
            options,
            lines_needed_per_page: lines_to_read_for_page(options),
            line_number: get_start_line_number(options),
            page_number: 0,
            // The first page has no preceding break to skip.
            next_column: get_columns(options),
            page: Vec::new(),
            pending: Vec::new(),
            current_line_has_content: false,
            last_delimiter: None,
        }
    }

    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<InputPage> {
        let mut pages = Vec::new();
        let mut prev = 0;

        for index in memchr::memchr2_iter(FF, NL, chunk) {
            self.pending.extend_from_slice(&chunk[prev..index]);
            prev = index + 1;
            let delimiter = chunk[index];
            let form_feed = delimiter == FF;
            let prev_delimiter = self.last_delimiter;
            self.last_delimiter = Some(delimiter);

            let line_is_empty = self.pending.is_empty() && !self.current_line_has_content;
            // A newline immediately following a form feed is part of the break.
            if !form_feed && line_is_empty && matches!(prev_delimiter, Some(FF)) {
                continue;
            }
            let column_start =
                take_column_start(self.options, &mut self.next_column, self.page.len());
            if column_start && form_feed && line_is_empty {
                continue;
            }

            // A form feed on its own ends a page without adding a numbered
            // blank line in headerless output.
            let blank_body = self.options.display_header_and_trailer
                && (prev_delimiter.is_none() || matches!(prev_delimiter, Some(FF)));
            if !form_feed || !line_is_empty || blank_body {
                self.push_pending_line(form_feed);
                self.line_number += 1;
            }
            if !form_feed {
                if self.page.len() < self.lines_needed_per_page {
                    continue;
                }
                if !self.options.display_header_and_trailer {
                    self.next_column = 0;
                }
            } else if self.options.keep_input_form_feeds {
                if let Some(last) = self.page.last_mut() {
                    last.followed_by_form_feed = true;
                } else {
                    // Empty pages need a cell to carry the break through merge
                    // mode, but it must not print a row or use a line number.
                    self.page.push(PageLine {
                        line_number: None,
                        content: Vec::new(),
                        unterminated: false,
                        followed_by_form_feed: true,
                    });
                }
            }
            if let Some(page) = self.finish_page() {
                pages.push(page);
            }
        }

        self.pending.extend_from_slice(&chunk[prev..]);
        if !self.pending.is_empty() {
            self.last_delimiter = None;
        }

        pages
    }

    fn finish(&mut self) -> Option<InputPage> {
        if !self.pending.is_empty() || self.current_line_has_content {
            self.push_pending_line(true);
        }

        if self.page.is_empty() {
            None
        } else {
            self.finish_page()
        }
    }

    fn should_stop(&self) -> bool {
        self.options
            .end_page
            .is_some_and(|end| self.page_number >= end)
    }

    fn current_page_in_range(&self) -> bool {
        self.page_is_in_range(self.page_number)
    }

    fn take_pending_for_streaming(&mut self) -> Option<Vec<u8>> {
        if self.pending.is_empty() {
            None
        } else {
            self.current_line_has_content = true;
            self.last_delimiter = None;
            Some(std::mem::take(&mut self.pending))
        }
    }

    fn push_pending_line(&mut self, unterminated: bool) {
        self.page.push(PageLine {
            line_number: Some(self.line_number),
            content: std::mem::take(&mut self.pending),
            unterminated,
            followed_by_form_feed: false,
        });
        self.current_line_has_content = false;
    }

    fn finish_page(&mut self) -> Option<InputPage> {
        let page_number = self.page_number;
        let lines = std::mem::take(&mut self.page);
        self.page_number += 1;

        if self.page_is_in_range(page_number) {
            Some(InputPage { page_number, lines })
        } else {
            // An explicit -N starts numbering on the first printed page.
            if let Some(first_number) = self.options.number.as_ref().and_then(|n| n.first_number) {
                self.line_number = first_number;
            }
            None
        }
    }

    fn page_is_in_range(&self, page_number: usize) -> bool {
        self.options.start_page <= page_number + 1
            && self.options.end_page.is_none_or(|end| page_number < end)
    }
}

/// A page of lines, along with its page number.
type NumberedPage = (usize, Vec<FileLine>);

/// After a full page, each column can start with one redundant form feed.
/// Consume the column start even if the first line has no form feed.
fn take_column_start(options: &OutputOptions, next_column: &mut usize, line: usize) -> bool {
    if *next_column >= get_columns(options) {
        return false;
    }

    // Across the page, the first row starts every column. Down the page,
    // the starts are a full column apart.
    let start = match &options.column_mode_options {
        Some(columns) if columns.across_mode => *next_column,
        _ => *next_column * text_lines_per_page(options),
    };
    if line != start {
        return false;
    }
    *next_column += 1;
    true
}

/// Group lines of a file into pages.
///
/// Returns a list of the form `(page_num, lines)` and the total page count.
fn get_pages(
    options: &OutputOptions,
    file_id: usize,
    buf: &[u8],
) -> Result<(Vec<NumberedPage>, usize), PrError> {
    let mut builder = PageBuilder::new(options);
    let mut pages = builder.push_chunk(buf);
    let page_count = builder.page_number + 1;
    pages.extend(builder.finish());

    let pages = pages
        .into_iter()
        .map(|page| {
            let lines = page
                .lines
                .into_iter()
                .map(|line| {
                    let mut file_line = match line.line_number {
                        Some(line_number) => FileLine::from_buf(
                            file_id,
                            page.page_number,
                            line_number,
                            &line.content,
                            options,
                        )?,
                        None => FileLine {
                            file_id,
                            page_number: page.page_number,
                            ..FileLine::default()
                        },
                    };
                    file_line.unterminated = line.unterminated;
                    file_line.followed_by_form_feed = line.followed_by_form_feed;
                    Ok(file_line)
                })
                .collect::<Result<_, PrError>>()?;
            Ok((page.page_number, lines))
        })
        .collect::<Result<_, PrError>>()?;

    Ok((pages, page_count))
}

/// Key used to group lines together according to their file and page number.
fn group_key(num_files: usize, line: &FileLine) -> usize {
    (line.page_number + 1) * num_files + line.file_id
}

/// Group each line by its file and page number.
///
/// The input list of `lines` must be already sorted according to the
/// `group_key`.
fn group_lines(num_files: usize, lines: Vec<FileLine>) -> Vec<(usize, Vec<FileLine>)> {
    let mut result: Vec<(usize, Vec<FileLine>)> = vec![];
    let mut current_key: Option<usize> = None;
    let mut current_group: Vec<FileLine> = vec![];

    for file_line in lines {
        match current_key {
            None => {
                current_key = Some(group_key(num_files, &file_line));
                current_group.push(file_line);
            }
            Some(key) if group_key(num_files, &file_line) == key => {
                current_group.push(file_line);
            }
            Some(key) => {
                result.push((key, std::mem::take(&mut current_group)));
                current_key = Some(group_key(num_files, &file_line));
                current_group.push(file_line);
            }
        }
    }
    if let Some(k) = current_key {
        result.push((k, current_group));
    }
    result
}

/// Group each line by its file and page number.
///
/// Each group can then be merged into columns of a single page.
fn get_file_line_groups(
    options: &OutputOptions,
    inputs: Vec<(&OsStr, Option<File>)>,
) -> Result<Vec<(usize, Vec<FileLine>)>, PrError> {
    let num_files = inputs.len();
    let mut all_lines = vec![];
    for (file_id, (path, file)) in inputs.into_iter().enumerate() {
        // Read the entire contents of the file into a buffer.
        //
        // TODO Read incrementally.
        let buf = read_to_end(path, file)?;

        // Split the text into pages and collect each line for
        // subsequent grouping.
        let (pages, _) = get_pages(options, file_id, &buf)?;
        for (_, mut page) in pages {
            all_lines.append(&mut page);
        }
    }
    // Sort each line by group number and then by line number.
    all_lines.sort_by_key(|l| (group_key(num_files, l), l.line_number));

    Ok(group_lines(num_files, all_lines))
}

fn mpr(inputs: Vec<(&OsStr, Option<File>)>, options: &OutputOptions) -> Result<i32, PrError> {
    let file_line_groups = get_file_line_groups(options, inputs)?;

    if file_line_groups.is_empty() {
        return Ok(0);
    }

    let mut writer = stdout().lock();
    let start_page = options.start_page;
    let mut lines = Vec::new();
    let mut page_counter = start_page;

    for (_key, file_line_group) in file_line_groups {
        for file_line in file_line_group {
            let new_page_number = file_line.page_number + 1;
            if page_counter != new_page_number {
                write_page(&mut writer, &lines, options, page_counter).map_err(PrError::Write)?;
                lines = Vec::new();
                page_counter = new_page_number;
            }
            lines.push(file_line);
        }
    }

    write_page(&mut writer, &lines, options, page_counter).map_err(PrError::Write)?;

    Ok(0)
}

fn write_page(
    writer: &mut impl Write,
    lines: &[FileLine],
    options: &OutputOptions,
    page: usize,
) -> io::Result<()> {
    write_page_header(writer, options, page)?;

    let (print_columns, print_form_feed) = if options.display_header_and_trailer {
        (true, false)
    } else {
        // In merge mode the text and the form feed may come from different files.
        lines.iter().fold((false, false), |(text, feed), line| {
            (
                text || line.line_number.is_some(),
                feed || line.followed_by_form_feed,
            )
        })
    };
    if print_columns {
        write_columns(writer, lines, options)?;
    }

    write_page_trailer(writer, options, print_form_feed)?;
    writer.flush()
}

/// Group the lines of the input file in columns read left-to-right.
fn to_table_across(
    content_lines_per_page: usize,
    columns: usize,
    lines: &[FileLine],
) -> Vec<Vec<Option<&FileLine>>> {
    (0..content_lines_per_page)
        .map(|i| (0..columns).map(|j| lines.get(i * columns + j)).collect())
        .collect()
}

/// Group the lines of the input files in columns, one column per file.
fn to_table_merged(
    content_lines_per_page: usize,
    columns: usize,
    filled_lines: Vec<Option<&FileLine>>,
) -> Vec<Vec<Option<&FileLine>>> {
    (0..content_lines_per_page)
        .map(|i| {
            (0..columns)
                .map(|j| {
                    *filled_lines
                        .get(content_lines_per_page * j + i)
                        .unwrap_or(&None)
                })
                .collect()
        })
        .collect()
}

/// Group lines of the file in columns, going top-to-bottom then left-to-right.
///
/// This function should be applied when there are more lines than the
/// total number of cells in the table.
fn to_table(
    content_lines_per_page: usize,
    columns: usize,
    lines: &[FileLine],
) -> Vec<Vec<Option<&FileLine>>> {
    (0..content_lines_per_page)
        .map(|i| {
            (0..columns)
                .map(|j| lines.get(content_lines_per_page * j + i))
                .collect()
        })
        .collect()
}

/// Group lines of the file in columns, going top-to-bottom then left-to-right.
///
/// This function should be applied when there are fewer lines than the
/// total number of cells in the table.
///
/// The lines are spread over the columns the way `pr` fills a page it cannot
/// fill completely: every column takes the ceiling of what is still unplaced
/// divided by the number of columns left to fill, so the leftmost columns are
/// the long ones and no line is left over.
fn to_table_short_file(
    content_lines_per_page: usize,
    columns: usize,
    lines: &[FileLine],
) -> Vec<Vec<Option<&FileLine>>> {
    let mut bounds = Vec::with_capacity(columns + 1);
    bounds.push(0);
    let mut placed = 0;
    for column in 0..columns {
        placed += (lines.len() - placed).div_ceil(columns - column);
        bounds.push(placed);
    }

    let num_rows = (0..columns)
        .map(|j| bounds[j + 1] - bounds[j])
        .max()
        .unwrap_or(0);
    let mut table: Vec<Vec<_>> = (0..num_rows)
        .map(|i| {
            (0..columns)
                .map(|j| {
                    let index = bounds[j] + i;
                    (index < bounds[j + 1]).then(|| &lines[index])
                })
                .collect()
        })
        .collect();
    // Fill the rest with Nones.
    for _ in num_rows..content_lines_per_page {
        table.push(vec![None; columns]);
    }
    table
}

/// Write `n` space characters to `out` in fixed-size chunks, so the indent is
/// streamed rather than allocated up front.
fn write_offset_spaces(out: &mut impl Write, mut n: usize) -> io::Result<()> {
    const SPACES: [u8; 256] = [b' '; 256];
    while n > 0 {
        let chunk = n.min(SPACES.len());
        out.write_all(&SPACES[..chunk])?;
        n -= chunk;
    }
    Ok(())
}

#[allow(clippy::cognitive_complexity)]
fn write_columns(
    writer: &mut impl Write,
    lines: &[FileLine],
    options: &OutputOptions,
) -> io::Result<()> {
    let content_lines_per_page = text_lines_per_page(options);

    let columns = options
        .merge_files_print
        .unwrap_or_else(|| get_columns(options));
    let line_width = options.line_width;
    let feed_line_present = options.form_feed_used;
    let mut not_found_break = false;

    let across_mode = options
        .column_mode_options
        .as_ref()
        .is_some_and(|i| i.across_mode);

    let mut filled_lines: Vec<Option<&FileLine>> = Vec::new();
    if options.merge_files_print.is_some() {
        let mut offset = 0;
        for col in 0..columns {
            let mut inserted = 0;
            for line in &lines[offset..] {
                if line.file_id != col {
                    break;
                }
                filled_lines.push(Some(line));
                inserted += 1;
            }
            offset += inserted;

            for _i in inserted..content_lines_per_page {
                filled_lines.push(None);
            }
        }
    }

    // Group the flat list of lines into a 2-dimensional table of
    // cells, where each row will be printed as a single line in the
    // output.
    let merge = options.merge_files_print.is_some();
    let table = if merge {
        to_table_merged(content_lines_per_page, columns, filled_lines)
    } else if across_mode {
        to_table_across(content_lines_per_page, columns, lines)
    } else if lines.len() < (content_lines_per_page * columns) {
        to_table_short_file(content_lines_per_page, columns, lines)
    } else {
        to_table(content_lines_per_page, columns, lines)
    };

    let blank_line = FileLine::default();
    // Without a page trailer there is nothing to pad the page out to.
    let no_trailer = feed_line_present || !options.display_header_and_trailer;
    for row in table {
        let row = if merge {
            &row[..options.merge_files_open]
        } else {
            &row[..]
        };
        // Merged files are padded with empty cells to fill the page. Once every
        // file has run out, the rest of the page is filled with empty lines like
        // GNU pr, unless there is no trailer, in which case nothing is left to
        // print.
        if merge && row.iter().all(Option::is_none) {
            if no_trailer {
                break;
            }
            writer.write_all(options.content_line_separator.as_bytes())?;
            continue;
        }
        // On a page that is not completely filled the last row stops part way
        // through, and its final cell must not be followed by a column
        // separator. Merging prints an empty cell for every column instead, so
        // there the row always spans the full width.
        let indexes = if merge {
            row.len()
        } else {
            row.iter().take_while(|cell| cell.is_some()).count()
        };
        let mut cells_written = 0;
        for (i, cell) in row.iter().enumerate() {
            let line_to_print = match cell {
                None if options.merge_files_print.is_some() => &blank_line,
                None => {
                    not_found_break = true;
                    break;
                }
                Some(file_line) => file_line,
            };

            // Like GNU pr, the margin is written once per line, before the
            // first column.
            if i == 0 {
                write_offset_spaces(writer, options.offset_spaces)?;
            }
            writer.write_all(&get_line_for_printing(
                options,
                line_to_print,
                columns,
                i,
                line_width,
                indexes,
            ))?;
            cells_written += 1;
        }
        // The last row of a partly filled page has content in its leading
        // columns and nothing in the rest, so it still needs to be terminated.
        // Only a row without any content at all means the page ran out.
        if cells_written == 0 && not_found_break && no_trailer {
            break;
        }
        let single_unterminated =
            !merge && columns == 1 && matches!(row.first(), Some(Some(line)) if line.unterminated);
        writer.write_all(content_line_ending(options, single_unterminated))?;
    }

    Ok(())
}

fn content_line_ending(options: &OutputOptions, single_unterminated: bool) -> &[u8] {
    // Without headers and trailers, -d omits the extra blank line after
    // an unterminated input line in single-column output.
    if single_unterminated && !options.display_header_and_trailer {
        b"\n"
    } else {
        options.content_line_separator.as_bytes()
    }
}

fn get_line_for_printing(
    options: &OutputOptions,
    file_line: &FileLine,
    columns: usize,
    index: usize,
    line_width: Option<usize>,
    indexes: usize,
) -> Vec<u8> {
    let formatted_line_number = get_formatted_line_number(options, file_line.line_number, index);

    // The content is kept as raw bytes, so input that is not valid UTF-8 is
    // written out unchanged.
    let mut complete_line = formatted_line_number.into_bytes();
    complete_line.extend_from_slice(&file_line.line_content);

    let tab_count = memchr::memchr_iter(TAB as u8, &complete_line).count();
    // Like GNU pr, a byte that is not part of a valid UTF-8 sequence is not
    // printable and takes no width.
    let invalid_count: usize = complete_line
        .utf8_chunks()
        .map(|chunk| chunk.invalid().len())
        .sum();

    let display_length = complete_line.len() - invalid_count + (tab_count * 7);

    let is_last_cell = (index + 1) == indexes;
    if let Some(i) = line_width {
        let min_width = i.saturating_sub(columns - 1) / columns;
        // Like GNU pr, the last cell of a row is not padded, so the line has
        // no trailing spaces.
        if display_length < min_width && !is_last_cell {
            complete_line.resize(complete_line.len() + (min_width - display_length), b' ');
        }
        complete_line.truncate(char_prefix_len(&complete_line, min_width));
    }

    if !is_last_cell {
        complete_line.extend_from_slice(options.col_sep_for_printing.as_bytes());
    }
    complete_line
}

/// Returns the length in bytes of the first `n` characters of `bytes`. A byte
/// that is not part of a valid UTF-8 sequence takes no width, so it is kept
/// unless a character before it is already cut off.
fn char_prefix_len(bytes: &[u8], n: usize) -> usize {
    let mut len = 0;
    let mut count = 0;
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            if count == n {
                return len;
            }
            len += c.len_utf8();
            count += 1;
        }
        len += chunk.invalid().len();
    }
    len
}

fn get_formatted_line_number(
    opts: &OutputOptions,
    line_number: Option<usize>,
    index: usize,
) -> String {
    let should_show_line_number =
        opts.number.is_some() && (opts.merge_files_print.is_none() || index == 0);
    if let Some(line_number) = line_number.filter(|_| should_show_line_number) {
        let line_str = line_number.to_string();
        let num_opt = opts.number.as_ref().unwrap();
        let width = num_opt.width;
        let digits = &line_str[line_str.len().saturating_sub(width)..];
        let mut output = String::with_capacity(width + num_opt.separator.len());
        output.extend(std::iter::repeat_n(' ', width - digits.len()));
        output.push_str(digits);
        output.push_str(&num_opt.separator);
        output
    } else {
        String::new()
    }
}

/// Returns the header text line (date, file name and page number) if displaying
/// the header is not disabled by using `NO_HEADER_TRAILER_OPTION` option.
fn header_content(options: &OutputOptions, page: usize) -> Option<Vec<u8>> {
    if !options.display_header_and_trailer {
        return None;
    }

    // The header should be formatted with proper spacing:
    // - Date/time on the left
    // - Filename centered
    // - "Page X" on the right
    let date_part = &options.last_modified_time;
    let filename = &options.header;
    let page_part = format!("{} {page}", translate!("pr-page"));

    let total_width = options.header_width;

    let date_len = date_part.chars().count();
    let filename_len = filename.to_string_lossy().chars().count();
    let page_len = page_part.chars().count();

    let header_line = if date_len + filename_len + page_len + 2 < total_width {
        // The filename should be centered between the date and page parts
        let space_for_filename = total_width - date_len - page_len;
        let padding_before_filename = (space_for_filename - filename_len) / 2;
        let padding_after_filename = space_for_filename - filename_len - padding_before_filename;

        let mut line = Vec::with_capacity(total_width);
        line.extend_from_slice(date_part.as_bytes());
        line.extend(std::iter::repeat_n(b' ', padding_before_filename));
        line.extend_from_slice(filename.as_encoded_bytes());
        line.extend(std::iter::repeat_n(b' ', padding_after_filename));
        line.extend_from_slice(page_part.as_bytes());
        line
    } else {
        // If content is too long, just use single spaces
        [
            date_part.as_bytes(),
            b" ",
            filename.as_encoded_bytes(),
            b" ",
            page_part.as_bytes(),
        ]
        .concat()
    };

    Some(header_line)
}

/// Returns five empty lines as trailer content if displaying trailer
/// is not disabled by using `NO_HEADER_TRAILER_OPTION`option.
fn trailer_content(options: &OutputOptions) -> Vec<String> {
    if options.display_header_and_trailer && !options.form_feed_used {
        vec![
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ]
    } else {
        Vec::new()
    }
}

/// Returns starting line number for the file to be printed.
/// If -N is specified the first line number changes otherwise
/// default is 1.
fn get_start_line_number(opts: &OutputOptions) -> usize {
    opts.number
        .as_ref()
        .and_then(|i| i.first_number)
        .unwrap_or(1)
}

/// Returns number of lines to read from input for constructing one page of pr output.
/// If double space -d is used lines are halved.
/// If columns --columns is used the lines are multiplied by the value.
fn lines_to_read_for_page(opts: &OutputOptions) -> usize {
    text_lines_per_page(opts) * get_columns(opts)
}

/// Returns how many lines of text fit on a page. With -d every other line is
/// blank, but a page always holds at least one line of text.
fn text_lines_per_page(opts: &OutputOptions) -> usize {
    if opts.double_space {
        (opts.content_lines_per_page / 2).max(1)
    } else {
        opts.content_lines_per_page
    }
}

/// Returns number of columns to output
fn get_columns(opts: &OutputOptions) -> usize {
    opts.column_mode_options.as_ref().map_or(1, |i| i.columns)
}
