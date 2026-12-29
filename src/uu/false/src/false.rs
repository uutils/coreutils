// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// uucore::main does not support no-result
pub fn uumain(mut args: impl uucore::Args) -> i32 {
    // skip binary name
    let (Some(flag), None) = (args.nth(1), args.next()) else {
        return 1;
    };
    uucore::status_help::help_version(
        flag,
        "false",
        "false-about",
        concat!("false ", uucore::crate_version!(), "\n"),
        1,
    )
}
