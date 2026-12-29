// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore ELEMS

//! Utilities for reading files as chunks.

#![allow(dead_code)]
// Ignores non-used warning for `borrow_buffer` in `Chunk`

use std::{
    io::{ErrorKind, Read},
    ops::Range,
    sync::mpsc::SyncSender,
};

use memchr::memchr_iter;
use self_cell::self_cell;
use uucore::error::UResult;
use uucore::numeric_str_cmp::NumInfo;

use crate::{GeneralBigDecimalParseResult, GlobalSettings, Line, SortError};

const ALLOC_CHUNK_SIZE: usize = 64 * 1024;
const MAX_TOKEN_BUFFER_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOKEN_BUFFER_ELEMS: usize = MAX_TOKEN_BUFFER_BYTES / size_of::<Range<usize>>();

self_cell!(
    /// The chunk that is passed around between threads.
    pub struct Chunk {
        owner: Vec<u8>,

        #[covariant]
        dependent: ChunkContents,
    }

    impl {Debug}
);

#[derive(Debug)]
pub struct ChunkContents<'a> {
    pub lines: Vec<Line<'a>>,
    pub line_data: LineData<'a>,
    pub token_buffer: Vec<Range<usize>>,
    pub line_count_hint: usize,
}

#[derive(Debug, Default)]
pub struct LineData<'a> {
    pub selections: Vec<&'a [u8]>,
    pub num_infos: Vec<NumInfo>,
    pub parsed_floats: Vec<GeneralBigDecimalParseResult>,
    pub line_num_floats: Vec<Option<f64>>,
    /// Arena buffer holding all collation sort keys concatenated.
    pub collation_key_buffer: Vec<u8>,
    /// End offsets of the sort keys in line and selector order.
    pub collation_key_ends: Vec<usize>,
}

impl LineData<'_> {
    #[cfg(feature = "i18n-collator")]
    pub fn push_collation_key(&mut self, bytes: &[u8]) {
        uucore::i18n::collator::compute_sort_key_utf8(bytes, &mut self.collation_key_buffer);
        self.collation_key_ends
            .push(self.collation_key_buffer.len());
    }

    /// Build only the case-folded locale keys, using the selections already parsed.
    #[cfg(feature = "i18n-collator")]
    fn compute_folded_keys(&mut self, lines: &[Line<'_>], settings: &GlobalSettings) {
        let mut folded = Vec::new();
        for line in lines {
            let mut selection = line.index() * settings.precomputed.selections_per_line;
            for selector in &settings.selectors {
                let bytes = if selector.needs_selection {
                    let bytes = self.selections[selection];
                    selection += 1;
                    bytes
                } else {
                    line.line
                };
                if selector.settings.is_folded_text() {
                    folded.clear();
                    folded.extend(crate::custom_str_key(
                        bytes,
                        selector.settings.ignore_non_printing,
                        selector.settings.dictionary_order,
                        true,
                    ));
                    self.push_collation_key(&folded);
                }
            }
        }
    }

    /// Get the collation sort key at the given index.
    pub fn collation_key(&self, index: usize) -> &[u8] {
        let start = if index == 0 {
            0
        } else {
            self.collation_key_ends[index - 1]
        };
        let end = self.collation_key_ends[index];
        &self.collation_key_buffer[start..end]
    }
}

impl Chunk {
    /// Destroy this chunk and return its components to be reused.
    pub fn recycle(mut self) -> RecycledChunk {
        let mut recycled_contents = self.with_dependent_mut(|_, contents| {
            contents.lines.clear();
            contents.line_data.selections.clear();
            contents.line_data.num_infos.clear();
            contents.line_data.parsed_floats.clear();
            contents.line_data.line_num_floats.clear();
            contents.line_data.collation_key_buffer.clear();
            contents.line_data.collation_key_ends.clear();
            contents.token_buffer.clear();
            let lines = unsafe {
                // SAFETY: It is safe to (temporarily) transmute to a vector of lines with a longer lifetime,
                // because the vector is empty.
                // Transmuting is necessary to make recycling possible. See https://github.com/rust-lang/rfcs/pull/2802
                // for a rfc to make this unnecessary. Its example is similar to the code here.
                std::mem::transmute::<Vec<Line<'_>>, Vec<Line<'static>>>(std::mem::take(
                    &mut contents.lines,
                ))
            };
            let selections = unsafe {
                // SAFETY: (same as above) It is safe to (temporarily) transmute to a vector of &str with a longer lifetime,
                // because the vector is empty.
                std::mem::transmute::<Vec<&'_ [u8]>, Vec<&'static [u8]>>(std::mem::take(
                    &mut contents.line_data.selections,
                ))
            };
            RecycledChunk {
                lines,
                selections,
                num_infos: std::mem::take(&mut contents.line_data.num_infos),
                parsed_floats: std::mem::take(&mut contents.line_data.parsed_floats),
                line_num_floats: std::mem::take(&mut contents.line_data.line_num_floats),
                collation_key_buffer: std::mem::take(&mut contents.line_data.collation_key_buffer),
                collation_key_ends: std::mem::take(&mut contents.line_data.collation_key_ends),
                token_buffer: std::mem::take(&mut contents.token_buffer),
                line_count_hint: contents.line_count_hint,
                // buffer is set below after we consume `self`
                buffer: Vec::new(),
            }
        });
        recycled_contents.buffer = self.into_owner();
        recycled_contents
    }

