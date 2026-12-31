// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) autoformat FILENUM whitespaces nocheck memmem aejotv

use clap::builder::ValueParser;
use clap::{Arg, ArgAction, Command};
use memchr::{Memchr3, memchr_iter, memmem::Finder};
use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Stdin, Write, stdin, stdout};
use std::num::IntErrorKind;
use std::os::raw::c_long;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use uucore::diagnostics::OptionValue;
use uucore::display::Quotable;
use uucore::error::{FromIo, UError, UResult, USimpleError, UUsageError, set_exit_code};
use uucore::i18n::collator::{
    locale_cmp, locale_collator_options, should_use_locale_collation, try_init_collator,
};
use uucore::i18n::{UEncoding, get_ctype_encoding};
use uucore::line_ending::LineEnding;
use uucore::numeric_str_cmp::{NumInfo, NumInfoParseSettings, numeric_str_cmp};
use uucore::quoting_style::{locale_aware_c_single_escape, locale_aware_shell_escape};
use uucore::{format_usage, show_error, translate};

#[derive(Debug, thiserror::Error)]
enum JoinError {
    #[error("{}", translate!("join-error-io", "error" => .0))]
    IOError(#[from] io::Error),

    #[error("{0}")]
    UnorderedInput(String),
}

// If you still need the UError implementation for compatibility:
impl UError for JoinError {
    fn code(&self) -> i32 {
        1
    }
}

#[derive(Copy, Clone, PartialEq)]
enum FileNum {
    File1,
    File2,
}

#[derive(Clone, PartialEq)]
enum SepSetting {
    /// Any single-byte separator.
    Byte(u8),
    /// A single character more than one byte long.
    Char(Vec<u8>),
    /// No separators, join on the entire line.
    Line,
    /// Whitespace separators.
    Whitespaces,
}

trait Separator: Clone {
    /// Using this separator, populate `field_ranges` with the start and end index of all fields in `haystack`.
    fn fill_field_ranges(&self, haystack: &[u8], field_ranges: &mut Vec<(usize, usize)>);
    /// The separator as it appears when in the output.
    fn output_separator(&self) -> &[u8];
}

/// Simple separators one byte in length.
#[derive(Copy, Clone)]
struct OneByteSep {
    byte: [u8; 1],
}

impl Separator for OneByteSep {
    fn fill_field_ranges(&self, haystack: &[u8], field_ranges: &mut Vec<(usize, usize)>) {
        field_ranges.clear();
        // A blank line has zero fields, even with an explicit separator.
        if haystack.is_empty() {
            return;
        }
        let mut last_end = 0;

        for i in memchr_iter(self.byte[0], haystack) {
            field_ranges.push((last_end, i));
            last_end = i + 1;
        }
        field_ranges.push((last_end, haystack.len()));
    }

    fn output_separator(&self) -> &[u8] {
        &self.byte
    }
}

/// Multi-byte (but still single character) separators.
#[derive(Clone)]
struct MultiByteSep<'a> {
    finder: Finder<'a>,
}

impl Separator for MultiByteSep<'_> {
    fn fill_field_ranges(&self, haystack: &[u8], field_ranges: &mut Vec<(usize, usize)>) {
        field_ranges.clear();
        // A blank line has zero fields, even with an explicit separator.
        if haystack.is_empty() {
            return;
        }
        let mut last_end = 0;

        for i in self.finder.find_iter(haystack) {
            field_ranges.push((last_end, i));
            last_end = i + self.finder.needle().len();
        }
        field_ranges.push((last_end, haystack.len()));
    }

    fn output_separator(&self) -> &[u8] {
        self.finder.needle()
    }
}

/// Whole-line separator.
#[derive(Copy, Clone)]
struct LineSep {}

impl Separator for LineSep {
    fn fill_field_ranges(&self, haystack: &[u8], field_ranges: &mut Vec<(usize, usize)>) {
        field_ranges.clear();
        // A blank line has zero fields.
        if !haystack.is_empty() {
            field_ranges.push((0, haystack.len()));
        }
    }

    fn output_separator(&self) -> &[u8] {
        &[]
    }
}

/// Default whitespace separator.
#[derive(Copy, Clone)]
struct WhitespaceSep {}

impl Separator for WhitespaceSep {
    fn fill_field_ranges(&self, haystack: &[u8], field_ranges: &mut Vec<(usize, usize)>) {
        field_ranges.clear();
        let mut last_end = 0;

        // GNU join used Bourne shell field splitters by default
        // FIXME: but now uses locale-dependent whitespace
        for i in Memchr3::new(b' ', b'\t', b'\n', haystack) {
            // leading whitespace should be dropped, contiguous whitespace merged
            if i > last_end {
                field_ranges.push((last_end, i));
            }
            last_end = i + 1;
        }
        // trailing whitespace should be dropped too, rather than ending an empty field.
        // A blank line therefore has zero fields; a missing join field
        // still compares as empty, and no extra fields are printed for it.
        if last_end < haystack.len() {
            field_ranges.push((last_end, haystack.len()));
        }
    }

