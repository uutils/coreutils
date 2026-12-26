// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) cmdline evec nonrepeating seps shufable rvec fdata

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::num::IntErrorKind;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, Command, builder::ValueParser};
use rand::{
    RngExt as _, SeedableRng,
    rngs::{SmallRng, SysRng},
    seq::{IndexedRandom, SliceRandom},
};

use uucore::display::{OsWrite, Quotable};
use uucore::error::{FromIo, UResult, USimpleError, UUsageError};
use uucore::format_usage;
use uucore::quoting_style::{locale_aware_shell_escape, locale_aware_shell_escape_always};
use uucore::translate;

mod compat_random_source;
mod nonrepeating_iterator;
mod random_seed;

use compat_random_source::RandomSourceAdapter;
use nonrepeating_iterator::NonrepeatingIterator;
use random_seed::SeededRng;

enum Mode {
    Default(PathBuf),
    Echo(Vec<OsString>),
    InputRange(RangeInclusive<u64>),
}

const BUF_SIZE: usize = 64 * 1024;

struct Options {
    head_count: u64,
    output: Option<PathBuf>,
    random_source: RandomSource,
    repeat: bool,
    sep: u8,
}

enum RandomSource {
    None,
    Seed(String),
    File(PathBuf),
}

mod options {
    pub static ECHO: &str = "echo";
    pub static INPUT_RANGE: &str = "input-range";
    pub static HEAD_COUNT: &str = "head-count";
    pub static OUTPUT: &str = "output";
    pub static RANDOM_SOURCE: &str = "random-source";
    pub static RANDOM_SEED: &str = "random-seed";
    pub static REPEAT: &str = "repeat";
    pub static ZERO_TERMINATED: &str = "zero-terminated";
    pub static FILE_OR_ARGS: &str = "file-or-args";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let mode = if matches.get_flag(options::ECHO) {
        Mode::Echo(
            matches
                .get_many(options::FILE_OR_ARGS)
                .unwrap_or_default()
                .cloned()
                .collect(),
        )
    } else if let Some(range) = matches.get_one::<String>(options::INPUT_RANGE) {
        Mode::InputRange(parse_range(range)?)
    } else {
        let mut operands = matches
            .get_many::<OsString>(options::FILE_OR_ARGS)
            .unwrap_or_default();
        let file = operands.next().cloned().unwrap_or("-".into());
        if let Some(second_file) = operands.next() {
            return Err(UUsageError::new(
                1,
                translate!("shuf-error-unexpected-argument", "arg" => locale_aware_shell_escape_always(second_file)),
            ));
        }
        Mode::Default(file.into())
    };

    let random_source = if let Some(filename) = matches.get_one(options::RANDOM_SOURCE).cloned() {
        RandomSource::File(filename)
    } else if let Some(seed) = matches.get_one(options::RANDOM_SEED).cloned() {
        RandomSource::Seed(seed)
    } else {
        RandomSource::None
    };

    let options = Options {
        // GNU shuf takes the lowest value passed, so we imitate that.
        // It's probably a bug or an implementation artifact though.
        // Busybox takes the final value which is more typical: later
        // options override earlier options.
        head_count: matches
            .get_many::<u64>(options::HEAD_COUNT)
            .unwrap_or_default()
            .copied()
            .min()
            .unwrap_or(u64::MAX),
        output: matches.get_one(options::OUTPUT).cloned(),
        random_source,
        repeat: matches.get_flag(options::REPEAT),
        sep: if matches.get_flag(options::ZERO_TERMINATED) {
            b'\0'
        } else {
            b'\n'
        },
    };

    if options.head_count == 0 {
        // GNU still truncates the -o file in this case, but quits immediately
        // without reading the input or the random source.
        if let Some(ref s) = options.output {
            File::create(s).map_err_context(
                || translate!("shuf-error-failed-to-open-for-writing", "file" => locale_aware_shell_escape_always(s)),
            )?;
        }
        return Ok(());
    }

