// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) somegroup nlink tabsize dired subdired dtype colorterm stringly
// spell-checker:ignore nohash strtime clocale

use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    io::{IsTerminal, stdout},
    num::IntErrorKind,
};

use glob::Pattern;
use lscolors::LsColors;
use term_grid::SPACES_IN_TAB;

use uucore::{
    diagnostics::OptionValue,
    display::Quotable,
    error::{UError, UResult},
    format::human::SizeFormat,
    fsext::MetadataTimeField,
    line_ending::LineEnding,
    parser::{
        parse_block_size, parse_glob,
        parse_size::{ParseSizeError, parse_size_non_zero_u64},
    },
    quoting_style::{QuotingStyle, quoting_style_from_env},
    show_error, show_warning,
    time::format,
    translate,
};

use crate::{
    LsError,
    colors::{LsColorsParseError, validate_ls_colors_env},
    display::{Format, IndicatorStyle, LongFormat},
    options::QUOTING_STYLE,
};

pub mod options {
    use uucore::quoting_style;

    pub mod format {
        pub static ONE_LINE: &str = "1";
        pub static LONG: &str = "long";
        pub static COLUMNS: &str = "C";
        pub static ACROSS: &str = "x";
        pub static TAB_SIZE: &str = "tabsize";
        pub static COMMAS: &str = "m";
        pub static LONG_NO_OWNER: &str = "g";
        pub static LONG_NO_GROUP: &str = "o";
        pub static LONG_NUMERIC_UID_GID: &str = "numeric-uid-gid";
    }

    pub mod files {
        pub static ALL: &str = "all";
        pub static ALMOST_ALL: &str = "almost-all";
        pub static UNSORTED_ALL: &str = "f";
    }

    pub mod sort {
        pub static SIZE: &str = "S";
        pub static TIME: &str = "t";
        pub static NONE: &str = "U";
        pub static VERSION: &str = "v";
        pub static EXTENSION: &str = "X";
    }

    pub mod time {
        pub static ACCESS: &str = "u";
        pub static CHANGE: &str = "c";
    }

    pub mod size {
        pub static ALLOCATION_SIZE: &str = "size";
        pub static BLOCK_SIZE: &str = "block-size";
        pub static HUMAN_READABLE: &str = "human-readable";
        pub static SI: &str = "si";
        pub static KIBIBYTES: &str = "kibibytes";
    }

    pub mod quoting {
        pub static ESCAPE: &str = "escape";
        pub static LITERAL: &str = "literal";
        pub static C: &str = "quote-name";
    }

    pub mod indicator_style {
        pub static SLASH: &str = "p";
        pub static FILE_TYPE: &str = "file-type";
        pub static CLASSIFY: &str = "classify";
    }

    pub mod dereference {
        pub static ALL: &str = "dereference";
        pub static ARGS: &str = "dereference-command-line";
        pub static DIR_ARGS: &str = "dereference-command-line-symlink-to-dir";
    }

    pub static HELP: &str = "help";
    pub use quoting_style::parser::QUOTING_STYLE;
    pub static HIDE_CONTROL_CHARS: &str = "hide-control-chars";
    pub static SHOW_CONTROL_CHARS: &str = "show-control-chars";
    pub static WIDTH: &str = "width";
    pub static AUTHOR: &str = "author";
    pub static NO_GROUP: &str = "no-group";
    pub static FORMAT: &str = "format";
    pub static SORT: &str = "sort";
    pub static TIME: &str = "time";
    pub static IGNORE_BACKUPS: &str = "ignore-backups";
    pub static DIRECTORY: &str = "directory";
    pub static INODE: &str = "inode";
    pub static REVERSE: &str = "reverse";
    pub static RECURSIVE: &str = "recursive";
    pub static COLOR: &str = "color";
    pub static PATHS: &str = "paths";
    pub static INDICATOR_STYLE: &str = "indicator-style";
    pub static TIME_STYLE: &str = "time-style";
    pub static FULL_TIME: &str = "full-time";
    pub static HIDE: &str = "hide";
    pub static IGNORE: &str = "ignore";
    pub static CONTEXT: &str = "context";
    pub static GROUP_DIRECTORIES_FIRST: &str = "group-directories-first";
    pub static ZERO: &str = "zero";
    pub static DIRED: &str = "dired";
    pub static HYPERLINK: &str = "hyperlink";
}

const DEFAULT_TERM_WIDTH: u16 = 80;
const POSIXLY_CORRECT_BLOCK_SIZE: u64 = 512;
const DEFAULT_BLOCK_SIZE: u64 = 1024;
const DEFAULT_FILE_SIZE_BLOCK_SIZE: u64 = 1;

