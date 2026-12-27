// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore dont SIGBREAK ptrace traceme TRACEME ctor

use rstest::rstest;
use std::time::Duration;
use uucore::display::Quotable;
use uutests::util::TestScenario;
use uutests::{at_and_ucmd, new_ucmd, util_name};

/// A scenario plus the path to the multicall test binary, used to run child
/// commands (`sleep`, `true`, ...) portably: it exists on every test platform,
/// unlike `sh`/`sleep` from `PATH`.
fn scenario_with_bin() -> (TestScenario, String) {
    let ts = TestScenario::new(util_name!());
    let bin = ts.bin_path.to_string_lossy().into_owned();
    (ts, bin)
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(125);
}

#[test]
fn test_subcommand_return_code() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd().args(&["1", &bin, "true"]).succeeds();

    ts.ucmd().args(&["1", &bin, "false"]).fails_with_code(1);
}

#[rstest]
#[case::alphabetic("xyz")]
#[case::single_quote("'1")]
fn test_invalid_time_interval(#[case] input: &str) {
    new_ucmd!()
        .args(&[input, "sleep", "0"])
        .fails_with_code(125)
        .usage_error(format!("invalid time interval {}", input.quote()));
}

#[test]
fn test_invalid_kill_after() {
    new_ucmd!()
        .args(&["-k", "xyz", "1", "sleep", "0"])
        .fails_with_code(125)
        .usage_error("invalid time interval 'xyz'");
}

#[test]
fn test_command_with_args() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["1700", &bin, "echo", "-n", "abcd"])
        .succeeds()
        .stdout_only("abcd");
}

#[test]
#[cfg(unix)]
fn test_command_with_non_utf8_args() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["1700", &bin, "echo"])
        .arg(OsStr::from_bytes(b"a\xffb"))
        .succeeds()
        .stdout_only_bytes(b"a\xffb\n");
}

#[test]
fn test_verbose() {
    let (ts, bin) = scenario_with_bin();
    for verbose_flag in ["-v", "--verbose"] {
        ts.ucmd()
            .args(&[verbose_flag, ".1", &bin, "sleep", "1"])
            .fails()
            .no_stdout()
            .stderr_contains("timeout: sending signal TERM to command");
        ts.ucmd()
            .args(&[verbose_flag, "-s0", "-k.1", ".1", &bin, "sleep", "1"])
            .fails()
            .no_stdout()
            .stderr_contains("timeout: sending signal 0 to command")
            .stderr_contains("timeout: sending signal KILL to command");
    }
}

#[test]
fn test_zero_timeout() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-v", "0", &bin, "sleep", ".1"])
        .succeeds()
        .no_output();
    ts.ucmd()
        .args(&["-v", "0", "-s0", "-k0", &bin, "sleep", ".1"])
        .succeeds()
        .no_output();
}

#[test]
fn test_command_empty_args() {
    new_ucmd!()
        .args(&["", ""])
        .fails()
        .stderr_contains("timeout: invalid time interval ''");
}

#[test]
fn test_foreground() {
    let (ts, bin) = scenario_with_bin();
    for arg in ["-f", "--foreground"] {
        ts.ucmd()
            .args(&[arg, ".1", &bin, "sleep", "10"])
            .fails_with_code(124)
            .no_output();
    }
}

#[test]
fn test_preserve_status() {
    let (ts, bin) = scenario_with_bin();
    for arg in ["-p", "--preserve-status"] {
        ts.ucmd()
            .args(&[arg, ".1", &bin, "sleep", "10"])
            // 128 + SIGTERM = 128 + 15
            .fails_with_code(128 + 15)
            .no_output();
    }
}

#[test]
fn test_kill_after_preserves_timeout_exit_without_preserve_status() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-k", "1", "1", &bin, "sleep", "10"])
        .fails_with_code(124)
        .no_output();
}