    // Open the random source and read the input *before* creating the output
    // file. Truncating the -o file only once the data is in hand means a failure
    // here (missing input, unreadable random source) leaves an existing output
    // file untouched, matching GNU and avoiding silent data loss.
    let mut rng = match options.random_source {
        RandomSource::None => {
            // GNU returns error on the legacy kernel getrandom is missing. But fallback is allowed
            let r = SmallRng::try_from_rng(&mut SysRng)
                .unwrap_or_else(|_| SmallRng::seed_from_u64(&raw const options as u64));
            WrappedRng::Default(r)
        }
        RandomSource::Seed(ref seed) => WrappedRng::Seed(SeededRng::new(seed)),
        RandomSource::File(ref r) => {
            let file = File::open(r).map_err_context(
                || translate!("shuf-error-failed-to-open-random-source", "file" => locale_aware_shell_escape_always(r)),
            )?;
            let file = BufReader::new(file);
            WrappedRng::File(RandomSourceAdapter::new(file))
        }
    };

    let fdata = match mode {
        Mode::Default(ref filename) => Some(read_input_file(filename)?),
        _ => None,
    };

    match mode {
        Mode::Echo(args) => {
            shuf_exec(
                || args.iter().map(AsRef::as_ref).collect::<Vec<&OsStr>>(),
                &options,
                &mut rng,
            )?;
        }
        Mode::InputRange(range) => {
            shuf_exec(|| range, &options, &mut rng)?;
        }
        Mode::Default(_) => {
            let fdata = fdata.unwrap_or_default();
            shuf_exec(|| split_seps(&fdata, options.sep), &options, &mut rng)?;
        }
    }

    Ok(())
}

