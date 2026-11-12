// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Merge already sorted files.
//!
//! We achieve performance by splitting the tasks of sorting and writing, and reading and parsing between two threads.
//! The threads communicate over channels. There's one channel per file in the direction reader -> sorter, but only
//! one channel from the sorter back to the reader. The channels to the sorter are used to send the read chunks.
//! The sorter reads the next chunk from the channel whenever it needs the next chunk after running out of lines
//! from the previous read of the file. The channel back from the sorter to the reader has two purposes: To allow the reader
//! to reuse memory allocations and to tell the reader which file to read from next.

use std::{
    cmp::Ordering,
    collections::BinaryHeap,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, BufWriter, Read, Write},
    iter,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    rc::Rc,
    sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel},
    thread::{self, JoinHandle},
};

use uucore::error::UResult;
use uucore::fs::FileInformation;
#[cfg(all(unix, not(target_vendor = "apple")))]
use uucore::signals::with_sigpipe_blocked;

use crate::{
    GlobalSettings, Output, SortError,
    chunks::{self, Chunk, RecycledChunk},
    current_open_fd_count, fd_soft_limit, merge_compare, open,
    tmp_dir::{TmpDirWrapper, TmpPath},
};

/// If the output file occurs in the input files as well, copy the contents of the output file
/// and replace its occurrences in the inputs with that copy. Standard input that reads the
/// output file (`sort -m -o f - < f`) is copied as well, from where it is now, to a copy of
/// its own. The copies are returned.
fn replace_output_file_in_input_files(
    files: &mut [OsString],
    output: Option<&OsStr>,
    tmp_dir: &mut TmpDirWrapper,
) -> UResult<Vec<TmpPath>> {
    let mut copies = Vec::new();
    if let Some(output_path) = output.map(Path::new)
        && let Ok(output_info) = FileInformation::from_path(output_path, true)
    {
        // `-` is read from the descriptor, which may be the output file under
        // any name, so compare what it is open on.
        let stdin_is_output = FileInformation::from_file(&io::stdin())
            .is_ok_and(|stdin_info| stdin_info == output_info);
        // One copy of the output file for its path operands, and one of
        // standard input, taken from where it stands.
        let mut path_copy: Option<OsString> = None;
        let mut stdin_copy: Option<OsString> = None;
        for file in files {
            let is_stdin = file == "-";
            // Different hard links have different canonical paths but still
            // share the file that will be truncated when output begins.
            let reads_output = if is_stdin {
                stdin_is_output
            } else {
                FileInformation::from_path(Path::new(file), true)
                    .is_ok_and(|input_info| input_info == output_info)
            };
            if !reads_output {
                continue;
            }
            let slot = if is_stdin {
                &mut stdin_copy
            } else {
                &mut path_copy
            };
            if slot.is_none() {
                let copy = if is_stdin {
                    copy_to_tmp_file(&mut io::stdin().lock(), tmp_dir)?
                } else {
                    let mut source = File::open(output_path)
                        .map_err(|error| SortError::OpenTmpFileFailed { error })?;
                    copy_to_tmp_file(&mut source, tmp_dir)?
                };
                *slot = Some(copy.path().into());
                copies.push(copy);
            }
            if let Some(copy) = slot {
                file.clone_from(copy);
            }
        }
    }
    Ok(copies)
}

/// Copy `source` to a new temporary file. Write through the descriptor
/// `next_file` just opened rather than `fs::copy`, which would put the source's
/// permission bits on the temporary file and undo the 0600 it was created with.
fn copy_to_tmp_file(source: &mut impl Read, tmp_dir: &mut TmpDirWrapper) -> UResult<TmpPath> {
    let (mut copy_file, copy_path) = tmp_dir.next_file()?;
    io::copy(source, &mut copy_file).map_err(|error| SortError::OpenTmpFileFailed { error })?;
    Ok(copy_path)
}

