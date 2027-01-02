// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (clap) dont
// spell-checker:ignore (ToDO) formatteriteminfo inputdecoder inputoffset nrofbytes partialreader odfunc multifile exitcode
// spell-checker:ignore Anone bfloat

mod byteorder_io;
mod formatter_item_info;
mod input_decoder;
mod input_offset;
mod multifile_reader;
mod output_info;
mod parse_formats;
mod parse_inputs;
mod parse_nrofbytes;
mod partial_reader;
mod peek_reader;
mod prn_char;
mod prn_float;
mod prn_int;

use std::cmp;
use std::io::{BufReader, BufWriter, IsTerminal, Read, Write};

use crate::byteorder_io::ByteOrder;
use crate::formatter_item_info::FormatWriter;
use crate::input_decoder::{InputDecoder, MemoryDecoder};
use crate::input_offset::{InputOffset, Radix, checked_offset_add};
use crate::multifile_reader::{HasError, InputSource, MultifileReader};
use crate::output_info::OutputInfo;
use crate::parse_formats::{ParsedFormatterItemInfo, parse_format_flags};
use crate::parse_inputs::{CommandLineInputs, parse_inputs};
use crate::parse_nrofbytes::{parse_number_of_bytes, parse_width};
use crate::partial_reader::PartialReader;
use crate::peek_reader::{PeekRead, PeekReader};
use crate::prn_char::format_ascii_dump;
use crate::prn_int::FORMAT_ITEM_OCT16;
use clap::ArgAction;
use clap::{Arg, ArgMatches, Command, parser::ValueSource};
use std::ffi::OsString;
use uucore::diagnostics::OptionValue;
use uucore::display::Quotable;
use uucore::error::{UResult, USimpleError};
use uucore::quoting_style::locale_aware_c_single_escape;
use uucore::translate;

use uucore::parser::parse_size::ParseSizeError;
use uucore::parser::shortcut_value_parser::ShortcutValueParser;
use uucore::{format_usage, show_error, show_warning};

const PEEK_BUFFER_SIZE: usize = 4; // utf-8 can be 4 bytes
const OUTPUT_BUFFER_SIZE: usize = 32 * 1024;
const DEFAULT_MISSING_WIDTH: &str = "32";
const DEFAULT_MISSING_STRING_LENGTH: &str = "3";

pub(crate) mod options {
    pub const HELP: &str = "help";
    pub const ADDRESS_RADIX: &str = "address-radix";
    pub const SKIP_BYTES: &str = "skip-bytes";
    pub const READ_BYTES: &str = "read-bytes";
    pub const ENDIAN: &str = "endian";
    pub const STRINGS: &str = "strings";
    pub const FORMAT: &str = "format";
    pub const OUTPUT_DUPLICATES: &str = "output-duplicates";
    pub const TRADITIONAL: &str = "traditional";
    pub const WIDTH: &str = "width";
    pub const FILENAME: &str = "FILENAME";
}

struct OdOptions {
    byte_order: ByteOrder,
    skip_bytes: u64,
    read_bytes: Option<u64>,
    label: Option<u64>,
    input_strings: Vec<OsString>,
    formats: Vec<ParsedFormatterItemInfo>,
    line_bytes: usize,
    output_duplicates: bool,
    radix: Radix,
    string_min_length: Option<usize>,
}

/// Helper function to parse bytes with error handling
fn parse_bytes_option(
    matches: &ArgMatches,
    args: &[String],
    diag_args: Option<&[OsString]>,
    option_name: &'static str,
    short: char,
) -> UResult<Option<u64>> {
    let Some(s) = matches.get_one::<String>(option_name) else {
        return Ok(None);
    };
    // These values are signed, so anything above i64::MAX is too large.
    parse_number_of_bytes(s)
        .and_then(|n| {
            if n > i64::MAX as u64 {
                Err(ParseSizeError::SizeTooBig(s.clone()))
            } else {
                Ok(n)
            }
        })
        .map(Some)
        .map_err(|e| {
            let message =
                format_error_message(&e, s, &option_display_name(args, option_name, short));
            let option = OptionValue::with_names(s, Some(short), Some(option_name));
            e.size_value_error(
                diag_args,
                &option,
                0,
                &message,
                USimpleError::new(1, message.clone()),
            )
        })
}

