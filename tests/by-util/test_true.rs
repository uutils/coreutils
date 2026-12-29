// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use regex::Regex;
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
use std::fs::OpenOptions;
use uutests::new_ucmd;

#[test]
fn test_no_args() {
    new_ucmd!().succeeds().no_output();
}

#[test]
fn test_version() {
    let re = Regex::new(r"^true .*\d+\.\d+\.\d+\n$").unwrap();

    new_ucmd!()
        .args(&["--version"])
        .succeeds()
        .stdout_matches(&re);
}

#[test]
fn test_help() {
    new_ucmd!()
        .env("LANG", "en_US.UTF-8")
        .env("COLUMNS", "100")
        .env("NO_COLOR", "1")
        .args(&["--help"])
        .succeeds()
        .stdout_is(
            "Returns true, a successful exit status.

Immediately returns with the exit status 0, except when invoked with one of the recognized
options. In those cases it will try to write the help or version text. Any IO error during this
operation causes the program to return 1 instead.

Usage: true

Options:
      --help     Print help information
      --version  Print version information
",
        );
}

#[test]
fn test_short_options() {
    for option in ["-h", "-V"] {
        new_ucmd!().arg(option).succeeds().no_output();
    }
}

#[test]
fn test_extra_args() {
    for option in ["--help", "--version"] {
        new_ucmd!().args(&[option, "test"]).succeeds().no_output();
    }
}

#[test]
fn test_conflict() {
    new_ucmd!()
        .args(&["--help", "--version"])
        .succeeds()
        .no_output();
}

#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_full() {
    for option in ["--version", "--help"] {
        let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

        new_ucmd!()
            .arg(option)
            .set_stdout(dev_full)
            .fails()
            .stderr_is("true: No space left on device\n");
    }
}