/// Open the merge input `file`. `copies` are the copies returned by
/// [`replace_output_file_in_input_files`].
fn open_input(file: &OsStr, copies: &[TmpPath]) -> UResult<Box<dyn Read + Send>> {
    match copies.iter().find(|copy| Path::new(file) == copy.path()) {
        Some(copy) => Ok(Box::new(
            copy.open()
                .map_err(|error| SortError::OpenTmpFileFailed { error })?,
        )),
        None => open(file),
    }
}

/// Determine the effective merge batch size, enforcing a minimum and respecting the
/// file-descriptor soft limit after reserving stdio/output and a safety margin.
fn effective_merge_batch_size(settings: &GlobalSettings) -> usize {
    const MIN_BATCH_SIZE: usize = 2;
    const RESERVED_TMP_OUTPUT: usize = 1;
    const RESERVED_CTRL_C: usize = 2;
    const RESERVED_RANDOM_SOURCE: usize = 1;
    const SAFETY_MARGIN: usize = 1;
    let mut batch_size = settings.merge_batch_size.max(MIN_BATCH_SIZE);

    if let Some(limit) = fd_soft_limit() {
        let open_fds = current_open_fd_count().unwrap_or(3);
        let mut reserved = RESERVED_TMP_OUTPUT + RESERVED_CTRL_C + SAFETY_MARGIN;
        if settings.salt.is_some() {
            reserved = reserved.saturating_add(RESERVED_RANDOM_SOURCE);
        }
        let available_inputs = limit.saturating_sub(open_fds.saturating_add(reserved));
        if available_inputs >= MIN_BATCH_SIZE {
            batch_size = batch_size.min(available_inputs);
        } else {
            batch_size = MIN_BATCH_SIZE;
        }
    }

    batch_size
}

/// Merge pre-sorted `Box<dyn Read>`s.
///
/// If `settings.merge_batch_size` is greater than the length of `files`, intermediate files will be used.
/// If `settings.compress_prog` is `Some`, intermediate files will be compressed with it.
pub fn merge(
    files: &mut [OsString],
    settings: &GlobalSettings,
    output: Output,
    tmp_dir: &mut TmpDirWrapper,
) -> UResult<()> {
    let copies = replace_output_file_in_input_files(files, output.as_output_name(), tmp_dir)?;
    let files = files
        .iter()
        .map(|file| open_input(file, &copies).map(|inner| PlainMergeInput { inner }));
    if settings.compress_prog.is_none() {
        merge_with_file_limit::<_, _, WriteablePlainTmpFile>(files, settings, output, tmp_dir)
    } else {
        merge_with_file_limit::<_, _, WriteableCompressedTmpFile>(files, settings, output, tmp_dir)
    }
}

// Merge already sorted `MergeInput`s.
pub fn merge_with_file_limit<
    M: MergeInput + 'static,
    F: ExactSizeIterator<Item = UResult<M>>,
    Tmp: WriteableTmpFile + 'static,
>(
    mut files: F,
    settings: &GlobalSettings,
    output: Output,
    tmp_dir: &mut TmpDirWrapper,
) -> UResult<()> {
    let batch_size = effective_merge_batch_size(settings);
    debug_assert!(batch_size >= 2);

    if files.len() <= batch_size {
        let merger = merge_without_limit(files, settings);
        merger?.write_all(settings, output)
    } else {
        let mut temporary_files = vec![];
        while files.len() > 0 {
            // Create the output before opening this batch's inputs, so that
            // creating it doesn't compete with them for file descriptors.
            let tmp_file = Tmp::create(tmp_dir.next_file()?, settings.compress_prog.as_deref())?;
            // Open inputs before blocking SIGPIPE so decompressors inherit the
            // original mask. Finish the output even if opening an input fails.
            let merger = merge_without_limit(files.by_ref().take(batch_size), settings);
            temporary_files.push(tmp_file.write_and_finish(|out| {
                merger?.write_all_to(settings, out, |error| SortError::WriteTmpFileFailed { error })
            })?);
        }
        merge_with_file_limit::<_, _, Tmp>(
            temporary_files
                .into_iter()
                .map(Box::new(|c: Tmp::Closed| c.reopen())
                    as Box<
                        dyn FnMut(Tmp::Closed) -> UResult<<Tmp::Closed as ClosedTmpFile>::Reopened>,
                    >),
            settings,
            output,
            tmp_dir,
        )
    }
}

