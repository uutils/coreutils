// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) helloworld nodir n'source nconfined testdir ETXTBSY Cryptfs
// spell-checker:ignore tvos watchos visionos ENAMETOOLONG RDONLY CLOEXEC fchmod

use rstest::rstest;
use rustix::process::{getegid, geteuid};
use std::fs;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::thread::sleep;
use uucore::error::strip_errno;
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::get_getfattr_output;
use uutests::util::{TestScenario, is_ci, run_ucmd_as_root};
use uutests::{at_and_ucmd, new_ucmd, util_name};

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_install_basic_try_reflink() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "target_dir";
    let file1 = "source_file1";
    let file2 = "source_file2";

    at.touch(file1);
    at.touch(file2);
    at.mkdir(dir);
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    ucmd.arg(file1).arg(file2).arg(dir).succeeds().no_stderr();
    // mkfs.btrfs needs root. use strace instead.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if std::process::Command::new("strace")
        .args(["-qqq", "-o", "strace.out", "-e", "trace=ioctl"])
        .arg(uutests::util::get_tests_binary())
        .args(["install", file1, file2, dir])
        .current_dir(at.as_string())
        .output()
        .is_ok()
    {
        assert!(at.read("strace.out").contains("FICLONE"));
    } else {
        // missing strace
        ucmd.arg(file1).arg(file2).arg(dir).succeeds().no_stderr();
    }

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
    assert!(at.file_exists(format!("{dir}/{file1}")));
    assert!(at.file_exists(format!("{dir}/{file2}")));
}

#[test]
fn test_install_twice_dir() {
    let dir = "dir";
    let scene = TestScenario::new(util_name!());

    scene.ucmd().arg("-d").arg(dir).succeeds();
    scene.ucmd().arg("-d").arg(dir).succeeds();
    let at = &scene.fixtures;

    assert!(at.dir_exists(dir));
}

/// Component of the nested paths below. At about 100 bytes, it stays far below
/// `NAME_MAX`, while 50 levels of it are longer than `PATH_MAX` (4096 on Linux).
const NESTED_NAME: &str = "a_directory_name_of_about_one_hundred_bytes_so_that_fifty_levels_of_it_exceed_path_max_on_any_system";
const NESTED_DEPTH: usize = 50;

fn nested_path() -> String {
    [NESTED_NAME; NESTED_DEPTH].join("/")
}

/// Open the deepest directory of [`nested_path`] below `dir`, one level at a
/// time, as its full path is too long to open at once.
fn open_nested(dir: &std::path::Path) -> rustix::io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{CWD, Mode, OFlags, openat};

    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut fd = openat(CWD, dir, flags, Mode::empty())?;
    for _ in 0..NESTED_DEPTH {
        fd = openat(&fd, NESTED_NAME, flags, Mode::empty())?;
    }
    Ok(fd)
}

/// Permission bits of the deepest directory of [`nested_path`] below `dir`.
fn nested_mode(dir: &std::path::Path) -> u32 {
    let deepest = open_nested(dir).expect("every level was created");
    rustix::fs::fstat(&deepest).unwrap().st_mode as u32 & 0o7777
}

#[test]
fn test_install_dir_beyond_path_max() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let path = nested_path();
    assert!(path.len() > 4096);

    scene.ucmd().arg("-d").arg(&path).succeeds().no_output();
    // The final directory is chmod'd to the default mode, not left at the umask.
    assert_eq!(nested_mode(&at.subdir), 0o755);

    // Existing directories are walked down to the last one, which gets the
    // mode again.
    let deepest = open_nested(&at.subdir).unwrap();
    rustix::fs::fchmod(&deepest, rustix::fs::Mode::from_raw_mode(0o700)).unwrap();
    scene.ucmd().arg("-d").arg(&path).succeeds().no_output();
    assert_eq!(nested_mode(&at.subdir), 0o755);
}

#[test]
fn test_install_dir_beyond_path_max_mode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .ucmd()
        .args(&["-d", "-m", "700"])
        .arg(nested_path())
        .succeeds()
        .no_output();
    assert_eq!(nested_mode(&at.subdir), 0o700);
}

#[test]
fn test_install_dir_beyond_path_max_verbose() {
    let scene = TestScenario::new(util_name!());
    let path = nested_path();
    scene.fixtures.mkdir(NESTED_NAME);

    // One line per directory it creates, so none for the first level.
    let expected: Vec<_> = (2..=NESTED_DEPTH)
        .map(|depth| vec![NESTED_NAME; depth].join("/"))
        .map(|dir| format!("install: creating directory '{dir}'\n"))
        .collect();
    let args = ["-d", "-v", path.as_str()];
    scene
        .ucmd()
        .args(&args)
        .succeeds()
        .stdout_only(expected.concat());
    scene.ucmd().args(&args).succeeds().no_output();
}

#[test]
fn test_install_dir_beyond_path_max_parent_component() {
    // `a/..` goes back up, so the rest lands next to `a`, not inside it.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .ucmd()
        .arg("-d")
        .arg(format!("a/../{}", nested_path()))
        .succeeds()
        .no_output();
    assert!(at.dir_exists("a"));
    assert!(!at.dir_exists(format!("a/{NESTED_NAME}")));
    open_nested(&at.subdir).expect("every level was created next to a");
}

#[test]
fn test_install_dir_name_too_long() {
    // A single component longer than NAME_MAX still fails.
    let long_name = "c".repeat(256);
    let too_long = std::io::Error::from_raw_os_error(libc::ENAMETOOLONG);
    new_ucmd!()
        .args(&["-d", &long_name])
        .fails_with_code(1)
        .stderr_only(format!(
            "install: cannot create directory '{long_name}': {}\n",
            strip_errno(&too_long)
        ));
}

#[test]
fn test_install_failing_not_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "file1";
    let file2 = "file2";
    let file3 = "file3";

    at.touch(file1);
    at.touch(file2);
    at.touch(file3);
    ucmd.arg(file1)
        .arg(file2)
        .arg(file3)
        .fails()
        .stderr_contains("Not a directory");
}

#[test]
fn test_install_ancestors_directories() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ancestor1 = "ancestor1";
    let ancestor2 = "ancestor1/ancestor2";
    let target_dir = "ancestor1/ancestor2/target_dir";
    let directories_arg = "-d";

    ucmd.args(&[directories_arg, target_dir])
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(ancestor1));
    assert!(at.dir_exists(ancestor2));
    assert!(at.dir_exists(target_dir));
}

#[test]
fn test_install_ancestors_mode_directories() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ancestor1 = "ancestor1";
    let ancestor2 = "ancestor1/ancestor2";
    let target_dir = "ancestor1/ancestor2/target_dir";
    let directories_arg = "-d";
    let mode_arg = "--mode=200";

    ucmd.umask(0o077)
        .args(&[mode_arg, directories_arg, target_dir])
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(ancestor1));
    assert!(at.dir_exists(ancestor2));
    assert!(at.dir_exists(target_dir));

    // Ancestors use the default mode; --mode applies only to the target.
    assert_eq!(0o755, at.metadata(ancestor1).permissions().mode() & 0o777);
    assert_eq!(0o755, at.metadata(ancestor2).permissions().mode() & 0o777);
    assert_eq!(0o200, at.metadata(target_dir).permissions().mode() & 0o777);
}

#[test]
fn test_install_ancestors_mode_directories_with_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ancestor1 = "ancestor1";
    let ancestor2 = "ancestor1/ancestor2";
    let target_file = "ancestor1/ancestor2/target_file";
    let directories_arg = "-D";
    let mode_arg = "--mode=200";
    let file = "file";

    at.touch(file);

    ucmd.umask(0o077)
        .args(&[mode_arg, directories_arg, file, target_file])
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(ancestor1));
    assert!(at.dir_exists(ancestor2));
    assert!(at.file_exists(target_file));

    // Ancestors use the default mode; --mode applies only to the target.
    assert_eq!(0o755, at.metadata(ancestor1).permissions().mode() & 0o777);
    assert_eq!(0o755, at.metadata(ancestor2).permissions().mode() & 0o777);
    assert_eq!(0o200, at.metadata(target_file).permissions().mode() & 0o777);
}

#[test]
fn test_install_parent_directories() {
    let (at, mut ucmd) = at_and_ucmd!();
    let ancestor1 = "ancestor1";
    let ancestor2 = "ancestor1/ancestor2";
    let target_dir = "ancestor1/ancestor2/target_dir";
    let directories_arg = "-d";

    // Here one of the ancestors already exist and only the target_dir and
    // its parent must be created.
    at.mkdir(ancestor1);

    ucmd.args(&[directories_arg, target_dir])
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(ancestor2));
    assert!(at.dir_exists(target_dir));
}

#[test]
fn test_install_several_directories() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir1 = "dir1";
    let dir2 = "dir2";
    let dir3 = "dir3";
    let directories_arg = "-d";

    ucmd.args(&[directories_arg, dir1, dir2, dir3])
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(dir1));
    assert!(at.dir_exists(dir2));
    assert!(at.dir_exists(dir3));
}

#[test]
fn test_install_mode_numeric() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "dir1";
    let dir2 = "dir2";

    let file = "file";
    let mode_arg = "--mode=333";

    at.touch(file);
    at.mkdir(dir);
    scene
        .ucmd()
        .arg(file)
        .arg(dir)
        .arg(mode_arg)
        .succeeds()
        .no_stderr();

    let dest_file = &format!("{dir}/{file}");
    assert!(at.file_exists(file));
    assert!(at.file_exists(dest_file));
    let permissions = at.metadata(dest_file).permissions();
    assert_eq!(0o100_333_u32, PermissionsExt::mode(&permissions));

    at.mkdir(dir2);

    scene
        .ucmd()
        .args(&["-m", "0333"])
        .arg(file)
        .arg(dir2)
        .succeeds();

    let dest_file = &format!("{dir2}/{file}");
    assert!(at.file_exists(file));
    assert!(at.file_exists(dest_file));
    let permissions = at.metadata(dest_file).permissions();
    assert_eq!(0o100_333_u32, PermissionsExt::mode(&permissions));
}

#[test]
fn test_install_mode_symbolic() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "target_dir";
    let file = "source_file";
    let mode_arg = "--mode=o+wx";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg(file).arg(dir).arg(mode_arg).succeeds().no_stderr();

    let dest_file = &format!("{dir}/{file}");
    assert!(at.file_exists(file));
    assert!(at.file_exists(dest_file));
    let permissions = at.metadata(dest_file).permissions();
    assert_eq!(0o100_003_u32, PermissionsExt::mode(&permissions));
}

#[test]
fn test_install_mode_comma_separated() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "target_dir";
    let file = "source_file";
    // Test comma-separated mode like chmod: ug+rwX,o+rX
    let mode_arg = "--mode=ug+rwX,o+rX";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg(file).arg(dir).arg(mode_arg).succeeds().no_stderr();

    let dest_file = &format!("{dir}/{file}");
    assert!(at.file_exists(file));
    assert!(at.file_exists(dest_file));
    let permissions = at.metadata(dest_file).permissions();
    // ug+rwX: For files, X only adds execute if file already has execute (it doesn't here, starting at 0)
    //         So this adds rw to user and group = 0o660
    // o+rX: For files, X doesn't add execute, so this adds r to others = 0o004
    // Total: 0o664 for file (0o100_664)
    assert_eq!(0o100_664_u32, PermissionsExt::mode(&permissions));
}

#[test]
fn test_install_mode_comma_separated_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "test_dir";
    // Test comma-separated mode for directory creation: ug+rwX,o+rX
    let mode_arg = "--mode=ug+rwX,o+rX";

    scene
        .ucmd()
        .arg("-d")
        .arg(dir)
        .arg(mode_arg)
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(dir));
    let permissions = at.metadata(dir).permissions();
    // ug+rwX sets user and group to rwx (0o770), o+rX sets others to r-x (0o005)
    // Total: 0o775 for directory (0o040_775)
    assert_eq!(0o040_775_u32, PermissionsExt::mode(&permissions));
}