pub fn uu_app() -> Command {
    Command::new("shuf")
        .about(translate!("shuf-about"))
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("shuf"))
        .override_usage(format_usage(&translate!("shuf-usage")))
        .infer_long_args(true)
        .arg(
            Arg::new(options::ECHO)
                .short('e')
                .long(options::ECHO)
                .help(translate!("shuf-help-echo"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::ECHO)
                .conflicts_with(options::INPUT_RANGE),
        )
        .arg(
            Arg::new(options::INPUT_RANGE)
                .short('i')
                .long(options::INPUT_RANGE)
                .value_name("LO-HI")
                .help(translate!("shuf-help-input-range"))
                .conflicts_with(options::FILE_OR_ARGS),
        )
        .arg(
            Arg::new(options::HEAD_COUNT)
                .short('n')
                .long(options::HEAD_COUNT)
                .value_name("COUNT")
                .action(ArgAction::Append)
                .help(translate!("shuf-help-head-count"))
                .value_parser(parse_head_count),
        )
        .arg(
            Arg::new(options::OUTPUT)
                .short('o')
                .long(options::OUTPUT)
                .value_name("FILE")
                .help(translate!("shuf-help-output"))
                .value_parser(ValueParser::path_buf())
                .value_hint(clap::ValueHint::FilePath),
        )
        .arg(
            Arg::new(options::RANDOM_SEED)
                .long(options::RANDOM_SEED)
                .value_name("STRING")
                .help(translate!("shuf-help-random-seed"))
                .value_parser(ValueParser::string())
                .value_hint(clap::ValueHint::Other)
                .conflicts_with(options::RANDOM_SOURCE),
        )
        .arg(
            Arg::new(options::RANDOM_SOURCE)
                .long(options::RANDOM_SOURCE)
                .value_name("FILE")
                .help(translate!("shuf-help-random-source"))
                .value_parser(ValueParser::path_buf())
                .value_hint(clap::ValueHint::FilePath),
        )
        .arg(
            Arg::new(options::REPEAT)
                .short('r')
                .long(options::REPEAT)
                .help(translate!("shuf-help-repeat"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::REPEAT),
        )
        .arg(
            Arg::new(options::ZERO_TERMINATED)
                .short('z')
                .long(options::ZERO_TERMINATED)
                .help(translate!("shuf-help-zero-terminated"))
                .action(ArgAction::SetTrue)
                .overrides_with(options::ZERO_TERMINATED),
        )
        .arg(
            Arg::new(options::FILE_OR_ARGS)
                .action(ArgAction::Append)
                .value_parser(ValueParser::os_string())
                .value_hint(clap::ValueHint::FilePath),
        )
}

/// A count too large for u64 is accepted and means "no limit", like GNU.
fn parse_head_count(s: &str) -> Result<u64, String> {
    match s.parse::<u64>() {
        Ok(n) => Ok(n),
        Err(e) if *e.kind() == IntErrorKind::PosOverflow => Ok(u64::MAX),
        Err(e) => Err(e.to_string()),
    }
}

fn open_output(output: Option<&Path>) -> UResult<BufWriter<Box<dyn OsWrite>>> {
    let writer: Box<dyn OsWrite> = match output {
        #[cfg(not(windows))]
        None => Box::new(uucore::io::RawWriter(rustix::stdio::stdout())),
        #[cfg(windows)]
        None => Box::new(io::stdout()),
        Some(s) => {
            let file = File::create(s).map_err_context(
                || translate!("shuf-error-failed-to-open-for-writing", "file" => locale_aware_shell_escape_always(s)),
            )?;
            Box::new(file)
        }
    };
    Ok(BufWriter::with_capacity(BUF_SIZE, writer))
}

fn read_input_file(filename: &Path) -> UResult<Vec<u8>> {
    if filename.as_os_str() == "-" {
        #[cfg(not(windows))]
        let mut input = BufReader::with_capacity(BUF_SIZE, uucore::io::StdinRaw::new());
        #[cfg(windows)]
        let mut input = io::stdin();
        let mut data = Vec::new();
        io::copy(&mut input, &mut data).map_err_context(|| translate!("common-read-error"))?;
        Ok(data)
    } else {
        std::fs::read(filename).map_err_context(|| locale_aware_shell_escape(filename))
    }
}

fn split_seps(data: &[u8], sep: u8) -> Vec<&[u8]> {
    // A single trailing separator is ignored.
    // If data is empty (and does not even contain a single 'sep'
    // to indicate the presence of an empty element), then behave
    // as if the input contained no elements at all.
    const PREDICTED_LINE_LENGTH: usize = 64;
    let predicted_capacity = data.len() / PREDICTED_LINE_LENGTH;
    let mut elements = Vec::with_capacity(predicted_capacity);
    elements.extend(data.split(|&b| b == sep));
    let _ = elements.pop_if(|e| e.is_empty());
    elements
}

trait Shufable {
    type Item: Writable;
    fn is_empty(&self) -> bool;
    fn choose(&self, rng: &mut WrappedRng) -> UResult<Self::Item>;
    // In some modes we shuffle ahead of time and in some as we generate
    // so we unfortunately need to double-wrap UResult.
    // But it's monomorphized so the optimizer will hopefully Take Care Of It™.
    fn partial_shuffle<'b>(
        &'b mut self,
        rng: &'b mut WrappedRng,
        amount: u64,
    ) -> UResult<impl Iterator<Item = UResult<Self::Item>>>;
}

impl<'a> Shufable for Vec<&'a [u8]> {
    type Item = &'a [u8];

    fn is_empty(&self) -> bool {
        (**self).is_empty()
    }

    fn choose(&self, rng: &mut WrappedRng) -> UResult<Self::Item> {
        rng.choose(self)
    }

