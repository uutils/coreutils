// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (flags) reflink (fs) tmpfs (linux) filefrag rlimit Rlim NOFILE FSIZE SIGXFSZ clob btrfs neve ROOTDIR USERDIR outfile subvolume uufs xattrs ELOOP
// spell-checker:ignore bdfl hlsl IRWXO IRWXG nconfined matchpathcon libselinux-devel prwx doesnotexist reftests subdirs mksocket srwx dstlink sublink mcstransd

use rstest::rstest;
use uucore::display::Quotable;
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::get_getfattr_output;
use uutests::util::TestScenario;
use uutests::{at_and_ucmd, new_ucmd, path, util_name};

use std::fs::set_permissions;

use std::io::Write;
#[cfg(not(windows))]
use std::os::unix::fs;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};
#[cfg(windows)]
use std::os::windows::fs::symlink_file;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use std::ffi::OsString;
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::fs as std_fs;
use std::thread::sleep;
use std::time::Duration;

#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(feature = "truncate")]
use uutests::util::path;

static TEST_EXISTING_FILE: &str = "existing_file.txt";
static TEST_HELLO_WORLD_SOURCE: &str = "hello_world.txt";
static TEST_HELLO_WORLD_SOURCE_SYMLINK: &str = "hello_world.txt.link";
static TEST_HELLO_WORLD_DEST: &str = "copy_of_hello_world.txt";
static TEST_HELLO_WORLD_DEST_SYMLINK: &str = "copy_of_hello_world.txt.link";
static TEST_HOW_ARE_YOU_SOURCE: &str = "how_are_you.txt";
static TEST_HOW_ARE_YOU_DEST: &str = "hello_dir/how_are_you.txt";
static TEST_COPY_TO_FOLDER: &str = "hello_dir/";
static TEST_COPY_TO_FOLDER_FILE: &str = "hello_dir/hello_world.txt";
static TEST_COPY_FROM_FOLDER: &str = "hello_dir_with_file/";
static TEST_COPY_FROM_FOLDER_FILE: &str = "hello_dir_with_file/hello_world.txt";
static TEST_COPY_TO_FOLDER_NEW: &str = "hello_dir_new";
static TEST_COPY_TO_FOLDER_NEW_FILE: &str = "hello_dir_new/hello_world.txt";
#[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
static TEST_MOUNT_COPY_FROM_FOLDER: &str = "dir_with_mount";
#[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
static TEST_MOUNT_MOUNTPOINT: &str = "mount";
#[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
static TEST_MOUNT_OTHER_FILESYSTEM_FILE: &str = "mount/DO_NOT_copy_me.txt";
static TEST_NONEXISTENT_FILE: &str = "nonexistent_file.txt";
#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "netbsd"
))]
use uutests::util::compare_xattrs;

/// Assert that mode, ownership, and permissions of two metadata objects match.
#[cfg(all(not(windows), not(target_os = "freebsd"), not(target_os = "openbsd")))]
macro_rules! assert_metadata_eq {
    ($m1:expr, $m2:expr) => {{
        assert_eq!($m1.mode(), $m2.mode(), "mode is different");
        assert_eq!($m1.uid(), $m2.uid(), "uid is different");
        assert_eq!($m1.atime(), $m2.atime(), "atime is different");
        assert_eq!(
            $m1.atime_nsec(),
            $m2.atime_nsec(),
            "atime_nsec is different"
        );
        assert_eq!($m1.mtime(), $m2.mtime(), "mtime is different");
        assert_eq!(
            $m1.mtime_nsec(),
            $m2.mtime_nsec(),
            "mtime_nsec is different"
        );
    }};
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_stream_to_full() {
    let (_, mut ucmd) = at_and_ucmd!();
    ucmd.arg("/dev/zero")
        .arg("/dev/full")
        .fails()
        .stderr_contains("No space");
}

#[test]
#[cfg(target_os = "linux")]
fn test_cp_verbose_write_error_is_reported() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("source_file");
    ucmd.arg("--verbose")
        .arg("source_file")
        .arg("dest_file")
        .set_stdout(std::fs::File::create("/dev/full").unwrap())
        .fails()
        .stderr_is("cp: write error: No space left on device\n");

    // The copy itself should still succeed even though reporting it on
    // stdout failed.
    assert!(at.file_exists("dest_file"));
}

#[test]
#[cfg(unix)]
fn test_cp_symlink_relative_source_in_cwd() {
    // The destination is in the current directory, with or without "./".
    for dest in ["b2.txt", "./b2.txt"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("b.txt");
        ucmd.args(&["-s", "b.txt", dest]).succeeds();

        assert!(at.is_symlink("b2.txt"), "with dest {dest}");
        assert_eq!(at.read_symlink("b2.txt"), "b.txt", "with dest {dest}");
    }
}

// The destination's parent is compared with the current directory by name
// and then by device/inode, so a path that merely resolves to
// the current directory is accepted.
#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
#[cfg(unix)]
fn test_cp_symlink_relative_source_dest_resolving_to_cwd() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("b.txt");
    let cwd_name = at.subdir.file_name().unwrap().to_str().unwrap().to_owned();
    let dest = format!("../{cwd_name}/b2");

    ucmd.args(&["-s", "b.txt", &dest]).succeeds();

    assert!(at.is_symlink("b2"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_symlink_relative_source_dest_in_symlink_to_cwd() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("b.txt");
    at.symlink_dir(".", "here");

    ucmd.args(&["-s", "b.txt", "here/b2"]).succeeds();

    assert!(at.is_symlink("b2"));
}

#[uutests::wasi_ignore(AbsoluteHostTmpdirOutsideGuestRoot)]
#[test]
#[cfg(unix)]
fn test_cp_symlink_absolute_source_into_subdir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("sub");
    at.touch("b.txt");
    ucmd.args(&["-s", &at.plus_as_string("b.txt"), "sub"])
        .succeeds();
    assert!(at.is_symlink("sub/b.txt"));
}

// The check must run before an existing destination is removed or backed up,
// otherwise a failed command still destroys data.
#[test]
#[cfg(unix)]
fn test_cp_symlink_relative_source_outside_cwd_existing_dest() {
    for extra in ["--remove-destination", "-b", "-f"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("b.txt");
        at.mkdir("sub");
        at.write("sub/b.txt", "keep me");

        ucmd.args(&["-s", extra, "b.txt", "sub"])
            .fails_with_code(1)
            .stderr_contains("can make relative symbolic links only in current directory");

        assert!(!at.is_symlink("sub/b.txt"), "with {extra}");
        assert_eq!(at.read("sub/b.txt"), "keep me", "with {extra}");
        assert!(!at.file_exists("sub/b.txt~"), "with {extra}");
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_symlink_relative_source_outside_cwd_existing_symlink_dest() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("b.txt");
    at.mkdir("sub");
    at.touch("other");
    at.symlink_file("other", "sub/b.txt");

    ucmd.args(&["-s", "--remove-destination", "b.txt", "sub"])
        .fails_with_code(1)
        .stderr_contains("can make relative symbolic links only in current directory");

    assert!(at.is_symlink("sub/b.txt"));
    assert_eq!(at.read_symlink("sub/b.txt"), at.plus_as_string("other"));
}

// `cp -rs dir out` with a relative dir: every link would be created in `out`,
// so refuse per file.
#[test]
#[cfg(unix)]
fn test_cp_symlink_recursive_relative_dir_outside_cwd() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/a.txt");

    ucmd.args(&["-rs", "dir", "out"])
        .fails_with_code(1)
        .stderr_contains("can make relative symbolic links only in current directory");

    assert!(!at.is_symlink("out/a.txt"));
}

#[test]
#[cfg(unix)]
fn test_cp_symlink_recursive_relative_dir_into_existing_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/a.txt");
    at.mkdir("out");

    ucmd.args(&["-rs", "dir", "out"])
        .fails_with_code(1)
        .stderr_contains("can make relative symbolic links only in current directory");

    assert!(!at.is_symlink("out/dir/a.txt"));
}

#[uutests::wasi_ignore(AbsoluteHostTmpdirOutsideGuestRoot)]
#[test]
#[cfg(unix)]
fn test_cp_symlink_recursive_absolute_dir_into_subdir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/a.txt");
    at.mkdir("out");

    ucmd.args(&["-rs", &at.plus_as_string("dir"), "out"])
        .succeeds();

    assert!(at.is_symlink("out/dir/a.txt"));
}

#[test]
fn test_cp_cp() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Invoke our binary to make the copy.
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();

    // Check the content of the destination file that was copied.
    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "Hello, World!\n");
}

#[test]
fn test_cp_existing_target() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_EXISTING_FILE)
        .succeeds();

    // Check the content of the destination file
    assert_eq!(at.read(TEST_EXISTING_FILE), "Hello, World!\n");

    // No backup should have been created
    assert!(!at.file_exists(format!("{TEST_EXISTING_FILE}~")));
}

#[test]
fn test_cp_duplicate_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds()
        .stderr_contains(format!(
            "source file '{TEST_HELLO_WORLD_SOURCE}' specified more than once"
        ));
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
}

#[test]
fn test_cp_duplicate_folder() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-r")
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds()
        .stderr_contains(format!(
            "source directory '{TEST_COPY_FROM_FOLDER}' specified more than once"
        ));
    assert!(at.dir_exists(format!("{TEST_COPY_TO_FOLDER}/{TEST_COPY_FROM_FOLDER}").as_str()));
}

#[test]
fn test_cp_duplicate_directories_merge() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Source directory 1
    at.mkdir_all("src_dir/subdir");
    at.write("src_dir/subdir/file1.txt", "content1");
    at.write("src_dir/subdir/file2.txt", "content2");

    // Source directory 2
    at.mkdir_all("src_dir2/subdir");
    at.write("src_dir2/subdir/file1.txt", "content3");

    // Destination
    at.mkdir("dest");

    // Perform merge copy
    ucmd.arg("-r")
        .arg("src_dir/subdir")
        .arg("src_dir2/subdir")
        .arg("dest")
        .succeeds();

    // Verify directory exists
    assert!(at.dir_exists("dest/subdir"));

    // file1.txt should be overwritten by src_dir2/subdir/file1.txt
    assert!(at.file_exists("dest/subdir/file1.txt"));
    assert_eq!(at.read("dest/subdir/file1.txt"), "content3");

    // file2.txt should remain from first copy
    assert!(at.file_exists("dest/subdir/file2.txt"));
    assert_eq!(at.read("dest/subdir/file2.txt"), "content2");
}

#[test]
fn test_cp_duplicate_files_normalized_path() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(format!("./{TEST_HELLO_WORLD_SOURCE}"))
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds()
        .stderr_contains(format!(
            "source file './{TEST_HELLO_WORLD_SOURCE}' specified more than once"
        ));
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
}

#[test]
fn test_cp_duplicate_files_with_plain_backup() {
    let (_, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .arg("--backup")
        .fails()
        // cp would skip duplicate src check and fail when it tries to overwrite the "just-created" file.
        .stderr_contains(
            "will not overwrite just-created 'hello_dir/hello_world.txt' with 'hello_world.txt",
        );
}

#[test]
fn test_cp_duplicate_files_with_numbered_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    // cp would skip duplicate src check and succeeds
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .arg("--backup=numbered")
        .succeeds();
    at.file_exists(TEST_COPY_TO_FOLDER_FILE);
    at.file_exists(format!("{TEST_COPY_TO_FOLDER}.~1~"));
}

#[test]
fn test_cp_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "a";

    at.touch(file);

    ucmd.arg(file)
        .arg(file)
        .fails_with_code(1)
        .stderr_contains(format!("'{file}' and '{file}' are the same file"));
}

#[rstest]
#[case::no_clobber(&["-n", "a", "a"], "")]
#[case::update_none(&["--update=none", "a", "a"], "")]
#[case::into_directory(&["-n", "a", "."], "")]
#[case::recursive(&["-rn", "d", "."], "")]
#[case::debug(&["-n", "--debug", "a", "a"], "skipped 'a'\n")]
fn test_cp_same_file_not_replaced(#[case] args: &[&str], #[case] stdout: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "a\n");
    at.mkdir("d");
    at.write("d/f", "f\n");

    ucmd.args(args).succeeds().stdout_only(stdout);
    assert_eq!(at.read("a"), "a\n");
    assert_eq!(at.read("d/f"), "f\n");
}

#[test]
fn test_cp_multiple_files_target_is_file() {
    new_ucmd!()
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_EXISTING_FILE)
        .fails()
        .stderr_contains("not a directory");
}

#[test]
fn test_cp_directory_not_recursive() {
    new_ucmd!()
        .arg(TEST_COPY_TO_FOLDER)
        .arg(TEST_HELLO_WORLD_DEST)
        .fails()
        .stderr_is(format!(
            "cp: -r not specified; omitting directory '{TEST_COPY_TO_FOLDER}'\n"
        ));
}

#[test]
fn test_cp_multiple_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();

    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
    assert_eq!(at.read(TEST_HOW_ARE_YOU_DEST), "How are you?\n");
}

#[test]
fn test_cp_multiple_files_with_nonexistent_file() {
    #[cfg(windows)]
    let error_msg = "The system cannot find the file specified";
    #[cfg(not(windows))]
    let error_msg = format!("'{TEST_NONEXISTENT_FILE}': No such file or directory");
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_NONEXISTENT_FILE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .fails()
        .stderr_contains(error_msg);

    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
    assert_eq!(at.read(TEST_HOW_ARE_YOU_DEST), "How are you?\n");
}

#[test]
fn test_cp_multiple_files_with_empty_file_name() {
    #[cfg(windows)]
    let error_msg = "The system cannot find the path specified";
    #[cfg(not(windows))]
    let error_msg = "'': No such file or directory";
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("")
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .fails()
        .stderr_contains(error_msg);

    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
    assert_eq!(at.read(TEST_HOW_ARE_YOU_DEST), "How are you?\n");
}

#[test]
// FixME: for MacOS, this has intermittent failures; track repair progress at GH:uutils/coreutils/issues/1590
#[cfg(not(target_vendor = "apple"))]
fn test_cp_recurse() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-r")
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_COPY_TO_FOLDER_NEW)
        .succeeds();

    // Check the content of the destination file that was copied.
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_NEW_FILE), "Hello, World!\n");
}

#[test]
#[cfg(not(target_vendor = "apple"))]
fn test_cp_recurse_several() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-r")
        .arg("-r")
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_COPY_TO_FOLDER_NEW)
        .succeeds();

    // Check the content of the destination file that was copied.
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_NEW_FILE), "Hello, World!\n");
}

#[test]
fn test_cp_recurse_source_path_ends_with_slash_dot() {
    let source_dir = "source_dir";
    let target_dir = "target_dir";
    let file = "file";
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(source_dir);
    at.touch(format!("{source_dir}/{file}"));

    ucmd.arg("-r")
        .arg(format!("{source_dir}/."))
        .arg(target_dir)
        .succeeds()
        .no_output();
    assert!(at.file_exists(format!("{target_dir}/{file}")));
}

#[rstest]
#[case::dotdot("src/sub/..")]
#[case::dotdot_slash("src/sub/../")]
fn test_cp_recurse_source_ends_with_dotdot_existing_target(#[case] source: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("src/sub");
    at.touch("src/f");
    at.mkdir("dst");

    ucmd.args(&["-r", source, "dst"]).succeeds().no_output();
    assert!(at.file_exists("dst/f"));
    assert!(at.dir_exists("dst/sub"));
    assert!(!at.file_exists("f"));
    assert!(!at.dir_exists("sub"));
}

#[test]
fn test_cp_with_dirs_t() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-t")
        .arg(TEST_COPY_TO_FOLDER)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .succeeds();
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
}

#[test]
// FixME: for MacOS, this has intermittent failures; track repair progress at GH:uutils/coreutils/issues/1590
#[cfg(not(target_vendor = "apple"))]
fn test_cp_with_dirs() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .ucmd()
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");

    scene
        .ucmd()
        .arg(TEST_COPY_FROM_FOLDER_FILE)
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();
    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "Hello, World!\n");
}

#[test]
fn test_cp_arg_target_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("-t")
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();

    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
}

#[test]
fn test_cp_arg_no_target_directory() {
    new_ucmd!()
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("-v")
        .arg("-T")
        .arg(TEST_COPY_TO_FOLDER)
        .fails()
        .stderr_is(format!(
            "cp: cannot overwrite directory '{TEST_COPY_TO_FOLDER}' with non-directory '{TEST_HELLO_WORLD_SOURCE}'\n"
        ));
}

#[test]
fn test_cp_arg_no_target_directory_with_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.mkdir("dir2");
    at.touch("dir/a");
    at.touch("dir/b");

    ucmd.arg("-rT")
        .arg("dir")
        .arg("dir2")
        .succeeds()
        .no_output();

    assert!(at.plus("dir2").join("a").exists());
    assert!(at.plus("dir2").join("b").exists());
    assert!(!at.plus("dir2").join("dir").exists());
}

#[test]
fn test_cp_arg_no_target_directory_with_recursive_target_does_not_exists() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.touch("dir/a");
    at.touch("dir/b");

    let target = "create_me";
    assert!(!at.plus(target).exists());

    ucmd.arg("-rT")
        .arg("dir")
        .arg(target)
        .succeeds()
        .no_output();

    assert!(at.plus(target).join("a").exists());
    assert!(at.plus(target).join("b").exists());
    assert!(!at.plus(target).join("dir").exists());
}

/// A subdirectory named like the source must stay one level down (issue #15744).
#[rstest]
#[case::new_target(&["dir", "new"], "new")]
#[case::new_target_trailing_slash(&["dir", "new/"], "new")]
#[case::existing_target(&["dir", "existing"], "existing")]
#[case::source_trailing_slash(&["dir/", "new"], "new")]
#[case::source_curdir(&["dir/.", "new"], "new")]
#[case::existing_target_source_curdir(&["dir/.", "existing"], "existing")]
fn test_cp_no_target_directory_keeps_source_named_subdir(
    #[case] args: &[&str],
    #[case] target: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("dir/dir");
    at.mkdir("existing");
    at.write("dir/f", "outer");
    at.write("dir/dir/f", "inner");
    at.write("dir/dir/g", "g");

    ucmd.arg("-rT").args(args).succeeds().no_output();

    assert_eq!(at.read(format!("{target}/f")), "outer");
    assert!(at.dir_exists(format!("{target}/dir")));
    assert_eq!(at.read(format!("{target}/dir/f")), "inner");
    assert_eq!(at.read(format!("{target}/dir/g")), "g");
    assert!(!at.file_exists(format!("{target}/g")));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_no_target_directory_preserves_outer_mode() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("dir/dir");
    at.set_mode("dir", 0o700);
    at.set_mode("dir/dir", 0o755);

    ucmd.args(&["-aT", "dir", "new"]).succeeds().no_output();

    assert_eq!(at.metadata("new").permissions().mode() & 0o777, 0o700);
    assert_eq!(at.metadata("new/dir").permissions().mode() & 0o777, 0o755);
}

#[test]
fn test_cp_target_directory_is_file() {
    new_ucmd!()
        .arg("-t")
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .fails()
        .stderr_contains(format!("'{TEST_HOW_ARE_YOU_SOURCE}' is not a directory"));
}

#[rstest]
#[case::different(&["-t", "d1", "-t", "d2"])]
#[case::same(&["-t", "d1", "-t", "d1"])]
#[case::long(&["--target-directory=d1", "--target-dir", "d2"])]
#[case::missing_first(&["-t", "missing", "-t", "d2"])]
fn test_cp_multiple_target_directories(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.mkdir("d1");
    at.mkdir("d2");
    ucmd.args(args)
        .arg("a")
        .fails_with_code(1)
        .stderr_only("cp: multiple target directories specified\n");
    assert!(!at.file_exists("d1/a"));
    assert!(!at.file_exists("d2/a"));
}

#[test]
fn test_cp_arg_interactive_no_answer() {
    new_ucmd!()
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg("-i")
        .succeeds()
        .no_stdout();
}

#[test]
fn test_cp_arg_update_none() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg("--update=none")
        .succeeds()
        .no_output();
    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "How are you?\n");
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[cfg(unix)]
#[rstest]
#[case::no_clobber("-n", false)]
#[case::update_none("--update=none", false)]
#[case::archive_no_clobber("-an", false)]
#[case::declined_prompt("-i", true)]
fn test_cp_recursive_continues_after_skipped_file(#[case] arg: &str, #[case] prompts: bool) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("source");
    at.mkdir_all("destination/source");
    at.write("source/first", "first contents");
    at.write("source/second", "second contents");
    // Skip whichever file the traversal reaches first, so the other one comes after it.
    let order = walkdir::WalkDir::new(at.plus("source"))
        .min_depth(1)
        .into_iter()
        .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let (skipped, copied) = (&order[0], &order[1]);
    at.write(format!("destination/source/{skipped}"), "old contents");

    ucmd.args(&["-R", arg, "source", "destination"]);
    // Only the prompt reads stdin; writing to a cp that never reads it can fail.
    if prompts {
        ucmd.pipe_in("n\n")
            .succeeds()
            .stderr_only(format!("cp: overwrite 'destination/source/{skipped}'? "));
    } else {
        ucmd.succeeds().no_output();
    }

    assert_eq!(
        at.read(format!("destination/source/{skipped}")),
        "old contents"
    );
    assert_eq!(
        at.read(format!("destination/source/{copied}")),
        at.read(format!("source/{copied}"))
    );
}

#[test]
fn test_cp_arg_update_none_fail() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg("--update=none-fail")
        .fails()
        .stderr_contains(format!("not replacing '{TEST_HOW_ARE_YOU_SOURCE}'"));
    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "How are you?\n");
}

#[test]
fn test_cp_arg_update_all() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg("--update=all")
        .succeeds()
        .no_output();

    assert_eq!(
        at.read(TEST_HOW_ARE_YOU_SOURCE),
        at.read(TEST_HELLO_WORLD_SOURCE)
    );
}

#[test]
fn test_cp_arg_update_older_dest_not_older_than_src() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_dest_not_older_file1";
    let new = "test_cp_arg_update_dest_not_older_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    at.write(old, old_content);
    at.write(new, new_content);

    ucmd.arg(old)
        .arg(new)
        .arg("--update=older")
        .succeeds()
        .no_output();

    assert_eq!(at.read(new), "new content\n");
}

#[test]
fn test_cp_arg_update_older_dest_not_older_than_src_no_verbose_output() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_dest_not_older_file1";
    let new = "test_cp_arg_update_dest_not_older_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    at.write(old, old_content);
    at.write(new, new_content);

    ucmd.arg(old)
        .arg(new)
        .arg("--verbose")
        .arg("--update=older")
        .succeeds()
        .no_output();

    assert_eq!(at.read(new), "new content\n");
}

#[test]
fn test_cp_arg_update_older_dest_older_than_src() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_dest_older_file1";
    let new = "test_cp_arg_update_dest_older_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(new)
        .arg(old)
        .arg("--update=older")
        .succeeds()
        .no_output();

    assert_eq!(at.read(old), "new content\n");
}

#[test]
fn test_cp_arg_update_older_dest_older_than_src_with_verbose_output() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_dest_older_file1";
    let new = "test_cp_arg_update_dest_older_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(new)
        .arg(old)
        .arg("--verbose")
        .arg("--update=older")
        .succeeds()
        .no_stderr()
        .stdout_is(format!("'{new}' -> '{old}'\n"));

    assert_eq!(at.read(old), "new content\n");
}

#[test]
fn test_cp_arg_update_short_no_overwrite() {
    // same as --update=older
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_short_no_overwrite_file1";
    let new = "test_cp_arg_update_short_no_overwrite_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(old).arg(new).arg("-u").succeeds().no_output();

    assert_eq!(at.read(new), "new content\n");
}

#[test]
fn test_cp_arg_update_short_overwrite() {
    // same as --update=older
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_short_overwrite_file1";
    let new = "test_cp_arg_update_short_overwrite_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(new).arg(old).arg("-u").succeeds().no_output();

    assert_eq!(at.read(old), "new content\n");
}

#[rstest]
#[case::all(&["--update=all", "-u"])]
#[case::none_with_backup(&["--update=none", "-u", "-b"])]
#[case::all_between_short(&["-u", "--update=all", "-u"])]
fn test_cp_arg_update_short_after_long(#[case] args: &[&str]) {
    // the last of -u and --update decides
    let (at, mut ucmd) = at_and_ucmd!();
    at.make_file("src")
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    at.write("dest", "dest\n");

    ucmd.args(args)
        .args(&["src", "dest"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("dest"), "dest\n");
}

#[rstest]
#[case::all(&["-u", "--update=all"])]
#[case::all_after_two_short(&["-u", "-u", "--update=all"])]
#[case::all_with_backup(&["-u", "--update=all", "-b"])]
fn test_cp_arg_update_long_after_short(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    let mut src = at.make_file("src");
    src.write_all(b"src\n").unwrap();
    src.set_modified(std::time::UNIX_EPOCH).unwrap();
    at.write("dest", "dest\n");

    ucmd.args(args)
        .args(&["src", "dest"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("dest"), "src\n");
    assert_eq!(at.file_exists("dest~"), args.contains(&"-b"));
}

#[rstest]
#[case::update(&["-u", "src", "dest"], "dest")]
#[case::update_older(&["--update=older", "src", "dest"], "dest")]
#[case::update_into_dir(&["-u", "src", "dir/"], "dir/src")]
#[case::interactive_no(&["-i", "src", "dest"], "dest")]
fn test_cp_debug_skipped(#[case] args: &[&str], #[case] skipped: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.make_file("src")
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    at.write("dest", "dest\n");
    at.mkdir("dir");
    at.write("dir/src", "dest\n");

    // Only -i reads the answer; the others may exit before it is written.
    ucmd.arg("--debug")
        .args(args)
        .pipe_in("n\n")
        .ignore_stdin_write_error()
        .succeeds()
        .stdout_is(format!("skipped '{skipped}'\n"));

    assert_eq!(at.read(skipped), "dest\n");
}

#[test]
fn test_cp_arg_update_none_then_all() {
    // take last if multiple update args are supplied,
    // update=all wins in this case
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_none_then_all_file1";
    let new = "test_cp_arg_update_none_then_all_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(old)
        .arg(new)
        .arg("--update=none")
        .arg("--update=all")
        .succeeds()
        .no_output();

    assert_eq!(at.read(new), "old content\n");
}

#[test]
fn test_cp_arg_update_all_then_none() {
    // take last if multiple update args are supplied,
    // update=none wins in this case
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_cp_arg_update_all_then_none_file1";
    let new = "test_cp_arg_update_all_then_none_file2";
    let old_content = "old content\n";
    let new_content = "new content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(old)
        .arg(new)
        .arg("--update=all")
        .arg("--update=none")
        .succeeds()
        .no_output();

    assert_eq!(at.read(new), "new content\n");
}

#[test]
fn test_cp_arg_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-i", "a", "b"])
        .pipe_in("N\n")
        .succeeds()
        .no_stdout()
        .stderr_is("cp: overwrite 'b'? ");
}

#[test]
#[cfg(not(any(target_os = "android", target_os = "freebsd", target_os = "openbsd")))]
fn test_cp_arg_interactive_update_overwrite_newer() {
    // -u -i won't show the prompt to validate the override or not
    // Therefore, the error code will be 0
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-i", "-u", "a", "b"])
        .pipe_in("")
        .succeeds()
        .no_stdout();
    // Make extra sure that closing stdin behaves identically to piping-in nothing.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-i", "-u", "a", "b"]).succeeds().no_stdout();
}

#[test]
#[cfg(not(any(target_os = "android", target_os = "freebsd")))]
fn test_cp_arg_interactive_update_overwrite_older() {
    // -u -i *WILL* show the prompt to validate the override.
    // The exit code is 0 whatever the response is.
    // Option N
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("b");
    sleep(Duration::from_millis(100));
    at.touch("a");
    ucmd.args(&["-i", "-u", "a", "b"])
        .pipe_in("N\n")
        .succeeds()
        .no_stdout()
        .stderr_is("cp: overwrite 'b'? ");

    // Option Y
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("b");
    sleep(Duration::from_millis(100));
    at.touch("a");
    ucmd.args(&["-i", "-u", "a", "b"])
        .pipe_in("Y\n")
        .succeeds()
        .no_stdout();
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_cp_arg_interactive_verbose() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-vi", "a", "b"])
        .pipe_in("N\n")
        .succeeds()
        .stderr_is("cp: overwrite 'b'? ")
        .no_stdout();
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_cp_arg_interactive_verbose_clobber() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-vin", "--debug", "a", "b"])
        .succeeds()
        .stdout_contains("skipped 'b'");
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_f_i_verbose_non_writeable_destination_y() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.touch("b");

    // Non-writeable file
    at.set_mode("b", 0o0000);

    ucmd.args(&["-f", "-i", "--verbose", "a", "b"])
        .pipe_in("y")
        .succeeds()
        .stderr_is("cp: replace 'b', overriding mode 0000 (---------)? ")
        .stdout_is("removed 'b'\n'a' -> 'b'\n");
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_f_i_verbose_non_writeable_destination_empty() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.touch("b");

    // Non-writeable file
    at.set_mode("b", 0o0000);

    ucmd.args(&["-f", "-i", "--verbose", "a", "b"])
        .pipe_in("")
        .succeeds()
        .stderr_only("cp: replace 'b', overriding mode 0000 (---------)? ");
}

#[test]
#[cfg(target_os = "linux")]
fn test_cp_arg_link() {
    use std::os::linux::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--link")
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();

    assert_eq!(at.metadata(TEST_HELLO_WORLD_SOURCE).st_nlink(), 2);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_arg_link_with_dest_hardlink_to_source() {
    use std::os::linux::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let hardlink = "hardlink";

    at.touch(file);
    at.hard_link(file, hardlink);

    ucmd.args(&["--link", file, hardlink]).succeeds();

    assert_eq!(at.metadata(file).st_nlink(), 2);
    assert!(at.file_exists(file));
    assert!(at.file_exists(hardlink));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_arg_link_with_same_file() {
    use std::os::linux::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";

    at.touch(file);

    ucmd.args(&["--link", file, file]).succeeds();

    assert_eq!(at.metadata(file).st_nlink(), 1);
    assert!(at.file_exists(file));
}

// A hard link shares the source's inode, so `cp --link` must not change the
// mode of the file it links to.
#[test]
// Android's app-private filesystem refuses hard links.
#[cfg(all(unix, not(target_os = "android")))]
fn test_cp_arg_link_keeps_source_mode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("src", "a");
    at.set_mode("src", 0o755);
    scene
        .ucmd()
        .umask(0o077)
        .args(&["-l", "src", "lnk"])
        .succeeds();
    assert_eq!(at.metadata("src").permissions().mode() & 0o777, 0o755);

    at.write("orig", "a");
    at.set_mode("orig", 0o600);
    at.write("dest", "b");
    at.set_mode("dest", 0o777);
    scene.ucmd().args(&["-lf", "orig", "dest"]).succeeds();
    assert_eq!(at.metadata("orig").permissions().mode() & 0o777, 0o600);
    assert_eq!(at.metadata("dest").permissions().mode() & 0o777, 0o600);
}

// Android's app-private filesystem refuses hard links.
#[cfg(all(unix, not(target_os = "android")))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest]
#[case::hard_link("-l", "hard link")]
#[case::symlink("-s", "symlink")]
fn test_cp_link_error_names_full_paths(#[case] option: &str, #[case] kind: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("s");
    at.mkdir("d");
    at.write("s/n", "a");
    at.write("d/n", "b");
    // -s only accepts a relative source when the destination is in the cwd.
    let source = at.plus_as_string("s/n");
    ucmd.args(&[option, &source, "d"])
        .fails_with_code(1)
        .stderr_contains(format!("cp: cannot create {kind} 'd/n' to '{source}'"));
}

#[test]
#[cfg(target_os = "linux")]
fn test_cp_verbose_preserved_link_to_dir() {
    use std::os::linux::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let hardlink = "hardlink";
    let dir = "dir";
    let dst_file = "dir/file";
    let dst_hardlink = "dir/hardlink";

    at.touch(file);
    at.hard_link(file, hardlink);
    at.mkdir(dir);

    ucmd.args(&["-d", "--verbose", file, hardlink, dir])
        .succeeds()
        .stdout_is("'file' -> 'dir/file'\n'hardlink' -> 'dir/hardlink'\n");

    assert!(at.file_exists(dst_file));
    assert!(at.file_exists(dst_hardlink));
    assert_eq!(at.metadata(dst_file).st_nlink(), 2);
    assert_eq!(at.metadata(dst_hardlink).st_nlink(), 2);
    assert_eq!(
        at.metadata(dst_file).st_ino(),
        at.metadata(dst_hardlink).st_ino()
    );
}

#[test]
fn test_cp_arg_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--symbolic-link")
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();

    assert!(at.is_symlink(TEST_HELLO_WORLD_DEST));
    assert_eq!(
        std::fs::read_link(at.plus(TEST_HELLO_WORLD_DEST)).unwrap(),
        Path::new(TEST_HELLO_WORLD_SOURCE)
    );
    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "Hello, World!\n");
}

// Recursively copying a tree that contains a symlink must not run chmod through
// the destination symlink cp just created. chmod() follows symlinks, so doing so
// would change the mode of the link target, which can live outside the copied
// tree. GNU cp leaves the target untouched.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_symlink_preserves_target_mode() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("target_dir");
    at.touch("target_dir/file.txt");
    at.set_mode("target_dir/file.txt", 0o600);

    at.mkdir("src");
    at.symlink_file("target_dir/file.txt", "src/link");

    ucmd.arg("-r").arg("src").arg("dst").succeeds();

    assert!(at.is_symlink("dst/link"));
    assert_eq!(
        at.metadata("target_dir/file.txt").permissions().mode() & 0o777,
        0o600
    );
}

// With --remove-destination onto a symlink, cp removes the link and creates a
// fresh regular file, so the final chmod must not be skipped based on the
// destination's pre-copy symlink state. GNU cp gives the new file the source
// mode masked by the umask (664 & ~022 = 644 here); skipping the chmod leaves
// it at the restrictive 0o600 creation mode (or at the raw cloned source mode
// on filesystems that copy via clonefile).
#[test]
#[cfg(unix)]
fn test_cp_remove_destination_symlink_applies_mode() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("src");
    at.set_mode("src", 0o664);
    at.touch("target");
    at.symlink_file("target", "dst");

    ucmd.umask(0o022)
        .arg("--remove-destination")
        .arg("src")
        .arg("dst")
        .succeeds();

    assert!(!at.is_symlink("dst"));
    assert_eq!(at.metadata("dst").permissions().mode() & 0o777, 0o644);
}

// A umask that strips the owner write bit (0o333 here) makes the freshly
// created destination read-only. The copy must keep using the fd from the
// creating open instead of re-opening the path for writing, which fails
// with EACCES and leaves an empty file behind (LP: #2164777).
#[test]
#[cfg(unix)]
fn test_cp_umask_stripping_owner_write_bit() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("input.txt", "copied through the first fd\n");
    at.set_mode("input.txt", 0o664);

    ucmd.umask(0o333)
        .arg("input.txt")
        .arg("output.txt")
        .succeeds()
        .no_output();

    assert_eq!(at.read("output.txt"), "copied through the first fd\n");
    assert_eq!(
        at.metadata("output.txt").permissions().mode() & 0o777,
        0o444
    );
}

// Same umask scenario without a clone attempt: on reflink-capable
// filesystems the test above succeeds via FICLONE and never reaches the
// fallback, so pin the plain and sparse copy paths explicitly.
#[cfg(not(wasi_runner))]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_cp_umask_stripping_owner_write_bit_reflink_never() {
    for sparse in ["--sparse=auto", "--sparse=always"] {
        let (at, mut ucmd) = at_and_ucmd!();

        at.write("input.txt", "written while still writable\n");
        at.set_mode("input.txt", 0o664);

        ucmd.umask(0o333)
            .args(&["--reflink=never", sparse, "input.txt", "output.txt"])
            .succeeds()
            .no_output();

        assert_eq!(at.read("output.txt"), "written while still writable\n");
        assert_eq!(
            at.metadata("output.txt").permissions().mode() & 0o777,
            0o444
        );
    }
}

// Regression for #14549: `cp -r` (without preserve) must apply the umask to
// directories it creates, matching GNU, instead of copying the source's mode.
#[test]
#[cfg(unix)]
fn test_cp_recursive_dir_applies_umask() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("src");
    at.mkdir("src/dir");
    at.set_mode("src/dir", 0o777);

    ucmd.umask(0o077).args(&["-r", "src", "d"]).succeeds();

    // 0o777 & ~0o077 = 0o700, not the source's raw 0o777.
    assert_eq!(at.metadata("d/dir").permissions().mode() & 0o777, 0o700);
}

