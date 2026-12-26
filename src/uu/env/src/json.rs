// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! `--output-format=json`: the environment `env` would print, keyed like
//! jc's `env` parser.

use std::env;

use uucore::json::{Value, env_records};

/// The current environment as a JSON array of `{"name", "value"}` records.
pub(crate) fn from_current_env() -> Value {
    env_records(env::vars_os().map(|(name, value)| {
        (
            name.to_string_lossy().into_owned().into(),
            value.to_string_lossy().into_owned().into(),
        )
    }))
}

/// The `NAME=VALUE` entries (as read with `--env0-from`) as a JSON array of
/// `{"name", "value"}` records. An entry without `=` has an empty value.
pub(crate) fn from_entries(entries: &[Vec<u8>]) -> Value {
    env_records(entries.iter().map(|entry| {
        let (name, value) = entry
            .iter()
            .position(|&b| b == b'=')
            .map_or((&entry[..], &[][..]), |eq| (&entry[..eq], &entry[eq + 1..]));
        (
            String::from_utf8_lossy(name),
            String::from_utf8_lossy(value),
        )
    }))
}
