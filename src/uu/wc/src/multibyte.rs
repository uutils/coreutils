// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore big5 eucjp euckr gb18030

use std::cmp::max;
use std::io::{self, ErrorKind, Read};

use unicode_width::UnicodeWidthChar;
use uucore::hardware::SimdPolicy;
use uucore::i18n::charmap::{CharClass, Encoding};

use crate::{Settings, wc_simd_allowed, word_count::WordCount};

const BUF_SIZE: usize = 64 * 1024;

// Contiguous `(linear_pointer, unicode_scalar)` range starts for 4-byte
// GB18030 BMP sequences (`[81 30 81 30]..=[84 31 A4 39]`).
const GB18030_BMP_RANGES: &[(u16, u16)] = &[
    (0, 0x0080),
    (36, 0x00A5),
    (38, 0x00A9),
    (45, 0x00B2),
    (50, 0x00B8),
    (81, 0x00D8),
    (89, 0x00E2),
    (95, 0x00EB),
    (96, 0x00EE),
    (100, 0x00F4),
    (103, 0x00F8),
    (104, 0x00FB),
    (105, 0x00FD),
    (109, 0x0102),
    (126, 0x0114),
    (133, 0x011C),
    (148, 0x012C),
    (172, 0x0145),
    (175, 0x0149),
    (179, 0x014E),
    (208, 0x016C),
    (306, 0x01CF),
    (307, 0x01D1),
    (308, 0x01D3),
    (309, 0x01D5),
    (310, 0x01D7),
    (311, 0x01D9),
    (312, 0x01DB),
    (313, 0x01DD),
    (341, 0x01FA),
    (428, 0x0252),
    (443, 0x0262),
    (544, 0x02C8),
    (545, 0x02CC),
    (558, 0x02DA),
    (741, 0x03A2),
    (742, 0x03AA),
    (749, 0x03C2),
    (750, 0x03CA),
    (805, 0x0402),
    (819, 0x0450),
    (820, 0x0452),
    (7922, 0x2011),
    (7924, 0x2017),
    (7925, 0x201A),
    (7927, 0x201E),
    (7934, 0x2027),
    (7943, 0x2031),
    (7944, 0x2034),
    (7945, 0x2036),
    (7950, 0x203C),
    (8062, 0x20AD),
    (8148, 0x2104),
    (8149, 0x2106),
    (8152, 0x210A),
    (8164, 0x2117),
    (8174, 0x2122),
    (8236, 0x216C),
    (8240, 0x217A),
    (8262, 0x2194),
    (8264, 0x219A),
    (8374, 0x2209),
    (8380, 0x2210),
    (8381, 0x2212),
    (8384, 0x2216),
    (8388, 0x221B),
    (8390, 0x2221),
    (8392, 0x2224),
    (8393, 0x2226),
    (8394, 0x222C),
    (8396, 0x222F),
    (8401, 0x2238),
    (8406, 0x223E),
    (8416, 0x2249),
    (8419, 0x224D),
    (8424, 0x2253),
    (8437, 0x2262),
    (8439, 0x2268),
    (8445, 0x2270),
    (8482, 0x2296),
    (8485, 0x229A),
    (8496, 0x22A6),
    (8521, 0x22C0),
    (8603, 0x2313),
    (8936, 0x246A),
    (8946, 0x249C),
    (9046, 0x254C),
    (9050, 0x2574),
    (9063, 0x2590),
    (9066, 0x2596),
    (9076, 0x25A2),
    (9092, 0x25B4),
    (9100, 0x25BE),
    (9108, 0x25C8),
    (9111, 0x25CC),
    (9113, 0x25D0),
    (9131, 0x25E6),
    (9162, 0x2607),
    (9164, 0x260A),
    (9218, 0x2641),
    (9219, 0x2643),
    (11329, 0x2E82),
    (11331, 0x2E85),
    (11334, 0x2E89),
    (11336, 0x2E8D),
    (11346, 0x2E98),
    (11361, 0x2EA8),
    (11363, 0x2EAB),
    (11366, 0x2EAF),
    (11370, 0x2EB4),
    (11372, 0x2EB8),
    (11375, 0x2EBC),
    (11389, 0x2ECB),
    (11682, 0x2FFC),
    (11686, 0x3004),
    (11687, 0x3018),
    (11692, 0x301F),
    (11694, 0x302A),
    (11714, 0x303F),
    (11716, 0x3094),
    (11723, 0x309F),
    (11725, 0x30F7),
    (11730, 0x30FF),
    (11736, 0x312A),
    (11982, 0x322A),
    (11989, 0x3232),
    (12102, 0x32A4),
    (12336, 0x3390),
    (12348, 0x339F),
    (12350, 0x33A2),
    (12384, 0x33C5),
    (12393, 0x33CF),
    (12395, 0x33D3),
    (12397, 0x33D6),
    (12510, 0x3448),
    (12553, 0x3474),
    (12851, 0x359F),
    (12962, 0x360F),
    (12973, 0x361B),
    (13738, 0x3919),
    (13823, 0x396F),
    (13919, 0x39D1),
    (13933, 0x39E0),
    (14080, 0x3A74),
    (14298, 0x3B4F),
    (14585, 0x3C6F),
    (14698, 0x3CE1),
    (15583, 0x4057),
    (15847, 0x4160),
    (16318, 0x4338),
    (16434, 0x43AD),
    (16438, 0x43B2),
    (16481, 0x43DE),
    (16729, 0x44D7),
    (17102, 0x464D),
    (17122, 0x4662),
    (17315, 0x4724),
    (17320, 0x472A),
    (17402, 0x477D),
    (17418, 0x478E),
    (17859, 0x4948),
    (17909, 0x497B),
    (17911, 0x497E),
    (17915, 0x4984),
    (17916, 0x4987),
    (17936, 0x499C),
    (17939, 0x49A0),
    (17961, 0x49B8),
    (18664, 0x4C78),
    (18703, 0x4CA4),
    (18814, 0x4D1A),
    (18962, 0x4DAF),
    (19043, 0x9FA6),
    (33469, 0xE76C),
    (33470, 0xE7C8),
    (33471, 0xE7E7),
    (33484, 0xE815),
    (33485, 0xE819),
    (33490, 0xE81F),
    (33497, 0xE827),
    (33501, 0xE82D),
    (33505, 0xE833),
    (33513, 0xE83C),
    (33520, 0xE844),
    (33536, 0xE856),
    (33550, 0xE865),
    (37845, 0xF92D),
    (37921, 0xF97A),
    (37948, 0xF996),
    (38029, 0xF9E8),
    (38038, 0xF9F2),
    (38064, 0xFA10),
    (38065, 0xFA12),
    (38066, 0xFA15),
    (38069, 0xFA19),
    (38075, 0xFA22),
    (38076, 0xFA25),
    (38078, 0xFA2A),
    (39108, 0xFE32),
    (39109, 0xFE45),
    (39113, 0xFE53),
    (39114, 0xFE58),
    (39115, 0xFE67),
    (39116, 0xFE6C),
    (39265, 0xFF5F),
    (39394, 0xFFE6),
];

