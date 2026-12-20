// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDOs) ncount routput

use clap::{Arg, ArgAction, Command};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write, stdin, stdout};
use std::num::IntErrorKind;
use std::path::Path;
use unicode_width::UnicodeWidthChar;
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult, USimpleError};
use uucore::format_usage;
use uucore::quoting_style::locale_aware_shell_escape;
use uucore::show;
use uucore::translate;

const TAB_WIDTH: usize = 8;
const NL: u8 = b'\n';
const CR: u8 = b'\r';
const TAB: u8 = b'\t';
// Implementation threshold (8 KiB) to prevent unbounded buffer growth during streaming.
// Chosen as a small, fixed cap: large enough to avoid excessive flushes, but
// small enough to keep memory bounded when the input has no fold points.
const STREAMING_FLUSH_THRESHOLD: usize = 8 * 1024;

mod options {
    pub const BYTES: &str = "bytes";
    pub const CHARACTERS: &str = "characters";
    pub const SPACES: &str = "spaces";
    pub const WIDTH: &str = "width";
    pub const FILE: &str = "file";
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WidthMode {
    Columns,
    Characters,
}

struct FoldContext<'a, W: Write> {
    spaces: bool,
    width: usize,
    mode: WidthMode,
    writer: &'a mut W,
    output: &'a mut Vec<u8>,
    col_count: &'a mut usize,
    last_space: &'a mut Option<usize>,
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args = handle_obsolete(&args.collect::<Vec<_>>());
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let bytes = matches.get_flag(options::BYTES);
    let characters = matches.get_flag(options::CHARACTERS);
    let spaces = matches.get_flag(options::SPACES);
    let poss_width = matches.get_one::<String>(options::WIDTH).cloned();

    // leading blanks are skipped, trailing ones are not.
    let width = match poss_width {
        Some(inp_width) => match inp_width
            .trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C'])
            .parse::<usize>()
        {
            Ok(0) => {
                return Err(USimpleError::new(
                    1,
                    translate!("fold-error-width-out-of-range", "width" => inp_width.quote()),
                ));
            }
            Ok(parsed_width) => parsed_width,
            Err(e) if *e.kind() == IntErrorKind::PosOverflow => {
                return Err(USimpleError::new(
                    1,
                    translate!("fold-error-width-out-of-range", "width" => inp_width.quote()),
                ));
            }
            Err(_) => {
                return Err(USimpleError::new(
                    1,
                    translate!("fold-error-illegal-width", "width" => inp_width.quote()),
                ));
            }
        },
        None => 80,
    };

    let files = match matches.get_many::<OsString>(options::FILE) {
        Some(v) => v.cloned().collect(),
        None => vec![OsString::from("-")],
    };

    fold(&files, bytes, characters, spaces, width)
}

