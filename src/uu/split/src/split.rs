// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nbbbb ncccc hexdigit getmaxstdio

mod cli;
mod filenames;
mod number;
mod platform;
mod strategy;

use crate::cli::ARG_INPUT;
use crate::cli::ARG_PREFIX;
use crate::cli::options;
pub use crate::cli::uu_app;
use crate::filenames::{FilenameIterator, Suffix, SuffixError};
use crate::platform::Writer;
use crate::strategy::{NumberType, Strategy, StrategyError};
use clap::{ArgMatches, parser::ValueSource};
use std::ffi::{OsStr, OsString};
use std::fs::{File, metadata};
use std::io;
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write, stdin};
use std::ops::Range;
use std::path::Path;
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError, UUsageError, set_exit_code, strip_errno};
use uucore::parser::parse_size::parse_size_u64;
use uucore::translate;

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let raw_args: Vec<OsString> = args.collect();
    // Capture before the obsolete `-22` spelling is rewritten to `-l 22`.
    let diag_args = uucore::diagnostics::capture(&raw_args);
    let (args, obs_lines) = handle_obsolete(raw_args.into_iter());
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let settings = Settings::from(&matches, obs_lines.as_deref()).map_err(|e| {
        let message = format!("{e}");
        if e.requires_usage() {
            return UUsageError::new(1, message);
        }
        uucore::diagnostics::error_after_report(
            diag_args.as_deref(),
            USimpleError::new(1, message.clone()),
            |args, _| match &e {
                SettingsError::Strategy(error) => error.render(args, &message),
                // The rest is about how the options combine rather than about
                // one of them, so there is nothing to point a caret at.
                _ => false,
            },
        )
    })?;

    // When using --filter, we write to a child process's stdin which may
    // close early. Disable SIGPIPE so we get EPIPE errors instead of
    // being terminated, allowing graceful handling of broken pipes.
    #[cfg(all(unix, not(target_os = "fuchsia")))]
    if settings.filter.is_some() {
        let _ = uucore::signals::disable_pipe_errors();
    }

    split(&settings)
}

/// Extract obsolete shorthand (if any) for specifying lines in following scenarios (and similar)
/// `split -22 file` would mean `split -l 22 file`
/// `split -2de file` would mean `split -l 2 -d -e file`
/// `split -x300e file` would mean `split -x -l 300 -e file`
/// `split -x300e -22 file` would mean `split -x -e -l 22 file` (last obsolete lines option wins)
/// following GNU `split` behavior
fn handle_obsolete(args: impl uucore::Args) -> (Vec<OsString>, Option<String>) {
    let mut obs_lines = None;
    let mut preceding_long_opt_req_value = false;
    let mut preceding_short_opt_req_value = false;
    let mut after_double_dash = false;

    let filtered_args = args
        .filter_map(|os_slice| {
            filter_args(
                os_slice,
                &mut obs_lines,
                &mut preceding_long_opt_req_value,
                &mut preceding_short_opt_req_value,
                &mut after_double_dash,
            )
        })
        .collect();

    (filtered_args, obs_lines)
}

/// Helper function to [`handle_obsolete`]
/// Filters out obsolete lines option from args
fn filter_args(
    os_slice: OsString,
    obs_lines: &mut Option<String>,
    preceding_long_opt_req_value: &mut bool,
    preceding_short_opt_req_value: &mut bool,
    after_double_dash: &mut bool,
) -> Option<OsString> {
    let filter: Option<OsString>;
    if let Some(slice) = os_slice.to_str() {
        if *after_double_dash {
            // Past `--` everything is an operand, so `split -- -1` names a file
            // rather than setting the line count.
            return Some(OsString::from(slice));
        }
        if slice == "--" {
            *after_double_dash = true;
            return Some(OsString::from(slice));
        }
        if should_extract_obs_lines(
            slice,
            *preceding_long_opt_req_value,
            *preceding_short_opt_req_value,
        ) {
            // start of the short option string
            // that can have obsolete lines option value in it
            filter = handle_extract_obs_lines(slice, obs_lines);
        } else {
            // either not a short option
            // or a short option that cannot have obsolete lines value in it
            filter = Some(OsString::from(slice));
        }
        handle_preceding_options(
            slice,
            preceding_long_opt_req_value,
            preceding_short_opt_req_value,
        );
    } else {
        // Cannot cleanly convert os_slice to UTF-8
        // Do not process and return as-is
        // This will cause failure later on, but we should not handle it here
        // and let clap panic on invalid UTF-8 argument
        filter = Some(os_slice);
    }
    filter
}

/// Short options that take a value, as in '-b 10' or '-b10'
const SHORT_OPTS_WITH_VALUE: &[u8] = b"abClnt"; // spell-checker:disable-line

/// Helper function to [`filter_args`]
/// Checks if the slice is a true short option (and not hyphen prefixed value of an option)
/// and if so, a short option that can contain obsolete lines value
fn should_extract_obs_lines(
    slice: &str,
    preceding_long_opt_req_value: bool,
    preceding_short_opt_req_value: bool,
) -> bool {
    !preceding_long_opt_req_value
        && !preceding_short_opt_req_value
        && slice.strip_prefix("-").is_some_and(|s| {
            !s.as_bytes()
                .first()
                .is_some_and(|s| *s == b'-' || SHORT_OPTS_WITH_VALUE.contains(s))
        })
}

/// Helper function to [`filter_args`]
/// Extracts obsolete lines numeric part from argument slice
/// and filters it out
fn handle_extract_obs_lines(slice: &str, obs_lines: &mut Option<String>) -> Option<OsString> {
    let mut obs_lines_extracted: Vec<char> = vec![];
    let mut obs_lines_end_reached = false;
    let mut option_value_reached = false;
    let filtered_slice: Vec<char> = slice
        .chars()
        .filter(|c| {
            // The rest of the argument after an option that takes a value,
            // as in '-dn10', is that value and not an obsolete lines value
            if option_value_reached {
                return true;
            }
            if u8::try_from(*c).is_ok_and(|c| SHORT_OPTS_WITH_VALUE.contains(&c)) {
                option_value_reached = true;
            }
            // To correctly process scenario like '-x200a4'
            // we need to stop extracting digits once alphabetic character is encountered
            // after we already have something in obs_lines_extracted
            if c.is_ascii_digit() && !obs_lines_end_reached {
                obs_lines_extracted.push(*c);
                false
            } else {
                if !obs_lines_extracted.is_empty() {
                    obs_lines_end_reached = true;
                }
                true
            }
        })
        .collect();

    if obs_lines_extracted.is_empty() {
        // no obsolete lines value found/extracted
        Some(OsString::from(slice))
    } else {
        // obsolete lines value was extracted
        let extracted: String = obs_lines_extracted.iter().collect();
        *obs_lines = Some(extracted);
        if filtered_slice.get(1).is_some() {
            // there were some short options in front of or after obsolete lines value
            // i.e. '-xd100' or '-100de' or similar, which after extraction of obsolete lines value
            // would look like '-xd' or '-de' or similar
            let filtered_slice: String = filtered_slice.iter().collect();
            Some(OsString::from(filtered_slice))
        } else {
            None
        }
    }
}

