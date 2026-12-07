// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore winsize Openpty openpty xpixel ypixel ptyprocess

#[cfg(unix)]
use std::thread::sleep;
use uutests::new_ucmd;
#[cfg(unix)]
use uutests::{
    util::{TerminalSimulation, TestScenario},
    util_name,
};

// General observation: nohup.out will not be created in tests run by cargo test
// because stdin/stdout is not attached to a TTY.
// All that can be tested is the side-effects.

#[test]
fn test_nohup_exit_codes() {
    // No args: 125 default, 127 with POSIXLY_CORRECT
    new_ucmd!().fails_with_code(125);
    new_ucmd!().env("POSIXLY_CORRECT", "1").fails_with_code(127);

    // Invalid arg: 125 default, 127 with POSIXLY_CORRECT
    new_ucmd!().arg("--invalid").fails_with_code(125);
    new_ucmd!()
        .env("POSIXLY_CORRECT", "1")
        .arg("--invalid")
        .fails_with_code(127);
}

#[test]
#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_multiple_args_and_flags() {
    use uutests::at_and_ucmd;

    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.args(&["touch", "-t", "1006161200", "file1", "file2"])
        .succeeds();
    sleep(std::time::Duration::from_millis(10));

    assert!(at.file_exists("file1"));
    assert!(at.file_exists("file2"));
}

#[test]
#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_with_pseudo_terminal_emulation_on_stdin_stdout_stderr_get_replaced() {
    let ts = TestScenario::new(util_name!());
    let result = ts
        .ucmd()
        .terminal_simulation(true)
        .args(&["sh", "is_a_tty.sh"])
        .succeeds();

    assert_eq!(
        String::from_utf8_lossy(result.stderr()).trim(),
        "nohup: ignoring input and appending output to 'nohup.out'"
    );

    sleep(std::time::Duration::from_millis(10));

    // this proves that nohup was exchanging the stdio file descriptors
    assert_eq!(
        std::fs::read_to_string(ts.fixtures.plus_as_string("nohup.out")).unwrap(),
        "stdin is not a tty\nstdout is not a tty\nstderr is not a tty\n"
    );
}

// Note: Testing stdin preservation is complex because nohup's behavior depends on
// whether stdin is a TTY. When stdin is a TTY, nohup redirects it to /dev/null.
// When stdin is not a TTY (e.g., a pipe), nohup preserves it.
// This behavior is already tested indirectly through other tests.

// When stdin is a terminal, the replacement must be unreadable so that a
// command which mistakenly reads from it gets an error instead of a silent
// EOF (GNU opens /dev/null write-only). Since nohup execs the command, the
// exit status is the command's own.
#[test]
#[cfg(unix)]
fn test_nohup_replaced_stdin_is_not_readable() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    ts.ucmd()
        .terminal_simulation(true)
        .arg("tee")
        .fails_with_code(1)
        .stderr_contains("nohup: ignoring input and appending output to 'nohup.out'");

    sleep(std::time::Duration::from_millis(10));

    // cat's error message goes to stderr, which nohup redirected into nohup.out
    let content = at.read("nohup.out");
    assert!(
        content.contains("Bad file descriptor"),
        "expected a read error from cat in nohup.out, got: {content:?}"
    );
}

// Test that nohup creates nohup.out in current directory
#[test]
#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_creates_output_in_cwd() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    ts.ucmd()
        .terminal_simulation(true)
        .args(&["echo", "test output"])
        .succeeds()
        .stderr_contains("nohup: ignoring input and appending output to 'nohup.out'");

    sleep(std::time::Duration::from_millis(10));

    // Check that nohup.out was created in cwd
    assert!(at.file_exists("nohup.out"));
    let content = std::fs::read_to_string(at.plus_as_string("nohup.out")).unwrap();
    assert!(content.contains("test output"));
}

// Test that nohup appends to existing nohup.out
#[test]
#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_appends_to_existing_file() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create existing nohup.out with content
    at.write("nohup.out", "existing content\n");

    ts.ucmd()
        .terminal_simulation(true)
        .args(&["echo", "new output"])
        .succeeds();

    sleep(std::time::Duration::from_millis(10));

    // Check that new output was appended
    let content = std::fs::read_to_string(at.plus_as_string("nohup.out")).unwrap();
    assert!(content.contains("existing content"));
    assert!(content.contains("new output"));
}

