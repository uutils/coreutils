// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore wipesync couldnt defgh

use uucore::display::Quotable;
use uutests::at_and_ucmd;
use uutests::new_ucmd;
use uutests::util::TestScenario;
use uutests::util_name;

const PATTERNS: [&str; 22] = [
    "000000", "ffffff", "555555", "aaaaaa", "249249", "492492", "6db6db", "924924", "b6db6d",
    "db6db6", "111111", "222222", "333333", "444444", "666666", "777777", "888888", "999999",
    "bbbbbb", "cccccc", "dddddd", "eeeeee",
];

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_invalid_remove_arg() {
    new_ucmd!().arg("--remove=unknown").fails_with_code(1);
}

#[test]
fn test_ambiguous_remove_arg() {
    new_ucmd!().arg("--remove=wip").fails_with_code(1);
}

#[test]
fn test_shred() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file = "test_shred";
    let file_original_content = "test_shred file content";

    at.write(file, file_original_content);

    ucmd.arg(file).succeeds();

    // File exists
    assert!(at.file_exists(file));
    // File is obfuscated
    assert_ne!(at.read_bytes(file), file_original_content.as_bytes());
}

#[test]
fn test_shred_remove() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file = "test_shred_remove";
    at.touch(file);

    ucmd.arg("--remove").arg(file).succeeds();

    // File was deleted
    assert!(!at.file_exists(file));
}

#[test]
fn test_shred_remove_unlink() {
    // spell-checker:disable-next-line
    for argument in ["--remove=unlink", "--remove=unlin", "--remove=u"] {
        let (at, mut ucmd) = at_and_ucmd!();
        let file = "test_shred_remove_unlink";
        at.touch(file);
        ucmd.arg(argument).arg(file).succeeds();
        // File was deleted
        assert!(!at.file_exists(file));
    }
}

#[test]
fn test_shred_remove_unlink_relative_path() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir_all("dir1/dir2");
    at.write("dir1/dir2/file1", "test data");

    ucmd.arg("--remove=unlink")
        .arg("dir1/dir2/file1")
        .succeeds();

    assert!(!at.file_exists("dir1/dir2/file1"));
}

#[test]
fn test_shred_remove_wipe() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file = "test_shred_remove_wipe";
    at.touch(file);

    ucmd.arg("--remove=wipe").arg(file).succeeds();

    // File was deleted
    assert!(!at.file_exists(file));
}

#[test]
fn test_shred_remove_wipesync() {
    // spell-checker:disable-next-line
    for argument in ["--remove=wipesync", "--remove=wipesyn", "--remove=wipes"] {
        let (at, mut ucmd) = at_and_ucmd!();
        let file = "test_shred_remove_wipesync";
        at.touch(file);
        ucmd.arg(argument).arg(file).succeeds();
        // File was deleted
        assert!(!at.file_exists(file));
    }
}

// While the file gets overwritten, its directory can be replaced, e.g. by a
// symlink to another one that has a file with the same name.
#[uutests::wasi_ignore(NoFifo)]
#[rstest::rstest]
#[case::unlink("--remove=unlink")]
#[case::wipe("--remove=wipe")]
#[case::wipesync("--remove=wipesync")]
#[cfg(target_os = "linux")]
fn test_remove_after_the_parent_was_replaced(#[case] remove: &str) {
    use std::io::Write;

    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("ours");
    at.write("ours/file", "removed");
    at.mkdir("theirs");
    at.write("theirs/file", "kept");
    at.mkfifo("random");

    // Without any random bytes to read, shred is held back in its only pass
    let mut child = ucmd
        .args(&["-v", "-x", "-n1", remove, "--random-source=random"])
        .arg("ours/file")
        .run_no_wait();
    let mut random = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus("random"))
        .unwrap();
    for _ in 0..500 {
        if child.stderr_all().contains("pass 1/1 (random)") {
            break;
        }
        child.delay(10);
    }

    at.rename("ours", "moved");
    at.symlink_dir("theirs", "ours");
    random.write_all(b"removed").unwrap();

    child.wait().unwrap().success();
    assert_eq!(at.read("theirs/file"), "kept");
    assert_eq!(std::fs::read_dir(at.plus("moved")).unwrap().count(), 0);
}

