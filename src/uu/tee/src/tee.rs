// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore BADF nopipe

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Error, ErrorKind, Write};
use std::path::PathBuf;
use uucore::display::Quotable;
use uucore::error::{UResult, strip_errno};
use uucore::{show_error, translate};

mod cli;
pub use crate::cli::uu_app;
use crate::cli::{Options, OutputErrorMode, options};

#[cfg(all(unix, not(target_os = "fuchsia")))]
use uucore::signals::{disable_pipe_errors, ignore_interrupts};

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let append = matches.get_flag(options::APPEND);
    let ignore_interrupts = matches.get_flag(options::IGNORE_INTERRUPTS);
    let ignore_pipe_errors = matches.get_flag(options::IGNORE_PIPE_ERRORS);
    let output_error = matches
        .get_one::<String>(options::OUTPUT_ERROR)
        .map(|s| match s.as_str() {
            "warn" => OutputErrorMode::Warn,
            "warn-nopipe" => OutputErrorMode::WarnNoPipe,
            "exit" => OutputErrorMode::Exit,
            "exit-nopipe" => OutputErrorMode::ExitNoPipe,
            _ => unreachable!("clap excluded it"),
        })
        .or_else(|| ignore_pipe_errors.then_some(OutputErrorMode::WarnNoPipe));

    let files = matches
        .get_many::<OsString>(options::FILE)
        .map(|v| v.cloned().collect())
        .unwrap_or_default();

    let options = Options {
        append,
        ignore_interrupts,
        files,
        output_error,
    };

    tee(&options).map_err(|_| 1.into())
}

fn tee(options: &Options) -> Result<(), ()> {
    #[cfg(all(unix, not(target_os = "fuchsia")))]
    if options.ignore_interrupts {
        ignore_interrupts().map_err(|_| ())?;
    }
    #[cfg(all(unix, not(target_os = "fuchsia")))]
    if options.output_error.is_some() {
        disable_pipe_errors().map_err(|_| ())?;
    }

    let mut writers: Vec<NamedWriter> = options
        .files
        .iter()
        .filter_map(|file| open(file, options.append, options.output_error.as_ref()))
        .collect::<io::Result<Vec<NamedWriter>>>()
        .map_err(|_| ())?;
    let all_open_succeed = writers.len() == options.files.len();

    writers.insert(
        0,
        NamedWriter::new(
            translate!("tee-standard-output").into(),
            #[cfg(not(windows))]
            Writer::Stdout(uucore::io::RawWriter(rustix::stdio::stdout())),
            #[cfg(windows)]
            Writer::Stdout(io::stdout()),
        ),
    );

    let mut output = MultiWriter::new(writers, options.output_error);

    // don't use io::copy since content of 1 read should be immediately written for posix requirement
    output.copy_unbuffered()?;
    if all_open_succeed && output.ignored_errors == 0 {
        return Ok(());
    }
    Err(())
}

/// Tries to open the indicated file and return it. Reports an error if that's not possible.
/// If that error should lead to program termination, this function returns Some(Err()),
/// otherwise it returns None.
fn open(
    name: &OsString,
    append: bool,
    output_error: Option<&OutputErrorMode>,
) -> Option<io::Result<NamedWriter>> {
    let path = PathBuf::from(name);
    let mut options = OpenOptions::new();
    let mode = if append {
        options.append(true)
    } else {
        options.truncate(true)
    };
    match mode.write(true).create(true).open(path.as_path()) {
        Ok(file) => Some(Ok(NamedWriter::new(name.clone(), Writer::File(file)))),
        Err(f) => {
            show_error!("{}: {}", name.maybe_quote(), strip_errno(&f));
            match output_error {
                Some(OutputErrorMode::Exit | OutputErrorMode::ExitNoPipe) => Some(Err(f)),
                _ => None,
            }
        }
    }
}

struct MultiWriter {
    writers: Vec<NamedWriter>,
    output_error_mode: Option<OutputErrorMode>,
    ignored_errors: usize,
    aborted: bool,
}

