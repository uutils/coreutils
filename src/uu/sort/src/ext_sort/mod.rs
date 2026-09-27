// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! External sort: sort large inputs that may not fit in memory.
//!
//! On most platforms this uses a multi-threaded chunked approach with
//! temporary files. On WASI without threads, a synchronous variant is used
//! instead. The two implementations live in sibling modules and are selected
//! via cfg at the module boundary.

use crate::tmp_dir::TmpPath;
use std::fs::File;
use std::io::Write;

use uucore::error::UResult;

use crate::Line;
use crate::chunks::Chunk;
use crate::merge::WriteableTmpFile;

#[cfg(not(wasi_no_threads))]
mod threaded;
#[cfg(not(wasi_no_threads))]
pub use threaded::ext_sort;

#[cfg(wasi_no_threads)]
mod sync;
#[cfg(wasi_no_threads)]
pub use sync::ext_sort;

/// Write the lines in `chunk` to `file`, separated by `separator`.
/// `compress_prog` is used to optionally compress file contents.
pub(super) fn write<I: WriteableTmpFile>(
    chunk: &Chunk,
    file: (File, TmpPath),
    compress_prog: Option<&str>,
    separator: u8,
) -> UResult<I::Closed> {
    let mut tmp_file = I::create(file, compress_prog)?;
    write_lines(chunk.lines(), tmp_file.as_write(), separator)?;
    tmp_file.finished_writing()
}

fn write_lines<T: Write>(lines: &[Line], writer: &mut T, separator: u8) -> std::io::Result<()> {
    for s in lines {
        writer.write_all(s.line)?;
        writer.write_all(&[separator])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    struct FailingWriter(io::ErrorKind);

    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(self.0))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn write_lines_propagates_write_errors() {
        let lines = [Line {
            line: b"line",
            index: 0,
        }];

        let result = write_lines(
            &lines,
            &mut FailingWriter(io::ErrorKind::StorageFull),
            b'\n',
        );

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::StorageFull);
    }
}