/// Helper function to [`handle_extract_obs_lines`]
/// Captures if current slice is a preceding option
/// that requires value
fn handle_preceding_options(
    slice: &str,
    preceding_long_opt_req_value: &mut bool,
    preceding_short_opt_req_value: &mut bool,
) {
    *preceding_short_opt_req_value = false;
    *preceding_long_opt_req_value = false;

    // capture if current slice is a preceding long option that requires value and does not use '=' to assign that value
    // following slice should be treaded as value for this option
    // even if it starts with '-' (which would be treated as hyphen prefixed value)
    if let Some(opt) = slice.strip_prefix("--") {
        *preceding_long_opt_req_value = matches!(
            opt,
            options::BYTES
                | options::LINE_BYTES
                | options::LINES
                | options::ADDITIONAL_SUFFIX
                | options::FILTER
                | options::NUMBER
                | options::SUFFIX_LENGTH
                | options::SEPARATOR
        );
    }
    // capture if current slice is a short option, alone or ending a group like '-dl', that requires value and does not have value in the same slice (value separated by whitespace)
    // following slice should be treaded as value for this option
    // even if it starts with '-' (which would be treated as hyphen prefixed value)
    // the first short option in the group that requires value takes the rest of the group as its value,
    // so only a group where that option is the last character leaves the following slice to it
    *preceding_short_opt_req_value = slice
        .strip_prefix('-')
        .filter(|shorts| !shorts.starts_with('-'))
        .and_then(|shorts| {
            shorts
                .bytes()
                .position(|c| SHORT_OPTS_WITH_VALUE.contains(&c))
                .map(|i| i == shorts.len() - 1)
        })
        .unwrap_or(false);
}

/// Parameters that control how a file gets split.
///
/// You can convert an [`ArgMatches`] instance into a [`Settings`]
/// instance by calling [`Settings::from`].
struct Settings {
    prefix: OsString,
    suffix: Suffix,
    input: OsString,
    /// When supplied, a shell command to output to instead of xaa, xab …
    filter: Option<String>,
    strategy: Strategy,
    verbose: bool,
    separator: u8,

    /// Whether to *not* produce empty files when using `-n`.
    ///
    /// The `-n` command-line argument gives a specific number of
    /// chunks into which the input files will be split. If the number
    /// of chunks is greater than the number of bytes, and this is
    /// `false`, then empty files will be created for the excess
    /// chunks. If this is `false`, then empty files will not be
    /// created.
    elide_empty_files: bool,
    /// `-u`: with `-n r/...`, pass input on as soon as it is read, even part
    /// of a record. Output files and filters are not buffered anyway.
    unbuffered: bool,
    io_blksize: Option<u64>,
}

/// An error when parsing settings from command-line arguments.
#[derive(Debug, thiserror::Error)]
enum SettingsError {
    /// Invalid chunking strategy.
    #[error("{0}")]
    Strategy(StrategyError),

    /// Invalid suffix length parameter.
    #[error("{0}")]
    Suffix(SuffixError),

    /// Multi-character (Invalid) separator
    #[error("{}", translate!("split-error-multi-character-separator", "separator" => .0.quote()))]
    MultiCharacterSeparator(String),

    /// Multiple different separator characters
    #[error("{}", translate!("split-error-multiple-separator-characters"))]
    MultipleSeparatorCharacters,

    /// Using `--filter` with `--number` option sub-strategies that print Kth chunk out of N chunks to stdout
    /// K/N
    /// l/K/N
    /// r/K/N
    #[error("{}", translate!("split-error-filter-with-kth-chunk"))]
    FilterWithKthChunkNumber,

    /// Invalid IO block size
    #[error("{}", translate!("split-error-invalid-io-block-size", "size" => .0.quote()))]
    InvalidIOBlockSize(String),

    /// The `--filter` option is not supported on Windows.
    #[cfg(windows)]
    #[error("{}", translate!("split-error-not-supported"))]
    NotSupported,
}

impl SettingsError {
    /// Whether the error demands a usage message.
    fn requires_usage(&self) -> bool {
        matches!(
            self,
            Self::Strategy(StrategyError::MultipleWays)
                | Self::Suffix(
                    SuffixError::ContainsSeparator(_)
                        | SuffixError::StartTooLarge
                        | SuffixError::InvalidNumericStart(_)
                        | SuffixError::InvalidHexStart(_)
                )
        )
    }
}

impl Settings {
    /// Parse a strategy from the command-line arguments.
    fn from(matches: &ArgMatches, obs_lines: Option<&str>) -> Result<Self, SettingsError> {
        let strategy = Strategy::from(matches, obs_lines).map_err(SettingsError::Strategy)?;
        let suffix = Suffix::from(matches, &strategy).map_err(SettingsError::Suffix)?;

        // Make sure that separator is only one UTF8 character (if specified)
        // defaults to '\n' - newline character
        // If the same separator (the same value) was used multiple times - `split` should NOT fail
        // If the separator was used multiple times but with different values (not all values are the same) - `split` should fail
        let separator = match matches.get_many::<String>(options::SEPARATOR) {
            Some(mut sep_values) => {
                let first = sep_values.next().unwrap(); // it is safe to just unwrap here since Clap should not return empty ValuesRef<'_,String> in the option from get_many() call
                if !sep_values.all(|s| s == first) {
                    return Err(SettingsError::MultipleSeparatorCharacters);
                }
                match first.as_str() {
                    "\\0" => b'\0',
                    s if s.len() == 1 => s.as_bytes()[0],
                    s => return Err(SettingsError::MultiCharacterSeparator(s.to_string())),
                }
            }
            None => b'\n',
        };

        let io_blksize: Option<u64> =
            if let Some(s) = matches.get_one::<String>(options::IO_BLKSIZE) {
                match parse_size_u64(s) {
                    Ok(0) => return Err(SettingsError::InvalidIOBlockSize(s.to_owned())),
                    Ok(n @ ..=uucore::fs::sane_blksize::MAX) => Some(n),
                    _ => return Err(SettingsError::InvalidIOBlockSize(s.to_owned())),
                }
            } else {
                None
            };

        let result = Self {
            prefix: matches.get_one::<OsString>(ARG_PREFIX).unwrap().clone(),
            suffix,
            input: matches.get_one::<OsString>(ARG_INPUT).unwrap().clone(),
            filter: matches.get_one::<String>(options::FILTER).cloned(),
            strategy,
            verbose: matches.value_source(options::VERBOSE) == Some(ValueSource::CommandLine),
            separator,
            elide_empty_files: matches.get_flag(options::ELIDE_EMPTY_FILES),
            unbuffered: matches.get_flag(options::UNBUFFERED),
            io_blksize,
        };

        #[cfg(windows)]
        if result.filter.is_some() {
            // see https://github.com/rust-lang/rust/issues/29494
            return Err(SettingsError::NotSupported);
        }

        // Return an error if `--filter` option is used with any of the
        // Kth chunk sub-strategies of `--number` option
        // As those are writing to stdout of `split` and cannot write to filter command child process
        let kth_chunk = matches!(
            result.strategy,
            Strategy::Number(
                NumberType::KthBytes(_, _)
                    | NumberType::KthLines(_, _)
                    | NumberType::KthRoundRobin(_, _)
            )
        );
        if kth_chunk && result.filter.is_some() {
            return Err(SettingsError::FilterWithKthChunkNumber);
        }

        Ok(result)
    }

    fn instantiate_current_writer(&self, filename: &OsStr, is_new: bool) -> io::Result<Writer> {
        if platform::paths_refer_to_same_file(&self.input, filename) {
            return Err(io::Error::other(
                translate!("split-error-would-overwrite-input", "file" => filename.quote()),
            ));
        }

        platform::instantiate_current_writer(self.filter.as_deref(), &self.input, filename, is_new)
    }
}