#[rstest::rstest]
#[case::unlink_last(&["-u", "--remove=unlink"], "shred: f: removing\nshred: f: removed\n")]
#[case::u_last(
    &["--remove=unlink", "-u"],
    "shred: f: removing\nshred: f: renamed to 0\nshred: f: removed\n"
)]
#[case::remove_twice(
    &["--remove=wipe", "--remove=unlink"],
    "shred: f: removing\nshred: f: removed\n"
)]
#[case::u_twice(
    &["-u", "-u"],
    "shred: f: removing\nshred: f: renamed to 0\nshred: f: removed\n"
)]
fn test_shred_last_remove_option_wins(#[case] args: &[&str], #[case] expected: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("f");
    ucmd.args(&["-n0", "-v"])
        .args(args)
        .arg("f")
        .succeeds()
        // On Windows, a name that starts with a digit is quoted.
        .stderr_is(expected.replace("to 0", &format!("to {}", "0".maybe_quote())));
    assert!(!at.file_exists("f"));
}

#[rstest::rstest]
#[case::verbose_twice(&["-v", "-v", "-n0", "-z", "-x"], "shred: f: pass 1/1 (000000)...\n", "\0\0\0\0\0\0\0\0")]
#[case::iterations_last(&["-v", "-n", "1", "-n", "0", "-z", "-x"], "shred: f: pass 1/1 (000000)...\n", "\0\0\0\0\0\0\0\0")]
#[case::size_last(&["-n0", "-z", "-s", "5", "-s", "3"], "", "\0\0\0defgh")]
#[case::flags_twice(&["-n0", "-x", "-x", "-z", "-z"], "", "\0\0\0\0\0\0\0\0")]
fn test_shred_repeated_option_last_wins(
    #[case] args: &[&str],
    #[case] stderr: &str,
    #[case] content: &str,
) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "abcdefgh");
    ucmd.args(args).arg("f").succeeds().stderr_is(stderr);
    assert_eq!(at.read("f"), content);
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_shred_force_twice() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "abcdefgh");
    ucmd.args(&["-n0", "-z", "-x", "-f", "-f", "f"])
        .succeeds()
        .no_stderr();
    assert_eq!(at.read("f"), "\0\0\0\0\0\0\0\0");
}

#[rstest::rstest]
#[case::iterations_first(&["-n", "x", "-n", "1"], "shred: invalid number of passes: 'x'\n")]
#[case::iterations_last(&["-n", "1", "-n", "x"], "shred: invalid number of passes: 'x'\n")]
#[case::size_first(&["-s", "x", "-s", "3"], "shred: invalid file size: 'x'\n")]
fn test_shred_repeated_option_checks_every_value(#[case] args: &[&str], #[case] stderr: &str) {
    let (at, mut ucmd) = at_and_ucmd!();
    at.write("f", "abcdefgh");
    ucmd.args(args)
        .arg("f")
        .fails_with_code(1)
        .stderr_is(stderr);
    assert_eq!(at.read("f"), "abcdefgh");
}

#[test]
fn test_shred_u() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file_a = "test_shred_remove_a";
    let file_b = "test_shred_remove_b";

    // Create file_a and file_b.
    at.touch(file_a);
    at.touch(file_b);

    // Shred file_a.
    ucmd.arg("-u").arg(file_a).succeeds();

    // file_a was deleted, file_b exists.
    assert!(!at.file_exists(file_a));
    assert!(at.file_exists(file_b));
}

#[uutests::wasi_ignore(NoPermissionBits)]
#[test]
fn test_shred_force() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file = "test_shred_force";

    // Create file_a.
    at.touch(file);
    assert!(at.file_exists(file));

    // Make file_a readonly.
    at.set_readonly(file);

    // Try shred -u.
    scene.ucmd().arg("-u").arg(file).fails();

    // file_a was not deleted because it is readonly.
    assert!(at.file_exists(file));

    // Try shred -u -f.
    scene.ucmd().arg("-u").arg("-f").arg(file).succeeds();

    // file_a was deleted.
    assert!(!at.file_exists(file));
}

#[test]
fn test_hex() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file = "test_hex";

    at.touch(file);

    ucmd.arg("--size=0x10").arg(file).succeeds();
}

#[test]
fn test_shred_empty() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_a = "test_shred_remove_a";

    at.touch(file_a);

    // Shred file_a and verify that, as it is empty, it doesn't have "pass 1/3 (random)"
    scene
        .ucmd()
        .arg("-uv")
        .arg(file_a)
        .succeeds()
        .stderr_does_not_contain("1/3 (random)");

    assert!(!at.file_exists(file_a));

    // if the file isn't empty, we should have random
    at.touch(file_a);
    at.write(file_a, "1");
    scene
        .ucmd()
        .arg("-uv")
        .arg(file_a)
        .succeeds()
        .stderr_contains("1/3 (random)");

    assert!(!at.file_exists(file_a));
}

