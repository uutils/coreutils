// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore espidf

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
#[cfg(target_os = "wasi")]
use std::mem::ManuallyDrop;
#[cfg(target_os = "wasi")]
use std::ops::Deref;
#[cfg(all(feature = "rustix", not(windows)))]
use std::os::fd::BorrowedFd;
#[cfg(not(windows))]
use std::os::fd::{AsFd, OwnedFd};
#[cfg(target_os = "wasi")]
use std::os::fd::{AsRawFd, FromRawFd};
#[cfg(windows)]
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::Path;
use std::process::Stdio;

/// Default buffer size.
///
/// This value is copied from `std::sys::io::DEFAULT_BUF_SIZE`.
pub const DEFAULT_BUF_SIZE: usize = if cfg!(target_os = "espidf") {
    512
} else {
    8 * 1024
};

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

/// Stdin without buffering. Unlike [`io::Stdin`], a read error such as EBADF
/// is returned instead of being read as end of file.
#[cfg(all(feature = "rustix", not(windows)))]
pub struct StdinRaw(io::Stdin);
#[cfg(all(feature = "rustix", not(windows)))]
impl StdinRaw {
    pub fn new() -> Self {
        Self(io::stdin())
    }
}
#[cfg(all(feature = "rustix", not(windows)))]
impl Default for StdinRaw {
    fn default() -> Self {
        Self::new()
    }
}
#[cfg(all(feature = "rustix", not(windows)))]
impl io::Read for StdinRaw {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        rustix::io::read(&self.0, b).map_err(Into::into)
    }
}
#[cfg(all(feature = "rustix", not(windows)))]
impl AsFd for StdinRaw {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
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
        Self::try_from(f)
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

/// Borrowed access to file descriptor 1 as a [`File`].
///
/// WASI cannot duplicate descriptors, and no value owns file descriptor 1
/// for the life of the process. This type exposes the descriptor only
/// through [`Deref`], and never runs the inner `File`'s
/// destructor. A caller can read or write through it, but can never take
/// ownership of it and close it by accident.
#[cfg(target_os = "wasi")]
pub struct StdoutFile(ManuallyDrop<File>);

#[cfg(target_os = "wasi")]
impl StdoutFile {
    /// Borrows file descriptor 1 as a `File`.
    pub fn get() -> Self {
        // SAFETY: `ManuallyDrop` keeps this `File` from running its
        // destructor, so this does not create a second owner of
        // descriptor 1.
        let fd = unsafe { OwnedFd::from_raw_fd(io::stdout().as_raw_fd()) };
        Self(ManuallyDrop::new(File::from(fd)))
    }
}

#[cfg(target_os = "wasi")]
impl Deref for StdoutFile {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}


#[cfg(target_os = "wasi")]
impl io::Write for StdoutFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Borrowed access to file descriptor 0 as a [`File`].
///
/// WASI cannot duplicate descriptors, and no value owns file descriptor 0
/// for the life of the process. This type exposes the descriptor only
/// through [`Deref`], and never runs the inner `File`'s
/// destructor. A caller can read through it, but can never take ownership
/// of it and close it by accident.
#[cfg(target_os = "wasi")]
pub struct StdinFile(ManuallyDrop<File>);

#[cfg(target_os = "wasi")]
impl StdinFile {
    /// Borrows file descriptor 0 as a `File`.
    pub fn get() -> Self {
        // SAFETY: `ManuallyDrop` keeps this `File` from running its
        // destructor, so this does not create a second owner of
        // descriptor 0.
        let fd = unsafe { OwnedFd::from_raw_fd(io::stdin().as_raw_fd()) };
        Self(ManuallyDrop::new(File::from(fd)))
    }
}

#[cfg(target_os = "wasi")]
impl Deref for StdinFile {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}


#[cfg(target_os = "wasi")]
impl io::Read for StdinFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

#[cfg(target_os = "wasi")]
impl io::Seek for StdinFile {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        self.0.seek(pos)
    }
}

#[cfg(windows)]
macro_rules! impl_try_from_as_handle {
    ($($ty:ty),* $(,)?) => {
        $(
            impl TryFrom<$ty> for OwnedFileDescriptorOrHandle {
                type Error = io::Error;

                #[inline]
                fn try_from(t: $ty) -> Result<Self, Self::Error> {
                    Ok(Self {
                        fx: t.as_handle().try_clone_to_owned()?,
                    })
                }
            }
        )*
    };
}

#[cfg(windows)]
impl_try_from_as_handle!(File, io::Stdout);

#[cfg(not(windows))]
macro_rules! impl_try_from_as_fd {
    ($($ty:ty),* $(,)?) => {
        $(
            impl TryFrom<$ty> for OwnedFileDescriptorOrHandle {
                type Error = io::Error;

                #[inline]
                fn try_from(value: $ty) -> Result<Self, Self::Error> {
                    Ok(Self {
                        fx: value.as_fd().try_clone_to_owned()?,
                    })
                }
            }
        )*
    };
}

#[cfg(not(windows))]
impl_try_from_as_fd!(File);

// WASI cannot duplicate descriptors.
// Use [`StdoutFile`] instead of `OwnedFileDescriptorOrHandle` there.
#[cfg(all(not(windows), not(target_os = "wasi")))]
impl_try_from_as_fd!(io::Stdout);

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

    #[cfg(target_os = "wasi")]
    #[test]
    fn stdout_file_does_not_close_descriptor_1_on_drop() {
        use super::StdoutFile;

        {
            let _first = StdoutFile::get();
        }

        // Descriptor 1 must still be open here. A `StdoutFile` that
        // incorrectly closed it on drop would make this call fail with
        // `EBADF`.
        StdoutFile::get().metadata().unwrap();
    }

    #[cfg(target_os = "wasi")]
    #[test]
    fn stdin_file_does_not_close_descriptor_0_on_drop() {
        use super::StdinFile;

        {
            let _first = StdinFile::get();
        }

        // Descriptor 0 must still be open here. A `StdinFile` that
        // incorrectly closed it on drop would make this call fail with
        // `EBADF`.
        StdinFile::get().metadata().unwrap();
    }
}
