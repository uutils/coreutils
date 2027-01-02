// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nconfined

use rstest::rstest;
use std::os::unix::fs::PermissionsExt;

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::get_getfattr_output;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util::run_ucmd_as_root;
use uutests::util_name;

//Reject 2^32+1 major/minor device number
#[test]
fn test_mknod_overflow_major_minor() {
    new_ucmd!()
        .arg("lg32")
        .arg("c")
        .arg("4294967296")
        .arg("1")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("invalid value '4294967296'"); //clap generated message, thats fine.
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_mknod_dev_overflow_32bit() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(&["node", "b", "4104", "0"])
        .fails()
        .no_stdout()
        .stderr_contains("Invalid argument");
    assert!(ts.fixtures.plus("node").symlink_metadata().is_err());
}

#[test]
fn test_mknod_invalid_arg() {
    new_ucmd!()
        .arg("--foo")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("unexpected argument '--foo' found");
}

#[rstest]
#[case("f")]
#[case("d")]
#[case("l")]
#[case("s")]
#[case("?")]
#[case("regular")]
#[case("directory")]
#[case("symlink")]
#[case("socket")]
fn test_mknod_invalid_file_type(#[case] file_type: &str) {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(&["node", file_type, "1", "2"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("invalid device type");
    assert!(ts.fixtures.plus("node").symlink_metadata().is_err());
}

#[test]
fn test_mknod_help() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .no_stderr()
        .stdout_contains("Usage:");
}

#[test]
fn test_mknod_version() {
    assert!(
        new_ucmd!()
            .arg("--version")
            .succeeds()
            .no_stderr()
            .stdout_str()
            .starts_with("mknod")
    );
}

#[test]
#[cfg(target_os = "linux")]
fn test_mknod_non_utf8_file_name() {
    use std::os::unix::ffi::OsStrExt;
    use uutests::at_and_ucmd;

    let (at, mut ucmd) = at_and_ucmd!();

    let file_name = std::ffi::OsStr::from_bytes(b"fifo_\xFF\xFE");

    ucmd.arg(file_name).arg("p").succeeds().no_output();
    assert!(std::path::Path::new(&at.plus(file_name)).exists());
}

#[test]
fn test_mknod_fifo_default_writable() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd().arg("test_file").arg("p").succeeds();
    assert!(ts.fixtures.is_fifo("test_file"));
    assert!(!ts.fixtures.metadata("test_file").permissions().readonly());
}

#[test]
fn test_mknod_fifo_mnemonic_usage() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd().arg("test_file").arg("pipe").succeeds();
    assert!(ts.fixtures.is_fifo("test_file"));
}

#[test]
fn test_mknod_fifo_read_only() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .arg("-m")
        .arg("a=r")
        .arg("test_file")
        .arg("p")
        .succeeds();
    assert!(ts.fixtures.is_fifo("test_file"));
    assert!(ts.fixtures.metadata("test_file").permissions().readonly());
}

#[test]
fn test_mknod_context_without_security_support() {
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    if uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is enabled");
        return;
    }
    #[cfg(all(feature = "smack", target_os = "linux"))]
    if uucore::smack::is_smack_enabled() {
        println!("Test skipped: SMACK is enabled");
        return;
    }

    let warning =
        "mknod: warning: ignoring --context; it requires an SELinux/SMACK-enabled kernel\n";
    for (arg, stderr) in [
        ("--context=con", warning),
        ("--context=", warning),
        ("--context", ""),
        ("-Z", ""),
    ] {
        let ts = TestScenario::new(util_name!());
        ts.ucmd()
            .args(&[arg, "fifo", "p"])
            .succeeds()
            .no_stdout()
            .stderr_is(stderr);
        assert!(ts.fixtures.is_fifo("fifo"));
    }
}

