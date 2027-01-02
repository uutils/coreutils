// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use std::env;
use std::ffi::OsString;
use std::io::Write;

use clap::builder::ValueParser;
use clap::{Arg, ArgAction, Command};

use uucore::display::{OsWrite, print_all_env_vars, print_all_env_vars_quoted};
use uucore::error::{UError, UResult, USimpleError, strip_errno};
use uucore::i18n::get_ctype_encoding;
use uucore::line_ending::LineEnding;
use uucore::quoting_style::{
    QuotingStyle, escape_name, parser as qs_parser, quoting_style_or_tty_env,
};
use uucore::{format_usage, translate};

#[cfg(feature = "json")]
mod json;

static OPT_NULL: &str = "null";
static ARG_VARIABLES: &str = "variables";

#[uucore::main(no_signals)]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result_with_exit_code(uu_app(), args, 2)?;

    let variables: Vec<OsString> = matches
        .get_many::<OsString>(ARG_VARIABLES)
        .map(|v| v.cloned().collect())
        .unwrap_or_default();

    let maybe_quoting_style = quoting_style_or_tty_env(
        matches
            .get_one::<String>(qs_parser::QUOTING_STYLE)
            .and_then(QuotingStyle::parse),
    );

    let separator = LineEnding::from_zero_flag(matches.get_flag(OPT_NULL));

    #[cfg(feature = "json")]
    if uucore::json::is_json(&matches) {
        return json::print_variables(&variables);
    }

    if variables.is_empty() {
        if let Some(quoting_style) = maybe_quoting_style {
            print_all_env_vars_quoted(
                std::io::stdout(),
                separator,
                quoting_style,
                get_ctype_encoding(),
            )
            .map_err(write_error)?;
        } else {
            print_all_env_vars(std::io::stdout(), separator).map_err(write_error)?;
        }
        std::io::stdout().flush().map_err(write_error)?;
        return Ok(());
    }

    let mut stdout = std::io::stdout().lock();
    let mut error_found = false;
    let ctype = get_ctype_encoding();
    for env_var in variables {
        // we silently ignore a=b as variable but we trigger an error
        if env_var.as_encoded_bytes().contains(&b'=') {
            error_found = true;
            continue;
        }
        if let Some(var) = env::var_os(env_var) {
            let var = if let Some(qs) = maybe_quoting_style {
                escape_name(&var, qs, ctype)
            } else {
                var
            };

            stdout.write_all_os(&var).map_err(write_error)?;
            write!(stdout, "{separator}").map_err(write_error)?;
        } else {
            error_found = true;
        }
    }
    stdout.flush().map_err(write_error)?;

    if error_found { Err(1.into()) } else { Ok(()) }
}

/// GNU printenv exits with 2 on a write error, keeping 1 for a variable that was not found.
fn write_error(err: std::io::Error) -> Box<dyn UError> {
    USimpleError::new(
        2,
        format!(
            "{}: {}",
            translate!("common-write-error"),
            strip_errno(&err)
        ),
    )
}

pub fn uu_app() -> Command {
    let cmd = Command::new("printenv")
        .version(uucore::crate_version!())
        .about(translate!("printenv-about"))
        .override_usage(format_usage(&translate!("printenv-usage")))
        .infer_long_args(true)
        .args_override_self(true);
    let cmd = uucore::clap_localization::configure_localized_command(cmd)
        .arg(
            Arg::new(OPT_NULL)
                .short('0')
                .long(OPT_NULL)
                .help(translate!("printenv-help-null"))
                .action(ArgAction::SetTrue),
        )
        .arg(qs_parser::clap_quoting_argument())
        .arg(
            Arg::new(ARG_VARIABLES)
                .action(ArgAction::Append)
                .value_parser(ValueParser::os_string())
                .num_args(1..),
        );
    #[cfg(feature = "json")]
    let cmd = cmd.arg(uucore::json::output_format_arg(translate!(
        "printenv-help-output-format"
    )));
    cmd
}
