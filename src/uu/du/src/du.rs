// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore CLOEXEC Deduper dedupe deduper dirfd FIEMAP fiemap fstatat openat reflinks

use clap::{Arg, ArgAction, ArgMatches, Command, builder::PossibleValue};
use glob::{Pattern, PatternError};
use rustc_hash::FxHashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirEntry, File, Metadata};
use std::io::{self, BufRead, BufReader, Write, stdout};
#[cfg(not(windows))]
use std::os::unix::fs::MetadataExt;
#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::SystemTime;
use uucore::diagnostics::OptionValue;
use uucore::display::{Quotable, print_verbatim};
use uucore::error::{FromIo, UError, UIoError, UResult, USimpleError, set_exit_code};
use uucore::fs::SYMLINK_FOLLOW_LIMIT;
use uucore::fsext::{MetadataTimeField, metadata_get_time};
use uucore::i18n::decimal::locale_grouping_separator;
use uucore::i18n::{UEncoding, get_numeric_locale};
use uucore::line_ending::LineEnding;
use uucore::parser::parse_block_size;
use uucore::parser::parse_glob;
use uucore::parser::parse_size::{ParseSizeError, parse_size_u64};
use uucore::parser::shortcut_value_parser::ShortcutValueParser;
#[cfg(all(unix, not(target_os = "redox")))]
use uucore::safe_traversal::{DirFd, SymlinkBehavior};
use uucore::time::{FormatSystemTimeFallback, format, format_system_time};
use uucore::translate;
use uucore::{format_usage, show, show_error, show_warning};
#[cfg(windows)]
use windows_sys::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_128, FILE_ID_INFO, FILE_STANDARD_INFO, FileIdInfo,
    FileStandardInfo, GetFileInformationByHandleEx,
};

#[cfg(target_os = "linux")]
mod reflink;
#[cfg(target_os = "linux")]
use crate::reflink::ReflinkDeduper;

mod options {
    pub const HELP: &str = "help";
    pub const NULL: &str = "0";
    pub const ALL: &str = "all";
    pub const APPARENT_SIZE: &str = "apparent-size";
    pub const BLOCK_SIZE: &str = "block-size";
    pub const BYTES: &str = "b";
    pub const TOTAL: &str = "c";
    pub const MAX_DEPTH: &str = "d";
    pub const HUMAN_READABLE: &str = "h";
    pub const BLOCK_SIZE_1K: &str = "k";
    pub const COUNT_LINKS: &str = "l";
    pub const BLOCK_SIZE_1M: &str = "m";
    pub const SEPARATE_DIRS: &str = "S";
    pub const SUMMARIZE: &str = "s";
    pub const THRESHOLD: &str = "threshold";
    pub const SI: &str = "si";
    pub const TIME: &str = "time";
    pub const TIME_STYLE: &str = "time-style";
    pub const ONE_FILE_SYSTEM: &str = "one-file-system";
    pub const DEREFERENCE: &str = "dereference";
    pub const DEREFERENCE_ARGS: &str = "dereference-args";
    pub const NO_DEREFERENCE: &str = "no-dereference";
    pub const INODES: &str = "inodes";
    pub const EXCLUDE: &str = "exclude";
    pub const EXCLUDE_FROM: &str = "exclude-from";
    pub const FILES0_FROM: &str = "files0-from";
    pub const VERBOSE: &str = "verbose";
    pub const DEDUPE_REFLINKS: &str = "dedupe-reflinks";
    pub const FILE: &str = "FILE";
}

const POSIX_BLOCK_SIZE: u64 = 512;

struct TraversalOptions {
    all: bool,
    separate_dirs: bool,
    one_file_system: bool,
    dereference: Deref,
    count_links: bool,
    dedupe_reflinks: bool,
    verbose: bool,
    excludes: Vec<Pattern>,
    time: Option<MetadataTimeField>,
}

struct StatPrinter {
    total: bool,
    inodes: bool,
    max_depth: Option<usize>,
    threshold: Option<Threshold>,
    apparent_size: bool,
    size_format: SizeFormat,
    time: Option<MetadataTimeField>,
    time_format: String,
    line_ending: LineEnding,
    summarize: bool,
    separate_dirs: bool,
    total_text: String,
}

#[derive(PartialEq, Clone)]
enum Deref {
    All,
    Args(Vec<PathBuf>),
    None,
}

impl Deref {
    /// Whether `path` is followed when it is a symbolic link.
    fn follows(&self, path: &Path) -> bool {
        match self {
            Self::All => true,
            Self::Args(paths) => paths.contains(&path.to_path_buf()),
            Self::None => false,
        }
    }
}

#[derive(Clone)]
enum SizeFormat {
    HumanDecimal,
    HumanBinary,
    BlockSize(u64, Option<String>),
}

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
struct FileInfo {
    file_id: u128,
    dev_id: u64,
}

struct TraversalState {
    seen_inodes: FxHashSet<FileInfo>,
    #[cfg(target_os = "linux")]
    reflinks: Option<ReflinkDeduper>,
}

impl TraversalState {
    fn new(dedupe_reflinks: bool) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = dedupe_reflinks;
        Self {
            seen_inodes: FxHashSet::default(),
            #[cfg(target_os = "linux")]
            reflinks: dedupe_reflinks.then(ReflinkDeduper::default),
        }
    }

    /// Record `inode` as seen. Returns `false` if it was already recorded.
    fn insert_inode(&mut self, inode: FileInfo) -> bool {
        self.seen_inodes.insert(inode)
    }

    #[cfg(target_os = "linux")]
    fn adjust_reflink_blocks(
        &mut self,
        file: &File,
        expected: FileInfo,
        blocks: u64,
    ) -> io::Result<u64> {
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.dev() != expected.dev_id
            || u128::from(metadata.ino()) != expected.file_id
        {
            return Err(io::Error::other(translate!(
                "du-error-file-changed-during-reflink-scan"
            )));
        }

        self.reflinks.as_mut().map_or(Ok(blocks), |deduper| {
            deduper.adjust(file, expected.dev_id, blocks)
        })
    }
}

struct Stat {
    path: PathBuf,
    size: u64,
    blocks: u64,
    inodes: u64,
    inode: Option<FileInfo>,
    metadata: Metadata,
    latest_time: Option<SystemTime>,
}

#[cfg(target_os = "linux")]
fn open_reflink_file(path: &Path, follow_symlinks: bool) -> io::Result<File> {
    let mut flags = libc::O_NONBLOCK | libc::O_CLOEXEC;
    if !follow_symlinks {
        flags |= libc::O_NOFOLLOW;
    }
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
}

#[cfg(target_os = "linux")]
fn adjust_reflink_blocks_with_open<F>(
    state: &mut TraversalState,
    expected: FileInfo,
    blocks: u64,
    open: F,
) -> io::Result<u64>
where
    F: FnOnce() -> io::Result<File>,
{
    // No allocated blocks means no extents to claim, so skip the open.
    if blocks == 0 {
        return Ok(0);
    }
    let file = match open() {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(blocks),
        Err(error) => return Err(error),
    };
    state.adjust_reflink_blocks(&file, expected, blocks)
}

#[cfg(all(unix, not(target_os = "redox")))]
fn already_reported_error() -> Box<mpsc::SendError<UResult<StatPrintInfo>>> {
    Box::new(mpsc::SendError(Err(USimpleError::new(
        0,
        "Error already handled",
    ))))
}

#[cfg(target_os = "linux")]
fn report_access_error(
    print_tx: &mpsc::Sender<UResult<StatPrintInfo>>,
    path: &Path,
    error: io::Error,
) -> Result<(), Box<mpsc::SendError<UResult<StatPrintInfo>>>> {
    print_tx
        .send(Err(error.map_err_context(
            || translate!("du-error-cannot-access", "path" => path.quote()),
        )))
        .map_err(Box::new)
}

