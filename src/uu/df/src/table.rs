// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore tmpfs Pcent Itotal Iused Iavail Ipcent nosuid nodev

//! The filesystem usage data table.
//!
//! A table ([`Table`]) comprises a header row ([`Header`]) and a
//! collection of data rows ([`Row`]), one per filesystem.

use unicode_width::UnicodeWidthStr;

use crate::blocks::{SuffixType, to_magnitude_and_suffix};
use crate::columns::{Alignment, Column};
use crate::filesystem::Filesystem;
use crate::{BlockSize, Options};
use uucore::fsext::{FsUsage, MountInfo};
use uucore::translate;

use std::ffi::{OsStr, OsString};
use std::iter;
use std::ops::AddAssign;

/// A row in the filesystem usage data table.
///
/// A row comprises several pieces of information, including the
/// filesystem device, the mountpoint, the number of bytes used, etc.
pub(crate) struct Row {
    /// The filename given on the command-line, if given.
    pub(crate) file: Option<OsString>,

    /// Name of the device on which the filesystem lives.
    pub(crate) fs_device: String,

    /// Type of filesystem (for example, `"ext4"`, `"tmpfs"`, etc.).
    pub(crate) fs_type: String,

    /// Path at which the filesystem is mounted.
    pub(crate) fs_mount: OsString,

    /// Total number of bytes in the filesystem regardless of whether they are used.
    pub(crate) bytes: u64,

    /// Number of used bytes.
    pub(crate) bytes_used: u64,

    /// Number of available bytes.
    pub(crate) bytes_avail: u64,

    /// Percentage of bytes that are used, given as a float between 0 and 1.
    ///
    /// If the filesystem has zero bytes, then this is `None`.
    pub(crate) bytes_usage: Option<f64>,

    /// Total number of inodes in the filesystem, `None` when unknown.
    pub(crate) inodes: Option<u128>,

    /// Number of used inodes.
    pub(crate) inodes_used: Option<u128>,

    /// Number of free inodes.
    pub(crate) inodes_free: Option<u128>,

    /// Percentage of inodes that are used, given as a float between 0 and 1.
    ///
    /// If the filesystem has zero bytes, then this is `None`.
    pub(crate) inodes_usage: Option<f64>,
}

impl Row {
    pub(crate) fn new(source: &str) -> Self {
        Self {
            file: None,
            fs_device: source.into(),
            fs_type: "-".into(),
            fs_mount: "-".into(),
            bytes: 0,
            bytes_used: 0,
            bytes_avail: 0,
            bytes_usage: None,
            inodes: Some(0),
            inodes_used: Some(0),
            inodes_free: Some(0),
            inodes_usage: None,
        }
    }
}

/// Sum of two inode counts, unknown if either is.
fn add_inodes(lhs: Option<u128>, rhs: Option<u128>) -> Option<u128> {
    Some(lhs? + rhs?)
}

/// Fraction of inodes in use, unknown if either count is or there are no inodes.
fn inodes_usage(inodes: Option<u128>, used: Option<u128>) -> Option<f64> {
    match (inodes, used) {
        (Some(inodes), Some(used)) if inodes != 0 => Some(used as f64 / inodes as f64),
        _ => None,
    }
}

impl AddAssign for Row {
    /// Sum the numeric values of two rows.
    ///
    /// The `Row::fs_device` field is set to `"total"` and the
    /// remaining `String` fields are set to `"-"`.
    fn add_assign(&mut self, rhs: Self) {
        let bytes = self.bytes + rhs.bytes;
        let bytes_used = self.bytes_used + rhs.bytes_used;
        let bytes_avail = self.bytes_avail + rhs.bytes_avail;
        let inodes = add_inodes(self.inodes, rhs.inodes);
        let inodes_used = add_inodes(self.inodes_used, rhs.inodes_used);
        *self = Self {
            file: None,
            fs_device: translate!("df-total"),
            fs_type: "-".into(),
            fs_mount: "-".into(),
            bytes,
            bytes_used,
            bytes_avail,
            bytes_usage: if bytes == 0 {
                None
            } else {
                // We use "(bytes_used + bytes_avail)" instead of "bytes" because on some filesystems (e.g.
                // ext4) "bytes" also includes reserved blocks we ignore for the usage calculation.
                // https://www.gnu.org/software/coreutils/faq/coreutils-faq.html#df-Size-and-Used-and-Available-do-not-add-up
                Some(bytes_used as f64 / (bytes_used + bytes_avail) as f64)
            },
            inodes,
            inodes_used,
            inodes_free: add_inodes(self.inodes_free, rhs.inodes_free),
            inodes_usage: inodes_usage(inodes, inodes_used),
        }
    }
}

