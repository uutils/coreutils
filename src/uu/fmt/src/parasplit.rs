// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) INFTY MULT PSKIP accum aftertab beforetab breakwords fmt's formatline linebreak linebreaking linebreaks linelen maxlength minlength nchars noformat noformatline ostream overlen parasplit plass pmatch poffset posn powf prefixindent punct signum slen sstart tabwidth tlen underlen winfo wlen wordlen wordsplits xanti xprefix

use std::io::{self, BufRead, Read};
use std::iter::Peekable;
use std::slice::Iter;

use crate::FileOrStdReader;
use crate::FmtOptions;

// Prevent unbounded buffering on inputs without newlines.
const MAX_LINE_BYTES: usize = 1024 * 1024; // 1 MiB

/// Column contribution of a decoded character toward GNU `fmt` `-w`/`--width`.
///
/// Current GNU `fmt` (through at least 9.11) is not multibyte-aware: it measures
/// line length in UTF-8 bytes (pointer differences in `fmt.c`), not Unicode
/// display columns. Match that so wrapping agrees on CJK and other multibyte text.
/// When GNU switches to display-column width, revisit this.
fn char_width(c: char) -> usize {
    c.len_utf8()
}

/// Return the UTF-8 sequence length implied by a leading byte, or `None` if invalid.
fn utf8_char_width(byte: u8) -> Option<usize> {
    // UTF-8 leading-byte ranges per Unicode Standard, Ch. 3, Table 3-7 and RFC 3629.
    // 00..7F => 1 byte; C2..DF => 2 bytes; E0..EF => 3 bytes; F0..F4 => 4 bytes.
    // Disallowed bytes include C0..C1 and F5..FF.
    const ASCII_MAX: u8 = 0x7F;
    const TWO_BYTE_START: u8 = 0xC2;
    const TWO_BYTE_END: u8 = 0xDF;
    const THREE_BYTE_START: u8 = 0xE0;
    const THREE_BYTE_END: u8 = 0xEF;
    const FOUR_BYTE_START: u8 = 0xF0;
    const FOUR_BYTE_END: u8 = 0xF4; // up to U+10FFFF

    if byte <= ASCII_MAX {
        return Some(1);
    }
    if (TWO_BYTE_START..=TWO_BYTE_END).contains(&byte) {
        return Some(2);
    }
    if (THREE_BYTE_START..=THREE_BYTE_END).contains(&byte) {
        return Some(3);
    }
    if (FOUR_BYTE_START..=FOUR_BYTE_END).contains(&byte) {
        return Some(4);
    }
    None
}

/// Decode a UTF-8 character starting at `start`, returning the char and bytes consumed.
fn decode_char(bytes: &[u8], start: usize) -> (Option<char>, usize) {
    let Some(&first) = bytes.get(start) else {
        return (None, 1);
    };
    if first < 0x80 {
        return (Some(first as char), 1);
    }

    let Some(width) = utf8_char_width(first) else {
        return (None, 1);
    };

    if start + width > bytes.len() {
        return (None, 1);
    }

    match std::str::from_utf8(&bytes[start..start + width]) {
        Ok(s) => (s.chars().next(), width),
        Err(_) => (None, 1),
    }
}

struct DecodedCharInfo {
    ch: Option<char>,
    consumed: usize,
    width: usize,
    is_ascii: bool,
}

fn decode_char_info(bytes: &[u8], start: usize) -> DecodedCharInfo {
    let (ch, consumed) = decode_char(bytes, start);
    let (width, is_ascii) = match ch {
        Some(c) => (char_width(c), c.is_ascii()),
        None => (1, false),
    };
    DecodedCharInfo {
        ch,
        consumed,
        width,
        is_ascii,
    }
}

/// Compute GNU-compatible width for a UTF-8 byte slice (byte length).
/// Invalid UTF-8 bytes are treated as width 1 each via `decode_char_info`.
fn byte_width(bytes: &[u8]) -> usize {
    let mut width = 0;
    let mut idx = 0;
    while idx < bytes.len() {
        let info = decode_char_info(bytes, idx);
        width += info.width;
        idx += info.consumed;
    }
    width
}

