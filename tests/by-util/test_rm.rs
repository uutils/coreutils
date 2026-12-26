// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore rootlink dotdot rootfile deleteme keepme topfile mkdirat RDONLY FDCWD SIGSEGV rootbind submounts rprivate rbind overlayfs ENAMETOOLONG NAMETOOLONG unlinkat hbad Vbad fffd

#![allow(clippy::stable_sort_primitive)]

use std::process::Stdio;

use rstest::rstest;
use uutests::{at_and_ucmd, new_ucmd, util::TestScenario, util_name};

#[test]
fn test_invalid_arg() {
    new_ucmd!().arg("--definitely-invalid").fails_with_code(1);
}

#[test]
fn test_one_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_rm_one_file";

    at.touch(file);

    ucmd.arg(file).succeeds().no_stderr();

    assert!(!at.file_exists(file));
}

#[test]
fn test_failed() {
    let file = "test_rm_one_file"; // Doesn't exist

    new_ucmd!()
        .arg(file)
        .fails()
        .stderr_contains(format!("cannot remove '{file}': No such file or directory"));
}

#[test]
fn test_multiple_files() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_rm_multiple_file_a";
    let file_b = "test_rm_multiple_file_b";

    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg(file_a).arg(file_b).succeeds().no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
}

#[test]
fn test_interactive() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_a = "test_rm_interactive_file_a";
    let file_b = "test_rm_interactive_file_b";

    at.touch(file_a);
    at.touch(file_b);
    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));

    scene
        .ucmd()
        .arg("-i")
        .arg(file_a)
        .arg(file_b)
        .pipe_in("n")
        .succeeds();

    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));

    scene
        .ucmd()
        .arg("-i")
        .arg(file_a)
        .arg(file_b)
        .pipe_in("Yesh") // spell-checker:disable-line
        .succeeds();

    assert!(!at.file_exists(file_a));
    assert!(at.file_exists(file_b));
}

#[test]
fn test_force() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_rm_force_a";
    let file_b = "test_rm_force_b";

    at.touch(file_a);
    at.touch(file_b);
    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));

    ucmd.arg("-f")
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
}

#[test]
fn test_force_multiple() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_rm_force_a";
    let file_b = "test_rm_force_b";

    at.touch(file_a);
    at.touch(file_b);
    assert!(at.file_exists(file_a));
    assert!(at.file_exists(file_b));

    ucmd.arg("-f")
        .arg("-f")
        .arg("-f")
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
}

#[test]
fn test_empty_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_empty_directory";

    at.mkdir(dir);

    ucmd.arg("-d").arg(dir).succeeds().no_stderr();

    assert!(!at.dir_exists(dir));
}

#[test]
fn test_empty_directory_verbose() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_empty_directory_verbose";

    at.mkdir(dir);

    ucmd.arg("-d")
        .arg("-v")
        .arg(dir)
        .succeeds()
        .stdout_only(format!("removed directory '{dir}'\n"));

    assert!(!at.dir_exists(dir));
}

#[test]
fn test_non_empty_directory() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_non_empty_dir";
    let file_a = &format!("{dir}/test_rm_non_empty_file_a");

    at.mkdir(dir);
    at.touch(file_a);

    #[cfg(windows)]
    let expected = "rm: cannot remove 'test_rm_non_empty_dir': The directory is not empty.\n";
    #[cfg(not(windows))]
    let expected = "rm: cannot remove 'test_rm_non_empty_dir': Directory not empty\n";
    ucmd.arg("-d").arg(dir).fails().stderr_only(expected);
    assert!(at.file_exists(file_a));
    assert!(at.dir_exists(dir));
}

#[test]
fn test_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_recursive_directory";
    let file_a = "test_rm_recursive_directory/test_rm_recursive_file_a";
    let file_b = "test_rm_recursive_directory/test_rm_recursive_file_b";

    at.mkdir(dir);
    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg("-r").arg(dir).succeeds().no_stderr();

    assert!(!at.dir_exists(dir));
    assert!(!at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
}

#[cfg(unix)]
#[test]
fn test_recursive_large_sparse_file() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "large_sparse_dir";
    let file = "large_sparse_dir/file";

    at.mkdir(dir);
    at.make_file(file).set_len(1u64 << 31).unwrap();

    ucmd.arg("-r").arg(dir).succeeds().no_stderr();

    assert!(!at.dir_exists(dir));
}

#[test]
fn test_one_file_system_same_device() {
    // Cross-device skipping needs a mount point (root privileges), so here we
    // only guard the single-device case: the whole tree must still be removed.
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_one_file_system_dir";
    let subdir = format!("{dir}/subdir");
    let file = format!("{subdir}/file");

    at.mkdir(dir);
    at.mkdir(&subdir);
    at.touch(&file);

    ucmd.arg("--one-file-system")
        .arg("-rf")
        .arg(dir)
        .succeeds()
        .no_stderr();

    assert!(!at.file_exists(&file));
    assert!(!at.dir_exists(&subdir));
    assert!(!at.dir_exists(dir));
}

#[test]
fn test_preserve_root_all_same_device() {
    // Refusing to cross a device boundary needs a mount point (root
    // privileges); without one, --preserve-root=all must remove the tree as
    // usual since it stays on a single device.
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_preserve_root_all_dir";
    let subdir = format!("{dir}/subdir");
    let file = format!("{subdir}/file");

    at.mkdir(dir);
    at.mkdir(&subdir);
    at.touch(&file);

    ucmd.arg("--preserve-root=all")
        .arg("-rf")
        .arg(dir)
        .succeeds()
        .no_stderr();

    assert!(!at.dir_exists(dir));
}

#[test]
fn test_preserve_root_rejects_unknown_value() {
    let (at, mut command) = at_and_ucmd!();
    at.touch("anything");
    command
        .args(&["--preserve-root=bogus", "-rf", "anything"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is("rm: unrecognized --preserve-root argument: 'bogus'\n");
    assert!(at.file_exists("anything"));
    new_ucmd!()
        .env("LC_ALL", "en_US.UTF-8")
        .arg("--preserve-root=bogus")
        .arg("-rf")
        .arg("anything")
        .fails()
        .stderr_contains("invalid value 'bogus'");
}

#[test]
fn test_recursive_multiple() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_recursive_directory";
    let file_a = "test_rm_recursive_directory/test_rm_recursive_file_a";
    let file_b = "test_rm_recursive_directory/test_rm_recursive_file_b";

    at.mkdir(dir);
    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg("-r")
        .arg("-r")
        .arg("-r")
        .arg(dir)
        .succeeds()
        .no_stderr();

    assert!(!at.dir_exists(dir));
    assert!(!at.file_exists(file_a));
    assert!(!at.file_exists(file_b));
}

#[cfg(target_os = "linux")]
#[test]
fn test_recursive_long_filepath() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_recursive_directory";
    let mkdir = "test_rm_recursive_directory/".repeat(35);
    let file_a = mkdir.clone() + "test_rm_recursive_file_a";
    assert!(file_a.len() > 1000);

    at.mkdir_all(&mkdir);
    at.touch(&file_a);

    ucmd.arg("-r").arg(dir).succeeds().no_stderr();

    assert!(!at.dir_exists(dir));
    assert!(!at.file_exists(file_a));
}

#[test]
fn test_directory_without_flag() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_directory_without_flag_dir";

    at.mkdir(dir);

    ucmd.arg(dir)
        .fails()
        .stderr_contains(format!("cannot remove '{dir}': Is a directory"));
}

#[test]
#[cfg(windows)]
// https://github.com/uutils/coreutils/issues/3200
fn test_directory_with_trailing_backslash() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "dir";

    at.mkdir(dir);

    ucmd.arg(".\\dir\\").arg("-rf").succeeds();
    assert!(!at.dir_exists(dir));
}

#[test]
fn test_verbose() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_a = "test_rm_verbose_file_a";
    let file_b = "test_rm_verbose_file_b";

    at.touch(file_a);
    at.touch(file_b);

    ucmd.arg("-v")
        .arg(file_a)
        .arg(file_b)
        .succeeds()
        .stdout_only(format!("removed '{file_a}'\nremoved '{file_b}'\n"));
}

// Regression test for issue #10551: `rm -v` must report a verbose output
// write failure on stderr and exit 1 instead of panicking.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_verbose_write_error_does_not_panic() {
    use std::fs::OpenOptions;

    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_rm_verbose_write_error_file";

    at.touch(file);

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    ucmd.arg("-v")
        .arg(file)
        .set_stdout(dev_full)
        .fails()
        .code_is(1)
        .stderr_contains("No space left on device")
        .stderr_does_not_contain("panicked");

    assert!(!at.file_exists(file));
}

// Directory variant of the #10551 regression test.
#[uutests::wasi_ignore(HostPathsNotVisible)]
#[test]
#[cfg(target_os = "linux")]
fn test_verbose_write_error_does_not_panic_dir() {
    use std::fs::OpenOptions;

    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_verbose_write_error_dir";
    let file = "test_rm_verbose_write_error_dir/a";

    at.mkdir(dir);
    at.touch(file);

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    ucmd.arg("-r")
        .arg("-v")
        .arg(dir)
        .set_stdout(dev_full)
        .fails()
        .code_is(1)
        .stderr_contains("No space left on device")
        .stderr_does_not_contain("panicked");

    // A broken stdout must not stop the removal itself.
    assert!(!at.file_exists(file));
    assert!(!at.dir_exists(dir));
}

