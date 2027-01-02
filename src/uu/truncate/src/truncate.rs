// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) RFILE fsize

use clap::{Arg, ArgAction, Command};
use std::ffi::OsString;
use std::fs::{File, Metadata, OpenOptions, metadata};
use std::io::{self, ErrorKind, Seek, SeekFrom};
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use uucore::diagnostics::OptionValue;
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError, UUsageError};
use uucore::format_usage;
use uucore::translate;
use uucore::{show, show_if_err};

use uucore::parser::parse_size::{
    ParseSizeError, Parser, allow_list_with_all_suffixes, size_offset,
};

#[derive(Clone, Debug, Eq, PartialEq)]
enum TruncateMode {
    Absolute(u64),
    Extend(u64),
    Reduce(u64),
    AtMost(u64),
    AtLeast(u64),
    RoundDown(u64),
    RoundUp(u64),
}

#[derive(Debug, Eq, PartialEq)]
enum SizeCalculationError {
    DivisionByZero,
    Overflow,
}

impl TruncateMode {
    fn scaled_by(&self, factor: u64) -> Result<Self, SizeCalculationError> {
        let scale = |size: u64| {
            size.checked_mul(factor)
                .ok_or(SizeCalculationError::Overflow)
        };

        Ok(match self {
            Self::Absolute(size) => Self::Absolute(scale(*size)?),
            Self::Extend(size) => Self::Extend(scale(*size)?),
            Self::Reduce(size) => Self::Reduce(scale(*size)?),
            Self::AtMost(size) => Self::AtMost(scale(*size)?),
            Self::AtLeast(size) => Self::AtLeast(scale(*size)?),
            Self::RoundDown(size) => Self::RoundDown(scale(*size)?),
            Self::RoundUp(size) => Self::RoundUp(scale(*size)?),
        })
    }

    fn value(&self) -> u64 {
        match self {
            Self::Absolute(size)
            | Self::Extend(size)
            | Self::Reduce(size)
            | Self::AtMost(size)
            | Self::AtLeast(size)
            | Self::RoundDown(size)
            | Self::RoundUp(size) => *size,
        }
    }

    /// Compute a target size in bytes for this truncate mode.
    ///
    /// `fsize` is the size of the reference file, in bytes.
    ///
    /// If the mode is [`TruncateMode::Reduce`] and the value to
    /// reduce by is greater than `fsize`, then this function returns
    /// 0 (since it cannot return a negative number).
    ///
    /// # Returns
    ///
    /// An error if rounding by 0 or if the target size overflows, else the
    /// target size.
    ///
    /// # Examples
    ///
    /// Extending a file of 10 bytes by 5 bytes:
    ///
    /// ```rust,ignore
    /// let mode = TruncateMode::Extend(5);
    /// let fsize = 10;
    /// assert_eq!(mode.to_size(fsize), Ok(15));
    /// ```
    ///
    /// Reducing a file by more than its size results in 0:
    ///
    /// ```rust,ignore
    /// let mode = TruncateMode::Reduce(5);
    /// let fsize = 3;
    /// assert_eq!(mode.to_size(fsize), Ok(0));
    /// ```
    ///
    /// Rounding a file by 0:
    ///
    /// ```rust,ignore
    /// let mode = TruncateMode::RoundDown(0);
    /// let fsize = 17;
    /// assert_eq!(
    ///     mode.to_size(fsize),
    ///     Err(SizeCalculationError::DivisionByZero),
    /// );
    /// ```
    fn to_size(&self, fsize: u64) -> Result<u64, SizeCalculationError> {
        match self {
            Self::Absolute(size) => Ok(*size),
            Self::Extend(size) => fsize
                .checked_add(*size)
                .ok_or(SizeCalculationError::Overflow),
            Self::Reduce(size) => Ok(fsize.saturating_sub(*size)),
            Self::AtMost(size) => Ok(fsize.min(*size)),
            Self::AtLeast(size) => Ok(fsize.max(*size)),
            Self::RoundDown(size) => fsize
                .checked_rem(*size)
                .map(|remainder| fsize - remainder)
                .ok_or(SizeCalculationError::DivisionByZero),
            Self::RoundUp(0) => Err(SizeCalculationError::DivisionByZero),
            Self::RoundUp(size) => fsize
                .checked_next_multiple_of(*size)
                .ok_or(SizeCalculationError::Overflow),
        }
    }

    /// Determine if mode is absolute
    ///
    /// # Returns
    ///
    /// `true` is self matches `Self::Absolute(_)`, `false` otherwise.
    fn is_absolute(&self) -> bool {
        matches!(self, Self::Absolute(_))
    }
}