/// When using `--filter` option, writing to child command process stdin
/// could fail with [`ErrorKind::BrokenPipe`] error
/// It can be safely ignored
fn ignorable_io_error(error: &io::Error, settings: &Settings) -> bool {
    error.kind() == ErrorKind::BrokenPipe && settings.filter.is_some()
}

/// Custom wrapper for `write_all()` method
/// Follows similar approach to GNU implementation: an ignorable io error is
/// treated as if all bytes were written.
/// Returns true or false
/// depending on if `--filter` stdin is still open (no [`ErrorKind::BrokenPipe`] error)
/// Should not be used for Kth chunk number sub-strategies
/// as those do not work with `--filter` option
fn custom_write_all<T: Write>(
    bytes: &[u8],
    writer: &mut T,
    settings: &Settings,
) -> io::Result<bool> {
    match writer.write_all(bytes) {
        Ok(()) => Ok(true),
        Err(e) if ignorable_io_error(&e, settings) => Ok(false),
        Err(e) => Err(e),
    }
}

struct InputSize {
    size: u64,
    spooled: Option<File>,
}

/// Get the size of the input file in bytes
/// Used only for subset of `--number=CHUNKS` strategy, as there is a need
/// to determine input file size upfront in order to estimate the chunk size
/// to be written into each of N files/chunks:
/// * N       split into N files based on size of input
/// * K/N     output Kth of N to stdout
/// * l/N     split into N files without splitting lines/records
/// * l/K/N   output Kth of N to stdout without splitting lines/records
///
/// For most files the size will be determined by either reading entire file content into a buffer
/// or by `len()` function of [`std::fs::metadata`].
///
/// However, for some files which report filesystem metadata size that does not match
/// their actual content size, we will need to attempt to find the end of file
/// with direct `seek()` on [`std::fs::File`].
///
/// For STDIN stream - read into a buffer up to a limit. If the stream does not reach EOF,
/// spool it to a temporary file so its size can be determined without keeping it in memory.
///
/// Note: The `buf` might end up with either partial or entire input content.
fn get_input_size(
    input: &OsString,
    reader: &mut impl Read,
    buf: &mut Vec<u8>,
    io_blksize: Option<u64>,
) -> io::Result<InputSize> {
    // Set read limit to io_blksize if specified
    let read_limit: u64 = if let Some(custom_blksize) = io_blksize {
        custom_blksize
    } else {
        // otherwise try to get it from filesystem, or use default
        uucore::fs::sane_blksize::sane_blksize_from_path(Path::new(input))
    };

    // Try to read into buffer up to a limit
    let num_bytes = reader
        .by_ref()
        .take(read_limit)
        .read_to_end(buf)
        .map(|n| n as u64)?;

    if num_bytes < read_limit {
        // Finite file or STDIN stream that fits entirely
        // into a buffer within the limit
        // Note: files like /dev/null or similar,
        // empty STDIN stream,
        // and files with true file size 0
        // will also fit here
        Ok(InputSize {
            size: num_bytes,
            spooled: None,
        })
    } else if input == "-" {
        // STDIN stream that did not fit into the buffer. Spool it so the
        // size-dependent --number strategies can read it again.
        let mut spooled = tempfile::tempfile()?;
        spooled.write_all(buf)?;
        let size = num_bytes + io::copy(reader, &mut spooled)?;
        spooled.seek(SeekFrom::Start(0))?;
        Ok(InputSize {
            size,
            spooled: Some(spooled),
        })
    } else {
        // Could be that file size is larger than set read limit
        // Get the file size from filesystem metadata
        let metadata = metadata(Path::new(input))?;
        let metadata_size = metadata.len();
        if num_bytes <= metadata_size {
            Ok(InputSize {
                size: metadata_size,
                spooled: None,
            })
        } else {
            // Could be a file from locations like /dev, /sys, /proc or similar
            // which report filesystem metadata size that does not match
            // their actual content size
            // Attempt direct `seek()` for the end of a file
            let mut tmp_fd = File::open(Path::new(input))?;
            let end = tmp_fd.seek(SeekFrom::End(0))?;
            if end > 0 {
                Ok(InputSize {
                    size: end,
                    spooled: None,
                })
            } else {
                // Edge case of either "infinite" file (i.e. /dev/zero)
                // or some other "special" non-standard file type
                // Give up and return an error
                // TODO It might be possible to do more here
                // to address all possible file types and edge cases
                Err(io::Error::other(
                    translate!("split-error-cannot-determine-file-size", "input" => input.maybe_quote()),
                ))
            }
        }
    }
}

/// Write a certain number of bytes to one file, then move on to another one.
///
/// This struct maintains an underlying writer representing the
/// current chunk of the output. If a call to [`write`] would cause
/// the underlying writer to write more than the allowed number of
/// bytes, a new writer is created and the excess bytes are written to
/// that one instead. As many new underlying writers are created as
/// needed to write all the bytes in the input buffer.
struct ByteChunkWriter<'a> {
    /// Parameters for creating the underlying writer for each new chunk.
    settings: &'a Settings,

    /// The maximum number of bytes allowed for a single chunk of output.
    chunk_size: u64,

    /// Running total of number of chunks that have been completed.
    num_chunks_written: u64,

    /// Remaining capacity in number of bytes in the current chunk.
    ///
    /// This number starts at `chunk_size` and decreases as bytes are
    /// written. Once it reaches zero, a writer for a new chunk is
    /// initialized and this number gets reset to `chunk_size`.
    num_bytes_remaining_in_current_chunk: u64,

    /// The underlying writer for the current chunk.
    ///
    /// Once the number of bytes written to this writer exceeds
    /// `chunk_size`, a new writer is initialized and assigned to this
    /// field.
    inner: Writer,

    /// Iterator that yields filenames for each chunk.
    filename_iterator: FilenameIterator<'a>,

    /// Current filename being written to.
    current_filename: OsString,

    /// Whether an error has already been reported for the current file.
    error_reported: bool,
}

impl<'a> ByteChunkWriter<'a> {
    fn new(chunk_size: u64, settings: &'a Settings) -> UResult<Self> {
        let mut filename_iterator = FilenameIterator::new(&settings.prefix, &settings.suffix);
        let filename = filename_iterator.next().ok_or_else(|| {
            USimpleError::new(1, translate!("split-error-output-file-suffixes-exhausted"))
        })?;
        if settings.verbose {
            print_verbose_chunk(settings, &filename)?;
        }
        let inner = settings.instantiate_current_writer(&filename, true)?;
        Ok(ByteChunkWriter {
            settings,
            chunk_size,
            num_bytes_remaining_in_current_chunk: chunk_size,
            num_chunks_written: 0,
            inner,
            filename_iterator,
            current_filename: filename,
            error_reported: false,
        })
    }

    /// Report a write error on the current chunk, at most once per chunk.
    ///
    /// Returns an empty error: the message is already out, so the caller only
    /// has to stop, without printing anything else.
    fn report_error(&mut self, e: &io::Error) -> io::Error {
        if !self.error_reported {
            uucore::show_error!("{}: {}", self.current_filename.display(), strip_errno(e));
            set_exit_code(1);
            self.error_reported = true;
        }
        io::Error::other("")
    }

