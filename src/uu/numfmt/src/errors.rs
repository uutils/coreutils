// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::fmt::Debug;
use uucore::error::UError;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub enum NumfmtError {
    MemoryExhausted(String),
    IoError(String),
    IllegalArgument(String),
    FormattingError(String),
}

impl UError for NumfmtError {
    fn code(&self) -> i32 {
        match self {
            Self::MemoryExhausted(_) | Self::IoError(_) | Self::IllegalArgument(_) => 1,
            Self::FormattingError(_) => 2,
        }
    }
}
