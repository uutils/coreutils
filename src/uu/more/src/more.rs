// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore abcdefab cdef fffd memmem xffc xfffoo

use std::{
    borrow::Cow,
    ffi::OsString,
    fs::File,
    io::{BufRead, BufReader, IsTerminal as _, Stdin, Stdout, Write, stdin, stdout},
    ops::Range,
    panic::set_hook,
    path::{Path, PathBuf},
    time::Duration,
};

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use crossterm::{
    ExecutableCommand,
    QueueableCommand, // spell-checker:disable-line
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    style::Attribute,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use memchr::memmem;

use uucore::error::{UResult, USimpleError, UUsageError, strip_errno};
use uucore::format_usage;
use uucore::{display::Quotable, show};

use uucore::translate;

use unicode_width::UnicodeWidthChar;

#[derive(Debug)]
enum MoreError {
    IsDirectory(PathBuf),
    CannotOpen(PathBuf, std::io::Error),
    BadUsage,
}

impl std::fmt::Display for MoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IsDirectory(path) => {
                write!(
                    f,
                    "{}",
                    translate!(
                        "more-error-is-directory",
                        "path" => path.quote()
                    )
                )
            }
            Self::CannotOpen(path, error) => {
                write!(
                    f,
                    "{}",
                    translate!(
                    "more-error-cannot-open",
                    "path" => path.quote(),
                    "error" => strip_errno(error)
                    )
                )
            }
            Self::BadUsage => {
                write!(f, "{}", translate!("more-error-bad-usage"))
            }
        }
    }
}

impl std::error::Error for MoreError {}

const BELL: char = '\x07'; // Printing this character will ring the bell

/// The prompt to be displayed at the top of the screen when viewing multiple files,
/// with the file name in the middle
const MULTI_FILE_TOP_PROMPT: &str = "\r::::::::::::::\n\r{}\n\r::::::::::::::\n";

pub mod options {
    pub const SILENT: &str = "silent";
    pub const LOGICAL: &str = "logical";
    pub const EXIT_ON_EOF: &str = "exit-on-eof";
    pub const NO_PAUSE: &str = "no-pause";
    pub const PRINT_OVER: &str = "print-over";
    pub const CLEAN_PRINT: &str = "clean-print";
    pub const SQUEEZE: &str = "squeeze";
    pub const PLAIN: &str = "plain";
    pub const LINES: &str = "lines";
    pub const NUMBER: &str = "number";
    pub const PATTERN: &str = "pattern";
    pub const FROM_LINE: &str = "from-line";
    pub const FILES: &str = "files";
}

struct Options {
    silent: bool,
    _logical: bool,     // not implemented
    _exit_on_eof: bool, // not implemented
    _no_pause: bool,    // not implemented
    print_over: bool,
    clean_print: bool,
    squeeze: bool,
    lines: Option<u16>,
    from_line: usize,
    pattern: Option<String>,
}

impl Options {
    fn from(matches: &ArgMatches) -> Self {
        let lines = match (
            matches.get_one::<u16>(options::LINES).copied(),
            matches.get_one::<u16>(options::NUMBER).copied(),
        ) {
            // We add 1 to the number of lines to display because the last line
            // is used for the banner
            (Some(n), _) | (None, Some(n)) if n > 0 => Some(n.saturating_add(1)),
            _ => None, // Use terminal height
        };
        let from_line = match matches.get_one::<usize>(options::FROM_LINE).copied() {
            Some(number) => number.saturating_sub(1),
            _ => 0,
        };
        let pattern = matches.get_one::<String>(options::PATTERN).cloned();
        Self {
            silent: matches.get_flag(options::SILENT),
            _logical: matches.get_flag(options::LOGICAL),
            _exit_on_eof: matches.get_flag(options::EXIT_ON_EOF),
            _no_pause: matches.get_flag(options::NO_PAUSE),
            print_over: matches.get_flag(options::PRINT_OVER),
            clean_print: matches.get_flag(options::CLEAN_PRINT),
            squeeze: matches.get_flag(options::SQUEEZE),
            lines,
            from_line,
            pattern,
        }
    }
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    set_hook(Box::new(|panic_info| {
        print!("\r");
        println!("{panic_info}");
    }));
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;
    let mut options = Options::from(&matches);
    if let Some(files) = matches.get_many::<OsString>(options::FILES) {
        let length = files.len();

        let mut files_iter = files.peekable();
        while let (Some(file_os), next_file) = (files_iter.next(), files_iter.peek()) {
            let file = Path::new(file_os);
            if file.is_dir() {
                show!(UUsageError::new(
                    0,
                    MoreError::IsDirectory(file.into()).to_string(),
                ));
                continue;
            }
            let opened_file = match File::open(file) {
                Err(why) => {
                    show!(USimpleError::new(
                        0,
                        MoreError::CannotOpen(file_os.into(), why).to_string(),
                    ));
                    continue;
                }
                Ok(opened_file) => opened_file,
            };
            let next_file_str = next_file.map(|f| f.to_string_lossy().into_owned());
            more(
                Input::from_file(opened_file)?,
                length > 1,
                Some(&file.to_string_lossy()),
                next_file_str.as_deref(),
                &options,
            )?;
            // The start line only applies to the first file
            options.from_line = 0;
        }
    } else {
        let stdin = stdin();
        if stdin.is_terminal() {
            // stdin is not a pipe
            return Err(UUsageError::new(1, MoreError::BadUsage.to_string()));
        }
        more(Input::from_stdin(stdin), false, None, None, &options)?;
    }

    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("more")
        .about(translate!("more-about"))
        .override_usage(format_usage(&translate!("more-usage")))
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("more"))
        .infer_long_args(true)
        .arg(
            Arg::new(options::SILENT)
                .short('d')
                .long(options::SILENT)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-silent")),
        )
        .arg(
            Arg::new(options::LOGICAL)
                .short('f')
                .long(options::LOGICAL)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-logical")),
        )
        .arg(
            Arg::new(options::EXIT_ON_EOF)
                .short('e')
                .long(options::EXIT_ON_EOF)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-exit-on-eof")),
        )
        .arg(
            Arg::new(options::NO_PAUSE)
                .short('l')
                .long(options::NO_PAUSE)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-no-pause")),
        )
        .arg(
            Arg::new(options::PRINT_OVER)
                .short('p')
                .long(options::PRINT_OVER)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-print-over")),
        )
        .arg(
            Arg::new(options::CLEAN_PRINT)
                .short('c')
                .long(options::CLEAN_PRINT)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-clean-print")),
        )
        .arg(
            Arg::new(options::SQUEEZE)
                .short('s')
                .long(options::SQUEEZE)
                .action(ArgAction::SetTrue)
                .help(translate!("more-help-squeeze")),
        )
        .arg(
            Arg::new(options::PLAIN)
                .short('u')
                .long(options::PLAIN)
                .action(ArgAction::SetTrue)
                .hide(true)
                .help(translate!("more-help-plain")),
        )
        .arg(
            Arg::new(options::LINES)
                .short('n')
                .long(options::LINES)
                .value_name("number")
                .num_args(1)
                .value_parser(value_parser!(u16).range(0..))
                .help(translate!("more-help-lines")),
        )
        .arg(
            Arg::new(options::NUMBER)
                .long(options::NUMBER)
                .num_args(1)
                .value_parser(value_parser!(u16).range(0..))
                .help(translate!("more-help-number")),
        )
        .arg(
            Arg::new(options::FROM_LINE)
                .short('F')
                .long(options::FROM_LINE)
                .num_args(1)
                .value_name("number")
                .value_parser(value_parser!(usize))
                .help(translate!("more-help-from-line")),
        )
        .arg(
            Arg::new(options::PATTERN)
                .short('P')
                .long(options::PATTERN)
                .allow_hyphen_values(true)
                .required(false)
                .value_name("pattern")
                .help(translate!("more-help-pattern")),
        )
        .arg(
            Arg::new(options::FILES)
                .required(false)
                .action(ArgAction::Append)
                .help(translate!("more-help-files"))
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
}