impl MultiWriter {
    /// Copies all bytes from the input buffer to the output buffer
    /// without buffering which is POSIX requirement.
    pub fn copy_unbuffered(&mut self) -> Result<(), ()> {
        #[cfg(windows)]
        use io::Read as _;
        const BUF_SIZE: usize = 32 * 1024;
        #[cfg(not(windows))]
        let input = rustix::stdio::stdin();
        #[cfg(windows)]
        let mut input = io::stdin();
        // needs 2 pipes to duplicate input multiple times
        // freeze by max size since system allocates pipe smaller than default size when user has pages more than fs.pipe-user-pages-soft
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Ok((mut pipe_read, mut pipe_write)) = uucore::pipes::pipe::<true>()
            && let Ok((mut pipe2_read, mut pipe2_write)) = uucore::pipes::pipe::<true>()
        {
            use uucore::pipes::MAX_ROOTLESS_PIPE_SIZE;
            // improve throughput when stdout is pipe, but no needed to be same size with broker.
            let _ = rustix::pipe::fcntl_setpipe_size(&self.writers[0], MAX_ROOTLESS_PIPE_SIZE);
            macro_rules! splice_or_detach {
                ($pipe_read:ident, $pipe_write:ident, $writer:expr, $len:expr) => {
                    if let Err(e) = uucore::pipes::drain_pipe(&$pipe_read, &$writer, $len) {
                        self.aborted |= process_error(
                            self.output_error_mode,
                            e,
                            &$writer,
                            &mut self.ignored_errors,
                        ).is_err();
                        $writer.name.clear(); //mark as exited
                        // the failed write can leave bytes in the pipe: replace it with an empty one.
                        // Free it first, so that the new one does not need more file descriptors.
                        drop($pipe_read);
                        drop($pipe_write);
                        match uucore::pipes::pipe::<true>() {
                            Ok(pipe) => ($pipe_read, $pipe_write) = pipe,
                            Err(e) => {
                                show_error!("{}", strip_errno(&e));
                                return Err(());
                            }
                        }
                    }
                };
            }
            while self.wait_for_input(input)
                && let Ok(s) = uucore::pipes::splice(&input, &pipe_write, MAX_ROOTLESS_PIPE_SIZE)
            {
                if s == 0 {
                    return Ok(());
                }
                let Some((last, others)) = self.writers.split_last_mut() else {
                    // all writers exited
                    return Ok(());
                };
                for other in others {
                    // do not consume input
                    let tee_res = uucore::pipes::tee(&pipe_read, &pipe2_write, s);
                    assert_eq!(tee_res, Ok(s), "2nd pipe should have enough spare");
                    splice_or_detach!(pipe2_read, pipe2_write, *other, s);
                }
                // last one consumes input
                splice_or_detach!(pipe_read, pipe_write, *last, s);
                self.writers.retain(|w| !w.name.is_empty());
                if self.aborted {
                    return Err(());
                }
            }
        }

        #[cfg(not(windows))]
        let mut buf = [std::mem::MaybeUninit::<u8>::uninit(); BUF_SIZE];
        // todo: avoid cost by 0-fill keeping throughput
        #[cfg(windows)]
        let mut buf = [0u8; BUF_SIZE];
        loop {
            #[cfg(any(target_os = "linux", target_os = "android"))]
            if !self.wait_for_input(input) {
                return Ok(());
            }
            #[cfg(not(windows))]
            let res = rustix::io::read(input, &mut buf)
                .map(|f| f.0)
                .map_err(Error::from);
            #[cfg(windows)]
            let res = input.read(&mut buf).map(|n| &buf[..n]);
            match res {
                Ok([]) => return Ok(()), // end of file
                Ok(slice) => self.write_flush(slice)?,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => {
                    show_error!(
                        "{}",
                        translate!("tee-error-stdin", "error" => strip_errno(&e))
                    );
                    return Err(());
                }
            }
            if self.writers.is_empty() {
                // all writers exited
                return Ok(());
            }
        }
    }

    /// Waits until there is input to read, and drops the outputs whose reader goes away
    /// in the meantime.
    ///
    /// A closed pipe is otherwise only noticed by writing to it, which cannot happen as
    /// long as the input is idle. This matters only if broken pipes are not errors, and
    /// if all outputs are pipes: any other output keeps `tee` running anyway.
    ///
    /// Returns `false` if no output is left.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn wait_for_input(&mut self, input: rustix::fd::BorrowedFd<'_>) -> bool {
        use rustix::event::{PollFd, PollFlags, poll};