pub fn uu_app() -> Command {
    Command::new("fold")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .override_usage(format_usage(&translate!("fold-usage")))
        .about(translate!("fold-about"))
        .infer_long_args(true)
        // GNU lets a later width override an earlier one, e.g. `fold -w3 -w5`.
        .args_override_self(true)
        .arg(
            Arg::new(options::BYTES)
                .long(options::BYTES)
                .short('b')
                .help(translate!("fold-bytes-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::CHARACTERS)
                .long(options::CHARACTERS)
                .short('c')
                .help(translate!("fold-characters-help"))
                .overrides_with(options::BYTES)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::SPACES)
                .long(options::SPACES)
                .short('s')
                .help(translate!("fold-spaces-help"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::WIDTH)
                .long(options::WIDTH)
                .short('w')
                .help(translate!("fold-width-help"))
                .value_name("WIDTH")
                .allow_hyphen_values(true),
        )
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .action(ArgAction::Append)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
}

/// Whether `arg` is the obsolete `-WIDTH` form, such as `-5`.
///
/// The check is deliberately loose: GNU rejects `-5x` with
/// `invalid number of columns: '5x'` rather than treating it as a file, so
/// anything starting with a digit is taken as a (possibly invalid) width.
fn is_obsolete_width(arg: &OsStr) -> bool {
    let bytes = arg.as_encoded_bytes();
    bytes.first() == Some(&b'-') && bytes.get(1).is_some_and(u8::is_ascii_digit)
}

/// Whether `arg` is a `-w`/`--width` spelling that consumes the *next*
/// argument as its value.
fn takes_width_value(arg: &OsStr) -> bool {
    let bytes = arg.as_encoded_bytes();
    if let Some(long) = bytes.strip_prefix(b"--") {
        // `--width=5` carries its own value. A bare `--width`, or an
        // unambiguous abbreviation of it (`infer_long_args` is enabled),
        // takes the following argument.
        !long.is_empty() && !long.contains(&b'=') && options::WIDTH.as_bytes().starts_with(long)
    } else if let Some(short) = bytes.strip_prefix(b"-") {
        // Only a trailing `w` takes the next argument: in `-sw` it does, but
        // in `-w3` and `-wb` the value is attached to the flag instead. A
        // bare `-` has no trailing `w` either -- `ends_with` on an empty
        // string is false, where comparing two `find`/`checked_sub` failures
        // (both `None`) would wrongly call it a match.
        short.ends_with(b"w")
    } else {
        false
    }
}

/// Rewrite the obsolete `-WIDTH` syntax into the equivalent `--width=WIDTH`.
///
/// GNU processes options left to right, so the last width given wins no matter
/// which spelling was used (`fold -w3 -5` folds at 5). Rewriting in place keeps
/// that ordering and lets clap apply the same last-one-wins rule, via
/// `args_override_self`.
///
/// An argument is only the obsolete form when it is not already being consumed
/// as the value of `-w`/`--width`, and has not been placed after a `--`
/// terminator. Otherwise `fold -w -1` would misreport the file name as the
/// invalid width, and `fold -- -3` would silently read stdin instead of
/// failing to open the file named `-3`.
fn handle_obsolete(args: &[OsString]) -> Vec<OsString> {
    let mut result = Vec::with_capacity(args.len());
    let mut iter = args.iter();

    // argv[0] is the program name, never an option.
    if let Some(program) = iter.next() {
        result.push(program.clone());
    }

    let mut end_of_options = false;
    let mut expecting_width = false;

    for arg in iter {
        if end_of_options || expecting_width {
            expecting_width = false;
        } else if arg == "--" {
            end_of_options = true;
        } else if is_obsolete_width(arg) {
            let width = arg.to_string_lossy();
            let width = width.trim_start_matches('-');

            result.push(OsString::from(format!("--{}={width}", options::WIDTH)));
            continue;
        } else {
            expecting_width = takes_width_value(arg);
        }
        result.push(arg.clone());
    }

    result
}

fn fold(
    filenames: &[OsString],
    bytes: bool,
    characters: bool,
    spaces: bool,
    width: usize,
) -> UResult<()> {
    let mut output = BufWriter::new(stdout());

    for filename in filenames {
        let mut stdin_buf;
        let mut file_buf;
        let buffer = BufReader::new(if filename == "-" {
            stdin_buf = stdin();
            &mut stdin_buf as &mut dyn Read
        } else {
            // Like GNU, report the error but keep processing the remaining files.
            match File::open(Path::new(filename)) {
                Ok(f) => file_buf = f,
                Err(e) => {
                    show!(e.map_err_context(|| locale_aware_shell_escape(filename)));
                    continue;
                }
            }
            &mut file_buf as &mut dyn Read
        });

        if bytes {
            fold_file_bytewise(buffer, filename, spaces, width, &mut output)?;
        } else {
            let mode = if characters {
                WidthMode::Characters
            } else {
                WidthMode::Columns
            };
            fold_file(buffer, filename, spaces, width, mode, &mut output)?;
        }
    }

    output
        .flush()
        .map_err_context(|| translate!("fold-error-failed-to-write"))?;
    Ok(())
}

/// End this input on a read error so the caller can finish folding buffered text.
fn fill_buf_or_eof<'a>(input: &'a mut impl BufRead, filename: &OsStr) -> &'a [u8] {
    input.fill_buf().unwrap_or_else(|err| {
        show!(err.map_err_context(|| locale_aware_shell_escape(filename)));
        &[]
    })
}

