// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) somegroup nlink tabsize dired subdired dtype colorterm stringly
// spell-checker:ignore nohash strtime clocale ilog drwxr oneline

use core::ops::RangeInclusive;
use std::cell::LazyCell;
#[cfg(unix)]
use std::fmt::Display;
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::sync::LazyLock;
use std::time::SystemTime;
/// Show the directory name in the case where several arguments are given to ls
use std::{borrow::Cow, iter};
use std::{
    ffi::{OsStr, OsString},
    fmt::Write as FmtWrite,
    fs::{self, DirEntry, FileType, Metadata},
    io::{BufWriter, Stdout, Write},
};

use ansi_width::ansi_width;
use glob::MatchOptions;
#[cfg(unix)]
use rustc_hash::FxHashMap;
use term_grid::{DEFAULT_SEPARATOR_SIZE, Direction, Filling, Grid, GridOptions};

#[cfg(unix)]
use uucore::entries;
#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "macos",
    target_os = "netbsd"
))]
use uucore::fsxattr::has_acl;
#[cfg(unix)]
use uucore::libc::{dev_t, major, minor};
use uucore::{
    error::UResult,
    format::human::human_readable,
    fs::display_permissions,
    fsext::metadata_get_time,
    i18n::{UEncoding, decimal::locale_grouping_separator, get_ctype_encoding},
    line_ending::LineEnding,
    os_str_as_bytes_lossy, os_string_from_vec,
    quoting_style::{QuotingStyle, locale_aware_escape_dir_name, locale_aware_escape_name},
    show,
    time::{FormatSystemTimeFallback, format_system_time},
};

use crate::colors::{StyleManager, color_name};
use crate::config::Files;
use crate::dired::{self, DiredOutput, NameSpan};
use crate::{Config, ListState, LsError, PathData, get_block_size};
use lscolors::Indicator;

/// Width of the standard Unix permissions string (one file-type char plus
/// nine permission bits, e.g. `drwxr-xr-x`).
const PERMISSIONS_WIDTH: usize = 10;

// Fields that can be removed or added to the long format
pub(crate) struct LongFormat {
    pub(crate) author: bool,
    pub(crate) group: bool,
    pub(crate) owner: bool,
    pub(crate) numeric_uid_gid: bool,
}

pub(crate) struct PaddingCollection {
    #[cfg(unix)]
    pub(crate) inode: usize,
    pub(crate) link_count: usize,
    pub(crate) uname: usize,
    pub(crate) group: usize,
    pub(crate) context: usize,
    pub(crate) size: usize,
    #[cfg(unix)]
    pub(crate) major: usize,
    #[cfg(unix)]
    pub(crate) minor: usize,
    pub(crate) block_size: usize,
    /// Width of the permissions field. [`PERMISSIONS_WIDTH`] by default
    /// (e.g. `drwxr-xr-x`), or one more when any listed item has an ACL or
    /// non-trivial security context and an extra column must be reserved for
    /// the `+`/`.` indicator.
    pub(crate) permissions: usize,
}

pub(crate) struct DisplayItemName {
    pub(crate) displayed: OsString,
    /// Where the name sits inside `displayed`, for `--dired`.
    pub(crate) dired_name: NameSpan,

    /// Opening quote before coloring, hyperlinks and other prefixes.
    quoted: bool,
}

/// Only the information needed to print a non-long listing.
struct DisplayWithQuote<'a> {
    displayed: Cow<'a, OsStr>,
    quoted: bool,
    reset_before_first_style: bool,
}