/// Resolve `(file_size_block_size, block_size)` from environment variables.
///
/// `LS_BLOCK_SIZE` and `BLOCK_SIZE` affect both values.
/// `BLOCKSIZE` only affects `block_size` (allocation display with `-s`).
/// `POSIXLY_CORRECT` sets `block_size` to 512 as a last resort.
/// `-k` (`opt_kb`) forces `block_size` to `DEFAULT_BLOCK_SIZE`.
fn resolve_block_sizes_from_env(opt_kb: bool) -> (u64, u64) {
    match parse_block_size::block_size_from_env(&["LS_BLOCK_SIZE", "BLOCK_SIZE"]) {
        parse_block_size::BlockSizeEnv::Found(size) => {
            if opt_kb {
                (size, DEFAULT_BLOCK_SIZE)
            } else {
                (size, size)
            }
        }
        parse_block_size::BlockSizeEnv::SetButInvalid => (DEFAULT_BLOCK_SIZE, DEFAULT_BLOCK_SIZE),
        parse_block_size::BlockSizeEnv::NotSet => {
            // Neither LS_BLOCK_SIZE nor BLOCK_SIZE was set; check BLOCKSIZE
            // which only affects allocation display, not file size.
            match parse_block_size::block_size_from_env(&["BLOCKSIZE"]) {
                parse_block_size::BlockSizeEnv::Found(size) => {
                    if opt_kb {
                        (DEFAULT_FILE_SIZE_BLOCK_SIZE, DEFAULT_BLOCK_SIZE)
                    } else {
                        (DEFAULT_FILE_SIZE_BLOCK_SIZE, size)
                    }
                }
                parse_block_size::BlockSizeEnv::SetButInvalid => {
                    // BLOCKSIZE was set but invalid: stop lookup, use defaults.
                    (DEFAULT_FILE_SIZE_BLOCK_SIZE, DEFAULT_BLOCK_SIZE)
                }
                parse_block_size::BlockSizeEnv::NotSet => {
                    if std::env::var_os("POSIXLY_CORRECT").is_some() && !opt_kb {
                        (DEFAULT_FILE_SIZE_BLOCK_SIZE, POSIXLY_CORRECT_BLOCK_SIZE)
                    } else {
                        (DEFAULT_FILE_SIZE_BLOCK_SIZE, DEFAULT_BLOCK_SIZE)
                    }
                }
            }
        }
    }
}