/// Returns the width after the character at `idx` and the bytes it uses, with tabs
/// advancing to the next multiple of `tabwidth`.
fn advance_indent(width: usize, bytes: &[u8], idx: usize, tabwidth: usize) -> (usize, usize) {
    if bytes[idx] == b'\t' {
        return ((width / tabwidth + 1) * tabwidth, 1);
    }
    let info = decode_char_info(bytes, idx);
    (width + info.width, info.consumed)
}

/// Like [`byte_width`], with tabs advancing to the next multiple of `tabwidth`.
fn indent_width(bytes: &[u8], tabwidth: usize) -> usize {
    let mut width = 0;
    let mut idx = 0;
    while idx < bytes.len() {
        let consumed;
        (width, consumed) = advance_indent(width, bytes, idx, tabwidth);
        idx += consumed;
    }
    width
}

/// GNU fmt has a more restrictive definition of whitespace than Unicode.
/// It only considers ASCII whitespace characters (space, tab, newline, etc.)
/// and excludes many Unicode whitespace characters like non-breaking spaces.
fn is_fmt_whitespace(c: char) -> bool {
    // Only ASCII whitespace characters are considered whitespace in GNU fmt
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C')
}

/// Blanks between words and in the indent. `\r`, `\v` and `\f` end a word
/// but are kept as the start of the next one.
fn is_fmt_whitespace_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n')
}

// lines with PSKIP, lacking PREFIX, or which are entirely blank are
// NoFormatLines; otherwise, they are FormatLines
#[derive(Debug)]
pub enum Line {
    FormatLine(FileLine),
    NoFormatLine(NoFormatLine),
}

/// A line that is copied as it is
#[derive(Debug)]
pub struct NoFormatLine {
    pub line: Vec<u8>,
    /// Whether the line is entirely blank
    blank: bool,
    /// Whether the line ends with a newline in the output
    pub newline: bool,
}

/// Each line's prefix has to be considered to know whether to merge it with
/// the next line or not
#[derive(Debug)]
pub struct FileLine {
    line: Vec<u8>,
    /// Whether this line was split because it reached [`MAX_LINE_BYTES`].
    hit_limit: bool,
    /// The end of the indent, always the start of the text
    indent_end: usize,
    /// Column where the prefix starts, after expanding tabs.
    prefix_indent_len: usize,
    /// Printed length of indent taking into account tabs (GNU: byte-oriented)
    indent_len: usize,
    /// PREFIX indent length taking into account tabs
    prefix_len: usize,
}

/// Iterator that produces a stream of Lines from a file
pub struct FileLines<'a> {
    opts: &'a FmtOptions,
    reader: &'a mut FileOrStdReader,
    pending: Vec<u8>,
    continuation: Option<LineMode>,
}

#[derive(Clone, Copy)]
enum LineMode {
    Format,
    PassThrough,
}

struct LimitedLine {
    bytes: Vec<u8>,
    has_newline: bool,
    hit_limit: bool,
}