fn decode_gb18030_4byte(seq: &[u8]) -> Option<char> {
    if seq.len() != 4 {
        return None;
    }
    let [b0, b1, b2, b3] = [seq[0], seq[1], seq[2], seq[3]];
    if b0 >= 0x90 {
        let linear = (u32::from(b0 - 0x90) * 10 + u32::from(b1 - 0x30)) * 1260
            + u32::from(b2 - 0x81) * 10
            + u32::from(b3 - 0x30);
        return char::from_u32(0x10000 + linear);
    }
    let ptr = (u16::from(b0 - 0x81) * 10 + u16::from(b1 - 0x30)) * 1260
        + u16::from(b2 - 0x81) * 10
        + u16::from(b3 - 0x30);
    let idx = GB18030_BMP_RANGES
        .partition_point(|&(start_ptr, _)| start_ptr <= ptr)
        .checked_sub(1)?;
    let (start_ptr, start_cp) = GB18030_BMP_RANGES[idx];
    char::from_u32(u32::from(start_cp) + u32::from(ptr - start_ptr))
}

#[inline]
fn is_multibyte_whitespace(encoding: Encoding, seq: &[u8]) -> bool {
    match encoding {
        Encoding::Gb18030 => {
            if seq.len() == 4 {
                decode_gb18030_4byte(seq).is_some_and(|ch| ch.is_whitespace() || ch == '\u{2060}')
            } else {
                seq == [0xA1, 0xA1]
            }
        }
        Encoding::EucJp | Encoding::EucKr => seq == [0xA1, 0xA1],
        Encoding::Big5 => seq == [0xA1, 0x40],
        Encoding::SingleByte | Encoding::Utf8 => false,
    }
}

