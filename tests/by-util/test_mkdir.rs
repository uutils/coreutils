// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore bindgen testtest casetest CASETEST

#![allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]

#[cfg(not(windows))]
use libc::mode_t;
use rstest::rstest;
#[cfg(not(windows))]
use std::os::unix::fs::PermissionsExt;
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::get_getfattr_output;
#[cfg(not(windows))]
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util_name;

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_version_no_path() {
    use std::process::Command;
    use uutests::get_tests_binary;

    // This test verifies that when an individual utility binary is invoked with its full path,
    // the version output shows just "mkdir", not the full path like "/path/to/mkdir".
    //
    // Note: The multicall binary (coreutils) doesn't have this issue because it reads
    // the utility name from ARGV[1], not ARGV[0]. This bug only affects individual binaries.

    let tests_binary = get_tests_binary!();
    let mkdir_binary_path = std::path::Path::new(tests_binary)
        .parent()
        .unwrap()
        .join("mkdir");

    // If the individual mkdir binary exists, test it
    let output = if mkdir_binary_path.exists() {
        // Invoke the individual mkdir binary with its full path
        Command::new(&mkdir_binary_path)
            .arg("--version")
            .output()
            .expect("Failed to execute mkdir binary")
    } else {
        // If only multicall binary exists, test that (it should already pass)
        Command::new(tests_binary)
            .args(["mkdir", "--version"])
            .output()
            .expect("Failed to execute mkdir via multicall binary")
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("mkdir (uutils coreutils)"));
}

#[test]
fn test_no_arg() {
    new_ucmd!()
        .fails_with_code(1)
        .stderr_contains("error: the following required arguments were not provided:");
}

#[test]
fn test_mkdir_mkdir() {
    new_ucmd!().arg("test_dir").succeeds();
}

#[cfg(feature = "test_risky_names")]
#[test]
fn test_mkdir_non_unicode() {
    let (at, mut ucmd) = at_and_ucmd!();

    let target = uucore::os_str_from_bytes(b"some-\xc0-dir-\xf3")
        .expect("Only unix platforms can test non-unicode names");
    ucmd.arg(target).succeeds();

    assert!(at.dir_exists(target));
}

#[test]
fn test_mkdir_verbose() {
    let expected = "mkdir: created directory 'test_dir'\n";
    new_ucmd!()
        .arg("test_dir")
        .arg("-v")
        .succeeds()
        .stdout_is(expected);
}

#[rstest]
#[case::short(&["-v", "-v"])]
#[case::long(&["--verbose", "--verbose"])]
#[case::grouped(&["-vv"])]
#[case::with_parents(&["-pv", "-pv"])]
fn test_mkdir_repeated_verbose(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .arg("test_dir")
        .succeeds()
        .stdout_only("mkdir: created directory 'test_dir'\n");
}

#[test]
fn test_mkdir_dup_dir() {
    let scene = TestScenario::new(util_name!());
    let test_dir = "test_dir";

    scene.ucmd().arg(test_dir).succeeds();
    scene.ucmd().arg(test_dir).fails();
}

#[test]
fn test_mkdir_mode() {
    new_ucmd!().arg("-m").arg("755").arg("test_dir").succeeds();
}

#[test]
fn test_mkdir_parent() {
    let scene = TestScenario::new(util_name!());
    let test_dir = "parent_dir/child_dir";

    scene.ucmd().arg("-p").arg(test_dir).succeeds();
    scene.ucmd().arg("-p").arg("-p").arg(test_dir).succeeds();
    scene.ucmd().arg("--parent").arg(test_dir).succeeds();
    scene
        .ucmd()
        .arg("--parent")
        .arg("--parent")
        .arg(test_dir)
        .succeeds();
    scene.ucmd().arg("--parents").arg(test_dir).succeeds();
    scene
        .ucmd()
        .arg("--parents")
        .arg("--parents")
        .arg(test_dir)
        .succeeds();
}

#[test]
fn test_mkdir_no_parent() {
    new_ucmd!().arg("parent_dir/child_dir").fails();
}

#[test]
fn test_mkdir_dup_dir_parent() {
    let scene = TestScenario::new(util_name!());
    let test_dir = "test_dir";

    scene.ucmd().arg(test_dir).succeeds();
    scene.ucmd().arg("-p").arg(test_dir).succeeds();
}

#[cfg(not(windows))]
#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
fn test_mkdir_parent_mode() {
    let (at, mut ucmd) = at_and_ucmd!();

    let default_umask: mode_t = 0o160;

    ucmd.arg("-p")
        .arg("a/b")
        .umask(default_umask)
        .succeeds()
        .no_output();

    assert!(at.dir_exists("a"));
    // parents created by -p have permissions set to "=rwx,u+wx"
    assert_eq!(
        at.metadata("a").permissions().mode() as mode_t,
        ((!default_umask & 0o777) | 0o300) + 0o40000
    );
    assert!(at.dir_exists("a/b"));
    // sub directory's permission is determined only by the umask
    assert_eq!(
        at.metadata("a/b").permissions().mode() as mode_t,
        (!default_umask & 0o777) + 0o40000
    );
}

#[cfg(not(windows))]
#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
fn test_mkdir_parent_mode_check_existing_parent() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("a");
    let parent_a_perms = at.metadata("a").permissions().mode();

    let default_umask: mode_t = 0o160;

    ucmd.arg("-p")
        .arg("a/b/c")
        .umask(default_umask)
        .succeeds()
        .no_output();

    assert!(at.dir_exists("a"));
    // parent dirs that already exist do not get their permissions modified
    assert_eq!(at.metadata("a").permissions().mode(), parent_a_perms);
    assert!(at.dir_exists("a/b"));
    assert_eq!(
        at.metadata("a/b").permissions().mode() as mode_t,
        ((!default_umask & 0o777) | 0o300) + 0o40000
    );
    assert!(at.dir_exists("a/b/c"));
    assert_eq!(
        at.metadata("a/b/c").permissions().mode() as mode_t,
        (!default_umask & 0o777) + 0o40000
    );
}

