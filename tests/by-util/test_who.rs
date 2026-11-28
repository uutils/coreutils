// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (flags) runlevel mesg

#![cfg(any(
    target_vendor = "apple",
    target_os = "cygwin",
    target_os = "freebsd",
    target_os = "linux",
    target_os = "netbsd",
))]

use uutests::new_ucmd;
use uutests::unwrap_or_return;
use uutests::util::{TestScenario, expected_result, gnu_cmd_result};
use uutests::util_name;

#[cfg(all(
    target_os = "linux",
    any(
        target_env = "gnu",
        all(target_env = "musl", target_feature = "crt-static")
    ),
    feature = "test_logind"
))]
mod logind {
    use std::collections::HashMap;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use uutests::util::TestScenario;

    mod support {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/uucore/tests/support/utmpx.rs"
        ));
    }

    fn systemd(command: &str, args: &[&str]) -> String {
        let output = Command::new(command)
            .args(args)
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    struct Session {
        child: Child,
        unit: String,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            let _ = Command::new("systemctl")
                .args(["stop", &self.unit])
                .output();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    #[ignore = "requires systemd, PAM, and permission to create a system service; see DEVELOPMENT.md"]
    #[uutests::wasi_ignore(NoSubprocessSpawning)]
    fn sessions_match_loginctl() {
        use uucore::utmpx::time::{UtcOffset, macros::format_description};

        // The caller supplies an empty utmp in a private mount namespace.
        assert!(
            std::fs::metadata(uucore::utmpx::DEFAULT_FILE)
                .map_or(true, |m| m.is_file() && m.len() == 0)
        );
        let unit = format!("uutils-logind-test-{}", std::process::id());
        let user = format!("User={}", rustix::process::getuid().as_raw());
        let child = Command::new("systemd-run")
            .args([
                "--quiet",
                "--collect",
                "--pty",
                "--unit",
                &unit,
                "--property",
                &user,
                "--property=PAMName=login",
                "/bin/sleep",
                "60",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let _session = Session {
            child,
            unit: unit.clone(),
        };
        let started = Instant::now();
        let properties = loop {
            let leader = systemd(
                "systemctl",
                &["show", &unit, "--property=MainPID", "--value"],
            );
            let sessions = systemd("loginctl", &["list-sessions", "--no-legend", "--no-pager"]);
            let found = sessions
                .lines()
                .filter_map(|line| line.split_whitespace().next())
                .find_map(|id| {
                    let properties = systemd(
                        "loginctl",
                        &[
                            "show-session",
                            id,
                            "--property=Name",
                            "--property=TTY",
                            "--property=Timestamp",
                            "--property=Leader",
                        ],
                    );
                    let properties: HashMap<_, _> = properties
                        .lines()
                        .filter_map(|line| line.split_once('='))
                        .map(|(k, v)| (k.to_owned(), v.to_owned()))
                        .collect();
                    (properties
                        .get("Leader")
                        .is_some_and(|pid| pid == leader.trim())
                        && properties.get("TTY").is_some_and(|tty| !tty.is_empty()))
                    .then_some(properties)
                });
            if let Some(properties) = found {
                break properties;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "systemd-run did not create a TTY session"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let name = &properties["Name"];
        let tty = &properties["TTY"];
        let pid: u32 = properties["Leader"].parse().unwrap();
        let records = uucore::systemd_logind::read_login_records().unwrap();
        let record = records.iter().find(|r| r.raw_device == *tty).unwrap();
        assert_eq!(&record.user, name);
        let version = systemd("systemctl", &["--version"]);
        let version: u32 = version.split_whitespace().nth(1).unwrap().parse().unwrap();
        // The D-Bus properties also exist on logind versions older than 254.
        let has_metadata = cfg!(target_env = "musl") || version >= 254;
        assert_eq!(record.try_login_time_offset().is_some(), has_metadata);
        assert_eq!(record.pid, if has_metadata { pid } else { 0 });
        let displayed = if let Some(timestamp) = record.try_login_time_offset() {
            let timestamp = timestamp.to_offset(UtcOffset::UTC);
            let expected = timestamp
                .format(format_description!(
                    "[year]-[month]-[day] [hour]:[minute]:[second]"
                ))
                .unwrap();
            assert!(properties["Timestamp"].contains(&expected));
            timestamp
                .format(format_description!(
                    "[month repr:short] [day padding:space] [hour]:[minute]"
                ))
                .unwrap()
        } else {
            "?".to_owned()
        };
        let displayed_pid = if has_metadata {
            properties["Leader"].as_str()
        } else {
            "?"
        };
        let ts = TestScenario::new("who");
        let who = ts
            .ucmd()
            .arg("-u")
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .succeeds()
            .stdout_move_str();
        let row = who
            .lines()
            .find(|row| row.split_whitespace().nth(1) == Some(tty.as_str()))
            .unwrap();
        assert_eq!(row.split_whitespace().next(), Some(name.as_str()));
        assert!(row.contains(&displayed));
        assert!(row.split_whitespace().any(|field| field == displayed_pid));
        ts.ccmd("pinky")
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .succeeds()
            .stdout_contains(tty)
            .stdout_contains(&displayed);
        let names = ts.ccmd("users").succeeds().stdout_move_str();
        assert!(names.split_whitespace().any(|user| user == name));
        let users = records.iter().filter(|r| r.is_user_process()).count();
        ts.ucmd()
            .arg("-q")
            .env("LC_ALL", "C")
            .succeeds()
            .stdout_contains(format!("={users}"));
        ts.ccmd("uptime")
            .env("LC_ALL", "C")
            .succeeds()
            .stdout_contains(format!("{users} user"));

        check_utmp_handling(&ts, name, users);
    }

    fn check_utmp_handling(ts: &TestScenario, name: &str, users: usize) {
        let traditional = support::utmpx_record("traditional");
        let custom = ts.fixtures.plus("custom-utmp");
        std::fs::write(&custom, &traditional).unwrap();
        let expected_custom = if cfg!(target_env = "musl") {
            "\n# users=0\n"
        } else {
            "traditional\n# user=1\n"
        };
        ts.ucmd()
            .arg("-q")
            .arg(&custom)
            .env("LC_ALL", "C")
            .succeeds()
            .stdout_is(expected_custom);
        std::fs::write(&custom, []).unwrap();
        ts.ucmd()
            .arg("-q")
            .arg(&custom)
            .env("LC_ALL", "C")
            .succeeds()
            .stdout_is("\n# users=0\n");

        // This file is bound inside the private test service's namespace.
        std::fs::write(uucore::utmpx::DEFAULT_FILE, &traditional).unwrap();
        #[cfg(target_env = "gnu")]
        {
            let _ = (name, users);
            ts.ucmd()
                .arg("-q")
                .env("LC_ALL", "C")
                .succeeds()
                .stdout_is("traditional\n# user=1\n");
            ts.ccmd("users").succeeds().stdout_is("traditional\n");
        }
        #[cfg(target_env = "musl")]
        {
            ts.ucmd()
                .arg("-q")
                .env("LC_ALL", "C")
                .succeeds()
                .stdout_contains(format!("={users}"));
            let names = ts.ccmd("users").succeeds().stdout_move_str();
            assert!(names.split_whitespace().any(|user| user == name));
            assert!(!names.split_whitespace().any(|user| user == "traditional"));
        }
        std::fs::write(uucore::utmpx::DEFAULT_FILE, []).unwrap();

        #[cfg(target_env = "gnu")]
        {
            // A failed runtime load must quietly return to the traditional reader.
            let invalid_library = tempfile::tempdir().unwrap();
            std::fs::write(invalid_library.path().join("libsystemd.so.0"), b"invalid").unwrap();
            ts.ucmd()
                .arg("-q")
                .env("LC_ALL", "C")
                .env("LD_LIBRARY_PATH", invalid_library.path())
                .succeeds()
                .stdout_is("\n# users=0\n")
                .no_stderr();
        }
    }
}

#[cfg(all(
    target_os = "linux",
    target_env = "musl",
    target_feature = "crt-static"
))]
#[test]
fn unavailable_bus_leaves_the_login_list_empty() {
    let ts = TestScenario::new(util_name!());
    let missing_bus = format!("unix:path={}", ts.fixtures.plus("missing-bus").display());
    ts.ucmd()
        .arg("-q")
        .env("LC_ALL", "C")
        .env("DBUS_SYSTEM_BUS_ADDRESS", missing_bus)
        .succeeds()
        .stdout_is("\n# users=0\n")
        .no_stderr();
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_count() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-q", "--count", "--c"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
#[cfg_attr(
    all(target_arch = "aarch64", target_os = "linux"),
    ignore = "Issue #7174 - Test not supported on ARM64 Linux"
)]
fn test_boot() {
    // Without a utmp file, GNU guesses the boot time from other files; we print nothing.
    #[cfg(target_os = "linux")]
    if !std::path::Path::new("/var/run/utmp").exists() {
        return;
    }
    let ts = TestScenario::new(util_name!());
    for opt in ["-b", "--boot", "--b"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_heading() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-H", "--heading", "--head"] {
        // allow whitespace variation
        // * minor whitespace differences occur between platform built-in outputs;
        //   specifically number of TABs between "TIME" and "COMMENT" may be variant
        let actual = ts.ucmd().arg(opt).succeeds().stdout_move_str();
        let expect = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        println!("actual: {actual:?}");
        println!("expect: {expect:?}");
        let v_actual: Vec<&str> = actual.split_whitespace().collect();
        let v_expect: Vec<&str> = expect.split_whitespace().collect();
        assert_eq!(v_actual, v_expect);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_short() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-s", "--short", "--s"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
fn test_login() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-l", "--login", "--log"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
fn test_m() {
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &["-m"])).stdout_move_str();
    ts.ucmd().arg("-m").succeeds().stdout_is(expected_stdout);
}

#[cfg(unix)]
#[test]
fn test_process() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-p", "--process", "--p"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
fn test_runlevel() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-r", "--runlevel", "--r"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);

        #[cfg(not(target_os = "linux"))]
        ts.ucmd().arg(opt).succeeds().no_output();
    }
}

