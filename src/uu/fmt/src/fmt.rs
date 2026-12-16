// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) PSKIP linebreak ostream parasplit tabwidth xanti xprefix

use clap::{Arg, ArgAction, ArgMatches, Command};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Stdout, Write, stdin, stdout};
use std::path::Path;
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError};
use uucore::show;
use uucore::translate;

use uucore::format_usage;

use linebreak::break_lines;
use parasplit::ParagraphStream;

mod linebreak;
mod parasplit;

#[derive(Debug, thiserror::Error)]
enum FmtError {
    #[error("{}", translate!("fmt-error-invalid-goal", "goal" => .0.quote()))]
    InvalidGoal(String),
    #[error("{}", translate!("fmt-error-goal-greater-than-width"))]
    GoalGreaterThanWidth,
    #[error("{}", translate!("fmt-error-invalid-width", "width" => .0.quote()))]
    InvalidWidth(String),
    #[error("{}", translate!("fmt-error-width-out-of-range", "width" => .0))]
    WidthOutOfRange(usize),
    #[error("{}", translate!("fmt-error-invalid-tabwidth", "tabwidth" => .0.quote()))]
    InvalidTabWidth(String),
    #[error("{}", translate!("fmt-error-first-option-width", "option" => .0))]
    FirstOptionWidth(char),
    #[error("{}", translate!("fmt-error-invalid-width-malformed", "width" => .0.quote()))]
    InvalidWidthMalformed(String),
}

impl From<FmtError> for Box<dyn uucore::error::UError> {
    fn from(err: FmtError) -> Self {
        USimpleError::new(1, err.to_string())
    }
}

const MAX_WIDTH: usize = 2500;
const DEFAULT_GOAL: usize = 70;
const DEFAULT_WIDTH: usize = 75;
// by default, goal is 93% of width
const DEFAULT_GOAL_TO_WIDTH_RATIO: usize = 93;
// When only --goal is given, GNU sets the maximum width to goal + 10.
const DEFAULT_GOAL_WIDTH_SLACK: usize = 10;

mod options {
    pub const CROWN_MARGIN: &str = "crown-margin";
    pub const TAGGED_PARAGRAPH: &str = "tagged-paragraph";
    pub const PRESERVE_HEADERS: &str = "preserve-headers";
    pub const SPLIT_ONLY: &str = "split-only";
    pub const UNIFORM_SPACING: &str = "uniform-spacing";
    pub const PREFIX: &str = "prefix";
    pub const SKIP_PREFIX: &str = "skip-prefix";
    pub const EXACT_PREFIX: &str = "exact-prefix";
    pub const EXACT_SKIP_PREFIX: &str = "exact-skip-prefix";
    pub const WIDTH: &str = "width";
    pub const GOAL: &str = "goal";
    pub const QUICK: &str = "quick";
    pub const TAB_WIDTH: &str = "tab-width";
    pub const FILES_OR_WIDTH: &str = "files";
    pub const FILES_AFTER_DASHES: &str = "files-after-dashes";
}

pub type FileOrStdReader = BufReader<Box<dyn Read + 'static>>;

pub struct FmtOptions {
    crown: bool,
    tagged: bool,
    mail: bool,
    split_only: bool,
    prefix: Option<String>,
    xprefix: bool,
    anti_prefix: Option<String>,
    xanti_prefix: bool,
    uniform: bool,
    quick: bool,
    width: usize,
    goal: usize,
    tabwidth: usize,
}

