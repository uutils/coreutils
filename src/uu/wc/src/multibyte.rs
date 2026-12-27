// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore big5 eucjp euckr gb18030

use std::cmp::max;
use std::io::{self, ErrorKind, Read};

use uucore::hardware::SimdPolicy;
use uucore::i18n::charmap::Encoding;

use crate::{Settings, wc_simd_allowed, word_count::WordCount};

const BUF_SIZE: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharClass {
    /// A complete valid multibyte character of the given byte length (`1..=4`).
    Valid(usize),
    /// A valid prefix of a multibyte character that needs more bytes.
    Incomplete,
    /// `bytes[0]` cannot start a valid character in this encoding.
    Invalid,
}

#[inline]
fn classify(encoding: Encoding, bytes: &[u8]) -> CharClass {
    debug_assert!(!bytes.is_empty());
    if bytes[0] <= 0x7F {
        return CharClass::Valid(1);
    }
    match encoding {
        Encoding::Gb18030 => classify_gb18030(bytes),
        Encoding::EucJp => classify_euc_jp(bytes),
        Encoding::EucKr => classify_euc_kr(bytes),
        Encoding::Big5 => classify_big5(bytes),
        Encoding::SingleByte | Encoding::Utf8 => {
            unreachable!("multibyte counter is only used for non-UTF-8 multibyte encodings")
        }
    }
}

// GB18030:
// - 2-byte: [81-FE][40-7E, 80-FE]
// - 4-byte: [81-FE][30-39][81-FE][30-39] within:
//   - BMP range:           [81 30 81 30]..=[84 31 A4 39]
//   - Supplementary range: [90 30 81 30]..=[E3 32 9A 35]
fn classify_gb18030(bytes: &[u8]) -> CharClass {
    let b0 = bytes[0];
    if !(0x81..=0xFE).contains(&b0) {
        return CharClass::Invalid;
    }
    let Some(&b1) = bytes.get(1) else {
        return CharClass::Incomplete;
    };
    if (0x40..=0x7E).contains(&b1) || (0x80..=0xFE).contains(&b1) {
        return CharClass::Valid(2);
    }
    if !(0x30..=0x39).contains(&b1) {
        return CharClass::Invalid;
    }
    if !((0x81..=0x84).contains(&b0) || (0x90..=0xE3).contains(&b0)) {
        return CharClass::Invalid;
    }
    let Some(&b2) = bytes.get(2) else {
        return CharClass::Incomplete;
    };
    if !(0x81..=0xFE).contains(&b2) {
        return CharClass::Invalid;
    }
    let Some(&b3) = bytes.get(3) else {
        return CharClass::Incomplete;
    };
    if !(0x30..=0x39).contains(&b3) {
        return CharClass::Invalid;
    }
    let seq = [b0, b1, b2, b3];
    if ([0x81, 0x30, 0x81, 0x30]..=[0x84, 0x31, 0xA4, 0x39]).contains(&seq)
        || ([0x90, 0x30, 0x81, 0x30]..=[0xE3, 0x32, 0x9A, 0x35]).contains(&seq)
    {
        CharClass::Valid(4)
    } else {
        CharClass::Invalid
    }
}

// EUC-JP:
// - 2-byte SS2: [8E][A1-DF]
// - 3-byte SS3: [8F][A1-FE][A1-FE]
// - 2-byte CS1: [A1-FE][A1-FE]
fn classify_euc_jp(bytes: &[u8]) -> CharClass {
    match bytes[0] {
        0x8E => match bytes.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xDF) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        },
        0x8F => match bytes.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xFE) => match bytes.get(2) {
                None => CharClass::Incomplete,
                Some(0xA1..=0xFE) => CharClass::Valid(3),
                Some(_) => CharClass::Invalid,
            },
            Some(_) => CharClass::Invalid,
        },
        0xA1..=0xFE => match bytes.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xFE) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        },
        _ => CharClass::Invalid,
    }
}

// EUC-KR: 2-byte [A1-FE][A1-FE]
fn classify_euc_kr(bytes: &[u8]) -> CharClass {
    if (0xA1..=0xFE).contains(&bytes[0]) {
        match bytes.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xFE) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        }
    } else {
        CharClass::Invalid
    }
}

