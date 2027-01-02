// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) delim mkdelim pairable

use std::cmp::Ordering;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write, stderr};
use uucore::error::{FromIo, UResult, USimpleError};
use uucore::format_usage;
use uucore::i18n::collator::{
    locale_cmp, locale_collator_options, should_use_locale_collation, try_init_collator,
};
use uucore::line_ending::LineEnding;
use uucore::quoting_style::locale_aware_shell_escape;
use uucore::translate;

use clap::{Arg, ArgAction, ArgMatches, Command};

mod options {
    pub const COLUMN_1: &str = "1";
    pub const COLUMN_2: &str = "2";
    pub const COLUMN_3: &str = "3";
    pub const DELIMITER: &str = "output-delimiter";
    pub const DELIMITER_DEFAULT: &str = "\t";
    pub const FILE_1: &str = "FILE1";
    pub const FILE_2: &str = "FILE2";
    pub const TOTAL: &str = "total";
    pub const ZERO_TERMINATED: &str = "zero-terminated";
    pub const CHECK_ORDER: &str = "check-order";
    pub const NO_CHECK_ORDER: &str = "nocheck-order";
}

#[derive(Debug, Clone, Copy)]
enum FileNumber {
    One,
    Two,
}

impl FileNumber {
    fn as_str(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum CheckOrder {
    Never,
    Always,
    IfDiffer,
}

struct OrderChecker {
    last_line: Vec<u8>,
    file_num: FileNumber,
    mode: CheckOrder,
    has_error: bool,
    use_locale: bool,
    line_ending: u8,
}

/// Compare two lines the way the input was ordered.
///
/// `sort` orders with the locale collation, and so do `join` and `ls`. Reading
/// that order back with a byte comparison rejects input that is in order and
/// puts lines in the wrong column, so `comm` has to measure it the same way.
///
/// The terminator is not part of the line: an empty line sorts before a tab,
/// even though a newline byte sorts after a tab byte.
fn line_cmp(a: &[u8], b: &[u8], line_ending: u8, use_locale: bool) -> Ordering {
    let a = a.strip_suffix(&[line_ending]).unwrap_or(a);
    let b = b.strip_suffix(&[line_ending]).unwrap_or(b);
    if use_locale {
        locale_cmp(a, b)
    } else {
        a.cmp(b)
    }
}

// Unlike `std::io::Stdin`, this does not read EBADF as end of file.
#[cfg(not(windows))]
type StdinReader = BufReader<uucore::io::StdinRaw>;
#[cfg(windows)]
type StdinReader = io::StdinLock<'static>;

enum Input {
    Stdin(StdinReader),
    FileIn(BufReader<File>),
}

impl Input {
    fn stdin() -> Self {
        #[cfg(not(windows))]
        let stdin = BufReader::new(uucore::io::StdinRaw::new());
        #[cfg(windows)]
        let stdin = io::stdin().lock();
        Self::Stdin(stdin)
    }

    fn from_file(f: File) -> Self {
        Self::FileIn(BufReader::new(f))
    }
}

struct LineReader {
    line_ending: LineEnding,
    input: Input,
}

impl LineReader {
    fn new(input: Input, line_ending: LineEnding) -> Self {
        Self { line_ending, input }
    }

    fn read_line(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        let line_ending = self.line_ending.into();

        let result = match &mut self.input {
            Input::Stdin(r) => r.read_until(line_ending, buf),
            Input::FileIn(r) => r.read_until(line_ending, buf),
        };

        if !buf.ends_with(&[line_ending]) {
            buf.push(line_ending);
        }

        result
    }
}

impl OrderChecker {
    fn new(file_num: FileNumber, mode: CheckOrder, use_locale: bool, line_ending: u8) -> Self {
        Self {
            last_line: Vec::new(),
            file_num,
            mode,
            has_error: false,
            use_locale,
            line_ending,
        }
    }

    fn verify_order(&mut self, current_line: &[u8], files_differ: bool) -> bool {
        if self.mode == CheckOrder::IfDiffer && !files_differ {
            self.last_line.clear();
            self.last_line.extend_from_slice(current_line);
            return true;
        }

        if self.last_line.is_empty() {
            self.last_line.extend_from_slice(current_line);
            return true;
        }

        let is_ordered = line_cmp(
            current_line,
            &self.last_line,
            self.line_ending,
            self.use_locale,
        ) != Ordering::Less;
        if !is_ordered && !self.has_error {
            let _ = writeln!(
                stderr(),
                "{}",
                translate!("comm-error-file-not-sorted", "file_num" => self.file_num.as_str())
            );
            self.has_error = true;
        }

        self.last_line.clear();
        self.last_line.extend_from_slice(current_line);
        is_ordered || self.mode != CheckOrder::Always
    }
}

fn write_line_with_delimiter<W: Write>(writer: &mut W, delim: &[u8], line: &[u8]) -> UResult<()> {
    writer
        .write_all(delim)
        .map_err_context(|| translate!("comm-error-write"))?;
    writer
        .write_all(line)
        .map_err_context(|| translate!("comm-error-write"))?;
    Ok(())
}

fn comm(
    a: &mut LineReader,
    // `None` for `comm - -`, which reads both files from the one buffer in `a`.
    b: &mut Option<LineReader>,
    filename1: &OsString,
    filename2: &OsString,
    delim: &[u8],
    opts: &ArgMatches,
) -> UResult<()> {
    // Hoist clap lookups out of the per-line loop.
    let print_col_1 = !opts.get_flag(options::COLUMN_1);
    let print_col_2 = !opts.get_flag(options::COLUMN_2);
    let print_col_3 = !opts.get_flag(options::COLUMN_3);
    let width_col_1 = usize::from(print_col_1);
    let width_col_2 = usize::from(print_col_2);

    let delim_col_2 = delim.repeat(width_col_1);
    let delim_col_3 = delim.repeat(width_col_1 + width_col_2);

    let mut writer = BufWriter::new(io::stdout().lock());

    let ra = &mut Vec::new();
    let mut na = a
        .read_line(ra)
        .map_err_context(|| locale_aware_shell_escape(filename1))?;
    let rb = &mut Vec::new();
    let mut nb = b
        .as_mut()
        .unwrap_or(a)
        .read_line(rb)
        .map_err_context(|| locale_aware_shell_escape(filename2))?;

    let mut total_col_1: u64 = 0;
    let mut total_col_2: u64 = 0;
    let mut total_col_3: u64 = 0;

    let mode = if opts.get_flag(options::CHECK_ORDER) {
        CheckOrder::Always
    } else if opts.get_flag(options::NO_CHECK_ORDER) {
        CheckOrder::Never
    } else {
        CheckOrder::IfDiffer
    };

    let use_locale = should_use_locale_collation();
    let line_ending = a.line_ending.into();
    let mut checker1 = OrderChecker::new(FileNumber::One, mode, use_locale, line_ending);
    let mut checker2 = OrderChecker::new(FileNumber::Two, mode, use_locale, line_ending);
    let mut files_differ = false;
    let mut input_error = false;

    while na != 0 || nb != 0 {
        let ord = match (na, nb) {
            (0, _) => Ordering::Greater,
            (_, 0) => Ordering::Less,
            (_, _) => line_cmp(ra, rb, line_ending, use_locale),
        };

        if ord != Ordering::Equal {
            files_differ = true;
        }

        match ord {
            Ordering::Less => {
                if mode != CheckOrder::Never && !checker1.verify_order(ra, files_differ) {
                    break;
                }
                if print_col_1 {
                    writer
                        .write_all(ra)
                        .map_err_context(|| translate!("comm-error-write"))?;
                }
                ra.clear();
                na = a
                    .read_line(ra)
                    .map_err_context(|| locale_aware_shell_escape(filename1))?;
                total_col_1 += 1;
            }
            Ordering::Greater => {
                if mode != CheckOrder::Never && !checker2.verify_order(rb, files_differ) {
                    break;
                }
                if print_col_2 {
                    write_line_with_delimiter(&mut writer, &delim_col_2, rb)?;
                }
                rb.clear();
                nb = b
                    .as_mut()
                    .unwrap_or(a)
                    .read_line(rb)
                    .map_err_context(|| locale_aware_shell_escape(filename2))?;
                total_col_2 += 1;
            }
            Ordering::Equal => {
                if mode != CheckOrder::Never
                    && (!checker1.verify_order(ra, files_differ)
                        || !checker2.verify_order(rb, files_differ))
                {
                    break;
                }
                if print_col_3 {
                    write_line_with_delimiter(&mut writer, &delim_col_3, ra)?;
                }
                ra.clear();
                rb.clear();
                na = a
                    .read_line(ra)
                    .map_err_context(|| locale_aware_shell_escape(filename1))?;
                nb = b
                    .as_mut()
                    .unwrap_or(a)
                    .read_line(rb)
                    .map_err_context(|| locale_aware_shell_escape(filename2))?;
                total_col_3 += 1;

                // Both files moved on. With --check-order, look at file 1
                // first, so it is the one reported when both new lines are
                // out of order.
                if mode == CheckOrder::Always
                    && ((na != 0 && !checker1.verify_order(ra, files_differ))
                        || (nb != 0 && !checker2.verify_order(rb, files_differ)))
                {
                    break;
                }
            }
        }

        // Track if we've seen any order errors
        if (checker1.has_error || checker2.has_error) && !input_error && mode != CheckOrder::Always
        {
            input_error = true;
        }
    }

    // With --check-order the comparison stops at the first unsorted line, so
    // there is no total to report.
    let stopped_early = mode == CheckOrder::Always && (checker1.has_error || checker2.has_error);

    if opts.get_flag(options::TOTAL) && !stopped_early {
        let line_ending = LineEnding::from_zero_flag(opts.get_flag(options::ZERO_TERMINATED));
        let totals = [total_col_1, total_col_2, total_col_3]
            .map(|total| [total.to_string().as_bytes(), delim].concat())
            .concat();
        writer
            .write_all(&totals)
            .and_then(|()| write!(writer, "{}{line_ending}", translate!("comm-total")))
            .map_err_context(|| translate!("comm-error-write"))?;
    }

    writer
        .flush()
        .map_err_context(|| translate!("comm-error-write"))?;

    if mode != CheckOrder::Never && (checker1.has_error || checker2.has_error) {
        // Print the input error message once at the end
        if input_error {
            let _ = writeln!(stderr(), "{}", translate!("comm-error-input-not-sorted"));
        }
        Err(USimpleError::new(1, ""))
    } else {
        Ok(())
    }
}

fn open_file(name: &OsString, line_ending: LineEnding) -> io::Result<LineReader> {
    if name == "-" {
        Ok(LineReader::new(Input::stdin(), line_ending))
    } else {
        // some platforms shows different read error
        // try to override the error message, but failure of it is not serious
        #[cfg(any(target_os = "wasi", windows))]
        if std::fs::metadata(name).is_ok_and(|m| m.is_dir()) {
            return Err(io::Error::other(translate!("comm-error-is-directory")));
        }
        let f = File::open(name)?;
        Ok(LineReader::new(Input::from_file(f), line_ending))
    }
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let _ = try_init_collator(locale_collator_options());

    let line_ending = LineEnding::from_zero_flag(matches.get_flag(options::ZERO_TERMINATED));
    let filename1 = matches.get_one::<OsString>(options::FILE_1).unwrap();
    let filename2 = matches.get_one::<OsString>(options::FILE_2).unwrap();
    let mut f1 = open_file(filename1, line_ending)
        .map_err_context(|| locale_aware_shell_escape(filename1))?;
    let mut f2 = if filename1 == "-" && filename2 == "-" {
        None
    } else {
        Some(
            open_file(filename2, line_ending)
                .map_err_context(|| locale_aware_shell_escape(filename2))?,
        )
    };

    // Due to default_value(), there must be at least one value here, thus unwrap() must not panic.
    let all_delimiters = matches
        .get_many::<OsString>(options::DELIMITER)
        .unwrap()
        .cloned()
        .collect::<Vec<_>>();
    for delim in &all_delimiters[1..] {
        // Note that this check is very different from ".conflicts_with_self(true).action(ArgAction::Set)",
        // as this accepts duplicate *identical* arguments.
        if delim != &all_delimiters[0] {
            // Note: This intentionally deviate from the GNU error message by inserting the word "conflicting".
            return Err(USimpleError::new(
                1,
                translate!("comm-error-multiple-conflicting-delimiters"),
            ));
        }
    }
    let delim = match all_delimiters[0].as_encoded_bytes() {
        b"" => b"\0",
        delim => delim,
    };

    comm(&mut f1, &mut f2, filename1, filename2, delim, &matches)
}

pub fn uu_app() -> Command {
    Command::new("comm")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("comm"))
        .about(translate!("comm-about"))
        .override_usage(format_usage(&translate!("comm-usage")))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::COLUMN_1)
                .short('1')
                .help(translate!("comm-help-column-1"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::COLUMN_2)
                .short('2')
                .help(translate!("comm-help-column-2"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::COLUMN_3)
                .short('3')
                .help(translate!("comm-help-column-3"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::DELIMITER)
                .long(options::DELIMITER)
                .help(translate!("comm-help-delimiter"))
                .value_name("STR")
                .default_value(options::DELIMITER_DEFAULT)
                .value_parser(clap::value_parser!(OsString))
                .allow_hyphen_values(true)
                .action(ArgAction::Append)
                .hide_default_value(true),
        )
        .arg(
            Arg::new(options::ZERO_TERMINATED)
                .long(options::ZERO_TERMINATED)
                .short('z')
                .overrides_with(options::ZERO_TERMINATED)
                .help(translate!("comm-help-zero-terminated"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FILE_1)
                .required(true)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::FILE_2)
                .required(true)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::TOTAL)
                .long(options::TOTAL)
                .help(translate!("comm-help-total"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::CHECK_ORDER)
                .long(options::CHECK_ORDER)
                .help(translate!("comm-help-check-order"))
                .overrides_with(options::NO_CHECK_ORDER)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::NO_CHECK_ORDER)
                .long(options::NO_CHECK_ORDER)
                .help(translate!("comm-help-no-check-order"))
                .overrides_with(options::CHECK_ORDER)
                .action(ArgAction::SetTrue),
        )
}