/// Merge files without limiting how many files are concurrently open.
///
/// It is the responsibility of the caller to ensure that `files` yields only
/// as many files as we are allowed to open concurrently.
fn merge_without_limit<M: MergeInput + 'static, F: Iterator<Item = UResult<M>>>(
    files: F,
    settings: &GlobalSettings,
) -> UResult<FileMerger<'_>> {
    let (request_sender, request_receiver) = channel();
    let mut reader_files: Vec<Option<ReaderFile<M>>> = Vec::with_capacity(files.size_hint().0);
    let mut loaded_receivers = Vec::with_capacity(files.size_hint().0);
    for (file_number, file) in files.enumerate() {
        let file = match file {
            Ok(file) => file,
            Err(error) => {
                for reader_file in reader_files.into_iter().flatten() {
                    let _ = reader_file.file.finished_reading();
                }
                return Err(error);
            }
        };
        let (sender, receiver) = sync_channel(2);
        loaded_receivers.push(receiver);
        reader_files.push(Some(ReaderFile {
            file,
            sender,
            carry_over: vec![],
        }));
        // Send the initial chunk to trigger a read for each file
        request_sender
            .send((file_number, RecycledChunk::new(8 * 1024)))
            .unwrap();
    }

    // Send the second chunk for each file
    for file_number in 0..reader_files.len() {
        request_sender
            .send((file_number, RecycledChunk::new(8 * 1024)))
            .unwrap();
    }

    let reader_join_handle = thread::spawn({
        // The merge comparator (`merge_compare`) compares whole-line locale keys lazily
        // with the ICU collator, so the reader does not need to precompute per-line sort
        // keys. Disabling `fast_locale_collation` here turns `Line::create` into a no-op
        // for that (whole-line, default) mode and avoids the dominant cost of merging
        // already-sorted input. Other modes are unaffected (the flag is already false).
        let mut settings = settings.clone();
        settings.precomputed.fast_locale_collation = false;
        move || {
            reader(
                &request_receiver,
                &mut reader_files,
                &settings,
                settings.line_ending.into(),
            )
        }
    });

    let mut mergeable_files = vec![];

    for (file_number, receiver) in loaded_receivers.into_iter().enumerate() {
        if let Ok(chunk) = receiver.recv() {
            mergeable_files.push(MergeableFile {
                current_chunk: Rc::new(chunk),
                file_number,
                line_idx: 0,
                receiver,
                settings,
            });
        }
    }

    Ok(FileMerger {
        heap: BinaryHeap::from(mergeable_files),
        request_sender,
        prev: None,
        reader_join_handle,
    })
}
/// The struct on the reader thread representing an input file
struct ReaderFile<M: MergeInput> {
    file: M,
    sender: SyncSender<Chunk>,
    carry_over: Vec<u8>,
}

/// The function running on the reader thread.
fn reader(
    recycled_receiver: &Receiver<(usize, RecycledChunk)>,
    files: &mut [Option<ReaderFile<impl MergeInput>>],
    settings: &GlobalSettings,
    separator: u8,
) -> UResult<()> {
    let read_result = read_chunks(recycled_receiver, files, settings, separator);

    // A failed decompressor or an early end to the merge can leave other
    // children running. Close their output pipes and reap all of them.
    let mut cleanup_result = Ok(());
    for reader_file in files.iter_mut().filter_map(Option::take) {
        let result = reader_file.file.finished_reading();
        if cleanup_result.is_ok() {
            cleanup_result = result;
        }
    }
    read_result.and(cleanup_result)
}

