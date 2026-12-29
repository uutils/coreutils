// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! Check if a file is ordered

use crate::{
    GlobalSettings, SortError,
    chunks::{self, Chunk, RecycledChunk},
    compare_by, open,
};
use itertools::Itertools;
use std::{
    cmp::Ordering,
    ffi::OsStr,
    io::{Write, stderr},
};
#[cfg(not(target_os = "wasi"))]
use std::{
    io::Read,
    iter,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
};
use uucore::error::{UError, UResult};
use uucore::line_ending::LineEnding;

fn buffer_size(settings: &GlobalSettings) -> usize {
    if settings.buffer_size < 100 * 1024 {
        // when the buffer size is smaller than 100KiB we choose it instead of the default.
        // this improves testability.
        settings.buffer_size
    } else {
        100 * 1024
    }
}

/// Builds the error for the first out-of-order line.
///
/// The diagnostic ends with the line terminator in use. The usual error
/// printing always ends with a newline, so with `-z` the message is written
/// here and the returned error is silent.
fn disorder_error(
    path: &OsStr,
    line_number: usize,
    line: &[u8],
    settings: &GlobalSettings,
) -> Box<dyn UError> {
    let mut silent = settings.check_silent;
    let error = |silent| SortError::Disorder {
        file: path.to_owned(),
        line_number,
        line: String::from_utf8_lossy(line).into_owned(),
        silent,
    };
    if !silent && settings.line_ending == LineEnding::Nul {
        let msg = format!("{}: {}\0", uucore::util_name(), error(false));
        let _ = stderr().write_all(msg.as_bytes());
        silent = true;
    }
    error(silent).into()
}

/// Checks `chunk` against the end of `prev_chunk` (if any) and within itself.
///
/// Returns [`SortError::Disorder`] for the first line that violates the requested
/// ordering. `line_idx` is the running line count and is advanced as lines are checked.
fn check_chunk(
    path: &OsStr,
    settings: &GlobalSettings,
    max_allowed_cmp: Ordering,
    prev_chunk: Option<&Chunk>,
    chunk: &Chunk,
    line_idx: &mut usize,
) -> UResult<()> {
    *line_idx += 1;
    if let Some(prev_chunk) = prev_chunk {
        // Check if the first element of the new chunk is greater than the last
        // element from the previous chunk
        let prev_last = prev_chunk.lines().last().unwrap();
        let new_first = chunk.lines().first().unwrap();

        if compare_by(
            prev_last,
            new_first,
            settings,
            prev_chunk.line_data(),
            chunk.line_data(),
        ) > max_allowed_cmp
        {
            return Err(disorder_error(path, *line_idx, new_first.line, settings));
        }
    }

    for (a, b) in chunk.lines().iter().tuple_windows() {
        *line_idx += 1;
        if compare_by(a, b, settings, chunk.line_data(), chunk.line_data()) > max_allowed_cmp {
            return Err(disorder_error(path, *line_idx, b.line, settings));
        }
    }

    Ok(())
}

/// Check if the file at `path` is ordered.
///
/// # Returns
///
/// The code we should exit with.
#[cfg(not(target_os = "wasi"))]
pub fn check(path: &OsStr, settings: &GlobalSettings) -> UResult<()> {
    let max_allowed_cmp = if settings.unique {
        // If `unique` is enabled, the previous line must compare _less_ to the next one.
        Ordering::Less
    } else {
        // Otherwise, the line previous line must compare _less or equal_ to the next one.
        Ordering::Equal
    };
    let file = open(path)?;
    let (recycled_sender, recycled_receiver) = sync_channel(2);
    let (loaded_sender, loaded_receiver) = sync_channel(2);
    let reader_join_handle = thread::spawn({
        let settings = settings.clone();
        move || reader(file, &recycled_receiver, &loaded_sender, &settings)
    });
    for _ in 0..2 {
        let _ = recycled_sender.send(RecycledChunk::new(buffer_size(settings)));
    }

    let mut prev_chunk: Option<Chunk> = None;
    let mut line_idx = 0;
    let mut result: UResult<()> = Ok(());
    // Note that we iterate over a reference, so that `loaded_receiver` is still alive
    // once we stop: `chunks::read` unwraps its `send`, so dropping our end while the
    // reader thread is still going would panic it. Since we stop at the *first*
    // disorder, the reader is usually still working at that point, so we shut it down
    // in an orderly fashion below instead of just dropping our end.
    'outer: for chunk in &loaded_receiver {
        if let Err(e) = check_chunk(
            path,
            settings,
            max_allowed_cmp,
            prev_chunk.as_ref(),
            &chunk,
            &mut line_idx,
        ) {
            result = Err(e);
            break 'outer;
        }
        if let Some(prev_chunk) = prev_chunk.take() {
            let _ = recycled_sender.send(prev_chunk.recycle());
        }

        prev_chunk = Some(chunk);
    }

    // Stop handing out buffers, so the reader runs out of work, then drain anything it
    // has already produced. This lets its in-flight `send` complete instead of failing,
    // and terminates because the reader can only own the (at most two) recycled chunks
    // that are still outstanding.
    drop(recycled_sender);
    while loaded_receiver.recv().is_ok() {}

    // A read error ends the input early, so without this the part read so far
    // would be checked and reported as sorted.
    let reader_result = reader_join_handle.join().unwrap();
    result.and(reader_result)
}

/// Check if the file at `path` is ordered.
///
/// WASI has no threads, so chunks are read and checked on the current thread,
/// one chunk at a time, stopping as soon as a disorder is found.
#[cfg(target_os = "wasi")]
pub fn check(path: &OsStr, settings: &GlobalSettings) -> UResult<()> {
    let max_allowed_cmp = if settings.unique {
        Ordering::Less
    } else {
        Ordering::Equal
    };

    let mut file = open(path)?;
    let mut carry_over = vec![];
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let mut prev_chunk: Option<Chunk> = None;
    let mut line_idx = 0;
    loop {
        let recycled = RecycledChunk::new(buffer_size(settings));
        let should_continue = chunks::read(
            &sender,
            recycled,
            None,
            &mut carry_over,
            &mut file,
            &mut std::iter::empty(),
            settings.line_ending.into(),
            settings,
        )?;
        while let Ok(chunk) = receiver.try_recv() {
            check_chunk(
                path,
                settings,
                max_allowed_cmp,
                prev_chunk.as_ref(),
                &chunk,
                &mut line_idx,
            )?;
            prev_chunk = Some(chunk);
        }
        if !should_continue {
            break;
        }
    }
    Ok(())
}

/// The function running on the reader thread.
#[cfg(not(target_os = "wasi"))]
fn reader(
    mut file: Box<dyn Read + Send>,
    receiver: &Receiver<RecycledChunk>,
    sender: &SyncSender<Chunk>,
    settings: &GlobalSettings,
) -> UResult<()> {
    let mut carry_over = vec![];
    for recycled_chunk in receiver {
        let should_continue = chunks::read(
            sender,
            recycled_chunk,
            None,
            &mut carry_over,
            &mut file,
            &mut iter::empty(),
            settings.line_ending.into(),
            settings,
        )?;
        if !should_continue {
            break;
        }
    }
    Ok(())
}
