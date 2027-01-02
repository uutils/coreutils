// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use crate::platform::open_file_error;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
use std::path::Path;
use uucore::display::Quotable;
use uucore::fs::{FileInformation, create_or_truncate_output_file, infos_refer_to_same_file};
use uucore::translate;

/// Open an output file: create or truncate it when `is_new`, otherwise
/// re-open the file we previously created to append to it.
pub fn open_output_file(input: &OsStr, filename: &OsStr, is_new: bool) -> Result<File> {
    if is_new {
        return create_or_truncate_output_file(filename, |file| is_input(input, file))
            .map_err(|e| open_file_error(filename, e))?
            .ok_or_else(|| would_overwrite_input(filename));
    }
    let file = OpenOptions::new()
        .append(true)
        .open(Path::new(filename))
        .map_err(|_| {
            Error::other(translate!(
                "split-error-unable-to-reopen-file",
                "file" => filename.quote()
            ))
        })?;
    if is_input(input, &file) {
        return Err(would_overwrite_input(filename));
    }
    Ok(file)
}

fn is_input(input: &OsStr, output: &File) -> bool {
    let input_info = if input == "-" {
        FileInformation::from_file(&std::io::stdin())
    } else {
        FileInformation::from_path(Path::new(input), true)
    };
    infos_refer_to_same_file(input_info, FileInformation::from_file(output))
}

fn would_overwrite_input(filename: &OsStr) -> Error {
    Error::other(translate!("error-would-overwrite-input", "file" => filename.quote()))
}