    pub fn lines(&self) -> &Vec<Line<'_>> {
        &self.borrow_dependent().lines
    }

    pub fn line_data(&self) -> &LineData<'_> {
        &self.borrow_dependent().line_data
    }
}

pub struct RecycledChunk {
    lines: Vec<Line<'static>>,
    selections: Vec<&'static [u8]>,
    num_infos: Vec<NumInfo>,
    parsed_floats: Vec<GeneralBigDecimalParseResult>,
    line_num_floats: Vec<Option<f64>>,
    collation_key_buffer: Vec<u8>,
    collation_key_ends: Vec<usize>,
    token_buffer: Vec<Range<usize>>,
    line_count_hint: usize,
    buffer: Vec<u8>,
}

impl RecycledChunk {
    pub fn new(capacity: usize) -> Self {
        Self {
            lines: Vec::new(),
            selections: Vec::new(),
            num_infos: Vec::new(),
            parsed_floats: Vec::new(),
            line_num_floats: Vec::new(),
            collation_key_buffer: Vec::new(),
            collation_key_ends: Vec::new(),
            token_buffer: Vec::new(),
            line_count_hint: 0,
            buffer: vec![0; capacity],
        }
    }
}

/// Read a chunk, parse lines and send them.
///
/// No empty chunk will be sent. If we reach the end of the input, `false` is returned.
/// However, if this function returns `true`, it is not guaranteed that there is still
/// input left: If the input fits _exactly_ into a buffer, we will only notice that there's
/// nothing more to read at the next invocation. In case there is no input left, nothing will
/// be sent.
///
/// # Arguments
///
/// (see also `read_to_chunk` for a more detailed documentation)
///
/// * `sender`: The sender to send the lines to the sorter.
/// * `recycled_chunk`: The recycled chunk, as returned by `Chunk::recycle`.
///   (i.e. `buffer.len()` should be equal to `buffer.capacity()`)
/// * `max_buffer_size`: How big `buffer` can be.
/// * `carry_over`: The bytes that must be carried over in between invocations.
/// * `file`: The current file.
/// * `next_files`: What `file` should be updated to next.
/// * `separator`: The line separator.
/// * `settings`: The global settings.
#[allow(clippy::too_many_arguments)]
pub fn read<T: Read>(
    sender: &SyncSender<Chunk>,
    recycled_chunk: RecycledChunk,
    max_buffer_size: Option<usize>,
    carry_over: &mut Vec<u8>,
    file: &mut T,
    next_files: &mut impl Iterator<Item = UResult<T>>,
    separator: u8,
    settings: &GlobalSettings,
) -> UResult<bool> {
    let RecycledChunk {
        lines,
        selections,
        num_infos,
        parsed_floats,
        line_num_floats,
        collation_key_buffer,
        collation_key_ends,
        mut token_buffer,
        mut line_count_hint,
        mut buffer,
    } = recycled_chunk;
    if buffer.len() < carry_over.len() {
        // Separate carry_over and copy them to avoid cost of 0 fill buffer
        buffer.extend_from_slice(&carry_over[buffer.len()..]);
    }
    buffer[..carry_over.len()].copy_from_slice(carry_over);
    let (read, should_continue) = read_to_buffer(
        file,
        next_files,
        &mut buffer,
        max_buffer_size,
        carry_over.len(),
        separator,
    )?;
    carry_over.clear();
    carry_over.extend_from_slice(&buffer[read..]);

    if read != 0 {
        let payload: UResult<Chunk> = Chunk::try_new(buffer, |buffer| {
            let selections = unsafe {
                // SAFETY: It is safe to transmute to an empty vector of selections with shorter lifetime.
                // It was only temporarily transmuted to a Vec<Line<'static>> to make recycling possible.
                std::mem::transmute::<Vec<&'static [u8]>, Vec<&'_ [u8]>>(selections)
            };
            let mut lines = unsafe {
                // SAFETY: (same as above) It is safe to transmute to a vector of lines with shorter lifetime,
                // because it was only temporarily transmuted to a Vec<Line<'static>> to make recycling possible.
                std::mem::transmute::<Vec<Line<'static>>, Vec<Line<'_>>>(lines)
            };
            let read = &buffer[..read];
            let mut line_data = LineData {
                selections,
                num_infos,
                parsed_floats,
                line_num_floats,
                collation_key_buffer,
                collation_key_ends,
            };
            parse_lines(
                read,
                &mut lines,
                &mut line_data,
                &mut token_buffer,
                &mut line_count_hint,
                separator,
                settings,
            );
            Ok(ChunkContents {
                lines,
                line_data,
                token_buffer,
                line_count_hint,
            })
        });
        sender.send(payload?).unwrap();
    }
    Ok(should_continue)
}