    fn output_separator(&self) -> &[u8] {
        b" "
    }
}

#[derive(Copy, Clone, PartialEq)]
enum CheckOrder {
    Default,
    Disabled,
    Enabled,
}

struct Settings {
    key1: usize,
    key2: usize,
    print_unpaired1: bool,
    print_unpaired2: bool,
    print_joined: bool,
    ignore_case: bool,
    numeric: bool,
    line_ending: LineEnding,
    separator: SepSetting,
    autoformat: bool,
    format: Vec<Spec>,
    empty: Vec<u8>,
    check_order: CheckOrder,
    headers: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            key1: 0,
            key2: 0,
            print_unpaired1: false,
            print_unpaired2: false,
            print_joined: true,
            ignore_case: false,
            numeric: false,
            line_ending: LineEnding::Newline,
            separator: SepSetting::Whitespaces,
            autoformat: false,
            format: vec![],
            empty: vec![],
            check_order: CheckOrder::Default,
            headers: false,
        }
    }
}

/// Output representation.
struct Repr<'a, Sep: Separator> {
    line_ending: LineEnding,
    separator: Sep,
    format: Vec<Spec>,
    empty: &'a [u8],
}

impl<'a, Sep: Separator> Repr<'a, Sep> {
    fn new(line_ending: LineEnding, separator: Sep, format: Vec<Spec>, empty: &'a [u8]) -> Self {
        Repr {
            line_ending,
            separator,
            format,
            empty,
        }
    }

    fn uses_format(&self) -> bool {
        !self.format.is_empty()
    }

    /// Resolve an output field to the bytes that should be printed for it.
    ///
    /// The `-e` filler stands in for output fields that are empty, which
    /// covers both fields missing from the input line and fields that are
    /// present but zero length. When `-e` is not given the filler is itself
    /// empty, so this leaves the output unchanged.
    fn field_or_empty<'b>(&'b self, field: Option<&'b [u8]>) -> &'b [u8] {
        match field {
            Some(field) if !field.is_empty() => field,
            _ => self.empty,
        }
    }

    /// Write the field or the empty filler if the field is empty or not set.
    fn write_field(&self, writer: &mut impl Write, field: Option<&[u8]>) -> io::Result<()> {
        writer.write_all(self.field_or_empty(field))
    }

    /// Write each field except the one at the index.
    fn write_fields(&self, writer: &mut impl Write, line: &Line, index: usize) -> io::Result<()> {
        for i in 0..line.field_ranges.len() {
            if i != index {
                writer.write_all(self.separator.output_separator())?;
                writer.write_all(self.field_or_empty(line.get_field(i)))?;
            }
        }
        Ok(())
    }

    /// Write each field or the empty filler if the field is empty or not set.
    fn write_format<F>(&self, writer: &mut impl Write, f: F) -> io::Result<()>
    where
        F: Fn(&Spec) -> Option<&'a [u8]>,
    {
        for i in 0..self.format.len() {
            if i > 0 {
                writer.write_all(self.separator.output_separator())?;
            }

            writer.write_all(self.field_or_empty(f(&self.format[i])))?;
        }
        Ok(())
    }

    fn write_line_ending(&self, writer: &mut impl Write) -> io::Result<()> {
        writer.write_all(&[self.line_ending as u8])
    }
}

/// Byte slice wrapper whose Ord implementation is case-insensitive on ASCII.
#[derive(Eq)]
struct CaseInsensitiveSlice<'a> {
    v: &'a [u8],
}

impl Ord for CaseInsensitiveSlice<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        if let Some((s, o)) =
            std::iter::zip(self.v.iter(), other.v.iter()).find(|(s, o)| !s.eq_ignore_ascii_case(o))
        {
            // first characters that differ, compared folded to upper case like `sort -f`
            let s = s.to_ascii_uppercase();
            let o = o.to_ascii_uppercase();
            s.cmp(&o)
        } else {
            // one of the strings is a substring or equal of the other
            self.v.len().cmp(&other.v.len())
        }
    }
}

impl PartialOrd for CaseInsensitiveSlice<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for CaseInsensitiveSlice<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.v.eq_ignore_ascii_case(other.v)
    }
}

/// Input processing parameters.
struct Input<Sep: Separator> {
    separator: Sep,
    ignore_case: bool,
    numeric: Option<NumInfoParseSettings>,
    check_order: CheckOrder,
    use_locale: bool,
}

impl<Sep: Separator> Input<Sep> {
    fn new(
        separator: Sep,
        ignore_case: bool,
        numeric: Option<NumInfoParseSettings>,
        check_order: CheckOrder,
        use_locale: bool,
    ) -> Self {
        Self {
            separator,
            ignore_case,
            numeric,
            check_order,
            use_locale,
        }
    }