/// A timeout signal of KILL reports 128 + 9 rather than 124, with or
/// without `--kill-after`; other signals keep reporting 124.
#[test]
fn test_kill_signal_reports_signal_exit_code() {
    let (ts, bin) = scenario_with_bin();
    for args in [
        &["-s", "KILL", ".05"][..],
        &["--signal=9", ".05"],
        &["-s", "SIGKILL", "--kill-after=3", ".05"],
        // Only the child is signaled here, but the status is still 128+9.
        &["--foreground", "-s", "KILL", ".05"],
    ] {
        ts.ucmd()
            .args(args)
            .args(&[bin.as_str(), "sleep", "20"])
            .fails_with_code(128 + 9)
            .no_output();
    }
    ts.ucmd()
        .args(&["-s", "HUP", ".05", &bin, "sleep", "20"])
        .fails_with_code(124)
        .no_output();
}

/// When the child dumps core, timeout re-raises its signal without dumping
/// core itself.
// Linux only: on macOS the child would write a real core file into /cores.
#[test]
#[cfg(target_os = "linux")]
fn test_child_core_dump_not_repeated() {
    use std::os::unix::process::ExitStatusExt;
    let ts = TestScenario::new(util_name!());
    let script = r#"ulimit -c unlimited 2>/dev/null; exec "$0" timeout 5 sh -c 'kill -SEGV $$'"#;
    let status = std::process::Command::new("sh")
        .args(["-c", script])
        .arg(&ts.bin_path)
        .current_dir(ts.fixtures.as_string())
        .status()
        .unwrap();
    assert_eq!(status.signal(), Some(libc::SIGSEGV));
    assert!(!status.core_dumped());
}

#[test]
fn test_preserve_status_even_when_send_signal() {
    let (ts, bin) = scenario_with_bin();
    // When sending CONT signal, process doesn't get killed or stopped.
    // So, expected result is success and code 0.
    for cont_spelling in ["CONT", "cOnT", "SIGcont"] {
        ts.ucmd()
            .args(&[
                "-s",
                cont_spelling,
                "--preserve-status",
                ".1",
                &bin,
                "sleep",
                "1",
            ])
            .succeeds()
            .no_output();
    }
}

#[test]
fn test_dont_overflow() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["9223372036854775808d", &bin, "sleep", "0"])
        .succeeds()
        .no_output();
    ts.ucmd()
        .args(&["-k", "9223372036854775808d", "10", &bin, "sleep", "0"])
        .succeeds()
        .no_output();
}

#[test]
fn test_dont_underflow() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&[".0000000001", &bin, "sleep", "1"])
        .fails_with_code(124)
        .no_output();
    ts.ucmd()
        .args(&["1e-100", &bin, "sleep", "1"])
        .fails_with_code(124)
        .no_output();
    // Unlike GNU coreutils, we underflow to 1ns for very short timeouts.
    // https://debbugs.gnu.org/cgi/bugreport.cgi?bug=77535
    ts.ucmd()
        .args(&["1e-18172487393827593258", &bin, "sleep", "1"])
        .fails_with_code(124)
        .no_output();
}

#[test]
fn test_negative_interval() {
    new_ucmd!()
        .args(&["--", "-1", "sleep", "0"])
        .fails()
        .usage_error("invalid time interval '-1'");
}

#[test]
fn test_invalid_signal() {
    new_ucmd!()
        .args(&["-s", "invalid", "1", "sleep", "0"])
        .fails()
        .usage_error("'invalid': invalid signal");
}

#[test]
fn test_invalid_multi_byte_characters() {
    new_ucmd!()
        .args(&["10€", "sleep", "0"])
        .fails()
        .usage_error("invalid time interval '10€'");
}

/// Test that the long form of the `--kill-after` argument is recognized.
#[test]
fn test_kill_after_long() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["--kill-after=1", "1", &bin, "sleep", "0"])
        .succeeds()
        .no_output();
}

#[test]
#[cfg(unix)]
fn test_kill_subprocess() {
    new_ucmd!()
        .args(&[
            // Make sure the CI can spawn the subprocess.
            "1",
            "sh",
            "-c",
            "trap 'echo inside_trap' TERM; sleep 5",
        ])
        .fails_with_code(124)
        .stdout_contains("inside_trap");
}