impl FmtOptions {
    fn from_matches(matches: &ArgMatches) -> UResult<Self> {
        let mut tagged = matches.get_flag(options::TAGGED_PARAGRAPH);
        let mut crown = matches.get_flag(options::CROWN_MARGIN);

        let mail = matches.get_flag(options::PRESERVE_HEADERS);
        let uniform = matches.get_flag(options::UNIFORM_SPACING);
        let quick = matches.get_flag(options::QUICK);
        let split_only = matches.get_flag(options::SPLIT_ONLY);

        if crown {
            tagged = false;
        }
        if split_only {
            crown = false;
            tagged = false;
        }

        let xprefix = matches.get_flag(options::EXACT_PREFIX);
        let xanti_prefix = matches.get_flag(options::EXACT_SKIP_PREFIX);

        let prefix = matches.get_one::<String>(options::PREFIX).cloned();
        let anti_prefix = matches.get_one::<String>(options::SKIP_PREFIX).cloned();

        let width_opt = extract_width(matches)?;
        let goal_opt_str = matches.get_one::<String>(options::GOAL);
        let goal_opt = if let Some(goal_str) = goal_opt_str {
            let goal = goal_str
                .parse::<usize>()
                .map_err(|_| FmtError::InvalidGoal(goal_str.clone()))?;
            Some(goal)
        } else {
            None
        };

        let (width, goal) = match (width_opt, goal_opt) {
            (Some(w), Some(g)) => {
                if g > w {
                    return Err(FmtError::GoalGreaterThanWidth.into());
                }
                (w, g)
            }
            (Some(0), None) => {
                // Only allow a goal of zero if the width is set to be zero
                (0, 0)
            }
            (Some(w), None) => {
                let g = match w.checked_mul(DEFAULT_GOAL_TO_WIDTH_RATIO) {
                    Some(result) => (result / 100).max(1),
                    None => { Err(FmtError::InvalidWidth(w.to_string())) }?,
                };
                (w, g)
            }
            (None, Some(g)) => {
                if g > DEFAULT_WIDTH {
                    return Err(FmtError::GoalGreaterThanWidth.into());
                }
                let w = g + DEFAULT_GOAL_WIDTH_SLACK;
                (w, g)
            }
            (None, None) => (DEFAULT_WIDTH, DEFAULT_GOAL),
        };
        debug_assert!(
            width >= goal,
            "GOAL {goal} should not be greater than WIDTH {width} when given {width_opt:?} and {goal_opt:?}."
        );

        if width > MAX_WIDTH {
            return Err(FmtError::WidthOutOfRange(width).into());
        }

        #[expect(clippy::unwrap_used, reason = "clap provides default width")]
        let tabwidth_str = matches.get_one::<String>(options::TAB_WIDTH).unwrap();
        let tabwidth = tabwidth_str
            .parse::<usize>()
            .map_err(|_| FmtError::InvalidTabWidth(tabwidth_str.to_owned()))?
            .clamp(1, usize::MAX);

        Ok(Self {
            crown,
            tagged,
            mail,
            split_only,
            prefix,
            xprefix,
            anti_prefix,
            xanti_prefix,
            uniform,
            quick,
            width,
            goal,
            tabwidth,
        })
    }
}