#[cfg(not(windows))]
#[test]
fn test_mkdir_parent_mode_skip_existing_last_component_chmod() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("a");
    at.mkdir("a/b");
    at.set_mode("a/b", 0);

    let default_umask: mode_t = 0o160;

    ucmd.arg("-p")
        .arg("a/b")
        .umask(default_umask)
        .succeeds()
        .no_output();

    assert_eq!(at.metadata("a/b").permissions().mode() as mode_t, 0o40000);
}

/// mkdir(2) drops setuid/setgid from its mode argument, so -m must reapply them.
#[cfg(not(windows))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_mkdir_mode_special_bits() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    for (mode, dir, expected) in [
        ("3710", "num", 0o3710),
        ("4500", "suid", 0o4500),
        ("o-w,g+s", "sym", 0o2775),
        ("1777", "sticky", 0o1777),
        // Not readable by the owner: created readable, then the read bit is dropped.
        ("2300", "blind", 0o2300),
        ("2750", "slash/", 0o2750),
    ] {
        scene
            .ucmd()
            .args(&["-m", mode, dir])
            .umask(0o022)
            .succeeds()
            .no_output();
        assert_eq!(at.metadata(dir).permissions().mode() & 0o7777, expected);
    }

    // Only the last component gets the requested special bits.
    scene
        .ucmd()
        .args(&["-p", "-m", "2701", "top/mid/leaf"])
        .umask(0o027)
        .succeeds()
        .no_output();
    assert_eq!(at.metadata("top").permissions().mode() & 0o7777, 0o750);
    assert_eq!(at.metadata("top/mid").permissions().mode() & 0o7777, 0o750);
    assert_eq!(
        at.metadata("top/mid/leaf").permissions().mode() & 0o7777,
        0o2701
    );
}

/// Write that the mode does not mention is not given to others with special bits.
/// Linux only: other systems may drop the sticky bit in mkdir(2).
#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[rstest::rstest]
#[case::sticky("+t", 0o1755)]
#[case::owner_and_sticky("u=rwx,+t", 0o1755)]
#[case::copied_to_group("g=u,o=,+t", 0o1770)]
#[case::copied_to_other("u=rx,o=g,+t", 0o1577)]
fn test_mkdir_mode_sticky_and_write(#[case] mode: &str, #[case] expected: u32) {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-m", mode, "drop"])
        .umask(0o022)
        .succeeds()
        .no_output();
    assert_eq!(at.metadata("drop").permissions().mode() & 0o7777, expected);
}

/// setgid inherited from the parent survives -m unless the mode clears it.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_mkdir_mode_inherited_setgid() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("shared");
    at.set_mode("shared", 0o2770);

    for (args, dir, expected) in [
        (&["shared/plain"][..], "shared/plain", 0o2750),
        (&["-m", "711", "shared/short"], "shared/short", 0o2711),
        (&["-m", "o=", "shared/sym"], "shared/sym", 0o2770),
        (&["-m", "g-s", "shared/cleared"], "shared/cleared", 0o777),
        // Everything mentioned is already there: write is not given to others.
        (&["-m", "g+s", "shared/already"], "shared/already", 0o2755),
        (&["-m", "000711", "shared/long"], "shared/long", 0o711),
        (&["-m", "00000", "shared/none"], "shared/none", 0),
        (&["-p", "-m", "1700", "shared/p/q"], "shared/p", 0o2750),
        (&["-p", "-m", "1700", "shared/p/r"], "shared/p/r", 0o3700),
    ] {
        scene.ucmd().args(args).umask(0o027).succeeds().no_output();
        assert_eq!(
            at.metadata(dir).permissions().mode() & 0o7777,
            expected,
            "{args:?}"
        );
    }
}

#[test]
fn test_mkdir_dup_file() {
    let scene = TestScenario::new(util_name!());
    let test_file = "test_file.txt";

    scene.fixtures.touch(test_file);

    scene.ucmd().arg(test_file).fails();

    // mkdir should fail for a file even if -p is specified.
    scene.ucmd().arg("-p").arg(test_file).fails();
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(windows))]
fn test_symbolic_mode() {
    let (at, mut ucmd) = at_and_ucmd!();
    let test_dir = "test_dir";

    ucmd.arg("-m").arg("a=rwx").arg(test_dir).succeeds();
    let perms = at.metadata(test_dir).permissions().mode();
    assert_eq!(perms, 0o40777);
}

#[test]
#[cfg(not(windows))]
fn test_mkdir_whitespace_in_mode_is_rejected() {
    let scene = TestScenario::new(util_name!());
    for mode in [" 755", "u+x, +755", "u+x, ,g+w"] {
        scene
            .ucmd()
            .args(&["-m", mode, "d"])
            .fails_with_code(1)
            .stderr_contains("invalid mode");
        assert!(!scene.fixtures.dir_exists("d"));
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(windows))]
fn test_symbolic_alteration() {
    let (at, mut ucmd) = at_and_ucmd!();
    let test_dir = "test_dir";

    let default_umask = 0o022;

    ucmd.arg("-m")
        .arg("-w")
        .arg(test_dir)
        .umask(default_umask)
        .succeeds();
    let perms = at.metadata(test_dir).permissions().mode();
    assert_eq!(perms, 0o40577);
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(windows))]
fn test_multi_symbolic() {
    let (at, mut ucmd) = at_and_ucmd!();
    let test_dir = "test_dir";

    ucmd.arg("-m").arg("u=rwx,g=rx,o=").arg(test_dir).succeeds();
    let perms = at.metadata(test_dir).permissions().mode();
    assert_eq!(perms, 0o40750);
}