/// Fold `file` to fit `width` (number of columns), counting all characters as
/// one column.
///
/// This function handles folding for the `-b`/`--bytes` option, counting
/// tab, backspace, and carriage return as occupying one column, identically
/// to all other characters in the stream.
///
///  If `spaces` is `true`, attempt to break lines at whitespace boundaries.
fn fold_file_bytewise<T: Read, W: Write>(
    mut file: BufReader<T>,
    filename: &OsStr,
    spaces: bool,
    width: usize,
    output: &mut W,
) -> UResult<()> {
    let mut line = Vec::new();
    // Kept across iterations so that a read error is reported only once.
    let mut at_eof = false;

    loop {
        // Pull bytes from the reader until we have strictly more than `width`
        // buffered (enough to know whether content follows a width-driven fold)
        // or we reach EOF. Reading at most `width` bytes ahead keeps memory
        // bounded even on endless streams like /dev/zero, where the old
        // read_until(NL, ..) would buffer forever waiting for a newline.
        // A few extra bytes let us see the end of a character straddling `width`.
        while !at_eof && line.len() < width + UTF8_MAX_LEN {
            let buf = fill_buf_or_eof(&mut file, filename);
            if buf.is_empty() {
                at_eof = true;
                break;
            }
            let len = buf.len();
            line.extend_from_slice(buf);
            file.consume(len);
        }

        // EOF with a tail shorter than (or equal to) `width`: no width/space
        // fold can apply, so emit it verbatim (newlines inside are preserved).
        if line.len() <= width {
            if line.is_empty() {
                break;
            }
            output.write_all(&line)?;
            break;
        }

        // We have a full `width`-byte chunk plus at least one lookahead byte.
        let chunk = &line[..width];

        // A newline no further than the `width`-th byte ends the line
        // naturally; the newline is part of the slice, so no extra newline is
        // emitted. The lookahead byte is included because a line of exactly
        // `width` bytes needs no fold at all.
        if let Some(end) = line[..=width].iter().position(|c| *c == NL).map(|i| i + 1) {
            output.write_all(&line[..end])?;
            line.drain(..end);
            continue;
        }

        // No newline: with -s, break after the last whitespace (excluding CR);
        // otherwise hard-wrap at `width`.
        let end = if spaces {
            chunk
                .iter()
                .rposition(|c| c.is_ascii_whitespace() && *c != CR)
                .map_or_else(|| utf8_safe_end(&line, width), |i| i + 1)
        } else {
            utf8_safe_end(&line, width)
        };

        // A character wider than `width` ends past it: a newline right after
        // it ends the line, so no extra break is needed.
        if line.get(end) == Some(&NL) {
            output.write_all(&line[..=end])?;
            line.drain(..=end);
            continue;
        }
        // Same at EOF: the last line keeps its missing newline.
        if at_eof && end == line.len() {
            output.write_all(&line)?;
            break;
        }

        // Width/space-driven fold: the checks above ruled out a newline at
        // `end`, so the break always needs one.
        output.write_all(&line[..end])?;
        output.write_all(&[NL])?;
        line.drain(..end);
    }
    Ok(())
}

const UTF8_MAX_LEN: usize = 4;

/// Return where to cut `line` for at most `width` bytes without splitting a
/// valid UTF-8 character. A character longer than `width` is kept whole.
fn utf8_safe_end(line: &[u8], width: usize) -> usize {
    let is_continuation = |b: u8| b & 0xC0 == 0x80;
    if line.get(width).is_none_or(|b| !is_continuation(*b)) {
        return width;
    }
    for start in (width.saturating_sub(UTF8_MAX_LEN - 1)..width).rev() {
        if is_continuation(line[start]) {
            continue;
        }
        let tail = &line[start..line.len().min(start + UTF8_MAX_LEN)];
        let valid = match std::str::from_utf8(tail) {
            Ok(s) => s,
            Err(e) => std::str::from_utf8(&tail[..e.valid_up_to()]).unwrap_or(""),
        };
        return match valid.chars().next() {
            Some(c) if start + c.len_utf8() > width => {
                if start == 0 {
                    c.len_utf8()
                } else {
                    start
                }
            }
            _ => width,
        };
    }
    width
}

fn next_tab_stop(col_count: usize) -> usize {
    col_count + TAB_WIDTH - col_count % TAB_WIDTH
}