// The umask alone never covers setuid/setgid, so a non-preserving `cp -r`
// must clear them on the directories it creates. The sticky bit survives.
#[uutests::wasi_ignore(DirectoryModesUmaskNotFaithful)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_dir_drops_setuid_setgid() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("tree");
    for (name, mode) in [
        ("tree/setgid", 0o2731u32),
        ("tree/setuid", 0o4713),
        ("tree/sticky", 0o1735),
    ] {
        at.mkdir(name);
        at.set_mode(name, mode);
    }

    scene
        .ucmd()
        .umask(0o026)
        .args(&["-r", "tree", "plain"])
        .succeeds();

    assert_eq!(
        at.metadata("plain/setgid").permissions().mode() & 0o7777,
        0o711
    );
    assert_eq!(
        at.metadata("plain/setuid").permissions().mode() & 0o7777,
        0o711
    );
    assert_eq!(
        at.metadata("plain/sticky").permissions().mode() & 0o7777,
        0o1711
    );

    // An explicit preserve keeps the mode as-is, umask and special bits alike.
    scene
        .ucmd()
        .umask(0o026)
        .args(&["-r", "--preserve=mode", "tree", "kept"])
        .succeeds();

    assert_eq!(
        at.metadata("kept/setgid").permissions().mode() & 0o7777,
        0o2731
    );
    assert_eq!(
        at.metadata("kept/setuid").permissions().mode() & 0o7777,
        0o4713
    );
}

// When --reflink=always fails, GNU cp removes a destination it created
// itself but keeps a pre-existing (truncated) one. Only observable on
// filesystems without clone support; when the clone succeeds there is
// nothing to clean up.
#[cfg(not(wasi_runner))]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_cp_reflink_always_failure_dest_cleanup() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("payload.txt", "reflink me\n");
    let fresh = scene
        .ucmd()
        .args(&["--reflink=always", "payload.txt", "fresh.txt"])
        .run();
    if fresh.succeeded() {
        return; // clone worked, the failure path is unreachable here
    }
    assert!(!at.file_exists("fresh.txt"));

    at.write("kept.txt", "previous contents\n");
    scene
        .ucmd()
        .args(&["--reflink=always", "payload.txt", "kept.txt"])
        .fails();
    assert!(at.file_exists("kept.txt"));
    assert_eq!(at.read("kept.txt"), "");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_reflink_always_failure() {
    let scene = TestScenario::new(util_name!());
    scene
        .ucmd()
        .args(&["--reflink=always", "/dev/null", "/dev/full"])
        .fails()
        .no_stdout()
        .stderr_contains("Invalid argument");
    scene
        .ucmd()
        .args(&["--reflink=always", "/dev/null", "target"])
        .fails()
        .no_stdout()
        .stderr_contains("ross-device link"); // cover both of glibc and musl
}

#[test]
fn test_cp_arg_no_clobber() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg("--no-clobber")
        .arg("--debug")
        .succeeds()
        .stdout_contains("skipped 'how_are_you.txt'");

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "How are you?\n");
}

#[test]
fn test_cp_arg_no_clobber_inferred_arg() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg("--no-clob")
        .arg("--debug")
        .succeeds()
        .stdout_contains("skipped 'how_are_you.txt'");

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "How are you?\n");
}

#[test]
fn test_cp_arg_no_clobber_twice() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch(TEST_HELLO_WORLD_SOURCE);
    scene
        .ucmd()
        .arg("--no-clobber")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_DEST)
        .arg("--debug")
        .succeeds()
        .no_stderr();

    assert_eq!(at.read(TEST_HELLO_WORLD_SOURCE), "");

    at.append(TEST_HELLO_WORLD_SOURCE, "some-content");
    scene
        .ucmd()
        .arg("--no-clobber")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_DEST)
        .arg("--debug")
        .succeeds()
        .stdout_contains(format!("skipped '{TEST_HELLO_WORLD_DEST}'"));

    assert_eq!(at.read(TEST_HELLO_WORLD_SOURCE), "some-content");
    // Should be empty as the "no-clobber" should keep
    // the previous version
    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "");
}

#[test]
fn test_cp_arg_force() {
    let (at, mut ucmd) = at_and_ucmd!();

    // create dest without write permissions
    let mut permissions = at
        .make_file(TEST_HELLO_WORLD_DEST)
        .metadata()
        .unwrap()
        .permissions();
    permissions.set_readonly(true);
    set_permissions(at.plus(TEST_HELLO_WORLD_DEST), permissions).unwrap();

    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--force")
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();

    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "Hello, World!\n");
}

/// TODO: write a better test that differentiates --remove-destination
/// from --force. Also this test currently doesn't work on
/// Windows. This test originally checked file timestamps, which
/// proved to be unreliable per target / CI platform
#[test]
#[cfg(not(windows))]
fn test_cp_arg_remove_destination() {
    let (at, mut ucmd) = at_and_ucmd!();

    // create dest without write permissions
    let mut permissions = at
        .make_file(TEST_HELLO_WORLD_DEST)
        .metadata()
        .unwrap()
        .permissions();
    permissions.set_readonly(true);
    set_permissions(at.plus(TEST_HELLO_WORLD_DEST), permissions).unwrap();

    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--remove-destination")
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();

    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "Hello, World!\n");
}

#[cfg(all(unix, not(target_os = "android")))] // Android denies hard links in the test directory.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest]
#[case::symlink_to_source(true, "source")]
#[case::symlink_to_other(true, "other")]
#[case::hardlink_to_source(false, "source")]
fn test_cp_verbose_remove_destination_link(#[case] symlink: bool, #[case] target: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source", "keep me");
    at.write("other", "leave me alone");
    if symlink {
        at.symlink_file(target, "dest");
    } else {
        at.hard_link(target, "dest");
    }

    ucmd.args(&[
        "--link",
        "--remove-destination",
        "--verbose",
        "source",
        "dest",
    ])
    .succeeds()
    .stdout_only("removed 'dest'\n'source' -> 'dest'\n");

    assert!(!at.symlink_exists("dest"));
    assert_eq!(at.metadata("source").ino(), at.metadata("dest").ino());
    assert_eq!(at.read("source"), "keep me");
    assert_eq!(at.read("dest"), "keep me");
    assert_eq!(at.read("other"), "leave me alone");
}

#[rstest]
#[case::short(&["-b"], Some("~"))]
#[case::combined_short_flags(&["-vbL"], Some("~"))]
#[case::long(&["--backup"], Some("~"))]
#[case::empty_value(&["--backup="], Some("~"))]
#[case::suffix(&["-b", "--suffix", ".bak"], Some(".bak"))]
#[case::suffix_implies_backup(&["--suffix", ".bak"], Some(".bak"))]
#[case::suffix_hyphen_value(&["-b", "--suffix", "-v"], Some("-v"))]
#[case::empty_suffix_nil(&["--backup=nil", "--suffix="], Some("~"))]
#[case::empty_suffix_long(&["--backup", "--suffix="], Some("~"))]
#[case::numbered_t(&["--backup=t"], Some(".~1~"))]
#[case::numbered(&["--backup=numbered"], Some(".~1~"))]
#[case::existing(&["--backup=existing"], Some("~"))]
#[case::nil(&["--backup=nil"], Some("~"))]
#[case::simple(&["--backup=simple"], Some("~"))]
#[case::never(&["--backup=never"], Some("~"))]
#[case::none(&["--backup=none"], None)]
#[case::off(&["--backup=off"], None)]
#[case::bare_keeps_numbered(&["--backup=numbered", "--backup"], Some(".~1~"))]
#[case::bare_keeps_none(&["--backup=none", "--backup"], None)]
fn test_cp_backup_control(#[case] args: &[&str], #[case] backup_suffix: Option<&str>) {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .args(args)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds()
        .no_stderr();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");
    match backup_suffix {
        Some(suffix) => assert_eq!(
            at.read(format!("{TEST_HOW_ARE_YOU_SOURCE}{suffix}")),
            "How are you?\n"
        ),
        None => assert!(!at.file_exists(format!("{TEST_HOW_ARE_YOU_SOURCE}~"))),
    }
}

#[rstest]
#[case::simple(&["-vb"], " (backup: 'b~')")]
#[case::numbered(&["-v", "--backup=numbered"], " (backup: 'b.~1~')")]
#[case::suffix(&["-vb", "-S", ".bak"], " (backup: 'b.bak')")]
#[case::off(&["-v", "--backup=off"], "")]
fn test_cp_verbose_backup(#[case] args: &[&str], #[case] backup: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "new");
    at.write("b", "old");

    ucmd.args(args)
        .args(&["a", "b"])
        .succeeds()
        .stdout_only(format!("'a' -> 'b'{backup}\n"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_cp_arg_backup_with_dest_a_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "source";
    let source_content = "content";
    let symlink = "symlink";
    let original = "original";
    let backup = "symlink~";

    at.write(source, source_content);
    at.write(original, "original");
    at.symlink_file(original, symlink);

    ucmd.arg("-b").arg(source).arg(symlink).succeeds();

    assert!(!at.symlink_exists(symlink));
    assert_eq!(source_content, at.read(symlink));
    assert!(at.symlink_exists(backup));
    assert_eq!(original, at.resolve_link(backup));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_cp_arg_backup_with_dest_a_symlink_to_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "source";
    let source_content = "content";
    let symlink = "symlink";
    let backup = "symlink~";

    at.write(source, source_content);
    at.symlink_file(source, symlink);

    ucmd.arg("-b").arg(source).arg(symlink).succeeds();

    assert!(!at.symlink_exists(symlink));
    assert_eq!(source_content, at.read(symlink));
    assert!(at.symlink_exists(backup));
    assert_eq!(source, at.resolve_link(backup));
}

#[test]
fn test_cp_backup_empty_version_control() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.arg("-b")
        .env("VERSION_CONTROL", "")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds()
        .no_output();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");
    assert_eq!(
        at.read(format!("{TEST_HOW_ARE_YOU_SOURCE}~")),
        "How are you?\n"
    );
}

#[test]
fn test_cp_custom_backup_suffix_via_env() {
    let (at, mut ucmd) = at_and_ucmd!();
    let suffix = "super-suffix-of-the-century";

    ucmd.arg("-b")
        .env("SIMPLE_BACKUP_SUFFIX", suffix)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds()
        .no_stderr();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");
    assert_eq!(
        at.read(format!("{TEST_HOW_ARE_YOU_SOURCE}{suffix}")),
        "How are you?\n"
    );
}

#[test]
#[cfg(unix)]
fn test_cp_backup_existing_target_is_fifo() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo(format!("{TEST_HOW_ARE_YOU_SOURCE}~"));

    ucmd.arg("--backup=simple")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .timeout(Duration::from_secs(10))
        .succeeds()
        .no_stderr();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");
    assert!(!at.is_fifo(format!("{TEST_HOW_ARE_YOU_SOURCE}~")));
    assert_eq!(
        at.read(format!("{TEST_HOW_ARE_YOU_SOURCE}~")),
        "How are you?\n"
    );
}

#[rstest]
#[case::existing("--backup=existing")]
#[case::nil("--backup=nil")]
fn test_cp_numbered_if_existing_backup(#[case] backup_arg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    let existing_backup = &format!("{TEST_HOW_ARE_YOU_SOURCE}.~1~");
    at.touch(existing_backup);

    ucmd.arg(backup_arg)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(TEST_HOW_ARE_YOU_SOURCE));
    assert!(at.file_exists(existing_backup));
    assert_eq!(
        at.read(format!("{TEST_HOW_ARE_YOU_SOURCE}.~2~")),
        "How are you?\n"
    );
}

#[test]
fn test_cp_backup_simple_protect_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = format!("{TEST_HELLO_WORLD_SOURCE}~");
    at.touch(&source);
    ucmd.arg("--backup=simple")
        .arg(&source)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .fails()
        .stderr_only(format!(
            "cp: backing up '{TEST_HELLO_WORLD_SOURCE}' might destroy source;  '{source}' not copied\n",
        ));

    assert_eq!(at.read(TEST_HELLO_WORLD_SOURCE), "Hello, World!\n");
    assert_eq!(at.read(&source), "");
}

#[rstest]
#[case::backup(&["-b"])]
#[case::remove_destination(&["-b", "--remove-destination"])]
fn test_cp_backup_into_source_directory(#[case] flags: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    let files = [("a.txt", "A2", "A1"), ("b.txt", "B2", "B1")];
    for (name, current, previous) in files {
        at.write(name, current);
        at.write(format!("{name}~"), previous);
    }

    let result = ucmd
        .args(flags)
        .args(&["a.txt", "b.txt", "."])
        .fails_with_code(1);

    for (name, current, previous) in files {
        let dest = path!(".", name);
        result.stderr_contains(format!("'{name}' and {} are the same file", dest.quote()));
        assert_eq!(at.read(name), current);
        assert_eq!(at.read(format!("{name}~")), previous);
    }
}

#[test]
// Android denies hard links on the filesystem backing the test directory, so
// the setup cannot be built there; see the mv analogue.
#[cfg(not(target_os = "android"))]
fn test_cp_backup_simple_allows_hardlink_under_another_name() {
    // `other` shares an inode with the backup path but is not named after it,
    // so the backup rename cannot clobber it. GNU copies this happily.
    let (at, mut ucmd) = at_and_ucmd!();
    let backup = &format!("{TEST_HELLO_WORLD_SOURCE}~");
    at.write(backup, "backup content");
    at.hard_link(backup, "other");

    ucmd.arg("--backup=simple")
        .arg("other")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .succeeds()
        .no_stderr();

    assert_eq!(at.read(TEST_HELLO_WORLD_SOURCE), "backup content");
}

#[rstest]
#[case::hard_link(&["--update=all", "--backup=simple"], "b")]
#[case::same_name(&["-f", "--update=all", "--backup=simple"], "a")]
// Hard links aren't recognized on Windows; Android denies creating them.
#[cfg(all(not(windows), not(target_os = "android")))]
fn test_cp_update_all_backup_keeps_same_file(#[case] args: &[&str], #[case] dest: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "content");
    at.hard_link("a", "b");

    ucmd.args(args).args(&["a", dest]).succeeds().no_output();

    assert_eq!(at.read("a"), "content");
    assert_eq!(at.read("b"), "content");
    assert_eq!(at.read(format!("{dest}~")), "content");
}

#[test]
fn test_cp_backup_simple_protect_source_regardless_of_spelling() {
    // The guard compares files, not the strings naming them.
    let (at, mut ucmd) = at_and_ucmd!();
    let source = &format!("{TEST_HELLO_WORLD_SOURCE}~");
    at.write(source, "source content");

    ucmd.arg("--backup=simple")
        .arg(format!("./{source}"))
        .arg(TEST_HELLO_WORLD_SOURCE)
        .fails()
        .stderr_contains("might destroy source");

    assert_eq!(at.read(source), "source content");
}

#[test]
fn test_cp_backup_numbered_allows_source_named_like_backup() {
    // A numbered backup never reuses an existing name, so nothing is at risk.
    let (at, mut ucmd) = at_and_ucmd!();
    let source = &format!("{TEST_HELLO_WORLD_SOURCE}~");
    at.write(source, "source content");

    ucmd.arg("--backup=numbered")
        .arg(source)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .succeeds();

    assert_eq!(at.read(source), "source content");
    assert_eq!(at.read(TEST_HELLO_WORLD_SOURCE), "source content");
}

// The VERSION_CONTROL branches are unit tested in uucore's backup_control;
// these check that cp passes the variable through.
#[test]
fn test_cp_backup_short_reads_env() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.env("VERSION_CONTROL", "numbered")
        .arg("-b")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds()
        .no_stderr();

    assert_eq!(
        at.read(format!("{TEST_HOW_ARE_YOU_SOURCE}.~1~")),
        "How are you?\n"
    );
}

const VALID_BACKUP_TYPES: &str = "Valid arguments are:
  - 'none', 'off'
  - 'simple', 'never'
  - 'existing', 'nil'
  - 'numbered', 't'";

// A rejected backup type is reported once (not "cp: cp: ..."), followed by the
// --help hint, like GNU, mv and ln.
#[test]
fn test_cp_backup_invalid_env() {
    new_ucmd!()
        .env("VERSION_CONTROL", "bogus")
        .arg("-b")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .fails_with_code(1)
        .usage_error(format!(
            "invalid argument 'bogus' for '$VERSION_CONTROL'\n{VALID_BACKUP_TYPES}"
        ));
}

#[test]
fn test_cp_backup_invalid_option() {
    new_ucmd!()
        .arg("--backup=bogus")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .fails_with_code(1)
        .usage_error(format!(
            "invalid argument 'bogus' for 'backup type'\n{VALID_BACKUP_TYPES}"
        ));
}

// "n" could be "none" or "numbered", so it must be rejected
#[test]
fn test_cp_backup_env_ambiguous() {
    new_ucmd!()
        .env("VERSION_CONTROL", "n")
        .arg("--backup")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .fails_with_code(1)
        .usage_error(format!(
            "ambiguous argument 'n' for '$VERSION_CONTROL'\n{VALID_BACKUP_TYPES}"
        ));
}

#[test]
fn test_cp_backup_no_clobber_conflicting_options() {
    new_ucmd!()
        .arg("--backup")
        .arg("--no-clobber")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .fails()
        .usage_error("options --backup and --no-clobber are mutually exclusive");
}

#[test]
fn test_cp_deref_conflicting_options() {
    new_ucmd!()
        .arg("-LP")
        .arg(TEST_COPY_TO_FOLDER)
        .arg(TEST_HELLO_WORLD_SOURCE)
        .fails();
}

#[test]
fn test_cp_deref() {
    let (at, mut ucmd) = at_and_ucmd!();

    #[cfg(not(windows))]
    let _r = fs::symlink(
        TEST_HELLO_WORLD_SOURCE,
        at.subdir.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );
    #[cfg(windows)]
    let _r = symlink_file(
        TEST_HELLO_WORLD_SOURCE,
        at.subdir.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );
    //using -L option
    ucmd.arg("-L")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE_SYMLINK)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();

    let path_to_new_symlink = at
        .subdir
        .join(TEST_COPY_TO_FOLDER)
        .join(TEST_HELLO_WORLD_SOURCE_SYMLINK);
    // unlike -P/--no-deref, we expect a file, not a link
    assert!(
        at.file_exists(
            path_to_new_symlink
                .clone()
                .into_os_string()
                .into_string()
                .unwrap()
        )
    );
    // Check the content of the destination file that was copied.
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
    let path_to_check = path_to_new_symlink.to_str().unwrap();
    assert_eq!(at.read(path_to_check), "Hello, World!\n");
}
#[test]
fn test_cp_no_deref() {
    let (at, mut ucmd) = at_and_ucmd!();

    #[cfg(not(windows))]
    let _r = fs::symlink(
        TEST_HELLO_WORLD_SOURCE,
        at.subdir.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );
    #[cfg(windows)]
    let _r = symlink_file(
        TEST_HELLO_WORLD_SOURCE,
        at.subdir.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );
    //using -P option
    ucmd.arg("-P")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_SOURCE_SYMLINK)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();

    let path_to_new_symlink = at
        .subdir
        .join(TEST_COPY_TO_FOLDER)
        .join(TEST_HELLO_WORLD_SOURCE_SYMLINK);
    assert!(
        at.is_symlink(
            path_to_new_symlink
                .clone()
                .into_os_string()
                .into_string()
                .unwrap()
        )
    );
    // Check the content of the destination file that was copied.
    assert_eq!(at.read(TEST_COPY_TO_FOLDER_FILE), "Hello, World!\n");
    let path_to_check = path_to_new_symlink.to_str().unwrap();
    assert_eq!(at.read(path_to_check), "Hello, World!\n");
}

#[test]
fn test_cp_no_deref_link_onto_link() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.copy(TEST_HELLO_WORLD_SOURCE, TEST_HELLO_WORLD_DEST);

    #[cfg(not(windows))]
    let _r = fs::symlink(
        TEST_HELLO_WORLD_SOURCE,
        at.subdir.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );
    #[cfg(windows)]
    let _r = symlink_file(
        TEST_HELLO_WORLD_SOURCE,
        at.subdir.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );

    #[cfg(not(windows))]
    let _r = fs::symlink(
        TEST_HELLO_WORLD_DEST,
        at.subdir.join(TEST_HELLO_WORLD_DEST_SYMLINK),
    );
    #[cfg(windows)]
    let _r = symlink_file(
        TEST_HELLO_WORLD_DEST,
        at.subdir.join(TEST_HELLO_WORLD_DEST_SYMLINK),
    );

    ucmd.arg("-P")
        .arg(TEST_HELLO_WORLD_SOURCE_SYMLINK)
        .arg(TEST_HELLO_WORLD_DEST_SYMLINK)
        .succeeds();

    // Ensure that the target of the destination was not modified.
    assert!(
        !at.symlink_metadata(TEST_HELLO_WORLD_DEST)
            .file_type()
            .is_symlink()
    );
    assert!(
        at.symlink_metadata(TEST_HELLO_WORLD_DEST_SYMLINK)
            .file_type()
            .is_symlink()
    );
    assert_eq!(at.read(TEST_HELLO_WORLD_DEST_SYMLINK), "Hello, World!\n");
}

#[test]
fn test_cp_strip_trailing_slashes() {
    let (at, mut ucmd) = at_and_ucmd!();

    //using --strip-trailing-slashes option
    ucmd.arg("--strip-trailing-slashes")
        .arg(format!("{TEST_HELLO_WORLD_SOURCE}/"))
        .arg(TEST_HELLO_WORLD_DEST)
        .succeeds();

    // Check the content of the destination file that was copied.
    assert_eq!(at.read(TEST_HELLO_WORLD_DEST), "Hello, World!\n");
}

#[test]
fn test_cp_parents() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.arg("--parents")
        .arg(TEST_COPY_FROM_FOLDER_FILE)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();

    assert_eq!(
        at.read(format!(
            "{TEST_COPY_TO_FOLDER}/{TEST_COPY_FROM_FOLDER_FILE}"
        )),
        "Hello, World!\n"
    );
}

#[test]
fn test_cp_parents_multiple_files() {
    let (at, mut ucmd) = at_and_ucmd!();

    ucmd.arg("--parents")
        .arg(TEST_COPY_FROM_FOLDER_FILE)
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .arg(TEST_COPY_TO_FOLDER)
        .succeeds();

    assert_eq!(
        at.read(format!(
            "{TEST_COPY_TO_FOLDER}/{TEST_COPY_FROM_FOLDER_FILE}"
        )),
        "Hello, World!\n"
    );
    assert_eq!(
        at.read(format!("{TEST_COPY_TO_FOLDER}/{TEST_HOW_ARE_YOU_SOURCE}")),
        "How are you?\n"
    );
}

#[rstest]
#[case::file(&["a/b/f", "dest"])]
#[case::dir(&["-r", "a", "dest"])]
#[case::nested_dir(&["-r", "a/b", "dest"])]
#[case::dir_onto_file(&["-r", "a", "file"])]
fn test_cp_parents_dest_not_directory(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b");
    at.touch("a/b/f");
    at.touch("file");
    ucmd.arg("--parents")
        .args(args)
        .fails_with_code(1)
        .stderr_only("cp: with --parents, the destination must be a directory\n");
    assert!(!at.dir_exists("dest"));
    assert!(at.file_exists("file"));
}

#[test]
fn test_cp_parents_empty_source_does_not_panic() {
    // Regression: --parents with an empty source path previously caused a panic
    // in aligned_ancestors due to slice indexing [1..0] (start > end).
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dest");
    ucmd.arg("--parents").arg("").arg("dest").fails().code_is(1);
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_cp_parents_with_permissions_copy_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    let dir = "dir";
    let file = "p1/p2/file";

    at.mkdir(dir);
    at.mkdir_all("p1/p2");
    at.touch(file);

    #[cfg(unix)]
    {
        let p1_mode = 0o0777;
        let p2_mode = 0o0711;
        let file_mode = 0o0702;

        at.set_mode("p1", p1_mode);
        at.set_mode("p1/p2", p2_mode);
        at.set_mode(file, file_mode);
    }

    ucmd.arg("-p")
        .arg("--parents")
        .arg(file)
        .arg(dir)
        .succeeds();

    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    {
        let p1_metadata = at.metadata("p1");
        let p2_metadata = at.metadata("p1/p2");
        let file_metadata = at.metadata(file);

        assert_metadata_eq!(p1_metadata, at.metadata("dir/p1"));
        assert_metadata_eq!(p2_metadata, at.metadata("dir/p1/p2"));
        assert_metadata_eq!(file_metadata, at.metadata("dir/p1/p2/file"));
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_cp_parents_with_permissions_copy_dir() {
    let (at, mut ucmd) = at_and_ucmd!();

    let dir1 = "dir";
    let dir2 = "p1/p2";
    let file = "p1/p2/file";

    at.mkdir(dir1);
    at.mkdir_all(dir2);
    at.touch(file);

    #[cfg(unix)]
    {
        let p1_mode = 0o0777;
        let p2_mode = 0o0711;
        let file_mode = 0o0702;

        at.set_mode("p1", p1_mode);
        at.set_mode("p1/p2", p2_mode);
        at.set_mode(file, file_mode);
    }

    ucmd.arg("-p")
        .arg("--parents")
        .arg("-r")
        .arg(dir2)
        .arg(dir1)
        .succeeds();

    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    {
        let p1_metadata = at.metadata("p1");
        let p2_metadata = at.metadata("p1/p2");
        let file_metadata = at.metadata(file);

        assert_metadata_eq!(p1_metadata, at.metadata("dir/p1"));
        assert_metadata_eq!(p2_metadata, at.metadata("dir/p1/p2"));
        assert_metadata_eq!(file_metadata, at.metadata("dir/p1/p2/file"));
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_parents_created_dirs_take_source_mode() {
    // Without -p, a directory that --parents creates gets the mode of the
    // source directory it stands for, filtered through the umask, whether
    // the operand is a file or a directory. --no-preserve=mode gives it the
    // default mode instead.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("a/b/sub");
    at.touch("a/b/f");
    at.touch("a/b/sub/f");
    at.mkdir("ro");
    at.touch("ro/f");
    at.set_mode("a", 0o777);
    at.set_mode("a/b", 0o700);
    at.set_mode("ro", 0o500);
    for dest in ["file", "dir", "default"] {
        at.mkdir(dest);
    }

    scene
        .ucmd()
        .umask(0o022)
        .args(&["--parents", "a/b/f", "ro/f", "file"])
        .succeeds();
    scene
        .ucmd()
        .umask(0o022)
        .args(&["-r", "--parents", "a/b/sub", "dir"])
        .succeeds();
    scene
        .ucmd()
        .umask(0o022)
        .args(&["--parents", "--no-preserve=mode", "a/b/f", "default"])
        .succeeds();

    for (path, mode) in [
        ("file/a", 0o755),
        ("file/a/b", 0o700),
        // Created writable for the copy, then given the source's mode.
        ("file/ro", 0o500),
        ("dir/a", 0o755),
        ("dir/a/b", 0o700),
        ("default/a", 0o755),
        ("default/a/b", 0o755),
    ] {
        assert_eq!(
            at.metadata(path).permissions().mode() & 0o7777,
            mode,
            "{path}"
        );
    }
    assert!(at.file_exists("file/ro/f"));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_parents_existing_dirs() {
    // Directories already in the destination keep their attributes when
    // --parents has nothing to create. Once it creates one, -a/-p refreshes
    // the whole path from the source, existing directories included, while a
    // copy that does not preserve the mode still leaves them alone.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("a/b/sub");
    at.mkdir("a/sub");
    at.touch("a/f");
    at.touch("a/b/f");
    at.touch("a/sub/f");
    at.set_mode("a", 0o777);
    at.set_mode("a/b", 0o750);
    for dest in ["none_file", "none_dir", "new_file", "new_dir", "new_plain"] {
        at.mkdir_all(format!("{dest}/a"));
        at.set_mode(format!("{dest}/a"), 0o700);
    }

    for args in [
        &["-a", "--parents", "a/f", "none_file"][..],
        &["-a", "-r", "--parents", "a/sub", "none_dir"],
        &["-a", "--parents", "a/b/f", "new_file"],
        &["-a", "-r", "--parents", "a/b/sub", "new_dir"],
        &["--parents", "a/b/f", "new_plain"],
    ] {
        scene.ucmd().umask(0o022).args(args).succeeds();
    }

    for (path, mode) in [
        ("none_file/a", 0o700),
        ("none_dir/a", 0o700),
        ("new_file/a", 0o777),
        ("new_file/a/b", 0o750),
        ("new_dir/a", 0o777),
        ("new_dir/a/b", 0o750),
        ("new_plain/a", 0o700),
        ("new_plain/a/b", 0o750),
    ] {
        assert_eq!(
            at.metadata(path).permissions().mode() & 0o7777,
            mode,
            "{path}"
        );
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_parents_dirs_take_source_mode_when_copy_fails() {
    // The --parents directories still get the source's mode when the copy
    // stops part-way, and when a directory above the working directory is
    // not searchable, so the source ancestors have no realpath.
    if rustix::process::geteuid().is_root() {
        return; // root ignores the permissions this relies on
    }
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("p/w/a/b/sub");
    at.mkdir("p/w/file");
    at.mkdir("p/w/dir");
    at.touch("p/w/a/b/f");
    at.touch("p/w/a/b/sub/secret");
    at.set_mode("p/w/a/b/sub/secret", 0);
    at.set_mode("p/w/a", 0o750);
    at.set_mode("p/w/a/b", 0o705);

    // -d makes the unreadable file fatal, so the copy stops early.
    scene
        .ucmd()
        .current_dir(at.plus("p/w"))
        .umask(0o022)
        .args(&["-r", "-d", "--parents", "a/b/sub", "dir"])
        .fails();
    scene
        .cmd("sh")
        .current_dir(at.plus("p/w"))
        .umask(0o022)
        .env("PATH", std::env::var_os("PATH").unwrap())
        .args(&[
            "-c",
            "chmod 0 .. && \"$0\" cp --parents a/b/f file; s=$?; chmod 755 ..; exit $s",
        ])
        .arg(&scene.bin_path)
        .succeeds();

    for (path, mode) in [
        ("p/w/dir/a", 0o750),
        ("p/w/dir/a/b", 0o705),
        ("p/w/file/a", 0o750),
        ("p/w/file/a/b", 0o705),
    ] {
        assert_eq!(
            at.metadata(path).permissions().mode() & 0o7777,
            mode,
            "{path}"
        );
    }
    assert!(at.file_exists("p/w/file/a/b/f"));
}

#[test]
fn test_cp_parents_failed_source_creates_nothing() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.mkdir("d");
    ucmd.args(&["--parents", "f/g", "missing/x", "d"]).fails();
    assert!(!at.dir_exists("d/f"));
    assert!(!at.dir_exists("d/missing"));
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_writable_special_file_permissions() {
    new_ucmd!().arg("/dev/null").arg("/dev/zero").succeeds();
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_issue_1665() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("/dev/null").arg("foo").succeeds();
    assert!(at.file_exists("foo"));
    assert_eq!(at.read("foo"), "");
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_cp_preserve_no_args() {
    let (at, mut ucmd) = at_and_ucmd!();
    let src_file = "a";
    let dst_file = "b";

    // Prepare the source file
    at.touch(src_file);
    #[cfg(unix)]
    at.set_mode(src_file, 0o0500);

    // Copy
    ucmd.arg(src_file)
        .arg(dst_file)
        .arg("--preserve")
        .succeeds();

    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    {
        // Assert that the mode, ownership, and timestamps are preserved
        // NOTICE: the ownership is not modified on the src file, because that requires root permissions
        let metadata_src = at.metadata(src_file);
        let metadata_dst = at.metadata(dst_file);
        assert_metadata_eq!(metadata_src, metadata_dst);
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(target_os = "openbsd"))]
fn test_cp_preserve_no_args_before_opts() {
    let (at, mut ucmd) = at_and_ucmd!();
    let src_file = "a";
    let dst_file = "b";

    // Prepare the source file
    at.touch(src_file);
    #[cfg(unix)]
    at.set_mode(src_file, 0o0500);

    // Copy
    ucmd.arg("--preserve")
        .arg(src_file)
        .arg(dst_file)
        .succeeds();

    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    {
        // Assert that the mode, ownership, and timestamps are preserved
        // NOTICE: the ownership is not modified on the src file, because that requires root permissions
        let metadata_src = at.metadata(src_file);
        let metadata_dst = at.metadata(dst_file);
        assert_metadata_eq!(metadata_src, metadata_dst);
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_cp_preserve_all() {
    for argument in ["--preserve=all", "--preserve=al"] {
        let (at, mut ucmd) = at_and_ucmd!();
        let src_file = "a";
        let dst_file = "b";

        // Prepare the source file
        at.touch(src_file);
        #[cfg(unix)]
        at.set_mode(src_file, 0o0500);

        // TODO: create a destination that does not allow copying of xattr and context
        // Copy
        ucmd.arg(src_file).arg(dst_file).arg(argument).succeeds();

        #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
        {
            // Assert that the mode, ownership, and timestamps are preserved
            // NOTICE: the ownership is not modified on the src file, because that requires root permissions
            let metadata_src = at.metadata(src_file);
            let metadata_dst = at.metadata(dst_file);
            assert_metadata_eq!(metadata_src, metadata_dst);
        }
    }
}

// GNU `cp -p` preserves mode, ownership, and timestamps but NOT xattrs.
// xattr preservation requires explicit `--preserve=xattr` or `-a`. See #9704.
#[test]
#[cfg(all(
    unix,
    not(any(target_vendor = "apple", target_os = "android", target_os = "openbsd"))
))]
fn test_cp_p_does_not_preserve_xattr_by_default() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("src");

    let xattr_key = "user.test_preserve_p";
    let setfattr = Command::new("setfattr")
        .args(["-n", xattr_key, "-v", "v", &at.plus_as_string("src")])
        .status();
    match setfattr {
        Ok(s) if s.success() => {}
        _ => {
            println!("test skipped: setfattr not available / filesystem rejects xattrs");
            return;
        }
    }

    scene
        .ucmd()
        .args(&["-p", &at.plus_as_string("src"), &at.plus_as_string("dst")])
        .succeeds();

    let out = Command::new("getfattr")
        .args(["--only-values", "-n", xattr_key, &at.plus_as_string("dst")])
        .output()
        .expect("getfattr failed");
    assert!(
        !out.status.success(),
        "cp -p should not preserve xattrs by default, but '{xattr_key}' was copied"
    );
}

#[test]
#[cfg(all(unix, not(any(target_os = "android", target_os = "openbsd"))))]
fn test_cp_preserve_xattr() {
    let (at, mut ucmd) = at_and_ucmd!();
    let src_file = "a";
    let dst_file = "b";

    // Prepare the source file, with an old mtime rather than a sleep, so the
    // copy cannot land in the same second on a slow or busy runner.
    at.make_file(src_file)
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    #[cfg(unix)]
    at.set_mode(src_file, 0o0500);

    // TODO: create a destination that does not allow copying of xattr and context
    // Copy
    ucmd.arg(src_file)
        .arg(dst_file)
        .arg("--preserve=xattr")
        .succeeds();

    // FIXME: macos copy keeps the original mtime
    #[cfg(not(any(target_vendor = "apple", target_os = "freebsd")))]
    {
        // Assert that the mode, ownership, and timestamps are *NOT* preserved
        // NOTICE: the ownership is not modified on the src file, because that requires root permissions
        let metadata_src = at.metadata(src_file);
        let metadata_dst = at.metadata(dst_file);
        assert_ne!(metadata_src.mtime(), metadata_dst.mtime());
        // TODO: verify access time as well. It shouldn't change, however, it does change in this test.
    }
}

#[test]
#[cfg(all(
    not(feature = "selinux"),
    any(target_os = "linux", target_os = "android")
))]
fn test_cp_preserve_all_context_fails_on_non_selinux() {
    new_ucmd!()
        .arg(TEST_COPY_FROM_FOLDER_FILE)
        .arg(TEST_HELLO_WORLD_DEST)
        .arg("--preserve=all,context")
        .fails();
}

#[test]
fn test_cp_preserve_link_parses() {
    // TODO: Also check whether --preserve=link did the right thing!
    for argument in [
        "--preserve=links",
        "--preserve=link",
        "--preserve=li",
        "--preserve=l",
    ] {
        new_ucmd!()
            .arg(argument)
            .arg(TEST_COPY_FROM_FOLDER_FILE)
            .arg(TEST_HELLO_WORLD_DEST)
            .succeeds()
            .no_output();
    }
}

#[test]
fn test_cp_preserve_invalid_rejected() {
    new_ucmd!()
        .arg("--preserve=invalid-value")
        .arg(TEST_COPY_FROM_FOLDER_FILE)
        .arg(TEST_HELLO_WORLD_DEST)
        .fails_with_code(1)
        .no_stdout();
}

#[test]
#[cfg(target_os = "android")]
#[ignore = "disabled until fixed"] // FIXME: the test looks to .succeed on android
fn test_cp_preserve_xattr_fails_on_android() {
    // Because of the SELinux extended attributes used on Android, trying to copy extended
    // attributes has to fail in this case, since we specify `--preserve=xattr` and this puts it
    // into the required attributes
    new_ucmd!()
        .arg(TEST_COPY_FROM_FOLDER_FILE)
        .arg(TEST_HELLO_WORLD_DEST)
        .arg("--preserve=xattr")
        .fails();
}

#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_1() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.hard_link("a", "b");
    at.mkdir("c");

    ucmd.arg("-d").arg("a").arg("b").arg("c").succeeds();

    assert!(at.dir_exists("c"));
    assert!(at.plus("c").join("a").exists());
    assert!(at.plus("c").join("b").exists());

    #[cfg(unix)]
    {
        let metadata_a = std::fs::metadata(at.subdir.join("c").join("a")).unwrap();
        let metadata_b = std::fs::metadata(at.subdir.join("c").join("b")).unwrap();

        assert_eq!(metadata_a.ino(), metadata_b.ino());
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_2() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.symlink_file("a", "b");
    at.mkdir("c");

    ucmd.arg("--preserve=links")
        .arg("-R")
        .arg("-H")
        .arg("a")
        .arg("b")
        .arg("c")
        .succeeds();

    assert!(at.dir_exists("c"));
    assert!(at.plus("c").join("a").exists());
    assert!(at.plus("c").join("b").exists());

    #[cfg(unix)]
    {
        let metadata_a = std::fs::metadata(at.subdir.join("c").join("a")).unwrap();
        let metadata_b = std::fs::metadata(at.subdir.join("c").join("b")).unwrap();

        assert_eq!(metadata_a.ino(), metadata_b.ino());
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_3() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");
    at.touch("d/a");
    at.symlink_file("d/a", "d/b");

    ucmd.arg("--preserve=links")
        .arg("-R")
        .arg("-L")
        .arg("d")
        .arg("c")
        .succeeds();

    assert!(at.dir_exists("c"));
    assert!(at.plus("c").join("a").exists());
    assert!(at.plus("c").join("b").exists());

    #[cfg(unix)]
    {
        let metadata_a = std::fs::metadata(at.subdir.join("c").join("a")).unwrap();
        let metadata_b = std::fs::metadata(at.subdir.join("c").join("b")).unwrap();

        assert_eq!(metadata_a.ino(), metadata_b.ino());
    }
}

#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_4() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");
    at.touch("d/a");
    at.hard_link("d/a", "d/b");

    ucmd.arg("--preserve=links")
        .arg("-R")
        .arg("-L")
        .arg("d")
        .arg("c")
        .succeeds();

    assert!(at.dir_exists("c"));
    assert!(at.plus("c").join("a").exists());
    assert!(at.plus("c").join("b").exists());

    #[cfg(unix)]
    {
        let metadata_a = std::fs::metadata(at.subdir.join("c").join("a")).unwrap();
        let metadata_b = std::fs::metadata(at.subdir.join("c").join("b")).unwrap();

        assert_eq!(metadata_a.ino(), metadata_b.ino());
    }
}

#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_5() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("d");
    at.touch("d/a");
    at.hard_link("d/a", "d/b");

    ucmd.arg("-dR")
        .arg("--no-preserve=links")
        .arg("d")
        .arg("c")
        .succeeds();

    assert!(at.dir_exists("c"));
    assert!(at.plus("c").join("a").exists());
    assert!(at.plus("c").join("b").exists());

    #[cfg(unix)]
    {
        let metadata_a = std::fs::metadata(at.subdir.join("c").join("a")).unwrap();
        let metadata_b = std::fs::metadata(at.subdir.join("c").join("b")).unwrap();

        assert_ne!(metadata_a.ino(), metadata_b.ino());
    }
}

#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_6() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.hard_link("a", "b");
    at.mkdir("c");

    ucmd.arg("-d").arg("a").arg("b").arg("c").succeeds();

    assert!(at.dir_exists("c"));
    assert!(at.plus("c").join("a").exists());
    assert!(at.plus("c").join("b").exists());

    #[cfg(unix)]
    {
        let metadata_a = std::fs::metadata(at.subdir.join("c").join("a")).unwrap();
        let metadata_b = std::fs::metadata(at.subdir.join("c").join("b")).unwrap();

        assert_eq!(metadata_a.ino(), metadata_b.ino());
    }
}

#[test]
// android platform will causing stderr = cp: Permission denied (os error 13)
#[cfg(not(target_os = "android"))]
fn test_cp_preserve_links_case_7() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("src");
    at.touch("src/f");
    at.hard_link("src/f", "src/g");

    at.mkdir("dest");
    at.touch("dest/g");

    ucmd.arg("-n")
        .arg("--preserve=links")
        .arg("--debug")
        .arg("src/f")
        .arg("src/g")
        .arg("dest")
        .succeeds()
        .stdout_contains("skipped");

    assert!(at.dir_exists("dest"));
    assert!(at.plus("dest").join("f").exists());
    assert!(at.plus("dest").join("g").exists());
}