#[test]
fn test_hex_timeout_ending_with_d() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["0x0.1d", &bin, "sleep", "10"])
        .timeout(Duration::from_secs(1))
        .fails_with_code(124)
        .no_output();
}

#[rstest]
#[cfg_attr(
    all(target_vendor = "apple", target_arch = "x86_64"),
    ignore = "wontfix: intermittent failure in obsolete macOS x86_64 (macOS bug)."
)]
#[cfg(unix)]
fn test_terminate_child_on_receiving_terminate(#[values("0", "10")] duration: &str) {
    let mut timeout_cmd = new_ucmd!()
        .args(&[
            duration,
            "sh",
            "-c",
            "trap 'echo child received TERM' TERM; sleep 5",
        ])
        .run_no_wait();
    timeout_cmd.delay(100);
    timeout_cmd.kill_with_custom_signal(nix::sys::signal::Signal::SIGTERM);
    timeout_cmd
        .make_assertion()
        .is_not_alive()
        .with_current_output()
        .code_is(143)
        .stdout_contains("child received TERM");
}

#[test]
fn test_command_not_found() {
    // Test exit code 127 when command doesn't exist
    new_ucmd!()
        .args(&["1", "/this/command/definitely/does/not/exist"])
        .fails_with_code(127);
}

#[test]
fn test_failed_to_run_command_no_os_error() {
    let ts = TestScenario::new(util_name!());
    let dir = ts.fixtures.plus("a-dir");

    ts.fixtures.mkdir("a-dir");
    ts.ucmd()
        .arg("5")
        .arg(&dir)
        .fails_with_code(126)
        .stderr_contains(format!("timeout: failed to run command {}", dir.quote()))
        .stderr_does_not_contain("(os error");
}

#[test]
#[cfg(unix)]
fn test_non_utf8_command_not_found() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let ts = TestScenario::new(util_name!());
    ts.ucmd()
        .arg("1")
        .arg(ts.fixtures.plus(OsStr::from_bytes(b"absent-\xff")))
        .fails_with_code(127)
        .no_stdout();
}

#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_non_utf8_command_path() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let ts = TestScenario::new(util_name!());
    let dir = ts.fixtures.plus(OsStr::from_bytes(b"dir-\xff"));
    std::fs::create_dir(&dir).unwrap();
    let cmd = dir.join("coreutils");
    std::os::unix::fs::symlink(&ts.bin_path, &cmd).unwrap();
    ts.ucmd()
        .arg("10")
        .arg(&cmd)
        .args(&["echo", "ran"])
        .succeeds()
        .stdout_only("ran\n");
}

#[test]
fn test_command_cannot_invoke() {
    // Test exit code 126 when command exists but cannot be invoked
    // Try to execute a directory (should give permission denied or similar)
    new_ucmd!().args(&["1", "/"]).fails_with_code(126);
}

#[test]
#[cfg(unix)]
fn test_sigchld_ignored_by_parent() {
    let ts = TestScenario::new(util_name!());
    let bin_path = ts.bin_path.to_string_lossy();
    ts.ucmd()
        .args(&[
            "10",
            "sh",
            "-c",
            &format!("trap '' CHLD; exec {bin_path} timeout 1 true"),
        ])
        .succeeds();
}

#[test]
#[cfg(unix)]
fn test_timeout_signal_ignored_by_parent() {
    for (sig, opt) in [("TERM", ""), ("INT", "-s INT")] {
        let (ts, bin) = scenario_with_bin();
        let start = std::time::Instant::now();
        ts.cmd("sh")
            .args(&[
                "-c",
                &format!("trap '' {sig}; exec {bin} timeout {opt} 1 {bin} sleep 10"),
            ])
            .fails_with_code(124);
        assert!(start.elapsed() < Duration::from_secs(5), "{sig}");
    }
}