// Big5: 2-byte [81-FE][40-7E, A1-FE]
fn classify_big5(bytes: &[u8]) -> CharClass {
    if (0x81..=0xFE).contains(&bytes[0]) {
        match bytes.get(1) {
            None => CharClass::Incomplete,
            Some(&b1) if (0x40..=0x7E).contains(&b1) || (0xA1..=0xFE).contains(&b1) => {
                CharClass::Valid(2)
            }
            Some(_) => CharClass::Invalid,
        }
    } else {
        CharClass::Invalid
    }
}

#[inline]
fn is_multibyte_whitespace(encoding: Encoding, seq: &[u8]) -> bool {
    match encoding {
        Encoding::Gb18030 | Encoding::EucJp | Encoding::EucKr => seq == [0xA1, 0xA1],
        Encoding::Big5 => seq == [0xA1, 0x40],
        Encoding::SingleByte | Encoding::Utf8 => false,
    }
}

fn flush_pending_chars(encoding: Encoding, pending: &[u8], total: &mut WordCount) {
    let mut pos = 0;
    while pos < pending.len() {
        match classify(encoding, &pending[pos..]) {
            CharClass::Valid(char_len) => {
                total.chars += 1;
                pos += char_len;
            }
            CharClass::Invalid | CharClass::Incomplete => {
                pos += 1;
            }
        }
    }
}

/// Counts bytes, characters, and/or lines from a reader using a non-UTF-8
/// multibyte locale encoding (`Gb18030`, `EucJp`, `EucKr`, or `Big5`),
/// preserving incomplete character prefixes across `read()` boundaries.
pub(crate) fn count_bytes_chars_and_lines_multibyte<
    R: Read,
    const COUNT_BYTES: bool,
    const COUNT_LINES: bool,