impl Stat {
    fn new(
        path: &Path,
        dir_entry: Option<&DirEntry>,
        options: &TraversalOptions,
    ) -> io::Result<Self> {
        let metadata = if options.dereference.follows(path) {
            // Get metadata, following symbolic links if necessary
            fs::metadata(path)
        } else if let Some(dir_entry) = dir_entry {
            // Get metadata directly from the DirEntry, which is faster on Windows
            dir_entry.metadata()
        } else {
            // Get metadata from the filesystem without following symbolic links
            fs::symlink_metadata(path)
        }?;

        let file_info = get_file_info(path, &metadata);
        let blocks = get_blocks(path, &metadata);
        let latest_time = options
            .time
            .and_then(|time| metadata_get_time(&metadata, time));

        Ok(Self {
            path: path.to_path_buf(),
            size: if metadata.is_dir() { 0 } else { metadata.len() },
            blocks,
            inodes: 1,
            inode: file_info,
            metadata,
            latest_time,
        })
    }

    /// Create a Stat using safe traversal methods with `DirFd` for the root directory
    #[cfg(all(unix, not(target_os = "redox")))]
    fn new_from_dirfd(
        dir_fd: &DirFd,
        full_path: &Path,
        time: Option<MetadataTimeField>,
    ) -> io::Result<Self> {
        // Get metadata for the directory itself using fstat
        let safe_metadata = dir_fd.metadata()?;

        // Create file info from the safe metadata
        let file_info = safe_metadata.file_info();
        #[allow(clippy::unnecessary_cast)]
        let file_info_option = Some(FileInfo {
            file_id: file_info.inode() as u128,
            dev_id: file_info.device() as u64,
        });

        let blocks = safe_metadata.blocks();

        // Create a temporary std::fs::Metadata by reading the same path
        // This is still needed for compatibility but should work since we're dealing with
        // the root path which should be accessible
        let std_metadata = fs::symlink_metadata(full_path)?;
        let latest_time = time.and_then(|time| metadata_get_time(&std_metadata, time));

        Ok(Self {
            path: full_path.to_path_buf(),
            size: if safe_metadata.is_dir() {
                0
            } else {
                safe_metadata.len()
            },
            blocks,
            inodes: 1,
            inode: file_info_option,
            metadata: std_metadata,
            latest_time,
        })
    }
}

#[cfg(not(windows))]
fn get_blocks(_path: &Path, metadata: &Metadata) -> u64 {
    metadata.blocks()
}

// `File::open()` alone cannot open directories on Windows (`CreateFile`
// fails with access denied unless `FILE_FLAG_BACKUP_SEMANTICS` is set), so
// use that flag explicitly to be able to query directories as well as files.
#[cfg(windows)]
fn open_for_query(path: &Path) -> io::Result<File> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

#[cfg(windows)]
fn get_blocks(path: &Path, _metadata: &Metadata) -> u64 {
    let mut size_on_disk = 0;

    // bind file so it stays in scope until end of function
    // if it goes out of scope the handle below becomes invalid
    let Ok(file) = open_for_query(path) else {
        return size_on_disk;
    };

    unsafe {
        let mut file_info: FILE_STANDARD_INFO = core::mem::zeroed();
        let file_info_ptr: *mut FILE_STANDARD_INFO = &raw mut file_info;

        let success = GetFileInformationByHandleEx(
            file.as_raw_handle() as HANDLE,
            FileStandardInfo,
            file_info_ptr.cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        );

        if success != 0 {
            size_on_disk = file_info.AllocationSize as u64;
        }
    }

    size_on_disk / 1024 * 2
}

#[cfg(not(windows))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "fn sig must match on all platforms"
)]
fn get_file_info(_path: &Path, metadata: &Metadata) -> Option<FileInfo> {
    Some(FileInfo {
        file_id: metadata.ino() as u128,
        dev_id: metadata.dev(),
    })
}

#[cfg(windows)]
fn get_file_info(path: &Path, _metadata: &Metadata) -> Option<FileInfo> {
    let mut result = None;

    let Ok(file) = open_for_query(path) else {
        return result;
    };

    unsafe {
        let mut file_info: FILE_ID_INFO = core::mem::zeroed();
        let file_info_ptr: *mut FILE_ID_INFO = &raw mut file_info;

        let success = GetFileInformationByHandleEx(
            file.as_raw_handle() as HANDLE,
            FileIdInfo,
            file_info_ptr.cast(),
            size_of::<FILE_ID_INFO>() as u32,
        );

        if success != 0 {
            result = Some(FileInfo {
                file_id: std::mem::transmute::<FILE_ID_128, u128>(file_info.FileId),
                dev_id: file_info.VolumeSerialNumber,
            });
        }
    }

    result
}

fn read_block_size(
    s: Option<&str>,
    diag_args: Option<&[OsString]>,
) -> UResult<(u64, Option<String>)> {
    let vars = ["DU_BLOCK_SIZE", "BLOCK_SIZE", "BLOCKSIZE"];
    if let Some(s) = s {
        let parsed = s.strip_prefix('\'').unwrap_or(s);
        parse_size_u64(parsed)
            .and_then(|bytes| {
                // A block size of zero is rejected here rather than by the
                // caller, so that it goes through the caret path like every
                // other bad SIZE.
                if bytes == 0 {
                    Err(ParseSizeError::ParseFailure(s.to_string()))
                } else {
                    Ok((bytes, suffix_from_parsed_block_size(s)))
                }
            })
            .map_err(|e| {
                let message = format_error_message(&e, s, options::BLOCK_SIZE);
                e.size_value_error(
                    diag_args,
                    &OptionValue::new(s, 'B', options::BLOCK_SIZE),
                    0,
                    &message,
                    USimpleError::new(1, message.clone()),
                )
            })
    } else {
        for var in vars {
            if let Ok(value) = env::var(var) {
                let parsed = value.strip_prefix('\'').unwrap_or(&value);
                return match parse_size_u64(parsed) {
                    Ok(bytes) if bytes != 0 => Ok((bytes, suffix_from_parsed_block_size(&value))),
                    _ => Ok((parse_block_size::default_block_size(), None)),
                };
            }
        }
        Ok((parse_block_size::default_block_size(), None))
    }
}

fn suffix_from_parsed_block_size(s: &str) -> Option<String> {
    let grouping = s.starts_with('\'');
    let s = s.strip_prefix('\'').unwrap_or(s);
    let mut chars = s.chars();
    let unit = chars.next()?.to_ascii_uppercase();
    if !unit.is_ascii_alphabetic() || unit == 'B' {
        return grouping.then(|| "'".to_string());
    }

    let suffix = match chars.as_str() {
        "" | "D" => unit.to_string(),
        "B" if unit == 'K' => "kB".to_string(),
        suffix => format!("{unit}{suffix}"),
    };
    Some(if grouping {
        format!("'{suffix}")
    } else {
        suffix
    })
}

#[cfg(all(unix, not(target_os = "redox")))]
fn time_from_raw_stat(
    entry_stat: &uucore::safe_traversal::Metadata,
    time: MetadataTimeField,
) -> Option<SystemTime> {
    match time {
        MetadataTimeField::Modification => entry_stat.modified(),
        MetadataTimeField::Access => entry_stat.accessed(),
        MetadataTimeField::Change => entry_stat.changed(),
        MetadataTimeField::Birth => None,
    }
}