/// Read requested chunks until the merge stops requesting them or reading fails.
fn read_chunks(
    recycled_receiver: &Receiver<(usize, RecycledChunk)>,
    files: &mut [Option<ReaderFile<impl MergeInput>>],
    settings: &GlobalSettings,
    separator: u8,
) -> UResult<()> {
    for (file_idx, recycled_chunk) in recycled_receiver {
        if let Some(ReaderFile {
            file,
            sender,
            carry_over,
        }) = &mut files[file_idx]
        {
            let should_continue = chunks::read(
                sender,
                recycled_chunk,
                None,
                carry_over,
                file.as_read(),
                &mut iter::empty(),
                separator,
                settings,
            )?;
            if !should_continue {
                // Remove the file from the list by replacing it with `None`.
                let ReaderFile { file, .. } = files[file_idx].take().unwrap();
                // Depending on the kind of the `MergeInput`, this may delete the file:
                file.finished_reading()?;
            }
        }
    }
    Ok(())
}

/// The struct on the main thread representing an input file
pub struct MergeableFile<'a> {
    current_chunk: Rc<Chunk>,
    line_idx: usize,
    receiver: Receiver<Chunk>,
    file_number: usize,
    settings: &'a GlobalSettings,
}

impl PartialEq for MergeableFile<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for MergeableFile<'_> {}

impl PartialOrd for MergeableFile<'_> {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for MergeableFile<'_> {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        let mut cmp = merge_compare(
            &self.current_chunk.lines()[self.line_idx],
            &other.current_chunk.lines()[other.line_idx],
            self.settings,
            self.current_chunk.line_data(),
            other.current_chunk.line_data(),
        );
        if cmp == Ordering::Equal {
            // To make sorting stable, we need to consider the file number as well,
            // as lines from a file with a lower number are to be considered "earlier".
            cmp = self.file_number.cmp(&other.file_number);
        }
        // BinaryHeap is a max heap. We use it as a min heap, so we need to reverse the ordering.
        cmp.reverse()
    }
}

/// A struct to keep track of the previous line we encountered.
///
/// This is required for deduplication purposes.
struct PreviousLine {
    chunk: Rc<Chunk>,
    line_idx: usize,
    file_number: usize,
}

/// Merges files together. This is **not** an iterator because of lifetime problems.
struct FileMerger<'a> {
    heap: BinaryHeap<MergeableFile<'a>>,
    request_sender: Sender<(usize, RecycledChunk)>,
    prev: Option<PreviousLine>,
    reader_join_handle: JoinHandle<UResult<()>>,
}

