// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) dirfd subdirs openat FDCWD rwxr Nofile

use rstest::rstest;
use std::fs::{OpenOptions, Permissions, metadata, set_permissions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use uutests::at_and_ucmd;
use uutests::util::{AtPath, TestScenario, UCommand};

use uutests::new_ucmd;
use uutests::util_name;

static TEST_FILE: &str = "file";
static REFERENCE_FILE: &str = "reference";
static REFERENCE_PERMS: u32 = 0o247;

struct TestCase {
    args: Vec<&'static str>,
    before: u32,
    after: u32,
    umask: Option<libc::mode_t>,
}

fn make_file(file: impl AsRef<std::path::Path>, mode: u32) {
    OpenOptions::new()
        .mode(mode)
        .create(true)
        .write(true)
        .open(&file)
        .unwrap();
    let mut perms = metadata(&file).unwrap().permissions();
    perms.set_mode(mode);
    set_permissions(file, perms).unwrap();
}

fn run_single_test(test: &TestCase, at: &AtPath, mut ucmd: UCommand) {
    make_file(at.plus(TEST_FILE), test.before);
    let perms = at.metadata(TEST_FILE).permissions().mode();

    assert_eq!(
        perms, test.before,
        "{}: expected: {:o} got: {perms:o}",
        "setting permissions on test files before actual test run failed", test.after
    );

    for arg in &test.args {
        ucmd.arg(arg);
        if let Some(umask) = test.umask {
            ucmd.umask(umask);
        }
    }
    let r = ucmd.run();
    if !r.succeeded() {
        println!("{}", r.stderr_str());
        panic!("{ucmd}: failed");
    }

    let perms = at.metadata(TEST_FILE).permissions().mode();
    assert_eq!(
        perms, test.after,
        "{ucmd}: expected: {:o} got: {perms:o}",
        test.after
    );
}

fn run_tests(tests: Vec<TestCase>) {
    for test in tests {
        let (at, ucmd) = at_and_ucmd!();
        run_single_test(&test, &at, ucmd);
    }
}

#[test]
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn test_chmod_fakeroot() {
    if !uutests::util::has_fakeroot_support() {
        return;
    }
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "dir";
    let file = "dir/file";
    at.mkdir(dir);
    at.touch(file);
    let coreutils = uutests::util::get_tests_binary();
    scene
        .cmd("fakeroot")
        .current_dir(at.plus(dir))
        .args(&[
            "sh",
            "-c",
            &format!("chown -R 7:11 . && {coreutils} chmod -R 2751 . && stat -c %a ."),
        ])
        .succeeds()
        .stdout_only("2751\n");
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_octal() {
    let tests = vec![
        TestCase {
            args: vec!["0700", TEST_FILE],
            before: 0o100000,
            after: 0o100700,
            umask: None,
        },
        TestCase {
            args: vec!["0070", TEST_FILE],
            before: 0o100000,
            after: 0o100070,
            umask: None,
        },
        TestCase {
            args: vec!["0007", TEST_FILE],
            before: 0o100000,
            after: 0o100007,
            umask: None,
        },
        TestCase {
            args: vec!["-0700", TEST_FILE],
            before: 0o100700,
            after: 0o100000,
            umask: None,
        },
        TestCase {
            args: vec!["-0070", TEST_FILE],
            before: 0o100060,
            after: 0o100000,
            umask: None,
        },
        TestCase {
            args: vec!["-0007", TEST_FILE],
            before: 0o100001,
            after: 0o100000,
            umask: None,
        },
        TestCase {
            args: vec!["+0100", TEST_FILE],
            before: 0o100600,
            after: 0o100700,
            umask: None,
        },
        TestCase {
            args: vec!["+0020", TEST_FILE],
            before: 0o100050,
            after: 0o100070,
            umask: None,
        },
        TestCase {
            args: vec!["+0004", TEST_FILE],
            before: 0o100003,
            after: 0o100007,
            umask: None,
        },
    ];
    run_tests(tests);
}

#[test]
#[allow(clippy::unreadable_literal)]
#[allow(clippy::too_many_lines)]
// spell-checker:disable-next-line
fn test_chmod_ugoa() {
    let tests = vec![
        TestCase {
            args: vec!["u=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100700,
            umask: Some(0),
        },
        TestCase {
            args: vec!["g=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100070,
            umask: Some(0),
        },
        TestCase {
            args: vec!["o=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100007,
            umask: Some(0),
        },
        TestCase {
            args: vec!["a=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100777,
            umask: Some(0),
        },
        TestCase {
            args: vec!["-r", TEST_FILE],
            before: 0o100777,
            after: 0o100333,
            umask: Some(0),
        },
        TestCase {
            args: vec!["-w", TEST_FILE],
            before: 0o100777,
            after: 0o100555,
            umask: Some(0),
        },
        TestCase {
            args: vec!["-x", TEST_FILE],
            before: 0o100777,
            after: 0o100666,
            umask: Some(0),
        },
    ];
    run_tests(tests);

    let tests = vec![
        TestCase {
            args: vec!["u=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100700,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["g=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100070,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["o=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100007,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["a=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100777,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["+rw", TEST_FILE],
            before: 0o100000,
            after: 0o100644,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["=rwx", TEST_FILE],
            before: 0o100000,
            after: 0o100755,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["-x", TEST_FILE],
            before: 0o100777,
            after: 0o100666,
            umask: Some(0o022),
        },
    ];
    run_tests(tests);
}

#[test]
#[cfg(unix)]
#[allow(clippy::cast_lossless)]
fn test_chmod_umask_expected() {
    // Get the actual system umask
    let system_umask = {
        use rustix::process::umask;
        let mask = umask(rustix::fs::Mode::empty());
        umask(mask);
        mask
    };

    // Now verify that get_umask() returns the same value
    let current_umask = uucore::mode::get_umask();
    assert_eq!(
        current_umask,
        system_umask.bits() as u32,
        "get_umask() returned {current_umask:03o}, but system umask is {system_umask:03o}",
    );
}

fn get_expected_symlink_permissions() -> u32 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        0o120_777
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        0o120_755
    }
}

#[test]
fn test_chmod_error_permissions() {
    // check that we print an error if umask prevents us from removing a permission
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");
    set_permissions(at.plus("file"), Permissions::from_mode(0o777)).unwrap();

    ucmd.args(&["-w", "file"])
        .umask(0o022)
        .fails_with_code(1)
        .stderr_is(
            // spell-checker:disable-next-line
            "chmod: file: new permissions are r-xrwxrwx, not r-xr-xr-x\n",
        );
    assert_eq!(
        metadata(at.plus("file")).unwrap().permissions().mode(),
        0o100_577
    );
}

#[test]
fn test_chmod_recursive_error_permissions() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");
    set_permissions(at.plus("d"), Permissions::from_mode(0o755)).unwrap();

    at.touch("d/file");
    set_permissions(at.plus("d/file"), Permissions::from_mode(0o666)).unwrap();

    ucmd.args(&["-R", "-w", "d"])
        .umask(0o022)
        .fails_with_code(1)
        .stderr_is(
            // spell-checker:disable-next-line
            "chmod: d/file: new permissions are r--rw-rw-, not r--r--r--\n",
        );
    assert_eq!(
        metadata(at.plus("d/file")).unwrap().permissions().mode(),
        0o100_466
    );
}

#[test]
fn test_chmod_recursive_reports_each_umask_conflict() {
    // Every entry the umask kept bits on is named, at any depth, and the
    // others are not; the order of the lines depends on readdir.
    let (at, mut ucmd) = at_and_ucmd!();

    // The directories end up 0o555, so only the files can conflict.
    at.mkdir_all("d/sub");
    at.set_mode("d", 0o755);
    at.set_mode("d/sub", 0o755);
    for (file, mode) in [("d/a", 0o666), ("d/b", 0o644), ("d/sub/c", 0o666)] {
        at.touch(file);
        at.set_mode(file, mode);
    }

    let result = ucmd
        .umask(0o022)
        .args(&["-R", "-w", "d"])
        .fails_with_code(1);
    result
        .stderr_contains("chmod: d/a: new permissions are")
        .stderr_contains("chmod: d/sub/c: new permissions are")
        .stderr_does_not_contain("d/b");
    assert_eq!(result.stderr_str().lines().count(), 2);

    for (file, mode) in [("d/a", 0o466), ("d/b", 0o444), ("d/sub/c", 0o466)] {
        assert_eq!(
            at.metadata(file).permissions().mode() & 0o7777,
            mode,
            "{file}"
        );
    }
}

#[test]
fn test_chmod_permissions_too_large() {
    let scenario = TestScenario::new(util_name!());
    let at = &scenario.fixtures;

    at.touch("file");

    scenario
        .ucmd()
        .args(&["10777", "file"])
        .fails_with_code(1)
        .usage_error("invalid mode: '10777'");
    // test around the boundary of the acceptable octal mode
    scenario
        .ucmd()
        .args(&["10000", "file"])
        .fails_with_code(1)
        .usage_error("invalid mode: '10000'");
    at.mkdir("dir");
    scenario.ucmd().args(&["7777", "dir"]).succeeds();
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_ugo_copy() {
    let tests = vec![
        TestCase {
            args: vec!["u=g", TEST_FILE],
            before: 0o100070,
            after: 0o100770,
            umask: None,
        },
        TestCase {
            args: vec!["g=o", TEST_FILE],
            before: 0o100005,
            after: 0o100055,
            umask: None,
        },
        TestCase {
            args: vec!["o=u", TEST_FILE],
            before: 0o100200,
            after: 0o100202,
            umask: None,
        },
        TestCase {
            args: vec!["u-g", TEST_FILE],
            before: 0o100710,
            after: 0o100610,
            umask: None,
        },
        TestCase {
            args: vec!["u+g", TEST_FILE],
            before: 0o100250,
            after: 0o100750,
            umask: None,
        },
    ];
    run_tests(tests);
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_many_options() {
    let tests = vec![TestCase {
        args: vec!["-r,a+w", TEST_FILE],
        before: 0o100444,
        after: 0o100222,
        umask: Some(0),
    }];
    run_tests(tests);
}

#[test]
fn test_chmod_option_like_mode_starting_with_operator() {
    let tests = vec![
        TestCase {
            args: vec!["-=r", TEST_FILE],
            before: 0o100_644,
            after: 0o100_444,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["-+x", TEST_FILE],
            before: 0o100_644,
            after: 0o100_755,
            umask: Some(0o022),
        },
        TestCase {
            args: vec!["-,u+x", TEST_FILE],
            before: 0o100_644,
            after: 0o100_744,
            umask: Some(0o022),
        },
    ];
    run_tests(tests);
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_reference_file() {
    let tests = [
        TestCase {
            args: vec!["--reference", REFERENCE_FILE, TEST_FILE],
            before: 0o100070,
            after: 0o100247,
            umask: None,
        },
        TestCase {
            args: vec!["a-w", "--reference", REFERENCE_FILE, TEST_FILE],
            before: 0o100070,
            after: 0o100247,
            umask: None,
        },
    ];
    let (at, ucmd) = at_and_ucmd!();
    make_file(at.plus(REFERENCE_FILE), REFERENCE_PERMS);
    run_single_test(&tests[0], &at, ucmd);
}

#[test]
fn test_chmod_reference_keeps_operand_order() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("ref");
    at.set_mode("ref", 0o644);
    for name in ["a", "b", "c"] {
        at.touch(name);
        at.set_mode(name, 0o600);
    }

    ucmd.args(&["-v", "--reference=ref", "a", "b", "c"])
        .succeeds()
        .stdout_is(
            "mode of 'a' changed from 0600 (rw-------) to 0644 (rw-r--r--)\n\
             mode of 'b' changed from 0600 (rw-------) to 0644 (rw-r--r--)\n\
             mode of 'c' changed from 0600 (rw-------) to 0644 (rw-r--r--)\n",
        );
}

#[test]
fn test_chmod_reference_first_operand_before_its_parent_dir() {
    use rustix::process::geteuid;

    // The reference mode drops the search bit of `dir`, so `dir/file` is only
    // reachable if it is handled first. root ignores directory permissions.
    if geteuid().is_root() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("ref");
    at.set_mode("ref", 0o644);
    at.mkdir("dir");
    at.touch("dir/file");
    at.set_mode("dir/file", 0o600);
    at.set_mode("dir", 0o755);

    ucmd.args(&["--reference=ref", "dir/file", "dir"])
        .succeeds();

    assert_eq!(at.metadata("dir").permissions().mode() & 0o7777, 0o644);
    at.set_mode("dir", 0o755);
    assert_eq!(at.metadata("dir/file").permissions().mode() & 0o7777, 0o644);
}

#[test]
fn test_permission_denied() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("d/");
    at.mkdir("d/no-x");
    at.mkdir("d/no-x/y");

    scene.ucmd().arg("u=rw").arg("d/no-x").succeeds();

    scene
        .ucmd()
        .arg("-R")
        .arg("o=r")
        .arg("d")
        .fails()
        .stderr_is("chmod: cannot access 'd/no-x/y': Permission denied\n");
}

#[test]
fn test_chmod_inaccessible_file_reports_permission_denied() {
    // Non-recursive chmod of a file whose metadata cannot be read because its
    // parent directory lacks search permission must report "Permission denied",
    // not "No such file or directory" (issue #9789). `Path::exists()` collapses
    // the permission error into `false`, so the fix relies on `try_exists()`.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("locked");
    make_file(at.plus("locked/file"), 0o100_644);
    set_permissions(at.plus("locked"), Permissions::from_mode(0o000)).unwrap();

    scene
        .ucmd()
        .arg("644")
        .arg("locked/file")
        .fails()
        .stderr_is("chmod: cannot access 'locked/file': Permission denied\n");

    // Restore search permission so the fixture directory can be cleaned up.
    set_permissions(at.plus("locked"), Permissions::from_mode(0o755)).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
fn test_chmod_readonly_filesystem() {
    let mut scene = TestScenario::new(util_name!());

    let mountpoint = "readonly_mount";
    scene.fixtures.mkdir(mountpoint);
    let mountpoint_path = scene.fixtures.plus_as_string(mountpoint);
    let file_path = format!("{mountpoint}/file.txt");

    // Skip if the environment cannot create a mount.
    if let Err(err) = scene.mount_temp_fs(&mountpoint_path) {
        eprintln!("Skipping read-only filesystem test: {err}");
        return;
    }

    scene.fixtures.touch(&file_path);

    // Make the filesystem read-only.
    scene
        .cmd("mount")
        .arg("-o")
        .arg("remount,ro")
        .arg(&mountpoint_path)
        .succeeds();

    // -R exercises safe_chmod_file() for the nested file.
    scene
        .ucmd()
        .args(&["-R", "ugo+w", mountpoint])
        .fails()
        .stderr_contains(format!(
            "chmod: changing permissions of '{file_path}': Read-only file system"
        ));

    // A read-only filesystem can be unmounted directly.
    scene.umount_temp_fs();
}

#[test]
fn test_chmod_recursive_reports_real_error_below_operand() {
    use rustix::process::geteuid;

    // '-L' makes chmod follow the link to a root-owned file: EPERM
    let target = "/etc/passwd";
    let Ok(meta) = metadata(target) else { return };
    if geteuid().is_root() || meta.uid() != 0 {
        return;
    }
    let mode = meta.mode() & 0o7777;

    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("tree");
    ts.fixtures.symlink_file(target, "tree/link");

    ts.ucmd()
        .args(&["-R", "-L", "u+r", "tree"])
        .fails_with_code(1)
        .stderr_is("chmod: changing permissions of 'tree/link': Operation not permitted\n");

    ts.ucmd()
        .args(&["-v", "-R", "-L", "u+r", "tree"])
        .fails_with_code(1)
        .stdout_contains(format!(
            "failed to change mode of 'tree/link' from {mode:04o} ("
        ))
        .stdout_contains(format!(") to {:04o} (", mode | 0o400));
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_recursive_correct_exit_code() {
    let (at, mut ucmd) = at_and_ucmd!();

    // create 3 folders to test on
    at.mkdir("a");
    at.mkdir("a/b");
    at.mkdir("z");

    // remove read permissions for folder a so the chmod command for a/b fails
    let mut perms = at.metadata("a").permissions();
    perms.set_mode(0o000);
    set_permissions(at.plus("a"), perms).unwrap();

    // `a` is changed before it is read, so the failure is about reading it.
    let err_msg = "chmod: cannot read directory 'a': Permission denied\n";

    // order of command is a, a/b then c
    // command is expected to fail and not just take the last exit code
    ucmd.arg("-R")
        .arg("--verbose")
        .arg("a+w")
        .arg("a")
        .arg("z")
        .umask(0)
        .fails()
        .stderr_is(err_msg)
        .stdout_contains("'a' could not be accessed\n");
}

#[test]
fn test_chmod_hyper_recursive_directory_tree_does_not_fail() {
    let (at, mut ucmd) = at_and_ucmd!();
    let mkdir = "a/".repeat(400);

    at.mkdir_all(&mkdir);

    ucmd.arg("-R").arg("777").arg("a").succeeds();
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("a/b");
    at.mkdir("a/b/c");
    at.mkdir("z");

    // create expected permissions by removing read bits and write bits to the current perms
    let a_perms_expected = (at.metadata("a").permissions().mode() & !0o444) | 0o222;
    let z_perms_expected = (at.metadata("z").permissions().mode() & !0o444) | 0o222;

    make_file(at.plus("a/a"), 0o100444);
    make_file(at.plus("a/b/b"), 0o100444);
    make_file(at.plus("a/b/c/c"), 0o100444);
    make_file(at.plus("z/y"), 0o100444);
    // Both operands become unreadable, and each failure is reported.
    let err_msg = "chmod: cannot read directory 'a': Permission denied\n\
                   chmod: cannot read directory 'z': Permission denied\n";

    // only the permissions of folder `a` and `z` are changed
    // folder can't be read after read permission is removed
    ucmd.arg("-R")
        .arg("--verbose")
        .arg("-r,a+w")
        .arg("a")
        .arg("z")
        .umask(0)
        .fails()
        .stderr_is(err_msg);

    assert_eq!(at.metadata("z/y").permissions().mode(), 0o100444);
    assert_eq!(at.metadata("a/a").permissions().mode(), 0o100444);
    assert_eq!(at.metadata("a/b/b").permissions().mode(), 0o100444);
    assert_eq!(at.metadata("a/b/c/c").permissions().mode(), 0o100444);
    println!("mode {:o}", at.metadata("a").permissions().mode());
    assert_eq!(at.metadata("a").permissions().mode(), a_perms_expected);
    assert_eq!(at.metadata("z").permissions().mode(), z_perms_expected);
}

#[test]
fn test_chmod_recursive_reports_every_unreadable_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dirs = ["d/a", "d/b", "d/c"];
    for dir in dirs {
        at.mkdir_all(format!("{dir}/y"));
        set_permissions(at.plus_as_string(dir), Permissions::from_mode(0o311)).unwrap();
    }

    let result = ucmd.args(&["-R", "o=r", "d"]).fails_with_code(1);
    for dir in dirs {
        result.stderr_contains(format!(
            "chmod: cannot read directory '{dir}': Permission denied\n"
        ));
        // The directory itself is changed before its entries are listed.
        assert_eq!(at.metadata(dir).permissions().mode() & 0o777, 0o314);
        set_permissions(at.plus_as_string(dir), Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn test_chmod_recursive_quiet_unreadable_directory() {
    // -f hides the diagnostic; the failure still sets the exit status.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("d/a/y");
    set_permissions(at.plus_as_string("d/a"), Permissions::from_mode(0o311)).unwrap();

    ucmd.args(&["-f", "-R", "o=r", "d"])
        .fails_with_code(1)
        .no_output();

    set_permissions(at.plus_as_string("d/a"), Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn test_chmod_recursive_verbose_unreadable_directory() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("d/a/y");
    set_permissions(at.plus_as_string("d/a"), Permissions::from_mode(0o311)).unwrap();

    // -v names the directory that was changed but could not be read.
    scene
        .ucmd()
        .args(&["-R", "-v", "o=r", "d"])
        .fails_with_code(1)
        .stderr_is("chmod: cannot read directory 'd/a': Permission denied\n")
        .stdout_contains("mode of 'd/a' changed from 0311 (-wx--x--x) to 0314 (-wx--xr--)\n")
        .stdout_contains("'d/a' could not be accessed\n");

    // -c reports the change only.
    scene
        .ucmd()
        .args(&["-R", "-c", "o=rw", "d"])
        .fails_with_code(1)
        .stderr_is("chmod: cannot read directory 'd/a': Permission denied\n")
        .stdout_contains("mode of 'd/a' changed from 0314 (-wx--xr--) to 0316 (-wx--xrw-)\n")
        .stdout_does_not_contain("could not be accessed");

    set_permissions(at.plus_as_string("d/a"), Permissions::from_mode(0o755)).unwrap();
}

#[test]
#[allow(clippy::unreadable_literal)]
fn test_chmod_recursive_read_permission() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("a/b");
    let mut perms = at.metadata("a/b").permissions();
    perms.set_mode(0o311);
    set_permissions(at.plus("a/b"), perms.clone()).unwrap();
    set_permissions(at.plus("a"), perms).unwrap();

    ucmd.arg("-R").arg("u+r").arg("a").succeeds();

    assert_eq!(at.metadata("a").permissions().mode(), 0o40711);
    assert_eq!(at.metadata("a/b").permissions().mode(), 0o40711);
}

#[test]
fn test_chmod_non_existing_file() {
    new_ucmd!()
        .arg("-R")
        .arg("-r,a+w")
        .arg("does-not-exist")
        .fails()
        .stderr_contains("cannot access 'does-not-exist': No such file or directory");
}

#[test]
fn test_chmod_non_existing_file_silent() {
    new_ucmd!()
        .arg("-R")
        .arg("--quiet")
        .arg("-r,a+w")
        .arg("does-not-exist")
        .fails_with_code(1)
        .no_stderr();
}

#[test]
fn test_chmod_preserve_root() {
    new_ucmd!()
        .arg("-R")
        .arg("--preserve-root")
        .arg("755")
        .arg("/")
        .fails_with_code(1)
        .stderr_contains("chmod: it is dangerous to operate recursively on '/'");
}

#[test]
fn test_chmod_preserve_root_with_paths_that_resolve_to_root() {
    // Only a bare "/" is reported as such; any other spelling of the root
    // directory is named as the user wrote it, followed by "(same as '/')".
    // "//" also checks we compare the raw operand, since Path("//") == Path("/").
    new_ucmd!()
        .arg("-R")
        .arg("--preserve-root")
        .arg("755")
        .arg("//")
        .fails_with_code(1)
        .stderr_contains("chmod: it is dangerous to operate recursively on '//' (same as '/')");
}

#[test]
fn test_chmod_preserve_root_symlink_during_recursion() {
    // The failsafe must be re-checked during the descent, not only for the
    // operands: with -L, a symlink met inside the tree that resolves to '/'
    // would otherwise be recursed into.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("tree");
    at.symlink_dir("/", "tree/link");

    ucmd.arg("-R")
        .arg("-L")
        .arg("--preserve-root")
        .arg("755")
        .arg("tree")
        .fails_with_code(1)
        .stderr_contains(
            "chmod: it is dangerous to operate recursively on 'tree/link' (same as '/')",
        );
}

#[test]
fn test_chmod_preserve_root_symlink_operand() {
    // A symlink to '/' is '/' whenever followed: by default, with -H/-L, and with -P
    // plus a trailing slash. `u+u` changes nothing, should the check ever let it by.
    let cases: [(&[&str], &str); 4] = [
        (&["-R"], "root"),
        (&["-R", "-H"], "root"),
        (&["-R", "-L"], "root"),
        (&["-R", "-P"], "root/"),
    ];
    for (flags, operand) in cases {
        let (at, mut ucmd) = at_and_ucmd!();
        at.symlink_dir("/", "root");
        ucmd.args(flags)
            .args(&["--preserve-root", "u+u", operand])
            .fails_with_code(1)
            .stderr_is(format!(
                "chmod: it is dangerous to operate recursively on '{operand}' (same as '/')\n\
                 chmod: use --no-preserve-root to override this failsafe\n"
            ));
    }
}

#[test]
fn test_chmod_recursive_operand_that_does_not_open() {
    // An operand that cannot be opened yet still has its mode changed, and is then
    // descended into, also through a symlink operand, which -P leaves alone.
    for flags in [&["-R"][..], &["-R", "-H"], &["-R", "-L"], &["-R", "-P"]] {
        for operand in ["d", "link"] {
            let (at, mut ucmd) = at_and_ucmd!();
            at.mkdir("d");
            at.touch("d/f");
            at.set_mode("d/f", 0o644);
            at.set_mode("d", 0o000);
            at.relative_symlink_dir("d", "link");

            ucmd.args(flags)
                .args(&["u+rwx", operand])
                .succeeds()
                .no_output();

            let mode = |file| at.metadata(file).permissions().mode() & 0o7777;
            if operand == "link" && flags.contains(&"-P") {
                assert_eq!(mode("d"), 0o000, "{flags:?} {operand}");
                at.set_mode("d", 0o755);
                continue;
            }
            assert_eq!(mode("d"), 0o700, "{flags:?} {operand}");
            assert_eq!(mode("d/f"), 0o744, "{flags:?} {operand}");
        }
    }
}

#[test]
fn test_chmod_recursive_operand_made_unreadable() {
    // An operand that the mode change leaves unreadable keeps its new mode, and
    // the failed descent names it. Root reads it regardless.
    if rustix::process::geteuid().is_root() {
        return;
    }
    for flags in [&["-R"][..], &["-R", "-H"], &["-R", "-L"], &["-R", "-P"]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("d");
        at.touch("d/f");
        at.set_mode("d/f", 0o644);
        at.set_mode("d", 0o755);

        ucmd.args(flags)
            .args(&["a-r", "d"])
            .fails_with_code(1)
            .stderr_is("chmod: cannot read directory 'd': Permission denied\n");

        assert_eq!(
            at.metadata("d").permissions().mode() & 0o7777,
            0o311,
            "{flags:?}"
        );
        at.set_mode("d", 0o755);
        assert_eq!(
            at.metadata("d/f").permissions().mode() & 0o7777,
            0o644,
            "{flags:?}"
        );
    }
}

#[test]
fn test_chmod_recursive_no_dereference_operand() {
    // With -h, a directory operand followed by -H or -L has its mode changed by
    // path rather than through a descriptor; it is still changed and descended.
    for flags in [
        &["-R", "-h"][..],
        &["-R", "-H", "-h"],
        &["-R", "-L", "-h"],
        &["-R", "-P", "-h"],
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("d");
        at.touch("d/f");
        at.set_mode("d", 0o755);
        at.set_mode("d/f", 0o644);

        ucmd.args(flags).args(&["700", "d"]).succeeds().no_output();

        assert_eq!(at.metadata("d").permissions().mode() & 0o7777, 0o700);
        assert_eq!(at.metadata("d/f").permissions().mode() & 0o7777, 0o700);
    }
}

/// `chmod -R` must only descend into the directory whose mode it changed. A racer
/// re-points the operand between two fixture directories and a file meanwhile.
#[rstest::rstest]
#[case(false)]
#[case(true)]
#[cfg(not(target_os = "redox"))]
fn test_chmod_recursive_descends_only_into_the_directory_it_changed(#[case] nested: bool) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    for dir in ["a", "b"] {
        at.mkdir(dir);
        at.touch(format!("{dir}/f"));
    }
    at.touch("x");
    at.mkdir("tree");
    let operand = if nested { "tree/op" } else { "op" };
    let targets = if nested {
        ["../b", "../x", "../a", "../x"]
    } else {
        ["b", "x", "a", "x"]
    };
    at.relative_symlink_dir(if nested { "../a" } else { "a" }, operand);

    let stop = Arc::new(AtomicBool::new(false));
    let (op, tmp) = (at.plus(operand), at.plus("op.tmp"));
    let racer_stop = stop.clone();
    let racer = std::thread::spawn(move || {
        for target in targets.iter().cycle() {
            if racer_stop.load(Ordering::Relaxed) {
                break;
            }
            std::os::unix::fs::symlink(target, &tmp).unwrap();
            std::fs::rename(&tmp, &op).unwrap();
        }
    });

    for _ in 0..200 {
        for dir in ["a", "b"] {
            at.set_mode(dir, 0o755);
            at.set_mode(format!("{dir}/f"), 0o644);
        }

        let result = scene
            .ucmd()
            .args(&["-R", "-L", "700", if nested { "tree" } else { "op" }])
            .run();

        for dir in ["a", "b"] {
            let mode = |file: &str| at.metadata(file).permissions().mode() & 0o7777;
            assert!(
                mode(&format!("{dir}/f")) == 0o644 || mode(dir) == 0o700,
                "descended into {dir} without changing its mode"
            );
        }
        if !result.succeeded() {
            // One error about the operand. Its cause varies with the timing:
            // macOS can also fail a lookup through a symlink being replaced.
            let stderr = result.code_is(1).stderr_str();
            assert!(
                !stderr.is_empty()
                    && stderr.lines().all(|line| {
                        line.starts_with("chmod: ") && line.contains(&format!("'{operand}'"))
                    }),
                "{stderr}"
            );
        }
    }

    stop.store(true, Ordering::Relaxed);
    racer.join().unwrap();
}

#[cfg(not(target_os = "redox"))]
#[test]
fn test_chmod_recursive_no_dereference_inner_directory_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("tree");
    at.mkdir("target");
    at.touch("target/file");
    at.set_mode("target", 0o755);
    at.set_mode("target/file", 0o644);
    at.relative_symlink_dir("../target", "tree/link");

    ucmd.args(&["-R", "-L", "-h", "700", "tree"])
        .succeeds()
        .no_output();

    assert_eq!(at.metadata("target").permissions().mode() & 0o7777, 0o755);
    assert_eq!(
        at.metadata("target/file").permissions().mode() & 0o7777,
        0o700
    );
}

/// A directory operand the system refuses to open, as TCC or a sandbox does, gets
/// its mode by path, then cannot be read, as with GNU.
#[cfg(target_vendor = "apple")]
#[test]
fn test_chmod_recursive_operand_refused_by_sandbox() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.set_mode("dir", 0o755);
    let dir = at.plus("dir").canonicalize().unwrap();
    let profile = format!("(version 1)(allow default)(deny file-read-data (literal {dir:?}))");

    scene
        .cmd("sandbox-exec")
        .args(&["-p", &profile])
        .arg(&scene.bin_path)
        .args(&["chmod", "-R", "700", "dir"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("chmod: cannot read directory 'dir': Operation not permitted\n");
    assert_eq!(at.metadata("dir").permissions().mode() & 0o7777, 0o700);
}

/// Each directory reached through a symlink under -L takes one descriptor
/// while the walk is below it, not more.
#[test]
#[cfg(target_os = "linux")]
fn test_chmod_recursive_dereference_one_descriptor_per_level() {
    use rlimit::Resource;

    let (at, mut ucmd) = at_and_ucmd!();
    for i in 0..=10 {
        at.mkdir(format!("d{i}"));
    }
    for i in 0..10 {
        at.relative_symlink_dir(format!("../d{}", i + 1), format!("d{i}/next"));
    }
    at.touch("d10/f");
    at.set_mode("d10/f", 0o644);

    ucmd.args(&["-R", "-L", "700", "d0"])
        .limit(Resource::NOFILE, 20, 20)
        .succeeds()
        .no_output();

    assert_eq!(at.metadata("d10/f").permissions().mode() & 0o7777, 0o700);
}

#[test]
fn test_chmod_recursive_reference_does_not_follow_inner_symlink() {
    // A symlink met inside the tree during `chmod -R` must not have its referent
    // touched: chmod(2) follows the link, and the target can live outside the
    // tree. GNU never follows such a link, and the --reference path has to behave
    // like the symbolic/numeric path, which already skips it.
    let (at, mut ucmd) = at_and_ucmd!();

    // A file that lives outside the tree being modified.
    at.touch("outside_target");
    at.set_mode("outside_target", 0o600);

    // The reference file carries a distinctive mode.
    at.touch("ref");
    at.set_mode("ref", 0o745);

    // The tree holds a symlink pointing at the outside file.
    at.mkdir("tree");
    at.symlink_file("outside_target", "tree/link");

    ucmd.arg("-R").arg("--reference=ref").arg("tree").succeeds();

    // The referent outside the tree keeps its mode, while the walked directory
    // still picks up the reference mode.
    assert_eq!(
        at.metadata("outside_target").permissions().mode() & 0o7777,
        0o600
    );
    assert_eq!(at.metadata("tree").permissions().mode() & 0o7777, 0o745);
}

#[test]
fn test_chmod_recursive_symlink_option_like_mode() {
    // A symlink met inside the tree during `chmod -R` must be left alone.
    // When using an option-like mode (e.g. `-w`), umask sensitivity checks
    // must not trigger for symlinks inside the tree.
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all("d/sub");
    at.set_mode("d", 0o755);
    at.set_mode("d/sub", 0o755);
    at.touch("d/sub/target");
    at.set_mode("d/sub/target", 0o644);
    // Verbatim reproducer from Launchpad #2167122: ln -s target d/sub/link
    at.relative_symlink_file("target", "d/sub/link");

    ucmd.umask(0o022).arg("-R").arg("-w").arg("d").succeeds();

    assert_eq!(at.metadata("d").permissions().mode() & 0o7777, 0o555);
    assert_eq!(at.metadata("d/sub").permissions().mode() & 0o7777, 0o555);
    assert_eq!(
        at.metadata("d/sub/target").permissions().mode() & 0o7777,
        0o444
    );
}

#[test]
fn test_chmod_symlink_non_existing_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let non_existing = "test_chmod_symlink_non_existing_file";
    let test_symlink = "test_chmod_symlink_non_existing_file_symlink";
    let expected_stdout = &format!("'{test_symlink}' could not be accessed");
    let expected_stderr = &format!("cannot operate on dangling symlink '{test_symlink}'");

    at.symlink_file(non_existing, test_symlink);

    // this cannot succeed since the symbolic link dangles
    scene
        .ucmd()
        .arg("755")
        .arg("-v")
        .arg(test_symlink)
        .fails_with_code(1)
        .stdout_contains(expected_stdout)
        .stderr_contains(expected_stderr);

    // this should be the same than with just '-v' but without stderr
    scene
        .ucmd()
        .arg("755")
        .arg("-v")
        .arg("-f")
        .arg(test_symlink)
        .fails_with_code(1)
        .no_stderr()
        .stdout_contains(expected_stdout);

    // this should only include  the dangling symlink message
    // NOT the failure to change mode
    scene
        .ucmd()
        .arg("755")
        .arg(test_symlink)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains(expected_stderr);
}

#[test]
fn test_chmod_symlink_non_existing_file_recursive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let non_existing = "test_chmod_symlink_non_existing_file_recursive";
    let test_symlink = "test_chmod_symlink_non_existing_file_recursive_symlink";
    let test_directory = "test_chmod_symlink_non_existing_file_directory";

    at.mkdir(test_directory);
    at.symlink_file(non_existing, format!("{test_directory}/{test_symlink}"));

    // this should succeed
    scene
        .ucmd()
        .arg("-R")
        .arg("755")
        .arg(test_directory)
        .succeeds()
        .no_output();

    let expected_stdout = &format!(
        // spell-checker:disable-next-line
        "mode of '{test_directory}' retained as 0755 (rwxr-xr-x)"
    );

    // '-v': this should succeed without stderr
    scene
        .ucmd()
        .arg("-R")
        .arg("-v")
        .arg("755")
        .arg(test_directory)
        .succeeds()
        .stdout_contains(expected_stdout)
        .no_stderr();

    // '-vf': this should be the same than with just '-v'
    scene
        .ucmd()
        .arg("-R")
        .arg("-v")
        .arg("-f")
        .arg("755")
        .arg(test_directory)
        .succeeds()
        .stdout_contains(expected_stdout)
        .no_stderr();
}

#[test]
fn test_chmod_keep_setgid() {
    for (from, arg, to) in [
        (0o7777, "777", 0o46777),
        (0o7777, "=777", 0o40777),
        (0o7777, "0777", 0o46777),
        (0o7777, "=0777", 0o40777),
        (0o7777, "00777", 0o40777),
        (0o2444, "a+wx", 0o42777),
        (0o2444, "a=wx", 0o42333),
        (0o1444, "g+s", 0o43444),
        (0o4444, "u-s", 0o40444),
        (0o7444, "a-s", 0o41444),
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("dir");
        set_permissions(at.plus("dir"), Permissions::from_mode(from)).unwrap();
        let r = ucmd.arg(arg).arg("dir").succeeds();
        println!("{}", r.stderr_str());
        assert_eq!(at.metadata("dir").permissions().mode(), to);
    }
}

#[test]
fn test_no_operands() {
    new_ucmd!()
        .arg("777")
        .fails_with_code(1)
        .usage_error("missing operand");
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_mode_after_dash_dash() {
    let (at, ucmd) = at_and_ucmd!();
    run_single_test(
        &TestCase {
            args: vec!["--", "-r", TEST_FILE],
            before: 0o100_777,
            after: 0o100_333,
            umask: None,
        },
        &at,
        ucmd,
    );
}

#[test]
fn test_chmod_file_after_non_existing_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(TEST_FILE);
    at.touch("file2");
    set_permissions(at.plus(TEST_FILE), Permissions::from_mode(0o664)).unwrap();
    set_permissions(at.plus("file2"), Permissions::from_mode(0o664)).unwrap();
    scene
        .ucmd()
        .arg("u+x")
        .arg("does-not-exist")
        .arg(TEST_FILE)
        .fails_with_code(1)
        .stderr_contains("chmod: cannot access 'does-not-exist': No such file or directory");

    assert_eq!(at.metadata(TEST_FILE).permissions().mode(), 0o100_764);

    scene
        .ucmd()
        .arg("u+x")
        .arg("--q")
        .arg("does-not-exist")
        .arg("file2")
        .fails_with_code(1)
        .no_stderr();
    assert_eq!(at.metadata("file2").permissions().mode(), 0o100_764);
}

#[test]
fn test_chmod_file_symlink_after_non_existing_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let existing = "file";
    let test_existing_symlink = "file_symlink";

    let non_existing = "test_chmod_symlink_non_existing_file";
    let test_dangling_symlink = "test_chmod_symlink_non_existing_file_symlink";
    let expected_stdout = &format!("'{test_dangling_symlink}' could not be accessed");
    let expected_stderr = &format!("cannot operate on dangling symlink '{test_dangling_symlink}'");

    at.touch(existing);
    set_permissions(at.plus(existing), Permissions::from_mode(0o664)).unwrap();
    at.symlink_file(non_existing, test_dangling_symlink);
    at.symlink_file(existing, test_existing_symlink);

    // this cannot succeed since the symbolic link dangles
    // but the metadata for the existing target should change
    scene
        .ucmd()
        .arg("u+x")
        .arg("-v")
        .arg(test_dangling_symlink)
        .arg(test_existing_symlink)
        .fails_with_code(1)
        .stdout_contains(expected_stdout)
        .stderr_contains(expected_stderr);
    assert_eq!(
        at.metadata(test_existing_symlink).permissions().mode(),
        0o100_764,
        "Expected mode: {:o}, but got: {:o}",
        0o100_764,
        at.metadata(test_existing_symlink).permissions().mode()
    );
}

#[test]
fn test_quiet_n_verbose_used_multiple_times() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    scene
        .ucmd()
        .arg("u+x")
        .arg("--verbose")
        .arg("--verbose")
        .arg("file")
        .succeeds();
    scene
        .ucmd()
        .arg("u+x")
        .arg("--quiet")
        .arg("--quiet")
        .arg("file")
        .succeeds();
}

#[test]
fn test_changes_from_identical_reference() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    scene
        .ucmd()
        .arg("-c")
        .arg("--reference=file")
        .arg("file")
        .succeeds()
        .no_stdout();
}

#[test]
fn test_gnu_invalid_mode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    scene.ucmd().arg("u+gr").arg("file").fails();
}

#[test]
fn test_chmod_whitespace_in_mode_is_rejected() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    set_permissions(at.plus("file"), Permissions::from_mode(0o600)).unwrap();

    for mode in [" 644", "644 ", "+ 644", "u+x, +755", "u+x, ,g+w"] {
        scene.ucmd().args(&["--", mode, "file"]).fails_with_code(1);
        assert_eq!(at.metadata("file").permissions().mode() & 0o7777, 0o600);
    }
}

#[test]
fn test_chmod_invalid_mode_checked_before_any_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("d/a");
    at.touch("d/a/f");

    // The mode is checked once, up front: one message, and no walk.
    ucmd.args(&["-R", "g+rw?x", "d"])
        .fails_with_code(1)
        .usage_error("invalid mode: 'g+rw?x'");
}

#[rstest::rstest]
#[case::not_octal(&["08", "file"], "08")]
#[case::not_octal_with_op(&["u=0x", "file"], "u=0x")]
#[case::overflow(&["0777777777777", "file"], "0777777777777")]
#[case::too_large(&["1777777", "file"], "1777777")]
#[case::bad_operator(&["1,x", "file"], "1,x")]
#[case::no_operator(&["a", "file"], "a")]
#[case::second_clause(&["u+rwx,z+r", "file"], "u+rwx,z+r")]
#[case::empty(&["", "file"], "")]
#[case::after_dashes(&["--", "-8", "file"], "-8")]
#[case::option_like(&["-0x", "file"], "-0x")]
#[case::option_like_joined(&["-w,8", "file"], "-w,8")]
#[case::recursive(&["-R", "08", "file"], "08")]
fn test_chmod_invalid_mode_is_named(#[case] args: &[&str], #[case] mode: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    set_permissions(at.plus("file"), Permissions::from_mode(0o600)).unwrap();

    ucmd.args(args)
        .fails_with_code(1)
        .usage_error(format!("invalid mode: '{mode}'"));
    assert_eq!(at.metadata("file").permissions().mode() & 0o7777, 0o600);
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_gnu_options() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    scene.ucmd().arg("-w").arg("file").succeeds();
    scene.ucmd().arg("file").arg("-w").succeeds();
    scene.ucmd().arg("-w").arg("--").arg("file").succeeds();
}

#[test]
fn test_gnu_repeating_options() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    scene.ucmd().arg("-w").arg("-w").arg("file").succeeds();
    scene
        .ucmd()
        .arg("-w")
        .arg("-w")
        .arg("-w")
        .arg("file")
        .succeeds();
}

