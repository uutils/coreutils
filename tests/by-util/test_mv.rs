// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore mydir hardlinked tmpfs notty unwriteable myfolder SRCDATA DSTDATA REALDATA realfile ENOTDIR somedir
// spell-checker:ignore dirattr dirvalue setfattr getfattr

use rstest::rstest;
use std::io::Write;
#[cfg(not(any(
    windows,
    target_os = "freebsd",
    target_os = "openbsd",
    target_vendor = "apple"
)))]
use std::path::Path;
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
use uucore::selinux::get_getfattr_output;
use uutests::new_ucmd;
#[cfg(unix)]
use uutests::util::TerminalSimulation;
use uutests::util::TestScenario;
use uutests::{at_and_ucmd, util_name};

#[test]
fn test_mv_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_mv_missing_dest() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "dir";

    at.mkdir(dir);

    ucmd.arg(dir).fails();
}

#[test]
fn test_mv_rename_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir1 = "test_mv_rename_dir";
    let dir2 = "test_mv_rename_dir2";

    at.mkdir(dir1);

    ucmd.arg(dir1).arg(dir2).succeeds().no_stderr();

    assert!(at.dir_exists(dir2));
}

#[test]
fn test_mv_rename_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "test_mv_rename_file";
    let file2 = "test_mv_rename_file2";

    at.touch(file1);

    ucmd.arg(file1).arg(file2).succeeds().no_stderr();
    assert!(at.file_exists(file2));
}

#[test]
fn test_mv_with_source_file_opened_and_target_file_exists() {
    let (at, mut ucmd) = at_and_ucmd!();

    let src = "source_file_opened";
    let dst = "target_file_exists";

    let f = at.make_file(src);

    at.touch(dst);

    ucmd.arg(src).arg(dst).succeeds().no_output();

    drop(f);
}

#[test]
fn test_mv_move_file_into_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_mv_move_file_into_dir_dir";
    let file = "test_mv_move_file_into_dir_file";

    at.mkdir(dir);
    at.touch(file);

    ucmd.arg(file).arg(dir).succeeds().no_stderr();

    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_mv_move_file_into_dir_with_target_arg() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_mv_move_file_into_dir_with_target_arg_dir";
    let file = "test_mv_move_file_into_dir_with_target_arg_file";

    at.mkdir(dir);
    at.touch(file);

    ucmd.arg("--target")
        .arg(dir)
        .arg(file)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_mv_move_file_into_file_with_target_arg() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "test_mv_move_file_into_file_with_target_arg_file1";
    let file2 = "test_mv_move_file_into_file_with_target_arg_file2";

    at.touch(file1);
    at.touch(file2);

    ucmd.arg("--target")
        .arg(file1)
        .arg(file2)
        .fails()
        .stderr_only(format!("mv: target directory '{file1}': Not a directory\n"));

    assert!(at.file_exists(file1));
}

#[test]
fn test_mv_move_multiple_files_into_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file1 = "test_mv_move_multiple_files_into_file1";
    let file2 = "test_mv_move_multiple_files_into_file2";
    let file3 = "test_mv_move_multiple_files_into_file3";

    at.touch(file1);
    at.touch(file2);
    at.touch(file3);

    ucmd.arg(file1)
        .arg(file2)
        .arg(file3)
        .fails()
        .stderr_only(format!("mv: target '{file3}': Not a directory\n"));

    assert!(at.file_exists(file1));
    assert!(at.file_exists(file2));
}

#[rstest]
#[case::target(&["f", "g", "missing"], "mv: target 'missing': No such file or directory\n")]
#[case::target_slash(&["f", "g", "missing/"], "mv: target 'missing/': No such file or directory\n")]
#[case::target_dir(&["-t", "missing", "f"], "mv: target directory 'missing': No such file or directory\n")]
#[case::target_dir_slash(&["-t", "missing/", "f"], "mv: target directory 'missing/': No such file or directory\n")]
fn test_mv_missing_target_directory(#[case] args: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    at.touch("g");
    ucmd.args(args).fails_with_code(1).stderr_only(expected);
    assert!(at.file_exists("f"));
    assert!(!at.file_exists("missing"));
}

#[test]
fn test_mv_move_file_between_dirs() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir1 = "test_mv_move_file_between_dirs_dir1";
    let dir2 = "test_mv_move_file_between_dirs_dir2";
    let file = "test_mv_move_file_between_dirs_file";

    at.mkdir(dir1);
    at.mkdir(dir2);
    at.touch(format!("{dir1}/{file}"));

    assert!(at.file_exists(format!("{dir1}/{file}")));

    ucmd.arg(format!("{dir1}/{file}"))
        .arg(dir2)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(format!("{dir1}/{file}")));
    assert!(at.file_exists(format!("{dir2}/{file}")));
}

#[test]
fn test_mv_strip_slashes() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "test_mv_strip_slashes_dir";
    let file = "test_mv_strip_slashes_file";
    let mut source = file.to_owned();
    source.push('/');

    at.mkdir(dir);
    at.touch(file);

    scene.ucmd().arg(&source).arg(dir).fails();

    assert!(!at.file_exists(format!("{dir}/{file}")));

    scene
        .ucmd()
        .arg("--strip-trailing-slashes")
        .arg(source)
        .arg(dir)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_mv_multiple_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    let target_dir = "test_mv_multiple_files_dir";
    let file_a = "test_mv_multiple_file_a";
    let file_b = "test_mv_multiple_file_b";

    at.mkdir(target_dir);
    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg(file_a)
        .arg(file_b)
        .arg(target_dir)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(format!("{target_dir}/{file_a}")));
    assert!(at.file_exists(format!("{target_dir}/{file_b}")));
}

#[test]
fn test_mv_multiple_folders() {
    let (at, mut ucmd) = at_and_ucmd!();
    let target_dir = "test_mv_multiple_dirs_dir";
    let dir_a = "test_mv_multiple_dir_a";
    let dir_b = "test_mv_multiple_dir_b";

    at.mkdir(target_dir);
    at.mkdir(dir_a);
    at.mkdir(dir_b);

    ucmd.arg(dir_a)
        .arg(dir_b)
        .arg(target_dir)
        .succeeds()
        .no_stderr();

    assert!(at.dir_exists(format!("{target_dir}/{dir_a}")));
    assert!(at.dir_exists(format!("{target_dir}/{dir_b}")));
}

#[test]
fn test_mv_interactive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file_a = "test_mv_interactive_file_a";
    let file_b = "test_mv_interactive_file_b";

    at.touch(file_a);
    at.touch(file_b);

    scene
        .ucmd()
        .arg("-i")
        .arg(file_a)
        .arg(file_b)
        .pipe_in("n")
        .succeeds()
        .no_stdout();

    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));

    scene
        .ucmd()
        .arg("-i")
        .arg(file_a)
        .arg(file_b)
        .pipe_in("Yesh") // spell-checker:disable-line
        .succeeds()
        .no_stdout();

    assert!(!at.file_exists(file_a));
    assert!(at.file_exists(file_b));
}

#[test]
fn test_mv_interactive_with_dir_as_target() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file = "test_mv_interactive_file";
    let target_dir = "target";

    at.mkdir(target_dir);
    at.touch(file);
    at.touch(format!("{target_dir}/{file}"));

    ucmd.arg(file)
        .arg(target_dir)
        .arg("-i")
        .pipe_in("n")
        .succeeds()
        .stderr_does_not_contain("cannot move")
        .no_stdout();
}

#[test]
fn test_mv_interactive_dir_to_file_not_affirmative() {
    let (at, mut ucmd) = at_and_ucmd!();

    let dir = "test_mv_interactive_dir_to_file_not_affirmative_dir";
    let file = "test_mv_interactive_dir_to_file_not_affirmative_file";

    at.mkdir(dir);
    at.touch(file);

    ucmd.arg(dir)
        .arg(file)
        .arg("-i")
        .pipe_in("n")
        .succeeds()
        .no_stdout();

    assert!(at.dir_exists(dir));
}

#[test]
fn test_mv_interactive_no_clobber_force_last_arg_wins() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_a = "a.txt";
    let file_b = "b.txt";

    at.touch(file_a);
    at.touch(file_b);

    scene
        .ucmd()
        .args(&[file_a, file_b, "-f", "-i", "-n", "--debug"])
        .succeeds()
        .stdout_contains("skipped 'b.txt'");

    scene
        .ucmd()
        .args(&[file_a, file_b, "-n", "-f", "-i"])
        .succeeds()
        .stderr_only(format!("mv: overwrite '{file_b}'? "));

    at.write(file_a, "aa");

    scene
        .ucmd()
        .args(&[file_a, file_b, "-i", "-n", "-f"])
        .succeeds()
        .no_output();

    assert!(!at.file_exists(file_a));
    assert_eq!("aa", at.read(file_b));
}

#[test]
fn test_mv_arg_update_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file_a = "test_mv_replace_file_a";
    let file_b = "test_mv_replace_file_b";

    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg(file_a)
        .arg(file_b)
        .arg("-i")
        .arg("--update")
        .succeeds()
        .no_output();
}

#[test]
fn test_mv_no_clobber() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_no_clobber_file_a";
    let file_b = "test_mv_no_clobber_file_b";

    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg("-n")
        .arg(file_a)
        .arg(file_b)
        .arg("--debug")
        .succeeds()
        .stdout_contains("skipped 'test_mv_no_clobber_file_b");

    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));
}

#[test]
fn test_mv_replace_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_replace_file_a";
    let file_b = "test_mv_replace_file_b";

    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg(file_a).arg(file_b).succeeds().no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(at.file_exists(file_b));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_replace_symlink_with_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("a");
    at.mkdir("b");
    at.touch("a/empty_file_a");
    at.touch("b/empty_file_b");

    at.symlink_dir("a", "symlink_a");
    at.symlink_dir("b", "symlink_b");

    assert_eq!(at.read("symlink_a/empty_file_a"), "");

    ucmd.arg("-T")
        .arg("symlink_b")
        .arg("symlink_a")
        .succeeds()
        .no_stderr();

    assert!(at.file_exists("symlink_a/empty_file_b"));
    assert!(!at.file_exists("symlink_a/empty_file_a"));
    assert!(!at.symlink_exists("symlink_b"));
}

#[rstest]
#[case::into_directory(false)]
#[case::no_target_directory(true)]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_symlink_to_directory_does_not_replace_empty_directory(#[case] no_target_dir: bool) {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("outside");
    at.mkdir("incoming");
    at.mkdir_all("spool/queue");
    at.symlink_dir("outside", "incoming/queue");

    if no_target_dir {
        ucmd.arg("-T").arg("incoming/queue").arg("spool/queue");
    } else {
        ucmd.arg("incoming/queue").arg("spool");
    }
    ucmd.fails();

    assert!(at.dir_exists("spool/queue"));
    assert!(!at.is_symlink("spool/queue"));
    assert!(at.is_symlink("incoming/queue"));
}

#[test]
#[cfg(target_os = "linux")]
fn test_mv_symlink_to_directory_with_trailing_slash_keeps_empty_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("outside");
    at.mkdir("incoming");
    at.mkdir_all("spool/queue");
    at.symlink_dir("outside", "incoming/queue");

    // rename(2) refuses a symlink named with a trailing slash, which must not
    // leave the destination directory removed.
    ucmd.arg("incoming/queue/")
        .arg("spool")
        .fails()
        .stderr_contains("Not a directory");

    assert!(at.dir_exists("spool/queue"));
}