#[cfg(all(unix, not(target_os = "redox")))]
// Implement safe_du on Unix (except Redox which lacks full stat support)
// This is done for TOCTOU safety
fn safe_du(
    path: &Path,
    options: &TraversalOptions,
    depth: usize,
    state: &mut TraversalState,
    print_tx: &mpsc::Sender<UResult<StatPrintInfo>>,
    parent_fd: Option<&DirFd>,
    initial_stat: Option<io::Result<Stat>>,
) -> Result<Stat, Box<mpsc::SendError<UResult<StatPrintInfo>>>> {
    // The caller provides an already-computed stat for this entry, which lets us
    // avoid re-stating it here. For subdirectories this saves both a redundant
    // `fstatat` and an expensive full-path `lstat` per directory (the dominant cost
    // when traversing deep trees). The root directory may instead carry an error,
    // in which case we fall back to opening it directly with a DirFd.
    let initial_stat = initial_stat.unwrap_or_else(|| Stat::new(path, None, options));
    let mut my_stat = match initial_stat {
        Ok(mut s) => {
            // For subdirectories the `metadata` field is a cheap placeholder (the
            // parent directory's metadata). It is only consulted by `--time`, so we
            // only pay for a real stat of this entry when time reporting is asked for.
            if options.time.is_some()
                && parent_fd.is_some()
                && let Ok(md) = fs::symlink_metadata(&s.path)
            {
                s.metadata = md;
            }
            s
        }
        Err(_e) => {
            // Only the root path can reach this branch (subdirectories always pass a
            // valid stat). Try using our DirFd method for the root directory.
            match DirFd::open(path, options.dereference.follows(path).into()) {
                Ok(dir_fd) => match Stat::new_from_dirfd(&dir_fd, path, options.time) {
                    Ok(s) => s,
                    Err(e) => {
                        let error = e.map_err_context(
                            || translate!("du-error-cannot-access", "path" => path.quote()),
                        );
                        if let Err(send_error) = print_tx.send(Err(error)) {
                            return Err(Box::new(send_error));
                        }
                        return Err(already_reported_error());
                    }
                },
                Err(e) => {
                    let error = e.map_err_context(
                        || translate!("du-error-cannot-access", "path" => path.quote()),
                    );
                    if let Err(send_error) = print_tx.send(Err(error)) {
                        return Err(Box::new(send_error));
                    }
                    return Err(already_reported_error());
                }
            }
        }
    };
    if !my_stat.metadata.is_dir() {
        #[cfg(target_os = "linux")]
        if options.dedupe_reflinks && my_stat.metadata.is_file() {
            let Some(inode) = my_stat.inode else {
                report_access_error(
                    print_tx,
                    &my_stat.path,
                    io::Error::other(translate!("du-error-unknown-file-identity")),
                )?;
                return Err(already_reported_error());
            };
            let follow_symlinks = match &options.dereference {
                Deref::All => true,
                Deref::Args(paths) => paths.contains(&my_stat.path),
                Deref::None => false,
            };
            let result = adjust_reflink_blocks_with_open(state, inode, my_stat.blocks, || {
                open_reflink_file(&my_stat.path, follow_symlinks)
            });
            match result {
                Ok(blocks) => my_stat.blocks = blocks,
                Err(error) => {
                    report_access_error(print_tx, &my_stat.path, error)?;
                    return Err(already_reported_error());
                }
            }
        }
        return Ok(my_stat);
    }

    // Open the directory using DirFd. A subdirectory is opened with O_NOFOLLOW:
    // it was classified with a no-follow stat, so if it has been swapped for a
    // symlink since then, the open must fail instead of walking into the target.
    let open_result = match parent_fd {
        Some(parent) => parent.open_subdir(
            path.file_name().unwrap_or(path.as_os_str()),
            SymlinkBehavior::NoFollow,
        ),
        None => DirFd::open(path, options.dereference.follows(path).into()),
    };

    let dir_fd = match open_result {
        Ok(fd) => fd,
        Err(e) => {
            print_tx.send(Err(e.map_err_context(
                || translate!("du-error-cannot-read-directory", "path" => path.quote()),
            )))?;
            return Ok(my_stat);
        }
    };

    // Read directory entries
    let mut entries = match dir_fd.read_dir() {
        Ok(entries) => entries,
        Err(e) => {
            print_tx.send(Err(e.map_err_context(
                || translate!("du-error-cannot-read-directory", "path" => path.quote()),
            )))?;
            return Ok(my_stat);
        }
    };
    if options.dedupe_reflinks {
        entries.sort();
    }

    'file_loop: for entry_name in entries {
        const S_IFMT: u32 = 0o170_000;
        const S_IFDIR: u32 = 0o040_000;
        const S_IFLNK: u32 = 0o120_000;
        #[cfg(target_os = "linux")]
        const S_IFREG: u32 = 0o100_000;

        // First get the lstat (without following symlinks) to check if it's a symlink
        let lstat = match dir_fd.stat_at(&entry_name, SymlinkBehavior::NoFollow) {
            Ok(stat) => stat,
            Err(e) => {
                let entry_path = path.join(&entry_name);
                print_tx.send(Err(e.map_err_context(
                    || translate!("du-error-cannot-access", "path" => entry_path.quote()),
                )))?;
                continue;
            }
        };

        // Check if it's a symlink
        #[allow(clippy::unnecessary_cast)]
        let is_symlink = (lstat.st_mode as u32 & S_IFMT) == S_IFLNK;

        // Handle symlinks with -L option
        // For safe traversal with -L, we skip symlinks to directories entirely
        // and let the non-safe traversal handle them at the top level
        if is_symlink && options.dereference == Deref::All {
            // Skip symlinks to directories when using safe traversal with -L
            // They will be handled by regular traversal
            continue;
        }

        #[allow(clippy::unnecessary_cast)]
        let is_dir = (lstat.st_mode as u32 & S_IFMT) == S_IFDIR;
        #[cfg(target_os = "linux")]
        #[allow(clippy::unnecessary_cast)]
        let is_regular = (lstat.st_mode as u32 & S_IFMT) == S_IFREG;
        let entry_stat = lstat;

        #[allow(clippy::unnecessary_cast)]
        let file_info = (entry_stat.st_ino != 0).then_some(FileInfo {
            file_id: entry_stat.st_ino as u128,
            dev_id: entry_stat.st_dev as u64,
        });

        let safe_metadata = uucore::safe_traversal::Metadata::from_stat(entry_stat);
        let latest_time = options
            .time
            .and_then(|time| time_from_raw_stat(&safe_metadata, time));

        // For safe traversal, we need to handle stats differently
        // We can't use std::fs::Metadata since that requires the full path
        let this_stat = if is_dir {
            // For directories, recurse using safe_du
            Stat {
                path: path.join(&entry_name),
                size: 0,
                #[allow(clippy::unnecessary_cast)]
                blocks: entry_stat.st_blocks as u64,
                inodes: 1,
                inode: file_info,
                // We need a fake metadata - create one from symlink_metadata of parent
                // This is a workaround since we can't get real metadata without the full path
                metadata: my_stat.metadata.clone(),
                latest_time,
            }
        } else {
            // For files
            Stat {
                path: path.join(&entry_name),
                #[allow(clippy::unnecessary_cast)]
                size: entry_stat.st_size as u64,
                #[allow(clippy::unnecessary_cast)]
                blocks: entry_stat.st_blocks as u64,
                inodes: 1,
                inode: file_info,
                metadata: my_stat.metadata.clone(),
                latest_time,
            }
        };
        #[cfg(target_os = "linux")]
        let mut this_stat = this_stat;

        // Check excludes
        for pattern in &options.excludes {
            if pattern.matches(&this_stat.path.to_string_lossy())
                || pattern.matches(&entry_name.to_string_lossy())
            {
                if options.verbose {
                    println!(
                        "{}",
                        translate!("du-verbose-ignored", "path" => this_stat.path.quote())
                    );
                }
                continue 'file_loop;
            }
        }

        // Skip anything mounted from another file system, files included.
        // A mount skipped here can still be a later command-line operand.
        if options.one_file_system
            && let (Some(this_inode), Some(my_inode)) = (this_stat.inode, my_stat.inode)
            && this_inode.dev_id != my_inode.dev_id
        {
            continue;
        }

        // Handle inodes
        if let Some(inode) = this_stat.inode
            && !state.insert_inode(inode)
            && !options.count_links
        {
            continue;
        }

        #[cfg(target_os = "linux")]
        if options.dedupe_reflinks && is_regular {
            let Some(inode) = this_stat.inode else {
                report_access_error(
                    print_tx,
                    &this_stat.path,
                    io::Error::other(translate!("du-error-unknown-file-identity")),
                )?;
                continue;
            };
            let result = adjust_reflink_blocks_with_open(state, inode, this_stat.blocks, || {
                dir_fd.open_file_read_at(&entry_name, SymlinkBehavior::NoFollow)
            });
            match result {
                Ok(blocks) => this_stat.blocks = blocks,
                Err(error) => {
                    report_access_error(print_tx, &this_stat.path, error)?;
                    continue;
                }
            }
        }

        // Process directories recursively
        if is_dir {
            // Reuse the stat we already computed for this entry instead of
            // re-stating it inside the recursive call.
            let sub_path = this_stat.path.clone();
            let this_stat = safe_du(
                &sub_path,
                options,
                depth + 1,
                state,
                print_tx,
                Some(&dir_fd),
                Some(Ok(this_stat)),
            )?;

            if !options.separate_dirs {
                my_stat.size += this_stat.size;
                my_stat.blocks += this_stat.blocks;
                my_stat.inodes += this_stat.inodes;
                my_stat.latest_time = match (my_stat.latest_time, this_stat.latest_time) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, None) => a,
                    (None, b) => b,
                }
            }
            print_tx.send(Ok(StatPrintInfo {
                stat: this_stat,
                depth: depth + 1,
                is_dir: true,
            }))?;
        } else {
            my_stat.size += this_stat.size;
            my_stat.blocks += this_stat.blocks;
            my_stat.inodes += 1;
            my_stat.latest_time = match (my_stat.latest_time, this_stat.latest_time) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, None) => a,
                (None, b) => b,
            };
            if options.all {
                print_tx.send(Ok(StatPrintInfo {
                    stat: this_stat,
                    depth: depth + 1,
                    is_dir: false,
                }))?;
            }
        }
    }

    Ok(my_stat)
}

