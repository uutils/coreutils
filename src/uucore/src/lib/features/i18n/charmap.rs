// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore langinfo charmap eucjp euckr euctw CTYPE HKSCS hkscs localedata iswblank feff

//! Locale-aware multi-byte character length detection via `LC_CTYPE`.

use std::sync::OnceLock;

/// Character encoding of the current locale, as far as character *lengths* are
/// concerned. `SingleByte` covers `C`/`POSIX` and every 8-bit encoding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    /// C/POSIX and every 8-bit encoding: each byte is its own character.
    SingleByte,
    Utf8,
    Gb18030,
    EucJp,
    EucKr,
    Big5,
}

fn encoding_from_name(enc: &str) -> Encoding {
    match enc {
        "utf-8" | "utf8" => Encoding::Utf8,
        "gb18030" | "gbk" | "gb2312" => Encoding::Gb18030,
        "euc-jp" | "eucjp" => Encoding::EucJp,
        "euc-kr" | "euckr" => Encoding::EucKr,
        "big5" | "big5-hkscs" | "big5hkscs" | "euc-tw" | "euctw" => Encoding::Big5,
        _ => Encoding::SingleByte,
    }
}

/// Encoding of the current locale, resolved from the environment on first use.
///
/// Callers that decode more than one character should hold on to the returned
/// value: it turns the per-character encoding lookup into a register read.
#[inline]
pub fn locale_encoding() -> Encoding {
    static ENCODING: OnceLock<Encoding> = OnceLock::new();
    *ENCODING.get_or_init(|| {
        let val = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .find_map(|&k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        let s = match val.as_deref() {
            Some(s) if s != "C" && s != "POSIX" => s,
            // Explicit C/POSIX locale, or no locale set at all: the POSIX
            // default is `C`, which is byte-oriented.
            _ => return Encoding::SingleByte,
        };
        if let Some(enc) = s.split('.').nth(1) {
            let enc = enc.split('@').next().unwrap_or(enc);
            encoding_from_name(&enc.to_ascii_lowercase())
        } else {
            // Bare locale defaults from glibc localedata/SUPPORTED
            match s.split('@').next().unwrap_or(s) {
                "zh_CN" | "zh_SG" => Encoding::Gb18030,
                "zh_TW" | "zh_HK" => Encoding::Big5,
                _ => Encoding::Utf8,
            }
        }
    })
}

/// Classification of the leading byte sequence in a given [`Encoding`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CharClass {
    /// A complete valid character of the given byte length (`1..=4`).
    Valid(usize),
    /// A valid prefix of a multi-byte character that needs more bytes.
    Incomplete,
    /// The first byte cannot start a valid character in this encoding.
    Invalid,
}

impl Encoding {
    /// Classify the leading byte sequence in `bytes` under this encoding.
    #[inline]
    pub fn classify(self, bytes: &[u8]) -> CharClass {
        debug_assert!(!bytes.is_empty());
        let b0 = bytes[0];
        if b0 <= 0x7F {
            return CharClass::Valid(1);
        }
        match self {
            // `C`/`POSIX` and 8-bit encodings have `MB_CUR_MAX == 1`, so each
            // byte is its own character even when it would start a multi-byte
            // sequence in another encoding.
            Self::SingleByte => CharClass::Valid(1),
            Self::Utf8 => classify_utf8(bytes, b0),
            Self::Gb18030 => classify_gb18030(bytes, b0),
            Self::EucJp => classify_eucjp(bytes, b0),
            Self::EucKr => classify_euckr(bytes, b0),
            Self::Big5 => classify_big5(bytes, b0),
        }
    }

    /// Byte length of the first character in `bytes`. Never returns more than
    /// `bytes.len()`, and never `0` for a non-empty slice.
    #[inline]
    pub fn char_len(self, bytes: &[u8]) -> usize {
        let len = match self.classify(bytes) {
            CharClass::Valid(len) => len,
            CharClass::Incomplete | CharClass::Invalid => 1,
        };
        debug_assert!((1..=bytes.len()).contains(&len));
        len
    }

    /// If the first character in `bytes` is horizontal whitespace ("blank"),
    /// return its byte length; otherwise `None`.
    ///
    /// ASCII space and tab always count. Under UTF-8 the Unicode space
    /// separators are also recognized, except no-break ones (e.g. U+00A0),
    /// matching glibc's `iswblank`.
    #[inline]
    pub fn blank_len(self, bytes: &[u8]) -> Option<usize> {
        let len = self.char_len(bytes);
        if len == 1 {
            return (bytes[0] == b' ' || bytes[0] == b'\t').then_some(1);
        }
        // `char_len` only looks at the shape of the sequence, so decode it for
        // real here: an overlong or surrogate encoding is not a character at
        // all, and must not pass for one of the blanks it decodes to.
        if self == Self::Utf8
            && std::str::from_utf8(&bytes[..len]).is_ok_and(|s| s.starts_with(is_unicode_blank))
        {
            return Some(len);
        }
        None
    }
}

