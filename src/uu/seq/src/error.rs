// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore numberparse

//! Errors returned by seq.

use crate::numberparse::ParseNumberError;
use uucore::display::Quotable;
use uucore::error::UError;
use uucore::format::FormatError;
use uucore::{translate, translate_text};

#[derive(Debug, thiserror::Error)]
pub enum SeqError {
    /// An error parsing the input arguments.
    ///
    /// The parameters are the [`String`] argument as read from the
    /// command line and the underlying parsing error itself.
    #[error("{}", translate!("seq-error-parse", "type" => parse_error_type(.1), "arg" => .0.quote()))]
    ParseError(String, ParseNumberError),

    /// The increment argument was zero, which is not allowed.
    ///
    /// The parameter is the increment argument as a [`String`] as read
    /// from the command line.
    #[error("{}", translate!("seq-error-zero-increment", "arg" => .0.quote()))]
    ZeroIncrement(String),

    /// No arguments were passed to this function, 1 or more is required
    #[error("{}", translate!("seq-error-no-arguments"))]
    NoArguments,

    /// Both a format and equal width where passed to seq
    #[error(
        "{}",
        translate!("seq-error-format-and-equal-width")
    )]
    FormatAndEqualWidth,

    /// The `-f` format cannot be used. `error` is kept for the diagnostic.
    #[error("{message}")]
    InvalidFormat { message: String, error: FormatError },
}

impl SeqError {
    pub(crate) fn invalid_format(format: &str, error: FormatError) -> Self {
        let message = match error {
            FormatError::WrongSpecType | FormatError::SpecError(..) => directive_message(format),
            _ => None,
        }
        .unwrap_or_else(|| error.to_string());
        Self::InvalidFormat { message, error }
    }
}

/// Explain why the first directive in `format` cannot print a number.
///
/// seq only takes `%[flags][width][.precision][L]` followed by one of
/// `aAeEfFgG`. Name the first character that breaks that shape, or say the
/// format ends in `%` if nothing follows. Returns `None` if the directive is
/// well formed, so the caller keeps the parser's message.
fn directive_message(format: &str) -> Option<String> {
    fn digits(s: &str) -> &str {
        s.trim_start_matches(|c: char| c.is_ascii_digit())
    }

    let mut rest = format;
    let directive = loop {
        let (_, after) = rest.split_once('%')?;
        match after.strip_prefix('%') {
            Some(after) => rest = after,
            None => break after,
        }
    };
    let rest = digits(directive.trim_start_matches(['-', '+', ' ', '#', '0', '\'']));
    let rest = rest.strip_prefix('.').map_or(rest, digits);
    let rest = rest.strip_prefix('L').unwrap_or(rest);

    match rest.chars().next() {
        None => Some(translate_text!(
            "seq-error-format-ends-in-percent",
            "format" => format.quote()
        )),
        Some('a' | 'A' | 'e' | 'E' | 'f' | 'F' | 'g' | 'G') => None,
        Some(c) => Some(translate_text!(
            "seq-error-format-unknown-directive",
            "format" => format.quote(),
            "directive" => c
        )),
    }
}

fn parse_error_type(e: &ParseNumberError) -> String {
    match e {
        ParseNumberError::Float => translate!("seq-parse-error-type-float"),
        ParseNumberError::Nan => translate!("seq-parse-error-type-nan"),
    }
}

impl UError for SeqError {
    /// Always return 1.
    fn code(&self) -> i32 {
        1
    }

    fn usage(&self) -> bool {
        !matches!(self, Self::InvalidFormat { .. })
    }
}