pub(crate) enum Dereference {
    None,
    DirArgs,
    Args,
    All,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Sort {
    None,
    Name,
    Size,
    Time,
    Version,
    Extension,
    Width,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Files {
    All,
    AlmostAll,
    Normal,
}

/// Which listing program is constructing this [`Config`].
///
/// `ls` defaults depend on whether stdout is a terminal. `dir` and `vdir`
/// default to a fixed format and escape quoting.
#[derive(Clone, Copy)]
enum ProgramMode {
    Ls,
    Dir,
    Vdir,
}

pub struct Config {
    // Dir and vdir needs access to this field
    pub format: Format,
    pub(crate) files: Files,
    pub(crate) sort: Sort,
    pub(crate) recursive: bool,
    pub(crate) reverse: bool,
    pub(crate) dereference: Dereference,
    pub(crate) ignore_patterns: Vec<Pattern>,
    pub(crate) size_format: SizeFormat,
    pub(crate) directory: bool,
    pub(crate) time: MetadataTimeField,
    #[cfg(unix)]
    pub(crate) inode: bool,
    pub(crate) color: Option<LsColors>,
    pub(crate) long: LongFormat,
    pub(crate) alloc_size: bool,
    pub(crate) file_size_block_size: u64,
    pub(crate) digit_grouping: bool,
    #[allow(dead_code)]
    pub(crate) block_size: u64, // is never read on Windows
    pub(crate) width: u16,
    // Dir and vdir needs access to this field
    pub quoting_style: QuotingStyle,
    pub(crate) show_control_chars: bool,
    pub(crate) indicator_style: Option<IndicatorStyle>,
    pub(crate) time_format_recent: String, // Time format for recent dates
    pub(crate) time_format_older: Option<String>, // Time format for older dates (optional, if not present, time_format_recent is used)
    pub(crate) context: bool,
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    pub(crate) selinux_supported: bool,
    #[cfg(all(feature = "smack", target_os = "linux"))]
    pub(crate) smack_supported: bool,
    pub(crate) group_directories_first: bool,
    pub(crate) line_ending: LineEnding,
    pub(crate) dired: bool,
    pub(crate) hyperlink: bool,
    pub(crate) tab_size: usize,
    /// With `--output-format=json`, add the columns of a long listing.
    #[cfg(feature = "json")]
    pub(crate) json_long: bool,
}

/// Extracts the format to display the information based on the options provided.
///
/// When no format option is given, `mode` selects the program default: `ls`
/// depends on whether stdout is a terminal; `dir` is columns; `vdir` is long.
/// A `None` option id means that default, so `-1` and `--zero` can still
/// override it.
///
/// # Returns
///
/// A tuple containing the Format variant and an Option containing a &'static str
/// which corresponds to the option used to define the format.
fn extract_format(options: &clap::ArgMatches, mode: ProgramMode) -> (Format, Option<&'static str>) {
    if let Some(format_) = options.get_one::<String>(options::FORMAT) {
        (
            match format_.as_str() {
                "long" | "verbose" => Format::Long,
                "single-column" => Format::OneLine,
                "columns" | "vertical" => Format::Columns,
                "across" | "horizontal" => Format::Across,
                "commas" => Format::Commas,
                // below should never happen as clap already restricts the values.
                _ => unreachable!("Invalid field for --format"),
            },
            Some(options::FORMAT),
        )
    } else if options.get_flag(options::format::LONG) {
        (Format::Long, Some(options::format::LONG))
    } else if options.get_flag(options::format::ACROSS) {
        (Format::Across, Some(options::format::ACROSS))
    } else if options.get_flag(options::format::COMMAS) {
        (Format::Commas, Some(options::format::COMMAS))
    } else if options.get_flag(options::format::COLUMNS) {
        (Format::Columns, Some(options::format::COLUMNS))
    } else {
        match mode {
            ProgramMode::Dir => (Format::Columns, None),
            ProgramMode::Vdir => (Format::Long, None),
            ProgramMode::Ls => {
                if stdout().is_terminal() {
                    (Format::Columns, None)
                } else {
                    (Format::OneLine, None)
                }
            }
        }
    }
}

/// Extracts the type of files to display
///
/// # Returns
///
/// A Files variant representing the type of files to display.
fn extract_files(options: &clap::ArgMatches) -> Files {
    let get_last_index = |flag: &str| -> usize {
        if options.value_source(flag) == Some(clap::parser::ValueSource::CommandLine) {
            options.index_of(flag).unwrap_or(0)
        } else {
            0
        }
    };

    let all_index = get_last_index(options::files::ALL);
    let almost_all_index = get_last_index(options::files::ALMOST_ALL);
    let unsorted_all_index = get_last_index(options::files::UNSORTED_ALL);

    let max_index = all_index.max(almost_all_index).max(unsorted_all_index);

    if max_index == 0 {
        Files::Normal
    } else if max_index == almost_all_index {
        Files::AlmostAll
    } else {
        // Either -a or -f wins, both show all files
        Files::All
    }
}

/// Extracts the sorting method to use based on the options provided.
///
/// # Returns
///
/// A Sort variant representing the sorting method to use.
fn extract_sort(options: &clap::ArgMatches, format: &Format) -> Sort {
    let get_last_index = |flag: &str| -> usize {
        if options.value_source(flag) == Some(clap::parser::ValueSource::CommandLine) {
            options.index_of(flag).unwrap_or(0)
        } else {
            0
        }
    };

    let sort_index = options
        .indices_of(options::SORT)
        .and_then(|mut it| it.next_back())
        .unwrap_or(0);
    let time_index = get_last_index(options::sort::TIME);
    let size_index = get_last_index(options::sort::SIZE);
    let none_index = get_last_index(options::sort::NONE);
    let version_index = get_last_index(options::sort::VERSION);
    let extension_index = get_last_index(options::sort::EXTENSION);
    let unsorted_all_index = get_last_index(options::files::UNSORTED_ALL);

    let max_sort_index = sort_index
        .max(time_index)
        .max(size_index)
        .max(none_index)
        .max(version_index)
        .max(extension_index)
        .max(unsorted_all_index);

    match max_sort_index {
        0 => {
            // No sort flags specified, use default behavior
            if *format != Format::Long
                && (options.get_flag(options::time::ACCESS)
                    || options.get_flag(options::time::CHANGE)
                    || options.get_one::<String>(options::TIME).is_some())
            {
                Sort::Time
            } else {
                Sort::Name
            }
        }
        idx if idx == unsorted_all_index || idx == none_index => Sort::None,
        idx if idx == sort_index => {
            if let Some(field) = options.get_one::<String>(options::SORT) {
                match field.as_str() {
                    "none" => Sort::None,
                    "name" => Sort::Name,
                    "time" => Sort::Time,
                    "size" => Sort::Size,
                    "version" => Sort::Version,
                    "extension" => Sort::Extension,
                    "width" => Sort::Width,
                    _ => unreachable!("Invalid field for --sort"),
                }
            } else {
                Sort::Name
            }
        }
        idx if idx == time_index => Sort::Time,
        idx if idx == size_index => Sort::Size,
        idx if idx == version_index => Sort::Version,
        idx if idx == extension_index => Sort::Extension,
        _ => Sort::Name,
    }
}

/// Extracts the time to use based on the options provided.
///
/// # Returns
///
/// A `MetadataTimeField` variant representing the time to use.
fn extract_time(options: &clap::ArgMatches) -> MetadataTimeField {
    if let Some(field) = options.get_one::<String>(options::TIME) {
        field.as_str().into()
    } else if options.get_flag(options::time::ACCESS) {
        MetadataTimeField::Access
    } else if options.get_flag(options::time::CHANGE) {
        MetadataTimeField::Change
    } else {
        MetadataTimeField::Modification
    }
}

/// Some env variables can be passed
/// For now, we are only verifying if empty or not and known for `TERM`
fn is_color_compatible_term() -> bool {
    let term = std::env::var_os("TERM");
    let colorterm = std::env::var_os("COLORTERM");

    // Search function in the TERM struct to manage the wildcards
    let term_matches = |term: &OsStr| -> bool {
        uucore::colors::TERMS.iter().any(|&pattern| {
            term == pattern
                || (pattern.ends_with('*')
                    && term
                        .as_encoded_bytes()
                        .starts_with(&pattern.as_bytes()[..pattern.len() - 1]))
        })
    };

    match (term, colorterm) {
        (Some(t), Some(c)) if t.is_empty() && c.is_empty() => false,
        (Some(t), _) if !t.is_empty() => term_matches(&t),
        _ => true,
    }
}

/// Extracts the color option to use based on the options provided.
///
/// # Returns
///
/// A boolean representing whether or not to use color.
fn extract_color(options: &clap::ArgMatches) -> bool {
    if !is_color_compatible_term() {
        return false;
    }

    let get_last_index = |flag: &str| -> usize {
        if options.value_source(flag) == Some(clap::parser::ValueSource::CommandLine) {
            options.index_of(flag).unwrap_or(0)
        } else {
            0
        }
    };

    let color_index = options
        .indices_of(options::COLOR)
        .and_then(|mut it| it.next_back())
        .unwrap_or(0);
    let unsorted_all_index = get_last_index(options::files::UNSORTED_ALL);

    let color_enabled = match options.get_one::<String>(options::COLOR) {
        None => options.contains_id(options::COLOR),
        Some(val) => match val.as_str() {
            "" | "always" | "yes" | "force" => true,
            "auto" | "tty" | "if-tty" => stdout().is_terminal(),
            /* "never" | "no" | "none" | */ _ => false,
        },
    };

    // If --color was explicitly specified, always honor it regardless of -f
    // Otherwise, if -f is present without explicit color, disable color
    if color_index > 0 {
        // Color was explicitly specified
        color_enabled
    } else if unsorted_all_index > 0 {
        // -f present without explicit color, disable implicit color
        false
    } else {
        color_enabled
    }
}

/// Extracts the hyperlink option to use based on the options provided.
///
/// # Returns
///
/// A boolean representing whether to hyperlink files.
fn extract_hyperlink(options: &clap::ArgMatches) -> bool {
    let hyperlink = options
        .get_one::<String>(options::HYPERLINK)
        .unwrap()
        .as_str();

    match hyperlink {
        "always" | "yes" | "force" => true,
        "auto" | "tty" | "if-tty" => stdout().is_terminal(),
        "never" | "no" | "none" => false,
        _ => unreachable!("should be handled by clap"),
    }
}

/// Extracts the quoting style to use based on the options provided.
/// If no options are given, it looks if a default quoting style is provided
/// through the [`QUOTING_STYLE`] environment variable.
///
/// # Arguments
///
/// * `options` - A reference to a [`clap::ArgMatches`] object containing command line arguments.
/// * `show_control` - A boolean value representing whether or not to show control characters.
///
/// # Returns
///
/// A [`QuotingStyle`] variant representing the quoting style to use.
fn extract_quoting_style(
    options: &clap::ArgMatches,
    show_control: bool,
    mode: ProgramMode,
) -> QuotingStyle {
    let opt_quoting_style = options.get_one::<String>(QUOTING_STYLE);

    if let Some(style) = opt_quoting_style {
        match QuotingStyle::parse(style) {
            Some(qs) => qs.show_control(show_control),
            None => unreachable!("Should have been caught by Clap"),
        }
    } else if options.get_flag(options::quoting::LITERAL) {
        QuotingStyle::Literal { show_control }
    } else if options.get_flag(options::quoting::ESCAPE) {
        QuotingStyle::Escape
    } else if options.get_flag(options::quoting::C) {
        QuotingStyle::C_ALWAYS
    } else {
        // If set, the QUOTING_STYLE environment variable specifies a default style.
        if let Some(qs) = quoting_style_from_env() {
            return qs.show_control(show_control);
        }

        match mode {
            ProgramMode::Dir | ProgramMode::Vdir => QuotingStyle::Escape,
            ProgramMode::Ls if stdout().is_terminal() => {
                QuotingStyle::SHELL_ESCAPE.show_control(show_control)
            }
            ProgramMode::Ls => QuotingStyle::Literal { show_control },
        }
    }
}

/// Extracts the indicator style to use based on the options provided.
///
/// # Returns
///
/// An [`IndicatorStyle`] variant representing the indicator style to use.
fn extract_indicator_style(options: &clap::ArgMatches) -> Option<IndicatorStyle> {
    if let Some(field) = options.get_one::<String>(options::INDICATOR_STYLE) {
        match field.as_str() {
            "file-type" => Some(IndicatorStyle::FileType),
            "classify" => Some(IndicatorStyle::Classify),
            "slash" => Some(IndicatorStyle::Slash),
            "none" | &_ => None,
        }
    } else if let Some(field) = options.get_one::<String>(options::indicator_style::CLASSIFY) {
        match field.as_str() {
            "always" | "yes" | "force" => Some(IndicatorStyle::Classify),
            "auto" | "tty" | "if-tty" => stdout().is_terminal().then_some(IndicatorStyle::Classify),
            "never" | "no" | "none" | &_ => None,
        }
    } else if options.get_flag(options::indicator_style::SLASH) {
        Some(IndicatorStyle::Slash)
    } else if options.get_flag(options::indicator_style::FILE_TYPE) {
        Some(IndicatorStyle::FileType)
    } else {
        None
    }
}

/// Parses the width value from either the command line arguments or the environment variables.
fn parse_width(width_match: Option<&String>) -> Result<u16, LsError> {
    let parse_width_from_args = |s: &str| -> Result<u16, LsError> {
        let radix = if s.starts_with('0') && s.len() > 1 {
            8
        } else {
            10
        };
        match u16::from_str_radix(s, radix) {
            Ok(x) => Ok(x),
            Err(e) => match e.kind() {
                IntErrorKind::PosOverflow => Ok(u16::MAX),
                _ => Err(LsError::InvalidLineWidth(s.into())),
            },
        }
    };

    let parse_width_from_env = |columns: OsString| {
        if let Some(columns) = columns.to_str().and_then(|s| s.parse().ok()) {
            columns
        } else {
            show_error!(
                "{}",
                translate!("ls-invalid-columns-width", "width" => columns.quote())
            );
            DEFAULT_TERM_WIDTH
        }
    };

    let calculate_term_size = || match terminal_size::terminal_size() {
        Some((width, _)) => width.0,
        None => DEFAULT_TERM_WIDTH,
    };

    let ret = match width_match {
        Some(x) => parse_width_from_args(x)?,
        None => match std::env::var_os("COLUMNS") {
            Some(columns) => parse_width_from_env(columns),
            None => calculate_term_size(),
        },
    };

    Ok(ret)
}

/// The report for an invalid `--block-size` value, with the caret under the value.
fn block_size_error(
    value: &str,
    parse_error: ParseSizeError,
    diag_args: Option<&[OsString]>,
) -> Box<dyn UError> {
    let ls_error = LsError::BlockSizeParseError(value.to_string());
    let message = ls_error.to_string();
    parse_error.size_value_error(
        diag_args,
        &OptionValue::with_names(value, None, Some(options::size::BLOCK_SIZE)),
        0,
        &message,
        ls_error,
    )
}

/// The size mode that wins on the command line.
///
/// A `--block-size` value is parsed once, when it is validated, and the result
/// is kept in `Block` so it never has to be parsed (or unwrapped) again.
enum SizeMode {
    Si,
    HumanReadable,
    Block {
        size: u64,
        /// A leading quote asks for digit grouping, as in GNU ls.
        digit_grouping: bool,
    },
}

/// GNU takes the rest of a short option's token as its value, so `-T=5` and
/// `-lT=5` give the tab size `=5`, while clap drops that `=`. Walk `args`
/// with the definitions of `cmd` and return the value of the last tab size
/// option if it was written like that.
fn short_tab_size_with_equals(mut cmd: clap::Command, args: &[OsString]) -> Option<String> {
    /// The long name and aliases of `arg`.
    fn longs(arg: &clap::Arg) -> Vec<&str> {
        arg.get_long()
            .into_iter()
            .chain(arg.get_all_aliases().unwrap_or_default())
            .collect()
    }

    cmd.build();
    // An option that requires a value takes the next argument when its
    // own token does not hold one.
    let needs_value = |arg: &clap::Arg| {
        arg.get_action().takes_values()
            && arg
                .get_num_args()
                .is_some_and(|range| range.min_values() > 0)
    };
    let is_tab_size = |arg: &clap::Arg| arg.get_id() == options::format::TAB_SIZE;

    let mut value = None;
    let mut args = args.iter().skip(1);
    while let Some(arg) = args.next() {
        // A non-UTF-8 argument is an operand or a value; neither changes the
        // tab size nor takes the next argument.
        let Some(arg) = arg.to_str() else {
            continue;
        };
        if arg == "--" {
            break;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, inline_value) = match long.split_once('=') {
                Some((name, _)) => (name, true),
                None => (long, false),
            };
            // Long options may be abbreviated, and have aliases.
            let found = cmd
                .get_arguments()
                .find(|a| longs(a).contains(&name))
                .or_else(|| {
                    let mut prefixed = cmd
                        .get_arguments()
                        .filter(|a| longs(a).iter().any(|l| l.starts_with(name)));
                    let first = prefixed.next();
                    first.filter(|_| prefixed.next().is_none())
                });
            if let Some(found) = found {
                if is_tab_size(found) {
                    value = None;
                }
                if !inline_value && needs_value(found) {
                    args.next();
                }
            }
        } else if let Some(shorts) = arg.strip_prefix('-') {
            for (i, c) in shorts.char_indices() {
                let Some(found) = cmd.get_arguments().find(|a| {
                    a.get_short() == Some(c)
                        || a.get_all_short_aliases().is_some_and(|s| s.contains(&c))
                }) else {
                    break;
                };
                if found.get_action().takes_values() {
                    let rest = &shorts[i + c.len_utf8()..];
                    if is_tab_size(found) {
                        value = rest.starts_with('=').then(|| rest.to_owned());
                    }
                    if rest.is_empty() && needs_value(found) {
                        args.next();
                    }
                    break;
                }
            }
        }
    }
    value
}

/// Parses the tab size value from the command line
fn parse_tab_size(size_str: &str) -> Result<usize, LsError> {
    size_str
        .parse::<usize>()
        .ok()
        .or_else(|| {
            size_str
                .strip_prefix("0x")
                .or_else(|| size_str.strip_prefix("0X"))
                .and_then(|hex| usize::from_str_radix(hex, 16).ok())
        })
        .ok_or_else(|| LsError::InvalidTabSize(size_str.to_string()))
}

impl Config {
    pub fn from(
        options: &clap::ArgMatches,
        args: &[OsString],
        diag_args: Option<&[OsString]>,
    ) -> UResult<Self> {
        Self::from_with_program_mode(options, args, diag_args, ProgramMode::Ls)
    }

