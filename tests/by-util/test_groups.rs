// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore coreutil

use uutests::new_ucmd;
use uutests::unwrap_or_return;
use uutests::util::{TestScenario, check_coreutil_version, expected_result, whoami};
use uutests::util_name;

const VERSION_MIN_MULTIPLE_USERS: &str = "8.31"; // this feature was introduced in GNU's coreutils 8.31

#[test]
#[cfg(unix)]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
#[cfg(unix)]
fn test_groups() {
    let ts = TestScenario::new(util_name!());
    let result = ts.ucmd().succeeds();
    let exp_result = unwrap_or_return!(expected_result(&ts, &[]));

    result
        .stdout_is(exp_result.stdout_str())
        .stderr_is(exp_result.stderr_str())
        .code_is(exp_result.code());
}

#[test]
#[cfg(all(unix, feature = "id"))]
fn test_groups_matches_id_gn() {
    let ts = TestScenario::new(util_name!());
    let id_output = ts.ccmd("id").arg("-Gn").succeeds().stdout_move_str();
    ts.ucmd().succeeds().stdout_is(id_output).no_stderr();
}

#[test]
#[cfg(target_os = "linux")]
fn test_groups_unmapped_groups() {
    let ts = TestScenario::new(util_name!());
    let Some(mut command) = ts.ucmd_with_unmapped_groups() else {
        return;
    };

    let result = command.succeeds();
    result.no_stderr();
    assert_eq!(result.stdout_str().split_whitespace().count(), 1);
}

#[test]
#[cfg(unix)]
fn test_groups_username() {
    let test_users = [&whoami()[..]];

    let ts = TestScenario::new(util_name!());
    let result = ts.ucmd().args(&test_users).succeeds();
    let exp_result = unwrap_or_return!(expected_result(&ts, &test_users));

    result
        .stdout_is(exp_result.stdout_str())
        .stderr_is(exp_result.stderr_str())
        .code_is(exp_result.code());
}

#[test]
#[cfg(unix)]
fn test_groups_username_multiple() {
    unwrap_or_return!(check_coreutil_version(
        util_name!(),
        VERSION_MIN_MULTIPLE_USERS
    ));
    let test_users = ["root", "man", "postfix", "sshd", &whoami()];

    let ts = TestScenario::new(util_name!());
    let result = ts.ucmd().args(&test_users).fails();
    let exp_result = unwrap_or_return!(expected_result(&ts, &test_users));

    result
        .stdout_is(exp_result.stdout_str())
        .stderr_is(exp_result.stderr_str())
        .code_is(exp_result.code());
}

#[test]
#[cfg(unix)]
fn test_groups_numeric_operand_is_not_a_uid() {
    // No account is named "+0", so it must not be looked up as uid 0.
    new_ucmd!()
        .arg("+0")
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("'+0': no such user");
}

// In a multicall build, sleep registers the startup hook that detects closed stdout.
#[cfg(all(
    unix,
    feature = "sleep",
    not(any(target_os = "android", target_os = "fuchsia"))
))]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_closed_stdout() {
    let ts = TestScenario::new(util_name!());
    ts.cmd("sh")
        .args(&["-c", r#"exec "$0" "$1" >&-"#])
        .arg(&ts.bin_path)
        .arg(&ts.util_name)
        .fails_with_code(1)
        .stderr_is("groups: write error: Bad file descriptor\n");
}

#[cfg(unix)]
#[rstest::rstest]
#[case::current_user(&[], "groups: write error: Bad file descriptor\n")]
#[case::named_user(&[&whoami()[..]], "groups: write error: Bad file descriptor\n")]
#[case::later_unknown_user(
    &[&whoami()[..], &whoami()[..], "+0"],
    "groups: '+0': no such user\ngroups: write error: Bad file descriptor\n"
)]
#[case::no_output(&["+0"], "groups: '+0': no such user\n")]
fn test_read_only_stdout(#[case] users: &[&str], #[case] stderr: &str) {
    new_ucmd!()
        .set_stdout(std::fs::File::open("/dev/null").unwrap())
        .args(users)
        .fails_with_code(1)
        .stderr_is(stderr);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "netbsd"))]
fn test_full_stdout() {
    let full = std::fs::File::options()
        .write(true)
        .open("/dev/full")
        .unwrap();
    new_ucmd!()
        .set_stdout(full)
        .fails_with_code(1)
        .stderr_is("groups: write error: No space left on device\n");
}