        if !matches!(
            self.output_error_mode,
            Some(OutputErrorMode::WarnNoPipe | OutputErrorMode::ExitNoPipe)
        ) {
            return true;
        }
        while !self.writers.is_empty() && self.writers.iter().all(|w| w.is_pipe) {
            // No event is requested for the outputs, since `ERR` is always reported.
            let mut fds: Vec<_> = std::iter::once(PollFd::new(&input, PollFlags::IN))
                .chain(
                    self.writers
                        .iter()
                        .map(|w| PollFd::new(w, PollFlags::empty())),
                )
                .collect();
            match poll(&mut fds, None) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                // let the read report what is wrong
                Err(_) => return true,
            }
            let input_ready = !fds[0].revents().is_empty();
            let broken: Vec<_> = fds[1..]
                .iter()
                .map(|fd| fd.revents().contains(PollFlags::ERR))
                .collect();
            let mut broken = broken.into_iter();
            self.writers.retain(|_| broken.next() != Some(true));
            if input_ready {
                break;
            }
        }
        !self.writers.is_empty()
    }

    fn new(writers: Vec<NamedWriter>, output_error_mode: Option<OutputErrorMode>) -> Self {
        Self {
            writers,
            output_error_mode,
            ignored_errors: 0,
            aborted: false,
        }
    }

    fn write_flush(&mut self, buf: &[u8]) -> Result<(), ()> {
        let mode = self.output_error_mode;
        self.writers
            .retain_mut(|writer| match writer.inner.write_all(buf) {
                Ok(()) => true,
                Err(e) => {
                    self.aborted |=
                        process_error(mode, e, writer, &mut self.ignored_errors).is_err();
                    false
                }
            });
        if self.aborted {
            return Err(());
        }
        Ok(())
    }
}

fn process_error(
    mode: Option<OutputErrorMode>,
    e: Error,
    writer: &NamedWriter,
    ignored_errors: &mut usize,
) -> Result<(), ()> {
    let ignore_pipe = matches!(
        mode,
        None | Some(OutputErrorMode::WarnNoPipe | OutputErrorMode::ExitNoPipe)
    );

    if ignore_pipe && e.kind() == ErrorKind::BrokenPipe {
        return Ok(());
    }
    show_error!("{}: {}", writer.name.maybe_quote(), strip_errno(&e));
    if let Some(OutputErrorMode::Exit | OutputErrorMode::ExitNoPipe) = mode {
        Err(())
    } else {
        *ignored_errors += 1;
        Ok(())
    }
}

enum Writer {
    File(std::fs::File),
    // POSIX requires the tee utility not to buffer its output.
    #[cfg(not(windows))]
    Stdout(uucore::io::RawWriter<rustix::fd::BorrowedFd<'static>>),
    #[cfg(windows)]
    Stdout(io::Stdout),
}

impl Writer {
    pub fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        match self {
            // File does not have line buffering
            Self::File(f) => f.write_all(buf),
            #[cfg(not(windows))]
            Self::Stdout(s) => s.write_all(buf),
            #[cfg(windows)]
            Self::Stdout(s) => {
                s.write_all(buf)?;
                // TODO: Ensure stdout is unbuffered on Windows.
                s.flush()
            }
        }
    }
}

struct NamedWriter {
    inner: Writer,
    pub name: OsString,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    is_pipe: bool,
}

impl NamedWriter {
    fn new(name: OsString, inner: Writer) -> Self {
        Self {
            #[cfg(any(target_os = "linux", target_os = "android"))]
            is_pipe: rustix::fs::fstat(&inner)
                .is_ok_and(|s| rustix::fs::FileType::from_raw_mode(s.st_mode).is_fifo()),
            inner,
            name,
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
impl rustix::fd::AsFd for Writer {
    fn as_fd(&self) -> rustix::fd::BorrowedFd<'_> {
        match self {
            Self::File(f) => f.as_fd(),
            Self::Stdout(s) => s.0,
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
impl rustix::fd::AsFd for NamedWriter {
    fn as_fd(&self) -> rustix::fd::BorrowedFd<'_> {
        self.inner.as_fd()
    }
}