impl Row {
    pub(crate) fn from_filesystem(fs: Filesystem) -> Self {
        let MountInfo {
            dev_name,
            fs_type,
            mount_dir,
            ..
        } = fs.mount_info;
        let FsUsage {
            blocksize,
            blocks,
            bfree,
            bavail,
            files,
            ffree,
            ..
        } = fs.usage;

        // On Windows WSL, files can be less than ffree. Protect such cases via saturating_sub.
        let bused = blocks.saturating_sub(bfree);
        let inodes = files.map(u128::from);
        let inodes_used = files
            .zip(ffree)
            .map(|(files, ffree)| u128::from(files.saturating_sub(ffree)));
        Self {
            file: fs.file,
            fs_device: dev_name,
            fs_type,
            fs_mount: mount_dir,
            bytes: blocks * blocksize,
            bytes_used: bused * blocksize,
            bytes_avail: bavail * blocksize,
            bytes_usage: if blocks == 0 {
                None
            } else {
                // We use "(bused + bavail)" instead of "blocks" because on some filesystems (e.g.
                // ext4) "blocks" also includes reserved blocks we ignore for the usage calculation.
                // https://www.gnu.org/software/coreutils/faq/coreutils-faq.html#df-Size-and-Used-and-Available-do-not-add-up
                Some(bused as f64 / (bused + bavail) as f64)
            },
            inodes,
            inodes_used,
            inodes_free: ffree.map(u128::from),
            inodes_usage: inodes_usage(inodes, inodes_used),
        }
    }
}

/// A `Cell` in the table. We store raw `bytes` as the data (e.g. directory name
/// may be non-Unicode). We also record the printed `width` for alignment purpose,
/// as it is easier to compute on the original string.
struct Cell {
    bytes: Vec<u8>,
    width: usize,
}

impl Cell {
    /// Create a cell, knowing that s contains only 1-length chars
    fn from_ascii_string<T: AsRef<str>>(s: T) -> Self {
        let s = s.as_ref();
        Self {
            bytes: s.as_bytes().into(),
            width: s.len(),
        }
    }

    /// Create a cell from raw bytes, replacing ASCII control characters with
    /// `?` like GNU df so that control characters cannot split rows or inject
    /// escape sequences.
    fn from_bytes(bytes: &[u8]) -> Self {
        let bytes: Vec<u8> = bytes
            .iter()
            .map(|&b| if b.is_ascii_control() { b'?' } else { b })
            .collect();
        Self {
            width: UnicodeWidthStr::width(String::from_utf8_lossy(&bytes).as_ref()),
            bytes,
        }
    }

    /// Create a cell from an unknown origin string that may contain
    /// wide or control characters.
    fn from_string<T: AsRef<str>>(s: T) -> Self {
        Self::from_bytes(s.as_ref().as_bytes())
    }

    /// Create a cell from an `OsStr`, replacing ASCII control characters with
    /// `?` while preserving non-UTF-8 bytes.
    fn from_os_string(os: &OsStr) -> Self {
        Self::from_bytes(&uucore::os_str_as_bytes_lossy(os))
    }
}

/// A formatter for [`Row`].
///
/// The `options` control how the information in the row gets formatted.
pub(crate) struct RowFormatter<'a> {
    /// The data in this row.
    row: &'a Row,

    /// Options that control how to format the data.
    options: &'a Options,
    // TODO We don't need all of the command-line options here. Some
    // of the command-line options indicate which rows to include or
    // exclude. Other command-line options indicate which columns to
    // include or exclude. Still other options indicate how to format
    // numbers. We could split the options up into those groups to
    // reduce the coupling between this `table.rs` module and the main
    // `df.rs` module.
    /// Whether to use the special rules for displaying the total row.
    is_total_row: bool,
}

impl<'a> RowFormatter<'a> {
    /// Instantiate this struct.
    pub(crate) fn new(row: &'a Row, options: &'a Options, is_total_row: bool) -> Self {
        Self {
            row,
            options,
            is_total_row,
        }
    }

    /// Get a string giving the scaled version of the input number.
    ///
    /// The scaling factor is defined in the `options` field.
    fn scaled_bytes(&self, bytes: u64) -> Cell {
        let s = if let Some(h) = self.options.human_readable {
            to_magnitude_and_suffix(bytes.into(), SuffixType::HumanReadable(h), true)
        } else {
            let BlockSize::Bytes(d) = self.options.block_size;
            bytes.div_ceil(d).to_string()
        };
        Cell::from_ascii_string(s)
    }

