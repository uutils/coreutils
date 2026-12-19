// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use super::options;
use clap::ArgMatches;
use std::ffi::{OsStr, OsString};
use uucore::display::Quotable;
use uucore::translate;

/// Abstraction for getopts
pub trait CommandLineOpts {
    /// returns all command line parameters which do not belong to an option.
    fn inputs(&self) -> Vec<&OsStr>;
    /// tests if any of the specified options is present.
    fn opts_present(&self, _: &[&str]) -> bool;
}

/// Implementation for `getopts`
impl CommandLineOpts for ArgMatches {
    fn inputs(&self) -> Vec<&OsStr> {
        self.get_many::<OsString>(options::FILENAME)
            .map(|values| values.map(OsString::as_os_str).collect())
            .unwrap_or_default()
    }

    fn opts_present(&self, opts: &[&str]) -> bool {
        opts.iter()
            .any(|opt| self.value_source(opt) == Some(clap::parser::ValueSource::CommandLine))
    }
}

/// Contains the Input filename(s) with an optional offset.
///
/// `FileNames` is used for one or more file inputs ("-" = stdin)
/// `FileAndOffset` is used for a single file input, with an offset
/// and an optional label. Offset and label are specified in bytes.
/// `FileAndOffset` will be only used if an offset is specified,
/// but it might be 0.
#[derive(PartialEq, Eq, Debug)]
pub enum CommandLineInputs {
    FileNames(Vec<OsString>),
    FileAndOffset((OsString, u64, Option<u64>)),
}

/// Interprets the command line inputs of od.
///
/// Returns either an unspecified number of filenames.
/// Or it will return a single filename, with an offset and optional label.
/// Offset and label are specified in bytes.
/// '-' is used as filename if stdin is meant. This is also returned if
/// there is no input, as stdin is the default input.
pub fn parse_inputs(matches: &dyn CommandLineOpts) -> Result<CommandLineInputs, String> {
    let mut input_strings = matches.inputs();

    if matches.opts_present(&["traditional"]) {
        return parse_inputs_traditional(&input_strings);
    }

    // test if command line contains: [file] <offset>
    // fall-through if no (valid) offset is found
    if input_strings.len() == 1 || input_strings.len() == 2 {
        // if any of the options -A, -j, -N, -S, -t, -v or -w are present there is no offset
        if !matches.opts_present(&[
            options::ADDRESS_RADIX,
            options::READ_BYTES,
            options::SKIP_BYTES,
            options::STRINGS,
            options::FORMAT,
            options::OUTPUT_DUPLICATES,
            options::WIDTH,
        ]) {
            // test if the last input can be parsed as an offset.
            let offset = parse_offset_operand(input_strings[input_strings.len() - 1]);
            match offset {
                Ok(n) => {
                    if let [first] = input_strings[..]
                        && first.as_encoded_bytes().starts_with(b"+")
                    {
                        return Ok(CommandLineInputs::FileAndOffset(("-".into(), n, None)));
                    }
                    if let [first, _] = input_strings[..] {
                        return Ok(CommandLineInputs::FileAndOffset((
                            first.to_os_string(),
                            n,
                            None,
                        )));
                    }
                }
                Err(e @ ParseOffsetError::OutOfRange) => {
                    // An offset that is out of range is an error. Otherwise treat
                    // the operand as a file name: a single operand is only an
                    // offset if it starts with '+'.
                    let is_offset = input_strings.len() == 2
                        || input_strings[0].as_encoded_bytes().starts_with(b"+");
                    if is_offset {
                        return Err(format!(
                            "{}: {e}",
                            input_strings[input_strings.len() - 1]
                                .maybe_quote()
                                .external(true)
                        ));
                    }
                }
                Err(ParseOffsetError::Invalid) => {}
            }
        }
    }

    if input_strings.is_empty() {
        input_strings.push(OsStr::new("-"));
    }
    Ok(CommandLineInputs::FileNames(
        input_strings.iter().map(|&s| s.to_os_string()).collect(),
    ))
}

