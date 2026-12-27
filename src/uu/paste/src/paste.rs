// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use clap::{Arg, ArgAction, Command};
use std::cell::{OnceCell, RefCell};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, StdoutLock, Write, stdout};
use std::iter::Cycle;
use std::path::Path;
use std::rc::Rc;
use std::slice::Iter;
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError};
use uucore::format_usage;
use uucore::i18n::charmap::mb_char_len;
use uucore::line_ending::LineEnding;
use uucore::show;
use uucore::translate;

// Unlike `std::io::Stdin`, this does not read EBADF as end of file.
#[cfg(not(windows))]
type StdinReader = BufReader<uucore::io::StdinRaw>;
#[cfg(windows)]
type StdinReader = std::io::StdinLock<'static>;

mod options {
    pub const DELIMITER: &str = "delimiters";
    pub const SERIAL: &str = "serial";
    pub const FILE: &str = "file";
    pub const ZERO_TERMINATED: &str = "zero-terminated";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let serial = matches.get_flag(options::SERIAL);
    let delimiters = matches.get_one::<OsString>(options::DELIMITER).unwrap();
    let files = matches
        .get_many::<OsString>(options::FILE)
        .unwrap()
        .cloned()
        .collect();
    let line_ending = LineEnding::from_zero_flag(matches.get_flag(options::ZERO_TERMINATED));

    paste(files, serial, delimiters, line_ending)
}

pub fn uu_app() -> Command {
    Command::new("paste")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("paste"))
        .about(translate!("paste-about"))
        .override_usage(format_usage(&translate!("paste-usage")))
        .infer_long_args(true)
        // GNU lets a later -d override an earlier one.
        .args_override_self(true)
        .arg(
            Arg::new(options::SERIAL)
                .long(options::SERIAL)
                .short('s')
                .help(translate!("paste-help-serial"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::DELIMITER)
                .long(options::DELIMITER)
                .short('d')
                .help(translate!("paste-help-delimiter"))
                .value_name("LIST")
                .default_value("\t")
                .hide_default_value(true)
                .allow_hyphen_values(true)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::FILE)
                .value_name("FILE")
                .action(ArgAction::Append)
                .default_value("-")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::ZERO_TERMINATED)
                .long(options::ZERO_TERMINATED)
                .short('z')
                .help(translate!("paste-help-zero-terminated"))
                .action(ArgAction::SetTrue),
        )
}

#[allow(clippy::cognitive_complexity)]
fn paste(
    filenames: Vec<OsString>,
    serial: bool,
    delimiters: &OsString,
    line_ending: LineEnding,
) -> UResult<()> {
    let unescaped_and_encoded_delimiters = parse_delimiters(delimiters)?;

    let stdin_once_cell = OnceCell::<Rc<RefCell<StdinReader>>>::new();

    let line_ending_byte = u8::from(line_ending);
    let mut stdout = stdout().lock();

    if serial {
        return paste_serial(
            filenames,
            &unescaped_and_encoded_delimiters,
            line_ending_byte,
            &stdin_once_cell,
            &mut stdout,
        );
    }

    let mut input_source_vec = Vec::with_capacity(filenames.len());
    // GNU checks this only when it merges stdin with files, once these are open.
    #[cfg(all(unix, not(target_os = "fuchsia")))]
    let is_merged_stdin_closed = filenames.iter().any(|filename| filename == "-")
        && filenames.iter().any(|filename| filename != "-")
        && uucore::signals::stdin_was_closed();

    for filename in filenames {
        input_source_vec.push(InputSource::open(filename, &stdin_once_cell)?);
    }

    #[cfg(all(unix, not(target_os = "fuchsia")))]
    if is_merged_stdin_closed {
        return Err(USimpleError::new(1, translate!("paste-error-stdin-closed")));
    }

    let input_source_vec_len = input_source_vec.len();

    if input_source_vec_len == 1 {
        // With a single input source (no -s), `paste` output is identical to input,
        // except that a missing final line ending must be added.
        // Stream directly to avoid unbounded line buffering on inputs like /dev/zero.
        return write_single_input_source(
            &mut stdout,
            input_source_vec
                .pop()
                .expect("input_source_vec_len was checked to be exactly one"),
            line_ending_byte,
        );
    }

    let line_ending_byte_array_ref = &[line_ending_byte];

    let mut delimiter_state = DelimiterState::new(&unescaped_and_encoded_delimiters);

    let mut output = Vec::new();

    let mut eof = vec![false; input_source_vec_len];

    loop {
        output.clear();

        let mut eof_count = 0;

        for (i, input_source) in input_source_vec.iter_mut().enumerate() {
            if eof[i] {
                eof_count += 1;
            } else {
                match input_source.read_until(line_ending_byte, &mut output)? {
                    0 => {
                        eof[i] = true;
                        eof_count += 1;
                    }
                    read => {
                        remove_trailing_line_ending_byte(line_ending_byte, read, &mut output);
                    }
                }
            }

            delimiter_state.write_delimiter(&mut output);
        }

        if eof_count == input_source_vec_len {
            break;
        }

        delimiter_state.remove_trailing_delimiter(&mut output);

        stdout.write_all(&output)?;
        stdout.write_all(line_ending_byte_array_ref)?;

        // Quote:
        //     When the -s option is not specified:
        //     [...]
        //     The delimiter shall be reset to the first element of list after each file operand is processed.
        // https://pubs.opengroup.org/onlinepubs/9799919799/utilities/paste.html
        delimiter_state.reset_to_first_delimiter();
    }

    Ok(())
}

