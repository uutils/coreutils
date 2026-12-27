// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) tstr sigstr cmdname setpgid sigchld getpid TTIN TTOU

#![cfg(not(target_os = "fuchsia"))]

mod platform;
mod status;

use crate::status::ExitStatus;
use clap::{Arg, ArgAction, Command};
use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Write};
use std::process::{self, Child, Stdio};
use std::time::{Duration, Instant};
use uucore::display::Quotable;
use uucore::error::{UResult, USimpleError, UUsageError, strip_errno};
use uucore::parser::parse_time;
use uucore::process::{ChildExt, TimeoutRet};
use uucore::translate;

use uucore::{
    format_usage,
    signals::{signal_by_name_or_value, signal_list_name_by_value},
};

pub mod options {
    pub static FOREGROUND: &str = "foreground";
    pub static KILL_AFTER: &str = "kill-after";
    pub static SIGNAL: &str = "signal";
    pub static PRESERVE_STATUS: &str = "preserve-status";
    pub static QUIET: &str = "quiet";
    pub static VERBOSE: &str = "verbose";

    // Positional args.
    pub static DURATION: &str = "duration";
    pub static COMMAND: &str = "command";
}

struct Config {
    foreground: bool,
    kill_after: Option<Duration>,
    signal: usize,
    duration: Duration,
    preserve_status: bool,
    quiet: bool,
    verbose: bool,

    command: Vec<OsString>,
}

impl Config {
    fn from(options: &clap::ArgMatches) -> UResult<Self> {
        let signal = match options.get_one::<String>(options::SIGNAL) {
            Some(signal_) => {
                let signal_result = signal_by_name_or_value(signal_);
                match signal_result {
                    None => {
                        return Err(UUsageError::new(
                            ExitStatus::TimeoutFailed.into(),
                            translate!("timeout-error-invalid-signal", "signal" => signal_.quote()),
                        ));
                    }
                    Some(signal_value) => signal_value,
                }
            }
            _ => signal_by_name_or_value("TERM").unwrap(),
        };

        let kill_after = match options.get_one::<String>(options::KILL_AFTER) {
            None => None,
            Some(kill_after) => match parse_time::from_str(kill_after, true) {
                Ok(k) => Some(k),
                Err(err) => return Err(UUsageError::new(ExitStatus::TimeoutFailed.into(), err)),
            },
        };

        let duration =
            parse_time::from_str(options.get_one::<String>(options::DURATION).unwrap(), true)
                .map_err(|err| UUsageError::new(ExitStatus::TimeoutFailed.into(), err))?;

        let preserve_status: bool = options.get_flag(options::PRESERVE_STATUS);
        let foreground = options.get_flag(options::FOREGROUND);
        let quiet = options.get_flag(options::QUIET);
        let verbose = options.get_flag(options::VERBOSE);

        let command = options
            .get_many::<OsString>(options::COMMAND)
            .unwrap()
            .cloned()
            .collect::<Vec<_>>();

        Ok(Self {
            foreground,
            kill_after,
            signal,
            duration,
            preserve_status,
            quiet,
            verbose,
            command,
        })
    }
}

#[uucore::main]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches =
        uucore::clap_localization::handle_clap_result_with_exit_code(uu_app(), args, 125)?;

    let config = Config::from(&matches)?;
    timeout(&config)
}

pub fn uu_app() -> Command {
    Command::new("timeout")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("timeout"))
        .about(translate!("timeout-about"))
        .override_usage(format_usage(&translate!("timeout-usage")))
        .args_override_self(true)
        .arg(
            Arg::new(options::FOREGROUND)
                .long(options::FOREGROUND)
                .short('f')
                .help(translate!("timeout-help-foreground"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::KILL_AFTER)
                .long(options::KILL_AFTER)
                .short('k')
                .help(translate!("timeout-help-kill-after")),
        )
        .arg(
            Arg::new(options::PRESERVE_STATUS)
                .long(options::PRESERVE_STATUS)
                .short('p')
                .help(translate!("timeout-help-preserve-status"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::QUIET)
                .short('q')
                .long(options::QUIET)
                .help(translate!("timeout-help-quiet"))
                .overrides_with(options::VERBOSE)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::SIGNAL)
                .short('s')
                .long(options::SIGNAL)
                .help(translate!("timeout-help-signal"))
                .value_name("SIGNAL"),
        )
        .arg(
            Arg::new(options::VERBOSE)
                .short('v')
                .long(options::VERBOSE)
                .help(translate!("timeout-help-verbose"))
                .overrides_with(options::QUIET)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(options::DURATION)
                .required(true)
                .help(translate!("timeout-help-duration")),
        )
        .arg(
            Arg::new(options::COMMAND)
                .required(true)
                .action(ArgAction::Append)
                .help(translate!("timeout-help-command"))
                .value_hint(clap::ValueHint::CommandName)
                .value_parser(clap::value_parser!(OsString)),
        )
        .trailing_var_arg(true)
        .infer_long_args(true)
        .after_help(translate!("timeout-after-help"))
}