    /// Write to the current chunk, flushing right away.
    ///
    /// Without the flush, a write failure on a full device would only surface
    /// when the buffer happens to be flushed, by which point we have moved on
    /// to another chunk and would blame the wrong file.
    fn write_chunk(&mut self, bytes: &[u8]) -> io::Result<()> {
        let written = custom_write_all(bytes, &mut self.inner, self.settings)
            .and_then(|_| self.inner.flush());
        match written {
            Err(e) if ignorable_io_error(&e, self.settings) => Ok(()),
            Err(e) => Err(self.report_error(&e)),
            Ok(()) => Ok(()),
        }
    }
}

impl Drop for ByteChunkWriter<'_> {
    fn drop(&mut self) {
        // Safety net: a buffered error must not be lost when the writer goes away.
        let _ = self.inner.flush().map_err(|e| self.report_error(&e));
    }
}

impl ByteChunkWriter<'_> {
    /// Implements `--bytes=SIZE`. GNU is unbuffered.
    // todo: distinct read error and write error and show
    fn copy(&mut self, mut reader: impl Read, io_blksize: usize) -> io::Result<()> {
        // If the length of `buf` exceeds the number of bytes remaining
        // in the current chunk, we will need to write to multiple
        // different underlying writers. In that case, each iteration of
        // this loop writes to the underlying writer that corresponds to
        // the current chunk number.
        let mut io_blk = uucore::zeroed_alloc::try_new_vec(io_blksize)?;
        while let mut buf = reader.read(&mut io_blk).map(|n| &io_blk[..n])?
            && !buf.is_empty()
        {
            while !buf.is_empty() {
                if self.num_bytes_remaining_in_current_chunk == 0 {
                    // Flush before switching file, so a delayed write error is
                    // still attributed to the chunk it belongs to.
                    self.inner.flush().map_err(|e| self.report_error(&e))?;

                    // Increment the chunk number, reset the number of bytes remaining, and instantiate the new underlying writer.
                    self.num_chunks_written += 1;
                    self.num_bytes_remaining_in_current_chunk = self.chunk_size;

                    // Allocate the new file, since at this point we know there are bytes to be written to it.
                    let filename = self.filename_iterator.next().ok_or_else(|| {
                        io::Error::other(translate!("split-error-output-file-suffixes-exhausted"))
                    })?;
                    if self.settings.verbose {
                        print_verbose_chunk(self.settings, &filename)?;
                    }
                    self.inner = self.settings.instantiate_current_writer(&filename, true)?;
                    self.current_filename = filename;
                    self.error_reported = false;
                }

                // If the capacity of this chunk is greater than the number of
                // bytes in `buf`, then write all the bytes in `buf`. Otherwise,
                // write enough bytes to fill the current chunk, then increment
                // the chunk number and repeat.
                if (buf.len() as u64) < self.num_bytes_remaining_in_current_chunk {
                    self.write_chunk(buf)?;
                    self.num_bytes_remaining_in_current_chunk -= buf.len() as u64;
                    break;
                }

                // Write enough bytes to fill the current chunk.
                //
                // Conversion to usize is safe because we checked that
                // self.num_bytes_remaining_in_current_chunk is lower than
                // n, which is already usize.
                let i = self.num_bytes_remaining_in_current_chunk as usize;
                self.write_chunk(&buf[..i])?;
                self.num_bytes_remaining_in_current_chunk = 0;

                // Move the window to look at only the remaining bytes.
                buf = &buf[i..];
            }
        }
        Ok(())
    }
}

/// Write a certain number of lines to one file, then move on to another one.
///
/// This struct maintains an underlying writer representing the
/// current chunk of the output. If a call to [`write`] would cause
/// the underlying writer to write more than the allowed number of
/// lines, a new writer is created and the excess lines are written to
/// that one instead. As many new underlying writers are created as
/// needed to write all the lines in the input buffer.
struct LineChunkWriter<'a> {
    /// Parameters for creating the underlying writer for each new chunk.
    settings: &'a Settings,

    /// The maximum number of lines allowed for a single chunk of output.
    chunk_size: u64,

    /// Running total of number of chunks that have been completed.
    num_chunks_written: u64,

    /// Remaining capacity in number of lines in the current chunk.
    ///
    /// This number starts at `chunk_size` and decreases as lines are
    /// written. Once it reaches zero, a writer for a new chunk is
    /// initialized and this number gets reset to `chunk_size`.
    num_lines_remaining_in_current_chunk: u64,

    /// The underlying writer for the current chunk.
    ///
    /// Once the number of lines written to this writer exceeds
    /// `chunk_size`, a new writer is initialized and assigned to this
    /// field.
    inner: Writer,

    /// Iterator that yields filenames for each chunk.
    filename_iterator: FilenameIterator<'a>,
}

impl<'a> LineChunkWriter<'a> {
    fn new(chunk_size: u64, settings: &'a Settings) -> UResult<Self> {
        let mut filename_iterator = FilenameIterator::new(&settings.prefix, &settings.suffix);
        let inner = Self::start_new_chunk(settings, &mut filename_iterator)?;
        Ok(LineChunkWriter {
            settings,
            chunk_size,
            num_lines_remaining_in_current_chunk: chunk_size,
            num_chunks_written: 0,
            inner,
            filename_iterator,
        })
    }

    fn start_new_chunk(
        settings: &Settings,
        filename_iterator: &mut FilenameIterator,
    ) -> io::Result<Writer> {
        let filename = filename_iterator.next().ok_or_else(|| {
            io::Error::other(translate!("split-error-output-file-suffixes-exhausted"))
        })?;
        if settings.verbose {
            print_verbose_chunk(settings, &filename)?;
        }
        settings.instantiate_current_writer(&filename, true)
    }
    /// Writes `buf[start..end]` to the current chunk, then starts a new one.
    fn flush_and_start_new_chunk(
        &mut self,
        buf: &[u8],
        start: usize,
        end: usize,
    ) -> io::Result<()> {
        if start < end {
            custom_write_all(&buf[start..end], &mut self.inner, self.settings)?;
        }
        self.inner = Self::start_new_chunk(self.settings, &mut self.filename_iterator)?;
        self.num_lines_remaining_in_current_chunk = self.chunk_size;
        Ok(())
    }

    /// Implements `--lines=NUMBER`. GNU is unbuffered.
    ///
    /// Like GNU, all the lines of `buf` that belong to the same chunk are
    /// written with a single call instead of one write per line.
    fn copy(&mut self, mut reader: impl Read, io_blksize: usize) -> io::Result<()> {
        // If the number of lines in `buf` exceeds the number of lines
        // remaining in the current chunk, we will need to write to
        // multiple different underlying writers. In that case, each
        // run of lines is written to the underlying writer that
        // corresponds to its chunk number.
        let mut io_blk = uucore::zeroed_alloc::try_new_vec(io_blksize)?;
        while let buf = reader.read(&mut io_blk).map(|n| &io_blk[..n])?
            && !buf.is_empty()
        {
            // Start of the bytes not yet written to the current chunk.
            let mut start = 0;
            // Position right *after* the last separator seen.
            let mut prev = 0;
            let sep = self.settings.separator;
            for i in memchr::memchr_iter(sep, buf) {
                // If we have exceeded the number of lines to write in the
                // current chunk, then write the pending lines and start a
                // new chunk and its corresponding writer.
                if self.num_lines_remaining_in_current_chunk == 0 {
                    self.flush_and_start_new_chunk(buf, start, prev)?;
                    start = prev;
                    self.num_chunks_written += 1;
                }

                prev = i + 1;
                self.num_lines_remaining_in_current_chunk -= 1;
            }

            // There might be bytes remaining in the buffer after the last
            // separator. They go to the current chunk, unless it has
            // already reached its line limit, in which case we rotate.
            if prev < buf.len() && self.num_lines_remaining_in_current_chunk == 0 {
                self.flush_and_start_new_chunk(buf, start, prev)?;
                start = prev;
            }
            if start < buf.len() {
                custom_write_all(&buf[start..], &mut self.inner, self.settings)?;
            }
        }
        Ok(())
    }
}