/// Process the content of a file and format it according to the provided options.
///
/// # Arguments
///
/// * `file_name` - The name of the file to process. A value of "-" represents the standard input.
/// * `fmt_opts` - A reference to a `FmtOptions` struct containing the formatting options.
/// * `ostream` - A mutable reference to a `BufWriter` wrapping the standard output.
///
/// # Returns
///
/// A `UResult<()>` indicating success or failure.
fn process_file(
    file_name: &OsString,
    fmt_opts: &FmtOptions,
    ostream: &mut BufWriter<Stdout>,
) -> UResult<()> {
    let mut fp = FileOrStdReader::new(if file_name == "-" {
        Box::new(stdin())
    } else {
        let path = Path::new(file_name);
        // Like GNU fmt, report a file that can't be read and go on with the next one.
        let f = match File::open(path) {
            Ok(f) => f,
            Err(e) => {
                show!(e.map_err_context(
                    || translate!("fmt-error-cannot-open-for-reading", "file" => path.quote())
                ));
                return Ok(());
            }
        };
        // A read may succeed on a UFS directory on DragonFly BSD and NetBSD.
        // FreeBSD also permits this on supported filesystems for root when
        // security.bsd.allow_read_dir is enabled (see read(2)). Wasmtime's
        // WASI Preview 1 fd_read can return EBADF for a directory. Check the
        // file type here so fmt consistently reports "Is a directory".
        #[cfg(any(
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd",
            all(target_os = "wasi", target_env = "p1")
        ))]
        if f.metadata().is_ok_and(|m| m.is_dir()) {
            show!(USimpleError::new(
                1,
                translate!("fmt-error-reading-is-directory", "file" => path.quote())
            ));
            return Ok(());
        }
        Box::new(f)
    });

    let mut p_stream = ParagraphStream::new(fmt_opts, &mut fp);
    let mut cut_output = Vec::new();
    while let Some(para_result) = p_stream.next() {
        match para_result {
            Err(parasplit::ParagraphStreamError::IoError(e)) => {
                show!(e.map_err_context(
                    || translate!("fmt-error-read", "file" => Path::new(file_name).quote())
                ));
                break;
            }
            Err(parasplit::ParagraphStreamError::NoFormatLine(nfl)) => {
                ostream
                    .write_all(&nfl.line)
                    .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?;
                if nfl.newline {
                    ostream
                        .write_all(b"\n")
                        .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?;
                }
            }
            Ok(para) if para.cut => {
                // Hold back the last line; the next paragraph formats it again with the rest.
                cut_output.clear();
                break_lines(&para, fmt_opts, &mut cut_output)
                    .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?;
                cut_output.pop();
                let last_line = cut_output
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map_or(cut_output.len(), |i| i + 1);
                ostream
                    .write_all(&cut_output[..last_line])
                    .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?;
                if last_line == cut_output.len() {
                    ostream
                        .write_all(b"\n")
                        .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?;
                }
                p_stream.continue_with(cut_output.split_off(last_line));
            }
            Ok(para) => break_lines(&para, fmt_opts, ostream)
                .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?,
        }
    }

    // flush the output after each file
    ostream
        .flush()
        .map_err_context(|| translate!("fmt-error-failed-to-write-output"))?;

    Ok(())
}

/// Extract the file names from the positional arguments, ignoring any negative width in the first
/// position.
///
/// # Returns
/// A `UResult<()>` with the file names, or an error if one of the file names could not be parsed
/// (e.g., it is given as a negative number not in the first argument and not after a --
fn extract_files(matches: &ArgMatches) -> UResult<Vec<OsString>> {
    let in_first_pos = matches
        .index_of(options::FILES_OR_WIDTH)
        .is_some_and(|x| x == 1);
    let is_width = |s: &str| s.starts_with('-') && s.parse::<isize>().is_ok_and(|w| w <= 0);

    let files: UResult<Vec<OsString>> = matches
        .get_many::<OsString>(options::FILES_OR_WIDTH)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, x)| {
            let x_str = x.to_string_lossy();
            if is_width(&x_str) {
                if in_first_pos && i == 0 {
                    None
                } else {
                    let first_num = x_str
                        .chars()
                        .nth(1)
                        .expect("a negative number should be at least two characters long");
                    Some(Err(FmtError::FirstOptionWidth(first_num).into()))
                }
            } else {
                Some(Ok(x.clone()))
            }
        })
        .chain(
            matches
                .get_many::<OsString>(options::FILES_AFTER_DASHES)
                .into_iter()
                .flatten()
                .map(|x| Ok(x.clone())),
        )
        .collect();

    if files.as_ref().is_ok_and(Vec::is_empty) {
        Ok(vec![OsString::from("-")])
    } else {
        files
    }
}

