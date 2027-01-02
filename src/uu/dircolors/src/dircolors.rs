// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) dircolors eightbit fnmatch setenv colorterm disp cshell

use std::borrow::Borrow;
use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, ErrorKind, Write};
use std::path::Path;

use clap::{Arg, ArgAction, Command};
use uucore::colors::{FILE_ATTRIBUTE_CODES, FILE_COLORS, FILE_TYPES, TERMS};
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError, UUsageError, strip_errno};
use uucore::translate;

use uucore::{format_usage, parser::parse_glob};

mod options {
    pub const BOURNE_SHELL: &str = "bourne-shell";
    pub const C_SHELL: &str = "c-shell";
    pub const PRINT_DATABASE: &str = "print-database";
    pub const PRINT_LS_COLORS: &str = "print-ls-colors";
    pub const FILE: &str = "FILE";
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OutputFmt {
    Shell,
    CShell,
    Display,
}

fn guess_syntax<T: AsRef<Path>>(path: T) -> Option<OutputFmt> {
    let shell_path = path.as_ref();

    if shell_path.as_os_str().is_empty() {
        return None;
    }

    let is_cshell = |name| name == "csh" || name == "tcsh";

    if shell_path.file_name().is_some_and(is_cshell) {
        Some(OutputFmt::CShell)
    } else {
        Some(OutputFmt::Shell)
    }
}

fn get_colors_format_strings(fmt: OutputFmt) -> (String, String) {
    let prefix = match fmt {
        OutputFmt::Shell => "LS_COLORS='".to_string(),
        OutputFmt::CShell => "setenv LS_COLORS '".to_string(),
        OutputFmt::Display => String::new(),
    };

    let suffix = match fmt {
        OutputFmt::Shell => "';\nexport LS_COLORS".to_string(),
        OutputFmt::CShell => "'".to_string(),
        OutputFmt::Display => String::new(),
    };

    (prefix, suffix)
}

fn generate_type_output(fmt: OutputFmt) -> String {
    match fmt {
        OutputFmt::Display => FILE_TYPES
            .iter()
            .map(|&(_, key, val)| format!("\x1b[{val}m{key}\t{val}\x1b[0m"))
            .collect::<Vec<String>>()
            .join("\n"),
        _ => {
            // Existing logic for other formats
            FILE_TYPES
                .iter()
                .map(|&(_, v1, v2)| format!("{v1}={v2}"))
                .collect::<Vec<String>>()
                .join(":")
        }
    }
}

/// The built-in database is guarded by `COLORTERM ?*` followed by one `TERM`
/// entry per known terminal. Those entries only take effect when one of them
/// matches the environment, so reproduce that check before emitting anything.
fn builtin_database_applies() -> bool {
    let (term, colorterm) = term_and_colorterm();
    !colorterm.is_empty() || TERMS.iter().any(|pattern| term.fnmatch(pattern))
}

/// `TERM` (defaulting to "none") and `COLORTERM` (defaulting to empty).
fn term_and_colorterm() -> (String, String) {
    let term = env::var("TERM").unwrap_or_else(|_| "none".to_owned());
    let colorterm = env::var("COLORTERM").unwrap_or_default();
    (term, colorterm)
}

fn generate_ls_colors(fmt: OutputFmt, sep: &str) -> String {
    if !builtin_database_applies() {
        let (prefix, suffix) = get_colors_format_strings(fmt);
        return format!("{prefix}{suffix}");
    }
    if let OutputFmt::Display = fmt {
        let mut display_parts = vec![];
        let type_output = generate_type_output(fmt);
        display_parts.push(type_output);
        for &(extension, code) in FILE_COLORS {
            let prefix = if extension.starts_with('*') { "" } else { "*" };
            let formatted_extension = format!("\x1b[{code}m{prefix}{extension}\t{code}\x1b[0m");
            display_parts.push(formatted_extension);
        }
        display_parts.join("\n")
    } else {
        // existing logic for other formats
        let mut parts = vec![];
        for &(extension, code) in FILE_COLORS {
            let prefix = if extension.starts_with('*') { "" } else { "*" };
            let formatted_extension = format!("{prefix}{extension}");
            parts.push(format!("{formatted_extension}={code}"));
        }
        let (prefix, suffix) = get_colors_format_strings(fmt);
        let ls_colors = parts.join(sep);
        format!("{prefix}{}:{ls_colors}:{suffix}", generate_type_output(fmt))
    }
}

fn read_lines<R: BufRead>(reader: R, path: &Path) -> UResult<Vec<String>> {
    let mut lines = Vec::new();
    for line in reader.lines() {
        match line {
            Ok(line) => lines.push(line),
            Err(e) if e.kind() == ErrorKind::InvalidData => break,
            Err(e) => {
                return Err(USimpleError::new(
                    1,
                    translate!("dircolors-error-read", "path" => path.maybe_quote(), "error" => strip_errno(&e)),
                ));
            }
        }
    }
    Ok(lines)
}

fn write_stdout(output: &str) -> UResult<()> {
    let mut out = BufWriter::new(uucore::io::stdout_line());

    writeln!(out, "{output}")
        .and_then(|()| out.flush())
        .map_err_context(|| translate!("common-write-error"))
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let files = matches
        .get_many::<OsString>(options::FILE)
        .map_or(vec![], Iterator::collect);

    // clap provides .conflicts_with / .conflicts_with_all, but we want to
    // manually handle conflicts so we can match the output of GNU coreutils
    if (matches.get_flag(options::C_SHELL) || matches.get_flag(options::BOURNE_SHELL))
        && (matches.get_flag(options::PRINT_DATABASE) || matches.get_flag(options::PRINT_LS_COLORS))
    {
        return Err(UUsageError::new(
            1,
            translate!("dircolors-error-shell-and-output-exclusive"),
        ));
    }

    if matches.get_flag(options::PRINT_DATABASE) && matches.get_flag(options::PRINT_LS_COLORS) {
        return Err(UUsageError::new(
            1,
            translate!("dircolors-error-print-database-and-ls-colors-exclusive"),
        ));
    }

    if matches.get_flag(options::PRINT_DATABASE) {
        if !files.is_empty() {
            return Err(UUsageError::new(
                1,
                translate!("dircolors-error-extra-operand-print-database", "operand" => files[0].quote()),
            ));
        }

        write_stdout(&generate_dircolors_config())?;
        return Ok(());
    }

    let out_format = if matches.get_flag(options::C_SHELL) {
        OutputFmt::CShell
    } else if matches.get_flag(options::BOURNE_SHELL) {
        OutputFmt::Shell
    } else if matches.get_flag(options::PRINT_LS_COLORS) {
        OutputFmt::Display
    } else {
        env::var_os("SHELL")
            .and_then(|path| guess_syntax(&path))
            .ok_or_else(|| {
                USimpleError::new(1, translate!("dircolors-error-no-shell-environment"))
            })?
    };

    let colors = match files.as_slice() {
        [] => generate_ls_colors(out_format, ":"),
        [_file_arg, extra, ..] => {
            return Err(UUsageError::new(
                1,
                translate!("dircolors-error-extra-operand", "operand" => extra.quote()),
            ));
        }
        [file_arg] => {
            let result = if *file_arg == "-" {
                // For example, for echo "owt 40;33"|dircolors -b -
                #[cfg(not(windows))]
                let lines =
                    read_lines(BufReader::new(uucore::io::StdinRaw::new()), Path::new("-"))?;
                #[cfg(windows)]
                let lines = read_lines(std::io::stdin().lock(), Path::new("-"))?;
                parse(lines, out_format, "-")
            } else {
                let path = Path::new(&file_arg);
                // Windows detects a directory as error of open instead of read
                let file = File::open(path).map_err(|e| {
                    if cfg!(windows) && path.is_dir() {
                        USimpleError::new(
                            1,
                            translate!("dircolors-error-read-directory", "path" => path.maybe_quote()),
                        )
                    } else {
                        e.map_err_context(|| path.maybe_quote().to_string())
                    }
                })?;
                let lines = read_lines(BufReader::new(file), path)?;
                parse(lines, out_format, &path.to_string_lossy())
            };

            result.map_err(|s| USimpleError::new(1, s))?
        }
    };

    // Print nothing at all when no entry applies
    if !(colors.is_empty() && out_format == OutputFmt::Display) {
        write_stdout(&colors)?;
    }
    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("dircolors")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("dircolors"))
        .about(translate!("dircolors-about"))
        .after_help(translate!("dircolors-after-help"))
        .override_usage(format_usage(&translate!("dircolors-usage")))
        .args_override_self(true)
        .infer_long_args(true)
        .arg(
            Arg::new(options::BOURNE_SHELL)
                .long("sh")
                .short('b')
                .visible_alias("bourne-shell")
                .overrides_with(options::C_SHELL)
                .help(translate!("dircolors-help-bourne-shell"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::C_SHELL)
                .long("csh")
                .short('c')
                .visible_alias("c-shell")
                .overrides_with(options::BOURNE_SHELL)
                .help(translate!("dircolors-help-c-shell"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PRINT_DATABASE)
                .long("print-database")
                .short('p')
                .help(translate!("dircolors-help-print-database"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::PRINT_LS_COLORS)
                .long("print-ls-colors")
                .help(translate!("dircolors-help-print-ls-colors"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .action(ArgAction::Append),
        )
}

trait StrUtils {
    /// Remove comments and trim whitespace
    fn purify(&self) -> &Self;
    /// Like `split_whitespace()` but only produce 2 parts
    fn split_two(&self) -> (&str, &str);
    fn fnmatch(&self, pattern: &str) -> bool;
}

impl StrUtils for str {
    fn purify(&self) -> &Self {
        let mut line = self;
        for (n, _) in self
            .as_bytes()
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == b'#')
        {
            // Ignore the content after '#'
            // only if it is preceded by at least one whitespace
            match self[..n].chars().last() {
                Some(c) if c.is_whitespace() => {
                    line = &self[..n - c.len_utf8()];
                    break;
                }
                None => {
                    // n == 0
                    line = &self[..0];
                    break;
                }
                _ => (),
            }
        }
        line.trim()
    }

    fn split_two(&self) -> (&str, &str) {
        if let Some(b) = self.find(char::is_whitespace) {
            let key = &self[..b];
            if let Some(e) = self[b..].find(|c: char| !c.is_whitespace()) {
                (key, &self[b + e..])
            } else {
                (key, "")
            }
        } else {
            ("", "")
        }
    }

    fn fnmatch(&self, pat: &str) -> bool {
        // An invalid glob never matches (GNU ignores it); don't unwrap the Err.
        parse_glob::from_str(pat).is_ok_and(|glob| glob.matches(self))
    }
}

#[derive(PartialEq)]
enum ParseState {
    Global,
    Matched,
    Continue,
    Pass,
}

fn parse<T>(user_input: T, fmt: OutputFmt, fp: &str) -> Result<String, String>
where
    T: IntoIterator,
    T::Item: Borrow<str>,
{
    let mut result = String::with_capacity(1790);
    let (prefix, suffix) = get_colors_format_strings(fmt);

    result.push_str(&prefix);

    // Get environment variables once at the start
    let (term, colorterm) = term_and_colorterm();

    let mut state = ParseState::Global;
    let mut saw_colorterm_match = false;

    for (num, line) in (1..).zip(user_input) {
        let line = line.borrow().purify();
        if line.is_empty() {
            continue;
        }

        let (key, val) = line.split_two();
        if val.is_empty() {
            return Err(
                translate!("dircolors-error-invalid-line-missing-token", "file" => fp.maybe_quote(), "line" => num),
            );
        }

        let lower = key.to_lowercase();
        match lower.as_str() {
            "term" => {
                if term.fnmatch(val) {
                    state = ParseState::Matched;
                } else if state == ParseState::Global {
                    state = ParseState::Pass;
                }
            }
            "colorterm" => {
                // For COLORTERM ?*, only match if COLORTERM is non-empty
                let matches = if val == "?*" {
                    !colorterm.is_empty()
                } else {
                    colorterm.fnmatch(val)
                };
                if matches {
                    state = ParseState::Matched;
                    saw_colorterm_match = true;
                } else if !saw_colorterm_match && state == ParseState::Global {
                    state = ParseState::Pass;
                }
            }
            _ => {
                if state == ParseState::Matched {
                    // prevent subsequent mismatched TERM from
                    // cancelling the input
                    state = ParseState::Continue;
                }
                // unknown keywords are only an error inside a matched TERM block
                if state != ParseState::Pass
                    && append_escaped_entry(&mut result, fmt, key, &lower, val).is_err()
                    && state != ParseState::Global
                {
                    return Err(
                        translate!("dircolors-error-unrecognized-keyword", "file" => fp.maybe_quote(), "line" => num, "keyword" => key.quote()),
                    );
                }
            }
        }
    }

    if fmt == OutputFmt::Display {
        // remove latest "\n"
        result.pop();
    }
    result.push_str(&suffix);

    Ok(result)
}

/// Appends an entry whose key and value are escaped for the shell.
fn append_escaped_entry(
    result: &mut String,
    fmt: OutputFmt,
    key: &str,
    lower: &str,
    val: &str,
) -> Result<(), ()> {
    // --print-ls-colors only displays the entries, so nothing is quoted there.
    if fmt == OutputFmt::Display {
        append_entry(result, fmt, key, lower, val)
    } else {
        append_entry(result, fmt, &escape(key, fmt), lower, &escape(val, fmt))
    }
}

fn append_entry(
    result: &mut String,
    fmt: OutputFmt,
    key: &str,
    lower: &str,
    val: &str,
) -> Result<(), ()> {
    if key.starts_with(['.', '*']) {
        let entry = if key.starts_with('.') {
            format!("*{key}")
        } else {
            key.to_string()
        };
        let disp = if fmt == OutputFmt::Display {
            format!("\x1b[{val}m{entry}\t{val}\x1b[0m\n")
        } else {
            format!("{entry}={val}:")
        };
        result.push_str(&disp);
        return Ok(());
    }

    match lower {
        "options" | "color" | "eightbit" => Ok(()), // Slackware only, ignore
        _ => {
            if let Some((_, s)) = FILE_ATTRIBUTE_CODES.iter().find(|&&(key, _)| key == lower) {
                let disp = if fmt == OutputFmt::Display {
                    format!("\x1b[{val}m{s}\t{val}\x1b[0m\n")
                } else {
                    format!("{s}={val}:")
                };
                result.push_str(&disp);
                Ok(())
            } else {
                Err(())
            }
        }
    }
}

/// Escapes a key or a value for the shell code that `parse()` returns.
///
/// Single quotes are escaped because the value is enclosed in single quotes. `ls` reads a `:` or
/// `=` in an `LS_COLORS` entry as the end of a field, unless a `\` or a `^` right before it makes
/// it part of an escape sequence (see `parse_funky_string` in `ls`). So a backslash goes before
/// every `:` and `=` that is not already taken by such a sequence, and before every `\` and `^`
/// that does not start one.
///
/// For csh, "!" is escaped as well, because csh performs history substitution
/// even inside single quotes.
fn escape(s: &str, fmt: OutputFmt) -> String {
    let mut result = String::new();
    let mut in_escape = false;
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        let starts_escape = !in_escape
            && match c {
                '\\' => chars.peek().is_some(),
                '^' => matches!(chars.peek(), Some('@'..='~' | '?')),
                _ => false,
            };
        match c {
            '\'' => result.push_str("'\\''"),
            ':' | '=' | '\\' | '^' if !in_escape && !starts_escape => {
                result.push('\\');
                result.push(c);
            }
            '!' if fmt == OutputFmt::CShell => result.push_str("'\\!'"),
            _ => result.push(c),
        }
        in_escape = starts_escape;
    }

    result
}

fn generate_dircolors_config() -> String {
    let mut config = String::new();

    config.push_str(
        "\
         # Configuration file for dircolors, a utility to help you set the\n\
         # LS_COLORS environment variable used by GNU ls with the --color option.\n\
         # Copyright (C) 1996-2022 Free Software Foundation, Inc.\n\
         # Copying and distribution of this file, with or without modification,\n\
         # are permitted provided the copyright notice and this notice are preserved.\n\
         # The keywords COLOR, OPTIONS, and EIGHTBIT (honored by the\n\
         # slackware version of dircolors) are recognized but ignored.\n\
         # Global config options can be specified before TERM or COLORTERM entries\n\
         # Below are TERM or COLORTERM entries, which can be glob patterns, which\n\
         # restrict following config to systems with matching environment variables.\n\
        ",
    );
    config.push_str("COLORTERM ?*\n");
    for term in TERMS {
        let _ = writeln!(config, "TERM {term}");
    }

    config.push_str(
        "\
        # Below are the color init strings for the basic file types.\n\
        # One can use codes for 256 or more colors supported by modern terminals.\n\
        # The default color codes use the capabilities of an 8 color terminal\n\
        # with some additional attributes as per the following codes:\n\
        # Attribute codes:\n\
        # 00=none 01=bold 04=underscore 05=blink 07=reverse 08=concealed\n\
        # Text color codes:\n\
        # 30=black 31=red 32=green 33=yellow 34=blue 35=magenta 36=cyan 37=white\n\
        # Background color codes:\n\
        # 40=black 41=red 42=green 43=yellow 44=blue 45=magenta 46=cyan 47=white\n\
        #NORMAL 00 # no color code at all\n\
        #FILE 00 # regular file: use no color at all\n\
        ",
    );

    for (name, _, code) in FILE_TYPES {
        let _ = writeln!(config, "{name} {code}");
    }

    config.push_str("# List any file extensions like '.gz' or '.tar' that you would like ls\n");
    config.push_str("# to color below. Put the extension, a space, and the color init string.\n");

    for (ext, color) in FILE_COLORS {
        let _ = writeln!(config, "{ext} {color}");
    }
    config.push_str("# Subsequent TERM or COLORTERM entries, can be used to add / override\n");
    config.push_str("# config specific to those matching environment variables.");

    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape() {
        let sh = OutputFmt::Shell;
        assert_eq!("", escape("", sh));
        assert_eq!("'\\''", escape("'", sh));
        assert_eq!("\\:", escape(":", sh));
        assert_eq!("\\:", escape("\\:", sh));
        assert_eq!("x\\=y", escape("x=y", sh));
        assert_eq!("\\^\\:x", escape("^:x", sh));
        assert_eq!("^[", escape("^[", sh));
        assert_eq!("^?", escape("^?", sh));
        assert_eq!("\\^1", escape("^1", sh));
        assert_eq!("^^\\^", escape("^^^", sh));
        assert_eq!("^\\\\:", escape("^\\:", sh));
        assert_eq!("x\\\\", escape("x\\", sh));
        assert_eq!("\\^'\\''", escape("^'", sh));
        assert_eq!("x\\\\\\:y", escape("x\\\\:y", sh));
        assert_eq!("^^\\:", escape("^^:", sh));
        assert_eq!("!", escape("!", sh));
        assert_eq!("'\\!'", escape("!", OutputFmt::CShell));
    }

    #[test]
    fn test_guess_syntax() {
        assert_eq!(Some(OutputFmt::CShell), guess_syntax("/path/csh"));
        assert_eq!(Some(OutputFmt::CShell), guess_syntax("csh"));
        assert_eq!(Some(OutputFmt::Shell), guess_syntax("/path/bash"));
        assert_eq!(Some(OutputFmt::Shell), guess_syntax("bash"));
        assert_eq!(Some(OutputFmt::Shell), guess_syntax("/asd/bar"));
        assert_eq!(Some(OutputFmt::Shell), guess_syntax("foo"));
        assert_eq!(None, guess_syntax(""));
    }

    #[test]
    fn test_purify() {
        let s = "  asd#zcv #hk\t\n  ";
        assert_eq!("asd#zcv", s.purify());
    }

    #[test]
    fn test_fnmatch() {
        let s = "con256asd";
        assert!(s.fnmatch("*[2][3-6][5-9]?sd")); // spell-checker:disable-line
    }

    #[test]
    fn test_split_two() {
        let s = "zxc \t\nqwe jlk    hjl"; // spell-checker:disable-line
        let (k, v) = s.split_two();
        assert_eq!("zxc", k);
        assert_eq!("qwe jlk    hjl", v);
    }
}
