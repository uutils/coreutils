// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use regex::Regex;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util_name;

/*
 * As dir use the same functions than ls, we don't have to retest them here.
 * We just test the default and the long output
 */

#[test]
fn test_dir() {
    new_ucmd!().succeeds();
}

#[test]
fn test_default_output() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.touch("some-file1");

    scene.ucmd().succeeds().stdout_contains("some-file1");

    scene
        .ucmd()
        .succeeds()
        .stdout_does_not_match(&Regex::new("[rwx-]{10}.*some-file1$").unwrap());
}

#[test]
fn test_default_format_overrides() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("file");
    for (flag, expected) in [("-1", "file\n"), ("--zero", "file\0")] {
        scene.ucmd().arg(flag).succeeds().stdout_only(expected);
    }
    for flag in ["--full-time", "--dired"] {
        scene.ucmd().arg(flag).succeeds().stdout_contains("total 0");
    }
}

#[test]
fn test_quoting_defaults() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a b");
    scene.ucmd().succeeds().stdout_only("a\\ b\n");
    scene.ucmd().arg("--zero").succeeds().stdout_only("a b\0");
    scene
        .ucmd()
        .env("QUOTING_STYLE", "literal")
        .succeeds()
        .stdout_only("a b\n");
    scene
        .ucmd()
        .env("QUOTING_STYLE", "literal")
        .arg("-b")
        .succeeds()
        .stdout_only("a\\ b\n");
    scene
        .ucmd()
        .arg("--dired")
        .succeeds()
        .stdout_contains(" a\\ b\n");
}

#[test]
#[cfg(unix)]
fn test_literal_quoting_on_terminal() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("a\nb");
    scene
        .ucmd()
        .env("QUOTING_STYLE", "literal")
        .terminal_simulation(true)
        .succeeds()
        .stdout_only("a?b\r\n");
    scene
        .ucmd()
        .env("QUOTING_STYLE", "literal")
        .arg("--show-control-chars")
        .terminal_simulation(true)
        .succeeds()
        .stdout_only("a\r\nb\r\n");
}

#[test]
fn test_long_output() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("some-dir1");
    at.touch("some-file1");

    scene
        .ucmd()
        .arg("-l")
        .succeeds()
        .stdout_contains("some-file1");

    scene
        .ucmd()
        .arg("-l")
        .succeeds()
        .stdout_matches(&Regex::new("[rwx-]{10}.*some-file1\n$").unwrap());
}

#[test]
fn test_invalid_option_exit_code() {
    new_ucmd!().arg("-/").fails().code_is(2);
}

#[test]
fn test_help_shows_dir_not_ls() {
    let result = new_ucmd!().arg("--help").succeeds();
    let output = result.stdout_str();

    // Verify help text contains "dir" in the usage line
    assert!(
        output.contains("dir [OPTION]"),
        "Help should show 'dir [OPTION]'"
    );

    // Verify help text does not incorrectly show "ls"
    assert!(
        !output.contains("ls [OPTION]"),
        "Help should not show 'ls [OPTION]'"
    );
}

#[test]
fn test_version() {
    new_ucmd!()
        .arg("--version")
        .succeeds()
        .no_stderr()
        .stdout_is(format!("dir {}\n", uucore::crate_version!()));
}

#[test]
#[cfg(target_os = "linux")]
fn test_write_error() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("file");

    scene
        .ucmd()
        .arg("file")
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("dir: write error: No space left on device\n");
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unknown_unit_of_block_size() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .arg("--block-size=1fb")
            .fails_with_code(2);
        let stderr = result.stderr_as_displayed();

        // The report names the utility as it was called, not `ls`.
        assert!(stderr.contains("dir:1:"), "{stderr}");
        assert!(stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        new_ucmd!()
            .arg("--block-size=1fb")
            .fails_with_code(2)
            .stderr_is("dir: invalid --block-size argument '1fb'\n");
    }
}

#[test]
fn test_short_version() {
    new_ucmd!()
        .arg("-V")
        .succeeds()
        .stdout_only(format!("dir {}\n", uucore::crate_version!()));
}

#[test]
fn test_posix_option_looking_operand_after_required_value() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("file");
    scene.fixtures.touch("--help");
    for value in ["", "1"] {
        scene
            .ucmd()
            .env("POSIXLY_CORRECT", value)
            .args(&["--width", "80", "-d1", "file", "--help"])
            .succeeds()
            .stdout_only("--help\nfile\n");
    }
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_ignore_consumes_help_and_keeps_raw_column_names() {
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("--help");
    scene.fixtures.touch("a");
    scene
        .fixtures
        .touch(std::ffi::OsStr::from_bytes(b"raw-\xff"));
    scene
        .ucmd()
        .env("QUOTING_STYLE", "literal")
        .args(&["-w80", "-T0", "--ignore", "--help"])
        .succeeds()
        .stdout_only_bytes(b"a  raw-\xff\n");
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_column_aliases_keep_distinct_literal_names() {
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    // Lossy conversion would print all three names as the same file.
    for name in [b"r-\xef\xbf\xbd".as_slice(), b"r-\xfe", b"r-\xff"] {
        scene.fixtures.touch(std::ffi::OsStr::from_bytes(name));
    }
    for flag in ["--format=columns", "-w=40", "-F=always", "-I=skip*"] {
        scene
            .ucmd()
            .env("LC_ALL", "C")
            .env("QUOTING_STYLE", "literal")
            .args(&[flag, "-T=4"])
            .succeeds()
            .stdout_only_bytes(b"r-\xef\xbf\xbd\tr-\xfe\tr-\xff\n");
    }
}