impl OdOptions {
    fn new(matches: &ArgMatches, args: &[String], diag_args: Option<&[OsString]>) -> UResult<Self> {
        let byte_order = if let Some(s) = matches.get_one::<String>(options::ENDIAN) {
            match s.as_str() {
                "little" => ByteOrder::Little,
                "big" => ByteOrder::Big,
                _ => {
                    return Err(USimpleError::new(
                        1,
                        translate!("od-error-invalid-endian", "endian" => s),
                    ));
                }
            }
        } else {
            ByteOrder::Native
        };

        let mut skip_bytes =
            parse_bytes_option(matches, args, diag_args, options::SKIP_BYTES, 'j')?.unwrap_or(0);

        let mut label: Option<u64> = None;

        let parsed_input = parse_inputs(matches).map_err(|e| USimpleError::new(1, e))?;
        let input_strings = match parsed_input {
            CommandLineInputs::FileNames(v) => v,
            CommandLineInputs::FileAndOffset((f, s, l)) => {
                skip_bytes = s;
                label = l;
                vec![f]
            }
        };

        let mut formats = parse_format_flags(args).map_err(|e| USimpleError::new(1, e))?;
        let has_type_option = !formats.is_empty();
        if formats.is_empty() {
            formats.push(ParsedFormatterItemInfo::new(FORMAT_ITEM_OCT16, false)); // 2 byte octal is the default
        }

        let mut line_bytes = if let (Some(s), Some(ValueSource::CommandLine)) = (
            matches.get_one::<String>(options::WIDTH),
            matches.value_source(options::WIDTH),
        ) {
            let width_display = option_display_name(args, options::WIDTH, 'w');
            let parsed = parse_width(s).map_err(|e| {
                let message = format_error_message(&e, s, &width_display);
                e.size_value_error(
                    diag_args,
                    &OptionValue::new(s, 'w', options::WIDTH),
                    0,
                    &message,
                    USimpleError::new(1, message.clone()),
                )
            })?;
            if parsed == 0 {
                return Err(USimpleError::new(
                    1,
                    translate!(
                        "od-error-invalid-argument",
                        "option" => width_display,
                        "value" => s.quote()
                    ),
                ));
            }
            // The width is signed too, so anything above isize::MAX is too large.
            isize::try_from(parsed)
                .map_err(|_| {
                    USimpleError::new(
                        1,
                        translate!(
                            "od-error-argument-too-large",
                            "option" => width_display.clone(),
                            "value" => s.quote()
                        ),
                    )
                })?
                .unsigned_abs()
        } else {
            16
        };

        let min_bytes = formats.iter().fold(1, |max, next| {
            cmp::max(max, next.formatter_item_info.byte_size)
        });
        if line_bytes == 0 || line_bytes % min_bytes != 0 {
            show_warning!(
                "{}",
                translate!("od-error-invalid-width", "width" => line_bytes, "min" => min_bytes)
            );
            line_bytes = min_bytes;
        }

        let output_duplicates = matches.get_flag(options::OUTPUT_DUPLICATES);

        let read_bytes = parse_bytes_option(matches, args, diag_args, options::READ_BYTES, 'N')?;

        let strings = parse_bytes_option(matches, args, diag_args, options::STRINGS, 'S')?;
        if strings.is_some() && has_type_option {
            return Err(USimpleError::new(
                1,
                translate!("od-error-no-type-with-strings"),
            ));
        }

        let string_min_length = match strings {
            None => None,
            Some(n) => Some(usize::try_from(n).map_err(|_| {
                USimpleError::new(
                    1,
                    translate!("od-error-argument-too-large", "option" => "-S", "value" => n.to_string()),
                )
            })?),
        };

        let radix = match matches.get_one::<String>(options::ADDRESS_RADIX) {
            None => Radix::Octal,
            Some(s) => {
                // Other implementations of od only check the first character of this argument's value.
                // This means executing `od -Anone` is equivalent to executing `od -An`.
                // Existing users of od rely on this behavior:
                // https://github.com/landley/toybox/blob/d50372cad35d5dd12e6391c3c7c901a96122dc67/scripts/make.sh#L239
                // https://github.com/google/jsonnet/blob/913281d203578bb394995bacc792f2576371e06c/Makefile#L212
                let st = s.as_bytes();
                if let Some(u) = st.first() {
                    match *u {
                        b'o' => Radix::Octal,
                        b'd' => Radix::Decimal,
                        b'x' => Radix::Hexadecimal,
                        b'n' => Radix::NoPrefix,
                        _ => {
                            return Err(USimpleError::new(
                                1,
                                translate!("od-error-radix-invalid", "radix" => s.chars().next().unwrap_or_default()),
                            ));
                        }
                    }
                } else {
                    // Return an error instead of panicking when `od -A ''` is executed.
                    return Err(USimpleError::new(1, translate!("od-error-radix-empty")));
                }
            }
        };

        Ok(Self {
            byte_order,
            skip_bytes,
            read_bytes,
            label,
            input_strings,
            formats,
            line_bytes,
            output_duplicates,
            radix,
            string_min_length,
        })
    }
}