// Split the available digits evenly between the integer and fractional
// parts. Using the same unit across chunks also makes merging cheap.
pub const FIXED_SCALE: u32 = isize::MAX.ilog10() / 2;

/// Parse a short decimal prefix exactly. Exponents, hex, non-numbers and
/// anything outside the fixed-point range go through the full parser.
fn fixed_decimal(bytes: &[u8], decimal: u8) -> Option<isize> {
    let (negative, digits) = match bytes.trim_ascii_start() {
        [b'-', tail @ ..] => (true, tail),
        [b'+', tail @ ..] => (false, tail),
        digits => (false, digits),
    };
    let mut value = 0isize;
    let mut count = 0;
    let mut point = None;
    for &b in digits {
        if b.is_ascii_digit() {
            // Even an all-nines coefficient of this length fits in isize.
            if count == isize::MAX.ilog10() {
                return None;
            }
            value = value * 10 + isize::from(b - b'0');
            count += 1;
        } else if b == decimal && point.is_none() {
            point = Some(count);
        } else if b.is_ascii_whitespace() {
            break;
        } else {
            return None;
        }
    }
    if count == 0 {
        return None;
    }
    let scale = count - point.unwrap_or(count);
    let shift = FIXED_SCALE.checked_sub(scale)?;
    value = value.checked_mul(10isize.pow(shift))?;
    Some(if negative { -value } else { value })
}

/// With no fields to tokenize, each line can be parsed independently.
/// When all numbers share a scale, comparing their coefficients is exact.
fn parse_general_numeric_lines<'a>(
    lines: &mut [Line<'a>],
    selector: &crate::FieldSelector,
    settings: &GlobalSettings,
    line_data: &mut LineData<'a>,
) {
    const PARALLEL_PARSE_THRESHOLD: usize = 8192;
    const MIN_LINES_PER_JOB: usize = 1024;

    let key = |line: &'a [u8]| &line[selector.get_range(line, None)];
    let decimal = crate::locale_decimal_pt();
    // Each line starts with its input index. A successful parse replaces
    // that index with an inline value. Count the indices still to fill.
    let compact = |line: &mut Line<'a>| {
        let value = fixed_decimal(key(line.line), decimal);
        usize::from(!value.is_some_and(|n| line.set_fixed(n)))
    };
    // Avoid a pool round trip for small chunks or a single worker.
    let parallel = lines.len() >= PARALLEL_PARSE_THRESHOLD && settings.use_rayon();
    let missing: usize = if parallel {
        use rayon::prelude::*;
        lines
            .par_iter_mut()
            .with_min_len(MIN_LINES_PER_JOB)
            .map(compact)
            .sum()
    } else {
        lines.iter_mut().map(compact).sum()
    };

    if missing == 0 {
        return;
    }
    // Only store the exceptions when at most one in four lines needs
    // full precision. Above this heuristic, mixed comparisons and a serial
    // pass over the exceptions can cost more than parsing the entire chunk.
    let sparse = missing <= (lines.len() / 4).max(1);
    let parse = |(index, line): (usize, &mut Line<'a>)| {
        *line = Line::indexed(line.line, index);
        crate::parse_general_numeric(key(line.line))
    };
    if parallel && !sparse {
        use rayon::prelude::*;
        lines
            .par_iter_mut()
            .enumerate()
            .with_min_len(MIN_LINES_PER_JOB)
            .map(parse)
            .collect_into_vec(&mut line_data.parsed_floats);
        return;
    }
    line_data
        .parsed_floats
        .reserve(if sparse { missing } else { lines.len() });
    line_data.parsed_floats.extend(
        lines
            .iter_mut()
            .filter(|line| !sparse || !line.is_fixed())
            .enumerate()
            .map(parse),
    );
}

