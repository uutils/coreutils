// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore nusr

use uutests::new_ucmd;
use uutests::path_concat;
use uutests::util::{TestScenario, get_root_path};
use uutests::{at_and_ucmd, util_name};

#[cfg(windows)]
use regex::Regex;
use rstest::rstest;
use std::path::{MAIN_SEPARATOR, Path};

static GIBBERISH: &str = "supercalifragilisticexpialidocious";

// The ENOTDIR message differs between platforms: Unix uses strerror(ENOTDIR)
// while Windows reports it as an invalid directory name.
#[cfg(not(windows))]
static NOT_A_DIRECTORY: &str = "Not a directory";
#[cfg(windows)]
static NOT_A_DIRECTORY: &str = "The directory name is invalid.";

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_current_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let expect = at.root_dir_resolved() + "\n";
    ucmd.arg(".").succeeds().stdout_is(expect);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_long_redirection_to_current_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    // Create a 256-character path to current directory
    let dir = path_concat!(".", ..128);
    let expect = at.root_dir_resolved() + "\n";
    ucmd.arg(dir).succeeds().stdout_is(expect);
}

#[test]
fn test_realpath_long_redirection_to_root() {
    // Create a 255-character path to root
    let dir = path_concat!("..", ..85);
    let expect = get_root_path().to_owned() + "\n";
    new_ucmd!().arg(dir).succeeds().stdout_is(expect);
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
fn test_realpath_file_and_links() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("foo");
    at.symlink_file("foo", "bar");

    scene.ucmd().arg("foo").succeeds().stdout_contains("foo\n");
    scene.ucmd().arg("bar").succeeds().stdout_contains("foo\n");
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
fn test_realpath_file_and_links_zero() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("foo");
    at.symlink_file("foo", "bar");

    scene
        .ucmd()
        .arg("foo")
        .arg("-z")
        .succeeds()
        .stdout_contains("foo\u{0}");

    scene
        .ucmd()
        .arg("bar")
        .arg("-z")
        .succeeds()
        .stdout_contains("foo\u{0}");
}

#[test]
fn test_realpath_file_and_links_strip() {
    let strip_args = ["-s", "--strip", "--no-symlinks"];
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("foo");
    at.symlink_file("foo", "bar");

    for strip_arg in strip_args {
        scene
            .ucmd()
            .arg("foo")
            .arg(strip_arg)
            .succeeds()
            .stdout_contains("foo\n");

        scene
            .ucmd()
            .arg("bar")
            .arg(strip_arg)
            .succeeds()
            .stdout_contains("bar\n");
    }
}

#[test]
fn test_realpath_file_and_links_strip_zero() {
    let strip_args = ["-s", "--strip", "--no-symlinks"];
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("foo");
    at.symlink_file("foo", "bar");

    for strip_arg in strip_args {
        scene
            .ucmd()
            .arg("foo")
            .arg(strip_arg)
            .arg("-z")
            .succeeds()
            .stdout_contains("foo\u{0}");

        scene
            .ucmd()
            .arg("bar")
            .arg(strip_arg)
            .arg("-z")
            .succeeds()
            .stdout_contains("bar\u{0}");
    }
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
fn test_realpath_physical_mode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir1");
    at.mkdir_all("dir2/bar");
    at.symlink_dir("dir2/bar", "dir1/foo");

    scene
        .ucmd()
        .arg("dir1/foo/..")
        .succeeds()
        .stdout_contains("dir2\n");
}

