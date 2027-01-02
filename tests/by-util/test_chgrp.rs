// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (words) nosuchgroup groupname conservé fchownat fstatat newfstatat

#[cfg(target_os = "linux")]
use rstest::rstest;
use rustix::process::getegid;
#[cfg(not(target_vendor = "apple"))]
use rustix::process::getgroups;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStringExt;
use uutests::{at_and_ucmd, new_ucmd};
use uutests::{util::TestScenario, util_name};

#[test]
fn test_invalid_option() {
    new_ucmd!().arg("-w").arg("/").fails();
}

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

static DIR: &str = "/dev";

// we should always get both arguments, regardless of whether --reference was used
#[test]
fn test_help() {
    new_ucmd!()
        .arg("--help")
        .succeeds()
        .stdout_contains("Arguments:");
}

#[test]
fn test_help_ref() {
    new_ucmd!()
        .arg("--help")
        .arg("--reference=ref_file")
        .succeeds()
        .stdout_contains("Arguments:");
}

#[test]
fn test_ref_help() {
    new_ucmd!()
        .arg("--reference=ref_file")
        .arg("--help")
        .succeeds()
        .stdout_contains("Arguments:");
}

#[test]
fn test_invalid_group() {
    new_ucmd!()
        .arg("__nosuchgroup__")
        .arg("/")
        .fails()
        .stderr_is("chgrp: invalid group: '__nosuchgroup__'\n");
}

#[test]
fn test_invalid_group_with_colon_prefix() {
    // The `:gid` format is only accepted by --from, not for the group operand
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    let gid = getegid().as_raw();
    ucmd.arg(format!(":{gid}"))
        .arg("file")
        .fails_with_code(1)
        .stderr_is(format!("chgrp: invalid group: ':{gid}'\n"));
}

#[test]
fn test_error_1() {
    if !getegid().is_root() {
        new_ucmd!().arg("bin").arg(DIR).fails().stderr_contains(
            // linux fails with "Operation not permitted (os error 1)"
            // because of insufficient permissions,
            // android fails with "Permission denied (os error 13)"
            // because it can't resolve /proc (even though it can resolve /proc/self/)
            "chgrp: changing group of '/dev': ",
        );
    }
}

#[test]
fn test_fail_silently() {
    if !getegid().is_root() {
        for opt in ["-f", "--silent", "--quiet", "--sil", "--qui"] {
            new_ucmd!()
                .arg(opt)
                .arg("bin")
                .arg(DIR)
                .run()
                .fails_silently();
        }
    }
}

#[test]
fn test_preserve_root() {
    // It's weird that on OS X, `realpath /etc/..` returns '/private'
    new_ucmd!()
        .arg("--preserve-root")
        .arg("-R")
        .arg("bin")
        .arg("/")
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on '/'\nchgrp: use --no-preserve-root to override this failsafe\n");
    for d in [
        "/////dev///../../../../",
        "../../../../../../../../../../../../../../",
        "./../../../../../../../../../../../../../../",
    ] {
        let expected_error = format!(
            "chgrp: it is dangerous to operate recursively on '{d}' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n",
        );
        new_ucmd!()
            .arg("--preserve-root")
            .arg("-R")
            .arg("bin")
            .arg(d)
            .fails()
            .stderr_is(expected_error);
    }
}