// A quote that belongs to the filename must not trigger alignment. Only
// styles that sometimes add quotes can mix padded and unpadded names.
fn is_quoted(name: &OsStr, style: QuotingStyle) -> bool {
    match style {
        QuotingStyle::C_MAYBE => name.as_encoded_bytes().starts_with(b"\""),
        QuotingStyle::Shell {
            always_quote: false,
            ..
        } => {
            matches!(name.as_encoded_bytes().first(), Some(b'\'' | b'"'))
        }
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndicatorStyle {
    Slash,
    FileType,
    Classify,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Format {
    Columns,
    Long,
    OneLine,
    Across,
    Commas,
    Json,
}

#[allow(dead_code)]
enum SizeOrDeviceId {
    Size(String),
    Device(String, String),
}

/// or the recursive flag is passed.
///
/// ```no-exec
/// $ ls -R
/// .:                  <- This is printed by this function
/// dir1 file1 file2
///
/// dir1:               <- This as well
/// file11
/// ```
/// Returns the number of bytes the rendered name occupies, which `--dired`
/// needs to place the header in `//SUBDIRED//`.
pub fn show_dir_name(
    path_data: &PathData,
    out: &mut BufWriter<Stdout>,
    config: &Config,
) -> std::io::Result<usize> {
    let escaped_name =
        locale_aware_escape_dir_name(path_data.path().as_os_str(), config.quoting_style);

    let escaped_name = protect_line_breaks(escaped_name, config);
    let name = if config.hyperlink && !config.dired {
        create_hyperlink(&escaped_name, &hyperlink_prefix(path_data))
    } else {
        escaped_name
    };

    write_os_str(out, &name)?;
    write!(out, ":")?;
    Ok(name.len())
}

fn escape_name_with_locale(name: &OsStr, config: &Config) -> OsString {
    let comma_separated =
        config.format == Format::Commas && os_str_as_bytes_lossy(name).contains(&b',');

    // Format::Commas forces quoting.
    let style = if comma_separated {
        config.quoting_style.always_quote(true)
    } else {
        config.quoting_style
    };

    let escaped = locale_aware_escape_name(name, style);

    let escaped = if comma_separated && style == QuotingStyle::Escape {
        escaped.to_string_lossy().replace(',', "\\,").into()
    } else {
        escaped
    };

    protect_line_breaks(escaped, config)
}

// GNU ls 9.13 replaces embedded newlines even in piped ls -1. Explicit raw output,
// dired offsets and unlimited single-row layouts permit embedded newlines.
fn hide_line_breaks(config: &Config) -> bool {
    config.line_ending == LineEnding::Newline
        && !config.show_control_chars
        && !config.dired
        && (config.width != 0 || matches!(config.format, Format::Long | Format::OneLine))
}

fn protect_line_breaks(escaped: OsString, config: &Config) -> OsString {
    if hide_line_breaks(config) {
        let bytes = os_str_as_bytes_lossy(&escaped);
        if bytes.contains(&b'\n') {
            return os_string_from_vec(
                bytes
                    .iter()
                    .map(|&byte| if byte == b'\n' { b'?' } else { byte })
                    .collect(),
            )
            .expect("escaped names are valid on the target platform");
        }
    }

    escaped
}

pub fn should_display(entry: &DirEntry, file_name: &OsStr, config: &Config) -> bool {
    (config.files != Files::Normal || !is_hidden(entry, file_name))
        && !is_ignored(file_name, config)
}

pub(crate) fn is_ignored(file_name: &OsStr, config: &Config) -> bool {
    if config.ignore_patterns.is_empty() {
        return false;
    }
    let options = MatchOptions {
        // setting require_literal_leading_dot to match behavior in GNU ls
        require_literal_leading_dot: true,
        require_literal_separator: false,
        case_sensitive: true,
    };

    // If the decoding fails, still match best we can
    // FIXME: use OsStrings or Paths once we have a glob crate that supports it:
    // https://github.com/rust-lang/glob/issues/23
    // https://github.com/rust-lang/glob/issues/78
    // https://github.com/BurntSushi/ripgrep/issues/1250

    let file_name = match file_name.to_str() {
        Some(s) => Cow::Borrowed(s),
        None => file_name.to_string_lossy(),
    };

    config
        .ignore_patterns
        .iter()
        .any(|p| p.matches_with(&file_name, options))
}

fn display_dir_entry_size(
    entry: &PathData,
    config: &Config,
    state: &mut ListState,
) -> (usize, usize, usize, usize, usize, usize) {
    // TODO: Cache/memorize the display_* results so we don't have to recalculate them.
    if let Some(md) = entry.metadata() {
        let (size_len, major_len, minor_len) = match display_len_or_rdev(md, config) {
            SizeOrDeviceId::Device(major, minor) => {
                (major.len() + minor.len() + 2usize, major.len(), minor.len())
            }
            SizeOrDeviceId::Size(size) => (size.chars().count(), 0usize, 0usize),
        };
        #[cfg(unix)]
        let nlink_len = digits(md.nlink());
        #[cfg(not(unix))]
        let nlink_len = display_symlink_count(md).len();
        (
            nlink_len,
            display_uname(md, config, &mut state.uid_cache).len(),
            display_group(md, config, &mut state.gid_cache).len(),
            size_len,
            major_len,
            minor_len,
        )
    } else {
        (0, 0, 0, 0, 0, 0)
    }
}

#[cfg(unix)]
fn digits(num: u64) -> usize {
    (num.checked_ilog10().unwrap_or(0) + 1) as usize
}

// A simple, performant, ExtendPad trait to add a string to a Vec<u8>, padding with spaces
// on the left or right, without making additional copies, or using formatting functions.
pub trait ExtendPad {
    fn extend_pad_left(&mut self, string: &str, count: usize);
    fn extend_pad_right(&mut self, string: &str, count: usize);
}

impl ExtendPad for Vec<u8> {
    fn extend_pad_left(&mut self, string: &str, count: usize) {
        if string.len() < count {
            self.extend(iter::repeat_n(b' ', count - string.len()));
        }
        self.extend(string.as_bytes());
    }

    fn extend_pad_right(&mut self, string: &str, count: usize) {
        self.extend(string.as_bytes());
        if string.len() < count {
            self.extend(iter::repeat_n(b' ', count - string.len()));
        }
    }
}

// TODO: Consider converting callers to use ExtendPad instead, as it avoids
// additional copies.
fn pad_left(string: &str, count: usize) -> String {
    format!("{string:>count$}")
}

/// Returns the alternate-access indicator that follows the 9-bit permission
/// string in long-format output: `+` for an ACL, `.` for a non-trivial
/// security context without one, otherwise a space (which acts as a
/// placeholder so columns line up across items that don't carry an indicator
/// themselves).
///
/// As in GNU ls, an ACL outranks a security context.
fn alt_access_indicator(item: &PathData, config: &Config, is_acl_set: bool) -> u8 {
    if is_acl_set {
        b'+'
    } else if item.security_context(config).len() > 1 {
        b'.'
    } else {
        b' '
    }
}

/// Checks if any item names will be displayed with quotes.
fn has_quoted_names(items: &[PathData], config: &Config) -> bool {
    matches!(
        config.quoting_style,
        QuotingStyle::C_MAYBE
            | QuotingStyle::Shell {
                always_quote: false,
                ..
            }
    ) && items.iter().any(|item| {
        let name = escape_name_with_locale(item.display_name(), config);
        is_quoted(&name, config.quoting_style)
    })
}

/// Calculates padding for security context display if context is enabled.
fn calculate_context_padding(items: &[PathData], config: &Config) -> Option<usize> {
    config.context.then(|| {
        items
            .iter()
            .map(|item| item.security_context(config).len())
            .fold(1, usize::max)
    })
}

/// Displays items in long format (-l).
fn display_items_long(
    items: &[PathData],
    config: &Config,
    state: &mut ListState,
    dired: &mut DiredOutput,
) -> UResult<()> {
    let quoted = has_quoted_names(items, config);
    let padding_collection = calculate_padding_collection(items, config, state);

    for item in items {
        display_item_long(item, &padding_collection, config, state, dired, quoted)?;
    }
    Ok(())
}

/// Displays items in non-long formats (columns, across, commas, oneline).
fn display_items_non_long(
    items: &[PathData],
    config: &Config,
    state: &mut ListState,
) -> UResult<()> {
    // `-Z`, `--context`:
    // Display the SELinux security context or '?' if none is found.
    let prefix_context = calculate_context_padding(items, config);
    let padding = calculate_padding_collection(items, config, state);

    // Apply normal color to non-filename output
    if let Some(style_manager) = &mut state.style_manager {
        write!(state.out, "{}", style_manager.apply_normal())?;
    }

    let display_leading = config.should_display_leading_info();
    // Borrow literal names when there is no metadata or decoration to add.
    let undecorated = !config.hyperlink
        && config.indicator_style.is_none()
        && !display_leading
        && prefix_context.is_none()
        && state.style_manager.is_none();
    // Only grids need the complete set of names before printing.
    let grid = matches!(config.format, Format::Columns | Format::Across);
    let mut names = Vec::with_capacity(if grid { items.len() } else { 0 });
    let commas = config.format == Format::Commas;
    let width = usize::from(config.width);
    let mut column = 0;

    // Vertical grids are composed down columns but written across rows.
    // Defer the initial reset until the first styled cell in output order.
    // Use the renderer's prefix length, never a search in filename bytes.
    let defer_reset = config.format == Format::Columns
        && config.width != 0
        && !display_leading
        && prefix_context.is_none()
        && state
            .style_manager
            .as_mut()
            .is_some_and(|style| !std::mem::replace(&mut style.initial_reset_is_done, true));

    let hide_newlines = hide_line_breaks(config);
    for (index, item) in items.iter().enumerate() {
        let name = item.display_name();
        let name = if undecorated
            && match config.quoting_style {
                QuotingStyle::Literal { show_control: true } => {
                    !(hide_newlines && name.as_encoded_bytes().contains(&b'\n'))
                }
                QuotingStyle::Escape => name
                    .as_encoded_bytes()
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')),
                _ => false,
            } {
            DisplayWithQuote {
                displayed: Cow::Borrowed(name),
                quoted: false,
                reset_before_first_style: false,
            }
        } else {
            let more_info = if display_leading {
                let mut s = Vec::new();
                display_additional_leading_info(item, &padding, config, &mut s)?;
                Some(String::from_utf8(s).unwrap()) // Always UTF-8
            } else {
                None
            };
            let cell = display_item_name(
                item,
                config,
                prefix_context,
                more_info,
                state.style_manager.as_mut(),
                LazyCell::new(|| 0),
            );
            DisplayWithQuote {
                displayed: Cow::Owned(cell.displayed),
                quoted: cell.quoted,
                reset_before_first_style: defer_reset && cell.dired_name.offset != 0,
            }
        };
        if grid {
            names.push(name);
            continue;
        }

        let last = index + 1 == items.len();
        if commas {
            let cell_width = if width == 0 {
                0
            } else {
                ansi_width(&grid_text(&name.displayed))
            };
            if index != 0 {
                // Allow room for the trailing comma except on the last item.
                if width != 0 && column + cell_width + usize::from(!last) > width {
                    state.out.write_all(&[b',', config.line_ending as u8])?;
                    column = 0;
                } else {
                    state.out.write_all(b", ")?;
                }
            }
            column += cell_width + 2;
        }
        write_os_str(&mut state.out, &name.displayed)?;
        if !commas || last {
            state.out.write_all(&[config.line_ending as u8])?;
        }
    }
    if defer_reset
        && !names.iter().any(|name| name.reset_before_first_style)
        && let Some(style) = &mut state.style_manager
    {
        style.initial_reset_is_done = false;
    }

    match config.format {
        Format::Columns => display_grid(names, config, Direction::TopToBottom, &mut state.out),
        Format::Across => display_grid(names, config, Direction::LeftToRight, &mut state.out),
        _ => Ok(()),
    }
}

pub fn display_items(
    items: &[PathData],
    config: &Config,
    state: &mut ListState,
    dired: &mut DiredOutput,
) -> UResult<()> {
    if config.format == Format::Long {
        display_items_long(items, config, state, dired)
    } else {
        display_items_non_long(items, config, state)
    }
}

// The C locale measures printable ASCII only, even when a sequence of
// high bytes happens to be valid UTF-8. Always write the original bytes.
fn grid_text(name: &OsStr) -> Cow<'_, str> {
    let bytes = name.as_encoded_bytes();
    if !bytes.is_ascii() && get_ctype_encoding() == UEncoding::Ascii {
        return Cow::Owned(
            bytes
                .iter()
                .copied()
                .filter(u8::is_ascii)
                .map(char::from)
                .collect(),
        );
    }
    name.to_string_lossy()
}

pub(crate) fn name_width(name: &OsStr, config: &Config) -> usize {
    let quoted = escape_name_with_locale(name, config);
    ansi_width(&grid_text(&quoted))
}

fn display_grid(
    mut names: Vec<DisplayWithQuote>,
    config: &Config,
    direction: Direction,
    out: &mut BufWriter<Stdout>,
) -> UResult<()> {
    if config.width == 0 {
        // If the width is 0 we print one single line
        let mut printed_something = false;
        for name in names {
            if printed_something {
                write!(out, "  ")?;
            }
            printed_something = true;
            write_os_str(out, &name.displayed)?;
        }
        if printed_something {
            write!(out, "{}", config.line_ending)?;
        }
    } else {
        // Indent unquoted entries when aligning them with quoted names.
        let align_quotes = names.iter().any(|name| name.quoted);
        if align_quotes {
            for name in &mut names {
                if !name.quoted {
                    let mut padded = OsString::with_capacity(name.displayed.len() + 1);
                    padded.push(" ");
                    padded.push(&*name.displayed);
                    name.displayed = Cow::Owned(padded);
                }
            }
        }

        // The grid needs text to measure columns. Borrow UTF-8 names directly
        // and keep the original bytes for output if any conversion was lossy.
        let cells: Vec<_> = names
            .iter()
            .map(|name| grid_text(&name.displayed))
            .collect();
        let grid = Grid::new(
            cells,
            GridOptions {
                filling: Filling::Spaces(DEFAULT_SEPARATOR_SIZE),
                direction,
                width: usize::from(config.width),
            },
        );
        write_grid(out, &names, &grid, direction, config, align_quotes)?;
    }
    Ok(())
}

// Grid measures the columns. Write the native names directly to preserve
// undecodable bytes, and use the selected record terminator for every row.
fn write_grid(
    out: &mut impl Write,
    names: &[DisplayWithQuote],
    grid: &Grid<Cow<'_, str>>,
    direction: Direction,
    config: &Config,
    align_quotes: bool,
) -> std::io::Result<()> {
    let tab_size = std::num::NonZeroUsize::new(config.tab_size);
    let rows = grid.row_count();
    let widths = grid.column_widths();
    let mut padding = Vec::new();
    let mut reset_written = false;
    for row in 0..rows {
        let mut cursor = 0;
        let mut start = 0;
        for (column, width) in widths.iter().enumerate() {
            let index = match direction {
                Direction::LeftToRight => row * widths.len() + column,
                Direction::TopToBottom => column * rows + row,
            };
            let Some(name) = names.get(index) else { break };
            // Tab stops are relative to the line, not to the previous cell.
            padding.clear();
            if let Some(tab_size) = tab_size
                && start / tab_size > (cursor + 1) / tab_size
            {
                // Use tabs only while a stop more than one column away
                // is reachable. With -T1 the last column is always a space.
                let tabs = start / tab_size - cursor / tab_size - usize::from(tab_size.get() == 1);
                padding.resize(tabs, b'\t');
                cursor = (cursor / tab_size + tabs) * tab_size.get();
            }
            padding.resize(padding.len() + start - cursor, b' ');
            out.write_all(&padding)?;
            if !reset_written && name.reset_before_first_style {
                // Only the first styled cell needs to split off the quote
                // indent. Never infer padding from the filename bytes.
                let bytes = os_str_as_bytes_lossy(&name.displayed);
                let (indent, rest) = bytes.split_at(usize::from(align_quotes && !name.quoted));
                out.write_all(indent)?;
                out.write_all(crate::colors::ANSI_RESET.as_bytes())?;
                out.write_all(rest)?;
                reset_written = true;
            } else {
                write_os_str(out, &name.displayed)?;
            }
            if column + 1 < widths.len() {
                cursor = start + ansi_width(&grid_text(&name.displayed));
            }
            start += width + DEFAULT_SEPARATOR_SIZE;
        }
        out.write_all(&[config.line_ending as u8])?;
    }
    Ok(())
}

fn display_additional_leading_info(
    item: &PathData,
    padding: &PaddingCollection,
    config: &Config,
    out: &mut impl Write,
) -> UResult<()> {
    #[cfg(unix)]
    {
        if config.inode {
            let inode = padding.inode;
            if let Some(md) = item.metadata() {
                write!(out, "{:>inode$} ", display_inode(md))?;
            } else {
                write!(out, "{:>inode$} ", '?')?;
            }
        }
    }

    if config.alloc_size {
        let s: Cow<'_, str> = if let Some(md) = item.metadata() {
            display_size(get_block_size(md, config), config).into()
        } else {
            "?".into()
        };
        // extra space is insert to align the sizes, as needed for all formats, except for the comma format.
        if config.format == Format::Commas {
            out.write_all(s.as_bytes())?;
            out.write_all(b" ")?;
        } else {
            let block_size = padding.block_size;
            write!(out, "{s:>block_size$} ")?;
        }
    }

    Ok(())
}

// Currently getpwuid is `linux` target only. If it's broken state.out into
// a posix-compliant attribute this can be updated...
#[cfg(unix)]
pub(crate) fn display_uname<'a>(
    metadata: &Metadata,
    config: &Config,
    uid_cache: &'a mut FxHashMap<u32, String>,
) -> &'a String {
    let uid = metadata.uid();

    uid_cache.entry(uid).or_insert_with(|| {
        if config.long.numeric_uid_gid {
            uid.to_string()
        } else {
            entries::uid2usr(uid).unwrap_or_else(|_| uid.to_string())
        }
    })
}

