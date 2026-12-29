// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

//! `--output-format=json`: the printed variables, keyed like jc's `env`
//! parser.

use std::env;
use std::ffi::OsString;

use uucore::error::UResult;
use uucore::json::{env_records, print_json};

/// Prints the whole environment, or the named variables that are set, as a
/// JSON array of `{"name", "value"}` records. As with the text output, a
/// variable that is not set (or a name with `=`) is left out and makes the
/// exit status 1.
pub(crate) fn print_variables(variables: &[OsString]) -> UResult<()> {
    let found: Vec<(OsString, OsString)> = if variables.is_empty() {
        env::vars_os().collect()
    } else {
        let names = variables
            .iter()
            .filter(|name| !name.as_encoded_bytes().contains(&b'='));
        names
            .filter_map(|name| Some((name.clone(), env::var_os(name)?)))
            .collect()
    };
    let records = found
        .iter()
        .map(|(name, value)| (name.to_string_lossy(), value.to_string_lossy()));
    print_json(&env_records(records))?;
    if found.len() < variables.len() {
        Err(1.into())
    } else {
        Ok(())
    }
}