#[test]
fn test_recursive_reporting() {
    let test_dir = "test_dir/test_dir_a/test_dir_b";

    new_ucmd!()
        .arg("-p")
        .arg("-v")
        .arg(test_dir)
        .succeeds()
        .stdout_contains("created directory 'test_dir'")
        .stdout_contains("created directory 'test_dir/test_dir_a'")
        .stdout_contains("created directory 'test_dir/test_dir_a/test_dir_b'");
    new_ucmd!().arg("-v").arg(test_dir).fails().no_stdout();

    let test_dir = "test_dir/../test_dir_a/../test_dir_b";

    new_ucmd!()
        .arg("-p")
        .arg("-v")
        .arg(test_dir)
        .succeeds()
        .stdout_contains("created directory 'test_dir'")
        .stdout_contains("created directory 'test_dir/../test_dir_a'")
        .stdout_contains("created directory 'test_dir/../test_dir_a/../test_dir_b'");
}

#[cfg(target_os = "linux")]
const ACL_USER_OBJ: u8 = 0x01;
#[cfg(target_os = "linux")]
const ACL_GROUP_OBJ: u8 = 0x04;
#[cfg(target_os = "linux")]
const ACL_MASK: u8 = 0x10;
#[cfg(target_os = "linux")]
const ACL_OTHER: u8 = 0x20;

/// Set the default ACL of `dir` from (tag, permissions) pairs.
#[cfg(target_os = "linux")]
fn set_default_acl(at: &uutests::util::AtPath, dir: &str, entries: &[(u8, u8)]) {
    // posix_acl entries are in the form of
    // struct posix_acl_entry{
    //  tag: u16,
    //  perm: u16,
    //  id: u32,
    // }
    // the fields are serialized in little endian.
    // The entries are preceded by a header of value of 0x0002
    // Reference: `<https://github.com/torvalds/linux/blob/master/include/uapi/linux/posix_acl_xattr.h>`
    // The id is undefined i.e. -1 which in u32 is 0xFFFFFFFF and tag and perm bits as given in the
    // header file.
    // Reference: `<https://github.com/torvalds/linux/blob/master/include/uapi/linux/posix_acl.h>`
    let mut acl = vec![2, 0, 0, 0];
    for &(tag, perm) in entries {
        acl.extend([tag, 0, perm, 0, 255, 255, 255, 255]);
    }
    let xattrs = std::iter::once(("system.posix_acl_default".into(), acl)).collect();
    uucore::fsxattr::apply_xattrs(at.plus(dir), xattrs).unwrap();
}

#[test]
// Windows don't have acl entries
// TODO Enable and modify this for macos when xattr processing for macos is added.
// TODO Enable and modify this for freebsd when xattr processing for freebsd is enabled.
#[cfg(target_os = "linux")]
fn test_mkdir_acl() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("a");
    set_default_acl(
        &at,
        "a",
        &[(ACL_USER_OBJ, 7), (ACL_GROUP_OBJ, 7), (ACL_OTHER, 5)],
    );

    ucmd.arg("-p").arg("a/b").umask(0x077).succeeds();

    let perms = at.metadata("a/b").permissions().mode();

    // 0x770 would be user:rwx,group:rwx permissions
    assert_eq!(perms, 16893);
}

#[test]
#[cfg(target_os = "linux")]
fn test_mkdir_acl_inheritance_with_restrictive_mask() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("parent");

    // Default ACL with mask::r-x (0o5) — more restrictive than a umask of 0o022 would allow.
    // With umask 0o022, group bits would be r-x already, but the mask enforces this
    // regardless of what umask would permit. With umask 0o000, without ACL mask the
    // child would get rwx for group, but mask caps it to r-x.
    set_default_acl(
        &at,
        "parent",
        &[
            (ACL_USER_OBJ, 7),
            (ACL_GROUP_OBJ, 7), // rwx, masked to r-x
            (ACL_MASK, 5),
            (ACL_OTHER, 0),
        ],
    );

    // umask 0o000 — without correct ACL inheritance, group would get rwx (7)
    // With correct inheritance the mask restricts group to r-x (5)
    ucmd.arg("-p").arg("parent/child").umask(0o000).succeeds();

    let perms = at.metadata("parent/child").permissions().mode();
    // Expected: user=rwx(7), group=r-x(5 from mask), other=---(0)
    // mode bits: 0o750 = 0o40750 with directory bit
    assert_eq!(
        perms & 0o777,
        0o750,
        "Expected group bits capped to r-x by ACL mask, got {:o}",
        perms & 0o777
    );

    // Verify the child itself has an ACL (indicated by presence of xattr)
    assert!(
        uucore::fsxattr::has_acl(at.plus("parent/child"), true),
        "Child directory should have inherited ACL entries"
    );
}

/// -m wins over the parent's default ACL for the bits it mentions.
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoPermissionBits)]
#[rstest::rstest]
#[case::plain("775", 0o775)]
#[case::setgid("2771", 0o2771)]
#[case::unreadable("333", 0o333)]
#[case::symbolic_setuid("u+s", 0o4777)]
#[case::copied_to_group("g=u", 0o777)]
#[case::nothing_to_change("o-w", 0o710)]
#[case::nothing_to_clear("g-s", 0o710)]
fn test_mkdir_mode_with_default_acl(#[case] mode: &str, #[case] expected: u32) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("top");
    set_default_acl(
        &at,
        "top",
        &[(ACL_USER_OBJ, 7), (ACL_GROUP_OBJ, 1), (ACL_OTHER, 0)],
    );

    ucmd.args(&["-m", mode, "top/sub"])
        .umask(0o022)
        .succeeds()
        .no_output();
    assert_eq!(
        at.metadata("top/sub").permissions().mode() & 0o7777,
        expected
    );
}