// this takes `my_stat` to avoid having to stat files multiple times.
// Only used on non-Linux platforms
// Regular traversal using std::fs
// Used on non-Linux platforms and as fallback for symlinks on Linux
#[allow(clippy::cognitive_complexity)]
fn du_regular(
    mut my_stat: Stat,
    options: &TraversalOptions,
    depth: usize,
    state: &mut TraversalState,
    print_tx: &mpsc::Sender<UResult<StatPrintInfo>>,
    ancestors: Option<&mut FxHashSet<FileInfo>>,
    symlink_depth: Option<usize>,
) -> Result<Stat, Box<mpsc::SendError<UResult<StatPrintInfo>>>> {
    let mut default_ancestors = FxHashSet::default();
    let ancestors = ancestors.unwrap_or(&mut default_ancestors);
    let symlink_depth = symlink_depth.unwrap_or(0);

    if !my_stat.metadata.is_dir() {
        #[cfg(target_os = "linux")]
        if options.dedupe_reflinks && my_stat.metadata.is_file() {
            let Some(inode) = my_stat.inode else {
                report_access_error(
                    print_tx,
                    &my_stat.path,
                    io::Error::other(translate!("du-error-unknown-file-identity")),
                )?;
                return Err(already_reported_error());
            };
            let result = adjust_reflink_blocks_with_open(state, inode, my_stat.blocks, || {
                open_reflink_file(&my_stat.path, true)
            });
            match result {
                Ok(blocks) => my_stat.blocks = blocks,
                Err(error) => {
                    report_access_error(print_tx, &my_stat.path, error)?;
                    return Err(already_reported_error());
                }
            }
        }
        return Ok(my_stat);
    }

    // Add current directory to ancestors if it's a directory
    let my_inode = if my_stat.metadata.is_dir() {
        my_stat.inode
    } else {
        None
    };

    if let Some(inode) = my_inode {
        ancestors.insert(inode);
    }
    if my_stat.metadata.is_dir() {
        let read = match fs::read_dir(&my_stat.path) {
            Ok(read) => read,
            Err(e) => {
                print_tx.send(Err(e.map_err_context(
                    || translate!("du-error-cannot-read-directory", "path" => my_stat.path.quote()),
                )))?;
                return Ok(my_stat);
            }
        };

        let mut entries = read.collect::<Vec<_>>();
        if options.dedupe_reflinks {
            entries.sort_by_key(|entry| entry.as_ref().ok().map(DirEntry::file_name));
        }

        'file_loop: for f in entries {
            match f {
                Ok(entry) => {
                    let entry_path = entry.path();

                    // Check if this is a symlink when using -L
                    let mut current_symlink_depth = symlink_depth;
                    let is_symlink = match entry.file_type() {
                        Ok(ft) => ft.is_symlink(),
                        Err(_) => false,
                    };

                    if is_symlink && options.dereference == Deref::All {
                        // Increment symlink depth
                        current_symlink_depth += 1;

                        // Check symlink depth limit
                        if current_symlink_depth > SYMLINK_FOLLOW_LIMIT {
                            print_tx.send(Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "Too many levels of symbolic links",
                            ).map_err_context(
                                || translate!("du-error-cannot-access", "path" => entry_path.quote()),
                            )))?;
                            continue 'file_loop;
                        }
                    }

                    match Stat::new(&entry_path, Some(&entry), options) {
                        Ok(this_stat) => {
                            #[cfg(target_os = "linux")]
                            let mut this_stat = this_stat;
                            // Check if symlink with -L points to an ancestor (cycle detection)
                            if is_symlink
                                && options.dereference == Deref::All
                                && this_stat.metadata.is_dir()
                                && let Some(inode) = this_stat.inode
                                && ancestors.contains(&inode)
                            {
                                // This symlink points to an ancestor directory - skip to avoid cycle
                                continue 'file_loop;
                            }

                            // We have an exclude list
                            for pattern in &options.excludes {
                                // Look at all patterns with both short and long paths
                                // if we have 'du foo' but search to exclude 'foo/bar'
                                // we need the full path
                                if pattern.matches(&this_stat.path.to_string_lossy())
                                    || pattern.matches(&entry.file_name().into_string().unwrap())
                                {
                                    // if the directory is ignored, leave early
                                    if options.verbose {
                                        println!(
                                            "{}",
                                            translate!("du-verbose-ignored", "path" => this_stat.path.quote())
                                        );
                                    }
                                    // Go to the next file
                                    continue 'file_loop;
                                }
                            }

                            if options.one_file_system
                                && let (Some(this_inode), Some(my_inode)) =
                                    (this_stat.inode, my_stat.inode)
                                && this_inode.dev_id != my_inode.dev_id
                            {
                                continue;
                            }

                            if let Some(inode) = this_stat.inode
                                && !state.insert_inode(inode)
                                && !options.count_links
                            {
                                continue;
                            }

                            if this_stat.metadata.is_dir() {
                                let this_stat = du_regular(
                                    this_stat,
                                    options,
                                    depth + 1,
                                    state,
                                    print_tx,
                                    Some(ancestors),
                                    Some(current_symlink_depth),
                                )?;

                                if !options.separate_dirs {
                                    my_stat.size += this_stat.size;
                                    my_stat.blocks += this_stat.blocks;
                                    my_stat.inodes += this_stat.inodes;
                                    my_stat.latest_time =
                                        match (my_stat.latest_time, this_stat.latest_time) {
                                            (Some(a), Some(b)) => Some(a.max(b)),
                                            (a, None) => a,
                                            (None, b) => b,
                                        };
                                }
                                print_tx.send(Ok(StatPrintInfo {
                                    stat: this_stat,
                                    depth: depth + 1,
                                    is_dir: true,
                                }))?;
                            } else {
                                #[cfg(target_os = "linux")]
                                if options.dedupe_reflinks && this_stat.metadata.is_file() {
                                    let Some(inode) = this_stat.inode else {
                                        report_access_error(
                                            print_tx,
                                            &this_stat.path,
                                            io::Error::other(translate!(
                                                "du-error-unknown-file-identity"
                                            )),
                                        )?;
                                        continue;
                                    };
                                    let result = adjust_reflink_blocks_with_open(
                                        state,
                                        inode,
                                        this_stat.blocks,
                                        || open_reflink_file(&this_stat.path, true),
                                    );
                                    match result {
                                        Ok(blocks) => this_stat.blocks = blocks,
                                        Err(error) => {
                                            report_access_error(print_tx, &this_stat.path, error)?;
                                            continue;
                                        }
                                    }
                                }

                                my_stat.size += this_stat.size;
                                my_stat.blocks += this_stat.blocks;
                                my_stat.inodes += 1;
                                my_stat.latest_time =
                                    match (my_stat.latest_time, this_stat.latest_time) {
                                        (Some(a), Some(b)) => Some(a.max(b)),
                                        (a, None) => a,
                                        (None, b) => b,
                                    };
                                if options.all {
                                    print_tx.send(Ok(StatPrintInfo {
                                        stat: this_stat,
                                        depth: depth + 1,
                                        is_dir: false,
                                    }))?;
                                }
                            }
                        }
                        Err(e) => {
                            print_tx.send(Err(e.map_err_context(
                                    || translate!("du-error-cannot-access", "path" => entry_path.quote()),
                                )))?;
                        }
                    }
                }
                Err(error) => print_tx.send(Err(error.into()))?,
            }
        }
    }

    // Remove current directory from ancestors before returning
    if let Some(inode) = my_inode {
        ancestors.remove(&inode);
    }

    Ok(my_stat)
}