#[test]
fn test_gnu_special_filenames() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let perms_before = Permissions::from_mode(0o100_640);
    let perms_after = Permissions::from_mode(0o100_440);

    make_file(at.plus("--"), perms_before.mode());
    scene.ucmd().arg("-w").arg("--").arg("--").succeeds();
    assert_eq!(at.metadata("--").permissions(), perms_after);
    set_permissions(at.plus("--"), perms_before.clone()).unwrap();
    scene.ucmd().arg("--").arg("-w").arg("--").succeeds();
    assert_eq!(at.metadata("--").permissions(), perms_after);
    at.remove("--");

    make_file(at.plus("-w"), perms_before.mode());
    scene.ucmd().arg("-w").arg("--").arg("-w").succeeds();
    assert_eq!(at.metadata("-w").permissions(), perms_after);
    set_permissions(at.plus("-w"), perms_before).unwrap();
    scene.ucmd().arg("--").arg("-w").arg("-w").succeeds();
    assert_eq!(at.metadata("-w").permissions(), perms_after);
}

#[test]
fn test_gnu_special_options() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    scene.ucmd().arg("--").arg("--").arg("file").succeeds();
    scene.ucmd().arg("--").arg("--").fails();
}

/// Every row of the operand matrix from
/// <https://github.com/uutils/coreutils/issues/3147>.
///
/// The left column is the argument list, the right column is the exact list of operands, in order,
/// that must end up being changed. Three files named `f`, `--` and `-w` exist in every case, so a
/// row that expects `[]` is asserting that the arguments are rejected outright rather than being
/// resolved to some file that happens to exist. None of the rows are redundant: they only differ
/// pairwise in where a `--` sits, which is precisely what decides whether a leading-hyphen argument
/// is a mode or a file name.
#[test]
#[cfg(not(target_os = "android"))]
fn test_gnu_usage_matrix() {
    let matrix: &[(&[&str], &[&str])] = &[
        (&["--"], &[]),
        (&["--", "--"], &[]),
        (&["--", "--", "--", "f"], &["--", "f"]),
        (&["--", "--", "-w", "f"], &["-w", "f"]),
        (&["--", "--", "f"], &["f"]),
        (&["--", "-w"], &[]),
        (&["--", "-w", "--", "f"], &["--", "f"]),
        (&["--", "-w", "-w", "f"], &["-w", "f"]),
        (&["--", "-w", "f"], &["f"]),
        (&["--", "f"], &[]),
        (&["-w"], &[]),
        (&["-w", "--"], &[]),
        (&["-w", "--", "--", "f"], &["--", "f"]),
        (&["-w", "--", "-w", "f"], &["-w", "f"]),
        (&["-w", "--", "f"], &["f"]),
        (&["-w", "-w"], &[]),
        (&["-w", "-w", "--", "f"], &["f"]),
        (&["-w", "-w", "-w", "f"], &["f"]),
        (&["-w", "-w", "f"], &["f"]),
        (&["-w", "f"], &["f"]),
        (&["f"], &[]),
        (&["f", "--"], &[]),
        (&["f", "-w"], &["f"]),
        (&["f", "f"], &[]),
        (&["u+gr", "f"], &[]),
        (&["ug,+x", "f"], &[]),
    ];

    for (args, expected) in matrix {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        // 0o644 has no group or other write bit, so `-w` lands on 0o444 under any umask. This test
        // is about which operands get picked, not about umask arithmetic.
        for name in ["f", "--", "-w"] {
            make_file(at.plus(name), 0o644);
        }

        let result = scene.ucmd().arg("-v").args(args).run();
        let context = format!("chmod -v {}", args.join(" "));

        // `-v` names every operand it visits, whether or not the mode ends up changing anything.
        let visited: Vec<&str> = result
            .stdout_str()
            .lines()
            .filter_map(|line| line.strip_prefix("mode of '"))
            .filter_map(|rest| rest.split('\'').next())
            .collect();
        assert_eq!(visited, *expected, "{context}: acted on the wrong operands");

        // A row that names no operand is an error (a missing or invalid mode), never a silent
        // no-op.
        assert_eq!(
            result.succeeded(),
            !expected.is_empty(),
            "{context}: unexpected exit status"
        );

        // Independently of `-v`, nothing outside the expected list may be touched. This is what
        // catches an implementation that mistakes the file named `--` for a separator.
        for name in ["f", "--", "-w"] {
            if !expected.contains(&name) {
                assert_eq!(
                    at.metadata(name).permissions().mode() & 0o7777,
                    0o644,
                    "{context}: {name} should have been left alone"
                );
            }
        }
    }
}