#[test]
#[cfg(unix)]
fn test_cp_no_preserve_mode() {
    use uucore::fs as uufs;
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.set_mode("a", 0o731);

    ucmd.arg("-a")
        .arg("--no-preserve=mode")
        .arg("a")
        .arg("b")
        .umask(0o077)
        .succeeds();

    assert!(at.file_exists("b"));

    let metadata_b = std::fs::metadata(at.subdir.join("b")).unwrap();
    let permission_b = uufs::display_permissions(&metadata_b, false);
    assert_eq!(permission_b, "rw-------".to_string());
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
// For now, disable the test on Windows. Symlinks aren't well support on Windows.
// It works on Unix for now and it works locally when run from a powershell
#[cfg(not(windows))]
fn test_cp_deref_folder_to_folder() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let path_to_new_symlink = at.plus(TEST_COPY_FROM_FOLDER);

    at.symlink_file(
        path_to_new_symlink.join(TEST_HELLO_WORLD_SOURCE),
        path_to_new_symlink.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );

    //using -P -R option
    scene
        .ucmd()
        .arg("-L")
        .arg("-R")
        .arg("-v")
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_COPY_TO_FOLDER_NEW)
        .succeeds();

    #[cfg(not(windows))]
    {
        let scene2 = TestScenario::new("ls");
        let result = scene2.cmd("ls").arg("-al").arg(path_to_new_symlink).run();
        println!("ls source {}", result.stdout_str());

        let path_to_new_symlink = at.subdir.join(TEST_COPY_TO_FOLDER_NEW);

        let result = scene2.cmd("ls").arg("-al").arg(path_to_new_symlink).run();
        println!("ls dest {}", result.stdout_str());
    }

    #[cfg(windows)]
    {
        // No action as this test is disabled but kept in case we want to
        // try to make it work in the future.
        let a = Command::new("cmd").args(&["/C", "dir"]).output();
        println!("output {a:#?}");

        let a = Command::new("cmd")
            .args(&["/C", "dir", &at.as_string()])
            .output();
        println!("output {a:#?}");

        let a = Command::new("cmd")
            .args(&["/C", "dir", path_to_new_symlink.to_str().unwrap()])
            .output();
        println!("output {a:#?}");

        let path_to_new_symlink = at.subdir.join(TEST_COPY_FROM_FOLDER);

        let a = Command::new("cmd")
            .args(&["/C", "dir", path_to_new_symlink.to_str().unwrap()])
            .output();
        println!("output {a:#?}");

        let path_to_new_symlink = at.subdir.join(TEST_COPY_TO_FOLDER_NEW);

        let a = Command::new("cmd")
            .args(&["/C", "dir", path_to_new_symlink.to_str().unwrap()])
            .output();
        println!("output {a:#?}");
    }

    let path_to_new_symlink = at
        .subdir
        .join(TEST_COPY_TO_FOLDER_NEW)
        .join(TEST_HELLO_WORLD_SOURCE_SYMLINK);
    assert!(
        at.file_exists(
            path_to_new_symlink
                .clone()
                .into_os_string()
                .into_string()
                .unwrap()
        )
    );

    let path_to_new = at.subdir.join(TEST_COPY_TO_FOLDER_NEW_FILE);

    // Check the content of the destination file that was copied.
    let path_to_check = path_to_new.to_str().unwrap();
    assert_eq!(at.read(path_to_check), "Hello, World!\n");

    // Check the content of the symlink
    let path_to_check = path_to_new_symlink.to_str().unwrap();
    assert_eq!(at.read(path_to_check), "Hello, World!\n");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
// For now, disable the test on Windows. Symlinks aren't well support on Windows.
// It works on Unix for now and it works locally when run from a powershell
#[cfg(not(windows))]
fn test_cp_no_deref_folder_to_folder() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let path_to_new_symlink = at.plus(TEST_COPY_FROM_FOLDER);

    at.symlink_file(
        path_to_new_symlink.join(TEST_HELLO_WORLD_SOURCE),
        path_to_new_symlink.join(TEST_HELLO_WORLD_SOURCE_SYMLINK),
    );

    //using -P -R option
    scene
        .ucmd()
        .arg("-P")
        .arg("-R")
        .arg("-v")
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_COPY_TO_FOLDER_NEW)
        .succeeds();

    #[cfg(not(windows))]
    {
        let scene2 = TestScenario::new("ls");
        let result = scene2.cmd("ls").arg("-al").arg(path_to_new_symlink).run();
        println!("ls source {}", result.stdout_str());

        let path_to_new_symlink = at.subdir.join(TEST_COPY_TO_FOLDER_NEW);

        let result = scene2.cmd("ls").arg("-al").arg(path_to_new_symlink).run();
        println!("ls dest {}", result.stdout_str());
    }

    #[cfg(windows)]
    {
        // No action as this test is disabled but kept in case we want to
        // try to make it work in the future.
        let a = Command::new("cmd").args(&["/C", "dir"]).output();
        println!("output {a:#?}");

        let a = Command::new("cmd")
            .args(&["/C", "dir", &at.as_string()])
            .output();
        println!("output {a:#?}");

        let a = Command::new("cmd")
            .args(&["/C", "dir", path_to_new_symlink.to_str().unwrap()])
            .output();
        println!("output {a:#?}");

        let path_to_new_symlink = at.subdir.join(TEST_COPY_FROM_FOLDER);

        let a = Command::new("cmd")
            .args(&["/C", "dir", path_to_new_symlink.to_str().unwrap()])
            .output();
        println!("output {a:#?}");

        let path_to_new_symlink = at.subdir.join(TEST_COPY_TO_FOLDER_NEW);

        let a = Command::new("cmd")
            .args(&["/C", "dir", path_to_new_symlink.to_str().unwrap()])
            .output();
        println!("output {a:#?}");
    }

    let path_to_new_symlink = at
        .subdir
        .join(TEST_COPY_TO_FOLDER_NEW)
        .join(TEST_HELLO_WORLD_SOURCE_SYMLINK);
    assert!(
        at.is_symlink(
            path_to_new_symlink
                .clone()
                .into_os_string()
                .into_string()
                .unwrap()
        )
    );

    let path_to_new = at.subdir.join(TEST_COPY_TO_FOLDER_NEW_FILE);

    // Check the content of the destination file that was copied.
    let path_to_check = path_to_new.to_str().unwrap();
    assert_eq!(at.read(path_to_check), "Hello, World!\n");

    // Check the content of the symlink
    let path_to_check = path_to_new_symlink.to_str().unwrap();
    assert_eq!(at.read(path_to_check), "Hello, World!\n");
}

#[uutests::wasi_ignore(AclXattrPreservationFails)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_archive() {
    let (at, mut ucmd) = at_and_ucmd!();
    let previous = std::time::SystemTime::now() - Duration::from_secs(3600);
    // set the file creation/modification an hour ago
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus(TEST_HELLO_WORLD_SOURCE))
        .unwrap();
    file.set_times(
        std_fs::FileTimes::new()
            .set_accessed(previous)
            .set_modified(previous),
    )
    .unwrap();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--archive")
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");

    let metadata = std_fs::metadata(at.subdir.join(TEST_HELLO_WORLD_SOURCE)).unwrap();
    let creation = metadata.modified().unwrap();

    let metadata2 = std_fs::metadata(at.subdir.join(TEST_HOW_ARE_YOU_SOURCE)).unwrap();
    let creation2 = metadata2.modified().unwrap();

    let scene2 = TestScenario::new("ls");
    let result = scene2.cmd("ls").arg("-al").arg(at.subdir).succeeds();

    println!("ls dest {}", result.stdout_str());
    assert_eq!(creation, creation2);
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_cp_archive_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();

    // creates
    // dir/1
    // dir/1.link => dir/1
    // dir/2
    // dir/2.link => dir/2

    let file_1 = at.subdir.join(TEST_COPY_TO_FOLDER).join("1");
    let file_1_link = at.subdir.join(TEST_COPY_TO_FOLDER).join("1.link");
    let file_2 = at.subdir.join(TEST_COPY_TO_FOLDER).join("2");
    let file_2_link = at.subdir.join(TEST_COPY_TO_FOLDER).join("2.link");

    at.touch(file_1);
    at.touch(file_2);

    at.symlink_file("1", &file_1_link);
    at.symlink_file("2", &file_2_link);

    ucmd.arg("--archive")
        .arg(TEST_COPY_TO_FOLDER)
        .arg(TEST_COPY_TO_FOLDER_NEW)
        .succeeds();

    let scene2 = TestScenario::new("ls");
    let result = scene2
        .cmd("ls")
        .arg("-al")
        .arg(at.subdir.join(TEST_COPY_TO_FOLDER))
        .run();

    println!("ls dest {}", result.stdout_str());

    let result = scene2
        .cmd("ls")
        .arg("-al")
        .arg(at.subdir.join(TEST_COPY_TO_FOLDER_NEW))
        .run();

    println!("ls dest {}", result.stdout_str());
    assert!(at.file_exists(at.subdir.join(TEST_COPY_TO_FOLDER_NEW).join("1")));
    assert!(at.file_exists(at.subdir.join(TEST_COPY_TO_FOLDER_NEW).join("2")));

    assert!(at.is_symlink(at.subdir.join(TEST_COPY_TO_FOLDER_NEW).join("1.link")));
    assert!(at.is_symlink(at.subdir.join(TEST_COPY_TO_FOLDER_NEW).join("2.link")));
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android", wasi_runner))]
fn test_cp_preserve_timestamps() {
    let (at, mut ucmd) = at_and_ucmd!();
    let previous = std::time::SystemTime::now() - Duration::from_secs(3600);
    // set the file creation/modification an hour ago
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus(TEST_HELLO_WORLD_SOURCE))
        .unwrap();
    file.set_times(
        std::fs::FileTimes::new()
            .set_accessed(previous)
            .set_modified(previous),
    )
    .unwrap();

    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--preserve=timestamps")
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");

    let src_mtime = std::fs::metadata(at.subdir.join(TEST_HELLO_WORLD_SOURCE))
        .unwrap()
        .modified()
        .unwrap();
    let dst_mtime = std::fs::metadata(at.subdir.join(TEST_HOW_ARE_YOU_SOURCE))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(src_mtime, dst_mtime);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_cp_no_preserve_timestamps() {
    let (at, mut ucmd) = at_and_ucmd!();
    let previous = std::time::SystemTime::now() - Duration::from_secs(3600);
    // set the file creation/modification an hour ago
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus(TEST_HELLO_WORLD_SOURCE))
        .unwrap();
    file.set_times(
        std_fs::FileTimes::new()
            .set_accessed(previous)
            .set_modified(previous),
    )
    .unwrap();
    sleep(Duration::from_millis(100));

    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .arg("--no-preserve=timestamps")
        .arg(TEST_HOW_ARE_YOU_SOURCE)
        .succeeds();

    assert_eq!(at.read(TEST_HOW_ARE_YOU_SOURCE), "Hello, World!\n");

    let metadata = std_fs::metadata(at.subdir.join(TEST_HELLO_WORLD_SOURCE)).unwrap();
    let creation = metadata.modified().unwrap();

    let metadata2 = std_fs::metadata(at.subdir.join(TEST_HOW_ARE_YOU_SOURCE)).unwrap();
    let creation2 = metadata2.modified().unwrap();

    let scene2 = TestScenario::new("ls");
    let result = scene2.cmd("ls").arg("-al").arg(at.subdir).run();

    println!("ls dest {}", result.stdout_str());
    println!("creation {creation:?} / {creation2:?}");

    assert_ne!(creation, creation2);
    let res = creation
        .elapsed()
        .unwrap()
        .checked_sub(creation2.elapsed().unwrap())
        .unwrap();
    // Some margins with time check
    assert!(res.as_secs() > 3595);
    assert!(res.as_secs() < 3605);
}

// WASI has no chmod syscall at all, so `fs::set_permissions` always fails
// with ENOSYS there. A plain recursive copy tries to match a freshly
// created destination directory's mode to the source's as a best-effort
// (not explicitly requested) preservation; `cp` must treat ENOSYS the same
// as EOPNOTSUPP and skip it silently instead of erroring out. See
// `is_enotsup_error` in src/uu/cp/src/cp.rs.
#[test]
#[cfg(wasi_runner)]
fn test_cp_preserve_mode_optional_wasi() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("src");
    at.touch("src/file");

    ucmd.args(&["-r", "src", "dst"]).succeeds().no_stderr();

    assert!(at.dir_exists("dst"));
    assert!(at.file_exists("dst/file"));
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_cp_target_file_dev_null() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "/dev/null";
    let file2 = "test_cp_target_file_file_i2";

    at.touch(file2);
    ucmd.arg(file1).arg(file2).succeeds().no_stderr();

    assert!(at.file_exists(file2));
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
fn test_cp_one_file_system() {
    use uutests::util::AtPath;
    use walkdir::WalkDir;

    let mut scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Test must be run as root (or with `sudo -E`)
    if scene.cmd("whoami").run().stdout_str() != "root\n" {
        return;
    }

    let at_src = AtPath::new(&at.plus(TEST_MOUNT_COPY_FROM_FOLDER));
    let at_dst = AtPath::new(&at.plus(TEST_COPY_TO_FOLDER_NEW));

    // Prepare the mount
    at_src.mkdir(TEST_MOUNT_MOUNTPOINT);
    let mountpoint_path = &at_src.plus(TEST_MOUNT_MOUNTPOINT);

    scene
        .mount_temp_fs(mountpoint_path)
        .expect("mounting tmpfs failed");

    at_src.touch(TEST_MOUNT_OTHER_FILESYSTEM_FILE);

    // Begin testing -x flag
    scene
        .ucmd()
        .arg("-rx")
        .arg(TEST_MOUNT_COPY_FROM_FOLDER)
        .arg(TEST_COPY_TO_FOLDER_NEW)
        .succeeds();

    // Ditch the mount before the asserts
    scene.umount_temp_fs();

    assert!(!at_dst.file_exists(TEST_MOUNT_OTHER_FILESYSTEM_FILE));
    // Check if the other files were copied from the source folder hierarchy
    for entry in WalkDir::new(at_src.as_string()) {
        let entry = entry.unwrap();
        let relative_src = entry
            .path()
            .strip_prefix(at_src.as_string())
            .unwrap()
            .to_str()
            .unwrap();

        let ft = entry.file_type();
        match (ft.is_dir(), ft.is_file(), ft.is_symlink()) {
            (true, _, _) => assert!(at_dst.dir_exists(relative_src)),
            (_, true, _) => assert!(at_dst.file_exists(relative_src)),
            (_, _, _) => panic!(),
        }
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_cp_reflink_always() {
    let (at, mut ucmd) = at_and_ucmd!();
    let result = ucmd
        .arg("--reflink=always")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_EXISTING_FILE)
        .run();

    if result.succeeded() {
        // Check the content of the destination file
        assert_eq!(at.read(TEST_EXISTING_FILE), "Hello, World!\n");
    } else {
        // Older Linux versions do not support cloning.
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_cp_reflink_auto() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("--reflink=auto")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_EXISTING_FILE)
        .succeeds();

    // Check the content of the destination file
    assert_eq!(at.read(TEST_EXISTING_FILE), "Hello, World!\n");
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_cp_reflink_none() {
    let (at, mut ucmd) = at_and_ucmd!();
    let result = ucmd
        .arg("--reflink")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_EXISTING_FILE)
        .run();

    if result.succeeded() {
        // Check the content of the destination file
        assert_eq!(at.read(TEST_EXISTING_FILE), "Hello, World!\n");
    } else {
        // Older Linux versions do not support cloning.
    }
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_cp_reflink_never() {
    for argument in ["--reflink=never", "--reflink=neve", "--reflink=n"] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.arg(argument)
            .arg(TEST_HELLO_WORLD_SOURCE)
            .arg(TEST_EXISTING_FILE)
            .succeeds();

        // Check the content of the destination file
        assert_eq!(at.read(TEST_EXISTING_FILE), "Hello, World!\n");
        // TODO: make Btrfs image without sudo dynamically to support GitHub runner
        #[cfg(target_os = "linux")]
        let might_reflink = std::process::Command::new("filefrag")
            .arg("-v")
            .arg(TEST_EXISTING_FILE)
            .output()
            .map(|o| o.stdout.windows(6).any(|w| w == b"shared"))
            .unwrap();
        #[cfg(target_os = "linux")]
        assert!(!might_reflink, "--reflink=never did not work");
    }
}

// Regression test for #14052: on macOS, `cp` used to call clonefile(2) unconditionally, so
// `--reflink=never` still cloned — and clonefile copies the source's metadata, including mtime.
// A real (non-clone) copy stamps the destination with its own mtime, so after `--reflink=never`
// the destination must NOT inherit the source's (old) mtime.
#[test]
#[cfg(target_vendor = "apple")]
fn test_cp_reflink_never_does_not_clonefile() {
    use filetime::FileTime; // todo: replace with std
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("src", "reflink never contents");
    // Stamp the source with a mtime well in the past; a clonefile would copy it verbatim.
    let past = FileTime::from_unix_time(1_000_000_000, 0); // 2001-09-09
    filetime::set_file_times(at.plus("src"), past, past).unwrap();

    ucmd.arg("--reflink=never").arg("src").arg("dst").succeeds();

    assert_eq!(at.read("dst"), "reflink never contents");
    let src_mtime = FileTime::from_last_modification_time(&at.metadata("src"));
    let dst_mtime = FileTime::from_last_modification_time(&at.metadata("dst"));
    assert_ne!(
        dst_mtime, src_mtime,
        "--reflink=never must copy (not clonefile), so dst must not inherit the source's mtime"
    );
}

#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn test_cp_reflink_bad() {
    let (_, mut ucmd) = at_and_ucmd!();
    let _result = ucmd
        .arg("--reflink=bad")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_EXISTING_FILE)
        .fails()
        .stderr_contains("error: invalid value 'bad' for '--reflink[=<WHEN>]'");
}

#[test]
fn test_cp_conflicting_update() {
    new_ucmd!()
        .arg("-b")
        .arg("--update=none")
        .arg("a")
        .arg("b")
        .fails()
        .stderr_contains("--backup is mutually exclusive with -n or --update=none-fail");
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn test_cp_reflink_insufficient_permission() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.make_file("unreadable")
        .set_permissions(PermissionsExt::from_mode(0o000))
        .unwrap();

    ucmd.arg("-r")
        .arg("--reflink=auto")
        .arg("unreadable")
        .arg(TEST_EXISTING_FILE)
        .fails()
        .stderr_only("cp: 'unreadable' -> 'existing_file.txt': Permission denied\n");
}

#[cfg(target_os = "linux")]
#[test]
fn test_closes_file_descriptors() {
    use rlimit::Resource;

    let pid = std::process::id();
    let fd_path = format!("/proc/{pid}/fd");

    // The test suite runs in parallel, we have pipe, sockets
    // opened by other tests.
    // So, we take in account the various fd to increase the limit
    let number_file_already_opened: u64 = std::fs::read_dir(fd_path)
        .unwrap()
        .count()
        .try_into()
        .unwrap();
    let limit_fd: u64 = number_file_already_opened + 9;

    new_ucmd!()
        .arg("-r")
        .arg("--reflink=auto")
        .arg("dir_with_10_files/")
        .arg("dir_with_10_files_new/")
        .limit(Resource::NOFILE, limit_fd, limit_fd)
        .succeeds();
}

// When writing one file fails part-way, the rest of its data must not end up
// in the files copied after it.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
#[test]
fn test_cp_failed_write_does_not_spill_into_next_file() {
    use rlimit::Resource;

    const CAP: u64 = 100 * 1024;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write_bytes("big", &vec![b'x'; 3 * CAP as usize]);
    at.write("small", "small file\n");
    at.write("small2", "another small file\n");
    at.mkdir("out");
    ucmd.args(&["--reflink=never", "big", "small", "small2", "out"])
        .limit(Resource::FSIZE, CAP, CAP)
        .ignore_sigxfsz()
        .fails()
        .stderr_contains("'big'");

    assert_eq!(at.metadata("out/big").len(), CAP);
    assert_eq!(at.read("out/small"), "small file\n");
    assert_eq!(at.read("out/small2"), "another small file\n");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
#[test]
fn test_cp_sparse_never_empty() {
    const BUFFER_SIZE: usize = 4096 * 4;
    let (at, mut ucmd) = at_and_ucmd!();

    let buf: [u8; BUFFER_SIZE] = [0; BUFFER_SIZE];

    at.make_file("src_file1");
    at.write_bytes("src_file1", &buf);

    ucmd.args(&["--sparse=never", "src_file1", "dst_file_non_sparse"])
        .succeeds();
    assert_eq!(at.read_bytes("dst_file_non_sparse"), buf);
    assert_eq!(
        at.metadata("dst_file_non_sparse").blocks() * 512,
        buf.len() as u64
    );
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
#[test]
fn test_cp_sparse_always_empty() {
    const BUFFER_SIZE: usize = 4096 * 4;
    for argument in ["--sparse=always", "--sparse=alway", "--sparse=al"] {
        let (at, mut ucmd) = at_and_ucmd!();

        let buf: [u8; BUFFER_SIZE] = [0; BUFFER_SIZE];

        at.make_file("src_file1");
        at.write_bytes("src_file1", &buf);

        ucmd.args(&[argument, "src_file1", "dst_file_sparse"])
            .succeeds();

        assert_eq!(at.read_bytes("dst_file_sparse"), buf);
        assert_eq!(at.metadata("dst_file_sparse").blocks(), 0);
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
#[test]
fn test_cp_sparse_always_non_empty() {
    const BUFFER_SIZE: usize = 4096 * 16 + 3;
    let (at, mut ucmd) = at_and_ucmd!();

    let mut buf = vec![0; BUFFER_SIZE].into_boxed_slice();
    let blocks_to_touch = [buf.len() / 3, 2 * (buf.len() / 3)];

    for i in blocks_to_touch {
        buf[i] = b'x';
    }

    at.make_file("src_file1");
    at.write_bytes("src_file1", &buf);

    ucmd.args(&["--sparse=always", "src_file1", "dst_file_sparse"])
        .succeeds();

    let touched_block_count =
        blocks_to_touch.len() as u64 * at.metadata("dst_file_sparse").blksize() / 512;

    assert_eq!(at.read_bytes("dst_file_sparse").into_boxed_slice(), buf);
    assert_eq!(at.metadata("dst_file_sparse").blocks(), touched_block_count);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_cp_sparse_invalid_option() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.make_file("src_file1");

    ucmd.args(&["--sparse=invalid", "src_file1", "dst_file"])
        .fails();
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_cp_sparse_always_reflink_always() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.make_file("src_file1");

    ucmd.args(&[
        "--sparse=always",
        "--reflink=always",
        "src_file1",
        "dst_file",
    ])
    .fails();
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_cp_sparse_never_reflink_always() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.make_file("src_file1");

    ucmd.args(&[
        "--sparse=never",
        "--reflink=always",
        "src_file1",
        "dst_file",
    ])
    .fails();
}

// Regression test for https://github.com/uutils/coreutils/issues/12186
// `cp --sparse=always` should be supported on Windows (matching GNU), not
// rejected with "--sparse is only supported on linux".
#[cfg(windows)]
#[test]
fn test_cp_sparse_always_windows() {
    use std::os::windows::fs::MetadataExt;
    const BUFFER_SIZE: usize = 4096 * 16 + 3;
    const FILE_ATTRIBUTE_SPARSE_FILE: u32 = 0x0000_0200;
    let (at, mut ucmd) = at_and_ucmd!();

    // A file with long runs of zeros: a candidate for sparse copying.
    let mut buf = vec![0; BUFFER_SIZE].into_boxed_slice();
    let bytes_to_touch = [buf.len() / 3, 2 * (buf.len() / 3)];
    for i in bytes_to_touch {
        buf[i] = b'x';
    }

    at.make_file("src_file1");
    at.write_bytes("src_file1", &buf);

    ucmd.args(&["--sparse=always", "src_file1", "dst_file_sparse"])
        .succeeds();

    // The copy must be byte-for-byte identical to the source...
    assert_eq!(at.read_bytes("dst_file_sparse").into_boxed_slice(), buf);

    // ...and the destination must actually be flagged sparse (proving the
    // FSCTL_SET_SPARSE path ran rather than a plain copy). The temp dir used by
    // the test harness is on NTFS, which supports sparse files.
    assert_ne!(
        at.metadata("dst_file_sparse").file_attributes() & FILE_ATTRIBUTE_SPARSE_FILE,
        0,
        "destination should have the sparse file attribute set"
    );
}

// Companion to the regression above: `cp --sparse=never` must also be accepted
// on Windows and produce a faithful, non-sparse copy (it was rejected by the
// same "--sparse is only supported on linux" error before #12186).
#[cfg(windows)]
#[test]
fn test_cp_sparse_never_windows() {
    use std::os::windows::fs::MetadataExt;
    const BUFFER_SIZE: usize = 4096 * 4;
    const FILE_ATTRIBUTE_SPARSE_FILE: u32 = 0x0000_0200;
    let (at, mut ucmd) = at_and_ucmd!();

    let buf: [u8; BUFFER_SIZE] = [0; BUFFER_SIZE];
    at.make_file("src_file1");
    at.write_bytes("src_file1", &buf);

    ucmd.args(&["--sparse=never", "src_file1", "dst_file_non_sparse"])
        .succeeds();

    assert_eq!(at.read_bytes("dst_file_non_sparse"), buf);

    assert_eq!(
        at.metadata("dst_file_non_sparse").file_attributes() & FILE_ATTRIBUTE_SPARSE_FILE,
        0,
        "destination must not be sparse with --sparse=never"
    );
}

// `--sparse=auto` (the default) must preserve an already-sparse source on Windows,
// matching GNU. Before this fix the default mode did a plain copy that dropped the
// source's holes. A non-sparse source must still copy plainly (no new holes).
#[cfg(windows)]
#[test]
fn test_cp_sparse_auto_preserves_sparse_source_windows() {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_SPARSE_FILE: u32 = 0x0000_0200;
    const BUFFER_SIZE: usize = 1024 * 1024;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // A 1 MiB file with data only near the start and end: a clear sparse candidate.
    let mut buf = vec![0u8; BUFFER_SIZE].into_boxed_slice();
    buf[1024] = b'x';
    buf[BUFFER_SIZE - 2048] = b'y';
    at.make_file("src");
    at.write_bytes("src", &buf);

    // Seed a genuinely sparse source via the already-supported --sparse=always.
    scene
        .ucmd()
        .args(&["--sparse=always", "src", "sparse_src"])
        .succeeds();
    assert_ne!(
        at.metadata("sparse_src").file_attributes() & FILE_ATTRIBUTE_SPARSE_FILE,
        0,
        "precondition: seeded source should be sparse"
    );

    // Default mode is --sparse=auto: an already-sparse source must stay sparse.
    scene.ucmd().args(&["sparse_src", "auto_dst"]).succeeds();
    assert_eq!(
        at.read_bytes("auto_dst").into_boxed_slice(),
        buf,
        "auto copy must be byte-for-byte identical to the source"
    );
    assert_ne!(
        at.metadata("auto_dst").file_attributes() & FILE_ATTRIBUTE_SPARSE_FILE,
        0,
        "--sparse=auto should preserve an already-sparse source"
    );

    // A non-sparse source copied with the default mode must NOT become sparse.
    at.make_file("plain_src");
    at.write_bytes("plain_src", &buf);
    scene.ucmd().args(&["plain_src", "plain_dst"]).succeeds();
    assert_eq!(
        at.metadata("plain_dst").file_attributes() & FILE_ATTRIBUTE_SPARSE_FILE,
        0,
        "--sparse=auto must not make a non-sparse source sparse"
    );
}

// `--reflink=auto` means "clone if possible, else plain copy" (GNU), so on
// Windows — which has no reflink support — it must fall back to a plain copy
// rather than fail.
#[cfg(windows)]
#[test]
fn test_cp_reflink_auto_windows() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("src", "hello");

    ucmd.args(&["--reflink=auto", "src", "dst"]).succeeds();

    assert_eq!(at.read("dst"), "hello");
}

// `--reflink=always` (and bare `--reflink`, which defaults to `always`) must
// still fail on Windows: cloning was explicitly required but is unsupported.
#[cfg(windows)]
#[test]
fn test_cp_reflink_always_windows() {
    for argument in ["--reflink=always", "--reflink"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("src", "hello");

        ucmd.args(&[argument, "src", "dst"]).fails();
    }
}

// `--reflink=auto` means "clone if possible, else plain copy" (GNU); WASI has
// no reflink support, so `copy_on_write` (src/uu/cp/src/platform/other.rs)
// must fall back to a plain copy rather than fail.
#[cfg(wasi_runner)]
#[test]
fn test_cp_reflink_auto_wasi() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("src", "hello");

    ucmd.args(&["--reflink=auto", "src", "dst"]).succeeds();

    assert_eq!(at.read("dst"), "hello");
}

// `--reflink=always` (and bare `--reflink`, which defaults to `always`) must
// still fail on WASI: cloning was explicitly required but is unsupported.
#[cfg(wasi_runner)]
#[test]
fn test_cp_reflink_always_wasi() {
    for argument in ["--reflink=always", "--reflink"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("src", "hello");

        ucmd.args(&[argument, "src", "dst"]).fails();
    }
}

// `--debug` must report the sparse detection that actually happened: `zeros`
// when the sparse copy ran (the test temp dir is NTFS, which supports it).
#[cfg(windows)]
#[test]
fn test_cp_debug_sparse_always_windows() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "hello");

    ucmd.args(&["--debug", "--sparse=always", "a", "b"])
        .succeeds()
        .stdout_contains(
            "copy offload: unsupported, reflink: unsupported, sparse detection: zeros",
        );
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(feature = "truncate")]
#[cfg(not(wasi_runner))]
#[test]
fn test_cp_reflink_always_override() {
    const DISK: &str = "disk.img";
    const ROOTDIR: &str = "disk_root/";
    const USERDIR: &str = "dir/";
    const MOUNTPOINT: &str = "mountpoint/";
    let scene = TestScenario::new(util_name!());

    let src1_path: &str = &[MOUNTPOINT, USERDIR, "src1"].concat();
    let src2_path: &str = &[MOUNTPOINT, USERDIR, "src2"].concat();
    let dst_path: &str = &[MOUNTPOINT, USERDIR, "dst"].concat();

    scene.fixtures.mkdir(ROOTDIR);
    scene.fixtures.mkdir([ROOTDIR, USERDIR].concat());

    // Setup:
    // Because neither `mkfs.btrfs` not btrfs `mount` options allow us to have a mountpoint owned
    // by a non-root user, we want the following directory structure:
    //
    // uid  | path
    // ---------------------------
    // user | .
    // root | └── mountpoint
    // user |     └── dir
    // user |         ├── src1
    // user |         └── src2

    scene
        .ccmd("truncate")
        .args(&["-s", "128M", DISK])
        .succeeds();

    if !scene
        .cmd("env")
        .env("PATH", path())
        .args(&["mkfs.btrfs", "--rootdir", ROOTDIR, DISK])
        .run()
        .succeeded()
    {
        print!("Test skipped; couldn't make btrfs disk image");
        return;
    }

    scene.fixtures.mkdir(MOUNTPOINT);

    let mount = scene
        .cmd("sudo")
        .env("PATH", path())
        .args(&["-E", "--non-interactive", "mount", DISK, MOUNTPOINT])
        .run();

    if !mount.succeeded() {
        print!("Test skipped; requires root user");
        return;
    }

    scene.fixtures.make_file(src1_path);
    scene.fixtures.write_bytes(src1_path, &[0x64; 8192]);

    scene.fixtures.make_file(src2_path);
    scene.fixtures.write(src2_path, "other data");

    scene
        .ucmd()
        .args(&["--reflink=always", src1_path, dst_path])
        .succeeds();

    scene
        .ucmd()
        .args(&["--reflink=always", src2_path, dst_path])
        .succeeds();

    scene
        .cmd("sudo")
        .env("PATH", path())
        .args(&["-E", "--non-interactive", "umount", MOUNTPOINT])
        .succeeds();
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_copy_dir_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.symlink_dir("dir", "dir-link");
    ucmd.args(&["-r", "dir-link", "copy"]).succeeds();
    assert_eq!(at.resolve_link("copy"), "dir");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(not(target_os = "freebsd"))] // FIXME: fix this test for FreeBSD