#[test]
fn test_mknod_fifo_invalid_extra_operand() {
    new_ucmd!()
        .arg("test_file")
        .arg("p")
        .arg("1")
        .arg("2")
        .fails()
        .stderr_contains("Fifos do not have major and minor device numbers");
}

#[test]
fn test_mknod_character_device_requires_major_and_minor() {
    new_ucmd!()
        .arg("test_file")
        .arg("c")
        .fails_with_code(1)
        .stderr_contains("Special files require major and minor device numbers.");
    new_ucmd!()
        .arg("test_file")
        .arg("c")
        .arg("1")
        .fails_with_code(1)
        .stderr_contains("Special files require major and minor device numbers.");
    new_ucmd!()
        .arg("test_file")
        .arg("c")
        .arg("1")
        .arg("c")
        .fails()
        .stderr_contains("invalid value 'c'");
    new_ucmd!()
        .arg("test_file")
        .arg("c")
        .arg("c")
        .arg("1")
        .fails()
        .stderr_contains("invalid value 'c'");
}

#[test]
fn test_mknod_invalid_mode() {
    new_ucmd!()
        .arg("--mode")
        .arg("rw")
        .arg("test_file")
        .arg("p")
        .fails()
        .no_stdout()
        .code_is(1)
        .stderr_contains("invalid mode");
}

#[test]
fn test_mknod_mode_permissions() {
    for test_mode in [0o0666, 0o0000, 0o0444, 0o0004, 0o0040, 0o0400, 0o0644] {
        let ts = TestScenario::new(util_name!());
        let filename = format!("null_file-{test_mode:04o}");

        if let Ok(result) = run_ucmd_as_root(
            &ts,
            &[
                "--mode",
                &format!("{test_mode:04o}"),
                &filename,
                "c",
                "1",
                "3",
            ],
        ) {
            result.success().no_stdout();
        } else {
            print!("Test skipped; `mknod c 1 3` for null char dev requires root user");
            break;
        }

        assert!(ts.fixtures.is_char_device(&filename));
        let permissions = ts.fixtures.metadata(&filename).permissions();
        assert_eq!(test_mode, PermissionsExt::mode(&permissions) & 0o777);
    }
}

#[test]
fn test_mknod_mode_comma_separated() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .arg("-m")
        .arg("u=rwx,g=rx,o=")
        .arg("test_file")
        .arg("p")
        .succeeds();
    assert!(ts.fixtures.is_fifo("test_file"));
    assert_eq!(
        ts.fixtures.metadata("test_file").permissions().mode() & 0o777,
        0o750
    );
}

#[test]
fn test_mknod_mode_capital_x_adds_no_execute() {
    for mode in ["a+X", "u+X", "go+rX", "a-x+X", "a+rwX", "u=rwX"] {
        let ts = TestScenario::new(util_name!());
        ts.ucmd().args(&["-m", mode, "test_fifo", "p"]).succeeds();
        assert!(ts.fixtures.is_fifo("test_fifo"));
        assert_eq!(
            ts.fixtures.metadata("test_fifo").permissions().mode() & 0o777,
            0o666,
            "mode {mode}"
        );
    }
}

#[rstest]
#[case::minus_w(&["-m", "-w"], 0o466)]
#[case::long_minus_w_plus_x(&["--mode", "-w+x"], 0o577)]
#[case::minus_octal(&["-m", "-7,u+r"], 0o660)]
fn test_mknod_mode_starting_with_hyphen(#[case] mode_args: &[&str], #[case] expected: u32) {
    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .args(mode_args)
        .args(&["test_fifo", "p"])
        .umask(0o022)
        .succeeds()
        .no_output();
    assert!(ts.fixtures.is_fifo("test_fifo"));
    assert_eq!(
        ts.fixtures.metadata("test_fifo").permissions().mode() & 0o777,
        expected
    );
}

