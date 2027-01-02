// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore rustdoc

#![allow(rustdoc::private_intra_doc_links)]

use std::borrow::Borrow;
use std::ffi::OsString;
use std::io::{self, BufReader};
use std::{
    fs::{File, remove_file},
    io::{BufRead, BufWriter, Write},
};

use clap::{Arg, ArgAction, ArgMatches, Command};
use regex::bytes::Regex;
use uucore::display::Quotable;
use uucore::error::{FromIo, UResult};
use uucore::format_usage;

mod csplit_error;
mod diagnostics;
mod patterns;
mod split_name;

use crate::csplit_error::CsplitError;
use crate::split_name::SplitName;

use uucore::translate;

mod options {
    pub const SUFFIX_FORMAT: &str = "suffix-format";
    pub const SUPPRESS_MATCHED: &str = "suppress-matched";
    pub const DIGITS: &str = "digits";
    pub const PREFIX: &str = "prefix";
    pub const KEEP_FILES: &str = "keep-files";
    pub const QUIET: &str = "quiet";
    pub const ELIDE_EMPTY_FILES: &str = "elide-empty-files";
    pub const FILE: &str = "file";
    pub const PATTERN: &str = "pattern";
}

/// Command line options for csplit.
pub struct CsplitOptions {
    split_name: SplitName,
    keep_files: bool,
    quiet: bool,
    elide_empty_files: bool,
    suppress_matched: bool,
}

impl CsplitOptions {
    fn new(matches: &ArgMatches) -> Result<Self, CsplitError> {
        let keep_files = matches.get_flag(options::KEEP_FILES);
        let quiet = matches.get_flag(options::QUIET);
        let elide_empty_files = matches.get_flag(options::ELIDE_EMPTY_FILES);
        let suppress_matched = matches.get_flag(options::SUPPRESS_MATCHED);

        Ok(Self {
            split_name: SplitName::new(
                matches.get_one::<String>(options::PREFIX).cloned(),
                matches.get_one::<String>(options::SUFFIX_FORMAT).cloned(),
                matches.get_one::<String>(options::DIGITS).cloned(),
            )?,
            keep_files,
            quiet,
            elide_empty_files,
            suppress_matched,
        })
    }
}

pub struct LinesWithNewlines<T: BufRead> {
    inner: T,
}

impl<T: BufRead> LinesWithNewlines<T> {
    fn new(s: T) -> Self {
        Self { inner: s }
    }
}

impl<T: BufRead> Iterator for LinesWithNewlines<T> {
    type Item = io::Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut v = Vec::new();
        match self.inner.read_until(b'\n', &mut v) {
            Ok(0) => None,
            Ok(_) => Some(Ok(v)),
            Err(e) => Some(Err(e)),
        }
    }
}

