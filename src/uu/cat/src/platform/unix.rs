// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore lseek fstat

use rustix::fs::{OFlags, SeekFrom, Stat, fcntl_getfl, fstat};
use std::os::fd::AsFd;

/// Cached identity of the output file descriptor.
///
/// Only the device and inode are read from the cached `Stat`; if an input
/// matches the same file, `fstat` is re-run on the output to obtain its current
/// size, since earlier operands in the same `cat` invocation may have written
/// to an output file that started empty.
pub struct OutputIdentity {
    stat: Option<Stat>,
}

impl OutputIdentity {
    pub fn from_output<O: AsFd>(output: &O) -> Self {
        // `fstat` returns an error if the file descriptor is closed or invalid.
        Self {
            stat: fstat(output).ok(),
        }
    }

    /// An unsafe overwrite occurs when the same nonempty file is used as both stdin and stdout,
    /// and the file offset of stdin is positioned earlier than that of stdout.
    /// In this scenario, bytes read from stdin are written to a later part of the file
    /// via stdout, which can then be read again by stdin and written again by stdout,
    /// causing an infinite loop and potential file corruption.
    pub fn is_safe_overwrite<I: AsFd, O: AsFd>(&self, input: &I, output: &O) -> bool {
        if self.stat.is_none() {
            return true;
        }
        // `fstat` returns an error if the file descriptor is closed or invalid.
        let Ok(input_stat) = fstat(input) else {
            return true;
        };
        self.is_safe_overwrite_with_stat(input, &input_stat, output)
    }

    /// Same as [`Self::is_safe_overwrite`], reusing an already-fetched `fstat` of `input`.
    pub fn is_safe_overwrite_with_stat<I: AsFd, O: AsFd>(
        &self,
        input: &I,
        input_stat: &Stat,
        output: &O,
    ) -> bool {
        let Some(cached_output_stat) = &self.stat else {
            return true;
        };
        if input_stat.st_dev != cached_output_stat.st_dev
            || input_stat.st_ino != cached_output_stat.st_ino
        {
            return true;
        }
        let Ok(output_stat) = fstat(output) else {
            return true;
        };
        let Ok(file_size) = u64::try_from(output_stat.st_size) else {
            return true;
        };
        if file_size == 0 {
            return true;
        }
        // `seek` returns an error if the file descriptor is closed or it refers to
        // a non-seekable resource (e.g., pipe, socket, or some devices).
        let input_pos = rustix::fs::seek(input, SeekFrom::Current(0)).map(|v| v as i64);
        let output_pos = rustix::fs::seek(output, SeekFrom::Current(0)).map(|v| v as i64);
        if is_appending(output) {
            return input_pos.is_ok_and(|pos| pos >= 0 && (pos as u64) >= file_size);
        }
        let Ok(input_pos) = input_pos else {
            return true;
        };
        let Ok(output_pos) = output_pos else {
            return true;
        };
        input_pos >= output_pos
    }
}

/// Whether the file is opened with the `O_APPEND` flag
fn is_appending<F: AsFd>(file: &F) -> bool {
    let flags = fcntl_getfl(file).unwrap_or(OFlags::empty());
    flags.contains(OFlags::APPEND)
}

#[cfg(test)]
mod tests {
    use crate::platform::unix::{OutputIdentity, is_appending};
    use rustix::fs::fstat;
    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom, Write};
    use tempfile::NamedTempFile;

    #[test]
    fn test_is_appending() {
        let temp_file = NamedTempFile::new().unwrap();
        assert!(!is_appending(&temp_file));

        let read_file = OpenOptions::new().read(true).open(&temp_file).unwrap();
        assert!(!is_appending(&read_file));

        let write_file = OpenOptions::new().write(true).open(&temp_file).unwrap();
        assert!(!is_appending(&write_file));

        let append_file = OpenOptions::new().append(true).open(&temp_file).unwrap();
        assert!(is_appending(&append_file));
    }

    #[test]
    fn test_is_safe_overwrite() {
        // Create two temp files one of which is empty
        let mut empty = NamedTempFile::new().unwrap();
        let mut nonempty = NamedTempFile::new().unwrap();
        nonempty.write_all(b"anything").unwrap();
        nonempty.seek(SeekFrom::Start(0)).unwrap();

        let empty_id = OutputIdentity::from_output(&empty);
        let nonempty_id = OutputIdentity::from_output(&nonempty);

        // Using a different file as input and output does not result in an overwrite
        assert!(nonempty_id.is_safe_overwrite(&empty, &nonempty));

        // Overwriting an empty file is always safe
        assert!(empty_id.is_safe_overwrite(&empty, &empty));

        // Overwriting a nonempty file with itself is safe
        assert!(nonempty_id.is_safe_overwrite(&nonempty, &nonempty));

        // Overwriting an empty file opened in append mode is safe
        let empty_append = OpenOptions::new().append(true).open(&empty).unwrap();
        let empty_append_id = OutputIdentity::from_output(&empty_append);
        assert!(empty_append_id.is_safe_overwrite(&empty, &empty_append));

        // Overwriting a nonempty file opened in append mode is unsafe
        let nonempty_append = OpenOptions::new().append(true).open(&nonempty).unwrap();
        let nonempty_append_id = OutputIdentity::from_output(&nonempty_append);
        assert!(!nonempty_append_id.is_safe_overwrite(&nonempty, &nonempty_append));

        // Overwriting a file opened in write mode is safe
        let mut nonempty_write = OpenOptions::new().write(true).open(&nonempty).unwrap();
        let nonempty_write_id = OutputIdentity::from_output(&nonempty_write);
        assert!(nonempty_write_id.is_safe_overwrite(&nonempty, &nonempty_write));

        // Overwriting a file when the input and output file descriptors are pointing to
        // different offsets is safe if the input offset is further than the output offset
        nonempty_write.seek(SeekFrom::Start(1)).unwrap();
        assert!(nonempty_id.is_safe_overwrite(&nonempty_write, &nonempty));
        assert!(!nonempty_write_id.is_safe_overwrite(&nonempty, &nonempty_write));

        let nonempty_stat = fstat(&nonempty).unwrap();
        assert!(!nonempty_write_id.is_safe_overwrite_with_stat(
            &nonempty,
            &nonempty_stat,
            &nonempty_write
        ));
        assert!(!nonempty_append_id.is_safe_overwrite_with_stat(
            &nonempty,
            &nonempty_stat,
            &nonempty_append
        ));

        // Cached OutputIdentity taken while output was empty must still detect unsafe
        // overwrite after earlier output grows the file.
        let mut grown_out = OpenOptions::new().write(true).open(&empty).unwrap();
        let grown_id = OutputIdentity::from_output(&grown_out);
        grown_out.write_all(b"written by earlier operand").unwrap();
        empty.seek(SeekFrom::Start(0)).unwrap();
        let empty_stat = fstat(&empty).unwrap();
        assert!(!grown_id.is_safe_overwrite_with_stat(&empty, &empty_stat, &grown_out));
    }
}