#[derive(Debug, thiserror::Error)]
enum DuError {
    #[error("{}", translate!("du-error-invalid-max-depth", "depth" => _0.quote()))]
    InvalidMaxDepthArg(String),

    #[error("{}", translate!("du-error-summarize-depth-conflict", "depth" => _0.maybe_quote()))]
    SummarizeDepthConflict(String),

    #[error("{}", translate!("du-error-invalid-time-style", "style" => _0.quote(), "help" => uucore::execution_phrase()))]
    InvalidTimeStyleArg(String),

    #[error("{}", translate!("du-error-invalid-glob", "error" => _0))]
    InvalidGlob(PatternError),

    #[error("{0}")]
    ExcludeFromRead(Box<UIoError>),
}

impl UError for DuError {
    fn usage(&self) -> bool {
        // GNU points at --help for a bad --max-depth argument.
        matches!(self, Self::InvalidMaxDepthArg(_) | Self::ExcludeFromRead(_))
    }
}

/// Read a file and return each line in a vector of String
fn file_as_vec(filename: impl AsRef<Path>) -> io::Result<Vec<String>> {
    let buf: Box<dyn BufRead> = if filename.as_ref() == Path::new("-") {
        Box::new(io::stdin().lock())
    } else {
        Box::new(BufReader::new(File::open(filename)?))
    };
    buf.lines().collect()
}

/// Given the `--exclude-from` and/or `--exclude` arguments, returns the globset lists
/// to ignore the files
fn build_exclude_patterns(matches: &ArgMatches) -> UResult<Vec<Pattern>> {
    let exclude_from_iterator = matches
        .get_many::<String>(options::EXCLUDE_FROM)
        .unwrap_or_default()
        .map(|f| {
            file_as_vec(f).map_err(|e| {
                DuError::ExcludeFromRead(e.map_err_context(|| f.maybe_quote().to_string()))
            })
        })
        .collect::<Result<Vec<Vec<String>>, _>>()?
        .into_iter()
        .flatten();

    let excludes_iterator = matches
        .get_many::<String>(options::EXCLUDE)
        .unwrap_or_default()
        .cloned();

    let mut exclude_patterns = Vec::new();
    for f in excludes_iterator.chain(exclude_from_iterator) {
        if matches.get_flag(options::VERBOSE) {
            println!(
                "{}",
                translate!("du-verbose-adding-to-exclude-list", "pattern" => f)
            );
        }
        let glob = parse_glob::from_str(&f).map_err(DuError::InvalidGlob)?;
        exclude_patterns.push(glob);
    }
    Ok(exclude_patterns)
}

struct StatPrintInfo {
    stat: Stat,
    depth: usize,
    /// Real directory bit; safe traversal leaves a placeholder metadata on children.
    is_dir: bool,
}

/// Add the locale grouping requested by a leading apostrophe in SIZE.
fn format_block_count(blocks: u64, grouping: bool) -> Vec<u8> {
    if !grouping {
        return blocks.to_string().into_bytes();
    }

    let digits = blocks.to_string();
    let separator = locale_grouping_separator();
    if separator.is_empty() || digits.len() < 4 {
        return digits.into_bytes();
    }

    let separator = if get_numeric_locale().1 == UEncoding::Ascii && separator == "\u{202f}" {
        &b"\xa0"[..]
    } else {
        separator.as_bytes()
    };
    let first_group = match digits.len() % 3 {
        0 => 3,
        n => n,
    };
    let mut grouped = Vec::with_capacity(digits.len() + separator.len());
    grouped.extend_from_slice(&digits.as_bytes()[..first_group]);
    for chunk in digits.as_bytes()[first_group..].chunks(3) {
        grouped.extend_from_slice(separator);
        grouped.extend_from_slice(chunk);
    }
    grouped
}

impl StatPrinter {
    fn choose_size(&self, stat: &Stat) -> u64 {
        if self.inodes {
            stat.inodes
        } else if self.apparent_size {
            stat.size
        } else {
            // The st_blocks field indicates the number of blocks allocated to the file,
            // in POSIX_BLOCK_SIZE-byte units.
            // See: http://linux.die.net/man/2/stat
            stat.blocks * POSIX_BLOCK_SIZE
        }
    }

    fn print_stats(&self, rx: &mpsc::Receiver<UResult<StatPrintInfo>>) -> UResult<()> {
        let mut grand_total = 0;
        // Depth 0 already includes children, except with --separate-dirs.
        let count_separate_dirs = self.total && self.separate_dirs;
        // Total time starts at 1970-01-01 and moves forward only.
        let track_total_time = self.total && self.time.is_some();
        let mut grand_time = SystemTime::UNIX_EPOCH;
        while let Ok(received) = rx.recv() {
            match received {
                Ok(stat_info) => {
                    let size = self.choose_size(&stat_info.stat);

                    if stat_info.depth == 0 || (count_separate_dirs && stat_info.is_dir) {
                        grand_total += size;
                    }
                    if track_total_time && let Some(time) = stat_info.stat.latest_time {
                        grand_time = grand_time.max(time);
                    }

                    if !self
                        .threshold
                        .is_some_and(|threshold| threshold.should_exclude(size))
                        && self
                            .max_depth
                            .is_none_or(|max_depth| stat_info.depth <= max_depth)
                        && (!self.summarize || stat_info.depth == 0)
                    {
                        self.print_stat(&stat_info.stat, size)?;
                    }
                }
                Err(e) => show!(e),
            }
        }

        if self.total {
            let time = track_total_time.then_some(grand_time);
            self.write_size_and_time(grand_total, time)?;
            write!(stdout(), "{}{}", self.total_text, self.line_ending)?;
        }

        Ok(())
    }

    fn convert_size(&self, size: u64) -> Vec<u8> {
        match &self.size_format {
            SizeFormat::HumanDecimal => uucore::format::human::human_readable(
                size,
                uucore::format::human::SizeFormat::Decimal,
            )
            .into_bytes(),
            SizeFormat::HumanBinary => uucore::format::human::human_readable(
                size,
                uucore::format::human::SizeFormat::Binary,
            )
            .into_bytes(),
            SizeFormat::BlockSize(block_size, suffix) => {
                if self.inodes {
                    // we ignore block size (-B) with --inodes
                    format_block_count(size, suffix.as_deref().is_some_and(|s| s.starts_with('\'')))
                } else {
                    let blocks = size.div_ceil(*block_size);
                    let mut blocks = format_block_count(
                        blocks,
                        suffix.as_deref().is_some_and(|s| s.starts_with('\'')),
                    );
                    if let Some(suffix) = suffix {
                        blocks.extend_from_slice(
                            suffix.strip_prefix('\'').unwrap_or(suffix).as_bytes(),
                        );
                    }
                    blocks
                }
            }
        }
    }

    fn print_stat(&self, stat: &Stat, size: u64) -> UResult<()> {
        self.write_size_and_time(size, stat.latest_time)?;
        print_verbatim(&stat.path)?;
        write!(stdout(), "{}", self.line_ending)?;

        Ok(())
    }

    fn write_size_and_time(&self, size: u64, time: Option<SystemTime>) -> UResult<()> {
        stdout().write_all(&self.convert_size(size))?;
        write!(stdout(), "\t")?;

        if self.time.is_some() {
            if let Some(time) = time {
                format_system_time(
                    &mut stdout(),
                    time,
                    &self.time_format,
                    FormatSystemTimeFallback::IntegerError,
                )?;
                write!(stdout(), "\t")?;
            } else {
                write!(stdout(), "???\t")?;
            }
        }

        Ok(())
    }
}