impl FileMerger<'_> {
    /// Write the merged contents to the output file.
    fn write_all(self, settings: &GlobalSettings, output: Output) -> UResult<()> {
        let write_failed = output.write_failed();
        let mut out = output.into_write()?;
        self.write_all_to(settings, &mut out, &write_failed)?;
        out.flush().map_err(|error| write_failed(error).into())
    }

    /// Write the merged contents to `out`, mapping write errors with `write_failed`.
    fn write_all_to(
        mut self,
        settings: &GlobalSettings,
        out: &mut impl Write,
        write_failed: impl FnOnce(io::Error) -> SortError,
    ) -> UResult<()> {
        let write_result = loop {
            match self.write_next(out, settings) {
                Ok(true) => (),
                Ok(false) => break Ok(()),
                Err(error) => {
                    // Don't return yet: we still have to shut the reader thread down in an
                    // orderly fashion below. Returning here would drop our receivers while
                    // the reader is still sending, and `chunks::read` unwraps that send.
                    break Err(error);
                }
            }
        };

        let Self {
            heap,
            request_sender,
            reader_join_handle,
            ..
        } = self;

        // Stop asking for chunks, so the reader runs out of work and returns.
        drop(request_sender);
        // Until it does, keep draining the files it might still be sending to. We have to
        // poll all of them in turn rather than draining one at a time: the reader can be
        // blocked on any one channel, and blocking on a different one would deadlock.
        let mut files = heap.into_vec();
        while !files.is_empty() {
            files.retain(|file| {
                !matches!(file.receiver.try_recv(), Err(TryRecvError::Disconnected))
            });
            thread::yield_now();
        }

        let reader_result = reader_join_handle.join().unwrap();
        // A write failure is what the user needs to hear about; the reader hitting an error
        // on the way down is secondary.
        write_result
            .map_err(|error| write_failed(error).into())
            .and(reader_result)
    }

    fn write_next(
        &mut self,
        writer: &mut impl Write,
        settings: &GlobalSettings,
    ) -> io::Result<bool> {
        if let Some(file) = self.heap.peek() {
            let prev = self.prev.replace(PreviousLine {
                chunk: file.current_chunk.clone(),
                line_idx: file.line_idx,
                file_number: file.file_number,
            });

            file.current_chunk.with_dependent(|_, contents| {
                let current_line = &contents.lines[file.line_idx];
                if settings.unique
                    && let Some(prev) = &prev
                {
                    let cmp = merge_compare(
                        &prev.chunk.lines()[prev.line_idx],
                        current_line,
                        settings,
                        prev.chunk.line_data(),
                        file.current_chunk.line_data(),
                    );
                    if cmp == Ordering::Equal {
                        return Ok(());
                    }
                }
                current_line.write(writer, settings)
            })?;

            let was_last_line_for_file = file.current_chunk.lines().len() == file.line_idx + 1;

            if was_last_line_for_file {
                if let Ok(next_chunk) = file.receiver.recv() {
                    let mut file = self.heap.peek_mut().unwrap();
                    file.current_chunk = Rc::new(next_chunk);
                    file.line_idx = 0;
                } else {
                    self.heap.pop();
                }
            } else {
                // This will cause the comparison to use a different line and the heap to readjust.
                self.heap.peek_mut().unwrap().line_idx += 1;
            }

            if let Some(prev) = prev
                && let Ok(prev_chunk) = Rc::try_unwrap(prev.chunk)
            {
                // If nothing is referencing the previous chunk anymore, this means that the previous line
                // was the last line of the chunk. We can recycle the chunk.
                self.request_sender
                    .send((prev.file_number, prev_chunk.recycle()))
                    .ok();
            }
        }
        Ok(!self.heap.is_empty())
    }
}

