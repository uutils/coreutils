// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::ffi::{OsStr, OsString};
use thiserror::Error;
use uucore::display::Quotable;
use uucore::error::strip_errno;
#[cfg(not(windows))]
use uucore::libc;

#[cfg(unix)]
pub use self::unix::{FilterWriter, instantiate_current_writer, paths_refer_to_same_file};

#[cfg(windows)]
pub use self::windows::{instantiate_current_writer, paths_refer_to_same_file};

#[cfg(target_os = "wasi")]
pub use self::wasi::{instantiate_current_writer, paths_refer_to_same_file};

#[cfg(any(unix, windows))]
mod output_file;

#[cfg(unix)]
mod unix;

#[cfg(windows)]
mod windows;

#[cfg(target_os = "wasi")]
mod wasi;

/// An output file that could not be opened
#[derive(Debug, Error)]
#[error("{}: {}", .filename.maybe_quote(), strip_errno(.source))]
struct OpenFileError {
    filename: OsString,
    source: std::io::Error,
}

fn open_file_error(filename: &OsStr, source: std::io::Error) -> std::io::Error {
    std::io::Error::other(OpenFileError {
        filename: filename.to_owned(),
        source,
    })
}

/// Whether an output file could not be opened because too many files are open already
pub fn is_descriptor_limit(error: &std::io::Error) -> bool {
    #[cfg(not(windows))]
    let codes = [libc::EMFILE, libc::ENFILE];
    #[cfg(windows)]
    let codes = [4]; // ERROR_TOO_MANY_OPEN_FILES

    error
        .get_ref()
        .and_then(|e| e.downcast_ref::<OpenFileError>())
        .and_then(|e| e.source.raw_os_error())
        .is_some_and(|code| codes.contains(&code))
}

// todo: add .as_fd for std::io::copy's specialization for --bytes
pub enum Writer {
    File(std::fs::File),
    #[cfg(unix)]
    Filter(FilterWriter),
}

impl std::io::Write for Writer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::File(w) => w.write(buf),
            #[cfg(unix)]
            Self::Filter(w) => w.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::File(w) => w.flush(),
            #[cfg(unix)]
            Self::Filter(w) => w.flush(),
        }
    }
}
