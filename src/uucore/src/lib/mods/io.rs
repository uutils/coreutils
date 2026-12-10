// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Encapsulates differences between OSs regarding the access to
//! file handles / descriptors.
//! This is useful when dealing with lower level stdin/stdout access.
//!
//! In detail:
//! On unix like OSs, file _descriptors_ are used in this context.
//! On windows OSs, file _handles_ are used.
//!
//! Even though they are distinct classes, they share common functionality.
//! Access to this common functionality is provided in `OwnedFileDescriptorOrHandle`.

use std::fs::{File, OpenOptions};
use std::io;
#[cfg(not(windows))]
use std::os::fd::{AsFd, OwnedFd};
#[cfg(all(feature = "rustix", not(windows)))]
use std::os::fd::{AsRawFd, BorrowedFd, RawFd};
#[cfg(windows)]
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::Path;
use std::process::Stdio;

/// Label error by read or write
#[derive(Debug)]
pub enum ReadWriteError {
    Read(io::Error),
    Write(io::Error),
}

impl From<ReadWriteError> for io::Error {
    fn from(error: ReadWriteError) -> Self {
        match error {
            ReadWriteError::Read(e) | ReadWriteError::Write(e) => e,
        }
    }
}

#[cfg(windows)]
type NativeType = OwnedHandle;
#[cfg(not(windows))]
type NativeType = OwnedFd;

/// Represents an input source, either standard input or a file.
///
/// By default, buffer files and retain the stdin lock, preserving buffered bytes
/// between calls to `Read` and `BufRead`. The generic types also let callers
/// preserve an existing outer `BufReader` around unbuffered input sources.
pub enum InputReader<F = io::BufReader<File>, S = io::StdinLock<'static>> {
    Stdin(S),
    File(F),
}

impl<F: io::Read, S: io::Read> io::Read for InputReader<F, S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Stdin(input) => input.read(buf),
            Self::File(input) => input.read(buf),
        }
    }
}

impl<F: io::BufRead, S: io::BufRead> io::BufRead for InputReader<F, S> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        match self {
            Self::Stdin(input) => input.fill_buf(),
            Self::File(input) => input.fill_buf(),
        }
    }

    fn consume(&mut self, amount: usize) {
        match self {
            Self::Stdin(input) => input.consume(amount),
            Self::File(input) => input.consume(amount),
        }
    }
}

// create reader without buffering
// catch `EBADF` when fd is write-only or closed
#[cfg(all(feature = "rustix", not(windows)))]
pub struct RawReader<T: AsFd>(pub T);
#[cfg(all(feature = "rustix", not(windows)))]
impl<T: AsFd> io::Read for RawReader<T> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        rustix::io::read(&self.0, b).map_err(Into::into)
    }
}

/// A handle to a raw instance of the standard input stream of this process.
///
/// This handle is not synchronized or buffered in any fashion. Constructed via
/// the `stdin_raw` function.
#[cfg(all(feature = "rustix", not(windows)))]
pub struct StdinRaw;

#[cfg(all(feature = "rustix", not(windows)))]
impl StdinRaw {
    #[inline]
    pub fn is_terminal(&self) -> bool {
        rustix::termios::isatty(self)
    }
}

#[cfg(all(feature = "rustix", not(windows)))]
impl AsFd for StdinRaw {
    #[inline]
    fn as_fd(&self) -> BorrowedFd<'_> {
        rustix::stdio::stdin()
    }
}

#[cfg(all(feature = "rustix", not(windows)))]
impl AsRawFd for StdinRaw {
    #[inline]
    fn as_raw_fd(&self) -> RawFd {
        rustix::stdio::stdin().as_raw_fd()
    }
}

#[cfg(all(feature = "rustix", not(windows)))]
impl io::Read for StdinRaw {
    #[inline]
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(rustix::io::read(self.as_fd(), buf)?)
    }
}

#[cfg(all(feature = "rustix", not(windows)))]
impl TryFrom<&StdinRaw> for File {
    type Error = io::Error;

    #[inline]
    fn try_from(stdin: &StdinRaw) -> Result<Self, Self::Error> {
        stdin.as_fd().try_clone_to_owned().map(Self::from)
    }
}

/// Constructs a new raw handle to the standard input of this process.
///
/// The returned handle does not interact with any other handles created nor
/// handles returned by `std::io::stdin`. Data buffered by the `std::io::stdin`
/// handles is **not** available to raw handles returned from this function.
///
/// The returned handle has no external synchronization or buffering.
#[cfg(all(feature = "rustix", not(windows)))]
pub const fn stdin_raw() -> StdinRaw {
    StdinRaw
}