/// Split `read` into `Line`s, and add them to `lines`.
fn parse_lines<'a>(
    read: &'a [u8],
    lines: &mut Vec<Line<'a>>,
    line_data: &mut LineData<'a>,
    token_buffer: &mut Vec<Range<usize>>,
    line_count_hint: &mut usize,
    separator: u8,
    settings: &GlobalSettings,
) {
    const SMALL_CHUNK_BYTES: usize = 64 * 1024;

    let read = read.strip_suffix(&[separator]).unwrap_or(read);

    assert!(lines.is_empty());
    assert!(line_data.selections.is_empty());
    assert!(line_data.num_infos.is_empty());
    assert!(line_data.parsed_floats.is_empty());
    assert!(line_data.line_num_floats.is_empty());
    assert!(line_data.collation_key_buffer.is_empty());
    assert!(line_data.collation_key_ends.is_empty());
    token_buffer.clear();
    let mut estimated = (*line_count_hint).max(1);
    if *line_count_hint == 0 || read.len() <= SMALL_CHUNK_BYTES {
        estimated = memchr_iter(separator, read).count() + 1;
    } else if estimated == 1 {
        const LINE_LEN_HINT: usize = 128;
        estimated = (read.len() / LINE_LEN_HINT).clamp(1, 1024);
    }
    lines.reserve(estimated);
    if settings.precomputed.selections_per_line > 0 {
        line_data
            .selections
            .reserve(estimated.saturating_mul(settings.precomputed.selections_per_line));
    }
    if settings.precomputed.num_infos_per_line > 0 {
        line_data
            .num_infos
            .reserve(estimated.saturating_mul(settings.precomputed.num_infos_per_line));
    }
    if settings.precomputed.whole_line_numeric {
        line_data.line_num_floats.reserve(estimated);
    }
    let mut start = 0;
    let records = memchr_iter(separator, read)
        .chain(std::iter::once(read.len()))
        .map(|end| {
            let line = &read[start..end];
            start = end + 1;
            line
        })
        .enumerate();
    // Field keys such as -k2g share the token buffer, and multiple keys
    // fill several arrays in lockstep. Keep those on the serial path.
    if let Some(selector) = settings.single_general_numeric()
        && !selector.needs_tokens
    {
        lines.extend(records.map(|(index, line)| Line::indexed(line, index)));
        *line_count_hint = lines.len();
        parse_general_numeric_lines(lines, selector, settings, line_data);
        return;
    }
    if settings.precomputed.floats_per_line > 0 {
        line_data
            .parsed_floats
            .reserve(estimated.saturating_mul(settings.precomputed.floats_per_line));
    }
    for (index, line) in records {
        lines.push(Line::create(line, index, line_data, token_buffer, settings));
    }
    #[cfg(feature = "i18n-collator")]
    if settings.precomputed.folded_keys_per_line > 0 {
        line_data.compute_folded_keys(lines, settings);
    }
    *line_count_hint = lines.len();
}