#[test]
fn test_install_mode_symbolic_ignore_umask() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "target_dir";
    let file = "source_file";
    let mode_arg = "--mode=+w";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg(file)
        .arg(dir)
        .arg(mode_arg)
        .umask(0o022)
        .succeeds()
        .no_stderr();

    let dest_file = &format!("{dir}/{file}");
    assert!(at.file_exists(file));
    assert!(at.file_exists(dest_file));
    let permissions = at.metadata(dest_file).permissions();
    assert_eq!(0o100_222_u32, PermissionsExt::mode(&permissions));
}

#[rstest]
#[case::minus_w_plus_x(&["-m", "-w+x"], 0o111)]
#[case::long_minus_x(&["--mode", "-x,u+rw"], 0o600)]
#[case::minus_octal(&["-m", "-7,u+r"], 0o400)]
fn test_install_mode_starting_with_hyphen(#[case] mode_args: &[&str], #[case] expected: u32) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    ucmd.args(mode_args)
        .args(&["src", "dst"])
        .umask(0o022)
        .succeeds()
        .no_output();
    assert_eq!(at.metadata("dst").permissions().mode() & 0o7777, expected);
}

#[test]
fn test_install_mode_failing() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "target_dir";
    let file = "source_file";
    let mode_arg = "--mode=999";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg(file)
        .arg(dir)
        .arg(mode_arg)
        .fails()
        .stderr_contains("Invalid mode string: invalid digit found in string");

    let dest_file = &format!("{dir}/{file}");
    assert!(at.file_exists(file));
    assert!(!at.file_exists(dest_file));
}

#[test]
fn test_install_mode_directories() {
    let (at, mut ucmd) = at_and_ucmd!();
    let component = "component";
    let directories_arg = "-d";
    let mode_arg = "--mode=333";

    ucmd.arg(directories_arg)
        .arg(component)
        .arg(mode_arg)
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(component));
    let permissions = at.metadata(component).permissions();
    assert_eq!(0o040_333_u32, PermissionsExt::mode(&permissions));
}

#[test]
fn test_install_target_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "source_file";
    let file2 = "target_file";

    at.touch(file1);
    at.touch(file2);
    ucmd.arg(file1).arg(file2).succeeds().no_stderr();

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
}

#[test]
fn test_install_missing_source_reports_cannot_stat_with_path() {
    new_ucmd!()
        .arg("missing_source")
        .arg("target_file")
        .fails_with_code(1)
        .stderr_contains("cannot stat 'missing_source': No such file or directory");
}

#[test]
fn test_install_target_new_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let dir = "target_dir";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg(file)
        .arg(format!("{dir}/{file}"))
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));
    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_install_target_new_file_with_group() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let dir = "target_dir";
    let gid = getegid().as_raw();

    at.touch(file);
    at.mkdir(dir);
    let result = ucmd
        .arg(file)
        .arg("--group")
        .arg(gid.to_string())
        .arg(format!("{dir}/{file}"))
        .run();

    if is_ci() && result.stderr_str().contains("no such group:") {
        // In the CI, some server are failing to return the group.
        // As seems to be a configuration issue, ignoring it
        return;
    }

    result.success();
    assert!(at.file_exists(file));
    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_install_target_new_file_with_owner() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let dir = "target_dir";
    let uid = geteuid().as_raw();

    at.touch(file);
    at.mkdir(dir);
    let result = ucmd
        .arg(file)
        .arg("--owner")
        .arg(uid.to_string())
        .arg(format!("{dir}/{file}"))
        .run();

    if is_ci() && result.stderr_str().contains("no such user:") {
        // In the CI, some server are failing to return the user id.
        // As seems to be a configuration issue, ignoring it
        return;
    }

    result.success();
    assert!(at.file_exists(file));
    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_install_target_new_file_failing_nonexistent_parent() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "source_file";
    let file2 = "target_file";
    let dir = "target_dir";

    at.touch(file1);

    ucmd.arg(file1)
        .arg(format!("{dir}/{file2}"))
        .fails()
        .stderr_contains("No such file or directory");
}

#[test]
fn test_install_preserve_timestamps() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "source_file";
    let file2 = "target_file";
    at.touch(file1);

    ucmd.arg(file1).arg(file2).arg("-p").succeeds().no_stderr();

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));

    let file1_metadata = at.metadata(file1);
    let file2_metadata = at.metadata(file2);

    assert_eq!(
        file1_metadata.accessed().ok(),
        file2_metadata.accessed().ok()
    );
    assert_eq!(
        file1_metadata.modified().ok(),
        file2_metadata.modified().ok()
    );
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_install_compare_preserve_timestamps() {
    use std::time::Duration;

    let (at, mut ucmd) = at_and_ucmd!();
    let source = "source_file";
    let dest = "dest_file";

    // Same contents, but destination has a newer timestamp than the source.
    at.write(source, "data");
    at.write(dest, "data");
    let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(at.plus(source))
        .unwrap()
        .set_modified(old)
        .unwrap();

    // With --preserve-timestamps, the timestamp difference forces the copy so
    // the destination ends up with the source's modification time.
    ucmd.args(&["-C", "--preserve-timestamps", source, dest])
        .succeeds()
        .no_output();

    assert_eq!(
        at.metadata(source).modified().ok(),
        at.metadata(dest).modified().ok()
    );
}

// These two tests are failing but should work
#[test]
fn test_install_copy_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "source_file";
    let file2 = "target_file";

    at.touch(file1);
    ucmd.arg(file1).arg(file2).succeeds().no_stderr();

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_install_target_file_dev_null() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file1 = "/dev/null";
    let file2 = "target_file";

    ucmd.arg(file1).arg(file2).succeeds();

    assert!(at.file_exists(file2));
}

#[test]
fn test_install_replaces_special_target() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "source_file";
    let target = "target_fifo";

    at.write(source, "contents");
    at.mkfifo(target);

    ucmd.arg(source).arg(target).succeeds().no_stderr();

    assert!(at.file_exists(target));
    assert_eq!(at.read(target), "contents");
}

#[test]
fn test_install_nested_paths_copy_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "source_file";
    let dir1 = "source_dir";
    let dir2 = "target_dir";

    at.mkdir(dir1);
    at.mkdir(dir2);
    at.touch(format!("{dir1}/{file1}"));

    ucmd.arg(format!("{dir1}/{file1}"))
        .arg(dir2)
        .succeeds()
        .no_stderr();
    assert!(at.file_exists(format!("{dir2}/{file1}")));
}

#[test]
fn test_multiple_mode_arguments_override_not_error() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "source_dir";

    let file = "source_file";
    let gid = getegid().as_raw();
    let uid = geteuid().as_raw();

    at.touch(file);
    at.mkdir(dir);

    scene
        .ucmd()
        .args(&[
            file,
            &format!("{dir}/{file}"),
            "--owner=invalid_owner",
            "--owner",
            &uid.to_string(),
        ])
        .succeeds()
        .no_stderr();

    scene
        .ucmd()
        .args(&[
            file,
            &format!("{dir}/{file}"),
            "-o invalid_owner",
            "-o",
            &uid.to_string(),
        ])
        .succeeds()
        .no_stderr();

    scene
        .ucmd()
        .args(&[file, &format!("{dir}/{file}"), "--mode=999", "--mode=200"])
        .succeeds()
        .no_stderr();

    scene
        .ucmd()
        .args(&[file, &format!("{dir}/{file}"), "-m", "999", "-m", "200"])
        .succeeds()
        .no_stderr();

    scene
        .ucmd()
        .args(&[
            file,
            &format!("{dir}/{file}"),
            "--group=invalid_group",
            "--group",
            &gid.to_string(),
        ])
        .succeeds()
        .no_stderr();

    scene
        .ucmd()
        .args(&[
            file,
            &format!("{dir}/{file}"),
            "-g invalid_group",
            "-g",
            &gid.to_string(),
        ])
        .succeeds()
        .no_stderr();
}

#[test]
fn test_install_failing_omitting_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file1 = "file1";
    let dir1 = "dir1";
    let no_dir2 = "no-dir2";
    let dir3 = "dir3";

    at.mkdir(dir1);
    at.mkdir(dir3);
    at.touch(file1);

    // GNU install checks for existing target dir first before checking on source params
    scene
        .ucmd()
        .arg(file1)
        .arg(dir1)
        .arg(no_dir2)
        .fails()
        .stderr_contains("No such file or directory");

    // file1 will be copied before install fails on dir1
    scene
        .ucmd()
        .arg(file1)
        .arg(dir1)
        .arg(dir3)
        .fails_with_code(1)
        .stderr_contains("omitting directory");
    assert!(at.file_exists(format!("{dir3}/{file1}")));

    // install also fails, when only one source param is given
    scene
        .ucmd()
        .arg(dir1)
        .arg(dir3)
        .fails_with_code(1)
        .stderr_contains("omitting directory");
}

#[test]
fn test_install_failing_no_such_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "source_file";
    let file2 = "inexistent_file";
    let dir1 = "target_dir";

    at.mkdir(dir1);
    at.touch(file1);

    ucmd.arg(file1)
        .arg(file2)
        .arg(dir1)
        .fails_with_code(1)
        .stderr_contains("No such file or directory");
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_install_copy_then_compare_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file1 = "test_install_copy_then_compare_file_a1";
    let file2 = "test_install_copy_then_compare_file_a2";

    at.touch(file1);
    scene
        .ucmd()
        .arg("-C")
        .arg(file1)
        .arg(file2)
        .succeeds()
        .no_stderr();

    let mut file2_meta = at.metadata(file2);
    let before = file2_meta.modified().unwrap();

    scene
        .ucmd()
        .arg("-C")
        .arg(file1)
        .arg(file2)
        .succeeds()
        .no_stderr();

    file2_meta = at.metadata(file2);
    let after = file2_meta.modified().unwrap();

    assert_eq!(before, after);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_install_copy_then_compare_file_with_extra_mode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    // XXX: can't tests introspect on their own names?
    let file1 = "test_install_copy_then_compare_file_with_extra_mode_a1";
    let file2 = "test_install_copy_then_compare_file_with_extra_mode_a2";

    at.touch(file1);
    scene
        .ucmd()
        .arg("-C")
        .arg(file1)
        .arg(file2)
        .succeeds()
        .no_stderr();

    let mut file2_meta = at.metadata(file2);
    let before = file2_meta.modified().unwrap();
    sleep(std::time::Duration::from_millis(100));

    scene
        .ucmd()
        .arg("-C")
        .arg(file1)
        .arg(file2)
        .arg("-m")
        .arg("1644")
        .succeeds()
        .stderr_contains(
            "the --compare (-C) option is ignored when you specify a mode with non-permission bits",
        );

    file2_meta = at.metadata(file2);
    let after_install_sticky = file2_meta.modified().unwrap();

    assert_ne!(before, after_install_sticky);

    sleep(std::time::Duration::from_millis(100));

    // dest file still 1644, so need_copy ought to return `true`
    scene
        .ucmd()
        .arg("-C")
        .arg(file1)
        .arg(file2)
        .succeeds()
        .no_stderr();

    file2_meta = at.metadata(file2);
    let after_install_sticky_again = file2_meta.modified().unwrap();

    assert_ne!(after_install_sticky, after_install_sticky_again);
}

const STRIP_TARGET_FILE: &str = "helloworld_installed";
const STRIP_PROGRAM: &str = "#!/bin/sh\n: > \"$1\"\n";

