// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (vars) memrchr

use clap::ArgMatches;
use memchr::memrchr_iter;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{self, BufWriter, IsTerminal, Read, Seek, SeekFrom, Write};
use std::num::TryFromIntError;
#[cfg(unix)]
use std::os::fd::AsFd;
#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;
use uucore::diagnostics::OptionValue;
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, UResult, USimpleError, strip_errno};
use uucore::line_ending::LineEnding;
use uucore::parser::parse_signed_num::number_offset;
use uucore::parser::parse_size::ParseSizeError;
use uucore::quoting_style::locale_aware_shell_escape;
use uucore::show;
use uucore::translate;

const BUF_SIZE: usize = 65536;

mod cli;
use crate::cli::options;
pub use crate::cli::uu_app;

mod parse;
mod take;
use take::copy_all_but_n_bytes;
use take::copy_all_but_n_lines;
use take::take_lines;

#[derive(Debug, thiserror::Error)]
enum HeadError {
    /// Wrapper around `io::Error`
    #[error("{}", translate!("head-error-reading-file", "name" => name.quote(), "err" => err))]
    Io { name: PathBuf, err: io::Error },

    #[error("{}", translate!("head-error-parse-error", "err" => .0))]
    ParseError(String),

    #[error("{}", translate!("head-error-num-too-large"))]
    NumTooLarge(#[from] TryFromIntError),

    #[error("{}", translate!("head-error-clap", "err" => .0))]
    Clap(#[from] clap::Error),

    #[error("{0}")]
    MatchOption(String),
}

impl UError for HeadError {
    fn code(&self) -> i32 {
        1
    }
}

type HeadResult<T> = Result<T, HeadError>;

#[derive(Debug, PartialEq)]
enum Mode {
    FirstLines(u64),
    AllButLastLines(u64),
    FirstBytes(u64),
    AllButLastBytes(u64),
}

impl Default for Mode {
    fn default() -> Self {
        Self::FirstLines(10)
    }
}

/// A `-c` or `-n` value that does not parse.
///
/// The message is built where it always was; the rest is what a caret needs:
/// the value as typed, the option it was given to, and what the size parser
/// made of it.
#[derive(Debug)]
pub struct SizeError {
    pub message: String,
    option: OptionValue,
    error: ParseSizeError,
}

impl SizeError {
    /// The error to raise, a caret under the part of the value at fault when
    /// the arguments as typed were kept.
    fn into_error(self, diag_args: Option<&[OsString]>) -> Box<dyn UError> {
        self.error.size_value_error(
            diag_args,
            &self.option,
            // The parser never saw the sign; the caret has to count it back in.
            number_offset(&self.option.value),
            &self.message,
            HeadError::MatchOption(self.message.clone()),
        )
    }
}

impl Mode {
    fn skips_input(&self) -> bool {
        matches!(self, Self::FirstBytes(0) | Self::FirstLines(0))
    }

    fn from(matches: &ArgMatches) -> Result<Self, SizeError> {
        fn failed(
            value: &str,
            short: char,
            long: &'static str,
            key: &'static str,
        ) -> impl FnOnce(ParseSizeError) -> SizeError {
            let option = OptionValue::new(value, short, long);
            move |error| SizeError {
                message: translate!(key, "err" => &error),
                option,
                error,
            }
        }

        // GNU validates every -c/-n value in command-line order, even
        // ones a later option overrides, and the last one picks the mode.
        let mut occurrences: Vec<(usize, bool, &String)> = Vec::new();
        for (id, is_bytes) in [(options::BYTES, true), (options::LINES, false)] {
            if let Some(values) = matches.get_many::<String>(id) {
                let indices: Vec<usize> = match matches.indices_of(id) {
                    Some(indices) => indices.collect(),
                    None => Vec::new(),
                };
                for (position, value) in values.enumerate() {
                    // indices_of aligns with get_many for one value per
                    // occurrence; fall back to position within this option.
                    let index = indices.get(position).copied().unwrap_or(position);
                    occurrences.push((index, is_bytes, value));
                }
            }
        }
        occurrences.sort_by_key(|&(index, _, _)| index);

        let mut mode = Self::default();
        for (_, is_bytes, v) in occurrences {
            if is_bytes {
                let (n, all_but_last) = parse::parse_num(v).map_err(failed(
                    v,
                    'c',
                    "bytes",
                    "head-error-invalid-bytes",
                ))?;
                mode = if all_but_last {
                    Self::AllButLastBytes(n)
                } else {
                    Self::FirstBytes(n)
                };
            } else {
                let (n, all_but_last) = parse::parse_num(v).map_err(failed(
                    v,
                    'n',
                    "lines",
                    "head-error-invalid-lines",
                ))?;
                mode = if all_but_last {
                    Self::AllButLastLines(n)
                } else {
                    Self::FirstLines(n)
                };
            }
        }
        Ok(mode)
    }
}

fn arg_iterate<'a>(
    mut args: impl uucore::Args + 'a,
) -> HeadResult<Box<dyn Iterator<Item = OsString> + 'a>> {
    // argv[0] is always present
    let first = args.next().unwrap();
    if let Some(second) = args.next() {
        if let Some(s) = second.to_str() {
            if let Some(v) = parse::parse_obsolete(s) {
                match v {
                    Ok(iter) => Ok(Box::new(vec![first].into_iter().chain(iter).chain(args))),
                    Err(parse::ParseError) => Err(HeadError::ParseError(
                        translate!("head-error-bad-argument-format", "arg" => s.quote()),
                    )),
                }
            } else {
                // The second argument contains non-UTF-8 sequences, so it can't be an obsolete option
                // like "-5". Treat it as a regular file argument.
                Ok(Box::new(vec![first, second].into_iter().chain(args)))
            }
        } else {
            // The second argument contains non-UTF-8 sequences, so it can't be an obsolete option
            // like "-5". Treat it as a regular file argument.
            Ok(Box::new(vec![first, second].into_iter().chain(args)))
        }
    } else {
        Ok(Box::new(vec![first].into_iter()))
    }
}