#[cfg(unix)]
pub(crate) fn display_group<'a>(
    metadata: &Metadata,
    config: &Config,
    gid_cache: &'a mut FxHashMap<u32, String>,
) -> &'a String {
    let gid = metadata.gid();
    gid_cache.entry(gid).or_insert_with(|| {
        if config.long.numeric_uid_gid {
            gid.to_string()
        } else {
            entries::gid2grp(gid).unwrap_or_else(|_| gid.to_string())
        }
    })
}

#[cfg(not(unix))]
fn display_uname(_metadata: &Metadata, config: &Config, _uid_cache: &mut ()) -> &'static str {
    // No uid to report on this platform; with `-n` fall back to "0" so the
    // output still looks numeric, matching the intent of --numeric-uid-gid.
    if config.long.numeric_uid_gid {
        "0"
    } else {
        "somebody"
    }
}

#[cfg(not(unix))]
fn display_group(_metadata: &Metadata, config: &Config, _gid_cache: &mut ()) -> &'static str {
    if config.long.numeric_uid_gid {
        return "0";
    }
    "somegroup"
}

pub(crate) fn display_date(
    metadata: &Metadata,
    config: &Config,
    recent_time_range: &RangeInclusive<SystemTime>,
    out: &mut Vec<u8>,
) -> UResult<()> {
    let Some(time) = metadata_get_time(metadata, config.time) else {
        out.extend(b"???");
        return Ok(());
    };

    // Use "recent" format if the given date is considered recent (i.e., in the last 6 months),
    // or if no "older" format is available.
    let fmt = match &config.time_format_older {
        Some(time_format_older) if !recent_time_range.contains(&time) => time_format_older,
        _ => &config.time_format_recent,
    };

    format_system_time(out, time, fmt, FormatSystemTimeFallback::Integer)
}