    /// Get a string giving the scaled version of the input number, or `"-"`
    /// when the number is unknown.
    ///
    /// The scaling factor is defined in the `options` field.
    fn scaled_inodes(&self, size: Option<u128>) -> Cell {
        let Some(size) = size else {
            return Cell::from_ascii_string("-");
        };
        let s = if let Some(h) = self.options.human_readable {
            to_magnitude_and_suffix(size, SuffixType::HumanReadable(h), true)
        } else {
            size.to_string()
        };
        Cell::from_ascii_string(s)
    }

    /// Convert a float between 0 and 1 into a percentage string.
    ///
    /// If `None`, return the string `"-"` instead.
    fn percentage(fraction: Option<f64>) -> Cell {
        let s = match fraction {
            None => "-".to_string(),
            Some(x) => format!("{:.0}%", (100.0 * x).ceil()),
        };
        Cell::from_ascii_string(s)
    }

    /// Returns formatted row data.
    fn get_cells(&self) -> Vec<Cell> {
        let mut cells = Vec::new();

        for column in &self.options.columns {
            let cell = match column {
                Column::Source => {
                    if self.is_total_row {
                        Cell::from_string(translate!("df-total"))
                    } else {
                        Cell::from_string(&self.row.fs_device)
                    }
                }
                Column::Size => self.scaled_bytes(self.row.bytes),
                Column::Used => self.scaled_bytes(self.row.bytes_used),
                Column::Avail => self.scaled_bytes(self.row.bytes_avail),
                Column::Pcent => Self::percentage(self.row.bytes_usage),

                Column::Target => {
                    if self.is_total_row && !self.options.columns.contains(&Column::Source) {
                        Cell::from_string(translate!("df-total"))
                    } else {
                        Cell::from_os_string(&self.row.fs_mount)
                    }
                }
                Column::Itotal => self.scaled_inodes(self.row.inodes),
                Column::Iused => self.scaled_inodes(self.row.inodes_used),
                Column::Iavail => self.scaled_inodes(self.row.inodes_free),
                Column::Ipcent => Self::percentage(self.row.inodes_usage),
                Column::File => self
                    .row
                    .file
                    .as_deref()
                    .map_or_else(|| Cell::from_ascii_string("-"), Cell::from_os_string),

                Column::Fstype => Cell::from_string(&self.row.fs_type),
            };

            cells.push(cell);
        }

        cells
    }
}

/// A `HeaderMode` defines what header labels should be shown.
#[derive(Default)]
pub(crate) enum HeaderMode {
    #[default]
    Default,
    // the user used -h or -H
    HumanReadable,
    // the user used -P
    PosixPortability,
    // the user used --output
    Output,
}

/// The data of the header row.
struct Header {}

impl Header {
    /// Return the headers for the specified columns.
    ///
    /// The `options` control which column headers are returned.
    fn get_headers(options: &Options) -> Vec<String> {
        let mut headers = Vec::new();

        for column in &options.columns {
            let header = match column {
                Column::Source => translate!("df-header-filesystem"),
                Column::Size => match options.header_mode {
                    HeaderMode::HumanReadable => translate!("df-header-size"),
                    HeaderMode::PosixPortability => {
                        format!(
                            "{}{}",
                            options.block_size.as_u64(),
                            translate!("df-blocks-suffix")
                        )
                    }
                    _ => format!(
                        "{}{}",
                        options.block_size.to_header(),
                        translate!("df-blocks-suffix")
                    ),
                },
                Column::Used => translate!("df-header-used"),
                Column::Avail => match options.header_mode {
                    HeaderMode::HumanReadable | HeaderMode::Output => {
                        translate!("df-header-avail")
                    }
                    _ => translate!("df-header-available"),
                },
                Column::Pcent => match options.header_mode {
                    HeaderMode::PosixPortability => translate!("df-header-capacity"),
                    _ => translate!("df-header-use-percent"),
                },
                Column::Target => translate!("df-header-mounted-on"),
                Column::Itotal => translate!("df-header-inodes"),
                Column::Iused => translate!("df-header-iused"),
                Column::Iavail => translate!("df-header-iavail"),
                Column::Ipcent => translate!("df-header-iuse-percent"),
                Column::File => translate!("df-header-file"),
                Column::Fstype => translate!("df-header-type"),
            };

            headers.push(header);
        }

        headers
    }
}