#[test]
fn test_preserve_root_symlink() {
    let file = "test_chgrp_symlink2root";
    for d in [
        "/",
        "//",
        "///",
        "////dev//../../../../",
        "..//../../..//../..//../../../../../../../../",
        ".//../../../../../../..//../../../../../../../",
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.symlink_file(d, file);
        let expected_error = "chgrp: it is dangerous to operate recursively on 'test_chgrp_symlink2root' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n";
        ucmd.arg("--preserve-root")
            .arg("-HR")
            .arg("bin")
            .arg(file)
            .fails()
            .stderr_is(expected_error);
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("///dev", file);
    ucmd.arg("--preserve-root")
        .arg("-HR")
        .arg("bin").arg(format!(".//{file}/..//..//../../"))
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on './/test_chgrp_symlink2root/..//..//../../' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n");

    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("/", "__root__");
    ucmd.arg("--preserve-root")
        .arg("-R")
        .arg("bin").arg("__root__/.")
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on '__root__/.' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n");
}

#[test]
fn test_preserve_root_symlink_cwd_root() {
    new_ucmd!()
        .current_dir("/")
        .arg("--preserve-root")
        .arg("-R")
        .arg("bin").arg(".")
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on '.' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n");
    new_ucmd!()
        .current_dir("/")
        .arg("--preserve-root")
        .arg("-R")
        .arg("bin").arg("/.")
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on '/.' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n");
    new_ucmd!()
        .current_dir("/")
        .arg("--preserve-root")
        .arg("-R")
        .arg("bin").arg("..")
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on '..' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n");
    new_ucmd!()
        .current_dir("/")
        .arg("--preserve-root")
        .arg("-R")
        .arg("bin").arg("/..")
        .fails()
        .stderr_is("chgrp: it is dangerous to operate recursively on '/..' (same as '/')\nchgrp: use --no-preserve-root to override this failsafe\n");
    new_ucmd!()
        .current_dir("/")
        .arg("--preserve-root")
        .arg("-R")
        .arg("bin")
        .arg("...")
        .fails()
        .stderr_is("chgrp: cannot access '...': No such file or directory\n");
}

#[test]
#[cfg(target_os = "linux")]
fn test_reference() {
    // skip for root or MS-WSL
    // * MS-WSL is bugged (as of 2019-12-25), allowing non-root accounts su-level privileges for `chgrp`
    // * for MS-WSL, succeeds and stdout == 'group of /etc retained as root'
    if !(getegid().is_root() || uutests::util::is_wsl_1()) {
        new_ucmd!()
            .arg("-v")
            .arg("--reference=/etc/passwd")
            .arg("/etc")
            .fails()
            // group name can differ, so just check the first part of the message
            .stderr_contains("chgrp: changing group of '/etc': Operation not permitted\n")
            .stdout_contains("failed to change group of '/etc' from ");
    }
}

#[test]
#[cfg(target_vendor = "apple")]
fn test_reference() {
    new_ucmd!()
        .arg("-v")
        .arg("--reference=ref_file")
        .arg("/etc")
        .fails()
        // group name can differ, so just check the first part of the message
        .stderr_contains("chgrp: changing group of '/etc': Operation not permitted\n")
        .stdout_contains("failed to change group of '/etc' from ");
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_reference_multi_no_equal() {
    new_ucmd!()
        .arg("-v")
        .arg("--reference")
        .arg("ref_file")
        .arg("file1")
        .arg("file2")
        .succeeds()
        .stdout_contains("group of 'file1' retained as ")
        .stdout_contains("\ngroup of 'file2' retained as ")
        .no_stderr();
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_reference_last() {
    new_ucmd!()
        .arg("-v")
        .arg("file1")
        .arg("file2")
        .arg("file3")
        .arg("--reference")
        .arg("ref_file")
        .succeeds()
        .stdout_contains("group of 'file1' retained as ")
        .stdout_contains("\ngroup of 'file2' retained as ")
        .stdout_contains("\ngroup of 'file3' retained as ")
        .no_stderr();
}

#[test]
fn test_missing_files() {
    new_ucmd!()
        .arg("-v")
        .arg("groupname")
        .fails()
        .stderr_contains(
            "error: the following required arguments were not provided:\n  <FILE>...\n",
        );
}

#[test]
#[cfg(target_os = "linux")]
fn test_big_p() {
    if !getegid().is_root() {
        new_ucmd!()
            .arg("-RP")
            .arg("bin")
            .arg("/proc/self/cwd")
            .fails()
            .stderr_contains(
                "chgrp: changing group of '/proc/self/cwd': Operation not permitted\n",
            );
    }
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_big_h() {
    if !getegid().is_root() {
        assert!(
            new_ucmd!()
                .arg("-RH")
                .arg("bin")
                .arg("/proc/self/fd")
                .fails()
                .stderr_str()
                .lines()
                .fold(0, |acc, _| acc + 1)
                > 1
        );
    }
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn basic_succeeds() {
    let (at, mut ucmd) = at_and_ucmd!();
    // if there are no groups we can't run this test.
    if let Some(group) = getgroups().unwrap().first() {
        at.touch("f1");
        ucmd.arg(group.as_raw().to_string())
            .arg("f1")
            .succeeds()
            .no_output();
    }
}

#[test]
fn test_no_change() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    ucmd.arg("").arg(at.plus("file")).succeeds();
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_permission_denied() {
    use std::os::unix::fs::PermissionsExt;

    if let Some(group) = getgroups().unwrap().first() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("dir");
        at.touch("dir/file");
        std::fs::set_permissions(at.plus("dir"), PermissionsExt::from_mode(0o0000)).unwrap();
        ucmd.arg("-R")
            .arg(group.as_raw().to_string())
            .arg("dir")
            .fails()
            .stderr_only("chgrp: cannot access 'dir': Permission denied\n");
    }
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_subdir_permission_denied() {
    use std::os::unix::fs::PermissionsExt;

    if let Some(group) = getgroups().unwrap().first() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("dir");
        at.mkdir("dir/subdir");
        at.touch("dir/subdir/file");
        std::fs::set_permissions(at.plus("dir/subdir"), PermissionsExt::from_mode(0o0000)).unwrap();
        ucmd.arg("-R")
            .arg(group.as_raw().to_string())
            .arg("dir")
            .fails()
            .stderr_only("chgrp: cannot access 'dir/subdir': Permission denied\n");
    }
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_traverse_symlinks() {
    use std::os::unix::fs::MetadataExt;
    let groups = getgroups().unwrap();
    if groups.len() < 2 {
        return;
    }
    let (first_group, second_group) = (groups[0], groups[1]);

    for (args, traverse_first, traverse_second) in [
        (&[][..] as &[&str], false, false),
        (&["-H"][..], true, false),
        (&["-P"][..], false, false),
        (&["-L"][..], true, true),
    ] {
        let scenario = TestScenario::new(util_name!());

        let (at, mut ucmd) = (scenario.fixtures.clone(), scenario.ucmd());

        at.mkdir("dir");
        at.mkdir("dir2");
        at.touch("dir2/file");
        at.mkdir("dir3");
        at.touch("dir3/file");
        at.symlink_dir("dir2", "dir/dir2_ln");
        at.symlink_dir("dir3", "dir3_ln");

        scenario
            .ccmd("chgrp")
            .arg(first_group.to_string())
            .arg("dir2/file")
            .arg("dir3/file")
            .succeeds();

        assert_eq!(
            at.plus("dir2/file").metadata().unwrap().gid(),
            first_group.as_raw()
        );
        assert_eq!(
            at.plus("dir3/file").metadata().unwrap().gid(),
            first_group.as_raw()
        );

        ucmd.arg("-R")
            .args(args)
            .arg(second_group.to_string())
            .arg("dir")
            .arg("dir3_ln")
            .succeeds()
            .no_stderr();

        assert_eq!(
            at.plus("dir2/file").metadata().unwrap().gid(),
            if traverse_second {
                second_group.as_raw()
            } else {
                first_group.as_raw()
            }
        );
        assert_eq!(
            at.plus("dir3/file").metadata().unwrap().gid(),
            if traverse_first {
                second_group.as_raw()
            } else {
                first_group.as_raw()
            }
        );
    }
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_from_option() {
    use std::os::unix::fs::MetadataExt;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let groups = getgroups().unwrap();
    // Skip test if we don't have at least two different groups to work with
    if groups.len() < 2 {
        return;
    }
    let (first_group, second_group) = (groups[0], groups[1]);

    at.touch("test_file");
    scene
        .ucmd()
        .arg(first_group.to_string())
        .arg("test_file")
        .succeeds();

    // Test successful group change with --from
    scene
        .ucmd()
        .arg("--from")
        .arg(first_group.to_string())
        .arg(second_group.to_string())
        .arg("test_file")
        .succeeds()
        .no_stderr();

    // Verify the group was changed
    let new_gid = at.plus("test_file").metadata().unwrap().gid();
    assert_eq!(new_gid, second_group.as_raw());

    scene
        .ucmd()
        .arg("--from")
        .arg(first_group.to_string())
        .arg(first_group.to_string())
        .arg("test_file")
        .succeeds()
        .no_stderr();

    let unchanged_gid = at.plus("test_file").metadata().unwrap().gid();
    assert_eq!(unchanged_gid, second_group.as_raw());
}

#[test]
#[cfg(not(any(target_vendor = "apple", target_os = "android")))]
fn test_from_with_invalid_group() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("test_file");

    let err_msg = "chgrp: invalid user: 'nonexistent_group'\n";

    scene
        .ucmd()
        .arg("--from")
        .arg("nonexistent_group")
        .arg("nobody") // assumption: group exists
        .arg("test_file")
        .fails()
        .stderr_is(err_msg);

    scene
        .ucmd()
        .arg("--from")
        .arg("nonexistent_group")
        .arg("another_nonexistent_group")
        .arg("test_file")
        .fails()
        .stderr_is(err_msg);
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_verbosity_messages() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let groups = getgroups().unwrap();
    // Skip test if we don't have at least one group to work with
    if groups.is_empty() {
        return;
    }

    at.touch("ref_file");
    at.touch("target_file");

    scene
        .ucmd()
        .arg("-v")
        .arg("--reference=ref_file")
        .arg("target_file")
        .succeeds()
        .stdout_contains("group of 'target_file' retained as ")
        .no_stderr();
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_from_with_reference() {
    use std::os::unix::fs::MetadataExt;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let groups = getgroups().unwrap();
    if groups.len() < 2 {
        return;
    }
    let (first_group, second_group) = (groups[0], groups[1]);

    at.touch("ref_file");
    at.touch("test_file");

    scene
        .ucmd()
        .arg(first_group.to_string())
        .arg("test_file")
        .succeeds();

    scene
        .ucmd()
        .arg(second_group.to_string())
        .arg("ref_file")
        .succeeds();

    // Test --from with --reference
    scene
        .ucmd()
        .arg("--from")
        .arg(first_group.to_string())
        .arg("--reference=ref_file")
        .arg("test_file")
        .succeeds()
        .no_stderr();

    let new_gid = at.plus("test_file").metadata().unwrap().gid();
    let ref_gid = at.plus("ref_file").metadata().unwrap().gid();
    assert_eq!(new_gid, ref_gid);
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_numeric_group_formats() {
    use std::os::unix::fs::MetadataExt;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let groups = getgroups().unwrap();
    if groups.len() < 2 {
        return;
    }
    let (first_group, second_group) = (groups[0], groups[1]);

    at.touch("test_file");

    scene
        .ucmd()
        .arg(first_group.to_string())
        .arg("test_file")
        .succeeds();

    // Test :gid format in --from
    scene
        .ucmd()
        .arg(format!("--from=:{}", first_group.as_raw()))
        .arg(second_group.to_string())
        .arg("test_file")
        .succeeds()
        .no_stderr();

    let new_gid = at.plus("test_file").metadata().unwrap().gid();
    assert_eq!(new_gid, second_group.as_raw());

    // Test numeric gid in target group (the :gid format is only valid for --from)
    scene
        .ucmd()
        .arg(format!("--from={}", second_group.as_raw()))
        .arg(first_group.as_raw().to_string())
        .arg("test_file")
        .succeeds()
        .no_stderr();

    let final_gid = at.plus("test_file").metadata().unwrap().gid();
    assert_eq!(final_gid, first_group.as_raw());
}

#[test]
#[cfg(target_os = "linux")]
fn test_chgrp_non_utf8_paths() {
    let (at, mut ucmd) = at_and_ucmd!();

    let filename = std::ffi::OsString::from_vec(vec![0xFF, 0xFE]);
    std::fs::write(at.plus(&filename), b"test content").unwrap();

    // Get current user's primary group
    let current_gid = getegid().as_raw();

    ucmd.arg(current_gid.to_string()).arg(&filename).succeeds();
}

#[test]
fn test_chgrp_recursive_on_file() {
    // Test for regression where `chgrp -R` on a regular file would fail
    // with "Not a directory" error. This should succeed since there's nothing
    // to recurse into, similar to GNU chgrp behavior.
    // equivalent of tests/chgrp/recurse in GNU coreutils
    use std::os::unix::fs::MetadataExt;
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("regular_file");

    let current_gid = getegid().as_raw();

    ucmd.arg("-R")
        .arg(current_gid.to_string())
        .arg("regular_file")
        .succeeds()
        .no_stderr();

    assert_eq!(
        at.plus("regular_file").metadata().unwrap().gid(),
        current_gid
    );
}

#[test]
fn test_chgrp_exit_code_not_being_overwritten_by_last_file() {
    use std::os::unix::fs::PermissionsExt;

    let current_gid = getegid().as_raw();
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.mkdir("dir/a");
    at.mkdir("dir/b");
    at.touch("dir/b/file");
    at.touch("dir/a/file");
    std::fs::set_permissions(at.plus("dir/a"), PermissionsExt::from_mode(0o0000)).unwrap();

    // chgrp walks the dir alphabetically. Dir a does not have permissions so it fails, dir b does have
    // permissions so it succeeds. We check that the overall command does fail although the
    // last step succeeded.

    ucmd.arg("-R")
        .arg(current_gid.to_string())
        .arg("dir")
        .fails();
}

#[cfg(target_os = "linux")]
#[test]
fn verbose_missing_file_write_error_is_reported_not_panic() {
    use std::fs::OpenOptions;

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();
    new_ucmd!()
        .arg("--verbose")
        .arg(getegid().to_string())
        .arg("does-not-exist")
        .set_stdout(dev_full)
        .fails_with_code(1)
        .stderr_contains("chgrp: write error: No space left on device");
}

#[test]
fn test_repeated_flags_are_accepted() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/file");

    // GNU chgrp accepts a flag given more than once; the last one wins.
    ucmd.arg("-R")
        .arg("-R")
        .arg("-v")
        .arg("--verbose")
        .arg(getegid().to_string())
        .arg("dir")
        .succeeds();
}

#[test]
#[cfg(all(unix, not(target_os = "openbsd")))]
fn test_chgrp_cannot_access_vs_cannot_dereference() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("f");
    at.symlink_file("missing", "dangling");
    let gid = getegid().as_raw().to_string();

    scene
        .ucmd()
        .arg(&gid)
        .arg("f/")
        .fails_with_code(1)
        .stderr_is("chgrp: cannot access 'f/': Not a directory\n");
    scene
        .ucmd()
        .arg(&gid)
        .arg("dir/missing")
        .fails_with_code(1)
        .stderr_is("chgrp: cannot access 'dir/missing': No such file or directory\n");
    scene
        .ucmd()
        .arg(&gid)
        .arg("dangling")
        .fails_with_code(1)
        .stderr_is("chgrp: cannot dereference 'dangling': No such file or directory\n");
}

/// With -R -v, a failed change below the operand is reported as for the operand.
#[cfg(not(target_os = "openbsd"))]
#[test]
fn test_chgrp_recursive_verbose_reports_failed_entry() {
    use std::os::unix::fs::MetadataExt;
    use uucore::entries::gid2grp;

    // Root can give the files to any group, so nothing fails.
    if rustix::process::geteuid().is_root() {
        println!("Test skipped: running as root");
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/file");
    let group = gid2grp(at.plus("dir").metadata().unwrap().gid()).unwrap();

    ucmd.args(&["-R", "-v", "bin", "dir"])
        .fails_with_code(1)
        .stdout_is(format!(
            "failed to change group of 'dir' from {group} to bin\n\
             failed to change group of 'dir/file' from {group} to bin\n"
        ))
        .stderr_is(
            "chgrp: changing group of 'dir': Operation not permitted\n\
             chgrp: changing group of 'dir/file': Operation not permitted\n",
        );
}

/// A group without a name is shown by its number, also when it is unchanged.
#[cfg(target_os = "linux")]
#[test]
fn test_chgrp_verbose_retained_unnamed_group() {
    const GID: &str = "1987654";
    let map_group = format!("--map-group={GID}");

    let unshare_works = std::process::Command::new("unshare")
        .args([&map_group, "true"])
        .output()
        .is_ok_and(|output| output.status.success());
    if !unshare_works {
        println!("Test skipped: cannot map a group with unshare");
        return;
    }

    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("tree");
    ts.fixtures.touch("tree/leaf");

    ts.cmd("unshare")
        .arg(&map_group)
        .arg(&ts.bin_path)
        .args(&["chgrp", "-R", "-v", GID, "tree"])
        .succeeds()
        .stdout_is(format!(
            "group of 'tree' retained as {GID}\n\
             group of 'tree/leaf' retained as {GID}\n"
        ))
        .no_stderr();
}

#[test]
fn test_chgrp_verbose_is_localized() {
    if !uutests::util::is_locale_available("fr_FR.UTF-8") {
        println!("Test skipped: locale fr_FR.UTF-8 is not available");
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");

    ucmd.env("LC_ALL", "fr_FR.UTF-8")
        .args(&["-v", "--reference=file", "file"])
        .succeeds()
        .stdout_contains("groupe de 'file' conservé : ")
        .no_stderr();
}

#[test]
fn test_unknown_non_utf8_group_reports_lookup_error() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    new_ucmd!()
        .args(&[OsStr::from_bytes(b"unknown_\xff"), OsStr::new("file")])
        .fails_with_code(1)
        .stderr_contains("invalid group:");
    new_ucmd!()
        .args(&[
            OsStr::new("--from"),
            OsStr::from_bytes(b"unknown_\xff"),
            OsStr::new(&getegid().to_string()),
            OsStr::new("file"),
        ])
        .fails_with_code(1)
        .stderr_contains("invalid user:");
}

#[test]
fn test_chgrp_verbose_broken_symlink_plus_gid() {
    let gid = getegid().as_raw();
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("nowhere", "stale");
    ucmd.args(&["-v", &format!("+{gid}"), "stale"])
        .fails_with_code(1)
        .stdout_is(format!("failed to change group of 'stale' to {gid}\n"))
        .stderr_contains("chgrp: cannot dereference 'stale': ");
}

#[test]
fn test_chgrp_verbose_broken_symlink_empty_group() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("nowhere", "stale");
    ucmd.args(&["-v", "", "stale"])
        .fails_with_code(1)
        .stdout_is("failed to change ownership of 'stale'\n")
        .stderr_contains("chgrp: cannot dereference 'stale': ");
}

/// `chgrp -R` skips an entry removed after its directory was listed, like GNU.
/// `strace` fakes the removal by failing one of the calls made for `gone` with
/// ENOENT: the stat or change of a file, or the open of a subdirectory. Any
/// other error (EIO) on the same call is still reported.
#[cfg(target_os = "linux")]
#[rstest]
#[case::stat("?newfstatat,?statx,?fstatat64", false)]
#[case::change("?chown,?lchown,fchownat", false)]
#[case::open_subdir("openat", true)]
fn test_recursive_skips_entry_removed_during_traversal(
    #[case] syscalls: &str,
    #[case] is_dir: bool,
) {
    use uutests::util::run_ucmd_with_strace;

    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("tree");
    if is_dir {
        ts.fixtures.mkdir("tree/gone");
    } else {
        ts.fixtures.touch("tree/gone");
    }
    let arg = rustix::process::getgid().as_raw().to_string();
    let run = |error: &str, args: &[&str]| {
        let inject = format!("inject={syscalls}:error={error}");
        run_ucmd_with_strace(
            &ts,
            "tree",
            &["-qq", "-o", "/dev/null", "-P", "gone", "-e", &inject],
            &[&[arg.as_str()], args].concat(),
        )
    };

    // Probe: the injection must make chgrp fail on the operand `gone` itself,
    // else skip; the directory is opened with `-R`. A strace that cannot
    // trace (blocked ptrace) also fails, so check the error.
    let probe: &[&str] = if is_dir { &["-R", "gone"] } else { &["gone"] };
    if run("EIO", probe)
        .is_none_or(|(status, err)| status.success() || !err.contains("Input/output error"))
    {
        eprintln!("TEST SKIPPED: strace syscall injection is not available");
        return;
    }

    let (status, stderr) = run("ENOENT", &["-R", "."]).unwrap();
    assert!(status.success() && stderr.is_empty(), "{stderr}");

    let (status, stderr) = run("EIO", &["-R", "."]).unwrap();
    assert!(!status.success(), "{stderr}");
    assert!(
        stderr.contains("'./gone'") && stderr.contains("Input/output error"),
        "{stderr}"
    );
}