/// Serial mode (`-s`): open, paste and close one file at a time, so a file
/// that fails is reported without stopping the ones after it.
fn paste_serial(
    filenames: Vec<OsString>,
    unescaped_and_encoded_delimiters: &[Box<[u8]>],
    line_ending_byte: u8,
    stdin_once_cell: &OnceCell<Rc<RefCell<StdinReader>>>,
    stdout: &mut StdoutLock<'_>,
) -> UResult<()> {
    let mut delimiter_state = DelimiterState::new(unescaped_and_encoded_delimiters);
    let mut output = Vec::new();
    let mut stdout = BufWriter::new(stdout);

    for filename in filenames {
        let mut input_source = match InputSource::open(filename, stdin_once_cell) {
            Ok(input_source) => input_source,
            Err(err) => {
                show!(err);
                continue;
            }
        };

        output.clear();

        loop {
            match input_source.read_until(line_ending_byte, &mut output) {
                Ok(0) => break,
                Ok(read) => {
                    remove_trailing_line_ending_byte(line_ending_byte, read, &mut output);
                    stdout.write_all(&output)?;
                    output.clear();
                    // The next line is read in after this delimiter; after the last line,
                    // the delimiter is never written.
                    delimiter_state.write_delimiter(&mut output);
                }
                Err(err) => {
                    show!(err);
                    break;
                }
            }
        }

        stdout.write_all(&[line_ending_byte])?;

        // In serial mode each input file is concatenated onto its own
        // output line, so the delimiter list has to restart from its first
        // element for the next file rather than carrying the cycle over.
        delimiter_state.reset_to_first_delimiter();
    }

    stdout.flush()?;

    Ok(())
}

fn write_single_input_source(
    writer: &mut impl Write,
    mut input_source: InputSource,
    line_ending_byte: u8,
) -> UResult<()> {
    let mut buffer = [0_u8; 8 * 1024];
    let mut has_data = false;
    let mut last_byte = line_ending_byte;

    while let bytes_read @ 1.. = input_source.read(&mut buffer)? {
        has_data = true;
        last_byte = buffer[bytes_read - 1];

        writer.write_all(&buffer[..bytes_read])?;
    }

    if has_data && last_byte != line_ending_byte {
        writer.write_all(&[line_ending_byte])?;
    }

    Ok(())
}

fn parse_delimiters(delimiters: &OsString) -> UResult<Box<[Box<[u8]>]>> {
    let bytes = uucore::os_str_as_bytes(delimiters)?;
    let mut vec = Vec::<Box<[u8]>>::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return Err(USimpleError::new(
                    1,
                    translate!("paste-error-delimiter-unescaped-backslash", "delimiters" => delimiters.to_string_lossy()),
                ));
            }
            match bytes[i] {
                b'0' => vec.push(Box::new([])),
                b'\\' => vec.push(Box::new(*b"\\")),
                b'n' => vec.push(Box::new(*b"\n")),
                b't' => vec.push(Box::new(*b"\t")),
                b'b' => vec.push(Box::new(*b"\x08")),
                b'f' => vec.push(Box::new(*b"\x0C")),
                b'r' => vec.push(Box::new(*b"\r")),
                b'v' => vec.push(Box::new(*b"\x0B")),
                _ => {
                    // Unknown escape: strip backslash, use the following character(s)
                    let remaining = &bytes[i..];
                    let len = mb_char_len(remaining);
                    vec.push(Box::from(&bytes[i..i + len]));
                    i += len;
                    continue;
                }
            }
            i += 1;
        } else {
            let remaining = &bytes[i..];
            let len = mb_char_len(remaining);
            vec.push(Box::from(&bytes[i..i + len]));
            i += len;
        }
    }

    Ok(vec.into_boxed_slice())
}

fn remove_trailing_line_ending_byte(line_ending_byte: u8, read: usize, output: &mut Vec<u8>) {
    if output.pop_if(|byte| *byte == line_ending_byte).is_none() {
        return;
    }

    if cfg!(windows) && line_ending_byte == b'\n' && read > 1 {
        let _ = output.pop_if(|byte| *byte == b'\r');
    }
}

enum DelimiterState<'a> {
    NoDelimiters,
    OneDelimiter(&'a [u8]),
    MultipleDelimiters {
        current_delimiter: &'a [u8],
        delimiters: &'a [Box<[u8]>],
        delimiters_iterator: Cycle<Iter<'a, Box<[u8]>>>,
    },
}