#[inline]
fn multibyte_display_width(encoding: Encoding, seq: &[u8]) -> usize {
    match encoding {
        Encoding::Gb18030 => {
            if seq.len() == 4 {
                decode_gb18030_4byte(seq)
                    .and_then(UnicodeWidthChar::width_cjk)
                    .unwrap_or(0)
            } else {
                2
            }
        }
        // EUC-JP SS2 (0x8E) encodes half-width katakana (width 1);
        // CS1 2-byte and SS3 3-byte characters are full-width (width 2).
        Encoding::EucJp => {
            if seq[0] == 0x8E {
                1
            } else {
                2
            }
        }
        Encoding::EucKr | Encoding::Big5 => 2,
        Encoding::SingleByte | Encoding::Utf8 => 1,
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

            match encoding.classify(&slice[pos..]) {
                CharClass::Valid(char_len) => {
                    let seq = &slice[pos..pos + char_len];
                    if settings.show_words {
                        let is_space =
                            !is_posixly_correct && is_multibyte_whitespace(encoding, seq);
                        if is_space {
                            self.in_word = false;
                        } else if !self.in_word {
                            self.in_word = true;
                            self.total.words += 1;
                        }
                    }
                    if settings.show_max_line_length {
                        self.current_len += multibyte_display_width(encoding, seq);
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
        if settings.show_max_line_length {
            self.total.max_line_length = max(self.current_len, self.total.max_line_length);
        }
        pos
    }
}

/// Counts lines, words, characters, bytes, and/or max line length for a
/// non-UTF-8 multibyte locale encoding (`Gb18030`, `EucJp`, `EucKr`, or
/// `Big5`), preserving incomplete character prefixes across `read()`
/// boundaries.
pub(crate) fn count_multibyte<R: Read>(
    handle: &mut R,
    settings: &Settings,
    is_posixly_correct: bool,
) -> (WordCount, Option<io::Error>) {
    let mut state = MultibyteState::default();
    let mut buf = vec![0_u8; BUF_SIZE];
    let mut pending = 0;
    let fast_ascii = !settings.show_words && !settings.show_max_line_length;
    let simd_allowed = fast_ascii && settings.show_lines && wc_simd_allowed(SimdPolicy::detect());

    loop {
        match handle.read(&mut buf[pending..]) {
            Ok(0) => {
                state.process_slice(&buf[..pending], true, settings, is_posixly_correct);
                return (state.total, None);
            }
            Ok(n) => {
                state.total.bytes += n;
                if fast_ascii && pending == 0 && buf[..n].is_ascii() {
                    if settings.show_lines {
                        state.total.lines += if simd_allowed {
                            bytecount::count(&buf[..n], b'\n')
                        } else {
                            bytecount::naive_count(&buf[..n], b'\n')
                        };
                    }
                    if settings.show_chars {
                        state.total.chars += n;
                    }
                    continue;
                }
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

    fn settings_for(encoding: Encoding) -> Settings<'static> {
        Settings {
            show_bytes: true,
            show_chars: true,
            encoding,
            show_lines: true,
            show_words: false,
            show_max_line_length: false,
            ..Settings::default()
        }
    }

    #[test]
    fn gb18030_four_byte_char_across_all_splits() {
        let input = b"\x81\x30\x81\x30";
        let settings = settings_for(Encoding::Gb18030);
        for chunks in [
            &[4][..],
            &[1, 3][..],
            &[2, 2][..],
            &[3, 1][..],
            &[1, 1, 1, 1][..],
            &[1, 2, 1][..],
        ] {
            let mut reader = ChunkedReader::new(input, chunks);
            let (wc, err) = count_multibyte(&mut reader, &settings, false);
            assert!(err.is_none());
            assert_eq!(wc.chars, 1, "chunks={chunks:?}");
            assert_eq!(wc.bytes, 4, "chunks={chunks:?}");
            assert_eq!(wc.lines, 0, "chunks={chunks:?}");
        }
    }

    #[test]
    fn gb18030_valid_and_invalid_ranges() {
        let settings = settings_for(Encoding::Gb18030);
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
                let (wc, err) = count_multibyte(&mut reader, &settings, false);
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
            let settings = settings_for(encoding);
            let (wc, err) = count_multibyte(&mut reader, &settings, false);
            assert!(err.is_none());
            assert_eq!(wc.chars, expected_chars, "encoding={encoding:?}");
            assert_eq!(wc.bytes, input.len());
        }
    }

    #[test]
    fn gb18030_flushes_pending_bytes_on_io_error() {
        let mut reader = ChunkedReader::new(b"\x81\x30", &[1, 1]);
        reader.fail_at_eof = true;
        let settings = settings_for(Encoding::Gb18030);
        let (wc, err) = count_multibyte(&mut reader, &settings, false);
        assert!(err.is_some());
        assert_eq!(wc.bytes, 2);
        assert_eq!(wc.chars, 1);
    }

    #[test]
    fn gb18030_words_and_unicode_spaces_split_reads() {
        let settings = Settings {
            show_words: true,
            show_max_line_length: true,
            ..settings_for(Encoding::Gb18030)
        };
        // 'a' + U+3000 (a1 a1) + U+2003 (81 36 a3 39) + U+0080 (81 30 81 30) + '\n'
        let input = b"a\xa1\xa1\x81\x36\xa3\x39\x81\x30\x81\x30\n";
        let chunks = vec![1; input.len()];
        let mut reader = ChunkedReader::new(input, &chunks);
        let (wc, err) = count_multibyte(&mut reader, &settings, false);
        assert!(err.is_none());
        assert_eq!(wc.lines, 1);
        assert_eq!(wc.words, 2);
        assert_eq!(wc.chars, 5);
        assert_eq!(wc.bytes, input.len());
        // 'a' (1) + U+3000 (2) + U+2003 (1) + U+0080 (0) = 4
        assert_eq!(wc.max_line_length, 4);

        // U+2003 EM SPACE alone splits words in GB18030, but not under POSIXLY_CORRECT.
        let em_space = b"a\x81\x36\xa3\x39b";
        let mut reader = ChunkedReader::new(em_space, &[1; 6]);
        let (wc, err) = count_multibyte(&mut reader, &settings, false);
        assert!(err.is_none());
        assert_eq!(wc.words, 2);
        assert_eq!(wc.chars, 3);
        assert_eq!(wc.max_line_length, 3);

        let mut reader = ChunkedReader::new(em_space, &[1; 6]);
        let (wc_posix, err) = count_multibyte(&mut reader, &settings, true);
        assert!(err.is_none());
        assert_eq!(wc_posix.words, 1);
    }

    #[test]
    fn multibyte_max_line_length_widths() {
        let cases: &[(Encoding, &[u8], usize)] = &[
            (Encoding::Gb18030, b"\xb0\xa1", 2),         // CJK 2-byte
            (Encoding::Gb18030, b"\x81\x39\xee\x39", 2), // U+3400 CJK Ext A
            (Encoding::Gb18030, b"\x95\x32\x82\x36", 2), // U+20000 CJK Ext B
            (Encoding::Gb18030, b"\x81\x36\xa3\x39", 1), // U+2003 EM SPACE
            (Encoding::Gb18030, b"\x81\x30\x81\x30", 0), // U+0080 C1 control
            (Encoding::EucJp, b"\xa4\xa2\x8e\xa1\x8f\xb0\xa1", 5),
            (Encoding::EucKr, b"\xb0\xa1", 2),
            (Encoding::Big5, b"\xa4\x40", 2),
        ];

        for &(encoding, input, expected_width) in cases {
            let settings = Settings {
                show_max_line_length: true,
                ..settings_for(encoding)
            };
            let mut reader = ChunkedReader::new(input, &[1; 8]);
            let (wc, err) = count_multibyte(&mut reader, &settings, false);
            assert!(err.is_none());
            assert_eq!(
                wc.max_line_length, expected_width,
                "encoding={encoding:?} input={input:02x?}"
            );
        }
    }
}