/// The output table.
pub(crate) struct Table {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Cell>>,
    widths: Vec<usize>,
}

impl Table {
    pub(crate) fn new(options: &Options, filesystems: Vec<Filesystem>) -> Self {
        let headers = Header::get_headers(options);
        let mut widths: Vec<_> = options.columns.iter().map(|col| col.min_width()).collect();

        let mut rows = vec![headers.iter().map(Cell::from_string).collect()];

        // The running total of filesystem sizes and usage.
        //
        // This accumulator is computed in case we need to display the
        // total counts in the last row of the table.
        let mut total = Row::new(&translate!("df-total"));

        for filesystem in filesystems {
            let row = Row::from_filesystem(filesystem);
            let fmt = RowFormatter::new(&row, options, false);
            let values = fmt.get_cells();
            if options.show_total {
                total += row;
            }

            rows.push(values);
        }

        if options.show_total {
            let total_row = RowFormatter::new(&total, options, true);
            rows.push(total_row.get_cells());
        }

        // extend the column widths (in display columns) for long values in rows,
        // the header row included
        // do it here, after total row was added to the list of rows
        for row in &rows {
            for (i, value) in row.iter().enumerate() {
                if value.width > widths[i] {
                    widths[i] = value.width;
                }
            }
        }

        Self {
            rows,
            widths,
            alignments: Self::get_alignments(&options.columns),
        }
    }

    fn get_alignments(columns: &Vec<Column>) -> Vec<Alignment> {
        let mut alignments = Vec::new();

        for column in columns {
            alignments.push(column.alignment());
        }

        alignments
    }