/// interprets inputs when --traditional is on the command line
///
/// normally returns `CommandLineInputs::FileAndOffset`, but if no offset is found,
/// it returns `CommandLineInputs::FileNames` (also to differentiate from the offset == 0)
pub fn parse_inputs_traditional(input_strings: &[&OsStr]) -> Result<CommandLineInputs, String> {
    match input_strings.len() {
        0 => Ok(CommandLineInputs::FileNames(vec!["-".into()])),
        1 => {
            let offset0 = parse_offset_operand(input_strings[0]);
            match offset0 {
                Ok(n) => Ok(CommandLineInputs::FileAndOffset(("-".into(), n, None))),
                Err(e @ ParseOffsetError::OutOfRange) => Err(format!(
                    "{}: {e}",
                    input_strings[0].maybe_quote().external(true)
                )),
                Err(ParseOffsetError::Invalid) => Ok(CommandLineInputs::FileNames(
                    input_strings.iter().map(|&s| s.to_os_string()).collect(),
                )),
            }
        }
        2 => {
            let offset0 = parse_offset_operand(input_strings[0]);
            let offset1 = parse_offset_operand(input_strings[1]);
            match (offset0, offset1) {
                (Ok(n), Ok(m)) => Ok(CommandLineInputs::FileAndOffset(("-".into(), n, Some(m)))),
                (Err(e @ ParseOffsetError::OutOfRange), Ok(_)) => Err(format!(
                    "{}: {e}",
                    input_strings[0].maybe_quote().external(true)
                )),
                (_, Ok(m)) => Ok(CommandLineInputs::FileAndOffset((
                    input_strings[0].to_os_string(),
                    m,
                    None,
                ))),
                (_, Err(e)) => Err(format!(
                    "{}: {e}",
                    input_strings[1].maybe_quote().external(true)
                )),
            }
        }
        3 => {
            let offset = parse_offset_operand(input_strings[1]);
            let label = parse_offset_operand(input_strings[2]);
            match (offset, label) {
                (Ok(n), Ok(m)) => Ok(CommandLineInputs::FileAndOffset((
                    input_strings[0].to_os_string(),
                    n,
                    Some(m),
                ))),
                (Err(e), _) => Err(format!(
                    "{}: {e}",
                    input_strings[1].maybe_quote().external(true)
                )),
                (_, Err(e)) => Err(format!(
                    "{}: {e}",
                    input_strings[2].maybe_quote().external(true)
                )),
            }
        }
        _ => Err(
            translate!("od-error-too-many-inputs", "input" => input_strings[3].maybe_quote().external(true)),
        ),
    }
}

/// The ways `parse_offset_operand` can fail.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseOffsetError {
    /// The operand is not an offset, so it might be a file name.
    #[error("{}", translate!("od-error-parse-failed"))]
    Invalid,
    /// The operand is a number that does not fit in a signed 64-bit offset.
    #[error("{}", out_of_range_message())]
    OutOfRange,
}

fn out_of_range_message() -> String {
    let err = std::io::Error::from_raw_os_error(libc::ERANGE);
    let msg = err.to_string();
    // Strip "(os error N)" if present to match Perl's $!
    msg.split(" (os error").next().unwrap_or(&msg).to_string()
}