// A broken standard output must be reported once, not once per removed entry.
#[test]
#[cfg(target_os = "linux")]
fn test_verbose_write_error_reported_once() {
    use std::fs::OpenOptions;

    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_verbose_write_error_once";

    at.mkdir(dir);
    for name in ["alpha", "bravo", "charlie", "delta"] {
        at.touch(format!("{dir}/{name}"));
    }

    let dev_full = OpenOptions::new().write(true).open("/dev/full").unwrap();

    let result = ucmd
        .arg("-r")
        .arg("-v")
        .arg(dir)
        .set_stdout(dev_full)
        .fails();
    result.code_is(1);
    assert_eq!(
        result
            .stderr_str()
            .matches("No space left on device")
            .count(),
        1
    );

    assert!(!at.dir_exists(dir));
}

#[test]
#[cfg(not(windows))]
// on unix symlink_dir is a file
fn test_symlink_dir() {
    let (at, mut ucmd) = at_and_ucmd!();

    let dir = "test_rm_symlink_dir_directory";
    let link = "test_rm_symlink_dir_link";

    at.mkdir(dir);
    at.symlink_dir(dir, link);

    ucmd.arg(link).succeeds();
}

#[test]
#[cfg(windows)]
// on windows removing symlink_dir requires "-r" or "-d"
fn test_symlink_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let dir = "test_rm_symlink_dir_directory";
    let file = "test_rm_symlink_dir_directory/file";
    let link = "test_rm_symlink_dir_link";

    at.mkdir(dir);
    at.touch(file);
    at.symlink_dir(dir, link);

    scene
        .ucmd()
        .arg(link)
        .fails()
        .stderr_contains(format!("cannot remove '{link}': Is a directory"));

    assert!(at.dir_exists(link));

    scene.ucmd().arg("-r").arg(link).succeeds();
    assert!(!at.dir_exists(link));
    assert!(at.dir_exists(dir));
    assert!(at.file_exists(file));
}

#[test]
fn test_invalid_symlink() {
    let (at, mut ucmd) = at_and_ucmd!();
    let link = "test_rm_invalid_symlink";

    at.symlink_file(link, link);

    ucmd.arg(link).succeeds();
}

#[test]
fn test_force_no_operand() {
    for args in [&["-f"][..], &["-f", "--interactive=never"], &["-i", "-f"]] {
        new_ucmd!().args(args).succeeds().no_stderr();
    }
}

#[test]
fn test_no_operand() {
    new_ucmd!()
        .fails()
        .stderr_only("rm: missing operand\nTry 'rm --help' for more information.\n");
    new_ucmd!()
        .env("LC_ALL", "C.UTF-8")
        .fails()
        .usage_error("missing operand");
}

#[test]
fn test_force_then_interactive_no_operand() {
    // A later -i, -I or --interactive=always/once cancels -f,
    // so the missing operand must be reported.
    for args in [
        &["-f", "-i"][..],
        &["--force", "-I"],
        &["-f", "--interactive=always"],
        &["-f", "--interactive=once"],
    ] {
        new_ucmd!()
            .args(args)
            .fails()
            .stderr_only("rm: missing operand\nTry 'rm --help' for more information.\n");
    }
}

#[test]
fn test_verbose_slash() {
    let (at, mut ucmd) = at_and_ucmd!();
    let dir = "test_rm_verbose_slash_directory";
    let file_a = &format!("{dir}/test_rm_verbose_slash_file_a");

    at.mkdir(dir);
    at.touch(file_a);

    let file_a_normalized = &format!(
        "{dir}{}test_rm_verbose_slash_file_a",
        std::path::MAIN_SEPARATOR
    );

    ucmd.arg("-r")
        .arg("-f")
        .arg("-v")
        .arg(format!("{dir}///"))
        .succeeds()
        .stdout_only(format!(
            "removed '{file_a_normalized}'\nremoved directory '{dir}'\n"
        ));

    assert!(!at.dir_exists(dir));
    assert!(!at.file_exists(file_a));
}

#[test]
fn test_silently_accepts_presume_input_tty2() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file_2 = "test_rm_silently_accepts_presume_input_tty2";

    at.touch(file_2);

    ucmd.arg("---presume-input-tty").arg(file_2).succeeds();

    assert!(!at.file_exists(file_2));
}

#[test]
fn test_interactive_never() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file = "a";

    for arg in ["never", "no", "none"] {
        at.touch(file);
        #[cfg(feature = "chmod")]
        scene.ccmd("chmod").arg("0").arg(file).succeeds();

        scene
            .ucmd()
            .arg(format!("--interactive={arg}"))
            .arg(file)
            .succeeds()
            .no_output();

        assert!(!at.file_exists(file));
    }
}

#[test]
fn test_interactive_always() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_a = "a";
    let file_b = "b";

    for arg in [
        "-i",
        "--interactive",
        "--interactive=always",
        "--interactive=yes",
    ] {
        at.touch(file_a);
        at.touch(file_b);

        scene
            .ucmd()
            .arg(arg)
            .arg(file_a)
            .arg(file_b)
            .pipe_in("y\ny")
            .succeeds()
            .no_stdout();

        assert!(!at.file_exists(file_a));
        assert!(!at.file_exists(file_b));
    }
}

#[test]
fn test_interactive_once_prompt() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file1 = "test_rm_interactive_once_recursive_prompt_file1";
    let file2 = "test_rm_interactive_once_recursive_prompt_file2";
    let file3 = "test_rm_interactive_once_recursive_prompt_file3";
    let file4 = "test_rm_interactive_once_recursive_prompt_file4";

    at.touch(file1);
    at.touch(file2);
    at.touch(file3);
    at.touch(file4);

    ucmd.arg("--interactive=once")
        .arg(file1)
        .arg(file2)
        .arg(file3)
        .arg(file4)
        .pipe_in("y")
        .succeeds()
        .stderr_contains("remove 4 arguments?");

    assert!(!at.file_exists(file1));
    assert!(!at.file_exists(file2));
    assert!(!at.file_exists(file3));
    assert!(!at.file_exists(file4));
}

#[test]
fn test_interactive_once_recursive_prompt() {
    let (at, mut ucmd) = at_and_ucmd!();

    let file1 = "test_rm_interactive_once_recursive_prompt_file1";

    at.touch(file1);

    ucmd.arg("--interactive=once")
        .arg("-r")
        .arg(file1)
        .pipe_in("y")
        .succeeds()
        .stderr_contains("remove 1 argument recursively?");

    assert!(!at.file_exists(file1));
}

#[test]
fn test_descend_directory() {
    // This test descends into each directory and deletes the files and folders inside of them
    // This test will have the rm process asks 6 question and us answering Y to them will delete all the files and folders

    // Needed for talking with stdin on platforms where CRLF or LF matters
    const END_OF_LINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

    let yes = format!("y{END_OF_LINE}");

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let file_1 = "a/at.txt";
    let file_2 = "a/b/bt.txt";

    at.mkdir_all("a/b/");
    at.touch(file_1);
    at.touch(file_2);

    let mut child = scene
        .ucmd()
        .set_stdin(Stdio::piped())
        .arg("-ri")
        .arg("a")
        .run_no_wait();
    child.try_write_in(yes.as_bytes()).unwrap();
    child.try_write_in(yes.as_bytes()).unwrap();
    child.try_write_in(yes.as_bytes()).unwrap();
    child.try_write_in(yes.as_bytes()).unwrap();
    child.try_write_in(yes.as_bytes()).unwrap();
    child.try_write_in(yes.as_bytes()).unwrap();

    child.wait().unwrap();

    assert!(!at.dir_exists("a/b"));
    assert!(!at.dir_exists("a"));
    assert!(!at.file_exists(file_1));
    assert!(!at.file_exists(file_2));
}

#[cfg(feature = "chmod")]
#[test]
fn test_prompts() {
    use std::io::Write;

    // Needed for talking with stdin on platforms where CRLF or LF matters
    const END_OF_LINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

    let mut answers = [
        "rm: descend into directory 'a'?",
        "rm: remove write-protected regular empty file 'a/empty-no-write'?",
        "rm: remove symbolic link 'a/slink'?",
        "rm: remove symbolic link 'a/slink-dot'?",
        "rm: remove write-protected regular file 'a/f-no-write'?",
        "rm: remove regular empty file 'a/empty'?",
        "rm: remove directory 'a/b'?",
        "rm: remove write-protected directory 'a/b-no-write'?",
        "rm: remove directory 'a'?",
    ];

    answers.sort();

    let yes = format!("y{END_OF_LINE}");

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("a/");

    let file_1 = "a/empty";
    let file_2 = "a/empty-no-write";
    let file_3 = "a/f-no-write";

    at.touch(file_1);
    at.touch(file_2);
    at.make_file(file_3)
        .write_all(b"not-empty")
        .expect("Couldn't write to a/f-no-write");

    at.symlink_dir("a/empty-f", "a/slink");
    at.symlink_dir(".", "a/slink-dot");

    let dir_1 = "a/b/";
    let dir_2 = "a/b-no-write/";

    at.mkdir(dir_1);
    at.mkdir(dir_2);

    scene
        .ccmd("chmod")
        .arg("u-w")
        .arg(file_3)
        .arg(dir_2)
        .arg(file_2)
        .succeeds();

    let mut child = scene
        .ucmd()
        .set_stdin(Stdio::piped())
        .arg("-ri")
        .arg("a")
        .run_no_wait();
    for _ in 0..9 {
        child.try_write_in(yes.as_bytes()).unwrap();
    }

    let result = child.wait().unwrap();

    let mut trimmed_output = Vec::new();
    for string in result.stderr_str().split("rm: ") {
        if !string.is_empty() {
            let trimmed_string = format!("rm: {string}").trim().to_string();
            trimmed_output.push(trimmed_string);
        }
    }

    trimmed_output.sort();

    assert_eq!(trimmed_output.len(), answers.len());

    for (i, checking_string) in trimmed_output.iter().enumerate() {
        assert_eq!(checking_string, answers[i]);
    }

    assert!(!at.dir_exists("a"));
}