#[rstest]
#[case::existing_target(true)]
#[case::dangling_target(false)]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_replace_symlink_with_directory(#[case] target_exists: bool) {
    let (at, mut ucmd) = at_and_ucmd!();

    if target_exists {
        at.touch("a");
    }
    at.mkdir("b");
    at.touch("b/empty_file_b");

    at.symlink_file("a", "symlink");

    ucmd.arg("-T")
        .arg("b")
        .arg("symlink")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("mv: cannot overwrite non-directory 'symlink' with directory 'b'\n");

    assert!(at.dir_exists("b"));
    assert!(at.is_symlink("symlink"));
    assert_eq!(at.read("b/empty_file_b"), "");
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_replace_symlink_with_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("a");
    at.touch("b");

    at.symlink_file("a", "symlink");

    ucmd.arg("-T")
        .arg("b")
        .arg("symlink")
        .succeeds()
        .no_stderr();

    assert!(at.file_exists("symlink"));
    assert!(!at.is_symlink("symlink"));
    assert!(!at.file_exists("b"));
    assert!(at.file_exists("a"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_file_to_broken_symlink_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");
    at.symlink_file("missing-target", "broken");

    ucmd.arg("file").arg("broken").succeeds().no_stderr();

    assert!(at.file_exists("broken"));
    assert!(!at.is_symlink("broken"));
    assert!(!at.file_exists("file"));
}

#[rstest]
#[case::no_clobber(&["-n"], true)]
#[case::update_none(&["--update=none"], true)]
#[case::update_none_fail(&["--update=none-fail"], false)]
#[case::update_older(&["-u"], true)]
#[case::interactive(&["-i"], true)]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_file_keeps_broken_symlink(#[case] args: &[&str], #[case] succeeds: bool) {
    let (at, mut ucmd) = at_and_ucmd!();

    // The link is created last, so it is not older than the file for -u
    at.touch("file");
    at.symlink_file("missing-target", "broken");

    // Only -i reads the answer; the others may exit before stdin is written
    let result = ucmd
        .args(args)
        .arg("file")
        .arg("broken")
        .pipe_in("n")
        .ignore_stdin_write_error()
        .run();
    assert_eq!(result.succeeded(), succeeds);

    assert!(at.is_symlink("broken"));
    assert!(at.file_exists("file"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_update_dir_onto_newer_symlink_fails() {
    let (at, mut ucmd) = at_and_ucmd!();

    // The link is created last, so it is not older than the directory for -u,
    // but a directory still can't replace it
    at.mkdir("dir");
    at.mkdir("target");
    at.symlink_file("missing-target", "target/dir");

    ucmd.arg("-u").arg("dir").arg("target").fails();

    assert!(at.is_symlink("target/dir"));
    assert!(at.dir_exists("dir"));
}

#[test]
#[cfg(unix)]
fn test_mv_update_dir_onto_newer_empty_dir() {
    let (at, mut ucmd) = at_and_ucmd!();

    // -u only skips a non-directory source, so an older directory is still moved
    at.mkdir("release");
    at.write("release/manifest", "package\n");
    std::fs::File::open(at.plus("release"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    at.mkdir_all("stage/release");

    ucmd.arg("-u")
        .arg("release")
        .arg("stage")
        .succeeds()
        .no_output();

    assert!(!at.dir_exists("release"));
    assert_eq!(at.read("stage/release/manifest"), "package\n");
}

#[test]
#[cfg(unix)]
fn test_mv_update_dir_onto_newer_non_empty_dir_fails() {
    let (at, mut ucmd) = at_and_ucmd!();

    // An older directory isn't skipped either: replacing a non-empty one fails
    at.mkdir("release");
    at.write("release/manifest", "package\n");
    std::fs::File::open(at.plus("release"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    at.mkdir_all("stage/release");
    at.write("stage/release/old", "old\n");

    ucmd.arg("-u")
        .arg("release")
        .arg("stage")
        .fails()
        .stderr_contains("Directory not empty");

    assert_eq!(at.read("release/manifest"), "package\n");
    assert_eq!(at.read("stage/release/old"), "old\n");
    assert!(!at.file_exists("stage/release/manifest"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_file_backs_up_broken_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");
    at.symlink_file("missing-target", "broken");

    ucmd.arg("-b")
        .arg("file")
        .arg("broken")
        .succeeds()
        .no_stderr();

    assert!(at.is_symlink("broken~"));
    assert!(at.file_exists("broken"));
    assert!(!at.is_symlink("broken"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_file_to_broken_symlink_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("file");
    at.symlink_dir("missing-target", "broken");

    ucmd.arg("file").arg("broken").succeeds().no_stderr();

    assert!(at.file_exists("broken"));
    assert!(!at.is_symlink("broken"));
    assert!(!at.file_exists("file"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_file_to_symlink_directory() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("a");
    at.touch("a/empty_file_a");
    at.touch("b");

    at.symlink_dir("a", "symlink");

    assert!(at.file_exists("symlink/empty_file_a"));

    ucmd.arg("b").arg("symlink").succeeds().no_stderr();

    assert!(at.dir_exists("symlink"));
    assert!(at.is_symlink("symlink"));
    assert!(at.file_exists("symlink/b"));
    assert!(!at.file_exists("b"));
    assert!(at.dir_exists("a"));
    assert!(at.file_exists("a/b"));
}

#[test]
fn test_mv_force_replace_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_force_replace_file_a";
    let file_b = "test_mv_force_replace_file_b";

    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg("--force")
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(at.file_exists(file_b));
}

#[test]
fn test_mv_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_same_file_a";

    at.touch(file_a);
    ucmd.arg(file_a)
        .arg(file_a)
        .fails()
        .stderr_only(format!("mv: '{file_a}' and '{file_a}' are the same file\n"));
}

#[test]
fn test_mv_same_file_no_clobber() {
    // GNU mv does not report "are the same file" when it would not
    // replace the target anyway; it exits 0 and leaves the file alone.
    let file_a = "test_mv_same_file_a";
    for args in [["-n"], ["--update=none"]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.write(file_a, "a");
        ucmd.args(&args)
            .arg(file_a)
            .arg(file_a)
            .succeeds()
            .no_output();
        assert_eq!(at.read(file_a), "a");
    }

    // --update=none-fail still fails, like GNU
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch(file_a);
    ucmd.arg("--update=none-fail")
        .arg(file_a)
        .arg(file_a)
        .fails_with_code(1);
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_same_hardlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_same_file_a";
    let file_b = "test_mv_same_file_b";
    at.touch(file_a);

    at.hard_link(file_a, file_b);

    at.touch(file_a);
    ucmd.arg(file_a)
        .arg(file_b)
        .fails()
        .stderr_only(format!("mv: '{file_a}' and '{file_b}' are the same file\n"));
}

/// One directory is reachable under two paths through a bind mount.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[rstest]
#[case::file("", "dir/file", "bind")]
#[case::file_and_target_name("--backup", "dir/file", "bind/file")]
#[case::backup("--backup", "dir/file", "bind")]
#[case::numbered_backup("--backup=numbered", "dir/file", "bind")]
#[case::hard_linked_file("", "dir/linked", "bind")]
#[case::symlink("", "dir/symlink", "bind")]
#[case::symlink_with_trailing_slash("", "dir/link_to_sub/", "bind")]
#[case::target_with_trailing_slash("-T", "dir/link_to_sub", "bind/link_to_sub/")]
#[case::broken_target_with_trailing_slash("-n -T", "dir/symlink", "bind/symlink/")]
#[case::update("--update", "dir/file", "bind")]
#[case::backup_and_update("--backup --update", "dir/file", "bind")]
#[case::fifo("", "dir/fifo", "bind")]
#[case::directory("--backup", "dir/sub", "bind")]
fn test_mv_onto_itself_through_bind_mount(
    #[case] option: &str,
    #[case] source: &str,
    #[case] target: &str,
) {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.mkdir("bind");
    at.write("dir/file", "content");
    at.write("dir/linked", "content");
    at.hard_link("dir/linked", "dir/other");
    at.symlink_file("missing", "dir/symlink");
    at.relative_symlink_dir("sub", "dir/link_to_sub");
    at.mkfifo("dir/fifo");
    at.mkdir("dir/sub");
    let entries = || {
        let mut names: Vec<_> = std::fs::read_dir(at.plus("dir"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let before = entries();
    let coreutils = uutests::util::get_tests_binary();
    // Exit code 99: the mount failed.
    let script =
        format!("mount --bind dir bind || exit 99; {coreutils} mv {option} {source} {target}");

    let result = ts.cmd("unshare").args(&["-rm", "sh", "-c", &script]).run();
    if result.code() == 99 {
        println!("TEST SKIPPED: bind mount not possible");
        return;
    }
    result
        .failure()
        .code_is(1)
        .stderr_contains(if source.ends_with('/') {
            "cannot overwrite non-directory"
        } else {
            "are the same file"
        });
    assert_eq!(entries(), before);
    assert_eq!(at.read("dir/file"), "content");
    assert_eq!(at.read("dir/linked"), "content");
}

#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[rstest]
#[case::no_clobber("--no-clobber", 0)]
#[case::update_none("--update=none", 0)]
#[case::update_none_fail("--update=none-fail", 1)]
fn test_mv_keeps_file_that_would_not_be_replaced_through_bind_mount(
    #[case] option: &str,
    #[case] code: i32,
) {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.mkdir("bind");
    at.write("dir/file", "content");
    let coreutils = uutests::util::get_tests_binary();
    // Exit code 99: the mount failed.
    let script = format!("mount --bind dir bind || exit 99; {coreutils} mv {option} dir/file bind");

    let result = ts.cmd("unshare").args(&["-rm", "sh", "-c", &script]).run();
    if result.code() == 99 {
        println!("TEST SKIPPED: bind mount not possible");
        return;
    }
    result.code_is(code);
    if code == 0 {
        result.no_output();
    } else {
        result.stderr_contains("not replacing");
    }
    assert_eq!(at.read("dir/file"), "content");
}

#[rstest]
#[case::backup(&["--backup=simple", "a", "A"])]
#[case::backup_of_linked_file(&["--backup=simple", "linked", "LINKED"])]
#[case::backup_of_directory(&["--backup=simple", "-T", "d", "D"])]
#[case::backup_and_update_of_directory(&["--backup=simple", "--update", "-T", "d", "D"])]
fn test_mv_backup_onto_itself_case_insensitive(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "content");
    at.mkdir("d");
    if !at.file_exists("A") {
        println!("TEST SKIPPED: the file system is case-sensitive");
        return;
    }

    at.write("linked", "content");
    at.hard_link("linked", "other");

    ucmd.args(args)
        .fails_with_code(1)
        .stderr_contains("are the same file");
    let names: Vec<_> = std::fs::read_dir(at.as_string())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    for name in ["a", "linked", "d"] {
        assert!(names.contains(&name.into()), "{name} was renamed");
    }
    assert_eq!(at.read("a"), "content");
    assert_eq!(at.read("linked"), "content");
}

#[test]
#[cfg(all(unix, not(any(target_os = "android", wasi_runner))))]
fn test_mv_backup_hard_link_whose_name_differs_in_case() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "content");
    if at.file_exists("A") {
        println!("TEST SKIPPED: the file system is case-insensitive");
        return;
    }
    at.hard_link("a", "A");

    ucmd.args(&["--backup=simple", "a", "A"])
        .succeeds()
        .no_output();
    assert!(!at.file_exists("a"));
    assert!(at.file_exists("A"));
    assert!(at.file_exists("A~"));
}

#[test]
fn test_mv_backup_update_onto_itself_case_insensitive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "content");
    if !at.file_exists("A") {
        println!("TEST SKIPPED: the file system is case-sensitive");
        return;
    }

    ucmd.args(&["--backup=simple", "--update", "a", "A"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("a"), "content");
    assert!(!at.file_exists("A~"));
}

#[test]
#[cfg(windows)]
fn test_mv_onto_itself_through_verbatim_path() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkdir("dir");
    at.write("dir/file", "content");
    let dir = format!(r"\\?\{}", at.plus_as_string("dir"));
    let other_case = format!(r"{dir}\FILE");

    for has_other_link in [false, true] {
        if has_other_link {
            at.hard_link("dir/file", "dir/other");
        }
        for (option, target) in [
            ("--force", &dir),
            ("--backup=simple", &dir),
            ("--backup=simple", &other_case),
        ] {
            ts.ucmd()
                .args(&[option, "dir/file", target])
                .fails_with_code(1)
                .stderr_contains("are the same file");
            assert_eq!(at.read("dir/file"), "content");
        }
    }
}

#[test]
#[cfg(windows)]
fn test_mv_keeps_empty_directory_moved_onto_itself() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");

    ucmd.args(&["-T", "d", "D"])
        .fails_with_code(1)
        .stderr_contains("are the same file");
    assert!(at.dir_exists("d"));
}

#[test]
#[cfg(windows)]
fn test_mv_changes_case() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "content");

    ucmd.args(&["a", "A"]).succeeds().no_output();
    let mut entries = std::fs::read_dir(at.as_string()).unwrap();
    assert!(entries.any(|entry| entry.unwrap().file_name() == "A"));
    assert_eq!(at.read("A"), "content");
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_dangling_symlink_to_folder() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.symlink_file("404", "abc");
    at.mkdir("x");

    ucmd.arg("abc").arg("x").succeeds();

    assert!(at.symlink_exists("x/abc"));
}

#[rstest]
#[case::newer_folder(&["--update"], true)]
#[case::newer_folder_and_backup(&["--update", "--backup"], true)]
#[case::older_folder(&["--update"], false)]
#[case::older_folder_and_backup(&["--update", "--backup"], false)]
#[cfg(all(unix, not(any(target_os = "android", wasi_runner))))]
fn test_mv_update_symlink_onto_folder_behind_it(#[case] args: &[&str], #[case] is_newer: bool) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("folder");
    at.relative_symlink_dir("folder", "link");
    let time = if is_newer {
        std::time::SystemTime::now() + std::time::Duration::from_secs(3600)
    } else {
        std::time::UNIX_EPOCH
    };
    std::fs::File::open(at.plus("folder"))
        .unwrap()
        .set_modified(time)
        .unwrap();

    let result = ucmd.args(args).args(&["-T", "link", "link/"]).run();
    if is_newer {
        result.success().no_output();
    } else {
        result
            .failure()
            .stderr_contains("'link' and 'link/' are the same file");
    }
    assert!(at.is_symlink("link"));
    assert!(at.dir_exists("folder"));
}

#[rstest]
#[case::readable(false)]
#[case::locked_by_another_program(true)]
#[cfg(windows)]
fn test_mv_change_of_case_keeps_file_if_rename_is_denied(#[case] is_locked: bool) {
    use std::os::windows::fs::OpenOptionsExt;
    use uucore::windows_sys::Win32::Storage::FileSystem::FILE_SHARE_DELETE;

    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "content");
    // Without the right to create files (WD), the file can be deleted, but not renamed.
    let icacls = std::process::Command::new("icacls")
        .args([&at.as_string(), "/deny", "*S-1-1-0:(WD)"])
        .output()
        .unwrap();
    assert!(icacls.status.success());

    let lock = is_locked.then(|| {
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_DELETE)
            .open(at.plus("a"))
            .unwrap()
    });
    // Administrators may still be allowed to rename it.
    ucmd.args(&["a", "A"]).run();
    drop(lock);
    assert_eq!(at.read("a"), "content");
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_same_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_same_file_a";
    let file_b = "test_mv_same_file_b";
    let file_c = "test_mv_same_file_c";

    at.touch(file_a);

    at.symlink_file(file_a, file_b);

    ucmd.arg(file_b)
        .arg(file_a)
        .fails()
        .stderr_only(format!("mv: '{file_b}' and '{file_a}' are the same file\n"));

    let (at2, mut ucmd2) = at_and_ucmd!();
    at2.touch(file_a);

    at2.symlink_file(file_a, file_b);
    ucmd2.arg(file_a).arg(file_b).succeeds();
    assert!(at2.file_exists(file_b));
    assert!(!at2.file_exists(file_a));

    let (at3, mut ucmd3) = at_and_ucmd!();
    at3.touch(file_a);

    at3.symlink_file(file_a, file_b);
    at3.symlink_file(file_b, file_c);

    ucmd3.arg(file_c).arg(file_b).succeeds();
    assert!(!at3.symlink_exists(file_c));
    assert!(at3.symlink_exists(file_b));

    let (at4, mut ucmd4) = at_and_ucmd!();
    at4.touch(file_a);

    at4.symlink_file(file_a, file_b);
    at4.symlink_file(file_b, file_c);

    ucmd4
        .arg(file_c)
        .arg(file_a)
        .fails()
        .stderr_only(format!("mv: '{file_c}' and '{file_a}' are the same file\n"));
}

/// A symlink and another hard link of its referent are different files.
/// Replacing that link leaves the data reachable through the remaining link.
/// Replacing the name the symlink points at still destroys the data.
#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_symlink_onto_other_hard_link_of_referent() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "payload");
    at.hard_link("f", "h");
    at.relative_symlink_file("f", "s");

    ucmd.arg("s").arg("h").succeeds().no_output();
    assert!(!at.symlink_exists("s"));
    assert!(at.symlink_exists("h"));
    assert_eq!(at.read_symlink("h"), "f");
    assert_eq!(at.read("f"), "payload");

    // The destination is the name the symlink points at, and another link
    // still exists. The move must be refused and the file left unchanged.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "payload");
    at.hard_link("f", "h");
    at.relative_symlink_file("f", "s");
    ucmd.arg("s")
        .arg("f")
        .fails()
        .stderr_only("mv: 's' and 'f' are the same file\n");
    assert!(at.symlink_exists("s"));
    assert!(!at.symlink_exists("f"));
    assert_eq!(at.read("f"), "payload");
    assert_eq!(at.read("h"), "payload");

    // The file's only name is the one the symlink points at.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "payload");
    at.relative_symlink_file("f", "s");
    ucmd.arg("s")
        .arg("f")
        .fails()
        .stderr_only("mv: 's' and 'f' are the same file\n");
    assert!(at.symlink_exists("s"));
    assert_eq!(at.read("f"), "payload");

    // The symlink names the other link. Replacing `f` leaves `h`.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "payload");
    at.hard_link("f", "h");
    at.relative_symlink_file("h", "s");
    ucmd.arg("s").arg("f").succeeds().no_output();
    assert!(!at.symlink_exists("s"));
    assert!(at.symlink_exists("f"));
    assert_eq!(at.read_symlink("f"), "h");
    assert_eq!(at.read("h"), "payload");

    // A relative symlink in another directory.
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "payload");
    at.hard_link("f", "h");
    at.mkdir("sub");
    at.relative_symlink_file("../f", "sub/s");
    ucmd.arg("sub/s").arg("h").succeeds().no_output();
    assert!(!at.symlink_exists("sub/s"));
    assert!(at.symlink_exists("h"));
    assert_eq!(at.read_symlink("h"), "../f");
    assert_eq!(at.read("f"), "payload");
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_same_broken_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.symlink_file("missing-target", "broken");

    ucmd.arg("broken")
        .arg("broken")
        .fails()
        .stderr_only("mv: 'broken' and 'broken' are the same file\n");
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_symlink_into_target() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.symlink_file("dir", "dir-link");

    ucmd.arg("dir-link").arg("dir").succeeds();
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[cfg(target_os = "linux")]
#[test]
fn test_mv_broken_symlink_to_another_fs() {
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());

    scene.fixtures.mkdir("foo");
    scene.fixtures.symlink_file("missing", "foo/dangling");

    let other_fs_tempdir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let dest = other_fs_tempdir.path().join("foo");

    scene.ucmd().arg("foo").arg(dest).succeeds().no_output();
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_hardlink_to_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "file";
    let symlink_file = "symlink";
    let hardlink_to_symlink_file = "hardlink_to_symlink";

    at.touch(file);
    at.symlink_file(file, symlink_file);
    at.hard_link(symlink_file, hardlink_to_symlink_file);

    ucmd.arg(symlink_file).arg(hardlink_to_symlink_file).fails();

    let (at2, mut ucmd2) = at_and_ucmd!();

    at2.touch(file);
    at2.symlink_file(file, symlink_file);
    at2.hard_link(symlink_file, hardlink_to_symlink_file);

    ucmd2
        .arg("--backup")
        .arg(symlink_file)
        .arg(hardlink_to_symlink_file)
        .succeeds();
    assert!(!at2.symlink_exists(symlink_file));
    assert!(at2.symlink_exists(format!("{hardlink_to_symlink_file}~")));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_same_hardlink_backup_simple() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_same_file_a";
    let file_b = "test_mv_same_file_b";
    at.touch(file_a);

    at.hard_link(file_a, file_b);

    ucmd.arg(file_a)
        .arg(file_b)
        .arg("--backup=simple")
        .succeeds();
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_same_hardlink_backup_simple_destroy() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_same_file_a~";
    let file_b = "test_mv_same_file_a";
    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg(file_a)
        .arg(file_b)
        .arg("--b=simple")
        .fails()
        .stderr_contains("backing up 'test_mv_same_file_a' might destroy source");
}

/// The guard must compare the files, not how the operands were spelled.
/// Comparing strings let `'a~'` versus `'./a'` slip through, and mv then
/// destroyed the source and exited 0 with no diagnostic.
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_backup_simple_guard_ignores_spelling() {
    for target in ["./test_mv_spell_a", "test_mv_spell_a"] {
        let (at, mut ucmd) = at_and_ucmd!();
        let source = "test_mv_spell_a~";
        at.write(source, "SRCDATA");
        at.write("test_mv_spell_a", "DSTDATA");

        ucmd.arg(source)
            .arg(target)
            .arg("--backup=simple")
            .fails()
            .stderr_contains("might destroy source");

        assert_eq!(
            at.read(source),
            "SRCDATA",
            "mv destroyed the source when the target was spelled {target}"
        );
    }
}

/// ...but it must not fire for unrelated operands that merely look similar.
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_backup_simple_guard_allows_unrelated_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("test_mv_spell_src", "SRCDATA");
    at.write("test_mv_spell_dst", "DSTDATA");

    ucmd.arg("test_mv_spell_src")
        .arg("test_mv_spell_dst")
        .arg("--backup=simple")
        .succeeds();

    assert_eq!(at.read("test_mv_spell_dst"), "SRCDATA");
    assert_eq!(at.read("test_mv_spell_dst~"), "DSTDATA");
}

/// A symlink source is a distinct file from the backup it points at, so the
/// backup rename cannot destroy it. GNU allows this.
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_backup_simple_guard_allows_symlink_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("test_mv_sym_a", "DSTDATA");
    at.write("test_mv_sym_real", "REALDATA");
    at.symlink_file("test_mv_sym_real", "test_mv_sym_a~");

    ucmd.arg("test_mv_sym_a~")
        .arg("test_mv_sym_a")
        .arg("--backup=simple")
        .succeeds();
}