#[test]
fn test_realpath_logical_mode() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("dir1");
    at.mkdir("dir2");
    at.symlink_dir("dir2", "dir1/foo");

    scene
        .ucmd()
        .arg("-L")
        .arg("dir1/foo/..")
        .succeeds()
        .stdout_contains("dir1\n");
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[rstest]
#[case::strip_then_logical(&["-s", "-L"], "foo\n")]
#[case::no_symlinks_then_logical(&["--no-symlinks", "--logical"], "foo\n")]
#[case::logical_then_strip(&["-L", "-s"], "bar\n")]
fn test_realpath_last_of_strip_and_logical_wins(#[case] args: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("foo");
    at.symlink_file("foo", "bar");

    ucmd.args(args)
        .arg("bar")
        .succeeds()
        .stdout_contains(expected);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_dangling() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("nonexistent-file", "link");
    let output = ucmd.arg("link").succeeds().stdout_move_str();
    let printed = Path::new(output.trim_end_matches('\n'));
    assert_eq!(printed.file_name().unwrap(), "nonexistent-file");
    // Canonicalize the printed parent dir before comparing, since on Windows
    // CI the temp dir may be reported using its short (8.3) alias, which is
    // not guaranteed to match the long-form path from `root_dir_resolved()`.
    let printed_dir = printed.parent().unwrap().canonicalize().unwrap();
    let expect_dir = Path::new(&at.root_dir_resolved()).canonicalize().unwrap();
    assert_eq!(printed_dir, expect_dir);
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
fn test_realpath_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.symlink_file("2", "1");
    at.symlink_file("3", "2");
    at.symlink_file("1", "3");
    ucmd.arg("1")
        .fails()
        .stderr_contains("Too many levels of symbolic links");
}

#[test]
fn test_realpath_growing_loop() {
    // `foo -> foo/bar` never repeats the same remaining path, so it must be
    // stopped by the limit on followed symlinks rather than loop forever.
    let scene = TestScenario::new(util_name!());
    scene.fixtures.relative_symlink_file("foo/bar", "foo");
    for args in [&[][..], &["-e"], &["-m"], &["-L"], &["-P"]] {
        scene
            .ucmd()
            .args(args)
            .arg("foo")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("Too many levels of symbolic links");
    }
}

#[test]
fn test_realpath_strip_symlink_loop() {
    // -s does not follow the link, but a link that cannot be followed at all
    // is still not a path that can be printed.
    let scene = TestScenario::new(util_name!());
    scene.fixtures.relative_symlink_file("loop/a", "loop");
    for args in [&["-s"][..], &["--strip"], &["--no-symlinks"]] {
        scene
            .ucmd()
            .args(args)
            .arg("loop")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("Too many levels of symbolic links");
    }

    // -m asks for no check at all, so the path is printed as it stands.
    scene
        .ucmd()
        .args(&["-ms", "loop"])
        .succeeds()
        .stdout_is(path_concat!(scene.fixtures.root_dir_resolved(), "loop") + "\n");
}

#[test]
fn test_realpath_strip_dangling_symlink_is_not_a_loop() {
    // Only a loop is rejected: a link to a name that does not exist is fine.
    let scene = TestScenario::new(util_name!());
    scene.fixtures.relative_symlink_file("nowhere", "dangling");
    scene
        .ucmd()
        .args(&["-s", "dangling"])
        .succeeds()
        .stdout_is(path_concat!(scene.fixtures.root_dir_resolved(), "dangling") + "\n");
}

#[test]
#[cfg(unix)]
fn test_realpath_strip_existing_requires_the_path_to_exist() {
    // -s resolves nothing, so -e has to do the existence check itself.
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;
    at.relative_symlink_file("loop", "loop");
    at.relative_symlink_file("nowhere", "dangling");
    at.touch("target");
    at.relative_symlink_file("target", "link");

    for (path, error) in [
        ("missing", "No such file or directory"),
        ("dangling", "No such file or directory"),
        ("missing/child", "No such file or directory"),
        ("loop", "Too many levels of symbolic links"),
    ] {
        ts.ucmd()
            .args(&["-e", "-s", path])
            .fails_with_code(1)
            .stderr_is(format!("realpath: {path}: {error}\n"));
    }

    for path in ["target", "link"] {
        ts.ucmd().args(&["-e", "-s", path]).succeeds();
    }
}