/// Create a fake strip program from a child process. Tests run as threads of
/// one process: if this process held the script open for writing, a sibling
/// test forking at that moment would inherit the fd, and exec'ing the script
/// would then fail with ETXTBSY.
fn write_strip_program(scene: &TestScenario, name: &str, script: &str) {
    scene
        .cmd("sh")
        .env("STRIP_SCRIPT", script)
        .arg("-c")
        .arg(format!("printf '%s' \"$STRIP_SCRIPT\" > {name}"))
        .succeeds();
    fs::set_permissions(scene.fixtures.plus(name), fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn test_install_and_strip() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    write_strip_program(&scene, "strip", STRIP_PROGRAM);
    at.write("source", "file contents");
    let path = format!(
        "{}:{}",
        at.plus(".").display(),
        std::env::var("PATH").unwrap_or_default()
    );

    scene
        .ucmd()
        .umask(0o777)
        .env("PATH", path)
        .arg("-s")
        .arg("source")
        .arg(STRIP_TARGET_FILE)
        .succeeds()
        .no_stderr();

    assert_eq!(at.metadata(STRIP_TARGET_FILE).len(), 0);
}

#[test]
fn test_install_and_strip_with_ancestor_directories() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    write_strip_program(&scene, "strip", STRIP_PROGRAM);
    at.write("source", "file contents");
    let path = format!(
        "{}:{}",
        at.plus(".").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let target = "ancestor/helloworld_installed";

    scene
        .ucmd()
        .umask(0o777)
        .env("PATH", path)
        .args(&["-s", "-D", "source", target])
        .succeeds()
        .no_stderr();

    assert_eq!(at.metadata(target).len(), 0);
}

#[test]
fn test_install_no_strip_with_program() {
    let source = uutests::util::get_tests_binary();
    TestScenario::new(util_name!())
        .ucmd()
        .arg("--strip-program")
        .arg("false")
        .arg(source)
        .arg(STRIP_TARGET_FILE)
        .succeeds()
        .stderr_only(
            "install: WARNING: ignoring --strip-program option as -s option was not specified\n",
        );
}

#[test]
fn test_install_and_strip_with_program() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    write_strip_program(&scene, "strip-program", STRIP_PROGRAM);
    at.write("source", "file contents");

    scene
        .ucmd()
        .arg("-s")
        .arg("--strip-program")
        .arg("./strip-program")
        .arg("source")
        .arg(STRIP_TARGET_FILE)
        .succeeds()
        .no_stderr();

    assert_eq!(at.metadata(STRIP_TARGET_FILE).len(), 0);
}

#[test]
fn test_install_and_strip_with_program_hyphen() {
    let scene = TestScenario::new(util_name!());

    let content = r#"#!/bin/sh
    case "$1" in
        "" | -*) exit 1 ;;
        *) printf -- '%s\n' "$1" ;;
    esac
    "#;
    write_strip_program(&scene, "no-hyphen", content);

    scene.fixtures.touch("src");
    scene
        .ucmd()
        .arg("-s")
        .arg("--strip-program")
        .arg("./no-hyphen")
        .arg("--")
        .arg("src")
        .arg("-dest")
        .succeeds()
        .no_stderr()
        .stdout_is("./-dest\n");

    scene
        .ucmd()
        .arg("-s")
        .arg("--strip-program")
        .arg("./no-hyphen")
        .arg("--")
        .arg("src")
        .arg("./-dest")
        .succeeds()
        .no_stderr()
        .stdout_is("./-dest\n");
}

#[test]
fn test_install_on_invalid_link_at_destination() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;
    at.mkdir("src");
    at.mkdir("dest");
    let src_dir = at.plus("src");
    let dst_dir = at.plus("dest");

    at.touch("test.sh");
    at.symlink_file("/opt/FakeDestination", dst_dir.join("test.sh"));
    fs::set_permissions(at.plus("test.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    at.symlink_file("test.sh", src_dir.join("test.sh"));

    scene
        .ucmd()
        .current_dir(&src_dir)
        .arg(src_dir.join("test.sh"))
        .arg(dst_dir.join("test.sh"))
        .succeeds()
        .no_output();
}

#[test]
fn test_install_on_invalid_link_at_destination_and_dev_null_at_source() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;
    at.mkdir("src");
    at.mkdir("dest");
    let src_dir = at.plus("src");
    let dst_dir = at.plus("dest");

    at.touch("test.sh");
    at.symlink_file("/opt/FakeDestination", dst_dir.join("test.sh"));
    fs::set_permissions(at.plus("test.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    at.symlink_file("test.sh", src_dir.join("test.sh"));

    scene
        .ucmd()
        .current_dir(&src_dir)
        .arg("/dev/null")
        .arg(dst_dir.join("test.sh"))
        .succeeds()
        .no_output();
}

#[test]
fn test_install_and_strip_with_invalid_program() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let source = uutests::util::get_tests_binary();

    scene
        .ucmd()
        .arg("-s")
        .arg("--strip-program")
        .arg("/bin/date")
        .arg(source)
        .arg(STRIP_TARGET_FILE)
        .fails()
        .stderr_contains("strip program failed");
    assert!(!at.file_exists(STRIP_TARGET_FILE));
}

#[test]
fn test_install_and_strip_with_signal_terminated_program() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("src.sh", "kill -9 $$\n");
    scene
        .ucmd()
        .args(&[
            "-s",
            "--strip-program",
            "/bin/sh",
            "src.sh",
            STRIP_TARGET_FILE,
        ])
        .fails()
        .stderr_only("install: strip process terminated abnormally\n");
    assert!(!at.file_exists(STRIP_TARGET_FILE));
}

#[test]
fn test_install_and_strip_with_non_existent_program() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let source = uutests::util::get_tests_binary();

    scene
        .ucmd()
        .arg("-s")
        .arg("--strip-program")
        .arg("/usr/bin/non_existent_program")
        .arg(source)
        .arg(STRIP_TARGET_FILE)
        .fails()
        .stderr_only("install: strip program failed: No such file or directory\n");
    assert!(!at.file_exists(STRIP_TARGET_FILE));
}

#[test]
fn test_install_creating_leading_dirs() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "create_leading_test_file";
    let target = "dir1/dir2/dir3/test_file";

    at.touch(source);

    scene
        .ucmd()
        .arg("-D")
        .arg(source)
        .arg(at.plus(target))
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(target));
}

#[test]
fn test_install_creating_leading_dirs_verbose() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "create_leading_test_file";
    let target = "dir1/no-dir2/no-dir3/test_file";

    at.touch(source);
    at.mkdir("dir1");

    let creating_dir1 = regex::Regex::new("(?m)^install: creating directory.*dir1'$").unwrap();
    let creating_nodir23 =
        regex::Regex::new(r"(?m)^install: creating directory.*no-dir[23]'$").unwrap();

    scene
        .ucmd()
        .arg("-Dv")
        .arg(source)
        .arg(at.plus(target))
        .succeeds()
        .stdout_matches(&creating_nodir23)
        .stdout_does_not_match(&creating_dir1)
        .no_stderr();

    assert!(at.file_exists(target));
}

#[test]
fn test_install_creating_leading_dirs_with_single_source_and_target_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source1 = "source_file_1";
    let target_dir = "missing_target_dir/";

    at.touch(source1);

    // installing a single file into a missing directory will fail, when -D is used w/o -t parameter
    scene
        .ucmd()
        .arg("-D")
        .arg(source1)
        .arg(at.plus(target_dir))
        .fails()
        .stderr_contains("missing_target_dir/': Not a directory");

    assert!(!at.dir_exists(target_dir));

    scene
        .ucmd()
        .arg("-D")
        .arg(source1)
        .arg("-t")
        .arg(at.plus(target_dir))
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(format!("{target_dir}/{source1}")));
}

#[test]
fn test_install_creating_leading_dirs_with_multiple_sources_and_target_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source1 = "source_file_1";
    let source2 = "source_file_2";
    let target_dir = "missing_target_dir";

    at.touch(source1);
    at.touch(source2);

    // installing multiple files into a missing directory will fail, when -D is used w/o -t parameter
    scene
        .ucmd()
        .arg("-D")
        .arg(source1)
        .arg(source2)
        .arg(at.plus(target_dir))
        .fails()
        .stderr_contains("missing_target_dir': No such file or directory");

    assert!(!at.dir_exists(target_dir));

    scene
        .ucmd()
        .arg("-D")
        .arg(source1)
        .arg(source2)
        .arg("-t")
        .arg(at.plus(target_dir))
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(target_dir));
}

#[test]
fn test_install_creating_leading_dir_fails_on_long_name() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "create_leading_test_file";
    let target = format!("{}/test_file", "d".repeat(libc::PATH_MAX as usize + 1));

    at.touch(source);

    scene
        .ucmd()
        .arg("-D")
        .arg(source)
        .arg(at.plus(target.as_str()))
        .fails()
        .stderr_contains("cannot create directory");
}

#[test]
fn test_install_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "target_dir";
    let file1 = "source_file1";
    let file2 = "source_file2";

    at.touch(file1);
    at.touch(file2);
    at.mkdir(dir);
    ucmd.arg(file1)
        .arg(file2)
        .arg(format!("--target-directory={dir}"))
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
    assert!(at.file_exists(format!("{dir}/{file1}")));
    assert!(at.file_exists(format!("{dir}/{file2}")));
}

#[test]
#[cfg(target_os = "linux")]
fn test_install_non_utf8_dir() {
    use std::os::unix::ffi::OsStrExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let dir = std::ffi::OsStr::from_bytes(b"target_dir_\xFF\xFE");
    let file = "source";

    at.touch(file);
    fs::create_dir(at.plus(dir)).unwrap();

    ucmd.arg(file)
        .arg("--target-directory")
        .arg(dir)
        .succeeds()
        .no_output();

    assert!(at.plus(dir).join(file).exists());
}

// test backup functionality
#[rstest]
#[case::short(&["-b"], Some("~"))]
#[case::long(&["--backup"], Some("~"))]
#[case::suffix(&["-b", "--suffix=super-suffix-of-the-century"], Some("super-suffix-of-the-century"))]
#[case::suffix_implies_backup(&["--suffix=super-suffix-of-the-century"], Some("super-suffix-of-the-century"))]
#[case::suffix_hyphen_value(&["-b", "--suffix=-v"], Some("-v"))]
#[case::empty_suffix(&["-b", "--suffix="], Some("~"))]
#[case::numbered_t(&["--backup=t"], Some(".~1~"))]
#[case::numbered(&["--backup=numbered"], Some(".~1~"))]
#[case::existing(&["--backup=existing"], Some("~"))]
#[case::nil(&["--backup=nil"], Some("~"))]
#[case::simple(&["--backup=simple"], Some("~"))]
#[case::never(&["--backup=never"], Some("~"))]
#[case::none(&["--backup=none"], None)]
#[case::off(&["--backup=off"], None)]
fn test_install_backup_control(#[case] args: &[&str], #[case] backup_suffix: Option<&str>) {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "source";
    let dest = "dest";

    at.write(source, "new");
    at.write(dest, "old");
    ucmd.args(args).arg(source).arg(dest).succeeds().no_output();

    assert_eq!(at.read(source), "new");
    assert_eq!(at.read(dest), "new");
    match backup_suffix {
        Some(suffix) => assert_eq!(at.read(format!("{dest}{suffix}")), "old"),
        None => assert!(!at.file_exists(format!("{dest}~"))),
    }
}

// The destination is only reported as removed when it is not backed up.
#[rstest]
#[case::simple(&["-b", "source", "dest"], "'source' -> 'dest' (backup: 'dest~')\n")]
#[case::numbered(&["--backup=numbered", "source", "dest"], "'source' -> 'dest' (backup: 'dest.~1~')\n")]
#[case::target_dir(&["-b", "-t", "dir", "source"], "'source' -> 'dir/source' (backup: 'dir/source~')\n")]
#[case::none(&["--backup=none", "source", "dest"], "removed 'dest'\n'source' -> 'dest'\n")]
fn test_install_verbose_backup(#[case] args: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("source", "new");
    at.write("dest", "old");
    at.write("dir/source", "old");
    ucmd.arg("-v").args(args).succeeds().stdout_only(expected);
}

// The long --backup option takes an optional value, so it is checked
// separately from '-b' when the last operand is a directory.
#[rstest]
#[case::short("-b")]
#[case::long("--backup")]
fn test_install_backup_file_to_dir(#[case] backup_arg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_install_simple_backup_file_a";
    let dest_dir = "test_install_dest/";
    let expect = format!("{dest_dir}{file}");

    at.touch(file);
    at.mkdir(dest_dir);
    at.touch(&expect);
    ucmd.arg(backup_arg)
        .arg(file)
        .arg(dest_dir)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));
    assert!(at.file_exists(&expect));
    assert!(at.file_exists(format!("{expect}~")));
}

#[rstest]
#[case::single(&["a.conf"])]
#[case::multiple(&["a.conf", "b.conf"])]
fn test_install_backup_files_to_own_dir(#[case] files: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    for &file in files {
        at.write(file, &format!("current {file}"));
        at.write(format!("{file}~"), &format!("previous {file}"));
    }

    let result = ucmd.arg("-b").args(files).arg(".").fails_with_code(1);

    for &file in files {
        result.stderr_contains(format!("'{file}' and './{file}' are the same file"));
        assert_eq!(at.read(file), format!("current {file}"));
        assert_eq!(at.read(format!("{file}~")), format!("previous {file}"));
    }
}