#[cfg(feature = "ln")]
fn test_copy_dir_with_symlinks() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.make_file("dir/file");

    TestScenario::new("ln")
        .ucmd()
        .arg("-sr")
        .arg(at.subdir.join("dir/file"))
        .arg(at.subdir.join("dir/file-link"))
        .succeeds();

    ucmd.args(&["-r", "dir", "copy"]).succeeds();
    assert_eq!(at.resolve_link("copy/file-link"), "file");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(not(windows))]
fn test_copy_symlink_force() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.symlink_file("file", "file-link");
    at.touch("copy");

    ucmd.args(&["file-link", "copy", "-f", "--no-dereference"])
        .succeeds();
    assert_eq!(at.resolve_link("copy"), "file");
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
fn test_no_preserve_mode() {
    const PERMS_ALL: u32 = if cfg!(target_os = "freebsd") {
        // Only the superuser can set the sticky bit on a file.
        0o6777
    } else {
        0o7777
    };

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    set_permissions(at.plus("file"), PermissionsExt::from_mode(PERMS_ALL)).unwrap();
    let umask: u16 = 0o022;
    ucmd.arg("file")
        .arg("dest")
        .umask(libc::mode_t::from(umask))
        .succeeds()
        .no_output();
    // remove sticky bit, setuid and setgid bit; apply umask
    let expected_perms = PERMS_ALL & !0o7000 & u32::from(!umask);
    assert_eq!(
        at.plus("dest").metadata().unwrap().mode() & 0o7777,
        expected_perms
    );
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
fn test_preserve_mode() {
    const PERMS_ALL: u32 = if cfg!(target_os = "freebsd") {
        // Only the superuser can set the sticky bit on a file.
        0o6777
    } else {
        0o7777
    };

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    set_permissions(at.plus("file"), PermissionsExt::from_mode(PERMS_ALL)).unwrap();
    ucmd.arg("file")
        .arg("dest")
        .arg("-p")
        .succeeds()
        .no_output();
    assert_eq!(
        at.plus("dest").metadata().unwrap().mode() & 0o7777,
        PERMS_ALL
    );
}

#[test]
fn test_canonicalize_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch(path!("dir", "file"));
    at.relative_symlink_file(path!("..", "dir", "file"), path!("dir", "file-ln"));
    ucmd.arg("dir/file-ln").arg(".").succeeds().no_output();
}

#[test]
fn test_copy_through_just_created_symlink() {
    for create_t in [true, false] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("a");
        at.mkdir("b");
        at.mkdir("c");
        let parent_t = path!("..", "t");
        let a_one = path!("a", "1");
        let b_one = path!("b", "1");

        at.relative_symlink_file(parent_t, a_one);
        at.write(b_one, "hello");
        if create_t {
            at.write("t", "world");
        }
        ucmd.arg("--no-dereference")
            .arg("a/1")
            .arg("b/1")
            .arg("c")
            .fails()
            .stderr_only(if cfg!(not(windows)) {
                "cp: will not copy 'b/1' through just-created symlink 'c/1'\n"
            } else {
                "cp: will not copy 'b/1' through just-created symlink 'c\\1'\n"
            });
        if create_t {
            assert_eq!(at.read("a/1"), "world");
        }
    }
}

#[test]
fn test_copy_through_dangling_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.symlink_file("nonexistent", "target");
    ucmd.arg("file")
        .arg("target")
        .fails()
        .stderr_only("cp: not writing through dangling symlink 'target'\n");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_copy_through_dangling_symlink_posixly_correct() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.write("file", "content");
    at.symlink_file("nonexistent", "target");
    ucmd.arg("file")
        .arg("target")
        .env("POSIXLY_CORRECT", "1")
        .succeeds();
    assert!(at.file_exists("nonexistent"));
    let contents = at.read("nonexistent");
    assert_eq!(contents, "content");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_copy_through_dangling_symlink_no_dereference() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("no-such-file", "dangle");
    ucmd.arg("-P")
        .arg("dangle")
        .arg("d2")
        .succeeds()
        .no_output();
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_cp_symlink_overwrite_detection() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("good");
    at.mkdir("tmp");
    at.write("README", "file1");
    at.write("good/README", "file2");

    at.symlink_file("tmp/foo", "tmp/README");
    at.touch("tmp/foo");

    ts.ucmd()
        .arg("README")
        .arg("good/README")
        .arg("tmp")
        .fails()
        .stderr_only(if cfg!(windows) {
            "cp: will not copy 'good/README' through just-created symlink 'tmp\\README'\n"
        } else {
            "cp: will not copy 'good/README' through just-created symlink 'tmp/README'\n"
        });
    let contents = at.read("tmp/foo");
    // None of the files seem to be copied in macos
    if cfg!(not(target_vendor = "apple")) {
        assert_eq!(contents, "file1");
    }
}

#[test]
fn test_cp_dangling_symlink_inside_directory() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("good");
    at.mkdir("tmp");
    at.write("README", "file1");
    at.write("good/README", "file2");

    at.symlink_file("foo", "tmp/README");

    ts.ucmd()
        .arg("README")
        .arg("good/README")
        .arg("tmp")
        .fails()
        .stderr_only( if cfg!(windows) {
            "cp: not writing through dangling symlink 'tmp\\README'\ncp: not writing through dangling symlink 'tmp\\README'\n"
        } else {
            "cp: not writing through dangling symlink 'tmp/README'\ncp: not writing through dangling symlink 'tmp/README'\n"
            } );
}

/// Test for copying a dangling symbolic link and its permissions.
#[cfg(not(any(target_os = "freebsd", target_os = "openbsd")))] // FIXME: fix this test for FreeBSD/OpenBSD
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_copy_through_dangling_symlink_no_dereference_permissions() {
    let (at, mut ucmd) = at_and_ucmd!();
    //               target name    link name
    at.symlink_file("no-such-file", "dangle");
    // to check if access time and modification time didn't change
    sleep(Duration::from_millis(100));
    //          don't dereference the link
    //           |    copy permissions, too
    //           |      |    from the link
    //           |      |      |     to new file d2
    //           |      |      |        |
    //           V      V      V        V
    ucmd.args(&["-P", "-p", "dangle", "d2"])
        .succeeds()
        .no_output();
    assert!(at.symlink_exists("d2"), "symlink wasn't created");

    // `-p` means `--preserve=mode,ownership,timestamps`
    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    {
        let metadata1 = at.symlink_metadata("dangle");
        let metadata2 = at.symlink_metadata("d2");
        assert_metadata_eq!(metadata1, metadata2);
    }
}

#[test]
fn test_copy_through_dangling_symlink_no_dereference_2() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    at.symlink_file("nonexistent", "target");
    ucmd.args(&["-P", "file", "target"])
        .fails()
        .stderr_only("cp: not writing through dangling symlink 'target'\n");
}

/// Test that copy through a dangling symbolic link fails, even with --force.
#[test]
#[cfg(not(windows))]
fn test_copy_through_dangling_symlink_force() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    at.symlink_file("no-such-file", "dest");
    ucmd.args(&["--force", "src", "dest"])
        .fails()
        .stderr_only("cp: not writing through dangling symlink 'dest'\n");
    assert!(!at.file_exists("dest"));
}

#[test]
#[cfg(unix)]
fn test_cp_archive_on_nonexistent_file() {
    new_ucmd!()
        .arg("-a")
        .arg(TEST_NONEXISTENT_FILE)
        .arg(TEST_EXISTING_FILE)
        .fails()
        .stderr_contains("cannot stat 'nonexistent_file.txt'")
        .stderr_contains("No such file or directory");
}

#[test]
#[cfg(not(target_os = "android"))]
fn test_cp_link_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file2");
    ucmd.arg("-l")
        .arg("-b")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("file2")
        .succeeds();

    assert!(at.file_exists("file2~"));
    assert_eq!(at.read("file2"), "Hello, World!\n");
}

/// `--attributes-only` must still give the destination the source's type.
/// It used to create a regular file for any source, which both got the type
/// wrong and made the later xattr copy `open()` the source FIFO -- blocking
/// forever, since nothing ever writes to it. GNU creates the FIFO and returns.
#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_cp_attributes_only_fifo_keeps_type_and_returns() {
    for recursive in ["-a", "-R"] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.mkfifo("fifo");

        scene
            .ucmd()
            .args(&[recursive, "--attributes-only", "fifo", "copy"])
            .succeeds()
            .no_stderr();

        assert!(
            at.is_fifo("copy"),
            "--attributes-only {recursive} did not create a FIFO"
        );
    }
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_cp_fifo() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("fifo");
    // Also test that permissions are preserved
    at.set_mode("fifo", 0o731);
    ucmd.arg("--preserve=mode")
        .arg("-r")
        .arg("fifo")
        .arg("fifo2")
        .succeeds()
        .no_output();
    assert!(at.is_fifo("fifo2"));

    let metadata = std::fs::metadata(at.subdir.join("fifo2")).unwrap();
    let permission = uucore::fs::display_permissions(&metadata, true);
    assert_eq!(permission, "prwx-wx--x".to_string());
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_cp_fifo_preserve_timestamps() {
    // Preserving timestamps must not open the FIFO: opening a FIFO with no
    // writer blocks forever. If this regresses, the test hangs instead of
    // completing. See the `-a`/`--preserve=timestamps` path in copy_attributes.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("pipe");
    at.set_mode("pipe", 0o624);
    ucmd.arg("--preserve=timestamps")
        .arg("-r")
        .arg("pipe")
        .arg("pipe_dup")
        .succeeds()
        .no_output();
    assert!(at.is_fifo("pipe_dup"));
}

#[rstest]
#[case::recursive("-R")]
#[case::archive("-a")]
#[cfg(unix)]
fn test_cp_recursive_char_device(#[case] flag: &str) {
    use nix::sys::stat::{Mode, SFlag, mknod as nix_mknod};
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    use uutests::util::run_ucmd_as_root;
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let mode = Mode::S_IRUSR | Mode::S_IWUSR | Mode::S_IRGRP;
    if nix_mknod(
        at.plus("null").as_path(),
        SFlag::S_IFCHR,
        mode,
        uucore::fs::makedev(1, 3),
    )
    .is_err()
    {
        print!("Test skipped; creating a char device node requires CAP_MKNOD");
        return;
    }
    if let Ok(result) = run_ucmd_as_root(&ts, &[flag, "null", "null2"]) {
        result.success();
        let null2_metadata = at.plus("null2").metadata().unwrap();
        assert!(null2_metadata.file_type().is_char_device());
        assert_eq!(
            null2_metadata.rdev(),
            at.plus("null").metadata().unwrap().rdev()
        );
        assert_eq!(
            Mode::from_bits_truncate((null2_metadata.permissions().mode() & 0o777) as _),
            mode
        );
    } else {
        print!("Test skipped; copying a char device node requires CAP_MKNOD");
    }
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest]
#[case::recursive("-R")]
#[case::archive("-a")]
#[cfg(unix)]
fn test_cp_recursive_char_device_no_permission(#[case] flag: &str) {
    new_ucmd!()
        .args(&[flag, "/dev/null", "null2"])
        .fails()
        .stderr_is("cp: cannot create special file 'null2': Operation not permitted\n");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_char_device_copy_contents() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-R", "--copy-contents", "/dev/null", "null2"])
        .succeeds()
        .no_stderr();
    assert!(at.plus("null2").metadata().unwrap().file_type().is_file());
    assert_eq!(at.read("null2"), "");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_char_device() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["/dev/null", "null2"]).succeeds().no_stderr();
    assert!(at.plus("null2").metadata().unwrap().file_type().is_file());
    assert_eq!(at.read("null2"), "");
}

#[rstest]
#[case::recursive("-R")]
#[case::archive("-a")]
#[cfg(unix)]
fn test_cp_recursive_block_device(#[case] flag: &str) {
    use nix::sys::stat::{Mode, SFlag, mknod as nix_mknod};
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use uutests::util::run_ucmd_as_root;
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    if nix_mknod(
        at.plus("sda").as_path(),
        SFlag::S_IFBLK,
        Mode::S_IRUSR | Mode::S_IWUSR,
        uucore::fs::makedev(8, 0),
    )
    .is_err()
    {
        print!("Test skipped; creating a block device node requires CAP_MKNOD");
        return;
    }
    if let Ok(result) = run_ucmd_as_root(&ts, &[flag, "sda", "sda2"]) {
        result.success();
        let sda2_metadata = at.plus("sda2").metadata().unwrap();
        assert!(sda2_metadata.file_type().is_block_device());
        assert_eq!(
            sda2_metadata.rdev(),
            at.plus("sda").metadata().unwrap().rdev()
        );
    } else {
        print!("Test skipped; copying a block device node requires CAP_MKNOD");
    }
}

#[test]
#[cfg(unix)]
fn test_cp_block_device_no_permission() {
    use nix::sys::stat::{Mode, SFlag, mknod as nix_mknod};
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    if nix_mknod(
        at.plus("sda").as_path(),
        SFlag::S_IFBLK,
        Mode::S_IRUSR | Mode::S_IWUSR,
        uucore::fs::makedev(8, 0),
    )
    .is_err()
    {
        print!("Test skipped; creating a block device node requires CAP_MKNOD");
        return;
    }
    ts.ucmd()
        .args(&["-R", "sda", "sda2"])
        .fails()
        .stderr_is("cp: cannot create special file 'sda2': Operation not permitted\n");
}

#[uutests::wasi_ignore(NoUnixDomainSockets)]
#[test]
#[cfg(unix)]
fn test_cp_socket() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mksocket("socket");
    // Also test that permissions are preserved
    at.set_mode("socket", 0o731);
    ucmd.arg("--preserve=mode")
        .arg("-r")
        .arg("socket")
        .arg("socket2")
        .succeeds()
        .no_output();

    let metadata = std::fs::metadata(at.subdir.join("socket2")).unwrap();
    let permission = uucore::fs::display_permissions(&metadata, true);
    assert!(metadata.file_type().is_socket());
    assert_eq!(permission, "srwx-wx--x".to_string());
}

#[cfg(all(unix, not(target_vendor = "apple")))]
fn find_other_group(current: u32) -> Option<u32> {
    // Get the first group that doesn't match current
    rustix::process::getgroups().ok()?.iter().find_map(|group| {
        let gid = group.as_raw();
        (gid != current).then_some(gid)
    })
}

#[cfg(target_vendor = "apple")]
fn find_other_group(_current: u32) -> Option<u32> {
    None
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_r_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Specifically test copying a link in a subdirectory, as the internal path
    // is slightly different.
    at.mkdir("tmp");
    // Create a symlink to a non-existent file to make sure
    // we don't try to resolve it.
    at.symlink_file("doesnotexist", "tmp/symlink");
    let symlink = at.subdir.join("tmp").join("symlink");

    // If we can find such a group, change the owner to a non-default to test
    // that (group) ownership is preserved.
    let metadata = std::fs::symlink_metadata(&symlink).unwrap();
    let other_gid = find_other_group(metadata.gid());
    if let Some(gid) = other_gid {
        uucore::perms::wrap_chown(
            &symlink,
            &metadata,
            None,
            Some(gid),
            false,
            uucore::perms::Verbosity::default(),
        )
        .expect("Cannot chgrp symlink.");
    } else {
        println!("Cannot find a second group to chgrp to.");
    }

    // Use -r to make sure we copy the symlink itself
    // --preserve will include ownership
    ucmd.arg("--preserve")
        .arg("-r")
        .arg("tmp")
        .arg("tmp2")
        .succeeds()
        .no_output();

    // Is symlink2 still a symlink, and does it point at the same place?
    assert!(at.is_symlink("tmp2/symlink"));
    let symlink2 = at.subdir.join("tmp2/symlink");
    assert_eq!(
        std::fs::read_link(&symlink).unwrap(),
        std::fs::read_link(&symlink2).unwrap(),
    );

    // If we found a suitable group, is the group correct after the copy.
    if let Some(gid) = other_gid {
        let metadata2 = std::fs::symlink_metadata(&symlink2).unwrap();
        assert_eq!(metadata2.gid(), gid);
    }
}

#[test]
fn test_dir_recursive_copy() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir_all("parent1/child");
    at.mkdir_all("parent2/child1/child2/child3");

    // case-1: copy parent1 -> parent1: should fail
    scene
        .ucmd()
        .arg("-R")
        .arg("parent1")
        .arg("parent1")
        .fails()
        .stderr_contains("cannot copy a directory");
    // case-2: copy parent1 -> parent1/child should fail
    scene
        .ucmd()
        .arg("-R")
        .arg("parent1")
        .arg("parent1/child")
        .fails()
        .stderr_contains("cannot copy a directory");
    // case-3: copy parent1/child -> parent2 should pass
    scene
        .ucmd()
        .arg("-R")
        .arg("parent1/child")
        .arg("parent2")
        .succeeds();
    // case-4: copy parent2/child1/ -> parent2/child1/child2/child3
    scene
        .ucmd()
        .arg("-R")
        .arg("parent2/child1/")
        .arg("parent2/child1/child2/child3")
        .fails()
        .stderr_contains("cannot copy a directory");
}

#[test]
#[cfg(windows)]
fn test_cp_recursive_drive_root() {
    use std::process::Command;

    struct SubstDrive(String);

    impl Drop for SubstDrive {
        fn drop(&mut self) {
            let _ = Command::new("subst").arg(&self.0).arg("/D").status();
        }
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("src/sub");
    at.write("src/id.dat", "root file");
    at.write("src/sub/x.txt", "nested file");

    let Some(drive) = (b'A'..=b'Z')
        .rev()
        .map(char::from)
        .find(|letter| !Path::new(&format!("{letter}:\\")).exists())
    else {
        println!("No free drive letter available for subst; skipping test");
        return;
    };
    let drive = format!("{drive}:");
    match Command::new("subst")
        .arg(&drive)
        .arg(at.plus("src"))
        .status()
    {
        Ok(status) if status.success() => {}
        result => {
            println!("subst {drive} failed ({result:?}); skipping test");
            return;
        }
    }
    let _subst_drive = SubstDrive(drive.clone());

    for (source, dest) in [
        (format!("{drive}/"), "dest_slash"),
        (format!("{drive}\\"), "dest_backslash"),
    ] {
        // The bug only shows when the destination directory already exists.
        at.mkdir(dest);
        scene.ucmd().args(&["-r", &source, dest]).succeeds();
        assert_eq!(at.read(format!("{dest}/id.dat")), "root file");
        assert_eq!(at.read(format!("{dest}/sub/x.txt")), "nested file");
    }
}

#[test]
fn test_cp_dir_vs_file() {
    new_ucmd!()
        .arg("-R")
        .arg(TEST_COPY_FROM_FOLDER)
        .arg(TEST_EXISTING_FILE)
        .fails()
        .stderr_only(format!(
            "cp: cannot overwrite non-directory '{TEST_EXISTING_FILE}' with directory '{TEST_COPY_FROM_FOLDER}'\n"
        ));
}

#[rstest]
#[case::recursive("-r")]
#[case::no_target_dir("-rT")]
#[cfg(unix)]
fn test_cp_dir_vs_dangling_symlink(#[case] flags: &str) {
    // A symlink that leads nowhere is not a directory to copy into: following
    // it would create its target.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("src");
    at.touch("src/file");
    at.symlink_file("nowhere", "dangling");

    ucmd.args(&[flags, "src", "dangling"])
        .fails()
        .stderr_only("cp: cannot overwrite non-directory 'dangling' with directory 'src'\n");
    assert!(!at.dir_exists("nowhere"));
}

#[test]
fn test_cp_recursive_dest_subdir_is_file() {
    // A directory whose destination already exists as a file is reported
    // and left alone; the other entries are still copied.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("src/sub");
    at.write("src/sub/x", "x");
    at.write("src/other", "other");
    at.mkdir_all("dst/src");
    at.write("dst/src/sub", "kept");

    let dest = path!("dst", "src", "sub");
    let source = path!("src", "sub");
    ucmd.args(&["-r", "src", "dst"])
        .fails()
        .stderr_only(format!(
            "cp: cannot overwrite non-directory '{}' with directory '{}'\n",
            dest.display(),
            source.display()
        ));
    assert_eq!(at.read("dst/src/sub"), "kept");
    assert_eq!(at.read("dst/src/other"), "other");
}

#[test]
fn test_cp_overriding_arguments() {
    let s = TestScenario::new(util_name!());
    s.fixtures.touch("file1");
    for (arg1, arg2) in [
        #[cfg(not(windows))]
        ("--remove-destination", "--force"),
        #[cfg(not(windows))]
        ("--force", "--remove-destination"),
        ("--interactive", "--no-clobber"),
        ("--dereference", "--no-dereference"),
        ("--no-dereference", "--dereference"),
    ] {
        s.ucmd()
            .arg(arg1)
            .arg(arg2)
            .arg("file1")
            .arg("file2")
            .succeeds();
        s.fixtures.remove("file2");
    }
}

#[test]
fn test_cp_link_and_symbolic_link_are_mutually_exclusive() {
    // GNU rejects the pair in either order instead of letting the last flag
    // win, because the two modes make different kinds of link.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("src");
    for args in [&["-s", "-l", "src", "dst"][..], &["-l", "-s", "src", "dst"]] {
        ts.ucmd()
            .args(args)
            .fails()
            .usage_error("cannot make both hard and symbolic links");
        assert!(!at.file_exists("dst"));
    }
}

#[test]
fn test_copy_no_dereference_1() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("b");
    at.write("a/foo", "bar");
    at.relative_symlink_file("../a/foo", "b/foo");
    ucmd.args(&["-P", "a/foo", "b"]).fails();
}

#[test]
fn test_abuse_existing() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("b");
    at.mkdir("c");
    at.relative_symlink_file("../t", "a/1");
    at.write("b/1", "hello");
    at.relative_symlink_file("../t", "c/1");
    at.write("t", "i");
    ucmd.args(&["-dR", "a/1", "b/1", "c"])
        .fails()
        .stderr_contains(format!(
            "will not copy 'b/1' through just-created symlink 'c{}1'",
            if cfg!(windows) { "\\" } else { "/" }
        ));
    assert_eq!(at.read("t"), "i");
}

#[test]
fn test_copy_same_symlink_no_dereference() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("t", "a");
    at.relative_symlink_file("t", "b");
    at.touch("t");
    ucmd.args(&["-d", "a", "b"]).succeeds();
}

#[test]
fn test_copy_same_symlink_no_dereference_dangling() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_file("t", "a");
    at.relative_symlink_file("t", "b");
    ucmd.args(&["-d", "a", "b"]).succeeds();
}

// TODO: enable for Android, when #3477 solved
#[cfg(not(any(windows, target_os = "android", target_os = "openbsd")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_cp_parents_2_dirs() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b/c");
    at.mkdir("d");
    ucmd.args(&["-a", "--parents", "a/b/c", "d"])
        .succeeds()
        .no_output();
    assert!(at.dir_exists("d/a/b/c"));
}

#[test]
fn test_cp_parents_2() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b");
    at.touch("a/b/c");
    at.mkdir("d");
    #[cfg(not(windows))]
    let expected_stdout = "'a' -> 'd/a'\n'a/b' -> 'd/a/b'\n'a/b/c' -> 'd/a/b/c'\n";
    #[cfg(windows)]
    let expected_stdout = "'a' -> 'd\\a'\n'a/b' -> 'd\\a/b'\n'a/b/c' -> 'd\\a/b/c'\n";
    ucmd.args(&["--verbose", "--parents", "a/b/c", "d"])
        .succeeds()
        .stdout_only(expected_stdout);
    assert!(at.file_exists("d/a/b/c"));
}

#[test]
fn test_cp_parents_2_link() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b");
    at.touch("a/b/c");
    at.mkdir("d");
    at.relative_symlink_file("b", "a/link");
    #[cfg(not(windows))]
    let expected_stdout = "'a' -> 'd/a'\n'a/link' -> 'd/a/link'\n'a/link/c' -> 'd/a/link/c'\n";
    #[cfg(windows)]
    let expected_stdout = "'a' -> 'd\\a'\n'a/link' -> 'd\\a/link'\n'a/link/c' -> 'd\\a/link/c'\n";
    ucmd.args(&["--verbose", "--parents", "a/link/c", "d"])
        .succeeds()
        .stdout_only(expected_stdout);
    assert!(at.dir_exists("d/a/link"));
    assert!(!at.symlink_exists("d/a/link"));
    assert!(at.file_exists("d/a/link/c"));
}

#[test]
fn test_cp_parents_2_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b/c");
    at.mkdir("d");
    #[cfg(not(windows))]
    let expected_stdout = "'a' -> 'd/a'\n'a/b' -> 'd/a/b'\n'a/b/c' -> 'd/a/b/c'\n";
    #[cfg(windows)]
    let expected_stdout = "'a' -> 'd\\a'\n'a/b' -> 'd\\a/b'\n'a/b/c' -> 'd\\a/b\\c'\n";
    ucmd.args(&["--verbose", "-r", "--parents", "a/b/c", "d"])
        .succeeds()
        .stdout_only(expected_stdout);
    assert!(at.dir_exists("d/a/b/c"));
}

#[test]
fn test_cp_parents_2_deep_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b/c");
    at.mkdir_all("d/e");
    #[cfg(not(windows))]
    let expected_stdout = "'a' -> 'd/e/a'\n'a/b' -> 'd/e/a/b'\n'a/b/c' -> 'd/e/a/b/c'\n";
    #[cfg(windows)]
    let expected_stdout = "'a' -> 'd/e\\a'\n'a/b' -> 'd/e\\a/b'\n'a/b/c' -> 'd/e\\a/b\\c'\n";
    ucmd.args(&["--verbose", "-r", "--parents", "a/b/c", "d/e"])
        .succeeds()
        .stdout_only(expected_stdout);
    assert!(at.dir_exists("d/e/a/b/c"));
}

#[test]
fn test_cp_parents_recursive_source_ending_in_dot() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("reports");
    at.mkdir_all("backup/reports");
    at.write("reports/ledger.csv", "current");
    at.write("backup/reports/ledger.csv", "stale");
    at.write("backup/ledger.csv", "summary");

    ucmd.args(&["-R", "--parents", "reports/.", "backup"])
        .succeeds();

    assert_eq!(at.read("backup/ledger.csv"), "summary");
    assert_eq!(at.read("backup/reports/ledger.csv"), "current");
}

#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest]
#[case::directory("")]
#[case::contents("/.")]
fn test_cp_parents_recursive_absolute_source(#[case] suffix: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    let reports = format!("{}/reports", at.root_dir_resolved());
    let dest = format!("backup{reports}");
    let ledger = format!("{dest}/ledger.csv");
    at.mkdir("reports");
    at.write("reports/ledger.csv", "current");
    at.mkdir_all(&dest);
    at.write(&ledger, "stale");
    at.write("backup/ledger.csv", "summary");

    ucmd.args(&["-R", "--parents", &format!("{reports}{suffix}"), "backup"])
        .succeeds();

    assert_eq!(at.read("backup/ledger.csv"), "summary");
    assert_eq!(at.read(ledger), "current");
}

#[cfg(not(windows))]
#[test]
fn test_cp_parents_recursive_source_ending_in_parent_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("src/sub");
    at.write("src/sub/f", "x\n");
    at.mkdir("d");

    ucmd.args(&["--parents", "-r", "src/sub/..", "d"])
        .fails()
        .stderr_contains("cannot create directory 'd/src/sub/..'")
        .stderr_contains("File exists");

    assert!(at.dir_exists("d/src/sub"));
    assert!(!at.file_exists("d/src/sub/f"));
}

#[test]
fn test_cp_copy_symlink_contents_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("src-dir");
    at.mkdir("dest-dir");
    at.write("f", "f");
    at.relative_symlink_file("f", "slink");
    at.relative_symlink_file("no-file", &path!("src-dir", "slink"));
    ucmd.args(&["-H", "-R", "slink", "src-dir", "dest-dir"])
        .succeeds();
    assert!(at.dir_exists("src-dir"));
    assert!(at.dir_exists("dest-dir"));
    assert!(at.dir_exists(&path!("dest-dir", "src-dir")));
    let regular_file = path!("dest-dir", "slink");
    assert!(!at.symlink_exists(&regular_file) && at.file_exists(&regular_file));
    assert_eq!(at.read(&regular_file), "f");
}

#[test]
fn test_cp_mode_symlink() {
    for from in ["file", "slink", "slink2"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("file", "f");
        at.relative_symlink_file("file", "slink");
        at.relative_symlink_file("slink", "slink2");
        ucmd.args(&["-s", "-L", from, "z"]).succeeds();
        assert!(at.symlink_exists("z"));
        assert_eq!(at.read_symlink("z"), from);
    }
}

// Android doesn't allow creating hard links
#[cfg(not(target_os = "android"))]
#[test]
fn test_cp_mode_hardlink() {
    for from in ["file", "slink", "slink2"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write("file", "f");
        at.relative_symlink_file("file", "slink");
        at.relative_symlink_file("slink", "slink2");
        ucmd.args(&["--link", "-L", from, "z"]).succeeds();
        assert!(at.file_exists("z") && !at.symlink_exists("z"));
        assert_eq!(at.read("z"), "f");
        // checking that it's the same hard link
        at.append("z", "g");
        assert_eq!(at.read("file"), "fg");
    }
}

// Android doesn't allow creating hard links
#[cfg(not(target_os = "android"))]
#[test]
fn test_cp_mode_hardlink_no_dereference() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("file", "f");
    at.relative_symlink_file("file", "slink");
    at.relative_symlink_file("slink", "slink2");
    ucmd.args(&["--link", "-P", "slink2", "z"]).succeeds();
    assert!(at.symlink_exists("z"));
    assert_eq!(at.read_symlink("z"), "slink");
}

#[cfg(not(any(windows, target_os = "android")))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_remove_destination_with_destination_being_a_hardlink_to_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let hardlink = "hardlink";

    at.touch(file);
    at.hard_link(file, hardlink);

    ucmd.args(&["--remove-destination", file, hardlink])
        .succeeds();

    assert_eq!("", at.resolve_link(hardlink));
    assert!(at.file_exists(file));
    assert!(at.file_exists(hardlink));
}

#[cfg(not(target_os = "android"))] // Android denies hard links in the test directory.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_remove_destination_backs_up_hardlink_to_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source", "content");
    at.hard_link("source", "dest");
    at.write("dest~", "older backup");

    ucmd.args(&["--remove-destination", "--backup=simple", "source", "dest"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("source"), "content");
    assert_eq!(at.read("dest"), "content");
    assert_eq!(at.read("dest~"), "content");
    // `dest` was replaced, so it's no longer a hard link to `source`.
    at.write("dest", "changed");
    assert_eq!(at.read("source"), "content");
}

#[cfg(not(target_os = "android"))] // Android denies hard links in the test directory.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest]
#[case::hardlink(false)]
#[case::symlink(true)]
fn test_remove_destination_update_none_keeps_link_to_source(#[case] symlink: bool) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source", "content");
    if symlink {
        at.symlink_file("source", "dest");
    } else {
        at.hard_link("source", "dest");
    }

    ucmd.args(&["--remove-destination", "--update=none", "source", "dest"])
        .succeeds()
        .no_output();

    assert_eq!(at.is_symlink("dest"), symlink);
    assert_eq!(at.read("dest"), "content");
}

#[test]
fn test_remove_destination_with_destination_being_relative_path_of_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "a";
    let dest = "./a";
    at.write(source, "hello");

    ucmd.args(&["--remove-destination", source, dest])
        .fails()
        .stderr_contains("are the same file");

    assert!(at.file_exists(source));
    assert_eq!(at.read(source), "hello");
}

#[test]
fn test_remove_destination_with_destination_being_a_symlink_to_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let symlink = "symlink";

    at.touch(file);
    at.symlink_file(file, symlink);

    ucmd.args(&["--remove-destination", file, symlink])
        .succeeds();
    assert!(!at.symlink_exists(symlink));
    assert!(at.file_exists(file));
    assert!(at.file_exists(symlink));
}

#[test]
fn test_remove_destination_symbolic_link_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("loop", "loop");
    at.plus("loop");
    at.touch("f");
    ucmd.args(&["--remove-destination", "f", "loop"])
        .succeeds()
        .no_output();
    assert!(at.file_exists("loop"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(not(windows))]
fn test_cp_symbolic_link_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("loop", "loop");
    at.plus("loop");
    at.touch("f");
    ucmd.args(&["-f", "f", "loop"]).succeeds().no_output();
    assert!(at.file_exists("loop"));
}

/// Test that copying a directory to itself is disallowed.
#[test]
fn test_copy_directory_to_itself_disallowed() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    #[cfg(not(windows))]
    let expected = "cp: cannot copy a directory, 'd', into itself, 'd/d'\n";
    #[cfg(windows)]
    let expected = "cp: cannot copy a directory, 'd', into itself, 'd\\d'\n";
    ucmd.args(&["-R", "d", "d"]).fails().stderr_only(expected);
}

/// Test that copying a nested directory to itself is disallowed.
#[test]
fn test_copy_nested_directory_to_itself_disallowed() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("a/b");
    at.mkdir("a/b/c");
    #[cfg(not(windows))]
    let expected = "cp: cannot copy a directory, 'a/b', into itself, 'a/b/c/b'\n";
    #[cfg(windows)]
    let expected = "cp: cannot copy a directory, 'a/b', into itself, 'a/b/c\\b'\n";
    ucmd.args(&["-R", "a/b", "a/b/c"])
        .fails()
        .stderr_only(expected);
}

/// The target is only inside of the source under another path.
#[test]
#[cfg(all(unix, not(any(target_os = "android", wasi_runner))))]
fn test_cp_directory_into_itself_through_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("dir/file", "content");
    at.mkdir("other");
    at.relative_symlink_dir("../other", "dir/link");

    ucmd.args(&["-RL", "dir", "other/new"])
        .fails_with_code(1)
        .stderr_only("cp: cannot copy a directory, 'dir', into itself, 'other/new'\n");
    assert_eq!(at.read("other/new/file"), "content");
    assert!(at.dir_exists("other/new/link"));
    assert!(!at.plus("other/new/link/new").exists());
}

/// A subdirectory of the target is a subdirectory of the source, too.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[rstest]
#[case::source_mounted_in_target("dir/a/m", "other/dir/a")]
#[case::target_mounted_in_source("other/dir/a", "dir/a/m")]
fn test_cp_directory_into_itself_through_mounted_subdirectory(
    #[case] from: &str,
    #[case] to: &str,
) {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("dir/a/m");
    at.mkdir_all("other/dir/a");
    at.write("dir/a/file", "content");
    at.write("dir/last", "content");
    let coreutils = uutests::util::get_tests_binary();
    // Exit code 99: the mount failed.
    let script = format!("mount --bind {from} {to} || exit 99; {coreutils} cp -R dir other");

    let result = ts.cmd("unshare").args(&["-rm", "sh", "-c", &script]).run();
    if result.code() == 99 {
        println!("TEST SKIPPED: bind mount not possible");
        return;
    }
    result
        .code_is(1)
        .stderr_is("cp: cannot copy a directory, 'dir', into itself, 'other/dir'\n");
    assert_eq!(at.read("other/dir/last"), "content");
    for dir in ["dir", "other/dir"] {
        assert!(!at.plus(dir).join("a/m/m/m").exists());
        assert!(!at.plus(dir).join("a/m/a").exists());
    }
}

/// Btrfs doesn't list the new directory while it lists the source, other file systems do.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[rstest]
#[case::directly("other/new")]
#[case::in_subdirectory("other/sub/new")]
fn test_cp_directory_into_itself_through_other_mount(#[case] target: &str) {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("dir/sub");
    at.mkdir("other");
    at.write("dir/sub/file", "content");
    let coreutils = uutests::util::get_tests_binary();
    // Exit code 99: the mount failed.
    let script = format!("mount --bind dir other || exit 99; {coreutils} cp -R dir {target}");

    let result = ts.cmd("unshare").args(&["-rm", "sh", "-c", &script]).run();
    if result.code() == 99 {
        println!("TEST SKIPPED: bind mount not possible");
        return;
    }
    result.code_is(1).stderr_is(format!(
        "cp: cannot copy a directory, 'dir', into itself, '{target}'\n"
    ));
    let copy = target.replace("other", "dir");
    assert_eq!(at.read(format!("{copy}/sub/file")), "content");
    assert!(!at.plus(copy).join("sub/new/sub").exists());
}

/// The target is mounted inside of the source, but another mount in it ends the loop.
#[test]
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_cp_target_mounted_in_source_without_loop() {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("dir/a/m");
    at.mkdir_all("other/dir/a/m");
    at.touch("dir/a/f");
    at.touch("other/dir/a/g");
    let coreutils = uutests::util::get_tests_binary();
    // Exit code 99: a mount failed.
    let script = format!(
        "mount --bind other/dir/a dir/a/m && mount -t tmpfs t other/dir/a/m || exit 99
        {coreutils} cp -R dir other && ls other/dir/a/m"
    );

    let result = ts.cmd("unshare").args(&["-rm", "sh", "-c", &script]).run();
    if result.code() == 99 {
        println!("TEST SKIPPED: mount not possible");
        return;
    }
    result.success().no_stderr().stdout_contains("g\nm\n");
}