/// Read file paths from the specified file, separated by null characters
fn read_files_from(file_name: &OsStr) -> io::Result<Vec<PathBuf>> {
    let reader: Box<dyn BufRead> = if file_name == "-" {
        // Read from standard input
        Box::new(BufReader::new(io::stdin()))
    } else {
        // First, check if the file_name is a directory
        let path = PathBuf::from(file_name);
        if path.is_dir() {
            return Err(io::Error::other(
                translate!("du-error-read-error-is-directory", "file" => file_name.maybe_quote()),
            ));
        }

        // Attempt to open the file and handle the error if it does not exist
        match File::open(file_name) {
            Ok(file) => Box::new(BufReader::new(file)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(io::Error::other(
                    translate!("du-error-cannot-open-for-reading", "file" => file_name.quote()),
                ));
            }
            Err(e) => return Err(e),
        }
    };

    let mut paths = Vec::new();

    for (i, line) in reader.split(b'\0').enumerate() {
        let path = line?;

        if path.is_empty() {
            let line_number = i + 1;
            show_error!(
                "{}",
                translate!("du-error-invalid-zero-length-file-name", "file" => file_name.maybe_quote(), "line" => line_number)
            );
            set_exit_code(1);
        } else if path == b"-" && file_name == "-" {
            show_error!("{}", translate!("du-error-hyphen-file-name-not-allowed"));
            set_exit_code(1);
        } else {
            // Do not deduplicate here: GNU du processes every entry and
            // relies on inode-based deduplication during traversal (which is
            // disabled by --count-links). Deduplicating by name would, e.g.,
            // collapse repeated missing files into a single error.
            paths.push(PathBuf::from(uucore::os_str_from_bytes(&path).unwrap()));
        }
    }

    Ok(paths)
}

fn get_size_format_flag_arg_index_if_present(matches: &ArgMatches, arg: &str) -> Option<usize> {
    if let Some(clap::parser::ValueSource::CommandLine) = matches.value_source(arg) {
        matches
            .indices_of(arg)
            .and_then(|mut indices| indices.next_back())
    } else {
        None
    }
}

fn parse_size_format(matches: &ArgMatches, diag_args: Option<&[OsString]>) -> UResult<SizeFormat> {
    // `read_block_size` falls back to the environment and rejects a zero block
    // size itself, so that the caret can point at the offending value.
    let (block_size, suffix) = read_block_size(
        matches
            .get_one::<String>(options::BLOCK_SIZE)
            .map(AsRef::as_ref),
        diag_args,
    )?;
    let block_size_value_or_default_fallback = SizeFormat::BlockSize(block_size, suffix);
    let candidates = [
        (
            SizeFormat::BlockSize(1, None),
            get_size_format_flag_arg_index_if_present(matches, options::BYTES),
        ),
        (
            SizeFormat::BlockSize(1024, None),
            get_size_format_flag_arg_index_if_present(matches, options::BLOCK_SIZE_1K),
        ),
        (
            SizeFormat::BlockSize(1024 * 1024, None),
            get_size_format_flag_arg_index_if_present(matches, options::BLOCK_SIZE_1M),
        ),
        (
            SizeFormat::HumanBinary,
            get_size_format_flag_arg_index_if_present(matches, options::HUMAN_READABLE),
        ),
        (
            SizeFormat::HumanDecimal,
            get_size_format_flag_arg_index_if_present(matches, options::SI),
        ),
        (
            block_size_value_or_default_fallback.clone(),
            get_size_format_flag_arg_index_if_present(matches, options::BLOCK_SIZE),
        ),
    ];

    Ok(candidates
        .into_iter()
        .filter(|(_, idx)| idx.is_some())
        .max_by_key(|&(_, idx)| idx.unwrap_or(0))
        .map(|(size_format, _)| size_format)
        .unwrap_or(block_size_value_or_default_fallback))
}

#[uucore::main]
#[allow(clippy::cognitive_complexity)]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    // The arguments are kept for the caret in SIZE diagnostics, which echoes
    // the command line.
    let (matches, diag_args) = uucore::clap_localization::handle_clap_result_with_diagnostics(
        uu_app(),
        args.collect(),
        1,
    )?;

    #[cfg(not(target_os = "linux"))]
    if matches.get_flag(options::DEDUPE_REFLINKS) {
        return Err(USimpleError::new(
            1,
            translate!("du-error-dedupe-reflinks-not-supported"),
        ));
    }

    let summarize = matches.get_flag(options::SUMMARIZE);

    let count_links = matches.get_flag(options::COUNT_LINKS);

    let max_depth = parse_depth(
        matches
            .get_one::<String>(options::MAX_DEPTH)
            .map(String::as_str),
        summarize,
    )?;

    let files = if let Some(file_from) = matches.get_one::<OsString>(options::FILES0_FROM) {
        if let Some(file) = matches.get_one::<OsString>(options::FILE) {
            return Err(
                io::Error::other(translate!("du-error-extra-operand-with-files0-from",
                    "file" => file.quote()
                ))
                .into(),
            );
        }

        read_files_from(file_from)?
    } else if let Some(files) = matches.get_many::<OsString>(options::FILE) {
        // Do not deduplicate by name: GNU du processes every operand and relies
        // on inode-based deduplication during traversal (disabled by
        // --count-links), so repeated missing files are reported once each.
        files.map(PathBuf::from).collect()
    } else {
        vec![PathBuf::from(".")]
    };

    let time = matches.contains_id(options::TIME).then(|| {
        matches
            .get_one::<String>(options::TIME)
            .map_or(MetadataTimeField::Modification, |s| s.as_str().into())
    });

    let size_format = parse_size_format(&matches, diag_args.as_deref())?;

    let inodes = matches.get_flag(options::INODES);
    let apparent_size =
        matches.get_flag(options::APPARENT_SIZE) || matches.get_flag(options::BYTES);

    let traversal_options = TraversalOptions {
        all: matches.get_flag(options::ALL),
        separate_dirs: matches.get_flag(options::SEPARATE_DIRS),
        one_file_system: matches.get_flag(options::ONE_FILE_SYSTEM),
        dereference: if matches.get_flag(options::DEREFERENCE) {
            Deref::All
        } else if matches.get_flag(options::DEREFERENCE_ARGS) {
            // We don't care about the cost of cloning as it is rarely used
            Deref::Args(files.clone())
        } else {
            Deref::None
        },
        count_links,
        dedupe_reflinks: matches.get_flag(options::DEDUPE_REFLINKS),
        verbose: matches.get_flag(options::VERBOSE),
        excludes: build_exclude_patterns(&matches)?,
        time,
    };

    let time_format = if time.is_some() {
        parse_time_style(matches.get_one::<String>("time-style"))?
    } else {
        format::LONG_ISO.to_string()
    };

    let stat_printer = StatPrinter {
        max_depth,
        size_format,
        summarize,
        total: matches.get_flag(options::TOTAL),
        inodes,
        threshold: matches
            .get_one::<String>(options::THRESHOLD)
            .map(|s| {
                parse_threshold(s).map_err(|(e, size_at)| {
                    let message = format_error_message(&e, s, options::THRESHOLD);
                    e.size_value_error(
                        diag_args.as_deref(),
                        &OptionValue::new(s, 't', options::THRESHOLD),
                        size_at,
                        &message,
                        USimpleError::new(1, message.clone()),
                    )
                })
            })
            .transpose()?,
        apparent_size,
        time,
        time_format,
        line_ending: LineEnding::from_zero_flag(matches.get_flag(options::NULL)),
        separate_dirs: matches.get_flag(options::SEPARATE_DIRS),
        total_text: translate!("du-total"),
    };

    if inodes && apparent_size {
        show_warning!(
            "{}",
            translate!("du-warning-apparent-size-ineffective-with-inodes")
        );
    }

    // Use separate thread to print output, so we can print finished results while computation is still running
    let (print_tx, rx) = mpsc::channel::<UResult<StatPrintInfo>>();
    let printing_thread = thread::spawn(move || stat_printer.print_stats(&rx));

    // Check existence of path provided in argument
    let mut state = TraversalState::new(traversal_options.dedupe_reflinks);

    'loop_file: for path in files {
        // Skip if we don't want to ignore anything
        if !&traversal_options.excludes.is_empty() {
            let path_string = path.to_string_lossy();
            for pattern in &traversal_options.excludes {
                if pattern.matches(&path_string) {
                    // if the directory is ignored, leave early
                    if traversal_options.verbose {
                        println!(
                            "{}",
                            translate!("du-verbose-ignored", "path" => path_string.quote())
                        );
                    }
                    continue 'loop_file;
                }
            }
        }

        // Determine which traversal method to use
        #[cfg(all(unix, not(target_os = "redox")))]
        let use_safe_traversal = traversal_options.dereference != Deref::All;
        #[cfg(not(all(unix, not(target_os = "redox"))))]
        let use_safe_traversal = false;

        // Pre-populate seen_inodes with the starting directory to detect cycles
        let stat = Stat::new(&path, None, &traversal_options);
        if let Ok(stat) = stat.as_ref()
            && let Some(inode) = stat.inode
            && !traversal_options.count_links
            && !state.insert_inode(inode)
        {
            continue 'loop_file;
        }

        if use_safe_traversal {
            // Use safe traversal (Unix except Redox, when not using -L)
            #[cfg(all(unix, not(target_os = "redox")))]
            {
                match safe_du(
                    &path,
                    &traversal_options,
                    0,
                    &mut state,
                    &print_tx,
                    None,
                    Some(stat),
                ) {
                    Ok(stat) => {
                        let is_dir = stat.metadata.is_dir();
                        print_tx
                            .send(Ok(StatPrintInfo {
                                stat,
                                depth: 0,
                                is_dir,
                            }))
                            .map_err(|e| USimpleError::new(1, e.to_string()))?;
                    }
                    Err(e) => {
                        // Check if this is our "already handled" error
                        if let mpsc::SendError(Err(simple_error)) = e.as_ref()
                            && simple_error.code() == 0
                        {
                            // Error already handled, continue to next file
                            continue 'loop_file;
                        }
                        return Err(USimpleError::new(1, e.to_string()));
                    }
                }
            }
        } else {
            // Use regular traversal (non-Linux or when -L is used)
            if let Ok(stat) = stat {
                match du_regular(
                    stat,
                    &traversal_options,
                    0,
                    &mut state,
                    &print_tx,
                    None,
                    None,
                ) {
                    Ok(stat) => {
                        let is_dir = stat.metadata.is_dir();
                        print_tx
                            .send(Ok(StatPrintInfo {
                                stat,
                                depth: 0,
                                is_dir,
                            }))
                            .map_err(|e| USimpleError::new(1, e.to_string()))?;
                    }
                    Err(e) => {
                        if let mpsc::SendError(Err(simple_error)) = e.as_ref()
                            && simple_error.code() == 0
                        {
                            continue 'loop_file;
                        }
                        return Err(USimpleError::new(1, e.to_string()));
                    }
                }
            } else {
                #[cfg(unix)]
                let error_msg = translate!("du-error-cannot-access", "path" => path.quote());
                #[cfg(not(unix))]
                let error_msg =
                    translate!("du-error-cannot-access-no-such-file", "path" => path.quote());

                print_tx
                    .send(Err(USimpleError::new(1, error_msg)))
                    .map_err(|e| USimpleError::new(1, e.to_string()))?;
            }
        }
    }

    drop(print_tx);

    printing_thread
        .join()
        .map_err(|_| USimpleError::new(1, translate!("du-error-printing-thread-panicked")))??;

    Ok(())
}

