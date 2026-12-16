// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use uucore::fs::FileInformation;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_NT,
};

/// Cached identity of the output handle so `GetFinalPathNameByHandleW` is
/// only called once per `cat` invocation for stdout.
pub struct OutputIdentity {
    path: Option<PathBuf>,
}

impl OutputIdentity {
    pub fn from_output<O: AsRawHandle>(output: &O) -> Self {
        Self {
            path: get_file_path_from_handle(output),
        }
    }

    /// An unsafe overwrite occurs when the same file is used as both input and output
    /// and the output file is not empty.
    pub fn is_safe_overwrite<I: AsRawHandle, O: AsRawHandle>(&self, input: &I, output: &O) -> bool {
        let Some(output_path) = &self.path else {
            return true;
        };
        if get_file_path_from_handle(input).as_ref() != Some(output_path) {
            return true;
        }
        // Check if the output file is currently empty (earlier operands may have written to it).
        !FileInformation::from_file(output).is_ok_and(|info| info.file_size() > 0)
    }
}

/// Get the file path for a file handle
fn get_file_path_from_handle<F: AsRawHandle>(file: &F) -> Option<PathBuf> {
    let handle = file.as_raw_handle();
    let mut path_buf = vec![0u16; 4096];

    // SAFETY: We should check how many bytes was written to `path_buf`
    // and only read that many bytes from it.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            handle,
            path_buf.as_mut_ptr(),
            path_buf.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_NT,
        )
    };
    if len == 0 {
        return None;
    }
    let path = OsString::from_wide(&path_buf[..len as usize]);
    Some(PathBuf::from(path))
}

#[cfg(test)]
mod tests {
    use crate::platform::windows::OutputIdentity;
    use std::fs::OpenOptions;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_is_safe_overwrite_tracks_output_growth() {
        let empty = NamedTempFile::new().unwrap();
        let other = NamedTempFile::new().unwrap();
        let mut out = OpenOptions::new().write(true).open(&empty).unwrap();
        let out_id = OutputIdentity::from_output(&out);

        // Different file is always safe, and same empty file is safe.
        assert!(out_id.is_safe_overwrite(&other, &out));
        assert!(out_id.is_safe_overwrite(&empty, &out));

        // Once earlier output writes to the file, the cached identity must detect unsafe overwrite.
        out.write_all(b"written").unwrap();
        assert!(!out_id.is_safe_overwrite(&empty, &out));
    }
}