fn compute_col_count(buffer: &[u8], mode: WidthMode) -> usize {
    if let Ok(s) = std::str::from_utf8(buffer) {
        let mut width = 0;
        for ch in s.chars() {
            match ch {
                '\r' => width = 0,
                '\t' => width = next_tab_stop(width),
                '\x08' => width = width.saturating_sub(1),
                _ => {
                    width += match mode {
                        WidthMode::Characters => 1,
                        WidthMode::Columns => UnicodeWidthChar::width(ch).unwrap_or(0),
                    }
                }
            }
        }
        width
    } else {
        let mut width = 0;
        for &byte in buffer {
            match byte {
                CR => width = 0,
                TAB => width = next_tab_stop(width),
                0x08 => width = width.saturating_sub(1),
                _ => width += 1,
            }
        }
        width
    }
}

fn emit_output<W: Write>(ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    // Emit one folded line:
    // - with `-s`, cut at the last remembered whitespace when possible
    // - otherwise, cut at the current buffer end
    // The remainder (if any) stays in the buffer for the next line.
    let consume = match *ctx.last_space {
        Some(index) => index + 1,
        None => ctx.output.len(),
    };

    if consume > 0 {
        ctx.writer.write_all(&ctx.output[..consume])?;
    }
    ctx.writer.write_all(&[NL])?;

    let last_space = *ctx.last_space;

    if consume < ctx.output.len() {
        ctx.output.drain(..consume);
    } else {
        ctx.output.clear();
    }

    *ctx.col_count = compute_col_count(ctx.output, ctx.mode);

    if ctx.spaces {
        // Rebase the remembered whitespace position into the remaining buffer.
        *ctx.last_space = last_space.and_then(|idx| {
            if idx < consume {
                None
            } else {
                Some(idx - consume)
            }
        });
    } else {
        *ctx.last_space = None;
    }
    Ok(())
}

fn maybe_flush_unbroken_output<W: Write>(ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    // In streaming mode without `-s`, avoid unbounded buffering by periodically
    // flushing long unbroken segments. With `-s` we must keep the buffer so we
    // can still break at the last whitespace boundary.
    if ctx.spaces || ctx.output.len() < STREAMING_FLUSH_THRESHOLD {
        return Ok(());
    }

    // Write raw bytes without inserting a newline; folding will continue
    // based on updated column tracking in the caller. Keep the last byte
    // buffered: callers take a non-empty buffer to mean that the current
    // line has started, and decide whether a tab or wide character folds
    // on that.
    let keep = ctx.output.len() - 1;
    ctx.writer.write_all(&ctx.output[..keep])?;
    ctx.output.drain(..keep);
    Ok(())
}

fn push_byte<W: Write>(ctx: &mut FoldContext<'_, W>, byte: u8) -> UResult<()> {
    // Append a single byte to the buffer.
    ctx.output.push(byte);
    maybe_flush_unbroken_output(ctx)
}

fn push_bytes<W: Write>(ctx: &mut FoldContext<'_, W>, bytes: &[u8]) -> UResult<()> {
    // Append a byte slice to the buffer and flush if it grows too large.
    if bytes.is_empty() {
        return Ok(());
    }
    ctx.output.extend_from_slice(bytes);
    maybe_flush_unbroken_output(ctx)
}

fn advance_tab<W: Write>(ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    loop {
        let next_stop = next_tab_stop(*ctx.col_count);
        if next_stop > ctx.width && !ctx.output.is_empty() {
            emit_output(ctx)?;
            continue;
        }
        *ctx.col_count = next_stop;
        return Ok(());
    }
}