#[test]
#[cfg(all(unix, feature = "chmod"))]
fn test_shred_fail_no_perm() {
    use std::path::Path;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir = "dir";

    let file = "test_shred_remove_a";
    let other = "test_shred_remove_b";

    let binding = Path::new("dir").join(file);
    let path = binding.to_str().unwrap();
    at.mkdir(dir);
    at.write(path, "top secret payload\n");
    at.touch(other);
    scene.ccmd("chmod").arg("a-w").arg(dir).succeeds();

    scene
        .ucmd()
        .arg("-uv")
        .arg(path)
        .arg(other)
        .fails()
        .stderr_contains(format!("{path}: failed to remove: Permission denied\n"));

    // The unlink failed, but the data must still have been deallocated.
    assert!(at.file_exists(path));
    assert_eq!(at.metadata(path).len(), 0);
    assert!(!at.file_exists(other));
}

#[test]
fn test_shred_verbose_no_padding_1() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "foo";
    at.write(file, "non-empty");
    ucmd.arg("-vn1")
        .arg(file)
        .succeeds()
        .stderr_only("shred: foo: pass 1/1 (random)...\n");
}

#[test]
fn test_shred_verbose_no_padding_10() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "foo";
    at.write(file, "non-empty");
    ucmd.arg("-vn10")
        .arg(file)
        .succeeds()
        .stderr_contains("shred: foo: pass 1/10 (random)...\n");
}

#[test]
fn test_all_patterns_present() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file = "foo.txt";
    at.write(file, "bar");

    let result = ucmd.arg("-vn25").arg(file).succeeds();

    for pat in PATTERNS {
        result.stderr_contains(pat);
    }
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_random_source_regular_file() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Currently, our block size is 4096. If it changes, this test has to be adapted.
    let mut many_bytes = Vec::with_capacity(4096 * 4);

    for i in 0..4096u32 {
        many_bytes.extend(i.to_le_bytes());
    }

    assert_eq!(many_bytes.len(), 4096 * 4);
    at.write_bytes("source_long", &many_bytes);

    let file = "foo.txt";
    at.write(file, "a");

    ucmd
        .arg("-vn3")
        .arg("--random-source=source_long")
        .arg(file)
        .succeeds()
        .stderr_only("shred: foo.txt: pass 1/3 (random)...\nshred: foo.txt: pass 2/3 (random)...\nshred: foo.txt: pass 3/3 (random)...\n");

    // Should rewrite the file exactly three times
    assert_eq!(at.read_bytes(file), many_bytes[(4096 * 2)..(4096 * 3)]);
}

#[test]
fn test_random_source_open_error_includes_cause() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("target");

    ucmd.arg("--random-source=missing")
        .arg("target")
        .fails()
        .stderr_only("shred: missing: No such file or directory\n");
}

#[test]
fn test_random_source_dir() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("source");
    let file = "foo.txt";
    at.write(file, "a");

    // The test verifies that shred stops immediately on error instead of continuing
    // Platform differences:
    // - Unix: Error during write ("File write pass failed: Is a directory")
    // - Windows: Error during open ("cannot open random source")
    // Both are correct - key is NOT seeing "pass 2/3" (which proves it stopped)
    ucmd.arg("-v")
        .arg("--random-source=source")
        .arg(file)
        .fails()
        .stderr_does_not_contain("pass 2/3")
        .stderr_does_not_contain("pass 3/3");
}