#[test]
#[cfg(unix)]
fn test_mkdir_p_respects_umask_without_acl() {
    use std::os::unix::fs::PermissionsExt;
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-p").arg("a/b/c").umask(0o022).succeeds();
    let perms = at.metadata("a/b/c").permissions().mode();
    assert_eq!(perms & 0o777, 0o755);
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_mkdir_explicit_mode_zero() {
    use std::os::unix::fs::PermissionsExt;
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-m").arg("0").arg("d").umask(0o022).succeeds();
    let perms = at.metadata("d").permissions().mode();
    assert_eq!(perms & 0o777, 0o000);
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[rstest]
#[case::short(&["-m", "700", "-m", "751"])]
#[case::long(&["--mode=700", "--mode=751"])]
#[cfg(unix)]
fn test_mkdir_repeated_mode_last_wins(#[case] args: &[&str]) {
    use std::os::unix::fs::PermissionsExt;
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(args).arg("d").succeeds().no_output();
    let perms = at.metadata("d").permissions().mode();
    assert_eq!(perms & 0o777, 0o751);
}

#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
#[cfg(unix)]
fn test_mkdir_explicit_mode_with_umask() {
    // -m must win over umask: requesting 0o777 with a restrictive umask must
    // still yield 0o777, since the umask is shaped to not block requested bits.
    use std::os::unix::fs::PermissionsExt;
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-m").arg("777").arg("d").umask(0o077).succeeds();
    let perms = at.metadata("d").permissions().mode();
    assert_eq!(perms & 0o777, 0o777);
}

#[test]
fn test_mkdir_trailing_dot() {
    new_ucmd!().arg("-p").arg("-v").arg("test_dir").succeeds();

    new_ucmd!()
        .arg("-p")
        .arg("-v")
        .arg("test_dir_a/.")
        .succeeds()
        .stdout_contains("created directory 'test_dir_a'");

    new_ucmd!()
        .arg("-p")
        .arg("-v")
        .arg("test_dir_b/..")
        .succeeds()
        .stdout_contains("created directory 'test_dir_b'");

    let scene = TestScenario::new("ls");
    let result = scene.ucmd().arg("-al").run();
    println!("ls dest {}", result.stdout_str());
}

// Windows drops the trailing dot itself.
#[cfg(not(windows))]
#[rstest]
#[case::dot("missing/.")]
#[case::dot_and_slash("missing/./")]
#[case::two_dots("missing/./.")]
fn test_mkdir_trailing_dot_without_parents(#[case] dir: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(dir).fails_with_code(1).stderr_only(format!(
        "mkdir: cannot create directory '{dir}': No such file or directory\n"
    ));
    assert!(!at.dir_exists("missing"));
}

#[test]
fn test_mkdir_trailing_dot_and_slash() {
    new_ucmd!().arg("-p").arg("-v").arg("test_dir").succeeds();

    new_ucmd!()
        .arg("-p")
        .arg("-v")
        .arg("test_dir_a/./")
        .succeeds()
        .stdout_contains("created directory 'test_dir_a'");

    let scene = TestScenario::new("ls");
    let result = scene.ucmd().arg("-al").run();
    println!("ls dest {}", result.stdout_str());
}

#[test]
fn test_mkdir_trailing_spaces_and_dots() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test trailing space
    scene.ucmd().arg("-p").arg("test ").succeeds();
    assert!(at.dir_exists("test "));

    // Test multiple trailing spaces
    scene.ucmd().arg("-p").arg("test   ").succeeds();
    assert!(at.dir_exists("test   "));

    // Test leading dot (hidden on Unix)
    scene.ucmd().arg("-p").arg(".hidden").succeeds();
    assert!(at.dir_exists(".hidden"));

    // Test trailing dot (should work)
    scene.ucmd().arg("-p").arg("test.").succeeds();
    assert!(at.dir_exists("test."));

    // Test multiple leading dots
    scene.ucmd().arg("-p").arg("...test").succeeds();
    assert!(at.dir_exists("...test"));
}
#[test]
#[cfg(not(windows))]
fn test_umask_compliance() {
    fn test_single_case(umask_set: mode_t) {
        let test_dir = "test_dir";
        let (at, mut ucmd) = at_and_ucmd!();

        ucmd.arg(test_dir).umask(umask_set).succeeds();
        let perms = at.metadata(test_dir).permissions().mode() as mode_t;

        assert_eq!(perms, (!umask_set & 0o0777) + 0o40000); // before compare, add the set GUID, UID bits
    }

    for i in 0o0..0o027 {
        // tests all permission combinations
        test_single_case(i as mode_t);
    }
}

#[test]
fn test_empty_argument() {
    new_ucmd!()
        .arg("")
        .fails()
        .stderr_only("mkdir: cannot create directory '': No such file or directory\n");
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dest = "test_dir_a";
    let args = ["-Z", "--context=unconfined_u:object_r:user_tmp_t:s0"];
    for arg in args {
        new_ucmd!()
            .arg(arg)
            .arg("-v")
            .arg(at.plus(dest))
            .succeeds()
            .stdout_contains("created directory");

        let context_value = get_getfattr_output(&at.plus_as_string(dest));
        assert!(
            context_value.contains("unconfined_u"),
            "Expected 'unconfined_u' not found in getfattr output:\n{context_value}",
        );
        at.rmdir(dest);
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_invalid() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dest = "test_dir_a";
    new_ucmd!()
        .arg("--context=testtest")
        .arg(at.plus(dest))
        .fails()
        .no_stdout()
        .stderr_contains("failed to set default file creation context to 'testtest':");
    // invalid context, so, no directory
    assert!(!at.dir_exists(dest));
}

// -Z looks the name up in the policy, which lists absolute names only: a relative
// name must get the same label as the absolute one.
#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_selinux_default_context_relative_name() {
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
    scene
        .ucmd()
        .current_dir(dir.path())
        .args(&["-p", "-Z", "parent/new/relative"])
        .succeeds();

    for name in ["parent/relative", "parent/new", "parent/new/relative"] {
        assert_eq!(type_of(name), expected, "{name}");
    }
}