    /// Construct a configuration with dir's default column format and escape quoting.
    pub fn from_dir(
        options: &clap::ArgMatches,
        args: &[OsString],
        diag_args: Option<&[OsString]>,
    ) -> UResult<Self> {
        Self::from_with_program_mode(options, args, diag_args, ProgramMode::Dir)
    }

    /// Construct a configuration with vdir's default long format and escape quoting.
    pub fn from_vdir(
        options: &clap::ArgMatches,
        args: &[OsString],
        diag_args: Option<&[OsString]>,
    ) -> UResult<Self> {
        Self::from_with_program_mode(options, args, diag_args, ProgramMode::Vdir)
    }

    #[allow(clippy::cognitive_complexity)]
    fn from_with_program_mode(
        options: &clap::ArgMatches,
        args: &[OsString],
        diag_args: Option<&[OsString]>,
        mode: ProgramMode,
    ) -> UResult<Self> {
        let context = options.get_flag(options::CONTEXT);
        let (mut format, opt) = extract_format(options, mode);
        // -1 and --zero override a default long format, but not an explicit one.
        let mut explicit_long = format == Format::Long && opt.is_some();
        let files = extract_files(options);

        // The -o, -n and -g options are tricky. They cannot override with each
        // other because it's possible to combine them. For example, the option
        // -og should hide both owner and group. Furthermore, they are not
        // reset if -l or --format=long is used. So these should just show the
        // group: -gl or "-g --format=long". Finally, they are also not reset
        // when switching to a different format option in-between like this:
        // -ogCl or "-og --format=vertical --format=long".
        //
        // -1 has a similar issue: it does nothing if long format was explicitly
        // requested. This makes it distinct from the --format=singe-column option,
        // which always applies.
        //
        // --dired (-D) implies long format the same way -g, -o and -n do: it
        // wins over earlier format options, loses to later ones, and a -1
        // after it has no effect. Whether dired output is actually emitted is
        // decided below, once the final format is known.
        //
        // The idea here is to not let these options override with the other
        // options, but manually whether they have an index that's greater than
        // the other format options. If so, we set the appropriate format.
        if !explicit_long {
            let idx = opt
                .and_then(|opt| options.indices_of(opt).map(|x| x.max().unwrap()))
                .unwrap_or(0);
            if [
                options::format::LONG_NO_OWNER,
                options::format::LONG_NO_GROUP,
                options::format::LONG_NUMERIC_UID_GID,
                options::FULL_TIME,
                options::DIRED,
            ]
            .iter()
            .filter_map(|opt| {
                if options.value_source(opt) == Some(clap::parser::ValueSource::CommandLine) {
                    options.indices_of(opt)
                } else {
                    None
                }
            })
            .flatten()
            .any(|i| i >= idx)
            {
                format = Format::Long;
                explicit_long = true;
            } else if let Some(mut indices) = options.indices_of(options::format::ONE_LINE)
                && options.value_source(options::format::ONE_LINE)
                    == Some(clap::parser::ValueSource::CommandLine)
                && indices.any(|i| i > idx)
            {
                format = Format::OneLine;
            }
        }

        let time = extract_time(options);
        let mut needs_color = extract_color(options);
        let hyperlink = extract_hyperlink(options);

        // Every --block-size value must be valid, even when a later -h/--si
        // overrides it; the last size mode option on the command line wins.
        let mut candidates: Vec<(usize, SizeMode)> = Vec::new();
        if let (Some(values), Some(indices)) = (
            options.get_many::<String>(options::size::BLOCK_SIZE),
            options.indices_of(options::size::BLOCK_SIZE),
        ) {
            for (value, index) in values.zip(indices) {
                let text = value.as_str();
                let mode = if text == options::size::SI {
                    SizeMode::Si
                } else if text == options::size::HUMAN_READABLE {
                    SizeMode::HumanReadable
                } else {
                    // A leading quote asks for digit grouping and is not part of the size.
                    let (digits, digit_grouping) = match value.strip_prefix('\'') {
                        Some(digits) => (digits, true),
                        None => (text, false),
                    };
                    match parse_size_non_zero_u64(digits) {
                        Ok(size) => SizeMode::Block {
                            size,
                            digit_grouping,
                        },
                        Err(err) => return Err(block_size_error(value, err, diag_args)),
                    }
                };
                candidates.push((index, mode));
            }
        }
        for (arg, mode) in [
            (options::size::SI, SizeMode::Si),
            (options::size::HUMAN_READABLE, SizeMode::HumanReadable),
        ] {
            if options.get_flag(arg)
                && let Some(index) = options.indices_of(arg).and_then(Iterator::max)
            {
                candidates.push((index, mode));
            }
        }
        // The size mode option that appears last on the command line wins.
        let size_mode = candidates
            .into_iter()
            .max_by_key(|(index, _)| *index)
            .map(|(_, mode)| mode);

        let size_format = match size_mode {
            Some(SizeMode::Si) => SizeFormat::Decimal,
            Some(SizeMode::HumanReadable) => SizeFormat::Binary,
            _ => SizeFormat::Bytes,
        };

        let (file_size_block_size, block_size) = match size_mode {
            Some(SizeMode::Si) => (DEFAULT_FILE_SIZE_BLOCK_SIZE, 1000),
            Some(SizeMode::HumanReadable) => (DEFAULT_FILE_SIZE_BLOCK_SIZE, DEFAULT_BLOCK_SIZE),
            // --block-size also overrides -k.
            Some(SizeMode::Block { size, .. }) => (size, size),
            None => resolve_block_sizes_from_env(options.get_flag(options::size::KIBIBYTES)),
        };

        let long = {
            let author = options.get_flag(options::AUTHOR);
            let group = !options.get_flag(options::NO_GROUP)
                && !options.get_flag(options::format::LONG_NO_GROUP);
            let owner = !options.get_flag(options::format::LONG_NO_OWNER);
            let numeric_uid_gid = options.get_flag(options::format::LONG_NUMERIC_UID_GID);
            LongFormat {
                author,
                group,
                owner,
                numeric_uid_gid,
            }
        };
        let width = parse_width(options.get_one::<String>(options::WIDTH))?;

        let mut show_control = if options.get_flag(options::HIDE_CONTROL_CHARS) {
            false
        } else {
            options.get_flag(options::SHOW_CONTROL_CHARS)
                || !matches!(mode, ProgramMode::Ls)
                || !stdout().is_terminal()
        };

        let mut quoting_style = extract_quoting_style(options, show_control, mode);
        let indicator_style = extract_indicator_style(options);

        let mut ignore_patterns: Vec<Pattern> = Vec::new();

        if options.get_flag(options::IGNORE_BACKUPS) {
            ignore_patterns.push(Pattern::new("*~").unwrap());
            ignore_patterns.push(Pattern::new(".*~").unwrap());
        }

        for pattern in options
            .get_many::<String>(options::IGNORE)
            .into_iter()
            .flatten()
        {
            if let Ok(p) = parse_glob::from_str(pattern) {
                ignore_patterns.push(p);
            } else {
                show_warning!(
                    "{}",
                    translate!("ls-invalid-ignore-pattern", "pattern" => pattern.quote())
                );
            }
        }

        if files == Files::Normal {
            for pattern in options
                .get_many::<String>(options::HIDE)
                .into_iter()
                .flatten()
            {
                if let Ok(p) = parse_glob::from_str(pattern) {
                    ignore_patterns.push(p);
                } else {
                    show_warning!(
                        "{}",
                        translate!("ls-invalid-hide-pattern", "pattern" => pattern.quote())
                    );
                }
            }
        }

        // According to ls info page, `--zero` implies the following flags:
        //  - `--show-control-chars`
        //  - `--format=single-column`
        //  - `--color=none`
        //  - `--quoting-style=literal`
        // Current GNU ls implementation allows `--zero` Behavior to be
        // overridden by later flags.
        let zero_formats_opts = [
            options::format::ACROSS,
            options::format::COLUMNS,
            options::format::COMMAS,
            options::format::LONG,
            options::format::LONG_NO_GROUP,
            options::format::LONG_NO_OWNER,
            options::format::LONG_NUMERIC_UID_GID,
            options::format::ONE_LINE,
            options::FORMAT,
        ];
        let zero_colors_opts = [options::COLOR];
        let zero_show_control_opts = [options::HIDE_CONTROL_CHARS, options::SHOW_CONTROL_CHARS];
        let zero_quoting_style_opts = [
            QUOTING_STYLE,
            options::quoting::C,
            options::quoting::ESCAPE,
            options::quoting::LITERAL,
        ];
        let get_last = |flag: &str| -> usize {
            (options.value_source(flag) == Some(clap::parser::ValueSource::CommandLine))
                .then(|| options.index_of(flag))
                .flatten()
                .unwrap_or(0)
        };
        let zero_idx = get_last(options::ZERO);
        let last_of =
            |flag_list: &[&str]| flag_list.iter().copied().map(get_last).max().unwrap_or(0);

        if zero_idx > last_of(&zero_formats_opts) && !explicit_long {
            format = Format::OneLine;
        }

        if zero_idx > last_of(&zero_colors_opts) {
            needs_color = false;
        }

        if zero_idx > last_of(&zero_show_control_opts) {
            show_control = true;
        }

        if zero_idx > last_of(&zero_quoting_style_opts) {
            quoting_style = QuotingStyle::Literal { show_control };
        }

        if needs_color && let Err(err) = validate_ls_colors_env() {
            if let LsColorsParseError::UnrecognizedPrefix(prefix) = &err {
                show_error!(
                    "{}",
                    translate!(
                        "ls-error-unrecognized-ls-colors-prefix",
                        "prefix" => prefix.quote()
                    )
                );
            }
            show_error!("{}", translate!("ls-error-unparsable-ls-colors"));
            needs_color = false;
        }

        let color = if needs_color {
            Some(LsColors::from_env().unwrap_or_default())
        } else {
            None
        };

        // --output-format=json replaces the text formats. A listing that would
        // have been long gets the fields `ls -l` prints.
        let long_listing = format == Format::Long;
        // Sort before the JSON override: -c/-u sort by time only without -l.
        let sort = extract_sort(options, &format);
        #[cfg(feature = "json")]
        let json_long = if uucore::json::is_json(options) {
            format = Format::Json;
            long_listing
        } else {
            false
        };

        // Hyperlinks enabled after the last --dired cancel the dired output,
        // and a --dired after --hyperlink disables them again. Dired output
        // also requires the final format to be long: a later -C, -x, -m or
        // --format= cancels it.
        let dired_idx = get_last(options::DIRED);
        let hyperlink = hyperlink && get_last(options::HYPERLINK) > dired_idx;
        let dired = dired_idx > 0 && format == Format::Long && !hyperlink;
        if dired && options.get_flag(options::ZERO) {
            return Err(Box::new(LsError::DiredAndZeroAreIncompatible));
        }

        // Only parse the time style after the final output format is known.
        let (time_format_recent, time_format_older) = if long_listing {
            parse_time_style(options)?
        } else {
            Default::default()
        };

        let dereference = if options.get_flag(options::dereference::ALL) {
            Dereference::All
        } else if options.get_flag(options::dereference::ARGS) {
            Dereference::Args
        } else if options.get_flag(options::dereference::DIR_ARGS) {
            Dereference::DirArgs
        } else if options.get_flag(options::DIRECTORY)
            || indicator_style == Some(IndicatorStyle::Classify)
            || long_listing
        {
            Dereference::None
        } else {
            Dereference::DirArgs
        };

        let tab_size = if needs_color {
            Some(0)
        } else if let Some(size_str) = options.get_one::<String>(options::format::TAB_SIZE) {
            let from_command_line = options.value_source(options::format::TAB_SIZE)
                == Some(clap::parser::ValueSource::CommandLine);
            let size_str = from_command_line
                .then(|| short_tab_size_with_equals(crate::uu_app(), args))
                .flatten()
                .unwrap_or_else(|| size_str.clone());
            Some(parse_tab_size(&size_str)?)
        } else {
            None
        };

        Ok(Self {
            format,
            files,
            sort,
            recursive: options.get_flag(options::RECURSIVE),
            reverse: options.get_flag(options::REVERSE),
            dereference,
            ignore_patterns,
            size_format,
            directory: options.get_flag(options::DIRECTORY),
            time,
            color,
            #[cfg(unix)]
            inode: options.get_flag(options::INODE),
            long,
            alloc_size: options.get_flag(options::size::ALLOCATION_SIZE),
            file_size_block_size,
            // Digit grouping applies only when a numeric --block-size wins and asks for it.
            digit_grouping: matches!(
                size_mode,
                Some(SizeMode::Block {
                    digit_grouping: true,
                    ..
                })
            ),
            block_size,
            width,
            quoting_style,
            show_control_chars: options.get_flag(options::SHOW_CONTROL_CHARS),
            indicator_style,
            time_format_recent,
            time_format_older,
            context,
            #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
            selinux_supported: uucore::selinux::is_selinux_enabled(),
            #[cfg(all(feature = "smack", target_os = "linux"))]
            smack_supported: uucore::smack::is_smack_enabled(),
            group_directories_first: options.get_flag(options::GROUP_DIRECTORIES_FIRST),
            line_ending: LineEnding::from_zero_flag(options.get_flag(options::ZERO)),
            dired,
            hyperlink,
            tab_size: tab_size.unwrap_or(SPACES_IN_TAB),
            #[cfg(feature = "json")]
            json_long,
        })
    }