impl FileLines<'_> {
    fn new<'b>(opts: &'b FmtOptions, reader: &'b mut FileOrStdReader) -> FileLines<'b> {
        FileLines {
            opts,
            reader,
            pending: Vec::new(),
            continuation: None,
        }
    }

    /// Read a line, limiting memory usage on inputs without newlines.
    fn read_limited_line(&mut self) -> io::Result<Option<LimitedLine>> {
        let mut line = std::mem::take(&mut self.pending);
        let remaining = MAX_LINE_BYTES - line.len();
        let bytes_read = (&mut *self.reader)
            .take(remaining as u64)
            .read_until(b'\n', &mut line)?;

        if bytes_read == 0 && line.is_empty() && self.continuation.is_none() {
            return Ok(None);
        }

        let hit_limit = line.len() == MAX_LINE_BYTES && !line.ends_with(b"\n");
        if hit_limit {
            // Keep an incomplete UTF-8 character for the next read, without
            // looking ahead into a potentially stalled stream.
            let suffix_start = line.len().saturating_sub(3);
            let pending_start = line[suffix_start..]
                .iter()
                .rposition(|byte| byte & 0xC0 != 0x80)
                .map(|offset| suffix_start + offset)
                .filter(|&start| {
                    std::str::from_utf8(&line[start..])
                        .is_err_and(|error| error.error_len().is_none())
                });
            if let Some(start) = pending_start {
                self.pending = line.split_off(start);
            }
        }
        let has_newline = line.ends_with(b"\n");
        if has_newline {
            line.pop();
        }

        Ok(Some(LimitedLine {
            bytes: line,
            has_newline,
            hit_limit,
        }))
    }

    /// returns true if this line should be formatted
    fn match_prefix(&self, line: &[u8]) -> (bool, usize) {
        let Some(prefix) = &self.opts.prefix else {
            return (true, 0);
        };

        FileLines::match_prefix_generic(prefix, line, self.opts.xprefix)
    }

    /// returns true if this line should be formatted
    fn match_anti_prefix(&self, line: &[u8]) -> bool {
        let Some(anti_prefix) = &self.opts.anti_prefix else {
            return true;
        };

        match FileLines::match_prefix_generic(anti_prefix.as_bytes(), line, self.opts.xanti_prefix)
        {
            (true, _) => false,
            (_, _) => true,
        }
    }

    fn match_prefix_generic(pfx: &[u8], line: &[u8], exact: bool) -> (bool, usize) {
        if line.starts_with(pfx) {
            return (true, 0);
        }

        if !exact {
            let mut i = 0;
            while i < line.len() {
                if line[i..].starts_with(pfx) {
                    return (true, i);
                } else if !is_fmt_whitespace_byte(line[i]) {
                    break;
                }
                i += 1;
            }
        }

        (false, 0)
    }

    fn compute_indent(&self, bytes: &[u8], prefix_end: usize) -> (usize, usize, usize) {
        let mut prefix_len = 0;
        let mut indent_len = 0;
        let mut indent_end = bytes.len();
        let mut idx = 0;
        while idx < bytes.len() {
            if idx == prefix_end {
                // we found the end of the prefix, so this is the printed length of the prefix here
                prefix_len = indent_len;
            }

            let byte = bytes[idx];
            if idx >= prefix_end && !is_fmt_whitespace_byte(byte) {
                indent_end = idx;
                break;
            }

            let consumed;
            (indent_len, consumed) = advance_indent(indent_len, bytes, idx, self.opts.tabwidth);
            idx += consumed;
        }
        if indent_end == bytes.len() {
            indent_end = idx;
        }
        (indent_end, prefix_len, indent_len)
    }
}

impl Iterator for FileLines<'_> {
    type Item = io::Result<Line>;

    fn next(&mut self) -> Option<Self::Item> {
        let (n, has_newline, hit_limit, mut continuing) = loop {
            let LimitedLine {
                bytes,
                has_newline,
                hit_limit,
            } = match self.read_limited_line().transpose()? {
                Ok(line) => line,
                Err(error) => return Some(Err(error)),
            };
            let continuing = self.continuation.take();
            if matches!(continuing, Some(LineMode::Format)) && bytes.is_empty() && !hit_limit {
                // The preceding formatted chunk already supplied its newline.
                continue;
            }
            break (bytes, has_newline, hit_limit, continuing);
        };

        let blank = n.iter().all(|&b| is_fmt_whitespace_byte(b));
        if hit_limit
            && blank
            && continuing.is_none()
            && (self.opts.prefix.is_some() || self.opts.anti_prefix.is_some())
        {
            // A prefix may follow beyond this bound. Copy the whole logical
            // line rather than discard whitespace or read ahead to decide.
            continuing = Some(LineMode::PassThrough);
        }

        // Blank lines enable mail-header detection, except in pass-through mode.
        if !matches!(continuing, Some(LineMode::PassThrough)) && blank {
            if hit_limit {
                self.continuation = Some(LineMode::Format);
            }
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: Vec::new(),
                blank: true,
                newline: true,
            })));
        }

        let (pmatch, poffset) = if continuing.is_some() {
            (true, 0)
        } else {
            self.match_prefix(&n)
        };
        let prefix_end = if continuing.is_some() {
            0
        } else {
            poffset + self.opts.prefix.as_ref().map_or(0, Vec::len)
        };
        let prefix_only = pmatch && n[prefix_end..].iter().all(|&b| is_fmt_whitespace_byte(b));
        let mode = continuing.unwrap_or_else(|| {
            // Only a complete prefix-only line can override the skip prefix.
            if !pmatch || ((hit_limit || !prefix_only) && !self.match_anti_prefix(&n)) {
                LineMode::PassThrough
            } else {
                LineMode::Format
            }
        });
        if hit_limit {
            self.continuation = Some(mode);
        }

        if matches!(mode, LineMode::PassThrough) {
            // Only the logical line ending supplies a newline, even at EOF.
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: n,
                blank: false,
                newline: has_newline,
            })));
        }

        if prefix_only {
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: n,
                blank: false,
                newline: !hit_limit,
            })));
        }

        let (indent_end, prefix_len, indent_len) = self.compute_indent(&n, prefix_end);

        Some(Ok(Line::FormatLine(FileLine {
            prefix_indent_len: indent_width(&n[..poffset], self.opts.tabwidth),
            line: n,
            hit_limit,
            indent_end,
            indent_len,
            prefix_len,
        })))
    }
}