#[test]
#[cfg(unix)]
fn test_with_background_child() {
    new_ucmd!()
        .args(&[".5", "sh", "-c", "sleep .1 & sleep 2"])
        .fails_with_code(124)
        .no_stdout();
}

#[rstest]
#[cfg(unix)]
fn test_forward_sigint_to_child(#[values("0", "10")] duration: &str) {
    let mut cmd = new_ucmd!()
        .args(&[
            duration,
            "sh",
            "-c",
            "trap 'echo got_int; exit 42' INT; sleep 5",
        ])
        .run_no_wait();
    #[cfg(target_vendor = "apple")]
    cmd.delay(1000);
    #[cfg(not(target_vendor = "apple"))]
    cmd.delay(100);
    cmd.kill_with_custom_signal(nix::sys::signal::Signal::SIGINT);
    cmd.make_assertion()
        .is_not_alive()
        .with_current_output()
        .stdout_contains("got_int");
}

#[rstest]
#[cfg(unix)]
fn test_zero_kill_after_does_not_escalate_on_sigint(#[values("0", "10")] duration: &str) {
    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;
    use std::time::Instant;

    let ts = TestScenario::new(util_name!());
    let mut cmd = ts
        .ucmd()
        .args(&[
            "--foreground",
            "--preserve-status",
            "--kill-after=0",
            duration,
            "sh",
            "-c",
            "trap ': > interrupted' INT; : > ready; while [ ! -f finish ]; do sleep .01; done; exit 42",
        ])
        .timeout(Duration::from_secs(10))
        .run_no_wait();

    // Each wait exits as soon as its marker file appears; the 10s budget is only
    // a hang ceiling for a starved child on loaded CI, not a behavioral deadline.
    for marker in ["ready", "interrupted"] {
        let start = Instant::now();
        while !ts.fixtures.file_exists(marker) && start.elapsed() < Duration::from_secs(10) {
            cmd.delay(10);
        }
        if !ts.fixtures.file_exists(marker) {
            ts.fixtures.touch("finish");
            cmd.wait().unwrap();
            panic!("child did not create {marker}");
        }
        kill(Pid::from_raw(cmd.id() as i32), Signal::SIGINT).unwrap();
    }

    // The guarantee under test: with --kill-after=0 the SIGINTs must not escalate
    // to SIGKILL. Assert the child stays alive across a short window instead of
    // guessing a fixed delay; escalation would kill it well within this span.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        if !cmd.is_alive() {
            cmd.wait().unwrap();
            panic!("child exited before `finish`: --kill-after=0 escalated to SIGKILL");
        }
        cmd.delay(20);
    }

    ts.fixtures.touch("finish");
    cmd.wait().unwrap().code_is(42).no_output();
}

#[test]
fn test_foreground_signal0_kill_after() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["--foreground", "-s0", "-k.1", ".1", &bin, "sleep", "10"])
        .fails_with_code(137);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_realtime_signal_names() {
    // timeout should accept RTMIN and RTMAX as valid signal names
    new_ucmd!()
        .args(&["-v", "-s", "RTMAX", ".1", "sleep", "1"])
        .fails()
        .stderr_contains("sending signal RTMAX to command");
    new_ucmd!()
        .args(&["-v", "-s", "RTMIN", ".1", "sleep", "1"])
        .fails()
        .stderr_contains("sending signal RTMIN to command");
    new_ucmd!()
        .args(&["-v", "-s", "SIGRTMAX", ".1", "sleep", "1"])
        .fails()
        .stderr_contains("sending signal RTMAX to command");
}

#[cfg(target_os = "linux")]
mod ptrace_tests {
    use super::*;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use uucore::signals::install_signal_handler;

    const CHILD_ENV: &str = "UUTILS_TEST_TIMEOUT_PTRACE_TRACEME";
    static SIGNAL_HANDLED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(_: libc::c_int) {
        SIGNAL_HANDLED.store(true, SeqCst);
    }