pub mod options {
    pub static IO_BLOCKS: &str = "io-blocks";
    pub static NO_CREATE: &str = "no-create";
    pub static REFERENCE: &str = "reference";
    pub static SIZE: &str = "size";
    pub static ARG_FILES: &str = "files";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<OsString> = args.collect();
    // Kept for the caret in size diagnostics, which needs the size as typed.
    let diag_args = uucore::diagnostics::capture(&args);
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let files: Vec<OsString> = matches
        .get_many::<OsString>(options::ARG_FILES)
        .map(|v| v.cloned().collect())
        .expect("ARG_FILES should be required by clap");

    let io_blocks = matches.get_flag(options::IO_BLOCKS);
    let no_create = matches.get_flag(options::NO_CREATE);
    let reference = matches.get_one::<OsString>(options::REFERENCE).cloned();
    let size = matches.get_one::<String>(options::SIZE).cloned();

    truncate(
        &files,
        no_create,
        io_blocks,
        reference,
        size,
        diag_args.as_deref(),
    )
}

pub fn uu_app() -> Command {
    let cmd = Command::new("truncate")
        .version(uucore::crate_version!())
        .about(translate!("truncate-about"))
        .override_usage(format_usage(&translate!("truncate-usage")))
        .after_help(translate!("truncate-after-help"))
        .infer_long_args(true)
        // GNU lets a later -s override an earlier one.
        .args_override_self(true);
    uucore::clap_localization::configure_localized_command(cmd)
        .arg(
            Arg::new(options::IO_BLOCKS)
                .short('o')
                .long(options::IO_BLOCKS)
                .requires(options::SIZE)
                .help(translate!("truncate-help-io-blocks"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::NO_CREATE)
                .short('c')
                .long(options::NO_CREATE)
                .help(translate!("truncate-help-no-create"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::REFERENCE)
                .short('r')
                .long(options::REFERENCE)
                .required_unless_present(options::SIZE)
                .help(translate!("truncate-help-reference"))
                .value_name("RFILE")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::SIZE)
                .short('s')
                .long(options::SIZE)
                .required_unless_present(options::REFERENCE)
                .help(translate!("truncate-help-size"))
                .allow_hyphen_values(true)
                .value_name("SIZE"),
        )
        .arg(
            Arg::new(options::ARG_FILES)
                .value_name("FILE")
                .action(ArgAction::Append)
                .required(true)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
}

/// Truncate the named file to the specified size.
///
/// If `create` is true, then the file will be created if it does not
/// already exist. If `size` is larger than the number of bytes in the
/// file, then the file will be padded with zeros. If `size` is smaller
/// than the number of bytes in the file, then the file will be
/// truncated and any bytes beyond `size` will be lost.
///
/// # Errors
///
/// If the file could not be opened, there was a problem setting the
/// size of the file, or the file could not be closed.
fn do_file_truncate(filename: &Path, create: bool, size: u64) -> UResult<()> {
    let cannot_open =
        || translate!("truncate-error-cannot-open-for-writing", "filename" => filename.quote());
    let file = match OpenOptions::new().write(true).create(create).open(filename) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound && !create => return Ok(()),
        Err(e) => return Err(e.map_err_context(cannot_open)),
    };
    let truncated = file.set_len(size).map_err_context(cannot_open);
    let closed = close_file(file).map_err_context(
        || translate!("truncate-error-failed-to-close", "filename" => filename.quote()),
    );
    // Like GNU, report both errors if both steps fail.
    match (truncated, closed) {
        (Err(truncate_err), Err(close_err)) => {
            show!(truncate_err);
            Err(close_err)
        }
        (truncated, closed) => truncated.and(closed),
    }
}

/// Close `file`, reporting the error that dropping a [`File`] ignores. A file
/// system can report a failure to write the data only when the file is closed,
/// as network and FUSE file systems do.
#[cfg(unix)]
fn close_file(file: File) -> io::Result<()> {
    // This takes ownership of the descriptor, which is released even if
    // `close` fails, so it is never closed twice.
    nix::unistd::close(file).map_err(io::Error::from)
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches the Unix version, which can fail"
)]
fn close_file(file: File) -> io::Result<()> {
    drop(file);
    Ok(())
}