/// A hard link under another name shares the backup's inode but keeps the data
/// alive after the rename, so the guard must not fire. GNU allows this.
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_backup_simple_guard_allows_hardlink_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("test_mv_hl_a", "DSTDATA");
    at.write("test_mv_hl_a~", "SRCDATA");
    at.hard_link("test_mv_hl_a~", "test_mv_hl_b");

    ucmd.arg("test_mv_hl_b")
        .arg("test_mv_hl_a")
        .arg("--backup=simple")
        .succeeds();

    assert_eq!(at.read("test_mv_hl_a"), "SRCDATA");
    assert_eq!(at.read("test_mv_hl_a~"), "DSTDATA");
}

#[test]
fn test_mv_same_file_not_dot_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_mv_errors_dir";

    at.mkdir(dir);
    ucmd.arg(dir).arg(dir).fails().stderr_only(format!(
        "mv: cannot move '{dir}' to a subdirectory of itself, '{dir}/{dir}'\n",
    ));
}

#[test]
fn test_mv_same_file_dot_dir() {
    let (_at, mut ucmd) = at_and_ucmd!();

    ucmd.arg(".")
        .arg(".")
        .fails()
        .stderr_only("mv: '.' and '.' are the same file\n");
}

#[rstest]
#[case::short(&["-b"], Some("~"))]
#[case::long(&["--backup"], Some("~"))]
#[case::suffix(&["-b", "--suffix=super-suffix-of-the-century"], Some("super-suffix-of-the-century"))]
#[case::suffix_implies_backup(&["--suffix=super-suffix-of-the-century"], Some("super-suffix-of-the-century"))]
#[case::suffix_hyphen_value(&["-b", "--suffix=-v"], Some("-v"))]
#[case::numbered_t(&["--backup=t"], Some(".~1~"))]
#[case::numbered(&["--backup=numbered"], Some(".~1~"))]
#[case::existing(&["--backup=existing"], Some("~"))]
#[case::nil(&["--backup=nil"], Some("~"))]
#[case::simple(&["--backup=simple"], Some("~"))]
#[case::never(&["--backup=never"], Some("~"))]
#[case::none(&["--backup=none"], None)]
#[case::off(&["--backup=off"], None)]
fn test_mv_backup_control(#[case] args: &[&str], #[case] backup_suffix: Option<&str>) {
    let (at, mut ucmd) = at_and_ucmd!();
    // the extension makes sure the suffix is appended, not substituted
    let source = "source.txt";
    let dest = "dest.txt";

    at.write(source, "new");
    at.write(dest, "old");
    ucmd.args(args).arg(source).arg(dest).succeeds().no_output();

    assert!(!at.file_exists(source));
    assert_eq!(at.read(dest), "new");
    match backup_suffix {
        Some(suffix) => assert_eq!(at.read(format!("{dest}{suffix}")), "old"),
        None => assert!(!at.file_exists(format!("{dest}~"))),
    }
}

#[test]
fn test_mv_simple_backup_for_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "test_mv_simple_backup_dir_a";
    let dir_b = "test_mv_simple_backup_dir_b";

    at.mkdir(dir_a);
    at.mkdir(dir_b);
    at.touch(format!("{dir_a}/file_a"));
    at.touch(format!("{dir_b}/file_b"));
    ucmd.arg("-T")
        .arg("-b")
        .arg(dir_a)
        .arg(dir_b)
        .succeeds()
        .no_stderr();

    assert!(!at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
    assert!(at.dir_exists(format!("{dir_b}~")));
    assert!(at.file_exists(format!("{dir_b}/file_a")));
    assert!(at.file_exists(format!("{dir_b}~/file_b")));
}

#[test]
fn test_mv_custom_backup_suffix_via_env() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_custom_backup_suffix_file_a";
    let file_b = "test_mv_custom_backup_suffix_file_b";
    let suffix = "super-suffix-of-the-century";
    at.touch(file_a);
    at.touch(file_b);
    ucmd.arg("-b")
        .env("SIMPLE_BACKUP_SUFFIX", suffix)
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(at.file_exists(file_b));
    assert!(at.file_exists(format!("{file_b}{suffix}")));
}

#[rstest]
#[case::existing("--backup=existing")]
#[case::nil("--backup=nil")]
fn test_mv_numbered_if_existing_backup(#[case] backup_arg: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_mv_backup_numbering_file_a";
    let file_b = "test_mv_backup_numbering_file_b";
    let file_b_backup = "test_mv_backup_numbering_file_b.~1~";

    at.touch(file_a);
    at.touch(file_b);
    at.touch(file_b_backup);
    ucmd.arg(backup_arg)
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file_b));
    assert!(at.file_exists(file_b_backup));
    assert!(at.file_exists(format!("{file_b}.~2~")));
}

#[test]
fn test_mv_backup_conflicting_options() {
    for conflicting_opt in ["--no-clobber", "--update=none-fail", "--update=none"] {
        new_ucmd!()
            .arg("--backup")
            .arg(conflicting_opt)
            .arg("file1")
            .arg("file2")
            .fails()
            .usage_error("cannot combine --backup with -n/--no-clobber or --update=none-fail");
    }
}

#[test]
fn test_mv_update_option() {
    use std::fs::{File, FileTimes};
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file_a = "test_mv_update_option_file_a";
    let file_b = "test_mv_update_option_file_b";

    at.touch(file_a);
    at.touch(file_b);
    let ts = time::OffsetDateTime::now_utc();
    let now = ts.into();
    let later = (ts + time::Duration::seconds(3600)).into();
    let times_now = FileTimes::new().set_accessed(now).set_modified(now);
    let times_later = FileTimes::new().set_accessed(now).set_modified(later);
    File::options()
        .write(true)
        .open(at.plus(file_a))
        .unwrap()
        .set_times(times_now)
        .unwrap();
    File::options()
        .write(true)
        .open(at.plus(file_b))
        .unwrap()
        .set_times(times_later)
        .unwrap();

    scene
        .ucmd()
        .arg("--update")
        .arg(file_a)
        .arg(file_b)
        .succeeds();

    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));

    scene
        .ucmd()
        .arg("--update")
        .arg(file_b)
        .arg(file_a)
        .succeeds()
        .no_stderr();

    assert!(at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
}

#[test]
fn test_mv_update_with_dest_ending_with_slash() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "source";
    let dest = "destination/";

    at.mkdir("source");

    ucmd.arg("--update").arg(source).arg(dest).succeeds();

    assert!(!at.dir_exists(source));
    assert!(at.dir_exists(dest));
}

#[test]
fn test_mv_arg_update_none() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file1 = "test_mv_arg_update_none_file1";
    let file2 = "test_mv_arg_update_none_file2";
    let file1_content = "file1 content\n";
    let file2_content = "file2 content\n";

    at.write(file1, file1_content);
    at.write(file2, file2_content);

    ucmd.arg(file1)
        .arg(file2)
        .arg("--update=none")
        .succeeds()
        .no_output();

    assert_eq!(at.read(file2), file2_content);
}

#[test]
fn test_mv_arg_update_all() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file1 = "test_mv_arg_update_none_file1";
    let file2 = "test_mv_arg_update_none_file2";
    let file1_content = "file1 content\n";
    let file2_content = "file2 content\n";

    at.write(file1, file1_content);
    at.write(file2, file2_content);

    ucmd.arg(file1)
        .arg(file2)
        .arg("--update=all")
        .succeeds()
        .no_output();

    assert_eq!(at.read(file2), file1_content);
}

#[test]
fn test_mv_arg_update_older_dest_not_older() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_mv_arg_update_none_file1";
    let new = "test_mv_arg_update_none_file2";
    let old_content = "file1 content\n";
    let new_content = "file2 content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(old)
        .arg(new)
        .arg("--update=older")
        .succeeds()
        .no_output();

    assert_eq!(at.read(new), new_content);
}

#[test]
fn test_mv_arg_update_none_then_all() {
    // take last if multiple update args are supplied,
    // update=all wins in this case
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_mv_arg_update_none_then_all_file1";
    let new = "test_mv_arg_update_none_then_all_file2";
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
fn test_mv_arg_update_all_then_none() {
    // take last if multiple update args are supplied,
    // update=none wins in this case
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_mv_arg_update_all_then_none_file1";
    let new = "test_mv_arg_update_all_then_none_file2";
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
fn test_mv_arg_update_older_dest_older() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_mv_arg_update_none_file1";
    let new = "test_mv_arg_update_none_file2";
    let old_content = "file1 content\n";
    let new_content = "file2 content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(new)
        .arg(old)
        .arg("--update=all")
        .succeeds()
        .no_output();

    assert_eq!(at.read(old), new_content);
}

#[test]
fn test_mv_arg_update_older_dest_older_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "old";
    let new = "new";
    let old_content = "file1 content\n";
    let new_content = "file2 content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(new)
        .arg(old)
        .arg("--interactive")
        .arg("--update=older")
        .succeeds()
        .stderr_contains("overwrite 'old'?")
        .no_stdout();
}

#[test]
fn test_mv_arg_update_short_overwrite() {
    // same as --update=older
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_mv_arg_update_none_file1";
    let new = "test_mv_arg_update_none_file2";
    let old_content = "file1 content\n";
    let new_content = "file2 content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(new).arg(old).arg("-u").succeeds().no_output();

    assert_eq!(at.read(old), new_content);
}

#[test]
fn test_mv_arg_update_short_no_overwrite() {
    // same as --update=older
    let (at, mut ucmd) = at_and_ucmd!();

    let old = "test_mv_arg_update_none_file1";
    let new = "test_mv_arg_update_none_file2";
    let old_content = "file1 content\n";
    let new_content = "file2 content\n";

    let mut f = at.make_file(old);
    f.write_all(old_content.as_bytes()).unwrap();
    f.set_modified(std::time::UNIX_EPOCH).unwrap();

    at.write(new, new_content);

    ucmd.arg(old).arg(new).arg("-u").succeeds().no_output();

    assert_eq!(at.read(new), new_content);
}

#[rstest]
#[case::short(&["-u"])]
#[case::older(&["--update=older"])]
#[case::verbose(&["-u", "-v"])]
fn test_mv_debug_update_skipped(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.make_file("src")
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    at.write("dest", "dest\n");

    ucmd.arg("--debug")
        .args(args)
        .args(&["src", "dest"])
        .succeeds()
        .stdout_only("skipped 'dest'\n");

    assert!(at.file_exists("src"));
    assert_eq!(at.read("dest"), "dest\n");
}

#[rstest]
#[case::none(&["--update=none", "-u"])]
#[case::none_fail(&["--update=none-fail", "-u"])]
#[case::none_with_backup(&["--update=none", "-u", "-b"])]
#[case::short_twice(&["--update=none", "-u", "-u"])]
fn test_mv_arg_update_short_after_long(#[case] args: &[&str]) {
    // the last of -u and --update decides
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("src", "src\n");
    at.make_file("dest")
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();

    ucmd.args(args)
        .args(&["src", "dest"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("dest"), "src\n");
    assert_eq!(at.file_exists("dest~"), args.contains(&"-b"));
}

#[test]
fn test_mv_target_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_mv_target_dir_dir";
    let file_a = "test_mv_target_dir_file_a";
    let file_b = "test_mv_target_dir_file_b";

    at.touch(file_a);
    at.touch(file_b);
    at.mkdir(dir);
    ucmd.arg("-t")
        .arg(dir)
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
    assert!(at.file_exists(format!("{dir}/{file_a}")));
    assert!(at.file_exists(format!("{dir}/{file_b}")));
}

#[rstest]
#[case::force("-f")]
#[case::interactive("-i")]
#[case::no_clobber("-n")]
#[case::verbose("-v")]
#[case::backup("-b")]
#[case::no_target_directory("-T")]
#[case::strip_trailing_slashes("--strip-trailing-slashes")]
fn test_mv_repeated_flag(#[case] flag: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    ucmd.args(&[flag, flag, "a", "b"]).succeeds();
    assert!(!at.file_exists("a"));
    assert!(at.file_exists("b"));
}

#[test]
fn test_mv_repeated_suffix_keeps_last() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "a");
    at.write("b", "b");
    ucmd.args(&["-b", "-S", ".x", "-S", ".y", "a", "b"])
        .succeeds();
    assert_eq!(at.read("b"), "a");
    assert_eq!(at.read("b.y"), "b");
    assert!(!at.file_exists("b.x"));
}

#[rstest]
#[case::different(&["-t", "d1", "-t", "d2"])]
#[case::same(&["-t", "d1", "-t", "d1"])]
fn test_mv_multiple_target_directories(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.mkdir("d1");
    at.mkdir("d2");
    ucmd.args(args)
        .arg("a")
        .fails_with_code(1)
        .stderr_only("mv: multiple target directories specified\n");
    assert!(at.file_exists("a"));
}

#[test]
fn test_mv_target_dir_single_source() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_mv_target_dir_single_source_dir";
    let file = "test_mv_target_dir_single_source_file";

    at.touch(file);
    at.mkdir(dir);
    ucmd.arg("-t").arg(dir).arg(file).succeeds().no_stderr();

    assert!(!at.file_exists(file));
    assert!(at.file_exists(format!("{dir}/{file}")));
}

#[test]
fn test_mv_overwrite_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "test_mv_overwrite_dir_a";
    let dir_b = "test_mv_overwrite_dir_b";

    at.mkdir(dir_a);
    at.mkdir(dir_b);
    ucmd.arg("-T").arg(dir_a).arg(dir_b).succeeds().no_stderr();

    assert!(!at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
}

#[test]
fn test_mv_no_target_dir_with_dest_not_existing() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "a";
    let dir_b = "b";

    at.mkdir(dir_a);
    ucmd.arg("-T").arg(dir_a).arg(dir_b).succeeds().no_output();

    assert!(!at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
}

#[test]
fn test_mv_no_target_dir_with_dest_not_existing_and_ending_with_slash() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "a";
    let dir_b = "b/";

    at.mkdir(dir_a);
    ucmd.arg("-T").arg(dir_a).arg(dir_b).succeeds().no_output();

    assert!(!at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
}

#[test]
fn test_mv_overwrite_nonempty_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "test_mv_overwrite_nonempty_dir_a";
    let dir_b = "test_mv_overwrite_nonempty_dir_b";
    let dummy = "test_mv_overwrite_nonempty_dir_b/file";

    at.mkdir(dir_a);
    at.mkdir(dir_b);
    at.touch(dummy);
    // Verbose output for the move should not be shown on failure
    ucmd.arg("-vT")
        .arg(dir_a)
        .arg(dir_b)
        .fails()
        .stderr_contains("cannot overwrite");

    assert!(at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
}

#[test]
fn test_mv_overwrite_nonempty_dir_into_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "test_mv_overwrite_nonempty_dir_into_dir_a";
    let dir_b = "test_mv_overwrite_nonempty_dir_into_dir_b";
    let target_dir = format!("{dir_b}/{dir_a}");
    let dummy = format!("{target_dir}/file");

    at.mkdir(dir_a);
    at.mkdir(dir_b);
    at.mkdir(&target_dir);
    at.touch(&dummy);

    ucmd.arg(dir_a)
        .arg(dir_b)
        .fails()
        .stderr_contains("cannot overwrite");

    assert!(at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
}

#[test]
fn test_mv_backup_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir_a = "test_mv_backup_dir_dir_a";
    let dir_b = "test_mv_backup_dir_dir_b";

    at.mkdir(dir_a);
    at.mkdir(dir_b);
    ucmd.arg("-vbT")
        .arg(dir_a)
        .arg(dir_b)
        .succeeds()
        .stdout_only(format!(
            "renamed '{dir_a}' -> '{dir_b}' (backup: '{dir_b}~')\n"
        ));

    assert!(!at.dir_exists(dir_a));
    assert!(at.dir_exists(dir_b));
    assert!(at.dir_exists(format!("{dir_b}~")));
}

#[test]
fn test_mv_errors() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "test_mv_errors_dir";
    let file_a = "test_mv_errors_file_a";
    let file_b = "test_mv_errors_file_b";
    at.mkdir(dir);
    at.touch(file_a);
    at.touch(file_b);

    // $ mv -T -t a b
    scene
        .ucmd()
        .arg("-T")
        .arg("-t")
        .arg(dir)
        .arg(file_a)
        .arg(file_b)
        .fails()
        .stderr_contains("cannot be used with");

    // $ at.touch file && at.mkdir dir
    // $ mv -T file dir
    scene
        .ucmd()
        .arg("-T")
        .arg(file_a)
        .arg(dir)
        .fails()
        .stderr_only(format!(
            "mv: cannot overwrite directory '{dir}' with non-directory '{file_a}'\n"
        ));

    // $ at.mkdir dir && at.touch file
    // $ mv dir file
    scene
        .ucmd()
        .arg(dir)
        .arg(file_a)
        .fails()
        .stderr_only(format!(
            "mv: cannot overwrite non-directory '{file_a}' with directory '{dir}'\n"
        ));
}

#[test]
fn test_mv_verbose() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "test_mv_verbose_dir";
    let file_a = "test_mv_verbose_file_a";
    let file_b = "test_mv_verbose_file_b";
    at.mkdir(dir);
    at.touch(file_a);
    at.touch(file_b);

    scene
        .ucmd()
        .arg("-v")
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .stdout_only(format!("renamed '{file_a}' -> '{file_b}'\n"));

    at.touch(file_a);
    scene
        .ucmd()
        .arg("-vb")
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .stdout_only(format!(
            "renamed '{file_a}' -> '{file_b}' (backup: '{file_b}~')\n"
        ));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