#[cfg(feature = "chmod")]
#[test]
fn test_prompts_no_tty() {
    // This test ensures InteractiveMode.PromptProtected proceeds silently with non-interactive stdin

    use std::io::Write;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    at.mkdir("a/");

    let file_1 = "a/empty";
    let file_2 = "a/empty-no-write";
    let file_3 = "a/f-no-write";

    at.touch(file_1);
    at.touch(file_2);
    at.make_file(file_3)
        .write_all(b"not-empty")
        .expect("Couldn't write to a/f-no-write");

    at.symlink_dir("a/empty-f", "a/slink");
    at.symlink_dir(".", "a/slink-dot");

    let dir_1 = "a/b/";
    let dir_2 = "a/b-no-write/";

    at.mkdir(dir_1);
    at.mkdir(dir_2);

    scene
        .ccmd("chmod")
        .arg("u-w")
        .arg(file_3)
        .arg(dir_2)
        .arg(file_2)
        .succeeds();

    scene.ucmd().arg("-r").arg("a").succeeds().no_output();

    assert!(!at.dir_exists("a"));
}

#[test]
fn test_force_prompts_order() {
    // Needed for talking with stdin on platforms where CRLF or LF matters
    const END_OF_LINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

    let yes = format!("y{END_OF_LINE}");

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    let empty_file = "empty";

    at.touch(empty_file);

    // This should cause rm to prompt to remove regular empty file
    let mut child = scene
        .ucmd()
        .set_stdin(Stdio::piped())
        .arg("-fi")
        .arg(empty_file)
        .run_no_wait();
    child.try_write_in(yes.as_bytes()).unwrap();

    let result = child.wait().unwrap();
    result.stderr_only("rm: remove regular empty file 'empty'? ");

    assert!(!at.file_exists(empty_file));

    at.touch(empty_file);

    // This should not cause rm to prompt to remove regular empty file
    scene
        .ucmd()
        .arg("-if")
        .arg(empty_file)
        .succeeds()
        .no_stderr();
    assert!(!at.file_exists(empty_file));
}

#[test]
#[ignore = "issue #3722"]
fn test_directory_rights_rm1() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("b/a/p");
    at.mkdir_all("b/c");
    at.mkdir_all("b/d");
    at.set_readonly("b/a");
    ucmd.args(&["-rf", "b"])
        .fails()
        .stderr_contains("Permission denied");
    assert!(at.dir_exists("b/a/p"));
    assert!(!at.dir_exists("b/c"));
    assert!(!at.dir_exists("b/d"));
}

#[cfg(feature = "chmod")]
#[test]
fn test_prompt_write_protected_yes() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file_1 = "test_rm_prompt_write_protected_1";

    at.touch(file_1);

    scene.ccmd("chmod").arg("0").arg(file_1).succeeds();

    scene
        .ucmd()
        .arg("---presume-input-tty")
        .arg(file_1)
        .pipe_in("y")
        .succeeds()
        .stderr_contains("rm: remove write-protected regular empty file");
    assert!(!at.file_exists(file_1));
}

#[cfg(feature = "chmod")]
#[test]
fn test_prompt_write_protected_no() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let file_2 = "test_rm_prompt_write_protected_2";

    at.touch(file_2);

    scene.ccmd("chmod").arg("0").arg(file_2).succeeds();

    scene
        .ucmd()
        .arg("---presume-input-tty")
        .arg(file_2)
        .pipe_in("n")
        .succeeds()
        .stderr_contains("rm: remove write-protected regular empty file");
    assert!(at.file_exists(file_2));
}

#[cfg(feature = "chmod")]
#[test]
fn test_remove_inaccessible_dir() {
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    let dir_1 = "test_rm_protected";

    at.mkdir(dir_1);

    scene.ccmd("chmod").arg("0").arg(dir_1).succeeds();

    scene.ucmd().arg("-rf").arg(dir_1).succeeds();
    assert!(!at.dir_exists(dir_1));
}

#[test]
#[cfg(not(windows))]
fn test_current_or_parent_dir_rm4() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");

    let file_1 = "file1";
    let file_2 = "d/file2";

    at.touch(file_1);
    at.touch(file_2);

    let answers = [
        "rm: refusing to remove '.' or '..' directory: skipping 'd/.'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd/./'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd/./'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd/..'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd/../'",
        "rm: refusing to remove '.' or '..' directory: skipping '.'",
        "rm: refusing to remove '.' or '..' directory: skipping './'",
        "rm: refusing to remove '.' or '..' directory: skipping '../'",
        "rm: refusing to remove '.' or '..' directory: skipping '..'",
    ];
    let std_err_str = ts
        .ucmd()
        .arg("-rf")
        .arg("d/.")
        .arg("d/./")
        .arg("d/.////")
        .arg("d/..")
        .arg("d/../")
        .arg(".")
        .arg("./")
        .arg("../")
        .arg("..")
        .fails()
        .stderr_move_str();

    for (idx, line) in std_err_str.lines().enumerate() {
        assert_eq!(line, answers[idx]);
    }
    // checks that no file was silently removed
    assert!(at.dir_exists("d"));
    assert!(at.file_exists(file_1));
    assert!(at.file_exists(file_2));
}

#[test]
#[cfg(not(windows))]
fn test_current_or_parent_dir_missing_parent() {
    let ts = TestScenario::new(util_name!());

    ts.ucmd()
        .arg("missing/..")
        .fails()
        .stderr_only("rm: refusing to remove '.' or '..' directory: skipping 'missing/..'\n");
}

#[test]
#[cfg(windows)]
fn test_current_or_parent_dir_rm4_windows() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("d");

    let file_1 = "file1";
    let file_2 = "d/file2";

    at.touch(file_1);
    at.touch(file_2);

    let answers = [
        "rm: refusing to remove '.' or '..' directory: skipping 'd\\.'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd\\.\\'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd\\.\\'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd\\..'",
        "rm: refusing to remove '.' or '..' directory: skipping 'd\\..\\'",
        "rm: refusing to remove '.' or '..' directory: skipping '.'",
        "rm: refusing to remove '.' or '..' directory: skipping '.\\'",
        "rm: refusing to remove '.' or '..' directory: skipping '..'",
        "rm: refusing to remove '.' or '..' directory: skipping '..\\'",
    ];
    let std_err_str = ts
        .ucmd()
        .arg("-rf")
        .arg("d\\.")
        .arg("d\\.\\")
        .arg("d\\.\\\\\\\\")
        .arg("d\\..")
        .arg("d\\..\\")
        .arg(".")
        .arg(".\\")
        .arg("..")
        .arg("..\\")
        .fails()
        .stderr_move_str();

    for (idx, line) in std_err_str.lines().enumerate() {
        assert_eq!(line, answers[idx]);
    }

    // checks that no file was silently removed
    assert!(at.dir_exists("d"));
    assert!(at.file_exists(file_1));
    assert!(at.file_exists(file_2));
}

#[test]
#[cfg(not(windows))]
fn test_fifo_removal() {
    use std::time::Duration;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;
    at.mkfifo("some_fifo");

    scene
        .ucmd()
        .arg("some_fifo")
        .timeout(Duration::from_secs(2))
        .succeeds();
}

#[test]
fn test_uchild_when_run_no_wait_with_a_blocking_command() {
    let ts = TestScenario::new("rm");
    let at = &ts.fixtures;

    at.mkdir("a");
    at.touch("a/empty");

    #[cfg(target_vendor = "apple")]
    let delay: u64 = 2000;
    #[cfg(not(target_vendor = "apple"))]
    let delay: u64 = 1000;

    let yes = if cfg!(windows) { "y\r\n" } else { "y\n" };

    let mut child = ts
        .ucmd()
        .set_stdin(Stdio::piped())
        .stderr_to_stdout()
        .args(&["-riv", "a"])
        .run_no_wait();
    child
        .make_assertion_with_delay(delay)
        .is_alive()
        .with_current_output()
        .stdout_is("rm: descend into directory 'a'? ");

    #[cfg(windows)]
    let expected = "rm: descend into directory 'a'? \
                    rm: remove regular empty file 'a\\empty'? ";
    #[cfg(unix)]
    let expected = "rm: descend into directory 'a'? \
                    rm: remove regular empty file 'a/empty'? ";
    child.write_in(yes);
    child
        .make_assertion_with_delay(delay)
        .is_alive()
        .with_all_output()
        .stdout_is(expected);

    #[cfg(windows)]
    let expected = "removed 'a\\empty'\nrm: remove directory 'a'? ";
    #[cfg(unix)]
    let expected = "removed 'a/empty'\nrm: remove directory 'a'? ";

    child
        .write_in(yes)
        .make_assertion_with_delay(delay)
        .is_alive()
        .with_exact_output(44, 0)
        .stdout_only(expected);

    let expected = "removed directory 'a'\n";

    child.write_in(yes);
    child.wait().unwrap().stdout_only(expected).success();
}