    fn partial_shuffle<'b>(
        &'b mut self,
        rng: &'b mut WrappedRng,
        amount: u64,
    ) -> UResult<impl Iterator<Item = UResult<Self::Item>>> {
        // On 32-bit platforms it's possible that amount > usize::MAX.
        // We saturate as usize::MAX since all of our shuffling modes require storing
        // elements in memory so more than usize::MAX elements won't fit anyway.
        // (With --repeat an output larger than usize::MAX is possible. But --repeat
        // uses `choose()`.)
        let amount = usize::try_from(amount).unwrap_or(usize::MAX);
        Ok(rng.shuffle(self, amount)?.iter().copied().map(Ok))
    }
}

impl<'a> Shufable for Vec<&'a OsStr> {
    type Item = &'a OsStr;

    fn is_empty(&self) -> bool {
        (**self).is_empty()
    }

    fn choose(&self, rng: &mut WrappedRng) -> UResult<Self::Item> {
        rng.choose(self)
    }

    fn partial_shuffle<'b>(
        &'b mut self,
        rng: &'b mut WrappedRng,
        amount: u64,
    ) -> UResult<impl Iterator<Item = UResult<Self::Item>>> {
        let amount = usize::try_from(amount).unwrap_or(usize::MAX);
        Ok(rng.shuffle(self, amount)?.iter().copied().map(Ok))
    }
}

impl Shufable for RangeInclusive<u64> {
    type Item = u64;

    fn is_empty(&self) -> bool {
        self.is_empty()
    }

    fn choose(&self, rng: &mut WrappedRng) -> UResult<Self::Item> {
        rng.choose_from_range(self.clone())
    }

    fn partial_shuffle<'b>(
        &'b mut self,
        rng: &'b mut WrappedRng,
        amount: u64,
    ) -> UResult<impl Iterator<Item = UResult<Self::Item>>> {
        let amount = usize::try_from(amount).unwrap_or(usize::MAX);
        Ok(NonrepeatingIterator::new(self.clone(), rng, Some(amount))?.take(amount))
    }
}

trait Writable {
    fn write_all_to(&self, output: &mut impl OsWrite) -> Result<(), io::Error>;
}

impl Writable for &[u8] {
    fn write_all_to(&self, output: &mut impl OsWrite) -> Result<(), io::Error> {
        output.write_all(self)
    }
}

impl Writable for &OsStr {
    fn write_all_to(&self, output: &mut impl OsWrite) -> Result<(), io::Error> {
        output.write_all_os(self)
    }
}

impl Writable for u64 {
    fn write_all_to(&self, output: &mut impl OsWrite) -> Result<(), io::Error> {
        // The itoa crate is surprisingly much more efficient than a formatted write.
        // It speeds up `shuf -r -n1000000 -i1-1024` by 1.8×.
        let mut buf = itoa::Buffer::new();
        output.write_all(buf.format(*self).as_bytes())
    }
}

#[cold]
#[inline(never)]
fn handle_write_error(e: io::Error) -> Box<dyn uucore::error::UError> {
    e.map_err_context(|| translate!("common-write-error"))
}

fn shuf_exec<I: Shufable>(
    make_input: impl FnOnce() -> I,
    opts: &Options,
    rng: &mut WrappedRng,
) -> UResult<()> {
    let sep = [opts.sep];
    if opts.repeat {
        let mut output = open_output(opts.output.as_deref())?;
        let input = make_input();
        if input.is_empty() {
            return Err(USimpleError::new(
                1,
                translate!("shuf-error-no-lines-to-repeat"),
            ));
        }
        for _ in 0..opts.head_count {
            let r = input.choose(rng)?;
            r.write_all_to(&mut output).map_err(handle_write_error)?;
            output.write_all(&sep).map_err(handle_write_error)?;
        }
        output.flush().map_err(handle_write_error)
    } else {
        let mut input = make_input();
        let shuffled = input.partial_shuffle(rng, opts.head_count)?;
        // In-memory random generators cannot fail after initialization.
        if opts.output.is_some() && matches!(opts.random_source, RandomSource::File(_)) {
            // Range shuffles draw random bytes lazily. Finish all draws before
            // truncating the output, which may also be the input (or a link to
            // it). Buffer only references or integers, not the record contents.
            let shuffled = shuffled.collect::<UResult<Vec<_>>>()?;
            write_shuffled(shuffled.into_iter().map(Ok), opts)
        } else {
            write_shuffled(shuffled, opts)
        }
    }
}

