// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore bitlen

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::Path;

use crate::checksum::{
    AlgoKind, ChecksumError, ReadingMode, SizedAlgoKind, digest_reader, escape_filename,
};
use crate::error::{FromIo, UError, UResult, USimpleError};
use crate::line_ending::LineEnding;
use crate::quoting_style::locale_aware_shell_escape;
use crate::sum::DigestOutput;
use crate::{os_str_as_bytes_lossy, show, translate_text};

/// Use the same buffer size as GNU when reading a file to create a checksum
/// from it: 32 KiB.
const READ_BUFFER_SIZE: usize = 32 * 1024;

/// Necessary options when computing a checksum. Historically, these options
/// included a `binary` field to differentiate `--binary` and `--text` modes on
/// windows. Since the support for this feature is approximate in GNU, and it's
/// deprecated anyway, it was decided in #9168 to ignore the difference when
/// computing the checksum.
pub struct ChecksumComputeOptions {
    /// Which algorithm to use to compute the digest.
    pub algo_kind: SizedAlgoKind,

    /// Printing format to use for each checksum.
    pub output_format: OutputFormat,

    /// Whether to finish lines with '\n' or '\0'.
    pub line_ending: LineEnding,

    /// Whether any file operand was given on the command line. GNU prints the
    /// file name for an explicit "-" in legacy output, but not for the implicit
    /// stdin used when no operand is provided.
    pub has_file_operands: bool,
}

/// Whether to write the digest as hexadecimal or encoded in base64.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestFormat {
    Hexadecimal,
    Base64,
}

impl DigestFormat {
    #[inline]
    fn is_base64(self) -> bool {
        self == Self::Base64
    }
}

/// Holds the representation that shall be used for printing a checksum line
#[derive(Debug, PartialEq, Eq)]
pub enum OutputFormat {
    /// Raw digest
    Raw,

    /// Selected for older algorithms which had their custom formatting
    ///
    /// Default for crc, sysv, bsd
    Legacy,

    /// `$ALGO_NAME ($FILENAME) = $DIGEST`
    Tagged(DigestFormat),

    /// '$DIGEST $FLAG$FILENAME'
    /// where 'flag' depends on the reading mode
    ///
    /// Default for standalone checksum utilities
    Untagged(DigestFormat, ReadingMode),
}

impl OutputFormat {
    #[inline]
    fn is_raw(&self) -> bool {
        *self == Self::Raw
    }

    /// Find the correct output format for cksum.
    pub fn from_cksum(
        algo: AlgoKind,
        tag: bool,
        reading_mode: ReadingMode,
        raw: bool,
        digest_format: DigestFormat,
    ) -> Self {
        // Raw output format takes precedence over anything else.
        if raw {
            return Self::Raw;
        }

        // Then, if the algo is legacy, takes precedence over the rest
        if algo.is_legacy() {
            return Self::Legacy;
        }

        // After that, decide between tagged and untagged output
        if tag {
            Self::Tagged(digest_format)
        } else {
            Self::Untagged(digest_format, reading_mode)
        }
    }

    /// Find the correct output format for a standalone checksum util (b2sum,
    /// md5sum, etc)
    ///
    /// Since standalone utils can't use the Raw or Legacy output format, it is
    /// decided only using the --tag, --binary and --text arguments.
    pub fn from_standalone(text: bool, tag: bool) -> Self {
        if tag {
            Self::Tagged(DigestFormat::Hexadecimal)
        } else {
            Self::Untagged(
                DigestFormat::Hexadecimal,
                if text {
                    ReadingMode::Text
                } else {
                    ReadingMode::Binary
                },
            )
        }
    }
}

fn write_legacy_checksum(
    mut w: impl io::Write,
    options: &ChecksumComputeOptions,
    filename: &OsStr,
    sum: &DigestOutput,
    size: u64,
) -> io::Result<()> {
    debug_assert!(options.algo_kind.is_legacy());
    debug_assert!(matches!(sum, DigestOutput::U16(_) | DigestOutput::Crc(_)));

    // Print the sum
    let block_size = u64::try_from(options.algo_kind.bitlen()).unwrap_or(u64::MAX);
    match (options.algo_kind, sum) {
        (SizedAlgoKind::Sysv, DigestOutput::U16(sum)) => {
            write!(w, "{sum} {}", size.div_ceil(block_size))?;
        }
        (SizedAlgoKind::Bsd, DigestOutput::U16(sum)) => {
            // The BSD checksum output is 5 digit integer
            let bsd_width = 5;
            write!(
                w,
                "{sum:0bsd_width$} {:bsd_width$}",
                size.div_ceil(block_size),
            )?;
        }
        (SizedAlgoKind::Crc | SizedAlgoKind::Crc32b, DigestOutput::Crc(sum)) => {
            write!(w, "{sum} {size}")?;
        }
        (algo, output) => unreachable!("Bug: Invalid legacy checksum ({algo:?}, {output:?})"),
    }

    // Print the filename after a space if a file operand was given explicitly
    // (GNU prints "-" for an explicit "-", but omits it for implicit stdin).
    if options.has_file_operands {
        write!(w, " ")?;
        w.write_all(&os_str_as_bytes_lossy(filename))?;
    }
    Ok(())
}