#[test]
fn test_shred_rename_exhaustion() {
    // GNU: tests/shred/shred-remove.sh
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.touch("test");
    at.touch("000");

    scene
        .ucmd()
        .arg("-vu")
        .arg("test")
        .succeeds()
        .stderr_contains(format!("renamed to {}", "0000".maybe_quote()))
        .stderr_contains(format!("renamed to {}", "001".maybe_quote()))
        .stderr_contains(format!("renamed to {}", "00".maybe_quote()))
        .stderr_contains("removed");

    assert!(!at.file_exists("test"));
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_shred_non_utf8_paths() {
    use std::os::unix::ffi::OsStrExt;
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let file_name = std::ffi::OsStr::from_bytes(b"test_\xFF\xFE.txt");
    std::fs::write(at.plus(file_name), "test content").unwrap();

    // Test that shred can handle non-UTF-8 filenames
    ts.ucmd().arg(file_name).succeeds();
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_shred_twenty_passes_with_known_random_source() {
    let (at, mut ucmd) = at_and_ucmd!();

    let us_data = vec![0x55; 102_400]; // 100K of 'U' bytes
    at.write_bytes("Us", &us_data);

    let file = "f";
    at.write(file, "1"); // Single byte file

    // Run with a deterministic random source so the pass sequence is reproducible
    let result = ucmd
        .arg("-v")
        .arg("-u")
        .arg("-n20")
        .arg("-s4096")
        .arg("--random-source=Us")
        .arg(file)
        .succeeds();

    let expected_passes = [
        "pass 1/20 (random)",
        "pass 2/20 (ffffff)",
        "pass 3/20 (924924)",
        "pass 4/20 (888888)",
        "pass 5/20 (db6db6)",
        "pass 6/20 (777777)",
        "pass 7/20 (492492)",
        "pass 8/20 (bbbbbb)",
        "pass 9/20 (555555)",
        "pass 10/20 (aaaaaa)",
        "pass 11/20 (random)",
        "pass 12/20 (6db6db)",
        "pass 13/20 (249249)",
        "pass 14/20 (999999)",
        "pass 15/20 (111111)",
        "pass 16/20 (000000)",
        "pass 17/20 (b6db6d)",
        "pass 18/20 (eeeeee)",
        "pass 19/20 (333333)",
        "pass 20/20 (random)",
    ];

    for pass in expected_passes {
        result.stderr_contains(pass);
    }

    // Also verify removal messages
    result.stderr_contains("removing");
    result.stderr_contains(format!("renamed to {}", "0".maybe_quote()));
    result.stderr_contains("removed");

    // File should be deleted
    assert!(!at.file_exists(file));
}

#[uutests::wasi_ignore(UnsupportedStdApi)]
#[test]
fn test_shred_nineteen_passes_first_and_last_are_random() {
    let (at, mut ucmd) = at_and_ucmd!();

    let us_data = vec![0x55; 102_400];
    at.write_bytes("Us", &us_data);

    let file = "f";
    at.write(file, "1");

    // Test with 19 passes to verify it works for different counts
    let result = ucmd
        .arg("-v")
        .arg("-n19")
        .arg("--random-source=Us")
        .arg(file)
        .succeeds();

    // Should have exactly 19 passes
    for i in 1..=19 {
        result.stderr_contains(format!("pass {i}/19"));
    }

    // First and last should be random
    result.stderr_contains("pass 1/19 (random)");
    result.stderr_contains("pass 19/19 (random)");
}

#[test]
fn test_shred_trailing_slash_on_file() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.touch("a");
    scene
        .ucmd()
        .arg("a/")
        .fails()
        .stderr_contains("Not a directory");
}

#[test]
fn test_shred_trailing_slash_on_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkdir("d");
    scene
        .ucmd()
        .arg("d/")
        .fails()
        .stderr_contains("Is a directory");
}

#[test]
#[cfg(unix)]
fn test_shred_inaccessible_file_reports_real_error() {
    // A file whose parent directory lacks search permission must not be
    // misreported as "No such file or directory": `Path::exists()` and
    // `Path::is_file()` collapse the permission error into `false`.
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("locked");
    at.touch("locked/file");
    set_permissions(at.plus_as_string("locked"), Permissions::from_mode(0o000)).unwrap();

    scene
        .ucmd()
        .arg("locked/file")
        .fails_with_code(1)
        .stderr_only("shred: locked/file: failed to open for writing: Permission denied\n");

    // Restore search permission so the fixture directory can be cleaned up.
    set_permissions(at.plus_as_string("locked"), Permissions::from_mode(0o755)).unwrap();
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
mod diagnostics {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn test_snippet_points_at_the_unknown_unit() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("wipe_me");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["-s", "4vv", "wipe_me"])
            .fails_with_code(1);

        // The number parsed; only the unit did not.
        assert_eq!(
            result.stderr_as_displayed(),
            "\
shred: invalid file size: '4vv'
   ╭─[ shred:1:11 ]
   │
 1 │ shred -s 4vv wipe_me
   │           ─┬
   │            ╰── not a known unit
   │
   │ Help: a size is a number and an optional unit: K, M, G and so on for 1024, KB, MB, GB for 1000
───╯"
        );

        // The file must be left alone when the size does not parse.
        assert!(at.file_exists("wipe_me"));
    }

    #[cfg(unix)]
    #[test]
    fn test_snippet_underlines_a_size_with_no_number() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("wipe_me");

        let result = ucmd
            .terminal_sim_stderr()
            .args(&["--size=vv", "wipe_me"])
            .fails_with_code(1);
        let stderr = result.stderr_as_displayed();

        // Nothing usable was read, so the whole value is underlined.
        assert!(stderr.contains("shred:1:14"), "{stderr}");
        assert!(!stderr.contains("not a known unit"), "{stderr}");
    }

    #[test]
    fn test_plain_message_when_stderr_is_a_pipe() {
        let (at, mut ucmd) = at_and_ucmd!();
        at.touch("wipe_me");

        ucmd.args(&["-s", "4vv", "wipe_me"])
            .fails_with_code(1)
            .stderr_is("shred: invalid file size: '4vv'\n");
    }
}

