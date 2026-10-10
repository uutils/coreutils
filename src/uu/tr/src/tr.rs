// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

mod diagnostics;
mod operation;
mod simd;
mod unicode_table;

use clap::{Arg, ArgAction, Command, value_parser};
use operation::{
    DeleteOperation, Sequence, SqueezeOperation, SymbolTranslator, TranslateOperation,
    flush_output, translate_input,
};
use simd::process_input;
use std::ffi::OsString;
#[cfg(not(any(unix, target_os = "wasi")))]
use std::io::Write;
use std::io::{Error, ErrorKind, Read, stdout};
use uucore::display::Quotable;
use uucore::error::{UError, UResult, USimpleError, UUsageError, strip_errno};
use uucore::translate;
use uucore::{format_usage, os_str_as_bytes, show};

mod options {
    pub const ASCII: &str = "ascii";
    pub const COMPLEMENT: &str = "complement";
    pub const DELETE: &str = "delete";
    pub const SQUEEZE: &str = "squeeze-repeats";
    pub const TRUNCATE_SET1: &str = "truncate-set1";
    pub const UNBUFFERED: &str = "unbuffered";
    pub const SETS: &str = "sets";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<OsString> = args.collect();
    // Kept for the caret in set diagnostics, which needs the sets as typed.
    let set_args = uucore::diagnostics::capture(&args);
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let delete_flag = matches.get_flag(options::DELETE);
    let complement_flag = matches.get_flag(options::COMPLEMENT);
    let squeeze_flag = matches.get_flag(options::SQUEEZE);
    let truncate_set1_flag = matches.get_flag(options::TRUNCATE_SET1);

    // Ultimately this should be OsString, but we might want to wait for the
    // pattern API on OsStr
    let sets: Vec<_> = matches
        .get_many::<OsString>(options::SETS)
        .ok_or_else(|| UUsageError::new(1, translate!("tr-error-missing-operand")))?
        .map(ToOwned::to_owned)
        .collect();

    let sets_len = sets.len();

    if !(delete_flag || squeeze_flag) && sets_len == 1 {
        return Err(UUsageError::new(
            1,
            translate!("tr-error-missing-operand-translating", "set" => sets[0].quote()),
        ));
    }

    if delete_flag && squeeze_flag && sets_len == 1 {
        return Err(UUsageError::new(
            1,
            translate!("tr-error-missing-operand-deleting-squeezing", "set" => sets[0].quote()),
        ));
    }

    if sets_len > 1 {
        if delete_flag && !squeeze_flag {
            let op = sets[1].quote();
            let msg = if sets_len == 2 {
                translate!("tr-error-extra-operand-deleting-without-squeezing", "operand" => op)
            } else {
                translate!("tr-error-extra-operand-simple", "operand" => op)
            };
            return Err(UUsageError::new(1, msg));
        }
        if sets_len > 2 {
            let op = sets[2].quote();
            let msg = translate!("tr-error-extra-operand-simple", "operand" => op);
            return Err(UUsageError::new(1, msg));
        }
    }

    if let Some(first) = sets.first() {
        let slice = os_str_as_bytes(first)?;
        let trailing_backslashes = slice.iter().rev().take_while(|&&c| c == b'\\').count();
        if trailing_backslashes % 2 == 1 {
            // The trailing backslash has a non-backslash character before it.
            show!(USimpleError::new(
                0,
                translate!("tr-warning-unescaped-backslash")
            ));
        }
    }

    // Write straight to the file descriptor: `Stdout` is line buffered, which
    // costs a search for the last newline and an extra write per chunk.
    // Every chunk is written as soon as it is translated, so `-u` has nothing
    // left to do here.
    #[cfg(any(unix, target_os = "wasi"))]
    let stdout = stdout();
    #[cfg(any(unix, target_os = "wasi"))]
    let mut output = uucore::io::RawWriter::new(&stdout);
    #[cfg(not(any(unix, target_os = "wasi")))]
    let mut output = FlushEachChunk {
        inner: stdout().lock(),
        enabled: matches.get_flag(options::UNBUFFERED),
    };

    // According to the man page: translating only happens if deleting or if a second set is given
    let translating = !delete_flag && sets.len() > 1;
    let mut sets_iter = sets.iter().map(OsString::as_os_str);
    let solved = Sequence::solve_set_characters(
        os_str_as_bytes(sets_iter.next().unwrap_or_default())?,
        os_str_as_bytes(sets_iter.next().unwrap_or_default())?,
        complement_flag,
        // if we are not translating then we don't truncate set1
        truncate_set1_flag && translating,
        translating,
    );
    let (set1, set2) = match solved {
        Ok(sets_solved) => sets_solved,
        Err(error) => {
            return Err(uucore::diagnostics::error_after_report(
                set_args.as_deref(),
                error,
                |args, error| diagnostics::render(args, &sets, error),
            ));
        }
    };