/// Splits a file into severals according to the command line patterns.
///
/// # Errors
///
/// - [`io::Error`] if there is some problem reading/writing from/to a file.
/// - [`CsplitError::LineOutOfRange`] if the line number pattern is larger than the number of input
///   lines, or refers to a line already covered by an earlier pattern with no input left after
///   it (as GNU's `csplit` reports).
/// - [`CsplitError::LineOutOfRangeOnRepetition`], like previous but after applying the pattern
///   more than once.
/// - [`CsplitError::MatchNotFound`] if no line matched a regular expression.
/// - [`CsplitError::MatchNotFoundOnRepetition`], like previous but after applying the pattern
///   more than once.
pub fn csplit<T>(options: &CsplitOptions, patterns: &[&str], input: T) -> Result<(), CsplitError>
where
    T: BufRead,
{
    let enumerated_input_lines = LinesWithNewlines::new(input)
        .map(|line| line.map_err_context(|| translate!("csplit-read-error")))
        .enumerate();
    let mut input_iter = InputSplitter::new(enumerated_input_lines);
    let mut split_writer = SplitWriter::new(options);
    let patterns_vec: Vec<patterns::Pattern> = patterns::get_patterns(patterns)?;
    // A `{*}` regex only stops once it no longer matches, and by then it has
    // consumed the rest of the input.
    let repeats_forever = patterns_vec.iter().any(|p| {
        matches!(
            p,
            patterns::Pattern::UpToMatch(_, _, patterns::ExecutePattern::Always)
                | patterns::Pattern::SkipToMatch(_, _, patterns::ExecutePattern::Always)
        )
    });
    let ret = do_csplit(&mut split_writer, patterns_vec, &mut input_iter);

    // consume the rest, unless there was an error
    let ret = if ret.is_ok() {
        input_iter.rewind_buffer();
        if let Some((_, line)) = input_iter.next() {
            // There is remaining input: create a final split and copy remainder
            split_writer.new_writer()?;
            copy_remainder(&mut split_writer, line, input_iter)
        } else if !repeats_forever {
            // GNU semantics: even if no remaining input, create a final
            // (possibly empty) split
            split_writer.new_writer()?;
            split_writer.finish_split()
        } else {
            Ok(())
        }
    } else {
        ret
    };
    // GNU still reports the bytes written to the split that was in progress
    // when the failure happened.
    if ret.is_err() && !split_writer.split_finished {
        let _ = split_writer.finish_split();
    }

    // delete files on error by default
    if ret.is_err() && !options.keep_files {
        split_writer.delete_all_splits()?;
    }
    ret
}

/// Copies the rest of the input into the split that was just created.
///
/// Errors are returned rather than propagated past [`csplit`], so that the
/// split is still finished, and removed if it is empty and `-z` is given.
fn copy_remainder<I>(
    split_writer: &mut SplitWriter,
    first_line: UResult<Vec<u8>>,
    input_iter: InputSplitter<I>,
) -> Result<(), CsplitError>
where
    I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
{
    split_writer.writeln(&first_line?)?;
    for (_, line) in input_iter {
        split_writer.writeln(&line?)?;
    }
    split_writer.finish_split()
}

fn do_csplit<I>(
    split_writer: &mut SplitWriter,
    patterns: Vec<patterns::Pattern>,
    input_iter: &mut InputSplitter<I>,
) -> Result<(), CsplitError>
where
    I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
{
    // split the file based on patterns
    for pattern in patterns {
        let pattern_as_str = pattern.to_string();
        let is_skip = matches!(pattern, patterns::Pattern::SkipToMatch(_, _, _));
        match pattern {
            patterns::Pattern::UpToLine(n, ex) => {
                let mut up_to_line = n;
                for (_, ith) in ex.iter() {
                    split_writer.new_writer()?;
                    match split_writer.do_to_line(&pattern_as_str, up_to_line, input_iter) {
                        // the error happened when applying the pattern more than once
                        Err(CsplitError::LineOutOfRange(_)) if ith != 1 => {
                            return Err(CsplitError::LineOutOfRangeOnRepetition(
                                pattern_as_str,
                                ith - 1,
                            ));
                        }
                        Err(err) => return Err(err),
                        // continue the splitting process
                        Ok(()) => (),
                    }
                    up_to_line += n;
                }
            }
            patterns::Pattern::UpToMatch(regex, offset, ex)
            | patterns::Pattern::SkipToMatch(regex, offset, ex) => {
                for (max, ith) in ex.iter() {
                    if is_skip {
                        // when skipping a part of the input, no writer is created
                        split_writer.as_dev_null();
                    } else {
                        split_writer.new_writer()?;
                    }
                    match (
                        split_writer.do_to_match(&pattern_as_str, &regex, offset, input_iter),
                        max,
                    ) {
                        // in case of ::pattern::ExecutePattern::Always, then it's fine not to find a
                        // matching line
                        (Err(CsplitError::MatchNotFound(_)), None) => {
                            return Ok(());
                        }
                        // the error happened when applying the pattern more than once
                        (Err(CsplitError::MatchNotFound(_)), Some(m)) if m != 1 && ith != 1 => {
                            return Err(CsplitError::MatchNotFoundOnRepetition(
                                pattern_as_str,
                                ith - 1,
                            ));
                        }
                        (Err(err), _) => return Err(err),
                        // continue the splitting process
                        (Ok(()), _) => (),
                    }
                }
            }
        }
    }
    Ok(())
}

