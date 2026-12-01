// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore tailable stdlib (stdlib)

use crate::args::Settings;
use crate::chunks::BytesChunkBuffer;
use crate::open_file;
use crate::paths::{HeaderPrinter, MetadataExtTail, PathExtTail, stdout_writer};
use crate::read::ReadAvailable;
use crate::text;
use rustc_hash::{FxBuildHasher, FxHashMap};
use std::collections::hash_map::Keys;
use std::fs::{File, Metadata};
use std::io::{BufReader, BufWriter, Seek, Write};
use std::path::{Path, PathBuf};
use uucore::error::UResult;
use uucore::{show_error, translate_text};

/// Data structure to keep a handle on files to follow.
/// `last` always holds the path/key of the last file that was printed from.
/// The keys of the [`FxHashMap`] can point to an existing file path (normal case),
/// or stdin ("-"), or to a non-existing path (--retry).
/// For existing files, all keys in the [`FxHashMap`] are absolute Paths.
pub struct FileHandling {
    map: FxHashMap<PathBuf, PathData>,
    last: Option<PathBuf>,
    header_printer: HeaderPrinter,
    pub(super) nonblocking: bool,
}

impl FileHandling {
    pub fn from(settings: &Settings) -> Self {
        Self {
            map: FxHashMap::with_capacity_and_hasher(settings.inputs.len(), FxBuildHasher),
            last: None,
            header_printer: HeaderPrinter::new(settings.verbose, false),
            nonblocking: settings.use_nonblocking(),
        }
    }

    /// Wrapper for [`FxHashMap::insert`] using [`Path::canonicalize`]
    pub fn insert(&mut self, k: &Path, v: PathData, update_last: bool) {
        let k = Self::canonicalize_path(k);
        if update_last {
            self.last = Some(k.clone());
        }
        let _ = self.map.insert(k, v);
    }

    /// Wrapper for [`FxHashMap::remove`] using [`Path::canonicalize`]
    pub fn remove(&mut self, k: &Path) -> PathData {
        self.map.remove(&Self::canonicalize_path(k)).unwrap()
    }

    /// Wrapper for [`FxHashMap::get`] using [`Path::canonicalize`]
    pub fn get(&self, k: &Path) -> &PathData {
        self.map.get(&Self::canonicalize_path(k)).unwrap()
    }

    /// Wrapper for [`FxHashMap::get_mut`] using [`Path::canonicalize`]
    pub fn get_mut(&mut self, k: &Path) -> &mut PathData {
        self.map.get_mut(&Self::canonicalize_path(k)).unwrap()
    }

    /// Canonicalize `path` if it is not already an absolute path
    fn canonicalize_path(path: &Path) -> PathBuf {
        if path.is_relative()
            && !path.is_stdin()
            && let Ok(p) = path.canonicalize()
        {
            return p;
        }
        path.to_owned()
    }

    pub fn get_mut_metadata(&mut self, path: &Path) -> Option<&Metadata> {
        self.get_mut(path).metadata.as_ref()
    }