/// parses and validates command line parameters, prepares data structures,
/// opens the input and calls `odfunc` to process the input.
#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let mut raw_args: Vec<OsString> = args.collect();
    // Keep a text view for option scanning, but parse filenames from the raw arguments.
    let args: Vec<String> = raw_args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();

    // Keep the original arguments for diagnostics before attaching optional values.
    let diag_args = uucore::diagnostics::capture(&raw_args);
    let clap_opts = uu_app();
    attach_optional_values(&mut raw_args, &clap_opts);
    let clap_matches = uucore::clap_localization::handle_clap_result(clap_opts, raw_args)?;
    let od_options = OdOptions::new(&clap_matches, &args, diag_args.as_deref())?;
    let stdout = std::io::stdout().lock();
    // Without a buffer of our own, stdout stays line buffered: wanted on a terminal,
    // and with -S to keep the strings and the input errors in order.
    let buffer_size = if stdout.is_terminal() || od_options.string_min_length.is_some() {
        0
    } else {
        OUTPUT_BUFFER_SIZE
    };
    let mut out = BufWriter::with_capacity(buffer_size, stdout);

    // Check if we're in strings mode
    let result = if let Some(min_length) = od_options.string_min_length {
        extract_strings_from_input(
            &od_options.input_strings,
            od_options.skip_bytes,
            od_options.read_bytes,
            min_length,
            od_options.radix,
            &mut out,
        )
    } else {
        let buffer_len = od_options.line_bytes.checked_add(PEEK_BUFFER_SIZE);
        if buffer_len.is_none_or(|len| Vec::<u8>::new().try_reserve_exact(len).is_err()) {
            return Err(USimpleError::new(
                1,
                translate!("od-error-width-too-large", "width" => od_options.line_bytes.to_string()),
            ));
        }
        let mut input_offset =
            InputOffset::new(od_options.radix, od_options.skip_bytes, od_options.label);

        let mut input = open_input_peek_reader(
            &od_options.input_strings,
            od_options.skip_bytes,
            od_options.read_bytes,
        )?;
        let mut input_decoder = InputDecoder::new(
            &mut input,
            od_options.line_bytes,
            PEEK_BUFFER_SIZE,
            od_options.byte_order,
        );

        let output_info = OutputInfo::new(
            od_options.line_bytes,
            &od_options.formats[..],
            od_options.output_duplicates,
        );

        odfunc(
            &mut input_offset,
            &mut input_decoder,
            &output_info,
            &mut out,
        )
    };
    out.flush()?;
    result
}

/// Resolve a bare long option or the value-taking flag at the end of a short cluster.
fn bare_option<'a>(command: &'a Command, token: &str) -> Option<&'a Arg> {
    if let Some(name) = token.strip_prefix("--") {
        fn names(arg: &Arg) -> impl Iterator<Item = &str> {
            arg.get_long()
                .into_iter()
                .chain(arg.get_all_aliases().into_iter().flatten())
        }

        // Clap prefers an exact spelling over any other options sharing its prefix.
        if let Some(exact) = command
            .get_arguments()
            .find(|arg| names(arg).any(|long| long == name))
        {
            return Some(exact);
        }
        let mut candidates = command
            .get_arguments()
            .filter(|arg| names(arg).any(|long| long.starts_with(name)));
        return candidates.next().filter(|_| candidates.next().is_none());
    }

    let mut flags = token.strip_prefix('-')?.chars();
    while let Some(flag) = flags.next() {
        let arg = command.get_arguments().find(|arg| {
            arg.get_short() == Some(flag)
                || arg
                    .get_all_short_aliases()
                    .unwrap_or_default()
                    .contains(&flag)
        })?;
        if arg.get_action().takes_values() {
            return flags.as_str().is_empty().then_some(arg);
        }
    }
    None
}