// Parse --time-style argument, falling back to environment variable if necessary.
fn parse_time_style(s: Option<&String>) -> UResult<String> {
    let s = match s {
        Some(s) => Some(s.into()),
        None => {
            match env::var("TIME_STYLE") {
                // Per GNU manual, strip `posix-` if present, ignore anything after a newline if
                // the string starts with +, and ignore "locale".
                Ok(s) => {
                    let s = s.strip_prefix("posix-").unwrap_or(s.as_str());
                    // `s` can be empty here (e.g. TIME_STYLE=posix-), so test the
                    // prefix instead of unwrapping the first char.
                    let s = if s.starts_with('+') {
                        s.split('\n').next().unwrap()
                    } else {
                        s
                    };
                    match s {
                        "locale" => None,
                        _ => Some(s.to_string()),
                    }
                }
                Err(_) => None,
            }
        }
    };
    match s {
        Some(s) => match s.as_ref() {
            "full-iso" => Ok(format::FULL_ISO.to_string()),
            "long-iso" => Ok(format::LONG_ISO.to_string()),
            "iso" => Ok(format::ISO.to_string()),
            _ => match s.strip_prefix('+') {
                Some(rest) => Ok(rest.to_string()),
                None => Err(DuError::InvalidTimeStyleArg(s).into()),
            },
        },
        None => Ok(format::LONG_ISO.to_string()),
    }
}

/// Parse `--max-depth` like a C integer with base from the prefix (`0x`, `0b`, `0`),
/// allowing leading blanks and a sign; the value must fit `0..=i64::MAX`.
fn parse_depth_value(s: &str) -> Option<usize> {
    let s = s.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (radix, digits) = if let Some(hex) = s.strip_prefix("0x").or(s.strip_prefix("0X")) {
        (16, hex)
    } else if let Some(bin) = s.strip_prefix("0b").or(s.strip_prefix("0B")) {
        (2, bin)
    } else if s.len() > 1 && s.starts_with('0') {
        (8, &s[1..])
    } else {
        (10, s)
    };
    // `from_str_radix` takes a sign of its own, so check the digits first.
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    let depth = u64::from_str_radix(digits, radix)
        .ok()
        .filter(|&depth| i64::try_from(depth).is_ok() && (!negative || depth == 0))?;
    // A depth beyond what usize holds is as good as no limit.
    Some(usize::try_from(depth).unwrap_or(usize::MAX))
}

fn parse_depth(max_depth_str: Option<&str>, summarize: bool) -> UResult<Option<usize>> {
    let max_depth = max_depth_str.and_then(parse_depth_value);
    match (max_depth_str, max_depth) {
        (Some(s), None) => Err(DuError::InvalidMaxDepthArg(s.into()).into()),
        // Like GNU, -s with a depth of 0 only says they are the same thing.
        (Some(_), Some(0)) if summarize => {
            show_warning!("{}", translate!("du-warning-summarize-same-as-depth-zero"));
            Ok(max_depth)
        }
        (Some(s), Some(_)) if summarize => Err(DuError::SummarizeDepthConflict(s.into()).into()),
        (Some(_), Some(_)) | (None, _) => Ok(max_depth),
    }
}