impl<'a> DelimiterState<'a> {
    fn new(unescaped_and_encoded_delimiters: &'a [Box<[u8]>]) -> Self {
        match unescaped_and_encoded_delimiters {
            [] => DelimiterState::NoDelimiters,
            [only_delimiter] => {
                // -d '\0' is equivalent to -d ''
                if only_delimiter.is_empty() {
                    DelimiterState::NoDelimiters
                } else {
                    DelimiterState::OneDelimiter(only_delimiter)
                }
            }
            [first_delimiter, ..] => DelimiterState::MultipleDelimiters {
                current_delimiter: first_delimiter,
                delimiters: unescaped_and_encoded_delimiters,
                delimiters_iterator: unescaped_and_encoded_delimiters.iter().cycle(),
            },
        }
    }

    /// This should only be used to return to the start of the delimiter list after a file has been processed.
    /// This is a no-op unless there are multiple delimiters.
    fn reset_to_first_delimiter(&mut self) {
        if let DelimiterState::MultipleDelimiters {
            delimiters_iterator,
            delimiters,
            ..
        } = self
        {
            *delimiters_iterator = delimiters.iter().cycle();
        }
    }

    /// Remove the trailing delimiter.
    /// If there are no delimiters, this is a no-op.
    fn remove_trailing_delimiter(&mut self, output: &mut Vec<u8>) {
        let delimiter_length = match self {
            DelimiterState::OneDelimiter(only_delimiter) => only_delimiter.len(),
            DelimiterState::MultipleDelimiters {
                current_delimiter, ..
            } => current_delimiter.len(),
            DelimiterState::NoDelimiters => {
                return;
            }
        };

        // `delimiter_length` will be zero if the current delimiter is a "\0" delimiter
        if delimiter_length > 0 {
            let output_len = output.len();

            if let Some(output_without_delimiter_length) = output_len.checked_sub(delimiter_length)
            {
                output.truncate(output_without_delimiter_length);
            } else {
                // This branch is NOT unreachable, must be skipped
                // `output` should be empty in this case
                assert_eq!(output_len, 0);
            }
        }
    }

    /// Append the current delimiter to `output`.
    /// If there are no delimiters, this is a no-op.
    fn write_delimiter(&mut self, output: &mut Vec<u8>) {
        match self {
            DelimiterState::OneDelimiter(only_delimiter) => {
                output.extend_from_slice(only_delimiter);
            }
            DelimiterState::MultipleDelimiters {
                current_delimiter,
                delimiters_iterator,
                ..
            } => {
                // Unwrap because `delimiters_iterator` is a cycle iter and was created from a non-empty slice
                let bo = delimiters_iterator.next().unwrap();

                output.extend_from_slice(bo);

                *current_delimiter = bo;
            }
            DelimiterState::NoDelimiters => {}
        }
    }
}

fn new_stdin_reader() -> StdinReader {
    #[cfg(not(windows))]
    return BufReader::new(uucore::io::StdinRaw::new());
    #[cfg(windows)]
    return std::io::stdin().lock();
}

enum InputSource {
    /// An opened file and the name it was given as, for error messages.
    File(BufReader<File>, OsString),
    StandardInput(Rc<RefCell<StdinReader>>),
}

impl InputSource {
    fn open(
        filename: OsString,
        stdin_once_cell: &OnceCell<Rc<RefCell<StdinReader>>>,
    ) -> UResult<Self> {
        if filename == "-" {
            return Ok(Self::StandardInput(
                stdin_once_cell
                    .get_or_init(|| Rc::new(RefCell::new(new_stdin_reader())))
                    .clone(),
            ));
        }

        let path = Path::new(&filename);
        let file = File::open(path).map_err_context(|| path.maybe_quote().to_string())?;
        Ok(Self::File(BufReader::new(file), filename))
    }

    fn read(&mut self, buf: &mut [u8]) -> UResult<usize> {
        let us = match self {
            Self::File(bu, name) => bu
                .read(buf)
                .map_err_context(|| name.maybe_quote().to_string())?,
            Self::StandardInput(rc) => rc
                .try_borrow_mut()
                .map_err(|bo| {
                    USimpleError::new(1, translate!("paste-error-stdin-borrow", "error" => bo))
                })?
                .read(buf)
                .map_err_context(|| "-".to_string())?,
        };

        Ok(us)
    }

    fn read_until(&mut self, byte: u8, buf: &mut Vec<u8>) -> UResult<usize> {
        let us = match self {
            Self::File(bu, name) => bu
                .read_until(byte, buf)
                .map_err_context(|| name.maybe_quote().to_string())?,
            Self::StandardInput(rc) => rc
                .try_borrow_mut()
                .map_err(|bo| {
                    USimpleError::new(1, translate!("paste-error-stdin-borrow", "error" => bo))
                })?
                .read_until(byte, buf)
                .map_err_context(|| "-".to_string())?,
        };

        Ok(us)
    }
}