    #[allow(clippy::unnecessary_cast)]
    fn traceme() -> libc::c_long {
        let (pid, null): (libc::pid_t, _) = (0, null_mut::<libc::c_void>());
        // SAFETY: requests parent (`timeout`) to trace this single-threaded child.
        unsafe { libc::ptrace(libc::PTRACE_TRACEME as _, pid, null, null) }
    }

    #[ctor::ctor(unsafe)]
    fn child_helper() {
        let Ok(mode) = std::env::var(CHILD_ENV) else {
            return;
        };
        if traceme() == -1 {
            let err = std::io::Error::last_os_error().raw_os_error();
            let denied = matches!(err, Some(libc::EPERM | libc::ENOSYS));
            unsafe { libc::_exit(if denied { 77 } else { 78 }) };
        }

        let code = match mode.as_str() {
            "signal" => {
                // Stop #1 (SIGCONT) verifies detach; Stop #2 (SIGUSR1) verifies signal delivery.
                let ok = unsafe { libc::raise(libc::SIGCONT) } == 0
                    && traceme() == 0
                    && install_signal_handler(libc::SIGUSR1, on_signal).is_ok()
                    && unsafe { libc::raise(libc::SIGUSR1) } == 0
                    && SIGNAL_HANDLED.load(SeqCst);
                if ok { 42 } else { 79 }
            }
            "pause" => {
                unsafe { libc::pause() };
                82
            }
            "loop_ignore_term" => {
                unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) };
                loop {
                    unsafe { libc::raise(libc::SIGCONT) };
                    let _ = traceme();
                }
            }
            "loop_handle_term" if install_signal_handler(libc::SIGTERM, on_signal).is_ok() => {
                while !SIGNAL_HANDLED.load(SeqCst) {
                    unsafe { libc::raise(libc::SIGCONT) };
                    if !SIGNAL_HANDLED.load(SeqCst) {
                        let _ = traceme();
                    }
                }
                // Sleep in `--kill-after` grace period; a leaked SIGALRM would SIGKILL early.
                std::thread::sleep(Duration::from_millis(100));
                42
            }
            _ => 83,
        };
        unsafe { libc::_exit(code) };
    }

    #[rstest]
    #[case::detach_and_signal("signal", &["3"], 42, 1)]
    #[case::timeout_preserve_status("pause", &["-p", ".1"], 128 + libc::SIGTERM, 1)]
    #[case::repeated_stops_kill_after("loop_ignore_term", &["-k", ".2", ".1"], 128 + libc::SIGKILL, 1)]
    #[case::kill_after_grace_period("loop_handle_term", &["-p", "-k", "3", ".05"], 42, 8)]
    fn test_ptrace_traceme(
        #[case] mode: &str,
        #[case] args: &[&str],
        #[case] expected_code: i32,
        #[case] runs: usize,
    ) {
        let exe = std::env::current_exe().unwrap();
        let ts = TestScenario::new(util_name!());
        for _ in 0..runs {
            let res = ts
                .ucmd()
                .env(CHILD_ENV, mode)
                .timeout(Duration::from_secs(10))
                .args(args)
                .arg(&exe)
                .run();
            if res.code() == 77 {
                return; // ptrace unavailable (e.g., restricted container)
            }
            res.code_is(expected_code).no_output();
        }
    }
}

/// The whole process tree must be timed out in non-foreground mode, not just
/// the direct child: a grandchild sequencer (an inner `cmd.exe`) would
/// otherwise survive the timeout and create the marker file.
#[test]
#[cfg(windows)]
fn test_windows_kills_process_tree() {
    let (ts, bin) = scenario_with_bin();
    let at = &ts.fixtures;
    at.write(
        "tree_grandchild.bat",
        &format!("@echo off\r\n\"{bin}\" sleep 1\r\n\"{bin}\" touch tree_marker\r\n"),
    );
    // Outer cmd is timeout's direct child; inner cmd (running the batch file)
    // is the grandchild doing the work.
    ts.ucmd()
        .args(&[".3", "cmd", "/c", "cmd", "/c", "tree_grandchild.bat"])
        .fails_with_code(124);
    // Give a surviving grandchild ample time to reach the `touch`.
    std::thread::sleep(Duration::from_millis(2500));
    assert!(
        !at.file_exists("tree_marker"),
        "grandchild survived the process-tree kill"
    );
}

