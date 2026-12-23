// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore CTYPE btowc isprint KOI WEOF

//! Counting in single-byte locales such as ISO-8859-1 or KOI8-R, and in the
//! C and POSIX locales.
//!
//! In these locales every byte is one character, but which bytes are spaces or
//! printable depends on the character set, so it is looked up in the C library.

use std::cmp::max;
use std::io::{self, BufRead, ErrorKind};
use std::sync::OnceLock;

use unicode_width::UnicodeWidthChar;
use uucore::i18n::charmap::{Encoding, locale_encoding};

use crate::add_to_line_length;
use crate::countable::WordCountable;
use crate::word_count::WordCount;

/// What the current single-byte locale says about each byte.
pub struct ByteTable {
    /// The byte separates words, ignoring `POSIXLY_CORRECT`.
    separator: [bool; 256],
    /// Display width of the byte, for `-L`.
    width: [u8; 256],
}

/// The table for the current locale, or `None` if it is not a single-byte
/// locale.
pub fn byte_table() -> Option<&'static ByteTable> {
    static TABLE: OnceLock<Option<ByteTable>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            if locale_encoding() == Encoding::SingleByte {
                build_table()
            } else {
                None
            }
        })
        .as_ref()
}

fn build_table() -> Option<ByteTable> {
    use std::ffi::CStr;

    // SAFETY: setlocale is called with a valid C string. The name it returns
    // is copied before any other locale call.
    let name = unsafe {
        let ptr = libc::setlocale(libc::LC_CTYPE, c"".as_ptr());
        if ptr.is_null() {
            // The locale is not installed.
            return None;
        }
        CStr::from_ptr(ptr).to_bytes().to_vec()
    };
    let c_locale = name == b"C" || name == b"POSIX";

    let mut table = ByteTable {
        separator: [false; 256],
        width: [0; 256],
    };
    let mut decodes_high_byte = false;
    for b in 0..=255u8 {
        let ch = if b.is_ascii() {
            Some(b as char)
        } else if c_locale {
            // As GNU: in the C locale, a byte above 0x7F is a character of its
            // own, and 0xA0 is a no-break space, which separates words.
            (b == 0xA0).then_some('\u{a0}')
        } else {
            decode_byte(b)
        };
        decodes_high_byte |= c_locale || (!b.is_ascii() && ch.is_some());
        // U+0085 separates words in a UTF-8 locale, but GNU wc does not treat
        // it as a separator in these locales.
        table.separator[b as usize] = ch.is_some_and(|c| c.is_whitespace() && c != '\u{85}');
        table.width[b as usize] = if b.is_ascii() {
            // Same as in a UTF-8 locale.
            (b as char).width().unwrap_or(0) as u8
        } else {
            // SAFETY: isprint is called with a value in the range of unsigned char.
            u8::from(unsafe { libc::isprint(b.into()) } != 0)
        };
    }
    // In a multibyte locale no byte above 0x7F is a character on its own.
    // This happens when no locale is set on a system whose default is UTF-8,
    // such as Android.
    decodes_high_byte.then_some(table)
}

/// The character that byte `b` encodes on its own in the current locale.
fn decode_byte(b: u8) -> Option<char> {
    unsafe extern "C" {
        // In C99 and POSIX, but not in the `libc` crate for every target.
        // `wint_t` is 32 bits wide wherever this module is built.
        fn btowc(c: libc::c_int) -> u32;
    }
    const WEOF: u32 = u32::MAX;
    // SAFETY: btowc takes any value in the range of unsigned char, and has no
    // other requirements.
    let wc = unsafe { btowc(b.into()) };
    if wc == WEOF { None } else { char::from_u32(wc) }
}

/// Count `reader` with one character per byte, using `table`.
pub fn word_count_single_byte<
    T: WordCountable,
    const SHOW_CHARS: bool,
    const SHOW_LINES: bool,
    const SHOW_MAX_LINE_LENGTH: bool,
    const SHOW_WORDS: bool,
>(
    reader: T,
    table: &ByteTable,
    is_posixly_correct: bool,
) -> (WordCount, Option<io::Error>) {
    let mut total = WordCount::default();
    let mut reader = reader.buffered();
    let mut in_word = false;
    let mut current_len = 0;
    loop {
        let buf = match reader.fill_buf() {
            Ok([]) => break,
            Ok(buf) => buf,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return (total, Some(e)),
        };
        for &b in buf {
            if SHOW_WORDS {
                let is_space = table.separator[b as usize] && (b.is_ascii() || !is_posixly_correct);
                if is_space {
                    in_word = false;
                } else if !in_word {
                    in_word = true;
                    total.words += 1;
                }
            }
            if SHOW_MAX_LINE_LENGTH {
                // A byte above 0x7F maps to a char that is neither a line
                // break nor a tab, so only its width is used.
                add_to_line_length(&mut total, &mut current_len, b as char, || {
                    table.width[b as usize] as usize
                });
            }
            if SHOW_LINES && b == b'\n' {
                total.lines += 1;
            }
        }
        let len = buf.len();
        total.bytes += len;
        if SHOW_CHARS {
            total.chars += len;
        }
        reader.consume(len);
    }
    total.max_line_length = max(current_len, total.max_line_length);
    (total, None)
}