/// Block size for file in question, or if file does not yet exist, for the
/// parent directory of the file.
fn io_block_size(path: &Path, metadata: Option<&Metadata>) -> u64 {
    metadata.map_or_else(
        || {
            let parent = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            uucore::fs::sane_blksize::sane_blksize_from_path(parent)
        },
        uucore::fs::sane_blksize::sane_blksize_from_metadata,
    )
}

/// Size of the `--reference` file. Only a regular file has its length in the
/// metadata; for anything else, seek to its end like GNU. A directory cannot
/// be opened this way on Windows, so there it keeps its metadata length.
fn reference_file_size(path: &Path, metadata: &Metadata) -> io::Result<u64> {
    if metadata.is_file() || (cfg!(not(unix)) && metadata.is_dir()) {
        return Ok(metadata.len());
    }

    // A FIFO is never seekable, and opening it would release a waiting writer,
    // which then gets a SIGPIPE. Report the seek error without opening it.
    #[cfg(unix)]
    if metadata.file_type().is_fifo() {
        return Err(io::Error::from_raw_os_error(uucore::libc::ESPIPE));
    }

    let mut options = OpenOptions::new();
    options.read(true);
    // Do not wait on a device whose open would otherwise block.
    #[cfg(unix)]
    options.custom_flags(uucore::libc::O_NONBLOCK);

    options.open(path)?.seek(SeekFrom::End(0))
}

/// Metadata of an existing file, taken from its handle instead of its path.
fn open_file_metadata(path: &Path) -> UResult<Metadata> {
    let file = OpenOptions::new().write(true).open(path).map_err_context(
        || translate!("truncate-error-cannot-open-for-writing", "filename" => path.quote()),
    )?;
    file.metadata().map_err_context(
        || translate!("truncate-error-cannot-get-size", "filename" => path.quote()),
    )
}

fn file_truncate(
    filename: &OsString,
    no_create: bool,
    io_blocks: bool,
    reference_size: Option<u64>,
    mode: &TruncateMode,
    size_argument: Option<&str>,
) -> UResult<()> {
    let path = Path::new(filename);

    // Get the length of the file.
    let needs_metadata = io_blocks || (reference_size.is_none() && !mode.is_absolute());
    let file_metadata = match metadata(path) {
        // Only a missing file has no length. Any other file may still have data
        // to lose, so get its length from the opened file or give up.
        Err(error) if needs_metadata && error.kind() != ErrorKind::NotFound => {
            Some(open_file_metadata(path)?)
        }
        result => result.ok(),
    };

    // A pipe has no length. Do this check here to avoid duplicate `stat()` syscall.
    #[cfg(unix)]
    if file_metadata
        .as_ref()
        .is_some_and(|metadata| metadata.file_type().is_fifo())
    {
        return Err(USimpleError::new(
            1,
            translate!("truncate-error-cannot-open-no-device", "filename" => filename.to_string_lossy().quote()),
        ));
    }

    let file_size = file_metadata.as_ref().map_or(0, Metadata::len);

    // The reference size can be either:
    //
    // 1. The size of a given file
    // 2. The size of the file to be truncated if no reference has been provided.
    let actual_reference_size = reference_size.unwrap_or(file_size);

    let mode = if io_blocks {
        let factor = io_block_size(path, file_metadata.as_ref());
        mode.scaled_by(factor).map_err(|error| match error {
            SizeCalculationError::Overflow => USimpleError::new(
                1,
                translate!(
                    "truncate-error-io-block-mul-overflow",
                    "num" => mode.value(),
                    "factor" => factor
                ),
            ),
            SizeCalculationError::DivisionByZero => unreachable!(),
        })?
    } else {
        mode.clone()
    };

    let truncate_size = mode
        .to_size(actual_reference_size)
        .map_err(|error| match error {
            SizeCalculationError::DivisionByZero => {
                USimpleError::new(1, translate!("truncate-error-division-by-zero"))
            }
            SizeCalculationError::Overflow => {
                let error = match size_argument {
                    None => translate!("truncate-error-value-too-large"),
                    Some(arg) => {
                        translate!("truncate-error-value-too-large-arg", "arg" => arg.quote())
                    }
                };
                USimpleError::new(
                    1,
                    translate!("truncate-error-invalid-number", "error" => error),
                )
            }
        })?;

    // Reject a size above i64::MAX up front like GNU.
    if truncate_size > i64::MAX as u64 {
        let error = match size_argument {
            None => translate!("truncate-error-value-too-large"),
            Some(arg) => {
                translate!("truncate-error-value-too-large-arg", "arg" => arg.quote())
            }
        };
        return Err(USimpleError::new(
            1,
            translate!("truncate-error-invalid-number", "error" => error),
        ));
    }

    do_file_truncate(path, !no_create, truncate_size)
}