fn display_len_or_rdev(metadata: &Metadata, config: &Config) -> SizeOrDeviceId {
    #[cfg(all(unix, not(target_os = "illumos")))]
    {
        let ft = metadata.file_type();
        if ft.is_char_device() || ft.is_block_device() {
            // A type cast is needed here as the `dev_t` type varies across OSes.
            let dev = metadata.rdev() as dev_t;
            let major = major(dev);
            let minor = minor(dev);
            return SizeOrDeviceId::Device(major.to_string(), minor.to_string());
        }
    }
    let length = metadata.len().div_ceil(config.file_unit.divisor);
    SizeOrDeviceId::Size(if config.digit_grouping {
        group_digits(length)
    } else {
        human_readable(length, config.file_unit.format)
    })
}

pub fn display_size(size: u64, config: &Config) -> String {
    if config.digit_grouping {
        return group_digits(size);
    }
    human_readable(size, config.allocation_unit.format)
}

/// Add the locale grouping requested by a leading apostrophe in `--block-size`.
fn group_digits(size: u64) -> String {
    let digits = size.to_string();
    let separator = locale_grouping_separator();
    let mut grouped = String::with_capacity(digits.len() * 2);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push_str(separator);
        }
        grouped.push(digit);
    }
    grouped
}

/// Takes a [`PathData`] struct and returns a cell with a name ready for displaying.
///
/// This function relies on the following parameters in the provided `&Config`:
/// * `config.quoting_style` to decide how we will escape `name` using [`locale_aware_escape_name`].
/// * `config.inode` decides whether to display inode numbers beside names using [`display_inode`].
/// * `config.color` decides whether it's going to color `name` using [`color_name`].
/// * `config.indicator_style` to append specific characters to `name` using [`classify_file`].
/// * `config.format` to display symlink targets if `Format::Long`. This function is also
///   responsible for coloring symlink target names if `config.color` is specified.
/// * `config.context` to prepend security context to `name` if compiled with `feat_selinux`.
/// * `config.hyperlink` decides whether to hyperlink the item
///
/// Note that non-unicode sequences in symlink targets are dealt with using
/// [`std::path::Path::to_string_lossy`].
#[allow(clippy::cognitive_complexity)]
fn display_item_name(
    path: &PathData,
    config: &Config,
    prefix_context: Option<usize>,
    more_info: Option<String>,
    mut style_manager: Option<&mut StyleManager>,
    current_column: LazyCell<usize, impl FnOnce() -> usize>,
) -> DisplayItemName {
    // This is our return value. We start by `&path.display_name` and modify it along the way.
    let mut name = escape_name_with_locale(path.display_name(), config);
    let quoted = is_quoted(&name, config.quoting_style);

    let is_wrap =
        |namelen: usize| config.width != 0 && *current_column + namelen > config.width.into();

    // Both halves of a long symlink entry link to the same resolved path.
    let hyperlink = config.hyperlink.then(|| hyperlink_prefix(path));
    if let Some(prefix) = &hyperlink {
        name = create_hyperlink(&name, prefix);
    }

    // `--dired` reports the name only, so measure it before coloring.
    let mut dired_name = NameSpan {
        offset: 0,
        len: if config.dired { name.len() } else { 0 },
    };

    if let Some(style_manager) = style_manager.as_mut() {
        let len = name.len();
        name = color_name(name, path, style_manager, None, is_wrap(len));
        dired_name.offset = style_manager.last_style_prefix_len();
    }

    if config.format != Format::Long
        && let Some(info) = more_info
    {
        let old_name = name;
        name = info.into();
        name.push(&old_name);
    }

    let is_long_symlink = config.format == Format::Long
        && path.file_type().is_some_and(FileType::is_symlink)
        && !path.must_dereference;

    if !is_long_symlink && let Some(c) = indicator_char(path, config.indicator_style) {
        let _ = name.write_char(c);
    }

    if is_long_symlink {
        let has_mi_or_or = style_manager.as_ref().is_some_and(|sm| {
            sm.has_indicator_style(Indicator::OrphanedSymbolicLink)
                || sm.has_indicator_style(Indicator::MissingFile)
        });
        // Only stat symlink target when:
        // 1. Color is enabled AND LS_COLORS has mi= or or=, OR
        // 2. Long format AND (--classify or --file-type)
        let should_stat_target = has_mi_or_or
            || matches!(
                config.indicator_style,
                Some(IndicatorStyle::Classify | IndicatorStyle::FileType)
            );

        match path.path().read_link() {
            Ok(target_path) => {
                name.push(" -> ");

                // We might as well color the symlink output after the arrow.
                // This makes extra system calls, but provides important information that
                // people run `ls -l --color` are very interested in.
                let mut escaped_target = escape_name_with_locale(target_path.as_os_str(), config);
                if let Some(prefix) = &hyperlink {
                    escaped_target = create_hyperlink(&escaped_target, prefix);
                }

                // We get the absolute path to be able to construct PathData with valid Metadata.
                // This is because relative symlinks will fail to get_metadata.
                if should_stat_target {
                    let absolute_target = if target_path.is_relative() {
                        match path.path().parent() {
                            Some(p) => &p.join(&target_path),
                            None => &target_path,
                        }
                    } else {
                        &target_path
                    };
                    match fs::canonicalize(absolute_target) {
                        Ok(resolved_target) => {
                            let target_data = PathData::new(
                                resolved_target.as_path().into(),
                                None,
                                target_path.file_name().map(Cow::Borrowed),
                                config,
                                false,
                                false,
                            );

                            let target_display = if let Some(style_manager) = style_manager {
                                let md = match target_data.metadata() {
                                    Some(md) => Some(Cow::Borrowed(md)),
                                    None => {
                                        target_data.p_buf.symlink_metadata().ok().map(Cow::Owned)
                                    }
                                };
                                // Check if the target actually needs coloring
                                if style_manager
                                    .colors
                                    .style_for_path_with_metadata(&target_data.p_buf, md.as_deref())
                                    .is_some()
                                {
                                    // Only apply coloring if there's actually a style
                                    color_name(
                                        escaped_target,
                                        &target_data,
                                        style_manager,
                                        None,
                                        is_wrap(name.len()),
                                    )
                                } else {
                                    // For regular files with no coloring, just use plain text
                                    escaped_target
                                }
                            } else {
                                escaped_target
                            };
                            name.push(target_display);
                            // Add appropriate indicator based on indicator_style
                            if let Some(c) = indicator_char(&target_data, config.indicator_style) {
                                let _ = name.write_char(c);
                            }
                        }
                        Err(_) => {
                            if let Some(style_manager) = &mut style_manager {
                                name.push(style_manager.apply_missing_target_style(
                                    escaped_target,
                                    is_wrap(name.len()),
                                ));
                            } else {
                                // If no coloring is required, we just use target as is.
                                // with the right quoting
                                name.push(escaped_target);
                            }
                        }
                    }
                } else {
                    name.push(&escaped_target);
                    // Grouping follows directory links, so -p also marks
                    // directory targets in the long listing in this mode.
                    if config.group_directories_first
                        && config.indicator_style == Some(IndicatorStyle::Slash)
                        && path.path().is_dir()
                    {
                        name.push("/");
                    }
                }
            }
            Err(err) => {
                // When the metadata could not be read either, the failure has already
                // been reported by `PathData::metadata()`; GNU prints a single
                // diagnostic and no link target in that case.
                if path.metadata().is_some() {
                    show!(LsError::IOErrorContext(
                        path.path().to_path_buf(),
                        err,
                        false
                    ));
                }
            }
        }
    }

    // Prepend the security context to the `name` and adjust `width` in order
    // to get correct alignment from later calls to`display_grid()`.
    if config.context
        && let Some(pad_count) = prefix_context
    {
        let security_context: Cow<'_, str> = if matches!(config.format, Format::Commas) {
            path.security_context(config).into()
        } else {
            pad_left(path.security_context(config), pad_count).into()
        };

        let old_name = name;
        name = OsString::with_capacity(security_context.len() + 1 + old_name.len());
        name.push(security_context.as_ref());
        name.push(" ");
        name.push(old_name);
    }

    DisplayItemName {
        displayed: name,
        dired_name,
        quoted,
    }
}