    /// Check if leading info (inode and/or block size) should be displayed
    #[inline]
    pub(crate) fn should_display_leading_info(&self) -> bool {
        #[cfg(unix)]
        {
            self.inode || self.alloc_size
        }
        #[cfg(not(unix))]
        {
            self.alloc_size
        }
    }
}

fn parse_time_style(options: &clap::ArgMatches) -> Result<(String, Option<String>), LsError> {
    // TODO: Using correct locale string is not implemented.
    const LOCALE_FORMAT: (&str, Option<&str>) = ("%b %e %H:%M", Some("%b %e  %Y"));

    // Convert time_styles references to owned String/option.
    #[expect(clippy::unnecessary_wraps, reason = "internal result helper")]
    fn ok((recent, older): (&str, Option<&str>)) -> Result<(String, Option<String>), LsError> {
        Ok((recent.to_string(), older.map(String::from)))
    }

    if let Some(field) = options
        .get_one::<String>(options::TIME_STYLE)
        .map(Cow::from)
        .or_else(|| std::env::var("TIME_STYLE").ok().map(Cow::from))
    {
        //If both FULL_TIME and TIME_STYLE are present
        //The one added last is dominant
        if options.get_flag(options::FULL_TIME)
            && options.indices_of(options::FULL_TIME).unwrap().next_back()
                > options.indices_of(options::TIME_STYLE).unwrap().next_back()
        {
            ok((format::FULL_ISO, None))
        } else {
            let field = if let Some(field) = field.strip_prefix("posix-") {
                // In the C/POSIX time locale (also when no locale variable is set),
                // any posix- style means "locale"; otherwise strip the prefix.
                if ["LC_ALL", "LC_TIME", "LANG"]
                    .into_iter()
                    .find_map(|key| std::env::var_os(key).filter(|v| !v.is_empty()))
                    .is_none_or(|v| v == "C" || v == "POSIX")
                {
                    return ok(LOCALE_FORMAT);
                }
                field
            } else {
                &field
            };

            // Resolve only unique prefixes, leaving ambiguous or invalid values
            // unchanged so they produce the existing time-style error.
            let mut styles = ["full-iso", "long-iso", "iso", "locale"]
                .into_iter()
                .filter(|style| style.starts_with(field));
            let field = match (styles.next(), styles.next()) {
                (Some(style), None) => style,
                _ => field,
            };

            match field {
                "full-iso" => ok((format::FULL_ISO, None)),
                "long-iso" => ok((format::LONG_ISO, None)),
                // ISO older format needs extra padding.
                "iso" => Ok((
                    "%m-%d %H:%M".to_string(),
                    Some(format::ISO.to_string() + " "),
                )),
                "locale" => ok(LOCALE_FORMAT),
                // `field` can be empty here (e.g. --time-style=posix-), so test
                // the prefix instead of unwrapping the first char.
                _ if field.starts_with('+') => {
                    // Formats are (optionally) separated by a newline:
                    // FORMAT1 NEWLINE FORMAT2 -> FORMAT1 for older files, FORMAT2 for recent.
                    // A single format applies to all files (stored as recent).
                    let formats: Vec<_> = field[1..].split('\n').collect();
                    match formats.as_slice() {
                        [format] => ok((*format, None)),
                        [older, recent] => ok((*recent, Some(*older))),
                        _ => Err(LsError::TimeStyleParseError(String::from(field))),
                    }
                }
                _ => Err(LsError::TimeStyleParseError(String::from(field))),
            }
        }
    } else if options.get_flag(options::FULL_TIME) {
        ok((format::FULL_ISO, None))
    } else {
        ok(LOCALE_FORMAT)
    }
}

#[cfg(test)]
mod tests {
    use super::short_tab_size_with_equals;
    use std::ffi::OsString;