/// Write a portion of the input file into a split which filename is based on an incrementing
/// counter.
struct SplitWriter<'a> {
    /// the options set through the command line
    options: &'a CsplitOptions,
    /// a split counter
    counter: usize,
    /// the writer to the current split
    current_writer: Option<BufWriter<File>>,
    /// the size in bytes of the current split
    size: usize,
    /// flag to indicate that no content should be written to a split
    dev_null: bool,
    /// whether the current split has already been accounted for
    split_finished: bool,
    /// the number (1-based) of the last input line covered by the splits written so far: the
    /// line a regex pattern matched on, or the last line a line-number operand wrote
    current_line: usize,
    /// whether the line a line-number operand stopped before is still a match candidate for
    /// the next pattern: true when the operand stopped before an input line it did not cover
    /// and that line is the only one held back for the next split
    match_pending: bool,
}

impl SplitWriter<'_> {
    fn new(options: &CsplitOptions) -> SplitWriter<'_> {
        SplitWriter {
            options,
            counter: 0,
            current_writer: None,
            size: 0,
            dev_null: false,
            split_finished: true,
            current_line: 0,
            match_pending: false,
        }
    }

    /// Creates a new split and returns its filename.
    ///
    /// # Errors
    ///
    /// Returns an error if creating the split file fails.
    fn new_writer(&mut self) -> Result<(), CsplitError> {
        let file_name = self.options.split_name.get(self.counter);
        let file = File::create(&file_name)
            .map_err_context(|| file_name.clone())
            .map_err(CsplitError::from)?;
        self.current_writer = Some(BufWriter::new(file));
        self.counter += 1;
        self.size = 0;
        self.dev_null = false;
        self.split_finished = false;
        Ok(())
    }

    /// The current split will not keep any of the read input lines.
    fn as_dev_null(&mut self) {
        self.dev_null = true;
    }

    /// Writes the line to the current split.
    /// If `self.dev_null` is true, then the line is discarded.
    ///
    /// # Errors
    ///
    /// Some [`io::Error`] may occur when attempting to write the line.
    fn writeln(&mut self, line: &[u8]) -> io::Result<()> {
        if !self.dev_null {
            if let Some(ref mut current_writer) = self.current_writer {
                current_writer.write_all(line)?;
                self.size += line.len();
            } else {
                panic!("{}", translate!("csplit-write-split-not-created"))
            }
        }
        Ok(())
    }

    /// Perform some operations after completing a split, i.e., either remove it
    /// if the [`options::ELIDE_EMPTY_FILES`] option is enabled, or print how much bytes were written
    /// to it if [`options::QUIET`] is disabled.
    ///
    /// # Errors
    ///
    /// Returns an error if flushing the writer fails.
    fn finish_split(&mut self) -> Result<(), CsplitError> {
        self.split_finished = true;
        if !self.dev_null {
            // Flush the writer to ensure all data is written and errors are detected
            if let Some(ref mut writer) = self.current_writer {
                let file_name = self.options.split_name.get(self.counter - 1);
                writer
                    .flush()
                    .map_err_context(|| file_name.clone())
                    .map_err(CsplitError::from)?;
            }
            if self.options.elide_empty_files && self.size == 0 {
                self.counter -= 1;
                // Remove the empty split now, while we know this run created it.
                // Close it first, as an open file cannot be removed on Windows.
                self.current_writer = None;
                let _ = remove_file(self.options.split_name.get(self.counter));
            } else if !self.options.quiet {
                writeln!(io::stdout(), "{}", self.size).map_err(CsplitError::IoError)?;
            }
        }
        Ok(())
    }

    /// Removes all the split files that were created.
    ///
    /// # Errors
    ///
    /// Returns an [`io::Error`] if there was a problem removing a split.
    fn delete_all_splits(&self) -> io::Result<()> {
        let mut ret = Ok(());
        for ith in 0..self.counter {
            let file_name = self.options.split_name.get(ith);
            if let Err(err) = remove_file(file_name) {
                ret = Err(err);
            }
        }
        ret
    }

    /// Split the input stream up to the line number `n`.
    ///
    /// If the line number `n` is smaller than the current position in the input, then an empty
    /// split is created.
    ///
    /// # Errors
    ///
    /// In addition to errors reading/writing from/to a file, if the line number
    /// `n` is greater than the total available lines, then a
    /// [`CsplitError::LineOutOfRange`] error is returned. With `--suppress-matched`,
    /// `n` may also be one past the last line, if this split read any lines.
    ///
    /// An operand is also out of range if the line following the last line read so far does
    /// not exist: an earlier pattern already covered the line the operand refers to.
    fn do_to_line<I>(
        &mut self,
        pattern_as_str: &str,
        n: usize,
        input_iter: &mut InputSplitter<I>,
    ) -> Result<(), CsplitError>
    where
        I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
    {
        input_iter.rewind_buffer();
        input_iter.set_size_of_buffer(1);

        let mut ret = Err(CsplitError::LineOutOfRange(pattern_as_str.to_string()));
        let mut last_ln = None;
        while let Some((ln, line)) = input_iter.next() {
            let line = line?;
            last_ln = Some(ln);
            if n <= ln + 1 {
                assert!(
                    self.options.suppress_matched
                        || input_iter.add_line_to_buffer(ln, line).is_none(),
                    "the buffer is big enough to contain 1 line"
                );
                ret = Ok(());
                self.match_pending = !self.options.suppress_matched
                    && n > self.current_line
                    && input_iter.buffer_len() == 1;
                break;
            }
            self.writeln(&line)?;
            self.current_line = self.current_line.max(ln + 1);
        }
        // With --suppress-matched, a split that ends with the input right before
        // line `n` is complete: line `n` would have been dropped anyway.
        if self.options.suppress_matched && last_ln.is_some_and(|ln| ln + 2 == n) {
            ret = Ok(());
        }
        self.finish_split()?;
        if ret.is_ok() && !self.options.suppress_matched {
            // After the split, the line following the last line read so far must exist, otherwise the
            // operand is out of range. The line may still be buffered (the pending line of the next
            // split) or already read ahead; if it is neither, it has to be read from the input and
            // kept for the next pattern.
            let next = self.current_line; // the needed line, 0-based
            if !(input_iter.last_buffered_line().is_some_and(|ln| ln >= next)
                || input_iter.peeked_line().is_some_and(|ln| ln >= next)
                || input_iter.take_next_line()?)
            {
                ret = Err(CsplitError::LineOutOfRange(pattern_as_str.to_string()));
            }
        }
        ret
    }

    /// Read lines up to the line matching a [`Regex`]. With a non-zero offset,
    /// the block of relevant lines can be extended (if positive), or reduced
    /// (if negative).
    ///
    /// # Errors
    ///
    /// In addition to errors reading/writing from/to a file, the following errors may be returned:
    /// - if no line matched, an [`CsplitError::MatchNotFound`].
    /// - if there are not enough lines to accommodate the offset, an
    ///   [`CsplitError::LineOutOfRange`].
    #[allow(clippy::cognitive_complexity)]
    fn do_to_match<I>(
        &mut self,
        pattern_as_str: &str,
        regex: &Regex,
        mut offset: i32,
        input_iter: &mut InputSplitter<I>,
    ) -> Result<(), CsplitError>
    where
        I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
    {
        if offset >= 0 {
            // The offset is zero or positive, no need for a buffer on the lines read.
            // NOTE: drain the buffer of input_iter, no match should be done within.
            if self.match_pending {
                input_iter.rewind_buffer();
            } else {
                for line in input_iter.drain_buffer() {
                    self.writeln(&line)?;
                }
            }
            self.match_pending = false;
            // retain the matching line
            input_iter.set_size_of_buffer(1);

            while let Some((ln, line)) = input_iter.next() {
                let line = line?;
                let l = line.strip_suffix(b"\n").unwrap_or(&line);
                if regex.is_match(l) {
                    // the lines up to a matched line are covered by the split; with a positive offset the
                    // covered range ends at the break line, the first line of the next split
                    self.current_line = self.current_line.max(ln + 1 + offset as usize);
                    let mut next_line_suppress_matched = false;
                    match (self.options.suppress_matched, offset) {
                        // no offset, add the line to the next split
                        (false, 0) => {
                            assert!(
                                input_iter.add_line_to_buffer(ln, line).is_none(),
                                "the buffer is big enough to contain 1 line"
                            );
                        }
                        // a positive offset, some more lines need to be added to the current split
                        (false, _) => self.writeln(&line)?,
                        // suppress matched option true, but there is a positive offset, so the line is printed
                        (true, 1..) => {
                            next_line_suppress_matched = true;
                            self.writeln(&line)?;
                        }
                        _ => (),
                    }
                    offset -= 1;

                    // write the extra lines required by the offset
                    while offset > 0 {
                        if let Some((_, line)) = input_iter.next() {
                            self.writeln(&line?)?;
                        } else {
                            self.finish_split()?;
                            return Err(CsplitError::LineOutOfRange(pattern_as_str.to_string()));
                        }
                        offset -= 1;
                    }
                    self.finish_split()?;

                    // if we have to suppress one line after we take the next and do nothing
                    if next_line_suppress_matched {
                        input_iter.next();
                    }
                    return Ok(());
                }
                self.writeln(&line)?;
            }
        } else {
            // With a negative offset we use a buffer to keep the lines within the offset.
            // NOTE: do not drain the buffer of input_iter, in case of an LineOutOfRange error
            // but do not rewind it either since no match should be done within.
            // The consequence is that the buffer may already be full with lines from a previous
            // split, which is taken care of when calling `shrink_buffer_to_size`.
            input_iter.rewind = false;
            if let Some(item) = input_iter.peeked.take() {
                input_iter.buffer.push(item);
            }
            self.match_pending = false;
            let offset_usize = offset.unsigned_abs() as usize;
            // lines of the current split before the match; a negative offset may not go past them
            let mut lines_in_split = input_iter.buffer_len();
            input_iter.set_size_of_buffer(offset_usize);
            while let Some((ln, line)) = input_iter.next() {
                let line = line?;
                let l = line.strip_suffix(b"\n").unwrap_or(&line);
                if regex.is_match(l) {
                    // with a negative offset the covered range still ends at the matched line,
                    // which the buffered context keeps for the next split's content
                    self.current_line = self.current_line.max(ln + 1);
                    if offset_usize > lines_in_split {
                        self.finish_split()?;
                        return Err(CsplitError::LineOutOfRange(pattern_as_str.to_string()));
                    }
                    for line in input_iter.shrink_buffer_to_size() {
                        self.writeln(&line)?;
                    }
                    if self.options.suppress_matched {
                        // since offset_usize is for sure greater than 0
                        // the first element of the buffer should be removed and this
                        // line inserted to be coherent with GNU implementation
                        input_iter.add_line_to_buffer(ln, line);
                    } else {
                        // add 1 to the buffer size to make place for the matched line
                        input_iter.set_size_of_buffer(offset_usize + 1);
                        assert!(
                            input_iter.add_line_to_buffer(ln, line).is_none(),
                            "should be big enough to hold every lines"
                        );
                    }

                    self.finish_split()?;
                    return Ok(());
                }
                lines_in_split += 1;
                if let Some(line) = input_iter.add_line_to_buffer(ln, line) {
                    self.writeln(&line)?;
                }
            }
            // no match, drain the buffer into the current split
            for line in input_iter.drain_buffer() {
                self.writeln(&line)?;
            }
        }

        self.finish_split()?;
        Err(CsplitError::MatchNotFound(pattern_as_str.to_string()))
    }
}