#[test]
#[cfg(not(target_os = "android"))] // The Android test filesystem does not support hard links.
fn test_install_backup_hard_link_in_other_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dest");
    at.write("file", "contents");
    at.hard_link("file", "dest/file");

    ucmd.args(&["-b", "file", "dest"]).succeeds().no_output();
    assert_eq!(at.read("dest/file"), "contents");
    at.write("file", "changed");
    assert_eq!(at.read("dest/file~"), "changed");
    assert_eq!(at.read("dest/file"), "contents");
}

#[rstest]
#[case::simple("-b", "~")]
#[case::numbered("--backup=numbered", ".~1~")]
fn test_install_backup_dangling_symlink(#[case] backup_arg: &str, #[case] suffix: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source", "new");
    at.symlink_file("missing-target", "dest");

    ucmd.arg(backup_arg)
        .arg("source")
        .arg("dest")
        .succeeds()
        .no_output();

    assert_eq!(at.read("dest"), "new");
    assert!(at.is_symlink(format!("dest{suffix}")));
    assert_eq!(at.resolve_link(format!("dest{suffix}")), "missing-target");
}

#[rstest]
#[case::short(&["-b", "keys", "dest/"])]
#[case::no_slash(&["-b", "keys", "dest"])]
#[case::numbered(&["--backup=numbered", "keys", "dest/"])]
#[case::suffix(&["-S", ".bak", "keys", "dest/"])]
#[case::target_dir(&["-b", "-t", "dest", "keys"])]
#[case::create_leading(&["-b", "-D", "keys", "dest/"])]
fn test_install_backup_refuses_to_replace_directory(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("keys", "new");
    at.mkdir_all("dest/keys");
    at.touch("dest/keys/keep");

    ucmd.args(args)
        .fails_with_code(1)
        .stderr_is("install: cannot create regular file 'dest/keys': Is a directory\n");

    assert!(at.dir_exists("dest/keys"));
    assert!(at.file_exists("dest/keys/keep"));
    assert!(!at.file_exists("dest/keys~"));
    assert!(!at.file_exists("dest/keys.~1~"));
    assert!(!at.file_exists("dest/keys.bak"));
}

#[test]
fn test_install_backup_symlink_to_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("link", "new");
    at.mkdir_all("dest/real");
    at.relative_symlink_dir("real", "dest/link");

    ucmd.args(&["-b", "link", "dest/"]).succeeds().no_stderr();

    assert_eq!(at.read("dest/link"), "new");
    assert_eq!(at.resolve_link("dest/link~"), "real");
    assert!(at.dir_exists("dest/real"));
}

#[test]
fn test_install_backup_custom_suffix_via_env() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_a = "test_install_backup_custom_suffix_file_a";
    let file_b = "test_install_backup_custom_suffix_file_b";
    let suffix = "super-suffix-of-the-century";

    at.touch(file_a);
    at.touch(file_b);
    scene
        .ucmd()
        .arg("-b")
        .env("SIMPLE_BACKUP_SUFFIX", suffix)
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));
    assert!(at.file_exists(format!("{file_b}{suffix}")));
}

#[test]
fn test_install_backup_error_includes_cause() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("source");
    at.touch("target");
    at.mkdir("target.backup");
    let error = strip_errno(&fs::rename(at.plus("target"), at.plus("target.backup")).unwrap_err());

    ucmd.env("SIMPLE_BACKUP_SUFFIX", ".backup")
        .args(&["--backup", "source", "target"])
        .fails()
        .stderr_is(format!("install: cannot backup 'target': {error}\n"));
}

#[uutests::wasi_ignore(NoUnixDomainSockets)]
#[rstest]
#[case::ordinary("-b")]
#[case::create_leading("-Db")]
fn test_install_restores_backup_on_open_error(#[case] options: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mksocket("source");
    at.mkdir("bin");
    at.write("bin/dest", "original");
    at.set_mode("bin/dest", 0o751);
    let error = strip_errno(&fs::File::open(at.plus("source")).unwrap_err());

    ucmd.args(&[options, "source", "bin/dest"])
        .fails_with_code(1)
        .stderr_contains(error);

    assert_eq!(at.read("bin/dest"), "original");
    assert_eq!(at.metadata("bin/dest").mode() & 0o777, 0o751);
    assert!(!at.file_exists("bin/dest~"));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(NoRlimitSetrlimitSupport)]
#[rstest]
#[case::ordinary("-b")]
#[case::create_leading("-Db")]
fn test_install_restores_backup_on_partial_write(#[case] options: &str) {
    use rlimit::Resource;

    const LIMIT: u64 = 1024;
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("bin");
    at.write("bin/dest", "original");
    at.set_mode("bin/dest", 0o751);

    // A pipe source forces a write even on filesystems that support reflinks.
    ucmd.args(&[options, "/dev/fd/0", "bin/dest"])
        .pipe_in(vec![b'x'; 2 * LIMIT as usize])
        // The file-size limit would also truncate a shared LLVM coverage profile.
        .env("LLVM_PROFILE_FILE", "/dev/null")
        .limit(Resource::FSIZE, LIMIT, LIMIT)
        .ignore_sigxfsz()
        .fails_with_code(1)
        .stderr_contains("File too large");

    assert_eq!(at.read("bin/dest"), "original");
    assert_eq!(at.metadata("bin/dest").mode() & 0o777, 0o751);
    assert!(!at.file_exists("bin/dest~"));
}

#[rstest]
#[case::existing("--backup=existing")]
#[case::nil("--backup=nil")]
fn test_install_backup_numbered_if_existing_backup(#[case] backup_arg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_install_backup_numbering_file_a";
    let file_b = "test_install_backup_numbering_file_b";
    let file_b_backup = "test_install_backup_numbering_file_b.~1~";

    at.touch(file_a);
    at.touch(file_b);
    at.touch(file_b_backup);
    ucmd.arg(backup_arg)
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));
    assert!(at.file_exists(file_b_backup));
    assert!(at.file_exists(format!("{file_b}.~2~")));
}

#[test]
fn test_install_missing_arguments() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let no_target_dir = "no-target_dir";

    scene
        .ucmd()
        .fails_with_code(1)
        .usage_error("missing file operand");

    scene
        .ucmd()
        .arg("-D")
        .arg(format!("-t {no_target_dir}"))
        .fails()
        .usage_error("missing file operand");
    assert!(!at.dir_exists(no_target_dir));
}

#[test]
fn test_install_missing_destination() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_1 = "source_file1";
    let dir_1 = "source_dir1";

    at.touch(file_1);
    at.mkdir(dir_1);

    // will fail and also print some info on correct usage
    scene
        .ucmd()
        .arg(file_1)
        .fails()
        .usage_error(format!("missing destination file operand after '{file_1}'"));

    // GNU's install will check for correct num of arguments and then fail
    // and it does not recognize, that the source is not a file but a directory.
    scene
        .ucmd()
        .arg(dir_1)
        .fails()
        .usage_error(format!("missing destination file operand after '{dir_1}'"));
}

#[test]
fn test_install_dir_dot() {
    // To match tests/install/d-slashdot.sh
    let scene = TestScenario::new(util_name!());

    scene.ucmd().arg("-d").arg("dir1/.").succeeds();
    scene.ucmd().arg("-d").arg("dir2/..").succeeds();
    // Tests that we don't have dir3/. in the output
    // but only 'dir3'
    scene
        .ucmd()
        .arg("-d")
        .arg("dir3/.")
        .arg("-v")
        .succeeds()
        .stdout_contains("creating directory 'dir3'");
    scene
        .ucmd()
        .arg("-d")
        .arg("dir4/./cal")
        .arg("-v")
        .succeeds()
        .stdout_contains("creating directory 'dir4/./cal'");
    scene
        .ucmd()
        .arg("-d")
        .arg("dir5/./cali/.")
        .arg("-v")
        .succeeds()
        .stdout_contains("creating directory 'dir5/cali'");
    scene
        .ucmd()
        .arg("-d")
        .arg("dir6/./")
        .arg("-v")
        .succeeds()
        .stdout_contains("creating directory 'dir6'");

    let at = &scene.fixtures;

    assert!(at.dir_exists("dir1"));
    assert!(at.dir_exists("dir2"));
    assert!(at.dir_exists("dir3"));
    assert!(at.dir_exists("dir4/cal"));
    assert!(at.dir_exists("dir5/cali"));
    assert!(at.dir_exists("dir6"));
}

#[test]
fn test_install_dir_with_existing_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let newdir1 = "newdir1";
    let existing_file = "existing_file";
    let newdir2 = "newdir2";
    at.touch(existing_file);

    scene
        .ucmd()
        .arg("-d")
        .arg(newdir1)
        .arg(existing_file)
        .arg(newdir2)
        .fails()
        .stderr_contains("cannot create directory 'existing_file': File exists");

    assert!(at.dir_exists(newdir1));
    assert!(!at.dir_exists(existing_file));
    assert!(at.dir_exists(newdir2));
}

#[test]
fn test_install_dir_with_multiple_existing_files() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file1 = "file1";
    let file2 = "file2";

    at.touch(file1);
    at.touch(file2);

    scene
        .ucmd()
        .arg("-d")
        .arg(file1)
        .arg(file2)
        .fails()
        .stderr_contains("cannot create directory 'file1': File exists")
        .stderr_contains("cannot create directory 'file2': File exists");

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
}

#[test]
fn test_install_dir_req_verbose() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_1 = "source_file1";
    at.touch(file_1);
    scene
        .ucmd()
        .arg("-Dv")
        .arg(file_1)
        .arg("sub3/a/b/c/file")
        .succeeds()
        .stdout_contains("install: creating directory 'sub3'\ninstall: creating directory 'sub3/a'\ninstall: creating directory 'sub3/a/b'\ninstall: creating directory 'sub3/a/b/c'\n'source_file1' -> 'sub3/a/b/c/file'");

    scene
        .ucmd()
        .arg("-t")
        .arg("sub4/a")
        .arg("-Dv")
        .arg(file_1)
        .succeeds()
        .stdout_contains("install: creating directory 'sub4'\ninstall: creating directory 'sub4/a'\n'source_file1' -> 'sub4/a/source_file1'");

    at.mkdir("sub5");
    scene
        .ucmd()
        .arg("-Dv")
        .arg(file_1)
        .arg("sub5/a/b/c/file")
        .succeeds()
        .stdout_contains("install: creating directory 'sub5/a'\ninstall: creating directory 'sub5/a/b'\ninstall: creating directory 'sub5/a/b/c'\n'source_file1' -> 'sub5/a/b/c/file'");
}

#[rstest]
#[case::nested(&["a/b"], "install: creating directory 'a'\ninstall: creating directory 'a/b'\n")]
#[case::existing_parent(&["dir/b/c"], "install: creating directory 'dir/b'\ninstall: creating directory 'dir/b/c'\n")]
#[case::several(&["x", "y/z"], "install: creating directory 'x'\ninstall: creating directory 'y'\ninstall: creating directory 'y/z'\n")]
#[case::dot_and_slashes(&["p/./q", "r//s"], "install: creating directory 'p'\ninstall: creating directory 'p/./q'\ninstall: creating directory 'r'\ninstall: creating directory 'r//s'\n")]
#[case::existing(&["dir"], "")]
fn test_install_dir_verbose(#[case] dirs: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(&["-d", "-v"])
        .args(dirs)
        .succeeds()
        .stdout_only(expected);
}

#[test]
fn test_install_chown_file_invalid() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_1 = "source_file1";
    at.touch(file_1);

    scene
        .ucmd()
        .arg("-o")
        .arg("test_invalid_user")
        .arg(file_1)
        .arg("target_file1")
        .fails()
        .stderr_contains("install: invalid user: 'test_invalid_user'");

    scene
        .ucmd()
        .arg("-g")
        .arg("test_invalid_group")
        .arg(file_1)
        .arg("target_file1")
        .fails()
        .stderr_contains("install: invalid group: 'test_invalid_group'");

    scene
        .ucmd()
        .arg("-o")
        .arg("test_invalid_user")
        .arg("-g")
        .arg("test_invalid_group")
        .arg(file_1)
        .arg("target_file1")
        .fails()
        .stderr_contains("install: invalid user: 'test_invalid_user'");

    scene
        .ucmd()
        .arg("-g")
        .arg("test_invalid_group")
        .arg("-o")
        .arg("test_invalid_user")
        .arg(file_1)
        .arg("target_file1")
        .fails()
        .stderr_contains("install: invalid user: 'test_invalid_user'");
}