#[test]
fn test_recursive_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("a/b");
    #[cfg(windows)]
    let expected =
        "rm: descend into directory 'a'? rm: remove directory 'a\\b'? rm: remove directory 'a'? ";
    #[cfg(not(windows))]
    let expected =
        "rm: descend into directory 'a'? rm: remove directory 'a/b'? rm: remove directory 'a'? ";
    ucmd.args(&["-i", "-r", "a"])
        .pipe_in("y\ny\ny\n")
        .succeeds()
        .stderr_only(expected);
    assert!(!at.dir_exists("a/b"));
    assert!(!at.dir_exists("a"));
}

// Avoid an infinite recursion due to a symbolic link to the current directory.
#[test]
fn test_recursive_symlink_loop() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("d");
    at.relative_symlink_file(".", "d/link");
    #[cfg(windows)]
    let expected = "rm: descend into directory 'd'? rm: remove symbolic link 'd\\link'? rm: remove directory 'd'? ";
    #[cfg(not(windows))]
    let expected = "rm: descend into directory 'd'? rm: remove symbolic link 'd/link'? rm: remove directory 'd'? ";
    ucmd.args(&["-i", "-r", "d"])
        .pipe_in("y\ny\ny\n")
        .succeeds()
        .stderr_only(expected);
    assert!(!at.symlink_exists("d/link"));
    assert!(!at.dir_exists("d"));
}

#[cfg(not(windows))]
#[test]
fn test_only_first_error_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("a/b");
    at.touch("a/b/file");
    // Make the inner directory not writable.
    at.set_mode("a/b", 0o0555);

    // To match the behavior of GNU `rm`, print an error message for
    // the file in the non-writable directory, but don't print the
    // error messages that would have appeared when trying to remove
    // the directories containing the file.
    ucmd.args(&["-r", "-f", "a"])
        .fails()
        .stderr_only("rm: cannot remove 'a/b/file': Permission denied\n");
    assert!(at.file_exists("a/b/file"));
    assert!(at.dir_exists("a/b"));
    assert!(at.dir_exists("a"));
}

#[cfg(not(windows))]
#[test]
fn test_unreadable_and_nonempty_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("a/b");
    at.set_mode("a", 0o0333);

    ucmd.args(&["-r", "-f", "a"])
        .fails()
        .stderr_only("rm: cannot remove 'a': Permission denied\n");
    assert!(at.dir_exists("a/b"));
    assert!(at.dir_exists("a"));
}

#[cfg(not(windows))]
#[test]
fn test_recursive_remove_unreadable_subdir() {
    // Regression test for https://github.com/uutils/coreutils/issues/10966
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir_all("foo/bar");
    at.touch("foo/bar/baz");
    at.set_mode("foo/bar", 0o0000);

    let result = ucmd.args(&["-r", "-f", "foo"]).fails();
    result.stderr_contains("Permission denied");
    result.stderr_contains("foo/bar");

    at.set_mode("foo/bar", 0o0755);
}

#[cfg(not(windows))]
#[test]
fn test_inaccessible_dir() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.set_mode("dir", 0o0333);
    ucmd.args(&["-d", "dir"]).succeeds().no_output();
    assert!(!at.dir_exists("dir"));
}

#[cfg(not(windows))]
#[test]
fn test_inaccessible_dir_nonempty() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.touch("dir/f");
    at.set_mode("dir", 0o0333);
    ucmd.args(&["-d", "dir"])
        .fails()
        .stderr_only("rm: cannot remove 'dir': Directory not empty\n");
    assert!(at.file_exists("dir/f"));
    assert!(at.dir_exists("dir"));
}

#[cfg(not(windows))]
#[test]
fn test_inaccessible_dir_interactive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("dir");
    at.set_mode("dir", 0);
    ucmd.args(&["-i", "-d", "dir"])
        .pipe_in("y\n")
        .succeeds()
        .stderr_only("rm: attempt removal of inaccessible directory 'dir'? ");
    assert!(!at.dir_exists("dir"));
}

#[cfg(not(windows))]
#[test]
fn test_inaccessible_dir_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();
    at.mkdir("a");
    at.mkdir("a/unreadable");
    at.set_mode("a/unreadable", 0o0333);
    ucmd.args(&["-r", "-f", "a"]).succeeds().no_output();
    assert!(!at.dir_exists("a/unreadable"));
    assert!(!at.dir_exists("a"));
}

#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
#[cfg(target_os = "linux")]
fn test_non_utf8_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create a test file with non-UTF-8 bytes in the name
    let non_utf8_bytes = b"test_\xFF\xFE.txt";
    let non_utf8_name = OsStr::from_bytes(non_utf8_bytes);

    // Create the actual file
    at.touch(non_utf8_name);
    assert!(at.file_exists(non_utf8_name));

    // Test that rm handles non-UTF-8 file names without crashing
    scene.ucmd().arg(non_utf8_name).succeeds();

    // The file should be removed
    assert!(!at.file_exists(non_utf8_name));

    // Test with directory
    let non_utf8_dir_bytes = b"test_dir_\xFF\xFE";
    let non_utf8_dir_name = OsStr::from_bytes(non_utf8_dir_bytes);

    at.mkdir(non_utf8_dir_name);
    assert!(at.dir_exists(non_utf8_dir_name));

    scene.ucmd().args(&["-r"]).arg(non_utf8_dir_name).succeeds();

    assert!(!at.dir_exists(non_utf8_dir_name));
}

#[test]
#[cfg(target_os = "linux")]
fn test_rm_recursive_long_path_safe_traversal() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    let mut deep_path = String::from("rm_deep");
    at.mkdir(&deep_path);

    for i in 0..12 {
        let long_dir_name = format!("{}{i}", "z".repeat(80));
        deep_path = format!("{deep_path}/{long_dir_name}");
        at.mkdir_all(&deep_path);
    }

    at.write("rm_deep/test1.txt", "content1");
    at.write(format!("{deep_path}/test2.txt"), "content2");

    ts.ucmd().arg("-rf").arg("rm_deep").succeeds();

    // Verify the directory is completely removed
    assert!(!at.dir_exists("rm_deep"));
}

/// A hierarchy thousands of levels deep used to make `rm -r` recurse until the
/// stack ran out, which killed it with SIGSEGV and left the tree in place.
///
/// Linux only: building and removing 32768 levels is slow enough elsewhere to
/// run out of patience before it runs out of stack, and should the removal
/// fail, tearing the tree down again falls to `fs::remove_dir_all`, whose own
/// recursion then overflows the test harness's stack.
#[test]
#[cfg(all(target_os = "linux", not(wasi_runner)))]
fn test_rm_recursive_very_deep_hierarchy() {
    const DEPTH: u32 = 32 * 1024;

    use std::time::Duration;

    use rustix::fs::{CWD, Mode, OFlags, mkdirat, openat};
    use rustix::io::Errno;

    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    // The path of the deepest directory is far longer than PATH_MAX, so it has
    // to be built one level at a time with openat/mkdirat.
    at.mkdir("deep");
    let flags = OFlags::RDONLY | OFlags::DIRECTORY;
    let mut fd = openat(CWD, at.plus("deep"), flags, Mode::empty()).unwrap();
    // The recursion only ran out of stack around 5000 levels unoptimized and
    // 20000 optimized, so a shallower tree would not test anything. Some
    // filesystems resolve the whole path internally and refuse to go past
    // PATH_MAX, which caps the depth near 2000: there is nothing to test on
    // those, so give up rather than pretend.
    let mut depth = 0;
    while depth < DEPTH {
        match mkdirat(&fd, "a", Mode::from_bits_truncate(0o755)) {
            Ok(()) => {}
            Err(Errno::NAMETOOLONG) => break,
            Err(e) => panic!("mkdirat at depth {depth} failed: {e}"),
        }
        fd = match openat(&fd, "a", flags, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NAMETOOLONG) => break,
            Err(e) => panic!("openat at depth {depth} failed: {e}"),
        };
        depth += 1;
    }

    // Release the deepest descriptor, so nothing holds the tree open while rm
    // walks it.
    drop(fd);

    if depth < DEPTH {
        println!("this filesystem stops nesting at {depth} levels; skipping");
        // Still tear the tree down here: the harness cleanup recurses too.
        ts.ucmd()
            .arg("-rf")
            .arg("deep")
            .timeout(Duration::from_secs(240))
            .succeeds();
        return;
    }

    // 32768 levels are 65536 metadata operations; the default 30s is not much
    // once the binary under test is built with coverage instrumentation.
    ts.ucmd()
        .arg("-rf")
        .arg("deep")
        .timeout(Duration::from_secs(240))
        .succeeds()
        .no_output();

    assert!(!at.dir_exists("deep"));
}