/// `chmod` warns that the umask kept bits the mode asked to remove only when the mode was written
/// in the option-like form, i.e. as a leading-hyphen argument before any `--`. Once `--` has been
/// seen the operand is unambiguously a mode, and the change is applied silently.
#[test]
#[cfg(not(target_os = "android"))]
fn test_umask_conflict_reported_only_for_option_like_mode() {
    // (arguments, resulting permission bits, whether the umask conflict is reported)
    let cases: &[(&[&str], u32, bool)] = &[
        (&["-w", "file"], 0o466, true),
        // A `--` after the mode does not retroactively make it an ordinary operand.
        (&["-w", "--", "file"], 0o466, true),
        (&["file", "-w"], 0o466, true),
        (&["-w", "-w", "--", "file"], 0o466, true),
        // `-f` hides most diagnostics, but not this one, as in GNU.
        (&["-f", "-w", "file"], 0o466, true),
        (&["--", "-w", "file"], 0o466, false),
        (&["--", "-rw", "file"], 0o022, false),
        // What matters is whether the argument itself began with a hyphen, not whether the mode
        // contains an umask-relative clause: these two modes do the same thing, and only the one
        // that looks like an option is reported.
        (&["u+x,-w", "file"], 0o566, false),
        (&["-w,u+x", "file"], 0o566, true),
        (&["--", "-w,u+x", "file"], 0o566, false),
    ];

    for (args, expected_mode, reported) in cases {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        // 0o666 is required: on 0o644 the umask has nothing left to keep, so the conflict never
        // arises and every one of these cases would pass vacuously.
        make_file(at.plus("file"), 0o666);

        let result = scene.ucmd().umask(0o022).args(args).run();
        let context = format!("chmod {}", args.join(" "));

        assert_eq!(
            at.metadata("file").permissions().mode() & 0o7777,
            *expected_mode,
            "{context}: wrong resulting permissions"
        );
        if *reported {
            result.code_is(1);
            assert!(
                result.stderr_str().contains("new permissions are"),
                "{context}: expected the umask conflict to be reported, got {:?}",
                result.stderr_str()
            );
        } else {
            result.success().no_stderr();
        }
    }
}

