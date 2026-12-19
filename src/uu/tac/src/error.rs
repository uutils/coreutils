// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Errors returned by tac during processing of a file.

use std::ffi::OsString;
use uucore::error::{UError, strip_errno};
use uucore::quoting_style::{QuotingStyle, locale_aware_escape_name, locale_aware_shell_escape};
use uucore::{translate, translate_text};

#[derive(Debug, thiserror::Error)]
pub enum TacError {
    /// A regular expression given by the user is invalid.
    #[error("{}", translate!("tac-error-invalid-regex", "error" => .0))]
    InvalidRegex(regex::Error),
    /// The separator given with `--regex` is empty.
    #[error("{}", translate!("tac-error-empty-separator"))]
    EmptySeparator,
    /// An error opening a file for reading.
    ///
    /// The parameters are the name of the file and the underlying
    /// [`std::io::Error`] that caused this error.
    #[error("{}", translate_text!("tac-error-open-error", "filename" => locale_aware_escape_name(.0, QuotingStyle::SHELL_ESCAPE_ALWAYS).to_string_lossy(), "error" => strip_errno(.1)))]
    OpenError(OsString, std::io::Error),
    /// An error reading the contents of a file or stdin.
    ///
    /// The parameters are the name of the file and the underlying
    /// [`std::io::Error`] that caused this error.
    #[error("{}", translate_text!("tac-error-read-error", "filename" => locale_aware_shell_escape(.0), "error" => strip_errno(.1)))]
    ReadError(OsString, std::io::Error),
    /// An error writing the (reversed) contents of a file or stdin.
    ///
    /// The parameter is the underlying [`std::io::Error`] that caused
    /// this error.
    #[error("{}", translate!("tac-error-write-error", "error" => strip_errno(.0)))]
    WriteError(std::io::Error),
}

impl UError for TacError {
    fn code(&self) -> i32 {
        1
    }
}