/// Output file parameters
struct OutFile {
    filename: OsString,
    maybe_writer: Option<Writer>,
    is_new: bool,
    // Keep the writer after EPIPE so cleanup can wait for the filter's exit status.
    filter_stdin_closed: bool,
}

/// A set of output files
/// Used in [`n_chunks_by_byte`], [`n_chunks_by_line`]
/// and [`n_chunks_by_line_round_robin`] functions.
type OutFiles = Vec<OutFile>;
trait ManageOutFiles {
    fn instantiate_writer(&mut self, idx: usize, settings: &Settings) -> UResult<&mut Writer>;
    /// Initialize a new set of output files
    /// Each [`OutFile`] is generated with filename, while the writer for it could be
    /// optional, to be instantiated later by the calling function as needed.
    /// Optional writers could happen in the following situations:
    /// * in [`n_chunks_by_line`] and [`n_chunks_by_line_round_robin`] if `elide_empty_files` parameter is set to `true`
    /// * if the number of files is greater than system limit for open files
    fn init(num_files: u64, settings: &Settings, is_writer_optional: bool) -> UResult<Self>
    where
        Self: Sized;
    /// Get the writer for the output file by index.
    /// If system limit of open files has been reached
    /// it will try to close one of previously instantiated writers
    /// to free up resources and re-try instantiating current writer,
    /// except for `--filter` mode.
    /// The writers that get closed to free up resources for the current writer
    /// are flagged as `is_new=false`, so they can be re-opened for appending
    /// instead of created anew if we need to keep writing into them later,
    /// i.e. in case of round robin distribution as in [`n_chunks_by_line_round_robin`]
    fn get_writer(&mut self, idx: usize, settings: &Settings) -> UResult<&mut Writer>;
    /// Create (or truncate) every output file that was never opened, e.g. because
    /// [`Self::init`] deferred it due to the open files limit and it received no data.
    /// Files are opened and closed one at a time to stay within that limit.
    /// Does nothing when `elide_empty_files` is set.
    fn create_unopened(&mut self, settings: &Settings) -> UResult<()>;
    /// With `--filter`, run the command of every chunk in `range` to completion,
    /// starting it first if the chunk received no data.
    /// Used by the modes that fill one chunk after the other, so that only one
    /// command runs at a time and their output stays in the order of the chunks.
    /// Does nothing without `--filter`.
    fn finish_filters(&mut self, range: Range<usize>, settings: &Settings) -> UResult<()>;
}

impl ManageOutFiles for OutFiles {
    fn init(num_files: u64, settings: &Settings, is_writer_optional: bool) -> UResult<Self> {
        // This object is responsible for creating the filename for each chunk
        let mut filename_iterator: FilenameIterator<'_> =
            FilenameIterator::new(&settings.prefix, &settings.suffix);
        let mut out_files: Self = Self::new();
        for _ in 0..num_files {
            let filename = filename_iterator.next().ok_or_else(|| {
                USimpleError::new(1, translate!("split-error-output-file-suffixes-exhausted"))
            })?;
            let maybe_writer = if is_writer_optional {
                None
            } else {
                let instantiated = settings.instantiate_current_writer(&filename, true);
                // If there was an error instantiating the writer for a file,
                // it could be due to hitting the system limit of open files,
                // so record it as None and let [`get_writer`] function handle closing/re-opening
                // of writers as needed within system limits.
                // However, for `--filter` child process writers - propagate the error,
                // as working around system limits of open files for child shell processes
                // is currently not supported (same as in GNU)
                match instantiated {
                    Ok(writer) => Some(writer),
                    Err(e) if settings.filter.is_some() => {
                        return Err(e.into());
                    }
                    Err(_) => None,
                }
            };
            out_files.push(OutFile {
                filename,
                maybe_writer,
                is_new: true,
                filter_stdin_closed: false,
            });
        }
        Ok(out_files)
    }

    fn instantiate_writer(&mut self, idx: usize, settings: &Settings) -> UResult<&mut Writer> {
        let mut count = 0;
        // Use-case for doing multiple tries of closing fds:
        // E.g. split running in parallel to other processes (e.g. another split) doing similar stuff,
        // sharing the same limits. In this scenario, after closing one fd, the other process
        // might "steel" the freed fd and open a file on its side. Then it would be beneficial
        // if split would be able to close another fd before cancellation.
        'loop1: loop {
            let filename_to_open = &self[idx].filename;
            let file_to_open_is_new = self[idx].is_new;
            let maybe_writer =
                settings.instantiate_current_writer(filename_to_open, file_to_open_is_new);
            if let Ok(writer) = maybe_writer {
                self[idx].maybe_writer = Some(writer);
                return Ok(self[idx].maybe_writer.as_mut().unwrap());
            }

            if settings.filter.is_some() {
                // Propagate error if in `--filter` mode
                return Err(maybe_writer.err().unwrap().into());
            }

            // Could have hit system limit for open files.
            // Try to close one previously instantiated writer first
            for (i, out_file) in self.iter_mut().enumerate() {
                if i != idx
                    && let Some(writer) = out_file.maybe_writer.as_mut()
                {
                    writer.flush()?;
                    out_file.maybe_writer = None;
                    out_file.is_new = false;
                    count += 1;

                    // And then try to instantiate the writer again
                    continue 'loop1;
                }
            }

            // If this fails - give up and propagate the error
            uucore::show_error!(
                "{}",
                translate!("split-error-file-descriptor-limit", "count" => count)
            );
            return Err(maybe_writer.err().unwrap().into());
        }
    }

    fn get_writer(&mut self, idx: usize, settings: &Settings) -> UResult<&mut Writer> {
        if self[idx].maybe_writer.is_some() {
            Ok(self[idx].maybe_writer.as_mut().unwrap())
        } else {
            // Writer was not instantiated upfront or was temporarily closed due to system resources constraints.
            // Instantiate it and record for future use.
            self.instantiate_writer(idx, settings)
        }
    }

    fn create_unopened(&mut self, settings: &Settings) -> UResult<()> {
        if settings.elide_empty_files {
            return Ok(());
        }
        for idx in 0..self.len() {
            if self[idx].is_new && self[idx].maybe_writer.is_none() {
                self.instantiate_writer(idx, settings)?.flush()?;
                self[idx].maybe_writer = None;
                self[idx].is_new = false;
            } else if settings.filter.is_some() {
                // Wait for this command before starting the next one.
                self[idx].maybe_writer = None;
            }
        }
        Ok(())
    }

    fn finish_filters(&mut self, range: Range<usize>, settings: &Settings) -> UResult<()> {
        if settings.filter.is_none() {
            return Ok(());
        }
        for idx in range {
            self.get_writer(idx, settings)?;
            // Dropping the writer closes the command's stdin and waits for it.
            self[idx].maybe_writer = None;
            self[idx].is_new = false;
        }
        Ok(())
    }
}