#[test]
fn test_chmod_dereference_symlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let target = "file";
    let symlink = "symlink";

    at.touch(target);
    set_permissions(at.plus(target), Permissions::from_mode(0o664)).unwrap();
    at.symlink_file(target, symlink);

    // Use --dereference: should modify the target file's permissions
    scene
        .ucmd()
        .arg("--dereference")
        .arg("u+x")
        .arg(symlink)
        .succeeds()
        .no_stderr();
    assert_eq!(at.metadata(target).permissions().mode(), 0o100_764);
    assert_eq!(
        at.symlink_metadata(symlink).permissions().mode(),
        get_expected_symlink_permissions()
    );
}

#[test]
fn test_chmod_no_dereference_symlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let target = "file";
    let symlink = "symlink";

    at.touch(target);
    set_permissions(at.plus(target), Permissions::from_mode(0o664)).unwrap();
    at.symlink_file(target, symlink);

    scene
        .ucmd()
        .arg("--no-dereference")
        .arg("u+x")
        .arg(symlink)
        .succeeds()
        .no_stderr();
    assert_eq!(at.metadata(target).permissions().mode(), 0o100_664);
    assert_eq!(
        at.symlink_metadata(symlink).permissions().mode(),
        get_expected_symlink_permissions()
    );
}