/// parses format used by offset and label on the command line
pub fn parse_offset_operand(input: &OsStr) -> Result<u64, ParseOffsetError> {
    let s = input.to_str().ok_or(ParseOffsetError::Invalid)?;
    if s.is_empty() {
        return Err(ParseOffsetError::Invalid);
    }

    if s.contains(' ') {
        return Err(ParseOffsetError::Invalid);
    }

    if s.starts_with("++") || s.starts_with("+-") {
        return Err(ParseOffsetError::Invalid);
    }

    // Reject strings starting with "-" (negative numbers not allowed)
    if s.starts_with('-') {
        return Err(ParseOffsetError::Invalid);
    }

    let mut start = 0;
    let mut len = s.len();
    let mut radix = 8;
    let mut multiply = 1;

    if s.starts_with('+') {
        start += 1;
    }

    if s[start..len].starts_with("0x") || s[start..len].starts_with("0X") {
        start += 2;
        radix = 16;
    } else {
        if s[start..len].ends_with('b') {
            len -= 1;
            multiply = 512;
        }
        if s[start..len].ends_with('.') {
            len -= 1;
            radix = 10;
        }
    }

    // Check if the substring is empty after processing prefixes/suffixes
    if start >= len {
        return Err(ParseOffsetError::Invalid);
    }

    match u64::from_str_radix(&s[start..len], radix) {
        Ok(i) => {
            // Check for overflow during multiplication. Like GNU od, also reject
            // values that do not fit in a signed 64-bit offset.
            if let Some(result) = i
                .checked_mul(multiply)
                .filter(|&r| i64::try_from(r).is_ok())
            {
                Ok(result)
            } else {
                Err(ParseOffsetError::OutOfRange)
            }
        }
        Err(e) => {
            // Distinguish between overflow and parse failure
            // from_str_radix returns IntErrorKind::PosOverflow for overflow
            use std::num::IntErrorKind;
            match e.kind() {
                IntErrorKind::PosOverflow => Err(ParseOffsetError::OutOfRange),
                _ => Err(ParseOffsetError::Invalid),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uu_app;

    #[test]
    fn test_parse_inputs_normal() {
        assert_eq!(
            CommandLineInputs::FileNames(vec!["-".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["-".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "-"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["file1".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "file1"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["file1".into(), "file2".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "file1", "file2"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["-".into(), "file1".into(), "file2".into(),]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "-", "file1", "file2"])).unwrap()
        );
    }

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn test_parse_inputs_with_offset() {
        // offset is found without filename, so stdin will be used.
        assert_eq!(
            CommandLineInputs::FileAndOffset(("-".into(), 8, None)),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "+10"])).unwrap()
        );

        // offset must start with "+" if no input is specified.
        assert_eq!(
            CommandLineInputs::FileNames(vec!["10".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "10"])).unwrap()
        );

        // offset is not valid, so it is considered a filename.
        assert_eq!(
            CommandLineInputs::FileNames(vec!["+10a".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "+10a"])).unwrap()
        );

        // if -j is included in the command line, there cannot be an offset.
        assert_eq!(
            CommandLineInputs::FileNames(vec!["+10".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "-j10", "+10"])).unwrap()
        );

        // if -v is included in the command line, there cannot be an offset.
        assert_eq!(
            CommandLineInputs::FileNames(vec!["+10".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "-o", "-v", "+10"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileAndOffset(("file1".into(), 8, None)),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "file1", "+10"])).unwrap()
        );

        // offset does not need to start with "+" if a filename is included.
        assert_eq!(
            CommandLineInputs::FileAndOffset(("file1".into(), 8, None)),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "file1", "10"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["file1".into(), "+10a".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "file1", "+10a"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["file1".into(), "+10".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "-j10", "file1", "+10"])).unwrap()
        );

        // offset must be last on the command line
        assert_eq!(
            CommandLineInputs::FileNames(vec!["+10".into(), "file1".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "+10", "file1"])).unwrap()
        );
    }

    #[test]
    fn test_parse_inputs_out_of_range() {
        let parse =
            |args: &[&str]| parse_inputs(&uu_app().get_matches_from([&["od"], args].concat()));
        let big = "0x8000000000000000";

        // a single operand without '+' is a file name
        assert_eq!(
            CommandLineInputs::FileNames(vec![big.into()]),
            parse(&[big]).unwrap()
        );
        parse(&["+0x8000000000000000"]).unwrap_err();
        parse(&["file1", big]).unwrap_err();

        // with --traditional, a number that is out of range is always an error
        parse(&["--traditional", big]).unwrap_err();
        parse(&["--traditional", big, "10"]).unwrap_err();
        parse(&["--traditional", "10", big]).unwrap_err();
        parse(&["--traditional", "file1", big]).unwrap_err();
        parse(&["--traditional", "file1", big, "10"]).unwrap_err();
        parse(&["--traditional", "file1", "10", big]).unwrap_err();
    }

    #[test]
    fn test_parse_inputs_traditional() {
        // it should not return FileAndOffset to signal no offset was entered on the command line.
        assert_eq!(
            CommandLineInputs::FileNames(vec!["-".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional"])).unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileNames(vec!["file1".into()]),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "file1"])).unwrap()
        );

        // offset does not need to start with a +
        assert_eq!(
            CommandLineInputs::FileAndOffset(("-".into(), 8, None)),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "10"])).unwrap()
        );

        // valid offset and valid label
        assert_eq!(
            CommandLineInputs::FileAndOffset(("-".into(), 8, Some(8))),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "10", "10"]))
                .unwrap()
        );

        assert_eq!(
            CommandLineInputs::FileAndOffset(("file1".into(), 8, None)),
            parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "file1", "10"]))
                .unwrap()
        );

        // only one file is allowed, it must be the first
        parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "10", "file1"]))
            .unwrap_err();

        assert_eq!(
            CommandLineInputs::FileAndOffset(("file1".into(), 8, Some(8))),
            parse_inputs(&uu_app().get_matches_from(vec![
                "od",
                "--traditional",
                "file1",
                "10",
                "10"
            ]))
            .unwrap()
        );

        parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "10", "file1", "10"]))
            .unwrap_err();

        parse_inputs(&uu_app().get_matches_from(vec!["od", "--traditional", "10", "10", "file1"]))
            .unwrap_err();

        parse_inputs(&uu_app().get_matches_from(vec![
            "od",
            "--traditional",
            "10",
            "10",
            "10",
            "10",
        ]))
        .unwrap_err();
    }

    fn parse_offset_operand_str(s: &str) -> Result<u64, ParseOffsetError> {
        parse_offset_operand(OsStr::new(s))
    }

    #[test]
    fn test_parse_offset_operand_invalid() {
        parse_offset_operand_str("").unwrap_err();
        parse_offset_operand_str("a").unwrap_err();
        parse_offset_operand_str("+").unwrap_err();
        parse_offset_operand_str("+b").unwrap_err();
        parse_offset_operand_str("0x1.").unwrap_err();
        parse_offset_operand_str("0x1.b").unwrap_err();
        parse_offset_operand_str("-").unwrap_err();
        parse_offset_operand_str("-1").unwrap_err();
        parse_offset_operand_str("1e10").unwrap_err();
    }

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn test_parse_offset_operand() {
        assert_eq!(8, parse_offset_operand_str("10").unwrap()); // default octal
        assert_eq!(0, parse_offset_operand_str("0").unwrap());
        assert_eq!(8, parse_offset_operand_str("+10").unwrap()); // optional leading '+'
        assert_eq!(16, parse_offset_operand_str("0x10").unwrap()); // hex
        assert_eq!(16, parse_offset_operand_str("0X10").unwrap()); // hex
        assert_eq!(16, parse_offset_operand_str("+0X10").unwrap()); // hex
        assert_eq!(10, parse_offset_operand_str("10.").unwrap()); // decimal
        assert_eq!(10, parse_offset_operand_str("+10.").unwrap()); // decimal
        assert_eq!(4096, parse_offset_operand_str("10b").unwrap()); // b suffix = *512
        assert_eq!(4096, parse_offset_operand_str("+10b").unwrap()); // b suffix = *512
        assert_eq!(5120, parse_offset_operand_str("10.b").unwrap()); // b suffix = *512
        assert_eq!(5120, parse_offset_operand_str("+10.b").unwrap()); // b suffix = *512
        assert_eq!(267, parse_offset_operand_str("0x10b").unwrap()); // hex
        assert_eq!(
            i64::MAX as u64,
            parse_offset_operand_str("0x7fffffffffffffff").unwrap()
        );
        assert_eq!(
            Err(ParseOffsetError::OutOfRange),
            parse_offset_operand_str("0x8000000000000000")
        );
        assert_eq!(
            Err(ParseOffsetError::OutOfRange),
            parse_offset_operand_str("77777777777777777777b")
        );
        assert_eq!(
            Err(ParseOffsetError::OutOfRange),
            parse_offset_operand_str("100000000000000000000000")
        );
    }
}
