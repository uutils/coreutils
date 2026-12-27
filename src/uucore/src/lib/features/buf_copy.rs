// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! This module provides replacement for `std::{io,fs}::copy` without specialization for Linux
//! related with reflink, but with splice syscall for better throughput.
//! This module is also used as work around for the limitations of Rust's `fs::copy` which
//! does not handle copying special files (e.g pipes, character/block devices).

#[cfg(unix)]
use std::os::fd::AsFd;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn copy_fast(
    src: &mut (impl std::io::Read + AsFd),
    dest: &mut impl AsFd,
) -> std::io::Result<()> {
    if crate::pipes::splice_unbounded_auto::<false>(src, dest)?.is_err() {
        // fall back on writing "without buffering", or order of output would be wrong
        // unrelated for cp /dev/stdin since cp does not have multiple input? <https://github.com/uutils/coreutils/issues/5186>
        // RawWriter also removes io::copy's specialization e.g. copy_file_range which might use reflink
        std::io::copy(src, &mut crate::io::RawWriter(dest))?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub use std::io::copy as copy_fast;

/// Like [`copy_fast`], but tells whether reading or writing failed.
#[cfg(unix)]
pub fn copy_fast_labeled(
    src: &mut (impl std::io::Read + AsFd),
    dest: &mut (impl std::io::Write + AsFd),
) -> Result<(), crate::io::ReadWriteError> {
    use crate::io::ReadWriteError;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if crate::pipes::splice_unbounded_auto::<false>(src, dest)?.is_ok() {
        return Ok(());
    }
    let mut buf = [0; crate::io::DEFAULT_BUF_SIZE];
    loop {
        match src.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => dest.write_all(&buf[..n]).map_err(ReadWriteError::Write)?,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(ReadWriteError::Read(e)),
        }
    }
}

#[cfg(test)]
#[cfg(any(target_os = "linux", target_os = "android"))] // copy_fast is io::copy on other platforms. nothing to test.
mod tests {
    use super::*;
    use std::fs::File;
    use tempfile::tempdir;

    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom};
    use std::thread;

    use std::io::{Read, Write};

    fn new_temp_file() -> File {
        let temp_dir = tempdir().unwrap();
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(temp_dir.path().join("file.txt"))
            .unwrap()
    }

    #[test]
    fn test_copy_fast() {
        let mut dest_file = new_temp_file();

        let (mut pipe_read, mut pipe_write) = std::io::pipe().unwrap();
        let data = b"Hello, world!";
        let thread = thread::spawn(move || {
            pipe_write.write_all(data).unwrap();
        });
        copy_fast(&mut pipe_read, &mut dest_file).unwrap();
        thread.join().unwrap();

        // We would have been at the end already, so seek again to the start.
        dest_file.seek(SeekFrom::Start(0)).unwrap();

        let mut buf = Vec::new();
        dest_file.read_to_end(&mut buf).unwrap();

        assert_eq!(buf, data);
    }

    #[test]
    fn test_copy_fast_labeled_tells_read_from_write() {
        use crate::io::ReadWriteError;

        // /proc/self/mem opens fine but fails on the first read.
        let mut src = File::open("/proc/self/mem").unwrap();
        let result = copy_fast_labeled(&mut src, &mut new_temp_file());
        assert!(matches!(result, Err(ReadWriteError::Read(_))));

        // A file opened read-only cannot be written to.
        let (mut pipe_read, mut pipe_write) = std::io::pipe().unwrap();
        pipe_write.write_all(b"data").unwrap();
        drop(pipe_write);
        let mut dest = File::open("/dev/null").unwrap();
        let result = copy_fast_labeled(&mut pipe_read, &mut dest);
        assert!(matches!(result, Err(ReadWriteError::Write(_))));
    }
}