/// Count tabs and trailing spaces, avoiding a lone tab that advances just one column.
pub(crate) fn tabbed_spacing(column: usize, target: usize, tabwidth: usize) -> (usize, usize) {
    let tabs = target / tabwidth - column / tabwidth;
    if tabs > 1 || (tabs == 1 && column % tabwidth != tabwidth - 1) {
        (tabs, target % tabwidth)
    } else {
        (0, target - column)
    }
}

/// Use tab stops on either side of the prefix, keeping its contents intact.
fn compress_indent(indent: &mut Vec<u8>, width: usize, tabwidth: usize) {
    if width < tabwidth {
        return;
    }
    let pad = |column, target| {
        let (tabs, spaces) = tabbed_spacing(column, target, tabwidth);
        std::iter::repeat_n(b'\t', tabs).chain(std::iter::repeat_n(b' ', spaces))
    };
    let is_prefix = |&b: &u8| !is_fmt_whitespace_byte(b);
    if let (Some(first), Some(last)) = (
        indent.iter().position(is_prefix),
        indent.iter().rposition(is_prefix),
    ) {
        let mut output = Vec::with_capacity(indent.len());
        output.extend(pad(0, indent_width(&indent[..first], tabwidth)));
        output.extend_from_slice(&indent[first..=last]);
        output.extend(pad(indent_width(&indent[..=last], tabwidth), width));
        *indent = output;
    } else {
        indent.clear();
        indent.extend(pad(0, width));
    }
}

/// Lines to format together and the indentation to use for their output.
#[derive(Debug)]
pub struct Paragraph {
    /// the lines of the file
    lines: Vec<FileLine>,
    /// string representing the init, that is, the first line's indent
    pub init_str: Vec<u8>,
    /// printable length of the init string considering TABWIDTH
    pub init_len: usize,
    /// string representing indent
    pub indent_str: Vec<u8>,
    /// length of above
    pub indent_len: usize,
    /// we need to know if this is a mail header because we do word splitting differently in that case
    pub mail_header: bool,
}

/// An iterator producing a stream of paragraphs from a stream of lines
/// given a set of options.
pub struct ParagraphStream<'a> {
    lines: Peekable<FileLines<'a>>,
    next_mail: bool,
    saw_tab: bool,
    opts: &'a FmtOptions,
}

impl ParagraphStream<'_> {
    pub fn new<'b>(opts: &'b FmtOptions, reader: &'b mut FileOrStdReader) -> ParagraphStream<'b> {
        let lines = FileLines::new(opts, reader).peekable();
        // at the beginning of the file, we might find mail headers
        ParagraphStream {
            lines,
            next_mail: true,
            saw_tab: false,
            opts,
        }
    }

    /// Detect RFC822 mail header
    fn is_mail_header(line: &FileLine) -> bool {
        // a mail header begins with either "From " (envelope sender line)
        // or with a sequence of printable ASCII chars (33 to 126, inclusive,
        // except colon) followed by a colon.
        if line.indent_end > 0 {
            false
        } else {
            let l_slice = &line.line[..];
            if l_slice.starts_with(b"From ") {
                true
            } else {
                let Some(colon_posn) = l_slice.iter().position(|&b| b == b':') else {
                    return false;
                };

                // header field must be nonzero length
                if colon_posn == 0 {
                    return false;
                }

                l_slice[..colon_posn]
                    .iter()
                    .all(|&b| (33..=126).contains(&(b as usize)) && b != b':')
            }
        }
    }
}