#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_couldnt_rename() {
    new_ucmd!()
        .args(&["-u", "/proc/self/mem"])
        .fails_with_code(1)
        .stderr_is("shred: /proc/self/mem: failed to remove: Operation not permitted\n");
}

#[rstest::rstest]
#[case(&["1e3"], "shred: 1e3: failed to open for writing: No such file or directory\n")]
#[case(&["007"], "shred: 007: failed to open for writing: Is a directory\n")]
#[cfg(not(windows))]
fn test_numeric_looking_file_names_are_kept_verbatim(
    #[case] args: &[&str],
    #[case] expected: &str,
) {
    // File names such as "007" or "1e3" must not be reformatted as numbers
    // in error messages.
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("007");
    ucmd.args(args).fails_with_code(1).stderr_is(expected);
}

#[test]
#[cfg(not(windows))]
fn test_numeric_looking_file_name_verbose_remove() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.touch("2.50");
    ucmd.args(&["-v", "-u", "-n", "0", "2.50"])
        .succeeds()
        .stderr_contains("shred: 2.50: removing\n")
        .stderr_contains("shred: 2.50: removed\n");
    assert!(!at.file_exists("2.50"));
}

// On Unix, '-' names the file attached to standard output, not a file
// literally named '-'. Open without truncating so the test checks shredding.
#[uutests::wasi_ignore(StdioHandlesOpaque)]
#[test]
#[cfg(unix)]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_shred_dash_wipes_stdout_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "secret.txt";
    let original = b"secret data";
    at.write_bytes(file, original);

    let stdout = std::fs::OpenOptions::new()
        .write(true)
        .open(at.plus(file))
        .unwrap();

    ucmd.args(&["-vn1", "-x", "-"])
        .set_stdout(stdout)
        .succeeds()
        .stderr_only("shred: -: pass 1/1 (random)...\n");

    assert!(at.file_exists(file));

    let contents = at.read_bytes(file);
    assert_eq!(contents.len(), original.len());
    assert_ne!(contents.as_slice(), &original[..]);
}

#[uutests::wasi_ignore(StdioHandlesOpaque)]
#[test]
#[cfg(unix)]
#[cfg_attr(target_os = "freebsd", ignore = "failed on freebsd-vm@v1.6.0")]
fn test_shred_dash_remove_truncates_but_does_not_unlink_stdout() {
    for remove_arg in [
        "-u",
        "--remove=unlink",
        "--remove=wipe",
        "--remove=wipesync",
    ] {
        let (at, mut ucmd) = at_and_ucmd!();
        let file = "secret.txt";
        at.write(file, "secret data");

        let stdout = std::fs::OpenOptions::new()
            .write(true)
            .open(at.plus(file))
            .unwrap();

        ucmd.args(&["-n1", remove_arg, "-"])
            .set_stdout(stdout)
            .succeeds();

        assert!(at.file_exists(file), "{remove_arg} must not unlink stdout");
        assert!(
            at.read_bytes(file).is_empty(),
            "{remove_arg} must truncate stdout"
        );
    }
}

#[uutests::wasi_ignore(StdioHandlesOpaque)]
#[test]
#[cfg(unix)]
fn test_shred_dash_rejects_stdout_pipe() {
    new_ucmd!()
        .arg("-")
        .set_stdout(std::process::Stdio::piped())
        .fails_with_code(1)
        .stderr_contains("shred: -:")
        .stderr_does_not_contain("/dev/fd/1");
}

#[test]
fn test_shred_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    ucmd.arg("d")
        .fails_with_code(1)
        .stderr_only("shred: d: failed to open for writing: Is a directory\n");
}

#[test]
fn test_shred_missing_file() {
    new_ucmd!()
        .arg("missing")
        .fails_with_code(1)
        .stderr_only("shred: missing: failed to open for writing: No such file or directory\n");
}