/// An iterator which can output items from a buffer filled externally.
/// This is used to pass matching lines to the next split and to support patterns with a negative offset.
struct InputSplitter<I>
where
    I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
{
    iter: I,
    buffer: Vec<<I as Iterator>::Item>,
    /// the number of elements the buffer may hold
    size: usize,
    /// flag to indicate content off the buffer should be returned instead of off the wrapped
    /// iterator
    rewind: bool,
    /// a line read ahead of the buffer without being part of its content: it is handed out
    /// after the buffered lines, so a following pattern still matches against it
    peeked: Option<<I as Iterator>::Item>,
}

impl<I> InputSplitter<I>
where
    I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
{
    fn new(iter: I) -> Self {
        Self {
            iter,
            buffer: Vec::new(),
            rewind: false,
            size: 1,
            peeked: None,
        }
    }

    /// Rewind the iteration by outputting the buffer's content.
    fn rewind_buffer(&mut self) {
        self.rewind = true;
    }

    /// Shrink the buffer so that its length is equal to the set size, returning an iterator for
    /// the elements that were too much.
    fn shrink_buffer_to_size(&mut self) -> impl Iterator<Item = Vec<u8>> + '_ {
        let shrink_offset = if self.buffer.len() > self.size {
            self.buffer.len() - self.size
        } else {
            0
        };
        self.buffer
            .drain(..shrink_offset)
            .map(|(_, line)| line.unwrap())
    }

    /// Drain the content of the buffer.
    fn drain_buffer(&mut self) -> impl Iterator<Item = Vec<u8>> + '_ {
        self.buffer.drain(..).map(|(_, line)| line.unwrap())
    }

    /// Set the maximum number of lines to keep.
    fn set_size_of_buffer(&mut self, size: usize) {
        self.size = size;
    }

    /// Add a line to the buffer. If the buffer has `self.size` elements, then its head is removed and
    /// the new line is pushed to the buffer. The removed head is then available in the returned
    /// option.
    fn add_line_to_buffer(&mut self, ln: usize, line: Vec<u8>) -> Option<Vec<u8>> {
        if self.rewind {
            self.buffer.insert(0, (ln, Ok(line)));
            None
        } else if self.buffer.len() >= self.size {
            let (_, head_line) = self.buffer.remove(0);
            self.buffer.push((ln, Ok(line)));
            Some(head_line.unwrap())
        } else {
            self.buffer.push((ln, Ok(line)));
            None
        }
    }

    /// Returns the number of lines stored in the buffer
    fn buffer_len(&self) -> usize {
        self.buffer.len()
    }

    /// Returns the line number (0-based) of the last line stored in the buffer.
    fn last_buffered_line(&self) -> Option<usize> {
        self.buffer.last().map(|(ln, _)| *ln)
    }

    /// Returns the line number (0-based) of the line read ahead of the buffer, if any.
    fn peeked_line(&self) -> Option<usize> {
        self.peeked.as_ref().map(|(ln, _)| *ln)
    }

    /// Reads one line straight from the wrapped input, keeping it aside so the next rewound
    /// iteration hands it out after the buffered lines, and reports whether a line was
    /// available. A read error is returned, not reported as a missing line.
    fn take_next_line(&mut self) -> Result<bool, CsplitError> {
        match self.iter.next() {
            Some((ln, line)) => {
                let line = line?;
                self.peeked = Some((ln, Ok(line)));
                self.rewind = true;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

impl<I> Iterator for InputSplitter<I>
where
    I: Iterator<Item = (usize, UResult<Vec<u8>>)>,
{
    type Item = <I as Iterator>::Item;

    fn next(&mut self) -> Option<Self::Item> {
        if self.rewind {
            if !self.buffer.is_empty() {
                return Some(self.buffer.remove(0));
            }
            if let Some(item) = self.peeked.take() {
                return Some(item);
            }
            self.rewind = false;
        }
        self.iter.next()
    }
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<OsString> = args.collect();
    // Kept for the caret in pattern diagnostics, which needs the operands as
    // typed.
    let diag_args = uucore::diagnostics::capture(&args);
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    // get the file to split
    let file_name = matches.get_one::<OsString>(options::FILE).unwrap();

    // get the patterns to split on
    let patterns: Vec<_> = matches
        .get_many::<String>(options::PATTERN)
        .unwrap()
        .map(Borrow::borrow)
        .collect();
    let operands = diagnostics::Operands {
        patterns: &patterns,
        suffix_format: matches
            .get_one::<String>(options::SUFFIX_FORMAT)
            .map(String::as_str),
        digits: matches
            .get_one::<String>(options::DIGITS)
            .map(String::as_str),
    };
    let report = |error| {
        uucore::diagnostics::error_after_report(diag_args.as_deref(), error, |args, error| {
            diagnostics::render(args, &operands, error)
        })
    };

    let options = CsplitOptions::new(&matches).map_err(report)?;
    if file_name == "-" {
        let stdin = io::stdin();
        csplit(&options, &patterns, stdin.lock()).map_err(report)?;
    } else {
        let file = File::open(file_name)
            .map_err_context(|| format!("cannot open {} for reading", file_name.quote()))?;
        csplit(&options, &patterns, BufReader::new(file)).map_err(report)?;
    }
    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("csplit")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("csplit-about"))
        .override_usage(format_usage(&translate!("csplit-usage")))
        .args_override_self(true)
        .infer_long_args(true)
        .arg(
            Arg::new(options::SUFFIX_FORMAT)
                .short('b')
                .long(options::SUFFIX_FORMAT)
                .value_name("FORMAT")
                .allow_hyphen_values(true)
                .help(translate!("csplit-help-suffix-format")),
        )
        .arg(
            Arg::new(options::PREFIX)
                .short('f')
                .long(options::PREFIX)
                .value_name("PREFIX")
                .help(translate!("csplit-help-prefix")),
        )
        .arg(
            Arg::new(options::KEEP_FILES)
                .short('k')
                .long(options::KEEP_FILES)
                .help(translate!("csplit-help-keep-files"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::SUPPRESS_MATCHED)
                .long(options::SUPPRESS_MATCHED)
                .help(translate!("csplit-help-suppress-matched"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::DIGITS)
                .short('n')
                .long(options::DIGITS)
                .value_name("DIGITS")
                .help(translate!("csplit-help-digits")),
        )
        .arg(
            Arg::new(options::QUIET)
                .short('q')
                .long(options::QUIET)
                .visible_short_alias('s')
                .visible_alias("silent")
                .help(translate!("csplit-help-quiet"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::ELIDE_EMPTY_FILES)
                .short('z')
                .long(options::ELIDE_EMPTY_FILES)
                .help(translate!("csplit-help-elide-empty-files"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .required(true)
                .value_hint(clap::ValueHint::FilePath)
                .value_parser(clap::value_parser!(OsString)),
        )
        .arg(
            Arg::new(options::PATTERN)
                .hide(true)
                .action(ArgAction::Append)
                .required(true),
        )
        .after_help(translate!("csplit-after-help"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn input_splitter() {
        let input = vec![
            Ok(b"aaa".to_vec()),
            Ok(b"bbb".to_vec()),
            Ok(b"ccc".to_vec()),
            Ok(b"ddd".to_vec()),
        ];
        let mut input_splitter = InputSplitter::new(input.into_iter().enumerate());

        input_splitter.set_size_of_buffer(2);
        assert_eq!(input_splitter.buffer_len(), 0);

        match input_splitter.next() {
            Some((0, Ok(line))) => {
                assert_eq!(line, b"aaa");
                assert_eq!(input_splitter.add_line_to_buffer(0, line), None);
                assert_eq!(input_splitter.buffer_len(), 1);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((1, Ok(line))) => {
                assert_eq!(line, b"bbb");
                assert_eq!(input_splitter.add_line_to_buffer(1, line), None);
                assert_eq!(input_splitter.buffer_len(), 2);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((2, Ok(line))) => {
                assert_eq!(line, b"ccc");
                assert_eq!(
                    input_splitter.add_line_to_buffer(2, line),
                    Some(b"aaa".to_vec())
                );
                assert_eq!(input_splitter.buffer_len(), 2);
            }
            item => panic!("wrong item: {item:?}"),
        }

        input_splitter.rewind_buffer();

        match input_splitter.next() {
            Some((1, Ok(line))) => {
                assert_eq!(line, b"bbb");
                assert_eq!(input_splitter.buffer_len(), 1);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((2, Ok(line))) => {
                assert_eq!(line, b"ccc");
                assert_eq!(input_splitter.buffer_len(), 0);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((3, Ok(line))) => {
                assert_eq!(line, b"ddd");
                assert_eq!(input_splitter.buffer_len(), 0);
            }
            item => panic!("wrong item: {item:?}"),
        }

        assert!(input_splitter.next().is_none());
    }

    #[test]
    #[allow(clippy::cognitive_complexity)]
    fn input_splitter_interrupt_rewind() {
        let input = vec![
            Ok(b"aaa".to_vec()),
            Ok(b"bbb".to_vec()),
            Ok(b"ccc".to_vec()),
            Ok(b"ddd".to_vec()),
        ];
        let mut input_splitter = InputSplitter::new(input.into_iter().enumerate());

        input_splitter.set_size_of_buffer(3);
        assert_eq!(input_splitter.buffer_len(), 0);

        match input_splitter.next() {
            Some((0, Ok(line))) => {
                assert_eq!(line, b"aaa");
                assert_eq!(input_splitter.add_line_to_buffer(0, line), None);
                assert_eq!(input_splitter.buffer_len(), 1);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((1, Ok(line))) => {
                assert_eq!(line, b"bbb");
                assert_eq!(input_splitter.add_line_to_buffer(1, line), None);
                assert_eq!(input_splitter.buffer_len(), 2);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((2, Ok(line))) => {
                assert_eq!(line, b"ccc");
                assert_eq!(input_splitter.add_line_to_buffer(2, line), None);
                assert_eq!(input_splitter.buffer_len(), 3);
            }
            item => panic!("wrong item: {item:?}"),
        }

        input_splitter.rewind_buffer();

        match input_splitter.next() {
            Some((0, Ok(line))) => {
                assert_eq!(line, b"aaa");
                assert_eq!(input_splitter.add_line_to_buffer(0, line), None);
                assert_eq!(input_splitter.buffer_len(), 3);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((0, Ok(line))) => {
                assert_eq!(line, b"aaa");
                assert_eq!(input_splitter.buffer_len(), 2);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((1, Ok(line))) => {
                assert_eq!(line, b"bbb");
                assert_eq!(input_splitter.buffer_len(), 1);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((2, Ok(line))) => {
                assert_eq!(line, b"ccc");
                assert_eq!(input_splitter.buffer_len(), 0);
            }
            item => panic!("wrong item: {item:?}"),
        }

        match input_splitter.next() {
            Some((3, Ok(line))) => {
                assert_eq!(line, b"ddd");
                assert_eq!(input_splitter.buffer_len(), 0);
            }
            item => panic!("wrong item: {item:?}"),
        }

        assert!(input_splitter.next().is_none());
    }

    #[test]
    fn numeric_operand_post_check_propagates_read_error() {
        let options = CsplitOptions {
            split_name: SplitName::new(None, None, None).unwrap(),
            keep_files: false,
            quiet: true,
            elide_empty_files: false,
            suppress_matched: false,
        };
        let mut writer = SplitWriter::new(&options);
        writer.as_dev_null();
        writer.current_line = 3;
        let input: Vec<UResult<Vec<u8>>> = vec![
            Ok(b"a\n".to_vec()),
            Ok(b"b\n".to_vec()),
            Err(io::Error::other("read failure").into()),
        ];
        let mut splitter = InputSplitter::new(input.into_iter().enumerate());
        let err = writer
            .do_to_line("'2'", 2, &mut splitter)
            .expect_err("the read error must be propagated");
        assert!(
            matches!(err, CsplitError::UError(_)),
            "expected the read error to be propagated, got: {err}"
        );
        assert!(
            err.to_string().contains("read failure"),
            "expected the read error message, got: {err}"
        );
    }
}