/// Wait for the child to exit and check its exit code.
fn check_child_success(mut child: Child, program: &str) -> UResult<()> {
    let status = child
        .wait()
        .map_err(|error| SortError::CompressProgWaitFailed {
            prog: program.to_owned(),
            error,
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(SortError::CompressProgTerminatedAbnormally {
            prog: program.to_owned(),
        }
        .into())
    }
}

/// A temporary file that can be written to.
pub trait WriteableTmpFile: Sized {
    type Closed: ClosedTmpFile;
    type InnerWrite: Write;
    fn create(file: (File, TmpPath), compress_prog: Option<&str>) -> UResult<Self>;
    /// Closes the temporary file.
    fn finished_writing(self) -> UResult<Self::Closed>;
    fn as_write(&mut self) -> &mut Self::InnerWrite;

    /// Writes and closes the temporary file, including cleanup on write errors.
    fn write_and_finish(
        self,
        write: impl FnOnce(&mut Self::InnerWrite) -> UResult<()>,
    ) -> UResult<Self::Closed> {
        write_and_finish_tmp(self, write)
    }
}

fn write_and_finish_tmp<Tmp: WriteableTmpFile>(
    mut tmp_file: Tmp,
    write: impl FnOnce(&mut Tmp::InnerWrite) -> UResult<()>,
) -> UResult<Tmp::Closed> {
    let write_result = write(tmp_file.as_write());
    // Close the pipe and wait for the compressor even if writing failed.
    let finished_result = tmp_file.finished_writing();
    write_result.and(finished_result)
}
/// A temporary file that is (temporarily) closed, but can be reopened.
pub trait ClosedTmpFile {
    type Reopened: MergeInput;
    /// Reopens the temporary file.
    fn reopen(self) -> UResult<Self::Reopened>;
}
/// A pre-sorted input for merging.
pub trait MergeInput: Send {
    type InnerRead: Read;
    /// Cleans this `MergeInput` up.
    /// Implementations may delete the backing file.
    fn finished_reading(self) -> UResult<()>;
    fn as_read(&mut self) -> &mut Self::InnerRead;
}

pub struct WriteablePlainTmpFile {
    path: TmpPath,
    file: BufWriter<File>,
}
pub struct ClosedPlainTmpFile {
    path: TmpPath,
}
pub struct PlainTmpMergeInput {
    path: TmpPath,
    file: File,
}
impl WriteableTmpFile for WriteablePlainTmpFile {
    type Closed = ClosedPlainTmpFile;
    type InnerWrite = BufWriter<File>;

    fn create((file, path): (File, TmpPath), _: Option<&str>) -> UResult<Self> {
        Ok(Self {
            file: BufWriter::new(file),
            path,
        })
    }

    fn finished_writing(mut self) -> UResult<Self::Closed> {
        self.file
            .flush()
            .map_err(|error| SortError::WriteTmpFileFailed { error })?;
        Ok(ClosedPlainTmpFile { path: self.path })
    }

    fn as_write(&mut self) -> &mut Self::InnerWrite {
        &mut self.file
    }
}
impl ClosedTmpFile for ClosedPlainTmpFile {
    type Reopened = PlainTmpMergeInput;
    fn reopen(self) -> UResult<Self::Reopened> {
        Ok(PlainTmpMergeInput {
            file: self
                .path
                .open()
                .map_err(|error| SortError::OpenTmpFileFailed { error })?,
            path: self.path,
        })
    }
}
impl MergeInput for PlainTmpMergeInput {
    type InnerRead = File;

    fn finished_reading(self) -> UResult<()> {
        // we ignore failures to delete the temporary file,
        // because there is a race at the end of the execution and the whole
        // temporary directory might already be gone.
        // Close the file first: removing it briefly takes another descriptor.
        drop(self.file);
        self.path.remove();
        Ok(())
    }

    fn as_read(&mut self) -> &mut Self::InnerRead {
        &mut self.file
    }
}

pub struct WriteableCompressedTmpFile {
    path: TmpPath,
    compress_prog: String,
    child: Child,
    child_stdin: BufWriter<ChildStdin>,
}
pub struct ClosedCompressedTmpFile {
    path: TmpPath,
    compress_prog: String,
}
pub struct CompressedTmpMergeInput {
    path: TmpPath,
    compress_prog: String,
    child: Child,
    child_stdout: ChildStdout,
}
impl WriteableTmpFile for WriteableCompressedTmpFile {
    type Closed = ClosedCompressedTmpFile;
    type InnerWrite = BufWriter<ChildStdin>;

    fn create((file, path): (File, TmpPath), compress_prog: Option<&str>) -> UResult<Self> {
        let compress_prog = compress_prog.unwrap();
        let mut command = Command::new(compress_prog);
        command.stdin(Stdio::piped()).stdout(file);
        let mut child = command
            .spawn()
            .map_err(|err| SortError::CompressProgExecutionFailed {
                prog: compress_prog.to_owned(),
                error: err,
            })?;
        let child_stdin = child.stdin.take().unwrap();
        #[cfg(target_vendor = "apple")]
        if let Err(error) = uucore::signals::disable_pipe_errors_for_fd(&child_stdin) {
            drop(child_stdin);
            let _ = child.kill();
            let _ = child.wait();
            return Err(SortError::WriteTmpFileFailed { error }.into());
        }
        Ok(Self {
            path,
            compress_prog: compress_prog.to_owned(),
            child,
            child_stdin: BufWriter::new(child_stdin),
        })
    }

    fn finished_writing(mut self) -> UResult<Self::Closed> {
        let flush_result = self.child_stdin.flush();
        drop(self.child_stdin);
        let child_result = check_child_success(self.child, &self.compress_prog);
        flush_result.map_err(|error| SortError::WriteTmpFileFailed { error })?;
        child_result?;
        Ok(ClosedCompressedTmpFile {
            path: self.path,
            compress_prog: self.compress_prog,
        })
    }

    fn as_write(&mut self) -> &mut Self::InnerWrite {
        &mut self.child_stdin
    }

    fn write_and_finish(
        self,
        write: impl FnOnce(&mut Self::InnerWrite) -> UResult<()>,
    ) -> UResult<Self::Closed> {
        // The child has already been spawned, so it does not inherit the blocked
        // mask. Keep writes, the final flush and pipe closure inside the scope.
        #[cfg(all(unix, not(target_vendor = "apple")))]
        return with_sigpipe_blocked(|| Ok(write_and_finish_tmp(self, write)))
            .map_err(|error| SortError::WriteTmpFileFailed { error })?;
        #[cfg(any(not(unix), target_vendor = "apple"))]
        write_and_finish_tmp(self, write)
    }
}
impl ClosedTmpFile for ClosedCompressedTmpFile {
    type Reopened = CompressedTmpMergeInput;

    fn reopen(self) -> UResult<Self::Reopened> {
        let mut command = Command::new(&self.compress_prog);
        // mirroring what is done for ClosedPlainTmpFile
        let file = self
            .path
            .open()
            .map_err(|error| SortError::OpenTmpFileFailed { error })?;
        command.stdin(file).stdout(Stdio::piped()).arg("-d");
        let mut child = command
            .spawn()
            .map_err(|err| SortError::CompressProgExecutionFailed {
                prog: self.compress_prog.clone(),
                error: err,
            })?;
        let child_stdout = child.stdout.take().unwrap();
        Ok(CompressedTmpMergeInput {
            path: self.path,
            compress_prog: self.compress_prog,
            child,
            child_stdout,
        })
    }
}
impl MergeInput for CompressedTmpMergeInput {
    type InnerRead = ChildStdout;

    fn finished_reading(self) -> UResult<()> {
        // Explicitly close stdout before waiting on the child process.
        #[allow(clippy::drop_non_drop)]
        drop(self.child_stdout);
        check_child_success(self.child, &self.compress_prog)?;
        self.path.remove();
        Ok(())
    }

    fn as_read(&mut self) -> &mut Self::InnerRead {
        &mut self.child_stdout
    }
}

pub struct PlainMergeInput<R: Read + Send> {
    inner: R,
}
impl<R: Read + Send> MergeInput for PlainMergeInput<R> {
    type InnerRead = R;
    fn finished_reading(self) -> UResult<()> {
        Ok(())
    }
    fn as_read(&mut self) -> &mut Self::InnerRead {
        &mut self.inner
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn compression_pipe_final_flush_error() {
        const CHILD_MODE: &str = "UU_SORT_TEST_COMPRESSION_PIPE_FLUSH";

        if let Ok(mode) = std::env::var(CHILD_MODE) {
            // SAFETY: SIG_DFL is a predefined disposition, not a custom handler.
            unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
            let dir = tempfile::tempdir().unwrap();
            let mut tmp_dir = TmpDirWrapper::new(dir.path().to_owned());
            let mut tmp_file =
                WriteableCompressedTmpFile::create(tmp_dir.next_file().unwrap(), Some("true"))
                    .unwrap();
            // Ensure the reader has closed the pipe before the buffered write.
            assert!(tmp_file.child.wait().unwrap().success());
            let error = tmp_file
                .write_and_finish(|writer| {
                    writer.write_all(b"x").unwrap();
                    assert_eq!(writer.buffer(), b"x");
                    if mode == "write-error" {
                        Err(uucore::error::USimpleError::new(2, "test write error"))
                    } else {
                        Ok(())
                    }
                })
                .err()
                .unwrap();
            assert_eq!(error.code(), 2);
            if mode == "write-error" {
                assert!(error.to_string().contains("test write error"));
            }
            return;
        }

        // Signal dispositions are process-wide: isolate from the test runner.
        for mode in ["flush-error", "write-error"] {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "merge::tests::compression_pipe_final_flush_error",
                    "--nocapture",
                ])
                .env(CHILD_MODE, mode)
                .output()
                .unwrap();
            assert!(output.status.success(), "{mode}: {output:?}");
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        }
    }

    #[test]
    #[cfg(target_vendor = "apple")]
    fn compression_pipe_suppresses_sigpipe_before_writing() {
        use std::os::fd::AsRawFd;

        // Darwin's <sys/fcntl.h> defines this command, but libc does not expose it.
        const F_GETNOSIGPIPE: libc::c_int = 74;

        let dir = tempfile::tempdir().unwrap();
        let mut tmp_dir = TmpDirWrapper::new(dir.path().to_owned());
        let tmp_file =
            WriteableCompressedTmpFile::create(tmp_dir.next_file().unwrap(), Some("cat")).unwrap();

        let fd = tmp_file.child_stdin.get_ref().as_raw_fd();
        // SAFETY: fd is valid and this command takes no additional arguments.
        let no_sigpipe = unsafe { libc::fcntl(fd, F_GETNOSIGPIPE) };
        tmp_file.finished_writing().unwrap();
        assert_eq!(no_sigpipe, 1, "SIGPIPE must be suppressed during creation");
    }

    /// When the output file is also an input it is copied to a temporary file
    /// first. That copy must stay private to the owner: `fs::copy` would carry the
    /// source's 0644 over and undo what `next_file` created the file with.
    #[test]
    fn output_copy_keeps_the_tmp_file_private() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::write(&out, b"a\n").unwrap();
        fs::set_permissions(&out, fs::Permissions::from_mode(0o644)).unwrap();

        let mut tmp_dir = TmpDirWrapper::new(dir.path().to_owned());
        let mut files = vec![out.clone().into_os_string()];
        replace_output_file_in_input_files(&mut files, Some(out.as_os_str()), &mut tmp_dir)
            .unwrap();

        let copy = Path::new(&files[0]);
        assert_ne!(copy, out, "the input was not replaced by a copy");
        assert_eq!(
            fs::metadata(copy).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read(copy).unwrap(), b"a\n");
    }

    /// The copy of the output file is only read while it is the file sort
    /// created: once the temporary directory's path leads elsewhere, the file
    /// found at its name there is not read.
    #[test]
    #[cfg(not(target_os = "redox"))]
    fn output_copy_is_not_read_through_a_replaced_tmp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("0"), b"other\n").unwrap();
        let out = dir.path().join("out");
        fs::write(&out, b"a\n").unwrap();

        let mut tmp_dir = TmpDirWrapper::new(dir.path().to_owned());
        let mut files = vec![out.clone().into_os_string()];
        let copies =
            replace_output_file_in_input_files(&mut files, Some(out.as_os_str()), &mut tmp_dir)
                .unwrap();
        let tmp = copies[0].path().parent().unwrap();
        fs::rename(tmp, dir.path().join("moved")).unwrap();
        std::os::unix::fs::symlink(other.path(), tmp).unwrap();

        assert!(open_input(&files[0], &copies).is_err());
    }

    /// A temporary file that is being merged when the directory's path is made
    /// to lead elsewhere: removing it afterwards leaves the file of the same
    /// name there alone.
    #[test]
    #[cfg(not(target_os = "redox"))]
    fn finished_input_is_not_removed_through_a_replaced_tmp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("0"), b"other\n").unwrap();

        let mut tmp_dir = TmpDirWrapper::new(dir.path().to_owned());
        let input = WriteablePlainTmpFile::create(tmp_dir.next_file().unwrap(), None)
            .unwrap()
            .finished_writing()
            .unwrap()
            .reopen()
            .unwrap();
        let tmp = input.path.path().parent().unwrap().to_owned();
        fs::rename(&tmp, dir.path().join("moved")).unwrap();
        std::os::unix::fs::symlink(other.path(), &tmp).unwrap();
        input.finished_reading().unwrap();

        assert_eq!(fs::read(other.path().join("0")).unwrap(), b"other\n");
    }
}
