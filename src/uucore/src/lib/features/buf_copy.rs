// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! This module provides replacement for `std::{io,fs}::copy` without specialization for Linux
//! related with reflink, but with splice syscall for better throughput.
//! This module is also used as work around for the limitations of Rust's `fs::copy` which
//! does not handle copying special files (e.g pipes, character/block devices).

// spell-checker:ignore fallocate OPNOTSUPP NOSYS OCFS

#[cfg(any(target_os = "linux", target_os = "android"))]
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

/// Copy a regular file into a newly created or truncated file, preserving holes
/// when the source filesystem can identify them. Both files must be at offset 0.
#[cfg(unix)]
pub fn copy_regular(
    mut src: &std::fs::File,
    mut dst: &std::fs::File,
    meta: &std::fs::Metadata,
) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt;

    // Avoid extra seeks for dense files. st_blocks counts 512-byte units.
    if meta.blocks() < meta.len() / 512 {
        #[cfg(has_seek_hole)]
        if try_copy_sparse(src, dst, meta.len())? {
            return Ok(());
        }
    }
    copy_fast(&mut src, &mut dst)?;
    Ok(())
}

/// Copy only data extents. Return `false` if the filesystem lacks `SEEK_DATA`
/// and neither file position has changed.
#[cfg(has_seek_hole)]
fn try_copy_sparse(src: &std::fs::File, dst: &std::fs::File, size: u64) -> std::io::Result<bool> {
    use rustix::fs::{SeekFrom, seek};
    use rustix::io::Errno;
    use std::io::ErrorKind;

    // Skipping holes on a device could leave old data in those ranges.
    if !dst.metadata()?.is_file() {
        return Err(Errno::INVAL.into());
    }
    let mut offset = 0;
    while offset < size {
        let data = match seek(src, SeekFrom::Data(offset)) {
            Ok(data) => data,
            // No more data, including a file made entirely of holes.
            Err(Errno::NXIO) => break,
            Err(Errno::INVAL | Errno::NOTSUP) if offset == 0 => return Ok(false),
            Err(err) => return Err(err.into()),
        };
        let hole = seek(src, SeekFrom::Hole(data))?.min(size);
        if data < offset || hole <= data {
            return Err(ErrorKind::InvalidData.into());
        }

        #[cfg(any(target_os = "linux", target_os = "android"))]
        punch_hole(dst, offset, data)?;
        seek(src, SeekFrom::Start(data))?;
        seek(dst, SeekFrom::Start(data))?;
        let len = hole - data;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let copied = crate::pipes::send_n_bytes(src, dst, len)?;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let copied = std::io::copy(&mut std::io::Read::take(src, len), &mut &*dst)?;
        if copied != len {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        offset = hole;
    }
    // A size change can turn a short copy into an apparent trailing hole.
    if src.metadata()?.len() != size {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    // Size a trailing hole last so a partial copy cannot look complete.
    // If the last write reached EOF, resizing can force a flush on XFS.
    if offset < size {
        dst.set_len(size)?;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        punch_hole(dst, offset, size)?;
    }
    Ok(true)
}

/// Release any extra blocks allocated by an earlier write, e.g. on XFS.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn punch_hole(dst: &std::fs::File, start: u64, end: u64) -> std::io::Result<()> {
    use rustix::fs::{FallocateFlags, fallocate};
    use rustix::io::{Errno, retry_on_intr};

    if start >= end {
        return Ok(());
    }
    let flags = FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE;
    match retry_on_intr(|| fallocate(dst, flags, start, end - start)) {
        // OCFS2 may return EINVAL for a small file stored in its inode.
        Ok(()) | Err(Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL) => Ok(()),
        Err(e) => Err(e.into()),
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
    fn sparse_copy_rejects_a_truncated_source() {
        for prefix in [b"".as_slice(), b"data"] {
            let mut src = new_temp_file();
            src.write_all(prefix).unwrap();
            src.rewind().unwrap();
            src.set_len(1024 * 1024).unwrap();
            let meta = src.metadata().unwrap();
            src.set_len(prefix.len() as u64).unwrap();

            // SEEK_DATA reports no more data. Extending the destination to
            // the original size would make the failed copy look complete.
            let dst = new_temp_file();
            let err = copy_regular(&src, &dst, &meta).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);
            assert_eq!(dst.metadata().unwrap().len(), prefix.len() as u64);
        }
    }

    #[test]
    fn sparse_copy_rejects_a_device() {
        let mut src = new_temp_file();
        src.seek(SeekFrom::Start(1024 * 1024)).unwrap();
        src.write_all(b"data").unwrap();
        src.rewind().unwrap();

        // No trailing hole, so a final set_len would not catch this.
        let dst = OpenOptions::new().write(true).open("/dev/null").unwrap();
        let err = copy_regular(&src, &dst, &src.metadata().unwrap()).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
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
