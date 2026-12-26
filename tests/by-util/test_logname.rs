// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use regex::Regex;
use uutests::new_ucmd;
use uutests::util::login_name_available;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_normal() {
    let result = new_ucmd!().run();
    if !login_name_available() {
        result.code_is(1);
        return;
    }

    result.success();
    assert!(!result.stdout_str().trim().is_empty());
}

#[test]
fn test_help() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("Print user's login name");
}

#[test]
fn test_output_format() {
    let result = new_ucmd!().run();
    if !login_name_available() {
        result.code_is(1);
        return;
    }
    result.success();
    assert!(
        Regex::new(r"^[^\r\n]+\n$")
            .unwrap()
            .is_match(result.stdout_str()),
        "unexpected logname output: {:?}",
        result.stdout_str()
    );
}