#[derive(Debug)]
pub enum ParagraphStreamError {
    /// A line that should be passed through unformatted
    NoFormatLine(NoFormatLine),
    /// An IO error encountered while reading
    IoError(io::Error),
}

impl Iterator for ParagraphStream<'_> {
    type Item = Result<Paragraph, ParagraphStreamError>;

    #[allow(clippy::cognitive_complexity)]
    fn next(&mut self) -> Option<Self::Item> {
        // Return unformatted lines directly, but propagate read errors.
        match self.lines.peek()? {
            Err(_) => {
                // peek() confirmed the next item is a read error.
                let Some(Err(e)) = self.lines.next() else {
                    unreachable!("peeked read error must still be available");
                };
                return Some(Err(ParagraphStreamError::IoError(e)));
            }
            Ok(Line::FormatLine(_)) => {}
            Ok(Line::NoFormatLine(_)) => {
                let Some(Ok(Line::NoFormatLine(nfl))) = self.lines.next() else {
                    unreachable!("peeked unformatted line must still be available");
                };

                self.next_mail = nfl.blank;
                return Some(Err(ParagraphStreamError::NoFormatLine(nfl)));
            }
        }

        // Found a FormatLine; build a paragraph.
        let mut init_str = Vec::new();
        let mut init_len = 0;
        let mut indent_str = Vec::new();
        let mut indent_len = 0;
        let mut prefix_len = 0;
        let mut prefix_indent_len = 0;
        let mut p_lines = Vec::new();

        let mut in_mail = false;
        let mut second_done = false; // for crown or tagged mode

        while let Some(Ok(Line::FormatLine(fl))) = self.lines.peek() {
            // A tab in the next line's indent also affects how this paragraph is printed.
            self.saw_tab |= fl.line[..fl.indent_end].contains(&b'\t');
            if p_lines.is_empty() {
                // First time through the loop: set up the paragraph.
                if self.opts.mail && self.next_mail && ParagraphStream::is_mail_header(fl) {
                    in_mail = true;
                    // Mail headers have no indent or prefix indent.
                    indent_str.extend_from_slice(b"  ");
                    indent_len = 2;
                } else {
                    if self.opts.crown || self.opts.tagged {
                        init_str.extend_from_slice(&fl.line[..fl.indent_end]);
                        init_len = fl.indent_len;
                    } else {
                        second_done = true;
                    }

                    // Initialize indentation from the first line.
                    indent_str.extend_from_slice(&fl.line[..fl.indent_end]);
                    indent_len = fl.indent_len;

                    prefix_len = fl.prefix_len;
                    prefix_indent_len = fl.prefix_indent_len;

                    // In tagged mode, until a second line gives the indent, GNU fmt
                    // puts the following lines right after the prefix, 3 columns in
                    // when the first line starts at column 0.
                    if self.opts.tagged {
                        let prefix_end = indent_str
                            .iter()
                            .rposition(|&b| !is_fmt_whitespace_byte(b))
                            .map_or(0, |i| i + 1);
                        indent_str.truncate(prefix_end);
                        indent_len = indent_width(&indent_str, self.opts.tabwidth);
                        if fl.indent_len == 0 {
                            indent_str.extend_from_slice(b"   ");
                            indent_len = 3;
                        }
                    }
                }
            } else if self.opts.split_only {
                break;
            } else if in_mail {
                // Lines following mail headers must begin with spaces.
                if fl.indent_end == 0 || (self.opts.prefix.is_some() && fl.prefix_indent_len == 0) {
                    break;
                }
            } else if !second_done {
                // In crown and tagged modes, prefix information must match.
                if prefix_len != fl.prefix_len || prefix_indent_len != fl.prefix_indent_len {
                    break;
                }

                // in tagged mode, indent has to be *different* on following lines
                if self.opts.tagged && init_len == fl.indent_len {
                    break;
                }

                // Use the second line's indentation.
                indent_str.clear();
                indent_str.extend_from_slice(&fl.line[..fl.indent_end]);
                indent_len = fl.indent_len;

                second_done = true;
            } else {
                // A mismatch indicates the start of another paragraph.
                if prefix_indent_len != fl.prefix_indent_len
                    || indent_len != fl.indent_len
                    || prefix_len != fl.prefix_len
                {
                    break;
                }
            }

            // peek() confirmed that this is a formatted line.
            let Some(Ok(Line::FormatLine(fl))) = self.lines.next() else {
                unreachable!("peeked formatted line must still be available");
            };

            let hit_limit = fl.hit_limit;
            self.saw_tab |= fl.line[fl.indent_end..].contains(&b'\t');
            p_lines.push(fl);

            // A line split at the safety limit must end the paragraph so an
            // endless input can make progress.
            if hit_limit {
                break;
            }
        }

        // Allow another mail header only after a mail header paragraph.
        self.next_mail = in_mail;

        if self.saw_tab && !in_mail {
            compress_indent(&mut init_str, init_len, self.opts.tabwidth);
            compress_indent(&mut indent_str, indent_len, self.opts.tabwidth);
        }

        Some(Ok(Paragraph {
            lines: p_lines,
            init_str,
            init_len,
            indent_str,
            indent_len,
            mail_header: in_mail,
        }))
    }
}