#[test]
fn test_context_without_value() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // `--context` takes an optional value: a bare `--context` (like `-Z`)
    // must not consume the following directory operand.
    for (arg, dir) in [("--context", "bare_context"), ("-Z", "flag_z")] {
        scene.ucmd().args(&[arg, dir]).succeeds();
        assert!(at.dir_exists(dir));
    }

    // Nor does `-Z` consume the next word: both are directories.
    scene.ucmd().args(&["-Z", "first", "second"]).succeeds();
    assert!(at.dir_exists("first"));
    assert!(at.dir_exists("second"));
}

#[test]
fn test_context_with_value() {
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    if uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is enabled");
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    for (arg, dir) in [
        ("--context=some_context", "with_context"),
        ("--context=", "with_empty_context"),
    ] {
        scene.ucmd().args(&[arg, dir]).succeeds();
        assert!(at.dir_exists(dir));
    }
}

#[test]
fn test_mkdir_deep_nesting() {
    // Regression test for stack overflow with deeply nested directories.
    // The iterative implementation should handle arbitrary depth without stack overflow.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a path with 350 levels of nesting
    let depth = 350;
    let dir_name = "d";
    let mut path = std::path::PathBuf::new();
    for _ in 0..depth {
        path.push(dir_name);
    }

    scene.ucmd().arg("-p").arg(&path).succeeds();

    assert!(at.dir_exists(&path));
}

#[test]
fn test_mkdir_dot_components() {
    // Test handling of "." (current directory) components
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test case from review comment: test/././test2/././test3/././test4
    // GNU mkdir normalizes this path and creates test/test2/test3/test4
    let path = "test/././test2/././test3/././test4";
    scene.ucmd().arg("-p").arg(path).succeeds();

    // Verify expected structure exists (GNU compatibility)
    assert!(at.dir_exists("test/test2/test3/test4"));

    // Test leading "." - should create test_dot/test_dot2
    scene
        .ucmd()
        .arg("-p")
        .arg("./test_dot/test_dot2")
        .succeeds();
    assert!(at.dir_exists("test_dot/test_dot2"));

    // Test mixed "." and normal components
    scene
        .ucmd()
        .arg("-p")
        .arg("mixed/./normal/./path")
        .succeeds();
    assert!(at.dir_exists("mixed/normal/path"));

    // Test that the command works without creating redundant directories
    // The key test is that it doesn't fail or create incorrect structure
    // The actual filesystem behavior (whether literal "." dirs exist)
    // may vary, but the logical result should be correct
}

#[test]
fn test_mkdir_parent_dir_components() {
    // Test handling of ".." (parent directory) components
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("base");
    at.mkdir("base/child");

    scene
        .ucmd()
        .arg("-p")
        .arg("base/child/../sibling")
        .succeeds();
    assert!(at.dir_exists("base/sibling"));

    scene
        .ucmd()
        .arg("-p")
        .arg("base/child/../../other")
        .succeeds();
    assert!(at.dir_exists("other"));

    scene
        .ucmd()
        .arg("-p")
        .arg("base/child/../sibling")
        .succeeds();
    assert!(at.dir_exists("base/sibling"));
}

#[test]
fn test_mkdir_mixed_special_components() {
    // Test complex paths with both "." and ".." components
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .ucmd()
        .arg("-p")
        .arg("./start/./middle/../end/./final")
        .succeeds();
    assert!(at.dir_exists("start/end/final"));
}

#[test]
fn test_mkdir_control_characters() {
    // Test handling of control characters in filenames
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test NUL byte (should fail on most systems)
    // Note: This test is skipped because NUL bytes cause panics in the test framework
    // let result = scene.ucmd().arg("test\x00name").run();
    // assert!(!result.succeeded());

    // Test newline character (may fail on Windows)
    let result = scene.ucmd().arg("-p").arg("test\nname").run();
    if result.succeeded() {
        assert!(at.dir_exists("test\nname"));
    }

    // Test tab character (may fail on Windows)
    let result = scene.ucmd().arg("-p").arg("test\tname").run();
    if result.succeeded() {
        assert!(at.dir_exists("test\tname"));
    }

    // Test space character in directory name (should work on all systems)
    scene.ucmd().arg("-p").arg("test name").succeeds();
    assert!(at.dir_exists("test name"));

    // Test double quotes in path - platform-specific behavior expected
    // On Linux/Unix: Should succeed and create directory with quotes
    // On Windows: Should fail with "Invalid argument" error
    #[cfg(unix)]
    {
        scene.ucmd().arg("-pv").arg("a/\"\"/b/c").succeeds();
        assert!(at.dir_exists("a/\"\"/b/c"));
    }
    #[cfg(windows)]
    {
        let result = scene.ucmd().arg("-pv").arg("a/\"\"/b/c").run();
        // Should fail after creating 'a' directory
        assert!(at.dir_exists("a"));
        assert!(!at.dir_exists("a/\"\""));
        assert!(!result.succeeded());
        // Windows should reject directory names with quotes
        // We don't assert on specific error message as it varies by Windows version
    }

    // Test single quotes in path - should work on both Unix and Windows
    scene.ucmd().arg("-p").arg("a/''/b/c").succeeds();
    assert!(at.dir_exists("a/''/b/c"));
}

#[test]
fn test_mkdir_maximum_path_length() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test moderate length path (should work on all systems)
    let long_path = "a".repeat(50) + "/" + &"b".repeat(50) + "/" + &"c".repeat(50);
    scene.ucmd().arg("-p").arg(&long_path).succeeds();
    assert!(at.dir_exists(&long_path));

    // Test longer but reasonable path
    let longer_path = "x".repeat(100) + "/" + &"y".repeat(50) + "/" + &"z".repeat(30);
    scene.ucmd().arg("-p").arg(&longer_path).succeeds();
    assert!(at.dir_exists(&longer_path));

    // Test extremely long path (may fail on some systems)
    let very_long_path = "very_long_directory_name_".repeat(20) + "/final";
    let result = scene.ucmd().arg("-p").arg(&very_long_path).run();
    if result.succeeded() {
        assert!(at.dir_exists(&very_long_path));
    }
    // If it fails, that's acceptable on some systems with path limits
}

