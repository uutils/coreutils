// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore hashset Addrs addrs

#![cfg(any(all(unix, not(any(target_os = "aix", target_os = "redox"))), windows))]

use std::io::{Write, stdout};
use std::net::ToSocketAddrs;
use std::str;
use std::{collections::hash_set::HashSet, ffi::OsString};

use clap::builder::ValueParser;
use clap::{Arg, ArgAction, ArgMatches, Command};

use uucore::translate;

use uucore::{
    error::{FromIo, UResult},
    format_usage, os_str_as_bytes_lossy,
};

static OPT_DOMAIN: &str = "domain";
static OPT_IP_ADDRESS: &str = "ip-address";
static OPT_FQDN: &str = "fqdn";
static OPT_SHORT: &str = "short";
static OPT_HOST: &str = "host";

#[uucore::main(no_signals, no_flush)]
pub fn uumain(args: impl uucore::Args) -> UResult<()> {
    let matches = uucore::clap_localization::handle_clap_result(uu_app(), args)?;

    match matches.get_one::<OsString>(OPT_HOST) {
        None => display_hostname(&matches),
        Some(host) => {
            hostname::set(host).map_err_context(|| translate!("hostname-error-set-hostname"))
        }
    }
}

pub fn uu_app() -> Command {
    Command::new("hostname")
        .version(uucore::crate_version!())
        .help_template(uucore::localized_help_template(uucore::util_name()))
        .about(translate!("hostname-about"))
        .override_usage(format_usage(&translate!("hostname-usage")))
        .infer_long_args(true)
        .arg(
            Arg::new(OPT_DOMAIN)
                .short('d')
                .long("domain")
                .overrides_with_all([OPT_DOMAIN, OPT_IP_ADDRESS, OPT_FQDN, OPT_SHORT])
                .help(translate!("hostname-help-domain"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_IP_ADDRESS)
                .short('i')
                .long("ip-address")
                .overrides_with_all([OPT_DOMAIN, OPT_IP_ADDRESS, OPT_FQDN, OPT_SHORT])
                .help(translate!("hostname-help-ip-address"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_FQDN)
                .short('f')
                .long("fqdn")
                .overrides_with_all([OPT_DOMAIN, OPT_IP_ADDRESS, OPT_FQDN, OPT_SHORT])
                .help(translate!("hostname-help-fqdn"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_SHORT)
                .short('s')
                .long("short")
                .overrides_with_all([OPT_DOMAIN, OPT_IP_ADDRESS, OPT_FQDN, OPT_SHORT])
                .help(translate!("hostname-help-short"))
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new(OPT_HOST)
                .value_parser(ValueParser::os_string())
                .value_hint(clap::ValueHint::Hostname),
        )
}

fn display_hostname(matches: &ArgMatches) -> UResult<()> {
    let hostname = hostname::get().map_err_context(|| "failed to get hostname".to_owned())?;

    if matches.get_flag(OPT_IP_ADDRESS) {
        let addresses = (hostname.to_string_lossy().as_ref(), 1)
            .to_socket_addrs()
            .map_err_context(|| "failed to resolve socket addresses".to_owned())?;

        let mut hashset = HashSet::new();
        let mut output = String::new();
        for addr in addresses {
            // XXX: not sure why this is necessary...
            if hashset.insert(addr) {
                let mut ip = addr.to_string();
                if ip.ends_with(":1") {
                    let len = ip.len();
                    ip.truncate(len - 2);
                }
                output.push_str(&ip);
                output.push(' ');
            }
        }
        let len = output.len();
        if len > 0 {
            writeln!(stdout(), "{}", &output[0..len - 1])?;
        }

        Ok(())
    } else {
        let hostname_bytes = os_str_as_bytes_lossy(&hostname);
        let hostname_bytes = hostname_bytes.as_ref();
        let name = if matches.get_flag(OPT_SHORT) || matches.get_flag(OPT_DOMAIN) {
            if let Some(dot) = hostname_bytes.iter().position(|&byte| byte == b'.') {
                if matches.get_flag(OPT_SHORT) {
                    &hostname_bytes[..dot]
                } else {
                    &hostname_bytes[dot + 1..]
                }
            } else if matches.get_flag(OPT_SHORT) {
                hostname_bytes
            } else {
                return Ok(());
            }
        } else {
            hostname_bytes
        };

        let mut output = stdout().lock();
        output.write_all(name)?;
        writeln!(output)?;
        Ok(())
    }
}
