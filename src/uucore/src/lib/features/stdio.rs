// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};

/// A handle to a raw instance of the standard input stream of this process.
///
/// This handle is not synchronized or buffered in any fashion. Constructed via
/// the `stdin_raw` function.
pub struct StdinRaw;

/// Constructs a new raw handle to the standard input of this process.
///
/// The returned handle does not interact with any other handles created nor
/// handles returned by `std::io::stdin`. Data buffered by the `std::io::stdin`
/// handles is **not** available to raw handles returned from this function.
///
/// The returned handle has no external synchronization or buffering.
pub const fn stdin_raw() -> StdinRaw {
    StdinRaw
}

impl StdinRaw {
    #[inline]
    pub fn is_terminal(&self) -> bool {
        rustix::termios::isatty(self)
    }
}

impl AsFd for StdinRaw {
    #[inline]
    fn as_fd(&self) -> BorrowedFd<'_> {
        rustix::stdio::stdin()
    }
}

impl AsRawFd for StdinRaw {
    #[inline]
    fn as_raw_fd(&self) -> RawFd {
        rustix::stdio::stdin().as_raw_fd()
    }
}

impl Read for StdinRaw {
    #[inline]
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(rustix::io::read(self.as_fd(), buf)?)
    }
}

impl TryFrom<StdinRaw> for File {
    type Error = io::Error;

    #[inline]
    fn try_from(stdin: StdinRaw) -> Result<Self, Self::Error> {
        stdin.as_fd().try_clone_to_owned().map(Self::from)
    }
}