#[test]
fn test_mkdir_reserved_device_names() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // These should work on Unix but may fail on Windows
    let result = scene.ucmd().arg("-p").arg("CON").run();
    if result.succeeded() {
        assert!(at.dir_exists("CON"));
    }

    let result = scene.ucmd().arg("-p").arg("PRN").run();
    if result.succeeded() {
        assert!(at.dir_exists("PRN"));
    }

    let result = scene.ucmd().arg("-p").arg("AUX").run();
    if result.succeeded() {
        assert!(at.dir_exists("AUX"));
    }

    // Test device names with extensions
    let result = scene.ucmd().arg("-p").arg("COM1").run();
    if result.succeeded() {
        assert!(at.dir_exists("COM1"));
    }

    let result = scene.ucmd().arg("-p").arg("LPT1").run();
    if result.succeeded() {
        assert!(at.dir_exists("LPT1"));
    }
}

#[test]
fn test_mkdir_case_sensitivity() {
    // Test case sensitivity behavior (varies by filesystem)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create directory with lowercase name
    scene.ucmd().arg("-p").arg("CaseTest").succeeds();
    assert!(at.dir_exists("CaseTest"));

    // Try to create directory with different case
    // On case-sensitive filesystems: creates separate directory
    // On case-insensitive filesystems: fails (directory already exists)
    let result = scene.ucmd().arg("-p").arg("casetest").run();

    // The test passes regardless of filesystem behavior
    // We just verify the command doesn't crash
    if result.succeeded() {
        // Case-sensitive filesystem - both exist
        assert!(at.dir_exists("CaseTest"));
        assert!(at.dir_exists("casetest"));
    } else {
        // Case-insensitive filesystem - only one exists
        assert!(at.dir_exists("CaseTest"));
    }

    // Test mixed case variations
    scene.ucmd().arg("-p").arg("CASETEST").succeeds();
    scene.ucmd().arg("-p").arg("caseTEST").succeeds();
}

#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
fn test_mkdir_network_paths() {
    // Test network path formats (UNC paths on Windows)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test UNC-style path prefix (may fail on some systems)
    let result = scene.ucmd().arg("-p").arg("//server/share/test").run();
    if result.succeeded() {
        assert!(at.dir_exists("//server/share/test"));
    }
    // If it fails, that's acceptable on some systems with read-only restrictions

    // Test path that looks like network but is actually local
    scene.ucmd().arg("-p").arg("server_share_test").succeeds();
    assert!(at.dir_exists("server_share_test"));

    // Test path with double slash in middle (should work)
    scene.ucmd().arg("-p").arg("test//double//slash").succeeds();
    assert!(at.dir_exists("test//double//slash"));
}

#[test]
fn test_mkdir_environment_expansion() {
    // Test that mkdir doesn't expand environment variables (unlike some shells)
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create directory with literal $VAR (should not expand)
    scene
        .ucmd()
        .env("TEST_VAR", "expanded_value")
        .arg("-p")
        .arg("$TEST_VAR/dir")
        .succeeds();
    assert!(at.dir_exists("$TEST_VAR/dir"));

    // Verify the literal name exists, not the expanded value
    assert!(!at.dir_exists("expanded_value/dir"));

    // Test with braces
    scene
        .ucmd()
        .env("TEST_VAR", "expanded_value")
        .arg("-p")
        .arg("${TEST_VAR}_braced/dir")
        .succeeds();
    assert!(at.dir_exists("${TEST_VAR}_braced/dir"));
    assert!(!at.dir_exists("expanded_value_braced/dir"));

    // Test with tilde (should not expand to home directory)
    scene.ucmd().arg("-p").arg("~/test_dir").succeeds();
    assert!(at.dir_exists("~/test_dir"));
}

/// Test that mkdir -m creates directories with the exact requested mode,
/// bypassing umask. This verifies the fix for issue #10022.
///
/// Previously, mkdir would create the directory with umask-based permissions
/// and then chmod afterward, leaving a brief window with wrong permissions.
/// Now it temporarily sets umask to 0 and creates with the exact mode.
#[cfg(not(windows))]
#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
fn test_mkdir_mode_ignores_umask() {
    // Test that -m 0700 with restrictive umask still creates 0700
    {
        let (at, mut ucmd) = at_and_ucmd!();
        let restrictive_umask: mode_t = 0o077; // Would normally block group/other

        ucmd.arg("-m")
            .arg("0700")
            .arg("test_700")
            .umask(restrictive_umask)
            .succeeds();

        let perms = at.metadata("test_700").permissions().mode() as mode_t;
        assert_eq!(perms, 0o40700, "Expected 0700, got {:o}", perms & 0o777);
    }

    // Test that -m 0777 is honored even with umask 022
    // This is the key test: without the fix, 0777 & ~022 = 0755
    {
        let (at, mut ucmd) = at_and_ucmd!();
        let common_umask: mode_t = 0o022;

        ucmd.arg("-m")
            .arg("0777")
            .arg("test_777")
            .umask(common_umask)
            .succeeds();

        let perms = at.metadata("test_777").permissions().mode() as mode_t;
        assert_eq!(
            perms,
            0o40777,
            "Expected 0777 (umask should be ignored with -m), got {:o}",
            perms & 0o777
        );
    }

    // Test that -m 0755 with umask 077 still creates 0755
    {
        let (at, mut ucmd) = at_and_ucmd!();
        let very_restrictive_umask: mode_t = 0o077;

        ucmd.arg("-m")
            .arg("0755")
            .arg("test_755")
            .umask(very_restrictive_umask)
            .succeeds();

        let perms = at.metadata("test_755").permissions().mode() as mode_t;
        assert_eq!(perms, 0o40755, "Expected 0755, got {:o}", perms & 0o777);
    }

    // Test symbolic mode also ignores umask
    {
        let (at, mut ucmd) = at_and_ucmd!();
        let umask: mode_t = 0o022;

        ucmd.arg("-m")
            .arg("a=rwx")
            .arg("test_symbolic")
            .umask(umask)
            .succeeds();

        let perms = at.metadata("test_symbolic").permissions().mode() as mode_t;
        assert_eq!(perms, 0o40777, "Expected 0777, got {:o}", perms & 0o777);
    }
}

