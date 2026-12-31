// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) algo

use std::borrow::Borrow;
use std::ffi::OsString;

use clap::builder::ValueParser;
use clap::parser::ValueSource;
use clap::{Arg, ArgAction, ArgMatches, Command, ValueHint};

#[cfg(feature = "json")]
use uucore::checksum::compute::DigestFormat;
use uucore::checksum::compute::{
    ChecksumComputeOptions, OutputFormat, perform_checksum_computation,
};
use uucore::checksum::validate::{self, ChecksumTool, ChecksumValidateOptions, ChecksumVerbose};
use uucore::checksum::{AlgoKind, ChecksumError, HashLength, SizedAlgoKind};
use uucore::error::UResult;
use uucore::io::stdout_line;
use uucore::line_ending::LineEnding;
use uucore::{crate_version, format_usage, localized_help_template, util_name};

mod cli;
#[cfg(feature = "json")]
mod json;
pub use cli::ChecksumCommand;
pub use cli::options;

/// Expands to generate the right `uumain` and `uu_app` functions
/// for standalone checksum binaries.
///
/// Example:
/// ```
/// use uu_checksum_common::declare_standalone;
/// use uucore::checksum::AlgoKind;
///
/// declare_standalone!("sha512sum", AlgoKind::Sha512);
/// ```
#[macro_export]
macro_rules! declare_standalone {
    ($bin:literal, $kind:expr) => {
        #[::uucore::main]
        pub fn uumain(args: impl ::uucore::Args) -> ::uucore::error::UResult<()> {
            ::uu_checksum_common::standalone_main($kind, uu_app(), args)
        }

        #[inline]
        pub fn uu_app() -> ::clap::Command {
            ::uu_checksum_common::standalone_checksum_app(
                ::uucore::translate!(concat!($bin, "-about")),
                ::uucore::translate!(concat!($bin, "-usage")),
            )
            .name($bin)
        }
    };
}

/// Entrypoint for standalone checksums accepting the `--length` argument
///
/// Note: Ideally, we wouldn't require a `cmd` to be passed to the function,
/// but for localization purposes, the standalone binaries must declare their
/// command (with about and usage) themselves, otherwise calling --help from
/// the multicall binary results in an unformatted output.
pub fn standalone_with_length_main(
    algo: AlgoKind,
    cmd: Command,
    args: impl uucore::Args,
    validate_len: fn(&str) -> UResult<HashLength>,
    tool: ChecksumTool,
) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(cmd, args)?;
    let algo = Some(algo);

    let length = matches
        .get_one::<String>(options::LENGTH)
        .map(String::as_str)
        .map(validate_len)
        .transpose()?;

    //todo: deduplicate matches.get_flag
    let text = !matches.get_flag(options::BINARY);
    let tag = matches.get_flag(options::TAG);
    let format = OutputFormat::from_standalone(text, tag);

    checksum_main(algo, length, matches, format, tool)
}

/// Entrypoint for standalone checksums *NOT* accepting the `--length` argument
pub fn standalone_main(algo: AlgoKind, cmd: Command, args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(cmd, args)?;
    let algo = Some(algo);
    //todo: deduplicate matches.get_flag
    let text = !matches.get_flag(options::BINARY);
    let tag = matches.get_flag(options::TAG);
    let format = OutputFormat::from_standalone(text, tag);

    checksum_main(algo, None, matches, format, ChecksumTool::Other)
}

/// Base command processing for all the checksum executables.
pub fn default_checksum_app(about: String, usage: String) -> Command {
    Command::new("")
        .version(crate_version!())
        .help_template(localized_help_template(util_name()))
        .about(about)
        .override_usage(format_usage(&usage))
        .infer_long_args(true)
        .args_override_self(true)
        .arg(
            Arg::new(options::FILE)
                .hide(true)
                .action(ArgAction::Append)
                .value_parser(ValueParser::os_string())
                .default_value("-")
                .hide_default_value(true)
                .value_hint(ValueHint::FilePath),
        )
}