/// Report that a signal is being sent if the verbose flag is set.
fn report_if_verbose(signal: usize, cmd: &OsStr, verbose: bool) {
    if verbose {
        let s = if signal == 0 {
            "0".to_string()
        } else {
            signal_list_name_by_value(signal).unwrap()
        };
        let mut stderr = std::io::stderr();
        let _ = writeln!(
            stderr,
            "timeout: {}",
            translate!("timeout-verbose-sending-signal", "signal" => s, "command" => cmd.quote())
        );
        let _ = stderr.flush();
    }
}

/// Wait for a child process and send a kill signal if it does not terminate.
///
/// This function waits for the child `process` for the time period
/// given by `duration`. If the child process does not terminate
/// within that time, we send the `SIGKILL` signal to it. If `verbose`
/// is `true`, then a message is printed to `stderr` when that
/// happens.
///
/// If the child process terminates within the given time period and
/// `preserve_status` is `true`, then the status code of the child
/// process is returned. If the child process terminates within the
/// given time period and `preserve_status` is `false`, then 124 is
/// returned. If the child does not terminate within the time period,
/// then 137 is returned. Finally, if there is an error while waiting
/// for the child process to terminate, then 124 is returned.
///
/// # Errors
///
/// If there is a problem sending the `SIGKILL` signal or waiting for
/// the process after that signal is sent.
#[allow(clippy::too_many_arguments)]
fn wait_or_kill_process(
    process: &mut Child,
    cmd: &OsStr,
    duration: Duration,
    preserve_status: bool,
    foreground: bool,
    verbose: bool,
    spawn_state: &platform::SpawnState,
    sent_signal: usize,
) -> std::io::Result<i32> {
    // A zero kill-after delay disables escalation, even on further signals.
    let result = if duration.is_zero() {
        process.wait().map(TimeoutRet::Exited)
    } else {
        // Sending `sent_signal` also signals timeout's own process group
        // (unless `--foreground` is given), so timeout receives its own
        // signal. The next wait would surface that echo as `Interrupted`
        // and escalate to SIGKILL immediately, instead of after the grace
        // period -- or at all, if the signal already ended the command.
        // (`wait_or_timeout` already swallows this echo for SIGTERM, the
        // default signal.) Consume our own echo and keep waiting out the
        // remainder of the grace period; a SIGCHLD queued behind it then
        // reports the child's exit on the next iteration.
        let start = Instant::now();
        loop {
            match duration.checked_sub(start.elapsed()) {
                Some(remaining) if !remaining.is_zero() => {
                    let result = process.wait_or_timeout(remaining, true);
                    // Anything other than our own echo ends the wait.
                    if !matches!(result, Ok(TimeoutRet::Interrupted(sig)) if sig == sent_signal) {
                        break result;
                    }
                }
                _ => break Ok(TimeoutRet::TimedOut),
            }
        }
    };
    match result {
        Ok(TimeoutRet::Exited(status)) => {
            if preserve_status {
                let exit_code = status.code().unwrap_or_else(|| {
                    platform::status_signal(status).map_or_else(
                        || ExitStatus::TimeoutFailed.into(),
                        |s| ExitStatus::SignalSent(s as usize).into(),
                    )
                });
                Ok(exit_code)
            } else {
                Ok(ExitStatus::CommandTimedOut.into())
            }
        }
        // GNU timeout also kills on signals other than SIGTERM.
        Ok(TimeoutRet::TimedOut | TimeoutRet::Interrupted(_)) => {
            let signal = signal_by_name_or_value("KILL").unwrap();
            report_if_verbose(signal, cmd, verbose);
            platform::send_signal(process, signal, foreground, None, spawn_state);
            process.wait()?;
            Ok(ExitStatus::SignalSent(signal).into())
        }
        Err(_) => Ok(ExitStatus::CommandTimedOut.into()),
    }
}