#[test]
fn test_realpath_symlink_follow_limit() {
    // Like the kernel, give up after following 40 symlinks.
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("target");
    at.relative_symlink_file("target", "link1");
    for i in 2..=41 {
        at.relative_symlink_file(format!("link{}", i - 1), format!("link{i}"));
    }
    let expect = path_concat!(at.root_dir_resolved(), "target") + "\n";
    scene.ucmd().arg("link40").succeeds().stdout_only(expect);
    scene
        .ucmd()
        .arg("link41")
        .fails_with_code(1)
        .stderr_contains("Too many levels of symbolic links");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_default_allows_final_non_existent() {
    let p = Path::new("").join(GIBBERISH);
    let (at, mut ucmd) = at_and_ucmd!();
    let expect = path_concat!(at.root_dir_resolved(), p.to_str().unwrap()) + "\n";
    ucmd.arg(p.as_os_str()).succeeds().stdout_only(expect);
}

#[test]
fn test_realpath_default_forbids_non_final_non_existent() {
    let p = Path::new("").join(GIBBERISH).join(GIBBERISH);
    new_ucmd!().arg(p.to_str().unwrap()).fails();
}

#[rstest]
#[case("-s")]
#[case("--strip")]
#[case("--no-symlinks")]
fn test_realpath_strip_missing_parent(#[case] strip: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.relative_symlink_dir("nowhere", "dangling");

    ucmd.args(&[strip, "--relative-to=.", "missing/x", "dangling/x"])
        .succeeds()
        .stdout_only(format!(
            "missing{MAIN_SEPARATOR}x\ndangling{MAIN_SEPARATOR}x\n"
        ));
}

#[rstest]
#[case("file/x")]
#[case("file/x/y")]
fn test_realpath_strip_non_directory(#[case] path: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");

    let result = ucmd.args(&["-s", path]).fails_with_code(1);
    result.no_stdout();
    #[cfg(unix)]
    result.stderr_contains("Not a directory");
}

#[rstest]
#[case::logical(&["-L", "missing/x"])]
#[case::physical(&["-P", "missing/x"])]
#[case::before_dotdot(&["-s", "missing/dir/../x"])]
#[case::trailing_dot(&["-s", "missing/dir/.//"])]
#[case::relative_to(&["-s", "--relative-to=missing/dir/.", "."])]
fn test_realpath_requires_existing_directory(#[case] args: &[&str]) {
    new_ucmd!()
        .args(args)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("No such file or directory");
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_existing() {
    let (at, mut ucmd) = at_and_ucmd!();
    ucmd.arg("-e")
        .arg(".")
        .succeeds()
        .stdout_only(at.plus_as_string(format!("{}\n", at.root_dir_resolved())));
}

#[test]
fn test_realpath_existing_error() {
    new_ucmd!().arg("-e").arg(GIBBERISH).fails();
}

#[test]
fn test_realpath_existing_error_quiet() {
    new_ucmd!()
        .args(&["-q", "-e", GIBBERISH])
        .fails_with_code(1)
        .no_output();
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_missing() {
    let p = Path::new("").join(GIBBERISH).join(GIBBERISH);
    let (at, mut ucmd) = at_and_ucmd!();
    let expect = path_concat!(at.root_dir_resolved(), p.to_str().unwrap()) + "\n";
    ucmd.arg("-m")
        .arg(p.as_os_str())
        .succeeds()
        .stdout_only(expect);
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
fn test_realpath_when_symlink_is_absolute_and_enoent() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir2");
    at.touch("dir2/bar");

    at.mkdir("dir1");
    at.symlink_file("dir2/bar", "dir1/foo1");
    at.symlink_file("/dir2/bar", "dir1/foo2");
    at.relative_symlink_file("../dir2/baz", "dir1/foo3");

    #[cfg(unix)]
    ucmd.arg("dir1/foo1")
        .arg("dir1/foo2")
        .arg("dir1/foo3")
        .fails()
        .stdout_contains("/dir2/bar\n")
        .stdout_contains("/dir2/baz\n")
        .stderr_is("realpath: dir1/foo2: No such file or directory\n");

    #[cfg(windows)]
    ucmd.arg("dir1/foo1")
        .arg("dir1/foo2")
        .arg("dir1/foo3")
        .fails()
        .stdout_contains("\\dir2\\bar\n")
        .stdout_contains("\\dir2\\baz\n")
        .stderr_is("realpath: dir1/foo2: No such file or directory\n");
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
fn test_realpath_when_symlink_part_is_missing() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("dir2");
    at.touch("dir2/bar");

    at.mkdir("dir1");
    at.relative_symlink_file("../dir2/bar", "dir1/foo1");
    at.relative_symlink_file("dir2/bar", "dir1/foo2");
    at.relative_symlink_file("../dir2/baz", "dir1/foo3");
    at.symlink_file("dir3/bar", "dir1/foo4");

    let expect1 = format!("dir2{MAIN_SEPARATOR}bar");
    let expect2 = format!("dir2{MAIN_SEPARATOR}baz");

    ucmd.args(&["dir1/foo1", "dir1/foo2", "dir1/foo3", "dir1/foo4"])
        .fails()
        .stdout_contains(expect1 + "\n")
        .stdout_contains(expect2 + "\n")
        .stderr_contains("realpath: dir1/foo2: No such file or directory\n")
        .stderr_contains("realpath: dir1/foo4: No such file or directory\n");
}

#[test]
fn test_relative_existing_require_directories() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.touch("dir1/f");
    ucmd.args(&["-e", "--relative-base=.", "--relative-to=dir1/f", "."])
        .fails_with_code(1)
        .stderr_contains("directory");
}

#[test]
fn test_relative_existing_require_directories_2() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.touch("dir1/f");
    ucmd.args(&["-e", "--relative-base=.", "--relative-to=dir1", "."])
        .succeeds()
        .stdout_is("..\n");
}

#[rstest]
#[case::quiet("-q")]
#[case::strip("-s")]
#[case::zero("-z")]
#[case::logical("-L")]
#[case::physical("-P")]
#[case::canonicalize("-E")]
#[case::canonicalize_existing("-e")]
#[case::canonicalize_missing("-m")]
fn test_repeated_flag(#[case] flag: &str) {
    new_ucmd!().args(&[flag, flag, "."]).succeeds();
}

#[rstest]
#[case::relative_to(&["--relative-to=dir1", "--relative-to=dir2"])]
#[case::relative_base(&["--relative-to=dir2", "--relative-base=dir2", "--relative-base=."])]
fn test_repeated_relative_option_keeps_last(#[case] args: &[&str]) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir1");
    at.mkdir("dir2");
    at.touch("dir1/f");
    ucmd.args(args)
        .arg("dir1/f")
        .succeeds()
        .stdout_is(path_concat!("..", "dir1", "f") + "\n");
}

#[test]
fn test_relative_base_not_prefix_of_relative_to() {
    let result = new_ucmd!()
        .args(&[
            "-sm",
            "--relative-base=/usr/local",
            "--relative-to=/usr",
            "/usr",
            "/usr/local",
        ])
        .succeeds();

    #[cfg(windows)]
    result.stdout_matches(&Regex::new(r"^.*:\\usr\n.*:\\usr\\local\n$").unwrap());

    #[cfg(not(windows))]
    result.stdout_is("/usr\n/usr/local\n");
}

#[test]
fn test_relative_string_handling() {
    let result = new_ucmd!()
        .args(&["-m", "--relative-to=prefix", "prefixed/1"])
        .succeeds();
    #[cfg(not(windows))]
    result.stdout_is("../prefixed/1\n");
    #[cfg(windows)]
    result.stdout_is("..\\prefixed\\1\n");

    let result = new_ucmd!()
        .args(&["-m", "--relative-to=prefixed", "prefix/1"])
        .succeeds();
    #[cfg(not(windows))]
    result.stdout_is("../prefix/1\n");
    #[cfg(windows)]
    result.stdout_is("..\\prefix\\1\n");

    new_ucmd!()
        .args(&["-m", "--relative-to=prefixed", "prefixed/1"])
        .succeeds()
        .stdout_is("1\n");
}

#[test]
fn test_relative() {
    let result = new_ucmd!()
        .args(&[
            "-sm",
            "--relative-base=/usr",
            "--relative-to=/usr",
            "/tmp",
            "/usr",
        ])
        .succeeds();
    #[cfg(not(windows))]
    result.stdout_is("/tmp\n.\n");
    #[cfg(windows)]
    result.stdout_matches(&Regex::new(r"^.*:\\tmp\n\.\n$").unwrap());

    new_ucmd!()
        .args(&["-sm", "--relative-base=/", "--relative-to=/", "/", "/usr"])
        .succeeds()
        .stdout_is(".\nusr\n");

    let result = new_ucmd!()
        .args(&["-sm", "--relative-base=/usr", "/tmp", "/usr"])
        .succeeds();
    #[cfg(not(windows))]
    result.stdout_is("/tmp\n.\n");
    #[cfg(windows)]
    result.stdout_matches(&Regex::new(r"^.*:\\tmp\n\.\n$").unwrap());

    new_ucmd!()
        .args(&["-sm", "--relative-base=/", "/", "/usr"])
        .succeeds()
        .stdout_is(".\nusr\n");
}

#[test]
fn test_realpath_trailing_slash() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("file");
    at.mkdir("dir");
    at.relative_symlink_file("file", "link_file");
    at.relative_symlink_dir("dir", "link_dir");
    at.relative_symlink_dir("no_dir", "link_no_dir");
    scene
        .ucmd()
        .arg("link_file")
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}file\n"));
    scene.ucmd().arg("link_file/").fails_with_code(1);
    scene
        .ucmd()
        .arg("link_dir")
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene
        .ucmd()
        .arg("link_dir/")
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene
        .ucmd()
        .arg("link_no_dir")
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}no_dir\n"));
    scene
        .ucmd()
        .arg("link_no_dir/")
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}no_dir\n"));
    scene
        .ucmd()
        .args(&["-e", "link_file"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}file\n"));
    scene.ucmd().args(&["-e", "link_file/"]).fails_with_code(1);
    scene
        .ucmd()
        .args(&["-e", "link_dir"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene
        .ucmd()
        .args(&["-e", "link_dir/"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene.ucmd().args(&["-e", "link_no_dir"]).fails_with_code(1);
    scene
        .ucmd()
        .args(&["-e", "link_no_dir/"])
        .fails_with_code(1);
    scene
        .ucmd()
        .args(&["-m", "link_file"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}file\n"));
    scene
        .ucmd()
        .args(&["-m", "link_file/"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}file\n"));
    scene
        .ucmd()
        .args(&["-m", "link_dir"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene
        .ucmd()
        .args(&["-m", "link_dir/"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene
        .ucmd()
        .args(&["-m", "link_no_dir"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}no_dir\n"));
    scene
        .ucmd()
        .args(&["-m", "link_no_dir/"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}no_dir\n"));

    scene
        .ucmd()
        .arg("nonexistent/.")
        .fails()
        .stderr_contains("No such file or directory\n");

    scene
        .ucmd()
        .arg("nonexistent/./")
        .fails()
        .stderr_contains("No such file or directory\n");
}

#[test]
#[cfg(unix)]
fn test_realpath_trailing_slash_unreadable_directory() {
    // A trailing slash only asserts that the operand is a directory, which is
    // a stat-level check needing search permission on the parent, not read
    // permission on the directory itself.
    // https://github.com/uutils/coreutils/issues/13151
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("dir");
    at.set_mode("dir", 0o100);

    scene
        .ucmd()
        .arg("dir/")
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));
    scene
        .ucmd()
        .args(&["-e", "dir/"])
        .succeeds()
        .stdout_contains(format!("{MAIN_SEPARATOR}dir\n"));

    at.set_mode("dir", 0o700);
}

#[test]
fn test_realpath_empty() {
    new_ucmd!().fails_with_code(1);
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_realpath_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a test file with non-UTF-8 bytes in the name
    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);

    at.touch(non_utf8_name);
    let result = scene.ucmd().arg(non_utf8_name).succeeds();

    let output = result.stdout_str_lossy();
    assert!(output.contains("test_"));
    assert!(output.contains(".txt"));
}

#[test]
fn test_realpath_empty_string() {
    // Test that empty string arguments are rejected with exit code 1
    new_ucmd!().arg("").fails().code_is(1);

    // Test that empty --relative-base is rejected
    new_ucmd!()
        .arg("--relative-base=")
        .arg("--relative-to=.")
        .arg(".")
        .fails()
        .code_is(1);

    new_ucmd!()
        .arg("--relative-to=")
        .arg(".")
        .fails()
        .code_is(1);
}

#[test]
fn test_realpath_canonicalize_options() {
    // Test that default, -E, and --canonicalize all allow nonexistent final component
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("existing_dir");

    let test_cases = [
        vec![],                 // default behavior
        vec!["-E"],             // explicit -E flag
        vec!["--canonicalize"], // --canonicalize long form
    ];

    #[cfg(windows)]
    let expected_path = "existing_dir\\nonexistent";
    #[cfg(not(windows))]
    let expected_path = "existing_dir/nonexistent";

    for args in test_cases {
        let mut ucmd = scene.ucmd();
        for arg in args {
            ucmd.arg(arg);
        }
        ucmd.arg("existing_dir/nonexistent")
            .succeeds()
            .stdout_contains(expected_path);
    }
}

#[test]
fn test_realpath_canonicalize_vs_existing() {
    // Test difference between -E and -e, and option overrides
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("existing_dir");

    let test_cases = [
        (vec!["-E"], true),       // -E should succeed with nonexistent final component
        (vec!["-e"], false),      // -e should fail with nonexistent final component
        (vec!["-e", "-E"], true), // -E should override -e
    ];

    #[cfg(windows)]
    let expected_path = "existing_dir\\nonexistent";
    #[cfg(not(windows))]
    let expected_path = "existing_dir/nonexistent";

    for (args, should_succeed) in test_cases {
        let mut ucmd = scene.ucmd();
        for arg in args {
            ucmd.arg(arg);
        }
        ucmd.arg("existing_dir/nonexistent");

        if should_succeed {
            ucmd.succeeds().stdout_contains(expected_path);
        } else {
            ucmd.fails();
        }
    }
}

#[uutests::wasi_ignore(AbsoluteSymlinkTargetsUnfollowable)]
#[test]
fn test_realpath_no_symlinks_existing_dangling_symlink_fails() {
    let (at, mut ucmd) = at_and_ucmd!();
    // An absolute target, which is what the WASI sandbox cannot follow.
    let target = at.plus("missing");
    at.symlink_file(target, "dangling");
    ucmd.args(&["-s", "-e", "dangling"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("No such file or directory");
}

#[test]
fn test_realpath_no_symlinks_parent_of_file_fails() {
    // `..` may only leave a directory, so `file/..` is an error rather than
    // the parent directory of `file`, whether or not `-e` is given.
    for args in [&["-s", "-e"][..], &["-s"][..]] {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("file");
        ucmd.args(args)
            .arg("file/..")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(NOT_A_DIRECTORY);
    }
}

#[test]
fn test_realpath_no_symlinks_parent_of_missing_fails() {
    // `..` also requires the component it leaves to exist, so a missing one
    // cannot be skipped over.
    for args in [&["-s", "-e"][..], &["-s"][..]] {
        let (_at, mut ucmd) = at_and_ucmd!();
        ucmd.args(args)
            .arg("missing/..")
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("No such file or directory");
    }
}

#[test]
fn test_realpath_no_symlinks_parent_of_directory_succeeds() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    ucmd.args(&["-s", "-e", "dir/.."])
        .succeeds()
        .stdout_is(at.root_dir_resolved() + "\n");
}

#[test]
fn test_realpath_no_symlinks_missing_allows_parent_of_file() {
    // `-m` never inspects the filesystem, so `file/..` still resolves.
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    ucmd.args(&["-s", "-m", "file/.."]).succeeds();
}

#[test]
fn test_realpath_no_symlinks_existing_requires_every_component() {
    // `-s -e` still walks the path: a component that is missing anywhere in
    // it fails, not only when the missing part is the last one.
    let (_at, mut ucmd) = at_and_ucmd!();
    ucmd.args(&["-s", "-e", "missing/child"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("No such file or directory");
}

#[test]
fn test_realpath_no_symlinks_existing_file_succeeds() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("file");
    ucmd.args(&["-s", "-e", "file"])
        .succeeds()
        .stdout_is(path_concat!(at.root_dir_resolved(), "file") + "\n");
}