#[derive(Debug, PartialEq)]
struct HeadOptions {
    pub quiet: bool,
    pub verbose: bool,
    pub line_ending: LineEnding,
    pub presume_input_pipe: bool,
    pub mode: Mode,
    pub files: Vec<OsString>,
}

impl HeadOptions {
    /// Construct options from matches
    pub fn get_from(matches: &ArgMatches) -> Result<Self, SizeError> {
        let options = Self {
            quiet: matches.get_flag(options::QUIET),
            verbose: matches.get_flag(options::VERBOSE),
            line_ending: LineEnding::from_zero_flag(matches.get_flag(options::ZERO)),
            presume_input_pipe: matches.get_flag(options::PRESUME_INPUT_PIPE),
            mode: Mode::from(matches)?,
            // #[allow(clippy::unwrap_used, reason = "clap provides '-' by default")] <https://github.com/rust-lang/rust/issues/15701>
            files: matches
                .get_many::<OsString>(options::FILES)
                .unwrap()
                .cloned()
                .collect(),
        };

        Ok(options)
    }
}

#[inline]
fn wrap_in_stdout_error(err: io::Error) -> io::Error {
    io::Error::new(
        err.kind(),
        translate!("head-error-writing-stdout", "err" => strip_errno(&err)),
    )
}