fn timeout(config: &Config) -> UResult<()> {
    let Config {
        foreground,
        kill_after,
        signal,
        duration,
        preserve_status,
        quiet,
        verbose,
        command: ref cmd,
    } = *config;

    let mut cmd_builder = process::Command::new(&cmd[0]);
    cmd_builder
        .args(&cmd[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    platform::prepare(&mut cmd_builder, foreground, signal)
        .map_err(|err| USimpleError::new(ExitStatus::TimeoutFailed.into(), err.to_string()))?;

    let process = &mut cmd_builder.spawn().map_err(|err| {
        let status_code: i32 = match err.kind() {
            ErrorKind::NotFound => ExitStatus::CommandNotFound.into(),
            _ => ExitStatus::CannotInvoke.into(),
        };
        if quiet {
            return status_code.into();
        }
        USimpleError::new(
            status_code,
            translate!(
                "timeout-error-failed-to-run-command",
                "command" => cmd[0].quote(),
                "error" => strip_errno(&err)
            ),
        )
    })?;

    let spawn_state = platform::post_spawn(process, foreground);

    // Wait for the child process for the specified time period.
    //
    // If the process exits within the specified time period,
    // then we return the appropriate status code.
    //
    // If the wait is interrupted by an external signal,
    // then we forward it to the child.
    //
    // If the duration elapses naturally, we send `signal`;
    // likewise for `kill_after`.
    //
    // TODO The structure of this block is extremely similar to the
    // structure of `wait_or_kill_process()`. They can probably be
    // refactored into some common function.
    match process.wait_or_timeout(duration, false) {
        Ok(TimeoutRet::Exited(status)) => {
            let exit_code = status.code().unwrap_or_else(|| {
                platform::status_signal(status).map_or_else(
                    || ExitStatus::TimeoutFailed.into(),
                    platform::preserve_signal_info,
                )
            });
            Err(exit_code.into())
        }
        Ok(TimeoutRet::TimedOut) => {
            report_if_verbose(signal, &cmd[0], verbose);
            platform::send_signal(process, signal, foreground, None, &spawn_state);

            // KILL cannot be caught, so a later kill is pointless and the
            // exit status reports the signal instead of the timeout.
            let sent_kill = signal_by_name_or_value("KILL") == Some(signal);
            if let Some(kill_after) = kill_after
                && !sent_kill
            {
                return match wait_or_kill_process(
                    process,
                    &cmd[0],
                    kill_after,
                    preserve_status,
                    foreground,
                    verbose,
                    &spawn_state,
                    signal,
                ) {
                    Ok(status) => Err(status.into()),
                    Err(e) => Err(USimpleError::new(
                        ExitStatus::TimeoutFailed.into(),
                        e.to_string(),
                    )),
                };
            }

            let status = process.wait()?;
            if preserve_status {
                let exit_code = status
                    .code()
                    .or_else(|| {
                        platform::status_signal(status)
                            .map(|s| ExitStatus::SignalSent(s as usize).into())
                    })
                    .unwrap_or_else(|| ExitStatus::CommandTimedOut.into());
                Err(exit_code.into())
            } else if sent_kill {
                Err(ExitStatus::SignalSent(signal).into())
            } else {
                Err(ExitStatus::CommandTimedOut.into())
            }
        }
        Ok(TimeoutRet::Interrupted(signal_to_send)) => {
            report_if_verbose(signal_to_send, &cmd[0], verbose);
            platform::send_signal(
                process,
                signal_to_send,
                foreground,
                Some(signal_to_send),
                &spawn_state,
            );

            if let Some(kill_after) = kill_after {
                return match wait_or_kill_process(
                    process,
                    &cmd[0],
                    kill_after,
                    preserve_status,
                    foreground,
                    verbose,
                    &spawn_state,
                    signal_to_send,
                ) {
                    Ok(status) => Err(status.into()),
                    Err(e) => Err(USimpleError::new(
                        ExitStatus::TimeoutFailed.into(),
                        e.to_string(),
                    )),
                };
            }

            process.wait()?;
            Err(ExitStatus::SignalSent(signal_to_send).into())
        }
        Err(_) => {
            // We're going to return ERR_EXIT_STATUS regardless of
            // whether `send_signal()` succeeds or fails
            platform::send_signal(process, signal, foreground, None, &spawn_state);
            Err(ExitStatus::TimeoutFailed.into())
        }
    }
}
