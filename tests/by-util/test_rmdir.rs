// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

use uutests::at_and_ucmd;
use uutests::new_ucmd;

const DIR: &str = "dir";
const DIR_FILE: &str = "dir/file";
const NESTED_DIR: &str = "dir/ect/ory";
const NESTED_DIR_FILE: &str = "dir/ect/ory/file";

#[cfg(windows)]
const NOT_FOUND: &str = "The system cannot find the file specified.";
#[cfg(not(windows))]
const NOT_FOUND: &str = "No such file or directory";

#[cfg(windows)]
const NOT_EMPTY: &str = "The directory is not empty.";
#[cfg(not(windows))]
const NOT_EMPTY: &str = "Directory not empty";

#[cfg(windows)]
const NOT_A_DIRECTORY: &str = "The directory name is invalid.";
#[cfg(not(windows))]
const NOT_A_DIRECTORY: &str = "Not a directory";

#[cfg(windows)]
const INVALID: &str = "invalid input parameter";
#[cfg(not(windows))]
const INVALID: &str = "Invalid argument";

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_no_arg() {
    new_ucmd!()
        .fails_with_code(1)
        .stderr_contains("error: the following required arguments were not provided:");
}

#[test]
fn test_rmdir_empty_directory_no_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(DIR);

    ucmd.arg(DIR).succeeds().no_stderr();

    assert!(!at.dir_exists(DIR));
}

#[test]
fn test_rmdir_empty_directory_with_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all(NESTED_DIR);

    ucmd.arg("-p").arg(NESTED_DIR).succeeds().no_stderr();

    assert!(!at.dir_exists(NESTED_DIR));
    assert!(!at.dir_exists(DIR));
}

#[test]
#[cfg(target_os = "linux")]
fn test_rmdir_verbose_write_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all(NESTED_DIR);
    at.mkdir("other");
    at.mkdir_all("nonempty/child");
    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    ucmd.args(&[
        "-pv",
        "--ignore-fail-on-non-empty",
        "nonempty",
        NESTED_DIR,
        "other",
    ])
    .set_stdout(dev_full)
    .fails_with_code(1)
    .stderr_is("rmdir: write error: No space left on device\n");

    assert!(!at.dir_exists(DIR));
    assert!(!at.dir_exists("other"));
    assert!(at.dir_exists("nonempty/child"));
}

#[test]
#[cfg(target_os = "linux")]
fn test_rmdir_verbose_write_error_with_removal_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir(DIR);
    let dev_full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();

    ucmd.args(&["-v", "missing", DIR])
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is(
            "rmdir: failed to remove 'missing': No such file or directory\n\
             rmdir: write error: No space left on device\n",
        );

    assert!(!at.dir_exists(DIR));
}

#[test]
fn test_rmdir_nonempty_directory_no_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(DIR);
    at.touch(DIR_FILE);

    ucmd.arg(DIR)
        .fails()
        .stderr_is(format!("rmdir: failed to remove 'dir': {NOT_EMPTY}\n"));

    assert!(at.dir_exists(DIR));
}

#[test]
fn test_rmdir_nonempty_directory_with_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all(NESTED_DIR);
    at.touch(NESTED_DIR_FILE);

    ucmd.arg("-p").arg(NESTED_DIR).fails().stderr_is(format!(
        "rmdir: failed to remove 'dir/ect/ory': {NOT_EMPTY}\n"
    ));

    assert!(at.dir_exists(NESTED_DIR));
}

#[test]
fn test_rmdir_ignore_nonempty_directory_no_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(DIR);
    at.touch(DIR_FILE);

    ucmd.arg("--ignore-fail-on-non-empty")
        .arg(DIR)
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(DIR));
}

#[test]
fn test_rmdir_ignore_nonempty_directory_with_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all(NESTED_DIR);
    at.touch(NESTED_DIR_FILE);

    ucmd.arg("--ignore-fail-on-non-empty")
        .arg("-p")
        .arg(NESTED_DIR)
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(NESTED_DIR));
}

#[test]
fn test_rmdir_not_a_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");

    ucmd.arg("--ignore-fail-on-non-empty")
        .arg("file")
        .fails()
        .no_stdout()
        .stderr_is(format!(
            "rmdir: failed to remove 'file': {NOT_A_DIRECTORY}\n"
        ));
}

#[test]
fn test_verbose_single() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(DIR);

    ucmd.arg("-v")
        .arg(DIR)
        .succeeds()
        .no_stderr()
        .stdout_is("rmdir: removing directory, 'dir'\n");
}