    pub(crate) fn write_to(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        for row in &self.rows {
            let mut col_iter = row.iter().enumerate().peekable();
            while let Some((i, elem)) = col_iter.next() {
                let is_last_col = col_iter.peek().is_none();

                let pad_width = self.widths[i].saturating_sub(elem.width);
                match self.alignments.get(i) {
                    Some(Alignment::Left) => {
                        writer.write_all(&elem.bytes)?;
                        // no trailing spaces in last column
                        if !is_last_col {
                            writer
                                .write_all(&iter::repeat_n(b' ', pad_width).collect::<Vec<_>>())?;
                        }
                    }
                    Some(Alignment::Right) => {
                        writer.write_all(&iter::repeat_n(b' ', pad_width).collect::<Vec<_>>())?;
                        writer.write_all(&elem.bytes)?;
                    }
                    None => break,
                }

                if !is_last_col {
                    // column separator
                    writer.write_all(b" ")?;
                }
            }

            writeln!(writer)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use std::vec;
    use uucore::locale::setup_localization;

    use crate::blocks::HumanReadable;
    use crate::columns::Column;
    use crate::table::{Cell, Header, HeaderMode, Row, RowFormatter, Table};
    use crate::{BlockSize, Options};

    fn init() {
        temp_env::with_var("LANG", Some("C"), || {
            let _ = setup_localization("df");
        });
    }

    #[test]
    fn test_mount_point_control_chars_are_replaced() {
        let cell = Cell::from_os_string(std::ffi::OsStr::new("/mnt/usb\nstick\tx"));
        assert_eq!(cell.bytes, b"/mnt/usb?stick?x");
        assert_eq!(cell.width, 16);
    }

    #[cfg(unix)]
    #[test]
    fn test_mount_point_preserves_non_utf8_bytes() {
        use std::os::unix::ffi::OsStringExt;

        let mount_point = std::ffi::OsString::from_vec(b"/mnt/\xff\nx".to_vec());
        let cell = Cell::from_os_string(&mount_point);
        assert_eq!(cell.bytes, b"/mnt/\xff?x");
        assert_eq!(cell.width, 8);
    }

    const COLUMNS_WITH_FS_TYPE: [Column; 7] = [
        Column::Source,
        Column::Fstype,
        Column::Size,
        Column::Used,
        Column::Avail,
        Column::Pcent,
        Column::Target,
    ];
    const COLUMNS_WITH_INODES: [Column; 6] = [
        Column::Source,
        Column::Itotal,
        Column::Iused,
        Column::Iavail,
        Column::Ipcent,
        Column::Target,
    ];

    impl Default for Row {
        fn default() -> Self {
            Self {
                file: Some("/path/to/file".into()),
                fs_device: "my_device".to_string(),
                fs_type: "my_type".to_string(),
                fs_mount: "my_mount".into(),

                bytes: 100,
                bytes_used: 25,
                bytes_avail: 75,
                bytes_usage: Some(0.25),

                inodes: Some(10),
                inodes_used: Some(2),
                inodes_free: Some(8),
                inodes_usage: Some(0.2),
            }
        }
    }

    #[test]
    fn test_default_header() {
        init();
        let options = Options::default();

        assert_eq!(
            Header::get_headers(&options),
            vec!(
                "Filesystem",
                "1K-blocks",
                "Used",
                "Available",
                "Use%",
                "Mounted on"
            )
        );
    }

    #[test]
    fn test_header_with_fs_type() {
        init();
        let options = Options {
            columns: COLUMNS_WITH_FS_TYPE.to_vec(),
            ..Default::default()
        };
        assert_eq!(
            Header::get_headers(&options),
            vec!(
                "Filesystem",
                "Type",
                "1K-blocks",
                "Used",
                "Available",
                "Use%",
                "Mounted on"
            )
        );
    }

    #[test]
    fn test_header_with_inodes() {
        init();
        let options = Options {
            columns: COLUMNS_WITH_INODES.to_vec(),
            ..Default::default()
        };
        assert_eq!(
            Header::get_headers(&options),
            vec!(
                "Filesystem",
                "Inodes",
                "IUsed",
                "IFree",
                "IUse%",
                "Mounted on"
            )
        );
    }

    #[test]
    fn test_header_with_block_size_1024() {
        init();
        let options = Options {
            block_size: BlockSize::Bytes(3 * 1024),
            ..Default::default()
        };
        assert_eq!(
            Header::get_headers(&options),
            vec!(
                "Filesystem",
                "3K-blocks",
                "Used",
                "Available",
                "Use%",
                "Mounted on"
            )
        );
    }

    #[test]
    fn test_human_readable_header() {
        init();
        let options = Options {
            header_mode: HeaderMode::HumanReadable,
            ..Default::default()
        };
        assert_eq!(
            Header::get_headers(&options),
            vec!("Filesystem", "Size", "Used", "Avail", "Use%", "Mounted on")
        );
    }

    #[test]
    fn test_posix_portability_header() {
        init();
        let options = Options {
            header_mode: HeaderMode::PosixPortability,
            ..Default::default()
        };
        assert_eq!(
            Header::get_headers(&options),
            vec!(
                "Filesystem",
                "1024-blocks",
                "Used",
                "Available",
                "Capacity",
                "Mounted on"
            )
        );
    }

    #[test]
    fn test_output_header() {
        init();
        let options = Options {
            header_mode: HeaderMode::Output,
            ..Default::default()
        };
        assert_eq!(
            Header::get_headers(&options),
            vec!(
                "Filesystem",
                "1K-blocks",
                "Used",
                "Avail",
                "Use%",
                "Mounted on"
            )
        );
    }

    fn compare_cell_content(cells: Vec<Cell>, expected: Vec<&str>) -> bool {
        cells
            .into_iter()
            .zip(expected)
            .all(|(c, s)| c.bytes == s.as_bytes())
    }

    #[test]
    fn test_row_formatter() {
        init();
        let options = Options {
            block_size: BlockSize::Bytes(1),
            ..Default::default()
        };
        let row = Row {
            fs_device: "my_device".to_string(),
            fs_mount: "my_mount".into(),

            bytes: 100,
            bytes_used: 25,
            bytes_avail: 75,
            bytes_usage: Some(0.25),

            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(
            fmt.get_cells(),
            vec!("my_device", "100", "25", "75", "25%", "my_mount")
        ));
    }

    #[test]
    fn test_row_formatter_with_fs_type() {
        init();
        let options = Options {
            columns: COLUMNS_WITH_FS_TYPE.to_vec(),
            block_size: BlockSize::Bytes(1),
            ..Default::default()
        };
        let row = Row {
            fs_device: "my_device".to_string(),
            fs_type: "my_type".to_string(),
            fs_mount: "my_mount".into(),

            bytes: 100,
            bytes_used: 25,
            bytes_avail: 75,
            bytes_usage: Some(0.25),

            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(
            fmt.get_cells(),
            vec!("my_device", "my_type", "100", "25", "75", "25%", "my_mount")
        ));
    }

    #[test]
    fn test_row_formatter_with_inodes() {
        init();
        let options = Options {
            columns: COLUMNS_WITH_INODES.to_vec(),
            block_size: BlockSize::Bytes(1),
            ..Default::default()
        };
        let row = Row {
            fs_device: "my_device".to_string(),
            fs_mount: "my_mount".into(),

            inodes: Some(10),
            inodes_used: Some(2),
            inodes_free: Some(8),
            inodes_usage: Some(0.2),

            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(
            fmt.get_cells(),
            vec!("my_device", "10", "2", "8", "20%", "my_mount")
        ));
    }

    #[test]
    fn test_row_formatter_with_unknown_inodes() {
        init();
        let options = Options {
            columns: COLUMNS_WITH_INODES.to_vec(),
            block_size: BlockSize::Bytes(1),
            ..Default::default()
        };
        let row = Row {
            fs_device: "my_device".to_string(),
            fs_mount: "my_mount".into(),

            inodes: None,
            inodes_used: None,
            inodes_free: None,
            inodes_usage: None,

            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(
            fmt.get_cells(),
            vec!("my_device", "-", "-", "-", "-", "my_mount")
        ));
    }

    #[test]
    fn test_row_formatter_with_bytes_and_inodes() {
        init();
        let options = Options {
            columns: vec![Column::Size, Column::Itotal],
            block_size: BlockSize::Bytes(100),
            ..Default::default()
        };
        let row = Row {
            bytes: 100,
            inodes: Some(10),
            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(fmt.get_cells(), vec!("1", "10")));
    }

    #[test]
    fn test_row_formatter_with_human_readable_si() {
        init();
        let options = Options {
            human_readable: Some(HumanReadable::Decimal),
            columns: COLUMNS_WITH_FS_TYPE.to_vec(),
            ..Default::default()
        };
        let row = Row {
            fs_device: "my_device".to_string(),
            fs_type: "my_type".to_string(),
            fs_mount: "my_mount".into(),

            bytes: 40000,
            bytes_used: 1000,
            bytes_avail: 39000,
            bytes_usage: Some(0.025),

            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(
            fmt.get_cells(),
            vec!(
                "my_device",
                "my_type",
                "40k",
                "1.0k",
                "39k",
                "3%",
                "my_mount"
            )
        ));
    }

    #[test]
    fn test_row_formatter_with_human_readable_binary() {
        init();
        let options = Options {
            human_readable: Some(HumanReadable::Binary),
            columns: COLUMNS_WITH_FS_TYPE.to_vec(),
            ..Default::default()
        };
        let row = Row {
            fs_device: "my_device".to_string(),
            fs_type: "my_type".to_string(),
            fs_mount: "my_mount".into(),

            bytes: 4096,
            bytes_used: 1024,
            bytes_avail: 3072,
            bytes_usage: Some(0.25),

            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(
            fmt.get_cells(),
            vec!(
                "my_device",
                "my_type",
                "4.0K",
                "1.0K",
                "3.0K",
                "25%",
                "my_mount"
            )
        ));
    }

    #[test]
    fn test_row_formatter_with_round_up_usage() {
        init();
        let options = Options {
            columns: vec![Column::Pcent],
            ..Default::default()
        };
        let row = Row {
            bytes_usage: Some(0.251),
            ..Default::default()
        };
        let fmt = RowFormatter::new(&row, &options, false);
        assert!(compare_cell_content(fmt.get_cells(), vec!("26%")));
    }

    #[test]
    fn test_row_formatter_with_round_up_byte_values() {
        fn get_formatted_values(bytes: u64, bytes_used: u64, bytes_avail: u64) -> Vec<Cell> {
            let options = Options {
                block_size: BlockSize::Bytes(1000),
                columns: vec![Column::Size, Column::Used, Column::Avail],
                ..Default::default()
            };

            let row = Row {
                bytes,
                bytes_used,
                bytes_avail,
                ..Default::default()
            };
            RowFormatter::new(&row, &options, false).get_cells()
        }

        init();

        assert!(compare_cell_content(
            get_formatted_values(100, 100, 0),
            vec!("1", "1", "0")
        ));
        assert!(compare_cell_content(
            get_formatted_values(100, 99, 1),
            vec!("1", "1", "1")
        ));
        assert!(compare_cell_content(
            get_formatted_values(1000, 1000, 0),
            vec!("1", "1", "0")
        ));
        assert!(compare_cell_content(
            get_formatted_values(1001, 1000, 1),
            vec!("2", "1", "1")
        ));
    }

    fn filesystem_with_bytes(bytes: u64) -> crate::Filesystem {
        crate::Filesystem {
            file: None,
            mount_info: crate::MountInfo {
                dev_id: "28".to_string(),
                dev_name: "none".to_string(),
                fs_type: "9p".to_string(),
                mount_dir: "/mnt".into(),
                mount_option: "rw".to_string(),
                mount_root: "/".into(),
                remote: false,
                dummy: false,
            },
            usage: crate::table::FsUsage {
                blocksize: 1,
                blocks: bytes,
                bfree: 0,
                bavail: 0,
                bavail_top_bit_set: false,
                files: Some(1),
                ffree: Some(0),
            },
        }
    }

    fn last_line(table: &Table) -> Vec<String> {
        let mut data: Vec<u8> = vec![];
        table.write_to(&mut data).expect("Write error.");
        let output = String::from_utf8_lossy(&data);
        output
            .lines()
            .last()
            .unwrap()
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn test_total_row_rounds_the_summed_bytes_once() {
        init();
        // Two filesystems of 1500 bytes are 2 blocks each with 1000-byte
        // blocks, but together they hold 3000 bytes, which is 3 blocks, not
        // the sum of the rounded-up row values.
        let options = Options {
            show_total: true,
            block_size: BlockSize::Bytes(1000),
            columns: vec![Column::Source, Column::Size, Column::Used, Column::Avail],
            ..Default::default()
        };
        let filesystems = vec![filesystem_with_bytes(1500), filesystem_with_bytes(1500)];
        let table = Table::new(&options, filesystems);
        assert_eq!(last_line(&table), vec!["total", "3", "3", "0"]);
    }

    #[test]
    fn test_total_row_human_readable_with_large_block_size() {
        init();
        // The block size does not take part in human-readable output, so a
        // block size close to `u64::MAX` must not overflow the total row.
        let options = Options {
            show_total: true,
            human_readable: Some(HumanReadable::Binary),
            block_size: BlockSize::Bytes(10_000_000_000_000_000_000),
            columns: vec![Column::Source, Column::Size, Column::Used, Column::Avail],
            ..Default::default()
        };
        let filesystems = vec![filesystem_with_bytes(1500), filesystem_with_bytes(1500)];
        let table = Table::new(&options, filesystems);
        assert_eq!(last_line(&table), vec!["total", "3.0K", "3.0K", "0"]);
    }

    #[test]
    fn test_row_converter_with_invalid_numbers() {
        init();
        // copy from wsl linux
        let d = crate::Filesystem {
            file: None,
            mount_info: crate::MountInfo {
                dev_id: "28".to_string(),
                dev_name: "none".to_string(),
                fs_type: "9p".to_string(),
                mount_dir: "/usr/lib/wsl/drivers".into(),
                mount_option: "ro,nosuid,nodev,noatime".to_string(),
                mount_root: "/".into(),
                remote: false,
                dummy: false,
            },
            usage: crate::table::FsUsage {
                blocksize: 4096,
                blocks: 244_029_695,
                bfree: 125_085_030,
                bavail: 125_085_030,
                bavail_top_bit_set: false,
                files: Some(999),
                ffree: Some(1_000_000),
            },
        };

        let row = Row::from_filesystem(d);

        assert_eq!(row.inodes_used, Some(0));
    }

    #[test]
    fn test_table_column_width_computation_include_total_row() {
        init();
        let d1 = crate::Filesystem {
            file: None,
            mount_info: crate::MountInfo {
                dev_id: "28".to_string(),
                dev_name: "none".to_string(),
                fs_type: "9p".to_string(),
                mount_dir: "/usr/lib/wsl/drivers".into(),
                mount_option: "ro,nosuid,nodev,noatime".to_string(),
                mount_root: "/".into(),
                remote: false,
                dummy: false,
            },
            usage: crate::table::FsUsage {
                blocksize: 4096,
                blocks: 244_029_695,
                bfree: 125_085_030,
                bavail: 125_085_030,
                bavail_top_bit_set: false,
                files: Some(99_999_999_999),
                ffree: Some(999_999),
            },
        };

        let filesystems = vec![d1.clone(), d1];

        let mut options = Options {
            show_total: true,
            columns: vec![
                Column::Source,
                Column::Itotal,
                Column::Iused,
                Column::Iavail,
            ],
            ..Default::default()
        };

        let table_w_total = Table::new(&options, filesystems.clone());
        let mut data_w_total: Vec<u8> = vec![];
        table_w_total
            .write_to(&mut data_w_total)
            .expect("Write error.");
        assert_eq!(
            String::from_utf8_lossy(&data_w_total),
            "Filesystem           Inodes        IUsed   IFree\n\
             none            99999999999  99999000000  999999\n\
             none            99999999999  99999000000  999999\n\
             total          199999999998 199998000000 1999998\n"
        );

        options.show_total = false;

        let table_w_o_total = Table::new(&options, filesystems);
        let mut data_w_o_total: Vec<u8> = vec![];
        table_w_o_total
            .write_to(&mut data_w_o_total)
            .expect("Write error.");
        assert_eq!(
            String::from_utf8_lossy(&data_w_o_total),
            "Filesystem          Inodes       IUsed  IFree\n\
             none           99999999999 99999000000 999999\n\
             none           99999999999 99999000000 999999\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_table_column_width_non_unicode() {
        init();
        let bad_unicode_os_str = uucore::os_str_from_bytes(b"/usr/lib/w\xf3l/drivers")
            .expect("Only unix platforms can test non-unicode names")
            .to_os_string();
        let d1 = crate::Filesystem {
            file: Some(uucore::os_str_from_bytes(b"bad\xff\nname").unwrap().into()),
            mount_info: crate::MountInfo {
                dev_id: "28".to_string(),
                dev_name: "none".to_string(),
                fs_type: "9p".to_string(),
                mount_dir: bad_unicode_os_str,
                mount_option: "ro,nosuid,nodev,noatime".to_string(),
                mount_root: "/".into(),
                remote: false,
                dummy: false,
            },
            usage: crate::table::FsUsage {
                blocksize: 4096,
                blocks: 244_029_695,
                bfree: 125_085_030,
                bavail: 125_085_030,
                bavail_top_bit_set: false,
                files: Some(99_999_999_999),
                ffree: Some(999_999),
            },
        };

        let filesystems = vec![d1];

        let options = Options {
            show_total: false,
            columns: vec![Column::Source, Column::File, Column::Target, Column::Itotal],
            ..Default::default()
        };

        let table = Table::new(&options, filesystems);
        let mut data: Vec<u8> = vec![];
        table.write_to(&mut data).expect("Write error.");
        assert_eq!(
            data,
            b"Filesystem     File      Mounted on                Inodes\n\
              none           bad\xff?name /usr/lib/w\xf3l/drivers 99999999999\n",
            "Comparison failed, lossy data for reference:\n{}\n",
            String::from_utf8_lossy(&data)
        );
    }

    #[test]
    fn test_table_replaces_control_chars_in_text_columns() {
        init();
        let mut fs = filesystem_with_bytes(100);
        fs.mount_info.dev_name = "src\x1b]0;owned\x07\r".into();
        fs.mount_info.fs_type = "fs\ntype\t\x7f".into();
        fs.file = Some("a\u{4e2d}\nb".into());
        fs.mount_info.mount_dir = "/mnt/stick\x1b]0;owned\x07".into();
        let options = Options {
            columns: vec![Column::Source, Column::Fstype, Column::File, Column::Target],
            ..Default::default()
        };
        let mut data = Vec::new();
        Table::new(&options, vec![fs]).write_to(&mut data).unwrap();
        let expected = "Filesystem     Type      File  Mounted on\n\
                        src?]0;owned?? fs?type?? a\u{4e2d}?b /mnt/stick?]0;owned?\n";
        assert_eq!(String::from_utf8(data).unwrap(), expected);
    }

    #[test]
    fn test_row_accumulation_u64_overflow() {
        init();
        let total = u64::MAX as u128;
        let used1 = 3000u128;
        let used2 = 50000u128;

        let mut row1 = Row {
            inodes: Some(total),
            inodes_used: Some(used1),
            inodes_free: Some(total - used1),
            ..Default::default()
        };

        let row2 = Row {
            inodes: Some(total),
            inodes_used: Some(used2),
            inodes_free: Some(total - used2),
            ..Default::default()
        };

        row1 += row2;

        assert_eq!(row1.inodes, Some(total * 2));
        assert_eq!(row1.inodes_used, Some(used1 + used2));
        assert_eq!(row1.inodes_free, Some(total * 2 - used1 - used2));
    }

    #[test]
    fn test_row_accumulation_unknown_inodes() {
        init();
        let mut total = Row::new("total");
        total += Row {
            inodes: None,
            inodes_used: None,
            inodes_free: None,
            ..Default::default()
        };

        assert_eq!(total.inodes, None);
        assert_eq!(total.inodes_used, None);
        assert_eq!(total.inodes_free, None);
        assert_eq!(total.inodes_usage, None);
    }
}