/// Byte length of the first character in `bytes` under the current locale encoding.
pub fn mb_char_len(bytes: &[u8]) -> usize {
    locale_encoding().char_len(bytes)
}

/// Horizontal whitespace characters (glibc `iswblank`): excludes the
/// no-break variants U+00A0, U+2007 and U+202F.
fn is_unicode_blank(c: char) -> bool {
    matches!(c,
        '\u{09}' | '\u{20}' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200A}' | '\u{205F}' | '\u{3000}')
}

// All helpers below assume b0 > 0x7F (ASCII already handled by caller).

fn classify_utf8(b: &[u8], b0: u8) -> CharClass {
    match b0 {
        0xC2..=0xDF => match b.get(1) {
            None => CharClass::Incomplete,
            Some(&b1) if is_continuation(b1) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        },
        0xE0..=0xEF => {
            let Some(&b1) = b.get(1) else {
                return CharClass::Incomplete;
            };
            let valid_b1 = match b0 {
                0xE0 => (0xA0..=0xBF).contains(&b1),
                0xED => (0x80..=0x9F).contains(&b1),
                _ => is_continuation(b1),
            };
            if !valid_b1 {
                return CharClass::Invalid;
            }
            match b.get(2) {
                None => CharClass::Incomplete,
                Some(&b2) if is_continuation(b2) => CharClass::Valid(3),
                Some(_) => CharClass::Invalid,
            }
        }
        0xF0..=0xF4 => {
            let Some(&b1) = b.get(1) else {
                return CharClass::Incomplete;
            };
            let valid_b1 = match b0 {
                0xF0 => (0x90..=0xBF).contains(&b1),
                0xF4 => (0x80..=0x8F).contains(&b1),
                _ => is_continuation(b1),
            };
            if !valid_b1 {
                return CharClass::Invalid;
            }
            let Some(&b2) = b.get(2) else {
                return CharClass::Incomplete;
            };
            if !is_continuation(b2) {
                return CharClass::Invalid;
            }
            match b.get(3) {
                None => CharClass::Incomplete,
                Some(&b3) if is_continuation(b3) => CharClass::Valid(4),
                Some(_) => CharClass::Invalid,
            }
        }
        _ => CharClass::Invalid,
    }
}

fn is_continuation(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}

// GB18030:
// - 2-byte: [81-FE][40-7E, 80-FE]
// - 4-byte: [81-FE][30-39][81-FE][30-39] within:
//   - BMP range:           [81 30 81 30]..=[84 31 A4 39]
//   - Supplementary range: [90 30 81 30]..=[E3 32 9A 35]
fn classify_gb18030(b: &[u8], b0: u8) -> CharClass {
    if !(0x81..=0xFE).contains(&b0) {
        return CharClass::Invalid;
    }
    let Some(&b1) = b.get(1) else {
        return CharClass::Incomplete;
    };
    if (0x40..=0x7E).contains(&b1) || (0x80..=0xFE).contains(&b1) {
        return CharClass::Valid(2);
    }
    if !(0x30..=0x39).contains(&b1) {
        return CharClass::Invalid;
    }
    if !(([0x81, 0x30]..=[0x84, 0x31]).contains(&[b0, b1])
        || ([0x90, 0x30]..=[0xE3, 0x32]).contains(&[b0, b1]))
    {
        return CharClass::Invalid;
    }
    let Some(&b2) = b.get(2) else {
        return CharClass::Incomplete;
    };
    if !(0x81..=0xFE).contains(&b2) {
        return CharClass::Invalid;
    }
    if !(([0x81, 0x30, 0x81]..=[0x84, 0x31, 0xA4]).contains(&[b0, b1, b2])
        || ([0x90, 0x30, 0x81]..=[0xE3, 0x32, 0x9A]).contains(&[b0, b1, b2]))
    {
        return CharClass::Invalid;
    }
    let Some(&b3) = b.get(3) else {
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

// 3-byte: [8F][A1-FE][A1-FE]  2-byte: [8E][A1-DF] or [A1-FE][A1-FE]
fn classify_eucjp(b: &[u8], b0: u8) -> CharClass {
    match b0 {
        0x8E => match b.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xDF) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        },
        0x8F => match b.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xFE) => match b.get(2) {
                None => CharClass::Incomplete,
                Some(0xA1..=0xFE) => CharClass::Valid(3),
                Some(_) => CharClass::Invalid,
            },
            Some(_) => CharClass::Invalid,
        },
        0xA1..=0xFE => match b.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xFE) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        },
        _ => CharClass::Invalid,
    }
}