#[cfg(unix)]
#[test]
fn test_time() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-t", "--time", "--t"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_mesg() {
    // -T, -w, --mesg
    //     add user's message status as +, - or ?
    // --message
    //     same as -T
    // --writable
    //     same as -T
    let ts = TestScenario::new(util_name!());
    for opt in [
        "-T",
        "-w",
        "--mesg",
        "--m",
        "--message",
        "--writable",
        "--w",
    ] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
fn test_arg1_arg2() {
    let args = ["am", "i"];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
}

#[test]
fn test_too_many_args() {
    const EXPECTED: &str =
        "error: unexpected value 'u' for '[FILE]...' found; no more were expected";

    let args = ["am", "i", "u"];
    new_ucmd!().args(&args).fails().stderr_contains(EXPECTED);
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_users() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-u", "--users", "--us"] {
        let actual = ts.ucmd().arg(opt).succeeds().stdout_move_str();
        let expect = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        println!("actual: {actual:?}");
        println!("expect: {expect:?}");

        let mut v_actual: Vec<&str> = actual.split_whitespace().collect();
        let mut v_expect: Vec<&str> = expect.split_whitespace().collect();

        // TODO: `--users` sometimes differs from GNU's output on macOS (race condition?)
        // actual: "runner   console      Jun 23 06:37 00:34         196\n"
        // expect: "runner   console      Jun 23 06:37  old          196\n"
        if cfg!(target_vendor = "apple") {
            v_actual.remove(5);
            v_expect.remove(5);
        }

        assert_eq!(v_actual, v_expect);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_lookup() {
    let opt = "--lookup";
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
    ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
}

#[cfg(unix)]
#[test]
fn test_dead() {
    let ts = TestScenario::new(util_name!());
    for opt in ["-d", "--dead", "--de"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_all_separately() {
    if cfg!(target_vendor = "apple") {
        // TODO: fix `-u`, see: test_users
        return;
    }

    // -a, --all         same as -b -d --login -p -r -t -T -u
    let args = ["-b", "-d", "--login", "-p", "-r", "-t", "-T", "-u"];
    let ts = TestScenario::new(util_name!());
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &args)).stdout_move_str();
    ts.ucmd().args(&args).succeeds().stdout_is(expected_stdout);
    let expected_stdout = unwrap_or_return!(expected_result(&ts, &["--all"])).stdout_move_str();
    ts.ucmd().arg("--all").succeeds().stdout_is(expected_stdout);
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_all() {
    if cfg!(target_vendor = "apple") {
        // TODO: fix `-u`, see: test_users
        return;
    }

    let ts = TestScenario::new(util_name!());
    for opt in ["-a", "--all", "--a"] {
        let expected_stdout = unwrap_or_return!(expected_result(&ts, &[opt])).stdout_move_str();
        ts.ucmd().arg(opt).succeeds().stdout_is(expected_stdout);
    }
}

#[cfg(unix)]
#[test]
#[ignore = "issue #3219"]
fn test_locale() {
    let ts = TestScenario::new(util_name!());

    let expected_stdout =
        unwrap_or_return!(gnu_cmd_result(&ts, &[], &[("LC_ALL", "C")])).stdout_move_str();
    ts.ucmd()
        .env("LC_ALL", "C")
        .succeeds()
        .stdout_is(&expected_stdout);

    let expected_stdout =
        unwrap_or_return!(gnu_cmd_result(&ts, &[], &[("LC_ALL", "en_US.UTF-8")])).stdout_move_str();
    ts.ucmd()
        .env("LC_ALL", "C")
        .succeeds()
        .stdout_str_check(|s| s != expected_stdout);
    ts.ucmd()
        .env("LC_ALL", "en_US.UTF-8")
        .succeeds()
        .stdout_is(&expected_stdout);
}

#[cfg(target_os = "linux")]
#[test]
fn test_piped_to_dev_full() {
    let ts = TestScenario::new(util_name!());

    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    ts.ucmd()
        .arg("--heading")
        .set_stdout(dev_full)
        .fails()
        .stderr_is("who: No space left on device\n");
}

// `-q` took a separate branch that printed with `println!`, which aborts the
// process on a write error instead of reporting it (#13388).
#[cfg(target_os = "linux")]
#[test]
fn test_short_list_piped_to_dev_full() {
    let ts = TestScenario::new(util_name!());

    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    ts.ucmd()
        .arg("-q")
        .set_stdout(dev_full)
        .fails()
        .stderr_is("who: No space left on device\n");
}

/// Builds a glibc `utmp` file holding one record of each type that `who`
/// reports, so the per-record code paths can be tested without relying on the
/// contents of the host's `/var/run/utmp`.
///
/// The layout is the one glibc uses on `x86_64`; other targets use different
/// field sizes.
#[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64"))]
mod utmp_file {
    use rstest::rstest;
    use uutests::at_and_ucmd;
    use uutests::util::CmdResult;

    const RUN_LVL: i16 = 1;
    const BOOT_TIME: i16 = 2;
    const NEW_TIME: i16 = 3;
    const INIT_PROCESS: i16 = 5;
    const LOGIN_PROCESS: i16 = 6;
    const USER_PROCESS: i16 = 7;
    const DEAD_PROCESS: i16 = 8;

    /// Tue Nov 14 22:13:20 UTC 2023
    const TIMESTAMP: i32 = 1_700_000_000;

    #[derive(Default)]
    struct Record<'a> {
        kind: i16,
        pid: i32,
        line: &'a str,
        id: &'a str,
        user: &'a str,
        host: &'a str,
        exit: (i16, i16),
    }

    impl Record<'_> {
        fn to_bytes(&self) -> Vec<u8> {
            fn field(buf: &mut Vec<u8>, value: &str, len: usize) {
                assert!(value.len() <= len);
                buf.extend_from_slice(value.as_bytes());
                buf.resize(buf.len() + len - value.len(), 0);
            }

            let mut buf = Vec::with_capacity(384);
            buf.extend_from_slice(&self.kind.to_ne_bytes());
            buf.extend_from_slice(&[0; 2]); // padding
            buf.extend_from_slice(&self.pid.to_ne_bytes());
            field(&mut buf, self.line, 32);
            field(&mut buf, self.id, 4);
            field(&mut buf, self.user, 32);
            field(&mut buf, self.host, 256);
            buf.extend_from_slice(&self.exit.0.to_ne_bytes());
            buf.extend_from_slice(&self.exit.1.to_ne_bytes());
            buf.extend_from_slice(&0_i32.to_ne_bytes()); // ut_session
            buf.extend_from_slice(&TIMESTAMP.to_ne_bytes()); // ut_tv.tv_sec
            buf.extend_from_slice(&0_i32.to_ne_bytes()); // ut_tv.tv_usec
            buf.extend_from_slice(&[0; 16]); // ut_addr_v6
            buf.extend_from_slice(&[0; 20]); // reserved
            assert_eq!(buf.len(), 384);
            buf
        }
    }

    /// The run level record stores the previous level in the upper byte of
    /// the pid and the current one in the lower byte.
    fn run_level(previous: u8, current: u8) -> Record<'static> {
        Record {
            kind: RUN_LVL,
            pid: i32::from(previous) * 256 + i32::from(current),
            line: "~",
            id: "~~",
            user: "runlevel",
            ..Record::default()
        }
    }

    fn records() -> Vec<Record<'static>> {
        vec![
            Record {
                kind: BOOT_TIME,
                line: "~",
                id: "~~",
                user: "reboot",
                ..Record::default()
            },
            run_level(b'N', b'5'),
            Record {
                kind: NEW_TIME,
                line: "{",
                user: "date",
                ..Record::default()
            },
            Record {
                kind: INIT_PROCESS,
                pid: 1234,
                line: "tty9",
                id: "si",
                ..Record::default()
            },
            Record {
                kind: LOGIN_PROCESS,
                pid: 2345,
                line: "tty1",
                id: "1",
                user: "LOGIN",
                ..Record::default()
            },
            // The terminal does not exist, so its write state and idle time
            // are reported as unknown.
            Record {
                kind: USER_PROCESS,
                pid: 3456,
                line: "ttyNotThere",
                id: "ts/9",
                user: "alice",
                host: "example.org",
                ..Record::default()
            },
            Record {
                kind: DEAD_PROCESS,
                pid: 4567,
                line: "pts/98",
                id: "ts/8",
                exit: (1, 2),
                ..Record::default()
            },
        ]
    }

    fn run_who(records: &[Record], args: &[&str]) -> CmdResult {
        let (at, mut ucmd) = at_and_ucmd!();
        let bytes: Vec<u8> = records.iter().flat_map(Record::to_bytes).collect();
        at.write_bytes("utmp", &bytes);
        ucmd.env("LC_ALL", "C")
            .env("TZ", "UTC")
            .args(args)
            .arg("utmp")
            .succeeds()
    }

    #[test]
    fn test_default_lists_user_sessions() {
        run_who(&records(), &[]).stdout_is("alice    ttyNotThere  Nov 14 22:13 (example.org)\n");
    }

    #[rstest]
    #[case::c_locale(
        "C",
        "NAME     LINE         TIME         COMMENT\nalice    ttyNotThere  Nov 14 22:13 (example.org)\n"
    )]
    #[case::other_locale(
        "C.UTF-8",
        "NAME     LINE         TIME             COMMENT\nalice    ttyNotThere  2023-11-14 22:13 (example.org)\n"
    )]
    fn test_heading_matches_time_width(#[case] locale: &str, #[case] expected: &str) {
        let (at, mut ucmd) = at_and_ucmd!();
        let bytes: Vec<u8> = records().iter().flat_map(Record::to_bytes).collect();
        at.write_bytes("utmp", &bytes);
        ucmd.env("LC_ALL", locale)
            .env("TZ", "UTC")
            .args(&["-H", "utmp"])
            .succeeds()
            .stdout_is(expected);
    }

    #[test]
    fn test_each_selector() {
        let cases = [
            ("-b", "         system boot  Nov 14 22:13\n"),
            (
                "-r",
                "         run-level 5  Nov 14 22:13                   last=S\n",
            ),
            ("-t", "         clock change Nov 14 22:13\n"),
            (
                "-p",
                "         tty9         Nov 14 22:13       1234 id=si\n",
            ),
            (
                "-l",
                "LOGIN    tty1         Nov 14 22:13              2345 id=1\n",
            ),
            (
                "-d",
                "         pts/98       Nov 14 22:13              4567 id=ts/8  term=1 exit=2\n",
            ),
            (
                "-u",
                "alice    ttyNotThere  Nov 14 22:13   ?          3456 (example.org)\n",
            ),
            ("-T", "alice    ? ttyNotThere  Nov 14 22:13 (example.org)\n"),
        ];
        for (arg, expected) in cases {
            run_who(&records(), &[arg]).stdout_is(expected);
        }
    }

    #[test]
    fn test_all() {
        run_who(&records(), &["-a"]).stdout_is(
            "           system boot  Nov 14 22:13
           run-level 5  Nov 14 22:13                   last=S
           clock change Nov 14 22:13
           tty9         Nov 14 22:13              1234 id=si
LOGIN      tty1         Nov 14 22:13              2345 id=1
alice    ? ttyNotThere  Nov 14 22:13   ?          3456 (example.org)
           pts/98       Nov 14 22:13              4567 id=ts/8  term=1 exit=2
",
        );
    }

    #[test]
    fn test_count_lists_only_user_sessions() {
        run_who(&records(), &["-q"]).stdout_contains("alice\n");
    }

    #[test]
    fn test_run_level_reports_previous_level() {
        run_who(&[run_level(b'3', b'5')], &["-r"])
            .stdout_is("         run-level 5  Nov 14 22:13                   last=3\n");
    }

    #[test]
    fn test_run_level_without_previous_level() {
        run_who(&[run_level(0, b'5')], &["-r"]).stdout_is("         run-level 5  Nov 14 22:13\n");
    }

    #[cfg(feature = "json")]
    #[rstest::rstest]
    #[case::boot("-b", serde_json::json!({"tty": "system boot", "time": "Nov 14 22:13"}))]
    #[case::dead("-d", serde_json::json!({
        "tty": "pts/98", "time": "Nov 14 22:13", "pid": 4567, "comment": "id=ts/8 term=1 exit=2"
    }))]
    #[case::users("-u", serde_json::json!({
        "user": "alice", "tty": "ttyNotThere", "time": "Nov 14 22:13", "idle": "?", "pid": 3456,
        "comment": "(example.org)"
    }))]
    #[case::mesg("-T", serde_json::json!({
        "user": "alice", "writeable_tty": "?", "tty": "ttyNotThere", "time": "Nov 14 22:13",
        "comment": "(example.org)"
    }))]
    fn test_json(#[case] arg: &str, #[case] expected: serde_json::Value) {
        let result = run_who(&records(), &["--output-format=json", arg]);
        let value: serde_json::Value = serde_json::from_str(result.stdout_str()).unwrap();
        assert_eq!(value, serde_json::json!([expected]));
    }
}