// `--dereference` and `-h`/`--no-dereference` are opposites, so the one given
// last decides whether the target or the link is affected, as GNU does.
#[rstest::rstest]
#[case::no_dereference_last(&["--dereference", "--no-dereference"], 0o100_664)]
#[case::short_no_dereference_last(&["--dereference", "-h"], 0o100_664)]
#[case::dereference_last(&["-h", "--dereference"], 0o100_764)]
#[case::repeated_no_dereference_last(&["-h", "--dereference", "-h"], 0o100_664)]
fn test_chmod_last_dereference_flag_wins(#[case] flags: &[&str], #[case] target_mode: u32) {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let target = "file";
    let symlink = "symlink";

    at.touch(target);
    set_permissions(at.plus(target), Permissions::from_mode(0o664)).unwrap();
    at.symlink_file(target, symlink);

    scene
        .ucmd()
        .args(flags)
        .arg("u+x")
        .arg(symlink)
        .succeeds()
        .no_stderr();
    assert_eq!(at.metadata(target).permissions().mode(), target_mode);
}

#[test]
fn test_chmod_symlink_to_dangling_target_dereference() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dangling_target = "nonexistent_file";
    let symlink = "symlink";

    at.symlink_file(dangling_target, symlink);

    // Use --dereference: should fail due to dangling symlink
    scene
        .ucmd()
        .arg("--dereference")
        .arg("u+x")
        .arg(symlink)
        .fails()
        .stderr_contains(format!("cannot operate on dangling symlink '{symlink}'"));
}

#[test]
fn test_chmod_symlink_target_no_dereference() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file = "a";
    let symlink = "symlink";
    at.touch(file);
    at.symlink_file(file, symlink);
    set_permissions(at.plus(file), Permissions::from_mode(0o644)).unwrap();

    scene
        .ucmd()
        .arg("--no-dereference")
        .arg("755")
        .arg(symlink)
        .succeeds()
        .no_stderr();
    assert_eq!(
        at.symlink_metadata(file).permissions().mode(),
        0o100_644,
        "Expected symlink permissions: {:o}, but got: {:o}",
        0o100_644,
        at.symlink_metadata(file).permissions().mode()
    );
}

#[test]
fn test_chmod_symlink_recursive_final_traversal_flag() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dangling_target = "nonexistent_file";
    let symlink = "symlink";

    at.symlink_file(dangling_target, symlink);

    scene
        .ucmd()
        .arg("755")
        .arg("-R")
        .arg("-H")
        .arg("-L")
        .arg("-H")
        .arg("-L")
        .arg("-P")
        .arg(symlink)
        .succeeds()
        .no_output();
    assert_eq!(
        at.symlink_metadata(symlink).permissions().mode(),
        get_expected_symlink_permissions(),
        "Expected symlink permissions: {:o}, but got: {:o}",
        get_expected_symlink_permissions(),
        at.symlink_metadata(symlink).permissions().mode()
    );
}

#[test]
fn test_chmod_symlink_to_dangling_recursive_no_traverse() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dangling_target = "nonexistent_file";
    let symlink = "symlink";

    at.symlink_file(dangling_target, symlink);

    scene
        .ucmd()
        .arg("755")
        .arg("-R")
        .arg("-P")
        .arg(symlink)
        .succeeds()
        .no_output();
    assert_eq!(
        at.symlink_metadata(symlink).permissions().mode(),
        get_expected_symlink_permissions(),
        "Expected symlink permissions: {:o}, but got: {:o}",
        get_expected_symlink_permissions(),
        at.symlink_metadata(symlink).permissions().mode()
    );
}

#[test]
fn test_chmod_dangling_symlink_recursive_combos() {
    let error_scenarios = [vec!["-R"], vec!["-R", "-H"], vec!["-R", "-L"]];

    for flags in error_scenarios {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        let dangling_target = "nonexistent_file";
        let symlink = "symlink";

        at.symlink_file(dangling_target, symlink);

        let mut ucmd = scene.ucmd();
        ucmd.args(&flags)
            .arg("u+x")
            .umask(0o022)
            .arg(symlink)
            .fails()
            .stderr_is("chmod: cannot operate on dangling symlink 'symlink'\n");
        assert_eq!(
            at.symlink_metadata(symlink).permissions().mode(),
            get_expected_symlink_permissions(),
            "Expected symlink permissions: {:o}, but got: {:o}",
            get_expected_symlink_permissions(),
            at.symlink_metadata(symlink).permissions().mode()
        );
    }
}