struct Input {
    reader: Box<dyn BufRead>,
    /// Total size in bytes; `None` when the source is not a regular file (e.g. stdin).
    file_size: Option<u64>,
}

impl Input {
    fn from_file(file: File) -> std::io::Result<Self> {
        let file_size = Some(file.metadata()?.len());
        Ok(Self {
            reader: Box::new(BufReader::new(file)),
            file_size,
        })
    }

    fn from_stdin(stdin: Stdin) -> Self {
        Self {
            reader: Box::new(stdin.lock()),
            file_size: None,
        }
    }

    /// Append one line to `buf` as raw bytes, so any file can be shown.
    /// Returns the number of bytes read from the input.
    fn read_line(&mut self, buf: &mut Vec<u8>) -> std::io::Result<usize> {
        self.reader.read_until(b'\n', buf)
    }

    fn len(&self) -> Option<u64> {
        self.file_size
    }
}

enum OutputType {
    Tty(Stdout),
    Pipe(Stdout),
    #[cfg(test)]
    Test(Vec<u8>),
}

impl OutputType {
    fn is_tty(&self) -> bool {
        matches!(self, Self::Tty(_))
    }

    /// Write bytes from the input as they are. The Windows console only
    /// accepts UTF-8, so invalid bytes are replaced there.
    fn write_text(&mut self, text: &[u8]) -> std::io::Result<()> {
        #[cfg(windows)]
        if self.is_tty() {
            return self.write_all(String::from_utf8_lossy(text).as_bytes());
        }
        self.write_all(text)
    }
}

impl Write for OutputType {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Tty(stdout) => stdout.write(buf),
            Self::Pipe(writer) => writer.write(buf),
            #[cfg(test)]
            Self::Test(vec) => vec.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Tty(stdout) => stdout.flush(),
            Self::Pipe(writer) => writer.flush(),
            #[cfg(test)]
            Self::Test(vec) => vec.flush(),
        }
    }
}

fn setup_term() -> UResult<OutputType> {
    let mut stdout = stdout();
    if stdout.is_terminal() {
        terminal::enable_raw_mode()?;
        stdout.execute(EnterAlternateScreen)?.execute(Hide)?;
        Ok(OutputType::Tty(stdout))
    } else {
        Ok(OutputType::Pipe(stdout))
    }
}

#[cfg(target_os = "fuchsia")]
#[inline(always)]
fn setup_term() -> UResult<OutputType> {
    // no real stdout/tty on Fuchsia, just write into a pipe
    Ok(OutputType::Pipe(stdout()))
}

fn reset_term() -> UResult<()> {
    let mut stdout = stdout();
    if stdout.is_terminal() {
        stdout.queue(Show)?.queue(LeaveAlternateScreen)?;
        terminal::disable_raw_mode()?;
    } else {
        stdout.queue(Clear(ClearType::CurrentLine))?;
        write!(stdout, "\r")?;
    }
    stdout.flush()?;
    Ok(())
}

#[cfg(target_os = "fuchsia")]
#[inline(always)]
fn reset_term() -> UResult<()> {
    Ok(())
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // Ignore errors in destructor
        let _ = reset_term();
    }
}