pub fn uu_app() -> Command {
    Command::new("du")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("du-about"))
        .after_help(translate!("du-after-help"))
        .override_usage(format_usage(&translate!("du-usage")))
        .infer_long_args(true)
        .disable_help_flag(true)
        .arg(
            Arg::new(options::HELP)
                .long(options::HELP)
                .help(translate!("du-help-print-help"))
                .action(ArgAction::Help),
        )
        .arg(
            Arg::new(options::ALL)
                .short('a')
                .long(options::ALL)
                .help(translate!("du-help-all"))
                .conflicts_with(options::SUMMARIZE)
                .overrides_with(options::ALL)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::APPARENT_SIZE)
                .short('A')
                .long(options::APPARENT_SIZE)
                .help(translate!("du-help-apparent-size"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::APPARENT_SIZE),
        )
        .arg(
            Arg::new(options::BLOCK_SIZE)
                .short('B')
                .long(options::BLOCK_SIZE)
                .value_name("SIZE")
                .help(translate!("du-help-block-size"))
                .overrides_with(options::BLOCK_SIZE),
        )
        .arg(
            Arg::new(options::BYTES)
                .short('b')
                .long("bytes")
                .help(translate!("du-help-bytes"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::BYTES),
        )
        .arg(
            Arg::new(options::TOTAL)
                .long("total")
                .short('c')
                .help(translate!("du-help-total"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::TOTAL),
        )
        .arg(
            Arg::new(options::MAX_DEPTH)
                .short('d')
                .long("max-depth")
                .value_name("N")
                .help(translate!("du-help-max-depth"))
                // Accept a negative depth so it is rejected by us, not by clap.
                .allow_hyphen_values(true)
                .overrides_with(options::MAX_DEPTH),
        )
        .arg(
            Arg::new(options::HUMAN_READABLE)
                .long("human-readable")
                .short('h')
                .help(translate!("du-help-human-readable"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::HUMAN_READABLE),
        )
        .arg(
            Arg::new(options::INODES)
                .long(options::INODES)
                .help(translate!("du-help-inodes"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::INODES),
        )
        .arg(
            Arg::new(options::BLOCK_SIZE_1K)
                .short('k')
                .help(translate!("du-help-block-size-1k"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::BLOCK_SIZE_1K),
        )
        .arg(
            Arg::new(options::COUNT_LINKS)
                .short('l')
                .long("count-links")
                .help(translate!("du-help-count-links"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::COUNT_LINKS),
        )
        .arg(
            Arg::new(options::DEREFERENCE)
                .short('L')
                .long(options::DEREFERENCE)
                .help(translate!("du-help-dereference"))
                .action(ArgAction::SetTrue)
                .overrides_with_all([
                    options::DEREFERENCE,
                    options::DEREFERENCE_ARGS,
                    options::NO_DEREFERENCE,
                ]),
        )
        .arg(
            Arg::new(options::DEREFERENCE_ARGS)
                .short('D')
                .visible_short_alias('H')
                .long(options::DEREFERENCE_ARGS)
                .help(translate!("du-help-dereference-args"))
                .action(ArgAction::SetTrue)
                .overrides_with_all([
                    options::DEREFERENCE,
                    options::DEREFERENCE_ARGS,
                    options::NO_DEREFERENCE,
                ]),
        )
        .arg(
            Arg::new(options::NO_DEREFERENCE)
                .short('P')
                .long(options::NO_DEREFERENCE)
                .help(translate!("du-help-no-dereference"))
                .overrides_with_all([
                    options::DEREFERENCE,
                    options::DEREFERENCE_ARGS,
                    options::NO_DEREFERENCE,
                ])
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::BLOCK_SIZE_1M)
                .short('m')
                .help(translate!("du-help-block-size-1m"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::BLOCK_SIZE_1M),
        )
        .arg(
            Arg::new(options::NULL)
                .short('0')
                .long("null")
                .help(translate!("du-help-null"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::NULL),
        )
        .arg(
            Arg::new(options::SEPARATE_DIRS)
                .short('S')
                .long("separate-dirs")
                .help(translate!("du-help-separate-dirs"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::SEPARATE_DIRS),
        )
        .arg(
            Arg::new(options::SUMMARIZE)
                .short('s')
                .long("summarize")
                .help(translate!("du-help-summarize"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::SUMMARIZE),
        )
        .arg(
            Arg::new(options::SI)
                .long(options::SI)
                .help(translate!("du-help-si"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::SI),
        )
        .arg(
            Arg::new(options::ONE_FILE_SYSTEM)
                .short('x')
                .long(options::ONE_FILE_SYSTEM)
                .help(translate!("du-help-one-file-system"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::ONE_FILE_SYSTEM),
        )
        .arg(
            Arg::new(options::THRESHOLD)
                .short('t')
                .long(options::THRESHOLD)
                .value_name("SIZE")
                .num_args(1)
                .allow_hyphen_values(true)
                .help(translate!("du-help-threshold"))
                .overrides_with(options::THRESHOLD),
        )
        .arg(
            Arg::new(options::VERBOSE)
                .short('v')
                .long("verbose")
                .help(translate!("du-help-verbose"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::VERBOSE),
        )
        .arg(
            Arg::new(options::DEDUPE_REFLINKS)
                .long(options::DEDUPE_REFLINKS)
                .help(translate!("du-help-dedupe-reflinks"))
                .action(ArgAction::SetTrue)
                .conflicts_with_all([
                    options::APPARENT_SIZE,
                    options::BYTES,
                    options::INODES,
                    options::COUNT_LINKS,
                ])
                .overrides_with(options::DEDUPE_REFLINKS),
        )
        .arg(
            Arg::new(options::EXCLUDE)
                .long(options::EXCLUDE)
                .value_name("PATTERN")
                .allow_hyphen_values(true)
                .help(translate!("du-help-exclude"))
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new(options::EXCLUDE_FROM)
                .short('X')
                .long("exclude-from")
                .value_name("FILE")
                .value_hint(clap::ValueHint::FilePath)
                .allow_hyphen_values(true)
                .help(translate!("du-help-exclude-from"))
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new(options::FILES0_FROM)
                .long("files0-from")
                .value_name("FILE")
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString))
                .allow_hyphen_values(true)
                .help(translate!("du-help-files0-from"))
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new(options::TIME)
                .long(options::TIME)
                .value_name("WORD")
                .require_equals(true)
                .num_args(0..)
                .value_parser(ShortcutValueParser::new([
                    PossibleValue::new("atime").alias("access").alias("use"),
                    PossibleValue::new("ctime").alias("status"),
                    PossibleValue::new("creation").alias("birth"),
                ]))
                .help(translate!("du-help-time"))
                .overrides_with(options::TIME),
        )
        .arg(
            Arg::new(options::TIME_STYLE)
                .long(options::TIME_STYLE)
                .value_name("STYLE")
                .help(translate!("du-help-time-style"))
                .overrides_with(options::TIME_STYLE),
        )
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .value_hint(clap::ValueHint::AnyPath)
                .value_parser(clap::value_parser!(OsString))
                .action(ArgAction::Append),
        )
}

#[derive(Clone, Copy)]
enum Threshold {
    Lower(u64),
    Upper(u64),
}

/// Parse a `--threshold` value, and say where its caret should start.
///
/// The parser only ever sees the part after the sign, so on failure the
/// offset of the size within `s` comes back with the error: the caret has to
/// count the sign back in. The one exception is the `-0` rejection below,
/// which is about the sign and the zero together and so starts at 0.
///
/// The sign is stripped here rather than with
/// `uucore::parser::parse_signed_num::number_offset`, which head and tail use
/// for the same purpose: that one skips leading whitespace as well, and GNU du
/// rejects a padded `--threshold` such as `'  -1K'`.
fn parse_threshold(s: &str) -> Result<Threshold, (ParseSizeError, usize)> {
    let offset = usize::from(s.starts_with(['-', '+']));

    let size = parse_size_u64(&s[offset..]).map_err(|e| (e, offset))?;

    if s.starts_with('-') {
        // Threshold of '-0' excludes everything besides 0 sized entries
        // GNU's du treats '-0' as an invalid argument
        if size == 0 {
            return Err((ParseSizeError::ParseFailure(s.to_string()), 0));
        }
        Ok(Threshold::Upper(size))
    } else {
        Ok(Threshold::Lower(size))
    }
}

impl Threshold {
    fn should_exclude(&self, size: u64) -> bool {
        match *self {
            Self::Upper(threshold) => size > threshold,
            Self::Lower(threshold) => size < threshold,
        }
    }
}

fn format_error_message(error: &ParseSizeError, s: &str, option: &str) -> String {
    // NOTE:
    // GNU's du echos affected flag, -B or --block-size (-t or --threshold), depending user's selection
    match error {
        ParseSizeError::InvalidSuffix(_) => {
            translate!("du-error-invalid-suffix", "option" => option, "value" => s.quote())
        }
        ParseSizeError::ParseFailure(_) | ParseSizeError::PhysicalMem(_) => {
            translate!("du-error-invalid-argument", "option" => option, "value" => s.quote())
        }
        ParseSizeError::SizeTooBig(_) => {
            translate!("du-error-argument-too-large", "option" => option, "value" => s.quote())
        }
    }
}

#[cfg(test)]
mod test_du {
    #[allow(unused_imports)]
    use super::*;

    #[test]
    fn test_read_block_size() {
        let test_data = [Some("1024".to_string()), Some("K".to_string()), None];
        for it in &test_data {
            assert!(matches!(
                read_block_size(it.as_deref(), None),
                Ok((1024, _))
            ));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reflink_open_failure_is_propagated() {
        let mut state = TraversalState::new(true);
        let expected = FileInfo {
            file_id: 1,
            dev_id: 1,
        };

        let result = adjust_reflink_blocks_with_open(&mut state, expected, 8, || {
            Err(io::Error::new(io::ErrorKind::NotFound, "gone"))
        });

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reflink_unreadable_file_keeps_its_blocks() {
        let mut state = TraversalState::new(true);
        let expected = FileInfo {
            file_id: 1,
            dev_id: 1,
        };

        let result = adjust_reflink_blocks_with_open(&mut state, expected, 8, || {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
        });

        assert_eq!(result.unwrap(), 8);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reflink_opened_file_identity_must_match_stat() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("file");
        fs::write(&path, "data").unwrap();
        let file = File::open(path).unwrap();
        let mut state = TraversalState::new(true);
        let wrong_identity = FileInfo {
            file_id: 0,
            dev_id: 0,
        };

        let result = adjust_reflink_blocks_with_open(&mut state, wrong_identity, 8, || Ok(file));

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Other);
    }
}
