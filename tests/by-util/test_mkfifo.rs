// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nconfined

use std::os::unix::fs::PermissionsExt;

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::get_getfattr_output;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util_name;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_create_fifo_missing_operand() {
    new_ucmd!().fails(); // clap provided error message
}

#[test]
fn test_create_one_fifo() {
    new_ucmd!().arg("abc").succeeds();
}

#[test]
fn test_create_one_fifo_with_invalid_mode() {
    new_ucmd!()
        .arg("abcd")
        .arg("-m")
        .arg("invalid")
        .fails()
        .stderr_contains("invalid mode");

    new_ucmd!()
        .arg("abcd")
        .arg("-m")
        .arg("0999")
        .fails()
        .stderr_contains("invalid mode");
}

#[test]
fn test_comma_separated_numeric_mode_is_rejected() {
    // A numeric mode has to be the whole mode, so a FIFO is not created when
    // it is mixed into a clause list.
    for mode in ["1,2", "u=r,2", "1,u=w"] {
        let ts = TestScenario::new(util_name!());
        ts.ucmd()
            .args(&["-m", mode, "fifo"])
            .fails_with_code(1)
            .stderr_contains("invalid mode");
        assert!(!ts.fixtures.plus("fifo").exists(), "{mode} made the FIFO");
    }
}

#[test]
fn test_comma_separated_symbolic_mode_is_accepted() {
    let ts = TestScenario::new(util_name!());
    ts.ucmd().args(&["-m", "u=rwx,g=rx,o=", "fifo"]).succeeds();
    // A FIFO is not a regular file, so check the path itself.
    assert!(ts.fixtures.plus("fifo").exists());
    assert_eq!(
        ts.fixtures.metadata("fifo").permissions().mode() & 0o777,
        0o750
    );
}

#[test]
fn test_create_one_fifo_with_non_file_permission_mode() {
    new_ucmd!()
        .arg("abcd")
        .arg("-m")
        .arg("1777")
        .fails()
        .stderr_is("mkfifo: mode must specify only file permission bits\n");
    new_ucmd!()
        .arg("abcd")
        .arg("-m")
        .arg("1999")
        .fails()
        .stderr_contains("invalid mode");
}

#[test]
fn test_create_multiple_fifos() {
    new_ucmd!()
        .arg("abcde")
        .arg("def")
        .arg("sed")
        .arg("dum")
        .succeeds();
}

#[test]
fn test_create_one_fifo_with_mode() {
    new_ucmd!().arg("abcde").arg("-m600").succeeds();
}

#[test]
fn test_create_one_fifo_already_exists() {
    new_ucmd!()
        .arg("abcdef")
        .arg("abcdef")
        .fails()
        .stderr_contains("mkfifo: cannot create fifo 'abcdef': File exists");
}

#[test]
fn test_create_fifo_with_mode_and_umask() {
    use uucore::fs::display_permissions;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let test_fifo_creation = |mode: &str, umask: u16, expected: &str| {
        scene
            .ucmd()
            .arg("-m")
            .arg(mode)
            .arg(format!("fifo_test_{mode}"))
            .umask(libc::mode_t::from(umask))
            .succeeds();

        let metadata = std::fs::metadata(at.subdir.join(format!("fifo_test_{mode}"))).unwrap();
        let permissions = display_permissions(&metadata, true);
        assert_eq!(permissions, expected.to_string());
    };

    test_fifo_creation("734", 0o077, "prwx-wxr--"); // spell-checker:disable-line
    test_fifo_creation("706", 0o777, "prwx---rw-"); // spell-checker:disable-line
    test_fifo_creation("a=rwx", 0o022, "prwxrwxrwx"); // spell-checker:disable-line
    test_fifo_creation("a=rx", 0o022, "pr-xr-xr-x"); // spell-checker:disable-line
    test_fifo_creation("a=r", 0o022, "pr--r--r--"); // spell-checker:disable-line
    test_fifo_creation("=rwx", 0o022, "prwxr-xr-x"); // spell-checker:disable-line
    test_fifo_creation("u+w", 0o022, "prw-rw-rw-"); // spell-checker:disable-line
    test_fifo_creation("u-w", 0o022, "pr--rw-rw-"); // spell-checker:disable-line
    test_fifo_creation("u+x", 0o022, "prwxrw-rw-"); // spell-checker:disable-line
    test_fifo_creation("u-r,g-w,o+x", 0o022, "p-w-r--rwx"); // spell-checker:disable-line
    test_fifo_creation("a=rwx,o-w", 0o022, "prwxrwxr-x"); // spell-checker:disable-line
    test_fifo_creation("=rwx,o-w", 0o022, "prwxr-xr-x"); // spell-checker:disable-line
    test_fifo_creation("ug+rw,o+r", 0o022, "prw-rw-rw-"); // spell-checker:disable-line
    test_fifo_creation("u=rwx,g=rx,o=", 0o022, "prwxr-x---"); // spell-checker:disable-line
    // A negative numeric mode removes bits from the default 0666:
    // -066 clears 066, leaving 0600.
    test_fifo_creation("-066", 0o022, "prw-------"); // spell-checker:disable-line
}