/// Test that mkdir -p -m applies mode correctly:
/// - Parent directories use umask-derived permissions (with u+wx)
/// - Final directory uses the exact requested mode (ignoring umask)
#[cfg(not(windows))]
#[uutests::wasi_ignore(HostSystemStateDiffers)]
#[test]
fn test_mkdir_parent_mode_with_explicit_mode() {
    let (at, mut ucmd) = at_and_ucmd!();
    let umask: mode_t = 0o022;

    ucmd.arg("-p")
        .arg("-m")
        .arg("0700")
        .arg("parent/child/target")
        .umask(umask)
        .succeeds();

    // Parent directories created by -p use umask-derived mode with u+wx
    let parent_perms = at.metadata("parent").permissions().mode() as mode_t;
    let expected_parent = ((!umask & 0o777) | 0o300) + 0o40000;
    assert_eq!(
        parent_perms,
        expected_parent,
        "Parent should have umask-derived mode, got {:o}",
        parent_perms & 0o777
    );

    let child_perms = at.metadata("parent/child").permissions().mode() as mode_t;
    assert_eq!(
        child_perms,
        expected_parent,
        "Intermediate dir should have umask-derived mode, got {:o}",
        child_perms & 0o777
    );

    // Final directory should have exactly the requested mode
    let target_perms = at.metadata("parent/child/target").permissions().mode() as mode_t;
    assert_eq!(
        target_perms,
        0o40700,
        "Target should have exact requested mode 0700, got {:o}",
        target_perms & 0o777
    );
}

/// Test that nested directories inherit the setgid bit with mkdir -p.
#[test]
#[cfg(target_os = "linux")]
fn test_mkdir_parent_inherits_setgid() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("parent");
    at.set_mode("parent", 0o2755);

    ucmd.arg("-p")
        .arg("parent/child/grandchild")
        .succeeds()
        .no_output();

    // All descendants should inherit the setgid bit (0o2000)
    assert_eq!(at.metadata("parent").permissions().mode() & 0o2000, 0o2000);
    assert_eq!(
        at.metadata("parent/child").permissions().mode() & 0o2000,
        0o2000
    );
    assert_eq!(
        at.metadata("parent/child/grandchild").permissions().mode() & 0o2000,
        0o2000
    );
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_mkdir_concurrent_creation() {
    // Test concurrent mkdir -p operations: 10 iterations, 8 threads, 40 levels nesting
    use std::thread;

    for _ in 0..10 {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        let mut dir = at.plus("concurrent_test");
        dir.push("a");

        for _ in 0..40 {
            dir.push("a");
        }

        let path_str = dir.to_string_lossy().to_string();
        let bin_path = scene.bin_path.clone();

        let mut handles = vec![];

        for _ in 0..8 {
            let path_clone = path_str.clone();
            let bin_path_clone = bin_path.clone();

            let handle = thread::spawn(move || {
                // Use the actual uutils mkdir binary to test the real implementation
                let result = std::process::Command::new(&bin_path_clone)
                    .arg("mkdir")
                    .arg("-p")
                    .arg(&path_clone)
                    .current_dir(std::env::current_dir().unwrap())
                    .output();

                match result {
                    Ok(output) => {
                        assert!(
                            output.status.success(),
                            "mkdir failed: {}",
                            String::from_utf8_lossy(&output.stderr)
                        );
                    }
                    Err(e) => panic!("Failed to execute mkdir: {e}"),
                }
            });
            handles.push(handle);
        }

        handles
            .drain(..)
            .map(|handle| handle.join().unwrap())
            .count();

        assert!(at.dir_exists(&path_str));
    }
}

#[cfg(unix)]
#[test]
fn test_mkdir_inside_inexistent_dir() {
    new_ucmd!()
        .arg("a/b")
        .fails_with_code(1)
        .stderr_is("mkdir: cannot create directory 'a/b': No such file or directory\n");
}

#[test]
fn test_mkdir_numeric_looking_name_in_error() {
    let scene = TestScenario::new(util_name!());
    for name in ["0042", "-0042", "7e2"] {
        scene.fixtures.mkdir(name);
    }
    scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&["--", "0042", "-0042", "7e2"])
        .fails_with_code(1)
        .stderr_is(concat!(
            "mkdir: cannot create directory '0042': File exists\n",
            "mkdir: cannot create directory '-0042': File exists\n",
            "mkdir: cannot create directory '7e2': File exists\n",
        ));
}

#[test]
fn test_mkdir_parents_over_existing_file() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.touch("0077");
    scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&["-p", "0077"])
        .fails_with_code(1)
        .stderr_is("mkdir: cannot create directory '0077': File exists\n");
}

