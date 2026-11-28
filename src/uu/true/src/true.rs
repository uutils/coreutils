// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use clap::Command;
use std::io::{self, Write as _};
use uucore::error::strip_errno;
use uucore::{HelpVersion as _, crate_version, show_error, translate};

// uucore::main does not support no-result
pub fn uumain(mut args: impl uucore::Args) -> i32 {
    #[cold]
    #[inline(never)]
    fn help_version(flag: std::ffi::OsString) -> i32 {
        let res = if flag == "--help" {
            uu_app().print_help()
        } else if flag == "--version" {
            // avoid `uu_app` for smaller binary size
            writeln!(io::stdout(), "true {}", crate_version!())
        } else {
            return 0;
        };
        // `std` aborts when stdio was closed and /dev is not mounted since uucore::main is not used.
        #[cfg(all(unix, not(target_os = "fuchsia")))]
        uucore::init_startup_state_capture!();
        if let Err(e) = res
            && e.kind() != io::ErrorKind::BrokenPipe
        {
            show_error!("{}", strip_errno(&e));
            return 1;
        }
        0
    }

    // skip binary name
    let (Some(flag), None) = (args.nth(1), args.next()) else {
        return 0;
    };
    help_version(flag)
}

pub fn uu_app() -> Command {
    Command::new("true")
        .version(crate_version!())
        .help_template(uucore::localized_help_template("true"))
        .about(translate!("true-about"))
        .help_version()
}