#[uutests::wasi_ignore(NoFifo)]
#[test]
#[cfg(unix)]
fn test_shred_fifo() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkfifo("p");
    ucmd.arg("p")
        .fails_with_code(1)
        .stderr_only("shred: p: invalid file type\n");
}

#[uutests::wasi_ignore(NoUnixDomainSockets)]
#[test]
#[cfg(unix)]
fn test_shred_socket() {
    // GNU reaches the open and reports its failure; so does shred here.
    let (at, mut ucmd) = at_and_ucmd!();
    let _listener = std::os::unix::net::UnixListener::bind(at.plus("s")).unwrap();
    ucmd.arg("s")
        .fails_with_code(1)
        .stderr_contains("shred: s: failed to open for writing: ");
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
fn test_stat_failure_reports_open_error() {
    // Make stat and open fail with different errors on the same path: the
    // one shown must come from open.
    use std::process::Command;

    let (at, _ucmd) = at_and_ucmd!();
    at.touch("victim");
    let path = at.plus("victim");

    let Ok(out) = Command::new("strace")
        .arg("-o")
        .arg("/dev/null")
        .arg("-P")
        .arg(&path)
        .args([
            "-e",
            "inject=%%stat:error=EOVERFLOW",
            "-e",
            "inject=open,openat:error=ETXTBSY",
        ])
        .arg(uutests::util::get_tests_binary())
        .arg("shred")
        .arg(&path)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
    else {
        return; // missing strace
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ptrace") {
        return; // tracing not permitted here
    }
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr.ends_with("failed to open for writing: Text file busy\n"),
        "{stderr}"
    );
}

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
fn test_remove_reports_truncate_failure() {
    // When the data cannot be deallocated, say so and keep the file.
    use std::process::Command;

    let (at, _ucmd) = at_and_ucmd!();
    at.write("notes.txt", "keep me around\n");

    // -P limits the injection to notes.txt, sparing e.g. coverage profile writes.
    let Ok(out) = Command::new("strace")
        .current_dir(at.as_string())
        .args([
            "-o",
            "/dev/null",
            "-e",
            "inject=ftruncate:error=EROFS",
            "-P",
        ])
        .arg(at.plus("notes.txt"))
        .arg(uutests::util::get_tests_binary())
        .args(["shred", "-u", "notes.txt"])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
    else {
        return; // missing strace
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ptrace") {
        return; // tracing not permitted here
    }
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr,
        "shred: notes.txt: error truncating: Read-only file system\n"
    );
    assert!(at.file_exists("notes.txt"));
}

#[test]
#[cfg(unix)]
fn test_shred_verbose_quotes_new_name() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a b");
    at.touch("a b/cd");
    ucmd.args(&["-u", "-v", "-n0", "a b/cd"])
        .succeeds()
        .stderr_only(
            "shred: 'a b/cd': removing\n\
             shred: 'a b/cd': renamed to 'a b/00'\n\
             shred: 'a b/00': renamed to 'a b/0'\n\
             shred: 'a b/cd': removed\n",
        );
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[cfg(not(wasi_runner))]
#[rstest::rstest]
#[case::keep(&[])]
#[case::remove(&["-u"])]
fn test_shred_reports_close_failure(#[case] extra_args: &[&str]) {
    use std::process::Command;

    let (at, _ucmd) = at_and_ucmd!();
    at.write("draft.txt", "overwrite me\n");
    at.write("other.txt", "second file\n");

    // -P limits the injection to draft.txt, sparing other files and coverage writes.
    let Ok(out) = Command::new("strace")
        .current_dir(at.as_string())
        .args(["-o", "/dev/null", "-e", "inject=close:error=EIO", "-P"])
        .arg(at.plus("draft.txt"))
        .arg(uutests::util::get_tests_binary())
        .arg("shred")
        .args(extra_args)
        .args(["draft.txt", "other.txt"])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .output()
    else {
        return; // missing strace
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stderr.contains("ptrace") {
        return; // tracing not permitted here
    }
    let error = uucore::error::strip_errno(&std::io::Error::from_raw_os_error(libc::EIO));
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr,
        format!("shred: draft.txt: failed to close: {error}\n")
    );
    assert!(at.file_exists("draft.txt"));
    if extra_args.contains(&"-u") {
        assert!(!at.file_exists("other.txt"));
    } else {
        assert_ne!(at.read_bytes("other.txt"), b"second file\n");
    }
}