#[test]
fn test_install_chown_directory_invalid() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("-o")
        .arg("test_invalid_user")
        .arg("-d")
        .arg("dir1/dir2")
        .fails()
        .stderr_contains("install: invalid user: 'test_invalid_user'");

    scene
        .ucmd()
        .arg("-g")
        .arg("test_invalid_group")
        .arg("-d")
        .arg("dir1/dir2")
        .fails()
        .stderr_contains("install: invalid group: 'test_invalid_group'");

    scene
        .ucmd()
        .arg("-o")
        .arg("test_invalid_user")
        .arg("-g")
        .arg("test_invalid_group")
        .arg("-d")
        .arg("dir1/dir2")
        .fails()
        .stderr_contains("install: invalid user: 'test_invalid_user'");

    scene
        .ucmd()
        .arg("-g")
        .arg("test_invalid_group")
        .arg("-o")
        .arg("test_invalid_user")
        .arg("-d")
        .arg("dir1/dir2")
        .fails()
        .stderr_contains("install: invalid user: 'test_invalid_user'");
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_install_compare_option() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let first = "a";
    let second = "b";
    at.touch(first);
    scene
        .ucmd()
        .args(&["-Cv", first, second])
        .succeeds()
        .stdout_contains(format!("'{first}' -> '{second}'"));
    scene
        .ucmd()
        .args(&["-Cv", first, second])
        .succeeds()
        .no_stdout();
    scene
        .ucmd()
        .args(&["-Cv", "-m0644", first, second])
        .succeeds()
        .stdout_contains(format!("removed '{second}'\n'{first}' -> '{second}'"));
    scene
        .ucmd()
        .args(&["-Cv", first, second])
        .succeeds()
        .stdout_contains(format!("removed '{second}'\n'{first}' -> '{second}'"));
    // -C and --preserve-timestamps are no longer mutually exclusive
    scene
        .ucmd()
        .args(&["-C", "--preserve-timestamps", first, second])
        .succeeds()
        .no_output();
    scene
        .ucmd()
        .args(&["-C", "--strip", "--strip-program=echo", first, second])
        .fails_with_code(1)
        .stderr_contains("Options --compare and --strip are mutually exclusive");
}

#[test]
fn test_install_strip_with_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .ucmd()
        .args(&["-d", "-s", "newdir"])
        .fails_with_code(1); // clap's error message
    assert!(!at.dir_exists("newdir"));
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_install_compare_basic() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "source_file";
    let dest = "dest_file";

    at.write(source, "test content");

    // First install should copy
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source, dest])
        .succeeds()
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Second install with same mode should be no-op (compare works)
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source, dest])
        .succeeds()
        .no_stdout();

    // Test that compare works correctly when content actually differs
    let source2 = "source2";
    at.write(source2, "different content");

    scene
        .ucmd()
        .args(&["-Cv", "-m644", source2, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source2}' -> '{dest}'"));

    // Second install should be no-op since content is now identical
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source2, dest])
        .succeeds()
        .no_stdout();
}

#[test]
#[cfg(not(any(target_os = "openbsd", target_os = "freebsd")))]
fn test_install_compare_special_mode_bits() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "source_file";
    let dest = "dest_file";

    at.write(source, "test content");

    // Special mode bits - setgid (tests the core bug fix)
    // When setgid bit is set, -C should be ignored (always copy)
    // This tests the bug where b.specified_mode.unwrap_or(0) was used instead of b.mode()
    scene
        .ucmd()
        .args(&["-Cv", "-m2755", source, dest])
        .succeeds()
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Second install with same setgid mode should ALSO copy (not skip)
    // because -C option should be ignored when special mode bits are present
    scene
        .ucmd()
        .args(&["-Cv", "-m2755", source, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Special mode bits - setuid
    scene
        .ucmd()
        .args(&["-Cv", "-m4755", source, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Second install with setuid should also copy
    scene
        .ucmd()
        .args(&["-Cv", "-m4755", source, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Special mode bits - sticky bit
    scene
        .ucmd()
        .args(&["-Cv", "-m1755", source, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Second install with sticky bit should also copy
    scene
        .ucmd()
        .args(&["-Cv", "-m1755", source, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Back to normal mode - compare should work again
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source, dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Second install with normal mode should be no-op
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source, dest])
        .succeeds()
        .no_stdout();
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_install_compare_group_ownership() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "source_file";
    let dest = "dest_file";

    at.write(source, "test content");

    let user_group = std::process::Command::new("id")
        .arg("-nrg")
        .output()
        .map_or_else(
            |_| "users".to_string(),
            |output| String::from_utf8_lossy(&output.stdout).trim().to_string(),
        ); // fallback group name

    // Install with explicit group
    scene
        .ucmd()
        .args(&["-Cv", "-m664", "-g", &user_group, source, dest])
        .succeeds()
        .stdout_contains(format!("'{source}' -> '{dest}'"));

    // Install without group - this should detect that no copy is needed
    // because the file already has the correct group (user's group)
    scene
        .ucmd()
        .args(&["-Cv", "-m664", source, dest])
        .succeeds()
        .no_stdout(); // Should be no-op if group ownership logic is correct
}

#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_install_compare_symlink_handling() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "source_file";
    let symlink_dest = "symlink_dest";
    let target_file = "target_file";

    at.write(source, "test content");
    at.write(target_file, "test content"); // Same content to test that symlinks are always replaced
    at.symlink_file(target_file, symlink_dest);

    // Create a symlink as destination pointing to a different file - should always be replaced
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source, symlink_dest])
        .succeeds()
        .stdout_contains("removed")
        .stdout_contains(format!("'{source}' -> '{symlink_dest}'"));

    // Even if content would be the same, symlink destination should be replaced
    // Now symlink_dest is a regular file, so compare should work normally
    scene
        .ucmd()
        .args(&["-Cv", "-m644", source, symlink_dest])
        .succeeds()
        .no_stdout(); // Now it's a regular file, so compare should work
}

#[test]
// Matches part of tests/install/basic-1
fn test_t_exist_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source1 = "file";
    let target_dir = "sub4/";
    let target_file = "sub4/file_exists";

    at.touch(source1);
    at.mkdir(target_dir);
    at.touch(target_file);

    scene
        .ucmd()
        .arg("-t")
        .arg(target_file)
        .arg("-Dv")
        .arg(source1)
        .fails()
        .stderr_contains("failed to access 'sub4/file_exists': Not a directory");
}

#[test]
fn test_target_file_ends_with_slash() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source = "source_file";
    let target_dir = "dir";
    let target_file = "dir/target_file";
    let target_file_slash = format!("{target_file}/");

    at.touch(source);
    at.mkdir(target_dir);
    at.touch(target_file);

    scene
        .ucmd()
        .arg("-t")
        .arg(target_file_slash)
        .arg("-D")
        .arg(source)
        .fails()
        .stderr_contains("failed to access 'dir/target_file/': Not a directory");
}

/// Without `-D`, a `-t` target that is not a directory is refused, even with a
/// single source, rather than installed over or created as a file.
#[test]
fn test_install_target_dir_not_a_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("source", "new");
    at.write("regular", "old");
    at.symlink_file("nowhere", "dangling");

    for (target, reason) in [
        ("regular", "Not a directory"),
        ("dangling", "No such file or directory"),
        ("missing", "No such file or directory"),
    ] {
        scene
            .ucmd()
            .args(&["-t", target, "source"])
            .fails()
            .stderr_only(format!("install: failed to access '{target}': {reason}\n"));
    }
    assert_eq!(at.read("regular"), "old");
    assert!(at.is_symlink("dangling"));
    assert!(!at.file_exists("missing"));
}

#[test]
fn test_install_unusable_target_diagnostics() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("source", "new");
    at.write("other", "other source");
    at.write("regular", "old");

    for (args, message) in [
        (
            vec!["source", "other", "regular"],
            "target 'regular': Not a directory",
        ),
        (
            vec!["source", "other", "missing"],
            "target 'missing': No such file or directory",
        ),
        (
            vec!["source", "regular/"],
            "cannot stat 'regular/': Not a directory",
        ),
        (
            vec!["source", "missing/"],
            "cannot create regular file 'missing/': Not a directory",
        ),
        (
            vec!["source", "missing/sub/"],
            "cannot create regular file 'missing/sub/': No such file or directory",
        ),
        (
            vec!["-D", "-t", "regular/sub", "source"],
            "failed to access 'regular/sub': Not a directory",
        ),
    ] {
        scene
            .ucmd()
            .args(&args)
            .fails_with_code(1)
            .stderr_only(format!("install: {message}\n"));
    }
    assert_eq!(at.read("source"), "new");
    assert_eq!(at.read("other"), "other source");
    assert_eq!(at.read("regular"), "old");
    assert!(!at.dir_exists("missing"));
    assert!(!at.file_exists("missing"));
}

#[test]
fn test_install_root_combined() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");
    at.touch("c");

    let run_and_check = |args: &[&str], target: &str, expected_uid: u32, expected_gid: u32| {
        if let Ok(result) = run_ucmd_as_root(&ts, args) {
            result.success();
            assert!(at.file_exists(target));

            let metadata = fs::metadata(at.plus(target)).unwrap();
            assert_eq!(metadata.uid(), expected_uid);
            assert_eq!(metadata.gid(), expected_gid);
        } else {
            print!("Test skipped; requires root user");
        }
    };

    run_and_check(&["-Cv", "-o1", "-g1", "a", "b"], "b", 1, 1);
    run_and_check(&["-Cv", "-o2", "-g1", "a", "b"], "b", 2, 1);
    run_and_check(&["-Cv", "-o2", "-g2", "a", "b"], "b", 2, 2);
    // Without -o, -C must still give the file to the invoker.
    run_and_check(&["-Cv", "-g2", "a", "b"], "b", 0, 2);

    run_and_check(&["-Cv", "-o2", "c", "d"], "d", 2, 0);
    // -o alone must compare against that owner, so nothing is copied again.
    if let Ok(result) = run_ucmd_as_root(&ts, &["-Cv", "-o2", "c", "d"]) {
        result.success().no_stdout();
    }
    run_and_check(&["-Cv", "c", "d"], "d", 0, 0);
    run_and_check(&["-Cv", "c", "d"], "d", 0, 0);
}

#[test]
fn test_install_from_fifo() {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::thread;

    let pipe_name = "pipe";
    let target_name = "target";
    let test_string = "Hello, world!\n";

    let s = TestScenario::new(util_name!());
    s.fixtures.mkfifo(pipe_name);
    assert!(s.fixtures.is_fifo(pipe_name));

    let proc = s.ucmd().arg(pipe_name).arg(target_name).run_no_wait();

    let pipe_path = s.fixtures.plus(pipe_name);
    let thread = thread::spawn(move || {
        let mut pipe = OpenOptions::new()
            .write(true)
            .create(false)
            .open(pipe_path)
            .unwrap();
        pipe.write_all(test_string.as_bytes()).unwrap();
    });

    proc.wait().unwrap();
    thread.join().unwrap();

    assert!(s.fixtures.file_exists(target_name));
    assert_eq!(s.fixtures.read(target_name), test_string);
}

#[rstest::rstest]
#[case::fd("/dev/fd/0")]
#[cfg_attr(
    target_os = "android",
    ignore = "/dev/stdin is not available on Android"
)]
#[case::stdin("/dev/stdin")]
fn test_install_from_stdin(
    #[case] source: &str,
    #[values(false, true)] target_exists: bool,
    #[values(false, true)] backup: bool,
    #[values(false, true)] create_leading: bool,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    let target = "dir/target";
    let test_string = "Hello, World!\n";
    at.mkdir("dir");
    if target_exists {
        at.write(target, "old content");
    }
    if backup {
        ucmd.arg("--backup=simple");
    }
    if create_leading {
        ucmd.arg("-D");
    }
    ucmd.arg(source)
        .arg(target)
        .pipe_in(test_string)
        .succeeds()
        .no_stderr();

    assert_eq!(at.read(target), test_string);
    assert_eq!(at.metadata(target).mode() & 0o777, 0o755);
    if backup && target_exists {
        assert_eq!(at.read("dir/target~"), "old content");
    } else {
        assert!(!at.file_exists("dir/target~"));
    }
}