/// A symlink operand that is not dereferenced is reported and left alone, even
/// when it dangles, and -R still descends into the directory it points to.
#[rstest::rstest]
#[case::no_dereference(&["-h"], false)]
#[case::recursive_physical(&["-R", "-P"], false)]
#[case::recursive(&["-R", "-h"], true)]
#[case::recursive_follow_operands(&["-R", "-H", "-h"], true)]
#[case::recursive_follow_all(&["-R", "-L", "-h"], true)]
fn test_chmod_verbose_no_dereference_symlink_operands(
    #[case] flags: &[&str],
    #[case] descends: bool,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("s");
    at.touch("s/f");
    at.set_mode("s/f", 0o644);
    at.symlink_file("missing", "dang");
    at.symlink_dir("s", "ls");

    let mut expected = String::from(
        "neither symbolic link 'dang' nor referent has been changed\n\
         neither symbolic link 'ls' nor referent has been changed\n",
    );
    if descends {
        expected.push_str("mode of 'ls/f' changed from 0644 (rw-r--r--) to 0664 (rw-rw-r--)\n");
    }
    ucmd.args(flags)
        .args(&["-v", "g+w", "dang", "ls"])
        .succeeds()
        .stdout_only(expected);
    assert_eq!(
        at.metadata("s/f").permissions().mode() & 0o7777,
        if descends { 0o664 } else { 0o644 }
    );
}

#[test]
fn test_chmod_recursive_dereference_dangling_symlink_below_operand() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    at.symlink_file("missing", "d/dang");

    ucmd.args(&["-v", "-R", "-L", "755", "d"])
        .fails_with_code(1)
        .stderr_is("chmod: cannot operate on dangling symlink 'd/dang'\n")
        .stdout_contains("'d/dang' could not be accessed\n");
}

#[test]
fn test_chmod_recursive_verbose_unstatable_entry_below_operand() {
    use rustix::process::geteuid;

    // `d` loses its search bit before its entries are visited, so `d/f` can
    // be listed but not stat'ed. root ignores directory permissions.
    if geteuid().is_root() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    at.touch("d/f");

    let result = ucmd.args(&["-v", "-R", "u=r", "d"]).run();
    at.set_mode("d", 0o755);
    result
        .code_is(1)
        .stderr_is("chmod: cannot access 'd/f': Permission denied\n")
        .stdout_contains("'d/f' could not be accessed\n");
}

#[test]
fn test_chmod_recursive_dereference_symlink_loop_below_operand() {
    // Errors other than a dangling symlink or EACCES still name the entry.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    std::os::unix::fs::symlink("loop", at.plus("d/loop")).unwrap();
    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::ELOOP));

    ucmd.args(&["-v", "-R", "-L", "755", "d"])
        .fails_with_code(1)
        .stderr_is(format!("chmod: cannot access 'd/loop': {error}\n"))
        .stdout_contains("'d/loop' could not be accessed\n");
}

#[test]
fn test_chmod_traverse_symlink_combo() {
    let scenarios = [
        (
            vec!["-R"], // Should default to "-H"
            0o100_664,
            get_expected_symlink_permissions(),
        ),
        (
            vec!["-R", "-H"],
            0o100_664,
            get_expected_symlink_permissions(),
        ),
        (
            vec!["-R", "-L"],
            0o100_764,
            get_expected_symlink_permissions(),
        ),
        (
            vec!["-R", "-P"],
            0o100_664,
            get_expected_symlink_permissions(),
        ),
    ];

    for (flags, expected_target_perms, expected_symlink_perms) in scenarios {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        let directory = "dir";
        let target = "file";
        let symlink = "symlink";

        at.mkdir(directory);
        at.touch(target);
        at.symlink_file(target, format!("{directory}/{symlink}"));

        set_permissions(at.plus(target), Permissions::from_mode(0o664)).unwrap();

        let mut ucmd = scene.ucmd();
        ucmd.args(&flags)
            .arg("u+x")
            .umask(0o022)
            .arg(directory)
            .succeeds()
            .no_stderr();

        let actual_target = at.metadata(target).permissions().mode();
        assert_eq!(
            actual_target, expected_target_perms,
            "For flags {flags:?}, expected target perms = {expected_target_perms:o}, got = {actual_target:o}",
        );

        let actual_symlink = at
            .symlink_metadata(format!("{directory}/{symlink}"))
            .permissions()
            .mode();
        assert_eq!(
            actual_symlink, expected_symlink_perms,
            "For flags {flags:?}, expected symlink perms = {expected_symlink_perms:o}, got = {actual_symlink:o}",
        );
    }
}

#[test]
fn test_chmod_recursive_symlink_to_directory_command_line() {
    // Test behavior when the symlink itself is a command-line argument
    let scenarios = [
        (vec!["-R"], true), // Default behavior (-H): follow symlinks that are command line args
        (vec!["-R", "-H"], true), // Explicit -H: follow symlinks that are command line args
        (vec!["-R", "-L"], true), // -L: follow all symlinks
        (vec!["-R", "-P"], false), // -P: never follow symlinks
    ];

    for (flags, should_follow_symlink_dir) in scenarios {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        let target_dir = "target_dir";
        let symlink_to_dir = "link_dir";
        let file_in_target = "file_in_target";

        at.mkdir(target_dir);
        at.touch(format!("{target_dir}/{file_in_target}"));
        at.symlink_dir(target_dir, symlink_to_dir);

        set_permissions(
            at.plus(format!("{target_dir}/{file_in_target}")),
            Permissions::from_mode(0o644),
        )
        .unwrap();

        let mut ucmd = scene.ucmd();
        ucmd.args(&flags)
            .arg("go-rwx")
            .arg(symlink_to_dir) // The symlink itself is the command-line argument
            .succeeds()
            .no_stderr();

        let actual_file_perms = at
            .metadata(format!("{target_dir}/{file_in_target}"))
            .permissions()
            .mode();

        if should_follow_symlink_dir {
            // When following symlinks, the file inside the target directory should have its permissions changed
            assert_eq!(
                actual_file_perms, 0o100_600,
                "For flags {flags:?}, expected file perms when following symlinks = 600, got = {actual_file_perms:o}",
            );
        } else {
            // When not following symlinks, the file inside the target directory should be unchanged
            assert_eq!(
                actual_file_perms, 0o100_644,
                "For flags {flags:?}, expected file perms when not following symlinks = 644, got = {actual_file_perms:o}",
            );
        }
    }
}

#[test]
fn test_chmod_recursive_symlink_during_traversal() {
    // Test behavior when symlinks are encountered during directory traversal
    let scenarios = [
        (vec!["-R"], false), // Default behavior (-H): don't follow symlinks encountered during traversal
        (vec!["-R", "-H"], false), // Explicit -H: don't follow symlinks encountered during traversal
        (vec!["-R", "-L"], true),  // -L: follow all symlinks including those found during traversal
        (vec!["-R", "-P"], false), // -P: never follow symlinks
    ];

    for (flags, should_follow_symlink_dir) in scenarios {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        let directory = "dir";
        let target_dir = "target_dir";
        let symlink_to_dir = "link_dir";
        let file_in_target = "file_in_target";

        at.mkdir(directory);
        at.mkdir(target_dir);
        at.touch(format!("{target_dir}/{file_in_target}"));
        at.symlink_dir(target_dir, format!("{directory}/{symlink_to_dir}"));

        set_permissions(
            at.plus(format!("{target_dir}/{file_in_target}")),
            Permissions::from_mode(0o644),
        )
        .unwrap();

        let mut ucmd = scene.ucmd();
        ucmd.args(&flags)
            .arg("go-rwx")
            .arg(directory) // The directory is the command-line argument
            .succeeds()
            .no_stderr();

        let actual_file_perms = at
            .metadata(format!("{target_dir}/{file_in_target}"))
            .permissions()
            .mode();

        if should_follow_symlink_dir {
            // When following symlinks, the file inside the target directory should have its permissions changed
            assert_eq!(
                actual_file_perms, 0o100_600,
                "For flags {flags:?}, expected file perms when following symlinks = 600, got = {actual_file_perms:o}",
            );
        } else {
            // When not following symlinks, the file inside the target directory should be unchanged
            assert_eq!(
                actual_file_perms, 0o100_644,
                "For flags {flags:?}, expected file perms when not following symlinks = 644, got = {actual_file_perms:o}",
            );
        }
    }
}

#[test]
fn test_chmod_recursive_symlink_combinations() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let directory = "dir";
    let target_dir = "target_dir";
    let target_file = "target_file";
    let symlink_to_dir = "link_dir";
    let symlink_to_file = "link_file";
    let file_in_target = "file";

    at.mkdir(directory);
    at.mkdir(target_dir);
    at.touch(target_file);
    at.touch(format!("{target_dir}/{file_in_target}"));
    at.symlink_dir(target_dir, format!("{directory}/{symlink_to_dir}"));
    at.symlink_file(target_file, format!("{directory}/{symlink_to_file}"));

    set_permissions(at.plus(target_file), Permissions::from_mode(0o644)).unwrap();
    set_permissions(
        at.plus(format!("{target_dir}/{file_in_target}")),
        Permissions::from_mode(0o644),
    )
    .unwrap();

    // Test with -R -L (follow all symlinks)
    scene
        .ucmd()
        .arg("-R")
        .arg("-L")
        .arg("go-rwx")
        .arg(directory)
        .succeeds()
        .no_stderr();

    // Both target file and file in target directory should have permissions changed
    assert_eq!(at.metadata(target_file).permissions().mode(), 0o100_600);
    assert_eq!(
        at.metadata(format!("{target_dir}/{file_in_target}"))
            .permissions()
            .mode(),
        0o100_600
    );
}

