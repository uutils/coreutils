// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use clap::{Arg, ArgAction, Command};
use std::thread;
use std::time::Duration;
use uucore::translate;
use uucore::{
    error::{UResult, UUsageError},
    format_usage,
    parser::parse_time,
    show_error,
};

mod options {
    pub const NUMBER: &str = "NUMBER";
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let args: Vec<_> = args.collect();
    // GNU sleep accepts a lone "--" and exits successfully without sleeping.
    if args.len() == 2 && args[1] == "--" {
        return Ok(());
    }

    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    #[expect(clippy::unwrap_used, reason = "set as required by clap")]
    let numbers = matches
        .get_many::<String>(options::NUMBER)
        .unwrap()
        .map(String::as_str)
        .collect::<Vec<_>>();

    sleep(&numbers)
}

pub fn uu_app() -> Command {
    Command::new("sleep")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("sleep"))
        .about(translate!("sleep-about"))
        .after_help(translate!("sleep-after-help"))
        .override_usage(format_usage(&translate!("sleep-usage")))
        .infer_long_args(true)
        .arg(
            Arg::new(options::NUMBER)
                .help(translate!("sleep-help-number"))
                .value_name(options::NUMBER)
                .required(true)
                .action(ArgAction::Append),
        )
}

fn sleep(args: &[&str]) -> UResult<()> {
    let mut arg_error = false;

    let sleep_dur = args
        .iter()
        .filter_map(|input| match parse_time::from_str(input, true) {
            Ok(duration) => Some(duration),
            Err(error) => {
                arg_error = true;
                show_error!("{error}");
                None
            }
        })
        .fold(Duration::ZERO, Duration::saturating_add);

    if arg_error {
        return Err(UUsageError::new(1, ""));
    }
    thread::sleep(sleep_dur);
    Ok(())
}