/// The target is mounted inside of the source, but `-x` doesn't enter it.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[rstest]
#[case::target_is_directory("true", 0, "")]
#[case::target_is_file(
    "touch other/m",
    1,
    "cp: cannot overwrite non-directory 'other/m' with directory 'dir/./m'\n"
)]
fn test_cp_one_file_system_target_mounted_in_source(
    #[case] setup: &str,
    #[case] code: i32,
    #[case] stderr: &str,
) {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("other");
    at.mkdir("dir");
    // Some are listed after `m`, whether by name, by time or by hash.
    for name in ["a", "n", "b", "y"] {
        at.touch(format!("dir/{name}"));
    }
    at.mkdir("dir/m");
    for name in ["l", "z"] {
        at.touch(format!("dir/{name}"));
    }
    let coreutils = uutests::util::get_tests_binary();
    let script = format!(
        "mount -t tmpfs tmpfs other && {setup} && mount --bind other dir/m || exit 99
        {coreutils} cp -Rx dir/. other; code=$?; ls other; exit $code"
    );

    let result = ts.cmd("unshare").args(&["-rm", "sh", "-c", &script]).run();
    if result.code() == 99 {
        println!("TEST SKIPPED: mount not possible");
        return;
    }
    result
        .code_is(code)
        .stdout_is("a\nb\nl\nm\nn\ny\nz\n")
        .stderr_is(stderr);
}

#[test]
#[cfg(windows)]
fn test_cp_directory_into_itself_through_network_path() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("dir/file", "content");
    let target = format!(
        r"\\localhost\{}\dir\new",
        at.as_string().replacen(':', "$", 1)
    );
    if !Path::new(&target).parent().unwrap().exists() {
        println!("TEST SKIPPED: no access through the network path");
        return;
    }

    ucmd.args(&["-R", "dir", &target])
        .fails_with_code(1)
        .stderr_contains("cannot copy a directory, 'dir', into itself");
    assert_eq!(at.read("dir/new/file"), "content");
    assert!(!at.plus("dir/new/new").exists());
}

/// Test for preserving permissions when copying a directory.
#[cfg(all(not(windows), not(target_os = "freebsd"), not(target_os = "openbsd")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_copy_dir_preserve_permissions() {
    // Create a directory that has some non-default permissions.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d1");
    at.set_mode("d1", 0o0500);

    // Copy the directory, preserving those permissions.
    //
    //         preserve permissions (mode, ownership, timestamps)
    //            |    copy directories recursively
    //            |      |   from this source directory
    //            |      |    |   to this destination
    //            |      |    |     |
    //            V      V    V     V
    ucmd.args(&["-p", "-R", "d1", "d2"]).succeeds().no_output();
    assert!(at.dir_exists("d2"));

    // Assert that the permissions are preserved.
    let metadata1 = at.metadata("d1");
    let metadata2 = at.metadata("d2");
    assert_metadata_eq!(metadata1, metadata2);
}

/// cp should preserve attributes of subdirectories when copying recursively.
#[cfg(all(not(windows), not(target_os = "freebsd"), not(target_os = "openbsd")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_copy_dir_preserve_subdir_permissions() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a1");
    at.mkdir("a1/a2");
    // Use different permissions for a better test
    at.set_mode("a1/a2", 0o0555);
    at.set_mode("a1", 0o0777);

    ucmd.args(&["-p", "-r", "a1", "b1"]).succeeds().no_output();

    // Make sure everything is preserved
    assert!(at.dir_exists("b1"));
    assert!(at.dir_exists("b1/a2"));
    assert_metadata_eq!(at.metadata("a1"), at.metadata("b1"));
    assert_metadata_eq!(at.metadata("a1/a2"), at.metadata("b1/a2"));
}

/// cp should successfully copy a read-only source directory containing files.
/// Regression test: `build_dir` previously created the destination with the source's
/// read-only mode, causing EPERM when copying files into it.
#[cfg(all(not(windows), not(target_os = "freebsd"), not(target_os = "openbsd")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_copy_dir_preserve_readonly_source_with_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("src");
    at.write("src/file.txt", "hello");
    at.set_mode("src", 0o0555);

    ucmd.args(&["-p", "-r", "src", "dest"])
        .succeeds()
        .no_output();

    assert!(at.dir_exists("dest"));
    assert_eq!(at.read("dest/file.txt"), "hello");
    assert_metadata_eq!(at.metadata("src"), at.metadata("dest"));
}

/// Test for preserving permissions when copying a directory, even in
/// the face of an inaccessible file in that directory.
#[cfg(all(not(windows), not(target_os = "freebsd"), not(target_os = "openbsd")))]
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_copy_dir_preserve_permissions_inaccessible_file() {
    // Create a directory that has some non-default permissions and
    // contains an inaccessible file.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d1");
    at.touch("d1/f");
    at.set_mode("d1/f", 0);
    at.set_mode("d1", 0o0500);

    // Copy the directory, preserving those permissions. There should
    // be an error message that the file `d1/f` is inaccessible.
    //
    //         preserve permissions (mode, ownership, timestamps)
    //            |    copy directories recursively
    //            |      |   from this source directory
    //            |      |    |   to this destination
    //            |      |    |     |
    //            V      V    V     V
    ucmd.args(&["-p", "-R", "d1", "d2"])
        .fails_with_code(1)
        .stderr_only("cp: cannot open 'd1/f' for reading: permission denied\n");
    assert!(at.dir_exists("d2"));
    assert!(!at.file_exists("d2/f"));

    // Assert that the permissions are preserved.
    let metadata1 = at.metadata("d1");
    let metadata2 = at.metadata("d2");
    assert_metadata_eq!(metadata1, metadata2);
}

/// Test that copying file to itself with backup fails.
#[test]
fn test_same_file_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.args(&["--backup", "f", "f"])
        .fails()
        .stderr_only("cp: 'f' and 'f' are the same file\n");
    assert!(!at.file_exists("f~"));
}

/// Test that copying file to itself with forced backup succeeds.
#[cfg(not(windows))]
#[test]
fn test_same_file_force() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.args(&["--force", "f", "f"])
        .fails()
        .stderr_only("cp: 'f' and 'f' are the same file\n");
    assert!(!at.file_exists("f~"));
}

/// Test that copying file to itself with forced backup succeeds.
#[cfg(not(windows))]
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_same_file_force_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.args(&["--force", "--backup", "f", "f"])
        .succeeds()
        .no_output();
    assert!(at.file_exists("f~"));
}

/// Test for copying the contents of a FIFO as opposed to the FIFO object itself.
#[cfg(unix)]
#[uutests::wasi_ignore(NoFifo)]
#[test]
fn test_copy_contents_fifo() {
    let scenario = TestScenario::new(util_name!());
    let at = &scenario.fixtures;

    // Start the `cp` process, reading the contents of `fifo` and
    // writing to regular file `outfile`.
    at.mkfifo("fifo");
    let mut ucmd = scenario.ucmd();
    let child = ucmd
        .args(&["--copy-contents", "fifo", "outfile"])
        .run_no_wait();

    // Write some bytes to the `fifo`. We expect these bytes to get
    // copied through to `outfile`.
    std::fs::write(at.plus("fifo"), "foo").unwrap();

    // At this point the child process should have terminated
    // successfully with no output. The `outfile` should have the
    // contents of `fifo` copied into it.
    child.wait().unwrap().no_output().success();
    assert_eq!(at.read("outfile"), "foo");
}

#[cfg(target_os = "linux")]
#[cfg(not(wasi_runner))]
#[test]
fn test_reflink_never_sparse_always() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create a file and make it a large sparse file.
    //
    // On common Linux filesystems, setting the length to one megabyte
    // should cause the file to become a sparse file, but it depends
    // on the system.
    std::fs::File::create(at.plus("src"))
        .unwrap()
        .set_len(1024 * 1024)
        .unwrap();

    ucmd.args(&["--reflink=never", "--sparse=always", "src", "dest"])
        .succeeds()
        .no_output();
    at.file_exists("dest");

    let src_metadata = std::fs::metadata(at.plus("src")).unwrap();
    let dest_metadata = std::fs::metadata(at.plus("dest")).unwrap();
    assert_eq!(src_metadata.blocks(), dest_metadata.blocks());
    assert_eq!(dest_metadata.len(), 1024 * 1024);
}

/// Test for preserving attributes of a hard link in a directory.
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(any(target_os = "android", target_os = "openbsd")))]
fn test_preserve_hardlink_attributes_in_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    // The source directory tree.
    at.mkdir("src");
    at.touch("src/f");
    at.hard_link("src/f", "src/link");

    // The destination directory tree.
    //
    // The file `f` already exists, but the `link` does not.
    at.mkdir_all("dest/src");
    at.touch("dest/src/f");

    ucmd.args(&["-a", "src", "dest"]).succeeds().no_output();

    // The hard link should now appear in the destination directory tree.
    //
    // A hard link should have the same inode as the target file.
    at.file_exists("dest/src/link");
    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    assert_eq!(
        at.metadata("dest/src/f").ino(),
        at.metadata("dest/src/link").ino()
    );
}

/// Without `--preserve=links`, `-R` copies hard links as separate files.
#[test]
#[cfg(unix)]
fn test_cp_recursive_copies_hardlinks_as_separate_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("src");
    at.write("src/f", "x");
    at.hard_link("src/f", "src/link");

    ucmd.args(&["-R", "src", "dest"]).succeeds().no_output();

    assert_ne!(at.metadata("dest/f").ino(), at.metadata("dest/link").ino());
    assert_eq!(at.read("dest/link"), "x");
}

#[test]
#[cfg(not(any(windows, target_os = "android")))]
fn test_hard_link_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    at.touch("dest");
    ucmd.args(&["-f", "--link", "src", "dest"])
        .succeeds()
        .no_output();
    #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
    assert_eq!(at.metadata("src").ino(), at.metadata("dest").ino());
}

#[test]
#[cfg(not(windows))]
fn test_symbolic_link_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    at.touch("dest");
    ucmd.args(&["-f", "--symbolic-link", "src", "dest"])
        .succeeds()
        .no_output();
    assert_eq!(
        std::fs::read_link(at.plus("dest")).unwrap(),
        Path::new("src")
    );
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_src_base_dot() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("x");
    at.mkdir("y");
    ts.ucmd()
        .current_dir(at.plus("y"))
        .args(&["--verbose", "-r", "../x/.", "."])
        .succeeds()
        .no_output();
    assert!(!at.dir_exists("y/x"));
}

#[cfg(target_os = "linux")]
fn non_utf8_name(suffix: &str) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    let mut name = OsString::from_vec(vec![0xff, 0xff]);
    name.push(suffix);
    name
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_non_utf8_src() {
    let (at, mut ucmd) = at_and_ucmd!();
    let src = non_utf8_name("src");
    std::fs::File::create(at.plus(&src)).unwrap();
    ucmd.args(&[src, "dest".into()]).succeeds().no_output();
    assert!(at.file_exists("dest"));
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_non_utf8_dest() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dest = non_utf8_name("dest");
    ucmd.args(&[TEST_HELLO_WORLD_SOURCE.as_ref(), &*dest])
        .succeeds()
        .no_output();
    assert!(at.file_exists(dest));
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_non_utf8_target() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dest = non_utf8_name("dest");
    at.mkdir(&dest);
    ucmd.args(&["-t".as_ref(), &*dest, TEST_HELLO_WORLD_SOURCE.as_ref()])
        .succeeds()
        .no_output();
    let mut copied_file = PathBuf::from(dest);
    copied_file.push(TEST_HELLO_WORLD_SOURCE);
    assert!(at.file_exists(copied_file));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(windows))]
fn test_cp_archive_on_directory_ending_dot() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.mkdir("dir2");
    at.touch("dir1/file");
    ucmd.args(&["-a", "dir1/.", "dir2"]).succeeds();
    assert!(at.file_exists("dir2/file"));
}

#[uutests::wasi_ignore(DebugReportsUnsupported)]
#[test]
#[cfg(any(windows, target_vendor = "apple", target_os = "linux"))]
fn test_cp_debug_default() {
    #[cfg(target_vendor = "apple")]
    let expected = "copy offload: unknown, reflink: unsupported, sparse detection: unsupported\n";
    #[cfg(target_os = "linux")]
    let expected = "copy offload: unknown, reflink: unsupported, sparse detection: no\n";
    #[cfg(windows)]
    let expected =
        "copy offload: unsupported, reflink: unsupported, sparse detection: unsupported\n";

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");

    ts.ucmd()
        .arg("--debug")
        .arg("a")
        .arg("b")
        .succeeds()
        .stdout_contains(expected);
}

#[uutests::wasi_ignore(DebugReportsUnsupported)]
#[test]
#[cfg(any(windows, target_vendor = "apple", target_os = "linux"))]
fn test_cp_debug_multiple_default() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let dir = "dir";
    at.touch("a");
    at.touch("b");
    at.mkdir(dir);

    let result = ts
        .ucmd()
        .arg("--debug")
        .arg("a")
        .arg("b")
        .arg(dir)
        .succeeds();

    #[cfg(target_vendor = "apple")]
    let expected = "copy offload: unknown, reflink: unsupported, sparse detection: unsupported";
    #[cfg(target_os = "linux")]
    let expected = "copy offload: unknown, reflink: unsupported, sparse detection: no";
    #[cfg(windows)]
    let expected = "copy offload: unsupported, reflink: unsupported, sparse detection: unsupported";

    // two files, two occurrences
    assert_eq!(result.stdout_str().matches(expected).count(), 2);
}

#[cfg(target_os = "linux")]
#[cfg(not(wasi_runner))]
#[rstest]
#[case::sparse_always(
    &["--sparse=always"],
    "copy offload: avoided, reflink: unsupported, sparse detection: zeros"
)]
#[case::sparse_always_reflink_never(
    &["--sparse=always", "--reflink=never"],
    "copy offload: avoided, reflink: no, sparse detection: zeros"
)]
#[case::sparse_always_reflink_auto(
    &["--sparse=always", "--reflink=auto"],
    "copy offload: avoided, reflink: unsupported, sparse detection: zeros"
)]
#[case::sparse_never(
    &["--sparse=never"],
    "copy offload: avoided, reflink: no, sparse detection: no"
)]
fn test_cp_debug_empty_file(#[case] args: &[&str], #[case] expected: &str) {
    let ts = TestScenario::new(util_name!());
    ts.fixtures.touch("a");

    ts.ucmd()
        .arg("--debug")
        .args(args)
        .arg("a")
        .arg("b")
        .succeeds()
        .stdout_contains(expected);
}

#[test]
fn test_cp_debug_no_update() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");
    at.touch("b");
    ts.ucmd()
        .arg("--debug")
        .arg("--update=none")
        .arg("a")
        .arg("b")
        .succeeds()
        .stdout_contains("skipped 'b'");
}

#[uutests::wasi_ignore(DebugReportsUnsupported)]
#[test]
fn test_cp_debug_sparse_auto() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");

    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    ts.ucmd()
        .arg("--debug")
        .arg("--sparse=auto")
        .arg("a")
        .arg("b")
        .succeeds();

    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        #[cfg(target_vendor = "apple")]
        let expected = "copy offload: unknown, reflink: unsupported, sparse detection: unsupported";
        #[cfg(target_os = "linux")]
        let expected = "copy offload: unknown, reflink: unsupported, sparse detection: no";

        ts.ucmd()
            .arg("--debug")
            .arg("--sparse=auto")
            .arg("a")
            .arg("b")
            .succeeds()
            .stdout_contains(expected);
    }
}

#[uutests::wasi_ignore(DebugReportsUnsupported)]
#[test]
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn test_cp_debug_reflink_auto() {
    #[cfg(target_vendor = "apple")]
    let expected = "copy offload: unknown, reflink: unsupported, sparse detection: unsupported";
    #[cfg(target_os = "linux")]
    let expected = "copy offload: unknown, reflink: unsupported, sparse detection: no";

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");

    ts.ucmd()
        .arg("--debug")
        .arg("--reflink=auto")
        .arg("a")
        .arg("b")
        .succeeds()
        .stdout_contains(expected);
}

#[test]
fn test_cp_only_source_no_target() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("a");
    ts.ucmd().arg("a").fails().stderr_contains(format!(
        "missing destination file operand after {}",
        "a".quote()
    ));
}

#[test]
fn test_cp_dest_no_permissions() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch("valid.txt");
    at.touch("invalid_perms.txt");
    at.set_readonly("invalid_perms.txt");

    ts.ucmd()
        .args(&["valid.txt", "invalid_perms.txt"])
        .fails()
        .stderr_contains("invalid_perms.txt")
        .stderr_contains("denied");
}

/// Test readonly destination behavior with reflink options
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
#[cfg(not(wasi_runner))]
#[test]
fn test_cp_readonly_dest_with_reflink() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("source.txt", "source content");
    at.write("readonly_dest_auto.txt", "original content");
    at.write("readonly_dest_always.txt", "original content");
    at.set_readonly("readonly_dest_auto.txt");
    at.set_readonly("readonly_dest_always.txt");

    // Test reflink=auto
    ts.ucmd()
        .args(&["--reflink=auto", "source.txt", "readonly_dest_auto.txt"])
        .fails()
        .stderr_contains("readonly_dest_auto.txt");

    // Test reflink=always
    ts.ucmd()
        .args(&["--reflink=always", "source.txt", "readonly_dest_always.txt"])
        .fails()
        .stderr_contains("readonly_dest_always.txt");

    assert_eq!(at.read("readonly_dest_auto.txt"), "original content");
    assert_eq!(at.read("readonly_dest_always.txt"), "original content");
}

/// Test readonly destination behavior in recursive directory copy
#[test]
fn test_cp_readonly_dest_recursive() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("source_dir");
    at.mkdir("dest_dir");
    at.write("source_dir/file.txt", "source content");
    at.write("dest_dir/file.txt", "original content");
    at.set_readonly("dest_dir/file.txt");

    ts.ucmd().args(&["-r", "source_dir", "dest_dir"]).succeeds();

    assert_eq!(at.read("dest_dir/file.txt"), "original content");
}

/// Test copying to readonly file when another file exists
#[test]
fn test_cp_readonly_dest_with_existing_file() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("source.txt", "source content");
    at.write("readonly_dest.txt", "original content");
    at.write("other_file.txt", "other content");
    at.set_readonly("readonly_dest.txt");

    ts.ucmd()
        .args(&["source.txt", "readonly_dest.txt"])
        .fails()
        .stderr_contains("readonly_dest.txt")
        .stderr_contains("denied");

    assert_eq!(at.read("readonly_dest.txt"), "original content");
    assert_eq!(at.read("other_file.txt"), "other content");
}

/// Test readonly source file (should work fine)
#[test]
fn test_cp_readonly_source() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("readonly_source.txt", "source content");
    at.write("dest.txt", "dest content");
    at.set_readonly("readonly_source.txt");

    ts.ucmd()
        .args(&["readonly_source.txt", "dest.txt"])
        .succeeds();

    assert_eq!(at.read("dest.txt"), "source content");
}

/// Test readonly source and destination (should fail)
#[test]
fn test_cp_readonly_source_and_dest() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write("readonly_source.txt", "source content");
    at.write("readonly_dest.txt", "original content");
    at.set_readonly("readonly_source.txt");
    at.set_readonly("readonly_dest.txt");

    ts.ucmd()
        .args(&["readonly_source.txt", "readonly_dest.txt"])
        .fails()
        .stderr_contains("readonly_dest.txt")
        .stderr_contains("denied");

    assert_eq!(at.read("readonly_dest.txt"), "original content");
}

#[test]
#[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
fn test_cp_attributes_only() {
    let (at, mut ucmd) = at_and_ucmd!();
    let a = "file_a";
    let b = "file_b";
    let mode_a = 0o0500;
    let mode_b = 0o0777;

    at.write(a, "a");
    at.write(b, "b");
    at.set_mode(a, mode_a);
    at.set_mode(b, mode_b);

    let mode_a = at.metadata(a).mode();
    let mode_b = at.metadata(b).mode();

    // --attributes-only doesn't do anything without other attribute preservation flags
    ucmd.arg("--attributes-only")
        .arg(a)
        .arg(b)
        .succeeds()
        .no_output();

    assert_eq!("a", at.read(a));
    assert_eq!("b", at.read(b));
    assert_eq!(mode_a, at.metadata(a).mode());
    assert_eq!(mode_b, at.metadata(b).mode());
}

#[test]
fn test_cp_attr_only_copy_mode_preserves_contents() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("source", "source data");
    at.write("dest", "keep this");

    let options = cp::Options {
        copy_mode: cp::CopyMode::AttrOnly,
        ..cp::Options::default()
    };
    cp::copy(&[at.plus("source")], &at.plus("dest"), &options).unwrap();

    assert_eq!(at.read("dest"), "keep this");
}

#[rstest]
#[case::empty_template("")]
#[case::nonempty_template("template contents")]
fn test_cp_update_attributes_only(#[case] template: &str) {
    use filetime::{FileTime, set_file_mtime};

    let (at, mut ucmd) = at_and_ucmd!();
    let src_time = FileTime::from_unix_time(1_600_003_600, 0);
    let dest_time = FileTime::from_unix_time(1_600_000_000, 0);
    at.write("template", template);
    at.write("document", "keep this");
    set_file_mtime(at.plus("template"), src_time).unwrap();
    set_file_mtime(at.plus("document"), dest_time).unwrap();

    ucmd.args(&[
        "-u",
        "--attributes-only",
        "--preserve=timestamps",
        "template",
        "document",
    ])
    .succeeds()
    .no_output();

    assert_eq!(at.read("document"), "keep this");
    assert_eq!(
        FileTime::from_last_modification_time(&at.metadata("document")),
        src_time
    );
}

#[test]
fn test_cp_update_attributes_only_missing_destination() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("template", "template contents");

    ucmd.args(&["-u", "--attributes-only", "template", "new"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("new"), "");
}

#[test]
fn test_cp_remove_destination_attributes_only_regular_file() {
    use filetime::{FileTime, set_file_mtime};

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("template", "template contents");
    at.write("document", "old contents");
    #[cfg(unix)]
    let old_document = at.open("document");
    let src_time = FileTime::from_unix_time(1_600_003_600, 0);
    set_file_mtime(at.plus("template"), src_time).unwrap();

    ucmd.args(&[
        "--remove-destination",
        "--attributes-only",
        "--preserve=timestamps",
        "template",
        "document",
    ])
    .succeeds()
    .no_output();

    assert_eq!(at.read("document"), "");
    #[cfg(unix)]
    assert_eq!(
        std::io::read_to_string(old_document).unwrap(),
        "old contents"
    );
    assert_eq!(
        FileTime::from_last_modification_time(&at.metadata("document")),
        src_time
    );
}

#[test]
#[cfg(unix)]
fn test_cp_attributes_only_dest_open_error() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("s.txt", "hi");
    ucmd.args(&["--attributes-only", "s.txt", "/dev/null/n.txt"])
        .fails_with_code(1)
        .stderr_contains("cp: cannot create regular file '/dev/null/n.txt'");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_cannot_create_regular_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source.txt", "hello");
    ucmd.arg("source.txt")
        .arg("/dev/null/n.txt")
        .fails_with_code(1)
        .stderr_contains("cp: cannot create regular file '/dev/null/n.txt'");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_cannot_create_regular_file_attributes_only() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source.txt", "hello");
    ucmd.args(&["--attributes-only", "source.txt", "/dev/null/n.txt"])
        .fails_with_code(1)
        .stderr_only("cp: cannot create regular file '/dev/null/n.txt': Not a directory\n");
}

#[test]
fn test_cp_attributes_only_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "a";

    at.touch(file);

    ucmd.arg("--attributes-only")
        .arg(file)
        .arg(file)
        .fails_with_code(1)
        .stderr_contains(format!("'{file}' and '{file}' are the same file"));
}

#[test]
fn test_cp_attributes_only_same_file_dot_path() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "a";

    at.touch(file);

    ucmd.arg("--attributes-only")
        .arg(file)
        .arg("./a")
        .fails_with_code(1)
        .stderr_contains(format!("'{file}' and './{file}' are the same file"));
}

#[test]
fn test_cp_seen_file() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("a");
    at.mkdir("b");
    at.mkdir("c");
    at.write("a/f", "a");
    at.write("b/f", "b");

    let result = ts.ucmd().arg("a/f").arg("b/f").arg("c").fails();
    #[cfg(not(unix))]
    assert!(
        result
            .stderr_str()
            .contains("will not overwrite just-created 'c\\f' with 'b/f'")
    );
    #[cfg(unix)]
    assert!(
        result
            .stderr_str()
            .contains("will not overwrite just-created 'c/f' with 'b/f'")
    );

    assert!(at.plus("c").join("f").exists());

    ts.ucmd()
        .arg("--backup=numbered")
        .arg("a/f")
        .arg("b/f")
        .arg("c")
        .succeeds();
    assert!(at.plus("c").join("f").exists());
    assert!(at.plus("c").join("f.~1~").exists());
}

#[test]
fn test_cp_path_ends_with_terminator() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("a");
    ts.ucmd().arg("-r").arg("-T").arg("a").arg("e/").succeeds();
}

#[test]
fn test_cp_no_such() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch("b");
    ts.ucmd()
        .arg("b")
        .arg("no-such/")
        .fails()
        .stderr_is("cp: 'no-such/' is not a directory\n");
}

#[cfg(not(windows))]
#[rstest]
#[case::recursive(&["-r", "dir", "no-such/dir"])]
#[case::archive(&["-a", "dir", "no-such/dir"])]
#[case::no_target_directory(&["-rT", "dir", "no-such/dir"])]
fn test_cp_recursive_missing_target_parent(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(args)
        .fails()
        .stderr_only("cp: cannot create directory 'no-such/dir': No such file or directory\n");
}

#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "netbsd"
))]
#[uutests::wasi_ignore(AbsoluteHostTmpdirOutsideGuestRoot)]
#[test]
fn test_acl_preserve() {
    use std::process::Command;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let path1 = "a";
    let path2 = "b";
    let file = "a/file";
    let file_target = "b/file";
    at.mkdir(path1);
    at.mkdir(path2);
    at.touch(file);

    let path1 = at.plus_as_string(path1);
    // calling the command directly. xattr requires some dev packages to be installed
    // and it adds a complex dependency just for a test
    match Command::new("setfacl")
        .args(["-m", "group::rwx", &path1])
        .status()
        .map(|status| status.code())
    {
        Ok(Some(0)) => {}
        Ok(_) => {
            println!("test skipped: setfacl failed");
            return;
        }
        Err(e) => {
            println!("test skipped: setfacl failed with {e}");
            return;
        }
    }

    let path = at.plus_as_string(file);
    scene.ucmd().args(&["-p", &path, path2]).succeeds();

    assert!(compare_xattrs(file, file_target));
}

/// Layout of the source file copied by `test_cp_debug_sparse_source`.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[derive(Clone, Copy)]
enum SparseSource {
    /// No data at all, only a hole of 10000 bytes.
    OnlyHole,
    /// "hello" followed by a hole up to four pages.
    DataThenHole,
    /// A hole of four pages followed by "hello".
    HoleThenData,
    /// "hello" extended to 400 bytes, too small to hold a hole.
    UnderOneBlock,
    /// "hello" followed by that many explicitly written zeros.
    DataThenZeros(usize),
    /// Four pages of explicitly written zeros followed by "hello".
    ZerosThenData,
}

/// What the destination's allocated blocks must look like after the copy.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[derive(Clone, Copy)]
enum DestBlocks {
    Unchecked,
    SameAsSource,
    OneBlock,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[rstest]
#[case::default_only_hole(
    SparseSource::OnlyHole,
    &[],
    "copy offload: unknown, reflink: unsupported, sparse detection: SEEK_HOLE",
    DestBlocks::SameAsSource
)]
#[case::default_hole_then_data(
    SparseSource::HoleThenData,
    &[],
    "copy offload: yes, reflink: unsupported, sparse detection: SEEK_HOLE",
    DestBlocks::SameAsSource
)]
#[case::default_under_one_block(
    SparseSource::UnderOneBlock,
    &["--reflink=auto", "--sparse=auto"],
    "copy offload: yes, reflink: unsupported, sparse detection: no",
    DestBlocks::Unchecked
)]
#[case::default_data_then_zeros(
    SparseSource::DataThenZeros(10000),
    &[],
    "copy offload: yes, reflink: unsupported, sparse detection: no",
    DestBlocks::Unchecked
)]
#[case::reflink_never_only_hole(
    SparseSource::OnlyHole,
    &["--reflink=never"],
    "copy offload: unknown, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::SameAsSource
)]
#[case::reflink_never_data_then_hole(
    SparseSource::DataThenHole,
    &["--reflink=never"],
    "copy offload: avoided, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::SameAsSource
)]
#[case::reflink_never_under_one_block(
    SparseSource::UnderOneBlock,
    &["--reflink=never"],
    "copy offload: avoided, reflink: no, sparse detection: no",
    DestBlocks::Unchecked
)]
#[case::reflink_never_data_then_zeros(
    SparseSource::DataThenZeros(1000),
    &["--reflink=never"],
    "copy offload: avoided, reflink: no, sparse detection: no",
    DestBlocks::Unchecked
)]
#[case::sparse_always_zeros_then_data(
    SparseSource::ZerosThenData,
    &["--sparse=always"],
    "copy offload: avoided, reflink: unsupported, sparse detection: zeros",
    DestBlocks::OneBlock
)]
#[case::reflink_never_sparse_always_only_hole(
    SparseSource::OnlyHole,
    &["--reflink=never", "--sparse=always"],
    "copy offload: unknown, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::Unchecked
)]
#[case::reflink_never_sparse_always_data_then_hole(
    SparseSource::DataThenHole,
    &["--reflink=never", "--sparse=always"],
    "copy offload: avoided, reflink: no, sparse detection: SEEK_HOLE + zeros",
    DestBlocks::SameAsSource
)]
#[case::reflink_never_sparse_always_data_then_zeros(
    SparseSource::DataThenZeros(10000),
    &["--reflink=never", "--sparse=always"],
    "copy offload: avoided, reflink: no, sparse detection: zeros",
    DestBlocks::OneBlock
)]
#[case::reflink_never_sparse_always_zeros_then_data(
    SparseSource::ZerosThenData,
    &["--reflink=never", "--sparse=always"],
    "copy offload: avoided, reflink: no, sparse detection: zeros",
    DestBlocks::OneBlock
)]
#[case::reflink_never_sparse_never_only_hole(
    SparseSource::OnlyHole,
    &["--reflink=never", "--sparse=never"],
    "copy offload: unknown, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::Unchecked
)]
#[case::reflink_never_sparse_never_hole_then_data(
    SparseSource::HoleThenData,
    &["--reflink=never", "--sparse=never"],
    "copy offload: avoided, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::Unchecked
)]
#[case::sparse_never_only_hole(
    SparseSource::OnlyHole,
    &["--reflink=auto", "--sparse=never"],
    "copy offload: unknown, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::Unchecked
)]
#[case::sparse_never_hole_then_data(
    SparseSource::HoleThenData,
    &["--reflink=auto", "--sparse=never"],
    "copy offload: avoided, reflink: no, sparse detection: SEEK_HOLE",
    DestBlocks::Unchecked
)]
#[case::sparse_never_under_one_block(
    SparseSource::UnderOneBlock,
    &["--reflink=auto", "--sparse=never"],
    "copy offload: avoided, reflink: no, sparse detection: no",
    DestBlocks::Unchecked
)]
#[case::sparse_never_data_then_zeros(
    SparseSource::DataThenZeros(10000),
    &["--reflink=auto", "--sparse=never"],
    "copy offload: avoided, reflink: no, sparse detection: no",
    DestBlocks::Unchecked
)]
#[cfg(not(wasi_runner))]
fn test_cp_debug_sparse_source(
    #[case] source: SparseSource,
    #[case] args: &[&str],
    #[case] expected: &str,
    #[case] dest_blocks: DestBlocks,
) {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let four_pages = rustix::param::page_size() as u64 * 4;
    let set_len = |len: u64| {
        std::fs::OpenOptions::new()
            .write(true)
            .open(at.plus("a"))
            .unwrap()
            .set_len(len)
            .unwrap();
    };

    match source {
        SparseSource::OnlyHole => {
            at.touch("a");
            set_len(10000);
        }
        SparseSource::DataThenHole => {
            at.write("a", "hello");
            set_len(four_pages);
        }
        SparseSource::HoleThenData => {
            at.touch("a");
            set_len(four_pages);
            at.append_bytes("a", b"hello");
        }
        SparseSource::UnderOneBlock => {
            at.write("a", "hello");
            set_len(400);
        }
        SparseSource::DataThenZeros(count) => {
            at.write("a", "hello");
            at.append_bytes("a", &vec![0; count]);
        }
        SparseSource::ZerosThenData => {
            at.write_bytes("a", &vec![0; 4096 * 4]);
            at.append_bytes("a", b"hello");
        }
    }

    ts.ucmd()
        .arg("--debug")
        .args(args)
        .arg("a")
        .arg("b")
        .succeeds()
        .stdout_contains(expected);

    let dest_metadata = std::fs::metadata(at.plus("b")).unwrap();
    match dest_blocks {
        DestBlocks::Unchecked => {}
        DestBlocks::SameAsSource => assert_eq!(
            std::fs::metadata(at.plus("a")).unwrap().blocks(),
            dest_metadata.blocks()
        ),
        DestBlocks::OneBlock => {
            assert_eq!(dest_metadata.blocks(), dest_metadata.blksize() / 512);
        }
    }
}

#[cfg(target_os = "linux")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest]
#[case::sparse_always_sparse(
    "/sys/kernel/profiling",
    &["--sparse=always"],
    "copy offload: avoided, reflink: unsupported, sparse detection: SEEK_HOLE + zeros"
)]
#[case::default_sparse(
    "/sys/kernel/profiling",
    &[],
    "copy offload: unsupported, reflink: unsupported, sparse detection: SEEK_HOLE"
)]
#[case::sparse_never_zero_sized(
    "/proc/version",
    &["--sparse=never"],
    "copy offload: avoided, reflink: no, sparse detection: no"
)]
#[case::default_zero_sized(
    "/proc/version",
    &[],
    "copy offload: unsupported, reflink: unsupported, sparse detection: no"
)]
fn test_cp_debug_virtual_file(#[case] source: &str, #[case] args: &[&str], #[case] expected: &str) {
    let ts = TestScenario::new(util_name!());

    // /sys/kernel/profiling has been around since 2008, but a kernel built
    // without profiling support (e.g. WSL) lacks it
    if !ts.fixtures.file_exists(source) {
        println!("test skipped: {source} does not exist");
        return;
    }

    ts.ucmd()
        .arg("--debug")
        .args(args)
        .arg(source)
        .arg("b")
        .succeeds()
        .stdout_contains(expected);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_default_virtual_file() {
    // This file has existed at least since 2008, so we assume that it is present on "all" Linux kernels.
    // https://www.kernel.org/doc/Documentation/ABI/testing/sysfs-profiling

    let ts = TestScenario::new(util_name!());

    // in case the kernel was not built with profiling support, e.g. WSL
    if !ts.fixtures.file_exists("/sys/kernel/profiling") {
        println!("test skipped: /sys/kernel/profiling does not exist");
        return;
    }

    let at = &ts.fixtures;
    ts.ucmd().arg("/sys/kernel/profiling").arg("b").succeeds();

    let dest_size = std::fs::metadata(at.plus("b"))
        .expect("Metadata of copied file cannot be read")
        .size();
    assert!(dest_size > 0);
}
// A file that stats as zero-sized but still returns data (/proc entries)
// is probed for content by reading from it. The copy reuses that same
// descriptor, so it has to start over at offset 0 -- otherwise everything
// the probe consumed is dropped and the destination ends up empty. The
// --debug tests above only look at the reported strategy, not the bytes.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_zero_sized_virtual_file_contents() {
    let expected = std::fs::read_to_string("/proc/version").unwrap();
    assert!(!expected.is_empty());

    for extra in [
        &[][..],
        &["--sparse=never"],
        &["--sparse=always"],
        &["--sparse=auto"],
        &["--reflink=never"],
        &["--reflink=never", "--sparse=always"],
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        ucmd.args(extra)
            .args(&["/proc/version", "copied"])
            .succeeds()
            .no_output();
        assert_eq!(at.read("copied"), expected, "with {extra:?}");
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_cp_force_remove_destination_attributes_only_with_symlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("file1", "1");
    at.write("file2", "2");
    at.symlink_file("file1", "sym1");

    scene
        .ucmd()
        .args(&[
            "-a",
            "--remove-destination",
            "--attributes-only",
            "sym1",
            "file2",
        ])
        .succeeds();

    assert!(
        at.symlink_exists("file2"),
        "file2 is not a symbolic link as expected"
    );

    assert_eq!(
        at.read("file1"),
        at.read("file2"),
        "Contents of file1 and file2 do not match"
    );
}

#[test]
fn test_cp_attributes_only_preserves_symlink_with_missing_destination() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("target", "file contents");
    at.relative_symlink_file("target", "source");

    ucmd.args(&["-P", "--attributes-only", "source", "dest"])
        .succeeds()
        .no_output();

    assert!(at.is_symlink("dest"));
    assert_eq!(at.read_symlink("dest"), "target");
}

