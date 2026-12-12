// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) passwd

use std::io::Write;
use uucore::{
    display::Quotable,
    entries::{Passwd, get_groups_real_gid_first, gid2grp},
    error::{FromIo, UError, UResult},
    format_usage,
    io::stdout_line,
    show,
};

use clap::{Arg, ArgAction, Command};
use uucore::translate;

mod options {
    pub const USERS: &str = "USERNAME";
}

#[derive(Debug, thiserror::Error)]
enum GroupsError {
    #[error("{message}", message = translate!("groups-error-fetch"))]
    GetGroupsFailed,

    #[error("{message} {gid}", message = translate!("groups-error-notfound"), gid = .0)]
    GroupNotFound(u32),

    #[error("{user}: {message}", user = .0.quote(), message = translate!("groups-error-user"))]
    UserNotFound(String),
}

impl UError for GroupsError {}

fn infallible_gid2grp(gid: u32) -> String {
    if let Ok(grp) = gid2grp(gid) {
        grp
    } else {
        // The `show!()` macro sets the global exit code for the program.
        show!(GroupsError::GroupNotFound(gid));
        gid.to_string()
    }
}

// Detect closed stdout in standalone builds without enabling signal setup.
#[cfg(all(unix, not(target_os = "fuchsia")))]
uucore::init_startup_state_capture!(stdio);

#[uucore::main(no_signals)]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    let users: Vec<String> = matches
        .get_many::<String>(options::USERS)
        .map(|v| v.map(ToString::to_string).collect())
        .unwrap_or_default();

    let mut out = stdout_line();
    let mut write_result = Ok(());
    if users.is_empty() {
        let gids = get_groups_real_gid_first().map_err(|_| GroupsError::GetGroupsFailed)?;
        let groups: Vec<String> = gids.into_iter().map(infallible_gid2grp).collect();
        write_result = writeln!(out, "{}", groups.join(" "));
    }

    for user in users {
        match Passwd::locate_name(user.as_str()) {
            Ok(p) => {
                let groups: Vec<String> =
                    p.belongs_to().into_iter().map(infallible_gid2grp).collect();
                // Keep checking later users after the first write error.
                if write_result.is_ok() {
                    write_result = writeln!(out, "{user} : {}", groups.join(" "));
                }
            }
            Err(_) => {
                // The `show!()` macro sets the global exit code for the program.
                show!(GroupsError::UserNotFound(user));
            }
        }
    }
    write_result.map_err_context(|| translate!("common-write-error"))
}

pub fn uu_app() -> Command {
    Command::new("groups")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template("groups"))
        .about(translate!("groups-about"))
        .override_usage(format_usage(&translate!("groups-usage")))
        .infer_long_args(true)
        .arg(
            Arg::new(options::USERS)
                .action(ArgAction::Append)
                .value_name(options::USERS)
                .value_hint(clap::ValueHint::Username),
        )
}
