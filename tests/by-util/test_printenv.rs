// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use uutests::new_ucmd;

#[test]
fn test_get_all() {
    new_ucmd!()
        .env("HOME", "FOO")
        .env("KEY", "VALUE")
        .succeeds()
        .stdout_contains("HOME=FOO")
        .stdout_contains("KEY=VALUE");
}

#[test]
fn test_get_var() {
    new_ucmd!()
        .env("KEY", "VALUE")
        .env("FOO", "BAR")
        .arg("KEY")
        .succeeds()
        .stdout_is("VALUE\n");
}

#[test]
fn test_repeated_options() {
    new_ucmd!()
        .env("KEY", "VALUE")
        .env("FOO", "BAR")
        .args(&["-0", "KEY", "--null", "FOO"])
        .succeeds()
        .stdout_only("VALUE\0BAR\0");
}

#[test]
fn test_ignore_equal_var() {
    // Basic printenv functionality
    new_ucmd!().env("a=b", "c").arg("a=b").fails().no_stdout();
}

#[test]
fn test_silent_error_equal_var() {
    // printenv should ignore variables with equal signs e.g. a=b=c
    new_ucmd!()
        .env("KEY", "VALUE")
        .env("a=b", "c")
        .arg("KEY")
        .arg("a=b")
        .fails_with_code(1)
        .stdout_is("VALUE\n")
        .no_stderr();
}

#[test]
fn test_silent_error_not_present() {
    // printenv should ignore unspecified variables, not panic on them
    new_ucmd!()
        .env("KEY", "VALUE")
        .arg("FOO")
        .arg("KEY")
        .fails_with_code(1)
        .stdout_is("VALUE\n")
        .no_stderr();
}

#[test]
fn test_invalid_option_exit_code() {
    // printenv should return exit code 2 for invalid options
    // This matches GNU printenv behavior and the GNU tests expectation
    new_ucmd!()
        .arg("-/")
        .fails()
        .code_is(2)
        .stderr_contains("unexpected argument")
        .stderr_contains("For more information, try '--help'");
}

#[test]
fn test_null_separator() {
    // printenv should use \x00 as separator if null option is provided
    for null_opt in ["-0", "--null"] {
        new_ucmd!()
            .env("HOME", "FOO")
            .env("KEY", "VALUE")
            .arg(null_opt)
            .succeeds()
            .stdout_contains("HOME=FOO\x00")
            .stdout_contains("KEY=VALUE\x00");

        new_ucmd!()
            .env("HOME", "FOO")
            .env("KEY", "VALUE")
            .env("FOO", "BAR")
            .arg(null_opt)
            .arg("HOME")
            .arg("KEY")
            .succeeds()
            .stdout_is("FOO\x00VALUE\x00");
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
#[cfg(not(any(target_os = "freebsd", target_os = "android", target_os = "openbsd")))]
fn test_non_utf8_value() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    // Environment variable values can contain non-UTF-8 bytes on Unix.
    // printenv should output them correctly, matching GNU behavior.
    // Reproduces: LD_PRELOAD=$'/tmp/lib.so\xff' printenv LD_PRELOAD
    let value_with_invalid_utf8 = OsStr::from_bytes(b"/tmp/lib.so\xff");

    let result = new_ucmd!()
        .env("LD_PRELOAD", value_with_invalid_utf8)
        .arg("LD_PRELOAD")
        .run();

    // Use byte-based assertions to avoid UTF-8 conversion issues
    // when the test framework tries to format error messages
    assert!(
        result.succeeded(),
        "Command failed with exit code: {:?}, stderr: {:?}",
        result.code(),
        String::from_utf8_lossy(result.stderr())
    );
    result.stdout_is_bytes(b"/tmp/lib.so\xff\n");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_non_utf8_env_vars() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let non_utf8_value = OsString::from_vec(b"hello\x80world".to_vec());
    new_ucmd!()
        .env("NON_UTF8_VAR", &non_utf8_value)
        .succeeds()
        .stdout_contains_bytes(b"NON_UTF8_VAR=hello\x80world");
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(unix)]
fn test_non_utf8_name() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let name = OsStr::from_bytes(b"A\xff");
    new_ucmd!()
        .env(name, "1")
        .arg(name)
        .succeeds()
        .stdout_is("1\n");

    // a name with an equal sign is still ignored, and a missing one still fails
    for name in [b"A\xff=B".as_slice(), b"B\xff"] {
        new_ucmd!()
            .arg(OsStr::from_bytes(name))
            .fails_with_code(1)
            .no_output();
    }
}

mod quoting_style {
    use uutests::new_ucmd;

    use rstest::rstest;
    use rstest_reuse::{apply, template};