#[test]
fn test_install_failing_copy_file_to_target_contain_subdir_with_same_name() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let dir1 = "dir1";

    at.touch(file);
    at.mkdir_all(format!("{dir1}/{file}"));
    ucmd.arg(file)
        .arg(dir1)
        .fails()
        .stderr_contains("cannot overwrite directory");
}

#[test]
fn test_install_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";

    at.touch(file);
    ucmd.arg(file)
        .arg(".")
        .fails()
        .stderr_contains("'file' and './file' are the same file");
}

#[test]
fn test_install_symlink_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let target_dir = "target_dir";
    let target_link = "target_link";

    at.mkdir(target_dir);
    at.touch(format!("{target_dir}/{file}"));
    at.symlink_file(target_dir, target_link);
    ucmd.arg(format!("{target_dir}/{file}"))
        .arg(target_link)
        .fails()
        .stderr_contains(format!(
            "'{target_dir}/{file}' and '{target_link}/{file}' are the same file"
        ));
}

#[rstest]
#[case::plain(&["a", "e"], "e", "a", false)]
#[case::compare(&["-C", "a", "e"], "e", "a", false)]
#[case::backup(&["-b", "a", "e"], "e", "a", true)]
#[case::target_dir(&["-t", "d", "a"], "d/a", "../a", false)]
#[case::dir_operand(&["a", "d"], "d/a", "../a", false)]
#[case::create_leading(&["-D", "a", "d/a"], "d/a", "../a", false)]
#[case::chain(&["a", "f"], "f", "e", false)]
fn test_install_replaces_symlink_to_source(
    #[case] args: &[&str],
    #[case] dest: &str,
    #[case] link_target: &str,
    #[case] backup: bool,
) {
    // The link is removed before writing, so the source is never touched.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "data");
    at.mkdir("d");
    at.relative_symlink_file("a", "e");
    if dest != "e" {
        at.relative_symlink_file(link_target, dest);
    }
    ucmd.args(&["-m644"]).args(args).succeeds().no_output();
    assert!(!at.is_symlink(dest));
    assert_eq!(at.read(dest), "data");
    assert_eq!(at.read("a"), "data");
    if backup {
        assert!(at.is_symlink("e~"));
    }
}

#[test]
fn test_install_symlink_source_to_dest_is_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "data");
    at.relative_symlink_file("a", "e");
    ucmd.args(&["e", "a"])
        .fails()
        .stderr_contains("'e' and 'a' are the same file");
    assert_eq!(at.read("a"), "data");
    assert!(at.is_symlink("e"));
}

#[test]
fn test_install_create_leading_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";

    at.write(file, "content");
    ucmd.arg("-D")
        .arg(file)
        .arg(file)
        .fails()
        .stderr_contains("'file' and 'file' are the same file");
    assert_eq!(at.read(file), "content");
}

#[test]
fn test_install_create_leading_symlink_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let target_dir = "target_dir";
    let target_link = "target_link";

    at.mkdir(target_dir);
    at.write(format!("{target_dir}/{file}"), "content");
    at.symlink_file(target_dir, target_link);
    ucmd.arg("-D")
        .arg(format!("{target_dir}/{file}"))
        .arg(format!("{target_link}/{file}"))
        .fails()
        .stderr_contains(format!(
            "'{target_dir}/{file}' and '{target_link}/{file}' are the same file"
        ));
    assert_eq!(at.read(format!("{target_dir}/{file}")), "content");
}

#[test]
fn test_install_no_target_directory_failing_cannot_overwrite() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "file";
    let dir = "dir";

    at.touch(file);
    at.mkdir(dir);
    scene
        .ucmd()
        .arg("-T")
        .arg(file)
        .arg(dir)
        .fails()
        .stderr_contains("cannot overwrite directory 'dir' with non-directory");

    assert!(!at.dir_exists("dir/file"));
}

#[test]
fn test_install_no_target_directory_overwrite_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "file";
    let dest = "dest";

    at.touch(file);
    scene.ucmd().arg("-T").arg(file).arg(dest).succeeds();
    scene.ucmd().arg("-T").arg(file).arg(dest).succeeds();

    assert!(!at.dir_exists("dir/file"));
}

#[test]
fn test_install_no_target_directory_failing_omitting_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir1 = "dir1";
    let dir2 = "dir2";

    at.mkdir(dir1);
    at.mkdir(dir2);
    scene
        .ucmd()
        .arg("-T")
        .arg(dir1)
        .arg(dir2)
        .fails()
        .stderr_contains("omitting directory 'dir1'");
}

#[test]
fn test_install_no_target_directory_creating_leading_dirs_with_single_source_and_target_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source1 = "file";
    let target_dir = "missing_target_dir/";

    at.touch(source1);

    // installing a single file into a missing directory will fail, when -D is used w/o -t parameter
    scene
        .ucmd()
        .arg("-TD")
        .arg(source1)
        .arg(at.plus(target_dir))
        .fails()
        .stderr_contains("missing_target_dir/': Not a directory");

    assert!(!at.dir_exists(target_dir));
}

#[test]
fn test_install_no_target_directory_failing_combine_with_target_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "file";
    let dir1 = "dir1";

    at.touch(file);
    at.mkdir(dir1);
    scene
        .ucmd()
        .arg("-T")
        .arg(file)
        .arg("-t")
        .arg(dir1)
        .fails()
        .stderr_contains(
            "Options --target-directory and --no-target-directory are mutually exclusive",
        );
}

#[rstest]
#[case::different(&["-t", "d1", "-t", "d2"])]
#[case::same(&["-t", "d1", "-t", "d1"])]
#[case::long(&["--target-directory=d1", "-t", "d2"])]
#[case::missing_first(&["-t", "missing", "-t", "d2"])]
#[case::no_target_directory(&["-T", "-t", "d1", "-t", "d2"])]
fn test_install_multiple_target_directories(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.mkdir("d1");
    at.mkdir("d2");
    ucmd.args(args)
        .arg("f")
        .fails_with_code(1)
        .stderr_only("install: multiple target directories specified\n");
    assert!(!at.file_exists("d1/f"));
    assert!(!at.file_exists("d2/f"));
}

#[test]
fn test_install_no_target_directory_failing_usage_with_target_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "file";

    at.touch(file);
    scene
        .ucmd()
        .arg("-T")
        .arg(file)
        .arg("-t")
        .fails()
        .stderr_contains(
            "a value is required for '--target-directory <DIRECTORY>' but none was supplied",
        )
        .stderr_contains("For more information, try '--help'");
}

#[rstest]
#[case::short(&["-d", "-t", "dir", "newdir"])]
#[case::reversed(&["-t", "dir", "-d", "newdir"])]
#[case::clustered(&["-dt", "dir", "newdir"])]
#[case::long(&["--directory", "--target-directory=dir", "newdir"])]
fn test_install_target_directory_with_directory(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(args).fails_with_code(1); // clap's error message
    assert!(!at.dir_exists("newdir"));
    assert!(!at.dir_exists("dir/newdir"));
}

#[test]
fn test_install_no_target_multiple_sources_and_target_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file1 = "file1";
    let file2 = "file2";
    let dir1 = "dir1";
    let dir2 = "dir2";

    at.touch(file1);
    at.touch(file2);
    at.mkdir(dir1);
    at.mkdir(dir2);

    // installing multiple files into a missing directory will fail, when -D is used w/o -t parameter
    scene
        .ucmd()
        .arg("-T")
        .arg(file1)
        .arg(file2)
        .arg(dir1)
        .fails()
        .stderr_contains("extra operand 'dir1'")
        .stderr_contains("[OPTION]... [FILE]...");

    scene
        .ucmd()
        .arg("-T")
        .arg(file1)
        .arg(file2)
        .arg(dir1)
        .arg(dir2)
        .fails()
        .stderr_contains("extra operand 'dir1'")
        .stderr_contains("[OPTION]... [FILE]...");
}

#[test]
fn test_install_no_target_basic() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let dir = "dir";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg("-T")
        .arg(file)
        .arg(format!("{dir}/{file}"))
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file));
    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_context_without_selinux() {
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    if uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is enabled");
        return;
    }

    let warning = "install: warning: ignoring --context; it requires an SELinux-enabled kernel\n";
    for (arg, stderr) in [
        ("--context=con", warning),
        ("--context=", warning),
        ("--context", ""),
        ("-Z", ""),
    ] {
        let scene = TestScenario::new(util_name!());
        scene.fixtures.write("source", "installed data");
        scene
            .ucmd()
            .args(&["-D", "source", "parent/file", arg])
            .succeeds()
            .no_stdout()
            .stderr_is(stderr);
        assert_eq!(scene.fixtures.read("parent/file"), "installed data");

        scene
            .ucmd()
            .args(&["-d", "dir1", "dir2", arg])
            .succeeds()
            .no_stdout()
            .stderr_is(stderr);
        assert!(scene.fixtures.dir_exists("dir1"));
        assert!(scene.fixtures.dir_exists("dir2"));

        // The option must not take the next operand as its value.
        scene
            .ucmd()
            .args(&[arg, "source", "dest"])
            .succeeds()
            .no_stdout()
            .stderr_is(stderr);
        assert_eq!(scene.fixtures.read("dest"), "installed data");
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is not enabled");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let src = "orig";
    at.touch(src);

    let dest = "orig.2";

    let args = ["-Z", "--context=unconfined_u:object_r:user_tmp_t:s0"];
    for arg in args {
        new_ucmd!()
            .arg(arg)
            .arg("-v")
            .arg(at.plus(src))
            .arg(at.plus(dest))
            .succeeds()
            .stdout_contains("orig' -> '");

        // Try to get SELinux context, skip test if getfattr is not available
        let context_value =
            std::panic::catch_unwind(|| get_getfattr_output(&at.plus_as_string(dest)));

        let Ok(context_value) = context_value else {
            println!("Skipping SELinux test: getfattr not available or failed");
            at.remove(at.plus(dest));
            continue;
        };

        assert!(
            context_value.contains("unconfined_u"),
            "Expected 'unconfined_u' not found in getfattr output:\n{context_value}"
        );
        at.remove(at.plus(dest));
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_invalid_args() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is not enabled");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let src = "orig";
    at.touch(src);
    let dest = "orig.2";

    let args = [
        "--context=a",
        "--context=unconfined_u:object_r:user_tmp_t:s0:a",
        "--context=nconfined_u:object_r:user_tmp_t:s0",
    ];
    for arg in args {
        new_ucmd!()
            .arg(arg)
            .arg("-v")
            .arg(at.plus(src))
            .arg(at.plus(dest))
            .fails()
            .stderr_contains("failed to set default file creation");

        at.remove(at.plus(dest));
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is not enabled");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let src = "orig";
    at.touch(src);
    let dest = "orig.2";

    new_ucmd!()
        .arg("-Z")
        .arg("-v")
        .arg(at.plus(src))
        .arg(at.plus(dest))
        .succeeds()
        .stdout_contains("orig' -> '");
    assert!(at.file_exists(dest));
}

// Like GNU, an unusable --context fails before any directory is created.
#[rstest]
#[case::dir(&["-d", "-v", "--context=a", "new/dir"])]
#[case::leading(&["-D", "-v", "--context=a", "source", "new/dir/file"])]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_invalid_context_creates_nothing(#[case] args: &[&str]) {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("source");
    ucmd.args(args).fails_with_code(1).stderr_only(
        "install: failed to set default file creation context to 'a': Invalid argument\n",
    );
    assert!(!at.dir_exists("new"));
}

// Like GNU, an unusable --context fails even when the target directory exists.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_invalid_context_existing_directory() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("existing");
    ucmd.args(&["-d", "--context=a", "existing"])
        .fails_with_code(1)
        .stderr_only(
            "install: failed to set default file creation context to 'a': Invalid argument\n",
        );
}

