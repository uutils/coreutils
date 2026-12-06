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
    format_usage,
};

static OPT_DOMAIN: &str = "domain";
static OPT_IP_ADDRESS: &str = "ip-address";
static OPT_FQDN: &str = "fqdn";
static OPT_SHORT: &str = "short";
static OPT_HOST: &str = "host";

#[uucore::main(no_signals)]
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

/// DNS domain part of a host name (everything after the first `.`).
///
/// Matches net-tools `hostname -d` / `dnsdomainname`: no trailing domain yields
/// `None` (print nothing). The NIS/`domainname` value `(none)` comes from
/// `getdomainname(2)`, not from this DNS derivation.
fn dns_domain(hostname: &str) -> Option<&str> {
    hostname
        .char_indices()
        .find(|&(_, c)| c == '.')
        .map(|(i, _)| &hostname[i + 1..])
}

/// Short host name (everything before the first `.`), or the whole name.
fn short_hostname(hostname: &str) -> &str {
    hostname
        .char_indices()
        .find(|&(_, c)| c == '.')
        .map_or(hostname, |(i, _)| &hostname[..i])
}

fn display_hostname(matches: &ArgMatches) -> UResult<()> {
    let hostname = hostname::get()
        .map_err_context(|| "failed to get hostname".to_owned())?
        .to_string_lossy()
        .into_owned();

    if matches.get_flag(OPT_IP_ADDRESS) {
        let addresses = (hostname, 1)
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
        if matches.get_flag(OPT_SHORT) {
            writeln!(stdout(), "{}", short_hostname(&hostname))?;
            return Ok(());
        }
        if matches.get_flag(OPT_DOMAIN) {
            if let Some(domain) = dns_domain(&hostname) {
                writeln!(stdout(), "{domain}")?;
            }
            return Ok(());
        }

        writeln!(stdout(), "{hostname}")?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{dns_domain, short_hostname};

    #[test]
    fn dns_domain_none_without_dot() {
        assert_eq!(dns_domain("localhost"), None);
        assert_eq!(dns_domain("myhost"), None);
    }

    #[test]
    fn dns_domain_after_first_dot() {
        assert_eq!(dns_domain("host.example.com"), Some("example.com"));
        assert_eq!(dns_domain("a.b.c"), Some("b.c"));
    }

    #[test]
    fn short_hostname_before_first_dot() {
        assert_eq!(short_hostname("host.example.com"), "host");
        assert_eq!(short_hostname("localhost"), "localhost");
    }
}