#[cfg(any(target_os = "linux", target_os = "android"))] // mkdir does not support -m on windows. Freebsd doesn't return a permission error either.
#[cfg(feature = "mkdir")]
fn test_mv_permission_error() {
    let scene = TestScenario::new("mkdir");
    let folder1 = "bar";
    let folder2 = "foo";
    let folder_to_move = "bar/foo";
    scene.ucmd().arg("-m444").arg(folder1).succeeds();
    scene.ucmd().arg("-m777").arg(folder2).succeeds();

    scene
        .ccmd("mv")
        .arg(folder2)
        .arg(folder_to_move)
        .fails()
        .stderr_contains("Permission denied");
}

#[test]
fn test_mv_interactive_error() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "test_mv_errors_dir";
    let file_a = "test_mv_errors_file_a";
    at.mkdir(dir);
    at.touch(file_a);

    // $ at.mkdir dir && at.touch file
    // $ mv -i dir file
    // err == mv: cannot overwrite non-directory 'file' with directory 'dir'
    assert!(
        !scene
            .ucmd()
            .arg("-i")
            .arg(dir)
            .arg(file_a)
            .pipe_in("y")
            .fails()
            .stderr_str()
            .is_empty()
    );
}

#[test]
fn test_mv_arg_interactive_skipped() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-vi", "a", "b"])
        .pipe_in("N\n")
        .ignore_stdin_write_error()
        .succeeds()
        .stderr_only("mv: overwrite 'b'? ");
}

#[test]
fn test_mv_interactive_declined_among_several_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    for name in ["a", "b"] {
        at.write(name, "new");
        at.write(format!("dir/{name}"), "old");
    }
    ucmd.args(&["-i", "a", "b", "dir"])
        .pipe_in("n\ny\n")
        .succeeds()
        .no_stdout();
    assert_eq!(at.read("a"), "new");
    assert_eq!(at.read("dir/a"), "old");
    assert!(!at.file_exists("b"));
    assert_eq!(at.read("dir/b"), "new");
}

#[test]
fn test_mv_interactive_declined_directory_onto_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("b");
    ucmd.args(&["-i", "-T", "a", "b"])
        .pipe_in("n\n")
        .succeeds()
        .stderr_only("mv: overwrite 'b'? ");
    assert!(at.dir_exists("a"));
}

#[test]
fn test_mv_arg_interactive_skipped_vin() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.touch("b");
    ucmd.args(&["-vin", "a", "b", "--debug"])
        .succeeds()
        .stdout_contains("skipped 'b'");
}

#[test]
fn test_mv_into_self_data() {
    let scene = TestScenario::new(util_name!());

    let at = &scene.fixtures;
    let sub_dir = "sub_folder";
    let file1 = "t1.test";
    let file2 = "sub_folder/t2.test";

    let file1_result_location = "sub_folder/t1.test";

    at.mkdir(sub_dir);
    at.touch(file1);
    at.touch(file2);

    scene
        .ucmd()
        .arg(file1)
        .arg(sub_dir)
        .arg(sub_dir)
        .fails_with_code(1);

    // sub_dir exists, file1 has been moved, file2 still exists.
    assert!(at.dir_exists(sub_dir));
    assert!(at.file_exists(file1_result_location));
    assert!(at.file_exists(file2));
    assert!(!at.file_exists(file1));
}

#[rstest]
#[case(vec!["mydir"], vec!["mydir", "mydir"], "mv: cannot move 'mydir' to a subdirectory of itself, 'mydir/mydir'")]
#[case(vec!["mydir"], vec!["mydir/", "mydir/"], "mv: cannot move 'mydir/' to a subdirectory of itself, 'mydir/mydir'")]
#[case(vec!["mydir"], vec!["./mydir", "mydir", "mydir/"], "mv: cannot move './mydir' to a subdirectory of itself, 'mydir/mydir'")]
#[case(vec!["mydir"], vec!["mydir/", "mydir/mydir_2/"], "mv: cannot move 'mydir/' to a subdirectory of itself, 'mydir/mydir_2/'")]
#[case(vec!["mydir/mydir_2"], vec!["mydir", "mydir/mydir_2"], "mv: cannot move 'mydir' to a subdirectory of itself, 'mydir/mydir_2/mydir'\n")]
#[case(vec!["mydir/mydir_2"], vec!["mydir/", "mydir/mydir_2/"], "mv: cannot move 'mydir/' to a subdirectory of itself, 'mydir/mydir_2/mydir'\n")]
#[case(vec!["mydir", "mydir_2"], vec!["mydir/", "mydir_2/", "mydir_2/"], "mv: cannot move 'mydir_2/' to a subdirectory of itself, 'mydir_2/mydir_2'")]
#[case(vec!["mydir"], vec!["mydir/", "mydir"], "mv: cannot move 'mydir/' to a subdirectory of itself, 'mydir/mydir'")]
#[case(vec!["mydir"], vec!["-T", "mydir", "mydir"], "mv: 'mydir' and 'mydir' are the same file")]
#[case(vec!["mydir"], vec!["mydir/", "mydir/../"], "mv: 'mydir/' and 'mydir/../mydir' are the same file")]
fn test_mv_directory_self(
    #[case] dirs: Vec<&str>,
    #[case] args: Vec<&str>,
    #[case] expected_error: &str,
) {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    for dir in dirs {
        at.mkdir_all(dir);
    }
    scene
        .ucmd()
        .args(&args)
        .fails()
        .stderr_contains(expected_error);
}

// A trailing slash names the link's directory, which rename refuses with ENOTDIR.
#[cfg(target_os = "linux")]
#[rstest]
#[case::into_target(&["l/", "d"], "'l/' to 'd/l'")]
#[case::double_slash(&["l//", "d"], "'l//' to 'd/l'")]
#[case::target_dir(&["-t", "d", "l/"], "'l/' to 'd/l'")]
#[case::subdir(&["l/", "d/sub"], "'l/' to 'd/sub/l'")]
#[case::itself(&["l/", "l"], "'l/' to 'l/l'")]
fn test_mv_symlink_with_trailing_slash_into_its_target(#[case] args: &[&str], #[case] names: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("d/sub");
    at.relative_symlink_dir("d", "l");
    ucmd.args(args)
        .fails_with_code(1)
        .stderr_only(format!("mv: cannot move {names}: Not a directory\n"));
    assert!(at.is_symlink("l"));
    assert!(at.dir_exists("d/sub"));
}

#[test]
fn test_mv_dir_into_dir_with_source_name_a_prefix_of_target_name() {
    let (at, mut ucmd) = at_and_ucmd!();
    let source = "test";
    let target = "test2";

    at.mkdir(source);
    at.mkdir(target);

    ucmd.arg(source).arg(target).succeeds().no_output();

    assert!(at.dir_exists(format!("{target}/{source}")));
}

#[test]
fn test_mv_rename_error_names_source_and_target() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    let result = scene.ucmd().arg("a").arg("missing/b").fails_with_code(1);
    #[cfg(unix)]
    result.stderr_only("mv: cannot move 'a' to 'missing/b': No such file or directory\n");
    #[cfg(not(unix))]
    result.stderr_contains("mv: cannot move 'a' to 'missing/b': ");

    assert!(at.file_exists("a"));
}

#[test]
#[cfg(unix)]
fn test_mv_rename_error_permission_denied_names_paths() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.mkdir("ro");
    at.set_mode("ro", 0o555);
    scene
        .ucmd()
        .arg("a")
        .arg("ro/b")
        .fails_with_code(1)
        .stderr_only("mv: cannot move 'a' to 'ro/b': Permission denied\n");
    assert!(at.file_exists("a"));
    assert!(!at.file_exists("ro/b"));
}

#[test]
fn test_mv_file_into_dir_where_both_are_files() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    at.touch("b");
    scene
        .ucmd()
        .arg("a")
        .arg("b/")
        .fails()
        .stderr_contains("mv: failed to access 'b/': Not a directory");
}

#[test]
fn test_mv_seen_file() {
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

    // a/f has been moved into c/f
    assert!(at.plus("c").join("f").exists());
    // b/f still exists
    assert!(at.plus("b").join("f").exists());
    // a/f no longer exists
    assert!(!at.plus("a").join("f").exists());
}

#[test]
fn test_mv_seen_multiple_files_to_directory() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("a");
    at.mkdir("b");
    at.mkdir("c");
    at.write("a/f", "a");
    at.write("b/f", "b");
    at.write("b/g", "g");

    let result = ts.ucmd().arg("a/f").arg("b/f").arg("b/g").arg("c").fails();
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

    assert!(!at.plus("a").join("f").exists());
    assert!(at.plus("b").join("f").exists());
    assert!(!at.plus("b").join("g").exists());
    assert!(at.plus("c").join("f").exists());
    assert!(at.plus("c").join("g").exists());
}

#[test]
fn test_mv_dir_into_file_where_both_are_files() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("a", "source");
    at.write("b", "target");
    scene
        .ucmd()
        .arg("a/")
        .arg("b")
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("mv: cannot stat 'a/': Not a directory\n");

    assert_eq!(at.read("a"), "source");
    assert_eq!(at.read("b"), "target");
}

#[test]
fn test_mv_dir_into_path_slash() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("a");
    scene.ucmd().arg("a").arg("e/").succeeds();
    assert!(at.dir_exists("e"));
    at.mkdir("b");
    at.mkdir("f");
    scene.ucmd().arg("b").arg("f/").succeeds();
    assert!(at.dir_exists("f/b"));
}

#[cfg(any(
    target_os = "freebsd",
    target_os = "hurd",
    target_os = "linux",
    target_os = "android",
    target_os = "netbsd"
))]
#[test]
fn test_acl() {
    use std::process::Command;

    use uutests::util::compare_xattrs;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let path1 = "a";
    let path2 = "b";
    let file_target = "b/file";
    at.mkdir(path1);
    at.mkdir(path2);
    let filename = "a/file";
    at.touch(filename);
    let path = at.plus(filename);

    // calling the command directly. xattr requires some dev packages to be installed
    // and it adds a complex dependency just for a test
    match Command::new("setfacl")
        .args(["-m", "group::rwx", path1])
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

    scene.ucmd().arg(&path).arg(path2).succeeds();

    assert!(compare_xattrs(&path, file_target));
}

#[test]
#[cfg(windows)]
fn test_move_should_not_fallback_to_copy() {
    use std::os::windows::fs::OpenOptionsExt;

    let (at, mut ucmd) = at_and_ucmd!();

    let locked_file = "a_file_is_locked";
    let locked_file_path = at.plus(locked_file);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .share_mode(
            uucore::windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ
                | uucore::windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE,
        )
        .open(locked_file_path);

    let target_file = "target_file";
    ucmd.arg(locked_file).arg(target_file).fails();

    assert!(at.file_exists(locked_file));
    assert!(!at.file_exists(target_file));

    drop(file);
}

#[test]
#[cfg(unix)]
fn test_move_should_not_fallback_to_copy() {
    let (at, mut ucmd) = at_and_ucmd!();

    let readonly_dir = "readonly_dir";
    let locked_file = "readonly_dir/a_file_is_locked";
    at.mkdir(readonly_dir);
    at.touch(locked_file);
    at.set_mode(readonly_dir, 0o555);

    let target_file = "target_file";
    ucmd.arg(locked_file).arg(target_file).fails();

    assert!(at.file_exists(locked_file));
    assert!(!at.file_exists(target_file));
}

// A directory containing two symlinks that point back at an ancestor must not
// send the hardlink pre-scan into an exponential walk.
#[test]
#[cfg(unix)]
fn test_mv_dir_with_symlink_cycles_terminates() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir");
    at.mkdir("dest");
    at.write("dir/file", "content");
    at.relative_symlink_dir(".", "dir/loop1");
    at.relative_symlink_dir(".", "dir/loop2");

    ucmd.arg("dir").arg("dest/").succeeds().no_output();

    assert!(at.dir_exists("dest/dir"));
    assert_eq!(at.read("dest/dir/file"), "content");
    assert!(at.is_symlink("dest/dir/loop1"));
    assert!(at.is_symlink("dest/dir/loop2"));
    assert!(!at.dir_exists("dir"));
}

// Todo:

// $ at.touch a b
// $ chmod -w b
// $ ll
// total 0
// -rw-rw-r-- 1 user user 0 okt 25 11:21 a
// -r--r--r-- 1 user user 0 okt 25 11:21 b
// $
// $ mv -v a b
// mv: try to overwrite 'b', overriding mode 0444 (r--r--r--)? y
// 'a' -> 'b'

#[cfg(target_os = "linux")]
mod inter_partition_copying {
    use rstest::rstest;
    use std::fs::{self, set_permissions, write};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use tempfile::TempDir;
    use uutests::util::TestScenario;
    use uutests::util_name;

    // setuid/setgid must survive a cross-device move when ownership is
    // preserved. The mover owns the file here, so the chown is a no-op and the
    // bits are legitimate; only a failed chown justifies stripping them, and
    // that needs a second uid, so it is exercised out of band rather than here.
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_inter_partition_keeps_setuid_when_ownership_preserved() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.write("src", "src contents");
        set_permissions(at.plus("src"), PermissionsExt::from_mode(0o6755))
            .expect("Unable to set setuid/setgid on src");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory");
        let dest = other_fs_tempdir.path().join("dest");

        scene
            .ucmd()
            .arg("src")
            .arg(dest.to_str().unwrap())
            .succeeds();