/// Smallest copy buffer for `--number`, as the default 8 KiB block size is about twice as slow
const MIN_CHUNK_BUF_SIZE: usize = 128 * 1024;

/// Split a file or STDIN into a specific number of chunks by byte.
///
/// When file size cannot be evenly divided into the number of chunks of the same size,
/// the first X chunks are 1 byte longer than the rest,
/// where X is a modulus reminder of (file size % number of chunks)
///
/// In Kth chunk of N mode - writes to STDOUT the contents of the chunk identified by `kth_chunk`
///
/// In N chunks mode - this function always creates one output file for each chunk, even
/// if there is an error reading or writing one of the chunks or if
/// the input file is truncated. However, if the `--filter` option is
/// being used, then files will only be created if `$FILE` variable was used
/// in filter command,
/// i.e. `split -n 10 --filter='head -c1 > $FILE' in`
///
/// # Errors
///
/// This function returns an error if there is a problem reading from
/// `reader` or writing to one of the output files or stdout.
///
/// # See also
///
/// * [`n_chunks_by_line`], which splits its input into a specific number of chunks by line.
///
/// Implements `--number=CHUNKS`
/// Where CHUNKS
/// * N
/// * K/N
fn n_chunks_by_byte(
    settings: &Settings,
    reader: &mut impl Read,
    num_chunks: u64,
    kth_chunk: Option<u64>,
    io_blksize: usize,
) -> UResult<()> {
    // Get the size of the input in bytes
    let initial_buf = &mut Vec::new();
    let InputSize { size, spooled } =
        get_input_size(&settings.input, reader, initial_buf, settings.io_blksize)?;
    let mut num_bytes = size;
    let mut reader: Box<dyn Read> = match spooled {
        Some(file) => Box::new(file),
        None => Box::new(initial_buf.chain(reader)),
    };

    // If input file is empty and we would not have determined the Kth chunk
    // in the Kth chunk of N chunk mode, then terminate immediately.
    // This happens on `split -n 3/10 /dev/null`, for example.
    if kth_chunk.is_some() && num_bytes == 0 {
        return Ok(());
    }

    // If the requested number of chunks exceeds the number of bytes
    // in the input:
    // * in Kth chunk of N mode - just write empty byte string to stdout
    //   NOTE: the `elide_empty_files` parameter is ignored here
    //   as we do not generate any files
    //   and instead writing to stdout
    // * In N chunks mode - if the `elide_empty_files` parameter is enabled,
    //   then behave as if the number of chunks was set to the number of
    //   bytes in the file. This ensures that we don't write empty
    //   files. Otherwise, just write the `num_chunks - num_bytes` empty files.
    let num_chunks = if kth_chunk.is_none() && settings.elide_empty_files && num_chunks > num_bytes
    {
        num_bytes
    } else {
        num_chunks
    };

    // If we would have written zero chunks of output, then terminate
    // immediately. This happens on `split -e -n 3 /dev/null`, for
    // example.
    if num_chunks == 0 {
        return Ok(());
    }

    // In Kth chunk of N mode - we will write to stdout instead of to a file.
    let mut stdout_writer = io::stdout().lock();
    // In N chunks mode - we will write to `num_chunks` files
    let mut out_files: OutFiles = OutFiles::new();

    // Calculate chunk size base and modulo reminder
    // to be used in calculating chunk_size later on
    let chunk_size_base = num_bytes / num_chunks;
    let chunk_size_reminder = num_bytes % num_chunks;

    // If in N chunks mode
    // Create one writer for each chunk, which creates each of the underlying files.
    // In `--filter` mode, the writers are instantiated one at a time instead,
    // as each command has to finish before the next one starts.
    if kth_chunk.is_none() {
        out_files = OutFiles::init(num_chunks, settings, settings.filter.is_some())?;
    }

    let mut buf = uucore::zeroed_alloc::try_new_vec(io_blksize.max(MIN_CHUNK_BUF_SIZE))?;
    for i in 1_u64..=num_chunks {
        let chunk_size = chunk_size_base + (chunk_size_reminder > i - 1) as u64;
        if num_bytes > 0 {
            // Copy `chunk_size` bytes from the reader to the output,
            // except the last.
            //
            // The last chunk gets all remaining bytes so that if the number
            // of bytes in the input file was not evenly divisible by
            // `num_chunks`, we don't leave any bytes behind.
            let limit = {
                if i == num_chunks {
                    num_bytes
                } else {
                    chunk_size
                }
            };

            let mut chunk_reader = reader.by_ref().take(limit);
            loop {
                let n_bytes_read = chunk_reader.read(&mut buf).map_err(|e| USimpleError::new(1,translate!("split-error-cannot-read-from-input", "input" => settings.input.maybe_quote(), "error" => e)))?;
                if n_bytes_read == 0 {
                    break;
                }
                num_bytes -= n_bytes_read as u64;
                if let Some(chunk_number) = kth_chunk {
                    if i == chunk_number {
                        stdout_writer.write_all(&buf[..n_bytes_read])?;
                    }
                } else {
                    let idx = (i - 1) as usize;
                    let writer = out_files.get_writer(idx, settings)?;
                    custom_write_all(&buf[..n_bytes_read], writer, settings)?;
                }
            }
            if kth_chunk == Some(i) {
                break;
            }
            if kth_chunk.is_none() {
                let idx = (i - 1) as usize;
                out_files.finish_filters(idx..idx + 1, settings)?;
            }
        } else {
            break;
        }
    }
    out_files.create_unopened(settings)?;
    Ok(())
}