pub struct ParaWords<'a> {
    opts: &'a FmtOptions,
    para: &'a Paragraph,
    words: Vec<WordInfo<'a>>,
}

impl<'a> ParaWords<'a> {
    pub fn new(opts: &'a FmtOptions, para: &'a Paragraph) -> Self {
        let mut pw = ParaWords {
            opts,
            para,
            words: Vec::new(),
        };
        pw.create_words();
        pw
    }

    fn create_words(&mut self) {
        if self.para.mail_header {
            // no extra spacing for mail headers; always exactly 1 space
            // safe to trim_start on every line of a mail header, since the
            // first line is guaranteed not to have any spaces
            self.words.extend(
                self.para
                    .lines
                    .iter()
                    .flat_map(|line| {
                        line.line
                            .split(|b| is_fmt_whitespace_byte(*b))
                            .filter(|segment| !segment.is_empty())
                    })
                    .map(|x| WordInfo {
                        word: x,
                        word_start: 0,
                        word_nchars: byte_width(x),
                        space_width: 0,
                        space_has_tab: false,
                        sentence_start: false,
                        ends_punct: false,
                        new_line: false,
                    }),
            );
        } else {
            self.words.extend(self.para.lines.iter().flat_map(|line| {
                WordSplit::new(self.opts, &line.line[line.indent_end..], line.indent_len)
            }));
        }
    }

    pub fn words(&'a self) -> Iter<'a, WordInfo<'a>> {
        self.words.iter()
    }
}

struct WordSplit<'a> {
    opts: &'a FmtOptions,
    bytes: &'a [u8],
    length: usize,
    position: usize,
    /// input column of `position`, with tabs expanded
    column: usize,
    prev_punct: bool,
}

impl WordSplit<'_> {
    /// Returns the input width of the whitespace at the start of `bytes` (tabs
    /// expanded from `self.column`), whether it contains a tab, and where the
    /// next word starts.
    fn analyze_tabs(&self, bytes: &[u8]) -> (usize, bool, Option<usize>) {
        let mut column = self.column;
        let mut has_tab = false;
        for (idx, &b) in bytes.iter().enumerate() {
            if !is_fmt_whitespace_byte(b) {
                return (column - self.column, has_tab, Some(idx));
            }
            has_tab |= b == b'\t';
            (column, _) = advance_indent(column, bytes, idx, self.opts.tabwidth);
        }
        (column - self.column, has_tab, None)
    }

    /// `column` is the input column at which `bytes` starts.
    fn new<'b>(opts: &'b FmtOptions, bytes: &'b [u8], column: usize) -> WordSplit<'b> {
        let start = bytes
            .iter()
            .position(|&b| !is_fmt_whitespace_byte(b))
            .unwrap_or(bytes.len());
        let trimmed = &bytes[start..];
        WordSplit {
            opts,
            bytes: trimmed,
            length: trimmed.len(),
            position: 0,
            column,
            prev_punct: false,
        }
    }

    fn is_punctuation_byte(b: u8) -> bool {
        matches!(b, b'!' | b'.' | b'?')
    }

    fn scan_word_end(&self, word_start: usize) -> (usize, usize, Option<u8>) {
        let mut word_nchars = 0;
        let mut idx = word_start;
        let mut last_ascii = None;
        while idx < self.length {
            let info = decode_char_info(self.bytes, idx);
            let is_whitespace = info.is_ascii && info.ch.is_some_and(is_fmt_whitespace);
            if is_whitespace && idx > word_start {
                break;
            }
            word_nchars += info.width;
            if info.is_ascii {
                last_ascii = info.ch.map(|c| c as u8);
            } else {
                last_ascii = None;
            }
            idx += info.consumed;
        }
        (idx, word_nchars, last_ascii)
    }
}