/// A scene whose `existing` directory has a context of its own, or `None` where
/// SELinux can't be used.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn selinux_scene_with_existing_dir() -> Option<TestScenario> {
    use uucore::selinux::{is_selinux_enabled, set_selinux_security_context};

    if !is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return None;
    }
    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("existing");
    let home_ctx = String::from("unconfined_u:object_r:user_home_t:s0");
    if set_selinux_security_context(&scene.fixtures.plus("existing"), Some(&home_ctx)).is_err() {
        println!("Skipping SELinux test: cannot set a context on the fixture");
        return None;
    }
    Some(scene)
}

// -d --context labels only the directories it creates; an existing target or
// parent keeps its context.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_context_only_on_created_directories() {
    let Some(scene) = selinux_scene_with_existing_dir() else {
        return;
    };
    let at = &scene.fixtures;
    let before = selinux_type(&at.plus("existing"));

    scene
        .ucmd()
        .args(&[
            "-d",
            "--context=unconfined_u:object_r:user_tmp_t:s0",
            "existing/new/deeper",
            "existing",
        ])
        .succeeds();

    assert_eq!(selinux_type(&at.plus("existing")), before);
    for dir in ["existing/new", "existing/new/deeper"] {
        assert_eq!(selinux_type(&at.plus(dir)), "user_tmp_t", "{dir}");
    }
}

// -D --context labels only the leading directories it creates; an existing
// parent keeps its context.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_context_only_on_created_leading_directories() {
    let Some(scene) = selinux_scene_with_existing_dir() else {
        return;
    };
    let at = &scene.fixtures;
    let before = selinux_type(&at.plus("existing"));
    at.write("source", "installed content\n");

    scene
        .ucmd()
        .args(&[
            "-D",
            "--context=unconfined_u:object_r:user_tmp_t:s0",
            "source",
            "existing/leading/deeper/file",
        ])
        .succeeds();

    assert_eq!(selinux_type(&at.plus("existing")), before);
    for path in [
        "existing/leading",
        "existing/leading/deeper",
        "existing/leading/deeper/file",
    ] {
        assert_eq!(selinux_type(&at.plus(path)), "user_tmp_t", "{path}");
    }
    assert_eq!(
        at.read("existing/leading/deeper/file"),
        "installed content\n"
    );
}

/// A dir in target/tmp (with a policy default, unlike /tmp) holding an `etc_t` `parent`,
/// and the type the policy gives a new dir there; `None` where this can't be set up.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn selinux_scene_in_policy_default_dir() -> Option<(TestScenario, tempfile::TempDir, String)> {
    use uucore::selinux::{is_selinux_enabled, set_selinux_security_context};

    if !is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return None;
    }
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    fs::create_dir(dir.path().join("parent")).unwrap();
    let ctx = String::from("root:object_r:etc_t:s0");
    if set_selinux_security_context(&dir.path().join("parent"), Some(&ctx)).is_err() {
        println!("Skipping SELinux test: cannot set a context on the fixture");
        return None;
    }
    let Some(expected) = policy_dir_type(&dir.path().join("parent/reference")) else {
        println!("Skipping SELinux test: cannot set the default context on the fixture");
        return None;
    };
    if expected == "etc_t" {
        println!("Skipping SELinux test: the policy has no default for {dir:?}");
        return None;
    }
    Some((TestScenario::new(util_name!()), dir, expected))
}

#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn selinux_type(path: &std::path::Path) -> String {
    let ctx = uucore::selinux::get_selinux_security_context(path, false).unwrap();
    ctx.split(':').nth(2).unwrap().to_owned()
}

/// The type the policy gives a new directory at `path`, from a reference directory
/// labelled there without install; `None` where that label cannot be set.
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn policy_dir_type(path: &std::path::Path) -> Option<String> {
    fs::create_dir(path).unwrap();
    let labelled = uucore::selinux::set_selinux_security_context(path, None).is_ok();
    let ty = selinux_type(path);
    fs::remove_dir(path).unwrap();
    labelled.then_some(ty)
}

// Like GNU, -d -Z resets an existing target to the policy default.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context_resets_existing_directory() {
    let Some((scene, dir, expected)) = selinux_scene_in_policy_default_dir() else {
        return;
    };
    fs::create_dir(dir.path().join("parent/existing")).unwrap();
    assert_eq!(selinux_type(&dir.path().join("parent/existing")), "etc_t");

    scene
        .ucmd()
        .current_dir(dir.path())
        .args(&["-d", "-Z", "parent/existing"])
        .succeeds();

    assert_eq!(selinux_type(&dir.path().join("parent/existing")), expected);
}

// -Z looks a relative name up by its absolute name, also when its parents are
// created by the same command.
#[rstest]
#[case::dir(&["-d", "-Z", "parent/new/deeper"])]
#[case::leading(&["-D", "-Z", "source", "parent/new/deeper/file"])]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context_relative_name_missing_parents(#[case] args: &[&str]) {
    let Some((scene, dir, expected)) = selinux_scene_in_policy_default_dir() else {
        return;
    };
    fs::write(dir.path().join("source"), "content").unwrap();

    scene.ucmd().current_dir(dir.path()).args(args).succeeds();

    for name in ["parent/new", "parent/new/deeper"] {
        assert_eq!(selinux_type(&dir.path().join(name)), expected, "{name}");
    }
}

// Like GNU, -Z looks up each created directory, not just the last one.
#[rstest]
#[case::dir(&["-d", "-Z", "parent/new/.snapshots/deeper"])]
#[case::leading(&["-D", "-Z", "source", "parent/new/.snapshots/deeper/file"])]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context_per_created_directory(#[case] args: &[&str]) {
    let Some((scene, dir, expected)) = selinux_scene_in_policy_default_dir() else {
        return;
    };
    // Fedora's policy gives `.snapshots` under /home its own type at any depth.
    let snapshots = policy_dir_type(&dir.path().join("parent/.snapshots"));
    let Some(snapshots) = snapshots.filter(|snapshots| *snapshots != expected) else {
        println!("Skipping SELinux test: the policy has no type of its own for .snapshots");
        return;
    };
    fs::write(dir.path().join("source"), "content").unwrap();

    scene.ucmd().current_dir(dir.path()).args(args).succeeds();

    for (name, ty) in [
        ("parent/new", &expected),
        ("parent/new/.snapshots", &snapshots),
        ("parent/new/.snapshots/deeper", &snapshots),
    ] {
        assert_eq!(&selinux_type(&dir.path().join(name)), ty, "{name}");
    }
}

// Like GNU, -Z gives a file the policy's default context.
#[rstest]
#[case::plain(&["-Z", "source", "parent/file"], "parent/file")]
#[case::leading(&["-D", "-Z", "source", "parent/new/file"], "parent/new/file")]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context_file(#[case] args: &[&str], #[case] file: &str) {
    let Some((scene, dir, expected)) = selinux_scene_in_policy_default_dir() else {
        return;
    };
    fs::write(dir.path().join("source"), "content").unwrap();

    scene.ucmd().current_dir(dir.path()).args(args).succeeds();

    assert_eq!(selinux_type(&dir.path().join(file)), expected);
}

// Where the policy has no default, as under /tmp, -Z leaves a file the label
// the kernel gave it, like GNU.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context_file_without_policy_default() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("source");
    at.touch("plain");
    if !selinux_type(&at.plus("plain")).contains("tmp") {
        println!("Skipping SELinux test: the fixture is not in a tmp directory");
        return;
    }

    ucmd.args(&["-Z", "source", "dest"]).succeeds();

    assert_eq!(
        selinux_type(&at.plus("dest")),
        selinux_type(&at.plus("plain"))
    );
}

#[test]
#[cfg(not(any(target_os = "openbsd", target_os = "freebsd")))]
fn test_install_compare_with_mode_bits() {
    let test_cases = [
        ("4755", "setuid bit", true),
        ("2755", "setgid bit", true),
        ("1755", "sticky bit", true),
        ("7755", "setuid + setgid + sticky bits", true),
        ("755", "permission-only mode", false),
    ];

    for (mode, description, should_warn) in test_cases {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let source = format!("source_file_{mode}");
        let dest = format!("dest_file_{mode}");

        at.write(&source, "test content");

        let mode_arg = format!("--mode={mode}");

        if should_warn {
            scene.ucmd().args(&["-C", &mode_arg, &source, &dest])
                .succeeds()
                .stderr_contains("the --compare (-C) option is ignored when you specify a mode with non-permission bits");
        } else {
            scene
                .ucmd()
                .args(&["-C", &mode_arg, &source, &dest])
                .succeeds()
                .no_stderr();

            // Test second install should be no-op due to -C
            scene
                .ucmd()
                .args(&["-C", &mode_arg, &source, &dest])
                .succeeds()
                .no_stderr();
        }

        assert!(
            at.file_exists(&dest),
            "Failed to create dest file for {description}"
        );
    }
}

#[test]
#[cfg(target_os = "linux")]
fn test_install_non_utf8_paths() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source_filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    let dest_dir = "target_dir";

    fs::write(at.plus(&source_filename), b"test content").unwrap();
    at.mkdir(dest_dir);

    ucmd.arg(&source_filename).arg(dest_dir).succeeds();

    // Test with trailing slash and directory creation (-D flag)
    let (at, mut ucmd) = at_and_ucmd!();
    let source_file = "source.txt";
    let mut target_path = std::ffi::OsString::from_vec(vec![0xFF, 0xFE, b'd', b'i', b'r']);
    target_path.push("/target.txt");

    at.touch(source_file);

    ucmd.arg("-D").arg(source_file).arg(&target_path).succeeds();
}

/// A failed ownership change must not leave the setuid/setgid mode applied.
#[test]
fn test_install_failed_chown_does_not_leave_setuid() {
    // Only meaningful when the chown can actually fail.
    if geteuid().is_root() {
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("src");

    scene
        .ucmd()
        .args(&["-m", "4755", "-o", "root", "src", "dst"])
        .fails();

    if at.file_exists("dst") {
        let mode = at.metadata("dst").permissions().mode() & 0o7777;
        assert_eq!(
            mode & 0o6000,
            0,
            "install left setuid/setgid set ({mode:o}) after the chown failed"
        );
    }

    // The same for a directory created with -d.
    scene
        .ucmd()
        .args(&["-d", "-m", "4755", "-o", "root", "newdir"])
        .fails();

    if at.dir_exists("newdir") {
        let mode = at.metadata("newdir").permissions().mode() & 0o7777;
        assert_eq!(
            mode & 0o6000,
            0,
            "install -d left setuid/setgid set ({mode:o}) after the chown failed"
        );
    }
}

/// The mode must still be applied in full when no ownership change is requested.
#[test]
fn test_install_setuid_mode_applied_without_chown() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("src");

    scene.ucmd().args(&["-m", "4755", "src", "dst"]).succeeds();
    assert_eq!(at.metadata("dst").permissions().mode() & 0o7777, 0o4755);

    scene
        .ucmd()
        .args(&["-d", "-m", "2755", "newdir"])
        .succeeds();
    assert_eq!(at.metadata("newdir").permissions().mode() & 0o7777, 0o2755);
}

#[test]
fn test_install_unprivileged_option_u_skips_chown() {
    // This test only makes sense when not running as root.
    if geteuid().is_root() {
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let src = "source_file";
    let dst_fail = "target_fail";
    let dst_ok = "target_ok";
    at.touch(src);

    // Without -U, attempting to chown to root should fail for an unprivileged user.
    let res = scene.ucmd().args(&["--owner=root", src, dst_fail]).run();

    res.failure();

    // With -U, install should not require elevated privileges for owner/group changes,
    // meaning it should succeed and leave ownership as the current user.
    scene
        .ucmd()
        .args(&["-U", "--owner=root", src, dst_ok])
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(dst_ok));
    assert_eq!(at.metadata(dst_ok).uid(), geteuid().as_raw());
}

#[test]
fn test_install_normal_file_replaces_symlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("source", "new content");
    at.write("sensitive", "important data");

    // Create symlink at destination
    at.symlink_file("sensitive", "dest");

    // Install should replace symlink with normal file (not follow it)
    scene.ucmd().arg("source").arg("dest").succeeds();

    // Verify dest is now a normal file, not a symlink
    assert!(at.file_exists("dest"));
    assert_eq!(at.read("dest"), "new content");

    // Verify sensitive file was NOT modified
    assert_eq!(at.read("sensitive"), "important data");
}