    /// Compare two join fields. Like `sort -k`, a field missing from a line
    /// that is too short compares as an empty field.
    fn compare(&self, field1: Option<&[u8]>, field2: Option<&[u8]>) -> Ordering {
        let field1 = field1.unwrap_or_default();
        let field2 = field2.unwrap_or_default();

        if let Some(parse_settings) = &self.numeric {
            let (info1, range1) = NumInfo::parse(field1, parse_settings);
            let (info2, range2) = NumInfo::parse(field2, parse_settings);
            numeric_str_cmp((&field1[range1], &info1), (&field2[range2], &info2))
        } else if self.ignore_case {
            let field1 = CaseInsensitiveSlice { v: field1 };
            let field2 = CaseInsensitiveSlice { v: field2 };
            field1.cmp(&field2)
        } else if self.use_locale {
            locale_cmp(field1, field2)
        } else {
            field1.cmp(field2)
        }
    }
}

enum Spec {
    Key,
    Field(FileNum, usize),
}

impl Spec {
    fn parse(format: &str) -> UResult<Self> {
        let mut chars = format.chars();

        let file_num = match chars.next() {
            Some('0') => {
                // Must be all alone without a field specifier.
                if chars.next().is_none() {
                    return Ok(Self::Key);
                }
                return Err(USimpleError::new(
                    1,
                    translate!("join-error-invalid-field-specifier", "spec" => format.quote()),
                ));
            }
            Some('1') => FileNum::File1,
            Some('2') => FileNum::File2,
            _ => {
                return Err(USimpleError::new(
                    1,
                    translate!("join-error-invalid-file-number", "spec" => format.quote()),
                ));
            }
        };

        if let Some('.') = chars.next() {
            return Ok(Self::Field(file_num, parse_field_number(chars.as_str())?));
        }

        Err(USimpleError::new(
            1,
            translate!("join-error-invalid-field-specifier", "spec" => format.quote()),
        ))
    }
}

#[derive(Default)]
struct Line {
    field_ranges: Vec<(usize, usize)>,
    string: Vec<u8>,
}

impl Line {
    /// Get field at index.
    fn get_field(&self, index: usize) -> Option<&[u8]> {
        if index < self.field_ranges.len() {
            let (low, high) = self.field_ranges[index];
            Some(&self.string[low..high])
        } else {
            None
        }
    }
}

struct State<'a> {
    key: usize,
    file_name: &'a OsString,
    file_num: FileNum,
    print_unpaired: bool,
    reader: Box<dyn BufRead + 'a>,
    line_ending: u8,
    seq: Vec<Line>,
    free_lines: Vec<Line>,
    line_num: usize,
    has_failed: bool,
    has_unpaired: bool,
}

impl<'a> State<'a> {
    fn new(
        file_num: FileNum,
        name: &'a OsString,
        stdin: &'a Stdin,
        key: usize,
        line_ending: LineEnding,
        print_unpaired: bool,
    ) -> UResult<Self> {
        let reader = if name == "-" {
            Box::new(stdin.lock()) as Box<dyn BufRead>
        } else {
            let file = File::open(name).map_err_context(|| locale_aware_shell_escape(name))?;
            Box::new(BufReader::new(file)) as Box<dyn BufRead>
        };

        Ok(State {
            key,
            file_name: name,
            file_num,
            print_unpaired,
            reader,
            line_ending: line_ending as u8,
            seq: Vec::new(),
            free_lines: Vec::new(),
            line_num: 0,
            has_failed: false,
            has_unpaired: false,
        })
    }

    /// Skip the current unpaired line.
    fn skip_line<Sep: Separator>(
        &mut self,
        writer: &mut impl Write,
        input: &Input<Sep>,
        repr: &Repr<'a, Sep>,
    ) -> UResult<()> {
        if self.print_unpaired {
            self.write_first_line(writer, repr)?;
        }

        self.reset_next_line(input)?;
        Ok(())
    }

    /// Keep reading line sequence until the key does not change, return
    /// the first line whose key differs.
    fn extend<Sep: Separator>(&mut self, input: &Input<Sep>) -> UResult<Option<Line>> {
        while let Some(line) = self.next_line(input)? {
            let diff = input.compare(self.get_current_key(), line.get_field(self.key));

            if diff == Ordering::Equal {
                self.seq.push(line);
            } else {
                return Ok(Some(line));
            }
        }

        Ok(None)
    }

    /// Write lines in the buffers as headers.
    fn write_headers<Sep: Separator>(
        &self,
        writer: &mut impl Write,
        other: &State,
        repr: &Repr<'a, Sep>,
    ) -> io::Result<()> {
        if self.has_line() {
            if other.has_line() {
                self.combine(writer, other, repr)?;
            } else {
                self.write_first_line(writer, repr)?;
            }
        } else if other.has_line() {
            other.write_first_line(writer, repr)?;
        }

        Ok(())
    }