pub struct WordInfo<'a> {
    pub word: &'a [u8],
    pub word_start: usize,
    pub word_nchars: usize,
    /// input width of the whitespace before the word, with tabs expanded
    pub space_width: usize,
    /// whether that whitespace contains a tab
    pub space_has_tab: bool,
    pub sentence_start: bool,
    pub ends_punct: bool,
    pub new_line: bool,
}

// returns (&str, is_start_of_sentence)
impl<'a> Iterator for WordSplit<'a> {
    type Item = WordInfo<'a>;

    fn next(&mut self) -> Option<WordInfo<'a>> {
        if self.position >= self.length {
            return None;
        }

        let old_position = self.position;
        let new_line = old_position == 0;

        // find the start of the next word, and record if we find a tab character
        let (space_width, space_has_tab, word_start) =
            if let (w, t, Some(s)) = self.analyze_tabs(&self.bytes[old_position..]) {
                (w, t, s + old_position)
            } else {
                self.position = self.length;
                return None;
            };

        // find the beginning of the next whitespace
        // note that this preserves the invariant that self.position
        // points to whitespace character OR end of string
        let (next_position, word_nchars, last_ascii) = self.scan_word_end(word_start);
        self.position = next_position;
        self.column += space_width + word_nchars;

        let word_start_relative = word_start - old_position;
        // if the previous sentence was punctuation and this sentence has >2 whitespace or one tab, is a new sentence.
        let is_start_of_sentence = self.prev_punct && (space_has_tab || word_start_relative > 1);

        // now record whether this word ends in punctuation
        let ends_punct = last_ascii.is_some_and(WordSplit::is_punctuation_byte);
        self.prev_punct = ends_punct;

        let (word, word_start_relative, space_width, space_has_tab) = if self.opts.uniform {
            (&self.bytes[word_start..self.position], 0, 0, false)
        } else {
            (
                &self.bytes[old_position..self.position],
                word_start_relative,
                space_width,
                space_has_tab,
            )
        };

        Some(WordInfo {
            word,
            word_start: word_start_relative,
            word_nchars,
            space_width,
            space_has_tab,
            sentence_start: is_start_of_sentence,
            ends_punct,
            new_line,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    const TEST_READER_CAPACITY: usize = 64;

    struct NoNewlineReader {
        bytes_before_panic: usize,
        byte: u8,
    }

    impl Read for NoNewlineReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            assert!(
                self.bytes_before_panic > 0,
                "reader consumed more than the configured bound"
            );
            let count = buf.len().min(self.bytes_before_panic);
            buf[..count].fill(self.byte);
            self.bytes_before_panic -= count;
            Ok(count)
        }
    }

    fn test_options(split_only: bool) -> FmtOptions {
        FmtOptions {
            crown: false,
            tagged: false,
            mail: false,
            split_only,
            prefix: None,
            xprefix: false,
            anti_prefix: None,
            xanti_prefix: false,
            uniform: false,
            quick: false,
            width: 75,
            goal: 70,
            tabwidth: 8,
        }
    }

    fn bounded_no_newline_reader(byte: u8) -> FileOrStdReader {
        let source: Box<dyn Read> = Box::new(NoNewlineReader {
            // Any read beyond the limit panics, modeling a stream that has
            // produced exactly the limit and then remains open without data.
            bytes_before_panic: MAX_LINE_BYTES,
            byte,
        });
        BufReader::with_capacity(TEST_READER_CAPACITY, source)
    }

    #[test]
    fn read_limited_line_stops_without_newline_or_eof() {
        let options = test_options(true);
        let mut reader = bounded_no_newline_reader(0);
        let mut lines = FileLines::new(&options, &mut reader);

        let line = lines.read_limited_line().unwrap().unwrap();

        assert_eq!(line.bytes.len(), MAX_LINE_BYTES);
        assert!(line.bytes.iter().all(|&byte| byte == 0));
        assert!(line.hit_limit);
    }