/// Command processing for standalone checksums accepting the `--length`
/// argument
pub fn standalone_checksum_app_with_length(about: String, usage: String) -> Command {
    default_checksum_app(about, usage)
        .with_binary()
        .with_check_and_opts()
        .with_length()
        .with_tag(false)
        .with_text()
        .with_zero()
}

/// Command processing for standalone checksums *NOT* accepting the `--length`
/// argument
pub fn standalone_checksum_app(about: String, usage: String) -> Command {
    default_checksum_app(about, usage)
        .with_binary()
        .with_check_and_opts()
        .with_tag(false)
        .with_text()
        .with_zero()
}

/// This is the common entrypoint to all checksum utils. Performs some
/// validation on arguments and proceeds in computing or checking mode.
pub fn checksum_main(
    algo: Option<AlgoKind>,
    length: Option<HashLength>,
    matches: ArgMatches,
    output_format: OutputFormat,
    tool: ChecksumTool,
) -> UResult<()> {
    let check = matches.get_flag("check");

    let check_flag = |flag| match (check, matches.get_flag(flag)) {
        (_, false) => Ok(false),
        (true, true) => Ok(true),
        (false, true) => Err(ChecksumError::CheckOnlyFlag(flag.into())),
    };

    // Each of the following flags are only expected in --check mode.
    // If we encounter them otherwise, end with an error.
    let ignore_missing = check_flag("ignore-missing")?;
    let warn = check_flag("warn")?;
    let quiet = check_flag("quiet")?;
    let strict = check_flag("strict")?;
    let status = check_flag("status")?;
    let text_flag = matches.get_flag(options::TEXT);
    let binary_flag = matches.get_flag(options::BINARY);
    let tag = matches.get_flag(options::TAG);

    #[allow(clippy::unwrap_used, reason = "clap provides '-' by default")]
    let files = matches
        .get_many::<OsString>(options::FILE)
        .unwrap()
        .map(Borrow::borrow);

    if text_flag && tag {
        return Err(ChecksumError::TextAfterTag.into());
    }

    if check {
        // cksum does not support '--check'ing legacy algorithms
        if algo.is_some_and(AlgoKind::is_legacy) {
            return Err(ChecksumError::AlgorithmNotSupportedWithCheck.into());
        }
        if matches.get_flag(options::ZERO) {
            return Err(ChecksumError::ZeroCheck.into());
        }
        // Maybe, we should just use clap
        if tag {
            return Err(ChecksumError::TagCheck.into());
        }
        if binary_flag || text_flag {
            return Err(ChecksumError::BinaryTextConflict.into());
        }

        // Execute the checksum validation based on the presence of files or the use of stdin

        let verbose = ChecksumVerbose::new(status, quiet, warn);
        let opts = ChecksumValidateOptions {
            tool,
            ignore_missing,
            strict,
            verbose,
        };

        return validate::perform_checksum_validation(files, algo, length, opts);
    }

    // Not --check

    // Set the default algorithm to CRC when not '--check'ing.
    let algo_kind = algo.unwrap_or(AlgoKind::Crc);

    let algo = SizedAlgoKind::from_unsized(algo_kind, length)?;

    #[cfg(feature = "json")]
    if uucore::json::is_json(&matches) {
        let digest_format = match output_format {
            OutputFormat::Tagged(format) | OutputFormat::Untagged(format, _) => format,
            // Raw conflicts with --output-format; legacy sums are numbers.
            OutputFormat::Raw | OutputFormat::Legacy => DigestFormat::Hexadecimal,
        };
        return json::print_checksums(algo, digest_format, files);
    }
    let line_ending = LineEnding::from_zero_flag(matches.get_flag(options::ZERO));

    let has_file_operands = matches.value_source(options::FILE) == Some(ValueSource::CommandLine);

    let opts = ChecksumComputeOptions {
        algo_kind: algo,
        output_format,
        line_ending,
        has_file_operands,
    };

    perform_checksum_computation(stdout_line(), opts, files)?;

    Ok(())
}