>(
    handle: &mut R,
    encoding: Encoding,
) -> (WordCount, Option<io::Error>) {
    let mut total = WordCount::default();
    let mut buf = vec![0_u8; BUF_SIZE];
    let mut pending = 0;
    let simd_allowed = wc_simd_allowed(SimdPolicy::detect());

    loop {
        match handle.read(&mut buf[pending..]) {
            Ok(0) => {
                flush_pending_chars(encoding, &buf[..pending], &mut total);
                return (total, None);
            }
            Ok(n) => {
                if COUNT_BYTES {
                    total.bytes += n;
                }
                if COUNT_LINES {
                    let fresh = &buf[pending..pending + n];
                    total.lines += if simd_allowed {
                        bytecount::count(fresh, b'\n')
                    } else {
                        bytecount::naive_count(fresh, b'\n')
                    };
                }
                if pending == 0 && buf[..n].is_ascii() {
                    total.chars += n;
                    continue;
                }

                let len = pending + n;
                let mut pos = 0;
                while pos < len {
                    if buf[pos] <= 0x7F {
                        total.chars += 1;
                        pos += 1;
                        continue;
                    }
                    match classify(encoding, &buf[pos..len]) {
                        CharClass::Valid(char_len) => {
                            total.chars += 1;
                            pos += char_len;
                        }
                        CharClass::Invalid => {
                            pos += 1;
                        }
                        CharClass::Incomplete => break,
                    }
                }
                pending = len - pos;
                if pending > 0 {
                    buf.copy_within(pos..len, 0);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => (),
            Err(e) => {
                flush_pending_chars(encoding, &buf[..pending], &mut total);
                return (total, Some(e));
            }
        }
    }
}

#[derive(Default)]
struct MultibyteState {
    total: WordCount,
    in_word: bool,
    current_len: usize,
}

impl MultibyteState {
    fn process_slice(
        &mut self,
        slice: &[u8],
        eof: bool,
        settings: &Settings,
        is_posixly_correct: bool,
    ) -> usize {
        let encoding = settings.encoding;
        let mut pos = 0;
        while pos < slice.len() {
            let b0 = slice[pos];
            if b0 <= 0x7F {
                if settings.show_words {
                    let is_space = matches!(b0, b'\t'..=b'\r' | b' ');
                    if is_space {
                        self.in_word = false;
                    } else if !self.in_word {
                        self.in_word = true;
                        self.total.words += 1;
                    }
                }
                if settings.show_max_line_length {
                    match b0 {
                        b'\n' | b'\r' | b'\x0c' => {
                            self.total.max_line_length =
                                max(self.current_len, self.total.max_line_length);
                            self.current_len = 0;
                        }
                        b'\t' => {
                            self.current_len -= self.current_len % 8;
                            self.current_len += 8;
                        }
                        0x20..=0x7E => {
                            self.current_len += 1;
                        }
                        _ => {}
                    }
                }
                if settings.show_lines && b0 == b'\n' {
                    self.total.lines += 1;
                }
                if settings.show_chars {
                    self.total.chars += 1;
                }
                pos += 1;
                continue;
            }

            match classify(encoding, &slice[pos..]) {
                CharClass::Valid(char_len) => {
                    if settings.show_words {
                        let is_space = !is_posixly_correct
                            && is_multibyte_whitespace(encoding, &slice[pos..pos + char_len]);
                        if is_space {
                            self.in_word = false;
                        } else if !self.in_word {
                            self.in_word = true;
                            self.total.words += 1;
                        }
                    }
                    if settings.show_max_line_length {
                        self.current_len += 1;
                    }
                    if settings.show_chars {
                        self.total.chars += 1;
                    }
                    pos += char_len;
                }
                CharClass::Incomplete if !eof => break,
                CharClass::Invalid | CharClass::Incomplete => {
                    if settings.show_words && !self.in_word {
                        self.in_word = true;
                        self.total.words += 1;
                    }
                    pos += 1;
                }
            }
        }
        self.total.max_line_length = max(self.current_len, self.total.max_line_length);
        pos
    }
}

/// Counts lines, words, characters, bytes, and/or max line length for a
/// non-UTF-8 multibyte locale encoding.
pub(crate) fn count_multibyte<R: Read>(
    handle: &mut R,
    settings: &Settings,
    is_posixly_correct: bool,
) -> (WordCount, Option<io::Error>) {
    let mut state = MultibyteState::default();
    let mut buf = vec![0_u8; BUF_SIZE];
    let mut pending = 0;

    loop {
        match handle.read(&mut buf[pending..]) {
            Ok(0) => {
                state.process_slice(&buf[..pending], true, settings, is_posixly_correct);
                return (state.total, None);
            }
            Ok(n) => {
                state.total.bytes += n;
                let len = pending + n;
                let consumed =
                    state.process_slice(&buf[..len], false, settings, is_posixly_correct);
                pending = len - consumed;
                if pending > 0 {
                    buf.copy_within(consumed..len, 0);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => (),
            Err(e) => {
                state.process_slice(&buf[..pending], true, settings, is_posixly_correct);
                return (state.total, Some(e));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ChunkedReader<'a> {
        data: &'a [u8],
        pos: usize,
        chunks: &'a [usize],
        chunk_idx: usize,
        fail_at_eof: bool,
    }

    impl<'a> ChunkedReader<'a> {
        fn new(data: &'a [u8], chunks: &'a [usize]) -> Self {
            Self {
                data,
                pos: 0,
                chunks,
                chunk_idx: 0,
                fail_at_eof: false,
            }
        }
    }

    impl Read for ChunkedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.pos >= self.data.len() {
                return if self.fail_at_eof {
                    Err(io::Error::other("simulated read error"))
                } else {
                    Ok(0)
                };
            }
            let max_chunk = self
                .chunks
                .get(self.chunk_idx)
                .copied()
                .unwrap_or(self.data.len() - self.pos);
            self.chunk_idx += 1;
            let n = (self.data.len() - self.pos).min(max_chunk).min(buf.len());
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    #[test]
    fn gb18030_four_byte_char_across_all_splits() {
        let input = b"\x81\x30\x81\x30";
        for chunks in [
            &[4][..],
            &[1, 3][..],
            &[2, 2][..],
            &[3, 1][..],
            &[1, 1, 1, 1][..],
            &[1, 2, 1][..],
        ] {
            let mut reader = ChunkedReader::new(input, chunks);
            let (wc, err) = count_bytes_chars_and_lines_multibyte::<_, true, true>(
                &mut reader,
                Encoding::Gb18030,
            );
            assert!(err.is_none());
            assert_eq!(wc.chars, 1, "chunks={chunks:?}");
            assert_eq!(wc.bytes, 4, "chunks={chunks:?}");
            assert_eq!(wc.lines, 0, "chunks={chunks:?}");
        }
    }

    #[test]
    fn gb18030_valid_and_invalid_ranges() {
        let cases: &[(&[u8], usize)] = &[
            (b"\xb0\xa1", 1),         // valid 2-byte
            (b"\x81\x40", 1),         // valid 2-byte low trail
            (b"\xfe\xfe", 1),         // valid 2-byte max
            (b"\x81\x30\x81\x30", 1), // min 4-byte (U+0080)
            (b"\x84\x31\xa4\x39", 1), // max 4-byte BMP (U+FFFF)
            (b"\x84\x31\xa5\x30", 2), // unassigned 4-byte gap -> '1', '0'
            (b"\x90\x30\x81\x30", 1), // min supplementary (U+10000)
            (b"\xe3\x32\x9a\x35", 1), // max supplementary (U+10FFFF)
            (b"\xe3\x32\x9a\x36", 2), // above U+10FFFF -> '2', '6'
            (b"\xfe\x39\xfe\x39", 2), // invalid 4-byte lead -> '9', '9'
            (b"\x80", 0),             // invalid single byte
            (b"\xff", 0),             // invalid single byte
            (b"\x81", 0),             // incomplete 1 byte at EOF
            (b"\x81\x30", 1),         // incomplete at EOF -> reject 0x81, count '0'
            (b"\x81\x30\x81", 1),     // incomplete at EOF -> reject 0x81, count '0', reject 0x81
            (b"\x81\x30\x81\x40", 2), // invalid 4-byte -> reject 0x81, count '0', valid 2-byte
            (b"\x81\x7f", 1),         // invalid 2-byte -> reject 0x81, count DEL
            (b"a\xb0\xa1\x81\x30\x81\x30\n", 4),
        ];

        for &(input, expected_chars) in cases {
            for split_one_by_one in [false, true] {
                let chunks: Vec<usize> = if split_one_by_one {
                    vec![1; input.len()]
                } else {
                    vec![input.len()]
                };
                let mut reader = ChunkedReader::new(input, &chunks);
                let (wc, err) = count_bytes_chars_and_lines_multibyte::<_, true, true>(
                    &mut reader,
                    Encoding::Gb18030,
                );
                assert!(err.is_none());
                assert_eq!(
                    wc.chars, expected_chars,
                    "input={input:02x?} one_by_one={split_one_by_one}"
                );
                assert_eq!(wc.bytes, input.len());
            }
        }
    }

    #[test]
    fn euc_jp_euc_kr_big5_across_single_byte_reads() {
        let cases: &[(Encoding, &[u8], usize)] = &[
            (Encoding::EucJp, b"\xa4\xa2\x8e\xa1\x8f\xb0\xa1", 3),
            (Encoding::EucJp, b"\x8f\xb0", 0),
            (Encoding::EucJp, b"\x8f\xb0 ", 1),
            (Encoding::EucKr, b"\xb0\xa1\xb0", 1),
            (Encoding::Big5, b"\xa4\x40\xa4\xa1\xa4", 2),
        ];

        for &(encoding, input, expected_chars) in cases {
            let chunks = vec![1; input.len()];
            let mut reader = ChunkedReader::new(input, &chunks);
            let (wc, err) =
                count_bytes_chars_and_lines_multibyte::<_, true, false>(&mut reader, encoding);
            assert!(err.is_none());
            assert_eq!(wc.chars, expected_chars, "encoding={encoding:?}");
            assert_eq!(wc.bytes, input.len());
        }
    }

    #[test]
    fn gb18030_flushes_pending_bytes_on_io_error() {
        let mut reader = ChunkedReader::new(b"\x81\x30", &[1, 1]);
        reader.fail_at_eof = true;
        let (wc, err) =
            count_bytes_chars_and_lines_multibyte::<_, true, false>(&mut reader, Encoding::Gb18030);
        assert!(err.is_some());
        assert_eq!(wc.bytes, 2);
        assert_eq!(wc.chars, 1);
    }

    #[test]
    fn gb18030_words_and_chars_split_reads() {
        let settings = Settings {
            show_bytes: true,
            show_chars: true,
            encoding: Encoding::Gb18030,
            show_lines: true,
            show_words: true,
            show_max_line_length: false,
            ..Settings::default()
        };
        let input = b"a\xa1\xa1\x81\x30\x81\x30\n";
        let chunks = vec![1; input.len()];
        let mut reader = ChunkedReader::new(input, &chunks);
        let (wc, err) = count_multibyte(&mut reader, &settings, false);
        assert!(err.is_none());
        assert_eq!(wc.lines, 1);
        assert_eq!(wc.words, 2);
        assert_eq!(wc.chars, 4);
        assert_eq!(wc.bytes, input.len());

        // Under POSIXLY_CORRECT, ideographic space does not split words.
        let mut reader = ChunkedReader::new(input, &chunks);
        let (wc_posix, err) = count_multibyte(&mut reader, &settings, true);
        assert!(err.is_none());
        assert_eq!(wc_posix.words, 1);
        assert_eq!(wc_posix.chars, 4);
    }
}
