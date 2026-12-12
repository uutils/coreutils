// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use regex::Regex;
use uutests::new_ucmd;

#[test]
fn test_output_format() {
    // Output must be exactly 8 lowercase hex digits followed by a newline.
    let re = Regex::new(r"^[0-9a-f]{8}\n$").unwrap();
    new_ucmd!().succeeds().stdout_matches(&re);
}

#[test]
fn test_help() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("Print the numeric identifier");
}

#[test]
fn test_invalid_flag() {
    new_ucmd!()
        .arg("--invalid-argument")
        .fails_with_code(1)
        .no_stdout();
}

/// Run `hostid` inside `unshare -rmu` with a fresh tmpfs over `/etc`, after `setup`.
/// The setup runs once on its own first as a probe; the test is skipped if that
/// fails (no user namespaces, no `hostname`, ...).
#[cfg(target_os = "linux")]
#[cfg(not(wasi_runner))]
#[rstest::rstest]
#[case::ipv4_hostname("hostname 127.0.0.1", "007f0100".to_string())]
#[case::etc_hostid(
    r"printf '\170\126\064\022' > /etc/hostid",
    format!("{:08x}", u32::from_ne_bytes([0x78, 0x56, 0x34, 0x12]))
)]
fn test_isolated_etc(#[case] setup: &str, #[case] expected: String) {
    use std::process::Command;
    use uutests::{util::TestScenario, util_name};

    let script = format!("mount -t tmpfs tmpfs /etc && {setup}");
    let can_unshare = Command::new("unshare")
        .args(["-rmu", "sh", "-c", &script])
        .status()
        .is_ok_and(|status| status.success());
    if !can_unshare {
        eprintln!("TEST SKIPPED: unshare -rmu sh -c '{script}' does not work");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let output = Command::new("unshare")
        .args(["-rmu", "sh", "-c"])
        .arg(format!(r#"{script} && exec "$0" hostid"#))
        .arg(&ts.bin_path)
        .output()
        .expect("failed to spawn unshare");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{expected}\n")
    );
}