/// Read from `file` into `buffer`.
///
/// This function makes sure that at least two lines are read (unless we reach EOF and there's no next file),
/// growing the buffer if necessary.
/// The last line is likely to not have been fully read into the buffer. Its bytes must be copied to
/// the front of the buffer for the next invocation so that it can be continued to be read
/// (see the return values and `start_offset`).
///
/// # Arguments
///
/// * `file`: The file to start reading from.
/// * `next_files`: When `file` reaches EOF, it is updated to `next_files.next()` if that is `Some`,
///   and this function continues reading.
/// * `buffer`: The buffer that is filled with bytes. Its contents will mostly be overwritten (see `start_offset`
///   as well). It will be grown up to `max_buffer_size` if necessary, but it will always grow to read at least two lines.
/// * `max_buffer_size`: Grow the buffer to at most this length. If None, the buffer will not grow, unless needed to read at least two lines.
/// * `start_offset`: The amount of bytes at the start of `buffer` that were carried over
///   from the previous read and should not be overwritten.
/// * `separator`: The byte that separates lines.
///
/// # Returns
///
/// * The amount of bytes in `buffer` that can now be interpreted as lines.
///   The remaining bytes must be copied to the start of the buffer for the next invocation,
///   if another invocation is necessary, which is determined by the other return value.
/// * Whether this function should be called again.
fn read_to_buffer<T: Read>(
    file: &mut T,
    next_files: &mut impl Iterator<Item = UResult<T>>,
    buffer: &mut Vec<u8>,
    max_buffer_size: Option<usize>,
    start_offset: usize,
    separator: u8,
) -> UResult<(usize, bool)> {
    let mut read_target = &mut buffer[start_offset..];
    let mut newline_search_offset = 0;
    let mut found_newline = false;
    loop {
        match file.read(read_target) {
            Ok(0) => {
                if read_target.is_empty() {
                    // chunk is full
                    if max_buffer_size.is_some_and(|max_buf_size| max_buf_size > buffer.len()) {
                        // we can grow the buffer
                        let prev_len = buffer.len();
                        buffer.resize(prev_len + ALLOC_CHUNK_SIZE, 0);
                        read_target = &mut buffer[prev_len..];
                        continue;
                    }

                    let search_start = newline_search_offset;
                    let mut sep_iter =
                        memchr_iter(separator, &buffer[search_start..buffer.len()]).rev();
                    newline_search_offset = buffer.len();
                    if let Some(last_line_end) = sep_iter.next() {
                        if found_newline || sep_iter.next().is_some() {
                            // We read enough lines.
                            // We want to include the separator here, because it shouldn't be carried over.
                            return Ok((search_start + last_line_end + 1, true));
                        }
                        found_newline = true;
                    }

                    // We need to read more lines
                    let len = buffer.len();
                    buffer.resize(len + ALLOC_CHUNK_SIZE, 0);
                    read_target = &mut buffer[len..];
                } else {
                    // This file has been fully read.
                    let mut leftover_len = read_target.len();
                    // Decide from buffered bytes: a file may span calls, so a 0-byte read can
                    // still leave an unterminated tail that must be separated from the next file.
                    let read_len = buffer.len() - leftover_len;
                    if read_len > 0 && buffer[read_len - 1] != separator {
                        // The data so far does not end with a separator. We have to insert one.
                        // `read_target` is non-empty here, so `buffer[read_len]` is in bounds.
                        buffer[read_len] = separator;
                        leftover_len -= 1;
                    }
                    let read_len = buffer.len() - leftover_len;
                    read_target = &mut buffer[read_len..];
                    if let Some(next_file) = next_files.next() {
                        // There is another file.
                        *file = next_file?;
                    } else {
                        // This was the last file.
                        let read_len = buffer.len() - leftover_len;
                        return Ok((read_len, false));
                    }
                }
            }
            Ok(n) => {
                read_target = &mut read_target[n..];
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {
                // retry
            }
            Err(error) => {
                return Err(SortError::ChunkReadFailed { error }.into());
            }
        }
    }
}

/// Parse a buffer into a `ChunkContents` suitable for `Chunk::try_new`.
/// Used by the WASI single-threaded sort path.
#[cfg(target_os = "wasi")]
pub fn parse_into_chunk<'a>(
    buffer: &'a [u8],
    separator: u8,
    settings: &GlobalSettings,
) -> ChunkContents<'a> {
    let mut lines = Vec::new();
    let mut line_data = LineData::default();
    let mut token_buffer = Vec::new();
    let mut line_count_hint = 0;
    parse_lines(
        buffer,
        &mut lines,
        &mut line_data,
        &mut token_buffer,
        &mut line_count_hint,
        separator,
        settings,
    );
    ChunkContents {
        lines,
        line_data,
        token_buffer,
        line_count_hint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FieldSelector, general_numeric_compare, parse_general_numeric};

    #[test]
    fn sparse_general_numeric_keys() {
        let mut lines: Vec<_> = (0..8193).map(|i| Line::indexed(b"-1", i)).collect();
        lines[0].line = b"1e0";
        lines[4095].line = b"1";
        lines[4096].line = b"-1e0";
        lines[4097].line = b"0";
        lines[8192].line = b"1.00000000000000000001";

        let mut data = LineData::default();
        let settings = GlobalSettings {
            threads: 4,
            ..Default::default()
        };
        parse_general_numeric_lines(&mut lines, &FieldSelector::default(), &settings, &mut data);
        assert_eq!(data.parsed_floats.len(), 3);
        for (index, i) in [0, 4096, 8192].into_iter().enumerate() {
            assert_eq!(lines[i].index(), index);
            assert_eq!(
                data.parsed_floats[index],
                parse_general_numeric(lines[i].line)
            );
        }

        // Check both argument orders, including equal keys stored differently.
        for i in [0, 1, 4095, 4096, 4097, 8192] {
            for j in [0, 1, 4095, 4096, 4097, 8192] {
                let (a, b) = (&lines[i], &lines[j]);
                assert_eq!(
                    general_numeric_compare(a, b, &data, &data),
                    parse_general_numeric(a.line).cmp(&parse_general_numeric(b.line))
                );
            }
        }
    }
}
