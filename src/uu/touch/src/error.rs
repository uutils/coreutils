// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (misc) uioerror

use filetime::FileTime;
use std::path::PathBuf;
use uucore::display::Quotable;
use uucore::error::{UError, UIoError};
use uucore::translate;

#[derive(Debug, thiserror::Error)]
pub enum TouchError {
    #[error("{}", translate!("touch-error-invalid-date-format", "date" => .0.quote()))]
    InvalidDateFormat(String),

    /// The source time couldn't be converted to a [`jiff::ZonedDateTime`]
    #[error("{}", translate!("touch-error-invalid-filetime", "time" => .0))]
    InvalidFiletime(FileTime),

    /// No file was given
    #[error("{}", translate!("touch-error-missing-file-operand", "help_command" => uucore::execution_phrase()))]
    MissingFileOperand,

    /// The reference file's attributes could not be found or read
    #[error("{}", translate!("touch-error-reference-file-inaccessible", "path" => .0.quote(), "error" => to_uioerror(.1)))]
    ReferenceFileInaccessible(PathBuf, std::io::Error),

    /// An error getting a path to stdout on Windows
    #[error("{}", translate!("touch-error-windows-stdout-path-failed", "code" => .0))]
    WindowsStdoutPathError(String),

    /// A feature that is not available on the current platform
    #[error("{0}")]
    UnsupportedPlatformFeature(String),

    /// An error encountered on a specific file
    #[error("{error}")]
    TouchFileError {
        path: PathBuf,
        index: usize,
        error: Box<dyn UError>,
    },
}

fn to_uioerror(err: &std::io::Error) -> UIoError {
    let copy = if let Some(code) = err.raw_os_error() {
        std::io::Error::from_raw_os_error(code)
    } else {
        std::io::Error::from(err.kind())
    };
    UIoError::from(copy)
}

impl UError for TouchError {}