#[test]
#[cfg(target_os = "linux")]
fn test_chmod_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a file with non-UTF-8 name
    // Using bytes that form an invalid UTF-8 sequence
    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);

    // Create the file using OpenOptions with the non-UTF-8 name
    OpenOptions::new()
        .mode(0o644)
        .create(true)
        .write(true)
        .truncate(true)
        .open(at.plus(non_utf8_name))
        .unwrap();

    // Verify initial permissions
    let initial_perms = metadata(at.plus(non_utf8_name))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(initial_perms & 0o777, 0o644);

    // Test chmod with the non-UTF-8 filename
    scene
        .ucmd()
        .arg("755")
        .arg(non_utf8_name)
        .succeeds()
        .no_stderr();

    // Verify permissions were changed
    let new_perms = metadata(at.plus(non_utf8_name))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(new_perms & 0o777, 0o755);

    // Test with multiple non-UTF-8 files
    let non_utf8_bytes2 = b"file_\xC0\x80.dat";
    let non_utf8_name2 = OsStr::from_bytes(non_utf8_bytes2);

    OpenOptions::new()
        .mode(0o666)
        .create(true)
        .write(true)
        .truncate(true)
        .open(at.plus(non_utf8_name2))
        .unwrap();

    // Change permissions on both files at once
    scene
        .ucmd()
        .arg("644")
        .arg(non_utf8_name)
        .arg(non_utf8_name2)
        .succeeds()
        .no_stderr();

    // Verify both files have the new permissions
    assert_eq!(
        metadata(at.plus(non_utf8_name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644
    );
    assert_eq!(
        metadata(at.plus(non_utf8_name2))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644
    );
}

#[test]
fn test_chmod_operator_only_still_calls_syscall() {
    use rustix::process::geteuid;

    // An operator with no permission letters ('+', '-', '=') leaves the mode
    // bits unchanged, yet chmod must still issue the chmod(2) call so that a
    // lack of permission is reported instead of silently succeeding. As a
    // non-root user, '/' (owned by root) is a file we cannot chmod.
    if geteuid().is_root() {
        return;
    }
    if metadata("/").map_or(0, |m| m.uid()) != 0 {
        return; // '/' is not root-owned in this environment
    }

    for op in ["+", "-", "="] {
        new_ucmd!()
            .arg(op)
            .arg("/")
            .fails()
            .code_is(1)
            .stderr_contains("changing permissions of '/'");
    }
}

#[cfg(not(any(target_os = "redox", target_os = "fuchsia")))]
#[rstest::rstest]
#[case(20)]
#[case(64)]
fn test_chmod_recursive_does_not_exhaust_fds(#[case] fd_limit: u64) {
    use rlimit::Resource;
    use std::path::PathBuf;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let mut current = PathBuf::from("deep");
    at.mkdir(&current);
    let mut paths = vec![current.clone()];
    for _ in 0..256 {
        current.push("d");
        at.mkdir(&current);
        paths.push(current.clone());
    }
    at.touch(current.join("file"));
    paths.push(current.join("file"));
    // Exercise sibling processing again after returning to evicted ancestors.
    for path in &paths[..paths.len() - 1] {
        at.touch(path.join("sibling"));
    }
    for flags in ["-RP", "-RH", "-RL"] {
        for path in &paths {
            at.set_mode(path.to_str().unwrap(), 0o755);
        }
        scene
            .ucmd()
            .limit(Resource::NOFILE, fd_limit, fd_limit)
            .args(&[flags, "700", "deep"])
            .succeeds()
            .no_stderr();
        for path in &paths {
            assert_eq!(
                at.metadata(path.to_str().unwrap()).permissions().mode() & 0o777,
                0o700
            );
        }
        for path in &paths[..paths.len() - 1] {
            assert_eq!(
                at.metadata(path.join("sibling").to_str().unwrap())
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
    }
}

#[cfg(not(any(target_os = "redox", target_os = "fuchsia")))]
#[rstest::rstest]
#[case(None)]
#[case(Some("-f"))]
#[case(Some("-v"))]
fn test_chmod_recursive_fd_limit_continues_after_errors(
    #[case] flag: Option<&str>,
    #[values(20, 64)] fd_limit: u64,
) {
    use rlimit::Resource;
    use std::path::PathBuf;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let mut current = PathBuf::from("deep");
    let mut siblings = Vec::new();
    let mut unreadable = Vec::new();
    for depth in 0..80 {
        at.mkdir(&current);
        at.set_mode(current.to_str().unwrap(), 0o700);
        let sibling = current.join("sibling");
        make_file(at.plus(&sibling), 0o600);
        siblings.push(sibling);
        if [4, 40, 78].contains(&depth) {
            let blocked = current.join("blocked");
            at.mkdir(&blocked);
            at.set_mode(blocked.to_str().unwrap(), 0o311);
            unreadable.push(blocked);
        }
        current.push("d");
    }
    make_file(at.plus("after"), 0o600);
    let mut ucmd = scene.ucmd();
    if let Some(flag) = flag {
        ucmd.arg(flag);
    }
    let result = ucmd
        .limit(Resource::NOFILE, fd_limit, fd_limit)
        .args(&["-R", "o=r", "deep", "after"])
        .fails_with_code(1);
    if flag == Some("-f") {
        result.no_output();
    } else {
        assert_eq!(result.stderr_str().lines().count(), unreadable.len());
        for path in &unreadable {
            result.stderr_contains(format!(
                "chmod: cannot read directory '{}': Permission denied\n",
                path.display()
            ));
            if flag == Some("-v") {
                result.stdout_contains(format!("'{}' could not be accessed\n", path.display()));
            }
        }
    }
    // Errors in one subtree must not prevent siblings or later operands from
    // being changed, including after returning to evicted directory frames.
    for path in siblings.iter().chain([PathBuf::from("after")].iter()) {
        assert_eq!(at.metadata(path).permissions().mode() & 0o777, 0o604);
    }
    for path in unreadable {
        at.set_mode(path.to_str().unwrap(), 0o755);
    }
}

#[cfg(not(any(target_os = "redox", target_os = "fuchsia")))]
#[rstest::rstest]
#[case(20)]
#[case(64)]
fn test_chmod_recursive_symlink_chain_does_not_exhaust_fds(#[case] fd_limit: u64) {
    use rlimit::Resource;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("targets");
    for i in 0..256 {
        at.mkdir(format!("targets/d{i}"));
        at.set_mode(format!("targets/d{i}"), 0o755);
    }
    at.symlink_dir("targets/d0", "start");
    for i in 0..255 {
        at.symlink_dir(format!("targets/d{}", i + 1), format!("targets/d{i}/next"));
    }
    at.touch("targets/d255/file");
    // The back edge must be detected using the open directory's identity.
    at.symlink_dir("targets/d0", "targets/d255/cycle");
    scene
        .ucmd()
        .limit(Resource::NOFILE, fd_limit, fd_limit)
        .args(&["-RL", "700", "start"])
        .succeeds()
        .no_stderr();
    for i in 0..256 {
        assert_eq!(
            at.metadata(format!("targets/d{i}")).permissions().mode() & 0o777,
            0o700
        );
    }
    assert_eq!(
        at.metadata("targets/d255/file").permissions().mode() & 0o777,
        0o700
    );
    // Directory-only symbolic modes must also work beyond the pathname's
    // symlink limit; use the metadata obtained relative to the directory fd.
    at.set_mode("targets/d255/file", 0o600);
    for i in 0..256 {
        at.set_mode(format!("targets/d{i}"), 0o600);
    }
    scene
        .ucmd()
        .limit(Resource::NOFILE, fd_limit, fd_limit)
        .args(&["-RL", "u+X", "start"])
        .succeeds()
        .no_stderr();
    for i in 0..256 {
        assert_eq!(
            at.metadata(format!("targets/d{i}")).permissions().mode() & 0o777,
            0o700
        );
    }
    assert_eq!(
        at.metadata("targets/d255/file").permissions().mode() & 0o777,
        0o600
    );
}

#[cfg(not(target_os = "redox"))]
#[test]
fn test_chmod_recursive_dangling_symlink_past_path_max() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("targets");
    for index in 0..300 {
        at.mkdir(format!("targets/d{index}"));
    }
    at.symlink_dir("targets/d0", "start");
    let mut dangling_path = String::from("start");
    for index in 0..299 {
        at.symlink_dir(
            format!("targets/d{}", index + 1),
            format!("targets/d{index}/next_directory"),
        );
        dangling_path.push_str("/next_directory");
    }
    at.relative_symlink_file("missing", "targets/d299/dangling");
    dangling_path.push_str("/dangling");

    // The diagnostic path exceeds PATH_MAX, but descriptor-relative lookups
    // still identify the final entry as a dangling symbolic link.
    ucmd.args(&["-RL", "700", "start"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(format!(
            "chmod: cannot operate on dangling symlink '{dangling_path}'\n"
        ));
}

#[test]
fn test_chmod_reports_every_failing_operand() {
    use rustix::process::geteuid;

    // Every operand is tried and every failure reported, as GNU does: '-f'
    // hides the messages but keeps the exit status, and '-v' still says what
    // could not be changed. As above, '/' is a file a non-root user cannot
    // chmod.
    if geteuid().is_root() || metadata("/").map_or(0, |m| m.uid()) != 0 {
        return;
    }

    // The errno text differs between systems: '/' is read-only on macOS.
    let result = new_ucmd!().args(&["0", "/", "/"]).fails_with_code(1);
    result.no_stdout();
    let lines: Vec<&str> = result.stderr_str().lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    for line in lines {
        assert!(
            line.starts_with("chmod: changing permissions of '/': "),
            "{line}"
        );
    }
    new_ucmd!()
        .args(&["-f", "0", "/", "/"])
        .fails_with_code(1)
        .no_output();
    new_ucmd!()
        .args(&["-v", "-f", "0", "/", "/"])
        .fails_with_code(1)
        .no_stderr()
        .stdout_contains("failed to change mode of '/' from");
}

#[test]
fn test_chmod_colored_output() {
    // Test colored help message
    new_ucmd!()
        .arg("--help")
        .env("CLICOLOR_FORCE", "1")
        .env("LANG", "en_US.UTF-8")
        .succeeds()
        .stdout_contains("\x1b[1m\x1b[4mUsage:\x1b[0m") // Bold+underline "Usage:"
        .stdout_contains("\x1b[1m\x1b[4mArguments:\x1b[0m"); // Bold+underline "Arguments:"

    // Test colored error message for invalid option
    new_ucmd!()
        .arg("--invalid-option")
        .env("CLICOLOR_FORCE", "1")
        .env("LANG", "en_US.UTF-8")
        .fails()
        .code_is(1)
        .stderr_contains("\x1b[31merror\x1b[0m") // Red "error"
        .stderr_contains("\x1b[33m--invalid-option\x1b[0m"); // Yellow invalid option

    // Test French localized colored error message (needs the locale installed
    // on the system)
    if uutests::util::is_locale_available("fr_FR.UTF-8") {
        new_ucmd!()
            .arg("--invalid-option")
            .env("CLICOLOR_FORCE", "1")
            .env("LC_ALL", "fr_FR.UTF-8")
            .fails()
            .code_is(1)
            .stderr_contains("\x1b[31merreur\x1b[0m") // Red "erreur" in French
            .stderr_contains("\x1b[33m--invalid-option\x1b[0m"); // Yellow invalid option
    } else {
        println!("Skipping French case: locale fr_FR.UTF-8 is not available");
    }
}

#[test]
fn test_chmod_symlink_cycles() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir_all("a/b/c");
    at.symlink_dir("a", "a/b/c/d");

    // Pin the directory modes so the assertions below don't depend on the ambient
    // umask (a fresh mkdir under umask 077/027 would not be 0755).
    at.set_mode("a", 0o755);
    at.set_mode("a/b", 0o755);
    at.set_mode("a/b/c", 0o755);

    // spell-checker:disable
    scene
        .ucmd()
        .arg("-vRL")
        .arg("+r")
        .arg("a")
        .run()
        .stdout_contains_line("mode of 'a' retained as 0755 (rwxr-xr-x)")
        .stdout_contains_line("mode of 'a/b' retained as 0755 (rwxr-xr-x)")
        .stdout_contains_line("mode of 'a/b/c' retained as 0755 (rwxr-xr-x)")
        .stdout_contains_line("mode of 'a/b/c/d' retained as 0755 (rwxr-xr-x)")
        .stdout_does_not_contain("mode of 'a/b/c/d/b' retained as 0755 (rwxr-xr-x)")
        .stdout_does_not_contain("mode of 'a/b/c/d/b/c' retained as 0755 (rwxr-xr-x)")
        .stdout_does_not_contain("mode of 'a/b/c/d/b/c/d' retained as 0755 (rwxr-xr-x)");
    // spell-checker:enable
}

#[test]
fn test_chmod_symlink_two_links_same_dir() {
    // Two symlinks pointing at the same directory is NOT a cycle: neither link is
    // an ancestor of the other, so the target's contents must be visited through
    // *both* links (and through the real directory). This guards the backtracking
    // in the cycle-detection logic against false positives.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // spell-checker:disable
    at.mkdir_all("base/realdir");
    at.touch("base/realdir/file");
    at.symlink_dir("base/realdir", "base/link1");
    at.symlink_dir("base/realdir", "base/link2");

    // Assert on the path only (not the mode bits), so the test is robust to the
    // file's umask-dependent permissions across platforms.
    scene
        .ucmd()
        .arg("-vRL")
        .arg("+r")
        .arg("base")
        .run()
        .stdout_contains("mode of 'base/realdir/file'")
        .stdout_contains("mode of 'base/link1/file'")
        .stdout_contains("mode of 'base/link2/file'");
    // spell-checker:enable
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_bad_operator() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["g+rw?x", "probe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid operator"), "{stderr}");
        // The caret lands on `?`, the fifth character of the mode.
        assert_eq!(result.caret_column(), Some(5), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_into_the_second_clause() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["o=r,ug!w", "probe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        // Clauses are parsed one at a time, but the caret is placed in the
        // whole mode: `!` is its seventh character.
        assert_eq!(result.caret_column(), Some(7), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_marks_a_clause_with_no_operator() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["go", "probe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid mode"), "{stderr}");
        assert_eq!(result.caret_column(), Some(1), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_marks_a_non_octal_mode() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        ucmd.terminal_sim_stderr()
            .args(&["779", "probe"])
            .fails_with_code(1)
            .stderr_contains("779");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_into_a_negative_mode() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        // A leading-dash mode is pulled out of the argument list before clap
        // sees it, but the caret still lands on `%`, its fourth character.
        let result = ucmd
            .terminal_sim_stderr()
            .args(&["-rw%x", "probe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid operator"), "{stderr}");
        assert_eq!(result.caret_column(), Some(4), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_into_the_right_negative_mode() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        // Several negative modes are joined into one mode string before being
        // parsed, but the caret still lands on `%` inside the one argument
        // that carries the bad clause.
        let result = ucmd
            .terminal_sim_stderr()
            .args(&["-w", "-r%x", "probe"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid operator"), "{stderr}");
        // Column 6 of `-w -r%x probe` is the `%`.
        assert_eq!(result.caret_column(), Some(6), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_mode_not_a_file_with_the_same_name() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("g+rw?x");

        // The file is named exactly like the mode; the caret belongs to the
        // mode operand, the first of the two.
        let result = ucmd
            .terminal_sim_stderr()
            .args(&["g+rw?x", "g+rw?x"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid operator"), "{stderr}");
        assert_eq!(result.caret_column(), Some(5), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        // The test harness pipes stderr, so the report must not appear.
        ucmd.args(&["g+rw?x", "probe"])
            .fails_with_code(1)
            .usage_error("invalid mode: 'g+rw?x'");
    }

    #[cfg(unix)]
    #[test]
    fn test_quiet_stays_quiet() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("probe");

        // -f suppresses the message entirely, report included.
        ucmd.terminal_sim_stderr()
            .args(&["-f", "g+rw?x", "probe"])
            .fails_with_code(1)
            .no_output();
    }
}

#[test]
fn test_overlong_path_reports_os_error_and_continues() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.touch("valid");
    // Every component exists, but the unnormalized operand exceeds PATH_MAX.
    let path = "./".repeat(4096);
    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::ENAMETOOLONG));
    for flags in [vec![], vec!["-R"]] {
        set_permissions(ts.fixtures.plus("valid"), Permissions::from_mode(0o600)).unwrap();
        let result = ts
            .ucmd()
            .args(&flags)
            .arg("700")
            .arg(&path)
            .arg("valid")
            .fails_with_code(1);
        result.stderr_is(format!("chmod: cannot access '{path}': {error}\n"));
        assert_eq!(
            ts.fixtures.metadata("valid").permissions().mode() & 0o777,
            0o700
        );
    }
    ts.ucmd()
        .arg("--reference")
        .arg(&path)
        .arg("valid")
        .fails_with_code(1)
        .stderr_is(format!(
            "chmod: failed to get attributes of '{path}': {error}\n"
        ));
}

#[test]
fn test_chmod_verbose_reports_inaccessible_operand() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.set_mode("f", 0o644);
    ucmd.args(&["-v", "644", "missing", "f/", "f"])
        .fails_with_code(1)
        .stdout_is(
            "'missing' could not be accessed\n\
             'f/' could not be accessed\n\
             mode of 'f' retained as 0644 (rw-r--r--)\n",
        )
        .stderr_is(
            "chmod: cannot access 'missing': No such file or directory\n\
             chmod: cannot access 'f/': Not a directory\n",
        );
}

#[test]
fn test_chmod_verbose_quiet_still_reports_inaccessible_operand() {
    new_ucmd!()
        .args(&["-v", "-f", "644", "missing"])
        .fails_with_code(1)
        .stdout_is("'missing' could not be accessed\n")
        .no_stderr();
}

#[test]
fn test_chmod_changes_does_not_report_inaccessible_operand() {
    new_ucmd!()
        .args(&["-c", "644", "missing"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("chmod: cannot access 'missing': No such file or directory\n");
}

#[cfg(unix)]
#[test]
fn test_recursive_dereference_changes_link_targets() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("tree");
    at.touch("target");
    set_permissions(at.plus("target"), Permissions::from_mode(0o600)).unwrap();
    // Relative, as `ln -s ../target tree/link` makes it: `symlink_file` would
    // prefix the fixture path and leave the link dangling.
    at.relative_symlink_file("../target", "tree/link");
    scene
        .ucmd()
        .args(&["-R", "--dereference", "g+r", "tree"])
        .succeeds()
        .no_output();
    assert_eq!(at.metadata("target").permissions().mode() & 0o777, 0o640);
}

#[cfg(target_os = "linux")]
#[rstest::rstest]
#[case::verbose(&["-v"], &["first", "dir/second"])]
#[case::changes(&["-c"], &["first", "dir/second"])]
#[case::recursive_verbose(&["-R", "-v"], &["first", "dir"])]
#[case::recursive_changes(&["-R", "-c"], &["first", "dir"])]
fn test_chmod_reports_stdout_write_error_once(#[case] flags: &[&str], #[case] operands: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("first");
    at.touch("dir/second");
    for path in ["first", "dir/second"] {
        set_permissions(at.plus(path), Permissions::from_mode(0o600)).unwrap();
    }
    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    ucmd.args(flags)
        .arg("755")
        .args(operands)
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is("chmod: write error: No space left on device\n");

    // Modes are still changed after the first failed write.
    assert_eq!(at.metadata("first").permissions().mode() & 0o777, 0o755);
    assert_eq!(
        at.metadata("dir/second").permissions().mode() & 0o777,
        0o755
    );
}

#[cfg(target_os = "linux")]
#[test]
fn test_chmod_reports_stdout_write_error_after_other_errors() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    set_permissions(at.plus("a"), Permissions::from_mode(0o600)).unwrap();
    set_permissions(at.plus("b"), Permissions::from_mode(0o600)).unwrap();
    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    ucmd.args(&["-v", "755", "a", "missing", "b"])
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_is(
            "chmod: cannot access 'missing': No such file or directory\n\
             chmod: write error: No space left on device\n",
        );

    assert_eq!(at.metadata("a").permissions().mode() & 0o777, 0o755);
    assert_eq!(at.metadata("b").permissions().mode() & 0o777, 0o755);
}

/// A directory reached through a symlink in the tree gets its mode changed
/// with --dereference, but only -L descends into it. Without --dereference
/// the link is left alone.
#[rstest]
#[case::default(&["-R"], 0o700)]
#[case::traverse_operands(&["-R", "-H"], 0o700)]
#[case::dereference(&["-R", "--dereference"], 0o740)]
#[case::dereference_traverse_operands(&["-R", "-H", "--dereference"], 0o740)]
fn test_recursive_dereference_directory_link_in_tree(
    #[case] flags: &[&str],
    #[case] dir_mode: u32,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("tree");
    at.mkdir("dir");
    at.touch("dir/f");
    at.set_mode("dir", 0o700);
    at.set_mode("dir/f", 0o600);
    at.relative_symlink_dir("../dir", "tree/link");

    ucmd.args(flags)
        .args(&["g+r", "tree"])
        .succeeds()
        .no_output();

    let mode = |file| at.metadata(file).permissions().mode() & 0o7777;
    assert_eq!(mode("dir"), dir_mode);
    assert_eq!(mode("dir/f"), 0o600);
}

#[test]
fn test_recursive_dereference_dangling_link_in_tree() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("tree");
    at.relative_symlink_file("missing", "tree/link");

    scene
        .ucmd()
        .args(&["-v", "-R", "--dereference", "u+r", "tree"])
        .fails_with_code(1)
        .stdout_contains("'tree/link' could not be accessed\n")
        .stderr_is("chmod: cannot dereference 'tree/link': No such file or directory\n");
    // -f hides the message, not the failure.
    scene
        .ucmd()
        .args(&["-f", "-R", "--dereference", "u+r", "tree"])
        .fails_with_code(1)
        .no_output();
}

#[test]
fn test_recursive_dereference_preserve_root_link_in_tree() {
    // With --dereference, a symlink to '/' met in the tree would change '/'
    // itself, so --preserve-root refuses it and the walk goes on. `u+u`
    // changes nothing, should the check ever let it by.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("tree");
    at.touch("tree/f");
    at.symlink_dir("/", "tree/link");

    ucmd.args(&["-v", "-R", "--dereference", "--preserve-root"])
        .args(&["u+u", "tree"])
        .fails_with_code(1)
        .stdout_contains("mode of 'tree/f' retained as")
        .stdout_does_not_contain("'tree/link'")
        .stderr_is(
            "chmod: it is dangerous to operate recursively on 'tree/link' (same as '/')\n\
             chmod: use --no-preserve-root to override this failsafe\n",
        );
}