fn process_ascii_line<W: Write>(line: &[u8], ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    let mut idx = 0;
    let len = line.len();

    while idx < len {
        match line[idx] {
            NL => {
                *ctx.last_space = None;
                emit_output(ctx)?;
                idx += 1;
            }
            CR => {
                push_byte(ctx, CR)?;
                *ctx.col_count = 0;
                idx += 1;
            }
            0x08 => {
                push_byte(ctx, 0x08)?;
                *ctx.col_count = ctx.col_count.saturating_sub(1);
                idx += 1;
            }
            TAB => {
                advance_tab(ctx)?;
                if ctx.spaces {
                    *ctx.last_space = Some(ctx.output.len());
                } else {
                    *ctx.last_space = None;
                }
                push_byte(ctx, TAB)?;
                idx += 1;
            }
            0x00..=0x07 | 0x0B..=0x0C | 0x0E..=0x1F | 0x7F => {
                push_byte(ctx, line[idx])?;
                if ctx.spaces && line[idx].is_ascii_whitespace() && line[idx] != CR {
                    *ctx.last_space = Some(ctx.output.len() - 1);
                } else if !ctx.spaces {
                    *ctx.last_space = None;
                }

                if ctx.mode == WidthMode::Characters {
                    *ctx.col_count = ctx.col_count.saturating_add(1);
                    if *ctx.col_count >= ctx.width {
                        emit_output(ctx)?;
                    }
                }
                idx += 1;
            }
            _ => {
                let start = idx;
                while idx < len
                    && !matches!(
                        line[idx],
                        NL | CR | TAB | 0x08 | 0x00..=0x07 | 0x0B..=0x0C | 0x0E..=0x1F | 0x7F
                    )
                {
                    idx += 1;
                }
                push_ascii_segment(&line[start..idx], ctx)?;
            }
        }
    }

    Ok(())
}

fn push_ascii_segment<W: Write>(segment: &[u8], ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    if segment.is_empty() {
        return Ok(());
    }

    let mut remaining = segment;

    while !remaining.is_empty() {
        if *ctx.col_count >= ctx.width {
            emit_output(ctx)?;
            continue;
        }

        let available = ctx.width - *ctx.col_count;
        let take = remaining.len().min(available);
        let base_len = ctx.output.len();

        push_bytes(ctx, &remaining[..take])?;
        *ctx.col_count += take;

        if ctx.spaces {
            if let Some(pos) = remaining[..take]
                .iter()
                .rposition(|b| b.is_ascii_whitespace() && *b != CR)
            {
                *ctx.last_space = Some(base_len + pos);
            }
        } else {
            *ctx.last_space = None;
        }

        remaining = &remaining[take..];
    }

    Ok(())
}

fn process_utf8_line<W: Write>(line: &str, ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    if line.is_ascii() {
        return process_ascii_line(line.as_bytes(), ctx);
    }

    process_utf8_chars(line, ctx)
}

fn process_utf8_chars<W: Write>(line: &str, ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    let line_bytes = line.as_bytes();
    let mut iter = line.char_indices().peekable();

    while let Some((byte_idx, ch)) = iter.next() {
        if ch == '\n' {
            *ctx.last_space = None;
            emit_output(ctx)?;
            continue;
        }

        // Include combining characters with the base character when we are
        // measuring by display columns. In character-counting mode every
        // scalar value must advance the counter to match `chars().count()`
        // semantics (see `fold_characters_reference` in the tests), so we do
        // not coalesce zero-width scalars there.
        if ctx.mode == WidthMode::Columns {
            while let Some(&(_, next_ch)) = iter.peek() {
                if UnicodeWidthChar::width(next_ch).unwrap_or(1) == 0 {
                    iter.next();
                } else {
                    break;
                }
            }
        }

        let next_idx = iter.peek().map_or(line_bytes.len(), |(idx, _)| *idx);

        if ch == '\r' {
            push_bytes(ctx, &line_bytes[byte_idx..next_idx])?;
            *ctx.col_count = 0;
            continue;
        }

        if ch == '\x08' {
            push_bytes(ctx, &line_bytes[byte_idx..next_idx])?;
            *ctx.col_count = ctx.col_count.saturating_sub(1);
            continue;
        }

        if *ctx.col_count >= ctx.width {
            emit_output(ctx)?;
        }

        if ch == '\t' {
            advance_tab(ctx)?;
            if ctx.spaces {
                *ctx.last_space = Some(ctx.output.len());
            } else {
                *ctx.last_space = None;
            }
            push_bytes(ctx, &line_bytes[byte_idx..next_idx])?;
            continue;
        }

        let added = match ctx.mode {
            WidthMode::Columns => UnicodeWidthChar::width(ch).unwrap_or(0),
            WidthMode::Characters => 1,
        };

        if ctx.mode == WidthMode::Columns
            && added > 0
            && *ctx.col_count + added > ctx.width
            && !ctx.output.is_empty()
        {
            emit_output(ctx)?;
        }

        if ctx.spaces && ch.is_ascii_whitespace() {
            *ctx.last_space = Some(ctx.output.len());
        }

        push_bytes(ctx, &line_bytes[byte_idx..next_idx])?;
        *ctx.col_count = ctx.col_count.saturating_add(added);
    }

    Ok(())
}