#[cfg(all(not(windows), feature = "chmod"))]
#[test]
fn test_rm_directory_not_executable() {
    // Test removing files with specific permission scenarios
    // Exercise code paths when directories have no execute permission
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create directory structure: a/0, a/1/2, a/2, a/3, b/3
    at.mkdir_all("a/0");
    at.mkdir_all("a/1/2");
    at.mkdir("a/2");
    at.mkdir("a/3");
    at.mkdir_all("b/3");

    // Remove execute permission from a/1 and b
    scene.ccmd("chmod").arg("u-x").arg("a/1").succeeds();
    scene.ccmd("chmod").arg("u-x").arg("b").succeeds();

    // Try to remove both directories recursively - this should fail
    let result = scene.ucmd().args(&["-rf", "a", "b"]).fails();

    // Check for expected error messages
    // When directories don't have execute permission, we get "Permission denied"
    // when trying to access subdirectories
    let stderr = result.stderr_str();
    assert!(stderr.contains("rm: cannot remove 'a/1/2': Permission denied"));
    assert!(stderr.contains("rm: cannot remove 'b/3': Permission denied"));

    // Check which directories still exist
    assert!(!at.dir_exists("a/0")); // Should be removed
    assert!(at.dir_exists("a/1")); // Should still exist (no execute permission)
    assert!(!at.dir_exists("a/2")); // Should be removed
    assert!(!at.dir_exists("a/3")); // Should be removed

    // Restore execute permission to check b/3
    scene.ccmd("chmod").arg("u+x").arg("b").succeeds();
    assert!(at.dir_exists("b/3")); // Should still exist
}

#[cfg(all(not(windows), feature = "chmod"))]
#[test]
fn test_rm_directory_not_writable() {
    // Test basic recursive removal
    // Exercise code paths when directories have no write permission
    let scene = TestScenario::new(util_name!());
    let at = &scene.fixtures;

    // Create directory structure: b/a/p, b/c, b/d
    at.mkdir_all("b/a/p");
    at.mkdir("b/c");
    at.mkdir("b/d");

    // Remove write permission from b/a
    scene.ccmd("chmod").arg("ug-w").arg("b/a").succeeds();

    // Try to remove b recursively - this should fail
    let result = scene.ucmd().args(&["-rf", "b"]).fails();

    // Check for expected error message
    // When the parent directory (b/a) doesn't have write permission,
    // we get "Permission denied" when trying to remove the subdirectory.
    // The error tracking must be correct so we don't attempt to remove the parent
    // directory after child failure (which would produce extra "Directory not empty" errors).
    result.stderr_only("rm: cannot remove 'b/a/p': Permission denied\n");

    // Check which directories still exist
    assert!(at.dir_exists("b/a/p")); // Should still exist (parent not writable)
    assert!(!at.dir_exists("b/c")); // Should be removed
    assert!(!at.dir_exists("b/d")); // Should be removed
}

#[test]
fn test_progress_flag_short() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_rm_progress_file";

    at.touch(file);

    // Test that -g flag is accepted
    ucmd.arg("-g").arg(file).succeeds();

    assert!(!at.file_exists(file));
}

#[test]
fn test_progress_flag_long() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_rm_progress_file";

    at.touch(file);

    // Test that --progress flag is accepted
    ucmd.arg("--progress").arg(file).succeeds();

    assert!(!at.file_exists(file));
}

#[test]
fn test_progress_with_recursive() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.mkdir("test_dir");
    at.touch("test_dir/file1");
    at.touch("test_dir/file2");
    at.mkdir("test_dir/subdir");
    at.touch("test_dir/subdir/file3");

    // Test progress with recursive removal
    ucmd.arg("-rg").arg("test_dir").succeeds();

    assert!(!at.dir_exists("test_dir"));
}

#[test]
fn test_progress_with_verbose() {
    let (at, mut ucmd) = at_and_ucmd!();
    let file = "test_rm_progress_verbose_file";

    at.touch(file);

    // Test that progress and verbose work together
    ucmd.arg("-gv").arg(file).succeeds().stdout_contains(file);

    assert!(!at.file_exists(file));
}

#[test]
fn test_progress_no_output_on_error() {
    let nonexistent_file = "this_file_does_not_exist";

    // Test that progress bar is not shown when file doesn't exist
    new_ucmd!()
        .arg("--progress")
        .arg(nonexistent_file)
        .fails()
        .stderr_contains("cannot remove")
        .stderr_contains("No such file or directory");
}

#[test]
fn no_preserve_root_may_not_be_abbreviated() {
    let (at, _ucmd) = at_and_ucmd!();
    let file = "test_file_123";

    at.touch(file);

    for arg in ["--n", "--no-pre", "--no-preserve-ro"] {
        new_ucmd!()
            .arg(arg)
            .arg(file)
            .fails()
            .stderr_contains("you may not abbreviate the --no-preserve-root option");
    }

    assert!(at.file_exists(file));
}

#[cfg(unix)]
#[test]
fn test_symlink_to_readonly_no_prompt() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("foo");
    at.set_mode("foo", 0o444);
    at.symlink_file("foo", "bar");

    ucmd.arg("---presume-input-tty")
        .arg("bar")
        .succeeds()
        .no_stderr();

    assert!(!at.symlink_exists("bar"));
}

/// Test that --preserve-root properly detects symlinks pointing to root.
#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
#[cfg(unix)]
fn test_preserve_root_symlink_to_root() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create a symlink pointing to the root directory
    at.symlink_dir("/", "rootlink");

    // Attempting to recursively delete through this symlink should fail
    // because it resolves to the same device/inode as "/"
    ucmd.arg("-rf")
        .arg("--preserve-root")
        .arg("rootlink/")
        .fails()
        .stderr_contains("it is dangerous to operate recursively on")
        .stderr_contains("(same as '/')");

    // The symlink itself should still exist (we didn't delete it)
    assert!(at.symlink_exists("rootlink"));
}

/// Test that the "same as '/'" error escapes control characters in the name.
#[uutests::wasi_ignore(GuestRootPathResolution)]
#[cfg(unix)]
#[test]
fn test_preserve_root_symlink_to_root_escapes_name() {
    let (at, mut ucmd) = at_and_ucmd!();

    at.symlink_dir("/", "root\x1blink");

    ucmd.arg("-rf")
        .arg("--preserve-root")
        .arg("root\x1blink/")
        .fails()
        .stderr_contains("recursively on $'root\\x1Blink/' (same as '/')")
        .stderr_does_not_contain("\x1b");
}

/// Test that --preserve-root properly detects nested symlinks pointing to root.
#[uutests::wasi_ignore(GuestRootPathResolution)]
#[test]
#[cfg(unix)]
fn test_preserve_root_nested_symlink_to_root() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create a symlink pointing to the root directory
    at.symlink_dir("/", "rootlink");
    // Create another symlink pointing to the first symlink
    at.symlink_dir("rootlink", "rootlink2");

    // Attempting to recursively delete through nested symlinks should also fail
    ucmd.arg("-rf")
        .arg("--preserve-root")
        .arg("rootlink2/")
        .fails()
        .stderr_contains("it is dangerous to operate recursively on")
        .stderr_contains("(same as '/')");
}

/// Test that removing the symlink itself (not the target) still works.
#[cfg(unix)]
#[test]
fn test_preserve_root_symlink_removal_without_trailing_slash() {
    let (at, mut ucmd) = at_and_ucmd!();

    // Create a symlink pointing to the root directory
    at.symlink_dir("/", "rootlink");

    // Removing the symlink itself (without trailing slash) should succeed
    // because we're removing the link, not traversing through it
    ucmd.arg("--preserve-root").arg("rootlink").succeeds();

    assert!(!at.symlink_exists("rootlink"));
}

/// `--preserve-root` must refuse a bind mount of `/`.
///
/// A bind mount of `/` is an ordinary directory - not a symlink, not a cycle -
/// so `canonicalize()` yields the mountpoint and every name-based check waves it
/// through. Only `(st_dev, st_ino)` identifies it, and that is what the failsafe
/// compares.
///
/// The mount is of the real root, so nothing here may be able to delete anything
/// even with the guard gone: `-i` reads stdin at EOF and so answers "no" to the
/// first "descend into directory?" prompt, before any unlink. **Never make this
/// `-rf`.** The mount itself lives in a throwaway user + mount namespace.
#[cfg(all(target_os = "linux", not(wasi_runner)))]
#[test]
fn test_preserve_root_bind_mount_of_root() {
    use std::process::Command;
    if !uutests::util::unshare_mountable() {
        println!("TEST SKIPPED: no unprivileged mount namespace available");
        return;
    }
    let ts = TestScenario::new(util_name!());

    // Mount point lives in this test's own temp dir, so parallel runs cannot
    // collide and it goes away with the scenario.
    let mount_point = ts.fixtures.plus_as_string("rootbind");

    // `mount --bind /` is refused inside a user namespace because of locked
    // submounts; --make-rprivate + --rbind produces the same (st_dev, st_ino).
    // The mount setup can still be blocked (e.g. `mount(2)` denied in a cross
    // container even though `unshare` starts); if it fails, exit 99 so the test
    // skips instead of failing for the wrong reason.
    let script = format!(
        "mkdir -p {mp}
         {{ mount --make-rprivate / && mount --rbind / {mp}; }} \
             || {{ echo MOUNT_SETUP_FAILED >&2; exit 99; }}
         exec {bin} rm -ri --preserve-root {mp} < /dev/null",
        mp = shell_quote(&mount_point),
        bin = shell_quote(&ts.bin_path.to_string_lossy())
    );
    let output = Command::new("unshare")
        .args(["--user", "--map-root-user", "--mount", "sh", "-c", &script])
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("LANGUAGE", "C")
        .output()
        .expect("failed to spawn unshare");

    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.code() == Some(99) || stderr.contains("MOUNT_SETUP_FAILED") {
        println!("TEST SKIPPED: could not set up a bind mount in the namespace: {stderr}");
        return;
    }
    assert!(
        stderr.contains("it is dangerous to operate recursively on")
            && stderr.contains("(same as '/')"),
        "--preserve-root did not refuse a bind mount of /: {stderr}"
    );
    assert!(!output.status.success());
}