fn truncate(
    filenames: &[OsString],
    no_create: bool,
    io_blocks: bool,
    reference: Option<OsString>,
    size: Option<String>,
    diag_args: Option<&[OsString]>,
) -> UResult<()> {
    let size_string = size.as_deref();

    // Omitting the mode is equivalent to extending a file by 0 bytes.
    let mode = match size_string {
        Some(string) => match parse_mode_and_size(string) {
            Err(error) => {
                let message = translate!("truncate-error-invalid-number", "error" => &error);
                return Err(error.size_value_error(
                    diag_args,
                    &OptionValue::new(string, 's', "size"),
                    // The parser never saw the mode character; the caret has
                    // to count it back in.
                    size_offset(string, is_modifier),
                    &message,
                    USimpleError::new(1, message.clone()),
                ));
            }
            Ok(mode) => mode,
        },
        None => TruncateMode::Extend(0),
    };

    // If a reference file has been given, the truncate mode cannot be absolute.
    if reference.is_some() && mode.is_absolute() {
        return Err(UUsageError::new(
            1,
            translate!("truncate-error-must-specify-relative-size"),
        ));
    }

    let reference_size = match reference {
        Some(reference_path) => {
            let reference_metadata = metadata(&reference_path).map_err(|error| match error.kind() {
                ErrorKind::NotFound => USimpleError::new(
                    1,
                    translate!("truncate-error-cannot-stat-no-such-file", "filename" => reference_path.quote()),
                ),
                _ => error.map_err_context(String::new),
            })?;

            let reference_size =
                reference_file_size(Path::new(&reference_path), &reference_metadata)
                    .map_err_context(|| {
                        translate!("truncate-error-cannot-get-size", "filename" => reference_path.quote())
                    })?;

            Some(reference_size)
        }
        None => None,
    };

    // Process every file: a failure on one (e.g. a directory) must not
    // prevent the remaining files from being truncated.
    for filename in filenames {
        show_if_err!(file_truncate(
            filename,
            no_create,
            io_blocks,
            reference_size,
            &mode,
            size_string,
        ));
    }

    Ok(())
}

/// Decide whether a character is one of the size modifiers, like '+' or '<'.
fn is_modifier(c: char) -> bool {
    "+-<>/%".contains(c)
}

/// Parse a size string with optional modifier symbol as its first character.
///
/// Leading zeros in the size are decimal padding. The first character
/// of `size_string` might be a modifier symbol, like `'+'` or
/// `'<'`. The first element of the pair returned by this function
/// indicates which modifier symbol was present, or
/// [`TruncateMode::Absolute`] if none.
///
/// # Panics
///
/// If `size_string` is empty.
///
/// # Examples
///
/// ```rust,ignore
/// assert_eq!(parse_mode_and_size("+123"), Ok(TruncateMode::Extend(123)));
/// ```
fn parse_mode_and_size(size_string: &str) -> Result<TruncateMode, ParseSizeError> {
    let size_string = size_string.trim_start();

    let Some(first) = size_string.chars().next() else {
        return Err(ParseSizeError::ParseFailure("''".to_string()));
    };

    let is_sign = matches!(first, '+' | '-');
    if is_sign && !size_string[1..].starts_with(|c: char| c.is_ascii_digit()) {
        return Err(ParseSizeError::ParseFailure(format!("'{size_string}'")));
    }

    let numeric_part = if is_modifier(first) {
        &size_string[first.len_utf8()..]
    } else {
        size_string
    };

    // signed values report the full input in errors
    let operand = if is_sign { size_string } else { numeric_part };

    let allow_list = allow_list_with_all_suffixes("EgGkKmMPQRtTYZ");
    let allow_list_ref = allow_list.iter().map(AsRef::as_ref).collect::<Vec<&str>>();
    Parser::default()
        .with_allow_list(&allow_list_ref)
        .parse_u64_with_decimal_leading_zeros(numeric_part)
        .map_err(|error| error.with_operand(operand))
        .map(match first {
            '+' => TruncateMode::Extend,
            '-' => TruncateMode::Reduce,
            '<' => TruncateMode::AtMost,
            '>' => TruncateMode::AtLeast,
            '/' => TruncateMode::RoundDown,
            '%' => TruncateMode::RoundUp,
            _ => TruncateMode::Absolute,
        })
}