/// Split a file or STDIN into a specific number of chunks by line.
///
/// It is most likely that input cannot be evenly divided into the number of chunks
/// of the same size in bytes or number of lines, since we cannot break lines.
/// It is also likely that there could be empty files (having `elide_empty_files` is disabled)
/// when a long line overlaps one or more chunks.
///
/// In Kth chunk of N mode - writes to STDOUT the contents of the chunk identified by `kth_chunk`
/// Note: the `elide_empty_files` flag is ignored in this mode
///
/// In N chunks mode - this function always creates one output file for each chunk, even
/// if there is an error reading or writing one of the chunks or if
/// the input file is truncated. However, if the `--filter` option is
/// being used, then files will only be created if `$FILE` variable was used
/// in filter command,
/// i.e. `split -n l/10 --filter='head -c1 > $FILE' in`
///
/// # Errors
///
/// This function returns an error if there is a problem reading from
/// `reader` or writing to one of the output files.
///
/// # See also
///
/// * [`n_chunks_by_byte`], which splits its input into a specific number of chunks by byte.
///
/// Implements `--number=CHUNKS`
/// Where CHUNKS
/// * l/N
/// * l/K/N
fn n_chunks_by_line(
    settings: &Settings,
    reader: &mut impl Read,
    num_chunks: u64,
    kth_chunk: Option<u64>,
    io_blksize: usize,
) -> UResult<()> {
    // todo: GNU is not buffered. So BufReader might wrong.
    let mut reader = BufReader::with_capacity(io_blksize, reader);
    // Get the size of the input in bytes and compute the number
    // of bytes per chunk.
    let initial_buf = &mut Vec::new();
    let InputSize {
        size: num_bytes,
        spooled,
    } = get_input_size(
        &settings.input,
        &mut reader,
        initial_buf,
        settings.io_blksize,
    )?;
    let reader: Box<dyn BufRead> = match spooled {
        Some(file) => Box::new(BufReader::with_capacity(io_blksize, file)),
        None => Box::new(initial_buf.chain(reader)),
    };
    let reader = reader.take(num_bytes);

    // If input file is empty and we would not have determined the Kth chunk
    // in the Kth chunk of N chunk mode, then terminate immediately.
    // This happens on `split -n l/3/10 /dev/null`, for example.
    // Similarly, if input file is empty and `elide_empty_files` parameter is enabled,
    // then we would have written zero chunks of output,
    // so terminate immediately as well.
    // This happens on `split -e -n l/3 /dev/null`, for example.
    if num_bytes == 0 && (kth_chunk.is_some() || settings.elide_empty_files) {
        return Ok(());
    }

    // In Kth chunk of N mode - we will write to stdout instead of to a file.
    let mut stdout_writer = io::stdout().lock();
    // In N chunks mode - we will write to `num_chunks` files
    let mut out_files: OutFiles = OutFiles::new();

    // Calculate chunk size base and modulo reminder
    // to be used in calculating `num_bytes_should_be_written` later on
    let chunk_size_base = num_bytes / num_chunks;
    let chunk_size_reminder = num_bytes % num_chunks;

    // If in N chunks mode
    // Generate filenames for each file and
    // if `elide_empty_files` parameter is NOT enabled - instantiate the writer
    // which will create each of the underlying files.
    // Otherwise keep writer optional, to be instantiated later if there is data
    // to write for the associated chunk. `--filter` mode does so as well, as each
    // command has to finish before the next one starts.
    if kth_chunk.is_none() {
        let is_writer_optional = settings.elide_empty_files || settings.filter.is_some();
        out_files = OutFiles::init(num_chunks, settings, is_writer_optional)?;
    }

    let mut chunk_number = 1;
    let mut file_index = 0;
    let sep = settings.separator;
    let mut num_bytes_should_be_written = chunk_size_base + (chunk_size_reminder > 0) as u64;
    let mut num_bytes_written = 0;

    for line_result in reader.split(sep) {
        let mut line = line_result?;
        // add separator back in at the end of the line,
        // since `reader.split(sep)` removes it,
        // except if the last line did not end with separator character
        if (num_bytes_written + line.len() as u64) < num_bytes {
            line.push(sep);
        }
        let bytes = line.as_slice();

        if let Some(kth) = kth_chunk {
            if chunk_number == kth {
                stdout_writer.write_all(bytes)?;
            }
        } else {
            // Should write into a file
            let writer = out_files.get_writer(file_index, settings)?;
            custom_write_all(bytes, writer, settings)?;
        }

        // Advance to the next chunk if the current one is filled.
        // There could be a situation when a long line, which started in current chunk,
        // would overlap the next chunk (or even several next chunks),
        // and since we cannot break lines for this split strategy, we could end up with
        // empty files in place(s) of skipped chunk(s)
        let num_line_bytes = bytes.len() as u64;
        num_bytes_written += num_line_bytes;
        let first_chunk_number = chunk_number;
        // Cap at the last chunk to avoid an infinite loop when trailing chunks are
        // zero-sized, and keep excess input from indexing past out_files.
        while chunk_number < num_chunks && num_bytes_should_be_written <= num_bytes_written {
            let chunk_size = chunk_size_base + (chunk_size_reminder > chunk_number) as u64;
            if chunk_size == 0 {
                // Every remaining chunk is zero-sized as well, so all of them
                // would be skipped one at a time, which takes prohibitively
                // long for a huge number of chunks. Jump to the last one.
                chunk_number = num_chunks;
                break;
            }
            num_bytes_should_be_written += chunk_size;
            chunk_number += 1;
        }

        // Keep output names consecutive without changing the chunk boundaries.
        let previous_file_index = file_index;
        if settings.elide_empty_files {
            file_index += usize::from(chunk_number > first_chunk_number);
        } else {
            file_index = (chunk_number - 1) as usize;
        }
        if kth_chunk.is_none() {
            out_files.finish_filters(previous_file_index..file_index, settings)?;
        }
        if kth_chunk.is_some_and(|k| chunk_number > k) {
            break;
        }
    }
    out_files.create_unopened(settings)?;
    Ok(())
}

/// Split a file or STDIN into a specific number of chunks by line, but
/// assign lines via round-robin.
/// Note: There is no need to know the size of the input upfront for this method,
/// since the lines are assigned to chunks randomly and the size of each chunk
/// does not need to be estimated. As a result, "infinite" inputs are supported
/// for this method, i.e. `yes | split -n r/10` or `yes | split -n r/3/11`
///
/// In Kth chunk of N mode - writes to stdout the contents of the chunk identified by `kth_chunk`
///
/// In N chunks mode - this function always creates one output file for each chunk, even
/// if there is an error reading or writing one of the chunks or if
/// the input file is truncated. However, if the `--filter` option is
/// being used, then files will only be created if `$FILE` variable was used
/// in filter command,
/// i.e. `split -n r/10 --filter='head -c1 > $FILE' in`
///
/// # Errors
///
/// This function returns an error if there is a problem reading from
/// `reader` or writing to one of the output files.
///
/// # See also
///
/// * [`n_chunks_by_line`], which splits its input into a specific number of chunks by line.
///
/// Implements `--number=CHUNKS`
/// Where CHUNKS
/// * r/N
/// * r/K/N
fn n_chunks_by_line_round_robin(
    settings: &Settings,
    reader: &mut impl Read,
    num_chunks: u64,
    kth_chunk: Option<u64>,
    io_blksize: usize,
) -> UResult<()> {
    // todo: GNU is not buffered. So BufReader might wrong.
    let mut reader = BufReader::with_capacity(io_blksize, reader);
    // In Kth chunk of N mode - we will write to stdout instead of to a file.
    let mut stdout_writer = io::stdout().lock();
    // In N chunks mode - we will write to `num_chunks` files
    let mut out_files: OutFiles = OutFiles::new();

    // If in N chunks mode
    // Create one writer for each chunk.
    // This will create each of the underlying files
    // or stdin pipes to child shell/command processes if in `--filter` mode
    if kth_chunk.is_none() {
        out_files = OutFiles::init(num_chunks, settings, settings.elide_empty_files)?;
    }

    let sep = settings.separator;
    let mut closed_writers = 0;

    let mut i: u64 = 0;
    let mut line = Vec::new();
    loop {
        line.clear();
        let record_complete = if settings.unbuffered {
            read_available(&mut reader, sep, &mut line)?
        } else {
            reader.by_ref().read_until(sep, &mut line)?;
            true
        };

        // if there is nothing else to read - exit the loop
        if line.is_empty() {
            break;
        }

        let bytes = line.as_slice();
        if let Some(chunk_number) = kth_chunk {
            if (i % num_chunks) == chunk_number - 1 {
                stdout_writer.write_all(bytes)?;
                if settings.unbuffered {
                    stdout_writer.flush()?;
                }
            }
        } else {
            let idx = (i % num_chunks) as usize;
            if !out_files[idx].filter_stdin_closed {
                let writer = out_files.get_writer(idx, settings)?;
                if !custom_write_all(bytes, writer, settings)? {
                    out_files[idx].filter_stdin_closed = true;
                    closed_writers += 1;
                    if closed_writers == num_chunks {
                        break;
                    }
                }
            }
        }
        if record_complete {
            i += 1;
        }
    }
    out_files.create_unopened(settings)?;
    Ok(())
}

