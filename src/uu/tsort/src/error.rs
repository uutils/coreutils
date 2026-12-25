// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::io;

use uucore::{error::strip_errno, quoting_style::locale_aware_shell_escape, translate};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    /// Error while reading input.
    #[error(transparent)]
    Read(#[from] ReadError),

    /// The input requires more memory than is available.
    #[error("{}", translate!("common-out-of-memory"))]
    OutOfMemory(#[from] std::collections::TryReserveError),

    /// Error while writing output.
    #[error("{message}: {0}", message = translate!("common-write-error"))]
    Write(io::Error),

    /// The graph contains a cycle.
    #[error("{input}: {message}", input = .0, message = translate!("tsort-error-loop"))]
    Loop(String),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    /// The input file is actually a directory.
    #[error("{input}: {read_error}: {message}", input = locale_aware_shell_escape(.0), read_error = translate!("common-read-error"), message = translate!("error-is-a-directory-text"))]
    IsDir(String),

    /// The number of tokens in the input data is odd.
    ///
    /// The length of the list of edges must be even because each edge has two
    /// components: a source node and a target node.
    #[error("{input}: {message}", input = locale_aware_shell_escape(.0), message = translate!("tsort-error-odd"))]
    NumTokensOdd(String),

    /// Wrapper for bubbling up input I/O errors.
    #[error(
        "{input}: {message}: {error}",
        input = locale_aware_shell_escape(.0),
        message = translate!("common-read-error"),
        error = strip_errno(.1),
    )]
    IoContext(String, #[source] io::Error),
}