        let mode = fs::metadata(&dest)
            .expect("destination should exist")
            .permissions()
            .mode()
            & 0o7777;
        assert_eq!(
            mode, 0o6755,
            "setuid/setgid must be kept when ownership was preserved, got {mode:o}"
        );
    }

    // The same goes for a file moved along with the directory holding it.
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_inter_partition_dir_keeps_setuid_of_files() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.mkdir_all("tools/bin");
        at.write("tools/bin/helper", "helper contents");
        set_permissions(
            at.plus("tools/bin/helper"),
            PermissionsExt::from_mode(0o6711),
        )
        .unwrap();

        let other_fs_tempdir = TempDir::new_in("/dev/shm/").unwrap();
        let dest = other_fs_tempdir.path().join("tools");

        scene.ucmd().arg("tools").arg(&dest).succeeds().no_output();

        let moved = dest.join("bin/helper");
        let mode = fs::metadata(&moved).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o6711, "got {mode:o}");
        assert_eq!(fs::read_to_string(&moved).unwrap(), "helper contents");
        assert!(!at.dir_exists("tools"));
    }

    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[rstest::rstest]
    #[case::file("note", &[""])]
    #[case::symlink("link", &[""])]
    #[case::fifo("pipe", &[""])]
    #[case::directory("album", &["", "note", "link", "pipe", "empty"])]
    fn test_mv_inter_partition_keeps_times(#[case] source: &str, #[case] moved: &[&str]) {
        use filetime::{FileTime, set_symlink_file_times};

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let accessed = FileTime::from_unix_time(1_111_111_111, 222_000_000);
        let modified = FileTime::from_unix_time(1_234_567_890, 987_654_321);

        at.mkdir_all("album/empty");
        for dir in ["", "album/"] {
            at.write(format!("{dir}note"), "note contents");
            at.relative_symlink_file("missing", format!("{dir}link"));
            at.mkfifo(format!("{dir}pipe"));
        }
        // The directory itself comes last, as filling it changes its times.
        for name in moved.iter().rev() {
            let path = at.plus(source).join(name);
            // A trailing slash would follow a symlink.
            let path = path.components().as_path();
            set_symlink_file_times(path, accessed, modified).unwrap();
        }

        let other_fs_tempdir = TempDir::new_in("/dev/shm/").unwrap();
        let dest = other_fs_tempdir.path().join("moved");
        scene.ucmd().arg(source).arg(&dest).succeeds().no_output();

        for name in moved {
            let path = dest.join(name);
            let meta = fs::symlink_metadata(path.components().as_path()).unwrap();
            assert_eq!(
                FileTime::from_last_modification_time(&meta),
                modified,
                "{name:?}"
            );
            // mv reads directories and symlinks before it gets to copy them.
            if !meta.is_dir() && !meta.is_symlink() {
                assert_eq!(FileTime::from_last_access_time(&meta), accessed, "{name:?}");
            }
        }
    }

    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[rstest::rstest]
    #[case::private("queue", 0o600)]
    #[case::wider_than_umask("queue", 0o662)]
    #[case::private_in_directory("spool", 0o600)]
    #[case::wider_than_umask_in_directory("spool", 0o662)]
    fn test_mv_inter_partition_keeps_fifo_mode(#[case] source: &str, #[case] mode: u32) {
        use std::os::unix::fs::FileTypeExt;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        at.mkdir("spool");
        for fifo in ["queue", "spool/queue"] {
            at.mkfifo(fifo);
            set_permissions(at.plus(fifo), PermissionsExt::from_mode(mode)).unwrap();
        }

        let other_fs_tempdir = TempDir::new_in("/dev/shm/").unwrap();
        scene
            .ucmd()
            .umask(0o027)
            .arg(source)
            .arg(other_fs_tempdir.path())
            .succeeds()
            .no_output();

        let source_fifo = if source == "spool" {
            "spool/queue"
        } else {
            source
        };
        let meta = fs::symlink_metadata(other_fs_tempdir.path().join(source_fifo)).unwrap();
        assert!(meta.file_type().is_fifo());
        assert_eq!(meta.permissions().mode() & 0o7777, mode);
        assert!(!at.plus(source).exists());
    }

    // Directories below the moved one keep their mode and their ACL (#15784).
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    pub(crate) fn test_mv_inter_partition_keeps_subdir_mode_and_acl() {
        use std::path::Path;
        use std::process::Command;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.mkdir_all("site/private");
        at.write("site/private/notes.txt", "internal only");
        set_permissions(at.plus("site/private"), PermissionsExt::from_mode(0o700))
            .expect("Unable to set the mode of site/private");
        set_permissions(at.plus("site"), PermissionsExt::from_mode(0o700))
            .expect("Unable to set the mode of site");

        let get_acl = |path: &Path| {
            Command::new("getfacl")
                .args(["-c", "-n"])
                .arg(path)
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| out.stdout)
        };
        // The ACL part is skipped when setfacl is missing or either filesystem has no ACLs.
        let set_acl = |path: &Path| {
            Command::new("setfacl")
                .args(["-m", "u:65534:---"])
                .arg(path)
                .status()
                .is_ok_and(|status| status.success())
        };
        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory");
        let dest = other_fs_tempdir.path().join("site");

        let check_acl = set_acl(&at.plus("site/private")) && set_acl(other_fs_tempdir.path());
        let acl_before = get_acl(&at.plus("site/private"));

        scene
            .ucmd()
            .arg("site")
            .arg(dest.to_str().unwrap())
            .succeeds();

        let mode_of = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let mode = mode_of(&dest);
        assert_eq!(mode, 0o700, "site should stay 0700, got {mode:o}");
        let moved = dest.join("private");
        let mode = mode_of(&moved);
        assert_eq!(mode, 0o700, "site/private should stay 0700, got {mode:o}");
        if check_acl {
            assert_eq!(get_acl(&moved), acl_before, "site/private lost its ACL");
        }
    }

    // The source mode is applied to a copied directory only after its contents,
    // so when the copy fails the directories created so far must not be left
    // with the umask-based mode, which would open a 0700 source to everyone.
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    pub(crate) fn test_mv_inter_partition_failed_copy_keeps_dirs_private() {
        use std::path::Path;

        if rustix::process::geteuid().is_root() {
            println!("test skipped: root can read the unreadable file");
            return;
        }

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.mkdir_all("private/sub");
        at.write("private/notes.txt", "secret");
        at.write("private/sub/unreadable", "x");
        set_permissions(
            at.plus("private/sub/unreadable"),
            PermissionsExt::from_mode(0o000),
        )
        .expect("Unable to make private/sub/unreadable unreadable");
        set_permissions(at.plus("private/sub"), PermissionsExt::from_mode(0o700))
            .expect("Unable to set the mode of private/sub");
        set_permissions(at.plus("private"), PermissionsExt::from_mode(0o700))
            .expect("Unable to set the mode of private");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory");
        let dest = other_fs_tempdir.path().join("private");

        scene
            .ucmd()
            .umask(0o022)
            .arg("private")
            .arg(dest.to_str().unwrap())
            .fails();

        let mode_of = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        for dir in [dest.clone(), dest.join("sub")] {
            let mode = mode_of(&dir);
            assert_eq!(
                mode,
                0o700,
                "{} should be 0700, got {mode:o}",
                dir.display()
            );
        }
        assert!(at.dir_exists("private/sub"), "the source must be kept");
    }

    // Ensure that the copying code used in an inter-partition move unlinks the destination symlink.
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_unlinks_dest_symlink() {
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        // create a file in the current partition.
        at.write("src", "src contents");

        // create a folder in another partition.
        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory");

        // create a file inside that folder.
        let other_fs_file_path = other_fs_tempdir.path().join("other_fs_file");
        write(&other_fs_file_path, "other fs file contents")
            .expect("Unable to write to other_fs_file");

        // create a symlink to the file inside the same directory.
        let symlink_path = other_fs_tempdir.path().join("symlink_to_file");
        symlink(&other_fs_file_path, &symlink_path).expect("Unable to create symlink_to_file");

        // mv src to symlink in another partition
        scene
            .ucmd()
            .arg("src")
            .arg(symlink_path.to_str().unwrap())
            .succeeds();

        // make sure that src got removed.
        assert!(!at.file_exists("src"));

        // make sure symlink got unlinked
        assert!(!symlink_path.is_symlink());

        // make sure that file contents in other_fs_file didn't change.
        assert_eq!(
            fs::read_to_string(&other_fs_file_path).expect("Unable to read other_fs_file"),
            "other fs file contents"
        );

        // make sure that src file contents got copied into new file created in symlink_path
        assert_eq!(
            fs::read_to_string(&symlink_path).expect("Unable to read other_fs_file"),
            "src contents"
        );
    }

    // In an inter-partition move if unlinking the destination symlink fails, ensure
    // that it would output the proper error message.
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_unlinks_dest_symlink_error_message() {
        use uutests::util::TestScenario;
        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.write("src", "src contents");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory");
        let other_fs_file_path = other_fs_tempdir.path().join("other_fs_file");
        write(&other_fs_file_path, "other fs file contents")
            .expect("Unable to write to other_fs_file");

        let symlink_path = other_fs_tempdir.path().join("symlink_to_file");
        symlink(&other_fs_file_path, &symlink_path).expect("Unable to create symlink_to_file");

        set_permissions(other_fs_tempdir.path(), PermissionsExt::from_mode(0o555))
            .expect("Unable to set permissions for temp directory");

        // mv src to symlink in another partition
        scene
            .ucmd()
            .arg("src")
            .arg(symlink_path.to_str().unwrap())
            .fails()
            .stderr_contains("inter-device move failed:")
            .stderr_contains("Permission denied");
    }

    // Test that hardlinks are preserved when moving files across partitions
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_preserves_hardlinks_across_partitions() {
        use std::fs;
        use std::os::unix::fs::MetadataExt;
        use tempfile::TempDir;
        use uutests::util::TestScenario;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.write("file1", "test content");
        at.hard_link("file1", "file2");

        let metadata1 = fs::metadata(at.plus("file1")).expect("Failed to get metadata for file1");
        let metadata2 = fs::metadata(at.plus("file2")).expect("Failed to get metadata for file2");
        assert_eq!(
            metadata1.ino(),
            metadata2.ino(),
            "Files should have same inode before move"
        );
        assert_eq!(
            metadata1.nlink(),
            2,
            "Files should have nlink=2 before move"
        );

        // Create a target directory in another partition (using /dev/shm which is typically tmpfs)
        let other_fs_tempdir = TempDir::new_in("/dev/shm/")
            .expect("Unable to create temp directory in /dev/shm - test requires tmpfs");

        scene
            .ucmd()
            .arg("file1")
            .arg("file2")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds();

        assert!(!at.file_exists("file1"), "file1 should not exist in source");
        assert!(!at.file_exists("file2"), "file2 should not exist in source");

        let moved_file1 = other_fs_tempdir.path().join("file1");
        let moved_file2 = other_fs_tempdir.path().join("file2");
        assert!(moved_file1.exists(), "file1 should exist in destination");
        assert!(moved_file2.exists(), "file2 should exist in destination");

        let moved_metadata1 =
            fs::metadata(&moved_file1).expect("Failed to get metadata for moved file1");
        let moved_metadata2 =
            fs::metadata(&moved_file2).expect("Failed to get metadata for moved file2");

        assert_eq!(
            moved_metadata1.ino(),
            moved_metadata2.ino(),
            "Files should have same inode after cross-partition move (hardlinks preserved)"
        );
        assert_eq!(
            moved_metadata1.nlink(),
            2,
            "Files should have nlink=2 after cross-partition move"
        );

        // Verify content is preserved
        assert_eq!(
            fs::read_to_string(&moved_file1).expect("Failed to read moved file1"),
            "test content"
        );
        assert_eq!(
            fs::read_to_string(&moved_file2).expect("Failed to read moved file2"),
            "test content"
        );
    }

    // Test that hardlinks are preserved even with multiple sets of hardlinked files
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    #[allow(clippy::too_many_lines)]
    #[allow(clippy::similar_names)]
    fn test_mv_preserves_multiple_hardlink_groups_across_partitions() {
        use std::fs::metadata;
        use std::os::unix::fs::MetadataExt;
        use tempfile::TempDir;
        use uutests::util::TestScenario;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.write("group1_file1", "content group 1");
        at.hard_link("group1_file1", "group1_file2");

        at.write("group2_file1", "content group 2");
        at.hard_link("group2_file1", "group2_file2");

        at.write("single_file", "single file content");

        let g1f1_meta = metadata(at.plus("group1_file1")).unwrap();
        let g1f2_meta = metadata(at.plus("group1_file2")).unwrap();
        let g2f1_meta = metadata(at.plus("group2_file1")).unwrap();
        let g2f2_meta = metadata(at.plus("group2_file2")).unwrap();
        let single_meta = metadata(at.plus("single_file")).unwrap();

        assert_eq!(
            g1f1_meta.ino(),
            g1f2_meta.ino(),
            "Group 1 files should have same inode"
        );
        assert_eq!(
            g2f1_meta.ino(),
            g2f2_meta.ino(),
            "Group 2 files should have same inode"
        );
        assert_ne!(
            g1f1_meta.ino(),
            g2f1_meta.ino(),
            "Different groups should have different inodes"
        );
        assert_eq!(single_meta.nlink(), 1, "Single file should have nlink=1");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

        scene
            .ucmd()
            .arg("group1_file1")
            .arg("group1_file2")
            .arg("group2_file1")
            .arg("group2_file2")
            .arg("single_file")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds();

        // Verify hardlinks are preserved for both groups
        let moved_g1f1 = other_fs_tempdir.path().join("group1_file1");
        let moved_g1f2 = other_fs_tempdir.path().join("group1_file2");
        let moved_g2f1 = other_fs_tempdir.path().join("group2_file1");
        let moved_g2f2 = other_fs_tempdir.path().join("group2_file2");
        let moved_single = other_fs_tempdir.path().join("single_file");

        let moved_g1f1_meta = metadata(&moved_g1f1).unwrap();
        let moved_g1f2_meta = metadata(&moved_g1f2).unwrap();
        let moved_g2f1_meta = metadata(&moved_g2f1).unwrap();
        let moved_g2f2_meta = metadata(&moved_g2f2).unwrap();
        let moved_single_meta = metadata(&moved_single).unwrap();

        assert_eq!(
            moved_g1f1_meta.ino(),
            moved_g1f2_meta.ino(),
            "Group 1 files should still be hardlinked after move"
        );
        assert_eq!(
            moved_g1f1_meta.nlink(),
            2,
            "Group 1 files should have nlink=2"
        );

        assert_eq!(
            moved_g2f1_meta.ino(),
            moved_g2f2_meta.ino(),
            "Group 2 files should still be hardlinked after move"
        );
        assert_eq!(
            moved_g2f1_meta.nlink(),
            2,
            "Group 2 files should have nlink=2"
        );

        assert_ne!(
            moved_g1f1_meta.ino(),
            moved_g2f1_meta.ino(),
            "Different groups should still have different inodes"
        );

        assert_eq!(
            moved_single_meta.nlink(),
            1,
            "Single file should still have nlink=1"
        );

        assert_eq!(fs::read_to_string(&moved_g1f1).unwrap(), "content group 1");
        assert_eq!(fs::read_to_string(&moved_g1f2).unwrap(), "content group 1");
        assert_eq!(fs::read_to_string(&moved_g2f1).unwrap(), "content group 2");
        assert_eq!(fs::read_to_string(&moved_g2f2).unwrap(), "content group 2");
        assert_eq!(
            fs::read_to_string(&moved_single).unwrap(),
            "single file content"
        );
    }

    // Test hardlinks within directories being moved, including a case with -T onto an
    // existing empty directory
    #[rstest]
    #[case::with_minus_t(true)]
    #[case::without_minus_t(false)]
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    fn test_mv_preserves_hardlinks_in_directories_to_files_across_partitions(
        #[case] with_minus_t: bool,
    ) {
        use std::fs::metadata;
        use std::os::unix::fs::MetadataExt;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;
        let basedir: &str = "somedir";
        let file_name = "the_file";
        let link_name = "hard_link";

        let file = format!("{basedir}/{file_name}");
        let link = format!("{basedir}/{link_name}");

        at.mkdir(basedir);
        at.write(&file, "directory file content");
        at.hard_link(&file, &link);

        let f1_meta = metadata(at.plus(&file)).unwrap();
        let f2_meta = metadata(at.plus(&link)).unwrap();

        assert_eq!(
            f1_meta.ino(),
            f2_meta.ino(),
            "Both files should have same inode before move"
        );
        assert_eq!(
            f1_meta.nlink(),
            2,
            "'{file}' should have nlink=2 before move"
        );

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

        let mut ucmd = scene.ucmd();

        let new_dest = other_fs_tempdir.path().join("random");
        if with_minus_t {
            fs::create_dir(&new_dest).unwrap();
            assert!(
                new_dest.is_dir(),
                "dest must be an existing empty dir so mv -T replaces it"
            );
            ucmd.arg("-T");
        } else {
            assert!(
                !new_dest.exists(),
                "dest must not exist so mv renames instead of moving into it"
            );
        }

        ucmd.arg(basedir).arg(new_dest.to_str().unwrap()).succeeds();

        let f1_meta = metadata(new_dest.as_path().join(file_name)).unwrap();
        let f2_meta = metadata(new_dest.as_path().join(link_name)).unwrap();
        assert_eq!(
            f1_meta.ino(),
            f2_meta.ino(),
            "Both files should've had same inodes because there was a hard link"
        );
    }

    // Test hardlinks within directories being moved
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_preserves_hardlinks_in_directories_across_partitions() {
        use std::fs::metadata;
        use std::os::unix::fs::MetadataExt;
        use tempfile::TempDir;
        use uutests::util::TestScenario;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.write("f", "file content");
        at.hard_link("f", "g");

        at.mkdir("a");
        at.mkdir("b");
        at.write("a/1", "directory file content");
        at.hard_link("a/1", "b/1");

        let f_meta = metadata(at.plus("f")).unwrap();
        let g_meta = metadata(at.plus("g")).unwrap();
        let a1_meta = metadata(at.plus("a/1")).unwrap();
        let b1_meta = metadata(at.plus("b/1")).unwrap();

        assert_eq!(
            f_meta.ino(),
            g_meta.ino(),
            "f and g should have same inode before move"
        );
        assert_eq!(f_meta.nlink(), 2, "f should have nlink=2 before move");
        assert_eq!(
            a1_meta.ino(),
            b1_meta.ino(),
            "a/1 and b/1 should have same inode before move"
        );
        assert_eq!(a1_meta.nlink(), 2, "a/1 should have nlink=2 before move");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

        scene
            .ucmd()
            .arg("f")
            .arg("g")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds();

        scene
            .ucmd()
            .arg("a")
            .arg("b")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds();

        let moved_f = other_fs_tempdir.path().join("f");
        let moved_g = other_fs_tempdir.path().join("g");
        let moved_f_metadata = metadata(&moved_f).unwrap();
        let moved_second_file_metadata = metadata(&moved_g).unwrap();

        assert_eq!(
            moved_f_metadata.ino(),
            moved_second_file_metadata.ino(),
            "f and g should have same inode after cross-partition move"
        );
        assert_eq!(
            moved_f_metadata.nlink(),
            2,
            "f should have nlink=2 after move"
        );

        // Verify directory files' hardlinks are preserved (the main test)
        let moved_dir_a_file = other_fs_tempdir.path().join("a/1");
        let moved_dir_second_file = other_fs_tempdir.path().join("b/1");
        let moved_dir_a_file_metadata = metadata(&moved_dir_a_file).unwrap();
        let moved_dir_second_file_metadata = metadata(&moved_dir_second_file).unwrap();

        assert_eq!(
            moved_dir_a_file_metadata.ino(),
            moved_dir_second_file_metadata.ino(),
            "a/1 and b/1 should have same inode after cross-partition directory move (hardlinks preserved)"
        );
        assert_eq!(
            moved_dir_a_file_metadata.nlink(),
            2,
            "a/1 should have nlink=2 after move"
        );

        assert_eq!(fs::read_to_string(&moved_f).unwrap(), "file content");
        assert_eq!(fs::read_to_string(&moved_g).unwrap(), "file content");
        assert_eq!(
            fs::read_to_string(&moved_dir_a_file).unwrap(),
            "directory file content"
        );
        assert_eq!(
            fs::read_to_string(&moved_dir_second_file).unwrap(),
            "directory file content"
        );
    }

    // Test complex scenario with multiple hardlink groups across nested directories
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    #[allow(clippy::too_many_lines)]
    #[allow(clippy::similar_names)]
    fn test_mv_preserves_complex_hardlinks_across_nested_directories() {
        use std::fs::metadata;
        use std::os::unix::fs::MetadataExt;
        use tempfile::TempDir;
        use uutests::util::TestScenario;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.mkdir("dir1");
        at.mkdir("dir1/subdir1");
        at.mkdir("dir1/subdir2");
        at.mkdir("dir2");
        at.mkdir("dir2/subdir1");

        at.write("dir1/subdir1/file_a", "content A");
        at.hard_link("dir1/subdir1/file_a", "dir1/subdir2/file_a_link1");
        at.hard_link("dir1/subdir1/file_a", "dir2/subdir1/file_a_link2");

        at.write("dir1/file_b", "content B");
        at.hard_link("dir1/file_b", "dir2/file_b_link");

        at.write("dir1/subdir1/nested_file", "nested content");
        at.hard_link("dir1/subdir1/nested_file", "dir1/subdir2/nested_file_link");

        let orig_file_a_metadata = metadata(at.plus("dir1/subdir1/file_a")).unwrap();
        let orig_file_a_link1_metadata = metadata(at.plus("dir1/subdir2/file_a_link1")).unwrap();
        let orig_file_a_link2_metadata = metadata(at.plus("dir2/subdir1/file_a_link2")).unwrap();

        assert_eq!(orig_file_a_metadata.ino(), orig_file_a_link1_metadata.ino());
        assert_eq!(orig_file_a_metadata.ino(), orig_file_a_link2_metadata.ino());
        assert_eq!(
            orig_file_a_metadata.nlink(),
            3,
            "file_a group should have nlink=3"
        );

        let orig_file_b_metadata = metadata(at.plus("dir1/file_b")).unwrap();
        let orig_file_b_link_metadata = metadata(at.plus("dir2/file_b_link")).unwrap();
        assert_eq!(orig_file_b_metadata.ino(), orig_file_b_link_metadata.ino());
        assert_eq!(
            orig_file_b_metadata.nlink(),
            2,
            "file_b group should have nlink=2"
        );

        let nested_meta = metadata(at.plus("dir1/subdir1/nested_file")).unwrap();
        let nested_link_meta = metadata(at.plus("dir1/subdir2/nested_file_link")).unwrap();
        assert_eq!(nested_meta.ino(), nested_link_meta.ino());
        assert_eq!(
            nested_meta.nlink(),
            2,
            "nested file group should have nlink=2"
        );

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

        scene
            .ucmd()
            .arg("dir1")
            .arg("dir2")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds();

        let moved_file_a = other_fs_tempdir.path().join("dir1/subdir1/file_a");
        let moved_file_a_link1 = other_fs_tempdir.path().join("dir1/subdir2/file_a_link1");
        let moved_file_a_link2 = other_fs_tempdir.path().join("dir2/subdir1/file_a_link2");

        let final_file_a_metadata = metadata(&moved_file_a).unwrap();
        let final_file_a_link1_metadata = metadata(&moved_file_a_link1).unwrap();
        let final_file_a_link2_metadata = metadata(&moved_file_a_link2).unwrap();

        assert_eq!(
            final_file_a_metadata.ino(),
            final_file_a_link1_metadata.ino(),
            "file_a hardlinks should be preserved"
        );
        assert_eq!(
            final_file_a_metadata.ino(),
            final_file_a_link2_metadata.ino(),
            "file_a hardlinks should be preserved across directories"
        );
        assert_eq!(
            final_file_a_metadata.nlink(),
            3,
            "file_a group should still have nlink=3"
        );

        let moved_file_b = other_fs_tempdir.path().join("dir1/file_b");
        let moved_file_b_hardlink = other_fs_tempdir.path().join("dir2/file_b_link");
        let final_file_b_metadata = metadata(&moved_file_b).unwrap();
        let final_file_b_hardlink_metadata = metadata(&moved_file_b_hardlink).unwrap();

        assert_eq!(
            final_file_b_metadata.ino(),
            final_file_b_hardlink_metadata.ino(),
            "file_b hardlinks should be preserved"
        );
        assert_eq!(
            final_file_b_metadata.nlink(),
            2,
            "file_b group should still have nlink=2"
        );

        let moved_nested = other_fs_tempdir.path().join("dir1/subdir1/nested_file");
        let moved_nested_link = other_fs_tempdir
            .path()
            .join("dir1/subdir2/nested_file_link");
        let moved_nested_meta = metadata(&moved_nested).unwrap();
        let moved_nested_link_meta = metadata(&moved_nested_link).unwrap();

        assert_eq!(
            moved_nested_meta.ino(),
            moved_nested_link_meta.ino(),
            "nested file hardlinks should be preserved"
        );
        assert_eq!(
            moved_nested_meta.nlink(),
            2,
            "nested file group should still have nlink=2"
        );

        assert_eq!(fs::read_to_string(&moved_file_a).unwrap(), "content A");
        assert_eq!(
            fs::read_to_string(&moved_file_a_link1).unwrap(),
            "content A"
        );
        assert_eq!(
            fs::read_to_string(&moved_file_a_link2).unwrap(),
            "content A"
        );
        assert_eq!(fs::read_to_string(&moved_file_b).unwrap(), "content B");
        assert_eq!(
            fs::read_to_string(&moved_file_b_hardlink).unwrap(),
            "content B"
        );
        assert_eq!(fs::read_to_string(&moved_nested).unwrap(), "nested content");
        assert_eq!(
            fs::read_to_string(&moved_nested_link).unwrap(),
            "nested content"
        );
    }

    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_dir_with_fifo_across_partitions() {
        use std::os::unix::fs::FileTypeExt;
        use tempfile::TempDir;
        use uutests::util::TestScenario;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.mkdir("dir");
        at.mkfifo("dir/fifo");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

        scene
            .ucmd()
            .arg("dir")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds()
            .no_output();

        assert!(!at.dir_exists("dir"));
        let moved_fifo = other_fs_tempdir.path().join("dir/fifo");
        assert!(moved_fifo.symlink_metadata().unwrap().file_type().is_fifo());
    }

    // A symlink pointing at a hardlinked sibling must not be mistaken for a
    // member of that hardlink group. Keying the inode map on metadata() (which
    // follows symlinks) instead of symlink_metadata() made mv "preserve" the
    // hardlink by linking the regular files to the copied *symlink*, leaving
    // self-referential symlinks and destroying the content.
    #[uutests::wasi_ignore(HostPathsNotVisible)]
    #[test]
    fn test_mv_symlink_to_hardlinked_sibling_across_partitions() {
        use std::os::unix::fs::MetadataExt;

        let scene = TestScenario::new(util_name!());
        let at = &scene.fixtures;

        at.mkdir("dir");
        at.write("dir/realfile", "important data");
        at.hard_link("dir/realfile", "dir/realfile2");
        // Two symlinks so the test does not depend on readdir order: one sorts
        // before the hardlink group, one after.
        at.relative_symlink_file("realfile", "dir/aaa_link");
        at.relative_symlink_file("realfile", "dir/zzz_link");

        let other_fs_tempdir =
            TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

        scene
            .ucmd()
            .arg("dir")
            .arg(other_fs_tempdir.path().to_str().unwrap())
            .succeeds()
            .no_output();

        let moved_dir = other_fs_tempdir.path().join("dir");
        let moved_realfile = moved_dir.join("realfile");
        let moved_realfile2 = moved_dir.join("realfile2");

        for file in [&moved_realfile, &moved_realfile2] {
            assert!(
                file.symlink_metadata().unwrap().file_type().is_file(),
                "{} should still be a regular file, not a symlink",
                file.display()
            );
            assert_eq!(
                fs::read_to_string(file).unwrap(),
                "important data",
                "{} lost its content",
                file.display()
            );
        }

        let realfile_metadata = fs::metadata(&moved_realfile).unwrap();
        assert_eq!(
            realfile_metadata.ino(),
            fs::metadata(&moved_realfile2).unwrap().ino(),
            "realfile and realfile2 should still be hardlinked"
        );
        assert_eq!(
            realfile_metadata.nlink(),
            2,
            "the hardlink group should not have gained the symlinks"
        );

        for link in ["aaa_link", "zzz_link"] {
            let moved_link = moved_dir.join(link);
            assert!(
                moved_link
                    .symlink_metadata()
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{link} should still be a symlink"
            );
            assert_eq!(
                fs::read_link(&moved_link).unwrap(),
                std::path::Path::new("realfile"),
                "{link} should still point at realfile"
            );
        }
    }
}