fn write_tagged_checksum(
    mut w: impl io::Write,
    options: &ChecksumComputeOptions,
    filename: &OsStr,
    sum: &String,
) -> io::Result<()> {
    let (escaped_filename, prefix) = if options.line_ending == LineEnding::Nul {
        (filename.to_string_lossy().to_string(), "")
    } else {
        escape_filename(filename)
    };

    // Print algo name and opening parenthesis.
    write!(w, "{prefix}{} (", options.algo_kind.to_tag())?;

    // Print filename
    w.write_all(escaped_filename.as_bytes())?;

    // Print closing parenthesis and sum
    write!(w, ") = {sum}")
}

fn write_untagged_checksum(
    mut w: impl io::Write,
    options: &ChecksumComputeOptions,
    filename: &OsStr,
    sum: &String,
    reading_mode: ReadingMode,
) -> io::Result<()> {
    let (escaped_filename, prefix) = if options.line_ending == LineEnding::Nul {
        (filename.to_string_lossy().to_string(), "")
    } else {
        escape_filename(filename)
    };

    // Print checksum and reading mode flag
    write!(w, "{prefix}{sum} {}", reading_mode.as_char())?;

    // Print filename
    w.write_all(escaped_filename.as_bytes())
}

fn flush_and_show(w: &mut impl io::Write, err: Box<dyn UError>) {
    // Ignore flush errors so the diagnostic still prints and the final flush
    // reports the write error.
    let _ = w.flush();
    show!(err);
}

/// Calculate checksum
///
/// # Arguments
///
/// * `options` - CLI options for the assigning checksum algorithm
/// * `files` - A iterator of [`OsStr`] which is a bunch of files that are using for calculating checksum
pub fn perform_checksum_computation<'a, W, I>(
    mut w: W,
    options: ChecksumComputeOptions,
    files: I,
) -> UResult<()>
where
    W: io::Write,
    I: ExactSizeIterator<Item = &'a OsStr>,
{
    // Check that in raw mode, we are not provided with several files.
    if options.output_format.is_raw() && files.len() > 1 {
        return Err(Box::new(ChecksumError::RawMultipleFiles));
    }

    for filename in files {
        let file_buf;

        // Handle the file input
        let mut file = io::BufReader::with_capacity(
            READ_BUFFER_SIZE,
            if filename == "-" {
                #[cfg(not(windows))]
                let stdin = crate::io::StdinRaw::new();
                #[cfg(windows)]
                let stdin = io::stdin();
                Box::new(stdin) as Box<dyn io::Read>
            } else {
                let filepath = Path::new(filename);
                if filepath.is_dir() {
                    flush_and_show(
                        &mut w,
                        USimpleError::new(
                            1,
                            translate_text!(
                                "error-is-a-directory",
                                "file" => locale_aware_shell_escape(filepath)
                            ),
                        ),
                    );
                    continue;
                }
                file_buf = match File::open(filepath) {
                    Ok(file) => {
                        #[cfg(any(
                            target_os = "linux",
                            target_os = "android",
                            target_os = "freebsd"
                        ))]
                        let _ = rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::Sequential);
                        file
                    }
                    Err(err) => {
                        flush_and_show(
                            &mut w,
                            err.map_err_context(|| locale_aware_shell_escape(filepath)),
                        );
                        continue;
                    }
                };
                Box::new(file_buf) as Box<dyn io::Read>
            },
        );

        let mut digest = options.algo_kind.create_digest();

        // Always compute the "binary" version of the digest, i.e. on Windows,
        // never handle CRLFs specifically.
        let (digest_output, sz) = match digest_reader(&mut digest, &mut file, ReadingMode::Binary) {
            Ok(result) => result,
            Err(err) => {
                flush_and_show(
                    &mut w,
                    err.map_err_context(|| locale_aware_shell_escape(filename)),
                );
                continue;
            }
        };

        // Encodes the sum if df is Base64, leaves as-is otherwise.
        let encode_sum = |sum: DigestOutput, df: DigestFormat| {
            if df.is_base64() {
                sum.to_base64()
            } else {
                sum.to_hex()
            }
        };

        match options.output_format {
            OutputFormat::Raw => {
                // Cannot handle multiple files anyway, output immediately.
                digest_output
                    .write_raw(&mut w)
                    .map_err(ChecksumError::Write)?;
                break;
            }
            OutputFormat::Legacy => {
                write_legacy_checksum(&mut w, &options, filename, &digest_output, sz)
                    .map_err(ChecksumError::Write)?;
            }
            OutputFormat::Tagged(digest_format) => write_tagged_checksum(
                &mut w,
                &options,
                filename,
                &encode_sum(digest_output, digest_format)?,
            )
            .map_err(ChecksumError::Write)?,
            OutputFormat::Untagged(digest_format, reading_mode) => write_untagged_checksum(
                &mut w,
                &options,
                filename,
                &encode_sum(digest_output, digest_format)?,
                reading_mode,
            )
            .map_err(ChecksumError::Write)?,
        }

        write!(w, "{}", options.line_ending).map_err(ChecksumError::Write)?;
    }

    // The drop of the writer ignores a flush error.
    w.flush().map_err(ChecksumError::Write)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_crc_prints_full_byte_count() {
        let options = ChecksumComputeOptions {
            algo_kind: SizedAlgoKind::Crc,
            output_format: OutputFormat::Legacy,
            line_ending: LineEnding::Newline,
            has_file_operands: true,
        };
        let mut output = Vec::new();
        write_legacy_checksum(
            &mut output,
            &options,
            OsStr::new("large.img"),
            &DigestOutput::Crc(836_864_969),
            4_294_967_313,
        )
        .unwrap();
        assert_eq!(output, b"836864969 4294967313 large.img");
    }
}