/// This writes to the [`BufWriter`] `state.out` a single string of the output of `ls -l`.
///
/// It writes the following keys, in order:
/// * `inode` ([`display_inode`], config-optional)
/// * `permissions` ([`display_permissions`])
/// * `symlink_count` ([`display_symlink_count`])
/// * `owner` ([`display_uname`], config-optional)
/// * `group` ([`display_group`], config-optional)
/// * `author` ([`display_uname`], config-optional)
/// * `size / rdev` ([`display_len_or_rdev`])
/// * `system_time` ([`display_date`])
/// * `item_name` ([`display_item_name`])
///
/// This function needs to display information in columns:
/// * permissions and `system_time` are already guaranteed to be pre-formatted in fixed length.
/// * `item_name` is the last column and is left-aligned.
/// * Everything else needs to be padded using [`pad_left`].
///
/// That's why we have the parameters:
/// ```txt
///    longest_link_count_len: usize,
///    longest_uname_len: usize,
///    longest_group_len: usize,
///    longest_context_len: usize,
///    longest_size_len: usize,
/// ```
/// that decide the maximum possible character count of each field.
#[allow(clippy::write_literal)]
#[allow(clippy::cognitive_complexity)]
fn display_item_long(
    item: &PathData,
    padding: &PaddingCollection,
    config: &Config,
    state: &mut ListState,
    dired: &mut DiredOutput,
    quoted: bool,
) -> UResult<()> {
    // apply normal color to non filename outputs
    if let Some(style_manager) = &mut state.style_manager {
        state
            .display_buf
            .extend(style_manager.apply_normal().as_bytes());
    }
    if config.dired {
        state.display_buf.extend(b"  ");
    }

    if config.should_display_leading_info() {
        // Write into the display buffer, not straight to the output, so that the
        // --dired byte offsets computed from its length include this prefix.
        display_additional_leading_info(item, padding, config, &mut state.display_buf)?;
    }

    if let Some(md) = item.metadata() {
        state
            .display_buf
            .extend(display_permissions(md, true).as_bytes());
        if padding.permissions > PERMISSIONS_WIDTH {
            state.display_buf.push(alt_access_indicator(
                item,
                config,
                item.acl.get().copied().unwrap_or(false),
            ));
        }
        state.display_buf.push(b' ');
        state
            .display_buf
            .extend_pad_left(&display_symlink_count(md), padding.link_count);

        if config.long.owner {
            state.display_buf.push(b' ');
            state.display_buf.extend_pad_right(
                display_uname(md, config, &mut state.uid_cache),
                padding.uname,
            );
        }

        if config.long.group {
            state.display_buf.push(b' ');
            state.display_buf.extend_pad_right(
                display_group(md, config, &mut state.gid_cache),
                padding.group,
            );
        }

        if config.context {
            state.display_buf.push(b' ');
            state
                .display_buf
                .extend_pad_right(item.security_context(config), padding.context);
        }

        // Author is only different from owner on GNU/Hurd, so we reuse
        // the owner, since GNU/Hurd is not currently supported by Rust.
        if config.long.author {
            state.display_buf.push(b' ');
            state.display_buf.extend_pad_right(
                display_uname(md, config, &mut state.uid_cache),
                padding.uname,
            );
        }

        match display_len_or_rdev(md, config) {
            SizeOrDeviceId::Size(size) => {
                state.display_buf.push(b' ');
                let width = size.chars().count();
                state
                    .display_buf
                    .extend(iter::repeat_n(b' ', padding.size.saturating_sub(width)));
                state.display_buf.extend(size.as_bytes());
            }
            SizeOrDeviceId::Device(major, minor) => {
                state.display_buf.push(b' ');
                state.display_buf.extend_pad_left(
                    &major,
                    #[cfg(not(unix))]
                    0usize,
                    #[cfg(unix)]
                    padding.major.max(
                        padding
                            .size
                            .saturating_sub(padding.minor.saturating_add(2usize)),
                    ),
                );
                state.display_buf.extend(b", ");
                state.display_buf.extend_pad_left(
                    &minor,
                    #[cfg(not(unix))]
                    0usize,
                    #[cfg(unix)]
                    padding.minor,
                );
            }
        }

        state.display_buf.push(b' ');
        display_date(md, config, &state.recent_time_range, &mut state.display_buf)?;
        state.display_buf.push(b' ');

        let item_display = display_item_name(
            item,
            config,
            None,
            None,
            state.style_manager.as_mut(),
            LazyCell::new(|| ansi_width(&String::from_utf8_lossy(&state.display_buf))),
        );

        let needs_space = quoted && !item_display.quoted;

        if config.dired {
            // The alignment space is not part of the name, it only shifts it.
            let dired_name = item_display.dired_name.shifted(usize::from(needs_space));
            let displayed_len = item_display.displayed.len() + usize::from(needs_space);
            update_dired_for_item(dired, state.display_buf.len(), displayed_len, dired_name);
        }

        if needs_space {
            state.display_buf.push(b' ');
        }
        write_os_str(&mut state.display_buf, &item_display.displayed)?;
        state.display_buf.push(config.line_ending as u8);
    } else {
        #[cfg(unix)]
        let leading_char = {
            if let Some(ft) = item.file_type() {
                if ft.is_char_device() {
                    'c'
                } else if ft.is_block_device() {
                    'b'
                } else if ft.is_symlink() {
                    'l'
                } else if ft.is_dir() {
                    'd'
                } else {
                    '-'
                }
            } else if item.is_dangling_link() {
                'l'
            } else {
                '-'
            }
        };
        #[cfg(not(unix))]
        let leading_char = {
            if let Some(ft) = item.file_type() {
                if ft.is_symlink() {
                    'l'
                } else if ft.is_dir() {
                    'd'
                } else {
                    '-'
                }
            } else if item.is_dangling_link() {
                'l'
            } else {
                '-'
            }
        };

        state.display_buf.push(leading_char as u8);
        state.display_buf.extend(b"?????????");
        if padding.permissions > PERMISSIONS_WIDTH {
            // Metadata is unknown, so we can't probe for ACLs; only the
            // security-context indicator is detectable here.
            state
                .display_buf
                .push(alt_access_indicator(item, config, false));
        }
        state.display_buf.push(b' ');
        state.display_buf.extend_pad_left("?", padding.link_count);

        if config.long.owner {
            state.display_buf.push(b' ');
            state.display_buf.extend_pad_right("?", padding.uname);
        }

        if config.long.group {
            state.display_buf.push(b' ');
            state.display_buf.extend_pad_right("?", padding.group);
        }

        if config.context {
            state.display_buf.push(b' ');
            state
                .display_buf
                .extend_pad_right(item.security_context(config), padding.context);
        }

        // Author is only different from owner on GNU/Hurd, so we reuse
        // the owner, since GNU/Hurd is not currently supported by Rust.
        if config.long.author {
            state.display_buf.push(b' ');
            state.display_buf.extend_pad_right("?", padding.uname);
        }

        let displayed_item = display_item_name(
            item,
            config,
            None,
            None,
            state.style_manager.as_mut(),
            LazyCell::new(|| ansi_width(&String::from_utf8_lossy(&state.display_buf))),
        );
        let date_len = 12;

        state.display_buf.push(b' ');
        state.display_buf.extend_pad_left("?", padding.size);
        state.display_buf.push(b' ');
        state.display_buf.extend_pad_left("?", date_len);
        state.display_buf.push(b' ');

        if config.dired {
            update_dired_for_item(
                dired,
                state.display_buf.len(),
                displayed_item.displayed.len(),
                displayed_item.dired_name,
            );
        }
        let displayed_item = displayed_item.displayed;
        write_os_str(&mut state.display_buf, &displayed_item)?;
        state.display_buf.push(config.line_ending as u8);
    }
    state.out.write_all(&state.display_buf)?;
    state.display_buf.clear();

    Ok(())
}