#[test]
fn test_mv_error_msg_with_multiple_sources_that_does_not_exist() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("d");
    scene
        .ucmd()
        .arg("a")
        .arg("b/")
        .arg("d")
        .fails()
        .stderr_contains("mv: cannot stat 'a': No such file or directory")
        .stderr_contains("mv: cannot stat 'b/': No such file or directory");
}

// Tests for hardlink preservation (now always enabled)
#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_hardlink_preservation() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("file1", "test content");
    at.hard_link("file1", "file2");
    at.mkdir("target");

    ucmd.arg("file1")
        .arg("file2")
        .arg("target")
        .succeeds()
        .no_stderr();

    assert!(at.file_exists("target/file1"));
    assert!(at.file_exists("target/file2"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_hardlink_progress_indication() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.write("file1", "content1");
    at.write("file2", "content2");
    at.hard_link("file1", "file1_link");

    at.mkdir("target");

    // Test with progress bar and verbose mode
    ucmd.arg("--progress")
        .arg("--verbose")
        .arg("file1")
        .arg("file1_link")
        .arg("file2")
        .arg("target")
        .succeeds();

    // Verify all files were moved
    assert!(at.file_exists("target/file1"));
    assert!(at.file_exists("target/file1_link"));
    assert!(at.file_exists("target/file2"));
}

#[test]
#[cfg(all(unix, not(target_os = "android")))]
fn test_mv_mixed_hardlinks_and_regular_files() {
    use std::fs::metadata;
    use std::os::unix::fs::MetadataExt;

    let (at, mut ucmd) = at_and_ucmd!();

    // Create a mix of hardlinked and regular files
    at.write("hardlink1", "hardlink content");
    at.hard_link("hardlink1", "hardlink2");
    at.write("regular1", "regular content");
    at.write("regular2", "regular content 2");

    at.mkdir("target");

    // Move all files (hardlinks automatically preserved)
    ucmd.arg("hardlink1")
        .arg("hardlink2")
        .arg("regular1")
        .arg("regular2")
        .arg("target")
        .succeeds();

    // Verify all files moved
    assert!(at.file_exists("target/hardlink1"));
    assert!(at.file_exists("target/hardlink2"));
    assert!(at.file_exists("target/regular1"));
    assert!(at.file_exists("target/regular2"));

    // Verify hardlinks are preserved (on same filesystem)
    let h1_meta = metadata(at.plus("target/hardlink1")).unwrap();
    let h2_meta = metadata(at.plus("target/hardlink2")).unwrap();
    let r1_meta = metadata(at.plus("target/regular1")).unwrap();
    let r2_meta = metadata(at.plus("target/regular2")).unwrap();

    // Hardlinked files should have same inode if on same filesystem
    if h1_meta.dev() == h2_meta.dev() {
        assert_eq!(h1_meta.ino(), h2_meta.ino());
    }

    // Regular files should have different inodes
    assert_ne!(r1_meta.ino(), r2_meta.ino());
}

#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[test]
fn test_special_file_different_filesystem() {
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.mkfifo("f");
    at.mkdir("dest");
    let fifo = at.plus_as_string("f");
    let dest = at.plus_as_string("dest");
    let coreutils = uutests::util::get_tests_binary();
    ts.cmd("unshare")
        .args(&[
            "-rm",
            "sh",
            "-c",
            &format!(
                "mount -t tmpfs tmpfs {dest} && {coreutils} mv {fifo} {dest} && test -p {dest}/f"
            ),
        ])
        .succeeds()
        .no_output();
    assert!(!at.file_exists("f"));
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_no_copy() {
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("a", "a");
    scene
        .ucmd()
        .args(&["--no-copy", "a", "b"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("b"), "a");

    let other_fs_tempdir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target = other_fs_tempdir.path().join("b");
    scene
        .ucmd()
        .arg("--no-copy")
        .arg("b")
        .arg(&target)
        .fails_with_code(1)
        .stderr_contains(format!("mv: cannot move 'b' to '{}': ", target.display()));
    assert!(at.file_exists("b"));
    assert!(!target.exists());
}

/// Test cross-device move with permission denied error
/// Test partial failure handling where
/// a cross-device move fails due to permission errors when removing the target file
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_permission_denied() {
    use std::fs::{set_permissions, write};
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;
    use uutests::util::TestScenario;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("k", "source content");

    let other_fs_tempdir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");

    let target_file_path = other_fs_tempdir.path().join("k");
    write(&target_file_path, "target content").expect("Unable to write target file");

    // Remove write permissions from the directory to cause permission denied
    set_permissions(other_fs_tempdir.path(), PermissionsExt::from_mode(0o555))
        .expect("Unable to set directory permissions");

    // Attempt to move file to the other filesystem
    // This should fail with a permission denied error
    let result = scene
        .ucmd()
        .arg("-f")
        .arg("k")
        .arg(target_file_path.to_str().unwrap())
        .fails();

    // Check that it contains permission denied and references the file
    // The exact format may vary but should contain these key elements
    let stderr = result.stderr_str();
    assert!(stderr.contains("Permission denied") || stderr.contains("permission denied"));

    set_permissions(other_fs_tempdir.path(), PermissionsExt::from_mode(0o755))
        .expect("Unable to restore directory permissions");
}

/// Regression for #10015. The cross-device fallback unlinks the destination
/// and then creates a new file at the same path. An attacker who can write
/// to the destination directory could race to plant a symlink in that
/// window; without `O_NOFOLLOW` on the create, the copy would write through
/// the symlink. The deterministic stand-in here pre-plants the symlink:
/// `safe_copy::create_dest_restrictive` must refuse it with `ELOOP` rather
/// than truncate `victim`.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_refuses_planted_symlink_dest() {
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;
    use uutests::util::TestScenario;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("payload", "PAYLOAD_FROM_SRC");

    let dst_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let victim = dst_dir.path().join("victim");
    std::fs::write(&victim, "PROTECTED_DATA").expect("write victim");
    let target = dst_dir.path().join("target");
    symlink(&victim, &target).expect("plant symlink");

    // mv replaces the symlink at `target` with a fresh regular file. The
    // important invariant is that `victim` is never opened for write.
    scene
        .ucmd()
        .arg("-f")
        .arg("payload")
        .arg(target.to_str().unwrap())
        .succeeds();

    assert_eq!(
        std::fs::read_to_string(&victim).expect("victim still readable"),
        "PROTECTED_DATA",
        "cross-device mv must not write through a planted symlink at dest"
    );
}

/// Directory counterpart of `test_mv_cross_device_refuses_planted_symlink_dest`.
///
/// The cross-device directory fallback removes the destination and recreates it.
/// Recreation must fail closed: `create_dir_all` would accept a symlink-to-directory
/// left at the path and move the whole source tree through it, outside the destination.
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_dir_refuses_symlink_at_recreated_dest() {
    use tempfile::TempDir;
    use uutests::util::TestScenario;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let src_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let src = src_dir.path().join("srcdir");
    std::fs::create_dir(&src).expect("create src");
    std::fs::write(src.join("payload"), "PAYLOAD_FROM_SRC").expect("write payload");

    at.mkdir("victim");
    at.write("victim/guard", "PROTECTED_DATA");
    at.symlink_dir("victim", "target");

    // Whether this succeeds or fails, the invariant is that nothing from the
    // source is written inside `victim`.
    scene
        .ucmd()
        .arg("-T")
        .arg(src.to_str().unwrap())
        .arg("target")
        .run();

    assert!(
        !at.file_exists("victim/payload"),
        "cross-device dir move escaped the destination through a symlink"
    );
    assert_eq!(at.read("victim/guard"), "PROTECTED_DATA");
}

// `--context` without a context, or with an empty one, is like -Z
#[rstest]
#[case::z("-Z")]
#[case::context("--context")]
#[case::empty_context("--context=")]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mv_selinux_sets_default_context(#[case] arg: &str) {
    use std::fs::File;
    use uucore::selinux::{
        get_selinux_security_context, is_selinux_enabled, set_selinux_security_context,
    };

    if !is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return;
    }
    let selinux_type = |path: &Path| {
        let ctx = get_selinux_security_context(path, false).unwrap();
        ctx.split(':').nth(2).unwrap().to_owned()
    };

    // Unlike /tmp, target/tmp has a policy default
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let reference = dir.path().join("reference");
    File::create(&reference).unwrap();
    if set_selinux_security_context(&reference, None).is_err() {
        println!("Skipping SELinux test: cannot set the default context on the fixture");
        return;
    }
    let expected = selinux_type(&reference);

    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    File::create(&src).unwrap();
    let ctx = String::from("root:object_r:etc_t:s0");
    if expected == "etc_t" || set_selinux_security_context(&src, Some(&ctx)).is_err() {
        println!("Skipping SELinux test: cannot give the source a non-default context");
        return;
    }

    new_ucmd!().arg(arg).arg(&src).arg(&dst).succeeds();
    assert!(!src.exists());
    assert_eq!(selinux_type(&dst), expected);
}