    #[test]
    fn paragraph_stream_stops_without_newline_or_eof() {
        let options = test_options(false);
        let mut reader = bounded_no_newline_reader(0);
        let mut paragraphs = ParagraphStream::new(&options, &mut reader);

        let paragraph = paragraphs.next().unwrap().unwrap();

        assert_eq!(paragraph.lines.len(), 1);
        assert_eq!(paragraph.lines[0].line.len(), MAX_LINE_BYTES);
    }

    #[test]
    fn paragraph_stream_reports_error_after_bounded_line() {
        struct FailingReader;

        impl Read for FailingReader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("read failed"))
            }
        }

        let options = test_options(false);
        let input = io::repeat(b'a')
            .take(MAX_LINE_BYTES as u64)
            .chain(FailingReader);
        let source: Box<dyn Read> = Box::new(input);
        let mut reader = BufReader::with_capacity(TEST_READER_CAPACITY, source);
        let mut paragraphs = ParagraphStream::new(&options, &mut reader);

        let paragraph = paragraphs.next().unwrap().unwrap();
        assert_eq!(paragraph.lines[0].line.len(), MAX_LINE_BYTES);
        assert!(matches!(
            paragraphs.next(),
            Some(Err(ParagraphStreamError::IoError(error))) if error.kind() == io::ErrorKind::Other
        ));
    }

    #[test]
    fn paragraph_stream_preserves_whitespace_without_reading_past_limit() {
        for (prefix, anti_prefix) in [(Some("X"), None), (None, Some("X"))] {
            let mut options = test_options(false);
            options.prefix = prefix.map(|p| p.as_bytes().to_vec());
            options.anti_prefix = anti_prefix.map(str::to_owned);
            let mut reader = bounded_no_newline_reader(b' ');
            let mut paragraphs = ParagraphStream::new(&options, &mut reader);

            let Some(Err(ParagraphStreamError::NoFormatLine(line))) = paragraphs.next() else {
                panic!("expected an unformatted line");
            };

            assert_eq!(line.line, vec![b' '; MAX_LINE_BYTES]);
            assert!(!line.blank);
            assert!(!line.newline);
        }
    }

    #[test]
    fn file_lines_keeps_cr_at_limit() {
        let options = test_options(true);

        let mut input = vec![b'a'; MAX_LINE_BYTES - 1];
        input.extend_from_slice(b"\r\nb\n");
        let source: Box<dyn Read> = Box::new(io::Cursor::new(input));
        let mut reader = BufReader::with_capacity(TEST_READER_CAPACITY, source);
        let mut lines = FileLines::new(&options, &mut reader);

        let Some(Ok(Line::FormatLine(first))) = lines.next() else {
            panic!("expected the first formatted line");
        };
        assert_eq!(first.line.len(), MAX_LINE_BYTES);
        assert!(first.line.ends_with(b"\r"));
        assert!(first.hit_limit);
        let Some(Ok(Line::FormatLine(second))) = lines.next() else {
            panic!("expected the second formatted line");
        };
        assert_eq!(second.line, b"b");
        assert!(!second.hit_limit);
        assert!(lines.next().is_none());

        let mut input = vec![b'a'; MAX_LINE_BYTES];
        input.extend_from_slice(b"\r\nb\n");
        let source: Box<dyn Read> = Box::new(io::Cursor::new(input));
        let mut reader = BufReader::with_capacity(TEST_READER_CAPACITY, source);
        let mut lines = FileLines::new(&options, &mut reader);

        let Some(Ok(Line::FormatLine(first))) = lines.next() else {
            panic!("expected the first formatted line");
        };
        assert_eq!(first.line.len(), MAX_LINE_BYTES);
        assert!(first.hit_limit);
        let Some(Ok(Line::FormatLine(second))) = lines.next() else {
            panic!("expected the second formatted line");
        };
        assert_eq!(second.line, b"\r");
        assert!(!second.hit_limit);
        let Some(Ok(Line::FormatLine(third))) = lines.next() else {
            panic!("expected the third formatted line");
        };
        assert_eq!(third.line, b"b");
        assert!(!third.hit_limit);
        assert!(lines.next().is_none());
    }
}