fn write_shuffled<T: Writable>(
    shuffled: impl Iterator<Item = UResult<T>>,
    opts: &Options,
) -> UResult<()> {
    let mut output = open_output(opts.output.as_deref())?;
    let sep = [opts.sep];
    for r in shuffled {
        r?.write_all_to(&mut output).map_err(handle_write_error)?;
        output.write_all(&sep).map_err(handle_write_error)?;
    }
    output.flush().map_err(handle_write_error)
}

/// Parse the `LO-HI` of `-i`.
///
/// Whatever is wrong with it, GNU reports the range as a whole rather than
/// the part that failed, and adds a detail only when a bound does not fit in
/// a `u64`.
fn parse_range(input_range: &str) -> UResult<RangeInclusive<u64>> {
    let error = |key: &str| USimpleError::new(1, translate!(key, "range" => input_range.quote()));

    let Some((from, to)) = input_range.split_once('-') else {
        return Err(error("shuf-error-invalid-input-range"));
    };
    // Like strtoul, skip blanks before each bound.
    let parse = |bound: &str| match bound
        .trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C'])
        .parse::<u64>()
    {
        Ok(n) => Ok(n),
        Err(e) if *e.kind() == IntErrorKind::PosOverflow => {
            Err(error("shuf-error-invalid-input-range-too-large"))
        }
        Err(_) => Err(error("shuf-error-invalid-input-range")),
    };
    let begin = parse(from)?;
    let end = parse(to)?;
    if begin <= end || begin == end + 1 {
        Ok(begin..=end)
    } else {
        Err(error("shuf-error-invalid-input-range"))
    }
}

enum WrappedRng {
    Default(SmallRng),
    Seed(SeededRng),
    File(RandomSourceAdapter<BufReader<File>>),
}

impl WrappedRng {
    fn choose<T: Copy>(&mut self, vals: &[T]) -> UResult<T> {
        match self {
            Self::Default(rng) => Ok(*vals.choose(rng).unwrap()),
            Self::Seed(rng) => Ok(rng.choose_from_slice(vals)),
            Self::File(rng) => rng.choose_from_slice(vals),
        }
    }

    fn shuffle<'a, T>(&mut self, vals: &'a mut [T], amount: usize) -> UResult<&'a mut [T]> {
        match self {
            Self::Default(rng) => Ok(vals.partial_shuffle(rng, amount).0),
            Self::Seed(rng) => Ok(rng.shuffle(vals, amount)),
            Self::File(rng) => rng.shuffle(vals, amount),
        }
    }

    fn choose_from_range(&mut self, range: RangeInclusive<u64>) -> UResult<u64> {
        match self {
            Self::Default(rng) => Ok(rng.random_range(range)),
            Self::Seed(rng) => Ok(rng.choose_from_range(range)),
            Self::File(rng) => rng.choose_from_range(range),
        }
    }
}

#[cfg(test)]
mod test_split_seps {
    use super::split_seps;

    #[test]
    fn test_empty_input() {
        assert!(split_seps(b"", b'\n').is_empty());
    }

    #[test]
    fn test_single_blank_line() {
        assert_eq!(split_seps(b"\n", b'\n'), &[b""]);
    }

    #[test]
    fn test_with_trailing() {
        assert_eq!(split_seps(b"a\nb\nc\n", b'\n'), &[b"a", b"b", b"c"]);
    }

    #[test]
    fn test_without_trailing() {
        assert_eq!(split_seps(b"a\nb\nc", b'\n'), &[b"a", b"b", b"c"]);
    }
}