/// `-s INT` is delivered as a `CTRL_BREAK` to the child's group (or termination
/// without a console); either way the child dies and timeout reports 124.
#[test]
#[cfg(windows)]
fn test_windows_int_signal_kills_child() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-v", "-s", "INT", ".1", &bin, "sleep", "10"])
        .fails_with_code(124)
        .stderr_contains("sending signal INT to command");
}

#[test]
#[cfg(windows)]
fn test_windows_kill_after() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-s0", "-k", ".2", ".2", &bin, "sleep", "10"])
        .fails_with_code(137);
}

/// Terminations use exit code 128 + N, so `--preserve-status` reports the
/// same codes as on unix.
#[test]
#[cfg(windows)]
fn test_windows_preserve_status_signal_codes() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-p", "-s", "KILL", ".1", &bin, "sleep", "10"])
        .fails_with_code(128 + 9);
    ts.ucmd()
        .args(&["-p", "-s", "HUP", ".1", &bin, "sleep", "10"])
        .fails_with_code(128 + 1);
}

/// POSIX signal names/numbers are accepted; names unix would reject (the
/// CRT-only SIGBREAK) are rejected here too.
#[test]
#[cfg(windows)]
fn test_windows_signal_name_parsing() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-s", "SIGBREAK", "1", &bin, "true"])
        .fails_with_code(125)
        .usage_error("'SIGBREAK': invalid signal");
    ts.ucmd()
        .args(&["-s", "USR1", "1", &bin, "true"])
        .succeeds();
    ts.ucmd().args(&["-s", "9", "1", &bin, "true"]).succeeds();
}

/// A file that exists but is not executable yields 126, like unix.
#[test]
#[cfg(windows)]
fn test_windows_command_cannot_invoke() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("not_executable.txt");
    // The explicit path is needed: a bare filename is searched in PATH (not
    // the current directory) and would fail with 127 instead.
    ts.ucmd()
        .args(&["1", ".\\not_executable.txt"])
        .fails_with_code(126);
}

#[test]
fn test_quiet_hides_command_failures() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("not-executable");
    for quiet in ["-q", "--quiet"] {
        new_ucmd!()
            .args(&[quiet, "10", "./no-such-command"])
            .fails_with_code(127)
            .no_output();
    }
    ucmd.args(&["-q", "10", "./not-executable"])
        .fails_with_code(126)
        .no_output();
}

#[test]
fn test_quiet_still_reports_invalid_arguments() {
    for args in [
        &["-q", "invalid", "true"][..],
        &["-q", "-s", "invalid", "1", "true"],
    ] {
        new_ucmd!()
            .args(args)
            .fails_with_code(125)
            .stderr_contains("invalid");
    }
}

#[rstest::rstest]
#[case::quiet(&["-q", "--quiet"])]
#[case::verbose(&["-v", "--verbose"])]
#[case::foreground(&["-f", "--foreground"])]
#[case::kill_after(&["-k", "3", "-k", "4"])]
fn test_repeated_option(#[case] options: &[&str]) {
    new_ucmd!()
        .args(options)
        .args(&["10", "true"])
        .succeeds()
        .no_output();
}

#[test]
fn test_last_of_quiet_and_verbose_wins() {
    let (ts, bin) = scenario_with_bin();
    ts.ucmd()
        .args(&["-v", "-q", "0.1", &bin, "sleep", "10"])
        .fails_with_code(124)
        .no_output();
    ts.ucmd()
        .args(&["-q", "-v", "0.1", &bin, "sleep", "10"])
        .fails_with_code(124)
        .stderr_only(format!(
            "timeout: sending signal TERM to command {}\n",
            bin.quote()
        ));
}