#[test]
#[cfg(all(feature = "selinux", any(target_os = "linux", target_os = "android")))]
fn test_mv_selinux_context_is_applied() {
    if !uucore::selinux::is_selinux_enabled() {
        println!("Skipping SELinux test: SELinux is not enabled");
        return;
    }
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("src");

    // Request a context whose type differs from the one the file already
    // has, so that the test fails if mv keeps the original context instead
    // of applying the requested one.
    let src_context = get_getfattr_output(&at.plus_as_string("src"));
    let mut fields: Vec<&str> = src_context.splitn(4, ':').collect();
    assert_eq!(
        fields.len(),
        4,
        "unexpected SELinux context {src_context:?}"
    );
    let new_type = if fields[2] == "user_home_t" {
        "user_tmp_t"
    } else {
        "user_home_t"
    };
    fields[2] = new_type;
    let context = fields.join(":");

    scene
        .ucmd()
        .arg(format!("--context={context}"))
        .arg(at.plus("src"))
        .arg(at.plus("dst"))
        .succeeds();

    assert!(!at.file_exists("src"));
    let dst_context = get_getfattr_output(&at.plus_as_string("dst"));
    assert_eq!(
        dst_context, context,
        "mv --context didn't apply the requested context (source was {src_context})"
    );
}

#[test]
fn test_mv_error_usage_display_missing_arg() {
    new_ucmd!()
        .arg("--target-directory=.")
        .fails()
        .code_is(1)
        .stderr_contains("error: the following required arguments were not provided:")
        .stderr_contains("<files>...")
        .stderr_contains("Usage: mv [OPTION]... [-T] SOURCE DEST")
        .stderr_contains("For more information, try '--help'.");
}

#[test]
fn test_mv_error_usage_display_too_few() {
    new_ucmd!()
        .arg("file1")
        .fails()
        .code_is(1)
        .stderr_contains("requires at least 2 values, but only 1 was provided")
        .stderr_contains("Usage: mv [OPTION]... [-T] SOURCE DEST")
        .stderr_contains("For more information, try '--help'.");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_verbose_directory_recursive() {
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("mv-dir");
    at.mkdir("mv-dir/a");
    at.mkdir("mv-dir/a/b");
    at.mkdir("mv-dir/a/b/c");
    at.mkdir("mv-dir/d");
    at.mkdir("mv-dir/d/e");
    at.mkdir("mv-dir/d/e/f");
    at.touch("mv-dir/a/b/c/file1");
    at.touch("mv-dir/d/e/f/file2");

    // Force cross-filesystem move using /dev/shm (tmpfs)
    let target_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target_path = target_dir.path().to_str().unwrap();

    let result = scene
        .ucmd()
        .arg("--verbose")
        .arg("mv-dir")
        .arg(target_path)
        .succeeds();

    // Check that the directory structure was moved
    assert!(!at.dir_exists("mv-dir"));
    assert!(target_dir.path().join("mv-dir").exists());
    assert!(target_dir.path().join("mv-dir/a").exists());
    assert!(target_dir.path().join("mv-dir/a/b").exists());
    assert!(target_dir.path().join("mv-dir/a/b/c").exists());
    assert!(target_dir.path().join("mv-dir/d").exists());
    assert!(target_dir.path().join("mv-dir/d/e").exists());
    assert!(target_dir.path().join("mv-dir/d/e/f").exists());
    assert!(target_dir.path().join("mv-dir/a/b/c/file1").exists());
    assert!(target_dir.path().join("mv-dir/d/e/f/file2").exists());

    let stdout = result.stdout_str();

    // With cross-filesystem move, we MUST see recursive verbose output
    assert!(stdout.contains("'mv-dir/a' -> "));
    assert!(stdout.contains("'mv-dir/a/b' -> "));
    assert!(stdout.contains("'mv-dir/a/b/c' -> "));
    assert!(stdout.contains("'mv-dir/a/b/c/file1' -> "));
    assert!(stdout.contains("'mv-dir/d' -> "));
    assert!(stdout.contains("'mv-dir/d/e' -> "));
    assert!(stdout.contains("'mv-dir/d/e/f' -> "));
    assert!(stdout.contains("'mv-dir/d/e/f/file2' -> "));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[cfg(unix)]
#[test]
fn test_mv_prompt_unwriteable_file_when_using_tty() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("source");
    at.touch("target");
    at.set_mode("target", 0o000);

    ucmd.arg("source")
        .arg("target")
        .terminal_sim_stdio(TerminalSimulation {
            stdin: true,
            ..Default::default()
        })
        .pipe_in("n\n")
        .succeeds()
        .stderr_contains("replace 'target', overriding mode 0000");

    assert!(at.file_exists("source"));
}

#[cfg(unix)]
#[test]
fn test_mv_force_no_prompt_unwriteable_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("source_f");
    at.touch("target_f");
    at.set_mode("target_f", 0o000);

    ucmd.arg("-f")
        .arg("source_f")
        .arg("target_f")
        .terminal_sim_stdio(TerminalSimulation {
            stdin: true,
            ..Default::default()
        })
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists("source_f"));
    assert!(at.file_exists("target_f"));
}

#[cfg(unix)]
#[test]
fn test_mv_no_prompt_unwriteable_file_with_no_tty() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("source_notty");
    at.touch("target_notty");
    at.set_mode("target_notty", 0o000);

    ucmd.arg("source_notty")
        .arg("target_notty")
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists("source_notty"));
    assert!(at.file_exists("target_notty"));
}

/// Moving a file with xattrs onto a file system without xattr support warns
/// once for the file, however many attributes it has, and still succeeds, as
/// GNU 9.12 does. A file without xattrs, or with only a POSIX ACL, moves
/// without a word. Mounting ramfs needs root, so this skips without sudo.
#[uutests::wasi_ignore(AclXattrPreservationFails)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_xattr_enotsup_warns_once() {
    // spell-checker:ignore noxattr ramfs
    use rustc_hash::FxHashMap;
    use std::ffi::OsString;
    use uucore::fsxattr::apply_xattrs;
    use uutests::util::path;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let set_xattrs = |name: &str, attrs: &[(&str, &[u8])]| {
        at.write(name, "content");
        let attrs: FxHashMap<OsString, Vec<u8>> = attrs
            .iter()
            .map(|(attr, value)| (OsString::from(attr), value.to_vec()))
            .collect();
        apply_xattrs(at.plus(name), attrs)
    };
    if set_xattrs("one_attr", &[("user.test", b"v")]).is_err() {
        println!("test skipped: the test directory does not accept xattrs");
        return;
    }
    at.write("acl_only", "content");
    match std::process::Command::new("setfacl")
        .args(["-m", "u:0:r"])
        .arg(at.plus("acl_only"))
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(_) => {
            println!("test skipped: setfacl failed");
            return;
        }
        Err(e) => {
            println!("test skipped: setfacl failed with {e}");
            return;
        }
    }
    let three: &[(&str, &[u8])] = &[("user.one", b"1"), ("user.two", b"2"), ("user.three", b"3")];
    set_xattrs("three_attrs", three).unwrap();
    set_xattrs("same_fs", &[("user.test", b"v")]).unwrap();
    at.write("no_attrs", "content");

    at.mkdir("noxattr");
    // sudo may not even be installed, as in the cross containers.
    let mounted = std::process::Command::new("sudo")
        .current_dir(at.as_string())
        .env("PATH", path())
        .args(["-E", "--non-interactive", "mount", "-t", "ramfs"])
        .args(["-o", "mode=0777", "ramfs", "noxattr"])
        .status()
        .is_ok_and(|status| status.success());
    if !mounted {
        println!("test skipped: mounting ramfs requires root");
        return;
    }

    let move_onto_ramfs = |name: &str| {
        let dest = format!("noxattr/{name}");
        let result = scene.ucmd().arg(name).arg(&dest).run();
        let moved = !at.file_exists(name) && at.file_exists(&dest);
        (name.to_owned(), result, moved)
    };
    let warned = [move_onto_ramfs("one_attr"), move_onto_ramfs("three_attrs")];
    let silent = [move_onto_ramfs("no_attrs"), move_onto_ramfs("acl_only")];

    // Unmount before the asserts so a failure does not leave it mounted.
    scene
        .cmd("sudo")
        .env("PATH", path())
        .args(&["-E", "--non-interactive", "umount", "noxattr"])
        .succeeds();

    for (name, result, moved) in warned {
        assert!(moved, "{name} was not moved");
        result.success().stderr_is(format!(
            "mv: setting attributes for 'noxattr/{name}': Operation not supported\n"
        ));
    }
    for (name, result, moved) in silent {
        assert!(moved, "{name} was not moved");
        result.success().no_stderr();
    }

    scene
        .ucmd()
        .arg("same_fs")
        .arg("same_fs_moved")
        .succeeds()
        .no_stderr();
}

/// Cross-device mv of a directory must preserve the directory's own xattrs.
/// The fd-based xattr path has to open the destination read-only: a directory
/// cannot be opened for writing, so a write-mode open would silently drop them.
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_dir_xattr_preserved() {
    use std::process::Command;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("src_dir");
    at.write("src_dir/file.txt", "content");

    if !Command::new("setfattr")
        .args([
            "-n",
            "user.dirattr",
            "-v",
            "dirvalue",
            &at.plus_as_string("src_dir"),
        ])
        .status()
        .is_ok_and(|s| s.success())
    {
        println!("test skipped: setfattr failed");
        return;
    }

    let other_fs_tempdir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let dst_path = other_fs_tempdir.path().join("dst_dir");

    scene
        .ucmd()
        .arg(at.plus("src_dir"))
        .arg(dst_path.to_str().unwrap())
        .succeeds()
        .no_stderr();

    let out = Command::new("getfattr")
        .args([
            "-n",
            "user.dirattr",
            "--only-values",
            dst_path.to_str().unwrap(),
        ])
        .output()
        .expect("failed to run getfattr on the moved directory");
    assert!(
        out.status.success(),
        "directory xattr was not preserved across devices: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"dirvalue");
}

/// An xattr the destination refuses must not stop the other xattrs from being
/// copied in a cross-device move. Each refused one is reported, but the move
/// still succeeds. tmpfs takes large values while ext4 caps a value at one
/// block, so the large attributes fail there and the small ones must survive.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_xattr_failure_keeps_the_rest() {
    use rustc_hash::FxHashMap;
    use std::ffi::{OsStr, OsString};
    use tempfile::TempDir;
    use uucore::fsxattr::{apply_xattrs, retrieve_xattrs};

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let too_big = vec![b'x'; 128 * 1024];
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
    std::fs::write(&file, "content").unwrap();
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("file"), "content").unwrap();
    if apply_xattrs(&file, attrs.clone()).is_err() {
        println!("test skipped: /dev/shm does not accept user xattrs");
        return;
    }
    apply_xattrs(dir.join("file"), attrs.clone()).unwrap();

    // A single file, then a file copied as part of a directory.
    for (src, dest, moved) in [(&file, "file", "file"), (&dir, "dir", "dir/file")] {
        scene
            .ucmd()
            .arg(src)
            .arg(dest)
            .succeeds()
            .stderr_contains("mv: setting attribute 'user.b_too_big': ")
            .stderr_contains("mv: setting attribute 'user.d_too_big': ");

        assert!(!src.exists());
        let copied = retrieve_xattrs(at.plus(moved)).unwrap();
        for name in ["user.a_kept", "user.c_kept", "user.e_kept"] {
            let name = OsStr::new(name);
            assert_eq!(copied.get(name), attrs.get(name), "{name:?} on {moved}");
        }
    }
}

/// Cross-device mv of a symlink onto an existing file must replace the
/// destination atomically, matching GNU.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_symlink_onto_existing() {
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    symlink("/etc/passwd", at.plus("src_link")).expect("Failed to create source symlink");

    let other_fs_tempdir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let dst_path = other_fs_tempdir.path().join("dst_exists");
    fs::write(&dst_path, "placeholder").expect("Failed to write placeholder dst");

    scene
        .ucmd()
        .arg(at.plus("src_link"))
        .arg(dst_path.to_str().unwrap())
        .succeeds()
        .no_stderr();

    assert!(
        dst_path.is_symlink(),
        "dst_exists should now be a symlink after the cross-device move"
    );
    assert_eq!(
        fs::read_link(&dst_path).expect("read_link failed"),
        Path::new("/etc/passwd"),
    );
    assert!(
        !at.symlink_exists("src_link"),
        "source symlink should be gone"
    );
}

/// Cross-device mv of a symlink onto an existing directory (`-T`) must
/// fail without destroying the directory or its contents.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_symlink_onto_existing_dir() {
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    symlink("/etc/passwd", at.plus("src_link")).expect("Failed to create source symlink");

    let other_fs_tempdir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let dst_dir = other_fs_tempdir.path().join("dst_dir");
    fs::create_dir(&dst_dir).expect("Failed to create destination directory");
    fs::write(dst_dir.join("guard"), "preserved").expect("Failed to write guard file");

    scene
        .ucmd()
        .arg("-T")
        .arg(at.plus("src_link"))
        .arg(dst_dir.to_str().unwrap())
        .fails();

    assert!(
        dst_dir.is_dir(),
        "destination directory must still exist after failed mv"
    );
    assert!(
        dst_dir.join("guard").is_file(),
        "destination directory contents must be untouched"
    );
    assert!(
        at.symlink_exists("src_link"),
        "source symlink must not be removed when mv fails"
    );
}

/// Test that symlinks inside directories are preserved during cross-device moves
/// (not expanded into full copies of their targets)
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_symlink_preserved() {
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a directory with a symlink to /etc inside
    at.mkdir("src_dir");
    at.write("src_dir/local.txt", "local content");
    symlink("/etc", at.plus("src_dir/etc_link")).expect("Failed to create symlink");

    assert!(at.is_symlink("src_dir/etc_link"));

    // Force cross-filesystem move using /dev/shm (tmpfs)
    let target_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target_path = target_dir.path().join("dst_dir");

    scene
        .ucmd()
        .arg("src_dir")
        .arg(target_path.to_str().unwrap())
        .succeeds()
        .no_stderr();

    assert!(!at.dir_exists("src_dir"));

    // Verify the symlink was preserved (not expanded)
    let moved_symlink = target_path.join("etc_link");
    assert!(
        moved_symlink.is_symlink(),
        "etc_link should still be a symlink after cross-device move"
    );
    assert_eq!(
        fs::read_link(&moved_symlink).expect("Failed to read symlink"),
        Path::new("/etc"),
        "symlink should still point to /etc"
    );

    assert!(target_path.join("local.txt").exists());
}

/// Test that broken/dangling symlinks are preserved during cross-device moves
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_broken_symlink_preserved() {
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a directory with a broken symlink inside
    at.mkdir("src_dir");
    symlink("/nonexistent/path", at.plus("src_dir/broken_link"))
        .expect("Failed to create broken symlink");

    assert!(at.is_symlink("src_dir/broken_link"));
    assert!(!at.file_exists("src_dir/broken_link"));

    // Force cross-filesystem move using /dev/shm (tmpfs)
    let target_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target_path = target_dir.path().join("dst_dir");

    scene
        .ucmd()
        .arg("src_dir")
        .arg(target_path.to_str().unwrap())
        .succeeds()
        .no_stderr();

    assert!(!at.dir_exists("src_dir"));

    let moved_symlink = target_path.join("broken_link");
    assert!(
        moved_symlink.is_symlink(),
        "broken_link should still be a symlink after cross-device move"
    );
    assert_eq!(
        fs::read_link(&moved_symlink).expect("Failed to read broken symlink"),
        Path::new("/nonexistent/path"),
        "broken symlink should still point to its original (nonexistent) target"
    );
}

/// Test that symlinks to regular files are preserved during cross-device moves
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_file_symlink_preserved() {
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a directory with a file and a symlink to it
    at.mkdir("src_dir");
    at.write("src_dir/target.txt", "target content");
    symlink(at.plus("src_dir/target.txt"), at.plus("src_dir/file_link"))
        .expect("Failed to create file symlink");

    assert!(at.is_symlink("src_dir/file_link"));

    // Force cross-filesystem move using /dev/shm (tmpfs)
    let target_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target_path = target_dir.path().join("dst_dir");

    scene
        .ucmd()
        .arg("src_dir")
        .arg(target_path.to_str().unwrap())
        .succeeds()
        .no_stderr();

    assert!(!at.dir_exists("src_dir"));

    // Verify the symlink was preserved (not expanded)
    let moved_symlink = target_path.join("file_link");
    assert!(
        moved_symlink.is_symlink(),
        "file_link should still be a symlink after cross-device move"
    );

    // Verify the target file was also moved
    let moved_target = target_path.join("target.txt");
    assert!(moved_target.exists());
    assert_eq!(
        fs::read_to_string(&moved_target).expect("Failed to read target file"),
        "target content"
    );
}

/// Find a supplementary group that differs from `current`.
/// Non-root users can chgrp to any group they belong to.
#[cfg(target_os = "linux")]
fn find_other_group(current: u32) -> Option<u32> {
    rustix::process::getgroups().ok()?.iter().find_map(|group| {
        let gid = group.as_raw();
        (gid != current).then_some(gid)
    })
}