    #[template]
    #[rstest]
    #[case::literal("literal", "a b", "c d")]
    #[case::escape("escape", "a\\ b", "c\\ d")]
    #[case::shell("shell", "'a b'", "'c d'")]
    #[case::c("c", "\"a b\"", "\"c d\"")]
    fn test_qs(#[case] qs: &str, #[case] key: &str, #[case] val: &str) {}

    #[apply(test_qs)]
    fn test_qs_arg(qs: &str, key: &str, val: &str) {
        new_ucmd!()
            .env("a b", "c d")
            .args(&["--quoting-style", qs])
            .succeeds()
            .stdout_contains(format!("{key}={val}"));

        new_ucmd!()
            .env("a b", "c d")
            .arg("a b")
            .args(&["--quoting-style", qs])
            .succeeds()
            .stdout_is(format!("{val}\n"));
    }

    #[cfg(unix)]
    #[apply(test_qs)]
    fn test_qs_env(qs: &str, key: &str, val: &str) {
        new_ucmd!()
            .env("QUOTING_STYLE", qs)
            .env("a b", "c d")
            .terminal_simulation(true)
            .succeeds()
            .stdout_contains(format!("{key}={val}"));

        new_ucmd!()
            .env("QUOTING_STYLE", qs)
            .env("a b", "c d")
            .arg("a b")
            .terminal_simulation(true)
            .succeeds()
            .stdout_is(format!("{val}\r\n"));
    }

    #[template]
    #[rstest]
    #[case::locale_c("C", "locale", "'a b'", "'c d'")]
    #[case::clocale_c("C", "clocale", "\"a b\"", "\"c d\"")]
    #[case::locale_utf8("en_US.UTF-8", "locale", "\u{2018}a b\u{2019}", "\u{2018}c d\u{2019}")]
    #[case::clocale_utf8("en_US.UTF-8", "clocale", "\u{2018}a b\u{2019}", "\u{2018}c d\u{2019}")]
    fn test_qs_locale(
        #[case] locale: &str,
        #[case] qs: &str,
        #[case] key: &str,
        #[case] val: &str,
    ) {
    }

    #[apply(test_qs_locale)]
    fn test_qs_locale_arg(locale: &str, qs: &str, key: &str, val: &str) {
        new_ucmd!()
            .env("LC_ALL", locale)
            .env("a b", "c d")
            .args(&["--quoting-style", qs])
            .succeeds()
            .stdout_contains(format!("{key}={val}"));

        new_ucmd!()
            .env("LC_ALL", locale)
            .env("a b", "c d")
            .arg("a b")
            .args(&["--quoting-style", qs])
            .succeeds()
            .stdout_is(format!("{val}\n"));
    }

    #[cfg(unix)]
    #[apply(test_qs_locale)]
    fn test_qs_locale_env(locale: &str, qs: &str, key: &str, val: &str) {
        new_ucmd!()
            .env("QUOTING_STYLE", qs)
            .env("LC_ALL", locale)
            .env("a b", "c d")
            .terminal_simulation(true)
            .succeeds()
            .stdout_contains(format!("{key}={val}"));

        new_ucmd!()
            .env("QUOTING_STYLE", qs)
            .env("LC_ALL", locale)
            .env("a b", "c d")
            .arg("a b")
            .terminal_simulation(true)
            .succeeds()
            .stdout_is(format!("{val}\r\n"));
    }

    // Check that the QUOTING_STYLE environment variable is ignored when
    // stdout is not a terminal (default in test environment)
    #[test]
    fn test_qs_env_no_effect_without_tty() {
        new_ucmd!()
            .env("QUOTING_STYLE", "c")
            .env("a b", "c d")
            .arg("a b")
            .succeeds()
            .stdout_is("c d\n");
    }

    // Check that --quoting-style option takes precedence
    // over the QUOTING_STYLE environment variable
    #[cfg(unix)]
    #[test]
    fn test_qs_arg_precedence() {
        new_ucmd!()
            .env("QUOTING_STYLE", "c")
            .env("a b", "c d")
            .arg("a b")
            .arg("--quoting-style=escape")
            .terminal_simulation(true)
            .succeeds()
            .stdout_is("c\\ d\r\n");
    }

    #[test]
    fn test_qs_arg_invalid() {
        new_ucmd!()
            .arg("--quoting-style=invalid")
            .fails_with_code(1)
            .stderr_contains("error: invalid value 'invalid' for '--quoting-style");
    }

    #[cfg(unix)]
    #[test]
    fn test_qs_env_invalid() {
        new_ucmd!()
            .env("QUOTING_STYLE", "invalid")
            .terminal_simulation(true)
            .succeeds()
            .stderr_is(
                "printenv: ignoring invalid value of environment variable QUOTING_STYLE: 'invalid'\r\n",
            );
    }
}

#[cfg(feature = "json")]
#[test]
fn test_json_named_variables() {
    // In the order given; a missing variable is left out and fails the run.
    let result = new_ucmd!()
        .env("ZETA", "last letter")
        .env("ALPHA", "a=1")
        .args(&["--output-format=json", "ZETA", "UU_NOT_SET", "ALPHA"])
        .fails_with_code(1);
    let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
    assert_eq!(
        value,
        serde_json::json!([
            {"name": "ZETA", "value": "last letter"},
            {"name": "ALPHA", "value": "a=1"},
        ])
    );
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[cfg(all(unix, feature = "json"))]
#[test]
fn test_json_non_utf8_name() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    // JSON is UTF-8, so the invalid byte is printed as U+FFFD
    let name = OsStr::from_bytes(b"A\xff");
    new_ucmd!()
        .env(name, "1")
        .arg("--output-format=json")
        .arg(name)
        .succeeds()
        .stdout_only("[{\"name\":\"A\u{fffd}\",\"value\":\"1\"}]\n");
}
#[cfg(target_os = "linux")]
#[test]
fn test_write_error_exit_code() {
    for args in [&["KEY"][..], &["-0", "KEY"], &[]] {
        let dev_full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        new_ucmd!()
            .env("KEY", "VALUE")
            .args(args)
            .set_stdout(dev_full)
            .fails_with_code(2)
            .stderr_is("printenv: write error: No space left on device\n");
    }
}