    pub fn keys(&self) -> Keys<'_, PathBuf, PathData> {
        self.map.keys()
    }

    pub fn contains_key(&self, k: &Path) -> bool {
        self.map.contains_key(k)
    }

    pub fn get_last(&self) -> Option<&PathBuf> {
        self.last.as_ref()
    }

    /// Return true if there is only stdin remaining
    pub fn only_stdin_remaining(&self) -> bool {
        self.map.len() == 1 && (self.map.contains_key(Path::new(text::DASH)))
    }

    /// Return true if there is at least one "tailable" path (or stdin) remaining
    pub fn files_remaining(&self) -> bool {
        for path in self.map.keys() {
            if path.is_tailable() || path.is_stdin() {
                return true;
            }
        }
        false
    }

    /// Returns true if there are no files remaining
    pub fn no_files_remaining(&self, settings: &Settings) -> bool {
        self.map.is_empty() || !self.files_remaining() && !settings.retry
    }

    /// Set `reader` to None to indicate that `path` is not an existing file anymore.
    pub fn reset_reader(&mut self, path: &Path) {
        self.get_mut(path).reader = None;
    }

    /// Reopen the file at the monitored `path`
    pub fn update_reader(&mut self, path: &Path) -> UResult<()> {
        // A FIFO without a writer blocks `open`, and this runs on the thread that
        // serves every followed file. Open FIFOs without waiting for a writer.
        let file = open_file(path, true)?;
        #[cfg(unix)]
        if !self.nonblocking {
            use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

            // Without --pid, preserve blocking reads after the nonblocking open.
            let flags = fcntl_getfl(&file).map_err(std::io::Error::from)?;
            fcntl_setfl(&file, flags & !OFlags::NONBLOCK).map_err(std::io::Error::from)?;
        }
        let data = self.get_mut(path);
        data.reader.replace(BufReader::new(file));
        data.symlink = path.is_symlink();
        Ok(())
    }

    /// Reload metadata from `path`, or `metadata`
    pub fn update_metadata(&mut self, path: &Path, metadata: Option<Metadata>) {
        self.get_mut(path).metadata = if metadata.is_some() {
            metadata
        } else {
            path.metadata().ok()
        };
    }

    /// Read new data from `path` and print it to stdout
    pub fn tail_file(
        &mut self,
        path: &Path,
        verbose: bool,
        follow_descriptor: bool,
    ) -> UResult<bool> {
        let mut chunks = BytesChunkBuffer::new(u64::MAX);
        let pd = self.get_mut(path);
        if let Some(reader) = pd.reader.as_mut() {
            if follow_descriptor {
                // A path may now refer to a replacement file. Only the open descriptor
                // can tell us whether the file we are actually reading was truncated.
                let metadata = reader.get_ref().metadata()?;
                if let Some(old) = &pd.metadata
                    && old.got_truncated(&metadata)?
                {
                    show_error!(
                        "{}",
                        translate_text!("tail-status-file-truncated", "file" => pd.display_name)
                    );
                    reader.rewind()?;
                }
                pd.metadata = Some(metadata);
            }
            chunks.fill(&mut ReadAvailable::new(reader))?;
        }
        if chunks.has_data() {
            if self.needs_header(path, verbose) {
                let display_name = self.get(path).display_name.clone();
                self.header_printer.print(display_name.as_str())?;
            }

            let mut writer = BufWriter::new(stdout_writer());
            chunks.write(&mut writer)?;
            writer.flush()?;

            self.last.replace(path.to_owned());
            if !follow_descriptor {
                self.update_metadata(path, None);
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Decide if printing `path` needs a header based on when it was last printed
    pub fn needs_header(&self, path: &Path, verbose: bool) -> bool {
        if verbose {
            if let Some(ref last) = self.last {
                !last.eq(&path)
            } else {
                true
            }
        } else {
            false
        }
    }
}

/// Data structure to keep a handle on the [`BufReader`], [`Metadata`]
/// and the `display_name` (`header_name`) of files that are being followed.
pub struct PathData {
    pub reader: Option<BufReader<File>>,
    pub metadata: Option<Metadata>,
    pub display_name: String,
    /// Whether the path was a symbolic link when it was last opened. Under
    /// `--follow=name`, a link named on the command line is followed to
    /// whatever it points at, while a regular file that turns into a link is
    /// not: its target could be any file.
    pub symlink: bool,
}

impl PathData {
    pub fn new(
        reader: Option<BufReader<File>>,
        metadata: Option<Metadata>,
        display_name: &str,
        symlink: bool,
    ) -> Self {
        Self {
            reader,
            metadata,
            display_name: display_name.to_owned(),
            symlink,
        }
    }
    pub fn from_other_with_path(data: Self, path: &Path, nonblocking: bool) -> Self {
        // Remove old reader
        let old_reader = data.reader;
        let reader = if old_reader.is_some() {
            // Use old reader with the same file descriptor if there is one
            old_reader
        } else if let Ok(file) = open_file(path, nonblocking) {
            // Open new file tail from start
            Some(BufReader::new(file))
        } else {
            // Probably file was renamed/moved or removed again
            None
        };

        let metadata = reader
            .as_ref()
            .and_then(|reader| reader.get_ref().metadata().ok())
            .or_else(|| path.metadata().ok());
        Self::new(
            reader,
            metadata,
            data.display_name.as_str(),
            path.is_symlink(),
        )
    }
}
