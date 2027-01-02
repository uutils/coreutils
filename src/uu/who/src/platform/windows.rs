// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) INFOW StationName WinStation

use super::{Row, Who, format_idle, format_timestamp};
use uucore::display::Quotable;
use uucore::error::{UResult, USimpleError};
use uucore::translate;
use uucore::wts::{
    Sessions, WTSINFOW, client_name, current_session_id, session_info, session_user_name,
};

impl Who {
    pub(super) fn exec(&self) -> UResult<()> {
        if self.args.len() == 1 || self.select.has_events() {
            return Err(USimpleError::new(1, translate!("who-windows-usage")));
        }
        let current = self
            .own_terminal_only
            .then(current_session_id)
            .transpose()?;
        let sessions = Sessions::enumerate()?;
        if self.layout.header && !self.names_only {
            self.emit_header()?;
        }
        let mut names = Vec::new();
        for id in sessions.ids() {
            if current.is_some_and(|own| own != id) {
                continue;
            }
            if self.names_only {
                if let Some(name) = session_user_name(id).filter(|s| !s.is_empty()) {
                    names.push(name.to_string_lossy().into_owned());
                }
                continue;
            }
            // A session may disappear or be inaccessible to the caller.
            let Some(info) = session_info(id) else {
                continue;
            };
            let user = wide_string(&info.UserName);
            if user.is_empty() {
                continue;
            }
            self.emit_session(&info, &user)?;
        }
        if self.names_only {
            self.emit_names(&names)?;
        }
        Ok(())
    }
}

fn wide_string(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn windows_timestamp_to_unix(timestamp: i64) -> i64 {
    ((timestamp as i128 - 116_444_736_000_000_000) / 10_000_000) as i64
}

fn optional_timestamp(timestamp: i64) -> Option<i64> {
    (timestamp != 0).then(|| windows_timestamp_to_unix(timestamp))
}

impl Who {
    fn emit_session(&self, session: &WTSINFOW, user: &str) -> UResult<()> {
        let mut host = client_name(session.SessionId)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if self.resolve_hosts {
            host = canonicalize_host(&host)?;
        }
        let note = if host.is_empty() {
            host
        } else {
            format!("({host})")
        };
        let idle = match optional_timestamp(session.LastInputTime) {
            Some(last_touched) => format_idle(last_touched, 0),
            None => "  ?".into(),
        };
        let time = optional_timestamp(session.LogonTime)
            .and_then(|timestamp| time::OffsetDateTime::from_unix_timestamp(timestamp).ok())
            .map(|t| time::UtcOffset::local_offset_at(t).map_or(t, |offset| t.to_offset(offset)))
            .map(format_timestamp)
            .unwrap_or_default();

        self.emit_row(&Row {
            user,
            write_state: '?',
            line: &wide_string(&session.WinStationName),
            time: &time,
            idle: &idle,
            note: &note,
            ..Row::default()
        })
    }
}

fn canonicalize_host(host: &str) -> UResult<String> {
    if host.is_empty() {
        return Ok(String::new());
    }
    let Ok(address) = host.parse() else {
        return Ok(host.to_owned());
    };

    dns_lookup::lookup_addr(&address)
        .map_err(|_| {
            translate!(
                "who-canonicalize-error",
                "host" => host.split(':').next().unwrap_or(host).quote()
            )
        })
        .map_err(|message| USimpleError::new(1, message))
}