    /// Combine two line sequences.
    fn combine<Sep: Separator>(
        &self,
        writer: &mut impl Write,
        other: &State,
        repr: &Repr<'a, Sep>,
    ) -> io::Result<()> {
        for line1 in &self.seq {
            // With -i the keys of a group can differ in case, so print
            // each line's own key.
            let key = line1.get_field(self.key);
            for line2 in &other.seq {
                if repr.uses_format() {
                    repr.write_format(writer, |spec| match *spec {
                        Spec::Key => key,
                        Spec::Field(file_num, field_num) => {
                            if file_num == self.file_num {
                                return line1.get_field(field_num);
                            }

                            if file_num == other.file_num {
                                return line2.get_field(field_num);
                            }

                            None
                        }
                    })?;
                } else {
                    repr.write_field(writer, key)?;
                    repr.write_fields(writer, line1, self.key)?;
                    repr.write_fields(writer, line2, other.key)?;
                }

                repr.write_line_ending(writer)?;
            }
        }

        Ok(())
    }

    /// Reset with the next line.
    fn reset(&mut self, next_line: Option<Line>) {
        self.free_lines.append(&mut self.seq);

        if let Some(line) = next_line {
            self.seq.push(line);
        }
    }

    fn reset_read_line<Sep: Separator>(&mut self, input: &Input<Sep>) -> io::Result<()> {
        let line = self.read_line(&input.separator)?;
        self.reset(line);
        Ok(())
    }

    fn reset_next_line<Sep: Separator>(&mut self, input: &Input<Sep>) -> Result<(), JoinError> {
        let line = self.next_line(input)?;
        self.reset(line);
        Ok(())
    }

    fn has_line(&self) -> bool {
        !self.seq.is_empty()
    }

    fn initialize<Sep: Separator>(
        &mut self,
        read_sep: &Sep,
        autoformat: bool,
    ) -> io::Result<usize> {
        if let Some(line) = self.read_line(read_sep)? {
            self.seq.push(line);

            if autoformat {
                return Ok(self.seq[0].field_ranges.len());
            }
        }
        Ok(0)
    }

    fn finalize<Sep: Separator>(
        &mut self,
        writer: &mut impl Write,
        input: &Input<Sep>,
        repr: &Repr<'a, Sep>,
    ) -> UResult<()> {
        if self.has_line() {
            if self.print_unpaired {
                self.write_first_line(writer, repr)?;
            }

            let mut next_line = self.next_line(input)?;
            while let Some(line) = &next_line {
                if self.print_unpaired {
                    self.write_line(writer, line, repr)?;
                }
                self.reset(next_line);
                next_line = self.next_line(input)?;
            }
        }

        Ok(())
    }

    /// Get the next line without the order check.
    fn read_line<Sep: Separator>(&mut self, sep: &Sep) -> io::Result<Option<Line>> {
        let mut line = self.free_lines.pop().unwrap_or_default();
        line.string.clear();
        if self.reader.read_until(self.line_ending, &mut line.string)? == 0 {
            self.free_lines.push(line);
            return Ok(None);
        }
        if line.string.last() == Some(&self.line_ending) {
            line.string.pop();
        }
        self.line_num += 1;
        sep.fill_field_ranges(&line.string, &mut line.field_ranges);
        Ok(Some(line))
    }

    /// Get the next line with the order check.
    fn next_line<Sep: Separator>(&mut self, input: &Input<Sep>) -> Result<Option<Line>, JoinError> {
        if let Some(line) = self.read_line(&input.separator)? {
            if input.check_order == CheckOrder::Disabled {
                return Ok(Some(line));
            }

            // In Default mode the warning is only emitted when there are
            // already unpaired lines, so skip the (potentially expensive)
            // locale comparison on every line when no violation is possible yet.
            if input.check_order == CheckOrder::Default && (!self.has_unpaired || self.has_failed) {
                return Ok(Some(line));
            }

            let diff = input.compare(self.get_current_key(), line.get_field(self.key));

            if diff == Ordering::Greater
                && (input.check_order == CheckOrder::Enabled
                    || (self.has_unpaired && !self.has_failed))
            {
                let err_msg = translate!("join-error-not-sorted", "file" => locale_aware_shell_escape(self.file_name), "line_num" => self.line_num, "content" => String::from_utf8_lossy(&line.string));
                // This is fatal if the check is enabled.
                if input.check_order == CheckOrder::Enabled {
                    return Err(JoinError::UnorderedInput(err_msg));
                }
                show_error!("{err_msg}");
                self.has_failed = true;
            }

            Ok(Some(line))
        } else {
            Ok(None)
        }
    }

    /// Gets the key value of the lines stored in seq.
    fn get_current_key(&self) -> Option<&[u8]> {
        self.seq[0].get_field(self.key)
    }

    fn write_line<Sep: Separator>(
        &self,
        writer: &mut impl Write,
        line: &Line,
        repr: &Repr<'a, Sep>,
    ) -> io::Result<()> {
        if repr.uses_format() {
            repr.write_format(writer, |spec| match *spec {
                Spec::Key => line.get_field(self.key),
                Spec::Field(file_num, field_num) => {
                    if file_num == self.file_num {
                        line.get_field(field_num)
                    } else {
                        None
                    }
                }
            })?;
        } else {
            repr.write_field(writer, line.get_field(self.key))?;
            repr.write_fields(writer, line, self.key)?;
        }

        repr.write_line_ending(writer)
    }