// create writer without buffering
// catch `EBADF` when fd is read-only or closed
#[cfg(all(feature = "rustix", not(windows)))]
pub struct RawWriter<T: AsFd>(pub T);
#[cfg(all(feature = "rustix", not(windows)))]
impl<T: AsFd> io::Write for RawWriter<T> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        rustix::io::write(&self.0, b).map_err(Into::into)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// TODO(MSRV>=1.102): remove stdout_line <https://github.com/rust-lang/rust/pull/166117>
// We reopened closed stdout as read-only at `.init_array` to catch `EBADF`.
#[cfg(all(feature = "rustix", unix))]
pub fn stdout_line() -> Box<dyn io::Write> {
    Box::new(io::LineWriter::new(RawWriter(io::stdout())))
}

#[cfg(not(all(feature = "rustix", unix)))]
pub fn stdout_line() -> Box<dyn io::Write> {
    Box::new(io::stdout())
}

/// abstraction wrapper for native file handle / file descriptor
// todo: remove clone introducing additional syscall dependency
pub struct OwnedFileDescriptorOrHandle {
    fx: NativeType,
}

impl OwnedFileDescriptorOrHandle {
    /// create from underlying native type
    pub fn new(x: NativeType) -> Self {
        Self { fx: x }
    }

    /// create by opening a file
    pub fn open_file(options: &OpenOptions, path: &Path) -> io::Result<Self> {
        let f = options.open(path)?;
        Self::from(f)
    }

    /// conversion from borrowed native type
    ///
    /// e.g. `std::io::stdout()`, `std::fs::File`, ...
    #[cfg(windows)]
    pub fn from<T: AsHandle>(t: T) -> io::Result<Self> {
        Ok(Self {
            fx: t.as_handle().try_clone_to_owned()?,
        })
    }

    /// conversion from borrowed native type
    ///
    /// e.g. `std::io::stdout()`, `std::fs::File`, ...
    #[cfg(not(windows))]
    pub fn from<T: AsFd>(t: T) -> io::Result<Self> {
        Ok(Self {
            fx: t.as_fd().try_clone_to_owned()?,
        })
    }

    /// instantiates a corresponding `File`
    pub fn into_file(self) -> File {
        File::from(self.fx)
    }

    /// instantiates a corresponding `Stdio`
    #[cfg(any(unix, windows))]
    pub fn into_stdio(self) -> Stdio {
        Stdio::from(self.fx)
    }

    /// `Stdio::from(OwnedFd)` is not available, convert via File instead.
    #[cfg(not(any(unix, windows)))]
    pub fn into_stdio(self) -> Stdio {
        Stdio::from(File::from(self.fx))
    }

    /// clones self. useful when needing another
    /// owned reference to same file
    pub fn try_clone(&self) -> io::Result<Self> {
        self.fx.try_clone().map(Self::new)
    }

    /// provides native type to be used with
    /// OS specific functions without abstraction
    pub fn as_raw(&self) -> &NativeType {
        &self.fx
    }
}

/// instantiates a corresponding `Stdio`
impl From<OwnedFileDescriptorOrHandle> for Stdio {
    fn from(value: OwnedFileDescriptorOrHandle) -> Self {
        value.into_stdio()
    }
}

/// Read and discard up to `n` bytes from `reader`, using a `buf_size` buffer.
///
/// Returns the number of bytes actually read; a value less than `n` means the
/// reader hit EOF first. Reads are retried on [`io::ErrorKind::Interrupted`].
/// This is used to skip over the start of an input that cannot be `seek`ed.
pub fn read_and_discard<R: io::Read>(reader: &mut R, n: u64, buf_size: usize) -> io::Result<u64> {
    use io::Read;
    let mut buf = Vec::new();
    buf.try_reserve(buf_size.min(n as usize))?;
    let mut total = 0u64;
    while total < n {
        let to_read = (n - total).min(buf_size as u64);
        buf.clear();
        match reader.by_ref().take(to_read).read_to_end(&mut buf) {
            Ok(0) => break, // EOF
            Ok(read) => total += read as u64,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::read_and_discard;
    use std::io::Cursor;

    #[test]
    fn discard_within_input() {
        let mut r = Cursor::new(b"abcdefgh".to_vec());
        assert_eq!(read_and_discard(&mut r, 3, 4).unwrap(), 3);
        assert_eq!(r.position(), 3);
    }

    #[test]
    fn discard_stops_at_eof() {
        let mut r = Cursor::new(b"abc".to_vec());
        // Asking for more than is available returns only what was read.
        assert_eq!(read_and_discard(&mut r, 100, 4).unwrap(), 3);
    }

    #[cfg(all(feature = "rustix", not(windows)))]
    #[test]
    fn stdin_raw_is_terminal_matches_isatty() {
        let isatty = unsafe { libc::isatty(libc::STDIN_FILENO) == 1 };
        assert_eq!(super::stdin_raw().is_terminal(), isatty);
    }
}