fn more(
    input: Input,
    multiple_file: bool,
    file_name: Option<&str>,
    next_file: Option<&str>,
    options: &Options,
) -> UResult<()> {
    // Initialize output
    let out = setup_term()?;
    // Ensure raw mode is disabled on drop
    let _guard = TerminalGuard;
    // Create pager
    let (cols, mut rows) = terminal::size()?;
    if let Some(number) = options.lines {
        rows = number;
    }
    let mut pager = Pager::new(input, rows, cols, file_name, next_file, options, out);
    // Start from the specified line
    pager.handle_from_line()?;
    // Search for pattern
    pager.handle_pattern_search()?;
    // Handle multi-file display header if needed
    if multiple_file {
        pager.display_multi_file_header()?;
    }
    // Initial display
    pager.draw(None)?;
    // Reset multi-file settings after initial display
    if multiple_file {
        pager.reset_multi_file_header();
    }
    // Main event loop
    pager.process_events(options)
}

/// The line at `index` in `text` without trailing whitespace, given where
/// each line ends.
fn line_at<'t>(text: &'t [u8], line_ends: &[u64], index: usize) -> Option<&'t [u8]> {
    let end = *line_ends.get(index)? as usize;
    let start = index
        .checked_sub(1)
        .map_or(0, |prev| line_ends[prev] as usize);
    Some(text[start..end].trim_ascii_end())
}

/// Split `line` into the pieces shown on each screen row of width `cols`.
/// An empty line still takes one row, and a `cols` of 0 disables wrapping.
fn wrap_line(line: &[u8], cols: usize) -> impl Iterator<Item = &[u8]> {
    const TAB_WIDTH: usize = 8;
    // Where the next piece starts, or `None` once the last one is returned
    let mut start = Some(0);
    let mut width: usize = 0;
    // Invalid UTF-8 bytes take one column each
    let mut offset = 0;
    let mut chars = line
        .utf8_chunks()
        .flat_map(move |chunk| {
            let (valid, invalid) = (chunk.valid(), chunk.invalid());
            let base = offset;
            offset += valid.len() + invalid.len();
            let invalid_at = base + valid.len();
            let valid = valid.char_indices().map(move |(i, c)| (base + i, c));
            let invalid = (0..invalid.len()).map(move |i| (invalid_at + i, '\u{fffd}'));
            valid.chain(invalid)
        })
        .peekable();
    std::iter::from_fn(move || {
        let piece_start = start?;
        if cols == 0 {
            start = None;
            return Some(line);
        }
        while let Some((i, c)) = chars.next() {
            let char_width = match c {
                // A tab moves to the next tab stop but stops at the end of the row
                '\t' => (TAB_WIDTH - width % TAB_WIDTH).min(cols.saturating_sub(width)),
                // Backspace steps back over the previous character (overstrike)
                '\x08' => {
                    width = width.saturating_sub(1);
                    continue;
                }
                // Escape sequences such as colors take no room on screen
                '\x1b' => {
                    if chars.next_if(|&(_, c)| c == '[').is_some() {
                        while chars
                            .next_if(|&(_, c)| !('\x40'..='\x7e').contains(&c))
                            .is_some()
                        {}
                    }
                    chars.next();
                    continue;
                }
                _ => c.width().unwrap_or(0),
            };
            if c != '\t' && width > 0 && width + char_width > cols {
                start = Some(i);
                width = char_width;
                return Some(&line[piece_start..i]);
            }
            width += char_width;
        }
        start = None;
        Some(&line[piece_start..])
    })
}

/// Split `row` into parts, each paired with whether it is inside one of
/// `matches`.
///
/// `row` starts at byte `start` of its line, and `matches` are byte ranges in
/// that line, so a match that wraps onto the next row is highlighted on both.
fn highlight_row<'r>(
    row: &'r [u8],
    start: usize,
    matches: &[Range<usize>],
) -> Vec<(&'r [u8], bool)> {
    let end = start + row.len();
    let mut parts = Vec::new();
    let mut shown = start;
    for m in matches {
        let (from, to) = (m.start.max(shown), m.end.min(end));
        if from >= to {
            continue;
        }
        if shown < from {
            parts.push((&row[shown - start..from - start], false));
        }
        parts.push((&row[from - start..to - start], true));
        shown = to;
    }
    if shown < end || parts.is_empty() {
        parts.push((&row[shown - start..], false));
    }
    parts
}

struct Pager<'a> {
    /// Source of the content (file, stdin); also holds the cached file size.
    input: Input,
    /// Bytes of the lines read from the input, as they were read
    text: Vec<u8>,
    /// Running total of byte sizes for each line: where each line ends in
    /// `text`, also used for positioning
    cumulative_line_sizes: Vec<u64>,
    /// Index of the line currently displayed at the top of the screen
    upper_mark: usize,
    /// Screen row of the top line where the page starts, when the line wraps
    upper_row: usize,
    /// Line and screen row where the page after the one shown starts
    page_end: (usize, usize),
    /// Number of rows that can be displayed on the screen at once
    content_rows: usize,
    /// Width of the screen, used to wrap long lines
    cols: usize,
    pattern: Option<&'a str>,
    file_name: Option<&'a str>,
    next_file: Option<&'a str>,
    eof_reached: bool,
    silent: bool,
    squeeze: bool,
    stdout: OutputType,
}

impl<'a> Pager<'a> {
    fn new(
        input: Input,
        rows: u16,
        cols: u16,
        file_name: Option<&'a str>,
        next_file: Option<&'a str>,
        options: &'a Options,
        stdout: OutputType,
    ) -> Self {
        // Reserve one line for the status bar, ensuring at least one content row
        let content_rows = rows.saturating_sub(1).max(1) as usize;
        Self {
            input,
            text: Vec::new(),
            cumulative_line_sizes: Vec::with_capacity(content_rows),
            upper_mark: options.from_line,
            upper_row: 0,
            page_end: (options.from_line.saturating_add(content_rows), 0),
            content_rows,
            cols: cols.into(),
            pattern: options.pattern.as_deref(),
            file_name,
            next_file,
            eof_reached: false,
            silent: options.silent,
            squeeze: options.squeeze,
            stdout,
        }
    }