    fn write_first_line<Sep: Separator>(
        &self,
        writer: &mut impl Write,
        repr: &Repr<'a, Sep>,
    ) -> io::Result<()> {
        self.write_line(writer, &self.seq[0], repr)
    }
}

fn parse_separator(value_os: &OsString) -> UResult<SepSetting> {
    // Five possible separator values:
    // No argument supplied, separate on whitespace; handled implicitly as the default elsewhere
    // An empty string arg, whole line separation
    // On unix-likes only, a single arbitrary byte
    // The two-character "\0" string, interpreted as a single 0 byte
    // A single scalar valid in the locale encoding (currently only UTF-8)

    if value_os.is_empty() {
        return Ok(SepSetting::Line);
    }

    #[cfg(unix)]
    {
        let value = value_os.as_bytes();
        if value.len() == 1 {
            return Ok(SepSetting::Byte(value[0]));
        }
    }

    let Some(value) = value_os.to_str() else {
        #[cfg(unix)]
        return Err(USimpleError::new(1, translate!("join-error-non-utf8-tab")));
        #[cfg(not(unix))]
        return Err(USimpleError::new(
            1,
            translate!("join-error-unprintable-separators"),
        ));
    };

    let mut chars = value.chars();
    let c = chars.next().expect("valid string with at least one byte");
    match chars.next() {
        None if value.len() == 1 || get_ctype_encoding() == UEncoding::Utf8 => {
            Ok(SepSetting::Char(value.into()))
        }
        Some('0') if c == '\\' => Ok(SepSetting::Byte(0)),
        _ => Err(USimpleError::new(
            1,
            translate!(
                "join-error-multi-character-tab",
                "value" => locale_aware_c_single_escape(value)
            ),
        )),
    }
}