fn indicator_char(path: &PathData, style: Option<IndicatorStyle>) -> Option<char> {
    let style = style?;
    let sym = classify_file(path);

    match style {
        IndicatorStyle::Classify => sym,
        IndicatorStyle::FileType => sym.filter(|&c| c != '*'),
        IndicatorStyle::Slash => sym.filter(|&c| c == '/'),
    }
}

fn classify_file(path: &PathData) -> Option<char> {
    let file_type = path.file_type()?;

    if file_type.is_dir() {
        Some('/')
    } else if file_type.is_symlink() {
        Some('@')
    } else {
        #[cfg(unix)]
        {
            if file_type.is_socket() {
                Some('=')
            } else if file_type.is_fifo() {
                Some('|')
                // Safe unwrapping if the file was removed between listing and display
                // See https://github.com/uutils/coreutils/issues/5371
            } else if path.is_executable_file() {
                Some('*')
            } else {
                None
            }
        }
        #[cfg(not(unix))]
        None
    }
}

fn hyperlink_prefix(path: &PathData) -> OsString {
    // The `hostname` crate does not support WASI (no OS-level hostname API),
    // so we use an empty string for hyperlinks on WASI.
    #[cfg(not(target_os = "wasi"))]
    static HOSTNAME: LazyLock<OsString> = LazyLock::new(|| hostname::get().unwrap_or_default());
    #[cfg(target_os = "wasi")]
    static HOSTNAME: LazyLock<OsString> = LazyLock::new(OsString::new);

    let absolute_path = fs::canonicalize(path.path())
        .or_else(|_| {
            // A dangling link can still point to a useful absolute destination.
            use uucore::fs::{MissingHandling, ResolveMode, canonicalize};
            canonicalize(path.path(), MissingHandling::Missing, ResolveMode::Physical)
        })
        .unwrap_or_default();
    let head = "\x1b]8;;file://";
    let mut ret =
        OsString::with_capacity(head.len() + HOSTNAME.len() + absolute_path.as_os_str().len() + 2);
    ret.push(head);
    ret.push(HOSTNAME.as_os_str());

    // a set of safe ASCII bytes that don't need encoding
    #[cfg(not(windows))]
    let unencoded = |c| matches!(c, '_' | '-' | '.' | '~' | '/');
    #[cfg(windows)]
    let unencoded = |c| matches!(c, '_' | '-' | '.' | '~' | '/' | '\\' | ':');

    if absolute_path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || unencoded(b as char))
    {
        ret.push(absolute_path);
    } else {
        for &b in absolute_path.as_os_str().as_encoded_bytes() {
            if b.is_ascii_alphanumeric() || unencoded(b as char) {
                let _ = ret.write_char(b as char);
            } else {
                let _ = write!(ret, "%{b:02x}");
            }
        }
    }
    ret.push("\x1b\\");
    ret
}