// zero-copy fast-path
#[cfg(any(target_os = "linux", target_os = "android"))]
fn print_n_bytes(input: impl AsFd, n: u64, out: &mut impl Write) -> io::Result<u64> {
    // This writes to stdout directly, after what is buffered in `out`.
    flush_stdout(out)?;
    uucore::pipes::send_n_bytes(input, io::stdout(), n).map_err(wrap_in_stdout_error)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn print_n_bytes(input: impl Read, n: u64, out: &mut impl Write) -> io::Result<u64> {
    // Read the first `n` bytes from the `input` reader.
    let mut reader = input.take(n);

    io::copy(&mut reader, out).map_err(wrap_in_stdout_error)
}

fn print_n_lines(
    input: &mut impl io::BufRead,
    n: u64,
    separator: u8,
    out: &mut impl Write,
) -> io::Result<u64> {
    // Read the first `n` lines from the `input` reader.
    let mut reader = take_lines(input, n, separator);

    io::copy(&mut reader, out).map_err(wrap_in_stdout_error)
}

fn print_but_last_n_bytes(mut input: impl Read, n: u64, out: &mut impl Write) -> io::Result<u64> {
    let mut bytes_written: u64 = 0;
    if let Ok(n) = usize::try_from(n) {
        bytes_written = copy_all_but_n_bytes(&mut input, out, n)
            .map_err(wrap_in_stdout_error)?
            .try_into()
            .unwrap();
    }
    Ok(bytes_written)
}

fn print_but_last_n_lines(
    mut input: impl Read,
    n: u64,
    separator: u8,
    out: &mut impl Write,
) -> io::Result<u64> {
    if n == 0 {
        return io::copy(&mut input, out).map_err(wrap_in_stdout_error);
    }
    let mut bytes_written: u64 = 0;
    if let Ok(n) = usize::try_from(n) {
        bytes_written = copy_all_but_n_lines(input, out, n, separator)
            .map_err(wrap_in_stdout_error)?
            .try_into()
            .unwrap();
    }
    Ok(bytes_written)
}

/// Return the byte offset, relative to the current position, just after the
/// `n`th line from the end of the remaining input.
///
/// If `n` exceeds the number of lines in the remaining input, then return 0.
/// This function restores the cursor to its original position just before
/// returning unless there is an I/O error.
///
/// # Errors
///
/// This function returns an error if there is a problem seeking
/// through or reading the input.
///
/// # Examples
///
/// The function returns the index of the byte immediately following
/// the line ending character of the `n`th line from the end of the
/// input:
///
/// ```rust,ignore
/// let mut input = Cursor::new("x\ny\nz\n");
/// assert_eq!(find_nth_line_from_end(&mut input, 0, false).unwrap(), 6);
/// assert_eq!(find_nth_line_from_end(&mut input, 1, false).unwrap(), 4);
/// assert_eq!(find_nth_line_from_end(&mut input, 2, false).unwrap(), 2);
/// ```
///
/// If `n` exceeds the number of lines in the file, always return 0:
///
/// ```rust,ignore
/// let mut input = Cursor::new("x\ny\nz\n");
/// assert_eq!(find_nth_line_from_end(&mut input, 3, false).unwrap(), 0);
/// assert_eq!(find_nth_line_from_end(&mut input, 4, false).unwrap(), 0);
/// assert_eq!(find_nth_line_from_end(&mut input, 1000, false).unwrap(), 0);
/// ```
fn find_nth_line_from_end<R>(input: &mut R, n: u64, separator: u8) -> io::Result<u64>
where
    R: Read + Seek,
{
    // Search only after the current position, so a partly consumed seekable input is handled relative to it.
    let start_offset = input.stream_position()?;
    let file_size = input.seek(SeekFrom::End(0))?;

    let mut buffer = [0u8; BUF_SIZE];

    let mut lines = 0u64;
    let mut check_last_byte_first_loop = true;
    let mut bytes_remaining_to_search = file_size.saturating_sub(start_offset);

    loop {
        // the casts here are ok, `buffer.len()` should never be above a few k
        let bytes_to_read_this_loop =
            bytes_remaining_to_search.min(buffer.len().try_into().unwrap());
        let read_start_offset = start_offset + bytes_remaining_to_search - bytes_to_read_this_loop;
        let buffer = &mut buffer[..bytes_to_read_this_loop.try_into().unwrap()];
        bytes_remaining_to_search -= bytes_to_read_this_loop;

        input.seek(SeekFrom::Start(read_start_offset))?;
        input.read_exact(buffer)?;

        // Unfortunately need special handling for the case that the input file doesn't have
        // a terminating `separator` character.
        // If the input file doesn't end with a `separator` character, add an extra line to our
        // `line` counter. In the case that `n` is 0 we need to return here since we've
        // obviously found our 0th-line-from-the-end offset.
        if check_last_byte_first_loop {
            check_last_byte_first_loop = false;
            if buffer.last().is_some_and(|&b| b != separator) {
                if n == 0 {
                    input.seek(SeekFrom::Start(start_offset))?;
                    return Ok(file_size - start_offset);
                }
                assert_eq!(lines, 0);
                lines = 1;
            }
        }

        for separator_offset in memrchr_iter(separator, &buffer[..]) {
            lines += 1;
            if lines > n {
                input.seek(SeekFrom::Start(start_offset))?;
                return Ok(read_start_offset
                    + TryInto::<u64>::try_into(separator_offset).unwrap()
                    + 1
                    - start_offset);
            }
        }
        if read_start_offset == start_offset {
            input.seek(SeekFrom::Start(start_offset))?;
            return Ok(0);
        }
    }
}

fn is_seekable(input: &mut File) -> bool {
    let current_pos = input.stream_position();
    current_pos.is_ok()
        && input.seek(SeekFrom::End(0)).is_ok()
        && input.seek(SeekFrom::Start(current_pos.unwrap())).is_ok()
}

fn head_backwards_file(
    input: &mut File,
    st: &Metadata,
    options: &HeadOptions,
    out: &mut impl Write,
) -> io::Result<u64> {
    let blksize_limit = uucore::fs::sane_blksize::sane_blksize_from_metadata(st);
    if options.presume_input_pipe || st.len() <= blksize_limit || !is_seekable(input) {
        head_backwards_without_seek_file(input, options, out)
    } else {
        head_backwards_on_seekable_file(input, st.len(), options, out)
    }
}

fn head_backwards_without_seek_file(
    input: &mut File,
    options: &HeadOptions,
    out: &mut impl Write,
) -> io::Result<u64> {
    match options.mode {
        Mode::AllButLastBytes(n) => print_but_last_n_bytes(input, n, out),
        Mode::AllButLastLines(n) => {
            print_but_last_n_lines(input, n, options.line_ending.into(), out)
        }
        _ => unreachable!(),
    }
}

fn head_backwards_on_seekable_file(
    input: &mut File,
    size: u64,
    options: &HeadOptions,
    out: &mut impl Write,
) -> io::Result<u64> {
    match options.mode {
        Mode::AllButLastBytes(n) => {
            let remaining = size.saturating_sub(input.stream_position()?);
            if n >= remaining {
                Ok(0)
            } else {
                print_n_bytes(input, remaining - n, out)
            }
        }
        Mode::AllButLastLines(n) => {
            let found = find_nth_line_from_end(input, n, options.line_ending.into())?;
            print_n_bytes(input, found, out)
        }
        _ => unreachable!(),
    }
}

fn flush_stdout(out: &mut impl Write) -> io::Result<()> {
    out.flush().map_err(wrap_in_stdout_error)
}

/// Shows `err` after what is already written to stdout.
fn flush_and_show(out: &mut impl Write, err: Box<dyn UError>) -> io::Result<()> {
    flush_stdout(out)?;
    show!(err);
    Ok(())
}

/// Read from an opened directory so the filesystem can report the actual error.
fn directory_read_error(input: &mut impl Read) -> String {
    match input.read(&mut [0]) {
        // Some filesystems allow reading raw directory entries.
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::IsADirectory => {}
        // WASI Preview 1 can report EBADF when reading a directory descriptor.
        #[cfg(all(target_os = "wasi", target_env = "p1"))]
        Err(e) if e.raw_os_error() == Some(uucore::libc::EBADF) => {}
        Err(e) => return strip_errno(&e),
    }
    translate!("error-is-a-directory-text")
}

fn head_file(
    input: &mut File,
    operand: &OsStr,
    options: &HeadOptions,
    out: &mut impl Write,
) -> io::Result<u64> {
    if options.mode.skips_input() {
        return Ok(0);
    }

    let mut report_error = |key: &str, err: String| {
        let name = if operand == "-" {
            translate!("head-name-stdin").quote().to_string()
        } else {
            operand.quote().to_string()
        };
        let message = translate!(key, "name" => name, "err" => err);
        flush_and_show(out, USimpleError::new(1, message))?;
        Ok(0)
    };

    let metadata = input.metadata();
    if metadata.as_ref().is_ok_and(Metadata::is_dir) {
        return report_error("head-error-reading-file", directory_read_error(input));
    }

    // Forward counts only need the stream, even if fstat failed.
    match options.mode {
        Mode::FirstBytes(n) => print_n_bytes(input, n, out),
        Mode::FirstLines(n) => print_n_lines(
            &mut io::BufReader::with_capacity(BUF_SIZE, input),
            n,
            options.line_ending.into(),
            out,
        ),
        Mode::AllButLastBytes(_) | Mode::AllButLastLines(_) => match metadata {
            Ok(st) => head_backwards_file(input, &st, options, out),
            Err(err) => report_error("head-error-cannot-fstat", strip_errno(&err)),
        },
    }
}

#[allow(clippy::cognitive_complexity)]
fn uu_head(options: &HeadOptions) -> UResult<()> {
    let stdout = io::stdout();
    // Like GNU, a terminal gets each header and file when it is done, and
    // anything else one buffer for all files instead of a few writes each.
    let flush_each = stdout.is_terminal();
    let mut out = BufWriter::with_capacity(BUF_SIZE, stdout.lock());
    let mut first = true;
    for file in &options.files {
        let res = if file == "-" {
            if (options.files.len() > 1 && !options.quiet) || options.verbose {
                if !first {
                    writeln!(out)?;
                }
                let name = locale_aware_shell_escape(translate!("head-name-stdin"));
                writeln!(out, "==> {name} <==")?;
                if flush_each {
                    flush_stdout(&mut out)?;
                }
            }
            let stdin = io::stdin();

            #[cfg(unix)]
            {
                let stdin_owned_fd = stdin.as_fd().try_clone_to_owned()?;
                let mut stdin_file = File::from(stdin_owned_fd);
                let current_pos = stdin_file.stream_position();
                if let Ok(current_pos) = current_pos {
                    // We have a seekable file. Ensure we set the input stream to the
                    // last byte read so that any tools that parse the remainder of
                    // the stdin stream read from the correct place.

                    let bytes_read = head_file(&mut stdin_file, file, options, &mut out)?;
                    stdin_file.seek(SeekFrom::Start(current_pos + bytes_read))?;
                } else {
                    let _bytes_read = head_file(&mut stdin_file, file, options, &mut out)?;
                }
            }

            #[cfg(not(unix))]
            {
                let mut stdin = stdin.lock();

                match options.mode {
                    Mode::FirstBytes(n) => print_n_bytes(&mut stdin, n, &mut out),
                    Mode::AllButLastBytes(n) => print_but_last_n_bytes(&mut stdin, n, &mut out),
                    Mode::FirstLines(n) => {
                        print_n_lines(&mut stdin, n, options.line_ending.into(), &mut out)
                    }
                    Mode::AllButLastLines(n) => {
                        print_but_last_n_lines(&mut stdin, n, options.line_ending.into(), &mut out)
                    }
                }?;
            }

            Ok(())
        } else {
            // GNU head prints "==> name <==" for existing files and
            // directories, but NOT for nonexistent ones — those produce
            // only an error message.
            let mut print_header = |out: &mut BufWriter<io::StdoutLock<'static>>| -> UResult<()> {
                if (options.files.len() > 1 && !options.quiet) || options.verbose {
                    if !first {
                        writeln!(out)?;
                    }
                    let name = locale_aware_shell_escape(file);
                    writeln!(out, "==> {name} <==")?;
                    first = false;
                    if flush_each {
                        flush_stdout(out)?;
                    }
                }
                Ok(())
            };

            let mut file_handle = match File::open(file) {
                Ok(f) => f,
                Err(err) => {
                    #[cfg(windows)]
                    // On Windows, `File::open` on a directory fails with "Permission denied".
                    if err.kind() == io::ErrorKind::PermissionDenied
                        && Path::new(file).metadata().is_ok_and(|m| m.is_dir())
                    {
                        // We need to print the header, as we have an existing directory
                        print_header(&mut out)?;
                        if !options.mode.skips_input() {
                            flush_and_show(
                                &mut out,
                                USimpleError::new(
                                    1,
                                    translate!("head-error-reading-file", "name" => file.quote(), "err" => translate!("error-is-a-directory-text")),
                                ),
                            )?;
                        }
                        continue;
                    }

                    flush_and_show(
                        &mut out,
                        err.map_err_context(
                            || translate!("head-error-cannot-open", "name" => file.quote()),
                        ),
                    )?;
                    continue;
                }
            };

            print_header(&mut out)?;
            head_file(&mut file_handle, file, options, &mut out)?;
            Ok(())
        };
        if let Err(err) = res {
            let name = if file == "-" {
                "standard input".into()
            } else {
                file.into()
            };
            return Err(HeadError::Io { name, err }.into());
        }
        first = false;
        if flush_each {
            flush_stdout(&mut out)?;
        }
    }
    // An error of the last write is reported here, not ignored on drop.
    flush_stdout(&mut out)?;
    // Even though this is returning `Ok`, it is possible that a call
    // to `show!()` and thus a call to `set_exit_code()` has been
    // called above. If that happens, then this process will exit with
    // a non-zero exit code.
    Ok(())
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let raw_args: Vec<_> = args.collect();
    // Capture before obsolete options such as `-5` are rewritten to `-n 5`.
    let diag_args = uucore::diagnostics::capture(&raw_args);
    let args: Vec<_> = arg_iterate(raw_args.into_iter())?.collect();
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;
    let options =
        HeadOptions::get_from(&matches).map_err(|e| e.into_error(diag_args.as_deref()))?;
    uu_head(&options)
}