    /// Queue a line clear only when stdout is a tty; no-op otherwise so ANSI bytes
    /// don't leak into downstream pipes.
    fn clear_line(&mut self) -> std::io::Result<()> {
        if self.stdout.is_tty() {
            self.stdout.queue(Clear(ClearType::CurrentLine))?;
        }
        Ok(())
    }

    /// Wrap `text` in the reverse-video attribute when stdout is a tty; return
    /// the plain text otherwise.
    fn highlight_text<'t>(&self, text: &'t str) -> Cow<'t, str> {
        if self.stdout.is_tty() {
            format!("{}{text}{}", Attribute::Reverse, Attribute::Reset).into()
        } else {
            text.into()
        }
    }

    fn handle_from_line(&mut self) -> UResult<()> {
        // Nothing to seek when starting at line 1
        if self.upper_mark > 0 && !self.read_until_line(self.upper_mark)? {
            let msg = format!(
                "{} ({})",
                translate!(
                    "more-error-cannot-seek-to-line",
                    "line" => (self.upper_mark + 1)
                ),
                translate!("more-press-return"),
            );
            write!(self.stdout, "\r{}", self.highlight_text(&msg))?;
            self.stdout.flush()?;
            self.wait_for_enter_key()?;
            (self.upper_mark, self.upper_row) = (0, 0);
        }
        Ok(())
    }

    /// The line at `index` without trailing whitespace, if it has been read.
    fn line(&self, index: usize) -> Option<&[u8]> {
        line_at(&self.text, &self.cumulative_line_sizes, index)
    }

    fn read_until_line(&mut self, target_line: usize) -> UResult<bool> {
        // Read lines until we reach the target line or EOF
        while self.cumulative_line_sizes.len() <= target_line {
            let bytes_read = self.input.read_line(&mut self.text)?;
            if bytes_read == 0 {
                return Ok(false); // EOF
            }
            // Track cumulative byte position
            let last_pos = self.cumulative_line_sizes.last().copied().unwrap_or(0);
            self.cumulative_line_sizes
                .push(last_pos + bytes_read as u64);
        }
        Ok(true)
    }

    fn wait_for_enter_key(&self) -> UResult<()> {
        if !self.stdout.is_tty() {
            return Ok(());
        }
        loop {
            if event::poll(Duration::from_millis(100))?
                && let Event::Key(KeyEvent {
                    code: KeyCode::Enter,
                    modifiers: KeyModifiers::NONE,
                    kind: KeyEventKind::Press,
                    ..
                }) = event::read()?
            {
                return Ok(());
            }
        }
    }

    fn handle_pattern_search(&mut self) -> UResult<()> {
        if self.pattern.is_none() {
            return Ok(());
        }
        if let Some(line) = self.search_pattern_in_file() {
            (self.upper_mark, self.upper_row) = (line, 0);
        } else {
            self.pattern = None;
            let msg = format!(
                "{} ({})",
                translate!("more-error-pattern-not-found"),
                translate!("more-press-return"),
            );
            write!(self.stdout, "\r{}", self.highlight_text(&msg))?;
            self.stdout.flush()?;
            self.wait_for_enter_key()?;
        }
        Ok(())
    }

    fn search_pattern_in_file(&mut self) -> Option<usize> {
        let pattern = self.pattern.expect("pattern should be set");
        let mut line_num = self.upper_mark;
        loop {
            match self.get_line(line_num)? {
                line if memmem::find(line, pattern.as_bytes()).is_some() => return Some(line_num),
                _ => line_num += 1,
            }
        }
    }

    fn get_line(&mut self, index: usize) -> Option<&[u8]> {
        match self.read_until_line(index) {
            Ok(true) => self.line(index),
            _ => None,
        }
    }

    fn display_multi_file_header(&mut self) -> UResult<()> {
        self.clear_line()?;
        self.stdout.write_all(
            MULTI_FILE_TOP_PROMPT
                .replace("{}", self.file_name.unwrap_or_default())
                .as_bytes(),
        )?;
        self.content_rows = self
            .content_rows
            .saturating_sub(MULTI_FILE_TOP_PROMPT.lines().count());
        Ok(())
    }

    fn reset_multi_file_header(&mut self) {
        self.content_rows = self
            .content_rows
            .saturating_add(MULTI_FILE_TOP_PROMPT.lines().count());
    }

    fn update_display(&mut self, options: &Options) -> UResult<()> {
        if !self.stdout.is_tty() {
            return Ok(());
        }
        if options.print_over {
            self.stdout
                .execute(MoveTo(0, 0))?
                .execute(Clear(ClearType::FromCursorDown))?;
        } else if options.clean_print {
            self.stdout
                .execute(Clear(ClearType::All))?
                .execute(MoveTo(0, 0))?;
        }
        Ok(())
    }

    /// Process user input events until exit
    fn process_events(&mut self, options: &Options) -> UResult<()> {
        loop {
            if !event::poll(Duration::from_millis(100))? {
                continue;
            }
            let mut wrong_key = None;
            match event::read()? {
                // --- Quit commands ---
                Event::Key(
                    KeyEvent {
                        code: KeyCode::Char('q'),
                        modifiers: KeyModifiers::NONE,
                        kind: KeyEventKind::Press,
                        ..
                    }
                    | KeyEvent {
                        code: KeyCode::Char('c'),
                        modifiers: KeyModifiers::CONTROL,
                        kind: KeyEventKind::Press,
                        ..
                    },
                ) => {
                    reset_term()?;
                    std::process::exit(0);
                }

                // --- Forward Navigation ---
                Event::Key(KeyEvent {
                    code: KeyCode::Down | KeyCode::PageDown | KeyCode::Char(' '),
                    modifiers: KeyModifiers::NONE,
                    ..
                }) => {
                    if self.eof_reached {
                        return Ok(());
                    }
                    self.page_down();
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Enter | KeyCode::Char('j'),
                    modifiers: KeyModifiers::NONE,
                    ..
                }) => {
                    if self.eof_reached {
                        return Ok(());
                    }
                    self.next_line();
                }

                // --- Backward Navigation ---
                Event::Key(KeyEvent {
                    code: KeyCode::Up | KeyCode::PageUp,
                    modifiers: KeyModifiers::NONE,
                    ..
                }) => {
                    self.page_up();
                }
                Event::Key(KeyEvent {
                    code: KeyCode::Char('k'),
                    modifiers: KeyModifiers::NONE,
                    ..
                }) => {
                    self.prev_line();
                }

                // --- Terminal events ---
                Event::Resize(col, row) => {
                    self.resize_page(col, row, options.lines);
                }

                // --- Skip key release events ---
                Event::Key(KeyEvent {
                    kind: KeyEventKind::Release,
                    ..
                }) => continue,

                // --- Handle unknown keys ---
                Event::Key(KeyEvent {
                    code: KeyCode::Char(k),
                    ..
                }) => wrong_key = Some(k),

                // --- Ignore other events ---
                _ => continue,
            }
            self.update_display(options)?;
            self.draw(wrong_key)?;
        }
    }

    fn page_down(&mut self) {
        // Start the next page where the one shown ended
        (self.upper_mark, self.upper_row) = self.page_end;
    }

    fn next_line(&mut self) {
        // Move the viewing window down by one screen row
        if self.upper_row + 1 < self.row_count(self.upper_mark) {
            self.upper_row += 1;
        } else {
            self.upper_mark = self.upper_mark.saturating_add(1);
            self.upper_row = 0;
        }
    }

    fn page_up(&mut self) {
        self.eof_reached = false;
        // Move the viewing window up by the number of rows to display
        (self.upper_mark, self.upper_row) =
            self.rows_before((self.upper_mark, self.upper_row), self.content_rows);
        if self.squeeze {
            // Move upper mark to the first non-empty line
            while self.upper_mark > 0 {
                let line = self.line(self.upper_mark).expect("line should exist");
                if !line.trim_ascii().is_empty() {
                    break;
                }
                self.upper_mark = self.upper_mark.saturating_sub(1);
                self.upper_row = 0;
            }
        }
    }

    fn prev_line(&mut self) {
        self.eof_reached = false;
        // Move the viewing window up by one screen row
        (self.upper_mark, self.upper_row) = self.rows_before((self.upper_mark, self.upper_row), 1);
    }

    fn resize_page(&mut self, col: u16, row: u16, option_line: Option<u16>) {
        if option_line.is_none() {
            self.content_rows = row.saturating_sub(1) as usize;
        }
        if usize::from(col) != self.cols {
            self.cols = col.into();
            // Row positions change with the width
            self.upper_row = 0;
            self.page_end.1 = 0;
        }
    }

    /// Number of screen rows the line at `index` takes, or 1 if it isn't read yet.
    fn row_count(&self, index: usize) -> usize {
        line_at(&self.text, &self.cumulative_line_sizes, index)
            .map_or(1, |line| wrap_line(line, self.cols).count())
    }

    /// The (line, row) position `n` screen rows before `pos`, skipping
    /// squeezed lines.
    fn rows_before(&self, pos: (usize, usize), mut n: usize) -> (usize, usize) {
        let (mut line, mut row) = pos;
        while n > 0 {
            if row > 0 {
                let step = row.min(n);
                row -= step;
                n -= step;
            } else if line == 0 {
                break;
            } else {
                line -= 1;
                if !self.should_squeeze_line(line) {
                    row = self.row_count(line);
                }
            }
        }
        (line, row)
    }

    fn draw(&mut self, wrong_key: Option<char>) -> UResult<()> {
        self.draw_lines()?;
        self.draw_status_bar(wrong_key)?;
        self.stdout.flush()?;
        Ok(())
    }

    fn draw_lines(&mut self) -> UResult<()> {
        // Clear current prompt line
        self.clear_line()?;
        // Display screen rows until we've filled the screen
        // Matches are only shown in reverse video on a terminal
        let pattern = self
            .pattern
            .filter(|p| !p.is_empty() && self.stdout.is_tty());
        let mut lines_printed = 0;
        let (mut index, mut row) = (self.upper_mark, self.upper_row);
        while lines_printed < self.content_rows {
            // Load the required line or stop at EOF
            if !self.read_until_line(index)? {
                self.eof_reached = true;
                (self.upper_mark, self.upper_row) = self.rows_before((index, 0), self.content_rows);
                break;
            }
            // Skip line if it should be squeezed
            if row == 0 && self.should_squeeze_line(index) {
                index += 1;
                continue;
            }
            // Display the rows of the line that fit, with the pattern highlighted
            let line = line_at(&self.text, &self.cumulative_line_sizes, index)
                .expect("line should be read");
            // Matches are found in the whole line, as they can span rows
            let matches: Vec<_> = pattern.map_or_else(Vec::new, |pattern| {
                memmem::find_iter(line, pattern.as_bytes())
                    .map(|at| at..at + pattern.len())
                    .collect()
            });
            let mut pieces = wrap_line(line, self.cols);
            // Skip the rows above the top of the screen
            let mut start: usize = pieces.by_ref().take(row).map(<[u8]>::len).sum();
            let mut pieces = pieces.peekable();
            while lines_printed < self.content_rows
                && let Some(piece) = pieces.next()
            {
                self.stdout.write_all(b"\r")?;
                for (part, matched) in highlight_row(piece, start, &matches) {
                    if matched {
                        write!(self.stdout, "{}", Attribute::Reverse)?;
                        self.stdout.write_text(part)?;
                        write!(self.stdout, "{}", Attribute::Reset)?;
                    } else {
                        self.stdout.write_text(part)?;
                    }
                }
                self.stdout.write_all(b"\n")?;
                start += piece.len();
                lines_printed += 1;
                row += 1;
            }
            if pieces.peek().is_none() {
                index += 1;
                row = 0;
            }
        }
        self.page_end = (index, row);
        // Fill remaining lines with `~`
        while lines_printed < self.content_rows {
            self.stdout.write_all(b"\r~\n")?;
            lines_printed += 1;
        }
        Ok(())
    }

    fn should_squeeze_line(&self, index: usize) -> bool {
        // Only squeeze if enabled and not the first line
        if !self.squeeze || index == 0 {
            return false;
        }
        // Squeeze only if both current and previous lines are empty
        match (self.line(index), self.line(index - 1)) {
            (Some(current), Some(previous)) => current.is_empty() && previous.is_empty(),
            _ => false,
        }
    }

    fn draw_status_bar(&mut self, wrong_key: Option<char>) -> std::io::Result<()> {
        // Determine progress information to display
        // - Show next file name when at EOF and there is a next file
        // - Otherwise show percentage of the file read (if available)
        let progress_info = if self.eof_reached {
            self.next_file
                .as_ref()
                .map(|next_file| format!(" (Next file: {next_file})").into())
                .unwrap_or_default()
        } else if let Some(file_size) = self.input.len() {
            // For files, show percentage or END
            // Count the bytes up to the end of the page
            let (line, row) = self.page_end;
            let line_start = line
                .checked_sub(1)
                .and_then(|last| self.cumulative_line_sizes.get(last))
                .copied()
                .unwrap_or_default();
            // When the page ends inside a line, count only the rows shown
            let shown: usize = match line_at(&self.text, &self.cumulative_line_sizes, line) {
                Some(text) => wrap_line(text, self.cols).take(row).map(<[u8]>::len).sum(),
                _ => 0,
            };
            let position = line_start + shown as u64;
            if file_size == 0 {
                " (END)".into()
            } else {
                let percentage = (position as f64 / file_size as f64 * 100.0).round() as u16;
                if percentage >= 100 {
                    " (END)".into()
                } else {
                    format!(" ({percentage}%)").into()
                }
            }
        } else {
            // For stdin, don't show percentage
            Cow::Borrowed("")
        };
        // Base status message with progress info
        let file_name = self.file_name.unwrap_or(":");
        let status = format!("{file_name}{progress_info}");
        // Add appropriate user feedback based on silent mode and key input:
        // - In silent mode: show help text or unknown key message
        // - In normal mode: ring bell (BELL char) on wrong key or show basic prompt
        let banner = match (self.silent, wrong_key) {
            (true, Some(key)) => format!(
                "{status}[{}]",
                translate!(
                    "more-error-unknown-key",
                    "key" => key,
                )
            ),
            (true, None) => format!("{status}{}", translate!("more-help-message")),
            (false, Some(_)) => format!("{status}{BELL}"),
            (false, None) => status,
        };
        // Draw the status bar at the bottom of the screen
        let styled = self.highlight_text(&banner);
        write!(self.stdout, "\r{styled}")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Seek,
        ops::{Deref, DerefMut},
    };

    use super::*;
    use tempfile::tempfile;

    impl Deref for OutputType {
        type Target = Vec<u8>;
        fn deref(&self) -> &Vec<u8> {
            match self {
                Self::Test(buf) => buf,
                _ => unreachable!(),
            }
        }
    }

    impl DerefMut for OutputType {
        fn deref_mut(&mut self) -> &mut Vec<u8> {
            match self {
                Self::Test(buf) => buf,
                _ => unreachable!(),
            }
        }
    }

    struct TestPagerBuilder {
        content: Vec<u8>,
        options: Options,
        rows: u16,
        cols: u16,
        next_file: Option<&'static str>,
    }

    impl Default for TestPagerBuilder {
        fn default() -> Self {
            Self {
                content: Vec::new(),
                options: Options {
                    silent: false,
                    _logical: false,
                    _exit_on_eof: false,
                    _no_pause: false,
                    print_over: false,
                    clean_print: false,
                    squeeze: false,
                    lines: None,
                    from_line: 0,
                    pattern: None,
                },
                rows: 10,
                cols: 80,
                next_file: None,
            }
        }
    }

    #[allow(dead_code)]
    impl TestPagerBuilder {
        fn new(content: impl AsRef<[u8]>) -> Self {
            Self {
                content: content.as_ref().to_vec(),
                ..Default::default()
            }
        }

        fn build(mut self) -> Pager<'static> {
            let mut tmpfile = tempfile().unwrap();
            tmpfile.write_all(&self.content).unwrap();
            tmpfile.rewind().unwrap();
            let out = OutputType::Test(Vec::new());
            if let Some(rows) = self.options.lines {
                self.rows = rows;
            }
            // Leaked so the pager can borrow the options for as long as the test runs
            let options = Box::leak(Box::new(self.options));
            Pager::new(
                Input::from_file(tmpfile).unwrap(),
                self.rows,
                self.cols,
                None,
                self.next_file,
                options,
                out,
            )
        }

        fn cols(mut self, cols: u16) -> Self {
            self.cols = cols;
            self
        }

        fn silent(mut self) -> Self {
            self.options.silent = true;
            self
        }

        fn print_over(mut self) -> Self {
            self.options.print_over = true;
            self
        }

        fn clean_print(mut self) -> Self {
            self.options.clean_print = true;
            self
        }

        fn squeeze(mut self) -> Self {
            self.options.squeeze = true;
            self
        }

        fn lines(mut self, lines: u16) -> Self {
            self.options.lines = Some(lines);
            self
        }

        #[allow(clippy::wrong_self_convention)]
        fn from_line(mut self, from_line: usize) -> Self {
            self.options.from_line = from_line;
            self
        }

        fn pattern(mut self, pattern: &str) -> Self {
            self.options.pattern = Some(pattern.to_owned());
            self
        }

        fn rows(mut self, rows: u16) -> Self {
            self.rows = rows;
            self
        }

        fn next_file(mut self, next_file: &'static str) -> Self {
            self.next_file = Some(next_file);
            self
        }
    }

    #[test]
    fn test_get_line_and_len() {
        let content = "a\n\tb\nc\n";
        let mut pager = TestPagerBuilder::new(content).build();
        assert_eq!(pager.get_line(1).unwrap(), b"\tb");
        assert_eq!(pager.cumulative_line_sizes.len(), 2);
        assert_eq!(pager.cumulative_line_sizes[1], 5);
    }

    #[test]
    fn test_navigate_page() {
        // create 10 lines "0\n".."9\n"
        let content = (0..10).map(|i| i.to_string() + "\n").collect::<String>();

        // content_rows = rows - 1 = 10 - 1 = 9
        let mut pager = TestPagerBuilder::new(&content).build();
        assert_eq!(pager.upper_mark, 0);

        pager.page_down();
        assert_eq!(pager.upper_mark, pager.content_rows);
        pager.draw(None).unwrap();
        let mut stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("9\n"));
        assert!(!stdout.contains("8\n"));
        assert_eq!(pager.upper_mark, 1); // EOF reached: upper_mark = 10 - content_rows = 1

        pager.page_up();
        assert_eq!(pager.upper_mark, 0);

        pager.next_line();
        assert_eq!(pager.upper_mark, 1);

        pager.prev_line();
        assert_eq!(pager.upper_mark, 0);
        pager.stdout.clear();
        pager.draw(None).unwrap();
        stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("0\n"));
        assert!(!stdout.contains("9\n")); // only lines 0 to 8 should be displayed
    }

    #[test]
    fn test_wrap_line() {
        fn wrap_line(line: &str, cols: usize) -> Vec<&str> {
            super::wrap_line(line.as_bytes(), cols)
                .map(|piece| std::str::from_utf8(piece).unwrap())
                .collect()
        }
        assert_eq!(wrap_line("", 4), [""]);
        assert_eq!(wrap_line("abcd", 4), ["abcd"]);
        assert_eq!(wrap_line("abcdef", 4), ["abcd", "ef"]);
        assert_eq!(wrap_line("abcdef", 0), ["abcdef"]);
        // Wide characters don't get split across rows
        assert_eq!(
            wrap_line("\u{65e5}\u{672c}\u{8a9e}", 5),
            ["\u{65e5}\u{672c}", "\u{8a9e}"]
        );
        // Tabs expand to the next tab stop
        assert_eq!(wrap_line("a\t12 3456", 10), ["a\t12", " 3456"]);
        // Colors and overstrike don't take extra columns
        assert_eq!(wrap_line("\x1b[31mab c\x1b[m", 4), ["\x1b[31mab c\x1b[m"]);
        assert_eq!(wrap_line("a\x08ab\x08bcd", 4), ["a\x08ab\x08bcd"]);
        // Invalid UTF-8 bytes take one column each
        assert_eq!(
            super::wrap_line(b"ab\xffc", 2).collect::<Vec<_>>(),
            [b"ab".as_slice(), b"\xffc"]
        );
    }

    #[test]
    fn test_highlight_row() {
        // The row "cdef" starts at byte 2 of "abcdefab"
        let matches = [1..3, 4..5];
        assert_eq!(
            highlight_row(b"cdef", 2, &matches),
            [
                (b"c".as_slice(), true),
                (b"d", false),
                (b"e", true),
                (b"f", false)
            ]
        );
        assert_eq!(
            highlight_row(b"ab", 6, &matches),
            [(b"ab".as_slice(), false)]
        );
        assert_eq!(highlight_row(b"", 0, &[]), [(b"".as_slice(), false)]);
    }

    #[test]
    fn test_navigate_wrapped_lines() {
        // A 10-column line on a 4-column screen takes 3 rows
        let content = "1111222233\n4\n5\n";
        // 2 content rows
        let mut pager = TestPagerBuilder::new(content).lines(3).cols(4).build();
        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("\r1111\n\r2222\n"), "{stdout:?}");
        assert!(!stdout.contains("33"), "{stdout:?}");

        // The next page starts in the middle of the line
        pager.page_down();
        assert_eq!((pager.upper_mark, pager.upper_row), (0, 2));
        pager.stdout.clear();
        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("\r33\n\r4\n"), "{stdout:?}");

        // The first page showed 8 of the 15 bytes
        let mut pager2 = TestPagerBuilder::new(content).lines(3).cols(4).build();
        pager2.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager2.stdout);
        assert!(stdout.contains("(53%)"), "{stdout:?}");

        pager.prev_line();
        assert_eq!((pager.upper_mark, pager.upper_row), (0, 1));
        pager.next_line();
        pager.next_line();
        assert_eq!((pager.upper_mark, pager.upper_row), (1, 0));
        pager.page_up();
        assert_eq!((pager.upper_mark, pager.upper_row), (0, 1));
    }

    #[test]
    fn test_percentage_after_scrolling_back() {
        // 8 bytes, one line per page
        let mut pager = TestPagerBuilder::new("a\nb\nc\nd\n").lines(2).build();
        pager.draw(None).unwrap();
        pager.next_line();
        pager.draw(None).unwrap();
        pager.prev_line();
        pager.stdout.clear();
        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("(25%)"), "{stdout:?}");
    }

    #[test]
    fn test_silent_mode() {
        let content = (0..5).map(|i| i.to_string() + "\n").collect::<String>();
        let mut pager = TestPagerBuilder::new(&content)
            .from_line(3)
            .silent()
            .build();
        pager.draw_status_bar(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains(&translate!("more-help-message")));
    }

    #[test]
    fn test_non_utf8_content() {
        let mut tmpfile = tempfile().unwrap();
        tmpfile.write_all(b"abc\xff\nok\n").unwrap();
        tmpfile.rewind().unwrap();
        let mut input = Input::from_file(tmpfile).unwrap();
        let mut line = Vec::new();
        assert_eq!(input.read_line(&mut line).unwrap(), 5);
        assert_eq!(line, b"abc\xff\n");
        line.clear();
        assert_eq!(input.read_line(&mut line).unwrap(), 3);
        assert_eq!(line, b"ok\n");
    }

    #[test]
    fn test_squeeze() {
        let content = "Line 0\n\n\n\nLine 4\n\n\nLine 7\n";
        let mut pager = TestPagerBuilder::new(content).lines(6).squeeze().build();
        assert_eq!(pager.content_rows, 5); // 1 line for the status bar

        // load all lines
        assert!(pager.read_until_line(7).unwrap());
        //  back‑to‑back empty lines → should squeeze
        assert!(pager.should_squeeze_line(2));
        assert!(pager.should_squeeze_line(3));
        assert!(pager.should_squeeze_line(6));
        // non‑blank or first line should not be squeezed
        assert!(!pager.should_squeeze_line(0));
        assert!(!pager.should_squeeze_line(1));
        assert!(!pager.should_squeeze_line(4));
        assert!(!pager.should_squeeze_line(5));
        assert!(!pager.should_squeeze_line(7));

        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("Line 0"));
        assert!(stdout.contains("Line 4"));
        assert!(stdout.contains("Line 7"));
    }

    #[test]
    fn test_lines_option() {
        let content = (0..5).map(|i| i.to_string() + "\n").collect::<String>();

        // Output zero lines succeeds
        let mut pager = TestPagerBuilder::new(&content).lines(0).build();
        pager.draw(None).unwrap();
        let mut stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(!stdout.is_empty());

        // Output two lines
        let mut pager = TestPagerBuilder::new(&content).lines(3).build();
        assert_eq!(pager.content_rows, 3 - 1); // 1 line for the status bar
        pager.draw(None).unwrap();
        stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("0\n"));
        assert!(stdout.contains("1\n"));
        assert!(!stdout.contains("2\n"));
    }

    #[test]
    fn test_lines_option_max_u16() {
        // The +1 for the banner line used to overflow when -n is u16::MAX.
        let matches = uu_app().get_matches_from(vec!["more", "-n", "65535"]);
        let options = Options::from(&matches);
        assert_eq!(options.lines, Some(u16::MAX));
    }

    #[test]
    fn test_from_line_option() {
        let content = (0..5).map(|i| i.to_string() + "\n").collect::<String>();

        // Output from first line
        let mut pager = TestPagerBuilder::new(&content).from_line(0).build();
        assert!(pager.handle_from_line().is_ok());
        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("0\n"));

        // Output from second line
        pager = TestPagerBuilder::new(&content).from_line(1).build();
        assert!(pager.handle_from_line().is_ok());
        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("1\n"));
        assert!(!stdout.contains("0\n"));

        // Output from out of range line
        pager = TestPagerBuilder::new(&content).from_line(99).build();
        assert!(pager.handle_from_line().is_ok());
        assert_eq!(pager.upper_mark, 0);
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains(&translate!(
            "more-error-cannot-seek-to-line",
            "line" => "100"
        )));
    }

    #[test]
    fn test_search_pattern_found() {
        let content = "foo\nbar\nbaz\n";
        let mut pager = TestPagerBuilder::new(content).pattern("bar").build();
        assert!(pager.handle_pattern_search().is_ok());
        assert_eq!(pager.upper_mark, 1);
        pager.draw(None).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains("bar"));
        assert!(!stdout.contains("foo"));
    }

    #[test]
    fn test_draw_lines_with_pattern() {
        let content = b"foo bar foo\n\xfffoo\xff\nbaz\n";
        let mut pager = TestPagerBuilder::new(content).pattern("foo").build();
        pager.draw_lines().unwrap();
        // Each match is written once and the bytes around it are kept
        assert!(
            pager
                .stdout
                .starts_with(b"\rfoo bar foo\n\r\xfffoo\xff\n\rbaz\n")
        );
    }

    #[test]
    fn test_search_pattern_not_found() {
        let content = "foo\nbar\nbaz\n";
        let mut pager = TestPagerBuilder::new(content).pattern("qux").build();
        assert!(pager.handle_pattern_search().is_ok());
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains(&translate!("more-error-pattern-not-found")));
        assert_eq!(pager.pattern, None);
        assert_eq!(pager.upper_mark, 0);
    }

    #[test]
    fn test_wrong_key() {
        let mut pager = TestPagerBuilder::default().silent().build();
        pager.draw_status_bar(Some('x')).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains(&translate!(
            "more-error-unknown-key",
            "key" => "x"
        )));

        pager = TestPagerBuilder::default().build();
        pager.draw_status_bar(Some('x')).unwrap();
        let stdout = String::from_utf8_lossy(&pager.stdout);
        assert!(stdout.contains(&BELL.to_string()));
    }
}