/// For `-u`: append to `line` what has been read so far, up to and including
/// `sep`, without waiting for the rest of the record. Returns whether the
/// record is complete. Kept out of line so the buffered loop stays as fast.
#[inline(never)]
fn read_available(reader: &mut impl BufRead, sep: u8, line: &mut Vec<u8>) -> io::Result<bool> {
    let available = reader.fill_buf()?;
    let end = memchr::memchr(sep, available).map(|pos| pos + 1);
    let len = end.unwrap_or(available.len());
    line.extend_from_slice(&available[..len]);
    reader.consume(len);
    Ok(end.is_some())
}

/// Like `io::Lines`, but includes the line ending character.
///
/// This struct is generally created by calling `lines_with_sep` on a
/// reader.
pub struct LinesWithSep<R> {
    inner: R,
    separator: u8,
}

impl<R> Iterator for LinesWithSep<R>
where
    R: BufRead,
{
    type Item = io::Result<Vec<u8>>;

    /// Read bytes from a buffer up to the requested number of lines.
    fn next(&mut self) -> Option<Self::Item> {
        let mut buf = vec![];
        match self.inner.read_until(self.separator, &mut buf) {
            Ok(0) => None,
            Ok(_) => Some(Ok(buf)),
            Err(e) => Some(Err(e)),
        }
    }
}

/// Like `std::str::lines` but includes the line ending character.
///
/// The `separator` defines the character to interpret as the line
/// ending. For the usual notion of "line", set this to `b'\n'`.
pub fn lines_with_sep<R>(reader: R, separator: u8) -> LinesWithSep<R>
where
    R: BufRead,
{
    LinesWithSep {
        inner: reader,
        separator,
    }
}

fn line_bytes(
    settings: &Settings,
    reader: &mut impl Read,
    chunk_size: usize,
    io_blksize: usize,
) -> UResult<()> {
    // todo: GNU is not buffered. So BufReader might wrong.
    let reader = BufReader::with_capacity(io_blksize, reader);
    let mut filename_iterator = FilenameIterator::new(&settings.prefix, &settings.suffix);
    let mut next_writer = || -> UResult<_> {
        let name = filename_iterator.next().ok_or_else(|| {
            USimpleError::new(1, translate!("split-error-output-file-suffixes-exhausted"))
        })?;
        if settings.verbose {
            print_verbose_chunk(settings, &name)?;
        }
        Ok(settings.instantiate_current_writer(&name, true)?)
    };

    let mut writer = next_writer()?;
    debug_assert!(chunk_size > 0);
    let mut remaining = chunk_size;

    for line in lines_with_sep(reader, settings.separator) {
        let line = line?;
        let mut line = &line[..];
        loop {
            if remaining == 0 {
                writer = next_writer()?;
                remaining = chunk_size;
            }

            // Special case: if this is the last line and it doesn't end
            // with a newline character, then count its length as though
            // it did end with a newline. If that puts it over the edge
            // of this chunk, continue to the next chunk.
            if line.len() == remaining
                && remaining < chunk_size
                && line[line.len() - 1] != settings.separator
            {
                remaining = 0;
                continue;
            }

            // If the entire line fits in this chunk, write it and
            // continue to the next line.
            if line.len() <= remaining {
                custom_write_all(line, &mut writer, settings)?;
                remaining -= line.len();
                break;
            } else if remaining == chunk_size {
                // If the line is too large to fit in *any* chunk and we are
                // at the start of a new chunk, write as much as we can of
                // it and pass the remainder along to the next chunk.
                custom_write_all(&line[..chunk_size], &mut writer, settings)?;
                line = &line[chunk_size..];
                remaining = 0;
                continue;
            }

            // If the line is too large to fit in *this* chunk, but
            // might otherwise fit in the next chunk, then just continue
            // to the next chunk and let it be handled there.
            remaining = 0;
        }
    }
    Ok(())
}

fn split(settings: &Settings) -> UResult<()> {
    let reader = if settings.input == "-" {
        Box::new(stdin()) as Box<dyn Read>
    } else {
        let r = File::open(Path::new(&settings.input)).map_err_context(
            || translate!("split-error-cannot-open-for-reading", "file" => settings.input.quote()),
        )?;
        #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
        let _ = rustix::fs::fadvise(&r, 0, None, rustix::fs::Advice::Sequential);
        Box::new(r) as Box<dyn Read>
    };
    let io_blksize: usize = settings.io_blksize.unwrap_or(8 * 1024).try_into().unwrap();
    let mut reader = BufReader::with_capacity(io_blksize, reader);

    // Fixed-size modes only open an output when there is data to split.
    // Keep the first block buffered so the selected strategy can consume it.
    if matches!(
        settings.strategy,
        Strategy::Lines(_) | Strategy::Bytes(_) | Strategy::LineBytes(_)
    ) && reader.fill_buf()?.is_empty()
    {
        return Ok(());
    }

    match settings.strategy {
        Strategy::Number(NumberType::Bytes(num_chunks)) => {
            n_chunks_by_byte(settings, &mut reader, num_chunks, None, io_blksize)
        }
        Strategy::Number(NumberType::KthBytes(chunk_number, num_chunks)) => n_chunks_by_byte(
            settings,
            &mut reader,
            num_chunks,
            Some(chunk_number),
            io_blksize,
        ),
        Strategy::Number(NumberType::Lines(num_chunks)) => {
            n_chunks_by_line(settings, &mut reader, num_chunks, None, io_blksize)
        }
        Strategy::Number(NumberType::KthLines(chunk_number, num_chunks)) => n_chunks_by_line(
            settings,
            &mut reader,
            num_chunks,
            Some(chunk_number),
            io_blksize,
        ),
        Strategy::Number(NumberType::RoundRobin(num_chunks)) => {
            n_chunks_by_line_round_robin(settings, &mut reader, num_chunks, None, io_blksize)
        }
        Strategy::Number(NumberType::KthRoundRobin(chunk_number, num_chunks)) => {
            n_chunks_by_line_round_robin(
                settings,
                &mut reader,
                num_chunks,
                Some(chunk_number),
                io_blksize,
            )
        }
        Strategy::Lines(chunk_size) => {
            let mut writer = LineChunkWriter::new(chunk_size, settings)?;
            Ok(writer.copy(&mut reader, io_blksize)?)
        }
        Strategy::Bytes(chunk_size) => {
            let mut writer = ByteChunkWriter::new(chunk_size, settings)?;
            // todo: distinct read error and write error
            match writer.copy(&mut reader, io_blksize) {
                Ok(()) => Ok(()),
                // The writer already reported the write error and set the exit
                // code, and signals that with an empty error: stay quiet here.
                Err(e) if e.kind() == ErrorKind::Other && e.to_string().is_empty() => {
                    Err(USimpleError::new(1, ""))
                }
                Err(e) => Err(e.into()),
            }
        }
        Strategy::LineBytes(chunk_size) => {
            line_bytes(settings, &mut reader, chunk_size as usize, io_blksize)
        }
    }
}

fn print_verbose_chunk(settings: &Settings, name: &OsString) -> io::Result<()> {
    let message = if settings.filter.is_some() {
        translate!("split-executing-with-file", "file" => name.maybe_quote())
    } else {
        translate!("split-creating-file", "file" => name.quote())
    };
    writeln!(io::stdout(), "{message}")
}