// 2-byte: [A1-FE][A1-FE]
fn classify_euckr(b: &[u8], b0: u8) -> CharClass {
    if (0xA1..=0xFE).contains(&b0) {
        match b.get(1) {
            None => CharClass::Incomplete,
            Some(0xA1..=0xFE) => CharClass::Valid(2),
            Some(_) => CharClass::Invalid,
        }
    } else {
        CharClass::Invalid
    }
}

// 2-byte: [81-FE][40-7E,A1-FE]
fn classify_big5(b: &[u8], b0: u8) -> CharClass {
    if (0x81..=0xFE).contains(&b0) {
        match b.get(1) {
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

#[cfg(test)]
mod tests {
    use super::{CharClass, Encoding, is_unicode_blank};

    #[test]
    fn classify_encodings() {
        assert_eq!(
            Encoding::SingleByte.classify(b"\xb0\xa1"),
            CharClass::Valid(1)
        );
        assert_eq!(Encoding::Utf8.classify(b"\xe2\x80"), CharClass::Incomplete);
        assert_eq!(Encoding::Utf8.classify(b"\xed\xa0\x80"), CharClass::Invalid);
        assert_eq!(
            Encoding::Utf8.classify("\u{2003}".as_bytes()),
            CharClass::Valid(3)
        );
        assert_eq!(
            Encoding::Gb18030.classify(b"\x81\x30\x81"),
            CharClass::Incomplete
        );
        assert_eq!(
            Encoding::Gb18030.classify(b"\x81\x30\x81\x30"),
            CharClass::Valid(4)
        );
        assert_eq!(
            Encoding::Gb18030.classify(b"\x84\x31\xa5\x30"),
            CharClass::Invalid
        );
        assert_eq!(Encoding::EucJp.classify(b"\x8f\xb0"), CharClass::Incomplete);
        assert_eq!(
            Encoding::EucJp.classify(b"\x8f\xb0\xa1"),
            CharClass::Valid(3)
        );
        assert_eq!(Encoding::EucKr.classify(b"\xb0"), CharClass::Incomplete);
        assert_eq!(Encoding::Big5.classify(b"\xa4\x40"), CharClass::Valid(2));
    }

    #[test]
    fn blank_len_ascii_is_encoding_independent() {
        for encoding in [Encoding::SingleByte, Encoding::Utf8, Encoding::Gb18030] {
            assert_eq!(encoding.blank_len(b" x"), Some(1));
            assert_eq!(encoding.blank_len(b"\tx"), Some(1));
            assert_eq!(encoding.blank_len(b"Qx"), None);
            // Vertical whitespace is not a blank.
            assert_eq!(encoding.blank_len(b"\nx"), None);
            assert_eq!(encoding.blank_len(b"\x0bx"), None);
        }
    }

    #[test]
    fn blank_len_unicode_blanks_only_under_utf8() {
        // U+2002 EN SPACE and U+3000 IDEOGRAPHIC SPACE.
        for blank in ["\u{2002}", "\u{3000}"] {
            assert_eq!(Encoding::Utf8.blank_len(blank.as_bytes()), Some(3));
            // A byte-oriented locale sees only the individual lead byte.
            assert_eq!(Encoding::SingleByte.blank_len(blank.as_bytes()), None);
        }
    }

    #[test]
    fn blank_len_rejects_no_break_blanks() {
        // U+00A0, U+2007 and U+2009 differ from glibc's iswblank only in that
        // the first two are non-breaking; U+2009 is a real blank.
        assert_eq!(Encoding::Utf8.blank_len("\u{a0}".as_bytes()), None);
        assert_eq!(Encoding::Utf8.blank_len("\u{2007}".as_bytes()), None);
        assert_eq!(Encoding::Utf8.blank_len("\u{2009}".as_bytes()), Some(3));
    }

    #[test]
    fn blank_len_rejects_ill_formed_sequences() {
        // Overlong encoding of U+0020: shaped like a 2-byte sequence, but it is
        // not a character and must not pass for a space.
        assert_eq!(Encoding::Utf8.blank_len(&[0xc0, 0xa0]), None);
        // Truncated lead byte falls back to a single byte, which is not blank.
        assert_eq!(Encoding::Utf8.blank_len(&[0xe2, 0x80]), None);
        // Surrogate half.
        assert_eq!(Encoding::Utf8.blank_len(&[0xed, 0xa0, 0x80]), None);
    }

    #[test]
    fn unicode_blank_set_matches_iswblank() {
        assert!(is_unicode_blank('\u{1680}'));
        assert!(is_unicode_blank('\u{205f}'));
        assert!(!is_unicode_blank('\u{202f}'));
        assert!(!is_unicode_blank('\u{feff}'));
    }
}