#[cfg(unix)]
#[test]
fn test_mkdir_error_escapes_special_chars() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.mkdir("don't");
    scene.fixtures.mkdir("tab\there");
    scene
        .ucmd()
        .env("LC_ALL", "C")
        .args(&["don't", "tab\there"])
        .fails_with_code(1)
        .stderr_is(concat!(
            "mkdir: cannot create directory 'don\\'t': File exists\n",
            "mkdir: cannot create directory 'tab\\there': File exists\n",
        ));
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
            .args(&["-m", "u+rw?x", "some_dir"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("invalid operator"), "{stderr}");
        // The caret lands on `?`: three columns of `-m ` and four of mode.
        assert_eq!(result.caret_column(), Some(8), "{stderr}");
    }

    #[test]
    fn test_snippet_points_into_the_second_clause() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-m", "u=r,g!w", "some_dir"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        // Clauses are parsed one at a time, but the caret is placed in the
        // whole mode: `!` is its sixth character, after `-m `.
        assert_eq!(result.caret_column(), Some(9), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        // The test harness pipes stderr, so the report must not appear.
        new_ucmd!()
            .args(&["-m", "u+rw?x", "some_dir"])
            .fails_with_code(1)
            .stderr_only("mkdir: invalid mode 'u+rw?x'\n");
    }

    #[test]
    fn test_plain_message_quotes_control_character() {
        new_ucmd!()
            .args(&["-m", "a=\x01", "some_dir"])
            .fails_with_code(1)
            .stderr_only("mkdir: invalid mode 'a=\\001'\n");
    }

    #[test]
    fn test_terminal_message_quotes_control_character() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["-m", "a=\x01", "some_dir"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(
            stderr.contains("invalid operator (expected +, -, or =, but found \\001)"),
            "{stderr}"
        );
        assert!(stderr.contains("1 │ -m a=\\001 some_dir"), "{stderr}");
        assert_eq!(result.caret_column(), Some(6), "{stderr}");
        assert!(!stderr.contains('\x01'), "{stderr:?}");
    }

    #[test]
    fn test_terminal_message_quotes_attached_mode() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["--mode=a=\x01", "some_dir"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("--mode=a=\\001 some_dir"), "{stderr}");
        assert_eq!(result.caret_column(), Some(10), "{stderr}");
        assert!(!stderr.contains('\x01'), "{stderr:?}");
    }

    #[test]
    fn test_terminal_message_quotes_mode_after_matching_operand() {
        let result = new_ucmd!()
            .terminal_sim_stderr()
            .args(&["a=\x01", "--mode=a=\x01", "some_dir"])
            .fails_with_code(1);
        let stderr = result.stderr_str();

        assert!(stderr.contains("--mode=a=\\001 some_dir"), "{stderr}");
        assert_eq!(result.caret_column(), Some(14), "{stderr}");
    }
}

#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_mkdir_concurrent_non_recursive() {
    // Test concurrent mkdir operations without -p: exactly one process must succeed per round
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    for round in 0..10 {
        let scene = TestScenario::new(util_name!());
        let target_dir = scene.fixtures.plus(format!("concurrent_target_{round}"));
        let path_str = target_dir.to_string_lossy().to_string();
        let bin_path = scene.bin_path.clone();

        let winners = Arc::new(AtomicUsize::new(0));
        let mut handles = vec![];

        for _ in 0..16 {
            let path_clone = path_str.clone();
            let bin_path_clone = bin_path.clone();
            let winners_clone = Arc::clone(&winners);

            let handle = thread::spawn(move || {
                let result = std::process::Command::new(&bin_path_clone)
                    .arg("mkdir")
                    .arg(&path_clone)
                    .current_dir(std::env::current_dir().unwrap())
                    .output()
                    .expect("failed to run binary");
                if result.status.success() {
                    winners_clone.fetch_add(1, Ordering::SeqCst);
                }
            });
            handles.push(handle);
        }

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(
            winners.load(Ordering::SeqCst),
            1,
            "round {round}: expected exactly 1 winner for concurrent non-recursive mkdir"
        );
        assert!(
            scene
                .fixtures
                .dir_exists(format!("concurrent_target_{round}"))
        );
    }
}

/// `mkdir -p` creates each directory without a stat of it first.
#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
#[test]
fn test_parents_no_stat() {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.mkdir("old_dir");
    if !std::process::Command::new("strace")
        .args(["-o", "/dev/null", "true"])
        .output()
        .is_ok_and(|probe| probe.status.success())
    {
        eprintln!("skipping: strace is unavailable");
        return;
    }
    ts.cmd("strace")
        .args(&["-qq", "-o", "trace", "-e", "trace=%%stat"])
        .arg(&ts.bin_path)
        .args(&["mkdir", "-p", "old_dir/new_dir/leaf"])
        .succeeds()
        .no_output();
    assert!(ts.fixtures.dir_exists("old_dir/new_dir/leaf"));
    let trace = ts.fixtures.read("trace");
    assert!(!trace.contains("old_dir"), "{trace}");
}

/// A parent that is not a directory is reported as GNU does.
#[cfg(unix)]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest]
#[case::file("file/sub", "'file/sub': Not a directory")]
#[case::dangling_symlink("dangling/sub", "'dangling': File exists")]
#[case::dangling_symlink_deeper("dangling/sub/leaf", "'dangling': File exists")]
fn test_parents_not_directory(#[case] path: &str, #[case] err: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.symlink_file("missing", "dangling");
    ucmd.args(&["-p", path])
        .fails_with_code(1)
        .stderr_only(format!("mkdir: cannot create directory {err}\n"));
}

/// A parent that is a symlink loop is reported as GNU does.
#[cfg(unix)]
#[uutests::wasi_ignore(ErrnoMessageMismatch)]
#[rstest]
#[case::symlink_loop("loop/sub")]
#[case::symlink_loop_deeper("loop/sub/leaf")]
fn test_parents_symlink_loop(#[case] path: &str) {
    // The C libraries word ELOOP differently.
    let eloop = if cfg!(target_os = "android") {
        "Too many symbolic links encountered"
    } else if cfg!(target_env = "musl") {
        "Symbolic link loop"
    } else {
        "Too many levels of symbolic links"
    };
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("loop", "loop");
    ucmd.args(&["-p", path])
        .fails_with_code(1)
        .stderr_only(format!("mkdir: cannot create directory 'loop': {eloop}\n"));
}

/// `mkdir -pv` reports only the directories it creates, not the drive root.
#[cfg(windows)]
#[test]
fn test_parents_verbose_absolute_path() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let path = at.plus("new");
    let result = ts.ucmd().arg("-pv").arg(&path).succeeds();
    let out = result.stdout_str();
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.contains("created directory"), "{out}");
    assert!(at.dir_exists("new"));
}