fn process_non_utf8_line<W: Write>(line: &[u8], ctx: &mut FoldContext<'_, W>) -> UResult<()> {
    for &byte in line {
        if byte == NL {
            *ctx.last_space = None;
            emit_output(ctx)?;
            continue;
        }

        if !matches!(byte, CR | 0x08) && *ctx.col_count >= ctx.width {
            emit_output(ctx)?;
        }

        match byte {
            CR => *ctx.col_count = 0,
            TAB => {
                advance_tab(ctx)?;
                *ctx.last_space = if ctx.spaces {
                    Some(ctx.output.len())
                } else {
                    None
                };
                push_byte(ctx, byte)?;
                continue;
            }
            0x08 => *ctx.col_count = ctx.col_count.saturating_sub(1),
            _ if ctx.spaces && byte.is_ascii_whitespace() => {
                *ctx.last_space = Some(ctx.output.len());
                *ctx.col_count = ctx.col_count.saturating_add(1);
            }
            _ => *ctx.col_count = ctx.col_count.saturating_add(1),
        }

        push_byte(ctx, byte)?;
    }

    Ok(())
}

/// Process buffered bytes, emitting output for valid UTF-8 prefixes and
/// deferring incomplete sequences until more input arrives.
///
/// Invalid bytes are handled in non-UTF-8 mode one sequence at a time, so the
/// valid UTF-8 around them is still folded by character.
fn process_pending_chunk<W: Write>(
    pending: &mut Vec<u8>,
    ctx: &mut FoldContext<'_, W>,
) -> UResult<()> {
    let mut start = 0;
    while start < pending.len() {
        match std::str::from_utf8(&pending[start..]) {
            Ok(valid) => {
                process_utf8_line(valid, ctx)?;
                start = pending.len();
            }
            Err(err) => {
                let valid_up_to = start + err.valid_up_to();
                if valid_up_to > start {
                    let valid =
                        std::str::from_utf8(&pending[start..valid_up_to]).expect("valid prefix");
                    process_utf8_line(valid, ctx)?;
                    start = valid_up_to;
                }

                // An incomplete sequence at the end waits for more input.
                let Some(error_len) = err.error_len() else {
                    break;
                };

                process_non_utf8_line(&pending[start..start + error_len], ctx)?;
                start += error_len;
            }
        }
    }
    pending.drain(..start);

    Ok(())
}

/// Fold `file` to fit `width` (number of columns).
///
/// By default `fold` treats tab, backspace, and carriage return specially:
/// tab characters count as 8 columns, backspace decreases the
/// column count, and carriage return resets the column count to 0.
///
/// If `spaces` is `true`, attempt to break lines at whitespace boundaries.
#[allow(unused_assignments)]
#[allow(clippy::cognitive_complexity)]
fn fold_file<T: Read, W: Write>(
    mut file: BufReader<T>,
    filename: &OsStr,
    spaces: bool,
    width: usize,
    mode: WidthMode,
    writer: &mut W,
) -> UResult<()> {
    let mut output = Vec::new();
    let mut col_count = 0;
    let mut last_space = None;
    let mut pending = Vec::with_capacity(8 * 1024);

    {
        let mut ctx = FoldContext {
            spaces,
            width,
            mode,
            writer,
            output: &mut output,
            col_count: &mut col_count,
            last_space: &mut last_space,
        };

        loop {
            let buffer = fill_buf_or_eof(&mut file, filename);
            if buffer.is_empty() {
                break;
            }
            pending.extend_from_slice(buffer);
            let consumed = buffer.len();
            file.consume(consumed);

            process_pending_chunk(&mut pending, &mut ctx)?;
        }

        if !pending.is_empty() {
            match std::str::from_utf8(&pending) {
                Ok(s) => process_utf8_line(s, &mut ctx)?,
                Err(_) => process_non_utf8_line(&pending, &mut ctx)?,
            }
            pending.clear();
        }

        if !ctx.output.is_empty() {
            ctx.writer.write_all(ctx.output)?;
            ctx.output.clear();
        }
    }

    Ok(())
}