/// Wrap `s` in single quotes for `sh -c`, escaping any single quote in it.
#[cfg(target_os = "linux")]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Test that literal "/" is still properly protected.
#[test]
fn test_preserve_root_literal_root() {
    new_ucmd!()
        .arg("-rf")
        .arg("--preserve-root")
        .arg("/")
        .fails()
        .stderr_contains("it is dangerous to operate recursively on '/'")
        .stderr_contains("use --no-preserve-root to override this failsafe");
}

/// The last of `--no-preserve-root` and `--preserve-root` wins. With `-i`, a
/// failure to protect '/' shows up as a prompt answered "n", not a removal.
#[rstest]
#[case::preserve(&["--no-preserve-root", "--preserve-root"])]
#[case::preserve_all(&["--no-preserve-root", "--preserve-root=all"])]
#[case::abbreviated(&["--no-preserve-root", "--pres"])]
#[case::abbreviated_all(&["--no-preserve-root", "--pre=all"])]
#[case::preserve_again(&["--preserve-root", "--no-preserve-root", "--preserve-root"])]
fn test_preserve_root_after_no_preserve_root(#[case] args: &[&str]) {
    new_ucmd!()
        .arg("-ri")
        .args(args)
        .arg("/")
        .pipe_in("n\n")
        .ignore_stdin_write_error()
        .fails()
        .stderr_contains("it is dangerous to operate recursively on '/'");
}

/// `rm -rf / --no-preserve-root` must get past the failsafe. `strace` fakes the
/// removals and sends SIGINT on the first one, so nothing is deleted.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn test_no_preserve_root_literal_root() {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;

    // One expression: separate `-e inject=` options for the same syscalls
    // override each other instead of combining.
    const INJECT: [&str; 4] = [
        "-o",
        "/dev/null",
        "-e",
        "inject=unlink,unlinkat,rmdir:retval=0:signal=SIGINT",
    ];

    // As root a failed injection could really wipe the system, so never run.
    if rustix::process::getuid().is_root() {
        eprintln!("TEST SKIPPED: refusing to run `rm -rf /` as root");
        return;
    }

    let ts = TestScenario::new(util_name!());
    let bin = ts.bin_path.to_string_lossy().into_owned();

    // Probe: the injection must stop `rm -r a` (unlinkat, as below) with SIGINT
    // and leave a/b in place, else skip.
    ts.fixtures.mkdir("a");
    ts.fixtures.touch("a/b");
    let probe = Command::new("strace")
        .args(INJECT)
        .args([&bin, "rm", "-r", &ts.fixtures.plus_as_string("a")])
        .status();
    if !probe.is_ok_and(|s| s.signal() == Some(libc::SIGINT)) || !ts.fixtures.file_exists("a/b") {
        eprintln!("TEST SKIPPED: strace syscall injection is not available");
        return;
    }

    let output = Command::new("strace")
        .args(INJECT)
        .args([&bin, "rm", "-rf", "/", "--no-preserve-root"])
        .output()
        .expect("failed to spawn strace");

    // A refusal exits 1; SIGINT means rm reached its first (faked) removal.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.signal(), Some(libc::SIGINT), "{stderr}");
}

// Regression tests for Issue #9749: rm -rf ./ and variants silently delete
// current directory contents

/// Test edge cases for dot/dotdot protection with multiple slashes
#[test]
#[cfg(not(windows))]
fn test_dot_protection_multiple_slashes() {
    // Test various patterns with multiple slashes - each in a fresh scenario
    let test_cases = ["./", ".//", ".///", ".//./", "../", "..//", "..//../"];

    for case in &test_cases {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;

        at.mkdir("d");
        at.touch("file1");
        at.touch("d/file2");

        let result = ts.ucmd().arg("-rf").arg(case).fails();

        // Verify error message - either dot protection or root protection
        // depending on temp directory structure
        let stderr = result.stderr_str();
        assert!(
            stderr.contains("refusing to remove") || stderr.contains("dangerous to operate"),
            "Expected error message for rm -rf {case}, got: {stderr}"
        );

        // CRITICAL: Verify no files were silently deleted (the #9749 bug)
        assert!(
            at.dir_exists("d"),
            "Directory 'd' should exist after rm -rf {case}"
        );
        assert!(
            at.file_exists("file1"),
            "file1 should exist after rm -rf {case}"
        );
        assert!(
            at.file_exists("d/file2"),
            "d/file2 should exist after rm -rf {case}"
        );
    }
}

/// Test dot/dotdot protection in deeply nested paths
#[test]
#[cfg(not(windows))]
fn test_dot_protection_nested_paths() {
    let test_cases = [
        "a/b/c/.",
        "a/b/c/./",
        "a/b/c/..",
        "a/b/c/../",
        "a/b/.",
        "a/b/../",
    ];

    for case in &test_cases {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;

        at.mkdir_all("a/b/c");
        at.touch("a/b/c/file");
        at.touch("rootfile");

        let result = ts.ucmd().arg("-rf").arg(case).fails();
        result.stderr_contains("refusing to remove");

        // Verify structure is intact
        assert!(
            at.dir_exists("a/b/c"),
            "a/b/c should exist after rm -rf {case}"
        );
        assert!(
            at.file_exists("a/b/c/file"),
            "a/b/c/file should exist after rm -rf {case}"
        );
        assert!(
            at.file_exists("rootfile"),
            "rootfile should exist after rm -rf {case}"
        );
    }
}

/// Test that normal files/directories with dots in names are NOT protected
#[test]
fn test_normal_files_with_dots_not_protected() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.touch(".hidden");
    at.touch("..double_hidden");
    at.touch("file.txt");
    at.mkdir("dir.with.dots");
    at.touch("dir.with.dots/file");

    // These should succeed (not be blocked)
    ts.ucmd().arg("-f").arg(".hidden").succeeds();
    ts.ucmd().arg("-f").arg("..double_hidden").succeeds();
    ts.ucmd().arg("-f").arg("file.txt").succeeds();
    ts.ucmd().arg("-rf").arg("dir.with.dots").succeeds();

    assert!(!at.file_exists(".hidden"));
    assert!(!at.file_exists("..double_hidden"));
    assert!(!at.file_exists("file.txt"));
    assert!(!at.dir_exists("dir.with.dots"));
}

/// Test mixed valid and invalid arguments
///
/// When rm encounters a dot/directory protection error, it should:
/// 1. Process arguments in order
/// 2. Continue with remaining arguments after reporting the error
/// 3. Report the error
#[test]
#[cfg(not(windows))]
fn test_mixed_valid_and_dot_arguments() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("deleteme");
    at.touch("deleteme/file");
    at.mkdir("d"); // Create directory for dot test
    at.touch("keepme");

    let result = ts
        .ucmd()
        .arg("-rf")
        .arg("deleteme")
        .arg("d/.") // This should be refused (in a subdir)
        .arg("keepme")
        .fails();

    // Should have deleted deleteme
    assert!(!at.dir_exists("deleteme"));

    // Should have refused to remove d/.
    result.stderr_contains("refusing to remove");

    // keepme should also be deleted (rm continues after errors)
    assert!(!at.file_exists("keepme"));
}

/// Test Windows-specific edge cases
#[test]
#[cfg(windows)]
fn test_dot_protection_windows_edge_cases() {
    // Test Windows backslash patterns - each in a fresh scenario
    let test_cases = [".\\", ".\\\\", "..\\", "..\\\\", "d\\.\\", "d\\..\\"];

    for case in &test_cases {
        let ts = TestScenario::new(util_name!());
        let at = &ts.fixtures;

        at.mkdir("d");
        at.touch("file1");
        at.touch("d\\file2");

        let result = ts.ucmd().arg("-rf").arg(case).fails();
        result.stderr_contains("refusing to remove");

        // Verify no files were deleted
        assert!(
            at.dir_exists("d"),
            "Directory 'd' should exist after rm -rf {case}",
        );
        assert!(
            at.file_exists("file1"),
            "file1 should exist after rm -rf {case}",
        );
    }
}

