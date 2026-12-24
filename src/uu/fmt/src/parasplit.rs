// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) INFTY MULT PSKIP accum aftertab beforetab breakwords fmt's formatline linebreak linebreaking linebreaks linelen maxlength minlength nchars noformat noformatline ostream overlen parasplit plass pmatch poffset posn powf prefixindent punct signum slen sstart tabwidth tlen underlen winfo wlen wordlen wordsplits xanti xprefix

use std::io::BufRead;
use std::iter::Peekable;

use crate::FileOrStdReader;
use crate::FmtOptions;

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
    consumed: usize,
    width: usize,
}

fn decode_char_info(bytes: &[u8], start: usize) -> DecodedCharInfo {
    let (ch, consumed) = decode_char(bytes, start);
    DecodedCharInfo {
        consumed,
        width: ch.map_or(1, char_width),
    }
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

/// Count bytes, advancing tabs to the next tab stop.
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
}

impl FileLines<'_> {
    fn new<'b>(opts: &'b FmtOptions, reader: &'b mut FileOrStdReader) -> FileLines<'b> {
        FileLines { opts, reader }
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
    type Item = Result<Line, std::io::Error>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut buf = Vec::new();

        // Distinguish EOF from an actual read error.
        match self.reader.read_until(b'\n', &mut buf) {
            Ok(0) => return None,
            Ok(_) => {}
            Err(e) => return Some(Err(e)),
        }

        // Preserve newline information from main.
        let has_newline = buf.ends_with(b"\n");
        if has_newline {
            buf.pop();
        }

        let n = buf;

        // Empty or whitespace-only line.
        if n.iter().all(|&b| is_fmt_whitespace_byte(b)) {
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: Vec::new(),
                blank: true,
                newline: true,
            })));
        }

        let (pmatch, poffset) = self.match_prefix(&n[..]);

        // Lines without the requested prefix pass through.
        if !pmatch {
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: n,
                blank: false,
                newline: has_newline,
            })));
        }

        // Lines containing only a prefix and whitespace.
        if n[poffset + self.opts.prefix.as_ref().map_or(0, Vec::len)..]
            .iter()
            .all(|&b| is_fmt_whitespace_byte(b))
        {
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: n,
                blank: false,
                newline: true,
            })));
        }

        // Lines excluded by the anti-prefix pass through.
        if !self.match_anti_prefix(&n[..]) {
            return Some(Ok(Line::NoFormatLine(NoFormatLine {
                line: n,
                blank: false,
                newline: has_newline,
            })));
        }

        let prefix_end = poffset + self.opts.prefix.as_ref().map_or(0, Vec::len);

        let (indent_end, prefix_len, indent_len) = self.compute_indent(&n[..], prefix_end);

        Some(Ok(Line::FormatLine(FileLine {
            prefix_indent_len: indent_width(&n[..poffset], self.opts.tabwidth),
            line: n,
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
pub(crate) fn compress_indent(indent: &mut Vec<u8>, width: usize, tabwidth: usize) {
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
    pub lines: Vec<FileLine>,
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
    /// A tab enables output tab stops for the rest of the input. A long
    /// paragraph may start printing before we reach its first tab.
    pub tabs_before: bool,
    pub tabs_after: bool,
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

pub enum ParagraphStreamError {
    /// A line that should be passed through unformatted
    NoFormatLine(NoFormatLine),
    /// An IO error encountered while reading
    IoError(std::io::Error),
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
        let tabs_before = self.saw_tab;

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

            self.saw_tab |= fl.line[fl.indent_end..].contains(&b'\t');
            p_lines.push(fl);
        }

        // Allow another mail header only after a mail header paragraph.
        self.next_mail = in_mail;

        Some(Ok(Paragraph {
            lines: p_lines,
            init_str,
            init_len,
            indent_str,
            indent_len,
            mail_header: in_mail,
            tabs_before: tabs_before && !in_mail,
            tabs_after: self.saw_tab && !in_mail,
        }))
    }
}

/// Measure each gap once, so wrapping and output agree even after reflow.
pub fn split_words<'a>(
    lines: &'a [FileLine],
    opts: &'a FmtOptions,
    mail_header: bool,
) -> Vec<WordInfo<'a>> {
    if mail_header {
        return lines
            .iter()
            .flat_map(|line| line.line.split(|b| is_fmt_whitespace_byte(*b)))
            .filter(|text| !text.is_empty())
            .map(|text| WordInfo {
                text,
                space_width: 1,
                space_has_tab: false,
                tab_after: false,
                sentence_start: false,
                ends_punct: false,
            })
            .collect();
    }

    let mut words = Vec::new();
    let mut prev_punct = false;
    for line in lines {
        let (indent, mut bytes) = line.line.split_at(line.indent_end);
        let mut column = line.indent_len;
        let mut new_line = true;
        let mut gap = 0;
        let mut space_has_tab = indent.contains(&b'\t');
        while !bytes.is_empty() {
            // Both the goal and the lookahead limit count bytes. Only ASCII
            // whitespace ends a word. Keep an initial CR, VT or FF with it.
            let end = bytes[1..]
                .iter()
                .position(|b| matches!(b, b' ' | b'\t'..=b'\r'))
                .map_or(bytes.len(), |offset| offset + 1);
            let (text, rest) = bytes.split_at(end);
            let sentence_start = prev_punct && (new_line || gap > 1);
            let space_width = if opts.uniform || new_line {
                if sentence_start { 2 } else { 1 }
            } else {
                gap
            };

            // Measure the following gap at its original input column.
            column += text.len();
            let gap_start = column;
            let mut tab_after = false;
            bytes = rest;
            while let Some((&b, rest)) = bytes.split_first() {
                if !is_fmt_whitespace_byte(b) {
                    break;
                }
                tab_after |= b == b'\t';
                (column, _) = advance_indent(column, bytes, 0, opts.tabwidth);
                bytes = rest;
            }
            prev_punct = ends_punct(text);
            words.push(WordInfo {
                text,
                space_width,
                space_has_tab,
                tab_after,
                sentence_start,
                ends_punct: prev_punct,
            });
            gap = column - gap_start;
            space_has_tab = tab_after;
            new_line = false;
        }
    }
    words
}

// Skip closing quotes and brackets after sentence punctuation.
// GNU also skips trailing NULs, but a lone NUL ends a sentence.
fn ends_punct(text: &[u8]) -> bool {
    let last = text
        .iter()
        .rfind(|&&b| !matches!(b, b'\0' | b')' | b']' | b'"' | b'\''))
        .unwrap_or(&text[0]);
    matches!(last, b'\0' | b'!' | b'.' | b'?')
}

pub struct WordInfo<'a> {
    pub text: &'a [u8],
    /// Gap to use if this word stays on the preceding line.
    pub space_width: usize,
    pub space_has_tab: bool,
    /// A tab following this word on the same input line.
    pub tab_after: bool,
    pub sentence_start: bool,
    pub ends_punct: bool,
}