fn extract_width(matches: &ArgMatches) -> UResult<Option<usize>> {
    let width_opt = matches.get_one::<String>(options::WIDTH);
    if let Some(width_str) = width_opt {
        return if let Ok(width) = width_str.parse::<usize>() {
            Ok(Some(width))
        } else {
            Err(FmtError::InvalidWidth(width_str.clone()).into())
        };
    }

    if let Some(width_arg) = matches.get_one::<OsString>(options::FILES_OR_WIDTH)
        && Some(1) == matches.index_of(options::FILES_OR_WIDTH)
    {
        let width_str = width_arg.to_string_lossy();
        if let Some(num) = width_str.strip_prefix('-') {
            Ok(num.parse::<usize>().ok())
        } else {
            // will be treated as a file name
            Ok(None)
        }
    } else {
        Ok(None)
    }
}

/// Keep a leading `=` in an attached short prefix value. Clap consumes it as
/// an option/value separator, whereas fmt treats it as part of the prefix.
fn preserve_prefix_equals(args: &mut [OsString]) -> UResult<()> {
    let app = uu_app();
    let flags: Vec<_> = app
        .get_arguments()
        .filter(|arg| matches!(arg.get_action(), ArgAction::SetTrue))
        .filter_map(Arg::get_short)
        .filter(char::is_ascii)
        .map(|short| short as u8)
        .collect();
    for arg in args.iter_mut().skip(1) {
        if arg == "--" {
            break;
        }
        let bytes = arg.as_encoded_bytes();
        let Some(short) = bytes.strip_prefix(b"-") else {
            continue;
        };
        for (index, option) in short.iter().enumerate() {
            match option {
                b'p' | b'P' => {
                    if short.get(index + 1) == Some(&b'=') {
                        let mut value = bytes.to_vec();
                        value.insert(index + 2, b'=');
                        *arg = uucore::os_str_from_bytes(&value)?.to_os_string();
                    }
                    break;
                }
                option if flags.contains(option) => {}
                // Another option may consume the remainder as its value.
                _ => break,
            }
        }
    }
    Ok(())
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let mut args: Vec<_> = args.collect();

    // Warn the user if it looks like we're trying to pass a number in the first
    // argument with non-numeric characters
    if let Some(first_arg) = args.get(1) {
        let first_arg = first_arg.to_string_lossy();
        let malformed_number = first_arg.starts_with('-')
            && first_arg.chars().nth(1).is_some_and(|c| c.is_ascii_digit())
            && first_arg.chars().skip(2).any(|c| !c.is_ascii_digit());
        if malformed_number {
            return Err(FmtError::InvalidWidthMalformed(
                // strip 1st -
                first_arg[1..].to_string(),
            )
            .into());
        }
    }

    preserve_prefix_equals(&mut args)?;
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), &args)?;

    let files = extract_files(&matches)?;

    let fmt_opts = FmtOptions::from_matches(&matches)?;

    let mut ostream = BufWriter::new(stdout());

    for file_name in &files {
        process_file(file_name, &fmt_opts, &mut ostream)?;
    }

    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("fmt")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("fmt"))
        .about(translate!("fmt-about"))
        .override_usage(format_usage(&translate!("fmt-usage")))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::CROWN_MARGIN)
                .short('c')
                .long(options::CROWN_MARGIN)
                .help(translate!("fmt-crown-margin-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::TAGGED_PARAGRAPH)
                .short('t')
                .long("tagged-paragraph")
                .help(translate!("fmt-tagged-paragraph-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PRESERVE_HEADERS)
                .short('m')
                .long("preserve-headers")
                .help(translate!("fmt-preserve-headers-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::SPLIT_ONLY)
                .short('s')
                .long("split-only")
                .help(translate!("fmt-split-only-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::UNIFORM_SPACING)
                .short('u')
                .long("uniform-spacing")
                .help(translate!("fmt-uniform-spacing-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PREFIX)
                .short('p')
                .long("prefix")
                .help(translate!("fmt-prefix-help"))
                .value_name("PREFIX"),
        )
        .arg(
            Arg::new(options::SKIP_PREFIX)
                .short('P')
                .long("skip-prefix")
                .help(translate!("fmt-skip-prefix-help"))
                .value_name("PSKIP"),
        )
        .arg(
            Arg::new(options::EXACT_PREFIX)
                .short('x')
                .long("exact-prefix")
                .help(translate!("fmt-exact-prefix-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::EXACT_SKIP_PREFIX)
                .short('X')
                .long("exact-skip-prefix")
                .help(translate!("fmt-exact-skip-prefix-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::WIDTH)
                .short('w')
                .long("width")
                .help(translate!("fmt-width-help"))
                // We must accept invalid values if they are overridden later. This is not supported by clap, so accept all strings instead.
                .value_name("WIDTH"),
        )
        .arg(
            Arg::new(options::GOAL)
                .short('g')
                .long("goal")
                .help(translate!("fmt-goal-help"))
                // We must accept invalid values if they are overridden later. This is not supported by clap, so accept all strings instead.
                .value_name("GOAL"),
        )
        .arg(
            Arg::new(options::QUICK)
                .short('q')
                .long("quick")
                .help(translate!("fmt-quick-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::TAB_WIDTH)
                .short('T')
                .long("tab-width")
                .help(translate!("fmt-tab-width-help"))
                .default_value("8")
                .value_name("TABWIDTH"),
        )
        .arg(
            Arg::new(options::FILES_OR_WIDTH)
                .action(ArgAction::Append)
                .value_name("FILES")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .allow_negative_numbers(true),
        )
        .arg(
            Arg::new(options::FILES_AFTER_DASHES)
                .action(ArgAction::Append)
                .value_parser(clap::value_parser!(OsString))
                .last(true)
                .hide(true),
        )
}

#[cfg(test)]
mod tests {
    use crate::uu_app;
    use crate::{extract_files, extract_width};

    #[test]
    fn parse_negative_width() {
        let matches = uu_app()
            .try_get_matches_from(vec!["fmt", "-3", "some-file"])
            .unwrap();

        assert_eq!(extract_files(&matches).unwrap(), vec!["some-file"]);
        assert_eq!(extract_width(&matches).ok(), Some(Some(3)));
    }

    #[test]
    fn parse_width_as_arg() {
        let matches = uu_app()
            .try_get_matches_from(vec!["fmt", "-w3", "some-file"])
            .unwrap();

        assert_eq!(extract_files(&matches).unwrap(), vec!["some-file"]);
        assert_eq!(extract_width(&matches).ok(), Some(Some(3)));
    }

    #[test]
    fn parse_no_args() {
        let matches = uu_app().try_get_matches_from(vec!["fmt"]).unwrap();

        assert_eq!(extract_files(&matches).unwrap(), vec!["-"]);
        assert_eq!(extract_width(&matches).ok(), Some(None));
    }

    #[test]
    fn parse_just_file_name() {
        let matches = uu_app()
            .try_get_matches_from(vec!["fmt", "some-file"])
            .unwrap();

        assert_eq!(extract_files(&matches).unwrap(), vec!["some-file"]);
        assert_eq!(extract_width(&matches).ok(), Some(None));
    }

    #[test]
    fn parse_with_both_widths_positional_first() {
        let matches = uu_app()
            .try_get_matches_from(vec!["fmt", "-10", "-w3", "some-file"])
            .unwrap();

        assert_eq!(extract_files(&matches).unwrap(), vec!["some-file"]);
        assert_eq!(extract_width(&matches).ok(), Some(Some(3)));
    }

    #[cfg(unix)]
    #[test]
    fn preserve_equals_before_non_utf8_prefix() {
        use super::preserve_prefix_equals;
        use std::ffi::OsString;
        use std::os::unix::ffi::{OsStrExt, OsStringExt};

        for (input, expected) in [
            (b"-p=\xff".as_slice(), b"-p==\xff".as_slice()),
            (b"-uP=\xff".as_slice(), b"-uP==\xff".as_slice()),
        ] {
            let mut args = vec![OsString::from("fmt"), OsString::from_vec(input.to_vec())];
            preserve_prefix_equals(&mut args).unwrap();
            assert_eq!(args[1].as_bytes(), expected);
        }
    }
}