/// One option occurrence that can fail, with its place on the command line.
enum OptValue<'a> {
    /// `-j`, `-1` or `-2` and its field number.
    Field(&'a str, &'a str),
    Tab(&'a OsString),
    /// `-a` or `-v` and its file number.
    FileNum(&'a str),
    Format(&'a str),
    Empty(&'a OsString),
}

/// What separates the fields of a `-o` list.
const O_SEPARATORS: [char; 3] = [' ', ',', '\t'];

/// Parses the command-line arguments and constructs a `Settings` struct.
///
/// This function takes the matches from the command-line arguments, processes them,
/// and returns a `Settings` struct that encapsulates the configuration for the program.
#[allow(clippy::field_reassign_with_default)]
fn parse_settings(matches: &clap::ArgMatches, diag_args: Option<&[OsString]>) -> UResult<Settings> {
    let mut settings = Settings::default();

    // GNU checks options as it reads them, so the first error on the command
    // line is the one it reports. Collect the options that can fail, in order.
    let mut opts: Vec<(usize, OptValue)> = Vec::new();
    for key in ["j", "1", "2"] {
        if let (Some(indices), Some(values)) =
            (matches.indices_of(key), matches.get_many::<String>(key))
        {
            opts.extend(
                indices
                    .zip(values)
                    .map(|(i, v)| (i, OptValue::Field(key, v.as_str()))),
            );
        }
    }
    for key in ["a", "v", "o"] {
        if let (Some(indices), Some(values)) =
            (matches.indices_of(key), matches.get_many::<String>(key))
        {
            for (i, v) in indices.zip(values) {
                let v = v.as_str();
                let opt = match key {
                    "o" => OptValue::Format(v),
                    _ => OptValue::FileNum(v),
                };
                opts.push((i, opt));
            }
        }
    }
    for key in ["t", "e"] {
        if let (Some(indices), Some(values)) =
            (matches.indices_of(key), matches.get_many::<OsString>(key))
        {
            for (i, v) in indices.zip(values) {
                let opt = if key == "t" {
                    OptValue::Tab(v)
                } else {
                    OptValue::Empty(v)
                };
                opts.push((i, opt));
            }
        }
    }
    opts.sort_by_key(|&(i, _)| i);

    settings.print_joined = matches.get_many::<String>("v").is_none();
    let (mut key1, mut key2) = (None, None);
    let mut separator = None;
    let mut empty: Option<&OsString> = None;
    let mut formats: Vec<&str> = Vec::new();
    let mut specs = Vec::new();

    for (_, opt) in opts {
        match opt {
            OptValue::Field(key, value) => {
                let field = parse_field_number(value)?;
                if key != "2" {
                    key1 = Some(get_field_number(key1, field)?);
                }
                if key != "1" {
                    key2 = Some(get_field_number(key2, field)?);
                }
            }
            OptValue::FileNum(value) => match parse_file_number(value)? {
                FileNum::File1 => settings.print_unpaired1 = true,
                FileNum::File2 => settings.print_unpaired2 = true,
            },
            // A repeated -t is accepted only when every occurrence parses to the same tab.
            OptValue::Tab(value) => {
                let parsed = parse_separator(value)?;
                if separator.as_ref().is_some_and(|old| *old != parsed) {
                    return Err(USimpleError::new(
                        1,
                        translate!("join-error-incompatible-tabs"),
                    ));
                }
                separator = Some(parsed);
            }
            // Like GNU join, -e may be repeated, but only with the same string.
            OptValue::Empty(value) => {
                if empty.is_some_and(|old| old != value) {
                    return Err(USimpleError::new(
                        1,
                        translate!("join-error-conflicting-empty-field"),
                    ));
                }
                empty = Some(value);
            }
            OptValue::Format(format) => {
                formats.push(format);
                // GNU lets `-o` repeat and accumulates the fields. Each `auto`
                // is ignored unless every value is exactly `auto`.
                if format == "auto" {
                    continue;
                }
                // `-o` has no long form.
                let option = OptionValue::with_names(format, Some('o'), None);
                // Like GNU, a single separator may end the list.
                let list = format
                    .strip_suffix(O_SEPARATORS)
                    .filter(|rest| !rest.is_empty() && !rest.ends_with(O_SEPARATORS))
                    .unwrap_or(format);
                // Each field carries its place in the value, so that the caret can
                // take the one that is at fault out of a long list.
                for (part, span) in uucore::diagnostics::list_items(list, &O_SEPARATORS) {
                    specs.push(Spec::parse(part).map_err(|error| {
                        let message = error.to_string();
                        uucore::diagnostics::error_after_report(diag_args, error, |args, _| {
                            uucore::diagnostics::Snapshot::with_program(args).render_option(
                                &option,
                                span,
                                &message,
                                None,
                                Some(&translate!("join-diag-help-format")),
                            )
                        })
                    })?);
                }
            }
        }
    }

    settings.key1 = key1.unwrap_or(0);
    settings.key2 = key2.unwrap_or(0);
    if let Some(separator) = separator {
        settings.separator = separator;
    }
    if let Some(empty) = empty {
        settings.empty = empty.as_encoded_bytes().to_vec();
    }
    if !formats.is_empty() {
        // Auto mode applies only when every value is exactly `auto`.
        if formats.iter().all(|f| *f == "auto") {
            settings.autoformat = true;
        } else {
            settings.format = specs;
        }
    }

    settings.ignore_case = matches.get_flag("i");
    settings.numeric = matches.get_flag("n");

    if matches.get_flag("nocheck-order") {
        settings.check_order = CheckOrder::Disabled;
    }

    if matches.get_flag("check-order") {
        settings.check_order = CheckOrder::Enabled;
    }

    if matches.get_flag("header") {
        settings.headers = true;
    }

    settings.line_ending = LineEnding::from_zero_flag(matches.get_flag("z"));

    Ok(settings)
}

/// Whether `arg` is a GNU `-o` field token (`0`, `N.M`, `auto`, or a
/// comma/blank-separated list of those), so consecutive operands after `-o`
/// can be absorbed like GNU join.
fn looks_like_o_field(arg: &OsStr) -> bool {
    let Some(s) = arg.to_str() else {
        return false;
    };
    if s.is_empty() {
        return false;
    }
    s.split([' ', ',', '\t'])
        .filter(|part| !part.is_empty())
        .all(|part| part == "auto" || Spec::parse(part).is_ok())
}

/// Count the file operands on the command line (program name excluded), so
/// that absorbing `-o` fields never steals FILE1 or FILE2.
fn count_operands(args: &[OsString]) -> usize {
    // Short options taking a value as the next argument when not attached.
    const SHORT_WITH_VALUE: &[u8] = b"aejotv12";
    let mut count = 0;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let bytes = arg.as_encoded_bytes();
        if bytes == b"--" {
            count += iter.len();
            break;
        }
        match bytes {
            [b'-', b'-', ..] | [b'-'] | [] => count += usize::from(!bytes.starts_with(b"--")),
            [b'-', flags @ ..] => {
                // In a cluster like `-it`, the first value-taking option eats
                // the rest of the argument, or the next one if nothing is left.
                if let Some(pos) = flags.iter().position(|f| SHORT_WITH_VALUE.contains(f))
                    && pos + 1 == flags.len()
                {
                    iter.next();
                }
            }
            _ => count += 1,
        }
    }
    count
}

/// Merge separate `-o` field operands into one value so clap does not treat
/// them as file operands (`join -o 1.1 1.2 2.2 f1 f2`), but only while the
/// missing file operands still follow.
fn coalesce_o_fields(args: Vec<OsString>) -> Vec<OsString> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;

    while i < args.len() {
        let is_o = args[i] == "-o";
        out.push(args[i].clone());
        i += 1;

        // if there is at least one o-field, consume and join them
        if !is_o || !args.get(i).is_some_and(|f| looks_like_o_field(f)) {
            continue;
        }
        let files_needed = 2_usize.saturating_sub(count_operands(&out[1..]));
        let mut joined = args[i].clone();
        i += 1;
        while files_needed > 0
            && args.get(i).is_some_and(|f| looks_like_o_field(f))
            && count_operands(&args[i + 1..]) >= files_needed
        {
            joined.push(" ");
            joined.push(&args[i]);
            i += 1;
        }
        out.push(joined);
    }
    out
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    // The command line is kept for the caret in `-o` diagnostics, which needs
    // the list as typed. Coalesce separate `-o` field operands first so clap
    // does not eat them as FILE1/FILE2.
    let (matches, diag_args) = uucore::clap_localization::handle_clap_result_with_diagnostics(
        uu_app(),
        coalesce_o_fields(args.collect()),
        1,
    )?;

    let _ = try_init_collator(locale_collator_options());

    let settings = parse_settings(&matches, diag_args.as_deref())?;

    let (file1, file2) = match (
        matches.get_one::<OsString>("file1"),
        matches.get_one::<OsString>("file2"),
    ) {
        (Some(file1), Some(file2)) => (file1, file2),
        (Some(file1), None) => {
            return Err(UUsageError::new(
                1,
                translate!("join-error-missing-operand-after", "file" => file1.quote()),
            ));
        }
        _ => {
            return Err(UUsageError::new(
                1,
                translate!("join-error-missing-operand"),
            ));
        }
    };
    if let Some(extra) = matches.get_one::<OsString>("extra") {
        return Err(UUsageError::new(
            1,
            translate!("join-error-extra-operand", "operand" => extra.quote()),
        ));
    }

    if file1 == "-" && file2 == "-" {
        return Err(USimpleError::new(
            1,
            translate!("join-error-both-files-stdin"),
        ));
    }

    let sep = settings.separator.clone();
    match sep {
        SepSetting::Byte(byte) => exec(file1, file2, settings, OneByteSep { byte: [byte] }),
        SepSetting::Char(c) => exec(
            file1,
            file2,
            settings,
            MultiByteSep {
                finder: Finder::new(&c),
            },
        ),
        SepSetting::Whitespaces => exec(file1, file2, settings, WhitespaceSep {}),
        SepSetting::Line => exec(file1, file2, settings, LineSep {}),
    }
}

pub fn uu_app() -> Command {
    Command::new("join")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("join-about"))
        .override_usage(format_usage(&translate!("join-usage")))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new("a")
                .short('a')
                .action(ArgAction::Append)
                .num_args(1)
                .value_name("FILENUM")
                .help(translate!("join-help-a")),
        )
        .arg(
            Arg::new("v")
                .short('v')
                .action(ArgAction::Append)
                .num_args(1)
                .value_name("FILENUM")
                .help(translate!("join-help-v")),
        )
        .arg(
            Arg::new("e")
                .short('e')
                .action(ArgAction::Append)
                .num_args(1)
                .allow_hyphen_values(true)
                .value_parser(ValueParser::os_string())
                .value_name("EMPTY")
                .help(translate!("join-help-e")),
        )
        .arg(
            Arg::new("i")
                .short('i')
                .long("ignore-case")
                .help(translate!("join-help-i"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("n")
                .short('n')
                .long("numeric-sort")
                .help(translate!("join-help-n"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("j")
                .short('j')
                .value_name("FIELD")
                .action(ArgAction::Append)
                .num_args(1)
                .allow_hyphen_values(true)
                .help(translate!("join-help-j")),
        )
        .arg(
            Arg::new("o")
                .short('o')
                .value_name("FORMAT")
                .action(ArgAction::Append)
                .num_args(1)
                .help(translate!("join-help-o")),
        )
        .arg(
            Arg::new("t")
                .short('t')
                .value_name("CHAR")
                .action(ArgAction::Append)
                .num_args(1)
                .value_parser(ValueParser::os_string())
                .allow_hyphen_values(true)
                .help(translate!("join-help-t")),
        )
        .arg(
            Arg::new("1")
                .short('1')
                .value_name("FIELD")
                .action(ArgAction::Append)
                .num_args(1)
                .allow_hyphen_values(true)
                .help(translate!("join-help-1")),
        )
        .arg(
            Arg::new("2")
                .short('2')
                .value_name("FIELD")
                .action(ArgAction::Append)
                .num_args(1)
                .allow_hyphen_values(true)
                .help(translate!("join-help-2")),
        )
        .arg(
            Arg::new("check-order")
                .long("check-order")
                .help(translate!("join-help-check-order"))
                .action(ArgAction::SetTrue)
                .overrides_with("nocheck-order"),
        )
        .arg(
            Arg::new("nocheck-order")
                .long("nocheck-order")
                .help(translate!("join-help-nocheck-order"))
                .action(ArgAction::SetTrue)
                .overrides_with("check-order"),
        )
        .arg(
            Arg::new("header")
                .long("header")
                .help(translate!("join-help-header"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("z")
                .short('z')
                .long("zero-terminated")
                .help(translate!("join-help-z"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("file1")
                .value_name("FILE1")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .hide(true),
        )
        .arg(
            Arg::new("file2")
                .value_name("FILE2")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .hide(true),
        )
        .arg(
            Arg::new("extra")
                .num_args(0..)
                .value_parser(clap::value_parser!(OsString))
                .hide(true),
        )
}

fn exec<Sep: Separator>(
    file1: &OsString,
    file2: &OsString,
    settings: Settings,
    sep: Sep,
) -> UResult<()> {
    let stdin = stdin();

    let mut state1 = State::new(
        FileNum::File1,
        file1,
        &stdin,
        settings.key1,
        settings.line_ending,
        settings.print_unpaired1,
    )?;

    let mut state2 = State::new(
        FileNum::File2,
        file2,
        &stdin,
        settings.key2,
        settings.line_ending,
        settings.print_unpaired2,
    )?;

    let input = Input::new(
        sep.clone(),
        settings.ignore_case,
        settings.numeric.then(NumInfoParseSettings::from_locale),
        settings.check_order,
        should_use_locale_collation(),
    );

    let format = if settings.autoformat {
        let mut format = vec![Spec::Key];
        let mut initialize = |state: &mut State| -> UResult<()> {
            let max_fields = state.initialize(&sep, settings.autoformat)?;
            for i in 0..max_fields {
                if i != state.key {
                    format.push(Spec::Field(state.file_num, i));
                }
            }
            Ok(())
        };
        initialize(&mut state1)?;
        initialize(&mut state2)?;
        format
    } else {
        state1.initialize(&sep, settings.autoformat)?;
        state2.initialize(&sep, settings.autoformat)?;
        settings.format
    };

    let repr = Repr::new(settings.line_ending, sep, format, &settings.empty);

    let stdout = stdout();
    let mut writer = BufWriter::new(stdout.lock());

    if settings.headers {
        state1.write_headers(&mut writer, &state2, &repr)?;
        state1.reset_read_line(&input)?;
        state2.reset_read_line(&input)?;
    }

    while state1.has_line() && state2.has_line() {
        let diff = input.compare(state1.get_current_key(), state2.get_current_key());

        match diff {
            Ordering::Less => {
                if let Err(e) = state1.skip_line(&mut writer, &input, &repr) {
                    writer.flush()?;
                    return Err(e);
                }
                state1.has_unpaired = true;
                state2.has_unpaired = true;
            }
            Ordering::Greater => {
                if let Err(e) = state2.skip_line(&mut writer, &input, &repr) {
                    writer.flush()?;
                    return Err(e);
                }
                state1.has_unpaired = true;
                state2.has_unpaired = true;
            }
            Ordering::Equal => {
                let next_line1 = match state1.extend(&input) {
                    Ok(line) => line,
                    Err(e) => {
                        writer.flush()?;
                        return Err(e);
                    }
                };
                let next_line2 = match state2.extend(&input) {
                    Ok(line) => line,
                    Err(e) => {
                        writer.flush()?;
                        return Err(e);
                    }
                };

                if settings.print_joined {
                    state1.combine(&mut writer, &state2, &repr)?;
                }

                state1.reset(next_line1);
                state2.reset(next_line2);
            }
        }
    }

    if let Err(e) = state1.finalize(&mut writer, &input, &repr) {
        writer.flush()?;
        return Err(e);
    }
    if let Err(e) = state2.finalize(&mut writer, &input, &repr) {
        writer.flush()?;
        return Err(e);
    }

    writer.flush()?;

    if state1.has_failed || state2.has_failed {
        show_error!("{}", translate!("join-error-input-not-sorted"));
        set_exit_code(1);
    }
    Ok(())
}

/// Check that keys for both files and for a particular file are not
/// contradictory and return the key index.
fn get_field_number(old: Option<usize>, new: usize) -> UResult<usize> {
    match old {
        // GNU prints the zero-based field numbers, the earlier one first.
        Some(old) if old != new => Err(USimpleError::new(
            1,
            translate!(
                "join-error-incompatible-fields",
                "field1" => old,
                "field2" => new
            ),
        )),
        _ => Ok(new),
    }
}

/// Largest zero-based field number GNU join keeps. GNU stores field numbers
/// in a signed long, so bigger values are lowered to this.
const MAX_FIELD: usize = c_long::MAX as usize - 1;

/// Parse the specified field string as a natural number and return
/// the zero-based field number.
fn parse_field_number(value: &str) -> UResult<usize> {
    // Like strtoul, skip leading blanks.
    let digits = value.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    match digits.parse::<usize>() {
        Ok(result) if result > 0 => Ok((result - 1).min(MAX_FIELD)),
        // Rust reports an overflow before it sees any trailing garbage.
        Err(e)
            if e.kind() == &IntErrorKind::PosOverflow
                && digits
                    .trim_start_matches('+')
                    .bytes()
                    .all(|b| b.is_ascii_digit()) =>
        {
            Ok(MAX_FIELD)
        }
        _ => Err(USimpleError::new(
            1,
            translate!("join-error-invalid-field-number", "value" => value.quote()),
        )),
    }
}

fn parse_file_number(value: &str) -> UResult<FileNum> {
    match value {
        "1" => Ok(FileNum::File1),
        "2" => Ok(FileNum::File2),
        value => Err(USimpleError::new(
            1,
            translate!("join-error-invalid-file-number-simple", "value" => value.quote()),
        )),
    }
}