    fn tab_size(args: &[&str]) -> Option<String> {
        let args: Vec<OsString> = std::iter::once("ls")
            .chain(args.iter().copied())
            .map(OsString::from)
            .collect();
        short_tab_size_with_equals(crate::uu_app(), &args)
    }

    #[test]
    fn test_short_tab_size_keeps_equals() {
        assert_eq!(tab_size(&["-T=5"]), Some("=5".to_owned()));
        assert_eq!(tab_size(&["-lT=5"]), Some("=5".to_owned()));
        assert_eq!(tab_size(&["-T", "=5"]), None);
        assert_eq!(tab_size(&["-T5"]), None);
        assert_eq!(tab_size(&["--tabsize=5"]), None);
        assert_eq!(tab_size(&["-T=5", "--tabsize=8"]), None);
        assert_eq!(tab_size(&["--tabsize=8", "-T=5"]), Some("=5".to_owned()));
    }

    #[test]
    fn test_short_tab_size_skips_option_values() {
        // `-T=5` is the pattern of `-I`, not a tab size.
        assert_eq!(tab_size(&["-I", "-T=5"]), None);
        assert_eq!(tab_size(&["--ignore", "-T=5"]), None);
        assert_eq!(tab_size(&["-IT=5"]), None);
        assert_eq!(tab_size(&["--", "-T=5"]), None);
        assert_eq!(tab_size(&["--color", "-T=5"]), Some("=5".to_owned()));
    }
}