#[test]
fn test_cp_no_dereference_attributes_only_with_symlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("file1", "1");
    at.write("file2", "2");
    at.write("file2.exp", "2");
    at.symlink_file("file1", "sym1");

    let result = scene
        .ucmd()
        .args(&["--no-dereference", "--attributes-only", "sym1", "file2"])
        .fails();

    assert_eq!(result.code(), 1, "cp command did not fail");

    assert_eq!(
        at.read("file2"),
        at.read("file2.exp"),
        "file2 content does not match expected"
    );
}
/// contains the test for cp when the source and destination points to the same file
#[cfg(all(unix, not(target_os = "android")))]
#[cfg(test)]
mod same_file {

    use std::os::unix::fs::MetadataExt;
    use uutests::util::TestScenario;
    use uutests::util_name;

    const FILE_NAME: &str = "foo";
    const SYMLINK_NAME: &str = "symlink";
    const CONTENTS: &str = "abcd";

    // the following tests tries to copy a file to the symlink of the same file with
    // various options
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink() {
        for option in ["-d", "-f", "-df"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, SYMLINK_NAME])
                .fails()
                .stderr_contains("'foo' and 'symlink' are the same file");
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[test]
    fn test_same_file_from_file_to_symlink_with_rem_option() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        scene
            .ucmd()
            .args(&["--rem", FILE_NAME, SYMLINK_NAME])
            .succeeds();
        assert!(at.file_exists(SYMLINK_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink_with_backup_option() {
        for option in ["-b", "-bd", "-bf", "-bdf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "symlink~";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, SYMLINK_NAME])
                .succeeds();
            assert!(at.symlink_exists(backup));
            assert_eq!(FILE_NAME, at.resolve_link(backup));
            assert!(at.file_exists(SYMLINK_NAME));
            assert_eq!(at.read(SYMLINK_NAME), CONTENTS);
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink_with_link_option() {
        for option in ["-l", "-dl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, SYMLINK_NAME])
                .fails()
                .stderr_contains("cp: cannot create hard link 'symlink' to 'foo'");
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink_with_options_link_and_force() {
        for option in ["-fl", "-dfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(SYMLINK_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink_with_options_backup_and_link() {
        for option in ["-bl", "-bdl", "-bfl", "-bdfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "symlink~";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(SYMLINK_NAME));
            assert!(at.symlink_exists(backup));
            assert_eq!(FILE_NAME, at.resolve_link(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink_with_options_symlink() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        scene
            .ucmd()
            .args(&["-s", FILE_NAME, SYMLINK_NAME])
            .fails()
            .stderr_contains("cp: cannot create symlink 'symlink' to 'foo'");
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_symlink_with_options_symlink_and_force() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        scene
            .ucmd()
            .args(&["-sf", FILE_NAME, SYMLINK_NAME])
            .succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }
    // the following tests tries to copy a symlink to the file that symlink points to with
    // various options
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_file() {
        for option in ["-d", "-f", "-df", "--rem"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, SYMLINK_NAME, FILE_NAME])
                .fails()
                .stderr_contains("'symlink' and 'foo' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_file_with_option_backup() {
        for option in ["-b", "-bf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, SYMLINK_NAME, FILE_NAME])
                .fails()
                .stderr_contains("'symlink' and 'foo' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_file_with_option_backup_without_deref() {
        for option in ["-bd", "-bdf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "foo~";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, SYMLINK_NAME, FILE_NAME])
                .succeeds();
            assert!(at.file_exists(backup));
            assert!(at.symlink_exists(FILE_NAME));
            // this doesn't makes sense but this is how gnu does it
            assert_eq!(FILE_NAME, at.resolve_link(FILE_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(at.read(backup), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_file_with_options_link() {
        for option in ["-l", "-dl", "-fl", "-bl", "-bfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, SYMLINK_NAME, FILE_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_file_with_option_symlink() {
        for option in ["-s", "-sf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            scene
                .ucmd()
                .args(&[option, SYMLINK_NAME, FILE_NAME])
                .fails()
                .stderr_contains("'symlink' and 'foo' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    // the following tests tries to copy a file to the same file with various options
    #[test]
    fn test_same_file_from_file_to_file() {
        for option in ["-d", "-f", "-df", "--rem"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, FILE_NAME])
                .fails()
                .stderr_contains("'foo' and 'foo' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }
    #[test]
    fn test_same_file_from_file_to_file_with_backup() {
        for option in ["-b", "-bd"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, FILE_NAME])
                .fails()
                .stderr_contains("'foo' and 'foo' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_file_with_options_backup_and_no_deref() {
        for option in ["-bf", "-bdf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "foo~";
            at.write(FILE_NAME, CONTENTS);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, FILE_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(at.read(backup), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[rstest::rstest]
    #[case::simple(&["-bf"], "foo~")]
    #[case::no_deref(&["-bdf"], "foo~")]
    #[case::numbered(&["--backup=numbered", "-f"], "foo.~1~")]
    fn test_same_file_read_only_with_options_backup_and_force(
        #[case] args: &[&str],
        #[case] backup: &str,
    ) {
        let (at, mut ucmd) = uutests::at_and_ucmd!();
        at.write(FILE_NAME, CONTENTS);
        at.set_readonly(FILE_NAME);
        ucmd.args(args)
            .args(&[FILE_NAME, FILE_NAME])
            .succeeds()
            .no_output();
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(at.read(backup), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_file_with_options_link() {
        for option in ["-l", "-dl", "-fl", "-dfl", "-bl", "-bdl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "foo~";
            at.write(FILE_NAME, CONTENTS);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, FILE_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(!at.file_exists(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_file_with_options_link_and_backup_and_force() {
        for option in ["-bfl", "-bdfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "foo~";
            at.write(FILE_NAME, CONTENTS);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, FILE_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(at.read(backup), CONTENTS);
        }
    }

    #[test]
    fn test_same_file_from_file_to_file_with_options_symlink() {
        for option in ["-s", "-sf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            at.write(FILE_NAME, CONTENTS);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, FILE_NAME])
                .fails()
                .stderr_contains("'foo' and 'foo' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    // the following tests tries to copy a symlink that points to a file to a symlink
    // that points to the same file with various options
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_no_deref() {
        for option in ["-d", "-df"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let symlink1 = "sl1";
            let symlink2 = "sl2";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, symlink1);
            at.symlink_file(FILE_NAME, symlink2);
            scene.ucmd().args(&[option, symlink1, symlink2]).succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(FILE_NAME, at.resolve_link(symlink1));
            assert_eq!(FILE_NAME, at.resolve_link(symlink2));
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_force() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let symlink1 = "sl1";
        let symlink2 = "sl2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, symlink1);
        at.symlink_file(FILE_NAME, symlink2);
        scene
            .ucmd()
            .args(&["-f", symlink1, symlink2])
            .fails()
            .stderr_contains("'sl1' and 'sl2' are the same file");
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(FILE_NAME, at.resolve_link(symlink1));
        assert_eq!(FILE_NAME, at.resolve_link(symlink2));
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_rem() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let symlink1 = "sl1";
        let symlink2 = "sl2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, symlink1);
        at.symlink_file(FILE_NAME, symlink2);
        scene.ucmd().args(&["--rem", symlink1, symlink2]).succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(FILE_NAME, at.resolve_link(symlink1));
        assert!(at.file_exists(symlink2));
        assert_eq!(at.read(symlink2), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_backup() {
        for option in ["-b", "-bf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let symlink1 = "sl1";
            let symlink2 = "sl2";
            let backup = "sl2~";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, symlink1);
            at.symlink_file(FILE_NAME, symlink2);
            scene.ucmd().args(&[option, symlink1, symlink2]).succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(FILE_NAME, at.resolve_link(symlink1));
            assert!(at.file_exists(symlink2));
            assert_eq!(at.read(symlink2), CONTENTS);
            assert_eq!(FILE_NAME, at.resolve_link(backup));
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_backup_and_no_deref() {
        for option in ["-bd", "-bdf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let symlink1 = "sl1";
            let symlink2 = "sl2";
            let backup = "sl2~";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, symlink1);
            at.symlink_file(FILE_NAME, symlink2);
            scene.ucmd().args(&[option, symlink1, symlink2]).succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(FILE_NAME, at.resolve_link(symlink1));
            assert_eq!(FILE_NAME, at.resolve_link(symlink2));
            assert_eq!(FILE_NAME, at.resolve_link(backup));
        }
    }
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_link() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let symlink1 = "sl1";
        let symlink2 = "sl2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, symlink1);
        at.symlink_file(FILE_NAME, symlink2);
        scene
            .ucmd()
            .args(&["-l", symlink1, symlink2])
            .fails()
            .stderr_contains("cannot create hard link 'sl2' to 'sl1'");
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(FILE_NAME, at.resolve_link(symlink1));
        assert_eq!(FILE_NAME, at.resolve_link(symlink2));
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_force_link() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let symlink1 = "sl1";
        let symlink2 = "sl2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, symlink1);
        at.symlink_file(FILE_NAME, symlink2);
        scene.ucmd().args(&["-fl", symlink1, symlink2]).succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(FILE_NAME, at.resolve_link(symlink1));
        assert!(at.file_exists(symlink2));
        assert_eq!(at.read(symlink2), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_backup_and_link() {
        for option in ["-bl", "-bfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let symlink1 = "sl1";
            let symlink2 = "sl2";
            let backup = "sl2~";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, symlink1);
            at.symlink_file(FILE_NAME, symlink2);
            scene.ucmd().args(&[option, symlink1, symlink2]).succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(FILE_NAME, at.resolve_link(symlink1));
            assert!(at.file_exists(symlink2));
            assert_eq!(at.read(symlink2), CONTENTS);
            assert_eq!(FILE_NAME, at.resolve_link(backup));
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_symlink() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let symlink1 = "sl1";
        let symlink2 = "sl2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, symlink1);
        at.symlink_file(FILE_NAME, symlink2);
        scene
            .ucmd()
            .args(&["-s", symlink1, symlink2])
            .fails()
            .stderr_contains("cannot create symlink 'sl2' to 'sl1'");
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(FILE_NAME, at.resolve_link(symlink1));
        assert_eq!(FILE_NAME, at.resolve_link(symlink2));
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_symlink_to_symlink_with_option_symlink_and_force() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let symlink1 = "sl1";
        let symlink2 = "sl2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, symlink1);
        at.symlink_file(FILE_NAME, symlink2);
        scene.ucmd().args(&["-sf", symlink1, symlink2]).succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(FILE_NAME, at.resolve_link(symlink1));
        assert_eq!(symlink1, at.resolve_link(symlink2));
    }

    #[test]
    fn test_same_symlink_to_itself_no_dereference() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        scene
            .ucmd()
            .args(&["-P", SYMLINK_NAME, SYMLINK_NAME])
            .fails()
            .stderr_contains("are the same file");
    }

    #[test]
    fn test_same_dangling_symlink_to_itself_no_dereference() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.symlink_file("nonexistent_file", SYMLINK_NAME);
        scene
            .ucmd()
            .args(&["-P", SYMLINK_NAME, SYMLINK_NAME])
            .fails()
            .stderr_contains("are the same file");
    }

    // the following tests tries to copy file to a hardlink of the same file with
    // various options
    #[test]
    fn test_same_file_from_file_to_hardlink() {
        for option in ["-d", "-f", "-df"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink = "hardlink";
            at.write(FILE_NAME, CONTENTS);
            at.hard_link(FILE_NAME, hardlink);

            scene
                .ucmd()
                .args(&[option, FILE_NAME, hardlink])
                .fails()
                .stderr_contains("'foo' and 'hardlink' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(hardlink));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_hardlink_with_option_rem() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink = "hardlink";
        at.write(FILE_NAME, CONTENTS);
        at.hard_link(FILE_NAME, hardlink);
        scene
            .ucmd()
            .args(&["--rem", FILE_NAME, hardlink])
            .succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert!(at.file_exists(hardlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_hardlink_with_option_backup() {
        for option in ["-b", "-bd", "-bf", "-bdf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink = "hardlink";
            let backup = "hardlink~";
            at.write(FILE_NAME, CONTENTS);
            at.hard_link(FILE_NAME, hardlink);
            scene.ucmd().args(&[option, FILE_NAME, hardlink]).succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(hardlink));
            assert!(at.file_exists(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_file_to_hardlink_with_option_link() {
        for option in ["-l", "-dl", "-fl", "-dfl", "-bl", "-bdl", "-bfl", "-bdfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink = "hardlink";
            at.write(FILE_NAME, CONTENTS);
            at.hard_link(FILE_NAME, hardlink);
            scene.ucmd().args(&[option, FILE_NAME, hardlink]).succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(hardlink));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[test]
    fn test_same_file_from_file_to_hardlink_with_option_symlink() {
        for option in ["-s", "-sf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink = "hardlink";
            at.write(FILE_NAME, CONTENTS);
            at.hard_link(FILE_NAME, hardlink);
            scene
                .ucmd()
                .args(&[option, FILE_NAME, hardlink])
                .fails()
                .stderr_contains("'foo' and 'hardlink' are the same file");
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(hardlink));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    // the following tests tries to copy symlink to a hardlink of the same symlink with
    // various options
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&[hardlink_to_symlink, SYMLINK_NAME])
            .fails()
            .stderr_contains("cp: 'hlsl' and 'symlink' are the same file");
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_force() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&["-f", hardlink_to_symlink, SYMLINK_NAME])
            .fails()
            .stderr_contains("cp: 'hlsl' and 'symlink' are the same file");
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_no_deref() {
        for option in ["-d", "-df"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink_to_symlink = "hlsl";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
            scene
                .ucmd()
                .args(&[option, hardlink_to_symlink, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert!(at.symlink_exists(hardlink_to_symlink));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_rem() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&["--rem", hardlink_to_symlink, SYMLINK_NAME])
            .succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert!(at.file_exists(SYMLINK_NAME));
        assert!(!at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
        assert_eq!(at.read(SYMLINK_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_backup() {
        for option in ["-b", "-bf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "symlink~";
            let hardlink_to_symlink = "hlsl";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
            scene
                .ucmd()
                .args(&[option, hardlink_to_symlink, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(SYMLINK_NAME));
            assert!(!at.symlink_exists(SYMLINK_NAME));
            assert!(at.symlink_exists(hardlink_to_symlink));
            assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
            assert!(at.symlink_exists(backup));
            assert_eq!(FILE_NAME, at.resolve_link(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
            assert_eq!(at.read(SYMLINK_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_backup_and_no_deref() {
        for option in ["-bd", "-bdf"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "symlink~";
            let hardlink_to_symlink = "hlsl";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
            scene
                .ucmd()
                .args(&[option, hardlink_to_symlink, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert!(at.symlink_exists(hardlink_to_symlink));
            assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
            assert!(at.symlink_exists(backup));
            assert_eq!(FILE_NAME, at.resolve_link(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_link() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&["-l", hardlink_to_symlink, SYMLINK_NAME])
            .fails()
            .stderr_contains("cannot create hard link 'symlink' to 'hlsl'");
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_link_and_no_deref() {
        for option in ["-dl", "-dfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink_to_symlink = "hlsl";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
            scene
                .ucmd()
                .args(&[option, hardlink_to_symlink, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert!(at.symlink_exists(hardlink_to_symlink));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_link_and_force() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&["-fl", hardlink_to_symlink, SYMLINK_NAME])
            .succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert!(at.file_exists(SYMLINK_NAME));
        assert!(!at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_link_and_backup() {
        for option in ["-bl", "-bfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let backup = "symlink~";
            let hardlink_to_symlink = "hlsl";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
            scene
                .ucmd()
                .args(&[option, hardlink_to_symlink, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.file_exists(SYMLINK_NAME));
            assert!(!at.symlink_exists(SYMLINK_NAME));
            assert!(at.symlink_exists(hardlink_to_symlink));
            assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
            assert!(at.symlink_exists(backup));
            assert_eq!(FILE_NAME, at.resolve_link(backup));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_options_backup_link_no_deref() {
        for option in ["-bdl", "-bdfl"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            let hardlink_to_symlink = "hlsl";
            at.write(FILE_NAME, CONTENTS);
            at.symlink_file(FILE_NAME, SYMLINK_NAME);
            at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
            scene
                .ucmd()
                .args(&[option, hardlink_to_symlink, SYMLINK_NAME])
                .succeeds();
            assert!(at.file_exists(FILE_NAME));
            assert!(at.symlink_exists(SYMLINK_NAME));
            assert!(at.symlink_exists(hardlink_to_symlink));
            assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
            assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
            assert_eq!(at.read(FILE_NAME), CONTENTS);
        }
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_symlink() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&["-s", hardlink_to_symlink, SYMLINK_NAME])
            .fails()
            .stderr_contains("cannot create symlink 'symlink' to 'hlsl'");
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(FILE_NAME, at.resolve_link(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_same_file_from_hard_link_of_symlink_to_symlink_with_option_symlink_and_force() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink_to_symlink = "hlsl";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink_to_symlink);
        scene
            .ucmd()
            .args(&["-sf", hardlink_to_symlink, SYMLINK_NAME])
            .succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        assert!(at.symlink_exists(hardlink_to_symlink));
        assert_eq!(hardlink_to_symlink, at.resolve_link(SYMLINK_NAME));
        assert_eq!(FILE_NAME, at.resolve_link(hardlink_to_symlink));
        assert_eq!(at.read(FILE_NAME), CONTENTS);
    }

    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_hardlink_of_symlink_to_hardlink_of_same_symlink_with_option_no_deref() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let hardlink1 = "hardlink_to_symlink_1";
        let hardlink2 = "hardlink_to_symlink_2";
        at.write(FILE_NAME, CONTENTS);
        at.symlink_file(FILE_NAME, SYMLINK_NAME);
        at.hard_link(SYMLINK_NAME, hardlink1);
        at.hard_link(SYMLINK_NAME, hardlink2);
        let ino = at.symlink_metadata(hardlink1).ino();
        assert_eq!(ino, at.symlink_metadata(hardlink2).ino()); // Sanity check
        scene.ucmd().args(&["-P", hardlink1, hardlink2]).succeeds();
        assert!(at.file_exists(FILE_NAME));
        assert!(at.symlink_exists(SYMLINK_NAME));
        // If hardlink a and b point to the same symlink, then cp a b doesn't create a new file
        assert_eq!(ino, at.symlink_metadata(hardlink1).ino());
        assert_eq!(ino, at.symlink_metadata(hardlink2).ino());
    }
}

// the following tests are for how the cp should behave when the source is a symlink
// and link option is given
#[cfg(all(unix, not(target_os = "android")))]
mod link_deref {

    use std::os::unix::fs::MetadataExt;
    use uutests::util::{AtPath, TestScenario};
    use uutests::util_name;

    const FILE: &str = "file";
    const FILE_LINK: &str = "file_link";
    const DIR: &str = "dir";
    const DIR_LINK: &str = "dir_link";
    const DANG_LINK: &str = "dang_link";
    const DST: &str = "dst";

    fn setup_link_deref_tests(source: &str, at: &AtPath) {
        match source {
            FILE_LINK => {
                at.touch(FILE);
                at.symlink_file(FILE, FILE_LINK);
            }
            DIR_LINK => {
                at.mkdir(DIR);
                at.symlink_dir(DIR, DIR_LINK);
            }
            DANG_LINK => at.symlink_file("nowhere", DANG_LINK),
            _ => {}
        }
    }

    // cp --link shouldn't deref source if -P is given
    #[test]
    fn test_cp_symlink_as_source_with_link_and_no_deref() {
        for src in [FILE_LINK, DIR_LINK, DANG_LINK] {
            for r in [false, true] {
                let scene = TestScenario::new(util_name!());
                let at = &scene.fixtures;
                setup_link_deref_tests(src, at);
                let mut args = vec!["--link", "-P", src, DST];
                if r {
                    args.push("-R");
                }
                scene.ucmd().args(&args).succeeds().no_stderr();
                at.is_symlink(DST);
                let src_ino = at.symlink_metadata(src).ino();
                let dest_ino = at.symlink_metadata(DST).ino();
                assert_eq!(src_ino, dest_ino);
            }
        }
    }

    // Dereferencing should fail for dangling symlink.
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_cp_dang_link_as_source_with_link() {
        for option in ["", "-L", "-H"] {
            for r in [false, true] {
                let scene = TestScenario::new(util_name!());
                let at = &scene.fixtures;
                setup_link_deref_tests(DANG_LINK, at);
                let mut args = vec!["--link", DANG_LINK, DST];
                if r {
                    args.push("-R");
                }
                if !option.is_empty() {
                    args.push(option);
                }
                scene
                    .ucmd()
                    .args(&args)
                    .fails()
                    .stderr_contains("No such file or directory");
            }
        }
    }

    // Dereferencing should fail for the 'dir_link' without -R.
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_cp_dir_link_as_source_with_link() {
        for option in ["", "-L", "-H"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            setup_link_deref_tests(DIR_LINK, at);
            let mut args = vec!["--link", DIR_LINK, DST];
            if !option.is_empty() {
                args.push(option);
            }
            scene
                .ucmd()
                .args(&args)
                .fails()
                .stderr_contains("cp: -r not specified; omitting directory");
        }
    }

    // cp --link -R 'dir_link' should create a new directory.
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_cp_dir_link_as_source_with_link_and_r() {
        for option in ["", "-L", "-H"] {
            let scene = TestScenario::new(util_name!());
            let at = &scene.fixtures;
            setup_link_deref_tests(DIR_LINK, at);
            let mut args = vec!["--link", "-R", DIR_LINK, DST];
            if !option.is_empty() {
                args.push(option);
            }
            scene.ucmd().args(&args).succeeds();
            at.dir_exists(DST);
        }
    }

    //cp --link 'file_link' should create a hard link to the target.
    #[uutests::wasi_ignore(SymlinkHardlinkCaps)]
    #[test]
    fn test_cp_file_link_as_source_with_link() {
        for option in ["", "-L", "-H"] {
            for r in [false, true] {
                let scene = TestScenario::new(util_name!());
                let at = &scene.fixtures;
                setup_link_deref_tests(FILE_LINK, at);
                let mut args = vec!["--link", "-R", FILE_LINK, DST];
                if !option.is_empty() {
                    args.push(option);
                }
                if r {
                    args.push("-R");
                }
                scene.ucmd().args(&args).succeeds();
                at.file_exists(DST);
                let src_ino = at.symlink_metadata(FILE).ino();
                let dest_ino = at.symlink_metadata(DST).ino();
                assert_eq!(src_ino, dest_ino);
            }
        }
    }
}

// The cp command might create directories with excessively permissive permissions temporarily,
// which could be problematic if we aim to preserve ownership or mode. For example, when
// copying a directory, the destination directory could temporarily be setgid on some filesystems.
// This temporary setgid status could grant access to other users who share the same group
// ownership as the newly created directory. To mitigate this issue, when creating a directory we
// disable these excessive permissions.
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
#[cfg(not(target_os = "openbsd"))]
fn test_dir_perm_race_with_preserve_mode_and_ownership() {
    const SRC_DIR: &str = "src";
    const DEST_DIR: &str = "dest";
    const FIFO: &str = "src/fifo";
    for attr in ["mode", "ownership"] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.mkdir(SRC_DIR);
        at.mkdir(DEST_DIR);
        at.set_mode(SRC_DIR, 0o775);
        at.set_mode(DEST_DIR, 0o2775);
        at.mkfifo(FIFO);
        let child = scene
            .ucmd()
            .args(&[
                format!("--preserve={attr}").as_str(),
                "-R",
                "--copy-contents",
                "--parents",
                SRC_DIR,
                DEST_DIR,
            ])
            // make sure permissions weren't disabled because of umask.
            .umask(0)
            .run_no_wait();
        // while cp wait for fifo we could check the dirs created by cp
        let timeout = Duration::from_secs(10);
        let start_time = std::time::Instant::now();
        // wait for cp to create dirs
        loop {
            assert!(
                start_time.elapsed() < timeout,
                "timed out: cp took too long to create destination directory"
            );
            if at.dir_exists(format!("{DEST_DIR}/{SRC_DIR}")) {
                break;
            }
            sleep(Duration::from_millis(100));
        }
        let mode = at.metadata(format!("{DEST_DIR}/{SRC_DIR}")).mode();
        #[allow(clippy::unnecessary_cast, clippy::cast_lossless)]
        let mask = if attr == "mode" {
            libc::S_IWGRP | libc::S_IWOTH
        } else {
            libc::S_IRWXG | libc::S_IRWXO
        } as u32;
        assert_eq!(mode & mask, 0, "unwanted permissions are present - {attr}");
        at.write(FIFO, "done");
        child.wait().unwrap().succeeded();
    }
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
// when -d and -a are overridden with --preserve or --no-preserve make sure that it only
// overrides attributes not other flags like -r or --no_deref implied in -a and -d.
fn test_preserve_attrs_overriding_1() {
    const FILE: &str = "file";
    const SYMLINK: &str = "symlink";
    const DEST: &str = "dest";
    for f in ["-d", "-a"] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.make_file(FILE);
        at.symlink_file(FILE, SYMLINK);
        scene
            .ucmd()
            .args(&[f, "--no-preserve=all", SYMLINK, DEST])
            .succeeds();
        at.symlink_exists(DEST);
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_preserve_attrs_overriding_2() {
    const FILE1: &str = "file1";
    const FILE2: &str = "file2";
    const FOLDER: &str = "folder";
    const DEST: &str = "dest";
    for mut args in [
        // All of the following to args should tell cp to preserve mode and
        // timestamp, but not the link.
        vec!["-r", "--preserve=mode,link,timestamp", "--no-preserve=link"],
        vec![
            "-r",
            "--preserve=mode",
            "--preserve=link",
            "--preserve=timestamp",
            "--no-preserve=link",
        ],
        vec![
            "-r",
            "--preserve=mode,link",
            "--no-preserve=link",
            "--preserve=timestamp",
        ],
        vec!["-a", "--no-preserve=link"],
        vec!["-r", "--preserve", "--no-preserve=link"],
    ] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.mkdir(FOLDER);
        at.make_file(format!("{FOLDER}/{FILE1}"));
        at.set_mode(format!("{FOLDER}/{FILE1}"), 0o775);
        at.hard_link(format!("{FOLDER}/{FILE1}"), format!("{FOLDER}/{FILE2}"));
        args.append(&mut vec![FOLDER, DEST]);
        let src_file1_metadata = at.metadata(format!("{FOLDER}/{FILE1}"));
        scene.ucmd().args(&args).succeeds();
        at.dir_exists(DEST);
        let dest_file1_metadata = at.metadata(format!("{DEST}/{FILE1}"));
        let dest_file2_metadata = at.metadata(format!("{DEST}/{FILE2}"));
        assert_eq!(
            src_file1_metadata.modified().unwrap(),
            dest_file1_metadata.modified().unwrap()
        );
        assert_eq!(src_file1_metadata.mode(), dest_file1_metadata.mode());
        assert_ne!(dest_file1_metadata.ino(), dest_file2_metadata.ino());
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_no_preserve_mode_with_later_preserve() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("src");
    at.set_mode("src", 0o755);

    // 1. cp --no-preserve=mode src dst1 -> mode should not have execute bit (default umask strips permissions)
    scene
        .ucmd()
        .args(&["--no-preserve=mode", "src", "dst1"])
        .succeeds();
    let dst1_mode = at.metadata("dst1").mode() & 0o777;
    assert_ne!(dst1_mode & 0o111, 0o111);

    // 2. cp --no-preserve=mode --preserve=timestamps src dst2 -> mode should match dst1 (--no-preserve=mode not forgotten)
    scene
        .ucmd()
        .args(&["--no-preserve=mode", "--preserve=timestamps", "src", "dst2"])
        .succeeds();
    let dst2_mode = at.metadata("dst2").mode() & 0o777;
    assert_eq!(dst1_mode, dst2_mode);

    // 3. cp --no-preserve=all --preserve=timestamps src dst3 -> mode should match dst1
    scene
        .ucmd()
        .args(&["--no-preserve=all", "--preserve=timestamps", "src", "dst3"])
        .succeeds();
    let dst3_mode = at.metadata("dst3").mode() & 0o777;
    assert_eq!(dst1_mode, dst3_mode);

    // 4. cp --preserve=timestamps --no-preserve=mode src dst4 -> mode should match dst1
    scene
        .ucmd()
        .args(&["--preserve=timestamps", "--no-preserve=mode", "src", "dst4"])
        .succeeds();
    let dst4_mode = at.metadata("dst4").mode() & 0o777;
    assert_eq!(dst1_mode, dst4_mode);

    // 5. cp --no-preserve=mode --preserve=mode src dst5 -> mode should be preserved (0o755) because later flag wins
    scene
        .ucmd()
        .args(&["--no-preserve=mode", "--preserve=mode", "src", "dst5"])
        .succeeds();
    let dst5_mode = at.metadata("dst5").mode() & 0o777;
    assert_eq!(dst5_mode, 0o755);
}

/// Test the behavior of preserving permissions when copying through a symlink
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_symlink_permissions() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.set_mode("a", 0o700);
    at.symlink_file("a", "symlink");
    at.mkdir("dest");
    scene
        .ucmd()
        .args(&["--preserve", "symlink", "dest"])
        .succeeds();
    let dest_dir_metadata = at.metadata("dest/symlink");
    let src_dir_metadata = at.metadata("a");
    assert_eq!(
        src_dir_metadata.permissions().mode(),
        dest_dir_metadata.permissions().mode()
    );
}

/// Test the behavior of preserving permissions of parents when copying through a symlink
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_parents_symlink_permissions_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a");
    at.touch("a/file");
    at.set_mode("a", 0o700);
    at.symlink_dir("a", "symlink");
    at.mkdir("dest");
    scene
        .ucmd()
        .args(&["--parents", "-a", "symlink/file", "dest"])
        .succeeds();
    let dest_dir_metadata = at.metadata("dest/symlink");
    let src_dir_metadata = at.metadata("a");
    assert_eq!(
        src_dir_metadata.permissions().mode(),
        dest_dir_metadata.permissions().mode()
    );
}

/// A destination subdirectory that is really a symlink must not be descended
/// into: doing so writes the source subtree through the link and out of the
/// destination tree. GNU refuses with "cannot overwrite non-directory ... with
/// directory".
#[test]
#[cfg(unix)]
fn test_cp_recursive_dest_subdir_symlink_not_followed() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("src/hooks");
    at.write("src/hooks/payload", "PAYLOAD");
    at.mkdir("dst");
    at.mkdir("outside");
    at.symlink_dir("../outside", "dst/hooks");

    scene
        .ucmd()
        .args(&["-a", "src/.", "dst"])
        .fails()
        .stderr_contains("cannot overwrite non-directory");

    assert!(
        !at.file_exists("outside/payload"),
        "cp wrote through the destination symlink and escaped the target tree"
    );
}

/// With `-T` the target is the destination itself, so a target that is a
/// symlink to a directory is a non-directory and must not be written through.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest]
#[case::dir("src")]
#[case::dot("src/.")]
#[case::dot_dot("src/sub/..")]
#[cfg(unix)]
fn test_cp_recursive_no_target_dir_refuses_symlink_target(#[case] src: &str) {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("src/sub");
    at.write("src/f", "SOURCE");
    at.mkdir("real");
    at.write("real/f", "REAL");
    at.symlink_dir("real", "dst");

    scene
        .ucmd()
        .args(&["-rT", src, "dst"])
        .fails()
        .stderr_only(format!(
            "cp: cannot overwrite non-directory 'dst' with directory '{src}'\n"
        ));
    assert_eq!(at.read("real/f"), "REAL");
    assert!(!at.dir_exists("real/sub"));
}

/// A trailing slash asks for what the symlink resolves to, as in GNU.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_no_target_dir_follows_trailing_slash() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("src");
    at.write("src/f", "SOURCE");
    at.mkdir("real");
    at.symlink_dir("real", "dst");

    scene
        .ucmd()
        .args(&["-rT", "src", "dst/"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("real/f"), "SOURCE");
}

/// Without `-T`, a source ending in `.` or `..` copies into what a symlinked
/// target resolves to, as in GNU.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[rstest]
#[case::dot("src/.")]
#[case::dot_dot("src/sub/..")]
#[cfg(unix)]
fn test_cp_recursive_dot_source_into_symlink_target(#[case] src: &str) {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("src/sub");
    at.write("src/f", "SOURCE");
    at.mkdir("real");
    at.symlink_dir("real", "dst");

    scene
        .ucmd()
        .args(&["-r", src, "dst"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("real/f"), "SOURCE");
    assert!(at.dir_exists("real/sub"));
    assert!(at.is_symlink("dst"));
}

/// A symlinked directory named as the *target* is still a legitimate
/// destination -- only entries discovered inside the tree are refused.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_target_dir_symlink_still_allowed() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("srcdir");
    at.write("srcdir/f", "X");
    at.mkdir("real");
    at.symlink_dir("real", "dstlink");

    scene.ucmd().args(&["-r", "srcdir", "dstlink/"]).succeeds();

    assert!(at.file_exists("real/srcdir/f"));
}

/// Test the behavior of preserving permissions of parents when copying through
/// a symlink when source is a dir.
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_parents_symlink_permissions_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("a/b");
    at.set_mode("a", 0o755); // Set mode for the actual directory
    at.symlink_dir("a", "symlink");
    at.mkdir("dest");
    scene
        .ucmd()
        .args(&["--parents", "-a", "symlink/b", "dest"])
        .succeeds();
    let dest_dir_metadata = at.metadata("dest/symlink");
    let src_dir_metadata = at.metadata("a");
    assert_eq!(
        src_dir_metadata.permissions().mode(),
        dest_dir_metadata.permissions().mode()
    );
}

/// Test the behavior of copying a file to a destination with parents using absolute paths.
#[cfg(unix)]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_cp_parents_absolute_path() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir_all("a/b");
    at.touch("a/b/f");
    at.mkdir("dest");
    let src = format!("{}/a/b/f", at.root_dir_resolved());
    scene
        .ucmd()
        .args(&["--parents", src.as_str(), "dest"])
        .succeeds();
    let res = format!("dest{}/a/b/f", at.root_dir_resolved());
    at.file_exists(res);
}

#[test]
fn test_copy_symlink_overwrite() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("b");
    at.mkdir("c");

    at.write("t", "hello");

    let parent_t = &path!("..", "t");
    let a_one = path!("a", "1");
    let b_one = path!("b", "1");
    at.relative_symlink_file(parent_t, a_one);
    at.relative_symlink_file(parent_t, b_one);

    ucmd.arg("--no-dereference")
        .arg("a/1")
        .arg("b/1")
        .arg("c")
        .fails()
        .stderr_only(if cfg!(not(windows)) {
            "cp: will not overwrite just-created 'c/1' with 'b/1'\n"
        } else {
            "cp: will not overwrite just-created 'c\\1' with 'b/1'\n"
        });
}

#[test]
fn test_symlink_mode_overwrite() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("b");

    at.write("a/t", "hello");
    at.write("b/t", "hello");

    if cfg!(not(windows)) {
        ucmd.arg("-s")
            .arg("a/t")
            .arg("b/t")
            .arg(".")
            .fails()
            .stderr_only("cp: will not overwrite just-created './t' with 'b/t'\n");

        assert_eq!(at.read("./t"), "hello");
    } else {
        ucmd.arg("-s")
            .arg("a\\t")
            .arg("b\\t")
            .arg(".")
            .fails()
            .stderr_only("cp: will not overwrite just-created '.\\t' with 'b\\t'\n");

        assert_eq!(at.read(".\\t"), "hello");
    }
}

// make sure that cp backup dest symlink before removing it.
#[test]
fn test_cp_with_options_backup_and_rem_when_dest_is_symlink() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("file", "xyz");
    at.mkdir("inner_dir");
    at.write("inner_dir/inner_file", "abc");
    at.relative_symlink_file("inner_file", "inner_dir/sl");
    scene
        .ucmd()
        .args(&["-b", "--rem", "file", "inner_dir/sl"])
        .succeeds();
    assert!(at.file_exists("inner_dir/inner_file"));
    assert_eq!(at.read("inner_dir/inner_file"), "abc");
    assert!(at.symlink_exists("inner_dir/sl~"));
    assert!(!at.symlink_exists("inner_dir/sl"));
    assert_eq!(at.read("inner_dir/sl"), "xyz");
}

#[test]
fn test_cp_single_file() {
    let (_at, mut ucmd) = at_and_ucmd!();
    ucmd.arg(TEST_HELLO_WORLD_SOURCE)
        .fails_with_code(1)
        .stderr_contains("missing destination file");
}

#[test]
fn test_cp_no_file() {
    let (_at, mut ucmd) = at_and_ucmd!();
    ucmd.fails_with_code(1)
        .stderr_contains("error: the following required arguments were not provided:");
}

#[test]
#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "netbsd"
))]
fn test_cp_preserve_xattr_readonly_source() {
    use std::process::Command;
    use uutests::util::compare_xattrs;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source_file = "a";
    let dest_file = "e";

    at.touch(source_file);

    let xattr_key = "user.test";
    match Command::new("setfattr")
        .args([
            "-n",
            xattr_key,
            "-v",
            "value",
            &at.plus_as_string(source_file),
        ])
        .status()
        .map(|status| status.code())
    {
        Ok(Some(0)) => {}
        Ok(_) => {
            println!("test skipped: setfattr failed");
            return;
        }
        Err(e) => {
            println!("test skipped: setfattr failed with {e}");
            return;
        }
    }

    let getfattr_output = Command::new("getfattr")
        .args([&at.plus(source_file)])
        .output()
        .expect("Failed to run `getfattr` on the destination file");

    assert!(
        getfattr_output.status.success(),
        "getfattr did not run successfully: {}",
        String::from_utf8_lossy(&getfattr_output.stderr)
    );

    let stdout = String::from_utf8_lossy(&getfattr_output.stdout);
    assert!(
        stdout.contains(xattr_key),
        "Expected '{xattr_key}' not found in getfattr output:\n{stdout}"
    );

    at.set_readonly(source_file);
    assert!(
        scene
            .fixtures
            .metadata(source_file)
            .permissions()
            .readonly()
    );

    scene
        .ucmd()
        .args(&[
            "--preserve=xattr",
            &at.plus_as_string(source_file),
            &at.plus_as_string(dest_file),
        ])
        .succeeds()
        .no_output();

    assert!(scene.fixtures.metadata(dest_file).permissions().readonly());
    assert!(
        compare_xattrs(at.plus(source_file), at.plus(dest_file)),
        "Extended attributes were not preserved"
    );
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_preserves_directory_permissions() {
    // Test for issue #8407
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("test-images");

    let subdirs = ["fail", "gif-test-suite", "randomly-modified", "reftests"];
    let mode = 0o755;

    for (i, subdir) in subdirs.iter().enumerate() {
        let path = format!("test-images/{subdir}");
        at.mkdir(&path);
        at.set_mode(&path, mode);
        at.write(format!("{path}/test{}.txt", i + 1), "test content");
    }

    ucmd.arg("-a")
        .arg("test-images")
        .arg("test-images-copy")
        .succeeds();

    let check_mode = |path: &str| {
        let metadata = at.metadata(path);
        let mode = metadata.permissions().mode();
        // Check that the permissions are 755 (only checking the last 9 bits)
        assert_eq!(
            mode & 0o777,
            0o755,
            "Directory {path} has incorrect permissions: {:o}",
            mode & 0o777
        );
    };

    for subdir in subdirs {
        check_mode(&format!("test-images-copy/{subdir}"));
    }
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
#[cfg_attr(target_vendor = "apple", ignore = "Flaky on MacOS, see #8453")]
fn test_cp_from_stdin() {
    let (at, mut ucmd) = at_and_ucmd!();
    let target = "target";
    let test_string = "Hello, World!\n";

    ucmd.arg("/dev/fd/0")
        .arg(target)
        .pipe_in(test_string)
        .succeeds();

    assert!(at.file_exists(target));
    assert_eq!(at.read(target), test_string);
}

#[test]
fn test_cp_update_older_interactive_prompt_yes() {
    let (at, mut ucmd) = at_and_ucmd!();
    let old_file = "old";
    let new_file = "new";

    let f = at.make_file(old_file);
    f.set_modified(std::time::UNIX_EPOCH).unwrap();
    at.touch(new_file);

    ucmd.args(&["-i", "-v", "--update=older", new_file, old_file])
        .pipe_in("Y\n")
        .stderr_to_stdout()
        .succeeds()
        .stdout_is("cp: overwrite 'old'? 'new' -> 'old'\n");
}

#[test]
fn test_cp_update_older_interactive_prompt_no() {
    let (at, mut ucmd) = at_and_ucmd!();
    let old_file = "old";
    let new_file = "new";

    let f = at.make_file(old_file);
    f.set_modified(std::time::UNIX_EPOCH).unwrap();
    at.touch(new_file);

    ucmd.args(&["-i", "-v", "--update=older", new_file, old_file])
        .pipe_in("N\n")
        .stderr_to_stdout()
        .succeeds()
        .stdout_is("cp: overwrite 'old'? ");
}

#[test]
fn test_cp_update_none_interactive_prompt_no() {
    let (at, mut ucmd) = at_and_ucmd!();
    let old_file = "old";
    let new_file = "new";

    at.write(old_file, "old content");
    at.write(new_file, "new content");

    ucmd.args(&["-i", "--update=none", new_file, old_file])
        .succeeds()
        .no_output();

    assert_eq!(at.read(old_file), "old content");
    assert_eq!(at.read(new_file), "new content");
}

/// only unix has `/dev/fd/0`
#[cfg(unix)]
#[cfg_attr(target_vendor = "apple", ignore = "Flaky on MacOS, see #8453")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_cp_from_stream() {
    let target = "target";
    let test_string1 = "longer: Hello, World!\n";
    let test_string2 = "shorter";
    let scenario = TestScenario::new(util_name!());
    let at = &scenario.fixtures;
    at.touch(target);

    let mut ucmd = scenario.ucmd();
    ucmd.arg("/dev/fd/0")
        .arg(target)
        .pipe_in(test_string1)
        .succeeds();
    assert_eq!(at.read(target), test_string1);

    let mut ucmd = scenario.ucmd();
    ucmd.arg("/dev/fd/0")
        .arg(target)
        .pipe_in(test_string2)
        .succeeds();
    assert_eq!(at.read(target), test_string2);
}

/// only unix has `/dev/fd/0`
#[cfg(unix)]
#[cfg_attr(target_vendor = "apple", ignore = "Flaky on MacOS, see #8453")]
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_cp_from_stream_permission() {
    let target = "target";
    let link = "link";
    let test_string = "Hello, World!\n";
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch(target);
    at.symlink_file(target, link);
    let mode = 0o777;
    at.set_mode("target", mode);

    ucmd.arg("/dev/fd/0")
        .arg(link)
        .pipe_in(test_string)
        .succeeds();

    assert_eq!(at.read(target), test_string);
    assert_eq!(at.metadata(target).permissions().mode(), 0o100_777);
}

#[test]
fn test_cp_context_without_selinux() {
    #[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
    if uucore::selinux::is_selinux_enabled() {
        println!("Test skipped: SELinux is enabled");
        return;
    }

    let warning = "cp: warning: ignoring --context; it requires an SELinux-enabled kernel\n";
    for (arg, stderr) in [
        ("--context=con", warning),
        ("--context=", warning),
        ("--context", ""),
        ("-Z", ""),
    ] {
        let scene = TestScenario::new(util_name!());
        scene.fixtures.mkdir("source");
        scene.fixtures.write("source/file", "copied data");
        scene
            .ucmd()
            .args(&[arg, "source/file", "dest"])
            .succeeds()
            .no_stdout()
            .stderr_is(stderr);
        assert_eq!(scene.fixtures.read("dest"), "copied data");

        scene
            .ucmd()
            .args(&[arg, "-R", "source", "tree"])
            .succeeds()
            .no_stdout()
            .stderr_is(stderr);
        assert_eq!(scene.fixtures.read("tree/file"), "copied data");
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_selinux() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let args = ["-Z", "--context=unconfined_u:object_r:user_tmp_t:s0"];
    at.touch(TEST_HELLO_WORLD_SOURCE);
    for arg in args {
        ts.ucmd()
            .arg(arg)
            .arg(TEST_HELLO_WORLD_SOURCE)
            .arg(TEST_HELLO_WORLD_DEST)
            .succeeds();
        assert!(at.file_exists(TEST_HELLO_WORLD_DEST));

        let selinux_perm = get_getfattr_output(&at.plus_as_string(TEST_HELLO_WORLD_DEST));

        assert!(
            selinux_perm.contains("unconfined_u"),
            "Expected 'foo' not found in getfattr output:\n{selinux_perm}"
        );
        at.remove(at.plus(TEST_HELLO_WORLD_DEST));
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_selinux_default_context_relative_dest() {
    // -Z labels the destination with the context the policy has for its path,
    // and the policy only lists absolute paths: a relative destination used to
    // match nothing and silently keep the context it already carried.
    use uucore::selinux::set_selinux_security_context;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.touch(TEST_HELLO_WORLD_SOURCE);

    // A type the policy will not hand out for a path under the test directory,
    // so that the comparison below still sees a difference when -Z leaves the
    // relative destination alone. Usable even when mcstransd is not running.
    let ctx = "root:object_r:etc_t:s0".to_string();
    for dest in ["relative", "absolute"] {
        at.touch(dest);
        if set_selinux_security_context(&at.plus(dest), Some(&ctx)).is_err() {
            return;
        }
    }

    let absolute = at.plus_as_string("absolute");
    ts.ucmd()
        .args(&["-Z", TEST_HELLO_WORLD_SOURCE, &absolute])
        .succeeds();
    ts.ucmd()
        .args(&["-Z", TEST_HELLO_WORLD_SOURCE, "relative"])
        .succeeds();

    // Compare the type only, the one field -Z is about.
    let selinux_type = |context: &str| context.split(':').nth(2).unwrap_or("").to_string();
    assert_eq!(
        selinux_type(&get_getfattr_output(&at.plus_as_string("relative"))),
        selinux_type(&get_getfattr_output(&absolute)),
        "-Z gave a relative and an absolute destination different contexts"
    );
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_selinux_invalid() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch(TEST_HELLO_WORLD_SOURCE);
    let args = [
        "--context=a",
        "--context=unconfined_u:object_r:user_tmp_t:s0:a",
        "--context=nconfined_u:object_r:user_tmp_t:s0",
    ];
    for arg in args {
        new_ucmd!()
            .arg(arg)
            .arg(TEST_HELLO_WORLD_SOURCE)
            .arg(TEST_HELLO_WORLD_DEST)
            .fails()
            .stderr_contains("failed to");
        if at.file_exists(TEST_HELLO_WORLD_DEST) {
            at.remove(TEST_HELLO_WORLD_DEST);
        }
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_preserve_selinux() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    let args = ["-Z", "--context=unconfined_u:object_r:user_tmp_t:s0"];
    at.touch(TEST_HELLO_WORLD_SOURCE);
    for arg in args {
        ts.ucmd()
            .arg(arg)
            .arg(TEST_HELLO_WORLD_SOURCE)
            .arg(TEST_HELLO_WORLD_DEST)
            .arg("--preserve=all")
            .succeeds();
        assert!(at.file_exists(TEST_HELLO_WORLD_DEST));
        let selinux_perm_dest = get_getfattr_output(&at.plus_as_string(TEST_HELLO_WORLD_DEST));
        assert!(
            selinux_perm_dest.contains("unconfined_u"),
            "Expected 'foo' not found in getfattr output:\n{selinux_perm_dest}"
        );
        assert_eq!(
            get_getfattr_output(&at.plus_as_string(TEST_HELLO_WORLD_SOURCE)),
            selinux_perm_dest
        );

        #[cfg(all(unix, not(target_os = "freebsd"), not(target_os = "openbsd")))]
        {
            // Assert that the mode, ownership, and timestamps are preserved
            // NOTICE: the ownership is not modified on the src file, because that requires root permissions
            let metadata_src = at.metadata(TEST_HELLO_WORLD_SOURCE);
            let metadata_dst = at.metadata(TEST_HELLO_WORLD_DEST);
            assert_metadata_eq!(metadata_src, metadata_dst);
        }

        at.remove(at.plus_as_string(TEST_HELLO_WORLD_DEST));
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_preserve_selinux_admin_context() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch(TEST_HELLO_WORLD_SOURCE);

    // Get the default SELinux context for the destination file path
    // On Debian/Ubuntu, this program is provided by the selinux-utils package
    // On Fedora/RHEL, this program is provided by the libselinux-devel package
    let output = std::process::Command::new("matchpathcon")
        .arg(at.plus(TEST_HELLO_WORLD_DEST))
        .output()
        .expect("failed to execute matchpathcon command");

    assert!(
        output.status.success(),
        "matchpathcon command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output_str = String::from_utf8_lossy(&output.stdout);
    let default_context = output_str
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();

    assert!(
        !default_context.is_empty(),
        "Unable to determine default SELinux context for the test file"
    );

    let cmd_result = ts
        .ucmd()
        .arg("-Z")
        .arg(format!("--context={default_context}"))
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg(TEST_HELLO_WORLD_DEST)
        .run();

    println!("cp command result: {cmd_result:?}");

    if !cmd_result.succeeded() {
        println!("Skipping test: Cannot set SELinux context, system may not support this context");
        return;
    }

    assert!(at.file_exists(TEST_HELLO_WORLD_DEST));

    let selinux_perm_dest = get_getfattr_output(&at.plus_as_string(TEST_HELLO_WORLD_DEST));
    println!("Destination SELinux context: {selinux_perm_dest}");

    assert_eq!(default_context, selinux_perm_dest);

    at.remove(at.plus(TEST_HELLO_WORLD_DEST));
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_selinux_context_priority() {
    // This test verifies that -Z takes priority over --context

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.write(TEST_HELLO_WORLD_SOURCE, "source content");

    // First, set a known context on source file (only if system supports it)
    let setup_result = ts
        .ucmd()
        .arg("--context=unconfined_u:object_r:user_tmp_t:s0")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("initial_context.txt")
        .run();

    // If the system doesn't support setting contexts, skip the test
    if !setup_result.succeeded() {
        println!("Skipping test: System doesn't support setting SELinux contexts");
        return;
    }

    // Create different copies with different context options

    // 1. Using --preserve=context
    ts.ucmd()
        .arg("--preserve=context")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("preserve.txt")
        .succeeds();

    // 2. Using --context with a different context (we already know this works from setup)
    ts.ucmd()
        .arg("--context=unconfined_u:object_r:user_tmp_t:s0")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("context.txt")
        .succeeds();

    // 3. Using -Z (should use default type context)
    ts.ucmd()
        .arg("-Z")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("z_flag.txt")
        .succeeds();

    // 4. Using both -Z and --context (Z should win)
    ts.ucmd()
        .arg("-Z")
        .arg("--context=unconfined_u:object_r:user_tmp_t:s0")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("z_and_context.txt")
        .succeeds();

    // Get all the contexts
    let source_ctx = get_getfattr_output(&at.plus_as_string(TEST_HELLO_WORLD_SOURCE));
    let preserve_ctx = get_getfattr_output(&at.plus_as_string("preserve.txt"));
    let context_ctx = get_getfattr_output(&at.plus_as_string("context.txt"));
    let z_ctx = get_getfattr_output(&at.plus_as_string("z_flag.txt"));
    let z_and_context_ctx = get_getfattr_output(&at.plus_as_string("z_and_context.txt"));

    if source_ctx.is_empty() {
        println!("Skipping test assertions: Failed to get SELinux contexts");
        return;
    }
    assert_eq!(
        source_ctx, preserve_ctx,
        "--preserve=context should match the source context"
    );
    assert_eq!(
        source_ctx, context_ctx,
        "--preserve=context should match the source context"
    );
    assert_eq!(
        z_ctx, z_and_context_ctx,
        "-Z context should be the same regardless of --context"
    );
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_selinux_empty_context() {
    // This test verifies that --context without a value works like -Z

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.write(TEST_HELLO_WORLD_SOURCE, "test content");

    // Try creating copies - if this fails, the system doesn't support SELinux properly
    let z_result = ts
        .ucmd()
        .arg("-Z")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("z_flag.txt")
        .run();

    if !z_result.succeeded() {
        println!("Skipping test: SELinux contexts not supported");
        return;
    }

    // Now try with --context (no value)
    let context_result = ts
        .ucmd()
        .arg("--context")
        .arg(TEST_HELLO_WORLD_SOURCE)
        .arg("empty_context.txt")
        .run();

    if !context_result.succeeded() {
        println!("Skipping test: Empty context parameter not supported");
        return;
    }

    let z_ctx = get_getfattr_output(&at.plus_as_string("z_flag.txt"));
    let empty_ctx = get_getfattr_output(&at.plus_as_string("empty_context.txt"));

    if !z_ctx.is_empty() && !empty_ctx.is_empty() {
        assert_eq!(
            z_ctx, empty_ctx,
            "--context without a value should behave like -Z"
        );
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_selinux_recursive() {
    // Test SELinux context preservation in recursive directory copies

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("source_dir");
    at.write("source_dir/file1.txt", "file1 content");
    at.mkdir("source_dir/subdir");
    at.write("source_dir/subdir/file2.txt", "file2 content");

    let setup_result = ts
        .ucmd()
        .arg("--context=unconfined_u:object_r:user_tmp_t:s0")
        .arg("source_dir/file1.txt")
        .arg("source_dir/context_set.txt")
        .run();

    if !setup_result.succeeded() {
        println!("Skipping test: System doesn't support setting SELinux contexts");
        return;
    }

    ts.ucmd()
        .arg("-rZ")
        .arg("source_dir")
        .arg("dest_dir_z")
        .succeeds();

    ts.ucmd()
        .arg("-r")
        .arg("--preserve=context")
        .arg("source_dir")
        .arg("dest_dir_preserve")
        .succeeds();

    let z_dir_ctx = get_getfattr_output(&at.plus_as_string("dest_dir_z"));
    let preserve_dir_ctx = get_getfattr_output(&at.plus_as_string("dest_dir_preserve"));

    if !z_dir_ctx.is_empty() && !preserve_dir_ctx.is_empty() {
        assert!(
            z_dir_ctx.contains("_u:"),
            "SELinux contexts not properly set with -Z flag"
        );

        assert!(
            preserve_dir_ctx.contains("_u:"),
            "SELinux contexts not properly preserved with --preserve=context"
        );
    }
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_preserve_context_root() {
    use uutests::util::run_ucmd_as_root;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let source_file = "c";
    let dest_file = "e";
    at.touch(source_file);

    let context = "root:object_r:tmp_t:s0";

    let chcon_result = std::process::Command::new("chcon")
        .arg(context)
        .arg(at.plus(source_file))
        .status();

    if !chcon_result.is_ok_and(|status| status.success()) {
        println!("Skipping test: Failed to set context: {context}");
        return;
    }

    // Copy the file with preserved context
    // Only works as root
    if let Ok(result) = run_ucmd_as_root(&scene, &["--preserve=context", source_file, dest_file]) {
        let src_ctx = get_getfattr_output(&at.plus_as_string(source_file));
        let dest_ctx = get_getfattr_output(&at.plus_as_string(dest_file));
        println!("Source context: {src_ctx}");
        println!("Destination context: {dest_ctx}");

        if !result.succeeded() {
            println!("Skipping test: Failed to copy with preserved context");
            return;
        }

        let dest_context = get_getfattr_output(&at.plus_as_string(dest_file));

        assert!(
            dest_context.contains("root:object_r:tmp_t"),
            "Expected context '{context}' not found in destination context: '{dest_context}'",
        );
    } else {
        print!("Test skipped; requires root user");
    }
}

// Regression test for https://github.com/uutils/coreutils/issues/9105.
// Absolute operands must not require resolving the current working directory.
#[uutests::wasi_ignore(CannotExecShellFromDeletedCwd)]
#[cfg(unix)]
#[rstest]
#[case::existing_target(true)]
#[case::new_target(false)]
fn test_cp_absolute_paths_from_deleted_cwd(#[case] target_exists: bool) {
    use std::process::Command;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("src/sub");
    at.write("src/sub/file", "contents");
    at.mkdir("deleted-cwd");
    if target_exists {
        at.mkdir("dst");
    }

    let source = at.plus("src");
    let target = at.plus("dst");
    let deleted_cwd = at.plus("deleted-cwd");
    let output = Command::new("sh")
        .arg("-c")
        .arg("cd \"$1\" && rmdir \"$1\" && exec \"$2\" \"$3\" -Ra --no-preserve=ownership \"$4\" \"$5\"")
        .arg("sh")
        .arg(&deleted_cwd)
        .arg(&ts.bin_path)
        .arg(&ts.util_name)
        .arg(&source)
        .arg(&target)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "cp failed from a deleted cwd: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let copied_file = if target_exists {
        target.join("src/sub/file")
    } else {
        target.join("sub/file")
    };
    assert_eq!(std::fs::read_to_string(copied_file).unwrap(), "contents");
}

// Test copying current directory (.) to an existing directory.
// This tests the special case where we copy the current directory
// to an existing directory, ensuring the directory name is properly
// stripped from the descendant path.
#[uutests::wasi_ignore(DotDotCanonicalizationDiffers)]
#[test]
fn test_cp_current_directory_to_existing_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create source directory with files
    at.mkdir("source_dir");
    at.touch("source_dir/file1.txt");
    at.touch("source_dir/file2.txt");
    at.mkdir("source_dir/subdir");
    at.touch("source_dir/subdir/file3.txt");

    // Create existing destination directory
    at.mkdir("dest_dir");

    // Copy current directory (.) to existing directory
    // This should copy the contents of source_dir to dest_dir
    ucmd.current_dir(at.plus("source_dir"))
        .args(&["-r", ".", "../dest_dir"])
        .succeeds();

    // Verify files were copied correctly
    assert!(at.file_exists("dest_dir/file1.txt"));
    assert!(at.file_exists("dest_dir/file2.txt"));
    assert!(at.dir_exists("dest_dir/subdir"));
    assert!(at.file_exists("dest_dir/subdir/file3.txt"));

    // Verify the directory structure is correct (no extra nesting)
    assert!(!at.file_exists("dest_dir/source_dir/file1.txt"));
}

// Test copying current directory (.) to a new directory.
// This should create the new directory and copy contents.
#[uutests::wasi_ignore(DotDotCanonicalizationDiffers)]
#[test]
fn test_cp_current_directory_to_new_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create source directory with files
    at.mkdir("source_dir");
    at.touch("source_dir/file1.txt");
    at.touch("source_dir/file2.txt");
    at.mkdir("source_dir/subdir");
    at.touch("source_dir/subdir/file3.txt");

    // Copy current directory (.) to new directory
    ucmd.current_dir(at.plus("source_dir"))
        .args(&["-r", ".", "../new_dest_dir"])
        .succeeds();

    // Verify the new directory was created
    assert!(at.dir_exists("new_dest_dir"));

    // Verify files were copied correctly
    assert!(at.file_exists("new_dest_dir/file1.txt"));
    assert!(at.file_exists("new_dest_dir/file2.txt"));
    assert!(at.dir_exists("new_dest_dir/subdir"));
    assert!(at.file_exists("new_dest_dir/subdir/file3.txt"));
}

// Regression test for Launchpad #2167118:
// When copying current directory (.), files or directories inside it that share
// the same name as the current directory itself must not be stripped to empty paths.
#[uutests::wasi_ignore(DotDotCanonicalizationDiffers)]
#[test]
fn test_cp_current_directory_with_entry_matching_parent_basename() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("demo");
    at.touch("demo/file");
    at.touch("demo/demo"); // file has the same name as parent directory

    // Copy current directory (.) to a new directory (reproducer from LP #2167118)
    ucmd.current_dir(at.plus("demo"))
        .args(&["-R", ".", "../out"])
        .succeeds();

    assert!(at.file_exists("out/file"));
    assert!(at.file_exists("out/demo"));

    // Also test copying to an already existing destination directory
    at.mkdir("existing_out");
    let mut ucmd2 = uutests::new_ucmd!();
    ucmd2
        .current_dir(at.plus("demo"))
        .args(&["-R", ".", "../existing_out"])
        .succeeds();

    assert!(at.file_exists("existing_out/file"));
    assert!(at.file_exists("existing_out/demo"));
}

// Test copying current directory (.) with verbose output.
// This ensures the verbose output shows the correct paths.
#[uutests::wasi_ignore(DotDotCanonicalizationDiffers)]
#[test]
fn test_cp_current_directory_verbose() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create source directory with files
    at.mkdir("source_dir");
    at.touch("source_dir/file1.txt");
    at.touch("source_dir/file2.txt");

    // Create existing destination directory
    at.mkdir("dest_dir");

    // Copy current directory (.) to existing directory with verbose output
    let result = ucmd
        .current_dir(at.plus("source_dir"))
        .args(&["-rv", ".", "../dest_dir"])
        .succeeds();

    // Verify files were copied
    assert!(at.file_exists("dest_dir/file1.txt"));
    assert!(at.file_exists("dest_dir/file2.txt"));

    // Check that verbose output shows correct paths
    let output = result.stdout_str();
    // The verbose output should show the files being copied
    // The exact path format may vary, so we check for the file names
    assert!(output.contains("file1.txt"));
    assert!(output.contains("file2.txt"));
    // Also check that the destination directory is mentioned
    assert!(output.contains("dest_dir"));
}

// Test copying current directory (.) with preserve attributes.
// This ensures attributes are preserved when copying the current directory.
#[uutests::wasi_ignore(DotDotCanonicalizationDiffers)]
#[test]
#[cfg(all(not(windows), not(target_os = "freebsd"), not(target_os = "openbsd")))]
fn test_cp_current_directory_preserve_attributes() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create source directory with files
    at.mkdir("source_dir");
    at.touch("source_dir/file1.txt");
    at.touch("source_dir/file2.txt");

    // Set specific permissions on the source files
    at.set_mode("source_dir/file1.txt", 0o644);
    at.set_mode("source_dir/file2.txt", 0o755);

    // Set specific timestamps on the source files (1 hour ago)
    let previous = std::time::SystemTime::now() - Duration::from_secs(3600);
    let file1 = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus("source_dir/file1.txt"))
        .unwrap();
    file1
        .set_times(
            std::fs::FileTimes::new()
                .set_accessed(previous)
                .set_modified(previous),
        )
        .unwrap();
    let file2 = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus("source_dir/file2.txt"))
        .unwrap();
    file2
        .set_times(
            std::fs::FileTimes::new()
                .set_accessed(previous)
                .set_modified(previous),
        )
        .unwrap();

    // Create existing destination directory
    at.mkdir("dest_dir");

    // Copy current directory (.) with preserve attributes
    ucmd.current_dir(at.plus("source_dir"))
        .args(&["-rp", ".", "../dest_dir"])
        .succeeds();

    // Verify files were copied
    assert!(at.file_exists("dest_dir/file1.txt"));
    assert!(at.file_exists("dest_dir/file2.txt"));

    // Verify that permissions are preserved
    let src_metadata1 = at.metadata("source_dir/file1.txt");
    let dst_metadata1 = at.metadata("dest_dir/file1.txt");
    assert_eq!(
        src_metadata1.mode() & 0o7777,
        dst_metadata1.mode() & 0o7777,
        "file1.txt permissions not preserved"
    );

    let src_metadata2 = at.metadata("source_dir/file2.txt");
    let dst_metadata2 = at.metadata("dest_dir/file2.txt");
    assert_eq!(
        src_metadata2.mode() & 0o7777,
        dst_metadata2.mode() & 0o7777,
        "file2.txt permissions not preserved"
    );

    // Verify that timestamps are preserved
    let src_modified1 = src_metadata1.modified().unwrap();
    let dst_modified1 = dst_metadata1.modified().unwrap();
    assert_eq!(
        src_modified1, dst_modified1,
        "file1.txt timestamps not preserved"
    );

    let src_modified2 = src_metadata2.modified().unwrap();
    let dst_modified2 = dst_metadata2.modified().unwrap();
    assert_eq!(
        src_modified2, dst_modified2,
        "file2.txt timestamps not preserved"
    );
}

// Test that copying current directory (.) to itself is disallowed.
// This should fail with an appropriate error message.
#[test]
fn test_cp_current_directory_to_itself_disallowed() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create a directory
    at.mkdir("test_dir");
    at.touch("test_dir/file1.txt");

    // Try to copy current directory (.) to itself
    ucmd.current_dir(at.plus("test_dir"))
        .args(&["-r", ".", "."])
        .fails()
        .stderr_contains("cannot copy a directory");
}

// Test copying current directory (.) with symlinks.
// This ensures symlinks are handled correctly when copying the current directory.
#[uutests::wasi_ignore(DotDotCanonicalizationDiffers)]
#[test]
fn test_cp_current_directory_with_symlinks() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create source directory with files and symlinks
    at.mkdir("source_dir");
    at.touch("source_dir/file1.txt");
    at.symlink_file("file1.txt", "source_dir/link1.txt");
    at.mkdir("source_dir/subdir");
    at.touch("source_dir/subdir/file2.txt");
    at.symlink_file("../file1.txt", "source_dir/subdir/link2.txt");

    // Create existing destination directory
    at.mkdir("dest_dir");

    // Copy current directory (.) to existing directory
    ucmd.current_dir(at.plus("source_dir"))
        .args(&["-r", ".", "../dest_dir"])
        .succeeds();

    // Verify files and symlinks were copied correctly
    assert!(at.file_exists("dest_dir/file1.txt"));
    assert!(at.is_symlink("dest_dir/link1.txt"));
    assert!(at.dir_exists("dest_dir/subdir"));
    assert!(at.file_exists("dest_dir/subdir/file2.txt"));
    assert!(at.is_symlink("dest_dir/subdir/link2.txt"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(not(windows))]
fn test_cp_no_dereference_symlink_with_parents() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("directory");
    at.symlink_file("directory", "symlink-to-directory");

    ts.ucmd()
        .args(&["--parents", "--no-dereference", "symlink-to-directory", "x"])
        .fails()
        .stderr_contains("with --parents, the destination must be a directory");

    at.mkdir("x");
    ts.ucmd()
        .args(&["--parents", "--no-dereference", "symlink-to-directory", "x"])
        .succeeds();
    assert_eq!(at.resolve_link("x/symlink-to-directory"), "directory");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_no_dereference_symlink_to_directory() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("source_dir");
    at.touch("source_dir/file.txt");
    at.symlink_file("source_dir", "symlink_to_dir");

    // Copy with -r --no-dereference (or -rP): should copy the symlink, not the directory contents
    ts.ucmd()
        .args(&["-r", "--no-dereference", "symlink_to_dir", "dest"])
        .succeeds();

    assert!(at.is_symlink("dest"));
    assert_eq!(at.resolve_link("dest"), "source_dir");
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_cli_dereference_directory_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("release");
    at.set_mode("release", 0o700);
    at.write("release/app", "app data");
    at.relative_symlink_file("app", "release/tool");
    at.mkdir("release/sub");
    at.write("release/sub/file", "sub data");
    at.relative_symlink_dir("sub", "release/sublink");
    at.relative_symlink_dir("release", "current");
    at.mkdir("fresh");

    ucmd.umask(0o022)
        .args(&["-RH", "current", "fresh/"])
        .succeeds();

    assert!(!at.is_symlink("fresh/current"));
    assert_eq!(at.read("fresh/current/app"), "app data");
    assert_eq!(at.read_symlink("fresh/current/tool"), "app");
    assert!(at.is_symlink("fresh/current/sublink"));
    assert_eq!(at.read_symlink("fresh/current/sublink"), "sub");
    assert_eq!(
        at.metadata("fresh/current").permissions().mode() & 0o777,
        0o700
    );
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_cli_dereference_directory_symlink_refuses_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("release");
    at.write("release/app", "app data");
    at.relative_symlink_dir("release", "current");
    at.mkdir("existing");
    at.write("existing/current", "keep me");

    ucmd.args(&["-RH", "current", "existing/"])
        .fails()
        .code_is(1)
        .stderr_only(
            "cp: cannot overwrite non-directory 'existing/current' with directory 'current'\n",
        );

    assert_eq!(at.read("existing/current"), "keep me");
}

#[test]
#[cfg(unix)]
fn test_cp_recursive_files_ending_in_backslash() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("a");
    at.touch("a/foo\\");
    ts.ucmd().args(&["-r", "a", "b"]).succeeds();
    assert!(at.file_exists("b/foo\\"));
}

#[test]
fn test_cp_no_preserve_target_directory() {
    /* Expected result:
    ├── a
    │   └── b
    │       └── c
    │           └── d
    │               └── f1
    ├── d
    │   └── f1
    └── e
        ├── b
        │   └── c
        │       └── d
        │           ├── c
        │           │   └── d
        │           │       └── f1
        │           └── f1
        ├── d
        │   └── f1
        ├── f2
        └── f3
     */

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir_all("a/b/c/d");
    at.touch("a/b/c/d/f1");
    ts.ucmd().args(&["-rT", "a", "e"]).succeeds();
    at.touch("e/f2");
    ts.ucmd().args(&["-rT", "a/", "e/"]).succeeds();
    at.touch("e/f3");
    ts.ucmd().args(&["-rvT", "a/b/c", "e/"]).succeeds();
    ts.ucmd().args(&["-rvT", "a/b/", "e/b/c/d/"]).succeeds();
    ts.ucmd().args(&["-rT", "a/b/c", "."]).succeeds();
    assert!(!at.dir_exists("e/a"));
    assert!(at.file_exists("e/b/c/d/f1"));
    assert!(at.file_exists("e/b/c/d/c/d/f1"));
    assert!(!at.dir_exists("e/c"));
    assert!(!at.dir_exists("e/c/d/b"));
    assert!(at.file_exists("e/d/f1"));
    assert!(at.file_exists("./d/f1"));
    assert!(at.file_exists("e/f2"));
    assert!(at.file_exists("e/f3"));
}

#[test]
fn test_cp_recurse_verbose_output() {
    let source_dir = "source_dir";
    let target_dir = "target_dir";
    let file = "file";
    #[cfg(not(windows))]
    let output = format!(
        "'{source_dir}' -> '{target_dir}'\n'{source_dir}/{file}' -> '{target_dir}/{file}'\n"
    );
    #[cfg(windows)]
    let output = format!(
        "'{source_dir}' -> '{target_dir}'\n'{source_dir}\\{file}' -> '{target_dir}\\{file}'\n"
    );
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(source_dir);
    at.touch(format!("{source_dir}/{file}"));

    ucmd.arg(source_dir)
        .arg(target_dir)
        .arg("-r")
        .arg("--verbose")
        .succeeds()
        .no_stderr()
        .stdout_is(output);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_cp_recurse_verbose_output_with_symlink() {
    let source_dir = "source_dir";
    let target_dir = "target_dir";
    let file = "file";
    let symlink = "symlink";
    #[cfg(not(windows))]
    let output = format!(
        "'{source_dir}' -> '{target_dir}'\n'{source_dir}/{symlink}' -> '{target_dir}/{symlink}'\n"
    );
    #[cfg(windows)]
    let output = format!(
        "'{source_dir}' -> '{target_dir}'\n'{source_dir}\\{symlink}' -> '{target_dir}\\{symlink}'\n"
    );
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(source_dir);
    at.touch(file);
    at.symlink_file(file, format!("{source_dir}/{symlink}").as_str());

    ucmd.arg(source_dir)
        .arg(target_dir)
        .arg("-r")
        .arg("--verbose")
        .succeeds()
        .no_stderr()
        .stdout_is(output);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
fn test_cp_recurse_verbose_output_with_symlink_already_exists() {
    let source_dir = "source_dir";
    let target_dir = "target_dir";
    let file = "file";
    let symlink = "symlink";
    #[cfg(not(windows))]
    let output = format!(
        "removed '{target_dir}/{symlink}'\n'{source_dir}/{symlink}' -> '{target_dir}/{symlink}'\n"
    );
    #[cfg(windows)]
    let output = format!(
        "removed '{target_dir}\\{symlink}'\n'{source_dir}\\{symlink}' -> '{target_dir}\\{symlink}'\n"
    );
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(source_dir);
    at.touch(file);
    at.symlink_file(file, format!("{source_dir}/{symlink}").as_str());
    at.mkdir(target_dir);
    at.symlink_file(file, format!("{target_dir}/{symlink}").as_str());

    ucmd.arg(source_dir)
        .arg(target_dir)
        .arg("-r")
        .arg("--verbose")
        .arg("-T")
        .succeeds()
        .no_stderr()
        .stdout_is(output);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_hlp_flag_ordering() {
    // GNU cp: "If more than one of -H, -L, and -P is specified, only the final one takes effect"
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file.txt");
    at.symlink_file("file.txt", "symlink");

    // -HP: P wins, copy symlink as symlink
    ucmd.args(&["-HP", "symlink", "dest_hp"]).succeeds();
    assert!(at.is_symlink("dest_hp"));

    // -PH: H wins, copy target file
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file.txt");
    at.symlink_file("file.txt", "symlink");
    ucmd.args(&["-PH", "symlink", "dest_ph"]).succeeds();
    assert!(!at.is_symlink("dest_ph"));
    assert!(at.file_exists("dest_ph"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_archive_deref_flag_ordering() {
    // (flags, expect_symlink): last flag wins; a/d imply -P, H/L dereference
    for (flags, expect_symlink) in [
        ("-Ha", true),
        ("-aH", false),
        ("-Hd", true),
        ("-dH", false),
        ("-La", true),
        ("-aL", false),
        ("-Ld", true),
        ("-dL", false),
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("file.txt");
        at.symlink_file("file.txt", "symlink");
        let dest = format!("dest{flags}");
        ucmd.args(&[flags, "symlink", &dest]).succeeds();
        assert_eq!(at.is_symlink(&dest), expect_symlink, "failed for {flags}");
    }
}

/// The last of -L/-H/-P wins, both for a symlink given on the command line
/// and for a symlink found while recursing. In particular a trailing -H
/// cancels an earlier -L for symlinks found while recursing.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_recursive_deref_flags_last_wins() {
    // (flags, top-level symlink kept as symlink, inner symlink kept as symlink)
    for (flags, top_symlink, inner_symlink) in [
        ("-LH", false, true),
        ("-HL", false, false),
        ("-LP", true, true),
        ("-PL", false, false),
        ("-HP", true, true),
        ("-PH", false, true),
        ("-LHP", true, true),
        ("-LPH", false, true),
        ("-PHL", false, false),
        ("-PLH", false, true),
        ("-HLP", true, true),
        ("-HPL", false, false),
    ] {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.mkdir("dir");
        at.write("dir/file", "x");
        fs::symlink("file", at.plus("dir/file_symlink")).unwrap();
        at.symlink_dir("dir", "dir_symlink");

        scene
            .ucmd()
            .args(&["-R", flags, "dir_symlink", "out"])
            .succeeds();
        assert_eq!(
            at.is_symlink("out"),
            top_symlink,
            "top-level symlink, failed for {flags}"
        );
        assert_eq!(
            at.is_symlink("out/file_symlink"),
            inner_symlink,
            "inner symlink, failed for {flags}"
        );
    }
}

/// `cp -RLH dir dir2`: -H comes last, so a symlink found while recursing is
/// copied as a symlink (from the busybox test suite, `cp -RLH`).
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_rlh_copies_inner_symlink_as_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("dir/file", "x");
    fs::symlink("file", at.plus("dir/file_symlink")).unwrap();

    ucmd.args(&["-RLH", "dir", "dir2"]).succeeds();
    assert!(at.is_symlink("dir2/file_symlink"));
    assert_eq!(at.resolve_link("dir2/file_symlink"), "file");
}

/// With --link and -H, a symlink found while recursing is hard-linked
/// itself rather than its target.
// Linux only, like the other hard-link tests: the Android emulator refuses hard links.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_recursive_link_cli_deref_keeps_inner_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("dir/file", "x");
    fs::symlink("file", at.plus("dir/file_symlink")).unwrap();

    ucmd.args(&["-RH", "--link", "dir", "dir2"]).succeeds();
    assert!(at.is_symlink("dir2/file_symlink"));
}

/// Regression test: -a keeps recursion when combined with -L/-H/-d.
/// <https://github.com/uutils/coreutils/issues/13207>
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_deref_preserves_recursive() {
    for flags in ["-afL", "-aLf", "-aHL", "-adL"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir("srcdir");
        at.touch("srcdir/file.txt");
        let dest = format!("dest_{}", flags.replace('-', ""));
        ucmd.args(&[flags, "srcdir", &dest]).succeeds();
        assert!(
            at.file_exists(format!("{dest}/file.txt")),
            "failed for {flags}: destination file missing"
        );
    }
}

/// -aL should preserve file permissions (--preserve=all from -a).
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_deref_preserves_mode() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("srcdir");
    at.touch("srcdir/file.txt");
    at.set_mode("srcdir/file.txt", 0o705);
    ucmd.args(&["-aL", "srcdir", "dest"]).succeeds();
    let mode = at.metadata("dest/file.txt").permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o705,
        "-aL should preserve mode, got 0o{mode:o}"
    );
}

/// -dL should preserve hardlinks (--preserve=links from -d survives -L override).
#[test]
#[cfg(target_os = "linux")]
fn test_cp_no_deref_preserve_with_deref_keeps_hardlinks() {
    use std::os::linux::fs::MetadataExt;
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file1");
    at.hard_link("file1", "file2");
    at.mkdir("target_dir");
    ucmd.args(&["-dL", "file1", "file2", "target_dir"])
        .succeeds();
    // -dL: hardlink preserved → target_dir/file1 should have nlink == 2
    // (both file1 and file2 point to the same inode in target_dir)
    let nlink = at.metadata("target_dir/file1").st_nlink();
    assert_eq!(
        nlink, 2,
        "-dL should preserve hardlinks (expected nlink=2, got nlink={nlink})"
    );
}

/// -aL inside a directory: inner symlinks should be dereferenced,
/// while -a preserves them (last-flag-wins for dereference).
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_deref_symlinks_inside_dir() {
    use std::os::unix::fs::symlink;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("srcdir");
    at.touch("srcdir/real.txt");
    symlink("real.txt", at.plus("srcdir/link.txt")).unwrap();

    // -a (no deref): inner symlinks preserved
    scene.ucmd().args(&["-a", "srcdir", "dest_a"]).succeeds();
    assert!(
        at.is_symlink("dest_a/link.txt"),
        "-a: inner symlink should be preserved"
    );

    // -aL (last is -L, deref): inner symlinks dereferenced
    scene.ucmd().args(&["-aL", "srcdir", "dest_aL"]).succeeds();
    assert!(
        !at.is_symlink("dest_aL/link.txt"),
        "-aL: inner symlink should be dereferenced"
    );

    // -La (last is -a, no deref): inner symlinks preserved
    scene.ucmd().args(&["-La", "srcdir", "dest_La"]).succeeds();
    assert!(
        at.is_symlink("dest_La/link.txt"),
        "-La: inner symlink should be preserved"
    );
}

/// -aH: inner symlinks preserved (a wins for recursive), CLI symlinks followed (H wins for CLI).
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_cli_deref_inner_preserved() {
    use std::os::unix::fs::symlink;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("srcdir");
    at.touch("srcdir/real.txt");
    symlink("real.txt", at.plus("srcdir/link.txt")).unwrap();

    // -aH: CLI symlink dereferenced, inner symlinks preserved
    scene.ucmd().args(&["-aH", "srcdir", "dest_aH"]).succeeds();
    assert!(
        at.is_symlink("dest_aH/link.txt"),
        "-aH: inner symlink should be preserved (a wins for recursive)"
    );

    // -Ha: CLI + inner symlinks preserved (a wins since last)
    scene.ucmd().args(&["-Ha", "srcdir", "dest_Ha"]).succeeds();
    assert!(
        at.is_symlink("dest_Ha/link.txt"),
        "-Ha: inner symlink should be preserved (a is last)"
    );
}

/// Precedence: repeating the same flag should take the last position.
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_archive_deref_repeated_flag_last_wins() {
    use std::os::unix::fs::symlink;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("srcdir");
    at.touch("srcdir/real.txt");
    symlink("real.txt", at.plus("srcdir/link.txt")).unwrap();

    // -aL -a: -a is last, inner symlinks preserved
    scene
        .ucmd()
        .args(&["-aL", "-a", "srcdir", "dest"])
        .succeeds();
    assert!(
        at.is_symlink("dest/link.txt"),
        "-aL -a: last -a should preserve inner symlinks"
    );

    // -La -L: -L is last, inner symlinks dereferenced
    scene
        .ucmd()
        .args(&["-La", "-L", "srcdir", "dest2"])
        .succeeds();
    assert!(
        !at.is_symlink("dest2/link.txt"),
        "-La -L: last -L should dereference inner symlinks"
    );
}

#[test]
fn test_cp_circular_symbolic_links_in_directory() {
    let source_dir = "source_dir";
    let target_dir = "target_dir";
    let (at, mut ucmd) = at_and_ucmd!();
    let separator = std::path::MAIN_SEPARATOR_STR;

    at.mkdir(source_dir);
    at.symlink_file(
        format!("{source_dir}/a").as_str(),
        format!("{source_dir}/b").as_str(),
    );
    at.symlink_file(
        format!("{source_dir}/b").as_str(),
        format!("{source_dir}/a").as_str(),
    );

    ucmd.arg(source_dir)
        .arg(target_dir)
        .arg("-rL")
        .fails_with_code(1)
        .stderr_contains(format!(
            "IO error for operation on {source_dir}{separator}a"
        ))
        .stderr_contains(format!(
            "IO error for operation on {source_dir}{separator}b"
        ));
}

/// Test that copying to an existing file maintains its permissions, unix only because `.mode()` only
/// works on Unix
#[test]
#[cfg(unix)]
fn test_cp_to_existing_file_permissions() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("src");
    at.touch("dst");

    let src_path = at.plus("src");
    let dst_path = at.plus("dst");

    let mut src_permissions = std::fs::metadata(&src_path).unwrap().permissions();
    src_permissions.set_readonly(true);
    set_permissions(&src_path, src_permissions).unwrap();

    let dst_mode = std::fs::metadata(&dst_path).unwrap().permissions().mode();

    ucmd.args(&["src", "dst"]).succeeds();

    let new_dst_mode = std::fs::metadata(&dst_path).unwrap().permissions().mode();
    assert_eq!(dst_mode, new_dst_mode);
}

/// Test xattr ENOTSUP handling: -a/--preserve=all silent, --preserve=xattr errors
#[test]
#[cfg(target_os = "linux")]
fn test_cp_xattr_enotsup_handling() {
    use std::process::Command;
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("src", "x");

    // Check if setfattr is available and source fs supports xattrs
    if !Command::new("setfattr")
        .args(["-n", "user.t", "-v", "v", &at.plus_as_string("src")])
        .status()
        .is_ok_and(|s| s.success())
    {
        return; // Skip: setfattr not available or source doesn't support xattrs
    }

    // Check if /dev/shm exists
    if !Path::new("/dev/shm").exists() {
        return; // Skip: /dev/shm not available
    }

    // Check if /dev/shm actually doesn't support xattrs by trying to set one
    let shm_test_file = "/dev/shm/xattr_test_probe";
    std::fs::write(shm_test_file, "test").ok();
    let shm_supports_xattr = Command::new("setfattr")
        .args(["-n", "user.t", "-v", "v", shm_test_file])
        .status()
        .is_ok_and(|s| s.success());
    std::fs::remove_file(shm_test_file).ok();

    if shm_supports_xattr {
        return; // Skip: /dev/shm supports xattrs on this system
    }

    // -a: silent success
    scene
        .ucmd()
        .args(&["-a", &at.plus_as_string("src"), "/dev/shm/t1"])
        .succeeds()
        .no_stderr();
    // --preserve=all: silent success
    scene
        .ucmd()
        .args(&["--preserve=all", &at.plus_as_string("src"), "/dev/shm/t2"])
        .succeeds()
        .no_stderr();
    // --preserve=xattr: must fail with proper message
    scene
        .ucmd()
        .args(&["--preserve=xattr", &at.plus_as_string("src"), "/dev/shm/t3"])
        .fails()
        .stderr_contains("setting attributes")
        .stderr_contains("Operation not supported");
    for f in ["/dev/shm/t1", "/dev/shm/t2", "/dev/shm/t3"] {
        std::fs::remove_file(f).ok();
    }
}

/// A failed --preserve=xattr must not empty the already-copied destination;
/// only a failure to preserve the SELinux context empties it.
#[test]
#[cfg(target_os = "linux")]
fn test_cp_xattr_failure_keeps_dest_contents() {
    use std::process::Command;
    let scene = TestScenario::new(util_name!());

    // tmpfs accepts large user-xattr values while ext4 and friends cap them
    // near the block size, so copying such a source out of tmpfs makes
    // --preserve=xattr fail only after the file data has been written.
    // The fixtures dir may itself be on tmpfs, so put the destination in
    // target/tmp, which lives on the build filesystem.
    let big_value = "y".repeat(9_100);
    let pid = std::process::id();
    let source = format!("/dev/shm/cp_keep_dest_{pid}");
    let dest_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cp_keep_dest_{pid}"));
    if std_fs::write(&source, "kept content").is_err() || std_fs::create_dir(&dest_dir).is_err() {
        return; // skip: no usable /dev/shm or target/tmp
    }
    let source_accepts = Command::new("setfattr")
        .args(["-n", "user.huge", "-v", &big_value, &source])
        .status()
        .is_ok_and(|s| s.success());
    let probe = dest_dir.join("probe");
    std_fs::write(&probe, "x").unwrap();
    let dest_rejects = !Command::new("setfattr")
        .args(["-n", "user.huge", "-v", &big_value])
        .arg(&probe)
        .status()
        .is_ok_and(|s| s.success());
    if !source_accepts || !dest_rejects {
        std_fs::remove_file(&source).ok();
        std_fs::remove_dir_all(&dest_dir).ok();
        return; // skip: this filesystem combination cannot produce the failure
    }

    let out = dest_dir.join("out");
    scene
        .ucmd()
        .arg("--preserve=xattr")
        .arg(&source)
        .arg(&out)
        .fails()
        .stderr_contains("setting attributes");
    assert_eq!(std_fs::read_to_string(&out).unwrap(), "kept content");

    // A read-only source propagates its mode to the destination; the failure
    // handling must neither empty the file nor leave the mode altered.
    set_permissions(&source, std_fs::Permissions::from_mode(0o444)).unwrap();
    let out_ro = dest_dir.join("out_ro");
    scene
        .ucmd()
        .arg("--preserve=xattr")
        .arg(&source)
        .arg(&out_ro)
        .fails()
        .stderr_contains("setting attributes");
    assert_eq!(std_fs::read_to_string(&out_ro).unwrap(), "kept content");
    assert_eq!(
        std_fs::metadata(&out_ro).unwrap().mode() & 0o777,
        0o444,
        "destination mode should stay read-only"
    );

    std_fs::remove_file(&source).ok();
    set_permissions(&out_ro, std_fs::Permissions::from_mode(0o644)).ok();
    std_fs::remove_dir_all(&dest_dir).ok();
}

/// An xattr the destination refuses must not stop the other xattrs from being
/// copied. cp still reports the failure and exits 1. tmpfs takes large values
/// while ext4 caps a value at one block, so the large attributes fail there
/// and the small ones must survive.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_preserve_xattr_failure_keeps_the_rest() {
    use rustc_hash::FxHashMap;
    use std::ffi::OsStr;
    use tempfile::TempDir;
    use uucore::fsxattr::{apply_xattrs, retrieve_xattrs};

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let too_big = vec![b'x'; 8000];
    at.touch("probe");
    let probe = FxHashMap::from_iter([(OsString::from("user.probe"), too_big.clone())]);
    if apply_xattrs(at.plus("probe"), probe).is_ok() {
        println!("test skipped: the destination filesystem accepts large xattr values");
        return;
    }

    // tmpfs lists attributes sorted by name, so interleaving the names puts a
    // refused attribute before a kept one whichever way the list is sorted.
    let attrs: FxHashMap<OsString, Vec<u8>> = [
        ("user.a_kept", b"first".to_vec()),
        ("user.b_too_big", too_big.clone()),
        ("user.c_kept", b"middle".to_vec()),
        ("user.d_too_big", too_big),
        ("user.e_kept", b"last".to_vec()),
    ]
    .into_iter()
    .map(|(name, value)| (OsString::from(name), value))
    .collect();

    let src_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let file = src_dir.path().join("file");
    let dir = src_dir.path().join("dir");
    std_fs::write(&file, "content").unwrap();
    std_fs::create_dir(&dir).unwrap();
    if apply_xattrs(&file, attrs.clone()).is_err() {
        println!("test skipped: /dev/shm does not accept user xattrs");
        return;
    }
    apply_xattrs(&dir, attrs.clone()).unwrap();

    // A regular file is copied through file descriptors, a directory by path.
    for (src, dest) in [(&file, "file"), (&dir, "dir")] {
        scene
            .ucmd()
            .args(&["-r", "--preserve=xattr"])
            .arg(src)
            .arg(dest)
            .fails_with_code(1)
            .stderr_contains(format!("cp: setting attributes for '{dest}"));

        let copied = retrieve_xattrs(at.plus(dest)).unwrap();
        for name in ["user.a_kept", "user.c_kept", "user.e_kept"] {
            let name = OsStr::new(name);
            assert_eq!(copied.get(name), attrs.get(name), "{name:?} on {dest}");
        }
    }
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(not(windows))]
fn test_cp_preserve_directory_permissions_by_default() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dir = "a/b/c/d";
    let file = "foo.txt";

    at.mkdir_all(dir);

    let file_path = format!("{dir}/{file}");

    at.touch(file_path);

    scene.cmd("chmod").arg("-R").arg("555").arg("a").succeeds();
    scene.cmd("cp").arg("-r").arg("a").arg("b").succeeds();

    scene.ucmd().arg("-r").arg("a").arg("c").succeeds();

    // only verify owner bits on Android
    if cfg!(target_os = "android") {
        assert_eq!(at.metadata("b").mode() & 0o700, 0o500);
        assert_eq!(at.metadata("b/b").mode() & 0o700, 0o500);
        assert_eq!(at.metadata("b/b/c").mode() & 0o700, 0o500);
        assert_eq!(at.metadata("b/b/c/d").mode() & 0o700, 0o500);

        assert_eq!(at.metadata("c").mode() & 0o700, 0o500);
        assert_eq!(at.metadata("c/b").mode() & 0o700, 0o500);
        assert_eq!(at.metadata("c/b/c").mode() & 0o700, 0o500);
        assert_eq!(at.metadata("c/b/c/d").mode() & 0o700, 0o500);
    } else {
        assert_eq!(at.metadata("b").mode(), 0o40555);
        assert_eq!(at.metadata("b/b").mode(), 0o40555);
        assert_eq!(at.metadata("b/b/c").mode(), 0o40555);
        assert_eq!(at.metadata("b/b/c/d").mode(), 0o40555);

        assert_eq!(at.metadata("c").mode(), 0o40555);
        assert_eq!(at.metadata("c/b").mode(), 0o40555);
        assert_eq!(at.metadata("c/b/c").mode(), 0o40555);
        assert_eq!(at.metadata("c/b/c/d").mode(), 0o40555);
    }
}

#[test]
#[cfg(not(windows))]
fn test_cp_existing_perm_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene
        .cmd("mkdir")
        .arg("-p")
        .arg("-m")
        .arg("ug-s,u=rwx,g=rwx,o=rx")
        .arg("src/dir")
        .umask(0o022)
        .succeeds();
    scene
        .cmd("mkdir")
        .arg("-p")
        .arg("-m")
        .arg("ug-s,u=rwx,g=,o=")
        .arg("dst/dir")
        .umask(0o022)
        .succeeds();

    scene.ucmd().arg("-r").arg("src/.").arg("dst/").succeeds();

    let mode = at.metadata("dst/dir").mode();

    assert_eq!(mode, 0o40700);
}

#[test]
#[cfg(not(windows))]
fn test_cp_gnu_preserve_mode() {
    use std::io;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    scene.cmd("mkdir").arg("d1").succeeds();
    scene.cmd("mkdir").arg("d2").succeeds();
    scene.cmd("chmod").arg("705").arg("d2").succeeds();

    scene
        .ucmd()
        .arg("--no-preserve=mode")
        .arg("-r")
        .arg("d2")
        .arg("d3")
        .set_stdout(io::stdout())
        .succeeds();

    let d1_mode = at.metadata("d1").mode();
    let d3_mode = at.metadata("d3").mode();

    assert_eq!(d1_mode, d3_mode);
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_a_z_overrides_context() {
    // Verifies -aZ succeeds (-Z overrides implicit --preserve=context from -a)
    use uucore::selinux::set_selinux_security_context;

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");

    let ctx = "unconfined_u:object_r:user_tmp_t:s0".to_string();
    if set_selinux_security_context(&at.plus("src"), Some(&ctx)).is_err() {
        return;
    }

    ucmd.args(&["-aZ", "src", "dst"]).succeeds();
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_a_preserves_context() {
    use uucore::selinux::{get_selinux_security_context, set_selinux_security_context};

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");

    let ctx = "unconfined_u:object_r:user_tmp_t:s0".to_string();
    if set_selinux_security_context(&at.plus("src"), Some(&ctx)).is_err() {
        return;
    }

    let src_ctx = get_selinux_security_context(&at.plus("src"), false).unwrap();
    ucmd.args(&["-a", "src", "dst"]).succeeds();
    let dst_ctx = get_selinux_security_context(&at.plus("dst"), false).unwrap();

    assert_eq!(src_ctx, dst_ctx, "-a should preserve SELinux context");
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_cp_preserve_context_with_z_fails() {
    for arg in ["-Z", "--context"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("src");
        ucmd.args(&["--preserve=context", arg, "src", "dst"])
            .fails()
            .stderr_contains("cannot combine");
    }
}

// Covers the happy path for issue #9750: when chown succeeds (src owner ==
// current user), `cp -p` preserves setuid/setgid. The failure-path behavior —
// stripping setuid/setgid when chown cannot preserve ownership — requires a
// multi-user setup (source owned by a different uid, cp run as non-root) and
// is exercised by GNU's test suite; documenting here as future coverage.
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_preserve_setuid_when_chown_succeeds() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    at.set_mode("src", 0o4755);

    ucmd.arg("-p").arg("src").arg("dst").succeeds();

    let mode = at.metadata("dst").mode() & 0o7777;
    assert_eq!(
        mode & 0o4000,
        0o4000,
        "setuid bit should be preserved when chown succeeds (got mode {mode:o})"
    );
}

// A non-root user cannot give the copy root's ownership. Like GNU, that
// permission failure is not reported.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(unix)]
fn test_cp_preserve_root_owned_file_as_non_root_is_silent() {
    // Android has no /etc/passwd, so use /etc/hosts. Skip where it is missing
    // or not owned by root, since then there is nothing to preserve.
    let path = "/etc/hosts";
    let root_owned = Path::new(path).metadata().is_ok_and(|m| m.uid() == 0);
    if rustix::process::geteuid().is_root() || !root_owned {
        println!("Skipping test as root or without a root-owned system file");
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-p", path, "dst"]).succeeds().no_stderr();
    assert!(at.file_exists("dst"));
}

// A copy that cannot keep the owner keeps none of the special mode bits either.
// A new directory that only gets its mode by default does keep the sticky bit.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[rstest]
#[case::preserved("-p", 0o777)]
#[case::by_default("--preserve=ownership", 0o1755)]
#[cfg(target_os = "linux")]
fn test_cp_sticky_directory_without_ownership(#[case] option: &str, #[case] expected: u32) {
    // `/tmp` is a sticky directory of another user that anyone can copy from
    let tmp = Path::new("/tmp").metadata();
    if rustix::process::geteuid().is_root()
        || !tmp.is_ok_and(|m| m.uid() == 0 && m.mode() & 0o7777 == 0o1777)
    {
        println!("Skipping test as root or without a sticky /tmp owned by root");
        return;
    }
    let source = tempfile::NamedTempFile::new_in("/tmp").unwrap();
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dst");

    ucmd.args(&[option, "--parents"])
        .arg(source.path())
        .arg("dst")
        .umask(0o022)
        .succeeds()
        .no_stderr();
    assert_eq!(at.metadata("dst/tmp").mode() & 0o7777, expected);
}

// The setuid/setgid bits are only applied once the ownership has been set
// (like GNU), so a mode-preserving copy must still end up with them, while a
// plain copy drops them.
#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(unix)]
fn test_cp_setuid_setgid_applied_after_ownership() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("src");
    at.set_mode("src", 0o6755);

    for (i, (args, expected)) in [
        (&[][..], 0o755),
        (&["-p"][..], 0o6755),
        (&["-a"][..], 0o6755),
        (&["--preserve=mode"][..], 0o6755),
        (&["--preserve=mode,ownership"][..], 0o6755),
    ]
    .into_iter()
    .enumerate()
    {
        let dst = format!("dst{i}");
        scene
            .ucmd()
            .umask(0o022)
            .args(args)
            .arg("src")
            .arg(&dst)
            .succeeds();
        assert_eq!(
            at.metadata(&dst).mode() & 0o7777,
            expected,
            "cp {args:?} src {dst}"
        );
    }
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(all(unix, not(target_vendor = "apple")))]
fn test_cp_recursive_non_utf8_source() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir(OsStr::from_bytes(b"dir\x80"));
    at.mkdir("dir2");
    at.touch(OsStr::from_bytes(b"dir\x80/a"));

    ucmd.arg("-r")
        .arg(OsStr::from_bytes(b"dir\x80/."))
        .arg("dir2")
        .succeeds()
        .no_output();

    assert!(at.plus("dir2").join("a").exists());
}

// Regression guard for issue #10011: cp now creates the destination with
// mode 0o600 instead of the umask-derived 0o666, so another user in a
// shared directory cannot open the file through its permissive initial
// mode before cp applies the final permissions. The final mode must still
// match the source mode masked by the running umask, so no user-visible
// behavior changes.
#[test]
#[cfg(unix)]
fn test_cp_final_mode_unchanged_after_restrictive_create() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    at.set_mode("src", 0o644);

    ucmd.umask(0o022).arg("src").arg("dst").succeeds();

    let mode = at.metadata("dst").mode() & 0o777;
    assert_eq!(
        mode, 0o644,
        "dst final mode should match source & ~umask (got {mode:o})"
    );
}

// Sanity check for the `-P` happy path: a symlink source is copied as a
// symlink, not by following it. The actual `O_NOFOLLOW` invariant for
// issue #10017 (path swap to a symlink between lstat and open) cannot be
// raced deterministically from a unit test; that is locked in by the
// strace check in util/check-safe-traversal.sh, which fails if a future
// change drops `O_NOFOLLOW` from the source open under `-P`.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_no_dereference_copies_symlink_as_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("target", "secret target contents");
    at.symlink_file("target", "src_link");

    ucmd.arg("-P").arg("src_link").arg("dst").succeeds();
    assert!(at.symlink_exists("dst"));
    assert!(at.read_symlink("dst").ends_with("target"));
}

// Regression for GNU tests/cp/deref-slink: when the destination exists as
// a symlink, `cp -d` (which implies --no-dereference for the source) must
// still follow the destination symlink and overwrite the link's target.
// `-P`/`-d` only forbids dereferencing on the source side; applying
// O_NOFOLLOW to the dest open broke this and surfaced as ELOOP.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_cp_d_overwrites_existing_symlink_dest() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.touch("slink-target");
    at.symlink_file("slink-target", "slink");

    ucmd.arg("-d").arg("f").arg("slink").succeeds();

    // The destination symlink itself remains a symlink (GNU follows it
    // through to the target rather than replacing it).
    assert!(at.symlink_exists("slink"));
    assert!(at.read_symlink("slink").ends_with("slink-target"));
}

// Regression for GNU tests/cp/acl: `cp -p` must preserve POSIX ACLs on
// Linux. ACLs are part of GNU's `mode` preservation, not its `xattr`
// preservation, so the default-no-xattr change in #9704 must not strip
// them. Only runs when `setfacl` is available so non-ACL filesystems and
// non-Linux CI do not flag spurious failures.
#[uutests::wasi_ignore(AclXattrPreservationFails)]
#[test]
#[cfg(target_os = "linux")]
fn test_cp_p_preserves_posix_acls() {
    use std::process::Command;

    if Command::new("setfacl").arg("--version").output().is_err() {
        return;
    }
    if Command::new("getfacl").arg("--version").output().is_err() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");

    let setfacl = Command::new("setfacl")
        .arg("-m")
        .arg("user:bin:rw-")
        .arg(at.plus("src"))
        .status();
    let Ok(status) = setfacl else { return };
    if !status.success() {
        // Filesystem doesn't support ACLs; skip.
        return;
    }

    ucmd.arg("-p").arg("src").arg("dst").succeeds();

    let src_acl = Command::new("getfacl")
        .arg("--omit-header")
        .arg(at.plus("src"))
        .output()
        .unwrap();
    let dst_acl = Command::new("getfacl")
        .arg("--omit-header")
        .arg(at.plus("dst"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&src_acl.stdout),
        String::from_utf8_lossy(&dst_acl.stdout),
        "cp -p must preserve POSIX ACLs (GNU tests/cp/acl regression)",
    );
}

// ACLs are part of the mode, so `cp -p` from a file without an ACL must not
// leave one on the copy.
#[uutests::wasi_ignore(AclXattrPreservationFails)]
#[rstest]
#[case::existing_file("user:bin:rw-", "dir/dest")]
#[case::default_acl_of_the_directory("default:user:bin:rwx", "dir")]
#[cfg(target_os = "linux")]
fn test_cp_p_removes_posix_acls_missing_from_source(#[case] acl: &str, #[case] target: &str) {
    use std::process::Command;

    if Command::new("getfacl").arg("--version").output().is_err() {
        return;
    }

    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("src");
    at.set_mode("src", 0o640);
    at.mkdir("dir");
    if target == "dir/dest" {
        at.touch(target);
    }

    let setfacl = Command::new("setfacl")
        .arg("-m")
        .arg(acl)
        .arg(at.plus(target))
        .status();
    let Ok(status) = setfacl else { return };
    if !status.success() {
        // Filesystem doesn't support ACLs; skip.
        return;
    }

    ucmd.arg("-p").arg("src").arg("dir/dest").succeeds();

    let dest_acl = Command::new("getfacl")
        .arg("--omit-header")
        .arg(at.plus("dir/dest"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&dest_acl.stdout).trim(),
        "user::rw-\ngroup::r--\nother::---",
    );
}

// `cp -r` without -p only copies the mode bits of the directories it
// creates, like GNU; it must not copy their access or default ACLs.
// `cp -rp` preserves them, as ACLs are part of the mode.
#[test]
#[cfg(target_os = "linux")]
#[cfg_attr(wasi_runner, ignore = "WASI: ACL/xattr syscalls are not implemented")]
fn test_cp_r_copies_dir_posix_acls_only_with_p() {
    use std::process::Command;

    if Command::new("setfacl").arg("--version").output().is_err() {
        return;
    }
    if Command::new("getfacl").arg("--version").output().is_err() {
        return;
    }

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("src");

    let setfacl = Command::new("setfacl")
        .arg("-m")
        .arg("user:bin:rwx,default:user:bin:rwx")
        .arg(at.plus("src"))
        .status();
    let Ok(status) = setfacl else { return };
    if !status.success() {
        // Filesystem doesn't support ACLs; skip.
        return;
    }

    let getfacl = |dir: &str| {
        let output = Command::new("getfacl")
            .arg("--omit-header")
            .arg(at.plus(dir))
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    };

    scene.ucmd().arg("-r").arg("src").arg("dst").succeeds();
    let dst_acl = getfacl("dst");
    assert!(
        !dst_acl.contains("user:bin:"),
        "cp -r must not copy POSIX ACLs:\n{dst_acl}",
    );

    scene.ucmd().arg("-rp").arg("src").arg("dst_p").succeeds();
    assert_eq!(
        getfacl("src"),
        getfacl("dst_p"),
        "cp -rp must preserve the access and default POSIX ACLs of a directory",
    );
}

#[test]
fn test_progressbar_inexistent_source() {
    let (_, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-g")
        .arg("inexistent1")
        .arg("inexistent2")
        .fails_with_code(1)
        .stderr_contains("cp: cannot stat 'inexistent1': No such file or directory");
}

#[rstest]
#[case::plain(&[])]
#[case::recursive(&["-r"])]
#[cfg(unix)]
fn test_cp_source_with_trailing_slash_on_file(#[case] flags: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.args(flags)
        .args(&["f/", "dest"])
        .fails_with_code(1)
        .stderr_only("cp: cannot stat 'f/': Not a directory\n");
    assert!(!at.file_exists("dest"));
}

#[test]
#[cfg(unix)]
#[cfg_attr(wasi_runner, ignore = "WASI: no chmod syscall")]
fn test_cp_source_in_unsearchable_dir() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    at.touch("d/f");
    at.set_mode("d", 0);
    ucmd.args(&["d/f", "dest"])
        .fails_with_code(1)
        .stderr_only("cp: cannot stat 'd/f': Permission denied\n");
    at.set_mode("d", 0o755);
    assert!(!at.file_exists("dest"));
}

#[cfg(unix)]
#[rstest]
#[case::no_clobber_skip("--no-clobber", Some(200), false)]
#[case::no_clobber_copy("--no-clobber", None, true)]
#[case::update_none_skip("--update=none", Some(200), false)]
#[case::update_none_copy("--update=none", None, true)]
#[case::update_older_skip("--update=older", Some(200), false)]
#[case::update_equal_skip("--update=older", Some(100), false)]
#[case::update_older_copy("--update=older", Some(50), true)]
#[case::update_missing_copy("--update=older", None, true)]
#[uutests::wasi_ignore(NoSubprocessSpawning)]
fn test_progressbar_copy_or_skip(
    #[case] flag: &str,
    #[case] dest_mtime: Option<i64>,
    #[case] copied: bool,
    #[values("", "new contents")] content: &str,
    #[values(false, true)] terminal: bool,
) {
    use filetime::FileTime;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("source", content);
    filetime::set_file_mtime(at.plus("source"), FileTime::from_unix_time(100, 0)).unwrap();
    if let Some(time) = dest_mtime {
        at.write("dest", "keep me");
        filetime::set_file_mtime(at.plus("dest"), FileTime::from_unix_time(time, 0)).unwrap();
    }
    if terminal {
        ucmd.terminal_sim_stderr();
    }
    let result = ucmd
        .env("TERM", "xterm")
        .args(&[flag, "--progress", "--verbose", "-T", "source", "dest"])
        .succeeds();
    if copied {
        result.stdout_is("'source' -> 'dest'\n");
        if terminal {
            result.stderr_contains("cp: [");
        } else {
            result.no_stderr();
        }
    } else {
        result.no_output();
    }
    assert_eq!(at.read("dest"), if copied { content } else { "keep me" });
}

#[test]
#[cfg(all(unix, not(target_os = "wasi")))]
fn test_recursive_copy_unwritable_destination_keeps_error_context() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("source");
    at.mkdir("dest");
    at.mkdir("dest/source");
    at.write("source/blocked", "new contents");
    at.write("source/readable", "copied");
    at.write("dest/source/blocked", "keep contents");
    at.set_mode("dest/source/blocked", 0o440);

    // WASI uses std::fs::copy, which reports a combined source/destination context.
    let expected_error = if cfg!(wasi_runner) {
        "cp: 'source/blocked' -> 'dest/source/blocked': Permission denied\n"
    } else {
        "cp: cannot create regular file 'dest/source/blocked': Permission denied\n"
    };

    scene
        .ucmd()
        .args(&["-r", "source", "dest"])
        .fails_with_code(1)
        .stderr_only(expected_error);
    assert_eq!(at.read("dest/source/blocked"), "keep contents");
    assert_eq!(at.read("dest/source/readable"), "copied");
}

#[test]
#[cfg(unix)]
fn test_cp_parents_verbose_quotes_directories() {
    for recursive in [false, true] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.mkdir_all("a/it's");
        at.touch("a/it's/f");
        at.mkdir("d");
        let source = if recursive {
            ucmd.arg("-r");
            "a/it's"
        } else {
            "a/it's/f"
        };
        let result = ucmd.args(&["-v", "--parents", source, "d"]).succeeds();
        result.stdout_contains("'a' -> 'd/a'\n\"a/it's\" -> \"d/a/it's\"\n");
    }
}

/// Each symlink leads to the directory with the target: no copy is copied again.
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_cp_directories_into_themselves_through_symlinks() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("dir/new");
    at.write("dir/file", "content");
    let sources = ["a", "b", "c", "d", "e"];
    for source in sources {
        at.mkdir(source);
        at.relative_symlink_dir("../dir", format!("{source}/link"));
    }

    ucmd.arg("-RL")
        .args(&sources)
        .arg("dir/new")
        .fails_with_code(1);
    for source in sources {
        assert_eq!(at.read(format!("dir/new/{source}/link/file")), "content");
        for other in sources {
            let copy = format!("dir/new/{source}/link/new/{other}");
            assert!(!at.plus(&copy).exists(), "{copy}");
        }
    }
}

/// A finished copy can be copied again if a symlink leads right to it.
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_cp_symlink_to_merged_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("dir/sub/new");
    at.write("dir/sub/new/file", "content");
    at.mkdir_all("target/sub");
    at.write("target/sub/old", "old");
    at.relative_symlink_dir("../target/sub", "dir/link");

    ucmd.args(&["-RL", "dir/.", "target"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("target/link/old"), "old");
}

/// The target already has directories with the names of the sources, or `--parents` creates them.
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[rstest]
#[case::existing_directories("-RL", "", true)]
#[case::parents("-RL --parents", "/link", false)]
#[cfg(unix)]
fn test_cp_directories_into_themselves_through_deeper_symlinks(
    #[case] options: &str,
    #[case] suffix: &str,
    #[case] exist: bool,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/x");
    at.touch("a/file");
    let sources: Vec<String> = (0..7).map(|i| format!("p{i}")).collect();
    for source in &sources {
        at.mkdir(source);
        at.relative_symlink_dir("../a", format!("{source}/link"));
        if exist {
            at.mkdir(format!("a/x/{source}"));
        }
    }

    ucmd.args(&options.split(' ').collect::<Vec<_>>())
        .args(
            &sources
                .iter()
                .map(|s| format!("{s}{suffix}"))
                .collect::<Vec<_>>(),
        )
        .arg("a/x")
        .fails_with_code(1)
        .stderr_contains("into itself");
    // Each source used to double the number of copies.
    let copies = walkdir::WalkDir::new(at.plus("a/x")).into_iter().count();
    assert!(copies < 150, "{copies}");
}
