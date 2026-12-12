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
    timeout(
        &config.command,
        config.duration,
        config.signal,
        config.kill_after,
        config.foreground,
        config.preserve_status,
        config.verbose,
    )
}

pub fn uu_app() -> Command {
    Command::new("timeout")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("timeout"))
        .about(translate!("timeout-about"))
        .override_usage(format_usage(&translate!("timeout-usage")))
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
fn wait_or_kill_process(
    process: &mut Child,
    cmd: &OsStr,
    duration: Duration,
    preserve_status: bool,
    foreground: bool,
    verbose: bool,
    spawn_state: &platform::SpawnState,
) -> std::io::Result<i32> {
    // A zero kill-after delay disables escalation, even on further signals.
    let result = if duration.is_zero() {
        process.wait().map(TimeoutRet::Exited)
    } else {
        process.wait_or_timeout(duration, true)
    };
    match result {
        Ok(TimeoutRet::Exited(status)) => {
            if preserve_status {
                let exit_code = status.code().unwrap_or_else(|| {
                    platform::status_signal(status).unwrap_or_else(|| {
                        // Extremely rare: process exited but we have neither exit code nor signal.
                        // This can happen on some platforms or in unusual termination scenarios.
                        ExitStatus::TimeoutFailed.into()
                    })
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

fn timeout(
    cmd: &[OsString],
    duration: Duration,
    signal: usize,
    kill_after: Option<Duration>,
    foreground: bool,
    preserve_status: bool,
    verbose: bool,
) -> UResult<()> {
    let mut cmd_builder = process::Command::new(&cmd[0]);
    cmd_builder
        .args(&cmd[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    platform::prepare(&mut cmd_builder, foreground, signal)
        .map_err(|err| USimpleError::new(ExitStatus::TimeoutFailed.into(), err.to_string()))?;

    let process = &mut cmd_builder.spawn().map_err(|err| {
        let status_code = match err.kind() {
            ErrorKind::NotFound => ExitStatus::CommandNotFound.into(),
            _ => ExitStatus::CannotInvoke.into(),
        };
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
    //
    // Like GNU, relaying a signal neither cancels the original deadline nor
    // stops us from relaying later signals: without `--kill-after`, we keep
    // waiting until the child exits or `duration` elapses.
    //
    // Relaying a signal to our process group also queues it for us. GNU
    // ignores such a signal from then on, so we skip it to avoid a loop.
    let start = Instant::now();
    let mut relayed = None;
    let mut relayed_to_group = Vec::new();
    let result = loop {
        // A zero duration disables the timer.
        let remaining = if duration.is_zero() {
            duration
        } else {
            match duration.checked_sub(start.elapsed()) {
                Some(remaining) if !remaining.is_zero() => remaining,
                _ => break Ok(None),
            }
        };
        match process.wait_or_timeout(remaining, false) {
            Ok(TimeoutRet::Interrupted(signal_to_send))
                if relayed_to_group.contains(&signal_to_send) => {}
            Ok(TimeoutRet::Interrupted(signal_to_send)) => {
                report_if_verbose(signal_to_send, &cmd[0], verbose);
                platform::send_signal(
                    process,
                    signal_to_send,
                    foreground,
                    Some(signal_to_send),
                    &spawn_state,
                );

                // Only the first relayed signal starts the kill-after timer.
                if let Some(kill_after) = kill_after {
                    return match wait_or_kill_process(
                        process,
                        &cmd[0],
                        kill_after,
                        preserve_status,
                        foreground,
                        verbose,
                        &spawn_state,
                    ) {
                        Ok(status) => Err(status.into()),
                        Err(e) => Err(USimpleError::new(
                            ExitStatus::TimeoutFailed.into(),
                            e.to_string(),
                        )),
                    };
                }
                relayed = Some(signal_to_send);
                if !foreground {
                    relayed_to_group.push(signal_to_send);
                }
            }
            Ok(TimeoutRet::Exited(status)) => break Ok(Some(status)),
            Ok(TimeoutRet::TimedOut) => break Ok(None),
            Err(e) => break Err(e),
        }
    };
    // The child was killed after we relayed a signal to it. A child that
    // survived the signal and exited normally keeps its own exit code, like
    // GNU.
    if let (Ok(Some(status)), Some(signal_sent)) = (&result, relayed)
        && status.code().is_none()
    {
        return Err(ExitStatus::SignalSent(signal_sent).into());
    }
    match result {
        Ok(Some(status)) => {
            let exit_code = status.code().unwrap_or_else(|| {
                platform::status_signal(status).map_or_else(
                    || ExitStatus::TimeoutFailed.into(),
                    platform::preserve_signal_info,
                )
            });
            Err(exit_code.into())
        }
        Ok(None) => {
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
        Err(_) => {
            // We're going to return ERR_EXIT_STATUS regardless of
            // whether `send_signal()` succeeds or fails
            platform::send_signal(process, signal, foreground, None, &spawn_state);
            Err(ExitStatus::TimeoutFailed.into())
        }
    }
}