fn attach_optional_values(args: &mut [OsString], command: &Command) {
    let mut args = args.iter_mut().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        let Some(token) = arg.to_str() else { continue };
        let Some(option) = bare_option(command, token) else {
            continue;
        };
        if option.is_allow_hyphen_values_set() {
            // -j and -N consume the next token even if it looks like an option.
            args.next();
            continue;
        }
        let default = match option.get_id().as_str() {
            options::WIDTH => DEFAULT_MISSING_WIDTH,
            options::STRINGS if token.starts_with("--") => DEFAULT_MISSING_STRING_LENGTH,
            _ => continue,
        };
        arg.push("=");
        arg.push(default);
    }
}

pub fn uu_app() -> Command {
    Command::new("od")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("od"))
        .about(translate!("od-about"))
        .override_usage(format_usage(&translate!("od-usage")))
        .after_help(translate!("od-after-help"))
        .dont_delimit_trailing_values(true)
        .infer_long_args(true)
        .args_override_self(true)
        .disable_help_flag(true)
        .arg(
            Arg::new(options::HELP)
                .long(options::HELP)
                .help(translate!("od-help-help"))
                .action(ArgAction::Help),
        )
        .arg(
            Arg::new(options::ADDRESS_RADIX)
                .short('A')
                .long(options::ADDRESS_RADIX)
                .help(translate!("od-help-address-radix"))
                .value_name("RADIX"),
        )
        .arg(
            Arg::new(options::SKIP_BYTES)
                .short('j')
                .long(options::SKIP_BYTES)
                .help(translate!("od-help-skip-bytes"))
                .value_name("BYTES")
                .allow_hyphen_values(true),
        )
        .arg(
            Arg::new(options::READ_BYTES)
                .short('N')
                .long(options::READ_BYTES)
                .help(translate!("od-help-read-bytes"))
                .value_name("BYTES")
                .allow_hyphen_values(true),
        )
        .arg(
            Arg::new(options::ENDIAN)
                .long(options::ENDIAN)
                .help(translate!("od-help-endian"))
                .value_parser(ShortcutValueParser::new(["big", "little"]))
                .value_name("big|little"),
        )
        .arg(
            Arg::new(options::STRINGS)
                .short('S')
                .long(options::STRINGS)
                .help(translate!("od-help-strings"))
                .num_args(1)
                .value_name("BYTES"),
        )
        .arg(
            Arg::new("a")
                .short('a')
                .help(translate!("od-help-a"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("b")
                .short('b')
                .help(translate!("od-help-b"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("c")
                .short('c')
                .help(translate!("od-help-c"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("d")
                .short('d')
                .help(translate!("od-help-d"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("D")
                .short('D')
                .help(translate!("od-help-d4"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            // undocumented alias `B` because it is implemented in GNU for compatibility with other
            // coreutils e.g. https://man.netbsd.org/od.1
            Arg::new("o")
                .short('o')
                .short_alias('B')
                .help(translate!("od-help-o"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("I")
                .short('I')
                .help(translate!("od-help-capital-i"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("L")
                .short('L')
                .help(translate!("od-help-capital-l"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("i")
                .short('i')
                .help(translate!("od-help-i"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("l")
                .short('l')
                .help(translate!("od-help-l"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("x")
                .short('x')
                .help(translate!("od-help-x"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("h")
                .short('h')
                .help(translate!("od-help-h"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("O")
                .short('O')
                .help(translate!("od-help-capital-o"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("s")
                .short('s')
                .help(translate!("od-help-s"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("X")
                .short('X')
                .help(translate!("od-help-capital-x"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("H")
                .short('H')
                .help(translate!("od-help-capital-h"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("e")
                .short('e')
                .help(translate!("od-help-e"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("f")
                .short('f')
                .help(translate!("od-help-f"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("F")
                .short('F')
                .help(translate!("od-help-capital-f"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FORMAT)
                .short('t')
                .long("format")
                .help(translate!("od-help-format"))
                .action(ArgAction::Append)
                .num_args(1)
                .value_name("TYPE"),
        )
        .arg(
            Arg::new(options::OUTPUT_DUPLICATES)
                .short('v')
                .long(options::OUTPUT_DUPLICATES)
                .help(translate!("od-help-output-duplicates"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::WIDTH)
                .short('w')
                .long(options::WIDTH)
                .help(translate!("od-help-width"))
                .default_missing_value(DEFAULT_MISSING_WIDTH)
                .value_name("BYTES")
                .num_args(..=1),
        )
        .arg(
            Arg::new(options::TRADITIONAL)
                .long(options::TRADITIONAL)
                .help(translate!("od-help-traditional"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FILENAME)
                .value_parser(clap::builder::OsStringValueParser::new())
                .hide(true)
                .action(ArgAction::Append)
                .value_hint(clap::ValueHint::FilePath),
        )
}

/// Loops through the input line by line, calling `write_bytes` to take care of the output.
fn odfunc<I, W>(
    input_offset: &mut InputOffset,
    input_decoder: &mut InputDecoder<I>,
    output_info: &OutputInfo,
    writer: &mut W,
) -> UResult<()>
where
    I: PeekRead + HasError,
    W: Write,
{
    let mut duplicate_line = false;
    let mut previous_bytes: Vec<u8> = Vec::new();
    let line_bytes = output_info.byte_size_line;

    loop {
        // print each line data (or multi-format raster of several lines describing the same data).

        match input_decoder.peek_read() {
            Ok(mut memory_decoder) => {
                let length = memory_decoder.length();

                if length == 0 {
                    // After a read error, print the final offset only when
                    // some input was already consumed; otherwise stay silent
                    // (e.g. `od directory` or `od missing`).
                    if !input_decoder.has_error() || !input_offset.is_at_start() {
                        input_offset.write_final_offset(writer)?;
                    }
                    break;
                }

                // not enough byte for a whole element, this should only happen on the last line.
                if length != line_bytes {
                    // set zero bytes in the part of the buffer that will be used, but is not filled.
                    let mut max_used = length + output_info.byte_size_block;
                    if max_used > line_bytes {
                        max_used = line_bytes;
                    }

                    memory_decoder.zero_out_buffer(length, max_used);
                }

                if !output_info.output_duplicates
                    && length == line_bytes
                    && memory_decoder.get_buffer(0) == &previous_bytes[..]
                {
                    if !duplicate_line {
                        duplicate_line = true;
                        writeln!(writer, "*")?;
                    }
                } else {
                    duplicate_line = false;
                    if length == line_bytes {
                        // save a copy of the input unless it is the last line
                        memory_decoder.clone_buffer(&mut previous_bytes);
                    }

                    write_bytes(
                        writer,
                        &input_offset.format_byte_offset(),
                        &memory_decoder,
                        output_info,
                    )?;
                }

                input_offset.increase_position(length as u64)?;
            }
            Err(e) => {
                show_error!("{e}");
                input_offset.write_final_offset(writer)?;
                return Err(1.into());
            }
        }
    }

    if input_decoder.has_error() {
        Err(1.into())
    } else {
        Ok(())
    }
}

/// Extract and display printable strings from input (od -S option)
fn extract_strings_from_input(
    input_strings: &[OsString],
    skip_bytes: u64,
    read_bytes: Option<u64>,
    min_length: usize,
    radix: Radix,
    writer: &mut impl Write,
) -> UResult<()> {
    let inputs = map_input_strings(input_strings);
    let mut mf = MultifileReader::new(inputs);

    // Skipping past the end of the input is an error, as without -S.
    mf.skip(skip_bytes)
        .map_err(|e| USimpleError::new(1, e.to_string()))?;

    // Helper function to format and print a string
    let mut print_string = |offset: u64, string: &[u8]| -> std::io::Result<()> {
        let string_content = String::from_utf8_lossy(string);
        if radix == Radix::NoPrefix {
            writeln!(writer, "{string_content}")
        } else {
            // Same offset format as the normal dump
            let offset = InputOffset::new(radix, offset, None);
            writeln!(writer, "{offset} {string_content}")
        }
    };

    let mut current_string = Vec::new();
    let mut string_start_offset = skip_bytes;
    let mut current_offset = skip_bytes;
    let mut bytes_read = 0u64;
    let mut buf = [0u8; 1];

    loop {
        // Check if we've reached the read_bytes limit
        if read_bytes.is_some_and(|l| bytes_read >= l) {
            // Special case: when -N limit is reached with a pending string
            // that meets min_length, output it even without null terminator
            if !current_string.is_empty() && current_string.len() >= min_length {
                print_string(string_start_offset, &current_string)?;
            }
            break;
        }

        // Read one byte at a time
        match mf.read(&mut buf) {
            Ok(0) => break, // EOF
            Ok(_) => {
                bytes_read += 1;
                let byte = buf[0];

                // Check if it's a printable character (including space)
                if (0x20..=0x7E).contains(&byte) {
                    if current_string.is_empty() {
                        string_start_offset = current_offset;
                    }
                    current_string.push(byte);
                } else {
                    // Either null terminator or non-printable character
                    if byte == 0 && current_string.len() >= min_length {
                        // Null terminator found with valid string
                        let offset = if current_string.is_empty() {
                            current_offset
                        } else {
                            string_start_offset
                        };
                        print_string(offset, &current_string)?;
                    }
                    current_string.clear();
                }

                current_offset = checked_offset_add(current_offset, 1)?;
            }
            Err(e) => {
                // Note: GNU od does not output unterminated strings at EOF
                // Strings must be null-terminated to be output
                if mf.has_error() {
                    show_error!("{e}");
                    return Err(1.into());
                }
                break;
            }
        }
    }

    // GNU od doesn't output an offset when strings mode finds no valid strings
    // This includes cases with only unterminated or too-short strings

    if mf.has_error() {
        Err(1.into())
    } else {
        Ok(())
    }
}

/// Writes `n` spaces to `writer` without allocating a string for them.
///
/// The padding in front of an ascii dump grows with `-w`, which accepts huge
/// values, so it has to be written in chunks rather than materialized.
fn write_spaces(writer: &mut impl Write, n: usize) -> std::io::Result<()> {
    const SPACES: [u8; 512] = [b' '; 512];

    let mut remaining = n;
    while remaining != 0 {
        let chunk = cmp::min(remaining, SPACES.len());
        writer.write_all(&SPACES[..chunk])?;
        remaining -= chunk;
    }
    Ok(())
}

/// Writes `s` to `writer`, adding its width in characters to `line_width`.
fn write_field(writer: &mut impl Write, s: &str, line_width: &mut usize) -> std::io::Result<()> {
    writer.write_all(s.as_bytes())?;
    *line_width += s.chars().count();
    Ok(())
}

/// Outputs a single line of input, into one or more lines human readable output.
fn write_bytes(
    writer: &mut impl Write,
    prefix: &str,
    input_decoder: &MemoryDecoder,
    output_info: &OutputInfo,
) -> std::io::Result<()> {
    let mut first = true; // First line of a multi-format raster.
    for f in output_info.spaced_formatters_iter() {
        if first {
            write!(writer, "{prefix}")?; // print offset
            // if printing in multiple formats offset is printed only once
            first = false;
        } else {
            // this takes the space of the file offset on subsequent
            // lines of multi-format rasters.
            write_spaces(writer, prefix.chars().count())?;
        }

        // The formatted fields are written out as they are produced: a line
        // holds up to `-w` bytes of input, so buffering it would allocate
        // several times the width, which can be huge.
        let mut line_width = 0;
        let mut b = 0;
        while b < input_decoder.length() {
            let spacing = f.spacing[b % output_info.byte_size_block];
            write_spaces(writer, spacing)?;
            line_width += spacing;

            match f.formatter_item_info.formatter {
                FormatWriter::IntWriter(func) => {
                    let p = input_decoder.read_uint(b, f.formatter_item_info.byte_size);
                    write_field(writer, &func(p), &mut line_width)?;
                }
                FormatWriter::FloatWriter(func) => {
                    let p = input_decoder.read_float(b, f.formatter_item_info.byte_size);
                    write_field(writer, &func(p), &mut line_width)?;
                }
                FormatWriter::LongDoubleWriter(func) => {
                    let p = input_decoder.read_long_double(b);
                    write_field(writer, &func(p), &mut line_width)?;
                }
                FormatWriter::BFloatWriter(func) => {
                    let p = input_decoder.read_bfloat(b);
                    write_field(writer, &func(p), &mut line_width)?;
                }
                FormatWriter::MultibyteWriter(func) => {
                    write_field(
                        writer,
                        &func(input_decoder.get_full_buffer(b)),
                        &mut line_width,
                    )?;
                }
            }

            b += f.formatter_item_info.byte_size;
        }

        if f.add_ascii_dump {
            let missing_spacing = output_info.print_width_line.saturating_sub(line_width);
            write_spaces(writer, missing_spacing + 2)?;
            write!(writer, "{}", format_ascii_dump(input_decoder.get_buffer(0)))?;
        }
        writeln!(writer)?;
    }
    Ok(())
}

/// Helper function to convert input strings to [`InputSource`]
fn map_input_strings(input_strings: &[OsString]) -> Vec<InputSource<'_>> {
    input_strings
        .iter()
        .map(|w| {
            if w == "-" {
                InputSource::Stdin
            } else {
                InputSource::FileName(w)
            }
        })
        .collect()
}

/// returns a reader implementing `PeekRead + Read + HasError` providing the combined input
///
/// `skip_bytes` is the number of bytes skipped from the input
/// `read_bytes` is an optional limit to the number of bytes to read
fn open_input_peek_reader(
    input_strings: &[OsString],
    skip_bytes: u64,
    read_bytes: Option<u64>,
) -> UResult<PeekReader<BufReader<PartialReader<MultifileReader<'_>>>>> {
    // should return  "impl PeekRead + Read + HasError" when supported in (stable) rust
    let inputs = map_input_strings(input_strings);
    let mut mf = MultifileReader::new(inputs);
    mf.skip(skip_bytes)
        .map_err(|e| USimpleError::new(1, e.to_string()))?;
    let pr = PartialReader::new(mf, read_bytes);
    // Add a BufReader over the top of the PartialReader. This will have the
    // effect of generating buffered reads to files/stdin, but since these reads
    // go through MultifileReader (which limits the maximum number of bytes read)
    // we won't ever read more bytes than were specified with the `-N` flag.
    let buf_pr = BufReader::new(pr);
    Ok(PeekReader::new(buf_pr))
}

impl<R: HasError> HasError for BufReader<R> {
    fn has_error(&self) -> bool {
        self.get_ref().has_error()
    }
}

fn option_display_name(args: &[String], option_name: &str, short: char) -> String {
    if let Some(args) = args.get(1..) {
        let long_form = format!("--{option_name}");
        for arg in args {
            if arg == &long_form
                || arg
                    .strip_prefix(&long_form)
                    .is_some_and(|rest| rest.starts_with('='))
            {
                return long_form;
            }
        }
    }
    format!("-{short}")
}

fn format_error_message(error: &ParseSizeError, s: &str, option: &str) -> String {
    // NOTE:
    // GNU's od echos affected flag, -N or --read-bytes (-j or --skip-bytes, etc.), depending user's selection
    match error {
        ParseSizeError::InvalidSuffix(_) => {
            translate!("od-error-invalid-suffix", "option" => option, "value" => locale_aware_c_single_escape(s))
        }
        ParseSizeError::ParseFailure(_) | ParseSizeError::PhysicalMem(_) => {
            translate!("od-error-invalid-argument", "option" => option, "value" => locale_aware_c_single_escape(s))
        }
        ParseSizeError::SizeTooBig(_) => {
            translate!("od-error-argument-too-large", "option" => option, "value" => locale_aware_c_single_escape(s))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_values_respect_other_long_options() {
        let command = uu_app().arg(Arg::new("widths").long("widths").action(ArgAction::SetTrue));
        let mut args = ["od", "--wid", "--widths", "--width", "--s", "--st"].map(OsString::from);
        attach_optional_values(&mut args, &command);
        assert_eq!(
            args,
            ["od", "--wid", "--widths", "--width=32", "--s", "--st=3"].map(OsString::from)
        );
    }
}