#[test]
fn test_install_d_symlink_in_path_is_followed() {
    // Test that pre-existing symlinks in the path are followed (GNU coreutils behavior).
    // install -D should traverse symlink components rather than replacing them.
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("target");
    at.write("source_file", "test content");

    at.mkdir_all("testdir/a");
    symlink(at.plus("target"), at.plus("testdir/a/b")).unwrap();

    // install -D should follow the symlink and write into the symlink target
    scene
        .ucmd()
        .arg("-D")
        .arg(at.plus("source_file"))
        .arg(at.plus("testdir/a/b/c/file"))
        .succeeds();

    // File must be written through the symlink, i.e. inside the real target dir
    assert!(
        at.plus("target/c/file").exists(),
        "File should be written through the symlink into the real target directory"
    );
    assert_eq!(
        fs::read_to_string(at.plus("target/c/file")).unwrap(),
        "test content"
    );

    // The symlink must not have been replaced with a real directory
    assert!(
        at.plus("testdir/a/b").is_symlink(),
        "Intermediate symlink should be preserved, not replaced with a real directory"
    );
}

#[test]
fn test_install_d_follows_symlink_prefix() {
    // Regression test for: install -D replaces symlink components instead of following them.
    // Reproduces the exact scenario from the bug report: a symlinked install prefix
    // (common in BOSH, Homebrew, Nix, stow) must be followed, not destroyed.
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Simulate: ln -s /tmp/target /tmp/link
    at.mkdir("target");
    symlink(at.plus("target"), at.plus("link")).unwrap();

    at.write("file.txt", "hello");

    // install -D -m 644 file.txt link/subdir/file.txt
    scene
        .ucmd()
        .args(&["-D", "-m", "644"])
        .arg(at.plus("file.txt"))
        .arg(at.plus("link/subdir/file.txt"))
        .succeeds();

    // GNU expected: /tmp/link remains a symlink, file written to /tmp/target/subdir/file.txt
    assert!(
        at.plus("link").is_symlink(),
        "The symlinked prefix must remain a symlink"
    );
    assert!(
        at.plus("target/subdir/file.txt").exists(),
        "File must be written into the real target directory via the symlink"
    );
    assert_eq!(
        fs::read_to_string(at.plus("target/subdir/file.txt")).unwrap(),
        "hello"
    );
}

#[test]
fn test_install_d_dangling_symlink_in_path_errors() {
    // A dangling symlink as a path component must not be silently replaced with a
    // real directory. GNU coreutils errors out in this case; we should too.
    use std::os::unix::fs::symlink;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a symlink pointing to a nonexistent target (dangling)
    symlink(at.plus("nonexistent"), at.plus("dangling")).unwrap();
    assert!(at.plus("dangling").is_symlink());

    at.write("file.txt", "hello");

    // install -D file.txt dangling/subdir/file.txt should fail
    scene
        .ucmd()
        .args(&["-D", "-m", "644"])
        .arg(at.plus("file.txt"))
        .arg(at.plus("dangling/subdir/file.txt"))
        .fails();

    // The dangling symlink must not have been replaced with a real directory
    assert!(
        at.plus("dangling").is_symlink(),
        "Dangling symlink must not be replaced with a real directory"
    );
    assert!(
        !at.plus("nonexistent").exists(),
        "The symlink target must not have been created"
    );
}

#[test]
// The targets with O_PATH or O_SEARCH, as named by the `has_o_path` and
// `has_o_search` cfg aliases in src/uucore/build.rs. Elsewhere install cannot
// anchor on an unreadable directory and fails with EACCES.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "illumos",
    target_os = "solaris",
    target_vendor = "apple"
))]
fn test_install_d_leading_dirs_in_write_only_directory() {
    // mkdir needs write and execute on the parent, not read, so -D must be
    // able to create leading directories inside a directory it cannot read.
    use std::os::unix::fs::PermissionsExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    if geteuid().is_root() {
        println!("Test skipped; root ignores directory permissions");
        return;
    }

    at.write("file.txt", "hello");
    at.mkdir("wx");
    fs::set_permissions(at.plus("wx"), fs::Permissions::from_mode(0o300)).unwrap();

    scene
        .ucmd()
        .args(&["-D", "file.txt", "wx/a/b/file.txt"])
        .succeeds();

    fs::set_permissions(at.plus("wx"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        fs::read_to_string(at.plus("wx/a/b/file.txt")).unwrap(),
        "hello"
    );
}

#[test]
#[cfg(target_os = "linux")]
fn test_install_set_owner_nonexistent_uid_and_gid() {
    use std::collections::HashSet;

    // Collect the ids already present on the system so we can pick unused ones.
    let mut used_uids: HashSet<u32> = HashSet::new();
    let mut used_gids: HashSet<u32> = HashSet::new();
    if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() < 4 {
                continue;
            }
            if let Ok(uid) = fields[2].parse::<u32>() {
                used_uids.insert(uid);
            }
            if let Ok(gid) = fields[3].parse::<u32>() {
                used_gids.insert(gid);
            }
        }
    }

    // Pick high ids that are not associated with any user/group.
    let next_uid = (60_000..u32::MAX)
        .find(|id| !used_uids.contains(id))
        .expect("no unused uid found");
    let next_gid = (60_000..u32::MAX)
        .find(|id| !used_gids.contains(id))
        .expect("no unused gid found");

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");

    if let Ok(result) = run_ucmd_as_root(
        &ts,
        &[
            format!("-o{next_uid}").as_str(),
            format!("-g{next_gid}").as_str(),
            "a",
            "b",
        ],
    ) {
        result.success();
        assert!(at.file_exists("b"));

        let metadata = fs::metadata(at.plus("b")).unwrap();
        assert_eq!(metadata.uid(), next_uid);
        assert_eq!(metadata.gid(), next_gid);
    } else {
        println!("Test skipped; requires root user");
    }
}

#[test]
#[cfg(target_os = "linux")]
fn test_install_proc_self_mem_as_dst() {
    let scene = TestScenario::new(util_name!());
    let src = "/dev/full";
    let dest = "/proc/self/mem";

    scene
        .ucmd()
        .args(&["-g", "0"])
        .arg(src)
        .arg(dest)
        .fails()
        .stderr_contains("cannot remove");
}

#[test]
#[cfg(target_os = "linux")]
fn test_install_dev_full_as_dst() {
    let scene = TestScenario::new(util_name!());

    scene
        .ucmd()
        .arg("/dev/null")
        .arg("/dev/full")
        .fails()
        .stderr_contains("cannot remove '/dev/full'");
}

#[test]
fn test_install_backup_nil_same_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file = "test_install_backup_numbering_file";

    at.write(file, "content");

    let methods = [
        "none", "off", "numbered", "t", "existing", "nil", "simple", "never",
    ];

    for method in &methods {
        scene
            .ucmd()
            .args(&[
                format!("--backup={method}"),
                file.to_string(),
                file.to_string(),
            ])
            .fails()
            .stderr_contains("are the same file");
        assert_eq!(at.read(file), "content");
    }
}

#[test]
fn test_install_backup_refuses_when_source_is_the_backup() {
    // Installing `a~` over `a` renames `a` to `a~`, which would clobber the
    // source before it is read. GNU refuses; so must we.
    for mode in ["simple", "existing"] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.touch("a");
        at.write("a~", "source content");

        scene
            .ucmd()
            .arg(format!("--backup={mode}"))
            .arg("a~")
            .arg("a")
            .fails()
            .stderr_is("install: backing up 'a' might destroy source;  'a~' not copied\n");

        // The source must be intact.
        assert_eq!(at.read("a~"), "source content");
    }
}

#[test]
fn test_install_backup_numbered_allows_source_named_like_backup() {
    // A numbered backup never reuses an existing name, so it cannot destroy
    // the source and must not be refused.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.write("a~", "source content");

    scene
        .ucmd()
        .arg("--backup=numbered")
        .arg("a~")
        .arg("a")
        .succeeds();
    assert_eq!(at.read("a~"), "source content");
    assert_eq!(at.read("a"), "source content");
}

#[test]
// Android denies hard links on the filesystem backing the test directory, so
// the setup cannot be built there; see the mv analogue.
#[cfg(not(target_os = "android"))]
fn test_install_backup_allows_hardlink_under_another_name() {
    // `other` shares an inode with `a~` but its name is not `a` + suffix, so
    // the backup rename cannot clobber it. GNU allows this.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.write("a~", "source content");
    at.hard_link("a~", "other");

    scene
        .ucmd()
        .arg("--backup=simple")
        .arg("other")
        .arg("a")
        .succeeds();
    assert_eq!(at.read("a"), "source content");
}

#[test]
fn test_install_backup_refuses_regardless_of_spelling() {
    // The guard compares files, not the strings naming them.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.write("a~", "source content");

    scene
        .ucmd()
        .arg("--backup=simple")
        .arg("./a~")
        .arg("a")
        .fails()
        .stderr_contains("might destroy source");
    assert_eq!(at.read("a~"), "source content");
}

#[test]
fn test_install_backup_custom_suffix_refuses() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.write("a.bak", "source content");

    scene
        .ucmd()
        .args(&["-b", "--suffix=.bak", "a.bak", "a"])
        .fails()
        .stderr_contains("might destroy source");
    assert_eq!(at.read("a.bak"), "source content");
}

// The mode is only parsed where a mode means something.
#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;
    #[test]
    fn test_snippet_points_at_the_bad_operator() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("source");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["-m", "u+rw?x", "source", "dest"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid operator"), "{stderr}");
        // The caret lands on `?`: three columns of `-m ` and four of mode.
        assert_eq!(result.caret_column(), Some(8), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("source");

        // The test harness pipes stderr, so the report must not appear.
        let result = ucmd
            .args(&["-m", "u+rw?x", "source", "dest"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.starts_with("install: "), "{stderr}");
        assert!(!stderr.contains(":1:"), "{stderr}");
    }
}

#[test]
fn test_install_d_parallel_mkdir_race() {
    // Regression test for issue #12355: concurrent `install -D` invocations
    // that share parent directories must all succeed instead of one losing
    // the stat/mkdir race and failing with `cannot create directory`.
    const PARALLEL: usize = 32;
    const ROUNDS: usize = 10;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("s");

    for round in 0..ROUNDS {
        let mut children = Vec::with_capacity(PARALLEL);
        for k in 0..PARALLEL {
            let mut cmd = scene.ucmd();
            cmd.arg("-D").arg("s").arg(format!("o{round}/q/f{k}"));
            children.push(cmd.run_no_wait());
        }

        for child in children {
            child.wait().unwrap().success().no_stderr();
        }

        for k in 0..PARALLEL {
            assert!(at.file_exists(format!("o{round}/q/f{k}")));
        }
    }
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_install_target_without_splice_support() {
    // Does eCryptfs not support splice on some kernel?
    use std::process::Command;
    if Command::new("strace")
        .args(["-e", "inject=splice:error=EINVAL:when=2", "true"])
        .output()
        .is_err()
    {
        return; // missing strace
    }
    let coreutils = uutests::util::get_tests_binary();
    Command::new("strace")
        .args([
            "-e",
            "inject=splice:error=EINVAL:when=2",
            coreutils,
            "install",
            coreutils,
            "target_file",
        ])
        .output()
        .unwrap();
    // properly copied with fallback from splice?
    assert!(uucore::fs::are_files_identical(coreutils, "target_file").unwrap());
}

#[test]
fn test_install_will_not_overwrite_just_created() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("b");
    at.mkdir("c");
    at.write("a/f", "a");
    at.write("b/f", "b");

    ucmd.args(&["a/f", "b/f", "c/"])
        .fails()
        .stderr_contains("will not overwrite just-created 'c/f' with 'b/f'");

    assert_eq!(at.read("c/f"), "a");
}

#[test]
fn test_install_strip_program_sees_caller_umask() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    write_strip_program(&scene, "recorder", "#!/bin/sh\numask > seen\n");
    at.write("src", "x");
    scene
        .ucmd()
        .umask(0o027)
        .args(&["-s", "--strip-program=./recorder", "src", "dest"])
        .succeeds();
    let reported = at.read("seen");
    let reported = reported.trim();
    assert_eq!(
        u32::from_str_radix(reported, 8).unwrap(),
        0o027,
        "strip program saw umask {reported}"
    );
}
