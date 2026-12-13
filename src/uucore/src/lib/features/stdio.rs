// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};

/// A handle to a raw instance of the standard input stream of this process.
///
/// This handle is not synchronized or buffered in any fashion. Constructed via
/// the `stdin_raw` function.
pub struct StdinRaw;

/// A handle to a raw instance of the standard output stream of this process.
///
/// This handle is not synchronized or buffered in any fashion. Constructed via
/// the `std::io::stdio::stdout_raw` function.
pub struct StdoutRaw;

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

/// Constructs a new raw handle to the standard output stream of this process.
///
/// The returned handle does not interact with any other handles created nor
/// handles returned by `std::io::stdout`. Note that data is buffered by the
/// `std::io::stdout` handles so writes which happen via this raw handle may
/// appear before previous writes.
///
/// The returned handle has no external synchronization or buffering layered on
/// top.
pub const fn stdout_raw() -> StdoutRaw {
    StdoutRaw
}

impl StdinRaw {
    #[inline]
    pub fn is_terminal(&self) -> bool {
        rustix::termios::isatty(self)
    }
}

impl StdoutRaw {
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

impl AsFd for StdoutRaw {
    #[inline]
    fn as_fd(&self) -> BorrowedFd<'_> {
        rustix::stdio::stdout()
    }
}

impl AsRawFd for StdoutRaw {
    #[inline]
    fn as_raw_fd(&self) -> RawFd {
        rustix::stdio::stdout().as_raw_fd()
    }
}

impl Read for StdinRaw {
    #[inline]
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(rustix::io::read(self.as_fd(), buf)?)
    }
}

impl Write for StdoutRaw {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(rustix::io::write(self.as_fd(), buf)?)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TryFrom<&StdinRaw> for File {
    type Error = io::Error;

    #[inline]
    fn try_from(stdin: &StdinRaw) -> Result<Self, Self::Error> {
        stdin.as_fd().try_clone_to_owned().map(Self::from)
    }
}

impl TryFrom<&StdoutRaw> for File {
    type Error = io::Error;

    #[inline]
    fn try_from(stdout: &StdoutRaw) -> Result<Self, Self::Error> {
        stdout.as_fd().try_clone_to_owned().map(Self::from)
    }
}