// Test that nohup falls back to $HOME/nohup.out when cwd is not writable
// Skipped on macOS as the permissions test is unreliable
#[test]
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_fallback_to_home() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    // Skip test when running as root (permissions bypassed via CAP_DAC_OVERRIDE)
    // This is common in Docker/Podman containers but won't happen in CI
    if rustix::process::geteuid().is_root() {
        println!("Skipping test when running as root (file permissions bypassed)");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create a temporary HOME directory
    at.mkdir("home");
    let home_dir = at.plus_as_string("home");

    // Create a read-only directory as working directory
    at.mkdir("readonly_dir");
    let readonly_path = at.plus("readonly_dir");

    // Make readonly_dir actually read-only
    let mut perms = fs::metadata(&readonly_path).unwrap().permissions();
    perms.set_mode(0o555); // Changed from 0o444 to 0o555 (r-xr-xr-x)
    fs::set_permissions(&readonly_path, perms).unwrap();

    // Run nohup with the readonly directory as cwd and custom HOME
    let result = ts
        .ucmd()
        .env("HOME", &home_dir)
        .current_dir(&readonly_path)
        .terminal_simulation(true)
        .args(&["echo", "fallback test"])
        .run(); // Use run() instead of succeeds() since it might fail

    // Restore permissions for cleanup before any assertions
    let mut perms = fs::metadata(&readonly_path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&readonly_path, perms).unwrap();

    // Should mention HOME/nohup.out in stderr if it fell back
    let stderr_str = String::from_utf8_lossy(result.stderr());
    let home_nohup = format!("{home_dir}/nohup.out");

    // Check either stderr mentions the HOME path or the file was created in HOME
    sleep(std::time::Duration::from_millis(50));
    assert!(
        stderr_str.contains(&home_nohup) || std::path::Path::new(&home_nohup).exists(),
        "nohup should fall back to HOME when cwd is not writable. stderr: {stderr_str}"
    );
}

// Test that nohup exits with 127 when the command cannot be found
#[test]
fn test_nohup_command_not_found() {
    let command = "this-command-definitely-does-not-exist-anywhere";
    new_ucmd!()
        .arg(command)
        .fails_with_code(127)
        .no_stdout()
        .stderr_contains(format!("failed to run command '{command}'"));
}

#[test]
#[cfg(unix)]
fn test_nohup_command_with_non_utf8_args() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    new_ucmd!()
        .arg("echo")
        .arg(OsStr::from_bytes(b"a\xffb"))
        .succeeds()
        .stdout_only_bytes(b"a\xffb\n");
}

#[test]
#[cfg(unix)]
fn test_nohup_non_utf8_command_not_found() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    new_ucmd!()
        .arg(OsStr::from_bytes(b"no-such-command-\xff"))
        .fails_with_code(127)
        .no_stdout()
        .stderr_contains("failed to run command")
        .stderr_contains("no-such-command-\\xFF");
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_nohup_non_utf8_command_path() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    // The path of the command is not valid UTF-8 and must reach exec unchanged.
    let ts = TestScenario::new(util_name!());
    let dir = ts.fixtures.plus(OsStr::from_bytes(b"dir-\xff"));
    std::fs::create_dir(&dir).unwrap();
    let cmd = dir.join("coreutils");
    std::os::unix::fs::symlink(&ts.bin_path, &cmd).unwrap();
    ts.ucmd()
        .arg(&cmd)
        .args(&["nohup", "--version"])
        .succeeds()
        .stdout_only(format!("nohup {}\n", uucore::crate_version!()));
}

// Test stderr is redirected to stdout
#[test]
#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_stderr_to_stdout() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // Create a script that outputs to both stdout and stderr
    at.write(
        "both_streams.sh",
        "#!/bin/sh\necho 'stdout message'\necho 'stderr message' >&2",
    );
    at.set_mode("both_streams.sh", 0o755);

    ts.ucmd()
        .terminal_simulation(true)
        .args(&["sh", "both_streams.sh"])
        .succeeds();

    sleep(std::time::Duration::from_millis(10));

    // Both stdout and stderr should be in nohup.out
    let content = std::fs::read_to_string(at.plus_as_string("nohup.out")).unwrap();
    assert!(content.contains("stdout message"));
    assert!(content.contains("stderr message"));
}

// The command's own exit status passes through nohup untouched, since the
// command replaces nohup's process image via exec.
#[test]
#[cfg(any(
    target_vendor = "apple",
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_propagates_command_exit_code() {
    new_ucmd!().args(&["true"]).succeeds();
    new_ucmd!().args(&["sh", "-c", "exit 3"]).fails_with_code(3);
}