/// Test symlink targets that resolve to . or ..
///
/// Note: Symlinks to . or .. are handled differently than direct paths.
/// The symlink itself is removed, but the target (current/parent dir) is not.
/// This test verifies symlinks can be removed without affecting the actual directories.
#[cfg(unix)]
#[test]
fn test_symlink_to_dot_protection() {
    let ts = TestScenario::new(util_name!());
    let at = &ts.fixtures;

    at.mkdir("subdir");
    at.touch("subdir/file");
    at.touch("topfile");

    // Create symlinks pointing to . and ..
    at.symlink_dir(".", "subdir/dot_link");
    at.symlink_dir("..", "subdir/dotdot_link");

    // Remove the symlinks themselves (without trailing slash they are just links)
    ts.ucmd().arg("-f").arg("subdir/dot_link").succeeds();
    ts.ucmd().arg("-f").arg("subdir/dotdot_link").succeeds();

    // Verify symlinks are gone but directories still exist
    assert!(!at.symlink_exists("subdir/dot_link"));
    assert!(!at.symlink_exists("subdir/dotdot_link"));
    assert!(at.dir_exists("subdir"));
    assert!(at.file_exists("subdir/file"));
    assert!(at.file_exists("topfile"));
}

#[test]
fn test_dash_hint_shown_for_existing_dash_file() {
    // A dash-prefixed name that exists is parsed as an option; rm should point
    // the user at the `./` workaround instead of silently failing.
    let (at, mut ucmd) = at_and_ucmd!();

    at.touch("-z");
    let result = ucmd.arg("-z").fails_with_code(1);
    result.stderr_contains("./-z' to remove the file '-z'.");
    result.stderr_contains("--help' for more information.");
    assert!(at.file_exists("-z"));
}

#[test]
fn test_dash_hint_absent_without_matching_file() {
    // When no such file is on disk there is nothing to suggest, so the hint
    // line must be omitted entirely.
    new_ucmd!()
        .arg("-q")
        .fails_with_code(1)
        .stderr_does_not_contain("to remove the file");
}

#[cfg(unix)]
#[test]
fn test_dash_hint_is_shell_escaped() {
    // Awkward characters in the name (here a tab and a quote) must be escaped so
    // the printed command can be pasted into a shell verbatim.
    let (at, mut ucmd) = at_and_ucmd!();

    let name = "-a\tb'c";
    at.touch(name);
    ucmd.arg(name)
        .fails_with_code(1)
        .stderr_contains("./'-a'$'\\t''b'\\''c'' to remove the file '-a'$'\\t''b'\\''c'.");
}

#[test]
fn test_dash_hint_preserves_scanner_error_and_checks_all_arguments() {
    for (args, file, diagnostic) in [
        (
            vec!["--unknown", "--help"],
            "--help",
            "unrecognized option '--unknown'",
        ),
        (
            vec!["--unknown", "--version"],
            "--version",
            "unrecognized option '--unknown'",
        ),
        (
            vec!["-f", "--unknown"],
            "-f",
            "unrecognized option '--unknown'",
        ),
        (
            vec!["--unknown", "-f"],
            "-f",
            "unrecognized option '--unknown'",
        ),
        (
            vec!["--help=bad", "--help"],
            "--help",
            "option '--help' doesn't allow an argument",
        ),
        (
            vec!["--=x", "--help"],
            "--help",
            "is ambiguous; possibilities:",
        ),
        (vec!["-z"], "-z", "invalid option -- 'z'"),
        (vec!["file", "-fvz"], "-fvz", "invalid option -- 'z'"),
    ] {
        let (at, mut command) = at_and_ucmd!();
        at.touch(file);
        let result = command.args(&args).fails_with_code(1);
        result.no_stdout();
        result.stderr_contains(diagnostic);
        result.stderr_contains(format!("./{file}' to remove the file '{file}'."));
        assert_eq!(result.stderr_str().matches(diagnostic).count(), 1);
        assert_eq!(
            result.stderr_str().matches("for more information.").count(),
            1
        );
        assert!(at.file_exists(file));
    }
}

#[test]
fn test_dash_hint_does_not_replace_invalid_value_error() {
    let (at, mut command) = at_and_ucmd!();
    at.touch("--help");
    command
        .args(&["--interactive=bad", "--help"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("invalid argument 'bad' for '--interactive'")
        .stderr_does_not_contain("to remove the file");
    assert!(at.file_exists("--help"));
}

#[cfg(all(unix, not(target_vendor = "apple")))] // Apple filesystems require UTF-8 names.
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_dash_hint_finds_non_utf8_filename_after_error() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let (at, mut command) = at_and_ucmd!();
    let file = OsStr::from_bytes(b"--\xff");
    at.touch(file);
    command
        .arg("--unknown")
        .arg(file)
        .fails_with_code(1)
        .no_stdout()
        .stderr_contains("unrecognized option '--unknown'")
        .stderr_contains("to remove the file")
        .stderr_does_not_contain("\u{fffd}");
    assert!(at.file_exists(file));
}

#[cfg(all(feature = "feat_diagnostics", not(wasi_runner)))]
#[test]
fn test_dash_hint_preserves_rich_scanner_diagnostic() {
    let (at, mut command) = at_and_ucmd!();
    at.touch("--help");
    let result = command
        .env("UUTILS_DIAG", "always")
        .args(&["--unknown", "--help"])
        .fails_with_code(1);
    result.no_stdout();
    result.stderr_contains("unrecognized option '--unknown'");
    result.stderr_contains("./--help' to remove the file '--help'.");
    result.stderr_contains("╭─[");
    assert_eq!(
        result.stderr_str().matches("unrecognized option").count(),
        1
    );
    assert_eq!(
        result.stderr_str().matches("for more information.").count(),
        1
    );
    assert!(at.file_exists("--help"));
}

#[test]
fn test_parser_force_and_interactive_order() {
    // Each case gets its own temporary directory; refusing the prompt must
    // retain the file when the last applicable option requests interaction.
    for (options, removed) in [
        (vec!["-fi"], false),
        (vec!["-if"], true),
        (vec!["-fI"], false),
        (vec!["-If"], true),
        (vec!["-ifI"], false),
        (vec!["-Iif"], true),
        (vec!["-f", "--interactive=always"], false),
        (vec!["--interactive=always", "-f"], true),
        (vec!["-f", "--interactive=once"], false),
        (vec!["--interactive=once", "-f"], true),
        (vec!["-i", "--interactive=never"], true),
    ] {
        let (at, mut command) = at_and_ucmd!();
        at.mkdir("tree");
        at.touch("tree/file");
        command
            .args(&options)
            .args(&["-r", "tree"])
            .pipe_in("n\n")
            .ignore_stdin_write_error()
            .timeout(std::time::Duration::from_secs(5))
            .succeeds();
        assert_eq!(!at.dir_exists("tree"), removed, "{options:?}");
        if !removed {
            assert!(at.file_exists("tree/file"), "{options:?}");
        }
    }
}

#[test]
fn test_parser_force_missing_file_order() {
    for options in [
        &["-fi"][..],
        &["-fI"],
        &["-f", "--interactive=always"],
        &["-f", "--interactive=once"],
    ] {
        new_ucmd!()
            .args(options)
            .arg("missing")
            .fails_with_code(1)
            .stderr_contains("cannot remove 'missing'");
    }
    for options in [
        &["-if"][..],
        &["-If"],
        &["-f", "--interactive=never"],
        &["-f", "--interactive=no"],
        &["-f", "--interactive=none"],
    ] {
        new_ucmd!()
            .args(options)
            .arg("missing")
            .succeeds()
            .no_output();
    }
}

#[test]
fn test_parser_optional_values_do_not_consume_operands() {
    for option in ["--interactive", "--preserve-root"] {
        let (at, mut command) = at_and_ucmd!();
        at.touch("always");
        command
            .arg(option)
            .arg("always")
            .pipe_in("y\n")
            .ignore_stdin_write_error()
            .timeout(std::time::Duration::from_secs(5))
            .succeeds();
        assert!(!at.file_exists("always"), "{option}");
    }
}

#[test]
fn test_parser_optional_interactive_value_requires_attachment() {
    for posix in [None, Some(""), Some("1")] {
        for (args, removed) in [
            (vec!["--interactive", "never", "file"], false),
            (vec!["--interactive=never", "never", "file"], true),
        ] {
            let (at, mut command) = at_and_ucmd!();
            at.touch("never");
            at.touch("file");
            if let Some(value) = posix {
                command.env("POSIXLY_CORRECT", value);
            }
            let result = command
                .args(&args)
                .pipe_in("n\nn\n")
                .ignore_stdin_write_error()
                .timeout(std::time::Duration::from_secs(5))
                .succeeds();
            result.no_stdout();
            if removed {
                result.no_stderr();
            } else {
                result.stderr_contains("never").stderr_contains("file");
            }
            for name in ["never", "file"] {
                assert_eq!(
                    at.file_exists(name),
                    !removed,
                    "{posix:?}: {args:?}: {name}"
                );
            }
        }
    }
}

#[test]
fn test_parser_interactive_value_aliases_and_prefixes() {
    for value in ["never", "no", "none", "n", "ne", "non"] {
        let (at, mut command) = at_and_ucmd!();
        at.touch("file");
        command
            .arg(format!("--interactive={value}"))
            .arg("file")
            .succeeds()
            .no_output();
        assert!(!at.file_exists("file"));
    }
    for value in ["always", "yes", "a", "y"] {
        let (at, mut command) = at_and_ucmd!();
        at.touch("file");
        command
            .arg(format!("--interactive={value}"))
            .arg("file")
            .pipe_in("n\n")
            .timeout(std::time::Duration::from_secs(5))
            .succeeds();
        assert!(at.file_exists("file"));
    }
}

#[test]
fn test_parser_help_version_stop_at_their_position() {
    for action in ["--help", "--version"] {
        for invalid in [
            "--interactive=bogus",
            "--preserve-root=bogus",
            "--no-pre",
            "--unknown",
        ] {
            new_ucmd!().args(&[action, invalid]).succeeds().no_stderr();
            new_ucmd!()
                .args(&[invalid, action])
                .fails_with_code(1)
                .no_stdout();
        }
    }
}

#[test]
fn test_parser_posix_ordering_including_empty_environment() {
    for posix in [None, Some(""), Some("1")] {
        let (at, mut command) = at_and_ucmd!();
        at.touch("first");
        at.touch("-f");
        if let Some(value) = posix {
            command.env("POSIXLY_CORRECT", value);
        }
        command.args(&["first", "-f"]).succeeds().no_output();
        assert!(!at.file_exists("first"));
        assert_eq!(at.file_exists("-f"), posix.is_none());
    }
}

#[test]
fn test_parser_explicit_terminator_and_lone_dash() {
    for posix in [None, Some(""), Some("1")] {
        let (at, mut command) = at_and_ucmd!();
        for name in ["-", "--help", "--version", "-f"] {
            at.touch(name);
        }
        if let Some(value) = posix {
            command.env("POSIXLY_CORRECT", value);
        }
        command
            .args(&["--", "-", "--help", "--version", "-f"])
            .succeeds()
            .no_output();
        for name in ["-", "--help", "--version", "-f"] {
            assert!(!at.file_exists(name), "{posix:?}: {name}");
        }
    }
}

#[test]
fn test_parser_help_after_operand_obeys_posix_ordering() {
    for posix in [None, Some(""), Some("1")] {
        let (at, mut command) = at_and_ucmd!();
        at.touch("file");
        at.touch("--help");
        if let Some(value) = posix {
            command.env("POSIXLY_CORRECT", value);
        }
        command.args(&["file", "--help"]).succeeds().no_stderr();
        assert_eq!(at.file_exists("file"), posix.is_none());
        assert_eq!(at.file_exists("--help"), posix.is_none());
    }
}

#[cfg(all(unix, not(target_vendor = "apple")))] // Apple filesystems require UTF-8 names.
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_parser_non_utf8_operands_with_posix_ordering() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    for posix in [None, Some(""), Some("1")] {
        let (at, mut command) = at_and_ucmd!();
        let raw = OsStr::from_bytes(b"file_\xff");
        at.touch(raw);
        at.touch("-f");
        if let Some(value) = posix {
            command.env("POSIXLY_CORRECT", value);
        }
        command.arg(raw).arg("-f").succeeds().no_output();
        assert!(!at.file_exists(raw));
        assert_eq!(at.file_exists("-f"), posix.is_none());
    }
}