fn create_hyperlink(name: &OsStr, prefix: &OsStr) -> OsString {
    let tail = "\x1b]8;;\x1b\\";
    let mut ret = OsString::with_capacity(prefix.len() + name.len() + tail.len());
    ret.push(prefix);
    ret.push(name);
    ret.push(tail);

    ret
}

#[cfg(windows)]
fn is_hidden(entry: &DirEntry, _file_name: &OsStr) -> bool {
    let metadata = entry.metadata().unwrap();
    let attr = metadata.file_attributes();
    (attr & 0x2) > 0
}

#[cfg(not(windows))]
fn is_hidden(_entry: &DirEntry, file_name: &OsStr) -> bool {
    file_name.as_encoded_bytes().starts_with(b".")
}

fn update_dired_for_item(
    dired: &mut DiredOutput,
    output_display_len: usize,
    displayed_len: usize,
    name: NameSpan,
) {
    let line_len = output_display_len + displayed_len + 1; // +1 for line ending
    dired::calculate_and_update_positions(
        dired,
        output_display_len + name.offset,
        name.len,
        line_len,
    );
}

#[cfg(unix)]
fn display_symlink_count(metadata: &Metadata) -> String {
    metadata.nlink().to_string()
}

#[cfg(unix)]
fn display_inode(metadata: &Metadata) -> impl Display {
    metadata.ino().to_string()
}

