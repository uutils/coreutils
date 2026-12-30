// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use crate::i18n::UEncoding;

use super::{EscapedChar, Quoter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CQuotes {
    pub(super) opening: char,
    pub(super) closing: char,
}

impl CQuotes {
    pub const SINGLE: Self = Self {
        opening: '\'',
        closing: '\'',
    };

    pub const DOUBLE: Self = Self {
        opening: '"',
        closing: '"',
    };

    pub const LOCALE_UTF8: Self = Self {
        opening: '\u{2018}',
        closing: '\u{2019}',
    };

    #[inline]
    fn size_hint(self) -> usize {
        self.opening.len_utf8() + self.closing.len_utf8()
    }

    /// Return [`Self::LOCALE_UTF8`] if `encoding` is [`UEncoding::Utf8`],
    /// otherwise return `other`.
    #[inline]
    pub(super) fn utf8_or(encoding: UEncoding, other: Self) -> Self {
        match encoding {
            UEncoding::Utf8 => Self::LOCALE_UTF8,
            UEncoding::Ascii => other,
        }
    }

    /// Wrap `self` in [`CQuotesEnforce::Always`]
    #[inline]
    pub(super) fn always(self) -> CQuotesEnforce {
        CQuotesEnforce::Always(self)
    }

    /// Wrap `self` in [`CQuotesEnforce::Always`] if `always_quote` is
    /// true, else wrap it in [`CQuotesEnforce::Maybe`].
    #[inline]
    pub(super) fn always_if(self, always_quotes: bool) -> CQuotesEnforce {
        if always_quotes {
            CQuotesEnforce::Always(self)
        } else {
            CQuotesEnforce::Maybe(self)
        }
    }
}

/// Decides whether the given quotes MUST be printed in all cases.
#[derive(Debug, Clone, Copy)]
pub(super) enum CQuotesEnforce {
    /// Always add surrounding quotes.
    Always(CQuotes),

    /// Only add quotes when at least one character was escaped.
    Maybe(CQuotes),

    /// No quotes.
    None,
}

impl CQuotesEnforce {
    fn as_cquotes(self) -> Option<CQuotes> {
        match self {
            Self::Always(cquotes) | Self::Maybe(cquotes) => Some(cquotes),
            Self::None => None,
        }
    }
}

/// A quoter to perform C-like quoting.
///
/// Used for quoting-styles:
/// - c
/// - c-maybe
/// - escape
/// - clocale
/// - locale
pub(super) struct CQuoter {
    /// The type of quotes to use, if any.
    quotes: CQuotesEnforce,

    /// Set upon encountering escaped characters.
    ///
    /// If true and `quotes` is [`CQuotesEnforce::Maybe`], use quotes.
    must_quote: bool,

    /// Passed to `EscapeChar`, changes the set of escaped characters.
    dirname: bool,

    buffer: String,
}

impl CQuoter {
    pub(super) fn new(quotes: CQuotesEnforce, dirname: bool, size_hint: usize) -> Self {
        let mut buffer =
            String::with_capacity(size_hint + quotes.as_cquotes().map_or(0, CQuotes::size_hint));
        if let CQuotesEnforce::Always(quotes) = quotes {
            buffer.push(quotes.opening);
        }

        Self {
            quotes,
            must_quote: false,
            dirname,
            buffer,
        }
    }
}

impl Quoter for CQuoter {
    fn push_char(&mut self, input: char) {
        let escaped =
            EscapedChar::new_c(input, self.quotes.as_cquotes(), self.dirname).hide_control();
        // A backslash needs escaping inside quotes, but does not by
        // itself force a c-maybe name into quotes.
        self.must_quote |= input != '\\' && escaped.is_escaping();
        self.buffer.extend(escaped);
    }

    fn push_invalid(&mut self, input: &[u8]) {
        for b in input {
            self.buffer
                .extend(EscapedChar::new_octal(*b).hide_control());
        }
        self.must_quote |= !input.is_empty();
    }

    fn finalize(mut self: Box<Self>) -> Vec<u8> {
        use CQuotesEnforce::{Always, Maybe, None};

        match self.quotes {
            Always(quotes) => self.buffer.push(quotes.closing),
            Maybe(quotes) if self.must_quote => {
                self.buffer.insert(0, quotes.opening);
                self.buffer.push(quotes.closing);
            }
            Maybe(_) if self.buffer.contains('\\') => {
                // No other characters were escaped. Restore literal backslashes.
                return self.buffer.replace("\\\\", "\\").into_bytes();
            }
            Maybe(_) | None => {}
        }
        self.buffer.into_bytes()
    }
}