/// Test that group ownership is preserved during cross-device file moves.
/// Uses chgrp to a supplementary group (no root needed).
/// See <https://github.com/uutils/coreutils/issues/9714>
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_preserves_ownership() {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.write("owned_file", "owned content");
    let file_path = at.plus("owned_file");

    let original_meta = fs::metadata(&file_path).expect("Failed to get metadata");
    let Some(other_gid) = find_other_group(original_meta.gid()) else {
        println!("SKIPPED: no supplementary group available for chgrp");
        return;
    };

    // chgrp to a different group (non-root users can do this for their own groups)
    uucore::perms::wrap_chown(
        &file_path,
        &original_meta,
        None,
        Some(other_gid),
        false,
        uucore::perms::Verbosity::default(),
    )
    .expect("Failed to chgrp file");

    let meta = fs::metadata(&file_path).expect("Failed to get metadata");
    assert_eq!(meta.gid(), other_gid, "chgrp should have changed the gid");

    // Force cross-filesystem move using /dev/shm (tmpfs)
    let target_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target_file = target_dir.path().join("owned_file");

    scene
        .ucmd()
        .arg("owned_file")
        .arg(target_file.to_str().unwrap())
        .succeeds()
        .no_stderr();

    let moved_meta = fs::metadata(&target_file).expect("Failed to get metadata of moved file");
    assert_eq!(
        moved_meta.gid(),
        other_gid,
        "gid should be preserved after cross-device move (expected {other_gid}, got {})",
        moved_meta.gid()
    );
    assert_eq!(
        moved_meta.uid(),
        meta.uid(),
        "uid should be preserved after cross-device move"
    );
}

/// Test that group ownership is preserved for files inside directories during cross-device moves.
/// Uses chgrp to a supplementary group (no root needed).
/// See <https://github.com/uutils/coreutils/issues/9714>
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_mv_cross_device_preserves_ownership_recursive() {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use tempfile::TempDir;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("owned_dir");
    at.mkdir("owned_dir/sub");
    at.write("owned_dir/file1", "content1");
    at.write("owned_dir/sub/file2", "content2");

    let dir_meta = fs::metadata(at.plus("owned_dir")).expect("Failed to get metadata");
    let Some(other_gid) = find_other_group(dir_meta.gid()) else {
        println!("SKIPPED: no supplementary group available for chgrp");
        return;
    };

    // chgrp all entries to a different group
    for path in &[
        "owned_dir",
        "owned_dir/sub",
        "owned_dir/file1",
        "owned_dir/sub/file2",
    ] {
        let p = at.plus(path);
        let m = fs::metadata(&p).expect("Failed to get metadata");
        uucore::perms::wrap_chown(
            &p,
            &m,
            None,
            Some(other_gid),
            false,
            uucore::perms::Verbosity::default(),
        )
        .expect("Failed to chgrp");
    }

    // Force cross-filesystem move using /dev/shm (tmpfs)
    let target_dir =
        TempDir::new_in("/dev/shm/").expect("Unable to create temp directory in /dev/shm");
    let target_path = target_dir.path().join("owned_dir");

    scene
        .ucmd()
        .arg("owned_dir")
        .arg(target_path.to_str().unwrap())
        .succeeds()
        .no_stderr();

    // Check ownership of the directory itself
    let moved_dir_meta = fs::metadata(&target_path).expect("Failed to get dir metadata");
    assert_eq!(
        moved_dir_meta.gid(),
        other_gid,
        "directory gid should be preserved after cross-device move"
    );

    // Check ownership of a file inside the directory
    let file1_meta = fs::metadata(target_path.join("file1")).expect("Failed to get file1 metadata");
    assert_eq!(
        file1_meta.gid(),
        other_gid,
        "file gid should be preserved after cross-device move"
    );

    // Check ownership of a file in a subdirectory
    let file2_meta =
        fs::metadata(target_path.join("sub/file2")).expect("Failed to get file2 metadata");
    assert_eq!(
        file2_meta.gid(),
        other_gid,
        "nested file gid should be preserved after cross-device move"
    );
}

#[test]
fn test_mv_backup_existing_mode_protects_source() {
    // `--backup=existing` falls back to a simple backup when no numbered
    // backup is present, so it can destroy the source just as `simple` does.
    // GNU refuses in every mode but `numbered`.
    for mode in ["simple", "existing"] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("a");
        at.write("a~", "source content");

        ucmd.arg(format!("--backup={mode}"))
            .arg("a~")
            .arg("a")
            .fails()
            .stderr_contains("might destroy source");

        assert_eq!(at.read("a~"), "source content");
    }
}

#[test]
fn test_mv_backup_existing_mode_protects_source_even_with_numbered_present() {
    // GNU's check always uses the simple suffix once the mode is not
    // `numbered`, so an existing `a.~1~` does not make this safe.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.write("a~", "source content");
    at.write("a.~1~", "old numbered backup");

    ucmd.arg("--backup=existing")
        .arg("a~")
        .arg("a")
        .fails()
        .stderr_contains("might destroy source");

    assert_eq!(at.read("a~"), "source content");
}

#[test]
fn test_mv_backup_numbered_allows_source_named_like_backup() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("a");
    at.write("a~", "source content");

    ucmd.arg("--backup=numbered").arg("a~").arg("a").succeeds();
    assert_eq!(at.read("a"), "source content");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[cfg(not(wasi_runner))]
fn test_mv_exchange_file_and_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("leaf", "payload");
    at.mkdir("branch");

    ucmd.arg("-T")
        .arg("--exchange")
        .arg("leaf")
        .arg("branch")
        .succeeds()
        .no_output();

    // After the swap the names trade places.
    assert!(at.dir_exists("leaf"));
    assert!(at.file_exists("branch"));
    assert_eq!(at.read("branch"), "payload");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_single_source_into_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("staging");
    at.write("staging/manifest", "staged");
    at.mkdir("release");
    at.write("release/manifest", "current");
    at.write("release/notes", "other");

    ucmd.args(&["--exchange", "staging/manifest", "release/"])
        .succeeds()
        .no_output();

    assert_eq!(at.read("staging/manifest"), "current");
    assert_eq!(at.read("release/manifest"), "staged");
    assert_eq!(at.read("release/notes"), "other");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_single_source_missing_directory_entry() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("manifest", "staged");
    at.mkdir("release");
    at.write("release/notes", "other");

    ucmd.args(&["--exchange", "manifest", "release"])
        .fails()
        .code_is(1)
        .stderr_contains("release/manifest");

    assert_eq!(at.read("manifest"), "staged");
    assert_eq!(at.read("release/notes"), "other");
    assert!(!at.plus("release/manifest").exists());
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[cfg(not(wasi_runner))]
fn test_mv_exchange_verbose() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("first", "1");
    at.write("second", "2");

    ucmd.arg("--exchange")
        .arg("-v")
        .arg("first")
        .arg("second")
        .succeeds()
        .stdout_contains("exchanged");

    assert_eq!(at.read("first"), "2");
    assert_eq!(at.read("second"), "1");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_interactive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.write("a", "source");
    at.write("b", "destination");

    scene
        .ucmd()
        .args(&["--exchange", "-i", "a", "b"])
        .pipe_in("n\n")
        .succeeds()
        .stderr_only("mv: overwrite 'b'? ");
    assert_eq!(at.read("a"), "source");
    assert_eq!(at.read("b"), "destination");

    scene
        .ucmd()
        .args(&["--exchange", "-i", "a", "b"])
        .pipe_in("y\n")
        .succeeds()
        .stderr_only("mv: overwrite 'b'? ");
    assert_eq!(at.read("a"), "destination");
    assert_eq!(at.read("b"), "source");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[rstest]
#[case("-n")]
#[case("--update=none")]
fn test_mv_exchange_no_replace(#[case] flag: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "source");
    at.write("b", "destination");

    ucmd.args(&["--exchange", flag, "a", "b"])
        .succeeds()
        .no_output();
    assert_eq!(at.read("a"), "source");
    assert_eq!(at.read("b"), "destination");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[rstest]
#[case(0, true)]
#[case(120, false)]
#[case(60, false)]
fn test_mv_exchange_update(#[case] destination_seconds: u64, #[case] exchange: bool) {
    use std::time::{Duration, UNIX_EPOCH};

    let (at, mut ucmd) = at_and_ucmd!();
    for (path, contents, seconds) in [
        ("a", "source", 60),
        ("b", "destination", destination_seconds),
    ] {
        let mut file = at.make_file(path);
        file.write_all(contents.as_bytes()).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    ucmd.args(&["--exchange", "--update", "a", "b"])
        .succeeds()
        .no_output();
    let (a, b) = if exchange {
        ("destination", "source")
    } else {
        ("source", "destination")
    };
    assert_eq!(at.read("a"), a);
    assert_eq!(at.read("b"), b);
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[rstest]
#[case(&["-b"])]
#[case(&["--backup=none"])]
#[case(&["-S", ".bak"])]
fn test_mv_exchange_rejects_backup(#[case] flags: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "source");
    at.write("b", "destination");

    ucmd.arg("--exchange")
        .args(flags)
        .args(&["a", "b"])
        .fails_with_code(1)
        .usage_error("cannot combine --backup with --exchange, -n, or --update=none-fail");
    assert_eq!(at.read("a"), "source");
    assert_eq!(at.read("b"), "destination");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[rstest]
#[case(&["a"])]
#[case(&["a", "b"])]
fn test_mv_exchange_explicit_target_directory(#[case] sources: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    for name in ["a", "b"] {
        at.write(name, "source");
        at.write(format!("dir/{name}"), "destination");
    }

    ucmd.args(&["--exchange", "-t", "dir"])
        .args(sources)
        .succeeds()
        .no_output();
    for name in ["a", "b"] {
        let expected = if sources.contains(&name) {
            ("destination", "source")
        } else {
            ("source", "destination")
        };
        assert_eq!(at.read(name), expected.0);
        assert_eq!(at.read(format!("dir/{name}")), expected.1);
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_explicit_target_directory_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    for name in ["a", "b"] {
        at.write(name, "source");
        at.write(format!("dir/{name}"), "destination");
    }

    ucmd.args(&["--exchange", "-i", "-t", "dir", "a", "b"])
        .pipe_in("n\ny\n")
        .succeeds()
        .stderr_only("mv: overwrite 'dir/a'? mv: overwrite 'dir/b'? ");
    assert_eq!(at.read("a"), "source");
    assert_eq!(at.read("dir/a"), "destination");
    assert_eq!(at.read("b"), "destination");
    assert_eq!(at.read("dir/b"), "source");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_no_target_directory_rejects_extra_operand() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "source");
    at.write("b", "destination");
    at.mkdir("dir");
    at.write("dir/a", "third");
    at.write("dir/b", "fourth");

    ucmd.args(&["--exchange", "-T", "a", "b", "dir"])
        .fails_with_code(1)
        .usage_error("extra operand 'dir'");
    assert_eq!(at.read("a"), "source");
    assert_eq!(at.read("b"), "destination");
    assert_eq!(at.read("dir/a"), "third");
    assert_eq!(at.read("dir/b"), "fourth");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[cfg(not(wasi_runner))]
fn test_mv_exchange_wrong_operand_count() {
    let scene = TestScenario::new(util_name!());
    scene.fixtures.write("only", "x");

    // A single operand is rejected (clap itself requires at least 2 <files> values).
    scene
        .ucmd()
        .arg("--exchange")
        .arg("only")
        .fails()
        .code_is(1)
        .stderr_contains("requires at least 2 values");

    // Three or more operands are rejected when the last one isn't a directory.
    scene.fixtures.write("two", "y");
    scene.fixtures.write("three", "z");
    scene
        .ucmd()
        .arg("--exchange")
        .arg("only")
        .arg("two")
        .arg("three")
        .fails()
        .code_is(1)
        .stderr_contains("target directory")
        .stderr_contains("Not a directory");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[cfg(not(wasi_runner))]
fn test_mv_exchange_multiple_operands_into_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("a", "src-a");
    at.write("b", "src-b");
    at.write("c", "src-c");
    at.mkdir("myfolder");
    at.write("myfolder/a", "dst-a");
    at.write("myfolder/b", "dst-b");
    at.write("myfolder/c", "dst-c");

    ucmd.arg("--exchange")
        .arg("-v")
        .arg("a")
        .arg("b")
        .arg("c")
        .arg("myfolder/")
        .succeeds()
        .stdout_contains("exchanged 'a' <-> 'myfolder/a'")
        .stdout_contains("exchanged 'b' <-> 'myfolder/b'")
        .stdout_contains("exchanged 'c' <-> 'myfolder/c'");

    assert_eq!(at.read("a"), "dst-a");
    assert_eq!(at.read("b"), "dst-b");
    assert_eq!(at.read("c"), "dst-c");
    assert_eq!(at.read("myfolder/a"), "src-a");
    assert_eq!(at.read("myfolder/b"), "src-b");
    assert_eq!(at.read("myfolder/c"), "src-c");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[cfg(not(wasi_runner))]
fn test_mv_exchange_same_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("only", "data");

    ucmd.arg("--exchange")
        .arg("only")
        .arg("only")
        .fails()
        .code_is(1)
        .stderr_contains("are the same file");

    assert_eq!(at.read("only"), "data");
}

#[cfg(any(not(any(target_os = "linux", target_os = "android")), wasi_runner))]
#[test]
fn test_mv_exchange_not_supported() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("left", "L");
    at.write("right", "R");

    ucmd.arg("--exchange")
        .arg("left")
        .arg("right")
        .fails()
        .code_is(1)
        .stderr_contains("not supported");

    assert_eq!(at.read("left"), "L");
    assert_eq!(at.read("right"), "R");
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
#[cfg(not(wasi_runner))]
fn test_mv_exchange_missing_target() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("present", "data");

    // `--exchange` swaps the two paths, so neither is moved onto the other.
    ucmd.arg("--exchange")
        .arg("present")
        .arg("absent")
        .fails()
        .code_is(1)
        .stderr_is("mv: cannot exchange 'present' and 'absent': No such file or directory\n");

    assert_eq!(at.read("present"), "data");
    assert!(!at.plus("absent").exists());
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_missing_source_reports_stat() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("d2");

    ucmd.args(&["--exchange", "d", "d2"])
        .fails()
        .code_is(1)
        .stderr_is("mv: cannot stat 'd': No such file or directory\n");

    assert!(at.file_exists("d2"));
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_mv_exchange_both_missing_reports_stat() {
    // The source is stat'd first, so it is the one named even when neither
    // path exists.
    new_ucmd!()
        .args(&["--exchange", "x", "y"])
        .fails()
        .code_is(1)
        .stderr_is("mv: cannot stat 'x': No such file or directory\n");
}

/// `link/` is the directory behind the symlink.
#[rstest]
#[case::directory(&["link/", "."], "./link")]
#[case::no_target_directory(&["-T", "link/", "link"], "link")]
#[case::dot(&["-T", "link/.", "link"], "link")]
#[cfg(all(unix, not(wasi_runner)))]
fn test_mv_symlink_with_slash_onto_itself(#[case] args: &[&str], #[case] target: &str) {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.relative_symlink_dir("dir", "link");
    let source = args[args.len() - 2];
    let error =
        format!("mv: cannot overwrite non-directory '{target}' with directory '{source}'\n");
    let prompt = format!("mv: overwrite '{target}'? ");

    scene
        .ucmd()
        .args(args)
        .fails_with_code(1)
        .stderr_only(&error);
    scene
        .ucmd()
        .arg("-i")
        .args(args)
        .pipe_in("n\n")
        .succeeds()
        .stderr_only(&prompt);
    scene
        .ucmd()
        .arg("-i")
        .args(args)
        .pipe_in("y\n")
        .fails_with_code(1)
        .stderr_only(prompt + &error);
    assert_eq!(at.resolve_link("link"), "dir");
    assert!(at.dir_exists("dir"));
}

#[uutests::wasi_ignore(SymlinkHardlinkCaps)]
#[test]
#[cfg(unix)]
fn test_mv_backup_same_file_through_symlinked_folder() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.relative_symlink_dir("dir", "link");
    at.write("dir/file", "content");
    at.relative_symlink_file("missing", "dir/dangling");
    let same_file =
        |source: &str, target: &str| format!("mv: '{source}' and '{target}' are the same file\n");

    for name in ["file", "dangling"] {
        let (direct, linked) = (format!("dir/{name}"), format!("link/{name}"));
        // The folders are only the same if the symlink is followed, so -u compares the times.
        scene
            .ucmd()
            .args(&["-u", "-b", &linked, "dir"])
            .succeeds()
            .no_output();
        scene
            .ucmd()
            .args(&["-i", "-b", "-T", &linked, &direct])
            .pipe_in("n\n")
            .succeeds()
            .stderr_contains("overwrite 'dir/");
        // It's followed as the target folder.
        scene
            .ucmd()
            .args(&["-u", "-b", &direct, "link"])
            .fails_with_code(1)
            .stderr_only(same_file(&direct, &linked));
        scene
            .ucmd()
            .args(&["-b", &direct, &direct])
            .fails_with_code(1)
            .stderr_only(same_file(&direct, &direct));
        assert!(at.symlink_exists("dir/dangling") && !at.symlink_exists("dir/dangling~"));
        assert_eq!(at.read("dir/file"), "content");
        assert!(!at.file_exists("dir/file~"));
    }
}