#[cfg(not(unix))]
fn display_symlink_count(_metadata: &Metadata) -> String {
    // Currently not sure of how to get this on Windows, so I'm punting.
    // Git Bash looks like it may do the same thing.
    String::from("1")
}

fn calculate_padding_collection(
    items: &[PathData],
    config: &Config,
    state: &mut ListState,
) -> PaddingCollection {
    let mut padding_collections = PaddingCollection {
        #[cfg(unix)]
        inode: 1,
        link_count: 1,
        uname: 1,
        group: 1,
        context: 1,
        size: 1,
        #[cfg(unix)]
        major: 1,
        #[cfg(unix)]
        minor: 1,
        block_size: 1,
        permissions: PERMISSIONS_WIDTH,
    };

    #[cfg(unix)]
    if config.format != Format::Long && !config.should_display_leading_info() {
        return padding_collections;
    }

    for item in items {
        #[cfg(unix)]
        if config.inode {
            let inode_len = if let Some(md) = item.metadata() {
                digits(md.ino())
            } else {
                continue;
            };
            padding_collections.inode = inode_len.max(padding_collections.inode);
        }

        if config.alloc_size
            && let Some(md) = item.metadata()
        {
            let block_size_len = display_size(get_block_size(md, config), config)
                .chars()
                .count();
            padding_collections.block_size = block_size_len.max(padding_collections.block_size);
        }

        // On unix, only compute these for Long format.
        // On non-unix, compute unconditionally to trigger errors for dangling symlinks.
        #[cfg(unix)]
        if config.format != Format::Long {
            continue;
        }

        let context_len = item.security_context(config).len();
        #[cfg_attr(not(unix), allow(unused_variables))]
        let (link_count_len, uname_len, group_len, size_len, major_len, minor_len) =
            display_dir_entry_size(item, config, state);
        padding_collections.link_count = link_count_len.max(padding_collections.link_count);
        padding_collections.uname = uname_len.max(padding_collections.uname);
        padding_collections.group = group_len.max(padding_collections.group);
        if config.context {
            padding_collections.context = context_len.max(padding_collections.context);
        }

        #[cfg(not(unix))]
        {
            padding_collections.size = size_len.max(padding_collections.size);
        }

        #[cfg(unix)]
        {
            // If any item has an ACL or non-trivial security context, widen
            // the permissions column by one to reserve space for the `+`/`.`
            // indicator.
            #[cfg(not(any(
                target_os = "freebsd",
                target_os = "hurd",
                target_os = "linux",
                target_os = "macos",
                target_os = "netbsd"
            )))]
            let is_acl_set = false;
            #[cfg(any(
                target_os = "freebsd",
                target_os = "hurd",
                target_os = "linux",
                target_os = "macos",
                target_os = "netbsd"
            ))]
            // Reuse the same ACL observation for padding and the actual indicator.
            let is_acl_set = *item
                .acl
                .get_or_init(|| has_acl(item.path(), item.must_dereference));
            if context_len > 1 || is_acl_set {
                padding_collections.permissions = PERMISSIONS_WIDTH + 1;
            }

            if items.len() == 1usize {
                padding_collections.size = 0usize;
                padding_collections.major = 0usize;
                padding_collections.minor = 0usize;
            } else {
                padding_collections.major = major_len.max(padding_collections.major);
                padding_collections.minor = minor_len.max(padding_collections.minor);
                padding_collections.size = size_len
                    .max(padding_collections.size)
                    .max(padding_collections.major);
            }
        }
    }

    padding_collections
}

fn write_os_str<W: Write>(writer: &mut W, string: &OsStr) -> std::io::Result<()> {
    writer.write_all(&os_str_as_bytes_lossy(string))
}