#[test]
fn test_parser_long_aliases_clusters_and_ambiguity() {
    let (at, mut command) = at_and_ucmd!();
    at.mkdir("tree");
    at.touch("tree/file");
    command.args(&["-Rf", "tree"]).succeeds().no_output();
    assert!(!at.dir_exists("tree"));

    let (at, mut command) = at_and_ucmd!();
    at.mkdir("tree");
    at.touch("tree/file");
    command
        .args(&["--rec", "--for", "tree"])
        .succeeds()
        .no_output();
    assert!(!at.dir_exists("tree"));

    new_ucmd!().arg("--p").fails_with_code(1);
    new_ucmd!().arg("--force=yes").fails_with_code(1);
}

#[test]
fn test_parser_abbreviation_cannot_be_authorized_by_operand() {
    let (at, mut command) = at_and_ucmd!();
    at.touch("--no-preserve-root");
    command
        .args(&["--no-pre", "--", "--no-preserve-root"])
        .fails_with_code(1)
        .stderr_contains("you may not abbreviate the --no-preserve-root option");
    assert!(at.file_exists("--no-preserve-root"));
}

#[test]
fn test_parser_display_extensions_and_attached_values() {
    for action in ["-h", "-hbad", "-V", "-Vbad"] {
        new_ucmd!().arg(action).succeeds().no_stderr();
    }
    for option in [
        "--help=bad",
        "--version=bad",
        "--interactive=",
        "--preserve-root=",
    ] {
        new_ucmd!()
            .args(&[option, "--help"])
            .fails_with_code(1)
            .no_stdout();
    }
}

#[cfg(unix)]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_parser_non_utf8_value_is_invalid_before_help() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let invalid = OsStr::from_bytes(b"--interactive=\xff");
    new_ucmd!()
        .arg(invalid)
        .arg("--help")
        .fails_with_code(1)
        .no_stdout();
    new_ucmd!()
        .arg("--help")
        .arg(invalid)
        .succeeds()
        .no_stderr();
}

#[test]
fn test_ambiguous_progress_and_preserve_root_never_unlink() {
    for prefix in ["--p", "--pr"] {
        let (at, mut command) = at_and_ucmd!();
        at.write("victim", "keep");
        command
            .args(&["-f", prefix, "victim"])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains("is ambiguous; possibilities: '--preserve-root' '--progress'");
        assert_eq!(at.read("victim"), "keep");
    }
}

#[test]
fn test_preserve_root_abbreviations_respect_prompts_and_values() {
    for prefix in ["--pre", "--pres", "--pres=all"] {
        let scene = TestScenario::new(util_name!());
        scene.fixtures.write("file", "keep");
        scene
            .ucmd()
            .args(&["-i", prefix, "file"])
            .pipe_in("n\n")
            .succeeds()
            .stderr_contains("remove regular");
        assert_eq!(scene.fixtures.read("file"), "keep");
        scene
            .ucmd()
            .args(&[prefix, "file"])
            .succeeds()
            .no_stdout()
            .no_stderr();
        assert!(!scene.fixtures.file_exists("file"));
    }

    let (at, mut command) = at_and_ucmd!();
    at.write("file", "keep");
    command
        .args(&["-f", "file", "--pres=invalid"])
        .fails_with_code(1)
        .stderr_contains("unrecognized --preserve-root argument");
    assert_eq!(at.read("file"), "keep");
}

#[test]
fn test_empty_long_name_lists_canonical_options_without_removing_files() {
    let (at, mut command) = at_and_ucmd!();
    at.write("file", "keep");
    command
        .args(&["-f", "file", "--=value"])
        .fails_with_code(1)
        .no_stdout()
        .stderr_is(concat!(
            "rm: option '--=value' is ambiguous; possibilities: '--force' '--interactive' ",
            "'--one-file-system' '--no-preserve-root' '--preserve-root' '---presume-input-tty' ",
            "'--recursive' '--dir' '--verbose' '--help' '--version'\n",
            "Try 'rm --help' for more information.\n"
        ));
    assert_eq!(at.read("file"), "keep");
}

#[test]
fn test_regular_file_prompt_and_decline() {
    let (at, mut command) = at_and_ucmd!();
    at.write("file", "keep");
    command
        .args(&["-i", "file"])
        .pipe_in("n\n")
        .succeeds()
        .no_stdout()
        .stderr_is("rm: remove regular file 'file'? ");
    assert_eq!(at.read("file"), "keep");
}

#[cfg(all(unix, not(target_vendor = "apple")))]
#[uutests::wasi_ignore(NonUtf8ArgsUnsupported)]
#[test]
fn test_raw_name_in_declined_prompt() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let name = OsStr::from_bytes(b"raw-\xff");
    let (at, mut command) = at_and_ucmd!();
    std::fs::write(at.plus(name), "keep").unwrap();
    command
        .env("LC_ALL", "C")
        .arg("-i")
        .arg(name)
        .pipe_in("n\n")
        .succeeds()
        .no_stdout()
        .stderr_is("rm: remove regular file 'raw-'$'\\377'? ");
    assert_eq!(std::fs::read(at.plus(name)).unwrap(), b"keep");
}

#[test]
fn test_two_dash_tty_option_cannot_enable_removal() {
    for flag in ["--presu", "--presume", "--presume-input-tty"] {
        let (at, mut command) = at_and_ucmd!();
        at.mkdir("folder");
        at.write("folder/child", "keep");
        command
            .args(&["-rf", "folder", flag])
            .fails_with_code(1)
            .no_stdout()
            .stderr_contains(format!("unrecognized option '{flag}'"));
        assert_eq!(at.read("folder/child"), "keep");
    }
}

#[cfg(unix)]
#[test]
fn test_recursive_regular_file_prompt() {
    let (at, mut command) = at_and_ucmd!();
    at.mkdir("dir");
    at.write("dir/child", "data");
    command
        .args(&["-ri", "dir"])
        .pipe_in("y\ny\ny\n")
        .succeeds()
        .stderr_only(concat!(
            "rm: descend into directory 'dir'? ",
            "rm: remove regular file 'dir/child'? ",
            "rm: remove directory 'dir'? "
        ));
    assert!(!at.dir_exists("dir"));
}