#[cfg(test)]
mod tests {
    use io::Cursor;
    use std::ffi::OsString;

    use super::*;

    #[test]
    fn directory_read_preserves_the_filesystem_error() {
        struct FailingReader;

        impl Read for FailingReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                assert!(!buf.is_empty());
                Err(io::Error::other("input unavailable"))
            }
        }

        assert_eq!(
            directory_read_error(&mut FailingReader),
            "input unavailable"
        );
        assert_eq!(
            directory_read_error(&mut b"directory entry".as_slice()),
            translate!("error-is-a-directory-text")
        );
    }

    fn options(args: &str) -> Result<HeadOptions, String> {
        // The unit tests compare messages, not the rest of the failure.
        let combined = "head ".to_owned() + args;
        let args = combined.split_whitespace().map(OsString::from);
        let matches = uu_app()
            .get_matches_from(arg_iterate(args).map_err(|_| String::from("Arg iterate failed"))?);
        HeadOptions::get_from(&matches).map_err(|e| e.message)
    }

    #[test]
    fn test_args_modes() {
        let args = options("-n -10M -vz").unwrap();
        assert_eq!(args.line_ending, LineEnding::Nul);
        assert!(args.verbose);
        assert_eq!(args.mode, Mode::AllButLastLines(10 * 1024 * 1024));
    }

    #[test]
    fn test_gnu_compatibility() {
        let args = options("-n 1 -c 1 -n 5 -c kiB -vqvqv").unwrap(); // spell-checker:disable-line
        assert_eq!(args.mode, Mode::FirstBytes(1024));
        assert!(args.verbose);
        assert_eq!(options("-5").unwrap().mode, Mode::FirstLines(5));
        assert_eq!(options("-2b").unwrap().mode, Mode::FirstBytes(1024));
        assert_eq!(options("-5 -c 1").unwrap().mode, Mode::FirstBytes(1));
    }

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn all_args_test() {
        assert!(options("--silent").unwrap().quiet);
        assert!(options("--quiet").unwrap().quiet);
        assert!(options("-q").unwrap().quiet);
        assert!(options("--verbose").unwrap().verbose);
        assert!(options("-v").unwrap().verbose);
        assert_eq!(
            options("--zero-terminated").unwrap().line_ending,
            LineEnding::Nul
        );
        assert_eq!(options("-z").unwrap().line_ending, LineEnding::Nul);
        assert_eq!(options("--lines 15").unwrap().mode, Mode::FirstLines(15));
        assert_eq!(options("-n 15").unwrap().mode, Mode::FirstLines(15));
        assert_eq!(options("--bytes 15").unwrap().mode, Mode::FirstBytes(15));
        assert_eq!(options("-c 15").unwrap().mode, Mode::FirstBytes(15));
    }

    #[test]
    fn test_options_errors() {
        assert!(options("-n IsThisTheRealLife?").is_err());
        assert!(options("-c IsThisJustFantasy").is_err());
    }

    #[test]
    fn test_options_errors_overridden_counts() {
        // An invalid count errors even when a later -c/-n overrides it.
        assert!(options("-c1-3 -n1").is_err());
        assert!(options("-n1 -c1-3").is_err());
        assert!(options("-nX -c1").is_err());
        assert!(options("-c1 -nX").is_err());
        assert!(options("-c1 -c1-3 -n1").is_err());
        assert!(options("-n1 -nX -c1").is_err());
        assert_eq!(options("-c1 -n2").unwrap().mode, Mode::FirstLines(2));
        assert_eq!(options("-n2 -c1").unwrap().mode, Mode::FirstBytes(1));
    }

    #[test]
    fn test_options_correct_defaults() {
        let matches = uu_app().get_matches();
        let opts = HeadOptions::get_from(&matches).unwrap();

        assert!(!opts.verbose);
        assert!(!opts.quiet);
        assert_eq!(opts.line_ending, LineEnding::Newline);
        assert_eq!(opts.mode, Mode::FirstLines(10));
        assert_eq!(opts.files, vec!(OsString::from("-")));
    }

    fn arg_outputs(src: &str) -> Result<String, ()> {
        let split = src.split_whitespace().map(OsString::from);
        match arg_iterate(split) {
            Ok(args) => {
                let vec = args
                    .map(|s| s.to_str().unwrap().to_owned())
                    .collect::<Vec<_>>();
                Ok(vec.join(" "))
            }
            Err(_) => Err(()),
        }
    }

    #[test]
    fn test_arg_iterate() {
        // test that normal args remain unchanged
        assert_eq!(
            arg_outputs("head -n -5 -zv"),
            Ok("head -n -5 -zv".to_owned())
        );
        // tests that nonsensical args are unchanged
        assert_eq!(
            arg_outputs("head -to_be_or_not_to_be,..."),
            Ok("head -to_be_or_not_to_be,...".to_owned())
        );
        //test that the obsolete syntax is unrolled
        assert_eq!(
            arg_outputs("head -123qvqvqzc"), // spell-checker:disable-line
            Ok("head -q -z -c 123".to_owned())
        );
        //test that bad obsoletes are an error
        assert!(arg_outputs("head -123FooBar").is_err());
        //test overflow
        assert!(arg_outputs("head -100000000000000000000000000000000000000000").is_ok());
        //test that empty args remain unchanged
        assert_eq!(arg_outputs("head"), Ok("head".to_owned()));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn test_arg_iterate_bad_encoding() {
        use std::os::unix::ffi::OsStringExt;
        let invalid = OsString::from_vec(vec![b'\x80', b'\x81']);
        // this arises from a conversion from OsString to &str
        assert!(arg_iterate(vec![OsString::from("head"), invalid].into_iter()).is_ok());
    }

    #[test]
    #[cfg(not(any(target_os = "linux", target_os = "android")))] // missing trait for AsFd
    fn read_early_exit() {
        let mut empty = io::BufReader::new(Cursor::new(Vec::new()));
        assert!(print_n_bytes(&mut empty, 0, &mut io::sink()).is_ok());
        assert!(print_n_lines(&mut empty, 0, b'\n', &mut io::sink()).is_ok());
    }

    #[test]
    fn test_find_nth_line_from_end() {
        // Make sure our input buffer is several multiples of BUF_SIZE in size
        // such that we can be reasonably confident we've exercised all logic paths.
        // Make the contents of the buffer look like...
        // aaaa\n
        // aaaa\n
        // aaaa\n
        // aaaa\n
        // aaaa\n
        // ...
        // This will make it easier to validate the results since each line will have
        // 5 bytes in it.

        let minimum_buffer_size = BUF_SIZE * 4;
        let mut input_buffer = vec![];
        let mut loop_iteration: u64 = 0;
        while input_buffer.len() < minimum_buffer_size {
            for _n in 0..4 {
                input_buffer.push(b'a');
            }
            loop_iteration += 1;
            input_buffer.push(b'\n');
        }

        let lines_in_input_file = loop_iteration;
        let input_length = lines_in_input_file * 5;
        assert_eq!(input_length, input_buffer.len().try_into().unwrap());
        let mut input = Cursor::new(input_buffer);
        // We now have loop_iteration lines in the buffer Now walk backwards through the buffer
        // to confirm everything parses correctly.
        // Use a large step size to prevent the test from taking too long, but don't use a power
        // of 2 in case we miss some corner case.
        let step_size = 511;
        for n in (0..lines_in_input_file).filter(|v| v % step_size == 0) {
            // The 5*n comes from 5-bytes per row.
            assert_eq!(
                find_nth_line_from_end(&mut input, n, b'\n').unwrap(),
                input_length - 5 * n
            );
        }

        // Now confirm that if we query with a value >= lines_in_input_file we get an offset
        // of 0
        assert_eq!(
            find_nth_line_from_end(&mut input, lines_in_input_file, b'\n').unwrap(),
            0
        );
        assert_eq!(
            find_nth_line_from_end(&mut input, lines_in_input_file + 1, b'\n').unwrap(),
            0
        );
        assert_eq!(
            find_nth_line_from_end(&mut input, lines_in_input_file + 1000, b'\n').unwrap(),
            0
        );
    }

    #[test]
    fn test_find_nth_line_from_end_respects_current_position() {
        let mut input = Cursor::new(b"header\nx\ny\n".to_vec());
        input.seek(SeekFrom::Start(7)).unwrap();

        assert_eq!(find_nth_line_from_end(&mut input, 0, b'\n').unwrap(), 4);
        assert_eq!(input.stream_position().unwrap(), 7);
        assert_eq!(find_nth_line_from_end(&mut input, 1, b'\n').unwrap(), 2);
        assert_eq!(input.stream_position().unwrap(), 7);
        assert_eq!(find_nth_line_from_end(&mut input, 2, b'\n').unwrap(), 0);
        assert_eq!(input.stream_position().unwrap(), 7);
    }

    #[test]
    fn test_find_nth_line_from_end_non_terminated() {
        // Validate the find_nth_line_from_end for files that are not terminated with a final
        // newline character.
        let input_file = "a\nb";
        let mut input = Cursor::new(input_file);
        assert_eq!(find_nth_line_from_end(&mut input, 0, b'\n').unwrap(), 3);
        assert_eq!(find_nth_line_from_end(&mut input, 1, b'\n').unwrap(), 2);
    }

    #[test]
    fn test_find_nth_line_from_end_empty() {
        // Validate the find_nth_line_from_end for files that are empty.
        let input_file = "";
        let mut input = Cursor::new(input_file);
        assert_eq!(find_nth_line_from_end(&mut input, 0, b'\n').unwrap(), 0);
        assert_eq!(find_nth_line_from_end(&mut input, 1, b'\n').unwrap(), 0);
    }
}