    // '*_op' are the operations that need to be applied, in order.
    if delete_flag {
        if squeeze_flag {
            let delete_op = DeleteOperation::new(set1);
            let squeeze_op = SqueezeOperation::new(set2);
            let op = delete_op.chain(squeeze_op);
            translate_input(&mut output, op)?;
        } else {
            let op = DeleteOperation::new(set1);
            process_input(&mut output, &op)?;
        }
    } else if squeeze_flag {
        if sets_len == 1 {
            let op = SqueezeOperation::new(set1);
            translate_input(&mut output, op)?;
        } else {
            let translate_op = TranslateOperation::new(set1, set2.clone())?;
            let squeeze_op = SqueezeOperation::new(set2);
            let op = translate_op.chain(squeeze_op);
            translate_input(&mut output, op)?;
        }
    } else {
        let op = TranslateOperation::new(set1, set2)?;
        process_input(&mut output, &op)?;
    }

    flush_output(&mut output)?;

    Ok(())
}

const BUFFER_SIZE: usize = 32768;

fn for_each_stdin_chunk(mut process: impl FnMut(&[u8]) -> UResult<()>) -> UResult<()> {
    // StdinLock treats EBADF as EOF, including when stdin is open write-only.
    #[cfg(any(unix, target_os = "wasi"))]
    let mut input = uucore::io::StdinRaw::new();
    #[cfg(not(any(unix, target_os = "wasi")))]
    let mut input = std::io::stdin().lock();

    let mut buf = [0; BUFFER_SIZE];
    let mut len = read_chunk(&mut input, &mut buf)?;
    // Some Unix filesystems allow reading raw directory entries. Check after
    // the first read so its error takes precedence and no entries reach stdout.
    #[cfg(unix)]
    if uucore::fs::is_stdin_directory(&std::io::stdin()) {
        return Err(read_error(ErrorKind::IsADirectory.into()));
    }
    while len != 0 {
        process(&buf[..len])?;
        len = read_chunk(&mut input, &mut buf)?;
    }
    Ok(())
}

fn read_chunk(input: &mut impl Read, buf: &mut [u8]) -> UResult<usize> {
    loop {
        match input.read(buf) {
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            result => return result.map_err(read_error),
        }
    }
}

fn read_error(err: Error) -> Box<dyn UError> {
    let reason = if err.kind() == ErrorKind::IsADirectory {
        translate!("error-is-a-directory-text")
    } else {
        strip_errno(&err)
    };
    USimpleError::new(1, translate!("tr-error-read", "error" => reason))
}

/// `Stdout` holds back what follows the last newline; with `-u`, flush it
/// after every chunk so that a partial line is not held back either.
#[cfg(not(any(unix, target_os = "wasi")))]
struct FlushEachChunk<W: Write> {
    inner: W,
    enabled: bool,
}

#[cfg(not(any(unix, target_os = "wasi")))]
impl<W: Write> Write for FlushEachChunk<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        self.inner.write_all(buf)?;
        if self.enabled {
            self.inner.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

pub fn uu_app() -> Command {
    Command::new("tr")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("tr"))
        .about(translate!("tr-about"))
        .override_usage(format_usage(&translate!("tr-usage")))
        .after_help(translate!("tr-after-help"))
        .infer_long_args(true)
        .trailing_var_arg(true)
        .arg(
            // GNU's undocumented -A acts like LC_ALL=C. Our classes are
            // ASCII-only anyway, so there is nothing to switch.
            Arg::new(options::ASCII)
                .short('A')
                .hide(true)
                .action(ArgAction::SetTrue)
                .overrides_with(options::ASCII),
        )
        .arg(
            Arg::new(options::COMPLEMENT)
                .visible_short_alias('C')
                .short('c')
                .long(options::COMPLEMENT)
                .help(translate!("tr-help-complement"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::COMPLEMENT),
        )
        .arg(
            Arg::new(options::DELETE)
                .short('d')
                .long(options::DELETE)
                .help(translate!("tr-help-delete"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::DELETE),
        )
        .arg(
            Arg::new(options::SQUEEZE)
                .long(options::SQUEEZE)
                .short('s')
                .help(translate!("tr-help-squeeze"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::SQUEEZE),
        )
        .arg(
            Arg::new(options::TRUNCATE_SET1)
                .long(options::TRUNCATE_SET1)
                .short('t')
                .help(translate!("tr-help-truncate-set1"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::TRUNCATE_SET1),
        )
        .arg(
            Arg::new(options::UNBUFFERED)
                .short('u')
                .hide(true)
                .help(translate!("tr-help-unbuffered"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::SETS)
                .num_args(1..)
                .value_parser(value_parser!(OsString)),
        )
}