#[cfg(test)]
mod tests {
    use crate::SizeCalculationError;
    use crate::TruncateMode;
    use crate::parse_mode_and_size;
    use crate::{is_modifier, size_offset};

    /// The offset a caret counts has to be the one the parser skipped, or the
    /// underline lands beside what went wrong.
    #[test]
    fn size_offset_counts_what_the_parser_stripped() {
        let offset = |s| size_offset(s, is_modifier);
        assert_eq!(offset("5x"), 0);
        assert_eq!(offset("+5x"), 1);
        // Only the first modifier is stripped; the second is part of the size.
        assert_eq!(offset("//5x"), 1);
        // The parser trims before looking for a modifier.
        assert_eq!(offset("  +5x"), 3);
        assert_eq!(offset("  5x"), 2);
    }

    #[test]
    fn test_parse_mode_and_size() {
        assert_eq!(parse_mode_and_size("10"), Ok(TruncateMode::Absolute(10)));
        assert_eq!(parse_mode_and_size("+10"), Ok(TruncateMode::Extend(10)));
        assert_eq!(parse_mode_and_size("-10"), Ok(TruncateMode::Reduce(10)));
        assert_eq!(parse_mode_and_size("<10"), Ok(TruncateMode::AtMost(10)));
        assert_eq!(parse_mode_and_size(">10"), Ok(TruncateMode::AtLeast(10)));
        assert_eq!(parse_mode_and_size("/10"), Ok(TruncateMode::RoundDown(10)));
        assert_eq!(parse_mode_and_size("%10"), Ok(TruncateMode::RoundUp(10)));
        assert_eq!(parse_mode_and_size("1kB"), Ok(TruncateMode::Absolute(1000)));
        assert_eq!(parse_mode_and_size("1kD"), Ok(TruncateMode::Absolute(1000)));
        assert!(parse_mode_and_size("1b").is_err());
    }

    #[test]
    fn test_to_size() {
        assert_eq!(TruncateMode::Extend(5).to_size(10), Ok(15));
        assert_eq!(TruncateMode::Reduce(5).to_size(10), Ok(5));
        assert_eq!(TruncateMode::Reduce(5).to_size(3), Ok(0));
        assert_eq!(TruncateMode::RoundDown(4).to_size(13), Ok(12));
        assert_eq!(TruncateMode::RoundDown(4).to_size(16), Ok(16));
        assert_eq!(TruncateMode::RoundUp(8).to_size(10), Ok(16));
        assert_eq!(TruncateMode::RoundUp(8).to_size(16), Ok(16));
        assert_eq!(
            TruncateMode::RoundDown(0).to_size(123),
            Err(SizeCalculationError::DivisionByZero)
        );
        assert_eq!(
            TruncateMode::RoundUp(0).to_size(123),
            Err(SizeCalculationError::DivisionByZero)
        );
        assert_eq!(
            TruncateMode::Extend(u64::MAX).to_size(1),
            Err(SizeCalculationError::Overflow)
        );
        assert_eq!(
            TruncateMode::RoundUp(u64::MAX - 1).to_size(u64::MAX),
            Err(SizeCalculationError::Overflow)
        );
    }

    #[test]
    fn test_scale_mode_by_io_block_size() {
        assert_eq!(
            TruncateMode::Extend(2).scaled_by(4096),
            Ok(TruncateMode::Extend(8192))
        );
        assert_eq!(
            TruncateMode::Absolute(u64::MAX).scaled_by(4096),
            Err(SizeCalculationError::Overflow)
        );
    }

    #[test]
    fn test_round_up_when_file_smaller_than_size() {
        // fsize < size: must round up to size itself
        assert_eq!(TruncateMode::RoundUp(131_072).to_size(24_696), Ok(131_072));
        assert_eq!(TruncateMode::RoundUp(4096).to_size(1), Ok(4096));
        assert_eq!(TruncateMode::RoundUp(100).to_size(50), Ok(100));
    }

    #[test]
    fn test_round_up_already_aligned() {
        assert_eq!(TruncateMode::RoundUp(4096).to_size(0), Ok(0));
        assert_eq!(TruncateMode::RoundUp(4096).to_size(4096), Ok(4096));
        assert_eq!(TruncateMode::RoundUp(4096).to_size(8192), Ok(8192));
    }

    #[test]
    fn test_round_up_not_aligned() {
        // fsize > size but not a multiple: must round up to next multiple
        assert_eq!(TruncateMode::RoundUp(4096).to_size(5000), Ok(8192));
        assert_eq!(TruncateMode::RoundUp(8).to_size(13), Ok(16));
    }
}