#[test]
fn test_mknod_fifo_with_mode_and_umask() {
    use uucore::fs::display_permissions;
    let ts = TestScenario::new(util_name!());

    let test_fifo_creation = |mode: &str, umask: u16, expected: &str| {
        ts.ucmd()
            .args(&["-m", mode, "fifo_test", "p"])
            .umask(libc::mode_t::from(umask))
            .succeeds();

        let metadata = ts.fixtures.metadata("fifo_test");
        assert_eq!(display_permissions(&metadata, true), expected);
        ts.fixtures.remove("fifo_test");
    };

    test_fifo_creation("734", 0o077, "prwx-wxr--"); // spell-checker:disable-line
    test_fifo_creation("706", 0o777, "prwx---rw-"); // spell-checker:disable-line
    test_fifo_creation("a=r", 0o022, "pr--r--r--"); // spell-checker:disable-line
    test_fifo_creation("u+x", 0o022, "prwxrw-rw-"); // spell-checker:disable-line
}

#[test]
fn test_mknod_fifo_with_umask() {
    use uucore::fs::display_permissions;
    let ts = TestScenario::new(util_name!());

    let test_fifo_creation = |umask: u16, expected: &str| {
        ts.ucmd()
            .args(&["fifo_test", "p"])
            .umask(libc::mode_t::from(umask))
            .succeeds();

        let metadata = ts.fixtures.metadata("fifo_test");
        assert_eq!(display_permissions(&metadata, true), expected);
        ts.fixtures.remove("fifo_test");
    };

    test_fifo_creation(0o022, "prw-r--r--"); // spell-checker:disable-line
    test_fifo_creation(0o077, "prw-------"); // spell-checker:disable-line
    test_fifo_creation(0o777, "p---------"); // spell-checker:disable-line
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mknod_selinux() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is not enabled");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dest = "test_file";
    let args = [
        "-Z",
        "--context",
        "--context=unconfined_u:object_r:user_tmp_t:s0",
    ];
    for arg in args {
        ts.ucmd()
            .arg(arg)
            .arg("-m")
            .arg("a=r")
            .arg(dest)
            .arg("p")
            .succeeds();
        assert!(ts.fixtures.is_fifo("test_file"));
        assert!(ts.fixtures.metadata("test_file").permissions().readonly());

        let context_value = get_getfattr_output(&at.plus_as_string(dest));
        assert!(
            context_value.contains("unconfined_u"),
            "Expected 'unconfined_u' not found in getfattr output:\n{context_value}"
        );
        at.remove(at.plus(dest));
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mknod_selinux_invalid() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is not enabled");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dest = "orig";

    let args = [
        "--context=a",
        "--context=unconfined_u:object_r:user_tmp_t:s0:a",
        "--context=nconfined_u:object_r:user_tmp_t:s0",
    ];
    for arg in args {
        new_ucmd!()
            .arg(arg)
            .arg("-m")
            .arg("a=r")
            .arg(dest)
            .arg("p")
            .fails()
            .stderr_contains("failed to");
        if at.file_exists(dest) {
            at.remove(dest);
        }
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mknod_selinux_invalid_cleanup() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is not enabled");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dest = "test_fifo";

    new_ucmd!()
        .arg("--context=invalid_context_t")
        .arg(at.plus(dest))
        .arg("p")
        .fails()
        .no_stdout();

    // invalid context → node must not exist
    assert!(!at.file_exists(dest));
}

// The mode is only parsed where a mode means something.
#[cfg(unix)]
#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;
    #[test]
    fn test_snippet_points_at_the_bad_operator() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-m", "u+rw?", "some_node", "p"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid mode"), "{stderr}");
        // The caret lands on `?`: three columns of `-m ` and four of mode.
        assert_eq!(result.caret_column(), Some(8), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        // The test harness pipes stderr, so the report must not appear.
        let result = new_ucmd!()
            .args(&["-m", "u+rw?", "some_node", "p"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.starts_with("mknod: "), "{stderr}");
        assert!(!stderr.contains(":1:"), "{stderr}");
    }
}