#[test]
fn test_create_fifo_with_umask() {
    use uucore::fs::display_permissions;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let test_fifo_creation = |umask: u16, expected: &str| {
        scene
            .ucmd()
            .arg("fifo_test")
            .umask(libc::mode_t::from(umask))
            .succeeds();

        let metadata = std::fs::metadata(at.subdir.join("fifo_test")).unwrap();
        let permissions = display_permissions(&metadata, true);
        assert_eq!(permissions, expected.to_string());
        at.remove("fifo_test");
    };

    test_fifo_creation(0o022, "prw-r--r--"); // spell-checker:disable-line
    test_fifo_creation(0o777, "p---------"); // spell-checker:disable-line
}

#[test]
fn test_create_fifo_permission_denied() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let no_exec_dir = "owner_no_exec_dir";
    let named_pipe = "owner_no_exec_dir/mkfifo_err";

    at.mkdir(no_exec_dir);
    at.set_mode(no_exec_dir, 0o644);

    // The parent directory has no execute bit, so the kernel refuses to add
    // an entry to it (EACCES). mkfifo should surface that reason instead of
    // the old hardcoded "File exists".
    let err_msg = format!("mkfifo: cannot create fifo '{named_pipe}': Permission denied\n");

    scene
        .ucmd()
        .arg(named_pipe)
        .arg("-m")
        .arg("666")
        .fails()
        .stderr_is(err_msg.as_str());
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mkfifo_selinux() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dest = "test_file";
    let args = [
        "-Z",
        "--context",
        "--context=unconfined_u:object_r:user_tmp_t:s0",
    ];
    for arg in args {
        ts.ucmd().arg(arg).arg(dest).succeeds();
        assert!(at.is_fifo("test_file"));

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
fn test_mkfifo_selinux_invalid() {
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
            .arg(dest)
            .fails()
            .stderr_contains("failed to");
        if at.file_exists(dest) {
            at.remove(dest);
        }
    }
}

// -Z looks the name up in the policy, which lists absolute names only: a relative
// name must get the same label as the absolute one.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mkfifo_selinux_default_context_relative_name() {
    use uucore::selinux::{
        get_selinux_security_context, is_selinux_enabled, set_selinux_security_context,
    };
    use uutests::util::AtPath;

    if !is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return;
    }
    // The policy has no default under /tmp, so both names would inherit there;
    // target/tmp is usually under $HOME, which has one.
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let at = AtPath::new(dir.path());
    let scene = TestScenario::new(util_name!());
    // A type the policy won't hand out here, so a missed lookup shows as inheritance.
    at.mkdir("parent");
    let ctx = String::from("root:object_r:etc_t:s0");
    if set_selinux_security_context(&at.plus("parent"), Some(&ctx)).is_err() {
        println!("Skipping SELinux test: cannot set a context on the fixture");
        return;
    }
    let type_of = |p: &str| {
        let ctx = get_selinux_security_context(&at.plus(p), false).unwrap();
        ctx.split(':').nth(2).unwrap().to_owned()
    };

    scene
        .ucmd()
        .args(&["-Z", &at.plus_as_string("parent/absolute")])
        .succeeds();
    let expected = type_of("parent/absolute");
    if expected == "etc_t" {
        println!("Skipping SELinux test: the policy has no default for {dir:?}");
        return;
    }
    scene
        .ucmd()
        .current_dir(dir.path())
        .args(&["-Z", "parent/relative"])
        .succeeds();
    assert_eq!(type_of("parent/relative"), expected);
}

#[test]
fn test_mkfifo_permission_unchanged_when_failed() {
    use uucore::fs::display_permissions;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_name = "test_file";
    at.write(file_name, "content");
    at.set_mode(file_name, 0o600);

    let err_msg = format!("mkfifo: cannot create fifo '{file_name}': File exists\n");

    scene
        .ucmd()
        .arg(file_name)
        .arg("-m")
        .arg("666")
        .fails()
        .stderr_is(err_msg.as_str());
    let metadata = std::fs::metadata(at.subdir.join(file_name)).unwrap();
    let permissions = display_permissions(&metadata, true);
    let expected = "-rw-------";
    assert_eq!(permissions, expected.to_string());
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
            .args(&["-m", "+rw?", "some_pipe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid mode"), "{stderr}");
        // The caret lands on `?`: three columns of `-m ` and four of mode.
        assert_eq!(result.caret_column(), Some(7), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        // The test harness pipes stderr, so the report must not appear.
        let result = new_ucmd!()
            .args(&["-m", "+rw?", "some_pipe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.starts_with("mkfifo: "), "{stderr}");
        assert!(!stderr.contains(":1:"), "{stderr}");
    }
}

#[cfg(unix)]
#[test]
fn test_repeated_options() {
    use uucore::fs::display_permissions;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // GNU accepts -m more than once; the last mode wins and an earlier
    // invalid mode is not parsed.
    scene
        .ucmd()
        .args(&["-m", "bogus", "-m", "644", "-m", "600", "fifo1"])
        .succeeds();
    assert!(at.is_fifo("fifo1"));
    let permissions = display_permissions(&at.metadata("fifo1"), true);
    assert_eq!(permissions, "prw-------");

    // Repeated -Z and --context are accepted too.
    scene
        .ucmd()
        .args(&["-Z", "-Z", "--context", "--context", "fifo2"])
        .succeeds();
    assert!(at.is_fifo("fifo2"));
}
