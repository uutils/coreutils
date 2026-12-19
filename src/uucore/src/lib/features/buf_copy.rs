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
// TODO(MSRV>=1.102): restrict cfg to Linux kernel and remove `RawReader`.
// <https://github.com/rust-lang/rust/pull/166117>
// We reopened closed stdin as write-only at `.init_array` to catch `EBADF`.
#[cfg(unix)]
pub fn copy_fast(
    src: &mut (impl std::io::Read + AsFd),
    dest: &mut impl AsFd,
) -> std::io::Result<()> {
    use crate::io::{RawReader, RawWriter};
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if crate::pipes::splice_unbounded_auto(src, dest)?.is_ok() {
        return Ok(());
    }
    // fall back on writing "without buffering", or order of output would be wrong
    // unrelated for cp /dev/stdin since cp does not have multiple input? <https://github.com/uutils/coreutils/issues/5186>
    // RawWriter also removes io::copy's specialization e.g. copy_file_range which might use reflink
    std::io::copy(&mut RawReader(src), &mut RawWriter(dest))?;
    Ok(())
}

#[cfg(not(unix))]
pub use std::io::copy as copy_fast;

#[cfg(test)]
#[cfg(unix)] // copy_fast is io::copy on other platforms. nothing to test.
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
}