#[test]
fn test_verbose_multi() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(DIR);

    ucmd.arg("-v")
        .arg("does_not_exist")
        .arg(DIR)
        .fails()
        .stdout_is(
            "rmdir: removing directory, 'does_not_exist'\n\
             rmdir: removing directory, 'dir'\n",
        )
        .stderr_is(format!(
            "rmdir: failed to remove 'does_not_exist': {NOT_FOUND}\n"
        ));
}

#[test]
fn test_verbose_nested_failure() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all(NESTED_DIR);
    at.touch("dir/ect/file");

    ucmd.arg("-pv")
        .arg(NESTED_DIR)
        .fails()
        .stdout_is(
            "rmdir: removing directory, 'dir/ect/ory'\n\
             rmdir: removing directory, 'dir/ect'\n",
        )
        .stderr_is(format!(
            "rmdir: failed to remove directory 'dir/ect': {NOT_EMPTY}\n"
        ));
}

#[cfg(unix)]
#[test]
fn test_rmdir_ignore_nonempty_no_permissions() {
    let (at, mut ucmd) = at_and_ucmd!();

    // We make the *parent* dir read-only to prevent deleting the dir in it.
    at.mkdir_all("dir/ect/ory");
    at.touch("dir/ect/ory/file");
    at.set_mode("dir/ect", 0o555);

    // rmdir should now get a permissions error that it interprets as
    // a non-empty error.
    ucmd.arg("--ignore-fail-on-non-empty")
        .arg("dir/ect/ory")
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists("dir/ect/ory"));

    // Politely restore permissions for cleanup
    at.set_mode("dir/ect", 0o755);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_rmdir_remove_symlink_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");
    at.symlink_file("file", "fl");

    ucmd.arg("fl/").fails().stderr_is(format!(
        "rmdir: failed to remove 'fl/': {NOT_A_DIRECTORY}\n"
    ));
}

#[cfg(unix)]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_rmdir_parents_symlink_ancestor() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all("dir/sub");
    at.symlink_dir("dir", "dl");

    ucmd.arg("-p")
        .arg("dl/sub")
        .fails()
        .stderr_is(format!("rmdir: failed to remove 'dl': {NOT_A_DIRECTORY}\n"));

    assert!(!at.dir_exists("dir/sub"));
}

#[rstest::rstest]
#[case::middle("dir/./sub", "dir/.")]
#[case::trailing_slashes("dir/./sub//", "dir/.")]
#[case::leading("./dir/./sub", "./dir/.")]
#[case::nested("dir/ect/./ory", "dir/ect/.")]
#[cfg_attr(windows, case::backslash(r"dir\.\sub", r"dir\."))]
fn test_rmdir_parents_dot_ancestor(#[case] arg: &str, #[case] failed: &str) {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all(NESTED_DIR);
    at.mkdir("dir/sub");

    ucmd.arg("-p").arg(arg).fails().stderr_is(format!(
        "rmdir: failed to remove directory '{failed}': {INVALID}\n"
    ));

    assert!(at.dir_exists("dir/ect"));
}

#[test]
fn test_rmdir_dot_operand() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(DIR);

    ucmd.arg("dir/.")
        .fails()
        .stderr_is(format!("rmdir: failed to remove 'dir/.': {INVALID}\n"));

    assert!(at.dir_exists(DIR));
}

// This behavior is known to happen on Linux but not all Unixes
#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_rmdir_remove_symlink_dir() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.symlink_dir("dir", "dl");

    ucmd.arg("dl/")
        .fails()
        .stderr_is("rmdir: failed to remove 'dl/': Symbolic link not followed\n");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_rmdir_remove_symlink_dangling() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.symlink_dir("dir", "dl");

    ucmd.arg("dl/")
        .fails()
        .stderr_is("rmdir: failed to remove 'dl/': Symbolic link not followed\n");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_rmdir_remove_symlink_dir_with_trailing_slashes() {
    // a symlink with trailing slashes should still be printing the 'Symbolic link not followed'
    // message
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.symlink_dir("dir", "dl");

    ucmd.arg("dl////")
        .fails()
        .stderr_is("rmdir: failed to remove 'dl////': Symbolic link not followed\n");
}

#[test]
fn test_bidi_filename_error() {
    let name = "\u{2066}";
    new_ucmd!()
        .arg(name)
        .env("LC_ALL", "C.UTF-8")
        .fails_with_code(1)
        .stderr_contains(format!("rmdir: failed to remove '{name}': "));
}