// A freshly created nohup.out must be readable only by its owner (0600),
// so other users on a shared host cannot read the detached job's logs.
#[test]
#[cfg(unix)]
fn test_nohup_new_output_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    ts.ucmd()
        .terminal_simulation(true)
        .args(&["echo", "secret output"])
        .succeeds();

    sleep(std::time::Duration::from_millis(10));

    let mode = at.metadata("nohup.out").permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "new nohup.out should have mode 0600, got {mode:o}"
    );
}

// If nohup.out already exists its permissions are left alone, and new
// output is still appended to it.
#[test]
#[cfg(unix)]
fn test_nohup_existing_output_file_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("nohup.out", "old content\n");
    at.set_mode("nohup.out", 0o644);

    ts.ucmd()
        .terminal_simulation(true)
        .args(&["echo", "new content"])
        .succeeds();

    sleep(std::time::Duration::from_millis(10));

    let mode = std::fs::metadata(at.plus("nohup.out"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o644,
        "existing nohup.out should keep mode 0644, got {mode:o}"
    );
    let content = std::fs::read_to_string(at.plus_as_string("nohup.out")).unwrap();
    assert!(content.contains("old content"));
    assert!(content.contains("new content"));
}

#[test]
fn test_nohup_help_and_version() {
    use regex::Regex;

    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("nohup COMMAND");
    new_ucmd!()
        .arg("--version")
        .succeeds()
        .stdout_matches(&Regex::new(r"^nohup \(uutils coreutils\) (\d+\.\d+\.\d+)\n$").unwrap());
}

// Test that nohup exits with 126 when the target exists but cannot be invoked
#[test]
#[cfg(unix)]
fn test_nohup_command_cannot_invoke() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch("not_executable");
    at.set_mode("not_executable", 0o644);
    let file_path = at.plus("not_executable");
    ts.ucmd()
        .arg(&file_path)
        .fails_with_code(126)
        .no_stdout()
        .stderr_contains("failed to run command");

    at.mkdir("a_dir");
    let dir_path = at.plus("a_dir");
    ts.ucmd()
        .arg(&dir_path)
        .fails_with_code(126)
        .no_stdout()
        .stderr_contains("failed to run command");
}

// When ./nohup.out cannot be opened and HOME is unset, nohup fails with
// OpenFailed: exit 125 by default, 127 with POSIXLY_CORRECT.
#[test]
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_cannot_open_output_file_without_home() {
    if rustix::process::geteuid().is_root() {
        println!("Skipping test when running as root (file permissions bypassed)");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("readonly_dir");
    let readonly_path = at.plus("readonly_dir");
    at.set_mode("readonly_dir", 0o555);

    // UCommand clears the environment by default, so HOME is unset here.
    let default_res = ts
        .ucmd()
        .current_dir(&readonly_path)
        .terminal_simulation(true)
        .args(&["echo", "never run"])
        .run();
    let posix_res = ts
        .ucmd()
        .env("POSIXLY_CORRECT", "1")
        .current_dir(&readonly_path)
        .terminal_simulation(true)
        .args(&["echo", "never run"])
        .run();

    // Restore permissions before asserting so cleanup always succeeds.
    at.set_mode("readonly_dir", 0o755);

    for (res, expected_code) in [(&default_res, 125), (&posix_res, 127)] {
        res.code_is(expected_code).no_stdout();
        let stderr = res.stderr_str();
        assert!(
            stderr.contains("nohup: failed to open 'nohup.out'"),
            "expected open failure message, got: {stderr:?}"
        );
        assert_eq!(
            stderr.matches("failed to open").count(),
            1,
            "without HOME, only nohup.out should be reported: {stderr:?}"
        );
    }
    assert!(!at.file_exists("readonly_dir/nohup.out"));
}

// Running with a simulated TTY and a command whose exec fails exercises the
// full Unix file descriptor replacement path while returning normally from
// exec (so post-exec error reporting goes into nohup.out and exit code is 126).
#[test]
#[cfg(unix)]
fn test_nohup_tty_setup_with_exec_failure() {
    use std::os::unix::fs::PermissionsExt;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch("not_executable");
    at.set_mode("not_executable", 0o644);
    let cmd_path = at.plus("not_executable");

    let res = ts
        .ucmd()
        .umask(0o022)
        .terminal_simulation(true)
        .arg(&cmd_path)
        .fails_with_code(126);

    res.no_stdout();
    assert_eq!(
        res.stderr_str().trim(),
        "nohup: ignoring input and appending output to 'nohup.out'"
    );

    assert!(at.file_exists("nohup.out"));
    let mode = at.metadata("nohup.out").permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "new nohup.out should have mode 0600, got {mode:o}"
    );
    let content = at.read("nohup.out");
    assert!(
        content.contains("nohup: failed to run command"),
        "expected exec failure in nohup.out, got: {content:?}"
    );
}

// Same as above for the $HOME/nohup.out fallback path when cwd is read-only.
#[test]
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn test_nohup_fallback_to_home_with_exec_failure() {
    use std::os::unix::fs::PermissionsExt;

    if rustix::process::geteuid().is_root() {
        println!("Skipping test when running as root (file permissions bypassed)");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("home");
    at.mkdir("readonly_dir");
    at.touch("not_executable");
    at.set_mode("not_executable", 0o644);
    let home_dir = at.plus_as_string("home");
    let readonly_path = at.plus("readonly_dir");
    let cmd_path = at.plus("not_executable");
    at.set_mode("readonly_dir", 0o555);

    let res = ts
        .ucmd()
        .umask(0o022)
        .env("HOME", &home_dir)
        .current_dir(&readonly_path)
        .terminal_simulation(true)
        .arg(&cmd_path)
        .run();

    at.set_mode("readonly_dir", 0o755);

    let home_nohup = format!("{home_dir}/nohup.out");
    res.code_is(126).no_stdout();
    assert_eq!(
        res.stderr_str().trim(),
        format!("nohup: ignoring input and appending output to '{home_nohup}'")
    );
    assert!(!at.file_exists("readonly_dir/nohup.out"));
    assert!(at.file_exists("home/nohup.out"));
    let mode = at.metadata("home/nohup.out").permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "fallback nohup.out should have mode 0600, got {mode:o}"
    );
    let content = at.read("home/nohup.out");
    assert!(
        content.contains("nohup: failed to run command"),
        "expected exec failure in fallback nohup.out, got: {content:?}"
    );
}

// When only stdin is a terminal, stdin is replaced with unreadable /dev/null
// while stdout and stderr stay untouched and no nohup.out is created.
#[test]
#[cfg(unix)]
fn test_nohup_only_stdin_is_tty() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    ts.ucmd()
        .terminal_sim_stdio(TerminalSimulation {
            stdin: true,
            ..Default::default()
        })
        .args(&["sh", "is_a_tty.sh"])
        .succeeds()
        .stdout_only("stdin is not a tty\nstdout is not a tty\nstderr is not a tty\n");
    assert!(!at.file_exists("nohup.out"));

    let tee_res = ts
        .ucmd()
        .terminal_sim_stdio(TerminalSimulation {
            stdin: true,
            ..Default::default()
        })
        .arg("tee")
        .fails_with_code(1);
    tee_res.no_stdout().stderr_contains("Bad file descriptor");
    assert!(
        !tee_res.stderr_str().contains("ignoring input"),
        "nohup should not announce output redirection when stdout is not a tty: {:?}",
        tee_res.stderr_str()
    );
    assert!(!at.file_exists("nohup.out"));
}

// When only stderr is a terminal (stdout is already redirected), stderr is
// redirected into stdout without creating nohup.out.
#[test]
#[cfg(unix)]
fn test_nohup_only_stderr_is_tty() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    ts.ucmd()
        .terminal_sim_stdio(TerminalSimulation {
            stderr: true,
            ..Default::default()
        })
        .args(&["sh", "-c", "echo out_msg; echo err_msg >&2"])
        .succeeds()
        .stdout_only("out_msg\nerr_msg\n");
    assert!(!at.file_exists("nohup.out"));
}

// When only stdout is a terminal, piped stdin is preserved, stdout goes to
// nohup.out, and piped stderr remains on stderr rather than going to nohup.out.
#[test]
#[cfg(unix)]
fn test_nohup_only_stdout_is_tty() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    ts.ucmd()
        .terminal_sim_stdio(TerminalSimulation {
            stdout: true,
            ..Default::default()
        })
        .pipe_in("from pipe\n")
        .args(&["sh", "-c", "cat; echo err_msg >&2"])
        .succeeds()
        .stderr_only("nohup: ignoring input and appending output to 'nohup.out'\nerr_msg\n");

    let content = at.read("nohup.out");
    assert_eq!(content, "from pipe\n");
}
